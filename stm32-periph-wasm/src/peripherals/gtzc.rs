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
// Depth (honest): verbatim word storage behind the SVD register span
// (reset 0, readback = stored), plus the one write-gate the in-tree
// CMSIS header names: MPCBB CR.GLOCK (bit 0, GTZC_MPCBB_CR_GLOCK)
// freezes SECCFGR/PRIVCFGR writes until reset. Watermark/privilege
// ENFORCEMENT is not applied: attribution on these chips is already
// modeled at the core (SAU/IDAU in mem.rs, S3/S4), and GTZC gates
// would double-enforce with no in-tree RM text to pin the exact
// silicon law against — documented store, per the S5a brief. The
// SEC_* alias blocks (same registers through the secure window at
// +0x10000000) claim no slots of their own; the dispatch mirrors
// the SEC window onto the NS instance (Peripherals::sec_window),
// so TF-M's SEC_GTZC writes land in these same registers.
pub struct Gtzc {
    regs: [u32; 256], // 1 KiB span; MPCBB's last register is at +0x2CC
    glock: bool,      // MPCBB CR.GLOCK latch (offset 0x00, bit 0)
    kind: u8,         // 0 = MPCBB (GLOCK applies), 1 = other (TZSC/TZIC/cache)
}

impl Default for Gtzc {
    fn default() -> Self {
        Self { regs: [0; 256], glock: false, kind: 1 }
    }
}

impl Gtzc {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        let kind = if name.contains("MPCBB") {
            0
        } else if name.contains("TZSC") || name.contains("TZIC")
            || name == "ICACHE" || name == "DCACHE" {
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
            | "ICACHE" | "DCACHE");
        if !claimed {
            return None;
        }
        let mut g = Self::default();
        g.kind = kind;
        Some(Box::new(g))
    }
}

impl Peripheral for Gtzc {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        let idx = (offset / 4) as usize;
        if idx < self.regs.len() { self.regs[idx] } else { 0 }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        let idx = (offset / 4) as usize;
        if idx >= self.regs.len() {
            return;
        }
        // MPCBB GLOCK (CR bit 0): once set, SECCFGR[0x100..0x200) and
        // PRIVCFGR[0x200..0x300) writes are ignored until reset.
        if self.kind == 0 && self.glock && (0x100..0x300).contains(&offset) {
            return;
        }
        self.regs[idx] = value;
        if self.kind == 0 && offset == 0x00 {
            self.glock = value & 1 == 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtzc_storage_and_mpcbb_glock_freeze() {
        let sys = crate::system::test_dummy_system();
        assert!(Gtzc::new("GTZC1_TZSC").is_some());
        assert!(Gtzc::new("GTZC2_MPCBB4").is_some());
        assert!(Gtzc::new("GTZC_MPCBB1").is_some());
        assert!(Gtzc::new("ICACHE").is_some());
        assert!(Gtzc::new("SEC_GTZC1_TZSC").is_none(), "SEC_* aliases unclaimed");
        assert!(Gtzc::new("FLASH").is_none());

        // TZSC watermark round-trip (verbatim store).
        let mut t = Gtzc::new("GTZC1_TZSC").unwrap();
        assert_eq!(t.read(&sys, 0x44), 0, "reset 0");
        t.write(&sys, 0x44, 0x0000_1234);
        assert_eq!(t.read(&sys, 0x44), 0x0000_1234);

        // MPCBB: SECCFGR0 writable until GLOCK, frozen after.
        let mut m = Gtzc::new("GTZC1_MPCBB1").unwrap();
        m.write(&sys, 0x100, 0xAAAA_AAAA);
        assert_eq!(m.read(&sys, 0x100), 0xAAAA_AAAA);
        m.write(&sys, 0x00, 0x1); // CR.GLOCK
        m.write(&sys, 0x100, 0x5555_5555);
        assert_eq!(m.read(&sys, 0x100), 0xAAAA_AAAA, "GLOCK freezes SECCFGR");
        m.write(&sys, 0x200, 0xFFFF_FFFF); // PRIVCFGR0 also frozen
        assert_eq!(m.read(&sys, 0x200), 0);
        m.write(&sys, 0x10, 0x0000_00FF); // CFGLOCKR1 stays writable
        assert_eq!(m.read(&sys, 0x10), 0xFF);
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
        p.write(&sys, 0x4003_2C00, 4, 0x1); // MPCBB1 CR.GLOCK
        p.write(&sys, 0x4003_2D00, 4, 0xDEAD_BEEF); // SECCFGR0 frozen
        assert_eq!(p.read(&sys, 0x4003_2D00, 4), 0);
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
