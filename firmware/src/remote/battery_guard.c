#include "battery_guard.h"

#define EMPTY_TIME_MS 5000
#define EMPTY_READINGS 5
// The ESP32 itself needs about 3 V, so less than this is a failed reading, not a battery
#define LOWEST_REAL_MV 2000

bool battery_guard_update(BatteryGuard *guard, int64_t now_ms, uint16_t voltage_mv, uint16_t min_voltage_mv,
                          bool is_powered) {
  if (is_powered || voltage_mv >= min_voltage_mv) {
    guard->low_readings = 0;
    return false;
  }
  if (voltage_mv < LOWEST_REAL_MV) {
    return false;
  }
  if (guard->low_readings == 0) {
    guard->low_since_ms = now_ms;
  }
  if (guard->low_readings < EMPTY_READINGS) {
    guard->low_readings++;
  }
  return guard->low_readings >= EMPTY_READINGS && now_ms - guard->low_since_ms >= EMPTY_TIME_MS;
}
