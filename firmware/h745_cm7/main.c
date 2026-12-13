// STM32H745 CM7 (bank1 0x08000000): release CM4, then one HSEM
// give/take ping-pong round. Bare-metal probe firmware (no HAL):
// the boot sequence mirrors RM0399 / HAL_PWREx_ReleaseCore:
//   1. D2 SRAM clocks on (RCC AHB2ENR SRAM1/2/3 enables)
//   2. clear PWR CPUCR.HOLD2 (bit 3) -> CM4 leaves reset at its
//      fixed boot address 0x08100000 (bank2)
//   3. take HSEM sem1 as COREID 0, post the mailbox word, release
//      via HSEM CR (key 0xA5C3), then poll the reply state.
#define RCC_BASE     0x58024400u
#define RCC_AHB2ENR  (*(volatile unsigned int *)(RCC_BASE + 0xDC))
#define RCC_AHB4ENR  (*(volatile unsigned int *)(RCC_BASE + 0xE0))
#define RCC_APB2ENR  (*(volatile unsigned int *)(RCC_BASE + 0xF0))

#define PWR_BASE     0x58024800u
#define PWR_CPUCR    (*(volatile unsigned int *)(PWR_BASE + 0x10))

#define HSEM_BASE    0x58026400u
#define HSEM_R1      (*(volatile unsigned int *)(HSEM_BASE + 0x04))
#define HSEM_CR      (*(volatile unsigned int *)(HSEM_BASE + 0x140))

#define GPIOA_BASE   0x58020000u
#define GPIOA_MODER  (*(volatile unsigned int *)(GPIOA_BASE + 0x00))
#define GPIOA_ODR    (*(volatile unsigned int *)(GPIOA_BASE + 0x14))

// H7 USART1 new-style seats: CR1@0x00 BRR@0x0C ISR@0x1C(TXE@7) TDR@0x28.
#define USART1_BASE  0x40011000u
#define USART_CR1    (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_ISR    (*(volatile unsigned int *)(USART1_BASE + 0x1C))
#define USART_TDR    (*(volatile unsigned int *)(USART1_BASE + 0x28))

// Shared mailbox (probe fiction: one FlatMemory serves both cores;
// silicon would use SRAM3/AXI SRAM reachable by CM4 — see probe doc).
#define MAILBOX      (*(volatile unsigned int *)0x20000100u)
#define MSTATE       (*(volatile unsigned int *)0x20000104u)

#define LED_PIN      5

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
    RCC_AHB4ENR |= (1u << 0);            // GPIOA clock
    RCC_APB2ENR |= (1u << 4);            // USART1 clock
    GPIOA_MODER = (GPIOA_MODER & ~(3u << (LED_PIN * 2))) | (1u << (LED_PIN * 2));
    USART_CR1 = (1u << 13) | (1u << 3) | (1u << 2); // UE|TE|RE

    uart_puts("\r\nH745 CM7 boot\r\n");

    // D2 SRAM clocks so CM4 can fetch/run once released.
    RCC_AHB2ENR |= (1u << 16) | (1u << 17) | (1u << 18);

    // Release CM4: HOLD2F reads 1 at reset (CM4 held); clear it.
    unsigned int cpucr = PWR_CPUCR;
    uart_puts("CM7 CPUCR before=0x");
    uart_hex8(cpucr);
    uart_puts(cpucr & (1u << 3) ? " HOLD2=1\r\n" : " HOLD2=0\r\n");
    PWR_CPUCR = cpucr & ~(1u << 3);
    dmb();
    uart_puts("CM7 released CM4 (HOLD2 cleared)\r\n");

    // Take sem1 as COREID 0 / PROCID 0x11 (write carries identity).
    HSEM_R1 = (0u << 8) | 0x11u;
    unsigned int guard = 0;
    while (!(HSEM_R1 & 0x80000000u) && ++guard < 100000u) {}
    uart_puts("CM7 HSEM1 locked=");
    uart_puts((HSEM_R1 & 0x80000000u) ? "1\r\n" : "0\r\n");

    MAILBOX = 0xCAFE1234u;
    dmb();
    // Release every sem owned by COREID 0 (keyed CR write).
    HSEM_CR = (0xA5C3u << 16) | (0u << 8);
    MSTATE = 1u; // posted (after release: CM4's take must succeed)
    dmb();
    uart_puts("CM7 posted MSG\r\n");

    guard = 0;
    while (MSTATE != 2u && ++guard < 200000000u) {}
    if (MSTATE == 2u) {
        uart_puts("CM7 reply MSG=0x");
        uart_hex8(MAILBOX);
        uart_puts("\r\nH745 HANDSHAKE OK\r\n");
    } else {
        uart_puts("CM7 TIMEOUT waiting CM4\r\n");
    }

    for (;;) {
        GPIOA_ODR ^= (1u << LED_PIN);
        delay(50);
    }
}
