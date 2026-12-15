// WB0 FLASH_CTRL programming execution proof: bare-metal firmware
// (firmware/wb0_flash_test, -mcpu=cortex-m0plus) drives the macro
// COMMAND engine HAL-style — erase page -> WRITE -> NOR reprogram ->
// BURSTWRITE -> PAGEPROT block -> ILLCMD -> SLEEP gate/WAKEUP ->
// re-erase — printing WB0 FLASH PASS over ITM port 0. The JS driver
// (emulator.js wProcessFlash) applies the queued erase/program
// mutations via flash_fill_erase/flash_program_word and confirms.
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const svdXml = readFileSync(new URL('./vendor/stm32wb09.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const fw = new Uint8Array(readFileSync(new URL('../firmware/wb0_flash_test/wb0_flash_test.bin', import.meta.url)));

const emu = await createEmulator({
    firmware: fw, bindings, svdXml, wasmInit: wasmBytes,
    flash_size: 0x80000, ram_size: 0x10000, uart_addr: 0x41004000, enable_irqs: true,
    strictCm0: true, flash_base: 0x10040000, vector_table: 0x10040000,
});

let uart = '';
let done = false;
for (let i = 0; i < 3000 && !done; i++) {
    emu.step(100000);
    uart += emu.drainUart().toString();
    if (uart.includes('WB0 FLASH PASS') || uart.includes('WB0 FLASH FAIL')) done = true;
    if (emu.faultInfo()) break;
}
const ok = uart.includes('WB0 FLASH PASS') && !uart.includes('FAIL');
console.log(ok ? 'PASS' : 'FAIL');
console.log(uart);
if (emu.faultInfo()) console.log('fault:', JSON.stringify(emu.faultInfo()));
emu.close();
process.exit(ok ? 0 : 1);
