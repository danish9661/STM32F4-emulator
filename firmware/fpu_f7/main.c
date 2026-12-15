// FPU guest proof for the STM32F7 family (F767ZI/F756ZG/F765II/F769II,
// Cortex-M7 VFPv4-SP): enables CP10/CP11, runs exact-bit-pattern
// single-precision ops (add/sub/mul/div/sqrt/fused multiply-add/
// int->float convert) via inline asm, prints per-op markers over
// USART1 (new-layout map, like blinky_f746). One bin runs on all
// four maps (USART1 @0x40011000, FLASH 1M / RAM 320K = F756 sizes).

#define RCC_BASE    0x40023800
#define USART1_BASE 0x40011000
// New-style USART map: CR1@0x00 (UE=bit0), BRR@0x0C, ISR@0x1C (TXE=bit7), TDR@0x28.
#define USART_CR1   (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_BRR   (*(volatile unsigned int *)(USART1_BASE + 0x0C))
#define USART_ISR   (*(volatile unsigned int *)(USART1_BASE + 0x1C))
#define USART_TDR   (*(volatile unsigned int *)(USART1_BASE + 0x28))
#define SCB_CPACR   (*(volatile unsigned int *)0xE000ED88)

static void uart_init(void) {
    *(volatile unsigned int *)(RCC_BASE + 0x30) |= (1 << 0); // GPIOA clock
    *(volatile unsigned int *)0x40023844 |= (1 << 4); // USART1 clock (APB2)
    *(volatile unsigned int *)0x40020000 = (*(volatile unsigned int *)0x40020000 & ~0xF) | 0xA; // PA9 AF7
    *(volatile unsigned int *)0x40020024 = (*(volatile unsigned int *)0x40020024 & ~0xF0) | 0x70; // PA10 AF7
    USART_BRR = 16000000 / 115200;
    USART_CR1 = (1 << 0) | (1 << 2) | (1 << 3); // UE | RE | TE
}

static void uart_putchar(char c) {
    while (!(USART_ISR & (1 << 7)));
    USART_TDR = c;
}

static void uart_puts(const char *s) {
    while (*s) uart_putchar(*s++);
}

static unsigned fbits(float f) {
    unsigned u;
    __asm__ volatile("vmov %0, %1" : "=r"(u) : "w"(f));
    return u;
}

#define ASM1(op, a, b) ({ float r; __asm__ volatile(op " %0, %1, %2" : "=w"(r) : "w"(a), "w"(b) : "cc"); r; })
#define ASM1R(op, a)   ({ float r; __asm__ volatile(op " %0, %1" : "=w"(r) : "w"(a) : "cc"); r; })

static int fails = 0;
static void check(const char *name, unsigned got, unsigned want) {
    if (got == want) {
        uart_puts(name);
        uart_puts(" OK\r\n");
    } else {
        uart_puts(name);
        uart_puts(" BAD\r\n");
        fails++;
    }
}

int main(void) {
    uart_init();
    SCB_CPACR |= 0x00F00000u; // CP10 + CP11 full access
    __asm__ volatile("dsb");
    __asm__ volatile("isb");

    volatile float a = 1.5f, b = 2.5f, c = 2.25f, d = 0.25f, e = 7.0f, g = 2.0f;
    volatile float sq = 2.25f;
    volatile int iv = 3;

    check("FADD", fbits(ASM1("vadd.f32", a, c)), 0x40700000u);       // 1.5+2.25 = 3.75
    check("FSUB", fbits(ASM1("vsub.f32", e, a)), 0x40B00000u);       // 7-1.5 = 5.5
    check("FMUL", fbits(ASM1("vmul.f32", a, b)), 0x40700000u);       // 1.5*2.5 = 3.75
    check("FDIV", fbits(ASM1("vdiv.f32", e, g)), 0x40600000u);       // 7/2 = 3.5
    check("FSQRT", fbits(ASM1R("vsqrt.f32", sq)), 0x3FC00000u);      // sqrt(2.25) = 1.5
    {
        float r = d; // VFMA accumulator is the destination register
        __asm__ volatile("vfma.f32 %0, %1, %2" : "+w"(r) : "w"(a), "w"(b) : "cc");
        check("FFMA", fbits(r), 0x40800000u);                        // 0.25 + 1.5*2.5 = 4.0
    }
    {
        volatile float r = (float)iv; // vcvt.f32.s32 emitted by compiler
        check("FCVT", fbits(r), 0x40400000u);                        // (float)3 = 3.0
    }

    if (fails == 0) {
        uart_puts("FPU F7 PASS\r\n");
    } else {
        uart_puts("FPU F7 FAIL\r\n");
    }
    for (;;) { }
    return 0;
}
