// Frames of the LED animation under random commands, and the colour tables behind it.
#include "rt.h"
#include <setjmp.h>
#define atomic_int int // one task here
#define atomic_load(p) (*(p))
static int atomic_exchange(int *p, int v) {
  int old = *p;
  *p = v;
  return old;
}
typedef int esp_err_t;
#define ESP_OK 0
#define ESP_FAIL -1
#define ESP_ERROR_CHECK(x) (void)(x)
#define ESP_LOGI(...) (void)0
#define ESP_LOGW(...) (void)0
#define ESP_LOGE(...) (void)0
#define esp_err_to_name(e) ""
#define LED_ENABLED 1
#define LED_COUNT 1
#define LED_DATA 1
#include "remote/led.h"
typedef void *TaskHandle_t, *led_strip_handle_t, *esp_timer_handle_t;
typedef int StaticTask_t, StackType_t;
typedef struct { int strip_gpio_num, max_leds, color_component_format, led_model; struct { int invert_out; } flags; } led_strip_config_t;
typedef struct { int clk_src, resolution_hz; struct { int with_dma; } flags; } led_strip_rmt_config_t;
typedef struct { void (*callback)(void *); void *arg; int dispatch_method; const char *name; bool skip_unhandled_events; } esp_timer_create_args_t;
#define LED_STRIP_COLOR_COMPONENT_FMT_GRB 0
#define LED_MODEL_WS2812 0
#define RMT_CLK_SRC_DEFAULT 0
#define ESP_TIMER_TASK 0
#define led_strip_new_rmt_device(a, b, c) (*(c) = (void *)1, 0)
#define led_strip_set_pixel(s, i, r, g, b) (shown = (r) << 16 | (g) << 8 | (b), 0)
#define led_strip_refresh(s) 0
#define led_strip_clear(s) 0
#define led_strip_del(s) 0
#define esp_timer_create(a, b) 0
#define esp_timer_start_once(a, b) 0
#define esp_timer_delete(a) 0
#define create_psram_task(...) ((void *)1)
#define register_startup_cb(cb) (void)0
#define vTaskDelete(x) (void)0
#define pdMS_TO_TICKS(x) (x)
static uint32_t shown;
static int64_t now_us;
static int64_t esp_timer_get_time(void) { return now_us; }
static struct { int led_mode; uint32_t theme_color; } device;
#define settings_get_device() device
static jmp_buf done;
static void frame_done(void);
#define vTaskDelay(ms) frame_done()
#include "led.inc"

static uint32_t seed = 1;
static uint64_t hash = FNV_START;
static int frames;
static void frame_done(void) {
  hash = fnv(hash, shown);
  if (frames % 997 == 0)
    printf("frame %d %06lx\n", frames, (unsigned long)shown);
  if (++frames % 5000 == 0) {
    printf("frames %d %016llx\n", frames, (unsigned long long)hash);
    if (frames == 100000)
      longjmp(done, 1);
  }
  now_us += 10000 + lcg(&seed) % 300;
  uint32_t k = lcg(&seed);
  if (k % 23)
    return;
  uint32_t arg = lcg(&seed);
  switch ((k >> 8) % 8) {
  case 0: led_set_effect_solid(arg & 0xffffff); break;
  case 1: led_set_effect_pulse(arg & 0xffffff); break;
  case 2: led_set_effect_rainbow(); break;
  case 3: led_set_effect_none(); break;
  case 4: case 5: led_set_effect_charging((int)(arg % 4) - 1); break;
  case 6: led_set_brightness(arg); break;
  case 7: device.led_mode = arg % 4 ? LED_MODE_SOLID : LED_MODE_OFF; break;
  }
}
int main(void) {
  for (int b = 0; b < 256; b++) {
    uint64_t h = FNV_START;
    for (int c = 0; c < 256; c++) {
      RGB x = adjustBrightness((RGB){c, 0, 0}, b / 255.0);
      h = fnv(h, x.r);
    }
    printf("gamma %d %016llx\n", b, (unsigned long long)h);
  }
  led_strip = (void *)1;
  device.led_mode = LED_MODE_SOLID;
  led_set_effect_charging(LED_CHARGING_ACTIVE);
  for (int b = 255; b > 0; b -= 100) {
    uint64_t h = FNV_START;
    brightness_level = b;
    for (now_us = 0; now_us < 2000000; now_us += 7) {
      apply_led_effect();
      h = fnv(h, shown);
    }
    printf("breath %d %016llx\n", b, (unsigned long long)h);
  }
  brightness_level = 255;
  led_set_effect_charging(LED_CHARGING_NONE);
  last_displayed_color = (RGB){0, 0, 0};
  transition_start_color = (RGB){0, 0, 0};
  transition_start_time = 0;
  now_us = 0;
  if (!setjmp(done))
    led_task(NULL);
  return 0;
}
