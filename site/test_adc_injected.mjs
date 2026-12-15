// ADC injected-group + analog-watchdog guest cell: adc_injected_test
// firmware (bare-metal RM0090 register sequences on ADC1) through
// createEmulator on the F407VG and F429ZI maps. Channel values are
// harness-injected (setAdcChannel after create, before stepping:
// reset_globals clears overrides at init). Asserts every firmware
// sub-marker incl. JL field selection, JOFR subtract + SEXT, JEOC
// drain discipline, JAUTO, JEOC IRQ18, and AWDEN/JAWDEN group gating.
// Usage: node site/test_adc_injected.mjs  (exit 0 = PASS)
import { readFileSync } from 'fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const load = (p) => new Uint8Array(readFileSync(new URL(p, import.meta.url)));

const SUBMARKERS = [
    'REG500 OK', 'REG EOC CLR OK',
    'JL1 STARTFLAGS OK', 'JL1 JDR1 OK', 'JEOC DISC OK', 'JL1 JDR2 OK', 'JEOC CLR OK',
    'JL0 JSQ4 OK',
    'JL2 ORD1 OK', 'JL2 ORD2 OK', 'JL2 ORD3 OK',
    'JOFR NEG OK', 'ALIGN POS OK', 'ALIGN NEG OK',
    'AWD REG OK', 'AWD REG INWIN OK', 'AWD SGL SKIP OK', 'AWD SGL HIT OK',
    'AWD JAWDEN OK', 'AWDEN ONLY NOINJ OK', 'JAWDEN ONLY NOREG OK',
    'JAUTO SR OK', 'JAUTO OK',
    'JEOC IRQ OK',
    'ADC INJECTED ALL PASS',
];

const CASES = [
    { label: 'adc_injected/disco_f407vg', bin: '../firmware/adc_injected_test/adc_injected_test.bin',
      svd: 'stm32f407.svd', flash: 0x100000, ram: 0x30000 },
    { label: 'adc_injected/f429zi', bin: '../firmware/adc_injected_test/adc_injected_test_f429.bin',
      svd: 'stm32f429.svd', flash: 0x200000, ram: 0x40000 },
];

// CH0 regular-safety, CH5/CH8 JOFR/sequence values, CH6 AWDSGL-skip,
// CH7 watchdog out-of-window (3000 > HTR 2000).
const OVERRIDES = [[0, 500], [5, 1000], [6, 3500], [7, 3000], [8, 291]];

let fails = 0;
for (const c of CASES) {
    const svdXml = readFileSync(new URL(`./vendor/${c.svd}`, import.meta.url), 'utf8');
    const emu = await createEmulator({
        firmware: load(c.bin), bindings, svdXml, wasmInit: wasmBytes,
        flash_size: c.flash, ram_size: c.ram,
        chipHint: c.svd.replace(/\.svd$/, ''),
        enable_irqs: true, // inline NVIC delivery for the IRQ18 phase
    });
    for (const [ch, v] of OVERRIDES) emu.setAdcChannel('ADC1', ch, v);
    let uart = '';
    for (let i = 0; i < 400 && !uart.includes('ADC INJECTED'); i++) {
        emu.step(100000);
        uart += emu.drainUart();
    }
    emu.close();
    const missing = SUBMARKERS.filter((m) => !uart.includes(m));
    const bad = uart.includes(' BAD ') || uart.includes('FAILURES');
    const ok = missing.length === 0 && !bad;
    console.log(`${ok ? 'PASS' : 'FAIL'} ${c.label}${ok ? '' : ` missing=${JSON.stringify(missing)} bad=${bad}`}`);
    if (!ok) { fails++; console.log('  uart tail:', uart.replace(/\r/g, '').split('\n').filter(Boolean).slice(-12).join(' | ')); }
}
console.log(fails ? `ADC-INJECTED FAIL (${fails})` : 'ADC-INJECTED PASS');
process.exit(fails ? 1 : 0);
