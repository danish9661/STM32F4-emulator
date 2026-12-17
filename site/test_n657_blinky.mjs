// STM32N657X0 real-record boot proof (2026-12-15): synthetic
// n657_blinky (own code) on the official STM32N657 SVD
// (site/vendor/stm32n657.svd, Keil.STM32N6xx_DFP 1.2.2) — XSPI
// flash window @0x70000000, AXISRAM @0x34000000, USART1 new
// layout @0x42001000, GPIOA @0x46020000. Asserts banner, ticks,
// PA5 toggles, and DBGMCU DEV_ID 0x486 at the APB seat.
import { readFileSync, writeSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));

const fw = new Uint8Array(readFileSync(new URL('../firmware/n657_blinky/n657_blinky.bin', import.meta.url)));
const svdXml = readFileSync(new URL('./vendor/stm32n657.svd', import.meta.url), 'utf8');
const emu = await createEmulator({
  firmware: fw, bindings, wasmInit: wasmBytes, svdXml, svdFile: 'stm32n657.svd', chipHint: 'stm32n657x0',
  flash_size: 0x200000, ram_size: 0x20000,
  flash_base: 0x70000000, vector_table: 0x70000000,
  extra_ram: [{ addr: 0x34000000, size: 0x200000 }],
  v8m: true, tz: true, fpDp: true, tb: false,
});
let uart = '';
const dec = new TextDecoder();
let toggles = 0, lastOdr = null;
for (let i = 0; i < 2000 && !uart.includes('tick 2'); i++) {
  const r = emu.step(100000);
  const u = emu.drainUart();
  if (u && u.length) uart += (typeof u === 'string') ? u : dec.decode(u instanceof Uint8Array ? u : Uint8Array.from(u));
  const odr = emu.read32(0x46020014) >>> 0;
  if (lastOdr !== null && ((odr ^ lastOdr) & 0x20)) toggles++;
  lastOdr = odr;
  if (r.stopped) { writeSync(1, `STOPPED at step ${i}\n`); break; }
  const f = emu.faultInfo ? emu.faultInfo() : null;
  if (f) { writeSync(1, `FAULT ${JSON.stringify(f)}\n`); break; }
}
const idcode = emu.read32(0x44001000) >>> 0;
const ok = uart.includes('N657 blinky boot') && uart.includes('tick 0') && uart.includes('tick 1')
  && uart.includes('LED=ON') && toggles >= 2 && (idcode & 0xFFF) === 0x486;
writeSync(1, `UART: ${JSON.stringify(uart.slice(0, 200))} toggles=${toggles} idcode=0x${idcode.toString(16)}\n`);
writeSync(1, ok ? 'N657-BLINKY PASS\n' : 'N657-BLINKY FAIL\n');
try { emu.close(); } catch {}
process.exit(ok ? 0 : 1);
