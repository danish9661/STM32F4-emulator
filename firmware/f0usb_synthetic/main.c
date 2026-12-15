/* SYNTHETIC bare-metal F0 USB CDC proof firmware (Attempt 3, f0usb2 hunt).
 * Written for this emulator hunt to prove the UsbWb (F1-style CNTR/ISTR/
 * BTABLE/PMA) model end-to-end (RM0091 flow: FRES -> PMA clear -> EP0
 * CONTROL -> enumeration -> bulk echo). NOT third-party firmware.
 * Target: STM32F072RB (Cortex-M0, 128K flash @0x08000000, 16K RAM).
 * Polling design (no USB IRQ): ISTR/EPRnR CTR polling.
 */
#include <stdint.h>

#define USB_BASE   0x40005C00u
#define PMA_BASE   0x40006000u
#define RCC_BASE   0x40021000u
#define USART1_BASE 0x40013800u

static volatile uint16_t *EPR(uint32_t ep) { return (volatile uint16_t *)(USB_BASE + ep * 4); }
#define CNTR   (*(volatile uint16_t *)(USB_BASE + 0x40))
#define ISTR   (*(volatile uint16_t *)(USB_BASE + 0x44))
#define DADDR  (*(volatile uint16_t *)(USB_BASE + 0x4C))
#define BTABLE (*(volatile uint16_t *)(USB_BASE + 0x50))

#define PMA16(off) (*(volatile uint16_t *)(PMA_BASE + (off)))

/* descriptor table at PMA+0 (BTABLE=0): ep*8 + field*2 */
static void desc_set(uint32_t ep, uint32_t field, uint16_t v) { PMA16(ep * 8 + field * 2) = v; }
static uint16_t desc_get(uint32_t ep, uint32_t field) { return PMA16(ep * 8 + field * 2); }

/* PMA buffer offsets (bytes) */
#define EP0_TX 0x40u
#define EP0_RX 0x80u
#define EP1_TX 0xC0u
#define EP2_RX 0x100u

#define ST_DISABLED 0u
#define ST_STALL    1u
#define ST_NAK      2u
#define ST_VALID    3u
#define EP_BULK     0u
#define EP_CONTROL  1u
#define EP_INT      3u

/* EPRnR write with toggle STAT semantics (RM0091): new = old ^ written.
 * DTOG bits are plain storage: pass current readback through.
 * CTR/SETUP: write 0 clears, 1 keeps. */
static void epr_set(uint32_t ep, uint8_t type, uint8_t ea, uint8_t stx, uint8_t srx,
                    int clr_ctr_tx, int clr_ctr_rx, int clr_setup)
{
    volatile uint16_t *r = EPR(ep);
    uint16_t cur = *r;
    uint16_t v = cur;
    v = (uint16_t)(v & ~((0x3u << 4) | (0x3u << 12)));
    v |= (uint16_t)((((cur >> 4) & 3u) ^ stx) << 4);
    v |= (uint16_t)((((cur >> 12) & 3u) ^ srx) << 12);
    v = (uint16_t)((v & ~0xFu) | (ea & 0xFu));
    v = (uint16_t)((v & ~(0x3u << 9) & ~(1u << 8)) | ((uint16_t)type << 9));
    if (clr_ctr_tx) v = (uint16_t)(v & ~(1u << 7));
    if (clr_ctr_rx) v = (uint16_t)(v & ~(1u << 15));
    if (clr_setup)  v = (uint16_t)(v & ~(1u << 11));
    *r = v;
}
static uint16_t epr_read(uint32_t ep) { return *EPR(ep); }

/* ---------- USART1 debug (PA9) ---------- */
static void uart_init(void)
{
    /* GPIOA clock (AHBENR bit17), USART1 clock (APB2ENR bit14) */
    *(volatile uint32_t *)(RCC_BASE + 0x14) |= (1u << 17);
    *(volatile uint32_t *)(RCC_BASE + 0x18) |= (1u << 14);
    /* PA9 = AF1 (TX): MODER bits[19:18]=10 */
    volatile uint32_t *moder = (volatile uint32_t *)0x48000000u;
    *moder = (*moder & ~(0x3u << 18)) | (0x2u << 18);
    volatile uint32_t *afr = (volatile uint32_t *)(0x48000000u + 0x20);
    *afr = (*afr & ~(0xFu << 4)) | (1u << 4);
    volatile uint32_t *us = (volatile uint32_t *)USART1_BASE;
    us[3] = 0x682; /* BRR @+0x0C (new-style layout: CR1@0, ISR@0x1C, TDR@0x28) */
    us[0] = (1u << 3) | (1u << 0); /* CR1: TE + UE */
}
static void uart_putc(char c)
{
    volatile uint32_t *us = (volatile uint32_t *)USART1_BASE;
    while ((us[7] & (1u << 7)) == 0) { } /* ISR@0x1C TXE */
    us[10] = (uint32_t)(uint8_t)c; /* TDR@0x28 */
}
static void uart_puts(const char *s) { while (*s) uart_putc(*s++); }

/* ---------- descriptors ---------- */
static const uint8_t dev_desc[18] = {
    18, 1, 0x00, 0x02, 0x02, 0x00, 0x00, 64,
    0x83, 0x04, 0x40, 0x57, 0x00, 0x01, 1, 2, 0, 1
};
static const uint8_t cfg_desc[32] = {
    /* config */
    9, 2, 32, 0, 1, 1, 0, 0x80, 0xFA,
    /* interface: CDC class, 2 bulk eps */
    9, 4, 0, 0, 2, 0x02, 0x02, 0x01, 0,
    /* EP1 IN bulk */
    7, 5, 0x81, 0x02, 64, 0, 0,
    /* EP2 OUT bulk */
    7, 5, 0x02, 0x02, 64, 0, 0
};
static const uint8_t str0_desc[4] = { 4, 3, 0x09, 0x04 };
static const uint8_t str1_desc[16] = {
    16, 3, 'S',0,'T',0,'M',0,'3',0,'2',0,'F',0,'0',0
};
static const uint8_t str2_desc[22] = {
    22, 3, 'F',0,'0',0,' ',0,'U',0,'S',0,'B',0,' ',0,'C',0,'D',0,'C',0
};
static uint8_t line_coding[7] = { 0x00, 0xC2, 0x01, 0x00, 0x00, 0x00, 0x08 };

enum { EP0_IDLE, EP0_DATA_IN, EP0_DATA_OUT, EP0_STATUS_IN, EP0_WAIT_STATUS };
static uint32_t ep0_state = EP0_IDLE;
static uint32_t ep0_want = 0;

static void pma_copy_out(uint32_t pma_off, const uint8_t *src, uint32_t n)
{
    for (uint32_t i = 0; i < n; i++) {
        uint32_t off = pma_off + i;
        uint16_t hw = PMA16(off & ~1u);
        if (i & 1) hw = (uint16_t)((hw & 0x00FFu) | ((uint16_t)src[i] << 8));
        else hw = (uint16_t)((hw & 0xFF00u) | src[i]);
        PMA16(off & ~1u) = hw;
    }
}
static void pma_copy_in(uint8_t *dst, uint32_t pma_off, uint32_t n)
{
    for (uint32_t i = 0; i < n; i++) {
        uint16_t hw = PMA16((pma_off + i) & ~1u);
        dst[i] = (uint8_t)((i & 1) ? (hw >> 8) : hw);
    }
}

static void ep0_send_in(const uint8_t *src, uint32_t n)
{
    if (n > 64) n = 64;
    pma_copy_out(EP0_TX, src, n);
    desc_set(0, 1, (uint16_t)n); /* COUNT_TX */
    epr_set(0, EP_CONTROL, 0, ST_VALID, ST_VALID, 0, 0, 0);
}
static void ep0_status_in(void)
{
    desc_set(0, 1, 0);
    epr_set(0, EP_CONTROL, 0, ST_VALID, ST_VALID, 0, 0, 0);
    ep0_state = EP0_STATUS_IN;
}
static void ep0_stall(void)
{
    epr_set(0, EP_CONTROL, 0, ST_STALL, ST_STALL, 0, 0, 0);
    ep0_state = EP0_IDLE;
}

static void arm_bulk(void)
{
    /* EP1 IN bulk: TX NAK until data, RX disabled */
    epr_set(1, EP_BULK, 1, ST_NAK, ST_DISABLED, 1, 1, 0);
    /* EP2 OUT bulk: RX VALID */
    epr_set(2, EP_BULK, 2, ST_DISABLED, ST_VALID, 1, 1, 0);
}

static void handle_setup(void)
{
    uint8_t s[8];
    pma_copy_in(s, EP0_RX, 8);
    uint8_t bm = s[0], req = s[1];
    uint16_t wValue = (uint16_t)(s[2] | (s[3] << 8));
    uint16_t wIndex = (uint16_t)(s[4] | (s[5] << 8));
    uint16_t wLength = (uint16_t)(s[6] | (s[7] << 8));
    (void)wIndex;
    ep0_want = wLength;
    /* clear SETUP + CTR_RX (keep stats valid) */
    epr_set(0, EP_CONTROL, 0, ST_NAK, ST_VALID, 0, 1, 1);

    if ((bm & 0x80) && req == 6) { /* GET_DESCRIPTOR */
        const uint8_t *src = 0; uint32_t len = 0;
        uint8_t dtype = (uint8_t)(wValue >> 8), didx = (uint8_t)(wValue & 0xFF);
        if (dtype == 1) { src = dev_desc; len = 18; }
        else if (dtype == 2) {
            src = cfg_desc; len = (wLength == 9) ? 9 : 32;
        } else if (dtype == 3) {
            if (didx == 0) { src = str0_desc; len = 4; }
            else if (didx == 1) { src = str1_desc; len = 16; }
            else if (didx == 2) { src = str2_desc; len = 22; }
        }
        if (!src) { ep0_stall(); return; }
        if (len > wLength) len = wLength;
        ep0_send_in(src, len);
        ep0_state = EP0_DATA_IN;
        return;
    }
    if (bm == 0xA1 && req == 0x21) { /* GET_LINE_CODING */
        uint32_t n = wLength < 7 ? wLength : 7;
        ep0_send_in(line_coding, n);
        ep0_state = EP0_DATA_IN;
        return;
    }
    if ((bm & 0x80) && req == 0) { /* GET_STATUS: 2 zero bytes */
        static const uint8_t zeros[2] = {0, 0};
        ep0_send_in(zeros, wLength < 2 ? wLength : 2);
        ep0_state = EP0_DATA_IN;
        return;
    }
    if (bm == 0x21 && req == 0x20) { /* SET_LINE_CODING: data OUT */
        ep0_state = EP0_DATA_OUT;
        return;
    }
    if (bm == 0x00 && req == 5) { /* SET_ADDRESS */
        DADDR = (uint16_t)(0x80u | (wValue & 0x7Fu));
        ep0_status_in();
        return;
    }
    if (bm == 0x00 && req == 9) { /* SET_CONFIGURATION */
        if ((wValue & 0xFF) == 1) arm_bulk();
        ep0_status_in();
        return;
    }
    if ((bm & 0x7F) == 0x01 && (req == 0x22 )) { /* SET_CONTROL_LINE_STATE etc */
        ep0_status_in();
        return;
    }
    if (bm == 0x01 && (req == 1 || req == 3)) { /* CLEAR/SET_FEATURE */
        ep0_status_in();
        return;
    }
    /* unknown (incl. CDC class on iface variants) */
    if ((bm & 0x60) == 0x20) { ep0_status_in(); return; } /* class: accept */
    ep0_stall();
}

static void usb_init(void)
{
    /* USB clock enable: RCC_APB1ENR bit23 (storage in model) */
    *(volatile uint32_t *)(RCC_BASE + 0x1C) |= (1u << 23);
    /* FRES */
    CNTR = 1;
    /* clear PMA (model FRES already zeros it; belt+braces) */
    for (uint32_t i = 0; i < 256; i++) PMA16(i * 2) = 0;
    BTABLE = 0;
    /* descriptors: EP0/EP1/EP2 addrs + counts */
    desc_set(0, 0, (uint16_t)EP0_TX); desc_set(0, 1, 0);
    desc_set(0, 2, (uint16_t)EP0_RX); desc_set(0, 3, (uint16_t)((1u << 15) | (1u << 10))); /* 64B RX */
    desc_set(1, 0, (uint16_t)EP1_TX); desc_set(1, 1, 0);
    desc_set(1, 2, 0); desc_set(1, 3, 0);
    desc_set(2, 0, 0); desc_set(2, 1, 0);
    desc_set(2, 2, (uint16_t)EP2_RX); desc_set(2, 3, (uint16_t)((1u << 15) | (1u << 10)));
    /* CNTR: CTRM on, PDWN off */
    CNTR = (uint16_t)((1u << 15));
    /* clear ISTR.RESET */
    ISTR = (uint16_t)~(1u << 10);
    /* EP0 CONTROL: RX VALID, TX NAK (from reset values NAK/VALID: toggle-write same = keep) */
    epr_set(0, EP_CONTROL, 0, ST_NAK, ST_VALID, 1, 1, 1);
}

int main(void)
{
    uart_init();
    uart_puts("F0USB boot\r\n");
    usb_init();
    uart_puts("F0USB init done\r\n");
    uint32_t echoes = 0;
    for (;;) {
        uint16_t istr = ISTR;
        if (istr & (1u << 10)) { /* RESET */
            ISTR = (uint16_t)~(1u << 10);
            ep0_state = EP0_IDLE;
            uart_puts("F0USB reset\r\n");
            continue;
        }
        if (istr & (1u << 15)) { /* CTR */
            uint32_t ep = istr & 0xFu;
            uint32_t rx = (istr >> 4) & 1u;
            if (ep == 0) {
                uint16_t e0 = epr_read(0);
                if (e0 & (1u << 11)) { /* SETUP */
                    handle_setup();
                } else if ((e0 & (1u << 15)) && rx) { /* CTR_RX */
                    if (ep0_state == EP0_DATA_OUT) {
                        uint32_t n = desc_get(0, 3) & 0x3FF;
                        if (n > ep0_want) n = ep0_want;
                        pma_copy_in(line_coding, EP0_RX, n);
                        epr_set(0, EP_CONTROL, 0, ST_NAK, ST_VALID, 0, 1, 0);
                        ep0_status_in();
                    } else if (ep0_state == EP0_WAIT_STATUS) {
                        epr_set(0, EP_CONTROL, 0, ST_NAK, ST_VALID, 0, 1, 0);
                        ep0_state = EP0_IDLE;
                    } else {
                        epr_set(0, EP_CONTROL, 0, ST_NAK, ST_VALID, 0, 1, 0);
                    }
                } else if (e0 & (1u << 7)) { /* CTR_TX */
                    if (ep0_state == EP0_DATA_IN) {
                        epr_set(0, EP_CONTROL, 0, ST_NAK, ST_VALID, 1, 0, 0);
                        ep0_state = EP0_WAIT_STATUS;
                    } else if (ep0_state == EP0_STATUS_IN) {
                        epr_set(0, EP_CONTROL, 0, ST_NAK, ST_VALID, 1, 0, 0);
                        ep0_state = EP0_IDLE;
                    } else {
                        epr_set(0, EP_CONTROL, 0, ST_NAK, ST_VALID, 1, 0, 0);
                    }
                }
            } else if (ep == 2 && rx) { /* bulk OUT -> echo to EP1 */
                uint16_t e2 = epr_read(2);
                if (e2 & (1u << 15)) {
                    uint32_t n = desc_get(2, 3) & 0x3FF;
                    if (n > 64) n = 64;
                    for (uint32_t i = 0; i < n; i += 2) {
                        uint16_t hw = PMA16(EP2_RX + (i & ~1u));
                        PMA16(EP1_TX + (i & ~1u)) = hw;
                    }
                    desc_set(1, 1, (uint16_t)n);
                    epr_set(2, EP_BULK, 2, ST_DISABLED, ST_VALID, 0, 1, 0);
                    epr_set(1, EP_BULK, 1, ST_VALID, ST_DISABLED, 1, 0, 0);
                    echoes++;
                    if (echoes == 1) uart_puts("F0USB echo armed\r\n");
                }
            } else if (ep == 1 && !rx) { /* bulk IN done */
                uint16_t e1 = epr_read(1);
                if (e1 & (1u << 7)) {
                    epr_set(1, EP_BULK, 1, ST_NAK, ST_DISABLED, 1, 0, 0);
                }
            }
        }
    }
}
