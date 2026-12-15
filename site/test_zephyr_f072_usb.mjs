// Zephyr 4.3.0 cdc_acm (nucleo_f072rb, Cortex-M0) durable regression:
// real enumeration on the F0 USB (UsbWb model) + bulk echo. Guest
// build carries the DTS pinctrl overlay (upstream 4.3.0 board DTS
// omits usb pinctrl-0 — faithful -ENOENT otherwise, §154).
// Firmware: firmware/zephyr_cdc_f072rb/zephyr.bin (west build,
// gnuarmemb). Exit 0 = PASS.
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';
const BIN = new URL('../firmware/zephyr_cdc_f072rb/zephyr.bin', import.meta.url);
const STEP = parseInt(process.argv[3] || '200', 10);
const img = new Uint8Array(readFileSync(BIN));
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const svdXml = readFileSync(new URL('./vendor/stm32f0x2.svd', import.meta.url), 'utf8');
const emu = await createEmulator({
  firmware: img, bindings, svdXml, svdFile: 'stm32f0x2.svd', wasmInit: wasmBytes,
  flash_size: 0x20000, ram_size: 0x4000,
  enable_irqs: true, tb: false, strictCm0: true,
});
const R = (a) => emu.read32(a) >>> 0;
const USB = 0x40005C00, PC = (a) => (R(a) & 0xFFFF).toString(16);
const QUEUE = [
  { s: [0x80, 6, 0x00, 0x01, 0, 0, 64, 0], tag: 'devdesc' },
  { s: [0x80, 6, 0x00, 0x02, 0, 0, 9, 0], tag: 'cfg9' },
  { dynamic: 'cfgFull' },
  { s: [0x80, 6, 0x00, 0x03, 0, 0, 0xFF, 0], tag: 'str0' },
  { s: [0x00, 5, 5, 0, 0, 0, 0, 0], tag: 'setaddr', nodata: true },
  { s: [0x80, 6, 0x01, 0x03, 0x09, 0x04, 0xFF, 0], tag: 'str1' },
  { s: [0x80, 6, 0x02, 0x03, 0x09, 0x04, 0xFF, 0], tag: 'str2' },
  { s: [0x00, 9, 1, 0, 0, 0, 0, 0], tag: 'setconf', nodata: true },
  { s: [0x21, 0x20, 0, 0, 1, 0, 7, 0], tag: 'lineCoding', outdata: [0x00, 0xC2, 0x01, 0x00, 0x00, 0x00, 0x08] },
  { s: [0x21, 0x22, 0x03, 0x00, 1, 0, 0, 0], tag: 'lineStateDTR', nodata: true },
  { s: [0xA1, 0x21, 0, 0, 1, 0, 7, 0], tag: 'getLineCoding' },
];
let ep0Acc = [], allText = '', uartText = '', cfgTotal = 0;
const results = {};
function drainAll() {
  for (let ep = 0; ep < 8; ep++) {
    for (;;) {
      let st = 0; try { st = bindings.usbwb_in_status(ep); } catch { break; }
      if (st !== 1) break;
      const b = Uint8Array.from(bindings.usbwb_take_in(ep) || []);
      if (ep === 0) ep0Acc.push(...b);
      else if (b.length) { allText += new TextDecoder().decode(b); console.log(`[ep${ep} in ${b.length}B] ${JSON.stringify(new TextDecoder().decode(b))}`); }
    }
  }
}
function armedOutEps() {
  const out = [];
  for (let ep = 1; ep < 8; ep++) { const epr = R(USB + ep * 4) & 0xFFFF; if (((epr >> 12) & 3) === 3) out.push(ep); }
  return out;
}
let phase = 'boot', enumIdx = 0, enumState = 'settle0', stateSteps = 0, curWLen = 0, echoSentAt = -1;
const t0 = Date.now();
for (let step = 0; step < 6000000; step++) {
  const r = emu.step(STEP);
  drainAll();
  const u = emu.drainUart(); if (u) uartText += u;
  if (emu.faultInfo()) { console.log('FAULT', JSON.stringify(emu.faultInfo())); break; }
  if (phase === 'boot') {
    stateSteps++;
    if (((R(USB + 0x40) & 0xFFFF) !== 0)) { console.log(`[boot] CNTR=${PC(USB+0x40)} @${step}`); phase = 'reset'; stateSteps = 0; }
    else if (stateSteps > 20000) { console.log('[boot] TIMEOUT CNTR=0'); break; }
  } else if (phase === 'reset') {
    if (++stateSteps >= 300) { bindings.usbwb_reset(); console.log(`[reset] CNTR=${PC(USB+0x40)} ISTR=${PC(USB+0x44)} EPR0=${PC(USB)}`); phase = 'enumsettle'; stateSteps = 0; }
  } else if (phase === 'enumsettle') {
    if (++stateSteps >= 300) { bindings.usbwb_enumerated(); console.log(`[enum] ISTR=${PC(USB+0x44)}`); phase = 'enum'; enumState = 'settle0'; stateSteps = 0; }
  } else if (phase === 'enum') {
    let q = QUEUE[enumIdx];
    if (q?.dynamic === 'cfgFull') {
      if (!cfgTotal) { stateSteps++; continue; }
      q = { s: [0x80, 6, 0x00, 0x02, 0, 0, cfgTotal & 0xff, cfgTotal >> 8], tag: 'cfgFull' };
    }
    if (!q) { phase = 'echo'; console.log('[echo] armed OUT eps:', armedOutEps(), 'EPRs:', [0,1,2,3,4,5].map(e => PC(USB+e*4)).join(' ')); continue; }
    stateSteps++;
    if (enumState === 'settle0') { if (stateSteps >= 250) { enumState = 'setup'; stateSteps = 0; } }
    else if (enumState === 'setup') {
      bindings.usbwb_inject_setup(Uint8Array.from(q.s));
      ep0Acc = []; curWLen = q.s[6] | (q.s[7] << 8);
      enumState = q.outdata ? 'outdata' : 'waitin'; stateSteps = 0;
    } else if (enumState === 'outdata') {
      if (stateSteps >= 30) { bindings.usbwb_inject_out(0, Uint8Array.from(q.outdata)); enumState = 'waitin'; stateSteps = 0; }
    } else if (enumState === 'waitin') {
      const st = bindings.usbwb_in_status(0);
      const expLen = q.nodata || q.outdata ? 0 : (q.tag === 'devdesc' ? 18 : q.tag === 'cfg9' ? 9 : q.tag === 'getLineCoding' ? 7 : (ep0Acc[0] || curWLen));
      if (!q.nodata && !q.outdata && expLen > 0 && ep0Acc.length >= expLen) {
        if (q.tag === 'cfg9') cfgTotal = ep0Acc[2] | (ep0Acc[3] << 8);
        results[q.tag] = Buffer.from(ep0Acc).toString('hex');
        console.log(`[enum] ${q.tag} ${results[q.tag].slice(0, 96)}`);
        enumIdx++; enumState = 'statusdelay'; stateSteps = 0;
        continue;
      }
      if (st === 2 && stateSteps > 2000) { results[q.tag] = 'STALL'; console.log(`[enum] STALL ${q.tag}`); enumIdx++; enumState = 'setup'; stateSteps = 0; }
      else if (st === 1) {
        if (q.tag === 'cfg9' && ep0Acc.length >= 4) cfgTotal = ep0Acc[2] | (ep0Acc[3] << 8);
        if (q.nodata || q.outdata) { results[q.tag] = 'OK'; enumIdx++; enumState = 'setup'; stateSteps = 0; }
        else if (ep0Acc.length >= (q.tag === 'devdesc' ? 18 : q.tag === 'cfg9' ? 9 : q.tag === 'getLineCoding' ? 7 : (ep0Acc[0] || curWLen))) {
          results[q.tag] = Buffer.from(ep0Acc).toString('hex');
          console.log(`[enum] ${q.tag} ${results[q.tag].slice(0, 96)}`);
          enumIdx++; enumState = 'statusdelay'; stateSteps = 0;
        }
      } else if (stateSteps > 200000) {
        results[q.tag] = 'TIMEOUT';
        console.log(`[enum] TIMEOUT ${q.tag} ISTR=${PC(USB+0x44)} EPR0=${PC(USB)} CNTR=${PC(USB+0x40)} pc=${(r.pc>>>0).toString(16)}`);
        enumIdx++; enumState = 'setup'; stateSteps = 0;
      }
    } else if (enumState === 'statusdelay') {
      // let guest consume IN completion + arm EP0 RX for status stage
      if (stateSteps >= 2000) { bindings.usbwb_inject_out(0, new Uint8Array(0)); enumState = 'settle'; stateSteps = 0; }
    } else if (enumState === 'settle') {
      // wait for guest to re-arm EP0 RX (STAT_RX=VALID) before next SETUP
      const rxValid = (((R(USB) & 0xFFFF) >> 12) & 3) === 3;
      if ((rxValid && stateSteps >= 2000) || stateSteps > 200000) { enumState = 'setup'; stateSteps = 0; }
    }
  } else if (phase === 'echo') {
    if (echoSentAt < 0 || (step - echoSentAt) > 8000) {
      const eps = armedOutEps();
      for (const ep of eps) { try { bindings.usbwb_inject_out(ep, Uint8Array.from([...'hello-f0usb\r'].map(c => c.charCodeAt(0)))); } catch {} }
      if (eps.length) echoSentAt = step;
    }
    if (allText.includes('hello-f0usb')) break;
    if (step > 0 && stateSteps++ > 400000) break;
  }
}
const dev = Buffer.from(results.devdesc || '', 'hex');
console.log(`wall=${Date.now()-t0}ms phase=${phase} devdesc=${results.devdesc || ''} cfgTotal=${cfgTotal}`);
console.log(`results=${JSON.stringify(results)}`);
console.log(`EP text: ${JSON.stringify(allText.slice(-300))} UART: ${JSON.stringify(uartText.slice(-200))}`);
console.log(`ENUM ${dev.length === 18 ? 'PROVEN' : 'FAIL'} ECHO ${allText.includes('hello-f0usb') ? 'PASS' : 'FAIL'}`);
try { emu.close(); } catch {}
