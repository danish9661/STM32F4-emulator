TOOLCHAIN ?= $(HOME)/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-
CC = $(TOOLCHAIN)gcc
LD = $(TOOLCHAIN)gcc
OBJCOPY = $(TOOLCHAIN)objcopy

CFLAGS = -mcpu=cortex-m4 -mthumb -mfpu=fpv4-sp-d16 -mfloat-abi=hard -O2 -g -ffreestanding -nostdlib -I.
LDFLAGS = -mcpu=cortex-m4 -mthumb -mfpu=fpv4-sp-d16 -mfloat-abi=hard -nostdlib -T link.ld -Wl,-gc-sections

all: fpu_g4.bin

fpu_g4.elf: startup.c main.c link.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -o fpu_g4.elf

fpu_g4.bin: fpu_g4.elf
	$(OBJCOPY) -O binary fpu_g4.elf fpu_g4.bin

clean:
	rm -f fpu_g4.elf fpu_g4.bin

.PHONY: all clean
