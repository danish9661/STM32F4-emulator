/* STM32H743ZI memory map (sizes from ST sources, Arduino core 2.12.0):
 *  - stm32h743xx.h: FLASH 2 MB @0x08000000; ITCMRAM 64K @0x00000000;
 *    DTCMRAM 128K @0x20000000; RAM_D1 (AXI SRAM) 512K @0x24000000;
 *    RAM_D2 288K @0x30000000; RAM_D3 64K @0x38000000.
 *  - ST ldscript template (STM32H743ZITx): _estack = end of RAM_D1.
 * This blinky uses FLASH (2M, boards.txt NUCLEO_H743ZI maximum_size
 * 2097152) + DTCMRAM for .data/.bss; the stack top lives in AXI SRAM
 * and is provided by the driver's extra_ram window. RAM below
 * declares DTCMRAM only.
 */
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
