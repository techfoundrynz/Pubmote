// Writes tests/golden/rtc_pads.txt: register and bits of every RTC pad, from
// ESP-IDF's rtc_io_desc.
#include "hal/rtc_io_periph.h"
#include <stdio.h>

int main(void) {
  for (int gpio = 0; gpio <= 21; ++gpio) {
    const rtc_io_desc_t *pad = &rtc_io_desc[gpio];
    printf("%d %08x %08x %u %08x %08x %08x %08x %08x\n", gpio, (unsigned)pad->reg, (unsigned)pad->mux,
           (unsigned)pad->func, (unsigned)pad->ie, (unsigned)pad->pullup, (unsigned)pad->pulldown,
           (unsigned)pad->slpsel, (unsigned)pad->hold_force);
  }
}
