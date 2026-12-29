// PWM calls of the buzzer task under random commands.
#include "rt.h"
#include <setjmp.h>
typedef int esp_err_t;
#define ESP_OK 0
#define ESP_FAIL -1
#define ESP_ERROR_CHECK(x) (void)(x)
#define ESP_LOGI(...) (void)0
#define ESP_LOGW(...) (void)0
#define BUZZER_ENABLED 1
#define BUZZER_PWM 48
#include "remote/buzzer.h"
#include "remote/tones.h"
typedef void *TaskHandle_t;
typedef int StaticTask_t, StackType_t;
typedef struct { int speed_mode, timer_num, duty_resolution, freq_hz, clk_cfg; } ledc_timer_config_t;
typedef struct { int gpio_num, speed_mode, channel, intr_type, timer_sel, duty; } ledc_channel_config_t;
enum { LEDC_CHANNEL_1, LEDC_TIMER_1, LEDC_TIMER_10_BIT, LEDC_LOW_SPEED_MODE, LEDC_AUTO_CLK, LEDC_INTR_DISABLE };
static uint64_t hash = FNV_START;
static int lines;
static void out(char kind, int value) {
  if (lines++ < 600)
    printf("%c %d\n", kind, value);
  hash = fnv(fnv(hash, kind), value);
}
#define ledc_channel_config(c) out('c', (c)->duty)
#define ledc_timer_config(t) out('f', (t)->freq_hz)
#define ledc_set_duty(m, c, d) out('d', d)
#define ledc_update_duty(m, c) (void)0
#define create_psram_task(...) ((void *)1)
#define vTaskDelete(x) (void)0
#define pdMS_TO_TICKS(x) (x)
enum { STARTUP_SOUND_DISABLED, STARTUP_SOUND_BEEP, STARTUP_SOUND_MELODY };
static struct { int startup_sound; } device;
#define settings_get_device() device
static void (*startup_cb)(void);
#define register_startup_cb(cb) (startup_cb = cb)
static jmp_buf done;
static void tick_done(int ms);
#define vTaskDelay(ms) tick_done(ms)
#include "buzzer.inc"

static BuzzerNote notes[4][16];
static uint32_t seed = 1;
static int ticks;
static void tick_done(int ms) {
  out('t', ms);
  if (++ticks == 40000)
    longjmp(done, 1);
  uint32_t k = lcg(&seed);
  if (k % 19)
    return;
  uint32_t arg = lcg(&seed);
  switch ((k >> 8) % 9) {
  case 0: buzzer_stop(); break;
  case 1: buzzer_set_pattern(arg % 3); break;
  case 2: buzzer_set_tone(arg % 5 ? 80 + arg % 3000 : 0, (int)((arg >> 16) % 700) - 50); break;
  case 3: buzzer_set_tone(NOTE_C5, 500); break;
  case 4: device.startup_sound = arg % 3; startup_cb(); break;
  default: {
    BuzzerNote *n = notes[k >> 14 & 3];
    buzzer_stop(); // the caller stops before it changes the notes
    int count = arg % 17;
    for (int i = 0; i < count; i++) {
      uint32_t v = lcg(&seed);
      n[i] = (BuzzerNote){v % 4 ? 80 + v % 5 * 100 : 0, 1 + (v >> 8) % 120};
    }
    buzzer_play_sequence(n, count, arg >> 8 & 1);
  }
  }
  out('p', buzzer_sequence_playing());
}
int main(void) {
  buzzer_init();
  if (!setjmp(done))
    buzzer_task(NULL);
  printf("hash %d %016llx\n", lines, (unsigned long long)hash);
  return 0;
}
