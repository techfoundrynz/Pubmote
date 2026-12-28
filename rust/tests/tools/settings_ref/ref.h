// Force-included before the firmware's settings files: every header they need from other modules.
#pragma once
#include "esp_err.h"
#include "esp_log.h" // first, because its empty macros are replaced below
#include "nvs.h"
#include "nvs_flash.h"
#include "remote/settings_types.h"
#include <malloc.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#ifdef __cplusplus
extern "C" {
#endif
#define ESP_NOW_ETH_ALEN 6
#define STICK_ADC_BITWIDTH 12 // ADC_BITWIDTH_12
#define portMUX_TYPE int
#define portMUX_INITIALIZER_UNLOCKED 0
#define portENTER_CRITICAL(lock) ((void)(lock))
#define portEXIT_CRITICAL(lock) ((void)(lock))
#define ESP_ERROR_CHECK(x) do { if ((x) != ESP_OK) exit(4); } while (0)

const char *esp_err_to_name(esp_err_t err);
void ref_log(char level, const char *tag, const char *format, ...);
#undef ESP_LOGE
#undef ESP_LOGI
#define ESP_LOGE(tag, ...) ref_log('E', tag, __VA_ARGS__)
#define ESP_LOGI(tag, ...) ref_log('I', tag, __VA_ARGS__)

typedef enum { COMMS_TYPE_ESPNOW, COMMS_TYPE_BLE } CommsType;
typedef enum { CONNECTION_STATE_DISCONNECTED } ConnectionState;
typedef enum { PAIRING_STATE_UNPAIRED, PAIRING_STATE_PAIRING, PAIRING_STATE_PENDING, PAIRING_STATE_PAIRED } PairingState;
bool is_same_mac(const uint8_t *a, const uint8_t *b);
void ref_call(const char *name, int value);
#define connection_update_pairing_state(s) ref_call("pairing_state", s)
#define connection_update_state(s) ref_call("state", s)
#define connection_refresh_pairing_state() ref_call("refresh", 0)
#define connection_get_pairing_state() PAIRING_STATE_PAIRED
#define connection_switch_comms_mode(m) ref_call("mode", m)
#define connection_connect_to_default_peer() ref_call("connect", 0)
#define stats_set_vehicle_type(v) ref_call("vehicle", v)
#define stats_update() ref_call("stats", 0)
#define esp_now_del_peer(mac) ref_call("forget", (mac)[0])
#define reset_sleep_timer() ref_call("sleep", 0)
#define comms_bind_channel_config(get, set) ((void)(get), (void)(set))
#define display_supports_hbm() false
#define pose_brightness_mode_supported(mode, imu, hbm) ((imu) && !(hbm) && (mode) <= DIMMING_MODE_SCREEN_OFF)
// Simpler than the firmware: enough to reject some assignments.
static inline esp_err_t input_pins_validate(const InputPinSettings *pins, char *error, size_t size) {
  if (pins->js_x_gpio >= 0 && pins->js_x_gpio == pins->js_y_gpio) {
    snprintf(error, size, "Pin %d used twice", pins->js_x_gpio);
    return ESP_ERR_INVALID_ARG;
  }
  return ESP_OK;
}
#ifdef __cplusplus
}
#endif
