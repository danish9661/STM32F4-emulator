//! HSEM (hardware semaphore) — STM32WB55.
//!
//! Register layout, reset values and the IRQ number are taken verbatim
//! from the STM32WB55 SVD (`site/vendor/stm32wb55xx.svd`): base
//! 0x58001400, `HSEM` = IRQ 46 (the CM4 SVD lists the one shared line;
//! there are no separate C1/C2 lines in it). 32 semaphores (HWCFGR1
//! NBSEM reset = 0x20): the plain lock registers R0..R31 @0x00, the
//! read-lock registers RLR0..RLR31 @0x80, the per-core interrupt
//! banks C1IER0/C1ICR/C1ISR/C1MISR @0x100 and C2* @0x110, CR @0x140,
//! KEYR @0x144, and the identification block @0x3EC.
//!
//! Semantics implemented (RM0434 shape, SVD fields):
//! - R[n] LOCK bit31 RO, COREID bits11:8 RO, PROCID bits7:0 RO. A
//!   WRITE to R[n] attempts the lock with the COREID/PROCID carried in
//!   the write value: it takes effect only while the semaphore is
//!   free (a second attempt by anyone leaves the owner untouched and
//!   reads back the current owner's LOCK|COREID|PROCID).
//! - RLR[n] is the read-lock view: reading it locks a free semaphore
//!   under the ACCESSING core's AXI identity (CM4: COREID 4 / PROCID 0
//!   — proven by the MicroPython WB55 guest, which polls
//!   `RLR3 == 0x80000400` at boot; stamping (0,0) hung it forever)
//!   but raises NO interrupt flag for the other core (that silence is
//!   the read-lock's purpose: peek-and-take without notifying). Writes
//!   to RLR are ignored. Limitation: the stamp is always the main
//!   (CM4) core's — the shared model has no per-access core tag, so a
//!   future WB55 CM0+ core2 would read-lock as CM4 too.
//! - Release: CR with KEY bits31:16 == 0xA5C3 (the clear key) releases
//!   every semaphore whose stored COREID equals CR.COREID bits11:8.
//!   A wrong key releases nothing.
//! - KEYR arms interrupt clearing: ICR writes clear ISR bits only
//!   after a KEYR write whose KEY field (bits31:16) is 0xA5C3; a wrong
//!   key disarms. (KEYR reads 0.)
//! - ISR bits are state-change flags for the OTHER core: a lock or
//!   free by coreid 0 sets C2ISR, by coreid 1 sets C1ISR, by any other
//!   COREID sets both banks. MISR = ISR & IER (live). IRQ 46 pends
//!   level-style while either bank's MISR is nonzero and is cleared
//!   when it drops (Ipcc evaluate() pattern).
//!
//! Single-core honesty: both "cores" are views onto this one model.
//! Core identity is exactly what the guest wrote: R-write COREID for
//! locks, the C1/C2 register bank for IER/ICR/ISR. A C2-bank read of
//! R[n] therefore observes a C1 lock (owner COREID 0) — there is one
//! shared semaphore array, as on silicon.

use crate::system::System;
use super::Peripheral;

/// HSEM shared IRQ line (SVD `HSEM`).
pub const HSEM_IRQ: i32 = 46;
/// Semaphore clear key (CR/KEYR KEY field, bits 31:16).
pub const HSEM_CLEAR_KEY: u32 = 0xA5C3;
/// Number of semaphores (HWCFGR1.NBSEM reset value).
pub const HSEM_COUNT: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Sem {
    /// (COREID, PROCID) of the owner; None = free.
    owner: Option<(u8, u8)>,
}

#[derive(Debug)]
pub struct Hsem {
    /// AXI COREID stamped by an RLR read-lock (the accessing core's
    /// identity): WB55 CM4 = 4 (default, MicroPython-proven), H7 CM7
    /// = 3 (mod.rs flips base 0x58026400; Zephyr LL_HSEM_1StepLock
    /// polls RLRn == LOCK|(3<<8) there — RM0433 HSEM COREID field).
    rlr_coreid: u8,
    sems: [Sem; HSEM_COUNT],
    c1ier: u32,
    c2ier: u32,
    c1isr: u32,
    c2isr: u32,
    icr_armed: bool,
}

impl Default for Hsem {
    fn default() -> Self {
        Self {
            rlr_coreid: 4,
            sems: [Sem { owner: None }; HSEM_COUNT],
            c1ier: 0,
            c2ier: 0,
            c1isr: 0,
            c2isr: 0,
            icr_armed: false,
        }
    }
}

const fn sem_word(owner: Option<(u8, u8)>) -> u32 {
    match owner {
        Some((coreid, procid)) => 0x8000_0000 | ((coreid as u32) << 8) | procid as u32,
        None => 0,
    }
}

impl Hsem {
    /// Set the AXI COREID an RLR read-lock stamps (mod.rs from_svd:
    /// H7 base 0x58026400 -> CM7 = 3; WB55 default stays CM4 = 4).
    pub fn set_rlr_coreid(&mut self, coreid: u8) {
        self.rlr_coreid = coreid;
    }

    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "HSEM" { Some(Box::new(Self::default())) } else { None }
    }

    /// Flag the state change for the bank(s) that are NOT the actor:
    /// coreid 0 notifies C2, coreid 1 notifies C1, anything else both.
    fn notify_other(&mut self, coreid: u8, idx: usize) {
        let bit = 1u32 << idx;
        if coreid != 0 { self.c1isr |= bit; }
        if coreid != 1 { self.c2isr |= bit; }
    }

    /// Level-evaluate IRQ 46 from the masked status of both banks:
    /// pend while asserted, clear while deasserted (a level line
    /// dropping must not leave a stale NVIC pending bit behind).
    fn evaluate(&self, sys: &System) {
        let active = (self.c1isr & self.c1ier) != 0 || (self.c2isr & self.c2ier) != 0;
        let mut nvic = sys.p.nvic.borrow_mut();
        if active { nvic.set_intr_pending(HSEM_IRQ); } else { nvic.clear_pending(HSEM_IRQ); }
    }
}

impl Peripheral for Hsem {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00..=0x7C => {
                let idx = (offset / 4) as usize;
                sem_word(self.sems[idx].owner)
            }
            0x80..=0xFC => {
                // Read-lock: a read of a free semaphore takes it under
                // the accessing core's identity (CM4: COREID 4, PROCID
                // 0 — the WB55 guest polls RLR3 == 0x80000400) WITHOUT
                // flagging the other core.
                let idx = ((offset - 0x80) / 4) as usize;
                if self.sems[idx].owner.is_none() {
                    self.sems[idx].owner = Some((self.rlr_coreid, 0));
                }
                sem_word(self.sems[idx].owner)
            }
            0x100 => self.c1ier,
            0x104 => 0, // C1ICR write-only
            0x108 => self.c1isr,
            0x10C => self.c1isr & self.c1ier,
            0x110 => self.c2ier,
            0x114 => 0, // C2ICR write-only
            0x118 => self.c2isr,
            0x11C => self.c2isr & self.c2ier,
            0x140 => 0, // CR write-only
            0x144 => 0, // KEYR write-only
            0x3EC => 0x0000_0084, // HWCFGR2 (SVD resetValue)
            0x3F0 => 0x0000_0220, // HWCFGR1: NBINT=2, NBSEM=32
            0x3F4 => 0x0000_0020, // VERR
            0x3F8 => 0x0010_0072, // IPIDR
            0x3FC => 0xA3C5_DD01, // SIDR
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00..=0x7C => {
                // Lock attempt: succeeds only while free. The claimed
                // identity is carried in the write value itself.
                let idx = (offset / 4) as usize;
                if self.sems[idx].owner.is_none() {
                    let coreid = ((value >> 8) & 0xF) as u8;
                    let procid = (value & 0xFF) as u8;
                    self.sems[idx].owner = Some((coreid, procid));
                    self.notify_other(coreid, idx);
                }
            }
            0x80..=0xFC => {} // RLR writes ignored (read-lock view)
            0x100 => self.c1ier = value,
            0x104 => {
                if self.icr_armed { self.c1isr &= !value; }
            }
            0x10C => {} // MISR read-only
            0x110 => self.c2ier = value,
            0x114 => {
                if self.icr_armed { self.c2isr &= !value; }
            }
            0x11C => {} // MISR read-only
            0x140 => {
                // CR release: correct key + matching COREID frees
                // every semaphore that core owns.
                let key = (value >> 16) & 0xFFFF;
                let coreid = ((value >> 8) & 0xF) as u8;
                if key == HSEM_CLEAR_KEY {
                    for idx in 0..HSEM_COUNT {
                        if self.sems[idx].owner.map(|o| o.0) == Some(coreid) {
                            self.sems[idx].owner = None;
                            self.notify_other(coreid, idx);
                        }
                    }
                }
            }
            0x144 => {
                let key = (value >> 16) & 0xFFFF;
                self.icr_armed = key == HSEM_CLEAR_KEY;
            }
            _ => {}
        }
        self.evaluate(sys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sem(sys: &System, boxed: &mut Box<dyn Peripheral>, idx: u32) -> u32 {
        boxed.read(sys, idx * 4)
    }

    #[test]
    fn reset_values_match_svd() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Hsem::new("HSEM").unwrap();
        assert!(boxed.as_any_mut().downcast_mut::<Hsem>().is_some());
        assert_eq!(boxed.read(&sys, 0x3F0), 0x220, "HWCFGR1 NBINT=2 NBSEM=32");
        assert_eq!(boxed.read(&sys, 0x3EC), 0x84, "HWCFGR2");
        assert_eq!(boxed.read(&sys, 0x3F4), 0x20, "VERR");
        assert_eq!(boxed.read(&sys, 0x3F8), 0x0010_0072, "IPIDR");
        assert_eq!(boxed.read(&sys, 0x3FC), 0xA3C5_DD01, "SIDR");
        for i in 0..4 {
            assert_eq!(boxed.read(&sys, i * 4), 0, "R{i} free at reset");
        }
        assert_eq!(boxed.read(&sys, 0x108), 0, "C1ISR reset");
        assert_eq!(boxed.read(&sys, 0x118), 0, "C2ISR reset");
        assert_eq!(boxed.read(&sys, 0x100), 0, "C1IER reset");
    }

    #[test]
    fn lock_second_attempt_fails_release_needs_key() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Hsem::new("HSEM").unwrap();
        // Core 0 / proc 0x42 takes semaphore 0.
        boxed.write(&sys, 0x00, 0x42);
        assert_eq!(sem(&sys, &mut boxed, 0), 0x8000_0042, "locked, owner 0/0x42");
        // Second attempt (core 1 / proc 0x99) must not steal it.
        boxed.write(&sys, 0x00, (1 << 8) | 0x99);
        assert_eq!(sem(&sys, &mut boxed, 0), 0x8000_0042, "second lock attempt fails");
        // Release with a wrong key: still locked.
        boxed.write(&sys, 0x140, (0x1234 << 16) | (0 << 8));
        assert_eq!(sem(&sys, &mut boxed, 0), 0x8000_0042, "wrong clear key frees nothing");
        // Release with the right key but the wrong core: still locked.
        boxed.write(&sys, 0x140, (HSEM_CLEAR_KEY << 16) | (1 << 8));
        assert_eq!(sem(&sys, &mut boxed, 0), 0x8000_0042, "other core's CR frees nothing");
        // Correct key + owner core: freed.
        boxed.write(&sys, 0x140, (HSEM_CLEAR_KEY << 16) | (0 << 8));
        assert_eq!(sem(&sys, &mut boxed, 0), 0, "release frees semaphore 0");
    }

    #[test]
    fn c2_view_sees_c1_lock_and_irq_needs_armed_clear() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Hsem::new("HSEM").unwrap();
        // CPU2 enables the semaphore-0 interrupt in its bank; CPU1 locks.
        boxed.write(&sys, 0x110, 1); // C2IER0 bit0
        boxed.write(&sys, 0x00, 0x07); // C1 (coreid 0) proc 7 takes sem 0
        assert_eq!(boxed.read(&sys, 0x118) & 1, 1, "C2ISR sees C1's lock");
        assert_eq!(boxed.read(&sys, 0x11C) & 1, 1, "C2MISR masked-in");
        assert_eq!(boxed.read(&sys, 0x108) & 1, 0, "C1ISR not flagged for its own lock");
        assert!(sys.p.nvic.borrow().irq_pending(HSEM_IRQ), "IRQ46 pended");
        // ICR without the KEYR arming is ignored.
        boxed.write(&sys, 0x114, 1); // C2ICR bit0
        assert_eq!(boxed.read(&sys, 0x118) & 1, 1, "unarmed ICR clears nothing");
        // Wrong key does not arm either.
        boxed.write(&sys, 0x144, 0xBEEF << 16);
        boxed.write(&sys, 0x114, 1);
        assert_eq!(boxed.read(&sys, 0x118) & 1, 1, "wrong KEYR key does not arm");
        // Correct key arms; ICR clears the flag and the IRQ level drops.
        boxed.write(&sys, 0x144, HSEM_CLEAR_KEY << 16);
        boxed.write(&sys, 0x114, 1);
        assert_eq!(boxed.read(&sys, 0x118) & 1, 0, "armed ICR clears C2ISR");
        assert!(!sys.p.nvic.borrow().irq_pending(HSEM_IRQ), "IRQ46 drops with MISR");
    }

    #[test]
    fn rlr_read_locks_silently() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Hsem::new("HSEM").unwrap();
        boxed.write(&sys, 0x110, 1 << 3); // C2IER0 sem3
        let v = boxed.read(&sys, 0x80 + 3 * 4); // RLR3 read-lock
        assert_ne!(v & 0x8000_0000, 0, "RLR read returns locked");
        // Silicon stamps the accessing (CM4) core's identity:
        // COREID=4 <<8 | PROCID=0. The MicroPython WB55 guest polls
        // exactly 0x80000400 at boot — (0,0) hung it forever.
        assert_eq!(v, 0x8000_0400, "RLR read-lock stamps CM4 identity (4,0)");
        assert_eq!(boxed.read(&sys, 0x118) & (1 << 3), 0, "read-lock raises no C2 flag");
        assert!(!sys.p.nvic.borrow().irq_pending(HSEM_IRQ), "read-lock pends nothing");
        assert_eq!(sem(&sys, &mut boxed, 3), 0x8000_0400, "R3 shows the read-lock");
        boxed.write(&sys, 0x140, (HSEM_CLEAR_KEY << 16) | (0 << 8));
        assert_eq!(sem(&sys, &mut boxed, 3), 0x8000_0400, "core-0 CR does not release a CM4 lock");
        boxed.write(&sys, 0x140, (HSEM_CLEAR_KEY << 16) | (4 << 8));
        assert_eq!(sem(&sys, &mut boxed, 3), 0, "read-lock released by owner-core CR");
    }

    #[test]
    fn rlr_stamp_coreid_is_per_instance() {
        // H7 silicon (RM0433): the RLR read-lock stamps the accessing
        // core's AXI identity — CM7 COREID=3. Zephyr's
        // LL_HSEM_1StepLock polls RLRn == LOCK|LL_HSEM_COREID
        // (0x80000300 on CM7); stamping the WB55 CM4 identity (4)
        // made Zephyr on STM32H745 exhaust its retry and k_panic
        // (fwhunt11 lane-A7 census). Default stays WB55 CM4=4.
        let sys = crate::system::test_dummy_system();
        let mut boxed = Hsem::new("HSEM").unwrap();
        let u = boxed.as_any_mut().downcast_mut::<Hsem>().unwrap();
        u.set_rlr_coreid(3);
        let v = boxed.read(&sys, 0x80 + 3 * 4); // RLR3
        assert_eq!(v, 0x8000_0300, "RLR read-lock stamps CM7 identity (3,0)");
        assert_eq!(sem(&sys, &mut boxed, 3), 0x8000_0300, "R3 shows CM7 read-lock");
    }

    #[test]
    fn names_claimed_exactly() {
        assert!(Hsem::new("HSEM").is_some());
        assert!(Hsem::new("HSEM1").is_none(), "exact-name claim, no prefix swallow");
        assert!(Hsem::new("IPCC").is_none());
    }
}
