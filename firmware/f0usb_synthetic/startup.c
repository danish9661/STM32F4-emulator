/* Minimal M0 startup: vector table (vectors.s) + Reset .data/.bss init. */
#include <stdint.h>
extern uint32_t _sidata, _sdata, _edata, _sbss, _ebss;
extern int main(void);

void c_init(void)
{
    volatile uint32_t *src = &_sidata;
    volatile uint32_t *dst = &_sdata;
    while (dst < &_edata) *dst++ = *src++;
    dst = &_sbss;
    while (dst < &_ebss) *dst++ = 0;
    main();
    for (;;) { }
}

__attribute__((naked, used)) void reset_handler(void)
{
    __asm volatile("bl c_init\nb .\n");
}
__attribute__((naked, used)) void default_handler(void)
{
    __asm volatile("b .\n");
}
