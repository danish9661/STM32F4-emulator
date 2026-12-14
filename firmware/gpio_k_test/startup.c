extern int main(void);
extern void _start(void);

// Stock build targets F429 (256K SRAM); family builds pass -DSTACK_TOP
// (tools/build_family.mjs), e.g. F417IG 0x20020000.
#ifndef STACK_TOP
#define STACK_TOP 0x20040000
#endif
#define STR_(x) #x
#define STR(x) STR_(x)

__attribute__((interrupt)) void Default_Handler(void) { while (1); }

__attribute__((used, section(".vectors")))
void (* const vector_table[16])(void) = {
    (void (*)(void))STACK_TOP,
    _start,
    [2 ... 15] = Default_Handler,
};

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "ldr sp, =" STR(STACK_TOP) "\n"
        "bl main\n"
        "1: b 1b\n"
    );
}
