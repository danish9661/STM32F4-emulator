// Per-chip CRC + RNG end-to-end proof (FEATURES rows: CRC/RNG ⏳ all variants).
// For each chip: boot that family's blinky on that chip's SVD map + sizes
// (ABOARDS pattern from site/test_board_matrix.mjs), then drive the CRC
// (0x40023000) and RNG (0x50060800) registers directly through the emulator
// instance and assert the model contract on that map:
//   CRC: CR reset -> DR=0x31323334 -> 0xA695C4AA (comprehensive_test vector),
//        IDR write/read 0xDE, CR reset -> DR reads 0xFFFFFFFF.
//   RNG: CR RNGEN (bit2) -> seeded pool words drain FIFO into DR
//        (rng_seed_entropy / rng_entropy_avail), SECS clear while seeded;
//        pool drained -> LCG fallback (nonzero, advancing, SECS set).
// A map without the slot reads benign-0 (peripheral holes): the reset-value
// and seeded-word checks then fail distinctly, and rng_entropy_avail staying
// at 2 proves the pool never drained (no RNG slot) vs a broken pool.
// F401/F411 are the deliberate absent-silicon case (no RNG block in their
// Keil SVDs): there the benign-0 + pool-stuck signature is the PASS.
// Usage: node site/test_crc_rng_e2e.mjs   (exit 0 = all chips PASS)
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const svdCache = {};
const svdFor = (f) => svdCache[f] || (svdCache[f] = readFileSync(new URL('./vendor/' + f + '.svd', import.meta.url), 'utf8'));

// ABOARDS subset (test_board_matrix.mjs): F401/F411 family maps + the five
// FEATURES variants. F407VE uses the F407 SVD at 512K flash (same die).
const CHIPS = [
    { name: 'F407VG', svd: 'stm32f407', flash: 0x100000, ram: 0x30000, bin: 'firmware/blinky_f407g/blinky_f407g.bin' },
    { name: 'F401CE', svd: 'stm32f401', flash: 0x80000, ram: 0x18000, bin: 'firmware/blinky_f401/blinky_f401.bin', rngAbsent: true },
    { name: 'F411CE', svd: 'stm32f411', flash: 0x80000, ram: 0x20000, bin: 'firmware/blinky_f411/blinky_f411.bin', rngAbsent: true },
    { name: 'F407VE', svd: 'stm32f407', flash: 0x80000, ram: 0x30000, bin: 'firmware/blinky_f407g/blinky_f407g.bin' },
    { name: 'F429ZI', svd: 'stm32f429', flash: 0x200000, ram: 0x40000, bin: 'firmware/blinky_f429/blinky_f429.bin' },
];

const CRC_DR = 0x40023000, CRC_IDR = 0x40023004, CRC_CR = 0x40023008;
const RNG_CR = 0x50060800, RNG_SR = 0x50060804, RNG_DR = 0x50060808;
const hex = (v) => '0x' + (v >>> 0).toString(16).toUpperCase().padStart(8, '0');

let failures = 0;
for (const chip of CHIPS) {
    const checks = [];
    const check = (label, ok, detail) => { checks.push(ok); console.log(`  [${chip.name}] ${ok ? 'ok ' : 'FAIL'} ${label} ${detail}`); if (!ok) failures++; };
    console.log(`== ${chip.name} (svd=${chip.svd} flash=0x${chip.flash.toString(16)} ram=0x${chip.ram.toString(16)} bin=${chip.bin}) ==`);
    let firmware;
    try { firmware = new Uint8Array(readFileSync(new URL('../' + chip.bin, import.meta.url))); }
    catch (e) { console.log(`  [${chip.name}] FAIL bin missing: ${e.message}`); failures++; continue; }
    const emu = await createEmulator({
        firmware, bindings, svdXml: svdFor(chip.svd), svdFile: chip.svd + '.svd',
        wasmInit: wasmBytes, flash_size: chip.flash, ram_size: chip.ram,
    });
    try {
        // Boot far enough to run (blinky banner), no fault expected.
        let uart = '';
        for (let i = 0; i < 50 && !uart.includes('Blinky'); i++) { emu.step(100000); uart += emu.drainUart(); }
        let fault = null;
        try { fault = emu.faultInfo ? emu.faultInfo() : null; } catch {}
        check('boot blinky', uart.includes('Blinky') && !fault, `uart=${JSON.stringify(uart.replace(/\r/g, '').split('\n').filter(Boolean).slice(-1)[0] || '')} fault=${fault ? JSON.stringify(fault).slice(0, 120) : 'none'}`);

        // ---- CRC ----
        emu.write32(CRC_CR, 1);                       // reset
        emu.write32(CRC_DR, 0x31323334);
        const crcVec = emu.read32(CRC_DR) >>> 0;
        check('CRC vector 0x31323334', crcVec === 0xA695C4AA, `DR=${hex(crcVec)} want 0xA695C4AA`);
        emu.write32(CRC_IDR, 0xDE);
        const idr = emu.read32(CRC_IDR) >>> 0;
        check('CRC IDR', idr === 0xDE, `IDR=${hex(idr)} want 0x000000DE`);
        emu.write32(CRC_CR, 1);                       // reset again
        const crcReset = emu.read32(CRC_DR) >>> 0;
        check('CRC reset value', crcReset === 0xFFFFFFFF, `DR=${hex(crcReset)} want 0xFFFFFFFF`);

        // ---- RNG: seeded pool FIFO, then LCG fallback ----
        // F401/F411 Keil SVDs carry NO RNG block (verified: grep zero in
        // stm32f401/stm32f411.svd vs one each in f407/f429): silicon-absent,
        // reads fall through to benign-0 and the pool never drains. That
        // signature is the PASS condition on those two chips.
        const haveSeed = typeof bindings.rng_seed_entropy === 'function' && typeof bindings.rng_entropy_avail === 'function';
        check('rng_seed_entropy export', haveSeed, haveSeed ? 'present' : 'MISSING export');
        if (chip.rngAbsent) {
            if (haveSeed) bindings.rng_seed_entropy(new Uint32Array([0xDEADBEEF, 0x12345678]));
            emu.write32(RNG_CR, 4); // RNGEN (no slot: write ignored)
            emu.step(2000);
            const crA = emu.read32(RNG_CR) >>> 0;
            const drA = emu.read32(RNG_DR) >>> 0;
            const avA = haveSeed ? bindings.rng_entropy_avail() : -1;
            check('RNG absent-silicon signature', crA === 0 && drA === 0 && avA === 2,
                `CR=${hex(crA)} DR=${hex(drA)} avail=${avA} want 0/0/2 (no RNG block in SVD)`);
        } else {
        emu.write32(RNG_CR, 4);                       // RNGEN
        const crBack = emu.read32(RNG_CR) >>> 0;
        check('RNG CR RNGEN', (crBack & 4) !== 0, `CR=${hex(crBack)}`);
        if (haveSeed) {
            bindings.rng_seed_entropy(new Uint32Array([0xDEADBEEF, 0x12345678]));
            const avail0 = bindings.rng_entropy_avail();
            check('pool seeded', avail0 === 2, `avail=${avail0} want 2`);
            emu.step(1000);                           // one tick regen consumes word 1
            const r1 = emu.read32(RNG_DR) >>> 0;
            check('RNG seeded word 1', r1 === 0xDEADBEEF, `DR=${hex(r1)} want 0xDEADBEEF`);
            const sr1 = emu.read32(RNG_SR) >>> 0;
            check('SECS clear on entropy', (sr1 & (1 << 5)) === 0, `SR=${hex(sr1)}`);
            emu.step(1000);                           // tick regen consumes word 2
            const r2 = emu.read32(RNG_DR) >>> 0;
            check('RNG seeded word 2 (FIFO)', r2 === 0x12345678, `DR=${hex(r2)} want 0x12345678`);
            const avail1 = bindings.rng_entropy_avail();
            check('pool drained', avail1 === 0, `avail=${avail1} want 0 (stuck >0 = no RNG slot consuming)`);
            emu.step(1000);                           // LCG fallback regen
            const r3 = emu.read32(RNG_DR) >>> 0;
            check('RNG LCG nonzero+new', r3 !== 0 && r3 !== r2, `DR=${hex(r3)}`);
            const sr3 = emu.read32(RNG_SR) >>> 0;
            check('SECS set on LCG fallback', (sr3 & (1 << 5)) !== 0, `SR=${hex(sr3)}`);
            emu.step(1000);
            const r4 = emu.read32(RNG_DR) >>> 0;
            check('RNG advancing', r4 !== 0 && r4 !== r3, `DR=${hex(r4)} prev=${hex(r3)}`);
        }
        }
    } finally {
        emu.close();
    }
    console.log(`  [${chip.name}] ${checks.every(Boolean) ? 'CHIP PASS' : 'CHIP FAIL'} (${checks.filter(Boolean).length}/${checks.length} checks)`);
}
console.log(failures ? `CRC/RNG E2E FAIL (${failures} checks)` : 'CRC/RNG E2E PASS (5 chips)');
process.exit(failures ? 1 : 0);
