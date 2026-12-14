// TB ART fetch-stall pin: translated runs must charge the same
// 128-bit flash-line misses as interpreted execution when FLASH_ACR
// LATENCY > 0 (the cycle clock is INSTRUCTION_COUNT; TB ticks
// insts+stalls, the interpreter publishes insts+stalls from its
// fetch hook). Synthetic firmware: reset handler IS a stack-counter
// loop straddling a flash line boundary (LDR/ADDS/STR/LDR in line L0,
// CMP.W/BLT in L1), counter slot zero-initialised SRAM -> 4000
// iterations, then NOP + spin. With LATENCY=5 + PRFTEN each iteration
// re-enters L0 with a miss (L1 arrives prefetched): 4000 misses.
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const svdXml = readFileSync(new URL('./vendor/stm32f407.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));

const img = new Uint8Array(0x1100);
const dv = new DataView(img.buffer);
dv.setUint32(0, 0x20010000, true); // SP (slot at SP+4 must be inside mapped RAM)
dv.setUint32(4, 0x08001009, true); // reset = loop top (Thumb)
const ops = [0x9B01, 0x3301, 0x9301, 0x9B01, 0xF5B3, 0x6F7A, 0xDBF8, 0xBF00, 0xE7FE];
ops.forEach((w, i) => dv.setUint16(0x1008 + i * 2, w, true));

let pass = 0, fail = 0;
const check = (name, cond, extra = '') => {
    if (cond) pass++;
    else { fail++; console.log(`FAIL: ${name} ${extra}`); }
};

const cycles = () => {
    const v = bindings.instruction_count();
    return typeof v === 'bigint' ? Number(v) : v;
};

async function runOnce(tb) {
    const emu = await createEmulator({ firmware: img, bindings, svdXml, wasmInit: wasmBytes, tb });
    try {
        // LATENCY=5 | PRFTEN | ICEN (guest would store this at boot;
        // the harness writes the model register directly).
        bindings.periph_write(0x40023C00, 4, 0x305);
        const before = cycles();
        const r = emu.step(30000);
        const delta = cycles() - before;
        const stats = emu.tbStats ? emu.tbStats() : {};
        return { delta, insts: r.instCount, stats, ctr: emu.read32(0x20010004) };
    } finally {
        try { emu.close(); } catch {}
    }
}

const off = await runOnce(false);
console.log(`tb-off: insts=${off.insts} cycles=${off.delta} ctr=${off.ctr}`);
check('insts executed (tb-off)', off.insts >= 30000, `instCount=${off.insts}`);
check('counter saturated (tb-off)', off.ctr === 4000, `ctr=${off.ctr}`);
check('stalls charged (tb-off)', off.delta === off.insts + 20000, `delta=${off.delta} insts=${off.insts}`);

const on = await runOnce(true);
console.log(`tb-on:  insts=${on.insts} cycles=${on.delta} ctr=${on.ctr} hits=${on.stats.hits} artStalls=${on.stats.artStalls}`);
check('counter saturated (tb-on)', on.ctr === 4000, `ctr=${on.ctr}`);
check('tb actually translated', (on.stats.hits || 0) > 0, JSON.stringify(on.stats));
check('tb stalls reported', (on.stats.artStalls || 0) > 0, `artStalls=${on.stats.artStalls}`);
check('tb cycle delta == tb-off cycle delta', on.delta === off.delta, `${on.delta} vs ${off.delta}`);

// Flat (whole-program) arm: same image + harness ACR. Flat modules MUST
// charge the same fetch stalls (they previously carried no ART globals
// and silently undercounted cycles at LATENCY>0).
async function runFlat() {
    const emu = await createEmulator({ firmware: img, bindings, svdXml, wasmInit: wasmBytes, tb: true, flat: true });
    try {
        bindings.periph_write(0x40023C00, 4, 0x305);
        const before = cycles();
        const r = emu.step(30000);
        const delta = cycles() - before;
        const stats = emu.tbStats ? emu.tbStats() : {};
        return { delta, insts: r.instCount, stats, ctr: emu.read32(0x20010004) };
    } finally {
        try { emu.close(); } catch {}
    }
}
const fl = await runFlat();
console.log(`flat:   insts=${fl.insts} cycles=${fl.delta} ctr=${fl.ctr} hits=${fl.stats.hits} artStalls=${fl.stats.artStalls}`);
check('counter saturated (flat)', fl.ctr === 4000, `ctr=${fl.ctr}`);
check('flat actually translated', (fl.stats.hits || 0) > 0, JSON.stringify(fl.stats));
check('flat stalls reported', (fl.stats.artStalls || 0) > 0, `artStalls=${fl.stats.artStalls}`);
check('flat cycle delta == tb-off cycle delta', fl.delta === off.delta, `${fl.delta} vs ${off.delta}`);

// ACR-in-run arm: the GUEST writes FLASH_ACR from inside the translated
// loop (STR r2,[r0] with r0=&FLASH_ACR, GAS-verified encodings in
// .pw-scratch/acrprobe.s). The interpreter charges LATENCY=5 from the
// first store onward; TB must refresh its sampled ACR mirror at the
// device-service boundary or it charges the reset LATENCY=0 all run.
const img2 = new Uint8Array(0x1100);
const dv2 = new DataView(img2.buffer);
dv2.setUint32(0, 0x20010000, true);
dv2.setUint32(4, 0x08001001, true); // reset = _start (Thumb)
// ldr r0,[pc,#24] ; movw r1,#0x305 ; loop: ldr r2,[sp,#4] ; adds r2,#1 ;
// str r2,[sp,#4] ; str r1,[r0,#0] ; cmp.w r2,#4000 ; blt loop ; nop ; b spin ; pool
// (storing the CONSTANT r1=0x305 to ACR every iteration — storing the
// counter would make LATENCY vary per iteration and muddy the pin)
const ops2 = [0x4806, 0xF240, 0x3105, 0x9A01, 0x3201, 0x9201, 0x6001, 0xF5B2, 0x6F7A, 0xDBF8, 0xBF00, 0xF7FF, 0xBFFE];
ops2.forEach((w, i) => dv2.setUint16(0x1000 + i * 2, w, true));
dv2.setUint32(0x101C, 0x40023C00, true);

async function runAcr(tb) {
    const emu = await createEmulator({ firmware: img2, bindings, svdXml, wasmInit: wasmBytes, tb });
    try {
        // Consume the 2-instruction prologue first so the next step
        // submits TB at the loop top BEFORE the guest's first ACR
        // store — the run then starts seeded with the reset ACR (0)
        // and only the in-run device-service refresh can teach it
        // LATENCY=5. (Without this, a 4096-inst interpreter chunk
        // executes ~682 iterations first and reseeds correctly.)
        emu.step(2);
        const before = cycles();
        const r = emu.step(30000);
        const delta = cycles() - before;
        const stats = emu.tbStats ? emu.tbStats() : {};
        return { delta, insts: r.instCount, stats, ctr: emu.read32(0x20010004) };
    } finally {
        try { emu.close(); } catch {}
    }
}
const acrOff = await runAcr(false);
console.log(`acr-off: insts=${acrOff.insts} cycles=${acrOff.delta} ctr=${acrOff.ctr}`);
check('acr image stalls charged (tb-off)', acrOff.delta > acrOff.insts, `delta=${acrOff.delta} insts=${acrOff.insts}`);
check('acr counter saturated (tb-off)', acrOff.ctr === 4000, `ctr=${acrOff.ctr}`);
const acrOn = await runAcr(true);
console.log(`acr-on:  insts=${acrOn.insts} cycles=${acrOn.delta} ctr=${acrOn.ctr} hits=${acrOn.stats.hits} dev=${acrOn.stats.deviceCalls} artStalls=${acrOn.stats.artStalls}`);
check('acr counter saturated (tb-on)', acrOn.ctr === 4000, `ctr=${acrOn.ctr}`);
check('acr loop actually translated', (acrOn.stats.hits || 0) > 0, JSON.stringify(acrOn.stats));
check('acr device service fired', (acrOn.stats.deviceCalls || 0) > 0, JSON.stringify(acrOn.stats));
check('acr-in-run cycle delta == tb-off', acrOn.delta === acrOff.delta, `${acrOn.delta} vs ${acrOff.delta}`);

console.log(fail === 0 ? `TB-FETCH PASS ${pass} checks` : `TB-FETCH FAIL ${fail}/${pass + fail}`);
process.exit(fail === 0 ? 0 : 1);
