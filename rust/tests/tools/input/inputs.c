// The stick task, the button with its callbacks and the input router, driven by random input.
#include "stubs.h"
#include <setjmp.h>
#include <stdarg.h>

static uint64_t hash = FNV_START;
static int lines, line_limit;
static void put(const char *s) {
  for (const char *c = s; *c; c++)
    hash = fnv(hash, (uint8_t)*c);
  hash = fnv(hash, '\n');
  if (lines++ < line_limit)
    puts(s);
}
static void event(const char *format, ...) {
  char buf[200];
  int n = snprintf(buf, sizeof buf, "%lld ", (long long)(clock_us / 1000));
  va_list args;
  va_start(args, format);
  vsnprintf(buf + n, sizeof buf - n, format, args);
  va_end(args);
  put(buf);
}
void log_line(char level, const char *tag, const char *format, ...) {
  char buf[160];
  va_list args;
  va_start(args, format);
  vsnprintf(buf, sizeof buf, format, args);
  va_end(args);
  event("%c %s", level, buf);
}

// ESP-IDF
#define ESP_ERROR_CHECK(x) (void)(x)
#define ESP_GOTO_ON_FALSE(a, err, label, tag, ...) do { if (!(a)) { ret = err; goto label; } } while (0)
#define ESP_RETURN_ON_FALSE(a, err, tag, ...) do { if (!(a)) return err; } while (0)
#define ESP_RETURN_ON_ERROR(a, tag, ...) do { if (a) return ESP_FAIL; } while (0)
#define ESP_ERR_NO_MEM 0x101
#define ESP_ERR_INVALID_STATE 0x103
#define ESP_ERR_NOT_FOUND 0x105
#define IRAM_ATTR
// Power save, which we do not use.
#define ESP_INTR_FLAG_IRAM 0
typedef int gpio_int_type_t;
typedef void (*gpio_isr_t)(void *);
#define gpio_intr_disable(n) ESP_FAIL
#define gpio_intr_enable(n) ESP_FAIL
#define gpio_isr_handler_add(...) ESP_FAIL
#define gpio_isr_handler_remove(n) ESP_FAIL
#define gpio_set_intr_type(...) ESP_FAIL
#define gpio_wakeup_enable(...) ESP_FAIL
#define gpio_wakeup_disable(n) ESP_FAIL
#define gpio_install_isr_service(f) ESP_FAIL
#define esp_sleep_enable_gpio_wakeup() ESP_FAIL
#define portMUX_TYPE int
#define portMUX_INITIALIZER_UNLOCKED 0
#define portENTER_CRITICAL(x) (void)0
#define portEXIT_CRITICAL(x) (void)0
#define portENTER_CRITICAL_ISR(x) (void)0
#define portEXIT_CRITICAL_ISR(x) (void)0
#define BIT64(n) (1ULL << (n))
#define GPIO_NUM_MAX 49
#define GPIO_IS_VALID_GPIO(n) ((n) >= 0 && (n) < 49)
#define rtc_gpio_is_valid_gpio(n) ((n) <= 21)
#define rtc_gpio_hold_dis(n) 0
#define rtc_gpio_pullup_dis(n) event("rtc pullup off %d", n)
#define rtc_gpio_pulldown_dis(n) event("rtc pulldown off %d", n)
#define gpio_reset_pin(n) (event("reset pin %d", n), ESP_OK)
enum { GPIO_INTR_DISABLE, GPIO_PULLUP_ENABLE, GPIO_PULLUP_DISABLE, GPIO_PULLDOWN_ENABLE, GPIO_PULLDOWN_DISABLE, GPIO_INTR_LOW_LEVEL, GPIO_INTR_HIGH_LEVEL };
typedef struct { uint64_t pin_bit_mask; int mode, pull_up_en, pull_down_en, intr_type; } gpio_config_t;
#define gpio_config(c) (event("config %llx up %d", (c)->pin_bit_mask, (c)->pull_up_en == GPIO_PULLUP_ENABLE), ESP_OK)
#define __containerof(ptr, type, member) ((type *)((char *)(ptr) - offsetof(type, member)))
static bool pressed;
static int active_level;
#define gpio_get_level(n) (pressed ? active_level : !active_level)
#define CONFIG_BUTTON_PERIOD_TIME_MS 5
#define CONFIG_BUTTON_DEBOUNCE_TICKS 2
#define CONFIG_BUTTON_SHORT_PRESS_TIME_MS 180
#define CONFIG_BUTTON_LONG_PRESS_TIME_MS 1000
#define CONFIG_BUTTON_LONG_PRESS_HOLD_SERIAL_TIME_MS 20
#define BUTTON_VER_MAJOR 4
#define BUTTON_VER_MINOR 2
#define BUTTON_VER_PATCH 1

typedef int adc_unit_t, adc_channel_t;
typedef int *adc_oneshot_unit_handle_t;
enum { ADC_UNIT_1, ADC_UNIT_2 };
#define ADC_CHANNEL_0 0
static int adc1, adc2, adc_channel_config;
static adc_oneshot_unit_handle_t adc1_handle = &adc1, adc2_handle = &adc2;
static esp_err_t adc_oneshot_io_to_channel(int io, adc_unit_t *unit, adc_channel_t *channel) {
  if (io < 1 || io > 20)
    return ESP_FAIL;
  *unit = io > 10;
  *channel = (io - 1) % 10;
  return ESP_OK;
}
#define adc_oneshot_channel_to_io(u, c, io) ESP_FAIL
#define adc_oneshot_config_channel(h, c, cfg) (event("adc config %d", (int)(c)), ESP_OK)
static esp_err_t adc_oneshot_read(adc_oneshot_unit_handle_t unit, adc_channel_t channel, int *value);
#define esp_gpio_reserve(m) 0ULL

typedef void *TaskHandle_t;
typedef int BaseType_t;
#define pdPASS 1
#define esp_task_wdt_add(t) (event("wdt add"), ESP_OK)
#define esp_task_wdt_reset() ESP_OK
#define esp_task_wdt_delete(t) event("wdt delete")
static bool stick_started;
#define xTaskCreatePinnedToCore(f, n, s, a, p, h, c) (event("create %s %d %d %d", n, s, p, c), stick_started = true, *(h) = (void *)1, pdPASS)
static jmp_buf stick_ended;
#define vTaskDelete(t) longjmp(stick_ended, 1)
// Ends at a tick boundary, as in FreeRTOS.
static void stick_delay(int ticks);
#undef vTaskDelay
#define vTaskDelay(n) stick_delay(n)
static uint64_t get_current_time_ms(void) { return clock_us / 1000; }

// The rest of the firmware
#include "remote/settings_types.h"
static InputPinSettings live_pins = {.js_x_gpio = 3, .js_y_gpio = 12, .btn1_gpio = 16, .btn1_active_level = 0};
static CalibrationSettings live_calibration;
#define settings_get_pins() live_pins
#define settings_get_calibration() live_calibration
#define settings_save_input_pins(p) ESP_OK
#define settings_reset_calibration(c, x, y) event("reset calibration %d %d", x, y)
#define settings_publish_input(p, c) (live_pins = *(p), event("publish"))
#define ui_set_input_support(on) event("ui input %d", on)
#define esp_err_to_name(e) ""
static bool pocket;
#define is_pocket_mode_enabled() pocket
#define reset_sleep_timer() event("activity")
#define haptic_vibrate(p) event("vibrate %d", p)
#define ui_dispatch_activate() event("activate")
#define ui_dispatch_activate_edge(down) event("activate edge %d", down)
#include "haptic/haptic_patterns.h"

#include "remote/input_router.h"
#include "remote/remoteinputs.h"
#include "button_types.h"
#include "iot_button.h"
#include "button_gpio.h"
#include "button_interface.h"
#define TAG TAG_BUTTON
#include "iot_button.inc"
#undef TAG
#define TAG TAG_BUTTON_GPIO
#define BTN_GPIO
#include "button_gpio.inc"
#undef TAG
#include "input_router.inc"
#include "remoteinputs.inc"

static uint32_t seed = 1;

// Actions 0 to 5 as handlers. Some change the bindings, as the screens do.
static void claim(InputAction a);
#define HANDLER(n) static void handler_##n(void) { event("action %d", n); if (lcg(&seed) % 7 == 0) claim(n); }
HANDLER(0) HANDLER(1) HANDLER(2) HANDLER(3) HANDLER(4) HANDLER(5)
static const input_action_cb_t handlers[] = {handler_0, handler_1, handler_2, handler_3, handler_4, handler_5};
static InputRepeat random_repeat(void) {
  uint32_t v = lcg(&seed);
  return v % 3 ? input_repeat(v % 5 * 60, (v >> 8) % 5 * 45) : INPUT_ONCE;
}
static void claim(InputAction a) {
  InputRepeat r = random_repeat();
  input_router_claim(a, lcg(&seed) % 4 ? handlers[a] : NULL, r);
}
static void change_router(uint32_t k) {
  uint32_t arg = lcg(&seed);
  switch (k % 5) {
  case 0: input_router_restore_defaults(); break;
  case 1: input_router_claim_board_forwarding(); break;
  case 2: { InputRepeat r = random_repeat(); input_router_set_default(arg % 6, arg & 64 ? handlers[arg % 6] : NULL, r); break; }
  default: claim(arg % 6);
  }
}
static bool on_down(void) { bool r = lcg(&seed) % 4 == 0; event("down cb %d", r); return r; }
static bool on_up(void) { bool r = lcg(&seed) % 4 == 0; event("up cb %d", r); return r; }
static bool on_hold(void) { bool r = lcg(&seed) % 4 == 0; event("hold cb %d", r); return r; }

static void router(void) {
  float x = 0, y = 0;
  for (int i = 0; i < 100000; i++) {
    clock_run(1000 + lcg(&seed) % 30000);
    uint32_t k = lcg(&seed);
    if (k % 40 == 0)
      change_router(k >> 8);
    pocket = (k >> 20) % 8 == 0;
    // Mostly small steps, sometimes the exact middle.
    uint32_t v = lcg(&seed);
    x = v % 29 == 0 ? 0 : v % 31 == 0 ? ((int)(v >> 8) % 201 - 100) / 100.0f : x;
    y = v % 23 == 0 ? 0 : v % 37 == 0 ? ((int)(v >> 8) % 201 - 100) / 100.0f : y;
    input_router_poll_stick(x, y);
    hash = fnv(hash, input_router_forwards_to_board());
  }
}

static void button(void) {
  uint32_t next = 50;
  int bounces = 0;
  active_level = live_pins.btn1_active_level;
  buttons_init();
  for (int i = 0; i < 6; i++) {
    input_router_set_default(i, handlers[i], INPUT_ONCE);
    input_router_claim(i, handlers[i], INPUT_ONCE);
  }
  for (uint32_t ms = 0; ms < 2000000; ms++) {
    if (ms == next) {
      pressed = !pressed;
      uint32_t k = lcg(&seed), v = k >> 8;
      if (bounces == 0 && k % 3 == 0)
        bounces = 2 + v % 3 * 2;
      if (bounces > 0) {
        bounces--;
        next += 1 + v % 12;
      }
      else if (k % 8 == 1)
        next += 900 + v % 900;
      else if (k % 8 < 4)
        next += 350 + v % 100;
      else
        next += 20 + v % 230;
      if (k % 50 == 7)
        change_router(v);
      if (k % 50 == 8)
        register_primary_button_cb(v % 3, v % 3 == 0 ? on_down : v % 3 == 1 ? on_up : on_hold);
      if (k % 50 == 9)
        unregister_primary_button_cb(v % 3);
      event("level %d", pressed);
    }
    clock_run(1000);
    hash = fnv(hash, remote_data.bt_c);
  }
  buttons_deinit();
}

static int adc_error, loops;
static uint16_t raw[2];
static esp_err_t adc_oneshot_read(adc_oneshot_unit_handle_t unit, adc_channel_t channel, int *value) {
  uint32_t k = lcg(&seed);
  clock_run(k % 97 == 0 ? k >> 8 & 0x3fff : 30 + (k >> 8) % 40);
  int axis = unit == &adc2;
  if (k % 11 == 0)
    raw[axis] = (k >> 12) % 4096;
  else if (k % 5 == 0)
    raw[axis] = (raw[axis] + (k >> 12) % 9) % 4096;
  if (k % 61 == 0)
    return 0x107;
  *value = raw[axis];
  return ESP_OK;
}
static void stick_delay(int ticks) {
  hash = fnv(fnv(hash, bits_of(remote_data.js_x)), bits_of(remote_data.js_y));
  hash = fnv(fnv(hash, joystick_data.x), joystick_data.y);
  event("delay %d", ticks);
  clock_run((clock_us / 1000 + ticks) * 1000 - clock_us);
  uint32_t k = lcg(&seed);
  if (k % 200 == 0) {
    uint32_t a = lcg(&seed), b = lcg(&seed);
    live_calibration = (CalibrationSettings){.x_min = a % 600, .x_max = 3500 + a % 596, .y_min = b % 500, .y_max = 3400 + b % 696,
                                        .x_center = 1800 + (a >> 16) % 500, .y_center = 1800 + (b >> 16) % 500,
                                        .deadband = k >> 8 & 127, .invert_x = a >> 30 & 1, .invert_y = b >> 30 & 1,
                                        .expo = 1.0f + (k >> 16) % 20 * 0.1f};
  }
  if (++loops % 5000 == 0)
    thumbstick_should_run = false;
}
static void stick(void) {
  live_calibration = (CalibrationSettings){.x_max = 4095, .y_max = 4095, .x_center = 2046, .y_center = 2046, .deadband = 10, .expo = 1};
  for (int run = 0; run < 8; run++) {
    live_pins.js_x_gpio = run % 4 == 1 ? -1 : run == 6 ? 40 : 3;
    live_pins.js_y_gpio = run % 4 == 2 ? -1 : 12;
    thumbstick_init();
    if (!setjmp(stick_ended))
      thumbstick_task(NULL);
    thumbstick_stop();
    event("stopped %08lx %08lx", (unsigned long)bits_of(remote_data.js_x), (unsigned long)bits_of(remote_data.js_y));
  }
  live_pins.js_x_gpio = live_pins.js_y_gpio = -1;
  thumbstick_init();
}
static void section(const char *name, void (*run)(void), int limit) {
  lines = 0;
  line_limit = limit;
  hash = FNV_START;
  clock_us = 0;
  seed = 1;
  printf("begin %s\n", name);
  run();
  printf("end %s %d %016llx\n", name, lines, (unsigned long long)hash);
}
int main(void) {
  section("router", router, 300);
  section("button", button, 900);
  live_pins.btn1_active_level = 1;
  section("button_high", button, 100);
  section("stick", stick, 300);
  return 0;
}
