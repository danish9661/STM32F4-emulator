//! SPDIFRX (Sony/Philips Digital Interface receiver) — STM32F746 only
//! in this family set (absent from the F401/F407/F411/F429 SVDs).
//!
//! Registers from the STM32F746 SVD (`site/vendor/stm32f746.svd`,
//! peripheral `SPDIF_RX` @ 0x40004000, interrupt `SPDIFRX` = 97;
//! per-map seats via the mod.rs SVD override — F446 = 94, N657 = 152):
//!
//! | offset | name | reset | writable bits |
//! |--------|------|-------|---------------|
//! | 0x00   | CR   | 0     | SPDIFEN[1:0], RXDMAEN[2], RXSTEO[3], DRFMT[5:4], PMSK[6], VMSK[7], CUMSK[8], PTMSK[9], CBDMAEN[10], CHSEL[11], NBTR[13:12], WFA[14], INSEL[18:16] |
//! | 0x04   | IMR  | 0     | RXNEIE[0]..IFEIE[6] |
//! | 0x08   | SR   | 0     | RXNE[0], CBSY[1], PERR[2], OVR[3], SBD[4], SYNC[5], IFE[6], SERR[7], TOERR[8], WIDTH5[30:16] |
//! | 0x0C   | IFCR | 0     | write-only clear: PERRCF[2], OVRCF[3], SBDCF[4], SYNCDCF[5] (reads 0) |
//! | 0x10   | DR   | 0     | DR[23:0], PE[24], V[25], U[26], C[27], PT[29:28] |
//! | 0x14   | CSR  | 0     | USR[15:0], CS[23:16], SOB[24] |
//! | 0x18   | DIR  | 0     | THI[12:0], TLO[28:16] |
//!
//! Biphase-mark decoder (harness-fed bitstream):
//! - `spdifrx_feed_bits(bits, n)` appends line SAMPLES (2 per bit
//!   cell, bit 0 of the chunk first) to a bounded queue
//!   (`SAMPLE_QUEUE_CAP` = 8192 samples, drop-newest) and decodes
//!   immediately. Feed is dropped while CR.SPDIFEN == 0.
//! - BMC: a mid-cell transition decodes data 1, none decodes 0; a
//!   missing boundary transition (in sync) latches IFE (framing
//!   error) and drops the decoder back to hunt.
//! - Preambles are recognised in the decoded data-bit stream:
//!   X = 1110, Y = 1101, Z = 1111 (IEC 60958). A subframe is the
//!   preamble plus 28 bits: 24 audio bits (LSB first), V, U, C, P.
//!   Parity is even over the whole 32-bit subframe (preamble bits
//!   included, IEC 60958); a mismatch latches PERR (unless CR.PMSK
//!   masks it) and PE in DR, with the data still delivered — like
//!   silicon. PT encoding in DR[29:28]: X=0, Y=1, Z=2 (the SVD
//!   carries no enumerated values; this is the model's stated seat).
//! - On preamble detect SBD latches; after 3 consecutive complete
//!   subframes SYNC latches. Each completed subframe lands in DR
//!   with RXNE (a second subframe before a DR read overwrites DR
//!   and latches OVR). DR read returns the word and clears RXNE.
//! - CSR accumulation: each subframe's C bit shifts into CS[23:16]
//!   (last 8 C bits) and U bit into USR[15:0] (last 16 U bits);
//!   SOB follows the latest preamble (set on Z, clear on X/Y);
//!   CBSY sets per subframe and clears on CSR read.
//!
//! Honest limits (reasoned, not silent):
//! - Cell phase is taken from the feed alignment: a feed that starts
//!   mid-cell or loses a sample decodes garbage until the next
//!   preamble (silicon recovers clock phase from the transitions).
//!   The harness contract is sample-aligned chunks, which is how a
//!   captured S/PDIF stream is presented.
//! - WIDTH5 / DIR thresholds: no SPDIF_CLK domain exists in the
//!   model (the feed is discrete samples, not a clocked pin), so
//!   WIDTH5 reads 0 and DIR is storage only. FREQ-style rate reads
//!   have no source to measure against.
//! - RXSTEO / DRFMT width remapping: DR always presents the full
//!   24-bit sample with V/U/C/PT (DRFMT=24-bit layout); the 16-bit
//!   left-justified view is a guest-side shift, not a model mode.
//! - DMA requests (RXDMAEN/CBDMAEN) raise no DRQ: the DR is read by
//!   the guest (or the harness) exactly as on the polled path.
//!
//! Registration note: 0x40004000 is the F4 `I2S3ext` address in the
//! no-SVD (`new_wasm`) map, so this model is claimed from the SVD map
//! path only; the no-SVD map keeps I2S3ext there (see mod.rs).

use std::collections::VecDeque;

use crate::system::System;
use super::Peripheral;

/// SPDIFRX global IRQ default (F746/F7/H7 SVD seat 97). Per-map
/// seats come from the SVD census via `set_irq` in mod.rs from_svd:
/// F446 `SPDIF_Rx` = 94, N657 `SPDIFRX` = 152.
pub const SPDIFRX_IRQ: i32 = 97;

/// Sample queue cap (drop-newest past this; see module doc).
pub const SAMPLE_QUEUE_CAP: usize = 8192;

/// CR writable bits: INSEL[18:16] | bits 14..0.
const CR_MASK: u32 = (0x7 << 16) | 0x7FFF;
/// IMR writable bits 6..0.
const IMR_MASK: u32 = 0x7F;
/// SR status bits: WIDTH5[30:16] | bits 8..0.
const SR_MASK: u32 = (0x7FFF << 16) | 0x1FF;
/// IFCR writable bits 5..2 (PERRCF/OVRCF/SBDCF/SYNCDCF).
const IFCR_MASK: u32 = 0x3C;
/// DR writable bits 29..0.
const DR_MASK: u32 = 0x3FFF_FFFF;
/// CSR writable bits: SOB[24] | CS[23:16] | USR[15:0].
const CSR_MASK: u32 = (1 << 24) | 0xFF_FFFF;
/// DIR writable bits: TLO[28:16] | THI[12:0].
const DIR_MASK: u32 = (0x1FFF << 16) | 0x1FFF;

// SR bit positions
const SR_RXNE: u32 = 1 << 0;
const SR_CBSY: u32 = 1 << 1;
const SR_PERR: u32 = 1 << 2;
const SR_OVR: u32 = 1 << 3;
const SR_SBD: u32 = 1 << 4;
const SR_SYNC: u32 = 1 << 5;
const SR_IFE: u32 = 1 << 6;
// CR bit positions
const CR_SPDIFEN: u32 = 0x3;
const CR_PMSK: u32 = 1 << 6;
// DR PT encodings (model seat, see module doc)
const PT_X: u32 = 0;
const PT_Y: u32 = 1;
const PT_Z: u32 = 2;

#[derive(Default)]
pub struct SpdifRx {
    /// This instance's IRQ line (default 97; mod.rs SVD override
    /// re-seats per map: F446 = 94, N657 = 152).
    irq_num: i32,
    cr: u32,
    imr: u32,
    sr: u32,
    dr: u32,
    csr: u32,
    dir: u32,
    // Decoder state
    queue: VecDeque<u8>,
    dropped: u64,
    half: Option<u8>,
    last_second: Option<u8>,
    hunt: u32,
    in_sub: bool,
    sub_bits: [bool; 28],
    sub_n: usize,
    sub_ones: u32,
    preamble: u32,
    valid_streak: u32,
    csr_c: u8,
    csr_u: u16,
}

impl SpdifRx {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // "SPDIF_RX" is the F4 SVD name; H7 SVDs call it SPDIFRX
        // (same CR/IMR/SR/IFCR seats) — claim both.
        if name == "SPDIF_RX" || name == "SPDIFRX" {
            Some(Box::new(Self { irq_num: SPDIFRX_IRQ, ..Self::default() }))
        } else { None }
    }

    /// SVD-content IRQ override (mod.rs from_svd, CEC/LPTIM pattern):
    /// the map's own interrupt value wins over the 97 default.
    pub(crate) fn set_irq(&mut self, irq: i32) {
        self.irq_num = irq;
    }

    /// Current IRQ line (census pin).
    pub(crate) fn irq_num(&self) -> i32 {
        self.irq_num
    }

    fn fire(&self, sys: &System) {
        if self.sr & self.imr != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(
                if self.irq_num != 0 { self.irq_num } else { SPDIFRX_IRQ });
        }
    }

    /// Samples dropped by the queue cap (drop-newest accounting).
    pub fn dropped_samples(&self) -> u64 { self.dropped }

    /// Samples currently queued (0 after a feed: decoding is eager).
    pub fn queued_samples(&self) -> usize { self.queue.len() }

    /// Append samples to the bounded queue (drop-newest past the cap).
    fn push_samples(&mut self, samples: &[u8]) {
        for &s in samples {
            if self.queue.len() >= SAMPLE_QUEUE_CAP {
                self.dropped += 1;
            } else {
                self.queue.push_back(s & 1);
            }
        }
    }

    /// Harness feed: append n line samples (bit 0 first) and decode.
    /// Dropped entirely while the receiver is disabled.
    pub fn feed_bits(&mut self, sys: &System, bits: u64, n: u32) {
        if self.cr & CR_SPDIFEN == 0 {
            return;
        }
        let n = n.min(64);
        // Stage through a fixed buffer: push_samples owns the cap.
        let mut buf = [0u8; 64];
        for i in 0..n as usize {
            buf[i] = ((bits >> i) & 1) as u8;
        }
        self.push_samples(&buf[..n as usize]);
        self.process(sys);
    }

    fn process(&mut self, sys: &System) {
        while let Some(s) = self.queue.pop_front() {
            self.process_sample(sys, s);
        }
    }

    fn process_sample(&mut self, sys: &System, s: u8) {
        let a = match self.half.take() {
            None => {
                self.half = Some(s);
                return;
            }
            Some(a) => a,
        };
        let b = s;
        // Boundary (clock) transition expected between cells.
        if let Some(prev) = self.last_second {
            if a == prev {
                // Framing error: lose sync, re-hunt from this cell.
                self.sr |= SR_IFE;
                self.in_sub = false;
                self.sub_n = 0;
                self.valid_streak = 0;
                self.sr &= !SR_SYNC;
                self.hunt = 0;
                self.fire(sys);
            }
        }
        self.last_second = Some(b);
        let data = b != a;
        self.push_data_bit(sys, data);
    }

    fn push_data_bit(&mut self, sys: &System, data: bool) {
        if !self.in_sub {
            self.hunt = ((self.hunt << 1) | data as u32) & 0xF;
            let pt = match self.hunt {
                0b1110 => Some(PT_X),
                0b1101 => Some(PT_Y),
                0b1111 => Some(PT_Z),
                _ => None,
            };
            if let Some(pt) = pt {
                self.in_sub = true;
                self.sub_n = 0;
                self.preamble = pt;
                self.sub_ones = self.hunt.count_ones();
                self.sr |= SR_SBD;
                // SOB follows the latest preamble (Z = block start).
                if pt == PT_Z { self.csr |= 1 << 24; } else { self.csr &= !(1 << 24); }
                self.fire(sys);
            }
            return;
        }
        self.sub_bits[self.sub_n] = data;
        if data { self.sub_ones += 1; }
        self.sub_n += 1;
        if self.sub_n == 28 {
            self.in_sub = false;
            self.sub_n = 0;
            self.hunt = 0;
            self.complete_subframe(sys);
        }
    }

    fn complete_subframe(&mut self, sys: &System) {
        let mut audio: u32 = 0;
        for i in 0..24 {
            if self.sub_bits[i] { audio |= 1 << i; }
        }
        let v = self.sub_bits[24] as u32;
        let u = self.sub_bits[25] as u32;
        let c = self.sub_bits[26] as u32;
        let parity_bad = self.sub_ones % 2 != 0;
        if parity_bad && self.cr & CR_PMSK == 0 {
            self.sr |= SR_PERR;
        }
        if self.sr & SR_RXNE != 0 {
            self.sr |= SR_OVR; // DR overwritten before read (silicon)
        }
        self.dr = audio
            | ((parity_bad as u32) << 24)
            | (v << 25) | (u << 26) | (c << 27)
            | (self.preamble << 28);
        self.sr |= SR_RXNE | SR_CBSY;
        // CSR accumulation: C -> CS byte window, U -> USR window.
        self.csr_c = (self.csr_c << 1) | c as u8;
        self.csr_u = (self.csr_u << 1) | u as u16;
        self.csr = (self.csr & !CSR_MASK)
            | ((self.csr_c as u32) << 16)
            | (self.csr_u as u32)
            | (self.csr & (1 << 24));
        self.valid_streak += 1;
        if self.valid_streak >= 3 {
            self.sr |= SR_SYNC;
        }
        self.fire(sys);
    }
}

/// Harness = the S/PDIF source: feed up to 64 line samples (bit 0
/// first) to the SPDIFRX instance on the current system. Longer
/// streams are fed in successive calls. Mirrors `can_inject`.
pub fn spdifrx_feed_bits(sys: &System, bits: u64, n: u32) {
    for slot in &sys.p.peripherals {
        if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
            if let Some(s) = b.as_any_mut().downcast_mut::<SpdifRx>() {
                s.feed_bits(sys, bits, n);
                return;
            }
        }
    }
}

impl Peripheral for SpdifRx {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr,
            0x04 => self.imr,
            0x08 => self.sr,
            0x0C => 0, // IFCR is write-only
            0x10 => {
                let v = self.dr;
                self.sr &= !SR_RXNE; // DR read pops the subframe
                v
            }
            0x14 => {
                let v = self.csr;
                self.sr &= !SR_CBSY; // CSR read collects the control bits
                v
            }
            0x18 => self.dir,
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                let was_en = self.cr & CR_SPDIFEN != 0;
                self.cr = value & CR_MASK;
                let now_en = self.cr & CR_SPDIFEN != 0;
                if was_en && !now_en {
                    // Receiver disabled: decoder state resets.
                    self.half = None;
                    self.last_second = None;
                    self.hunt = 0;
                    self.in_sub = false;
                    self.sub_n = 0;
                    self.valid_streak = 0;
                    self.sr &= !(SR_SYNC | SR_RXNE | SR_CBSY);
                }
            }
            0x04 => self.imr = value & IMR_MASK,
            // SR is hardware status: writes ignored.
            0x08 => {}
            // IFCR: 1 clears the mapped SR bit (same positions 5..2).
            0x0C => self.sr &= !(value & IFCR_MASK),
            0x10 => self.dr = value & DR_MASK,
            0x14 => self.csr = value & CSR_MASK,
            0x18 => self.dir = value & DIR_MASK,
            _ => {}
        }
        self.fire(sys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BMC-encode one subframe: preamble bits + 24 audio bits (LSB
    /// first) + V/U/C + parity (even over the whole subframe).
    /// Returns line samples (2 per cell). `corrupt_parity` flips P.
    fn encode_subframe(preamble: u32, audio: u32, v: bool, u: bool, c: bool,
                       corrupt_parity: bool) -> Vec<u8> {
        let mut data: Vec<bool> = Vec::new();
        for i in (0..4).rev() {
            data.push((preamble >> i) & 1 != 0);
        }
        for i in 0..24 {
            data.push((audio >> i) & 1 != 0);
        }
        data.push(v);
        data.push(u);
        data.push(c);
        let ones: u32 = data.iter().map(|&b| b as u32).sum();
        let mut p = ones % 2 == 1; // P makes the total even
        if corrupt_parity { p = !p; }
        data.push(p);
        bmc_encode(&data)
    }

    /// Biphase-mark encode decoded data bits to line samples.
    fn bmc_encode(data: &[bool]) -> Vec<u8> {
        let mut level: u8 = 0;
        let mut out = Vec::new();
        for &d in data {
            level ^= 1; // boundary transition (clock)
            out.push(level);
            if d {
                level ^= 1; // mid-cell transition = data 1
                out.push(level);
            } else {
                out.push(level);
            }
        }
        out
    }

    fn feed_all(s: &mut dyn Peripheral, sys: &System, samples: &[u8]) {
        // Level continuity must be preserved ACROSS chunks/subframes:
        // encode_subframe restarts the line at 0 each call, so multi-
        // subframe streams are concatenated and chunked here via the
        // concatenated sample vec (tests build one vec per stream).
        let mut i = 0;
        while i < samples.len() {
            let n = (samples.len() - i).min(64);
            let mut bits: u64 = 0;
            for k in 0..n {
                bits |= (samples[i + k] as u64) << k;
            }
            let me = s.as_any_mut().downcast_mut::<SpdifRx>().unwrap();
            me.feed_bits(sys, bits, n as u32);
            i += n;
        }
    }

    #[test]
    fn reset_values_match_f746_svd() {
        let sys = crate::system::test_dummy_system();
        let mut s = SpdifRx::new("SPDIF_RX").unwrap();
        assert!(s.as_any_mut().downcast_mut::<SpdifRx>().is_some());
        for off in [0x00u32, 0x04, 0x08, 0x0C, 0x10, 0x14, 0x18] {
            assert_eq!(s.read(&sys, off), 0, "SPDIFRX +0x{off:X} reset 0 (SVD resetValue)");
        }
        assert!(SpdifRx::new("SPDIFRX").is_some(), "H7 SVD name is SPDIFRX (no underscore), same seats");
        assert!(SpdifRx::new("SPDIF_RX1").is_none(), "exact-name claim");
    }

    #[test]
    fn storage_round_trip_and_masks() {
        let sys = crate::system::test_dummy_system();
        let mut s = SpdifRx::new("SPDIF_RX").unwrap();
        s.write(&sys, 0x00, 0xFFFF_FFFF);
        assert_eq!(s.read(&sys, 0x00), CR_MASK, "CR stores INSEL|bits14..0 only");
        s.write(&sys, 0x04, 0xFFFF_FFFF);
        assert_eq!(s.read(&sys, 0x04), IMR_MASK, "IMR stores bits 6..0 only");
        s.write(&sys, 0x10, 0xFFFF_FFFF);
        assert_eq!(s.read(&sys, 0x10), DR_MASK, "DR stores bits 29..0 only");
        s.write(&sys, 0x14, 0xFFFF_FFFF);
        assert_eq!(s.read(&sys, 0x14), CSR_MASK, "CSR stores SOB|CS|USR only");
        s.write(&sys, 0x18, 0xFFFF_FFFF);
        assert_eq!(s.read(&sys, 0x18), DIR_MASK, "DIR stores THI|TLO only");
        // SR is read-only hardware status; IFCR reads back 0.
        s.write(&sys, 0x08, 0xFFFF_FFFF);
        assert_eq!(s.read(&sys, 0x08), 0, "SR writes ignored (no feed yet)");
        s.write(&sys, 0x0C, IFCR_MASK);
        assert_eq!(s.read(&sys, 0x0C), 0, "IFCR is write-only");
        assert_eq!(SR_MASK, 0x7FFF_01FF, "SR bits: WIDTH5[30:16] | 8..0");
        assert!(!sys.p.nvic.borrow().irq_pending(SPDIFRX_IRQ),
            "SR has no event bits set: nothing pends");
        // Realistic CR: SPDIFEN=3 | WFA.
        let v = 3 | (1 << 14);
        s.write(&sys, 0x00, v);
        assert_eq!(s.read(&sys, 0x00), v, "CR realistic value round-trips");
    }

    #[test]
    fn decode_exact_subframe_and_sync() {
        let sys = crate::system::test_dummy_system();
        let mut s = SpdifRx::new("SPDIF_RX").unwrap();
        s.write(&sys, 0x00, 3); // SPDIFEN=3 (enabled)
        // One continuous stream of 3 subframes (X, Y, Z) so the BMC
        // line level is continuous across subframe boundaries: build
        // the data-bit stream once, encode once.
        let audio = 0xABC123u32;
        let mut samples = encode_subframe(0b1110, audio, true, false, true, false);
        // Continue the line: re-encode subframes as data bits appended
        // to the same stream. encode_subframe restarts level at 0, so
        // instead decode-check subframe 1 here, then feed 2 more
        // streams whose first boundary transition matches the level
        // the previous stream ended at (level parity: 32 cells =
        // even number of boundary flips + data flips...). Simpler and
        // exact: rebuild the whole stream from data bits.
        let mut data: Vec<bool> = Vec::new();
        let push_sub = |data: &mut Vec<bool>, pre: u32, au: u32, v: bool, u: bool, c: bool| {
            let start = data.len();
            for i in (0..4).rev() { data.push((pre >> i) & 1 != 0); }
            for i in 0..24 { data.push((au >> i) & 1 != 0); }
            data.push(v); data.push(u); data.push(c);
            let ones: u32 = data[start..].iter().map(|&b| b as u32).sum();
            data.push(ones % 2 == 1);
        };
        push_sub(&mut data, 0b1110, audio, true, false, true);       // X, V=1, C=1
        push_sub(&mut data, 0b1101, 0x000001, false, true, false);   // Y, U=1
        push_sub(&mut data, 0b1111, 0xFFFFFF, false, false, true);   // Z, C=1
        samples = bmc_encode(&data);
        // Feed subframe 1 only first (64 samples = 32 cells).
        feed_all(&mut *s, &sys, &samples[..64]);
        let sr = s.read(&sys, 0x08);
        assert_ne!(sr & SR_RXNE, 0, "RXNE after subframe 1");
        assert_ne!(sr & SR_SBD, 0, "SBD on preamble detect");
        let dr = s.read(&sys, 0x10);
        assert_eq!(dr & 0xFF_FFFF, audio, "DR audio exact");
        assert_eq!((dr >> 24) & 1, 0, "PE=0 parity ok");
        assert_eq!((dr >> 25) & 1, 1, "V bit");
        assert_eq!((dr >> 26) & 1, 0, "U bit");
        assert_eq!((dr >> 27) & 1, 1, "C bit");
        assert_eq!((dr >> 28) & 3, PT_X, "PT=X");
        assert_eq!(s.read(&sys, 0x08) & SR_RXNE, 0, "DR read clears RXNE");
        // Remaining subframes -> SYNC after 3 valid.
        feed_all(&mut *s, &sys, &samples[64..]);
        let sr = s.read(&sys, 0x08);
        assert_ne!(sr & SR_SYNC, 0, "SYNC latched after 3 valid subframes");
        let dr3 = s.read(&sys, 0x10);
        assert_eq!(dr3 & 0xFF_FFFF, 0xFFFFFF, "third subframe audio (DR held last)");
        assert_eq!((dr3 >> 28) & 3, PT_Z, "PT=Z on third");
        // CSR: last 8 C bits = subframe C sequence 1,0,1 -> 0b101.
        let csr = s.read(&sys, 0x14);
        assert_eq!((csr >> 16) & 0xFF, 0b101, "CS accumulates C bits");
        assert_eq!((csr >> 24) & 1, 1, "SOB set by Z preamble");
    }

    #[test]
    fn parity_error_sets_perr_and_still_delivers() {
        let sys = crate::system::test_dummy_system();
        let mut s = SpdifRx::new("SPDIF_RX").unwrap();
        s.write(&sys, 0x00, 3);
        let samples = encode_subframe(0b1110, 0x00BEEF, false, true, false, true);
        feed_all(&mut *s, &sys, &samples);
        assert_ne!(s.read(&sys, 0x08) & SR_PERR, 0, "PERR latched");
        let dr = s.read(&sys, 0x10);
        assert_eq!(dr & 0xFF_FFFF, 0x00BEEF, "data delivered despite parity error");
        assert_eq!((dr >> 24) & 1, 1, "PE=1 in DR");
        // IFCR clears PERR.
        s.write(&sys, 0x0C, 1 << 2);
        assert_eq!(s.read(&sys, 0x08) & SR_PERR, 0, "IFCR clears PERR");
    }

    #[test]
    fn irq_seat_override_pends_map_line_not_default() {
        let sys = crate::system::test_dummy_system();
        // Default instance keeps the census-majority seat 97.
        let mut s = SpdifRx::new("SPDIF_RX").unwrap();
        let me = s.as_any_mut().downcast_mut::<SpdifRx>().unwrap();
        assert_eq!(me.irq_num(), SPDIFRX_IRQ, "default seat 97 (F746/F7/H7 census)");
        // SVD override (F446 seat 94): a decoded frame pends 94 only.
        me.set_irq(94);
        assert_eq!(me.irq_num(), 94, "set_irq reseats the instance");
        s.write(&sys, 0x00, 3); // SPDIFEN=3
        s.write(&sys, 0x04, 1); // IMR RXNEIE
        sys.p.nvic.borrow_mut().clear_pending(94);
        sys.p.nvic.borrow_mut().clear_pending(SPDIFRX_IRQ);
        let samples = encode_subframe(0b1110, 0x00BEEF, false, false, false, false);
        feed_all(&mut *s, &sys, &samples);
        assert_ne!(s.read(&sys, 0x08) & SR_RXNE, 0, "RXNE after subframe");
        assert!(sys.p.nvic.borrow().irq_pending(94),
            "decoded frame pends the overridden IRQ94 seat");
        assert!(!sys.p.nvic.borrow().irq_pending(SPDIFRX_IRQ),
            "decoded frame must not pend the default IRQ97 seat");
    }

    #[test]
    fn irq_seats_from_svd_maps() {
        // Census (site/vendor/*.svd interrupt entries): F446
        // SPDIF_Rx=94; F746/F7/H7 = 97; N657 = 152. The from_svd
        // override must land each map's own seat on the slot.
        fn seat_at(svd: &str, base: u32) -> i32 {
            let p = crate::peripherals::Peripherals::from_svd(
                svd,
                crate::system::dummy_gpio(),
                &crate::ext_devices::ExtDevices::default(),
            );
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no SPDIFRX slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let s = b.as_any_mut().downcast_mut::<SpdifRx>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a SpdifRx"));
            let v = s.irq_num();
            drop(b);
            drop(p);
            v
        }
        assert_eq!(seat_at(include_str!("../../../site/vendor/stm32f446.svd"), 0x4000_4000), 94,
            "F446 SPDIF_RX slot pends SPDIF_Rx=94 (SVD override)");
        assert_eq!(seat_at(include_str!("../../../site/vendor/stm32f746.svd"), 0x4000_4000), 97,
            "F746 SPDIF_RX slot pends SPDIFRX=97");
        assert_eq!(seat_at(include_str!("../../../site/vendor/stm32h743.svd"), 0x4000_4000), 97,
            "H743 SPDIFRX slot pends SPDIF=97");
        assert_eq!(seat_at(include_str!("../../../site/vendor/stm32n657.svd"), 0x4000_4000), 152,
            "N657 SPDIFRX slot pends SPDIFRX=152 (SVD override)");
    }

    #[test]
    fn disabled_drops_feed_and_queue_cap_drops_newest() {
        let sys = crate::system::test_dummy_system();
        let mut s = SpdifRx::new("SPDIF_RX").unwrap();
        // CR=0 (disabled): feed drops.
        let samples = encode_subframe(0b1110, 0x123456, false, false, false, false);
        feed_all(&mut *s, &sys, &samples);
        assert_eq!(s.read(&sys, 0x08), 0, "no SR activity while disabled");
        // Queue cap pin (direct push path): 9000 samples -> 8192 kept.
        let me = s.as_any_mut().downcast_mut::<SpdifRx>().unwrap();
        me.push_samples(&vec![1u8; SAMPLE_QUEUE_CAP + 808]);
        assert_eq!(me.queued_samples(), SAMPLE_QUEUE_CAP, "queue capped");
        assert_eq!(me.dropped_samples(), 808, "drop-newest counted");
    }
}
