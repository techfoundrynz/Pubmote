// Writes tests/golden/rtc_pads.txt: register and bits of every RTC pad, from ESP-IDF's rtc_io_desc.
//
//   C=$IDF/components
//   gcc -w -I$C/esp_common/include -I$C/esp_hal_gpio/include -I$C/soc/esp32s3/include -I$C/soc/esp32s3/register \
//     firmware/tests/tools/rtc_pads_golden.c $C/esp_hal_gpio/esp32s3/rtc_io_periph.c -o rtc_pads
//   ./rtc_pads > firmware/tests/golden/rtc_pads.txt
//
// Tested with ESP-IDF 6.1.1. The columns: GPIO, register, then the bits that `printf` below names.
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
