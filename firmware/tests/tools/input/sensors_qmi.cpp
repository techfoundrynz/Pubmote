#include "stubs.h"
#include <new>
#include "qmi.inc" // imu_driver_qmi8658.cpp with last_warn_time moved to file scope
void qmi_reset(void) {
  imu.~Qmi8658();
  new (&imu) Qmi8658();
  imu_initialized = false;
  last_warn_time = 0;
}
