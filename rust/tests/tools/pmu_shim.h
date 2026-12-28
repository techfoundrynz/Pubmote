// Just enough of ESP-IDF and the firmware to build the two charger drivers on a
// PC. power_golden.py puts it behind every header name that they include.
#pragma once
#include <math.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define __attribute__(x)
#define PROGMEM
typedef int esp_err_t;
#define ESP_OK 0
#define ESP_FAIL -1
#define ESP_ERR_INVALID_STATE 0x103
#define ESP_ERR_NOT_SUPPORTED 0x106
#define MIN_BATTERY_VOLTAGE 3000
typedef int portMUX_TYPE;
#define portMUX_INITIALIZER_UNLOCKED 0
#define portENTER_CRITICAL(m) ((void)(m))
#define portEXIT_CRITICAL(m) ((void)(m))
#ifdef __cplusplus
extern "C" {
#endif
void trace_log(char level, const char *tag, const char *format, ...);
esp_err_t i2c_read(uint8_t device, uint8_t reg, uint8_t *data, size_t len, int timeout_ms);
esp_err_t i2c_write(uint8_t device, uint8_t reg, uint8_t *data, size_t len, int timeout_ms);
int64_t esp_timer_get_time(void);
#ifdef __cplusplus
}
#endif
#define ESP_LOGE(tag, ...) trace_log('E', tag, __VA_ARGS__)
#define ESP_LOGW(tag, ...) trace_log('W', tag, __VA_ARGS__)
#define ESP_LOGI(tag, ...) trace_log('I', tag, __VA_ARGS__)
#define ESP_LOGD(tag, ...) ((void)0) // As in the firmware: compiled out.
