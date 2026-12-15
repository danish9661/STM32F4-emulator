//! GPDMA/HPDMA/LPDMA (STM32U5/H5/N6 class DMA: GPDMA1/2 @U5/H5,
//! GPDMA + HPDMA @N6, LPDMA1 @U5). Register seats per the vendor SVDs
//! (identical layout on every map that carries the block): global
//! SECCFGR@0x00 PRIVCFGR@0x04 RCFGLOCKR@0x08 MISR@0x0C SMISR@0x10, then
//! per-channel pages at a 0x80 stride starting LBAR@+0x50 FCR@+0x5C
//! SR@+0x60 CR@+0x64 TR1@+0x90 TR2@+0x94 BR1@+0x98 SAR@+0x9C DAR@+0xA0
//! TR3@+0xA4(ch12+) BR2@+0xA8(ch12+) LLR@+0xCC. Per-channel SR resets
//! to 1 (IDLEF) on every SVD that carries the block.
//!
//! Execution (RM0456 ch.17; this lane lands §159's skeleton):
//! a CR EN 0->1 edge validates the channel programming (§17.4.16 user
//! setting errors latch USEF + pend USEIE, nothing staged) and stages
//! ONE job into the shared `pending_dma` queue as a `DmaTransfer`
//! (the dma.rs/bdma.rs/mdma.rs contract): SWREQ=1 -> MemCopy;
//! SWREQ=0 -> peripheral Read (DREQ=0, peri=SAR) or Write (DREQ=1,
//! peri=DAR) through the JS `wProcessDma` drain — hardware requests
//! stage at EN exactly like BDMA (no request fabric reaches GPDMA
//! channels: REQSEL is an internal mux with no model behind it), but
//! trigger-conditioned channels (TRIGPOL=01/10) park, as no trigger
//! fabric is modeled. Fixed-side addressing (SINC/DINC=0), the
//! SBX/DBX/DHX/DWX byte exchanges (§17.4.10 order: SBX pre-PAM,
//! DBX/DHX/DWX post-PAM), and ch12-15 2D/repeated blocks (BRC
//! repeats of BNDT bytes with per-burst SAO/DAO jumps after each
//! completed programmed burst — not after a shortened final burst
//! of a block — and per-block BRSAO/BRDAO jumps, §17.8.14-17) stage
//! as ONE descriptor job (`DmaTransfer` exch_mode word + the
//! indices 16..24 burst/block descriptor): both drains walk the
//! same segment list (`desc_segments` here, mirrored in
//! emulator.js), the latch settles SAR/DAR at the staged finals
//! and consumes BRC. A descriptor job's TCF latches once at job
//! end (the house TCEM simplification below). Completion rides
//! `mark_dma_completed` on the
//! per-instance global slots (GPDMA1/GPDMA 40.., GPDMA2 56..,
//! LPDMA1 72.., HPDMA 88..; system.rs DMA_SLOTS) with the SVD IRQ
//! seat per channel (mod.rs `configure` parses them; name defaults
//! are the U5/H5/N6 census tables). The SR-read latch (BDMA ISR-read
//! pattern) sets TCF|HTF, zeroes BNDT, advances SAR/DAR by the staged
//! byte counts when SINC/DINC, and clears EN (IDLEF=1). FCR is w1c on
//! the SR flag bits; MISR/SMISR compose live masked status.
//! Config registers (TR1/TR2/BR1/SAR/DAR/TR3/BR2/LLR/LBAR) are
//! read-only while EN=1 (RM0456 §17.8.10-18); CR RESET aborts to idle.
//!
//! Linked-list mode (LLR != 0): at block completion the latch queues
//! a descriptor fetch in the System (MDMA pattern): the memory owner
//! (`service_sync_dma`) reads up to 8 words at LBAR+LA and
//! `gpdma_apply_link_desc` consumes them in UT1,UT2,UB1,USA,UDA,UT3,
//! UB2,ULL order, restores BNDT when UB1=0 but some Uxx is set
//! (§17.8.12), then either stages the loaded block (run-to-completion,
//! LSM=0) or parks it loaded with EN cleared (link step, LSM=1 — the
//! guest re-enables). A null LLI0 (BNDT=0, UB1=1) skips straight to
//! the fetch. Fetch failures latch ULEF (+ULEIE pend). Known
//! simplifications: TCF|HTF latch per block regardless of TCEM
//! granularity (§17.8.11 TCEM=11 channel-level guests see per-block
//! TCF early); the link fetch read itself is unjudged (bus-master
//! `read_range` view, like MDMA's descriptor fetch — §178 store).
//!
//! Parked-forever (EN=1, nothing staged, no flag):
//! trigger-conditioned transfers (TRIGPOL=01/10) — no trigger
//! fabric exists in the model (TRIGSEL/TRIGM events have no
//! producer), documented in §17.4.12's absence; and peripheral
//! transfers whose PERIPHERAL side carries burst/block jumps
//! (SAO/BRSAO on a Read source, DAO/BRDAO on a Write destination):
//! the JS peripheral walk only advances contiguously (pinc), so
//! those park instead of silently mis-copying (memory-side jumps
//! are descriptor-expressed and execute). Double-word widths
//! (SDW/DDW=3) exist only on HPDMA with the AXI port (SAP/DAP=0);
//! on GPDMA/LPDMA they latch USEF like silicon.
//! Packing (TR1.PAM when SDW!=DDW) maps onto the MDMA pack modes:
//! PAM=1x -> 1 (pack/unpack), widening PAM=00 -> 2 (right zero-pad),
//! PAM=01 -> 3 (right sign-extend), narrowing PAM=00 -> 2 (right
//! truncate), PAM=01 -> 4 (left truncate) — RM0456 Table 141.
//!
//! DMA-master attribution (§182, rsemu plan() law RM0456 §17.4.14-15):
//! channel secure = TZEN && SECCFGR bit, privileged = PRIVCFGR bit,
//! split by TR1.SSEC(bit15)/DSEC(bit31) at stage time — the
//! `channel_master_attrs` helper below plus the TR1 split in
//! `stage()` snapshot the DmaTransfer security fields, judged by the
//! Rust memcopy drain / JS peripheral drain like every other engine.

use crate::system::{System, DmaTransfer, DmaDir, set_dma_intr_info};
use super::Peripheral;

// Per-channel page-relative offsets (page base = 0x50 + 0x80*n).
const CH_LBAR: u32 = 0x00;
const CH_FCR: u32 = 0x0C;
const CH_SR: u32 = 0x10;
const CH_CR: u32 = 0x14;
const CH_TR1: u32 = 0x40;
const CH_TR2: u32 = 0x44;
const CH_BR1: u32 = 0x48;
const CH_SAR: u32 = 0x4C;
const CH_DAR: u32 = 0x50;
const CH_TR3: u32 = 0x54;
const CH_BR2: u32 = 0x58;
const CH_LLR: u32 = 0x7C;
// CxSR flag bits (FCR w1c uses the same positions).
const SR_TCF: u32 = 1 << 8;
const SR_HTF: u32 = 1 << 9;
const SR_ULEF: u32 = 1 << 11;
const SR_USEF: u32 = 1 << 12;
const SR_FLAGS: u32 = 0x7F << 8;
// CxCR bits.
const CR_EN: u32 = 1 << 0;
const CR_RESET: u32 = 1 << 1;
const CR_LSM: u32 = 1 << 16;
// CxLLR update bits, in LLI word order.
const LLR_AXES: [(u32, u32); 8] = [
    (31, CH_TR1), (30, CH_TR2), (29, CH_BR1), (28, CH_SAR),
    (27, CH_DAR), (26, CH_TR3), (25, CH_BR2), (16, CH_LLR),
];

/// Largest span (16 channels, N6 GPDMA/HPDMA + U5 GPDMA1): last
/// register LLR@0x84C + 4. The store is sized for the widest map;
/// smaller instances (LPDMA1 5ch, GPDMA2-on-H5 derived) simply never
/// touch the tail.
const WORDS: usize = 0x850 / 4;

pub struct Gpdma {
    store: Vec<u32>,
    name: String,
    /// Global completion-slot base (system.rs DMA_SLOTS): GPDMA1/GPDMA
    /// 40, GPDMA2 56, LPDMA1 72, HPDMA 88. Unique per instance on
    /// every map that carries the block (U5: GPDMA1+LPDMA1; H5:
    /// GPDMA1+GPDMA2; N6: GPDMA+HPDMA), so the linked-list fetch queue
    /// can address the instance by slot base alone.
    slot_base: usize,
    /// Channel count from the SVD census (mod.rs configure; name
    /// defaults until then).
    nch: usize,
    /// Per-channel NVIC seats (SVD interrupt census via mod.rs).
    irq_seats: [i32; 16],
    inflight: [bool; 16],
    link_pending: [bool; 16],
    /// BNDT/BR1 as staged (SAR advance + UB1=0 restore source).
    staged_bytes: [u32; 16],
    staged_br1: [u32; 16],
    /// Destination byte count after PAM packing (DAR advance).
    staged_dst: [u32; 16],
    /// Burst/block descriptor job staged (fixed-side and/or 2D):
    /// the latch settles SAR/DAR from the finals below instead of
    /// the contiguous advance.
    staged_special: [bool; 16],
    staged_final_src: [u32; 16],
    staged_final_dst: [u32; 16],
}

fn default_seats(name: &str) -> [i32; 16] {
    let mut s = [-1i32; 16];
    let fill = |s: &mut [i32], base: i32, n: usize| {
        for i in 0..n { s[i] = base + i as i32; }
    };
    match name {
        // U5 GPDMA1: CH0-7 = 29..36, CH8-15 = 80..87 (stm32u575.svd).
        "GPDMA1" => { fill(&mut s, 29, 8); fill(&mut s[8..], 80, 8); }
        // N6 GPDMA: CH0-15 = 84..99 (stm32n657.svd).
        "GPDMA" => fill(&mut s, 84, 16),
        // H5 GPDMA2: CH0-7 = 90..97 (stm32h563.svd).
        "GPDMA2" => fill(&mut s, 90, 8),
        // N6 HPDMA: CH0-15 = 68..83.
        "HPDMA" => fill(&mut s, 68, 16),
        // U5 LPDMA1: CH0-3 = 114..117.
        "LPDMA1" => fill(&mut s, 114, 4),
        _ => {}
    }
    s
}

fn slot_base_of(name: &str) -> usize {
    match name {
        "GPDMA2" => 56,
        "LPDMA1" => 72,
        "HPDMA" => 88,
        _ => 40, // GPDMA / GPDMA1
    }
}

fn default_nch_of(name: &str) -> usize {
    match name {
        "LPDMA1" => 4,
        "GPDMA2" => 8,
        _ => 16,
    }
}

impl Gpdma {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        match name {
            "GPDMA" | "GPDMA1" | "GPDMA2" | "HPDMA" | "LPDMA1" => {
                let mut store = vec![0u32; WORDS];
                // Per-channel SR reset = 1 (IDLEF; SVD resetValues).
                let mut off = 0x60usize;
                while off < WORDS * 4 {
                    store[off / 4] = 1;
                    off += 0x80;
                }
                Some(Box::new(Self {
                    store,
                    name: name.to_string(),
                    slot_base: slot_base_of(name),
                    nch: default_nch_of(name),
                    irq_seats: default_seats(name),
                    inflight: [false; 16],
                    link_pending: [false; 16],
                    staged_bytes: [0; 16],
                    staged_br1: [0; 16],
                    staged_dst: [0; 16],
                    staged_special: [false; 16],
                    staged_final_src: [0; 16],
                    staged_final_dst: [0; 16],
                }))
            }
            _ => None,
        }
    }

    /// SVD-census configuration from mod.rs: per-channel IRQ seats
    /// (index = channel, -1 = none) and channel count (0 = keep the
    /// name default).
    pub(crate) fn configure(&mut self, seats: [i32; 16], nch: usize) {
        self.irq_seats = seats;
        if nch > 0 {
            self.nch = nch.min(16);
        }
    }

    pub(crate) fn slot_base(&self) -> usize { self.slot_base }

    fn slot(&self, n: usize) -> usize { self.slot_base + n }

    fn idx(n: usize, rel: u32) -> usize { (0x50 + 0x80 * n as u32 + rel) as usize / 4 }

    fn get(&self, n: usize, rel: u32) -> u32 {
        self.store.get(Self::idx(n, rel)).copied().unwrap_or(0)
    }

    fn set(&mut self, n: usize, rel: u32, v: u32) {
        if let Some(s) = self.store.get_mut(Self::idx(n, rel)) {
            *s = v;
        }
    }

    fn en(&self, n: usize) -> bool { self.get(n, CH_CR) & CR_EN != 0 }

    fn pend_irq(&self, sys: &System, n: usize) {
        let irq = self.irq_seats[n];
        if irq >= 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(irq);
        }
    }

    /// Linked-list data-structure address: LBAR[31:16]<<16 | LLR.LA.
    fn link_addr(&self, n: usize) -> u32 {
        (self.get(n, CH_LBAR) & 0xFFFF_0000) | (self.get(n, CH_LLR) & 0x0000_FFFC)
    }

    fn queue_link_fetch(&mut self, sys: &System, n: usize) {
        if self.link_pending[n] {
            return;
        }
        self.link_pending[n] = true;
        let addr = self.link_addr(n);
        sys.queue_gpdma_link_fetch(self.slot_base, n, addr);
    }

    /// (SECCFGR, PRIVCFGR, RCFGLOCKR) words for the GTZC judge.
    pub(crate) fn sec_priv_lock(&self) -> (u32, u32, u32) {
        (self.store[0], self.store[1], self.store[2])
    }

    /// Channel master attrs for the future transfer execution
    /// (rsemu plan() law): (channel_secure, privileged) — secure is
    /// TZEN-gated, privileged reports the PRIVCFGR bit regardless.
    /// The TR1.SSEC/DSEC split applies on top at plan time.
    pub(crate) fn channel_master_attrs(&self, n: usize) -> (bool, bool) {
        let bit = 1u32 << n.min(31);
        (crate::system::gtzc_tzen() && self.store[0] & bit != 0,
         self.store[1] & bit != 0)
    }

    /// Enabled-channel mask (CxCR.EN bit0 per channel) for the
    /// SECCFGR/PRIVCFGR write gates (rsemu write_register).
    fn enabled_mask(&self) -> u32 {
        let mut m = 0u32;
        for n in 0..16 {
            let cr = (0x64 + 0x80 * n) as usize / 4;
            if self.store.get(cr).copied().unwrap_or(0) & 1 != 0 {
                m |= 1 << n;
            }
        }
        m
    }

    /// Channel page index for a byte offset (None below the first
    /// channel page at +0x50 or past the store).
    fn channel_of(off: u32) -> Option<usize> {
        if off < 0x50 { return None; }
        let n = ((off - 0x50) / 0x80) as usize;
        if n >= 16 { None } else { Some(n) }
    }

    /// §17.4.14-15 may_touch: a channel's registers follow its
    /// SECCFGR/PRIVCFGR state (reads zero / writes ignored outside).
    fn may_touch(&self, n: usize) -> bool {
        let secure = crate::system::current_secure();
        let priv_ = crate::system::current_privileged()
            && !crate::system::mpu_force_unpriv();
        let bit = 1u32 << n;
        (self.store[0] & bit == 0 || secure || !crate::system::gtzc_tzen())
            && (self.store[1] & bit == 0 || priv_)
    }

    /// PAM packing decode (RM0456 Table 141 -> MDMA pack modes; see
    /// the module doc). 0 = raw copy.
    fn pack_mode_of(tr1: u32, srcw: u32, dstw: u32) -> u8 {
        if srcw == dstw {
            return 0;
        }
        let pam = (tr1 >> 11) & 3;
        if pam >= 2 {
            1 // pack/unpack
        } else if dstw > srcw {
            if pam == 1 { 3 } else { 2 } // sign-extend / zero-pad
        } else if pam == 1 {
            4 // left truncate
        } else {
            2 // right truncate
        }
    }

    /// Burst/block segment walk shared by the drains (RM0456
    /// §17.8.14-17): (address, len) per programmed burst in stream
    /// order. Inside a burst the address advances per byte iff
    /// `inc` (SINC/DINC contiguous), else it stays fixed; after each
    /// completed burst the signed `burst_off` (SAO/DAO with
    /// SDEC/DDEC sign) is added — except after a shortened final
    /// burst of a block (len < burst: the programmed burst did not
    /// complete, §17.8.14 note); after each block the signed
    /// `block_off` (BRSAO/BRDAO with BRSDEC/BRDDEC) is added.
    /// `total` is the full stream length (all blocks).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn desc_segments(base: u32, total: u32, burst: u32, block: u32,
                                nblocks: u32, inc: bool, burst_off: i32,
                                block_off: i32) -> Vec<(u32, u32)> {
        let mut segs = Vec::new();
        if burst == 0 || block == 0 || nblocks == 0 || total == 0 {
            return segs;
        }
        let mut addr = base as i64;
        let mut remaining = total as i64;
        for _ in 0..nblocks {
            if remaining <= 0 { break; }
            let mut in_block = (block as i64).min(remaining);
            while in_block > 0 {
                let len = in_block.min(burst as i64);
                segs.push((addr as u32, len as u32));
                addr += if inc { len } else { 0 };
                if len == burst as i64 { addr += burst_off as i64; }
                in_block -= len;
                remaining -= len;
            }
            addr += block_off as i64;
        }
        segs
    }

    /// Final SAR/DAR after a descriptor job (the address of the
    /// would-be next burst, incl. the trailing burst/block jumps
    /// of the last block — §17.8.14/15 update law).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn desc_final_addr(base: u32, burst: u32, block: u32,
                                  nblocks: u32, inc: bool, burst_off: i32,
                                  block_off: i32) -> u32 {
        if burst == 0 || block == 0 || nblocks == 0 {
            return base;
        }
        let (burst, block, nblocks) = (burst as i64, block as i64, nblocks as i64);
        let nb = (block + burst - 1) / burst;
        let last = block - (nb - 1) * burst;
        let cont = |len: i64| if inc { len } else { 0 };
        let block_adv = (nb - 1) * (cont(burst) + burst_off as i64)
            + cont(last)
            + if last == burst { burst_off as i64 } else { 0 }
            + block_off as i64;
        (base as i64 + nblocks * block_adv) as u32
    }

    fn usef(&mut self, sys: &System, n: usize) {
        let sr = Self::idx(n, CH_SR);
        self.store[sr] |= SR_USEF;
        let cr = Self::idx(n, CH_CR);
        self.store[cr] &= !CR_EN;
        self.inflight[n] = false;
        self.link_pending[n] = false;
        self.staged_special[n] = false;
        if self.get(n, CH_CR) & (1 << 12) != 0 {
            self.pend_irq(sys, n);
        }
    }

    /// EN-edge stage (module doc has the contract). `stage` also runs
    /// from the linked-list apply with EN already set.
    fn stage(&mut self, sys: &System, n: usize) {
        if n >= self.nch {
            return;
        }
        let slot = self.slot(n);
        let _ = sys.dma_check_completion(slot); // stale atom from a prior block
        let sr = Self::idx(n, CH_SR);
        self.store[sr] &= !(SR_TCF | SR_HTF);
        let tr1 = self.get(n, CH_TR1);
        let tr2 = self.get(n, CH_TR2);
        let br1 = self.get(n, CH_BR1);
        let sar = self.get(n, CH_SAR);
        let dar = self.get(n, CH_DAR);
        let llr = self.get(n, CH_LLR);
        let sdw = tr1 & 3;
        let ddw = (tr1 >> 16) & 3;
        // Double-word widths exist only on HPDMA with the AXI port
        // allocated (SAP=DAP=0; N657 HPDMA SVD enum) — everywhere
        // else SDW/DDW=3 is the §17.4.16 error (RM0456 TR1).
        let sdw_bad = sdw == 3 && !(self.name == "HPDMA" && tr1 & (1 << 14) == 0);
        let ddw_bad = ddw == 3 && !(self.name == "HPDMA" && tr1 & (1 << 30) == 0);
        let srcw = if sdw == 3 { 8 } else { 1u32 << sdw };
        let dstw = if ddw == 3 { 8 } else { 1u32 << ddw };
        let bndt = br1 & 0xFFFF;
        let ub1 = llr & (1 << 29) != 0;
        let pack_mode = Self::pack_mode_of(tr1, srcw, dstw);
        // 2D/repeated-block fields exist only on ch12-15
        // (TR3/BR2/BRC/SDEC..BRDDEC; §17.8.12-17 — on ch0-11 those
        // BR1 bits are reserved and ignored).
        let two_d = n >= 12;
        let brc = if two_d { (br1 >> 16) & 0x7FF } else { 0 };
        let tr3 = if two_d { self.get(n, CH_TR3) } else { 0 };
        let br2 = if two_d { self.get(n, CH_BR2) } else { 0 };
        let sao_raw = tr3 & 0x1FFF;
        let dao_raw = (tr3 >> 16) & 0x1FFF;
        let brsao_raw = br2 & 0xFFFF;
        let brdao_raw = (br2 >> 16) & 0xFFFF;
        let signed = |raw: u32, dec: bool| if dec { -(raw as i32) } else { raw as i32 };
        let sao = signed(sao_raw, two_d && br1 & (1 << 28) != 0); // SDEC
        let dao = signed(dao_raw, two_d && br1 & (1 << 29) != 0); // DDEC
        let brsao = signed(brsao_raw, two_d && br1 & (1 << 30) != 0); // BRSDEC
        let brdao = signed(brdao_raw, two_d && br1 & (1 << 31) != 0); // BRDDEC
        // §17.4.16 user-setting-error subset (module doc).
        let bad = sdw_bad || ddw_bad
            || (bndt == 0 && !ub1)
            || (bndt != 0 && bndt % srcw != 0)
            || (bndt != 0 && pack_mode == 1 && bndt % dstw != 0)
            || (bndt != 0 && sar % srcw != 0)
            || (bndt != 0 && dar % dstw != 0)
            || (bndt != 0 && two_d
                && (sao_raw % srcw != 0 || dao_raw % dstw != 0
                    || brsao_raw % srcw != 0 || brdao_raw % dstw != 0));
        if bad {
            self.usef(sys, n);
            return;
        }
        // Null LLI0 with a link update: no data, load LLI1.
        if bndt == 0 {
            self.queue_link_fetch(sys, n);
            return;
        }
        // Trigger-conditioned transfers park (EN stays, nothing
        // staged — module doc): no trigger fabric is modeled.
        let trigpol = (tr2 >> 24) & 3;
        if trigpol == 1 || trigpol == 2 {
            return;
        }
        // Exchange flags (SBX/DBX/DHX everywhere; DWX bit28 is
        // HPDMA-only — reserved on GPDMA/LPDMA TR1).
        let mut exch_mode = 0u8;
        if tr1 & (1 << 13) != 0 { exch_mode |= 1; }
        if tr1 & (1 << 26) != 0 { exch_mode |= 2; }
        if tr1 & (1 << 27) != 0 { exch_mode |= 4; }
        if self.name == "HPDMA" && tr1 & (1 << 28) != 0 { exch_mode |= 8; }
        let sinc = tr1 & (1 << 3) != 0;
        let dinc = tr1 & (1 << 19) != 0;
        let swreq = tr2 & (1 << 9) != 0;
        let dreq = tr2 & (1 << 10) != 0;
        let two_d_active = two_d
            && (brc > 0 || sao_raw != 0 || dao_raw != 0
                || brsao_raw != 0 || brdao_raw != 0);
        if !swreq && two_d_active {
            // The JS peripheral drain walks the peripheral side
            // contiguously (pinc only): burst/block jumps on that
            // side would silently mis-copy, so they park (EN=1).
            // Jumps on the memory side are descriptor-expressed.
            if !dreq && (sao_raw != 0 || brsao_raw != 0) {
                return; // Read: source is the peripheral port
            }
            if dreq && (dao_raw != 0 || brdao_raw != 0) {
                return; // Write: destination is the peripheral port
            }
        }
        // Fixed-side shapes the legacy contiguous walk cannot
        // express: SWREQ with a fixed memory side, and peripheral
        // transfers whose MEMORY side is fixed (the JS drain's
        // bulk mem_read/mem_write always advances).
        let mem_fixed = if swreq { !sinc || !dinc } else if dreq { !sinc } else { !dinc };
        let special = two_d_active || mem_fixed;
        let nblocks = if two_d { brc + 1 } else { 1 };
        let total_src = if special { bndt * nblocks } else { bndt };
        let (direction, peripheral, peri_addr, pinc, p_size) = if swreq {
            (DmaDir::MemCopy, false, sar, true, srcw as usize)
        } else if dreq {
            (DmaDir::Write, true, dar, dinc, dstw as usize)
        } else {
            (DmaDir::Read, true, sar, sinc, srcw as usize)
        };
        // Master security snapshot (§182 plan law).
        let (chan_sec, privileged) = self.channel_master_attrs(n);
        let src_secure = chan_sec && tr1 & (1 << 15) != 0; // SSEC
        let dst_secure = chan_sec && tr1 & (1 << 31) != 0; // DSEC
        let dst_bytes = crate::peripherals::mdma::pack_dst_len(
            total_src as usize, srcw as usize, dstw as usize, pack_mode) as u32;
        self.staged_bytes[n] = bndt;
        self.staged_br1[n] = br1;
        self.staged_dst[n] = dst_bytes;
        // Burst/block addressing descriptor (active iff special):
        // programmed burst sizes from SBL_1/DBL_1 (dest burst in
        // post-pack stream bytes), signed SAO/DAO/BRSAO/BRDAO.
        let (src_burst, dst_burst, desc_sao, desc_dao, desc_brsao,
             desc_brdao, block_src, desc_nblocks) = if special {
            let sb = (((tr1 >> 4) & 0x3F) + 1) * srcw;
            let db = (((tr1 >> 20) & 0x3F) + 1) * dstw;
            self.staged_final_src[n] = Self::desc_final_addr(
                sar, sb, bndt, nblocks, sinc, sao, brsao);
            self.staged_final_dst[n] = Self::desc_final_addr(
                dar, db,
                crate::peripherals::mdma::pack_dst_len(
                    bndt as usize, srcw as usize, dstw as usize, pack_mode) as u32,
                nblocks, dinc, dao, brdao);
            (sb, db, sao, dao, brsao, brdao, bndt, nblocks)
        } else {
            (0, 0, 0, 0, 0, 0, 0, 0)
        };
        self.staged_special[n] = special;
        self.inflight[n] = true;
        sys.queue_dma_transfer(DmaTransfer {
            direction,
            stream_idx: slot,
            dma_name: self.name.clone(),
            src: sar,
            dst: dar,
            size: total_src as usize,
            peri_addr,
            peripheral,
            pinc,
            p_size,
            d_size: if pack_mode > 0 { dstw as usize } else { 0 },
            pack_mode,
            exch_mode,
            src_burst, dst_burst,
            sao: desc_sao, dao: desc_dao,
            brsao: desc_brsao, brdao: desc_brdao,
            block_src, nblocks: desc_nblocks,
            sinc, dinc,
            src_stride: 0, dst_stride: 0, strided_flags: 0, endian_mask: 0, endian_width: 0,
            src_secure, dst_secure, privileged,
        });
        let cr = self.get(n, CH_CR);
        let flags = ((cr >> 8) & 1) as u8
            | (((cr >> 9) & 1) as u8) << 1
            | ((((cr >> 10) & 0x1F) != 0) as u8) << 2;
        set_dma_intr_info(slot, self.irq_seats[n], flags);
    }

    /// SR-read completion latch (BDMA pattern): consume the atom, set
    /// TCF|HTF, settle BNDT/SAR/DAR/EN — or queue the linked-list
    /// fetch when LLR != 0 (EN stays set through the link transfer).
    fn latch(&mut self, sys: &System, n: usize) {
        if n >= 16 || !self.inflight[n] {
            return;
        }
        if !sys.dma_check_completion(self.slot(n)) {
            return;
        }
        self.inflight[n] = false;
        let sr = Self::idx(n, CH_SR);
        self.store[sr] |= SR_TCF | SR_HTF;
        let tr1 = self.get(n, CH_TR1);
        if self.staged_special[n] {
            // Descriptor job: SAR/DAR settle at the staged finals
            // (burst/block jump law, stage-time computed).
            self.set(n, CH_SAR, self.staged_final_src[n]);
            self.set(n, CH_DAR, self.staged_final_dst[n]);
            self.staged_special[n] = false;
        } else {
            let sar = self.get(n, CH_SAR).wrapping_add(
                if tr1 & (1 << 3) != 0 { self.staged_bytes[n] } else { 0 });
            self.set(n, CH_SAR, sar);
            let dar = self.get(n, CH_DAR).wrapping_add(
                if tr1 & (1 << 19) != 0 { self.staged_dst[n] } else { 0 });
            self.set(n, CH_DAR, dar);
        }
        let br1 = self.get(n, CH_BR1);
        // BNDT = 0 at block end; a repeated-block job also consumes
        // BRC (§17.8.12: kept zero following the last data transfer
        // when LLR=0; the UB1=0 restore path re-loads staged BR1).
        let clear = if n >= 12 { 0xFFFF | (0x7FF << 16) } else { 0xFFFF };
        self.set(n, CH_BR1, br1 & !clear);
        if self.get(n, CH_LLR) != 0 {
            self.queue_link_fetch(sys, n);
        } else {
            let cr = Self::idx(n, CH_CR);
            self.store[cr] &= !CR_EN;
        }
    }

    /// SR compose: latched flags + IDLEF (idle = disabled, not in
    /// flight, no link fetch pending).
    fn sr_read(&self, n: usize) -> u32 {
        let flags = self.get(n, CH_SR) & SR_FLAGS;
        let idle = !self.en(n) && !self.inflight[n] && !self.link_pending[n];
        flags | (idle as u32)
    }

    /// CR write: RESET aborts; EN=0 writes are ignored (silicon);
    /// PRIO/LAP/LSM freeze while EN=1; the EN 0->1 edge stages.
    fn write_cr(&mut self, sys: &System, n: usize, value: u32) {
        let old_en = self.en(n);
        if value & CR_RESET != 0 {
            self.set(n, CH_CR, value & !(CR_RESET | CR_EN | (1 << 2)));
            self.inflight[n] = false;
            self.link_pending[n] = false;
            self.staged_special[n] = false;
            return;
        }
        let mut v = value & !CR_RESET;
        if old_en {
            // PRIO[23:22]/LAP(17)/LSM(16) are read-only while EN=1.
            v = (v & !0x00C3_0000) | (self.get(n, CH_CR) & 0x00C3_0000);
        }
        v = (v & !CR_EN) | if value & CR_EN != 0 { CR_EN } else if old_en { CR_EN } else { 0 };
        self.set(n, CH_CR, v);
        if !old_en && v & CR_EN != 0 {
            self.stage(sys, n);
        }
    }

    /// Apply a fetched linked-list descriptor (§17.4.5): words are
    /// consumed in UT1,UT2,UB1,USA,UDA,UT3,UB2,ULL order for the
    /// update bits set in the finishing LLI's LLR. UB1=0 with some
    /// other update restores BNDT (§17.8.12). LSM=1 stops after the
    /// load (EN cleared; the loaded LLI executes on re-enable);
    /// LSM=0 stages the loaded block immediately.
    fn apply_link(&mut self, sys: &System, n: usize, w: &[u32; 8]) {
        if n >= 16 {
            return;
        }

        let llr_old = self.get(n, CH_LLR);
        self.link_pending[n] = false;
        let mut i = 0usize;
        let mut any = false;
        for (bit, rel) in LLR_AXES {
            if llr_old & (1 << bit) != 0 {
                any = true;
                self.set(n, rel, w[i]);
                i += 1;
            }
        }
        if any && llr_old & (1 << 29) == 0 {
            let cur = self.get(n, CH_BR1);
            let rest = self.staged_br1[n];
            let restored = if n >= 12 {
                rest
            } else {
                (cur & !0xFFFF) | (rest & 0xFFFF)
            };
            self.set(n, CH_BR1, restored);
        }
        if self.get(n, CH_CR) & CR_LSM != 0 {
            let cr = Self::idx(n, CH_CR);
            self.store[cr] &= !CR_EN;
            return;
        }
        if self.en(n) {
            self.stage(sys, n);
        }
    }

    /// Descriptor fetch read failed: ULEF + EN clear (+ULEIE pend).
    fn link_fetch_failed(&mut self, sys: &System, n: usize) {
        if n >= 16 {
            return;
        }
        self.link_pending[n] = false;
        self.inflight[n] = false;
        let sr = Self::idx(n, CH_SR);
        self.store[sr] |= SR_ULEF;
        let cr = Self::idx(n, CH_CR);
        self.store[cr] &= !CR_EN;
        if self.get(n, CH_CR) & (1 << 11) != 0 {
            self.pend_irq(sys, n);
        }
    }
}

/// Apply a fetched linked-list descriptor to channel `ch` of the
/// GPDMA-class instance with completion-slot base `slot_base` (the
/// System drain's callback; slot-scan like the MDMA apply).
pub fn gpdma_apply_link_desc(sys: &System, slot_base: usize, ch: usize, w: &[u32; 8]) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(g) = b.as_any_mut().downcast_mut::<Gpdma>() {
            if g.slot_base == slot_base {
                g.apply_link(sys, ch, w);
                return;
            }
        }
    }
}

/// Latch the link-transfer error for channel `ch` (§17.4.16).
pub fn gpdma_link_fetch_failed(sys: &System, slot_base: usize, ch: usize) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(g) = b.as_any_mut().downcast_mut::<Gpdma>() {
            if g.slot_base == slot_base {
                g.link_fetch_failed(sys, ch);
                return;
            }
        }
    }
}

impl Peripheral for Gpdma {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        if offset % 4 != 0 { return 0; }
        // MISR/SMISR: live masked interrupt status (latch all first,
        // BDMA ISR-read pattern). MISR = NS channels, SMISR = secure.
        if offset == 0x0C || offset == 0x10 {
            for n in 0..16 {
                self.latch(sys, n);
            }
            let mut v = 0u32;
            for n in 0..16 {
                let flags = self.get(n, CH_SR) & SR_FLAGS;
                let ie = (self.get(n, CH_CR) >> 8) & 0x7F;
                if flags & (ie << 8) == 0 {
                    continue;
                }
                let (sec, _) = self.channel_master_attrs(n);
                if (offset == 0x10) == sec {
                    v |= 1 << n;
                }
            }
            return v;
        }
        if let Some(n) = Self::channel_of(offset) {
            if !self.may_touch(n) { return 0; }
            let rel = (offset - 0x50) % 0x80;
            if rel == CH_SR {
                self.latch(sys, n);
                return self.sr_read(n);
            }
            if rel == CH_FCR {
                return 0; // write-only flag clear
            }
        }
        self.store.get((offset / 4) as usize).copied().unwrap_or(0)
    }
    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if offset % 4 != 0 { return; }
        // MISR/SMISR are status: writes ignored (per-channel SR is
        // handled in the channel match below).
        if offset == 0x0C || offset == 0x10 { return; }
        let secure = crate::system::current_secure() && crate::system::gtzc_tzen();
        let secure_raw = crate::system::current_secure();
        let priv_ = crate::system::current_privileged()
            && !crate::system::mpu_force_unpriv();
        match offset {
            // SECCFGR: Secure+privileged writes; locked/enabled kept.
            0x00 if secure && priv_ => {
                let writable = 0xFFFF & !self.store[2] & !self.enabled_mask();
                self.store[0] = (self.store[0] & !writable) | (value & writable);
                return;
            }
            0x00 => { if crate::system::gtzc_tzen() { return; } }
            // PRIVCFGR: privileged writes; a Secure channel's bit by
            // Secure ones only; locked/enabled kept.
            0x04 if priv_ => {
                let mut writable = 0xFFFF & !self.store[2] & !self.enabled_mask();
                if !secure_raw { writable &= !self.store[0]; }
                self.store[1] = (self.store[1] & !writable) | (value & writable);
                return;
            }
            0x04 => { if crate::system::gtzc_tzen() { return; } }
            // RCFGLOCKR: set-only, Secure+privileged.
            0x08 if secure && priv_ => {
                self.store[2] |= value & 0xFFFF;
                return;
            }
            0x08 => { if crate::system::gtzc_tzen() { return; } }
            _ => {}
        }
        if let Some(n) = Self::channel_of(offset) {
            if !self.may_touch(n) { return; }
            let rel = (offset - 0x50) % 0x80;
            match rel {
                CH_SR => return,
                CH_FCR => {
                    let sr = Self::idx(n, CH_SR);
                    self.store[sr] &= !(value & SR_FLAGS);
                    return;
                }
                CH_CR => {
                    self.write_cr(sys, n, value);
                    return;
                }
                _ => {}
            }
            // Config registers are read-only while EN=1 (§17.8.10-18).
            if self.en(n) && matches!(rel, CH_LBAR | CH_TR1 | CH_TR2 | CH_BR1
                | CH_SAR | CH_DAR | CH_TR3 | CH_BR2 | CH_LLR) {
                return;
            }
        }
        if let Some(slot) = self.store.get_mut((offset / 4) as usize) {
            *slot = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    #[test]
    fn gpdma_store_and_status_resets() {
        let sys = test_dummy_system();
        let mut boxed = Gpdma::new("GPDMA1").unwrap();
        let g = boxed.as_any_mut().downcast_mut::<Gpdma>().unwrap();
        assert_eq!(g.read(&sys, 0x60), 1, "C0SR reset 1 (SVD)");
        assert_eq!(g.read(&sys, 0xE0), 1, "C1SR reset 1 (SVD)");
        assert_eq!(g.read(&sys, 0x00), 0, "SECCFGR reset 0");
        g.write(&sys, 0x64, 1 << 8); // C0CR TCIE store (EN=0: no stage)
        g.write(&sys, 0x9C, 0x2000_0000); // C0SAR
        g.write(&sys, 0x60, 0xFFFF_FFFF); // SR is status: ignored
        assert_eq!(g.read(&sys, 0x64), 1 << 8, "C0CR store");
        assert_eq!(g.read(&sys, 0x9C), 0x2000_0000, "C0SAR store");
        assert_eq!(g.read(&sys, 0x60), 1, "C0SR write ignored (status)");
        assert!(Gpdma::new("GPDMA_S").is_none(), "secure alias stays mirror-served");
        assert!(Gpdma::new("DMA1").is_none(), "F4 DMA keeps its own model");
    }

    // Channel security inside the model itself (RM0456 §17.4.14-15,
    // rsemu-transcribed): SECCFGR takes Secure+privileged writes
    // (locked/enabled bits kept), PRIVCFGR privileged writes (Secure
    // bits Secure-only), RCFGLOCKR Secure+privileged set-only; a
    // channel's registers follow may_touch. The mem-path GTZC judge
    // raises GPDMA1F on the same NS-to-secure-channel accesses
    // (gtzc.rs pins); this pin covers the direct dispatch path.
    #[test]
    fn gpdma_seccfgr_gates_and_channel_may_touch() {
        let sys = test_dummy_system();
        crate::system::set_gtzc_tzen(true);
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        let mut boxed = Gpdma::new("GPDMA1").unwrap();
        let g = boxed.as_any_mut().downcast_mut::<Gpdma>().unwrap();
        g.write(&sys, 0x64, 0x0000_ABC0); // C0CR plant (EN=0: SECCFGR bit0 stays writable)
        g.write(&sys, 0x00, 0x1); // SECCFGR ch0 secure
        assert_eq!(g.read(&sys, 0x00), 0x1, "S+P SECCFGR write lands");
        crate::system::set_current_secure(false); // NS+priv
        g.write(&sys, 0x00, 0x0);
        assert_eq!(g.read(&sys, 0x00), 0x1, "NS SECCFGR write ignored");
        assert_eq!(g.read(&sys, 0x64), 0, "NS read of secure channel RAZ");
        g.write(&sys, 0x64, 0xFFFF);
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(false, false); // S unpriv
        assert_eq!(g.read(&sys, 0x64), 0xABC0, "ignored NS write did not land");
        g.write(&sys, 0x00, 0x0);
        assert_eq!(g.read(&sys, 0x00), 0x1, "S-unpriv SECCFGR write ignored");
        crate::system::set_cpu_context(true, false); // S+P, lock ch0
        g.write(&sys, 0x08, 0x1);
        g.write(&sys, 0x00, 0x0);
        assert_eq!(g.read(&sys, 0x00), 0x1, "RCFGLOCKR locks SECCFGR bit0");
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
    }

    // Master-attrs snapshot for the (future) transfer execution:
    // rsemu plan() law — channel secure = TZEN && SECCFGR bit, the
    // source/destination split comes from TR1.SSEC/DSEC at plan time,
    // privileged = PRIVCFGR bit. GPDMA executes no transfers today
    // (register-store skeleton), so this helper is the landing shape.
    #[test]
    fn gpdma_channel_master_attrs() {
        let sys = test_dummy_system();
        crate::system::set_gtzc_tzen(true);
        let mut boxed = Gpdma::new("GPDMA1").unwrap();
        let g = boxed.as_any_mut().downcast_mut::<Gpdma>().unwrap();
        assert_eq!(g.channel_master_attrs(0), (false, false), "reset NS/NPRIV");
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        g.write(&sys, 0x00, 0x3); // SECCFGR ch0+ch1 secure
        g.write(&sys, 0x04, 0x1); // PRIVCFGR ch0 privileged
        assert_eq!(g.channel_master_attrs(0), (true, true));
        assert_eq!(g.channel_master_attrs(1), (true, false));
        assert_eq!(g.channel_master_attrs(2), (false, false));
        crate::system::set_gtzc_tzen(false);
        assert_eq!(g.channel_master_attrs(0), (false, true),
            "TZEN=0: channel reads NS, privilege bit still reports");
        crate::system::set_gtzc_tzen(true);
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
    }

    // --- Execution pins (fail-pre: the skeleton staged nothing) ---

    fn ch_off(ch: u32, rel: u32) -> u32 { 0x50 + 0x80 * ch + rel }
    const R_LBAR: u32 = 0x00;
    const R_FCR: u32 = 0x0C;
    const R_SR: u32 = 0x10;
    const R_CR: u32 = 0x14;
    const R_TR1: u32 = 0x40;
    const R_TR2: u32 = 0x44;
    const R_BR1: u32 = 0x48;
    const R_SAR: u32 = 0x4C;
    const R_DAR: u32 = 0x50;
    const R_LLR: u32 = 0x7C;

    fn prog_mem2mem(g: &mut dyn Peripheral, sys: &System, ch: u32, bndt: u32, sar: u32, dar: u32) {
        let tr1 = 2 | (1 << 3) | (2 << 16) | (1 << 19); // SDW=word,SINC,DDW=word,DINC
        g.write(sys, ch_off(ch, R_TR1), tr1);
        g.write(sys, ch_off(ch, R_TR2), 1 << 9); // SWREQ
        g.write(sys, ch_off(ch, R_BR1), bndt);
        g.write(sys, ch_off(ch, R_SAR), sar);
        g.write(sys, ch_off(ch, R_DAR), dar);
    }

    #[test]
    fn gpdma_mem2mem_stages_and_completion_latch() {
        let sys = test_dummy_system();
        crate::system::set_gtzc_tzen(false);
        crate::system::set_current_secure(false);
        crate::system::set_cpu_context(true, false);
        let mut b = Gpdma::new("GPDMA1").unwrap();
        let g = &mut *b;
        prog_mem2mem(g, &sys, 0, 16, 0x2000_1000, 0x2000_2000);
        g.write(&sys, ch_off(0, R_CR), 1 | (1 << 8)); // EN|TCIE
        assert_eq!(sys.pending_dma_count(), 1, "EN edge stages one transfer");
        let t = sys.take_pending_dma_transfer(0).expect("staged");
        assert_eq!(t.direction, crate::system::DmaDir::MemCopy);
        assert_eq!(t.dma_name, "GPDMA1");
        assert_eq!(t.stream_idx, 40, "GPDMA1 slot base 40 + ch0");
        assert_eq!((t.src, t.dst, t.size), (0x2000_1000, 0x2000_2000, 16));
        assert!(!t.peripheral && t.p_size == 4 && t.pack_mode == 0);
        assert!(!t.src_secure && !t.dst_secure && !t.privileged, "NS channel snapshot");
        // Pre-latch: busy, programmed counters live.
        let sr = g.read(&sys, ch_off(0, R_SR));
        assert_eq!(sr & 1, 0, "IDLEF=0 while active");
        assert_eq!(sr & (0x3 << 8), 0, "TCF/HTF clear pre-completion");
        assert_eq!(g.read(&sys, ch_off(0, R_BR1)), 16, "BNDT live pre-TC");
        sys.mark_dma_completed(40, true);
        assert!(sys.p.nvic.borrow().irq_pending(29), "GPDMA1_CH0 (29) pends on TCIE");
        let sr = g.read(&sys, ch_off(0, R_SR));
        assert_ne!(sr & (1 << 8), 0, "TCF latched on SR read");
        assert_ne!(sr & (1 << 9), 0, "HTF latched with TC (house simplification)");
        assert_ne!(sr & 1, 0, "IDLEF=1 after completion");
        assert_eq!(g.read(&sys, ch_off(0, R_CR)) & 1, 0, "EN cleared by hardware");
        assert_eq!(g.read(&sys, ch_off(0, R_BR1)), 0, "BNDT=0 at block end");
        assert_eq!(g.read(&sys, ch_off(0, R_SAR)), 0x2000_1010, "SAR advanced by BNDT (SINC)");
        assert_eq!(g.read(&sys, ch_off(0, R_DAR)), 0x2000_2010, "DAR advanced by BNDT (DINC)");
        g.write(&sys, ch_off(0, R_FCR), 1 << 8); // TCF clear
        let sr = g.read(&sys, ch_off(0, R_SR));
        assert_eq!(sr & (1 << 8), 0, "FCR clears TCF");
        assert_ne!(sr & (1 << 9), 0, "HTF survives TCF clear");
    }

    #[test]
    fn gpdma_usef_rejects_bad_settings() {
        let sys = test_dummy_system();
        crate::system::set_gtzc_tzen(false);
        crate::system::set_current_secure(false);
        crate::system::set_cpu_context(true, false);
        let mut b = Gpdma::new("GPDMA1").unwrap();
        let g = &mut *b;
        let en_useie = 1 | (1 << 12);
        // SDW_LOG2=3 (double-word) -> USEF, nothing staged.
        g.write(&sys, ch_off(0, R_TR1), 3 | (1 << 3) | (2 << 16) | (1 << 19));
        g.write(&sys, ch_off(0, R_TR2), 1 << 9);
        g.write(&sys, ch_off(0, R_BR1), 16);
        g.write(&sys, ch_off(0, R_SAR), 0x2000_1000);
        g.write(&sys, ch_off(0, R_DAR), 0x2000_2000);
        g.write(&sys, ch_off(0, R_CR), en_useie);
        assert_eq!(sys.pending_dma_count(), 0, "USEF stages nothing");
        let sr = g.read(&sys, ch_off(0, R_SR));
        assert_ne!(sr & (1 << 12), 0, "USEF latched");
        assert_ne!(sr & 1, 0, "IDLEF=1 after USEF");
        assert_eq!(g.read(&sys, ch_off(0, R_CR)) & 1, 0, "EN cleared by hardware on USEF");
        assert!(sys.p.nvic.borrow().irq_pending(29), "USEIE pends CH0 IRQ");
        // Null block without link update -> USEF.
        g.write(&sys, ch_off(0, R_FCR), 1 << 12);
        prog_mem2mem(g, &sys, 0, 0, 0x2000_1000, 0x2000_2000);
        g.write(&sys, ch_off(0, R_CR), en_useie);
        assert_eq!(sys.pending_dma_count(), 0, "null block stages nothing");
        assert_ne!(g.read(&sys, ch_off(0, R_SR)) & (1 << 12), 0, "USEF on BNDT=0, UB1=0");
        // Unaligned SAR for word source -> USEF.
        g.write(&sys, ch_off(0, R_FCR), 1 << 12);
        prog_mem2mem(g, &sys, 0, 16, 0x2000_1001, 0x2000_2000);
        g.write(&sys, ch_off(0, R_CR), en_useie);
        assert_eq!(sys.pending_dma_count(), 0, "unaligned SAR stages nothing");
        assert_ne!(g.read(&sys, ch_off(0, R_SR)) & (1 << 12), 0, "USEF on unaligned SAR");
    }

    #[test]
    fn gpdma_peripheral_read_write_stage() {
        let sys = test_dummy_system();
        crate::system::set_gtzc_tzen(false);
        crate::system::set_current_secure(false);
        crate::system::set_cpu_context(true, false);
        let mut b = Gpdma::new("GPDMA1").unwrap();
        let g = &mut *b;
        // Read: peripheral (USART1 DR) -> memory. DREQ=0.
        g.write(&sys, ch_off(0, R_TR1), 0 | (2 << 16) | (1 << 19)); // SDW=byte,SINC=0,DDW=word,DINC
        g.write(&sys, ch_off(0, R_TR2), 24); // REQSEL=usart1_rx_dma, SWREQ=0, DREQ=0
        g.write(&sys, ch_off(0, R_BR1), 4);
        g.write(&sys, ch_off(0, R_SAR), 0x4001_1004);
        g.write(&sys, ch_off(0, R_DAR), 0x2000_3000);
        g.write(&sys, ch_off(0, R_CR), 1);
        let t = sys.take_pending_dma_transfer(0).expect("read staged");
        assert_eq!(t.direction, crate::system::DmaDir::Read);
        assert!(t.peripheral && !t.pinc && t.p_size == 1 && t.size == 4);
        assert_eq!((t.peri_addr, t.src, t.dst), (0x4001_1004, 0x4001_1004, 0x2000_3000));
        assert_eq!(t.stream_idx, 40);
        // Abort ch0 via RESET, then stage a Write on ch1 (DREQ=1).
        g.write(&sys, ch_off(0, R_CR), 1 << 1); // RESET
        assert_eq!(g.read(&sys, ch_off(0, R_CR)) & 1, 0, "RESET clears EN");
        g.write(&sys, ch_off(1, R_TR1), 2 | (1 << 3)); // SDW=word,SINC,DDW=byte,DINC=0
        g.write(&sys, ch_off(1, R_TR2), 1 << 10); // DREQ=1
        g.write(&sys, ch_off(1, R_BR1), 4);
        g.write(&sys, ch_off(1, R_SAR), 0x2000_4000);
        g.write(&sys, ch_off(1, R_DAR), 0x4001_1004);
        g.write(&sys, ch_off(1, R_CR), 1);
        let t = sys.take_pending_dma_transfer(0).expect("write staged");
        assert_eq!(t.direction, crate::system::DmaDir::Write);
        assert!(t.peripheral && !t.pinc && t.p_size == 1 && t.size == 4);
        assert_eq!((t.peri_addr, t.src, t.dst), (0x4001_1004, 0x2000_4000, 0x4001_1004));
        assert_eq!(t.stream_idx, 41);
    }

    #[test]
    fn gpdma_config_readonly_while_enabled() {
        let sys = test_dummy_system();
        crate::system::set_gtzc_tzen(false);
        crate::system::set_current_secure(false);
        crate::system::set_cpu_context(true, false);
        let mut b = Gpdma::new("GPDMA1").unwrap();
        let g = &mut *b;
        prog_mem2mem(g, &sys, 0, 16, 0x2000_1000, 0x2000_2000);
        g.write(&sys, ch_off(0, R_CR), 1);
        assert_eq!(sys.pending_dma_count(), 1);
        g.write(&sys, ch_off(0, R_SAR), 0x2000_9999);
        assert_eq!(g.read(&sys, ch_off(0, R_SAR)), 0x2000_1000,
            "SAR is read-only while EN=1 (RM0456 §17.8.14)");
        let _ = sys.take_pending_dma_transfer(0);
        g.write(&sys, ch_off(0, R_CR), 1 << 1); // RESET releases the channel
        assert_eq!(g.read(&sys, ch_off(0, R_CR)) & 1, 0);
        g.write(&sys, ch_off(0, R_SAR), 0x2000_9999);
        assert_eq!(g.read(&sys, ch_off(0, R_SAR)), 0x2000_9999, "writable again after RESET");
    }

    #[test]
    fn gpdma_gtzc_secure_snapshot_and_ns_stage_gate() {
        let sys = test_dummy_system();
        crate::system::set_gtzc_tzen(true);
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        let mut b = Gpdma::new("GPDMA1").unwrap();
        let g = &mut *b;
        g.write(&sys, ch_off(0, R_CR), 0);
        g.write(&sys, 0x00, 0x1); // SECCFGR ch0 secure
        g.write(&sys, 0x04, 0x1); // PRIVCFGR ch0 privileged
        // SSEC=1, DSEC=0 split on a secure channel.
        g.write(&sys, ch_off(0, R_TR1), 2 | (1 << 3) | (1 << 15) | (2 << 16) | (1 << 19));
        g.write(&sys, ch_off(0, R_TR2), 1 << 9);
        g.write(&sys, ch_off(0, R_BR1), 8);
        g.write(&sys, ch_off(0, R_SAR), 0x2000_1000);
        g.write(&sys, ch_off(0, R_DAR), 0x2000_2000);
        g.write(&sys, ch_off(0, R_CR), 1 | (1 << 8));
        let t = sys.take_pending_dma_transfer(0).expect("secure stage");
        assert!(t.src_secure && !t.dst_secure && t.privileged,
            "snapshot = chan_sec&&SSEC / chan_sec&&DSEC / PRIVCFGR (rsemu plan law)");
        sys.mark_dma_completed(40, true);
        let _ = g.read(&sys, ch_off(0, R_SR)); // latch under S+P
        // NS agent cannot enable the secure channel (may_touch read-only).
        crate::system::set_current_secure(false);
        g.write(&sys, ch_off(0, R_CR), 1);
        assert_eq!(sys.pending_dma_count(), 0, "NS EN write to secure channel ignored");
        assert_eq!(g.read(&sys, ch_off(0, R_CR)), 0, "NS CR read RAZ");
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
    }

    /// Host-memory image for the descriptor-fetch closure: descriptor
    /// words at byte offset `off` in a 0x80-byte window based at BASE.
    const LINK_BASE: u32 = 0x2000_0000; // LBAR[15:0] reserved: 64K-aligned
    fn link_mem(off: usize, words: &[u32]) -> Vec<u8> {
        let mut m = vec![0u8; 0x80];
        for (i, w) in words.iter().enumerate() {
            m[off + i * 4..off + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        m
    }
    fn drain_links(sys: &System, mem: &[u8]) -> usize {
        sys.drain_gpdma_link_fetches_with(|addr, buf| {
            let o = (addr - LINK_BASE) as usize;
            if o + buf.len() > mem.len() {
                return false;
            }
            buf.copy_from_slice(&mem[o..o + buf.len()]);
            true
        })
    }

    /// SVD-built U585 system (the fetch-apply scan needs the Gpdma
    /// instance inside sys.p.peripherals, like the MDMA cpu drain
    /// test): GPDMA1 @0x40020000 with census seats configured.
    fn u585_system() -> std::rc::Rc<System> {
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32u585.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default());
        crate::system::test_system_with_peripherals(p)
    }
    const GPDMA1_BASE: u32 = 0x4002_0000;
    fn wr(sys: &System, rel: u32, v: u32) {
        sys.p.write(sys, GPDMA1_BASE + rel, 4, v);
    }
    fn rd(sys: &System, rel: u32) -> u32 {
        sys.p.read(sys, GPDMA1_BASE + rel, 4)
    }

    #[test]
    fn gpdma_linked_list_chain_stages_next_block() {
        let sys = u585_system();
        crate::system::set_gtzc_tzen(false);
        crate::system::set_current_secure(false);
        crate::system::set_cpu_context(true, false);
        // LLI0 in the register file; LLI1 in "memory" at LBAR+0x40 with
        // dynamic layout UB1|USA|UDA|ULL (words: BR1, SAR, DAR, LLR).
        wr(&sys, ch_off(0, R_TR1), 2 | (1 << 3) | (2 << 16) | (1 << 19));
        wr(&sys, ch_off(0, R_TR2), 1 << 9);
        wr(&sys, ch_off(0, R_BR1), 4);
        wr(&sys, ch_off(0, R_SAR), 0x2000_1000);
        wr(&sys, ch_off(0, R_DAR), 0x2000_2000);
        wr(&sys, ch_off(0, R_LBAR), LINK_BASE);
        wr(&sys, ch_off(0, R_LLR), 0x40 | (1 << 29) | (1 << 28) | (1 << 27) | (1 << 16));
        wr(&sys, ch_off(0, R_CR), 1 | (1 << 8));
        let t0 = sys.take_pending_dma_transfer(0).expect("LLI0 staged");
        assert_eq!((t0.src, t0.size), (0x2000_1000, 4));
        sys.mark_dma_completed(40, true);
        let sr = rd(&sys, ch_off(0, R_SR)); // latch queues the fetch
        assert_ne!(sr & (1 << 8), 0, "TCF latched for LLI0");
        assert!(
            crate::system::gpdma_link_pending(),
            "descriptor fetch queued at LLI0 completion");
        assert_eq!(rd(&sys, ch_off(0, R_CR)) & 1, 1, "EN stays set through link transfer");
        // LLI1 descriptor: BR1=8, SAR2, DAR2, LLR=0 (chain end).
        let mem = link_mem(0x40, &[8, 0x2000_3000, 0x2000_4000, 0]);
        assert_eq!(drain_links(&sys, mem.as_slice()), 1);
        assert!(!crate::system::gpdma_link_pending(), "fetch drained");
        let t1 = sys.take_pending_dma_transfer(0).expect("LLI1 staged by apply");
        assert_eq!((t1.src, t1.dst, t1.size), (0x2000_3000, 0x2000_4000, 8));
        sys.mark_dma_completed(40, true);
        let _ = rd(&sys, ch_off(0, R_SR));
        assert_eq!(rd(&sys, ch_off(0, R_CR)) & 1, 0, "EN clears at chain end (LLR=0)");
        assert_eq!(rd(&sys, ch_off(0, R_BR1)), 0);
        assert_eq!(rd(&sys, ch_off(0, R_SAR)), 0x2000_3008, "SAR advanced by LLI1 BNDT");
    }

    #[test]
    fn gpdma_link_step_parks_loaded_lli_until_reenable() {
        let sys = u585_system();
        crate::system::set_gtzc_tzen(false);
        crate::system::set_current_secure(false);
        crate::system::set_cpu_context(true, false);
        wr(&sys, ch_off(0, R_TR1), 2 | (1 << 3) | (2 << 16) | (1 << 19));
        wr(&sys, ch_off(0, R_TR2), 1 << 9);
        wr(&sys, ch_off(0, R_BR1), 4);
        wr(&sys, ch_off(0, R_SAR), 0x2000_1000);
        wr(&sys, ch_off(0, R_DAR), 0x2000_2000);
        wr(&sys, ch_off(0, R_LBAR), LINK_BASE);
        wr(&sys, ch_off(0, R_LLR), 0x40 | (1 << 29) | (1 << 28) | (1 << 27) | (1 << 16));
        wr(&sys, ch_off(0, R_CR), 1 | (1 << 8) | (1 << 16)); // EN|TCIE|LSM
        let _ = sys.take_pending_dma_transfer(0).expect("LLI0 staged");
        sys.mark_dma_completed(40, true);
        let _ = rd(&sys, ch_off(0, R_SR));
        let mem = link_mem(0x40, &[4, 0x2000_3000, 0x2000_4000, 0]);
        assert_eq!(drain_links(&sys, mem.as_slice()), 1);
        assert_eq!(rd(&sys, ch_off(0, R_CR)) & 1, 0, "LSM: EN clears after link load");
        assert_eq!(sys.pending_dma_count(), 0, "LSM: loaded LLI waits for re-enable");
        wr(&sys, ch_off(0, R_CR), 1 | (1 << 8) | (1 << 16)); // re-enable, LSM kept
        let t1 = sys.take_pending_dma_transfer(0).expect("loaded LLI staged on re-enable");
        assert_eq!((t1.src, t1.dst, t1.size), (0x2000_3000, 0x2000_4000, 4));
    }

    // --- Parked-mode pins (RM0456 §17.4.10/§17.8.10-17): fixed-side
    // mem2mem, byte/half/word exchange, ch12-15 2D/repeated blocks.
    // Fail-pre: all three shapes parked (EN=1, nothing staged). ---
    const R_TR3: u32 = 0x54;
    const R_BR2: u32 = 0x58;

    #[test]
    fn gpdma_fixed_side_mem2mem_stages_and_latches() {
        let sys = test_dummy_system();
        crate::system::set_gtzc_tzen(false);
        crate::system::set_current_secure(false);
        crate::system::set_cpu_context(true, false);
        let mut b = Gpdma::new("GPDMA1").unwrap();
        let g = &mut *b;
        // Fixed source (SINC=0), incrementing dest.
        g.write(&sys, ch_off(0, R_TR1), 2 | (2 << 16) | (1 << 19));
        g.write(&sys, ch_off(0, R_TR2), 1 << 9);
        g.write(&sys, ch_off(0, R_BR1), 16);
        g.write(&sys, ch_off(0, R_SAR), 0x2000_1000);
        g.write(&sys, ch_off(0, R_DAR), 0x2000_2000);
        g.write(&sys, ch_off(0, R_CR), 1 | (1 << 8));
        let t = sys.take_pending_dma_transfer(0).expect("fixed-src stages");
        assert_eq!(t.direction, crate::system::DmaDir::MemCopy);
        assert_eq!((t.src, t.dst, t.size), (0x2000_1000, 0x2000_2000, 16));
        sys.mark_dma_completed(40, true);
        let _ = g.read(&sys, ch_off(0, R_SR));
        assert_eq!(g.read(&sys, ch_off(0, R_SAR)), 0x2000_1000, "SAR fixed (SINC=0)");
        assert_eq!(g.read(&sys, ch_off(0, R_DAR)), 0x2000_2010, "DAR advanced (DINC=1)");
        assert_eq!(g.read(&sys, ch_off(0, R_CR)) & 1, 0, "EN cleared");
        // Fixed destination (DINC=0), incrementing source, on ch1.
        g.write(&sys, ch_off(1, R_TR1), 2 | (1 << 3) | (2 << 16));
        g.write(&sys, ch_off(1, R_TR2), 1 << 9);
        g.write(&sys, ch_off(1, R_BR1), 16);
        g.write(&sys, ch_off(1, R_SAR), 0x2000_1000);
        g.write(&sys, ch_off(1, R_DAR), 0x2000_2000);
        g.write(&sys, ch_off(1, R_CR), 1 | (1 << 8));
        let t = sys.take_pending_dma_transfer(0).expect("fixed-dst stages");
        assert_eq!(t.stream_idx, 41);
        sys.mark_dma_completed(41, true);
        let _ = g.read(&sys, ch_off(1, R_SR));
        assert_eq!(g.read(&sys, ch_off(1, R_SAR)), 0x2000_1010, "SAR advanced (SINC=1)");
        assert_eq!(g.read(&sys, ch_off(1, R_DAR)), 0x2000_2000, "DAR fixed (DINC=0)");
    }

    #[test]
    fn gpdma_exchange_and_2d_stage_and_settle() {
        let sys = test_dummy_system();
        crate::system::set_gtzc_tzen(false);
        crate::system::set_current_secure(false);
        crate::system::set_cpu_context(true, false);
        let mut b = Gpdma::new("GPDMA1").unwrap();
        let g = &mut *b;
        // Exchange: SBX|DBX|DHX on a word->word mem2mem (ch0).
        g.write(&sys, ch_off(0, R_TR1),
            2 | (1 << 3) | (1 << 13) | (2 << 16) | (1 << 19) | (1 << 26) | (1 << 27));
        g.write(&sys, ch_off(0, R_TR2), 1 << 9);
        g.write(&sys, ch_off(0, R_BR1), 8);
        g.write(&sys, ch_off(0, R_SAR), 0x2000_1000);
        g.write(&sys, ch_off(0, R_DAR), 0x2000_2000);
        g.write(&sys, ch_off(0, R_CR), 1 | (1 << 8));
        let t = sys.take_pending_dma_transfer(0).expect("exchange stages");
        assert_eq!((t.src, t.dst, t.size), (0x2000_1000, 0x2000_2000, 8));
        g.write(&sys, ch_off(0, R_CR), 1 << 1); // RESET
        // 2D repeated block (ch12): BNDT=8, BRC=1; SBL=2 words, DBL=1 word;
        // DAO=8 per dst burst, BRSAO=0x20, BRDAO=0x40 per block.
        g.write(&sys, ch_off(12, R_TR1), 2 | (1 << 3) | (1 << 4) | (2 << 16) | (1 << 19));
        g.write(&sys, ch_off(12, R_TR2), 1 << 9);
        g.write(&sys, ch_off(12, R_BR1), 8 | (1 << 16));
        g.write(&sys, ch_off(12, R_SAR), 0x2000_1000);
        g.write(&sys, ch_off(12, R_DAR), 0x2000_2000);
        g.write(&sys, ch_off(12, R_TR3), 8 << 16);
        g.write(&sys, ch_off(12, R_BR2), 0x40 << 16 | 0x20);
        g.write(&sys, ch_off(12, R_CR), 1 | (1 << 8));
        let t = sys.take_pending_dma_transfer(0).expect("2D block stages");
        assert_eq!(t.stream_idx, 52, "GPDMA1 slot 40 + ch12");
        // Descriptor job: size = total source bytes (BNDT x (BRC+1)).
        assert_eq!((t.src, t.dst, t.size), (0x2000_1000, 0x2000_2000, 16));
        sys.mark_dma_completed(52, true);
        let _ = g.read(&sys, ch_off(12, R_SR));
        // Per RM0456 §17.8.14-15: after ports: src block advance =
        // 8 (burst bytes) + BRSAO 0x20 = 40/block x2; dst = (4+8)*2 +
        // 0x40 = 88/block x2.
        assert_eq!(g.read(&sys, ch_off(12, R_SAR)), 0x2000_1050, "SAR final SRC+80");
        assert_eq!(g.read(&sys, ch_off(12, R_DAR)), 0x2000_20B0, "DAR final DST+176");
        assert_eq!(g.read(&sys, ch_off(12, R_BR1)), 0, "BNDT+BRC zero at end");
        assert_eq!(g.read(&sys, ch_off(12, R_CR)) & 1, 0, "EN cleared");
    }

    #[test]
    fn hpdma_doubleword_dwx_stages() {
        let sys = test_dummy_system();
        crate::system::set_gtzc_tzen(false);
        crate::system::set_current_secure(false);
        crate::system::set_cpu_context(true, false);
        let mut b = Gpdma::new("HPDMA").unwrap();
        let g = &mut *b;
        // SDW=DDW=double (SAP=DAP=0 AXI), DWX=1: valid on HPDMA only.
        g.write(&sys, ch_off(0, R_TR1), 3 | (1 << 3) | (3 << 16) | (1 << 19) | (1 << 28));
        g.write(&sys, ch_off(0, R_TR2), 1 << 9);
        g.write(&sys, ch_off(0, R_BR1), 16);
        g.write(&sys, ch_off(0, R_SAR), 0x3400_1000);
        g.write(&sys, ch_off(0, R_DAR), 0x3400_2000);
        g.write(&sys, ch_off(0, R_CR), 1 | (1 << 8));
        let t = sys.take_pending_dma_transfer(0).expect("HPDMA DWX stages");
        assert_eq!(t.stream_idx, 88, "HPDMA slot base 88");
        assert_eq!(t.p_size, 8, "double-word source width");
        sys.mark_dma_completed(88, true);
        let _ = g.read(&sys, ch_off(0, R_SR));
        assert_eq!(g.read(&sys, ch_off(0, R_SAR)), 0x3400_1010);
        assert_eq!(g.read(&sys, ch_off(0, R_DAR)), 0x3400_2010);
    }

    // --- Own-map DMA-cell pins (FEATURES DMA row): full Peripherals
    // systems from each chip's own SVD; direct mem2mem EN -> stage ->
    // completion latch + TC pend at the SVD seat. Seats/bases from the
    // census comments at default_seats + the SVDs themselves. ---

    fn svd_sys(svd: &str) -> std::rc::Rc<System> {
        let p = crate::peripherals::Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default());
        crate::system::test_system_with_peripherals(p)
    }
    fn wr_at(sys: &System, base: u32, rel: u32, v: u32) {
        sys.p.write(sys, base + rel, 4, v);
    }
    fn rd_at(sys: &System, base: u32, rel: u32) -> u32 {
        sys.p.read(sys, base + rel, 4)
    }

    fn own_map_mem2mem(sys: &System, base: u32, ch: u32, dma_name: &str,
                       slot: usize, irq: u32) {
        crate::system::set_gtzc_tzen(false);
        crate::system::set_current_secure(false);
        crate::system::set_cpu_context(true, false);
        let po = |rel: u32| ch_off(ch, rel);
        wr_at(sys, base, po(R_TR1), 2 | (1 << 3) | (2 << 16) | (1 << 19));
        wr_at(sys, base, po(R_TR2), 1 << 9); // SWREQ mem2mem
        wr_at(sys, base, po(R_BR1), 16);
        wr_at(sys, base, po(R_SAR), 0x2000_1000);
        wr_at(sys, base, po(R_DAR), 0x2000_2000);
        wr_at(sys, base, po(R_CR), 1 | (1 << 8)); // EN|TCIE
        let t = sys.take_pending_dma_transfer(0).expect("mem2mem staged on own map");
        assert_eq!(t.direction, crate::system::DmaDir::MemCopy);
        assert_eq!(t.dma_name, dma_name);
        assert_eq!(t.stream_idx, slot + ch as usize);
        assert_eq!((t.src, t.dst, t.size), (0x2000_1000, 0x2000_2000, 16));
        assert_eq!(rd_at(sys, base, po(R_SR)) & 1, 0, "IDLEF=0 while active");
        sys.mark_dma_completed(slot + ch as usize, true);
        assert!(sys.p.nvic.borrow().irq_pending(irq as i32),
            "{dma_name} CH{ch} TC pend at SVD seat {irq}");
        assert!(!sys.p.nvic.borrow().irq_pending(irq as i32 + 1),
            "neighbour seat not pended (seat-exact)");
        let sr = rd_at(sys, base, po(R_SR));
        assert_ne!(sr & (1 << 8), 0, "TCF latched on SR read");
        assert_ne!(sr & 1, 0, "IDLEF=1 after completion");
        assert_eq!(rd_at(sys, base, po(R_CR)) & 1, 0, "EN cleared by hardware");
        assert_eq!(rd_at(sys, base, po(R_BR1)), 0, "BNDT=0 at block end");
        assert_eq!(rd_at(sys, base, po(R_SAR)), 0x2000_1010, "SAR advanced (SINC)");
        assert_eq!(rd_at(sys, base, po(R_DAR)), 0x2000_2010, "DAR advanced (DINC)");
    }

    #[test]
    fn u575_gpdma1_mem2mem_through_own_map() {
        let sys = svd_sys(include_str!("../../../site/vendor/stm32u575.svd"));
        // GPDMA1 @0x40020000, CH0 seat 29, slot base 40.
        own_map_mem2mem(&sys, 0x4002_0000, 0, "GPDMA1", 40, 29);
    }

    #[test]
    fn h563_gpdma12_mem2mem_through_own_map() {
        let sys = svd_sys(include_str!("../../../site/vendor/stm32h563.svd"));
        // GPDMA1 @0x40020000 CH0 seat 27; GPDMA2 @0x40021000 CH0 seat 90.
        own_map_mem2mem(&sys, 0x4002_0000, 0, "GPDMA1", 40, 27);
        own_map_mem2mem(&sys, 0x4002_1000, 0, "GPDMA2", 56, 90);
    }

    #[test]
    fn h573_gpdma12_mem2mem_through_own_map() {
        let sys = svd_sys(include_str!("../../../site/vendor/stm32h573.svd"));
        // Register-identical sibling of H563, own SVD instantiated.
        own_map_mem2mem(&sys, 0x4002_0000, 0, "GPDMA1", 40, 27);
        own_map_mem2mem(&sys, 0x4002_1000, 0, "GPDMA2", 56, 90);
    }

    #[test]
    fn n657_gpdma_hpdma_mem2mem_through_own_map() {
        let sys = svd_sys(include_str!("../../../site/vendor/stm32n657.svd"));
        // GPDMA @0x40021000 CH0 seat 84; HPDMA @0x48020000 CH0 seat 68.
        own_map_mem2mem(&sys, 0x4002_1000, 0, "GPDMA", 40, 84);
        own_map_mem2mem(&sys, 0x4802_0000, 0, "HPDMA", 88, 68);
    }
}
