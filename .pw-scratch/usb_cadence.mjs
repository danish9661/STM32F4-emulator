// USB enumeration cadence trace (sub-agent B, fix/f4-usb-b).
// Drives firmware/usb_cdc_test through site/usbhost.js at several
// step/frame cadences and reports whether the guest's 3M-iteration
// USBRST/ENUMDNE poll loops survive until the host script fires
// usb_reset()/usb_enumerated(), plus the GINTSTS readback at the end
// (and again after 20 extra per-step frame calls, to show whether the
// ENUMDNE latch lands only after the guest already failed).
//
// Usage: node .pw-scratch/usb_cadence.mjs [mode ...]
// Modes: s20ps s100ps s100b16 s100b32 s100b128 fac100 fac20
// (s<step>ps = frame per step; s<step>b<N> = frame once per N steps;
//  fac<N> = facade STM32F4.create execute(N)+frame per call.)
import { readFileSync } from 'node:fs';
import * as bindings from '../site/vendor/stm32_periph_wasm.js';
import { createEmulator } from '../site/emulator.js';
import { createUsbHost } from '../site/usbhost.js';

const svdXml = readFileSync(new URL('../site/vendor/stm32f407.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('../site/vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const firmware = new Uint8Array(readFileSync(new URL('../firmware/usb_cdc_test/usb_cdc_test.bin', import.meta.url)));
const GINTSTS = 0x50000014;
const hex = (v) => '0x' + (v >>> 0).toString(16).toUpperCase().padStart(8, '0');

async function runDirect(stepN, burstN) {
    const emu = await createEmulator({ firmware, bindings, svdXml, wasmInit: wasmBytes, flash_size: 0x100000, ram_size: 0x20000 });
    const host = createUsbHost(bindings);
    let uart = '', inst = 0, steps = 0, verdict = 'TIMEOUT';
    const maxSteps = 60000;
    while (steps < maxSteps) {
        const r = emu.step(stepN); inst = r.instCount; steps++;
        const chunk = emu.drainUart();
        uart += typeof chunk === 'string' ? chunk : Buffer.from(chunk).toString();
        if (burstN === 1 || steps % burstN === 0) host.frame(uart);
        if (uart.includes('USB done')) { verdict = 'PASS'; break; }
        if (uart.includes('USB FAIL')) { verdict = 'FAIL:' + (uart.match(/USB FAIL (\S+)/) || [])[1]; break; }
    }
    const gsAtVerdict = bindings.periph_read(GINTSTS, 4) >>> 0;
    // Keep driving the host per-step for 20 steps: does ENUMDNE land late?
    if (verdict.startsWith('FAIL')) {
        for (let i = 0; i < 20; i++) { emu.step(stepN); const c = emu.drainUart(); uart += typeof c === 'string' ? c : Buffer.from(c).toString(); host.frame(uart); }
    }
    const gsLate = bindings.periph_read(GINTSTS, 4) >>> 0;
    const tail = uart.trim().split('\n').slice(-3).join(' | ');
    console.log(`MODE s${stepN}b${burstN} verdict=${verdict} steps=${steps} inst=${inst} GINTSTS@${verdict}=${hex(gsAtVerdict)} GINTSTS@late=${hex(gsLate)} tail="${tail}"`);
    emu.close();
}

async function runFacade(execN) {
    const { STM32F4 } = await import('../index.mjs');
    const mcu = await STM32F4.create({ firmware });
    const host = createUsbHost(mcu._bindings);
    let uart = '', inst = 0, calls = 0, verdict = 'TIMEOUT';
    mcu.usart1.onData = (bytes) => { uart += (typeof bytes === 'number') ? String.fromCharCode(bytes) : Buffer.from(bytes).toString(); };
    while (calls < 60000) {
        const r = mcu.execute(execN); inst = r.instCount; calls++;
        host.frame(uart);
        if (uart.includes('USB done')) { verdict = 'PASS'; break; }
        if (uart.includes('USB FAIL')) { verdict = 'FAIL:' + (uart.match(/USB FAIL (\S+)/) || [])[1]; break; }
    }
    const gs = mcu._bindings.periph_read(GINTSTS, 4) >>> 0;
    const tail = uart.trim().split('\n').slice(-3).join(' | ');
    console.log(`MODE fac${execN} verdict=${verdict} calls=${calls} inst=${inst} GINTSTS=${hex(gs)} tail="${tail}"`);
    mcu.close();
}

const modes = process.argv.slice(2).length ? process.argv.slice(2) : ['s20ps', 's100ps', 's100b16', 's100b32', 's100b128'];
for (const m of modes) {  // sequential: one active system per process
    if (m === 's20ps') await runDirect(20000, 1);
    else if (m === 's100ps') await runDirect(100000, 1);
    else if (m.startsWith('s100b')) await runDirect(100000, parseInt(m.slice(5)));
    else if (m.startsWith('fac')) await runFacade(parseInt(m.slice(3)));
    else console.log(`MODE ${m} UNKNOWN`);
}
