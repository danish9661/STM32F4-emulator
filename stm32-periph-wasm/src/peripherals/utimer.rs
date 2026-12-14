//! STM32N6 UTIMER (universal timer block @0x48000000), as exercised by
//! the OpenMV AE3 HP/HE firmware (Alif-style driver, disassembled in
//! full: `utimer_config_direction` / `utimer_set_count` /
//! `utimer_get_count` + direct register users in HP `system_tick_*`
//! and HE's PWM driver).
//!
//! Layout (derived from the drivers' address arithmetic, not a manual):
//! - Slot 0x48000000..0x4800D000: page 0 = global regs (guest sets
//!   bit11 of +0x00 in tick init; verbatim storage here), pages
//!   1..=12 = channels 0..=11 (channel n page at base+(n+1)<<12).
//! - Per-channel register offsets (within the page):
//!   +0x80 CR (bit0 EN; bit8 direction — set by config_direction
//!   dir=1; bit2 config-dependent), +0x8c/+0x90 CR1/CR2 (verbatim;
//!   tick init ORs bit11), +0xa0 CNT (count type 0),
//!   +0xa4 ARR (type 1; tick init loads 0xFFFFFFFF),
//!   +0xa8/+0xac (types 2/3), +0xb0..+0xcc (types 14-19),
//!   +0xd0 (type 8), +0xd4 CMP0 (type 10 — the WFE-timeout compare),
//!   +0xd8 (type 12), +0xe0 (type 9), +0xe4 CMP1 (type 11 — the
//!   schedule-callback compare), +0xe8 (type 13), +0xf0..+0xfc
//!   (types 4-7) — all verbatim storage except CMP0/CMP1 compare
//!   matching. +0x118 SR (HW sets bit2 on CMP0 match, bit4 on CMP1
//!   match, bit7 on counter wrap; guest writes are W1C — every
//!   handler read-modify-writes its own bit back), +0x11c IMR
//!   (1 = masked; reset all-masked 0xFF; guests unmask per use).
//! - IRQ lines (N6 vector table, HP image): CMP0 = 467, CMP1 = 469,
//!   overflow = 472. The NVIC model covers IRQ < 160, so pends for
//!   these lines are range-guarded no-ops for now (SR bits are exact;
//!   polling guests — the AE3 tick loop — never wait on the line.
//!   Widening the NVIC to 512 is the follow-up if a WFE wait stalls.)
//!
//! Counting law: 1 tick per virtual instruction (the model's clock
//! domain, same as TIM CNT live reads), which matches AE3 silicon
//! where UTIMER runs at SystemCoreClock (400 MHz; the firmware's
//! own ticks-per-us multiplier is exactly SCC_MHz). CNT advances
//! live on read/tick (delta-partitioned, §24 TIM law), gated on
//! CR bit0. Direction bit8 counts down with (ARR+1) wrap.

use crate::system::{instruction_count, System};
use super::Peripheral;

pub const UTIMER_BASE: u32 = 0x4800_0000;
pub const UTIMER_END: u32 = 0x4800_D000; // pages 0..=12
const PAGES: usize = 13;
const WORDS: usize = 0x120; // page offsets 0x000..0x480

const CR: usize = 0x80 >> 2;
const CNT: usize = 0xa0 >> 2;
const ARR: usize = 0xa4 >> 2;
const CMP0: usize = 0xd4 >> 2;
const CMP1: usize = 0xe4 >> 2;
const SR: usize = 0x118 >> 2;
const IMR: usize = 0x11c >> 2;

const SR_CMP0: u32 = 1 << 2;
const SR_CMP1: u32 = 1 << 4;
const SR_OVF: u32 = 1 << 7;

const IRQ_CMP0: i32 = 467;
const IRQ_CMP1: i32 = 469;
const IRQ_OVF: i32 = 472;
/// NVIC model capacity (IRQ_COUNT in nvic.rs): pends at/above this are
/// dropped until the NVIC widens to the N6's 480+ lines.
const NVIC_IRQ_CAP: i32 = 160;

#[derive(Clone)]
struct Page {
    words: [u32; WORDS],
    last: u64,
}

impl Default for Page {
    fn default() -> Self {
        Self { words: [0; WORDS], last: 0 }
    }
}

pub struct Utimer {
    pages: [Page; PAGES],
}

impl Utimer {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "UTIMER" {
            Some(Box::new(Self::default()))
        } else {
            None
        }
    }

    fn pend(sys: &System, irq: i32) {
        if irq < 0 || irq >= NVIC_IRQ_CAP {
            return;
        }
        if crate::system::current_core() == 1 {
            sys.p.nvic2.borrow_mut().set_intr_pending(irq);
        } else {
            sys.p.nvic.borrow_mut().set_intr_pending(irq);
        }
    }

    /// Advance channel page `p` (1..=12) to the live instruction
    /// count: exact delta-partitioned counting with (ARR+1) wrap,
    /// compare-match and overflow SR latching (+ guarded pends).
    fn advance(&mut self, sys: &System, p: usize) {
        let now = instruction_count();
        let page = &mut self.pages[p];
        let delta = now.wrapping_sub(page.last);
        page.last = now;
        if delta == 0 || page.words[CR] & 1 == 0 {
            return;
        }
        let down = page.words[CR] & 0x100 != 0;
        let arr = page.words[ARR] as u64;
        let period = arr + 1; // ARR=0xFFFFFFFF -> 2^32, no wrap arith overflow
        let cnt = page.words[CNT] as u64;
        let cmp0 = page.words[CMP0] as u64;
        let cmp1 = page.words[CMP1] as u64;

        let crossed = |cmp: u64, new: u64, wrapped: bool| -> bool {
            if delta >= period {
                return true;
            }
            if !down {
                if wrapped { cmp > cnt || cmp <= new } else { cnt < cmp && cmp <= new }
            } else if wrapped {
                cmp < cnt || cmp >= new
            } else {
                new <= cmp && cmp < cnt
            }
        };

        let (new, wrapped) = if !down {
            let total = cnt + delta;
            if total >= period {
                ((total % period) as u32, true)
            } else {
                (total as u32, false)
            }
        } else if (cnt as i128) - (delta as i128) < 0 {
            let v = (cnt as i128) - (delta as i128);
            ((((v % period as i128) + period as i128) % period as i128) as u32, true)
        } else {
            ((cnt - delta) as u32, false)
        };

        let mut pend = |irq: i32, bit: u32, page: &Page| {
            if page.words[IMR] & bit == 0 {
                Self::pend(sys, irq);
            }
        };
        if crossed(cmp0, new as u64, wrapped) {
            page.words[SR] |= SR_CMP0;
            pend(IRQ_CMP0, SR_CMP0, page);
        }
        if crossed(cmp1, new as u64, wrapped) {
            page.words[SR] |= SR_CMP1;
            pend(IRQ_CMP1, SR_CMP1, page);
        }
        if wrapped {
            page.words[SR] |= SR_OVF;
            pend(IRQ_OVF, SR_OVF, page);
        }
        page.words[CNT] = new;
    }

    fn advance_all(&mut self, sys: &System) {
        for p in 1..PAGES {
            self.advance(sys, p);
        }
    }
}

impl Default for Utimer {
    fn default() -> Self {
        let mut pages: [Page; PAGES] = Default::default();
        for page in pages.iter_mut().skip(1) {
            page.words[ARR] = 0xFFFF_FFFF; // free-running until guest loads ARR
            page.words[IMR] = 0xFF; // all event lines masked at reset
        }
        Self { pages }
    }
}

impl Peripheral for Utimer {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn tick(&mut self, sys: &System) {
        self.advance_all(sys);
    }

    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        let p = (offset >> 12) as usize;
        if p >= PAGES {
            return 0;
        }
        if p >= 1 {
            self.advance(sys, p);
        }
        let idx = ((offset & 0xFFF) >> 2) as usize;
        if idx >= WORDS {
            return 0;
        }
        self.pages[p].words[idx]
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        let p = (offset >> 12) as usize;
        if p >= PAGES {
            return;
        }
        let idx = ((offset & 0xFFF) >> 2) as usize;
        if idx >= WORDS {
            return;
        }
        if p == 0 {
            self.pages[0].words[idx] = value;
            return;
        }
        // Stamp the counter under the OLD configuration first, so a
        // CR/ARR/CMP write takes effect from exactly this instant.
        self.advance(sys, p);
        let page = &mut self.pages[p];
        match idx {
            CNT => {
                page.words[CNT] = value;
                page.last = instruction_count();
            }
            SR => {
                page.words[SR] &= !value; // W1C
            }
            IMR => {
                page.words[IMR] = value;
                // Level re-assert: an already-latched event whose line
                // the guest just unmasked pends now.
                let live = page.words[SR] & !value;
                if live & SR_CMP0 != 0 && value & SR_CMP0 == 0 {
                    Self::pend(sys, IRQ_CMP0);
                }
                if live & SR_CMP1 != 0 && value & SR_CMP1 == 0 {
                    Self::pend(sys, IRQ_CMP1);
                }
                if live & SR_OVF != 0 && value & SR_OVF == 0 {
                    Self::pend(sys, IRQ_OVF);
                }
            }
            _ => {
                page.words[idx] = value;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peripherals::Peripheral;
    use std::sync::atomic::Ordering;

    // Channel 11 page (the AE3 system-tick channel) sits at slot
    // offset 0xC000; channel 0 at 0x1000. Tests drive the model
    // through the dummy system (minimal map, UTIMER claimed) so the
    // claim + register semantics are pinned together. The global
    // INSTRUCTION_COUNT is shared, so advancing assertions are
    // relative (>=) except where enable-gating makes them exact.

    fn tick_addr(ch: u32, off: u32) -> u32 {
        UTIMER_BASE + (ch + 1) * 0x1000 + off
    }

    #[test]
    fn utimer_cnt_advances_only_when_enabled() {
        let sys = crate::system::test_dummy_system();
        let cr = tick_addr(11, 0x80);
        let cnt = tick_addr(11, 0xa0);
        let mut p = sys.p.read(&sys, cnt, 4);
        // Disabled: counter frozen across a long advance.
        crate::system::INSTRUCTION_COUNT.fetch_add(10_000, Ordering::Relaxed);
        assert_eq!(sys.p.read(&sys, cnt, 4), p, "CNT moved with CR.EN=0");
        // Enable (CR bit0, the config_direction dir=0 store).
        sys.p.write(&sys, cr, 4, 1);
        p = sys.p.read(&sys, cnt, 4);
        crate::system::INSTRUCTION_COUNT.fetch_add(1_000, Ordering::Relaxed);
        let now = sys.p.read(&sys, cnt, 4);
        let delta = now.wrapping_sub(p);
        assert!(delta >= 1000, "CNT advance {delta} < 1000 after enable");
        // ARR max-load (tick init's set_count type1) keeps counting.
        sys.p.write(&sys, tick_addr(11, 0xa4), 4, 0xFFFF_FFFF);
        p = sys.p.read(&sys, cnt, 4);
        crate::system::INSTRUCTION_COUNT.fetch_add(500, Ordering::Relaxed);
        let now = sys.p.read(&sys, cnt, 4);
        assert!(now.wrapping_sub(p) >= 500, "CNT stalled after ARR load");
    }

    #[test]
    fn utimer_overflow_wraps_and_sr_is_w1c() {
        let sys = crate::system::test_dummy_system();
        sys.p.write(&sys, tick_addr(0, 0x80), 4, 1); // CR.EN
        sys.p.write(&sys, tick_addr(0, 0xa4), 4, 99); // ARR
        sys.p.write(&sys, tick_addr(0, 0xa0), 4, 90); // CNT
        crate::system::INSTRUCTION_COUNT.fetch_add(20, Ordering::Relaxed);
        // 90 + >=20 counts with period 100 -> wrapped to 10-ish, SR.7 set.
        let sr = sys.p.read(&sys, tick_addr(0, 0x118), 4);
        assert_ne!(sr & SR_OVF, 0, "overflow did not latch SR bit7 (sr={sr:#x})");
        let cnt = sys.p.read(&sys, tick_addr(0, 0xa0), 4);
        assert!(cnt < 50, "CNT did not wrap at ARR (cnt={cnt})");
        // W1C: writing the bit back (the handler pattern) clears it.
        sys.p.write(&sys, tick_addr(0, 0x118), 4, SR_OVF);
        let sr = sys.p.read(&sys, tick_addr(0, 0x118), 4);
        assert_eq!(sr & SR_OVF, 0, "SR bit7 did not W1C-clear");
    }

    #[test]
    fn utimer_compare_match_latches_sr_once_on_crossing() {
        let sys = crate::system::test_dummy_system();
        sys.p.write(&sys, tick_addr(1, 0x80), 4, 1);
        sys.p.write(&sys, tick_addr(1, 0xd4), 4, 50); // CMP0
        sys.p.write(&sys, tick_addr(1, 0xa0), 4, 40); // CNT
        crate::system::INSTRUCTION_COUNT.fetch_add(20, Ordering::Relaxed);
        let sr = sys.p.read(&sys, tick_addr(1, 0x118), 4);
        assert_ne!(sr & SR_CMP0, 0, "CMP0 crossing did not latch SR bit2");
        // Clear it; further counting past the compare must NOT relatch
        // (crossing-only, no level retrigger).
        sys.p.write(&sys, tick_addr(1, 0x118), 4, SR_CMP0);
        crate::system::INSTRUCTION_COUNT.fetch_add(5, Ordering::Relaxed);
        let sr = sys.p.read(&sys, tick_addr(1, 0x118), 4);
        assert_eq!(sr & SR_CMP0, 0, "CMP0 relatched without a new crossing");
    }

    #[test]
    fn utimer_down_count_wraps_at_zero() {
        let sys = crate::system::test_dummy_system();
        sys.p.write(&sys, tick_addr(2, 0x80), 4, 1 | 0x100); // EN | DIR down
        sys.p.write(&sys, tick_addr(2, 0xa4), 4, 99); // ARR (reload value)
        sys.p.write(&sys, tick_addr(2, 0xa0), 4, 10); // CNT
        crate::system::INSTRUCTION_COUNT.fetch_add(25, Ordering::Relaxed);
        let cnt = sys.p.read(&sys, tick_addr(2, 0xa0), 4);
        // 10 - >=25 mod 100 -> in [85, 99] window (85 exact at delta 25).
        assert!((85..=99).contains(&cnt), "down-count wrap wrong (cnt={cnt})");
        let sr = sys.p.read(&sys, tick_addr(2, 0x118), 4);
        assert_ne!(sr & SR_OVF, 0, "underflow did not latch SR bit7");
    }

    #[test]
    fn utimer_storage_regs_round_trip_and_imr_resets_masked() {
        let sys = crate::system::test_dummy_system();
        // CR1/CR2-style storage + type regs the drivers poke directly.
        for off in [0x8c, 0x90, 0xa8, 0xd0, 0xe0, 0xf0] {
            sys.p.write(&sys, tick_addr(3, off), 4, 0x800);
            assert_eq!(sys.p.read(&sys, tick_addr(3, off), 4), 0x800, "off {off:#x} did not round-trip");
        }
        // Global page storage (tick init ORs bit11 of +0x00).
        sys.p.write(&sys, UTIMER_BASE, 4, 0x800);
        assert_eq!(sys.p.read(&sys, UTIMER_BASE, 4), 0x800);
        // IMR reset: all-masked (guests unmask per use).
        assert_eq!(sys.p.read(&sys, tick_addr(4, 0x11c), 4), 0xFF);
    }
}
