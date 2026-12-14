TOOLCHAIN ?= $(HOME)/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-
CC = $(TOOLCHAIN)gcc
OBJCOPY = $(TOOLCHAIN)objcopy

CFLAGS = -mcpu=cortex-m0 -mthumb -mfloat-abi=soft -O2 -g -ffreestanding -nostdlib -I.
LDFLAGS = -mcpu=cortex-m0 -mthumb -mfloat-abi=soft -nostdlib -T link.ld -Wl,-gc-sections

all: m0_can.bin

m0_can.elf: startup.c main.c link.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -o m0_can.elf

m0_can.bin: m0_can.elf
	$(OBJCOPY) -O binary m0_can.elf m0_can.bin

clean:
	rm -f m0_can.elf m0_can.bin

.PHONY: all clean
