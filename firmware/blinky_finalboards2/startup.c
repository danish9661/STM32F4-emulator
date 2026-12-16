extern int main(void);
extern void _start(void);

__attribute__((interrupt)) void Default_Handler(void) { while (1); }

#ifndef STACK_TOP
#define STACK_TOP 0x20002000
#endif

__attribute__((used, section(".vectors")))
void (* const vector_table[16])(void) = {
    (void (*)(void))STACK_TOP,
    _start,
    [2 ... 15] = Default_Handler,
};

#define STR2(x) #x
#define STR(x) STR2(x)
__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "ldr r0, =" STR(STACK_TOP) "\n"
        "mov sp, r0\n"
        "bl main\n"
        "1: b 1b\n"
    );
}
