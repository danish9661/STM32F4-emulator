// Flipper Zero web demo — the FULL official firmware 1.5.1 (CM4 image,
// firmware/flipper_zero.bin @0x08000000) running on the STM32WB55RG own map,
// presented as the physical device: live ST756x LCD (emulator.js built-in
// st756x tap), D-pad/OK/Back wired to the real guest GPIOs, piezo speaker
// (TIM16_CH1/PB8 register tap -> WebAudio), vibration motor (PA8 output),
// and the BQ27220/BQ25896 battery peers.
//
// Boot recipe + peers ported from the proven node probes
// (.pw-scratch/fwhunt5d2/probe_cc1101.mjs + .pw-scratch/flipperpresent/):
//   phase boot : emu.step(200000) chunks to "Startup complete" (~247M inst)
//   phase fine : emu.step(1) x 400,000  (AGENTS §247 cadence law — coarse
//                steps from boot corrupt FreeRTOS event lists; step(1)
//                through the post-boot window, then bursts flow)
//   phase run  : emu.step(1000) bursts on a wall-budgeted rAF loop
// Peers: BQ27220@0x55 stateful gauge + BQ25896@0x6A charger (I2C1 cb
// handlers, verbatim port), CC1101 SpiRegFile size64 on SPI1/CS=PD0 with
// the GDO0=PA1 dynamic drive, WB RNG host-entropy seeding (200k words
// LCG, topped up when the pool drains).
//
// Key GPIOs censused from the firmware ELF gpio_button_* structs
// ({GPIOx base, mask} pairs in .rodata):
//   up PB10 · down PC6 · left PB11 · right PB12 · ok PH3 · back PC13
//   speaker PB8 (TIM16_CH1) · vibro PA8 · display DC PB1 (CS PC3 AF-NSS wire)
// Buttons are active-low with pull-up idle (guest configures pull-ups;
// we drive idle-high explicitly, press = low, like components.js Button).
//
// Main-thread driver: stepping is chunked into setTimeout/rAF slices so
// the page (buttons, LCD paint, UART log) stays responsive. No worker —
// the peer handlers above are plain closures over emulator.js taps.
import * as bindings from './vendor/stm32_periph_wasm.js?v=325';
import { createEmulator } from './emulator.js?v=78';

const $ = (id) => document.getElementById(id);
const canvas = $('screen');
const ctx = canvas.getContext('2d');
const img = ctx.createImageData(128, 64);

// ── BQ27220 stateful gauge peer @0x55 (verbatim port of the probe model) ──
const GS = {
  sec: 3, initcomp: false, cfgupdate: false, battIdByte: 0x04,
  lastControl: 0, unsealStage: 0, fullKeyCount: 0,
  dfAddr: 0, dfSelected: false, pendingWrite: null,
  df: new Uint8Array(0x10000).fill(0xFF),
  ptr: 0, csumWrites: 0, csumBad: 0, dfCommits: 0, reads: {},
};
const gaugeRegs = new Uint8Array(128);
const set16 = (r, v) => { gaugeRegs[r] = v & 0xFF; gaugeRegs[r + 1] = (v >> 8) & 0xFF; };
set16(0x06, 2981); set16(0x08, 3840); set16(0x0A, 0x0028); set16(0x0C, 0);
set16(0x10, 1300); set16(0x12, 1300); set16(0x3C, 1300);
set16(0x2A, 12); set16(0x2C, 75); set16(0x2E, 100);
function opStatus() { return ((GS.sec & 3) << 1) | (GS.initcomp ? 0x20 : 0) | (GS.cfgupdate ? 0x0400 : 0); }
function macDataByte(off) {
  if (GS.lastControl === 0x0001) return [0x20, 0x02][off] ?? 0xFF;
  if (GS.dfSelected) return GS.df[(GS.dfAddr + off) & 0xFFFF];
  return 0xFF;
}
function gaugeReadByteAt(p) {
  if (p === 0x3A) return opStatus() & 0xFF;
  if (p === 0x3B) return (opStatus() >> 8) & 0xFF;
  if (p === 0x00) return GS.battIdByte;
  if (p === 0x01) return 0;
  if (p >= 0x40 && p < 0x60) return macDataByte(p - 0x40);
  if (p === 0x60) return GS.pendingWrite ? GS.pendingWrite.cksum : 0xFF;
  if (p === 0x61) return GS.pendingWrite ? GS.pendingWrite.len : 0xFF;
  return gaugeRegs[p];
}
function gaugeOnControl(v) {
  GS.lastControl = v;
  if (v !== 0xFFFF) GS.fullKeyCount = 0;
  switch (v) {
    case 0x0001: break;
    case 0x0041: GS.initcomp = true; GS.battIdByte = 0; GS.dfSelected = false; break;
    case 0x0030: GS.sec = 3; break;
    case 0x0091: GS.cfgupdate = false; break;
    case 0x0414: GS.unsealStage = 1; break;
    case 0x3672: if (GS.unsealStage === 1) { GS.sec = 2; } GS.unsealStage = 0; break;
    case 0xFFFF: GS.fullKeyCount++; if (GS.fullKeyCount >= 2) { GS.sec = 1; } break;
    default: break;
  }
}
function gaugeOnWriteBytes(startReg, bytes) {
  if (startReg === 0x00 && bytes.length >= 2) { gaugeOnControl(bytes[0] | (bytes[1] << 8)); return; }
  if (startReg >= 0x3E && startReg < 0x40) {
    const stream = [];
    for (let r = 0x3E; r < startReg; r++) stream.push(gaugeRegs[r]);
    stream.push(...bytes);
    const addr = stream[0] | ((stream[1] ?? 0) << 8);
    if (stream.length === 2 && addr === 0x0090 && !GS.cfgupdate) { GS.cfgupdate = true; return; }
    if (stream.length === 2) { GS.dfAddr = addr; GS.dfSelected = true; return; }
    if (stream.length > 2) {
      const data = stream.slice(2);
      const sum = stream.reduce((a, b) => (a + b) & 0xFF, 0);
      GS.pendingWrite = { addr, data, cksum: (0xFF - sum) & 0xFF, len: stream.length + 2 };
      return;
    }
    return;
  }
  if (startReg === 0x60) {
    GS.csumWrites++;
    const pw = GS.pendingWrite;
    if (pw) {
      if (bytes[0] !== pw.cksum) { GS.csumBad++; }
      pw.data.forEach((b, i) => { GS.df[(pw.addr + i) & 0xFFFF] = b; });
      GS.dfCommits++; GS.pendingWrite = null;
    }
    return;
  }
  bytes.forEach((b, i) => { gaugeRegs[(startReg + i) & 0x7F] = b; });
}
let gaugeTxn = null;
const gauge = {
  peripheral: 'I2C1', address: 0x55,
  handler(events, pushRx) {
    for (const ev of events) {
      if ((ev & 0x80000000) && (ev & 0x40000000)) { gaugeTxn = { bytes: [] }; continue; }
      if (ev & 0x80000000) {
        if (gaugeTxn && gaugeTxn.bytes.length) {
          const first = gaugeTxn.bytes[0];
          GS.ptr = first % 128;
          if (gaugeTxn.bytes.length > 1) gaugeOnWriteBytes(first % 128, gaugeTxn.bytes.slice(1));
        }
        gaugeTxn = null; continue;
      }
      if (ev & 0x40000000) {
        GS.reads[GS.ptr] = (GS.reads[GS.ptr] || 0) + 1;
        const out = [];
        for (let i = 0; i < 32; i++) out.push(gaugeReadByteAt((GS.ptr + i) % 128));
        pushRx(out, 0x55); continue;
      }
      if (gaugeTxn) gaugeTxn.bytes.push(ev & 0xFF);
    }
  },
};
// ── BQ25896 charger peer @0x6A: plain 32-byte register file ──
const chgRegs = new Uint8Array(32);
let chgPtr = 0, chgTxn = null, chgWrites = 0;
const charger = {
  peripheral: 'I2C1', address: 0x6A,
  handler(events, pushRx) {
    for (const ev of events) {
      if ((ev & 0x80000000) && (ev & 0x40000000)) { chgTxn = []; continue; }
      if (ev & 0x80000000) {
        if (chgTxn && chgTxn.length) {
          chgPtr = chgTxn[0] % 32;
          for (let i = 1; i < chgTxn.length; i++) chgRegs[(chgPtr + i - 1) % 32] = chgTxn[i];
          if (chgTxn.length > 1) chgWrites++;
        }
        chgTxn = null; continue;
      }
      if (ev & 0x40000000) {
        pushRx(Array.from({ length: 32 }, (_, i) => chgRegs[(chgPtr + i) % 32]), 0x6A); continue;
      }
      if (chgTxn) chgTxn.push(ev & 0xFF);
    }
  },
};

// ── CC1101 peer on SPI1 (SpiRegFile size64, %64 address mapping — probe) ──
const ccInit = new Uint8Array(64);
ccInit[0x30] = 0x00; // PARTNUM status reg
ccInit[0x31] = 0x04; // VERSION status reg (CC1101 silicon value)
ccInit[0x35] = 0x01; // MARCSTATE-ish seed
const spiRegfiles = [{ peripheral: 'SPI1', cs: 'PD0', size: 64, init: ccInit, status: 0x00, framing: 0 }];

// SPI1 tap: CC1101 GDO0 (PA1) dynamic drive — guest polls GDO0 low, writes
// IOCFG0=0x6F, then polls high (xosc-stable class). Drive PA1 high on the
// 02 6F write pair (drained per step; needs small steps — fine phase is 1).
const spi1Stat = { bytes: 0 };
let gdoDriven = false, spiPrevByte = -1;
const spi1Tap = {
  peripheral: 'SPI1',
  handler(events) {
    for (const ev of events) {
      if (ev & 0x80000000) continue;
      const b = ev & 0xFF;
      spi1Stat.bytes++;
      if (!gdoDriven && spiPrevByte === 0x02 && b === 0x6F) {
        try { bindings.gpio_set_input(0, 1, true); gdoDriven = true; } catch {}
      }
      spiPrevByte = b;
    }
  },
};

// ── emulator state ──
let emu = null;
let phase = 'load';            // load | boot | fine | run | fault | stopped
let paused = false;
let uartBuf = '';
let instTotal = 0;
let startupSeen = false;
let fineDone = 0;
const FINE_TOTAL = 400000;     // §247 post-boot fine window (step(1) count)
const stats = { slices: 0, speakerPolls: 0, speakerChanges: 0, beeps: 0, vibroChanges: 0, presses: 0 };
// Firmware picker: official + community builds ship as raw flash
// images (DFU bundles converted at package time; see parseDfuToBin
// for uploaded .dfu). Community builds are third-party software.
const FIRMWARES = {
  official: { label: 'Official 1.5.1', paths: ['../firmware/flipper_zero.bin', 'firmware/flipper_zero.bin'] },
  momentum: { label: 'Momentum mntm-012', paths: ['../firmware/flipper_momentum.bin', 'firmware/flipper_momentum.bin'] },
  unleashed: { label: 'Unleashed unlshd-097', paths: ['../firmware/flipper_unleashed.bin', 'firmware/flipper_unleashed.bin'] },
  rogue: { label: 'RogueMaster RM1128', paths: ['../firmware/flipper_rogue.bin', 'firmware/flipper_rogue.bin'] },
};
let bootToken = 0; // stale-run guard: switching firmware bumps it; phase loops bail
// Live delivered throughput vs the real device clock (WB55 CM4 @64 MHz:
// 1.00x = realtime, >1 = faster than hardware, <1 = slow-motion).
const REAL_MHZ = 64;
let spdLastT = performance.now(), spdLastInst = 0, spdMips = 0;
function tickSpeed() {
  const now = performance.now(), dt = (now - spdLastT) / 1000;
  if (dt < 0.25) return;
  const inst = (instTotal - spdLastInst) / dt / 1e6;
  spdMips = spdMips ? spdMips * 0.6 + inst * 0.4 : inst;
  spdLastT = now; spdLastInst = instTotal;
  const ratio = spdMips / REAL_MHZ, el = $('speed');
  if (el) {
    el.textContent = `${spdMips.toFixed(1)} MIPS · ${ratio.toFixed(2)}× real device (1× = ${REAL_MHZ} MIPS)`;
    el.style.color = ratio >= 1 ? '#8c8' : ratio >= 0.5 ? '#fc6' : '#f66';
  }
}
const speaker = { freq: 0, duty: 0, on: false };
let vibroOn = false;

function setStatus(s, cls) {
  const el = $('status');
  el.textContent = s;
  el.className = cls || '';
}
function appendUart(chunk) {
  if (!chunk) return;
  let text = '';
  try { text = typeof chunk === 'string' ? chunk : String.fromCharCode(...chunk); }
  catch { text = String(chunk); }
  if (text.includes('Startup complete')) startupSeen = true;
  uartBuf += text.replace(/\x1b\[[0-9;]*m/g, '').replace(/\r/g, '');
  if (uartBuf.length > 200000) uartBuf = uartBuf.slice(-100000);
  paintUart(false);
}
// DOM paint throttled (250ms ceiling, console-style): the buffer is
// the truth; a full textContent rewrite per boot slice cost more
// wall than the guest executed in it. Forced at phase transitions.
let lastUartPaint = 0;
function paintUart(force) {
  const now = performance.now();
  if (!force && now - lastUartPaint < 250) return;
  lastUartPaint = now;
  const el = $('uart');
  if (!el) return;
  el.textContent = uartBuf;
  el.scrollTop = el.scrollHeight;
}
function drainUart() {
  try { appendUart(emu.drainUart()); } catch {}
}

// ── LCD: ST756x page framebuffer -> 128x64 canvas (bit0 = top of page) ──
const LCD_ON = [26, 29, 24, 255];       // dark ink
const LCD_OFF = [183, 192, 164, 255];   // pale LCD glass
let lcdHash = -1;
function paintLcd() {
  if (!emu || !emu.st756x) return;
  const fb = emu.st756x.fb;
  let h = 0;
  for (let i = 0; i < fb.length; i++) h = (h * 31 + fb[i]) | 0;
  if (h === lcdHash) return;
  lcdHash = h;
  const d = img.data;
  for (let y = 0; y < 64; y++) {
    const pageBase = (y >> 3) * 128;
    const bit = 1 << (y & 7);
    for (let x = 0; x < 128; x++) {
      const on = fb[pageBase + x] & bit;
      const o = (y * 128 + x) * 4;
      const c = on ? LCD_ON : LCD_OFF;
      d[o] = c[0]; d[o + 1] = c[1]; d[o + 2] = c[2]; d[o + 3] = 255;
    }
  }
  ctx.putImageData(img, 0, 0);
}
function fbNonzero() {
  if (!emu || !emu.st756x) return 0;
  let nz = 0;
  for (const b of emu.st756x.fb) if (b) nz++;
  return nz;
}

// ── speaker: TIM16_CH1 (PB8) register tap -> WebAudio oscillator ──
// Guest piezo law (furi_hal_speaker_start @0x40014400 = TIM16): PWM1 on
// CCR1 with MOE set, period from SystemCoreClock/freq. Timer clock on
// WB55 APB2 timers is the 64 MHz core clock class — approximate (the
// beep recognizability, not sample accuracy, is the point here).
let audioCtx = null, osc = null, oscGain = null, soundOn = true;
const TIM16 = 0x40014400;
function ensureAudio() {
  if (audioCtx) {
    if (audioCtx.state === 'suspended') { try { audioCtx.resume(); } catch {} }
    return;
  }
  try {
    audioCtx = new (window.AudioContext || window.webkitAudioContext)();
    osc = audioCtx.createOscillator();
    osc.type = 'square';
    osc.frequency.value = 2000;
    oscGain = audioCtx.createGain();
    oscGain.gain.value = 0;
    const lp = audioCtx.createBiquadFilter();
    lp.type = 'lowpass'; lp.frequency.value = 4000;
    osc.connect(oscGain); oscGain.connect(lp); lp.connect(audioCtx.destination);
    osc.start();
  } catch { audioCtx = null; }
}
let tim16Raw = null;
function pollSpeaker() {
  if (!emu) return;
  stats.speakerPolls++;
  let freq = 0, duty = 0;
  try {
    const r = (o) => emu.read32(TIM16 + o) >>> 0;
    const cr1 = r(0x00), ccmr1 = r(0x18), ccer = r(0x20);
    const psc = r(0x28), arr = r(0x2C), ccr1 = r(0x34), bdtr = r(0x44);
    tim16Raw = { cr1, ccmr1, ccer, psc, arr, ccr1, bdtr };
    const mode = (ccmr1 >> 4) & 7;               // OC1M: 6=PWM1, 7=PWM2
    if ((cr1 & 1) && (ccer & 1) && (bdtr & 0x8000) && arr > 0 && arr < 0xFFFFFF && (mode === 6 || mode === 7)) {
      freq = 64e6 / ((psc + 1) * (arr + 1));
      duty = mode === 6 ? ccr1 / (arr + 1) : 1 - ccr1 / (arr + 1);
    }
  } catch {}
  const on = freq > 30 && duty > 0.03;
  if (on !== speaker.on || (on && Math.abs(freq - speaker.freq) > 1)) {
    stats.speakerChanges++;
    if (on && !speaker.on) stats.beeps++;
  }
  speaker.freq = on ? freq : 0;
  speaker.duty = duty;
  speaker.on = on;
  if (osc && oscGain && audioCtx) {
    try {
      const t = audioCtx.currentTime;
      if (on) osc.frequency.setTargetAtTime(Math.min(6000, freq), t, 0.005);
      const g = (soundOn && on) ? Math.min(0.12, 0.03 + 0.12 * duty) : 0;
      oscGain.gain.setTargetAtTime(g, t, 0.008);
    } catch {}
  }
  const el = $('speakerInfo');
  if (el) el.textContent = 'speaker: ' + (on ? `${Math.round(freq)} Hz · duty ${duty.toFixed(2)} · beeps ${stats.beeps}` : `idle · beeps ${stats.beeps}`);
}

// ── vibro motor PA8 output ──
let vibroPin = null;
function pollVibro() {
  if (!vibroPin) return;
  let v = false;
  try { v = !!vibroPin.read(); } catch {}
  if (v !== vibroOn) { vibroOn = v; stats.vibroChanges++; }
  $('vibroDot').className = 'dot' + (v ? ' on-orange' : '');
}

// ── battery / charger status from the modeled peers ──
function u16(regs, r) { return regs[r] | (regs[r + 1] << 8); }
function pollBattery() {
  const soc = u16(gaugeRegs, 0x2C);
  const mv = u16(gaugeRegs, 0x08);
  const tempC = u16(gaugeRegs, 0x06) / 10 - 273.15;   // BQ27220 temp = 0.1 K units
  const rem = u16(gaugeRegs, 0x10);
  $('battText').textContent = `battery ${soc}% · ${(mv / 1000).toFixed(2)} V · ${tempC.toFixed(0)} °C · ${rem} mAh`;
  $('battBar').style.width = Math.max(0, Math.min(100, soc)) + '%';
  const secName = { 3: 'sealed', 2: 'unsealed', 1: 'full-access' }[GS.sec] || ('sec' + GS.sec);
  $('gaugeText').textContent = `gauge BQ27220 ${secName} · DF commits ${GS.dfCommits} · charger writes ${chgWrites}`;
  const chrgStat = (chgRegs[0x0B] >> 4) & 3;    // BQ25896 REG0B CHRG_STAT
  $('chargeDot').className = 'dot' + (chgWrites > 0 ? ' on-green' : '');
  $('chargeDot').title = `BQ25896 CHRG_STAT=${chrgStat}`;
}

// ── buttons (active-low; idle high) ──
const KEYPINS = {
  up: ['B', 10], down: ['C', 6], left: ['B', 11], right: ['B', 12],
  ok: ['H', 3], back: ['C', 13],
};
const keyPinObjs = {};
const held = new Set();
function pressKey(name, down) {
  ensureAudio();                       // any press is a user gesture
  const pinObj = keyPinObjs[name];
  if (!pinObj) return;
  if (down) {
    if (held.has(name)) return;
    held.add(name); stats.presses++;
    try { pinObj.write(false); } catch {}   // pressed = low (pull-up idle)
  } else {
    if (!held.delete(name)) return;
    try { pinObj.write(true); } catch {}
  }
  const btn = document.querySelector(`[data-key="${name}"]`);
  if (btn) btn.classList.toggle('on', down);
}
document.querySelectorAll('[data-key]').forEach((el) => {
  const name = el.dataset.key;
  el.addEventListener('pointerdown', (e) => {
    e.preventDefault();
    try { el.setPointerCapture(e.pointerId); } catch {}
    pressKey(name, true);
  });
  const release = () => pressKey(name, false);
  el.addEventListener('pointerup', release);
  el.addEventListener('pointercancel', release);
  el.addEventListener('lostpointercapture', release);
  el.addEventListener('contextmenu', (e) => e.preventDefault());
});
const DOMKEY = {
  ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right',
  Enter: 'ok', Backspace: 'back', Escape: 'back',
};
document.addEventListener('keydown', (e) => {
  const name = DOMKEY[e.key];
  if (!name) return;
  e.preventDefault();
  pressKey(name, true);
});
document.addEventListener('keyup', (e) => {
  const name = DOMKEY[e.key];
  if (!name) return;
  e.preventDefault();
  pressKey(name, false);
});

// ── topbar ──
$('btnReset').addEventListener('click', () => location.reload());
$('btnPause').addEventListener('click', () => {
  paused = !paused;
  $('btnPause').textContent = paused ? 'Resume' : 'Pause';
});
$('btnFull').addEventListener('click', () => {
  const el = $('screenWrap');
  if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
  else el.requestFullscreen().catch(() => {});
});
$('btnSound').addEventListener('click', () => {
  soundOn = !soundOn;
  ensureAudio();
  $('btnSound').textContent = soundOn ? 'Sound: On' : 'Sound: Off';
  $('btnSound').setAttribute('aria-pressed', String(soundOn));
});
$('btnClear').addEventListener('click', () => { uartBuf = ''; $('uart').textContent = ''; });
let logHidden = false;
$('btnLog').addEventListener('click', () => {
  logHidden = !logHidden;
  document.body.classList.toggle('nolog', logHidden);
  document.body.classList.toggle('noguide', logHidden);
  $('btnLog').textContent = logHidden ? 'Show log' : 'Hide log';
});

// ── debug/test surface ──
window.__flipper = {
  get emu() { return emu; },
  get phase() { return phase; },
  get ready() { return startupSeen; },
  get paused() { return paused; },
  get inst() { return instTotal; },
  get frames() { return emu && emu.st756x ? emu.st756x.frame() : 0; },
  fbNonzero,
  press: (name, down) => pressKey(name, down),
  speaker: () => ({ ...speaker, ...stats, tim16: tim16Raw }),
  vibro: () => vibroOn,
  battery: () => ({
    soc: u16(gaugeRegs, 0x2C), mv: u16(gaugeRegs, 0x08),
    tempC: u16(gaugeRegs, 0x06) / 10 - 273.15, mAh: u16(gaugeRegs, 0x10),
    sec: GS.sec, dfCommits: GS.dfCommits, chgWrites,
  }),
  uartTail: () => uartBuf.slice(-2000),
  audio: () => (audioCtx ? audioCtx.state : 'none'),
};

// ── boot + step driver ──
const yieldNow = () => new Promise((r) => setTimeout(r, 0));
const yieldFrame = () => new Promise((r) => requestAnimationFrame(() => r()));
async function waitUnpaused() {
  while (paused) await new Promise((r) => setTimeout(r, 60));
}
function checkFault() {
  try {
    const f = emu.faultInfo();
    if (f) {
      phase = 'fault';
      setStatus(`guest fault at PC 0x${(f.pc >>> 0).toString(16)}`, 'error');
      appendUart(`\n[flipper-demo] FAULT ${JSON.stringify(f)}\n`);
      return true;
    }
  } catch {}
  return false;
}
function stepCount(r, n) {
  if (r && typeof r.instCount === 'number') instTotal = r.instCount;
  else instTotal += n;
}
async function fetchFirst(urls) {
  let lastErr = null;
  for (const u of urls) {
    try {
      const r = await fetch(u);
      if (r.ok) return new Uint8Array(await r.arrayBuffer());
      lastErr = new Error(`${u}: HTTP ${r.status}`);
    } catch (e) { lastErr = e; }
  }
  throw lastErr || new Error('fetch failed');
}
let rngX = 0x2545F491;
function seedRng(words) {
  try {
    if (typeof bindings.rng_seed_entropy !== 'function') return;
    const buf = new Uint32Array(words);
    for (let i = 0; i < words; i++) { rngX = (rngX * 1664525 + 1013904223) >>> 0; buf[i] = rngX; }
    bindings.rng_seed_entropy(buf);
  } catch {}
}
function maybeTopUpRng() {
  try {
    if (typeof bindings.rng_entropy_avail === 'function' && bindings.rng_entropy_avail() < 2000) seedRng(50000);
  } catch {}
}

let svdTextCache = null;
// DfuSe (.dfu update image) -> raw flash bin. Flipper bundles use the
// ST DfuSe container: 11B file prefix, per-target 274B prefix (element
// count at +270 in Flipper's generated files), then (addr,size,data)
// elements. Segments are rebased to the lowest address (the CM4 image
// is one element at 0x08000000 in every bundle checked).
function parseDfuToBin(raw) {
  const u8 = raw instanceof Uint8Array ? raw : new Uint8Array(raw);
  const dv = new DataView(u8.buffer, u8.byteOffset, u8.byteLength);
  const sig = (o, n) => String.fromCharCode(...u8.slice(o, o + n));
  if (u8.length < 300 || sig(0, 5) !== 'DfuSe') throw new Error('not a DFU image');
  let off = 11;
  const segs = [];
  const ntargets = u8[10];
  for (let t = 0; t < ntargets; t++) {
    if (sig(off, 6) !== 'Target') throw new Error('bad DFU target header');
    const nelem = dv.getUint32(off + 270, true);
    off += 274;
    for (let e = 0; e < nelem; e++) {
      const addr = dv.getUint32(off, true), size = dv.getUint32(off + 4, true);
      off += 8;
      segs.push([addr, u8.slice(off, off + size)]);
      off += size;
    }
  }
  if (!segs.length) throw new Error('empty DFU image');
  const base = Math.min(...segs.map((s) => s[0]));
  const end = Math.max(...segs.map((s) => s[0] + s[1].length));
  if (end - base > 0x100000) throw new Error('DFU image larger than 1MB flash');
  const img = new Uint8Array(end - base);
  for (const [a, b] of segs) img.set(b, a - base);
  return img;
}

async function runPhases(firmware, token) {
  phase = 'load';
  setStatus('loading firmware + SVD…');
  let svdXml = svdTextCache;
  try {
    if (!svdXml) {
      svdXml = await fetch('vendor/stm32wb55xx.svd').then((r) => { if (!r.ok) throw new Error('SVD HTTP ' + r.status); return r.text(); });
      svdTextCache = svdXml;
    }
  } catch (e) {
    phase = 'fault';
    setStatus('load failed: ' + e.message, 'error');
    appendUart('\n[flipper-demo] load failed: ' + e.message + '\n');
    return;
  }
  if (token !== bootToken) return;
  try {
    emu = await createEmulator({
      firmware, bindings, svdXml, svdFile: 'stm32wb55xx.svd',
      wasmUrl: 'vendor/stm32_periph_wasm_bg.wasm?v=325',
      flash_size: 0x100000, ram_size: 0x40000,
      uart_addr: 0x48008000,
      enable_irqs: true,
      tb: false, // interp: TB blocks corrupt FreeRTOS list state in run phase at every fuel cap tried (§319); admission serves node/other guests
      ext_devices: {
        i2cDevices: [gauge, charger],
        st756x: { spi: 'SPI2', cs: 'PC3', dc: 'PB1' },
        spiRegfiles,
        spiDevices: [spi1Tap],
      },
    });
  } catch (e) {
    phase = 'fault';
    setStatus('boot failed: ' + e.message, 'error');
    appendUart('\n[flipper-demo] boot failed: ' + e.message + '\n');
    return;
  }
  if (token !== bootToken) { try { emu.close(); } catch {} emu = null; return; }
  // CC1101 GDO0 low at start; buttons idle high (pull-up); vibro pin handle.
  try { bindings.gpio_set_input(0, 1, false); } catch {}
  for (const [name, [port, num]] of Object.entries(KEYPINS)) {
    try {
      keyPinObjs[name] = emu.pin(port, num);
      keyPinObjs[name].write(true);
    } catch {}
  }
  try { vibroPin = emu.pin('A', 8); } catch {}
  seedRng(200000);
  paintLcd();
  pollBattery();
  $('runDot').className = 'dot on-green';

  // Phase 1: boot at 200k-step chunks to "Startup complete". ONE step per
  // slice + UART check after every step (probe-exact): the §247 fine window
  // must start within one 200k step of the Startup-complete print —
  // overshooting it at coarse cadence re-enters the corrupted state.
  phase = 'boot';
  setStatus('booting CM4 firmware (200k-step boot phase)…');
  let bootInst = 0;
  while (!startupSeen) {
    await waitUnpaused();
    if (token !== bootToken) return;
    const r = emu.step(200000);
    stepCount(r, 200000);
    bootInst += 200000;
    drainUart();
    stats.slices++;
    if (stats.slices % 10 === 0) $('stats').textContent = `boot ${(bootInst / 1e6).toFixed(0)}M inst`;
    tickSpeed();
    if (r && r.stopped) break;
    if (checkFault()) return;
    // Yield every 4th slice: the UART check above still runs per step
    // (the §315 overshoot law is about step batching, not yields);
    // setTimeout(0) yields cost ~1-4ms each and dominated boot wall.
    if ((stats.slices & 3) === 0) await yieldNow();
  }
  appendUart('\n[flipper-demo] Startup complete seen — fine window step(1) x' + FINE_TOTAL + ' (§247)\n');
  paintUart(true);

  // Phase 2: step(1) through the post-boot fine window (§247 cadence law).
  phase = 'fine';
  setStatus('post-boot fine window: step(1)…');
  while (fineDone < FINE_TOTAL) {
    await waitUnpaused();
    if (token !== bootToken) return;
    const n = Math.min(4000, FINE_TOTAL - fineDone);
    for (let i = 0; i < n; i++) {
      const r = emu.step(1);
      if (r && typeof r.instCount === 'number') instTotal = r.instCount;
    }
    fineDone += n;
    drainUart();
    paintLcd();
    pollSpeaker();
    pollVibro();
    stats.slices++;
    $('stats').textContent = `fine ${fineDone}/${FINE_TOTAL} · frames ${emu.st756x ? emu.st756x.frame() : 0}`;
    tickSpeed();
    if (checkFault()) return;
    await yieldNow();
  }

  // Phase 3: run — step(1000) bursts, wall-budgeted per rAF slice.
  phase = 'run';
  setStatus('running — Flipper UI live (press D-pad / OK)');
  let lastStatsAt = performance.now(), lastInstSnap = instTotal, mips = 0;
  for (;;) {
    await waitUnpaused();
    if (token !== bootToken) return;
    const t0 = performance.now();
    let guard = 0;
    while (performance.now() - t0 < 32 && guard++ < 100) {
      const r = emu.step(100000);
      if (r && typeof r.instCount === 'number') instTotal = r.instCount;
      if (r && r.stopped) break;
    }
    drainUart();
    maybeTopUpRng();
    paintLcd();
    pollSpeaker();
    pollVibro();
    stats.slices++;
    tickSpeed();
    const now = performance.now();
    if (now - lastStatsAt >= 1000) {
      mips = (instTotal - lastInstSnap) / ((now - lastStatsAt) / 1000) / 1e6;
      lastInstSnap = instTotal; lastStatsAt = now;
      $('stats').textContent = `run ${mips.toFixed(1)} MIPS (${(mips / REAL_MHZ).toFixed(2)}× real) · frames ${emu.st756x ? emu.st756x.frame() : 0} · fb ${fbNonzero()}/1024 nz · ${(instTotal / 1e6).toFixed(1)}M inst`;
      $('lcdFrames').textContent = `LCD frames: ${emu.st756x ? emu.st756x.frame() : 0} · bytes ${emu.st756x ? emu.st756x.bytes() : 0}`;
      pollBattery();
    }
    if (checkFault()) return;
    await yieldFrame();
  }
}

function startFirmware(firmware, label) {
  const token = ++bootToken;
  try { if (emu) emu.close(); } catch {}
  emu = null;
  startupSeen = false; fineDone = 0; instTotal = 0; uartBuf = ''; lcdHash = -1;
  spdLastInst = 0; spdMips = 0; stats.slices = 0;
  const ue = $('uart'); if (ue) ue.textContent = '';
  setStatus(label + ' — loading…');
  runPhases(firmware, token).catch((e) => {
    if (token !== bootToken) return;
    phase = 'fault';
    setStatus('boot failed: ' + (e && e.message || e), 'error');
    console.error(e);
  });
}

async function fetchFirmware(key) {
  const fw = FIRMWARES[key];
  const buf = await fetchFirst(fw.paths);
  return { bytes: buf instanceof Uint8Array ? buf : new Uint8Array(buf), label: fw.label };
}

$('fwSel').addEventListener('change', async (e) => {
  const key = e.target.value;
  if (key === '__upload__' || key === '__custom__') return;
  try {
    const { bytes, label } = await fetchFirmware(key);
    startFirmware(bytes, label);
  } catch (err) {
    setStatus('load failed: ' + err.message, 'error');
    appendUart('\n[flipper-demo] load failed: ' + err.message + '\n');
  }
});
$('btnFwUpload').addEventListener('click', () => $('fwFile').click());
$('fwFile').addEventListener('change', async (e) => {
  const file = e.target.files && e.target.files[0];
  e.target.value = '';
  if (!file) return;
  try {
    const raw = new Uint8Array(await file.arrayBuffer());
    let bytes = raw;
    if (raw.length >= 5 && String.fromCharCode(raw[0], raw[1], raw[2], raw[3], raw[4]) === 'DfuSe') {
      bytes = parseDfuToBin(raw);
    }
    if (bytes.length > 0x100000) throw new Error('image larger than 1MB flash (' + bytes.length + ' bytes)');
    const sel = $('fwSel');
    const old = sel.querySelector('option[value="__custom__"]');
    if (old) old.remove();
    const opt = document.createElement('option');
    opt.value = '__custom__';
    opt.textContent = 'Custom: ' + file.name;
    sel.appendChild(opt);
    sel.value = '__custom__';
    startFirmware(bytes, 'Custom ' + file.name);
  } catch (err) {
    setStatus('upload failed: ' + err.message, 'error');
    appendUart('\n[flipper-demo] upload failed: ' + err.message + '\n');
  }
});

fetchFirmware('official').then(({ bytes, label }) => startFirmware(bytes, label)).catch((e) => {
  phase = 'fault';
  setStatus('load failed: ' + e.message, 'error');
});
