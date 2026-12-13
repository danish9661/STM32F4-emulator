// USB test firmware for STM32WB55 (CM4 core): F1-style USB device
// (CNTR/ISTR/FNR/DADDR + EP0R..EP7R + packet RAM @0x40006800), polling,
// no interrupts. Boots on UART1 (WB F7-style USART, blinky_wb55 pattern),
// enumerates against the harness host (.pw-scratch/probe_usb_wb.mjs,
// which plays USB host through the model's usbwb_* exports — the
// netsim pattern, mirroring site/test_usb.mjs for the OTG block):
// init -> FRES -> USBRST -> EP0 control transfers (descriptors,
// address, config, CDC line coding) -> "USB enum done" -> 2x EP1 bulk
// echo -> "USB echo OK" -> done. STALL round-trip on string index 9.
//
// Register map (STM32WB55_CM4 SVD, peripheral USB @0x40006800):
//   EPnR   +0x00+n*4 (16-bit): EA[3:0] STAT_TX[5:4] DTOG_TX[6] CTR_TX[7]
//          EP_KIND[8] EP_TYPE[10:9] SETUP[11] STAT_RX[13:12] DTOG_RX[14] CTR_RX[15]
//          STAT encoding 00 DISABLED 01 STALL 10 NAK 11 VALID; STAT bits
//          are TOGGLE-encoded (new = old ^ written) — see set_stat_*.
//   CNTR   +0x40 FRES[0] PDWN[1] ... CTRM[15]
//   ISTR   +0x44 EP_ID[3:0] DIR[4] ... RESET[10] CTR[15] (SW bits: write-0 clears)
//   FNR    +0x48, DADDR +0x4C (ADD[6:0] EF[7]), BTABLE +0x50
//   PMA    packet RAM window at USB+0x100 (512 B, model window inside the
//          SVD 0x800 block); descriptors at BTABLE=0: EPn entry =
//          {ADDR_TX, COUNT_TX, ADDR_RX, COUNT_RX} halfwords (ADDR = off>>1).
// Clock: the WB SVD RCC has NO USB enable bit (AHB2ENR = GPIO only);
// USB power is CNTR.PDWN=0. The RCC writes below enable GPIOA/B +
// USART1 clocks only (blinky_wb55 pattern).
#include <stdint.h>

#define USB_BASE     0x40006800u
#define EP(n)        (*(volatile unsigned short *)(USB_BASE + 4*(n)))
#define CNTR         (*(volatile unsigned short *)(USB_BASE + 0x40))
#define ISTR         (*(volatile unsigned short *)(USB_BASE + 0x44))
#define DADDR        (*(volatile unsigned short *)(USB_BASE + 0x4C))
#define BTABLE       (*(volatile unsigned short *)(USB_BASE + 0x50))
#define PMA32(off)   (*(volatile unsigned int *)(USB_BASE + 0x100 + (off)))
// Halfword PMA access via aligned word accesses only: guest 16-bit MMIO
// reads at address%4==2 truncate in the Rust core (cpu/mem.rs read16
// takes the low half of the shifted word), and the PMA port is 16-bit
// on silicon — wrong halfword reads would zero COUNT/ADDR fields.
static unsigned short pma16_rd(unsigned int off) {
    unsigned int w = PMA32(off & ~3u);
    return (unsigned short)((off & 2) ? (w >> 16) : (w & 0xFFFFu));
}
static void pma16_wr(unsigned int off, unsigned short v) {
    unsigned int m = (off & 2) ? 0xFFFF0000u : 0x0000FFFFu;
    unsigned int val = (off & 2) ? ((unsigned int)v << 16) : (unsigned int)v;
    unsigned int a = off & ~3u;
    PMA32(a) = (PMA32(a) & ~m) | val;
}

#define STAT_DISABLED 0u
#define STAT_STALL    1u
#define STAT_NAK      2u
#define STAT_VALID    3u
#define EP_BULK       0u
#define EP_CONTROL    1u

// --- UART (blinky_wb55 pattern: RCC @0x58000000, USART1 @0x40013800) ---
#define RCC_BASE     0x58000000u
#define RCC_AHB2ENR  (*(volatile unsigned int *)(RCC_BASE + 0x4C))
#define RCC_APB2ENR  (*(volatile unsigned int *)(RCC_BASE + 0x60))
#define GPIOA_BASE   0x48000000u
#define GPIOA_MODER  (*(volatile unsigned int *)(GPIOA_BASE + 0x00))
#define GPIOA_AFRH   (*(volatile unsigned int *)(GPIOA_BASE + 0x24))
#define USART1_BASE  0x40013800u
#define USART_CR1    (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_BRR    (*(volatile unsigned int *)(USART1_BASE + 0x0C))
#define USART_ISR    (*(volatile unsigned int *)(USART1_BASE + 0x1C))
#define USART_TDR    (*(volatile unsigned int *)(USART1_BASE + 0x28))

static void uart_init(void) {
    RCC_AHB2ENR |= (1u << 0) | (1u << 1); // GPIOA + GPIOB clocks
    RCC_APB2ENR |= (1u << 14);            // USART1 clock
    GPIOA_MODER &= ~((3u << (6 * 2)) | (3u << (7 * 2)));
    GPIOA_MODER |= (2u << (6 * 2)) | (2u << (7 * 2));
    GPIOA_AFRH = (GPIOA_AFRH & ~((0xFu << (6 * 4)) | (0xFu << (7 * 4))))
               | ((7u << (6 * 4)) | (7u << (7 * 4)));
    USART_BRR = 16000000u / 115200u;
    USART_CR1 = (1u << 0) | (1u << 2) | (1u << 3); // UE | RE | TE
}
static void uart_putchar(char c) {
    for (int t = 0; t < 100000 && !(USART_ISR & (1u << 7)); t++);
    USART_TDR = (unsigned int)(unsigned char)c;
}
static void uart_puts(const char *s) { while (*s) uart_putchar(*s++); }
static void uart_hex(unsigned int v, int n) {
    for (int i = n - 1; i >= 0; i--) {
        unsigned int d = (v >> (i * 4)) & 0xF;
        uart_putchar(d < 10 ? '0' + d : 'A' + d - 10);
    }
}
static void fail(const char *why) {
    uart_puts("USB FAIL ");
    uart_puts(why);
    uart_puts("\r\n");
    for (;;);
}
#define WAIT(cond, tag) do { unsigned long t = 3000000; while (!(cond)) if (!t--) fail(tag); } while (0)

// --- descriptors (CDC-ACM, VID:PID 0483:5740; mirrors usb_cdc_test) ---
static const unsigned char dev_desc[] = {
    18, 1, 0x00, 0x02, 0x02, 0x00, 0x00, 64,
    0x83, 0x04, 0x40, 0x57, 0x00, 0x02, 1, 2, 3, 1,
};
static const unsigned char cfg_desc[] = {
    9, 2, 67, 0, 2, 1, 0, 0xC0, 50,
    9, 4, 0, 0, 1, 2, 2, 1, 0,
    5, 0x24, 0, 0x10, 1,
    5, 0x24, 1, 0, 1,
    4, 0x24, 2, 2,
    5, 0x24, 6, 0, 1,
    7, 5, 0x82, 3, 8, 0, 10,
    9, 4, 1, 0, 2, 0x0A, 0, 0, 0,
    7, 5, 0x01, 2, 64, 0, 0,
    7, 5, 0x81, 2, 64, 0, 0,
};
static const unsigned char str_lang[] = { 4, 3, 0x09, 0x04 };
static const unsigned char str_mfr[] = {
    20, 3, 'S',0,'T',0,'M',0,'3',0,'2',0,'W',0,'B',0,'5',0,'5',0,
};
static const unsigned char str_prod[] = {
    18, 3, 'C',0,'D',0,'C',0,' ',0,'E',0,'c',0,'h',0,'o',0,
};
static const unsigned char str_ser[] = { 10, 3, '0',0,'0',0,'0',0,'1',0 };
static const unsigned char line_coding[7] = { 0x00, 0xC2, 0x01, 0x00, 0x00, 0x00, 0x08 };

// PMA layout (BTABLE=0): descriptors 0x00..0x3F, EP0 RX 0x40, EP0 TX 0x80,
// EP1 RX 0xC0, EP1 TX 0x100 (64 B each).
#define EP0_RX_OFF 0x40u
#define EP0_TX_OFF 0x80u
#define EP1_RX_OFF 0xC0u
#define EP1_TX_OFF 0x100u

static int configured = 0;
static int echo_round = 0;

// --- EPR helpers (STAT bits are toggle-encoded: write old^desired) ---
static unsigned short epr_read(int ep) { return EP(ep); }
static void epr_write_preserve(int ep, unsigned short v) {
    // Zero both STAT fields in the written word so they are preserved
    // (delta 0); callers set STATs explicitly via set_stat_*.
    EP(ep) = (unsigned short)(v & ~((3u << 4) | (3u << 12)));
}
static void set_stat_tx(int ep, unsigned int desired) {
    unsigned short cur = epr_read(ep);
    unsigned int delta = ((cur >> 4) & 3u) ^ desired;
    EP(ep) = (unsigned short)((cur & ~((3u << 4) | (3u << 12))) | (delta << 4));
}
static void set_stat_rx(int ep, unsigned int desired) {
    unsigned short cur = epr_read(ep);
    unsigned int delta = ((cur >> 12) & 3u) ^ desired;
    EP(ep) = (unsigned short)((cur & ~((3u << 4) | (3u << 12))) | (delta << 12));
}
static void clear_ctr_tx(int ep) {
    EP(ep) = (unsigned short)(epr_read(ep) & ~((3u << 4) | (3u << 12)) & ~(1u << 7));
}
static void clear_ctr_rx(int ep) {
    EP(ep) = (unsigned short)(epr_read(ep) & ~((3u << 4) | (3u << 12)) & ~(1u << 15));
}
static void clear_ctr_rx_setup(int ep) {
    EP(ep) = (unsigned short)(epr_read(ep) & ~((3u << 4) | (3u << 12)) & ~((1u << 15) | (1u << 11)));
}
static void ep0_stall(void) {
    set_stat_tx(0, STAT_STALL);
    set_stat_rx(0, STAT_STALL);
}
static void ep0_unstall(void) {
    set_stat_tx(0, STAT_NAK);
    set_stat_rx(0, STAT_VALID);
}

// --- PMA copy helpers (halfword accesses only: the PMA port is 16-bit
// on silicon, and guest byte MMIO reads truncate in this core) ---
static void pma_write(unsigned int dst_off, const unsigned char *p, unsigned int len) {
    unsigned int i = 0;
    while (i + 1 < len) {
        pma16_wr(dst_off + i, (unsigned short)(p[i] | (p[i + 1] << 8)));
        i += 2;
    }
    if (i < len) pma16_wr(dst_off + i, p[i]);
}
static void pma_read(unsigned int src_off, unsigned char *p, unsigned int len) {
    unsigned int i = 0;
    while (i + 1 < len) {
        unsigned short w = pma16_rd(src_off + i);
        p[i] = (unsigned char)(w & 0xFF);
        p[i + 1] = (unsigned char)(w >> 8);
        i += 2;
    }
    if (i < len) p[i] = (unsigned char)(pma16_rd(src_off + i) & 0xFF);
}
static void pma_copy2(unsigned int dst_off, unsigned int src_off, unsigned int len) {
    unsigned int i = 0;
    while (i + 1 < len) {
        pma16_wr(dst_off + i, pma16_rd(src_off + i));
        i += 2;
    }
    if (i < len) pma16_wr(dst_off + i, pma16_rd(src_off + i));
}

// --- EP0 IN (data stage or ZLP): fill TX buf, arm VALID, await CTR_TX ---
static void ep0_in_send(const unsigned char *p, unsigned int len) {
    pma_write(EP0_TX_OFF, p, len);
    pma16_wr(0x02, (unsigned short)len); // COUNT0_TX
    set_stat_tx(0, STAT_VALID);
    WAIT(EP(0) & (1u << 7), "ep0in");
    clear_ctr_tx(0);
    set_stat_tx(0, STAT_NAK);
}
static void ep0_in_zlp(void) {
    pma16_wr(0x02, 0);
    set_stat_tx(0, STAT_VALID);
    WAIT(EP(0) & (1u << 7), "ep0zlp");
    clear_ctr_tx(0);
    set_stat_tx(0, STAT_NAK);
}

// --- SETUP handling ---
static void handle_setup(void) {
    unsigned char s[8];
    pma_read(EP0_RX_OFF, s, 8);
    unsigned int req = s[0] | (s[1] << 8);
    unsigned int val = s[2] | (s[3] << 8);
    unsigned int len = s[6] | (s[7] << 8);
    uart_puts("REQ ");
    uart_hex(req, 4);
    uart_puts("\r\n");
    switch (req) {
    case 0x0680: { // GET_DESCRIPTOR standard-IN
        const unsigned char *p = 0;
        unsigned int n = 0;
        unsigned int type = (val >> 8) & 0xFF, idx = val & 0xFF;
        if (type == 1) { p = dev_desc; n = sizeof(dev_desc); }
        else if (type == 2) { p = cfg_desc; n = sizeof(cfg_desc); }
        else if (type == 3) {
            if (idx == 0) { p = str_lang; n = sizeof(str_lang); }
            else if (idx == 1) { p = str_mfr; n = sizeof(str_mfr); }
            else if (idx == 2) { p = str_prod; n = sizeof(str_prod); }
            else if (idx == 3) { p = str_ser; n = sizeof(str_ser); }
            else if (idx == 9) {
                // STALL round-trip probe: hold the stall so the host
                // samples status 2, then clear (no status-stage wait —
                // the probing host only polls status).
                ep0_stall();
                uart_puts("USB stall set\r\n");
                for (volatile int i = 0; i < 200000; i++);
                ep0_unstall();
                uart_puts("USB stall clear\r\n");
                break;
            }
        }
        if (!p) { ep0_stall(); break; }
        if (n > len) n = len;
        ep0_in_send(p, n);
        break;
    }
    case 0x0500: // SET_ADDRESS
        ep0_in_zlp();
        DADDR = (unsigned short)((val & 0x7F) | (1u << 7));
        break;
    case 0x0900: { // SET_CONFIGURATION: enable EP1 bulk both dirs.
        ep0_in_zlp();
        unsigned short cur = epr_read(1);
        EP(1) = (unsigned short)((cur & ~0xFu & ~((3u << 4) | (3u << 12)) & ~(3u << 9))
                                 | 1u | (EP_BULK << 9));
        set_stat_rx(1, STAT_VALID);
        configured = 1;
        uart_puts("USB enum done\r\n");
        break;
    }
    case 0x0080: { // GET_STATUS device
        static const unsigned char z[2] = { 0, 0 };
        ep0_in_send(z, 2);
        break;
    }
    case 0x0100: // CLEAR_FEATURE
    case 0x0300: // SET_FEATURE
        ep0_in_zlp();
        break;
    case 0x2221: // SET_CONTROL_LINE_STATE (no data stage)
        ep0_in_zlp();
        break;
    case 0x2021: { // SET_LINE_CODING: 7-byte OUT then status IN
        WAIT(EP(0) & (1u << 15), "ep0lc");
        clear_ctr_rx(0);
        ep0_in_zlp();
        break;
    }
    case 0x21A1: // GET_LINE_CODING
        ep0_in_send(line_coding, 7);
        break;
    default:
        ep0_stall();
        break;
    }
}

static void usb_init(void) {
    CNTR = (1u << 0); // FRES
    WAIT(!(CNTR & 1u), "fres");
    ISTR = (unsigned short)(ISTR & !(1u << 10)); // clear RESET
    BTABLE = 0;
    // Descriptors (PMA): EP0 RX/TX bufs, RX prog = BL_SIZE=1 NUM_BLOCK=1 (64 B).
    pma16_wr(0x00, (unsigned short)(EP0_TX_OFF >> 1) << 1);  // ADDR0_TX
    pma16_wr(0x02, 0);                                       // COUNT0_TX
    pma16_wr(0x04, (unsigned short)(EP0_RX_OFF >> 1) << 1);  // ADDR0_RX
    pma16_wr(0x06, (unsigned short)((1u << 15) | (1u << 10))); // COUNT0_RX prog
    // EP1 descriptors (armed at SET_CONFIGURATION).
    pma16_wr(0x08, (unsigned short)(EP1_TX_OFF >> 1) << 1);  // ADDR1_TX
    pma16_wr(0x0A, 0);                                       // COUNT1_TX
    pma16_wr(0x0C, (unsigned short)(EP1_RX_OFF >> 1) << 1);  // ADDR1_RX
    pma16_wr(0x0E, (unsigned short)((1u << 15) | (1u << 10))); // COUNT1_RX prog
    // EP0R: EA=0 TYPE=CONTROL; STATs preserved (reset: TX NAK, RX VALID).
    epr_write_preserve(0, (unsigned short)((epr_read(0) & ~(3u << 9)) | (EP_CONTROL << 9)));
    // EP1R: EA=1 TYPE=BULK (STATs stay DISABLED until configured).
    epr_write_preserve(1, (unsigned short)((epr_read(1) & ~0xFu & ~(3u << 9)) | 1u));
    CNTR = (unsigned short)((1u << 15) | (1u << 10)); // CTRM | RESETM, PDWN=0
    uart_puts("USB init done\r\n");
}

int main(void) {
    uart_init();
    uart_puts("=== USB WB Test ===\r\n");
    usb_init();
    WAIT(ISTR & (1u << 10), "usbrst");
    ISTR = (unsigned short)(ISTR & !(1u << 10));
    uart_puts("USBRST\r\n");
    for (;;) {
        WAIT(ISTR & (1u << 15), "rx");
        unsigned int i = ISTR;
        int ep = (int)(i & 0xF);
        int dir_rx = (i >> 4) & 1;
        if (dir_rx) {
            if (ep == 0) {
                if (EP(0) & (1u << 11)) { // SETUP
                    clear_ctr_rx_setup(0);
                    handle_setup();
                } else {
                    clear_ctr_rx(0); // status-stage OUT consumed
                }
            } else if (ep == 1 && configured) {
                unsigned int n = pma16_rd(0x0E) & 0x3FF;
                if (n > 64) n = 64;
                pma_copy2(EP1_TX_OFF, EP1_RX_OFF, n);
                clear_ctr_rx(1);
                pma16_wr(0x0A, (unsigned short)n); // COUNT1_TX
                set_stat_tx(1, STAT_VALID);
                WAIT(EP(1) & (1u << 7), "ep1in");
                clear_ctr_tx(1);
                set_stat_tx(1, STAT_NAK);
                set_stat_rx(1, STAT_VALID);
                echo_round++;
                uart_puts("USB echo ");
                uart_putchar('0' + echo_round);
                uart_puts("\r\n");
                if (echo_round >= 2) {
                    uart_puts("USB echo OK\r\nUSB done\r\n");
                    for (;;);
                }
            } else {
                if (ep >= 0 && ep < 8) clear_ctr_rx(ep);
            }
        } else {
            if (ep >= 0 && ep < 8) clear_ctr_tx(ep);
        }
    }
}
