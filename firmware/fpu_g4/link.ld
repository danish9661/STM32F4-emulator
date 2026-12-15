/* Smallest common denominator of G491RE (512K/112K), G431KB
 * (128K/32K) and L432KC (256K/64K): the guest is a few KB, so the
 * 128K flash / 32K RAM window fits every chip's board record. */
ENTRY(_start)

_estack = 0x20008000;

MEMORY
{
    FLASH (rx) : ORIGIN = 0x08000000, LENGTH = 128K
    RAM (rwx)  : ORIGIN = 0x20000000, LENGTH = 32K
}

SECTIONS
{
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .data : { *(.data*) } > RAM AT > FLASH
    .bss : { *(.bss*) } > RAM
}
