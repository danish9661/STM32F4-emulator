CC = arm-none-eabi-gcc
LD = arm-none-eabi-gcc
OBJCOPY = arm-none-eabi-objcopy

CFLAGS = -mcpu=cortex-m4 -mthumb -mfloat-abi=soft -O2 -g -ffreestanding -nostdlib -I.
LDFLAGS = -mcpu=cortex-m4 -mthumb -mfloat-abi=soft -nostdlib -T link.ld -Wl,-gc-sections

all: usb_host_dma_test.bin

usb_host_dma_test.elf: startup.c main.c link.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -o usb_host_dma_test.elf

usb_host_dma_test.bin: usb_host_dma_test.elf
	$(OBJCOPY) -O binary usb_host_dma_test.elf usb_host_dma_test.bin

clean:
	rm -f usb_host_dma_test.elf usb_host_dma_test.bin

.PHONY: all clean
