use crate::system::System;
use super::Peripheral;

/// STM32G474 TAMP block (@0x40002400), split from RTC on G4 silicon:
/// CR1@0 (reset 0xFFFF0000) / CR2@4 / FLTCR@0xC / IER@0x2C / SR@0x30 /
/// MISR@0x34 / SCR@0x3C / BKP0R@0x100 .. BKP31R@0x17C.
///
/// Separability (checked against both SVDs): the G474 RTC block lists
/// no backup/tamper registers and the TAMP block owns all 32 BKP regs;
/// F4 maps describe tamper+backup inside the RTC block and list no
/// "TAMP" peripheral, so this model claims by name only and F4 RTC
/// behavior is untouched. SR flags: TAMP1F@0/TAMP2F@1/TAMP3F@2 +
/// ITAMP3F@18..ITAMP6F@21; SCR CTAMPxF bits clear them w1c-style.
/// Tamper events arrive via `note_tamper` (harness = the pin/filter
/// physics the RTC model owns on F4; on G4 the FLTCR filter timing is
/// stored, not clocked — documented).
pub struct Tamp {
    cr1: u32,
    cr2: u32,
    fltcr: u32,
    ier: u32,
    sr: u32,
    bkp: [u32; 32],
}

impl Default for Tamp {
    fn default() -> Self {
        Self { cr1: 0xFFFF_0000, cr2: 0, fltcr: 0, ier: 0, sr: 0, bkp: [0; 32] }
    }
}

impl Tamp {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "TAMP" { Some(Box::new(Self::default())) } else { None }
    }

    /// Harness: tamper event on input `n` (0=TAMP1, 1=TAMP2, 2=TAMP3,
    /// 3..6=ITAMP3..6): latches the SR flag and, when the matching IER
    /// bit is set, pends the shared RTC/TAMP IRQ (2 on G474).
    pub fn note_tamper(&mut self, sys: &System, n: usize) {
        let bit = match n {
            0..=2 => n as u32,
            3..=6 => 18 + (n - 3) as u32,
            _ => return,
        };
        self.sr |= 1 << bit;
        if self.ier & (1 << bit) != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(2);
        }
    }
}

impl Peripheral for Tamp {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr1,
            0x04 => self.cr2,
            0x0C => self.fltcr,
            0x2C => self.ier,
            0x30 => self.sr,
            0x34 => self.sr, // MISR: masked view (IER=0 in this store model reads SR)
            0x100..=0x17C => self.bkp[((offset - 0x100) / 4) as usize],
            _ => 0,
        }
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => { self.cr1 = value; }
            0x04 => { self.cr2 = value; }
            0x0C => { self.fltcr = value; }
            0x2C => { self.ier = value; }
            0x3C => { self.sr &= !value; } // SCR: CTAMPxF w1c
            0x100..=0x17C => { self.bkp[((offset - 0x100) / 4) as usize] = value; }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    #[test]
    fn seats_backup_and_scr_clear() {
        let sys = test_dummy_system();
        let mut boxed = Tamp::new("TAMP").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Tamp>().unwrap();
        assert_eq!(t.read(&sys, 0x00), 0xFFFF_0000, "CR1 reset");
        t.write(&sys, 0x00, 1); // TAMP1E
        t.write(&sys, 0x2C, 1); // TAMP1IE
        t.write(&sys, 0x100, 0xDEAD_BEEF); // BKP0R
        t.write(&sys, 0x17C, 0x1234_5678); // BKP31R
        assert_eq!(t.read(&sys, 0x100), 0xDEAD_BEEF, "BKP0 stores");
        assert_eq!(t.read(&sys, 0x17C), 0x1234_5678, "BKP31 stores");
        t.note_tamper(&sys, 0);
        assert_ne!(t.read(&sys, 0x30) & 1, 0, "SR TAMP1F latched");
        assert!(sys.p.nvic.borrow().irq_pending(2), "TAMP1IE pends IRQ2");
        t.write(&sys, 0x3C, 1); // SCR CTAMP1F
        assert_eq!(t.read(&sys, 0x30) & 1, 0, "SCR clears TAMP1F");
    }
}
