// Blinky for STM32F207 (Cortex-M3, 512K flash / 128K SRAM).
// Clone of firmware/blinky with F207 bases: LED = GPIOD PD12
// (STM32F207-EVAL LD3..LD6 are PD12-PD15), USART1 console.
// Register seats verified against STM32F207.svd (ST 1.20.0):
// RCC 0x40023800 (AHB1ENR +0x30, APB2ENR +0x44), GPIOD 0x40020C00
// (MODER +0x00, ODR +0x14), USART1 0x40011000 (SR/DR/BRR/CR1 old map).

#define RCC_BASE    0x40023800
#define RCC_AHB1ENR (*(volatile unsigned int *)(RCC_BASE + 0x30))
#define RCC_APB2ENR (*(volatile unsigned int *)(RCC_BASE + 0x44))

#define GPIOA_BASE  0x40020000
#define GPIOD_BASE  0x40020C00
#define GPIOD_MODER (*(volatile unsigned int *)(GPIOD_BASE + 0x00))
#define GPIOD_ODR   (*(volatile unsigned int *)(GPIOD_BASE + 0x14))

#define USART1_BASE 0x40011000
#define USART_SR    (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_DR    (*(volatile unsigned int *)(USART1_BASE + 0x04))
#define USART_BRR   (*(volatile unsigned int *)(USART1_BASE + 0x08))
#define USART_CR1   (*(volatile unsigned int *)(USART1_BASE + 0x0C))

#define LED_PIN     12

static void uart_init(void) {
    RCC_AHB1ENR |= (1 << 0); // GPIOA clock (USART1 TX PA9)
    RCC_APB2ENR |= (1 << 4); // USART1 clock
    *(volatile unsigned int *)0x40020000 = (*(volatile unsigned int *)0x40020000 & ~(3u << 18)) | (2u << 18); // PA9 AF7
    *(volatile unsigned int *)0x40020024 = (*(volatile unsigned int *)0x40020024 & ~(3u << 8)) | (2u << 8);   // PA10 AF7
    USART_BRR = 16000000 / 115200;
    USART_CR1 = (1 << 13) | (1 << 3) | (1 << 2);
}

static void uart_putchar(char c) {
    while (!(USART_SR & (1 << 7)));
    USART_DR = (unsigned char)c;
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
    RCC_AHB1ENR |= (1 << 3); // GPIOD clock
    GPIOD_MODER = (GPIOD_MODER & ~(3u << (LED_PIN * 2))) | (1u << (LED_PIN * 2)); // PD12 output
    GPIOD_ODR &= ~(1u << LED_PIN);
}

static void led_set(int on) {
    if (on) GPIOD_ODR |= (1u << LED_PIN);
    else    GPIOD_ODR &= ~(1u << LED_PIN);
}

static void delay_ms(int n) {
    while (n--) for (volatile int i = 0; i < 4000; i++);
}

int main(void) {
    uart_init();
    uart_puts("=== Blinky F207 ===\r\n");
    uart_puts("LED: GPIOD PD12\r\n");
    uart_puts("UART: 115200 8N1\r\n");
    uart_puts("Cortex-M3 120MHz class\r\n");

    led_init();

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
