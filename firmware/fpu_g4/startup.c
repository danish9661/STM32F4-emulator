/* Bare-metal startup, same pattern as firmware/blinky_g474/startup.c
 * (no .data copy / .bss zeroing — main keeps state in locals).
 * Stack top 0x20008000 fits the smallest SRAM of the three target
 * chips (STM32G431KB 32K; G491RE 112K usable, L432KC 64K). */
extern int main(void);
extern void _start(void);

__attribute__((interrupt)) void Default_Handler(void) { while (1); }

__attribute__((used, section(".vectors")))
void (* const vector_table[16])(void) = {
    (void (*)(void))0x20008000,
    _start,
    [2 ... 15] = Default_Handler,
};

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "ldr sp, =0x20008000\n"
        "bl main\n"
        "1: b 1b\n"
    );
}
