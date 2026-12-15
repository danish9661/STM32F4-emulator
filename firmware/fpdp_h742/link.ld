/* STM32H742II memory map — see firmware/blinky_h742/link.ld.
 * FLASH 2M @0x08000000; DTCMRAM 128K @0x20000000 (.data/.bss);
 * stack top = end of AXI SRAM (0x24080000, driver extra_ram). */
ENTRY(_start)

_estack = 0x24080000;

MEMORY
{
    FLASH (rx) : ORIGIN = 0x08000000, LENGTH = 2048K
    RAM (rwx)  : ORIGIN = 0x20000000, LENGTH = 128K
}

SECTIONS
{
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .data : { *(.data*) } > RAM AT > FLASH
    .bss : { *(.bss*) } > RAM
}
