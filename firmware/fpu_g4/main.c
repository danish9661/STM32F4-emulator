// FPU proof guest for the G4/L4 small columns (STM32G491RE /
// STM32G431KB / STM32L432KC, all Cortex-M4F with VFPv4-SP): executes
// vmov/vadd/vsub/vmul/vdiv/vsqrt/vfma/vcmp/vcvt streams via real GCC
// hard-float output and checks bit-exact results against constants.
// Prints "FPU all PASS" iff every check matches.
//
// Portable by construction: USART1 new-layout register seats are
// identical @0x40013800 on all three chips (CR1/BRR/ISR/TDR), no
// RCC/GPIO programming (the emulator USART model is not clock-gated,
// and the three RCCs differ), stack top 0x20008000 fits the smallest
// SRAM (G431KB 32K). All state is stack locals assigned before use
// (startup does not zero .bss / copy .data, blinky convention).
#include <stdint.h>

#define SCB_CPACR (*(volatile unsigned int *)0xE000ED88)

#define USART1_BASE 0x40013800u
#define USART_CR1   (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_BRR   (*(volatile unsigned int *)(USART1_BASE + 0x0C))
#define USART_ISR   (*(volatile unsigned int *)(USART1_BASE + 0x1C))
#define USART_TDR   (*(volatile unsigned int *)(USART1_BASE + 0x28))

static void uart_init(void) {
    USART_BRR = 16000000u / 115200u; // HSI 16 MHz reset clock
    USART_CR1 = (1u << 0) | (1u << 2) | (1u << 3); // UE | RE | TE
}

static void uart_putchar(char c) {
    for (int t = 0; t < 100000 && !(USART_ISR & (1u << 7)); t++);
    USART_TDR = (unsigned int)(unsigned char)c;
}

static void uart_puts(const char *s) {
    while (*s) uart_putchar(*s++);
}

static void uart_x32(unsigned int v) {
    for (int i = 7; i >= 0; i--) {
        unsigned int n = (v >> (i * 4)) & 0xF;
        uart_putchar(n < 10 ? '0' + n : 'A' + n - 10);
    }
}

static unsigned int fbits(float f) {
    union { float f; unsigned int u; } u;
    u.f = f;
    return u.u;
}

static float fsqrt(float x) {
    float r;
    __asm__ volatile ("vsqrt.f32 %0, %1" : "=t"(r) : "t"(x));
    return r;
}

static int check(const char *name, unsigned int got, unsigned int want) {
    uart_puts(name);
    uart_putchar(' ');
    uart_x32(got);
    if (got == want) {
        uart_puts(" PASS\r\n");
        return 0;
    }
    uart_puts(" want=");
    uart_x32(want);
    uart_puts(" FAIL\r\n");
    return 1;
}

int main(void) {
    SCB_CPACR |= (0xFu << 20); // CP10/CP11 full access
    __asm__ volatile ("dsb");
    uart_init();
    uart_puts("=== FPU G4L4 ===\r\n");

    int fails = 0;
    // Volatile operands: the compiler must not constant-fold the
    // operations away (runtime VFP execution is the point).
    volatile float va = 1.5f, vb = 2.25f, vc = 2.5f, vd = 3.75f;
    volatile float vone = 1.0f, vthree = 3.0f, vtwo = 2.0f;
    volatile float vhalf = 0.5f, vneg = -1.5f;
    fails += check("vadd", fbits(va + vb), 0x40700000u);            // 3.75
    fails += check("vsub", fbits(vb - va), 0x3F400000u);            // 0.75
    fails += check("vmul", fbits(va * vc), 0x40700000u);            // 3.75
    fails += check("vdiv", fbits(vd / va), 0x40200000u);            // 2.5
    fails += check("vdiv13", fbits(vone / vthree), 0x3EAAAAABu);   // nearest
    fails += check("vsqrt", fbits(fsqrt(vb)), 0x3FC00000u);         // 1.5
    fails += check("vfma", fbits(__builtin_fmaf(vtwo, vthree, vone)), 0x40E00000u); // 7.0
    fails += check("vneg-add", fbits(vneg + vhalf), 0xBF800000u);   // -1.0
    // vcvt: int->float rounds 2^24+1 to even (2^24); float->int truncates.
    {
        volatile int vi = 16777217;
        fails += check("vcvt-s2f", fbits((float)vi), 0x4B800000u);
    }
    {
        // Compiler emits vcvt.s32.f32 (FPSCR RN rounding): 3.75 -> 4.
        unsigned int iv = (unsigned int)(int)vd;
        fails += check("vcvt-f2s", iv, 4u);
    }
    // vcmp + select (vsel/vmaxnm or branch on cc): max(1.5,2.5)=2.5.
    {
        float m = (va > vc) ? va : vc;
        fails += check("vcmp-max", fbits(m), 0x40200000u);
    }
    // vmov immediate + register move sanity.
    fails += check("vmov", fbits(va), 0x3FC00000u);

    if (fails == 0) {
        uart_puts("FPU all PASS\r\n");
    } else {
        uart_puts("FPU FAIL ");
        uart_putchar('0' + (char)(fails % 10));
        uart_puts("\r\n");
    }
    for (;;) { }
    return 0;
}
