// Node harness for the wave-3 M33/N6 FPU guest probe
// (firmware/m33_fpu_probe): NS firmware enables CP10/CP11, runs
// vadd/vmul/vfma/vcvt/vdiv single-precision ops and prints the exact
// IEEE bit patterns; asserts all four patterns + PASS on each chip's
// own SVD map (U5/H5/L5 direct-NS like test_m33.mjs; N657 XSPI
// window like test_n657_blinky.mjs).
// Usage: node site/test_m33fpu.mjs  (exit 0 = PASS)
import { readFileSync } from 'fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';
import { BOARDS } from './boards.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));

const EXPECT = 'M33FPU 40800000 40700000 40800000 40600000 PASS';
let fails = 0;

const M33_CHIPS = [
    ['stm32u575zi', 'stm32u575.svd', 'm33_fpu_u575.bin'],
    ['stm32u585ai', 'stm32u585.svd', 'm33_fpu_u585.bin'],
    ['stm32h563zi', 'stm32h563.svd', 'm33_fpu_h563.bin'],
    ['stm32h573', 'stm32h573.svd', 'm33_fpu_h573.bin'],
    ['stm32l552ze', 'stm32l552.svd', 'm33_fpu_l552.bin'],
    ['stm32l562', 'stm32l562.svd', 'm33_fpu_l562.bin'],
];

for (const [key, svd, bin] of M33_CHIPS) {
    const board = BOARDS[key];
    const svdXml = readFileSync(new URL(`./vendor/${svd}`, import.meta.url), 'utf8');
    const firmware = new Uint8Array(readFileSync(new URL(`../firmware/m33_fpu_probe/${bin}`, import.meta.url)));
    const emu = await createEmulator({
        firmware, bindings, svdXml, wasmInit: wasmBytes, svdFile: svd,
        flash_size: board.flash_size, ram_size: board.ram_size,
        v8m: true, tz: true, tzen: false, // direct-NS demo (test_m33.mjs lane)
    });
    let uart = '';
    for (let i = 0; i < 200 && !uart.includes('M33FPU'); i++) {
        emu.step(100000);
        uart += emu.drainUart();
    }
    const fault = emu.faultInfo?.();
    const ok = uart.includes(EXPECT) && !fault;
    console.log(`${key}: ${ok ? 'PASS' : 'FAIL'} uart=${JSON.stringify(uart.slice(0, 90))} fault=${fault ? JSON.stringify(fault) : 'none'}`);
    if (!ok) fails++;
    emu.close();
}

// N657X0 (Cortex-M55): XSPI app window + AXISRAM, mirror of
// test_n657_blinky.mjs create params.
{
    const fw = new Uint8Array(readFileSync(new URL('../firmware/m33_fpu_probe/m33_fpu_n657.bin', import.meta.url)));
    const svdXml = readFileSync(new URL('./vendor/stm32n657.svd', import.meta.url), 'utf8');
    const emu = await createEmulator({
        firmware: fw, bindings, svdXml, svdFile: 'stm32n657.svd', chipHint: 'stm32n657x0',
        flash_size: 0x200000, ram_size: 0x20000,
        flash_base: 0x70000000, vector_table: 0x70000000,
        extra_ram: [{ addr: 0x34000000, size: 0x200000 }],
        v8m: true, tz: true, fpDp: true, tb: false,
    });
    let uart = '';
    const dec = new TextDecoder();
    for (let i = 0; i < 2000 && !uart.includes('M33FPU'); i++) {
        emu.step(100000);
        const u = emu.drainUart();
        if (u && u.length) uart += (typeof u === 'string') ? u : dec.decode(u instanceof Uint8Array ? u : Uint8Array.from(u));
    }
    const fault = emu.faultInfo ? emu.faultInfo() : null;
    const ok = uart.includes(EXPECT) && !fault;
    console.log(`stm32n657x0: ${ok ? 'PASS' : 'FAIL'} uart=${JSON.stringify(uart.slice(0, 90))} fault=${fault ? JSON.stringify(fault) : 'none'}`);
    if (!ok) fails++;
    emu.close();
}

console.log(fails === 0 ? 'M33FPU PASS' : `M33FPU FAIL (${fails})`);
process.exit(fails === 0 ? 0 : 1);
