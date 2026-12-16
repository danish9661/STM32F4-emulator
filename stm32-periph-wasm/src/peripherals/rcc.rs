use crate::system::{System, instruction_count, iwdg_reset_flag, wwdg_reset_flag, sftrst_flag, clear_watchdog_reset_flags};
use super::Peripheral;

const HSI_FREQ: u64 = 16_000_000;
const HSE_FREQ: u64 = 8_000_000;
const LSI_FREQ: u64 = 32_000;
const LSE_FREQ: u64 = 32_768;

/// RCC global interrupt (SVD interrupt RCC = 5).
pub const RCC_IRQ: i32 = 5;

pub struct Rcc {
    cr: u32,
    pllcfgr: u32,
    cfgr: u32,
    cir: u32,
    ahb1rstr: u32, ahb2rstr: u32, ahb3rstr: u32,
    apb1rstr: u32, apb2rstr: u32,
    ahb1enr: u32, ahb2enr: u32, ahb3enr: u32,
    apb1enr: u32, apb2enr: u32,
    ahb1lpenr: u32, ahb2lpenr: u32, ahb3lpenr: u32,
    apb1lpenr: u32, apb2lpenr: u32,
    bdcr: u32, csr: u32,
    sscg: u32, plli2scfgr: u32, pllsai: u32,
    dckcfgr: u32, ckgatenr: u32, dckcfgr2: u32,

    hse_on_inst: u64,
    pll_on_inst: u64,
    plli2s_on_inst: u64,
    pllsai_on_inst: u64,
    lsi_on_inst: u64,
    lse_on_inst: u64,
    /// Harness-injected source failures (see failed()): bit 0 = HSE dead,
    /// bit 1 = PLL dead. Cleared on the source's ON-bit rising edge.
    fail_mask: u32,
    /// Clock Security System flag (CIR.CSSF, bit 23): latched when HSE
    /// fails while HSEON + CSSON are set; cleared only by a CIR write
    /// with bit 23 = 1 (w1c). Kept out of `cir` (which stores the
    /// enable bits and the legacy ready-flag bits verbatim) so the
    /// read composition and the w1c clear stay exact.
    cssf: bool,
    /// WB55 RCC reseating (stm32wb55xx.svd RCC @0x58000000; set from SVD
    /// content by `from_svd` — APB1ENR1 present. NOTE: AHB2ENR exists on
    /// F407/F746 too and is NOT a discriminator). Canonical fields keep
    /// the F4 seats; the WB layer translates offsets AND bit positions
    /// (CR HSION@8, CFGR PPRE@8/11, CSR RMVF@23, ENR splits across
    /// AHB1/AHB2/AHB4 + APB1ENR1/2). WB-only registers (ICSCR, SMPSCR,
    /// CCIPR, HSECR, EXTCFGR, all C2*) store verbatim in `wb_store`.
    /// Off = F4 map, byte-identical.
    wb_layout: bool,
    /// STM32L4 reseating (stm32l476.svd RCC @0x40021000; set from SVD
    /// content by `from_svd` — PLLSAI2CFGR + APB1ENR1 present). L4
    /// register SEATS are WB-identical (wb_layout carries the offsets)
    /// but the ENR/RSTR bit maps carry L4-only enables the WB masks
    /// drop (TIM3-7, SPI2/3, USART2/3, I2C2/3, LPTIM2, SWPMI1,
    /// GPIOF/G...). With l4_layout the WB-seat ENR/RSTR arms store
    /// verbatim (canon mirrors unchanged) and CSR reports the L4
    /// watchdog bits (WWDGRSTF@26/IWDGRSTF@27 vs WB/F4 @29/@30).
    /// Off = WB/F4 maps, byte-identical.
    l4_layout: bool,
    /// STM32U5 reseating (stm32u585.svd RCC @0x46020C00; set from SVD
    /// content by `from_svd` — RCC defining ICSCR1). CR/CFGR1 bit
    /// positions are WB-identical (wb_read_cr/wb_read_cfgr compose),
    /// but the SEATS differ: CFGR1@0x1C (WB CIFR), PLL1CFGR@0x28,
    /// plus ICSCR1-3/CFGR2-3/PLL2-3/DIVR/FRACR verbatim stores. The
    /// wb flip must NOT fire here (its 0x08 CFGR seat swallows the
    /// TF-M SystemInit CFGR1 write into read-only CIFR and the SWS
    /// poll never exits). Off = every other map, byte-identical.
    u5_layout: bool,
    /// STM32WB0 reseating refinement (RFSWHSECR present; set from SVD
    /// content by `from_svd`, implies wb_layout). WB0 has no PLL —
    /// its RC64MPLL is HSIPLLON@13/HSIPLLRDY@14 in CR, bits the WB55
    /// CR compose drops (bit13 is MSI-group territory there). With
    /// this flag, wb_write_cr stores bit13 in wb_cr_hi and
    /// wb_read_cr composes HSIPLLRDY@14 from it (HAL_RCC_ClockConfig
    /// polls it with a 2-tick timeout — against a hole it returns
    /// HAL_TIMEOUT and the Arduino error loop hangs boot).
    wb0_layout: bool,
    wb_store: std::collections::HashMap<u32, u32>,
    /// HSI48 (CRRCR@0x98) present on this wb_layout map (G4/L432 SVDs
    /// define RCC_CRRCR/CRRCR at 0x98; WB55 silicon has it too —
    /// CMSIS struct — but its SVD omits the register, seated
    /// explicitly by the IPCC-keyed census in `from_svd`; L476 truly
    /// has none). When set, HSI48RDY@1 composes from HSI48ON@0 on read
    /// (HAL_RCC_OscConfig's HSI48 branch polls it — verbatim storage
    /// spun G491RE Arduino boot at its 2-tick timeout, 2026-12-14).
    has_hsi48: bool,
    /// WB CR bits with no canonical home (MSI group, HSEPRE, HSIASFS),
    /// kept at WB positions for readback.
    wb_cr_hi: u32,
    /// WB CFGR bits with no canonical home (STOPWUCK, HPREF, PPRE1F,
    /// PPRE2F, MCOSEL[27:26]), kept at WB positions.
    wb_cfgr_extra: u32,
    /// WB CIER/CIFR bits with no canonical CIR seat (MSI, PLLSAI1,
    /// LSECSS, HSI48, LSI2), kept at WB positions.
    wb_cier_extra: u32,
    wb_cifr_extra: u32,
    /// WB BDCR bits with no canonical home (LSEDRV, LSECSSON, LSECSSD,
    /// LSCOEN, LSCOSEL), kept at WB positions.
    wb_bdcr_hi: u32,
    /// F103 (F1) reseating (stm32f103cb.svd RCC @0x40021000; set from SVD
    /// content by `from_svd` — CIR+AHBENR present, APB1ENR1 absent).
    /// F1 seats: CR@0x00 CFGR@0x04 CIR@0x08 APB2RSTR@0x0C APB1RSTR@0x10
    /// AHBENR@0x14 APB2ENR@0x18 APB1ENR@0x1C BDCR@0x20 CSR@0x24.
    /// CR bit positions are IDENTICAL to F4 (HSION0/HSIRDY1/HSEON16/
    /// HSERDY17/CSSON19/PLLON24/PLLRDY25) so CR goes through the
    /// canonical path unchanged. CFGR low 14 bits (SW/SWS/HPRE/PPRE1/
    /// PPRE2) also share positions; F1-only CFGR bits (ADCPRE[15:14],
    /// PLLSRC16, PLLXTPRE17, PLLMUL[21:18], USBPRE22, MCO[26:24]) keep
    /// at F1 positions in `f1_cfgr_extra`. ENR/RSTR bits translate to
    /// canonical fields (shared peripherals); F1-only ENR bits store
    /// verbatim in `f1_store` keyed by F1 offset. Off = F4 map,
    /// byte-identical.
    f1_layout: bool,
    f1_cfgr_extra: u32,
    f1_store: std::collections::HashMap<u32, u32>,
    /// HSI frequency for clock-tree reads: 16 MHz on F4/WB maps, 8 MHz
    /// on F1 maps (RM0008 §7.2: F1 HSI is a factory-trimmed 8 MHz RC).
    /// Set by set_f1_layout; every HSI_FREQ use in the freq paths goes
    /// through this field.
    hsi_freq: u64,
    /// STM32F303 (F3) reseating (stm32f303.svd RCC @0x40021000; set from
    /// SVD content by `from_svd` — CFGR3 present, the F3 discriminator
    /// vs F103's CFGR3-less block). Seats share the F1 offsets
    /// (CR@0x00 CFGR@0x04 CIR@0x08 APB2RSTR@0x0C APB1RSTR@0x10
    /// AHBENR@0x14 APB2ENR@0x18 APB1ENR@0x1C BDCR@0x20 CSR@0x24) plus
    /// AHBRSTR@0x28 CFGR2@0x2C CFGR3@0x30, but the ENR bit seats are
    /// F3's own: GPIO clocks in AHBENR[23:16] (IOPH@16, IOPA-G@17-23),
    /// ADC12/34 clocks in AHBENR[29:28], TIM15-17 enables in
    /// APB2ENR[18:16]. Shared-position bits translate to canonical
    /// fields (CR positions identical; APB1ENR/RSTR positions match
    /// F4; APB2ENR TIM1/SPI1/USART1/TIM8 as on F1); F3-only bits store
    /// verbatim in `f3_store`. Off = F4 map, byte-identical.
    f3_layout: bool,
    f3_cfgr_extra: u32,
    f3_store: std::collections::HashMap<u32, u32>,
    /// STM32G0 reseating (stm32g071.svd RCC @0x40021000; set from SVD
    /// content by `from_svd` — RCC_CRRCR present, the G0-unique
    /// register name). Seats: CR@0x00 ICSCR@0x04 CFGR@0x08 PLLCFGR@0x0C
    /// CRRCR@0x14 CIER@0x18 CIFR@0x1C CICR@0x20 IOPRSTR@0x24
    /// AHBRSTR@0x28 APBRSTR1@0x2C APBRSTR2@0x30 IOPENR@0x34
    /// AHBENR@0x38 APBENR1@0x3C APBENR2@0x40 IOPSMENR@0x44
    /// AHBSMENR@0x48 APBSMENR1@0x4C APBSMENR2@0x50 CCIPR@0x54
    /// BDCR@0x5C CSR@0x60. CR bit positions coincide with canonical
    /// (HSION0/HSIRDY1/HSEON16/HSERDY17/CSSON19/PLLON24/PLLRDY25) so
    /// CR goes through the canonical path; CFGR SW is 3 bits [2:0]
    /// with SWS mirroring at [5:3] (canonical cfgr tracks SW low 2
    /// bits for freq math — HPRE/PPRE positions differ, documented
    /// approximation). CSR reset flags remap to G0 positions
    /// (PINRSTF@25 PWRONRSTF@26 SFTRSTF@27 IWDGRSTF@28 WWDGRSTF@29).
    /// All other seats store verbatim in `g0_store`. Off = F4 map,
    /// byte-identical.
    g0_layout: bool,
    g0_cfgr: u32,
    g0_store: std::collections::HashMap<u32, u32>,
    /// STM32H743 reseating (stm32h743.svd RCC @0x58024400; set from SVD
    /// content by `from_svd` — PLL1DIVR present, an H7-unique register
    /// name). Seats: CR@0x00, CFGR@0x10, CIER/CIFR/CICR@0x60-0x68,
    /// BDCR@0x70, CSR@0x74 (the last two COINCIDE with the F4 offsets),
    /// RSTRs@0x7C-0x9C, AHB3ENR@0xD4 AHB1ENR@0xD8 AHB2ENR@0xDC
    /// AHB4ENR@0xE0 APB3ENR@0xE4 APB1LENR@0xE8 APB1HENR@0xEC
    /// APB2ENR@0xF0 APB4ENR@0xF4, LPENRs@0xFC-0x11C, PLLCKSELR@0x28
    /// PLLCFGR@0x2C PLL1DIVR@0x30 PLL1FRACR@0x34 PLL2DIVR@0x38
    /// PLL2FRACR@0x3C PLL3DIVR@0x40 PLL3FRACR@0x44. CR bit positions
    /// coincide with canonical for HSION/HSEON/HSEBYP/CSSON/PLL1ON
    /// (HSIRDY moves 1->2, PLL2/PLL3 ON/RDY are new at 26-29); CFGR
    /// SW/SWS coincide in position (SW is 3 bits on H7). Canonical
    /// fields keep F4 positions; H7-only bits keep H7 positions in
    /// h7_cr_extra / h7_cfgr_extra, and every other H7 seat
    /// (PLLCFGR family, D1/D2/D3CFGR, CCIPRs, C1_*ENR mirrors, RSTRs,
    /// CIER/CIFR/CICR, LPENRs, AHB1/2/3ENR, APB3/4ENR) stores
    /// verbatim in `h7_store`. APB1LENR/APB2ENR also mirror verbatim
    /// into the canonical apb1enr/apb2enr fields (their bit maps
    /// coincide with canonical for the shared peripherals), and
    /// AHB4ENR GPIO bits 0-8 mirror into canonical ahb1enr so the
    /// enable gate queries answer on H7 maps. Off = F4 map,
    /// byte-identical.
    h7_layout: bool,
    h7_store: std::collections::HashMap<u32, u32>,
    /// H7 CR bits with no canonical home, at H7 positions:
    /// HSIKERON@1, HSIDIV@3-4, HSIDIVF@5, CSION@7, CSIKERON@9,
    /// RC48ON@12, PLL2ON@26, PLL3ON@28.
    h7_cr_extra: u32,
    /// H7 CFGR bits at H7 positions: SW[2:0] in bits 0-2 (canonical
    /// cfgr keeps the low 2), everything from STOPWUCK@6 up verbatim
    /// (STOPKERWUCK@7, RTCPRE@8-13, HRTIMSEL@14, TIMPRE@15,
    /// MCO1PRE@18-21, MCO1SEL@22-24, MCO2PRE@25-28, MCO2SEL@29-31).
    h7_cfgr_extra: u32,
    /// STM32H5 reseating (stm32h563.svd RCC @0x44020C00; set from SVD
    /// content by `from_svd` — RCC_CSICFGR present, H5-unique across
    /// the 41-SVD census: only h563/h573 carry it; H7 spells registers
    /// unprefixed and has no CSICFGR, N657 carries HSICFGR/CFGR1 but
    /// no CSICFGR). Seats coincide with the U5 offsets almost
    /// everywhere (CR@0x00 CFGR1@0x1C CFGR2@0x20 PLL1CFGR@0x28
    /// CIER/CIFR/CICR@0x50-0x58 RSTRs@0x60-0x80 ENRs@0x88-0xA8
    /// LPENRs@0xB0-0xD0 CCIPRs@0xD8 BDCR@0xF0 RSR@0xF4
    /// SECCFGR/PRIVCFGR@0x110/0x114) but CR/CFGR1 bit positions are
    /// H5's own (H7-like, NOT WB/U5): CR HSION0 HSIRDY1 HSIKERON2
    /// HSIDIV[4:3] HSIDIVF5 CSION8 CSIRDY9 CSIKERON10 HSI48ON12
    /// HSI48RDY13 HSEON16 HSERDY17 HSEBYP18 HSECSSON19 HSEEXT20
    /// PLL1ON24 PLL1RDY25 PLL2ON26 PLL2RDY27 PLL3ON28 PLL3RDY29;
    /// CFGR1 SW[2:0] SWS[5:3] STOPWUCK6 STOPKERWUCK7 RTCPRE[13:8]
    /// TIMPRE15 MCO1PRE[21:18] MCO1SEL[24:22] MCO2PRE[28:25]
    /// MCO2SEL[31:29]; CFGR2 HPRE[3:0] PPRE1[6:4] PPRE2[10:8]
    /// PPRE3[14:12] + DIS bits. Canonical fields keep F4 positions
    /// (CR ON bits coincide; CFGR1 SW low-2 + RTCPRE mirror into
    /// canon cfgr, MCO NOT published — H7 precedent, H5 MCO1SEL/
    /// MCO2SEL encodings differ; CFGR2 HPRE/PPRE1/PPRE2 mirror into
    /// canon cfgr at the U5-CFGR2 positions); BDCR composes live
    /// LSERDY/LSIRDY (LSI lives in BDCR on H5); RSR@0xF4 composes
    /// reset flags (RMVF@23 w1c). Every other seat stores verbatim
    /// in `h5_store`, seeded with SVD resetValues (ENR/LPENR/
    /// HSICFGR/CSICFGR/PLLxDIVR) — canonical enable gating is not
    /// fed from H5 seats (U5 precedent). ENR/LPENR arms apply the
    /// geom2 INVSECSTATE SRAM-clock mask (gtzc.rs, §181 consumer).
    /// Off = every other map, byte-identical.
    h5_layout: bool,
    h5_store: std::collections::HashMap<u32, u32>,
    /// H5 CR bits with no canonical home, at H5 positions:
    /// HSIKERON@2, HSIDIV@3-4, HSIDIVF@5, CSION@8, CSIKERON@10,
    /// HSI48ON@12, HSEEXT@20, PLL2ON@26, PLL3ON@28.
    h5_cr_extra: u32,
    /// STM32L0 reseating (stm32l052.svd RCC @0x40021000; set from SVD
    /// content by `from_svd` — bare CICR+CRRCR+ICSCR with the APB1ENR1/
    /// PLL1DIVR exclusions in mod.rs). Seats: CR@0x00 ICSCR@0x04
    /// CRRCR@0x08 CFGR@0x0C CIER@0x10 CIFR@0x14 CICR@0x18 IOPRSTR@0x1C
    /// AHBRSTR@0x20 APB2RSTR@0x24 APB1RSTR@0x28 IOPENR@0x2C AHBENR@0x30
    /// APB2ENR@0x34 APB1ENR@0x38 IOPSMEN@0x3C AHBSMENR@0x40
    /// APB2SMENR@0x44 APB1SMENR@0x48 CCIPR@0x4C CSR@0x50. CR composes
    /// HSI16RDYF@2/MSIRDY@9 (HSI16ON@0/MSION@8) + live HSERDY/PLLRDY;
    /// CFGR@0x0C SW/SWS mirror at canonical low bits; CSR@0x50 carries
    /// LSION@0/LSEON@8+LSERDY@9/RTC* fields (LSI/LSE stamps mirrored
    /// into the canonical lsi/lse state). All other seats verbatim.
    /// Off = every other map, byte-identical.
    l0_layout: bool,
    l0_cr: u32,
    l0_cfgr: u32,
    l0_store: std::collections::HashMap<u32, u32>,
    /// STM32U0 reseating refinement (RCC_DBGCFGR present; set from SVD
    /// content by `from_svd`, implies wb_layout). U0 register SEATS
    /// are the WB offset map verbatim (CR@0 CFGR@8 PLLCFGR@0C
    /// CIER@18 CIFR@1C CICR@20 AHBRSTR@28 IOPRSTR@2C APBRSTR1@38
    /// APBRSTR2@40 AHBENR@48 IOPENR@4C DBGCFGR@50 APBENR1@58
    /// APBENR2@60 SMENs@68+ CCIPR@88 BDCR@90 CSR@94 CRRCR@98), but
    /// the WB ENR/RSTR compose arms mask U0-only enable bits
    /// (FLASHEN@8, RNGEN@18, TSCEN@24, GPIOFEN@5, TIM3-7/USART3-4/
    /// LPUART enables) — with this flag those seats store verbatim
    /// in wb_store like the WB0 arm. CR/CFGR/CIER/BDCR/CSR compose
    /// rides the WB arms (bit positions coincide: MSION@0/MSIRDY@1,
    /// HSION@8/HSIRDY@10, CSR flags @29/30).
    u0_layout: bool,
}

impl Default for Rcc {
    fn default() -> Self {
        Self {
            cr: 0x0000_0003,
            cfgr: 0x0000_0000,
            ahb1enr: 0x0010_0000,
            bdcr: 0x0000_0000,
            csr: 0x0C00_0000,
            hse_on_inst: u64::MAX,
            pll_on_inst: u64::MAX,
            plli2s_on_inst: u64::MAX,
            pllsai_on_inst: u64::MAX,
            lsi_on_inst: u64::MAX,
            lse_on_inst: u64::MAX,
            fail_mask: 0,
            cssf: false,
            pllcfgr: 0, cir: 0,
            ahb1rstr: 0, ahb2rstr: 0, ahb3rstr: 0,
            apb1rstr: 0, apb2rstr: 0,
            ahb2enr: 0, ahb3enr: 0,
            apb1enr: 0, apb2enr: 0,
            ahb1lpenr: 0, ahb2lpenr: 0, ahb3lpenr: 0,
            apb1lpenr: 0, apb2lpenr: 0,
            sscg: 0, plli2scfgr: 0, pllsai: 0,
            dckcfgr: 0, ckgatenr: 0, dckcfgr2: 0,
            wb_layout: false,
            u5_layout: false,
            has_hsi48: false,
            l4_layout: false,
            f1_layout: false,
            hsi_freq: HSI_FREQ,
            f1_cfgr_extra: 0,
            f1_store: std::collections::HashMap::new(),
            f3_layout: false,
            f3_cfgr_extra: 0,
            f3_store: std::collections::HashMap::new(),
            g0_layout: false,
            g0_cfgr: 0,
            g0_store: std::collections::HashMap::new(),
            h7_layout: false,
            h7_store: std::collections::HashMap::new(),
            h7_cr_extra: 0,
            h7_cfgr_extra: 0,
            h5_layout: false,
            h5_store: std::collections::HashMap::new(),
            h5_cr_extra: 0,
            l0_layout: false,
            l0_cr: 0,
            l0_cfgr: 0,
            l0_store: std::collections::HashMap::new(),
            u0_layout: false,
            wb_store: std::collections::HashMap::new(),
            wb0_layout: false,
            // Silicon CR reset on WB/L4/G4: MSION=1 + MSIRANGE=6 (4 MHz).
            wb_cr_hi: 0x61, wb_cfgr_extra: 0,
            wb_cier_extra: 0, wb_cifr_extra: 0, wb_bdcr_hi: 0,
        }
    }
}

impl Rcc {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "RCC" { Some(Box::new(Self::default())) } else { None }
    }

    /// WB55 reseating flip (SVD-content detection in `from_svd`).
    pub fn set_wb_layout(&mut self, v: bool) { self.wb_layout = v; }
    pub fn wb_layout(&self) -> bool { self.wb_layout }

    /// STM32U5 reseating flip (SVD-content detection in `from_svd`:
    /// ICSCR1 present). See the field doc for the seat map.
    pub fn set_u5_layout(&mut self, v: bool) { self.u5_layout = v; }
    pub fn u5_layout(&self) -> bool { self.u5_layout }

    /// STM32WB0 flip (SVD-content detection: RFSWHSECR present).
    /// Implies wb_layout; adds the HSIPLLON@13/HSIPLLRDY@14 compose.
    pub fn set_wb0_layout(&mut self, v: bool) {
        self.wb0_layout = v;
        if v {
            self.wb_layout = true;
            // AHBENR reset 0xC (stm32wb09.svd RCC_AHBENR resetValue).
            self.wb_store.insert(0x50, 0xC);
        }
    }
    pub fn wb0_layout(&self) -> bool { self.wb0_layout }

    /// CRRCR@0x98 HSI48 presence flip (SVD-content detection alongside
    /// the wb/L4 flips; WB55/L476 maps have no register at 0x98).
    pub fn set_hsi48_layout(&mut self, v: bool) { self.has_hsi48 = v; }
    pub fn has_hsi48(&self) -> bool { self.has_hsi48 }

    /// STM32L4 reseating flip (SVD-content detection in `from_svd`):
    /// L4 seats ride the WB offset map, so this implies wb_layout.
    pub fn set_l4_layout(&mut self, v: bool) {
        self.l4_layout = v;
        if v { self.wb_layout = true; }
    }
    pub fn l4_layout(&self) -> bool { self.l4_layout }

    /// F103 reseating flip (SVD-content detection in `from_svd`).
    /// Seeds the F1 reset store bits (AHBENR reset = 0x14: SRAM+FLITF
    /// enabled) on first flip.
    pub fn set_f1_layout(&mut self, v: bool) {
        self.f1_layout = v;
        // F1 HSI = 8 MHz (RM0008 §7.2.2); flipping back restores 16 MHz.
        self.hsi_freq = if v { 8_000_000 } else { HSI_FREQ };
        if v && !self.f1_store.contains_key(&0x14) {
            self.f1_store.insert(0x14, 0x14);
        }
    }
    pub fn f1_layout(&self) -> bool { self.f1_layout }

    /// STM32F303 reseating flip (SVD-content detection in `from_svd`).
    /// Seeds the F3 reset store bits (AHBENR reset = 0x14: SRAMEN +
    /// FLITFEN) on first flip, like the F1 seed.
    pub fn set_f3_layout(&mut self, v: bool) {
        self.f3_layout = v;
        if v && !self.f3_store.contains_key(&0x14) {
            self.f3_store.insert(0x14, 0x14);
        }
    }
    pub fn f3_layout(&self) -> bool { self.f3_layout }

    /// STM32G0 reseating flip (SVD-content detection in `from_svd`:
    /// RCC_CRRCR present).
    pub fn set_g0_layout(&mut self, v: bool) { self.g0_layout = v; }
    pub fn g0_layout(&self) -> bool { self.g0_layout }

    /// STM32H743 reseating flip (SVD-content detection in `from_svd`:
    /// PLL1DIVR present). See the field doc for the seat table.
    pub fn set_h7_layout(&mut self, v: bool) { self.h7_layout = v; }
    pub fn h7_layout(&self) -> bool { self.h7_layout }

    /// STM32H5 reseating flip (SVD-content detection in `from_svd`:
    /// RCC_CSICFGR present). See the field doc for the seat table.
    /// Seeds the SVD resetValues (ENR/LPENR/HSICFGR/CSICFGR/PLLxDIVR)
    /// and CR HSIDIVF@5 (CR reset 0x23 = HSION+HSIRDY+HSIDIVF, the
    /// first two already canonical) on first flip.
    pub fn set_h5_layout(&mut self, v: bool) {
        self.h5_layout = v;
        if v {
            for (off, reset) in [
                (0x10, 0x0040_0000), // HSICFGR
                (0x18, 0x0020_0000), // CSICFGR
                (0x34, 0x0101_0280), // PLL1DIVR
                (0x3C, 0x0101_0280), // PLL2DIVR
                (0x44, 0x0101_0280), // PLL3DIVR
                (0x88, 0xD000_0100), // AHB1ENR
                (0x8C, 0xC000_0000), // AHB2ENR
                (0xB0, 0xF13A_D103), // AHB1LPENR
                (0xB4, 0xC01F_1DFF), // AHB2LPENR
                (0xBC, 0x0011_1880), // AHB4LPENR
                (0xC4, 0xDFFE_C9FF), // APB1LLPENR
                (0xC8, 0x4080_022B), // APB1HLPENR
                (0xCC, 0x017F_7800), // APB2LPENR
                (0xD0, 0x0030_F9E2), // APB3LPENR
            ] {
                self.h5_store.entry(off).or_insert(reset);
            }
            self.h5_cr_extra |= 1 << 5; // HSIDIVF (CR reset 0x23)
        }
    }
    pub fn h5_layout(&self) -> bool { self.h5_layout }

    /// STM32L0 reseating flip (SVD-content detection in `from_svd`:
    /// bare CICR+CRRCR+ICSCR, APB1ENR1/PLL1DIVR excluded).
    pub fn set_l0_layout(&mut self, v: bool) { self.l0_layout = v; }
    pub fn l0_layout(&self) -> bool { self.l0_layout }

    /// STM32U0 reseating refinement (SVD-content detection:
    /// RCC_DBGCFGR present). Implies wb_layout; adds the verbatim
    /// ENR/RSTR store arms in wb_read/wb_write.
    pub fn set_u0_layout(&mut self, v: bool) {
        self.u0_layout = v;
        if v { self.wb_layout = true; }
    }
    pub fn u0_layout(&self) -> bool { self.u0_layout }

    fn now(&self) -> u64 { instruction_count() }

    fn hse_rdy(&self) -> bool {
        if self.fail_mask & 1 != 0 {
            return false; // dead source never locks
        }
        self.cr & (1 << 16) != 0 && self.now().wrapping_sub(self.hse_on_inst) > 200
    }

    fn pll_rdy(&self) -> bool {
        if self.fail_mask & 2 != 0 {
            return false;
        }
        self.cr & (1 << 24) != 0 && self.now().wrapping_sub(self.pll_on_inst) > 400
    }

    /// PLLI2S settle (CR bits 26/27): same read-composed law as PLLRDY.
    /// F446/F429 HAL_RCCEx_PeriphCLKConfig polls PLLI2SRDY/PLLSAIRDY for
    /// SAI/I2S clocks — without composition Nucleo-F446RE SystemClock_Config
    /// deadlocked at the error loop (probe 2026-12-14).
    fn plli2s_rdy(&self) -> bool {
        self.cr & (1 << 26) != 0 && self.plli2s_on_inst != u64::MAX
            && self.now().wrapping_sub(self.plli2s_on_inst) > 400
    }

    /// PLLSAI settle (CR bits 28/29): see plli2s_rdy.
    fn pllsai_rdy(&self) -> bool {
        self.cr & (1 << 28) != 0 && self.pllsai_on_inst != u64::MAX
            && self.now().wrapping_sub(self.pllsai_on_inst) > 400
    }

    /// LSE settle (BDCR.LSERDY@1): on + >500 inst since the 0->1 stamp.
    /// Composed live on every BDCR read (like build_cr's HSERDY/PLLRDY) —
    /// the write arms only stamp the transition, so a poll loop that
    /// never rewrites BDCR still observes ready. (CircuitPython pyboard
    /// deadlocked in HAL_RCC_OscConfig's LSERDY wait when this was a
    /// write-time-only latch: the check ran at delta 0, forever.)
    fn lse_rdy(&self) -> bool {
        self.bdcr & 1 != 0 && self.lse_on_inst != u64::MAX
            && self.now().wrapping_sub(self.lse_on_inst) > 500
    }

    /// LSI settle (CSR.LSIRDY@1): on + >200 inst since the 0->1 stamp.
    fn lsi_rdy(&self) -> bool {
        self.csr & 1 != 0 && self.lsi_on_inst != u64::MAX
            && self.now().wrapping_sub(self.lsi_on_inst) > 200
    }

    fn build_bdcr(&self) -> u32 {
        (self.bdcr & !(1 << 1)) | ((self.lse_rdy() as u32) << 1)
    }

    fn csr_with_lsi(&self, v: u32) -> u32 {
        // LSIRDY (bit1) is read-composed live; SFTRSTF (bit28) is the
        // latched software-reset flag (AIRCR SYSRESETREQ), cleared by RMVF
        // via clear_watchdog_reset_flags — never stored in `csr` (the CSR
        // write arms mask it out, matching silicon read-only status bits).
        (v & !(1 << 1)) | ((self.lsi_rdy() as u32) << 1) | ((sftrst_flag() as u32) << 28)
    }

    /// Write-arm settle stamps: only the 0->1 transition (lse_on_inst
    /// still MAX) starts the window; RMW rewrites with ON=1 keep the
    /// original stamp instead of restarting the settle.
    fn stamp_lse(&mut self, on: bool) {
        if on { if self.lse_on_inst == u64::MAX { self.lse_on_inst = self.now(); } }
        else { self.lse_on_inst = u64::MAX; }
        self.bdcr &= !(1 << 1); // LSERDY is read-composed, never stored
    }

    fn stamp_lsi(&mut self, on: bool) {
        if on { if self.lsi_on_inst == u64::MAX { self.lsi_on_inst = self.now(); } }
        else { self.lsi_on_inst = u64::MAX; }
        self.csr &= !(1 << 1); // LSIRDY is read-composed, never stored
    }

    /// Harness = the failing oscillator: mark HSE (`src` bit 0) / PLL
    /// (bit 1) dead or alive. Dead sources read RDY 0 and SWS falls back
    /// to HSI; re-enabling the source (CR ON rising) clears the failure.
    /// Returns true when this injection is a CSS event the caller must
    /// pend (RCC IRQ): HSE transitioned alive→dead while HSEON (CR bit
    /// 16) and CSSON (CR bit 19) were both set — CIR.CSSF latches and,
    /// with CSSIE (CIR bit 24) set, the interrupt pends. CSSON=0 or
    /// HSEON=0 means no CSSF (the HSI fallback still happens).
    /// Re-enabling HSE does NOT clear CSSF (only the CIR w1c does).
    pub fn inject_failure(&mut self, src_mask: u32, dead: bool) -> bool {
        let was_dead_hse = self.fail_mask & 1 != 0;
        if dead {
            self.fail_mask |= src_mask & 3;
        } else {
            self.fail_mask &= !(src_mask & 3);
        }
        if dead && src_mask & 1 != 0 && !was_dead_hse
            && self.cr & (1 << 19) != 0 && self.cr & (1 << 16) != 0 {
            self.cssf = true;
            // F4 CSSIE = CIR bit24; WB HSECSSIE = CIER bit9 (wb_cier_extra).
            return self.cir & (1 << 24) != 0
                || (self.wb_layout && self.wb_cier_extra & (1 << 9) != 0);
        }
        false
    }

    /// Pend the RCC interrupt when CSSF is latched and CSSIE enables it
    /// (level condition: enabling CSSIE after CSSF latched also pends,
    /// via the CIR write arm; the inject path pends via mod.rs).
    fn maybe_pend_css(&self, sys: &System) {
        let cssie = self.cir & (1 << 24) != 0
            || (self.wb_layout && self.wb_cier_extra & (1 << 9) != 0);
        if self.cssf && cssie {
            sys.p.nvic.borrow_mut().set_intr_pending(RCC_IRQ);
        }
    }

    /// MCO prescaler decode (RM0090 MCO1PRE/MCO2PRE): 0xx = no
    /// division, 100..111 = ÷2..÷5.
    fn mco_div(pre: u32) -> u32 {
        match pre & 7 { 0..=3 => 1, 4 => 2, 5 => 3, 6 => 4, _ => 5 }
    }

    /// Live SYSCLK source frequency (SWS after the failure fallback,
    /// same source selection as cfgr_with_sws).
    fn sysclk_src_hz(&self) -> u64 {
        match (self.cfgr_with_sws() >> 2) & 0x3 {
            1 => HSE_FREQ,
            2 => self.pll_freq(),
            _ => self.hsi_freq,
        }
    }

    /// PLLI2S output frequency from PLLI2SCFGR (PLLSRC is shared with
    /// the main PLL in PLLCFGR bit 22). Nominal-rate approximation,
    /// like pll_freq.
    fn plli2s_freq(&self) -> u64 {
        let m = (self.plli2scfgr & 0x3F).max(2) as u64;
        let n = ((self.plli2scfgr >> 6) & 0x1FF) as u64;
        if n == 0 { return 0; }
        let r = match (self.plli2scfgr >> 28) & 0x7 { 0 => 2, 1 => 4, 2 => 6, 3 => 8, _ => 2 } as u64;
        let src = if (self.pllcfgr >> 22) & 1 != 0 { HSE_FREQ } else { self.hsi_freq / 2 };
        src / m * n / r
    }

    /// Publish the MCO observable state (system.rs atomics) from the
    /// live CFGR/PLLCFGR/PLLI2SCFGR contents. Called on CFGR and
    /// PLLCFGR writes — the only registers that change a source or
    /// divider rate. Source selects (RM0090 CFGR): MCO1[22:21] =
    /// 00 HSI, 01 LSE, 10 HSE, 11 PLL; MCO2[31:30] = 00 SYSCLK,
    /// 01 PLLI2S, 10 HSE, 11 PLL. Rates are nominal frequencies.
    fn publish_mco(&self) {
        let sysclk = self.sysclk_src_hz();
        let mco1_src = match (self.cfgr >> 21) & 0x3 {
            0 => self.hsi_freq,
            1 => LSE_FREQ,
            2 => HSE_FREQ,
            _ => self.pll_freq(),
        };
        let mco2_src = match (self.cfgr >> 30) & 0x3 {
            0 => sysclk,
            1 => self.plli2s_freq(),
            2 => HSE_FREQ,
            _ => self.pll_freq(),
        };
        crate::system::mco_publish(
            mco1_src, Self::mco_div(self.cfgr >> 24),
            mco2_src, Self::mco_div(self.cfgr >> 27),
            sysclk,
        );
        // PCLK1 = SYSCLK / PPRE1 (CFGR[12:10]: 0xx=/1, 100=/2, 101=/4,
        // 110=/8, 111=/16) — the WWDG counter clock source.
        let ppre1 = match (self.cfgr >> 10) & 0x7 { 0..=3 => 1u64, 4 => 2, 5 => 4, 6 => 8, _ => 16 };
        crate::system::pclk1_publish(sysclk / ppre1);
    }

    fn build_cr(&mut self) -> u32 {
        // Live ready bits are computed, not stored: HSERDY/PLLRDY reflect
        // the ON bit + settle window, so clearing ON drops RDY at once
        // (silicon behavior — firmware polls RDY to confirm clock loss).
        let mut cr = self.cr & !((1 << 17) | (1 << 25) | (1 << 27) | (1 << 29));
        cr |= 1 << 1; // HSIRDY always ready
        if self.hse_rdy() { cr |= 1 << 17; }
        if self.pll_rdy() { cr |= 1 << 25; }
        if self.plli2s_rdy() { cr |= 1 << 27; }
        if self.pllsai_rdy() { cr |= 1 << 29; }
        cr
    }

    fn cfgr_with_sws(&self) -> u32 {
        let sw = self.cfgr & 0x3;
        // SWS mirrors SW — unless a clock failure was injected (see
        // fail_src): a failed source falls back to HSI (SWS=00) like
        // silicon's CSS fallback, regardless of SW.
        if self.failed() != 0 {
            return (self.cfgr & !0xC) | (0 << 2);
        }
        // SWS immediately mirrors SW (per reference implementation)
        (self.cfgr & !0xC) | (sw << 2)
    }

    /// Injected-failed source mask (harness = the failing oscillator):
    /// bit 0 = HSE dead, bit 1 = PLL dead (lock loss). Set via
    /// `rcc_inject_failure`; cleared by re-enabling the source (CR
    /// ON-bit rising edge re-arms the settle window AND clears the
    /// failure — silicon restarts the oscillator on re-enable).
    /// While set: RDY reads 0 (no lock on a dead source) and SWS falls
    /// back to HSI (CSS behavior). Default 0 (sources always lock).
    fn failed(&self) -> u32 {
        self.fail_mask
    }

    pub fn system_clock_hz(&self) -> u64 {
        match (self.cfgr >> 2) & 0x3 {
            1 => HSE_FREQ,
            2 => self.pll_freq(),
            _ => self.hsi_freq,
        }
    }

    fn pll_freq(&self) -> u64 {
        let pllm = ((self.pllcfgr) & 0x3F).max(2) as u64;
        let plln = ((self.pllcfgr >> 6) & 0x1FF) as u64;
        let pllp = match (self.pllcfgr >> 16) & 0x3 {
            0 => 2, 1 => 4, 2 => 6, 3 => 8, _ => 2,
        };
        let src = match (self.pllcfgr >> 22) & 0x1 {
            0 => self.hsi_freq / 2,
            _ => HSE_FREQ,
        };
        (src / pllm * plln) / pllp
    }

    pub fn ahb_freq(&self) -> u64 {
        let hpre = (self.cfgr >> 4) & 0x0F;
        let div = match hpre {
            0..=7 => 1, 8 => 2, 9 => 4, 10 => 8, 11 => 16,
            12 => 64, 13 => 128, 14 => 256, 15 => 512,
            _ => 1,
        };
        self.system_clock_hz() / div
    }

    pub fn apb1_freq(&self) -> u64 {
        self.ahb_freq() / apb_div((self.cfgr >> 10) & 0x7)
    }

    pub fn apb2_freq(&self) -> u64 {
        self.ahb_freq() / apb_div((self.cfgr >> 13) & 0x7)
    }

    /// SYSCLK->PCLK2 divider for peripherals clocked from APB2 (ADC
    /// conversion time). H7 CFGR stores verbatim (h7_store /
    /// h7_cfgr_extra) and is never canonicalized into cfgr, so
    /// apb2_freq() reads reset bits on H7 maps; decode the H7 seats
    /// directly per the SVD census (RM0433): PCLK2 = SYSCLK /
    /// (D1CPRE x D2PPRE2), D1CFGR@0x18 D1CPRE[11:8] (HPRE-codec
    /// table), D2CFGR@0x1C D2PPRE2[10:8] (000/001=/1, 010/011=/2,
    /// 100/101=/4, 110/111=/8).
    pub fn apb2_pre_div(&self) -> u64 {
        if self.h7_layout {
            let d1 = self.h7_store_get(0x18);
            let d2 = self.h7_store_get(0x1C);
            let d1cpre: u64 = match (d1 >> 8) & 0xF {
                0..=7 => 1, 8 => 2, 9 => 4, 10 => 8, 11 => 16,
                12 => 64, 13 => 128, 14 => 256, _ => 512,
            };
            let d2ppre2: u64 = match (d2 >> 8) & 0x7 {
                0 | 1 => 1, 2 | 3 => 2, 4 | 5 => 4, _ => 8,
            };
            return d1cpre * d2ppre2;
        }
        let (s, a) = (self.system_clock_hz(), self.apb2_freq());
        if a > 0 && s >= a { (s / a).max(1) } else { 1 }
    }

    pub fn is_peripheral_enabled(&self, periph_base: u32) -> bool {
        if self.f1_layout {
            // F1 bases -> canonical enable bits (F1 feature-tested set;
            // unlisted bases fall through to the canonical F4 query).
            let en = |regval: u32, bit: u32| regval & (1 << bit) != 0;
            match periph_base {
                0x4001_0800 => return en(self.ahb1enr, 0), // GPIOA
                0x4001_0C00 => return en(self.ahb1enr, 1), // GPIOB
                0x4001_1000 => return en(self.ahb1enr, 2), // GPIOC
                0x4001_1400 => return en(self.ahb1enr, 3), // GPIOD
                0x4001_1800 => return en(self.ahb1enr, 4), // GPIOE
                0x4001_1C00 => return en(self.ahb1enr, 5), // GPIOF
                0x4001_2000 => return en(self.ahb1enr, 6), // GPIOG
                0x4001_2C00 => return en(self.apb2enr, 0), // TIM1
                0x4000_0000 => return en(self.apb1enr, 0), // TIM2
                0x4000_0400 => return en(self.apb1enr, 1), // TIM3
                0x4000_0800 => return en(self.apb1enr, 2), // TIM4
                0x4001_2400 => return en(self.apb2enr, 8), // ADC1
                0x4001_2800 => return en(self.apb2enr, 9), // ADC2
                0x4001_3000 => return en(self.apb2enr, 12), // SPI1
                0x4000_3800 => return en(self.apb1enr, 14), // SPI2
                0x4000_5400 => return en(self.apb1enr, 21), // I2C1
                0x4000_5800 => return en(self.apb1enr, 22), // I2C2
                0x4001_3800 => return en(self.apb2enr, 4), // USART1
                0x4000_4400 => return en(self.apb1enr, 17), // USART2
                0x4000_4800 => return en(self.apb1enr, 18), // USART3
                0x4000_6400 => return en(self.apb1enr, 25), // CAN1
                0x4002_0000 => return en(self.ahb1enr, 21), // DMA1
                0x4002_3000 => return en(self.ahb1enr, 12), // CRC
                _ => {}
            }
        }
        let (reg, mask) = peripheral_enable_bit(periph_base);
        match reg {
            0x30 => self.ahb1enr & mask != 0,
            0x34 => self.ahb2enr & mask != 0,
            0x38 => self.ahb3enr & mask != 0,
            0x40 => self.apb1enr & mask != 0,
            0x44 => self.apb2enr & mask != 0,
            _ => true,
        }
    }
}

fn apb_div(ppre: u32) -> u64 {
    match ppre { 0..=3 => 1, 4 => 2, 5 => 4, 6 => 8, 7 => 16, _ => 1 }
}

fn peripheral_enable_bit(base: u32) -> (u32, u32) {
    match base {
        0x40020000..=0x40022FFF => (0x30, 1 << (base >> 10) & 0x1F),
        0x40026000 => (0x30, 1 << 12),
        0x40026400 => (0x30, 1 << 13),
        0x40023800 => (0x30, 1 << 14),
        0x40006000 => (0x30, 1 << 21),
        0x40020000..=0x40023FFF => (0x30, 1 << (base >> 10) & 0x1F),
        0x40000000..=0x40007FFF => (0x40, 1 << ((base >> 10) & 0x1F)),
        0x40010000..=0x4001FFFF => (0x44, 1 << ((base >> 10) & 0x1F)),
        _ => (0, 0),
    }
}

impl Rcc {
    /// Canonical CR write (HSE/PLL settle-window edge tracking shared
    /// by the F4 arm and the WB translation).
    fn write_cr_canon(&mut self, value: u32) {
        let old_hseon = self.cr & (1 << 16);
        let new_hseon = value & (1 << 16);
        if old_hseon == 0 && new_hseon != 0 {
            self.hse_on_inst = instruction_count();
            self.fail_mask &= !1;
        }
        if old_hseon != 0 && new_hseon == 0 { self.hse_on_inst = u64::MAX; }
        let old_pllon = self.cr & (1 << 24);
        let new_pllon = value & (1 << 24);
        if old_pllon == 0 && new_pllon != 0 {
            self.pll_on_inst = instruction_count();
            self.fail_mask &= !2;
        }
        if old_pllon != 0 && new_pllon == 0 { self.pll_on_inst = u64::MAX; }
        let old_i2son = self.cr & (1 << 26);
        let new_i2son = value & (1 << 26);
        if old_i2son == 0 && new_i2son != 0 { self.plli2s_on_inst = instruction_count(); }
        if old_i2son != 0 && new_i2son == 0 { self.plli2s_on_inst = u64::MAX; }
        let old_saion = self.cr & (1 << 28);
        let new_saion = value & (1 << 28);
        if old_saion == 0 && new_saion != 0 { self.pllsai_on_inst = instruction_count(); }
        if old_saion != 0 && new_saion == 0 { self.pllsai_on_inst = u64::MAX; }
        self.cr = value;
    }

    fn wb_store_get(&self, off: u32) -> u32 { self.wb_store.get(&off).copied().unwrap_or(0) }

    /// INVSECSTATE SRAM-clock denied-bit mask for `offset`
    /// (RM0456 §5.8.1 predicate + §11.5.1 observable; mask computed
    /// in gtzc.rs). Secure accesses and non-TZ maps see 0.
    fn sram_clock_mask(&self, offset: u32) -> u32 {
        if crate::system::current_secure() {
            return 0;
        }
        crate::sys().p.gtzc_rcc_sram_clock_mask(offset)
    }

    /// WB55 CR read composition: live-ready bits from the canonical
    /// build_cr() at WB positions (HSIRDY@10, HSERDY@17, PLLRDY@25,
    /// PLLSAI1RDY@27 — the last follows its ON bit immediately, no
    /// settle window modeled for SAI1), MSI group from wb_cr_hi
    /// (MSIRDY mirrors MSION: MSI locks instantly in this model).
    fn wb_read_cr(&mut self) -> u32 {
        let c = self.build_cr();
        let mut v = self.wb_cr_hi & ((1 << 0) | (1 << 2) | (1 << 3) | (0xF << 4) | (1 << 11) | (1 << 20));
        if self.wb_cr_hi & 1 != 0 { v |= 1 << 1; }                 // MSIRDY
        if c & (1 << 0) != 0 { v |= (1 << 8) | (1 << 9); }          // HSION + HSIKERON
        if c & (1 << 1) != 0 { v |= (1 << 10) | (1 << 12); }        // HSIRDY + HSIKERDY
        if c & (1 << 16) != 0 { v |= 1 << 16; }                     // HSEON
        if c & (1 << 17) != 0 { v |= 1 << 17; }                     // HSERDY
        if c & (1 << 18) != 0 { v |= 1 << 18; }                     // HSEBYP
        if c & (1 << 19) != 0 { v |= 1 << 19; }                     // CSSON
        if c & (1 << 24) != 0 { v |= 1 << 24; }                     // PLLON
        if c & (1 << 25) != 0 { v |= 1 << 25; }                     // PLLRDY
        if c & (1 << 26) != 0 { v |= (1 << 26) | (1 << 27); }       // PLLSAI1ON/RDY
        // WB0 RC64MPLL: HSIPLLRDY@14 follows HSIPLLON@13 stored in
        // wb_cr_hi by wb_write_cr (WB55 flag-off path unchanged).
        if self.wb0_layout && self.wb_cr_hi & (1 << 13) != 0 {
            v |= (1 << 13) | (1 << 14);
        }
        v
    }

    fn wb_write_cr(&mut self, v: u32) {
        self.wb_cr_hi = v & ((1 << 0) | (1 << 2) | (1 << 3) | (0xF << 4) | (1 << 9) | (1 << 11) | (1 << 12) | (1 << 20));
        // WB0: keep HSIPLLON@13 (RC64MPLL enable) for the RDY compose.
        if self.wb0_layout && v & (1 << 13) != 0 {
            self.wb_cr_hi |= 1 << 13;
        }
        let mut canon = self.cr & 0x0000_FFF8; // preserve HSITRIM/HSICAL (no WB seat)
        if v & (1 << 8) != 0 { canon |= 1 << 0; }                   // HSION
        if v & (1 << 16) != 0 { canon |= 1 << 16; }                 // HSEON
        if v & (1 << 18) != 0 { canon |= 1 << 18; }                 // HSEBYP
        if v & (1 << 19) != 0 { canon |= 1 << 19; }                 // CSSON
        if v & (1 << 24) != 0 { canon |= 1 << 24; }                 // PLLON
        if v & (1 << 26) != 0 { canon |= 1 << 26; }                 // PLLSAI1ON
        self.write_cr_canon(canon);
    }

    fn wb_read_cfgr(&self) -> u32 {
        let c = self.cfgr_with_sws();
        let mut v = self.wb_cfgr_extra;
        v |= c & 0x3; // SW
        v |= ((c >> 2) & 0x3) << 2; // SWS (parens: `&` binds looser than `<<`)
        v |= ((c >> 4) & 0xF) << 4; // HPRE
        v |= ((c >> 10) & 0x7) << 8; // PPRE1
        v |= ((c >> 13) & 0x7) << 11; // PPRE2
        v |= ((c >> 21) & 0x3) << 24; // MCOSEL[25:24]
        v |= ((c >> 24) & 0x7) << 28; // MCOPRE
        v
    }

    fn wb_write_cfgr(&mut self, v: u32) {
        self.wb_cfgr_extra = v & ((1 << 15) | (1 << 16) | (1 << 17) | (1 << 18) | (0x3 << 26));
        let mut canon = self.cfgr & ((0x1F << 16) | (1 << 23)); // RTCPRE + I2SSRC preserved
        canon |= v & 0x3;
        canon |= ((v >> 4) & 0xF) << 4;
        canon |= ((v >> 8) & 0x7) << 10;
        canon |= ((v >> 11) & 0x7) << 13;
        canon |= ((v >> 24) & 0x3) << 21;
        canon |= ((v >> 28) & 0x7) << 24;
        self.cfgr = canon;
        self.publish_mco();
    }

    fn h5_store_get(&self, off: u32) -> u32 { self.h5_store.get(&off).copied().unwrap_or(0) }

    /// H5 CR read composition: canonical ON/live-RDY bits at H5
    /// positions (HSIRDY@1 always ready; HSERDY@17 + PLL1RDY@25 live
    /// settle windows; CSIRDY@9 / HSI48RDY@13 / PLL2RDY@27 /
    /// PLL3RDY@29 follow their ON bits immediately — H7 precedent,
    /// no settle modeled for CSI/HSI48/PLL2/PLL3).
    fn h5_read_cr(&mut self) -> u32 {
        let c = self.build_cr();
        let mut v = self.h5_cr_extra
            & ((1 << 2) | (0x3 << 3) | (1 << 5) | (1 << 8) | (1 << 10) | (1 << 12) | (1 << 20) | (1 << 26) | (1 << 28));
        if c & (1 << 0) != 0 { v |= 1 << 0; }        // HSION
        v |= 1 << 1;                                  // HSIRDY
        if self.h5_cr_extra & (1 << 8) != 0 { v |= 1 << 9; }    // CSIRDY
        if self.h5_cr_extra & (1 << 12) != 0 { v |= 1 << 13; }  // HSI48RDY
        if c & (1 << 16) != 0 { v |= 1 << 16; }      // HSEON
        if c & (1 << 17) != 0 { v |= 1 << 17; }      // HSERDY (live)
        if c & (1 << 18) != 0 { v |= 1 << 18; }      // HSEBYP
        if c & (1 << 19) != 0 { v |= 1 << 19; }      // HSECSSON
        if c & (1 << 24) != 0 { v |= 1 << 24; }      // PLL1ON
        if c & (1 << 25) != 0 { v |= 1 << 25; }      // PLL1RDY (live)
        if self.h5_cr_extra & (1 << 26) != 0 { v |= 1 << 27; } // PLL2RDY
        if self.h5_cr_extra & (1 << 28) != 0 { v |= 1 << 29; } // PLL3RDY
        v
    }

    fn h5_write_cr(&mut self, v: u32) {
        self.h5_cr_extra = v
            & ((1 << 2) | (0x3 << 3) | (1 << 5) | (1 << 8) | (1 << 10) | (1 << 12) | (1 << 20) | (1 << 26) | (1 << 28));
        let mut canon = self.cr & 0x0000_FFF8; // preserve HSITRIM/HSICAL (no H5 CR seat)
        if v & (1 << 0) != 0 { canon |= 1 << 0; }       // HSION
        if v & (1 << 16) != 0 { canon |= 1 << 16; }     // HSEON
        if v & (1 << 18) != 0 { canon |= 1 << 18; }     // HSEBYP
        if v & (1 << 19) != 0 { canon |= 1 << 19; }     // HSECSSON
        if v & (1 << 24) != 0 { canon |= 1 << 24; }     // PLL1ON
        self.write_cr_canon(canon);
    }

    /// H5 CFGR1 read: SW[2:0] stored verbatim in h5_store; SWS[5:3]
    /// mirrors SW (0 while a failure is injected, canonical CSS law).
    fn h5_read_cfgr1(&self) -> u32 {
        let v = self.h5_store_get(0x1C);
        let sw = v & 0x7;
        let sws = if self.failed() != 0 { 0 } else { sw };
        (v & !(0x7 << 3)) | sw | (sws << 3)
    }

    /// H5 seats (see h5_layout): CR@0x00 and CFGR1@0x1C compose at
    /// H5 positions; CFGR2@0x20/PLL1CFGR@0x28 verbatim (+ canonical
    /// mirrors); BDCR@0xF0 stored bits + live LSERDY/LSIRDY; RSR@0xF4
    /// reset flags; all else verbatim h5_store (reset-seeded) with
    /// the geom2 SRAM-clock mask on the ENR/LPENR offsets.
    fn h5_read(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => self.h5_read_cr(),
            0x1C => self.h5_read_cfgr1(),
            0xF0 => { // BDCR: live LSERDY@1 / LSIRDY@27 over stored bits
                let mut v = self.h5_store_get(offset) & !((1 << 1) | (1 << 27));
                if self.lse_rdy() { v |= 1 << 1; }
                if self.lsi_rdy() { v |= 1 << 27; }
                v
            }
            0xF4 => { // RSR: PIN26/BOR27 stored in csr; SFTR28 +
                      // watchdog flags live from the reset-cause atomics
                (self.csr & 0x0C00_0000)
                    | ((sftrst_flag() as u32) << 28)
                    | ((iwdg_reset_flag() as u32) << 29)
                    | ((wwdg_reset_flag() as u32) << 30)
            }
            // Default arm also lands the ENR/LPENR offsets: NS reads
            // RAZ the MPCBB-clock-secure SRAM bits (§11.5.1, geom2).
            _ => self.h5_store_get(offset) & !self.sram_clock_mask(offset),
        }
    }

    fn h5_write(&mut self, offset: u32, value: u32) {
        match offset {
            0x00 => self.h5_write_cr(value),
            0x1C => { // CFGR1: verbatim store; canonical cfgr mirrors
                      // SW low-2 + RTCPRE (H5 [13:8] -> canon [20:16]
                      // low 5). MCO NOT published (H7 precedent).
                self.h5_store.insert(offset, value);
                self.cfgr = (self.cfgr & !((0x3) | (0x1F << 16)))
                    | (value & 0x3)
                    | (((value >> 8) & 0x1F) << 16);
            }
            0x20 => { // CFGR2: verbatim store; canonical cfgr mirrors
                      // HPRE/PPRE1/PPRE2 (H5 [3:0]/[6:4]/[10:8] ->
                      // canon [7:4]/[12:10]/[15:13], U5 CFGR2 seats).
                self.h5_store.insert(offset, value);
                self.cfgr = (self.cfgr & !((0xF << 4) | (0x7 << 10) | (0x7 << 13)))
                    | ((value & 0xF) << 4)
                    | (((value >> 4) & 0x7) << 10)
                    | (((value >> 8) & 0x7) << 13);
            }
            0x28 => { self.h5_store.insert(offset, value); self.pllcfgr = value & 0x7F7F_FFFF; }
            0xF0 => { // BDCR (RM0481): LSEON/LSEBYP/LSEDRV/LSECSSON/
                      // LSEEXT/RTCSEL/RTCEN/VSWRST/LSCO/LSION stores;
                      // LSEON mirrors into canon bdcr + LSION into
                      // canon csr bit0 so the settle stamps read live.
                self.h5_store.insert(offset, value & 0x0701_83BD);
                self.bdcr = value & 0x0001_833F;
                self.csr = (self.csr & !1) | ((value >> 26) & 1);
                self.stamp_lse(value & 1 != 0);
                self.stamp_lsi(value & (1 << 26) != 0);
            }
            0xF4 => { // RSR: RMVF@23 w1c clears reset flags; rest RO
                if value & (1 << 23) != 0 {
                    clear_watchdog_reset_flags();
                    self.csr &= !0x0C00_0000; // PIN26/BOR27 stored flags
                }
            }
            // NS writes to MPCBB-clock-secure SRAM bits are ignored
            // (§11.5.1): preserve the stored masked bits.
            _ => {
                let m = self.sram_clock_mask(offset);
                let v = (value & !m) | (self.h5_store_get(offset) & m);
                self.h5_store.insert(offset, v);
            }
        }
    }

    fn f1_store_get(&self, off: u32) -> u32 { self.f1_store.get(&off).copied().unwrap_or(0) }

    /// F103 CFGR mask for F1-only bits kept at F1 positions:
    /// ADCPRE[15:14], PLLSRC16, PLLXTPRE17, PLLMUL[21:18], USBPRE22,
    /// MCO[26:24].
    const F1_CFGR_EXTRA_MASK: u32 = (0x3 << 14) | (1 << 16) | (1 << 17)
        | (0xF << 18) | (1 << 22) | (0x7 << 24);

    fn f1_read(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => self.build_cr(), // F1 CR positions == F4 CR positions
            0x04 => (self.cfgr_with_sws() & 0x3FFF) | self.f1_cfgr_extra,
            0x08 => { // CIR: flags[4:0] + CSSF@7 + enables[12:8]
                (self.cir & 0x1F) | (if self.cssf { 1 << 7 } else { 0 }) | (self.cir & 0x1F00)
            }
            0x0C => { // APB2RSTR: AFIO store; ADC/TIM1/SPI1/USART1 canon
                let mut v = self.f1_store_get(offset) & 1;
                if self.apb2rstr & (1 << 8) != 0 { v |= 1 << 9; }
                if self.apb2rstr & (1 << 9) != 0 { v |= 1 << 10; }
                if self.apb2rstr & (1 << 0) != 0 { v |= 1 << 11; }
                if self.apb2rstr & (1 << 12) != 0 { v |= 1 << 12; }
                if self.apb2rstr & (1 << 4) != 0 { v |= 1 << 14; }
                v |= (self.ahb1rstr & 0x1F) << 2; // IOPA-E at F1 bits 2..6
                v
            }
            0x10 => { // APB1RSTR
                let mut v = self.apb1rstr & ((1 << 0) | (1 << 1) | (1 << 2) | (1 << 14)
                    | (1 << 17) | (1 << 18) | (1 << 21) | (1 << 22) | (1 << 25)
                    | (1 << 27) | (1 << 28) | (1 << 29));
                if self.apb1rstr & (1 << 11) != 0 { v |= 1 << 6; } // WWDG
                v
            }
            0x14 => { // AHBENR: DMA1/2, FSMC, CRC canon + store bits
                let mut v = self.f1_store_get(offset) & ((1 << 2) | (1 << 4) | (1 << 10));
                if self.ahb1enr & (1 << 21) != 0 { v |= 1 << 0; }
                if self.ahb1enr & (1 << 22) != 0 { v |= 1 << 1; }
                if self.ahb3enr & 1 != 0 { v |= 1 << 8; }
                if self.ahb1enr & (1 << 12) != 0 { v |= 1 << 12; }
                v
            }
            0x18 => { // APB2ENR
                let mut v = self.f1_store_get(offset) & 1; // AFIOEN
                v |= (self.ahb1enr & 0x1F) << 2; // IOPA-E at F1 bits 2..6
                if self.apb2enr & (1 << 8) != 0 { v |= 1 << 9; } // ADC1
                if self.apb2enr & (1 << 9) != 0 { v |= 1 << 10; } // ADC2
                if self.apb2enr & (1 << 0) != 0 { v |= 1 << 11; } // TIM1
                if self.apb2enr & (1 << 12) != 0 { v |= 1 << 12; } // SPI1
                if self.apb2enr & (1 << 4) != 0 { v |= 1 << 14; } // USART1
                v
            }
            0x1C => { // APB1ENR
                let mut v = self.apb1enr & ((1 << 0) | (1 << 1) | (1 << 2) | (1 << 14)
                    | (1 << 15) | (1 << 17) | (1 << 18) | (1 << 21) | (1 << 22)
                    | (1 << 25) | (1 << 27) | (1 << 28) | (1 << 29));
                if self.apb1enr & (1 << 11) != 0 { v |= 1 << 6; } // WWDG
                v |= self.f1_store_get(offset) & (1 << 23); // USBEN (no canon seat)
                v
            }
            0x20 => self.build_bdcr(),
            0x24 => self.csr_with_lsi(self.csr) | ((iwdg_reset_flag() as u32) << 29) | ((wwdg_reset_flag() as u32) << 30),
            _ => 0,
        }
    }

    fn f1_write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => self.write_cr_canon(value),
            0x04 => {
                self.f1_cfgr_extra = value & Self::F1_CFGR_EXTRA_MASK;
                self.cfgr = (self.cfgr & !0x3FFF) | (value & 0x3FFF);
                self.publish_mco();
            }
            0x08 => { // CIR: CSSC22 clears CSSF; enables replace; flags preserved
                if value & (1 << 23) != 0 { self.cssf = false; }
                self.cir = (self.cir & 0x1F) | (value & 0x1F00);
            }
            0x0C => { // APB2RSTR
                let mut r = self.apb2rstr & !((1 << 8) | (1 << 9) | (1 << 0) | (1 << 12) | (1 << 4));
                if value & (1 << 9) != 0 { r |= 1 << 8; }
                if value & (1 << 10) != 0 { r |= 1 << 9; }
                if value & (1 << 11) != 0 { r |= 1 << 0; }
                if value & (1 << 12) != 0 { r |= 1 << 12; }
                if value & (1 << 14) != 0 { r |= 1 << 4; }
                self.apb2rstr = r;
                self.ahb1rstr = (self.ahb1rstr & !0x1F) | ((value >> 2) & 0x1F);
                self.f1_store.insert(offset, value & 1);
            }
            0x10 => { // APB1RSTR
                let m = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 14) | (1 << 17)
                    | (1 << 18) | (1 << 21) | (1 << 22) | (1 << 25) | (1 << 27)
                    | (1 << 28) | (1 << 29);
                let mut r = (self.apb1rstr & !m & !(1 << 11)) | (value & m);
                if value & (1 << 6) != 0 { r |= 1 << 11; }
                self.apb1rstr = r;
            }
            0x14 => { // AHBENR
                let mut r = self.ahb1enr & !((1 << 21) | (1 << 22) | (1 << 12));
                if value & 1 != 0 { r |= 1 << 21; }
                if value & (1 << 1) != 0 { r |= 1 << 22; }
                if value & (1 << 12) != 0 { r |= 1 << 12; }
                self.ahb1enr = r;
                if value & (1 << 8) != 0 { self.ahb3enr |= 1; } else { self.ahb3enr &= !1; }
                self.f1_store.insert(offset, value & ((1 << 2) | (1 << 4) | (1 << 10)));
            }
            0x18 => { // APB2ENR
                let mut r = self.apb2enr & !((1 << 8) | (1 << 9) | (1 << 0) | (1 << 12) | (1 << 4));
                if value & (1 << 9) != 0 { r |= 1 << 8; }
                if value & (1 << 10) != 0 { r |= 1 << 9; }
                if value & (1 << 11) != 0 { r |= 1 << 0; }
                if value & (1 << 12) != 0 { r |= 1 << 12; }
                if value & (1 << 14) != 0 { r |= 1 << 4; }
                self.apb2enr = r;
                self.ahb1enr = (self.ahb1enr & !0x1F) | ((value >> 2) & 0x1F);
                self.f1_store.insert(offset, value & 1);
            }
            0x1C => { // APB1ENR
                let m = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 14) | (1 << 15)
                    | (1 << 17) | (1 << 18) | (1 << 21) | (1 << 22) | (1 << 25)
                    | (1 << 27) | (1 << 28) | (1 << 29);
                let mut r = (self.apb1enr & !m & !(1 << 11)) | (value & m);
                if value & (1 << 6) != 0 { r |= 1 << 11; }
                self.apb1enr = r;
                self.f1_store.insert(offset, value & (1 << 23));
            }
            0x20 => { // BDCR (F1 seats == canonical low bits; LSE settle as F4)
                self.bdcr = value & 0x0000_C307;
                self.stamp_lse(value & 1 != 0);
                // BDRST (bit 16, self-clearing): reset the backup
                // domain — BKP registers and the F1 RTC counter block
                // (RM0008 §7.1.3). Cross-slot scan with try_borrow:
                // this RCC slot is mutably borrowed right now, the
                // BKP/RTC slots are different RefCells.
                if value & (1 << 16) != 0 {
                    for slot in &sys.p.peripherals {
                        if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
                            let any = b.as_any_mut();
                            if let Some(bk) = any.downcast_mut::<crate::peripherals::bkp::Bkp>() {
                                bk.backup_domain_reset();
                            } else if let Some(rt) = any.downcast_mut::<crate::peripherals::rtc_f1::RtcF1>() {
                                rt.backup_domain_reset();
                            }
                        }
                    }
                }
            }
            0x24 => { // CSR (F1 seats == canonical; RMVF@24; LSI settle as F4)
                self.csr = value & 0x0C00_003F;
                if value & (1 << 24) != 0 { clear_watchdog_reset_flags(); }
                self.stamp_lsi(value & 1 != 0);
            }
            _ => {}
        }
    }

    fn f3_store_get(&self, off: u32) -> u32 { self.f3_store.get(&off).copied().unwrap_or(0) }

    /// F3 CFGR mask for F3-only bits kept at F3 positions:
    /// PLLSRC[16:15], PLLXTPRE17, PLLMUL[21:18], USBPRES22, I2SSRC23,
    /// MCO[26:24], MCOF28. (Unlike F1, ADCPRE lives in CFGR2 on F3.)
    const F3_CFGR_EXTRA_MASK: u32 = (0x3 << 15) | (1 << 17) | (0xF << 18)
        | (1 << 22) | (1 << 23) | (0x7 << 24) | (1 << 28);

    fn f3_read(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => self.build_cr(), // F3 CR positions == F4 CR positions
            0x04 => (self.cfgr_with_sws() & 0x3FFF) | self.f3_cfgr_extra,
            0x08 => { // CIR: flags[4:0] + CSSF@7 + enables[12:8] (as F1)
                (self.cir & 0x1F) | (if self.cssf { 1 << 7 } else { 0 }) | (self.cir & 0x1F00)
            }
            0x0C => { // APB2RSTR: SYSCFG store; TIM1/SPI1/TIM8/USART1 canon; TIM15-17 store
                let mut v = self.f3_store_get(offset) & ((1 << 0) | (0x7 << 16));
                if self.apb2rstr & (1 << 0) != 0 { v |= 1 << 11; }  // TIM1
                if self.apb2rstr & (1 << 12) != 0 { v |= 1 << 12; } // SPI1
                if self.apb2rstr & (1 << 1) != 0 { v |= 1 << 13; }  // TIM8
                if self.apb2rstr & (1 << 4) != 0 { v |= 1 << 14; }  // USART1
                v
            }
            0x10 => self.f3_store_get(offset), // APB1RSTR verbatim (seats == F4)
            0x14 => { // AHBENR: DMA1/2 + GPIO + CRC canon; SRAM/FLITF/FMC/TSC/ADC verbatim
                let mut v = self.f3_store_get(offset)
                    & ((1 << 2) | (1 << 4) | (1 << 5) | (1 << 24) | (1 << 28) | (1 << 29));
                if self.ahb1enr & (1 << 21) != 0 { v |= 1 << 0; }  // DMA1EN
                if self.ahb1enr & (1 << 22) != 0 { v |= 1 << 1; }  // DMA2EN
                if self.ahb1enr & (1 << 12) != 0 { v |= 1 << 6; }  // CRCEN
                v |= ((self.ahb1enr & 0x7F) << 17);                // IOPA-G -> canon 0-6
                if self.ahb1enr & (1 << 7) != 0 { v |= 1 << 16; }  // IOPH -> canon 7
                v
            }
            0x18 => { // APB2ENR: SYSCFG + TIM15-17 store; TIM1/SPI1/TIM8/USART1 canon
                let mut v = self.f3_store_get(offset) & ((1 << 0) | (0x7 << 16));
                if self.apb2enr & (1 << 0) != 0 { v |= 1 << 11; }  // TIM1EN
                if self.apb2enr & (1 << 12) != 0 { v |= 1 << 12; } // SPI1EN
                if self.apb2enr & (1 << 1) != 0 { v |= 1 << 13; }  // TIM8EN
                if self.apb2enr & (1 << 4) != 0 { v |= 1 << 14; }  // USART1EN
                v
            }
            0x1C => self.f3_store_get(offset), // APB1ENR verbatim (seats == F4)
            0x20 => self.build_bdcr(),
            0x24 => self.csr_with_lsi(self.csr) | ((iwdg_reset_flag() as u32) << 29) | ((wwdg_reset_flag() as u32) << 30),
            0x34 => { // CR2 (F0 only, has_hsi48): HSI48RDY@17 composes from HSI48ON@16
                let v = self.f3_store_get(offset);
                if self.has_hsi48 {
                    (v & !(1 << 17)) | (((v >> 16) & 1) << 17)
                } else { v }
            }
            _ => self.f3_store_get(offset), // AHBRSTR/CFGR2/CFGR3 verbatim
        }
    }

    fn f3_write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => self.write_cr_canon(value),
            0x04 => {
                self.f3_cfgr_extra = value & Self::F3_CFGR_EXTRA_MASK;
                self.cfgr = (self.cfgr & !0x3FFF) | (value & 0x3FFF);
                self.publish_mco();
            }
            0x08 => { // CIR: CSSC23 clears CSSF; enables replace; flags preserved
                if value & (1 << 23) != 0 { self.cssf = false; }
                self.cir = (self.cir & 0x1F) | (value & 0x1F00);
            }
            0x0C => { // APB2RSTR
                let mut r = self.apb2rstr & !((1 << 0) | (1 << 12) | (1 << 1) | (1 << 4));
                if value & (1 << 11) != 0 { r |= 1 << 0; }
                if value & (1 << 12) != 0 { r |= 1 << 12; }
                if value & (1 << 13) != 0 { r |= 1 << 1; }
                if value & (1 << 14) != 0 { r |= 1 << 4; }
                self.apb2rstr = r;
                self.f3_store.insert(offset, value & ((1 << 0) | (0x7 << 16)));
            }
            0x10 => { // APB1RSTR verbatim
                self.f3_store.insert(offset, value);
                self.apb1rstr = value;
            }
            0x14 => { // AHBENR
                let mut r = self.ahb1enr & !((1 << 21) | (1 << 22) | (1 << 12) | 0xFF);
                if value & 1 != 0 { r |= 1 << 21; }        // DMA1EN
                if value & (1 << 1) != 0 { r |= 1 << 22; } // DMA2EN
                if value & (1 << 6) != 0 { r |= 1 << 12; } // CRCEN
                r |= (value >> 17) & 0x7F;                 // IOPA-G -> canon 0-6
                if value & (1 << 16) != 0 { r |= 1 << 7; } // IOPH -> canon 7
                self.ahb1enr = r;
                self.f3_store.insert(offset, value
                    & ((1 << 2) | (1 << 4) | (1 << 5) | (1 << 24) | (1 << 28) | (1 << 29)));
            }
            0x18 => { // APB2ENR
                let mut r = self.apb2enr & !((1 << 0) | (1 << 12) | (1 << 1) | (1 << 4));
                if value & (1 << 11) != 0 { r |= 1 << 0; }
                if value & (1 << 12) != 0 { r |= 1 << 12; }
                if value & (1 << 13) != 0 { r |= 1 << 1; }
                if value & (1 << 14) != 0 { r |= 1 << 4; }
                self.apb2enr = r;
                self.f3_store.insert(offset, value & ((1 << 0) | (0x7 << 16)));
            }
            0x1C => { // APB1ENR verbatim
                self.f3_store.insert(offset, value);
                self.apb1enr = value;
            }
            0x20 => { // BDCR: LSEON/LSERDY/LSEBYP/LSEDRV/RTCSEL/RTCEN/BDRST + LSE settle
                self.bdcr = value & 0x0001_831F;
                self.stamp_lse(value & 1 != 0);
            }
            0x24 => { // CSR: LSION + RMVF action; reset flags preserved; LSI settle
                self.csr = (self.csr & 0xFC00_0000) | (value & 1);
                if value & (1 << 24) != 0 { clear_watchdog_reset_flags(); }
                self.stamp_lsi(value & 1 != 0);
            }
            _ => { // AHBRSTR/CFGR2/CFGR3 verbatim
                self.f3_store.insert(offset, value);
            }
        }
    }

    fn g0_store_get(&self, off: u32) -> u32 { self.g0_store.get(&off).copied().unwrap_or(0) }

    fn g0_read(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => self.build_cr(), // CR positions coincide with canonical
            0x08 => { // CFGR: SW[2:0] stored, SWS[5:3] mirrors SW (0 on injected failure)
                let sw = self.g0_cfgr & 0x7;
                let sws = if self.failed() != 0 { 0 } else { sw };
                (self.g0_cfgr & !0x3F) | sw | (sws << 3)
            }
            0x0C => self.g0_store_get(offset), // PLLCFGR verbatim
            0x5C => self.build_bdcr(), // BDCR seat (bits coincide with F4)
            0x60 => { // CSR: LSI live bits + reset flags remapped to G0 seats
                let c = self.csr_with_lsi(self.csr);
                let mut v = c & 0x3; // LSION@0 + live LSIRDY@1
                if c & (1 << 26) != 0 { v |= 1 << 25; } // PINRSTF (canon @26)
                if c & (1 << 27) != 0 { v |= 1 << 26; } // PWRONRSTF (canon PORRSTF @27)
                if c & (1 << 28) != 0 { v |= 1 << 27; } // SFTRSTF (canon @28)
                if iwdg_reset_flag() { v |= 1 << 28; }  // IWDGRSTF (canon @29)
                if wwdg_reset_flag() { v |= 1 << 29; }  // WWDGRSTF (canon @30)
                v
            }
            _ => self.g0_store_get(offset),
        }
    }

    fn g0_write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => self.write_cr_canon(value),
            0x08 => { // CFGR: verbatim store; canonical cfgr tracks SW low 2 bits
                self.g0_cfgr = value;
                self.cfgr = (self.cfgr & !0x3) | (value & 0x3);
                self.publish_mco();
            }
            0x0C => { // PLLCFGR verbatim (+ canonical mirror for freq math)
                self.g0_store.insert(offset, value);
                self.pllcfgr = value;
                self.publish_mco();
            }
            0x20 => { // CICR: w1c into the CIFR store
                let cur = self.g0_store_get(0x1C);
                self.g0_store.insert(0x1C, cur & !value);
            }
            0x5C => { // BDCR: LSEON/RTCSEL/RTCEN/BDRST + LSE settle (canon mask)
                self.bdcr = value & 0x0001_FF1F;
                self.stamp_lse(value & 1 != 0);
            }
            0x60 => { // CSR: LSION + RMVF (bit24) clears reset flags; flags preserved
                self.csr = (self.csr & 0xFC00_0000) | (value & 1);
                if value & (1 << 24) != 0 { clear_watchdog_reset_flags(); }
                self.stamp_lsi(value & 1 != 0);
            }
            _ => { // ICSCR/CRRCR/CIER/CIFR/RSTRs/ENRs/SMENRs/CCIPR verbatim
                self.g0_store.insert(offset, value);
            }
        }
    }

    fn l0_store_get(&self, off: u32) -> u32 { self.l0_store.get(&off).copied().unwrap_or(0) }

    /// L0 seats (see l0_layout): CR@0x00 composes RDY bits at L0
    /// positions (HSI16RDYF@2 from HSI16ON@0, MSIRDY@9 from MSION@8,
    /// HSERDY@17/PLLRDY@25 live settle windows via the canonical
    /// stamps); CFGR@0x0C SW/SWS mirror; CRRCR@0x08 HSI48RDY@1 from
    /// HSI48ON@0; CSR@0x50 verbatim store with LSIRDY@1/LSERDY@9
    /// composed live + reset flags overlaid at canonical positions
    /// (L0 CSR flag bits 26-30 coincide); all else verbatim.
    fn l0_read(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => {
                let mut v = self.l0_cr & ((1 << 0) | (1 << 1) | (1 << 3) | (1 << 4)
                    | (1 << 8) | (1 << 16) | (1 << 18) | (1 << 19) | (3 << 20) | (1 << 24));
                if self.l0_cr & 1 != 0 { v |= 1 << 2; }        // HSI16RDYF
                if self.l0_cr & (1 << 8) != 0 { v |= 1 << 9; } // MSIRDY
                if self.hse_rdy() { v |= 1 << 17; }            // HSERDY
                if self.pll_rdy() { v |= 1 << 25; }            // PLLRDY
                v
            }
            0x08 => { // CRRCR: HSI48RDY@1 composes from HSI48ON@0
                let v = self.l0_store_get(offset);
                (v & !(1 << 1)) | (((v & 1) as u32) << 1)
            }
            0x0C => { // CFGR: SW[1:0] stored, SWS[3:2] mirrors SW
                (self.l0_cfgr & !0xF) | ((self.l0_cfgr & 0x3) << 2) | (self.l0_cfgr & 0x3)
            }
            0x50 => { // CSR: stored enable/RTC fields + live LSIRDY@1 /
                      // LSERDY@9 + reset flags at canonical seats
                let mut v = self.l0_store_get(offset) & !((1 << 1) | (1 << 9));
                if self.lsi_rdy() { v |= 1 << 1; }
                if self.lse_rdy() { v |= 1 << 9; }
                v |= self.csr_with_lsi(self.csr) & (0x7F << 24);
                v
            }
            _ => self.l0_store_get(offset),
        }
    }

    fn l0_write(&mut self, offset: u32, value: u32) {
        match offset {
            0x00 => {
                self.l0_cr = value;
                // Canonical write stamps the HSE/PLL settle windows
                // (bits 16/24 coincide) and mirrors the raw CR into
                // the canonical field for hse_rdy/pll_rdy reads.
                self.write_cr_canon(value);
            }
            0x0C => { // CFGR: verbatim store; canonical cfgr mirrors
                      // SW + HPRE + PPRE1 (canonical positions coincide
                      // for those three fields on L0)
                self.l0_cfgr = value;
                self.cfgr = (self.cfgr & !0x1FF) | (value & 0x1FF);
                self.publish_mco();
            }
            0x18 => { // CICR: w1c into the CIFR store
                let cur = self.l0_store_get(0x14);
                self.l0_store.insert(0x14, cur & !value);
            }
            0x50 => { // CSR: LSION@0 -> LSI stamp; LSEON@8 -> LSE stamp;
                      // RMVF@23 clears reset flags; rest verbatim
                self.l0_store.insert(offset, value);
                self.csr = (self.csr & !1) | (value & 1);
                if value & (1 << 23) != 0 {
                    clear_watchdog_reset_flags();
                    self.csr &= !0x0C00_0000;
                }
                self.stamp_lsi(value & 1 != 0);
                self.stamp_lse(value & (1 << 8) != 0);
            }
            _ => { self.l0_store.insert(offset, value); }
        }
    }

    fn h7_store_get(&self, off: u32) -> u32 { self.h7_store.get(&off).copied().unwrap_or(0) }

    /// H7 CR read composition: canonical ON/live-RDY bits at H7
    /// positions (HSIRDY@2 always ready like canonical bit1; HSERDY@17
    /// and PLL1RDY@25 live from the settle windows; CSIRDY@8 and
    /// RC48RDY@13 follow their ON bits immediately; PLL2RDY@27 /
    /// PLL3RDY@29 follow PLL2ON/PLL3ON immediately — no settle window
    /// is modeled for PLL2/PLL3, documented here).
    fn h7_read_cr(&mut self) -> u32 {
        let c = self.build_cr();
        let mut v = self.h7_cr_extra
            & ((1 << 1) | (0x3 << 3) | (1 << 5) | (1 << 7) | (1 << 9) | (1 << 12) | (1 << 26) | (1 << 28));
        if c & (1 << 0) != 0 { v |= 1 << 0; }        // HSION (coincides)
        v |= 1 << 2;                                  // HSIRDY (H7 seat)
        if self.h7_cr_extra & (1 << 7) != 0 { v |= 1 << 8; }   // CSIRDY
        if self.h7_cr_extra & (1 << 12) != 0 { v |= 1 << 13; } // RC48RDY
        if c & (1 << 16) != 0 { v |= 1 << 16; }      // HSEON (coincides)
        if c & (1 << 17) != 0 { v |= 1 << 17; }      // HSERDY (live)
        if c & (1 << 18) != 0 { v |= 1 << 18; }      // HSEBYP (coincides)
        if c & (1 << 19) != 0 { v |= 1 << 19; }      // HSECSSON (coincides)
        if c & (1 << 24) != 0 { v |= 1 << 24; }      // PLL1ON (coincides)
        if c & (1 << 25) != 0 { v |= 1 << 25; }      // PLL1RDY (live)
        if self.h7_cr_extra & (1 << 26) != 0 { v |= 1 << 27; } // PLL2RDY
        if self.h7_cr_extra & (1 << 28) != 0 { v |= 1 << 29; } // PLL3RDY
        v
    }

    fn h7_write_cr(&mut self, v: u32) {
        self.h7_cr_extra = v
            & ((1 << 1) | (0x3 << 3) | (1 << 5) | (1 << 7) | (1 << 9) | (1 << 12) | (1 << 26) | (1 << 28));
        let mut canon = self.cr & 0x0000_FFF8; // preserve HSITRIM/HSICAL
        if v & (1 << 0) != 0 { canon |= 1 << 0; }       // HSION
        if v & (1 << 16) != 0 { canon |= 1 << 16; }     // HSEON
        if v & (1 << 18) != 0 { canon |= 1 << 18; }     // HSEBYP
        if v & (1 << 19) != 0 { canon |= 1 << 19; }     // HSECSSON
        if v & (1 << 24) != 0 { canon |= 1 << 24; }     // PLL1ON
        self.write_cr_canon(canon);
    }

    /// H7 CFGR read: SW[2:0] stored verbatim in h7_cfgr_extra[2:0];
    /// SWS mirrors SW (3 bits at [5:3]; 0 while a failure is injected,
    /// the canonical CSS fallback law). All bits >= 6 verbatim.
    fn h7_read_cfgr(&self) -> u32 {
        let sw = self.h7_cfgr_extra & 0x7;
        let sws = if self.failed() != 0 { 0 } else { sw };
        (self.h7_cfgr_extra & !0x7) | sw | (sws << 3)
    }

    fn h7_read(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => self.h7_read_cr(),
            0x10 => self.h7_read_cfgr(),
            0x70 => self.build_bdcr(),  // BDCR seat coincides with F4
            0x74 => self.csr_with_lsi(self.csr) & 0x3, // CSR: LSION@0 + live LSIRDY@1 (H7 SVD)
            _ => self.h7_store_get(offset),
        }
    }

    fn h7_write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => self.h7_write_cr(value),
            0x10 => {
                self.h7_cfgr_extra = value;
                // Canonical compose where seats coincide: SW low 2 bits
                // and RTCPRE (H7 [13:8] -> canonical [20:16], low 5).
                // MCO fields are NOT composed/published: H7 MCO1SEL/
                // MCO2SEL encodings differ from canonical MCO1/MCO2.
                self.cfgr = (self.cfgr & !((0x3) | (0x1F << 16)))
                    | (value & 0x3)
                    | (((value >> 8) & 0x1F) << 16);
            }
            0x70 => { // BDCR seats coincide; mask widens to H7 LSEDRV/CSS bits
                self.bdcr = value & 0x0001_837F;
                self.stamp_lse(value & 1 != 0);
            }
            0x74 => { // CSR: LSION@0 with the canonical LSI settle (LSIRDY@1)
                self.csr = value & 1;
                self.stamp_lsi(value & 1 != 0);
            }
            // AHB4ENR: verbatim + GPIO bits 0-8 mirror into canonical
            // ahb1enr (GPIOA-I positions coincide).
            0xE0 => {
                self.h7_store.insert(offset, value);
                self.ahb1enr = (self.ahb1enr & !0x1FF) | (value & 0x1FF);
            }
            // APB1LENR/APB2ENR: verbatim + canonical field mirror (the
            // shared-peripheral bit maps coincide with canonical
            // apb1enr/apb2enr on H7 — TIM2-7@0-5, USART2@17, I2C1@21,
            // TIM1@0, USART1@4, SPI1@12, ...).
            0xE8 => { self.h7_store.insert(offset, value); self.apb1enr = value; }
            0xF0 => { self.h7_store.insert(offset, value); self.apb2enr = value; }
            _ => { self.h7_store.insert(offset, value); }
        }
    }

    /// U5 seats (see u5_layout): CR@0x00 and CFGR1@0x1C reuse the WB
    /// bit composition; PLL1CFGR@0x28 stores canonical; all else
    /// verbatim (ICSCR/CFGR2/3/PLL2/3/DIVR/FRACR/enables — canonical
    /// enable gating is not fed from U5 seats, documented residual).
    /// U5 CR composition (RM0456 / stm32u585.svd RCC_CR): the MSI
    /// group seats differ from WB55 — MSISON@0, MSIKERON@1 (stored),
    /// MSISRDY@2 (live from MSISON), MSIPLLEN@3, MSIKON@4,
    /// MSIKRDY@5 (live from MSIKON); HSI48ON@12 -> HSI48RDY@13 live.
    /// wb_read_cr composes MSIRDY@1 + HSIKERDY@12 (WB55 seats), which
    /// left Zephyr's U5 clock init polling MSISRDY forever (TF-M NS
    /// probe, 2026-12-14). U5-only satellite over the WB compose;
    /// WB55/H7 paths untouched.
    fn u5_read_cr(&mut self) -> u32 {
        let mut v = self.wb_read_cr();
        // U5-only seat fixes over the WB compose (bisected on the TF-M
        // NS probe, 2026-12-14): MSIKERON@1 is stored (the WB compose
        // puts MSIRDY there), MSISRDY@2 is live from MSISON,
        // HSI48RDY@13 is live from HSI48ON. MSIKRDY@5 and the
        // HSI48ON@12 readback deliberately keep the WB behavior
        // (stored bit5 / HSI-ready compose at 12) — TF-M S init is
        // proven against exactly this shape; a fuller U5 compose
        // (bit5 live, bit12 stored-only) is a documented residual.
        v &= !((1 << 1) | (1 << 2));
        if self.wb_cr_hi & (1 << 1) != 0 { v |= 1 << 1; }           // MSIKERON (stored)
        if self.wb_cr_hi & (1 << 0) != 0 { v |= 1 << 2; }           // MSISRDY
        if self.wb_cr_hi & (1 << 12) != 0 { v |= 1 << 13; }         // HSI48RDY
        v
    }

    fn u5_write_cr(&mut self, v: u32) {
        self.wb_write_cr(v);
        // MSIKERON@1: dropped by the WB write mask; U5 stores it.
        if v & (1 << 1) != 0 { self.wb_cr_hi |= 1 << 1; }
    }

    fn u5_read(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => self.u5_read_cr(),
            0x1C => self.wb_read_cfgr(),
            0x28 => self.pllcfgr,
            // BDCR@0xF0 (RM0454): canonical low bits via build_bdcr
            // (LSERDY@1 live), U5 hi bits in wb_bdcr_hi (LSEDRV/LSECSS/
            // LSESYSEN/LSCO/LSION@26/LSIPREDIV@28), LSIRDY@27 composed
            // from the LSI settle stamp (LSI lives in BDCR on U5, not
            // CSR), LSESYSRDY@11 follows LSERDY. HAL OscConfig polls
            // LSERDY/LSIRDY here and timed out into Error_Handler
            // against verbatim storage (TF-M probe, 2026-12-14).
            0xF0 => {
                let mut v = self.build_bdcr() | self.wb_bdcr_hi;
                let lsi_rdy = self.wb_bdcr_hi & (1 << 26) != 0
                    && self.lsi_on_inst != u64::MAX
                    && self.now().wrapping_sub(self.lsi_on_inst) > 200;
                if lsi_rdy { v |= 1 << 27; } else { v &= !(1 << 27); }
                if self.lse_rdy() { v |= 1 << 11; } else { v &= !(1 << 11); }
                v
            }
            // CSR@0xF4: SFTRSTF@28 + watchdog flags @29/30 (csr_with_lsi
            // composition minus its CSR-resident LSI bits), MSIKSRANGE/
            // MSISSRANGE mirror the CR MSIRANGE select (wb precedent).
            0xF4 => {
                let msirange = (self.wb_cr_hi >> 4) & 0xF;
                (self.csr_with_lsi(self.csr) & !0x3 & !(0xFu32 << 8) & !((3u32) << 29))
                    | (msirange << 8) | (msirange << 12)
                    | ((crate::system::iwdg_reset_flag() as u32) << 29)
                    | ((crate::system::wwdg_reset_flag() as u32) << 30)
            }
            // Default arm also lands the ENR/SMEN offsets: NS reads
            // RAZ the MPCBB-clock-secure SRAM bits (§11.5.1).
            _ => self.wb_store_get(offset) & !self.sram_clock_mask(offset),
        }
    }

    fn u5_write(&mut self, offset: u32, value: u32) {
        match offset {
            0x00 => self.u5_write_cr(value),
            0x1C => self.wb_write_cfgr(value),
            0x28 => { self.pllcfgr = value & 0x7F7F_FFFF; self.publish_mco(); }
            0xF0 => {
                self.bdcr = value & 0x0001_8305;
                self.wb_bdcr_hi = value & ((0x3 << 3) | (1 << 5) | (1 << 6) | (1 << 7)
                    | (1 << 24) | (1 << 25) | (1 << 26) | (1 << 28));
                self.stamp_lse(value & 1 != 0);
                self.stamp_lsi(value & (1 << 26) != 0);
            }
            // CSR: RMVF@23 clears the reset-cause flags (silicon w1c);
            // every other CSR bit is read-only status on U5.
            0xF4 => {
                if value & (1 << 23) != 0 { crate::system::clear_watchdog_reset_flags(); }
            }
            // NS writes to MPCBB-clock-secure SRAM bits are ignored
            // (§11.5.1): preserve the stored masked bits.
            _ => {
                let m = self.sram_clock_mask(offset);
                let v = (value & !m) | (self.wb_store_get(offset) & m);
                self.wb_store.insert(offset, v);
            }
        }
    }

    fn wb_read(&mut self, offset: u32) -> u32 {
        // WB0 ENR/RSTR seats (stm32wb09.svd: AHBENR@0x50 APB0ENR@0x54
        // APB1ENR@0x58 APB2ENR@0x60; AHBRSTR@0x30 APB0RSTR@0x34
        // APB1RSTR@0x38 APB2RSTR@0x40) carry WB0-only enable bits the
        // WB55 compose arms below would mask away — verbatim store
        // (storage-only is the honest WB0 contract: no enable bit
        // gates a modeled peripheral on any map).
        if self.wb0_layout && matches!(offset, 0x30 | 0x34 | 0x38 | 0x40 | 0x50 | 0x54 | 0x58 | 0x60) {
            return self.wb_store_get(offset);
        }
        // U0 ENR/RSTR seats (see u0_layout): verbatim store — the WB
        // compose arms below would mask U0-only enable bits.
        if self.u0_layout && matches!(offset, 0x28 | 0x2C | 0x38 | 0x40 | 0x48 | 0x4C | 0x58 | 0x60) {
            return self.wb_store_get(offset);
        }
        match offset {
            0x00 => self.wb_read_cr(),
            0x08 => self.wb_read_cfgr(),
            0x0C => self.pllcfgr,       // PLLCFGR
            0x10 => self.pllsai,        // PLLSAI1CFGR
            0x18 => { // CIER: shared IE bits at WB positions + extras
                let mut v = self.wb_cier_extra;
                if self.cir & (1 << 8) != 0 { v |= 1 << 0; }   // LSI1RDYIE
                if self.cir & (1 << 9) != 0 { v |= 1 << 1; }   // LSERDYIE
                if self.cir & (1 << 10) != 0 { v |= 1 << 3; }  // HSIRDYIE
                if self.cir & (1 << 11) != 0 { v |= 1 << 4; }  // HSERDYIE
                if self.cir & (1 << 12) != 0 { v |= 1 << 5; }  // PLLRDYIE
                v
            }
            0x1C => { // CIFR read-only flags
                let mut v = self.wb_cifr_extra;
                if self.cir & (1 << 0) != 0 { v |= 1 << 0; }
                if self.cir & (1 << 1) != 0 { v |= 1 << 1; }
                if self.cir & (1 << 2) != 0 { v |= 1 << 3; }
                if self.cir & (1 << 3) != 0 { v |= 1 << 4; }
                if self.cir & (1 << 4) != 0 { v |= 1 << 5; }
                if self.cssf { v |= 1 << 8; } // HSECSSF
                v
            }
            // AHB1RSTR: DMA1 wb0<-canon21, CRC wb12<-canon12, rest store.
            // L4: verbatim store rides under the canon compose.
            0x28 => {
                let mut v = self.wb_store_get(offset) & ((1 << 2) | (1 << 16));
                if self.ahb1rstr & (1 << 21) != 0 { v |= 1 << 0; }
                if self.ahb1rstr & (1 << 12) != 0 { v |= 1 << 12; }
                if self.l4_layout { v |= self.wb_store_get(offset); }
                v
            }
            // AHB2RSTR: GPIO bits 0,1,2,4,7 at canonical positions (ahb1rstr);
            // L4 carries GPIOF/G too (bits 5/6).
            0x2C => {
                if self.l4_layout {
                    self.wb_store_get(offset) | (self.ahb1rstr & 0xFF)
                } else {
                    self.ahb1rstr & 0x97
                }
            }
            0x30 => self.ahb3rstr, // AHB3RSTR verbatim
            0x38 => { // APB1RSTR1: TIM2@0, SPI2@14, I2C1@21, LPTIM1@31 (canon bits same)
                let mut v = self.apb1rstr & ((1 << 0) | (1 << 14) | (1 << 21) | (1 << 31));
                if self.l4_layout { v |= self.wb_store_get(offset); }
                v
            }
            0x40 => { // APB2RSTR: ADC@9, TIM1@11<-canon0, SPI1@12, USART1@14<-canon4
                let mut v = self.apb2rstr & ((1 << 9) | (1 << 12));
                if self.apb2rstr & (1 << 0) != 0 { v |= 1 << 11; }
                if self.apb2rstr & (1 << 4) != 0 { v |= 1 << 14; }
                if self.l4_layout { v |= self.wb_store_get(offset); }
                v
            }
            0x48 => { // AHB1ENR: DMA1 wb0<-canon21, CRC wb12, rest store
                let mut v = self.wb_store_get(offset) & ((1 << 2) | (1 << 16));
                if self.ahb1enr & (1 << 21) != 0 { v |= 1 << 0; }
                if self.ahb1enr & (1 << 12) != 0 { v |= 1 << 12; }
                if self.l4_layout { v |= self.wb_store_get(offset); }
                v
            }
            // AHB2ENR GPIOA-H at canonical bits (L4: bits 0-7 verbatim).
            0x4C => {
                if self.l4_layout {
                    self.wb_store_get(offset) | (self.ahb1enr & 0xFF)
                } else {
                    self.ahb1enr & 0x97
                }
            }
            0x50 => self.wb_store_get(offset), // AHB4ENR (WB) / AHB3ENR (L4) verbatim
            0x58 => { // APB1ENR1: TIM2@0, RTCAPB@10 store, WWDG@11, SPI2@14,
                // USART2-5@17..20 store (G474/WB55 seats), I2C1@21, LPTIM1@31 store
                let mut v = self.apb1enr & ((1 << 0) | (1 << 11) | (1 << 14) | (1 << 21));
                v |= self.wb_store_get(offset) & ((1 << 10) | (0xF << 17) | (1 << 31));
                if self.l4_layout { v |= self.wb_store_get(offset); }
                v
            }
            0x60 => { // APB2ENR: ADC@9<-canon8, TIM1@11<-canon0, SPI1@12, USART1@14<-canon4
                let mut v = self.apb2enr & (1 << 12);
                if self.apb2enr & (1 << 8) != 0 { v |= 1 << 9; }
                if self.apb2enr & (1 << 0) != 0 { v |= 1 << 11; }
                if self.apb2enr & (1 << 4) != 0 { v |= 1 << 14; }
                if self.l4_layout {
                    v |= self.wb_store_get(offset)
                        & !((1 << 9) | (1 << 11) | (1 << 12) | (1 << 14));
                }
                v
            }
            0x68 => self.ahb1lpenr & !self.sram_clock_mask(offset), // AHB1SMENR
            0x6C => self.ahb2lpenr & !self.sram_clock_mask(offset), // AHB2SMENR
            0x78 => self.apb1lpenr, // APB1SMENR1
            0x80 => self.apb2lpenr, // APB2SMENR
            0x90 => { // BDCR: shared bits at canonical positions + WB-only hi;
                      // L4: verbatim store with the live LSERDY bit (§ wb_write)
                if self.l4_layout {
                    let mut v = self.wb_store_get(offset);
                    if self.lse_rdy() { v |= 1 << 1; } else { v &= !(1 << 1); }
                    v
                } else {
                    self.build_bdcr() | self.wb_bdcr_hi
                }
            }
            // CSR: watchdog reset flags at F4/WB bits 29/30; on L4 they
            // sit at WWDGRSTF@26 / IWDGRSTF@27 (RM0394 RCC_CSR).
            // MSISRANGE[11:8] mirrors the CR MSIRANGE select (silicon
            // reset 6): SystemCoreClockUpdate reads the range from CSR
            // when MSIRGSEL=0 — a 0 here made L432 Arduino compute a
            // 100 kHz SystemCoreClock, shrinking every HAL tick poll
            // window 40x below the PLLRDY settle (OscConfig timeout).
            0x94 => {
                let msirange_mirror = ((self.wb_cr_hi >> 4) & 0xF) << 8;
                if self.l4_layout {
                    (self.csr_with_lsi(self.csr) & !((3u32) << 29) & !(0xFu32 << 8))
                        | msirange_mirror
                        | ((iwdg_reset_flag() as u32) << 27)
                        | ((wwdg_reset_flag() as u32) << 26)
                } else {
                    (self.csr_with_lsi(self.csr) & !(0xFu32 << 8))
                        | msirange_mirror
                        | ((iwdg_reset_flag() as u32) << 29) | ((wwdg_reset_flag() as u32) << 30)
                }
            }
            // CRRCR (G4/L432/WB55 @0x98 — gated on has_hsi48 so L476
            // keeps the verbatim/reserved law): HSI48ON@0 and
            // HSI48CAL@7 store; HSI48RDY@1 composes from ON (immediate,
            // the wb_read_cr MSIRDY/PLLSAI1RDY precedent).
            0x98 => {
                let v = self.wb_store_get(offset);
                if self.has_hsi48 {
                    (v & !(1 << 1)) | (((v & 1) as u32) << 1)
                } else { v }
            }
            _ => self.wb_store_get(offset),
        }
    }

    fn wb_write(&mut self, sys: &System, offset: u32, value: u32) {
        // WB0 ENR/RSTR verbatim store (see wb_read).
        if self.wb0_layout && matches!(offset, 0x30 | 0x34 | 0x38 | 0x40 | 0x50 | 0x54 | 0x58 | 0x60) {
            self.wb_store.insert(offset, value);
            return;
        }
        // U0 ENR/RSTR verbatim store (see wb_read).
        if self.u0_layout && matches!(offset, 0x28 | 0x2C | 0x38 | 0x40 | 0x48 | 0x4C | 0x58 | 0x60) {
            self.wb_store.insert(offset, value);
            return;
        }
        match offset {
            0x00 => self.wb_write_cr(value),
            0x08 => self.wb_write_cfgr(value),
            0x0C => { self.pllcfgr = value & 0x7F7F_FFFF; self.publish_mco(); }
            0x10 => self.pllsai = value,
            0x18 => { // CIER
                self.wb_cier_extra = value & ((1 << 2) | (1 << 6) | (1 << 9) | (1 << 10) | (1 << 11));
                let mut cir = 0u32;
                if value & (1 << 0) != 0 { cir |= 1 << 8; }
                if value & (1 << 1) != 0 { cir |= 1 << 9; }
                if value & (1 << 3) != 0 { cir |= 1 << 10; }
                if value & (1 << 4) != 0 { cir |= 1 << 11; }
                if value & (1 << 5) != 0 { cir |= 1 << 12; }
                self.cir = cir;
                self.maybe_pend_css(sys);
            }
            0x1C => { /* CIFR read-only */ }
            0x20 => { // CICR w1c (WB flag positions -> canonical cir bits)
                if value & (1 << 0) != 0 { self.cir &= !(1 << 0); }
                if value & (1 << 1) != 0 { self.cir &= !(1 << 1); }
                if value & (1 << 3) != 0 { self.cir &= !(1 << 2); }
                if value & (1 << 4) != 0 { self.cir &= !(1 << 3); }
                if value & (1 << 5) != 0 { self.cir &= !(1 << 4); }
                if value & (1 << 8) != 0 { self.cssf = false; }
                self.wb_cifr_extra &= !(value & ((1 << 2) | (1 << 6) | (1 << 10) | (1 << 11)));
            }
            0x28 => { // AHB1RSTR
                let mut r = self.ahb1rstr & !((1 << 21) | (1 << 12));
                if value & 1 != 0 { r |= 1 << 21; }
                if value & (1 << 12) != 0 { r |= 1 << 12; }
                self.ahb1rstr = r;
                self.wb_store.insert(offset, if self.l4_layout { value } else { value & ((1 << 2) | (1 << 16)) });
            }
            0x2C => { // AHB2RSTR GPIO bits -> canonical ahb1rstr bits 0,1,2,4,7
                let m = if self.l4_layout { 0xFF } else { 0x97 };
                self.ahb1rstr = (self.ahb1rstr & !m) | (value & m);
                if self.l4_layout { self.wb_store.insert(offset, value); }
            }
            0x30 => self.ahb3rstr = value,
            0x38 => { // APB1RSTR1 -> canonical apb1rstr bits 0,14,21,31
                let m = (1 << 0) | (1 << 14) | (1 << 21) | (1 << 31);
                self.apb1rstr = (self.apb1rstr & !m) | (value & m);
                if self.l4_layout { self.wb_store.insert(offset, value); }
            }
            0x40 => { // APB2RSTR
                let mut r = self.apb2rstr & !((1 << 9) | (1 << 12) | (1 << 0) | (1 << 4));
                if value & (1 << 9) != 0 { r |= 1 << 9; }
                if value & (1 << 11) != 0 { r |= 1 << 0; }
                if value & (1 << 12) != 0 { r |= 1 << 12; }
                if value & (1 << 14) != 0 { r |= 1 << 4; }
                self.apb2rstr = r;
                if self.l4_layout { self.wb_store.insert(offset, value); }
            }
            0x48 => { // AHB1ENR
                let mut r = self.ahb1enr & !((1 << 21) | (1 << 12));
                if value & 1 != 0 { r |= 1 << 21; }
                if value & (1 << 12) != 0 { r |= 1 << 12; }
                self.ahb1enr = r;
                self.wb_store.insert(offset, if self.l4_layout { value } else { value & ((1 << 2) | (1 << 16)) });
            }
            0x4C => { // AHB2ENR GPIO -> canonical ahb1enr bits 0,1,2,4,7
                let m = if self.l4_layout { 0xFF } else { 0x97 };
                self.ahb1enr = (self.ahb1enr & !m) | (value & m);
                if self.l4_layout { self.wb_store.insert(offset, value); }
            }
            0x50 => { // AHB4ENR: verbatim store + canon ahb3enr + RNGEN->ahb2enr.6
                self.wb_store.insert(offset, value);
                self.ahb3enr = value;
                if value & (1 << 18) != 0 { self.ahb2enr |= 1 << 6; }
                else { self.ahb2enr &= !(1 << 6); }
            }
            0x58 => { // APB1ENR1
                let m = (1 << 0) | (1 << 11) | (1 << 14) | (1 << 21);
                self.apb1enr = (self.apb1enr & !m) | (value & m);
                self.wb_store.insert(offset, if self.l4_layout { value } else { value & ((1 << 10) | (0xF << 17) | (1 << 31)) });
                // L4-only APB1ENR1 enables whose canon APB1ENR positions
                // coincide (TIM3@1, TIM4@2, TIM5@3, TIM6@4, TIM7@5,
                // SPI2@14, SPI3@15, USART2@17, USART3@18, I2C2@22,
                // I2C3@23): mirror straight so is_peripheral_enabled
                // gate queries answer on L4 maps too.
                if self.l4_layout {
                    let lm: u32 = (0x3F << 1) | (1 << 14) | (1 << 15) | (1 << 17)
                        | (1 << 18) | (1 << 22) | (1 << 23);
                    self.apb1enr = (self.apb1enr & !lm) | (value & lm);
                }
            }
            0x60 => { // APB2ENR
                let mut r = self.apb2enr & !((1 << 8) | (1 << 0) | (1 << 12) | (1 << 4));
                if value & (1 << 9) != 0 { r |= 1 << 8; }
                if value & (1 << 11) != 0 { r |= 1 << 0; }
                if value & (1 << 12) != 0 { r |= 1 << 12; }
                if value & (1 << 14) != 0 { r |= 1 << 4; }
                self.apb2enr = r;
                if self.l4_layout { self.wb_store.insert(offset, value); }
            }
            0x68 => { // AHB1SMENR: NS write to clock-secure bit ignored
                let m = self.sram_clock_mask(offset);
                self.ahb1lpenr = (value & !m) | (self.ahb1lpenr & m);
            }
            0x6C => {
                let m = self.sram_clock_mask(offset);
                self.ahb2lpenr = (value & !m) | (self.ahb2lpenr & m);
            }
            0x78 => self.apb1lpenr = value,
            0x80 => self.apb2lpenr = value,
            0x90 => { // BDCR (shared bits canonical; settle logic as F4 arm)
                self.wb_bdcr_hi = value & ((0x3 << 3) | (1 << 5) | (1 << 6) | (1 << 24) | (1 << 25));
                self.bdcr = value & 0x0001_8305;
                if self.l4_layout { self.wb_store.insert(offset, value); }
                self.stamp_lse(value & 1 != 0);
            }
            0x94 => { // CSR: RMVF@23 (F4@24); LSI1ON@0 settle like F4 arm
                self.csr = (self.csr & 0xF200_0000) | (value & 0x0001_7F0F);
                if value & (1 << 23) != 0 { clear_watchdog_reset_flags(); }
                self.stamp_lsi(value & 1 != 0);
            }
            _ => { self.wb_store.insert(offset, value); }
        }
    }
}

impl Peripheral for Rcc {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        if self.h7_layout { return self.h7_read(offset); }
        // h5 ahead of g0: an H5-content SVD also satisfies the G0
        // CRRCR predicate (excluded in mod.rs; belt-and-braces here).
        if self.h5_layout { return self.h5_read(offset); }
        if self.l0_layout { return self.l0_read(offset); }
        if self.g0_layout { return self.g0_read(offset); }
        if self.u5_layout { return self.u5_read(offset); }
        if self.wb_layout { return self.wb_read(offset); }
        if self.f3_layout { return self.f3_read(offset); }
        if self.f1_layout { return self.f1_read(offset); }
        match offset {
            0x00 => self.build_cr(),
            0x04 => self.pllcfgr,
            0x08 => self.cfgr_with_sws(),
            // CIR: stored enable/legacy-flag bits, CSSF (bit 23) live
            // from the CSS latch (see inject_failure).
            0x0C => self.cir | if self.cssf { 1 << 23 } else { 0 },
            0x10 => self.ahb1rstr, 0x14 => self.ahb2rstr, 0x18 => self.ahb3rstr,
            0x20 => self.apb1rstr, 0x24 => self.apb2rstr,
            0x30 => self.ahb1enr, 0x34 => self.ahb2enr, 0x38 => self.ahb3enr,
            0x40 => self.apb1enr, 0x44 => self.apb2enr,
            0x50 => self.ahb1lpenr, 0x54 => self.ahb2lpenr, 0x58 => self.ahb3lpenr,
            0x60 => self.apb1lpenr, 0x64 => self.apb2lpenr,
            0x70 => self.build_bdcr(),
            0x74 => self.csr_with_lsi(self.csr) | ((iwdg_reset_flag() as u32) << 29) | ((wwdg_reset_flag() as u32) << 30),
            0x80 => self.sscg, 0x84 => self.plli2scfgr, 0x88 => self.pllsai,
            0x8C => self.dckcfgr, 0x90 => self.ckgatenr, 0x94 => self.dckcfgr2,
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        if self.h7_layout { self.h7_write(_sys, offset, value); return; }
        if self.h5_layout { self.h5_write(offset, value); return; }
        if self.l0_layout { self.l0_write(offset, value); return; }
        if self.g0_layout { self.g0_write(_sys, offset, value); return; }
        if self.u5_layout { self.u5_write(offset, value); return; }
        if self.wb_layout { self.wb_write(_sys, offset, value); return; }
        if self.f3_layout { self.f3_write(_sys, offset, value); return; }
        if self.f1_layout { self.f1_write(_sys, offset, value); return; }
        match offset {
            0x00 => self.write_cr_canon(value),
            0x04 => { self.pllcfgr = value & 0x7F7F_FFFF; self.publish_mco(); }
            // Mask preserves every MCO field (MCO2[31:30], MCO2PRE[29:27],
            // MCO1PRE[26:24], I2SSRC[23], MCO1[22:21]) — the prior
            // 0xFD7FFFFC dropped I2SSRC bit23 and MCO1PRE bit25 on store,
            // and a first fix attempt (0xFFBFFFFC) still dropped MCO1
            // bit22. Only SW[1:0] is special-cased (re-added below);
            // SWS[3:2] is computed on read by cfgr_with_sws.
            0x08 => { self.cfgr = (value & 0xFFFF_FFFC) | (value & 0x3); self.publish_mco(); }
            // CIR: CSSF (bit 23) is w1c — writing 1 clears the latch;
            // all other bits store verbatim (existing semantics:
            // enables + legacy ready-flag bits are firmware-owned).
            // Writing CSSIE=1 while CSSF is latched pends RCC IRQ.
            0x0C => {
                if value & (1 << 23) != 0 { self.cssf = false; }
                self.cir = value & !(1 << 23);
                self.maybe_pend_css(_sys);
            }
            0x10 => self.ahb1rstr = value, 0x14 => self.ahb2rstr = value, 0x18 => self.ahb3rstr = value,
            0x20 => self.apb1rstr = value, 0x24 => self.apb2rstr = value,
            0x30 => self.ahb1enr = value, 0x34 => self.ahb2enr = value, 0x38 => self.ahb3enr = value,
            0x40 => self.apb1enr = value, 0x44 => self.apb2enr = value,
            0x50 => self.ahb1lpenr = value, 0x54 => self.ahb2lpenr = value, 0x58 => self.ahb3lpenr = value,
            0x60 => self.apb1lpenr = value, 0x64 => self.apb2lpenr = value,
            0x70 => {
                self.bdcr = value & 0x0001_FF1F;
                self.stamp_lse(value & 1 != 0);
            }
            0x74 => {
                self.csr = value & 0x0C00_003F;
                // RMVF (bit 24): write-1-to-clear all reset-status flags.
                if value & (1 << 24) != 0 { clear_watchdog_reset_flags(); }
                self.stamp_lsi(value & 1 != 0);
            }
            0x80 => self.sscg = value,
            0x84 => { self.plli2scfgr = value; self.publish_mco(); }
            0x88 => self.pllsai = value,
            0x8C => self.dckcfgr = value & 0x001F_FF3F,
            0x90 => self.ckgatenr = value,
            0x94 => self.dckcfgr2 = value,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RCCB: u32 = 0x4002_3800;
    const CR: u32 = RCCB;
    const CFGR: u32 = RCCB + 0x08;
    const CIR: u32 = RCCB + 0x0C;

    fn setup() -> &'static crate::system::WasmSystem {
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        crate::sys()
    }

    fn wr(sys: &crate::system::System, addr: u32, v: u32) { sys.p.write(sys, addr, 4, v); }
    fn rd(sys: &crate::system::System, addr: u32) -> u32 { sys.p.read(sys, addr, 4) }

    // CSS law: HSE dies with HSEON+CSSON+CSSIE → CSSF (CIR bit 23) +
    // RCC IRQ5 pend + SWS HSI fallback; CIR bit23 w1c clears CSSF.
    #[test]
    fn cssf_set_pends_and_w1c_clears() {
        let sys = setup();
        wr(&sys, CFGR, 1); // SW=HSE
        wr(&sys, CR, (1 << 16) | (1 << 19)); // HSEON + CSSON
        wr(&sys, CIR, 1 << 24); // CSSIE
        sys.p.rcc_inject_failure(1, true);
        assert_ne!(rd(&sys, CIR) & (1 << 23), 0, "CSSF latched on HSE failure");
        assert!(sys.p.nvic.borrow().irq_pending(RCC_IRQ), "RCC IRQ pended with CSSIE");
        assert_eq!((rd(&sys, CFGR) >> 2) & 3, 0, "SWS fell back to HSI");
        wr(&sys, CIR, 1 << 23); // w1c CSSF
        assert_eq!(rd(&sys, CIR) & (1 << 23), 0, "CSSF cleared by CIR w1c");
    }

    // No CSSON → failure falls back but no CSSF, no pend.
    #[test]
    fn css_no_cssf_without_csson() {
        let sys = setup();
        wr(&sys, CR, 1 << 16); // HSEON only
        wr(&sys, CIR, 1 << 24); // CSSIE
        sys.p.rcc_inject_failure(1, true);
        assert_eq!(rd(&sys, CIR) & (1 << 23), 0, "no CSSF when CSSON=0");
        assert!(!sys.p.nvic.borrow().irq_pending(RCC_IRQ), "no pend when CSSON=0");
    }

    // No HSEON at failure → no CSSF (detector only runs on a live HSE).
    #[test]
    fn css_no_cssf_without_hseon() {
        let sys = setup();
        wr(&sys, CR, 1 << 19); // CSSON only
        wr(&sys, CIR, 1 << 24); // CSSIE
        sys.p.rcc_inject_failure(1, true);
        assert_eq!(rd(&sys, CIR) & (1 << 23), 0, "no CSSF when HSEON=0");
        assert!(!sys.p.nvic.borrow().irq_pending(RCC_IRQ), "no pend when HSEON=0");
    }

    // SFTRSTF (RCC_CSR bit28): AIRCR SYSRESETREQ latches it (software reset
    // — backup domain survives, so BKPDR consumers like Betaflight's
    // HSE_VALUE persist across the reset they request); an IWDG reset must
    // NOT set it; RMVF write clears it (RM0090: RMVF clears all reset flags).
    #[test]
    fn sftrst_set_by_sysresetreq_cleared_by_rmvf() {
        let sys = setup();
        let csr = RCCB + 0x74;
        let aircr = 0xE000_ED0C;
        crate::system::clear_watchdog_reset_flags();
        assert_eq!(rd(&sys, csr) & (1 << 28), 0, "SFTRSTF clear at power-on");
        wr(&sys, aircr, 0x05FA_0004); // VECTKEY | SYSRESETREQ
        assert_ne!(rd(&sys, csr) & (1 << 28), 0, "SFTRSTF latched by SYSRESETREQ");
        wr(&sys, csr, 1 << 24); // RMVF
        assert_eq!(rd(&sys, csr) & (1 << 28), 0, "SFTRSTF cleared by RMVF");
        crate::system::request_watchdog_reset(1); // IWDG cause
        let v = rd(&sys, csr);
        assert_ne!(v & (1 << 29), 0, "IWDGRSTF latched by IWDG reset");
        assert_eq!(v & (1 << 28), 0, "IWDG reset must not set SFTRSTF");
        crate::system::clear_watchdog_reset_flags();
    }

    // LSE/LSI settle is READ-composed (like HSERDY/PLLRDY): after the
    // ON write, ready appears with elapsed instructions and no further
    // register traffic; an RMW rewrite with ON=1 must not restart the
    // window. (CircuitPython pyboard deadlocked forever in HAL's
    // LSERDY poll when ready was a write-time-only latch at delta 0.)
    #[test]
    fn lse_lsi_rdy_settle_on_read() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let sys = setup();
        let bdcr = RCCB + 0x70;
        let csr = RCCB + 0x74;
        wr(&sys, bdcr, 1); // LSEON
        assert_eq!(rd(&sys, bdcr) & 3, 1, "LSEON set, LSERDY not yet settled");
        INSTRUCTION_COUNT.fetch_add(600, Ordering::Relaxed);
        assert_eq!(rd(&sys, bdcr) & 3, 3, "LSERDY settles on read with no rewrite");
        wr(&sys, bdcr, 1); // RMW rewrite ON=1: no restart
        assert_eq!(rd(&sys, bdcr) & 3, 3, "RMW rewrite keeps settled LSERDY");
        wr(&sys, bdcr, 0); // LSEON off
        assert_eq!(rd(&sys, bdcr) & 3, 0, "LSERDY drops with LSEON");
        wr(&sys, bdcr, 1); // fresh 0->1: settle restarts
        assert_eq!(rd(&sys, bdcr) & 3, 1, "fresh LSEON restarts the settle window");
        INSTRUCTION_COUNT.fetch_add(600, Ordering::Relaxed);
        assert_eq!(rd(&sys, bdcr) & 3, 3, "LSERDY settles again");
        wr(&sys, csr, 1); // LSION
        assert_eq!(rd(&sys, csr) & 3, 1, "LSION set, LSIRDY not yet settled");
        INSTRUCTION_COUNT.fetch_add(300, Ordering::Relaxed);
        assert_eq!(rd(&sys, csr) & 3, 3, "LSIRDY settles on read with no rewrite");
        wr(&sys, csr, 0);
        assert_eq!(rd(&sys, csr) & 3, 0, "LSIRDY drops with LSION");
    }

    // PLLI2SRDY/PLLSAIRDY settle on read like PLLRDY (F446 SystemClock_Config
    // polls PLLSAIRDY inside HAL_RCCEx_PeriphCLKConfig — Nucleo-F446RE
    // deadlocked at its error loop before this composition existed).
    #[test]
    fn plli2s_pllsai_rdy_settle_on_read() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let sys = setup();
        wr(&sys, CR, (1 << 26) | (1 << 28)); // PLLI2SON | PLLSAION
        let v = rd(&sys, CR);
        assert_ne!(v & (1 << 26), 0, "PLLI2SON set");
        assert_eq!(v & (1 << 27), 0, "PLLI2SRDY not yet settled");
        assert_eq!(v & (1 << 29), 0, "PLLSAIRDY not yet settled");
        INSTRUCTION_COUNT.fetch_add(600, Ordering::Relaxed);
        let v = rd(&sys, CR);
        assert_ne!(v & (1 << 27), 0, "PLLI2SRDY settles on read, no rewrite");
        assert_ne!(v & (1 << 29), 0, "PLLSAIRDY settles on read, no rewrite");
        wr(&sys, CR, (1 << 26) | (1 << 28)); // RMW rewrite: no restart
        assert_ne!(rd(&sys, CR) & (1 << 27), 0, "RMW rewrite keeps PLLI2SRDY");
        wr(&sys, CR, (1 << 28)); // PLLI2SON off
        let v = rd(&sys, CR);
        assert_eq!(v & (1 << 27), 0, "PLLI2SRDY drops with PLLI2SON");
        assert_ne!(v & (1 << 29), 0, "PLLSAIRDY unaffected");
        wr(&sys, CR, 0);
        assert_eq!(rd(&sys, CR) & (1 << 29), 0, "PLLSAIRDY drops with PLLSAION");
    }

    // Enabling CSSIE after CSSF latched pends (level condition), and
    // re-enabling HSE does not clear CSSF (only the CIR w1c does).
    #[test]
    fn cssie_after_latch_pends_and_hse_reenable_keeps_cssf() {
        let sys = setup();
        wr(&sys, CR, (1 << 16) | (1 << 19));
        sys.p.rcc_inject_failure(1, true); // CSSIE still 0
        assert_ne!(rd(&sys, CIR) & (1 << 23), 0, "CSSF latched without CSSIE");
        assert!(!sys.p.nvic.borrow().irq_pending(RCC_IRQ), "no pend without CSSIE");
        wr(&sys, CIR, 1 << 24); // CSSIE=1 now
        assert!(sys.p.nvic.borrow().irq_pending(RCC_IRQ), "pends when CSSIE enabled after latch");
        // HSE off/on cycle restarts the oscillator (failure clears)…
        wr(&sys, CR, 1 << 19);
        wr(&sys, CR, (1 << 16) | (1 << 19));
        // …but CSSF survives until its own w1c.
        assert_ne!(rd(&sys, CIR) & (1 << 23), 0, "CSSF survives HSE re-enable");
    }

    // CFGR write mask preserves every MCO field + I2SSRC (the old
    // 0xFD7FFFFC dropped I2SSRC bit23 and MCO1PRE bit25 on store).
    #[test]
    fn cfgr_mco_fields_store() {
        let sys = setup();
        let v = (1 << 30) | (4 << 27) | (5 << 24) | (1 << 23) | (3 << 21);
        wr(&sys, CFGR, v);
        let r = rd(&sys, CFGR);
        assert_eq!((r >> 30) & 3, 1, "MCO2 stored");
        assert_eq!((r >> 27) & 7, 4, "MCO2PRE stored");
        assert_eq!((r >> 24) & 7, 5, "MCO1PRE stored (bit25 survives)");
        assert_ne!(r & (1 << 23), 0, "I2SSRC stored");
        assert_eq!((r >> 21) & 3, 3, "MCO1 stored");
    }

    // Phase law (pure): level = (src cycles / div) LSB.
    #[test]
    fn mco_phase_math() {
        use crate::system::mco_phase_level;
        // src == sysclk, div 1: toggles every count.
        assert!(!mco_phase_level(0, 168_000_000, 168_000_000, 1));
        assert!(mco_phase_level(1, 168_000_000, 168_000_000, 1));
        assert!(!mco_phase_level(2, 168_000_000, 168_000_000, 1));
        // div 2 halves the rate: period 4 counts.
        assert!(!mco_phase_level(1, 168_000_000, 168_000_000, 2));
        assert!(mco_phase_level(2, 168_000_000, 168_000_000, 2));
        assert!(!mco_phase_level(4, 168_000_000, 168_000_000, 2));
        // src = sysclk/2: source cycle per 2 counts.
        assert!(!mco_phase_level(1, 84_000_000, 168_000_000, 1));
        assert!(mco_phase_level(2, 84_000_000, 168_000_000, 1));
        assert!(!mco_phase_level(4, 84_000_000, 168_000_000, 1));
        // No source → flat low.
        assert!(!mco_phase_level(12345, 0, 168_000_000, 1));
    }

    // Publish wiring: CFGR writes drive the MCO atomics; mco2_level
    // (SYSCLK sel, HSI sysclk, div2) follows the phase law.
    // (INSTRUCTION_COUNT is process-global: deterministic under the
    // single-threaded gate run; sampling over a span, not absolute
    // counts, keeps it robust.)
    #[test]
    fn mco_publish_and_level() {
        use crate::system::{instruction_count, mco2_level, INSTRUCTION_COUNT};
        use std::sync::atomic::Ordering;
        let sys = setup();
        wr(&sys, CFGR, 4 << 27); // MCO2=SYSCLK, MCO2PRE=4 (÷2); SW=HSI
        let mut seen = [false, false];
        for _ in 0..16 {
            seen[mco2_level() as usize] = true;
            INSTRUCTION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        assert!(seen[0] && seen[1], "MCO2 level toggles at div2 rate");
        let c = instruction_count();
        assert_eq!(mco2_level(), crate::system::mco_phase_level(c, HSI_FREQ, HSI_FREQ, 2),
            "level matches phase law at the sampled count");
    }

    // STM32U5 reseating (SVD @0x46020C00): CFGR1@0x1C (not WB's 0x08
    // CIFR seat), PLL1CFGR@0x28. TF-M SystemInit sequence: PLL1ON ->
    // poll PLL1RDY -> CFGR1 SW=PLL -> poll SWS==PLL. Against the wb
    // flip the CFGR1 write lands in read-only CIFR and SWS never
    // follows (found by the TF-M end-to-end probe, 2026-12-14).
    #[test]
    fn u5_layout_cfgr1_sws_polls() {
        use std::sync::atomic::Ordering;
        let sys = setup();
        for s in sys.p.peripherals.iter() {
            if s.start == RCCB {
                if let Some(r) = s.peripheral.borrow_mut().as_any_mut()
                    .downcast_mut::<Rcc>()
                {
                    r.set_u5_layout(true);
                }
            }
        }
        // PLL1ON (CR bit24) -> PLLRDY (bit25) after the settle window.
        wr(&sys, RCCB, (1 << 24) | (1 << 8)); // PLLON + HSION
        for _ in 0..64 {
            if rd(&sys, RCCB) & (1 << 25) != 0 { break; }
            crate::system::INSTRUCTION_COUNT.fetch_add(1_000, Ordering::Relaxed);
        }
        assert_ne!(rd(&sys, RCCB) & (1 << 25), 0, "PLL1RDY after settle");
        // CFGR1@0x1C: SW=3 (PLL) -> SWS reads back 3 (bits 3:2).
        wr(&sys, RCCB + 0x1C, 3);
        assert_eq!(rd(&sys, RCCB + 0x1C) & 0xC, 3 << 2, "SWS mirrors SW=PLL at U5 seat");
        // PLL1CFGR@0x28 stores; ICSCR1@0x08 verbatim.
        wr(&sys, RCCB + 0x28, 0x0101_02FF);
        assert_eq!(rd(&sys, RCCB + 0x28), 0x0101_02FF, "PLL1CFGR stored");
        wr(&sys, RCCB + 0x08, 0x0000_00AB);
        assert_eq!(rd(&sys, RCCB + 0x08), 0x0000_00AB, "ICSCR1 verbatim store");
        // BDCR@0xF0: LSEON -> LSERDY after settle; LSION@26 (BDCR-
        // resident on U5) -> LSIRDY@27 after its settle. HAL
        // OscConfig (LSE|LSI) polls both — verbatim storage timed
        // out into TF-M BL2's Error_Handler (probe, 2026-12-14).
        wr(&sys, RCCB + 0xF0, 0x0400_0001); // LSION@26 + LSEON@0
        assert_eq!(rd(&sys, RCCB + 0xF0) & (1 << 1), 0, "LSERDY 0 while settling");
        assert_eq!(rd(&sys, RCCB + 0xF0) & (1 << 27), 0, "LSIRDY 0 while settling");
        crate::system::INSTRUCTION_COUNT.fetch_add(1_000, Ordering::Relaxed);
        let bdcr = rd(&sys, RCCB + 0xF0);
        assert_ne!(bdcr & (1 << 1), 0, "LSERDY after settle");
        assert_ne!(bdcr & (1 << 27), 0, "LSIRDY after settle");
        assert_ne!(bdcr & (1 << 11), 0, "LSESYSRDY follows LSERDY");
        // CSR@0xF4: RMVF@23 write is accepted (flags clear path).
        wr(&sys, RCCB + 0xF4, 1 << 23);
    }

    // U5 CR MSI/HSI48 ready seats (RM0456 RCC_CR): MSISRDY@2 follows
    // MSISON@0, HSI48RDY@13 follows HSI48ON@12; MSIKERON@1 is stored.
    // The plain WB compose puts MSIRDY@1 there instead and never sets
    // bit13, so Zephyr's U5 clock init (polls MSISRDY, then HSI48RDY)
    // hung forever (TF-M NS probe, 2026-12-14). MSIKRDY@5 keeps the
    // WB stored-bit behavior (see u5_read_cr).
    #[test]
    fn u5_cr_msi_hsi48_rdy_seats() {
        let sys = setup();
        for s in sys.p.peripherals.iter() {
            if s.start == RCCB {
                if let Some(r) = s.peripheral.borrow_mut().as_any_mut()
                    .downcast_mut::<Rcc>()
                {
                    r.set_u5_layout(true);
                }
            }
        }
        wr(&sys, RCCB, (1 << 0) | (1 << 1) | (1 << 4) | (1 << 12)); // MSISON|MSIKERON|MSIKON|HSI48ON
        let cr = rd(&sys, RCCB);
        assert_ne!(cr & (1 << 2), 0, "MSISRDY@2 follows MSISON");
        assert_ne!(cr & (1 << 13), 0, "HSI48RDY@13 follows HSI48ON");
        assert_ne!(cr & (1 << 1), 0, "MSIKERON@1 stored");
        // RDY bits are read-only: clearing the ON bits drops RDY.
        wr(&sys, RCCB, 0);
        let cr = rd(&sys, RCCB);
        assert_eq!(cr & (1 << 2), 0, "MSISRDY drops with MSISON");
        assert_eq!(cr & (1 << 13), 0, "HSI48RDY drops with HSI48ON");
    }

    // WB55 reseating (SVD @0x58000000): AHB2ENR@0x4C bit1 (GPIOB) lands
    // in canonical ahb1enr and reads back at the WB offset; AHB1ENR
    // DMA1@0 doesn't alias GPIOA; CR HSION@8; CFGR PPRE1@8; CSR RMVF@23.
    // The F4 twin keeps CIR@0x0C / AHB1ENR@0x30 seats (byte-identical).
    #[test]
    fn wb_layout_enr_cr_cfgr_csr() {
        let sys = setup();
        // The test system's RCC slot sits at the F4 base; WB *offsets*
        // are exercised against it (offset translation is base-free —
        // on a real WB map the slot simply sits at 0x58000000).
        let wb = RCCB;
        let set_wb = |v: bool| {
            for s in sys.p.peripherals.iter() {
                if let Some(r) = s.peripheral.borrow_mut().as_any_mut().downcast_mut::<Rcc>() {
                    r.set_wb_layout(v);
                }
            }
        };
        set_wb(true);
        wr(&sys, wb + 0x4C, 1 << 1); // AHB2ENR GPIOBEN
        assert_eq!(rd(&sys, wb + 0x4C) & (1 << 1), 1 << 1, "WB AHB2ENR bit1 readback");
        // Canonical visibility through the RCC model's own gate query.
        {
            let mut seen = false;
            for s in sys.p.peripherals.iter() {
                if let Some(r) = s.peripheral.borrow_mut().as_any_mut().downcast_mut::<Rcc>() {
                    seen = true;
                    assert!(r.is_peripheral_enabled(0x4002_0400), "canonical GPIOB enable set");
                }
            }
            assert!(seen, "RCC slot found");
        }
        wr(&sys, wb + 0x48, 1 << 0); // AHB1ENR DMA1EN (WB bit0)
        assert_eq!(rd(&sys, wb + 0x48) & 1, 1, "WB AHB1ENR DMA1 readback");
        assert_eq!(rd(&sys, wb + 0x4C) & 1, 0, "DMA1 bit0 does not alias GPIOAEN");
        // CR: WB HSION@8 reads back; F4 HSION@0 seat must not show.
        wr(&sys, wb + 0x00, 1 << 8);
        let cr = rd(&sys, wb + 0x00);
        assert_ne!(cr & (1 << 8), 0, "WB HSION@8");
        assert_ne!(cr & (1 << 10), 0, "WB HSIRDY@10");
        assert_eq!(cr & 1, 0, "F4 HSION seat not exposed");
        // CFGR: PPRE1 WB@8 -> canonical apb1_freq divisibility spot check
        wr(&sys, wb + 0x08, (4 << 8) | (1 << 0)); // PPRE1=100 (div2), SW=HSE
        let cfgr = rd(&sys, wb + 0x08);
        assert_eq!((cfgr >> 8) & 7, 4, "WB PPRE1@8 readback");
        // SWS mirrors SW at WB bits[3:2] (Flipper clock init polls
        // SWS==0b11 after writing SW=PLL — a precedence bug in the
        // recomposition forced SWS to 0 and spun it forever).
        assert_eq!((cfgr >> 2) & 3, 1, "WB SWS mirrors SW=1");
        wr(&sys, wb + 0x08, 3); // SW=PLL
        assert_eq!((rd(&sys, wb + 0x08) >> 2) & 3, 3, "WB SWS mirrors SW=3");
        wr(&sys, wb + 0x08, (4 << 8) | 1); // restore PPRE1=4, SW=HSE
        // CIER: HSERDYIE wb4 stored at WB position on readback
        wr(&sys, wb + 0x18, 1 << 4);
        assert_eq!(rd(&sys, wb + 0x18) & (1 << 4), 1 << 4, "CIER HSERDYIE");
        // APB1ENR1 USART2@17 (G474 seat, store-only): write reads back.
        wr(&sys, wb + 0x58, 1 << 17);
        assert_eq!(rd(&sys, wb + 0x58) & (1 << 17), 1 << 17, "APB1ENR1 USART2EN readback");
        // APB1ENR1 SPI2EN@14 + APB1RSTR1 SPI2RST@14 (RM0434 seats; canon
        // bits): Flipper's furi_hal_bus_enable(26) sequence requires the
        // RSTR bit SET before enable and the ENR bit CLEAR at the check —
        // both were dropped by the WB masks, so the check crashed the
        // guest in GuiSrv on first display SPI acquire.
        wr(&sys, wb + 0x38, 1 << 14); // APB1RSTR1 SPI2RST
        assert_eq!(rd(&sys, wb + 0x38) & (1 << 14), 1 << 14, "APB1RSTR1 SPI2RST readback");
        wr(&sys, wb + 0x58, 1 << 14); // APB1ENR1 SPI2EN
        assert_eq!(rd(&sys, wb + 0x58) & (1 << 14), 1 << 14, "APB1ENR1 SPI2EN readback");
        wr(&sys, wb + 0x58, 0); // bus_disable clears ENR bit14 (sticks)
        assert_eq!(rd(&sys, wb + 0x58) & (1 << 14), 0, "APB1ENR1 SPI2EN clears");
        // CSR RMVF@23: write-1 clears watchdog flags, never stores bit23.
        wr(&sys, wb + 0x94, 1 << 23);
        assert_eq!(rd(&sys, wb + 0x94) & (1 << 23), 0, "RMVF@23 not stored");
        // Flip back: F4 seats restored (AHB1ENR@0x30 holds GPIO bits)
        set_wb(false);
        assert_eq!(rd(&sys, 0x4002_3830) & (1 << 1), 1 << 1, "F4 AHB1ENR@0x30 GPIOB (canonical)");
        assert_eq!(rd(&sys, 0x4002_3830) & (1 << 21), 1 << 21, "F4 AHB1ENR DMA1EN");
    }

    // HSI48 CRRCR@0x98 (G4/L432 maps): HSI48RDY@1 composes from
    // HSI48ON@0 on read when the SVD defines the register
    // (has_hsi48); verbatim storage spun G491RE/G431KB Arduino boot
    // in HAL_RCC_OscConfig's HSI48 branch (2-tick timeout -> error
    // loop). Without the flag (WB55/L476: no register at 0x98) the
    // seat stays verbatim.
    #[test]
    fn wb_hsi48_rdy_composes_on_crrcr() {
        let sys = setup();
        let wb = RCCB;
        let set_flags = |wbv: bool, h48: bool| {
            for s in sys.p.peripherals.iter() {
                if let Some(r) = s.peripheral.borrow_mut().as_any_mut().downcast_mut::<Rcc>() {
                    r.set_wb_layout(wbv);
                    r.set_hsi48_layout(h48);
                }
            }
        };
        set_flags(true, true);
        wr(&sys, wb + 0x98, 1); // HSI48ON
        let v = rd(&sys, wb + 0x98);
        assert_ne!(v & 1, 0, "HSI48ON stored");
        assert_ne!(v & (1 << 1), 0, "HSI48RDY composes from ON");
        wr(&sys, wb + 0x98, 0x80); // CAL bit7, ON off
        let v = rd(&sys, wb + 0x98);
        assert_eq!(v & 1, 0, "HSI48ON clear");
        assert_eq!(v & (1 << 1), 0, "HSI48RDY drops with ON");
        assert_ne!(v & 0x80, 0, "HSI48CAL stored verbatim");
        // No-register maps (WB55/L476): verbatim law preserved.
        set_flags(true, false);
        wr(&sys, wb + 0x98, 1);
        assert_eq!(rd(&sys, wb + 0x98) & (1 << 1), 0,
            "no CRRCR on this map: RDY seat stays 0");
    }

    // WB/L4/G4 CR reset + CSR MSISRANGE mirror: silicon resets CR with
    // MSION=1 + MSIRANGE=6 (4 MHz) and CSR[11:8] mirrors the CR range.
    // A 0 range made SystemCoreClockUpdate compute 100 kHz on L432,
    // shrinking HAL tick polls 40x under the PLLRDY settle (Arduino
    // OscConfig HAL_TIMEOUT). Pin both the reset and the mirror
    // following a guest MSIRANGE write.
    #[test]
    fn wb_cr_reset_msi_range_and_csr_mirror() {
        let sys = setup();
        let wb = RCCB;
        for s in sys.p.peripherals.iter() {
            if let Some(r) = s.peripheral.borrow_mut().as_any_mut().downcast_mut::<Rcc>() {
                r.set_wb_layout(true);
            }
        }
        let cr = rd(&sys, wb);
        assert_ne!(cr & 1, 0, "CR reset MSION=1");
        assert_ne!(cr & 2, 0, "CR reset MSIRDY=1");
        assert_eq!((cr >> 4) & 0xF, 6, "CR reset MSIRANGE=6 (4 MHz)");
        assert_eq!((rd(&sys, wb + 0x94) >> 8) & 0xF, 6, "CSR MSISRANGE reset mirror=6");
        // Guest selects range 11 via CR (MODIFY_REG shape): CR keeps it
        // and the CSR mirror follows.
        let v = rd(&sys, wb);
        wr(&sys, wb, (v & !0xF0) | (0xB << 4));
        assert_eq!((rd(&sys, wb) >> 4) & 0xF, 0xB, "CR MSIRANGE stores guest range 11");
        assert_eq!((rd(&sys, wb + 0x94) >> 8) & 0xF, 0xB, "CSR MSISRANGE mirrors range 11");
        // MSIRGSEL (bit3) round-trips.
        wr(&sys, wb, rd(&sys, wb) | (1 << 3));
        assert_ne!(rd(&sys, wb) & (1 << 3), 0, "CR MSIRGSEL stores");
    }

    // STM32L4 reseating (SVD @0x40021000, WB-identical seats): L4-only
    // APB1ENR1 enables (TIM3@1, USART2@17) read back verbatim where the
    // WB masks dropped them; AHB2ENR GPIOF@5 reads back; CSR watchdog
    // flags surface at L4 bits 26/27, not 29/30.
    #[test]
    fn l4_layout_enr_csr() {
        let sys = setup();
        let l4 = RCCB; // offsets are base-free (real L4 RCC @0x40021000)
        let set_l4 = |v: bool| {
            for s in sys.p.peripherals.iter() {
                if let Some(r) = s.peripheral.borrow_mut().as_any_mut().downcast_mut::<Rcc>() {
                    r.set_l4_layout(v);
                }
            }
        };
        set_l4(true);
        wr(&sys, l4 + 0x58, (1 << 1) | (1 << 17) | (1 << 21) | (1 << 30)); // TIM3+USART2+I2C1+LPUART1
        let apb1 = rd(&sys, l4 + 0x58);
        assert_eq!(apb1 & ((1 << 1) | (1 << 17) | (1 << 21) | (1 << 30)),
                   (1 << 1) | (1 << 17) | (1 << 21) | (1 << 30),
                   "L4 APB1ENR1 verbatim readback");
        wr(&sys, l4 + 0x4C, (1 << 5) | (1 << 6)); // GPIOF + GPIOG
        assert_eq!(rd(&sys, l4 + 0x4C) & ((1 << 5) | (1 << 6)), (1 << 5) | (1 << 6),
                   "L4 AHB2ENR GPIOF/G readback");
        // CSR: force watchdog flags via the system atomics, check L4 bits.
        crate::system::request_watchdog_reset(1); // IWDG
        let csr = rd(&sys, l4 + 0x94);
        assert_ne!(csr & (1 << 27), 0, "L4 IWDGRSTF@27");
        assert_eq!(csr & (1 << 29), 0, "F4 IWDGRSTF@29 not exposed on L4");
        crate::system::clear_watchdog_reset_flags();
        // Flip back: WB masks return (USART2 bit17 dropped again).
        set_l4(false);
        for s in sys.p.peripherals.iter() {
            if let Some(r) = s.peripheral.borrow_mut().as_any_mut().downcast_mut::<Rcc>() {
                r.set_wb_layout(false);
            }
        }
        assert_ne!(rd(&sys, l4 + 0x40) & (1 << 17), 0, "canon APB1ENR mirror holds USART2 bit17");
    }

    // F103 reseating: APB2ENR@0x18 USART1 bit14 lands on the canonical
    // APB2ENR bit4 and answers is_peripheral_enabled(0x40013800);
    // IOPCEN bit4 -> canonical AHB1ENR GPIOC; CR HSION@0/HSIRDY@1 at
    // canonical positions; CFGR SW/PPRE at shared low positions with
    // PLLMUL kept at its F1 seat; CIR CSSF@7/CSSIE@@8..12.
    #[test]
    fn f1_layout_apb2enr_cr_cfgr() {
        let sys = setup();
        let f1 = RCCB; // offsets are base-free (real F103 RCC @0x40021000)
        let set_f1 = |v: bool| {
            for s in sys.p.peripherals.iter() {
                if let Some(r) = s.peripheral.borrow_mut().as_any_mut().downcast_mut::<Rcc>() {
                    r.set_f1_layout(v);
                }
            }
        };
        set_f1(true);
        wr(&sys, f1 + 0x18, (1 << 14) | (1 << 4) | (1 << 2)); // USART1+IOPC+IOPA
        let apb2 = rd(&sys, f1 + 0x18);
        assert_eq!(apb2 & (1 << 14), 1 << 14, "F1 APB2ENR USART1 readback");
        assert_eq!(apb2 & ((1 << 4) | (1 << 2)), (1 << 4) | (1 << 2), "F1 IOPC/IOPA readback");
        // Canonical visibility: USART1 (F1 base) + GPIOA enabled; USART2 not.
        {
            let mut seen = false;
            for s in sys.p.peripherals.iter() {
                if let Some(r) = s.peripheral.borrow_mut().as_any_mut().downcast_mut::<Rcc>() {
                    seen = true;
                    assert!(r.is_peripheral_enabled(0x4001_3800), "canonical USART1 enable");
                    assert!(r.is_peripheral_enabled(0x4001_0800), "canonical GPIOA enable");
                    assert!(r.is_peripheral_enabled(0x4001_1000), "canonical GPIOC enable");
                    assert!(!r.is_peripheral_enabled(0x4000_4400), "USART2 still off");
                }
            }
            assert!(seen, "RCC slot found");
        }
        // AHBENR reset store bits (SRAM+FLITF = 0x14) visible at F1 seat.
        assert_eq!(rd(&sys, f1 + 0x14) & 0x14, 0x14, "F1 AHBENR reset bits");
        // CR: HSION@0 set, HSIRDY@1 live; HSEON@16 stores.
        wr(&sys, f1 + 0x00, 1 << 0);
        let cr = rd(&sys, f1 + 0x00);
        assert_ne!(cr & 1, 0, "HSION@0");
        assert_ne!(cr & 2, 0, "HSIRDY@1");
        // CFGR: SW=HSI(0) + PPRE2=100 (div2 @11) + PLLMUL=14 (<<18).
        wr(&sys, f1 + 0x04, (4 << 11) | (14 << 18));
        let cfgr = rd(&sys, f1 + 0x04);
        assert_eq!((cfgr >> 11) & 7, 4, "PPRE2@11 shared seat");
        assert_eq!((cfgr >> 18) & 0xF, 14, "PLLMUL@18 F1 seat preserved");
        // Flip back: canonical APB2ENR@0x44 holds USART1 bit4.
        set_f1(false);
        assert_eq!(rd(&sys, RCCB + 0x44) & (1 << 4), 1 << 4, "F4 APB2ENR USART1 (canonical)");
    }

    // STM32H743 reseating (SVD @0x58024400; offsets are base-free in
    // this test — the real slot sits at 0x58024400): AHB4ENR@0xE0
    // GPIODEN bit3 stores + reads back (the probe_h743 case that read
    // 0 pre-flip) and mirrors into canonical ahb1enr; APB1LENR@0xE8 /
    // APB2ENR@0xF0 store; CR HSION@0/HSIRDY@2/HSEON@16/PLL1ON@24 at H7
    // positions with HSERDY settling; CFGR SW=3@0/SWS@3 mirrors;
    // PLLCFGR@0x2C + PLL1DIVR@0x30 verbatim; BDCR@0x70/CSR@0x74 at the
    // coinciding F4 offsets.
    #[test]
    fn h7_layout_enr_cr_cfgr_pll() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let sys = setup();
        let h7 = RCCB;
        let set_h7 = |v: bool| {
            for s in sys.p.peripherals.iter() {
                if let Some(r) = s.peripheral.borrow_mut().as_any_mut().downcast_mut::<Rcc>() {
                    r.set_h7_layout(v);
                }
            }
        };
        set_h7(true);
        wr(&sys, h7 + 0xE0, 1 << 3); // AHB4ENR GPIODEN
        assert_eq!(rd(&sys, h7 + 0xE0) & (1 << 3), 1 << 3, "H7 AHB4ENR GPIODEN readback");
        wr(&sys, h7 + 0xE8, (1 << 0) | (1 << 18)); // APB1LENR TIM2 + USART3
        assert_eq!(rd(&sys, h7 + 0xE8) & ((1 << 0) | (1 << 18)), (1 << 0) | (1 << 18),
            "H7 APB1LENR readback");
        wr(&sys, h7 + 0xF0, 1 << 0); // APB2ENR TIM1
        assert_eq!(rd(&sys, h7 + 0xF0) & 1, 1, "H7 APB2ENR TIM1 readback");
        // CR: HSION + HSEON + PLL1ON at H7 positions; HSIRDY@2 live.
        wr(&sys, h7 + 0x00, 1 | (1 << 16) | (1 << 24));
        let cr = rd(&sys, h7 + 0x00);
        assert_ne!(cr & 1, 0, "H7 HSION@0");
        assert_ne!(cr & (1 << 2), 0, "H7 HSIRDY@2");
        assert_eq!(cr & (1 << 1), 0, "canonical HSIRDY@1 not exposed");
        assert_ne!(cr & (1 << 24), 0, "H7 PLL1ON@24");
        INSTRUCTION_COUNT.fetch_add(1_000, Ordering::Relaxed);
        let cr = rd(&sys, h7 + 0x00);
        assert_ne!(cr & (1 << 17), 0, "H7 HSERDY@17 after settle");
        assert_ne!(cr & (1 << 25), 0, "H7 PLL1RDY@25 after settle");
        // CFGR: SW=3 (PLL1) mirrors to SWS@3; RTCPRE verbatim @8.
        wr(&sys, h7 + 0x10, 3 | (5 << 8));
        let cfgr = rd(&sys, h7 + 0x10);
        assert_eq!(cfgr & 0x7, 3, "H7 CFGR SW@0");
        assert_eq!((cfgr >> 3) & 0x7, 3, "H7 CFGR SWS@3 mirrors SW");
        assert_eq!((cfgr >> 8) & 0x3F, 5, "H7 CFGR RTCPRE@8");
        // PLL seats store verbatim.
        wr(&sys, h7 + 0x2C, 0x0001_2345); // PLLCFGR
        assert_eq!(rd(&sys, h7 + 0x2C), 0x0001_2345, "H7 PLLCFGR readback");
        wr(&sys, h7 + 0x30, 0x00AB_CDEF); // PLL1DIVR
        assert_eq!(rd(&sys, h7 + 0x30), 0x00AB_CDEF, "H7 PLL1DIVR readback");
        // BDCR/CSR at the coinciding F4 offsets.
        wr(&sys, h7 + 0x70, 1 | (1 << 15)); // LSEON + RTCEN
        assert_eq!(rd(&sys, h7 + 0x70) & (1 | (1 << 15)), 1 | (1 << 15), "H7 BDCR readback");
        wr(&sys, h7 + 0x74, 1); // LSION
        assert_ne!(rd(&sys, h7 + 0x74) & 1, 0, "H7 CSR LSION@0");
        // Flip back: canonical AHB1ENR@0x30 holds the GPIOD mirror bit3.
        set_h7(false);
        assert_eq!(rd(&sys, RCCB + 0x30) & (1 << 3), 1 << 3, "canonical GPIOD mirror");
        assert_eq!(rd(&sys, RCCB + 0x40) & (1 << 18), 1 << 18, "canonical APB1ENR USART3 mirror");
    }

    // Guest-visible gating: PA8 IDR shows the MCO1 wave only while
    // MODER=AF + AFRH nibble=AF0; as input it stays at the driven
    // level (0 here).
    #[test]
    fn mco_idr_mirror_gated_by_mux() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let sys = setup();
        wr(&sys, CFGR, 0); // MCO1 = HSI ÷1, SW = HSI
        let idr_a = rd(&sys, 0x4002_0010);
        assert_eq!(idr_a & (1 << 8), 0, "PA8 input: no MCO mirror");
        // MODER PA8 = AF (0b10 << 16); AFRH nibble already 0 (AF0).
        wr(&sys, 0x4002_0000, 2 << 16);
        let mut seen = [false, false];
        for _ in 0..16 {
            let v = rd(&sys, 0x4002_0010) & (1 << 8) != 0;
            seen[v as usize] = true;
            INSTRUCTION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        assert!(seen[0] && seen[1], "PA8 IDR follows MCO1 while AF0-muxed");
        wr(&sys, 0x4002_0000, 0); // back to input
        for _ in 0..4 {
            assert_eq!(rd(&sys, 0x4002_0010) & (1 << 8), 0, "PA8 input again: mirror gone");
            INSTRUCTION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
    }

    // STM32H5 reseating (SVD @0x44020C00; RCC_CSICFGR discriminator):
    // CR/CFGR1 at H5 bit positions (HSIRDY@1, PLL2RDY@27 immediate,
    // SW[2:0]/SWS[5:3]), CFGR2@0x20 HPRE/PPRE, BDCR@0xF0 LSE settle,
    // ENR/LPENR SVD reset seeds, RSR@0xF4 reset flags. Fail-pre:
    // no flip fired (canonical F4 seats: CFGR1@0x1C swallowed as a
    // canon DCKCFGR-neighbourhood offset, ENR@0x88 was canon
    // PLLI2SCFGR — the m33_blinky_h563 proof never touched RCC).
    #[test]
    fn h5_layout_cr_cfgr_bdcr_seats() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let mut p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h563.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default());
        const RCC: u32 = 0x4402_0C00;
        let flipped = p.peripherals.iter().any(|s| s.start == RCC
            && s.peripheral.borrow_mut().as_any_mut()
                .downcast_ref::<Rcc>().is_some_and(|r| r.h5_layout()));
        assert!(flipped, "H563 RCC must take h5_layout (RCC_CSICFGR discriminator)");
        // The G0 CRRCR predicate must not also seat H5 as G0 (found
        // by this pin: g0 dispatch swallowed CR — mod.rs exclusion).
        let not_g0 = p.peripherals.iter().any(|s| s.start == RCC
            && s.peripheral.borrow_mut().as_any_mut()
                .downcast_ref::<Rcc>().is_some_and(|r| !r.g0_layout()));
        assert!(not_g0, "H563 RCC must NOT take g0_layout (RCC_CSICFGR exclusion)");
        // CR reset 0x23: HSION@0 + HSIRDY@1 + HSIDIVF@5.
        assert_eq!(p.read(&sys, RCC, 4) & 0x23, 0x23, "H5 CR reset HSION/HSIRDY/HSIDIVF");
        // CR: PLL1ON@24 settles to PLL1RDY@25; PLL2ON@26 -> PLL2RDY@27 now.
        p.write(&sys, RCC, 4, 1 | (1 << 24) | (1 << 26));
        assert_ne!(p.read(&sys, RCC, 4) & (1 << 27), 0, "H5 PLL2RDY@27 follows PLL2ON");
        for _ in 0..64 {
            if p.read(&sys, RCC, 4) & (1 << 25) != 0 { break; }
            crate::system::INSTRUCTION_COUNT.fetch_add(1_000, Ordering::Relaxed);
        }
        assert_ne!(p.read(&sys, RCC, 4) & (1 << 25), 0, "H5 PLL1RDY@25 after settle");
        // CFGR1@0x1C: SW=3 (PLL1) mirrors SWS[5:3]; SW=2 (HSE) likewise.
        p.write(&sys, RCC + 0x1C, 4, 3);
        assert_eq!(p.read(&sys, RCC + 0x1C, 4) & 0x7, 3, "H5 CFGR1 SW@0");
        assert_eq!((p.read(&sys, RCC + 0x1C, 4) >> 3) & 0x7, 3, "H5 CFGR1 SWS@3 mirrors SW");
        p.write(&sys, RCC + 0x1C, 4, 2);
        assert_eq!((p.read(&sys, RCC + 0x1C, 4) >> 3) & 0x7, 2, "H5 CFGR1 SWS=HSE");
        // CFGR2@0x20 verbatim: HPRE=0xB, PPRE1=4, PPRE2=5.
        p.write(&sys, RCC + 0x20, 4, 0xB | (4 << 4) | (5 << 8));
        assert_eq!(p.read(&sys, RCC + 0x20, 4) & 0xFFF, 0xB | (4 << 4) | (5 << 8),
            "H5 CFGR2 readback");
        // BDCR@0xF0: LSEON settles to LSERDY@1 on read.
        p.write(&sys, RCC + 0xF0, 4, 1);
        assert_eq!(p.read(&sys, RCC + 0xF0, 4) & 3, 1, "H5 BDCR LSEON, not yet settled");
        crate::system::INSTRUCTION_COUNT.fetch_add(600, Ordering::Relaxed);
        assert_eq!(p.read(&sys, RCC + 0xF0, 4) & 3, 3, "H5 BDCR LSERDY settles");
        // ENR/LPENR reset seeds (SVD resetValues; enforcement off here).
        assert_eq!(p.read(&sys, RCC + 0x88, 4), 0xD000_0100, "H5 AHB1ENR reset seed");
        assert_eq!(p.read(&sys, RCC + 0x8C, 4), 0xC000_0000, "H5 AHB2ENR reset seed");
        assert_eq!(p.read(&sys, RCC + 0xB4, 4), 0xC01F_1DFF, "H5 AHB2LPENR reset seed");
        // RSR@0xF4: PINRSTF@26 + BORRSTF@27 at reset (SVD 0x0C000000).
        assert_eq!(p.read(&sys, RCC + 0xF4, 4) & 0x0C00_0000, 0x0C00_0000,
            "H5 RSR reset flags");
    }
}
