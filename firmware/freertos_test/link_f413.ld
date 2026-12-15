ENTRY(_start)

MEMORY
{
    FLASH (rx) : ORIGIN = 0x08000000, LENGTH = 1536K
    RAM (rwx)  : ORIGIN = 0x20000000, LENGTH = 320K
}

SECTIONS
{
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .data : { *(.data*) } > RAM AT > FLASH
    .bss : { *(.bss*) } > RAM
    /* Test-only globals kept out of the low .bss so they never collide
       with FreeRTOS kernel statics (which the linker places at 0x20000000+).
       MUST sit above the 40 KB ucHeap (0x20000100..0x2000A100) PLUS all task
       TCBs/stacks that FreeRTOS carves out of ucHeap (grows upward), or the
       task stacks will scribble over these globals.  Placed 8K below the
       RAM top (the MSP stack top) so every family link works: at the
       stock 128K RAM this is exactly 0x2001E000 as before; smaller-RAM
       fams (f401) stay in bounds, larger-RAM fams sit higher. */
    .testvars (ORIGIN(RAM) + LENGTH(RAM) - 0x2000) (NOLOAD) : { KEEP(*(.testvars)) } > RAM
}
