TOOLCHAIN ?= /home/danish1075/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-
CC = $(TOOLCHAIN)gcc
OBJCOPY = $(TOOLCHAIN)objcopy
CFLAGS = -mcpu=cortex-m4 -mthumb -mfloat-abi=soft -O2 -g -ffreestanding -nostdlib -I.
LDFLAGS = -mcpu=cortex-m4 -mthumb -mfloat-abi=soft -nostdlib -Wl,-gc-sections

all: adc_injected_test.bin adc_injected_test_f429.bin

adc_injected_test.elf: startup.c main.c link.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -T link.ld -o adc_injected_test.elf

adc_injected_test.bin: adc_injected_test.elf
	$(OBJCOPY) -O binary adc_injected_test.elf adc_injected_test.bin

adc_injected_test_f429.elf: startup.c main.c link_f429.ld
	$(CC) $(CFLAGS) startup.c main.c $(LDFLAGS) -T link_f429.ld -o adc_injected_test_f429.elf

adc_injected_test_f429.bin: adc_injected_test_f429.elf
	$(OBJCOPY) -O binary adc_injected_test_f429.elf adc_injected_test_f429.bin

clean:
	rm -f adc_injected_test.elf adc_injected_test.bin adc_injected_test_f429.elf adc_injected_test_f429.bin

.PHONY: all clean
