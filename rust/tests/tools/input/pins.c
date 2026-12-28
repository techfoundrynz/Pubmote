// Results and texts of the pin checks.
#include "rt.h"
#include <stdarg.h>
typedef int esp_err_t, adc_unit_t, adc_channel_t, gpio_num_t;
#define ESP_OK 0
#define ESP_FAIL -1
#define ESP_ERR_INVALID_ARG 0x102
#define GPIO_NUM_MAX 49
#define BIT64(n) (1ULL << (n))
#define VALID (0x1FFFFFFFFFFFFULL & ~(0xFULL << 22))
#define GPIO_IS_VALID_GPIO(n) ((n) >= 0 && (n) < 64 && (VALID >> (n) & 1))
#define rtc_gpio_is_valid_gpio(n) ((n) >= 0 && (n) <= 21)
#define CONFIG_IDF_TARGET_ESP32S3 1
enum { ADC_UNIT_1, ADC_UNIT_2 };
static esp_err_t adc_oneshot_io_to_channel(int io, adc_unit_t *unit, adc_channel_t *channel) {
  if (io < 1 || io > 20)
    return ESP_FAIL;
  *unit = io > 10;
  *channel = (io - 1) % 10;
  return ESP_OK;
}
static esp_err_t adc_oneshot_channel_to_io(adc_unit_t unit, adc_channel_t channel, int *io) {
  *io = channel + 1 + unit * 10;
  return ESP_OK;
}
// The initial mask and the pins of quad flash and PSRAM chip select (spi_flash, esp_psram).
static uint64_t esp_gpio_reserve(uint64_t mask) { return ~VALID | 0x7FULL << 26; }
#define INPUT_PIN_DISABLED -1
typedef struct InputPinSettings { int8_t js_x_gpio, js_y_gpio, btn1_gpio; uint8_t btn1_active_level; } InputPinSettings;
#include "pins.inc"

static uint64_t text(uint64_t h, const char *s) {
  while (*s)
    h = fnv(h, (uint8_t)*s++);
  return fnv(h, '\n');
}
int main(void) {
  printf("masks %016llx %016llx %016llx %016llx\n", (unsigned long long)input_pins_adc_capable_mask(),
         (unsigned long long)input_pins_reserved_mask(), (unsigned long long)input_pins_assignable_mask(),
         (unsigned long long)input_pins_button_capable_mask());
  uint32_t seed = 1;
  char buf[256];
  for (int block = 0; block < 40; block++) {
    uint64_t h = FNV_START;
    for (int i = 0; i < 1000; i++) {
      uint32_t a = lcg(&seed), b = lcg(&seed);
      int span = block & 1 ? 54 : 24;
      InputPinSettings p = {(int)(a % span) - 2, (int)((a >> 8) % span) - 2, (int)((a >> 16) % span) - 2, b % 16 ? b & 1 : 2};
      buf[0] = 0;
      input_pins_validate(&p, buf, sizeof buf);
      h = text(h, buf);
      if (i < 5)
        printf("check %d %d %d %d %s\n", p.js_x_gpio, p.js_y_gpio, p.btn1_gpio, p.btn1_active_level, buf);
      input_pins_warnings(&p, buf, sizeof buf);
      h = text(h, buf);
      if (i < 5)
        printf("warn %s\n", buf);
    }
    printf("hash %d %016llx\n", block, (unsigned long long)h);
  }
  return 0;
}
