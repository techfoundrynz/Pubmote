#include <assert.h>
#include <math.h>
#include <stdbool.h>
#include <stdio.h>

#include "stick_axis.inc"

int main(void) {
  // A normal calibration reaches both ends and is neutral around the centre
  assert(convert_adc_to_axis(100, 100, 2000, 4000, 50, 1, false) == -1);
  assert(convert_adc_to_axis(4000, 100, 2000, 4000, 50, 1, false) == 1);
  assert(convert_adc_to_axis(4000, 100, 2000, 4000, 50, 1, true) == -1);
  assert(convert_adc_to_axis(2049, 100, 2000, 4000, 50, 1, false) == 0);
  assert(convert_adc_to_axis(3025, 100, 2000, 4000, 50, 1, false) == 0.5f);
  assert(convert_adc_to_axis(3025, 100, 2000, 4000, 50, 2, false) == 0.25f);

  // No travel beyond the deadband on one side: that side is neutral, the other one still works
  for (int adc = 0; adc <= 4095; adc++) {
    for (int expo = 1; expo <= 2; expo++) {
      const float upper = convert_adc_to_axis(adc, 100, 2000, 2050, 50, expo, false);
      assert(adc > 2000 ? upper == 0 : upper >= -1 && upper <= 0);
      const float inside = convert_adc_to_axis(adc, 100, 2000, 2010, 50, expo, false);
      assert(adc > 2000 ? inside == 0 : inside >= -1 && inside <= 0);
      const float lower = convert_adc_to_axis(adc, 1950, 2000, 4000, 50, expo, false);
      assert(adc <= 2000 ? lower == 0 : lower >= 0 && lower <= 1);
      assert(convert_adc_to_axis(adc, 0, 0, 0, 0, expo, false) == 0);
    }
  }
  assert(convert_adc_to_axis(100, 100, 2000, 2050, 50, 1, false) == -1);

  puts("stick axis tests passed");
  return 0;
}
