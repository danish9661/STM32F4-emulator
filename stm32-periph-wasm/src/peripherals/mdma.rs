//! MDMA (multi-channel direct memory access) — STM32H7xx.
//!
//! Register file per the STM32H743 SVD (`site/vendor/stm32h743.svd`,
//! peripheral `MDMA` @0x52000000, IRQ 122): global `GISR0` @+0x00, then
//! 16 channel blocks at a 0x40 stride starting @+0x40 (ISR, IFCR, ESR,
//! CR, TCR, BNDTR, SAR, DAR, BRUR, LAR, TBR, reserved, MAR, MDR), so the
//! last register (C15 MDR) ends at +0x438 — beyond the generic 0x400
//! slot cap in mod.rs, which special-cases this block PKA-style (+0x440).
//!
//! Datapath (reuses the system.rs DMA staging contract, like dma.rs):
//! a software request (CR SWRQ written with EN) stages ONE block into
//! the shared `pending_dma` queue as a `DmaTransfer`:
//! - SBUS=DBUS=0 (TBR): `MemCopy`, non-peripheral — the CPU core drains
//!   it synchronously right after the SWRQ store (`service_sync_dma`
//!   in cpu/mem.rs), so polling firmware sees data + flags at once.
//! - SBUS=1 (source is an AHB peripheral register): `Read` +
//!   `peripheral=true`, serviced by the JS driver's `wProcessDma`
//!   (dma_periph_read with pinc from SINC, p_size from SSIZE).
//! - DBUS=1 (destination is an AHB peripheral register): `Write` +
//!   `peripheral=true`, serviced by JS (dma_periph_write).
//! Completion index = 16 + channel in the system.rs completion arrays
//! (40 global slots: 0..8 DMA1, 8..16 DMA2, 16..32 MDMA, 32..40
//! BDMA), so `mark_dma_completed` pends IRQ122 when TCIE/CTCIE/TEIE
//! was set at stage time and the ISR-read latch consumes the atom
//! exactly like the dma.rs LISR/HISR path.
//!
//! Block semantics implemented:
//! - Block size in bytes = BNDT+1 when BNDT != 0 (HAL SrcDataLength is
//!   a byte count), else (TLEN+1) x SSIZExxx. DOCUMENTED SIMPLIFICATION:
//!   RM0433 counts BNDT/TLEN against source data size in places and
//!   bytes in others; byte mode (the common mem2mem case) is identical
//!   under both readings, and the BNDT!=0 branch matches HAL byte
//!   counts. Programs mixing BNDT=1-byte with TLEN>0 are ambiguous.
//! - Block repeat (BRC > 0): at each block completion the ISR-read
//!   latch decrements BRC, advances SAR/DAR by the block size unless
//!   BRSUM/BRDUM say fixed, sets BRTIF and RESTAGES the next block.
//!   (The restage lands in the queue; the core drains it after the
//!   guest's next peripheral store, e.g. its IFCR write — the standard
//!   poll/clear loop therefore progresses one block per cycle.)
//! - Final block: TCIF + BTIF + CTCIF latch, EN auto-clears.
//! - Alignment error (SAR/DAR not aligned to SSIZE/DSIZE): TEIF + ESR
//!   ASE/TED latch, IRQ122 when TEIE, nothing staged.
//! - IFCR w1c clears ISR bits; CTEIF also clears ESR (RM0433).
//! - Configuration registers (TCR/BNDTR/SAR/DAR/BRUR/LAR/TBR) are
//!   protected while EN=1 (writes ignored), per RM0433.
//!
//! Linked-list mode (LAR != 0) — implemented via a staged fetch:
//! at the last repeat block's completion (BRC == 0, LAR != 0) the
//! ISR-read latch queues a descriptor fetch in the System
//! (`queue_mdma_link_fetch`) instead of latching CTCIF. A peripheral
//! cannot read guest RAM (its only view is `sys.p`), so the fetch is
//! drained by the memory owner: cpu/mem.rs `service_sync_dma` reads
//! the 36-byte descriptor through `FlatMemory::read_range` (the
//! DMA/debug bus-master view — silicon MDMA is an AXI master, so the
//! CPU MPU does not gate it; read_range still declines under
//! UNALIGN_TRP/MPU-on, which latches TEIF+TELD, documented below) and
//! `mdma_apply_link_desc` loads TCR/BNDTR/SAR/DAR/BRUR/LAR/TBR/MAR/MDR
//! (RM0435 offsets LAR+0x00..0x20) and stages the next block. The run
//! loop peeks `mdma_link_pending()` per instruction so read-only poll
//! loops progress without a peripheral store; peripheral (Read/Write)
//! blocks chain at the next core drain after their JS completion.
//! Auto-continue follows the model's block semantics: the loaded
//! block stages immediately when SWRM=1 (software mode) or TRGM=3
//! (whole-channel), otherwise it parks (`await_req`) until the next
//! SWRQ/HW request. CTCIF latches only when a block completes with
//! BRC == 0 and the loaded LAR == 0 (or no LAR was ever set).
//!
//! HW-request mode (SWRM=0): `mdma_trigger`/`mdma_trigger_source`
//! free fns (can_inject/tim_inject_capture pattern) assert the
//! peripheral request for a channel; TSEL (TBR[5:0]) decodes in the
//! `_source` variant (mismatch declines, nothing staged). SWRM=1
//! ignores HW requests, EN=0/busy/link-pending decline. The MAR/MDR
//! acknowledge write is NOT performed: silicon writes MDR to MAR to
//! clear the peripheral's request, but a peripheral model has no
//! guest-write path (same missing fabric as DMAMUX routing — the
//! harness IS the request mux, and MAR/MDR simply store).
//!
//! Packet packing (PKE/PAM, RM0433 MDMA_TCR; HAL MDMA_DATAALIGN_*):
//! `stage()` decodes TCR.PKE[25]/PAM[27:26] into the transfer's
//! pack mode (system.rs `pack_mode`/`d_size`; `size` stays the SOURCE
//! byte count) and both drains apply the same transform — Rust
//! `pack_block` here for MemCopy (`service_sync_dma`), the JS mirror
//! in `site/emulator.js` for peripheral Read/Write:
//! - PKE=1 (mode 1): packed/unpacked, right-aligned LE — SSIZE<DSIZE
//!   packs consecutive source elements into DSIZE words (tail
//!   zero-padded); SSIZE>DSIZE truncates each element (remainder
//!   discarded, per the SVD PAM case 2).
//! - PKE=0, PAM=00 (mode 2, MDMA_DATAALIGN_RIGHT): each source element
//!   zero-extended/truncated to DSIZE.
//! - PKE=0, PAM=01 (mode 3, RIGHT_SIGNED): sign-extended (SSIZE<DSIZE).
//! - PKE=0, PAM=10 (mode 4, LEFT): left-aligned in DSIZE (zero pad low
//!   side; when SSIZE>DSIZE the high DSIZE bytes are kept).
//! - PAM=11 is not a HAL-named mode: raw copy (mode 0).
//! DAR advances by the PACKED destination length (`Chan::dst_bytes`);
//! SAR advances by the source length, as silicon does.
//!
//! Increment offsets + endianness exchange (RM0433 §14.3.6/§14.5.5/
//! §14.5.6; census in .pw-scratch/mdma2/LAW.md):
//! - SINC/DINC[1:0]: 00 fixed, 10 increment, 11 decrement (01 reserved,
//!   model treats as fixed). The per-element step size is
//!   SINCOS/DINCOS (00 byte, 01 half, 10 word, 11 dword), independent
//!   of SSIZE/DSIZE. `stage()` carries the signed strides in the
//!   transfer (`src_stride`/`dst_stride` + `strided_flags` bits) and
//!   both drains gather/scatter per element; packing composes (it no
//!   longer declines while an offset is programmed). Pointer advance
//!   at block end = stride × element count, stored per channel
//!   (`src_adv`/`dst_adv`). DELIBERATE COMPAT SHIM: the bare reset
//!   config (mode=00 AND offset=00 — every legacy guest/pin) keeps its
//!   pre-existing meaning "increment by element size" (flat stream,
//!   advances = byte counts) instead of silicon's fixed; any explicit
//!   mode/offset programming follows silicon exactly.
//! - Endianness exchange (CR BEX[12]/HEX[13]/WEX[14]): per destination
//!   element of DSIZE bytes, BEX swaps bytes within each halfword,
//!   HEX swaps halfwords within each word, WEX swaps words within a
//!   doubleword (byte-position XOR permute; the three compose).
//!   Applicability per RM0433: BEX needs DSIZE>byte, HEX needs
//!   DSIZE>=word, WEX needs DSIZE=dword; don't-care cases are masked
//!   out at stage time. Applied to the packed stream in both drains
//!   (`endian_block`, mirrored in emulator.js).
//! - Bursts (SBURST/DBURST): bus-arbitration grouping only
//!   (2^N beats, non-interruptible at bus level) — no effect on
//!   landing addresses, element order, or final SAR/DAR in this
//!   atomic-stage model. Stored (in TCR), not applied; pinned no-op.
//!
//! Honest residuals (documented, not silent):
//! - Fixed-destination peripheral streaming (DINC=fixed into a FIFO):
//!   the JS `wProcessDma` write path walks addresses when the stride
//!   flag is clear, so DMA-to-FIFO with a fixed DAR lands sequentially
//!   — same contract limit as the F4 DMA Write arm (documented there
//!   too). Explicit fixed/strided configs do use stride-0 addressing.
//! - BRUR SUV/DUV values still ignored at block repeat (the repeat
//!   advance is the block's own stride advance, §83-era law); only
//!   BRSUM/BRDUM gate it, as before.

use crate::system::{System, DmaTransfer, DmaDir, set_dma_intr_info};
use super::Peripheral;

pub const MDMA_IRQ: i32 = 122;
pub const MDMA_BASE: u32 = 0x5200_0000;
const NCH: usize = 16;
/// Completion-array offset (system.rs global slots: 0..8 DMA1,
/// 8..16 DMA2, 16..32 MDMA).
const SLOT: usize = 16;

// ISR bits
const TEIF: u32 = 1 << 0;
const CTCIF: u32 = 1 << 1;
const BRTIF: u32 = 1 << 2;
const BTIF: u32 = 1 << 3;
const TCIF: u32 = 1 << 4;
const CRQA: u32 = 1 << 16;
// CR bits
const CR_EN: u32 = 1 << 0;
const CR_TEIE: u32 = 1 << 1;
const CR_CTCIE: u32 = 1 << 2;
const CR_SWRQ: u32 = 1 << 16;
const CR_MASK: u32 = 0x70FF; // EN..TCIE, PL[7:6], BEX/HEX/WEX (SWRQ transient)
// ESR bits
const ESR_TEA: u32 = 0x7F;
const ESR_TED: u32 = 1 << 7;
const ESR_TELD: u32 = 1 << 8;
const ESR_ASE: u32 = 1 << 10;
// TCR bits
const TCR_TRGM: u32 = 3 << 28;
const TCR_SWRM: u32 = 1 << 30;

#[derive(Default, Clone, Copy)]
struct Chan {
    sts: u32,      // latched ISR flags (TEIF..TCIF)
    esr: u32,
    cr: u32,
    tcr: u32,
    bndtr: u32,
    sar: u32,
    dar: u32,
    brur: u32,
    lar: u32,
    tbr: u32,
    mar: u32,
    mdr: u32,
    inflight: bool,
    /// A linked-list descriptor fetch is queued in the System and not
    /// yet drained (channel regs still hold the finished block).
    link_pending: bool,
    /// A descriptor was loaded but its block awaits the next request
    /// (TRGM != 3 and SWRM == 0 in the loaded TCR).
    await_req: bool,
    /// Destination byte count of the staged block after packing
    /// (= source bytes when pack_mode == 0). DAR advances by this.
    dst_bytes: u32,
    /// Signed SAR/DAR advance for the staged block (stride × elements
    /// for explicitly programmed inc/dec/offset configs; the legacy
    /// byte counts otherwise — see the module doc's compat shim).
    src_adv: i32,
    dst_adv: i32,
}

#[derive(Default)]
pub struct Mdma {
    ch: [Chan; NCH],
}

fn size_of(sel: u32) -> u32 {
    1u32 << sel.min(3) // SSIZE/DSIZE: 00 byte, 01 half, 10 word, 11 dword
}

/// Packet mode decode from TCR (PKE bit25, PAM bits27:26) — see the
/// module doc. Returns 0 (raw) when SSIZE == DSIZE or when PAM=11
/// (unnamed in HAL). Increment offsets no longer decline packing:
/// the drains compose stride gather/scatter with this transform.
pub fn pack_mode_of(tcr: u32) -> u8 {
    let ssize = size_of((tcr >> 4) & 3);
    let dsize = size_of((tcr >> 6) & 3);
    if ssize == dsize {
        return 0;
    }
    if tcr & (1 << 25) != 0 {
        return 1; // PKE: pack/unpack, right-aligned
    }
    match (tcr >> 26) & 3 {
        0 => 2, // RIGHT: zero pad
        1 => 3, // RIGHT_SIGNED: sign extend
        2 => 4, // LEFT: left align
        _ => 0, // PAM=11: no HAL name — raw copy
    }
}

/// Destination byte count for a block of `src_len` source bytes under
/// (ssize -> dsize, mode); mode 0 is the identity. Mirrored by the JS
/// drain (it recomputes from the same fields, never trusts a length).
pub fn pack_dst_len(src_len: usize, ssize: usize, dsize: usize, mode: u8) -> usize {
    if mode == 0 || ssize == 0 || dsize == 0 {
        return src_len;
    }
    match mode {
        1 if ssize < dsize => src_len.div_ceil(dsize) * dsize,
        1 => (src_len / ssize) * dsize, // unpack: truncate per element
        _ => (src_len / ssize) * dsize,  // per-element pad/align
    }
}

/// The packet transform both drains apply (module doc has the rules).
/// Partial trailing source elements (src_len not a multiple of ssize)
/// are dropped in the per-element modes; mode 1 pack zero-pads the
/// final destination element instead.
pub fn pack_block(data: &[u8], ssize: usize, dsize: usize, mode: u8) -> Vec<u8> {
    if mode == 0 || ssize == 0 || dsize == 0 || ssize == dsize && mode == 1 {
        return data.to_vec();
    }
    let mut out = Vec::with_capacity(pack_dst_len(data.len(), ssize, dsize, mode));
    if mode == 1 && ssize < dsize {
        for chunk in data.chunks(dsize) {
            out.extend_from_slice(chunk);
            out.resize(out.len() + (dsize - chunk.len()), 0);
        }
        return out;
    }
    for el in data.chunks_exact(ssize) {
        let raw = el.iter().enumerate().fold(0u64, |a, (i, &b)| a | (b as u64) << (8 * i));
        match mode {
            3 => {
                // Sign-extend from ssize bits, then emit dsize LE bytes.
                let bits = (ssize * 8) as u32;
                let signed = ((raw << (64 - bits)) as i64 >> (64 - bits)) as u64;
                for i in 0..dsize {
                    out.push((signed >> (8 * i)) as u8);
                }
            }
            4 => {
                if dsize >= ssize {
                    let shifted = raw << (8 * (dsize - ssize) as u32);
                    for i in 0..dsize {
                        out.push((shifted >> (8 * i)) as u8);
                    }
                } else {
                    out.extend_from_slice(&el[ssize - dsize..]);
                }
            }
            _ => {
                // Modes 1 (unpack truncate) and 2 (right zero-pad):
                // low dsize bytes of the LE element.
                for i in 0..dsize {
                    out.push((raw >> (8 * i)) as u8);
                }
            }
        }
    }
    out
}

/// Per-element pointer stride from a SINC/DINC mode + SINCOS/DINCOS
/// offset-select pair (RM0433 §14.5.6): mode 10 = +offset size,
/// 11 = −offset size, 00 = fixed (offset meaningless), 01 = reserved
/// (model: fixed). The bare reset config (mode 00 with offset 00)
/// keeps the legacy "increment by element" meaning (module doc shim);
/// callers only consult this for explicitly programmed configs.
pub fn stride_of(mode: u32, offset_sel: u32, elem: u32) -> i32 {
    let off = size_of(offset_sel) as i32;
    match mode {
        2 => off,
        3 => -off,
        0 if offset_sel == 0 => elem as i32, // legacy shim (doc above)
        _ => 0,
    }
}

/// Endianness exchange (CR bits 12..14 → mask bits BEX=1, HEX=2,
/// WEX=4) applied per `width`-byte destination element (RM0433
/// §14.5.5): BEX swaps bytes within each halfword, HEX swaps
/// halfwords within each word, WEX swaps words within a doubleword —
/// a byte-position XOR permute (bit1/bit2/bit3 respectively), each
/// swap only where `width` (and the tail chunk) spans both positions.
/// Mask gating by DSIZE applicability happens at stage time.
pub fn endian_block(data: &[u8], width: usize, mask: u8) -> Vec<u8> {
    if mask == 0 || width == 0 {
        return data.to_vec();
    }
    let mut out = data.to_vec();
    for chunk in out.chunks_mut(width) {
        let n = chunk.len();
        let perm = |p: usize| -> usize {
            let mut q = p;
            if mask & 1 != 0 && (p ^ 1) < n { q ^= 1; }
            if mask & 2 != 0 && (p ^ 2) < n { q ^= 2; }
            if mask & 4 != 0 && (p ^ 4) < n { q ^= 4; }
            q
        };
        let orig: Vec<u8> = chunk.to_vec();
        for p in 0..n {
            chunk[p] = orig[perm(p)];
        }
    }
    out
}

/// GPDMA SBX (RM0456 §17.4.10 step 1, pre-PAM): when the source
/// element is a word, swap the two middle bytes (positions 1 and 2)
/// of each source word; ignored for narrower source widths. Partial
/// trailing chunks (< 3 bytes) keep their bytes.
pub fn sbx_block(data: &[u8], srcw: usize) -> Vec<u8> {
    if srcw != 4 {
        return data.to_vec();
    }
    let mut out = data.to_vec();
    for chunk in out.chunks_mut(4) {
        if chunk.len() >= 3 {
            chunk.swap(1, 2);
        }
    }
    out
}

impl Mdma {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "MDMA" {
            Some(Box::new(Self::default()))
        } else {
            None
        }
    }

    fn slot(&self, c: usize) -> usize {
        SLOT + c
    }

    /// Block length in bytes (see module doc for the BNDT/TLEN rule).
    fn block_bytes(ch: &Chan) -> u32 {
        let bndt = ch.bndtr & 0x1_FFFF;
        if bndt != 0 {
            bndt + 1
        } else {
            let tlen = (ch.tcr >> 18) & 0x7F;
            (tlen + 1) * size_of((ch.tcr >> 4) & 3)
        }
    }

    /// Stage one block transfer into the shared DMA queue.
    fn stage(&mut self, sys: &System, c: usize) {
        let slot = self.slot(c);
        let ch = &mut self.ch[c];
        ch.inflight = true;
        ch.await_req = false;
        let bytes = Self::block_bytes(ch);
        let ssize = size_of((ch.tcr >> 4) & 3);
        let dsize = size_of((ch.tcr >> 6) & 3);
        let pack_mode = pack_mode_of(ch.tcr);
        let dst_bytes = pack_dst_len(bytes as usize, ssize as usize, dsize as usize, pack_mode) as u32;
        ch.dst_bytes = dst_bytes;
        // Increment-offset strides + endianness exchange (module doc).
        // "Explicit" = any inc/dec mode or offset field programmed;
        // bare configs keep the legacy flat/byte-count behavior.
        let sinc_mode = ch.tcr & 3;
        let dinc_mode = (ch.tcr >> 2) & 3;
        let sincos = (ch.tcr >> 8) & 3;
        let dincos = (ch.tcr >> 10) & 3;
        let src_explicit = sinc_mode != 0 || sincos != 0;
        let dst_explicit = dinc_mode != 0 || dincos != 0;
        let src_stride = stride_of(sinc_mode, sincos, ssize);
        let dst_stride = stride_of(dinc_mode, dincos, dsize);
        let src_elems = (bytes / ssize.max(1)) as i32;
        let dst_elems = if pack_mode > 0 {
            (dst_bytes / dsize.max(1)) as i32
        } else {
            src_elems
        };
        ch.src_adv = if src_explicit { src_stride * src_elems } else { bytes as i32 };
        ch.dst_adv = if dst_explicit { dst_stride * dst_elems } else { dst_bytes as i32 };
        let strided_flags = (src_explicit as u8) | ((dst_explicit as u8) << 1);
        // Endianness mask gated by DSIZE applicability (RM0433):
        // BEX needs DSIZE>byte, HEX DSIZE>=word, WEX DSIZE=dword.
        let mut endian_mask = ((ch.cr >> 12) & 7) as u8;
        if dsize < 2 { endian_mask &= !1; }
        if dsize < 4 { endian_mask &= !2; }
        if dsize < 8 { endian_mask &= !4; }
        let sbus = (ch.tbr >> 16) & 1 != 0;
        let dbus = (ch.tbr >> 17) & 1 != 0;
        let (direction, peripheral, pinc) = match (sbus, dbus) {
            (true, _) => (DmaDir::Read, true, (ch.tcr & 3) == 0),
            (false, true) => (DmaDir::Write, true, ((ch.tcr >> 2) & 3) == 0),
            (false, false) => (DmaDir::MemCopy, false, true),
        };
        let peri_addr = if direction == DmaDir::Write { ch.dar } else { ch.sar };
        // Seatless engine (H7 MDMA has no SEC/PRIV registers; its
        // maps carry no GTZC): inherit the staging CPU context.
        let (src_secure, dst_secure, privileged) = crate::system::inherit_dma_attrs();
        sys.queue_dma_transfer(DmaTransfer {
            direction,
            stream_idx: slot,
            dma_name: "MDMA".to_string(),
            src: ch.sar,
            dst: ch.dar,
            size: bytes as usize,
            peri_addr,
            peripheral,
            pinc,
            p_size: ssize as usize,
            d_size: if pack_mode > 0 { dsize as usize } else { 0 },
            pack_mode,
            src_stride, dst_stride, strided_flags, endian_mask,
            endian_width: dsize,
            exch_mode: 0, src_burst: 0, dst_burst: 0, sao: 0, dao: 0, brsao: 0, brdao: 0,
            block_src: 0, nblocks: 0, sinc: false, dinc: false,
            src_secure, dst_secure, privileged,
        });
        // Completion IRQ info: bit0 = TCIE|CTCIE, bit1 = TEIE (the
        // system.rs flags word only gates the pend in mark_dma_completed).
        let flags = (((ch.cr >> 5) & 1) | ((ch.cr >> 2) & 1)) as u8
            | (((ch.cr >> 1) & 1) as u8) << 1;
        set_dma_intr_info(slot, MDMA_IRQ, flags);
    }

    /// Alignment gate + stage for one block request (SWRQ, HW trigger,
    /// or linked-list load). ASE latches TEIF/ESR (+TEIE pend) and
    /// stages nothing. Flag clearing is the caller's job: SWRQ/HW
    /// starts clear the sts word, a link load keeps the finished
    /// block's BTIF/TCIF.
    fn start_block(&mut self, sys: &System, c: usize) -> bool {
        let ssize = size_of((self.ch[c].tcr >> 4) & 3);
        let dsize = size_of((self.ch[c].tcr >> 6) & 3);
        let sar_bad = ssize > 1 && self.ch[c].sar & (ssize - 1) != 0;
        let dar_bad = dsize > 1 && self.ch[c].dar & (dsize - 1) != 0;
        if sar_bad || dar_bad {
            let ch = &mut self.ch[c];
            ch.sts |= TEIF;
            ch.esr = ESR_ASE
                | if sar_bad { (ch.sar & ESR_TEA) | ESR_TED } else { ch.dar & ESR_TEA };
            ch.inflight = false;
            if ch.cr & CR_TEIE != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(MDMA_IRQ);
            }
            return false;
        }
        let _ = sys.dma_check_completion(self.slot(c));
        self.stage(sys, c);
        true
    }

    /// ISR-read completion latch (the dma.rs pattern): consume the
    /// completion atom, latch flags, advance block-repeat state and
    /// restage when repeats remain.
    fn latch(&mut self, sys: &System, c: usize) {
        if !sys.dma_check_completion(self.slot(c)) {
            return;
        }
        let mut restage = false;
        let mut queue_fetch: Option<u32> = None;
        {
            let ch = &mut self.ch[c];
            ch.inflight = false;
            ch.sts |= BTIF | TCIF;
            let bytes = Self::block_bytes(ch);
            let brc = (ch.bndtr >> 20) & 0xFFF;
            if brc > 0 {
                ch.sts |= BRTIF;
                ch.bndtr = (ch.bndtr & !(0xFFF << 20)) | ((brc - 1) << 20);
                if (ch.bndtr >> 18) & 1 == 0 {
                    ch.sar = ch.sar.wrapping_add(ch.src_adv as u32);
                }
                if (ch.bndtr >> 19) & 1 == 0 {
                    ch.dar = ch.dar.wrapping_add(ch.dst_adv as u32);
                }
                restage = true;
            } else {
                // Pointers update at block end either way (a following
                // descriptor load overwrites them).
                // Stage-computed signed advances (stride × elems for
                // explicit configs, legacy byte counts otherwise).
                ch.sar = ch.sar.wrapping_add(ch.src_adv as u32);
                ch.dar = ch.dar.wrapping_add(ch.dst_adv as u32);
                let _ = bytes;
                if ch.lar != 0 {
                    // Linked-list: queue the descriptor fetch; CTCIF
                    // only latches when a loaded descriptor's LAR
                    // is 0 and ITS block completes. EN stays set.
                    if !ch.link_pending {
                        ch.link_pending = true;
                        queue_fetch = Some(ch.lar);
                    }
                } else {
                    ch.sts |= CTCIF;
                    ch.cr &= !CR_EN;
                }
            }
        }
        if let Some(lar) = queue_fetch {
            sys.queue_mdma_link_fetch(c, lar);
        }
        if restage {
            // Drain the stale atom slot before re-arming so the next
            // completion is the one that latches.
            let _ = sys.dma_check_completion(self.slot(c));
            self.stage(sys, c);
        }
    }

    /// Load a fetched linked-list descriptor (words: TCR, BNDTR, SAR,
    /// DAR, BRUR, LAR, TBR, MAR, MDR — RM0435 LAR+0x00..0x20) into
    /// channel c and continue the chain. Stages the loaded block when
    /// the mode auto-continues (SWRM=1 software mode — this model's
    /// SWRQ block semantics — or TRGM=3 whole-channel) and the channel
    /// is still enabled; otherwise parks in `await_req` for the next
    /// SWRQ/HW request. sts is kept (the finished block's BTIF/TCIF
    /// stay latched); an ASE on the loaded config latches TEIF/ASE.
    fn apply_descriptor(&mut self, sys: &System, c: usize, w: &[u32; 9]) {
        if c >= NCH {
            return;
        }
        let auto = {
            let ch = &mut self.ch[c];
            ch.tcr = w[0];
            ch.bndtr = w[1];
            ch.sar = w[2];
            ch.dar = w[3];
            ch.brur = w[4];
            ch.lar = w[5];
            ch.tbr = w[6] & 0x3_003F;
            ch.mar = w[7];
            ch.mdr = w[8];
            ch.link_pending = false;
            ch.tcr & TCR_SWRM != 0 || ch.tcr & TCR_TRGM == TCR_TRGM
        };
        if auto && self.ch[c].cr & CR_EN != 0 {
            self.start_block(sys, c);
        } else {
            self.ch[c].await_req = true;
        }
    }

    /// Descriptor read failed (unmapped, or read_range declined):
    /// TEIF + ESR TELD latch, nothing staged, fetch state dropped.
    fn link_fetch_failed(&mut self, sys: &System, c: usize) {
        if c >= NCH {
            return;
        }
        let ch = &mut self.ch[c];
        ch.link_pending = false;
        ch.sts |= TEIF;
        ch.esr = ESR_TELD; // TED=0: the link-data read side
        ch.inflight = false;
        if ch.cr & CR_TEIE != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(MDMA_IRQ);
        }
    }

    /// Hardware-request start for channel c (the requesting peripheral
    /// via the DMAMUX-less harness seam — see module doc). Declines
    /// (false, nothing staged) when EN=0, a block is already in
    /// flight, a link fetch is pending, SWRM=1 (HW ignored), or the
    /// TSEL source does not match (checked only when `tsel` is given).
    /// The MAR/MDR acknowledge write is not performed (documented).
    fn hw_request(&mut self, sys: &System, c: usize, tsel: Option<u32>) -> bool {
        if c >= NCH {
            return false;
        }
        {
            let ch = &self.ch[c];
            if ch.cr & CR_EN == 0 || ch.inflight || ch.link_pending {
                return false;
            }
            if ch.tcr & TCR_SWRM != 0 {
                return false;
            }
            if let Some(t) = tsel {
                if ch.tbr & 0x3F != t {
                    return false;
                }
            }
        }
        self.ch[c].sts &= !(TEIF | CTCIF | BRTIF | BTIF | TCIF);
        self.ch[c].await_req = false;
        self.start_block(sys, c)
    }
}

/// Apply a fetched descriptor to channel c of the MDMA block in `sys`
/// (the System drain's callback; slot-scan like can_inject).
pub fn mdma_apply_link_desc(sys: &System, c: usize, w: &[u32; 9]) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(m) = b.as_any_mut().downcast_mut::<Mdma>() {
            m.apply_descriptor(sys, c, w);
            return;
        }
    }
}

/// Latch the link-data error for channel c (descriptor read failed).
pub fn mdma_link_fetch_failed(sys: &System, c: usize) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(m) = b.as_any_mut().downcast_mut::<Mdma>() {
            m.link_fetch_failed(sys, c);
            return;
        }
    }
}

/// Harness = the requesting peripheral: assert a hardware DMA request
/// on MDMA `channel` (its TSEL-selected source fired). Returns true
/// iff a block was staged. No request fabric exists between
/// peripherals — this seam IS the mux (see module doc).
pub fn mdma_trigger(sys: &System, channel: usize) -> bool {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(m) = b.as_any_mut().downcast_mut::<Mdma>() {
            return m.hw_request(sys, channel, None);
        }
    }
    false
}

/// As `mdma_trigger`, but only fires when `tsel` equals the channel's
/// programmed TBR.TSEL — the TSEL decode pin for mux-style harnesses.
pub fn mdma_trigger_source(sys: &System, channel: usize, tsel: u32) -> bool {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(m) = b.as_any_mut().downcast_mut::<Mdma>() {
            return m.hw_request(sys, channel, Some(tsel));
        }
    }
    false
}

impl Peripheral for Mdma {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => {
                // GISR0: per-channel GIF = any latched ISR flag.
                self.ch.iter().enumerate().fold(0u32, |v, (c, ch)| {
                    v | (((ch.sts & 0x1F) != 0) as u32) << c
                })
            }
            _ if offset >= 0x40 => {
                let rel = offset - 0x40;
                let c = (rel / 0x40) as usize;
                let o = rel % 0x40;
                if c >= NCH {
                    return 0;
                }
                if o == 0x00 {
                    // Latch any completion first (may restage a repeat
                    // block), then compose: CRQA reflects the restaged
                    // in-flight state.
                    self.latch(sys, c);
                }
                let ch = &self.ch[c];
                match o {
                    0x00 => ch.sts | if ch.inflight { CRQA } else { 0 },
                    0x04 => 0, // IFCR write-only
                    0x08 => ch.esr,
                    0x0C => ch.cr,
                    0x10 => ch.tcr,
                    0x14 => ch.bndtr,
                    0x18 => ch.sar,
                    0x1C => ch.dar,
                    0x20 => ch.brur,
                    0x24 => ch.lar,
                    0x28 => ch.tbr,
                    0x30 => ch.mar,
                    0x34 => ch.mdr,
                    _ => 0,
                }
            }
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {} // GISR0 read-only
            _ if offset >= 0x40 => {
                let rel = offset - 0x40;
                let c = (rel / 0x40) as usize;
                let o = rel % 0x40;
                if c >= NCH {
                    return;
                }
                // MAR is the HW-request handshake register: always stores.
                if o == 0x30 {
                    self.ch[c].mar = value;
                    return;
                }
                if o == 0x04 {
                    // IFCR w1c [4:0]; CTEIF also clears ESR error bits.
                    let ch = &mut self.ch[c];
                    ch.sts &= !(value & 0x1F);
                    if value & TEIF != 0 {
                        ch.esr = 0;
                    }
                    return;
                }
                if o == 0x00 || o == 0x08 {
                    return; // ISR/ESR read-only
                }
                if o == 0x0C {
                    // CR always stores (masked; SWRQ is transient).
                    // A SWRQ with EN starts a block — unless a
                    // linked-list fetch is still queued (the descriptor
                    // load, not the stale regs, must stage the next
                    // block). The borrow is scoped so start_block can
                    // re-borrow self afterwards.
                    let mut start = false;
                    {
                        let want_swrq = value & CR_SWRQ != 0;
                        let ch = &mut self.ch[c];
                        ch.cr = value & CR_MASK;
                        if want_swrq && ch.cr & CR_EN != 0 && !ch.link_pending {
                            ch.sts &= !(TEIF | CTCIF | BRTIF | BTIF | TCIF);
                            ch.await_req = false;
                            start = true;
                        }
                    }
                    if start {
                        self.start_block(sys, c);
                    }
                    return;
                }
                let ch = &mut self.ch[c];
                if ch.cr & CR_EN != 0 {
                    return; // protected while EN (RM0433)
                }
                match o {
                    0x10 => ch.tcr = value,
                    0x14 => ch.bndtr = value,
                    0x18 => ch.sar = value,
                    0x1C => ch.dar = value,
                    0x20 => ch.brur = value,
                    0x24 => ch.lar = value,
                    0x28 => ch.tbr = value & 0x3_003F,
                    0x34 => ch.mdr = value,
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    fn mdma() -> (std::rc::Rc<System>, Box<dyn Peripheral>) {
        (test_dummy_system(), Mdma::new("MDMA").unwrap())
    }

    fn ch_base(c: u32) -> u32 {
        0x40 + c * 0x40
    }

    #[test]
    fn reset_and_config_readback() {
        let (sys, mut m) = mdma();
        assert_eq!(m.read(&sys, 0x00), 0, "GISR0 reset 0");
        assert_eq!(m.read(&sys, ch_base(0) + 0x14), 0, "BNDTR reset 0");
        // Ch0 word mode config stores read back (EN=0).
        m.write(&sys, ch_base(0) + 0x18, 0x2000_0100); // SAR
        m.write(&sys, ch_base(0) + 0x1C, 0x2000_0200); // DAR
        m.write(&sys, ch_base(0) + 0x10, 0x0000_00AA); // TCR
        m.write(&sys, ch_base(0) + 0x14, 0x0000_001F); // BNDTR=32 bytes
        assert_eq!(m.read(&sys, ch_base(0) + 0x18), 0x2000_0100);
        assert_eq!(m.read(&sys, ch_base(0) + 0x1C), 0x2000_0200);
        assert_eq!(m.read(&sys, ch_base(0) + 0x10), 0xAA);
        assert_eq!(m.read(&sys, ch_base(0) + 0x14), 0x1F);
        // Ch15 (last) SRWQ-less config at the far end of the block.
        m.write(&sys, ch_base(15) + 0x18, 0x2400_0000);
        assert_eq!(m.read(&sys, ch_base(15) + 0x18), 0x2400_0000, "C15 SAR");
        assert_eq!(m.read(&sys, ch_base(15) + 0x34), 0, "C15 MDR reset");
    }

    #[test]
    fn swrq_stages_memcopy_fields() {
        let (sys, mut m) = mdma();
        m.write(&sys, ch_base(0) + 0x18, 0x2000_0100);
        m.write(&sys, ch_base(0) + 0x1C, 0x2000_0200);
        m.write(&sys, ch_base(0) + 0x14, 15); // BNDT: 16 bytes, byte mode
        m.write(&sys, ch_base(0) + 0x0C, 1 | (1 << 5) | (1 << 16)); // EN|TCIE|SWRQ
        assert_eq!(sys.pending_dma_count(), 1, "SWRQ stages one block");
        let t = sys.take_pending_dma_transfer(0).expect("staged");
        assert_eq!(t.direction, DmaDir::MemCopy);
        assert_eq!(t.dma_name, "MDMA");
        assert_eq!(t.stream_idx, SLOT);
        assert_eq!((t.src, t.dst, t.size), (0x2000_0100, 0x2000_0200, 16));
        assert!(!t.peripheral);
        // CRQA reads active while in flight; EN stays set pre-completion.
        let isr = m.read(&sys, ch_base(0));
        assert_ne!(isr & CRQA, 0, "CRQA active in flight, isr={isr:#x}");
        assert_eq!(isr & TCIF, 0, "no TCIF before completion");
    }

    #[test]
    fn completion_flags_irq_and_ifcr() {
        let (sys, mut m) = mdma();
        m.write(&sys, ch_base(2) + 0x18, 0x2000_0100);
        m.write(&sys, ch_base(2) + 0x1C, 0x2000_0200);
        m.write(&sys, ch_base(2) + 0x14, 7);
        m.write(&sys, ch_base(2) + 0x0C, 1 | (1 << 5) | (1 << 16)); // EN|TCIE|SWRQ
        let _ = sys.take_pending_dma_transfer(0);
        sys.mark_dma_completed(SLOT + 2, true);
        assert!(sys.p.nvic.borrow().irq_pending(MDMA_IRQ), "TCIE pends IRQ122 at completion");
        let isr = m.read(&sys, ch_base(2));
        assert_ne!(isr & TCIF, 0, "TCIF latched, isr={isr:#x}");
        assert_ne!(isr & BTIF, 0, "BTIF latched");
        assert_ne!(isr & CTCIF, 0, "CTCIF latched (single block)");
        assert_eq!(isr & CRQA, 0, "CRQA clear after completion");
        assert_eq!(m.read(&sys, ch_base(2) + 0x0C) & 1, 0, "EN auto-cleared");
        assert_eq!(m.read(&sys, 0x00) & (1 << 2), 1 << 2, "GISR0 GIF2 set");
        // SAR/DAR advanced by the block (SINC/DINC = increment).
        assert_eq!(m.read(&sys, ch_base(2) + 0x18), 0x2000_0108);
        assert_eq!(m.read(&sys, ch_base(2) + 0x1C), 0x2000_0208);
        // IFCR w1c: CCTCIF clears CTCIF alone; CLTCIF clears TCIF.
        m.write(&sys, ch_base(2) + 0x04, 1 << 1);
        let isr = m.read(&sys, ch_base(2));
        assert_eq!(isr & CTCIF, 0, "CTCIF cleared");
        assert_ne!(isr & TCIF, 0, "TCIF survives");
        m.write(&sys, ch_base(2) + 0x04, 1 << 4);
        assert_eq!(m.read(&sys, ch_base(2)) & TCIF, 0, "TCIF cleared");
        assert_eq!(m.read(&sys, 0x00) & (1 << 2), 1 << 2, "GIF2 stays: BTIF still latched");
        m.write(&sys, ch_base(2) + 0x04, 1 << 3);
        assert_eq!(m.read(&sys, ch_base(2) + 0x00) & BTIF, 0, "BTIF cleared");
        assert_eq!(m.read(&sys, 0x00) & (1 << 2), 0, "GIF2 clear when all flags clear");
    }

    #[test]
    fn block_repeat_restages_next_block() {
        let (sys, mut m) = mdma();
        m.write(&sys, ch_base(1) + 0x18, 0x2000_0100);
        m.write(&sys, ch_base(1) + 0x1C, 0x2000_0200);
        m.write(&sys, ch_base(1) + 0x14, 7 | (1 << 20)); // BNDT=8B, BRC=1
        m.write(&sys, ch_base(1) + 0x0C, 1 | (1 << 16)); // EN|SWRQ
        let t = sys.take_pending_dma_transfer(0).expect("block 0");
        assert_eq!(t.size, 8);
        sys.mark_dma_completed(SLOT + 1, true);
        let isr = m.read(&sys, ch_base(1));
        assert_ne!(isr & BRTIF, 0, "BRTIF on repeat completion, isr={isr:#x}");
        assert_eq!(isr & CTCIF, 0, "not channel-complete yet");
        assert_eq!(m.read(&sys, ch_base(1) + 0x14) >> 20, 0, "BRC decremented to 0");
        assert_eq!(m.read(&sys, ch_base(1) + 0x18), 0x2000_0108, "SAR advanced");
        assert_eq!(sys.pending_dma_count(), 1, "next block restaged");
        let t2 = sys.take_pending_dma_transfer(0).expect("block 1");
        assert_eq!((t2.src, t2.dst), (0x2000_0108, 0x2000_0208));
        sys.mark_dma_completed(SLOT + 1, true);
        let isr = m.read(&sys, ch_base(1));
        assert_ne!(isr & CTCIF, 0, "CTCIF at final repeat");
        assert_eq!(m.read(&sys, ch_base(1) + 0x0C) & 1, 0, "EN cleared at end");
        assert_eq!(sys.pending_dma_count(), 0, "no third block staged");
    }

    #[test]
    fn alignment_error_latches_teif_esr_no_stage() {
        let (sys, mut m) = mdma();
        m.write(&sys, ch_base(0) + 0x18, 0x2000_0101); // odd SAR
        m.write(&sys, ch_base(0) + 0x1C, 0x2000_0200);
        m.write(&sys, ch_base(0) + 0x10, (2 << 4) | (2 << 6)); // word/word
        m.write(&sys, ch_base(0) + 0x14, 15);
        m.write(&sys, ch_base(0) + 0x0C, 1 | (1 << 1) | (1 << 16)); // EN|TEIE|SWRQ
        assert_eq!(sys.pending_dma_count(), 0, "nothing staged on ASE");
        let isr = m.read(&sys, ch_base(0));
        assert_ne!(isr & TEIF, 0, "TEIF latched, isr={isr:#x}");
        let esr = m.read(&sys, ch_base(0) + 0x08);
        assert_ne!(esr & ESR_ASE, 0, "ESR ASE, esr={esr:#x}");
        assert_ne!(esr & ESR_TED, 0, "ESR TED (source side)");
        assert!(sys.p.nvic.borrow().irq_pending(MDMA_IRQ), "TEIE pends IRQ122");
        m.write(&sys, ch_base(0) + 0x04, TEIF);
        assert_eq!(m.read(&sys, ch_base(0) + 0x08), 0, "CTEIF clears ESR");
    }

    #[test]
    fn peripheral_source_stages_read_transfer() {
        let (sys, mut m) = mdma();
        m.write(&sys, ch_base(3) + 0x18, 0x4002_1004); // SAR = USART1 DR-ish
        m.write(&sys, ch_base(3) + 0x1C, 0x2400_0000); // DAR = AXI SRAM
        m.write(&sys, ch_base(3) + 0x28, 1 << 16);     // TBR SBUS=1
        m.write(&sys, ch_base(3) + 0x10, (1 << 4));    // SSIZE=half, SINC=inc
        m.write(&sys, ch_base(3) + 0x14, 31);          // 32 bytes
        m.write(&sys, ch_base(3) + 0x0C, 1 | (1 << 16));
        let t = sys.take_pending_dma_transfer(0).expect("staged");
        assert_eq!(t.direction, DmaDir::Read);
        assert!(t.peripheral);
        assert_eq!(t.peri_addr, 0x4002_1004);
        assert_eq!(t.dst, 0x2400_0000);
        assert_eq!(t.p_size, 2, "halfword source chunks");
        assert!(t.pinc, "SINC=increment walks the peripheral");
        assert_eq!(t.stream_idx, SLOT + 3);
    }

    #[test]
    fn config_protected_while_enabled() {
        let (sys, mut m) = mdma();
        m.write(&sys, ch_base(0) + 0x18, 0x2000_0100);
        m.write(&sys, ch_base(0) + 0x1C, 0x2000_0200);
        m.write(&sys, ch_base(0) + 0x14, 7);
        m.write(&sys, ch_base(0) + 0x0C, 1 | (1 << 16)); // EN|SWRQ (in flight)
        m.write(&sys, ch_base(0) + 0x18, 0xDEAD_BEEF);   // SAR while EN: ignored
        assert_eq!(m.read(&sys, ch_base(0) + 0x18), 0x2000_0100, "SAR frozen while EN");
    }

    // --- linked-list + HW-request lane. These drive the MDMA slot
    // inside sys.p (the free-fn seams scan slots; a standalone
    // instance would be a different block). ---

    fn wr(sys: &System, off: u32, v: u32) {
        sys.p.write(sys, MDMA_BASE + off, 4, v);
    }
    fn rd(sys: &System, off: u32) -> u32 {
        sys.p.read(sys, MDMA_BASE + off, 4)
    }
    fn desc(w: [u32; 9]) -> [u8; 36] {
        let mut b = [0u8; 36];
        for i in 0..9 {
            b[i * 4..i * 4 + 4].copy_from_slice(&w[i].to_le_bytes());
        }
        b
    }
    fn reader(ram: &std::collections::HashMap<u32, [u8; 36]>) -> impl Fn(u32, &mut [u8]) -> bool + '_ {
        move |addr, buf| match ram.get(&addr) {
            Some(d) => {
                buf.copy_from_slice(d);
                true
            }
            None => false,
        }
    }

    #[test]
    fn linked_list_chain_of_two_executes_in_order() {
        let sys = test_dummy_system();
        let b = ch_base(0);
        const DESC1: u32 = 0x2000_3000;
        const DESC2: u32 = 0x2000_4100; // across a gap from DESC1
        let mut ram = std::collections::HashMap::new();
        // desc1: block2 0x20001100 -> 0x20002100, 8B, LAR=DESC2.
        ram.insert(DESC1, desc([TCR_SWRM, 7, 0x2000_1100, 0x2000_2100, 0, DESC2, 0, 0, 0]));
        // desc2: block3 0x20001200 -> 0x20002200, 4B, LAR=0 (chain end).
        ram.insert(DESC2, desc([TCR_SWRM, 3, 0x2000_1200, 0x2000_2200, 0, 0, 0, 0, 0]));
        // Initial regs (block1): 0x20001000 -> 0x20002000, 8B, LAR=DESC1.
        wr(&sys, b + 0x18, 0x2000_1000);
        wr(&sys, b + 0x1C, 0x2000_2000);
        wr(&sys, b + 0x10, TCR_SWRM);
        wr(&sys, b + 0x14, 7);
        wr(&sys, b + 0x24, DESC1);
        wr(&sys, b + 0x0C, 1 | (1 << 16)); // EN|SWRQ
        let t0 = sys.take_pending_dma_transfer(0).expect("block1 staged");
        assert_eq!((t0.src, t0.dst, t0.size), (0x2000_1000, 0x2000_2000, 8));
        sys.mark_dma_completed(SLOT, true);
        // ISR-read latch: BTIF set, CTCIF NOT (mid-chain), fetch queued.
        let isr = rd(&sys, b);
        assert_ne!(isr & BTIF, 0, "BTIF after block1, isr={isr:#x}");
        assert_eq!(isr & CTCIF, 0, "no CTCIF mid-chain");
        assert_eq!(sys.mdma_link_fetch_count(), 1, "descriptor fetch queued");
        assert_eq!(sys.pending_dma_count(), 0, "next block waits for the fetch");
        // Memory-owner drain: desc1 loads regs and stages block2.
        assert_eq!(sys.drain_mdma_link_fetches_with(reader(&ram)), 1);
        assert_eq!(rd(&sys, b + 0x18), 0x2000_1100, "SAR from desc1");
        assert_eq!(rd(&sys, b + 0x1C), 0x2000_2100, "DAR from desc1");
        assert_eq!(rd(&sys, b + 0x24), DESC2, "LAR chained across the gap");
        assert_eq!(sys.mdma_link_fetch_count(), 0);
        let t1 = sys.take_pending_dma_transfer(0).expect("block2 staged");
        assert_eq!((t1.src, t1.dst, t1.size), (0x2000_1100, 0x2000_2100, 8), "block2 in order");
        sys.mark_dma_completed(SLOT, true);
        let isr = rd(&sys, b);
        assert_eq!(isr & CTCIF, 0, "CTCIF only at chain end");
        assert_eq!(sys.mdma_link_fetch_count(), 1, "second fetch queued");
        assert_eq!(sys.drain_mdma_link_fetches_with(reader(&ram)), 1);
        assert_eq!(rd(&sys, b + 0x18), 0x2000_1200, "SAR from desc2");
        let t2 = sys.take_pending_dma_transfer(0).expect("block3 staged");
        assert_eq!((t2.src, t2.dst, t2.size), (0x2000_1200, 0x2000_2200, 4));
        sys.mark_dma_completed(SLOT, true);
        let isr = rd(&sys, b);
        assert_ne!(isr & CTCIF, 0, "CTCIF at chain end, isr={isr:#x}");
        assert_eq!(rd(&sys, b + 0x0C) & 1, 0, "EN cleared at chain end");
        assert_eq!(sys.mdma_link_fetch_count(), 0, "no fetch at chain end");
        assert_eq!(sys.pending_dma_count(), 0, "no fourth block");
    }

    #[test]
    fn linked_list_fetch_failure_latches_teld() {
        let sys = test_dummy_system();
        let b = ch_base(0);
        wr(&sys, b + 0x18, 0x2000_1000);
        wr(&sys, b + 0x1C, 0x2000_2000);
        wr(&sys, b + 0x14, 7);
        wr(&sys, b + 0x24, 0x2000_9000); // descriptor nowhere in RAM
        wr(&sys, b + 0x0C, 1 | (1 << 1) | (1 << 16)); // EN|TEIE|SWRQ
        let _ = sys.take_pending_dma_transfer(0);
        sys.mark_dma_completed(SLOT, true);
        let isr = rd(&sys, b);
        assert_eq!(isr & CTCIF, 0, "fetch pending, not complete");
        assert_eq!(sys.drain_mdma_link_fetches_with(|_, _| false), 1);
        let esr = rd(&sys, b + 0x08);
        assert_ne!(esr & ESR_TELD, 0, "ESR TELD, esr={esr:#x}");
        assert_eq!(esr & ESR_ASE, 0, "no ASE on a fetch failure");
        let isr = rd(&sys, b);
        assert_ne!(isr & TEIF, 0, "TEIF latched");
        assert_eq!(isr & CTCIF, 0);
        assert_eq!(sys.pending_dma_count(), 0, "nothing staged on fetch failure");
        assert!(sys.p.nvic.borrow().irq_pending(MDMA_IRQ), "TEIE pends IRQ122");
    }

    #[test]
    fn linked_list_descriptor_alignment_error_stages_nothing() {
        let sys = test_dummy_system();
        let b = ch_base(0);
        const DESC1: u32 = 0x2000_3000;
        let mut ram = std::collections::HashMap::new();
        // Word-sized source with an odd SAR in the descriptor.
        ram.insert(DESC1, desc([TCR_SWRM | (2 << 4), 7, 0x2000_1101, 0x2000_2100, 0, 0, 0, 0, 0]));
        wr(&sys, b + 0x18, 0x2000_1000);
        wr(&sys, b + 0x1C, 0x2000_2000);
        wr(&sys, b + 0x14, 7);
        wr(&sys, b + 0x24, DESC1);
        wr(&sys, b + 0x0C, 1 | (1 << 16));
        let _ = sys.take_pending_dma_transfer(0);
        sys.mark_dma_completed(SLOT, true);
        let _ = rd(&sys, b); // latch queues the fetch
        assert_eq!(sys.drain_mdma_link_fetches_with(reader(&ram)), 1);
        assert_eq!(sys.pending_dma_count(), 0, "ASE descriptor stages nothing");
        let isr = rd(&sys, b);
        assert_ne!(isr & TEIF, 0, "TEIF on descriptor ASE, isr={isr:#x}");
        assert_ne!(rd(&sys, b + 0x08) & ESR_ASE, 0, "ESR ASE");
    }

    #[test]
    fn linked_list_hw_mode_parks_until_trigger() {
        let sys = test_dummy_system();
        let b = ch_base(0);
        const DESC1: u32 = 0x2000_3000;
        let mut ram = std::collections::HashMap::new();
        // Descriptor TCR=0: SWRM=0 (HW), TRGM=0 -> loaded block parks.
        ram.insert(DESC1, desc([0, 3, 0x2000_1100, 0x2000_2100, 0, 0, 0, 0, 0]));
        wr(&sys, b + 0x18, 0x2000_1000);
        wr(&sys, b + 0x1C, 0x2000_2000);
        wr(&sys, b + 0x14, 7);
        wr(&sys, b + 0x24, DESC1);
        wr(&sys, b + 0x0C, 1 | (1 << 16)); // EN|SWRQ starts block1
        let _ = sys.take_pending_dma_transfer(0);
        sys.mark_dma_completed(SLOT, true);
        let _ = rd(&sys, b);
        assert_eq!(sys.drain_mdma_link_fetches_with(reader(&ram)), 1);
        assert_eq!(rd(&sys, b + 0x18), 0x2000_1100, "descriptor regs loaded");
        assert_eq!(sys.pending_dma_count(), 0, "HW-mode loaded block parks");
        assert!(mdma_trigger(&sys, 0), "HW request releases the parked block");
        let t = sys.take_pending_dma_transfer(0).expect("parked block staged");
        assert_eq!((t.src, t.dst, t.size), (0x2000_1100, 0x2000_2100, 4));
    }

    #[test]
    fn hw_trigger_stages_and_tsel_decodes() {
        let sys = test_dummy_system();
        let b1 = ch_base(1);
        wr(&sys, b1 + 0x18, 0x2000_1000); // SAR
        wr(&sys, b1 + 0x1C, 0x2000_2000); // DAR
        wr(&sys, b1 + 0x10, 0); // TCR: SWRM=0 (HW), TRGM=0
        wr(&sys, b1 + 0x28, 5); // TBR.TSEL=5
        wr(&sys, b1 + 0x14, 7); // BNDT 8B
        wr(&sys, b1 + 0x0C, 1 | (1 << 5)); // EN|TCIE, no SWRQ
        assert_eq!(sys.pending_dma_count(), 0, "EN alone stages nothing in HW mode");
        assert!(!mdma_trigger_source(&sys, 1, 4), "wrong TSEL source declines");
        assert_eq!(sys.pending_dma_count(), 0);
        assert!(mdma_trigger_source(&sys, 1, 5), "matching TSEL fires");
        let t = sys.take_pending_dma_transfer(0).expect("HW block staged");
        assert_eq!((t.direction, t.stream_idx), (DmaDir::MemCopy, SLOT + 1));
        assert_eq!((t.src, t.dst, t.size), (0x2000_1000, 0x2000_2000, 8));
        assert!(!mdma_trigger(&sys, 1), "busy channel declines a second request");
        sys.mark_dma_completed(SLOT + 1, true);
        let isr = rd(&sys, b1);
        assert_ne!(isr & CTCIF, 0, "single HW block completes the channel");
        assert!(!mdma_trigger(&sys, 1), "EN cleared at completion: trigger declines");
        // SWRM=1 ignores HW requests entirely.
        let b2 = ch_base(2);
        wr(&sys, b2 + 0x18, 0x2000_1000);
        wr(&sys, b2 + 0x1C, 0x2000_2000);
        wr(&sys, b2 + 0x10, TCR_SWRM);
        wr(&sys, b2 + 0x14, 7);
        wr(&sys, b2 + 0x0C, 1);
        assert!(!mdma_trigger(&sys, 2), "SWRM=1 ignores HW requests");
        assert_eq!(sys.pending_dma_count(), 0);
    }

    #[test]
    fn pack_transform_modes_exact() {
        // Mode 1 pack: 5 bytes -> two LE words, tail zero-padded.
        assert_eq!(
            pack_block(&[1, 2, 3, 4, 5], 1, 4, 1),
            vec![1, 2, 3, 4, 5, 0, 0, 0],
            "PKE pack byte->word"
        );
        // Mode 1 unpack: word -> low halfword per element.
        assert_eq!(
            pack_block(&[0xDD, 0xCC, 0xBB, 0xAA, 0x78, 0x56, 0x34, 0x12], 4, 2, 1),
            vec![0xDD, 0xCC, 0x78, 0x56],
            "PKE unpack word->half truncates"
        );
        // Mode 2 right zero-pad: half 0x8001 -> word 0x00008001.
        assert_eq!(
            pack_block(&[0x01, 0x80], 2, 4, 2),
            vec![0x01, 0x80, 0x00, 0x00],
            "PAM=00 zero-extend"
        );
        // Mode 3 right signed: half 0x8001 -> word 0xFFFF8001.
        assert_eq!(
            pack_block(&[0x01, 0x80], 2, 4, 3),
            vec![0x01, 0x80, 0xFF, 0xFF],
            "PAM=01 sign-extend"
        );
        // Mode 4 left: byte 0xAB -> word 0xAB000000.
        assert_eq!(
            pack_block(&[0xAB], 1, 4, 4),
            vec![0x00, 0x00, 0x00, 0xAB],
            "PAM=10 left-align"
        );
        // Mode 4 left-truncate (SSIZE>DSIZE): word 0xAABBCCDD -> 0xAABB.
        assert_eq!(
            pack_block(&[0xDD, 0xCC, 0xBB, 0xAA], 4, 2, 4),
            vec![0xBB, 0xAA],
            "PAM=10 keeps high bytes when truncating"
        );
        // Mode 0 identity; dst_len agrees with the transform output.
        assert_eq!(pack_block(&[9, 8, 7], 1, 4, 0), vec![9, 8, 7]);
        assert_eq!(pack_dst_len(5, 1, 4, 1), 8);
        assert_eq!(pack_dst_len(8, 4, 2, 1), 4);
        assert_eq!(pack_dst_len(4, 2, 4, 3), 8);
        assert_eq!(pack_dst_len(7, 1, 4, 0), 7);
    }

    #[test]
    fn pke_pack_stages_and_advances_packed_dar() {
        let (sys, mut m) = mdma();
        m.write(&sys, ch_base(0) + 0x18, 0x2000_0100);
        m.write(&sys, ch_base(0) + 0x1C, 0x2000_0200);
        // TCR: SSIZE=byte(0), DSIZE=word(2<<6), PKE=1, SINC/DINC=inc.
        m.write(&sys, ch_base(0) + 0x10, (2 << 6) | (1 << 25));
        m.write(&sys, ch_base(0) + 0x14, 4); // BNDT: 5 source bytes
        m.write(&sys, ch_base(0) + 0x0C, 1 | (1 << 16));
        let t = sys.take_pending_dma_transfer(0).expect("staged");
        assert_eq!(t.pack_mode, 1, "PKE decodes to pack mode 1");
        assert_eq!(t.d_size, 4, "destination width carried");
        assert_eq!(t.size, 5, "size stays the source byte count");
        assert_eq!(t.to_u32_vec().len(), 25, "JS vector grew append-only (12..14 = mdma2 stride/endian, 15..24 = concurrent GPDMA lane)");
        sys.mark_dma_completed(SLOT, true);
        let _ = m.read(&sys, ch_base(0)); // latch
        assert_eq!(m.read(&sys, ch_base(0) + 0x18), 0x2000_0105, "SAR += source bytes");
        assert_eq!(m.read(&sys, ch_base(0) + 0x1C), 0x2000_0208, "DAR += packed words (2x4)");
    }

    #[test]
    fn pam_pad_modes_stage_and_advance_per_element() {
        let (sys, mut m) = mdma();
        // PAM=01 signed, SSIZE=half, DSIZE=word: 4 src bytes -> 8 dst.
        m.write(&sys, ch_base(1) + 0x18, 0x2000_0100);
        m.write(&sys, ch_base(1) + 0x1C, 0x2000_0200);
        m.write(&sys, ch_base(1) + 0x10, (1 << 4) | (2 << 6) | (1 << 26));
        m.write(&sys, ch_base(1) + 0x14, 3);
        m.write(&sys, ch_base(1) + 0x0C, 1 | (1 << 16));
        let t = sys.take_pending_dma_transfer(0).expect("signed staged");
        assert_eq!(t.pack_mode, 3, "PAM=01 decodes to sign-extend mode");
        sys.mark_dma_completed(SLOT + 1, true);
        let _ = m.read(&sys, ch_base(1));
        assert_eq!(m.read(&sys, ch_base(1) + 0x1C), 0x2000_0208, "DAR += 2 dst words");
        // PAM=10 left, SSIZE=byte, DSIZE=word.
        m.write(&sys, ch_base(2) + 0x18, 0x2000_0100);
        m.write(&sys, ch_base(2) + 0x1C, 0x2000_0200);
        m.write(&sys, ch_base(2) + 0x10, (2 << 6) | (2 << 26));
        m.write(&sys, ch_base(2) + 0x14, 3);
        m.write(&sys, ch_base(2) + 0x0C, 1 | (1 << 16));
        let t = sys.take_pending_dma_transfer(0).expect("left staged");
        assert_eq!(t.pack_mode, 4, "PAM=10 decodes to left-align mode");
        // Packing composes with an increment offset (mdma2; the old
        // decline-while-offset pin is superseded): PKE + SINCOS=1 with
        // SINC=00 (silicon fixed) stages pack mode 1 with src stride 0.
        m.write(&sys, ch_base(3) + 0x18, 0x2000_0100);
        m.write(&sys, ch_base(3) + 0x1C, 0x2000_0200);
        m.write(&sys, ch_base(3) + 0x10, (2 << 6) | (1 << 25) | (1 << 8)); // PKE + SINCOS=1
        m.write(&sys, ch_base(3) + 0x14, 3);
        m.write(&sys, ch_base(3) + 0x0C, 1 | (1 << 16));
        let t = sys.take_pending_dma_transfer(0).expect("offset+pack staged");
        assert_eq!(t.pack_mode, 1, "packing composes with offset mode");
        assert_eq!(t.d_size, 4);
        assert_eq!(t.strided_flags & 1, 1, "explicit source offset stages strided");
        assert_eq!(t.src_stride, 0, "SINC=00 fixed: stride 0");
    }

    #[test]
    fn stride_decode_table() {
        // Silicon modes: 10 inc, 11 dec, step = SINCOS size.
        assert_eq!(stride_of(2, 0, 4), 1, "INC_BYTE");
        assert_eq!(stride_of(2, 1, 4), 2, "INC_HALFWORD");
        assert_eq!(stride_of(2, 2, 4), 4, "INC_WORD");
        assert_eq!(stride_of(2, 3, 1), 8, "INC_DOUBLEWORD independent of elem");
        assert_eq!(stride_of(3, 2, 4), -4, "DEC_WORD");
        assert_eq!(stride_of(3, 3, 2), -8, "DEC_DOUBLEWORD");
        assert_eq!(stride_of(0, 2, 4), 0, "fixed: offset meaningless");
        assert_eq!(stride_of(1, 2, 4), 0, "reserved 01: fixed (documented)");
        assert_eq!(stride_of(0, 0, 4), 4, "legacy shim: bare config increments by elem");
    }

    #[test]
    fn endian_transform_exact() {
        // BEX on halfwords: [AA BB CC DD] -> [BB AA DD CC]
        assert_eq!(endian_block(&[0xAA, 0xBB, 0xCC, 0xDD], 2, 1), vec![0xBB, 0xAA, 0xDD, 0xCC]);
        // HEX on words: 0x11223344 -> 0x33441122 (bytes 44 33 22 11 -> 22 11 44 33)
        assert_eq!(endian_block(&[0x44, 0x33, 0x22, 0x11], 4, 2), vec![0x22, 0x11, 0x44, 0x33]);
        // WEX on dword: swap words
        assert_eq!(
            endian_block(&[1, 2, 3, 4, 5, 6, 7, 8], 8, 4),
            vec![5, 6, 7, 8, 1, 2, 3, 4]
        );
        // BEX|HEX|WEX on dword = full reversal
        assert_eq!(
            endian_block(&[1, 2, 3, 4, 5, 6, 7, 8], 8, 7),
            vec![8, 7, 6, 5, 4, 3, 2, 1]
        );
        // BEX on word width: swaps within each halfword only
        assert_eq!(endian_block(&[1, 2, 3, 4], 4, 1), vec![2, 1, 4, 3]);
        // HEX gated off below word width by stage; helper guards tail:
        // 2-byte tail with HEX (bit2 >= len) keeps bytes.
        assert_eq!(endian_block(&[9, 8], 4, 2), vec![9, 8]);
        // Mask 0 identity.
        assert_eq!(endian_block(&[1, 2, 3], 4, 0), vec![1, 2, 3]);
    }

    #[test]
    fn stride_and_endian_stage_and_latch_advance() {
        let (sys, mut m) = mdma();
        // Ch0: decrementing source by word (SINC=3,SINCOS=2), word data,
        // HEX set. SAR advance = -4/elem x 4 elems (16 bytes).
        m.write(&sys, ch_base(0) + 0x18, 0x2000_010C);
        m.write(&sys, ch_base(0) + 0x1C, 0x2000_0200);
        m.write(&sys, ch_base(0) + 0x10, 3 | (2 << 2) | (2 << 4) | (2 << 6) | (2 << 8) | (2 << 10));
        m.write(&sys, ch_base(0) + 0x14, 15);
        m.write(&sys, ch_base(0) + 0x0C, 1 | (1 << 13) | (1 << 16)); // EN|HEX|SWRQ
        let t = sys.take_pending_dma_transfer(0).expect("dec staged");
        assert_eq!((t.src_stride, t.dst_stride), (-4, 4), "dec/inc strides");
        assert_eq!(t.strided_flags, 3, "both sides explicit");
        assert_eq!(t.endian_mask, 2, "HEX applies at DSIZE=word");
        assert_eq!(t.endian_width, 4);
        sys.mark_dma_completed(SLOT, true);
        let _ = m.read(&sys, ch_base(0));
        assert_eq!(m.read(&sys, ch_base(0) + 0x18), 0x2000_010C - 16, "SAR -= 4*4");
        assert_eq!(m.read(&sys, ch_base(0) + 0x1C), 0x2000_0200 + 16, "DAR += 4*4");
        // Ch1: BEX with DSIZE=byte is don't-care -> masked out at stage.
        m.write(&sys, ch_base(1) + 0x18, 0x2000_0100);
        m.write(&sys, ch_base(1) + 0x1C, 0x2000_0200);
        m.write(&sys, ch_base(1) + 0x10, 0); // byte/byte, bare config
        m.write(&sys, ch_base(1) + 0x14, 3);
        m.write(&sys, ch_base(1) + 0x0C, 1 | (7 << 12) | (1 << 16)); // EN|BEX|HEX|WEX|SWRQ
        let t = sys.take_pending_dma_transfer(0).expect("byte staged");
        assert_eq!(t.endian_mask, 0, "all exchanges don't-care at DSIZE=byte");
        assert_eq!(t.strided_flags, 0, "bare config: legacy flat");
        sys.mark_dma_completed(SLOT + 1, true);
        let _ = m.read(&sys, ch_base(1));
        assert_eq!(m.read(&sys, ch_base(1) + 0x18), 0x2000_0104, "legacy SAR += bytes");
    }

    #[test]
    fn names_claimed_exactly() {
        assert!(Mdma::new("MDMA").is_some());
        assert!(Mdma::new("DMA1").is_none());
        assert!(Mdma::new("MDMA1").is_none());
    }

    // Security snapshot (seatless engine: MDMA silicon has no SEC/PRIV
    // registers — H7 geom 0 in-tree): stage() inherits the CPU context
    // of the SWRQ write, so the GTZC-gated drain judges with the
    // stage-time master attrs, never the drain-time CPU ctx.
    #[test]
    fn stage_snapshots_inherited_security() {
        let (sys, mut m) = mdma();
        let stage = |m: &mut Box<dyn Peripheral>, c: u32| {
            m.write(&sys, ch_base(c) + 0x18, 0x2000_0100);
            m.write(&sys, ch_base(c) + 0x1C, 0x2000_0200);
            m.write(&sys, ch_base(c) + 0x14, 7);
            m.write(&sys, ch_base(c) + 0x0C, 1 | (1 << 16));
        };
        crate::system::set_current_secure(false);
        crate::system::set_cpu_context(false, false);
        stage(&mut m, 0);
        let t = sys.take_pending_dma_transfer(0).expect("staged NS");
        assert!(!t.src_secure && !t.dst_secure && !t.privileged,
            "NS+unpriv stage snapshots NS+unpriv");
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(false, false);
        stage(&mut m, 1);
        let t = sys.take_pending_dma_transfer(0).expect("staged S unpriv");
        assert!(t.src_secure && t.dst_secure && !t.privileged,
            "S+unpriv stage snapshots S+unpriv");
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
    }
}
