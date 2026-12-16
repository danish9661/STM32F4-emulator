// H745 dual-core durable proof (CM7 + CM4), node-side twin of the
// browser preset in test_browser.mjs (h745_dual): CM7 bank1 image
// (firmware/h745_cm7) as CPU1 releases CM4 (PWR CPUCR.HOLD2 clear),
// HSEM sem1 give/take ping-pong over a shared mailbox word; CM4
// (firmware/h745_cm4, bank2 @0x08100000) replies inverted. Marker
// "H745 HANDSHAKE OK" on USART1. Asserts dualCore effective, marker
// present, no TIMEOUT, fault-free, CPU2 executing in bank2.
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const svdXml = readFileSync(new URL('./vendor/stm32h745.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const fw = new Uint8Array(readFileSync(new URL('../firmware/h745_cm7/h745_cm7.bin', import.meta.url)));
const cm4 = new Uint8Array(readFileSync(new URL('../firmware/h745_cm4/h745_cm4.bin', import.meta.url)));

const emu = await createEmulator({
    firmware: fw, bindings, svdXml, wasmInit: wasmBytes,
    flash_size: 0x200000, ram_size: 0x20000, uart_addr: 0x40011000,
    extra_ram: [{ addr: 0x20020000, size: 0x40000 }, { addr: 0x24000000, size: 0x80000 }],
    dualCore: true, core2Firmware: { bytes: cm4, base: 0x08100000 }, core2Kind: 'm4f',
});

let uart = '', done = false, fault = null;
for (let i = 0; i < 3000 && !done; i++) {
    emu.step(100000);
    uart += emu.drainUart().toString();
    if (uart.includes('H745 HANDSHAKE OK') || uart.includes('TIMEOUT')) done = true;
    fault = emu.faultInfo();
    if (fault) break;
}
const pc2 = emu.cpu2Pc() >>> 0;
const checks = [
    ['dualCore effective', emu.dualCore === true],
    ['H745 HANDSHAKE OK marker', uart.includes('H745 HANDSHAKE OK')],
    ['no TIMEOUT', !uart.includes('TIMEOUT')],
    ['fault-free', !fault],
    ['cpu2 executing in bank2', pc2 >= 0x08100000 && pc2 < 0x08100000 + cm4.length],
];
let ok = true;
for (const [name, pass] of checks) {
    console.log(`${pass ? 'ok' : 'FAIL'} ${name}`);
    if (!pass) ok = false;
}
console.log(uart);
console.log(`cpu2Pc=0x${pc2.toString(16)} dualCore=${emu.dualCore}`);
if (fault) console.log('fault:', JSON.stringify(fault));
console.log(ok ? 'H745 DUAL TEST PASS' : 'H745 DUAL TEST FAIL');
emu.close();
process.exit(ok ? 0 : 1);
