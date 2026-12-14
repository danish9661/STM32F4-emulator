/* Bare-metal startup, same pattern as firmware/blinky_wb55/startup.c
 * (no .data copy / .bss zeroing — main keeps state in locals).
 * Stack top = end of AXI SRAM (0x24080000), per ST's STM32H743ZITx
 * linker template (_estack = ORIGIN(RAM_D1) + LENGTH(RAM_D1));
 * STACK_TOP is overridable like the WB55 blinky. */
#ifndef STACK_TOP
#define STACK_TOP 0x24080000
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
        "ldr sp, =0x24080000\n"
        "bl main\n"
        "1: b 1b\n"
    );
}
