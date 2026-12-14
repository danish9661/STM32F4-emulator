// HRTIM capture datapath pin (G474 map): SWCPT, EXEV via the
// hrtim_inject_event harness export, UDPCPT at the update event,
// CPTxR read-only. Native pins live in hrtim.rs (capture_*); this
// pins the wasm free-fn seam the native dummy map cannot reach.
// Usage: node site/test_hrtim_capture.mjs   (exit 0 = PASS)
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const svdXml = readFileSync(new URL('./vendor/stm32g474.svd', import.meta.url), 'utf8');

// Stub firmware: SP + reset handler = `b .` spin.
const fw = new Uint8Array(0x100);
const dv = new DataView(fw.buffer);
dv.setUint32(0, 0x20020000, true);
dv.setUint32(4, 0x08000009, true);
fw[8] = 0xFE; fw[9] = 0xE7;

const emu = await createEmulator({
    firmware: fw, bindings, svdXml, svdFile: 'stm32g474.svd', wasmInit: wasmBytes,
    flash_size: 0x80000, ram_size: 0x20000,
});

let pass = 0, fail = 0;
const check = (name, cond, extra = '') => {
    if (cond) pass++;
    else { fail++; console.log(`FAIL: ${name} ${extra}`); }
};
const MST = 0x40016800, TA = MST + 0x80;
const R = (a) => emu.read32(a) >>> 0;
const W = (a, v) => emu.write32(a, v >>> 0);

check('export exists', typeof emu.hrtimInjectEvent === 'function');

W(TA + 0x00, 1 << 3);          // TIMACR CONT
W(TA + 0x14, 999);             // PERA
W(TA + 0x10, 0x120);           // CNTA preset
W(TA + 0x5C, 1 << 4);          // CPT1ACR EXEV3CPT
W(TA + 0x0C, 1 << 7);          // DIER CPT1IE
W(MST + 0x00, 1 << 17);        // TACEN
emu.step(5);
const cntNow = R(TA + 0x10) & 0xFFFF;
check('EXEV3 inject fires', emu.hrtimInjectEvent(0, 3) === true);
check('CPT1A latched live CNT', (R(TA + 0x30) & 0xFFFF) === cntNow,
    `cpt=${(R(TA + 0x30) & 0xFFFF).toString(16)} cnt=${cntNow.toString(16)}`);
check('CPT1 flag set', (R(TA + 0x04) & (1 << 7)) !== 0);
check('EXEV2 (disabled) declines', emu.hrtimInjectEvent(0, 2) === false);
check('bad timer declines', emu.hrtimInjectEvent(9, 3) === false);

// SWCPT on unit 2.
W(TA + 0x60, 1);
check('SWCPT self-clears', (R(TA + 0x60) & 1) === 0);
check('CPT2A latched CNT', (R(TA + 0x34) & 0xFFFF) === cntNow,
    `cpt2=${(R(TA + 0x34) & 0xFFFF).toString(16)}`);
check('CPT2 flag set', (R(TA + 0x04) & (1 << 8)) !== 0);

// CPTxR read-only.
W(TA + 0x34, 0xBEEF);
check('CPT2R write ignored', (R(TA + 0x34) & 0xFFFF) === cntNow);
check('DIR bit clear', (R(TA + 0x34) & (1 << 16)) === 0);

// UDPCPT: shrink PER to just above CNT and let it wrap (REP=0 -> UPD).
W(TA + 0x60, 1 << 1);          // CPT2ACR UDPCPT
W(TA + 0x08, (1 << 7) | (1 << 8)); // ICR clear CPT flags
W(TA + 0x14, cntNow + 2);      // PERA = CNT+2 (wrap within a few ticks)
emu.step(50);
check('CPT2 flag from UPD', (R(TA + 0x04) & (1 << 8)) !== 0);
check('CPT2A = PER at update', (R(TA + 0x34) & 0xFFFF) === (cntNow + 2),
    `cpt2=${(R(TA + 0x34) & 0xFFFF).toString(16)} per=${(cntNow + 2).toString(16)}`);

emu.close();
console.log(`HRTIM-CAPTURE ${fail === 0 ? 'PASS' : 'FAIL'} (${pass} checks)`);
process.exit(fail === 0 ? 0 : 1);
