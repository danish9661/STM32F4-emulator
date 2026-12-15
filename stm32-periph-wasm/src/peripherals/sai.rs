use crate::system::System;
use super::Peripheral;

/// SAI1 global IRQ (F407/F429/F746 SVDs: interrupt `SAI1` = 87).
pub const SAI1_IRQ: i32 = 87;
/// SAI2 global IRQ (STM32F746 SVD: interrupt `SAI2` = 91). SAI2 is an
/// SVD `derivedFrom="SAI1"` peripheral at 0x40015C00 — identical register
/// offsets (GCR + A/B blocks), only the base and IRQ differ.
pub const SAI2_IRQ: i32 = 91;
pub const SAI3_IRQ: i32 = 114; // H743 SVD SAI3 interrupt
pub const SAI4_IRQ: i32 = 146; // H743 SVD SAI4 interrupt

#[derive(Clone, Copy, Default)]
struct SaiBlock {
    cr1: u32, cr2: u32, frcr: u32, slotr: u32,
    im: u32, sr: u32, clrfr: u32, dr: u32,
}

impl SaiBlock {
    fn read(&mut self, sys: &System, offset: u32, irq: i32) -> u32 {
        if offset == 0x1C {
            let v = crate::system::audio_source_next()
                .map(|s| s as u32 & 0xFFFF)
                .unwrap_or(self.dr);
            self.sr = 0x08;
            self.fire_interrupts(sys, irq);
            v
        } else {
            match offset {
                0x00 => self.cr1,
                0x04 => self.cr2,
                0x08 => self.frcr,
                0x0C => self.slotr,
                0x10 => self.im,
                0x14 => self.sr,
                0x18 => self.clrfr,
                _ => 0,
            }
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32, irq: i32) {
        match offset {
            0x00 => self.cr1 = value & 0x3F3F_FFFF,
            0x04 => self.cr2 = value & 0x7FFF,
            0x08 => self.frcr = value & 0x7_FFFF,
            0x0C => self.slotr = value & 0x1F_FFFF,
            0x10 => self.im = value & 0x7F,
            0x18 => {
                self.clrfr = value & 0x77;
                self.sr &= !self.clrfr;
                self.fire_interrupts(sys, irq);
            }
            0x1C => {
                self.dr = value;
                crate::system::audio_capture_push(value as u16);
                self.sr = 0x13;
                self.fire_interrupts(sys, irq);
            }
            _ => {}
        }
    }

    fn fire_interrupts(&self, sys: &System, irq: i32) {
        if self.sr & self.im != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(irq);
        }
    }
}

pub struct Sai {
    blocks: [SaiBlock; 2],
    gcr: u32,
    /// This instance's global IRQ line (SAI1_IRQ vs SAI2_IRQ).
    irq: i32,
}

impl Default for Sai {
    fn default() -> Self {
        // Default instance = SAI1 (the pre-SAI2 behavior, unchanged).
        Self::with_irq(SAI1_IRQ)
    }
}

impl Sai {
    fn with_irq(irq: i32) -> Self {
        Self {
            blocks: [
                SaiBlock { cr1: 0x40, frcr: 0x07, sr: 0x08, ..SaiBlock::default() },
                SaiBlock { cr1: 0x40, frcr: 0x07, sr: 0x08, ..SaiBlock::default() },
            ],
            gcr: 0,
            irq,
        }
    }

    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        match name {
            // "SAI" is the F429 SVD's name for the same block (IRQ 87).
            "SAI1" | "SAI" => Some(Box::new(Self::with_irq(SAI1_IRQ))),
            // F746 SAI2: derivedFrom SAI1 in the SVD (same offsets).
            "SAI2" => Some(Box::new(Self::with_irq(SAI2_IRQ))),
            // H7 SAI3 (derivedFrom SAI1) / SAI4 (own block, same map).
            "SAI3" => Some(Box::new(Self::with_irq(SAI3_IRQ))),
            "SAI4" => Some(Box::new(Self::with_irq(SAI4_IRQ))),
            _ => None,
        }
    }

    /// SVD-vector override (mod.rs from_svd, CEC pattern): the SAI
    /// vectors differ per family (F4 SAI1=87/SAI2=91, G4 SAI=76,
    /// L4 SAI1=74 per their SVDs), so the name-keyed defaults are
    /// re-seated from the map's own interrupt census.
    pub fn set_irq(&mut self, irq: i32) { self.irq = irq; }
    pub fn irq(&self) -> i32 { self.irq }
}

impl Peripheral for Sai {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x000 => self.gcr,
            0x004..=0x020 => self.blocks[0].read(_sys, offset - 0x004, self.irq),
            0x024..=0x040 => self.blocks[1].read(_sys, offset - 0x024, self.irq),
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x000 => self.gcr = value & 0xFF,
            0x004..=0x020 => self.blocks[0].write(_sys, offset - 0x004, value, self.irq),
            0x024..=0x040 => self.blocks[1].write(_sys, offset - 0x024, value, self.irq),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sai2_claims_and_responds_at_its_offsets() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Sai::new("SAI2").expect("SAI2 claimed");
        assert!(boxed.as_any_mut().downcast_mut::<Sai>().is_some());
        // SVD reset values: ACR1/BCR1 = 0x40, AFRCR/BFRCR = 0x07.
        assert_eq!(boxed.read(&sys, 0x04), 0x40, "SAI2 ACR1 reset");
        assert_eq!(boxed.read(&sys, 0x24), 0x40, "SAI2 BCR1 reset");
        assert_eq!(boxed.read(&sys, 0x0C), 0x07, "SAI2 AFRCR reset");
        assert_eq!(boxed.read(&sys, 0x2C), 0x07, "SAI2 BFRCR reset");
        assert_eq!(boxed.read(&sys, 0x00), 0, "SAI2 GCR reset");
        // Storage round-trip on a config register (mask 0x3F3F_FFFF).
        boxed.write(&sys, 0x04, 0x0012_3456);
        assert_eq!(boxed.read(&sys, 0x04), 0x0012_3456 & 0x3F3F_FFFF);
        // Instances are independent: SAI1 keeps its own storage.
        let mut sai1 = Sai::new("SAI1").unwrap();
        assert_eq!(sai1.read(&sys, 0x04), 0x40, "SAI1 ACR1 unaffected by SAI2 write");
    }

    #[test]
    fn sai2_irqs_pend_91_not_87_sai1_pends_87() {
        // DR write latches SR=0x13 and fires when SR & IM != 0.
        let sys = crate::system::test_dummy_system();
        let mut s2 = Sai::new("SAI2").unwrap();
        s2.write(&sys, 0x14, 0x01); // AIM.OVRUDRIE
        s2.write(&sys, 0x20, 0xBEEF); // ADR write -> SR=0x13, fire
        assert!(sys.p.nvic.borrow().irq_pending(SAI2_IRQ), "SAI2 DR write pends IRQ91");
        assert!(!sys.p.nvic.borrow().irq_pending(SAI1_IRQ), "SAI2 never pends IRQ87");
        // First instance unchanged: SAI1 still pends 87, not 91.
        let sys1 = crate::system::test_dummy_system();
        let mut s1 = Sai::new("SAI1").unwrap();
        s1.write(&sys1, 0x14, 0x01);
        s1.write(&sys1, 0x20, 0x1234);
        assert!(sys1.p.nvic.borrow().irq_pending(SAI1_IRQ), "SAI1 DR write pends IRQ87");
        assert!(!sys1.p.nvic.borrow().irq_pending(SAI2_IRQ), "SAI1 never pends IRQ91");
        // F429 alias name still claims the 87 instance.
        assert!(Sai::new("SAI").is_some());
        // H7 SAI3/SAI4 claim the same block model (SAI3_IRQ/SAI4_IRQ).
        assert!(Sai::new("SAI3").is_some(), "SAI3 H7 claim");
        assert!(Sai::new("SAI4").is_some(), "SAI4 H7 claim");
        assert!(Sai::new("SAI2ext").is_none(), "exact-name claim");
    }
}
