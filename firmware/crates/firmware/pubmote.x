/* The `linkall.x` and `esp32s3.x` of esp-bootloader-esp-idf 0.7.0 with another stack section. There the boot
   context, later the idle context of core 0, gets all internal RAM that the statics leave free. Here it gets
   8 KB, and the rest is heap. The RAM that the bootloader used follows directly, so both make one block. */
INCLUDE "esp_hal_config.x"
INCLUDE "memory.x"
INCLUDE "alias.x"
INCLUDE "exception.x"

SECTIONS {
  .rotext_dummy (NOLOAD) :
  {
    /* Read-only data and code are in the same flash pages. Leaves room for the data in front of the code. */
    . = ALIGN(ALIGNOF(.rodata));
    . = ALIGN(ALIGNOF(.rodata.wifi));
    . = . + SIZEOF(.flash.appdesc);
    . = . + SIZEOF(.rodata);
    . = . + SIZEOF(.rodata.wifi);
    /* 0x20 for the headers in the image. */
    . = ALIGN(0x10000) + 0x20;
    _rotext_reserved_start = .;
  } > ROTEXT
}
INSERT BEFORE .text;

SECTIONS {
  /* The same RAM has two addresses, for code and for data. Leaves room for the code in front of the data. */
  .rwdata_dummy (NOLOAD) : ALIGN(4)
  {
    . = . + SIZEOF(.vectors) + _rwtext_len;
  } > RWDATA
}
INSERT BEFORE .data;

SECTIONS {
  INCLUDE "rwtext.x"
  INCLUDE "rwdata.x"
}
INCLUDE "rodata.x"
INCLUDE "text.x"
INCLUDE "rtc_fast.x"
INCLUDE "rtc_slow.x"
SECTIONS {
  .stack (NOLOAD) : ALIGN(16)
  {
    _stack_end = ABSOLUTE(.);
    _stack_end_cpu0 = ABSOLUTE(.);
    . = . + 8K;
    _stack_start = ABSOLUTE(.);
    _stack_start_cpu0 = ABSOLUTE(.);
  } > RWDATA
}
INCLUDE "dram2.x"
INCLUDE "dcache_reclaimed.x"
INCLUDE "metadata.x"
INCLUDE "eh_frame.x"

INCLUDE "hal-defaults.x"
INCLUDE "esp_idf_boot.x"

_pm_heap_start = _stack_start;
_pm_heap_end = ORIGIN(dram2_seg) + LENGTH(dram2_seg);
ASSERT(ORIGIN(dram2_seg) == ORIGIN(RWDATA) + LENGTH(RWDATA), "The heap must be one block");
ASSERT(SIZEOF(.dram2_uninit) + SIZEOF(.dram2_uninit.bss) == 0, "This memory belongs to the heap");
ASSERT(_pm_heap_end - _pm_heap_start > 192K, "Too little internal RAM is left for the heap");

/* The end of the code that `code_ram` copies to PSRAM. */
_pm_text_end = ADDR(.text) + SIZEOF(.text);
