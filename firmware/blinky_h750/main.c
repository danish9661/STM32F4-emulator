// Blinky for STM32H750VB (WeAct Mini) (Cortex-M7), twin of blinky_h743.
// Bare-metal twin of firmware/blinky_wb55: UART banner + PB0 ticks.
// H7 register seats (STM32H743.svd / stm32h743xx.h):
//   RCC    @0x58024400  AHB4ENR +0xE0 (GPIOB bit1, GPIOD bit3),
//                       APB1LENR +0xE8 (USART3 bit18)
//   GPIOB  @0x58020400  MODER +0x00, ODR +0x14   (LED PB0 = LD1)
//   GPIOD  @0x58020C00  MODER +0x00, AFRH +0x24  (USART3 PD8/PD9 AF7)
//   USART3 @0x40004800  CR1 +0x00, BRR +0x0C, ISR +0x1C (TXE bit7),
//                       TDR +0x28   (F7/H7-style USART, NOT F4 SR/DR)
// LED: Nucleo-144 H743ZI LD1 (LED_BUILTIN) = PB0; VCP = USART3 on
// PD8 (TX) / PD9 (RX), AF7 (variant_NUCLEO_H743ZI.h PIN_SERIAL_TX/RX,
// PeripheralPins.c USART3 PD_8/PD_9 GPIO_AF7_USART3).
// Stack lives at the top of AXI SRAM (0x24080000) per ST's H743
// linker template (_estack = end of RAM_D1); .data/.bss sit in
// DTCMRAM @0x20000000. Clock-tree bring-up (PLL1 to 480 MHz) is
// deliberately out of phase-1 scope: the GPIO/USART models are not
// gated on RCC clock enables (same contract as the WB55 blinky).

#define RCC_BASE     0x58024400u
#define RCC_AHB4ENR  (*(volatile unsigned int *)(RCC_BASE + 0xE0))
#define RCC_APB1LENR (*(volatile unsigned int *)(RCC_BASE + 0xE8))

#define GPIOB_BASE   0x58020400u
#define GPIOB_MODER  (*(volatile unsigned int *)(GPIOB_BASE + 0x00))
#define GPIOB_ODR    (*(volatile unsigned int *)(GPIOB_BASE + 0x14))

#define GPIOD_BASE   0x58020C00u
#define GPIOD_MODER  (*(volatile unsigned int *)(GPIOD_BASE + 0x00))
#define GPIOD_AFRH   (*(volatile unsigned int *)(GPIOD_BASE + 0x24))

#define USART3_BASE  0x40004800u
#define USART_CR1    (*(volatile unsigned int *)(USART3_BASE + 0x00))
#define USART_BRR    (*(volatile unsigned int *)(USART3_BASE + 0x0C))
#define USART_ISR    (*(volatile unsigned int *)(USART3_BASE + 0x1C))
#define USART_TDR    (*(volatile unsigned int *)(USART3_BASE + 0x28))

#define AXI_SRAM_BASE 0x24000000u
#define LED_PIN      0 // GPIOB PB0 (Nucleo-144 convention; no canonical board LED sourced)

static void uart_init(void) {
    RCC_AHB4ENR |= (1u << 1) | (1u << 3); // GPIOB + GPIOD clocks
    RCC_APB1LENR |= (1u << 18);           // USART3 clock
    // PD8/PD9 -> USART3 AF7 (MODER alternate-function = 0b10).
    GPIOD_MODER &= ~((3u << (8 * 2)) | (3u << (9 * 2)));
    GPIOD_MODER |= (2u << (8 * 2)) | (2u << (9 * 2));
    GPIOD_AFRH = (GPIOD_AFRH & ~((0xFu << 0) | (0xFu << 4)))
               | ((7u << 0) | (7u << 4));
    USART_BRR = 16000000u / 115200u; // stored only in the model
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

static void led_init(void) {
    GPIOB_MODER = (GPIOB_MODER & ~(3u << (LED_PIN * 2))) | (1u << (LED_PIN * 2));
    GPIOB_ODR &= ~(1u << LED_PIN);
}

static void led_set(int on) {
    if (on) GPIOB_ODR |= (1u << LED_PIN);
    else    GPIOB_ODR &= ~(1u << LED_PIN);
}

static void delay_ms(int n) {
    while (n--) for (volatile int i = 0; i < 4000; i++);
}

int main(void) {
    uart_init();
    uart_puts("=== Blinky H750 ===\r\n");
    uart_puts("LED: GPIOB PB0 (Nucleo-144 H743ZI LD1)\r\n");
    uart_puts("UART3: 115200 8N1 (PD8/PD9, ST-Link VCP)\r\n");
    uart_puts("CM7 core, stack in AXI SRAM @0x24080000\r\n");

    // AXI SRAM alias proof (extra_ram window in the driver).
    *(volatile unsigned int *)AXI_SRAM_BASE = 0x48370001u;
    if (*(volatile unsigned int *)AXI_SRAM_BASE == 0x48370001u) {
        uart_puts("AXI SRAM OK\r\n");
    } else {
        uart_puts("AXI SRAM FAIL\r\n");
    }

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
