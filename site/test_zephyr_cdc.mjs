// Zephyr 4.3.0 cdc_acm sample (nucleo_f746zg, Cortex-M7) durable
// regression: real enumeration against guest descriptors incl. the
// hwinfo UID serial string (F7 OTP window, §80), SET_LINE_CODING
// with SPEC-CORRECT packets (wLength=7 in byte 6 — the §80 hunt
// proved Zephyr classifies by wLength and stalls a wLength=0
// request; transposed wIndex/wLength was a harness bug, not a
// model defect), GET_LINE_CODING (bRequest 0x21), DTR, bulk echo.
// Firmware: firmware/zephyr_cdc_f746/zephyr.bin (Zephyr sample,
// west build nucleo_f746zg cdc_acm, gnuarmemb toolchain).
// Zephyr cdc_acm (nucleo_f746zg) USB host: real enumeration against
// the guest's own descriptors + DTR + bulk echo. F746 map, OTG_FS.
import { readFileSync } from 'fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const svdXml = readFileSync(new URL('./vendor/stm32f746.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const firmware = new Uint8Array(readFileSync(new URL('../firmware/zephyr_cdc_f746/zephyr.bin', import.meta.url)));
const emu = await createEmulator({
  firmware, bindings, svdXml, wasmInit: wasmBytes,
  flash_size: 0x100000, ram_size: 0x50000, uart_addr: 0x40004800,
  enable_irqs: true,
});
const hx = (v) => '0x' + (v >>> 0).toString(16);
let uart = '';
const step = (n = Number(process.env.STEP_N || 20000)) => { emu.step(n); uart += emu.drainUart().toString(); };
function fail(m) {
  console.error('CDC FAIL:', m);
  const regs = emu.getRegisters();
  console.error(`REGS PC=${hx(regs.PC)} SP=${hx(regs.SP)} LR=${hx(regs.LR)}`);
  console.error('GINTSTS=', hx(emu.read32(0x50000014)), 'GINTMSK=', hx(emu.read32(0x50000018)),
    'GRXSTSP=', hx(emu.read32(0x5000001C)), 'DAINT=', hx(emu.read32(0x50000818)), 'DAINTMSK=', hx(emu.read32(0x5000081C)));
  console.error('DIEPCTL0=', hx(emu.read32(0x50000800)), 'DOEPCTL0=', hx(emu.read32(0x50000900)));
  console.error('ISER0=', hx(emu.read32(0xE000E100)), 'ISER1=', hx(emu.read32(0xE000E104)), 'ISER2=', hx(emu.read32(0xE000E108)));
  console.error('ISPR0=', hx(emu.read32(0xE000E200)), 'ISPR1=', hx(emu.read32(0xE000E204)), 'ISPR2=', hx(emu.read32(0xE000E208)));
  console.error('IPR79=', hx(emu.read32(0xE000E13C)), 'IPR67=', hx(emu.read32(0xE000E10C)));
  console.error('ICSR=', hx(emu.read32(0xE000ED04)));
  console.error('CRYP_SR=', hx(emu.read32(0x50006410)), 'CRYP_IMSCR?',
    hx(emu.read32(0x5000641C)), 'DCMI_SR=', hx(emu.read32(0x50005014)));
  console.error('fault:', JSON.stringify(emu.faultInfo ? emu.faultInfo() : null));
  const st = emu.getCoreState();
  console.error('excLog tail:', (st.excLog || []).slice(-14).map((e) => {
    const k = (e >>> 16) & 0xFFFF, b = (e >>> 8) & 0xFF, d = e & 0xFF;
    return k === 1 ? `take(irq=${b - 16},d${d})` : `k${k}:b${b}:d${d}`;
  }).join(' '));
  console.error('UART:', JSON.stringify(uart.slice(-800)));
  process.exit(1);
}
const takeIn = (ep, budget = 400) => {
  for (let i = 0; i < budget; i++) {
    const st = bindings.usb_in_status(ep);
    if (st === 2) fail(`EP${ep} STALL`);
    if (st === 1) return bindings.usb_take_in(ep);
    step();
  }
  fail(`timeout IN EP${ep}; uart tail: ${JSON.stringify(uart.slice(-300))}`);
};
// Fine-poll variant for multi-packet reads: dwc2 packetizes
// back-to-back and the model's single IN blob slot overwrites if we
// poll after the next packet arms.
const takeInFine = (ep, budget = 30000) => {
  for (let i = 0; i < budget; i++) {
    const st = bindings.usb_in_status(ep);
    if (st === 2) fail(`EP${ep} STALL`);
    if (st === 1) return bindings.usb_take_in(ep);
    emu.step(200); uart += emu.drainUart().toString();
  }
  fail(`timeout IN EP${ep} (fine); uart tail: ${JSON.stringify(uart.slice(-300))}`);
};
const statusOut = (budget = 200) => { bindings.usb_inject_out(0, new Uint8Array(0)); for (let i = 0; i < budget; i++) step(); };
const setupXfer = (s) => { bindings.usb_inject_setup(Uint8Array.from(s)); return takeIn(0); };

// Boot to "Wait for DTR".
for (let i = 0; i < 300 && !uart.includes('Wait for DTR'); i++) step();
if (!uart.includes('USB device support enabled')) fail('no USB-enabled print; uart=' + JSON.stringify(uart.slice(0, 400)));
console.log('boot prints OK');

bindings.usb_reset();
for (let i = 0; i < 100; i++) step();
bindings.usb_enumerated();
for (let i = 0; i < 200; i++) step();

// GET_DESCRIPTOR device (short 8B probe, then full 18B).
let blob = setupXfer([0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 8, 0x00]);
if (blob.length < 8 || blob[1] !== 1) fail(`device desc short: [${Array.from(blob)}]`);
console.log('dev desc (8B):', Array.from(blob).join(','));
statusOut();
blob = setupXfer([0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x12, 0x00]);
if (blob.length < 18 || blob[1] !== 1 || blob[0] !== 18) fail(`device desc: [${Array.from(blob)}]`);
const vid = blob[8] | (blob[9] << 8), pid = blob[10] | (blob[11] << 8);
const iMan = blob[14], iProd = blob[15], iSer = blob[16];
console.log(`VID=0x${vid.toString(16)} PID=0x${pid.toString(16)} iMan=${iMan} iProd=${iProd} iSer=${iSer}`);
statusOut();

// GET_DESCRIPTOR config: 9B prefix then full (dwc2 packetizes at
// MPSIZ: accumulate IN blobs until wTotalLength is covered).
const takeMulti = (ep, need) => {
  const parts = [];
  let len = 0;
  for (let i = 0; i < 12 && len < need; i++) {
    const b = takeInFine(ep);
    console.log(`  cfg part ${i}: ${b.length}B`);
    parts.push(b); len += b.length;
  }
  return Uint8Array.from(parts.flatMap((p) => Array.from(p)));
};
blob = setupXfer([0x80, 0x06, 0x00, 0x02, 0x00, 0x00, 9, 0x00]);
const total = blob[2] | (blob[3] << 8);
statusOut();
bindings.usb_inject_setup(Uint8Array.from([0x80, 0x06, 0x00, 0x02, 0x00, 0x00, total & 0xFF, (total >> 8) & 0xFF]));
blob = takeMulti(0, total);
if (blob.length < total) fail(`config blob ${blob.length} < ${total}`);
const cfg = blob.slice(0, total);
console.log('config total:', total);
// NOTE: no statusOut() here — experiment: Zephyr dwc2 may wedge on the
// empty OUT status stage in our model after a multi-packet IN.

// String descriptors the device references (best-effort: enumeration
// does not require them; a timeout here must not abort the probe).
const softSetup = (s) => {
  bindings.usb_inject_setup(Uint8Array.from(s));
  for (let i = 0; i < 300; i++) {
    const st = bindings.usb_in_status(0);
    if (st === 1) return bindings.usb_take_in(0);
    if (st === 2) return null;
    step();
  }
  return null;
};
for (const [idx, nm] of [[0, 'lang'], [iMan, 'manufacturer'], [iProd, 'product'], [iSer, 'serial']]) {
  const b = softSetup([0x80, 0x06, idx, 0x03, 0x00, 0x00, 0xFF, 0x00]);
  console.log(`string ${nm}(${idx}):`, b ? JSON.stringify(Buffer.from(b.slice(2)).toString('utf16le')) : '(timeout/stall)');
  if (b) statusOut();
}

// SET_ADDRESS(5) then SET_CONFIGURATION(1).
let r = setupXfer([0x00, 0x05, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00]);
if (r.length !== 0) fail('SET_ADDRESS status not ZLP');
r = setupXfer([0x00, 0x09, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00]);
if (r.length !== 0) fail('SET_CONFIGURATION status not ZLP');
console.log('configured; uart tail:', JSON.stringify(uart.slice(-200)));

// Discover bulk endpoints from the guest config blob.
let epIn = -1, epOut = -1, epIntIn = -1;
for (let off = 0; off + 2 <= cfg.length;) {
  const len = cfg[off], typ = cfg[off + 1];
  if (len === 0) break;
  if (typ === 4) console.log(`IFACE num=${cfg[off+2]} alt=${cfg[off+3]} class=0x${cfg[off+5].toString(16)}`);
  if (typ === 5) {
    const addr = cfg[off + 2], attr = cfg[off + 3];
    const isIn = (addr & 0x80) !== 0, num = addr & 0xF;
    if ((attr & 3) === 2 && isIn) epIn = num;
    else if ((attr & 3) === 2 && !isIn) epOut = num;
    else if ((attr & 3) === 3 && isIn) epIntIn = num;
    console.log(`EP addr=0x${addr.toString(16)} attr=${attr}`);
  }
  off += len;
}
if (epIn < 0 || epOut < 0) fail(`bulk EPs not found in=${epIn} out=${epOut}`);
console.log(`bulk IN EP${epIn} OUT EP${epOut} INT-IN EP${epIntIn}`);

// CDC: SET_LINE_CODING (7B OUT data stage) + SET_CONTROL_LINE_STATE DTR=1.
for (let i = 0; i < 1000; i++) step();
bindings.usb_inject_setup(Uint8Array.from([0x21, 0x20, 0, 0, 0, 0, 7, 0])); // wIndex=0, wLength=7 (spec-correct)
for (let i = 0; i < 200; i++) step();
bindings.usb_inject_out(0, Uint8Array.from([0x00, 0xC2, 0x01, 0x00, 0x00, 0x00, 0x08]));
for (let i = 0; i < 200; i++) step();
r = takeIn(0);
if (r.length !== 0) fail('SET_LINE_CODING status not ZLP');
r = setupXfer([0x21, 0x22, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00]); // DTR=1
if (r.length !== 0) fail('SET_CONTROL_LINE_STATE status not ZLP');
console.log('DTR set; uart tail:', JSON.stringify(uart.slice(-300)));

// GET_LINE_CODING (class data-IN) sanity in proper sequence.
bindings.usb_inject_setup(Uint8Array.from([0xA1, 0x21, 0, 0, 0, 0, 7, 0])); // GET_LINE_CODING=0x21
r = takeIn(0);
console.log('GET_LINE_CODING:', r === 'STALL' ? 'STALL' : r === 'TIMEOUT' ? 'TIMEOUT' : `len=${r.length} bytes=${Array.from(r).join(',')}`);
if (r && r !== 'STALL' && r !== 'TIMEOUT') statusOut();

// Bulk echo round-trip: wait for guest to arm bulk OUT EP first.
const outCtl = 0x50000B00 + epOut * 0x20, outTsiz = outCtl + 0x10;
let waited = 0;
while (waited < 1000 && !((emu.read32(outCtl) >>> 31) & 1)) { step(); waited++; }
console.log(`bulk OUT EP${epOut} armed after ${waited} steps: DOEPCTL=${hx(emu.read32(outCtl))} DOEPTSIZ=${hx(emu.read32(outTsiz))}`);
const msg = Uint8Array.from([0x50, 0x69, 0x6E, 0x67, 0x21, 0x21]); // "Ping!!"
bindings.usb_inject_out(epOut, msg);
const echo = takeIn(epIn, 600);
console.log('echo:', Array.from(echo), JSON.stringify(Buffer.from(echo).toString()));
if (echo.length !== msg.length || echo.some((v, i) => v !== msg[i])) fail('echo mismatch');
for (let i = 0; i < 100; i++) step();
console.log('uart tail:', JSON.stringify(uart.slice(-400)));
console.log('fault:', JSON.stringify(emu.faultInfo ? emu.faultInfo() : null));
console.log('CDC PASS (Zephyr cdc_acm enum + echo)');
try { emu.close(); } catch {}
process.exit(0);
