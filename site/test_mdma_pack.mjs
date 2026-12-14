// MDMA packet packing end-to-end pin (H743 map): PKE pack
// byte->word, PAM=01 sign-extend half->word, PAM=10 left-align
// byte->word, through the real MemCopy drain (core sync drain or
// the JS wProcessDma fallback — either way the bytes must land
// packed and DAR must advance by the packed length). Native pins
// for the transform/staging live in mdma.rs (pack_*).
// Usage: node site/test_mdma_pack.mjs   (exit 0 = PASS)
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const svdXml = readFileSync(new URL('./vendor/stm32h743.svd', import.meta.url), 'utf8');

const fw = new Uint8Array(0x100);
const dv = new DataView(fw.buffer);
dv.setUint32(0, 0x20020000, true);
dv.setUint32(4, 0x08000009, true);
fw[8] = 0xFE; fw[9] = 0xE7;

const emu = await createEmulator({
    firmware: fw, bindings, svdXml, svdFile: 'stm32h743.svd', wasmInit: wasmBytes,
    flash_size: 0x200000, ram_size: 0x20000,
});

let pass = 0, fail = 0;
const check = (name, cond, extra = '') => {
    if (cond) pass++;
    else { fail++; console.log(`FAIL: ${name} ${extra}`); }
};
const R = (a) => emu.read32(a) >>> 0;
const W = (a, v) => emu.write32(a, v >>> 0);
const SRC = 0x20001000, DST = 0x20002000;
const CH = 0x52000040; // MDMA C0

function runBlock(ch, tcr, bndt) {
    W(ch + 0x18, SRC); W(ch + 0x1C, DST); W(ch + 0x10, tcr); W(ch + 0x14, bndt);
    W(ch + 0x00, 0x1F); // IFCR: clear any stale flags
    W(ch + 0x0C, 1 | (1 << 16)); // EN|SWRQ
    emu.step(200);
    R(ch + 0x00); // ISR read latches completion (advances SAR/DAR)
    emu.step(50);
}

// --- PKE pack: 5 source bytes [1,2,3,4,5] -> words 0x04030201, 0x00000005
for (let i = 0; i < 4; i++) W(DST + i * 4, 0xDEADBEEF);
W(SRC, 0x04030201); W(SRC + 4, 0x00000005);
runBlock(CH, (2 << 6) | (1 << 25), 4);
check('PKE word0 packed', R(DST) === 0x04030201, `got 0x${R(DST).toString(16)}`);
check('PKE word1 zero-padded tail', R(DST + 4) === 0x00000005, `got 0x${R(DST + 4).toString(16)}`);
check('SAR += 5 source bytes', R(CH + 0x18) === SRC + 5, `sar=0x${R(CH + 0x18).toString(16)}`);
check('DAR += 8 packed bytes', R(CH + 0x1C) === DST + 8, `dar=0x${R(CH + 0x1C).toString(16)}`);

// --- PAM=01 sign-extend: halves 0x8001, 0x7FFF -> 0xFFFF8001, 0x00007FFF
for (let i = 0; i < 4; i++) W(DST + i * 4, 0xDEADBEEF);
W(SRC, 0x7FFF8001);
runBlock(CH + 0x40, (1 << 4) | (2 << 6) | (1 << 26), 3);
check('signed word0 sign-extended', R(DST) === 0xFFFF8001, `got 0x${R(DST).toString(16)}`);
check('signed word1 zero-extended pos', R(DST + 4) === 0x00007FFF, `got 0x${R(DST + 4).toString(16)}`);
check('DAR += 8 (2 dst words)', R(CH + 0x40 + 0x1C) === DST + 8, `dar=0x${R(CH + 0x40 + 0x1C).toString(16)}`);

// --- PAM=10 left-align: bytes AB CD EF 01 -> 0xAB000000, 0xCD000000, ...
for (let i = 0; i < 4; i++) W(DST + i * 4, 0xDEADBEEF);
W(SRC, 0x01EFCDAB);
runBlock(CH + 0x80, (2 << 6) | (2 << 26), 3);
check('left word0 MSB-aligned', R(DST) === 0xAB000000, `got 0x${R(DST).toString(16)}`);
check('left word1 MSB-aligned', R(DST + 4) === 0xCD000000, `got 0x${R(DST + 4).toString(16)}`);
check('left word3 MSB-aligned', R(DST + 12) === 0x01000000, `got 0x${R(DST + 12).toString(16)}`);

// --- Identity still copies raw (SSIZE=DSIZE=word, PKE=0)
for (let i = 0; i < 4; i++) W(DST + i * 4, 0xDEADBEEF);
W(SRC, 0x11223344); W(SRC + 4, 0x55667788);
runBlock(CH + 0xC0, (2 << 4) | (2 << 6), 7);
check('identity word0', R(DST) === 0x11223344, `got 0x${R(DST).toString(16)}`);
check('identity word1', R(DST + 4) === 0x55667788, `got 0x${R(DST + 4).toString(16)}`);

emu.close();
console.log(`MDMA-PACK ${fail === 0 ? 'PASS' : 'FAIL'} (${pass} checks)`);
process.exit(fail === 0 ? 0 : 1);
