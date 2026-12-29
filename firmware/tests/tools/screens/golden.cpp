/* Records what the C++ screens print. make.py puts the original code into original.inc. */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "start.inc"

extern "C" int p_snprintf(char *, size_t, const char *, ...);
#define snprintf p_snprintf
enum { DISTANCE_UNITS_METRIC, DISTANCE_UNITS_IMPERIAL };
enum { TEMP_UNITS_CELSIUS, TEMP_UNITS_FAHRENHEIT };
enum { BATTERY_DISPLAY_PERCENT, BATTERY_DISPLAY_VOLTAGE };
enum { SECONDARY_STAT_DUTY, SECONDARY_STAT_TEMPS, SECONDARY_STAT_DISTANCE };
enum { SWITCH_STATE_OFF, SWITCH_STATE_LEFT, SWITCH_STATE_RIGHT, SWITCH_STATE_BOTH };
struct Telemetry {
  float speed, batteryVoltage, motorTemp, controllerTemp, tripDistance;
  uint8_t batteryPercentage, dutyCycle;
  int switchState;
};
struct Preferences {
  int distance_units, temp_units, battery_display, secondary_stat_display;
};
struct ChargeDiagnostics {
  int16_t registers[0x15], fault_current, last_fault;
  uint32_t sample_ms;
};
static int64_t clock_us;
static int64_t esp_timer_get_time() { return clock_us; }
#include "original.inc"

static uint32_t seed = 1;
static uint32_t next() {
  seed ^= seed << 13;
  seed ^= seed >> 17;
  seed ^= seed << 5;
  return seed;
}
static unsigned bits(float value) {
  unsigned result;
  memcpy(&result, &value, 4);
  return result;
}
static void stats(const Telemetry &telemetry, const Preferences &preferences) {
  char speed_str[16], battery_str[32], left_val[32], left_lbl[16];
  format_stats(telemetry, preferences, speed_str, battery_str, left_val, left_lbl);
  printf("S\t%d%d%d%d\t%x\t%x\t%x\t%x\t%x\t%d\t%d\t%s\t%s\t%s\t%s\n", preferences.distance_units,
         preferences.temp_units, preferences.battery_display, preferences.secondary_stat_display, bits(telemetry.speed),
         bits(telemetry.batteryVoltage), bits(telemetry.motorTemp), bits(telemetry.controllerTemp),
         bits(telemetry.tripDistance), telemetry.batteryPercentage, telemetry.dutyCycle, speed_str, battery_str, left_val,
         left_lbl);
}
static float pick(float low, float high) {
  static const float special[] = {0.0f, -0.0f, 0.049f, -0.049f, 0.05f, -0.05f, 0.051f, 0.45f, 0.49f, 0.5f, -0.5f, -0.51f,
                                  0.55f, 1.5f, 2.5f, 9.94f, 9.949f, 9.95f, 9.951f, 9.96f, 9.99f, 10.0f, 10.5f, 16.05f,
                                  16.09f, 16.1f, 99.5f, -17.5f, -17.8f, 149.0f, 1005.0f};
  uint32_t r = next();
  if (r % 4 == 0)
    return special[(r >> 8) % (sizeof(special) / sizeof(*special))];
  if (r % 4 == 1) /* a tenth, as boards send it */
    return (float)(int)(low * 10 + (r >> 8) % (uint32_t)((high - low) * 10)) / 10.0f;
  return low + (high - low) * ((r >> 8) / 16777216.0f);
}

int main() {
  start();
  for (int i = 0; i < 1600; i++) {
    Preferences preferences = {i & 1, i >> 1 & 1, i >> 2 & 1, i % 3};
    Telemetry telemetry = {pick(-40, 80), pick(0, 110), pick(-30, 120), pick(-30, 120), 0, (uint8_t)next(), (uint8_t)next(), 0};
    telemetry.tripDistance = pick(-1, 60) * (next() % 2 ? 1000.0f : 1.0f);
    stats(telemetry, preferences);
  }
  for (int i = 0; i < 600; i++) {
    ChargeDiagnostics status;
    for (int j = 0; j < 0x15; j++)
      status.registers[j] = next() % 6 ? next() & 0xFF : -1;
    status.fault_current = i < 257 ? i - 1 : next() % 4 ? 1 << next() % 8 : 0;
    status.last_fault = i < 257 ? 255 - i : -1;
    status.sample_ms = next() % 20 ? next() >> next() % 32 : 0;
    clock_us = (int64_t)(status.sample_ms + (next() >> next() % 32)) * 1000 + next() % 1000;
    char values[charger_row_count][32];
    format_charger_rows(status, values);
    printf("C\t%u\t%u\t%d\t%d\t%d\t%d\t%d\t%d", (unsigned)(uint32_t)(clock_us / 1000), (unsigned)status.sample_ms,
           status.registers[0], status.registers[3], status.registers[0xB], status.registers[0x13], status.fault_current,
           status.last_fault);
    for (auto &value : values)
      printf("\t%s", value);
    printf("\n");
  }
  for (int i = 0; i < 300; i++) {
    unsigned millivolts = i < 100 ? 3000 + i * 13 : next() & 0xFFFF;
    char voltage[16];
    snprintf(voltage, sizeof(voltage), "%.2f V", (float)millivolts / 1000.0f);
    printf("V\t%u\t%s\n", millivolts, voltage);
  }
  return 0;
}
