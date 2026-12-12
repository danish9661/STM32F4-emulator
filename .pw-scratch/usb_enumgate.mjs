// Isolated ENUMDNE gate cell: drive usb_cdc_test per-step (100k) but
// DELAY the usb_enumerated() fire by K steps after the guest prints
// "USBRST", then report whether the guest's WAIT(GINTSTS&G_ENUMDNE)
// poll (3M iterations) survives, and the GINTSTS readback afterwards.
// Expect: for large K the guest fails with "USB FAIL enumdne" and the
// latch still lands late -> GINTSTS = CMOD|ENUMDNE = 0x2001, exactly
// the in-app observation in OPENHW-INTEGRATION-STATUS item 2.
// Usage: node .pw-scratch/usb_enumgate.mjs [K1 K2 ...]  (steps of 100k)
import { readFileSync } from 'node:fs';
import * as bindings from '../site/vendor/stm32_periph_wasm.js';
import { createEmulator } from '../site/emulator.js';

const svdXml = readFileSync(new URL('../site/vendor/stm32f407.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('../site/vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const firmware = new Uint8Array(readFileSync(new URL('../firmware/usb_cdc_test/usb_cdc_test.bin', import.meta.url)));
const GINTSTS = 0x50000014;
const hex = (v) => '0x' + (v >>> 0).toString(16).toUpperCase().padStart(4, '0');

async function run(K) {
    const emu = await createEmulator({ firmware, bindings, svdXml, wasmInit: wasmBytes, flash_size: 0x100000, ram_size: 0x20000 });
    let uart = '', inst = 0, phase = 0, delayLeft = -1, verdict = 'TIMEOUT', gsFail = -1, instAtUsbrst = -1;
    for (let s = 0; s < 4000; s++) {
        const r = emu.step(100000); inst = r.instCount;
        const c = emu.drainUart(); uart += typeof c === 'string' ? c : Buffer.from(c).toString();
        if (phase === 0 && uart.includes('USB init done')) { bindings.usb_reset(); phase = 1; }
        else if (phase === 1 && uart.includes('USBRST')) { phase = 2; delayLeft = K; instAtUsbrst = inst; }
        else if (phase === 2) { if (--delayLeft <= 0) { bindings.usb_enumerated(); phase = 3; } }
        if (phase === 3 && uart.includes('ENUMDNE')) { verdict = 'PASS'; break; }
        if (uart.includes('USB FAIL')) {
            verdict = 'FAIL:' + (uart.match(/USB FAIL (\S+)/) || [])[1];
            gsFail = bindings.periph_read(GINTSTS, 4) >>> 0;
            // fire enumerated now (host finally reacts) and re-read:
            if (phase < 3) bindings.usb_enumerated();
            break;
        }
    }
    const gs = bindings.periph_read(GINTSTS, 4) >>> 0;
    console.log(`K=${K} delayInst=${K * 100000} verdict=${verdict} inst=${inst} instAtUSBRSTprint~=${instAtUsbrst} pollBurn=${instAtUsbrst >= 0 ? inst - instAtUsbrst : '?'} GINTSTS@fail=${gsFail >= 0 ? hex(gsFail) : '-'} GINTSTS@end=${hex(gs)}`);
    emu.close();
}

for (const k of (process.argv.slice(2).map(Number).length ? process.argv.slice(2).map(Number) : [0, 60, 100, 130, 160]))
    await run(k);  // sequential: one active system per process
