// USB OTG FS HOST DMA firmware (polling, no interrupts).
// Proves the DWC2 host-channel DMA engine end-to-end (AGENTS §257):
// GUSBCFG.FHMOD host mode, HPRT port-reset/enable sequence, then a
// bulk IN transfer (ch0, EP1-IN) whose bytes must land in guest RAM
// at HDMA, and a bulk OUT transfer (ch2, EP1-OUT) whose bytes must
// be sourced from guest RAM at HDMA — all with GAHBCFG.DMAEN set.
// Channel 1 is avoided: HAINT/HAINTMSK (0x520/0x524) alias its
// HCCHAR/HCINTMSK in the model (and silicon DWC2 host-channel map).
//
// Flow: banner -> host init (CSRST, FHMOD, DMAEN) -> port reset ->
// "HOST PORT EN" -> arm IN -> "HOST IN ARMED" -> XFRC -> verify RAM
// buffer + HDMA advance + XFRSIZ residue -> "HOST IN PASS" ->
// arm OUT -> "HOST OUT ARMED" -> XFRC -> verify -> "HOST DMA PASS".
// Any timeout prints "HOST FAIL <tag>" plus a register dump and spins.
#include <stdint.h>

#define USB_BASE    0x50000000
#define GAHBCFG     (*(volatile unsigned int *)(USB_BASE + 0x008))
#define GUSBCFG     (*(volatile unsigned int *)(USB_BASE + 0x00C))
#define GRSTCTL     (*(volatile unsigned int *)(USB_BASE + 0x010))
#define GINTSTS     (*(volatile unsigned int *)(USB_BASE + 0x014))
#define GINTMSK     (*(volatile unsigned int *)(USB_BASE + 0x018))
#define GRXFSIZ     (*(volatile unsigned int *)(USB_BASE + 0x024))
#define GCCFG       (*(volatile unsigned int *)(USB_BASE + 0x038))
#define HCSIZ       (*(volatile unsigned int *)(USB_BASE + 0x400))
#define HPRT0       (*(volatile unsigned int *)(USB_BASE + 0x440))
// Host channel n at USB_BASE+0x500+n*0x20: CHAR+0x00 INTMSK+0x04 INT+0x08
// TSIZ+0x10 DMA(HDMA)+0x14.
#define HC0_CHAR    (*(volatile unsigned int *)(USB_BASE + 0x500))
#define HC0_INTMSK  (*(volatile unsigned int *)(USB_BASE + 0x504))
#define HC0_INT     (*(volatile unsigned int *)(USB_BASE + 0x508))
#define HC0_TSIZ    (*(volatile unsigned int *)(USB_BASE + 0x510))
#define HC0_DMA     (*(volatile unsigned int *)(USB_BASE + 0x514))
#define HC2_CHAR    (*(volatile unsigned int *)(USB_BASE + 0x540))
#define HC2_INTMSK  (*(volatile unsigned int *)(USB_BASE + 0x544))
#define HC2_INT     (*(volatile unsigned int *)(USB_BASE + 0x548))
#define HC2_TSIZ    (*(volatile unsigned int *)(USB_BASE + 0x550))
#define HC2_DMA     (*(volatile unsigned int *)(USB_BASE + 0x554))
#define HAINTMSK    (*(volatile unsigned int *)(USB_BASE + 0x524))

// HCCHAR bits: MPSIZ[10:0] EPNUM[14:11] EPDIR[15] EPTYPE[19:18] CHENA[30]
#define HC_EPDIR    (1u << 15)
#define HC_EPTYPE_BULK (2u << 18)
#define HC_CHENA    (1u << 30)
// HCINT bits
#define HCI_XFRC    (1u << 0)
#define HCI_CHHLT   (1u << 1)
// HCTSIZ fields
#define HCT_XFRSIZ_MASK 0x7FFFFu
// HPRT0 bits
#define HPR_PRTEN   (1u << 1)
#define HPR_PRTRST  (1u << 12)

// --- UART2 (DISCO_F407VG Serial: PA2/PA3, the test console) ---
#define RCC_BASE    0x40023800
#define GPIOA_BASE  0x40020000
#define USART2_BASE 0x40004400
#define USART_SR    (*(volatile unsigned int *)(USART2_BASE + 0x00))
#define USART_DR    (*(volatile unsigned int *)(USART2_BASE + 0x04))
#define USART_BRR   (*(volatile unsigned int *)(USART2_BASE + 0x08))
#define USART_CR1   (*(volatile unsigned int *)(USART2_BASE + 0x0C))
static void uart_init(void) {
    *(volatile unsigned int *)(RCC_BASE + 0x30) |= (1 << 0);   // GPIOAEN
    *(volatile unsigned int *)(RCC_BASE + 0x40) |= (1 << 17);  // USART2EN
    // PA2/PA3: AF (MODER=10), AF7 (USART2), high speed.
    *(volatile unsigned int *)(GPIOA_BASE + 0x00) =
        (*(volatile unsigned int *)(GPIOA_BASE + 0x00) & ~0xF0u) | 0xA0u;
    *(volatile unsigned int *)(GPIOA_BASE + 0x20) =
        (*(volatile unsigned int *)(GPIOA_BASE + 0x20) & ~0xFF00u) | 0x7700u;
    *(volatile unsigned int *)(GPIOA_BASE + 0x08) |= 0xF0u;
    USART_BRR = 16000000 / 115200;
    USART_CR1 = (1 << 13) | (1 << 3) | (1 << 2);
}
static void uart_putchar(char c) {
    while (!(USART_SR & (1 << 7)));
    USART_DR = c;
}
static void uart_puts(const char *s) { while (*s) uart_putchar(*s++); }
static void uart_hex(unsigned int v, int n) {
    for (int i = n - 1; i >= 0; i--) {
        unsigned int d = (v >> (i * 4)) & 0xF;
        uart_putchar(d < 10 ? '0' + d : 'A' + d - 10);
    }
}
static void fail(const char *why) {
    uart_puts("HOST FAIL ");
    uart_puts(why);
    uart_puts("\r\n");
    uart_puts("HC0INT=");
    uart_hex(HC0_INT, 8);
    uart_puts(" HC0TSIZ=");
    uart_hex(HC0_TSIZ, 8);
    uart_puts(" HC0DMA=");
    uart_hex(HC0_DMA, 8);
    uart_puts(" HC2INT=");
    uart_hex(HC2_INT, 8);
    uart_puts(" HC2TSIZ=");
    uart_hex(HC2_TSIZ, 8);
    uart_puts(" HC2DMA=");
    uart_hex(HC2_DMA, 8);
    uart_puts("\r\n");
    for (;;);
}
#define WAIT(cond, tag) do { unsigned long t = 3000000; while (!(cond)) if (!t--) fail(tag); } while (0)

// DMA buffers (aligned: HDMA moves are word-granular on the wire side).
static unsigned char in_buf[64] __attribute__((aligned(4)));
static unsigned char out_buf[64] __attribute__((aligned(4)));

// 16-byte bulk-IN payload the harness device answers with.
static const unsigned char in_expect[16] = {
    'B','u','l','k','I','n','D','a','t','a','-','1','2','3','4','5'
};
// 8-byte bulk-OUT payload staged in guest RAM for the device to take.
static const unsigned char out_payload[8] = { 'D','M','A','-','O','U','T','!' };

static void host_init(void) {
    // Clocks: OTG FS + PA11/PA12 AF10 (same seats as usb_cdc_test).
    *(volatile unsigned int *)(RCC_BASE + 0x34) |= (1 << 7); // OTGFSEN
    *(volatile unsigned int *)0x40020000 |= 0x2A00000;   // PA11+PA12 AF
    *(volatile unsigned int *)0x40020008 |= 0x3C00000;   // high speed
    *(volatile unsigned int *)0x40020028 |= 0x000AA000;  // AF10 both
    GCCFG |= (1 << 16) | (1 << 21); // PWRDWN + NOVBUSSENS
    GRSTCTL |= 1;                   // core soft reset (clears config)
    WAIT(!(GRSTCTL & 1), "csrst");
    // Host mode AFTER CSRST: CSRST wipes GUSBCFG, FHMOD must follow it.
    GUSBCFG = (1 << 29);            // FHMOD: force host mode
    GAHBCFG = 1u | (1u << 5);       // GEA (global int) + DMAEN
    GRXFSIZ = 128;
    // Flush RX/TX FIFOs (DWC2 init sequence; harmless in DMA mode).
    GRSTCTL |= (1 << 4);
    WAIT(!(GRSTCTL & (1 << 4)), "rxflsh");
    GRSTCTL |= (1 << 5) | (0x10 << 6);
    WAIT(!(GRSTCTL & (1 << 5)), "txflsh");
    HAINTMSK = 0xFFFF;
    GINTMSK |= (1 << 17);           // HCHINT mask (polling anyway)
    uart_puts("HOST INIT HCSIZ=");
    uart_hex(HCSIZ, 4);
    uart_puts("\r\n");
    // Port reset: drive PRTRST, poll until the port enables.
    HPRT0 |= HPR_PRTRST;
    WAIT((HPRT0 & HPR_PRTEN) != 0, "porten");
    uart_puts("HOST PORT EN HPRT=");
    uart_hex(HPRT0, 8);
    uart_puts("\r\n");
}

int main(void) {
    uart_init();
    uart_puts("=== USB HOST DMA Test ===\r\n");

    // Sentinel-fill the IN buffer so a stale/missing DMA land is visible;
    // stage the OUT payload the device must receive.
    for (unsigned int i = 0; i < sizeof(in_buf); i++) in_buf[i] = 0xEE;
    for (unsigned int i = 0; i < sizeof(out_buf); i++) out_buf[i] = 0xEE;
    for (unsigned int i = 0; i < sizeof(out_payload); i++) out_buf[i] = out_payload[i];
    uart_puts("INBUF=");
    uart_hex((unsigned int)(uintptr_t)in_buf, 8);
    uart_puts(" OUTBUF=");
    uart_hex((unsigned int)(uintptr_t)out_buf, 8);
    uart_puts("\r\n");

    host_init();

    // --- Bulk IN on ch0 / EP1-IN (0x81), MPSIZ 64, XFRSIZ 64 ---
    HC0_INT = 0xFFFF;               // W1C clear stale HCINT
    HC0_INTMSK = HCI_XFRC | HCI_CHHLT;
    HC0_TSIZ = 64u | (1u << 19);    // XFRSIZ=64, PKTCNT=1
    HC0_DMA = (unsigned int)(uintptr_t)in_buf;
    HC0_CHAR = 64u | (1u << 11) | HC_EPDIR | HC_EPTYPE_BULK | HC_CHENA;
    uart_puts("HOST IN ARMED\r\n");
    WAIT(HC0_INT & HCI_XFRC, "inxfrc");
    // Register law at completion: 16 of 64 bytes delivered.
    if ((HC0_TSIZ & HCT_XFRSIZ_MASK) != 48u) fail("inresidue");
    if (HC0_DMA != (unsigned int)(uintptr_t)(in_buf + 16)) fail("inhdma");
    // Bytes must be in guest RAM at HDMA. The model drains the staged
    // DMA job at the CPU loop-top, so re-check briefly before failing.
    unsigned int ok = 0;
    for (unsigned long t = 0; t < 100000 && !ok; t++) {
        ok = 1;
        for (unsigned int i = 0; i < 16; i++)
            if (in_buf[i] != in_expect[i]) { ok = 0; break; }
    }
    if (!ok) fail("inbytes");
    if (in_buf[16] != 0xEE) fail("inguard");
    uart_puts("HOST IN PASS\r\n");

    // --- Bulk OUT on ch2 / EP1-OUT (0x01), MPSIZ 64, XFRSIZ 8 ---
    HC2_INT = 0xFFFF;
    HC2_INTMSK = HCI_XFRC | HCI_CHHLT;
    HC2_TSIZ = 8u | (1u << 19);     // XFRSIZ=8, PKTCNT=1
    HC2_DMA = (unsigned int)(uintptr_t)out_buf;
    HC2_CHAR = 64u | (1u << 11) | HC_EPTYPE_BULK | HC_CHENA;
    uart_puts("HOST OUT ARMED\r\n");
    WAIT(HC2_INT & HCI_XFRC, "outxfrc");
    if ((HC2_TSIZ & HCT_XFRSIZ_MASK) != 0u) fail("outresidue");
    if (HC2_DMA != (unsigned int)(uintptr_t)(out_buf + 8)) fail("outhdma");
    if (HC2_INT & HCI_CHHLT) { /* CHHLT expected on completion */ }
    uart_puts("HOST OUT PASS\r\nHOST DMA PASS\r\n");
    for (;;);
}
