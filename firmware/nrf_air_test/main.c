// NRF24 air-pair proof: ONE STM32F407 carrying TWO nRF24L01+
// register-file peers — node A on SPI1 (CS=PA4), node B on SPI2
// (CS=PB12) — talking over the engine's Rust-side radio
// environment (spi_regfile.rs nrf_air_attempt). Register-level
// guest script (no RF24 library): configures both radios over
// real SPI, then asserts the air semantics on the STATUS /
// FIFO_STATUS surface guest drivers poll:
//   1. matched channel+address: payload-exact TX->RX, TX_DS set,
//      RX_DR/pipe0, R_RX_PL_WID, W1C clear of TX_DS.
//   2. wrong channel with ACK requested: MAX_RT, head retained,
//      peer empty; FLUSH_TX + W1C recover.
//   3. W_TX_PAYLOAD_NOACK on a wrong channel: fire-and-forget
//      (TX_DS, popped), never MAX_RT.

#define RCC_AHB1ENR (*(volatile unsigned int *)0x40023830)
#define RCC_APB1ENR (*(volatile unsigned int *)0x40023840)
#define RCC_APB2ENR (*(volatile unsigned int *)0x40023844)

#define GPIOA_BASE 0x40020000u
#define GPIOB_BASE 0x40020400u
#define GPIO_MODER(base) (*(volatile unsigned int *)((base) + 0x00))
#define GPIO_AFRH(base)  (*(volatile unsigned int *)((base) + 0x24))
#define GPIO_BSRR(base)  (*(volatile unsigned int *)((base) + 0x18))

#define USART1_BASE 0x40011000u
#define USART_SR  (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_DR  (*(volatile unsigned int *)(USART1_BASE + 0x04))
#define USART_BRR (*(volatile unsigned int *)(USART1_BASE + 0x08))
#define USART_CR1 (*(volatile unsigned int *)(USART1_BASE + 0x0C))

#define SPI1_BASE 0x40013000u
#define SPI2_BASE 0x40003800u
#define SPI_CR1(base) (*(volatile unsigned int *)((base) + 0x00))
#define SPI_SR(base)  (*(volatile unsigned int *)((base) + 0x08))
#define SPI_DR(base)  (*(volatile unsigned int *)((base) + 0x0C))

typedef struct {
    unsigned base;
    unsigned bsrr;
    int cs;
} Node;

static const Node nodeA = { SPI1_BASE, GPIOA_BASE + 0x18, 4 };  // SPI1, CS PA4
static const Node nodeB = { SPI2_BASE, GPIOB_BASE + 0x18, 12 }; // SPI2, CS PB12

static int pass_count = 0, fail_count = 0;

static void uart_init(void) {
    RCC_APB2ENR |= (1 << 4);
    GPIO_MODER(GPIOA_BASE) &= ~((3 << 18) | (3 << 20));
    GPIO_MODER(GPIOA_BASE) |= ((2 << 18) | (2 << 20));
    GPIO_AFRH(GPIOA_BASE) |= ((7 << 4) | (7 << 8));
    USART_CR1 = 0;
    USART_BRR = 364;
    USART_CR1 = (1 << 13) | (1 << 3) | (1 << 2);
}

static void uart_puts(const char *s) {
    while (*s) { while (!(USART_SR & (1 << 7))); USART_DR = *s++; }
}

static void uart_hex8(unsigned v) {
    for (int i = 1; i >= 0; i--) {
        int nib = (v >> (i * 4)) & 0xF;
        while (!(USART_SR & (1 << 7)));
        USART_DR = (unsigned)(nib < 10 ? '0' + nib : 'A' + nib - 10);
    }
}

static void test(const char *name, int cond) {
    uart_puts("  ");
    uart_puts(cond ? "PASS" : "FAIL");
    uart_puts(" ");
    uart_puts(name);
    uart_puts("\r\n");
    if (cond) pass_count++; else fail_count++;
}

static void cs_low(const Node *n) { *(volatile unsigned *)n->bsrr = (1u << (n->cs + 16)); }
static void cs_high(const Node *n) { *(volatile unsigned *)n->bsrr = (1u << n->cs); }

static unsigned char xfer(const Node *n, unsigned char b) {
    SPI_DR(n->base) = b;
    while (!(SPI_SR(n->base) & 1)); // RXNE
    return (unsigned char)SPI_DR(n->base);
}

static unsigned char nrf_status(const Node *n) {
    cs_low(n);
    unsigned char s = xfer(n, 0xFF); // NOP: STATUS first byte
    cs_high(n);
    return s;
}

static void wr_reg(const Node *n, unsigned char reg, unsigned char v) {
    cs_low(n); xfer(n, 0x20 | reg); xfer(n, v); cs_high(n);
}

static unsigned char rd_reg(const Node *n, unsigned char reg) {
    cs_low(n); xfer(n, reg); unsigned char v = xfer(n, 0xFF); cs_high(n);
    return v;
}

static void wr_burst(const Node *n, unsigned char cmd, const unsigned char *data, int len) {
    cs_low(n); xfer(n, cmd);
    for (int i = 0; i < len; i++) xfer(n, data[i]);
    cs_high(n);
}

static void cmd1(const Node *n, unsigned char cmd) {
    cs_low(n); xfer(n, cmd); cs_high(n);
}

static void wr_payload(const Node *n, unsigned char cmd, const char *s, int len) {
    cs_low(n); xfer(n, cmd);
    for (int i = 0; i < len; i++) xfer(n, (unsigned char)s[i]);
    cs_high(n);
}

static void spi_init(unsigned base) {
    SPI_CR1(base) = (1 << 2) | (1 << 9) | (1 << 8) | (4 << 3); // MSTR|SSM|SSI|BR/32
    SPI_CR1(base) |= (1 << 6);                                 // SPE
}

int main(void) {
    RCC_AHB1ENR |= (1 << 0) | (1 << 1);   // GPIOA/B
    RCC_APB2ENR |= (1 << 12);             // SPI1
    RCC_APB1ENR |= (1 << 14);             // SPI2

    uart_init();
    uart_puts("\r\n=== NRF24 air pair (SPI1 node A / SPI2 node B) ===\r\n");

    // PA4 CS output (idle HIGH), PA5/6/7 SPI1 AF5.
    GPIO_MODER(GPIOA_BASE) &= ~(3u << 8);
    GPIO_MODER(GPIOA_BASE) |= (1u << 8);
    GPIO_BSRR(GPIOA_BASE) = (1u << 4);
    GPIO_MODER(GPIOA_BASE) &= ~((3u << 10) | (3u << 12) | (3u << 14));
    GPIO_MODER(GPIOA_BASE) |= ((2u << 10) | (2u << 12) | (2u << 14));
    GPIO_AFRH(GPIOA_BASE) &= ~((0xFu << 20) | (0xFu << 24) | (0xFu << 28));
    GPIO_AFRH(GPIOA_BASE) |= ((5u << 20) | (5u << 24) | (5u << 28));
    // PB12 CS output (idle HIGH), PB13/14/15 SPI2 AF5.
    GPIO_MODER(GPIOB_BASE) &= ~(3u << 24);
    GPIO_MODER(GPIOB_BASE) |= (1u << 24);
    GPIO_BSRR(GPIOB_BASE) = (1u << 12);
    GPIO_MODER(GPIOB_BASE) &= ~((3u << 26) | (3u << 28) | (3u << 30));
    GPIO_MODER(GPIOB_BASE) |= ((2u << 26) | (2u << 28) | (2u << 30));
    GPIO_AFRH(GPIOB_BASE) &= ~((0xFu << 20) | (0xFu << 24) | (0xFu << 28));
    GPIO_AFRH(GPIOB_BASE) |= ((5u << 20) | (5u << 24) | (5u << 28));

    spi_init(SPI1_BASE);
    spi_init(SPI2_BASE);

    static const unsigned char addr[5] = {0xE7, 0xE7, 0xE7, 0xE7, 0xE7};

    // Node B: receiver. CONFIG=EN_CRC|PWR_UP|PRX, ch 0x28, 5B addr.
    wr_reg(&nodeB, 0x00, 0x0B);
    wr_reg(&nodeB, 0x01, 0x01); // EN_AA pipe0
    wr_reg(&nodeB, 0x02, 0x03); // EN_RXADDR p0+p1
    wr_reg(&nodeB, 0x03, 0x03); // SETUP_AW 5 bytes
    wr_reg(&nodeB, 0x05, 0x28); // RF_CH 40
    wr_burst(&nodeB, 0x2A, addr, 5); // RX_ADDR_P0
    wr_reg(&nodeB, 0x11, 5);    // RX_PW_P0
    cmd1(&nodeB, 0xE2);         // FLUSH_RX

    // Node A: transmitter. CONFIG=EN_CRC|PWR_UP|PTX.
    wr_reg(&nodeA, 0x00, 0x0A);
    wr_reg(&nodeA, 0x01, 0x01); // EN_AA pipe0
    wr_reg(&nodeA, 0x02, 0x03);
    wr_reg(&nodeA, 0x03, 0x03);
    wr_reg(&nodeA, 0x04, 0x1A); // SETUP_RETR
    wr_reg(&nodeA, 0x05, 0x28);
    wr_burst(&nodeA, 0x30, addr, 5); // TX_ADDR
    wr_burst(&nodeA, 0x2A, addr, 5); // RX_ADDR_P0 (ACK pipe)
    cmd1(&nodeA, 0xE1);         // FLUSH_TX

    unsigned char sa, sb;
    uart_puts("idle A status:"); uart_hex8(nrf_status(&nodeA)); uart_puts("\r\n");
    uart_puts("idle B status:"); uart_hex8(nrf_status(&nodeB)); uart_puts("\r\n");

    // ── 1. matched pair: payload-exact delivery + TX_DS ──────────
    wr_payload(&nodeA, 0xA0, "PING!", 5); // W_TX_PAYLOAD (ACK)
    sa = nrf_status(&nodeA);
    uart_puts("A status after TX:"); uart_hex8(sa); uart_puts("\r\n");
    test("A TX_DS set", (sa & 0x20) != 0);
    test("A TX_DS via R_REGISTER STATUS", (rd_reg(&nodeA, 0x07) & 0x20) != 0);
    test("A TX FIFO empty (FIFO_STATUS)", (rd_reg(&nodeA, 0x17) & 0x10) != 0);
    sb = nrf_status(&nodeB);
    uart_puts("B status after RX:"); uart_hex8(sb); uart_puts("\r\n");
    test("B RX_DR set", (sb & 0x40) != 0);
    test("B RX_P_PIPE == 0", (sb & 0x0E) == 0);
    test("B R_RX_PL_WID == 5", rd_reg(&nodeB, 0x60) == 5);
    {
        static const char want[5] = {'P', 'I', 'N', 'G', '!'};
        int ok = 1;
        cs_low(&nodeB); xfer(&nodeB, 0x61); // R_RX_PAYLOAD
        for (int i = 0; i < 5; i++) if (xfer(&nodeB, 0xFF) != (unsigned char)want[i]) ok = 0;
        cs_high(&nodeB);
        test("B payload exact PING!", ok);
    }
    test("B drained status 0x0E", nrf_status(&nodeB) == 0x0E);
    test("B RX_EMPTY after pop", (rd_reg(&nodeB, 0x17) & 0x01) != 0);
    wr_reg(&nodeA, 0x07, 0x20); // W1C TX_DS
    test("A TX_DS W1C cleared", nrf_status(&nodeA) == 0x0E);

    // ── 2. wrong channel + ACK: MAX_RT, head retained ────────────
    wr_reg(&nodeB, 0x05, 0x29);
    wr_payload(&nodeA, 0xA0, "HELLO", 5);
    sa = nrf_status(&nodeA);
    uart_puts("A status wrong-ch:"); uart_hex8(sa); uart_puts("\r\n");
    test("A MAX_RT set", (sa & 0x10) != 0);
    test("A TX_DS clear", (sa & 0x20) == 0);
    test("A head retained (TX not empty)", (rd_reg(&nodeA, 0x17) & 0x10) == 0);
    test("B nothing delivered", nrf_status(&nodeB) == 0x0E);
    cmd1(&nodeA, 0xE1);         // FLUSH_TX drops the retained head
    wr_reg(&nodeA, 0x07, 0x30); // W1C MAX_RT|TX_DS
    test("A recovered after FLUSH+W1C", nrf_status(&nodeA) == 0x0E);
    wr_reg(&nodeB, 0x05, 0x28);

    // ── 3. NOACK on wrong channel: fire-and-forget ───────────────
    wr_reg(&nodeB, 0x05, 0x29);
    wr_payload(&nodeA, 0xB0, "VOID", 4); // W_TX_PAYLOAD_NOACK
    sa = nrf_status(&nodeA);
    uart_puts("A status noack:"); uart_hex8(sa); uart_puts("\r\n");
    test("A TX_DS set (noack)", (sa & 0x20) != 0);
    test("A MAX_RT clear (noack)", (sa & 0x10) == 0);
    test("A TX FIFO empty (noack)", (rd_reg(&nodeA, 0x17) & 0x10) != 0);
    test("B still nothing", nrf_status(&nodeB) == 0x0E);
    wr_reg(&nodeB, 0x05, 0x28);
    wr_reg(&nodeA, 0x07, 0x20);

    uart_puts("NRF AIR DONE pass=");
    uart_hex8((unsigned)pass_count);
    uart_puts(" fail=");
    uart_hex8((unsigned)fail_count);
    uart_puts("\r\n");
    for (;;) { }
}
