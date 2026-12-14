/* Bare-metal startup, same pattern as firmware/blinky_wb55/startup.c
 * (no .data copy / .bss zeroing — main keeps state in locals).
 * Stack top = end of the contiguous SRAM1+SRAM2 span (80K @0x20000000
 * + 16K @0x20014000 = 0x2001c000; the remaining 32K of the 128K total
 * is CCMRAM @0x10000000, not contiguous — see link.ld). STACK_TOP is
 * overridable like build_family. */
#ifndef STACK_TOP
#define STACK_TOP 0x2001c000
#endif

extern int main(void);
extern void _start(void);

__attribute__((interrupt)) void Default_Handler(void) { while (1); }

__attribute__((used, section(".vectors")))
void (* const vector_table[16])(void) = {
    (void (*)(void))STACK_TOP,
    _start,
    [2 ... 15] = Default_Handler,
};

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "ldr sp, =0x2001c000\n"
        "bl main\n"
        "1: b 1b\n"
    );
}
