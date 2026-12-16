// Final-boards wave 1 boot proofs (2026-12-15): bare-metal blinky
// (firmware/blinky fam bins for F427/F439/F410 via
// tools/build_family.mjs; hand-copy firmware/blinky_g030/g070 for
// the G0 pair) boots on each chip's OWN SVD map (site/vendor/
// stm32f427/f439/f410/g030/g070.svd, ST STM32_SVD 1.20.0) — banner +
// tick LED=ON/OFF + GPIO ODR toggles. Plus the hard-float fpu_test
// fam guest on the F4 trio (FPU row evidence). Exit 0 = PASS.
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));

async function boot(c, steps = 400) {
  const svdXml = readFileSync(new URL('./vendor/' + c.svd, import.meta.url), 'utf8');
  const firmware = new Uint8Array(readFileSync(new URL(c.fw, import.meta.url)));
  const emu = await createEmulator({
    firmware, bindings, svdXml, wasmInit: wasmBytes,
    flash_size: c.flash, ram_size: c.ram, strictCm0: !!c.strictCm0,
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
    if (c.doneWhen && uart.includes(c.doneWhen)) break;
    if (emu.faultInfo()) break;
  }
  const fault = emu.faultInfo();
  emu.close();
  return { uart, toggles, fault };
}

let allOk = true;
const BLINKY = [
  { chip: 'F427', svd: 'stm32f427.svd', fw: '../firmware/blinky/blinky_f427.bin', flash: 0x100000, ram: 0x30000, banner: '=== Blinky ===', gpio: 0x40020000, pin: 5 },
  { chip: 'F439', svd: 'stm32f439.svd', fw: '../firmware/blinky/blinky_f439.bin', flash: 0x200000, ram: 0x30000, banner: '=== Blinky ===', gpio: 0x40020000, pin: 5 },
  { chip: 'F410', svd: 'stm32f410.svd', fw: '../firmware/blinky/blinky_f410.bin', flash: 0x20000, ram: 0x8000, banner: '=== Blinky ===', gpio: 0x40020000, pin: 5 },
  { chip: 'G030', svd: 'stm32g030.svd', fw: '../firmware/blinky_g030/blinky_g030.bin', flash: 0x10000, ram: 0x2000, banner: '=== Blinky G030 ===', gpio: 0x50000000, pin: 5, strictCm0: true },
  { chip: 'G070', svd: 'stm32g070.svd', fw: '../firmware/blinky_g070/blinky_g070.bin', flash: 0x20000, ram: 0x9000, banner: '=== Blinky G070 ===', gpio: 0x50000000, pin: 5, strictCm0: true },
];
for (const c of BLINKY) {
  const { uart, toggles, fault } = await boot(c);
  const pass = uart.includes(c.banner) && uart.includes('tick 0 LED=ON') && uart.includes('tick 0 LED=OFF') && toggles >= 2 && !fault;
  console.log(`${c.chip} blinky: ${pass ? 'PASS' : 'FAIL'} toggles=${toggles} fault=${fault ? JSON.stringify(fault) : 'null'}`);
  allOk = allOk && pass;
}
// Hard-float FPU guest (fpu_test fam bins) on the F4 trio.
for (const c of BLINKY.slice(0, 3)) {
  const { uart, fault } = await boot(
    { ...c, fw: `../firmware/fpu_test/fpu_test_${c.chip.toLowerCase()}.bin`, gpio: 0, doneWhen: 'FPU all PASS' },
    3000,
  );
  const pass = uart.includes('FPU all PASS') && !fault;
  console.log(`${c.chip} fpu_test: ${pass ? 'PASS' : 'FAIL'} fault=${fault ? JSON.stringify(fault) : 'null'}`);
  if (!pass) console.log('  uart tail:', uart.replace(/\r/g, '').split('\n').filter(Boolean).slice(-4).join(' | '));
  allOk = allOk && pass;
}
console.log(allOk ? 'FINALBOARDS1 PASS' : 'FINALBOARDS1 FAIL');
process.exit(allOk ? 0 : 1);
