extern int main(void);
extern void _start(void);

#ifndef STACK_TOP
#define STACK_TOP 0x20009000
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
        "ldr r0, =" STR(STACK_TOP) "\n"
        "mov sp, r0\n"
        "bl main\n"
        "1: b 1b\n"
    );
}
