// convert_adc_to_axis() and powf() of the C firmware.
#include "rt.h"
#include "axis.inc" // convert_adc_to_axis() cut out of remoteinputs.c

static const int RANGES[][3] = {{0, 2048, 4095},   {300, 2000, 3800}, {0, 1850, 4095},   {1200, 2050, 2900},
                                {100, 3000, 4000}, {2048, 2048, 2048}, {0, 10, 4095},    {0, 4095, 4095},
                                {4095, 2048, 0},   {0, 2047, 4096},   {17, 1801, 3333}, {-1, 1000, -1}};
static const int DEADBANDS[] = {0, 1, 10, 37, 120, 511, 2100};
static const float EXPOS[] = {0.5f, 1.0f, 1.05f, 1.1f, 1.15f, 1.25f, 1.5f, 1.7f, 2.0f, 2.2f, 2.5f, 3.0f, 3.5f, 5.0f, 10.0f};
#define N(a) (sizeof(a) / sizeof(a[0]))

int main(void) {
  // One hash over all 4096 readings, inverted and not, per calibration.
  for (size_t r = 0; r < N(RANGES); r++)
    for (size_t d = 0; d < N(DEADBANDS); d++)
      for (size_t e = 0; e < N(EXPOS); e++) {
        uint64_t h = FNV_START;
        for (int adc = 0; adc < 4096; adc++)
          for (int invert = 0; invert < 2; invert++)
            h = fnv(h, bits_of(convert_adc_to_axis(adc, RANGES[r][0], RANGES[r][1], RANGES[r][2], DEADBANDS[d], EXPOS[e], invert)));
        printf("sweep %d %d %d %d %08lx %016llx\n", RANGES[r][0], RANGES[r][1], RANGES[r][2], DEADBANDS[d],
               (unsigned long)bits_of(EXPOS[e]), (unsigned long long)h);
      }
  // Single values, to find the cause when a hash differs.
  for (int adc = 0; adc < 4096; adc += 13)
    printf("value %d %08lx\n", adc, (unsigned long)bits_of(convert_adc_to_axis(adc, 300, 2000, 3800, 37, 1.7f, false)));
  // powf over random bit patterns, so also subnormal numbers, infinities and NaN.
  uint32_t seed = 1;
  for (int block = 0; block < 32; block++) {
    uint64_t h = FNV_START;
    for (int i = 0; i < 65536; i++) {
      uint32_t x = lcg(&seed), y = lcg(&seed);
      if (block & 1) { // the range the stick uses
        x = 0x3f800000 - (x & 0x07ffffff);
        y = 0x3f800000 + (y & 0x01ffffff);
      }
      h = fnv(h, bits_of(powf(from_bits(x), from_bits(y))));
    }
    printf("powf %d %016llx\n", block, (unsigned long long)h);
  }
  return 0;
}
