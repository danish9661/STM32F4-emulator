//! DMAMUX1/DMAMUX2 (DMA request router) — STM32H7xx (and F7 DMAMUX1).
//!
//! Register file per the STM32H743 SVD: DMAMUX1 @0x40020800 (16
//! channels), DMAMUX2 @0x58025800 (8 channels). Per-channel CxCR at
//! +0x00 (DMAREQ_ID, SOIE, EGE, SE, SPOL, NBREQ, SYNC_ID), CSR
//! (sync-overrun flags SOFx) @+0x80, CFR (clear SOFx, w1c) @+0x84,
//! generator RGxCR @+0x100, RGSR (generator overrun OFx) @+0x140,
//! RGCFR (clear OFx, w1c) @+0x144. DMAMUX1_OV (IRQ102) / DMAMUX2_OVR
//! (IRQ128) pend when an overrun flag latches under SOIE/OIE — the
//! harness-injected overrun path below pends them like silicon.
//!
//! HONEST SCOPE: request ROUTING is implicit in this model. The
//! CxCR/RGxCR stores are firmware-visible register state (readback
//! exact, field-masked per the SVD), and overrun flags behave
//! (CSR/RGSR latch, CFR/RGCFR clear, IRQ pend under the enables).
//! But no DMA transfer waits on a muxed request: BDMA/DMA transfers
//! start at EN (the F1-model contract), so a firmware that programs
//! a mux wrongly still transfers. Wiring real request gating needs
//! a request source per peripheral function, which the model's
//! staging contract does not have — stated here, not silent.

use crate::system::System;
use super::Peripheral;

const IRQ_OV1: i32 = 102; // DMAMUX1_OV (H743 SVD)
const IRQ_OV2: i32 = 128; // DMAMUX2_OVR (H743 SVD)

#[derive(Default)]
pub struct Dmamux {
    nch: usize,
    two: bool,
    cr: [u32; 16],
    rgcr: [u32; 8],
    sof: u16,
    of: u8,
}

impl Dmamux {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        match name {
            // G474's single DMAMUX (16ch, DMAMUX1-width fields).
            "DMAMUX" => Some(Box::new(Self { nch: 16, two: false, ..Self::default() })),
            "DMAMUX1" => Some(Box::new(Self { nch: 16, two: false, ..Self::default() })),
            "DMAMUX2" => Some(Box::new(Self { nch: 8, two: true, ..Self::default() })),
            _ => None,
        }
    }

    /// CxCR store mask (SVD fields; ID/SYNC widths differ 1 vs 2).
    fn cr_mask(&self) -> u32 {
        let id = if self.two { 0x1F } else { 0x7F };
        let sync = if self.two { 0x1F << 24 } else { 0x7 << 24 };
        id | (1 << 8) | (1 << 9) | (1 << 16) | (3 << 17) | (0x1F << 19) | sync
    }

    /// RGxCR store mask (SIG_ID width differs 1 vs 2).
    fn rgcr_mask(&self) -> u32 {
        let id = if self.two { 0x1F } else { 0x7 };
        id | (1 << 8) | (1 << 16) | (3 << 17) | (0x1F << 19)
    }

    fn ov_irq(&self) -> i32 {
        if self.two { IRQ_OV2 } else { IRQ_OV1 }
    }

    /// Harness = a sync event arriving while the channel's previous
    /// sync request is still unserved: latch SOFx (CSR) and pend the
    /// overrun IRQ when the channel's SOIE is set. (No sync-event
    /// source exists in the model; this is the injection point.)
    pub fn sync_overrun(&mut self, sys: &System, ch: usize) {
        if ch >= self.nch {
            return;
        }
        self.sof |= 1u16 << ch;
        if self.cr[ch] & (1 << 8) != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(self.ov_irq());
        }
    }

    /// Harness = a generator request burst overrun: latch OFx (RGSR),
    /// pend the overrun IRQ when the generator's OIE is set.
    pub fn group_overrun(&mut self, sys: &System, g: usize) {
        if g >= 8 {
            return;
        }
        self.of |= 1u8 << g;
        if self.rgcr[g] & (1 << 8) != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(self.ov_irq());
        }
    }
}

impl Peripheral for Dmamux {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x80 => (self.sof & ((1u32 << self.nch) - 1) as u16) as u32,
            0x84 => 0, // CFR write-only
            0x140 => self.of as u32,
            0x144 => 0, // RGCFR write-only
            _ if offset < 0x40 => {
                let c = (offset / 4) as usize;
                if c < self.nch { self.cr[c] } else { 0 }
            }
            _ if (0x100..0x120).contains(&offset) => {
                let g = ((offset - 0x100) / 4) as usize;
                self.rgcr[g]
            }
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x80 => {} // CSR read-only status
            0x84 => {
                self.sof &= !(value as u16) & ((1u32 << self.nch) - 1) as u16;
            }
            0x140 => {} // RGSR read-only
            0x144 => {
                self.of &= !(value as u8);
            }
            _ if offset < 0x40 => {
                let c = (offset / 4) as usize;
                if c < self.nch {
                    self.cr[c] = value & self.cr_mask();
                }
            }
            _ if (0x100..0x120).contains(&offset) => {
                let g = ((offset - 0x100) / 4) as usize;
                self.rgcr[g] = value & self.rgcr_mask();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    #[test]
    fn reset_store_and_masks() {
        let sys = test_dummy_system();
        let mut m = Dmamux::new("DMAMUX1").unwrap();
        assert_eq!(m.read(&sys, 0x00), 0, "C0CR reset 0");
        assert_eq!(m.read(&sys, 0x80), 0, "CSR reset 0");
        // Full-field write sticks; undefined bits (7, 10..15, 27..31) drop.
        let v = 0xFFFF_FFFFu32;
        m.write(&sys, 0x04, v); // C1CR
        let r = m.read(&sys, 0x04);
        assert_eq!(r & 0x7F, 0x7F, "DMAREQ_ID[6:0] stores");
        assert_eq!(r & (0xFF << 7) & !(0x3 << 8), 0, "reserved bits read 0");
        assert_eq!(r >> 27, 0, "SYNC_ID[26:24] is 3 bits on DMAMUX1");
        assert_eq!(r & (0x1F << 19), 0x1F << 19, "NBREQ stores");
        // RG3CR store.
        m.write(&sys, 0x10C, 0xFFFF_FFFF);
        assert_eq!(m.read(&sys, 0x10C) & 0x7, 0x7, "SIG_ID[2:0] on DMAMUX1");
        assert_eq!(m.read(&sys, 0x10C) >> 5 & 0x3, 0, "SIG_ID reserved drops");
    }

    #[test]
    fn sync_overrun_latches_csr_clears_via_cfr() {
        let sys = test_dummy_system();
        let mut m = Dmamux::new("DMAMUX1").unwrap();
        let d = m.as_any_mut().downcast_mut::<Dmamux>().unwrap();
        d.cr[3] = 1 << 8; // SOIE on channel 3
        d.sync_overrun(&sys, 3);
        assert_eq!(m.read(&sys, 0x80) & (1 << 3), 1 << 3, "SOF3 latched");
        assert!(sys.p.nvic.borrow().irq_pending(IRQ_OV1), "SOIE pends DMAMUX1_OV IRQ102");
        m.write(&sys, 0x84, 1 << 3); // CFR CSOF3
        assert_eq!(m.read(&sys, 0x80) & (1 << 3), 0, "CFR clears SOF3");
        // Without SOIE: flag latches, no IRQ.
        let sys2 = test_dummy_system();
        let mut m2 = Dmamux::new("DMAMUX1").unwrap();
        m2.as_any_mut().downcast_mut::<Dmamux>().unwrap().sync_overrun(&sys2, 0);
        assert_eq!(m2.read(&sys2, 0x80) & 1, 1, "SOF0 latched without SOIE");
        assert!(!sys2.p.nvic.borrow().irq_pending(IRQ_OV1), "no pend without SOIE");
        // CSR is read-only: writes do not set flags.
        m2.write(&sys2, 0x80, 0xFFFF);
        assert_eq!(m2.read(&sys2, 0x80), 1, "CSR write ignored");
    }

    #[test]
    fn generator_overrun_and_dmamux2_widths() {
        let sys = test_dummy_system();
        let mut m = Dmamux::new("DMAMUX2").unwrap();
        let d = m.as_any_mut().downcast_mut::<Dmamux>().unwrap();
        d.rgcr[0] = 1 << 8; // OIE generator 0
        d.group_overrun(&sys, 0);
        assert_eq!(m.read(&sys, 0x140) & 1, 1, "OF0 latched");
        // NVIC widened to 160 vectors (2026-12): DMAMUX2_OVR (128) pends.
        assert!(sys.p.nvic.borrow().irq_pending(IRQ_OV2),
            "DMAMUX2_OVR pend lands post-widening");
        m.write(&sys, 0x144, 1); // RGCFR COF0
        assert_eq!(m.read(&sys, 0x140) & 1, 0, "RGCFR clears OF0");
        // DMAMUX2: 5-bit DMAREQ_ID / SYNC_ID, 8 channels only.
        m.write(&sys, 0x00, 0xFFFF_FFFF);
        assert_eq!(m.read(&sys, 0x00) & 0x7F, 0x1F, "DMAREQ_ID[4:0] on DMAMUX2");
        assert_eq!(m.read(&sys, 0x00) >> 24, 0x1F, "SYNC_ID[28:24] on DMAMUX2");
        m.write(&sys, 0x20, 0xFFFF_FFFF); // C8CR: does not exist on DMAMUX2
        assert_eq!(m.read(&sys, 0x20), 0, "channel 8 absent on DMAMUX2");
    }

    #[test]
    fn names_claimed_exactly() {
        assert!(Dmamux::new("DMAMUX1").is_some());
        assert!(Dmamux::new("DMAMUX2").is_some());
        // G474 SVD names its single mux plain "DMAMUX" (16ch).
        assert!(Dmamux::new("DMAMUX").is_some());
        assert!(Dmamux::new("DMAMUX3").is_none());
    }
}
