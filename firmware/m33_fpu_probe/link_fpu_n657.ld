ENTRY(_start)
MEMORY { FLASH (rx) : ORIGIN = 0x70000000, LENGTH = 2M
         RAM (rwx) : ORIGIN = 0x34000000, LENGTH = 2M }
SECTIONS {
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .data : { *(.data*) } > RAM AT > FLASH
    .bss : { *(.bss*) } > RAM
}
