use crate::system::System;
use super::Peripheral;

/// STM32F1 backup registers (BKP, RM0008 §5 / RM0453 family; ported from
/// the F1 engine repo's `bkp.rs` semantics, adapted to this tree's
/// Peripheral trait: `as_any_mut`, NVIC pend via `sys.p.nvic`).
///
/// Register map is the SILICON one (CMSIS `BKP_TypeDef`): a reserved word
/// at +0x00, DR1..DR10 at +0x04..+0x28, RTCCR +0x2C, CR +0x30, CSR +0x34,
/// two reserved words, DR11..DR42 at +0x40..+0xBC. NOTE: the shipped
/// `stm32f103cb.svd` omits RESERVED0 (it lists DR1 at +0x00, DR11 at
/// +0x3C) — the slot is therefore floored to 0xC0 in mod.rs and this
/// model follows silicon offsets, like the F1 repo model (which also
/// hardcodes +0x04 for DR1). Two deliberate deviations from the F1 repo
/// model, both silicon-directed (RM0008 BKP_CSR): the tamper IRQ pends
/// only when TPIE (CSR bit 2) is set (the repo pends unconditionally),
/// and CSR writes store TPIE (the repo dropped it).
pub struct Bkp {
    /// DR1..DR42 (16-bit backup data registers; DR11+ exist on
    /// high-density parts — the F103CB SVD lists all 42).
    dr: [u16; 42],
    rtccr: u32,
    cr: u32,
    csr: u32,
}

impl Default for Bkp {
    fn default() -> Self {
        Self { dr: [0; 42], rtccr: 0, cr: 0, csr: 0 }
    }
}

impl Bkp {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "BKP" {
            Some(Box::new(Self::default()))
        } else {
            None
        }
    }

    /// Tamper-pin (PC13) edge with TAMPER enabled (CR.TPE): active level
    /// set by CR.TPAL (0 = high level, 1 = low level). A tamper event
    /// clears all backup registers, sets TEF (+TIF) and pends the
    /// TAMPER IRQ (2) when TPIE (CSR bit 2) is set (RM0008 §5.3.5;
    /// F103 vector TAMPER = IRQ 2).
    pub fn tamper_edge(&mut self, sys: &System, rising: bool) {
        if self.cr & 1 == 0 {
            return; // TPE off.
        }
        let tpal = self.cr & 2 != 0;
        if (rising && !tpal) || (!rising && tpal) {
            self.dr = [0; 42];
            self.csr |= (1 << 8) | (1 << 9); // TEF + TIF
            if self.csr & (1 << 2) != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(2);
            }
        }
    }

    /// Backup-domain software reset (RCC_BDCR.BDRST, RM0008 §7.1.3):
    /// clears every backup register and the control/status block.
    /// Called from the RCC BDCR write path (mod.rs post-write hook is
    /// deliberately NOT used; the RCC model scans for this slot — a
    /// different RefCell, so no reentrancy issue).
    pub fn backup_domain_reset(&mut self) {
        *self = Self::default();
    }
}

impl Peripheral for Bkp {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x04..=0x28 if (offset - 0x04) % 4 == 0 => {
                let i = ((offset - 0x04) / 4) as usize;
                self.dr.get(i).copied().unwrap_or(0) as u32
            }
            0x2C => self.rtccr,
            0x30 => self.cr,
            0x34 => self.csr,
            0x40..=0xBC if (offset - 0x40) % 4 == 0 => {
                let i = 10 + ((offset - 0x40) / 4) as usize;
                self.dr.get(i).copied().unwrap_or(0) as u32
            }
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x04..=0x28 if (offset - 0x04) % 4 == 0 => {
                let i = ((offset - 0x04) / 4) as usize;
                if let Some(r) = self.dr.get_mut(i) { *r = value as u16; }
            }
            0x2C => self.rtccr = value & 0x3FF,
            0x30 => self.cr = value & 0x03, // TPE + TPAL
            0x34 => {
                // TPIE (bit 2) is a plain RW enable bit.
                if value & (1 << 2) != 0 { self.csr |= 1 << 2; } else { self.csr &= !(1 << 2); }
                // W1C actions: CTE (bit 0) clears TEF, CTI (bit 1)
                // clears TIF.
                if value & 1 != 0 { self.csr &= !(1 << 8); }
                if value & 2 != 0 { self.csr &= !(1 << 9); }
            }
            0x40..=0xBC if (offset - 0x40) % 4 == 0 => {
                let i = 10 + ((offset - 0x40) / 4) as usize;
                if let Some(r) = self.dr.get_mut(i) { *r = value as u16; }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed() -> (std::rc::Rc<System>, Box<dyn Peripheral>) {
        let sys = crate::system::test_dummy_system();
        (sys, Bkp::new("BKP").unwrap())
    }

    // Pin 1 (reset): a fresh block reads back silicon reset state —
    // DRs zero, RTCCR/CR/CSR zero (the SVD map agrees on CR/CSR names;
    // DR offsets follow silicon, see the module doc).
    #[test]
    fn bkp_reset_state() {
        let (sys, mut b) = boxed();
        for off in [0x04u32, 0x28, 0x2C, 0x30, 0x34, 0x40, 0xBC] {
            assert_eq!(b.read(&sys, off), 0, "reset zero at +{off:#x}");
        }
        assert_eq!(b.read(&sys, 0x00), 0, "RESERVED0 reads 0");
    }

    // Pin 2 (DR roundtrip): DR1..10 and DR11..42 storage, 16-bit
    // truncation, the reserved gap at +0x38/+0x3C stays inert, and
    // RTCCR/CR masks (CAL[6:0]+CCO+ASOE+ASOS = 0x3FF; TPE+TPAL = 0x3).
    #[test]
    fn bkp_dr_roundtrip_and_masks() {
        let (sys, mut b) = boxed();
        b.write(&sys, 0x04, 0x1_DEAD); // DR1: high bits dropped (16-bit reg)
        assert_eq!(b.read(&sys, 0x04), 0xDEAD, "DR1 16-bit storage");
        b.write(&sys, 0x28, 0xBEEF); // DR10
        assert_eq!(b.read(&sys, 0x28), 0xBEEF, "DR10 storage");
        b.write(&sys, 0x40, 0xCAFE); // DR11 (second block)
        assert_eq!(b.read(&sys, 0x40), 0xCAFE, "DR11 storage");
        b.write(&sys, 0xBC, 0xF00D); // DR42 (last)
        assert_eq!(b.read(&sys, 0xBC), 0xF00D, "DR42 storage");
        b.write(&sys, 0x38, 0xFFFF); // reserved gap word
        assert_eq!(b.read(&sys, 0x38), 0, "reserved gap inert");
        b.write(&sys, 0x2C, 0xFFFF_FFFF);
        assert_eq!(b.read(&sys, 0x2C), 0x3FF, "RTCCR mask 0x3FF");
        b.write(&sys, 0x30, 0xFFFF_FFFF);
        assert_eq!(b.read(&sys, 0x30), 0x3, "CR mask TPE|TPAL");
    }

    // Pin 3 (tamper): CR.TPE+TPAL=00 (active high): a rising edge
    // erases all DRs, latches TEF+TIF; the IRQ pends only with TPIE
    // set (RM0008). Inactive edges and TPE=0 are no-ops. CSR CTE/CTI
    // clear the flags individually.
    #[test]
    fn bkp_tamper_erases_and_flags() {
        let (sys, mut b) = boxed();
        let bk = b.as_any_mut().downcast_mut::<Bkp>().unwrap();
        bk.write(&sys, 0x04, 0x1234); // DR1 sentinel
        bk.write(&sys, 0xBC, 0x5678); // DR42 sentinel
        bk.write(&sys, 0x30, 0b01); // TPE on, TPAL=0 (active high)
        // Rising edge WITHOUT TPIE: flags set, DRs erased, no IRQ.
        bk.tamper_edge(&sys, true);
        assert_eq!(bk.read(&sys, 0x04), 0, "DR1 erased on tamper");
        assert_eq!(bk.read(&sys, 0xBC), 0, "DR42 erased on tamper");
        assert_eq!(bk.read(&sys, 0x34) & 0x300, 0x300, "TEF+TIF latched");
        assert!(!sys.p.nvic.borrow().irq_pending(2), "no IRQ without TPIE");
        // CTE clears TEF only; CTI clears TIF only.
        bk.write(&sys, 0x34, 0b01);
        assert_eq!(bk.read(&sys, 0x34) & 0x300, 0x200, "CTE clears TEF");
        bk.write(&sys, 0x34, 0b10);
        assert_eq!(bk.read(&sys, 0x34) & 0x300, 0, "CTI clears TIF");
        // With TPIE stored, the next active edge pends IRQ2.
        bk.write(&sys, 0x34, 1 << 2); // TPIE
        bk.write(&sys, 0x04, 0x7777);
        bk.tamper_edge(&sys, true);
        assert!(sys.p.nvic.borrow().irq_pending(2), "TPIE pends TAMPER IRQ2");
        assert_eq!(bk.read(&sys, 0x04), 0, "DR1 erased again");
        // Inactive edge (falling while TPAL=0) is a no-op.
        bk.write(&sys, 0x04, 0x1111);
        bk.tamper_edge(&sys, false);
        assert_eq!(bk.read(&sys, 0x04), 0x1111, "inactive edge keeps DRs");
        // TPE off: no event at all.
        bk.write(&sys, 0x30, 0);
        bk.tamper_edge(&sys, true);
        assert_eq!(bk.read(&sys, 0x04), 0x1111, "TPE=0 keeps DRs");
    }

    // Pin 4 (BDRST effect): backup_domain_reset() restores reset state
    // exactly (the RCC BDCR.BDRST path calls this — pinned end-to-end
    // in mod.rs f1_tests through the Peripherals dispatch).
    #[test]
    fn bkp_backup_domain_reset_clears_all() {
        let (sys, mut b) = boxed();
        let bk = b.as_any_mut().downcast_mut::<Bkp>().unwrap();
        bk.write(&sys, 0x04, 0xABCD);
        bk.write(&sys, 0x2C, 0x3FF);
        bk.write(&sys, 0x30, 0b11);
        bk.write(&sys, 0x34, 1 << 2);
        bk.backup_domain_reset();
        assert_eq!(bk.read(&sys, 0x04), 0, "DR1 cleared by BDRST");
        assert_eq!(bk.read(&sys, 0x2C), 0, "RTCCR cleared by BDRST");
        assert_eq!(bk.read(&sys, 0x30), 0, "CR cleared by BDRST");
        assert_eq!(bk.read(&sys, 0x34), 0, "CSR cleared by BDRST");
    }
}
