// FDCAN programmed-layout guest proof for STM32H743 (FDCAN2):
// programs the message-RAM layout exactly as HAL/Zephyr do — area
// start fields are absolute SRAMCAN word offsets — using the Zephyr
// stm32h7.dtsi FDCAN2 partition (SRAMCAN+0x350 bytes, word 0xD4;
// mram-cfg <0x350 28 8 3 3 0 3 3>, 72-byte elements):
//   words: std@0(28) ext@28(8x2w) rx0@44(3x18w) rx1@98(3x18w)
//          rxbuf@152 txev@152(3x2w) tx@158(3x18w)
// A standard list filter (0x321 -> FIFO0) is written at
// SRAMCAN+0x350, a TX element at SRAMCAN+0x350+158*4, and the frame
// is sent in internal loopback (TEST.LBCK). PASS requires the RX
// element (ID/DLC/"PING") and the Tx event FIFO element to land at
// the programmed SRAMCAN words. On the pre-fix model (per-node RAM
// arrays + partition subtraction) the RX element landed in the
// wrong window and this guest read 0 there.
// UART: USART3 PD8/PD9 AF7 @0x40004800 (Nucleo-144 H743ZI VCP),
// new-layout seats (CR1@0x00 BRR@0x0C ISR@0x1C TDR@0x28).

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

#define FDCAN2_BASE  0x4000A400u
#define SRAMCAN_BASE 0x4000AC00u
#define PART_WORDS   (0x350u / 4u) /* Zephyr fdcan2 byte offset 0x350 */
#define RAM          (SRAMCAN_BASE + 0x350u)
#define R(off)       (*(volatile unsigned int *)(FDCAN2_BASE + (off)))
#define W(off)       (*(volatile unsigned int *)(RAM + (off)))

static void uart_init(void) {
    RCC_AHB4ENR |= (1u << 3);            // GPIOD clock
    RCC_APB1LENR |= (1u << 18);          // USART3 clock
    GPIOD_MODER &= ~((3u << 16) | (3u << 18));
    GPIOD_MODER |= (2u << 16) | (2u << 18);
    GPIOD_AFRH = (GPIOD_AFRH & ~0xFFu) | 0x77u;
    USART_BRR = 16000000u / 115200u;
    USART_CR1 = (1u << 0) | (1u << 2) | (1u << 3);
}
static void uart_putchar(char c) {
    for (int t = 0; t < 100000 && !(USART_ISR & (1u << 7)); t++);
    USART_TDR = (unsigned int)(unsigned char)c;
}
static void uart_puts(const char *s) { while (*s) uart_putchar(*s++); }
static void uart_hex(unsigned int v) {
    for (int s = 28; s >= 0; s -= 4) {
        unsigned n = (v >> s) & 0xF;
        uart_putchar(n < 10 ? (char)('0' + n) : (char)('a' + n - 10));
    }
}

int main(void) {
    uart_init();
    uart_puts("=== FDCAN H7 programmed layout ===\r\n");

    R(0x18) = (1u << 9) | 1u;                    // CCCR: CCE | INIT
    R(0x1C) = 0x00070C06u;                       // NBTP
    R(0xBC) = 7u | (7u << 4) | (7u << 8);        // RXESC: 64B elements
    R(0xC8) = 7u;                                // TXESC: 64B elements
    R(0x84) = (28u << 16) | (PART_WORDS << 2);               // SIDFC
    R(0x88) = (8u << 16) | ((PART_WORDS + 28u) << 2);        // XIDFC
    R(0xA0) = (3u << 16) | ((PART_WORDS + 44u) << 2);        // RXF0C
    R(0xB0) = (3u << 16) | ((PART_WORDS + 98u) << 2);        // RXF1C
    R(0xAC) = (PART_WORDS + 152u) << 2;                      // RXBC
    R(0xF0) = (3u << 16) | ((PART_WORDS + 152u) << 2);       // TXEFC
    R(0xC0) = (3u << 24) | ((PART_WORDS + 158u) << 2);       // TXBC (queue)
    R(0x18) = (1u << 9);                                     // leave INIT
    R(0x10) = (1u << 4);                                     // TEST.LBCK

    W(0) = (1u << 30) | (1u << 27) | (0x321u << 16) | 0x321u; // std list -> FIFO0
    W(158u * 4u + 0) = 0x321u << 18;                           // TX elem0 ID
    W(158u * 4u + 4) = (1u << 23) | (4u << 16);                // EFC | DLC=4
    W(158u * 4u + 8) = 0x474E4950u;                            // "PING"
    R(0xD0) = 1u;                                              // TXBAR buf0

    unsigned t = 0;
    while (!(R(0x50) & (1u << 7)) && ++t < 3000000u) { }        // poll IR.TC
    unsigned tc = (R(0x50) >> 7) & 1u;
    unsigned fl = R(0xA4) & 0xFu;
    unsigned rx0 = W(44u * 4u);
    unsigned rx1 = W(44u * 4u + 4);
    unsigned rxd = W(44u * 4u + 8);
    unsigned tev = W(152u * 4u);

    uart_puts("tc="); uart_hex(tc);
    uart_puts(" fl="); uart_hex(fl);
    uart_puts(" id="); uart_hex(rx0 >> 18);
    uart_puts(" dlc="); uart_hex((rx1 >> 16) & 0xFu);
    uart_puts(" data="); uart_hex(rxd);
    uart_puts(" tev="); uart_hex(tev >> 18);
    uart_puts("\r\n");
    if (tc && fl == 1u && (rx0 >> 18) == 0x321u && ((rx1 >> 16) & 0xFu) == 4u
        && rxd == 0x474E4950u && (tev >> 18) == 0x321u) {
        uart_puts("FDCAN PROG PASS\r\n");
    } else {
        uart_puts("FDCAN PROG FAIL\r\n");
    }

    // Phase 2: dedicated Rx Buffer (SFEC=7, FDCAN_FILTER_TO_RXBUFFER).
    // Std filter0 rewritten HAL-style ((7<<27)|(ID1<<16)|RxBufferIndex=5),
    // RBSA moved to partition word 400 (RBDS=7 i.e. 64B/18w elements
    // from the RXESC write above), TX elem EFC cleared, loopback frame
    // 0x321 "PING" must land in Rx Buffer 5 (word 400+5*18) with
    // NDAT1 bit5 set and IR.DRX (bit19) set — not in FIFO0.
    R(0xAC) = (PART_WORDS + 400u) << 2;                 // RXBC RBSA=word400
    W(0) = (7u << 27) | (0x321u << 16) | 5u;            // SFEC=7 -> RxBuf5
    W(490u * 4u + 0) = 0;                               // RxBuf5 elem word0 clear
    W(490u * 4u + 4) = 0;
    W(490u * 4u + 8) = 0;
    W(158u * 4u + 4) = (4u << 16);                      // TX elem DLC=4, EFC=0
    R(0xD0) = 1u;                                       // TXBAR buf0
    unsigned t2 = 0;
    while (!(R(0x98) & (1u << 5)) && ++t2 < 3000000u) { } // poll NDAT1 bit5
    unsigned ndata = R(0x98);
    unsigned drx = (R(0x50) >> 19) & 1u;
    unsigned b0 = W(490u * 4u);
    unsigned b1 = W(490u * 4u + 4);
    unsigned bd = W(490u * 4u + 8);
    unsigned fl2 = R(0xA4) & 0xFu;

    uart_puts("rxbuf ndata=");
    uart_hex(ndata);
    uart_puts(" drx=");
    uart_hex(drx);
    uart_puts(" id=");
    uart_hex(b0 >> 18);
    uart_puts(" dlc=");
    uart_hex((b1 >> 16) & 0xFu);
    uart_puts(" data=");
    uart_hex(bd);
    uart_puts(" fl=");
    uart_hex(fl2);
    uart_puts("\r\n");
    if ((ndata & (1u << 5)) && drx == 1u && (b0 >> 18) == 0x321u
        && ((b1 >> 16) & 0xFu) == 4u && bd == 0x474E4950u && fl2 == 1u) {
        uart_puts("FDCAN RXBUF PASS\r\n");
    } else {
        uart_puts("FDCAN RXBUF FAIL\r\n");
    }
    for (;;) { }
}
