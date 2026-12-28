// SensorLib with its ESP-IDF logging but without its ESP-IDF bus drivers, which the firmware does not use.
#pragma once
#include "stubs.h"
#ifdef __cplusplus
#define ESP_PLATFORM 1
#include "platform/SensorLibLog.hpp"
#undef ESP_PLATFORM
#define INPUT 0
#endif
