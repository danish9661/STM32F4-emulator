// TF-M end-to-end (BL2 -> TF-M S -> NS Zephyr) on STM32U585AI.
// Durable form of .pw-scratch/tfm_e2e2/probe_tfm2.mjs (Arm A) +
// tfm_ns2 Arm S. Assets staged in firmware/tfm_u585/ (west sysbuild
// b_u585i_iot02a images incl. the DBGMCU SAU region, AGENTS §139):
//   tfm_merged.hex       internal flash placement (BL2/S/NS primaries)
//   tfm_s_signed.bin     secondary S slot (ext flash @0x0)
//   zephyr_ns_signed.bin secondary NS slot (ext flash @0x80000)
// Loader divergences (documented, silicon-faithful): flash array at
// the NS alias with the secure flash duplicated at 0x0C000000
// (extra_ram+extra_mem; the model has one flash window), entry
// vectors patched into firmware[0..8], secure VTOR poked after
// create (on-chip ROM bootloader does this), FLASH option-byte
// presets TF-M boards ship with. No ELF preload: guest startups
// copy their own .data from flash LMAs.
// Asserts: Arm A banner chain BL2 -> "Booting TF-M" -> NS
// "Booting Zephyr" -> TF-M IPC -> PSA random dump; Arm S quick
// direct entry to the same NS markers.
import { readFileSync } from 'fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const FW = new URL('../firmware/tfm_u585/', import.meta.url);
function mergedFlash() {
    const text = readFileSync(new URL('tfm_merged.hex', FW), 'utf8');
    const img = new Map(); let base = 0;
    for (const line of text.split(/\r?\n/)) {
        if (!line.startsWith(':')) continue;
        const n = parseInt(line.slice(1, 3), 16), a = parseInt(line.slice(3, 7), 16), t = parseInt(line.slice(7, 9), 16);
        if (t === 4) base = parseInt(line.slice(9, 13), 16) << 16;
        else if (t === 0) for (let i = 0; i < n; i++) img.set((base + a + i) - 0x0C000000, parseInt(line.slice(9 + i * 2, 11 + i * 2), 16));
    }
    const flash = new Uint8Array(0x200000), runs = [];
    let start = null, prev = null;
    for (const off of [...img.keys()].sort((a, b) => a - b)) {
        flash[off] = img.get(off);
        if (start === null) { start = off; prev = off; continue; }
        if (off === prev + 1) { prev = off; continue; }
        runs.push([start, prev - start + 1]); start = off; prev = off;
    }
    if (start !== null) runs.push([start, prev - start + 1]);
    return { flash, runs };
}
const wordAt = (f, off) => (f[off] | f[off + 1] << 8 | f[off + 2] << 16 | f[off + 3] << 24) >>> 0;

async function runArm(arm, maxSteps, doneMarkers) {
    const { flash, runs } = mergedFlash();
    const isS = arm === 'S';
    const vecOff = isS ? 0x60400 : 0x14000;
    const sp0 = wordAt(flash, vecOff), pc0 = wordAt(flash, vecOff + 4);
    const dv = new DataView(flash.buffer);
    dv.setUint32(0, sp0, true); dv.setUint32(4, pc0, true);
    const extra_mem = runs.map(([o, l]) => ({ addr: 0x0C000000 + o, data: flash.slice(o, o + l) }));
    const extS = new Uint8Array(readFileSync(new URL('tfm_s_signed.bin', FW)));
    const extNS = new Uint8Array(readFileSync(new URL('zephyr_ns_signed.bin', FW)));
    const ext = new Uint8Array(0x180000).fill(0xFF);
    ext.set(extS.slice(0, 0x80000), 0); ext.set(extNS, 0x80000);
    const svdXml = readFileSync(new URL('./vendor/stm32u585.svd', import.meta.url), 'utf8');
    const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
    const emu = await createEmulator({
        firmware: flash, bindings, svdXml, wasmInit: wasmBytes, svdFile: 'stm32u585.svd',
        flash_size: 0x200000, ram_size: 0xC0000, vector_table: 0x08000000,
        v8m: true, tz: true, enable_irqs: true, uart_addr: 0x40013800,
        extra_ram: [{ addr: 0x0C000000, size: 0x200000 }, { addr: 0x30000000, size: 0xC0000 }],
        extra_mem, ext_devices: { octospi: [{ peripheral: 'OCTOSPI2', data: ext }] },
    });
    emu.write32(0xE000ED08, isS ? 0x0C060400 : 0x0C014000); // secure VTOR
    emu.write32(0x40022040, 0x80600000); emu.write32(0x4002204C, 0x0C014000);
    emu.write32(0x40022050, 0x006F0000); emu.write32(0x40022060, 0x7F);
    emu.write32(0x40022054, 0x801A0000); emu.write32(0x40022058, 0x001B000A);
    let uart = '', total = 0, fault = null;
    for (let i = 0; i < maxSteps; i++) {
        const r = emu.step(200000); total += 200000;
        uart += emu.drainUart();
        fault = emu.faultInfo?.() || null;
        if (fault) break;
        if (doneMarkers.every((m) => uart.includes(m))) break;
        if (r?.stopped) break;
    }
    const ok = !fault && doneMarkers.every((m) => uart.includes(m));
    console.log(`ARM ${arm}: inst=${total} fault=${JSON.stringify(fault)} markers=${doneMarkers.map((m) => uart.includes(m) ? 'Y' : 'N').join('')}`);
    try { emu.close(); } catch {}
    return ok;
}

const NS_MARKERS = ['Booting TF-M', 'Secure image initializing', 'Booting Zephyr', 'TF-M IPC', 'Generating 256 bytes'];
const aOk = await runArm('A', 1500, ['Starting bootloader', ...NS_MARKERS]);
const sOk = await runArm('S', 200, NS_MARKERS);
console.log(aOk && sOk ? 'TF-M E2E PASS' : 'TF-M E2E FAIL');
process.exit(aOk && sOk ? 0 : 1);
