TOOLCHAIN ?= C:/Users/Danish/AppData/Local/Arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-
CC = $(TOOLCHAIN)gcc
LD = $(TOOLCHAIN)gcc
OBJCOPY = $(TOOLCHAIN)objcopy

CFLAGS = -mcpu=cortex-m0plus -mthumb -mfloat-abi=soft -O2 -g -ffreestanding -nostdlib -I. -DSTACK_TOP=0x20009000
LDFLAGS = -mcpu=cortex-m0plus -mthumb -mfloat-abi=soft -nostdlib -T link.ld -Wl,-gc-sections

all: blinky_g070.bin

blinky_g070.elf: startup.c main.c link.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -o blinky_g070.elf

blinky_g070.bin: blinky_g070.elf
	$(OBJCOPY) -O binary blinky_g070.elf blinky_g070.bin

clean:
	rm -f blinky_g070.elf blinky_g070.bin

.PHONY: all clean
