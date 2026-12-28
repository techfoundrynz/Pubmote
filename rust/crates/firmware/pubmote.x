/* The `linkall.x` of esp-bootloader-esp-idf with one more section. It must come before `esp32s3.x`,
   because `INSERT` moves everything since the previous `INSERT`. */
INCLUDE "esp_hal_config.x"
INCLUDE "memory.x"
INCLUDE "alias.x"

/* The boot context, later the idle context of core 0, gets an 8 KB stack at the end of RAM. By default
   it gets everything that the statics leave free. That memory goes to the heap instead. */
SECTIONS {
  .pm_heap (NOLOAD) : ALIGN(16)
  {
    _pm_heap_start = ABSOLUTE(.);
    . = ORIGIN(RWDATA) + LENGTH(RWDATA) - 8K;
    _pm_heap_end = ABSOLUTE(.);
  } > RWDATA
}
INSERT AFTER .noinit;

INCLUDE "esp32s3.x"
INCLUDE "hal-defaults.x"
INCLUDE "esp_idf_boot.x"

/* The end of the code that `code_ram` copies to PSRAM. */
_pm_text_end = ADDR(.text) + SIZEOF(.text);

ASSERT(_pm_heap_end - _pm_heap_start > 128K, "Less than 128 KB of internal RAM is left for the heap");
