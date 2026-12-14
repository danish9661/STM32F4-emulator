// Zephyr 4.3.0 shell (nucleo_h743zi, west build shell_module) durable
// regression: boots to uart:~$ on USART3, help/version proof.
// Firmware: firmware/zephyr_shell_h743zi/zephyr.bin (Zephyr sample,
// west build nucleo_h743zi shell_module, gnuarmemb toolchain).
// Harness maps per board DTS/ELF: ITCM 64K @0x0, DTCM 128K @0x20000000
// (ram_size), AXI SRAM @0x24000000, D2/D3 SRAM windows.
// Console = USART3 @0x40004800 (board dts zephyr,shell-uart). Waits for
// uart:~$, sends help\r then version\r, asserts both outputs.
import { readFileSync, writeSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const firmware = new Uint8Array(readFileSync(new URL('../firmware/zephyr_shell_h743zi/zephyr.bin', import.meta.url)));
const svdXml = readFileSync(new URL('./vendor/stm32h743.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const emu = await createEmulator({
  firmware, bindings, svdXml, wasmInit: wasmBytes,
  flash_size: 0x200000, ram_size: 0x20000,
  extra_ram: [
    { addr: 0x00000000, size: 0x10000 }, { addr: 0x24000000, size: 0x80000 }, { addr: 0x30000000, size: 0x40000 },
    { addr: 0x38000000, size: 0x10000 },
  ],
  enable_irqs: true, uart_addr: 0x40004800, tb: false,
});
const STEP = 100000, MAXSTEPS = 20000;
let uart = '', step = 0, fault = null;
let sentHelp = -1, sentVersion = -1, lastLog = 0;
const t0 = Date.now();
for (; step < MAXSTEPS; step++) {
  const r = emu.step(STEP);
  try { uart += emu.drainUart(); } catch {}
  fault = emu.faultInfo();
  if (step - lastLog >= 500) { lastLog = step; writeSync(1, `step=${step} pc=0x${(emu.getRegisters().PC>>>0).toString(16)} uart=${uart.length} tail=${JSON.stringify(uart.slice(-60))}\n`); }
  if (fault || r.stopped) break;
  if (sentHelp < 0 && uart.includes('uart:~$')) {
    emu.sendUartTo(0x40004800, new TextEncoder().encode('help\r'));
    sentHelp = step; writeSync(1, `help sent step=${step}\n`);
  } else if (sentHelp >= 0 && sentVersion < 0 && step - sentHelp >= 200 && uart.includes('available commands')) {
    emu.sendUartTo(0x40004800, new TextEncoder().encode('version\r'));
    sentVersion = step; writeSync(1, `version sent step=${step}\n`);
  }
  if (sentVersion >= 0 && /Zephyr version 4\.3/.test(uart)) break;
}
try { emu.close(); } catch {}
const checks = [
  ['no fault', !fault],
  ['uart:~$ prompt', uart.includes('uart:~$')],
  ['help output', uart.includes('available commands')],
  ['version 4.3.0', /Zephyr version 4\.3/.test(uart)],
];
let ok = true;
for (const [n, p] of checks) { console.log(`${p ? 'PASS' : 'FAIL'} ${n}`); if (!p) ok = false; }
console.log(`ZEPHYR-H743-SHELL ${ok ? 'PASS' : 'FAIL'} steps=${step} wall=${Date.now()-t0}ms fault=${JSON.stringify(fault)}`);
console.log('UART tail:', JSON.stringify(uart.slice(-600)));
process.exit(ok ? 0 : 1);
