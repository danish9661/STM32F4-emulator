/* STM32WB55RG (CM4 application core) memory map.
 *
 * Sizes verified from on-disk ST sources (Arduino core 2.12.0):
 *  - stm32wb55xx.h: FLASH "up to 1 MB"; SRAM1 192K @0x20000000,
 *    SRAM2A 32K @0x20030000, SRAM2B 32K @0x20038000 (256K contiguous).
 *  - ST ldscript (stm32wb55xx_flash_cm4.ld) + boards.txt
 *    P_NUCLEO_WB55RG: CM4 user flash = 512K (maximum_size 524288),
 *    _estack = 0x20030000 (end of SRAM1; SRAM2 is the shared/backup
 *    region the ST template reserves, so the CM4 stack tops SRAM1).
 * This blinky uses only FLASH + SRAM1; RAM below declares SRAM1.
 */
ENTRY(_start)

_estack = 0x20030000;

MEMORY
{
    FLASH (rx) : ORIGIN = 0x08000000, LENGTH = 512K
    RAM (rwx)  : ORIGIN = 0x20000000, LENGTH = 192K
}

SECTIONS
{
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .data : { *(.data*) } > RAM AT > FLASH
    .bss : { *(.bss*) } > RAM
}
