// Tier-3 M0 proof: the bare-metal F042 CAN firmware (firmware/m0_can/,
// -mcpu=cortex-m0) boots under strictCm0 on the F0x2 map, stages a TX
// frame to completion (TXOK), and prints a host-injected frame.
// Exercises the paths Arduino boot cannot: strict-mode execution of a
// registered peripheral driver (bxCAN at 0x40006400 claimed via the
// plain "CAN" SVD name) + canInject delivery on an F0 map.
// Usage: node site/test_m0_can.mjs  (exit 0 = PASS)
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const svdXml = readFileSync(new URL('./vendor/stm32f0x2.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const firmware = new Uint8Array(readFileSync(new URL('../firmware/m0_can/m0_can.bin', import.meta.url)));

function fail(msg) { console.error('M0CAN FAIL: ' + msg); process.exit(1); }

(async () => {
    const emu = await createEmulator({
        firmware, bindings, svdXml, wasmInit: wasmBytes,
        flash_size: 0x8000, ram_size: 0x1800, strictCm0: true,
    });
    let uart = '';
    for (let i = 0; i < 400; i++) {
        emu.step(50000);
        uart += emu.drainUart().toString();
        if (uart.includes('TXOK')) break;
        if (emu.faultInfo()) fail('guest faulted: ' + JSON.stringify(emu.faultInfo()) + '\n' + uart);
    }
    if (!uart.includes('=== F042 CAN ===') || !uart.includes('CAN ready') || !uart.includes('TXOK')) {
        fail('firmware did not reach TXOK:\n' + uart);
    }
    const data = new Uint8Array([0x48, 0x45, 0x4C, 0x4C, 0x4F, 0x21, 0x21, 0x21]);
    emu.canInject(0x123, 8, data);
    for (let i = 0; i < 400; i++) {
        emu.step(50000);
        uart += emu.drainUart().toString();
        if (uart.includes('data=HELLO!!!')) break;
        if (emu.faultInfo()) fail('guest faulted: ' + JSON.stringify(emu.faultInfo()) + '\n' + uart);
    }
    const need = ['=== F042 CAN ===', 'CAN ready', 'TXOK', 'RX id=00000123 data=HELLO!!!'];
    const missing = need.filter((m) => !uart.includes(m));
    if (missing.length) fail('missing markers: ' + missing.join(', ') + '\n--- uart ---\n' + uart);
    if (emu.faultInfo()) fail('guest faulted at end: ' + JSON.stringify(emu.faultInfo()));
    console.log('M0CAN PASS');
    process.exit(0);
})().catch((e) => fail(e.stack || String(e)));
