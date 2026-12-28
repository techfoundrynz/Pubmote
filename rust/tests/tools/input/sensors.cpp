// Bus traces of the DRV2605 and QMI8658 drivers with the real SensorLib, on a simulated bus.
// A line is "<ms> <what>"; log lines start with "log". Cases with a failing transfer only keep a hash.
#include "stubs.h"
#include <stdarg.h>
#include <new>

void drv_reset(void);
void qmi_reset(void);
#include "haptic/drv2605/haptic_driver_drv2605.hpp"
#include "imu/qmi8658/imu_driver_qmi8658.hpp"

static bool hashing;
static uint64_t hash;
static int lines;
static void emit(const char *text) {
  if (!hashing) {
    puts(text);
    return;
  }
  for (const char *c = text; *c; c++)
    hash = (hash ^ (uint8_t)*c) * 0x100000001b3ULL;
  hash = (hash ^ '\n') * 0x100000001b3ULL;
  lines++;
}
extern "C" void trace(const char *format, ...) {
  char text[200];
  int n = sprintf(text, "%ld ", (long)(clock_us / 1000));
  va_list args;
  va_start(args, format);
  vsnprintf(text + n, sizeof text - n, format, args);
  va_end(args);
  emit(text);
}
extern "C" void log_line(char level, const char *tag, const char *format, ...) {
  char text[300];
  int n = sprintf(text, "log %c (%ld) %s: ", level, (long)(clock_us / 1000), tag);
  va_list args;
  va_start(args, format);
  vsnprintf(text + n, sizeof text - n, format, args);
  va_end(args);
  emit(text);
}

// The simulated devices.
static uint8_t regs[256];
static int transfers, fail_from, fail_count; // transfers fail_from .. fail_from + fail_count get a NACK
static uint8_t address;                      // the only address that answers
static int command_ms, reset_ms;             // how long the QMI8658 takes; negative: for ever
static int64_t done_at;                      // when the running command is done
static bool done_value;
static int16_t sample;

static bool transfer(uint8_t addr) {
  clock_us += 1000;
  int n = transfers++;
  return addr == address && !(n >= fail_from && n < fail_from + fail_count);
}
extern "C" esp_err_t i2c_write(uint8_t addr, uint8_t reg, uint8_t *data, size_t len, int timeout_ms) {
  bool ok = transfer(addr);
  trace("w %02x %02x %02x %d %s", addr, reg, data[0], timeout_ms, ok ? "ok" : "nack");
  if (!ok)
    return ESP_FAIL;
  regs[reg] = data[0];
  if (address != 0x5A) {
    if (reg == 0x0A) { // CTRL9: 0 acknowledges a command
      done_value = data[0] != 0;
      done_at = command_ms < 0 ? INT64_MAX : clock_us + command_ms * 1000;
    }
    if (reg == 0x60) {
      memset(regs, 0, sizeof regs);
      regs[0x00] = 0x05;
      regs[0x02] = 0x20;
      regs[0x4D] = 0;
      done_at = 0;
      done_value = false;
      regs[0x60] = reset_ms < 0 ? 0 : 1;
      regs[0x61] = reset_ms;
      sample = 0;
    }
  }
  return ESP_OK;
}
static int64_t reset_start;
extern "C" esp_err_t i2c_read(uint8_t addr, uint8_t reg, uint8_t *data, size_t len, int timeout_ms) {
  bool ok = transfer(addr);
  if (!ok) {
    trace("r %02x %02x %d %d nack", addr, reg, (int)len, timeout_ms);
    return ESP_FAIL;
  }
  if (address != 0x5A) {
    if (reg == 0x2D && clock_us >= done_at)
      regs[0x2D] = done_value ? 0x80 : 0;
    if (reg == 0x4D && regs[0x60] && regs[0x61]-- <= 1)
      regs[0x4D] = 0x80, regs[0x61] = 1;
    if (reg == 0x35 || reg == 0x3B)
      for (int i = 0; i < 3; i++) {
        sample = (int16_t)(sample * 31421 + 6927);
        regs[reg + 2 * i] = sample;
        regs[reg + 2 * i + 1] = sample >> 8;
      }
  }
  memcpy(data, regs + reg, len);
  trace("r %02x %02x %d %d %02x", addr, reg, (int)len, timeout_ms, data[0]);
  return ESP_OK;
}

static void begin(uint8_t addr) {
  clock_us = 0;
  timers_clear();
  memset(regs, 0, sizeof regs);
  transfers = 0;
  address = addr;
  done_at = 0;
  done_value = false;
  command_ms = 3;
  reset_ms = 2;
  sample = 0;
}

static void drv(uint8_t status) {
  begin(0x5A);
  drv_reset();
  regs[0x00] = status;
  regs[0x1A] = 0xB6;
  regs[0x1D] = 0x80;
  trace("result %d", drv2605_haptic_driver_init());
  trace("active %d", drv2605_is_active());
  for (int p = 0; p <= 8; p++)
    drv2605_haptic_play_vibration((HapticFeedbackPattern)p);
  drv2605_haptic_stop();
  drv2605_haptic_driver_deinit();
  drv2605_haptic_play_vibration(HAPTIC_SINGLE_CLICK);
  drv2605_haptic_stop();
  trace("result %d", drv2605_haptic_driver_init());
  trace("active %d", drv2605_is_active());
}

static void data(uint8_t status, uint8_t tap) {
  regs[0x2F] = status;
  regs[0x59] = tap;
  imu_data_t d;
  qmi8658_get_data(&d);
  trace("data %08lx %08lx %08lx %08lx %08lx %08lx %d %d %d", (unsigned long)bits_of(d.accel_x), (unsigned long)bits_of(d.accel_y),
        (unsigned long)bits_of(d.accel_z), (unsigned long)bits_of(d.gyro_x), (unsigned long)bits_of(d.gyro_y),
        (unsigned long)bits_of(d.gyro_z), d.event, d.accel_valid, d.gyro_valid);
}
static void qmi(uint8_t addr, int command, int reset) {
  begin(addr);
  command_ms = command;
  reset_ms = reset;
  qmi_reset();
  data(0, 0); // not initialized yet
  clock_run(6000000);
  data(0, 0);
  data(0, 0);
  trace("result %d", qmi8658_imu_driver_init());
  data(0x00, 0);
  data(0x02, 1);
  data(0x02, 2);
  data(0x02, 3);
  data(0x04, 2);
  data(0x06, 0x82);
  qmi8658_imu_driver_deinit();
  data(0, 0);
  trace("result %d", qmi8658_imu_driver_init()); // as after a deep sleep, with the old driver state
  trace("active %d", qmi8658_is_active());
  data(0x02, 2);
  qmi8658_imu_driver_deinit();
  qmi8658_imu_driver_deinit();
}

template <typename F> static void faults(const char *name, F run) {
  hashing = false;
  fail_count = 0;
  printf("case %s\n", name);
  run();
  int total = transfers;
  hashing = true;
  static const int COUNTS[] = {1, 2, 5, 100};
  for (int count : COUNTS)
    for (fail_from = 0; fail_from < total; fail_from++) {
      fail_count = count;
      hash = FNV_START;
      lines = 0;
      run();
      printf("fault %s %d %d %d %016llx\n", name, fail_from, count, lines, (unsigned long long)hash);
    }
  hashing = false;
  fail_count = 0;
}
template <typename F> static void once(const char *name, F run) {
  printf("case %s\n", name);
  run();
}

int main(void) {
  faults("drv", [] { drv(0xE0); });
  once("drv wrong id", [] { drv(0x20); });
  once("drv id 2604", [] { drv(0x80); });
  once("drv calibration failed", [] { drv(0xE8); });
  faults("qmi", [] { qmi(QMI8658_ADDR, 3, 2); });
  once("qmi fallback address", [] { qmi(QMI8658_ADDR ^ 1, 3, 2); });
  once("qmi instant", [] { qmi(QMI8658_ADDR, 0, 0); });
  once("qmi no command done", [] { qmi(QMI8658_ADDR, -1, 2); });
  once("qmi no reset", [] { qmi(QMI8658_ADDR, 3, -1); });
  return 0;
}
