use crate::system::System;
use super::Peripheral;

// STM32 RAMCFG (U5/H5/L5 + N6 internal-SRAM configuration controller),
// claimed by exact SVD name "RAMCFG" (U575 @0x40026000 IRQ5; N657
// @0x42023000, no IRQ in SVD — RM0486 §10.5 maps only BKPSRAM ECC errors
// to the global RAMCFG interrupt, and no ECC error source is modelled).
//
// Law (all in-tree, per repo discipline):
//  - Per-memory blocks: U5/H5 stride 0x40 (M1..M6), N6 stride 0x80
//    (AXISRAM1..6, AHBSRAM1/2, VENCRAM, BKPSRAM, FLEXRAM) — but every
//    relative register offset is < 0x40 and identical (CR+0x00, IER+0x04,
//    ISR+0x08, SEAR+0x0C, DEAR+0x10, ICR+0x14, WPR1+0x18, WPR2+0x1C,
//    ECCKEYR+0x24, ERKEYR+0x28), so rules key on offset & 0x3F with
//    block = offset >> 6 (works for both strides).
//  - MxCR.ECCE: "When set, it can be cleared by software only after
//    writing the unlock sequence in RAMCFG_MxECCKEYR" (U575/H563 SVD
//    field texts; RM0486 §10.6.11 for BKPSRAM). Setting is free.
//  - MxCR.SRAMER: "can be set by software only after writing the unlock
//    sequence in ERASEKEY of RAMCFG_MxERKEYR; setting this bit starts
//    the SRAM erase; automatically cleared by hardware at the end"
//    (RM0486 §10.6.1/§10.6.4 verbatim; same SVD texts on U5/H5).
//    Modelled as a busy window: SRAMBUSY (ISR bit8) and SRAMER read 1
//    during it (HAL_RAMCFG_Erase in stm32n6xx_hal_ramcfg.c polls
//    SRAMBUSY==0 after writing keys CA/53 then CR|=SRAMER).
//  - Key registers: write 0xAE then 0x75 (ECCKEYR) / 0xCA then 0x53
//    (ERKEYR), low byte; "writing a wrong key reactivates the write
//    protection" (SVD texts; RM0486 §10.6.3/§10.6.17). Write-only:
//    reads return 0 (N6 SVD access=write-only; 'w' bits RM0486 §10.6).
//  - MxWPR1/2 (U5/H5 SRAM2): "set by software and cleared only by a
//    global RAMCFG reset" (SVD) — sticky-OR.
//  - MxIER.ECCNMI (U5/H5): "set by software and cleared only by a
//    global RAMCFG reset" (SVD) — sticky bit3.
//  - MxICR: write-1 clears SEDC/DED in MxISR. Read: U5/H5 SVD
//    "Reading this flag returns the SEDC value"; N6 BKPSRAMICR is
//    write-only (RM0486 §10.6.16 'ww') — variant flag from SVD content.
//  - N6 resets: RM0486 §10.6.4 AXISRAM2CR=0, AXISRAM3-6CR=0x00100000
//    (SRAMSD shutdown; §10.4 "AXISRAM3 to AXISRAM6 are in power-down
//    mode" after reset). The N657 SVD resetValue (all zero) conflicts
//    with the RM — the RM wins (see .pw-scratch/lawloop/LAW.md).
//    U5/H5/U5-class resets are all-zero in their SVDs (verified).
//
// Documented stores (not implemented, no invented law):
//  - SRAM erase does not clear guest RAM contents (the peripheral does
//    not own the SRAM banks); only the busy/SRAMER signalling above.
//  - ECCE/SRAMSD are stored bits only: ECC error detection/latching
//    (SEDC/DED/SEAR/DEAR, ALE) has no error source, and N6 AXISRAM
//    shutdown (RM0486 §10.4: reads return 0, writes ignored) is not
//    applied to the memory path.
//  - Key-unlock persistence: an unlock stays valid until a wrong key
//    reactivates protection (RM does not state consumption on use;
//    HAL writes the sequence before every gated access).
pub struct Ramcfg {
    regs: [u32; 0x600 / 4],
    n6: bool,
    ecc_key_state: [u8; 24],   // 0 locked, 1 = first key seen, 2 unlocked
    erase_key_state: [u8; 24],
    busy_until: [u64; 24],     // per-block SRAMBUSY window end (instructions)
}

const ERASE_BUSY_INSTS: u64 = 1_000;

impl Default for Ramcfg {
    fn default() -> Self {
        Self {
            regs: [0; 0x600 / 4],
            n6: false,
            ecc_key_state: [0; 24],
            erase_key_state: [0; 24],
            busy_until: [0; 24],
        }
    }
}

fn key_step(state: u8, v: u32, k1: u8, k2: u8) -> u8 {
    let b = (v & 0xFF) as u8;
    if b == k2 && state == 1 {
        2
    } else if b == k1 {
        1
    } else {
        0 // wrong key reactivates protection (SVD texts)
    }
}

impl Ramcfg {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name != "RAMCFG" {
            return None;
        }
        Some(Box::new(Self::default()))
    }

    /// N6 variant (SVD-content based, mod.rs): AXISRAM3-6CR reset with
    /// SRAMSD=1 per RM0486 §10.6.4, and MxICR reads back 0 (write-only).
    pub fn set_n6(&mut self) {
        self.n6 = true;
        for off in [0x100u32, 0x180, 0x200, 0x280] {
            self.regs[(off / 4) as usize] = 0x0010_0000;
        }
    }

    fn busy(&self, blk: usize) -> bool {
        self.busy_until[blk] != 0
            && crate::system::instruction_count() < self.busy_until[blk]
    }

    fn read_reg(&self, offset: u32) -> u32 {
        let idx = (offset / 4) as usize;
        if idx >= self.regs.len() {
            return 0;
        }
        let blk = ((offset >> 6) & 0xFF) as usize;
        match offset & 0x3F {
            0x24 | 0x28 => 0, // ECCKEYR / ERKEYR write-only
            0x08 => {
                // ISR: SRAMBUSY composed live; SEDC/DED stored (never set).
                let mut v = self.regs[idx] & !0x100;
                if self.busy(blk) {
                    v |= 0x100;
                }
                v
            }
            0x00 => {
                // CR: SRAMER composed live (stored clear).
                let mut v = self.regs[idx] & !0x100;
                if self.busy(blk) {
                    v |= 0x100;
                }
                v
            }
            0x14 => {
                // ICR: N6 write-only; U5/H5 read returns ISR SEDC/DED.
                if self.n6 {
                    0
                } else {
                    self.regs[idx - 0x14 / 4 + 0x08 / 4] & 0x3
                }
            }
            _ => self.regs[idx],
        }
    }

    fn write_reg(&mut self, offset: u32, value: u32) {
        let idx = (offset / 4) as usize;
        if idx >= self.regs.len() {
            return;
        }
        let blk = ((offset >> 6) & 0xFF) as usize;
        if blk >= self.busy_until.len() {
            return;
        }
        match offset & 0x3F {
            0x24 => self.ecc_key_state[blk] = key_step(self.ecc_key_state[blk], value, 0xAE, 0x75),
            0x28 => self.erase_key_state[blk] = key_step(self.erase_key_state[blk], value, 0xCA, 0x53),
            0x08 | 0x0C | 0x10 => {} // ISR/SEAR/DEAR read-only hardware regs
            0x14 => {
                // ICR: write-1 clears SEDC/DED in the paired ISR.
                let isr = idx - 0x14 / 4 + 0x08 / 4;
                self.regs[isr] &= !value;
            }
            0x18 | 0x1C => self.regs[idx] |= value, // WPR1/2 sticky-set
            0x04 => {
                // IER: ECCNMI (bit3) sticky-set until global reset.
                self.regs[idx] = value | (self.regs[idx] & 0x8);
            }
            0x00 => {
                let old = self.regs[idx];
                let mut v = value;
                // ECCE clear gated by the ECC key sequence.
                if old & 1 == 1 && v & 1 == 0 && self.ecc_key_state[blk] != 2 {
                    v |= 1;
                }
                // SRAMER: gated by the erase key sequence; not stored
                // (reads compose it from the busy window).
                let erase = v & 0x100 != 0 && self.erase_key_state[blk] == 2;
                v &= !0x100;
                self.regs[idx] = v;
                if erase {
                    self.busy_until[blk] =
                        crate::system::instruction_count().wrapping_add(ERASE_BUSY_INSTS);
                }
            }
            _ => self.regs[idx] = value,
        }
    }
}

impl Peripheral for Ramcfg {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        self.read_reg(offset)
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        self.write_reg(offset, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn ramcfg_claims_exact_name_only() {
        assert!(Ramcfg::new("RAMCFG").is_some());
        assert!(Ramcfg::new("SEC_RAMCFG").is_none(), "SEC_* alias mirrors via sec_window");
        assert!(Ramcfg::new("RAMCFG1").is_none());
        assert!(Ramcfg::new("FLASH").is_none());
    }

    #[test]
    fn ramcfg_ecc_key_sequence_and_wrong_key_relock() {
        let sys = crate::system::test_dummy_system();
        let mut r = Ramcfg::new("RAMCFG").unwrap();
        r.write(&sys, 0x40, 1); // M2CR.ECCE set (free)
        assert_eq!(r.read(&sys, 0x40) & 1, 1);
        r.write(&sys, 0x40, 0); // clear without keys: ignored
        assert_eq!(r.read(&sys, 0x40) & 1, 1, "ECCE clear gated");
        r.write(&sys, 0x64, 0xAE); // ECCKEYR key1
        r.write(&sys, 0x64, 0x00); // wrong key reactivates protection
        r.write(&sys, 0x40, 0);
        assert_eq!(r.read(&sys, 0x40) & 1, 1, "wrong key relocks");
        r.write(&sys, 0x64, 0xAE);
        r.write(&sys, 0x64, 0x75);
        r.write(&sys, 0x40, 0);
        assert_eq!(r.read(&sys, 0x40) & 1, 0, "AE/75 unlocks ECCE clear");
    }

    #[test]
    fn ramcfg_erase_gate_busy_window() {
        let sys = crate::system::test_dummy_system();
        let mut r = Ramcfg::new("RAMCFG").unwrap();
        r.write(&sys, 0x00, 0x100); // SRAMER without keys
        assert_eq!(r.read(&sys, 0x00) & 0x100, 0, "SRAMER masked when locked");
        assert_eq!(r.read(&sys, 0x08) & 0x100, 0, "no erase running");
        r.write(&sys, 0x28, 0xCA);
        r.write(&sys, 0x28, 0x53);
        r.write(&sys, 0x00, 0x100);
        assert_eq!(r.read(&sys, 0x08) & 0x100, 0x100, "SRAMBUSY during erase");
        assert_eq!(r.read(&sys, 0x00) & 0x100, 0x100, "SRAMER reads 1 during erase");
        crate::system::INSTRUCTION_COUNT.fetch_add(2_000, Ordering::Relaxed);
        assert_eq!(r.read(&sys, 0x08) & 0x100, 0, "SRAMBUSY clears");
        assert_eq!(r.read(&sys, 0x00) & 0x100, 0, "SRAMER self-clears");
    }

    #[test]
    fn ramcfg_sticky_wpr_and_eccnmi_icr() {
        let sys = crate::system::test_dummy_system();
        let mut r = Ramcfg::new("RAMCFG").unwrap();
        r.write(&sys, 0x58, 0xF0F0_F0F0); // M2WPR1
        r.write(&sys, 0x58, 0x0F0F_0F0F);
        assert_eq!(r.read(&sys, 0x58), 0xFFFF_FFFF, "WPR sticky-OR");
        r.write(&sys, 0x44, 0x8); // M2IER.ECCNMI
        r.write(&sys, 0x44, 0x3); // clear attempt (SEIE/DEIE)
        assert_eq!(r.read(&sys, 0x44), 0xB, "ECCNMI sticky, SEIE/DEIE updated");
        // ICR: preset ISR SEDC/DED directly (no error source in model).
        let m = r.as_any_mut().downcast_mut::<Ramcfg>().unwrap();
        m.regs[0x48 / 4] = 0x3;
        assert_eq!(m.read(&sys, 0x54), 0x3, "U5-style ICR read returns ISR flags");
        m.write(&sys, 0x54, 0x1);
        assert_eq!(m.read(&sys, 0x48), 0x2, "ICR write-1 clears SEDC only");
        // N6 variant: ICR read is write-only 0.
        let mut n = Ramcfg::new("RAMCFG").unwrap();
        n.as_any_mut().downcast_mut::<Ramcfg>().unwrap().set_n6();
        n.write(&sys, 0x494, 0x3); // BKPSRAMICR
        assert_eq!(n.read(&sys, 0x494), 0, "N6 ICR write-only");
    }

    #[test]
    fn ramcfg_maps_claim_and_n6_resets() {
        let sys = crate::system::test_dummy_system();
        let mk = |svd: &'static str| {
            super::super::Peripherals::from_svd(
                svd, crate::system::dummy_gpio(),
                &crate::ext_devices::ExtDevices::default())
        };
        // U575: RAMCFG @0x40026000 storage + key gate through the slot.
        let mut p = mk(include_str!("../../../site/vendor/stm32u575.svd"));
        p.write(&sys, 0x4002_6040, 4, 0x0001_0001);
        assert_eq!(p.read(&sys, 0x4002_6040, 4), 0x0001_0001, "U575 M2CR store");
        assert!(p.peripherals.iter().any(|s| s.start == 0x4002_6000), "U575 RAMCFG claims");
        // H563: RAMCFG @0x40026000 likewise.
        let mut p = mk(include_str!("../../../site/vendor/stm32h563.svd"));
        p.write(&sys, 0x4002_6058, 4, 0x1234_5678);
        assert_eq!(p.read(&sys, 0x4002_6058, 4), 0x1234_5678, "H563 M2WPR1 store");
        // N657: @0x42023000, RM0486 §10.6.4 SRAMSD resets (set by wiring).
        let p = mk(include_str!("../../../site/vendor/stm32n657.svd"));
        assert_eq!(p.read(&sys, 0x4202_3080, 4), 0, "AXISRAM2CR reset 0 (RM0486)");
        assert_eq!(p.read(&sys, 0x4202_3100, 4), 0x0010_0000, "AXISRAM3CR SRAMSD reset (RM0486 §10.6.4)");
        assert!(p.peripherals.iter().any(|s| s.start == 0x4202_3000), "N657 RAMCFG claims");
    }
}
