// WB55 dual-core durable proof (CM4 + CM0+): polling guest pair
// firmware/wb55_dual_cm4 (CPU1 @0x08000000) + wb55_dual_cm0p
// (CPU2 @0x08080000, strict M0+). CM4 takes HSEM sem0 as COREID 0,
// releases, IPCC-CH1 pings CM0+; CM0+ increments the shared word
// 41->42, takes HSEM sem0 as COREID 1, replies on CH1; CM4 verifies
// every shared word and prints WB55 DUAL PASS. The JS side also
// asserts both cores actually executed (dualCore on, cpu2Pc inside
// the CM0+ image, shared-RAM words). Native IRQ-line coverage lives
// in dualcore_ipcc_sharedmem_roundtrip (cpu/tests.rs); this guest
// polls, so the harness runs with IRQ delivery off.
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const svdXml = readFileSync(new URL('./vendor/stm32wb55xx.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const fw = new Uint8Array(readFileSync(new URL('../firmware/wb55_dual_cm4/wb55_dual_cm4.bin', import.meta.url)));
const m0 = new Uint8Array(readFileSync(new URL('../firmware/wb55_dual_cm0p/wb55_dual_cm0p.bin', import.meta.url)));

const emu = await createEmulator({
    firmware: fw, bindings, svdXml, wasmInit: wasmBytes,
    flash_size: 0x100000, ram_size: 0x40000, uart_addr: 0x40013800,
    dualCore: true, m0Firmware: { bytes: m0, base: 0x08080000 },
});

let uart = '', done = false, fault = null;
for (let i = 0; i < 2000 && !done; i++) {
    emu.step(100000);
    uart += emu.drainUart().toString();
    if (uart.includes('WB55 DUAL PASS') || uart.includes('WB55 DUAL FAIL')) done = true;
    fault = emu.faultInfo();
    if (fault) break;
}
const r32 = (a) => emu.read32(a) >>> 0;
const checks = [
    ['dualCore effective', emu.dualCore === true],
    ['guest PASS marker', uart.includes('WB55 DUAL PASS')],
    ['no FAIL marker', !uart.includes('WB55 DUAL FAIL')],
    ['fault-free', !fault],
    ['SHARED 41->42', r32(0x20000100) === 42],
    ['CM0+ saw 41', r32(0x20000110) === 41],
    ['CM4 HSEM take locked', (r32(0x20000104) & 0x80000000) !== 0],
    ['CM0+ HSEM take locked|COREID1', ((r32(0x20000108) >>> 31) === 1 && ((r32(0x20000108) >> 8) & 0xF) === 1)],
    ['CM0+ DONE=1', r32(0x2000010c) === 1],
    ['cpu2 executing in image', (() => { const pc = emu.cpu2Pc() >>> 0; return pc >= 0x08080000 && pc < 0x08080000 + m0.length; })()],
];
let ok = true;
for (const [name, pass] of checks) {
    console.log(`${pass ? 'ok' : 'FAIL'} ${name}`);
    if (!pass) ok = false;
}
console.log(uart);
console.log(`cpu2Pc=0x${(emu.cpu2Pc() >>> 0).toString(16)} dualCore=${emu.dualCore}`);
if (fault) console.log('fault:', JSON.stringify(fault));
console.log(ok ? 'WB55 DUAL TEST PASS' : 'WB55 DUAL TEST FAIL');
emu.close();
process.exit(ok ? 0 : 1);
