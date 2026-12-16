// Blinky for STM32G030C8 (generic class): Cortex-M0+ bare metal.
// G0 seats (stm32g030.svd): RCC @0x40021000 (IOPENR@0x34,
// APBENR2@0x40), GPIOA @0x50000000 (MODER@0x00 ODR@0x14),
// USART1 @0x40013800 new layout (CR1@0x00 BRR@0x0C ISR@0x1C
// TDR@0x28). LED = PA5 (generic variant: no LED_BUILTIN; PA5 is the proof pin).
// UART banner + PA5 toggling, structured like blinky_f401.

#define RCC_BASE     0x40021000
#define RCC_IOPENR   (*(volatile unsigned int *)(RCC_BASE + 0x34))
#define RCC_APBENR2  (*(volatile unsigned int *)(RCC_BASE + 0x40))

#define GPIOA_BASE   0x50000000
#define GPIOA_MODER  (*(volatile unsigned int *)(GPIOA_BASE + 0x00))
#define GPIOA_ODR    (*(volatile unsigned int *)(GPIOA_BASE + 0x14))

#define USART1_BASE  0x40013800
#define USART_CR1    (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_BRR    (*(volatile unsigned int *)(USART1_BASE + 0x0C))
#define USART_ISR    (*(volatile unsigned int *)(USART1_BASE + 0x1C))
#define USART_TDR    (*(volatile unsigned int *)(USART1_BASE + 0x28))

#define LED_PIN      5

static void uart_init(void) {
    RCC_IOPENR |= (1 << 0);              // GPIOA clock
    RCC_APBENR2 |= (1 << 14);            // USART1 clock
    USART_BRR = 16000000 / 115200;
    USART_CR1 = 1 | (1 << 2) | (1 << 3); // UE | RE | TE (new layout)
}

static void uart_putchar(char c) {
    while (!(USART_ISR & (1 << 7)));     // TXE
    USART_TDR = (unsigned char)c;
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

static void led_init(void) {
    GPIOA_MODER = (GPIOA_MODER & ~(3u << (LED_PIN * 2))) | (1u << (LED_PIN * 2));
    GPIOA_ODR &= ~(1u << LED_PIN);
}

static void led_set(int on) {
    if (on) GPIOA_ODR |= (1u << LED_PIN);
    else    GPIOA_ODR &= ~(1u << LED_PIN);
}

static void delay_ms(int n) {
    while (n--) for (volatile int i = 0; i < 4000; i++);
}

int main(void) {
    uart_init();
    led_init();
    uart_puts("=== Blinky G030 ===\r\nNo ethernet required\r\n");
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
    uart_puts("Blinky G030 done\r\n");
    for (;;);
}
