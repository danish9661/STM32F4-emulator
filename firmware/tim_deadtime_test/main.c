// tim_deadtime_test: TIM1 CH1/CH1N complementary outputs observed at
// the GPIO pins (PA8 = TIM1_CH1 AF1, PB13 = TIM1_CH1N AF1) through
// GPIO IDR — dead-time narrowing (both-off gaps), DTG=0 exact
// complement, MOE=0 idle, OSSI/OSSR idle-high. The counter is stopped
// (CEN=0) and positioned by CNT writes, so each sample is the exact
// silicon compare outcome at that CNT.
#define RCC_AHB1ENR (*(volatile unsigned int *)0x40023830)
#define RCC_APB2ENR (*(volatile unsigned int *)0x40023844)

#define GPIOA_MODER (*(volatile unsigned int *)0x40020000)
#define GPIOA_IDR   (*(volatile unsigned int *)0x40020010)
#define GPIOA_AFRH  (*(volatile unsigned int *)0x40020024)
#define GPIOB_MODER (*(volatile unsigned int *)0x40020400)
#define GPIOB_IDR   (*(volatile unsigned int *)0x40020410)
#define GPIOB_AFRH  (*(volatile unsigned int *)0x40020424)

#define TIM1_BASE 0x40010000
#define TIM1_CR1  (*(volatile unsigned int *)(TIM1_BASE + 0x00))
#define TIM1_CCMR1 (*(volatile unsigned int *)(TIM1_BASE + 0x18))
#define TIM1_CCER (*(volatile unsigned int *)(TIM1_BASE + 0x20))
#define TIM1_CNT  (*(volatile unsigned int *)(TIM1_BASE + 0x24))
#define TIM1_PSC  (*(volatile unsigned int *)(TIM1_BASE + 0x28))
#define TIM1_ARR  (*(volatile unsigned int *)(TIM1_BASE + 0x2C))
#define TIM1_CCR1 (*(volatile unsigned int *)(TIM1_BASE + 0x34))
#define TIM1_BDTR (*(volatile unsigned int *)(TIM1_BASE + 0x44))

#define USART1_SR  (*(volatile unsigned int *)0x40011000)
#define USART1_DR  (*(volatile unsigned int *)0x40011004)

static void uart_init(void) {
    unsigned int *rcc = (unsigned int *)0x40023830;
    unsigned int *gpioa = (unsigned int *)0x40020000;
    unsigned int *usart = (unsigned int *)0x40023844;
    *rcc |= (1u << 0);
    *(gpioa + 0x00) &= ~0xFFu;
    *(gpioa + 0x00) |= (0x2u << 18) | (0x2u << 20);
    *(gpioa + 0x08) &= ~0xFFu;
    *(gpioa + 0x08) |= (0x7u << 4) | (0x7u << 8);
    *usart |= (1u << 4);
    USART1_SR = 0xC0;
    USART1_DR = 0;
    *(volatile unsigned int *)(0x40011000 + 0x0C) = 0x00000010;
    *(volatile unsigned int *)(0x40011000 + 0x08) = 0x00000008;
    *(volatile unsigned int *)(0x40011000 + 0x00) = 0x00000001;
}

static void uart_putchar(int c) {
    while (!(USART1_SR & 0x80)) {}
    USART1_DR = (unsigned char)c;
}

static void uart_puts(const char *s) {
    while (*s) uart_putchar(*s++);
}

static unsigned int failures = 0;

// Position CNT, then read both pins. expect_a = PA8 (OC1), expect_b =
// PB13 (OC1N); prints the marker on success, FAIL + counts otherwise.
static void sample(unsigned int cnt, unsigned int expect_a,
                   unsigned int expect_b, const char *mark) {
    TIM1_CNT = cnt;
    unsigned int a = (GPIOA_IDR >> 8) & 1;
    unsigned int b = (GPIOB_IDR >> 13) & 1;
    if (a == expect_a && b == expect_b) {
        uart_puts(mark);
        uart_puts(" OK\r\n");
    } else {
        failures++;
        uart_puts("FAIL cnt=");
        uart_putchar('0' + (cnt / 100) % 10);
        uart_putchar('0' + (cnt / 10) % 10);
        uart_putchar('0' + cnt % 10);
        uart_puts(" pa8=");
        uart_putchar('0' + a);
        uart_puts(" pb13=");
        uart_putchar('0' + b);
        uart_puts(" expected=");
        uart_putchar('0' + expect_a);
        uart_putchar('0' + expect_b);
        uart_puts("\r\n");
    }
}

int main(void) {
    uart_init();
    uart_puts("=== TIM Dead-Time Pin Test ===\r\n");

    RCC_AHB1ENR |= (1u << 0);   // GPIOA
    RCC_AHB1ENR |= (1u << 1);   // GPIOB
    RCC_APB2ENR |= (1u << 0);   // TIM1

    // PA8 = TIM1_CH1 (AF1), PB13 = TIM1_CH1N (AF1).
    GPIOA_MODER = (GPIOA_MODER & ~(3u << 16)) | (2u << 16);
    GPIOA_AFRH = (GPIOA_AFRH & ~0xFu) | 1u;
    GPIOB_MODER = (GPIOB_MODER & ~(3u << 26)) | (2u << 26);
    GPIOB_AFRH = (GPIOB_AFRH & ~(0xFu << 20)) | (1u << 20);

    // TIM1: PSC=0 (1 tick = 1 tDTS), ARR=999, CCR1=250, PWM1, CEN=0.
    TIM1_PSC = 0;
    TIM1_ARR = 999;
    TIM1_CCMR1 = (6u << 4);                 // OC1M = PWM mode 1
    TIM1_CCR1 = 250;
    TIM1_CCER = (1u << 0) | (1u << 2);      // CC1E | CC1NE

    // DTG=100, MOE on: both-off gaps of 100 ticks after each transition.
    TIM1_BDTR = (1u << 15) | 100u;
    TIM1_CR1 = 0;
    sample(50, 0, 0, "DT GAP");
    sample(150, 1, 0, "DT MAIN");
    sample(300, 0, 0, "DT NGAP");
    sample(400, 0, 1, "DT N");

    // DTG=0: exact complementary square.
    TIM1_BDTR = (1u << 15);
    sample(50, 1, 0, "DT0 MAIN");
    sample(300, 0, 1, "DT0 N");

    // MOE=0: both outputs idle LOW.
    TIM1_BDTR = 0;
    sample(150, 0, 0, "MOE OFF");
    sample(400, 0, 0, "MOE OFF2");

    // OSSI|OSSR=1 with MOE=0: idle levels drive both HIGH.
    TIM1_BDTR = (1u << 10) | (1u << 11);
    sample(150, 1, 1, "IDLE HI");

    if (failures == 0) {
        uart_puts("TIM DT all PASS\r\n");
    } else {
        uart_puts("TIM DT FAIL\r\n");
    }
    while (1) {}
}
