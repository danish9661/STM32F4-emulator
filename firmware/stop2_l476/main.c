// STOP2/WFI wakeup smoke for STM32L476RG (Nucleo-64 L476RG).
// Arms SysTick as the wake source, enters STOP2 (PWR CR1 LPMS=011)
// with SLEEPDEEP, executes WFI, then prints the SR1 wakeup flags.
// Needs the emulator lowpower path (createEmulator lowpower:true):
// the sleeping step fast-forwards the virtual clock to the SysTick
// fire, pends it, and wakes the core; pwr_wakeup sets SR1.WUF1.
//
// Register seats (STM32L476.svd):
//   PWR  @0x40007000  CR1 +0x00 (LPMS[2:0], VOS[10:9]), SR1 +0x10 (WUF1@0, SBF@8)
//   SCB  SCR @0xE000ED10 (SLEEPDEEP bit2)
//   SysTick @0xE000E010 CTRL/LOAD/VAL
//   USART2/PA2/PA3 + PA5 LED as in blinky_l476.

#define RCC_BASE     0x40021000u
#define RCC_AHB2ENR  (*(volatile unsigned int *)(RCC_BASE + 0x4C))
#define RCC_APB1ENR1 (*(volatile unsigned int *)(RCC_BASE + 0x58))

#define PWR_BASE     0x40007000u
#define PWR_CR1      (*(volatile unsigned int *)(PWR_BASE + 0x00))
#define PWR_SR1      (*(volatile unsigned int *)(PWR_BASE + 0x10))

#define SCB_SCR      (*(volatile unsigned int *)0xE000ED10u)
#define SYSTICK_CTRL (*(volatile unsigned int *)0xE000E010u)
#define SYSTICK_LOAD (*(volatile unsigned int *)0xE000E014u)
#define SYSTICK_VAL  (*(volatile unsigned int *)0xE000E018u)

#define GPIOA_BASE   0x48000000u
#define GPIOA_MODER  (*(volatile unsigned int *)(GPIOA_BASE + 0x00))
#define GPIOA_AFRL   (*(volatile unsigned int *)(GPIOA_BASE + 0x20))
#define GPIOA_ODR    (*(volatile unsigned int *)(GPIOA_BASE + 0x14))

#define USART2_BASE  0x40004400u
#define USART_CR1    (*(volatile unsigned int *)(USART2_BASE + 0x00))
#define USART_BRR    (*(volatile unsigned int *)(USART2_BASE + 0x0C))
#define USART_ISR    (*(volatile unsigned int *)(USART2_BASE + 0x1C))
#define USART_TDR    (*(volatile unsigned int *)(USART2_BASE + 0x28))

#define LED_PIN      5

static void uart_init(void) {
    RCC_AHB2ENR |= (1u << 0);
    RCC_APB1ENR1 |= (1u << 17);
    GPIOA_MODER &= ~((3u << (2 * 2)) | (3u << (3 * 2)) | (3u << (LED_PIN * 2)));
    GPIOA_MODER |= (2u << (2 * 2)) | (2u << (3 * 2)) | (1u << (LED_PIN * 2));
    GPIOA_AFRL = (GPIOA_AFRL & ~((0xFu << (2 * 4)) | (0xFu << (3 * 4))))
               | ((7u << (2 * 4)) | (7u << (3 * 4)));
    USART_BRR = 16000000u / 115200u;
    USART_CR1 = (1u << 0) | (1u << 2) | (1u << 3);
}

static void uart_putchar(char c) {
    for (int t = 0; t < 100000 && !(USART_ISR & (1u << 7)); t++);
    USART_TDR = (unsigned int)(unsigned char)c;
}

static void uart_puts(const char *s) {
    while (*s) uart_putchar(*s++);
}

int main(void) {
    uart_init();
    uart_puts("=== STOP2 L476 ===\r\n");

    // Wake source: SysTick tick interrupt every 500k cycles.
    SYSTICK_LOAD = 500000u;
    SYSTICK_VAL = 0;
    SYSTICK_CTRL = (1u << 0) | (1u << 1) | (1u << 2); // ENABLE|TICKINT|CLKSOURCE

    // STOP2: CR1 LPMS=011, VOS=01 (range 1); SLEEPDEEP; barrier; WFI.
    PWR_CR1 = 3u | (1u << 9);
    SCB_SCR |= (1u << 2);
    __asm__ volatile ("dsb\n" ::: "memory");
    uart_puts("STOP2 arm, WFI\r\n");
    GPIOA_ODR |= (1u << LED_PIN);
    __asm__ volatile ("wfi\n" ::: "memory");

    unsigned int sr1 = PWR_SR1;
    uart_puts("WOKE FROM STOP2 WUF=");
    uart_putchar((sr1 & 1u) ? '1' : '0');
    uart_puts(" SBF=");
    uart_putchar((sr1 & (1u << 8)) ? '1' : '0');
    uart_puts("\r\n");
    GPIOA_ODR &= ~(1u << LED_PIN);

    for (;;) { __asm__ volatile ("nop\n"); }
}
