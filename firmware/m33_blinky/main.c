// M33 blinky (U5/H5/L5 seats): USART1 @0x40013800, GPIOA @0x42020000.
// Prints a banner, then toggles PA5 with tick prints (F4 blinky shape).
#define USART1_BASE 0x40013800u
#ifdef USART_NEW
// New-style USART map (U5/H5/L5 all spell ISR+TDR in SVD; U5 USART1
// ISR_enabled@0x1C per RM0456 — TF-M HAL polls ISR TXE there):
// CR1@0x00, BRR@0x0C, ISR@0x1C (TXE bit 7), TDR@0x28.
#define USART_SR    (*(volatile unsigned int *)(USART1_BASE + 0x1C))
#define USART_DR    (*(volatile unsigned int *)(USART1_BASE + 0x28))
#define USART_BRR   (*(volatile unsigned int *)(USART1_BASE + 0x0C))
#define USART_CR1   (*(volatile unsigned int *)(USART1_BASE + 0x00))
#else
#define USART_SR    (*(volatile unsigned int *)(USART1_BASE + 0x00))
#define USART_DR    (*(volatile unsigned int *)(USART1_BASE + 0x04))
#define USART_BRR   (*(volatile unsigned int *)(USART1_BASE + 0x08))
#define USART_CR1   (*(volatile unsigned int *)(USART1_BASE + 0x0C))
#endif
#define GPIOA_BASE  0x42020000u
#define GPIO_MODER  (*(volatile unsigned int *)(GPIOA_BASE + 0x00))
#define GPIO_ODR    (*(volatile unsigned int *)(GPIOA_BASE + 0x14))

static void putc_(char c) {
    while (!(USART_SR & (1u << 7))) { }
    USART_DR = (unsigned char)c;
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
    USART_CR1 = 0;               // reset request shape (model stores)
    USART_BRR = 0x22B;           // ~115200 at model clocks (informational)
    USART_CR1 = (1u << 0) | (1u << 2) | (1u << 3); // UE | RE | TE
    GPIO_MODER = (GPIO_MODER & ~(3u << 10)) | (1u << 10); // PA5 output
    puts_("\r\nM33 blinky boot\r\n");
    for (unsigned tick = 0; ; tick++) {
        GPIO_ODR ^= (1u << 5);
        puts_("tick ");
        putn(tick);
        puts_((GPIO_ODR & (1u << 5)) ? " LED=ON\r\n" : " LED=OFF\r\n");
        for (int k = 0; k < 200; k++) delay();
    }
    return 0;
}
