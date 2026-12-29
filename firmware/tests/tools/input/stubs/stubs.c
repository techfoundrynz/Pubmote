#include "stubs.h"
#include <stdarg.h>
int64_t clock_us;
__attribute__((weak)) void log_line(char level, const char *tag, const char *format, ...) {
  va_list args;
  va_start(args, format);
  printf("log %c (%ld) %s: ", level, (long)(clock_us / 1000), tag);
  vprintf(format, args);
  putchar('\n');
  va_end(args);
}
__attribute__((weak)) void trace(const char *format, ...) {
  va_list args;
  va_start(args, format);
  printf("%ld ", (long)(clock_us / 1000));
  vprintf(format, args);
  putchar('\n');
  va_end(args);
}
struct stub_timer {
  void (*callback)(void *);
  void *arg;
  int64_t due, period;
  bool used, on;
};
static struct stub_timer timers[8];
void timers_clear(void) { memset(timers, 0, sizeof timers); }
esp_err_t esp_timer_create(const esp_timer_create_args_t *args, esp_timer_handle_t *out) {
  for (int i = 0; i < 8; i++)
    if (!timers[i].used) {
      timers[i] = (struct stub_timer){.callback = args->callback, .arg = args->arg, .used = true};
      *out = &timers[i];
      return ESP_OK;
    }
  abort();
}
esp_err_t esp_timer_start_once(esp_timer_handle_t t, uint64_t us) {
  t->due = clock_us + us;
  t->period = 0;
  t->on = true;
  return ESP_OK;
}
esp_err_t esp_timer_start_periodic(esp_timer_handle_t t, uint64_t us) {
  esp_timer_start_once(t, us);
  t->period = us;
  return ESP_OK;
}
esp_err_t esp_timer_stop(esp_timer_handle_t t) {
  t->on = false;
  return ESP_OK;
}
esp_err_t esp_timer_delete(esp_timer_handle_t t) {
  t->used = t->on = false;
  return ESP_OK;
}
void clock_run(uint32_t us) {
  int64_t end = clock_us + us;
  for (;;) {
    struct stub_timer *next = NULL;
    for (int i = 0; i < 8; i++)
      if (timers[i].on && timers[i].due <= end && (!next || timers[i].due < next->due))
        next = &timers[i];
    if (!next)
      break;
    if (next->due > clock_us)
      clock_us = next->due;
    next->on = next->period != 0;
    next->due += next->period;
    next->callback(next->arg);
  }
  if (end > clock_us)
    clock_us = end;
}
