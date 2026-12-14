/* STM32G474RETx memory map.
 *
 * Sizes verified from on-disk ST sources (Arduino core 2.12.0):
 *  - boards.txt NUCLEO_G474RE: upload.maximum_size=524288 (512K flash),
 *    upload.maximum_data_size=131072 (128K SRAM total).
 *  - stm32g474xx.h: FLASH up to 512 kB @0x08000000, SRAM1 up to 80K
 *    @0x20000000, SRAM2 16K @0x20014000 (112K... 96K contiguous);
 *    the remaining 32K is CCMRAM @0x10000000.
 * This blinky uses only FLASH + the contiguous SRAM1+SRAM2 span
 * (96K); the emulator board record declares flat 128K RAM (the same
 * flattening precedent as F407's SRAM+CCM).
 */
ENTRY(_start)

_estack = 0x2001c000;

MEMORY
{
    FLASH (rx) : ORIGIN = 0x08000000, LENGTH = 512K
    RAM (rwx)  : ORIGIN = 0x20000000, LENGTH = 112K
}

SECTIONS
{
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .data : { *(.data*) } > RAM AT > FLASH
    .bss : { *(.bss*) } > RAM
}
