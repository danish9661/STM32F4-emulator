// DOOM browser demo — UI shell.
//
// The emulator itself lives in site/doom-worker.js. Stepping the guest is a
// long synchronous WASM call; running it here blocked input, layout and paint
// for the whole burst. This file now owns only what a worker cannot touch:
// the canvas, the keyboard, the AudioContext/worklet and localStorage. Per
// frame it does one putImageData of an RGBA buffer the worker transferred.
//
// It is a responsiveness win, not a throughput one — there is still one
// emulation thread, and the guest holds the full 35 fps the engine targets
// (the Rust core delivers ~65 MIPS in the page; a frame costs ~1M guest
// instructions). Throughput is
// unchanged from the old main-thread build because this file still sets the
// cadence: one 'tick' per rAF, one burst per tick (AGENTS §17).
//
// Serve from site/ (python3 -m http.server 8123 --directory site) — the page
// fetches the WAD + SVD + wasm at runtime (file:// won't work).
import { FIRMWARES_DOOM as FIRMWARES } from './firmware-doom.js?v=1';

const $ = (id) => document.getElementById(id);
const canvas = $('screen');
const ctx = canvas.getContext('2d');
const img = ctx.createImageData(320, 200);

// Detail: always high (full 320 columns). The old topbar low-detail toggle
// was removed — at ~65 MIPS the wasm core holds 35/35 fps at high detail,
// and the guest applies detail only through the ABI slot
// (R_SetViewSize()+R_ExecuteSetViewSize(); writing the engine's
// `detailLevel` global directly is a NO-OP).

// Doom keycodes (engine/doomkeys.h; TranslateKey is identity)
const KEY = {
    ESC: 0x1B, ENTER: 0x0D,
    LEFTARROW: 0xAC, RIGHTARROW: 0xAE, UPARROW: 0xAD, DOWNARROW: 0xAF,
    STRAFE_L: 0xA0, STRAFE_R: 0xA1, USE: 0xA2, FIRE: 0xA3,
    F1: 0xBB, F2: 0xBC, F3: 0xBD, F6: 0xC0, F9: 0xC3,
    F10: 0xC4, F11: 0xC5, F12: 0xC6,
};
const DOM_TO_DOOM = {
    'Enter': KEY.ENTER, 'Escape': KEY.ESC,
    'ArrowLeft': KEY.LEFTARROW, 'ArrowRight': KEY.RIGHTARROW,
    'ArrowUp': KEY.UPARROW, 'ArrowDown': KEY.DOWNARROW,
    // WASD -> movement keys: the engine's default bindings (m_controls.c)
    // are arrow-only, so translate here instead of rebinding in the guest.
    'w': KEY.UPARROW, 's': KEY.DOWNARROW, 'a': KEY.LEFTARROW, 'd': KEY.RIGHTARROW,
    'ShiftLeft': KEY.STRAFE_L, 'ShiftRight': KEY.STRAFE_R,
    ' ': KEY.USE, 'ControlLeft': KEY.FIRE, 'ControlRight': KEY.FIRE,
    'F1': KEY.F1, 'F2': KEY.F2, 'F3': KEY.F3, 'F6': KEY.F6,
    'F9': KEY.F9, 'F10': KEY.F10, 'F11': KEY.F11, 'F12': KEY.F12,
};

const SAVE_SLOTS = 2;

let worker = null;
let paused = false;
let booted = false;
let uartBuf = '';
const held = new Set();          // doom keycodes currently held (for the label)

// Debug handles for the CDP smoke tests. window.__emu is gone — the emulator
// no longer lives on this thread — so anything that drove it directly must go
// through window.__doom instead.
window.__audioTotal = 0;
window.__audioNode = null;
window.__audioState = () => (audioCtx ? audioCtx.state : 'none');
// Event journal for bug reports: boot/audio/save milestones with timestamps.
// Open devtools (F12) and run __doomLog() — paste it with any issue.
const dbgLog = [];
function dlog(kind, msg) {
    dbgLog.push({ t: new Date().toISOString().slice(11, 23), kind, msg });
    if (dbgLog.length > 80) dbgLog.shift();
}
window.__doomLog = () => dbgLog.slice();
// Pacing telemetry for speed diagnosis: per 0.5s window, how bursts ended
// (clamp = backlog dropped, target = stopped at wall lock, budget = ran
// the full step budget, wall = hit the ms budget), the biggest single-burst
// frame jump, and whether the page believed itself hidden.
window.__pace = () => window.__lastPace || null;
// Build stamp: type __doomVer in the console — if it doesn't print the
// current number, the tab runs a cached copy (Ctrl+Shift+R).
window.__doomVer = 256;
// Keys pressed before the worker boots would be eaten (nothing listens
// yet) — the old "wait before touching anything" ritual. Instead they queue
// here and flush on 'booted', so press ahead: the game catches up. The
// worker gates each keyUP on guest consumption of its DOWN, so a fast
// pre-boot tap still delivers exactly one (D,U) pair.
const prebootQueue = [];
function sendKey(code, pressed) {
    if (!booted || !worker) {
        if (prebootQueue.length < 40) prebootQueue.push({ code, pressed });
        return;
    }
    send({ t: 'key', code, pressed });
}
function flushPrebootKeys() {
    if (!prebootQueue.length) return;
    const q = prebootQueue.splice(0, prebootQueue.length);
    q.forEach((k, i) => setTimeout(() => sendKey(k.code, k.pressed), 80 * i));
}
// Debug/test reads of guest memory (state-gated driving for smokes).
let readSeq = 0;
const readPending = new Map();
window.__doom = {
    get booted() { return booted; },
    get paused() { return paused; },
    get stats() { return lastStats; },
    key(code, pressed) { sendKey(code, pressed); },
    read(addrs) {
        return new Promise((resolve) => {
            const id = ++readSeq;
            readPending.set(id, resolve);
            send({ t: 'read', id, addrs });
            setTimeout(() => {
                if (readPending.has(id)) {
                    readPending.delete(id);
                    resolve([]);
                }
            }, 3000);
        });
    },
    send: (m) => send(m),
    // Test hooks: stopping the ticks is how a hidden tab looks to the
    // worker, and is the only way to exercise its self-timed fallback
    // without actually backgrounding the browser.
    stopTicks: () => stopTicking(),
    startTicks: () => startTicking(),
};
let lastStats = null;

function send(msg, transfer) {
    if (worker) worker.postMessage(msg, transfer || []);
}

// The worker steps one burst per animation frame, driven from here. This
// callback does nothing but post a message (microseconds), so the main thread
// stays free — but the guest still gets the old build's 16ms-per-16.7ms
// cadence instead of paying setTimeout's 4ms nested clamp inside the worker.
// When this stops firing (hidden tab), the worker notices and self-drives.
let ticking = false;
// Coalesced presentation: the worker can post several frames per screen
// refresh under jank (devtools open, loaded box). Blitting every one costs
// a 256KB copy+upload each and shows frames the eye never separates —
// instead keep only the newest and paint it here, once per rAF. Stale
// frames are dropped unseen (their buffers just get GC'd).
let pendingFrame = null;
function startTicking() {
    if (ticking) return;
    ticking = true;
    const tick = () => {
        if (!worker || !ticking) { ticking = false; return; }
        if (pendingFrame) {
            img.data.set(pendingFrame);
            ctx.putImageData(img, 0, 0);
            pendingFrame = null;
        }
        worker.postMessage({ t: 'tick' });
        requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
}
function stopTicking() { ticking = false; }

// ── audio: the worker hands us I2S samples, the worklet plays them ──
// The worklet (audio-worklet.js) resamples 11025 Hz -> context rate and plays
// continuously on the audio thread — no BufferSource scheduling jitter,
// latency bounded by its MAX_QUEUE drop guard. The guest is realtime-locked,
// so production is ~11025 samples/s wall; the worklet only underruns on slow
// machines.
let audioCtx = null, audioNode = null;

async function initAudio() {
    // Resume a context that was created pre-gesture (autoplay policy left it
    // suspended): without this, a boot-time init would stay silent forever
    // because every later call early-returns on the non-null audioCtx.
    if (audioCtx) {
        if (audioCtx.state === 'suspended') {
            try { await audioCtx.resume(); dlog('audio', 'resumed on gesture'); } catch (e) {}
        }
        return;
    }
    try {
        dlog('audio', 'creating context');
        audioCtx = new (window.AudioContext || window.webkitAudioContext)();
        audioCtx.onstatechange = () => {
            // The context can be nulled by initAudio's catch after a fatal
            // setup failure; the (dead) handler may still fire — guard it.
            if (audioCtx) dlog('audio', 'statechange -> ' + audioCtx.state);
        };
        // NOTE: bump this ?v= whenever audio-worklet.js changes — the module
        // is cached hard, and a stale worklet is indistinguishable from an
        // audio bug (v20 = dynamic rate control, replacing silence+flush).
        await audioCtx.audioWorklet.addModule('audio-worklet.js?v=23');
        audioNode = new AudioWorkletNode(audioCtx, 'doom-audio');
        window.__audioNode = audioNode;
        audioNode.connect(audioCtx.destination);
        dlog('audio', 'worklet ready, state=' + audioCtx.state);
        audioNode.port.onmessage = (e) => {
            // starved = output samples the worklet could not fill (the
            // audible crackle); rate = playback speed vs correct pitch.
            if (e.data && e.data.stat) {
                window.__audioStat = e.data;
                if (e.data.stat.starved > (window.__audioStarved || 0) + 5000) {
                    dlog('audio', 'starving, total=' + e.data.stat.starved);
                }
                window.__audioStarved = e.data.stat.starved;
            }
            // 'need' (queue running low) needs no action now: the worker
            // steps on its own timer and is not throttled by this thread's
            // rAF, so there is no starvation path left for it to rescue.
        };
    } catch (e) {
        dlog('audio', 'FAILED: ' + (e && e.message || e));
        audioCtx = null;
        audioNode = null;
    }
}

function setStatus(s, cls) {
    const el = $('status');
    el.textContent = s;
    el.className = cls || '';
}

function updateKeysLabel() {
    const names = [];
    for (const k of held) {
        names.push(Object.keys(DOM_TO_DOOM).find((d) => DOM_TO_DOOM[d] === k && d.length === 1) ||
                    (k === KEY.STRAFE_L ? 'Shift' : k === KEY.FIRE ? 'Ctrl' : k === KEY.USE ? 'Space' : 'k' + k.toString(16)));
    }
    $('keys').textContent = names.length ? 'held: ' + names.join(' ') : '';
}

// The keyup-ordering dance (holding a U back until the guest consumed the D)
// lives in the worker, next to the ring it writes. Here we only track what is
// held so the topbar label stays honest.
function doomCodeFor(e) {
    let code = DOM_TO_DOOM[e.key];
    if (code === undefined && e.key.length === 1 && e.key >= 'a' && e.key <= 'z') {
        code = e.key.charCodeAt(0);    // raw ASCII letters reach the menu
    }                                  // string-entry + 'y' confirm prompts
    if (code === undefined) {
        // Bare modifiers: e.key is 'Shift'/'Control' while the map holds the
        // e.code spellings ('ShiftLeft' etc.), so look up by e.code here —
        // otherwise strafe (Shift) and fire (Ctrl) never reach the guest.
        if (e.key === 'Shift') code = e.code === 'ShiftRight' ? KEY.STRAFE_R : KEY.STRAFE_L;
        else if (e.key === 'Control') code = KEY.FIRE;
    }
    return code;
}
document.addEventListener('keydown', (e) => {
    const code = doomCodeFor(e);
    if (code === undefined) return;
    e.preventDefault();
    initAudio();                       // user gesture: unlock WebAudio
    if (!held.has(code)) {
        held.add(code);
        updateKeysLabel();
        sendKey(code, true);
    }
});
document.addEventListener('keyup', (e) => {
    const code = doomCodeFor(e);
    if (code === undefined) return;
    e.preventDefault();
    if (held.delete(code)) {
        updateKeysLabel();
        sendKey(code, false);
    }
});
canvas.addEventListener('mousedown', () => {
    if (document.pointerLockElement !== canvas) {
        // Newer Chrome returns a promise that rejects with SecurityError if
        // the user exited the lock moments ago — swallow it, the game works
        // unlocked and the next click retries.
        try {
            const r = canvas.requestPointerLock();
            if (r && typeof r.catch === 'function') r.catch(() => {});
        } catch (e) {}
        return;
    }
    initAudio();
    held.add(KEY.FIRE);
    updateKeysLabel();
    sendKey(KEY.FIRE, true);
});
document.addEventListener('mouseup', () => {
    if (held.delete(KEY.FIRE)) {
        updateKeysLabel();
        sendKey(KEY.FIRE, false);
    }
});
document.addEventListener('visibilitychange', () => {
    send({ t: 'hidden', hidden: document.hidden });
});

// ── touch deck (retro-handheld controls for phones/tablets) ──
// Same press path as the keyboard handlers (held-gated downs, worker-gated
// ups via sendKey), so touch taps deliver exactly one (D,U) pair each and
// holds never spam. Pointer events unify mouse+touch; each control tracks
// its own press, so multi-touch holds work (e.g. dish-Up + A together).
function press(code, down) {
    initAudio();                       // touch counts as a user gesture
    if (down) {
        if (!held.has(code)) { held.add(code); updateKeysLabel(); sendKey(code, true); }
    } else if (held.delete(code)) { updateKeysLabel(); sendKey(code, false); }
}
const deck = $('deck'), btnTouch = $('btnTouch');
function setDeck(v, save) {
    deck.hidden = !v;
    btnTouch.setAttribute('aria-pressed', String(!!v));
    if (save) { try { localStorage.setItem('doom-touch', v ? '1' : '0'); } catch (e) {} }
}
let touchPref = null;
try { touchPref = localStorage.getItem('doom-touch'); } catch (e) {}
if (touchPref === null) {
    touchPref = (window.matchMedia && matchMedia('(pointer: coarse)').matches) ||
        ('ontouchstart' in window);
}
setDeck(!!touchPref, false);
btnTouch.addEventListener('click', () => setDeck(deck.hidden, true));
function codeOf(el) {
    if (el.dataset.code !== undefined && el.dataset.code !== '') return parseInt(el.dataset.code, 10);
    return KEY[el.dataset.k];
}
document.querySelectorAll('#deck button.tbtn').forEach((el) => {
    const code = codeOf(el);
    if (code === undefined) return;
    el.addEventListener('pointerdown', (e) => {
        e.preventDefault();
        try { el.setPointerCapture(e.pointerId); } catch (err) {}
        el.classList.add('on');
        press(code, true);
    });
    const release = () => { el.classList.remove('on'); press(code, false); };
    el.addEventListener('pointerup', release);
    el.addEventListener('pointercancel', release);
    el.addEventListener('contextmenu', (e) => e.preventDefault());
});
// D-pad dish: direction comes from the touch vector (dead zone at center),
// so a thumb can hold Up and roll into Left without lifting — turns while
// moving, like a thumbstick. One pointer owns the dish; others are ignored.
const dpad = $('dpad');
let dpadPtr = null, dpadDir = 0;
function dpadCode(dx, dy, w, h) {
    const nx = dx / (w / 2), ny = dy / (h / 2);
    if (nx * nx + ny * ny < 0.09) return 0;      // ~30% dead zone
    return Math.abs(nx) > Math.abs(ny)
        ? (nx > 0 ? KEY.RIGHTARROW : KEY.LEFTARROW)
        : (ny > 0 ? KEY.DOWNARROW : KEY.UPARROW);
}
function dpadMove(e) {
    const r = dpad.getBoundingClientRect();
    const code = dpadCode(e.clientX - (r.left + r.width / 2), e.clientY - (r.top + r.height / 2), r.width, r.height);
    if (code !== dpadDir) {
        if (dpadDir) press(dpadDir, false);
        dpadDir = code;
        dpad.querySelectorAll('.dz').forEach((z) => z.classList.remove('on'));
        if (code) {
            press(code, true);
            const sel = code === KEY.UPARROW ? '.up' : code === KEY.DOWNARROW ? '.down'
                : code === KEY.LEFTARROW ? '.left' : '.right';
            const z = dpad.querySelector(sel);
            if (z) z.classList.add('on');
        }
    }
}
dpad.addEventListener('pointerdown', (e) => {
    e.preventDefault();
    if (dpadPtr !== null) return;                 // one thumb owns the dish
    dpadPtr = e.pointerId;
    try { dpad.setPointerCapture(e.pointerId); } catch (err) {}
    dpadMove(e);
});
dpad.addEventListener('pointermove', (e) => { if (e.pointerId === dpadPtr) dpadMove(e); });
const dpadEnd = (e) => {
    if (e.pointerId !== dpadPtr) return;
    dpadPtr = null;
    if (dpadDir) { press(dpadDir, false); dpadDir = 0; }
    dpad.querySelectorAll('.dz').forEach((z) => z.classList.remove('on'));
};
dpad.addEventListener('pointerup', dpadEnd);
dpad.addEventListener('pointercancel', dpadEnd);
dpad.addEventListener('contextmenu', (e) => e.preventDefault());

$('btnPause').addEventListener('click', () => {
    paused = !paused;
    $('btnPause').textContent = paused ? 'Resume' : 'Pause';
    send({ t: 'pause', paused });
});
$('btnReset').addEventListener('click', boot);
$('btnFull').addEventListener('click', () => {
    const el = document.fullscreenElement ? document : $('screenWrap');
    (document.fullscreenElement ? document.exitFullscreen() : el.requestFullscreen()).catch(() => {});
});
$('btnClear').addEventListener('click', () => { $('uart').textContent = uartBuf = ''; });
// Detail control: Auto (default) -> High (manual pin) -> Low (manual pin).
// High->low applies live at the next frame boundary; low->high mid-game is
// NOT applied live (the guest's mid-game R_SetViewSize re-tune doesn't fully
// take — 208px-wide view + black bar, AGENTS §22), so leaving Low reboots.
let detailMode = localStorage.getItem('doomDetail') || 'auto';
function applyDetailBtn() {
    const b = $('btnDetail');
    if (b) b.textContent = 'Detail: ' + detailMode[0].toUpperCase() + detailMode.slice(1);
}
function sendDetail() {
    if (detailMode === 'auto') send({ t: 'detail', auto: true });
    else send({ t: 'detail', lowDetail: detailMode === 'low' });
}
$('btnDetail').addEventListener('click', () => {
    detailMode = detailMode === 'auto' ? 'high' : detailMode === 'high' ? 'low' : 'auto';
    localStorage.setItem('doomDetail', detailMode);
    applyDetailBtn();
    if (detailMode === 'low' || detailMode === 'auto') {
        sendDetail();
    } else {
        boot(true);   // leaving Low for High: reboot takes it cleanly
    }
});
$('btnReHi').addEventListener('click', () => {
    detailMode = 'auto';
    localStorage.setItem('doomDetail', 'auto');
    applyDetailBtn();
    boot(true);   // headroom is back: reboot straight into high detail
});
applyDetailBtn();
// Smooth upscale toggle (presentation only — the guest framebuffer stays
// 320x200 either way; bilinear filtering just reads as more detailed on a
// big screen, which is what the "other port looks better" report was).
let smoothOn = localStorage.getItem('doomSmooth') === '1';
function applySmooth() {
    canvas.classList.toggle('smooth', smoothOn);
    const b = $('btnSmooth');
    if (b) { b.textContent = 'Smooth: ' + (smoothOn ? 'On' : 'Off'); b.setAttribute('aria-pressed', String(smoothOn)); }
}
$('btnSmooth').addEventListener('click', () => {
    smoothOn = !smoothOn;
    try { localStorage.setItem('doomSmooth', smoothOn ? '1' : '0'); } catch (e) {}
    applySmooth();
});
applySmooth();

function appendUart(chunk) {
    if (!chunk || window.__noUart) return;
    uartBuf += chunk.replace(/\r/g, '');
    // Amortized cap (was uncapped + full re-render per chunk): trim to
    // half when past 200k so the slice cost amortizes.
    if (uartBuf.length > 200000) uartBuf = uartBuf.slice(-100000);
    const el = $('uart');
    el.textContent = uartBuf;
    el.scrollTop = el.scrollHeight;
}

function fitCanvas() {
    // contain-fit: largest 16:10 box inside the wrap, centered by flex
    const wrap = $('screenWrap').getBoundingClientRect();
    const scale = Math.min(wrap.width / 640, wrap.height / 400);
    canvas.style.width = Math.max(2, Math.floor(640 * scale)) + 'px';
    canvas.style.height = Math.max(2, Math.floor(400 * scale)) + 'px';
}
window.addEventListener('resize', fitCanvas);
// Re-fit whenever the wrap itself changes size, not just on window resize.
// Calling fitCanvas() only at boot meant that if it measured before layout
// settled (fonts/log/guide still reflowing) the canvas stayed stuck at that
// wrong size forever — the page rendered a small game floating in a large
// black void. A ResizeObserver removes that whole class of race, and also
// handles fullscreen and the log/guide toggles for free.
if (typeof ResizeObserver !== 'undefined') {
    new ResizeObserver(() => fitCanvas()).observe($('screenWrap'));
}

// ── log / guide visibility: hiding them hands the space to the game ──
let logHidden = localStorage.getItem('doomHideLog') === '1';
function applyLogVisibility() {
    document.body.classList.toggle('nolog', logHidden);
    document.body.classList.toggle('noguide', logHidden);
    const b = $('btnLog');
    if (b) { b.textContent = logHidden ? 'Show log' : 'Hide log'; b.setAttribute('aria-pressed', String(logHidden)); }
    fitCanvas();
}
$('btnLog').addEventListener('click', () => {
    logHidden = !logHidden;
    localStorage.setItem('doomHideLog', logHidden ? '1' : '0');
    applyLogVisibility();
});
applyLogVisibility();

function onWorkerMessage(e) {
    const m = e.data;
    switch (m.t) {
        case 'frame':
            pendingFrame = m.rgba;   // painted by the rAF tick (see above)
            break;
        case 'uart':
            appendUart(m.text);
            break;
        case 'audio':
            window.__audioTotal += m.samples.length;
            if (window.__noDrain) break;
            if (audioNode) audioNode.port.postMessage(m.samples, [m.samples.buffer]);
            break;
        case 'status':
            setStatus(m.text, m.cls);
            break;
        case 'booted':
            booted = true;
            dlog('boot', 'worker booted, WAD loaded');
            flushPrebootKeys();
            fitCanvas();
            break;
        case 'stats':
            lastStats = m;
            // Keep the status honest: rendering frames = actually playing.
            // Also surface the two states a user would otherwise misread as a
            // hang — the pre-first-frame boot, and audio still locked by the
            // browser's autoplay policy until the first keypress.
            if (m.guestFrames === 0) {
                setStatus('booting — loading WAD…');
            } else if (!audioCtx || audioCtx.state !== 'running') {
                setStatus('running — press any key to enable sound', 'warn');
            } else {
                setStatus('running');
            }
            // Audio state transitions, for the journal (proves audibility path).
            const aState = audioCtx ? audioCtx.state : 'none';
            if (aState !== window.__audioLastState) {
                dlog('audio', 'state -> ' + aState);
                window.__audioLastState = aState;
            }
            // Audio health: playback rate vs correct pitch (1.00 = in tune).
            // Below 1.0 means the guest is producing audio slower than
            // realtime and the worklet is stretching to stay continuous.
            const a = window.__audioStat;
            const audioTxt = a && a.rate ? ` · audio ${a.rate.toFixed(2)}x` : '';
            // Pacing telemetry from the worker (clamp firings, burst exit
            // causes, max single-burst frame jump, hidden flag). Read it
            // with __pace() when diagnosing speed issues.
            if (m.pace) window.__lastPace = m.pace;
            const tpsTxt = (typeof m.tps === 'number') ? ` · ${m.tps.toFixed(0)}t/s` : '';
            // Auto-detail indicator: which render mode the guest runs + headroom state.
            const dTxt = m.detail ? ` · detail:${m.detail}${m.autoDetail ? '(auto)' : '(manual)'}` : '';
            $('stats').textContent =
                `MIPS: ${m.mips.toFixed(1)} · FPS: ${m.fps.toFixed(0)}/35${tpsTxt} · drawn ${m.drawn.toFixed(0)}${audioTxt}${dTxt} · ${m.instM.toFixed(1)}M inst`;
            // One-click reboot to high when auto-detail latched sustained headroom
            // (auto never switches low->high live: the 208px-bar hazard).
            const rb = $('btnReHi');
            if (rb) rb.style.display = (m.detail === 'low' && m.detailReadyHigh) ? '' : 'none';
            break;
        case 'save':
            try {
                let s = '';
                for (let i = 0; i < m.bytes.length; i += 0x8000) {
                    s += String.fromCharCode.apply(null, m.bytes.subarray(i, i + 0x8000));
                }
                localStorage.setItem('doom-save-' + m.slot, btoa(s));
                dlog('save', 'slot ' + m.slot + ' stored, ' + m.bytes.length + ' bytes');
            } catch (err) { dlog('save', 'FAILED slot ' + m.slot); }
            break;
        case 'loadReq': {
            // The guest busy-waits on this, so answer immediately.
            const raw = (m.slot >= 0 && m.slot < SAVE_SLOTS)
                ? localStorage.getItem('doom-save-' + m.slot) : null;
            let bytes = null;
            if (raw) {
                const bin = atob(raw);
                bytes = new Uint8Array(bin.length);
                for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
            }
            send({ t: 'loadResp', slot: m.slot, bytes }, bytes ? [bytes.buffer] : []);
            break;
        }
        case 'error':
            booted = false;
            dlog('error', m.message);
            console.error('doom worker:', m.message);
            break;
        case 'readResult':
            if (readPending.has(m.id)) {
                readPending.get(m.id)(m.vals || []);
                readPending.delete(m.id);
            }
            break;
    }
}

async function boot(keepDetail) {
    setStatus('booting…');
    dlog('boot', 'starting');
    prebootQueue.length = 0;   // stale taps from a previous instance die here
    fitCanvas();
    // Start audio at boot so scripted/headed runs (and watch-only sessions)
    // are audible without waiting for the first keypress; with no gesture yet
    // the context stays suspended until a keydown/mousedown resumes it.
    initAudio();
    paused = false;
    booted = false;
    $('btnPause').textContent = 'Pause';
    held.clear();
    updateKeysLabel();
    uartBuf = '';
    $('uart').textContent = '';

    if (worker) { worker.terminate(); worker = null; }

    try {
        const [svdXml, wad] = await Promise.all([
            fetch('vendor/stm32f407.svd?v=280').then((r) => r.text()),
            fetch('doom1.wad').then((r) => r.arrayBuffer()),
        ]);
        const firmware = new Uint8Array(atob(FIRMWARES.doom.bytes).split('').map((c) => c.charCodeAt(0)));

        // Restore the save slot map (which slots have a saved game) so the
        // load menu shows exactly the localStorage-backed slots.
        let saveMap = 0;
        for (let i = 0; i < SAVE_SLOTS; i++) {
            if (localStorage.getItem('doom-save-' + i)) saveMap |= 1 << i;
        }

        // Bump ?v= on every doom-worker.js edit — worker scripts cache as hard
        // as module scripts, and a stale copy looks exactly like a bug.
        worker = new Worker('doom-worker.js?v=185', { type: 'module' });
        worker.onmessage = onWorkerMessage;
        worker.onerror = (e) => {
            setStatus('worker failed: ' + (e.message || 'load error'), 'error');
            console.error(e);
        };
        // Boot detail: manual Low pins low; High pins high (auto off);
        // Auto (or a keepDetail reboot from High) boots high and lets the
        // worker's hysteresis drop to low only if gameplay sags.
        const bootLow = detailMode === 'low';
        // ?tb=1 opts the worker into translated-block execution (same
        // opt-in as the console page): page-side measurement only, the
        // default path is untouched.
        const tbOn = new URLSearchParams(location.search).has('tb');
        send({ t: 'boot', svdXml, wad, firmware, lowDetail: bootLow,
               detailMode: detailMode === 'auto' ? 'auto' : 'manual', saveMap, tb: tbOn }, [wad]);
        send({ t: 'hidden', hidden: document.hidden });
        startTicking();
    } catch (e) {
        setStatus('boot failed: ' + e.message, 'error');
        console.error(e);
    }
}

boot();
