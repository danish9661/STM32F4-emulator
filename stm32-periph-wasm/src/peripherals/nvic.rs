use crate::system::{System, INSTRUCTION_COUNT};
use std::sync::atomic::Ordering;
use super::Peripheral;

const IRQ_COUNT: usize = 512; // N6 vectors reach 472+ (UTIMER CMP0/1/OVF); H7 tops at 149
/// Model CAPACITY (bitmap sizing) — not every chip's implemented line
/// count. Per-map implemented counts live on `Nvic::irq_count`
/// (SVD-derived in `Peripherals::from_svd`; the §147 widening to this
/// capacity must not let F4-class firmware pend/enable nonexistent
/// IRQs through STIR/ISER/ISPR — the `stir_pends_and_gates` pin).
pub(crate) const NVIC_IRQ_COUNT: usize = IRQ_COUNT;
const IRQ_OFFSET: i32 = 16;
const REG_WORDS: usize = (IRQ_COUNT + 31) / 32;
const PEND_WORDS: usize = (IRQ_COUNT + 16 + 127) / 128;

pub mod irq {
    pub const SVC: i32 = -5;
    pub const PENDSV: i32 = -2;
    pub const SYSTICK: i32 = -1;
}

#[derive(Clone)]
pub struct Nvic {
    /// Implemented external-IRQ count for this map (lines 0..count
    /// exist). Defaults to the 512-line capacity (minimal/dummy maps
    /// and the AE3 stand-in, whose UTIMER lines 467/469/472 no SVD
    /// interrupt list carries); `from_svd` narrows it per chip from
    /// the SVD interrupt census (F407: 90, H7: 150, N657: 195).
    /// Guest-visible surfaces gate on it — STIR pends nothing at or
    /// above the count, ISER/ICER/ISPR/ICPR/IABR/ITNS words mask to
    /// the implemented bits (RAZ/WI beyond), IPR bytes read 0 beyond.
    pub irq_count: usize,
    pub systick_period: Option<u32>,
    pub last_systick_trigger: u64,
    /// SysTick CSR COUNTFLAG: set when the counter reaches 0 (the fire
    /// below), cleared by a CSR read (silicon read-to-clear).
    pub systick_countflag: bool,
    /// Instruction count at which COUNTFLAG was last cleared by a CSR
    /// read. The live phase derivation in the SysTick read arm would
    /// otherwise re-derive the flag on a second read at the same count
    /// (possible in tests / frozen-clock probes); suppressing only at
    /// the exact clear count keeps read-to-clear exact while letting a
    /// later fire re-set it (the fire advances the count).
    pub systick_cf_cleared_at: u64,
    /// Pending bitmap, 128-bit words: bit (16+irq) in
    /// pending[bit/128]. PEND_WORDS words cover IRQ -16..511.
    /// S4/S5c note: enable/priority of external IRQs stay ABSOLUTE (one
    /// set); the STATE an external IRQ targets comes from `itns` —
    /// rsemu's design exactly. The six banked system exceptions
    /// (HardFault, MemManage, UsageFault, SVCall, PendSV, SysTick) have
    /// no ITNS bit and, since S5c, split pending/active/priority per
    /// security state (`ns_pending`/`ns_active`/`ns_priority` below);
    /// each instance targets its own state.
    pending: [u128; PEND_WORDS],
    in_interrupt: bool,
    enable: [u32; REG_WORDS],
    pending_reg: [u32; REG_WORDS],
    active: [u32; REG_WORDS],
    priority: [u8; IRQ_COUNT],
    /// NVIC_ITNS (S4, slot offset 0x280 on ARMv8-M): bit set = the IRQ
    /// targets Non-secure state. Reset 0 (everything Secure, silicon).
    itns: [u32; REG_WORDS],
    /// S5c (rsemu `Sys::ns_pending`, MIT): pending bits of the Non-secure
    /// instances of the six banked system exceptions (HardFault,
    /// MemManage, UsageFault, SVCall, PendSV, SysTick), by exception
    /// number (3/4/6/11/14/15). `pending` holds the Secure instances and
    /// everything not banked; external-IRQ pendings stay absolute
    /// (their target state comes from `itns`, exactly as rsemu keeps
    /// them). Live only under the TrustZone tier; with it off the
    /// routing below degenerates to the single-instance behavior.
    ns_pending: u32,
    /// S5c (rsemu `Sys::ns_active`): active bits of the Non-secure
    /// banked instances, same numbering. The Secure instances' active
    /// bits live in `sys_active`.
    ns_active: u32,
    /// S5c: active bits of the Secure banked instances (incl. exc 3
    /// HardFault), by exception number. Composed into SHCSR views by
    /// the SCB model (rsemu `shcsr_view`).
    sys_active: u32,
    /// S5c (rsemu `Sys::ns_priority`): priorities of the Non-secure
    /// instances of the banked exceptions (SHPR1_NS..3_NS), by
    /// exception number. The Secure instances' bytes stay in the SCB
    /// model's SHPR words (this tree's pre-S5c home); external-IRQ
    /// priorities stay the single absolute `priority` array.
    ns_priority: [u8; 16],
    /// SysTick fire bank for the other security state (S4): swapped with
    /// the live fields on every transition (rsemu swaps CSR/RVR/CVR;
    /// the register file itself banks in systick.rs).
    systick_period_ns: Option<u32>,
    /// TICKINT mirrors (CSR bit1) for the live + banked SysTick:
    /// silicon pends the exception only when TICKINT=1 (a polled
    /// SysTick — TF-M BL2's HAL_GetTick VAL polling with TICKINT=0 —
    /// must never take the exception; found by the TF-M probe).
    pub systick_tickint: bool,
    systick_tickint_ns: bool,
    last_systick_trigger_ns: u64,
    systick_countflag_ns: bool,
    systick_cf_cleared_at_ns: u64,
}

impl Default for Nvic {
    fn default() -> Self {
        Self {
            irq_count: IRQ_COUNT,
            systick_period: None,
            last_systick_trigger: 0,
            systick_countflag: false,
            systick_cf_cleared_at: u64::MAX,
            pending: [0; PEND_WORDS],
            in_interrupt: false,
            enable: [0; REG_WORDS],
            pending_reg: [0; REG_WORDS],
            active: [0; REG_WORDS],
            priority: [0; IRQ_COUNT],
            itns: [0; REG_WORDS],
            ns_pending: 0,
            ns_active: 0,
            sys_active: 0,
            ns_priority: [0; 16],
            systick_period_ns: None,
            systick_tickint: false,
            systick_tickint_ns: false,
            last_systick_trigger_ns: 0,
            systick_countflag_ns: false,
            systick_cf_cleared_at_ns: u64::MAX,
        }
    }
}

impl Nvic {
    /// Map irq to pending_reg index (IRQ-based, no offset)
    fn irq_reg_idx(irq: i32) -> Option<(usize, u32)> {
        if irq < 0 { return None; }
        let idx = (irq as usize) / 32;
        let mask = 1u32 << (irq as usize % 32);
        if idx >= REG_WORDS { None } else { Some((idx, mask)) }
    }

    /// Set the implemented external-IRQ count for this map (clamped
    /// to the 512-line capacity). Called by `from_svd` with the SVD
    /// interrupt census; see the `irq_count` field doc.
    pub fn set_irq_count(&mut self, n: usize) {
        self.irq_count = n.clamp(1, IRQ_COUNT);
    }

    /// Whether external IRQ `irq` exists on this map.
    pub fn irq_implemented(&self, irq: i32) -> bool {
        irq >= 0 && (irq as usize) < self.irq_count
    }

    /// Implemented-bits mask for ISER-style register word `word`
    /// (word w covers IRQs w*32..w*32+31): whole words beyond the
    /// count are 0 (RAZ/WI), the partial word keeps only its
    /// implemented low bits.
    fn word_mask(&self, word: usize) -> u32 {
        let base = word * 32;
        if base >= self.irq_count {
            0
        } else if base + 32 <= self.irq_count {
            u32::MAX
        } else {
            (1u32 << (self.irq_count - base)) - 1
        }
    }

    fn pend_idx(irq: i32) -> (usize, u128) {
        let bit = (IRQ_OFFSET + irq) as u32;
        ((bit / 128) as usize, 1u128 << (bit % 128))
    }
    fn pend_set(&mut self, irq: i32) {
        let (i, mask) = Self::pend_idx(irq);
        self.pending[i] |= mask;
    }
    fn pend_clear(&mut self, irq: i32) {
        let (i, mask) = Self::pend_idx(irq);
        self.pending[i] &= !mask;
    }
    fn pend_clear_bit(&mut self, bit: u32) {
        self.pending[(bit / 128) as usize] &= !(1u128 << (bit % 128));
    }
    fn pend_any(&self) -> bool {
        self.pending.iter().any(|&w| w != 0) || self.ns_pending != 0
    }

    /// S5c: exception number (irq+16) of a banked system exception, or
    /// None. The six banked exceptions are HardFault(3), MemManage(4),
    /// UsageFault(6), SVCall(11), PendSV(14), SysTick(15) — rsemu
    /// `BANKED_EXCEPTIONS` (MIT). NMI/BusFault/SecureFault/DebugMon and
    /// all external IRQs exist once (absolute).
    pub fn banked_exc_num(irq: i32) -> Option<u32> {
        match irq {
            -13 => Some(3),
            -12 => Some(4),
            -10 => Some(6),
            -5 => Some(11),
            -2 => Some(14),
            -1 => Some(15),
            _ => None,
        }
    }

    /// S5c: whether `irq` is one of the six banked system exceptions.
    pub fn is_banked_exc(irq: i32) -> bool {
        Self::banked_exc_num(irq).is_some()
    }

    /// S5c: the instance a state-less pend/clear targets under the
    /// TrustZone tier: the Non-secure instance when the PE is in
    /// Non-secure state, else the Secure one (rsemu `pend(e, secure)`
    /// with `secure` = current state). External IRQs are never banked,
    /// so this reads false for them and the absolute path runs.
    fn pend_targets_ns(irq: i32) -> bool {
        Self::is_banked_exc(irq)
            && crate::system::tz_active()
            && !crate::system::current_secure()
    }

    /// S5c: pend (`on`) or clear the given instance of `irq` (DDI 0553
    /// `SetPending`). For banked exceptions `ns` selects the instance;
    /// for everything else the absolute pending bit is used.
    pub fn pend_inst(&mut self, irq: i32, ns: bool, on: bool) {
        // Nonexistent external lines cannot pend/clear (per-map count).
        if irq >= 0 && !self.irq_implemented(irq) {
            return;
        }
        if let Some(exc) = Self::banked_exc_num(irq) {
            if ns && crate::system::tz_active() {
                if on {
                    self.ns_pending |= 1 << exc;
                } else {
                    self.ns_pending &= !(1 << exc);
                }
            } else if on {
                self.pend_set(irq);
            } else {
                self.pend_clear(irq);
            }
        } else if on {
            self.pend_set(irq);
            if let Some((idx, mask)) = Self::irq_reg_idx(irq) {
                self.pending_reg[idx] |= mask;
            }
        } else {
            self.pend_clear(irq);
            if let Some((idx, mask)) = Self::irq_reg_idx(irq) {
                self.pending_reg[idx] &= !mask;
            }
        }
        self.publish_any_pending();
    }

    /// S5c: whether the given instance of `irq` is pending (for banked
    /// exceptions; the absolute bit for everything else).
    pub fn irq_pending_inst(&self, irq: i32, ns: bool) -> bool {
        if ns && crate::system::tz_active() {
            if let Some(exc) = Self::banked_exc_num(irq) {
                return self.ns_pending & (1 << exc) != 0;
            }
        }
        self.irq_pending(irq)
    }

    /// S5c: Non-secure banked-instance pending bitmap (by exception
    /// number) for the CPU's instance-aware selection.
    pub fn ns_pending_bits(&self) -> u32 {
        self.ns_pending
    }

    /// S5c: mark (`on`) or clear the active bit of one banked instance
    /// (DDI 0553 `SetActive`); external IRQs use `active` as before.
    pub fn activate_inst(&mut self, irq: i32, ns: bool, on: bool) {
        if let Some(exc) = Self::banked_exc_num(irq) {
            if ns && crate::system::tz_active() {
                if on {
                    self.ns_active |= 1 << exc;
                } else {
                    self.ns_active &= !(1 << exc);
                }
            } else if on {
                self.sys_active |= 1 << exc;
            } else {
                self.sys_active &= !(1 << exc);
            }
            return;
        }
        // Not banked: the absolute active bitmap (external IABR).
        if let Some((idx, mask)) = Self::irq_reg_idx(irq) {
            if on {
                self.active[idx] |= mask;
            } else {
                self.active[idx] &= !mask;
            }
        }
    }

    /// S5c: whether the given banked instance is active.
    pub fn is_active_inst(&self, irq: i32, ns: bool) -> bool {
        if let Some(exc) = Self::banked_exc_num(irq) {
            if ns && crate::system::tz_active() {
                self.ns_active & (1 << exc) != 0
            } else {
                self.sys_active & (1 << exc) != 0
            }
        } else {
            match Self::irq_reg_idx(irq) {
                Some((idx, mask)) => self.active[idx] & mask != 0,
                None => false,
            }
        }
    }

    /// S5c: SHPR_NS priority byte of a banked exception (by exception
    /// number).
    pub fn ns_priority_byte(&self, exc_num: u32) -> u8 {
        self.ns_priority.get(exc_num as usize).copied().unwrap_or(0)
    }

    /// S5c: store an SHPR_NS priority byte (already quantized to the
    /// implemented top nibble by the SCB write arm).
    pub fn set_ns_priority(&mut self, exc_num: u32, byte: u8) {
        if let Some(slot) = self.ns_priority.get_mut(exc_num as usize) {
            *slot = byte;
        }
    }

    pub fn set_intr_pending(&mut self, irq: i32) {
        // Nonexistent external lines cannot pend (per-map count; the
        // capacity gate in irq_reg_idx alone let STIR 500 pend on F4
        // maps after the 512 widening — stir.rs gates too, this keeps
        // internal model pends of absent lines from latching bits).
        if irq >= 0 && !self.irq_implemented(irq) {
            return;
        }
        // S5c: banked system exceptions pend the CURRENT state's
        // instance under TrustZone (a fault/SVC/SysTick raised in NS
        // state pends the NS instance); everything else is absolute.
        if Self::pend_targets_ns(irq) {
            self.pend_inst(irq, true, true);
            return;
        }
        if irq < 0 {
            // System exception
            self.pend_set(irq);
        } else if let Some((idx, mask)) = Self::irq_reg_idx(irq) {
            self.pend_set(irq);
            self.pending_reg[idx] |= mask;
            // Do NOT auto-enable: pending stays set but is only delivered
            // when the firmware sets the ISER bit (real NVIC behavior).
        }
        self.publish_any_pending();
    }

    pub fn clear_pending(&mut self, irq: i32) {
        if irq >= 0 && !self.irq_implemented(irq) {
            return;
        }
        if Self::pend_targets_ns(irq) {
            self.pend_inst(irq, true, false);
            return;
        }
        self.pend_clear(irq);
        if let Some((idx, mask)) = Self::irq_reg_idx(irq) {
            self.pending_reg[idx] &= !mask;
        }
        self.publish_any_pending();
    }

    /// Whether the given IRQ is pending (regardless of ISER enablement).
    /// Banked system exceptions: the SECURE instance (this is the
    /// pre-S5c meaning other callers were written against); use
    /// `irq_pending_inst` for the instance-aware query.
    pub fn irq_pending(&self, irq: i32) -> bool {
        let (i, mask) = Self::pend_idx(irq);
        self.pending[i] & mask != 0
    }

    /// Raw pending bitmap for the CPU's priority-ordered selection
    /// (mod.rs): bit (16+irq) per exception, system exceptions included.
    /// Hot path (called once per executed instruction): plain field read,
    /// no atomics — the NVIC lives behind one RefCell borrow already held
    /// by the caller sequence.
    pub fn pending_bits(&self) -> [u128; PEND_WORDS] {
        self.pending
    }

    /// Hot-path early-out: any pending bit at all (enabled or not, system
    /// or external). The run loop checks this BEFORE select_pending so the
    /// common case (no pending anything — DOOM runs with delivery off and
    /// no device pends) costs one u128 compare, not a borrow + scan.
    /// Correctness: only a true negative skips selection, and selection on
    /// a nonzero bitmap can only return None (nothing deliverable) — the
    /// same state the next instruction would see, since nothing can pend
    /// between two instructions except the just-executed one, which would
    /// have set a bit.
    pub fn any_pending(&self) -> bool {
        self.pend_any()
    }

    /// Mirror the pending bitmap to the process-global read by the CPU
    /// run loop (see system.rs). Called after every pending mutation.
    fn publish_any_pending(&self) {
        crate::system::set_any_pending(self.pend_any());
    }

    /// Deliverability gate for one exception: system exceptions are always
    /// enabled; external IRQs need their ISER bit.
    pub fn is_enabled(&self, irq: i32) -> bool {
        if irq < 0 {
            return true;
        }
        if !self.irq_implemented(irq) {
            return false;
        }
        match Self::irq_reg_idx(irq) {
            Some((idx, mask)) => self.enable[idx] & mask != 0,
            None => false,
        }
    }

    /// S4: whether an external IRQ targets Non-secure state (ITNS bit).
    /// System exceptions return false here (banked — see field comment).
    pub fn targets_ns(&self, irq: i32) -> bool {
        if irq < 0 || !self.irq_implemented(irq) {
            return false;
        }
        match Self::irq_reg_idx(irq) {
            Some((idx, mask)) => self.itns[idx] & mask != 0,
            None => false,
        }
    }

    /// S4: exchange the live SysTick fire state with the banked copy.
    pub fn tz_swap_systick(&mut self) {
        std::mem::swap(&mut self.systick_period, &mut self.systick_period_ns);
        std::mem::swap(&mut self.systick_tickint, &mut self.systick_tickint_ns);
        std::mem::swap(&mut self.last_systick_trigger, &mut self.last_systick_trigger_ns);
        std::mem::swap(&mut self.systick_countflag, &mut self.systick_countflag_ns);
        std::mem::swap(&mut self.systick_cf_cleared_at, &mut self.systick_cf_cleared_at_ns);
    }

    /// Programmed IPR priority byte for an external IRQ (raw as written;
    /// firmware writes its shifted values, ordered consistently).
    pub fn ext_priority(&self, irq: i32) -> u8 {
        if self.irq_implemented(irq) {
            self.priority[irq as usize]
        } else {
            0
        }
    }

    /// Take one pending exception by IRQ number: clears its pending bit
    /// and sets ACTIVE (external IRQs, readable via IABR). Banked system
    /// exceptions take the SECURE instance (the pre-S5c meaning); use
    /// `take_pending_inst` for an explicit instance.
    pub fn take_pending_irq(&mut self, irq: i32) {
        self.take_pending_inst(irq, false);
    }

    /// S5c: take one pending instance: clears that instance's pending
    /// bit and sets its ACTIVE bit (banked instances use the
    /// sys_active/ns_active masks; external IRQs are absolute).
    pub fn take_pending_inst(&mut self, irq: i32, ns: bool) {
        if Self::banked_exc_num(irq).is_some() {
            self.pend_inst(irq, ns, false);
            self.activate_inst(irq, ns, true);
            return;
        }
        self.pend_clear(irq);
        if let Some((idx, mask)) = Self::irq_reg_idx(irq) {
            self.pending_reg[idx] &= !mask;
            self.active[idx] |= mask;
        }
        self.publish_any_pending();
    }

    /// Clear the ACTIVE bit on exception return (external IRQs; banked
    /// system exceptions clear the SECURE instance mask).
    pub fn clear_active(&mut self, irq: i32) {
        self.clear_active_inst(irq, false);
    }

    /// S5c: clear the ACTIVE bit of one instance on exception return.
    pub fn clear_active_inst(&mut self, irq: i32, ns: bool) {
        if Self::banked_exc_num(irq).is_some() {
            self.activate_inst(irq, ns, false);
            return;
        }
        if let Some((idx, mask)) = Self::irq_reg_idx(irq) {
            self.active[idx] &= !mask;
        }
    }

    /// Number of external IRQs currently ACTIVE (IABR popcount).
    /// SCB ICSR RETTOBASE composition reads this.
    pub fn active_count(&self) -> u32 {
        self.active.iter().map(|w| w.count_ones()).sum()
    }

    /// True iff a pending exception can actually be taken: system exceptions
    /// always can, external IRQs only when the ISER bit is set.
    pub fn has_pending(&self) -> bool {
        self.next_deliverable_pending().is_some()
    }

    /// Highest-priority bit in `pending` that is deliverable (system
    /// exception, or external IRQ with ISER set). Returns None if none.
    fn next_deliverable_pending(&self) -> Option<u32> {
        for half in 0..PEND_WORDS {
            let mut pend = self.pending[half];
            while pend != 0 {
                let bit = half as u32 * 128 + pend.trailing_zeros();
                if bit < IRQ_OFFSET as u32 {
                    return Some(bit);
                }
                let irq_num = (bit - IRQ_OFFSET as u32) as usize;
                let idx = irq_num / 32;
                let mask = 1u32 << (irq_num % 32);
                if self.enable[idx] & mask != 0 {
                    return Some(bit);
                }
                pend &= !(1u128 << pend.trailing_zeros());
            }
        }
        None
    }

    pub fn get_pending_vector(&self) -> u32 {
        // Exception vector number (SysTick=15, IRQ0=16, ...); 0 = none.
        self.next_deliverable_pending().unwrap_or(0)
    }

    /// S5c: ICSR VECTPENDING for one security view (rsemu `icsr_view`'s
    /// vect_pending): the lowest-numbered deliverable pending exception
    /// targeting the live state — banked instances of that state plus
    /// external IRQs whose ITNS bit targets it (Secure-targeted hidden
    /// from the NS view). Same bit-order approximation as the
    /// pre-existing single-instance `get_pending_vector`.
    pub fn get_pending_vector_inst(&self, ns_view: bool) -> u32 {
        if !crate::system::tz_active() {
            return if ns_view { 0 } else { self.get_pending_vector() };
        }
        let mut best: u32 = 0;
        let mut consider = |vec: u32| {
            if vec != 0 && (best == 0 || vec < best) {
                best = vec;
            }
        };
        if ns_view {
            let mut bits = self.ns_pending;
            while bits != 0 {
                let exc = bits.trailing_zeros();
                bits &= bits - 1;
                consider(exc);
            }
        } else {
            for half in 0..PEND_WORDS {
                let mut pend = self.pending[half];
                while pend != 0 {
                    let bit = half as u32 * 128 + pend.trailing_zeros();
                    pend &= !(1u128 << pend.trailing_zeros());
                    if bit < IRQ_OFFSET as u32 {
                        // Secure instances of the banked exceptions and
                        // the non-banked system exceptions (NMI,
                        // BusFault, ...) all read in the Secure view.
                        consider(bit);
                    } else {
                        let irq_num = (bit - IRQ_OFFSET as u32) as usize;
                        let idx = irq_num / 32;
                        let mask = 1u32 << (irq_num % 32);
                        if self.enable[idx] & mask != 0 && !self.targets_ns(bit as i32 - IRQ_OFFSET) {
                            consider(bit);
                        }
                    }
                }
            }
        }
        if ns_view {
            for half in 0..PEND_WORDS {
                let mut pend = self.pending[half];
                while pend != 0 {
                    let bit = half as u32 * 128 + pend.trailing_zeros();
                    pend &= !(1u128 << pend.trailing_zeros());
                    if bit >= IRQ_OFFSET as u32 {
                        let irq = bit as i32 - IRQ_OFFSET;
                        let irq_num = irq as usize;
                        let idx = irq_num / 32;
                        let mask = 1u32 << (irq_num % 32);
                        if self.enable[idx] & mask != 0 && self.targets_ns(irq) {
                            consider(bit);
                        }
                    }
                }
            }
        }
        best
    }

    pub fn get_and_clear_next_intr_pending(&mut self) -> Option<i32> {
        for half in 0..PEND_WORDS {
            let mut pend = self.pending[half];
            while pend != 0 {
            let bit = half as u32 * 128 + pend.trailing_zeros();
            let irq = (bit as i32) - IRQ_OFFSET;
            let deliverable = if bit < IRQ_OFFSET as u32 {
                true
            } else {
                let irq_num = irq as usize;
                let idx = irq_num / 32;
                let mask = 1u32 << (irq_num % 32);
                self.enable[idx] & mask != 0
            };
            if deliverable {
                self.pend_clear_bit(bit);
                if irq >= 0 {
                    let idx = (irq as usize) / 32;
                    let mask = 1u32 << (irq as usize % 32);
                    self.pending_reg[idx] &= !mask;
                    self.active[idx] |= mask;
                }
                self.publish_any_pending();
                return Some(irq);
            }
            // Disabled: leave pending (clears only when the ISR runs or via
            // ICPR), skip to the next bit.
            pend &= !(1u128 << pend.trailing_zeros());
            }
        }
        None
    }

    pub fn maybe_set_systick_intr_pending(&mut self) {
        if let Some(systick_period) = self.systick_period {
            let n = INSTRUCTION_COUNT.load(Ordering::Relaxed);
            // saturating: with parallel cargo tests sharing the process-global
            // INSTRUCTION_COUNT, another thread's tick can store a newer
            // last_systick_trigger than this thread's Relaxed load observes
            // (n < last). Single-threaded (all production paths) last <= n
            // always holds, so saturating only removes the panic class: a
            // stale read then means "no time passed" and skips the fire.
            let delta = n.saturating_sub(self.last_systick_trigger);
            // Fire condition is `delta > period` (a full cycle is
            // period+1 instructions: LOAD..0 inclusive). Advance the
            // stamp by WHOLE cycles only, never re-stamp to `n`:
            // re-stamping absorbs the overshoot past the boundary into
            // the phase, so a check that runs late (step-end tick after
            // a large slice, fused bulk charge) permanently shifts
            // VAL/COUNTFLAG phase. Whole-cycle advance preserves the
            // phase exactly (VAL derives modulo the cycle, so it is
            // invariant under this), and the residue delta < cycle
            // keeps the next fire on the true boundary.
            let cycle = systick_period as u64 + 1;
            if delta >= cycle {
                let periods = delta / cycle;
                self.last_systick_trigger =
                    self.last_systick_trigger.saturating_add(periods * cycle);
                self.systick_countflag = true;
                // Silicon: the exception pends only with TICKINT=1
                // (COUNTFLAG sets on wrap either way).
                if self.systick_tickint {
                    self.set_intr_pending(irq::SYSTICK);
                }
            }
        }
        // S5c other-state SysTick (rsemu `tick_other_systick`, MIT): the
        // banked Non-secure SysTick keeps time while Secure runs (and
        // vice versa — the live fields above are whichever bank is
        // current, the *_ns fields the other). A wrap pends the NS
        // instance of SysTick; arbitration (Cpu::select_pending_inst)
        // considers it whichever state the PE is in.
        if crate::system::tz_active() {
            if let Some(period) = self.systick_period_ns {
                let n = INSTRUCTION_COUNT.load(Ordering::Relaxed);
                let delta = n.saturating_sub(self.last_systick_trigger_ns);
                let cycle = period as u64 + 1;
                if delta >= cycle {
                    let periods = delta / cycle;
                    self.last_systick_trigger_ns =
                        self.last_systick_trigger_ns.saturating_add(periods * cycle);
                    self.systick_countflag_ns = true;
                    if self.systick_tickint_ns {
                        self.pend_inst(irq::SYSTICK, true, true);
                    }
                }
            }
        }
    }

    /// Instructions until the next SysTick fire (the fire condition is
    /// `delta > period`, so the next fire lands at last + period + 1).
    /// None when SysTick is not armed. 0 = due now. Used by the driver's
    /// WFI fast-forward to jump the virtual clock straight to the tick.
    pub fn systick_next_delta(&self) -> Option<u64> {
        let period = self.systick_period?;
        let n = INSTRUCTION_COUNT.load(Ordering::Relaxed);
        let fire_at = self.last_systick_trigger.saturating_add(period as u64).saturating_add(1);
        Some(fire_at.saturating_sub(n))
    }

    pub fn is_in_interrupt(&self) -> bool {
        self.in_interrupt
    }

    pub fn set_in_interrupt(&mut self, v: bool) {
        self.in_interrupt = v;
    }
}

impl Peripheral for Nvic {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        // S4 NS view (rsemu read_word_tz): Secure-targeted interrupts are
        // RAZ in every NVIC register from Non-secure state.
        let ns_view = crate::system::tz_active() && !crate::system::current_secure();
        match offset {
            0x00..=0x43 if offset < 4 * REG_WORDS as u32 => {
                let i = (offset / 4) as usize;
                let v = self.enable[i] & self.word_mask(i);
                if ns_view { v & self.itns[i] } else { v }
            }
            0x80..=0xC3 if offset < 0x80 + 4 * REG_WORDS as u32 => {
                let i = ((offset - 0x80) / 4) as usize;
                let v = self.enable[i] & self.word_mask(i);
                if ns_view { v & self.itns[i] } else { v }
            }
            0x100..=0x143 if offset < 0x100 + 4 * REG_WORDS as u32 => {
                let i = ((offset - 0x100) / 4) as usize;
                let v = self.pending_reg[i] & self.word_mask(i);
                if ns_view { v & self.itns[i] } else { v }
            }
            0x180..=0x1C3 if offset < 0x180 + 4 * REG_WORDS as u32 => {
                let i = ((offset - 0x180) / 4) as usize;
                let v = self.pending_reg[i] & self.word_mask(i);
                if ns_view { v & self.itns[i] } else { v }
            }
            0x200..=0x243 if offset < 0x200 + 4 * REG_WORDS as u32 => {
                // IABR - Active Bit Register
                let i = ((offset - 0x200) / 4) as usize;
                let v = self.active[i] & self.word_mask(i);
                if ns_view { v & self.itns[i] } else { v }
            }
            0x280..=0x2C3 if offset < 0x280 + 4 * REG_WORDS as u32 => {
                let i = ((offset - 0x280) / 4) as usize;
                if crate::system::tz_active() {
                    // NVIC_ITNS (ARMv8-M offset 0x280): RAZ from NS state.
                    if ns_view { 0 } else { self.itns[i] & self.word_mask(i) }
                } else {
                    // IABR alternate alias (pre-S4 behavior, tz off).
                    self.active[i] & self.word_mask(i)
                }
            }
            0x300..=0x4FF => {
                // IPR: the model always receives an aligned full word (the
                // bus layer merged byte/halfword accesses already), so
                // unpack all four priority bytes — writing only byte 0
                // here used to drop IRQ5-7 (and misplace byte writes).
                let base = (offset - 0x300) as usize;
                let mut w = 0u32;
                for i in 0..4 {
                    let idx = base + i;
                    let b = if idx < self.irq_count && !(ns_view && !self.targets_ns(idx as i32)) { self.priority[idx] as u32 } else { 0 };
                    w |= b << (8 * i);
                }
                w
            }
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        // S4: Non-secure writes to Secure-targeted interrupts are ignored
        // (rsemu write_word_tz); masks computed per word below.
        let ns_view = crate::system::tz_active() && !crate::system::current_secure();
        match offset {
            0x280..=0x2C3 if offset < 0x280 + 4 * REG_WORDS as u32 => {
                // NVIC_ITNS: Secure-writable only (S4); inert with tz off
                // (the 0x280 window is the IABR alias there, read-only).
                let i = ((offset - 0x280) / 4) as usize;
                if crate::system::tz_active() && crate::system::current_secure() {
                    self.itns[i] = value & self.word_mask(i);
                }
            }
            0x00..=0x43 if offset < 4 * REG_WORDS as u32 => {
                let i = (offset / 4) as usize;
                // WI beyond the implemented count (per-map law).
                let value = value & self.word_mask(i);
                let value = if ns_view { value & self.itns[i] } else { value };
                let was = self.enable[i];
                self.enable[i] |= value;
                let newly_enabled = self.enable[i] & !was;
                let newly_pending = self.pending_reg[i] & newly_enabled;
                for b in 0..32 {
                    if newly_pending & (1 << b) != 0 {
                        self.pend_set((i as i32) * 32 + b as i32);
                    }
                }
                if self.pend_any() {
                    self.publish_any_pending();
                }
            }
            0x80..=0xC3 if offset < 0x80 + 4 * REG_WORDS as u32 => {
                let i = ((offset - 0x80) / 4) as usize;
                let value = value & self.word_mask(i);
                let value = if ns_view { value & self.itns[i] } else { value };
                self.enable[i] &= !value;
            }
             0x100..=0x143 if offset < 0x100 + 4 * REG_WORDS as u32 => {
                // ISPR - Set Pending Register
                let i = ((offset - 0x100) / 4) as usize;
                let value = value & self.word_mask(i);
                let value = if ns_view { value & self.itns[i] } else { value };
                let new_pending = value & !self.pending_reg[i];
                self.pending_reg[i] |= value;
                for b in 0..32 {
                    if new_pending & (1 << b) != 0 {
                        self.pend_set((i as i32) * 32 + b as i32);
                    }
                }
                self.publish_any_pending();
            }
            0x180..=0x1C3 if offset < 0x180 + 4 * REG_WORDS as u32 => {
                // ICPR - Clear Pending Register
                let i = ((offset - 0x180) / 4) as usize;
                let value = value & self.word_mask(i);
                let value = if ns_view { value & self.itns[i] } else { value };
                let cleared = self.pending_reg[i] & value;
                self.pending_reg[i] &= !value;
                for b in 0..32 {
                    if cleared & (1 << b) != 0 {
                        self.pend_clear((i as i32) * 32 + b as i32);
                    }
                }
                self.publish_any_pending();
            }
            0x200..=0x243 if offset < 0x200 + 4 * REG_WORDS as u32 => {
                // IABR - Active Bit Register (read-only by software writes)
            }
            0x300..=0x4FF => {
                let base = (offset - 0x300) as usize;
                for i in 0..4 {
                    let idx = base + i;
                    if ns_view && !self.targets_ns(idx as i32) {
                        continue; // Secure-targeted IPR byte: WI from NS
                    }
                    if idx < self.irq_count {
                        // Only the top nibble is implemented (4 priority
                        // bits, F4/H7 NVIC): low bits read back 0. FreeRTOS
                        // probes this by writing 0xFF to IPR0 and masking
                        // its max-syscall threshold with the read-back —
                        // storing full bytes made the threshold 0x5F
                        // instead of 0x50 and every FromISR call from a
                        // priority-5 IRQ asserted (Crazyflie boot wedge).
                        self.priority[idx] = ((value >> (8 * i)) & 0xF0) as u8;
                    }
                }
            }
            _ => {}
        }
    }
}

pub struct NvicWrapper;

impl NvicWrapper {
    pub fn new(_name: &str) -> Option<Box<dyn Peripheral>> {
        None // NVIC is handled by shortcut in Peripherals::read/write, not as a peripheral slot
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    // NOTE: INSTRUCTION_COUNT is process-global; these pins assume the
    // single-threaded battery (`--test-threads=1`, the repo convention
    // for clock-sensitive pins, same as systick.rs). Every test stamps
    // `last_systick_trigger` from the live count, so assertions are
    // relative to that stamp, never to absolute counts.

    fn armed(period: u32) -> (Nvic, u64) {
        let n0 = INSTRUCTION_COUNT.load(Ordering::Relaxed);
        let mut nvic = Nvic::default();
        nvic.systick_period = Some(period);
        nvic.systick_tickint = true;
        nvic.last_systick_trigger = n0;
        (nvic, n0)
    }

    fn advance(n: u64) {
        INSTRUCTION_COUNT.fetch_add(n, Ordering::Relaxed);
    }

    /// Regression pin (DHT22/micros bug): a batched step that jumps the
    /// virtual clock past TWO period boundaries in one slice must pend
    /// SysTick + set COUNTFLAG, and the stamp must advance by whole
    /// cycles only — the 50-instruction residue past the second
    /// boundary is phase, not overshoot to absorb. Re-stamping to
    /// `now` (the old behavior) would leave `last == n0 + 250` and
    /// shift every later VAL/COUNTFLAG reading by the residue.
    #[test]
    fn batched_crossing_fires_once_with_phase_preserved() {
        let (mut nvic, n0) = armed(99); // cycle = 100 instructions
        advance(250); // one batched slice crossing boundaries at +100, +200
        nvic.maybe_set_systick_intr_pending();
        assert!(nvic.irq_pending(irq::SYSTICK), "SysTick pended");
        assert!(nvic.systick_countflag, "COUNTFLAG set");
        assert_eq!(
            nvic.last_systick_trigger,
            n0 + 200,
            "stamp advanced by whole periods, residue 50 preserved"
        );
        assert_eq!(nvic.systick_next_delta(), Some(50), "next fire on the true boundary");
        // A re-check at the same count must not fire/advance again.
        nvic.clear_pending(irq::SYSTICK);
        nvic.maybe_set_systick_intr_pending();
        assert!(!nvic.irq_pending(irq::SYSTICK), "no double-fire on re-check");
        assert_eq!(nvic.last_systick_trigger, n0 + 200);
    }

    /// Sub-period advance must not fire: at delta == period the counter
    /// sits at 0 (VAL territory) but the fire lands on the NEXT
    /// instruction (delta == period + 1 == one full cycle), exactly.
    #[test]
    fn sub_period_crossing_does_not_fire() {
        let (mut nvic, n0) = armed(99); // cycle = 100 instructions
        advance(99); // delta == period: counter at 0, no fire yet
        nvic.maybe_set_systick_intr_pending();
        assert!(!nvic.irq_pending(irq::SYSTICK), "no pend sub-period");
        assert!(!nvic.systick_countflag, "no COUNTFLAG sub-period");
        assert_eq!(nvic.last_systick_trigger, n0, "stamp untouched sub-period");
        advance(1); // delta == cycle: the boundary itself fires
        nvic.maybe_set_systick_intr_pending();
        assert!(nvic.irq_pending(irq::SYSTICK), "pends at the boundary");
        assert!(nvic.systick_countflag, "COUNTFLAG at the boundary");
        assert_eq!(nvic.last_systick_trigger, n0 + 100, "stamp lands exactly on boundary");
    }

    /// IPR bytes mask to the implemented top nibble (4 priority bits):
    /// FreeRTOS writes 0xFF to IPR0 and masks its max-syscall threshold
    /// with the read-back (0xF0 on F4 silicon). Full-byte storage made
    /// the threshold 0x5F instead of 0x50, so every FromISR call from a
    /// priority-5 IRQ asserted — Crazyflie wedged at assertFail
    /// recursion ~13M instructions into boot.
    #[test]
    fn ipr_bytes_mask_to_implemented_bits() {
        let sys = crate::system::test_dummy_system();
        let mut nvic = Nvic::default();
        nvic.write(&sys, 0x300, 0xFFFF_FFFF);
        assert_eq!(nvic.read(&sys, 0x300), 0xF0F0_F0F0, "IPR0..3 mask to top nibble");
        assert_eq!(nvic.ext_priority(0), 0xF0);
        nvic.write(&sys, 0x300, 0x50AF_C33C);
        assert_eq!(nvic.read(&sys, 0x300), 0x50A0_C030, "low nibbles dropped per byte");
        assert_eq!(nvic.ext_priority(2), 0xA0);
    }

    /// N6-class wide vectors: UTIMER compare IRQs 467/469/472 must
    /// pend, enable (ISER word 14+) and deliver. Pre-widening the
    /// 160-IRQ model dropped them (REG_WORDS gate in set_intr_pending,
    /// 2-word pending bitmap), which hung AE3 boot inside
    /// mp_hal_delay_ms's WFE timeout (the UTIMER wake never fired).
    #[test]
    fn wide_irq_467_pends_enables_and_delivers() {
        let sys = crate::system::test_dummy_system();
        let mut nvic = Nvic::default();
        nvic.set_intr_pending(467);
        assert!(nvic.irq_pending(467), "IRQ467 pending bit stored");
        assert!(!nvic.has_pending(), "disabled IRQ is not deliverable");
        // ISER word 14 (offset 0x38 from the NVIC window base) must
        // accept the enable write and read it back — the register-arm
        // patterns capped at 8 words dropped word 14 silently.
        nvic.write(&sys, 0x38, 1u32 << 19);
        assert_eq!(nvic.read(&sys, 0x38), 1u32 << 19, "ISER14 write/readback");
        assert!(nvic.has_pending(), "enabled IRQ467 deliverable");
        assert_eq!(nvic.get_pending_vector(), 467 + 16);
        nvic.take_pending_irq(467);
        assert!(!nvic.irq_pending(467), "taken clears pending");
        assert_eq!(nvic.active[467 / 32] >> (467 % 32) & 1, 1, "ACTIVE set");
    }

    /// Per-map count law (the stir_pends_and_gates regression class):
    /// with an F407-class count (90 lines), STIR/ISER/ISPR/IPR above
    /// the count are RAZ/WI and internal pends latch nothing, while
    /// the partial word (ISER2, IRQs 64..89) keeps its implemented
    /// bits. Restoring the 512 capacity re-enables IRQ467 end to end
    /// (the wide_irq_467 semantics) — both coexist per map.
    #[test]
    fn per_map_irq_count_gates_registers_and_stir() {
        let sys = crate::system::test_dummy_system();
        let mut nvic = Nvic::default();
        nvic.set_irq_count(90); // F407 census: max IRQ89 + 1
        // ISER2 partial word: bits 0..25 (IRQ64..89) implemented.
        nvic.write(&sys, 0x08, 0xFFFF_FFFF);
        assert_eq!(nvic.read(&sys, 0x08), 0x03FF_FFFF, "ISER2 masked to implemented bits");
        // ISER14 (IRQ467's word) is entirely beyond the count: WI/RAZ.
        nvic.write(&sys, 0x38, 0xFFFF_FFFF);
        assert_eq!(nvic.read(&sys, 0x38), 0, "ISER14 RAZ on a 90-line map");
        // ISPR14 likewise, and a direct internal pend latches nothing.
        nvic.write(&sys, 0x138, 0xFFFF_FFFF);
        assert_eq!(nvic.read(&sys, 0x138), 0, "ISPR14 RAZ");
        nvic.set_intr_pending(467);
        assert!(!nvic.irq_pending(467), "pend of nonexistent line dropped");
        assert!(!nvic.has_pending(), "nothing deliverable");
        // IPR: IRQ88/89 bytes keep their top-nibble priorities,
        // IRQ90/91 in the same word read 0; IRQ500 reads 0.
        nvic.write(&sys, 0x358, 0xFFFF_FFFF);
        assert_eq!(nvic.read(&sys, 0x358), 0x0000_F0F0, "IPR88..91 gated by count");
        nvic.write(&sys, 0x4F4, 0xFFFF_FFFF);
        assert_eq!(nvic.read(&sys, 0x4F4), 0, "IPR500 RAZ");
        assert_eq!(nvic.ext_priority(500), 0, "ext_priority beyond count = 0");
        assert_eq!(nvic.ext_priority(89), 0xF0, "ext_priority(89) kept");

        // STIR through the real peripheral on the dummy map (fresh
        // Peripherals, count narrowed to 90): 89 pends, 90/500 do not;
        // at full capacity 467 pends.
        crate::system::set_tz_active(false);
        crate::system::set_cpu_context(true, false);
        let mut stir = crate::peripherals::stir::Stir;
        sys.p.nvic.borrow_mut().set_irq_count(90);
        stir.write(&sys, 0, 89);
        assert!(sys.p.nvic.borrow().irq_pending(89), "STIR89 pends at count 90");
        sys.p.nvic.borrow_mut().clear_pending(89);
        stir.write(&sys, 0, 90);
        stir.write(&sys, 0, 500);
        assert!(!sys.p.nvic.borrow().irq_pending(90), "STIR90 ignored at count 90");
        assert!(!sys.p.nvic.borrow().irq_pending(500), "STIR500 ignored at count 90");
        sys.p.nvic.borrow_mut().set_irq_count(NVIC_IRQ_COUNT);
        stir.write(&sys, 0, 467);
        assert!(sys.p.nvic.borrow().irq_pending(467), "STIR467 pends at capacity");
    }

    /// Unarmed SysTick (period None) never pends, however far the
    /// clock jumps — the mid-step check in Cpu::run must stay a no-op
    /// for firmware that never enables SysTick.
    #[test]
    fn unarmed_never_fires() {
        let mut nvic = Nvic::default();
        assert_eq!(nvic.systick_period, None);
        advance(10_000);
        nvic.maybe_set_systick_intr_pending();
        assert!(!nvic.irq_pending(irq::SYSTICK));
        assert!(!nvic.systick_countflag);
    }
}
