#include "stubs.h"
#include <new>
#include "haptic/drv2605/haptic_driver_drv2605.cpp"
void drv_reset(void) {
  new (&drv) HapticDriver_DRV2605();
  haptic_initialized = false;
  calibration_timer = NULL;
}
