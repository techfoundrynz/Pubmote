// Runs the real panel.cpp with the real drivers and prints what they do to the hardware.
#include "display/panel.h"
#include "remote/display.h"
#include "shim.h"
#include <stdarg.h>

struct shim_io { bool i2c; uint32_t address; };
static uint32_t now_ms;
static int touch_step;

extern "C" {
const char *esp_err_to_name(esp_err_t err) { return err ? "error" : "ESP_OK"; }
void shim_log(char level, const char *tag, const char *format, ...) {
  char text[256];
  va_list args;
  va_start(args, format);
  vsnprintf(text, sizeof text, format, args);
  va_end(args);
  printf("log %c %s: %s\n", level, tag, text);
}
void vTaskDelay(uint32_t ms) { now_ms += ms; }
static void pin(int n, const char *what) { printf("%u pin %d %s\n", now_ms, n, what); }
esp_err_t gpio_config(const gpio_config_t *c) {
  for (int n = 0; n < 64; ++n)
    if (c->pin_bit_mask >> n & 1)
      pin(n, c->mode == GPIO_MODE_OUTPUT ? "output" : c->intr_type == GPIO_INTR_NEGEDGE ? "input falling" : "input");
  return ESP_OK;
}
esp_err_t gpio_reset_pin(int n) { return pin(n, "reset"), ESP_OK; }
esp_err_t gpio_set_direction(int n, gpio_mode_t m) { return pin(n, m == GPIO_MODE_OUTPUT ? "direction output" : "?"), ESP_OK; }
esp_err_t gpio_set_level(int n, uint32_t level) { return pin(n, level ? "high" : "low"), ESP_OK; }
esp_err_t gpio_isr_handler_remove(int) { return ESP_OK; }
esp_err_t ledc_timer_config(const ledc_timer_config_t *c) {
  printf("pwm timer %d %u Hz %d bit\n", c->timer_num, c->freq_hz, c->duty_resolution);
  return ESP_OK;
}
esp_err_t ledc_channel_config(const ledc_channel_config_t *c) {
  printf("pwm channel %d timer %d pin %d duty %u\n", c->channel, c->timer_sel, c->gpio_num, c->duty);
  return ESP_OK;
}
static uint32_t duty;
esp_err_t ledc_set_duty(int, int, uint32_t value) { return duty = value, ESP_OK; }
esp_err_t ledc_update_duty(int, int channel) { return printf("pwm duty %d %u\n", channel, duty), ESP_OK; }

static spi_bus_config_t bus;
static bool quad;
esp_err_t spi_bus_initialize(int, const spi_bus_config_t *c, int) { return bus = *c, ESP_OK; }
esp_err_t spi_bus_free(int) { return ESP_OK; }
esp_err_t esp_lcd_new_panel_io_spi(int, const esp_lcd_panel_io_spi_config_t *c, esp_lcd_panel_io_handle_t *io) {
  static shim_io panel{false, 0};
  quad = c->flags.quad_mode;
  if (c->spi_mode != 0 || c->lcd_cmd_bits != (quad ? 32 : 8) || c->lcd_param_bits != 8) abort();
  printf("bus clk %d cs %d dc %d data %d %d %d %d hz %u\n", bus.sclk_io_num, c->cs_gpio_num, c->dc_gpio_num,
         bus.data0_io_num, bus.data1_io_num, bus.data2_io_num, bus.data3_io_num, c->pclk_hz);
  return *io = &panel, ESP_OK;
}
esp_err_t esp_lcd_panel_io_del(esp_lcd_panel_io_handle_t) { return ESP_OK; }
esp_err_t esp_lcd_new_panel_io_i2c(int, const esp_lcd_panel_io_i2c_config_t *c, esp_lcd_panel_io_handle_t *io) {
  static shim_io touch;
  touch = {true, c->dev_addr};
  if (c->scl_speed_hz != 100000 || c->lcd_cmd_bits != 8 || !c->flags.disable_control_phase) abort();
  return *io = &touch, ESP_OK;
}
static void header(esp_lcd_panel_io_handle_t io, const char *what, int cmd) {
  printf("%u %s ", now_ms, what);
  if (io->i2c) printf("%02x:%02x", io->address, cmd & 0xFF);
  else if (quad) printf("%08x", (unsigned)cmd);
  else printf("%02x", cmd & 0xFF);
}
esp_err_t esp_lcd_panel_io_tx_param(esp_lcd_panel_io_handle_t io, int cmd, const void *param, size_t size) {
  header(io, io->i2c ? "i2c-write" : "write", cmd);
  for (size_t i = 0; i < size; ++i) printf(" %02x", ((const uint8_t *)param)[i]);
  puts("");
  return ESP_OK;
}
// The answers of the touch controllers; the Rust test has the same table.
static const uint8_t cst816s[][5] = {{0, 0, 0, 0, 0}, {1, 0x80, 100, 0x01, 23}, {3, 0x0F, 1, 0xF2, 2}, {0, 0, 0, 0, 0}};
static const uint8_t ft5x06[][31] = {
    {0},
    {1, 0x81, 0x05, 0x12, 0x34},
    {2, 0x00, 10, 0x00, 20, 0, 0, 0x81, 30, 0x11, 40, 0, 0},
    {5, 0, 1, 0, 2, 0, 0, 0, 3, 0, 4, 0, 0, 0, 5, 0, 6, 0, 0, 0, 7, 0, 8, 0, 0, 0xFF, 9, 0xFF, 10, 0, 0},
    {6, 1, 1, 1, 1},
    {0}};
static const uint8_t cst9217[][10] = {{0x06, 0x12, 0x34, 0x56, 0, 1, 0xAB}, {0x06, 1, 2, 3, 0, 1, 0},
                                      {0x00, 1, 2, 3, 0, 1, 0xAB},          {0x06, 9, 8, 7, 0, 0x82, 0xAB},
                                      {0x06, 9, 8, 7, 0, 0x80, 0xAB}};
esp_err_t esp_lcd_panel_io_rx_param(esp_lcd_panel_io_handle_t io, int cmd, void *param, size_t size) {
  uint8_t *out = (uint8_t *)param;
  header(io, io->i2c ? "i2c-read" : "read", cmd);
  if (io->i2c && cmd == -1) printf("(no register)");
  printf(" %u\n", (unsigned)size);
  if (!io->i2c) {
    for (size_t i = 0; i < size; ++i) out[i] = uint8_t(0x33 + i * 0x11);
  }
#if TP_CST816S
  else if (cmd == 0xA7) out[0] = 0xB5;
  else memcpy(out, cst816s[touch_step], size);
#elif TP_FT3168
  else memcpy(out, ft5x06[touch_step] + (cmd - 2), size);
#elif TP_CST9217
  else if (size == 4) for (size_t i = 0; i < 4; ++i) out[i] = uint8_t(0x10 * (i + 1) + 5);
  else memcpy(out, cst9217[touch_step], size);
#endif
  return ESP_OK;
}
esp_err_t esp_lcd_panel_io_tx_color(esp_lcd_panel_io_handle_t io, int cmd, const void *, size_t size) {
  header(io, "color", cmd);
  printf(" %u\n", (unsigned)size);
  return ESP_OK;
}
} // extern "C"

static bool done(esp_lcd_panel_io_handle_t, esp_lcd_panel_io_event_data_t *, void *) { return false; }

int main() {
  printf("board %s\n", BOARD);
  if (panel_init(done, nullptr) != ESP_OK) abort();
  printf("gap %d %d\n",
#ifdef PANEL_X_GAP
         PANEL_X_GAP,
#else
         0,
#endif
#ifdef PANEL_Y_GAP
         PANEL_Y_GAP
#else
         0
#endif
  );
  puts("step draw");
  const int w = HOR_RES, h = VER_RES;
  const int windows[][4] = {{0, 0, w, 14}, {0, 14, w, 28}, {2, 14, 4, 28}, {2, 28, 4, 30}, {0, h - 2, w, h}, {0, h - 2, w, h}};
  for (auto &r : windows) panel_handle()->draw_bitmap(panel_handle(), r[0], r[1], r[2], r[3], &r);
  puts("step brightness 0");
  display_set_bl_level(0);
  puts("step brightness 200");
  display_set_bl_level(200);
  puts("step hbm on");
  display_set_hbm(true);
  puts("step brightness 100");
  display_set_bl_level(100);
  puts("step hbm off");
  display_set_hbm(false);
#if TOUCH_ENABLED
  puts("step touch");
#if TP_CST816S
  const int reads = sizeof cst816s / sizeof *cst816s;
#elif TP_FT3168
  const int reads = sizeof ft5x06 / sizeof *ft5x06;
#else
  const int reads = sizeof cst9217 / sizeof *cst9217;
#endif
  for (touch_step = 0; touch_step < reads; ++touch_step) {
    uint16_t x[5] = {}, y[5] = {};
    uint8_t count = 0;
    auto touch = panel_touch_handle();
    touch->read_data(touch);
    touch->get_xy(touch, x, y, nullptr, &count, 5);
    printf("contacts");
    for (int i = 0; i < count; ++i) printf(" %u,%u", x[i], y[i]);
    puts("");
  }
#endif
  puts("step off");
  display_off();
  puts("step deinit");
  panel_deinit();
}
