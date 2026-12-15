// Double-precision FPU proof for STM32H750II (Cortex-M7, fpv5-d16).
// Enables CP10/CP11 in SCB->CPACR, then runs three DP operations
// whose IEEE-754 bit patterns are exact:
//   vadd.f64   1.5 + 2.25  = 3.75   -> 0x400E000000000000
//   vmul.f64   1.5 * 2.25  = 3.375  -> 0x400B000000000000
//   vcvt.f64.f32 (double)1.5f       -> 0x3FF8000000000000
// Prints each pattern + "DPOK" (or "DPFAIL"). With the CPU's DP
// profile off (the M4F default) the first DP instruction faults
// loudly and no DPOK ever prints — the probe runs both ways.
// UART/GPIO seats are the blinky_h750 ones (USART3 PD8/PD9 VCP).

#define RCC_BASE     0x58024400u
#define RCC_AHB4ENR  (*(volatile unsigned int *)(RCC_BASE + 0xE0))
#define RCC_APB1LENR (*(volatile unsigned int *)(RCC_BASE + 0xE8))

#define GPIOD_BASE   0x58020C00u
#define GPIOD_MODER  (*(volatile unsigned int *)(GPIOD_BASE + 0x00))
#define GPIOD_AFRH   (*(volatile unsigned int *)(GPIOD_BASE + 0x24))

#define USART3_BASE  0x40004800u
#define USART_CR1    (*(volatile unsigned int *)(USART3_BASE + 0x00))
#define USART_BRR    (*(volatile unsigned int *)(USART3_BASE + 0x0C))
#define USART_ISR    (*(volatile unsigned int *)(USART3_BASE + 0x1C))
#define USART_TDR    (*(volatile unsigned int *)(USART3_BASE + 0x28))

#define SCB_CPACR    (*(volatile unsigned int *)0xE000ED88u)

static void uart_init(void) {
    RCC_AHB4ENR |= (1u << 3);  // GPIOD clock
    RCC_APB1LENR |= (1u << 18); // USART3 clock
    GPIOD_MODER &= ~((3u << (8 * 2)) | (3u << (9 * 2)));
    GPIOD_MODER |= (2u << (8 * 2)) | (2u << (9 * 2));
    GPIOD_AFRH = (GPIOD_AFRH & ~((0xFu << 0) | (0xFu << 4)))
               | ((7u << 0) | (7u << 4));
    USART_BRR = 16000000u / 115200u;
    USART_CR1 = (1u << 0) | (1u << 2) | (1u << 3); // UE | RE | TE
}

static void uart_putchar(char c) {
    for (int t = 0; t < 100000 && !(USART_ISR & (1u << 7)); t++);
    USART_TDR = (unsigned int)(unsigned char)c;
}

static void uart_puts(const char *s) {
    while (*s) uart_putchar(*s++);
}

static void uart_hex64(unsigned long long v) {
    for (int sh = 60; sh >= 0; sh -= 4) {
        unsigned int n = (unsigned int)((v >> sh) & 0xFu);
        uart_putchar(n < 10 ? '0' + (char)n : 'A' + (char)n - 10);
    }
}

static void uart_hex32(unsigned int v) {
    for (int sh = 28; sh >= 0; sh -= 4) {
        unsigned int n = (v >> sh) & 0xFu;
        uart_putchar(n < 10 ? '0' + (char)n : 'A' + (char)n - 10);
    }
}

union bits64 { double d; unsigned long long u; };

int main(void) {
    uart_init();
    uart_puts("=== H743 DP FPU ===\r\n");

    // CP10 + CP11 full access (model mask 0x00F00000).
    SCB_CPACR |= 0x00F00000u;

    volatile double a = 1.5, b = 2.25;
    volatile double sum = a + b;   // vadd.f64
    volatile double prod = a * b;  // vmul.f64
    volatile float f = 1.5f;
    volatile double conv = (double)f; // vcvt.f64.f32

    union bits64 s, p, c;
    s.d = sum; p.d = prod; c.d = conv;

    uart_puts("DPADD ");
    uart_hex64(s.u);
    uart_puts("\r\nDPMUL ");
    uart_hex64(p.u);
    uart_puts("\r\nDPCVT ");
    uart_hex64(c.u);
    uart_puts("\r\n");

    unsigned int mvfr1;
    __asm__ volatile ("vmrs %0, MVFR1" : "=r"(mvfr1));
    uart_puts("MVFR1 ");
    uart_hex32(mvfr1);
    uart_puts("\r\n");

    if (s.u == 0x400E000000000000ULL && p.u == 0x400B000000000000ULL
        && c.u == 0x3FF8000000000000ULL) {
        uart_puts("DPOK\r\n");
    } else {
        uart_puts("DPFAIL\r\n");
    }

    for (;;) { }
}
