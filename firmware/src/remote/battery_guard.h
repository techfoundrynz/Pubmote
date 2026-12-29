#pragma once
#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C"
{
#endif

  // Tells an empty battery from a single low reading and from a short dip under load.
  // Portable: the caller supplies the time and the readings.
  typedef struct {
    int low_readings;
    int64_t low_since_ms;
  } BatteryGuard;

  // Call once per new reading. Returns true when the battery is empty and the remote should turn off.
  bool battery_guard_update(BatteryGuard *guard, int64_t now_ms, uint16_t voltage_mv, uint16_t min_voltage_mv,
                            bool is_powered);

#ifdef __cplusplus
}
#endif
