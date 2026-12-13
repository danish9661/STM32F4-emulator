/* Bare-metal startup, same pattern as firmware/blinky_wb55/startup.c
 * (no .data copy / .bss zeroing — main keeps state in locals).
 * Stack top = end of SRAM (0x20020000 for L476RG 128 KB). */
#ifndef STACK_TOP
#define STACK_TOP 0x20020000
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
        "ldr sp, =0x20020000\n"
        "bl main\n"
        "1: b 1b\n"
    );
}
