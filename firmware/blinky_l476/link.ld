/* STM32L476RG memory map.
 * Sizes: STM32L476RG = 1 MB flash, 128 KB SRAM (datasheet; CMSIS
 * stm32l476xx.h FLASH "up to 1 MB", SRAM1_BASE @0x20000000).
 * _estack = end of SRAM = 0x20020000.
 */
ENTRY(_start)

_estack = 0x20020000;

MEMORY
{
    FLASH (rx) : ORIGIN = 0x08000000, LENGTH = 1024K
    RAM (rwx)  : ORIGIN = 0x20000000, LENGTH = 128K
}

SECTIONS
{
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .data : { *(.data*) } > RAM AT > FLASH
    .bss : { *(.bss*) } > RAM
}
