// SDIO proof on the F407VE sizes: stock gap10_sdio firmware (linked
// for the F407 family, same SVD/register map as VG) booted with the
// VE flash/RAM sizes (512K/192K, boards.js stm32f407ve) — mirrors the
// matrix gap10_sdio entry shape (ext_devices.sdio blocks:4).
// Pass: uart contains 'SDIO GAP10 OK' and no 'FAIL'.
import { readFileSync } from 'node:fs';
import * as bindings from '../site/vendor/stm32_periph_wasm.js';
import { createEmulator } from '../site/emulator.js';

const svdXml = readFileSync(new URL('../site/vendor/stm32f407.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('../site/vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const firmware = new Uint8Array(readFileSync(new URL('../firmware/gap10_sdio/gap10_sdio.bin', import.meta.url)));

const emu = await createEmulator({
    firmware, bindings, svdXml, wasmInit: wasmBytes,
    flash_size: 0x80000, ram_size: 0x30000, // stm32f407ve sizes (boards.js)
    ext_devices: { sdio: { blocks: 4 } },
});
let uart = '';
for (let i = 0; i < 2000 && !uart.includes('SDIO GAP10 OK') && !uart.includes('FAIL'); i++) {
    emu.step(100000);
    const c = emu.drainUart();
    uart += typeof c === 'string' ? c : Buffer.from(c).toString();
}
const pass = uart.includes('SDIO GAP10 OK') && !uart.includes('FAIL');
console.log(pass ? 'SDIO-VE PASS' : 'SDIO-VE FAIL');
console.log(uart.trim().split('\n').slice(-4).join('\n'));
emu.close();
process.exit(pass ? 0 : 1);
