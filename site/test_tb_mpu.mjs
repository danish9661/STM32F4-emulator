// TB-under-MPU admission pin (eth62 lane): a guest with the MPU
// enabled (CTRL=ENABLE|PRIVDEFENA; region0 = SRAM RW, region1 =
// higher-priority no-access window inside SRAM) must still translate
// its hot loop, land allowed accesses exactly, and fault precisely
// (MemManage, Rd preserved, stacked PC = faulting insn, handler
// returns past it) on the denied load. Fail-pre (pre-admission
// bytes): TB declines every submit (hits==0, gateDecl>0) while the
// guest semantics still complete interpreted — the hits assert is
// the fail-pre discriminator.
import { readFileSync, writeSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const img = new Uint8Array(0x300);
const w32 = (off, v) => img.set(new Uint8Array(new Uint32Array([v >>> 0]).buffer), off);
const w16 = (off, v) => img.set(new Uint8Array(new Uint16Array([v & 0xffff]).buffer), off);
w32(0x00, 0x20020000);            // SP
w32(0x04, 0x08000101);            // Reset
w32(0x08, 0x08000101);            // NMI
w32(0x0c, 0x08000201);            // HardFault -> handler (spin-ish via bx lr path)
w32(0x10, 0x08000201);            // MemManage -> handler
for (let i = 5; i < 8; i++) w32(i * 4, 0x08000101);
// Reset @0x100: program MPU regions, enable, run loop, denied probe.
const code = [
  [0x100, 0x4c47], [0x102, 0x2100], [0x104, 0x60a1], [0x106, 0x4947],
  [0x108, 0x60e1], [0x10a, 0x4947], [0x10c, 0x6121], [0x10e, 0x2101],
  [0x110, 0x60a1], [0x112, 0x4946], [0x114, 0x60e1], [0x116, 0x2117],
  [0x118, 0x6121], [0x11a, 0x2105], [0x11c, 0x6061], [0x11e, 0x4d44],
  [0x120, 0x6829], [0x122, 0x4a44], [0x124, 0x4311], [0x126, 0x6029],
  [0x128, 0x4b43], [0x12a, 0x4d44], [0x12c, 0x2003],
  [0x12e, 0xf8d3], [0x130, 0x2000], [0x132, 0x3201], [0x134, 0xf8c3],
  [0x136, 0x2000], [0x138, 0x3801], [0x13a, 0xd1f8], [0x13c, 0x4c40],
  [0x13e, 0xf8d5], [0x140, 0x4000], [0x142, 0x3401], [0x144, 0xe7fe],
  // MemManage handler @0x200: pc += 4 (skip faulting ldr.w), counter++.
  [0x200, 0x4676], [0x202, 0x9806], [0x204, 0x3004], [0x206, 0x9006],
  [0x208, 0x4a0e], [0x20a, 0x6811], [0x20c, 0x3101], [0x20e, 0x6011],
  [0x210, 0x46b6], [0x212, 0x4770],
];
for (const [off, v] of code) w16(off, v);
// Literal pool @0x220.
const lits = [0xe000ed90, 0x20000000, 0x03000023, 0x20001000, 0xe000ed24,
              0x00010000, 0x20000000, 0x20001000, 0xcafe1234, 0x20002000];
lits.forEach((v, i) => w32(0x220 + i * 4, v));

process.env.TB_DIAG = process.env.TB_DIAG || '1';
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const svdXml = readFileSync(new URL('./vendor/stm32f407.svd', import.meta.url), 'utf8');
const emu = await createEmulator({
  firmware: img, bindings, svdXml, wasmInit: wasmBytes,
  flash_size: 0x100000, ram_size: 0x20000, tb: true, enable_irqs: true,
});
let counter = 0;
for (let i = 0; i < 200 && counter === 0; i++) {
  emu.step(100000);
  counter = emu.read32(0x20002000) >>> 0;
}
// Let the guest reach its spin tail.
for (let i = 0; i < 20; i++) emu.step(100000);
const mem0 = emu.read32(0x20000000) >>> 0;
const counterFinal = emu.read32(0x20002000) >>> 0;
const regs = emu.getRegisters();
const diag = emu.tbDiag ? emu.tbDiag() : null;
const hits = emu.tbStats ? (emu.tbStats().hits ?? 0) : 0;
const gateDecl = diag?.gateDecl ?? -1;
const ok = hits > 0 && mem0 === 3 && counterFinal === 1 && (regs.R4 >>> 0) === 0xcafe1235;
writeSync(1, `TB-MPU hits=${hits} gateDecl=${gateDecl} mem0=${mem0} counter=${counterFinal} R4=0x${(regs.R4 >>> 0).toString(16)} PC=0x${(regs.PC >>> 0).toString(16)}\n`);
writeSync(1, ok ? 'TB-MPU PASS\n' : 'TB-MPU FAIL\n');
try { emu.close(); } catch {}
process.exit(ok ? 0 : 1);
