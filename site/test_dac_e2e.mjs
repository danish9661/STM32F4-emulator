// DAC end-to-end cell: dac_demo + gap10_dac firmware bins through
// createEmulator on their board maps (sizes/SVDs per test_board_matrix
// ABOARDS/BOARDS). Asserts each firmware's own markers, including the
// DOR1 readbacks dac_demo prints (TEN=0 immediate DHR→DOR path) and
// gap10's programmed CR/DHR contract.
// Usage: node site/test_dac_e2e.mjs  (exit 0 = PASS; uncommitted cell)
import { readFileSync } from 'fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const load = (p) => new Uint8Array(readFileSync(new URL(p, import.meta.url)));

const CASES = [
    { label: 'dac_demo/disco_f407vg', bin: '../firmware/dac_demo/dac_demo.bin',
      svd: 'stm32f407.svd', flash: 0x100000, ram: 0x30000,
      markers: ['=== DAC Demo: done ===', 'cycle 1 sample 0: wrote 2048 read=2048',
                'cycle 1 sample 32: wrote 2603 read=2603', 'final DOR1=3897'],
      anti: ['FAIL'] },
    { label: 'dac_demo/black_f407ve', bin: '../firmware/dac_demo/dac_demo.bin',
      svd: 'stm32f407.svd', flash: 0x80000, ram: 0x30000,
      markers: ['=== DAC Demo: done ===', 'final DOR1=3897'], anti: ['FAIL'] },
    { label: 'dac_demo_f429/f429', bin: '../firmware/dac_demo/dac_demo_f429.bin',
      svd: 'stm32f429.svd', flash: 0x200000, ram: 0x40000,
      markers: ['=== DAC Demo: done ===', 'final DOR1=3897'], anti: ['FAIL'] },
    { label: 'gap10_dac/disco_f407vg', bin: '../firmware/gap10_dac/gap10_dac.bin',
      svd: 'stm32f407.svd', flash: 0x100000, ram: 0x30000,
      markers: ['DAC GAP10 OK'], anti: ['DAC GAP10 FAIL'] },
];

let fails = 0;
for (const c of CASES) {
    const svdXml = readFileSync(new URL(`./vendor/${c.svd}`, import.meta.url), 'utf8');
    const emu = await createEmulator({
        firmware: load(c.bin), bindings, svdXml, wasmInit: wasmBytes,
        flash_size: c.flash, ram_size: c.ram,
        chipHint: c.svd.replace(/\.svd$/, ''),
    });
    let uart = '';
    const done = c.markers[c.markers.length - 1];
    for (let i = 0; i < 600 && !uart.includes(done); i++) {
        emu.step(100000);
        uart += emu.drainUart();
    }
    emu.close();
    const missing = c.markers.filter((m) => !uart.includes(m));
    const hit = c.anti.filter((m) => uart.includes(m));
    const ok = missing.length === 0 && hit.length === 0;
    console.log(`${ok ? 'PASS' : 'FAIL'} ${c.label}${ok ? '' : ` missing=${JSON.stringify(missing)} anti=${JSON.stringify(hit)}`}`);
    if (!ok) { fails++; console.log('  uart tail:', uart.replace(/\r/g, '').split('\n').filter(Boolean).slice(-6).join(' | ')); }
}
console.log(fails ? `DAC-E2E FAIL (${fails})` : 'DAC-E2E PASS');
process.exit(fails ? 1 : 0);
