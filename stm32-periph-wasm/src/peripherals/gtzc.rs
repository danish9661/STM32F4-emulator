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
// Access enforcement (RM0456 §5.4.2 — transcribed from
// rsemu-dev-stm32 `dev::stm32::gtzc`, MIT, Karpeles Lab 2026; the
// §5.4.2 table there is the rule book and every row is followed in
// `Peripherals::gtzc_judge` below): NS data -> Secure SRAM/peripheral
// reads zero / writes ignored + TZIC flag; NS fetch -> Secure SRAM is
// a bus error + flag; S data -> NS SRAM block likewise unless the
// MPCBB CR.SRWILADIS is set (fetch always faults); S data -> NS
// peripheral passes; unprivileged data -> privileged resource is
// SILENT (RAZ/WI, no flag, no fault); unprivileged fetch -> privileged
// block is a bus error with no flag; any fetch to a peripheral is a
// bus error (flag iff the access was also a security violation).
// Exceptions per §5.4.2: NS reads of SECCFGR/PRIVCFGR are authorized.
// TZIC is Secure-only: NS access to it is RAZ/WI + the TZIC flag
// (§5.5); the pend is the level (SR&IER)!=0 driving IRQ8 (the HAL
// handler-visible condition; FCR clears, IER writes re-evaluate).
// Order in our stack: SAU attribution (mem.rs S4) -> MPU -> GTZC
// (this module's judge, called from mpu_deny / the loop-top fetch
// check) -> IO. DMA-master attribution (§dmaattr lane, closing the
// §171/§178 store): transfers are judged with stage-time master attrs
// (`gtzc_judge_ctx` + `gtzc_judge_dma_side`), never the drain-time CPU
// context. L5 classic DMA decodes CCR SECM/SSEC/DSEC/PRIV (RM0438
// Table 12/13); seatless engines (F4 DMA/MDMA/BDMA) inherit the
// staging CPU context; DMA2D publishes TZSC DMA2DSEC/DMA2DPRIV attrs
// on its job words and the JS driver judges per line (geom 1 only —
// H5/L5 have no DMA2D silicon). GPDMA/LPDMA still execute no
// transfers (register-store skeleton); `channel_master_attrs` in
// gpdma.rs is the ready snapshot shape (SECCFGR/PRIVCFGR + TR1
// SSEC/DSEC, RM0456 §17.4.14) for when execution lands. The MDMA
// linked-list descriptor fetch stays unjudged (read_range bus-master
// view; MDMA maps are geom 0 in-tree).
// INVSECSTATE RCC-clock consumer (RM0456 §5.8.1/§5.11.1 predicate +
// §11.5.1 secured-bits observable): gtzc_rcc_sram_clock_mask gives
// the per-register denied-bit mask the RCC model applies to NS
// accesses (read 0 / write ignored / no event). Geom1 (U5 ENR+SMEN),
// geom2 (H5 ENR+LPENR — live since the H5 RCC reseat: RCC_CSICFGR
// discriminator + h5_layout seats in rcc.rs; note the H5 ENR swap
// @0x8C does NOT carry to LPENR @0xB4 per the H563 SVD fields) and
// geom3 (L5 SMEN) are applied in rcc.rs. SRAM5/6, SRAM4AMEN
// (SRDRAMR) and BKPSRAMEN stay unmasked (no MPCBB / not clocks).
// MPCWM watermark gating is enforced (RM0456 §5.4.2/§5.4.3/§5.6.8-10):
// subregions open NS/PRIV windows inside otherwise SEC+PRIV external
// memories (OCTOSPI/FMC/BKPSRAM); denied outcomes mirror the MPCBB
// table with no SRWILADIS escape (§5.4.2 scopes that bit to MPCBB).
// rsemu-dev-stm32 models MPCWM storage-only, so §5.4.2 is the rule
// book here exactly as in §171. L5 (RM0438 §5.3.2/§5.5.6-7) uses the
// older NSWMR scheme (NS areas only, no privilege dimension).
// TZSC *peripheral* gates are enforced on all three families
// (port tables below; bases from the family SVDs, SECCFGR bit maps
// cross-checked against the TZIC SR fields in the same SVDs).
// Port windows follow claimed slot spans (deep-offset coverage:
// PKA/OTG_FS slots, DMA2D/ETH silicon-span overrides — see
// gtzc_judge_port).
// TrustZone-aware sources are judged in gtzc_judge_aware (RM0456
// per-chapter event law; report .pw-scratch/tzicsrc/REPORT.md):
// FLASH_REG/FLASH events (§7.5.1), GPDMA1/2+LPDMA1 channel events
// (§17.4.14/§18.4.14, gated again inside gpdma.rs), and the
// SECCFGR-write-only event class for RCC (§11.5.1)/PWR (§10.8.1)/
// EXTI (§23.6.6)/SYSCFG (§15.2.2, + CSLCKR any-access). Secured-
// function bit masking inside RCC/PWR/EXTI/SYSCFG/RTC/TAMP models
// (Table 117 etc.) remains a documented store — those accesses are
// RAZ/WI with no event on silicon, and our models serve whole
// registers; RTC/TAMP additionally lack faithful SECCFGR/PRIVCFGR
// seats in-model. OTFDEC (event law unpinned in RM0456 ch.52),
// H5 SBS (RM0481 not fetched) and L5 DMA1/2/DMAMUX1 (no in-model
// security seats) stay documented stores with their SR bits
// reserved in the source map.
// Attribution on these chips is modeled at the core (SAU/IDAU in
// mem.rs, S3/S4). The SEC_* alias blocks claim no slots of their
// own; the dispatch mirrors the SEC window onto the NS instance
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
    /// Instance + MPCBB number parsed from the SVD name at claim time
    /// (GTZC1_/GTZC_ = inst 1, GTZC2_ = inst 2; MPCBBn digit, else 0).
    /// Drives the enforcement judge's slot indexing and flag tables.
    inst: u8,
    mpcbb_no: u8,
    /// L5 single-GTZC spelling (GTZC_TZSC — U5/H5 spell GTZC1_/GTZC2_):
    /// instance-local geometry key for the NSWMR write path, so the
    /// saturation/masking law follows the claimed block itself rather
    /// than the dispatching system's scanned geometry.
    l5_tzsc: bool,
}

impl Default for Gtzc {
    fn default() -> Self {
        Self { regs: [0; 256], glock: false, tzsc_lock: false, kind: 1, cache: false, cache_busy_until: 0, inst: 1, mpcbb_no: 0, l5_tzsc: false }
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
        g.inst = if name.starts_with("GTZC2_") { 2 } else { 1 };
        g.l5_tzsc = name == "GTZC_TZSC";
        if kind == 0 {
            g.mpcbb_no = name.bytes().rev().find(|b| b.is_ascii_digit())
                .map(|b| b - b'0').unwrap_or(0);
            // RM0456 §5.4.6 reset: TZEN=1 -> every SEC/PRIV bit set
            // (SVD resetValue 0xFFFFFFFF); TZEN=0 -> cleared.
            let fill = if crate::system::gtzc_tzen() { 0xFFFF_FFFF } else { 0 };
            for i in 0..52 {
                g.regs[0x100 / 4 + i] = fill;
                g.regs[0x200 / 4 + i] = fill;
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

    fn write_mpcbb(&mut self, sys: &System, offset: u32, idx: usize, value: u32) {
        let secure = crate::system::current_secure();
        let priv_ = crate::system::current_privileged()
            && !crate::system::mpu_force_unpriv();
        // Secure+privileged-only registers (CR/CFGLOCK): NS raises the
        // MPCBBz_REG flag, unprivileged is silent (rsemu sp gate; the
        // mem-path judge already dropped these on guest accesses, this
        // covers direct dispatch calls).
        let sp_ok = |this: &Self| -> bool {
            if !secure {
                let f = sys.p.gtzc_reg_flag(this.inst, this.mpcbb_no);
                sys.p.gtzc_raise(f.0, f.1, f.2);
                false
            } else {
                priv_
            }
        };
        match offset {
            // CR: GLOCK (bit0) freezes the control register until reset.
            // Bits 29:1 reserved (RM0456 §5.8.1 / RM0438 §5.6.1 "must be
            // kept at reset value") — only SRWILADIS[31] + INVSECSTATE[30]
            // + GLOCK[0] store (the bits the judge reads).
            0x00 => {
                if self.glock || !sp_ok(self) {
                    return;
                }
                self.regs[idx] = value & 0xC000_0001;
                self.glock = value & 1 == 1;
            }
            // CFGLOCKR1/2: SPLCK bits are sticky (cleared only by reset).
            0x10 | 0x14 => {
                if sp_ok(self) {
                    self.regs[idx] |= value;
                }
            }
            // SECCFGRx: secure-only write (RM0456 §5.8.4); SPLCKx freezes;
            // unprivileged writes ignore PRIVy=1 bits.
            0x100..0x200 => {
                if !secure {
                    let f = sys.p.gtzc_reg_flag(self.inst, self.mpcbb_no);
                    sys.p.gtzc_raise(f.0, f.1, f.2);
                    return;
                }
                let sb = (offset - 0x100) / 4;
                if self.splck(sb) {
                    return;
                }
                self.regs[idx] = if priv_ {
                    value
                } else {
                    let priv_reg = self.regs[(0x200 / 4 + sb) as usize];
                    (value & !priv_reg) | (self.regs[idx] & priv_reg)
                };
            }
            // PRIVCFGRx: privileged-only write (§5.8.5); SPLCKx freezes;
            // non-secure writes ignore SECy=1 bits and flag if they tried
            // to move one (rsemu write_locked PRIVCFGR arm).
            0x200..0x300 => {
                if !priv_ {
                    return;
                }
                let sb = (offset - 0x200) / 4;
                if self.splck(sb) {
                    return;
                }
                if secure {
                    self.regs[idx] = value;
                } else {
                    let sec_reg = self.regs[(0x100 / 4 + sb) as usize];
                    let old = self.regs[idx];
                    self.regs[idx] = (value & !sec_reg) | (old & sec_reg);
                    if (old ^ value) & sec_reg != 0 {
                        let f = sys.p.gtzc_reg_flag(self.inst, self.mpcbb_no);
                        sys.p.gtzc_raise(f.0, f.1, f.2);
                    }
                }
            }
            _ => self.regs[idx] = value,
        }
    }

    fn write_tzsc(&mut self, sys: &System, offset: u32, idx: usize, value: u32) {
        let secure = crate::system::current_secure();
        let priv_ = crate::system::current_privileged()
            && !crate::system::mpu_force_unpriv();
        // Secure+privileged-only registers (CR/MPCWM): NS raises the
        // TZSC flag, unprivileged is silent (rsemu sp gate).
        let sp_ok = |this: &Self| -> bool {
            if !secure {
                let f = sys.p.gtzc_tzsc_flag(this.inst);
                sys.p.gtzc_raise(f.0, f.1, f.2);
                false
            } else {
                priv_
            }
        };
        // MPCWM pairs (CFGR,R) from 0x40: SRLOCK (CFGR bit1) freezes
        // that subregion's CFGR and R writes until reset. L5 (geom 3)
        // has no CFGR/SRLOCK: its NSWMR registers live at 0x30..0x44
        // (0x40 is MPCWM3 ANSR) and store plainly (RM0438 §5.5.6).
        if !self.l5_tzsc && (0x40..0xA0).contains(&offset) {
            if !sp_ok(self) {
                return;
            }
            let cfgr_idx = ((offset & !4) / 4) as usize;
            if self.regs[cfgr_idx] & 0x2 != 0 {
                return;
            }
            // Reserved-bit masking (RM0456 §5.6.8 CFGR bits31:10+7:2;
            // §5.6.9/10 R bits31:28+15:11 — "must be kept at reset
            // value"). CFGR = SREN0+SRLOCK1+SEC8+PRIV9; R =
            // LENGTH[27:16]+START[10:0]. Geom1/2 R length saturation
            // is effective-only in RM0456 (no stored-truncation
            // sentence — the judge clamps the end), so LENGTH stores
            // verbatim here; L5 below is the stored-truncation law.
            self.regs[idx] = if offset & 4 == 0 {
                value & 0x303
            } else {
                value & 0x0FFF_07FF
            };
            return;
        }
        // L5 NSWMR (geom 3, 0x30..0x44): reserved bits 31:28+15:11 read
        // 0 (RM0438 §5.5.6/7) and LENGTH saturates ON WRITE into the
        // store: START+LENGTH over 2048 truncates LENGTH to
        // (0x800 - START), and reads return the truncated value.
        if self.l5_tzsc && (0x30..0x44).contains(&offset) {
            let start = value & 0x7FF;
            let length = ((value >> 16) & 0xFFF).min(0x800 - start);
            self.regs[idx] = (value & 0x0FFF_07FF & !(0xFFF << 16))
                | (length << 16);
            return;
        }
        match offset {
            // CR.LCK freezes SECCFGR/PRIVCFGR writes until reset.
            // Bits 31:1 reserved (RM0456 §5.6.1 / RM0438 §5.5.1) —
            // only LCK[0] stores.
            0x00 => {
                if self.tzsc_lock || !sp_ok(self) {
                    return;
                }
                self.regs[idx] = value & 0x1;
                self.tzsc_lock = value & 1 == 1;
            }
            // SECCFGRx: secure-only write; a bit whose PRIV is set wants
            // a Secure+privileged writer (RM0456 §5.6.2).
            0x10..0x1C => {
                if self.tzsc_lock {
                    return;
                }
                if !secure {
                    let f = sys.p.gtzc_tzsc_flag(self.inst);
                    sys.p.gtzc_raise(f.0, f.1, f.2);
                    return;
                }
                self.regs[idx] = if priv_ {
                    value
                } else {
                    let priv_reg = self.regs[idx + 4];
                    (value & !priv_reg) | (self.regs[idx] & priv_reg)
                };
            }
            // PRIVCFGRx: privileged-only write; a bit whose SEC is set
            // wants Secure+privileged (RM0456 §5.6.5). NS writes land on
            // NS bits and flag iff they tried to move a SEC=1 bit.
            0x20..0x2C => {
                if self.tzsc_lock || !priv_ {
                    return;
                }
                if secure {
                    self.regs[idx] = value;
                } else {
                    let sec_reg = self.regs[idx - 4];
                    let old = self.regs[idx];
                    self.regs[idx] = (value & !sec_reg) | (old & sec_reg);
                    if (old ^ value) & sec_reg != 0 {
                        let f = sys.p.gtzc_tzsc_flag(self.inst);
                        sys.p.gtzc_raise(f.0, f.1, f.2);
                    }
                }
            }
            _ => self.regs[idx] = value,
        }
    }
}

impl Gtzc {
    pub(crate) fn kind(&self) -> u8 { self.kind }
    pub(crate) fn inst(&self) -> u8 { self.inst }
    pub(crate) fn mpcbb_no(&self) -> u8 { self.mpcbb_no }
    /// MPCBB super-block word (SEC @0x100 / PRIV @0x200).
    pub(crate) fn mpcbb_word(&self, sb: u32, priv_: bool) -> u32 {
        if sb >= 52 { return 0; }
        let base = if priv_ { 0x200 / 4 } else { 0x100 / 4 };
        self.regs[(base + sb) as usize]
    }
    pub(crate) fn mpcbb_cr(&self) -> u32 { self.regs[0] }
    /// TZSC SECCFGR/PRIVCFGR word for register `reg` (0..2).
    pub(crate) fn tzsc_word(&self, reg: u32, priv_: bool) -> u32 {
        let base = if priv_ { 0x20 } else { 0x10 };
        self.regs[((base + 4 * reg) / 4) as usize]
    }
    /// Raw TZSC register word at byte `off` (MPCWM CFGR/R, NSWMR).
    pub(crate) fn tzsc_reg(&self, off: u32) -> u32 {
        self.regs[(off / 4) as usize]
    }
    /// TZIC: latch SR(reg,bit); level = any (SR&IER)!=0.
    pub(crate) fn tzic_set(&mut self, reg: u8, bit: u8) {
        self.regs[(0x10 / 4 + reg as usize)] |= 1u32 << bit;
    }
    pub(crate) fn tzic_level(&self) -> bool {
        (0..4).any(|i| self.regs[i] & self.regs[4 + i] != 0)
    }
    /// Re-seed MPCBB SEC/PRIV fills for the current TZEN state
    /// (set_tzen before first run; §5.4.6 reset values).
    pub(crate) fn reseed_mpcbb(&mut self) {
        if self.kind != 0 { return; }
        let fill = if crate::system::gtzc_tzen() { 0xFFFF_FFFF } else { 0 };
        for i in 0..52 {
            self.regs[0x100 / 4 + i] = fill;
            self.regs[0x200 / 4 + i] = fill;
        }
        self.glock = false;
    }
}

/// One GTZC judge outcome (rsemu `Verdict`, MIT): the flag payload is
/// (TZIC instance, SR register index, bit) for `gtzc_raise`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GtzcVerdict {
    Pass,
    /// RAZ/WI, no flag, no fault (unprivileged -> privileged data).
    Silent,
    /// RAZ/WI + TZIC flag (security mismatch, data).
    Illegal(u8, u8, u8),
    /// Bus-error channel; flag raised iff `flag` is Some.
    Fault { flag: Option<(u8, u8, u8)> },
}

/// U5 securable-peripheral gates (RM0456 Tables 4/5 via rsemu-dev-stm32
/// GTZC1/GTZC2 port lists, MIT; bases from site/vendor/stm32u585.svd):
/// (base, instance, SECCFGR register, bit). Match window follows
/// the claimed slot span (see gtzc_judge_port deep-offset law).
const U5_PORTS: &[(u32, u8, u8, u8)] = &[
    (0x4000_0000, 1, 0, 0), (0x4000_0400, 1, 0, 1), (0x4000_0800, 1, 0, 2),
    (0x4000_0C00, 1, 0, 3), (0x4000_1000, 1, 0, 4), (0x4000_1400, 1, 0, 5),
    (0x4000_2C00, 1, 0, 6), (0x4000_3000, 1, 0, 7), (0x4000_3800, 1, 0, 8),
    (0x4000_4400, 1, 0, 9), (0x4000_4800, 1, 0, 10), (0x4000_4C00, 1, 0, 11),
    (0x4000_5000, 1, 0, 12), (0x4000_5400, 1, 0, 13), (0x4000_5800, 1, 0, 14),
    (0x4000_6000, 1, 0, 15), (0x4000_8400, 1, 0, 16), (0x4000_9400, 1, 0, 17),
    (0x4000_A400, 1, 0, 18), (0x4000_DC00, 1, 0, 19),
    (0x4001_2C00, 1, 1, 0), (0x4001_3000, 1, 1, 1), (0x4001_3400, 1, 1, 2),
    (0x4001_3800, 1, 1, 3), (0x4001_4000, 1, 1, 4), (0x4001_4400, 1, 1, 5),
    (0x4001_4800, 1, 1, 6), (0x4001_5400, 1, 1, 7), (0x4001_5800, 1, 1, 8),
    (0x4002_5000, 1, 2, 0), (0x4002_1000, 1, 2, 1), (0x4002_1400, 1, 2, 2),
    (0x4002_3000, 1, 2, 3), (0x4002_4000, 1, 2, 4), (0x4002_B000, 1, 2, 5),
    (0x4003_0400, 1, 2, 6), (0x4003_1400, 1, 2, 7), (0x4202_8000, 1, 2, 8),
    (0x4202_C000, 1, 2, 9), (0x4204_0000, 1, 2, 10), (0x420C_0000, 1, 2, 11),
    (0x420C_0400, 1, 2, 12), (0x420C_0800, 1, 2, 13), (0x420C_2000, 1, 2, 14),
    (0x420C_0C00, 1, 2, 15), (0x420C_4000, 1, 2, 16), (0x420C_8000, 1, 2, 17),
    (0x420C_8C00, 1, 2, 18), (0x420D_0400, 1, 2, 19), (0x420D_1400, 1, 2, 20),
    (0x420D_2400, 1, 2, 21), (0x4002_6000, 1, 2, 22),
    (0x4600_2000, 2, 0, 0), (0x4600_2400, 2, 0, 1), (0x4600_2800, 2, 0, 2),
    (0x4600_4400, 2, 0, 3), (0x4600_4800, 2, 0, 4), (0x4600_4C00, 2, 0, 5),
    (0x4600_5000, 2, 0, 6), (0x4600_5400, 2, 0, 7), (0x4602_1000, 2, 0, 8),
    (0x4600_7400, 2, 0, 9), (0x4602_1800, 2, 0, 11), (0x4602_4000, 2, 0, 12),
];

/// H5 securable peripherals (GTZC1_TZSC SECCFGR1-3 bit maps from
/// site/vendor/stm32h563.svd, cross-checked against its TZIC SR1-3
/// fields; bases from the same SVD). I3C1/HDMICEC/LPUART1/SAES/PKA/
/// OCTOSPI1 have no SVD peripheral entries (no slots to gate) and are
/// omitted. Match window follows the claimed slot span.
const H5_PORTS: &[(u32, u8, u8, u8)] = &[
    (0x4000_0000, 1, 0, 0), (0x4000_0400, 1, 0, 1), (0x4000_0800, 1, 0, 2),
    (0x4000_0C00, 1, 0, 3), (0x4000_1000, 1, 0, 4), (0x4000_1400, 1, 0, 5),
    (0x4000_1800, 1, 0, 6), (0x4000_1C00, 1, 0, 7), (0x4000_2000, 1, 0, 8),
    (0x4000_2C00, 1, 0, 9), (0x4000_3000, 1, 0, 10), (0x4000_3800, 1, 0, 11),
    (0x4000_3C00, 1, 0, 12), (0x4000_4400, 1, 0, 13), (0x4000_4800, 1, 0, 14),
    (0x4000_4C00, 1, 0, 15), (0x4000_5000, 1, 0, 16), (0x4000_5400, 1, 0, 17),
    (0x4000_5800, 1, 0, 18), (0x4000_6000, 1, 0, 20), (0x4000_6400, 1, 0, 21),
    (0x4000_6800, 1, 0, 22), (0x4000_6C00, 1, 0, 23), (0x4202_8400, 1, 0, 25),
    (0x4000_7800, 1, 0, 26), (0x4000_7C00, 1, 0, 27), (0x4000_8000, 1, 0, 28),
    (0x4000_8400, 1, 0, 29), (0x4000_8C00, 1, 0, 30), (0x4000_9400, 1, 0, 31),
    (0x4000_A400, 1, 1, 0), (0x4000_A800, 1, 1, 1), (0x4000_DC00, 1, 1, 2),
    (0x4001_2C00, 1, 1, 8), (0x4001_3000, 1, 1, 9), (0x4001_3400, 1, 1, 10),
    (0x4001_3800, 1, 1, 11), (0x4001_4000, 1, 1, 12), (0x4001_4400, 1, 1, 13),
    (0x4001_4800, 1, 1, 14), (0x4001_4C00, 1, 1, 15), (0x4001_5000, 1, 1, 16),
    (0x4001_5400, 1, 1, 17), (0x4001_5800, 1, 1, 18), (0x4001_6000, 1, 1, 19),
    (0x4400_2000, 1, 1, 24), (0x4400_2800, 1, 1, 26), (0x4400_2C00, 1, 1, 27),
    (0x4400_4400, 1, 1, 28), (0x4400_4800, 1, 1, 29), (0x4400_4C00, 1, 1, 30),
    (0x4400_5000, 1, 1, 31), (0x4400_5400, 1, 2, 0), (0x4400_7400, 1, 2, 1),
    (0x4002_3000, 1, 2, 8), (0x4002_3800, 1, 2, 9), (0x4002_3C00, 1, 2, 10),
    (0x4002_8000, 1, 2, 11), (0x4003_0400, 1, 2, 12), (0x4003_1400, 1, 2, 13),
    (0x4202_8000, 1, 2, 14), (0x4202_C000, 1, 2, 15), (0x420C_0400, 1, 2, 17),
    (0x420C_0800, 1, 2, 18), (0x4600_8000, 1, 2, 21), (0x4600_8C00, 1, 2, 22),
    (0x4700_0400, 1, 2, 23), (0x4002_6000, 1, 2, 26),
];

/// L5 securable peripherals (GTZC_TZSC SECCFGR1-2 from
/// site/vendor/stm32l552.svd, cross-checked against its TZIC SR1-2
/// fields). AES/PKA have no SVD peripheral entries and are omitted.
const L5_PORTS: &[(u32, u8, u8, u8)] = &[
    (0x4000_0000, 1, 0, 0), (0x4000_0400, 1, 0, 1), (0x4000_0800, 1, 0, 2),
    (0x4000_0C00, 1, 0, 3), (0x4000_1000, 1, 0, 4), (0x4000_1400, 1, 0, 5),
    (0x4000_2C00, 1, 0, 6), (0x4000_3000, 1, 0, 7), (0x4000_3800, 1, 0, 8),
    (0x4000_3C00, 1, 0, 9), (0x4000_4400, 1, 0, 10), (0x4000_4800, 1, 0, 11),
    (0x4000_4C00, 1, 0, 12), (0x4000_5000, 1, 0, 13), (0x4000_5400, 1, 0, 14),
    (0x4000_5800, 1, 0, 15), (0x4000_5C00, 1, 0, 16), (0x4000_6000, 1, 0, 17),
    (0x4000_7400, 1, 0, 18), (0x4000_7800, 1, 0, 19), (0x4000_7C00, 1, 0, 20),
    (0x4000_8000, 1, 0, 21), (0x4000_8400, 1, 0, 22), (0x4000_9400, 1, 0, 23),
    (0x4000_9800, 1, 0, 24), (0x4000_A400, 1, 0, 25), (0x4000_D400, 1, 0, 26),
    (0x4000_DC00, 1, 0, 27), (0x4001_0030, 1, 0, 28), (0x4001_0200, 1, 0, 29),
    (0x4001_2C00, 1, 0, 30), (0x4001_3000, 1, 0, 31), (0x4001_3400, 1, 1, 0),
    (0x4001_3800, 1, 1, 1), (0x4001_4000, 1, 1, 2), (0x4001_4400, 1, 1, 3),
    (0x4001_4800, 1, 1, 4), (0x4001_5400, 1, 1, 5), (0x4001_5800, 1, 1, 6),
    (0x4001_6000, 1, 1, 7), (0x4002_3000, 1, 1, 8), (0x4002_4000, 1, 1, 9),
    (0x4003_0400, 1, 1, 10), (0x4202_8000, 1, 1, 11), (0x420C_0400, 1, 1, 13),
    (0x420C_0800, 1, 1, 14), (0x420C_8000, 1, 1, 16), (0x4402_0000, 1, 1, 17),
    (0x4402_1000, 1, 1, 18),
];

/// One MPCWM-gated memory window (RM0456 Table 31 + HAL
/// `HAL_GTZC_TZSC_MPCWM_ConfigMemAttributes` MemBaseAddress switch;
/// bases/sizes from CMSIS stm32u585xx.h / stm32h563xx.h). `cfgr0`/`r0`
/// are the first subregion's TZSC offsets; `same_b` is a second
/// subregion governing the SAME memory (overlap AND-law applies).
/// H5's MPCWM3B/MPCWM4B govern *different* memories (SDRAM banks), so
/// they appear as single-subregion windows pointing at the B registers
/// (HAL H5 switch). BKPSRAM appears at both aliases (NS 0x40036400 /
/// S 0x50036400, RM0456 ch.2 map; judge is context-based, alias-free,
/// like the MPCBB SRAM judge).
struct MpcwmWin {
    base: u32,
    size: u32,
    gran: u32,
    cfgr0: u32,
    r0: u32,
    same_b: Option<(u32, u32)>,
    flag: (u8, u8, u8),
}

const U5_MPCWM: &[MpcwmWin] = &[
    // MPCWM1 OCTOSPI1, MPCWM2 FMC_BANK1, MPCWM3 FMC_BANK3 (A only),
    // MPCWM4 BKPSRAM (A only, 32B granule), MPCWM5 OCTOSPI2.
    // Flags: TZIC1 SR4 OCTOSPI1_MEMF=16, FSMC_MEMF=17 (shared 2+3),
    // BKPSRAMF=18, OCTOSPI2_MEMF=19 (SVD SR4 field census).
    MpcwmWin { base: 0x9000_0000, size: 0x1000_0000, gran: 0x2_0000, cfgr0: 0x40, r0: 0x44, same_b: Some((0x48, 0x4C)), flag: (1, 3, 16) },
    MpcwmWin { base: 0x6000_0000, size: 0x1000_0000, gran: 0x2_0000, cfgr0: 0x50, r0: 0x54, same_b: Some((0x58, 0x5C)), flag: (1, 3, 17) },
    MpcwmWin { base: 0x8000_0000, size: 0x1000_0000, gran: 0x2_0000, cfgr0: 0x60, r0: 0x64, same_b: None, flag: (1, 3, 17) },
    MpcwmWin { base: 0x4003_6400, size: 0x800, gran: 32, cfgr0: 0x70, r0: 0x74, same_b: None, flag: (1, 3, 18) },
    MpcwmWin { base: 0x5003_6400, size: 0x800, gran: 32, cfgr0: 0x70, r0: 0x74, same_b: None, flag: (1, 3, 18) },
    MpcwmWin { base: 0x7000_0000, size: 0x1000_0000, gran: 0x2_0000, cfgr0: 0x80, r0: 0x84, same_b: Some((0x88, 0x8C)), flag: (1, 3, 19) },
];

const H5_MPCWM: &[MpcwmWin] = &[
    // MPCWM1 OCTOSPI1, MPCWM2 FMC_BANK1, MPCWM3A FMC_BANK3,
    // MPCWM3B FMC_SDRAM_BANK_1, MPCWM4A BKPSRAM (4K), MPCWM4B
    // FMC_SDRAM_BANK_2. Flags: SR4 OCTOSPI1_MEMF=18, FMC_MEMF=19
    // (shared MPCWM2/3/4B), BKPSRAMF=20 (H563 SVD SR4 census).
    MpcwmWin { base: 0x9000_0000, size: 0x1000_0000, gran: 0x2_0000, cfgr0: 0x40, r0: 0x44, same_b: Some((0x48, 0x4C)), flag: (1, 3, 18) },
    MpcwmWin { base: 0x6000_0000, size: 0x1000_0000, gran: 0x2_0000, cfgr0: 0x50, r0: 0x54, same_b: Some((0x58, 0x5C)), flag: (1, 3, 19) },
    MpcwmWin { base: 0x8000_0000, size: 0x1000_0000, gran: 0x2_0000, cfgr0: 0x60, r0: 0x64, same_b: None, flag: (1, 3, 19) },
    MpcwmWin { base: 0xC000_0000, size: 0x1000_0000, gran: 0x2_0000, cfgr0: 0x68, r0: 0x6C, same_b: None, flag: (1, 3, 19) },
    MpcwmWin { base: 0x4003_6400, size: 0x1000, gran: 32, cfgr0: 0x70, r0: 0x74, same_b: None, flag: (1, 3, 20) },
    MpcwmWin { base: 0x5003_6400, size: 0x1000, gran: 32, cfgr0: 0x70, r0: 0x74, same_b: None, flag: (1, 3, 20) },
    MpcwmWin { base: 0xD000_0000, size: 0x1000_0000, gran: 0x2_0000, cfgr0: 0x78, r0: 0x7C, same_b: None, flag: (1, 3, 19) },
];

/// L5 NSWMR windows (RM0438 Table 24 + §5.5.6/7; bases from CMSIS
/// stm32l552xx.h OCTOSPI1_BASE/FMC_BANK1/FMC_BANK3). No BKPSRAM MPCWM
/// on L5 (Table 24 lists OCTOSPI/FMC_NOR/FMC_NAND only; the HAL switch
/// likewise has no BKPSRAM case — backup SRAM is a TZSC port, not a
/// watermark).
///
/// Flags (TZIC SR3, RM0438 §5.7.6 + CMSIS GTZC_CFGR3 positions):
/// OCTOSPI1_MEMF@3 for MPCWM1 (OCTOSPI); FMC_MEMF@2 SHARED by MPCWM2
/// (FMC_NOR) and MPCWM3 (FMC_NAND) — RM §5.7.6: "illegal access flag
/// for FMC NAND and FMC NOR memory interface" (IER3 §5.7.3 and FCR3
/// §5.7.9 word it identically; U5/H5 FMC-shared pattern). There is no
/// distinct MPCWM3F bit. NOTE the in-tree SVD SR3 fields are named
/// MPCWM1F@2/MPCWM2F@3 with bare-name descriptions: read as instance
/// attributions that swaps the bits vs RM+CMSIS (both agree bit2=FMC_MEM,
/// bit3=OCTOSPI1_MEM in stm32l552xx.h and stm32l562xx.h, Arduino-core and
/// TF-M copies alike) — RM/CMSIS win; §180 followed the SVD names.
struct L5MpcwmWin {
    base: u32,
    size: u32,
    reg_a: u32,
    has_b: bool,
    flag: (u8, u8, u8),
}
const L5_MPCWM: &[L5MpcwmWin] = &[
    L5MpcwmWin { base: 0x9000_0000, size: 0x1000_0000, reg_a: 0x30, has_b: true, flag: (1, 2, 3) },
    L5MpcwmWin { base: 0x6000_0000, size: 0x1000_0000, reg_a: 0x38, has_b: true, flag: (1, 2, 2) },
    L5MpcwmWin { base: 0x8000_0000, size: 0x1000_0000, reg_a: 0x40, has_b: false, flag: (1, 2, 2) },
];

impl super::Peripherals {
    /// Record GTZC slot indices + family geometry (called at the end
    /// of finish_registration, after the sort) and latch the
    /// system-level presence mirror the mem hot path gates on.
    pub(crate) fn gtzc_scan(&mut self) {
        self.gtzc_mpcbb = [None; 4];
        self.gtzc_tzsc = [None; 2];
        self.gtzc_tzic = [None; 2];
        for (i, slot) in self.peripherals.iter().enumerate() {
            match slot.peripheral.borrow_mut().as_any_mut()
                .downcast_mut::<Gtzc>()
            {
                Some(g) if g.kind == 0 && (1..=4).contains(&g.mpcbb_no) => {
                    self.gtzc_mpcbb[(g.mpcbb_no - 1) as usize] = Some(i);
                }
                Some(g) if g.kind == 2 => {
                    self.gtzc_tzsc[(g.inst - 1) as usize] = Some(i);
                }
                Some(g) if g.kind == 3 => {
                    self.gtzc_tzic[(g.inst - 1) as usize] = Some(i);
                }
                _ => {}
            }
        }
        self.gtzc_geom = if self.gtzc_tzsc[1].is_some() || self.gtzc_mpcbb[3].is_some() {
            1 // U5: GTZC1 + GTZC2
        } else if self.gtzc_mpcbb[2].is_some() {
            2 // H5: GTZC1 MPCBB1-3 (SRAM1 256K, SRAM3 320K)
        } else if self.gtzc_tzsc[0].is_some() {
            3 // L5: single GTZC, MPCBB1/2
        } else {
            0
        };
        crate::system::set_gtzc_present(self.gtzc_geom != 0);
    }

    /// MPCBBz clock-security predicate (RM0456 §5.8.1/§5.11.1
    /// INVSECSTATE; RM0481 §5.8.1 identical): the SRAM clocks of
    /// instance z are secure iff (any secure block exists in MPCBBz)
    /// XOR INVSECSTATEz. False when the instance is absent.
    fn gtzc_mpcbb_clock_secure(&self, no: u8) -> bool {
        let Some(&slot_idx) = self.gtzc_mpcbb.get((no - 1) as usize)
            .and_then(|s| s.as_ref()) else { return false };
        let (any_secure, cr) = {
            let mut cell = self.peripherals[slot_idx].peripheral.borrow_mut();
            let g = match cell.as_any_mut().downcast_mut::<Gtzc>() {
                Some(g) => g,
                None => return false,
            };
            let mut any = false;
            for sb in 0..self.gtzc_superblocks(no) {
                if g.mpcbb_word(sb, false) != 0 { any = true; break; }
            }
            (any, g.mpcbb_cr())
        };
        any_secure ^ (cr & (1 << 30) != 0)
    }

    /// Denied-bit mask for one RCC register offset under the
    /// INVSECSTATE consumer: bits whose SRAM clock is MPCBB-secure
    /// (the RCC model RAZ/WI-masks them for NS accesses per RM0456
    /// §11.5.1 — no event). 0 when GTZC enforcement is off / TZEN=0
    /// (§11.5.1: TZ disabled => all RCC registers nonsecure).
    /// Tables: (offset, MPCBB no, RCC bit) per family SVD census —
    /// U5 ENR+SMEN (geom1), H5 ENR+LPENR (geom2: ENR @0x8C swaps
    /// SRAM2/3 vs U5 — SRAM2EN@31/SRAM3EN@30 — but LPENR @0xB4 does
    /// NOT swap: SRAM2LPEN@30/SRAM3LPEN@31, stm32h563.svd fields;
    /// the pre-reseat pinned table had the LPENR pair swapped),
    /// L5 SMEN only (geom3, bit 9).
    pub(crate) fn gtzc_rcc_sram_clock_mask(&self, offset: u32) -> u32 {
        if !crate::system::gtzc_enforcement() || !crate::system::gtzc_tzen() {
            return 0;
        }
        let table: &[(u32, u8, u8)] = match self.gtzc_geom {
            1 => &[
                (0x88, 1, 31), (0x8C, 2, 30), (0xB0, 1, 31), (0xB4, 2, 30),
                (0x8C, 3, 31), (0xB4, 3, 31), (0x94, 4, 31), (0xBC, 4, 31),
            ],
            2 => &[
                (0x88, 1, 31), (0xB0, 1, 31),
                (0x8C, 2, 31), (0xB4, 2, 30),
                (0x8C, 3, 30), (0xB4, 3, 31),
            ],
            3 => &[(0x68, 1, 9), (0x6C, 2, 9)],
            _ => &[],
        };
        let mut mask = 0u32;
        for &(off, no, bit) in table {
            if off != offset {
                continue;
            }
            if self.gtzc_mpcbb_clock_secure(no) {
                mask |= 1u32 << bit;
            }
        }
        mask
    }

    /// Super-blocks per MPCBB number (1..=4) by family geometry:
    /// U5 192K/64K/512K + SRAM4 16K (RM0456 Table 33, rsemu);
    /// H5 256K/64K/320K (RM0481 Table via datasheet census);
    /// L5 192K/64K (L5 GTZC chapter; board totals 192K cap the Vec,
    /// the judge windows are silicon addresses regardless).
    fn gtzc_superblocks(&self, no: u8) -> u32 {
        match (self.gtzc_geom, no) {
            (1, 1) | (3, 1) => 12,
            (1, 2) | (2, 2) | (3, 2) => 4,
            (1, 3) => 32,
            (1, 4) => 1,
            (2, 1) => 16,
            (2, 3) => 20,
            _ => 0,
        }
    }

    /// TZIC flag (inst, reg, bit) for an SRAM access / MPCBB register
    /// access / the TZSC / the TZIC itself, per family SVD SR maps
    /// (U5 SR4 bits 24+2k & 14/15; H5 SR4 24+2k & 16/17; L5 SR3).
    fn gtzc_sram_flag(&self, inst: u8, no: u8) -> (u8, u8, u8) {
        if self.gtzc_geom == 3 {
            return (1, 2, 4 + 2 * (no - 1));
        }
        if inst == 2 {
            return (2, 1, 24);
        }
        (1, 3, 24 + 2 * (no - 1))
    }
    fn gtzc_reg_flag(&self, inst: u8, no: u8) -> (u8, u8, u8) {
        let (_, r, b) = self.gtzc_sram_flag(inst, no);
        (inst, r, b + 1)
    }
    fn gtzc_tzsc_flag(&self, inst: u8) -> (u8, u8, u8) {
        match (self.gtzc_geom, inst) {
            (3, _) => (1, 2, 0),
            (_, 2) => (2, 1, 14),
            (2, _) => (1, 3, 16),
            _ => (1, 3, 14),
        }
    }
    fn gtzc_tzic_flag(&self, inst: u8) -> (u8, u8, u8) {
        match (self.gtzc_geom, inst) {
            (3, _) => (1, 2, 1),
            (_, 2) => (2, 1, 15),
            (2, _) => (1, 3, 17),
            _ => (1, 3, 15),
        }
    }

    /// Latch a TZIC flag and re-evaluate the IRQ8 level.
    pub fn gtzc_raise(&self, inst: u8, reg: u8, bit: u8) {
        if let Some(&i) = self.gtzc_tzic.get((inst - 1) as usize).and_then(|s| s.as_ref()) {
            if let Some(g) = self.peripherals[i].peripheral.borrow_mut()
                .as_any_mut().downcast_mut::<Gtzc>()
            {
                g.tzic_set(reg, bit);
            }
        }
        self.gtzc_refresh_irq();
    }

    /// Drive NVIC IRQ8 to the (SR&IER)!=0 level across both TZICs.
    pub fn gtzc_refresh_irq(&self) {
        let mut level = false;
        for s in self.gtzc_tzic.iter().flatten() {
            if let Some(g) = self.peripherals[*s].peripheral.borrow_mut()
                .as_any_mut().downcast_mut::<Gtzc>()
            {
                level |= g.tzic_level();
            }
        }
        let mut nvic = self.nvic.borrow_mut();
        if level {
            nvic.set_intr_pending(8);
        } else {
            nvic.clear_pending(8);
        }
    }

    /// Re-seed every MPCBB fill for the current TZEN state.
    pub fn gtzc_reseed_mpcbb(&self) {
        for s in self.gtzc_mpcbb.iter().flatten() {
            if let Some(g) = self.peripherals[*s].peripheral.borrow_mut()
                .as_any_mut().downcast_mut::<Gtzc>()
            {
                g.reseed_mpcbb();
            }
        }
    }

    /// The §5.4.2 judge for one guest access (data or fetch). Pure
    /// query: callers raise flags / pend faults per the verdict.
    /// `write` matters only for register windows (SECCFGR/PRIVCFGR
    /// write gates); SRAM/port outcomes are read/write symmetric.
    pub fn gtzc_judge(&self, addr: u32, len: u32, write: bool, fetch: bool) -> GtzcVerdict {
        let secure = crate::system::current_secure();
        let priv_ = crate::system::current_privileged()
            && !crate::system::mpu_force_unpriv();
        self.gtzc_judge_ctx(addr, len, write, fetch, secure, priv_)
    }

    /// The judge with an explicit master context (DMA-master
    /// attribution, §dmaattr): `secure`/`priv_` are the transferring
    /// master's attrs snapshotted at stage time, not the CPU's. The
    /// CPU-path wrapper above passes the live CPU context; DMA drains
    /// pass the DmaTransfer snapshot.
    pub fn gtzc_judge_ctx(&self, addr: u32, len: u32, write: bool, fetch: bool,
                          secure: bool, priv_: bool) -> GtzcVerdict {
        if self.gtzc_geom == 0 {
            return GtzcVerdict::Pass;
        }
        let tzen = crate::system::gtzc_tzen();
        if let Some(v) = self.gtzc_judge_sram(addr, len, fetch, secure, priv_, tzen) {
            return v;
        }
        if let Some(v) = self.gtzc_judge_regs(addr, write, fetch, secure, priv_) {
            return v;
        }
        if let Some(v) = self.gtzc_judge_aware(addr, write, fetch, secure, priv_, tzen) {
            return v;
        }
        if let Some(v) = self.gtzc_judge_port(addr, fetch, secure, priv_, tzen) {
            return v;
        }
        if let Some(v) = self.gtzc_judge_mpcwm(addr, len, fetch, secure, priv_, tzen) {
            return v;
        }
        GtzcVerdict::Pass
    }

    /// One DMA-master side judged + flagged (Rust sync drain and the
    /// JS `gtzc_judge_dma` export share this): 0 = pass, 1 = silent
    /// (RAZ/WI, no flag), 2 = denied (TZIC flag raised). A denied read
    /// returns zeros and a denied write is dropped by the caller; the
    /// transfer still completes (RM0438 Table 12 fn1).
    pub fn gtzc_judge_dma_side(&self, addr: u32, len: u32, write: bool,
                               secure: bool, priv_: bool) -> u32 {
        use GtzcVerdict::*;
        match self.gtzc_judge_ctx(addr, len, write, false, secure, priv_) {
            Pass => 0,
            Silent => 1,
            Illegal(inst, reg, bit) => {
                self.gtzc_raise(inst, reg, bit);
                2
            }
            Fault { flag } => {
                if let Some((inst, reg, bit)) = flag {
                    self.gtzc_raise(inst, reg, bit);
                }
                2
            }
        }
    }

    /// DMA2D master attrs from TZSC (RM0456: DMA2DSEC/DMA2DPRIV =
    /// SECCFGR3/PRIVCFGR3 bit5 on GTZC1; rsemu-dev-stm32 MasterAttrs
    /// pattern). Returns (secure, privileged, enforcement_active).
    /// Geom 1 only: the H5/L5 SVDs carry no DMA2D peripheral and no
    /// TZSC DMA2D bit, so their (unused) DMA2D model never judges.
    pub fn gtzc_dma2d_attrs(&self) -> (bool, bool, bool) {
        let enforce = crate::system::gtzc_enforcement();
        if self.gtzc_geom != 1 {
            return (false, false, enforce);
        }
        let Some(&idx) = self.gtzc_tzsc[0].as_ref() else {
            return (false, false, enforce);
        };
        let (secw, privw) = {
            let mut cell = self.peripherals[idx].peripheral.borrow_mut();
            let Some(g) = cell.as_any_mut().downcast_mut::<Gtzc>() else {
                return (false, false, enforce);
            };
            (g.tzsc_word(2, false), g.tzsc_word(2, true))
        };
        (secw & (1 << 5) != 0, privw & (1 << 5) != 0, enforce)
    }

    fn gtzc_judge_sram(
        &self, addr: u32, len: u32, fetch: bool, secure: bool, priv_: bool, tzen: bool,
    ) -> Option<GtzcVerdict> {
        // Locate (window offset, [(mpcbb_no, superblock) per block]).
        // Main SRAM: NS alias @0x20000000, Secure alias @0x30000000,
        // MPCBB1..3 contiguous. SRAM4 (U5): @0x28000000/@0x38000000.
        let main_total: u32 = (1..=3).map(|n| self.gtzc_superblocks(n)).sum::<u32>() * 16 * 1024;
        let (off, is_sram4) = if addr >= 0x2000_0000 && addr.wrapping_sub(0x2000_0000) < main_total {
            (addr - 0x2000_0000, false)
        } else if addr >= 0x3000_0000 && addr.wrapping_sub(0x3000_0000) < main_total {
            (addr - 0x3000_0000, false)
        } else if self.gtzc_geom == 1 && addr >= 0x2800_0000 && addr.wrapping_sub(0x2800_0000) < 16 * 1024 {
            (addr - 0x2800_0000, true)
        } else if self.gtzc_geom == 1 && addr >= 0x3800_0000 && addr.wrapping_sub(0x3800_0000) < 16 * 1024 {
            (addr - 0x3800_0000, true)
        } else {
            return None;
        };
        let len = len.max(1);
        let first = off / 512;
        let last = (off + len - 1) / 512;
        let mut silent = false;
        for block in first..=last {
            let (no, sb): (u8, u32) = if is_sram4 {
                (4, block)
            } else {
                let mut acc = 0u32;
                let mut found = None;
                for n in 1..=3u8 {
                    let blocks = self.gtzc_superblocks(n) * 32;
                    if block < acc + blocks {
                        found = Some((n, (block - acc) / 32));
                        break;
                    }
                    acc += blocks;
                }
                match found { Some(v) => v, None => continue }
            };
            let inst = if no == 4 { 2 } else { 1 };
            let flag = self.gtzc_sram_flag(inst, no);
            let Some(&slot_idx) = self.gtzc_mpcbb.get((no - 1) as usize)
                .and_then(|s| s.as_ref()) else { continue };
            let (secw, privw, cr) = {
                let mut cell = self.peripherals[slot_idx].peripheral.borrow_mut();
                let g = cell.as_any_mut().downcast_mut::<Gtzc>()?;
                (g.mpcbb_word(sb, false), g.mpcbb_word(sb, true), g.mpcbb_cr())
            };
            // L5 MPCBB has no PRIVCFGR (CMSIS GTZC_MPCBB_TypeDef: CR +
            // LCKVTR + VCTR only) — blocks carry no privilege dimension.
            let privw = if self.gtzc_geom == 3 { 0 } else { privw };
            let bit = 1u32 << (block % 32);
            if tzen {
                let illegal = if secw & bit != 0 {
                    !secure
                } else {
                    secure && (fetch || cr & (1 << 31) == 0)
                };
                if illegal {
                    return Some(if fetch {
                        GtzcVerdict::Fault { flag: Some(flag) }
                    } else {
                        GtzcVerdict::Illegal(flag.0, flag.1, flag.2)
                    });
                }
            }
            if privw & bit != 0 && !priv_ {
                if fetch {
                    return Some(GtzcVerdict::Fault { flag: None });
                }
                silent = true;
            }
        }
        Some(if silent { GtzcVerdict::Silent } else { GtzcVerdict::Pass })
    }

    fn gtzc_judge_regs(
        &self, addr: u32, write: bool, fetch: bool, secure: bool, priv_: bool,
    ) -> Option<GtzcVerdict> {
        // Find a GTZC register slot containing addr.
        let mut hit: Option<(usize, u32, u8, u8, u8)> = None; // idx, off, kind, inst, no
        let mut consider = |idxs: &[Option<usize>], kind: u8, hit: &mut Option<(usize, u32, u8, u8, u8)>| {
            for s in idxs.iter().flatten() {
                let slot = &self.peripherals[*s];
                if slot.start <= addr && addr < slot.end {
                    *hit = Some((*s, addr - slot.start, kind, 0, 0));
                }
            }
        };
        consider(&self.gtzc_tzsc, 2, &mut hit);
        consider(&self.gtzc_tzic, 3, &mut hit);
        consider(&self.gtzc_mpcbb, 0, &mut hit);
        let (idx, off, kind, _, _) = hit?;
        let (inst, no) = {
            let mut cell = self.peripherals[idx].peripheral.borrow_mut();
                let g = cell.as_any_mut().downcast_mut::<Gtzc>()?;
            (g.inst(), g.mpcbb_no())
        };
        if fetch {
            // rsemu register fetch: bus error, no flag.
            return Some(GtzcVerdict::Fault { flag: None });
        }
        let sp_only = |flag: (u8, u8, u8)| {
            if !secure {
                GtzcVerdict::Illegal(flag.0, flag.1, flag.2)
            } else if !priv_ {
                GtzcVerdict::Silent
            } else {
                GtzcVerdict::Pass
            }
        };
        let v = match kind {
            3 => sp_only(self.gtzc_tzic_flag(inst)),
            2 => match off {
                0x10..0x1C => if write && !secure {
                    let f = self.gtzc_tzsc_flag(inst);
                    GtzcVerdict::Illegal(f.0, f.1, f.2)
                } else { GtzcVerdict::Pass },
                0x20..0x2C => if write && !priv_ {
                    GtzcVerdict::Silent
                } else { GtzcVerdict::Pass },
                _ => sp_only(self.gtzc_tzsc_flag(inst)),
            },
            _ => match off {
                0x100..0x200 => if write && !secure {
                    let f = self.gtzc_reg_flag(inst, no);
                    GtzcVerdict::Illegal(f.0, f.1, f.2)
                } else { GtzcVerdict::Pass },
                0x200..0x300 => if write && !priv_ {
                    GtzcVerdict::Silent
                } else { GtzcVerdict::Pass },
                _ => sp_only(self.gtzc_reg_flag(inst, no)),
            },
        };
        Some(v)
    }

    fn gtzc_judge_port(
        &self, addr: u32, fetch: bool, secure: bool, priv_: bool, tzen: bool,
    ) -> Option<GtzcVerdict> {
        let ports: &[(u32, u8, u8, u8)] = match self.gtzc_geom {
            2 => H5_PORTS,
            3 => L5_PORTS,
            _ => U5_PORTS,
        };
        // Deep-offset coverage: the gate window is the peripheral's
        // claimed slot span (slots carry end addresses — PKA +0x2000,
        // OTG_FS +0x5000), not a fixed first-0x400. Slot-exact match
        // first (the slot containing addr whose start is a port
        // base); otherwise the nearest preceding port whose window
        // covers addr, window = max(0x400, slot span at base,
        // silicon-span override). Overrides cover blocks whose SVD
        // span exceeds the generic 0x400 slot cap (DMA2D CLUTs at
        // +0x400/+0x800 -> span 0xC00, RM0456 §19.5.24; H5 ETH incl.
        // its DMA at +0x1000 -> span 0x1170, stm32h563.svd census).
        let slot_span_at = |base: u32| -> u32 {
            self.peripherals.iter()
                .find(|s| s.start == base)
                .map(|s| s.end - s.start)
                .unwrap_or(0)
        };
        let silicon_span = |base: u32| -> u32 {
            match base {
                0x4002_B000 => 0xC00,
                0x4002_8000 => 0x1170,
                _ => 0,
            }
        };
        let mut chosen: Option<&(u32, u8, u8, u8)> = None;
        if let Some(slot) = self.peripherals.iter()
            .find(|s| s.start <= addr && addr < s.end)
        {
            chosen = ports.iter().find(|&&(base, _, _, _)| base == slot.start);
        }
        if chosen.is_none() {
            let mut best_base = 0u32;
            for cand in ports {
                let base = cand.0;
                if addr < base { continue; }
                let span = 0x400.max(slot_span_at(base)).max(silicon_span(base));
                if addr.wrapping_sub(base) < span && (chosen.is_none() || base >= best_base) {
                    chosen = Some(cand);
                    best_base = base;
                }
            }
        }
        let &(_, inst, reg, bit) = chosen?;
        let flag = (inst, reg, bit);
        let (secw, privw) = {
            let &tzsc_idx = self.gtzc_tzsc.get((inst - 1) as usize)?.as_ref()?;
            let mut cell = self.peripherals[tzsc_idx].peripheral.borrow_mut();
                let g = cell.as_any_mut().downcast_mut::<Gtzc>()?;
            (g.tzsc_word(reg as u32, false), g.tzsc_word(reg as u32, true))
        };
        let mismatch = tzen && secw & (1u32 << bit) != 0 && !secure;
        if fetch {
            return Some(GtzcVerdict::Fault {
                flag: if mismatch { Some(flag) } else { None },
            });
        }
        if mismatch {
            return Some(GtzcVerdict::Illegal(flag.0, flag.1, flag.2));
        }
        if privw & (1u32 << bit) != 0 && !priv_ {
            return Some(GtzcVerdict::Silent);
        }
        Some(GtzcVerdict::Pass)
    }

    /// TrustZone-aware peripheral sources (RM0456 ch.3.5.5 roster;
    /// per-chapter event law in the scratch REPORT): FLASH/FLASH_REG
    /// and GPDMA/LPDMA channel accesses generate TZIC events on
    /// security mismatch (§7.5.1, §17.4.14, §18.4.14); RCC/PWR/EXTI/
    /// SYSCFG generate an event only on a nonsecure write to their
    /// SECCFGR (secured-function bits are RAZ/WI with NO event:
    /// §11.5.1, §10.8.1 Table 109, §23.6.6; SYSCFG_CSLCKR is always
    /// secure: §15.2.2 Table 131). Bases/offsets/SR bits per family
    /// SVD (U5 RM0456-pinned; H5/L5 SVD-pattern).
    fn gtzc_judge_aware(
        &self, addr: u32, write: bool, fetch: bool, secure: bool, priv_: bool, tzen: bool,
    ) -> Option<GtzcVerdict> {
        if let Some(v) = self.gtzc_judge_flash(addr, write, fetch, secure, priv_, tzen) {
            return Some(v);
        }
        // GPDMA/LPDMA channels.
        let gpdma_arms: &[(u32, (u8, u8, u8))] = match self.gtzc_geom {
            1 => &[(0x4002_0000, (1, 3, 0)), (0x4602_5000, (2, 1, 5))],
            2 => &[(0x4002_0000, (1, 3, 0)), (0x4002_1000, (1, 3, 1))],
            _ => &[],
        };
        for &(base, flag) in gpdma_arms {
            if let Some(v) = self.gtzc_judge_gpdma(base, flag, addr, fetch, secure, priv_, tzen) {
                return Some(v);
            }
        }
        // SECCFGR-write arms: (base, offset(s), flag).
        let cfg_arms: &[(u32, &[u32], (u8, u8, u8))] = match self.gtzc_geom {
            1 => &[
                (0x4602_0C00, &[0x110], (2, 1, 4)),       // RCC
                (0x4602_0800, &[0x30], (2, 1, 3)),        // PWR
                (0x4602_2000, &[0x14], (2, 1, 6)),        // EXTI
                (0x4600_0400, &[0x00], (2, 1, 0)),        // SYSCFG
            ],
            2 => &[
                (0x4402_0C00, &[0x110], (1, 3, 10)),      // RCC
                (0x4402_0800, &[0x100], (1, 3, 9)),       // PWR
                (0x4402_2000, &[0x14, 0x34], (1, 3, 11)), // EXTI 1+2
            ],
            3 => &[
                (0x4002_1000, &[0xB8], (1, 1, 25)),       // RCC
                (0x4000_7000, &[0x78], (1, 1, 20)),       // PWR
                (0x4002_F400, &[0x14, 0x38], (1, 1, 28)), // EXTI 1+2
            ],
            _ => &[],
        };
        for &(base, offs, flag) in cfg_arms {
            for &off in offs {
                if addr == base + off {
                    if fetch {
                        return Some(GtzcVerdict::Fault { flag: None });
                    }
                    if write && !secure && tzen {
                        return Some(GtzcVerdict::Illegal(flag.0, flag.1, flag.2));
                    }
                    return Some(GtzcVerdict::Pass);
                }
            }
        }
        // SYSCFG_CSLCKR (geom 1): secure-only register, any NS access
        // (read or write) generates the SYSCFG event (§15.2.2).
        if self.gtzc_geom == 1 && addr == 0x4600_0400 + 0x10 {
            if fetch {
                return Some(GtzcVerdict::Fault {
                    flag: if !secure && tzen { Some((2, 1, 0)) } else { None },
                });
            }
            if !secure && tzen {
                return Some(GtzcVerdict::Illegal(2, 1, 0));
            }
            return Some(GtzcVerdict::Pass);
        }
        None
    }

    /// FLASH_REG (secure-register offset set) + FLASH (secure pages,
    /// geom 1 only — the u5_layout store is the predicate source;
    /// H5/L5 FLASH models carry no SECWM seats, documented store).
    /// RM0456 §7.5.1/Table 68/Table 72.
    fn gtzc_judge_flash(
        &self, addr: u32, _write: bool, fetch: bool, secure: bool, priv_: bool, tzen: bool,
    ) -> Option<GtzcVerdict> {
        const FLASH_BASE: u32 = 0x4002_2000;
        let reg_flag: (u8, u8, u8) = match self.gtzc_geom {
            1 => (1, 3, 1),
            2 => (1, 3, 2),
            _ => (1, 1, 27),
        };
        if addr >= FLASH_BASE && addr.wrapping_sub(FLASH_BASE) < 0x400 {
            let off = addr - FLASH_BASE;
            let is_secure_reg = match self.gtzc_geom {
                2 => matches!(off, 0x08 | 0x14 | 0x24 | 0x2C | 0x34 | 0x44 | 0x68 | 0x88
                    | 0xE0 | 0xE4 | 0x1E0 | 0x1E4)
                    || (0xA0..0xB0).contains(&off) || (0x1A0..0x1B0).contains(&off),
                _ => matches!(off, 0x0C | 0x24 | 0x2C | 0x4C | 0x50 | 0x54 | 0x60 | 0x64 | 0xC0)
                    || (0x80..0xC0).contains(&off),
            };
            if !is_secure_reg {
                return None;
            }
            if fetch {
                return Some(GtzcVerdict::Fault {
                    flag: if !secure && tzen { Some(reg_flag) } else { None },
                });
            }
            if !secure && tzen {
                return Some(GtzcVerdict::Illegal(reg_flag.0, reg_flag.1, reg_flag.2));
            }
            // SPRIV (geom 1/3 store): secure-unprivileged to a secure
            // register is silent RAZ/WI (§7.5.7).
            if self.gtzc_geom != 2 && secure && !priv_ && tzen {
                if let Some(slot) = self.peripherals.iter().find(|s| s.start == FLASH_BASE) {
                    let mut cell = slot.peripheral.borrow_mut();
                    if let Some(f) = cell.as_any_mut().downcast_ref::<super::flash::Flash>() {
                        if f.u5_layout() && f.u5_word(0xC4) & 1 != 0 {
                            return Some(GtzcVerdict::Silent);
                        }
                    }
                }
            }
            return Some(GtzcVerdict::Pass);
        }
        // FLASH memory: geom 1, 2 MiB window, 1 MiB banks, 8 KiB pages.
        if self.gtzc_geom == 1
            && addr >= 0x0800_0000
            && addr.wrapping_sub(0x0800_0000) < 0x20_0000
        {
            let slot = self.peripherals.iter().find(|s| s.start == FLASH_BASE)?;
            let mut cell = slot.peripheral.borrow_mut();
            let f = cell.as_any_mut().downcast_ref::<super::flash::Flash>()?;
            if !f.u5_layout() {
                return None;
            }
            let rel = addr - 0x0800_0000;
            let bank = rel / 0x10_0000;
            let page = (rel % 0x10_0000) / 0x2000;
            let wm = f.u5_word(if bank == 0 { 0x50 } else { 0x60 });
            let (pstrt, pend) = (wm & 0xFF, (wm >> 16) & 0xFF);
            let bb_word = f.u5_word(
                (if bank == 0 { 0x80 } else { 0xA0 }) + (page / 32) * 4);
            let secure_page = (pstrt <= pend && pstrt <= page && page <= pend)
                || (bb_word >> (page % 32)) & 1 != 0;
            if secure_page && !secure && tzen {
                return Some(if fetch {
                    GtzcVerdict::Fault { flag: Some((1, 3, 2)) }
                } else {
                    GtzcVerdict::Illegal(1, 3, 2)
                });
            }
            return Some(GtzcVerdict::Pass);
        }
        None
    }

    /// GPDMA/LPDMA channel pages (§17.4.14-15 / §18.4.14-15): the
    /// window follows the claimed slot span; global registers stay
    /// readable (their write gates live in gpdma.rs).
    fn gtzc_judge_gpdma(
        &self, base: u32, flag: (u8, u8, u8), addr: u32, fetch: bool,
        secure: bool, priv_: bool, tzen: bool,
    ) -> Option<GtzcVerdict> {
        let slot = self.peripherals.iter().find(|s| s.start == base)?;
        if addr < base || addr >= slot.end {
            return None;
        }
        let off = addr - base;
        if off < 0x50 {
            return None;
        }
        let n = (off - 0x50) / 0x80;
        if n >= 16 {
            return None;
        }
        let (secw, privw, _) = {
            let mut cell = slot.peripheral.borrow_mut();
            let g = cell.as_any_mut().downcast_ref::<super::gpdma::Gpdma>()?;
            g.sec_priv_lock()
        };
        let bit = 1u32 << n;
        let mismatch = tzen && secw & bit != 0 && !secure;
        if fetch {
            return Some(GtzcVerdict::Fault {
                flag: if mismatch { Some(flag) } else { None },
            });
        }
        if mismatch {
            return Some(GtzcVerdict::Illegal(flag.0, flag.1, flag.2));
        }
        if privw & bit != 0 && !priv_ {
            return Some(GtzcVerdict::Silent);
        }
        Some(GtzcVerdict::Pass)
    }

    /// MPCWM watermark judge (RM0456 §5.4.2/§5.4.3/§5.6.8-10 for
    /// geom 1/2; RM0438 §5.3.2/§5.5.6-7 NSWMR scheme for geom 3).
    /// Denied outcomes mirror judge_sram's table except that the
    /// MPCBB-only SRWILADIS escape does not exist here: S<->NS
    /// watermark mismatches are illegal for data and fetch alike.
    fn gtzc_judge_mpcwm(
        &self, addr: u32, len: u32, fetch: bool, secure: bool, priv_: bool, tzen: bool,
    ) -> Option<GtzcVerdict> {
        if self.gtzc_geom == 3 {
            return self.gtzc_judge_mpcwm_l5(addr, len, fetch, secure, tzen);
        }
        let wins: &[MpcwmWin] = if self.gtzc_geom == 2 { H5_MPCWM } else { U5_MPCWM };
        let w = wins.iter().find(|w| addr.wrapping_sub(w.base) < w.size)?;
        // TZEN=0: memories start NS/unprivileged, MPCWM regs
        // inaccessible (RM0456 §5.6.8 note) — everything passes.
        if !tzen {
            return Some(GtzcVerdict::Pass);
        }
        let &tzsc_idx = self.gtzc_tzsc[0].as_ref()?;
        // Parse one subregion: (enabled, start_g, end_g clamped, sec, priv).
        // LENGTH=0 disables the subregion (RM §5.6.9/10); saturation
        // clamps the end at the window size.
        let ng = w.size / w.gran;
        let parse = |cfgr: u32, r: u32| -> (bool, u32, u32, bool, bool) {
            let start = r & 0x7FF;
            let length = (r >> 16) & 0xFFF;
            let enabled = cfgr & 1 != 0 && length != 0;
            let end = (start + length).min(ng);
            (enabled, start, end, cfgr & (1 << 8) != 0, cfgr & (1 << 9) != 0)
        };
        let (sub0, sub1) = {
            let mut cell = self.peripherals[tzsc_idx].peripheral.borrow_mut();
            let g = cell.as_any_mut().downcast_mut::<Gtzc>()?;
            let s0 = parse(g.tzsc_reg(w.cfgr0), g.tzsc_reg(w.r0));
            let s1 = w.same_b.map(|(c, r)| parse(g.tzsc_reg(c), g.tzsc_reg(r)));
            (s0, s1)
        };
        let off = addr - w.base;
        let first = off / w.gran;
        let last = (off + len.max(1) - 1) / w.gran;
        let mut silent = false;
        for gr in first..=last {
            if gr >= ng {
                continue;
            }
            let cov = |s: &(bool, u32, u32, bool, bool)| s.0 && gr >= s.1 && gr < s.2;
            let (c0, c1) = (cov(&sub0), sub1.as_ref().is_some_and(cov));
            // Overlap AND-law (RM0456 Tables 36/37); default SEC+PRIV.
            let sec_eff = match (c0, c1) {
                (true, true) => sub0.3 && sub1.unwrap().3,
                (true, false) => sub0.3,
                (false, true) => sub1.unwrap().3,
                (false, false) => true,
            };
            let priv_eff = match (c0, c1) {
                (true, true) => sub0.4 && sub1.unwrap().4,
                (true, false) => sub0.4,
                (false, true) => sub1.unwrap().4,
                (false, false) => true,
            };
            if sec_eff != secure {
                return Some(if fetch {
                    GtzcVerdict::Fault { flag: Some(w.flag) }
                } else {
                    GtzcVerdict::Illegal(w.flag.0, w.flag.1, w.flag.2)
                });
            }
            if priv_eff && !priv_ {
                if fetch {
                    return Some(GtzcVerdict::Fault { flag: None });
                }
                silent = true;
            }
        }
        Some(if silent { GtzcVerdict::Silent } else { GtzcVerdict::Pass })
    }

    /// L5 NSWMR judge (RM0438 §5.5.6/7): the two watermark areas are
    /// the NS regions (union; overlap has no specific effect);
    /// everything else in the window is secure. No privilege
    /// dimension exists in the L5 MPCWM.
    fn gtzc_judge_mpcwm_l5(
        &self, addr: u32, len: u32, fetch: bool, secure: bool, tzen: bool,
    ) -> Option<GtzcVerdict> {
        let w = L5_MPCWM.iter().find(|w| addr.wrapping_sub(w.base) < w.size)?;
        // TZEN=0 reset NSWMR=0x08000000 (whole window NS, RM0438
        // §5.5.6) — everything passes.
        if !tzen {
            return Some(GtzcVerdict::Pass);
        }
        let &tzsc_idx = self.gtzc_tzsc[0].as_ref()?;
        let gran = 0x2_0000u32;
        let ng = w.size / gran;
        // (enabled, start_g, end_g clamped); LGTH=0 disables (§5.5.7).
        let parse = |r: u32| -> (bool, u32, u32) {
            let start = r & 0x7FF;
            let length = (r >> 16) & 0xFFF;
            (length != 0, start, (start + length).min(ng))
        };
        let (a, b) = {
            let mut cell = self.peripherals[tzsc_idx].peripheral.borrow_mut();
            let g = cell.as_any_mut().downcast_mut::<Gtzc>()?;
            let a = parse(g.tzsc_reg(w.reg_a));
            let b = if w.has_b { Some(parse(g.tzsc_reg(w.reg_a + 4))) } else { None };
            (a, b)
        };
        let off = addr - w.base;
        let first = off / gran;
        let last = (off + len.max(1) - 1) / gran;
        for gr in first..=last {
            if gr >= ng {
                continue;
            }
            let cov = |s: &(bool, u32, u32)| s.0 && gr >= s.1 && gr < s.2;
            let ns_area = cov(&a) || b.as_ref().is_some_and(cov);
            if ns_area == secure {
                // NS area + secure access, or secure area + NS access.
                return Some(if fetch {
                    GtzcVerdict::Fault { flag: Some(w.flag) }
                } else {
                    GtzcVerdict::Illegal(w.flag.0, w.flag.1, w.flag.2)
                });
            }
        }
        Some(GtzcVerdict::Pass)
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

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        let idx = (offset / 4) as usize;
        if idx >= self.regs.len() {
            return;
        }
        match self.kind {
            0 => self.write_mpcbb(sys, offset, idx, value),
            2 => self.write_tzsc(sys, offset, idx, value),
            3 => {
                // TZIC is Secure+privileged only (§5.5): NS latches the
                // TZIC flag in our own SR (the IRQ level refresh rides
                // the Peripherals::write wrapper), unprivileged silent.
                if !crate::system::current_secure() {
                    let f = sys.p.gtzc_tzic_flag(self.inst);
                    self.tzic_set(f.1, f.2);
                    return;
                }
                if !crate::system::current_privileged()
                    || crate::system::mpu_force_unpriv()
                {
                    return;
                }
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
        // R reserved bits 15:11 masked on store (§5.6.9): 0x1234 -> 0x0234.
        assert_eq!(t.read(&sys, 0x44), 0x0000_0234);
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
        assert_eq!(t2.read(&sys, 0x4C), 0x0000_0234, "sub-region B unaffected (R reserved masked)");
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
        // the SEC_ secure-window aliases mirror the NS instances
        // (dispatch retry, pinned below and in
        // sec_window_not_shadowed_by_usb_fallback).
        let mut p = mk(include_str!("../../../site/vendor/stm32u575.svd"));
        p.write(&sys, 0x4003_2444, 4, 0x0000_1234); // TZSC MPCWM1AR
        assert_eq!(p.read(&sys, 0x4003_2444, 4), 0x0000_0234); // R reserved bits masked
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
        assert_eq!(p.read(&sys, 0x4003_2444, 4), 0x0FFF_07FF, "SEC write visible via NS (R reserved masked)");
        assert_eq!(p.read(&sys, 0x5003_2444, 4), 0x0FFF_07FF, "SEC read mirrors NS");
        // GPIOA @0x42020000 sits inside the F4 bitband-alias window:
        // on M33 maps the alias must not hijack it (S5a census defect).
        p.write(&sys, 0x4202_0000, 4, 0x0000_0400); // GPIOA MODER PA5 out
        assert_eq!(p.read(&sys, 0x4202_0000, 4), 0x0000_0400,
            "M33 GPIOA must not be bitband-hijacked");
        // H563: GTZC1_MPCBB3 + ICACHE/DCACHE claim as storage.
        let mut p = mk(include_str!("../../../site/vendor/stm32h563.svd"));
        p.write(&sys, 0x4003_3400, 4, 0x3); // MPCBB3_CR
        assert_eq!(p.read(&sys, 0x4003_3400, 4), 0x1, "MPCBB CR bits29:1 reserved masked");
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
        assert_eq!(p.read(&sys, 0x4003_2400, 4), 0x1, "TZSC CR bits31:1 reserved masked");
        // U585 (the TF-M target): SEC_RCC/SEC_GPIOA mirror their NS
        // blocks — TF-M SystemInit polls SEC_RCC CR ready bits.
        let mut p = mk(include_str!("../../../site/vendor/stm32u585.svd"));
        assert!(p.sec_window, "U585 SVD carries SEC_ blocks");
        p.write(&sys, 0x5202_0000, 4, 0x0000_0400); // SEC_GPIOA MODER PA5 out
        assert_eq!(p.read(&sys, 0x4202_0000, 4), 0x0000_0400,
            "SEC_GPIOA write must land in GPIOA");
    }

    // SEC-window mirror completeness (stores census, 2026-12-15):
    // every SEC_* SVD block sits at NS+0x10000000 inside
    // [0x50000000,0x60000000) (U585/H563: 100 blocks each, verified
    // against the SVDs), so the §125 dispatch mirror owns the whole
    // window — provided no explicit fallback slot squats there. The
    // USB_OTG_FS fallback at 0x50000000 (span-free guard) claimed the
    // window on sec_window maps because SEC_* blocks claim no slots
    // by design: SEC_TIM2 @0x50000000, SEC_TIM3-7/12-14, SEC_SPI2/3,
    // SEC_USART2/3 and SEC_UART4 reads/writes hit the USB core
    // instead of mirroring to their NS blocks. The fallback is now
    // suppressed on sec_window maps (SVD-content law, like the
    // SYSCFG exact-name guard); F4-class maps keep the FS seat.
    #[test]
    fn sec_window_not_shadowed_by_usb_fallback() {
        let sys = crate::system::test_dummy_system();
        let mk = |svd: &'static str| {
            super::super::Peripherals::from_svd(
                svd, crate::system::dummy_gpio(),
                &crate::ext_devices::ExtDevices::default())
        };
        // U585: no slot may start in the SEC window (the mirror owns
        // it); SEC_TIM2 CR1 writes land in NS TIM2 @0x40000000.
        let mut p = mk(include_str!("../../../site/vendor/stm32u585.svd"));
        assert!(p.sec_window, "U585 SVD carries SEC_ blocks");
        assert!(!p.peripherals.iter().any(|s| s.start == 0x5000_0000),
            "USB FS fallback must not squat on SEC_TIM2's window");
        p.write(&sys, 0x5000_002C, 4, 0x0000_ABCD); // SEC_TIM2 ARR
        assert_eq!(p.read(&sys, 0x4000_002C, 4) & 0xFFFF, 0xABCD,
            "SEC_TIM2 ARR write must mirror to NS TIM2");
        p.write(&sys, 0x4000_002C, 4, 0x0000_1234); // NS TIM2 ARR
        assert_eq!(p.read(&sys, 0x5000_002C, 4) & 0xFFFF, 0x1234,
            "NS TIM2 ARR write must read back via SEC_TIM2");
        // U585's real USB seat is its SVD "OTG_FS" @0x42040000
        // (SEC_OTG_FS @0x52040000 mirrors it): the SVD-presence
        // gated claim must seat the DWC2 core there.
        assert!(p.peripherals.iter().any(|s| s.start == 0x4204_0000),
            "U585 OTG_FS @0x42040000 must claim its SVD seat");
        let gsnpsid_ns = p.read(&sys, 0x4204_0040, 4);
        assert_ne!(gsnpsid_ns, 0, "OTG_FS GSNPSID must read a silicon ID");
        assert_eq!(p.read(&sys, 0x5204_0040, 4), gsnpsid_ns,
            "SEC_OTG_FS must mirror OTG_FS");
        // H563: same census (SEC_TIM2 @0x50000000 there too).
        let p = mk(include_str!("../../../site/vendor/stm32h563.svd"));
        assert!(!p.peripherals.iter().any(|s| s.start == 0x5000_0000),
            "H563: USB FS fallback must not squat on SEC_TIM2");
        // L552: same census (SEC_TIM2 @0x50000000).
        let p = mk(include_str!("../../../site/vendor/stm32l552.svd"));
        assert!(!p.peripherals.iter().any(|s| s.start == 0x5000_0000),
            "L552: USB FS fallback must not squat on SEC_TIM2");
        // F4-class control: the FS fallback seat survives where the
        // SVD carries no SEC_ window (F407 OTG_FS @0x50000000).
        let p = mk(include_str!("../../../site/vendor/stm32f407.svd"));
        assert!(!p.sec_window);
        assert!(p.peripherals.iter().any(|s| s.start == 0x5000_0000),
            "F407 keeps its USB OTG FS fallback slot");
    }

    // ---- GTZC enforcement pins (RM0456 §5.4.2, rsemu-dev-stm32 gtzc
    // transcription, MIT — see module header). Table rows:
    //   NS data -> SEC SRAM/peripheral: RAZ/WI + TZIC flag
    //   NS fetch -> SEC SRAM: bus error + flag
    //   S data -> NS SRAM block: RAZ/WI + flag unless SRWILADIS
    //   S fetch -> NS SRAM: bus error + flag (SRWILADIS or not)
    //   S data -> NS peripheral: pass
    //   unpriv data -> PRIV resource: silent RAZ/WI, no flag
    //   unpriv fetch -> PRIV block: bus error, no flag
    //   any fetch -> peripheral: bus error (flag iff security mismatch)
    //   TZIC: NS access = RAZ/WI + TZIC flag; IER&SR level pends IRQ8.
    // Fixture: U585 peripherals + FlatMemory installed as the global
    // system; SAU ALLNS on (the TF-M SAU programming equivalent for the
    // NS-attribution rows); MPCBB/TZSC config written in Secure+Priv.
    #[cfg(test)]
    fn enf_env() -> crate::cpu::mem::FlatMemory {
        use crate::cpu::mem::Memory as _;
        crate::system::set_tz_active(true);
        crate::system::set_v8m_active(true);
        crate::system::set_gtzc_tzen(true);
        crate::init_svd_for_test(crate::system::WasmSystem::new_svd(
            include_str!("../../../site/vendor/stm32u585.svd"),
        ));
        assert!(crate::system::gtzc_present(), "U585 map must latch GTZC presence");
        let mut m = crate::cpu::mem::FlatMemory::new(0x1000, 0xC0000);
        m.load(&[0x78, 0x56, 0x34, 0x12], 0x2000_0000);
        m.load(&[0xBC, 0x9A, 0x78, 0x56], 0x2000_0200);
        // SAU ALLNS (CTRL bit1): NS attribution everywhere the IDAU
        // allows, so GTZC rows are reached past the SAU layer.
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        crate::system::set_mpu_enabled(false);
        crate::sys().p.write(crate::sys(), 0xE000_EDD0, 4, 0x2);
        let _ = crate::system::take_bus_fault();
        let _ = crate::system::take_secure_fault();
        m
    }

    // H5 twin of enf_env (stm32h563.svd: GTZC1 geom2, RCC
    // @0x44020C00, MPCBB1/2/3 @0x40032C00/0x40033000/0x40033400).
    #[cfg(test)]
    fn enf_env_h5() -> crate::cpu::mem::FlatMemory {
        use crate::cpu::mem::Memory as _;
        crate::system::set_tz_active(true);
        crate::system::set_v8m_active(true);
        crate::system::set_gtzc_tzen(true);
        crate::init_svd_for_test(crate::system::WasmSystem::new_svd(
            include_str!("../../../site/vendor/stm32h563.svd"),
        ));
        assert!(crate::system::gtzc_present(), "H563 map must latch GTZC presence");
        let mut m = crate::cpu::mem::FlatMemory::new(0x1000, 0xC0000);
        m.load(&[0x78, 0x56, 0x34, 0x12], 0x2000_0000);
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        crate::system::set_mpu_enabled(false);
        crate::sys().p.write(crate::sys(), 0xE000_EDD0, 4, 0x2);
        let _ = crate::system::take_bus_fault();
        let _ = crate::system::take_secure_fault();
        m
    }

    #[cfg(test)]
    fn enf_ctx(secure: bool, priv_: bool) {
        crate::system::set_current_secure(secure);
        crate::system::set_cpu_context(priv_, false);
        crate::system::set_mpu_force_unpriv(false);
    }

    // Restore the process-global context the §129 storage pins (and
    // every other test in this binary) assume: Secure+privileged,
    // TZ tier off. The single-threaded battery shares these globals.
    #[cfg(test)]
    fn enf_teardown() {
        enf_ctx(true, true);
        crate::system::set_tz_active(false);
        crate::system::set_v8m_active(false);
    }

    #[cfg(test)]
    fn enf_wreg(addr: u32, v: u32) {
        enf_ctx(true, true);
        crate::sys().p.write(crate::sys(), addr, 4, v);
    }

    #[cfg(test)]
    fn enf_rreg(addr: u32) -> u32 {
        crate::sys().p.read(crate::sys(), addr, 4)
    }

    const TZIC1: u32 = 0x4003_2800;
    const SR4: u32 = TZIC1 + 0x1C;
    const SR2: u32 = TZIC1 + 0x14;
    const MPCBB1: u32 = 0x4003_2C00;

    #[test]
    fn gtzc_enf_ns_data_to_secure_sram_raz_wi_flag() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        // MPCBB1 reset (TZEN=1): block0 SEC+PRIV. NS data read RAZ.
        enf_ctx(false, true);
        assert_eq!(m.read32(0x2000_0000), 0, "NS read of SEC block reads zero");
        assert_eq!(enf_rreg(SR4) & (1 << 24), 1 << 24, "SRAM1 flag set");
        assert!(!crate::system::bus_fault_pending(), "data refusal is not a fault");
        assert!(!crate::system::secure_fault_pending(), "SAU passed; GTZC owns this row");
        m.write32(0x2000_0000, 0xDEAD_BEEF);
        enf_ctx(true, true);
        assert_eq!(m.read32(0x2000_0000), 0x1234_5678, "NS write ignored");
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_s_data_to_ns_sram_and_srwiladis() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        enf_wreg(MPCBB1 + 0x100, 0xFFFF_FFFE); // SECCFGR0: block0 NS
        enf_wreg(MPCBB1 + 0x200, 0xFFFF_FFFE); // PRIVCFGR0: block0 NPRIV
        // SRWILADIS=0 (CR reset): Secure data read of NS block RAZ+flag.
        enf_ctx(true, true);
        assert_eq!(m.read32(0x2000_0000), 0, "S read of NS block refused");
        assert_eq!(enf_rreg(SR4) & (1 << 24), 1 << 24, "SRAM1 flag set");
        m.write32(0x2000_0000, 0xAAAA_AAAA);
        enf_ctx(false, false);
        assert_eq!(m.read32(0x2000_0000), 0x1234_5678, "S write was ignored");
        // SRWILADIS=1: Secure data RW passes.
        enf_wreg(MPCBB1, 0x8000_0000);
        enf_ctx(true, true);
        assert_eq!(m.read32(0x2000_0000), 0x1234_5678, "SRWILADIS read passes");
        m.write32(0x2000_0000, 0xCAFE_BABE);
        enf_ctx(false, false);
        assert_eq!(m.read32(0x2000_0000), 0xCAFE_BABE, "SRWILADIS write lands");
        // INVSECSTATE (bit30) readback preserves it (consumer: §181 pin below).
        enf_wreg(MPCBB1, 0xC000_0000);
        assert_eq!(enf_rreg(MPCBB1), 0xC000_0000, "CR INVSECSTATE+SRWILADIS store");
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_rcc_sram_clock_bits_follow_mpcbb_invsecstate() {
        // RM0456 §5.8.1 INVSECSTATE (bit30): "define the internal SRAMs
        // clocks control in RCC as secure or not. 0: SRAMs clocks are
        // secure if a secure area exists in the MPCBB... 1: inverted."
        // Observable = RM0456 §11.5.1 secured-bits class (NS read 0,
        // write ignored, NO illegal-access event); scope = SRAMxEN/
        // SRAMxSMEN bits per Ch.11 tables (AHB1ENR@0x88.31 = MPCBB1,
        // AHB2ENR1@0x8C.30 = MPCBB2, .31 = MPCBB3, AHB3ENR@0x94.31 =
        // MPCBB4). Fail-pre: NS read/write ignore INVSECSTATE entirely.
        let mut _m = enf_env();
        const RCC: u32 = 0x4602_0C00;
        const MPCBB2: u32 = 0x4003_3000;
        // Stored state: Secure sets SRAM1EN + SRAM4EN, clears SRAM2EN.
        enf_wreg(RCC + 0x88, 0x8000_0000);
        enf_wreg(RCC + 0x94, 0x8000_0000);
        enf_wreg(RCC + 0x8C, 0x0000_0000);
        // Reset (TZEN reseed): every MPCBB has secure areas, INVSEC=0
        // => clocks secure. NS read: SRAM1EN/SRAM4EN read 0; no event.
        enf_ctx(false, true);
        assert_eq!(enf_rreg(RCC + 0x88) & (1 << 31), 0, "NS read SRAM1EN RAZ (clock secure)");
        assert_eq!(enf_rreg(RCC + 0x94) & (1 << 31), 0, "NS read SRAM4EN RAZ (clock secure)");
        crate::sys().p.write(crate::sys(), RCC + 0x88, 4, 0x0);
        crate::sys().p.write(crate::sys(), RCC + 0x8C, 4, 0xC000_0000);
        enf_ctx(true, true);
        assert_eq!(enf_rreg(RCC + 0x88) & (1 << 31), 1 << 31, "NS clear ignored; stored bit kept");
        assert_eq!(enf_rreg(RCC + 0x8C) & 0xC000_0000, 0, "NS set of SRAM2/3EN ignored (stored 0 kept)");
        assert_eq!(enf_rreg(0x4602_3400 + 0x14) & (1 << 4), 0, "no RCCF event (§11.5.1 class)");
        // No secure area in MPCBB1 (12 SECCFGR words = 0), INVSEC=0:
        // SRAM1 clocks become nonsecure — NS read/write free again.
        for sb in 0..12u32 { enf_wreg(MPCBB1 + 0x100 + 4 * sb, 0); }
        enf_ctx(false, true);
        assert_eq!(enf_rreg(RCC + 0x88) & (1 << 31), 1 << 31, "no secure area: clock NS, bit reads stored");
        crate::sys().p.write(crate::sys(), RCC + 0x88, 4, 0x0);
        enf_ctx(true, true);
        assert_eq!(enf_rreg(RCC + 0x88) & (1 << 31), 0, "NS clear lands when clock nonsecure");
        // INVSECSTATE=1 with NO secure area: clocks secure again.
        enf_wreg(MPCBB1, 1 << 30);
        enf_wreg(RCC + 0x88, 0x8000_0000);
        enf_ctx(false, true);
        assert_eq!(enf_rreg(RCC + 0x88) & (1 << 31), 0, "INVSEC=1 + no secure area: clock secure");
        crate::sys().p.write(crate::sys(), RCC + 0x88, 4, 0x0);
        enf_ctx(true, true);
        assert_eq!(enf_rreg(RCC + 0x88) & (1 << 31), 1 << 31, "NS clear ignored under inverted-secure");
        enf_wreg(MPCBB1, 0);
        // Per-instance: MPCBB2 fully NS + INVSEC=0 => SRAM2EN free even
        // though MPCBB1/3 still hold secure areas. SMEN mirrors ENR.
        for sb in 0..4u32 { enf_wreg(MPCBB2 + 0x100 + 4 * sb, 0); }
        enf_wreg(RCC + 0xB4, 0x8000_0000); // SRAM3SMEN set (MPCBB3 secure), SRAM2SMEN clear
        enf_ctx(false, true);
        assert_eq!(enf_rreg(RCC + 0xB4) & (1 << 31), 0, "SRAM3SMEN still clock-secure via MPCBB3");
        crate::sys().p.write(crate::sys(), RCC + 0xB4, 4, 0xC000_0000);
        enf_ctx(true, true);
        assert_eq!(enf_rreg(RCC + 0xB4) & 0xC000_0000, 0xC000_0000,
            "SRAM2SMEN (MPCBB2 NS) set lands, SRAM3SMEN (stored 1) preserved");
        enf_teardown();
    }

    // H5 geom2 twin of the pin above (RM0481 §5.8.1 predicate +
    // RM0456 §11.5.1 observable class): ENR/LPENR SRAM bits per
    // stm32h563.svd — AHB1ENR@0x88.31 (MPCBB1), AHB2ENR@0x8C.31
    // (MPCBB2) / .30 (MPCBB3) — swapped vs U5 — AHB1LPENR@0xB0.31,
    // AHB2LPENR@0xB4.30 (MPCBB2) / .31 (MPCBB3) — LPENR NOT swapped.
    // Fail-pre: the H5 RCC took canonical F4 seats with no mask
    // application (@0x88 was the F4 PLLI2SCFGR seat; the geom2 table
    // was pinned but unapplied, §181).
    #[test]
    fn gtzc_enf_rcc_sram_clock_h5_geom2() {
        let _m = enf_env_h5();
        const RCC: u32 = 0x4402_0C00;
        const MPCBB2: u32 = 0x4003_3000;
        // Reset defaults (Secure reads the SVD seeds verbatim).
        enf_ctx(true, true);
        assert_eq!(enf_rreg(RCC + 0x88), 0xD000_0100, "AHB1ENR reset seed");
        assert_eq!(enf_rreg(RCC + 0x8C), 0xC000_0000, "AHB2ENR reset seed");
        assert_eq!(enf_rreg(RCC + 0xB4), 0xC01F_1DFF, "AHB2LPENR reset seed");
        // Stored state: Secure sets SRAM1/2/3EN, clears LPENR SRAM2/3.
        enf_wreg(RCC + 0x88, 0x8000_0000);
        enf_wreg(RCC + 0x8C, 0xC000_0000);
        enf_wreg(RCC + 0xB4, 0x0000_0000);
        // Reset (TZEN reseed): every MPCBB has secure areas, INVSEC=0
        // => clocks secure. NS read: SRAMxEN bits RAZ; no event.
        enf_ctx(false, true);
        assert_eq!(enf_rreg(RCC + 0x88) & (1 << 31), 0, "NS read SRAM1EN RAZ (clock secure)");
        assert_eq!(enf_rreg(RCC + 0x8C) & 0xC000_0000, 0, "NS read SRAM2/3EN RAZ (swapped bits)");
        assert_eq!(enf_rreg(SR4) & (1 << 10), 0, "no RCCF event (§11.5.1 class)");
        crate::sys().p.write(crate::sys(), RCC + 0x88, 4, 0x0);
        crate::sys().p.write(crate::sys(), RCC + 0x8C, 4, 0x0);
        enf_ctx(true, true);
        assert_eq!(enf_rreg(RCC + 0x88) & (1 << 31), 1 << 31, "NS clear ignored; stored kept");
        assert_eq!(enf_rreg(RCC + 0x8C) & 0xC000_0000, 0xC000_0000, "NS clear ignored (stored kept)");
        // Per-instance: MPCBB2 fully NS + INVSEC=0 => SRAM2 clocks free
        // even though MPCBB1/3 still hold secure areas. LPENR @0xB4:
        // SRAM2LPEN@30 free, SRAM3LPEN@31 still clock-secure.
        for sb in 0..4u32 { enf_wreg(MPCBB2 + 0x100 + 4 * sb, 0); }
        enf_wreg(RCC + 0xB4, 0xC000_0000); // SRAM2+3LPEN stored
        enf_ctx(false, true);
        assert_eq!(enf_rreg(RCC + 0xB4) & 0xC000_0000, 1 << 30,
            "SRAM2LPEN (MPCBB2 NS) reads stored, SRAM3LPEN still RAZ");
        crate::sys().p.write(crate::sys(), RCC + 0xB4, 4, 0x0);
        enf_ctx(true, true);
        assert_eq!(enf_rreg(RCC + 0xB4) & 0xC000_0000, 1 << 31,
            "SRAM2LPEN clear lands, SRAM3LPEN (stored 1) preserved");
        // INVSECSTATE=1 with NO secure area in MPCBB2: SRAM2 clocks
        // secure again (inverted) — ENR bit31 RAZ + write ignored.
        enf_wreg(MPCBB2, 1 << 30);
        enf_ctx(false, true);
        assert_eq!(enf_rreg(RCC + 0x8C) & (1 << 31), 0, "INVSEC=1 + no secure area: clock secure");
        crate::sys().p.write(crate::sys(), RCC + 0x8C, 4, 0x0);
        enf_ctx(true, true);
        assert_eq!(enf_rreg(RCC + 0x8C) & (1 << 31), 1 << 31, "NS clear ignored under inverted-secure");
        enf_wreg(MPCBB2, 0);
        // No secure area in MPCBB1 (16 SECCFGR words = 0), INVSEC=0:
        // SRAM1 clocks become nonsecure — NS read/write free again.
        for sb in 0..16u32 { enf_wreg(MPCBB1 + 0x100 + 4 * sb, 0); }
        enf_ctx(false, true);
        assert_eq!(enf_rreg(RCC + 0x88) & (1 << 31), 1 << 31, "no secure area: clock NS, bit reads stored");
        crate::sys().p.write(crate::sys(), RCC + 0x88, 4, 0x0);
        enf_ctx(true, true);
        assert_eq!(enf_rreg(RCC + 0x88) & (1 << 31), 0, "NS clear lands when clock nonsecure");
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_unpriv_to_priv_silent_both_states() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        enf_wreg(MPCBB1 + 0x100, 0xFFFF_FFFE); // block0 NS
        enf_wreg(MPCBB1 + 0x200, 0x0000_0001); // block0 PRIV
        enf_wreg(MPCBB1, 0x8000_0000); // SRWILADIS: S data security passes, PRIV row isolated
        enf_ctx(true, false);
        assert_eq!(m.read32(0x2000_0000), 0, "S-unpriv read of PRIV block RAZ");
        assert_eq!(enf_rreg(SR4), 0, "silent: no flag");
        enf_ctx(false, false);
        assert_eq!(m.read32(0x2000_0000), 0, "NS-unpriv read of PRIV block RAZ");
        assert_eq!(enf_rreg(SR4), 0, "silent: no flag");
        m.write32(0x2000_0000, 0x0BAD_F00D);
        enf_ctx(true, true);
        assert_eq!(m.read32(0x2000_0000), 0x1234_5678, "unpriv write ignored");
        assert_eq!(enf_rreg(SR4), 0, "still no flag");
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_fetch_rows() {
        let _m = enf_env();
        let p = &crate::sys().p;
        // NS fetch from SEC+PRIV block0: bus error + SRAM1 flag.
        enf_ctx(false, true);
        assert_eq!(
            p.gtzc_judge(0x2000_0000, 4, false, true),
            GtzcVerdict::Fault { flag: Some((1, 3, 24)) },
            "NS fetch SEC block"
        );
        // S-unpriv fetch from SEC+PRIV block0: bus error, NO flag.
        enf_ctx(true, false);
        assert_eq!(
            p.gtzc_judge(0x2000_0000, 4, false, true),
            GtzcVerdict::Fault { flag: None },
            "unpriv fetch PRIV block"
        );
        // Block0 -> NS+NPRIV, SRWILADIS=1: S fetch still bus error+flag.
        enf_wreg(MPCBB1 + 0x100, 0xFFFF_FFFE);
        enf_wreg(MPCBB1 + 0x200, 0xFFFF_FFFE);
        enf_wreg(MPCBB1, 0x8000_0000);
        enf_ctx(true, true);
        assert_eq!(
            p.gtzc_judge(0x2000_0000, 4, false, true),
            GtzcVerdict::Fault { flag: Some((1, 3, 24)) },
            "S fetch NS block faults despite SRWILADIS"
        );
        enf_ctx(false, false);
        assert_eq!(p.gtzc_judge(0x2000_0000, 4, false, true), GtzcVerdict::Pass,
            "NS fetch NS+NPRIV block passes");
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_peripheral_port_rows() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        // USART1 = TZSC1 SECCFGR2 bit3 / PRIVCFGR2 bit3 @0x40013800.
        enf_wreg(0x4003_2400 + 0x14, 1 << 3);
        enf_wreg(0x4001_3800, 0xD); // USART1 CR1 = UE|RE|TE (secure plant)
        enf_ctx(false, true);
        assert_eq!(m.read32(0x4001_3800), 0, "NS read of SEC USART1 RAZ");
        assert_eq!(enf_rreg(SR2) & (1 << 3), 1 << 3, "USART1 TZIC flag");
        m.write32(0x4001_3800, 0xFFFF_FFFF);
        enf_ctx(true, true);
        assert_ne!(m.read32(0x4001_3800), 0, "Secure still reaches USART1");
        // Fetch from a peripheral faults; flag only on security mismatch.
        enf_ctx(true, true);
        assert_eq!(
            crate::sys().p.gtzc_judge(0x4001_3800, 4, false, true),
            GtzcVerdict::Fault { flag: None },
            "S fetch NS-mismatch-free peripheral: bus error, no flag"
        );
        enf_ctx(false, true);
        assert_eq!(
            crate::sys().p.gtzc_judge(0x4001_3800, 4, false, true),
            GtzcVerdict::Fault { flag: Some((1, 1, 3)) },
            "NS fetch SEC peripheral: bus error + flag"
        );
        // PRIV-only port: unprivileged silent in both states.
        enf_wreg(0x4003_2400 + 0x14, 0); // USART1 NS
        enf_wreg(0x4003_2400 + 0x24, 1 << 3); // USART1 PRIV
        enf_wreg(TZIC1 + 0x24, 1 << 3); // FCR2 clear USART1 flag
        enf_ctx(false, false);
        assert_eq!(m.read32(0x4001_3800), 0, "NS-unpriv PRIV port RAZ");
        assert_eq!(enf_rreg(SR2), 0, "silent: no flag");
        enf_ctx(true, true);
        assert_ne!(m.read32(0x4001_3800), 0, "S-priv data to NS port passes");
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_tzic_level_irq_and_register_rules() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        // Masked at reset: flag sets, IRQ8 stays low.
        enf_ctx(false, true);
        assert_eq!(m.read32(0x2000_0000), 0);
        assert_eq!(enf_rreg(SR4) & (1 << 24), 1 << 24);
        assert!(!crate::sys().p.nvic.borrow().irq_pending(8), "IER masked: no IRQ8");
        // Unmask SRAM1 (IER4 bit24): level SR&IER pends IRQ8.
        enf_wreg(TZIC1 + 0x0C, 1 << 24);
        assert!(crate::sys().p.nvic.borrow().irq_pending(8), "IER&SR pends IRQ8");
        // FCR4 write-1-to-clear drops flag and IRQ.
        enf_wreg(TZIC1 + 0x2C, 1 << 24);
        assert_eq!(enf_rreg(SR4) & (1 << 24), 0, "FCR clears SR");
        assert!(!crate::sys().p.nvic.borrow().irq_pending(8), "level low after FCR");
        // NS write to a TZIC register: refused + TZIC1 flag (SR4 bit15).
        enf_ctx(false, true);
        m.write32(TZIC1 + 0x0C, 0);
        assert_eq!(enf_rreg(TZIC1 + 0x0C) & (1 << 24), 1 << 24, "NS IER write ignored");
        assert_eq!(enf_rreg(SR4) & (1 << 15), 1 << 15, "TZIC1 flag raised");
        // NS write to MPCBB SECCFGR: refused + MPCBB1_REG flag (bit25).
        enf_wreg(TZIC1 + 0x2C, (1 << 15) | (1 << 25));
        enf_ctx(false, true);
        m.write32(MPCBB1 + 0x100, 0);
        enf_ctx(true, true);
        assert_eq!(enf_rreg(MPCBB1 + 0x100), 0xFFFF_FFFF, "NS SECCFGR write ignored");
        assert_eq!(enf_rreg(SR4) & (1 << 25), 1 << 25, "MPCBB1_REG flag raised");
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_straddle_refused_whole() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        enf_wreg(MPCBB1 + 0x100, 0xFFFF_FFFD); // block0 SEC, block1 NS
        enf_wreg(MPCBB1 + 0x200, 0xFFFF_FFFC); // both NPRIV
        enf_ctx(false, false);
        // Word at 510 spans block0 (SEC) and block1 (NS): refused whole.
        assert_eq!(m.read32(0x2000_01FE), 0, "straddling read reads zero");
        assert_eq!(enf_rreg(SR4) & (1 << 24), 1 << 24, "SRAM1 flag set");
        enf_ctx(false, false);
        assert_eq!(m.read32(0x2000_0200), 0x5678_9ABC, "block1 alone passes");
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_tzsc_mpcbb_perbit_storage_gates() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        // TZSC1: TIM3 PRIV (PRIVCFGR1 bit1) + SEC (SECCFGR1 bit1).
        enf_wreg(0x4003_2420, 0x2);
        enf_wreg(0x4003_2410, 0x2);
        // S-unpriv SECCFGR write: PRIV=1 bit retained (RM0456 §5.6.2).
        enf_ctx(true, false);
        m.write32(0x4003_2410, 0x0);
        enf_ctx(true, true);
        assert_eq!(m.read32(0x4003_2410), 0x2, "unpriv SECCFGR write ignores PRIVy=1 bit");
        // NS-priv PRIVCFGR write trying to clear a SEC=1 bit: retained
        // + TZSC1 flag (SR4 bit14) (rsemu PRIVCFGR arm).
        enf_wreg(TZIC1 + 0x2C, 1 << 14);
        enf_ctx(false, true);
        m.write32(0x4003_2420, 0x0);
        assert_ne!(enf_rreg(SR4) & (1 << 14), 0, "NS PRIVCFGR sec-bit attempt flags");
        enf_ctx(true, true);
        assert_eq!(m.read32(0x4003_2420), 0x2, "NS PRIVCFGR write ignores SECy=1 bit");
        // MPCBB PRIVCFGR NS attempt on SEC block0: retained + flag bit25.
        enf_wreg(TZIC1 + 0x2C, 1 << 25);
        enf_ctx(false, true);
        m.write32(MPCBB1 + 0x200, 0xFFFF_FFFE);
        assert_ne!(enf_rreg(SR4) & (1 << 25), 0, "MPCBB1_REG flag raised");
        enf_ctx(true, true);
        assert_ne!(m.read32(MPCBB1 + 0x200) & 0x1, 0, "SECy=1 bit retained");
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_h5_port_and_l5_no_priv_judge() {
        let sys = crate::system::test_dummy_system();
        let mk = |svd: &'static str| {
            crate::peripherals::Peripherals::from_svd(
                svd, crate::system::dummy_gpio(),
                &crate::ext_devices::ExtDevices::default())
        };
        // H5: TIM2 SEC (SECCFGR1 bit0) -> NS data Illegal(1,0,0).
        let mut p5 = mk(include_str!("../../../site/vendor/stm32h563.svd"));
        p5.write(&sys, 0x4003_2410, 4, 0x1);
        enf_ctx(false, true);
        assert_eq!(p5.gtzc_judge(0x4000_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 0, 0), "H5 TIM2 port gate");
        // L5: block0 NS (VCTR0 bit0 cleared) -> NS-unpriv passes
        // (L5 MPCBB has no PRIVCFGR; judge priv word reads 0).
        let mut pl = mk(include_str!("../../../site/vendor/stm32l552.svd"));
        enf_ctx(true, true);
        pl.write(&sys, 0x4003_2D00, 4, 0xFFFF_FFFE);
        enf_ctx(false, false);
        assert_eq!(pl.gtzc_judge(0x2000_0000, 4, false, false),
            GtzcVerdict::Pass, "L5 NS-unpriv NS block passes (no PRIV dimension)");
        enf_teardown();
    }

    // ---- MPCWM watermark pins (RM0456 §5.4.2/§5.4.3/§5.6.8-10, RM0438
    // §5.3.2/§5.5.6-7 for L5; rsemu-dev-stm32 models MPCWM storage-only,
    // so the denied outcomes mirror the §171 MPCBB table minus the
    // MPCBB-only SRWILADIS escape).
    const TZSC1U: u32 = 0x4003_2400;

    #[test]
    fn gtzc_enf_mpcwm_octospi1_default_and_subregion() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        m.map_extra(0x9000_0000, 0x40_000);
        m.load(&[0x78, 0x56, 0x34, 0x12], 0x9000_0000);
        m.load(&[0xBC, 0x9A, 0x78, 0x56], 0x9002_0000);
        enf_wreg(TZIC1 + 0x2C, 1 << 16); // FCR4 clear OCTOSPI1_MEMF
        // Reset default (TZEN=1): whole OCTOSPI1 window SEC+PRIV.
        enf_ctx(false, true);
        assert_eq!(m.read32(0x9000_0000), 0, "NS read of default-SEC OCTOSPI1 RAZ");
        assert_eq!(enf_rreg(SR4) & (1 << 16), 1 << 16, "OCTOSPI1_MEM flag set");
        enf_ctx(true, true);
        assert_eq!(m.read32(0x9000_0000), 0x1234_5678, "S read of SEC window passes");
        // MPCWM1A: granule0 (128K @0x90000000) NS+NPRIV. CFGR=SREN, R=LEN1.
        enf_wreg(TZSC1U + 0x40, 0x1);
        enf_wreg(TZSC1U + 0x44, 1 << 16);
        enf_wreg(TZIC1 + 0x2C, 1 << 16);
        enf_ctx(false, false);
        assert_eq!(m.read32(0x9000_0000), 0x1234_5678, "NS reads opened subregion");
        assert_eq!(enf_rreg(SR4) & (1 << 16), 0, "no flag on legal NS read");
        // S -> NS watermarked area: RAZ+flag (no SRWILADIS for MPCWM).
        enf_ctx(true, true);
        assert_eq!(m.read32(0x9000_0000), 0, "S read of NS subregion RAZ");
        assert_eq!(enf_rreg(SR4) & (1 << 16), 1 << 16, "S->NS watermark flag");
        // Outside the subregion the SEC default still applies.
        enf_wreg(TZIC1 + 0x2C, 1 << 16);
        enf_ctx(false, true);
        assert_eq!(m.read32(0x9002_0000), 0, "NS read outside subregion RAZ");
        assert_eq!(enf_rreg(SR4) & (1 << 16), 1 << 16);
        // Straddle: word spanning granule0 (NS) -> granule1 (SEC) refused whole.
        enf_wreg(TZIC1 + 0x2C, 1 << 16);
        assert_eq!(m.read32(0x9001_FFFE), 0, "straddling word reads zero");
        assert_eq!(enf_rreg(SR4) & (1 << 16), 1 << 16, "straddle flags");
        // Fetch rows (judge-level, loop-top gate consumes these).
        let p = &crate::sys().p;
        enf_ctx(false, true);
        assert_eq!(p.gtzc_judge(0x9002_0000, 4, false, true),
            GtzcVerdict::Fault { flag: Some((1, 3, 16)) }, "NS fetch SEC window");
        enf_ctx(true, true);
        assert_eq!(p.gtzc_judge(0x9000_0000, 4, false, true),
            GtzcVerdict::Fault { flag: Some((1, 3, 16)) }, "S fetch NS subregion");
        enf_ctx(false, false);
        assert_eq!(p.gtzc_judge(0x9000_0000, 4, false, true),
            GtzcVerdict::Pass, "NS fetch NS subregion passes");
        // PRIV flavour: CFGR=SREN|PRIV (SEC=0) — unprivileged data silent,
        // unprivileged fetch bus error no flag.
        enf_wreg(TZSC1U + 0x40, 0x201);
        enf_wreg(TZIC1 + 0x2C, 1 << 16);
        enf_ctx(false, false);
        assert_eq!(p.gtzc_judge(0x9000_0000, 4, false, false),
            GtzcVerdict::Silent, "NS-unpriv data to PRIV subregion silent");
        assert_eq!(m.read32(0x9000_0000), 0, "silent read RAZ");
        assert_eq!(enf_rreg(SR4) & (1 << 16), 0, "silent: no flag");
        assert_eq!(p.gtzc_judge(0x9000_0000, 4, false, true),
            GtzcVerdict::Fault { flag: None }, "unpriv fetch PRIV subregion");
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_mpcwm_bkpsram_32b_subregion() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        m.map_extra(0x4003_6400, 0x800);
        m.load(&[0x44, 0x33, 0x22, 0x11], 0x4003_6400);
        m.load(&[0x88, 0x77, 0x66, 0x55], 0x4003_6420);
        enf_wreg(TZIC1 + 0x2C, 1 << 18); // FCR4 clear BKPSRAMF
        // Default SEC+PRIV (BKPSRAM window is the NS alias 0x40036400).
        enf_ctx(false, true);
        assert_eq!(m.read32(0x4003_6400), 0, "NS read default-SEC BKPSRAM RAZ");
        assert_eq!(enf_rreg(SR4) & (1 << 18), 1 << 18, "BKPSRAM flag set");
        enf_ctx(true, true);
        assert_eq!(m.read32(0x4003_6400), 0x1122_3344, "S read passes");
        // MPCWM4A: granule1 (32B @+0x20) NS+NPRIV; granule0 stays SEC.
        enf_wreg(TZSC1U + 0x70, 0x1);
        enf_wreg(TZSC1U + 0x74, (1 << 16) | 1);
        enf_wreg(TZIC1 + 0x2C, 1 << 18);
        enf_ctx(false, false);
        assert_eq!(m.read32(0x4003_6420), 0x5566_7788, "NS reads opened 32B granule");
        assert_eq!(enf_rreg(SR4) & (1 << 18), 0, "no flag on legal read");
        enf_ctx(true, true);
        assert_eq!(m.read32(0x4003_6420), 0, "S read of NS granule RAZ");
        assert_eq!(enf_rreg(SR4) & (1 << 18), 1 << 18, "S->NS BKPSRAM flag");
        enf_wreg(TZIC1 + 0x2C, 1 << 18);
        enf_ctx(false, true);
        assert_eq!(m.read32(0x4003_6400), 0, "NS read of still-SEC granule0 RAZ");
        assert_eq!(enf_rreg(SR4) & (1 << 18), 1 << 18);
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_mpcwm_overlap_and_saturation() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        m.map_extra(0x6000_0000, 0x60_000);
        m.load(&[0x00, 0x00, 0x00, 0xA0], 0x6000_0000);
        m.load(&[0x11, 0x11, 0x11, 0xA1], 0x6002_0000);
        m.load(&[0x22, 0x22, 0x22, 0xA2], 0x6004_0000);
        // MPCWM2 (FMC_BANK1): A = NS granules[0,2), B = SEC granules[1,3).
        enf_wreg(TZSC1U + 0x50, 0x1); // A: SREN, SEC=0
        enf_wreg(TZSC1U + 0x54, 2 << 16); // A: START0 LEN2
        enf_wreg(TZSC1U + 0x58, 0x101); // B: SREN|SEC
        enf_wreg(TZSC1U + 0x5C, (2 << 16) | 1); // B: START1 LEN2
        let p = &crate::sys().p;
        // Granule0: A-only NS.
        enf_ctx(false, true);
        assert_eq!(m.read32(0x6000_0000), 0xA000_0000, "A-only NS passes");
        enf_ctx(true, true);
        assert_eq!(m.read32(0x6000_0000), 0, "A-only S refused");
        // Granule1: overlap A(NS) x B(SEC) -> NS (Table 36: SEC iff both).
        enf_ctx(false, true);
        assert_eq!(m.read32(0x6002_0000), 0xA111_1111, "overlap resolves NS");
        enf_ctx(true, true);
        assert_eq!(m.read32(0x6002_0000), 0, "overlap S refused");
        assert_eq!(enf_rreg(SR4) & (1 << 17), 1 << 17, "FSMC_MEMF flag");
        // Granule2: B-only SEC.
        enf_ctx(true, true);
        assert_eq!(m.read32(0x6004_0000), 0xA222_2222, "B-only SEC S passes");
        enf_ctx(false, true);
        assert_eq!(m.read32(0x6004_0000), 0, "B-only SEC NS refused");
        // Saturation: A START=2047 LEN=0xFFF clamps to the final granule.
        enf_wreg(TZSC1U + 0x54, (0xFFF << 16) | 2047);
        enf_ctx(false, true);
        assert_eq!(p.gtzc_judge(0x6FFE_0000, 4, false, false),
            GtzcVerdict::Pass, "saturated last granule is A-only NS");
        assert_eq!(p.gtzc_judge(0x7000_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 19), "next window (OCTOSPI2 MPCWM5) default SEC");
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_mpcwm_h5_sdrambank_and_bkpsram_judge() {
        let sys = crate::system::test_dummy_system();
        let mut p5 = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h563.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default());
        enf_ctx(true, true);
        // MPCWM3B (FMC_SDRAM_BANK_1 @0xC0000000): granule0 NS.
        p5.write(&sys, 0x4003_2468, 4, 0x1); // MPCWM3BCFGR SREN
        p5.write(&sys, 0x4003_246C, 4, 1 << 16); // MPCWM3BR LEN1 START0
        // MPCWM4A (BKPSRAM): granule1 (32B) NS.
        p5.write(&sys, 0x4003_2470, 4, 0x1); // MPCWM4ACFGR SREN
        p5.write(&sys, 0x4003_2474, 4, (1 << 16) | 1); // MPCWM4AR START1 LEN1
        enf_ctx(false, true);
        assert_eq!(p5.gtzc_judge(0xC000_0000, 4, false, false),
            GtzcVerdict::Pass, "H5 SDRAM1 NS subregion passes");
        assert_eq!(p5.gtzc_judge(0xC002_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 19), "H5 SDRAM1 outside subregion SEC default");
        assert_eq!(p5.gtzc_judge(0x8000_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 19), "H5 FMC_BANK3 (MPCWM3A) default SEC");
        assert_eq!(p5.gtzc_judge(0x4003_6420, 4, false, false),
            GtzcVerdict::Pass, "H5 BKPSRAM granule1 NS passes");
        assert_eq!(p5.gtzc_judge(0x4003_6400, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 20), "H5 BKPSRAM granule0 SEC flag bit20");
        enf_ctx(true, true);
        assert_eq!(p5.gtzc_judge(0xC000_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 19), "H5 S data to NS SDRAM1 refused");
        assert_eq!(p5.gtzc_judge(0x4003_6420, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 20), "H5 S data to NS BKPSRAM granule refused");
        enf_teardown();
    }

    #[test]
    fn gtzc_enf_mpcwm_l5_nswmr_judge() {
        let sys = crate::system::test_dummy_system();
        let mut pl = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32l552.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default());
        enf_ctx(true, true);
        // Default (TZEN=1): whole OCTOSPI/FMC windows secure. Flag bits
        // per RM0438 §5.7.6 SR3 + CMSIS GTZC_CFGR3: OCTOSPI1_MEMF@3,
        // FMC_MEMF@2 (FMC NAND and NOR SHARE bit2 — §5.7.3/5.7.9 same).
        // (The SVD's MPCWM1F@2/MPCWM2F@3 names are un-attributed sequential
        // labels; RM+CMSIS agree against that reading — see L5_MPCWM.)
        enf_ctx(false, true);
        assert_eq!(pl.gtzc_judge(0x9000_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 2, 3), "L5 default SEC OCTOSPI, OCTOSPI1_MEMF@3");
        assert_eq!(pl.gtzc_judge(0x6000_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 2, 2), "L5 default SEC FMC_NOR, FMC_MEMF@2");
        assert_eq!(pl.gtzc_judge(0x8000_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 2, 2), "L5 default SEC FMC_NAND shares FMC_MEMF@2");
        // MPCWM1 NSWMR1 @TZSC+0x30: LGTH=1 START=0 -> granule0 NS.
        enf_ctx(true, true);
        pl.write(&sys, 0x4003_2430, 4, 1 << 16);
        enf_ctx(false, true);
        assert_eq!(pl.gtzc_judge(0x9000_0000, 4, false, false),
            GtzcVerdict::Pass, "L5 NSWMR granule0 NS passes");
        assert_eq!(pl.gtzc_judge(0x9002_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 2, 3), "L5 outside NSWMR still SEC");
        assert_eq!(pl.gtzc_judge(0x9002_0000, 4, false, true),
            GtzcVerdict::Fault { flag: Some((1, 2, 3)) }, "L5 NS fetch SEC");
        enf_ctx(true, true);
        assert_eq!(pl.gtzc_judge(0x9000_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 2, 3), "L5 S data to NS watermark refused");
        // MPCWM2 (FMC_NOR) NSWMR1 @TZSC+0x38: granule0 NS, flag FMC_MEMF@2.
        enf_ctx(true, true);
        pl.write(&sys, 0x4003_2438, 4, 1 << 16);
        enf_ctx(false, true);
        assert_eq!(pl.gtzc_judge(0x6000_0000, 4, false, false),
            GtzcVerdict::Pass, "L5 MPCWM2 granule0 NS passes");
        enf_ctx(true, true);
        assert_eq!(pl.gtzc_judge(0x6000_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 2, 2), "L5 S to NS MPCWM2 refused, FMC_MEMF@2");
        // MPCWM3 NSWMR1 @TZSC+0x40 (FMC_NAND): same shared FMC_MEMF@2
        // (RM0438 §5.7.6: "FMC NAND and FMC NOR") — no distinct MPCWM3F.
        enf_ctx(true, true);
        pl.write(&sys, 0x4003_2440, 4, 1 << 16);
        enf_ctx(false, true);
        assert_eq!(pl.gtzc_judge(0x8000_0000, 4, false, false),
            GtzcVerdict::Pass, "L5 MPCWM3 granule0 NS passes");
        enf_ctx(true, true);
        assert_eq!(pl.gtzc_judge(0x8000_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 2, 2), "L5 S to NS MPCWM3 refused, shared FMC_MEMF@2");
        // No BKPSRAM MPCWM on L5 (RM0438 Table 24 lists OCTOSPI/FMC_NOR/
        // FMC_NAND only; HAL switch has no BKPSRAM case): the backup-SRAM
        // window @0x40006400 is a TZSC port (default NS), never watermark-
        // gated — NS access passes with no MPCWM flag.
        enf_ctx(false, true);
        assert_eq!(pl.gtzc_judge(0x4000_6400, 4, false, false),
            GtzcVerdict::Pass, "L5 BKPSRAM window not MPCWM-gated");
        enf_teardown();
    }

    // L5 NSWMR saturation-on-write (RM0438 §5.5.6): "If programmed
    // NSWM1LGTH + NSWM1STRT is over 2048, the value stored in the
    // register is truncated to (0x800 - NSWM1STRT). Any subsequent
    // read returns this value." Reserved bits 31:28/15:11 read 0.
    #[test]
    fn gtzc_l5_nswmr_saturation_stores_truncated_length() {
        let sys = crate::system::test_dummy_system();
        let mut pl = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32l552.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default());
        enf_ctx(true, true);
        let w = 0xF000_0000u32 | (0xFFF << 16) | (0x1F << 11) | 2047;
        pl.write(&sys, 0x4003_2430, 4, w); // MPCWM1 NSWMR1
        let rb = pl.read(&sys, 0x4003_2430, 4);
        assert_eq!(rb, (1 << 16) | 2047,
            "LENGTH saturates to 0x800-2047=1, reserved masked, got {rb:#x}");
        enf_ctx(false, true);
        assert_eq!(pl.gtzc_judge(0x9000_0000 + 2047 * 0x2_0000, 4, false, false),
            GtzcVerdict::Pass, "saturated last granule is NS");
        assert_eq!(pl.gtzc_judge(0x9000_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 2, 3), "before START still SEC");
        enf_teardown();
    }

    // Reserved-bit masking on the CR/CFGR/R registers the judge reads
    // (RM0456 §5.6.1 TZSC CR bits31:1, §5.6.8 MPCWM CFGR bits31:10+7:2,
    // §5.6.9 MPCWM R bits31:28+15:11, §5.8.1 MPCBB CR bits29:1 — all
    // "Reserved, must be kept at reset value").
    #[test]
    fn gtzc_reserved_bits_masked_on_cfgr_r_and_cr() {
        let sys = crate::system::test_dummy_system();
        enf_ctx(true, true);
        let mut m = Gtzc::new("GTZC1_MPCBB1").unwrap();
        m.write(&sys, 0x00, 0xFFFF_FFFF);
        assert_eq!(m.read(&sys, 0x00), 0xC000_0001,
            "MPCBB CR: only SRWILADIS31+INVSECSTATE30+GLOCK0 store");
        let mut t = Gtzc::new("GTZC1_TZSC").unwrap();
        t.write(&sys, 0x00, 0xFFFF_FFFF);
        assert_eq!(t.read(&sys, 0x00), 0x1, "TZSC CR: only LCK0 stores");
        let mut t2 = Gtzc::new("GTZC1_TZSC").unwrap();
        t2.write(&sys, 0x44, 0xFFFF_FFFF); // MPCWM1AR first (SRLOCK after)
        assert_eq!(t2.read(&sys, 0x44), 0x0FFF_07FF,
            "MPCWM R: LENGTH[27:16]+START[10:0] only");
        t2.write(&sys, 0x40, 0xFFFF_FFFF); // MPCWM1ACFGR
        assert_eq!(t2.read(&sys, 0x40), 0x303,
            "MPCWM CFGR: PRIV9+SEC8+SRLOCK1+SREN0 only");
        enf_teardown();
    }

    // ---- §171 residuals: deep-offset port coverage + non-TZSC
    // TrustZone-aware TZIC sources (RM0456 §7.5.1/§10.8.1/§11.5.1/
    // §15.2.2/§17.4.14/§18.4.14/§23.6.6; SVD SR field maps).

    // Port judge windows follow the claimed slot span, not a fixed
    // 0x400: PKA (slot +0x2000) and OTG_FS (slot +0x5000) deep offsets
    // gate; DMA2D CLUTs (+0x400/+0x800, silicon span +0xC00 past the
    // generic 0x400 slot cap) gate via the silicon-span override; a
    // wider earlier window never swallows the next port (TIM2 SEC
    // must not gate TIM4's base, the very next 0x400 page).
    #[test]
    fn gtzc_enf_deep_offset_port_windows() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        enf_wreg(0x4003_2418, (1 << 14) | (1 << 10) | (1 << 5)); // PKA+OTG+DMA2D SEC
        enf_wreg(0x4003_2410, 0x1); // TIM2 SEC only
        enf_ctx(false, true);
        // Mem-level: PKA RAM window at +0x800 reads zero + SR3 bit14.
        assert_eq!(m.read32(0x420C_2800), 0, "deep PKA read RAZ");
        assert_eq!(enf_rreg(TZIC1 + 0x18) & (1 << 14), 1 << 14, "PKA flag via deep offset");
        let p = &crate::sys().p;
        assert_eq!(p.gtzc_judge(0x420C_2800, 4, false, false),
            GtzcVerdict::Illegal(1, 2, 14), "PKA+0x800 gated");
        assert_eq!(p.gtzc_judge(0x4204_0900, 4, false, false),
            GtzcVerdict::Illegal(1, 2, 10), "OTG_FS+0x900 gated");
        assert_eq!(p.gtzc_judge(0x4002_B800, 4, false, false),
            GtzcVerdict::Illegal(1, 2, 5), "DMA2D BGCLUT+0x800 gated (silicon span)");
        assert_eq!(p.gtzc_judge(0x4000_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 0, 0), "TIM2 base still gated");
        assert_eq!(p.gtzc_judge(0x4000_0800, 4, false, false),
            GtzcVerdict::Pass, "TIM4 base not swallowed by TIM2 window");
        enf_teardown();
    }

    // FLASH (RM0456 §7.5.1 + Table 68/72): NS access to a secure
    // FLASH register = RAZ/WI + FLASH_REG (U5 SR4 bit1); NS access to
    // a secure flash page (watermark range or SECBB bit) = RAZ/WI +
    // FLASH (bit2) for data, bus error + flag for fetch. Secure
    // accesses pass throughout.
    #[test]
    fn gtzc_enf_flash_reg_and_memory() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        const FLASH: u32 = 0x4002_2000;
        enf_wreg(FLASH + 0x24, 0x1234); // SECSR plant
        m.load(&[0xDE, 0xAD, 0xBE, 0xEF], 0x0800_0000);
        m.load(&[1, 2, 3, 4], 0x0800_2000); // page 1 (8 KiB pages)
        m.load(&[5, 6, 7, 8], 0x0800_4000); // page 2
        enf_ctx(false, true);
        assert_eq!(m.read32(FLASH + 0x24), 0, "NS read of SECSR RAZ");
        assert_eq!(enf_rreg(SR4) & (1 << 1), 1 << 1, "FLASH_REG flag");
        m.write32(FLASH + 0x50, 0); // SECWM1R1 NS write attempt
        enf_ctx(true, true);
        assert_eq!(enf_rreg(FLASH + 0x50), 0xFF00_FF00, "NS SECWM write ignored");
        enf_ctx(false, true);
        assert_eq!(crate::sys().p.gtzc_judge(FLASH + 0x08, 4, false, false),
            GtzcVerdict::Pass, "NSKEYR is a nonsecure register: pass");
        // Factory watermarks (PSTRT=0, PEND=0xFF): every page secure.
        assert_eq!(crate::sys().p.gtzc_judge(0x0800_0000, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 2), "NS data to secure page");
        assert_eq!(crate::sys().p.gtzc_judge(0x0800_0000, 4, false, true),
            GtzcVerdict::Fault { flag: Some((1, 3, 2)) }, "NS fetch secure page");
        assert_eq!(m.read32(0x0800_0000), 0, "NS read secure page RAZ");
        assert_eq!(enf_rreg(SR4) & (1 << 2), 1 << 2, "FLASH flag");
        enf_ctx(true, true);
        assert_eq!(crate::sys().p.gtzc_judge(0x0800_0000, 4, false, false),
            GtzcVerdict::Pass, "secure data passes");
        assert_eq!(m.read32(0x0800_0000), 0xEFBE_ADDE, "secure read sees page 0");
        // Carve: watermark = page 1 only; SECBB bit2 secures page 2.
        enf_wreg(FLASH + 0x50, 0x0001_0001); // SECWM1R1 PSTRT=1 PEND=1
        enf_wreg(FLASH + 0x80, 0x4); // SEC1BBR1 bit2
        enf_ctx(false, true);
        assert_eq!(crate::sys().p.gtzc_judge(0x0800_0000, 4, false, false),
            GtzcVerdict::Pass, "page 0 carved NS");
        assert_eq!(crate::sys().p.gtzc_judge(0x0800_2000, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 2), "page 1 watermark-secure");
        assert_eq!(crate::sys().p.gtzc_judge(0x0800_4000, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 2), "page 2 SECBB-secure");
        enf_teardown();
    }

    // GPDMA1 (RM0456 §17.4.14-15): channel registers follow the
    // channel's SECCFGR/PRIVCFGR state; NS access to a secure channel
    // (incl. the deep channel-8 page past +0x400) = RAZ/WI + GPDMA1
    // flag (U5 SR4 bit0); unprivileged access to a privileged
    // channel = silent; the global config registers stay readable.
    #[test]
    fn gtzc_enf_gpdma_channel_and_deep() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        const GPDMA1: u32 = 0x4002_0000;
        enf_wreg(GPDMA1 + 0x00, (1 << 0) | (1 << 8)); // SECCFGR ch0 + ch8
        enf_wreg(GPDMA1 + 0x04, 1 << 1); // PRIVCFGR ch1
        enf_ctx(false, true);
        assert_eq!(crate::sys().p.gtzc_judge(GPDMA1 + 0x60, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 0), "NS to secure C0SR");
        assert_eq!(crate::sys().p.gtzc_judge(GPDMA1 + 0x460, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 0), "NS to secure C8SR (deep page)");
        assert_eq!(crate::sys().p.gtzc_judge(GPDMA1 + 0x00, 4, false, false),
            GtzcVerdict::Pass, "SECCFGR readable by anyone");
        assert_eq!(m.read32(GPDMA1 + 0x60), 0, "NS C0SR read RAZ");
        assert_eq!(enf_rreg(SR4) & (1 << 0), 1 << 0, "GPDMA1 flag");
        enf_wreg(TZIC1 + 0x2C, 1 << 0); // FCR4 clear
        enf_ctx(false, false);
        assert_eq!(crate::sys().p.gtzc_judge(GPDMA1 + 0xE0, 4, false, false),
            GtzcVerdict::Silent, "NS-unpriv to PRIV C1SR silent");
        assert_eq!(m.read32(GPDMA1 + 0xE0), 0, "priv channel read RAZ");
        assert_eq!(enf_rreg(SR4) & (1 << 0), 0, "silent: no GPDMA1 flag");
        enf_ctx(true, false);
        assert_eq!(crate::sys().p.gtzc_judge(GPDMA1 + 0xE0, 4, false, false),
            GtzcVerdict::Silent, "S-unpriv to PRIV C1SR silent");
        enf_ctx(true, true);
        assert_eq!(crate::sys().p.gtzc_judge(GPDMA1 + 0x60, 4, false, false),
            GtzcVerdict::Pass, "secure+priv passes");
        enf_teardown();
    }

    // TrustZone-aware CONFIG-register writes (the only event-pinned
    // class for RCC/PWR/EXTI/SYSCFG — secured-function bits are
    // RAZ/WI with NO event, RM0456 §11.5.1/§10.8.1/§23.6.6/§15.2.2):
    // NS write to RCC_SECCFGR/PWR_SECCFGR/EXTI_SECCFGR1/SYSCFG_SECCFGR
    // and any NS access to SYSCFG_CSLCKR raise the peripheral's
    // GTZC2 SR2 flag; reads of the config registers pass.
    #[test]
    fn gtzc_enf_aware_config_write_flags() {
        use crate::cpu::mem::Memory as _;
        let mut m = enf_env();
        const RCC: u32 = 0x4602_0C00;
        const PWR: u32 = 0x4602_0800;
        const EXTI: u32 = 0x4602_2000;
        const SYSCFG: u32 = 0x4600_0400;
        const TZIC2: u32 = 0x4602_3400;
        const SR2_2: u32 = TZIC2 + 0x14;
        enf_wreg(RCC + 0x110, 0x1); // RCC_SECCFGR.HSISEC plant (secure)
        enf_ctx(false, true);
        let p = &crate::sys().p;
        assert_eq!(p.gtzc_judge(RCC + 0x110, 4, true, false),
            GtzcVerdict::Illegal(2, 1, 4), "NS write RCC_SECCFGR");
        assert_eq!(p.gtzc_judge(RCC + 0x110, 4, false, false),
            GtzcVerdict::Pass, "RCC_SECCFGR read by anyone");
        assert_eq!(p.gtzc_judge(RCC + 0x00, 4, false, false),
            GtzcVerdict::Pass, "RCC_CR secured bits: no event class");
        assert_eq!(p.gtzc_judge(PWR + 0x30, 4, true, false),
            GtzcVerdict::Illegal(2, 1, 3), "NS write PWR_SECCFGR");
        assert_eq!(p.gtzc_judge(EXTI + 0x14, 4, true, false),
            GtzcVerdict::Illegal(2, 1, 6), "NS write EXTI_SECCFGR1");
        assert_eq!(p.gtzc_judge(SYSCFG + 0x00, 4, true, false),
            GtzcVerdict::Illegal(2, 1, 0), "NS write SYSCFG_SECCFGR");
        assert_eq!(p.gtzc_judge(SYSCFG + 0x00, 4, false, false),
            GtzcVerdict::Pass, "SYSCFG_SECCFGR read by anyone");
        assert_eq!(p.gtzc_judge(SYSCFG + 0x10, 4, false, false),
            GtzcVerdict::Illegal(2, 1, 0), "NS read SYSCFG_CSLCKR");
        // Mem-level: NS RCC_SECCFGR write ignored + RCCF (GTZC2 SR2 b4).
        m.write32(RCC + 0x110, 0xFFFF_FFFF);
        enf_ctx(true, true);
        assert_eq!(enf_rreg(RCC + 0x110), 0x1, "NS RCC_SECCFGR write ignored");
        assert_eq!(enf_rreg(SR2_2) & (1 << 4), 1 << 4, "RCCF raised");
        enf_teardown();
    }

    // H5/L5 spots for the same aware arms (SVD bases/offsets/SR bits;
    // RM0481/RM0351 chapters not fetched — SVD-pattern provenance,
    // like the §171 H5/L5 port tables).
    #[test]
    fn gtzc_enf_h5_l5_aware_spots() {
        let sys = crate::system::test_dummy_system();
        let mk = |svd: &'static str| {
            crate::peripherals::Peripherals::from_svd(
                svd, crate::system::dummy_gpio(),
                &crate::ext_devices::ExtDevices::default())
        };
        let mut p5 = mk(include_str!("../../../site/vendor/stm32h563.svd"));
        enf_ctx(true, true);
        p5.write(&sys, 0x4002_0000, 4, 0x1); // H5 GPDMA1 SECCFGR ch0
        enf_ctx(false, true);
        assert_eq!(p5.gtzc_judge(0x4402_0C00 + 0x110, 4, true, false),
            GtzcVerdict::Illegal(1, 3, 10), "H5 NS write RCC_SECCFGR");
        assert_eq!(p5.gtzc_judge(0x4002_2000 + 0x24, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 2), "H5 NS read FLASH_SECSR");
        assert_eq!(p5.gtzc_judge(0x4002_0000 + 0x60, 4, false, false),
            GtzcVerdict::Illegal(1, 3, 0), "H5 NS to secure GPDMA1 C0");
        let pl = mk(include_str!("../../../site/vendor/stm32l552.svd"));
        assert_eq!(pl.gtzc_judge(0x4002_1000 + 0xB8, 4, true, false),
            GtzcVerdict::Illegal(1, 1, 25), "L5 NS write RCC_SECCFGR");
        assert_eq!(pl.gtzc_judge(0x4002_2000 + 0x24, 4, false, false),
            GtzcVerdict::Illegal(1, 1, 27), "L5 NS read FLASH_SECSR");
        assert_eq!(pl.gtzc_judge(0x4000_7000 + 0x78, 4, true, false),
            GtzcVerdict::Illegal(1, 1, 20), "L5 NS write PWR_SECCFGR");
        enf_teardown();
    }

    // DMA2D master attrs ride the job words (RM0456 TZSC DMA2DSEC/
    // DMA2DPRIV = SECCFGR3/PRIVCFGR3 bit5; rsemu MasterAttrs pattern):
    // word14 = secure | enforce<<1, word15 = privileged, snapshot at
    // START. The JS driver judges each line when the enforce bit is set.
    #[test]
    fn gtzc_enf_dma2d_job_attrs() {
        let _m = enf_env();
        let sys = crate::sys();
        const TZSC1: u32 = 0x4003_2400;
        enf_wreg(TZSC1 + 0x18, 1 << 5); // SECCFGR3.DMA2DSEC
        enf_wreg(TZSC1 + 0x28, 1 << 5); // PRIVCFGR3.DMA2DPRIV
        const DMA2D: u32 = 0x4002_B000;
        enf_ctx(true, true);
        sys.p.write(sys, DMA2D + 0x0C, 4, 0x2000_0100); // FGMAR
        sys.p.write(sys, DMA2D + 0x3C, 4, 0x2000_0200); // OMAR
        sys.p.write(sys, DMA2D + 0x44, 4, (2 << 16) | 2); // NLR 2x2
        sys.p.write(sys, DMA2D + 0x00, 4, 1); // CR START, mode 0 (M2M)
        let job = crate::peripherals::dma2d::take_job().expect("job staged");
        assert_eq!(job[0], 0, "mode 0 M2M");
        assert_eq!(job[14] & 1, 1, "word14 secure bit = DMA2DSEC");
        assert_eq!(job[14] & 2, 2, "word14 enforce bit = GTZC enforcement on");
        assert_eq!(job[15], 1, "word15 privileged bit = DMA2DPRIV");
        enf_teardown();
    }
}
