// Flat whole-program execution pins (§230 F1/S1 + forward-B.cond same root).
//
// Synthetic image shape per case:
//   1000 movs r0,#v        (sets flags: Z = (v==0))
//   1002 br r0 -> 1010      (CBZ/CBNZ, or BEQ/BNE for the B.cond arm)
//   1004 movs r0,#FALL ; 1006 b -> 1016
//   1010 movs r0,#TAKEN ; 1012 b -> 1016
//   1016 ldr r1,[pc,#4] ; 1018 str r0,[r1] ; 101A b .
//   101C pool = 0x20010004 (result slot)
//
// Pre-fix, the flat terminator emitter matched forward BrCond targets in
// its UNCONDITIONAL forward-edge arm, so every forward conditional branch
// (CBZ/CBNZ and B.cond alike) was always taken under flat. Also pins the
// S1 budget defect: run(pc,budget) stored pc (local 0) into tb_exit
// instead of budget (local 1), so the per-block budget check never fired
// and step(1) ran to the spin loop instead of resuming at the terminator.
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const svdXml = readFileSync(new URL('./vendor/stm32f407.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));

const movs = (imm) => 0x2000 | imm;
const bTo = (pc, target) => 0xE000 | (((target - (pc + 4)) >> 1) & 0x7FF);
const brRtest = (pc, target, nonzero) => {
    const off = target - (pc + 4);
    return (nonzero ? 0xB900 : 0xB100) | (((off >> 6) & 1) << 9) | (((off >> 1) & 0x1F) << 3);
};
const bCond = (pc, target, ne) => {
    const off = (target - (pc + 4)) >> 1;
    return (ne ? 0xD100 : 0xD000) | (off & 0xFF);
};

function imgWith(v, brHw, takenVal, fallVal) {
    const img = new Uint8Array(0x1100);
    const dv = new DataView(img.buffer);
    dv.setUint32(0, 0x20010000, true);
    dv.setUint32(4, 0x08001001, true);
    const put = (off, w) => dv.setUint16(off, w, true);
    put(0x1000, movs(v));
    put(0x1002, brHw);
    put(0x1004, movs(fallVal));
    put(0x1006, bTo(0x1006, 0x1016));
    put(0x1010, movs(takenVal));
    put(0x1012, bTo(0x1012, 0x1016));
    put(0x1014, 0xBF00);
    put(0x1016, 0x4901); // ldr r1,[pc,#4] -> 0x101C
    put(0x1018, 0x6008); // str r0,[r1]
    put(0x101A, 0xE7FE); // b .
    dv.setUint32(0x101C, 0x20010004, true);
    return img;
}

let pass = 0, fail = 0;
const check = (name, cond, extra = '') => {
    if (cond) pass++;
    else { fail++; console.log(`FAIL: ${name} ${extra}`); }
};

// [name, image, want slot]
const cases = [
    ['cbz  r0=1 -> FALL', imgWith(1, brRtest(0x1002, 0x1010, false), 0x0C, 0x0D), 0x0D],
    ['cbz  r0=0 -> TAKEN', imgWith(0, brRtest(0x1002, 0x1010, false), 0x0C, 0x0D), 0x0C],
    ['cbnz r0=1 -> TAKEN', imgWith(1, brRtest(0x1002, 0x1010, true), 0x0D, 0x0F), 0x0D],
    ['cbnz r0=0 -> FALL', imgWith(0, brRtest(0x1002, 0x1010, true), 0x0D, 0x0F), 0x0F],
    ['beq  Z=1(v=0) -> TAKEN', imgWith(0, bCond(0x1002, 0x1010, false), 0x0C, 0x0D), 0x0C],
    ['beq  Z=0(v=1) -> FALL', imgWith(1, bCond(0x1002, 0x1010, false), 0x0C, 0x0D), 0x0D],
    ['bne  Z=1(v=0) -> FALL', imgWith(0, bCond(0x1002, 0x1010, true), 0x0C, 0x0D), 0x0D],
    ['bne  Z=0(v=1) -> TAKEN', imgWith(1, bCond(0x1002, 0x1010, true), 0x0C, 0x0D), 0x0C],
];

for (const [name, img, want] of cases) {
    // Interpreter reference (same image, flat off, loop-TB on as in probe).
    const ref = await createEmulator({ firmware: img, bindings, svdXml, wasmInit: wasmBytes, tb: true, flat: false });
    ref.step(200);
    const refSlot = ref.read32(0x20010004) >>> 0;
    ref.close();
    check(`${name} (interp reference)`, refSlot === want, `slot=0x${refSlot.toString(16)} want=0x${want.toString(16)}`);

    const emu = await createEmulator({ firmware: img, bindings, svdXml, wasmInit: wasmBytes, tb: true, flat: true });
    emu.step(200);
    const slot = emu.read32(0x20010004) >>> 0;
    const blocks = (emu.flatBlocks || []).length;
    emu.close();
    check(`${name} (flat)`, slot === want, `slot=0x${slot.toString(16)} want=0x${want.toString(16)} blocks=${blocks}`);
    check(`${name} (flat engaged)`, blocks > 0, `blocks=${blocks}`);
}

// S1: step(1) under flat must respect the budget: after one step the
// guest has retired only the movs (pc at the CBZ terminator 0x08001002,
// r0=1, result slot untouched). Pre-fix (budget never fired) step(1)
// ran the whole image to the spin loop. Continuing execution then
// completes via the fall-through path (r0=1: cbz not taken -> FALL=0x0D).
{
    const img = imgWith(1, brRtest(0x1002, 0x1010, false), 0x0C, 0x0D);
    const emu = await createEmulator({ firmware: img, bindings, svdXml, wasmInit: wasmBytes, tb: true, flat: true });
    const r1 = emu.step(1);
    const regs = emu.getRegisters();
    const pc = (regs.PC & ~1) >>> 0;
    check('step(1) flat budget resume pc at terminator', pc === 0x08001002,
        `pc=0x${pc.toString(16)} insts=${r1 && r1.instCount}`);
    check('step(1) flat retired only movs (r0=1)', (regs.R0 >>> 0) === 1, `r0=${regs.R0}`);
    check('step(1) flat result slot untouched', (emu.read32(0x20010004) >>> 0) === 0,
        `slot=0x${(emu.read32(0x20010004) >>> 0).toString(16)}`);
    emu.step(200);
    const slot = emu.read32(0x20010004) >>> 0;
    emu.close();
    check('step(1) then run completes FALL path', slot === 0x0D, `slot=0x${slot.toString(16)}`);
}

console.log(fail === 0 ? `TB-FLAT PASS ${pass} checks` : `TB-FLAT FAIL ${fail}/${pass + fail}`);
process.exit(fail === 0 ? 0 : 1);
