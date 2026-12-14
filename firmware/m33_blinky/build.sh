#!/bin/sh
# Per-chip NS-only M33 blinky builds (U575/U585/H563/H573/L552/L562).
set -eu
TC="$HOME/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-"
cd "$(dirname "$0")/../.."
build() { # name flashlen ramlen stacktop [USART_NEW]
  name=$1; flash=$2; ram=$3; sp=$4; unew=${5:-}
  ld="link_$name.ld"
  cat > "$ld" <<EOF
ENTRY(_start)
MEMORY { FLASH (rx) : ORIGIN = 0x08000000, LENGTH = $flash
         RAM (rwx) : ORIGIN = 0x20000000, LENGTH = $ram }
SECTIONS {
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .data : { *(.data*) } > RAM AT > FLASH
    .bss : { *(.bss*) } > RAM
}
EOF
  "$TC"gcc -mcpu=cortex-m33 -mthumb -mfpu=fpv5-sp-d16 -mfloat-abi=hard -O2 -g \
    -ffreestanding -nostdlib -I firmware/m33_blinky -DSTACK_TOP=$sp ${unew:+$unew} \
    firmware/m33_blinky/startup.c firmware/m33_blinky/main.c \
    -mcpu=cortex-m33 -mthumb -mfpu=fpv5-sp-d16 -mfloat-abi=hard -nostdlib \
    -T "$ld" -Wl,-gc-sections -o "firmware/m33_blinky/m33_blinky_$name.elf"
  "$TC"objcopy -O binary "firmware/m33_blinky/m33_blinky_$name.elf" \
    "firmware/m33_blinky/m33_blinky_$name.bin"
  echo "built $name $(stat -c%s firmware/m33_blinky/m33_blinky_$name.bin) B"
}
build u575 2M 768K 0x200C0000 "-DUSART_NEW=1"
build u585 2M 768K 0x200C0000 "-DUSART_NEW=1"
build h563 2M 640K 0x200A0000 "-DUSART_NEW=1"
build h573 2M 640K 0x200A0000 "-DUSART_NEW=1"
build l552 512K 192K 0x20030000 "-DUSART_NEW=1"
build l562 512K 192K 0x20030000 "-DUSART_NEW=1"
