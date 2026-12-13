extern int main(void);
extern void _start(void);

__attribute__((interrupt)) void Default_Handler(void) { while (1); }

// STM32F207VE: 512K flash @0x08000000, 128K SRAM @0x20000000
// (112K SRAM1 + 16K SRAM2, contiguous) -> SP top = 0x20020000.
__attribute__((used, section(".vectors")))
void (* const vector_table[16])(void) = {
    (void (*)(void))0x20020000,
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
