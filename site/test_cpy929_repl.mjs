// CircuitPython 9.2.9 (pyboard_v11, STM32F405) full USB enumeration +
// CDC REPL regression — the older TinyUSB dwc2 generation. Pins the
// TXFE EPENA gate (usb.rs txfe_requires_epena): 9.2.9 returned nine
// zero bytes for cfg9 (spurious TXFE push while EP0 disarmed staged
// zeros that the next arming transmitted). Same assertions as the
// 11.0.0 durable test below it in spirit.
// CircuitPython 11.0.0 (pyboard_v11, STM32F405) full USB enumeration +
// CDC REPL regression: boots the real firmware, plays a real USB host
// enumeration (reset -> descriptors -> address -> configuration -> CDC
// line coding/state on both interfaces), then evaluates print(1+2)
// over EP2 CDC. Covers the GHWCFG2 NUM_IN_EPS fix (dwc2 binds its
// endpoint loops by it; EP>=1 transfers stalled at 0), CMOD polarity,
// GRXSTSP PKTSTS layout and the deferred-STUP/IN completion paths.
// Firmware: firmware/circuitpython_pyboard/ (CircuitPython MIT).
import { readFileSync, writeSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const firmware = new Uint8Array(readFileSync(new URL('../firmware/circuitpython_pyboard/pyboard_v11-9.2.9.bin', import.meta.url)));
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const svdXml = readFileSync(new URL('./vendor/stm32f407.svd', import.meta.url), 'utf8');
const emu = await createEmulator({
  firmware, bindings, svdXml, svdFile: 'stm32f407.svd', wasmInit: wasmBytes,
  flash_size: 0x100000, ram_size: 0x20000, extra_ram: [{ addr: 0x10000000, size: 0x10000 }],
  enable_irqs: true, tb: false,
});
const R = (a) => emu.read32(a) >>> 0;
const STEP = 200, MAXSTEPS = 400000;
const results = {};
let ep2text = '', cfgTotal = 0;
const QUEUE = [
  { s: [0x80, 6, 0x00, 0x01, 0, 0, 64, 0], tag: 'devdesc' },
  { s: [0x80, 6, 0x00, 0x02, 0, 0, 9, 0], tag: 'cfg9' },
  { dynamic: 'cfgFull' },
  { s: [0x80, 6, 0x00, 0x03, 0, 0, 0xFF, 0], tag: 'str0' },
  { s: [0x00, 5, 5, 0, 0, 0, 0, 0], tag: 'setaddr', nodata: true },
  { s: [0x80, 6, 0x01, 0x03, 0x09, 0x04, 0xFF, 0], tag: 'str1' },
  { s: [0x80, 6, 0x02, 0x03, 0x09, 0x04, 0xFF, 0], tag: 'str2' },
  { s: [0x80, 6, 0x03, 0x03, 0x09, 0x04, 0xFF, 0], tag: 'str3' },
  { s: [0x00, 9, 1, 0, 0, 0, 0, 0], tag: 'setconf', nodata: true },
  { s: [0x21, 0x22, 0x03, 0x00, 0, 0, 0, 0], tag: 'lineState0', nodata: true },
  { s: [0x21, 0x20, 0, 0, 0, 0, 7, 0], tag: 'lineCoding0', outdata: [0x00, 0xC2, 0x01, 0x00, 0x00, 0x00, 0x08] },
  { s: [0xA1, 0x21, 0, 0, 0, 0, 7, 0], tag: 'getLineCoding0' },
  { s: [0x21, 0x22, 0x03, 0x00, 1, 0, 0, 0], tag: 'lineState1', nodata: true },
  { s: [0x21, 0x20, 0, 0, 1, 0, 7, 0], tag: 'lineCoding1', outdata: [0x00, 0xC2, 0x01, 0x00, 0x00, 0x00, 0x08] },
  { s: [0xA1, 0x21, 0, 0, 1, 0, 7, 0], tag: 'getLineCoding1' },
];
const drainEp2 = () => {
  for (;;) {
    let st = 0; try { st = bindings.usb_in_status(2); } catch { break; }
    if (st !== 1) break;
    const b = Uint8Array.from(bindings.usb_take_in(2) || []);
    ep2text += new TextDecoder().decode(b);
  }
};
let phase = 'boot', enumIdx = 0, enumState = 'settle0', stateSteps = 0;
let ep0Acc = [], curWLen = 0, fault = null;
const t0 = Date.now();
let step = 0, evalSentAt = -1;
for (; step < MAXSTEPS; step++) {
  const r = emu.step(STEP);
  drainEp2();
  fault = emu.faultInfo();
  if (fault || r.stopped) break;
  if (phase === 'boot') {
    const usbCoreOn = (R(0x50000008) & 1) !== 0 && R(0x50000018) !== 0;
    if (usbCoreOn) {
      writeSync(1, `CPY usb core on step=${step}\n`);
      bindings.usb_reset();
      phase = 'reset'; stateSteps = 0;
    }
  } else if (phase === 'reset') {
    if (++stateSteps >= 300) {
      bindings.usb_enumerated();
      phase = 'enum'; enumState = 'settle0'; stateSteps = 0;
    }
  } else if (phase === 'enum') {
    let q = QUEUE[enumIdx];
    if (q?.dynamic === 'cfgFull') {
      if (!cfgTotal) { stateSteps++; continue; }
      q = { s: [0x80, 6, 0x00, 0x02, 0, 0, cfgTotal & 0xff, cfgTotal >> 8], tag: 'cfgFull' };
    }
    if (!q) { phase = 'repl'; writeSync(1, `CPY enumeration done step=${step}\n`); continue; }
    stateSteps++;
    if (enumState === 'settle0') {
      if (stateSteps >= 250) { enumState = 'setup'; stateSteps = 0; }
    } else if (enumState === 'setup') {
      bindings.usb_inject_setup(Uint8Array.from(q.s));
      ep0Acc = []; curWLen = q.s[6] | (q.s[7] << 8);
      enumState = q.outdata ? 'outdata' : 'waitin'; stateSteps = 0;
    } else if (enumState === 'outdata') {
      if (stateSteps >= 30) {
        bindings.usb_inject_out(0, Uint8Array.from(q.outdata));
        enumState = 'waitin'; stateSteps = 0;
      }
    } else if (enumState === 'waitin') {
      const st = bindings.usb_in_status(0);
      if (st === 2 && stateSteps > 2000) {
        results[q.tag] = 'STALL';
        enumIdx++; enumState = 'setup'; stateSteps = 0;
      } else if (st === 2) {
        // stale stall from previous request: keep waiting briefly
      } else if (st === 1) {
        const b = Uint8Array.from(bindings.usb_take_in(0) || []);
        ep0Acc.push(...b);
        if (q.tag === 'cfg9' && ep0Acc.length >= 4) cfgTotal = ep0Acc[2] | (ep0Acc[3] << 8);
        const shortPkt = b.length < 64;
        const enough = ep0Acc.length >= curWLen;
        if (q.nodata || q.outdata) {
          results[q.tag] = 'OK';
          enumIdx++; enumState = 'setup'; stateSteps = 0;
        } else if (shortPkt || enough) {
          results[q.tag] = Buffer.from(ep0Acc).toString('hex');
          if (!q.nodata && !q.outdata) bindings.usb_inject_out(0, new Uint8Array(0)); // status stage
          enumIdx++; enumState = 'settle'; stateSteps = 0;
        }
      } else if (stateSteps > 6000) {
        results[q.tag] = 'TIMEOUT';
        enumIdx++; enumState = 'setup'; stateSteps = 0;
      }
    } else if (enumState === 'settle') {
      if (stateSteps >= 8) { enumState = 'setup'; stateSteps = 0; }
    }
  } else if (phase === 'repl') {
    // Banner flush is write-triggered: send the eval, re-send periodically
    // until banner+answer accumulate (guest echoes, then answers).
    if (evalSentAt < 0 || (step - evalSentAt) > 5000) {
      try { bindings.usb_inject_out(2, Uint8Array.from([...'print(1+2)\r'].map(c => c.charCodeAt(0)))); } catch {}
      evalSentAt = step;
    }
    if (ep2text.includes('CircuitPython') && /(^|\n)3\r\n/.test(ep2text)) break;
  }
}
try { emu.close(); } catch {}
const dev = Buffer.from(results.devdesc || '', 'hex');
const checks = [
  ['no fault', !fault],
  ['devdesc 18B', dev.length === 18],
  ['cfg9 total', cfgTotal > 9],
  ['setconf ok', results.setconf === 'OK'],
  ['lineCoding0 ok', results.lineCoding0 === 'OK'],
  ['REPL banner', ep2text.includes('CircuitPython')],
  ['repl prompt', ep2text.includes('>>>')],
  ['eval print(1+2)=3', /(^|\n)3\r\n/.test(ep2text)],
];
let ok = true;
for (const [name, pass] of checks) {
  console.log(`${pass ? 'PASS' : 'FAIL'} ${name}`);
  if (!pass) ok = false;
}
console.log(`CPY929-REPL ${ok ? 'PASS' : 'FAIL'} steps=${step} wall=${Date.now() - t0}ms results=${JSON.stringify(results)}`);
if (!ok) console.log('EP2 tail:', JSON.stringify(ep2text.slice(-300)));
process.exit(ok ? 0 : 1);
