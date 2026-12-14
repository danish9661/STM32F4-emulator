TOOLCHAIN ?= $(HOME)/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-
CC = $(TOOLCHAIN)gcc
LD = $(TOOLCHAIN)gcc
OBJCOPY = $(TOOLCHAIN)objcopy

CFLAGS = -mcpu=cortex-m7 -mthumb -mfpu=fpv5-d16 -mfloat-abi=hard -O2 -g -ffreestanding -nostdlib -I.
LDFLAGS = -mcpu=cortex-m7 -mthumb -mfpu=fpv5-d16 -mfloat-abi=hard -nostdlib -T link.ld -Wl,-gc-sections

all: blinky_h750.bin

blinky_h750.elf: startup.c main.c link.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -o blinky_h750.elf

blinky_h750.bin: blinky_h750.elf
	$(OBJCOPY) -O binary blinky_h750.elf blinky_h750.bin

clean:
	rm -f blinky_h750.elf blinky_h750.bin

.PHONY: all clean
