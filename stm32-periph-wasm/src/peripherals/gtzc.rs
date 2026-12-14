use crate::system::System;
use super::Peripheral;

// STM32 GTZC (U5/H5/L5 TrustZone security configuration controller) +
// ICACHE/DCACHE register blocks, claimed by exact SVD name:
//   GTZC*_TZSC   — watermark/privilege configuration (TZSC_CR,
//                  SECCFGR/PRIVCFGR, MPCWMx[AB]CFGR/R)
//   GTZC*_TZIC   — interrupt configuration (IER/SR/FCR 1..4)
//   GTZC*_MPCBBx — SRAM block security/privilege config (CR with the
//                  GLOCK bit, CFGLOCKRx, SECCFGR[52], PRIVCFGR[52])
//   ICACHE/DCACHE — cache control/status/monitor registers
//
// Law (in-tree sources: TF-M/Cube HAL stm32u5xx_hal_gtzc, CMSIS
// stm32u585xx.h, SVD stm32u585.svd + stm32h563.svd field texts;
// see .pw-scratch/gtzc_enf/LAW.md):
//  - MPCBB SECCFGR/PRIVCFGR reset 0xFFFFFFFF (SVD resetValue).
//  - MPCBB CFGLOCKR1/2 SPLCKx freezes super-block x SEC/PRIV writes,
//    sticky until reset. CR.GLOCK freezes the CR only (HAL Lock note
//    + SVD CR desc) — NOT SEC/PRIV (the §112 freeze was wrong).
//  - MPCBB per-bit config-write gates: unprivileged SEC write ignored
//    where PRIVy=1; non-secure PRIV write ignored where SECy=1
//    (H563 SVD field descs).
//  - TZSC CR.LCK freezes SECCFGR/PRIVCFGR; MPCWM SRLOCK freezes that
//    sub-region's CFGR/R writes (SVD enums).
//  - TZIC SR is read-only status, FCR is write-1-to-clear (SVD access
//    attrs + HAL handler FCR mask writes).
// Documented store — access enforcement NOT applied: the grant
// predicate is pinned (SEC/PRIV per block/sub-region/peripheral),
// but no in-tree source states the denied-transaction outcome
// (complete-with-TZIC-flag vs bus error vs fault) per class, nor
// the TZIC IRQ8 pend law, TZSC per-bit config-write gates, MPCWM
// SRLOCK scope, or INVSECSTATE/RCC interaction. Exact missing RM
// items are listed in LAW.md; no gate is invented. Attribution on
// these chips is modeled at the core (SAU/IDAU in mem.rs, S3/S4).
// The SEC_* alias blocks claim no slots of their own; the dispatch
// mirrors the SEC window onto the NS instance
// (Peripherals::sec_window), so TF-M's SEC_GTZC writes land here.
pub struct Gtzc {
    regs: [u32; 256], // 1 KiB span; MPCBB's last register is at +0x2CC
    glock: bool,      // MPCBB CR.GLOCK latch (offset 0x00, bit 0)
    tzsc_lock: bool,  // TZSC CR.LCK latch (offset 0x00, bit 0)
    kind: u8,         // 0 = MPCBB, 1 = cache, 2 = TZSC, 3 = TZIC
    /// ICACHE/DCACHE blocks (kind 1 subset): CR.CACHEINV (bit1) write
    /// starts a busy window; SR.BUSYF (bit0) reads 1 during it and
    /// SR.BSYENDF (bit1) after it elapses (FCR bit1 clears BSYENDF) —
    /// HAL_ICACHE_WaitForInvalidateComplete polls BSYENDF and times
    /// out into Error_Handler against verbatim storage (TF-M probe).
    cache: bool,
    cache_busy_until: u64,
}

impl Default for Gtzc {
    fn default() -> Self {
        Self { regs: [0; 256], glock: false, tzsc_lock: false, kind: 1, cache: false, cache_busy_until: 0 }
    }
}

impl Gtzc {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        let kind = if name.contains("MPCBB") {
            0
        } else if name.contains("TZSC") {
            2
        } else if name.contains("TZIC") {
            3
        } else if name == "ICACHE" || name == "ICache" || name == "DCACHE" {
            1
        } else {
            return None;
        };
        // Exact-name claim only (no prefix surprises): the GTZC1/GTZC2
        // generations, the L5 single-GTZC spellings, and the caches.
        let claimed = matches!(name,
            "GTZC_TZSC" | "GTZC_TZIC" | "GTZC_MPCBB1" | "GTZC_MPCBB2"
            | "GTZC1_TZSC" | "GTZC1_TZIC" | "GTZC1_MPCBB1" | "GTZC1_MPCBB2"
            | "GTZC1_MPCBB3" | "GTZC2_TZSC" | "GTZC2_TZIC" | "GTZC2_MPCBB4"
            | "ICACHE" | "ICache" | "DCACHE");
        if !claimed {
            return None;
        }
        let mut g = Self::default();
        g.kind = kind;
        g.cache = name == "ICACHE" || name == "ICache" || name == "DCACHE";
        if kind == 0 {
            // SVD resetValue 0xFFFFFFFF: SECCFGR0..51 @0x100, PRIVCFGR0..51 @0x200.
            for i in 0..52 {
                g.regs[0x100 / 4 + i] = 0xFFFF_FFFF;
                g.regs[0x200 / 4 + i] = 0xFFFF_FFFF;
            }
        }
        Some(Box::new(g))
    }

    /// SPLCKx for super-block `sb`: CFGLOCKR1 (sb<32) / CFGLOCKR2 (sb>=32).
    fn splck(&self, sb: u32) -> bool {
        let (reg, bit) = if sb < 32 {
            (0x10 / 4, sb)
        } else {
            (0x14 / 4, sb - 32)
        };
        self.regs[reg as usize] >> bit & 1 == 1
    }

    fn write_mpcbb(&mut self, offset: u32, idx: usize, value: u32) {
        match offset {
            // CR: GLOCK (bit0) freezes the control register until reset.
            0x00 => {
                if self.glock {
                    return;
                }
                self.regs[idx] = value;
                self.glock = value & 1 == 1;
            }
            // CFGLOCKR1/2: SPLCK bits are sticky (cleared only by reset).
            0x10 | 0x14 => self.regs[idx] |= value,
            // SECCFGRx: SPLCKx freezes; unprivileged writes ignore PRIVy=1 bits.
            0x100..0x200 => {
                let sb = (offset - 0x100) / 4;
                if self.splck(sb) {
                    return;
                }
                let gated = !crate::system::current_privileged()
                    || crate::system::mpu_force_unpriv();
                self.regs[idx] = if gated {
                    let priv_reg = self.regs[(0x200 / 4 + sb) as usize];
                    (value & !priv_reg) | (self.regs[idx] & priv_reg)
                } else {
                    value
                };
            }
            // PRIVCFGRx: SPLCKx freezes; non-secure writes ignore SECy=1 bits.
            0x200..0x300 => {
                let sb = (offset - 0x200) / 4;
                if self.splck(sb) {
                    return;
                }
                self.regs[idx] = if crate::system::current_secure() {
                    value
                } else {
                    let sec_reg = self.regs[(0x100 / 4 + sb) as usize];
                    (value & !sec_reg) | (self.regs[idx] & sec_reg)
                };
            }
            _ => self.regs[idx] = value,
        }
    }

    fn write_tzsc(&mut self, offset: u32, idx: usize, value: u32) {
        // MPCWM pairs (CFGR,R) from 0x40: SRLOCK (CFGR bit1) freezes
        // that sub-region's CFGR and R writes until reset.
        if (0x40..0xA0).contains(&offset) {
            let cfgr_idx = ((offset & !4) / 4) as usize;
            if self.regs[cfgr_idx] & 0x2 != 0 {
                return;
            }
            self.regs[idx] = value;
            return;
        }
        match offset {
            // CR.LCK freezes SECCFGR/PRIVCFGR writes until reset.
            0x00 => {
                if self.tzsc_lock {
                    return;
                }
                self.regs[idx] = value;
                self.tzsc_lock = value & 1 == 1;
            }
            0x10..0x2C => {
                if self.tzsc_lock {
                    return;
                }
                self.regs[idx] = value;
            }
            _ => self.regs[idx] = value,
        }
    }
}

impl Peripheral for Gtzc {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        let idx = (offset / 4) as usize;
        if idx >= self.regs.len() { return 0; }
        if self.kind == 3 && (0x20..0x30).contains(&offset) {
            return 0; // TZIC FCR is write-only (SVD access)
        }
        let mut v = self.regs[idx];
        if self.cache && self.cache_busy_until != 0 {
            use crate::system::instruction_count;
            let busy = instruction_count() < self.cache_busy_until;
            match offset {
                // CR: CACHEINV self-clears when the window elapses.
                0x00 if !busy => v &= !(1 << 1),
                // SR: BUSYF@0 during, BSYENDF@1 after (composed live).
                0x04 => {
                    v &= !0x3;
                    v |= if busy { 0x1 } else { 0x2 };
                }
                _ => {}
            }
        }
        v
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        let idx = (offset / 4) as usize;
        if idx >= self.regs.len() {
            return;
        }
        match self.kind {
            0 => self.write_mpcbb(offset, idx, value),
            2 => self.write_tzsc(offset, idx, value),
            3 => {
                match offset {
                    // SR1..4 @0x10: read-only hardware status.
                    0x10..0x20 => return,
                    // FCR1..4 @0x20: write-1-to-clear the paired SR.
                    0x20..0x30 => {
                        let sr_idx = (0x10 / 4 + (offset - 0x20) / 4) as usize;
                        self.regs[sr_idx] &= !value;
                    }
                    _ => self.regs[idx] = value, // IER1..4
                }
            }
            _ => {
                self.regs[idx] = value;
                if self.cache && offset == 0x00 && value & (1 << 1) != 0 {
                    use crate::system::instruction_count;
                    self.cache_busy_until = instruction_count().wrapping_add(1_000);
                }
                if self.cache && offset == 0x0C && value & (1 << 1) != 0 {
                    // FCR.BSYENDFC: clear the busy-end latch.
                    self.cache_busy_until = 0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtzc_claims() {
        assert!(Gtzc::new("GTZC1_TZSC").is_some());
        assert!(Gtzc::new("GTZC2_MPCBB4").is_some());
        assert!(Gtzc::new("GTZC_MPCBB1").is_some());
        assert!(Gtzc::new("ICACHE").is_some());
        assert!(Gtzc::new("SEC_GTZC1_TZSC").is_none(), "SEC_* aliases unclaimed");
        assert!(Gtzc::new("FLASH").is_none());
    }

    // MPCBB reset state is Secure+Privileged everywhere (U585 SVD
    // resetValue 0xFFFFFFFF on SECCFGRx/PRIVCFGRx; TF-M: "by default
    // SRAM is privileged secure"). SPLCKx (CFGLOCKR1 bit x, CFGLOCKR2
    // bit x-32) freezes that super-block's SEC/PRIV writes and is
    // sticky ("cleared only by system reset", H563 SVD).
    #[test]
    fn mpcbb_reset_secure_privileged_and_splck_freeze() {
        let sys = crate::system::test_dummy_system();
        let mut m = Gtzc::new("GTZC1_MPCBB1").unwrap();
        assert_eq!(m.read(&sys, 0x100), 0xFFFF_FFFF, "SECCFGR0 reset");
        assert_eq!(m.read(&sys, 0x200), 0xFFFF_FFFF, "PRIVCFGR0 reset");
        m.write(&sys, 0x100, 0xAAAA_AAAA);
        assert_eq!(m.read(&sys, 0x100), 0xAAAA_AAAA, "unlocked write lands");
        m.write(&sys, 0x10, 0x1); // CFGLOCKR1.SPLCK0
        m.write(&sys, 0x100, 0x5555_5555);
        assert_eq!(m.read(&sys, 0x100), 0xAAAA_AAAA, "SPLCK0 freezes SECCFGR0");
        m.write(&sys, 0x200, 0x5555_5555);
        assert_eq!(m.read(&sys, 0x200), 0xFFFF_FFFF, "SPLCK0 freezes PRIVCFGR0");
        m.write(&sys, 0x104, 0x1234_5678);
        assert_eq!(m.read(&sys, 0x104), 0x1234_5678, "super-block 1 still writable");
        m.write(&sys, 0x10, 0x0);
        assert_eq!(m.read(&sys, 0x10), 0x1, "SPLCK sticky until reset");
        // Super-block 32 locks via CFGLOCKR2 (U585 SVD @0x14).
        m.write(&sys, 0x14, 0x1);
        m.write(&sys, 0x100 + 32 * 4, 0x0);
        assert_eq!(m.read(&sys, 0x100 + 32 * 4), 0xFFFF_FFFF, "SPLCK32 via CFGLOCKR2");
    }

    // GLOCK locks the MPCBB *control register* only (U585/H563 SVD
    // CR.GLOCK desc; HAL_GTZC_MPCBB_Lock note) — it does NOT freeze
    // SECCFGR/PRIVCFGR (that is SPLCK's job, pinned above). The §112
    // model froze SEC/PRIV on GLOCK; this pin replaces that law.
    #[test]
    fn mpcbb_glock_locks_cr_only() {
        let sys = crate::system::test_dummy_system();
        let mut m = Gtzc::new("GTZC1_MPCBB1").unwrap();
        m.write(&sys, 0x00, 0x8000_0000); // CR.SRWILADIS
        assert_eq!(m.read(&sys, 0x00), 0x8000_0000);
        m.write(&sys, 0x00, 0x8000_0001); // + GLOCK
        m.write(&sys, 0x00, 0x0); // try to clear both
        assert_eq!(m.read(&sys, 0x00), 0x8000_0001, "CR frozen by GLOCK until reset");
        m.write(&sys, 0x100, 0x0F0F_0F0F);
        assert_eq!(m.read(&sys, 0x100), 0x0F0F_0F0F, "SECCFGR still writable after GLOCK");
    }

    // Per-bit config-write gates (H563 SVD MPCBB field descs):
    // SECCFGR bit y: unprivileged write ignored if PRIVy=1.
    // PRIVCFGR bit y: non-secure write ignored if SECy=1.
    #[test]
    fn mpcbb_config_write_privilege_gates() {
        let sys = crate::system::test_dummy_system();
        let mut m = Gtzc::new("GTZC1_MPCBB1").unwrap();
        // Secure+privileged setup (default context): PRIV0 bit0 only.
        m.write(&sys, 0x200, 0x0000_0001);
        // Drop privilege, attempt to clear SEC0 entirely.
        crate::system::set_cpu_context(false, false);
        m.write(&sys, 0x100, 0x0000_0000);
        let sec_unpriv = m.read(&sys, 0x100);
        crate::system::set_cpu_context(true, false);
        assert_eq!(sec_unpriv, 0x0000_0001, "unpriv SEC0 write ignores PRIVy=1 bit");
        // Non-secure attempt to clear PRIV0 bit0 (SEC0 bit0=1 now).
        crate::system::set_current_secure(false);
        m.write(&sys, 0x200, 0x0000_0000);
        let priv_ns = m.read(&sys, 0x200);
        crate::system::set_current_secure(true);
        assert_eq!(priv_ns, 0x0000_0001, "NS PRIV0 write ignores SECy=1 bit");
    }

    // TZSC CR.LCK freezes SECCFGR/PRIVCFGR until reset (U585/H563 SVD;
    // HAL TZSC_Lock note). MPCWM SRLOCK freezes that sub-region's
    // CFGR/R writes (H563 SVD enum).
    #[test]
    fn tzsc_lock_and_mpcwm_srlock_freeze() {
        let sys = crate::system::test_dummy_system();
        let mut t = Gtzc::new("GTZC1_TZSC").unwrap();
        t.write(&sys, 0x44, 0x0000_1234); // MPCWM1AR storage before lock
        assert_eq!(t.read(&sys, 0x44), 0x0000_1234);
        t.write(&sys, 0x10, 0x0000_1234); // SECCFGR1
        t.write(&sys, 0x00, 0x1); // CR.LCK
        t.write(&sys, 0x10, 0xFFFF_FFFF);
        assert_eq!(t.read(&sys, 0x10), 0x0000_1234, "LCK freezes SECCFGR1");
        t.write(&sys, 0x20, 0xFFFF_FFFF); // PRIVCFGR1
        assert_eq!(t.read(&sys, 0x20), 0, "LCK freezes PRIVCFGR1");
        t.write(&sys, 0x00, 0x0); // LCK sticky until reset
        t.write(&sys, 0x10, 0xFFFF_FFFF);
        assert_eq!(t.read(&sys, 0x10), 0x0000_1234, "LCK cannot be cleared by software");

        let mut t2 = Gtzc::new("GTZC1_TZSC").unwrap();
        t2.write(&sys, 0x40, 0x2); // MPCWM1ACFGR.SRLOCK
        t2.write(&sys, 0x44, 0xFFFF_FFFF); // MPCWM1AR
        assert_eq!(t2.read(&sys, 0x44), 0, "SRLOCK freezes MPCWM1AR");
        t2.write(&sys, 0x40, 0x0);
        assert_eq!(t2.read(&sys, 0x40), 0x2, "SRLOCK sticky in its own CFGR");
        t2.write(&sys, 0x4C, 0x0000_1234); // MPCWM1BR (sub-region B)
        assert_eq!(t2.read(&sys, 0x4C), 0x0000_1234, "sub-region B unaffected");
    }

    // TZIC: SR is read-only hardware status (SVD access), FCR is
    // write-only write-1-to-clear (HAL handler writes the flag mask).
    // SR bits have no setter until access enforcement lands (the
    // documented store in the module header), so the test presets
    // one latch bit directly.
    #[test]
    fn tzic_sr_readonly_fcr_clears() {
        let sys = crate::system::test_dummy_system();
        let mut t = Gtzc::new("GTZC1_TZIC").unwrap();
        t.as_any_mut().downcast_mut::<Gtzc>().unwrap().regs[0x10 / 4] = 0x20; // SR1 bit5 latched
        t.write(&sys, 0x10, 0xFFFF_FFFF);
        assert_eq!(t.read(&sys, 0x10), 0x20, "SR writes ignored");
        t.write(&sys, 0x20, 0x10); // FCR1 clear bit4 (not latched)
        assert_eq!(t.read(&sys, 0x10), 0x20);
        t.write(&sys, 0x20, 0x20); // FCR1 clear bit5
        assert_eq!(t.read(&sys, 0x10), 0, "FCR write-1 clears SR");
        assert_eq!(t.read(&sys, 0x20), 0, "FCR is write-only");
    }

    #[test]
    fn icache_invalidate_busy_then_bsyend() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        // U585-class SVDs spell the block "ICache" (mixed case) —
        // the exact-name claim must accept it or the slot is a hole.
        let mut c = Gtzc::new("ICache").unwrap();
        assert_eq!(c.read(&sys, 0x04), 0, "SR reset: not busy, no BSYENDF");
        c.write(&sys, 0x00, 0x2); // CR.CACHEINV
        assert_eq!(c.read(&sys, 0x04) & 0x3, 0x1, "BUSYF during window");
        crate::system::INSTRUCTION_COUNT.fetch_add(2_000, Ordering::Relaxed);
        assert_eq!(c.read(&sys, 0x04) & 0x3, 0x2, "BSYENDF after window");
        assert_eq!(c.read(&sys, 0x00) & 0x2, 0, "CACHEINV self-cleared");
        c.write(&sys, 0x0C, 0x2); // FCR.BSYENDFC
        assert_eq!(c.read(&sys, 0x04) & 0x3, 0, "FCR clears BSYENDF");
    }

    #[test]
    fn m33_maps_claim_gtzc_and_mirror_sec_aliases() {
        let sys = crate::system::test_dummy_system();
        let mk = |svd: &'static str| {
            super::super::Peripherals::from_svd(
                svd, crate::system::dummy_gpio(),
                &crate::ext_devices::ExtDevices::default())
        };
        // U575: GTZC1_TZSC @0x40032400, MPCBB1 @0x40032C00 claim + store;
        // the SEC_ secure-window aliases stay benign-0 holes.
        let mut p = mk(include_str!("../../../site/vendor/stm32u575.svd"));
        p.write(&sys, 0x4003_2444, 4, 0x0000_1234); // TZSC MPCWM1AR
        assert_eq!(p.read(&sys, 0x4003_2444, 4), 0x0000_1234);
        // MPCBB SECCFGR/PRIVCFGR reset secure+privileged (SVD resetValue).
        assert_eq!(p.read(&sys, 0x4003_2D00, 4), 0xFFFF_FFFF, "SECCFGR0 SVD reset");
        p.write(&sys, 0x4003_2C00, 4, 0x1); // MPCBB1 CR.GLOCK
        p.write(&sys, 0x4003_2C00, 4, 0x8000_0000); // CR write after GLOCK
        assert_eq!(p.read(&sys, 0x4003_2C00, 4), 0x1, "GLOCK freezes CR only");
        p.write(&sys, 0x4003_2D00, 4, 0xDEAD_BEEF); // SECCFGR0 (SPLCK would freeze)
        assert_eq!(p.read(&sys, 0x4003_2D00, 4), 0xDEAD_BEEF);
        // SEC window mirrors the NS instance (dispatch retry, not a
        // slot): a TF-M-style SEC_GTZC1_TZSC write lands in TZSC.
        p.write(&sys, 0x5003_2444, 4, 0xFFFF_FFFF); // SEC_GTZC1_TZSC
        assert_eq!(p.read(&sys, 0x4003_2444, 4), 0xFFFF_FFFF, "SEC write visible via NS");
        assert_eq!(p.read(&sys, 0x5003_2444, 4), 0xFFFF_FFFF, "SEC read mirrors NS");
        // GPIOA @0x42020000 sits inside the F4 bitband-alias window:
        // on M33 maps the alias must not hijack it (S5a census defect).
        p.write(&sys, 0x4202_0000, 4, 0x0000_0400); // GPIOA MODER PA5 out
        assert_eq!(p.read(&sys, 0x4202_0000, 4), 0x0000_0400,
            "M33 GPIOA must not be bitband-hijacked");
        // H563: GTZC1_MPCBB3 + ICACHE/DCACHE claim as storage.
        let mut p = mk(include_str!("../../../site/vendor/stm32h563.svd"));
        p.write(&sys, 0x4003_3400, 4, 0x3); // MPCBB3_CR
        assert_eq!(p.read(&sys, 0x4003_3400, 4), 0x3);
        p.write(&sys, 0x4003_0400, 4, 0x1); // ICACHE_CR
        assert_eq!(p.read(&sys, 0x4003_0400, 4), 0x1);
        p.write(&sys, 0x4003_1400, 4, 0x2); // DCACHE_CR
        assert_eq!(p.read(&sys, 0x4003_1400, 4), 0x2);
        // H5 USART1 must flip to the new-style (ISR/TDR) map despite
        // the SVD's USART_ISR_enabled/USART_TDR spellings.
        let usart_wb = p.peripherals.iter().any(|s| s.start == 0x4001_3800
            && s.peripheral.borrow_mut().as_any_mut().downcast_ref::<crate::peripherals::usart::Usart>()
                .is_some_and(|u| u.wb_layout()));
        assert!(usart_wb, "H563 USART1 must take wb_layout");
        // H563's SVD has no SYSCFG block: the dispatch window must not
        // sit at the F4 default (0x40013800 = USART1 on H5) — ISR TXE
        // must read live through the slot (m33_blinky_h563 proof).
        p.write(&sys, 0x4001_3800, 4, 0xD); // USART1 CR1 = UE|RE|TE
        let isr = p.read(&sys, 0x4001_381C, 4);
        assert_ne!(isr & (1 << 7), 0, "H563 USART1 ISR TXE must read set, isr={isr:#x}");
        // L552: single-GTZC spellings claim.
        let mut p = mk(include_str!("../../../site/vendor/stm32l552.svd"));
        p.write(&sys, 0x4003_2400, 4, 0x5); // GTZC_TZSC_CR
        assert_eq!(p.read(&sys, 0x4003_2400, 4), 0x5);
        // U585 (the TF-M target): SEC_RCC/SEC_GPIOA mirror their NS
        // blocks — TF-M SystemInit polls SEC_RCC CR ready bits.
        let mut p = mk(include_str!("../../../site/vendor/stm32u585.svd"));
        assert!(p.sec_window, "U585 SVD carries SEC_ blocks");
        p.write(&sys, 0x5202_0000, 4, 0x0000_0400); // SEC_GPIOA MODER PA5 out
        assert_eq!(p.read(&sys, 0x4202_0000, 4), 0x0000_0400,
            "SEC_GPIOA write must land in GPIOA");
    }
}
