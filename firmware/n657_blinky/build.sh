#!/bin/sh
# STM32N657X0 synthetic blinky build (XSPI app window + AXISRAM).
set -eu
TC="$HOME/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-"
cd "$(dirname "$0")/../.."
ld="link_n657_blinky.ld"
cat > "$ld" <<EOF
ENTRY(_start)
MEMORY { FLASH (rx) : ORIGIN = 0x70000000, LENGTH = 2M
         RAM (rwx) : ORIGIN = 0x34000000, LENGTH = 2M }
SECTIONS {
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .data : { *(.data*) } > RAM AT > FLASH
    .bss : { *(.bss*) } > RAM
}
EOF
"$TC"gcc -mcpu=cortex-m55 -mthumb -mfpu=fpv5-sp-d16 -mfloat-abi=hard -O2 -g \
  -ffreestanding -nostdlib -I firmware/n657_blinky -DSTACK_TOP=0x34200000u \
  firmware/n657_blinky/startup.c firmware/n657_blinky/main.c \
  -mcpu=cortex-m55 -mthumb -mfpu=fpv5-sp-d16 -mfloat-abi=hard -nostdlib \
  -T "$ld" -Wl,-gc-sections -o "firmware/n657_blinky/n657_blinky.elf"
"$TC"objcopy -O binary "firmware/n657_blinky/n657_blinky.elf" \
  "firmware/n657_blinky/n657_blinky.bin"
echo "built n657_blinky $(stat -c%s firmware/n657_blinky/n657_blinky.bin) B"
