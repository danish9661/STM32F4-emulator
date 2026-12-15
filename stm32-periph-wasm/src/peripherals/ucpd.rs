use crate::system::System;
use super::Peripheral;

/// STM32G474 UCPD1 USB-C PD controller (@0x4000A000): CFG1@0 / CFG2@4 /
/// CR@0x0C / IMR@0x10 / SR@0x14 / ICR@0x18 / TX_ORDSET@0x1C /
/// TX_PAYSZ@0x20 / TXDR@0x24 / RX_ORDSET@0x28 / RX_PAYSZ@0x2C /
/// RXDR@0x30 / RX_ORDEXT1@0x34 / RX_ORDEXT2@0x38.
///
/// Honest skeleton (documented): BMC line coding, message framing and
/// the CC voltage state machines are a separate large model (HRTIM-lane
/// scale) and are NOT executed here. What exists: every config/status
/// register stores and reads back at its silicon seat, SR reads its
/// stored status word (0 at reset; flags arrive only via the `note_sr`
/// harness seam), and ICR writes clear SR bits w1c-style.
pub struct Ucpd {
    regs: [u32; 16],
    sr: u32,
}

impl Default for Ucpd {
    fn default() -> Self { Self { regs: [0; 16], sr: 0 } }
}

impl Ucpd {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // UCPD1 (G4/G0/U5/H5/L5), UCPD2 (G0 second instance @0x4000A400)
        // and digitless "UCPD" (STM32N657 SVD @0x4000FC00) share this
        // exact register map (SVD-verified offsets on all three).
        match name {
            "UCPD1" | "UCPD2" | "UCPD" => Some(Box::new(Self::default())),
            _ => None,
        }
    }

    /// Harness seam: latch status bits into SR (the BMC engine that
    /// would set them on silicon is out of scope — see header).
    pub fn note_sr(&mut self, bits: u32) { self.sr |= bits; }
}

impl Peripheral for Ucpd {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        if offset == 0x14 { return self.sr; }
        if offset <= 0x38 && offset % 4 == 0 {
            self.regs[(offset / 4) as usize]
        } else { 0 }
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x14 => {} // SR is status, not writable
            0x18 => { self.sr &= !value; } // ICR w1c
            o if o <= 0x38 && o % 4 == 0 => {
                self.regs[(o / 4) as usize] = value;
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
    fn config_stores_reset_and_sr_clear() {
        let sys = test_dummy_system();
        let mut boxed = Ucpd::new("UCPD1").unwrap();
        let u = boxed.as_any_mut().downcast_mut::<Ucpd>().unwrap();
        assert_eq!(u.read(&sys, 0x00), 0, "CFG1 reset 0");
        assert_eq!(u.read(&sys, 0x14), 0, "SR reset 0");
        u.write(&sys, 0x00, 0x8000_0001); // UCPDEN + HBITCLKDIV
        u.write(&sys, 0x0C, 0x20); // CR PHYRXEN
        u.write(&sys, 0x24, 0xA5); // TXDR
        assert_eq!(u.read(&sys, 0x00), 0x8000_0001, "CFG1 store");
        assert_eq!(u.read(&sys, 0x0C), 0x20, "CR store");
        assert_eq!(u.read(&sys, 0x24), 0xA5, "TXDR store");
        u.note_sr(0x101);
        assert_eq!(u.read(&sys, 0x14), 0x101, "SR latched via harness");
        u.write(&sys, 0x18, 0x100); // ICR clears RXNE-ish bit8
        assert_eq!(u.read(&sys, 0x14), 0x1, "ICR w1c clears");
    }
}
