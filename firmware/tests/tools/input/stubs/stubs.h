// Just enough of ESP-IDF for the sources under test. The clock is manual: delays run due timers, and
// every I2C transfer takes 1 ms.
#pragma once
#include "rt.h"
typedef int esp_err_t;
#define ESP_OK 0
#define ESP_FAIL -1
#define ESP_ERR_NO_MEM 0x101
#define ESP_ERR_INVALID_ARG 0x102
#define ESP_ERR_NOT_SUPPORTED 0x106
#ifdef __cplusplus
extern "C" {
#endif
extern int64_t clock_us;
void log_line(char level, const char *tag, const char *format, ...);
void trace(const char *format, ...);
void clock_run(uint32_t us); // moves the clock and runs due timers
typedef struct stub_timer *esp_timer_handle_t;
typedef struct {
  void (*callback)(void *);
  void *arg;
  int dispatch_method;
  const char *name;
  bool skip_unhandled_events;
} esp_timer_create_args_t;
#define ESP_TIMER_TASK 0
esp_err_t esp_timer_create(const esp_timer_create_args_t *args, esp_timer_handle_t *out);
esp_err_t esp_timer_start_once(esp_timer_handle_t t, uint64_t us);
esp_err_t esp_timer_start_periodic(esp_timer_handle_t t, uint64_t us);
esp_err_t esp_timer_stop(esp_timer_handle_t t);
esp_err_t esp_timer_delete(esp_timer_handle_t t);
void timers_clear(void);
static inline int64_t esp_timer_get_time(void) { return clock_us; }
typedef int gpio_num_t;
typedef int gpio_mode_t;
#define GPIO_MODE_INPUT 1
#define GPIO_MODE_OUTPUT 2
#define GPIO_PULLUP_ONLY 0
static inline void gpio_reset_pin(int pin) {}
static inline void gpio_set_direction(int pin, int mode) {}
static inline void gpio_set_level(int pin, int level) {}
static inline int gpio_get_level(int pin) { return 0; }
static inline void gpio_set_pull_mode(int pin, int pull) {}
esp_err_t i2c_write(uint8_t addr, uint8_t reg, uint8_t *data, size_t len, int timeout_ms);
esp_err_t i2c_read(uint8_t addr, uint8_t reg, uint8_t *data, size_t len, int timeout_ms);
#ifdef __cplusplus
}
#endif
#define pdMS_TO_TICKS(ms) (ms)
#define vTaskDelay(ms) clock_run((ms) * 1000)
#define esp_rom_delay_us(us) clock_run(us)
#define ESP_LOGE(tag, ...) log_line('E', tag, __VA_ARGS__)
#define ESP_LOGW(tag, ...) log_line('W', tag, __VA_ARGS__)
#define ESP_LOGI(tag, ...) log_line('I', tag, __VA_ARGS__)
#define ESP_LOGD(tag, ...) ((void)0)
#define ESP_LOG_ERROR 'E'
#define ESP_LOG_WARN 'W'
#define ESP_LOG_INFO 'I'
#define ESP_LOG_DEBUG 0
#define ESP_LOG_LEVEL_LOCAL(level, tag, ...) ((level) ? log_line(level, tag, __VA_ARGS__) : (void)0)
