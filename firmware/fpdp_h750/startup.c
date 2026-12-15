/* Bare-metal startup, same pattern as firmware/blinky_h743/startup.c
 * (stack top = end of AXI SRAM 0x24080000 per ST's H743 template). */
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
