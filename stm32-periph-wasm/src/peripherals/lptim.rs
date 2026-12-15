//! LPTIM1/LPTIM2 (low-power timers) — STM32WB55 + STM32F746.
//!
//! Register layout and reset values from the SVDs (`site/vendor/
//! stm32wb55xx.svd`, `stm32f746.svd`): ISR@0x0, ICR@0x4, IER@0x8,
//! CFGR@0xC, CR@0x10, CMP@0x14, ARR@0x18 (reset 1), CNT@0x1C, and
//! OR@0x20 (WB only; the F746 block ends at CNT). 16-bit counter.
//!
//! Fidelity:
//! - Internal-clock path (CKSEL=0, timer mode): the counter is an
//!   up-counter clocked from the virtual instruction clock, divided
//!   by 2^PRESC (CFGR PRESC[11:9]). CKSEL=1 (external clock),
//!   COUNTMODE=1 (counter mode) and ENC=1 (encoder mode) hold the
//!   internal path — those count only via host pulses
//!   (`ext_pulse` / the `lptim_ext_pulse` export), prescaled by the
//!   same PRESC divider. Counting needs ENABLE plus CNTSTRT
//!   (continuous) or SNGSTRT (single-shot: stops at the first ARR
//!   match and clears both SNGSTRT and ENABLE, as silicon does).
//! - PRELOAD (CFGR bit22): ARR/CMP writes go to shadow registers
//!   (readback returns the shadow) and transfer to the active
//!   registers at the update event — counter start (CNTSTRT/
//!   SNGSTRT rising) or an ARR match — where ARROK/CMPOK latch.
//!   PRELOAD=0 keeps the immediate-update contract (writes land
//!   active at once, OK flags latch on the write). In one
//!   arithmetic `advance()` spanning several periods with a pending
//!   shadow, the transfer applies at the end of the delta (the
//!   period in flight keeps the old ARR); the single-step external
//!   path transfers exactly at the match.
//! - Encoder mode (ENC=1): pulses carry a sign (+1 up / -1 down);
//!   direction reversals latch UP/DOWN (the SVD direction-change
//!   flags — this SVD family has no CE1RS/CE2RS/CEF bits) and pend
//!   IRQ when UPIE/DOWNIE enabled. Counter mode (ENC=0,
//!   COUNTMODE=1, CKSEL=1) counts every pulse up, sign ignored.
//!   EXTTRIG (TRIGEN waveform triggers) never sets: no trigger
//!   source exists in this model.
//! - CNT is read-live (advance() runs on read, the TIM CNT pattern)
//!   and RSTARE clears it after the read. CNT is RO (silicon):
//!   writes are ignored; COUNTRST (CR bit3) resets CNT to 0 and
//!   self-clears.
//! - IRQ numbers differ per chip for LPTIM1 (WB55 = 47, F746 = 93 per
//!   their SVD interrupt lists; WB LPTIM2 = 48). The name default is
//!   the WB55 number; `from_svd` overrides it from the SVD's own
//!   interrupt value (set_irq hook in mod.rs), so each map pends its
//!   silicon line.

use crate::system::{System, instruction_count};
use super::Peripheral;

// ISR/IER/ICR flag bits (SVD field positions).
const CMPM: u32 = 1 << 0;
const ARRM: u32 = 1 << 1;
const EXTTRIG: u32 = 1 << 2;
const CMPOK: u32 = 1 << 3;
const ARROK: u32 = 1 << 4;
const UP: u32 = 1 << 5;
const DOWN: u32 = 1 << 6;
const FLAG_MASK: u32 = CMPM | ARRM | EXTTRIG | CMPOK | ARROK | UP | DOWN;

// CFGR fields.
const CFGR_MASK: u32 = (1 << 24) // ENC
    | (1 << 23)                  // COUNTMODE
    | (1 << 22)                  // PRELOAD
    | (1 << 21)                  // WAVPOL
    | (1 << 20)                  // WAVE
    | (1 << 19)                  // TIMOUT
    | (0x3 << 17)                // TRIGEN
    | (0x7 << 13)                // TRIGSEL
    | (0x7 << 9)                 // PRESC
    | (0x3 << 6)                 // TRGFLT
    | (0x3 << 3)                 // CKFLT
    | (0x3 << 1)                 // CKPOL
    | 1;                         // CKSEL

// CR bits.
const CR_ENABLE: u32 = 1 << 0;
const CR_SNGSTRT: u32 = 1 << 1;
const CR_CNTSTRT: u32 = 1 << 2;
const CR_COUNTRST: u32 = 1 << 3;
const CR_RSTARE: u32 = 1 << 4;

#[derive(Debug)]
pub struct Lptim {
    name: String,
    isr: u32,
    ier: u32,
    cfgr: u32,
    cr: u32,
    /// Active compare/autoreload (drive the counter).
    cmp: u32,
    arr: u32,
    /// PRELOAD shadow registers (guest-written when PRELOAD=1;
    /// mirrored to the active pair in immediate mode).
    cmp_shadow: u32,
    arr_shadow: u32,
    cnt: u32,
    or_: u32,
    last_tick: u64,
    irq_num: i32,
    /// External-pulse prescaler remainder (pulses seen mod 2^PRESC).
    ext_presc: u32,
    /// Last encoder direction (true = up); reversals latch UP/DOWN.
    dir_up: bool,
}

impl Lptim {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        let irq = match name {
            "LPTIM1" => 47, // WB55 SVD; F746 override via set_irq (93)
            "LPTIM2" => 48, // WB55 SVD
            // H7 LPTIM3/4/5 (40002800-class seats on D3): identical
            // register map to LPTIM1; the mod.rs SVD hook overrides
            // the IRQ from the map (H743: 139/140/141).
            "LPTIM3" => 139, "LPTIM4" => 140, "LPTIM5" => 141,
            // H5 LPTIM6 (SVD interrupt 130; mod.rs override re-asserts).
            "LPTIM6" => 130,
            // Digitless "LPTIM" = STM32F413's sole LPTIM (ST SVD names
            // it without a digit): LPTIM1_IRQn = 97 (stm32f413xx.h).
            // The F413 SVD misfiles I2C3_EV/ER (72/73) on this block,
            // so the mod.rs SVD override deliberately excludes the
            // digitless name (DFSDM-misfile precedent).
            "LPTIM" => 97,
            _ => return None,
        };
        Some(Box::new(Self {
            name: name.to_string(),
            isr: 0,
            ier: 0,
            cfgr: 0,
            cr: 0,
            cmp: 0,
            arr: 1, // SVD resetValue
            cmp_shadow: 0,
            arr_shadow: 1, // SVD resetValue
            cnt: 0,
            or_: 0,
            last_tick: instruction_count(),
            irq_num: irq,
            ext_presc: 0,
            dir_up: true,
        }))
    }

    /// SVD-content IRQ override (mod.rs from_svd): the map's own
    /// interrupt value wins over the name default.
    pub(crate) fn set_irq(&mut self, irq: i32) {
        self.irq_num = irq;
    }

    /// Current IRQ line (scope probe for the from_svd override pin).
    pub(crate) fn irq_num(&self) -> i32 {
        self.irq_num
    }

    fn prescaler_div(&self) -> u64 {
        1u64 << ((self.cfgr >> 9) & 0x7)
    }

    /// Advance the counter by the elapsed instruction-clock ticks.
    /// Prescaler remainder is preserved (last_tick moves only by the
    /// consumed steps), and matches are computed arithmetically over
    /// the whole delta — no per-tick loop.
    fn advance(&mut self, sys: &System) {
        let now = instruction_count();
        let delta = now.wrapping_sub(self.last_tick);
        let div = self.prescaler_div();
        let steps = delta / div;
        if steps == 0 {
            return;
        }
        self.last_tick = self.last_tick.wrapping_add(steps.wrapping_mul(div));

        // Gates (module doc): enable + a start bit, internal clock
        // in timer mode only — CKSEL=1 (external), COUNTMODE=1
        // (counter) and ENC=1 (encoder) count host pulses instead.
        if self.cr & CR_ENABLE == 0 || self.cr & (CR_CNTSTRT | CR_SNGSTRT) == 0 {
            return;
        }
        if self.cfgr & 1 != 0 || self.cfgr & (1 << 23) != 0 || self.cfgr & (1 << 24) != 0 {
            return;
        }

        let arr = self.arr as u64;
        let period = arr + 1;
        let before = self.cnt as u64;
        let total = before + steps;
        let wraps = total / period;
        let after = total % period;
        let cmp = self.cmp as u64;

        let cmp_hit = cmp <= arr
            && ((wraps > 0 && (cmp > before || cmp <= after))
                || (wraps == 0 && before < cmp && cmp <= after));
        let arr_hit = wraps > 0;

        self.cnt = after as u32;
        if cmp_hit {
            self.isr |= CMPM;
            if self.ier & CMPM != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(self.irq_num);
            }
        }
        if arr_hit {
            self.isr |= ARRM;
            if self.ier & ARRM != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(self.irq_num);
            }
            if self.cr & CR_SNGSTRT != 0 && self.cr & CR_CNTSTRT == 0 {
                // Single-shot completes at the first ARR match.
                self.cr &= !(CR_SNGSTRT | CR_ENABLE);
            }
            if self.cfgr & (1 << 22) != 0 {
                // Update event transfers the preload shadows.
                self.transfer_preload();
            }
        }
    }

    fn preload_on(&self) -> bool {
        self.cfgr & (1 << 22) != 0
    }

    /// Update event: shadow ARR/CMP become active, OK flags latch.
    fn transfer_preload(&mut self) {
        self.arr = self.arr_shadow;
        self.cmp = self.cmp_shadow;
        self.isr |= ARROK | CMPOK;
    }

    /// ARR match side effects shared by the internal and external
    /// paths: ARRM (+IRQ), preload transfer, single-shot stop.
    fn arr_match(&mut self, sys: &System) {
        self.isr |= ARRM;
        if self.ier & ARRM != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(self.irq_num);
        }
        if self.preload_on() {
            self.transfer_preload();
        }
        if self.cr & CR_SNGSTRT != 0 && self.cr & CR_CNTSTRT == 0 {
            self.cr &= !(CR_SNGSTRT | CR_ENABLE);
        }
    }

    /// One external clock/encoder pulse (host-injected; there is no
    /// pin source in this model). `dir` is the encoder direction
    /// (+1 up, -1 down; any negative counts down); in counter mode
    /// (ENC=0) every pulse counts up regardless of sign. No-op
    /// unless the timer is enabled+started and the external path
    /// is selected (CKSEL=1, or encoder mode which implies the
    /// external encoder inputs). PRESC divides the pulse train.
    pub fn ext_pulse(&mut self, sys: &System, dir: i32) {
        let enc = self.cfgr & (1 << 24) != 0;
        if !enc && self.cfgr & 1 == 0 {
            return; // internal clock selected: pulses do not exist
        }
        if self.cr & CR_ENABLE == 0 || self.cr & (CR_CNTSTRT | CR_SNGSTRT) == 0 {
            return;
        }
        self.ext_presc = self.ext_presc.wrapping_add(1);
        if (self.ext_presc as u64) < self.prescaler_div() {
            return;
        }
        self.ext_presc = 0;
        let up = if enc { dir >= 0 } else { true };
        self.step_once(sys, up);
    }

    fn step_once(&mut self, sys: &System, up: bool) {
        if up != self.dir_up {
            // Direction reversal: latch UP/DOWN (+IRQ when enabled).
            self.dir_up = up;
            let flag = if up { UP } else { DOWN };
            self.isr |= flag;
            if self.ier & flag != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(self.irq_num);
            }
        }
        let mut wrapped = false;
        if up {
            self.cnt += 1;
            if self.cnt > self.arr {
                self.cnt = 0;
                wrapped = true;
            }
        } else if self.cnt == 0 {
            self.cnt = self.arr;
            wrapped = true;
        } else {
            self.cnt -= 1;
        }
        if self.cmp <= self.arr && self.cnt == self.cmp {
            self.isr |= CMPM;
            if self.ier & CMPM != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(self.irq_num);
            }
        }
        if wrapped {
            self.arr_match(sys);
        }
    }
}

/// Host/JS-driven external pulse on LPTIM `name` ("LPTIM1"/"LPTIM2"):
/// `dir` >= 0 counts up, < 0 counts down (encoder mode; counter
/// mode counts up regardless). Mirrors `tim_encoder_step`.
pub fn lptim_ext_pulse(sys: &System, name: &str, dir: i32) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        let Some(l) = b.as_any_mut().downcast_mut::<Lptim>() else { continue };
        if l.name == name {
            l.ext_pulse(sys, dir);
        }
    }
}

impl Peripheral for Lptim {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn tick(&mut self, sys: &System) {
        self.advance(sys);
    }

    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.isr,
            0x04 => 0, // ICR is the clear register (write-only)
            0x08 => self.ier,
            0x0C => self.cfgr,
            0x10 => self.cr & !CR_COUNTRST, // COUNTRST self-clears
            // With PRELOAD=1 the readback is the shadow register.
            0x14 => if self.preload_on() { self.cmp_shadow } else { self.cmp },
            0x18 => if self.preload_on() { self.arr_shadow } else { self.arr },
            0x1C => {
                self.advance(sys);
                let cnt = self.cnt;
                if self.cr & CR_RSTARE != 0 {
                    self.cnt = 0;
                }
                cnt
            }
            0x20 => self.or_,
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {} // ISR read-only; clear via ICR
            0x04 => self.isr &= !(value & FLAG_MASK),
            0x08 => self.ier = value & FLAG_MASK,
            0x0C => self.cfgr = value & CFGR_MASK,
            0x10 => {
                if value & CR_COUNTRST != 0 {
                    self.cnt = 0;
                    self.dir_up = true;
                }
                let was_started = self.cr & (CR_CNTSTRT | CR_SNGSTRT) != 0;
                self.cr = value & (CR_ENABLE | CR_SNGSTRT | CR_CNTSTRT | CR_RSTARE);
                // Counter start is an update event: pending preload
                // shadows load into the active registers.
                if !was_started && self.cr & (CR_CNTSTRT | CR_SNGSTRT) != 0 && self.preload_on() {
                    self.transfer_preload();
                }
            }
            0x14 => {
                let v = value & 0xFFFF;
                self.cmp_shadow = v;
                if self.preload_on() {
                    self.isr &= !CMPOK; // latches at the update transfer
                } else {
                    self.cmp = v;
                    self.isr |= CMPOK;
                }
            }
            0x18 => {
                let v = value & 0xFFFF;
                self.arr_shadow = v;
                if self.preload_on() {
                    self.isr &= !ARROK;
                } else {
                    self.arr = v;
                    self.isr |= ARROK;
                }
            }
            0x1C => {} // CNT is read-only on silicon
            0x20 => self.or_ = value & 0x3,
            _ => {}
        }
        let _ = sys;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn bump(n: u64) {
        crate::system::INSTRUCTION_COUNT.fetch_add(n, Ordering::Relaxed);
    }

    #[test]
    fn reset_values_match_svd() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Lptim::new("LPTIM1").unwrap();
        assert!(boxed.as_any_mut().downcast_mut::<Lptim>().is_some());
        assert_eq!(boxed.read(&sys, 0x18), 1, "ARR reset = 1 (SVD)");
        assert_eq!(boxed.read(&sys, 0x1C), 0, "CNT reset");
        assert_eq!(boxed.read(&sys, 0x00), 0, "ISR reset");
        assert_eq!(boxed.read(&sys, 0x10), 0, "CR reset");
        assert_eq!(boxed.read(&sys, 0x14), 0, "CMP reset");
    }

    #[test]
    fn counter_advances_cmp_and_arr_match_pend_irq() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Lptim::new("LPTIM1").unwrap();
        boxed.write(&sys, 0x18, 9); // ARR = 9 (period 10)
        boxed.write(&sys, 0x14, 5); // CMP = 5
        boxed.write(&sys, 0x08, CMPM | ARRM); // IER
        boxed.write(&sys, 0x04, CMPOK | ARROK); // drop immediate-update flags
        boxed.write(&sys, 0x10, CR_ENABLE | CR_CNTSTRT);
        bump(7);
        boxed.tick(&sys);
        assert_eq!(boxed.read(&sys, 0x1C), 7, "CNT advanced 7");
        let isr = boxed.read(&sys, 0x00);
        assert_ne!(isr & CMPM, 0, "CMPM set at CNT==CMP");
        assert_eq!(isr & ARRM, 0, "ARRM clear before wrap");
        assert!(sys.p.nvic.borrow().irq_pending(47), "CMPM pends WB LPTIM1 IRQ47");
        sys.p.nvic.borrow_mut().clear_pending(47);
        bump(3); // 7 -> 10: wraps to 0, ARR match
        boxed.tick(&sys);
        assert_eq!(boxed.read(&sys, 0x1C), 0, "CNT wrapped to 0");
        let isr = boxed.read(&sys, 0x00);
        assert_ne!(isr & ARRM, 0, "ARRM set at wrap");
        assert!(sys.p.nvic.borrow().irq_pending(47), "ARRM pends IRQ47");
        // ICR clears both flags.
        boxed.write(&sys, 0x04, CMPM | ARRM);
        assert_eq!(boxed.read(&sys, 0x00) & (CMPM | ARRM), 0, "ICR clears flags");
    }

    #[test]
    fn cnt_write_ignored_and_countrst_and_prescaler() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Lptim::new("LPTIM1").unwrap();
        boxed.write(&sys, 0x18, 0xFFFF); // ARR max
        boxed.write(&sys, 0x1C, 42); // CNT is RO on silicon: writes ignored
        assert_eq!(boxed.read(&sys, 0x1C), 0, "CNT write ignored (RO)");
        boxed.write(&sys, 0x10, CR_ENABLE | CR_CNTSTRT | CR_COUNTRST);
        assert_eq!(boxed.read(&sys, 0x1C), 0, "COUNTRST resets CNT");
        assert_eq!(boxed.read(&sys, 0x10) & CR_COUNTRST, 0, "COUNTRST self-clears");
        // PRESC=1 divides by 2: 10 inst -> 5 counts.
        boxed.write(&sys, 0x0C, 1 << 9);
        bump(10);
        boxed.tick(&sys);
        assert_eq!(boxed.read(&sys, 0x1C), 5, "PRESC=/2 advance");
    }

    #[test]
    fn single_shot_stops_at_arr() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Lptim::new("LPTIM1").unwrap();
        boxed.write(&sys, 0x18, 3);
        boxed.write(&sys, 0x10, CR_ENABLE | CR_SNGSTRT);
        bump(20);
        boxed.tick(&sys);
        assert_eq!(boxed.read(&sys, 0x00) & ARRM, ARRM, "single-shot reached ARR");
        assert_eq!(boxed.read(&sys, 0x10) & (CR_ENABLE | CR_SNGSTRT), 0, "single-shot self-stops");
    }

    #[test]
    fn preload_shadow_transfers_at_start_and_arr_match() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Lptim::new("LPTIM1").unwrap();
        boxed.write(&sys, 0x0C, 1 << 22); // PRELOAD=1
        boxed.write(&sys, 0x18, 3); // ARR shadow = 3 (active still reset 1)
        assert_eq!(boxed.read(&sys, 0x18), 3, "PRELOAD readback = shadow");
        assert_eq!(boxed.read(&sys, 0x00) & ARROK, 0, "ARROK waits for transfer");
        // Start is an update event: shadow loads, ARROK latches.
        boxed.write(&sys, 0x10, CR_ENABLE | CR_CNTSTRT);
        assert_eq!(boxed.read(&sys, 0x00) & ARROK, ARROK, "ARROK after start transfer");
        boxed.write(&sys, 0x04, ARROK | CMPOK | ARRM);
        bump(3);
        boxed.tick(&sys);
        assert_eq!(boxed.read(&sys, 0x1C), 3, "CNT=3 at active ARR");
        assert_eq!(boxed.read(&sys, 0x00) & ARRM, 0, "no wrap yet");
        bump(1);
        boxed.tick(&sys);
        assert_eq!(boxed.read(&sys, 0x1C), 0, "wrapped at shadow-loaded ARR=3");
        assert_ne!(boxed.read(&sys, 0x00) & ARRM, 0, "ARRM at wrap");
        boxed.write(&sys, 0x04, ARRM | ARROK);
        // Reprogram shadow mid-run: period stays 4 until the wrap
        // transfers ARR=9 (update event), then the period is 10.
        boxed.write(&sys, 0x18, 9);
        assert_eq!(boxed.read(&sys, 0x18), 9, "shadow readback mid-run");
        assert_eq!(boxed.read(&sys, 0x00) & ARROK, 0, "ARROK clear until transfer");
        bump(4);
        boxed.tick(&sys);
        assert_eq!(boxed.read(&sys, 0x1C), 0, "old active ARR=3 still wraps");
        assert_ne!(boxed.read(&sys, 0x00) & ARRM, 0, "wrap transferred ARR=9");
        assert_ne!(boxed.read(&sys, 0x00) & ARROK, 0, "ARROK at transfer");
        boxed.write(&sys, 0x04, ARRM);
        bump(9);
        boxed.tick(&sys);
        assert_eq!(boxed.read(&sys, 0x1C), 9, "new period: CNT=9, no wrap");
        assert_eq!(boxed.read(&sys, 0x00) & ARRM, 0, "period is 10 now");
        bump(1);
        boxed.tick(&sys);
        assert_eq!(boxed.read(&sys, 0x1C), 0, "wrapped at ARR=9");
    }

    #[test]
    fn external_counter_mode_with_prescaler() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Lptim::new("LPTIM1").unwrap();
        // Pulses before start are no-ops.
        boxed.write(&sys, 0x0C, 1 | (1 << 23) | (1 << 9)); // CKSEL | COUNTMODE | PRESC=/2
        boxed.write(&sys, 0x18, 0xFFFF);
        let l = boxed.as_any_mut().downcast_mut::<Lptim>().unwrap();
        for _ in 0..4 { l.ext_pulse(&sys, 1); }
        assert_eq!(boxed.read(&sys, 0x1C), 0, "pulses gated before start");
        boxed.write(&sys, 0x10, CR_ENABLE | CR_CNTSTRT);
        let l = boxed.as_any_mut().downcast_mut::<Lptim>().unwrap();
        for _ in 0..4 { l.ext_pulse(&sys, 1); }
        assert_eq!(boxed.read(&sys, 0x1C), 2, "PRESC=/2: 4 pulses -> 2 counts");
        // Counter mode ignores pulse sign (always up).
        let l = boxed.as_any_mut().downcast_mut::<Lptim>().unwrap();
        l.ext_pulse(&sys, -1);
        l.ext_pulse(&sys, -1);
        assert_eq!(boxed.read(&sys, 0x1C), 3, "counter mode counts up regardless of dir");
        // Internal instruction clock does not drive CKSEL=1.
        bump(100);
        boxed.tick(&sys);
        assert_eq!(boxed.read(&sys, 0x1C), 3, "CKSEL=1 gates the internal path");
    }

    #[test]
    fn encoder_up_down_and_reversal_flags() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Lptim::new("LPTIM1").unwrap();
        boxed.write(&sys, 0x0C, 1 | (1 << 24)); // CKSEL | ENC
        boxed.write(&sys, 0x18, 99); // ARR
        boxed.write(&sys, 0x14, 2); // CMP
        boxed.write(&sys, 0x08, CMPM | UP | DOWN); // IER
        boxed.write(&sys, 0x04, CMPM | UP | DOWN | CMPOK | ARROK);
        boxed.write(&sys, 0x10, CR_ENABLE | CR_CNTSTRT);
        let l = boxed.as_any_mut().downcast_mut::<Lptim>().unwrap();
        l.ext_pulse(&sys, 1);
        l.ext_pulse(&sys, 1);
        assert_eq!(boxed.read(&sys, 0x1C), 2, "encoder up x2");
        assert_ne!(boxed.read(&sys, 0x00) & CMPM, 0, "CMPM at CNT==CMP");
        assert_eq!(boxed.read(&sys, 0x00) & (UP | DOWN), 0, "no reversal yet");
        boxed.write(&sys, 0x04, CMPM | UP | DOWN);
        let l = boxed.as_any_mut().downcast_mut::<Lptim>().unwrap();
        l.ext_pulse(&sys, 1); // CNT 3
        l.ext_pulse(&sys, -1); // CNT 2, reversal down
        assert_eq!(boxed.read(&sys, 0x1C), 2, "encoder down step");
        assert_ne!(boxed.read(&sys, 0x00) & DOWN, 0, "DOWN latched on reversal");
        assert!(sys.p.nvic.borrow().irq_pending(47), "DOWNIE pends IRQ47");
        sys.p.nvic.borrow_mut().clear_pending(47);
        boxed.write(&sys, 0x04, DOWN | CMPM);
        fn pulse(b: &mut Box<dyn Peripheral>, sys: &System, dir: i32) {
            b.as_any_mut().downcast_mut::<Lptim>().unwrap().ext_pulse(sys, dir);
        }
        pulse(&mut boxed, &sys, -1);
        pulse(&mut boxed, &sys, -1); // CNT 0
        assert_eq!(boxed.read(&sys, 0x1C), 0, "down to zero");
        pulse(&mut boxed, &sys, -1); // wraps to ARR
        assert_eq!(boxed.read(&sys, 0x1C), 99, "down wrap reloads ARR");
        pulse(&mut boxed, &sys, 1); // 99+1 wraps up to 0, reversal
        assert_eq!(boxed.read(&sys, 0x1C), 0, "up wrap to zero");
        assert_ne!(boxed.read(&sys, 0x00) & UP, 0, "UP latched on reversal");
        assert_ne!(boxed.read(&sys, 0x00) & ARRM, 0, "ARRM at up wrap");
    }

    #[test]
    fn names_and_svd_irq_override() {
        assert!(Lptim::new("LPTIM1").is_some());
        assert!(Lptim::new("LPTIM2").is_some());
        assert!(Lptim::new("LPTIM3").is_some(), "H7 LPTIM3 claims (identical seats)");
        assert!(Lptim::new("LPTIM4").is_some() && Lptim::new("LPTIM5").is_some());
        assert!(Lptim::new("TIM2").is_none());
        let mut b2 = Lptim::new("LPTIM2").unwrap();
        let l2 = b2.as_any_mut().downcast_mut::<Lptim>().unwrap();
        assert_eq!(l2.irq_num(), 48, "WB LPTIM2 default IRQ48");
        // from_svd override: WB LPTIM1 = 47, F746 LPTIM1 = 93.
        fn irq_at(svd: &str, base: u32) -> i32 {
            let p = crate::peripherals::Peripherals::from_svd(
                svd,
                crate::system::dummy_gpio(),
                &crate::ext_devices::ExtDevices::default(),
            );
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no LPTIM slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let l = b.as_any_mut().downcast_mut::<Lptim>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not an Lptim"));
            let v = l.irq_num();
            drop(b);
            drop(p);
            v
        }
        assert_eq!(irq_at(include_str!("../../../site/vendor/stm32wb55xx.svd"), 0x4000_7C00), 47,
            "WB LPTIM1 slot pends 47");
        assert_eq!(irq_at(include_str!("../../../site/vendor/stm32f746.svd"), 0x4000_2400), 93,
            "F746 LPTIM1 slot pends 93");
        assert_eq!(irq_at(include_str!("../../../site/vendor/stm32h743.svd"), 0x5800_2800), 139,
            "H743 LPTIM3 slot pends 139 (SVD override)");
    }
}
