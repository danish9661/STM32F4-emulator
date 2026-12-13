TOOLCHAIN ?= $(HOME)/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-
CC = $(TOOLCHAIN)gcc
OBJCOPY = $(TOOLCHAIN)objcopy

# STM32F207 is Cortex-M3 (no FPU): build for M3 so the image needs no
# M4-only instructions; the emulator's M4F core executes it as a subset.
CFLAGS = -mcpu=cortex-m3 -mthumb -mfloat-abi=soft -O2 -g -ffreestanding -nostdlib -I.
LDFLAGS = -mcpu=cortex-m3 -mthumb -mfloat-abi=soft -nostdlib -T link.ld -Wl,-gc-sections

all: blinky_f207.bin

blinky_f207.elf: startup.c main.c link.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -o blinky_f207.elf

blinky_f207.bin: blinky_f207.elf
	$(OBJCOPY) -O binary blinky_f207.elf blinky_f207.bin

clean:
	rm -f blinky_f207.elf blinky_f207.bin

.PHONY: all clean
