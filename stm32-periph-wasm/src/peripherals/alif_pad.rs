use crate::system::System;
use super::Peripheral;

/// Alif Ensemble (STM32N6 / AE3) GPIO pad registers, as driven by the
/// OpenMV firmware's `omv_gpio_write(pin, level)`: pin byte0 = port,
/// byte1 = bit; the word address is `(port + 0x49000) << 12` for ports
/// 0..14 and the fixed page 0x42002000 for port 15, and the write is a
/// read-modify-write of one bit in the word at that base (full-word
/// RMW, so storage must read back what was written). Other pad
/// registers (alt-func config via `omv_gpio_config`) land at other
/// offsets in the same pages and are stored verbatim.
///
/// The model is plain word storage plus publication into the
/// `ALIF_PAD_WORDS` atomics (system.rs): AlifSpi reads its CS pad bit
/// from the mirror so CS edges reach SPI peers without any slot
/// cross-borrow (the §68 reentrancy rule). Pad input levels (IDR) are
/// not modeled — the AE3 firmware drives these pads as outputs
/// (CS/RS/RST/LED) and never reads them back in the boot path.
pub const ALIF_PAD_BASE: u32 = 0x4900_0000;
pub const ALIF_PAD_END: u32 = 0x4901_0000;
pub const ALIF_PAD15_BASE: u32 = 0x4200_2000;
pub const ALIF_PAD15_END: u32 = 0x4200_3000;

pub struct AlifPad {
    base: u32,
    words: Vec<u32>,
}

impl AlifPad {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        let base = match name {
            "ALIF_PAD" => ALIF_PAD_BASE,
            "ALIF_PAD15" => ALIF_PAD15_BASE,
            _ => return None,
        };
        let end = if base == ALIF_PAD_BASE { ALIF_PAD_END } else { ALIF_PAD15_END };
        Some(Box::new(Self { base, words: vec![0; ((end - base) / 4) as usize] }))
    }
}

impl Peripheral for AlifPad {
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        self.words.get((offset >> 2) as usize).copied().unwrap_or(0)
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        if let Some(w) = self.words.get_mut((offset >> 2) as usize) {
            *w = value;
            crate::system::alif_pad_publish(self.base + (offset & !3), value);
        }
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    #[test]
    fn pad_storage_rmw_and_cs_mirror() {
        // Fail-pre: module/publish path absent (compile). The guest's
        // CS sequence is RMW on the pad word; storage must round-trip
        // and the mirror must publish the AE3 IMU CS bit (port 11,
        // bit 7 -> 0x4900b000) for AlifSpi to sample.
        let sys = test_dummy_system();
        let mut pad = AlifPad::new("ALIF_PAD").unwrap();
        let off = 0x4900_b000 - ALIF_PAD_BASE;
        // CS high (idle): set bit7.
        pad.write(&sys, off, 1 << 7);
        assert_eq!(pad.read(&sys, off), 1 << 7);
        assert_eq!(crate::system::alif_pad_word(0x4900_b000), 1 << 7);
        let s1 = crate::system::alif_pad_stamp(0x4900_b000);
        // CS low: RMW clear.
        pad.write(&sys, off, 0);
        assert_eq!(crate::system::alif_pad_word(0x4900_b000) >> 7 & 1, 0);
        assert!(crate::system::alif_pad_stamp(0x4900_b000) > s1, "stamp advances per publish");
        // Port 15 page publishes at index 16, distinct from port 2.
        let mut pad15 = AlifPad::new("ALIF_PAD15").unwrap();
        pad15.write(&sys, 0, 0xABCD);
        assert_eq!(crate::system::alif_pad_word(0x4200_2000), 0xABCD);
        assert_eq!(crate::system::alif_pad_word(0x4900_2000), 0, "port-2 page untouched");
    }
}
