// Blinky F103 (Blue Pill): STM32F103CB pilot firmware for the F1
// layout variants (GPIO CRL/CRH nibbles + RCC F1 seats).
// PC13 LED via GPIOC CRH/BSRR, banner via USART1 (PA9/PA10).
// No interrupts, no DMA — exercises RCC + GPIO + USART seats only.

#define RCC_BASE     0x40021000
#define RCC_APB2ENR  (*(volatile unsigned int *)(RCC_BASE + 0x18))

#define GPIOA_BASE   0x40010800
#define GPIOA_CRH    (*(volatile unsigned int *)(GPIOA_BASE + 0x04))

#define GPIOC_BASE   0x40011000
#define GPIOC_CRH    (*(volatile unsigned int *)(GPIOC_BASE + 0x04))
#define GPIOC_BSRR   (*(volatile unsigned int *)(GPIOC_BASE + 0x10))

#define USART1_BASE  0x40013800
#define USART_SR     (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_DR     (*(volatile unsigned int *)(USART1_BASE + 0x04))
#define USART_BRR    (*(volatile unsigned int *)(USART1_BASE + 0x08))
#define USART_CR1    (*(volatile unsigned int *)(USART1_BASE + 0x0C))

static void uart_putchar(char c) {
    while (!(USART_SR & (1 << 7))); // SR.TXE
    USART_DR = c;
}

static void uart_puts(const char *s) {
    while (*s) uart_putchar(*s++);
}

static void uart_u32(unsigned int v) {
    char buf[12];
    int i = 0;
    if (v == 0) { uart_putchar('0'); return; }
    while (v) { buf[i++] = '0' + (v % 10); v /= 10; }
    while (i) uart_putchar(buf[--i]);
}

static void delay_ms(int n) {
    // ~4000 nops/ms — same convention as the F4 blinkies. The exact
    // rate is irrelevant here (instruction-clocked emulator).
    while (n--) for (volatile int i = 0; i < 4000; i++);
}

int main(void) {
    // F1 RCC seats: APB2ENR bit0 AFIO, bit2 IOPA, bit4 IOPC, bit14 USART1.
    RCC_APB2ENR |= (1 << 0) | (1 << 2) | (1 << 4) | (1 << 14);

    // PA9/PA10: AF push-pull (CNF=10, MODE=11 -> nibble 0xB) in CRH.
    GPIOA_CRH = (GPIOA_CRH & ~((0xFu << 4) | (0xFu << 8)))
              | (0xBu << 4) | (0xBu << 8);

    // USART1 115200 8N1 (BRR value is nominal; the model sinks TX on DR).
    USART_BRR = 8000000 / 115200;
    USART_CR1 = (1 << 13) | (1 << 3); // UE | TE

    uart_puts("=== Blinky F103 ===\r\n");
    uart_puts("LED: GPIOC PC13\r\n");
    uart_puts("UART: 115200 8N1\r\n");

    // PC13: output push-pull 50 MHz (CNF=00, MODE=11 -> nibble 0x3).
    GPIOC_CRH = (GPIOC_CRH & ~(0xFu << 20)) | (0x3u << 20);
    GPIOC_BSRR = (1u << 29); // PC13 low via BSRR reset half

    unsigned int tick = 0;
    for (;;) {
        GPIOC_BSRR = (1u << 13); // PC13 high (Blue Pill LED on)
        uart_puts("tick ");
        uart_u32(tick);
        uart_puts(" LED=ON\r\n");
        delay_ms(100);

        GPIOC_BSRR = (1u << 29); // PC13 low
        uart_puts("tick ");
        uart_u32(tick);
        uart_puts(" LED=OFF\r\n");
        delay_ms(100);

        tick++;
    }
}
