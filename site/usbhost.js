// In-browser USB host for the usb_cdc_test demo preset: plays the same
// scripted enumeration + echo as site/test_usb.mjs, but event-driven —
// `frame(uartText)` is called by the runner loop (emu-worker per step,
// app.js per rAF) and drains every immediately-satisfiable script op
// per call (see frame()). No gateway involved (USB has no gateway
// backend; this is the netsim equivalent for USB).
//
// Phases mirror the node test: reset -> enum-done -> GET_DESCRIPTOR
// (device/config/string) -> SET_ADDRESS -> SET_CONFIGURATION ->
// SET_CONTROL_LINE_STATE -> SET_LINE_CODING -> 2x bulk echo. Takes block
// phase advance until the firmware answers; status-stage ZLPs are
// fire-and-forget (the firmware consumes them without replying).
//
// Class scripts by opts.kind ('cdc' default | 'hid' | 'msc' | 'betaflight'):
// 'betaflight' plays the Betaflight unified-F405 enumeration (AGENTS §231:
// register-gated USB-core-on wait via opts.probe, cfg9->cfgFull dynamic
// length, CDC line coding, then auto-'#' on EP1 OUT) and FORWARDS EP1..3 IN
// text to the caller (frame() returns it) so the CLI lands in the Serial
// area; typed bytes (bulkOut) go to EP1 OUT once 'Entering CLI' is seen.
// HID adds
// the report-descriptor fetch + SET_PROTOCOL/SET_IDLE + interrupt-IN
// reports; MSC adds bulk-only transport (CBW EP1 OUT, data+CSW EP1 IN:
// TEST UNIT READY / INQUIRY / REQUEST SENSE / READ CAPACITY(10) /
// READ(10)). Sequences mirror .pw-scratch/probe_usb_hid.mjs and
// probe_usb_msc.mjs (the node proofs); the model EP machinery
// (inject/take/status/stall) is class-agnostic.

const SETUPS = {
    dev: [0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00],
    cfg: [0x80, 0x06, 0x00, 0x02, 0x00, 0x00, 0xFF, 0x00],
    str: [0x80, 0x06, 0x00, 0x03, 0x00, 0x00, 0xFF, 0x00],
    str9: [0x80, 0x06, 0x09, 0x03, 0x00, 0x00, 0xFF, 0x00], // missing string -> STALL round-trip
    addr: [0x00, 0x05, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00],
    conf: [0x00, 0x09, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00],
    str2: [0x80, 0x06, 0x02, 0x03, 0x00, 0x00, 0xFF, 0x00],
    lineState: [0x21, 0x22, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00],
    lineCoding: [0x21, 0x20, 0, 0, 7, 0, 0, 0],
};
const LINE_CODING_BYTES = [0x00, 0xC2, 0x01, 0x00, 0x00, 0x00, 0x08];
const ECHO1 = [72, 101, 108, 108, 111, 85, 83, 66]; // HelloUSB
const ECHO2 = [87, 111, 114, 108, 100, 33, 33, 33]; // World!!!

// HID class SETUPs (probe_usb_hid.mjs): report descriptor via class
// GET_DESCRIPTOR (type 0x22), SET/GET_PROTOCOL, SET/GET_IDLE, SET_REPORT.
const HID_SETUPS = {
    reportDesc: [0x81, 0x06, 0x00, 0x22, 0x00, 0x00, 0xFF, 0x00],
    setProto: [0x21, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    getProto: [0xA1, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00],
    setIdle: [0x21, 0x0A, 0x00, 0x7D, 0x00, 0x00, 0x00, 0x00],
    getIdle: [0xA1, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00],
    setReport: [0x21, 0x09, 0x00, 0x02, 0x00, 0x00, 0x01, 0x00],
    getMaxLun: [0xA1, 0xFE, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00],
};
// MSC CBW (31B): 'USBC' sig, LE tag/len, flags, LUN0, CB length, CDB.
function cbwBytes(tag, flags, xferLen, cdb) {
    const b = new Array(31).fill(0);
    b[0] = 0x55; b[1] = 0x53; b[2] = 0x42; b[3] = 0x43;
    b[4] = tag & 0xff; b[5] = (tag >> 8) & 0xff; b[6] = (tag >> 16) & 0xff; b[7] = (tag >> 24) & 0xff;
    b[8] = xferLen & 0xff; b[9] = (xferLen >> 8) & 0xff; b[10] = (xferLen >> 16) & 0xff; b[11] = (xferLen >> 24) & 0xff;
    b[12] = flags; b[14] = 16;
    for (let i = 0; i < cdb.length; i++) b[15 + i] = cdb[i] & 0xff;
    return b;
}

export function createUsbHost(bindings, opts = {}) {
    const U8 = (a) => Uint8Array.from(a);
    // HS mode: drive the HS block (0x40040000, IRQ 77) through the usb_hs_*
    // exports instead of the FS ones. Same script, same checks — the HS
    // core is the FS device core in FS-mode personality.
    const hs = !!opts.hs;
    const api = hs ? {
        reset: () => bindings.usb_hs_reset(),
        enumerated: () => bindings.usb_hs_enumerated(),
        injectSetup: (d) => bindings.usb_hs_inject_setup(d),
        injectOut: (ep, d) => bindings.usb_hs_inject_out(ep, d),
        inStatus: (ep) => bindings.usb_hs_in_status(ep),
        takeIn: (ep) => bindings.usb_hs_take_in(ep),
        outStatus: (ep) => bindings.usb_hs_out_status(ep),
    } : {
        reset: () => bindings.usb_reset(),
        enumerated: () => bindings.usb_enumerated(),
        injectSetup: (d) => bindings.usb_inject_setup(d),
        injectOut: (ep, d) => bindings.usb_inject_out(ep, d),
        inStatus: (ep) => bindings.usb_in_status(ep),
        takeIn: (ep) => bindings.usb_take_in(ep),
        outStatus: (ep) => bindings.usb_out_status(ep),
    };
    // Script: each entry runs once, in order. `take` entries poll until
    // the IN blob arrives (STALl aborts the run loudly). `takeStall`
    // waits for status 2 (STALL handshake asserted), `waitClear` waits
    // for the matching UART marker then for status to leave 2 (handshake
    // cleared) — the STALL set/clear round-trip mirror of test_usb.mjs.
    const kind = opts.kind === 'hid' ? 'hid' : opts.kind === 'msc' ? 'msc' : opts.kind === 'betaflight' ? 'betaflight' : 'cdc';
    // Betaflight-kind state: captured descriptor bytes (cfg9 total length),
    // all CDC IN text seen (waitCdc marker), text drained this frame (the
    // returned value the runners append to Serial), CLI-entry flag gating
    // the live bulk-OUT tap, and per-op frame counters (delay/probe waits).
    const cap = {};
    let cdcAll = '', fwdText = '', cliEntered = false;
    const opCounts = new Map();
    const BF_LINE_STATE = [0x21, 0x22, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00];
    const bfRetryHash = () => {
        try { api.injectSetup(U8(BF_LINE_STATE)); } catch (e) {}
        try { api.injectOut(1, U8([0x23])); } catch (e) {}
    };
    const enumHead = [
        { waitUart: 'USB init done' },
        { fire: () => api.reset() },
        { waitUart: 'USBRST' },
        { fire: () => api.enumerated() },
        { waitUart: 'ENUMDNE' },
        { setup: SETUPS.dev }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: SETUPS.cfg }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: SETUPS.str }, { take: 0 }, { out: { ep: 0, data: [] } },
    ];
    const script = kind === 'hid' ? [
        ...enumHead,
        { setup: SETUPS.str2 }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: SETUPS.addr }, { take: 0 },
        { setup: SETUPS.conf }, { take: 0 },
        { waitUart: 'USB enum done' },
        { take: 1 }, // periodic report 1 (interrupt-IN)
        { setup: HID_SETUPS.reportDesc }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: HID_SETUPS.setProto }, { take: 0 },
        { setup: HID_SETUPS.getProto }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: HID_SETUPS.setIdle }, { take: 0 },
        { setup: HID_SETUPS.getIdle }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: HID_SETUPS.setReport },
        { out: { ep: 0, data: [0x02] } }, { take: 0 },
        { take: 1 }, // report 2
        { setup: SETUPS.str9 }, { takeStall: 0 },
        { waitClear: { marker: 'USB stall clear', ep: 0 } },
        { take: 1 }, // report 3
        { waitUart: 'USB hid done' },
    ] : kind === 'msc' ? [
        ...enumHead,
        { setup: SETUPS.str2 }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: SETUPS.addr }, { take: 0 },
        { setup: SETUPS.conf }, { take: 0 },
        { waitUart: 'USB enum done' },
        { setup: HID_SETUPS.getMaxLun }, { take: 0 }, { out: { ep: 0, data: [] } },
        { out: { ep: 1, data: cbwBytes(0x11111111, 0x00, 0, [0x00]) } }, { take: 1 }, // TUR CSW
        { out: { ep: 1, data: cbwBytes(0x22222222, 0x80, 36, [0x12, 0, 0, 0, 36]) } }, { take: 1 }, { take: 1 }, // INQUIRY data+CSW
        { out: { ep: 1, data: cbwBytes(0x33333333, 0x80, 18, [0x03, 0, 0, 0, 18]) } }, { take: 1 }, { take: 1 }, // REQUEST SENSE
        { out: { ep: 1, data: cbwBytes(0x44444444, 0x80, 8, [0x25]) } }, { take: 1 }, { take: 1 }, // READ CAPACITY
        { out: { ep: 1, data: cbwBytes(0x01020304, 0x80, 1024, [0x28, 0, 0, 0, 0, 2, 0, 0, 2, 0]) } }, { take: 1 }, { take: 1 }, // READ(10) data+CSW
        { waitUart: 'USB msc done' },
    ] : kind === 'betaflight' ? [
        // §231 probe queue (STEP=400 cadence there; frame() here is called
        // per 100k-inst step in both runners, so frame delays are calibrated
        // in ~100k-inst units: reset settle 1500*400=600k -> 6 frames, the
        // post-enum settle before '#' 2000*400=800k -> 8 frames).
        { waitProbe: true, fallbackFrames: 300 },
        { fire: () => api.reset() },
        { delayFrames: 6 },
        { fire: () => api.enumerated() },
        // >=2: delayFrames:1 would advance in the SAME frame enumerated()
        // fired, injecting the first SETUP before the guest processes
        // ENUMDONE (node diag: RXFLVL queued but never serviced; the §231
        // inline probe's 1-step settle responds instantly).
        { delayFrames: 2 },
        { setup: [0x80, 0x06, 0x00, 0x01, 0, 0, 64, 0] }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: [0x80, 0x06, 0x00, 0x02, 0, 0, 9, 0] }, { take: 0, capture: 'cfg9' }, { out: { ep: 0, data: [] } },
        { setupDyn: (s) => { const t = s.cfg9; if (!t || t.length < 4) return null; const n = t[2] | (t[3] << 8); return [0x80, 0x06, 0x00, 0x02, 0, 0, n & 0xff, (n >> 8) & 0xff]; } },
        { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: [0x80, 0x06, 0x00, 0x03, 0, 0, 0xFF, 0] }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: [0x00, 0x05, 0x05, 0, 0, 0, 0, 0] }, { take: 0 },
        { setup: [0x80, 0x06, 0x01, 0x03, 0x09, 0x04, 0xFF, 0] }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: [0x80, 0x06, 0x02, 0x03, 0x09, 0x04, 0xFF, 0] }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: [0x00, 0x09, 0x01, 0, 0, 0, 0, 0] }, { take: 0 },
        { setup: BF_LINE_STATE }, { take: 0 },
        { setup: SETUPS.lineCoding }, { out: { ep: 0, data: LINE_CODING_BYTES } }, { take: 0 },
        { setup: [0xA1, 0x21, 0, 0, 0, 0, 7, 0] }, { take: 0 }, { out: { ep: 0, data: [] } },
        { delayFrames: 8 },
        { out: { ep: 1, data: [0x23] } }, // '#' -> Entering CLI Mode (EP1 OUT, §231)
        { waitCdc: 'Entering CLI', timeoutFrames: 2000, retry: bfRetryHash },
    ] : [
        ...enumHead,
        { setup: SETUPS.str9 }, { takeStall: 0 },
        { waitClear: { marker: 'USB stall clear', ep: 0 } },
        { setup: SETUPS.addr }, { take: 0 },
        { setup: SETUPS.conf }, { take: 0 },
        { waitUart: 'USB enum done' },
        { setup: SETUPS.lineState }, { take: 0 },
        { setup: SETUPS.lineCoding },
        { out: { ep: 0, data: LINE_CODING_BYTES } }, { take: 0 },
        { out: { ep: 1, data: ECHO1 } }, { take: 1 },
        { out: { ep: 1, data: ECHO2 } }, { take: 1 },
    ];
    let pc = 0;
    let done = false;
    // Live bulk-OUT tap for the page's serial-input box (USB CDC target).
    // bulkOut() stages bytes; frame() drains them whenever the script is
    // past enumeration — independently of pc, so the tap stays live after
    // the scripted echoes complete (when done=true the script no longer
    // runs, but typed lines must still reach EP1 OUT).
    const liveBulk = [];
    const bulkOut = (bytes) => {
        for (const b of bytes) liveBulk.push(b & 0xFF);
    };

    // Betaflight bulk-IN drain: EP1..3 IN blobs (§231 probe drained 1-3)
    // decode into cdcAll (waitCdc marker source) and fwdText (this frame's
    // return value — the Serial area). EP0 stays script-owned.
    const drainBulkIn = () => {
        for (const ep of [1, 2, 3]) {
            for (;;) {
                let st = 0;
                try { st = api.inStatus(ep); } catch (e) { break; }
                if (st !== 1) break;
                let b;
                try { b = api.takeIn(ep); } catch (e) { break; }
                if (!b || !b.length) break;
                const t = new TextDecoder().decode(b instanceof Uint8Array ? b : Uint8Array.from(b));
                cdcAll += t; fwdText += t;
            }
        }
    };

    const frameBody = (uartText) => {
        // Live tap first: typed bytes go to EP1 OUT as soon as the
        // firmware is past enumeration (else injectOut has no endpoint
        // to land on). Runs even when the script is done.
        if (((kind === 'cdc' && uartText.includes('USB enum done')) || (kind === 'betaflight' && cliEntered)) && liveBulk.length) {
            try { api.injectOut(1, U8(liveBulk.splice(0))); } catch (e) {}
        }
        // Drain-through: advance every immediately-satisfiable op in
        // this call instead of one op per call. The guest polls
        // USBRST/ENUMDNE/RXFLVL with 3M-iteration timeouts (~14M
        // instructions each); one-op-per-call multiplied host latency
        // by the script's op count, so a runner servicing frame() per
        // burst/rAF (not per step) could starve a poll before
        // enumerated() ever fired — GINTSTS then read 0x2001 (latch
        // landed) while the guest had already failed. Measured in
        // .pw-scratch/usb_cadence.mjs + usb_enumgate.mjs: per-step
        // framing passes at any step size; per-burst framing failed
        // at USBRST/ENUMDNE/RX gates before this change.
        // The loop stops at the first op it cannot complete now, and
        // right after an `out` op: the guest needs steps to consume
        // the status OUT (and run its rx_drain) before the next SETUP
        // status may enter the RXFIFO queue — draining would pop and
        // discard that SETUP status word.
        for (;;) {
            if (done || pc >= script.length) { done = true; return; }
            const op = script[pc];
            if (op.waitUart) {
                if (!uartText.includes(op.waitUart)) return;
                pc++; continue;
            }
            if (op.fire) { try { op.fire(); } catch (e) {} pc++; continue; }
            if (op.waitProbe) {
                // Betaflight waits for the guest USB core to come up
                // (GAHBCFG/DMAEN + GINTMSK, §231 probe) via opts.probe;
                // without a provider, fall back to a frame-count wait.
                let ready = false;
                if (opts.probe) { try { ready = !!opts.probe(); } catch (e) {} }
                if (ready) { opCounts.delete(pc); pc++; continue; }
                if (!opts.probe) {
                    const n = (opCounts.get(pc) || 0) + 1; opCounts.set(pc, n);
                    if (n >= (op.fallbackFrames || 300)) { opCounts.delete(pc); pc++; continue; }
                }
                return;
            }
            if (op.delayFrames) {
                const n = (opCounts.get(pc) || 0) + 1; opCounts.set(pc, n);
                if (n >= op.delayFrames) { opCounts.delete(pc); pc++; continue; }
                return;
            }
            if (op.setupDyn) {
                const s = op.setupDyn(cap);
                if (!s) return;
                try { api.injectSetup(U8(s)); } catch (e) {}
                pc++; continue;
            }
            if (op.waitCdc) {
                if (cdcAll.includes(op.waitCdc)) { cliEntered = true; opCounts.delete(pc); pc++; continue; }
                const n = (opCounts.get(pc) || 0) + 1; opCounts.set(pc, n);
                if (op.timeoutFrames && n >= op.timeoutFrames) {
                    opCounts.delete(pc);
                    if (op.retry) { try { op.retry(); } catch (e) {} }
                }
                return;
            }
            if (op.setup) {
                try { api.injectSetup(U8(op.setup)); } catch (e) {}
                pc++; continue;
            }
            if (op.out) {
                try { api.injectOut(op.out.ep, U8(op.out.data)); } catch (e) {}
                pc++; return; // stop-after-out (see above)
            }
            if (op.take !== undefined) {
                let st = 0;
                try { st = api.inStatus(op.take); } catch (e) {}
                if (st === 2) { done = true; return; } // STALL: stop driving
                if (st !== 1) return;
                try {
                    const b = api.takeIn(op.take);
                    if (op.capture && b && b.length) {
                        const prev = cap[op.capture] || new Uint8Array(0);
                        const nxt = new Uint8Array(prev.length + b.length);
                        nxt.set(prev); nxt.set(b instanceof Uint8Array ? b : Uint8Array.from(b), prev.length);
                        cap[op.capture] = nxt;
                    }
                } catch (e) {}
                pc++; continue;
            }
            if (op.takeStall !== undefined) {
                let st = 0;
                try { st = api.inStatus(op.takeStall); } catch (e) {}
                // The stall window is transient: the guest holds STALL
                // for a 200k-iteration spin (~1.2M instructions), shorter
                // than a burst-cadence frame interval, so polling the
                // status alone can miss it entirely (pc stuck here, the
                // next SETUP never injected, guest times out on RXFLVL —
                // .pw-scratch/usb_rxprobe.mjs, b16). The guest prints
                // 'USB stall set' immediately after asserting STALL, so
                // the marker is proof of assertion; waitClear then waits
                // for the actual clear (marker + status back to 0).
                if (st !== 2 && !uartText.includes('USB stall set')) return;
                pc++; continue; // handshake asserted — on to waitClear
            }
            if (op.waitClear) {
                if (!uartText.includes(op.waitClear.marker)) return;
                let st = 2, ost = 2;
                try { st = api.inStatus(op.waitClear.ep); } catch (e) {}
                try { ost = api.outStatus(op.waitClear.ep); } catch (e) {}
                if (st === 2 || ost === 2) return;
                pc++; continue; // cleared both dirs — continue enum
            }
            pc++;
        }
    };

    // Wrapper: drain CDC IN before the script sees this frame (so waitCdc
    // and the returned Serial text are current), run the script body, and
    // return this frame's forwarded text ('' for every other kind).
    const frame = (uartText) => {
        fwdText = '';
        if (kind === 'betaflight') { try { drainBulkIn(); } catch (e) {} }
        try { frameBody(uartText); } catch (e) {}
        return fwdText;
    };

    return { frame, bulkOut, get done() { return done; }, get cliEntered() { return cliEntered; } };
}
