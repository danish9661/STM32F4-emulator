// Wave-3 F072 proof: the bare-metal M0 CAN firmware
// (firmware/m0_can/, -mcpu=cortex-m0) boots under strictCm0 on the
// F0x2 map at F072RB sizes (128K flash / 16K RAM, vs the F042-sized
// 32K/6K in test_m0_can.mjs), stages a TX frame to completion
// (TXOK), and prints a host-injected frame. F072 shares the F0x2
// silicon map with F042; this cell proves the loopback path at the
// F072 chip's own sizes/board record.
// Usage: node site/test_f072_can.mjs  (exit 0 = PASS)
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const svdXml = readFileSync(new URL('./vendor/stm32f0x2.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const firmware = new Uint8Array(readFileSync(new URL('../firmware/m0_can/m0_can.bin', import.meta.url)));

function fail(msg) { console.error('F072CAN FAIL: ' + msg); process.exit(1); }

(async () => {
    const emu = await createEmulator({
        firmware, bindings, svdXml, wasmInit: wasmBytes,
        flash_size: 0x20000, ram_size: 0x4000, strictCm0: true,
    });
    let uart = '';
    for (let i = 0; i < 400; i++) {
        emu.step(50000);
        uart += emu.drainUart().toString();
        if (uart.includes('TXOK')) break;
        if (emu.faultInfo()) fail('guest faulted: ' + JSON.stringify(emu.faultInfo()) + '\n' + uart);
    }
    if (!uart.includes('CAN ready') || !uart.includes('TXOK')) {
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
    const need = ['CAN ready', 'TXOK', 'RX id=00000123 data=HELLO!!!'];
    const missing = need.filter((m) => !uart.includes(m));
    if (missing.length) fail('missing markers: ' + missing.join(', ') + '\n--- uart ---\n' + uart);
    if (emu.faultInfo()) fail('guest faulted at end: ' + JSON.stringify(emu.faultInfo()));
    console.log('F072CAN PASS');
    process.exit(0);
})().catch((e) => fail(e.stack || String(e)));
