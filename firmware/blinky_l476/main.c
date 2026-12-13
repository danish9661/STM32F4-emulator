// Blinky for STM32L476RG (Nucleo-64 L476RG), Cortex-M4F.
// Bare-metal twin of firmware/blinky_wb55: UART banner + LED ticks.
//
// Register addresses/offsets are L476 ones (STM32L476.svd / CMSIS
// stm32l476xx.h, Arduino core 2.12.0):
//   RCC    @0x40021000  AHB2ENR +0x4C (GPIOA bit0),
//                       APB1ENR1 +0x58 (USART2 bit17)
//   GPIOA  @0x48000000  MODER +0x00, AFRL +0x20 (AF7 = USART2 on PA2/PA3),
//                       ODR +0x14
//   USART2 @0x40004400  CR1 +0x00, BRR +0x0C, ISR +0x1C (TXE bit7),
//                       TDR +0x28   (F7-style USART, NOT F4 SR/DR)
//
// LED: Nucleo-64 L476RG LD2 = PA5 = LED_BUILTIN (variant_NUCLEO_L476RG.h).
// ST-Link VCP: USART2 on PA2(TX)/PA3(RX), AF7.

#define RCC_BASE     0x40021000u
#define RCC_AHB2ENR  (*(volatile unsigned int *)(RCC_BASE + 0x4C))
#define RCC_APB1ENR1 (*(volatile unsigned int *)(RCC_BASE + 0x58))

#define GPIOA_BASE   0x48000000u
#define GPIOA_MODER  (*(volatile unsigned int *)(GPIOA_BASE + 0x00))
#define GPIOA_AFRL   (*(volatile unsigned int *)(GPIOA_BASE + 0x20))
#define GPIOA_ODR    (*(volatile unsigned int *)(GPIOA_BASE + 0x14))

#define USART2_BASE  0x40004400u
#define USART_CR1    (*(volatile unsigned int *)(USART2_BASE + 0x00))
#define USART_BRR    (*(volatile unsigned int *)(USART2_BASE + 0x0C))
#define USART_ISR    (*(volatile unsigned int *)(USART2_BASE + 0x1C))
#define USART_TDR    (*(volatile unsigned int *)(USART2_BASE + 0x28))

#define LED_PIN      5 // GPIOA PA5 (Nucleo LD2)

static void uart_init(void) {
    RCC_AHB2ENR |= (1u << 0);            // GPIOA clock
    RCC_APB1ENR1 |= (1u << 17);          // USART2 clock
    // PA2/PA3 -> USART2 AF7 (MODER alternate-function = 0b10).
    GPIOA_MODER &= ~((3u << (2 * 2)) | (3u << (3 * 2)) | (3u << (LED_PIN * 2)));
    GPIOA_MODER |= (2u << (2 * 2)) | (2u << (3 * 2)) | (1u << (LED_PIN * 2));
    GPIOA_AFRL = (GPIOA_AFRL & ~((0xFu << (2 * 4)) | (0xFu << (3 * 4))))
               | ((7u << (2 * 4)) | (7u << (3 * 4)));
    USART_BRR = 16000000u / 115200u; // HSI 16 MHz (reset clock), ~115200
    USART_CR1 = (1u << 0) | (1u << 2) | (1u << 3); // UE | RE | TE
}

static void uart_putchar(char c) {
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

static void led_set(int on) {
    if (on) GPIOA_ODR |= (1u << LED_PIN);
    else    GPIOA_ODR &= ~(1u << LED_PIN);
}

static void delay_ms(int n) {
    while (n--) for (volatile int i = 0; i < 4000; i++);
}

int main(void) {
    uart_init();
    uart_puts("=== Blinky L476 ===\r\n");
    uart_puts("LED: GPIOA PA5 (Nucleo-64 L476RG LD2)\r\n");
    uart_puts("UART: USART2 115200 8N1 (PA2/PA3, ST-Link VCP)\r\n");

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
