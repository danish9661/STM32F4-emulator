// STM32H745 CM4 (bank2 0x08100000, fixed boot address): wait for the
// CM7 mailbox post, take HSEM sem1 as COREID 1, reply, release.
// Bare-metal probe firmware (no HAL). CM4 clock enables ride the
// C1_* RCC seats on silicon; the model stores them verbatim and the
// USART/GPIO stay reachable either way (documented in the probe).
#define RCC_BASE     0x58024400u
#define RCC_C1_AHB4ENR (*(volatile unsigned int *)(RCC_BASE + 0x140))
#define RCC_C1_APB2ENR (*(volatile unsigned int *)(RCC_BASE + 0x150))

#define HSEM_BASE    0x58026400u
#define HSEM_R1      (*(volatile unsigned int *)(HSEM_BASE + 0x04))
#define HSEM_CR      (*(volatile unsigned int *)(HSEM_BASE + 0x140))

#define GPIOA_BASE   0x58020000u
#define GPIOA_MODER  (*(volatile unsigned int *)(GPIOA_BASE + 0x00))
#define GPIOA_ODR    (*(volatile unsigned int *)(GPIOA_BASE + 0x14))

#define USART1_BASE  0x40011000u
#define USART_CR1    (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_ISR    (*(volatile unsigned int *)(USART1_BASE + 0x1C))
#define USART_TDR    (*(volatile unsigned int *)(USART1_BASE + 0x28))

#define MAILBOX      (*(volatile unsigned int *)0x20000100u)
#define MSTATE       (*(volatile unsigned int *)0x20000104u)

#define LED_PIN      6

static void uart_putchar(char c) {
    while (!(USART_ISR & (1u << 7)));
    USART_TDR = (unsigned char)c;
}
static void uart_puts(const char *s) { while (*s) uart_putchar(*s++); }
static void uart_hex8(unsigned int v) {
    const char *h = "0123456789ABCDEF";
    for (int i = 7; i >= 0; i--) uart_putchar(h[(v >> (i * 4)) & 0xF]);
}
static void dmb(void) { __asm__ volatile ("dmb" ::: "memory"); }
static void delay(unsigned int n) { while (n--) for (volatile int i = 0; i < 4000; i++); }

int main(void) {
    RCC_C1_AHB4ENR |= (1u << 0);          // GPIOA clock (C1 seat)
    RCC_C1_APB2ENR |= (1u << 4);          // USART1 clock (C1 seat)
    GPIOA_MODER = (GPIOA_MODER & ~(3u << (LED_PIN * 2))) | (1u << (LED_PIN * 2));
    USART_CR1 = (1u << 13) | (1u << 3) | (1u << 2);

    uart_puts("\r\nH745 CM4 boot\r\n");
    uart_puts("CM4 waiting post\r\n");

    unsigned int guard = 0;
    while (MSTATE != 1u && ++guard < 400000000u) {}
    if (MSTATE != 1u) {
        uart_puts("CM4 TIMEOUT waiting post\r\n");
        for (;;) {}
    }
    uart_puts("CM4 saw post MSG=0x");
    uart_hex8(MAILBOX);
    uart_puts("\r\n");

    // Take sem1 as COREID 1 / PROCID 0x22. CM7 released before
    // posting, so the first attempt must land (LOCK + COREID 1).
    HSEM_R1 = (1u << 8) | 0x22u;
    unsigned int r1 = HSEM_R1;
    uart_puts("CM4 HSEM1=");
    uart_hex8(r1);
    uart_puts("\r\n");
    if (!(r1 & 0x80000000u) || ((r1 >> 8) & 0xFu) != 1u) {
        uart_puts("CM4 HSEM TAKE FAIL\r\n");
        for (;;) {}
    }

    MAILBOX = MAILBOX ^ 0xFFFFFFFFu;
    dmb();
    HSEM_CR = (0xA5C3u << 16) | (1u << 8); // release COREID 1 sems
    MSTATE = 2u;
    dmb();
    uart_puts("CM4 replied\r\n");

    for (;;) {
        GPIOA_ODR ^= (1u << LED_PIN);
        delay(50);
    }
}
