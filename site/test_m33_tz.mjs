// Node harness for the hand-built S+NS SG-veneer fixture (S5a):
// S boot configures the SAU, BXNS-enters NS, NS calls back through
// an SG veneer. Acceptance: all three UART markers in order.
// Usage: node site/test_m33_tz.mjs  (exit 0 = PASS)
import { readFileSync } from 'fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const svdXml = readFileSync(new URL('./vendor/stm32u575.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const firmware = new Uint8Array(readFileSync(new URL('../firmware/m33_tz_fixture/tz_fixture.bin', import.meta.url)));

const emu = await createEmulator({
    firmware, bindings, svdXml, wasmInit: wasmBytes, svdFile: 'stm32u575.svd',
    flash_size: 0x200000, ram_size: 0xC0000, v8m: true, tz: true, tzen: false, // fixture secure boot opens NS SRAM via SAU only; TZEN=0 MPCBB reset (§5.4.6)
});
let uart = '';
for (let i = 0; i < 200 && !uart.includes('NS resumed'); i++) {
    emu.step(20000);
    uart += emu.drainUart();
}
const order = ['NS boot', 'S-VENEER OK', 'NS resumed'];
const idx = order.map((s) => uart.indexOf(s));
const pass = idx.every((v) => v >= 0) && idx[0] < idx[1] && idx[1] < idx[2]
    && !emu.faultInfo?.();
console.log('uart=', JSON.stringify(uart));
console.log(pass ? 'TZ-VENEER PASS' : 'TZ-VENEER FAIL');
emu.close();
process.exit(pass ? 0 : 1);
