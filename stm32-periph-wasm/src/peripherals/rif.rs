use crate::system::System;
use super::Peripheral;

// STM32N6 Resource Isolation Framework register blocks, claimed by
// exact SVD name (stm32n657.svd): RIFSC @0x44024000, IAC @0x44025000,
// RISAF @0x44026000 (the SVD enumerates only RISAF1; CMSIS
// RISAF2..23 bases have no SVD seat on this map and stay benign-0 —
// see .pw-scratch/lawloop/LAW.md). _S secure aliases mirror via the
// sec_window dispatch like GTZC's SEC_* blocks.
//
// Law (RM0486, docs.dirba.io mirror; SVD field texts agree unless noted):
//  - RIFSC (RM0486 §6): RISC_CR.GLOCK (bit0) locks all RISC registers
//    until reset, secure-privileged writes only; once set it cannot be
//    reset until global RIFSC reset (§6.4.1).
//    RISC_RCFGLOCKRx.RLOCKi sticky-set ("once set, cannot be cleared
//    until reset") and freezes the paired SECi/PRIVi bits per-bit
//    (§6.4.4). SECCFGRx: non-secure or unprivileged writes ignored
//    (whole-register gate, §6.4.2). PRIVCFGRx: unprivileged writes
//    ignored; a PRIVi bit whose SECi=1 "can only be written by a
//    secure privileged application" (§6.4.3 note) — per-bit gate.
//    RIMC_CR.GLOCK locks all RIMC registers, cleared only by power-on
//    reset (§6.3.4/§6.4.5); RIMC_CR writes are also ignored while
//    RISC_CR.GLOCK is set (§6.4.5 header). RIMC_ATTRx.MCID cannot be
//    written 0x7 (write of that field ignored, §6.4.6). PPSRx are
//    read-only status with SVD reset values (§6.4.7-12; PPSR4/5 SVD
//    values differ from the RM0486 Rev4 table — SVD followed, LAW.md).
//  - RISAF (RM0486 §7): CR.GLOCK — "lock the RISAF configuration until
//    the next reset" by setting GLOCK in RISAF_CR (§7.4.6-class text
//    via HAL_RIF_RISAF_Lock note, stm32n6xx_hal_rif.c: "Once set, the
//    overall configuration of RISAF cannot be modified"). IASR is
//    read-only status, IACR write-1 clears CAEF/IAEF (SVD access
//    attrs), IAESR/IADDR read-only detail regs (no setter: illegal-
//    access events are not generated — enforcement store below).
//    Region/subregion ENDR reset 0xFFF (SVD resetValue, all 15x3).
//    Subregion RLOCK (ACFGR/BCFGR bit1, SVD "resource lock"; HAL
//    RISAF_SubRegionConfig_t.Lock): its freeze scope is NOT pinned by
//    any retrieved RM text — stored verbatim only (LAW.md residual).
//  - IAC (RM0486 §8): IERx secure-privileged storage (§8.6.1), ISRx
//    read-only flags (§8.6.2), ICRx secure-privileged write-1-to-clear
//    (§8.6.3), IISRx read-only input status with SVD/RM resets
//    (§8.6.4). IRQ13 never pends: no illegal-access source is modelled.
//
// Documented store — access enforcement NOT applied: the grant
// predicates are pinned (RIFSC §6.3.2: SECi=1 blocks non-secure RISUP
// accesses, PRIVi=1 blocks unprivileged; RISAF region/CID rules
// §7.4.4-5; RIMU master attribution §6.3.4 incl. secure guard), but
// enforcement needs a mem-path hook over 192 RISUP indexes + RISAF
// slave windows + DMA-master CID attribution — the same class of
// missing outcome law as GTZC (§140 in AGENTS.md: denied-transaction
// outcome per class). Attribution in this emulator stays SAU/IDAU
// (core). Exact residuals are itemised in .pw-scratch/lawloop/LAW.md.
pub struct Rifsc {
    regs: [u32; 0x1000 / 4],
}

impl Default for Rifsc {
    fn default() -> Self {
        let mut r = Self { regs: [0; 0x1000 / 4] };
        // SVD resetValues (stm32n657.svd): RIMC_CR + PPSR0..5.
        r.regs[0xC00 / 4] = 0x0000_0710;
        let ppsr = [0xFFFF_FF7F, 0x77FF_FFFF, 0xF7DF_F03B,
                    0x0000_05FF, 0x3A0E_382E, 0x3DDE_EF7F];
        for (i, v) in ppsr.iter().enumerate() {
            r.regs[0xFB0 / 4 + i] = *v;
        }
        r
    }
}

impl Rifsc {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name != "RIFSC" {
            return None;
        }
        Some(Box::new(Self::default()))
    }

    fn risc_glock(&self) -> bool { self.regs[0] & 1 == 1 }
    fn rimc_glock(&self) -> bool { self.regs[0xC00 / 4] & 1 == 1 }

    fn read_reg(&self, offset: u32) -> u32 {
        let idx = (offset / 4) as usize;
        self.regs.get(idx).copied().unwrap_or(0)
    }

    fn write_reg(&mut self, offset: u32, v: u32) {
        let idx = (offset / 4) as usize;
        if idx >= self.regs.len() {
            return;
        }
        let secure = crate::system::current_secure();
        let priv_ = crate::system::current_privileged();
        match offset {
            0xFB0..=0xFC4 => return, // PPSR0..5 read-only
            0x0000 => {
                // RISC_CR: secure-privileged only, frozen by its GLOCK.
                if self.risc_glock() || !secure || !priv_ {
                    return;
                }
                self.regs[idx] = v;
            }
            0x0010..=0x0024 => {
                // SECCFGR0..5: whole-write gate (NS or unpriv ignored),
                // per-bit RLOCK freeze.
                if self.risc_glock() || !secure || !priv_ {
                    return;
                }
                let x = ((offset - 0x10) / 4) as usize;
                let lock = self.regs[0x50 / 4 + x];
                self.regs[idx] = (v & !lock) | (self.regs[idx] & lock);
            }
            0x0030..=0x0044 => {
                // PRIVCFGR0..5: unprivileged writes ignored; bits with
                // SECi=1 writable only by secure-privileged (RM note);
                // per-bit RLOCK freeze.
                if self.risc_glock() || !priv_ {
                    return;
                }
                let x = ((offset - 0x30) / 4) as usize;
                let lock = self.regs[0x50 / 4 + x];
                let sec = self.regs[0x10 / 4 + x];
                let mut nv = v;
                if !secure {
                    nv = (nv & !sec) | (self.regs[idx] & sec);
                }
                self.regs[idx] = (nv & !lock) | (self.regs[idx] & lock);
            }
            0x0050..=0x0064 => {
                // RCFGLOCKR0..5: secure-privileged, sticky-set.
                if self.risc_glock() || !secure || !priv_ {
                    return;
                }
                self.regs[idx] |= v;
            }
            0x0C00 => {
                // RIMC_CR: frozen by either GLOCK; secure-privileged only.
                if self.rimc_glock() || self.risc_glock() || !secure || !priv_ {
                    return;
                }
                self.regs[idx] = v;
            }
            0x0C10..=0x0C40 => {
                // RIMC_ATTR0..12: frozen by RIMC GLOCK; MCID=7 ignored.
                if self.rimc_glock() || !secure || !priv_ {
                    return;
                }
                let mut nv = v;
                if (v >> 4) & 0x7 == 0x7 {
                    nv = (nv & !(0x7 << 4)) | (self.regs[idx] & (0x7 << 4));
                }
                self.regs[idx] = nv;
            }
            _ => self.regs[idx] = v,
        }
    }
}

impl Peripheral for Rifsc {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 { self.read_reg(offset) }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) { self.write_reg(offset, value) }
}

pub struct Risaf {
    regs: [u32; 0x400 / 4],
}

impl Default for Risaf {
    fn default() -> Self {
        let mut r = Self { regs: [0; 0x400 / 4] };
        // SVD resetValue 0xFFF on every ENDR/AENDR/BENDR (15 regions).
        for i in 0..15u32 {
            let base = 0x40 + i * 0x40;
            r.regs[((base + 0x08) / 4) as usize] = 0xFFF;  // ENDR
            r.regs[((base + 0x18) / 4) as usize] = 0xFFF;  // AENDR
            r.regs[((base + 0x28) / 4) as usize] = 0xFFF;  // BENDR
        }
        r
    }
}

impl Risaf {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name != "RISAF" {
            return None;
        }
        Some(Box::new(Self::default()))
    }

    fn glock(&self) -> bool { self.regs[0] & 1 == 1 }

    fn read_reg(&self, offset: u32) -> u32 {
        if offset == 0x0C {
            return 0; // IACR write-only (SVD access)
        }
        let idx = (offset / 4) as usize;
        self.regs.get(idx).copied().unwrap_or(0)
    }

    fn write_reg(&mut self, offset: u32, v: u32) {
        let idx = (offset / 4) as usize;
        if idx >= self.regs.len() {
            return;
        }
        match offset {
            0x0000 => {
                if self.glock() {
                    return;
                }
                self.regs[idx] = v;
            }
            0x0008 | 0x0020 | 0x0024 => return, // IASR/IAESR/IADDR read-only
            0x000C => self.regs[0x08 / 4] &= !v, // IACR w1c on IASR
            0x0040..=0x03FF => {
                if self.glock() {
                    return;
                }
                self.regs[idx] = v;
            }
            _ => self.regs[idx] = v,
        }
    }
}

impl Peripheral for Risaf {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 { self.read_reg(offset) }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) { self.write_reg(offset, value) }
}

pub struct Iac {
    regs: [u32; 0x388 / 4],
}

impl Default for Iac {
    fn default() -> Self {
        let mut r = Self { regs: [0; 0x388 / 4] };
        // IISR0..5 resets (SVD resetValue; RM0486 §8.6.4 table agrees).
        let (offs, vals) = (
            [0x36Cu32, 0x370, 0x374, 0x378, 0x37C, 0x384],
            [0xFFFF_FF7F, 0x77FF_FFFF, 0x77DF_F03B, 0x0000_05FF, 0x7BEF_FFEF, 0x0000_0000],
        );
        for (o, v) in offs.iter().zip(vals.iter()) {
            r.regs[(o / 4) as usize] = *v;
        }
        r
    }
}

impl Iac {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name != "IAC" {
            return None;
        }
        Some(Box::new(Self::default()))
    }

    fn read_reg(&self, offset: u32) -> u32 {
        if (0x100..0x118).contains(&offset) {
            return 0; // ICR0..5 write-only (SVD access; RM0486 §8.6.3 'w')
        }
        let idx = (offset / 4) as usize;
        self.regs.get(idx).copied().unwrap_or(0)
    }

    fn write_reg(&mut self, offset: u32, v: u32) {
        let idx = (offset / 4) as usize;
        if idx >= self.regs.len() {
            return;
        }
        let sp = crate::system::current_secure() && crate::system::current_privileged();
        match offset {
            0x000..=0x014 => {
                // IER0..5: secure-privileged storage (RM0486 §8.6.1).
                if sp {
                    self.regs[idx] = v;
                }
            }
            0x080..=0x094 => return, // ISR0..5 read-only status
            0x100..=0x114 => {
                // ICR0..5: secure-privileged write-1-to-clear (§8.6.3).
                if sp {
                    let isr = 0x80 / 4 + (idx - 0x100 / 4);
                    self.regs[isr] &= !v;
                }
            }
            0x36C..=0x388 => return, // IISR0..5 read-only input status
            _ => self.regs[idx] = v,
        }
    }
}

impl Peripheral for Iac {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 { self.read_reg(offset) }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) { self.write_reg(offset, value) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sp_ctx() {
        crate::system::set_cpu_context(true, false);
        crate::system::set_current_secure(true);
    }

    #[test]
    fn rif_claims_exact_names_only() {
        assert!(Rifsc::new("RIFSC").is_some());
        assert!(Risaf::new("RISAF").is_some());
        assert!(Iac::new("IAC").is_some());
        assert!(Rifsc::new("RIFSC_S").is_none(), "_S aliases mirror via sec_window");
        assert!(Risaf::new("RISAF1").is_none(), "no SVD seat for RISAF1 spelling on this map");
        assert!(Iac::new("GTZC1_TZSC").is_none());
    }

    #[test]
    fn rifsc_resets_locks_and_gates() {
        sp_ctx();
        let sys = crate::system::test_dummy_system();
        let mut r = Rifsc::new("RIFSC").unwrap();
        assert_eq!(r.read(&sys, 0xFB0), 0xFFFF_FF7F, "PPSR0 SVD reset");
        assert_eq!(r.read(&sys, 0xFC0), 0x3A0E_382E, "PPSR4 SVD reset (RM table differs — LAW.md)");
        assert_eq!(r.read(&sys, 0xC00), 0x710, "RIMC_CR reset (RM0486 §6.4.5)");
        r.write(&sys, 0xFB0, 0);
        assert_eq!(r.read(&sys, 0xFB0), 0xFFFF_FF7F, "PPSR read-only");
        // SECCFGR0 + RLOCK0 freeze (RM0486 §6.4.4).
        r.write(&sys, 0x10, 0x5);
        r.write(&sys, 0x50, 0x1);
        r.write(&sys, 0x50, 0);
        assert_eq!(r.read(&sys, 0x50), 0x1, "RLOCK sticky");
        r.write(&sys, 0x10, 0xA);
        assert_eq!(r.read(&sys, 0x10), 0xB, "RLOCK0 freezes SEC0 bit");
        // PRIVCFGR0 NS gate on SEC-set bits (§6.4.3 note): SEC0=1, SEC2 now (0xB bit2=0)... use bit0.
        crate::system::set_current_secure(false);
        r.write(&sys, 0x30, 0x2); // PRIV1 (SEC1=1 in 0xB): NS write bit1 ignored? SEC1=1 yes
        let priv_ns = r.read(&sys, 0x30);
        crate::system::set_current_secure(true);
        assert_eq!(priv_ns & 0x2, 0, "NS PRIV write ignored where SEC=1");
        // Whole-register SECCFGR gate for unprivileged writes (§6.4.2).
        crate::system::set_cpu_context(false, false);
        r.write(&sys, 0x10, 0xFFFF_FFFF);
        let sec_unpriv = r.read(&sys, 0x10);
        sp_ctx();
        assert_eq!(sec_unpriv, 0xB, "unpriv SECCFGR write ignored");
        // GLOCK freezes RISC (§6.4.1).
        r.write(&sys, 0x00, 0x1);
        r.write(&sys, 0x10, 0);
        assert_eq!(r.read(&sys, 0x10), 0xB, "GLOCK freezes SECCFGR0");
        r.write(&sys, 0x00, 0);
        assert_eq!(r.read(&sys, 0x00) & 1, 1, "GLOCK sticky");
    }

    #[test]
    fn rifsc_rimc_mcid7_and_glock() {
        sp_ctx();
        let sys = crate::system::test_dummy_system();
        let mut r = Rifsc::new("RIFSC").unwrap();
        r.write(&sys, 0xC10, (7 << 4) | 0x100 | 0x200);
        assert_eq!(r.read(&sys, 0xC10), 0x300, "MCID=7 field write ignored, MSEC/MPRIV stored");
        r.write(&sys, 0xC10, (1 << 4) | 0x100);
        assert_eq!(r.read(&sys, 0xC10), 0x110, "MCID=1 stored");
        r.write(&sys, 0xC00, 0x711); // RIMC_CR.GLOCK + DAPCID=7
        r.write(&sys, 0xC10, 0x220);
        assert_eq!(r.read(&sys, 0xC10), 0x110, "RIMC GLOCK freezes ATTR (RM §6.3.4)");
        r.write(&sys, 0xC00, 0x710);
        assert_eq!(r.read(&sys, 0xC00), 0x711, "RIMC GLOCK sticky");
    }

    #[test]
    fn risaf_resets_glock_and_iacr() {
        sp_ctx();
        let sys = crate::system::test_dummy_system();
        let mut r = Risaf::new("RISAF").unwrap();
        assert_eq!(r.read(&sys, 0x48), 0xFFF, "REG1_ENDR reset");
        assert_eq!(r.read(&sys, 0x3E8), 0xFFF, "REG15_BENDR reset");
        r.write(&sys, 0x40, 0x1);
        assert_eq!(r.read(&sys, 0x40), 0x1, "REG1_CFGR store");
        r.write(&sys, 0x08, 0x3); // IASR write attempt
        assert_eq!(r.read(&sys, 0x08), 0, "IASR read-only");
        let m = r.as_any_mut().downcast_mut::<Risaf>().unwrap();
        m.regs[0x08 / 4] = 0x3; // preset CAEF|IAEF (no event source in model)
        m.write(&sys, 0x0C, 0x1); // IACR.CAEF
        assert_eq!(m.read(&sys, 0x08), 0x2, "IACR w1c clears CAEF");
        assert_eq!(m.read(&sys, 0x0C), 0, "IACR write-only read 0");
        m.write(&sys, 0x00, 0x1); // CR.GLOCK
        m.write(&sys, 0x40, 0);
        assert_eq!(m.read(&sys, 0x40), 0x1, "GLOCK freezes region config");
        m.write(&sys, 0x00, 0);
        assert_eq!(m.read(&sys, 0x00), 0x1, "GLOCK sticky until reset");
    }

    #[test]
    fn iac_resets_ier_isr_icr() {
        sp_ctx();
        let sys = crate::system::test_dummy_system();
        let mut r = Iac::new("IAC").unwrap();
        assert_eq!(r.read(&sys, 0x36C), 0xFFFF_FF7F, "IISR0 reset");
        assert_eq!(r.read(&sys, 0x384), 0, "IISR5 reset");
        r.write(&sys, 0x00, 0xDEAD_BEEF);
        assert_eq!(r.read(&sys, 0x00), 0xDEAD_BEEF, "IER0 store (secure-privileged)");
        r.write(&sys, 0x80, 0xFFFF_FFFF);
        assert_eq!(r.read(&sys, 0x80), 0, "ISR0 read-only");
        let m = r.as_any_mut().downcast_mut::<Iac>().unwrap();
        m.regs[0x80 / 4] = 0x5; // preset IAF0/IAF2
        m.write(&sys, 0x100, 0x1); // ICR0.IAF0
        assert_eq!(m.read(&sys, 0x80), 0x4, "ICR w1c clears IAF0");
        assert_eq!(m.read(&sys, 0x100), 0, "ICR write-only read 0");
        crate::system::set_current_secure(false);
        m.write(&sys, 0x00, 0);
        let ier_ns = m.read(&sys, 0x00);
        crate::system::set_current_secure(true);
        assert_eq!(ier_ns, 0xDEAD_BEEF, "non-secure IER write ignored (RM §8.6.1)");
    }

    #[test]
    fn n657_map_claims_rif_blocks() {
        sp_ctx();
        let sys = crate::system::test_dummy_system();
        let mut p = super::super::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32n657.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default());
        assert!(p.peripherals.iter().any(|s| s.start == 0x4402_4000), "RIFSC claims");
        assert!(p.peripherals.iter().any(|s| s.start == 0x4402_5000), "IAC claims");
        assert!(p.peripherals.iter().any(|s| s.start == 0x4402_6000), "RISAF claims");
        assert_eq!(p.read(&sys, 0x4402_4FB0, 4), 0xFFFF_FF7F, "PPSR0 via slot");
        assert_eq!(p.read(&sys, 0x4402_6048, 4), 0xFFF, "RISAF ENDR via slot");
        assert_eq!(p.read(&sys, 0x4402_536C, 4), 0xFFFF_FF7F, "IISR0 via slot");
    }
}
