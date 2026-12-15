extern int main(void);
extern void _start(void);

#ifndef STACK_TOP
#define STACK_TOP 0x20020000
#endif
#define STR_(x) #x
#define STR(x) STR_(x)

__attribute__((interrupt)) void Default_Handler(void) { while (1); }
__attribute__((interrupt)) void ADC_IRQHandler(void);

__attribute__((used, section(".vectors")))
void (* const vector_table[])(void) = {
    (void (*)(void))STACK_TOP,
    _start,
    [2 ... 33] = Default_Handler,
    [34] = ADC_IRQHandler, // IRQ18 (ADC1/2)
};

__attribute__((naked)) void _start(void) {
    __asm__ volatile (
        "ldr sp, =" STR(STACK_TOP) "\n"
        "bl main\n"
        "1: b 1b\n"
    );
}
