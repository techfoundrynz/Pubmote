// Just enough of ESP-IDF to compile the display sources of the C++ firmware on a PC. Every hardware
// call prints one line with the time in milliseconds.
#pragma once
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef __cplusplus
extern "C" {
#endif
typedef int esp_err_t;
enum { ESP_OK = 0, ESP_FAIL = -1, ESP_ERR_NO_MEM = 0x101, ESP_ERR_INVALID_ARG, ESP_ERR_INVALID_STATE,
       ESP_ERR_NOT_SUPPORTED = 0x106, ESP_ERR_INVALID_RESPONSE = 0x108 };
const char *esp_err_to_name(esp_err_t err);
#define ESP_ERROR_CHECK(x) do { if ((x) != ESP_OK) abort(); } while (0)
#define ESP_RETURN_ON_ERROR(x, tag, ...) do { esp_err_t e_ = (x); if (e_ != ESP_OK) return e_; } while (0)
#define ESP_RETURN_ON_FALSE(a, err, tag, ...) do { if (!(a)) return err; } while (0)
#define ESP_GOTO_ON_ERROR(x, label, tag, ...) do { ret = (x); if (ret != ESP_OK) goto label; } while (0)
#define ESP_GOTO_ON_FALSE(a, err, label, tag, ...) do { if (!(a)) { ret = err; goto label; } } while (0)
void shim_log(char level, const char *tag, const char *format, ...);
#define ESP_LOGE(tag, ...) shim_log('E', tag, __VA_ARGS__)
#define ESP_LOGW(tag, ...) shim_log('W', tag, __VA_ARGS__)
#define ESP_LOGI(tag, ...) shim_log('I', tag, __VA_ARGS__)
#define ESP_LOGD(tag, ...) ((void)0)
#define ESP_LOGV(tag, ...) ((void)0)
#define BIT(n) (1u << (n))
#define BIT64(n) (1ull << (n))
#define __containerof(ptr, type, member) ((type *)((char *)(ptr) - offsetof(type, member)))
#define ESP_IDF_VERSION_VAL(a, b, c) ((a) << 16 | (b) << 8 | (c))
#define ESP_IDF_VERSION ESP_IDF_VERSION_VAL(6, 1, 0)

// FreeRTOS
typedef struct { int owner; } portMUX_TYPE;
#define portMUX_FREE_VAL 0
#define portENTER_CRITICAL(m) ((void)0)
#define portEXIT_CRITICAL(m) ((void)0)
#define pdMS_TO_TICKS(ms) (ms)
#define pdTRUE 1
void vTaskDelay(uint32_t ms);
typedef int *SemaphoreHandle_t;
static inline SemaphoreHandle_t xSemaphoreCreateRecursiveMutex(void) { static int m; return &m; }
#define xSemaphoreTakeRecursive(m, t) pdTRUE
#define xSemaphoreGiveRecursive(m) ((void)0)

// GPIO
typedef int gpio_num_t;
#define GPIO_NUM_NC (-1)
typedef enum { GPIO_MODE_INPUT = 1, GPIO_MODE_OUTPUT = 2 } gpio_mode_t;
typedef enum { GPIO_INTR_DISABLE, GPIO_INTR_POSEDGE, GPIO_INTR_NEGEDGE } gpio_int_type_t;
typedef struct { uint64_t pin_bit_mask; gpio_mode_t mode; int pull_up_en, pull_down_en; gpio_int_type_t intr_type; } gpio_config_t;
esp_err_t gpio_config(const gpio_config_t *config);
esp_err_t gpio_reset_pin(int pin);
esp_err_t gpio_set_direction(int pin, gpio_mode_t mode);
esp_err_t gpio_set_level(int pin, uint32_t level);
esp_err_t gpio_isr_handler_remove(int pin);

// LEDC
typedef struct { int speed_mode, duty_resolution, timer_num; uint32_t freq_hz; int clk_cfg; } ledc_timer_config_t;
typedef struct { int gpio_num, speed_mode, channel, intr_type, timer_sel; uint32_t duty; int hpoint; } ledc_channel_config_t;
enum { LEDC_LOW_SPEED_MODE, LEDC_TIMER_0 = 0, LEDC_CHANNEL_0 = 0, LEDC_TIMER_8_BIT = 8 };
esp_err_t ledc_timer_config(const ledc_timer_config_t *config);
esp_err_t ledc_channel_config(const ledc_channel_config_t *config);
esp_err_t ledc_set_duty(int mode, int channel, uint32_t duty);
esp_err_t ledc_update_duty(int mode, int channel);

// Panel bus
typedef struct {
  union { int mosi_io_num, data0_io_num; };
  union { int miso_io_num, data1_io_num; };
  int sclk_io_num;
  union { int quadwp_io_num, data2_io_num; };
  union { int quadhd_io_num, data3_io_num; };
  int data4_io_num, data5_io_num, data6_io_num, data7_io_num;
  int max_transfer_sz;
} spi_bus_config_t;
enum { SPI2_HOST = 1, SPI_DMA_CH_AUTO = 3 };
esp_err_t spi_bus_initialize(int host, const spi_bus_config_t *config, int dma);
esp_err_t spi_bus_free(int host);
typedef struct shim_io *esp_lcd_panel_io_handle_t;
typedef struct { int unused; } esp_lcd_panel_io_event_data_t;
typedef bool (*esp_lcd_panel_io_color_trans_done_cb_t)(esp_lcd_panel_io_handle_t, esp_lcd_panel_io_event_data_t *, void *);
typedef int esp_lcd_spi_bus_handle_t;
typedef struct {
  gpio_num_t cs_gpio_num, dc_gpio_num;
  int spi_mode;
  unsigned pclk_hz;
  size_t trans_queue_depth;
  esp_lcd_panel_io_color_trans_done_cb_t on_color_trans_done;
  void *user_ctx;
  int lcd_cmd_bits, lcd_param_bits;
  struct { unsigned dc_high_on_cmd : 1, dc_low_on_data : 1, dc_low_on_param : 1, octal_mode : 1, quad_mode : 1; } flags;
} esp_lcd_panel_io_spi_config_t;
esp_err_t esp_lcd_new_panel_io_spi(esp_lcd_spi_bus_handle_t bus, const esp_lcd_panel_io_spi_config_t *config, esp_lcd_panel_io_handle_t *io);
esp_err_t esp_lcd_panel_io_del(esp_lcd_panel_io_handle_t io);
esp_err_t esp_lcd_panel_io_tx_param(esp_lcd_panel_io_handle_t io, int cmd, const void *param, size_t size);
esp_err_t esp_lcd_panel_io_rx_param(esp_lcd_panel_io_handle_t io, int cmd, void *param, size_t size);
esp_err_t esp_lcd_panel_io_tx_color(esp_lcd_panel_io_handle_t io, int cmd, const void *color, size_t size);
typedef struct {
  uint32_t dev_addr, scl_speed_hz;
  void *on_color_trans_done, *user_ctx;
  size_t control_phase_bytes;
  unsigned dc_bit_offset;
  int lcd_cmd_bits, lcd_param_bits;
  struct { unsigned dc_low_on_data : 1, disable_control_phase : 1; } flags;
} esp_lcd_panel_io_i2c_config_t;
esp_err_t esp_lcd_new_panel_io_i2c(int bus, const esp_lcd_panel_io_i2c_config_t *config, esp_lcd_panel_io_handle_t *io);

// Panel interface
typedef struct esp_lcd_panel_t esp_lcd_panel_t;
typedef esp_lcd_panel_t *esp_lcd_panel_handle_t;
struct esp_lcd_panel_t {
  esp_err_t (*reset)(esp_lcd_panel_t *);
  esp_err_t (*init)(esp_lcd_panel_t *);
  esp_err_t (*del)(esp_lcd_panel_t *);
  esp_err_t (*draw_bitmap)(esp_lcd_panel_t *, int, int, int, int, const void *);
  esp_err_t (*mirror)(esp_lcd_panel_t *, bool, bool);
  esp_err_t (*swap_xy)(esp_lcd_panel_t *, bool);
  esp_err_t (*set_gap)(esp_lcd_panel_t *, int, int);
  esp_err_t (*invert_color)(esp_lcd_panel_t *, bool);
  esp_err_t (*disp_on_off)(esp_lcd_panel_t *, bool);
  esp_err_t (*disp_sleep)(esp_lcd_panel_t *, bool);
};
typedef enum { LCD_RGB_ELEMENT_ORDER_RGB, LCD_RGB_ELEMENT_ORDER_BGR } lcd_rgb_element_order_t;
typedef struct {
  lcd_rgb_element_order_t rgb_ele_order;
  int data_endian;
  uint32_t bits_per_pixel;
  gpio_num_t reset_gpio_num;
  void *vendor_config;
  struct { unsigned reset_active_high : 1; } flags;
} esp_lcd_panel_dev_config_t;
#define esp_lcd_panel_reset(p) (p)->reset(p)
#define esp_lcd_panel_init(p) (p)->init(p)
#define esp_lcd_panel_del(p) (p)->del(p)
#define esp_lcd_panel_draw_bitmap(p, ...) (p)->draw_bitmap(p, __VA_ARGS__)
#define esp_lcd_panel_mirror(p, x, y) (p)->mirror(p, x, y)
#define esp_lcd_panel_set_gap(p, x, y) (p)->set_gap(p, x, y)
#define esp_lcd_panel_invert_color(p, on) (p)->invert_color(p, on)
#define esp_lcd_panel_disp_on_off(p, on) (p)->disp_on_off(p, on)
#define esp_lcd_panel_disp_sleep(p, on) ((p)->disp_sleep ? (p)->disp_sleep(p, on) : ESP_ERR_NOT_SUPPORTED)
enum { LCD_CMD_SWRESET = 0x01, LCD_CMD_SLPIN = 0x10, LCD_CMD_SLPOUT = 0x11, LCD_CMD_INVOFF = 0x20, LCD_CMD_INVON = 0x21,
       LCD_CMD_DISPOFF = 0x28, LCD_CMD_DISPON = 0x29, LCD_CMD_CASET = 0x2A, LCD_CMD_RASET = 0x2B, LCD_CMD_RAMWR = 0x2C,
       LCD_CMD_MADCTL = 0x36, LCD_CMD_COLMOD = 0x3A,
       LCD_CMD_BGR_BIT = 1 << 3, LCD_CMD_MV_BIT = 1 << 5, LCD_CMD_MX_BIT = 1 << 6, LCD_CMD_MY_BIT = 1 << 7 };

// Touch interface (esp_lcd_touch 1.2.1)
#define CONFIG_ESP_LCD_TOUCH_MAX_POINTS 5
typedef struct esp_lcd_touch_s esp_lcd_touch_t;
typedef esp_lcd_touch_t *esp_lcd_touch_handle_t;
typedef void (*esp_lcd_touch_interrupt_callback_t)(esp_lcd_touch_handle_t);
typedef struct {
  uint16_t x_max, y_max;
  gpio_num_t rst_gpio_num, int_gpio_num;
  struct { unsigned reset : 1, interrupt : 1; } levels;
  struct { unsigned swap_xy : 1, mirror_x : 1, mirror_y : 1; } flags;
  esp_lcd_touch_interrupt_callback_t interrupt_callback;
} esp_lcd_touch_config_t;
struct esp_lcd_touch_s {
  esp_err_t (*read_data)(esp_lcd_touch_handle_t);
  bool (*get_xy)(esp_lcd_touch_handle_t, uint16_t *, uint16_t *, uint16_t *, uint8_t *, uint8_t);
  esp_err_t (*get_track_id)(esp_lcd_touch_handle_t, uint8_t *, uint8_t);
  esp_err_t (*del)(esp_lcd_touch_handle_t);
  esp_lcd_touch_config_t config;
  esp_lcd_panel_io_handle_t io;
  struct {
    uint8_t points;
    struct { uint8_t track_id; uint16_t x, y, strength; } coords[CONFIG_ESP_LCD_TOUCH_MAX_POINTS];
    portMUX_TYPE lock;
  } data;
};
#define heap_caps_calloc(n, size, caps) calloc(n, size)
#define esp_lcd_touch_register_interrupt_callback(tp, cb) ESP_OK
#define esp_lcd_touch_del(tp) (tp)->del(tp)
static inline esp_err_t esp_lcd_touch_enter_sleep(esp_lcd_touch_handle_t tp) {
  ESP_LOGE("TP", "Sleep mode not supported!");
  return ESP_FAIL;
}
static inline int i2c_get_bus_handle(void) { return 0; }
#ifdef __cplusplus
}
#endif
