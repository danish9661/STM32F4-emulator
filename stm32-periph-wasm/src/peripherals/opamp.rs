//! OPAMP + VREFBUF (analog front-end stores) — STM32H7xx.
//!
//! OPAMP @0x40009000 (H743 SVD): two op-amps at a 0x10 stride
//! (CSR @+0x00, OTR @+0x04, HSOTR @+0x08; OPAMP2 from +0x10). CSR
//! fields store masked per the SVD (OPAMP2 has no VP_SEL); CALOUT
//! (bit 30) is hardware output and always reads 0 — the model has no
//! analog calibration source, so the calibration comparator output
//! is a documented fixed 0, not invented precision. OTR/HSOTR trim
//! words store at [4:0]/[12:8].
//!
//! VREFBUF @0x58003C00: CSR (ENVR store, HIZ store, VRS[6:4] store;
//! VRR bit 3 is hardware status) and CCR (TRIM[5:0] store). VRR
//! reads as ENVR: silicon sets it after the buffer settles; the
//! model reports ready immediately (documented simplification —
//! firmware polling VRR still converges in one read).
//!
//! Both are register stores only: no analog signal path exists in
//! the model (no pin voltages), which is the same honesty boundary
//! as the COMP model's fixed-assumption sides (comp.rs).

use crate::system::System;
use super::Peripheral;

/// OPAMP1_CSR store mask (SVD: OPAEN, FORCE_VP, VP_SEL[3:2],
/// VM_SEL[6:5], OPAHSM, CALON, CALSEL[13:12], PGA_GAIN[17:14],
/// USERTRIM, TSTREF; CALOUT[30] is RO output).
const OPAMP1_CSR_MASK: u32 = (1 << 0) | (1 << 1) | (3 << 2) | (3 << 5)
    | (1 << 8) | (1 << 11) | (3 << 12) | (0xF << 14) | (1 << 18) | (1 << 29);
/// OPAMP2_CSR: no VP_SEL field (SVD).
const OPAMP2_CSR_MASK: u32 = OPAMP1_CSR_MASK & !(3 << 2);
/// OTR/HSOTR: TRIMOFFSETN[4:0] | TRIMOFFSETP[12:8].
const OTR_MASK: u32 = 0x1F | (0x1F << 8);

#[derive(Default)]
pub struct Opamp {
    /// 0 = H7 masks, 1 = L4 masks, 2 = G4 plain word store (see `g4`).
    mask_mode: u8,
    csr: [u32; 3],
    otr: [u32; 3],
    hsotr: [u32; 3],
    /// G4 register words: OPAMP1..6_CSR @+0x00..0x14 then
    /// OPAMP1..6_TCMR @+0x18..0x2C (stm32g474/g491/g431 SVDs, stride 4 —
    /// NOT the H7 0x10-stride CSR/OTR/HSOTR pages the stride decode
    /// below serves modes 0/1). Plain store; the TCMR LOCK bit's
    /// freeze is not modelled (documented store, mode-2 contract).
    g4: [u32; 12],
}

impl Opamp {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "OPAMP" {
            Some(Box::new(Self::default()))
        } else {
            None
        }
    }

    /// Family variant fixup (mod.rs from_svd): seat/mask selection by
    /// SVD base + presence of G4 TCMR registers (G4 OPAMP block is a
    /// plain word store; L4/H7 share the 0x10-stride CSR/OTR layout
    /// with different CSR masks).
    pub fn set_variant(&mut self, base: u32, g4_words: bool) {
        self.mask_mode = if g4_words { 2 } else if base == 0x4000_7800 { 1 } else { 0 };
    }
}

impl Peripheral for Opamp {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        if self.mask_mode == 2 {
            return if offset % 4 == 0 && offset < 0x30 { self.g4[(offset / 4) as usize] } else { 0 };
        }
        let i = (offset / 0x10) as usize;
        if i >= 3 {
            return 0;
        }
        match offset % 0x10 {
            0x00 => self.csr[i], // CALOUT (bit30) never stored: reads 0
            0x04 => self.otr[i],
            0x08 => self.hsotr[i],
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        if self.mask_mode == 2 {
            if offset % 4 == 0 && offset < 0x30 {
                self.g4[(offset / 4) as usize] = value;
            }
            return;
        }
        let i = (offset / 0x10) as usize;
        if i >= 3 {
            return;
        }
        match offset % 0x10 {
            0x00 => {
                let mask = match self.mask_mode {
                    1 => if i == 0 { 0x77FF | (1 << 31) } else { 0x77FF },
                    2 => u32::MAX,
                    _ => if i == 0 { OPAMP1_CSR_MASK } else { OPAMP2_CSR_MASK },
                };
                self.csr[i] = value & mask;
            }
            0x04 => self.otr[i] = value & OTR_MASK,
            0x08 => self.hsotr[i] = value & OTR_MASK,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    #[test]
    fn opamp_reset_and_store_masks() {
        let sys = test_dummy_system();
        let mut o = Opamp::new("OPAMP").unwrap();
        assert_eq!(o.read(&sys, 0x00), 0, "OPAMP1_CSR reset 0");
        assert_eq!(o.read(&sys, 0x10), 0, "OPAMP2_CSR reset 0");
        o.write(&sys, 0x00, 0xFFFF_FFFF);
        let r = o.read(&sys, 0x00);
        assert_eq!(r, OPAMP1_CSR_MASK, "OPAMP1 CSR keeps only SVD fields");
        assert_eq!(r & (1 << 30), 0, "CALOUT reads 0 (no analog source)");
        o.write(&sys, 0x10, 0xFFFF_FFFF);
        assert_eq!(o.read(&sys, 0x10), OPAMP2_CSR_MASK, "OPAMP2 drops VP_SEL");
        o.write(&sys, 0x04, 0xFFFF_FFFF);
        assert_eq!(o.read(&sys, 0x04), OTR_MASK, "OTR trim fields store");
        o.write(&sys, 0x18, 0x1F1F);
        assert_eq!(o.read(&sys, 0x18), 0x1F1F, "OPAMP2 HSOTR store");
    }

    #[test]

    #[test]
    fn g4_word_store_mode() {
        let sys = test_dummy_system();
        let mut boxed = Opamp::new("OPAMP").unwrap();
        let o = boxed.as_any_mut().downcast_mut::<Opamp>().unwrap();
        o.set_variant(0x4000_7800, true);
        o.write(&sys, 0x00, 1 | (2 << 14));
        o.write(&sys, 0x18, 0x1F); // TCMR1 seat under the stride decode
        assert_eq!(o.read(&sys, 0x00), 1 | (2 << 14), "CSR1 store unmasked");
        assert_eq!(o.read(&sys, 0x18), 0x1F, "TCMR1 store");
        assert_eq!(o.read(&sys, 0x04), 0, "CSR2 untouched");
    }

    #[test]
    fn l4_mask_mode_opa_range_only_opamp1() {
        let sys = test_dummy_system();
        let mut boxed = Opamp::new("OPAMP").unwrap();
        let o = boxed.as_any_mut().downcast_mut::<Opamp>().unwrap();
        o.set_variant(0x4000_7800, false);
        o.write(&sys, 0x00, 1 << 31);
        o.write(&sys, 0x10, 1 << 31);
        assert_eq!(o.read(&sys, 0x00) & (1 << 31), 1 << 31, "OPAMP1 OPA_RANGE stored");
        assert_eq!(o.read(&sys, 0x10) & (1 << 31), 0, "OPAMP2 has no OPA_RANGE");
    }
}
