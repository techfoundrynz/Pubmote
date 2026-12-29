// Writes tests/golden/pmu_<name>.txt: every I2C transfer, log line and result of
// a charger driver for many fake chips. tests/pmu_trace_test.rs does the same steps.
#include "pmu_shim.h"
#include <charge/charge_driver.h>
#if defined(TRACE_SY6970)
  #include "charge_driver_sy6970.hpp"
  #define CHIP(name) sy6970_##name
#else
  #include "charge_driver_axp2101.hpp"
  #define CHIP(name) axp2101_##name
#endif

static uint32_t state;
static uint32_t below(uint32_t n) {
  state ^= state << 13;
  state ^= state >> 17;
  state ^= state << 5;
  return state % n;
}
static uint8_t chip[256];
static uint32_t fail_one_in;
static int64_t clock_us;

extern "C" int64_t esp_timer_get_time(void) {
  return clock_us;
}
extern "C" void trace_log(char level, const char *tag, const char *format, ...) {
  va_list args;
  va_start(args, format);
  printf("%c %s: ", level, tag);
  vprintf(format, args);
  printf("\n");
  va_end(args);
}
extern "C" esp_err_t i2c_read(uint8_t device, uint8_t reg, uint8_t *data, size_t len, int timeout_ms) {
  const bool fail = fail_one_in && below(fail_one_in) == 0;
  if (fail) {
    printf("r %02X %02X %d fail\n", device, reg, timeout_ms);
    return ESP_FAIL;
  }
  for (size_t i = 0; i < len; ++i)
    data[i] = chip[(uint8_t)(reg + i)];
  printf("r %02X %02X %d %02X\n", device, reg, timeout_ms, data[0]);
  if (len != 1)
    abort();
  return ESP_OK;
}
extern "C" esp_err_t i2c_write(uint8_t device, uint8_t reg, uint8_t *data, size_t len, int timeout_ms) {
  const bool fail = fail_one_in && below(fail_one_in) == 0;
  printf("w %02X %02X %d %02X%s\n", device, reg, timeout_ms, data[0], fail ? " fail" : "");
  if (len != 1)
    abort();
  if (fail)
    return ESP_FAIL;
  chip[reg] = data[0];
  return ESP_OK;
}

static void power_state() {
  const RemotePowerState s = CHIP(get_power_state)();
  printf("= %u %d %u %d %d\n", s.voltage, (int)s.chargeState, s.current, s.isPowered, s.isFault);
}
#if defined(TRACE_SY6970)
static void diagnostics() {
  ChargeDiagnostics d;
  printf("= %d %s", sy6970_get_diagnostics(&d), d.chip);
  for (int16_t reg : d.registers)
    printf(" %d", reg);
  printf(" | %d %d %u %u %d %u\n", d.fault_latched, d.fault_current, (unsigned)d.fault_sample_ms,
         (unsigned)d.sample_ms, d.last_fault, (unsigned)d.last_fault_ms);
}
static void probe() {
  bool connected = false;
  const bool ok = sy6970_probe_wake_power(&connected);
  printf("= %d %d\n", ok, connected);
}
#endif

int main() {
  for (uint32_t seed = 1; seed <= 24; ++seed) {
    printf("# %u\n", (unsigned)seed);
    state = seed * 2654435761u;
    fail_one_in = 0;
    clock_us += 1000000;
    for (int i = 0; i < 256; ++i)
      chip[i] = (uint8_t)below(256);
    if (seed % 6 != 5) { // Else a wrong chip answers.
      chip[0x14] &= 0xFC;
      chip[0x03] = CHIP_REG03;
    }
    const uint32_t failures = seed % 3 ? 0 : 12;
    fail_one_in = failures;
#if defined(TRACE_SY6970)
    probe();
#endif
    printf("= %d\n", CHIP(charge_driver_init)());
    for (int poll = 0; poll < 6; ++poll) {
      clock_us += 1000000 + below(5000);
      fail_one_in = 0;
#if defined(TRACE_SY6970)
      chip[0x0B] = (uint8_t)below(256);
      chip[0x0C] = below(3) ? 0 : (uint8_t)below(256);
      chip[0x0E] = below(8) ? (uint8_t)below(256) : 0;
      chip[0x12] = (uint8_t)below(256);
#else
      chip[0x00] = (uint8_t)below(256);
      chip[0x01] = (uint8_t)below(256);
      chip[0x34] = (uint8_t)below(256);
      chip[0x35] = (uint8_t)below(256);
#endif
      fail_one_in = failures;
      power_state();
#if defined(TRACE_SY6970)
      if (poll == 1 || poll == 4)
        diagnostics();
#endif
    }
    CHIP(disable_watchdog)();
    CHIP(enable_watchdog)();
#if defined(TRACE_SY6970)
    printf("= %d\n", sy6970_enter_protection_mode());
    chip[0x0B] &= ~0x04;
    printf("= %d\n", sy6970_enter_protection_mode());
#endif
    CHIP(charge_driver_deinit)();
  }
}
