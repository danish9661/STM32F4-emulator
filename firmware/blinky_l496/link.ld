/* STM32L496ZG memory map.
 * Sizes: STM32L496ZG = 1 MB flash, 320 KB SRAM (Arduino core
 * 2.12.0 boards.txt NUCLEO_L496ZG 1048576/327680).
 * _estack = end of SRAM = 0x20050000.
 */
ENTRY(_start)

_estack = 0x20050000;

MEMORY
{
    FLASH (rx) : ORIGIN = 0x08000000, LENGTH = 1024K
    RAM (rwx)  : ORIGIN = 0x20000000, LENGTH = 320K
}

SECTIONS
{
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .data : { *(.data*) } > RAM AT > FLASH
    .bss : { *(.bss*) } > RAM
}
