ENTRY(_start)
SECTIONS {
    . = 0x00100000;
    .text : { *(.text.start) *(.text*) }
    . = ALIGN(16);
    .rodata : { *(.rodata*) *(.srodata*) }
    . = ALIGN(16);
    .data : { *(.data*) *(.sdata*) }
    . = ALIGN(16);
    __bss_start = .;
    .bss : { *(.bss*) *(.sbss*) *(COMMON) }
    . = ALIGN(16);
    __bss_end = .;
    __heap_start = .;
    __heap_end = 0x01E00000;
    __stack_top = 0x01F00000;
}
