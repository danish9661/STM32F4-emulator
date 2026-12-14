use crate::system::{System, instruction_count};
use super::Peripheral;

const RNG_IRQ: i32 = 80;

/// Host entropy pool (harness = the physical noise source): 32-bit words
/// pushed from JS via `rng_seed_entropy`. The model consumes one word per
/// regen while the pool is non-empty (true entropy path); when the pool
/// drains it falls back to the deterministic LCG (documented substitute —
/// firmware that never seeds observes the LCG sequence). Pool depth is
/// observable via `rng_entropy_avail` so firmware can tell which source
/// fed DR (silicon's DRDY/SECS model has no such bit; this is the harness
/// contract, documented at the export).
static ENTROPY_POOL: std::sync::OnceLock<std::sync::Mutex<Vec<u32>>> =
    std::sync::OnceLock::new();
fn entropy_pool() -> &'static std::sync::Mutex<Vec<u32>> {
    ENTROPY_POOL.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

/// Push host entropy words (true-noise samples from JS `crypto.getRandomValues`
/// or equivalent). Consumed FIFO, one word per regen.
pub fn rng_seed_entropy(words: &[u32]) {
    entropy_pool().lock().unwrap().extend_from_slice(words);
}

/// Words currently pooled (0 = LCG fallback active).
pub fn rng_entropy_avail() -> usize {
    entropy_pool().lock().unwrap().len()
}

/// Drain the entropy pool (fresh-instance hygiene; called by reset_globals
/// so a seeded pool never leaks across emulator instances).
pub fn rng_clear_entropy() {
    entropy_pool().lock().unwrap().clear();
}

fn entropy_take() -> Option<u32> {
    let mut p = entropy_pool().lock().unwrap();
    if p.is_empty() {
        None
    } else {
        Some(p.remove(0))
    }
}

pub struct Rng {
    cr: u32,
    sr: u32,
    dr: u32,
    last_regen: u64,
    /// WB55 RNG layout (set from SVD content by `Peripherals::from_svd`
    /// — see `set_wb_layout`). SR seats are the silicon seats on every
    /// layout (SVD-verified: F407/F429/WB55 RNG_SR DRDY@0, CECS@1,
    /// SECS@2, CEIS@5, SEIS@6 — RM0090); the WB layer differs only in
    /// CR (BYP bit 6, mask 0x4C instead of 0x17) and the IRQ number.
    wb_layout: bool,
    irq_num: i32,
    /// True when DR currently holds a host-entropy word (vs LCG fallback).
    /// Observable via SR bit 2 (SECS — seed error: silicon sets it when the
    /// analog seed fails; here it reports "LCG fallback active", i.e. the
    /// entropy pool was empty at regen). Firmware polling SECS observes
    /// exactly the documented contract.
    from_entropy: bool,
}

impl Default for Rng {
    fn default() -> Self {
        Self {
            sr: 0x00,
            dr: 0x0000_0000,
            last_regen: 0,
            cr: 0x0000_0000,
            from_entropy: false,
            wb_layout: false,
            irq_num: RNG_IRQ,
        }
    }
}

impl Rng {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // "TRNG" = STM32WB09 spelling of the same block (stm32wb09.svd
        // TRNG @0x48600000, RNG_CR/SR/VAL regs) — WB05/06/07 spell it
        // "RNG". Same register map either way.
        if name == "RNG" || name == "TRNG" { Some(Box::new(Self::default())) } else { None }
    }

    /// WB55 layout flip (SVD-content detection in `from_svd`): SR bits
    /// move to the WB55 seats (DRDY@0, SECS@2) and the IRQ line becomes
    /// True_RNG = 53 (canonical F4/F746 HASH_RNG = 80).
    pub fn set_wb_layout(&mut self, v: bool) {
        self.wb_layout = v;
        if v { self.irq_num = 53; } else { self.irq_num = RNG_IRQ; }
    }

    pub fn wb_layout(&self) -> bool { self.wb_layout }

    fn regenerate(&mut self) {
        let n = instruction_count();
        let elapsed = n.wrapping_sub(self.last_regen);
        if elapsed > 40 {
            // True-entropy path first: consume one pooled host word.
            // Fallback: deterministic LCG (same sequence as before).
            if let Some(w) = entropy_take() {
                self.dr = w;
                self.from_entropy = true;
            } else {
                let n32 = n as u32;
                self.dr = n32.wrapping_mul(1103515245).wrapping_add(12345);
                self.dr ^= self.dr >> 16;
                self.dr ^= self.dr << 5;
                self.from_entropy = false;
            }
            // Silicon SR seats (RM0090): DRDY@0; SECS@2 reports
            // LCG-fallback-active (see field doc).
            self.sr = 1;
            if !self.from_entropy {
                self.sr |= 1 << 2;
            }
            self.last_regen = n;
        }
    }

    #[cfg(test)]
    pub(crate) fn last_regen_for_test(&self) -> u64 {
        self.last_regen
    }
}

impl Peripheral for Rng {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn tick(&mut self, _sys: &System) {
        // Regen on the model tick (not only on DR read): the DR read path
        // consumes one regen per access, so a polled DR without an
        // intervening tick would never advance. Gated on RNGEN like silicon
        // (clock must be on for the analog block to run).
        if self.cr & 4 != 0 {
            self.regenerate();
        }
    }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr,
            0x04 => {
                // Live status (silicon seats on every layout): regen when
                // RNGEN is on and no word is waiting, so a same-step poll
                // loop observes DRDY without waiting for the post-step
                // tick. DRDY clears on DR read, never on SR read; SECS is
                // read-only status.
                if self.cr & 4 != 0 && self.sr & 1 == 0 {
                    self.regenerate();
                }
                self.sr
            }
            0x08 => {
                self.regenerate();
                let dr = self.dr;
                let had_drdy = self.sr & 1 != 0;
                self.sr &= !1;
                if had_drdy && self.cr & 8 != 0 {
                    sys.p.nvic.borrow_mut().set_intr_pending(self.irq_num);
                }
                dr
            }
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                // WB55 CR (wb55 SVD): RNGEN@2, IE@3, BYP@6 -> mask 0x4C.
                // Canonical F4 CR: mask 0x17 (byte-identical when off).
                self.cr = if self.wb_layout { value & 0x4C } else { value & 0x17 };
                if self.cr & 4 != 0 {
                    self.sr |= 1;
                } else {
                    self.sr &= !1;
                }
                if self.cr & 8 != 0 && self.sr & 1 != 0 {
                    sys.p.nvic.borrow_mut().set_intr_pending(self.irq_num);
                }
            }
            0x04 => {
                // SR w1c: only the interrupt-status bits SEIS@6/CEIS@5
                // clear on write (DRDY@0/CECS@1/SECS@2 are read-only
                // status). The model never latches CEIS/SEIS (no
                // clock/seed error source), so this is inert today.
                self.sr &= !(value & 0x60);
            }
            0x08 => {}
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peripherals::Peripheral;

    #[test]
    fn regen_on_tick_advances_dr() {
        use std::sync::atomic::Ordering;
        // Parallel cargo threads share the process-global INSTRUCTION_COUNT,
        // so another thread's ticks can satisfy this instance's 40-inst
        // window at any observe point — never assert exact DR values here.
        // What this test pins: the tick() regen path exists and is RNGEN-
        // gated (RNGEN clear -> tick performs no regen of its own).
        let sys = crate::system::test_dummy_system();
        let mut boxed = Rng::new("RNG").unwrap();
        let r = boxed.as_any_mut().downcast_mut::<Rng>().unwrap();
        // Disabled: tick performs no regen of its own (last_regen untouched).
        let lr0 = r.last_regen_for_test();
        crate::system::INSTRUCTION_COUNT.fetch_add(1000, Ordering::Relaxed);
        r.tick(&sys);
        assert_eq!(r.last_regen_for_test(), lr0, "tick with RNGEN clear regens nothing");
        // Enable: tick regens (last_regen advances to the clock).
        r.write(&sys, 0x00, 4);
        crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        r.tick(&sys);
        assert_ne!(r.last_regen_for_test(), lr0, "tick with RNGEN set regens");
        let d1 = r.read(&sys, 0x08);
        assert_ne!(d1, 0, "DR nonzero after tick");
    }

    #[test]
    fn entropy_pool_feeds_dr_and_secs_reports_fallback() {
        use std::sync::atomic::Ordering;
        // Serialized by the test harness (pool is process-global); drain
        // first so parallel leftovers cannot flake the band.
        rng_clear_entropy();
        let sys = crate::system::test_dummy_system();
        let mut boxed = Rng::new("RNG").unwrap();
        let r = boxed.as_any_mut().downcast_mut::<Rng>().unwrap();
        r.write(&sys, 0x00, 4); // RNGEN
        // Seeded: DR returns the pooled words in order, SECS clear.
        rng_seed_entropy(&[0xDEAD_BEEF, 0x1234_5678]);
        assert_eq!(rng_entropy_avail(), 2, "pool holds 2");
        crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        r.tick(&sys);
        assert_eq!(r.read(&sys, 0x08), 0xDEAD_BEEF, "first pooled word");
        assert_eq!(r.read(&sys, 0x04) & (1 << 2), 0, "SECS clear on entropy");
        crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        r.tick(&sys);
        assert_eq!(r.read(&sys, 0x08), 0x1234_5678, "second pooled word FIFO");
        // Drained: LCG fallback resumes, SECS sets.
        crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        r.tick(&sys);
        let _ = r.read(&sys, 0x08);
        assert_ne!(r.read(&sys, 0x04) & (1 << 2), 0, "SECS set on LCG fallback");
        assert_eq!(rng_entropy_avail(), 0, "pool drained");
        rng_clear_entropy();
    }

    /// SR seats are silicon-identical on both layouts (F407/F429/WB55
    /// SVDs: DRDY@0, SECS@2); the WB layer differs only in CR BYP@6
    /// (mask 0x4C vs F4 0x17) and IRQ 53 vs 80. CircuitPython's entropy
    /// reader polls SR bit0 — the pin for that contract is the F4 twin's
    /// DRDY@0 assert below (pre-fix the F4 path exposed DRDY@6 and the
    /// poll timed out into a pre-gc_init exception on pyboard_v11).
    #[test]
    fn wb_layout_drdy_bit0_byp_and_pool() {
        use std::sync::atomic::Ordering;
        rng_clear_entropy();
        let sys = crate::system::test_dummy_system();
        let mut boxed = Rng::new("RNG").unwrap();
        let r = boxed.as_any_mut().downcast_mut::<Rng>().unwrap();
        r.set_wb_layout(true);
        assert!(r.wb_layout());
        assert_eq!(r.irq_num, 53, "True_RNG IRQ on WB");
        // BYP (bit6) + RNGEN (bit2) store; a stray bit4 does not.
        r.write(&sys, 0x00, (1 << 6) | (1 << 2) | (1 << 4));
        assert_eq!(r.read(&sys, 0x00), (1 << 6) | (1 << 2), "CR mask 0x4C keeps BYP");
        rng_seed_entropy(&[0xCAFE_F00D]);
        crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        r.tick(&sys);
        // SR: DRDY at bit0, bit6 clear; SECS clear (entropy-fed).
        let sr = r.read(&sys, 0x04);
        assert_eq!(sr & 1, 1, "WB DRDY@0 after regen");
        assert_eq!(sr & (1 << 6), 0, "SEIS@6 never latches in this model");
        assert_eq!(sr & (1 << 2), 0, "WB SECS@2 clear on entropy");
        assert_eq!(r.read(&sys, 0x08), 0xCAFE_F00D, "pool word drains via WB DR");
        assert_eq!(rng_entropy_avail(), 0, "pool drained");
        // F4 twin: same SR seats (DRDY@0/SECS@2), BYP dropped by 0x17.
        // Pool is drained here, so the fallback LCG word regens: DRDY@0
        // set, SECS@2 set, and a DR read clears DRDY (not on SR read).
        let mut b2 = Rng::new("RNG").unwrap();
        let f = b2.as_any_mut().downcast_mut::<Rng>().unwrap();
        assert!(!f.wb_layout());
        f.write(&sys, 0x00, (1 << 6) | (1 << 2));
        assert_eq!(f.read(&sys, 0x00), 1 << 2, "F4 mask 0x17 drops BYP");
        crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        f.tick(&sys);
        let sr4 = f.read(&sys, 0x04);
        assert_ne!(sr4 & 1, 0, "F4 DRDY@0 (silicon seat)");
        assert_eq!(sr4 & (1 << 6), 0, "SEIS@6 never latches in this model");
        assert_ne!(sr4 & (1 << 2), 0, "F4 SECS@2 on LCG fallback");
        // DR-read-clears-DRDY is pinned deterministically by the JS mock
        // (t_rng) — here the shared INSTRUCTION_COUNT makes a same-instant
        // SR re-read racy under parallel cargo threads.
        rng_clear_entropy();
    }
}
