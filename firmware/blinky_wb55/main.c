// Blinky for STM32WB55RG (Cortex-M4 application core), Nucleo-WB55RG.
// Bare-metal twin of firmware/blinky: UART banner + LED ticks, no
// interrupts, no BLE (the M0+ radio core is untouched this round).
//
// Register addresses/offsets are the WB55 ones (STM32WB55_CM4 SVD):
//   RCC    @0x58000000  AHB2ENR +0x4C (GPIOA bit0, GPIOB bit1),
//                       APB2ENR +0x60 (USART1 bit14)
//   GPIOA  @0x48000000  MODER +0x00, AFRH +0x24 (AF7 = USART1 on PB6/PB7)
//   GPIOB  @0x48000400  MODER +0x00, ODR +0x14
//   USART1 @0x40013800  CR1 +0x00, BRR +0x0C, ISR +0x1C (TXE bit7),
//                       TDR +0x28   (F7/H7-style USART, NOT F4 SR/DR)
//
// LED: Nucleo-WB55RG LED1 (blue) = PB5 = Arduino LED_BUILTIN
// (variant_P_NUCLEO_WB55RG.h: LED1 PB5 / LED2 PB0 / LED3 PB1);
// this demo drives PB5. ST-Link VCP: USART1 on PB6(TX)/PB7(RX)
// (variant PIN_SERIAL_TX=PB6, PIN_SERIAL_RX=PB7), AF7.

#define RCC_BASE     0x58000000u
#define RCC_AHB2ENR  (*(volatile unsigned int *)(RCC_BASE + 0x4C))
#define RCC_APB2ENR  (*(volatile unsigned int *)(RCC_BASE + 0x60))

#define GPIOA_BASE   0x48000000u
#define GPIOA_MODER  (*(volatile unsigned int *)(GPIOA_BASE + 0x00))
#define GPIOA_AFRH   (*(volatile unsigned int *)(GPIOA_BASE + 0x24))

#define GPIOB_BASE   0x48000400u
#define GPIOB_MODER  (*(volatile unsigned int *)(GPIOB_BASE + 0x00))
#define GPIOB_ODR    (*(volatile unsigned int *)(GPIOB_BASE + 0x14))

#define USART1_BASE  0x40013800u
#define USART_CR1    (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_BRR    (*(volatile unsigned int *)(USART1_BASE + 0x0C))
#define USART_ISR    (*(volatile unsigned int *)(USART1_BASE + 0x1C))
#define USART_TDR    (*(volatile unsigned int *)(USART1_BASE + 0x28))

#define LED_PIN      5 // GPIOB PB5 (Nucleo LED1)

static void uart_init(void) {
    RCC_AHB2ENR |= (1u << 0) | (1u << 1); // GPIOA + GPIOB clocks
    RCC_APB2ENR |= (1u << 14);            // USART1 clock
    // PB6/PB7 -> USART1 AF7 (MODER alternate-function = 0b10).
    GPIOA_MODER &= ~((3u << (6 * 2)) | (3u << (7 * 2)));
    GPIOA_MODER |= (2u << (6 * 2)) | (2u << (7 * 2));
    GPIOA_AFRH = (GPIOA_AFRH & ~((0xFu << (6 * 4)) | (0xFu << (7 * 4))))
               | ((7u << (6 * 4)) | (7u << (7 * 4)));
    USART_BRR = 16000000u / 115200u; // HSI 16 MHz (reset clock), ~115200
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
    GPIOB_MODER = (GPIOB_MODER & ~(3u << (LED_PIN * 2))) | (1u << (LED_PIN * 2));
    GPIOB_ODR &= ~(1u << LED_PIN);
}

static void led_set(int on) {
    if (on) GPIOB_ODR |= (1u << LED_PIN);
    else    GPIOB_ODR &= ~(1u << LED_PIN);
}

static void delay_ms(int n) {
    // ~4000 nops/ms — same convention as the other repo blinkies
    // (instruction count, not wall time, in the emulator).
    while (n--) for (volatile int i = 0; i < 4000; i++);
}

int main(void) {
    uart_init();
    uart_puts("=== Blinky WB55 ===\r\n");
    uart_puts("LED: GPIOB PB5 (Nucleo-WB55RG LED1)\r\n");
    uart_puts("UART1: 115200 8N1 (PB6/PB7, ST-Link VCP)\r\n");
    uart_puts("CM4 core only (radio core idle)\r\n");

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
