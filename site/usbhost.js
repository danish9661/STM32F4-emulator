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
// Descriptor-path remainder (Phase A, not implemented): this script is
// CDC-ACM only. HID enumeration needs its report-descriptor string
// types + an interrupt-IN EP1 report phase (GET_REPORT/SET_IDLE class
// requests, HID-class SETUPs on EP0); MSC needs bulk-only transport
// (CBW on EP1 OUT, CSW on EP1 IN, SCSI INQUIRY/READ(10) stages). The
// model EP machinery (inject/take/status/stall) is class-agnostic, so
// both are script additions here, not model work.

const SETUPS = {
    dev: [0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00],
    cfg: [0x80, 0x06, 0x00, 0x02, 0x00, 0x00, 0xFF, 0x00],
    str: [0x80, 0x06, 0x00, 0x03, 0x00, 0x00, 0xFF, 0x00],
    str9: [0x80, 0x06, 0x09, 0x03, 0x00, 0x00, 0xFF, 0x00], // missing string -> STALL round-trip
    addr: [0x00, 0x05, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00],
    conf: [0x00, 0x09, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00],
    lineState: [0x21, 0x22, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00],
    lineCoding: [0x21, 0x20, 0, 0, 7, 0, 0, 0],
};
const LINE_CODING_BYTES = [0x00, 0xC2, 0x01, 0x00, 0x00, 0x00, 0x08];
const ECHO1 = [72, 101, 108, 108, 111, 85, 83, 66]; // HelloUSB
const ECHO2 = [87, 111, 114, 108, 100, 33, 33, 33]; // World!!!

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
    const script = [
        { waitUart: 'USB init done' },
        { fire: () => api.reset() },
        { waitUart: 'USBRST' },
        { fire: () => api.enumerated() },
        { waitUart: 'ENUMDNE' },
        { setup: SETUPS.dev }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: SETUPS.cfg }, { take: 0 }, { out: { ep: 0, data: [] } },
        { setup: SETUPS.str }, { take: 0 }, { out: { ep: 0, data: [] } },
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

    const frame = (uartText) => {
        // Live tap first: typed bytes go to EP1 OUT as soon as the
        // firmware is past enumeration (else injectOut has no endpoint
        // to land on). Runs even when the script is done.
        if (liveBulk.length && uartText.includes('USB enum done')) {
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
                try { api.takeIn(op.take); } catch (e) {}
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

    return { frame, bulkOut, get done() { return done; } };
}
