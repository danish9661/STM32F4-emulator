use crate::system::System;
use super::Peripheral;

/// How many SAU regions a SecureOnly part here implements (rsemu
/// `Config::with_sau_regions`; the Cortex-M33 TRM allows 0/4/8 — this
/// tree models the full 8 whenever the SecureOnly tier latch is set).
pub const SAU_REGION_COUNT: usize = 8;

/// Which enabled PMSAv8 regions an address falls in (rsemu `MpuMatch`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum V8Match {
    None,
    One(u8),
    Overlap,
}

/// What security attribution says about an address (rsemu
/// `Attribution`, DDI 0553 `SecurityCheck`'s SAttributes). `nsc` is
/// internal to the SAU/IDAU combine; TT only needs ns + region names.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attribution {
    pub ns: bool,
    pub nsc: bool,
    pub sregion: Option<u8>,
    pub iregion: Option<u8>,
}

/// Whether an address is one the architecture exempts from attribution
/// whatever the SAU and IDAU say (rsemu `arch_exempt`, DDI 0553
/// `SecurityCheck`): ITM/DWT/FPB, the SCS and its NS alias, TPIU/ETM,
/// and the ROM table.
pub fn arch_exempt(addr: u32) -> bool {
    matches!(
        addr,
        0xE000_0000..=0xE000_2FFF
            | 0xE000_E000..=0xE000_EFFF
            | 0xE002_E000..=0xE002_EFFF
            | 0xE004_0000..=0xE004_1FFF
            | 0xE00F_F000..=0xE00F_FFFF
    )
}

/// Whether the default memory map makes `addr` execute-never (rsemu
/// `default_map_xn`): the Peripheral region `0x40000000..0x5FFFFFFF`
/// and everything from `0xA0000000` up.
pub fn default_map_xn(addr: u32) -> bool {
    (addr >= 0x4000_0000 && addr < 0x6000_0000) || addr >= 0xA000_0000
}

/// The STM32U5's IDAU (rsemu `Idau::STM32U5`; RM0456 Tables 3/8): the
/// three Secure aliases (flash `0x0C000000`, SRAM `0x30000000`,
/// peripherals `0x50000000`, bit 28 set below 0x60000000) are Secure,
/// NSC with no region number; everything else is Non-secure. Returns
/// (exempt, ns, nsc) in the combine's terms — the U5 table has no
/// Exempt or Secure-outright rows, so `exempt` is always false here
/// (kept for transcription fidelity with rsemu's `security_attribution`).
fn idau_stm32u5(addr: u32) -> (bool, bool, bool) {
    let secure_nsc = matches!(
        addr,
        0x0C00_0000..=0x0FFF_FFFF | 0x3000_0000..=0x3FFF_FFFF | 0x5000_0000..=0x5FFF_FFFF
    );
    if secure_nsc {
        (false, false, true)
    } else {
        (false, true, true)
    }
}

/// MPU (SVD `MPU` peripheral at 0xE000ED90). Region programming is stored
/// faithfully (TYPE/RNR/RBAR/RASR read back what a bring-up sequence
/// writes) and protection IS enforced: CTRL.ENABLE latches the model
/// sticky (`set_mpu_enabled`); the CPU gates every access through
/// `check_range` (privilege from the CURRENT_PRIV/HFNMI context, XN on
/// fetch, AP-field permissions, highest-numbered-region wins, subregions
/// for sizes >= 256B). Violations raise MemManage (or escalate to
/// HardFault when SHCSR.MEMFAULTENA is clear) with exact MMFSR/MMFAR.
/// No-region background is priv-only iff PRIVDEFENA (approximation: the
/// real default map has per-address XN; documented at the call site).
///
/// Under the v8m latch the same slot is a PMSAv8 MPU (S2: RBAR/RLAR
/// base+limit with A1-A3 aliases, overlap faults, MAIR storage) and
/// carries the SAU registers (S3 SecureOnly: storage + TT attribution
/// only, nothing enforced). The PMSAv7 paths are byte-identical when
/// the latch is off. Transcribed from rsemu-cpu-arm (MIT).
pub struct Mpu {
    ctrl: u32,          // +0x4 (ENABLE/HFNMIENA/PRIVDEFENA only)
    rnr: u32,           // +0x8
    rbar: [u32; 16],    // +0xC (per selected region); PMSAv8 RBAR under v8m (16 regions: M55-class; v7 uses [0..8])
    rasr: [u32; 16],    // +0x10; PMSAv8 RLAR (limit+enable) under v8m
    mair: [u32; 2],     // PMSAv8 MAIR0/1 (+0x30/+0x34): stored, never interpreted
    sau_ctrl: u32,      // SAU_CTRL (+0x40): ENABLE|ALLNS, SecureOnly tier only
    sau_rnr: u32,       // SAU_RNR (+0x48)
    sau_rbar: [u32; 8], // SAU_RBAR (+0x4C) per SAU_RNR
    sau_rlar: [u32; 8], // SAU_RLAR (+0x50) per SAU_RNR (ENABLE|NSC in [1:0])
    // TrustZone (S4): the other security state's MPU registers, swapped
    // with the live set on every security transition (rsemu SysBank).
    bank_ctrl: u32,
    bank_rnr: u32,
    bank_rbar: [u32; 16],
    bank_rasr: [u32; 16],
    bank_mair: [u32; 2],
    // SecureFault status (SCB 0xE000EDE4/0xE000EDE8 = slot +0x54/+0x58).
    sfsr: u32,
    sfar: u32,
}

impl Default for Mpu {
    fn default() -> Self {
        Self { ctrl: 0, rnr: 0, rbar: [0; 16], rasr: [0; 16], mair: [0; 2],
               sau_ctrl: 0, sau_rnr: 0, sau_rbar: [0; 8], sau_rlar: [0; 8],
               bank_ctrl: 0, bank_rnr: 0, bank_rbar: [0; 16], bank_rasr: [0; 16], bank_mair: [0; 2],
               sfsr: 0, sfar: 0 }
    }
}

impl Mpu {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "MPU" { Some(Box::new(Self::default())) } else { None }
    }

    fn region(&self) -> usize {
        (self.rnr & self.region_mask()) as usize
    }

    /// Region-number mask: PMSAv8 on M55-class parts has 16 regions
    /// (firmware programs RNR=8..15 from its DMA table — an 8-region
    /// model aliases them onto 0..7 and overlapping matches deny
    /// legit accesses); PMSAv7 keeps the 8-region mask.
    fn region_mask(&self) -> u32 {
        if crate::system::v8m_active() { 15 } else { 7 }
    }


    /// Whether region `idx` covers byte `addr` (RASR.ENABLE, power-of-2
    /// size >= 32B, RBAR-aligned base, SRD subregions for sizes >= 256B).
    /// Undersized regions and nonzero-SRD-on-small are UNPREDICTABLE on
    /// silicon; both read as never-matching here (deny-closed).
    fn region_covers(&self, idx: usize, addr: u32) -> bool {
        let rasr = self.rasr[idx];
        if rasr & 1 == 0 {
            return false;
        }
        // SIZE is bits [5:1] (5 bits, CMSIS MPU_RASR_SIZE_Msk 0x1F<<1;
        // HAL sizes run 0x04..0x1F). A 4-bit mask breaks every region
        // >64KB (OpenMV4P's 32MB SDRAM region decoded as 512B and
        // faulted sdram_test at base+0x200) — the earlier 0xF "fix"
        // for Flipper's RASR 0xF0027 was wrong; see the pins below.
        let sizef = ((rasr >> 1) & 0x1F) as u64;
        if sizef < 4 {
            return false;
        }
        let size = 1u64 << (sizef + 1);
        let base = (self.rbar[idx] & 0xFFFF_FFE0) as u64 & !(size - 1);
        let a = addr as u64;
        if a < base || a >= base + size {
            return false;
        }
        if size >= 256 {
            let sub = size / 8;
            if ((rasr >> 8) & 0xFF) >> ((a - base) / sub) & 1 != 0 {
                return false;
            }
        }
        true
    }

    fn highest_match(&self, addr: u32) -> Option<usize> {
        for i in (0..8).rev() {
            if self.region_covers(i, addr) {
                return Some(i);
            }
        }
        None
    }

    /// Highest matching region number (TT's MREGION). Under v8m this is
    /// the PMSAv8 match: named only when exactly one region covers the
    /// address (overlap names nothing — rsemu `mpu_match_v8`).
    pub fn tt_region(&self, addr: u32) -> Option<u32> {
        if crate::system::v8m_active() {
            return match self.match_v8(addr) {
                V8Match::One(n) => Some(n as u32),
                _ => None,
            };
        }
        self.highest_match(addr).map(|i| i as u32)
    }

    // ---- PMSAv8 (S2) + SAU/IDAU attribution (S3) ----
    //
    // Transcribed from rsemu-cpu-arm `v8m.rs`/`sys.rs` (MIT, Karpeles
    // Lab 2026; DDI 0553): base+limit regions (AP/XN live in RBAR[2:0]:
    // AP01 = bit1, RO = bit2, XN = bit0),
    // no priority among regions (overlap faults), PRIVDEFENA/HFNMIENA
    // as v7, MAIR stored never interpreted, RLAR.PXN (bit4) RES0 on
    // v8.0-M. Behind the v8m latch (`v8m_active()`); the PMSAv7 paths
    // above/below are untouched when it is off.

    /// Which region an RBAR/RLAR window offset (from RBAR +0xC) names,
    /// and whether it is the limit register. RBAR/RLAR reach RNR;
    /// alias n reaches `(RNR & !3) | n` (rsemu `mpu_alias`).
    fn mpu_alias(&self, offset: u32) -> (usize, bool) {
        let alias = offset / 8;
        let region = if alias == 0 { self.rnr } else { (self.rnr & !3) | alias };
        ((region & self.region_mask()) as usize, offset % 8 == 4)
    }

    /// The enabled PMSAv8 regions `addr` falls in (rsemu `mpu_match_v8`):
    /// base = RBAR&!0x1F, inclusive limit = RLAR|0x1F, ENABLE = RLAR bit0.
    pub fn match_v8(&self, addr: u32) -> V8Match {
        let mut found = V8Match::None;
        for n in 0..16 {
            let rlar = self.rasr[n];
            if rlar & 1 == 0 {
                continue;
            }
            let base = self.rbar[n] & !0x1F;
            let limit = rlar | 0x1F;
            if addr < base || addr > limit {
                continue;
            }
            found = match found {
                V8Match::None => V8Match::One(n as u8),
                _ => return V8Match::Overlap,
            };
        }
        found
    }

    /// Whether the PMSAv8 MPU permits the access (rsemu `mpu_permits_v8`).
    /// `neg_prio` is rsemu's priority<0 (any active handler). The
    /// default map denies fetches from the Peripheral/Device/System
    /// ranges whether the MPU is off, bypassed, or backgrounded, and
    /// system space (>= 0xE0000000) is execute-never under any region.
    pub fn permits_v8(&self, addr: u32, write: bool, exec: bool, priv_: bool, neg_prio: bool) -> bool {
        Self::permits_v8_with(self.ctrl, &self.rbar, &self.rasr, addr, write, exec, priv_, neg_prio)
    }

    /// S4: enabled-region match against the banked set (`TTA` MREGION).
    pub fn match_v8_banked(&self, addr: u32) -> V8Match {
        let mut found = V8Match::None;
        for n in 0..16 {
            let rlar = self.bank_rasr[n];
            if rlar & 1 == 0 {
                continue;
            }
            let base = self.bank_rbar[n] & !0x1F;
            let limit = rlar | 0x1F;
            if addr < base || addr > limit {
                continue;
            }
            found = match found {
                V8Match::None => V8Match::One(n as u8),
                _ => return V8Match::Overlap,
            };
        }
        found
    }

    /// S4: permits against the OTHER security state's banked MPU (`TTA`
    /// asks the alternate domain's MPU — rsemu `tt_response_tz`).
    pub fn permits_v8_banked(&self, addr: u32, write: bool, exec: bool, priv_: bool, neg_prio: bool) -> bool {
        Self::permits_v8_with(self.bank_ctrl, &self.bank_rbar, &self.bank_rasr, addr, write, exec, priv_, neg_prio)
    }

    fn permits_v8_with(ctrl: u32, rbar: &[u32], rasr: &[u32], addr: u32, write: bool, exec: bool, priv_: bool, neg_prio: bool) -> bool {
        let default_xn = exec && default_map_xn(addr);
        if ctrl & 1 == 0 {
            return !default_xn;
        }
        if neg_prio && ctrl & 0b10 == 0 {
            return !default_xn;
        }
        if exec && addr >= 0xE000_0000 {
            return false;
        }
        let mut found = V8Match::None;
        for n in 0..rasr.len() {
            let rlar = rasr[n];
            if rlar & 1 == 0 {
                continue;
            }
            let base = rbar[n] & !0x1F;
            let limit = rlar | 0x1F;
            if addr < base || addr > limit {
                continue;
            }
            found = match found {
                V8Match::None => V8Match::One(n as u8),
                _ => return false, // Overlap: deny (permits_v8 contract)
            };
        }
        let n = match found {
            V8Match::None => return priv_ && ctrl & 0b100 != 0 && !default_xn,
            V8Match::Overlap => return false,
            V8Match::One(n) => n as usize,
        };
        let rb = rbar[n];
        if exec && rb & 1 != 0 {
            return false;
        }
        let read_only = rb & (1 << 2) != 0;
        let any_privilege = rb & (1 << 1) != 0;
        if !priv_ && !any_privilege {
            return false;
        }
        !(read_only && write)
    }

    /// S4: exchange the live MPU register set with the banked one (every
    /// security transition — rsemu `Sys::swap_bank`'s MPU rows). The SAU
    /// is Secure-visible-only and never swaps.
    pub fn tz_swap(&mut self) {
        std::mem::swap(&mut self.ctrl, &mut self.bank_ctrl);
        std::mem::swap(&mut self.rnr, &mut self.bank_rnr);
        std::mem::swap(&mut self.rbar, &mut self.bank_rbar);
        std::mem::swap(&mut self.rasr, &mut self.bank_rasr);
        std::mem::swap(&mut self.mair, &mut self.bank_mair);
    }

    /// S4: latch SecureFault status (SFSR |= bits; SFAR when addressed).
    pub fn latch_secure(&mut self, bits: u32, addr: Option<u32>) {
        self.sfsr |= bits;
        if let Some(a) = addr {
            self.sfar = a;
        }
    }

    /// The SAU region `SAU_RNR` selects (rsemu `sau_slot`).
    fn sau_slot(&self) -> Option<usize> {
        let n = self.sau_rnr as usize;
        (n < SAU_REGION_COUNT).then_some(n)
    }

    /// DDI 0553 `SecurityCheck` for a data address with the PE in
    /// Secure state (rsemu `security_attribution`): the STM32U5 IDAU
    /// under the programmable SAU, arch-exempt ranges aside. Storage
    /// only — no access is checked against the result in this tier.
    pub fn security_attribution(&self, addr: u32) -> Attribution {
        let mut out = Attribution { ns: false, nsc: false, sregion: None, iregion: None };
        // The IDAU is asked about the 32-byte granule, as the SAU's
        // regions are aligned.
        let (idau_exempt, idau_ns, idau_nsc) = idau_stm32u5(addr & !0x1F);
        if idau_exempt || arch_exempt(addr) {
            return out;
        }
        if self.sau_ctrl & 1 != 0 {
            let mut multiple = false;
            for n in 0..SAU_REGION_COUNT {
                let rlar = self.sau_rlar[n];
                if rlar & 1 == 0 {
                    continue;
                }
                if addr < self.sau_rbar[n] || addr > (rlar | 0x1F) {
                    continue;
                }
                if out.sregion.is_some() {
                    multiple = true;
                } else {
                    out.nsc = rlar & 2 != 0;
                    out.ns = !out.nsc;
                    out.sregion = Some(n as u8);
                }
            }
            if multiple {
                out.ns = false;
                out.nsc = false;
                out.sregion = None;
            }
        } else if self.sau_ctrl & 2 != 0 {
            out.ns = true; // ALLNS with the SAU off
        }
        // The IDAU can only make an address more secure than the SAU did.
        if !idau_ns && (out.ns || (!idau_nsc && out.nsc)) {
            out.ns = false;
            out.nsc = idau_nsc;
        }
        out
    }

    /// Device-memory attribute of the highest matching region, from RASR
    /// TEX/S/C/B: shareable Device (TEX=0,C=0,B=1) or Device (TEX=2).
    /// The only observable use of memory types in an interpreter is the
    /// unaligned-Device rule (no caches exist to do anything else with
    /// them); everything else stays type-blind by design.
    fn region_is_device(&self, idx: usize) -> bool {
        let rasr = self.rasr[idx];
        let tex = (rasr >> 19) & 7;
        let c = (rasr >> 17) & 1;
        let b = (rasr >> 16) & 1;
        (tex == 0 && c == 0 && b == 1) || tex == 2
    }

    /// Whether `addr` is Device memory under the highest matching region
    /// (false with the MPU off or unmatched — background Normal for the
    /// memory paths that consult this).
    pub fn is_device(&self, addr: u32) -> bool {
        // PMSAv8 memory types come from MAIR, which is stored and
        // never interpreted (rsemu) — no Device attribution in v8 mode.
        if crate::system::v8m_active() {
            return false;
        }
        match self.highest_match(addr) {
            Some(i) => self.region_is_device(i),
            None => false,
        }
    }

    /// AP-field permission: (read/write x priv) per ARMv7-M. 0b100
    /// (UNPREDICTABLE) and 0b111 (reserved) deny everything.
    fn ap_allows(ap: u32, write: bool, priv_: bool) -> bool {
        match ap {
            0 | 4 | 7 => false,
            1 => priv_,
            2 => !write || priv_,
            3 => true,
            5 => !write && priv_,
            _ => !write, // 6: read-only both
        }
    }

    /// Check one byte. Returns false when access is denied.
    /// Fetch additionally requires XN clear (execute needs readability).
    fn byte_allowed(&self, addr: u32, write: bool, exec: bool, priv_: bool) -> bool {
        match self.highest_match(addr) {
            Some(i) => {
                let rasr = self.rasr[i];
                let ap = (rasr >> 24) & 7;
                if exec {
                    (rasr >> 28) & 1 == 0 && Self::ap_allows(ap, false, priv_)
                } else {
                    Self::ap_allows(ap, write, priv_)
                }
            }
            None => {
                // No region: privileged background iff PRIVDEFENA.
                // (Approximation: the real default map has per-address XN;
                // here background is priv-all/unpriv-none. Documented.)
                priv_ && self.ctrl & 0x4 != 0
            }
        }
    }

    /// Check range [addr, addr+size). Returns Some(true) for an execute
    /// violation, Some(false) for data, None when fully allowed. HFNMI
    /// bypass (active HardFault/NMI with HFNMIENA=0) allows everything.
    pub fn check_range(
        &self,
        addr: u32,
        size: u32,
        write: bool,
        exec: bool,
        priv_: bool,
        hfnmi: bool,
    ) -> Option<bool> {
        if crate::system::v8m_active() {
            // PMSAv8 (S2): per-byte `permits_v8`; the negative-priority
            // bypass keys off any active handler (rsemu priority<0),
            // read from the live IPSR atomic — the `hfnmi` parameter
            // (HF/NMI only, the v7 HFNMIENA gate) is not consulted here.
            let neg_prio = crate::system::current_ipsr() != 0;
            for i in 0..size {
                if !self.permits_v8(addr.wrapping_add(i), write, exec, priv_, neg_prio) {
                    return Some(exec);
                }
            }
            return None;
        }
        if hfnmi && self.ctrl & 0x2 == 0 {
            return None;
        }
        for i in 0..size {
            if !self.byte_allowed(addr.wrapping_add(i), write, exec, priv_) {
                return Some(exec);
            }
        }
        None
    }

    /// Data-denied address ranges for `priv_` (read OR write denied),
    /// as merged [start, end) u64 intervals covering the whole 4GB
    /// space. Elementary intervals are cut at every enabled region's
    /// edges (and SRD subregion edges) and probed with the exact
    /// `check_range` predicate the interpreter uses, so the result is
    /// the precise deny set for this privilege — the TB driver's
    /// segment subtraction consumes it (accesses into these ranges
    /// miss-exit to the interpreter, which raises precisely).
    /// PMSAv7 only; under the v8m latch the whole space reports denied
    /// (the TB gate keeps v8m+MPU-on blocked — see `tb_mode`).
    pub fn deny_ranges(&self, priv_: bool, hfnmi: bool) -> Vec<(u64, u64)> {
        if crate::system::v8m_active() {
            return vec![(0, 1u64 << 32)];
        }
        let mut cuts: Vec<u64> = vec![0, 1u64 << 32];
        for idx in 0..8 {
            let rasr = self.rasr[idx];
            if rasr & 1 == 0 {
                continue;
            }
            let sizef = ((rasr >> 1) & 0x1F) as u64;
            if sizef < 4 {
                continue;
            }
            let size = 1u64 << (sizef + 1);
            let base = (self.rbar[idx] & 0xFFFF_FFE0) as u64 & !(size - 1);
            let end = (base + size).min(1u64 << 32);
            cuts.push(base);
            cuts.push(end);
            if size >= 256 {
                let sub = size / 8;
                for k in 1..8u64 {
                    cuts.push(base + k * sub);
                }
            }
        }
        cuts.sort_unstable();
        cuts.dedup();
        let mut out: Vec<(u64, u64)> = Vec::new();
        for w in cuts.windows(2) {
            let (a, b) = (w[0], w[1]);
            if b <= a {
                continue;
            }
            let denied = self.check_range(a as u32, 1, false, false, priv_, hfnmi).is_some()
                || self.check_range(a as u32, 1, true, false, priv_, hfnmi).is_some();
            if denied {
                if let Some(last) = out.last_mut() {
                    if last.1 == a {
                        last.1 = b;
                        continue;
                    }
                }
                out.push((a, b));
            }
        }
        out
    }

    /// FNV-1a hash over the region-programming state (all 16 slots,
    /// both banks where present) for TB cache invalidation: any MPU
    /// reprogramming changes the hash, so cached translated entries
    /// built under a previous deny set are dropped by the driver.
    pub fn state_hash(&self) -> u32 {
        let mut h: u32 = 0x811C_9DC5;
        let mut mix = |v: u32| {
            h ^= v;
            h = h.wrapping_mul(0x0100_0193);
        };
        mix(self.ctrl);
        for i in 0..16 {
            mix(self.rbar[i]);
            mix(self.rasr[i]);
        }
        mix(self.bank_ctrl);
        for i in 0..16 {
            mix(self.bank_rbar[i]);
            mix(self.bank_rasr[i]);
        }
        h
    }
}

impl Peripheral for Mpu {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        let v8 = crate::system::v8m_active();
        let sau = v8 && (crate::system::secure_only_active() || crate::system::tz_active());
        // S4: the SAU, SFSR and SFAR are RAZ to Non-secure state.
        if crate::system::tz_active() && !crate::system::current_secure() && (0x40..=0x58).contains(&offset) {
            return 0;
        }
        if v8 && (0xC..=0x28).contains(&offset) {
            let (n, limit) = self.mpu_alias(offset - 0xC);
            return if limit { self.rasr[n] } else { self.rbar[n] };
        }
        match offset {
            // TYPE: v7 unified map (8 data + 8 instruction regions,
            // M4F); PMSAv8 DREGION=16<<8, IREGION=0 (M55-class;
            // rsemu's 8-region default diverges here for AE3).
            0x0 => if v8 { 16 << 8 } else { 0x0008_0800 },
            0x4 => self.ctrl,
            0x8 => self.rnr & self.region_mask(),
            0xC => self.rbar[self.region()],
            0x10 => self.rasr[self.region()],
            0x30 if v8 => self.mair[0],
            0x34 if v8 => self.mair[1],
            // SAU (SecureOnly tier only; absent tier reads zero).
            0x40 if sau => self.sau_ctrl,
            0x44 if sau => SAU_REGION_COUNT as u32,
            0x48 if sau => self.sau_rnr,
            0x4C if sau => self.sau_slot().map_or(0, |n| self.sau_rbar[n]),
            0x50 if sau => self.sau_slot().map_or(0, |n| self.sau_rlar[n]),
            // SFSR/SFAR (TrustZone tier only; 0 in every other tier — the
            // S3 pin asserts +0x54 == 0 under SecureOnly).
            0x54 if crate::system::tz_active() => self.sfsr,
            0x58 if crate::system::tz_active() => self.sfar,
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        let v8 = crate::system::v8m_active();
        let sau = v8 && (crate::system::secure_only_active() || crate::system::tz_active());
        // S4: SAU/SFSR/SFAR ignore Non-secure writes.
        if crate::system::tz_active() && !crate::system::current_secure() && (0x40..=0x58).contains(&offset) {
            return;
        }
        if v8 && (0xC..=0x28).contains(&offset) {
            let (n, limit) = self.mpu_alias(offset - 0xC);
            if limit {
                // RLAR.PXN (bit 4) is ARMv8.1-M; RES0 on v8.0-M.
                self.rasr[n] = value & !0x10;
            } else {
                self.rbar[n] = value;
            }
            return;
        }
        match offset {
            0x4 => {
                self.ctrl = value & 0x7;
                crate::system::set_mpu_enabled(value & 1 != 0);
            }
            0x8 => self.rnr = value & self.region_mask(),
            0xC => {
                let r = self.region();
                self.rbar[r] = value;
            }
            0x10 => {
                let r = self.region();
                self.rasr[r] = value;
            }
            0x30 if v8 => self.mair[0] = value,
            0x34 if v8 => self.mair[1] = value,
            // SAU storage (SecureOnly tier only; RES0 bits per rsemu).
            0x40 if sau => self.sau_ctrl = value & 3,
            0x44 if sau => {}
            0x48 if sau => {
                self.sau_rnr = value & ((SAU_REGION_COUNT.next_power_of_two() - 1) as u32) & 0xFF;
            }
            0x4C if sau => {
                if let Some(n) = self.sau_slot() {
                    self.sau_rbar[n] = value & !0x1F;
                }
            }
            0x50 if sau => {
                if let Some(n) = self.sau_slot() {
                    self.sau_rlar[n] = value & !0x1C;
                }
            }
            // SFSR is write-1-to-clear (per-bit); SFAR stores on write.
            0x54 if crate::system::tz_active() => {
                self.sfsr &= !value;
            }
            0x58 if crate::system::tz_active() => {
                self.sfar = value;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mpu_with(ctrl: u32, rbar0: u32, rasr0: u32) -> Mpu {
        let mut m = Mpu::default();
        m.ctrl = ctrl;
        m.rbar[0] = rbar0;
        m.rasr[0] = rasr0;
        m
    }

    // Flipper Zero region0 shape (RASR 0xF0027: ENABLE, SIZE=3,
    // reserved bit5=1, AP=0). SIZE is bits[4:1] only — the reserved
    // bit must not inflate the region into a phantom 1MB AP=0 deny
    // over [0,1MB) (that faulted every VTOR=0 vector fetch at
    // 0x38/0x3C with DACCVIOL). SIZE=3 <4 never matches here, so the
    // privileged background (PRIVDEFENA) allows the fetch.
    #[test]
    fn rasr_flipper_pattern_decodes_by_srd() {
        // Flipper's region0 RASR 0xF0027 under the CORRECT 5-bit SIZE:
        // SIZE=19 (1MB), SRD=0x00, AP=0 (the 0xF nibble is reserved
        // bits[19:16]). It covers [0,1MB) incl. 0x3C. (The earlier
        // 0xF-mask reading called this "SIZE=3 + reserved bit5";
        // CMSIS/HAL/SVD all define SIZE as [5:1]. If Flipper faults
        // on this decode, its programming sequence is the suspect —
        // re-probe before touching the mask again.)
        let m = mpu_with(0x5, 0x0, 0xF0027);
        assert!(m.region_covers(0, 0x3C), "1MB region covers 0x3C");
        assert!(m.region_covers(0, 0x80000), "SRD=0 covers 0x80000");
        assert!(!m.region_covers(0, 0x100000), "past 1MB end");
    }

    // ---- deny_ranges (TB-under-MPU segment subtraction) ----

    #[test]
    fn deny_ranges_background_law() {
        set_v8(false);
        // No regions: privileged + PRIVDEFENA -> nothing denied;
        // unprivileged -> whole space denied; PRIVDEFENA=0 denies
        // privileged background too.
        let m = mpu_with(0x5, 0, 0);
        assert_eq!(m.deny_ranges(true, false), Vec::<(u64, u64)>::new());
        assert_eq!(m.deny_ranges(false, false), vec![(0, 1u64 << 32)]);
        let m2 = mpu_with(0x1, 0, 0);
        assert_eq!(m2.deny_ranges(true, false), vec![(0, 1u64 << 32)]);
        // HFNMIENA=0 in HardFault: bypass denies nothing.
        assert_eq!(m.deny_ranges(false, true), Vec::<(u64, u64)>::new());
    }

    #[test]
    fn deny_ranges_region_ap_and_overlap() {
        set_v8(false);
        // Region0: 256KB SRAM @0x20000000 AP=011 (SIZE=17, EN).
        // Region1: 4KB @0x20001000 AP=000 (SIZE=11, EN), higher wins.
        let mut m = mpu_with(0x5, 0x2000_0000, 0x0300_0023);
        m.rbar[1] = 0x2000_1000;
        m.rasr[1] = 0x17;
        // Privileged + PRIVDEFENA: only the AP=0 window is denied.
        assert_eq!(
            m.deny_ranges(true, false),
            vec![(0x2000_1000, 0x2000_2000)]
        );
        // Unprivileged: background denied outside region0's RW window,
        // AP=0 window still denied, region0's remainder allowed.
        assert_eq!(
            m.deny_ranges(false, false),
            vec![
                (0, 0x2000_0000),
                (0x2000_1000, 0x2000_2000),
                (0x2004_0000, 1u64 << 32)
            ]
        );
        // State hash tracks reprogramming (TB cache invalidation).
        let h0 = m.state_hash();
        m.rasr[1] = 0x19;
        assert_ne!(m.state_hash(), h0);
    }

    #[test]
    fn deny_ranges_srd_hole_falls_to_background() {
        set_v8(false);
        // Region0: 256B @0x20000000 AP=011, SRD bit0 (first 32B off).
        let m = mpu_with(0x5, 0x2000_0000, 0x0300_010F);
        // Privileged: hole falls to the privileged background (allowed).
        assert_eq!(m.deny_ranges(true, false), Vec::<(u64, u64)>::new());
        // Unprivileged: hole denied with the background, the enabled
        // subregions [0x20000020, 0x20000100) allowed.
        assert_eq!(
            m.deny_ranges(false, false),
            vec![(0, 0x2000_0020), (0x2000_0100, 1u64 << 32)]
        );
    }

    // ---- PMSAv8 + SAU pins (S2/S3, transcribed from rsemu-cpu-arm
    // v8mtests, MIT Karpeles Lab 2026; 8-region adaptation) ----

    fn set_v8(v: bool) {
        crate::system::set_v8m_active(v);
        crate::system::set_secure_only_active(v);
    }

    // rsemu `the_pmsav8_registers_and_their_aliases`: RBAR/RLAR pairs,
    // A1-A3 reaching (RNR&!3)+n, RLAR.PXN (bit4) RES0-masked on write,
    // MAIR0/1 storage, TYPE = regions<<8.
    #[test]
    fn pmsav8_registers_aliases_and_mair() {
        set_v8(true);
        let mut m = Mpu::default();
        assert_eq!(m.read(&crate::system::test_dummy_system(), 0x0), 16 << 8, "TYPE DREGION=16 (M55-class)");
        let sys = crate::system::test_dummy_system();
        m.write(&sys, 0x8, 4); // RNR=4
        m.write(&sys, 0xC, 0x1000_0003); // RBAR -> region 4
        m.write(&sys, 0x10, 0x1000_0FF1); // RLAR (PXN bit4 RES0)
        m.write(&sys, 0x14, 0x2000_0000); // RBAR_A1 -> region 5
        m.write(&sys, 0x20, 0x3000_0FE1); // RLAR_A2 -> region 6
        m.write(&sys, 0x24, 0x4000_0000); // RBAR_A3 -> region 7
        m.write(&sys, 0x30, 0x0044_FF04); // MAIR0
        m.write(&sys, 0x34, 0x1122_3344); // MAIR1
        assert_eq!(m.rbar[4], 0x1000_0003);
        assert_eq!(m.rasr[4], 0x1000_0FE1, "RLAR bit4 (PXN) masked on write");
        assert_eq!(m.rbar[5], 0x2000_0000);
        assert_eq!(m.rasr[6], 0x3000_0FE1);
        assert_eq!(m.rbar[7], 0x4000_0000);
        assert_eq!(m.mair, [0x0044_FF04, 0x1122_3344]);
        assert_eq!(m.read(&sys, 0x14), 0x2000_0000, "RBAR_A1 reads region 5 at RNR=4");
        m.write(&sys, 0x8, 6);
        assert_eq!(m.read(&sys, 0x10), 0x3000_0FE1, "RLAR reads region RNR");
        assert_eq!(m.read(&sys, 0x1C), 0, "RBAR_A2 -> region 6 (unwritten)");
        assert_eq!(m.read(&sys, 0x34), 0x1122_3344);
        set_v8(false);
    }

    // AE3 (M55, 16 regions): firmware programs RNR=8..15 from its DMA
    // table; region 8 must NOT alias region 0 (the old 8-region model
    // overwrote region 0 and the resulting overlap denied the legit
    // openamp-window memset with DACCVIOL). Pin: regions 0 and 8 hold
    // distinct windows, both permit, no overlap deny.
    // AE3 HE boot: exact firmware region table (dumped live) — the
    // openamp-window memset store at 0x60000000 matches NO region and
    // must pass the PRIVDEFENA background for a privileged access
    // (this denied live with DACCVIOL; pin the contract).
    #[test]
    fn pmsav8_ae3_table_background_priv() {
        set_v8(true);
        crate::system::set_current_ipsr(0);
        let mut m = Mpu::default();
        m.ctrl = 7;
        let table: [(u32, u32); 7] = [
            (0x2000_0002, 0x23FF_FE5),
            (0x0800_0002, 0x0827_FFE5),
            (0x1A00_0003, 0x1AFF_FFE3),
            (0x8000_0006, 0x8057_FFE7),
            (0x8300_0003, 0x83FF_FE3),
            (0xA000_0006, 0xBFFF_FFE9),
            (0xC000_0006, 0xDFFF_FFE9),
        ];
        for (i, &(rb, rl)) in table.iter().enumerate() {
            m.rbar[i] = rb;
            m.rasr[i] = rl;
        }
        assert!(m.permits_v8(0x6000_0000, true, false, true, false),
            "privileged background write to 0x60000000 must permit (PRIVDEFENA)");
        assert!(!m.permits_v8(0x6000_0000, true, false, false, false),
            "unprivileged background write must deny");
        set_v8(false);
    }

    #[test]
    fn pmsav8_sixteen_regions_no_alias() {
        set_v8(true);
        crate::system::set_current_ipsr(0);
        let mut m = Mpu::default();
        let sys = crate::system::test_dummy_system();
        m.ctrl = 1; // ENABLE, no PRIVDEFENA (background denies)
        // Region 0: [0x20000000, 0x20000FFF] RW priv+unpriv (RBAR lo=010).
        m.write(&sys, 0x8, 0);
        m.write(&sys, 0xC, 0x2000_0002);
        m.write(&sys, 0x10, 0x2000_0FF1);
        // Region 8: [0x60000000, 0x600FFFFF] RW (the openamp window).
        m.write(&sys, 0x8, 8);
        assert_eq!(m.read(&sys, 0x8), 8, "RNR readback keeps bit3 under v8");
        m.write(&sys, 0xC, 0x6000_0002);
        m.write(&sys, 0x10, 0x600F_FFF9);
        assert_eq!(m.rbar[8], 0x6000_0002, "region 8 stored separately");
        assert_eq!(m.rbar[0], 0x2000_0002, "region 0 not clobbered by region 8");
        assert!(m.permits_v8(0x6000_0004, true, false, true, false),
            "openamp-window write permitted via region 8");
        assert!(m.permits_v8(0x2000_0100, true, false, true, false),
            "region 0 still permits");
        set_v8(false);
    }

    // rsemu `the_pmsav8_permission_matrix` through check_range (the
    // shared seam): AP 00/01/10/11, PRIVDEFENA background, overlap
    // deny, negative-priority (handler) bypass.
    #[test]
    fn pmsav8_permission_matrix() {
        set_v8(true);
        // Thread context: the v8 bypass keys off the live IPSR atomic,
        // which an earlier test in this process may have left set.
        crate::system::set_current_ipsr(0);
        let mut m = Mpu::default();
        m.rbar[0] = 0x1000; // AP 00: privileged read/write
        m.rasr[0] = 0x1FE0 | 1;
        m.ctrl = 0b001;
        let chk = |m: &Mpu, a: u32, w: bool, x: bool, p: bool| {
            m.check_range(a, 1, w, x, p, false).is_none()
        };
        assert!(chk(&m, 0x1000, true, false, true), "priv write in AP00");
        assert!(chk(&m, 0x1FFF, false, false, true), "priv read at limit");
        assert!(!chk(&m, 0x1000, false, false, false), "unpriv read AP00");
        assert!(!chk(&m, 0x2000, false, false, true), "background, no PRIVDEFENA");
        m.ctrl = 0b101;
        assert!(chk(&m, 0x2000, false, false, true), "PRIVDEFENA priv background");
        assert!(!chk(&m, 0x2000, false, false, false), "PRIVDEFENA unpriv background");
        m.rbar[0] = 0x1000 | (0b01 << 1); // AP 01: anyone RW
        assert!(chk(&m, 0x1000, true, false, false), "unpriv write AP01");
        m.rbar[0] = 0x1000 | (0b10 << 1); // AP 10: privileged RO
        assert!(chk(&m, 0x1000, false, false, true));
        assert!(!chk(&m, 0x1000, true, false, true));
        assert!(!chk(&m, 0x1000, false, false, false));
        m.rbar[0] = 0x1000 | (0b11 << 1) | 1; // AP 11 RO + XN
        assert!(chk(&m, 0x1000, false, false, false));
        assert!(!chk(&m, 0x1000, true, false, true));
        assert!(!chk(&m, 0x1000, false, true, true), "XN refuses fetch");
        // Overlap: fault whatever either region says.
        m.rbar[3] = 0x1800 | (0b01 << 1);
        m.rasr[3] = 0x27E0 | 1;
        assert!(!chk(&m, 0x1800, false, false, true), "overlap deny");
        assert!(chk(&m, 0x2000, false, false, false), "region 3 alone");
        // Handler (negative priority) bypass with HFNMIENA clear.
        crate::system::set_current_ipsr(15);
        assert!(m.check_range(0x1800, 1, false, false, true, false).is_none(),
            "handler bypass over overlapped region");
        crate::system::set_current_ipsr(0);
        set_v8(false);
    }

    // Fetch corners (rsemu mpu_permits_v8): default-map XN denies
    // fetches from the Peripheral/Device/System ranges even with the
    // MPU off; system space is execute-never under any region.
    #[test]
    fn pmsav8_fetch_corners() {
        set_v8(true);
        let mut m = Mpu::default();
        m.ctrl = 0; // MPU off
        assert!(m.check_range(0x0800_0000, 1, false, true, true, false).is_none(),
            "flash fetch allowed, MPU off");
        assert!(m.check_range(0x4000_0000, 1, false, true, true, false).is_some(),
            "peripheral-region fetch denied by default map");
        assert!(m.check_range(0x4000_0000, 1, false, false, true, false).is_none(),
            "peripheral-region data read allowed");
        assert!(m.check_range(0xA000_0000, 1, false, true, true, false).is_some(),
            "device-region fetch denied by default map");
        // A region covering system space still cannot make it executable.
        m.ctrl = 0b001;
        m.rbar[0] = 0xE000_0000 | (0b01 << 1);
        m.rasr[0] = 0xE000_0FE0 | 1;
        assert!(m.check_range(0xE000_0100, 1, false, true, true, false).is_some(),
            "system-space fetch denied under any region");
        assert!(m.check_range(0xE000_0100, 1, false, false, true, false).is_none(),
            "system-space data read allowed");
        set_v8(false);
    }

    // rsemu `the_sau_registers_are_storage_with_their_res0_bits`
    // (RP2350 numbers adapted; the SAU here is present iff the
    // SecureOnly tier latch is set): CTRL &3, RNR index bits, RBAR
    // [4:0] RES0, RLAR [4:2] RES0 keeping NSC+ENABLE, SFSR reads 0
    // (nothing is enforced in this tier).
    #[test]
    fn sau_registers_storage_and_res0() {
        set_v8(true);
        let sys = crate::system::test_dummy_system();
        let mut m = Mpu::default();
        assert_eq!(m.read(&sys, 0x44), 8, "SAU_TYPE.SREGION");
        m.write(&sys, 0x40, 1); // CTRL ENABLE
        m.write(&sys, 0x48, 7); // RNR=7
        m.write(&sys, 0x4C, 0x4787); // RBAR
        m.write(&sys, 0x50, 0x7FE1); // RLAR
        assert_eq!(m.read(&sys, 0x40), 1, "SAU_CTRL");
        assert_eq!(m.read(&sys, 0x48), 7, "SAU_RNR");
        assert_eq!(m.read(&sys, 0x4C), 0x4780, "RBAR[4:0] RES0");
        assert_eq!(m.read(&sys, 0x50), 0x7FE1, "SAU_RLAR");
        m.write(&sys, 0x48, 0xF2);
        assert_eq!(m.read(&sys, 0x48), 2, "RNR keeps indexing bits");
        m.write(&sys, 0x50, 0xFFFF_FFFF);
        assert_eq!(m.read(&sys, 0x50), 0xFFFF_FFE3, "RLAR[4:2] RES0");
        m.write(&sys, 0x4C, 0xFFFF_FFFF);
        assert_eq!(m.read(&sys, 0x4C), 0xFFFF_FFE0, "RBAR RES0 on write");
        m.write(&sys, 0x40, 0xFFFF_FFFF);
        assert_eq!(m.read(&sys, 0x40), 3, "CTRL keeps ENABLE|ALLNS");
        m.write(&sys, 0x48, 7);
        assert_eq!(m.read(&sys, 0x4C), 0x4780, "per-slot storage");
        assert_eq!(m.read(&sys, 0x54), 0, "SFSR reads 0: nothing enforced");
        // Tier off: SAU reads zero and ignores writes (absent tier).
        // Both tier latches off (a leaked tz_active from an earlier
        // pin in the battery would also keep the SAU present).
        crate::system::set_secure_only_active(false);
        crate::system::set_tz_active(false);
        assert_eq!(m.read(&sys, 0x44), 0, "TYPE 0 without SecureOnly");
        m.write(&sys, 0x40, 1);
        assert_eq!(m.read(&sys, 0x40), 0, "writes ignored without SecureOnly");
        set_v8(false);
    }

    // Legit sizes still decode exactly: SIZE=4 (32B) AP=0 at base 0
    // denies [0,32) even privileged, and must not reach 0x3C.
    #[test]
    fn rasr_size_field_is_five_bits() {
        // 0x29: SIZE=20 (2MB) under the 5-bit field — covers 0x3C.
        let big = mpu_with(0x5, 0x0, 0x29);
        assert!(big.region_covers(0, 0x3C), "SIZE=20 covers 0x3C");
        for rasr0 in [0x9u32] {
            let m = mpu_with(0x5, 0x0, rasr0);
            assert!(m.region_covers(0, 0x0), "rasr {rasr0:#x} covers base");
            assert!(m.region_covers(0, 0x1C), "rasr {rasr0:#x} covers 0x1C");
            assert!(!m.region_covers(0, 0x3C), "rasr {rasr0:#x} stops at 32B");
            assert_eq!(
                m.check_range(0x0C, 4, false, false, true, false),
                Some(false),
                "AP=0 denies privileged data read in-region (rasr {rasr0:#x})"
            );
            assert_eq!(
                m.check_range(0x3C, 4, false, false, true, false),
                None,
                "background allows 0x3C (rasr {rasr0:#x})"
            );
        }
    }
}
