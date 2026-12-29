ENTRY(_start)
MEMORY
{
  iram (rwx) : ORIGIN = 0x40380000, LENGTH = 0x30000
  /* SRAM1 seen through the data bus. The first 192 KiB of it are the code above. */
  dram (rw) : ORIGIN = 0x3FCC0000, LENGTH = 0x30000
}
SECTIONS
{
  .vectors : { *(.vectors) } > iram
  .text : { *(.literal .literal.* .text .text.*) } > iram
  .rodata : { *(.rodata .rodata.* .srodata .srodata.*) . = ALIGN(8); __init_start = .; KEEP(*(.init_array .init_array.* .ctors .ctors.*)) __init_end = .; } > dram
  .tls (NOLOAD) : { *(.tdata .tdata.* .tbss .tbss.*) } > dram
  .data : { *(.data .data.*) } > dram
  .bss : { . = ALIGN(4); _bss_start = .; *(.bss .bss.* COMMON) . = ALIGN(16); _tls = .; . += 256; . = ALIGN(4); _bss_end = .; } > dram
  __heap_start = .;
  __heap_end = 0x3FCE8000;
  _stack_top = 0x3FCEFFF0;
}
