// TB runInst 2^31-wrap pin (pace2cap lane): per-entry cumulative executed
// instructions must stay a plain JS number. With ((e.runInst|0)+insts)|0 the
// accumulator wraps negative at 2^31 cumulative inst on a hot block, tbShort
// then short-gates it and permanently declines it after 256 probes — every
// long-running guest collapsed to interpreter fallback (~120-190 MIPS)
// after ~10-14 s (N657 page pace1-third 158 MIPS vs 800 gate-exact post-fix;
// node intervals 900 -> ~120 at the same crossing). This pin boots
// n657_blinky on its own map with TB on, runs past 16e9 instructions (well
// past the per-block 2^31 crossings observed at ~10e9 total, by which point
// the decline is progressive and a 12e9 target still passes mid-collapse),
// and asserts the
// sustained rate over the final 3 s stays translated (>300 MIPS; pre-fix
// ~75-190, post-fix ~850-1140 depending on host).
import { readFileSync, writeSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const fw = new Uint8Array(readFileSync(new URL('../firmware/n657_blinky/n657_blinky.bin', import.meta.url)));
const svdXml = readFileSync(new URL('./vendor/stm32n657.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const emu = await createEmulator({
  firmware: fw, bindings, svdXml, svdFile: 'stm32n657.svd', chipHint: 'stm32n657x0', wasmInit: wasmBytes,
  flash_size: 0x200000, ram_size: 0x20000,
  flash_base: 0x70000000, vector_table: 0x70000000,
  extra_ram: [{ addr: 0x34000000, size: 0x200000 }],
  v8m: true, tz: true, tzen: false, fpDp: true, tb: true,
});
const TARGET = 16e9, WALL_CAP_MS = 150000;
const samples = []; // [wallMs, instCount] every 10 steps
const t0 = Date.now();
let inst = 0, steps = 0, fault = null;
while (inst < TARGET && Date.now() - t0 < WALL_CAP_MS) {
  const r = emu.step(100000);
  try { emu.drainUart(); } catch {}
  steps++;
  if (typeof r.instCount === 'number') inst = r.instCount;
  if (steps % 10 === 0) samples.push([Date.now(), inst]);
  if (r.stopped) break;
}
samples.push([Date.now(), inst]);
const f = emu.faultInfo ? emu.faultInfo() : null;
fault = f;
// rate over the final 3 s of samples (or all samples if shorter)
const endT = samples.length ? samples[samples.length - 1][0] : Date.now();
const win = samples.filter(([t]) => t >= endT - 3000);
let lastRate = null;
if (win.length >= 2) {
  const [tA, iA] = win[0], [tB, iB] = win[win.length - 1];
  if (tB > tA) lastRate = (iB - iA) / ((tB - tA) / 1000) / 1e6;
}
let stats = null;
try { stats = emu.tbStats(); } catch {}
const ok = !fault && inst >= TARGET && lastRate !== null && lastRate > 300;
writeSync(1, `TB-RUNINST inst=${inst} steps=${steps} wallSec=${((Date.now() - t0) / 1000).toFixed(1)} last3sMIPS=${lastRate !== null ? lastRate.toFixed(1) : 'n/a'} tbHits=${stats ? stats.hits : '?'} entries=${stats ? stats.entries : '?'} fault=${JSON.stringify(fault)}\n`);
writeSync(1, ok ? 'TB-RUNINST PASS\n' : 'TB-RUNINST FAIL\n');
try { emu.close(); } catch {}
process.exit(ok ? 0 : 1);
