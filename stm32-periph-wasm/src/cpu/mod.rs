pub mod regs;
pub mod mem;
pub(crate) mod thumb;
#[cfg(test)]
mod tests;
pub use regs::Regs;
pub use mem::Memory;
use mem::FlatMemory;
use crate::system::WasmSystem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// EXC_RETURN values we support: thread returns (F9/FD, +FP twins E9/ED)
/// and handler returns for nested preemption (F1/E1).
pub const EXC_RETURN_MSP: u32 = 0xFFFFFFF9;
pub const EXC_RETURN_PSP: u32 = 0xFFFFFFFD;
pub const EXC_RETURN_HANDLER: u32 = 0xFFFFFFF1;
/// Same, with an FP-extended frame (EXC_RETURN bit 4 == 0): issued when the
/// stacked frame reserved S0-S15.
pub const EXC_RETURN_MSP_FP: u32 = 0xFFFFFFE9;
pub const EXC_RETURN_PSP_FP: u32 = 0xFFFFFFED;
/// Return to handler mode (nested preemption): unstacks from MSP and
/// resumes the outer handler. FP variant for an FP-extended frame.
pub const EXC_RETURN_HANDLER_FP: u32 = 0xFFFFFFE1;

/// ARMv8-M EXC_RETURN bases (DDI 0553): prefix 0xFF, S(bit6)=0, DCRS(bit5)=1,
/// FType(bit4)=1 (basic frame), ES(bit0)=0 — the no-Security-Extension tier
/// this slice models. FP frames clear bit 4. Transcribed from
/// rsemu-cpu-arm `sys::exc_return` (MIT, Karpeles Lab 2026).
pub const EXC_RETURN_V8_HANDLER: u32 = 0xFFFFFFB0;
pub const EXC_RETURN_V8_THREAD_MSP: u32 = 0xFFFFFFB8;
pub const EXC_RETURN_V8_THREAD_PSP: u32 = 0xFFFFFFBC;

/// Encode the ARMv8-M EXC_RETURN for an entry. Handler mode always uses
/// MSP here (Mode clear + SPSEL set does not exist). `secure` is the
/// SecureOnly tier (S3): every exception is taken from and to Secure
/// state, so S(bit6) and ES(bit0) are set — numerically the ARMv7-M
/// values 0xFFFFFFF1/F9/FD from the v8 bases. Transcribed from
/// rsemu-cpu-arm `v8m::encode_exc_return` (MIT).
pub const fn encode_exc_return_v8(from_handler: bool, from_psp: bool, fp_frame: bool, secure: bool) -> u32 {
    let base = if from_handler {
        EXC_RETURN_V8_HANDLER
    } else if from_psp {
        EXC_RETURN_V8_THREAD_PSP
    } else {
        EXC_RETURN_V8_THREAD_MSP
    };
    let base = if secure { base | (1 << 6) | 1 } else { base };
    if fp_frame { base & !(1 << 4) } else { base }
}

/// Decode an ARMv8-M EXC_RETURN to (to_handler, use_psp, fp_frame), or
/// None for INVPC. Bits [31:7]=0xFF..FF, DCRS(bit5)=1, reserved bit1=0;
/// handler-on-PSP is illegal. S/ES must both be clear on the no-SE tier
/// and both set on a SecureOnly part (`secure`) — mixed values are
/// illegal in either tier. Transcribed from rsemu-cpu-arm
/// `v8m::decode_exc_return` (MIT).
pub const fn decode_exc_return_v8(value: u32, secure: bool) -> Option<(bool, bool, bool)> {
    const FIXED_MASK: u32 = 0xFFFF_FF80 | (1 << 6) | (1 << 5) | (1 << 1) | 1;
    let fixed = 0xFFFF_FF80 | (1 << 5) | if secure { (1 << 6) | 1 } else { 0 };
    if value & FIXED_MASK != fixed {
        return None;
    }
    let to_handler = value & (1 << 3) == 0;
    let use_psp = value & (1 << 2) != 0;
    if to_handler && use_psp {
        return None;
    }
    Some((to_handler, use_psp, value & (1 << 4) == 0))
}

/// `FNC_RETURN` (DDI 0553): what `BLXNS` leaves in LR and what a branch
/// to it (Thumb bit either way) returns from NS code to the Secure
/// caller. Transcribed from rsemu-cpu-arm `exec/tz.rs` (MIT).
pub const FNC_RETURN: u32 = 0xFEFF_FFFF;
/// Integrity signature at the foot of a callee-saved frame; bit 0 is
/// the frame's FType on an FPU part (rsemu `INTEGRITY_SIGNATURE`).
pub const INTEGRITY_SIGNATURE: u32 = 0xFEFA_125B;

/// Encode a TrustZone EXC_RETURN (S4): v8 bases with DCRS(bit5)
/// explicit, S(bit6)=from-secure, ES(bit0)=to-secure. Transcribed
/// from rsemu-cpu-arm `exec/tz.rs` (MIT). Fresh takes always carry
/// DCRS=1 (`encode_exc_return_tz`); a tail-chain into Secure state
/// over a shielded frame clears it (S5c-4, rsemu `taken(tail_chain)`).
pub const fn encode_exc_return_tz_d(
    from_handler: bool,
    from_psp: bool,
    fp_frame: bool,
    from_secure: bool,
    to_secure: bool,
    dcrs: bool,
) -> u32 {
    let base = if from_handler {
        EXC_RETURN_V8_HANDLER
    } else if from_psp {
        EXC_RETURN_V8_THREAD_PSP
    } else {
        EXC_RETURN_V8_THREAD_MSP
    };
    let mut v = base;
    if dcrs {
        v |= 1 << 5;
    } else {
        v &= !(1 << 5);
    }
    if from_secure {
        v |= 1 << 6;
    }
    if to_secure {
        v |= 1;
    }
    if fp_frame {
        v & !(1 << 4)
    } else {
        v
    }
}

/// Fresh-take encoding: DCRS is always set (no callee-shield frame is
/// claimed by a directly taken handler; `taken` may push one below
/// the frame for a Non-secure target, which PopStack finds via ES).
pub const fn encode_exc_return_tz(
    from_handler: bool,
    from_psp: bool,
    fp_frame: bool,
    from_secure: bool,
    to_secure: bool,
) -> u32 {
    encode_exc_return_tz_d(from_handler, from_psp, fp_frame, from_secure, to_secure, true)
}

/// Decode a TrustZone EXC_RETURN to (to_handler, use_psp, fp_frame,
/// from_secure(S), to_secure(ES), dcrs). Prefix bits [31:7] must be
/// all-ones and bit 1 RES0; handler-on-PSP is illegal (rsemu
/// `decode_exc_return` shape, MIT).
pub const fn decode_exc_return_tz(
    value: u32,
) -> Option<(bool, bool, bool, bool, bool, bool)> {
    if value & 0xFFFF_FF80 != 0xFFFF_FF80 || value & (1 << 1) != 0 {
        return None;
    }
    let to_handler = value & (1 << 3) == 0;
    let use_psp = value & (1 << 2) != 0;
    if to_handler && use_psp {
        return None;
    }
    Some((
        to_handler,
        use_psp,
        value & (1 << 4) == 0,
        value & (1 << 6) != 0,
        value & 1 != 0,
        value & (1 << 5) != 0,
    ))
}

/// PC trace for execution debugging: when
/// enabled, every executed instruction appends its PC. Bounded by the
/// harness (enable late, drain early); a runaway buffer just costs memory.
static TRACE_ON: AtomicBool = AtomicBool::new(false);

/// TB-translation active flag (driver sets it when translated blocks are
/// enabled): gates `fused_memcntdn` OFF so the interpreter steps the
/// stack-counter loop instruction-by-instruction and chunk-end PCs land
/// on loop boundaries where TB submits can engage (the fusion otherwise
/// eats whole delay calls per dispatch and starves TB submits — Round 5
/// analysis; TB-off firmware keeps the fusion win untouched).
static TB_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Set/clear the TB-active fusion gate (driver, at createEmulator when
/// translated blocks are on).
pub fn set_tb_active(v: bool) {
    TB_ACTIVE.store(v, Ordering::Relaxed);
}
static TRACE_BUF: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Enable PC tracing. Cheap when off (one atomic load per instruction).
pub fn trace_start() {
    TRACE_ON.store(true, Ordering::Relaxed);
}
/// Disable PC tracing (buffer keeps whatever was recorded).
pub fn trace_stop() {
    TRACE_ON.store(false, Ordering::Relaxed);
}
/// Drain and return the recorded PCs.
pub fn take_trace() -> Vec<u32> {
    std::mem::take(&mut TRACE_BUF.lock().unwrap())
}
/// Drain the trace buffer WITHOUT disabling tracing (fresh-instance
/// hygiene; called by reset_globals so one instance's PCs never leak
/// into the next instance's trace).
pub fn clear_trace() {
    TRACE_BUF.lock().unwrap().clear();
}
/// The CPU stopped because of this (unknown instruction, BKPT, branch to
/// ARM state, ...). `pc` is the faulting instruction address (without thumb
/// bit); `op1`/`op2` are the raw halfwords; `len` is 2 or 4.
#[derive(Clone, Copy, Debug, Default)]
pub struct CpuFault {
    pub pc: u32,
    pub op1: u16,
    pub op2: u16,
    pub len: u8,
}

/// Saved IT-block state across an exception (pushed on entry, popped on
/// return — the handler runs with a clean ITSTATE, per ARM).
#[derive(Clone, Copy, Debug, Default)]
struct SavedIt {
    cond: u8,
    mask: u8,
    n: u8,
    idx: u8,
}

/// Saved lazy-FP-stacking state across an exception (pushed on entry,
/// popped on return — parallel to it_stack, which is what makes NESTED
/// FPU use safe: an inner reserve clobbers the model's LSPACT/FPCAR, and
/// the pop restores the outer frame's).
#[derive(Clone, Copy, Debug, Default)]
struct SavedFp {
    lspact: bool,
    fpcar: u32,
    /// VPR at entry (MVE predication state; silicon stacks it in
    /// the extended frame's reserved word — core-side save here,
    /// guest-visible frame layout unchanged).
    vpr: u32,
}

/// Pre-instruction snapshot for precise deferred data faults (S6 class 2):
/// the run loop copies this before executing an instruction that can latch
/// a deferred fault (MPU/tz/unalign armed, or a load-class opcode whose
/// destination must survive a bus fault) and restores it at the loop-top
/// raise, so the exception frame stacks the FAULTING PC and the pre-load
/// register values (rsemu `Exec::execute_one` boundary; DDI0553 precise
/// data faults). Taken only on the armed/load path — the unarmed polling
/// hot path pays two field stores (`pend_pc`/`pend_ipsr`) and no copy.
/// Load-multiple instructions are excluded (rsemu binds each register as
/// it loads and restores only the base — DDI 0403E.b B1.5.10); store
/// multiples restore (base/SP writeback must not happen on fault).
#[derive(Clone, Copy)]
struct PreciseSnap {
    regs: Regs,
    it_cond: u8,
    it_mask: u8,
    it_n: u8,
    it_idx: u8,
    it_pred: bool,
    excl_addr: Option<u32>,
    ipsr: u32,
}

/// One entered exception: the IRQ (for IPSR restore on nested returns and
/// NVIC active-bit hygiene), the stack its frame went onto, and the frame
/// size the eventual return must unstack (tail-chain reuses it instead).
#[derive(Clone, Copy, Debug)]
struct ExcEntry {
    irq: i32,
    to_psp: bool,
    /// FP frame size in bytes: 0 = basic (32), 104 = extended,
    /// 168 = VLSTM under TZ+TS (S5c). EXC_RETURN.FType only
    /// distinguishes basic vs extended; the return path re-derives
    /// VLSTM from FPCCR.TS (rsemu PopStack).
    fp_size: u8,
    /// S4: security state the handler was taken TO (false off-TZ).
    to_secure: bool,
}

/// S4 core-side banked register copy (the OTHER security state's):
/// MSP/PSP + limits, CONTROL.nPRIV/SPSEL, PRIMASK/BASEPRI/FAULTMASK —
/// rsemu-cpu-arm `Banked` (MIT). FPCA/SFPA are live-only (FPCA sticky
/// in CONTROL bit 2; SFPA is CONTROL bit 3, Secure-writable).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CoreBank {
    pub msp: u32,
    pub psp: u32,
    pub msplim: u32,
    pub psplim: u32,
    /// CONTROL bits 0..1 (nPRIV, SPSEL) only.
    pub control: u32,
    pub primask: bool,
    pub basepri: u8,
    pub faultmask: bool,
}

pub struct Cpu {
    pub regs: Regs,
    pub cycles: u64,
    pub fault: Option<CpuFault>,
    // IT-block state. `n == 0` means no active block. `idx` counts consumed
    // instructions (1-based). See the IT rule in thumb.rs (`it_ok`): j>=2
    // uses `cond` iff mask bit (5-j) equals cond bit 0, else the inverse.
    pub it_cond: u8,
    pub it_mask: u8,
    pub it_n: u8,
    pub it_idx: u8,
    /// True while executing a predicated (in-IT-block) instruction. Snapshot
    /// at exec top before `it_ok` consumes/resets the slot: T1 MOVS/ADD-reg/
    /// SUB-reg preserve flags when predicated (GCC/Unicorn/vanilla semantics;
    /// e.g. D_PageTicker's `itt lt; movlt; strlt` and S_Start's `addle` need
    /// N live for the next slot). Unpredicated behavior is unchanged.
    pub it_pred: bool,
    /// Exception number currently executing (0 = thread mode). Mirrors IPSR.
    pub ipsr: u32,
    /// Entered exceptions (innermost last): drives IPSR, execution
    /// priority, and tail-chain frame reuse.
    exc_stack: Vec<ExcEntry>,
    /// Saved IT states, parallel to exc_stack.
    it_stack: Vec<SavedIt>,
    /// Saved lazy-FP states, parallel to exc_stack.
    fp_stack: Vec<SavedFp>,
    /// Break `run()` when the model has a pending interrupt, so a driver
    /// with guest exception delivery can take it. Off by default: polling
    /// firmware (and the plain JS driver stepping loop) must run full
    /// budgets, where pending model IRQs never stop execution.
    pub deliver_irqs: bool,
    /// Cortex-M0+ (ARMv6-M) strict mode: Thumb-1 only. Every 32-bit
    /// encoding and every v7-M-only 16-bit surface (CBZ/CBNZ, CPS-f,
    /// MRS/MSR BASEPRI/FAULTMASK) is a HardFault; all synchronous faults
    /// (undef, bus, align, MPU) collapse to HardFault vector 3 with the
    /// SHCSR fault enables inert (no MemManage/BusFault/UsageFault
    /// vectors exist on ARMv6-M). Interpreter fusions stand down (three
    /// of the five shapes are wide-insn loops). Default false: the v7-M
    /// decoder and fault ladder run bit-identically. Set via the
    /// `set_m0_strict` wasm export; survives `reset()` like
    /// `deliver_irqs` (a mode, not per-boot state).
    pub m0_strict: bool,
    /// Cortex-M3 (ARMv7-M base profile) strict mode: the M4-only
    /// surfaces fault as undefined — the whole VFP coprocessor space
    /// (EC00-EFFF + FE rounding forms), TBB/TBH, and the DSP-extension
    /// multiply families (FB ops 1-4, SMLALD sub-form, SMLSLD form).
    /// Everything else M4-shaped stays legal (MOVW/MOVT, SDIV/UDIV,
    /// SMLAL/SMMLA/USADA8, barriers, exclusives — all ARMv7-M/ARMv6T2).
    /// Decoder faults route through the UsageFault ladder
    /// (`usage_target`, SHCSR.USGFAULTENA) instead of the loud halt,
    /// silicon-M3 style; fusions stay ON (every fused shape is a valid
    /// M3 encoding). Default false: the M4F decoder runs bit-identical.
    /// Set via the `set_m3_strict` wasm export; survives `reset()`
    /// like `m0_strict`. CCR trap defaults (UNALIGN_TRP/DIV_0_TRP reset
    /// 0) already match M3 silicon, so no CCR gate rides along.
    pub m3_strict: bool,
    /// Cortex-M33 (ARMv8-M Mainline, NS subset) mode: SG/TT/TTT, the
    /// LDAx/STLx/LDAEXx/STLEXx acquire-release family, MSPLIM/PSPLIM +
    /// STKOF, and the v8-M EXC_RETURN format (Absent tier: no Security
    /// Extension — SG is a NOP, BXNS/BLXNS/TTA* are UNDEFINED, EXC_RETURN
    /// S/ES must be 0). Adapted from rsemu-cpu-arm v8m (MIT, Karpeles
    /// Lab 2026; audit in .pw-scratch/rsemu_audit/REPORT.md). Default
    /// false: the ARMv7-M decoder/exception format runs bit-identically.
    /// Set via the `set_v8m` wasm export; survives `reset()` like
    /// `m3_strict` (a mode, not per-boot state; the stack limits in
    /// `Regs` do reset). TB translation and the interpreter fusions
    /// stand down under it (their shapes are M4-profile).
    pub v8m: bool,
    /// TrustZone present (S4 plumbing only this slice: stored, never
    /// consulted — the v8m paths above model the no-SE tier). Set via
    /// the `set_tz` wasm export; survives `reset()`.
    pub tz: bool,
    /// SecureOnly tier (S3, rsemu `Security::SecureOnly`): the Security
    /// Extension is present and the PE resets Secure and never leaves
    /// it. Observable effects, all storage/reporting only — EXC_RETURN
    /// gains S/ES set at entry and requires them on return, the SAU is
    /// storage feeding `TT`'s security half, and nothing is enforced
    /// (no SecureFault; that is the full-TrustZone tier, S4). Only
    /// consulted inside the v8m paths. Set via the `set_secure_only`
    /// wasm export; survives `reset()` like `tz`.
    pub secure_only: bool,
    /// S4 current security state (true = Secure; the PE resets Secure).
    /// Only consulted when `tz` is set; `reset()` restores true. The
    /// process-global mirror is `system::CURRENT_SECURE`.
    pub secure: bool,
    /// S4 banked core copy of the other security state (see CoreBank).
    pub(crate) other: CoreBank,
    /// Local exclusive monitor address (v8-M LDAEX/STLEX; the v7-M
    /// LDREX/STREX arms keep their always-succeed behaviour). None at
    /// reset and after any STLEX*.
    pub excl_addr: Option<u32>,
    /// ARMv8.1-M tail-predication datatype recorded by DLSTP/WLSTP
    /// (0=.8, 1=.16, 2=.32, 3=.64) for LETP's VLMAX decrement. This
    /// is the LR/PC half of the MVE tail-loop state only: full VPR
    /// predication is S7b scope (a real MVE body faults loudly at its
    /// first vector instruction, so the recorded datatype is the
    /// only observable piece today). None at reset; LETP with no
    /// recorded datatype faults (UNDEFINED ladder under v8m) rather
    /// than guessing a decrement. S7b: the datatype also drives
    /// MVE tail masking (`mve_elem_mask` in thumb.rs) and LETP
    /// exit clears it (LTPSIZE := 4); VCTP sets P0 directly and
    /// does not touch this field, like the manual.
    pub tail_dt: Option<u8>,
    /// Core identity for dual-core phase 2 (WB55): 0 = CPU1 (CM4),
    /// 1 = CPU2 (CM0+). Set by lib.rs at CPU2 creation (`core_id = 1`);
    /// CPU1 objects keep the `new()` default 0. Exception selection
    /// (pending bits, enable, priority, pend/take, active state) reads
    /// THIS core's NVIC via `nvic_cell` — a field, not the
    /// `current_core` atomic, because nested delivery inside
    /// `take_exception`/`exception_return` must keep selecting the
    /// running core even across slice boundaries and re-entry, where
    /// a global bracket is exactly the thing that can be stale. (The
    /// SCB/SysTick MMIO windows still dispatch by `current_core` —
    /// `cpu2_step` brackets the whole slice, and every model read
    /// inside a slice happens under that bracket; see Peripherals.)
    pub core_id: u8,
    /// VFP double-precision (fpv5, sz=1 encodings, D0-D31) present.
    /// Default false: every DP encoding takes the loud `fault()` path
    /// (FPU-less/SP-only profile) and the SP decoder runs bit-identical.
    /// A mode, not per-boot state: survives `reset()` like `m0_strict`.
    /// Chip-to-flag wiring is the driver's later slice (no wasm export
    /// here by design).
    pub fp_dp: bool,
    /// Halted in WFI/WFE (low-power). JS advances virtual time and wakes
    /// via `wake()` when an interrupt is pending. Only set when
    /// `deliver_irqs` is on; otherwise WFI is a nop.
    pub sleeping: bool,
    /// Local event register for WFE/SEV: SEV sets it; WFE with it set
    /// clears it and skips sleep; exception entry/return set it (silicon
    /// rule — an ISR running means a later WFE must not nap). Single-core,
    /// so no cross-core event fabric is needed.
    pub event_register: bool,
    /// ART-lite fetch state (see the run-loop fetch hook): the buffered
    /// and prefetched 128-bit flash lines (pc>>4; ART_INVALID = none —
    /// real line ids are ≤ 0x0FFFFFFF so the sentinel never collides),
    /// stall cycles charged but not yet published, and the ppm
    /// fractional carry for cycle publication. Timing-only state: never
    /// affects executed-instruction accounting (`done`/`cycles`).
    pub art_line: u32,
    pub art_next: u32,
    pub art_stall_cycles: u64,
    pub ppm_carry: i64,
    /// Diagnostics (permanent, like `exc_depth`): the last INVPC path
    /// taken in `exception_return` (1 = empty at entry, 2 = nested
    /// thread return, 4 = handler return with no outer), the exc depth
    /// after the pop at that fault, and the outer irq (offset by +16,
    /// 0xFF = none) — packed by `invpc_diag()`.
    pub dbg_invpc_path: u32,
    pub dbg_invpc_depth: u32,
    pub dbg_invpc_outer: u32,
    /// Tail-chain returns whose crafted EXC_RETURN named a different
    /// stack (or FP frame size) than the recorded entry — the chained
    /// handler's LR must follow the FRAME, not the recorded take.
    pub dbg_tail_stack_mismatch: u32,
    pub dbg_tail_fp_mismatch: u32,
    /// Diagnostic ring of the last exception take/chain/return events
    /// (packed kind<<16 | (irq+16)<<8 | depth-after, capped at 64):
    /// 1 = take, 2 = tail-chain enter, 3 = return pop. Lets a probe
    /// replay the exact nesting sequence around a fault (PX4 fmuv3:
    /// PendSV taken inside the SysTick common handler).
    pub dbg_exc_log: Vec<u32>,
    /// Diagnostic: snapshot at the ArduPilot fmuv3 exit-from-isr svc
    /// trampoline (0x08005466), taken at the exec16 head BEFORE it_ok:
    /// [it_n, it_idx, it_cond, it_mask, basepri, xpsr>>28, ipsr,
    /// taken, faulted, svc_prio_byte]. taken/faulted fill in the SVC
    /// arm (0 if predication skipped the arm). Lets a probe read the
    /// exact gate/IT state at the wedging svc without cadence change.
    pub dbg_svc_tramp: [u32; 10],
    /// Precise-deferred-fault snapshot of the LAST executed instruction
    /// (see PreciseSnap): survives `run()` slice boundaries because the JS
    /// driver steps in slices and a fault latched at a slice end must
    /// restore at the next slice's loop-top raise. Cleared on `reset()`
    /// and when consumed at a raise. `pend_pc`/`pend_ipsr` are set for
    /// every instruction (the PC rewind is free); the snapshot copy is
    /// only taken when a fault channel is armed or the opcode is a
    /// load class.
    pend_snap: Option<PreciseSnap>,
    pend_pc: u32,
    pend_ipsr: u32,
    pend_valid: bool,
}

/// Sentinel for "no buffered/prefetched ART line".
pub const ART_INVALID: u32 = u32::MAX;
/// Flash fetch window for ART accounting (F4 flash lives at
/// 0x0800_0000, max 2MB on F429ZI). Fetches outside it (SRAM, EXTRAM)
/// never stall — silicon's ART only fronts the internal flash.
const ART_FLASH_MIN: u32 = 0x0800_0000;
const ART_FLASH_MAX: u32 = 0x0820_0000;

impl Cpu {
    pub fn new(sp: u32, pc: u32) -> Self {
        // Fresh CPU boots privileged in thread mode (CONTROL reset = 0).
        crate::system::set_cpu_context(true, false);
        crate::system::set_current_ipsr(0);
        // Native tests share one process: a previous test's MPU state must
        // not leak into this instance (the fresh SYS has CTRL=0 regions).
        crate::system::set_mpu_enabled(false);
        crate::system::set_v8m_active(false);
        crate::system::set_secure_only_active(false);
        crate::system::set_tz_active(false);
        crate::system::set_current_secure(true);
        crate::system::set_mpu_force_unpriv(false);
        crate::system::set_unalign_trp(false);
        let _ = crate::system::take_mpu_fault();
        let _ = crate::system::take_align_fault();
        let _ = crate::system::take_bus_fault();
        let _ = crate::system::take_secure_fault();
        Self {
            regs: Regs::new(sp, pc),
            cycles: 0,
            fault: None,
            it_cond: 0,
            it_mask: 0,
            it_n: 0,
            it_idx: 0,
            it_pred: false,
            ipsr: 0,
            exc_stack: Vec::new(),
            it_stack: Vec::new(),
            fp_stack: Vec::new(),
            deliver_irqs: false,
            m0_strict: false,
            m3_strict: false,
            v8m: false,
            tz: false,
            secure_only: false,
            secure: true,
            other: CoreBank::default(),
            excl_addr: None,
            tail_dt: None,
            fp_dp: false,
            core_id: 0,
            sleeping: false,
            event_register: false,
            art_line: ART_INVALID,
            art_next: ART_INVALID,
            art_stall_cycles: 0,
            ppm_carry: 0,
            dbg_invpc_path: 0,
            dbg_invpc_depth: 0,
            dbg_invpc_outer: 0xFF,
            dbg_tail_stack_mismatch: 0,
            dbg_tail_fp_mismatch: 0,
            dbg_exc_log: Vec::new(),
            dbg_svc_tramp: [0; 10],
            pend_snap: None,
            pend_pc: 0,
            pend_ipsr: 0,
            pend_valid: false,
        }
    }
    pub fn reset(&mut self, sp: u32, pc: u32) {
        self.regs = Regs::new(sp, pc);
        // S4: a reboot resets into Secure state (the PE reset state).
        self.secure = true;
        self.other = CoreBank::default();
        crate::system::set_current_secure(true);
        let _ = crate::system::take_secure_fault();
        self.fault = None;
        self.it_cond = 0;
        self.it_mask = 0;
        self.it_n = 0;
        self.it_idx = 0;
        self.ipsr = 0;
        self.exc_stack.clear();
        self.it_stack.clear();
        self.fp_stack.clear();
        self.excl_addr = None;
        self.tail_dt = None;
        self.sleeping = false;
        self.event_register = false;
        self.art_line = ART_INVALID;
        self.art_next = ART_INVALID;
        self.art_stall_cycles = 0;
        self.ppm_carry = 0;
        self.dbg_invpc_path = 0;
        self.dbg_invpc_depth = 0;
        self.dbg_invpc_outer = 0xFF;
        self.dbg_tail_stack_mismatch = 0;
        self.dbg_tail_fp_mismatch = 0;
        self.dbg_exc_log.clear();
        self.dbg_svc_tramp = [0; 10];
        self.pend_snap = None;
        self.pend_pc = 0;
        self.pend_ipsr = 0;
        self.pend_valid = false;
        crate::system::set_cpu_context(true, false);
        crate::system::set_current_ipsr(0);
        // A reboot must not inherit a deferred fault from the old run.
        let _ = crate::system::take_mpu_fault();
        let _ = crate::system::take_align_fault();
        let _ = crate::system::take_bus_fault();
    }

    /// Current stack pointer (r13 always mirrors it).
    #[inline]
    pub fn sp(&self) -> u32 {
        self.regs.r[13]
    }

    /// Read the MSP (banked). In handler mode MSP == r13; in thread+MSP
    /// mode r13 == msp too. Only thread+PSP mode differs.
    pub fn read_msp(&self) -> u32 {
        if self.ipsr == 0 && self.regs.control & 2 != 0 {
            self.regs.msp
        } else {
            self.regs.r[13]
        }
    }
    /// Read the PSP (banked).
    pub fn read_psp(&self) -> u32 {
        if self.ipsr == 0 && self.regs.control & 2 != 0 {
            self.regs.r[13]
        } else {
            self.regs.psp
        }
    }
    /// Write the MSP (banked): updates r13 too when MSP is current.
    /// SP[1:0] dropped (DDI 0403E B1.4.1 RAZ/WI; rsemu MSR arm
    /// `set_msp(value & !3)`; the _NS alias arms already mask).
    pub fn write_msp(&mut self, v: u32) {
        let v = v & !3;
        self.regs.msp = v;
        if self.ipsr != 0 || self.regs.control & 2 == 0 {
            self.regs.r[13] = v;
        }
    }
    /// Write the PSP (banked): updates r13 too when PSP is current.
    /// This is the FreeRTOS task-switch primitive (`msr psp, rX` in the
    /// PendSV handler while in handler mode only updates the bank).
    /// SP[1:0] dropped as write_msp.
    pub fn write_psp(&mut self, v: u32) {
        let v = v & !3;
        self.regs.psp = v;
        if self.ipsr == 0 && self.regs.control & 2 != 0 {
            self.regs.r[13] = v;
        }
    }

    /// S4: change security state — exchange every banked register with
    /// the other state's copy (core bank here, SCB/MPU/SysTick via
    /// `Peripherals::tz_swap_banks`). Transcribed from rsemu-cpu-arm
    /// `State::switch_security` + `Sys::swap_bank` (MIT). No-op off-TZ.
    /// The outgoing SP is stashed into its bank first (handler mode
    /// r13==MSP; thread mode follows SPSEL) so the other state's stack
    /// pointers — and nested cross-state returns — stay exact.
    pub(crate) fn switch_security(&mut self, sys: &WasmSystem) {
        if !self.tz {
            return;
        }
        if self.ipsr != 0 || self.regs.control & 2 == 0 {
            self.regs.msp = self.regs.r[13];
        } else if self.regs.r[13] == self.regs.psp {
            // Thread-on-PSP live SP (the take_exception-prepared state
            // has r13==MSP with the frame on PSP — never stash over it).
            self.regs.psp = self.regs.r[13];
        }
        let live = CoreBank {
            msp: self.regs.msp,
            psp: self.regs.psp,
            msplim: self.regs.msplim,
            psplim: self.regs.psplim,
            control: self.regs.control & 3,
            primask: self.regs.primask != 0,
            basepri: self.regs.basepri,
            faultmask: self.regs.faultmask,
        };
        let other = std::mem::replace(&mut self.other, live);
        self.regs.msp = other.msp;
        self.regs.psp = other.psp;
        self.regs.msplim = other.msplim;
        self.regs.psplim = other.psplim;
        self.regs.control = (self.regs.control & !3) | other.control;
        self.regs.primask = other.primask as u32;
        self.regs.basepri = other.basepri;
        self.regs.faultmask = other.faultmask;
        sys.p.tz_swap_banks(sys);
        self.secure = !self.secure;
        crate::system::set_current_secure(self.secure);
        // Sync r13 to the now-live stack (rsemu `sync_stack`).
        self.regs.r[13] = if self.ipsr == 0 && self.regs.control & 2 != 0 {
            self.regs.psp
        } else {
            self.regs.msp
        };
    }

    /// S4: the security state an exception targets (rsemu
    /// `ExceptionTargetsSecure`). Banked exceptions (HardFault,
    /// MemManage, UsageFault, SVCall, PendSV, SysTick) target the state
    /// they were pended in — modeled as the CURRENT state (their S/NS
    /// pendings are not split in this tree; documented v1 limit).
    /// BusFault/NMI follow AIRCR.BFHFNMINS; SecureFault always Secure;
    /// external IRQs follow NVIC_ITNS.
    /// S5c: whether `irq`'s current-state instance is the Non-secure
    /// one (banked exceptions pend per state; everything else is
    /// absolute, so the flag reads false).
    pub(crate) fn inst_ns_of(&self, irq: i32) -> bool {
        self.tz
            && crate::peripherals::nvic::Nvic::is_banked_exc(irq)
            && !self.secure
    }

    /// S5c: target state of one specific instance (rsemu
    /// `targets_secure(e, secure)` for the instance's state): banked
    /// instances target their own state; BusFault/NMI follow
    /// BFHFNMINS (HardFault's Secure instance is the one exception
    /// with no BFHFNMINS re-route — rsemu `3 => !bfhfnmins || secure`);
    /// SecureFault always Secure; external IRQs follow NVIC_ITNS.
    pub(crate) fn exc_target_secure_inst(&self, sys: &WasmSystem, irq: i32, ns_inst: bool) -> bool {
        if !self.tz {
            return true;
        }
        match irq {
            -9 => true, // SecureFault
            -11 | -14 => !sys.p.tz_aircr_bit(sys, 13), // BFHFNMINS
            -13 => !ns_inst || !sys.p.tz_aircr_bit(sys, 13),
            -12 | -10 | -5 | -2 | -1 => !ns_inst,
            _ => !self.nvic_cell(sys).borrow().targets_ns(irq),
        }
    }

    /// S4 `SG`: in Secure/NSC memory, enter Secure state (from NS the
    /// return address loses its Thumb bit so the return transitions
    /// back, rsemu `secure_gateway`). In NS memory a NOP. ITSTATE is
    /// cleared on entry (silicon).
    pub(crate) fn secure_gateway(&mut self, sys: &WasmSystem, pc: u32) {
        let Some(attr) = sys.p.tz_attribution(pc) else {
            return;
        };
        if attr.ns {
            return;
        }
        if !self.secure {
            self.regs.r[14] &= !1;
            self.regs.control &= !8; // CONTROL.SFPA
            self.switch_security(sys);
        }
        self.it_n = 0;
        self.it_idx = 0;
    }

    /// S4 `BranchToNS` (rsemu): a Secure branch leaving the state when
    /// the target's Thumb bit is clear.
    fn branch_to_ns(&mut self, sys: &WasmSystem, target: u32) {
        self.regs.xpsr |= 0x0100_0000; // T bit
        if target & 1 == 0 {
            self.regs.control &= !8; // CONTROL.SFPA
            self.switch_security(sys);
        }
        self.regs.r[15] = target & !1;
    }

    /// S4 `BXNS`/`BLXNS` (rsemu `bxns`, MIT). Caller (thumb.rs) has
    /// established Secure state; returns false on the loud-halt shape
    /// (none today — kept for the NS-undefined gate in the decoder).
    pub(crate) fn bxns(
        &mut self,
        sys: &WasmSystem,
        mem: &mut FlatMemory,
        link: bool,
        target: u32,
        pc: u32,
    ) -> bool {
        if !link {
            if target | 1 == FNC_RETURN {
                return self.function_return(sys, mem, pc);
            }
            if self.ipsr != 0 && target >> 24 == 0xFF {
                return self.exception_return(sys, mem, target, pc);
            }
            self.branch_to_ns(sys, target);
            return true;
        }
        let next = (pc.wrapping_add(2)) | 1;
        if target & 1 == 0 {
            // Call out of Secure state: return address + the exception
            // number (and SFPA) on the Secure stack; FNC_RETURN in LR.
            let sp = self.regs.r[13].wrapping_sub(8);
            if self.sp_violates(sys, sp) {
                // rsemu check_sp_writeback derives STKOF; the shared
                // pend path keeps the fault exact (S1 shape).
                self.pend_stkof(sys, false);
                return self.fault.is_none();
            }
            let privileged = self.ipsr != 0 || self.regs.control & 1 == 0;
            let saved = (self.regs.xpsr & 0x1FF) | if self.regs.control & 8 != 0 { 1 << 20 } else { 0 };
            if privileged || true {
                // The push is a Secure-stack write; the caller runs in
                // Secure state here, so attribution always presents
                // Secure and the mem path answers normally.
                mem.write32(sp, next);
                mem.write32(sp.wrapping_add(4), saved);
            }
            self.regs.r[13] = sp;
            if self.ipsr == 0 && self.regs.control & 2 != 0 {
                self.regs.psp = sp;
            } else {
                self.regs.msp = sp;
            }
            self.regs.r[14] = FNC_RETURN;
            if self.ipsr != 0 {
                self.regs.xpsr = (self.regs.xpsr & !0x1FF) | 1;
            }
        } else {
            self.regs.r[14] = next;
        }
        self.branch_to_ns(sys, target);
        true
    }

    /// S4 `FunctionReturn` (rsemu): a branch to `FNC_RETURN` pops the
    /// pair `BLXNS` pushed off the Secure stack and re-enters Secure.
    pub(crate) fn function_return(
        &mut self,
        sys: &WasmSystem,
        mem: &mut FlatMemory,
        pc: u32,
    ) -> bool {
        if self.secure {
            Self::latch_invpc(sys);
            self.raise_sync(sys, mem, Self::usage_target(sys));
            return self.fault.is_none();
        }
        let psp = self.ipsr == 0 && self.other.control & 2 != 0;
        let frame = if psp { self.other.psp } else { self.other.msp };
        // Read as Secure (rsemu `in_state(true)`): the pair sits on the
        // Secure stack, which the NS-presented bus would refuse.
        let priv_save = crate::system::current_secure();
        crate::system::set_current_secure(true);
        let retpc = mem.read32(frame);
        let psr = mem.read32(frame.wrapping_add(4));
        crate::system::set_current_secure(priv_save);
        let ipsr_now = self.regs.xpsr & 0x1FF;
        let stacked = psr & 0x1FF;
        if !((ipsr_now == 0 && stacked == 0) || (ipsr_now == 1 && stacked != 0)) {
            Self::latch_invpc(sys);
            let _ = pc;
            self.switch_security(sys);
            self.raise_sync(sys, mem, Self::usage_target(sys));
            return self.fault.is_none();
        }
        self.switch_security(sys);
        // Live bank is now Secure: advance its SP past the consumed pair.
        let newsp = frame.wrapping_add(8);
        if psp {
            self.regs.psp = newsp;
        } else {
            self.regs.msp = newsp;
        }
        if self.ipsr == 0 {
            self.regs.r[13] = if self.regs.control & 2 != 0 { self.regs.psp } else { self.regs.msp };
        }
        self.it_n = 0;
        self.it_idx = 0;
        self.regs.xpsr = (self.regs.xpsr & !(0x1FF | 0x0700_FC00 | 0x0100_0000))
            | stacked
            | if retpc & 1 != 0 { 0x0100_0000 } else { 0 };
        self.regs.control = (self.regs.control & !8) | if psr & (1 << 20) != 0 { 8 } else { 0 };
        self.regs.r[15] = retpc & !1;
        let _ = pc;
        true
    }

    /// This core's NVIC cell (phase 2): CPU1 -> `nvic`, CPU2 -> `nvic2`.
    /// Every delivery-path NVIC touch in this file (and the one
    /// SEVONPEND probe in thumb.rs) goes through here so selection is
    /// keyed on the Cpu object, never on the slice bracket.
    pub(crate) fn nvic_cell<'a>(&self, sys: &'a WasmSystem) -> &'a std::cell::RefCell<crate::peripherals::nvic::Nvic> {
        if self.core_id == 1 { &sys.p.nvic2 } else { &sys.p.nvic }
    }

    /// Programmed priority of an exception (lower number = more urgent).
    /// Fixed -2/-1 for NMI/HardFault; SHPR bytes for system handlers;
    /// NVIC IPR bytes for external IRQs. Raw bytes throughout: firmware
    /// writes its shifted values to both IPR and BASEPRI, so raw compare
    /// orders identically to silicon's top-bits compare.
    /// S5c: priority of one instance (rsemu `priority_for(e, secure)`):
    /// banked exceptions read their instance's SHPR byte (Secure from
    /// the SCB words, Non-secure from the NVIC cell's `ns_priority`),
    /// BusFault/DebugMon read the shared byte, and AIRCR.PRIS applies
    /// to Non-secure-targeted programmable priorities. Fixed negatives
    /// pass through, except HardFault under BFHFNMINS: the Secure
    /// instance sits at -3, the Non-secure at -1 (rsemu).
    fn exc_priority_inst(&self, sys: &WasmSystem, irq: i32, ns_inst: bool) -> i32 {
        let raw = match irq {
            -14 => -2, // NMI
            -13 => {
                // HardFault: Secure -1 (or -3 with BFHFNMINS), NS -1.
                if !ns_inst && self.tz && sys.p.tz_aircr_bit(sys, 13) { -3 } else { -1 }
            }
            -12 | -11 | -10 | -9 | -5 | -4 | -2 | -1 => {
                // -9 SecureFault joins here (S6 class 9): its priority is
                // the programmable SHPR1 PRI_7 byte (rsemu `priority_for`
                // falls through to `priority[7]`, default 0), NOT a fixed
                // -1. A fixed -1 made every SecureFault preempt the
                // priority-0 SVC handler in rand053, where rsemu
                // escalates INVEP to HardFault (0 >= 0). SecureFault is
                // never banked, so ns_inst is always false for it.
                sys.p.sys_priority_byte(sys, (irq + 16) as u32, ns_inst) as i32
            }
            _ if irq >= 0 => self.nvic_cell(sys).borrow().ext_priority(irq) as i32,
            _ => 0, // reserved system slots (-3,-6..-8): never generated
        };
        // S4 AIRCR.PRIS (rsemu `ExceptionPriority`): a Non-secure-targeted
        // programmable priority p becomes (p >> 1) + 0x80. Fixed negatives
        // (and SecureFault's) pass through.
        if self.tz && raw >= 0 && !self.exc_target_secure_inst(sys, irq, ns_inst) && sys.p.tz_aircr_bit(sys, 14) {
            ((raw as u32) >> 1) as i32 + 0x80
        } else {
            raw
        }
    }

    /// AIRCR.PRIGROUP split point (0-7): subpriority occupies the low
    /// PRIGROUP+1 bits, group (preemption) priority the rest. Reset 0
    /// (7 group + 1 sub); FreeRTOS writes 7 (all subpriority within the
    /// implemented bits, so nothing preempts and BASEPRI masks uniformly).
    fn aircr_prigroup(sys: &WasmSystem) -> u32 {
        (sys.p.read(sys, 0xE000ED0C, 4) >> 8) & 7
    }

    /// Group (preemption) priority: raw byte shifted past the subpriority
    /// field. Fixed negatives pass through (NMI/HardFault have no split).
    /// Only the group decides preemption and BASEPRI masking (silicon
    /// rule); the subpriority only tie-breaks simultaneously-pending
    /// exceptions of the same group.
    fn exc_group(&self, sys: &WasmSystem, irq: i32) -> i32 {
        self.exc_group_inst(sys, irq, self.inst_ns_of(irq))
    }

    fn exc_group_inst(&self, sys: &WasmSystem, irq: i32, ns_inst: bool) -> i32 {
        let raw = self.exc_priority_inst(sys, irq, ns_inst);
        if raw < 0 {
            raw
        } else {
            (raw as u32 >> (Self::aircr_prigroup(sys) + 1)) as i32
        }
    }

    /// Subpriority (tie-break within a group): the low PRIGROUP+1 bits.
    fn exc_sub_inst(&self, sys: &WasmSystem, irq: i32, ns_inst: bool) -> u32 {
        let raw = self.exc_priority_inst(sys, irq, ns_inst);
        if raw < 0 {
            return 0;
        }
        let bits = Self::aircr_prigroup(sys) + 1;
        if bits >= 8 {
            raw as u32
        } else {
            (raw as u32) & ((1 << bits) - 1)
        }
    }

    /// BASEPRI compared in group space (same split as priorities: firmware
    /// writes shifted values to both, so group-vs-group matches silicon's
    /// masked-set exactly under the CMSIS convention).
    fn basepri_group(&self, sys: &WasmSystem) -> i32 {
        (self.regs.basepri as u32 >> (Self::aircr_prigroup(sys) + 1)) as i32
    }

    /// Execution priority: the innermost active handler's group, or 256
    /// (idle, lower than any programmable 0..255) in thread mode.
    fn execution_priority(&self, sys: &WasmSystem) -> i32 {
        match self.exc_stack.last() {
            // S5c: the active handler's own instance priority (a Secure
            // SysTick handler preempted by an NS PendSV compares the NS
            // instance's group, not the live state's).
            Some(e) => self.exc_group_inst(sys, e.irq,
                self.tz && crate::peripherals::nvic::Nvic::is_banked_exc(e.irq) && !e.to_secure),
            None => 256,
        }
    }

    /// Whether an exception is masked right now (PRIMASK/FAULTMASK/BASEPRI).
    /// NMI is never masked; HardFault (-1) is only stopped by FAULTMASK.
    fn exception_masked(&self, sys: &WasmSystem, irq: i32) -> bool {
        self.exception_masked_inst(sys, irq, self.inst_ns_of(irq))
    }

    fn exception_masked_inst(&self, sys: &WasmSystem, irq: i32, ns_inst: bool) -> bool {
        if irq == -14 {
            return false;
        }
        // ARMv6-M strict: only PRIMASK exists. FAULTMASK/BASEPRI are
        // inert (the decoder gates every write to them), and the fixed
        // -1/-2 handlers keep the v7 grouping below (HardFault is not
        // PRIMASK-maskable).
        if self.m0_strict {
            return self.exc_group_inst(sys, irq, ns_inst) >= 0 && self.regs.primask != 0;
        }
        if self.regs.faultmask {
            return true;
        }
        let group = self.exc_group_inst(sys, irq, ns_inst);
        if group < 0 {
            return false;
        }
        if self.regs.primask != 0 {
            return true;
        }
        if self.regs.basepri != 0 && group >= self.basepri_group(sys) {
            return true;
        }
        false
    }

    /// Best pending exception: enabled, unmasked, and urgent enough to
    /// preempt current execution. Group asc, then subpriority asc, then
    /// exception number asc (silicon order). Late arrival needs no special
    /// case: selection runs at every instruction boundary, so the most
    /// urgent pending exception always wins before any handler's first
    /// instruction.
    fn select_pending(&self, sys: &WasmSystem) -> Option<i32> {
        self.select_pending_inst(sys).map(|(irq, _)| irq)
    }

    /// S5c: instance-aware selection (rsemu `candidate`, MIT): every
    /// pending instance — Secure instances + external IRQs from the
    /// absolute bitmap, Non-secure banked instances from `ns_pending`
    /// — competes by (group, sub, exception number, Secure first).
    /// Returns (irq, ns_instance). Enabled gate per rsemu
    /// `enabled_for`: the NS HardFault exists only under BFHFNMINS,
    /// MemManage/UsageFault need their instance's SHCSR enable.
    /// Would SysTick deliver if it became due RIGHT NOW (armed +
    /// TICKINT + unmasked + priority beats current execution)?
    /// The TB driver's in-module latch check seeds this snapshot at
    /// block entry (masks/priority change only at block exits —
    /// MSR/CPS/exception insns stop blocks), so the snapshot stays
    /// valid for the whole translated run.
    pub(crate) fn systick_deliverable_now(&self, sys: &WasmSystem) -> bool {
        let (armed, tickint) = {
            let n = self.nvic_cell(sys).borrow();
            (n.systick_period.is_some(), n.systick_tickint)
        };
        if !armed || !tickint {
            return false;
        }
        const SYSTICK_IRQ: i32 = -1;
        if self.exception_masked(sys, SYSTICK_IRQ) {
            return false;
        }
        let group = self.exc_group_inst(sys, SYSTICK_IRQ, self.inst_ns_of(SYSTICK_IRQ));
        if group < 0 {
            return false;
        }
        self.execution_priority(sys) > group
    }

    /// Generalized latch snapshot (§332): would the earliest-due
    /// periodic source (SysTick/TIM argmin) deliver if it pended right
    /// now? Masking/priority snapshot at block entry (valid whole-run:
    /// MSR/CPS/exception insns stop blocks).
    pub(crate) fn due_deliverable_now(&self, sys: &WasmSystem) -> bool {
        let (_d, mask) = sys.next_due_delta();
        if mask & 1 != 0 && self.systick_deliverable_now(sys) {
            return true;
        }
        if mask & 2 != 0 {
            let exec = self.execution_priority(sys);
            for slot in &sys.p.peripherals {
                let mut b = slot.peripheral.borrow_mut();
                let Some(t) = b.as_any_mut().downcast_mut::<crate::peripherals::tim::Timer>() else { continue };
                if !t.any_irq_armed() { continue; }
                let irq = t.irq_num();
                if irq < 0 { continue; }
                if !self.nvic_cell(sys).borrow().is_enabled(irq) { continue; }
                if self.exception_masked_inst(sys, irq, false) { continue; }
                let g = self.exc_group_inst(sys, irq, false);
                if g >= 0 && g < exec { return true; }
            }
        }
        false
    }

    fn select_pending_inst(&self, sys: &WasmSystem) -> Option<(i32, bool)> {
        let exec_prio = self.execution_priority(sys);
        let mut best: Option<(i32, u32, i32, bool)> = None; // (group, sub, irq, ns)
        let consider = |irq: i32, ns_inst: bool, best: &mut Option<(i32, u32, i32, bool)>| {
            // Enabled gate.
            let enabled = if irq >= 0 {
                self.nvic_cell(sys).borrow().is_enabled(irq)
            } else if self.tz {
                match irq {
                    -13 if ns_inst => sys.p.tz_aircr_bit(sys, 13), // BFHFNMINS
                    -12 => sys.p.shcsr_enable_inst(16, ns_inst),
                    -10 => sys.p.shcsr_enable_inst(18, ns_inst),
                    _ => true,
                }
            } else {
                true
            };
            if !enabled {
                return;
            }
            if self.exception_masked_inst(sys, irq, ns_inst) {
                return;
            }
            let group = self.exc_group_inst(sys, irq, ns_inst);
            if group >= exec_prio {
                return;
            }
            let sub = self.exc_sub_inst(sys, irq, ns_inst);
            let better = match *best {
                None => true,
                Some((bg, bs, bi, bn)) => (group, sub, irq, ns_inst) < (bg, bs, bi, bn),
            };
            if better {
                *best = Some((group, sub, irq, ns_inst));
            }
        };
        let bits = self.nvic_cell(sys).borrow().pending_bits();
        for half in 0..bits.len() {
            let mut b = bits[half];
            while b != 0 {
                let bit = half as i32 * 128 + b.trailing_zeros() as i32;
                b &= !(1u128 << b.trailing_zeros());
                consider(bit - 16, false, &mut best);
            }
        }
        if self.tz {
            let mut nsb = self.nvic_cell(sys).borrow().ns_pending_bits();
            while nsb != 0 {
                let exc = nsb.trailing_zeros() as i32;
                nsb &= !(1u32 << exc);
                consider(exc - 16, true, &mut best);
            }
        }
        best.map(|(_, _, irq, ns)| (irq, ns))
    }

    /// Non-consuming delivery predicate: an exception is enabled, unmasked
    /// and preempting right now, i.e. the run loop would take it after the
    /// next instruction. The TB driver calls this between translated runs
    /// (which never touch the NVIC), so interrupt-driven firmware keeps
    /// exact delivery with translated blocks enabled. Raw NVIC pending is
    /// NOT the right test: a disabled or masked IRQ would make a naive
    /// driver loop step one instruction per submission.
    /// Diagnostic: live exception nesting depth (exc_stack len).
    pub fn exc_depth(&self) -> usize { self.exc_stack.len() }
    /// Diagnostic: current IPSR exception number (0 = thread).
    pub fn ipsr_val(&self) -> u32 { self.ipsr }
    /// Diagnostic: packed last-INVPC record (path | depth<<8 | outer<<16,
    /// outer = irq+16, 0xFF = none). See the `dbg_invpc_*` fields.
    pub fn invpc_diag(&self) -> u32 {
        self.dbg_invpc_path | (self.dbg_invpc_depth << 8) | (self.dbg_invpc_outer << 16)
    }
    /// Diagnostic: live IT-block state (n/idx/cond/mask).
    pub fn it_n(&self) -> u8 { self.it_n }
    pub fn it_idx(&self) -> u8 { self.it_idx }
    pub fn it_cond(&self) -> u8 { self.it_cond }
    pub fn it_mask(&self) -> u8 { self.it_mask }
    /// Diagnostic: tail-chain frame mismatches (stack low 16, FP high 16).
    pub fn tail_diag(&self) -> u32 {
        (self.dbg_tail_stack_mismatch.min(0xFFFF))
            | (self.dbg_tail_fp_mismatch.min(0xFFFF) << 16)
    }
    fn exc_log(&mut self, kind: u32, irq: i32) {
        let e = (kind << 16) | (((irq + 16) as u32 & 0xFF) << 8) | (self.exc_stack.len() as u32 & 0xFF);
        self.exc_log_raw(e);
    }
    fn exc_log_raw(&mut self, e: u32) {
        self.dbg_exc_log.push(e);
        if self.dbg_exc_log.len() > 64 {
            self.dbg_exc_log.remove(0);
        }
    }
    fn note_invpc(&mut self, path: u32, depth: u32, outer: Option<i32>) {
        self.dbg_invpc_path = path;
        self.dbg_invpc_depth = depth;
        self.dbg_invpc_outer = outer.map(|i| (i + 16) as u32).unwrap_or(0xFF);
    }

    pub fn pending_ready(&self, sys: &WasmSystem) -> bool {
        self.select_pending(sys).is_some()
    }

    /// Raise a synchronous exception (SVC insn, MPU fault, UsageFault):
    /// take it when its priority permits activation, else escalate to
    /// HardFault (a synchronous fault cannot wait — silicon escalates; the
    /// model's one-instruction deferral of data faults does not change
    /// that). A blocked HardFault is lockup: loud halt. With delivery off
    /// everything halts loudly (polling firmware never raises).
    /// `pub(crate)` for the thumb decoder's SVC/NOCP arms.
    pub(crate) fn raise_sync(&mut self, sys: &WasmSystem, mem: &mut FlatMemory, irq: i32) {
        if !self.deliver_irqs {
            self.fault = Some(CpuFault { pc: self.regs.r[15] & !1, op1: 0xDEAD, op2: 0, len: 2 });
            return;
        }
        // External synchronous raises must be enabled; else pend and wait.
        if irq >= 0 && !self.nvic_cell(sys).borrow().is_enabled(irq) {
            self.nvic_cell(sys).borrow_mut().set_intr_pending(irq);
            return;
        }
        // S5c: a synchronous raise belongs to the CURRENT state's
        // instance (the faulting/SVC context); SecureFault's
        // escalation switches to Secure before re-raising, so this
        // stays exact there too.
        let ns_inst = self.inst_ns_of(irq);
        let blocked =
            self.exception_masked_inst(sys, irq, ns_inst) || self.exc_group_inst(sys, irq, ns_inst) >= self.execution_priority(sys);
        if blocked {
            if irq == -13 || irq == -14 {
                // Even HardFault is blocked (FAULTMASK): silicon lockup.
                self.fault = Some(CpuFault { pc: self.regs.r[15] & !1, op1: 0xDEAD, op2: 0, len: 2 });
                return;
            }
            self.raise_sync(sys, mem, -13);
            return;
        }
        self.nvic_cell(sys).borrow_mut().take_pending_inst(irq, ns_inst);
        self.take_exception_inst(sys, mem, irq, ns_inst);
    }

    /// S4: raise a SecureFault (exception 7, irq -9; rsemu
    /// `secure_fault`): latch SFSR/SFAR, then take it to Secure state
    /// when SHCSR.SECUREFAULTENA (bit 19) permits, else escalate to the
    /// Secure HardFault. With delivery off this is a loud halt, like
    /// raise_sync. `pub(crate)` for the decoder's SG/BXNS/fetch arms.
    pub(crate) fn raise_secure(
        &mut self,
        sys: &WasmSystem,
        mem: &mut FlatMemory,
        bits: u32,
        addr: Option<u32>,
    ) {
        let _ = crate::system::take_secure_fault();
        let latched = bits | if addr.is_some() { 1 << 6 } else { 0 };
        sys.p.latch_secure_status(latched, addr);
        if !self.deliver_irqs {
            self.fault = Some(CpuFault { pc: self.regs.r[15] & !1, op1: 0xDEAD, op2: 0, len: 2 });
            return;
        }
        // S5c: SECUREFAULTENA lives in the Secure SHCSR word — an MMIO
        // read from NS state would consult the NS instance word (the
        // per-instance view), so read the Secure instance directly.
        let enabled = sys.p.shcsr_enable_inst(19, false);
        let blocked = self.exception_masked(sys, -9)
            || self.exc_group(sys, -9) >= self.execution_priority(sys);
        if enabled && !blocked {
            self.nvic_cell(sys).borrow_mut().take_pending_irq(-9);
            self.take_exception(sys, mem, -9);
            return;
        }
        // Escalation: the Secure HardFault (rsemu `resolve`: a
        // disabled/blocked SecureFault escalates to Secure state).
        // Do NOT pre-switch (the old code did, landing the frame on the
        // Secure stack): entry pushes on the CURRENT stack and
        // `taken` switches after stacking (take_exception_inst's
        // cross-state finish), so take the Secure instance explicitly
        // and let that machinery order it (S6 class 9: frame on the
        // interrupted NS stack, handler SP = Secure MSP).
        if self.exception_masked_inst(sys, -13, false) {
            // Even the Secure HardFault is blocked (FAULTMASK): lockup.
            self.fault = Some(CpuFault { pc: self.regs.r[15] & !1, op1: 0xDEAD, op2: 0, len: 2 });
            return;
        }
        self.nvic_cell(sys).borrow_mut().take_pending_inst(-13, false);
        self.take_exception_inst(sys, mem, -13, false);
    }

    /// WFI/WFE sleep-entry rule for the thumb decoder (`pub(crate)`): sleep
    /// unless an exception could be taken right now. Wake is deliberately
    /// eager (any pending, via the driver's has_pending check): silicon
    /// wakes WFI on pending-enabled interrupts even when masked, then
    /// continues past the WFI without entering them.
    pub(crate) fn select_pending_for_sleep(&self, sys: &WasmSystem) -> bool {
        self.select_pending(sys).is_none()
    }

    /// Take an exception: stack the context, load the handler from the
    /// vector table (via VTOR), set EXC_RETURN. Works for system exceptions
    /// (negative irq) and external IRQs, thread or nested (an IRQ taken in
    /// handler mode runs on MSP and returns via F1 to the outer handler).
    pub fn take_exception(&mut self, sys: &WasmSystem, mem: &mut FlatMemory, irq: i32) {
        let ns_inst = self.inst_ns_of(irq);
        self.take_exception_inst(sys, mem, irq, ns_inst);
    }

    /// S5c: take one specific instance (selection/raise_sync resolved
    /// it; banked instances target their own state).
    pub fn take_exception_inst(&mut self, sys: &WasmSystem, mem: &mut FlatMemory, irq: i32, ns_inst: bool) {
        // Diag: interrupted PC high byte (kind5) + outer IPSR (kind6), so a
        // probe can tell exactly where a nested take landed (PX4 fmuv3:
        // SDIO preempting SysTick's common handler in its save window).
        self.exc_log(5, ((self.regs.r[15] >> 8) & 0xFF) as i32 - 16);
        self.exc_log_raw((6 << 16) | (((self.ipsr & 0xFF) as u32) << 8) | (self.exc_stack.len() as u32 & 0xFF));
        let vector = (16 + irq) as u32;
        // S4: target security state + callee-saved shield. The frame
        // stacks in the CURRENT state; a cross-state take switches after
        // stacking (rsemu PushStack -> taken). A Secure context taken
        // to a Non-secure handler gets the callee frame below it.
        let tz_on = self.tz && self.v8m;
        let from_secure = self.secure;
        let to_secure = if tz_on { self.exc_target_secure_inst(sys, irq, ns_inst) } else { from_secure };
        let callee_push = tz_on && from_secure && !to_secure;
        // Bank the thread stack, then run the handler on MSP. The frame
        // goes onto the CURRENT stack (PSP if thread+PSP, else MSP) — this
        // is what makes FreeRTOS task stacks work.
        let was_psp = self.ipsr == 0 && self.regs.control & 2 != 0;
        if was_psp {
            self.regs.psp = self.regs.r[13];
        } else if self.ipsr == 0 {
            self.regs.msp = self.regs.r[13];
        }
        let mut sp = self.regs.r[13];
        // Lazy FP stacking decision (model read, no mem writes yet):
        // CONTROL.FPCA (thread uses the FPU) + FPCCR.ASPEN select the
        // 26-word extended frame; otherwise the classic 8-word frame.
        let fpccr0 = sys.p.read(sys, 0xE000EF34, 4);
        let fp_ext = self.regs.control & 4 != 0 && fpccr0 & (1 << 31) != 0;
        // S5c VLSTM (rsemu tz_entry, MIT): in Secure state with
        // FPCCR.TS set, the extended frame grows by S16-S31 (168
        // bytes total: S16-S31 at +104, FPSCR stays at +96).
        let fp_ts = fp_ext && tz_on && from_secure && fpccr0 & (1 << 26) != 0;
        let fp_size: u32 = if !fp_ext { 0 } else if fp_ts { 168 } else { 104 };
        // ARM frame layout (low->high): R0-R3, R12, LR, PC, xPSR (+0..28),
        // then (extended only) S0-S15 (+32..92), FPSCR (+96), RESERVED.
        sp = sp.wrapping_sub(if fp_ext { fp_size } else { 32 });
        // STKALIGN (CCR bit 9, silicon reset 1): 8-byte-align the frame,
        // padding one word below it and flagging xPSR bit 9 (the return
        // path skips the pad from the stacked xPSR).
        let mut pad = 0u32;
        if sys.p.read(sys, 0xE000ED14, 4) & (1 << 9) != 0 && sp & 4 != 0 {
            sp = sp.wrapping_sub(4);
            pad = 4;
        }
        // S4 callee-saved block sits below the basic frame (its base is
        // the SP every bank sync below must publish for the return).
        if callee_push {
            sp = sp.wrapping_sub(0x28);
        }
        let basic = if callee_push { sp.wrapping_add(0x28) } else { sp };
        // ARMv8-M stack-limit entry rule (DDI 0553 PushStack): a frame
        // crossing the current stack's limit is written only down to the
        // limit, SP stops at the limit, and STKOF pends as a derived
        // exception after entry completes (rsemu v8m model). The limit
        // consulted is the stack the frame goes onto (PSP for a
        // thread-on-PSP entry, else MSP).
        let stkof_floor: Option<u32> = if self.v8m && self.sp_violates(sys, sp) {
            Some(if was_psp { self.regs.psplim } else { self.regs.msplim })
        } else {
            None
        };
        // Stacking is privileged even when the thread is unprivileged
        // (silicon rule), so publish handler context BEFORE the
        // pre-validation: the frame check must use handler privilege.
        crate::system::set_cpu_context(true, irq == -13 || irq == -14);
        // Pre-validate the whole frame when the MPU is on: a stacking
        // write into denied memory latches MSTKERR (no MMFAR) and halts
        // loudly BEFORE anything is pushed or written (delivery is
        // impossible — the stack needed to take an exception is itself
        // broken, unrecoverable by construction).
        let frame_total = (if fp_ext { fp_size } else { 32 }) + pad + if callee_push { 0x28 } else { 0 };
        let check_addr = stkof_floor.unwrap_or(sp);
        if crate::system::is_mpu_enabled()
            && sys.p.mpu_check(check_addr, sp.wrapping_add(frame_total).wrapping_sub(check_addr), true, false).is_some()
        {
            crate::system::latch_memmanage_fault(sys, 1 << 4, None);
            self.fault = Some(CpuFault { pc: self.regs.r[15] & !1, op1: 0xDEAD, op2: 0, len: 2 });
            return;
        }
        // Frame base sits above the pad word (all store offsets below are
        // from here; r13/MSP keep the post-pad SP so the return advance
        // covers frame+pad together).
        // Save IT state; the handler starts with a clean ITSTATE. (The
        // stacked xPSR also carries ITSTATE bits — sync keeps live xPSR
        // encoded; the return restores from the FRAME, silicon-style.)
        self.it_stack.push(SavedIt {
            cond: self.it_cond,
            mask: self.it_mask,
            n: self.it_n,
            idx: self.it_idx,
        });
        self.it_n = 0;
        self.it_idx = 0;
        // NOTE: live xPSR IT bits are cleared by sync AFTER the stacking
        // writes below (the stacked xPSR must carry the interrupted
        // ITSTATE, read from regs.xpsr at the wr() for basic+28).
        let nested = self.ipsr != 0;
        self.exc_stack.push(ExcEntry { irq, to_psp: was_psp, fp_size: fp_size as u8, to_secure });
        self.exc_log(1, irq);
        // Save the lazy-FP state for nesting (an inner reserve clobbers the
        // model's LSPACT/FPCAR; the pop on return restores the outer frame).
        let prev_fpccr = sys.p.read(sys, 0xE000EF34, 4);
        self.fp_stack.push(SavedFp {
            lspact: prev_fpccr & 1 != 0,
            fpcar: sys.p.read(sys, 0xE000EF38, 4),
            vpr: self.regs.vpr,
        });
        // Stack-limit clamped writes: with an STKOF floor, words below
        // the limit are not written at all (see stkof_floor above).
        let wr = |mem: &mut FlatMemory, at: u32, v: u32| {
            if stkof_floor.map_or(true, |f| at >= f) {
                mem.write32(at, v);
            }
        };
        if callee_push {
            // PushCalleeStack (rsemu, MIT): signature + R4-R11 below the
            // basic frame. Bit 0 = EXC_RETURN.FType (our FPU part).
            let sig = (INTEGRITY_SIGNATURE & !1) | if fp_ext { 0 } else { 1 };
            wr(mem, sp, sig);
            for k in 0..8u32 {
                wr(mem, sp.wrapping_add(8 + 4 * k), self.regs.r[4 + k as usize]);
            }
        }
        wr(mem, basic, self.regs.r[0]);
        wr(mem, basic.wrapping_add(4), self.regs.r[1]);
        wr(mem, basic.wrapping_add(8), self.regs.r[2]);
        wr(mem, basic.wrapping_add(12), self.regs.r[3]);
        wr(mem, basic.wrapping_add(16), self.regs.r[12]);
        wr(mem, basic.wrapping_add(20), self.regs.r[14]);
        // Stacked PC is EVEN on silicon (bit0=0; Thumb state is xPSR.T).
        // Our r15 keeps the internal |1 convention — mask it here or
        // guests reading stackedPC-2 (TF-M SPM SVC integrity check)
        // see the opcode byte instead of the SVC imm8.
        wr(mem, basic.wrapping_add(24), self.regs.r[15] & !1);
        // Stacked xPSR is the LIVE xPSR (R0 landed lowest, xPSR
        // highest), plus the ALIGN pad flag (bit 9) when STKALIGN
        // padded above. Live T is 1 on every entry except INVSTATE
        // (thumb.rs invstate_fault clears it before raising so the
        // stacked T=0 silicon shows) — do not force it back here.
        // The IPSR field is the INTERRUPTED context's exception number
        // (thread = 0), NOT the incoming exception's and NOT whatever
        // stale bits regs.xpsr happens to hold (nothing maintains
        // [8:0] there; self.ipsr is the live register). PushStack
        // stacks the preempted context whole, then ExceptionTaken
        // installs the new IPSR (DDI 0403E.b B1.5.6; rsemu exec.rs
        // entry strips EXCEPTION then ORs the live value back,
        // tz.rs tz_entry preserves it in retpsr). S6 class 11/a15:
        // a return-fault entry from a handler must stack that
        // handler's number (11), and a nested preemption the outer
        // handler's — regs.xpsr's frozen 0 was wrong for both.
        let xpsr = (self.regs.xpsr & !0x1FF) | (self.ipsr & 0x1FF)
            | if pad != 0 { 0x200 } else { 0 };
        wr(mem, basic.wrapping_add(28), xpsr);
        thumb::sync_it_xpsr(self); // handler starts with ITSTATE=0 in live xPSR
        // Handler mode always runs on MSP: see the SP selection at the
        // bank assignment below (PSP-thread entries reload r13 from the
        // MSP bank; nested/MSP entries continue on the MSP frame).
        // LR = EXC_RETURN for where this handler returns to: a nested take
        // (preemption) returns via F1 to the outer handler; a thread take
        // selects the thread stack it came from. FType bit follows the
        // reserved frame size.
        self.regs.r[14] = if tz_on {
            encode_exc_return_tz(nested, was_psp, fp_ext, from_secure, to_secure)
        } else if self.v8m {
            encode_exc_return_v8(nested, was_psp, fp_ext, self.secure_only)
        } else {
            match (nested, was_psp, fp_ext) {
                (true, _, false) => EXC_RETURN_HANDLER,
                (true, _, true) => EXC_RETURN_HANDLER_FP,
                (false, false, false) => EXC_RETURN_MSP,
                (false, true, false) => EXC_RETURN_PSP,
                (false, false, true) => EXC_RETURN_MSP_FP,
                (false, true, true) => EXC_RETURN_PSP_FP,
            }
        };
        // ExceptionTaken clears CONTROL.SPSEL (DDI 0403E.b B1.5.6; rsemu
        // exception_entry): the handler runs on MSP whatever the thread
        // used, and EXC_RETURN is what puts the selection back on return.
        self.regs.control &= !2;
        // FAULTMASK clears on every exception entry except NMI (silicon:
        // a fault handler must be able to fault again, or nothing would
        // ever escalate twice).
        if irq != -14 {
            self.regs.faultmask = false;
        }
        // Handler SP selection (silicon): the frame went onto the CURRENT
        // stack, but the handler itself always runs on MSP. A thread-on-PSP
        // entry frames on PSP (PSP bank = frame base, so a later `mrs psp`
        // PendSV/epilogue save points at the frame) while r13 becomes the
        // MSP BANK (main stack, unchanged) — not the frame address. Any
        // other entry (thread-on-MSP, nested) frames on MSP and the
        // handler continues below the frame there. Running a PSP-entry
        // handler on the PSP frame stack merges handler pushes into the
        // thread stack below the frame, exactly where ChibiOS's epilogue
        // crafts its fake frame (frame-104..frame): the epilogue's
        // push{r4,lr} slot at frame-8 is then overwritten by the crafted
        // FPSCR store at [crafted+96], corrupting the saved r4 across
        // the switch (ArduPilot lane: delayEt `ldr r3,[r4,#0]` with
        // r4=0 BusFault; chunk200 variant: wild SP into __port_switch).
        if was_psp {
            self.regs.psp = stkof_floor.unwrap_or(sp);
            self.regs.r[13] = self.regs.msp;
        } else {
            self.regs.r[13] = stkof_floor.unwrap_or(sp);
            self.regs.msp = stkof_floor.unwrap_or(sp);
        }
        // Lazy FP stacking (VFPv4-SP): with CONTROL.FPCA (thread uses the
        // FPU) and FPCCR.ASPEN, reserve the 26-word extended frame now.
        // Lazy (LSPEN=1, the reset state): write FPSCR at frame offset 96
        // only, point FPCAR at the S0 slot (offset 32), set LSPACT — S0-S15
        // land on the first handler FPU use (see the thumb.rs FPU hook).
        // Eager (LSPEN=0): stack S0-S15 + FPSCR immediately, LSPACT stays 0.
        // Without FPCA/ASPEN the 8-word integer frame above is the whole
        // story (all pre-FPU firmware, incl. FreeRTOS, is unaffected).
        // (sp already spans the full frame, so the bank sync above and the
        // fp_stack nesting push both cover it as-is.)
        if fp_ext {
            if fpccr0 & (1 << 30) != 0 {
                wr(mem, basic.wrapping_add(96), self.regs.fpscr);
                sys.p.write(sys, 0xE000EF38, 4, basic.wrapping_add(32));
                sys.p.write(sys, 0xE000EF34, 4, fpccr0 | 1);
            } else {
                for i in 0..16 {
                    wr(mem, basic.wrapping_add(32 + 4 * i as u32), self.regs.s[i]);
                }
                wr(mem, basic.wrapping_add(96), self.regs.fpscr);
                if fp_ts {
                    // S5c VLSTM eager half (rsemu push_fp): S16-S31 at
                    // +104, then the live FP file clears (Secure state
                    // does not outlive the push).
                    for i in 16..32 {
                        wr(mem, basic.wrapping_add(104 + 4 * (i as u32 - 16)), self.regs.s[i]);
                    }
                    for i in 0..32 {
                        self.regs.s[i] = 0;
                    }
                    self.regs.fpscr = 0;
                }
            }
        }
        // S4 taken() cross-state finish: shield the Secure context from
        // an NS handler (zeroed registers), swap banks, and run the
        // handler on the TARGET state's MSP (VTOR load below then reads
        // the target bank — the swap makes it live).
        if tz_on && to_secure != from_secure {
            if !to_secure && from_secure {
                for r in 0..13 {
                    self.regs.r[r] = 0;
                }
                self.regs.xpsr &= 0x0100_01FF;
            }
            self.switch_security(sys);
            self.regs.control &= !(2 | 4 | 8); // SPSEL|FPCA|SFPA
            self.regs.r[13] = self.regs.msp;
        }
        self.ipsr = vector;
        // Exception entry sets the local event register (a WFE after this
        // ISR must observe the event and skip sleep).
        self.event_register = true;
        crate::system::set_current_ipsr(vector);
        Self::set_shcsr_active_inst(sys, irq, ns_inst);
        // Activation clears a stored ICSR SET-pending bit (the model
        // pending bit cleared at take time; without this ICSR reads stale).
        if irq == -2 {
            sys.p.write(sys, 0xE000ED04, 4, 1 << 27); // PENDSVCLR
        } else if irq == -1 {
            sys.p.write(sys, 0xE000ED04, 4, 1 << 25); // SYSTICKCLR
        }
        // (CPU privilege context was already published as handler-privileged
        // before the stacking pre-validation above.)
        self.nvic_cell(sys).borrow_mut().set_in_interrupt(true);
        // Load handler PC through VTOR (model SCB, default 0x08000000).
        let vtor = sys.p.read(sys, 0xE000ED08, 4);
        let handler = mem.fetch32(vtor.wrapping_add(vector * 4));
        self.regs.r[15] = handler | 1;
        sys.p.dwt_count_exc(sys);
        // Entry STKOF pends only once entry is complete; ordinary
        // priority arbitration then decides whether it preempts the
        // handler just entered (DDI 0553 PushStack).
        if stkof_floor.is_some() {
            // S5c: the derived fault belongs to the interrupted
            // context's instance (the state live now may be the
            // cross-state target's).
            self.pend_stkof(sys, tz_on && !from_secure);
        }
    }

    /// Perform an exception return for an EXC_RETURN value in `exc`.
    /// Handles thread returns (F9/FD + FP twins, IPSR back to 0) and nested
    /// handler returns (F1/E1, IPSR back to the outer vector). Returns false
    /// (with fault recorded) for unsupported values. On a return that
    /// leaves a pendable exception ready, tail-chains straight into it
    /// instead of unstacking (the frame is reused, like silicon).
    pub fn exception_return(
        &mut self,
        sys: &WasmSystem,
        mem: &mut FlatMemory,
        exc: u32,
        pc: u32,
    ) -> bool {
        self.exc_log(4, (exc & 0xFF) as i32 - 16);
        // EXC_RETURN decode: ARMv7-M exact values below, or the ARMv8-M
        // bitfield when v8m is on (rsemu decode_exc_return shape). An
        // illegal v8-M value is INVPC through the UsageFault ladder with
        // the frame untouched — including v7-M-format values, whose
        // S/ES bits an S-less core never produces.
        // S4 decode: (to_handler, to_psp, extended, from_secure S,
        // to_secure ES, dcrs). Non-TZ paths fill S/ES with the current
        // state and DCRS=1 so every guard below is inert.
        let tz_on = self.tz && self.v8m;
        let (to_handler, to_psp, extended, from_sec, es_sec, dcrs) = if tz_on {
            match decode_exc_return_tz(exc) {
                Some((h, p, f, fs, es, d)) => (h, p, f, fs, es, d),
                None => {
                    self.note_invpc(1, self.exc_stack.len() as u32, self.exc_stack.last().map(|e| e.irq));
                    Self::latch_invpc(sys);
                    self.deactivate_returning(sys);
                    self.raise_sync(sys, mem, Self::usage_target(sys));
                    return self.fault.is_none();
                }
            }
        } else if self.v8m {
            match decode_exc_return_v8(exc, self.secure_only) {
                Some((h, p, f)) => (h, p, f, self.secure, self.secure, true),
                None => {
                    self.note_invpc(1, self.exc_stack.len() as u32, self.exc_stack.last().map(|e| e.irq));
                    Self::latch_invpc(sys);
                    self.deactivate_returning(sys);
                    self.raise_sync(sys, mem, Self::usage_target(sys));
                    return self.fault.is_none();
                }
            }
        } else {
            // EXC_RETURN bit 4 (FType): 0 = FP-extended 26-word frame.
            let extended = exc & 0x10 == 0;
            let to_handler = exc == EXC_RETURN_HANDLER || exc == EXC_RETURN_HANDLER_FP;
            if exc != EXC_RETURN_MSP
                && exc != EXC_RETURN_PSP
                && exc != EXC_RETURN_MSP_FP
                && exc != EXC_RETURN_PSP_FP
                && !to_handler
            {
                self.fault = Some(CpuFault { pc, op1: 0x4770, op2: 0, len: 2 });
                return false;
            }
            let to_psp = exc == EXC_RETURN_PSP || exc == EXC_RETURN_PSP_FP;
            (to_handler, to_psp, extended, self.secure, self.secure, true)
        };
        // S4 ValidateExceptionReturn (rsemu, MIT): a Non-secure handler
        // may neither retire a Secure exception (ES set from NS) nor
        // claim a callee-saved frame (DCRS clear from NS). INVER goes
        // through the SecureFault latch with the frame untouched (no
        // stack has been popped yet at this point).
        if tz_on {
            let cur = self.secure;
            if (!cur || !es_sec) && (!dcrs || es_sec) {
                sys.p.latch_secure_status(1 << 2, None); // SFSR.INVER
                self.deactivate_returning(sys);
                self.raise_secure(sys, mem, 1 << 2, None);
                return self.fault.is_none();
            }
            // S4 ValidateExceptionReturn second arm (rsemu exec/tz.rs:1168,
            // MIT): the returning exception must be ACTIVE for the state
            // ES claims (`is_active_for(returning, es)`). A Secure handler
            // forging ES=Non-secure (DCRS=1, so the INVER gate above does
            // not fire) is INVPC, not a callee-frame return -- without
            // this the INVIS pre-check below misreads stacked R0 as the
            // shield signature and takes SecureFault. Our entry record's
            // `to_secure` IS the handler's active instance (banked:
            // per-state active bits; non-banked: taken-to state), so ES
            // must equal it; no live entry (thread-mode bx lr) is never
            // active. INVPC goes through the UsageFault ladder AFTER
            // deactivation, like rsemu `return_fault`: the escalation
            // compares against the outer/thread execution priority.
            let not_active = match self.exc_stack.last() {
                Some(e) => es_sec != e.to_secure,
                None => true,
            };
            if not_active {
                Self::latch_invpc(sys);
                self.deactivate_returning(sys);
                self.raise_sync(sys, mem, Self::usage_target(sys));
                return self.fault.is_none();
            }
            // S4 callee integrity pre-check (before any pops): a return
            // to Secure through a callee frame must find the signature
            // at the frame foot (rsemu PopStack; a mismatch is INVIS).
            let callee_case = from_sec && (!es_sec || !dcrs);
            if callee_case {
                let base = if from_sec == self.secure {
                    if to_psp && !to_handler {
                        self.regs.psp
                    } else if self.ipsr != 0 {
                        self.regs.r[13]
                    } else {
                        self.regs.msp
                    }
                } else if to_psp && !to_handler {
                    self.other.psp
                } else {
                    self.other.msp
                };
                let expected = (INTEGRITY_SIGNATURE & !1) | ((exc >> 4) & 1);
                let save_sec = crate::system::current_secure();
                crate::system::set_current_secure(true);
                let sig = mem.read32(base);
                crate::system::set_current_secure(save_sec);
                if sig != expected {
                    sys.p.latch_secure_status(1 << 1, None); // SFSR.INVIS
                    self.deactivate_returning(sys);
                    self.raise_secure(sys, mem, 1 << 1, None);
                    return self.fault.is_none();
                }
            }
        }
        // A return needs a live entry. The frame SIZE, however, follows
        // the EXC_RETURN's own FType bit — not the size recorded for the
        // current entry. A software context switch (NuttX's common
        // handler: restore the next task's registers from its saved
        // context, MSR its stack pointer, `bx lr` with the EXC_RETURN
        // loaded from that context) legitimately returns through a
        // frame of a different size than the entry that interrupted the
        // outgoing task; silicon has no recorded-size register to
        // disagree with, it just pops what FType names from the stack
        // SPSEL names. (PX4 fmuv3: basic entry + crafted E9 pop faulted
        // INVPC here at the handler's `bx lr`.) The recorded fp_ext
        // still drives tail-chain frame reuse below.
        if self.exc_stack.last().is_none() {
            self.note_invpc(1, 0, None);
            Self::latch_invpc(sys);
            self.raise_sync(sys, mem, Self::usage_target(sys));
            return self.fault.is_none();
        }
        // Unstack base: thread-PSP returns (FD/ED) use the PSP bank (in
        // handler mode r13 is MSP, never PSP). Every other return — F9/E9
        // to thread-MSP and F1/E1 nested — unstacks from LIVE r13, which in
        // handler mode always is the current MSP (write_msp keeps them
        // coherent). Trusting the MSP bank here instead goes stale the
        // moment a handler moves SP (push/pop without a balancing bank
        // sync — handler-mode sync is skipped by design), so a nested
        // preemption followed by an outer return would pop garbage
        // (cpu_bug #11). A PendSV task switch updates PSP mid-handler,
        // which is why the comment above calls out CURRENT values.
        // The FP variants (ED/E9) select the same bank as their FType=1
        // twins; F1/E1 always unstack from MSP (handler mode runs on MSP).
        let mut sp = if to_psp { self.regs.psp } else { self.regs.r[13] };
        // Live handler SP at the return point (= silicon's MSP register
        // value, which handler-mode push/pop move without any bank sync
        // in this model). Published to the MSP bank on PSP thread
        // returns below: a nested F1 return writebacks msp past the
        // inner frame, then the outer handler's pop{r4,pc} restores r13
        // past it — without this publish the bank stays 8 bytes low and
        // the next PSP-thread entry reloads a stale MSP (ArduPilot
        // §252: MSP -8 B per epilogue SysTick once nesting occurs).
        let handler_sp = self.regs.r[13];
        // Pop the returning entry's saved state first (its IT/FP context is
        // done; the outer frame owns the model FP state again). The FP pop
        // is unconditional: every take pushes exactly one save, so every
        // return pops one — 8-word returns used to leak these.
        // ITSTATE restores from the STACKED xPSR (silicon: EPSR.IT rides
        // the frame; there is no side stack). The it_stack pop only keeps
        // the push/pop bookkeeping balanced — its values are NOT used:
        // guest-crafted frames (ChibiOS epilogue xPSR=0x01000000) carry
        // ITSTATE=0 by design, and restoring the interrupted thread's
        // mid-block IT instead predicated the exit-from-isr svc OFF
        // (ArduPilot fmuv3 wedge at 91M inst: svc slot2 HI against the
        // crafted frame's zeroed flags). Callee-shield frames (S4) sit
        // 0x28 below the basic frame, hence the offset.
        if let Some(saved) = self.it_stack.pop() {
            self.it_cond = saved.cond;
            self.it_mask = saved.mask;
            self.it_n = saved.n;
            self.it_idx = saved.idx;
        }
        // The RETURNING frame's lazy state must be captured BEFORE the
        // pop restores the outer frame's LSPACT/FPCAR into the model:
        // LSPACT still set here means this frame's S0-S15 were never
        // stacked (lazy reserve only), so the unstack below restores
        // FPSCR only. Reading the model after the pop decides on the
        // OUTER frame's state instead — a plain lazy return (outer
        // saved=0) then full-restores S0-S15 from never-written reserved
        // slots, and a nested return (outer saved=1) skips the restore
        // and leaks the inner handler's FP clobbers into the outer
        // handler/thread (ArduPilot/ChibiOS lane pins).
        let ret_lazy = sys.p.read(sys, 0xE000EF34, 4) & 1 != 0;
        if let Some(saved) = self.fp_stack.pop() {
            let cur = sys.p.read(sys, 0xE000EF34, 4);
            let restored = if saved.lspact { cur | 1 } else { cur & !1 };
            sys.p.write(sys, 0xE000EF34, 4, restored);
            sys.p.write(sys, 0xE000EF38, 4, saved.fpcar);
            self.regs.vpr = saved.vpr;
        }
        let returned = self.exc_stack.pop().unwrap();
        self.exc_log(3, returned.irq);
        // S5c: clear the RETURNING entry's own instance (its recorded
        // target state), whichever state is live right now.
        let returned_ns = self.tz
            && crate::peripherals::nvic::Nvic::is_banked_exc(returned.irq)
            && !returned.to_secure;
        self.nvic_cell(sys).borrow_mut().clear_active_inst(returned.irq, returned_ns);
        Self::clear_shcsr_active_inst(sys, returned.irq, returned_ns);
        // Tail-chain: a ready exception reuses this frame instead of paying
        // unstack + re-stack (silicon skips both). Only when the incoming
        // handler needs the same frame size the returnee reserved; an FP
        // mismatch falls through to the normal unstack and the run loop
        // delivers next iteration (always correct, just one stack cycle).
        // any_pending() first: the return path is cold (one EXC_RETURN per
        // handler run) but the scan is not free, and DOOM-class polling
        // firmware still pays it on every SVC-less handler return.
        let tail_pend = self.deliver_irqs && self.nvic_cell(sys).borrow().any_pending();
        if tail_pend {
            if let Some((irq, ns_inst)) = self.select_pending_inst(sys) {
                let fpccr = sys.p.read(sys, 0xE000EF34, 4);
                // S5c: chain only on an exact frame-size match (VLSTM
                // frames included — the reused frame must span the
                // incoming handler's reservation).
                let need_size: u8 = if self.regs.control & 4 != 0 && fpccr & (1 << 31) != 0 {
                    if tz_on && from_sec && fpccr & (1 << 26) != 0 { 168 } else { 104 }
                } else {
                    0
                };
                // S5c-4: cross-state chains re-derive the callee shield
                // mid-return exactly like rsemu `taken(tail_chain)`
                // (MIT). `from_sec` is the reused frame's origin state
                // (EXC_RETURN.S), `es_sec` the returning handler's
                // state (ES on the returning LR), `target_secure` the
                // selected instance's target state. Shield present
                // below the frame iff from_sec && (!es_sec || !dcrs)
                // (the PopStack callee_case above):
                // - to Secure: no push; DCRS clears iff the returning
                //   handler was Non-secure (shield present via that
                //   entry), else DCRS passes through (an earlier
                //   shield survives a Secure->Secure chain).
                // - to Non-secure: push a shield iff none is present
                //   (dcrs && es_sec); DCRS always set on the new LR.
                // - NS frame origin: DCRS passes through, never a shield.
                let target_secure = if tz_on {
                    self.exc_target_secure_inst(sys, irq, ns_inst)
                } else {
                    from_sec
                };
                let (new_dcrs, shield_push) = if !tz_on {
                    (true, false)
                } else if !from_sec {
                    (dcrs, false)
                } else if target_secure {
                    (if es_sec { dcrs } else { false }, false)
                } else {
                    (true, dcrs && es_sec)
                };
                // Shield-push declines (the unstack + fresh take below
                // owns these exactly): the Secure stack cannot be
                // written from a Non-secure live state (crafted ES),
                // a limit-crossing push (take_exception owns the
                // STKOF clamp law), or an MPU-denied shield window
                // (fresh entry loud-halts MSTKERR there).
                let mut shield_base: Option<u32> = None;
                let mut shield_ok = true;
                if shield_push {
                    if !self.secure {
                        shield_ok = false;
                    } else {
                        let frame_base = if to_psp && !to_handler {
                            self.regs.psp
                        } else if self.ipsr != 0 {
                            self.regs.r[13]
                        } else {
                            self.regs.msp
                        };
                        let cand = frame_base.wrapping_sub(0x28);
                        let limit = if to_psp && !to_handler {
                            self.regs.psplim
                        } else {
                            self.regs.msplim
                        };
                        if cand < limit
                            || (crate::system::is_mpu_enabled()
                                && sys.p.mpu_check(cand, 0x28, true, false).is_some())
                        {
                            shield_ok = false;
                        } else {
                            shield_base = Some(cand);
                        }
                    }
                }
                if need_size == returned.fp_size && shield_ok {
                    // The chained handler reuses the FRAME BEING RETURNED
                    // THROUGH, so its EXC_RETURN must name that frame's
                    // stack and size (the crafted EXC_RETURN's SPSEL/FType,
                    // `to_psp`/`extended` above) — not the returning
                    // entry's recorded take stack/size. A software context
                    // switch (NuttX PendSV restore) legitimately returns
                    // through the NEXT task's frame on a different stack
                    // than the take that interrupted the outgoing task;
                    // naming the recorded take stack makes the chained
                    // handler save/restore against the wrong task's stack
                    // (PX4 fmuv3 mkfatfs: INVPC at the PendSV-restore
                    // `bx lr` after a PSP->MSP switch with a pending-ready
                    // exception at the return).
                    if returned.to_psp != to_psp {
                        self.dbg_tail_stack_mismatch = self.dbg_tail_stack_mismatch.saturating_add(1);
                    }
                    if (returned.fp_size != 0) != extended {
                        self.dbg_tail_fp_mismatch = self.dbg_tail_fp_mismatch.saturating_add(1);
                    }
                    self.enter_chained(
                        sys, mem, irq, ns_inst, to_psp, need_size,
                        from_sec, target_secure, new_dcrs, shield_base, exc,
                    );
                    return self.fault.is_none();
                }
            }
        }
        // A thread return (F9/FD) with a live outer handler means a forged
        // LR: fault (INVPC) before touching memory, so the escalated
        // handler stacks a clean context instead of half-unstacked regs.
        // NONBASETHRDENA (CCR bit 0) likewise faults a return to Thread
        // while boosted (PRIMASK/FAULTMASK/BASEPRI): Thread may only be
        // entered at base priority with the bit set.
        // Thread return while another exception is still active: the
        // ARM pseudocode (ExceptionReturn) faults INVPC only when
        // NestedActivation != 1 AND CCR.NONBASETHRDENA == 0 ("Thread
        // state can only be entered at the Base level"). With the bit
        // set, thread mode may be entered from any level by the
        // controlled return value — the outer handler frames are
        // abandoned with the stack switch that crafted this return, so
        // drop their bookkeeping (stacks + active bits) and proceed.
        // The old code faulted this case unconditionally, and
        // additionally faulted BASEPRI/PRIMASK-boosted thread returns
        // when the bit was SET: both polarities wrong vs the
        // pseudocode, which has no boost condition at all.
        if !to_handler && !self.exc_stack.is_empty() {
            // ARMv8-M made NONBASETHRDENA RES1 (the CCR read composes it
            // under v8m too; the flag check keeps this correct even if
            // the atomic and the field ever disagree).
            if !self.v8m && sys.p.read(sys, 0xE000ED14, 4) & 1 == 0 {
                self.note_invpc(
                    2,
                    self.exc_stack.len() as u32,
                    self.exc_stack.last().map(|e| e.irq),
                );
                Self::latch_invpc(sys);
                self.abandon_return(sys);
                self.raise_sync(sys, mem, Self::usage_target(sys));
                return self.fault.is_none();
            }
            let dropped: Vec<ExcEntry> = self.exc_stack.drain(..).collect();
            for e in dropped {
                let ns = self.tz
                    && crate::peripherals::nvic::Nvic::is_banked_exc(e.irq)
                    && !e.to_secure;
                self.nvic_cell(sys).borrow_mut().clear_active_inst(e.irq, ns);
                Self::clear_shcsr_active_inst(sys, e.irq, ns);
            }
            self.it_stack.clear();
            self.fp_stack.clear();
        }
        // S4 PopStack entry: enter the state being returned TO before
        // touching the frame (rsemu `set_ns(!to_secure)`), then re-derive
        // the unstack base from the now-live banks. Same-state returns
        // skip both (sp above already names the live frame).
        let callee_case = tz_on && from_sec && (!es_sec || !dcrs);
        if tz_on && from_sec != self.secure {
            self.switch_security(sys);
            sp = if to_psp { self.regs.psp } else { self.regs.r[13] };
            if callee_case {
                for k in 0..8u32 {
                    let v = mem.read32(sp.wrapping_add(8 + 4 * k));
                    self.regs.r[4 + k as usize] = v;
                }
                sp = sp.wrapping_add(0x28);
            }
        } else if callee_case {
            for k in 0..8u32 {
                let v = mem.read32(sp.wrapping_add(8 + 4 * k));
                self.regs.r[4 + k as usize] = v;
            }
            sp = sp.wrapping_add(0x28);
        }
        // S5c VLSTM pop sizing (rsemu PopStack): returning to Secure
        // with FPCCR.TS set (live bank is the to-state's here) means
        // the frame carries S16-S31 too — 168 bytes, FPSCR still +96.
        let fp_ts = extended && tz_on && es_sec
            && sys.p.read(sys, 0xE000EF34, 4) & (1 << 26) != 0;
        let frame_bytes: u32 = if extended { if fp_ts { 168 } else { 104 } } else { 32 };
        // Pre-validate the whole frame when the MPU is on (same
        // unrecoverable-halt rule as entry: MUNSTKERR, no MMFAR). Unstack
        // READS the frame, so this is a read check.
        if crate::system::is_mpu_enabled()
            && sys.p.mpu_check(sp, frame_bytes, false, false).is_some()
        {
            crate::system::latch_memmanage_fault(sys, 1 << 3, None);
            self.fault = Some(CpuFault { pc, op1: 0xDEAD, op2: 0, len: 2 });
            return false;
        }
        // In handler mode r13 is the live MSP; a return to MSP unstacks
        // from it (never from a possibly-stale bank copy, cpu_bug #11).
        // (If a buggy handler moved MSP via `msr msp`, write_msp moved r13
        // along with it, so this still trusts exactly what ARM would use.)
        let r0 = mem.read32(sp);
        let r1 = mem.read32(sp.wrapping_add(4));
        let r2 = mem.read32(sp.wrapping_add(8));
        let r3 = mem.read32(sp.wrapping_add(12));
        let r12 = mem.read32(sp.wrapping_add(16));
        let lr = mem.read32(sp.wrapping_add(20));
        let retpc = mem.read32(sp.wrapping_add(24));
        let xpsr = mem.read32(sp.wrapping_add(28));

        // S4 PopStack IPSR contradiction (rsemu exec/tz.rs:1245, MIT):
        // the stacked xPSR's IPSR field must agree with the mode the
        // EXC_RETURN names -- a thread return over a handler frame
        // (IPSR != 0) or a handler return over a thread frame
        // (IPSR == 0) is INVPC. The returning entry is already popped
        // and deactivated above, so the UsageFault ladder escalates
        // exactly like rsemu `return_fault` (UsageFault under a
        // thread/prio-256 outer, HardFault under a priority-0 outer).
        // Gated to the TZ decoder: the v7 path keeps its crafted-frame
        // returns (ChibiOS epilogue xPSR=0x01000000's are IPSR-consistent,
        // but v7 silicon has no such check in this tree's model).
        if tz_on && to_handler == (xpsr & 0x1FF == 0) {
            Self::latch_invpc(sys);
            self.raise_sync(sys, mem, Self::usage_target(sys));
            return self.fault.is_none();
        }
        // ITSTATE restores from the STACKED xPSR (silicon: EPSR.IT rides
        // the frame; there is no side stack). The it_stack pop above only
        // feeds the tail-chain push bookkeeping — guest-crafted frames
        // (ChibiOS epilogue xPSR=0x01000000) carry ITSTATE=0 by design,
        // and restoring the interrupted thread's mid-block IT instead
        // predicated the exit-from-isr svc OFF (ArduPilot fmuv3 wedge:
        // svc slot2 HI against the crafted frame's zeroed flags).
        // Decoding here (not at the pop above) keeps the read in the
        // to-state after any security switch — an early read in the
        // wrong state latches AUVIOL on Secure frames.
        {
            let (cond0, mask0, n0) = thumb::it_fields_from_xpsr(xpsr);
            self.it_cond = cond0;
            self.it_mask = mask0;
            self.it_n = n0;
            self.it_idx = 0;
        }
        // STKALIGN pad word below the frame, flagged by stacked xPSR bit 9
        // (set on entry when the pre-push SP was only 4-aligned).
        sp = sp.wrapping_add(32 + if xpsr & 0x200 != 0 { 4 } else { 0 });
        if extended {
            // FP-extended frame: S0-S15 at sp+0..60, FPSCR at sp+64 (sp
            // already advanced past the integer 8 words). Lazy-never-
            // stacked (ret_lazy, captured before the fp_stack pop above):
            // FPSCR only; else the full S file. Either way the frame is
            // 104 bytes total.
            if ret_lazy {
                self.regs.fpscr = mem.read32(sp.wrapping_add(64));
            } else {
                for i in 0..16 {
                    self.regs.s[i] = mem.read32(sp.wrapping_add(4 * i as u32));
                }
                self.regs.fpscr = mem.read32(sp.wrapping_add(64));
                if fp_ts {
                    for i in 16..32 {
                        self.regs.s[i] = mem.read32(sp.wrapping_add(72 + 4 * (i as u32 - 16)));
                    }
                }
            }
            sp = sp.wrapping_add(72 + if fp_ts { 64 } else { 0 });
        }
        self.regs.r[0] = r0;
        self.regs.r[1] = r1;
        self.regs.r[2] = r2;
        self.regs.r[3] = r3;
        self.regs.r[12] = r12;
        self.regs.r[14] = lr;
        // Restore flags (APSR) + IT/ICI bits live in xPSR; T-bit stays set.
        // GE[19:16] is part of APSR and MUST come back from the stacked
        // xPSR: parallel-add consumers (UADD8 -> SEL in word-wise strlen)
        // hold live GE across the take, and the handler's own arithmetic
        // destroys it (Crazyflie cf2: IRQ between uadd8 and sel made
        // strlen return -6). Same mask as MRS APSR (NZCVQ + GE).
        self.regs.xpsr = (xpsr & 0xF80F0000) | 0x01000000;
        // The mask above strips ITSTATE bits [15:10]/[25]; re-encode the
        // decoded live IT fields (from the stacked xPSR, above) back in.
        thumb::sync_it_xpsr(self);
        self.regs.r[13] = sp;
        // Write the advanced SP back to its bank (both paths: the F1 branch
        // below returns before the thread-only CONTROL update, but the MSP
        // bank must still advance past the popped inner frame — otherwise a
        // later return unstacks the same frame twice).
        if to_psp {
            self.regs.psp = sp;
            self.regs.msp = handler_sp;
        } else {
            self.regs.msp = sp;
        }
        if to_handler {
            // Nested return: the outer handler is still active (r13 stays
            // MSP, CONTROL.SPSEL untouched — handler mode either way).
            match self.exc_stack.last() {
                Some(outer) => {
                    let outer_vector = (16 + outer.irq) as u32;
                    self.ipsr = outer_vector;
                    crate::system::set_current_ipsr(outer_vector);
                }
                None => {
                    // F1 with nothing active: forged LR, fault loudly.
                    self.note_invpc(4, 0, None);
                    Self::latch_invpc(sys);
                    self.abandon_return(sys);
                    self.raise_sync(sys, mem, Self::usage_target(sys));
                    return self.fault.is_none();
                }
            }
            crate::system::set_cpu_context(true, false);
            self.nvic_cell(sys).borrow_mut().set_in_interrupt(true);
            // Exception return sets the event register (a WFE sequenced
            // after this return must not nap).
            self.event_register = true;
            self.regs.r[15] = retpc | 1;
            return true;
        }
        // Exception return selects the thread stack AND updates CONTROL.SPSEL
        // to match (hardware keeps them coherent; without this every
        // CONTROL-gated bank decision after the first return is wrong and
        // PendSV saves to a stale PSP — the FreeRTOS wedge). Bit0
        // (privilege) is preserved.
        if to_psp {
            self.regs.control |= 2;
        } else {
            self.regs.control &= !2;
        }
        // S4: SFPA (CONTROL bit 3) re-enters from the stacked PSR on a
        // return to Secure (rsemu PopStack RETPSR.SFPA).
        if tz_on && from_sec {
            if xpsr & (1 << 20) != 0 {
                self.regs.control |= 8;
            } else {
                self.regs.control &= !8;
            }
        }
        self.ipsr = 0;
        crate::system::set_current_ipsr(0);
        // Thread privilege follows CONTROL.nPRIV from here on (handlers
        // always return to unprivileged-safe state only via explicit MSR).
        crate::system::set_cpu_context((self.regs.control & 1) == 0, false);
        self.nvic_cell(sys).borrow_mut().set_in_interrupt(false);
        self.event_register = true;
        self.regs.r[15] = retpc | 1;
        // SLEEPONEXIT (SCR bit 1): a return to thread naps the core until
        // the next deliverable interrupt, like a WFI right after the `bx lr`.
        if self.deliver_irqs && sys.p.read(sys, 0xE000ED10, 4) & 2 != 0 {
            self.sleeping = true;
        }
        // NOTE: no even-retpc fault here. FreeRTOS's M4 port deliberately
        // stores the task entry with bit0 CLEAR (`bic r1, #1` in
        // pxPortInitialiseStack) and relies on exception return forcing
        // Thumb state; Unicorn accepts this and the firmware is proven on
        // it, so we force |1 like hardware does for the PC load.
        true
    }

    /// Deactivate the returning exception before raising a return fault
    /// (rsemu `deactivate(returning, es)` ahead of `return_fault`,
    /// exec/tz.rs:1172): the fault's escalation (`resolve`) compares
    /// against the POST-deactivate execution priority (outer handler or
    /// thread 256), not the returning handler's. Without this an INVPC/
    /// INVER/INVIS raised at a priority-0 handler wrongly escalates to
    /// HardFault (S6 class 9 pins). The guest frame itself stays on the
    /// stack untouched (the fault handler stacks above it, as before);
    /// only the host-side entry/active bookkeeping pops here.
    fn deactivate_returning(&mut self, sys: &WasmSystem) {
        if let Some(ret) = self.exc_stack.pop() {
            let ns = self.tz
                && crate::peripherals::nvic::Nvic::is_banked_exc(ret.irq)
                && !ret.to_secure;
            self.nvic_cell(sys).borrow_mut().clear_active_inst(ret.irq, ns);
            Self::clear_shcsr_active_inst(sys, ret.irq, ns);
        }
    }

    /// Abandon an exception return for a fault raised before unstacking
    /// (forged LR, NONBASETHRDENA): the popped entry is already gone, so
    /// the CPU is logically back in thread mode — publish that BEFORE
    /// raising, or the replacement fault would nest under a stale ipsr
    /// and loop on F1 forever.
    fn abandon_return(&mut self, sys: &WasmSystem) {
        self.ipsr = 0;
        crate::system::set_cpu_context((self.regs.control & 1) == 0, false);
        crate::system::set_current_ipsr(0);
        self.nvic_cell(sys).borrow_mut().set_in_interrupt(false);
    }

    /// Latch UFSR.INVPC (attempted return with a bad EXC_RETURN/frame).
    /// INVPC is CFSR bit 18 (UFSR bit 2, per the SVD field map) — the old
    /// `1 << 10` latched BFSR.IMPRECISERR instead, which is how a PX4
    /// INVPC presented as a mystery "PRECISERR" with BFARVALID clear.
    fn latch_invpc(sys: &WasmSystem) {
        let cfsr = sys.p.read(sys, 0xE000ED28, 4);
        sys.p.write(sys, 0xE000ED28, 4, cfsr | (1 << 18));
    }

    /// Whether moving the CURRENT stack pointer to `value` violates its
    /// ARMv8-M limit (MSPLIM in handler/MSP thread, PSPLIM in thread+PSP).
    /// Never off-v8m, and not while execution priority is negative with
    /// CCR.STKOFHFNMIGN set (DDI 0553 ViolatesSPLim; rsemu sp_violates).
    pub(crate) fn sp_violates(&self, sys: &WasmSystem, value: u32) -> bool {
        if !self.v8m {
            return false;
        }
        let on_psp = self.ipsr == 0 && self.regs.control & 2 != 0;
        let limit = if on_psp { self.regs.psplim } else { self.regs.msplim };
        if value >= limit {
            return false;
        }
        !(sys.p.read(sys, 0xE000ED14, 4) & (1 << 10) != 0 && self.execution_priority(sys) < 0)
    }

    /// Record a stack-limit violation on exception entry and pend the
    /// fault it derives (rsemu pend_stkof): UsageFault when enabled,
    /// else HardFault with HFSR.FORCED.
    fn pend_stkof(&self, sys: &WasmSystem, ns_inst: bool) {
        // S6 CFSR banking: this latch can run AFTER the cross-state
        // switch (entry complete, line ~1493), so it must target the
        // interrupted context's bank explicitly (rsemu `derive` runs
        // pre-switch; `set_cfsr_of(interrupted)` is the same bank).
        sys.p.tz_latch_cfsr(sys, 1 << 20, ns_inst);
        if sys.p.shcsr_enable_inst(18, ns_inst) {
            self.nvic_cell(sys).borrow_mut().pend_inst(-10, ns_inst, true);
        } else {
            let hfsr = sys.p.read(sys, 0xE000ED2C, 4);
            sys.p.write(sys, 0xE000ED2C, 4, hfsr | (1 << 30));
            self.nvic_cell(sys).borrow_mut().pend_inst(-13, ns_inst, true);
        }
    }

    /// `TT`/`TTT` response word (DDI 0553 TT_RESP). Under v8m (S2/S3):
    /// PMSAv8 permits + MREGION, and on a SecureOnly part the security
    /// half from the SAU/IDAU attribution — transcribed from rsemu-cpu-arm
    /// `Sys::tt_response` (MIT). The PMSAv7 bridge below is unreachable
    /// under v8m (the thumb TT arm gates on `cpu.v8m`) and remains only
    /// as the defensive non-v8m path.
    pub(crate) fn tt_response(&self, sys: &WasmSystem, addr: u32, unpriv: bool, alt: bool) -> u32 {
        let mut resp = 0u32;
        let running_priv = self.ipsr != 0 || self.regs.control & 1 == 0;
        let as_priv = running_priv && !unpriv;
        if self.tz && self.v8m {
            // S4 tt_response_tz (rsemu, MIT): security half from the
            // CURRENT state's view (Secure only — NS execution reports
            // no S/NSR fields); MPU half from the current state's MPU,
            // or with `alt` (TTA) the OTHER state's banked MPU at the
            // other state's privilege (privileged_for).
            let secure = self.secure;
            // Security half is Secure-execution only: from Non-secure
            // state SREGION/SRVALID/IREGION/IRVALID report zero (DDI
            // 0553 TT_RESP; rsemu `tt_response_tz` gates the whole
            // attribution half on `secure`). S6 re-run rand130: NS TT
            // leaked SRVALID|SREGION=1 here while rsemu reported
            // background R|RW only.
            if secure {
                if let Some(attr) = sys.p.tz_attribution(addr) {
                    if let Some(n) = attr.sregion {
                        resp |= (n as u32) << 8 | (1 << 17);
                    }
                    if let Some(n) = attr.iregion {
                        resp |= (n as u32) << 24 | (1 << 23);
                    }
                    if !attr.ns {
                        resp |= 1 << 22; // S
                    }
                }
            }
            if running_priv || alt {
                let neg_prio = self.ipsr != 0;
                let mpu_priv = if alt {
                    // privileged_for(other): handler, or its nPRIV clear.
                    self.ipsr != 0 || self.other.control & 1 == 0
                } else {
                    as_priv
                };
                let (r, w, hit) = if alt {
                    (
                        sys.p.mpu_permits_v8_banked(addr, false, false, mpu_priv, neg_prio),
                        sys.p.mpu_permits_v8_banked(addr, true, false, mpu_priv, neg_prio),
                        if crate::system::is_mpu_enabled() {
                            sys.p.mpu_tt_region_banked(addr)
                        } else {
                            None
                        },
                    )
                } else {
                    let h = if crate::system::is_mpu_enabled() {
                        sys.p.mpu_tt_region(addr)
                    } else {
                        None
                    };
                    (
                        sys.p.mpu_permits_v8(addr, false, false, as_priv, neg_prio),
                        sys.p.mpu_permits_v8(addr, true, false, as_priv, neg_prio),
                        h,
                    )
                };
                if let Some(n) = hit {
                    resp |= n | (1 << 16);
                }
                if r {
                    resp |= 1 << 18;
                }
                if r && w {
                    resp |= 1 << 19;
                }
                if secure {
                    if let Some(attr) = sys.p.tz_attribution(addr) {
                        if attr.ns {
                            if r {
                                resp |= 1 << 20; // NSR
                            }
                            if r && w {
                                resp |= 1 << 21; // NSRW
                            }
                        }
                    }
                }
            }
            return resp;
        }
        if self.v8m {
            // rsemu's priority<0 is "any active handler" (thread = 0
            // there); here thread mode reads ipsr==0.
            let neg_prio = self.ipsr != 0;
            let r = sys.p.mpu_permits_v8(addr, false, false, as_priv, neg_prio);
            let w = sys.p.mpu_permits_v8(addr, true, false, as_priv, neg_prio);
            if running_priv && crate::system::is_mpu_enabled() {
                if let Some(n) = sys.p.mpu_tt_region(addr) {
                    resp |= n | (1 << 16);
                }
            }
            if r {
                resp |= 1 << 18;
            }
            if r && w {
                resp |= 1 << 19;
            }
            if self.secure_only {
                if let Some(attr) = sys.p.sau_attribution(addr) {
                    if let Some(n) = attr.sregion {
                        resp |= ((n as u32) << 8) | (1 << 17);
                    }
                    if let Some(n) = attr.iregion {
                        resp |= ((n as u32) << 24) | (1 << 23);
                    }
                    if attr.ns {
                        if r {
                            resp |= 1 << 20;
                        }
                        if r && w {
                            resp |= 1 << 21;
                        }
                    } else {
                        resp |= 1 << 22;
                    }
                }
            }
            return resp;
        }
        if running_priv && crate::system::is_mpu_enabled() {
            if let Some(n) = sys.p.mpu_tt_region(addr) {
                resp |= n | (1 << 16);
            }
        }
        let as_priv = running_priv && !unpriv;
        let hfnmi = self.ipsr == 2 || self.ipsr == 3;
        let r = sys.p.mpu_check_priv(addr, 4, false, false, as_priv, hfnmi).is_none();
        let w = sys.p.mpu_check_priv(addr, 4, true, false, as_priv, hfnmi).is_none();
        if r {
            resp |= 1 << 18;
        }
        if r && w {
            resp |= 1 << 19;
        }
        resp
    }

    /// SHCSR active bit for a system handler (MemManage bit 0, BusFault 1,
    /// UsageFault 3, SVCall 7, PendSV 10, SysTick 11). External IRQs use
    /// NVIC IABR instead (maintained separately).
    fn shcsr_act_bit(irq: i32) -> u32 {
        match irq {
            -12 => 1 << 0,
            -11 => 1 << 1,
            -10 => 1 << 3,
            -9 => 1 << 4, // S4: SecureFault active (SFACTIVE)
            -5 => 1 << 7,
            -2 => 1 << 10,
            -1 => 1 << 11,
            _ => 0,
        }
    }

    /// S5c: set the active bit of one instance. Banked exceptions go
    /// to the NVIC cell's per-instance masks (which the SCB SHCSR view
    /// composes); non-banked system exceptions keep the stored-word
    /// RMW (called with the target state live).
    fn set_shcsr_active_inst(sys: &WasmSystem, irq: i32, ns_inst: bool) {
        if crate::peripherals::nvic::Nvic::is_banked_exc(irq) {
            let core1 = crate::system::current_core() != 1;
            if core1 {
                sys.p.nvic.borrow_mut().activate_inst(irq, ns_inst, true);
            } else {
                sys.p.nvic2.borrow_mut().activate_inst(irq, ns_inst, true);
            }
            return;
        }
        let b = Self::shcsr_act_bit(irq);
        if b != 0 {
            let s = sys.p.read(sys, 0xE000ED24, 4);
            sys.p.write(sys, 0xE000ED24, 4, s | b);
        }
    }

    fn clear_shcsr_active_inst(sys: &WasmSystem, irq: i32, ns_inst: bool) {
        if crate::peripherals::nvic::Nvic::is_banked_exc(irq) {
            if crate::system::current_core() != 1 {
                sys.p.nvic.borrow_mut().activate_inst(irq, ns_inst, false);
            } else {
                sys.p.nvic2.borrow_mut().activate_inst(irq, ns_inst, false);
            }
            return;
        }
        let b = Self::shcsr_act_bit(irq);
        if b != 0 {
            let s = sys.p.read(sys, 0xE000ED24, 4);
            sys.p.write(sys, 0xE000ED24, 4, s & !b);
        }
    }

    /// UsageFault target honoring SHCSR.USGFAULTENA (bit 18): without it
    /// the fault escalates to HardFault (silicon rule). `pub(crate)` for
    /// the thumb decoder's fault arms.
    pub(crate) fn usage_target(sys: &WasmSystem) -> i32 {
        if sys.p.read(sys, 0xE000ED24, 4) & (1 << 18) != 0 {
            -10
        } else {
            -13
        }
    }

    /// Enter a tail-chained exception reusing the just-returned frame (no
    /// stacking, no unstacking): push fresh nesting state, point at the new
    /// handler, and set LR for the frame's eventual owner (outer handler
    /// via F1, else the thread stack the frame came from).
    /// S5c-4 cross-state form (rsemu `taken(tail_chain)`, MIT):
    /// `from_sec` is the reused frame's origin state, `target_secure`
    /// the incoming handler's, `new_dcrs` re-derived at the chain
    /// decision, and `shield_base` (when a Secure->Non-secure chain
    /// needs a fresh callee shield) the Secure-stack address below
    /// the frame to push it at. Off-TZ the four collapse to the old
    /// same-state behavior (`from == target == live`, DCRS=1, no shield).
    #[allow(clippy::too_many_arguments)]
    fn enter_chained(
        &mut self,
        sys: &WasmSystem,
        mem: &mut FlatMemory,
        irq: i32,
        ns_inst: bool,
        to_psp: bool,
        fp_size: u8,
        from_sec: bool,
        target_secure: bool,
        new_dcrs: bool,
        shield_base: Option<u32>,
        exc_magic: u32,
    ) {
        let fp_ext = fp_size != 0;
        // PushCalleeStack mid-return (rsemu, MIT): before any zeroing
        // or bank switch, capture the live R4-R11 below the reused
        // Secure frame. The signature's bit 0 is the returning frame's
        // FType (EXC_RETURN bit 4 of the magic being returned through).
        if let Some(base) = shield_base {
            let sig = (INTEGRITY_SIGNATURE & !1) | ((exc_magic >> 4) & 1);
            mem.write32(base, sig);
            for k in 0..8u32 {
                mem.write32(base.wrapping_add(8 + 4 * k), self.regs.r[4 + k as usize]);
            }
            // Publish the shield foot in the Secure stack bank so the
            // eventual PopStack finds the signature there. The bank
            // switch below stashes handler-mode MSP from r13, so the
            // MSP case moves r13 too; a PSP frame publishes directly.
            if to_psp {
                self.regs.psp = base;
            } else {
                self.regs.msp = base;
                self.regs.r[13] = base;
            }
        }
        self.nvic_cell(sys).borrow_mut().take_pending_inst(irq, ns_inst);
        self.it_stack.push(SavedIt {
            cond: self.it_cond,
            mask: self.it_mask,
            n: self.it_n,
            idx: self.it_idx,
        });
        self.it_n = 0;
        self.it_idx = 0;
        thumb::sync_it_xpsr(self);
        let prev_fpccr = sys.p.read(sys, 0xE000EF34, 4);
        self.fp_stack.push(SavedFp {
            lspact: prev_fpccr & 1 != 0,
            fpcar: sys.p.read(sys, 0xE000EF38, 4),
            vpr: self.regs.vpr,
        });
        self.exc_stack.push(ExcEntry { irq, to_psp, fp_size, to_secure: target_secure });
        self.exc_log(2, irq);

        // The chained handler needs no FP reserve of its own here: the
        // reused frame already spans it (sizes matched), and a lazy reserve
        // just reuses FPCAR (the first-FPU-use hook stacks into the frame).
        let vector = (16 + irq) as u32;
        // Outer handler still active (stack deeper than this entry) means
        // the eventual return goes back to handler mode via F1.
        let nested = self.exc_stack.len() > 1;
        self.regs.r[14] = if self.tz && self.v8m {
            // S = reused frame's origin state, ES = this handler's
            // target state, DCRS re-derived for the shield actually
            // below the frame (S5c-4). SPSEL names the frame stack
            // (this tree's take_exception convention; the dormant
            // bank's CONTROL.SPSEL carries the same fact for PopStack).
            encode_exc_return_tz_d(nested, to_psp, fp_ext, from_sec, target_secure, new_dcrs)
        } else if self.v8m {
            encode_exc_return_v8(nested, to_psp, fp_ext, self.secure_only)
        } else {
            // v7 tail-chain (rsemu exception_taken_on_frame): the chained
            // handler gets the RETURNING handler's EXC_RETURN magic
            // verbatim — it still describes the interrupted context the
            // reused frame belongs to. Re-deriving it from the reused
            // frame's recorded size breaks software context switches: a
            // handler returning via a crafted FD (next task's basic
            // frame) over an extended SVC frame chain-entered ED, and the
            // chained handler's bx lr then popped 104 B over the basic
            // frame (FMUv3 INVSTATE lane: B PSP +0x48 in the combo repro).
            exc_magic
        };
        // ExceptionTaken clears CONTROL.SPSEL on chained entry too
        // (rsemu exception_taken_on_frame).
        self.regs.control &= !2;
        self.ipsr = vector;
        self.event_register = true;
        crate::system::set_current_ipsr(vector);
        Self::set_shcsr_active_inst(sys, irq, ns_inst);
        if irq == -2 {
            sys.p.write(sys, 0xE000ED04, 4, 1 << 27); // PENDSVCLR
        } else if irq == -1 {
            sys.p.write(sys, 0xE000ED04, 4, 1 << 25); // SYSTICKCLR
        }
        sys.p.dwt_count_exc(sys);
        // S5c-4 ExceptionTaken cross-state finish (rsemu, MIT): an NS
        // handler entered over a Secure frame sees zeroed R0-R12
        // (the shield above already captured R4-R11); then switch
        // banks when the target differs from the live state so the
        // handler runs on the target MSP and the VTOR fetch below
        // reads the target bank. Mirrors take_exception's finish.
        if self.tz && self.v8m {
            if !target_secure && from_sec {
                for r in 0..13 {
                    self.regs.r[r] = 0;
                }
                self.regs.xpsr &= 0x0100_01FF;
            }
            if target_secure != self.secure {
                self.switch_security(sys);
                self.regs.control &= !(2 | 4 | 8); // SPSEL|FPCA|SFPA
                self.regs.r[13] = self.regs.msp;
            }
        }
        crate::system::set_cpu_context(true, irq == -13 || irq == -14);
        self.nvic_cell(sys).borrow_mut().set_in_interrupt(true);
        let vtor = sys.p.read(sys, 0xE000ED08, 4);
        let handler = mem.fetch32(vtor.wrapping_add(vector * 4));
        self.regs.r[15] = handler | 1;
    }

    /// Raise a bus fault: latch BFSR (PRECISERR for data, IBUSERR for
    /// fetch), then route by SHCSR.BUSFAULTENA (default escalates to
    /// HardFault). BFARVALID + BFAR are data-only: a fetch fault sets
    /// IBUSERR only and does not write BFAR (ARM BFSR table: IBUSERR
    /// "does not write a fault address to the BFAR", PRECISERR does;
    /// rsemu `bus_fault` Fetch => far=None). S6 rand168 (BL to
    /// unmapped: ours was 0x8100, rsemu 0x0100).
    fn raise_bus(&mut self, sys: &WasmSystem, mem: &mut FlatMemory, addr: u32, exec: bool) {
        // ARMv6-M strict: no BusFault vector and no SHCSR.BUSFAULTENA —
        // every bus error is a HardFault, BFSR/BFAR stay zero.
        if self.m0_strict {
            self.raise_sync(sys, mem, -13);
            return;
        }
        let bfsr = if exec { 1 << 8 } else { (1 << 9) | (1 << 15) };
        let cfsr = sys.p.read(sys, 0xE000ED28, 4);
        sys.p.write(sys, 0xE000ED28, 4, cfsr | bfsr);
        if !exec {
            sys.p.write(sys, 0xE000ED38, 4, addr); // BFAR (data faults only)
        }
        // S5c: BUSFAULTENA canonical storage is the Secure SHCSR word
        // (shared view under BFHFNMINS) — consult it directly rather
        // than the live view, which hides the bit from NS when
        // BFHFNMINS=0 even though the fault then targets Secure.
        let target = if sys.p.shcsr_enable_inst(17, false) {
            -11
        } else {
            -13
        };
        self.raise_sync(sys, mem, target);
    }
    /// Whether a fetch at `addr` is refused by permission rather than by
    /// the bus (S6 §227 class F, rand019/062): the MPU denies it, or the
    /// default memory map marks it execute-never — the Peripheral span
    /// 0x40000000-0x5FFFFFFF and everything from 0xA0000000 up are XN in
    /// the default map even with the MPU off (DDI 0553 `MPUCheck`/
    /// `DefaultPermissions`; PM0214 Table 19; rsemu `fetch`:
    /// `mpu_enabled` ? `check_mpu_enabled` : `default_xn` =>
    /// `mpu_fault(Fetch)`). A matched MPU region with XN clear permits
    /// the fetch (then any refusal is the bus's), except System space
    /// (>= 0xE0000000), which no region can make executable.
    /// ARMv6-M strict keeps the BusFault path (no MemManage vector;
    /// both routes escalate to HardFault with no latch there).
    fn fetch_denied_memmanage(&self, sys: &WasmSystem, addr: u32) -> bool {
        if crate::system::is_mpu_enabled()
            && sys.p.mpu_check(addr, 2, false, true).is_some()
        {
            return true;
        }
        let default_xn = (0x4000_0000..0x6000_0000).contains(&addr) || addr >= 0xA000_0000;
        if !default_xn {
            return false;
        }
        if addr >= 0xE000_0000 {
            return true;
        }
        crate::system::is_mpu_enabled() && sys.p.mpu_tt_region(addr).is_none()
            || !crate::system::is_mpu_enabled()
    }

    /// SHCSR.MEMFAULTENA clear escalates to HardFault (silicon rule);
    /// priority gating/escalation runs through raise_sync. With delivery
    /// off this is a loud CPU halt like SVC/NOCP. Any stale deferred fault
    /// is discarded first (a synchronous raise supersedes it).
    fn raise_memmanage(&mut self, sys: &WasmSystem, mem: &mut FlatMemory, addr: u32, exec: bool) {
        let _ = crate::system::take_mpu_fault();
        // ARMv6-M strict: no MemManage vector / SHCSR.MEMFAULTENA — an
        // MPU denial (M0+ MPU is optional) escalates straight to
        // HardFault, MMFSR/MMFAR untouched.
        if self.m0_strict {
            self.raise_sync(sys, mem, -13);
            return;
        }
        let (bits, mar) = if exec {
            // IACCVIOL only: a fetch fault never writes MMFAR and never
            // sets MMARVALID (PM0214 §4.4.13/DUI 0553A MMFSR table:
            // "The processor has not written a fault address to the
            // MMAR"; rsemu `mpu_fault(Fetch)` far=None). S6 §227
            // class F latch half (rand019/062 fetches).
            (1 << 0, None)
        } else {
            (1 << 1, Some(addr)) // DACCVIOL + MMARVALID
        };
        // MMARVALID rides only with a written MMFAR (data faults).
        let bits = if mar.is_some() { bits | (1 << 7) } else { bits };
        crate::system::latch_memmanage_fault(sys, bits, mar);
        let shcsr = sys.p.read(sys, 0xE000ED24, 4);
        let irq = if shcsr & (1 << 16) != 0 { -12 } else { -13 };
        self.raise_sync(sys, mem, irq);
    }

    /// Load-class opcode test for the snapshot gate (bus faults can latch
    /// with every fault channel disarmed — unmapped data — and a precise
    /// load fault must preserve Rd). Opcode-only (no fetch): 16-bit load
    /// forms by top bits, wide loads by the F8/E8/EC/ED spaces (some
    /// stores slip in — a wasted snapshot on the cold path, never a
    /// missed load). Multi-loads (LDM/POP/LDRD/VLDM) are excluded by
    /// `multi_load_class` at each call site.
    fn is_load_class(op: u16, wide: bool) -> bool {
        if !wide {
            matches!(op & 0xF800, 0x4800 | 0x6800 | 0x7800 | 0x8800 | 0x9800)
                || (op & 0xF000) == 0x5000 // LDRSB/LDRSH imm+reg space
        } else {
            matches!(op & 0xFE00, 0xF800 | 0xE800 | 0xEC00 | 0xED00)
        }
    }

    /// Load-MULTIPLE classifier: a fault part-way binds what loaded
    /// (rsemu `correct_block_load`, DDI 0403E.b B1.5.10), so the snapshot
    /// restore must NOT run for these — PC rewind only. Mirrors the
    /// decoder's arm order (LDREX/STREX/TT nibbles claimed before LDRD).
    /// First-halfword only — every class above is decided by o1 bits.
    fn multi_load_class(op: u16, wide: bool) -> bool {
        if !wide {
            (op & 0xFE00) == 0xBC00 // POP
                || ((op & 0xF800) == 0xC800 && op & 0x0800 != 0) // LDMIA (L=1)
        } else {
            let o1 = op;
            // E8/E9 space only: the F8 load/store space shares bits[11:9]
            // and must not classify as LDM (0xF8B5 ldrh.w caught this).
            ((o1 & 0xF800) == 0xE800 && (o1 & 0x0E40) == 0x0800 && o1 & 0x0010 != 0) // LDM/POP.W (L=1)
                || ((o1 & 0xF800) == 0xE800
                    && (o1 & 0x0E40) == 0x0840
                    && o1 & 0x0010 != 0
                    && !matches!(o1 & 0x0FF0, 0x0840 | 0x0850 | 0x08C0 | 0x08D0)) // LDRD
                || ((o1 & 0xFE00) == 0xEC00 && o1 & 0x0010 != 0) // VLDM/VPOP (L=1)
        }
    }

    /// Restore the precise fault boundary recorded for the last executed
    /// instruction (see PreciseSnap) before a deferred fault raise stacks
    /// its frame: PC rewinds to the faulting instruction and, when a
    /// snapshot was taken, registers/IT/exclusive state return to their
    /// pre-instruction values (a precise load fault leaves Rd untouched;
    /// a dropped store keeps its dropped-write semantics). Skipped when
    /// an exception was taken during the instruction (`ipsr` moved) —
    /// the frame then belongs to that synchronous take, not this latch.
    /// Consumes the snapshot either way.
    fn apply_pend_precise(&mut self) {
        if self.pend_valid && self.ipsr == self.pend_ipsr {
            if let Some(s) = self.pend_snap.take() {
                self.regs = s.regs;
                self.it_cond = s.it_cond;
                self.it_mask = s.it_mask;
                self.it_n = s.it_n;
                self.it_idx = s.it_idx;
                self.it_pred = s.it_pred;
                self.excl_addr = s.excl_addr;
            }
            self.regs.r[15] = self.pend_pc | 1;
        }
        self.pend_snap = None;
        self.pend_valid = false;
    }

    pub fn run(&mut self, sys: &WasmSystem, mem: &mut FlatMemory, budget: u32) -> u32 {
        let mut done = 0;
        // Publish executed-instruction progress to the shared virtual clock
        // in small chunks, so model reads mid-step (polled timer counters,
        // watchdog edges) observe time advancing instead of a frozen count.
        // Chunked rather than per-instruction to keep the atomic off the
        // hottest path; the remainder flushes at step end. Model-side delta
        // bookkeeping (last_tick) partitions the interval exactly, so chunked
        // publishing neither gains nor loses ticks vs one batch.
        while done < budget {
            if self.fault.is_some() {
                break;
            }
            if self.sleeping {
                break;
            }
            // Debug halt (host-set between steps, or set by a
            // breakpoint/watchpoint inside the loop — those break
            // directly): a halted core runs nothing. Checked at slice
            // entry only (done==0): on the single-threaded wasm target
            // the host cannot set it mid-slice, and self-halts break
            // at their trip points below.
            if done == 0 && crate::debug_fabric::halted() {
                break;
            }
            let trace_on = TRACE_ON.load(Ordering::Relaxed);
            let tb_on = TB_ACTIVE.load(Ordering::Relaxed);
            // Deferred SecureFault (S4, see mem.rs mpu_deny): oldest
            // fault first, ahead of the MPU channel.
            if crate::system::secure_fault_pending() {
                if let Some((bits, addr)) = crate::system::take_secure_fault() {
                    self.apply_pend_precise();
                    self.raise_secure(sys, mem, bits, addr);
                    if self.fault.is_some() {
                        break;
                    }
                    continue;
                }
            }
            // Deferred MPU data fault from the previous instruction (see
            // mem.rs): raise before fetching the next one. Takes precedence
            // over new interrupt delivery (the fault is older).
            // Peek-then-take: three plain loads in the common no-fault
            // case instead of three atomic swaps (LOCK XCHG on x86); the
            // take still test-and-consumes, so semantics are identical.
            if crate::system::mpu_fault_pending() {
                if let Some((addr, exec)) = crate::system::take_mpu_fault() {
                    self.apply_pend_precise();
                    self.raise_memmanage(sys, mem, addr, exec);
                    // raise_memmanage either takes an exception (continues
                    // below) or records a loud halt (breaks next check).
                    if self.fault.is_some() {
                        break;
                    }
                    continue;
                }
            }
            // Same channel for CCR.UNALIGN_TRP: latch UNALIGNED and raise
            // through the UsageFault/HardFault routing (UsageFaults carry
            // no fault address register, so only presence matters).
            if crate::system::align_fault_pending() {
                if crate::system::take_align_fault().is_some() {
                    self.apply_pend_precise();
                    // ARMv6-M strict: no UsageFault vector / UNALIGNED
                    // latch — straight to HardFault. (usage_target's
                    // other callers are 32-bit-only arms the exec32
                    // gate already rejects in strict mode.)
                    if self.m0_strict {
                        self.raise_sync(sys, mem, -13);
                        if self.fault.is_some() {
                            break;
                        }
                        continue;
                    }
                    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
                    sys.p.write(sys, 0xE000ED28, 4, cfsr | (1 << 24));
                    self.raise_sync(sys, mem, Self::usage_target(sys));
                    if self.fault.is_some() {
                        break;
                    }
                    continue;
                }
            }
            // Deferred wild access (data path, or a straddling/o2 fetch the
            // pre-check below could not see): raise with the latched class.
            // A deferred FETCH refusal into default-XN space (or an
            // MPU-denied fetch) is MemManage, not BusFault (S6 §227
            // class F; see `fetch_denied_memmanage`).
            if crate::system::bus_fault_pending() {
                if let Some((addr, exec)) = crate::system::take_bus_fault() {
                    self.apply_pend_precise();
                    if exec && self.fetch_denied_memmanage(sys, addr) {
                        self.raise_memmanage(sys, mem, addr, true);
                    } else {
                        self.raise_bus(sys, mem, addr, exec);
                    }
                    if self.fault.is_some() {
                        break;
                    }
                    continue;
                }
            }
            // MDMA linked-list fetch queued by a previous instruction's
            // ISR-read latch: service_sync_dma drains the descriptor
            // fetch (guest-RAM read + next block stage/copy) here so
            // read-only poll loops progress without a peripheral
            // store. One relaxed peek in the common case.
            if crate::system::mdma_link_pending() || crate::system::gpdma_link_pending()
                || crate::system::alif_usb_job_pending() || crate::system::usb_host_dma_pending()
                // SDIO TX wire window elapsed (hint published at arm):
                // drain at this instruction boundary so TC/DATAEND pend
                // phase tracks wire time, not the JS chunk boundary.
                || crate::system::instruction_count() >= crate::system::sdio_dma_next_due() {
                mem.service_sync_dma();
            }
            let pc = self.regs.r[15] & !1;
            if trace_on {
                TRACE_BUF.lock().unwrap().push(pc);
            }
            // Precise fault on a wild fetch: raise before executing
            // anything (a deferred dummy-NOP would advance PC and let the
            // re-fault clobber BFAR). Class by permission first
            // (rsemu `fetch_tz` order, MIT): TrustZone attribution
            // (INVEP/INVTRAN), then MPU/default-map execute permission
            // (denied => MemManage IACCVIOL, S6 §227 class F), else the
            // bus refusal is a BusFault IBUSERR.
            if !mem.is_mapped(pc) {
                if self.tz && self.v8m {
                    let sf = sys.p.tz_attribution(pc).and_then(|a| {
                        if self.secure && a.ns {
                            Some(1u32 << 4) // INVTRAN
                        } else if !self.secure && !a.ns && !a.nsc {
                            Some(1u32 << 0) // INVEP
                        } else {
                            None
                        }
                    });
                    if let Some(bits) = sf {
                        self.raise_secure(sys, mem, bits, None);
                        if self.fault.is_some() {
                            break;
                        }
                        continue;
                    }
                }
                if self.fetch_denied_memmanage(sys, pc) {
                    self.raise_memmanage(sys, mem, pc, true);
                } else {
                    self.raise_bus(sys, mem, pc, true);
                }
                if self.fault.is_some() {
                    break;
                }
                continue;
            }
            // Debug breakpoint (host or guest-programmed FPB): halt
            // BEFORE executing the instruction at pc — the run loop
            // stops with PC reading the breakpoint address. One
            // relaxed atomic when disarmed (BP_ARMED gate inside).
            if crate::debug_fabric::check_breakpoint(pc) {
                break;
            }
            // ART-lite fetch accounting (interpreter path only): when the
            // fetch crosses into a 128-bit flash line that is neither the
            // buffered line nor the prefetched next line, charge LATENCY
            // wait-state cycles (flushed into INSTRUCTION_COUNT by
            // publish_cycles at the chunk boundaries). Hits are free;
            // the prefetched line exists only under PRFTEN. ICEN is not
            // modeled distinctly in v1 (the line buffer + prefetch buffer
            // behave the same either way; only the cache array differs,
            // and there is no data cache at all — D-cache effects are out
            // of scope, data reads never stall). Translated blocks
            // (tb_*) never pass through here and pay no ART stalls.
            // Fast path: sequential flash fetches cost one compare
            // (line == art_line); the ACR mirror atomic loads only on a
            // line change. LATENCY=0 charges nothing, so the reset state
            // is bit-identical to having no ART model at all.
            let line = pc >> 4;
            if line != self.art_line && pc >= ART_FLASH_MIN && pc < ART_FLASH_MAX {
                if line == self.art_next {
                    self.art_line = line;
                    self.art_next = if crate::system::flash_acr() & (1 << 8) != 0 { line.wrapping_add(1) } else { ART_INVALID };
                } else {
                    let acr = crate::system::flash_acr();
                    let lat = acr & 0xF;
                    if lat != 0 {
                        self.art_stall_cycles += lat as u64;
                    }
                    self.art_line = line;
                    self.art_next = if acr & (1 << 8) != 0 { line.wrapping_add(1) } else { ART_INVALID };
                }
            }
            let op = mem.fetch16(pc);
            let l = thumb::len(op);
            // Precise instruction-fetch XN check (MPU-enabled only; state
            // is clean here so violations raise synchronously, unlike the
            // deferred data path). Covers both halfwords of wide insns.
            let mpu_on = crate::system::is_mpu_enabled();
            if mpu_on {
                let bad = sys.p.mpu_check(pc, 2, false, true).is_some()
                    || (l == 4 && sys.p.mpu_check(pc.wrapping_add(2), 2, false, true).is_some());
                if bad {
                    self.raise_memmanage(sys, mem, pc, true);
                    if self.fault.is_some() {
                        break;
                    }
                    continue;
                }
            }
            // S4 fetch attribution (rsemu fetch_insn_tz, MIT): Secure
            // fetching NS memory is INVTRAN; NS fetching Secure non-NSC
            // memory is INVEP — an SG veneer (wholly NSC, two halfwords)
            // is the only NS->Secure fetch allowed, so both halfwords
            // of a wide fetch are checked.
            if self.tz && self.v8m {
                let sf = sys.p.tz_attribution(pc).and_then(|a| {
                    if self.secure && a.ns {
                        Some(1u32 << 4) // INVTRAN
                    } else if !self.secure && !a.ns && !a.nsc {
                        Some(1u32 << 0) // INVEP
                    } else {
                        None
                    }
                }).or_else(|| {
                    if l == 4 && !self.secure {
                        sys.p.tz_attribution(pc.wrapping_add(2)).and_then(|a| {
                            if !a.ns && !a.nsc { Some(1u32 << 0) } else { None }
                        })
                    } else {
                        None
                    }
                });
                if let Some(bits) = sf {
                    self.raise_secure(sys, mem, bits, None);
                    if self.fault.is_some() {
                        break;
                    }
                    continue;
                }
            }
            // GTZC fetch gate (RM0456 §5.4.2, gtzc.rs): SAU fetch
            // attribution passed above; the MPCBB/TZSC fabric decides
            // execution permission next. NS fetch from a SEC SRAM
            // block and S fetch from an NS block are bus errors + flag
            // (fetch always faults, SRWILADIS or not); unprivileged
            // fetch from a PRIV block is a bus error with no flag;
            // fetch from a securable peripheral faults likewise.
            // Synchronous precise raise at this PC (the dummy fetch
            // above is discarded, like the XN/SAU arms).
            if self.tz && self.v8m && crate::system::gtzc_enforcement() {
                use crate::peripherals::gtzc::GtzcVerdict;
                if let GtzcVerdict::Fault { flag } =
                    sys.p.gtzc_judge(pc, l as u32, false, true)
                {
                    if let Some((inst, reg, bit)) = flag {
                        sys.p.gtzc_raise(inst, reg, bit);
                    }
                    self.raise_bus(sys, mem, pc, true);
                    if self.fault.is_some() {
                        break;
                    }
                    continue;
                }
            }
            // Precise-deferred-fault snapshot (S6 class 2): copy the
            // pre-instruction boundary when a data fault can latch here
            // (MPU/tz/unalign armed) or the opcode is a load class (bus
            // faults latch unarmed, and Rd must survive them). Multi-loads
            // and fused groups keep PC-rewind only (see PreciseSnap). The
            // unarmed non-load path pays only the `pend_*` stores after
            // exec — no copy, no extra atomics beyond the ones above.
            let ipsr_before = self.ipsr;
            let fault_armed = mpu_on
                || (self.tz && self.v8m)
                || crate::system::unalign_trp();
            let snap_now = fault_armed || Self::is_load_class(op, l == 4);
            let prec_snap = if snap_now && !Self::multi_load_class(op, l == 4) {
                Some(PreciseSnap {
                    regs: self.regs,
                    it_cond: self.it_cond,
                    it_mask: self.it_mask,
                    it_n: self.it_n,
                    it_idx: self.it_idx,
                    it_pred: self.it_pred,
                    excl_addr: self.excl_addr,
                    ipsr: self.ipsr,
                })
            } else {
                None
            };
            // Fused hot loops (see thumb::fused_spin/fused_poll/fused_memcpy): multiple
            // members in one dispatch on measured shapes. Bail to the
            // normal path on any mismatch (zero behavioral delta when
            // bailing). Fused members skip bank sync (r13 untouched —
            // exact); delivery below still runs once per fused step like
            // every other step.
            // Guard order: opcode mask first (cheapest, filters ~everything;
            // the atomic + call below run only on SUBS-imm8 / LDR-imm).
            // Fused members return their instruction count (spin 2, poll
            // 3, memcpy 4), else 0. done/cycles scale by it — the chunk publisher
            // and model clock stay exact.
            // ARMv6-M strict: only the pure-16-bit fusions run (spin /
            // poll / selfbranch-16 — every member is a legal Thumb-1
            // encoding the strict interpreter executes identically;
            // §313 strict16 TB precedent). Wide shapes stay off under
            // strict: memcntdn (CMP.W), memcpy (wide LDRB/STRB), delay
            // (BL leaves + wide tails), audioloop (LDRH.W) and the
            // generic backedge (may scan wide bodies).
            let fused_n = if self.v8m
                || crate::debug_fabric::fusions_off()
            {
                // Debug fabric armed (or single-stepping): fusions
                // would skip breakpoint PCs / watched accesses and
                // overrun a 1-instruction step — interpret exactly.
                0
            } else if (op & 0xF800) == 0x3800
                && self.it_n == 0
                && !self.it_pred
                && !trace_on
            {
                thumb::fused_spin(self, sys, mem, pc, op)
            } else if (op & 0xF800) == 0x6800
                && self.it_n == 0
                && !self.it_pred
                && !trace_on
            {
                if self.m0_strict {
                    // strict16: poll triple only (audioloop carries
                    // LDRH.W wide loads).
                    thumb::fused_poll(self, sys, mem, pc, op)
                } else {
                    // Audio sample loop first (poll triple + body bulk);
                    // any shape mismatch falls back to the poll triple.
                    let n = thumb::fused_audioloop(self, sys, mem, pc, op, budget.saturating_sub(done));
                    if n > 0 {
                        n
                    } else {
                        thumb::fused_poll(self, sys, mem, pc, op)
                    }
                }
            } else if (op & 0xF800) == 0x9800
                && !self.m0_strict
                && self.it_n == 0
                && !self.it_pred
                && !trace_on
                && !tb_on
            {
                thumb::fused_memcntdn(self, sys, mem, pc, op, budget.saturating_sub(done))
            } else if ((op & 0xF800) == 0xE000 || (op & 0xF000) == 0xD000)
                && self.it_n == 0
                && !self.it_pred
                && !trace_on
            {
                // Self-branch spin (`b .` / taken B.cond -> own address):
                // bulk-charged iterations, state exact by construction.
                thumb::fused_selfbranch(self, sys, mem, pc, op, budget.saturating_sub(done))
            } else if (op & 0xF800) == 0xF800
                && op < 0xFA00
                && (op >> 4) & 0xF == 1
                && !self.m0_strict
                && self.it_n == 0
                && !self.it_pred
                && !trace_on
            {
                thumb::fused_memcpy(self, sys, mem, pc, op, budget.saturating_sub(done))
            } else if (op & 0xF800) == 0xF000
                && !self.m0_strict
                && self.it_n == 0
                && !self.it_pred
                && !trace_on
            {
                // Arduino delay() tail (BL leaf / BL leaf / SUBS / CMP /
                // BCC): fused_delay rejects non-BL F000 shapes on its
                // first fetch (wide ALU o2[15]=0, B.W o2[15:14]=10);
                // the fallback covers the wide self-branch spin.
                let n = thumb::fused_delay(self, sys, mem, pc, op, budget.saturating_sub(done));
                if n > 0 {
                    n
                } else {
                    thumb::fused_selfbranch(self, sys, mem, pc, op, budget.saturating_sub(done))
                }
            } else {
                0
            };
            let prev_done = done;
            let ok = if fused_n > 0 {
                done += fused_n;
                self.cycles += fused_n as u64;
                true
            } else if l == 2 {
                thumb::exec16(self, sys, mem, op, pc)
            } else {
                let o2 = mem.fetch16(pc + 2);
                thumb::exec32(self, sys, mem, op, o2, pc)
            };
            if !ok {
                if self.fault.is_none() {
                    self.fault = Some(CpuFault { pc, op1: op, op2: 0, len: 2 });
                }
                break;
            }
            // Record this instruction's precise boundary for the loop-top
            // deferred raise (survives slice ends via the Cpu fields).
            // Fused groups rewind PC only: their internal iterations have
            // no single pre-state to restore.
            self.pend_snap = if fused_n == 0 { prec_snap } else { None };
            self.pend_pc = pc;
            self.pend_ipsr = ipsr_before;
            self.pend_valid = true;
            // Fused steps already added done/cycles above; the normal tail
            // (count/bank-sync/cycle) runs only for unfused instructions.
            // The fused members provably leave r13 untouched, so skipping
            // the bank sync is exact, not an optimization shortcut.
            if fused_n == 0 {
                done += 1;
            }
            // Debug watchpoint latched by this instruction's data
            // accesses (mem.rs entry hooks): halt now — the access
            // has completed (silicon DWT semantics), PC points at the
            // next instruction, the trip log holds the access address
            // and this instruction's PC. Fusions are off while armed,
            // so done/pc accounting here is exact.
            if crate::debug_fabric::watch_trip_pending() {
                if let Some((waddr, wcode)) = crate::debug_fabric::take_watch_trip() {
                    crate::debug_fabric::trip_watch(waddr, wcode, pc);
                    break;
                }
            }
            // Publish the virtual clock for every 16-instruction boundary
            // crossed by this step. The old per-16 check (`done & 15 == 0`)
            // was exact only for the 1-2-3-4-instruction fusions; a bulk
            // memcpy dispatch charges thousands at once and would skip
            // boundaries (the model clock would lag the guest). Delta form
            // is exact for any fused_n, including 0.
            let cross = (done >> 4).wrapping_sub(prev_done >> 4);
            if cross > 0 {
                self.publish_cycles(cross as u64 * 16);
                // Mid-step SysTick pend (DHT22/micros() fix): the JS
                // driver only runs System::tick() between step slices,
                // so without this check VAL/CYCCNT advance mid-slice
                // while the HAL tick stays stale — the guest's
                // getCurrentMicros() m0/m1 guard then misreads by ~1ms
                // and sub-100us bit timing sees garbage. Checking here
                // pends within <=16 instructions of the true boundary
                // (bulk fused charges check once per dispatch, still
                // far inside a slice), and the per-instruction delivery
                // below takes it immediately. Gated on deliver_irqs:
                // with delivery off the ISR can never run mid-slice
                // anyway, and System::tick()'s step-end check keeps
                // the old behavior bit-identical (polling firmware
                // pays only the predictable branch). When unarmed,
                // maybe_set is one Option check + one atomic load.
                // NOT full sys.tick(): no peripheral sweep per 16 insns.
                if self.deliver_irqs {
                    // WB-layout I2C IRQ bus-time deferral lands here (not
                    // just at step-end tick): per-byte latency must stay
                    // ~I2C_IRQ_DELAY instructions regardless of JS step
                    // size, or multi-byte interrupt transfers overrun
                    // the guest's dyntimeo budget (PX4 FMUv6x at24c).
                    crate::system::i2c_drain_due_irqs(sys);
                    self.nvic_cell(sys).borrow_mut().maybe_set_systick_intr_pending();
                    // Cycle-point TIM sweeps (§328): advance timers when
                    // their next IRQ event is due (hint-gated, one atomic
                    // load in the common case) instead of only at
                    // step-end System::tick sweeps.
                    if crate::system::instruction_count() >= crate::system::tim_next_due() {
                        sys.advance_timers_due();
                    }
                }
                // SDIO TX wire-due drain (deliver-off polling guests
                // too: DATAEND must latch in-step for STA polls):
                // one relaxed hint load in the common case; the arm
                // inside service_sync_dma re-checks the window and
                // recomputes the hint, so an early wake cannot spin.
                if crate::system::instruction_count() >= crate::system::sdio_dma_next_due() {
                    mem.service_sync_dma();
                }
            }
            // Keep the inactive... no — keep the CURRENT stack bank in sync
            // with r13 after every thread-mode instruction. PUSH/POP/ADD-SP
            // and LDM/STM writeback move r13 directly; without this the bank
            // goes stale and the next `mrs psp` (PendSV context switch) saves
            // r4-r11 at the wrong address, stranding the live stack (this
            // wedged FreeRTOS: high_top saved as stale_psp-32). Handler mode
            // (ipsr != 0) is skipped: take_exception/exception_return manage
            // the banks explicitly there, and r13 == MSP throughout.
            if fused_n == 0 {
                if self.ipsr == 0 {
                    if self.regs.control & 2 != 0 {
                        self.regs.psp = self.regs.r[13];
                    } else {
                        self.regs.msp = self.regs.r[13];
                    }
                }
                self.cycles += 1;
            }
            // Inline interrupt delivery with priority preemption (no ISR
            // pump needed): after every instruction, take the best pending
            // exception that is enabled, unmasked, and urgent enough to
            // preempt — in thread mode or nested inside a handler. Stacking
            // is exact, so the mid-`str` PENDSVSET hazard of AGENTS.md §9
            // cannot occur — the store completes, PC advances, then we
            // stack the next PC.)
            // Hot-path shape: deliver_irqs is false for polling firmware
            // (DOOM, eth_http) so this is one predictable branch; when on,
            // any_pending() (one u128 compare) skips the full priority
            // scan in the common nothing-pending case. Per-core cell
            // since phase 2: the global ANY_PENDING mirror is published
            // by whichever NVIC mutated last (a CPU2 pend/clear would
            // clobber CPU1's pending truth), so the gate reads this
            // core's own cell — one RefCell borrow, only when delivery
            // is on. Both gates are required: skipping the scan on
            // deliver_off alone still pays select_pending's
            // borrow+walk for every IRQ-driven firmware.
            // A deferred data fault latched by this instruction is OLDER
            // than any pending IRQ: skip delivery so the loop-top raise
            // stacks the precise frame first (S6 class 2 precedence).
            // Probes run only under delivery (short-circuit), so polling
            // firmware pays nothing here.
            let pend_any = self.deliver_irqs
                && !crate::system::secure_fault_pending()
                && !crate::system::mpu_fault_pending()
                && !crate::system::align_fault_pending()
                && !crate::system::bus_fault_pending()
                && self.nvic_cell(sys).borrow().any_pending();
            if pend_any {
                if let Some((irq, ns_inst)) = self.select_pending_inst(sys) {
                    // Bind first: `if let` would extend the borrow_mut guard
                    // through the body and take_exception would re-borrow.
                    self.nvic_cell(sys).borrow_mut().take_pending_inst(irq, ns_inst);
                    self.take_exception_inst(sys, mem, irq, ns_inst);
                }
            }
        }
        self.publish_cycles((done & 15) as u64);
        done
    }

    /// Publish executed cycles (+ pending ART stall cycles) to the shared
    /// virtual clock, scaled by the oscillator ppm
    /// (`system::clock_ppm`, default 0). The fractional remainder carries
    /// across publishes, so the long-run rate is exact:
    /// published_total = floor(raw_total * (1e6 + ppm) / 1e6). With
    /// ppm=0, no stalls and no carry this is exactly the old
    /// `INSTRUCTION_COUNT.fetch_add(inst_delta)` — bit-identical.
    /// Executed-instruction accounting (`done`, `self.cycles`, step
    /// budgets) never sees stalls or ppm; only the cycle clock does.
    fn publish_cycles(&mut self, inst_delta: u64) {
        let raw = inst_delta + std::mem::take(&mut self.art_stall_cycles);
        let ppm = crate::system::clock_ppm() as i64;
        if ppm == 0 && self.ppm_carry == 0 {
            if raw != 0 {
                crate::system::INSTRUCTION_COUNT.fetch_add(raw, Ordering::Relaxed);
            }
            return;
        }
        let scale = (1_000_000 + ppm).max(0);
        let total = raw as i64 * scale + self.ppm_carry;
        let published = total.div_euclid(1_000_000);
        self.ppm_carry = total.rem_euclid(1_000_000);
        if published > 0 {
            crate::system::INSTRUCTION_COUNT.fetch_add(published as u64, Ordering::Relaxed);
        }
    }

    /// ART-lite charge for ONE instruction fetch at `pc` — the exact
    /// state machine of the run-loop fetch hook above (line == buffered
    /// line is free; the prefetched next line is free under PRFTEN and
    /// re-arms prefetch; any other in-window line charges LATENCY and
    /// re-arms). State (art_line/art_next) updates even at LATENCY=0 so
    /// a later ACR write sees the same buffered/prefetched lines the
    /// interpreter would have. Fetches outside the flash window are
    /// no-ops (state untouched), matching the loop-top gate.
    ///
    /// The run loop inlines this for the entry fetch of every dispatch.
    /// Fused paths call it for the fetches they execute internally
    /// (their entry fetch was already charged at the loop top), and the
    /// TB driver seeds/saves the same state around translated runs
    /// (lib.rs get/set_art_state), so all three execution engines share
    /// ONE ART state machine and charge the same stall total for the
    /// same fetch sequence.
    pub(crate) fn art_fetch(&mut self, pc: u32) {
        if pc < ART_FLASH_MIN || pc >= ART_FLASH_MAX {
            return;
        }
        let line = pc >> 4;
        if line == self.art_line {
            return;
        }
        if line == self.art_next {
            self.art_line = line;
            self.art_next = if crate::system::flash_acr() & (1 << 8) != 0 { line.wrapping_add(1) } else { ART_INVALID };
        } else {
            let acr = crate::system::flash_acr();
            let lat = acr & 0xF;
            if lat != 0 {
                self.art_stall_cycles += lat as u64;
            }
            self.art_line = line;
            self.art_next = if acr & (1 << 8) != 0 { line.wrapping_add(1) } else { ART_INVALID };
        }
    }

    /// Charge `iters` repetitions of the fixed fetch sequence `pcs`
    /// (instruction-start PCs, in order). Bulk fusions (memcpy,
    /// stack-counter) execute thousands of identical iterations in one
    /// dispatch; simulating every fetch would cost ~5 compares per
    /// iteration even at LATENCY=0. Instead simulate until the
    /// iteration-start ART state repeats (the reachable state space is
    /// the handful of (line, next) pairs the sequence itself produces,
    /// so this converges in a few iterations), then skip whole cycles
    /// arithmetically — a repeated start state returns to itself after
    /// one cycle by definition, so the end state after skipping is
    /// exact — and simulate the remainder directly. Assumes the ACR
    /// mirror is constant across the span (true for every real shape:
    /// a mid-span ACR store would have to be a data write to the FLASH
    /// ACR from inside the fused body).
    pub(crate) fn art_fetch_seq(&mut self, pcs: &[u32], iters: u32) {
        if iters == 0 || pcs.is_empty() {
            return;
        }
        let mut starts: Vec<(u32, u32)> = Vec::new();
        let mut stalls: Vec<u64> = Vec::new();
        let mut done: u32 = 0;
        while done < iters {
            let st = (self.art_line, self.art_next);
            if let Some(j) = starts.iter().position(|&s| s == st) {
                let cyc_len = done - j as u32;
                if cyc_len > 0 {
                    let cyc_stall: u64 = stalls[j..].iter().sum();
                    let rem = iters - done;
                    let full = rem / cyc_len;
                    if full > 0 {
                        self.art_stall_cycles += cyc_stall * full as u64;
                        done += full * cyc_len;
                        // Simulate the (<cyc_len) remainder directly:
                        // clear the table so detection cannot re-fire
                        // with full==0 (the remainder is shorter than
                        // one cycle, so no start state can repeat).
                        starts.clear();
                        stalls.clear();
                        continue;
                    }
                }
            }
            starts.push(st);
            let before = self.art_stall_cycles;
            for &pc in pcs {
                self.art_fetch(pc);
            }
            stalls.push(self.art_stall_cycles - before);
            done += 1;
        }
    }
}
