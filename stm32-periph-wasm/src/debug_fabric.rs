//! Host-facing debug fabric: SWD/JTAG DP register file, halt/step
//! control, breakpoint + watchpoint lists, and the trip log.
//!
//! The DP is NOT memory-mapped on silicon (it lives behind the SWD/JTAG
//! pins), so the honest model here is a host-facing register set exposed
//! as `swd_*` WASM exports on `WasmCpu` — never an MMIO window. AP
//! fabric beyond AP0 is OUT: AP reads route to the live register file
//! only for the AP0 MEM-AP subset the facade exposes (CSW/TAR/DRW with
//! DRW mirroring into DP RDBUFF, BASE/IDR constants). ETM/TPIU stay
//! unmapped-benign (reads 0 through the peripheral hole — documented,
//! no trace fabric exists here to program).
//!
//! Halt/step/breakpoints act on the live core in `Cpu::run` (loop-top
//! checks, cheapest-first atomics like `TRACE_ON`); watchpoints hook
//! the `FlatMemory` data paths. While anything is armed the hot
//! interpreter fusions and the JS translated-block driver stand down
//! (both would skip PCs/accesses), so debug sessions are exact at
//! interpreter speed and full speed is untouched when disarmed.
//!
//! Trip codes (flat `[code, addr, pc]` triples from `debug_take_trips`):
//! 1 = host breakpoint, 2 = FPB breakpoint, 3 = watchpoint read,
//! 4 = watchpoint write. For breakpoints `addr == pc` (the instruction
//! about to execute — halt is BEFORE it, resume steps over it). For
//! watchpoints `addr` is the accessed address and `pc` the accessing
//! instruction (the core halts after that instruction completes, like
//! a DWT data watchpoint; PC then points at the next instruction).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

pub const TRIP_BP_HOST: u32 = 1;
pub const TRIP_BP_FPB: u32 = 2;
pub const TRIP_WATCH_READ: u32 = 3;
pub const TRIP_WATCH_WRITE: u32 = 4;

/// Watchpoint kind mask bits (facade `swdAddWatch(kind, ...)`).
pub const WATCH_READ: u32 = 1;
pub const WATCH_WRITE: u32 = 2;

static HALTED: AtomicBool = AtomicBool::new(false);
static BP_ARMED: AtomicBool = AtomicBool::new(false);
static WATCH_ARMED: AtomicBool = AtomicBool::new(false);
/// Interpreter fusions stand down while breakpoints/watchpoints are
/// armed or a single-step is in flight (one load on the hot path).
static FUSIONS_OFF: AtomicBool = AtomicBool::new(false);
static STEP_ONE: AtomicBool = AtomicBool::new(false);
/// Host probe crossings (mem_read/mem_write, AP DRW) never trip their
/// own watchpoints.
static WATCH_SUPPRESS: AtomicBool = AtomicBool::new(false);
static SKIP_VALID: AtomicBool = AtomicBool::new(false);
static SKIP_PC: AtomicU32 = AtomicU32::new(0);
static TRIP_PENDING: AtomicBool = AtomicBool::new(false);
static NEXT_SLOT: AtomicU32 = AtomicU32::new(1);

struct Bp {
    slot: u32,
    addr: u32,
    /// FPB comparators match the whole word (COMP[29:2] granularity);
    /// host breakpoints match the exact halfword PC.
    word_match: bool,
    fpb: Option<u32>,
}
struct Watch {
    slot: u32,
    lo: u32,
    hi: u32,
    mask: u32,
}

static BPS: Mutex<Vec<Bp>> = Mutex::new(Vec::new());
static WATCHES: Mutex<Vec<Watch>> = Mutex::new(Vec::new());
static TRIPS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static WATCH_TRIP_INFO: Mutex<Option<(u32, u32)>> = Mutex::new(None);

// DP/AP register storage (host-facing, see module doc).
static DP_CTRL: AtomicU32 = AtomicU32::new(0);
static DP_SELECT: AtomicU32 = AtomicU32::new(0);
static DP_RDBUFF: AtomicU32 = AtomicU32::new(0);
static AP_CSW: AtomicU32 = AtomicU32::new(0);
static AP_TAR: AtomicU32 = AtomicU32::new(0);

fn refresh_gates() {
    let bp = !BPS.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
    let w = !WATCHES.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
    BP_ARMED.store(bp, Ordering::Relaxed);
    WATCH_ARMED.store(w, Ordering::Relaxed);
    FUSIONS_OFF.store(
        bp || w || STEP_ONE.load(Ordering::Relaxed),
        Ordering::Relaxed,
    );
}

/// Fresh-instance reset (called from `system::reset_globals`): clears
/// every list, the halt, the trip log, and the DP/AP storage. Guest
/// reboots keep host breakpoints (a debugger session survives target
/// reset — `reset_runtime_state` deliberately does not call this);
/// FPB-synced entries are rebuilt by `Fpb::new` on reinit instead.
pub fn reset_all() {
    BPS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    WATCHES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    TRIPS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    *WATCH_TRIP_INFO.lock().unwrap_or_else(|e| e.into_inner()) = None;
    TRIP_PENDING.store(false, Ordering::Relaxed);
    SKIP_VALID.store(false, Ordering::Relaxed);
    STEP_ONE.store(false, Ordering::Relaxed);
    WATCH_SUPPRESS.store(false, Ordering::Relaxed);
    DP_CTRL.store(0, Ordering::Relaxed);
    DP_SELECT.store(0, Ordering::Relaxed);
    DP_RDBUFF.store(0, Ordering::Relaxed);
    AP_CSW.store(0, Ordering::Relaxed);
    AP_TAR.store(0, Ordering::Relaxed);
    set_halted(false);
    refresh_gates();
}

pub fn set_halted(v: bool) {
    HALTED.store(v, Ordering::Relaxed);
    // The DBGMCU freeze logic consults this same flag: a halted core
    // actually freezes timer/watchdog clocks whose freeze bits are set.
    crate::peripherals::dbgmcu::dbgmcu_set_halt(v);
}

pub fn halted() -> bool {
    HALTED.load(Ordering::Relaxed)
}

/// Resume from `pc` (Thumb bit ignored): arm the one-shot breakpoint
/// skip for the immediate next fetch so a breakpoint at the resume PC
/// steps over instead of re-tripping, then clear the halt.
pub fn resume_at(pc: u32) {
    SKIP_PC.store(pc & !1, Ordering::Relaxed);
    SKIP_VALID.store(true, Ordering::Relaxed);
    set_halted(false);
}

pub fn set_step_one(v: bool) {
    STEP_ONE.store(v, Ordering::Relaxed);
    refresh_gates();
}

/// True when the JS driver must stand translated blocks down
/// (breakpoints/watchpoints armed — they would skip inspected PCs).
pub fn armed() -> bool {
    BP_ARMED.load(Ordering::Relaxed) || WATCH_ARMED.load(Ordering::Relaxed)
}

pub fn fusions_off() -> bool {
    FUSIONS_OFF.load(Ordering::Relaxed)
}

/// Set the host-probe watchpoint suppress flag; returns the old value.
pub fn watch_suppress_set(v: bool) -> bool {
    WATCH_SUPPRESS.swap(v, Ordering::Relaxed)
}

pub fn watch_armed() -> bool {
    WATCH_ARMED.load(Ordering::Relaxed)
}

fn record_trip(code: u32, addr: u32, pc: u32) {
    TRIPS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .extend_from_slice(&[code, addr, pc]);
}

/// Drain the trip log as flat `[code, addr, pc]` triples.
pub fn take_trips() -> Vec<u32> {
    std::mem::take(&mut TRIPS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Loop-top breakpoint check (called with the fetch PC, Thumb bit
/// already masked by the caller shape). Returns true on a hit — the
/// run loop has already been halted and the trip recorded, so the
/// caller breaks BEFORE executing the instruction at `pc`.
pub fn check_breakpoint(pc: u32) -> bool {
    if !BP_ARMED.load(Ordering::Relaxed) {
        return false;
    }
    let pcw = pc & !1;
    if SKIP_VALID.load(Ordering::Relaxed) {
        // The skip applies to the immediate next fetch only: consume it
        // whether or not it matched, so a stale skip can never swallow
        // a later genuine hit at the same address.
        SKIP_VALID.store(false, Ordering::Relaxed);
        if pcw == SKIP_PC.load(Ordering::Relaxed) {
            return false;
        }
    }
    let code = {
        let bps = BPS.lock().unwrap_or_else(|e| e.into_inner());
        let mut hit: Option<u32> = None;
        for bp in bps.iter() {
            let m = if bp.word_match {
                (pcw & !3) == (bp.addr & !3)
            } else {
                pcw == bp.addr
            };
            if m {
                hit = Some(if bp.fpb.is_some() {
                    TRIP_BP_FPB
                } else {
                    TRIP_BP_HOST
                });
                break;
            }
        }
        hit
    };
    match code {
        Some(c) => {
            record_trip(c, pcw, pcw);
            set_halted(true);
            true
        }
        None => false,
    }
}

/// Memory-path watchpoint probe (data accesses only — fetch never
/// calls this). Latches the first trip; the run loop consumes it after
/// the accessing instruction and halts there.
pub fn watch_check(addr: u32, size: u32, is_write: bool) {
    if WATCH_SUPPRESS.load(Ordering::Relaxed) || !WATCH_ARMED.load(Ordering::Relaxed) {
        return;
    }
    if TRIP_PENDING.load(Ordering::Relaxed) {
        return;
    }
    let bit = if is_write { WATCH_WRITE } else { WATCH_READ };
    let code = if is_write {
        TRIP_WATCH_WRITE
    } else {
        TRIP_WATCH_READ
    };
    let end = addr.wrapping_add(size.max(1));
    let hit = {
        let ws = WATCHES.lock().unwrap_or_else(|e| e.into_inner());
        ws.iter()
            .any(|w| w.mask & bit != 0 && addr < w.hi && w.lo < end)
    };
    if hit {
        *WATCH_TRIP_INFO.lock().unwrap_or_else(|e| e.into_inner()) = Some((addr, code));
        TRIP_PENDING.store(true, Ordering::Relaxed);
    }
}

/// Cheap pending peek for the run loop (avoids an atomic swap per
/// instruction on the disarmed hot path).
pub fn watch_trip_pending() -> bool {
    TRIP_PENDING.load(Ordering::Relaxed)
}

/// Consume a latched watchpoint trip `(access_addr, code)`, if any.
pub fn take_watch_trip() -> Option<(u32, u32)> {
    if !TRIP_PENDING.swap(false, Ordering::Relaxed) {
        return None;
    }
    WATCH_TRIP_INFO
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

/// Record a watchpoint trip at instruction `instr_pc` and halt.
pub fn trip_watch(addr: u32, code: u32, instr_pc: u32) {
    record_trip(code, addr, instr_pc);
    set_halted(true);
}

fn next_slot() -> u32 {
    NEXT_SLOT.fetch_add(1, Ordering::Relaxed)
}

/// Add a host breakpoint at `addr` (stored halfword-exact); returns
/// the slot id for `remove_breakpoint`.
pub fn add_breakpoint(addr: u32) -> u32 {
    let slot = next_slot();
    BPS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(Bp {
            slot,
            addr: addr & !1,
            word_match: false,
            fpb: None,
        });
    refresh_gates();
    slot
}

pub fn remove_breakpoint(slot: u32) -> bool {
    let mut bps = BPS.lock().unwrap_or_else(|e| e.into_inner());
    let before = bps.len();
    bps.retain(|b| !(b.fpb.is_none() && b.slot == slot));
    let removed = bps.len() != before;
    drop(bps);
    refresh_gates();
    removed
}

/// Sync one FPB comparator slot from the guest-programmed register
/// (`None` clears it). Word-granular match like silicon COMP[29:2].
pub fn set_fpb_breakpoint(slot: u32, addr_word: Option<u32>) {
    let mut bps = BPS.lock().unwrap_or_else(|e| e.into_inner());
    bps.retain(|b| b.fpb != Some(slot));
    if let Some(a) = addr_word {
        bps.push(Bp {
            slot: u32::MAX,
            addr: a & !3,
            word_match: true,
            fpb: Some(slot),
        });
    }
    drop(bps);
    refresh_gates();
}

/// Drop every FPB-synced breakpoint (fresh peripheral instance).
pub fn clear_fpb_breakpoints() {
    let mut bps = BPS.lock().unwrap_or_else(|e| e.into_inner());
    bps.retain(|b| b.fpb.is_none());
    drop(bps);
    refresh_gates();
}

pub fn breakpoint_count() -> usize {
    BPS.lock().unwrap_or_else(|e| e.into_inner()).len()
}

/// Add a watchpoint over `[addr, addr+len)` for the access kinds in
/// `mask` (WATCH_READ/WATCH_WRITE bits); returns the slot id.
pub fn add_watchpoint(mask: u32, addr: u32, len: u32) -> u32 {
    let slot = next_slot();
    let mask = if mask & 3 == 0 { WATCH_READ | WATCH_WRITE } else { mask & 3 };
    WATCHES.lock().unwrap_or_else(|e| e.into_inner()).push(Watch {
        slot,
        lo: addr,
        hi: addr.wrapping_add(len.max(1)),
        mask,
    });
    refresh_gates();
    slot
}

pub fn remove_watchpoint(slot: u32) -> bool {
    let mut ws = WATCHES.lock().unwrap_or_else(|e| e.into_inner());
    let before = ws.len();
    ws.retain(|w| w.slot != slot);
    let removed = ws.len() != before;
    drop(ws);
    refresh_gates();
    removed
}

// ── DP register file (host-facing; addresses are DP byte offsets) ─────

fn ctrl_stat_read() -> u32 {
    let stored = DP_CTRL.load(Ordering::Relaxed);
    // CSYSPWRUPACK (29) follows CSYSPWRUPREQ (30); CDBGPWRUPACK (28)
    // follows CDBGPWRUPREQ (31) — the model powers up instantly.
    stored | (((stored >> 31) & 1) << 28) | (((stored >> 30) & 1) << 29)
}

/// DP read. `idcode` is the live DBGMCU IDCODE word (per-chip identity
/// from `init_svd_chip` — the DPIDR this model reports). Addresses:
/// 0x00 DPIDR, 0x04 ABORT (reads 0), 0x08 CTRL/STAT, 0x0C RDBUFF,
/// 0x10 SELECT (model-extension readback; on DPv1 silicon the 0xC read
/// is RDBUFF and SELECT is write-only).
pub fn dp_read(addr: u32, idcode: u32) -> u32 {
    match addr & !3 {
        0x00 => idcode,
        0x04 => 0,
        0x08 => ctrl_stat_read(),
        0x0C => DP_RDBUFF.load(Ordering::Relaxed),
        0x10 => DP_SELECT.load(Ordering::Relaxed),
        _ => 0,
    }
}

pub fn dp_write(addr: u32, v: u32) {
    match addr & !3 {
        // ACK bits (29:28) are read-only reflections of the REQ bits.
        0x08 => DP_CTRL.store(v & !0x3000_0000, Ordering::Relaxed),
        0x0C => DP_SELECT.store(v, Ordering::Relaxed),
        // 0x04 ABORT: no sticky-error state exists to clear.
        _ => {}
    }
}

pub fn dp_select() -> u32 {
    DP_SELECT.load(Ordering::Relaxed)
}

pub fn rdbuff_set(v: u32) {
    DP_RDBUFF.store(v, Ordering::Relaxed);
}

/// Selected AP number (SELECT[31:24]); only AP0 has a fabric here.
pub fn ap_sel() -> u32 {
    (DP_SELECT.load(Ordering::Relaxed) >> 24) & 0xFF
}

pub fn ap_csw() -> u32 {
    AP_CSW.load(Ordering::Relaxed)
}
pub fn ap_csw_set(v: u32) {
    AP_CSW.store(v, Ordering::Relaxed);
}
pub fn ap_tar() -> u32 {
    AP_TAR.load(Ordering::Relaxed)
}
pub fn ap_tar_set(v: u32) {
    AP_TAR.store(v, Ordering::Relaxed);
}

/// Serializes every test that touches the process-global fabric
/// (unit pins here + the FPB pin + the cpu integration pins): the
/// lists/halt are singletons, so parallel tests must not interleave.
#[cfg(test)]
pub(crate) static FAB_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) fn fab_lock() -> std::sync::MutexGuard<'static, ()> {
    FAB_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    // DP register file: DPIDR mirrors the per-chip DBGMCU word,
    // CTRL/STAT ACKs follow REQs, SELECT stores, RDBUFF mirrors AP reads.
    #[test]
    fn dp_registers() {
        let _g = fab_lock();
        reset_all();
        let (ctrl_stat, sel, rdbuff) = {
            assert_eq!(dp_read(0x00, 0x1001_6413), 0x1001_6413, "DPIDR = live IDCODE");
            assert_eq!(dp_read(0x00, 0x1000_6423), 0x1000_6423, "DPIDR per-chip (F401)");
            assert_eq!(dp_read(0x04, 0), 0, "ABORT reads 0");
            dp_write(0x08, 0xC000_0000);
            let cs = dp_read(0x08, 0);
            dp_write(0x0C, 0x0100_00F0);
            let sel = (dp_read(0x10, 0), ap_sel());
            rdbuff_set(0xDEAD_BEEF);
            (cs, sel, dp_read(0x0C, 0))
        };
        reset_all();
        assert_eq!(ctrl_stat & 0x3000_0000, 0x3000_0000, "both ACKs follow REQs");
        assert_eq!(ctrl_stat & 0xC000_0000, 0xC000_0000, "REQ bits stored");
        assert_eq!(sel.0, 0x0100_00F0, "SELECT stored");
        assert_eq!(sel.1, 1, "APSEL decoded from SELECT[31:24]");
        assert_eq!(rdbuff, 0xDEAD_BEEF, "RDBUFF holds last AP read");
    }

    // CTRL/STAT write of ACK bits alone must not latch (RO reflections).
    #[test]
    fn dp_ctrl_ack_bits_readonly() {
        let _g = fab_lock();
        reset_all();
        let cs = {
            dp_write(0x08, 0x3000_0000);
            dp_read(0x08, 0)
        };
        reset_all();
        assert_eq!(cs & 0x3000_0000, 0, "ACK write without REQ reads 0");
    }

    // Breakpoint match + one-shot skip semantics at the fabric level.
    #[test]
    fn breakpoint_match_and_skip() {
        let _g = fab_lock();
        reset_all();
        let slot = add_breakpoint(0x0800_0102);
        let (hit1, step_over, hit2) = {
            let h1 = check_breakpoint(0x0800_0102);
            resume_at(0x0800_0102 | 1);
            let so = check_breakpoint(0x0800_0102); // skipped once
            let h2 = check_breakpoint(0x0800_0102); // trips again
            (h1, so, h2)
        };
        let trips = take_trips();
        reset_all();
        assert!(hit1, "first arrival trips");
        assert!(!step_over, "resume steps over the breakpoint");
        assert!(hit2, "later arrival trips again");
        assert_eq!(trips, vec![TRIP_BP_HOST, 0x0800_0102, 0x0800_0102,
                                TRIP_BP_HOST, 0x0800_0102, 0x0800_0102]);
        // Removal disarms.
        let slot2 = add_breakpoint(0x0800_0200);
        assert!(remove_breakpoint(slot2));
        assert!(!BP_ARMED.load(Ordering::Relaxed) || breakpoint_count() == 1);
        let _ = slot;
        reset_all();
    }

    // Watchpoint overlap + kind filtering + suppress.
    #[test]
    fn watchpoint_overlap_and_kinds() {
        let _g = fab_lock();
        reset_all();
        let slot = add_watchpoint(WATCH_WRITE, 0x2000_0040, 4);
        let (w1, r1, partial, suppressed) = {
            watch_check(0x2000_0040, 4, true);
            let a = take_watch_trip();
            watch_check(0x2000_0040, 4, false); // read kind not watched
            let b = take_watch_trip();
            watch_check(0x2000_0042, 2, true); // partial overlap trips
            let c = take_watch_trip();
            let prev = watch_suppress_set(true);
            watch_check(0x2000_0040, 4, true);
            let d = take_watch_trip();
            watch_suppress_set(prev);
            (a, b, c, d)
        };
        let removed = remove_watchpoint(slot);
        let armed_after = watch_armed();
        reset_all();
        assert_eq!(w1, Some((0x2000_0040, TRIP_WATCH_WRITE)));
        assert_eq!(r1, None, "read does not trip a write watchpoint");
        assert_eq!(partial, Some((0x2000_0042, TRIP_WATCH_WRITE)));
        assert_eq!(suppressed, None, "suppressed probe access does not trip");
        assert!(removed && !armed_after, "removal disarms");
    }
}
