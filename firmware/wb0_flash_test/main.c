// WB0 FLASH_CTRL bare-metal proof (durable; site/test_wb0flash.mjs):
// HAL-shaped register
// sequence — clear flags (IRQRAW w1c), load ADDRESS (word offset) +
// DATA0..3, write COMMAND opcode, poll CMDDONE in IRQRAW.
// Output: ITM stimulus port 0 -> UART console.
#define FLASH_BASE 0x40001000u
#define F_COMMAND  (*(volatile unsigned int *)(FLASH_BASE + 0x00))
#define F_CONFIG   (*(volatile unsigned int *)(FLASH_BASE + 0x04))
#define F_IRQSTAT  (*(volatile unsigned int *)(FLASH_BASE + 0x08))
#define F_IRQRAW   (*(volatile unsigned int *)(FLASH_BASE + 0x10))
#define F_ADDRESS  (*(volatile unsigned int *)(FLASH_BASE + 0x18))
#define F_PAGEPROT0 (*(volatile unsigned int *)(FLASH_BASE + 0x34))
#define F_DATA0    (*(volatile unsigned int *)(FLASH_BASE + 0x40))
#define F_DATA1    (*(volatile unsigned int *)(FLASH_BASE + 0x44))
#define F_DATA2    (*(volatile unsigned int *)(FLASH_BASE + 0x48))
#define F_DATA3    (*(volatile unsigned int *)(FLASH_BASE + 0x4C))

#define FLASH_START 0x10040000u
#define PAGE_SIZE 0x800u
#define TEST_PAGE 255u /* last 2 KB page of the 512 KB WB09 array */
#define PAGE_ADDR (FLASH_START + TEST_PAGE * PAGE_SIZE)

#define CMDDONE (1u << 0)
#define CMDSTART (1u << 1)
#define CMDERR (1u << 2)
#define ILLCMD (1u << 3)
#define SLEEPERR (1u << 5)

#define CMD_ERASE 0x11u
#define CMD_WRITE 0x33u
#define CMD_SLEEP 0xAAu
#define CMD_WAKEUP 0xBBu
#define CMD_BURST 0xCCu

static void itm_init(void) {
    *(volatile unsigned int *)0xE0000E80 = 1; /* TCR.ITMENA */
    *(volatile unsigned int *)0xE0000E00 = 1; /* TER[0] */
}
static void putc_(char c) { *(volatile unsigned char *)0xE0000000 = (unsigned char)c; }
static void puts_(const char *s) { while (*s) putc_(*s++); }
static void fail(const char *what) {
    puts_("WB0 FLASH FAIL: ");
    puts_(what);
    puts_("\r\n");
    for (;;) { }
}

/* Poll CMDDONE with a generous bound; returns raw status. */
static unsigned int wait_done(void) {
    for (unsigned int i = 0; i < 2000000u; i++) {
        unsigned int r = F_IRQRAW;
        if (r & CMDDONE) return r;
    }
    fail("timeout waiting CMDDONE");
    return 0;
}

static void clear_flags(void) { F_IRQRAW = CMDDONE | CMDSTART | CMDERR | ILLCMD; }

static void erase_page(unsigned int page) {
    clear_flags();
    F_ADDRESS = (page * PAGE_SIZE) >> 2;
    F_COMMAND = CMD_ERASE;
    wait_done();
}

static void write_word(unsigned int addr, unsigned int data) {
    clear_flags();
    F_ADDRESS = (addr - FLASH_START) >> 2;
    F_DATA0 = data;
    F_COMMAND = CMD_WRITE;
    wait_done();
}

static unsigned int read_word(unsigned int addr) {
    return *(volatile unsigned int *)addr;
}

int main(void) {
    itm_init();
    puts_("WB0 FLASH start\r\n");

    /* Erase test page, verify erased. */
    erase_page(TEST_PAGE);
    if (read_word(PAGE_ADDR) != 0xFFFFFFFFu) fail("page not erased");

    /* Single-word program + readback. */
    write_word(PAGE_ADDR, 0xDEADBEEFu);
    if (read_word(PAGE_ADDR) != 0xDEADBEEFu) fail("write readback");
    puts_("WRITE ok\r\n");

    /* NOR semantics: second program only clears bits. */
    write_word(PAGE_ADDR, 0x0F0F0F0Fu);
    if (read_word(PAGE_ADDR) != (0xDEADBEEFu & 0x0F0F0F0Fu)) fail("NOR semantics");
    puts_("NOR ok\r\n");

    /* Burst program of 4 words at +16. */
    clear_flags();
    F_ADDRESS = ((PAGE_ADDR + 16u - FLASH_START) >> 2);
    F_DATA0 = 0x11223344u;
    F_DATA1 = 0x55667788u;
    F_DATA2 = 0x99AABBCCu;
    F_DATA3 = 0xDDEEFF00u;
    F_COMMAND = CMD_BURST;
    wait_done();
    if (read_word(PAGE_ADDR + 16) != 0x11223344u ||
        read_word(PAGE_ADDR + 20) != 0x55667788u ||
        read_word(PAGE_ADDR + 24) != 0x99AABBCCu ||
        read_word(PAGE_ADDR + 28) != 0xDDEEFF00u) fail("burst readback");
    puts_("BURST ok\r\n");

    /* PAGEPROT: segment covering the test page blocks the write. */
    F_PAGEPROT0 = (TEST_PAGE << 8) | 1u; /* SEG0 offset=255 size=1 */
    write_word(PAGE_ADDR + 32, 0x12345678u);
    if (read_word(PAGE_ADDR + 32) != 0xFFFFFFFFu) fail("pageprot did not block");
    F_PAGEPROT0 = 0;
    puts_("PAGEPROT ok\r\n");

    /* Illegal opcode latches ILLCMD. */
    clear_flags();
    F_COMMAND = 0x99u;
    {
        unsigned int r = F_IRQRAW;
        if (!(r & ILLCMD)) fail("illegal opcode not flagged");
    }
    puts_("ILLCMD ok\r\n");

    /* SLEEP gates programming; WAKEUP re-enables it. */
    clear_flags();
    F_COMMAND = CMD_SLEEP;
    wait_done();
    clear_flags();
    F_ADDRESS = (PAGE_ADDR + 32u - FLASH_START) >> 2;
    F_DATA0 = 0xABCDEF01u;
    F_COMMAND = CMD_WRITE;
    if (!(F_IRQRAW & SLEEPERR)) fail("sleep gate not flagged");
    if (read_word(PAGE_ADDR + 32) != 0xFFFFFFFFu) fail("sleep write leaked");
    clear_flags();
    F_COMMAND = CMD_WAKEUP;
    wait_done();
    write_word(PAGE_ADDR + 32, 0xABCDEF01u);
    if (read_word(PAGE_ADDR + 32) != 0xABCDEF01u) fail("post-wakeup write");
    puts_("SLEEP ok\r\n");

    /* Re-erase proves the erase path a second time. */
    erase_page(TEST_PAGE);
    if (read_word(PAGE_ADDR) != 0xFFFFFFFFu) fail("re-erase");
    if (read_word(PAGE_ADDR + 32) != 0xFFFFFFFFu) fail("re-erase burst area");

    puts_("WB0 FLASH PASS\r\n");
    for (;;) { }
}
