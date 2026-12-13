//! IPCC (inter-processor communication controller) — STM32WB55.
//!
//! Register layout, reset values and IRQ numbers are taken verbatim from
//! the STM32WB55_CM4 SVD (Keil DFP 1.20.0, `site/vendor/stm32wb55xx.svd`):
//! base 0x58000C00, `IPCC_C1_RX_IT` = IRQ 44, `IPCC_C1_TX_IT` = IRQ 45.
//! The CM0+ SVD (`STM32WB55_CM0P.svd`, same DFP) lists `IPCC_C2_RX_IT` =
//! IRQ 19 on the CPU2 side and no CPU2 TX-free line at all — see the
//! evaluate() note below.
//!
//! There are NO C1GR/C2GR "generate" registers on the WB55 (those names
//! belong to other STM32 families): generation is the set half of
//! C1SCR/C2SCR, reception/clear is the clear half of the *receiving*
//! side's SCR, and the flags are read back from C1TO2SR/C2TOC1SR.
//! Mask semantics (MR bit set = masked) follow ST's LL driver
//! (`stm32wbxx_ll_ipcc.h`): EnableReceiveChannel CLEARs the CHxOM bit,
//! DisableReceiveChannel SETs it; EnableTransmitChannel CLEARs CHxFM.
//!
//! Dual-core phase 2: the lines target their OWN core's NVIC — C1 RX
//! (44) + C1 TX-free (45) pend on CPU1's `nvic`, C2 RX (19) pends on
//! CPU2's `nvic2` (each line level-tracks its flag). CPU2 TX-free has
//! no SVD IRQ number to pend to, so its enable/mask state is stored
//! but pends nothing (documented gap, not an invented vector).

use crate::system::System;
use super::Peripheral;

/// IPCC CPU1 receive-occupied IRQ (SVD `IPCC_C1_RX_IT`).
pub const IPCC_C1_RX_IRQ: i32 = 44;
/// IPCC CPU1 transmit-free IRQ (SVD `IPCC_C1_TX_IT`).
pub const IPCC_C1_TX_IRQ: i32 = 45;
/// IPCC CPU2 receive-occupied IRQ (CM0+ SVD `IPCC_C2_RX_IT`). Pended on
/// CPU2's NVIC (`nvic2`) since phase 2 (see module doc).
pub const IPCC_C2_RX_IRQ: i32 = 19;

const CH_MASK: u32 = 0x3F; // channels 1..6
const CR_MASK: u32 = (1 << 16) | 1; // TXFIE | RXOIE

#[derive(Debug)]
pub struct Ipcc {
    c1cr: u32,
    c2cr: u32,
    c1mr: u32,
    c2mr: u32,
    /// Channel flags CPU1 -> CPU2 (C1TO2SR bits 0..5).
    c1_to_c2: u32,
    /// Channel flags CPU2 -> CPU1 (C2TOC1SR bits 0..5).
    c2_to_c1: u32,
}

impl Default for Ipcc {
    fn default() -> Self {
        Self {
            c1cr: 0,
            c2cr: 0,
            c1mr: 0xFFFF_FFFF, // SVD resetValue: every channel masked
            c2mr: 0xFFFF_FFFF,
            c1_to_c2: 0,
            c2_to_c1: 0,
        }
    }
}

impl Ipcc {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "IPCC" { Some(Box::new(Self::default())) } else { None }
    }

    /// Level-evaluate the three SVD-documented IRQ lines from the
    /// current flag/mask/enable state: pend while asserted, clear
    /// while deasserted (a level line dropping must not leave a stale
    /// NVIC pending bit behind — the pin "clear via SCR -> IRQ
    /// re-evaluates" depends on it). Called after every state-changing
    /// write (SCR set/clear, CR/MR reprogramming), never from tick():
    /// flags only move on SCR writes, and write-time evaluation is
    /// what makes unmasking an already-set flag assert its IRQ.
    fn evaluate(&self, sys: &System) {
        // C1 RX occupied: any C2->C1 flag on an enabled (MR bit clear)
        // channel, with RXOIE set.
        let c1_rx = self.c1cr & 1 != 0
            && (self.c2_to_c1 & !self.c1mr & CH_MASK) != 0;
        // C1 TX free: TXFIE set and at least one FM-enabled channel of
        // the C1->C2 direction is free (flag clear).
        let c1_tx = self.c1cr & (1 << 16) != 0
            && ((self.c1_to_c2 & CH_MASK) ^ CH_MASK) & (!self.c1mr >> 16) & CH_MASK != 0;
        // C2 RX occupied (targets CPU2's NVIC since phase 2).
        let c2_rx = self.c2cr & 1 != 0
            && (self.c1_to_c2 & !self.c2mr & CH_MASK) != 0;
        // C2 TX free: no IRQ number in either WB SVD — intentionally
        // not pended (see module doc).
        {
            let mut nvic = sys.p.nvic.borrow_mut();
            if c1_rx { nvic.set_intr_pending(IPCC_C1_RX_IRQ); } else { nvic.clear_pending(IPCC_C1_RX_IRQ); }
            if c1_tx { nvic.set_intr_pending(IPCC_C1_TX_IRQ); } else { nvic.clear_pending(IPCC_C1_TX_IRQ); }
        }
        {
            let mut nvic2 = sys.p.nvic2.borrow_mut();
            if c2_rx { nvic2.set_intr_pending(IPCC_C2_RX_IRQ); } else { nvic2.clear_pending(IPCC_C2_RX_IRQ); }
        }
    }
}

impl Peripheral for Ipcc {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.c1cr,
            0x04 => self.c1mr,
            0x08 => 0, // C1SCR is write-only (SVD access)
            0x0C => self.c1_to_c2 & CH_MASK,
            0x10 => self.c2cr,
            0x14 => self.c2mr,
            0x18 => 0, // C2SCR is write-only (SVD access)
            0x1C => self.c2_to_c1 & CH_MASK,
            0x3F0 => 0x0000_0006, // HWCFGR.CHANNELS = 6 (SVD resetValue)
            0x3F4 => 0x0000_0010, // VERR (SVD resetValue)
            0x3F8 => 0x0010_0071, // IPIDR (SVD resetValue)
            0x3FC => 0xA3C5_DD01, // SIDR (SVD resetValue)
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => self.c1cr = value & CR_MASK,
            0x04 => self.c1mr = value,
            0x08 => {
                // C1SCR: bits 16..21 set C1->C2 flags, bits 0..5 clear
                // C2->C1 flags (the receiver clears what it consumed).
                self.c1_to_c2 |= (value >> 16) & CH_MASK;
                self.c2_to_c1 &= !(value & CH_MASK);
            }
            0x10 => self.c2cr = value & CR_MASK,
            0x14 => self.c2mr = value,
            0x18 => {
                // C2SCR: bits 16..21 set C2->C1 flags, bits 0..5 clear
                // C1->C2 flags.
                self.c2_to_c1 |= (value >> 16) & CH_MASK;
                self.c1_to_c2 &= !(value & CH_MASK);
            }
            _ => {}
        }
        // Every state-changing arm lands here; read-only/unknown
        // offsets fall through with unchanged state (evaluate is then
        // a harmless no-cost re-check of the same levels).
        self.evaluate(sys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_values_match_svd() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Ipcc::new("IPCC").unwrap();
        assert!(boxed.as_any_mut().downcast_mut::<Ipcc>().is_some());
        // MR reset: all masked (SVD resetValue 0xFFFFFFFF).
        assert_eq!(boxed.read(&sys, 0x04), 0xFFFF_FFFF, "C1MR reset");
        assert_eq!(boxed.read(&sys, 0x14), 0xFFFF_FFFF, "C2MR reset");
        assert_eq!(boxed.read(&sys, 0x00), 0, "C1CR reset");
        assert_eq!(boxed.read(&sys, 0x10), 0, "C2CR reset");
        assert_eq!(boxed.read(&sys, 0x0C), 0, "C1TO2SR reset");
        assert_eq!(boxed.read(&sys, 0x1C), 0, "C2TOC1SR reset");
        assert_eq!(boxed.read(&sys, 0x3F0), 6, "HWCFGR.CHANNELS=6");
        assert_eq!(boxed.read(&sys, 0x3F4), 0x10, "VERR");
        assert_eq!(boxed.read(&sys, 0x3F8), 0x0010_0071, "IPIDR");
        assert_eq!(boxed.read(&sys, 0x3FC), 0xA3C5_DD01, "SIDR");
        assert_eq!(boxed.read(&sys, 0x08), 0, "SCR write-only reads 0");
    }

    #[test]
    fn c1_generate_visible_to_c2_masked_then_unmasked() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Ipcc::new("IPCC").unwrap();
        // C2 RX enable on, but CH1 still masked (C2MR reset = 1).
        boxed.write(&sys, 0x10, 1); // C2CR.RXOIE
        // C1 sets channel 1 towards C2.
        boxed.write(&sys, 0x08, 1 << 16); // C1SCR.CH1S
        assert_eq!(boxed.read(&sys, 0x0C) & 1, 1, "C1TO2SR.CH1F set");
        assert!(!sys.p.nvic2.borrow().irq_pending(IPCC_C2_RX_IRQ),
            "masked channel pends no C2 RX IRQ");
        // Unmask CH1OM (clear MR bit 0): the level asserts — on CPU2's
        // NVIC since phase 2, never on CPU1's.
        let mr2 = boxed.read(&sys, 0x14) & !1u32;
        boxed.write(&sys, 0x14, mr2);
        assert!(sys.p.nvic2.borrow().irq_pending(IPCC_C2_RX_IRQ),
            "unmasking a set flag pends C2 RX on nvic2");
        assert!(!sys.p.nvic.borrow().irq_pending(IPCC_C2_RX_IRQ),
            "C2 RX line leaked onto CPU1 nvic");
        // Receiver clears via its own SCR clear half: flag + IRQ drop.
        boxed.write(&sys, 0x18, 1); // C2SCR.CH1C
        assert_eq!(boxed.read(&sys, 0x0C) & 1, 0, "C1TO2SR.CH1F cleared");
        assert!(!sys.p.nvic2.borrow().irq_pending(IPCC_C2_RX_IRQ),
            "clear re-evaluates: C2 RX deasserted");
    }

    #[test]
    fn c2_generate_pends_c1_rx_and_c1_clear_releases() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Ipcc::new("IPCC").unwrap();
        boxed.write(&sys, 0x00, 1); // C1CR.RXOIE
        // CH2 masked at reset: generation sets the flag, no IRQ.
        boxed.write(&sys, 0x18, 2 << 16); // C2SCR.CH2S
        assert_eq!(boxed.read(&sys, 0x1C) & 2, 2, "C2TOC1SR.CH2F set");
        assert!(!sys.p.nvic.borrow().irq_pending(IPCC_C1_RX_IRQ),
            "masked channel pends no C1 RX IRQ");
        // Enable RX channel 2 (clear C1MR.CH2OM).
        let mr1 = boxed.read(&sys, 0x04) & !(1u32 << 1);
        boxed.write(&sys, 0x04, mr1);
        assert!(sys.p.nvic.borrow().irq_pending(IPCC_C1_RX_IRQ),
            "C2->C1 generation pends IRQ44 once unmasked");
        // CR RXOIE off drops the line even with the flag set.
        boxed.write(&sys, 0x00, 0);
        assert!(!sys.p.nvic.borrow().irq_pending(IPCC_C1_RX_IRQ),
            "RXOIE=0 gates the IRQ");
        // Re-enable, then clear via C1SCR.CH2C: status + IRQ drop.
        boxed.write(&sys, 0x00, 1);
        assert!(sys.p.nvic.borrow().irq_pending(IPCC_C1_RX_IRQ));
        boxed.write(&sys, 0x08, 2); // C1SCR.CH2C
        assert_eq!(boxed.read(&sys, 0x1C) & 2, 0, "C2TOC1SR.CH2F cleared");
        assert!(!sys.p.nvic.borrow().irq_pending(IPCC_C1_RX_IRQ),
            "clear via C1SCR re-evaluates IRQ44 low");
    }

    #[test]
    fn tx_free_level_follows_enabled_free_channels() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Ipcc::new("IPCC").unwrap();
        // Enable TXFIE + FM for CH1 only (clear C1MR bit 16).
        boxed.write(&sys, 0x00, 1 << 16);
        let mr1 = boxed.read(&sys, 0x04) & !(1u32 << 16);
        boxed.write(&sys, 0x04, mr1);
        assert!(sys.p.nvic.borrow().irq_pending(IPCC_C1_TX_IRQ),
            "CH1 free + FM enabled + TXFIE pends IRQ45");
        // Occupy CH1: no enabled free channel left -> line drops.
        boxed.write(&sys, 0x08, 1 << 16); // C1SCR.CH1S
        assert!(!sys.p.nvic.borrow().irq_pending(IPCC_C1_TX_IRQ),
            "all enabled TX channels occupied drops IRQ45");
        // Free it from the receiver side: line re-asserts.
        boxed.write(&sys, 0x18, 1); // C2SCR.CH1C
        assert!(sys.p.nvic.borrow().irq_pending(IPCC_C1_TX_IRQ),
            "CH1 free again re-pends IRQ45");
    }

    /// Phase-2 cross-core pin: C1->C2 generation pends ONLY nvic2's
    /// IRQ19; C2->C1 generation pends ONLY nvic's IRQ44.
    #[test]
    fn cross_core_generation_pends_only_target_nvic() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Ipcc::new("IPCC").unwrap();
        // Enable RX on both sides, unmask CH1 both ways.
        boxed.write(&sys, 0x00, 1); // C1CR.RXOIE
        boxed.write(&sys, 0x10, 1); // C2CR.RXOIE
        let mr1 = boxed.read(&sys, 0x04) & !1u32;
        boxed.write(&sys, 0x04, mr1);
        let mr2 = boxed.read(&sys, 0x14) & !1u32;
        boxed.write(&sys, 0x14, mr2);
        // C1 -> C2.
        boxed.write(&sys, 0x08, 1 << 16); // C1SCR.CH1S
        assert!(sys.p.nvic2.borrow().irq_pending(IPCC_C2_RX_IRQ), "C1->C2 pends nvic2 IRQ19");
        assert!(!sys.p.nvic.borrow().irq_pending(IPCC_C1_RX_IRQ), "C1->C2 leaked to nvic IRQ44");
        assert!(!sys.p.nvic.borrow().irq_pending(IPCC_C2_RX_IRQ), "C1->C2 leaked IRQ19 onto nvic");
        // C2 -> C1.
        boxed.write(&sys, 0x18, 1 << 16); // C2SCR.CH1S
        assert!(sys.p.nvic.borrow().irq_pending(IPCC_C1_RX_IRQ), "C2->C1 pends nvic IRQ44");
        assert!(!sys.p.nvic2.borrow().irq_pending(IPCC_C1_RX_IRQ), "C2->C1 leaked IRQ44 onto nvic2");
    }

    #[test]
    fn cr_reserved_bits_masked_and_names_claimed_exactly() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Ipcc::new("IPCC").unwrap();
        boxed.write(&sys, 0x00, 0xFFFF_FFFF);
        assert_eq!(boxed.read(&sys, 0x00), 0x0001_0001, "C1CR stores TXFIE|RXOIE only");
        boxed.write(&sys, 0x10, 0xFFFF_FFFF);
        assert_eq!(boxed.read(&sys, 0x10), 0x0001_0001, "C2CR stores TXFIE|RXOIE only");
        assert!(Ipcc::new("IPCC").is_some());
        assert!(Ipcc::new("IPCC1").is_none(), "exact-name claim, no prefix swallow");
        assert!(Ipcc::new("HSEM").is_none());
    }
}
