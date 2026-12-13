// Blinky for Nucleo-F303RE (STM32F303RE, Cortex-M4F).
// Same shape as blinky_f746/blinky_wb55 but on the F3 register map:
//   RCC    @0x40021000  AHBENR +0x14 (IOPAEN bit17),
//                        APB1ENR +0x1C (USART2EN bit17)
//   GPIOA  @0x48000000  MODER +0x00, AFRL +0x20 (PA2/PA3 = AF7 USART2),
//                        ODR +0x14
//   USART2 @0x40004400  CR1 +0x00, BRR +0x0C, ISR +0x1C (TXE bit7),
//                        TDR +0x28 (F7/H7-style USART, NOT F4 SR/DR)
//
// LED: Nucleo-64 green LED = PA5 = Arduino LED_BUILTIN
// (variant_NUCLEO_F303RE.h: LED_GREEN PA5). ST-Link VCP: USART2 on
// PA2(TX)/PA3(RX), AF7 (variant PIN_SERIAL_TX=PA2, PIN_SERIAL_RX=PA3).

#define RCC_BASE     0x40021000u
#define RCC_AHBENR   (*(volatile unsigned int *)(RCC_BASE + 0x14))
#define RCC_APB1ENR  (*(volatile unsigned int *)(RCC_BASE + 0x1C))

#define GPIOA_BASE   0x48000000u
#define GPIOA_MODER  (*(volatile unsigned int *)(GPIOA_BASE + 0x00))
#define GPIOA_AFRL   (*(volatile unsigned int *)(GPIOA_BASE + 0x20))
#define GPIOA_ODR    (*(volatile unsigned int *)(GPIOA_BASE + 0x14))

#define USART2_BASE  0x40004400u
#define USART_CR1    (*(volatile unsigned int *)(USART2_BASE + 0x00))
#define USART_BRR    (*(volatile unsigned int *)(USART2_BASE + 0x0C))
#define USART_ISR    (*(volatile unsigned int *)(USART2_BASE + 0x1C))
#define USART_TDR    (*(volatile unsigned int *)(USART2_BASE + 0x28))

#define LED_PIN      5 // GPIOA PA5 (Nucleo-64 LED_BUILTIN)

static void uart_init(void) {
    RCC_AHBENR |= (1u << 17);  // IOPAEN
    RCC_APB1ENR |= (1u << 17); // USART2EN
    // PA2/PA3 -> USART2 AF7 (MODER alternate-function = 0b10).
    GPIOA_MODER &= ~((3u << (2 * 2)) | (3u << (3 * 2)));
    GPIOA_MODER |= (2u << (2 * 2)) | (2u << (3 * 2));
    GPIOA_AFRL = (GPIOA_AFRL & ~((0xFu << (2 * 4)) | (0xFu << (3 * 4))))
               | ((7u << (2 * 4)) | (7u << (3 * 4)));
    USART_BRR = 8000000u / 115200u; // HSI 8 MHz (reset clock), ~115200
    USART_CR1 = (1u << 0) | (1u << 2) | (1u << 3); // UE | RE | TE
}

static void uart_putchar(char c) {
    // Bounded TXE poll: silicon sets TXE as soon as TDR is empty, so
    // the bound is purely defensive (a wedged clock tree must not
    // hang the demo loop forever).
    for (int t = 0; t < 100000 && !(USART_ISR & (1u << 7)); t++);
    USART_TDR = (unsigned int)(unsigned char)c;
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
    // ~4000 nops/ms — same convention as the other repo blinkies
    // (instruction count, not wall time, in the emulator).
    while (n--) for (volatile int i = 0; i < 4000; i++);
}

int main(void) {
    uart_init();
    led_init();
    uart_puts("=== Blinky F303 ===\r\n");
    uart_puts("LED: GPIOA PA5 (Nucleo-F303RE LED_BUILTIN)\r\n");
    uart_puts("UART2: 115200 8N1 (PA2/PA3, ST-Link VCP)\r\n");

    unsigned int tick = 0;
    for (;;) {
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

        tick++;
    }
}
