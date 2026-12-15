// FDCAN programmed-layout guest proof (H743 FDCAN2): bare-metal
// firmware/fdcan_h7_test programs the Zephyr stm32h7.dtsi partition
// (SRAMCAN+0x350 bytes, absolute word offsets in SIDFC/XIDFC/RXF0C/
// RXF1C/RXBC/TXEFC/TXBC), sends "PING" id 0x321 in loopback, and
// verifies the RX + Tx-event FIFO elements at the programmed words
// over USART3. Marker: "FDCAN PROG PASS".
import { readFileSync, writeSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const fw = new Uint8Array(readFileSync(new URL('../firmware/fdcan_h7_test/fdcan_h7_test.bin', import.meta.url)));
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const svdXml = readFileSync(new URL('./vendor/stm32h743.svd', import.meta.url), 'utf8');
const emu = await createEmulator({
  firmware: fw, bindings, svdXml, svdFile: 'stm32h743.svd', wasmInit: wasmBytes,
  flash_size: 0x200000, ram_size: 0x20000,
  extra_ram: [{ addr: 0x24000000, size: 0x80000 }],
  tb: false,
});
let uart = '';
const dec = new TextDecoder();
for (let i = 0; i < 600 && !uart.includes('FDCAN RXBUF'); i++) {
  const r = emu.step(200000);
  const u = emu.drainUart();
  if (u && u.length) uart += (typeof u === 'string') ? u : dec.decode(u instanceof Uint8Array ? u : Uint8Array.from(u));
  if (r.stopped) { writeSync(1, `STOPPED at step ${i}\n`); break; }
  const f = emu.faultInfo ? emu.faultInfo() : null;
  if (f) { writeSync(1, `FAULT ${JSON.stringify(f)}\n`); break; }
}
const ok = uart.includes('FDCAN PROG PASS') && uart.includes('FDCAN RXBUF PASS')
  && !uart.includes('FDCAN PROG FAIL') && !uart.includes('FDCAN RXBUF FAIL');
writeSync(1, `UART: ${JSON.stringify(uart)}\n`);
writeSync(1, ok ? 'FDCAN-H7-GUEST PASS\n' : 'FDCAN-H7-GUEST FAIL\n');
try { emu.close(); } catch {}
process.exit(ok ? 0 : 1);
