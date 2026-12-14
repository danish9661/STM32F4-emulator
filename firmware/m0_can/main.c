// STM32F042 (CANtact) bare-metal CAN proof: bxCAN loopback init +
// one staged TX (prints TXOK when the model arbitrates/completes it),
// then polls RX FIFO0 and prints every frame the host injects via
// canInject. Built -mcpu=cortex-m0 and run under strictCm0 — the
// richer-firmware proof for the Tier-3 F0 board record (the Arduino
// build proves boot; this proves a real peripheral driver path).
// Expect:
//   === F042 CAN ===
//   CAN ready
//   TXOK
//   RX id=00000123 data=HELLO!!!
#define CAN1_BASE 0x40006400
#define CAN_MCR   (*(volatile unsigned int *)(CAN1_BASE + 0x00))
#define CAN_TSR   (*(volatile unsigned int *)(CAN1_BASE + 0x08))
#define CAN_RF0R  (*(volatile unsigned int *)(CAN1_BASE + 0x0C))
#define CAN_BTR   (*(volatile unsigned int *)(CAN1_BASE + 0x1C))
#define CAN_RIR0  (*(volatile unsigned int *)(CAN1_BASE + 0x1B0))
#define CAN_RDLR0 (*(volatile unsigned int *)(CAN1_BASE + 0x1B8))
#define CAN_RDHR0 (*(volatile unsigned int *)(CAN1_BASE + 0x1BC))
#define CAN_TIR0  (*(volatile unsigned int *)(CAN1_BASE + 0x180))
#define CAN_TDTR0 (*(volatile unsigned int *)(CAN1_BASE + 0x184))
#define CAN_TDLR0 (*(volatile unsigned int *)(CAN1_BASE + 0x188))
#define CAN_TDHR0 (*(volatile unsigned int *)(CAN1_BASE + 0x18C))
#define CAN_FMR   (*(volatile unsigned int *)(CAN1_BASE + 0x200))
#define CAN_FS1R  (*(volatile unsigned int *)(CAN1_BASE + 0x20C))
#define CAN_FA1R  (*(volatile unsigned int *)(CAN1_BASE + 0x21C))
#define CAN_FILT0 (*(volatile unsigned int *)(CAN1_BASE + 0x240))

#define RCC_BASE 0x40021000
#define RCC_AHBENR  (*(volatile unsigned int *)(RCC_BASE + 0x14))
#define RCC_APB2ENR (*(volatile unsigned int *)(RCC_BASE + 0x18))
#define RCC_APB1ENR (*(volatile unsigned int *)(RCC_BASE + 0x1C))

#define USART1_BASE 0x40013800
#define U_CR1 (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define U_BRR (*(volatile unsigned int *)(USART1_BASE + 0x0C))
#define U_ISR (*(volatile unsigned int *)(USART1_BASE + 0x1C))
#define U_TDR (*(volatile unsigned int *)(USART1_BASE + 0x28))

static void uart_init(void) {
    RCC_AHBENR |= (1 << 17);   // GPIOAEN
    RCC_APB2ENR |= (1 << 14);  // USART1EN
    U_BRR = 8000000 / 115200;
    U_CR1 = (1 << 0) | (1 << 2) | (1 << 3); // UE|RE|TE
}

static void uart_putchar(char c) {
    while (!(U_ISR & (1 << 7))); // TXE
    U_TDR = (unsigned char)c;
}

static void uart_puts(const char *s) { while (*s) uart_putchar(*s++); }

static void uart_hex8(unsigned int v) {
    for (int i = 7; i >= 0; i--) {
        unsigned int nib = (v >> (i * 4)) & 0xF;
        uart_putchar(nib < 10 ? '0' + nib : 'A' + nib - 10);
    }
}

int main(void) {
    uart_init();
    uart_puts("=== F042 CAN ===\r\n");

    RCC_APB1ENR |= (1 << 25); // CANEN
    CAN_MCR = 1;              // INRQ: init mode
    CAN_BTR = 0x00000034 | (1u << 30); // ~500k @8MHz + LBKM loopback
    CAN_FMR = 1;              // FINIT
    CAN_FS1R = 0xFFFFFFFF;    // all 32-bit scale
    CAN_FILT0 = 0;            // id0 = 0
    *(volatile unsigned int *)(CAN1_BASE + 0x244) = 0; // mask0 = 0 (pass all)
    CAN_FA1R = 1;             // bank0 active
    CAN_FMR = 0;
    CAN_MCR = 0;              // normal mode (loopback via BTR LBKM)
    uart_puts("CAN ready\r\n");

    // Stage one TX frame (id 0x321, "PING"); print TXOK on completion.
    CAN_TIR0 = 0x321u << 21;
    CAN_TDTR0 = 4;
    CAN_TDLR0 = 0x474E4950u; // "PING" LE
    CAN_TDHR0 = 0;
    CAN_TIR0 |= 1;           // TXRQ
    while (!(CAN_TSR & (1 << 0))) { }
    uart_puts("TXOK\r\n");

    for (;;) {
        if (CAN_RF0R & 0x3) { // FMP0 > 0
            unsigned int id = (CAN_RIR0 >> 21) & 0x7FF;
            unsigned int dl = CAN_RDLR0;
            unsigned int dh = CAN_RDHR0;
            CAN_RF0R = 1 << 5; // RFOM0 release
            // Loopback self-frame (our TX): skip silently.
            if (id == 0x321) continue;
            uart_puts("RX id=");
            uart_hex8(id);
            uart_puts(" data=");
            for (int i = 0; i < 4; i++) {
                unsigned char b = (dl >> (i * 8)) & 0xFF;
                uart_putchar(b >= 32 && b < 127 ? (char)b : '.');
            }
            for (int i = 0; i < 4; i++) {
                unsigned char b = (dh >> (i * 8)) & 0xFF;
                uart_putchar(b >= 32 && b < 127 ? (char)b : '.');
            }
            uart_puts("\r\n");
        }
    }
}
