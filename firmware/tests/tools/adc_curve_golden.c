// Writes tests/golden/base/adc_curve.txt: millivolts of ESP-IDF's curve fitting at 12 dB, for all raw values.
//
//   mkdir -p stub/esp_private stub/esp_adc stub/hal
//   (cd stub; touch esp_types.h esp_err.h esp_log.h esp_check.h esp_heap_caps.h esp_efuse_rtc_calib.h
//    touch adc_cali_interface.h esp_private/adc_share_hw_ctrl.h esp_adc/adc_cali_scheme.h hal/adc_types.h)
//   gcc -w -Istub -I$IDF/components/soc/esp32s3/include -I$IDF/components/esp_adc firmware/tests/tools/adc_curve_golden.c
//   ./a.out > firmware/tests/golden/base/adc_curve.txt
//
// A line holds the ADC unit, the raw value at 850 mV from the eFuse, a hash (FNV-1a) of the 4096 results, and
// every 512th result.
#include <assert.h>
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef int esp_err_t;
typedef enum { ADC_UNIT_1, ADC_UNIT_2 } adc_unit_t;
typedef int adc_atten_t, adc_channel_t, adc_bitwidth_t;
typedef struct {
  adc_unit_t unit_id;
  adc_channel_t chan;
  adc_atten_t atten;
  adc_bitwidth_t bitwidth;
} adc_cali_curve_fitting_config_t;
typedef struct scheme {
  esp_err_t (*raw_to_voltage)(void *, int, int *);
  void *context;
} *adc_cali_handle_t;
enum { ESP_OK, ESP_ERR_NO_MEM, ESP_ERR_INVALID_ARG, ESP_ERR_NOT_SUPPORTED, ADC_BITWIDTH_DEFAULT = 0 };
#define ADC_CALI_SCHEME_CURVE_FITTING_SUPPORTED 1
#define ESP_EFUSE_ADC_CALIB_VER_MIN 1
#define ESP_EFUSE_ADC_CALIB_VER_MAX 2
#define ESP_LOGV(...)
#define ESP_RETURN_ON_FALSE(condition, error, ...) \
  if (!(condition)) return error
#define heap_caps_calloc(count, size, caps) calloc(count, size)

static uint32_t reference;
static int esp_efuse_rtc_calib_get_ver(void) { return 1; }
static esp_err_t esp_efuse_rtc_calib_get_cal_voltage(int version, uint32_t unit, int atten, uint32_t *digi, uint32_t *mv) {
  *digi = reference;
  *mv = 850; // As in components/efuse/esp32s3/esp_efuse_rtc_calib.c.
  return ESP_OK;
}
static esp_err_t adc_cali_new_scheme(void *convert, void *unused, void *delete, void *context, adc_cali_handle_t *out) {
  *out = malloc(sizeof **out);
  (*out)->raw_to_voltage = convert;
  (*out)->context = context;
  return ESP_OK;
}
static esp_err_t adc_cali_delete_scheme(adc_cali_handle_t handle) { return ESP_OK; }

#include "adc_cali_curve_fitting.c"
#include "esp32s3/curve_fitting_coefficients.c"

int main(void) {
  static const uint32_t references[] = {1, 700, 1500, 1700, 1850, 1933, 2047, 2200, 4095};
  for (int unit = ADC_UNIT_1; unit <= ADC_UNIT_2; unit++)
    for (int n = 0; n < sizeof references / sizeof *references; n++) {
      reference = references[n];
      adc_cali_handle_t handle;
      adc_cali_curve_fitting_config_t config = {.unit_id = unit, .atten = 3, .bitwidth = 12};
      assert(adc_cali_create_scheme_curve_fitting(&config, &handle) == ESP_OK);
      uint32_t hash = 0x811c9dc5;
      int shown[8];
      for (int raw = 0; raw < 4096; raw++) {
        int mv;
        handle->raw_to_voltage(handle->context, raw, &mv);
        for (int byte = 0; byte < 4; byte++) hash = (hash ^ (uint8_t)(mv >> (8 * byte))) * 0x01000193;
        if (raw % 512 == 511) shown[raw / 512] = mv;
      }
      printf("%d %" PRIu32 " %08" PRIx32, unit + 1, reference, hash);
      for (int i = 0; i < 8; i++) printf(" %d", shown[i]);
      puts("");
    }
}
