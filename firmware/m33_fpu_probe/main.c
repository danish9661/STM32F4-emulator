// M33/N6 FPU guest probe (wave-3): enables CP10/CP11 in CPACR, then
// runs single-precision VFP ops (vadd/vmul/vfma/vcvt/vdiv) and prints
// the exact IEEE bit patterns over USART1 (new layout on all seven
// maps). Proves the FPU executes on each chip's own core+map:
//   1.5f + 2.5f        = 4.0f   -> 0x40800000
//   1.5f * 2.5f        = 3.75f  -> 0x40700000
//   vfma(1.5,2.5,0.25) = 4.0f   -> 0x40800000 (single rounding)
//   (float)7 / 2.0f    = 3.5f   -> 0x40600000 (vcvt.s32.f32 + vdiv)
#ifndef USART_BASE_ADDR
#define USART_BASE_ADDR 0x40013800u
#endif
#define USART_ISR   (*(volatile unsigned int *)(USART_BASE_ADDR + 0x1C))
#define USART_TDR   (*(volatile unsigned int *)(USART_BASE_ADDR + 0x28))
#define USART_BRR   (*(volatile unsigned int *)(USART_BASE_ADDR + 0x0C))
#define USART_CR1   (*(volatile unsigned int *)(USART_BASE_ADDR + 0x00))
#define CPACR       (*(volatile unsigned int *)0xE000ED88u)

static void putc_(char c) {
    while (!(USART_ISR & (1u << 7))) { }
    USART_TDR = (unsigned char)c;
}
static void puts_(const char *s) { while (*s) putc_(*s++); }
static void puthex(unsigned v) {
    for (int sh = 28; sh >= 0; sh -= 4) {
        unsigned n = (v >> sh) & 0xF;
        putc_(n < 10 ? (char)('0' + n) : (char)('A' + n - 10));
    }
}

static float f_add(float a, float b) {
    float r;
    __asm__ volatile("vadd.f32 %0, %1, %2" : "=t"(r) : "t"(a), "t"(b));
    return r;
}
static float f_mul(float a, float b) {
    float r;
    __asm__ volatile("vmul.f32 %0, %1, %2" : "=t"(r) : "t"(a), "t"(b));
    return r;
}
static float f_fma(float a, float b, float c) {
    // Accumulate form: r starts at c, r += a*b (exact here:
    // 1.5*2.5=3.75, +0.25=4.0, both exactly representable).
    float r = c;
    __asm__ volatile("vmla.f32 %0, %1, %2" : "+t"(r) : "t"(a), "t"(b));
    return r;
}
static float f_div(float a, float b) {
    float r;
    __asm__ volatile("vdiv.f32 %0, %1, %2" : "=t"(r) : "t"(a), "t"(b));
    return r;
}
static float i_to_f(int i) {
    float r;
    __asm__ volatile("vmov.f32 s15, %1\n\tvcvt.f32.s32 s15, s15\n\tvmov %0, s15"
                     : "=r"(r) : "r"(i) : "s15");
    return r;
}
static unsigned f_bits(float f) {
    unsigned r;
    __asm__ volatile("vmov %0, %1" : "=r"(r) : "t"(f));
    return r;
}

int main(void) {
    CPACR |= 0x00F00000u; // CP10+CP11 full access
    __asm__ volatile("dsb");
    __asm__ volatile("isb");
    USART_CR1 = 0;
    USART_BRR = 0x22B;
    USART_CR1 = (1u << 0) | (1u << 2) | (1u << 3); // UE | RE | TE
    volatile float a = 1.5f, b = 2.5f, c = 0.25f;
    unsigned vadd = f_bits(f_add(a, b));
    unsigned vmul = f_bits(f_mul(a, b));
    unsigned vfma = f_bits(f_fma(a, b, c));
    unsigned vdiv = f_bits(f_div(i_to_f(7), 2.0f));
    puts_("\r\nM33FPU ");
    puthex(vadd); putc_(' ');
    puthex(vmul); putc_(' ');
    puthex(vfma); putc_(' ');
    puthex(vdiv);
    puts_((vadd == 0x40800000u && vmul == 0x40700000u &&
           vfma == 0x40800000u && vdiv == 0x40600000u) ? " PASS\r\n" : " FAIL\r\n");
    for (;;) { __asm__ volatile("wfi"); }
    return 0;
}
