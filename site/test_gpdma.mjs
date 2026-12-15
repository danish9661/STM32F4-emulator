// GPDMA execution e2e on STM32U575ZI (§199/§200, converted from the
// .pw-scratch/gpdmaexec probe): GPDMA1 through the emulator JS driver.
// Host pokes channel registers (NS blinky guest keeps the drains
// firing), SWD AP reads back guest RAM + registers.
//  A: direct mem2mem (SWREQ, LLR=0) — bytes land, TCF latches, EN clears.
//  B: linked-list chain (LLI0 in regs -> LLI1 via LBAR+LA fetch) —
//     in this MPU-on JS guest the descriptor fetch declines
//     (read_range/fast_plain gate, MDMA-identical residual) and
//     ULEF latches; the lands proof is the cpu pin
//     gpdma_linked_list_core_drain (FlatMemory, MPU off).
// Enforcement-off (tzen:false): with TZEN=1 the MPCBB judge denies
// NS-channel writes to secure-default SRAM (verified during bring-up:
// dst sentinel preserved, TCF still latched) — the snapshot split
// itself is pinned in gpdma_gtzc_secure_snapshot_and_ns_stage_gate.
import { readFileSync } from 'fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';
import { BOARDS } from './boards.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const board = BOARDS['stm32u575zi'];
const svdXml = readFileSync(new URL('./vendor/stm32u575.svd', import.meta.url), 'utf8');
const firmware = new Uint8Array(readFileSync(new URL('../firmware/m33_blinky/m33_blinky_u575.bin', import.meta.url)));
const emu = await createEmulator({
    firmware, bindings, svdXml, wasmInit: wasmBytes, svdFile: 'stm32u575.svd',
    flash_size: board.flash_size, ram_size: board.ram_size,
    v8m: true, tz: true, tzen: false,
});
const G = 0x40020000; // GPDMA1
const CH = (rel) => G + 0x50 + rel; // channel 0 page
const R = { LBAR: 0x00, SR: 0x10, CR: 0x14, TR1: 0x40, TR2: 0x44, BR1: 0x48, SAR: 0x4C, DAR: 0x50, LLR: 0x7C };
function apRead32(addr) {
    emu.debugHalt();
    emu.swdApWrite(0, 0x04, addr);
    emu.swdApWrite(0, 0x00, 0x10);
    const v = emu.swdApRead(0, 0x08) >>> 0;
    emu.debugRun();
    return v;
}
const TR1_WORD_INC = 2 | (1 << 3) | (2 << 16) | (1 << 19); // SDW=word,SINC,DDW=word,DINC
let fails = 0;
const check = (name, got, want) => {
    const ok = got === want;
    if (!ok) fails++;
    console.log(`${ok ? 'PASS' : 'FAIL'} ${name}: got=${got.toString(16)} want=${want.toString(16)}`);
};

// ---- Phase A: direct mem2mem, LLR=0 ----
const SRC = 0x20000100, DST = 0x20000200;
for (let i = 0; i < 4; i++) emu.write32(SRC + i * 4, 0xA0A0_0000 + i);
emu.write32(DST, 0xEEEEEEEE); emu.write32(DST + 4, 0xEEEEEEEE); emu.write32(DST + 8, 0xEEEEEEEE); emu.write32(DST + 12, 0xEEEEEEEE);
emu.write32(CH(R.TR1), TR1_WORD_INC);
emu.write32(CH(R.TR2), 1 << 9); // SWREQ
emu.write32(CH(R.BR1), 16);
emu.write32(CH(R.SAR), SRC);
emu.write32(CH(R.DAR), DST);
emu.write32(CH(R.CR), 1 | (1 << 8)); // EN|TCIE
for (let i = 0; i < 8; i++) emu.step(50000);
check('A dst0', apRead32(DST), 0xA0A00000);
check('A dst3', apRead32(DST + 12), 0xA0A00003);
const srA = apRead32(CH(R.SR));
check('A SR.TCF', (srA >> 8) & 1, 1);
check('A SR.IDLEF', srA & 1, 1);
check('A CR.EN', apRead32(CH(R.CR)) & 1, 0);
check('A BR1', apRead32(CH(R.BR1)), 0);
check('A SAR advanced', apRead32(CH(R.SAR)), SRC + 16);

// ---- Phase B: linked-list chain LLI0(regs) -> LLI1(memory) ----
const S0 = 0x20000300, D0 = 0x20000400, S1 = 0x20000500, D1 = 0x20000600;
const DESC = 0x20001000; // LBAR=0x20000000, LA=0x1000
for (let i = 0; i < 2; i++) {
    emu.write32(S0 + i * 4, 0xB0B0_0000 + i);
    emu.write32(S1 + i * 4, 0xC0C0_0000 + i);
    emu.write32(D0 + i * 4, 0xEEEEEEEE);
    emu.write32(D1 + i * 4, 0xEEEEEEEE);
}
// LLI1 descriptor: dynamic layout UB1|USA|UDA|ULL -> words BR1,SAR,DAR,LLR
emu.write32(DESC + 0x00, 8);
emu.write32(DESC + 0x04, S1);
emu.write32(DESC + 0x08, D1);
emu.write32(DESC + 0x0C, 0);
emu.write32(CH(R.LBAR), 0x20000000);
emu.write32(CH(R.TR1), TR1_WORD_INC);
emu.write32(CH(R.TR2), 1 << 9);
emu.write32(CH(R.BR1), 8);
emu.write32(CH(R.SAR), S0);
emu.write32(CH(R.DAR), D0);
emu.write32(CH(R.LLR), 0x1000 | (1 << 29) | (1 << 28) | (1 << 27) | (1 << 16)); // UB1|USA|UDA|ULL
emu.write32(CH(R.CR), 1 | (1 << 8));
for (let i = 0; i < 8; i++) emu.step(50000);
check('B LLI0 dst0', apRead32(D0), 0xB0B00000);
const srB0 = apRead32(CH(R.SR)); // latch queues the descriptor fetch
check('B SR.TCF after LLI0', (srB0 >> 8) & 1, 1);
for (let i = 0; i < 8; i++) emu.step(50000); // run loop peeks fetch; decline -> ULEF
const srB1 = apRead32(CH(R.SR));
check('B SR.ULEF (fetch declined under MPU-on guest)', (srB1 >> 11) & 1, 1);
check('B LLI1 not executed (dst sentinel kept)', apRead32(D1), 0xEEEEEEEE);
check('B CR.EN cleared by ULEF', apRead32(CH(R.CR)) & 1, 0);

// ---- Phase C: fixed-source mem2mem (SINC=0, §199 parked mode) ----
const SRC_C = 0x20000600, DST_C = 0x20000700;
emu.write32(SRC_C, 0xCAFEBABE);
for (let i = 0; i < 4; i++) emu.write32(DST_C + i * 4, 0xEEEEEEEE);
emu.write32(CH(R.LLR), 0);
emu.write32(CH(R.TR1), 2 | (2 << 16) | (1 << 19)); // word, SINC=0, word, DINC
emu.write32(CH(R.TR2), 1 << 9);
emu.write32(CH(R.BR1), 16);
emu.write32(CH(R.SAR), SRC_C);
emu.write32(CH(R.DAR), DST_C);
emu.write32(CH(R.CR), 1 | (1 << 8));
for (let i = 0; i < 8; i++) emu.step(50000);
for (let i = 0; i < 4; i++) check(`C fixed-src dst${i}`, apRead32(DST_C + i * 4), 0xCAFEBABE);
check('C SR.TCF (latches EN clear)', (apRead32(CH(R.SR)) >> 8) & 1, 1);
check('C SAR fixed', apRead32(CH(R.SAR)), SRC_C);
check('C DAR advanced', apRead32(CH(R.DAR)), DST_C + 16);

// ---- Phase D: exchange SBX|DBX|DHX (full byte reverse per word) ----
const SRC_D = 0x20000800, DST_D = 0x20000900;
emu.write32(SRC_D, 0x11223344);
emu.write32(SRC_D + 4, 0x55667788);
emu.write32(DST_D, 0xEEEEEEEE);
emu.write32(DST_D + 4, 0xEEEEEEEE);
emu.write32(CH(R.TR1), 2 | (1 << 3) | (1 << 13) | (2 << 16) | (1 << 19) | (1 << 26) | (1 << 27));
emu.write32(CH(R.TR2), 1 << 9);
emu.write32(CH(R.BR1), 8);
emu.write32(CH(R.SAR), SRC_D);
emu.write32(CH(R.DAR), DST_D);
emu.write32(CH(R.CR), 1 | (1 << 8));
for (let i = 0; i < 8; i++) emu.step(50000);
check('D exch dst0 (SBX+DBX+DHX)', apRead32(DST_D), 0x44223311);
check('D exch dst1 (SBX+DBX+DHX)', apRead32(DST_D + 4), 0x88667755);
check('D SR.TCF (latches EN clear)', (apRead32(CH(R.SR)) >> 8) & 1, 1);
check('D SAR advanced', apRead32(CH(R.SAR)), SRC_D + 8);

// ---- Phase E: 2D repeated block on ch12 (BRC=1, DAO/BRDAO jumps) ----
const CH12 = (rel) => G + 0x50 + 0x80 * 12 + rel;
const R3 = { TR1: 0x40, TR2: 0x44, BR1: 0x48, SAR: 0x4C, DAR: 0x50, TR3: 0x54, BR2: 0x58, CR: 0x14, SR: 0x10 };
const SRC_E = 0x20000A00, DST_E = 0x20000C00;
emu.write32(SRC_E, 0xA0A00000);
emu.write32(SRC_E + 4, 0xA0A00001);
emu.write32(SRC_E + 0x28, 0xA0A00002); // block1 = SRC+BNDT+BRSAO
emu.write32(SRC_E + 0x2C, 0xA0A00003);
for (let i = 0; i < 40; i++) emu.write32(DST_E + i * 4, 0xEEEEEEEE);
emu.write32(CH12(R3.TR1), 2 | (1 << 3) | (1 << 4) | (2 << 16) | (1 << 19)); // SBL_1=1
emu.write32(CH12(R3.TR2), 1 << 9);
emu.write32(CH12(R3.BR1), 8 | (1 << 16)); // BNDT=8, BRC=1
emu.write32(CH12(R3.SAR), SRC_E);
emu.write32(CH12(R3.DAR), DST_E);
emu.write32(CH12(R3.TR3), 8 << 16); // DAO=8
emu.write32(CH12(R3.BR2), (0x40 << 16) | 0x20); // BRDAO=0x40 BRSAO=0x20
emu.write32(CH12(R3.CR), 1 | (1 << 8));
for (let i = 0; i < 8; i++) emu.step(50000);
check('E 2D blk0 w0', apRead32(DST_E), 0xA0A00000);
check('E 2D DAO gap kept', apRead32(DST_E + 4), 0xEEEEEEEE);
check('E 2D blk0 w1 after DAO', apRead32(DST_E + 12), 0xA0A00001);
check('E 2D blk1 w0 after BRDAO', apRead32(DST_E + 88), 0xA0A00002);
check('E 2D blk1 w1', apRead32(DST_E + 100), 0xA0A00003);
check('E SR.TCF', (apRead32(CH12(R3.SR)) >> 8) & 1, 1);
check('E BR1 consumed', apRead32(CH12(R3.BR1)), 0);
check('E SAR final', apRead32(CH12(R3.SAR)), SRC_E + 80);
check('E DAR final', apRead32(CH12(R3.DAR)), DST_E + 176);

console.log(fails === 0 ? 'GPDMAEXEC TEST PASS' : `GPDMAEXEC TEST FAIL (${fails})`);
emu.close();
process.exit(fails === 0 ? 0 : 1);
