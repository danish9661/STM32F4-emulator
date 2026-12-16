// Bare-metal blinky for the L0/U0/C0 bring-up chips (finalboards2):
// USART1 banner (wb layout: ISR@0x1C TXE bit7, TDR@0x28) + PA5 toggle.
// GPIOA @0x50000000 and USART1 @0x40013800 on all three SVDs.
// RCC enable seats differ per family (-DIOPENR_OFF/-DAPB2ENR_OFF):
//   L052: IOPENR@0x2C bit0, APB2ENR@0x34 bit14
//   U031: IOPENR@0x4C bit0, APBENR2@0x60 bit14
//   C031: IOPENR@0x34 bit0, APBENR2@0x40 bit14
#ifndef CHIP_LABEL
#define CHIP_LABEL "L0U0C0"
#endif
#ifndef IOPENR_OFF
#define IOPENR_OFF 0x2C
#endif
#ifndef APBENR2_OFF
#define APBENR2_OFF 0x34
#endif

#define RCC_BASE    0x40021000u
#define GPIOA_BASE  0x50000000u
#define USART1_BASE 0x40013800u

#define RCC_IOPENR  (*(volatile unsigned int *)(RCC_BASE + IOPENR_OFF))
#define RCC_APBENR2 (*(volatile unsigned int *)(RCC_BASE + APBENR2_OFF))
#define GPIO_MODER  (*(volatile unsigned int *)(GPIOA_BASE + 0x00))
#define GPIO_ODR    (*(volatile unsigned int *)(GPIOA_BASE + 0x14))
#define USART_CR1   (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_BRR   (*(volatile unsigned int *)(USART1_BASE + 0x0C))
#define USART_ISR   (*(volatile unsigned int *)(USART1_BASE + 0x1C))
#define USART_TDR   (*(volatile unsigned int *)(USART1_BASE + 0x28))

static void putc_(char c) {
    while (!(USART_ISR & (1u << 7))) { }
    USART_TDR = (unsigned char)c;
}
static void puts_(const char *s) { while (*s) putc_(*s++); }
static void putn(unsigned n) {
    char buf[12]; int i = 0;
    if (!n) { putc_('0'); return; }
    while (n) { buf[i++] = (char)('0' + n % 10); n /= 10; }
    while (i) putc_(buf[--i]);
}
static void delay(void) {
    for (volatile unsigned n = 0; n < 4000; n++) { __asm__ volatile("nop"); }
}

int main(void) {
    RCC_IOPENR |= 1u;              // GPIOAEN
    RCC_APBENR2 |= (1u << 14);     // USART1EN
    USART_BRR = 0x22B;             // nominal ~115200; model sinks TX on TDR
    USART_CR1 = (1u << 0) | (1u << 3); // UE | TE
    GPIO_MODER = (GPIO_MODER & ~(3u << 10)) | (1u << 10); // PA5 output
    puts_("\r\n=== Blinky " CHIP_LABEL " ===\r\n");
    puts_("tick start\r\n");
    for (unsigned tick = 0; ; tick++) {
        GPIO_ODR ^= (1u << 5);
        puts_("tick ");
        putn(tick);
        puts_((GPIO_ODR & (1u << 5)) ? " LED=ON\r\n" : " LED=OFF\r\n");
        for (int k = 0; k < 200; k++) delay();
    }
    return 0;
}
