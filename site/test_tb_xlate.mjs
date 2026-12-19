// TB (translated block) correctness pins — runs in `npm test`.
//
// Why this exists: the translator's condition-code emitter had LE backwards
// (`Z || N==V`, i.e. GE). Every existing test loop used BNE/BCS/BGE, so
// nothing noticed until eth_feat_test's volatile delay spins (`ble` loops)
// collapsed from 20000 iterations to one — which silently shortened a delay
// the harness hooks depend on, and surfaced as `LINK UP FAIL`. A silent-wrong
// branch is the worst class of bug this component can have, so the whole
// condition table is swept against an independent truth table, plus the exact
// firmware spin shape and its exact instruction accounting.
//
// Usage: node site/test_tb_xlate.mjs   (exit 0 = PASS)
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
await bindings.default({ module_or_path: wasmBytes });

const SEGS = new Uint32Array([0x20000000, 65536]);
const MIRR = bindings.tb_scratch_bytes();
const BITB = bindings.tb_valid_base();

let pass = 0, fail = 0;
const check = (name, cond, extra = '') => {
    if (cond) pass++;
    else { fail++; if (fail <= 12) console.log(`FAIL: ${name} ${extra}`); }
};

async function translate(ops, base = 0x1000) {
    const bytes = bindings.tb_translate(new Uint16Array(ops), SEGS, base);
    return WebAssembly.instantiate(await WebAssembly.compile(bytes), {});
}

// ── 1. Every condition code against every NZCV pattern ──────────────────
// Shape: [NOP, Bcc back-to-base] — a 2-instruction loop whose body does not
// touch flags, so seeding xpsr (N/Z/C/V in bits 31/30/29/28) drives the
// latch condition directly.
//   taken     -> the latch loops until fuel runs out (kind 2, insts == fuel)
//   not taken -> one iteration then completion (kind 0, insts == 2)
const condOk = (cc, nzcv) => {
    const N = (nzcv >>> 31) & 1, Z = (nzcv >>> 30) & 1;
    const C = (nzcv >>> 29) & 1, V = (nzcv >>> 28) & 1;
    switch (cc) {
        case 0: return Z === 1;              // EQ
        case 1: return Z === 0;              // NE
        case 2: return C === 1;              // CS/HS
        case 3: return C === 0;              // CC/LO
        case 4: return N === 1;              // MI
        case 5: return N === 0;              // PL
        case 6: return V === 1;              // VS
        case 7: return V === 0;              // VC
        case 8: return C === 1 && Z === 0;   // HI
        case 9: return C === 0 || Z === 1;   // LS
        case 10: return N === V;             // GE
        case 11: return N !== V;             // LT
        case 12: return Z === 0 && N === V;  // GT
        case 13: return Z === 1 || N !== V;  // LE
        default: throw new Error(`bad cc ${cc}`);
    }
};
const CC_NAMES = ['eq', 'ne', 'cs', 'cc', 'mi', 'pl', 'vs', 'vc',
                  'hi', 'ls', 'ge', 'lt', 'gt', 'le'];

for (let cc = 0; cc < 14; cc++) {
    for (let flags = 0; flags < 16; flags++) {
        // Bcc at base+2: pc = base+6, target base -> imm8 = -3 (0xFD).
        const inst = await translate([0xBF00, 0xD000 | (cc << 8) | 0xFD]);
        const nzcv = ((flags & 8) ? 0x80000000 : 0) | ((flags & 4) ? 0x40000000 : 0) |
                     ((flags & 2) ? 0x20000000 : 0) | ((flags & 1) ? 0x10000000 : 0);
        inst.exports.xpsr.value = nzcv | 0;
        const r = inst.exports.run(100);
        const o = { insts: Number(r & 0xFFFFFFFFn), kind: Number(r >> 32n) };
        const want = condOk(cc, nzcv);
        check(`cc-${CC_NAMES[cc]}-nzcv${flags}`,
            o.kind === (want ? 2 : 0) && o.insts === (want ? 100 : 2),
            `want=${want} ${JSON.stringify(o)}`);
    }
}
console.log(`cond table: 14 cc x 16 NZCV = ${14 * 16} cases`);

// ── 2. The eth_feat delay spin, exact firmware halfwords ────────────────
// 0x0801b4c in eth_feat_test.elf:
//   loop: ldr r3,[sp,#40] ; adds r3,#1 ; str r3,[sp,#40]
//         ldr r3,[sp,#40] ; cmp  r3,r2 ; ble loop
// Bound r2 = 19999 -> 20000 iterations x 6 instructions. This is the shape
// that exposed the LE bug (it collapsed to one iteration, so a 20000-count
// delay finished inside a single 20k-instruction step and the PHY read ran
// before the harness could raise link).
const SPIN = [0x9B0A, 0x3301, 0x930A, 0x9B0A, 0x4293, 0xDDF9];
const SPIN_BASE = 0x0801B4C;
const SP = 0x20001000, SLOT = 40;

async function runSpin(seedSlot, fuel) {
    const inst = await translate(SPIN, SPIN_BASE);
    const mem = new Uint8Array(inst.exports.mem.buffer);
    // Mark the segment's mirror pages valid (what the driver's sync does).
    for (let pg = MIRR >>> 12; pg < (MIRR + 65536) >>> 12; pg++)
        mem[BITB + (pg >>> 3)] |= 1 << (pg & 7);
    inst.exports.sp.value = SP | 0;
    inst.exports.r2.value = 19999;
    inst.exports.xpsr.value = 0x01000000;
    const slotIdx = (MIRR + SP + SLOT - 0x20000000) >>> 2;
    new Uint32Array(inst.exports.mem.buffer)[slotIdx] = seedSlot;
    const r = inst.exports.run(fuel);
    return { insts: Number(r & 0xFFFFFFFFn), kind: Number(r >> 32n),
             slot: new Uint32Array(inst.exports.mem.buffer)[slotIdx],
             r3: inst.exports.r3.value | 0 };
}

{
    // Fresh counter: full 20000 iterations, 120000 guest instructions.
    const o = await runSpin(0, 100000000);
    check('spin-full', o.kind === 0 && o.insts === 120000 && o.slot === 20000 && o.r3 === 20000,
        JSON.stringify(o));
}
{
    // Residual at the bound (a previous spin's value): exactly one
    // iteration, because 20000 <= 19999 is false.
    const o = await runSpin(19999, 100000000);
    check('spin-residue-at-bound', o.kind === 0 && o.insts === 6 && o.slot === 20000,
        JSON.stringify(o));
}
{
    // Fuel split must be exact: 20 instructions = 3 iterations + 2 left.
    const o = await runSpin(0, 20);
    check('spin-fuel-exact', o.kind === 2 && o.insts === 18 && o.slot === 3 && o.r3 === 3,
        JSON.stringify(o));
}

// ── 3. The eth_http RX-wait loop must translate to VALID wasm ───────────
// The hottest shape in the whole corpus (~42% of an eth_http run): its cold
// arm is a run of holes (unemittable items). The walk used to drain only
// ONE hole per item iteration, fell behind the latch, and left the skip
// blocks for targets 47/61 unterminated — so the module failed validation
// ("unterminated control structure @+430") and the loop never translated.
// Rust has no wasm validator, so check the emitted bytes with the real one.
// Base + entries from the shipped firmware (objdump): hw 0 = top,
// hw 5 = the lsls/bmi arm, hw 61 = the cbnz target (the taken hot path).
const RX_BASE = 0x080008f8;
const ethBin = new Uint8Array(readFileSync(new URL('../firmware/eth_http/eth_http.bin', import.meta.url)));
const RX_SEGS = new Uint32Array([0x20000000, 0x20000, 0, 0x08000000, 0x100000, 0]);
const rxOps = new Uint16Array(80);
for (let i = 0; i < 80; i++) rxOps[i] = ethBin[0x8f8 + i * 2] | (ethBin[0x8f9 + i * 2] << 8);

for (const [label, entryHw] of [['top', 0], ['mid5', 5], ['mid61', 61]]) {
    const bytes = bindings.tb_translate_at_direct(rxOps, RX_SEGS, RX_BASE, RX_BASE + entryHw * 2);
    let ok = false, err = '';
    try { new WebAssembly.Module(bytes); ok = true; } catch (e) { err = e.message; }
    check(`rx-loop-${label}-valid`, ok, `${bytes.length}B ${err}`);
}
{
    const meta = bindings.tb_translate_meta_at_direct(rxOps, RX_SEGS, RX_BASE, RX_BASE);
    check('rx-loop-top-is-loop', (meta & 1) === 1, `meta=0x${meta.toString(16)}`);
}

// ── 4. Prefix holes (doom.bin, the W_LumpNameHash seed) ────────────────
// The DOOM boot found this one: a HOLE (unsupported instruction) before the
// loop top used to be skipped by the prefix walk, so the loop-top seed never
// ran. In W_LumpNameHash the seed is `movw r0,#5381` at 0x08018a18:
//   08018a14  subs r1,r0,#1
//   08018a16  adds r2,r0,#7
//   08018a18  movw r0,#5381     <- hole (2 halfwords)
//   08018a1c  ldrb.w r3,[r1,#1]! <- loop top (the bne latch targets it)
// With the hole skipped, the hash restarted from the CALLER's r0, the WAD
// name hash table rejected hundreds of lumps and the boot died with
// `W_GetNumForName: STCFN038 not found!`. A hole before the top must
// DECLINE the loop shape; the driver then interprets up to the top and
// translates the clean region there.
//
// Both checks fail on the pre-fix build (0x08018a16 used to shape), and that
// shape was proven to corrupt the table (doom_tb_tableaudit: 1 misplaced
// entry), so this pair is anti-vacuous.
const doomBin = new Uint8Array(readFileSync(new URL('../firmware/doom/doom.bin', import.meta.url)));
const doomOpsAt = (pc, n) => {
    const off = (pc >>> 0) - 0x08000000;
    const o = new Uint16Array(n);
    for (let i = 0; i < n; i++) o[i] = doomBin[off + i * 2] | (doomBin[off + i * 2 + 1] << 8);
    return o;
};
const DOOM_SEGS = new Uint32Array([0x08000000, 0x100000, 0]);
{
    const badOps = doomOpsAt(0x08018a16, 48);
    const bad = bindings.tb_translate_meta_at_direct(badOps, DOOM_SEGS, 0x08018a16, 0x08018a16);
    check('hash-prefix-hole-declines', (bad & 1) === 0, `meta=0x${bad.toString(16)}`);
    const goodOps = doomOpsAt(0x08018a1c, 40);
    const good = bindings.tb_translate_meta_direct(goodOps, DOOM_SEGS, 0x08018a1c);
    check('hash-loop-forms-at-top', (good & 1) === 1, `meta=0x${good.toString(16)}`);
    // meta >> 1 is the loop's exit offset: through the bne latch at
    // 0x08018a38 = 15 halfwords from 0x08018a1c.
    check('hash-loop-exit-off', (good >> 1) === 15, `exit_off=${good >> 1}`);
    let ok = false, err = '';
    try {
        new WebAssembly.Module(bindings.tb_translate_direct(goodOps, DOOM_SEGS, 0x08018a1c));
        ok = true;
    } catch (e) { err = e.message; }
    check('hash-loop-valid-wasm', ok, err);
}
// Synthetic prefix-hole shape: movw HOLE / movs / subs / bne back to movs.
// t = 2 (the bne target), hole at hw 0 -> decline; the same region entered
// at the loop top must shape.
{
    const ops = new Uint16Array([0xF241, 0x5005, 0x2003, 0x3801, 0xD1FC]);
    const segs = new Uint32Array([0x20000000, 0, 0x1000]);
    const bad = bindings.tb_translate_meta_at_direct(ops, segs, 0x1000, 0x1000);
    check('synthetic-prefix-hole-declines', (bad & 1) === 0, `meta=0x${bad.toString(16)}`);
    const top = ops.slice(2);
    const good = bindings.tb_translate_meta_at_direct(top, segs, 0x1004, 0x1004);
    check('synthetic-loop-at-top', (good & 1) === 1, `meta=0x${good.toString(16)}`);
}

// ── 5. CYCCNT in-block delta reads (TB frozen clock) ────────────────────
// Direct loop: ldr r0,[r1,#0] ; cmp r0,#9 ; blo back to ldr. r1 points
// at CYCCNT (0xE0001004). The env.tbtime service publishes the clock
// and returns a monotonic fake CYCCNT (= executed-before count); only
// the FIRST read in the block crosses to the host — later reads are
// computed in-module as base + (execNow - execBase) + stall delta, so
// the loop still observes progressing time (0, 3, 6, 9) with exactly
// one crossing (pre-fix law: a device call per read with the exact
// executed-before count 0, 3, 6 — see emit_mmio_fallback history).
{
    const ops = new Uint16Array([0x6808, 0x2809, 0xD3FC]);
    const segs = new Uint32Array([0x20000000, 0x1000, 0]);
    const bytes = bindings.tb_translate_direct(ops, segs, 0x08001000);
    const seen = [];
    let deviceCalls = 0;
    const tbtime = (addr, executedBefore) => {
        seen.push(Number(executedBefore));
        return Number(executedBefore) | 0; // monotonic fake CYCCNT
    };
    const device = () => { deviceCalls++; return 0n; };
    const inst = await WebAssembly.instantiate(await WebAssembly.compile(bytes), {
        env: { memory: new WebAssembly.Memory({ initial: 1 }), device, tbtime },
    });
    inst.exports.r1.value = 0xE0001004;
    inst.exports.r0.value = 0;
    const r = inst.exports.run(1000);
    const insts = Number(r & 0xFFFFFFFFn), kind = Number(r >> 32n);
    check('clock-tbtime-first-read-only', JSON.stringify(seen) === '[0]' && deviceCalls === 0,
        `seen=${JSON.stringify(seen)} deviceCalls=${deviceCalls}`);
    check('clock-delta-count-exact', kind === 0 && insts === 12, `kind=${kind} insts=${insts}`);
    check('clock-delta-final-reg', (inst.exports.r0.value >>> 0) === 9,
        `r0=${inst.exports.r0.value}`);
}

// ── 6. Nested-loop shapes from blinky_h743 (§303 decline census) ────────
// (a) uart_puts-inlined mid-entry: outer body falls into an unconditional
// B targeting the inner loop BODY (hw4), skipping the inner subs/beq
// setup on first entry; the inner latch BPL re-enters at the inner top;
// BEQ exits forward to the outer continuation. Pre-fix this declined in
// plan_span (unconditional forward edge / skip-over-nest) and in the
// flat classify_body reachability: meta is_loop=0 exit_off=7 on the
// real guest bytes at 0x80001c4/0x8000232.
// (b) delay skip-over-whole-nest: conditional BGE jumps over the entire
// inner nest to the outer continuation. Pre-fix plan_span declined the
// span-over-nest skip; the flat loop exited kind-3 at the inner latch
// every iteration (short-gated outer submits).
// Exec equivalence is hand-traced native semantics (interpreter oracle):
// (a) seed r1=5,r2=2,r3=3,r4=10: subs r2, B, [adds,cmp,bpl] (subs skipped
//     first pass), [subs,beq,adds,cmp,bpl] x2, [subs,beq taken] -> kind3
//     at the BEQ target with 17 insts, r3=0, r4=13, r2=1, r1=5.
//     The countdown variant (b2) completes: seed r3=100,r4=2,r2=2,r1=5
//     -> 11 insts kind0, r3=99 (subs ran once, on re-entry), r4=0, r1=4.
// (b) seed r1=7,r3=10,r4=0: 3 outer iters skip the nest (7 insts ea),
//     4 run it (13 ea) -> 73 insts kind0, r1=0, r3=3, r4=0.
{
    const SEGS_N = new Uint32Array([0x20000000, 65536]);
    const UART_OPS = new Uint16Array(
        [0x3A01, 0xE001, 0x3B01, 0xD003, 0x3401, 0x2C00, 0xD5FA, 0xBF00, 0x3901, 0x3A01, 0xD1F4]);
    const UART_CD = new Uint16Array(
        [0x3A01, 0xE001, 0x3B01, 0xD001, 0x3C01, 0xD1FB, 0x3901, 0x3A01, 0xD1F6]);
    const DELAY_OPS = new Uint16Array(
        [0x2403, 0x3B01, 0x2905, 0xDA01, 0x3C01, 0xD1FD, 0xBF00, 0x3901, 0xD1F6]);
    const metaU = bindings.tb_translate_meta(UART_OPS, SEGS_N, 0x1000);
    check('nest-midentry-is-loop', (metaU & 1) === 1 && (metaU >> 1) === 11,
        `meta=0x${metaU.toString(16)}`);
    const metaD = bindings.tb_translate_meta(DELAY_OPS, SEGS_N, 0x1000);
    check('nest-skipover-is-loop', (metaD & 1) === 1 && (metaD >> 1) === 9,
        `meta=0x${metaD.toString(16)}`);
    async function runSynth(ops, seeds) {
        const bytes = bindings.tb_translate(ops, SEGS_N, 0x1000);
        const inst = await WebAssembly.instantiate(await WebAssembly.compile(bytes), {});
        for (const [r, v] of Object.entries(seeds)) inst.exports['r' + r].value = v | 0;
        const ret = inst.exports.run(1000000);
        return {
            insts: Number(ret & 0xFFFFFFFFn), kind: Number(ret >> 32n),
            tbAddr: inst.exports.tb_addr.value >>> 0,
            regs: Object.fromEntries([1, 2, 3, 4].map((r) => [r, inst.exports['r' + r].value >>> 0])),
        };
    }
    try {
        const u = await runSynth(UART_OPS, { 1: 5, 2: 2, 3: 3, 4: 10 });
        check('nest-midentry-exec-beq-exit',
            u.kind === 3 && u.insts === 17 && u.tbAddr === 0x1010
            && u.regs[1] === 5 && u.regs[2] === 1 && u.regs[3] === 0 && u.regs[4] === 13,
            JSON.stringify(u));
        const c = await runSynth(UART_CD, { 1: 5, 2: 2, 3: 100, 4: 2 });
        check('nest-midentry-exec-complete',
            c.kind === 0 && c.insts === 11
            && c.regs[1] === 4 && c.regs[2] === 0 && c.regs[3] === 99 && c.regs[4] === 0,
            JSON.stringify(c));
        const d = await runSynth(DELAY_OPS, { 1: 7, 3: 10, 4: 0 });
        check('nest-skipover-exec',
            d.kind === 0 && d.insts === 73
            && d.regs[1] === 0 && d.regs[3] === 3 && d.regs[4] === 0,
            JSON.stringify(d));
    } catch (e) {
        check('nest-exec-valid', false, String(e && e.message || e));
    }
}

// ── 7. Entry-top self-branch `b .` (fpu_test done-spin) ─────────────────
// fpu_test finishes its checks then spins forever on `b .` at
// 0x800055a; pre-fix the flat scan stopped at self-edges, so TB hits
// were 0 and the sustained window ran at interpreter branch rate
// (~30 MIPS node). Only the hw0 (entry-top, empty-body) form latches:
// a fuel-out resume at the top re-executes nothing. Oracle (native
// semantics): the branch touches no register/flag, so run(1000)
// retires exactly 1000 instructions kind-2 (fuel) with tb_addr at the
// top and all state unchanged. Deep/conditional self-branches decline.
{
    const SEGS_S = new Uint32Array([0x20000000, 65536]);
    const SELF = new Uint16Array([0xE7FE]);
    const metaS = bindings.tb_translate_meta(SELF, SEGS_S, 0x1000);
    check('selfbranch-is-loop', (metaS & 1) === 1 && (metaS >> 1) === 1,
        `meta=0x${metaS.toString(16)}`);
    try {
        const inst = await translate([0xE7FE], 0x1000);
        inst.exports.r3.value = 0x12345678 | 0;
        inst.exports.xpsr.value = 0x60000000 | 0; // N=0,Z=1,C=1,V=0 seed
        const ret = inst.exports.run(100000);
        check('selfbranch-exec-fuel',
            Number(ret & 0xFFFFFFFFn) === 100000 && Number(ret >> 32n) === 2
            && (inst.exports.tb_addr.value >>> 0) === 0x1000
            && (inst.exports.r3.value >>> 0) === 0x12345678
            && (inst.exports.xpsr.value >>> 0) === 0x60000000,
            `ret=0x${ret.toString(16)} addr=0x${(inst.exports.tb_addr.value >>> 0).toString(16)}`);
    } catch (e) {
        check('selfbranch-exec-valid', false, String(e && e.message || e));
    }
    const deepMeta = bindings.tb_translate_meta(new Uint16Array([0x2001, 0xE7FE]), SEGS_S, 0x1000);
    check('deep-selfbranch-declines', (deepMeta & 1) === 0, `meta=0x${deepMeta.toString(16)}`);
    const condMeta = bindings.tb_translate_meta(new Uint16Array([0xD1FE]), SEGS_S, 0x1000);
    check('cond-selfbranch-declines', (condMeta & 1) === 0, `meta=0x${condMeta.toString(16)}`);
}

// ── 8. strict_cm0 admission (G070-class, §310 binder) ───────────────────
// The M0+ five ran TB-off entirely (blanket !strictCm0 gate): pace1
// ~0.55-0.96x exec-bound at interp rates. Admission is now per-submit
// through the leaf methods (strict16 classify Stops every 32-bit/CBZ
// form; the core's own m0_strict travels with the call). Pins:
//  A: a 16-bit countdown loop TRANSLATES (tbStats hits > 0) and lands
//     the exact count in RAM under strict_cm0+TB;
//  B: a wide ADD.W inside a loop NEVER executes translated — the
//     strict interpreter faults it (step stopped, R1 untouched).
// Pre-fix both fail A (hits=0, blanket gate) — B also passes pre-fix
// (semantics guard: TB must not change the fault).
{
    const { createEmulator } = await import('./emulator.js');
    const g070Svd = readFileSync(new URL('./vendor/stm32g070.svd', import.meta.url), 'utf8');
    const mkFw = (words) => {
        const fw = new Uint8Array(0x400);
        const dv = new DataView(fw.buffer);
        dv.setUint32(0, 0x20001000, true);   // SP
        dv.setUint32(4, 0x08000041, true);   // reset @0x40
        words.forEach((w, i) => dv.setUint16(0x40 + i * 2, w, true));
        return fw;
    };
    const mkEmu = (words) => createEmulator({
        firmware: mkFw(words), bindings, svdXml: g070Svd, wasmInit: wasmBytes,
        flash_size: 0x20000, ram_size: 0x9000, strictCm0: true, tb: true,
    });
    try {
        // A: movs r0,#0; movs r1,#10; loop: adds r0,#1; str r0,[sp,#0];
        //    subs r1,#1; bne loop; b .
        const emuA = await mkEmu([0x2000, 0x210A, 0x3001, 0x9000, 0x3901, 0xD1FB, 0xE7FE]);
        emuA.step(100000);
        const stA = emuA.tbStats();
        check('strict16-loop-translates', stA.hits > 0, `hits=${stA.hits}`);
        check('strict16-loop-exact', (emuA.read32(0x20001000) >>> 0) === 10,
            `ram=${emuA.read32(0x20001000) >>> 0}`);
        emuA.close();
        // B: movs r0,#5; loop: subs r0,#1; add.w r1,r0,#1 (wide: faults
        //    under strict_cm0); str r1,[sp,#4]; bne loop; b .
        const emuB = await mkEmu([0x2005, 0x3801, 0xF110, 0x0101, 0x9101, 0xD1FA, 0xE7FE]);
        const rB = emuB.step(100000);
        const regsB = emuB.getRegisters();
        check('strict16-wide-faults-not-executed',
            rB.stopped === true && regsB.R0 === 4 && regsB.R1 === 0
            && (emuB.read32(0x20001004) >>> 0) === 0,
            `stopped=${rB.stopped} R0=${regsB.R0} R1=${regsB.R1} ram4=${emuB.read32(0x20001004) >>> 0}`);
        emuB.close();
    } catch (e) {
        check('strict16-emu-valid', false, String(e && e.message || e));
    }
}

// ── 6. Mid-entry into a leaf-expanded block (§324/§325) ──────────────────
// Loop: adds r6,#1 (top) ; bl leaf ; subs r4,#1 ; bne top. Leaf A:
// adds r5,r7,#0 ; bx lr. Leaf B: str r5,[r0,#0] ; bx lr.
// Pre-fix, a mid-entry at the insn AFTER the BL landed its partial walk
// on the first leaf follower sharing that start (followers carry size 0
// at the BL's following caller hw), re-executing the leaf body the
// interpreter had already returned from: r5 clobbered, +2 insts, store
// leaf even stored. Entry must land on the size>0 caller-stream entry
// at that boundary (or decline). Oracle = native semantics per entry.
{
    const cpuL = new bindings.WasmCpu(0x20001000, 0x08001001, 0x100000, 0x40000);
    const BASEL = 0x08001000;
    const loopW = [0x1C76, 0xF000, 0xF87D, 0x1E64, 0xD1FA];
    const leafA = new Uint8Array([0x3D, 0x1C, 0x70, 0x47]);
    const leafB = new Uint8Array([0x05, 0x60, 0x70, 0x47]);
    const opsL = new Uint16Array(64);
    loopW.forEach((w, i) => opsL[i] = w);
    const segsL = new Uint32Array([0x20000000, 0x40000]);
    async function midLeaf(leaf, entryPc, seeds, slotSeed) {
        const fw = new Uint8Array(0x1200);
        const dv = new DataView(fw.buffer);
        loopW.forEach((w, i) => dv.setUint16(0x1000 + i * 2, w, true));
        fw.set(leaf, 0x1100);
        cpuL.load_firmware(fw, 0x08000000);
        const meta = cpuL.tb_translate_leaf_meta(opsL, segsL, BASEL, entryPc, false);
        const bytes = cpuL.tb_translate_leaf(opsL, segsL, BASEL, entryPc, false);
        const inst = await WebAssembly.instantiate(await WebAssembly.compile(bytes), {});
        const e = inst.exports;
        for (const [k, v] of Object.entries(seeds)) e[k].value = v | 0;
        e.xpsr.value = 0x01000000;
        if (slotSeed !== undefined) {
            const mem = new Uint8Array(e.mem.buffer);
            for (let pg = MIRR >>> 12; pg < (MIRR + 0x40000) >>> 12; pg++)
                mem[BITB + (pg >>> 3)] |= 1 << (pg & 7);
            new Uint32Array(e.mem.buffer)[MIRR >>> 2] = slotSeed;
        }
        const r = e.run(1000000);
        return { loop: (meta & 1) === 1, kind: Number(r >> 32n), insts: Number(r & 0xFFFFFFFFn),
                 r4: e.r4.value | 0, r5: e.r5.value | 0, r6v: e.r6.value | 0,
                 lr: e.lr.value >>> 0, slot: slotSeed !== undefined ? new Uint32Array(e.mem.buffer)[MIRR >>> 2] >>> 0 : 0 };
    }
    const S = { r4: 2, r5: 100, r6: 0, r7: 55, lr: 0x12345679 };
    try {
        const a = await midLeaf(leafA, BASEL, S);
        check('midleaf-top-entry', a.loop && a.kind === 0 && a.insts === 12 && a.r5 === 55 && a.r6v === 2 && a.lr === 0x08001007, JSON.stringify(a));
        const b = await midLeaf(leafA, BASEL + 6, S);
        check('midleaf-after-bl', b.loop && b.kind === 0 && b.insts === 8 && b.r5 === 55 && b.r6v === 1 && b.lr === 0x08001007, JSON.stringify(b));
        const c = await midLeaf(leafA, BASEL + 2, S);
        check('midleaf-at-bl', c.loop && c.kind === 0 && c.insts === 11 && c.r5 === 55 && c.r6v === 1 && c.lr === 0x08001007, JSON.stringify(c));
        const d = await midLeaf(leafA, BASEL + 6, { ...S, r4: 1 });
        check('midleaf-after-bl-exit', d.loop && d.kind === 0 && d.insts === 2 && d.r5 === 100 && d.r6v === 0 && d.lr === 0x12345679, JSON.stringify(d));
        const f = await midLeaf(leafB, BASEL + 6, { r4: 1, r5: 100, r6: 0, r0: 0x20000000, lr: 0x12345679 }, 0xEE00EE00);
        check('midleaf-store-leaf-nostore', f.loop && f.kind === 0 && f.insts === 2 && f.slot === 0xEE00EE00, JSON.stringify(f));
    } catch (e) {
        check('midleaf-valid', false, String(e && e.message || e));
    }
}

// ── 7. Flat-path SysTick latch (§327) ─────────────────────────────────────
// [NOP, BNE top] flat loop (cycle 2). Seeded due/ok globals must stop
// the run kind-4 at the loop top exactly when execNow reaches due;
// masked (ok=0) or never-due runs must never latch.
{
    async function flatLatch(due, ok, fuel) {
        const inst = await translate([0xBF00, 0xD1FD], 0x1000);
        const e = inst.exports;
        e.xpsr.value = 0x01000000;
        if (e.tbTickDueAt) e.tbTickDueAt.value = due;
        if (e.tbDeliverOk) e.tbDeliverOk.value = ok;
        const r = e.run(fuel);
        return { kind: Number(r >> 32n), insts: Number(r & 0xFFFFFFFFn),
                 tbexit: e.tb_exit.value | 0, tbpc: e.tb_pc.value >>> 0 };
    }
    try {
        const a = await flatLatch(10n, 1, 1000000);
        check('flatlatch-due', a.kind === 4 && a.insts === 10 && a.tbexit === 4 && a.tbpc === 0x1000, JSON.stringify(a));
        const b = await flatLatch(10n, 0, 100);
        check('flatlatch-masked', b.kind === 2 && b.insts === 100, JSON.stringify(b));
        const c = await flatLatch(0x3FFFFFFFFFFFFFFFn, 1, 100);
        check('flatlatch-never-due', c.kind === 2 && c.insts === 100, JSON.stringify(c));
        const d = await flatLatch(0n, 1, 1000000);
        check('flatlatch-due0', d.kind === 4 && d.insts === 0 && d.tbpc === 0x1000, JSON.stringify(d));
    } catch (e) {
        check('flatlatch-valid', false, String(e && e.message || e));
    }
}

// ── 8. TIM CNT interp-vs-TB identity (§328) ───────────────────────────────
// Guest enables TIM2 (PSC=0, ARR=0xFFFF, CEN) then loops 200x reading
// CNT and storing it; final CNT + SR stored to [sp]. Advance-on-read
// must land identical values under interp and TB (bulk advance +
// publish flush): the stored CNT is instruction-count-derived, so any
// engine counting drift shows as a mismatch.
{
    const { createEmulator } = await import('./emulator.js');
    const f407Svd = readFileSync(new URL('./vendor/stm32f407.svd', import.meta.url), 'utf8');
    const mkFwT = (words) => {
        const fw = new Uint8Array(0x400);
        const dv = new DataView(fw.buffer);
        dv.setUint32(0, 0x20001000, true);
        dv.setUint32(4, 0x08000041, true);
        words.forEach((w, i) => dv.setUint16(0x40 + i * 2, w, true));
        return fw;
    };
    const mkEmuT = (words, tb) => createEmulator({
        firmware: mkFwT(words), bindings, svdXml: f407Svd, wasmInit: wasmBytes,
        flash_size: 0x100000, ram_size: 0x20000, tb,
    });
    // movs r1,#0x40; lsls r1,#24; movs r0,#0; str r0,[r1,#0x28](PSC);
    // movs r0,#0xFF; lsls #8; adds #0xFF; str r0,[r1,#0x2C](ARR);
    // movs r0,#1; str r0,[r1](CR1 CEN); movs r2,#200;
    // loop: ldr r0,[r1,#0x24](CNT); str r0,[sp]; subs r2,#1; bne loop;
    // ldr r0,[r1,#0x10](SR); str r0,[sp,#4]; b .
    const TIMW = [0x2140, 0x0609, 0x2000, 0x6288, 0x20FF, 0x0200, 0x30FF, 0x62C8,
                  0x2001, 0x6008, 0x22C8, 0x6A48, 0x9000, 0x1E52, 0xD1FB, 0x6908, 0x9400, 0xE7FE];
    try {
        // Direct CNT/SR reads (advance-on-read): RAM stores would sit
        // in the F407 dcache, invisible to host read32.
        const ea = await mkEmuT(TIMW, false);
        ea.step(100000);
        const cntA = ea.read32(0x40000024) >>> 0, srA = ea.read32(0x40000010) >>> 0;
        ea.close();
        const eb = await mkEmuT(TIMW, true);
        eb.step(100000);
        const cntB = eb.read32(0x40000024) >>> 0, srB = eb.read32(0x40000010) >>> 0;
        eb.close();
        // Bound, not equality (§332): TB publishes the exact executed
        // prefix before the CEN write; interp's 16-inst publish batch
        // lags ≤15, shifting the CNT anchor by that much. HW-exact =
        // TB value; |diff| must stay within the publish quantum.
        check('tim-cnt-identity', Math.abs(cntA - cntB) <= 16 && cntA > 34000 && cntA < 35000 && cntB > 34000 && cntB < 35000,
            `interp=${cntA} tb=${cntB}`);
        check('tim-sr-identity', srA === srB && (srA & 1) === 1, `interp=${srA} tb=${srB}`);
    } catch (e) {
        check('tim-identity-valid', false, String(e && e.message || e));
    }
}

// ── 9. Budget-exact submits (§337) ────────────────────────────────────────
// Flat loops must never execute past the fuel budget: prefix and
// mid-entry partial sections are fuel-checked + deducted at entry
// (kind-2 exit at entry pc with 0 insts when short), so run(fuel)
// insts <= fuel always, with exact counts on completions.
{
    async function runFlat(words, entry, fuel, base = 0x1000) {
        const bytes = entry === base
            ? bindings.tb_translate(new Uint16Array(words), SEGS, base)
            : bindings.tb_translate_at(new Uint16Array(words), SEGS, base, entry);
        const inst = await WebAssembly.instantiate(await WebAssembly.compile(bytes), {});
        const e = inst.exports;
        e.xpsr.value = 0x01000000; // Z=0: BNE loops taken
        const r = e.run(fuel);
        return { kind: Number(r >> 32n), insts: Number(r & 0xFFFFFFFFn), tbaddr: e.tb_addr.value >>> 0 };
    }
    try {
        // Prefix+loop: [NOP(prefix), NOP(top), BNE top] cycle=2, prefix=1.
        // Threshold semantics (§337): fuel < prefix+cycle exits kind-2
        // at the entry pc with 0 insts (driver interps the tail exact);
        // otherwise execution identical to pre-fix fuel accounting.
        const P = [0xBF00, 0xBF00, 0xD1FD];
        const p1 = await runFlat(P, 0x1000, 1);
        check('budget-prefix-short', p1.kind === 2 && p1.insts === 0 && p1.tbaddr === 0x1000, JSON.stringify(p1));
        const p2 = await runFlat(P, 0x1000, 2);
        check('budget-prefix-short2', p2.kind === 2 && p2.insts === 0, JSON.stringify(p2));
        const p3 = await runFlat(P, 0x1000, 3);
        check('budget-prefix-iter', p3.kind === 2 && p3.insts === 3, JSON.stringify(p3));
        // Mid-entry: [NOP,NOP,NOP,BNE top] entry at idx2, partial cost 3,
        // cycle 4: fuel < p_cost+cycle exits kind-2 at entry with 0.
        const M = [0xBF00, 0xBF00, 0xBF00, 0xD1FB];
        const m1 = await runFlat(M, 0x1004, 1);
        check('budget-mid-short', m1.kind === 2 && m1.insts === 0 && m1.tbaddr === 0x1004, JSON.stringify(m1));
        const m2 = await runFlat(M, 0x1004, 2);
        check('budget-mid-short2', m2.kind === 2 && m2.insts === 0 && m2.tbaddr === 0x1004, JSON.stringify(m2));
        const m7 = await runFlat(M, 0x1004, 7);
        check('budget-mid-plus-iter', m7.kind === 2 && m7.insts === 6, JSON.stringify(m7));
        const m10 = await runFlat(M, 0x1004, 10);
        // Tree-path partial (this shape emits via emit_tree): threshold
        // check only, no deduct (deduct breaks Flipper boot, §337) —
        // partial rides free, fuel-out after 2 iterations = 10 insts.
        check('budget-mid-exact10', m10.kind === 2 && m10.insts === 10, JSON.stringify(m10));
    } catch (e) {
        check('budget-valid', false, String(e && e.message || e));
    }
}

if (fail === 0) console.log(`TB-XLATE PASS ${pass} checks (cond ${14 * 16}, spin 3, rx-loop 4, holes 6, clock 3, nest 5, selfbranch 4, strict16 3, midleaf 5, flatlatch 4, timid 2, budget 7)`);
else console.log(`TB-XLATE FAIL ${fail} of ${pass + fail}`);
process.exit(fail === 0 ? 0 : 1);
