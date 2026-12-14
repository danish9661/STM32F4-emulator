ENTRY(_start)
MEMORY
{
    SFLASH (rx) : ORIGIN = 0x08000000, LENGTH = 64K
    NSFLASH (rx) : ORIGIN = 0x08010000, LENGTH = 960K
}
SECTIONS
{
    .vectors : { KEEP(*(.vectors)) } > SFLASH
    .s_text : { *(.s_text) } > SFLASH
    .veneer : { *(.veneer) } > SFLASH
    .ns_text : { *(.ns_text) } > NSFLASH
    .rodata : { *(.rodata) } > NSFLASH
}
