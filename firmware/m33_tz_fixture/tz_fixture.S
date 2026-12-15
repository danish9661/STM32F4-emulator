    .syntax unified
    .thumb
    .cpu cortex-m33
    // Hand fixture: S boot configures the SAU (NS flash window +
    // NS SRAM window), enters NS via BXNS; NS calls back through
    // an SG veneer (BLXNS -> SG -> S print -> BXNS return).
    // Acceptance markers: "NS boot", "S-VENEER OK", "NS resumed".

    .section .vectors, "a"
    .word 0x20080000
    .word _start + 1

    .section .s_text, "ax"
    .global _start
    .thumb_func
_start:
    ldr sp, =0x20080000
    // SAU_CTRL = ENABLE
    ldr r0, =0xE000ED10
    mov r1, #1
    str r1, [r0]
    // Region 0: NS flash [0x08010000, 0x080FFFFF]
    mov r1, #0
    str r1, [r0, #8]            // SAU_RNR = 0
    ldr r1, =0x08010000
    str r1, [r0, #12]           // SAU_RBAR
    ldr r1, =0x080FFFE3         // SAU_RLAR: limit|NS|VALID
    str r1, [r0, #16]
    // Region 1: NS SRAM [0x20000000, 0x2003FFFF]
    mov r1, #1
    str r1, [r0, #8]
    ldr r1, =0x20000000
    str r1, [r0, #12]
    ldr r1, =0x2003FFE3
    str r1, [r0, #16]
    dsb
    isb
    // MSP_NS = 0x2003F000
    ldr r0, =0x2003F000
    msr msp_ns, r0
    // BXNS to NS entry
    ldr r0, =ns_entry
    bxns r0
1:  b 1b

    // ---- shared UART1 print (WB-layout map @0x40013800: U5 USART1
    // is ISR@0x1C/TDR@0x28 per RM0456, flipped in the model §125) ----
    // r0 = NUL-terminated string ptr; clobbers r1,r2. Runs in
    // whichever state calls it (peripheral is NS-attributed in
    // the model's default map).
    .thumb_func
uart_puts:
    ldr r1, =0x40013800
2:  ldrb r2, [r0], #1
    cbz r2, 3f
4:  ldr r2, [r1, #28]           // ISR
    lsls r2, r2, #24            // TXE is bit 7 -> N
    bpl 4b
    ldrb r2, [r0, #-1]
    str r2, [r1, #40]           // TDR
    b 2b
3:  bx lr

    .section .veneer, "ax"
    .global veneer
    .thumb_func
veneer:
    sg
    b secure_print

    .thumb_func
secure_print:
    push {lr}
    ldr r0, =s_msg
    bl uart_puts
    pop {lr}
    bxns lr

    .section .ns_text, "ax"
    .global ns_entry
    .thumb_func
ns_entry:
    push {lr}
    ldr r0, =ns_msg
    bl uart_puts
    ldr r3, =veneer
    blxns r3
    ldr r0, =ns_msg2
    bl uart_puts
9:  b 9b

    .section .rodata, "a"
s_msg:    .asciz "S-VENEER OK\r\n"
ns_msg:   .asciz "NS boot\r\n"
ns_msg2:  .asciz "NS resumed\r\n"
