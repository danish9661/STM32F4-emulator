TOOLCHAIN ?= $(HOME)/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-
CC = $(TOOLCHAIN)gcc
OBJCOPY = $(TOOLCHAIN)objcopy

CFLAGS = -mcpu=cortex-m0plus -mthumb -mfloat-abi=soft -O2 -g -ffreestanding -nostdlib -I.
LDFLAGS = -mcpu=cortex-m0plus -mthumb -mfloat-abi=soft -nostdlib -T link.ld -Wl,-gc-sections

all: wb0_flash_test.bin

wb0_flash_test.elf: startup.c main.c link.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -o wb0_flash_test.elf

wb0_flash_test.bin: wb0_flash_test.elf
	$(OBJCOPY) -O binary wb0_flash_test.elf wb0_flash_test.bin

clean:
	rm -f wb0_flash_test.elf wb0_flash_test.bin

.PHONY: all clean
