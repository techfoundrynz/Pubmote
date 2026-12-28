// ESP-IDF and FreeRTOS for radio_timeline_golden.c: tasks are fibers on a manual
// clock with 1 ms ticks. All other stub headers include this one.
#pragma once
#include "esp_err.h"
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define ESP_ERROR_CHECK(x) sim_check(x)
void sim_check(esp_err_t err);
void sim_log(char level, const char *tag, const char *format, ...);
#define ESP_LOGE(tag, ...) sim_log('E', tag, __VA_ARGS__)
#define ESP_LOGW(tag, ...) sim_log('W', tag, __VA_ARGS__)
#define ESP_LOGI(tag, ...) sim_log('I', tag, __VA_ARGS__)
#define ESP_LOGD(tag, ...) ((void)0)
int64_t esp_timer_get_time(void);

typedef struct Task *TaskHandle_t;
typedef struct Queue *QueueHandle_t;
typedef struct Mutex *SemaphoreHandle_t;
typedef int BaseType_t;
typedef int portMUX_TYPE;
#define portMUX_INITIALIZER_UNLOCKED 0
#define portENTER_CRITICAL(x) ((void)(x))
#define portEXIT_CRITICAL(x) ((void)(x))
#define pdTRUE 1
#define pdPASS 1
#define pdMS_TO_TICKS(ms) (ms)
#define portMAX_DELAY 0xffffffffu
BaseType_t xTaskCreatePinnedToCore(void (*body)(void *), const char *name, uint32_t stack, void *arg, unsigned priority,
                                   TaskHandle_t *handle, int core);
void vTaskDelay(int64_t ticks);
void vTaskDelete(TaskHandle_t task);
QueueHandle_t xQueueCreate(unsigned length, unsigned size);
void vQueueDelete(QueueHandle_t queue);
unsigned uxQueueSpacesAvailable(QueueHandle_t queue);
BaseType_t xQueueSend(QueueHandle_t queue, const void *item, uint32_t ticks);
BaseType_t xQueueReceive(QueueHandle_t queue, void *item, uint32_t ticks);
SemaphoreHandle_t xSemaphoreCreateMutex(void);
BaseType_t xSemaphoreTake(SemaphoreHandle_t mutex, uint32_t ticks);
BaseType_t xSemaphoreGive(SemaphoreHandle_t mutex);
esp_err_t esp_task_wdt_add(TaskHandle_t task);
esp_err_t esp_task_wdt_reset(void);
esp_err_t esp_task_wdt_delete(TaskHandle_t task);

esp_err_t nvs_flash_init(void);
esp_err_t nvs_flash_erase(void);
esp_err_t esp_event_loop_create_default(void);
esp_err_t esp_event_loop_delete_default(void);

typedef int wifi_mode_t;
typedef int wifi_init_config_t;
#define WIFI_INIT_CONFIG_DEFAULT() 0
#define WIFI_MODE_STA 1
#define WIFI_PS_NONE 0
#define WIFI_SECOND_CHAN_NONE 0
#define WIFI_COUNTRY_POLICY_MANUAL 1
typedef struct {
  char cc[3];
  uint8_t schan, nchan;
  int8_t max_tx_power;
  int policy;
} wifi_country_t;
esp_err_t esp_wifi_get_mode(wifi_mode_t *mode);
esp_err_t esp_wifi_init(const wifi_init_config_t *config);
esp_err_t esp_wifi_deinit(void);
esp_err_t esp_wifi_set_mode(wifi_mode_t mode);
esp_err_t esp_wifi_start(void);
esp_err_t esp_wifi_stop(void);
esp_err_t esp_wifi_set_ps(int ps);
esp_err_t esp_wifi_set_max_tx_power(int8_t power);
esp_err_t esp_wifi_set_country(const wifi_country_t *country);
esp_err_t esp_wifi_set_channel(uint8_t channel, int second);

#define ESP_NOW_MAX_DATA_LEN 250
typedef struct {
  int channel, rssi;
} sim_rx_ctrl_t;
typedef struct {
  uint8_t *src_addr, *des_addr;
  sim_rx_ctrl_t *rx_ctrl;
} esp_now_recv_info_t;
typedef struct {
  const uint8_t *des_addr;
} esp_now_send_info_t;
typedef enum { ESP_NOW_SEND_SUCCESS, ESP_NOW_SEND_FAIL } esp_now_send_status_t;
typedef struct {
  uint8_t peer_addr[6];
  uint8_t channel;
  bool encrypt;
} esp_now_peer_info_t;
typedef void (*esp_now_recv_cb_t)(const esp_now_recv_info_t *info, const uint8_t *data, int len);
typedef void (*esp_now_send_cb_t)(const esp_now_send_info_t *info, esp_now_send_status_t status);
esp_err_t esp_now_init(void);
esp_err_t esp_now_deinit(void);
esp_err_t esp_now_register_recv_cb(esp_now_recv_cb_t cb);
esp_err_t esp_now_register_send_cb(esp_now_send_cb_t cb);
esp_err_t esp_now_unregister_recv_cb(void);
esp_err_t esp_now_unregister_send_cb(void);
bool esp_now_is_peer_exist(const uint8_t *mac);
esp_err_t esp_now_add_peer(const esp_now_peer_info_t *peer);
esp_err_t esp_now_del_peer(const uint8_t *mac);
esp_err_t esp_now_get_peer(const uint8_t *mac, esp_now_peer_info_t *peer);
esp_err_t esp_now_send(const uint8_t *mac, const uint8_t *data, size_t len);
