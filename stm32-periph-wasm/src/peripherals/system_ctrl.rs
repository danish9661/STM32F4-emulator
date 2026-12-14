use crate::system::System;
use super::Peripheral;

/// STM32WB0 SYSTEM_CTRL block (stm32wb05/06/07/09.svd SYSTEM_CTRL
/// @0x40000000, size 0x40) — the dielectric/radio-adjacent control
/// block the SVD names SYSCFG_TypeDef in CMSIS (DIE_ID/JTAG_ID/
/// I2C_FMP_CTRL/IO_*/PWRC_*/BLERXTX_* registers). Only the two
/// identity registers are observable firmware-visible state here:
/// DIE_ID@0x00 (REVISION[3:0]/VERSION[7:4]/PRODUCT[11:8]) and
/// JTAG_ID@0x04 — both read-only with SVD reset values. The rest are
/// interrupt/pin-function capture registers for the radio power
/// sequencer; they store verbatim (no modeled side effects).
///
/// Reset values are SVD-sourced per part: DIE_ID = 0x00000120 on all
/// four WB0 SVDs (PRODUCT=1, VERSION=2, REVISION=0 — identical, so
/// DIE_ID does not discriminate WB05/06/07/09); JTAG_ID differs by
/// subfamily (0x02028041 on WB05/WB09, 0x0201E041 on WB06/WB07 —
/// `from_svd` reseats it when SPI1 is present in the SVD).
pub struct SystemCtrl {
    die_id: u32,
    jtag_id: u32,
    /// Verbatim stores for offsets 0x08..0x40 (I2C_FMP_CTRL, IO_*,
    /// PWRC_IER/ISCR, BLERXTX_*), indexed (offset-8)/4.
    store: [u32; 14],
}

impl Default for SystemCtrl {
    fn default() -> Self {
        Self {
            die_id: 0x0000_0120,
            jtag_id: 0x0202_8041,
            store: [0; 14],
        }
    }
}

impl SystemCtrl {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "SYSTEM_CTRL" { Some(Box::new(Self::default())) } else { None }
    }

    /// JTAG_ID reseat (from_svd: WB06/WB07 carry SPI1/SPI2, whose
    /// SVD reset value is 0x0201E041; WB05/WB09 keep 0x02028041).
    pub fn set_jtag_id(&mut self, v: u32) { self.jtag_id = v; }

    /// Census probe.
    pub fn die_id(&self) -> u32 { self.die_id }
}

impl Peripheral for SystemCtrl {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.die_id,
            0x04 => self.jtag_id,
            0x08..=0x3C => self.store[((offset - 8) / 4) as usize],
            _ => 0,
        }
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x08..=0x3C => { self.store[((offset - 8) / 4) as usize] = value; }
            _ => {} // DIE_ID/JTAG_ID are read-only identity
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // WB0 SYSTEM_CTRL identity (SVD reset values) + verbatim stores.
    #[test]
    fn system_ctrl_die_and_jtag_id() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = SystemCtrl::new("SYSTEM_CTRL").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<SystemCtrl>().unwrap();
        assert_eq!(p.read(&sys, 0x00), 0x0000_0120, "DIE_ID SVD reset (all WB0 parts)");
        assert_eq!(p.read(&sys, 0x04), 0x0202_8041, "JTAG_ID WB05/WB09 reset");
        p.set_jtag_id(0x0201_E041);
        assert_eq!(p.read(&sys, 0x04), 0x0201_E041, "JTAG_ID WB06/WB07 reseat");
        // Identity regs are read-only; control stores round-trip.
        p.write(&sys, 0x00, 0xFFFF_FFFF);
        assert_eq!(p.read(&sys, 0x00), 0x0000_0120, "DIE_ID write ignored");
        p.write(&sys, 0x08, 0xABCD);
        assert_eq!(p.read(&sys, 0x08), 0xABCD, "I2C_FMP_CTRL store");
        assert!(SystemCtrl::new("SYSCFG").is_none(), "only SYSTEM_CTRL claims");
    }
}
