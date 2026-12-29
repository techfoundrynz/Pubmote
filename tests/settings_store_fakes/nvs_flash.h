#pragma once
#include "esp_err.h"
#include <stddef.h>
#include <stdint.h>

typedef int nvs_handle_t;
typedef enum {
  NVS_TYPE_U8,
  NVS_TYPE_I8,
  NVS_TYPE_U16,
  NVS_TYPE_I16,
  NVS_TYPE_U32,
  NVS_TYPE_I32,
  NVS_TYPE_U64,
  NVS_TYPE_I64,
  NVS_TYPE_STR,
  NVS_TYPE_BLOB
} nvs_type_t;
typedef enum {
  NVS_READONLY,
  NVS_READWRITE
} nvs_open_mode_t;

esp_err_t nvs_open(const char *name, nvs_open_mode_t mode, nvs_handle_t *handle);
void nvs_close(nvs_handle_t handle);
esp_err_t nvs_commit(nvs_handle_t handle);
esp_err_t nvs_flash_erase(void);
esp_err_t nvs_set_str(nvs_handle_t handle, const char *key, const char *value);
esp_err_t nvs_get_str(nvs_handle_t handle, const char *key, char *value, size_t *length);
esp_err_t nvs_set_blob(nvs_handle_t handle, const char *key, const void *value, size_t length);
esp_err_t nvs_get_blob(nvs_handle_t handle, const char *key, void *value, size_t *length);

#define NVS_FAKE_INTEGER(name, type)                                                                                   \
  static inline esp_err_t nvs_set_##name(nvs_handle_t handle, const char *key, type value) {                           \
    (void)handle, (void)key, (void)value;                                                                              \
    return ESP_OK;                                                                                                     \
  }                                                                                                                    \
  static inline esp_err_t nvs_get_##name(nvs_handle_t handle, const char *key, type *value) {                          \
    (void)handle, (void)key, (void)value;                                                                              \
    return ESP_ERR_NVS_NOT_FOUND;                                                                                      \
  }
NVS_FAKE_INTEGER(i8, int8_t)
NVS_FAKE_INTEGER(u8, uint8_t)
NVS_FAKE_INTEGER(i16, int16_t)
NVS_FAKE_INTEGER(u16, uint16_t)
NVS_FAKE_INTEGER(i32, int32_t)
NVS_FAKE_INTEGER(u32, uint32_t)
NVS_FAKE_INTEGER(i64, int64_t)
NVS_FAKE_INTEGER(u64, uint64_t)
