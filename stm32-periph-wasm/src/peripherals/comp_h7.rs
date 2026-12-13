//! COMP1/COMP2 on STM32H743 — dedicated model (RM0433 §28).
//!
//! The H743 SVD names a single `COMP1` peripheral at 0x58003800
//! carrying BOTH comparator channels with a register map unrelated
//! to the WB/G4 COMP_CxCSR layout (so this is its own file, claimed
//! by the exact name "COMP1" — verified: only the H743 SVD names a
//! peripheral COMP1; F4 has none, G4/L4/WB name theirs "COMP"):
//! - SR @0x00 (RO, reset 0): C1VAL[0], C2VAL[1] (post-polarity,
//!   pre-blanking outputs), C1IF[16], C2IF[17] (interrupt flags,
//!   RM0433 §28.7.1).
//! - ICFR @0x04 (WO, reset 0): CC1IF[16]/CC2IF[17] write-1 clears
//!   the matching SR flag (§28.7.2).
//! - OR @0x08: AFOP[10:0] output-pin source select (§28.7.3);
//!   locked by LOCK in either CFGR (§28.3.4).
//! - CFGR1 @0x0C / CFGR2 @0x10 (reset 0): EN[0], BRGEN[1],
//!   SCALEN[2], POLARITY[3], WINMODE[4] (CFGR2 only), ITEN[6],
//!   HYST[9:8], PWRMODE[13:12], INMSEL[18:16], INPSEL[20],
//!   BLANKING[27:24], LOCK[31] (§28.7.4/5).
//!
//! Analog datapath (RM0433 Table 236 + §28.7.4/5 INMSEL table):
//! - INMSEL 100 = DAC ch1 out, 101 = DAC ch2 out — read the DAC pin
//!   atomics (dac.rs publishes DAC1 ch1/ch2; no slot borrow, the
//!   §29 reentrancy rule), so DAC-vs-pin compares are real.
//! - INMSEL 110/111 = pins: COMP1 PB1/PC4, COMP2 PE10/PE7.
//!   INPSEL 0/1: COMP1 PB0/PB2, COMP2 PE9/PE11; WINMODE (CFGR2)
//!   routes COMP2's plus input to COMP1's INP. Pin levels read the
//!   raw GPIO input|output state (pin_level_raw, no callbacks —
//!   evaluate runs under this slot's borrow, syscfg.rs precedent).
//! - INMSEL 000-011 = VREF_COMP scaler fractions: FIXED ASSUMPTION
//!   (raw 0) — no VREFINT source exists in the model (the WB/F3/G4
//!   COMP verdict). HYST/BLANKING/PWRMODE/BRGEN/SCALEN stored, not
//!   applied (documented limits, same as comp.rs).
//!
//! Interrupts, two independent paths (RM0433 §28.5):
//! - Direct NVIC: (output AND ITEN) feeds a DFF (§28.3.1 diagram):
//!   a rising edge of that AND latches CxIF and pends IRQ137 (the
//!   SVD COMP interrupt; NVIC is 160 wide so 137 lands). CxIF is
//!   sticky until ICFR clears it; it does not re-latch while the
//!   output stays high. EN=0 forces the output (and C1VAL) to 0.
//! - EXTI wakeup: comp1_wkup/comp2_wkup fire EXTI lines 20/21
//!   (RM0433 EXTI line-connections table: line 20 = COMP1, 21 =
//!   COMP2 — NOT 21/22; the often-quoted "COMP1 = EXTI21" is the
//!   G4 numbering). Evaluated at every SR read, CFGR/ICFR write
//!   and tick; the EXTI H7 flip keeps these lines from pending
//!   any NVIC IRQ (the H743 SVD has no EXTI20_21 vector).

use crate::system::System;
use super::Peripheral;

/// EXTI wakeup lines (RM0433 EXTI connections table).
pub const H7_COMP1_EXTI_LINE: u32 = 20;
pub const H7_COMP2_EXTI_LINE: u32 = 21;
/// Direct COMP interrupt (H743 SVD value).
pub const H7_COMP_IRQ: i32 = 137;

/// RW bits of COMP_CFGR1 (SVD fields; §28.7.4).
const CFGR1_MASK: u32 = (1 << 0)      // EN
    | (1 << 1)                        // BRGEN
    | (1 << 2)                        // SCALEN
    | (1 << 3)                        // POLARITY
    | (1 << 6)                        // ITEN
    | (0x3 << 8)                      // HYST
    | (0x3 << 12)                     // PWRMODE
    | (0x7 << 16)                     // INMSEL
    | (1 << 20)                       // INPSEL
    | (0xF << 24)                     // BLANKING
    | (1 << 31);                      // LOCK
/// CFGR2 adds WINMODE bit4 (§28.7.5).
const CFGR2_MASK: u32 = CFGR1_MASK | (1 << 4);
/// OR register: AFOP[10:0] only (§28.7.3).
const OR_MASK: u32 = 0x7FF;

/// Full-scale compare level for a digital pin read high (12-bit
/// domain shared with the DAC atomics).
const PIN_HIGH: u32 = 4095;

#[derive(Debug, Default)]
pub struct CompH7 {
    cfgr: [u32; 2],
    or_val: u32,
    /// Current post-polarity outputs (C1VAL/C2VAL).
    out: [bool; 2],
    /// Latched interrupt flags (C1IF/C2IF).
    iflag: [bool; 2],
    /// Previous (out && ITEN) per channel — DFF edge input.
    it_prev: [bool; 2],
}

/// Plus-side pins (RM0433 Table 236): [channel][INPSEL 0/1].
const H7_PLUS: [[(u8, u8); 2]; 2] = [
    [(1, 0), (1, 2)],  // COMP1 PB0/PB2
    [(4, 9), (4, 11)], // COMP2 PE9/PE11
];
/// Minus-side pins for INMSEL=6 / =7 (Table 236).
const H7_MINUS6: [(u8, u8); 2] = [(1, 1), (4, 10)]; // COMP1 PB1, COMP2 PE10
const H7_MINUS7: [(u8, u8); 2] = [(2, 4), (4, 7)];  // COMP1 PC4, COMP2 PE7

fn pin_level(sys: &System, port: u8, pin: u8) -> u32 {
    if sys.p.gpio.borrow().pin_level_raw(port, pin) { PIN_HIGH } else { 0 }
}

/// Deliver a COMP output edge to the EXTI slot (if the map has one).
fn fire_exti(sys: &System, line: u32, level: bool) {
    for slot in &sys.p.peripherals {
        if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
            if let Some(e) = b.as_any_mut().downcast_mut::<crate::peripherals::exti::Exti>() {
                e.fire_line(sys, line, level);
                break;
            }
        }
    }
}

impl CompH7 {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "COMP1" { Some(Box::new(Self::default())) } else { None }
    }

    fn plus_level(&self, sys: &System, ch: usize) -> u32 {
        // WINMODE (COMP2): plus input = COMP1's INP selection (§28.3.5).
        if ch == 1 && self.cfgr[1] & (1 << 4) != 0 {
            let sel = ((self.cfgr[0] >> 20) & 1) as usize;
            let (p, n) = H7_PLUS[0][sel];
            return pin_level(sys, p, n);
        }
        let sel = ((self.cfgr[ch] >> 20) & 1) as usize;
        let (p, n) = H7_PLUS[ch][sel];
        pin_level(sys, p, n)
    }

    fn minus_level(&self, sys: &System, ch: usize) -> Option<u32> {
        match (self.cfgr[ch] >> 16) & 7 {
            4 => crate::peripherals::dac::dac_out1_level(), // DAC ch1
            5 => crate::peripherals::dac::dac_out2_level(), // DAC ch2
            6 => { let (p, n) = H7_MINUS6[ch]; Some(pin_level(sys, p, n)) }
            7 => { let (p, n) = H7_MINUS7[ch]; Some(pin_level(sys, p, n)) }
            _ => None, // 0..=3 VREF_COMP scaler: no model source (doc)
        }
    }

    /// Recompute outputs + interrupt flags; fire EXTI wkup edges.
    fn evaluate(&mut self, sys: &System) {
        for ch in 0..2 {
            let cfgr = self.cfgr[ch];
            let v = if cfgr & 1 == 0 {
                false
            } else {
                let raw = match (Some(self.plus_level(sys, ch)), self.minus_level(sys, ch)) {
                    (Some(p), Some(m)) => p > m,
                    _ => false, // an assumption-only side reads raw 0
                };
                raw ^ ((cfgr >> 3) & 1 != 0)
            };
            if v != self.out[ch] {
                self.out[ch] = v;
                let line = if ch == 0 { H7_COMP1_EXTI_LINE } else { H7_COMP2_EXTI_LINE };
                fire_exti(sys, line, v);
            }
            // DFF: latch CxIF + pend IRQ137 on the rising edge of
            // (output AND ITEN) only (§28.3.1 block diagram).
            let it = v && (cfgr & (1 << 6) != 0);
            if it && !self.it_prev[ch] {
                self.iflag[ch] = true;
                sys.p.nvic.borrow_mut().set_intr_pending(H7_COMP_IRQ);
            }
            self.it_prev[ch] = it;
        }
    }

    fn write_cfgr(cfgr: &mut u32, value: u32, mask: u32) {
        if *cfgr & (1 << 31) != 0 {
            return; // LOCK engaged: frozen until reset
        }
        *cfgr = value & mask;
    }
}

impl Peripheral for CompH7 {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        // Evaluate first (live rule: a DAC change since the last
        // write must show in C1VAL/C2VAL and edge EXTI here).
        self.evaluate(sys);
        match offset {
            0x00 => ((self.iflag[1] as u32) << 17) | ((self.iflag[0] as u32) << 16)
                | ((self.out[1] as u32) << 1) | (self.out[0] as u32),
            0x04 => 0, // ICFR is write-only (reads 0)
            0x08 => self.or_val,
            0x0C => self.cfgr[0],
            0x10 => self.cfgr[1],
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x04 => { // ICFR: write-1 clears the SR interrupt flags
                if value & (1 << 16) != 0 { self.iflag[0] = false; }
                if value & (1 << 17) != 0 { self.iflag[1] = false; }
            }
            0x08 => { // OR: locked by LOCK in EITHER CFGR (§28.3.4)
                if self.cfgr[0] & (1 << 31) == 0 && self.cfgr[1] & (1 << 31) == 0 {
                    self.or_val = value & OR_MASK;
                }
            }
            0x0C => Self::write_cfgr(&mut self.cfgr[0], value, CFGR1_MASK),
            0x10 => Self::write_cfgr(&mut self.cfgr[1], value, CFGR2_MASK),
            _ => {}
        }
        self.evaluate(sys);
    }

    fn tick(&mut self, sys: &System) {
        self.evaluate(sys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peripherals::dac::Dac;

    fn en_dac(sys: &System, ch: u8, level: u32) {
        // Real DAC write path: CR EN + DHR12R -> DOR + atomic publish.
        let mut d = Dac::default();
        d.write(sys, 0x00, if ch == 1 { 1 } else { 1 << 16 });
        d.write(sys, if ch == 1 { 0x08 } else { 0x14 }, level);
    }

    #[test]
    fn reset_seats_and_store_mask() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = CompH7::new("COMP1").unwrap();
        assert_eq!(boxed.read(&sys, 0x00), 0, "SR reset");
        assert_eq!(boxed.read(&sys, 0x04), 0, "ICFR reads 0");
        assert_eq!(boxed.read(&sys, 0x08), 0, "OR reset");
        assert_eq!(boxed.read(&sys, 0x0C), 0, "CFGR1 reset");
        assert_eq!(boxed.read(&sys, 0x10), 0, "CFGR2 reset");
        // CFGR1 store with reserved bits set: reserved must drop.
        let v = 1 | (1 << 2) | (1 << 6) | (2 << 8) | (3 << 12) | (4 << 16) | (1 << 20)
            | (5 << 24) | (0x7 << 21) | (0x3 << 14) | (1 << 19) | (0x3 << 10);
        boxed.write(&sys, 0x0C, v);
        assert_eq!(boxed.read(&sys, 0x0C), v & CFGR1_MASK, "CFGR1 stores SVD fields only");
        // CFGR2 WINMODE bit4 stores; CFGR1 bit4 is reserved there.
        boxed.write(&sys, 0x10, 1 | (1 << 4));
        assert_eq!(boxed.read(&sys, 0x10) & (1 << 4), 1 << 4, "CFGR2 WINMODE stores");
        boxed.write(&sys, 0x0C, 1 | (1 << 4));
        assert_eq!(boxed.read(&sys, 0x0C) & (1 << 4), 0, "CFGR1 bit4 reserved, dropped");
        // OR stores AFOP[10:0] only.
        boxed.write(&sys, 0x08, 0xFFFF_FFFF);
        assert_eq!(boxed.read(&sys, 0x08), OR_MASK, "OR stores AFOP only");
    }

    #[test]
    fn dac_vs_pin_compare_and_winmode() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = CompH7::new("COMP1").unwrap();
        // COMP1: INPSEL=0 -> PB0; INMSEL=4 -> DAC ch1 (RM0433 T.236).
        en_dac(&sys, 1, 0x800);
        let c1 = 1 | (4 << 16);
        boxed.write(&sys, 0x0C, c1);
        assert_eq!(boxed.read(&sys, 0x00) & 1, 0, "PB0 low > DAC 0x800: C1VAL=0");
        sys.p.gpio.borrow_mut().set_input_pin(1, 0, true); // PB0 high
        assert_eq!(boxed.read(&sys, 0x00) & 1, 1, "PB0 4095 > DAC 0x800: C1VAL=1");
        en_dac(&sys, 1, 0xFFF);
        assert_eq!(boxed.read(&sys, 0x00) & 1, 0, "equal levels: C1VAL=0");
        // Polarity inverts; EN=0 forces 0.
        boxed.write(&sys, 0x0C, c1 | (1 << 3));
        assert_eq!(boxed.read(&sys, 0x00) & 1, 1, "inverted raw 0: C1VAL=1");
        boxed.write(&sys, 0x0C, (1 << 3));
        assert_eq!(boxed.read(&sys, 0x00) & 1, 0, "COMP1 disabled: C1VAL=0");
        // COMP2 WINMODE: plus = COMP1 INP (PB0, still high); minus
        // INMSEL=6 -> PE10 (low): C2VAL=1 with EN set.
        boxed.write(&sys, 0x0C, c1);
        let c2 = 1 | (1 << 4) | (6 << 16);
        boxed.write(&sys, 0x10, c2);
        assert_eq!((boxed.read(&sys, 0x00) >> 1) & 1, 1, "WINMODE: PE9 path via PB0 high: C2VAL=1");
        sys.p.gpio.borrow_mut().set_input_pin(4, 10, true); // PE10 high
        assert_eq!((boxed.read(&sys, 0x00) >> 1) & 1, 0, "PE10 high (4095) > PB0: C2VAL=0");
    }

    #[test]
    fn iten_edge_latches_if_pends_137_icfr_clears() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = CompH7::new("COMP1").unwrap();
        en_dac(&sys, 1, 0x800);
        sys.p.gpio.borrow_mut().set_input_pin(1, 0, true); // PB0 high
        // EN without ITEN: output rises, no flag, no IRQ137.
        boxed.write(&sys, 0x0C, 1 | (4 << 16));
        let sr = boxed.read(&sys, 0x00);
        assert_eq!(sr & 1, 1, "C1VAL=1 without ITEN");
        assert_eq!(sr & (1 << 16), 0, "C1IF stays 0 without ITEN");
        assert!(!sys.p.nvic.borrow().irq_pending(H7_COMP_IRQ), "no IRQ137 without ITEN");
        // ITEN rising while output is high: DFF edge -> flag + IRQ.
        boxed.write(&sys, 0x0C, 1 | (1 << 6) | (4 << 16));
        let sr = boxed.read(&sys, 0x00);
        assert_eq!(sr & (1 << 16), 1 << 16, "C1IF latched on ITEN edge");
        assert!(sys.p.nvic.borrow().irq_pending(H7_COMP_IRQ), "IRQ137 pended");
        // ICFR clears; output still high -> no re-latch (DFF edge only).
        boxed.write(&sys, 0x04, 1 << 16);
        let sr = boxed.read(&sys, 0x00);
        assert_eq!(sr & (1 << 16), 0, "C1IF cleared by ICFR, no level re-latch");
        // Output falls then rises again -> re-latches.
        sys.p.gpio.borrow_mut().set_input_pin(1, 0, false);
        let _ = boxed.read(&sys, 0x00);
        sys.p.gpio.borrow_mut().set_input_pin(1, 0, true);
        let sr = boxed.read(&sys, 0x00);
        assert_eq!(sr & (1 << 16), 1 << 16, "C1IF re-latches on next output rising");
    }

    #[test]
    fn lock_freezes_cfgr_and_or() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = CompH7::new("COMP1").unwrap();
        boxed.write(&sys, 0x0C, 1 | (1 << 31)); // EN + LOCK1
        boxed.write(&sys, 0x0C, 0);
        assert_eq!(boxed.read(&sys, 0x0C) & 1, 1, "locked CFGR1 ignores writes");
        // OR is locked by CFGR1's LOCK (§28.3.4).
        boxed.write(&sys, 0x08, 0x5A5);
        assert_eq!(boxed.read(&sys, 0x08), 0, "OR frozen by CFGR1 LOCK");
        // CFGR2 itself is not frozen by CFGR1's LOCK.
        boxed.write(&sys, 0x10, 1 << 3);
        assert_eq!(boxed.read(&sys, 0x10) & (1 << 3), 1 << 3, "CFGR2 still writable");
        boxed.write(&sys, 0x08, 0x5A5);
        assert_eq!(boxed.read(&sys, 0x08), 0, "OR still frozen");
    }

    #[test]
    fn real_h743_system_exti20_wkup_and_irq137() {
        let sys = crate::system::WasmSystem::new_svd(
            include_str!("../../../site/vendor/stm32h743.svd"));
        let p = &sys.p;
        let comp_slot = p.peripherals.iter().find(|s| s.start == 0x5800_3800)
            .expect("COMP1 slot on H743 map");
        let exti_slot = p.peripherals.iter().find(|s| s.start == 0x5800_0000)
            .expect("EXTI slot on H743 map");
        {
            let mut b = exti_slot.peripheral.borrow_mut();
            let e = b.as_any_mut().downcast_mut::<crate::peripherals::exti::Exti>().unwrap();
            assert!(e.h7_layout(), "H7 EXTI flip engaged");
            e.write(&sys, 0x80, 1 << 20); // CPUIMR1 line20 (COMP1 wkup)
            e.write(&sys, 0x00, 1 << 20); // RTSR1 line20
        }
        en_dac(&sys, 1, 0x800);
        sys.p.gpio.borrow_mut().set_input_pin(1, 0, true); // PB0 high
        {
            let mut b = comp_slot.peripheral.borrow_mut();
            assert!(b.as_any_mut().downcast_mut::<CompH7>().is_some(), "COMP1 model claimed");
            b.write(&sys, 0x0C, 1 | (4 << 16)); // EN, INMSEL=DAC1, no ITEN
            b.tick(&sys);
        }
        let pr = {
            let mut b = exti_slot.peripheral.borrow_mut();
            let e = b.as_any_mut().downcast_mut::<crate::peripherals::exti::Exti>().unwrap();
            e.read(&sys, 0x88) // CPUPR1
        };
        assert_eq!(pr & (1 << 20), 1 << 20, "CPUPR1 line20 latched (COMP1 wkup = line 20)");
        assert!(!sys.p.nvic.borrow().irq_pending(H7_COMP_IRQ), "no IRQ137 without ITEN");
        assert!(!sys.p.nvic.borrow().irq_pending(22), "no WB IRQ22 on H7");
        // Now ITEN: direct path latches C1IF and pends IRQ137.
        {
            let mut b = comp_slot.peripheral.borrow_mut();
            b.write(&sys, 0x0C, 1 | (1 << 6) | (4 << 16));
        }
        let sr = {
            let mut b = comp_slot.peripheral.borrow_mut();
            b.read(&sys, 0x00)
        };
        assert_eq!(sr & (1 << 16), 1 << 16, "C1IF set via direct path");
        assert!(sys.p.nvic.borrow().irq_pending(H7_COMP_IRQ), "IRQ137 pended");
    }

    #[test]
    fn names_claimed_exactly() {
        assert!(CompH7::new("COMP1").is_some());
        assert!(CompH7::new("COMP").is_none(), "WB/G4 COMP block is comp.rs");
        assert!(CompH7::new("COMP2").is_none());
    }
}
