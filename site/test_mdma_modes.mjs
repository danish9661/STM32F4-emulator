// MDMA stored-modes end-to-end pin (H743 map): endianness exchange
// (CR BEX/HEX/WEX), SINCOS/DINCOS strides (increment/decrement by an
// offset size independent of SSIZE/DSIZE), pack+stride composition,
// and SBURST/DBURST no-op. Law: RM0433 §14.3.6/§14.5.5/§14.5.6
// (see .pw-scratch/mdma2/LAW.md). Native pins live in mdma.rs.
// Usage: node site/test_mdma_modes.mjs   (exit 0 = PASS)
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
const CH = (c) => 0x52000040 + c * 0x40; // MDMA Cx

function runBlock(ch, tcr, bndt, crExtra = 0) {
    W(ch + 0x18, SRC); W(ch + 0x1C, DST); W(ch + 0x10, tcr); W(ch + 0x14, bndt);
    W(ch + 0x04, 0x1F); // IFCR: clear any stale flags
    W(ch + 0x0C, 1 | crExtra | (1 << 16)); // EN|crExtra|SWRQ
    emu.step(200);
    R(ch + 0x00); // ISR read latches completion (advances SAR/DAR)
    emu.step(50);
}
const fill = (base, words) => { for (let i = 0; i < words; i++) W(base + i * 4, 0xDEADBEEF); };

// TCR field helpers: SINC=inc -> 2, dec -> 3; offset sel: 0=B,1=H,2=W,3=D.
const INC = 2, DEC = 3;

// --- BEX: halfword elements, bytes swapped in each halfword
// src bytes AA BB CC DD -> dst BB AA DD CC = 0xCC_DDAABB
fill(DST, 2); W(SRC, 0xDDCCBBAA);
runBlock(CH(0), (1 << 4) | (1 << 6), 3, 1 << 12);
check('BEX byte swap', R(DST) === 0xCCDDAABB, `got 0x${R(DST).toString(16)}`);

// --- HEX: word elements, halfwords swapped in each word
fill(DST, 2); W(SRC, 0x11223344); W(SRC + 4, 0x55667788);
runBlock(CH(1), (2 << 4) | (2 << 6), 7, 1 << 13);
check('HEX word0 halfswap', R(DST) === 0x33441122, `got 0x${R(DST).toString(16)}`);
check('HEX word1 halfswap', R(DST + 4) === 0x77885566, `got 0x${R(DST + 4).toString(16)}`);

// --- WEX: dword elements, words swapped in each dword
fill(DST, 4); W(SRC, 0x04030201); W(SRC + 4, 0x08070605);
runBlock(CH(2), (3 << 4) | (3 << 6), 7, 1 << 14);
check('WEX low word from src high', R(DST) === 0x08070605, `got 0x${R(DST).toString(16)}`);
check('WEX high word from src low', R(DST + 4) === 0x04030201, `got 0x${R(DST + 4).toString(16)}`);

// --- BEX|HEX|WEX on dword = full byte reversal: 01..08 -> 08..01
fill(DST, 4); W(SRC, 0x04030201); W(SRC + 4, 0x08070605);
runBlock(CH(3), (3 << 4) | (3 << 6), 7, (7 << 12));
check('BEX|HEX|WEX reversal lo', R(DST) === 0x05060708, `got 0x${R(DST).toString(16)}`);
check('BEX|HEX|WEX reversal hi', R(DST + 4) === 0x01020304, `got 0x${R(DST + 4).toString(16)}`);

// --- Source stride: word data, SINC=inc by DINCOS-size 8 (SINCOS=3)
fill(DST, 8);
for (let i = 0; i < 4; i++) W(SRC + i * 8, 0xA0 + i);
runBlock(CH(4), (INC) | (2 << 2) /*DINC inc*/ | (2 << 4) | (2 << 6) | (3 << 8) /*SINCOS=dword*/ | (2 << 10) /*DINCOS=word*/, 15);
check('src stride gather 0', R(DST) === 0xA0, `got 0x${R(DST).toString(16)}`);
check('src stride gather 3', R(DST + 12) === 0xA3, `got 0x${R(DST + 12).toString(16)}`);
check('src stride SAR += 4*8', R(CH(4) + 0x18) === SRC + 32, `sar=0x${R(CH(4) + 0x18).toString(16)}`);
check('dst stride word DAR += 16', R(CH(4) + 0x1C) === DST + 16, `dar=0x${R(CH(4) + 0x1C).toString(16)}`);

// --- Destination stride: word data scattered every 8 bytes
fill(DST, 10);
for (let i = 0; i < 4; i++) W(SRC + i * 4, 0xB0 + i);
runBlock(CH(5), (INC) | (INC << 2) | (2 << 4) | (2 << 6) | (2 << 8) /*SINCOS=word*/ | (3 << 10) /*DINCOS=dword*/, 15);
check('dst stride scatter 0', R(DST) === 0xB0, `got 0x${R(DST).toString(16)}`);
check('dst stride scatter 1', R(DST + 8) === 0xB1, `got 0x${R(DST + 8).toString(16)}`);
check('dst stride scatter 3', R(DST + 24) === 0xB3, `got 0x${R(DST + 24).toString(16)}`);
check('dst stride gap untouched', R(DST + 4) === 0xDEADBEEF, `got 0x${R(DST + 4).toString(16)}`);
check('dst stride DAR += 4*8', R(CH(5) + 0x1C) === DST + 32, `dar=0x${R(CH(5) + 0x1C).toString(16)}`);

// --- Decrementing source: SINC=dec by word, SAR at last word
fill(DST, 4);
for (let i = 0; i < 4; i++) W(SRC + i * 4, 0xC0 + i);
W(CH(6) + 0x18, SRC + 12); // SAR override below via runBlock reset — set after
W(CH(6) + 0x1C, DST); W(CH(6) + 0x10, (DEC) | (INC << 2) | (2 << 4) | (2 << 6) | (2 << 8) | (2 << 10)); W(CH(6) + 0x14, 15);
W(CH(6) + 0x04, 0x1F); W(CH(6) + 0x0C, 1 | (1 << 16));
emu.step(200); R(CH(6) + 0x00); emu.step(50);
check('dec src elem0 = last word', R(DST) === 0xC3, `got 0x${R(DST).toString(16)}`);
check('dec src elem3 = first word', R(DST + 12) === 0xC0, `got 0x${R(DST + 12).toString(16)}`);
check('dec src SAR -= 16', R(CH(6) + 0x18) === SRC - 4, `sar=0x${R(CH(6) + 0x18).toString(16)}`);

// --- Fixed source (SINC=00, SINCOS programmed): same word repeated
fill(DST, 4); W(SRC, 0x12345678); W(SRC + 4, 0x9ABCDEF0);
runBlock(CH(7), (INC << 2) | (2 << 4) | (2 << 6) | (2 << 8) /*SINCOS=word, SINC fixed*/ | (2 << 10), 15);
check('fixed src repeats elem', R(DST) === 0x12345678 && R(DST + 4) === 0x12345678 && R(DST + 12) === 0x12345678,
    `got 0x${R(DST).toString(16)}/0x${R(DST + 12).toString(16)}`);
check('fixed src SAR unchanged', R(CH(7) + 0x18) === SRC, `sar=0x${R(CH(7) + 0x18).toString(16)}`);

// --- Pack + stride compose: PKE byte->word, source step 2
fill(DST, 4);
W(SRC + 0, 0x11); W(SRC + 2, 0x22); W(SRC + 4, 0x33); W(SRC + 6, 0x44); W(SRC + 8, 0x55);
runBlock(CH(8), (INC) | (INC << 2) | (0 << 4) | (2 << 6) | (1 << 8) /*SINCOS=half*/ | (2 << 10) | (1 << 25) /*PKE*/, 4);
check('pack+stride word0', R(DST) === 0x44332211, `got 0x${R(DST).toString(16)}`);
check('pack+stride word1 tail', R(DST + 4) === 0x00000055, `got 0x${R(DST + 4).toString(16)}`);
check('pack+stride SAR += 5*2', R(CH(8) + 0x18) === SRC + 10, `sar=0x${R(CH(8) + 0x18).toString(16)}`);
check('pack+stride DAR += 8', R(CH(8) + 0x1C) === DST + 8, `dar=0x${R(CH(8) + 0x1C).toString(16)}`);

// --- Endian over packing: PAM=00 half->word zero-extend, BEX on dst word
fill(DST, 4); W(SRC, 0xDDCCBBAA); // halves 0xBBAA, 0xDDCC
runBlock(CH(9), (1 << 4) | (2 << 6), 3, 1 << 12);
check('pack+BEX word0', R(DST) === 0x0000AABB, `got 0x${R(DST).toString(16)}`);
check('pack+BEX word1', R(DST + 4) === 0x0000CCDD, `got 0x${R(DST + 4).toString(16)}`);

// --- Burst fields are bus grouping only: identical landing/advance
fill(DST, 4); W(SRC, 0x11223344); W(SRC + 4, 0x55667788);
runBlock(CH(10), (2 << 4) | (2 << 6) | (3 << 12) /*SBURST=3*/ | (3 << 15) /*DBURST=3*/, 7);
check('burst noop word0', R(DST) === 0x11223344, `got 0x${R(DST).toString(16)}`);
check('burst noop word1', R(DST + 4) === 0x55667788, `got 0x${R(DST + 4).toString(16)}`);
check('burst noop SAR/DAR advance', R(CH(10) + 0x18) === SRC + 8 && R(CH(10) + 0x1C) === DST + 8, '');

// --- Identity (legacy bare config) still copies raw contiguous
fill(DST, 4); W(SRC, 0xCAFEBABE); W(SRC + 4, 0x0BADF00D);
runBlock(CH(11), (2 << 4) | (2 << 6), 7);
check('identity legacy word0', R(DST) === 0xCAFEBABE, `got 0x${R(DST).toString(16)}`);
check('identity legacy word1', R(DST + 4) === 0x0BADF00D, `got 0x${R(DST + 4).toString(16)}`);
check('identity legacy SAR/DAR', R(CH(11) + 0x18) === SRC + 8 && R(CH(11) + 0x1C) === DST + 8, '');

emu.close();
console.log(`MDMA-MODES ${fail === 0 ? 'PASS' : 'FAIL'} (${pass} checks)`);
process.exit(fail === 0 ? 0 : 1);
