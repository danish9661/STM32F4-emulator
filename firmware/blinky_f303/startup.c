extern int main(void);
extern void _start(void);

__attribute__((interrupt)) void Default_Handler(void) { while (1); }

// STM32F303RE: 512K flash, 64K main SRAM @0x20000000 (CCM RAM 16K lives
// at 0x10000000 and is not on the flat RAM window) -> SP 0x20010000.
__attribute__((used, section(".vectors")))
void (* const vector_table[16])(void) = {
    (void (*)(void))0x20010000,
    _start,
    [2 ... 15] = Default_Handler,
};

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "ldr sp, =0x20010000\n"
        "bl main\n"
        "1: b 1b\n"
    );
}
