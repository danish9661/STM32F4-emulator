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
/// sequencer; they store verbatim (no modeled side effects) — except
/// the GPIO interrupt group (RM0505 §8.2.4-8.2.8), which is live:
///
/// IO_DTR@0x0C (0=edge, 1=level), IO_IBER@0x10 (0=single edge,
/// 1=both), IO_IEVR@0x14 (0=falling/low, 1=rising/high),
/// IO_IER@0x18 (enable), IO_ISCR@0x1C (status-before-mask, rc_w1).
/// PAx bits live in [15:0], PBx in [31:16]; defined pins are
/// 0-3 and 8-11 per port (RM0505 reserved bits 4-7/12-15 read 0).
/// Matching events latch IO_ISCR regardless of IO_IER; the port
/// IRQ pends (GPIOA=15, GPIOB=16) while (ISCR & IER) has a bit in
/// that half. Detection scans GPIO IDR levels on tick() and on
/// IO_* accesses (EXTI scan_lines precedent). Documented
/// simplification: RM0505 §7.3.8 requires input mode per pin —
/// the MODER gate is not enforced (IDR levels scan as-is).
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
    /// PWRC_IER/ISCR, BLERXTX_*), indexed (offset-8)/4. IO_DTR/
    /// IBER/IEVR/IER (idx 1..4) are masked to defined pins on write;
    /// IO_ISCR (idx5) is served by the dedicated `iscr` latch below.
    store: [u32; 14],
    /// IO_ISCR latched status (before mask), rc_w1 clear.
    iscr: u32,
    /// Last scanned IDR levels per port (edge detection baseline).
    last: [u16; 2],
    sampled: bool,
}

/// Defined GPIO-interrupt pins per port (RM0505 §8.2.4 tables):
/// pins 0-3 and 8-11; bits 4-7 and 12-15 are reserved.
const IO_VALID_HALF: u32 = 0x0F0F;
const IO_VALID: u32 = IO_VALID_HALF | (IO_VALID_HALF << 16);

impl Default for SystemCtrl {
    fn default() -> Self {
        Self {
            die_id: 0x0000_0120,
            jtag_id: 0x0202_8041,
            store: [0; 14],
            iscr: 0,
            last: [0; 2],
            sampled: false,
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

    fn io(&self, idx: usize) -> u32 { self.store[idx] }

    /// Level scan: latch IO_ISCR for edge/level matches (before
    /// mask), then pend the port IRQs for masked-active bits.
    fn scan(&mut self, sys: &System) {
        let mut levels = [0u16; 2];
        for port in 0..2u8 {
            levels[port as usize] = sys.p.gpio.borrow_mut().read_port(sys, port);
        }
        if !self.sampled {
            self.last = levels;
            self.sampled = true;
        }
        let (dtr, iber, ievr) = (self.io(1), self.io(2), self.io(3));
        for port in 0..2usize {
            let shift = (port * 16) as u32;
            for pin in 0..16u32 {
                let bit = 1u32 << (shift + pin);
                if IO_VALID & bit == 0 { continue; }
                let lvl = (levels[port] >> pin) & 1 != 0;
                let was = (self.last[port] >> pin) & 1 != 0;
                let ev = ievr & bit != 0;
                let set = if dtr & bit != 0 {
                    lvl == ev // level mode: active level held
                } else if lvl != was {
                    iber & bit != 0 || lvl == ev // both/single edge
                } else { false };
                if set { self.iscr |= bit; }
            }
        }
        self.last = levels;
        self.fire(sys);
    }

    fn fire(&mut self, sys: &System) {
        let active = self.iscr & self.io(4);
        if active & 0xFFFF != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(15); // GPIOA
        }
        if active >> 16 != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(16); // GPIOB
        }
    }
}

impl Peripheral for SystemCtrl {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.die_id,
            0x04 => self.jtag_id,
            0x1C => { self.scan(sys); self.iscr } // IO_ISCR live status
            0x08..=0x3C => self.store[((offset - 8) / 4) as usize],
            _ => 0,
        }
    }
    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            // IO_DTR/IBER/IEVR/IER: defined-pin masked stores, then
            // re-evaluate (level-active pins latch/pend immediately).
            0x0C | 0x10 | 0x14 | 0x18 => {
                let idx = ((offset - 8) / 4) as usize;
                self.store[idx] = value & IO_VALID;
                self.scan(sys);
            }
            0x1C => { // IO_ISCR rc_w1
                self.scan(sys);
                self.iscr &= !value;
                self.fire(sys);
            }
            0x08..=0x3C => { self.store[((offset - 8) / 4) as usize] = value; }
            _ => {} // DIE_ID/JTAG_ID are read-only identity
        }
    }
    fn tick(&mut self, sys: &System) {
        self.scan(sys);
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
