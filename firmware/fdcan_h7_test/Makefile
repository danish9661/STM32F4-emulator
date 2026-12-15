TOOLCHAIN ?= $(HOME)/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-
CC = $(TOOLCHAIN)gcc
LD = $(TOOLCHAIN)gcc
OBJCOPY = $(TOOLCHAIN)objcopy

CFLAGS = -mcpu=cortex-m7 -mthumb -mfpu=fpv5-d16 -mfloat-abi=hard -O2 -g -ffreestanding -nostdlib -I.
LDFLAGS = -mcpu=cortex-m7 -mthumb -mfpu=fpv5-d16 -mfloat-abi=hard -nostdlib -T link.ld -Wl,-gc-sections

all: fdcan_h7_test.bin

fdcan_h7_test.elf: startup.c main.c link.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -o fdcan_h7_test.elf

fdcan_h7_test.bin: fdcan_h7_test.elf
	$(OBJCOPY) -O binary fdcan_h7_test.elf fdcan_h7_test.bin

clean:
	rm -f fdcan_h7_test.elf fdcan_h7_test.bin

.PHONY: all clean
