#!/bin/sh
# Per-chip blinky builds for L052/U031/C031 (cortex-m0plus, soft float).
set -eu
TC="$HOME/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-"
cd "$(dirname "$0")"
build() { # name flashlen ramlen stacktop label iopenr apbenr2
  name=$1; flash=$2; ram=$3; sp=$4; label=$5; io=$6; apb=$7
  ld="link_$name.ld"
  cat > "$ld" <<EOLD
ENTRY(_start)
MEMORY { FLASH (rx) : ORIGIN = 0x08000000, LENGTH = $flash
         RAM (rwx) : ORIGIN = 0x20000000, LENGTH = $ram }
SECTIONS {
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .data : { *(.data*) } > RAM AT > FLASH
    .bss : { *(.bss*) } > RAM
}
EOLD
  "$TC"gcc -mcpu=cortex-m0plus -mthumb -mfloat-abi=soft -O2 -g \
    -ffreestanding -nostdlib -DSTACK_TOP=$sp -DCHIP_LABEL="\"$label\"" \
    -DIOPENR_OFF=$io -DAPBENR2_OFF=$apb \
    startup.c main.c -nostdlib -T "$ld" -lgcc -Wl,-gc-sections -o "blinky_$name.elf"
  "$TC"objcopy -O binary "blinky_$name.elf" "blinky_$name.bin"
  echo "built $name $(stat -c%s blinky_$name.bin) B"
}
build l052 64K 8K 0x20002000 L052 0x2C 0x34
build u031 64K 12K 0x20003000 U031 0x4C 0x60
build c031 32K 12K 0x20003000 C031 0x34 0x40
