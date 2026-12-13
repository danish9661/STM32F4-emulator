use crate::system::{System, INSTRUCTION_COUNT};
use std::sync::atomic::Ordering;
use super::Peripheral;

const IRQ_COUNT: usize = 160; // covers H7 vectors (BDMA 129-136, COMP1 137, ...)
pub(crate) const NVIC_IRQ_COUNT: usize = IRQ_COUNT;
const IRQ_OFFSET: i32 = 16;
const REG_WORDS: usize = (IRQ_COUNT + 31) / 32;

pub mod irq {
    pub const SVC: i32 = -5;
    pub const PENDSV: i32 = -2;
    pub const SYSTICK: i32 = -1;
}

#[derive(Clone)]
pub struct Nvic {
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
    /// Pending bitmap, halves: bit (16+irq) in pending[bit/128].
    /// Two halves cover IRQ -16..239 (H7 vectors exceed the old u128).
    pending: [u128; 2],
    in_interrupt: bool,
    enable: [u32; REG_WORDS],
    pending_reg: [u32; REG_WORDS],
    active: [u32; REG_WORDS],
    priority: [u8; IRQ_COUNT],
}

impl Default for Nvic {
    fn default() -> Self {
        Self {
            systick_period: None,
            last_systick_trigger: 0,
            systick_countflag: false,
            systick_cf_cleared_at: u64::MAX,
            pending: [0, 0],
            in_interrupt: false,
            enable: [0; REG_WORDS],
            pending_reg: [0; REG_WORDS],
            active: [0; REG_WORDS],
            priority: [0; IRQ_COUNT],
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
        self.pending[0] | self.pending[1] != 0
    }

    pub fn set_intr_pending(&mut self, irq: i32) {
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
        self.pend_clear(irq);
        if let Some((idx, mask)) = Self::irq_reg_idx(irq) {
            self.pending_reg[idx] &= !mask;
        }
        self.publish_any_pending();
    }

    /// Whether the given IRQ is pending (regardless of ISER enablement).
    pub fn irq_pending(&self, irq: i32) -> bool {
        let (i, mask) = Self::pend_idx(irq);
        self.pending[i] & mask != 0
    }

    /// Raw pending bitmap for the CPU's priority-ordered selection
    /// (mod.rs): bit (16+irq) per exception, system exceptions included.
    /// Hot path (called once per executed instruction): plain field read,
    /// no atomics — the NVIC lives behind one RefCell borrow already held
    /// by the caller sequence.
    pub fn pending_bits(&self) -> [u128; 2] {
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
        match Self::irq_reg_idx(irq) {
            Some((idx, mask)) => self.enable[idx] & mask != 0,
            None => false,
        }
    }

    /// Programmed IPR priority byte for an external IRQ (raw as written;
    /// firmware writes its shifted values, ordered consistently).
    pub fn ext_priority(&self, irq: i32) -> u8 {
        if irq >= 0 && (irq as usize) < IRQ_COUNT {
            self.priority[irq as usize]
        } else {
            0
        }
    }

    /// Take one pending exception by IRQ number: clears its pending bit
    /// and sets ACTIVE (external IRQs, readable via IABR).
    pub fn take_pending_irq(&mut self, irq: i32) {
        self.pend_clear(irq);
        if let Some((idx, mask)) = Self::irq_reg_idx(irq) {
            self.pending_reg[idx] &= !mask;
            self.active[idx] |= mask;
        }
        self.publish_any_pending();
    }

    /// Clear the ACTIVE bit on exception return (external IRQs).
    pub fn clear_active(&mut self, irq: i32) {
        if let Some((idx, mask)) = Self::irq_reg_idx(irq) {
            self.active[idx] &= !mask;
        }
    }

    /// True iff a pending exception can actually be taken: system exceptions
    /// always can, external IRQs only when the ISER bit is set.
    pub fn has_pending(&self) -> bool {
        self.next_deliverable_pending().is_some()
    }

    /// Highest-priority bit in `pending` that is deliverable (system
    /// exception, or external IRQ with ISER set). Returns None if none.
    fn next_deliverable_pending(&self) -> Option<u32> {
        for half in 0..2 {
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

    pub fn get_and_clear_next_intr_pending(&mut self) -> Option<i32> {
        for half in 0..2 {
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
                self.set_intr_pending(irq::SYSTICK);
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
        match offset {
            0x00..=0x1C if offset < 4 * REG_WORDS as u32 => {
                let i = (offset / 4) as usize;
                self.enable[i]
            }
            0x80..=0x9C if offset < 0x80 + 4 * REG_WORDS as u32 => {
                let i = ((offset - 0x80) / 4) as usize;
                self.enable[i]
            }
            0x100..=0x11C if offset < 0x100 + 4 * REG_WORDS as u32 => {
                let i = ((offset - 0x100) / 4) as usize;
                self.pending_reg[i]
            }
            0x180..=0x19C if offset < 0x180 + 4 * REG_WORDS as u32 => {
                let i = ((offset - 0x180) / 4) as usize;
                self.pending_reg[i]
            }
            0x200..=0x21C if offset < 0x200 + 4 * REG_WORDS as u32 => {
                // IABR - Active Bit Register
                let i = ((offset - 0x200) / 4) as usize;
                self.active[i]
            }
            0x280..=0x29C if offset < 0x280 + 4 * REG_WORDS as u32 => {
                // IABR alternate alias
                let i = ((offset - 0x280) / 4) as usize;
                self.active[i]
            }
            0x300..=0x4EF => {
                // IPR: the model always receives an aligned full word (the
                // bus layer merged byte/halfword accesses already), so
                // unpack all four priority bytes — writing only byte 0
                // here used to drop IRQ5-7 (and misplace byte writes).
                let base = (offset - 0x300) as usize;
                let mut w = 0u32;
                for i in 0..4 {
                    let idx = base + i;
                    let b = if idx < IRQ_COUNT { self.priority[idx] as u32 } else { 0 };
                    w |= b << (8 * i);
                }
                w
            }
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00..=0x1C if offset < 4 * REG_WORDS as u32 => {
                let i = (offset / 4) as usize;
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
            0x80..=0x9C if offset < 0x80 + 4 * REG_WORDS as u32 => {
                let i = ((offset - 0x80) / 4) as usize;
                self.enable[i] &= !value;
            }
             0x100..=0x11C if offset < 0x100 + 4 * REG_WORDS as u32 => {
                // ISPR - Set Pending Register
                let i = ((offset - 0x100) / 4) as usize;
                let new_pending = value & !self.pending_reg[i];
                self.pending_reg[i] |= value;
                for b in 0..32 {
                    if new_pending & (1 << b) != 0 {
                        self.pend_set((i as i32) * 32 + b as i32);
                    }
                }
                self.publish_any_pending();
            }
            0x180..=0x19C if offset < 0x180 + 4 * REG_WORDS as u32 => {
                // ICPR - Clear Pending Register
                let i = ((offset - 0x180) / 4) as usize;
                let cleared = self.pending_reg[i] & value;
                self.pending_reg[i] &= !value;
                for b in 0..32 {
                    if cleared & (1 << b) != 0 {
                        self.pend_clear((i as i32) * 32 + b as i32);
                    }
                }
                self.publish_any_pending();
            }
            0x200..=0x21C if offset < 0x200 + 4 * REG_WORDS as u32 => {
                // IABR - Active Bit Register (read-only by software writes)
            }
            0x300..=0x4EF => {
                let base = (offset - 0x300) as usize;
                for i in 0..4 {
                    let idx = base + i;
                    if idx < IRQ_COUNT {
                        self.priority[idx] = ((value >> (8 * i)) & 0xFF) as u8;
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
