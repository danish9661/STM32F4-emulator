use crate::system::System;
use super::Peripheral;

/// STM32G474 VREFBUF (@0x40010030): CSR@0 (reset HIZ@1 = 0x2) / CCR@4.
/// Register-store model: the buffered reference output has no analog
/// load here, so ENVR/HIZ/VRR/VRS and TRIM store and read back exactly.
pub struct Vrefbuf {
    csr: u32,
    ccr: u32,
}

impl Default for Vrefbuf {
    fn default() -> Self { Self { csr: 0x2, ccr: 0 } }
}

impl Vrefbuf {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "VREFBUF" { Some(Box::new(Self::default())) } else { None }
    }
}

impl Peripheral for Vrefbuf {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.csr,
            0x04 => self.ccr,
            _ => 0,
        }
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => { self.csr = value; }
            0x04 => { self.ccr = value & 0x3F; }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    #[test]
    fn reset_and_stores() {
        let sys = test_dummy_system();
        let mut boxed = Vrefbuf::new("VREFBUF").unwrap();
        let v = boxed.as_any_mut().downcast_mut::<Vrefbuf>().unwrap();
        assert_eq!(v.read(&sys, 0x00), 0x2, "CSR reset HIZ");
        assert_eq!(v.read(&sys, 0x04), 0, "CCR reset 0");
        v.write(&sys, 0x00, 1 | (2 << 4)); // ENVR + VRS=2
        v.write(&sys, 0x04, 0x2A);
        assert_eq!(v.read(&sys, 0x00), 1 | (2 << 4), "CSR store");
        assert_eq!(v.read(&sys, 0x04), 0x2A, "CCR TRIM store");
    }
}
