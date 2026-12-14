TOOLCHAIN ?= C:/Users/Danish/AppData/Local/Arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-
CC = $(TOOLCHAIN)gcc
LD = $(TOOLCHAIN)gcc
OBJCOPY = $(TOOLCHAIN)objcopy

CFLAGS = -mcpu=cortex-m4 -mthumb -mfloat-abi=soft -O2 -g -ffreestanding -nostdlib -I.
LDFLAGS = -mcpu=cortex-m4 -mthumb -mfloat-abi=soft -nostdlib -T link.ld -Wl,-gc-sections

all: tim_deadtime_test.bin

tim_deadtime_test.elf: startup.c main.c link.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -o tim_deadtime_test.elf

tim_deadtime_test.bin: tim_deadtime_test.elf
	$(OBJCOPY) -O binary tim_deadtime_test.elf tim_deadtime_test.bin

clean:
	rm -f tim_deadtime_test.elf tim_deadtime_test.bin

.PHONY: all clean
