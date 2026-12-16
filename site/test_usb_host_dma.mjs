// End-to-end USB OTG FS *host* DMA test: the guest (usb_host_dma_test
// firmware, polling bare-metal host) programs FHMOD + GAHBCFG.DMAEN,
// resets the port, then arms a bulk-IN channel (ch0/EP1) and a bulk-OUT
// channel (ch2/EP1) with HDMA pointing at guest RAM buffers. THIS file
// plays the attached device through the model's usb_host_* exports
// (attach / in_data / take_out): IN bytes must land in guest RAM at
// HDMA, OUT bytes must be sourced from guest RAM at HDMA (AGENTS §257
// model, until now proven only by native pins — no guest exercised it).
// Usage: node site/test_usb_host_dma.mjs  (exit 0 = PASS)
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const svdFile = process.argv[3] || 'stm32f407';
const svdXml = readFileSync(new URL(`./vendor/${svdFile}.svd`, import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const firmware = new Uint8Array(readFileSync(new URL(process.argv[2] || '../firmware/usb_host_dma_test/usb_host_dma_test.bin', import.meta.url)));

function fail(msg) { console.error('USB HOST DMA FAIL: ' + msg); process.exit(1); }
const eq = (a, b, what) => {
    const x = Array.from(a), y = Array.from(b);
    if (x.length !== y.length || x.some((v, i) => v !== y[i]))
        fail(`${what}: got [${x}] want [${y}]`);
};

const IN_PAYLOAD = [...'BulkInData-12345'].map((c) => c.charCodeAt(0)); // 16 bytes, EP1-IN
const OUT_PAYLOAD = [...'DMA-OUT!'].map((c) => c.charCodeAt(0));          // 8 bytes, EP1-OUT

(async () => {
    const emu = await createEmulator({ firmware, bindings, svdXml, wasmInit: wasmBytes,
        flash_size: 0x100000, ram_size: 0x20000 });
    let uart = '';
    const step = (n = 20000) => { emu.step(n); uart += emu.drainUart().toString(); };
    const waitFor = (marker, budget = 400) => {
        for (let i = 0; i < budget && !uart.includes(marker); i++) {
            if (uart.includes('HOST FAIL'))
                fail(`guest reported FAIL while waiting for ${JSON.stringify(marker)}\n--- uart ---\n${uart}`);
            step();
        }
        if (!uart.includes(marker)) fail(`timeout waiting for ${JSON.stringify(marker)}\n--- uart ---\n${uart}`);
    };
    const peekBytes = (addr, len) => {
        const out = [];
        for (let i = 0; i < len; i += 4) {
            const w = emu.read32(addr + i) >>> 0;
            for (let b = 0; b < 4 && i + b < len; b++) out.push((w >> (8 * b)) & 0xFF);
        }
        return out;
    };

    // Cable: attach an FS device before the guest drives port reset
    // (the port enables only when PRTCONN is already set at reset end).
    bindings.usb_host_attach(1);

    waitFor('HOST PORT EN');
    waitFor('HOST IN ARMED');
    // Device answers the bulk-IN token on EP1 (0x81) with 16 bytes.
    bindings.usb_host_in_data(0x81, Uint8Array.from(IN_PAYLOAD));
    waitFor('HOST IN PASS');

    // Guest-RAM verdict: bytes landed at HDMA (in_buf), guard intact.
    const mIn = uart.match(/INBUF=([0-9A-F]{8})/);
    if (!mIn) fail(`no INBUF marker\n--- uart ---\n${uart}`);
    const inBuf = parseInt(mIn[1], 16);
    eq(peekBytes(inBuf, 16), IN_PAYLOAD, 'IN bytes in guest RAM at HDMA');
    if (peekBytes(inBuf + 16, 1)[0] !== 0xEE) fail('IN guard byte past HDMA window clobbered');

    waitFor('HOST OUT ARMED');
    // Let the guest run a few chunks so the OUT DMA pre-stage job
    // (RAM -> channel queue) drains, then play the device taking OUT.
    for (let i = 0; i < 5; i++) step();
    const out = bindings.usb_host_take_out(0x01);
    eq(out, OUT_PAYLOAD, 'OUT bytes sourced from guest RAM');
    waitFor('HOST DMA PASS');

    const need = ['=== USB HOST DMA Test ===', 'HOST INIT', 'HOST PORT EN',
        'HOST IN ARMED', 'HOST IN PASS', 'HOST OUT ARMED', 'HOST OUT PASS', 'HOST DMA PASS'];
    const missing = need.filter((m) => !uart.includes(m));
    if (missing.length) fail('missing markers: ' + missing.join(', ') + '\n--- uart ---\n' + uart);
    if (uart.includes('HOST FAIL')) fail('firmware reported FAIL\n--- uart ---\n' + uart);
    console.log('USB HOST DMA PASS');
    emu.close();
    process.exit(0);
})().catch((e) => fail(e.stack || String(e)));
