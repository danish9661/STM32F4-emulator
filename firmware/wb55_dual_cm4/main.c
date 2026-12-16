// WB55 dual-core proof, CM4 side (CPU1 @0x08000000): HSEM take/release
// as COREID 0, IPCC CH1 ping to the CM0+ core, then verify the shared
// words the CM0+ side left behind. Polling guests (no IRQ delivery
// needed; the native pin dualcore_ipcc_sharedmem_roundtrip covers the
// IRQ lines). Prints "WB55 DUAL PASS" on success.
//
// Seats (STM32WB55_CM4 SVD / ipcc.rs / hsem.rs):
//   IPCC @0x58000C00  C1CR+0x00 C1MR+0x04 C1SCR+0x08 C1TO2SR+0x0C
//                     C2CR+0x10 C2MR+0x14 C2SCR+0x18 C2TOC1SR+0x1C
//   HSEM @0x58001400  R0+0x00 CR+0x140 (key 0xA5C3<<16)
//   USART1 @0x40013800 new layout (CR1/BRR/ISR@0x1C TXE.7/TDR@0x28)
#include <stdint.h>

#define RCC_BASE     0x58000000u
#define RCC_AHB2ENR  (*(volatile uint32_t *)(RCC_BASE + 0x4C))
#define RCC_APB2ENR  (*(volatile uint32_t *)(RCC_BASE + 0x60))
#define GPIOA_BASE   0x48000000u
#define GPIOA_MODER  (*(volatile uint32_t *)(GPIOA_BASE + 0x00))
#define GPIOA_AFRH   (*(volatile uint32_t *)(GPIOA_BASE + 0x24))
#define USART1_BASE  0x40013800u
#define USART_CR1    (*(volatile uint32_t *)(USART1_BASE + 0x00))
#define USART_BRR    (*(volatile uint32_t *)(USART1_BASE + 0x0C))
#define USART_ISR    (*(volatile uint32_t *)(USART1_BASE + 0x1C))
#define USART_TDR    (*(volatile uint32_t *)(USART1_BASE + 0x28))

#define IPCC_BASE    0x58000C00u
#define IPCC_C1CR    (*(volatile uint32_t *)(IPCC_BASE + 0x00))
#define IPCC_C1MR    (*(volatile uint32_t *)(IPCC_BASE + 0x04))
#define IPCC_C1SCR   (*(volatile uint32_t *)(IPCC_BASE + 0x08))
#define IPCC_C1TO2SR (*(volatile uint32_t *)(IPCC_BASE + 0x0C))
#define IPCC_C2TO1SR (*(volatile uint32_t *)(IPCC_BASE + 0x1C))

#define HSEM_BASE    0x58001400u
#define HSEM_R0      (*(volatile uint32_t *)(HSEM_BASE + 0x00))
#define HSEM_CR      (*(volatile uint32_t *)(HSEM_BASE + 0x140))

#define SHARED       (*(volatile uint32_t *)0x20000100u)
#define HS_RES_C1    (*(volatile uint32_t *)0x20000104u)
#define HS_RES_C2    (*(volatile uint32_t *)0x20000108u)
#define C2_DONE      (*(volatile uint32_t *)0x2000010Cu)
#define C2_SEEN      (*(volatile uint32_t *)0x20000110u)

static void uart_init(void) {
    RCC_AHB2ENR |= (1u << 0) | (1u << 1);
    RCC_APB2ENR |= (1u << 14);
    GPIOA_MODER &= ~((3u << 12) | (3u << 14));
    GPIOA_MODER |= (2u << 12) | (2u << 14);
    GPIOA_AFRH = (GPIOA_AFRH & ~((0xFu << 24) | (0xFu << 28))) | ((7u << 24) | (7u << 28));
    USART_BRR = 16000000u / 115200u;
    USART_CR1 = (1u << 0) | (1u << 2) | (1u << 3);
}
static void uart_putchar(char c) {
    for (int t = 0; t < 100000 && !(USART_ISR & (1u << 7)); t++);
    USART_TDR = (uint32_t)(uint8_t)c;
}
static void uart_puts(const char *s) { while (*s) uart_putchar(*s++); }
static void uart_u32(uint32_t v) {
    char buf[12]; int i = 0;
    if (!v) { uart_putchar('0'); return; }
    while (v) { buf[i++] = (char)('0' + v % 10); v /= 10; }
    while (i) uart_putchar(buf[--i]);
}
static void uart_hex8(uint32_t v) {
    const char *h = "0123456789ABCDEF";
    for (int i = 7; i >= 0; i--) uart_putchar(h[(v >> (i * 4)) & 0xF]);
}
static void dmb(void) { __asm__ volatile ("dmb" ::: "memory"); }

int main(void) {
    uart_init();
    uart_puts("=== WB55 DUAL CM4 ===\r\n");
    int fail = 0;

    // HSEM sem0 take as COREID 0 / PROCID 0x11, then release.
    HSEM_R0 = (0u << 8) | 0x11u;
    uint32_t r0 = HSEM_R0;
    HS_RES_C1 = r0;
    uart_puts("CM4 HSEM0 take=0x"); uart_hex8(r0); uart_puts("\r\n");
    if (!(r0 & 0x80000000u) || ((r0 >> 8) & 0xFu) != 0u) fail = 1;
    dmb();
    HSEM_CR = (0xA5C3u << 16) | (0u << 8);
    dmb();

    // Shared word + IPCC CH1 ping (C1->C2). RXOIE on (pend latched;
    // this guest polls, delivery stays off in the harness).
    SHARED = 41u;
    IPCC_C1CR = 1u;
    IPCC_C1MR &= ~((1u << 0) | (1u << 16));
    dmb();
    IPCC_C1SCR = (1u << 16);
    uart_puts("CM4 IPCC ping CH1 sent\r\n");

    uint32_t guard = 0;
    while (!(IPCC_C2TO1SR & 1u) && ++guard < 200000000u) {}
    if (!(IPCC_C2TO1SR & 1u)) { uart_puts("CM4 TIMEOUT waiting CM0+ reply\r\n"); fail = 1; }

    uint32_t shared = SHARED;
    uart_puts("CM4 SHARED="); uart_u32(shared); uart_puts("\r\n");
    if (shared != 42u) fail = 1;
    uint32_t hs2 = HS_RES_C2;
    uart_puts("CM4 CM0+ HSEM0=0x"); uart_hex8(hs2); uart_puts("\r\n");
    if (!(hs2 & 0x80000000u) || ((hs2 >> 8) & 0xFu) != 1u) fail = 1;
    if (C2_SEEN != 41u) fail = 1;
    if (C2_DONE != 1u) fail = 1;

    IPCC_C1SCR = (1u << 0); // receiver clears C2->C1 CH1 flag
    dmb();
    uart_puts(fail ? "WB55 DUAL FAIL\r\n" : "WB55 DUAL PASS\r\n");
    for (;;) { for (volatile int i = 0; i < 4000; i++); }
}
