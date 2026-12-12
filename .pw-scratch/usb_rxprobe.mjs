// Focused probe: b16 burst cadence, logging host-visible state at
// every frame() call from 'USB stall set' onward, to find where the
// post-stall SETUP chain breaks (guest fails WAIT rx = RXFLVL).
import { readFileSync } from 'node:fs';
import * as bindings from '../site/vendor/stm32_periph_wasm.js';
import { createEmulator } from '../site/emulator.js';
import { createUsbHost } from '../site/usbhost.js';

const svdXml = readFileSync(new URL('../site/vendor/stm32f407.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('../site/vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const firmware = new Uint8Array(readFileSync(new URL('../firmware/usb_cdc_test/usb_cdc_test.bin', import.meta.url)));
const GINTSTS = 0x50000014;
const hex = (v) => '0x' + (v >>> 0).toString(16).toUpperCase().padStart(4, '0');

const emu = await createEmulator({ firmware, bindings, svdXml, wasmInit: wasmBytes, flash_size: 0x100000, ram_size: 0x20000 });
const host = createUsbHost(bindings);
let uart = '', logging = false;
for (let s = 1; s <= 2000; s++) {
    emu.step(100000);
    const c = emu.drainUart(); uart += typeof c === 'string' ? c : Buffer.from(c).toString();
    if (s % 16 === 0) {
        if (uart.includes('USB stall set')) logging = true;
        if (logging) {
            const gs = bindings.periph_read(GINTSTS, 4) >>> 0;
            console.log(`frame@${s} in0=${bindings.usb_in_status(0)} out0=${bindings.usb_out_status(0)} GINTSTS=${hex(gs)} RXFLVL=${(gs >> 4) & 1} clearPrinted=${uart.includes('USB stall clear')} enumDone=${uart.includes('USB enum done')} tail="${uart.trim().split('\n').slice(-1)[0]}"`);
        }
        host.frame(uart);
    }
    if (uart.includes('USB FAIL')) { console.log('FAIL at step', s, (uart.match(/USB FAIL (\S+)/) || [])[1]); break; }
    if (uart.includes('USB done')) { console.log('PASS at step', s); break; }
}
console.log('--- uart tail ---');
console.log(uart.trim().split('\n').slice(-8).join('\n'));
emu.close();
