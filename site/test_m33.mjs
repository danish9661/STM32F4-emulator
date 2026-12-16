// Node harness for the Cortex-M33 board records (S5a): boots the
// NS-only m33_blinky per chip on its own SVD map with v8m+tz on,
// asserting the boot banner, tick prints, and PA5 ODR toggles.
// Usage: node site/test_m33.mjs  (exit 0 = PASS)
import { readFileSync } from 'fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';
import { BOARDS } from './boards.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));

const CHIPS = [
    ['stm32u575zi', 'stm32u575.svd', 'm33_blinky_u575.bin'],
    ['stm32u585ai', 'stm32u585.svd', 'm33_blinky_u585.bin'],
    ['stm32h563zi', 'stm32h563.svd', 'm33_blinky_h563.bin'],
    ['stm32h573', 'stm32h573.svd', 'm33_blinky_h573.bin'],
    ['stm32l552ze', 'stm32l552.svd', 'm33_blinky_l552.bin'],
    ['stm32l562', 'stm32l562.svd', 'm33_blinky_l562.bin'],
];

let fails = 0;
for (const [key, svd, bin] of CHIPS) {
    const board = BOARDS[key];
    const svdXml = readFileSync(new URL(`./vendor/${svd}`, import.meta.url), 'utf8');
    const firmware = new Uint8Array(readFileSync(new URL(`../firmware/m33_blinky/${bin}`, import.meta.url)));
    const emu = await createEmulator({
        firmware, bindings, svdXml, wasmInit: wasmBytes, svdFile: svd,
        flash_size: board.flash_size, ram_size: board.ram_size,
        v8m: true, tz: true, tzen: false, // direct-NS demo (no secure boot): MPCBB reset clear (§5.4.6 TZEN=0 lane)
    });
    const uart = [];
    let prev = -1, toggles = 0;
    for (let i = 0; i < 400 && toggles < 4; i++) {
        emu.step(100000);
        uart.push(emu.drainUart());
        const odr = emu.read32(0x42020014) & 0x20;
        if (prev >= 0 && odr !== prev) toggles++;
        prev = odr;
    }
    const all = uart.join('');
    const ok = all.includes('M33 blinky boot') && all.includes('tick 0 LED=ON')
        && all.includes('tick 1 LED=OFF') && toggles >= 2 && !emu.faultInfo?.();
    console.log(`${key}: ${ok ? 'PASS' : 'FAIL'} toggles=${toggles} uart=${JSON.stringify(all.slice(0, 80))}`);
    if (!ok) fails++;
    emu.close();
}
// §306 TB arm: translated blocks on v8m (TZEN=0 direct-NS, no enforced
// memory layer — tb_mem_clean gate). Fail-pre: blanket v8m exclusion
// gave hits=0 (interp-only). Asserts hits>0 + identical banner/ticks.
for (const [key, svd, bin] of CHIPS) {
    const board = BOARDS[key];
    const svdXml = readFileSync(new URL(`./vendor/${svd}`, import.meta.url), 'utf8');
    const firmware = new Uint8Array(readFileSync(new URL(`../firmware/m33_blinky/${bin}`, import.meta.url)));
    const emu = await createEmulator({
        firmware, bindings, svdXml, wasmInit: wasmBytes, svdFile: svd,
        flash_size: board.flash_size, ram_size: board.ram_size,
        v8m: true, tz: true, tzen: false, tb: true,
    });
    let uart = '';
    for (let i = 0; i < 60; i++) {
        emu.step(100000);
        uart += emu.drainUart();
        if (uart.includes('tick 1 LED=OFF')) break;
    }
    const hits = emu.tbStats ? (emu.tbStats().hits || 0) : 0;
    const ok = uart.includes('M33 blinky boot') && uart.includes('tick 0 LED=ON')
        && uart.includes('tick 1 LED=OFF') && hits > 0 && !emu.faultInfo?.();
    console.log(`${key} TB: ${ok ? 'PASS' : 'FAIL'} hits=${hits} uart=${JSON.stringify(uart.slice(0, 60))}`);
    if (!ok) fails++;
    emu.close();
}
console.log(fails === 0 ? 'M33 PASS' : `M33 FAIL (${fails})`);
process.exit(fails === 0 ? 0 : 1);
