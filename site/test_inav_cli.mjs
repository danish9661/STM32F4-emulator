// iNav 9.1.0 (real MATEKF405 hex) end-to-end: boots with mpu6000 (SPI1/PC2)
// + max7456 OSD (SPI2/PB10) imu peers, reaches the scheduler, answers CLI
// commands on USART1. The max7456 RO-seeded register block (0x08..0x1F) is
// load-bearing: a writable regfile is corrupted by iNav's own burst init
// writes and the guest loops forever in the busRead delay at 0x08008e44.
// Hex asset: firmware/inav_matekf405/ (durable). Takes ~70-90 s wall.
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';
import { parseIntelHex } from './loaders.js';

const svdXml = readFileSync(new URL('./vendor/stm32f407.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const hexText = readFileSync(new URL('../firmware/inav_matekf405/inav_9.1.0_MATEKF405.hex', import.meta.url), 'utf8');
const img = parseIntelHex(hexText, 0x100000, 0x30000);
const emu = await createEmulator({
  firmware: img.flash, bindings, svdXml, svdFile: 'stm32f407.svd', wasmInit: wasmBytes,
  flash_size: 0x100000, ram_size: 0x30000, enable_irqs: true,
  extra_ram: [{ addr: 0x10000000, size: 0x10000 }],
  ext_devices: {
    imu: [
      { kind: 'mpu6000', peripheral: 'SPI1', cs: 'PC2' },
      { kind: 'max7456', peripheral: 'SPI2', cs: 'PB10' },
    ],
  },
});
const STEP = 200000, BUDGET = 2000000000;
let instNow = 0, uartAll = '', cliSent = 0;
const t0 = Date.now();
let fault = null;
while (instNow < BUDGET) {
  const r = emu.step(STEP);
  if (typeof r.instCount === 'number') instNow = r.instCount;
  uartAll += emu.drainUart() || '';
  fault = emu.faultInfo();
  if (fault || r.stopped) break;
  if (cliSent === 0 && instNow >= 1600e6) {
    cliSent = 1;
    emu.sendUart([0x23, 0x0D]); // '#' CR -> CLI mode
  }
  if (cliSent === 1 && uartAll.includes('# ') && instNow >= 1750e6) {
    cliSent = 2;
    emu.sendUart([...'version\r'].map(c => c.charCodeAt(0)));
    emu.sendUart([...'help\r'].map(c => c.charCodeAt(0)));
  }
  if (cliSent === 2 && uartAll.includes('INAV/MATEKF405') && uartAll.includes('adjrange')) break;
}
try { uartAll += emu.drainUart() || ''; } catch {}
try { emu.close(); } catch {}
const checks = [
  ['no fault', !fault],
  ['CLI mode entered', uartAll.includes('Entering CLI Mode')],
  ['version banner', uartAll.includes('INAV/MATEKF405 9.1.0')],
  ['help answered', uartAll.includes('adjrange')],
];
let ok = true;
for (const [name, pass] of checks) {
  console.log(`${pass ? 'PASS' : 'FAIL'} ${name}`);
  if (!pass) ok = false;
}
console.log(`INAV-CLI ${ok ? 'PASS' : 'FAIL'} inst=${Math.round(instNow / 1e6)}M wall=${Date.now() - t0}ms uartLen=${uartAll.length}`);
if (!ok) console.log('UART tail:', JSON.stringify(uartAll.slice(-400)));
process.exit(ok ? 0 : 1);
