TOOLCHAIN ?= $(HOME)/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-
CC = $(TOOLCHAIN)gcc
LD = $(TOOLCHAIN)gcc
OBJCOPY = $(TOOLCHAIN)objcopy

CFLAGS = -mcpu=cortex-m7 -mthumb -mfpu=fpv5-d16 -mfloat-abi=hard -O2 -g -ffreestanding -nostdlib -I.
LDFLAGS = -mcpu=cortex-m7 -mthumb -mfpu=fpv5-d16 -mfloat-abi=hard -nostdlib -T link.ld -Wl,-gc-sections

all: usb_cdc_h7.bin

usb_cdc_h7.elf: startup.c main.c link.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -o usb_cdc_h7.elf

usb_cdc_h7.bin: usb_cdc_h7.elf
	$(OBJCOPY) -O binary usb_cdc_h7.elf usb_cdc_h7.bin

clean:
	rm -f usb_cdc_h7.elf usb_cdc_h7.bin

.PHONY: all clean
