use crate::system::System;
use super::Peripheral;

/// FPU system registers (SVD `FPU` peripheral at 0xE000EF34: FPCCR/FPCAR/
/// FPDSCR + the M4F MVFR0-2 ID values, which the SVD omits). The S0-S31
/// file and FPSCR live in the CPU core (`cpu::regs`); this owns only the
/// memory-mapped system side. No lazy stacking in v1 (see the CPACR-gate
/// note in `cpu::thumb`): FPCCR ASPEN/LSPEN reset set like hardware, but
/// exception entry stacks the 8-word integer frame only.
pub struct Fpu {
    fpccr: u32,  // +0x0 (reset ASPEN|LSPEN)
    fpcar: u32,  // +0x4
    fpdscr: u32, // +0x8 (default FPSCR; stored only in v1)
    /// MVFR0-2 ID values (+0xC/+0x10/+0x14): per-chip constants,
    /// defaulting to the M4F set below; the M7 set is selected by
    /// `set_m7_mvfr` from the chip hint in `init_svd_chip` (the same
    /// hint thread that pins DBGMCU DEV_ID). The VMRS MVFR path in
    /// cpu/thumb.rs reads these back through MMIO so both surfaces
    /// always agree.
    mvfr0: u32, mvfr1: u32, mvfr2: u32,
    /// FPEXC.EN shadow (VMSR-writable; reset set). The effective FPU enable
    /// is CPACR-full && this bit; reads via VMRS report bit 30 accordingly
    /// and bit 31 (EX) is derived live from LSPACT by the caller.
    fpexc_en: bool,
}

/// Cortex-M4F (VFPv4-SP, 32xS + 16xD alias) ID values (M4F TRM; pinned by
/// cpu test `fpu_mvfr_and_cpacr_reset`).
pub const MVFR0: u32 = 0x1011_0021;
pub const MVFR1: u32 = 0x1100_0011;
pub const MVFR2: u32 = 0x0000_0040;

/// Cortex-M7 (FPv5-DP, no MVE) ID values. Sourced, not guessed:
/// QEMU `target/arm/tcg/cpu-v7m.c` `cortex_m7_initfn` (MIDR 0x411fc272)
/// sets mvfr0=0x10110221 (DP present), mvfr1=0x12000011,
/// mvfr2=0x00000040 — the full-MVE M7 variant differs only in MVFR1
/// (0x12100211, MVE bits), and STM32H743 has no MVE. ST markets the
/// H743 FPU as double-precision, matching the DP nibble. CMSIS
/// core_cm7.h in-tree defines only the MVFR field positions (no
/// values), hence the QEMU source.
pub const MVFR0_M7: u32 = 0x1011_0221;
pub const MVFR1_M7: u32 = 0x1200_0011;
pub const MVFR2_M7: u32 = 0x0000_0040;

impl Default for Fpu {
    fn default() -> Self {
        Self {
            fpccr: 0xC000_0000, fpcar: 0, fpdscr: 0,
            mvfr0: MVFR0, mvfr1: MVFR1, mvfr2: MVFR2,
            fpexc_en: true,
        }
    }
}

impl Fpu {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "FPU" { Some(Box::new(Self::default())) } else { None }
    }

    /// FPEXC.EN shadow for the VMRS/VMSR FPU-exception-register path.
    pub fn fpexc_en(&self) -> bool { self.fpexc_en }
    pub fn set_fpexc_en(&mut self, v: bool) { self.fpexc_en = v; }

    /// Select the Cortex-M7 (FPv5-DP) MVFR constants (chip hint from
    /// `init_svd_chip`: H743/F746-class cores). False restores M4F.
    pub fn set_m7_mvfr(&mut self, v: bool) {
        if v {
            self.mvfr0 = MVFR0_M7; self.mvfr1 = MVFR1_M7; self.mvfr2 = MVFR2_M7;
        } else {
            self.mvfr0 = MVFR0; self.mvfr1 = MVFR1; self.mvfr2 = MVFR2;
        }
    }
}

impl Peripheral for Fpu {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x0 => self.fpccr,
            0x4 => self.fpcar,
            0x8 => self.fpdscr,
            0xC => self.mvfr0,
            0x10 => self.mvfr1,
            0x14 => self.mvfr2,
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            // ASPEN|LSPEN + THREAD|USER|LSPACT only (bit 2 is reserved).
            0x0 => self.fpccr = value & 0xC000_000B,
            0x4 => self.fpcar = value & !7,
            // AHP|DN|FZ|RMode only.
            0x8 => self.fpdscr = value & 0x07C0_0000,
            // MVFR is read-only.
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Per-chip MVFR constants: default is the M4F set; set_m7_mvfr
    // (the H743/F746 chip-hint path) serves the FPv5-DP set at the
    // same MMIO seats (+0xC/+0x10/+0x14); flipping back restores M4F.
    #[test]
    fn mvfr_per_chip_readback() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Fpu::new("FPU").unwrap();
        let f = boxed.as_any_mut().downcast_mut::<Fpu>().unwrap();
        assert_eq!(f.read(&sys, 0xC), MVFR0, "default MVFR0 is M4F");
        assert_eq!(f.read(&sys, 0x10), MVFR1, "default MVFR1 is M4F");
        assert_eq!(f.read(&sys, 0x14), MVFR2, "default MVFR2 is M4F");
        f.set_m7_mvfr(true);
        assert_eq!(f.read(&sys, 0xC), 0x1011_0221, "M7 MVFR0 (DP present)");
        assert_eq!(f.read(&sys, 0x10), 0x1200_0011, "M7 MVFR1");
        assert_eq!(f.read(&sys, 0x14), 0x0000_0040, "M7 MVFR2");
        f.set_m7_mvfr(false);
        assert_eq!(f.read(&sys, 0xC), MVFR0, "M4F restored");
    }
}
