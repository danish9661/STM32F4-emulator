// WB55 dual-core proof, CM0+ side (CPU2 @0x08080000, strict M0+):
// wait for IPCC CH1 from CM4, record + increment the shared word,
// take HSEM sem0 as COREID 1, clear + reply on CH1, release, mark
// done in shared RAM (no UART: CM4 owns USART1 in this proof).
//
// Seats (ipcc.rs / hsem.rs): IPCC @0x58000C00 (C2CR+0x10 C2SCR+0x18
// C1TO2SR+0x0C), HSEM @0x58001400 (R0+0x00 CR+0x140 key 0xA5C3<<16).
#include <stdint.h>

#define IPCC_BASE    0x58000C00u
#define IPCC_C2CR    (*(volatile uint32_t *)(IPCC_BASE + 0x10))
#define IPCC_C2SCR   (*(volatile uint32_t *)(IPCC_BASE + 0x18))
#define IPCC_C1TO2SR (*(volatile uint32_t *)(IPCC_BASE + 0x0C))

#define HSEM_BASE    0x58001400u
#define HSEM_R0      (*(volatile uint32_t *)(HSEM_BASE + 0x00))
#define HSEM_CR      (*(volatile uint32_t *)(HSEM_BASE + 0x140))

#define SHARED       (*(volatile uint32_t *)0x20000100u)
#define HS_RES_C2    (*(volatile uint32_t *)0x20000108u)
#define C2_DONE      (*(volatile uint32_t *)0x2000010Cu)
#define C2_SEEN      (*(volatile uint32_t *)0x20000110u)

int main(void) {
    // Wait for the CM4 CH1 ping.
    uint32_t guard = 0;
    while (!(IPCC_C1TO2SR & 1u) && ++guard < 400000000u) {}
    if (!(IPCC_C1TO2SR & 1u)) { C2_DONE = 0xDEADu; for (;;) {} }

    uint32_t seen = SHARED;
    C2_SEEN = seen;
    SHARED = seen + 1u;

    // HSEM sem0 take as COREID 1 / PROCID 0x22 (CM4 released first).
    HSEM_R0 = (1u << 8) | 0x22u;
    HS_RES_C2 = HSEM_R0;

    IPCC_C2SCR = (1u << 0);  // CH1C: clear C1->C2 CH1 flag
    IPCC_C2SCR = (1u << 16); // CH1S: generate C2->C1 CH1

    HSEM_CR = (0xA5C3u << 16) | (1u << 8); // release COREID-1 sems
    C2_DONE = 1u;
    for (;;) {}
}
