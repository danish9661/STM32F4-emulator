// SDIO multi-block regression: CMD25 (WRITE_MULTIPLE_BLOCK, 2 blocks)
// -> probe-image commit + CMD18 (READ_MULTIPLE_BLOCK) FIFO readback ->
// CMD12 (STOP_TRANSMISSION) response. Drives the guest register block
// (0x40012C00) exactly like site/test_sdio_guest_roundtrip.mjs.
//
// Pins the CMD25/CMD12 depth the single-block round-trip never
// exercised: CMD25 needs its own R1 response arm and data arm, the
// commit must span both blocks (not cap at the first 512 B), and
// CMD12 must answer (real drivers send it to stop CMD18/CMD25).
//
// Usage: node site/test_sdio_cmd25.mjs   (exit 0 = PASS)
import { readFileSync } from 'fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const svdXml = readFileSync(new URL('./vendor/stm32f407.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const firmware = new Uint8Array(readFileSync(new URL('../firmware/blinky/blinky.bin', import.meta.url)));

const checks = [];
const ok = (cond, name, extra = '') => {
    checks.push([cond, name]);
    if (cond) console.log(`  ok: ${name}`);
    else console.error(`  FAIL: ${name} ${extra}`);
};

const emu = await createEmulator({
    firmware, bindings, svdXml, wasmInit: wasmBytes, chipHint: 'stm32f407',
    ext_devices: { sdio: { blocks: 16 } },
});

const SD = 0x40012C00;
const W = (off, v) => emu.write32(SD + off, v >>> 0);
const R = (off) => emu.read32(SD + off) >>> 0;
const tick = (n = 200000) => emu.step(n);
const cmd = (idx, arg) => { W(0x08, arg >>> 0); W(0x0C, ((idx & 0x3F) | (1 << 6) | (1 << 10)) >>> 0); };
const ICR = 0x38;
const STA_DATAEND = 1 << 8, STA_DBCKEND = 1 << 10;
const waitDone = () => { for (let i = 0; i < 300 && !(R(0x34) & (STA_DATAEND | STA_DBCKEND)); i++) tick(); return R(0x34); };
const pat = (i) => (((i << 24) | (i << 16) | (i << 8) | (i ^ 0xA5)) >>> 0);
const BLOCK = 5;

// Full guest init (same recipe as the round-trip cell).
W(0x00, 3); W(0x04, 118 | (1 << 8));
cmd(0, 0); tick();
cmd(8, 0x1AA); tick();
for (let t = 0; t < 3; t++) { cmd(55, 0); tick(); cmd(41, 0x40000000); tick(); }
cmd(2, 0); tick(); cmd(3, 0); tick();
W(0x08, 0x01D00000); cmd(7, 0x01D00000); tick();
cmd(16, 512); tick();

// CMD25: write 2 blocks (1024 B, 256 words) at BLOCK.
W(ICR, 0xFFFFFFFF); W(0x24, 0xFFFFFFFF); W(0x28, 1024); W(0x2C, (1 | (9 << 4)) >>> 0);
cmd(25, BLOCK);
ok(R(0x14) === 0x1D00000, 'sdio25: CMD25 R1 response', `resp0=${(R(0x14) >>> 0).toString(16)}`);
ok((R(0x34) & (STA_DATAEND | STA_DBCKEND)) === 0, 'sdio25: no completion flags pre-set at CMD25 arm');
for (let i = 0; i < 256; i++) W(0x80, pat(i));
const endSTA = waitDone();
ok((endSTA & STA_DATAEND) !== 0, 'sdio25: DATAEND after CMD25');

const probeWord = (blk, i) => {
    const p = bindings.sdio_read_block(blk);
    return (p.length === 512) ? ((p[i * 4] | (p[i * 4 + 1] << 8) | (p[i * 4 + 2] << 16) | (p[i * 4 + 3] << 24)) >>> 0) : -1;
};
let b0ok = true, b1ok = true;
for (let i = 0; i < 128; i++) { if (probeWord(BLOCK, i) !== pat(i)) b0ok = false; if (probeWord(BLOCK + 1, i) !== pat(128 + i)) b1ok = false; }
ok(b0ok, 'sdio25: block 5 holds pattern words 0..127');
ok(b1ok, 'sdio25: block 6 holds pattern words 128..255 (commit spans blocks)');

// CMD18: read both blocks back through the guest FIFO port.
W(ICR, 0xFFFFFFFF); W(0x28, 1024); W(0x2C, (1 | 2 | (9 << 4)) >>> 0);
cmd(18, BLOCK);
waitDone();
let fifoOk = true;
for (let i = 0; i < 256; i++) if ((R(0x80) >>> 0) !== pat(i)) { fifoOk = false; break; }
ok(fifoOk, 'sdio25: CMD18 FIFO readback matches across the block boundary');

// CMD12: stop transmission answers with R1 (real drivers send it
// after CMD18/CMD25).
cmd(12, 0);
ok(R(0x14) === 0x1D00000, 'sdio25: CMD12 R1 response', `resp0=${(R(0x14) >>> 0).toString(16)}`);

emu.close();
const pass = checks.every(([c]) => c);
console.log(pass ? 'PASS' : 'FAIL');
process.exit(pass ? 0 : 1);
