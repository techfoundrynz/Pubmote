// Saved text can be the Wi-Fi password, and users share exported logs
#include "esp_log.h"
#include "nvs_flash.h"
#include "remote/settings_store.h"
#include <assert.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

static char stored[64];
static char logged[4096];

void test_log(const char *tag, const char *format, ...) {
  (void)tag;
  const size_t used = strlen(logged);
  va_list args;
  va_start(args, format);
  vsnprintf(logged + used, sizeof(logged) - used, format, args);
  va_end(args);
}

const char *esp_err_to_name(esp_err_t err) {
  (void)err;
  return "error";
}
esp_err_t nvs_open(const char *name, nvs_open_mode_t mode, nvs_handle_t *handle) {
  (void)name, (void)mode;
  *handle = 1;
  return ESP_OK;
}
void nvs_close(nvs_handle_t handle) {
  (void)handle;
}
esp_err_t nvs_commit(nvs_handle_t handle) {
  (void)handle;
  return ESP_OK;
}
esp_err_t nvs_flash_erase(void) {
  return ESP_OK;
}
esp_err_t nvs_set_str(nvs_handle_t handle, const char *key, const char *value) {
  (void)handle, (void)key;
  assert(strlen(value) < sizeof(stored));
  memcpy(stored, value, strlen(value) + 1);
  return ESP_OK;
}
esp_err_t nvs_get_str(nvs_handle_t handle, const char *key, char *value, size_t *length) {
  (void)handle, (void)key;
  if (value) {
    assert(*length > strlen(stored));
    memcpy(value, stored, strlen(stored) + 1);
  }
  *length = strlen(stored) + 1;
  return ESP_OK;
}
esp_err_t nvs_set_blob(nvs_handle_t handle, const char *key, const void *value, size_t length) {
  (void)handle, (void)key, (void)value, (void)length;
  return ESP_OK;
}
esp_err_t nvs_get_blob(nvs_handle_t handle, const char *key, void *value, size_t *length) {
  (void)handle, (void)key, (void)value, (void)length;
  return ESP_ERR_NVS_NOT_FOUND;
}

int main(void) {
  const char *password = "correct horse";
  assert(nvs_write_str("wifi_password", password) == ESP_OK);

  char value[32];
  size_t length = sizeof(value);
  assert(nvs_read_str("wifi_password", value, &length) == ESP_OK);
  assert(strcmp(value, password) == 0);

  // Too small a buffer is refused, also without showing the text
  length = 4;
  assert(nvs_read_str("wifi_password", value, &length) == ESP_ERR_INVALID_SIZE);

  assert(strlen(logged) > 0);
  assert(strstr(logged, password) == NULL);
  puts("settings store tests passed");
  return 0;
}
