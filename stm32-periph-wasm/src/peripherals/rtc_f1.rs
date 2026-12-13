use crate::system::{System, instruction_count};
use super::Peripheral;

/// STM32F1 RTC counter (RM0008 §18 / RM0453 §20 family; ported from the
/// F1 engine repo's `rtc.rs` semantics, adapted to this tree's
/// Peripheral trait). Claimed ONLY on F1 maps: mod.rs from_svd detects
/// the F1 RTC register block (CRL + CNTH, no TR) from SVD content and
/// claims this model instead of the F4 BCD-calendar `Rtc`.
/// F4 maps keep `rtc.rs` untouched.
///
/// Semantics (F1 repo, silicon-checked):
/// - 32-bit CNT (CNTH/CNTL) advances on the virtual instruction clock
///   through the PRL prescaler reload (PRLH/PRLL); DIVH/DIVL read back
///   the prescaler remainder.
/// - ALR (ALRH/ALRL) match sets ALRF (CRL bit 1) and pends the RTC
///   global interrupt (IRQ 3 on F103 silicon — NOT the F4 RTC_Alarm
///   seat 41 the superset SVD also lists; the F1 repo pends 3 too).
///   Alarm pend requires ALRIE (CRH bit 1); the flag sets regardless
///   (silicon: ALRF sets whether or not ALRIE is set).
/// - SECF (CRL bit 0) sets on each tick batch that advances CNT by at
///   least one second (CRH SECIE bit 0 gates the IRQ pend).
/// - OWF (CRL bit 2) sets when CNT wraps past 0xFFFF_FFFF (OWIE bit 2
///   gates the pend).
/// - CRL flag bits 0-2 clear by writing 0, preserve by writing 1
///   (repo write semantics); RSF (bit 3) clears on write-0.
/// - The counter advances while CRL.RTOFF (bit 5) reads 1 — the F1
///   repo model's gate (reset value 0x20, and the repo's RTC-clock
///   sketch firmware never clears it; writing CRL re-stamps the clock
///   base on RTOFF edges so halted spans never burst into CNT).
/// - The repo's `VmEvent::RtcAlarm` push has no counterpart here (this
///   tree has no core event queue) — dropped, adaptation note.
pub struct RtcF1 {
    crh: u32,
    crl: u32,
    prlh: u32,
    prll: u32,
    divh: u32,
    divl: u32,
    cnth: u32,
    cntl: u32,
    alrh: u32,
    alrl: u32,
    cnt: u32,
    div_counter: u32,
    last_tick: u64,
    last_cnt: u32,
}

/// F103 RTC global interrupt (RM0008 Table 42: RTC IRQ = 3).
const RTC_IRQ: i32 = 3;

impl Default for RtcF1 {
    fn default() -> Self {
        Self {
            crh: 0,
            crl: 0x0020,
            prlh: 0,
            prll: 0x7FFF,
            divh: 0,
            divl: 0,
            cnth: 0,
            cntl: 0,
            alrh: 0xFFFF,
            alrl: 0xFFFF,
            cnt: 0,
            div_counter: 0,
            last_tick: instruction_count(),
            last_cnt: 0,
        }
    }
}

impl RtcF1 {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "RTC" {
            Some(Box::new(Self::default()))
        } else {
            None
        }
    }

    /// Backup-domain software reset (RCC_BDCR.BDRST, RM0008 §7.1.3):
    /// the RTC counter/prescaler/alarm block returns to reset state.
    /// Called from the RCC BDCR write path alongside Bkp.
    pub fn backup_domain_reset(&mut self) {
        *self = Self::default();
    }

    fn prescaler(&self) -> u32 {
        let p = ((self.prlh as u32) << 16) | self.prll as u32;
        if p == 0 { 1 } else { p }
    }

    fn sync_cnt_regs(&mut self) {
        self.cnth = self.cnt >> 16;
        self.cntl = self.cnt & 0xFFFF;
    }

    fn sync_div_regs(&mut self) {
        let prl = self.prescaler();
        let rem = if prl > 0 { prl - self.div_counter % prl } else { 0 };
        self.divh = rem >> 16;
        self.divl = rem & 0xFFFF;
    }
}

impl Peripheral for RtcF1 {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn tick(&mut self, sys: &System) {
        if self.crl & (1 << 5) == 0 { return; } // RTOFF gate (see doc)

        let now = instruction_count();
        let delta = now.wrapping_sub(self.last_tick);
        if delta == 0 { return; }
        self.last_tick = now;

        let prl = self.prescaler();
        self.div_counter = self.div_counter.wrapping_add(delta as u32);

        let inc = self.div_counter / prl;
        if inc > 0 {
            self.div_counter %= prl;
            self.cnt = self.cnt.wrapping_add(inc);
            self.sync_cnt_regs();
            self.sync_div_regs();

            // CRH interrupt enables (RM0008 §18.4.1): bit 0 SECIE,
            // bit 1 ALRIE, bit 2 OWIE. CRL status flags SECF/ALRF/OWF
            // (bits 0-2) set here and clear by writing 0 (write path).
            let alarm = ((self.alrh as u32) << 16) | self.alrl as u32;
            if self.last_cnt < alarm && self.cnt >= alarm {
                self.crl |= 1 << 1; // ALRF
                if self.crh & 2 != 0 {
                    sys.p.nvic.borrow_mut().set_intr_pending(RTC_IRQ);
                }
            }
            if inc > 0 {
                self.crl |= 1 << 0; // SECF: a second elapsed
                if self.crh & 1 != 0 {
                    sys.p.nvic.borrow_mut().set_intr_pending(RTC_IRQ);
                }
            }
            if self.cnt < self.last_cnt {
                self.crl |= 1 << 2; // OWF: counter wrapped
                if self.crh & 4 != 0 {
                    sys.p.nvic.borrow_mut().set_intr_pending(RTC_IRQ);
                }
            }
            self.last_cnt = self.cnt;
        }
    }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.crh,
            0x04 => self.crl,
            0x08 => self.prlh,
            0x0C => self.prll,
            0x10 => self.divh,
            0x14 => self.divl,
            0x18 => self.cnth,
            0x1C => self.cntl,
            0x20 => self.alrh,
            0x24 => self.alrl,
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => self.crh = value & 0x07, // SECIE/ALRIE/OWIE
            0x04 => {
                let old_rtoff = self.crl & (1 << 5);
                // Status flags SECF/ALRF/OWF (bits 0-2): hardware-set,
                // cleared by writing 0 (writing 1 leaves them).
                self.crl &= value | !0x07;
                // RSF (bit 3): writing 0 clears (writing 1 has no effect).
                if value & (1 << 3) == 0 {
                    self.crl &= !(1 << 3);
                }
                // CNF (bit 4): configuration mode, plain RW store.
                if value & (1 << 4) != 0 {
                    self.crl |= 1 << 4;
                } else {
                    self.crl &= !(1 << 4);
                }
                // RTOFF (bit 5): plain store; on either edge re-stamp
                // the clock base so halted spans never burst into CNT.
                if value & (1 << 5) != 0 {
                    self.crl |= 1 << 5;
                } else {
                    self.crl &= !(1 << 5);
                }
                if (self.crl & (1 << 5)) != old_rtoff {
                    self.last_tick = instruction_count();
                    self.div_counter = 0;
                }
            }
            0x08 => self.prlh = value & 0xFFFF,
            0x0C => self.prll = value & 0xFFFF,
            0x10 => self.divh = value & 0xFFFF,
            0x14 => self.divl = value & 0xFFFF,
            0x18 => {
                self.cnth = value & 0xFFFF;
                self.cnt = ((self.cnth as u32) << 16) | (self.cntl as u32);
                self.last_cnt = self.cnt;
            }
            0x1C => {
                self.cntl = value & 0xFFFF;
                self.cnt = ((self.cnth as u32) << 16) | (self.cntl as u32);
                self.last_cnt = self.cnt;
            }
            0x20 => self.alrh = value & 0xFFFF,
            0x24 => self.alrl = value & 0xFFFF,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn boxed() -> (std::rc::Rc<System>, Box<dyn Peripheral>) {
        let sys = crate::system::test_dummy_system();
        (sys, RtcF1::new("RTC").unwrap())
    }

    fn advance(sys: &System, r: &mut dyn Peripheral, inst: u64) {
        crate::system::INSTRUCTION_COUNT.fetch_add(inst, Ordering::Relaxed);
        r.tick(sys);
    }

    // Pin 1 (reset): CRL=0x20 (RTOFF, RM0008), PRLL=0x7FFF, ALR=0xFFFF_FFFF,
    // CRH/CNT/DIV zero.
    #[test]
    fn rtc_f1_reset_values() {
        let (sys, mut r) = boxed();
        assert_eq!(r.read(&sys, 0x04), 0x0020, "CRL reset (RTOFF)");
        assert_eq!(r.read(&sys, 0x00), 0, "CRH reset");
        assert_eq!(r.read(&sys, 0x08), 0, "PRLH reset");
        assert_eq!(r.read(&sys, 0x0C), 0x7FFF, "PRLL reset");
        assert_eq!(r.read(&sys, 0x18), 0, "CNTH reset");
        assert_eq!(r.read(&sys, 0x1C), 0, "CNTL reset");
        assert_eq!(r.read(&sys, 0x20), 0xFFFF, "ALRH reset");
        assert_eq!(r.read(&sys, 0x24), 0xFFFF, "ALRL reset");
    }

    // Pin 2 (counter + prescaler): PRL=10000 (one CNT tick per 10000
    // inst); 25000 inst of clock advances CNT by 2, DIVL shows the
    // remainder prescaler count (10000 - 5000 = 5000), and CNTL/CNTH
    // compose.
    #[test]
    fn rtc_f1_counter_advances_via_prl() {
        let (sys, mut r) = boxed();
        r.write(&sys, 0x0C, 10000); // PRLL (PRLH=0): 10000 inst per tick
        r.write(&sys, 0x04, 1 << 5); // RTOFF=1 (running gate); re-stamps base
        advance(&sys, &mut *r, 25_000);
        assert_eq!(r.read(&sys, 0x1C), 2, "CNTL = 2 ticks");
        assert_eq!(r.read(&sys, 0x18), 0, "CNTH = 0");
        assert_eq!(r.read(&sys, 0x14), 5000, "DIVL remainder (PRL - phase)");
        // 16-bit split: preset CNT near the CNTH boundary, cross it raw.
        r.write(&sys, 0x18, 0x0001); // CNTH=1 -> CNT=0x10000 + CNTL(2)
        assert_eq!(r.read(&sys, 0x18), 1, "CNTH write stores");
        assert_eq!(r.read(&sys, 0x1C), 2, "CNTL preserved across CNTH write");
        r.write(&sys, 0x1C, 0xFFFF); // CNT = 0x1_FFFF
        advance(&sys, &mut *r, 10_000); // +1 tick -> 0x2_0000
        assert_eq!(r.read(&sys, 0x18), 2, "CNTH carries to 2");
        assert_eq!(r.read(&sys, 0x1C), 0, "CNTL wrapped to 0");
    }

    // Pin 3 (alarm): ALR match sets ALRF and pends IRQ 3 only with
    // ALRIE; SECF sets on advance and pends only with SECIE.
    #[test]
    fn rtc_f1_alarm_and_second_flags() {
        let (sys, mut r) = boxed();
        r.write(&sys, 0x0C, 999); // 1000 inst/sec
        r.write(&sys, 0x20, 0); // ALRH
        r.write(&sys, 0x24, 3); // ALRL: alarm at CNT=3
        r.write(&sys, 0x04, 1 << 5);
        // No enables: flags set, no pend.
        advance(&sys, &mut *r, 3_000); // CNT 0->3 crosses alarm
        let crl = r.read(&sys, 0x04);
        assert_ne!(crl & (1 << 1), 0, "ALRF set on match");
        assert_ne!(crl & 1, 0, "SECF set on advance");
        assert!(!sys.p.nvic.borrow().irq_pending(3), "no pend without enables");
        // Clear flags by writing 0 to bits 0-2 (keeping RTOFF).
        r.write(&sys, 0x04, 1 << 5);
        assert_eq!(r.read(&sys, 0x04) & 0x7, 0, "flags clear on write-0");
        // ALRIE on: next crossing pends IRQ3.
        r.write(&sys, 0x00, 0b010); // ALRIE
        r.write(&sys, 0x1C, 0); // CNTL=0 (CNTH already 0): CNT=0, last_cnt=0
        advance(&sys, &mut *r, 3_000);
        assert!(sys.p.nvic.borrow().irq_pending(3), "ALRIE pends RTC IRQ3");
        assert_ne!(r.read(&sys, 0x04) & (1 << 1), 0, "ALRF set again");
    }

    // Pin 4 (overflow): CNT preset at 0xFFFF_FFFE, two ticks wrap it;
    // OWF sets, OWIE pends IRQ3.
    #[test]
    fn rtc_f1_overflow_flag_and_irq() {
        let (sys, mut r) = boxed();
        r.write(&sys, 0x0C, 99); // 100 inst/sec
        r.write(&sys, 0x04, 1 << 5);
        r.write(&sys, 0x00, 0b100); // OWIE
        r.write(&sys, 0x18, 0xFFFF); // CNTH
        r.write(&sys, 0x1C, 0xFFFE); // CNTL -> CNT = 0xFFFF_FFFE
        advance(&sys, &mut *r, 300); // +3 ticks -> wraps to 1
        assert_eq!(r.read(&sys, 0x18), 0, "CNTH wrapped to 0");
        assert_ne!(r.read(&sys, 0x04) & (1 << 2), 0, "OWF set on wrap");
        assert!(sys.p.nvic.borrow().irq_pending(3), "OWIE pends RTC IRQ3");
    }

    // Pin 5 (RTOFF halt): with CRL bit5 clear the counter is frozen
    // however much virtual time passes; re-setting it resumes from a
    // re-stamped base (no burst covering the halted span).
    #[test]
    fn rtc_f1_rtoff_halts_counter() {
        let (sys, mut r) = boxed();
        r.write(&sys, 0x0C, 99); // 100 inst/sec
        r.write(&sys, 0x04, 0); // RTOFF=0: halted
        advance(&sys, &mut *r, 100_000);
        assert_eq!(r.read(&sys, 0x1C), 0, "CNT frozen while RTOFF=0");
        r.write(&sys, 0x04, 1 << 5); // resume (re-stamps last_tick)
        advance(&sys, &mut *r, 250);
        assert_eq!(r.read(&sys, 0x1C), 2, "CNT resumes without halt burst");
    }
}
