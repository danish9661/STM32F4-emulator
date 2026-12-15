#!/bin/sh
# Per-chip NS FPU probe builds (U575/U585/H563/H573/L552/L562 Cortex-M33
# + N657X0 Cortex-M55): prints exact VFP bit patterns; harness
# site/test_m33fpu.mjs asserts "M33FPU ... PASS" per chip.
set -eu
TC="$HOME/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-"
cd "$(dirname "$0")/../.."
build() { # name cpu flashlen ramlen stacktop flashbase usartaddr [rambase]
  name=$1; cpu=$2; flash=$3; ram=$4; sp=$5; fbase=$6; usart=$7; rbase=${8:-0x20000000}
  ld="firmware/m33_fpu_probe/link_fpu_$name.ld"
  cat > "$ld" <<EOF
ENTRY(_start)
MEMORY { FLASH (rx) : ORIGIN = $fbase, LENGTH = $flash
         RAM (rwx) : ORIGIN = $rbase, LENGTH = $ram }
SECTIONS {
    .vectors : { KEEP(*(.vectors)) } > FLASH
    .text : { *(.text*) *(.rodata*) } > FLASH
    .data : { *(.data*) } > RAM AT > FLASH
    .bss : { *(.bss*) } > RAM
}
EOF
  "$TC"gcc -mcpu=$cpu -mthumb -mfpu=fpv5-sp-d16 -mfloat-abi=hard -O2 -g \
    -ffreestanding -nostdlib -I firmware/m33_fpu_probe -DSTACK_TOP=$sp \
    -DUSART_BASE_ADDR=$usart \
    firmware/m33_fpu_probe/startup.c firmware/m33_fpu_probe/main.c \
    -mcpu=$cpu -mthumb -mfpu=fpv5-sp-d16 -mfloat-abi=hard -nostdlib \
    -T "$ld" -Wl,-gc-sections -o "firmware/m33_fpu_probe/m33_fpu_$name.elf"
  "$TC"objcopy -O binary "firmware/m33_fpu_probe/m33_fpu_$name.elf" \
    "firmware/m33_fpu_probe/m33_fpu_$name.bin"
  echo "built $name $(stat -c%s firmware/m33_fpu_probe/m33_fpu_$name.bin) B"
}
build u575 cortex-m33 2M 768K 0x200C0000u 0x08000000 0x40013800u
build u585 cortex-m33 2M 768K 0x200C0000u 0x08000000 0x40013800u
build h563 cortex-m33 2M 640K 0x200A0000u 0x08000000 0x40013800u
build h573 cortex-m33 2M 640K 0x200A0000u 0x08000000 0x40013800u
build l552 cortex-m33 512K 192K 0x20030000u 0x08000000 0x40013800u
build l562 cortex-m33 512K 192K 0x20030000u 0x08000000 0x40013800u
build n657 cortex-m55 2M 2M 0x34200000u 0x70000000 0x42001000u 0x34000000
