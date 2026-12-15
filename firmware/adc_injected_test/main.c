// adc_injected_test: ADC1 injected-group + analog-watchdog cell
// (bare-metal RM0090 register law, USART1 markers).
// Harness-injected channel values (adc_set_channel_value):
//   CH0=500 CH5=1000 CH6=3500 CH7=3000 CH8=291
// Covers: JSQR JL field selection (JL=0 -> JSQ4 only, JL=1 -> JSQ3/4,
// JL=2 -> JSQ2/3/4), JOFR subtract + signed-12 sign extension (SEXT,
// both alignments), JSTRT/JEOC clear discipline on JDR drains, JAUTO,
// JEOC interrupt (IRQ18), and watchdog gating: regular needs AWDEN,
// injected needs JAWDEN (AWDEN-only ignores injected results and
// vice versa), AWDSGL single-channel select.
#include <stdint.h>

#define USART1_SR   (*(volatile uint32_t*)0x40011000)
#define USART1_DR   (*(volatile uint32_t*)0x40011004)
#define USART1_BRR  (*(volatile uint32_t*)0x40011008)
#define USART1_CR1  (*(volatile uint32_t*)0x4001100C)

#define RCC_AHB1ENR (*(volatile uint32_t*)0x40023830)
#define RCC_APB2ENR (*(volatile uint32_t*)0x40023844)
#define GPIOA_MODER (*(volatile uint32_t*)0x40020000)
#define GPIOA_AFRL  (*(volatile uint32_t*)0x40020020)

#define ADC_SR      (*(volatile uint32_t*)0x40012000)
#define ADC_CR1     (*(volatile uint32_t*)0x40012004)
#define ADC_CR2     (*(volatile uint32_t*)0x40012008)
#define ADC_SMPR2   (*(volatile uint32_t*)0x40012010)
#define ADC_JOFR1   (*(volatile uint32_t*)0x40012014)
#define ADC_JOFR2   (*(volatile uint32_t*)0x40012018)
#define ADC_JOFR3   (*(volatile uint32_t*)0x4001201C)
#define ADC_JOFR4   (*(volatile uint32_t*)0x40012020)
#define ADC_HTR     (*(volatile uint32_t*)0x40012024)
#define ADC_LTR     (*(volatile uint32_t*)0x40012028)
#define ADC_SQR3    (*(volatile uint32_t*)0x40012034)
#define ADC_JSQR    (*(volatile uint32_t*)0x40012038)
#define ADC_JDR1    (*(volatile uint32_t*)0x4001203C)
#define ADC_JDR2    (*(volatile uint32_t*)0x40012040)
#define ADC_JDR3    (*(volatile uint32_t*)0x40012044)
#define ADC_JDR4    (*(volatile uint32_t*)0x40012048)
#define ADC_DR      (*(volatile uint32_t*)0x4001204C)

#define NVIC_ISER0  (*(volatile uint32_t*)0xE000E100)
#define NVIC_ICER0  (*(volatile uint32_t*)0xE000E180)

#define SR_AWD  (1u << 0)
#define SR_EOC  (1u << 1)
#define SR_JEOC (1u << 2)
#define SR_JSTRT (1u << 3)

static unsigned failures;

volatile unsigned adc_irq_seen;
volatile unsigned adc_irq_sr;

__attribute__((interrupt)) void ADC_IRQHandler(void) {
    adc_irq_sr = ADC_SR;
    adc_irq_seen = 1;
}

static void uart_putc(char c) {
    while (!(USART1_SR & (1 << 7))) {}
    USART1_DR = (uint32_t)(unsigned char)c;
}
static void uart_puts(const char *s) { while (*s) uart_putc(*s++); }
static void uart_hex(uint32_t v) {
    const char *h = "0123456789ABCDEF";
    uart_puts("0x");
    for (int i = 28; i >= 0; i -= 4) uart_putc(h[(v >> i) & 0xF]);
}
static void uart_uint(uint32_t v) {
    char buf[12]; int i = 0;
    if (v == 0) { uart_putc('0'); return; }
    while (v) { buf[i++] = (char)('0' + (v % 10)); v /= 10; }
    while (i--) uart_putc(buf[i]);
}

static void expect(const char *name, uint32_t got, uint32_t want) {
    if (got == want) {
        uart_puts(name); uart_puts(" OK\r\n");
    } else {
        failures++;
        uart_puts(name); uart_puts(" BAD got="); uart_hex(got);
        uart_puts(" want="); uart_hex(want); uart_puts("\r\n");
    }
}

// Poll SR for a bit, driving conversion completion via CR2 reads
// (the model's CR2-read/tick completion path). Returns the SR
// snapshot of the successful read (pre-clear value), 0 on timeout.
static uint32_t poll_sr(uint32_t bit) {
    for (unsigned i = 0; i < 300000u; i++) {
        (void)ADC_CR2;
        uint32_t sr = ADC_SR;
        if (sr & bit) return sr;
    }
    return 0;
}

static void reg_trig(void) {
    ADC_CR2 = 1;                    // ADON, SWSTART dropped
    ADC_CR2 = (1u << 30) | 1;       // SWSTART edge
}
static void inj_trig(unsigned align) {
    ADC_CR2 = align ? ((1u << 11) | 1) : 1;                 // drop JSWSTART
    ADC_CR2 = (1u << 22) | (align ? (1u << 11) : 0) | 1;    // JSWSTART edge
}

static void regular_phase_drain(void) {
    // In-window CH0 conversion + DR drain: clears EOC+AWD latch so
    // watchdog phases start from a clean flag state.
    ADC_SQR3 = 0;
    reg_trig();
    (void)poll_sr(SR_EOC);
    (void)ADC_DR;
}

int main(void) {
    RCC_AHB1ENR |= (1u << 0);
    RCC_APB2ENR |= (1u << 4);       // USART1
    GPIOA_MODER = (GPIOA_MODER & ~(3u << 18)) | (2u << 18);
    GPIOA_AFRL  = (GPIOA_AFRL & ~(0xFu << 4)) | (7u << 4);
    USART1_BRR  = 0x683;
    USART1_CR1  = (1u << 13) | (1u << 3);

    uart_puts("=== ADC Injected+Watchdog Test ===\r\n");

    RCC_APB2ENR |= (1u << 8);       // ADC1 clock
    ADC_CR2 = 0;
    ADC_SMPR2 = 0;
    ADC_CR1 = 0;
    ADC_SQR3 = 0;                   // regular safety channel CH0=500
    ADC_HTR = 2000;
    ADC_LTR = 100;
    ADC_JOFR1 = ADC_JOFR2 = ADC_JOFR3 = ADC_JOFR4 = 0;
    ADC_JSQR = 0;
    ADC_CR2 = 1;                    // ADON

    // P0: regular conversion sanity (CH0 override 500), EOC discipline.
    reg_trig();
    {
        uint32_t sr = poll_sr(SR_EOC);
        expect("REG SR", (sr & SR_EOC) != 0, 1);
        expect("REG500", ADC_DR, 500);
        expect("REG EOC CLR", (ADC_SR & SR_EOC) != 0, 0);
    }

    // P1: JL=1 converts JSQ3 then JSQ4; JOFR1 subtracted from JDR1.
    ADC_CR1 = 0;
    ADC_JSQR = (1u << 20) | (8u << 15) | (5u << 10); // JL=1, JSQ3=5, JSQ4=8
    ADC_JOFR1 = 16; ADC_JOFR2 = 0;
    inj_trig(0);
    {
        uint32_t sr = poll_sr(SR_JEOC);
        expect("JL1 STARTFLAGS", (sr & (SR_JEOC | SR_JSTRT)) == (SR_JEOC | SR_JSTRT), 1);
        expect("JL1 JDR1", ADC_JDR1, 984);          // 1000 - 16
        uint32_t mid = ADC_SR;
        expect("JEOC DISC", ((mid & SR_JEOC) != 0) && ((mid & SR_JSTRT) == 0), 1);
        expect("JL1 JDR2", ADC_JDR2, 291);
        expect("JEOC CLR", (ADC_SR & SR_JEOC) != 0, 0);
    }

    // P2: JL=0 converts ONLY JSQ4 (JSQ1=8 poison must not run).
    ADC_JSQR = (8u) | (5u << 15);                    // JL=0, JSQ1=8, JSQ4=5
    ADC_JOFR1 = 0;
    inj_trig(0);
    (void)poll_sr(SR_JEOC);
    expect("JL0 JSQ4", ADC_JDR1, 1000);
    (void)ADC_DR;

    // P2b: JL=2 converts JSQ2,JSQ3,JSQ4 in order.
    ADC_JSQR = (2u << 20) | (5u << 15) | (7u << 10) | (8u << 5); // JSQ2=8,JSQ3=7,JSQ4=5
    inj_trig(0);
    (void)poll_sr(SR_JEOC);
    expect("JL2 ORD1", ADC_JDR1, 291);
    expect("JL2 ORD2", ADC_JDR2, 0xFBB8);            // CH7=3000 -> sext12(-1096)
    expect("JL2 ORD3", ADC_JDR3, 1000);
    (void)ADC_DR;

    // P3: negative result sign extension, right then left aligned.
    ADC_JSQR = 5u << 15;                             // JL=0 JSQ4=5
    ADC_JOFR1 = 1500;
    inj_trig(0);
    (void)poll_sr(SR_JEOC);
    expect("JOFR NEG", ADC_JDR1, 0xFE0C);            // 1000-1500 = -500
    ADC_JOFR1 = 0;
    inj_trig(1);
    (void)poll_sr(SR_JEOC);
    expect("ALIGN POS", ADC_JDR1, 1000u << 4);
    ADC_JOFR1 = 1500;
    inj_trig(1);
    (void)poll_sr(SR_JEOC);
    expect("ALIGN NEG", ADC_JDR1, 0xE0C0);
    ADC_CR2 = 1;                                     // ALIGN off
    (void)ADC_DR;

    // P4: regular watchdog (AWDEN), in-window, AWDSGL select.
    ADC_CR1 = (1u << 23);                            // AWDEN
    ADC_SQR3 = 7;                                    // 3000 > HTR
    reg_trig();
    { uint32_t sr = poll_sr(SR_AWD); expect("AWD REG", (sr & SR_AWD) != 0, 1); }
    (void)ADC_DR;                                    // clears AWD+EOC
    ADC_SQR3 = 5;                                    // 1000 in [100,2000]
    reg_trig();
    { uint32_t sr = poll_sr(SR_EOC);
      expect("AWD REG INWIN", ((sr & SR_EOC) != 0) && ((sr & SR_AWD) == 0), 1); }
    (void)ADC_DR;
    ADC_CR1 = (1u << 23) | (1u << 9) | 7;            // AWDEN|AWDSGL|watch CH7
    ADC_SQR3 = 6;                                    // 3500 OOR but unwatched
    reg_trig();
    { uint32_t sr = poll_sr(SR_EOC);
      expect("AWD SGL SKIP", ((sr & SR_EOC) != 0) && ((sr & SR_AWD) == 0), 1); }
    (void)ADC_DR;
    ADC_CR1 = (1u << 23) | (1u << 9) | 6;            // watch CH6
    reg_trig();
    { uint32_t sr = poll_sr(SR_AWD); expect("AWD SGL HIT", (sr & SR_AWD) != 0, 1); }
    (void)ADC_DR;
    ADC_CR1 = 0;

    // P5: injected watchdog gating — the group enables are independent.
    ADC_JSQR = 7u << 15;                             // JL=0 JSQ4=7 (3000 OOR)
    ADC_JOFR1 = 0;
    ADC_CR1 = (1u << 22);                            // JAWDEN only
    regular_phase_drain();
    inj_trig(0);
    { uint32_t sr = poll_sr(SR_JEOC);
      expect("AWD JAWDEN", ((sr & SR_JEOC) != 0) && ((sr & SR_AWD) != 0), 1); }
    (void)ADC_JDR1;
    (void)ADC_DR;                                    // clear AWD latch

    ADC_CR1 = (1u << 23);                            // AWDEN only
    regular_phase_drain();
    inj_trig(0);
    { uint32_t sr = poll_sr(SR_JEOC);
      expect("AWDEN ONLY NOINJ", ((sr & SR_JEOC) != 0) && ((sr & SR_AWD) == 0), 1); }
    (void)ADC_JDR1;
    (void)ADC_DR;

    ADC_CR1 = (1u << 22);                            // JAWDEN only
    ADC_SQR3 = 7;                                    // regular OOR must be ignored
    reg_trig();
    { uint32_t sr = poll_sr(SR_EOC);
      expect("JAWDEN ONLY NOREG", ((sr & SR_EOC) != 0) && ((sr & SR_AWD) == 0), 1); }
    (void)ADC_DR;
    ADC_CR1 = 0;
    ADC_SQR3 = 0;

    // P6: JAUTO — injected sequence follows a regular conversion.
    ADC_CR1 = (1u << 10);                            // JAUTO
    ADC_JSQR = 5u << 15;
    ADC_SQR3 = 5;
    reg_trig();
    { uint32_t sr = poll_sr(SR_JEOC);
      expect("JAUTO SR", (sr & SR_JEOC) != 0, 1); }
    expect("JAUTO", ADC_JDR1, 1000);
    ADC_CR1 = 0;
    (void)ADC_DR;

    // P7: JEOC interrupt on IRQ18.
    adc_irq_seen = 0; adc_irq_sr = 0;
    NVIC_ISER0 = (1u << 18);
    ADC_CR1 = (1u << 7);                             // JEOCIE
    ADC_JSQR = 5u << 15;
    ADC_JOFR1 = 0;
    inj_trig(0);
    for (unsigned i = 0; i < 300000u && !adc_irq_seen; i++) { (void)ADC_CR2; }
    expect("JEOC IRQ", adc_irq_seen && ((adc_irq_sr & SR_JEOC) != 0), 1);
    (void)ADC_JDR1;
    ADC_CR1 = 0;
    NVIC_ICER0 = (1u << 18);

    if (failures == 0) {
        uart_puts("ADC INJECTED ALL PASS\r\n");
    } else {
        uart_puts("ADC INJECTED FAILURES ");
        uart_uint(failures);
        uart_puts("\r\n");
    }
    while (1) {}
    return 0;
}
