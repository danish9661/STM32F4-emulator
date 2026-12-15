// Wave-3 FPU proof for the G4/L4 small columns: the portable
// hard-float guest firmware/fpu_g4 (vadd/vsub/vmul/vdiv/vsqrt/vfma/
// vcmp/vcvt bit-exact checks over new-layout USART1) boots on each
// chip's own SVD map at its board sizes and must print
// "FPU all PASS". Chips: STM32G491RE (512K/112K), STM32G431KB
// (128K/32K), STM32L432KC (256K/64K) — all Cortex-M4F.
// Usage: node site/test_fpu_g4l4.mjs  (exit 0 = PASS)
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const firmware = new Uint8Array(readFileSync(new URL('../firmware/fpu_g4/fpu_g4.bin', import.meta.url)));

function fail(msg) { console.error('FPUG4L4 FAIL: ' + msg); process.exit(1); }

const CHIPS = [
    { name: 'G491RE', svd: 'stm32g491', flash: 0x80000, ram: 0x1C000 },
    { name: 'G431KB', svd: 'stm32g431', flash: 0x20000, ram: 0x8000 },
    { name: 'L432KC', svd: 'stm32l432', flash: 0x40000, ram: 0x10000 },
];

for (const chip of CHIPS) {
    const svdXml = readFileSync(new URL(`./vendor/${chip.svd}.svd`, import.meta.url), 'utf8');
    const emu = await createEmulator({
        firmware, bindings, svdXml, wasmInit: wasmBytes,
        flash_size: chip.flash, ram_size: chip.ram,
    });
    let uart = '';
    for (let i = 0; i < 400 && !uart.includes('FPU all PASS') && !uart.includes('FPU FAIL'); i++) {
        emu.step(50000);
        uart += emu.drainUart().toString();
        if (emu.faultInfo()) fail(`${chip.name} guest faulted: ` + JSON.stringify(emu.faultInfo()) + '\n' + uart);
    }
    if (!uart.includes('=== FPU G4L4 ===')) fail(`${chip.name} no banner:\n` + uart);
    if (!uart.includes('FPU all PASS')) fail(`${chip.name} did not PASS:\n` + uart);
    console.log(`${chip.name} FPU PASS`);
}
console.log('FPUG4L4 PASS');
process.exit(0);
