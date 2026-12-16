TOOLCHAIN ?= $(HOME)/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-
CC = $(TOOLCHAIN)gcc
LD = $(TOOLCHAIN)gcc
OBJCOPY = $(TOOLCHAIN)objcopy

CFLAGS = -mcpu=cortex-m0plus -mthumb -O2 -g -ffreestanding -nostdlib -I.
LDFLAGS = -mcpu=cortex-m0plus -mthumb -nostdlib -T link.ld -Wl,-gc-sections

all: wb55_dual_cm0p.bin

wb55_dual_cm0p.elf: startup.c main.c link.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -o wb55_dual_cm0p.elf

wb55_dual_cm0p.bin: wb55_dual_cm0p.elf
	$(OBJCOPY) -O binary wb55_dual_cm0p.elf wb55_dual_cm0p.bin

clean:
	rm -f wb55_dual_cm0p.elf wb55_dual_cm0p.bin

.PHONY: all clean
