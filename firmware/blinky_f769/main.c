// Blinky for Discovery F769I (STM32F769II, Cortex-M7, PJ13 = LED1).
// Same shape as blinky/ but the Nucleo green LED lives on PB0 (Arduino
// variant LED_BUILTIN = PB0), and SP tops 320K RAM at 0x20050000 (see
// startup.c). UART banner + tick prints + PB0 toggling.
// No ETH, no DMA, no interrupts — USART + GPIO + SRAM only.

#define RCC_BASE    0x40023800
#define RCC_AHB1ENR (*(volatile unsigned int *)(RCC_BASE + 0x30))

#define GPIOJ_BASE  0x40022400
#define GPIOJ_MODER (*(volatile unsigned int *)(GPIOJ_BASE + 0x00))
#define GPIOJ_ODR   (*(volatile unsigned int *)(GPIOJ_BASE + 0x14))

#define USART1_BASE 0x40011000
// F746 USARTs use the new-style map (USART6-derived blocks in the SVD):
// CR1@0x00 (UE=bit0), BRR@0x0C, ISR@0x1C (TXE=bit7), TDR@0x28.
#define USART_CR1   (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_BRR   (*(volatile unsigned int *)(USART1_BASE + 0x0C))
#define USART_ISR   (*(volatile unsigned int *)(USART1_BASE + 0x1C))
#define USART_TDR   (*(volatile unsigned int *)(USART1_BASE + 0x28))

#define LED_PIN     13

static void uart_init(void) {
    *(volatile unsigned int *)(RCC_BASE + 0x30) |= (1 << 0); // GPIOA clock
    *(volatile unsigned int *)0x40023844 |= (1 << 4); // USART1 clock (APB2)
    *(volatile unsigned int *)0x40020000 = (*(volatile unsigned int *)0x40020000 & ~0xF) | 0xA; // PA9 AF
    *(volatile unsigned int *)0x40020024 = (*(volatile unsigned int *)0x40020024 & ~0xF0) | 0x70; // PA10 AF
    USART_BRR = 16000000 / 115200;
    USART_CR1 = (1 << 0) | (1 << 2) | (1 << 3); // UE | RE | TE
}

static void uart_putchar(char c) {
    while (!(USART_ISR & (1 << 7)));
    USART_TDR = c;
}

static void uart_puts(const char *s) {
    while (*s) uart_putchar(*s++);
}

static void led_init(void) {
    RCC_AHB1ENR |= (1 << 9); // GPIOJ clock
    GPIOJ_MODER = (GPIOJ_MODER & ~(3u << (LED_PIN * 2))) | (1u << (LED_PIN * 2)); // PJ13 output
    GPIOJ_ODR &= ~(1u << LED_PIN);
}

static void led_set(int on) {
    if (on) GPIOJ_ODR |= (1u << LED_PIN);
    else    GPIOJ_ODR &= ~(1u << LED_PIN);
}

static void delay_ms(int n) {
    while (n--) for (volatile int i = 0; i < 4000; i++);
}

static void uart_u32(unsigned int v) {
    char buf[12];
    int i = 0;
    if (v == 0) { uart_putchar('0'); return; }
    while (v) { buf[i++] = '0' + (v % 10); v /= 10; }
    while (i) uart_putchar(buf[--i]);
}

int main(void) {
    uart_init();
    led_init();
    uart_puts("=== Blinky F769 ===\r\nNo ethernet required\r\n");
    for (int tick = 0; tick < 4; tick++) {
        led_set(1);
        uart_puts("tick ");
        uart_u32(tick);
        uart_puts(" LED=ON\r\n");
        delay_ms(100);
        led_set(0);
        uart_puts("tick ");
        uart_u32(tick);
        uart_puts(" LED=OFF\r\n");
        delay_ms(100);
    }
    uart_puts("Blinky F769 done\r\n");
    for (;;);
}
