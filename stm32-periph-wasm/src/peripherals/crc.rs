use crate::system::System;
use super::Peripheral;

const CRC32_POLY: u32 = 0x04C1_1DB7;

fn crc32_byte(crc: u32, byte: u8) -> u32 {
    let mut crc = crc ^ (byte as u32) << 24;
    for _ in 0..8 { if crc & 0x8000_0000 != 0 { crc = (crc << 1) ^ CRC32_POLY; } else { crc <<= 1; } }
    crc
}

fn crc32_word(crc: u32, word: u32) -> u32 {
    let mut crc = crc;
    for i in (0..4).rev() { crc = crc32_byte(crc, (word >> (i * 8)) as u8); }
    crc
}

pub struct Crc { dr: u32, idr: u32, cr: u32 }

impl Crc {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "CRC" { Some(Box::new(Crc { dr: 0xFFFF_FFFF, idr: 0, cr: 0 })) } else { None }
    }
}

impl Peripheral for Crc {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset { 0x00 => self.dr, 0x04 => self.idr, 0x08 => self.cr, _ => 0 }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => self.dr = crc32_word(self.dr, value),
            0x04 => self.idr = value & 0xFF,
            0x08 => { self.cr = value & 0xFFFFFFFE; if value & 1 != 0 { self.dr = 0xFFFF_FFFF; } }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // STM32 CRC32 (non-reflected, init 0xFFFF_FFFF): known vector from
    // comprehensive_test's guest CHECK + reset/IDR contract.
    #[test]
    fn crc32_word_reset_and_idr() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Crc::new("CRC").unwrap();
        let c = boxed.as_any_mut().downcast_mut::<Crc>().unwrap();
        assert_eq!(c.read(&sys, 0x00), 0xFFFF_FFFF, "power-on DR");
        c.write(&sys, 0x00, 0x3132_3334); // "1234"
        assert_eq!(c.read(&sys, 0x00), 0xA695_C4AA, "CRC32 of 0x31323334");
        c.write(&sys, 0x04, 0xDE);
        assert_eq!(c.read(&sys, 0x04), 0xDE, "IDR round-trip");
        c.write(&sys, 0x08, 1); // CR.RESET
        assert_eq!(c.read(&sys, 0x00), 0xFFFF_FFFF, "reset value");
    }
}
