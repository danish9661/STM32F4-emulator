// Real-firmware board validation: the SAME Arduino sketch (Serial prints,
// LED blink, SysTick delay()) compiled by Arduino-Core for all 11 board
// targets, run against each board's SVD + memory sizes. This exercises the
// full Arduino stack — SystemInit PLL bring-up (RCC ready flags), .data/
// .bss init, GPIO, SysTick IRQs, USART TX — not just our hand blinkies.
// Per-board Serial port + LED pin come from the core variant files.
// Usage: node site/test_arduino_boards.mjs  (exit 0 = PASS)
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const BOARDS = [
    // [key, svd, flash, ram, uartAddr, odrAddr, odrMask, label]
    ['bp_f401cc', 'stm32f401', 0x40000, 0x10000, 0x40011000, 0x40020814, 0x2000, 'BlackPill F401CC'],
    ['bp_f411ce', 'stm32f411', 0x80000, 0x20000, 0x40011000, 0x40020814, 0x2000, 'BlackPill F411CE'],
    ['nucleo_f401re', 'stm32f401', 0x80000, 0x18000, 0x40004400, 0x40020014, 0x20, 'Nucleo-F401RE'],
    ['nucleo_f411re', 'stm32f411', 0x80000, 0x20000, 0x40004400, 0x40020014, 0x20, 'Nucleo-F411RE'],
    ['disco_f407vg', 'stm32f407', 0x100000, 0x30000, 0x40004400, 0x40020C14, 0x1000, 'Discovery F407VG'],
    ['disco_f429zi', 'stm32f429', 0x200000, 0x40000, 0x40011000, 0x40021814, 0x2000, 'Discovery F429ZI'],
    ['black_f407ve', 'stm32f407', 0x80000, 0x30000, 0x40011000, 0x40020014, 0x40, 'Black F407VE'],
    ['black_f407ze', 'stm32f407', 0x100000, 0x30000, 0x40011000, 0x40021414, 0x400, 'Black F407ZE'],
    ['nucleo_f446re', 'stm32f446', 0x80000, 0x20000, 0x40004400, 0x40020014, 0x20, 'Nucleo-F446RE'],
    // GENERIC_F412CEUX/GENERIC_F417IGTX have no LED_BUILTIN in the core
    // variant (mask 0 = toggle assert skipped; markers still prove boot).
    ['bp_f412ce', 'stm32f412', 0x80000, 0x40000, 0x40011000, 0x40020814, 0, 'BlackPill F412CE'],
    ['generic_f417ig', 'stm32f417', 0x100000, 0x20000, 0x40011000, 0x40020014, 0, 'Generic F417IG'],
    // Variants round-3 (2026-12-14): H742II generic (Serial = UART4 per
    // variant_generic.h SERIAL_UART_INSTANCE 4; LED_BUILTIN undefined
    // -> mask 0), WeAct H750VB (Serial = USART1 PA9/PA10 instance 101;
    // LED_BLUE = PE3, H7 GPIOE ODR 0x58021014 mask 0x8), G491RE generic
    // (Serial = USART1 @ G4 base 0x40013800 instance 101; LED undefined).
    // H7 rows carry AXI SRAM extra_ram (Arduino _estack 0x24080000).
    ['generic_h742ii', 'stm32h742', 0x200000, 0x20000, 0x40004C00, 0x40020014, 0, 'Generic H742II', [{ addr: 0x24000000, size: 0x80000 }]],
    ['weact_h750vb', 'stm32h750', 0x20000, 0x20000, 0x40011000, 0x58021014, 0x8, 'WeAct H750VB', [{ addr: 0x24000000, size: 0x80000 }]],
    ['generic_g491re', 'stm32g491', 0x80000, 0x1c000, 0x40013800, 0x48000014, 0, 'Generic G491RE'],
    // Variants round 2: Nucleo-144 F767ZI/F413ZH (USART3 VCP, PB0 LED),
    // Nucleo-32 L432KC (USART2, PB3) / G431KB (USART1, PB8), generic
    // F405RG (UART4 Serial, no LED_BUILTIN -> mask 0). Sizes from
    // boards.txt + _estack on the built ELFs (see boards.js).
    ['nucleo_f767zi', 'stm32f767', 0x200000, 0x80000, 0x40004800, 0x40020414, 0x1, 'Nucleo-F767ZI'],
    ['nucleo_f413zh', 'stm32f413', 0x180000, 0x50000, 0x40004800, 0x40020414, 0x1, 'Nucleo-F413ZH'],
    ['nucleo_l432kc', 'stm32l432', 0x40000, 0x10000, 0x40004400, 0x48000414, 0x8, 'Nucleo-L432KC'],
    ['nucleo_g431kb', 'stm32g431', 0x20000, 0x8000, 0x40013800, 0x48000414, 0x100, 'Nucleo-G431KB'],
    ['generic_f405rg', 'stm32f405', 0x100000, 0x20000, 0x40004C00, 0x40020014, 0, 'Generic F405RG'],
    // F765II generic (2026-12-14): GenF7 GENERIC_F765IITX exists in
    // core 2.12.0 boards.txt. Serial = UART4 (variant
    // SERIAL_UART_INSTANCE 4); no LED_BUILTIN (mask 0). Sizes are
    // the board record (2M/512K silicon); the Arduino _estack caps
    // at 0x20060000 (384K boards.txt data cap), inside the record.
    ['generic_f765ii', 'stm32f765', 0x200000, 0x80000, 0x40004C00, 0x40020014, 0, 'Generic F765II'],
    // Tier-3 M0/M0+ rows (9th elem `true` = strictCm0; the array
    // form above = extra_ram): GPIO bases move (F0 0x48000000,
    // G0 0x50000000); G071 Nucleo Serial = LPUART1 @0x40008000;
    // CANtact F042F6P variant has no LED_BUILTIN (mask 0). Sizes
    // are boards.txt + _estack-verified on the built ELFs.
    ['nucleo_f072rb', 'stm32f0x2', 0x20000, 0x4000, 0x40004400, 0x48000014, 0x20, 'Nucleo-F072RB', true],
    ['nucleo_g071rb', 'stm32g071', 0x20000, 0x8000, 0x40008000, 0x50000014, 0x20, 'Nucleo-G071RB', true],
    ['nucleo_f030r8', 'stm32f0x0', 0x10000, 0x2000, 0x40004400, 0x48000014, 0x20, 'Nucleo-F030R8', true],
    ['cantact_f042f6', 'stm32f0x2', 0x8000, 0x1800, 0x40004400, 0x48000014, 0, 'CANtact F042F6', true],
    // STM32WB0 rows (2026-12-14): app flash @0x10040000 (flashBase
    // tail object), Serial = plain USART @0x41004000, LED_BLUE=PB1
    // on the Nucleo (generic WB05KZ variant has no LED_BUILTIN ->
    // mask 0). Sizes boards.txt + _estack-verified.
    ['nucleo_wb09ke', 'stm32wb09', 0x80000, 0x10000, 0x41004000, 0x48100014, 0x2, 'Nucleo-WB09KE', { strictCm0: true, flashBase: 0x10040000 }],
    ['generic_wb05kz', 'stm32wb05', 0x30000, 0x6000, 0x41004000, 0x48100014, 0, 'Generic WB05KZ', { strictCm0: true, flashBase: 0x10040000 }],
    // Variants round-5 rows (2026-12-14): Nucleo-F756ZG (USART3 VCP,
    // PB0 LED; NUCLEO_F756ZG FQBN exists in core 2.12.0, _estack
    // 0x20050000), Generic F405VG + F415OG (UART4 Serial, no
    // LED_BUILTIN -> mask 0). The VGTX/OGYX FQBNs are ABSENT from
    // core 2.12.0 boards.txt (verified invalid-value), so those two
    // rows run the sibling-package RGTX builds (identical SVD +
    // sizes; package-only difference) on the VG/OG maps.
    ['nucleo_f756zg', 'stm32f756', 0x100000, 0x50000, 0x40004800, 0x40020414, 0x1, 'Nucleo-F756ZG'],
    ['generic_f405vg', 'stm32f405', 0x100000, 0x20000, 0x40004C00, 0x40020014, 0, 'Generic F405VG (sibling RGTX bin)'],
    ['generic_f415og', 'stm32f415', 0x100000, 0x20000, 0x40004C00, 0x40020014, 0, 'Generic F415OG (sibling RGTX bin)'],
];

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const svdCache = {};
const svdFor = (f) => svdCache[f] || (svdCache[f] = readFileSync(new URL('./vendor/' + f + '.svd', import.meta.url), 'utf8'));

let failures = 0;
for (const [key, svd, flashSize, ramSize, uartAddr, odrAddr, odrMask, label, tail] of BOARDS) {
    const extraRam = Array.isArray(tail) ? tail : null;
    const strictCm0 = tail === true || !!(tail && tail.strictCm0);
    const flashBase = (tail && typeof tail === 'object' && !Array.isArray(tail) && tail.flashBase) || null;
    const fwPath = new URL(`../firmware/arduino_board/build-${key}/arduino_board.ino.bin`, import.meta.url);
    let fwBytes;
    try {
        fwBytes = readFileSync(fwPath);
    } catch (e) {
        console.log(`[${key}] SKIP (no binary — run .pw-scratch/build_arduino.sh first)`);
        continue;
    }
    const emu = await createEmulator({
        firmware: new Uint8Array(fwBytes), bindings, svdXml: svdFor(svd), wasmInit: wasmBytes,
        flash_size: flashSize, ram_size: ramSize, uart_addr: uartAddr, enable_irqs: true,
        ...(extraRam ? { extra_ram: extraRam } : {}),
        ...(strictCm0 ? { strictCm0: true } : {}),
        ...(flashBase ? { flash_base: flashBase, vector_table: flashBase } : {}),
    });
    let uart = '', toggles = 0, prev = -1;
    // Arduino delay(100) needs ~100 SysTick IRQs each; walk generously.
    for (let i = 0; i < 2500 && !uart.includes('Arduino done'); i++) {
        emu.step(200000);
        uart += emu.drainUart().toString();
        const odr = emu.read32(odrAddr) & odrMask;
        if (prev >= 0 && odr !== prev) toggles++;
        prev = odr;
        if (emu.faultInfo()) break;
    }
    const fault = emu.faultInfo();
    emu.close();
    const ok = uart.includes('=== Arduino Board Test ===') &&
        uart.includes('tick 0 LED=ON') && uart.includes('tick 2 LED=OFF') &&
        uart.includes('Arduino done') && (odrMask === 0 || toggles >= 2) && !fault;
    console.log(`[${key}] ${label}: ${ok ? 'ok' : 'FAIL'} (toggles=${toggles} fault=${fault ? JSON.stringify(fault) : 'none'})`);
    if (!ok) {
        failures++;
        console.log('--- uart tail ---\n' + uart.replace(/\r/g, '').split('\n').filter(Boolean).slice(-8).join('\n'));
    }
}
console.log(failures ? 'FAIL' : 'ARDUINO-BOARDS PASS');
process.exit(failures ? 1 : 0);
