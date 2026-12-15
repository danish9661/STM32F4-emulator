// F0 USB synthetic proof (durable): bare-metal RM0091 polling CDC
// firmware (firmware/f0usb_synthetic/, M0) enumerates via usbwb_*
// on the stm32f0x2 map — PMA@0x40006000, FRES/RESET, BTABLE, EPR
// toggle semantics, SETUP override, DADDR, bulk DTOG/CTR, ZLP.
// Synthetic proof of the §124 census (no bootable third-party
// F072 USB firmware exists upstream: DFU 404s, F091RC is
// UART-only). CPU-side its own lines below; exit 0 = PASS.
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';
const img = new Uint8Array(readFileSync(new URL('../firmware/f0usb_synthetic/f0usb.bin', import.meta.url)));
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const svdXml = readFileSync(new URL('./vendor/stm32f0x2.svd', import.meta.url), 'utf8');
const emu = await createEmulator({
  firmware: img, bindings, svdXml, svdFile: 'stm32f0x2.svd', wasmInit: wasmBytes,
  flash_size: 0x20000, ram_size: 0x4000,
  enable_irqs: true, tb: false, strictCm0: true,
});
const R = (a) => emu.read32(a) >>> 0;
const USB = 0x40005C00;
const PC = (a) => (R(a) & 0xFFFF).toString(16);
console.log(`PMA@0x40006000 readback: ${(() => { emu.write32(0x40006000, 0xBEEF); return (R(0x40006000) & 0xFFFF).toString(16); })()}`);
const STEP = 200, MAXSTEPS = 600000;
const results = {};
let epText = '', uartText = '', cfgTotal = 0;
const QUEUE = [
  { s: [0x80, 6, 0x00, 0x01, 0, 0, 64, 0], tag: 'devdesc' },
  { s: [0x80, 6, 0x00, 0x02, 0, 0, 9, 0], tag: 'cfg9' },
  { dynamic: 'cfgFull' },
  { s: [0x80, 6, 0x00, 0x03, 0, 0, 0xFF, 0], tag: 'str0' },
  { s: [0x00, 5, 5, 0, 0, 0, 0, 0], tag: 'setaddr', nodata: true },
  { s: [0x80, 6, 0x01, 0x03, 0x09, 0x04, 0xFF, 0], tag: 'str1' },
  { s: [0x80, 6, 0x02, 0x03, 0x09, 0x04, 0xFF, 0], tag: 'str2' },
  { s: [0x00, 9, 1, 0, 0, 0, 0, 0], tag: 'setconf', nodata: true },
  { s: [0x21, 0x22, 0x03, 0x00, 1, 0, 0, 0], tag: 'lineState', nodata: true },
  { s: [0x21, 0x20, 0, 0, 1, 0, 7, 0], tag: 'lineCoding', outdata: [0x00, 0xC2, 0x01, 0x00, 0x00, 0x00, 0x08] },
  { s: [0xA1, 0x21, 0, 0, 1, 0, 7, 0], tag: 'getLineCoding' },
];
let ep0Acc = [], ep0Took = false;
function drainAll() {
  for (let ep = 0; ep < 8; ep++) {
    for (;;) {
      let st = 0; try { st = bindings.usbwb_in_status(ep); } catch { break; }
      if (st !== 1) break;
      const b = Uint8Array.from(bindings.usbwb_take_in(ep) || []);
      if (ep === 0) { ep0Acc.push(...b); ep0Took = true; }
      else { epText += new TextDecoder().decode(b); if (b.length) console.log(`[ep${ep} in ${b.length}B] ${JSON.stringify(new TextDecoder().decode(b))}`); }
    }
  }
}
function armedOutEps() {
  const out = [];
  for (let ep = 1; ep < 8; ep++) { const epr = R(USB + ep * 4) & 0xFFFF; if (((epr >> 12) & 3) === 3) out.push(ep); }
  return out;
}
let phase = 'boot', enumIdx = 0, enumState = 'settle0', stateSteps = 0;
let curWLen = 0, fault = null, echoSentAt = -1;
const t0 = Date.now();
let step = 0;
for (; step < MAXSTEPS; step++) {
  const r = emu.step(STEP);
  drainAll();
  try { const u = emu.drainUart(); if (u?.length) { const t = (typeof u === 'string') ? u : new TextDecoder().decode(u); uartText += t; process.stdout.write(`[uart] ${JSON.stringify(t)}`); } } catch (e) { console.log('[uart-drain-err]', e.message); }
  fault = emu.faultInfo(); if (fault || r.stopped) break;
  if (phase === 'boot') {
    if (uartText.includes('F0USB init done')) {
      console.log(`[boot] init done @${step} pc=${(r.pc>>>0).toString(16)} CNTR=${PC(USB+0x40)} ISTR=${PC(USB+0x44)} EPR0=${PC(USB)}`);
      bindings.usbwb_reset();
      phase = 'resetsettle'; stateSteps = 0;
    } else if (step > 100000) { console.log('[boot] TIMEOUT waiting init'); break; }
  } else if (phase === 'resetsettle') {
    if (++stateSteps >= 100) {
      bindings.usbwb_enumerated();
      console.log(`[reset] after bus reset: ISTR=${PC(USB+0x44)} (guest should have cleared RESET, uart=${JSON.stringify(uartText.slice(-80))})`);
      phase = 'enum'; enumState = 'settle0'; stateSteps = 0;
    }
  } else if (phase === 'enum') {
    let q = QUEUE[enumIdx];
    if (q?.dynamic === 'cfgFull') {
      if (!cfgTotal) { stateSteps++; continue; }
      q = { s: [0x80, 6, 0x00, 0x02, 0, 0, cfgTotal & 0xff, cfgTotal >> 8], tag: 'cfgFull' };
    }
    if (!q) { phase = 'echo'; console.log('[echo] armed OUT eps:', armedOutEps(), 'EPRs:', [0,1,2].map(e => PC(USB+e*4)).join(' ')); continue; }
    stateSteps++;
    if (enumState === 'settle0') {
      if (stateSteps >= 250) { enumState = 'setup'; stateSteps = 0; }
    } else if (enumState === 'setup') {
      bindings.usbwb_inject_setup(Uint8Array.from(q.s));
      ep0Acc = []; ep0Took = false; curWLen = q.s[6] | (q.s[7] << 8);
      enumState = q.outdata ? 'outdata' : 'waitin'; stateSteps = 0;
    } else if (enumState === 'outdata') {
      if (stateSteps >= 30) { bindings.usbwb_inject_out(0, Uint8Array.from(q.outdata)); enumState = 'waitin'; stateSteps = 0; }
    } else if (enumState === 'waitin') {
      if (!q.nodata && !q.outdata && ep0Acc.length >= curWLen && curWLen > 0) {
        if (q.tag === 'cfg9' && ep0Acc.length >= 4) cfgTotal = ep0Acc[2] | (ep0Acc[3] << 8);
        results[q.tag] = Buffer.from(ep0Acc).toString('hex');
        bindings.usbwb_inject_out(0, new Uint8Array(0));
        enumIdx++; enumState = 'settle'; stateSteps = 0;
      }
      const st = bindings.usbwb_in_status(0);
      if ((q.nodata || q.outdata) && ep0Took) {
        results[q.tag] = 'OK'; enumIdx++; enumState = 'setup'; stateSteps = 0;
      } else if (st === 2 && stateSteps > 2000) {
        results[q.tag] = 'STALL'; enumIdx++; enumState = 'setup'; stateSteps = 0;
      } else if (st === 1) {
        if (q.tag === 'cfg9' && ep0Acc.length >= 4) cfgTotal = ep0Acc[2] | (ep0Acc[3] << 8);
        // in_status==1 here means drainAll already took the blob into ep0Acc;
        // completion: nodata/outdata OK immediately; reads: short packet (<64)
        // orAcc>=wLength completes (PYB pattern).
        const lastLen = ep0Acc._lastLen;
        if (q.nodata || q.outdata) {
          results[q.tag] = 'OK'; enumIdx++; enumState = 'setup'; stateSteps = 0;
        } else if (ep0Acc.length >= curWLen || (ep0Acc.length > 0 && st === 1 && bindings.usbwb_in_status(0) === 0)) {
          results[q.tag] = Buffer.from(ep0Acc).toString('hex');
          bindings.usbwb_inject_out(0, new Uint8Array(0));
          enumIdx++; enumState = 'settle'; stateSteps = 0;
        }
      } else if (stateSteps > 12000) {
        results[q.tag] = 'TIMEOUT';
        console.log(`[enum] TIMEOUT ${q.tag} ISTR=${PC(USB+0x44)} EPR0=${PC(USB)} acc=${ep0Acc.length}B pc=${(r.pc>>>0).toString(16)}`);
        enumIdx++; enumState = 'setup'; stateSteps = 0;
      }
      // short-packet completion check (blob drained, guest back to STATUS_WAIT):
      if (enumState === 'waitin' && !q.nodata && !q.outdata && ep0Acc.length > 0 && ep0Acc.length < curWLen && stateSteps > 60) {
        // guest sent a short final packet: if no IN pending for a while, accept
        if (bindings.usbwb_in_status(0) === 0) {
          results[q.tag] = Buffer.from(ep0Acc).toString('hex');
          bindings.usbwb_inject_out(0, new Uint8Array(0));
          enumIdx++; enumState = 'settle'; stateSteps = 0;
        }
      }
    } else if (enumState === 'settle') {
      if (stateSteps >= 8) { enumState = 'setup'; stateSteps = 0; }
    }
  } else if (phase === 'echo') {
    if (echoSentAt < 0 || (step - echoSentAt) > 8000) {
      const eps = armedOutEps();
      for (const ep of eps) { try { bindings.usbwb_inject_out(ep, Uint8Array.from([...'hello-f0usb\r'].map(c => c.charCodeAt(0)))); } catch {} }
      if (eps.length) echoSentAt = step;
    }
    if (epText.includes('hello-f0usb')) break;
  }
}
const dev = Buffer.from(results.devdesc || '', 'hex');
const checks = [
  ['no fault', !fault],
  ['boot+init uart', uartText.includes('F0USB init done')],
  ['bus reset seen', uartText.includes('F0USB reset')],
  ['devdesc 18B VID0483:5740', dev.length === 18 && dev[8] === 0x83 && dev[9] === 0x04 && dev[10] === 0x40 && dev[11] === 0x57],
  ['cfg9 total=32', cfgTotal === 32],
  ['setaddr ok', results.setaddr === 'OK'],
  ['setconf ok', results.setconf === 'OK'],
  ['lineCoding ok', results.lineCoding === 'OK'],
  ['bulk echo', epText.includes('hello-f0usb')],
];
let ok = true;
for (const [name, pass] of checks) { console.log(`${pass ? 'PASS' : 'FAIL'} ${name}`); if (!pass) ok = false; }
console.log(`F0USB-SYNTH ${ok ? 'PASS' : 'FAIL'} steps=${step} wall=${Date.now()-t0}ms phase=${phase}`);
console.log(`results=${JSON.stringify(results)}`);
console.log(`EP text: ${JSON.stringify(epText.slice(-200))} UART: ${JSON.stringify(uartText.slice(-200))}`);
try { emu.close(); } catch {}
process.exit(ok ? 0 : 1);
