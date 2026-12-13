// DOOM emulation worker: owns the emulator, the stepping loop, the guest ABI
// and the framebuffer->RGBA conversion. site/doom.js is the UI shell — it
// keeps the canvas, keyboard, AudioContext and localStorage, which a worker
// cannot touch, and does nothing per frame but putImageData.
//
// Why a worker at all: stepping the guest is a long synchronous WASM call, so
// on the main thread every burst blocked input, layout and paint. It costs no
// throughput (page-driven cadence, see below) but there is still exactly one
// emulation thread. SharedArrayBuffer is deliberately NOT used: it needs
// COOP/COEP headers GitHub Pages cannot set, and it would buy nothing since
// the CPU and peripheral WASM modules have separate linear memories anyway.
//
// Bump the ?v= on the Worker() URL in doom.js whenever this file changes:
// worker scripts are cached exactly as hard as module scripts, and a stale
// copy looks precisely like the bug you thought you just fixed.
import * as bindings from './vendor/stm32_periph_wasm.js?v=120';
import { createEmulator } from './emulator.js?v=31';

// ── pacing (unchanged from the pre-worker main-thread loop) ──
// The guest's DG_SleepMs(15) is a no-op, and the guest advances its own frame
// counter (ABI +0x514) once per rendered frame at 35 tics/s of game time, so
// the driver paces by wall clock: run steps until the guest's frame count
// catches up to realtime 35 fps.
//
// Measured cost (page probe 2026-09-14, gametic vs instTotal per scene):
// title 722k/frame, E1M1 idle 1192k, E1M1 W-hold 1310k — so 35 fps needs
// ~46 MIPS in gameplay while the page sustains ~35-37 (Node sweep 25k..400k
// steps flat at ~38-39 MIPS: the ceiling is core-bound, not per-step
// overhead — bigger batches do NOT help). The wall budget was therefore
// the binding constraint in E1M1 (pace wall-exits dominated, budget=0):
// it capped each burst at ~0.56M inst (16ms x 35 MIPS) while a gameplay
// frame costs ~1.2-1.3M. RAF_MS_BUDGET=28 buys fps nearly 1:1 until the core
// ceiling (~30-32 fps at 28ms) — at the cost of worker input latency (key
// messages queue behind the burst, up to ~28ms; paint is unaffected, the
// main thread stays free). STEP_BUDGET=32 is never hit (kept as the TCI-gap
// safety rail, not a throughput knob). Even at 100% duty a ~36 MIPS box
// tops out ~29-30 t/s in E1M1-high (36/43 of 35) — the rest needs a faster
// core or low detail; do NOT chase it with bigger budgets (duty already ~max)
// or backlog chasing (fast-forward sprint, AGENTS §22).
//
// Audio consequence: the guest mixer emits exactly one frame's worth of
// samples (11025/35 = 315) per RENDERED frame, so production scales with fps.
// audio-worklet.js handles that with rate control, NOT silence insertion. Do
// not "fix" it by making the guest mix more per frame: sample position would
// then advance faster than game logic and pitch-shift every sound.
const FRAME_MS = 1000 / 35;      // one game frame (tic) per 28.57ms realtime
const STEP_BUDGET = 32;          // max steps per burst
// Between bursts the loop must RETURN TO THE EVENT LOOP: stepping the guest
// gap-free wedges Chrome's TCI interpreter (AGENTS §7/§16). The old
// main-thread loop got that for free by living on rAF.
//
// A worker has no rAF, and setTimeout is clamped to ~4ms once nested, which
// is a straight duty-cycle tax: measured against the old build, a self-timed
// 28ms burst (87% duty) ran 12% fewer guest instructions and a 44ms burst
// (92%) ran ~6% fewer.
//
// A MessageChannel yield (~0.05ms, ~99% duty) was tried to close that gap and
// is NOT viable: over a 60s run it degraded to 760M instructions at MIPS 1.1,
// i.e. it hit exactly the stall a real gap avoids. Do not "optimize" it back.
// So the burst cadence is driven by the PAGE's rAF: doom.js posts a 'tick'
// every animation frame and the worker runs one burst per tick. That
// reproduces the old main-thread build's 16ms-per-16.7ms duty (96%) without
// putting the work on the main thread — its rAF callback only posts a
// message. Receiving that message is itself an event-loop turn, so the TCI
// still gets its gap.
//
// A self-timer remains as the fallback for when rAF is dead (hidden tab,
// which Chrome throttles to nothing). It runs a bigger burst because its
// gap is the clamped 4ms and there is no frame to pace to.
const YIELD_MS = 4;
const RAF_MS_BUDGET = 28;       // page-driven: one animation frame of work
const SELF_MS_BUDGET = 44;      // self-driven: amortize the 4ms clamp
const TICK_STALE_MS = 200;      // no tick for this long => rAF is dead
let timer = null;
let lastTickAt = 0;
function scheduleLoop(delay) {
    if (timer === null) timer = setTimeout(selfTick, delay === undefined ? YIELD_MS : delay);
}
// Fallback driver: only actually steps when the page's ticks have stopped.
function selfTick() {
    timer = null;
    if (!booted) return;
    if (performance.now() - lastTickAt > TICK_STALE_MS) {
        loop(SELF_MS_BUDGET);
        scheduleLoop(YIELD_MS);
    } else {
        scheduleLoop(TICK_STALE_MS);   // page is driving; just watch
    }
}

const ABI = 0x20002000n;
const KEYWR = ABI;                 // u32 write index (driver)
const KEYRD = ABI + 0x04n;         // u32 read index (guest)
const RING = ABI + 0x08n;          // 256-byte ring, 2 bytes/event
const DGSB = ABI + 0x510n;         // u32 DG_ScreenBuffer
const FRAMECOUNT = ABI + 0x514n;   // u32 rendered-frame counter (guest)
const CLOCKMS = ABI + 0x518n;      // u32 ms clock (guest reads via DG_GetTicksMs)
const PALETTE = ABI + 0x110n;      // 1024 B BGRA
const SAVEFLAG = ABI + 0x51Cn;     // u32 guest->driver: 1=save written, 2=load req
const SAVESIZE = ABI + 0x520n;     // u32 blob bytes
const SAVEREADY = ABI + 0x524n;    // u32 driver->guest: requested slot restored
const SAVESLOT = ABI + 0x528n;     // u32 guest->driver: slot index
const SAVEMAP = ABI + 0x52Cn;      // u32 driver->guest: bit N = slot N saved
const SAVEADDR = 0xC0080000n;      // EXTRAM save area (2 slots x 256 KB)
const SAVESLOTSIZE = 0x40000n;
const SAVE_SLOTS = 2;
const DETAIL_ADDR = 0x20002530;

let emu = null, uc = null;
let keyWr = 0;
let fbAddr = 0n;
let paused = false, booted = false, hidden = false;
let lowDetail = false;
// Auto-detail (default ON): the only path that actually reaches 35 fps in
// E1M1 gameplay on a ~40 MIPS core (measured: high 1.0-1.3M inst/frame needs
// ~43 MIPS; low saves ~20% -> ~0.85-1.05M, needs ~34 MIPS, inside the
// budget). Hysteresis on the smoothed tics/s meter (game LOGIC speed, not
// the frame meter): drop to low below 30 for 4s, return to high above 33.5
// for 10s. Manual override via the 'detail' message (sets autoDetail=false;
// 'auto' re-enables). The 208px-black-bar hazard (AGENTS §22: mid-game
// low->high re-tune doesn't fully take) is avoided by only ever switching
// high->low automatically — the return leg needs a boot to take cleanly,
// so auto never switches low->high by itself; it reports ready instead and
// the page offers a one-click reboot (see detailState in stats).
let autoDetail = true;
let detailState = 'high';       // 'high' | 'low' (what the guest runs now)
let detailReadyHigh = false;    // latched when sustained headroom returns
let lowSince = 0, highSince = 0;
let instTotal = 0, framesShown = 0;
let statLast = 0, statInst = 0, statFrames = 0, activeMs = 0;
let fpsFrames = 0, fpsLastT = 0, fpsSmooth = 35;
// Live tic-rate readout (same 2s smoothing): game LOGIC speed, independent
// of the frame meter. If FPS and tics/s ever disagree, believe tics/s.
const GAMETIC = 0xC000F350;
let tpsTics = 0, tpsLastT = 0, tpsSmooth = 35;
// FPS is metered over a 2s window, not the 0.5s stats cadence: with integer
// frames over jittered half-second windows the readout swung 34-38 around
// a true 35.0 and the phantom "37" sent everyone chasing a pacing bug that
// never existed (game logic measured exact the whole time).
// Pacing telemetry, reset each reportStats: how bursts end (target reached,
// step budget exhausted, wall budget hit), clamp firings, and the largest
// single-burst frame jump (catches wipe-iteration inflation + over-stepping).
let paceClamp = 0, paceTarget = 0, paceBudget = 0, paceMs = 0, paceJump = 0;
let paceWall = 0, paceFrames = -1;
let bootClock = 0, clockMs = 0;
// Pending load handshake: the guest busy-waits on SAVEREADY, so the answer
// from the main thread's localStorage has to come back before we step again.
let loadPending = false;

const held = new Set();          // doom keycodes currently held down
const sentPos = new Map();       // code -> ring byte position of its keydown
const upPending = new Map();     // code -> D ring position (see flushUpPending)

const post = (msg, transfer) => self.postMessage(msg, transfer || []);
const status = (text, cls) => post({ t: 'status', text, cls });

function sendKey(code, pressed) {
    if (!uc) return 0;
    const off = keyWr % 256;
    uc.mem_write(RING + BigInt(off), Uint8Array.of(code));
    uc.mem_write(RING + BigInt((off + 1) % 256), Uint8Array.of(pressed ? 0x80 : 0));
    keyWr = (keyWr + 2) % 256;
    emu.write32(KEYWR, keyWr);
    return off;
}

// The guest's I_GetEvent drains the key ring and BREAKS on the first keyup
// (engine/i_input.c), and the ring is only drained in bursts. If a (D,U) pair
// sits in the ring when a drain runs, gamekeydown[] is set and cleared within
// one tic and in-game turn/move keys never register (menus are unaffected,
// they act on single events). So a keyup is held back until the guest's read
// cursor proves it consumed the keydown AND the user has actually released
// the key; the U then lands in a LATER drain. Held keys need no re-assert:
// gamekeydown[] persists from the single keydown until the U.
function flushUpPending() {
    if (!upPending.size) return;
    const keyRd = emu.read32(KEYRD);
    for (const [code, dPos] of upPending) {
        if (held.has(code)) continue;
        if (keyRd !== dPos) {
            sendKey(code, false);
            upPending.delete(code);
        }
    }
}

// ── savegames: the blobs live in guest EXTRAM, localStorage lives on the
// main thread, so both directions are a message round-trip.
function processSaves() {
    if (!emu || loadPending) return;
    const flag = emu.read32(SAVEFLAG);
    if (flag === 1) {
        const slot = emu.read32(SAVESLOT);
        const size = emu.read32(SAVESIZE);
        if (slot >= 0 && slot < SAVE_SLOTS && size > 0) {
            const b = new Uint8Array(uc.mem_read(SAVEADDR + BigInt(slot * Number(SAVESLOTSIZE)), size));
            post({ t: 'save', slot, bytes: b }, [b.buffer]);
            emu.write32(SAVEMAP, emu.read32(SAVEMAP) | (1 << slot));
        }
        emu.write32(SAVEFLAG, 0);
    } else if (flag === 2) {
        // Ask the main thread for the blob and stop stepping until it lands:
        // the guest spins on SAVEREADY, so there is nothing to run meanwhile.
        loadPending = true;
        post({ t: 'loadReq', slot: emu.read32(SAVESLOT) });
    }
}

function completeLoad(slot, bytes) {
    if (!emu) return;
    if (bytes && bytes.length) {
        uc.mem_write(SAVEADDR + BigInt(slot * Number(SAVESLOTSIZE)), bytes);
        emu.write32(SAVESIZE, bytes.length);
    } else {
        emu.write32(SAVESIZE, 0);
    }
    emu.write32(SAVEREADY, 1);
    emu.write32(SAVEFLAG, 0);
    loadPending = false;
}

function fnv1a(data) {
    let h = 0x811c9dc5;
    for (let i = 0; i < data.length; i++) {
        h ^= data[i];
        h = Math.imul(h, 0x01000193);
    }
    return h >>> 0;
}

// Palette-expands the guest framebuffer and transfers the RGBA bytes to the
// main thread, which only has to putImageData them. Returns true if the
// framebuffer changed.
//
// Hash-only gating: the guest frame counter can stall (the level-start melt
// wipe spins on I_GetTime), so it must never gate the repaint.
// Measured 2026-09-14: this whole function costs ~3.5ms when the fb changed
// (64KB mem_read + fnv1a + 1KB palette read + 64k palette-expand loop), so
// it runs ONLY on change (hash first, expand after) and the palette is
// cached (the guest writes it once at boot — re-reading 1KB + rebuilding
// the 256-entry lookup every frame was pure waste). The expand itself uses
// a prebuilt Uint32 LUT + u32 blit (~4x fewer stores than per-channel
// byte writes). postMessage transfer is zero-copy (buffer neutered).
let lastHash = -1;
let palLut = null;   // Uint32Array(256), rebuilt when the palette bytes change
let palRaw = null;   // last-seen palette bytes (change detect)
function renderFb() {
    if (!emu) return false;
    const dgsb = emu.read32(DGSB);
    if (dgsb !== 0 && dgsb !== Number(fbAddr)) fbAddr = BigInt(dgsb >>> 0);
    if (fbAddr === 0n) return false;
    let fb;
    try {
        fb = new Uint8Array(uc.mem_read(fbAddr, 320 * 200));
    } catch (e) {
        return false;
    }
    const h = fnv1a(fb);
    if (h === lastHash) return false;
    lastHash = h;
    let pal;
    try {
        pal = new Uint8Array(uc.mem_read(PALETTE, 256 * 4));
    } catch (e) {
        return false;
    }
    // Palette change-detect: guest writes it once at boot; skip the LUT
    // rebuild on all later frames (memcmp 1KB is ~50x cheaper than rebuild).
    let same = palRaw !== null;
    if (same) {
        for (let i = 0; i < 1024; i++) {
            if (pal[i] !== palRaw[i]) { same = false; break; }
        }
    }
    if (!same) {
        palRaw = pal;
        palLut = new Uint32Array(256);
        for (let i = 0; i < 256; i++) {
            // BGRA bytes -> RGBA u32 (little-endian store order)
            palLut[i] = (255 << 24) | (pal[i * 4] << 16) | (pal[i * 4 + 1] << 8) | pal[i * 4 + 2];
        }
    }
    const out = new Uint32Array(320 * 200);
    for (let i = 0; i < 64000; i++) out[i] = palLut[fb[i]];
    post({ t: 'frame', rgba: new Uint8ClampedArray(out.buffer) }, [out.buffer]);
    return true;
}

function drainAudio() {
    const s = emu.takeSpeakerSamples();
    if (!s || !s.length) return;
    post({ t: 'audio', samples: s }, [s.buffer]);
}

function loop(msBudget) {
    if (!booted || !emu) return;
    const t0 = performance.now();
    // Steps actually executed this burst. renderFb is skipped on a zero-step
    // burst: with no guest execution the framebuffer (and palette/fbAddr —
    // all guest-written) cannot have changed, so the 64KB read + hash + any
    // expand is pure waste. Done ONLY on steps===0, never on a frozen frame
    // counter: the level-start melt wipe animates the fb while FRAMECOUNT
    // stalls (it spins on I_GetTime), so counter-gating the repaint would
    // freeze level transitions. Zero steps is the safe condition.
    let burstSteps = 0;
    if (!paused && !loadPending) {
        try {
            flushUpPending();   // keyups land on the NEXT burst, after the guest consumed the down
            let steps = 0;
            let frames = emu.read32(FRAMECOUNT);
            if (paceFrames < 0) {
                paceFrames = frames;     // re-anchor after a pause: no catch-up burst
                paceWall = t0;
            }
            // Realtime lock: the guest may never produce frames faster than
            // wall time. While the page is HIDDEN there is nothing to render
            // and no rAF pacing to respect, so run flat out and let the
            // worklet's bounded queue keep audio continuous.
            let target = hidden ? Infinity : paceFrames + Math.floor((t0 - paceWall) / FRAME_MS);
            if (!hidden && target - frames > 2) {
                // Never fast-forward through a backlog: any stall (loaded
                // box, devtools open, GC pause) leaves target ahead, and
                // chasing it sprints the game — the meter then parks at 37,
                // the step budget running flat out. Drop backlog older than
                // ~2 frames (a real stall, not rAF phase jitter, which stays
                // within 1): momentary slow-motion beats fast-forward.
                paceFrames = frames;
                paceWall = t0;
                target = frames;
                paceClamp++;
            }
            const burstStart = frames;
            while (steps < STEP_BUDGET && performance.now() - t0 < msBudget && frames < target) {
                // Drive the guest clock AFTER every step (absolute overwrite):
                // DG_GetTicksMs reads g_abi.clockMs, so the guest's own
                // relative DG_SleepMs(+=ms) advances I_GetTime inside the step
                // (the melt wipe spins on it) — but if the page wrote the
                // absolute value BEFORE the step, each rendered frame would
                // advance game time by FRAME_MS *plus* the guest's += (~15ms),
                // running the game ~1.5x fast. Overwriting after keeps exactly
                // one frame-period per rendered frame. The clock stays DERIVED
                // FROM FRAMECOUNT, so guest time can never run ahead of the
                // guest's own execution and audio stays locked to wall
                // 11025 samples/s. (No page writer in the Node harness: the
                // guest's += self-drives there, untouched.)
                const res = emu.step();
                instTotal = res.instCount;
                steps++;
                frames = emu.read32(FRAMECOUNT);
                clockMs = Math.max(clockMs, Math.floor(bootClock + frames * FRAME_MS) & 0xffffffff);
                emu.write32(CLOCKMS, clockMs);
            }
            // Pacing telemetry: how did this burst end, and how far did the
            // guest frame counter jump inside it.
            if (frames >= target) paceTarget++;
            else if (steps >= STEP_BUDGET) paceBudget++;
            else paceMs++;
            if (frames - burstStart > paceJump) paceJump = frames - burstStart;
            activeMs += performance.now() - t0;
            burstSteps = steps;
        } catch (e) {
            status('emulator error: ' + e.message, 'error');
            post({ t: 'error', message: String(e && e.message || e) });
            return;
        }
        const uart = emu.drainUart();
        if (uart) post({ t: 'uart', text: uart });
        drainAudio();
        processSaves();
        if (burstSteps > 0 && renderFb()) framesShown++;
        reportStats();
    } else {
        paceFrames = -1;    // re-anchor on resume
    }
}

function reportStats() {
    const now = performance.now();
    if (now - statLast < 500) return;
    const dt = (now - statLast) / 1000;
    const mips = activeMs > 0 ? (instTotal - statInst) / (activeMs / 1000) / 1e6 : 0;
    // FPS is the guest's OWN rendered-frame counter, not the count of frames
    // whose pixels changed: the old meter counted framebuffer changes and so
    // read ~0 whenever the view was static (menus, standing still), badly
    // understating the real rate. `drawn` keeps the change-gated repaint
    // observable as a second number.
    const guestFrames = Number(emu.read32(FRAMECOUNT));
    // Smoothed FPS over 2s (see the statLast declaration): kills the ±2
    // quantization swing without touching the 0.5s cadence of the rest.
    if (now - fpsLastT >= 2000) {
        fpsSmooth = (guestFrames - fpsFrames) / ((now - fpsLastT) / 1000);
        fpsFrames = guestFrames; fpsLastT = now;
        const gt = emu.read32(GAMETIC) >>> 0;
        tpsSmooth = (gt - tpsTics) / ((now - tpsLastT) / 1000);
        tpsTics = gt; tpsLastT = now;
    }
    post({
        t: 'stats',
        mips,
        fps: fpsSmooth,
        tps: tpsSmooth,
        drawn: framesShown / dt,
        instM: instTotal / 1e6,
        guestFrames,
        pace: { clamp: paceClamp, target: paceTarget, budget: paceBudget,
                wall: paceMs, jump: paceJump, hidden: hidden ? 1 : 0 },
        detail: detailState,
        detailReadyHigh,
        autoDetail,
    });
    // Auto-detail hysteresis (see declaration): act on the smoothed LOGIC
    // meter, not instantaneous fps. Switching is one ABI write; the guest
    // applies it at the next DG_DrawFrame boundary via R_SetViewSize +
    // R_ExecuteSetViewSize (safe end-of-frame path, platform.c).
    if (autoDetail && booted && !paused && !loadPending) {
        if (detailState === 'high' && tpsSmooth < 30) {
            if (!lowSince) lowSince = now;
            if (now - lowSince > 4000) {
                detailState = 'low';
                if (emu) emu.write32(DETAIL_ADDR, 1);
                lowSince = 0; highSince = 0; detailReadyHigh = false;
            }
        } else if (detailState === 'high') {
            lowSince = 0;
        }
        if (detailState === 'low') {
            if (tpsSmooth > 33.5) {
                if (!highSince) highSince = now;
                if (now - highSince > 10000) detailReadyHigh = true;
            } else {
                highSince = 0; detailReadyHigh = false;
            }
        }
    }
    statLast = now; statInst = instTotal; statFrames = guestFrames;
    activeMs = 0; framesShown = 0;
    paceClamp = 0; paceTarget = 0; paceBudget = 0; paceMs = 0; paceJump = 0;
}

async function boot(msg) {
    status('booting…');
    paused = false;
    booted = false;
    keyWr = 0;
    held.clear(); sentPos.clear(); upPending.clear();
    loadPending = false;
    lastHash = -1;
    instTotal = 0; framesShown = 0; statInst = 0; statFrames = 0; activeMs = 0;
    if (timer !== null) { clearTimeout(timer); timer = null; }
    if (emu) { try { emu.close(); } catch (e) {} emu = null; }

    try {
        emu = await createEmulator({
            firmware: msg.firmware,
            bindings,
            svdXml: msg.svdXml,
            wasmUrl: 'vendor/stm32_periph_wasm_bg.wasm?v=120', // VENDOR_V: bump with app.js
            extra_ram: [
                { addr: 0xC0000000, size: 16 * 1024 * 1024 },   // .data/.bss + zone + heap
                { addr: 0xB8000000, size: 8 * 1024 * 1024 },    // WAD image
            ],
            extra_mem: [{ addr: 0xB8000000, data: new Uint8Array(msg.wad) }],
            ext_devices: { speaker: true },   // enable the I2S capture drain
            tb: !!msg.tb,
        });
        uc = emu.uc;
        lowDetail = !!msg.lowDetail;
        autoDetail = msg.detailMode === 'manual' ? false : true;
        detailState = lowDetail ? 'low' : 'high';
        detailReadyHigh = false; lowSince = 0; highSince = 0;
        emu.write32(DETAIL_ADDR, lowDetail ? 1 : 0);
        emu.write32(SAVEMAP, msg.saveMap | 0);
        bootClock = performance.now();
        clockMs = 0;
        paceFrames = 0;              // realtime lock from boot
        paceWall = bootClock;
        fbAddr = 0n;
        statLast = performance.now();
        booted = true;
        status('loading WAD…');
        post({ t: 'booted' });
        scheduleLoop(TICK_STALE_MS);   // the page's ticks take over from here
    } catch (e) {
        status('boot failed: ' + e.message, 'error');
        post({ t: 'error', message: String(e && e.message || e) });
    }
}

self.onmessage = (e) => {
    const m = e.data;
    switch (m.t) {
        case 'boot':
            boot(m);
            break;
        case 'key':
            if (!booted) break;
            if (m.pressed) {
                if (!held.has(m.code)) {
                    sentPos.set(m.code, sendKey(m.code, true));
                    held.add(m.code);
                }
            } else if (held.delete(m.code)) {
                upPending.set(m.code, sentPos.get(m.code));
                sentPos.delete(m.code);
            }
            break;
        case 'pause':
            paused = m.paused;
            break;
        case 'detail':
            // Manual override: { lowDetail } pins the mode and disables
            // auto; { auto: true } re-enables auto (stays where it is until
            // the hysteresis fires). A manual low->high switch mid-game is
            // allowed but documented risky (208px-bar hazard, AGENTS §22).
            if (m.auto) {
                autoDetail = true;
            } else {
                autoDetail = false;
                lowDetail = !!m.lowDetail;
                detailState = lowDetail ? 'low' : 'high';
                detailReadyHigh = false; lowSince = 0; highSince = 0;
                if (emu) emu.write32(DETAIL_ADDR, lowDetail ? 1 : 0);
            }
            break;
        case 'tick':
            // One burst per page animation frame. The gap between bursts is
            // the message dispatch plus whatever is left of the frame — the
            // same ~0.7ms the old main-thread rAF loop ran with, which is a
            // real event-loop turn and is what the TCI needs. Do NOT add a
            // minimum-gap guard that SKIPS ticks: dropping a tick that queued
            // behind a burst costs a whole frame and measured 413M vs 720M
            // guest instructions.
            lastTickAt = performance.now();
            if (!booted) break;
            loop(RAF_MS_BUDGET);
            break;
        case 'hidden':
            hidden = m.hidden;
            break;
        case 'loadResp':
            completeLoad(m.slot, m.bytes);
            break;
        case 'close':
            booted = false;
            if (timer !== null) { clearTimeout(timer); timer = null; }
            if (emu) { try { emu.close(); } catch (err) {} emu = null; }
            break;
        case 'read':
            // Debug/test hook: read guest words for state-gated driving
            // (menuactive/gamestate/currentMenu). Not on the hot path.
            if (!booted || !emu) break;
            post({ t: 'readResult', id: m.id, vals: (m.addrs || []).map((a) => emu.read32(a >>> 0) >>> 0) });
            break;
    }
};
