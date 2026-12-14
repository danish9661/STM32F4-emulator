// OpenMV4 (MicroPython, STM32H743) full USB enumeration + CDC REPL
// regression: boots the real firmware (linked at 0x08040000), waits for
// the guest's dwc2 init (GINTMSK programmed), then plays a real host
// enumeration (reset -> descriptors -> address -> configuration ->
// CDC SET_LINE_CODING before SET_LINE_STATE, wIndex=0), breaks out of
// the frozen _boot.py sleep loop with Ctrl-C, and evaluates
// print(40+2) over EP2 CDC (the data endpoints are EP2 both ways;
// EP1 is the notification endpoint). EP2 IN is polled every step —
// the model's single IN blob overwrites between polls at coarse
// granularity (AGENTS.md §60 harness note).
// Firmware: firmware/openmv4/ (OpenMV MIT).
import { readFileSync, writeSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const rd = (n) => new Uint8Array(readFileSync(new URL(`../firmware/openmv4/${n}`, import.meta.url)));
const firmware = rd('firmware.bin');
const romfs = rd('romfs0.img');
const svdXml = readFileSync(new URL('./vendor/stm32h743.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const emu = await createEmulator({
  firmware, bindings, svdXml, wasmInit: wasmBytes,
  flash_size: 0x200000, ram_size: 0x20000, vector_table: 0x08040000,
  extra_ram: [
    { addr: 0x00000000, size: 0x10000 }, { addr: 0x24000000, size: 0x80000 },
    { addr: 0x30000000, size: 0x48000 }, { addr: 0x38000000, size: 0x10000 },
  ],
  extra_mem: [{ addr: 0x081e0000, data: romfs }],
  ext_devices: {}, enable_irqs: true, fpDp: true, uart_addr: 0x40004800,
});
const r32 = (a) => { try { return emu.read32(a) >>> 0; } catch { return 0xdeadbeef; } };
const OTG = 0x40080000;
const U8 = (a) => Uint8Array.from(a);
const dec = new TextDecoder('latin1');
const STEP_INST = 2000, MAXSTEPS = 200000; // small steps: the guest writes echo/result/prompt as separate IN blobs; at 20k-inst steps they overwrite each other in the single session blob before the poll (observed: answer degenerated to '2')
const t0 = Date.now();
let ep2text = '', fault = null;
const drainEp2 = () => {
  for (;;) {
    let st = 0; try { st = bindings.usb_in_status(2); } catch { break; }
    if (st !== 1) break;
    ep2text += dec.decode(Uint8Array.from(bindings.usb_take_in(2) || []));
  }
};
// EP0 script: SET_LINE_CODING (op 8, wIndex=0) BEFORE SET_LINE_STATE
// (op 9). The guest's IDE-protocol flag keys off the baud rate at
// DTR time; 115200 keeps stdio enabled (AGENTS.md §60).
const OPS = [
  ['devdesc', [0x80,0x06,0x00,0x01,0,0,64,0], null],
  ['cfgdesc', [0x80,0x06,0x00,0x02,0,0,0xFF,0], null],
  ['str0', [0x80,0x06,0x00,0x03,0,0,0xFF,0], null],
  ['str1', [0x80,0x06,0x01,0x03,0,0x09,0x04,0], null],
  ['str2', [0x80,0x06,0x02,0x03,0,0,0xFF,0], null],
  ['setaddr', [0x00,0x05,0x05,0,0,0,0,0], null],
  ['cfgdesc2', [0x80,0x06,0x00,0x02,0,0,0xFF,0], null],
  ['setconf', [0x00,0x09,0x01,0,0,0,0,0], null],
  ['lineCoding', [0x21,0x20,0,0,0x00,0,0,0], [0x00,0xC2,0x01,0x00,0x00,0x00,0x08]],
  ['lineState', [0x21,0x22,0x03,0x00,0x00,0,0,0], null],
];
const results = {};
let phase = 'boot', op = 0, opState = 0, opWait = 0, settle = 0;
let inGot = [], ctrlcTarget = 0, ctrlcDone = 0, sentPrint = false, step = 0;
for (; step < MAXSTEPS; step++) {
  const r = emu.step(STEP_INST);
  emu.drainUart();
  drainEp2();
  fault = emu.faultInfo();
  if (fault || r.stopped) break;
  if (phase === 'boot') {
    // Guest dwc2 init done once GINTMSK is programmed; firing the bus
    // reset before that lets the guest's own core reset wipe the latch.
    if (r32(OTG + 0x18) !== 0) {
      writeSync(1, `OPENMV guest usb init seen step=${step}\n`);
      bindings.usb_reset();
      phase = 'reset'; settle = 0;
    }
  } else if (phase === 'reset') {
    if (++settle >= 20) { bindings.usb_enumerated(); phase = 'enum'; op = 0; opState = 0; opWait = step; }
  } else if (phase === 'enum') {
    if (op >= OPS.length) {
      phase = 'ctrlc'; ctrlcTarget = step + 300; ctrlcDone = 0;
      writeSync(1, `OPENMV enumeration done step=${step}\n`);
      continue;
    }
    const [name, setup, dataOut] = OPS[op];
    if (opState === 0) {
      try { bindings.usb_inject_setup(U8(setup)); } catch {}
      inGot = []; opState = dataOut ? 2 : 1; opWait = step;
    } else if (opState === 2) {
      // line-coding data stage, sent after a few steps like a host stack
      if (step - opWait >= 5) {
        try { bindings.usb_inject_out(0, U8(dataOut)); } catch {}
        opState = 1; opWait = step;
      }
    } else {
      let st = 0; try { st = bindings.usb_in_status(0); } catch {}
      if (st === 2) {
        results[name] = 'STALL'; op++; opState = 0; opWait = step;
      } else if (st === 1) {
        const b = Uint8Array.from(bindings.usb_take_in(0) || []);
        inGot.push(...b);
        if (b.length < 64) {
          results[name] = dataOut ? 'OK' : Buffer.from(inGot).toString('hex');
          if (!dataOut) { try { bindings.usb_inject_out(0, new Uint8Array(0)); } catch {} }
          op++; opState = 0; opWait = step;
        } else opWait = step;
      } else if (step - opWait > 4000) {
        results[name] = 'TIMEOUT'; op++; opState = 0; opWait = step;
      }
    }
  } else if (phase === 'ctrlc') {
    // The guest boots into a frozen _boot.py blink loop (time.sleep_ms);
    // Ctrl-C (0x03, the breakchar) schedules a keyboard interrupt that
    // drops it into the REPL. Three spaced presses, then CR + eval.
    if (step >= ctrlcTarget && ctrlcDone < 3) {
      try { bindings.usb_inject_out(2, U8([3])); } catch {}
      ctrlcDone++; ctrlcTarget = step + 600;
      if (ctrlcDone === 3) { phase = 'eval'; opWait = step; }
    }
  } else if (phase === 'eval') {
    // Probe-exact cadence (probe_openmv_cdcdstate): CR, wait 400 steps,
    // one print. Packets sent too soon after a flush lose their head
    // bytes (the guest answers '2' to the truncated tail), so cycles
    // repeat with the same spacing until the answer lands.
    if (sentPrint === false && step - opWait >= 4000) {
      try { bindings.usb_inject_out(2, U8([13])); } catch {}
      sentPrint = 'cr'; opWait = step;
    } else if (sentPrint === 'cr' && step - opWait >= 4000) {
      try { bindings.usb_inject_out(2, U8([...'print(40+2)\r'].map(c => c.charCodeAt(0)))); } catch {}
      sentPrint = 'eval'; opWait = step;
    } else if (sentPrint === 'eval' && step - opWait > 8000) {
      try { bindings.usb_inject_out(2, U8([13])); } catch {}
      sentPrint = 'cr'; opWait = step;
    }
    if (ep2text.includes('OPENMV4 with STM32H743') && ep2text.includes('42\r\n')) break;
  }
}
try { emu.close(); } catch {}
const dev = Buffer.from(results.devdesc || '', 'hex');
const checks = [
  ['no fault', !fault],
  ['devdesc 18B', dev.length === 18],
  ['setconf ok', results.setconf !== undefined && results.setconf !== 'STALL' && results.setconf !== 'TIMEOUT'],
  ['lineCoding ok', results.lineCoding === 'OK'],
  ['REPL banner', ep2text.includes('OPENMV4 with STM32H743')],
  ['repl prompt', ep2text.includes('>>>')],
  ['eval print(40+2)=42', ep2text.includes('42\r\n')],
];
let ok = true;
for (const [name, pass] of checks) {
  console.log(`${pass ? 'PASS' : 'FAIL'} ${name}`);
  if (!pass) ok = false;
}
console.log(`OPENMV-REPL ${ok ? 'PASS' : 'FAIL'} steps=${step} wall=${Date.now() - t0}ms results=${JSON.stringify(results)}`);
if (!ok) console.log('EP2 tail:', JSON.stringify(ep2text.slice(-400)));
process.exit(ok ? 0 : 1);
