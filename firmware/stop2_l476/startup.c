/* Bare-metal startup, blinky_l476 pattern + a returning SysTick
 * handler (vector 15) so the STOP2 wake tick can be taken and
 * returned from instead of spinning in Default_Handler. */
#ifndef STACK_TOP
#define STACK_TOP 0x20020000
#endif

extern int main(void);
extern void _start(void);

__attribute__((interrupt)) void Default_Handler(void) { while (1); }

__attribute__((interrupt, naked)) void SysTick_Handler(void) {
    __asm__ volatile ("bx lr\n");
}

__attribute__((used, section(".vectors")))
void (* const vector_table[16])(void) = {
    (void (*)(void))STACK_TOP,
    _start,
    [2 ... 14] = Default_Handler,
    SysTick_Handler,
};

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "ldr sp, =0x20020000\n"
        "bl main\n"
        "1: b 1b\n"
    );
}
