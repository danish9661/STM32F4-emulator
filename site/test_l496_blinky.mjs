// STM32L496ZG board-record boot proof (2026-12-16): bare-metal
// blinky (firmware/blinky_l496, hand-copy of blinky_l476 at
// 1M/320K sizes, PC7 LED) boots on the chip's OWN SVD map
// (site/vendor/stm32l496.svd, ST STM32_SVD 1.20.0) — banner +
// tick LED=ON/OFF + GPIOC ODR toggles. Exit 0 = PASS.
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));

async function boot(c, steps = 400) {
  const svdXml = readFileSync(new URL('./vendor/' + c.svd, import.meta.url), 'utf8');
  const firmware = new Uint8Array(readFileSync(new URL(c.fw, import.meta.url)));
  const emu = await createEmulator({
    firmware, bindings, svdXml, wasmInit: wasmBytes,
    flash_size: c.flash, ram_size: c.ram,
  });
  let uart = '', toggles = 0, prev = -1;
  for (let i = 0; i < steps && toggles < 4; i++) {
    emu.step(100000);
    uart += emu.drainUart().toString();
    if (c.gpio) {
      const odr = emu.read32(c.gpio + 0x14) & (1 << c.pin);
      if (prev >= 0 && odr !== prev) toggles++;
      prev = odr;
    }
    if (emu.faultInfo()) break;
  }
  const fault = emu.faultInfo();
  emu.close();
  return { uart, toggles, fault };
}

let allOk = true;
const c = { chip: 'L496', svd: 'stm32l496.svd', fw: '../firmware/blinky_l496/blinky_l496.bin', flash: 0x100000, ram: 0x50000, banner: '=== Blinky L496 ===', gpio: 0x48000800, pin: 7 };
const { uart, toggles, fault } = await boot(c);
const pass = uart.includes(c.banner) && uart.includes('tick 0 LED=ON') && uart.includes('tick 0 LED=OFF') && toggles >= 2 && !fault;
console.log(`${c.chip} blinky: ${pass ? 'PASS' : 'FAIL'} toggles=${toggles} fault=${fault ? JSON.stringify(fault) : 'null'}`);
if (!pass) console.log('  uart tail:', uart.replace(/\r/g, '').split('\n').filter(Boolean).slice(-6).join(' | '));
allOk = allOk && pass;
console.log(allOk ? 'L496-BLINKY PASS' : 'L496-BLINKY FAIL');
process.exit(allOk ? 0 : 1);
