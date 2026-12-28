// Writes tests/golden/wake_ulp_program.txt with ESP-IDF's own macro assembler
// (ulp_macro.c) and the program text of wake_button_sampler.c.
#include "esp_err.h"
#include "esp32s3/ulp.h"
#include "remote/wake_button_sampler.h"
#include "soc/rtc_cntl_reg.h"
#include "soc/rtc_io_reg.h"
#include <stdio.h>
#include <string.h>
#define SAMPLE_COUNT 50
#define SAMPLE_RESULT_WORD 126
#define SAMPLE_COUNT_WORD 127
uint32_t rtc_slow_memory[128];

int main(void) {
  for (int gpio = 0; gpio <= 21; ++gpio) {
    for (int active_level = 0; active_level <= 1; ++active_level) {
#include "wake_ulp_program.inc"
      size_t words = sizeof(program) / sizeof(program[0]);
      memset(rtc_slow_memory, 0, sizeof(rtc_slow_memory));
      if (ulp_process_macros_and_load(0, program, &words) != ESP_OK)
        return 1;
      printf("%d %d", gpio, active_level);
      for (size_t i = 0; i < words; ++i)
        printf(" %08x", (unsigned)rtc_slow_memory[i]);
      printf("\n");
    }
  }
}
