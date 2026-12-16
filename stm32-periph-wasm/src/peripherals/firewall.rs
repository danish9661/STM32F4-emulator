use crate::system::System;
use super::Peripheral;

// STM32 firewall (L476 @0x40011C00; absent on F4 silicon): a code-segment
// address/length window (CSSA/CSL), a non-volatile-data window
// (NVDSSA/NVDSL), a volatile-data window (VDSSA/VDSL) and CR
// (FPA/VDS/VDE). The model is a verbatim store behind the SVD field
// masks (the OPAMP-store pattern): the firewall gates EXECUTION of the
// code segment and data accesses to the windows on silicon, but
// enforcement needs an MPU-style fetch/data check on the segments —
// deliberately out of scope here; the register contract (reset 0,
// field-masked store) is what firmware programming observes, and the
// CR bits read back exactly as written.
pub struct Firewall {
    cssa: u32,
    csl: u32,
    nvdssa: u32,
    nvdsl: u32,
    vdssa: u32,
    vdsl: u32,
    cr: u32,
}

impl Default for Firewall {
    fn default() -> Self {
        Self { cssa: 0, csl: 0, nvdssa: 0, nvdsl: 0, vdssa: 0, vdsl: 0, cr: 0 }
    }
}

impl Firewall {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // "Firewall" = STM32L052 SVD spelling (sole mixed-case block
        // in the vendor census; every other SVD says FIREWALL).
        if name == "FIREWALL" || name == "Firewall" {
            Some(Box::new(Self::default()))
        } else {
            None
        }
    }
}

impl Peripheral for Firewall {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cssa,
            0x04 => self.csl,
            0x08 => self.nvdssa,
            0x0C => self.nvdsl,
            0x10 => self.vdssa,
            0x14 => self.vdsl,
            0x20 => self.cr,
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            // ADD[23:8] (CSSA/NVDSSA), LENG[21:8] (CSL/NVDSL),
            // ADD/LENG[15:6] (VDSSA/VDSL) — SVD bit positions.
            0x00 => self.cssa = value & 0x00FF_FF00,
            0x04 => self.csl = value & 0x003F_FF00,
            0x08 => self.nvdssa = value & 0x00FF_FF00,
            0x0C => self.nvdsl = value & 0x003F_FF00,
            0x10 => self.vdssa = value & 0x0000_FFC0,
            0x14 => self.vdsl = value & 0x0000_FFC0,
            0x20 => self.cr = value & 0x7, // FPA[0] VDS[1] VDE[2]
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firewall_reset_and_field_masked_store() {
        let sys = crate::system::test_dummy_system();
        let mut f = Firewall::new("FIREWALL").unwrap();
        assert!(Firewall::new("FLASH").is_none(), "only FIREWALL claims");
        for off in [0x00u32, 0x04, 0x08, 0x0C, 0x10, 0x14, 0x20] {
            assert_eq!(f.read(&sys, off), 0, "reset 0 at {off:#x}");
        }
        // Full-ones writes land only inside the SVD fields.
        for off in [0x00u32, 0x04, 0x08, 0x0C, 0x10, 0x14, 0x20] {
            f.write(&sys, off, 0xFFFF_FFFF);
        }
        assert_eq!(f.read(&sys, 0x00), 0x00FF_FF00, "CSSA ADD[23:8]");
        assert_eq!(f.read(&sys, 0x04), 0x003F_FF00, "CSL LENG[21:8]");
        assert_eq!(f.read(&sys, 0x08), 0x00FF_FF00, "NVDSSA ADD[23:8]");
        assert_eq!(f.read(&sys, 0x0C), 0x003F_FF00, "NVDSL LENG[21:8]");
        assert_eq!(f.read(&sys, 0x10), 0x0000_FFC0, "VDSSA ADD[15:6]");
        assert_eq!(f.read(&sys, 0x14), 0x0000_FFC0, "VDSL LENG[15:6]");
        assert_eq!(f.read(&sys, 0x20), 0x7, "CR FPA|VDS|VDE");
        // A programmed window reads back verbatim.
        f.write(&sys, 0x00, 0x0800_0000 & 0x00FF_FF00 | (0x1234 << 8));
        assert_eq!(f.read(&sys, 0x00), 0x0012_3400);
        f.write(&sys, 0x20, 5); // FPA + VDE
        assert_eq!(f.read(&sys, 0x20), 5);
        assert_eq!(f.read(&sys, 0x18), 0, "reserved hole reads 0");
    }
}
