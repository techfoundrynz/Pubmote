// Writes tests/golden/base/psram_timing.txt: what ESP-IDF makes of every possible result of the PSRAM tuning.
//
//   T=$IDF/components/esp_hw_support/mspi/mspi_timing_tuning
//   sed -n '/^static void s_find_max_consecutive_success_points/,/^}/p' $T/mspi_timing_tuning.c > idf.inc
//   sed -n '/^static uint32_t s_select_best_tuning_config_dtr/,/^}/p' $T/port/esp32s3/mspi_timing_by_mspi_delay.c >> idf.inc
//   sed -n '/^#define __GET_TUNING/,/^$/p; /^#define .*GET_TUNING_CONFIG(core/p; /^#define MSPI_TIMING_PSRAM_.*160M.*80M_DTR/p' \
//     $T/port/esp32s3/mspi_timing_tuning_configs.h > tables.inc
//   gcc -w -I. firmware/tests/tools/psram_timing_golden.c
//   ./a.out > firmware/tests/golden/base/psram_timing.txt
//
// First the settings. Then three hex digits for each set of good settings, 64 sets in a line: the length of the
// longest row, its last setting and the chosen one.
#include <inttypes.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define MSPI_TIMING_CONFIG_NUM_MAX 20
#define MSPI_TIMING_CORE_CLOCK_MHZ 160
#define ESP_DRAM_LOGW(...)
#define ESP_DRAM_LOGD(...)
typedef struct {
  uint8_t spi_din_mode, spi_din_num, extra_dummy_len;
} mspi_timing_tuning_param_t;
typedef struct {
  mspi_timing_tuning_param_t tuning_config_table[MSPI_TIMING_CONFIG_NUM_MAX];
  uint32_t available_config_num, default_config_id;
} mspi_timing_config_t;
static struct {
  uint32_t sweep_test_nums;
} s_tuning_cfg_drv = {1};

#include "tables.inc"
#include "idf.inc"

int main(void) {
  static const mspi_timing_config_t config =
      MSPI_TIMING_PSRAM_GET_TUNING_CONFIG(MSPI_TIMING_CORE_CLOCK_MHZ, 80, DTR_MODE);
  const uint32_t count = config.available_config_num;
  for (uint32_t n = 0; n < count; n++) {
    const mspi_timing_tuning_param_t *p = &config.tuning_config_table[n];
    printf("%u,%u,%u%c", p->spi_din_mode, p->spi_din_num, p->extra_dummy_len, n + 1 < count ? ' ' : '\n');
  }
  for (uint32_t good = 0; good < 1u << count; good++) {
    uint32_t array[MSPI_TIMING_CONFIG_NUM_MAX], length, end;
    for (uint32_t n = 0; n < count; n++) array[n] = good >> n & 1;
    s_find_max_consecutive_success_points(array, count, &length, &end);
    uint32_t best = s_select_best_tuning_config_dtr(&config, length, end, NULL, false);
    printf("%x%x%x%c", length, end, best, good % 64 == 63 ? '\n' : ' ');
  }
}
