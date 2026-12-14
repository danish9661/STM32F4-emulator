// Durable regression (wired into npm test after test_openmv4p_repl):
// Pybricks SPIKE Prime (v4.1.3 prime_hub_f4, STM32F413 @0x08010000) full boot:
// CC2564C-faithful HCI/H4 responder over USART2 (DMA RX sz1->sz2->szN chain),
// USB enumeration as host, then Pybricks COBS serial protocol over USB-CDC
// (SUBSCRIBE -> START_REPL -> WRITE_STDIN print(1+2)) expecting STDOUT "3".
// Harness prerequisites (bootloader-faithful state the DFU bootloader sets):
// VBUS PA9 high, CPACR FPU enable poke, ADC1 all channels = 4000 (resistor-
// ladder buttons idle + battery full), pbio busy-counter poke at
// 0x200016e0=0 after HCI LE_Encrypt#2 (boot-animation busy_count_up leaks
// when the TLC5955 light-matrix get_dev fails without a peer; poke forces
// pbsys_main's init branch, registering system_poll et al.).
// ASSET: parent must stage the official v4.1.3 bin (315,052 B) at
// firmware/pybricks_prime/firmware-base-prime_hub_f4.bin before wiring.
// Usage: node site/test_pybricks_repl.mjs  (exit 0 = PASS)
import { readFileSync, writeSync } from 'node:fs';
import { createCipheriv } from 'node:crypto';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';
const STEP = parseInt(process.env.STEP || '200', 10);
const MAXI = parseInt(process.env.MAXI || '250000', 10);
const log = (s) => writeSync(1, s + '\n');
const firmware = new Uint8Array(readFileSync(new URL('../firmware/pybricks_prime/firmware-base-prime_hub_f4.bin', import.meta.url)));
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const svdXml = readFileSync(new URL('./vendor/stm32f407.svd', import.meta.url), 'utf8');
const emu = await createEmulator({
  firmware, bindings, svdXml, svdFile: 'stm32f407.svd', wasmInit: wasmBytes,
  flash_size: 0x100000, ram_size: 0x50000, vector_table: 0x08010000,
  enable_irqs: true, tb: false,
  ext_devices: { imu: { kind: 'lsm6ds3tr_c', transport: 'i2c', peripheral: 'I2C2', address: 0x6A } },
});
try { bindings.gpio_set_input(0, 9, true); } catch {}
try { emu.write32(0xE000ED88, 0x00F00000); } catch {}
try { for (let ch = 0; ch < 16; ch++) emu.setAdcChannel('ADC1', ch, 4000); } catch(e) { log('adc set fail ' + e); }
const R32 = (a) => { try { return emu.read32(a) >>> 0; } catch { return 0; } };
const R8 = (a) => (R32(a & ~3) >> (8 * (a & 3))) & 0xFF;
const USART2 = 0x40004400;
const hex = (a, cap = 64) => a.slice(0, cap).map(b => b.toString(16).padStart(2, '0')).join(' ') + (a.length > cap ? ` ...(${a.length}b)` : '');
const aes128 = (key, pt) => { const c = createCipheriv('aes-128-ecb', Buffer.from(key), null); c.setAutoPadding(false); return [...c.update(Buffer.from(pt)), ...c.final()]; };
function ccParams(opcode, p) {
  switch (opcode) {
    case 0x1001: return [0x0A,0x01,0x64,0x06,0x0A,0x00,0x00,0x00];
    case 0x1002: return [0x00,0x04,0x08,0x00,0x00];
    case 0x1003: return [0xFF,0xFF,0xFF,0xFF,0xFF,0xFF,0xFF,0xFF];
    case 0x1009: return [0x00,0x11,0x22,0x33,0x44,0x55];
    case 0x2002: return [0xFF,0x00,0x01];
    case 0x200F: return [0x08];
    case 0x2017: return aes128(p.slice(0,16), p.slice(16,32));
    case 0x2018: return [0,0,0,0,0,0,0,0];
    default: return [];
  }
}
const respond = (opcode, p) => {
  const params = ccParams(opcode, p);
  return [0x04, 0x0E, 4 + params.length, 0x01, opcode & 0xFF, (opcode >> 8) & 0xFF, 0x00, ...params];
};

// ---- Pybricks COBS (Prime variant), translated from pbio/src/cobs.c ----
const COBS_MAX = 84, COBS_OFF = 2, COBS_XOR = 3, COBS_DELIM = 2, COBS_NODELIM = 0xFF;
function cobsEncodePrefixed(prefix, src) {
  const dst = [];
  let codeIdx = dst.push(0) - 1;
  dst[codeIdx] = COBS_NODELIM;
  let block = 1;
  for (let ri = 0; ri < src.length + 1; ri++) {
    const byte = ri === 0 ? prefix : src[ri - 1];
    if (byte > 2) { dst.push(byte); block++; }
    if (byte <= 2 || block > COBS_MAX) {
      if (byte <= 2) dst[codeIdx] = byte * COBS_MAX + block + COBS_OFF;
      codeIdx = dst.push(0) - 1;
      dst[codeIdx] = COBS_NODELIM;
      block = 1;
    }
  }
  dst[codeIdx] = block + COBS_OFF;
  for (let k = 0; k < dst.length; k++) dst[k] ^= COBS_XOR;
  dst.push(COBS_DELIM);
  return dst;
}
function cobsDecodeFrame(body) {
  // body: frame bytes without trailing delimiter. Returns [prefix, payload[]] or null.
  let ri = 0;
  if (body.length > 0 && body[0] === 0x01) ri++; // high-priority start delimiter
  if (ri >= body.length) return null;
  const unescape = (code) => {
    if (code === COBS_NODELIM) return { has: false, value: 0, block: COBS_MAX + 1 };
    let off = (code - COBS_OFF) & 0xFF;
    let v = Math.floor(off / COBS_MAX), b = off % COBS_MAX;
    if (b === 0) { b = COBS_MAX; v -= 1; }
    return { has: true, value: v, block: b };
  };
  let st = unescape(body[ri++] ^ COBS_XOR);
  const out = [];
  while (ri < body.length) {
    const byte = body[ri++] ^ COBS_XOR;
    if (--st.block > 0) { out.push(byte); continue; }
    if (st.has) out.push(st.value);
    st = unescape(byte);
  }
  if (!out.length) return null;
  return [out[0], out.slice(1)];
}

// ---- USB host (PYB pattern, from probe17) ----
let cfgTotal = 0, commIf = 0, epIn = 1, epOut = 1;
const QUEUE = [
  { s: [0x80,6,0x00,0x01,0,0,64,0], tag: 'devdesc' },
  { s: [0x80,6,0x00,0x02,0,0,9,0], tag: 'cfg9' },
  { dynamic: 'cfgFull' },
  { s: [0x80,6,0x00,0x03,0,0,0xFF,0], tag: 'str0' },
  { s: [0x00,5,5,0,0,0,0,0], tag: 'setaddr', nodata: true },
  { s: [0x80,6,0x01,0x03,0x09,0x04,0xFF,0], tag: 'str1' },
  { s: [0x80,6,0x02,0x03,0x09,0x04,0xFF,0], tag: 'str2' },
  { s: [0x80,6,0x03,0x03,0x09,0x04,0xFF,0], tag: 'str3' },
  { s: [0x00,9,1,0,0,0,0,0], tag: 'setconf', nodata: true },
  { dynamic: 'lineState' },
  { dynamic: 'lineCoding', outdata: [0x00,0xC2,0x01,0x00,0x00,0x00,0x08] },
  { dynamic: 'getLineCoding' },
];
function resolveQ(q) {
  if (!q) return null;
  if (q.dynamic === 'cfgFull') {
    if (!cfgTotal) return null;
    return { s: [0x80,6,0x00,0x02,0,0,cfgTotal & 0xFF, (cfgTotal>>8)&0xFF], tag: 'cfgFull' };
  }
  if (q.dynamic === 'lineState') return { s: [0x21,0x22,0x03,0x00,commIf,0,0,0], tag: 'lineState', nodata: true };
  if (q.dynamic === 'lineCoding') return { s: [0x21,0x20,0,0,commIf,0,7,0], tag: 'lineCoding', outdata: q.outdata };
  if (q.dynamic === 'getLineCoding') return { s: [0xA1,0x21,0,0,commIf,0,7,0], tag: 'getLineCoding' };
  return q;
}
function parseCfg(bytes) {
  let commSeen = -1;
  for (let k = 0; k + 1 < bytes.length; k++) {
    const len = bytes[k], type = bytes[k+1];
    if (len < 2) break;
    if (type === 4 && k + 3 < bytes.length) {
      const ifNum = bytes[k+2], ifClass = bytes[k+4];
      if (ifClass === 0x02) commSeen = ifNum;
      if (ifClass === 0x0A) commIf = commSeen >= 0 ? commSeen : ifNum;
    }
    if (type === 5 && k + 3 < bytes.length) {
      const addr = bytes[k+2], attr = bytes[k+3];
      if ((attr & 3) === 2) { if (addr & 0x80) epIn = addr & 0x7F; else epOut = addr & 0x7F; }
    }
    k += len - 1;
  }
}
let phase = 'boot', enumIdx = 0, enumState = 'settle0', stateSteps = 0, coreOnSteps = 0;
let ep0Acc = [], curWLen = 0;
const results = {};
// serial protocol state
let serStage = 0, serTimer = 0, rxStream = [], stdoutText = '', replPass = false, startReplSentAt = -1, stdinSentAt = -99999;
function serSend(i, what, bytes) {
  try { bindings.usb_inject_out(epOut, Uint8Array.from(bytes)); } catch {}
  log(`SER OUT ${what} i=${i} [${hex(bytes, 80)}]`);
}
function usbIn(ep) {
  try {
    const st = bindings.usb_in_status(ep);
    if (st === 2) return 'stall';
    if (st === 1) return bindings.usb_take_in(ep);
  } catch {}
  return null;
}
function serStep(i) {
  // drain CDC IN, split COBS frames on delimiter 0x02
  for (;;) {
    const b = usbIn(epIn);
    if (!b || b === 'stall') break;
    rxStream.push(...b);
  }
  for (;;) {
    const ix = rxStream.indexOf(COBS_DELIM);
    if (ix < 0) break;
    const frame = rxStream.splice(0, ix + 1).slice(0, ix);
    if (!frame.length) continue;
    const dec = cobsDecodeFrame(frame);
    if (!dec) { log(`SER IN badframe i=${i} [${hex(frame, 40)}]`); continue; }
    const [prefix, payload] = dec;
    if (prefix === 1) {
      const status = payload.length >= 5 ? (payload[1] | payload[2]<<8 | payload[3]<<16 | payload[4]<<24) >>> 0 : -1;
      log(`SER IN RESPONSE i=${i} tag=0x${payload[0]?.toString(16)} status=${status} payload=[${hex(payload, 20)}]`);
    } else if (prefix === 2) {
      const ev = payload[0];
      const text = String.fromCharCode(...payload.slice(1));
      if (ev === 1) { stdoutText += text; log(`SER IN EVENT STDOUT i=${i} ${JSON.stringify(text)}`); }
      else log(`SER IN EVENT type=${ev} i=${i} payload=[${hex(payload, 40)}] ${JSON.stringify(text)}`);
    } else {
      log(`SER IN prefix=${prefix} i=${i} payload=[${hex(payload, 40)}]`);
    }
  }
  // stage machine
  if (serStage === 0) {
    serSend(i, 'SUBSCRIBE', cobsEncodePrefixed(1, [1]));
    serStage = 1; serTimer = i;
  } else if (serStage === 1 && i - serTimer >= 1500) {
    serSend(i, 'START_REPL(tag=42)', cobsEncodePrefixed(2, [0x42, 2]));
    startReplSentAt = i;
    serStage = 2; serTimer = i;
  } else if (serStage === 2 && i - serTimer >= 3000) {
    serStage = 3;
  }
  if (serStage >= 2 && i - stdinSentAt > 8000) {
    const txt = [...'print(1+2)\r'].map(c => c.charCodeAt(0));
    serSend(i, 'WRITE_STDIN(tag=43)', cobsEncodePrefixed(2, [0x43, 6, ...txt]));
    stdinSentAt = i;
    if (serStage === 2) serStage = 3;
  }
  if (/(^|\r|\n)3(\r|\n|$)/.test(stdoutText) && stdoutText.includes('print')) { replPass = true; phase = 'done'; }
  else if (/(^|\r|\n)3\r\n/.test(stdoutText)) { replPass = true; phase = 'done'; }
}
function usbStep(i) {
  if (phase === 'boot') {
    const usbCoreOn = (R32(0x50000008) & 1) !== 0 && R32(0x50000018) !== 0;
    if (usbCoreOn && ++coreOnSteps >= 300) {
      bindings.usb_reset();
      phase = 'reset'; stateSteps = 0;
      log(`USB reset i=${i} (core-on sync)`);
    }
    return;
  }
  if (phase === 'reset') {
    if (++stateSteps >= 300) {
      bindings.usb_enumerated();
      phase = 'enum'; enumState = 'settle0'; stateSteps = 0;
      log(`USB enumerated i=${i}`);
    }
    return;
  }
  if (phase === 'enum') {
    let q = resolveQ(QUEUE[enumIdx]);
    if (QUEUE[enumIdx]?.dynamic === 'cfgFull' && !cfgTotal) { stateSteps++; return; }
    if (!q) { phase = 'repl'; log(`USB enum queue done i=${i}`); return; }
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
      const st = (() => { try { return bindings.usb_in_status(0); } catch { return 0; } })();
      if (st === 2 && stateSteps > 2000) {
        results[q.tag] = 'STALL'; enumIdx++; enumState = 'setup'; stateSteps = 0;
      } else if (st === 2) {
      } else if (st === 1) {
        const b = Uint8Array.from(bindings.usb_take_in(0) || []);
        ep0Acc.push(...b);
        if (q.tag === 'cfg9' && ep0Acc.length >= 4) cfgTotal = ep0Acc[2] | (ep0Acc[3] << 8);
        const shortPkt = b.length < 64;
        const enough = ep0Acc.length >= curWLen;
        if (q.nodata || q.outdata) {
          results[q.tag] = 'OK'; enumIdx++; enumState = 'setup'; stateSteps = 0;
        } else if (shortPkt || enough) {
          results[q.tag] = 'OK(' + ep0Acc.length + 'b)';
          if (q.tag === 'cfgFull' || q.tag === 'cfg9') parseCfg(ep0Acc);
          bindings.usb_inject_out(0, new Uint8Array(0));
          enumIdx++; enumState = 'settle'; stateSteps = 0;
        }
      } else if (stateSteps > 6000) {
        results[q.tag] = 'TIMEOUT'; enumIdx++; enumState = 'setup'; stateSteps = 0;
      }
    } else if (enumState === 'settle') {
      if (stateSteps >= 8) { enumState = 'setup'; stateSteps = 0; }
    }
    return;
  }
  if (phase === 'repl') serStep(i);
}

// ---- main loop ----
let txStream = [], outQueue = [], seenOps = new Map(), lastSS = '', encCount = 0, poked = false;
for (let i = 0; i < MAXI; i++) {
  const r = emu.step(STEP);
  const pc = r.pc >>> 0;
  if (i % 1000 === 0) {
    const hs = R32(0x200016b8);
    const ss = hs ? `${R8(hs+0x2a4)}/${R8(hs+0x2a5)}` : '-1';
    if (ss !== lastSS) { log(`SS i=${i} pc=0x${pc.toString(16)} inst=${r.instCount} ss=${ss}`); lastSS = ss; }
  }
  const ff = emu.faultInfo();
  if (ff) { log(`FAULT i=${i} ${JSON.stringify(ff)} pc=0x${pc.toString(16)}`); break; }
  const u = emu.drainUart();
  if (u && u.length) txStream.push(...(typeof u === 'string' ? [...u].map(c => c.charCodeAt(0) & 0xFF) : [...u]));
  for (;;) {
    const ix = txStream.indexOf(0x01);
    if (ix < 0) { txStream = []; break; }
    if (ix > 0) txStream.splice(0, ix);
    if (txStream.length < 4) break;
    const opcode = txStream[1] | (txStream[2] << 8);
    const len = txStream[3];
    if (txStream.length < 4 + len) break;
    const frame = txStream.splice(0, 4 + len);
    seenOps.set(opcode, (seenOps.get(opcode) || 0) + 1);
    const resp = respond(opcode, frame.slice(4));
    if (opcode === 0x2017) encCount++;
    outQueue.push(...resp);
  }
  if (outQueue.length) emu.sendUartTo(USART2, [outQueue.shift()]);
  if (!poked && encCount >= 2) {
    poked = true;
    const before = R32(0x200016e0);
    try { emu.write32(0x200016e0, 0); log(`POKE busy 0x200016e0 ${before}->0 i=${i}`); } catch(e) { log('poke fail ' + e); }
  }
  usbStep(i);
  if (phase === 'done') break;
}
log(`REPL ${replPass ? 'PASS' : 'FAIL'} phase=${phase} stdout=${JSON.stringify(stdoutText.slice(-600))}`);
log(`ops: ${[...seenOps.entries()].map(([o, c]) => '0x' + o.toString(16) + 'x' + c).join(' ')}`);
try { emu.close(); } catch {}
process.exit(replPass ? 0 : 1);
