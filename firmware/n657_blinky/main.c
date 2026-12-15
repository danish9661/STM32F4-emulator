// STM32N657X0 synthetic blinky (own code, census-proof firmware):
// USART1 @0x42001000 new layout (wb flip by SVD content — ISR@0x1C,
// TDR@0x28), GPIOA @0x46020000 (MODER@0x00, ODR@0x14), PA5 toggle
// with tick prints. App flash is XSPI-mapped @0x70000000 in the
// board record; AXISRAM @0x34000000 carries the stack.
#define USART1_BASE 0x42001000u
#define USART_ISR   (*(volatile unsigned int *)(USART1_BASE + 0x1C))
#define USART_TDR   (*(volatile unsigned int *)(USART1_BASE + 0x28))
#define USART_BRR   (*(volatile unsigned int *)(USART1_BASE + 0x0C))
#define USART_CR1   (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define GPIOA_BASE  0x46020000u
#define GPIO_MODER  (*(volatile unsigned int *)(GPIOA_BASE + 0x00))
#define GPIO_ODR    (*(volatile unsigned int *)(GPIOA_BASE + 0x14))

static void putc_(char c) {
    while (!(USART_ISR & (1u << 7))) { }
    USART_TDR = (unsigned char)c;
}
static void puts_(const char *s) { while (*s) putc_(*s++); }
static void putn(unsigned n) {
    char buf[12]; int i = 0;
    if (!n) { putc_('0'); return; }
    while (n) { buf[i++] = (char)('0' + n % 10); n /= 10; }
    while (i) putc_(buf[--i]);
}
static void delay(void) {
    for (volatile unsigned n = 0; n < 4000; n++) { __asm__ volatile("nop"); }
}

int main(void) {
    USART_CR1 = 0;
    USART_BRR = 0x22B;
    USART_CR1 = (1u << 0) | (1u << 2) | (1u << 3); // UE | RE | TE
    GPIO_MODER = (GPIO_MODER & ~(3u << 10)) | (1u << 10); // PA5 output
    puts_("\r\nN657 blinky boot\r\n");
    for (unsigned tick = 0; ; tick++) {
        GPIO_ODR ^= (1u << 5);
        puts_("tick ");
        putn(tick);
        puts_((GPIO_ODR & (1u << 5)) ? " LED=ON\r\n" : " LED=OFF\r\n");
        for (int k = 0; k < 200; k++) delay();
    }
    return 0;
}
