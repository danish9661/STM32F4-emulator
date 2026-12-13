//! STM32H742/743/753/750 JPEG codec (JPEG @ 0x5200_3000, IRQ 121).
//!
//! Register map per RM0433 §33.5 (offsets below) cross-checked against the
//! Keil H743 SVD in `site/vendor/stm32h743.svd` (which describes only
//! CONFR0..7/CR/SR/CFR/DIR/DOR; the QMEM/Huffman memories at 0x050+ are
//! RM0433-only and are implemented from the RM offsets).
//!
//! ## Supported subset (stated plainly — no stub behaviour)
//! * Baseline sequential DCT JPEG (ISO/IEC 10918-1 Annex B/K), 8-bit,
//!   Huffman entropy coding/decoding. Progressive (SOF2), lossless,
//!   arithmetic-coded and 16-bit DQT streams are rejected through the
//!   error latch (below), never silently mis-decoded.
//! * 1..4 colour components with per-component sampling factors 1..4
//!   (MCU = HSF*VSF blocks per component, total <= 10 blocks/MCU, the
//!   JPEG limit). This covers 4:4:4, 4:2:2 and 4:2:0 in both directions:
//!   like the silicon (AN4996), the datapath is MCU-block ordered — the
//!   guest feeds/consumes complete 8x8 component blocks in MCU order and
//!   any RGB<->YCbCr conversion / chroma resampling is guest software.
//!   COLSPACE therefore only controls how many quantisation tables the
//!   generated header carries, it does not change the datapath.
//! * Encode: quantisation from QMEM0..3 (zig-zag byte order), Huffman
//!   from DHTMEM (preferred: it carries full codes) or HUFFENC_AC/DC RAM.
//!   Optional header generation (CONFR1.HDR): SOI/DQT/SOF0/DHT/SOS/EOI.
//!   Without HDR the output is entropy-scan data only.
//! * Decode: header parsing (HDR=1) populates CONFR1..7/QMEM and the
//!   Huffman memories from DQT/DHT/SOF/SOS and sets HPDF; or HDR=0 decode
//!   from guest-programmed CONFR/QMEM/HUFFMIN/BASE/SYMB. Restart
//!   intervals (DRI/RSTn) are honoured in decoding. The encoder never
//!   emits restart markers (there is no DRI register on the silicon).
//!
//! ## Model simplifications (documented, all observable behaviour chosen)
//! * Synchronous completion: a conversion runs to completion at the
//!   moment its last input word arrives (encode: when the buffered DIR
//!   bytes reach NMCU*MCU-size; decode: when the scan decodes fully).
//!   There is no FIFO pacing/timing. Input is buffered without a depth
//!   limit, so IFNFF reads 1 whenever JCEN-gated flags are evaluated and
//!   IFTF reflects the 32-byte threshold against the buffered count.
//!   Firmware that feeds first and drains after (the HAL polling/IT flow)
//!   observes identical register semantics; HPDF may be observed at the
//!   same write that completes the scan rather than mid-stream.
//! * Error signalling: the silicon SR has no error bit. This model
//!   latches conversion errors in SR bit 0 (reserved on silicon, reset
//!   0) AND sets EOCF, so polling firmware terminates instead of spinning
//!   forever on a stream the hardware would also never finish. The
//!   latched reason is available as `Jpeg::last_error()` for tests.
//! * HUFFENC_AC/DC HCODE fields are only 8 bits wide (RM0433 §33.5.17/18),
//!   so codes longer than 8 bits cannot be recovered from that RAM alone
//!   (the HAL programs DHTMEM alongside for exactly this reason). When
//!   DHTMEM holds no table, the encoder rebuilds a canonical table from
//!   the HUFFENC lengths and uses it consistently for entropy + header.
//! * HUFFMIN/BASE/SYMB internal packing is not fully specified by RM0433
//!   (only the table segmentation is). The model populates SYMB with
//!   canonical-order symbols (AC0 @0..161, shared DC symbols @162..173,
//!   AC1 @174..335), BASE with per-length first-symbol indices, and MIN
//!   with mincodes packed in 6-bit slots of a 100-bit field — all marked
//!   inferred. HDR=0 decoding reconstructs tables from SYMB+BASE counts
//!   (canonical mincodes recomputed), so no behaviour depends on the
//!   MIN packing guess. QMEM/DHTMEM/HUFFENC memories reset to 0 here
//!   (silicon reset values are marked XXXX/unavailable in the RM).
//!
//! ## DCT accuracy
//! Separable fixed-point DCT/IDCT: Q15 cosine table with the 1/sqrt(2)
//! DC factor folded in, one rounding per pass (divide by 2^16). Against
//! the float reference transform this stays within 1 coefficient/sample
//! (pinned by `fdct_idct_known_vectors` and the <=2 LSB round-trip pins).

use crate::system::System;
use super::Peripheral;

pub const JPEG_BASE: u32 = 0x5200_3000;
pub const JPEG_IRQ: i32 = 121;

/// Window size claimed in mod.rs: through HUFFENC_DC1 (0x7E0..0x800).
pub const JPEG_WINDOW: u32 = 0x800;

// SR bits (RM0433 §33.5.7; bit 0 is the model error latch, see header).
const SR_ERROR: u32 = 1 << 0;
const SR_IFTF: u32 = 1 << 1;
const SR_IFNFF: u32 = 1 << 2;
const SR_OFTF: u32 = 1 << 3;
const SR_OFNEF: u32 = 1 << 4;
const SR_EOCF: u32 = 1 << 5;
const SR_HPDF: u32 = 1 << 6;
const SR_COF: u32 = 1 << 7;

// CR bits.
const CR_JCEN: u32 = 1 << 0;
const CR_IFF: u32 = 1 << 13;
const CR_OFF: u32 = 1 << 14;
const CR_IE_MASK: u32 = 0x7F; // JCEN + IFTIE..HPDIE (bits 0..6)
const CR_EXTRA_MASK: u32 = (1 << 11) | (1 << 12); // IDMAEN, ODMAEN (stored)

pub const STD_DC_LUM_BITS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
pub const STD_DC_LUM_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
pub const STD_DC_CHROM_BITS: [u8; 16] = [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0];
pub const STD_DC_CHROM_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
pub const STD_AC_LUM_BITS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125];
pub const STD_AC_LUM_VALS: [u8; 162] = [1, 2, 3, 0, 4, 17, 5, 18, 33, 49, 65, 6, 19, 81, 97, 7, 34, 113, 20, 50, 129, 145, 161, 8, 35, 66, 177, 193, 21, 82, 209, 240, 36, 51, 98, 114, 130, 9, 10, 22, 23, 24, 25, 26, 37, 38, 39, 40, 41, 42, 52, 53, 54, 55, 56, 57, 58, 67, 68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99, 100, 101, 102, 103, 104, 105, 106, 115, 116, 117, 118, 119, 120, 121, 122, 131, 132, 133, 134, 135, 136, 137, 138, 146, 147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167, 168, 169, 170, 178, 179, 180, 181, 182, 183, 184, 185, 186, 194, 195, 196, 197, 198, 199, 200, 201, 202, 210, 211, 212, 213, 214, 215, 216, 217, 218, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 241, 242, 243, 244, 245, 246, 247, 248, 249, 250];
pub const STD_AC_CHROM_BITS: [u8; 16] = [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119];
pub const STD_AC_CHROM_VALS: [u8; 162] = [0, 1, 2, 3, 17, 4, 5, 33, 49, 6, 18, 65, 81, 7, 97, 113, 19, 34, 50, 129, 8, 20, 66, 145, 161, 177, 193, 9, 35, 51, 82, 240, 21, 98, 114, 209, 10, 22, 36, 52, 225, 37, 241, 23, 24, 25, 26, 38, 39, 40, 41, 42, 53, 54, 55, 56, 57, 58, 67, 68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99, 100, 101, 102, 103, 104, 105, 106, 115, 116, 117, 118, 119, 120, 121, 122, 130, 131, 132, 133, 134, 135, 136, 137, 138, 146, 147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167, 168, 169, 170, 178, 179, 180, 181, 182, 183, 184, 185, 186, 194, 195, 196, 197, 198, 199, 200, 201, 202, 210, 211, 212, 213, 214, 215, 216, 217, 218, 226, 227, 228, 229, 230, 231, 232, 233, 234, 242, 243, 244, 245, 246, 247, 248, 249, 250];
pub const DCT_COS_Q15: [i32; 64] = [23170, 23170, 23170, 23170, 23170, 23170, 23170, 23170, 32138, 27246, 18205, 6393, -6393, -18205, -27246, -32138, 30274, 12540, -12540, -30274, -30274, -12540, 12540, 30274, 27246, -6393, -32138, -18205, 18205, 32138, 6393, -27246, 23170, -23170, -23170, 23170, 23170, -23170, -23170, 23170, 18205, -32138, 6393, 27246, -27246, -6393, 32138, -18205, 12540, -30274, 30274, -12540, -12540, 30274, -30274, 12540, 6393, -18205, 27246, -32138, 32138, -27246, 18205, -6393];

pub const STD_QUANT_LUM: [u8; 64] = [
 16,11,10,16,24,40,51,61,
 12,12,14,19,26,58,60,55,
 14,13,16,24,40,57,69,56,
 14,17,22,29,51,87,80,62,
 18,22,37,56,68,109,103,77,
 24,35,55,64,81,104,113,92,
 49,64,78,87,103,121,120,101,
 72,92,95,98,112,100,103,99,
];
pub const STD_QUANT_CHROM: [u8; 64] = [
 17,18,24,47,99,99,99,99,
 18,21,26,66,99,99,99,99,
 24,26,56,99,99,99,99,99,
 47,66,99,99,99,99,99,99,
 99,99,99,99,99,99,99,99,
 99,99,99,99,99,99,99,99,
 99,99,99,99,99,99,99,99,
 99,99,99,99,99,99,99,99,
];
pub const ZIGZAG: [usize; 64] = [
 0,1,8,16,9,2,3,10,17,24,32,25,18,11,4,5,
 12,19,26,33,40,48,41,34,27,20,13,6,7,14,21,28,
 35,42,49,56,57,50,43,36,29,22,15,23,30,37,44,51,
 58,59,52,45,38,31,39,46,53,60,61,54,47,55,62,63,
];

// ---------------------------------------------------------------- codec core

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ConvErr {
    Incomplete,
    Invalid(&'static str),
}
type CResult<T> = Result<T, ConvErr>;
use ConvErr::{Incomplete, Invalid};

fn quantize(c: i32, q: i32) -> i32 {
    if c >= 0 { (c + q / 2) / q } else { -((-c + q / 2) / q) }
}

fn category(v: i32) -> u32 {
    let a = v.unsigned_abs();
    if a == 0 { 0 } else { 32 - a.leading_zeros() }
}

/// Separable 1-D DCT pass with the JPEG (1/2)*Cu normalisation:
/// forward: out[u] = 1/2 * sum_x in[x]*cos((2x+1)u*pi/16)*Cu
/// inverse uses the same table transposed (the JPEG transform is its
/// own inverse up to this shared scaling).
fn dct_row(input: &[i32; 8], out: &mut [i32; 8]) {
    for u in 0..8 {
        let mut acc: i64 = 0;
        for x in 0..8 {
            acc += input[x] as i64 * DCT_COS_Q15[u * 8 + x] as i64;
        }
        out[u] = round_div16(acc);
    }
}
fn idct_row(input: &[i32; 8], out: &mut [i32; 8]) {
    for x in 0..8 {
        let mut acc: i64 = 0;
        for u in 0..8 {
            acc += input[u] as i64 * DCT_COS_Q15[u * 8 + x] as i64;
        }
        out[x] = round_div16(acc);
    }
}
fn round_div16(acc: i64) -> i32 {
    if acc >= 0 { ((acc + (1 << 15)) >> 16) as i32 } else { -(((-acc + (1 << 15)) >> 16) as i32) }
}

/// Forward DCT of one 8x8 raster block of level-shifted samples
/// (sample-128). Returns coefficients in raster order [v*8+u].
fn fdct_block(samples: &[u8; 64]) -> [i32; 64] {
    let mut tmp = [0i32; 64];
    let mut out = [0i32; 64];
    for y in 0..8 {
        let mut row = [0i32; 8];
        let mut orow = [0i32; 8];
        for x in 0..8 { row[x] = samples[y * 8 + x] as i32 - 128; }
        dct_row(&row, &mut orow);
        tmp[y * 8..y * 8 + 8].copy_from_slice(&orow);
    }
    for u in 0..8 {
        let mut col = [0i32; 8];
        let mut ocol = [0i32; 8];
        for y in 0..8 { col[y] = tmp[y * 8 + u]; }
        dct_row(&col, &mut ocol);
        for v in 0..8 { out[v * 8 + u] = ocol[v]; }
    }
    out
}

/// Inverse DCT: raster coefficients -> samples 0..=255 (rounded, clamped).
fn idct_block(coeffs: &[i32; 64]) -> [u8; 64] {
    let mut tmp = [0i32; 64];
    let mut out = [0u8; 64];
    for u in 0..8 {
        let mut col = [0i32; 8];
        let mut ocol = [0i32; 8];
        for v in 0..8 { col[v] = coeffs[v * 8 + u]; }
        idct_row(&col, &mut ocol);
        for y in 0..8 { tmp[y * 8 + u] = ocol[y]; }
    }
    for y in 0..8 {
        let mut row = [0i32; 8];
        let mut orow = [0i32; 8];
        row.copy_from_slice(&tmp[y * 8..y * 8 + 8]);
        idct_row(&row, &mut orow);
        for x in 0..8 {
            out[y * 8 + x] = (orow[x] + 128).clamp(0, 255) as u8;
        }
    }
    out
}

/// Canonical Huffman decode table (JPEG Annex C, Fig C.1/C.2).
#[derive(Clone)]
struct HuffDec {
    mincode: [i32; 17],
    maxcode: [i32; 17],
    valptr: [i32; 17],
    vals: Vec<u8>,
}
impl HuffDec {
    fn from_bits_vals(bits: &[u8; 16], vals: &[u8]) -> CResult<Self> {
        let mut counts = [0u16; 17];
        for l in 1..=16 { counts[l] = bits[l - 1] as u16; }
        Self::from_counts(&counts, vals)
    }
    fn from_counts(counts: &[u16; 17], vals: &[u8]) -> CResult<Self> {
        let total: u32 = counts.iter().sum::<u16>() as u32;
        if total as usize != vals.len() {
            return Err(Invalid("huffman symbol count mismatch"));
        }
        let mut dec = HuffDec {
            mincode: [0; 17], maxcode: [-1; 17], valptr: [0; 17], vals: vals.to_vec(),
        };
        let mut code: i32 = 0;
        let mut p: i32 = 0;
        for l in 1..=16 {
            if counts[l] > 0 {
                dec.valptr[l] = p;
                dec.mincode[l] = code;
                dec.maxcode[l] = code + counts[l] as i32 - 1;
                if dec.maxcode[l] >= (1 << l) {
                    return Err(Invalid("huffman code overflows its length"));
                }
                p += counts[l] as i32;
            }
            code = (code + counts[l] as i32) << 1;
        }
        Ok(dec)
    }
}

/// Canonical Huffman encode table: symbol -> (code, len), plus the
/// bits/vals form needed to emit a DHT segment.
struct HuffEnc {
    code: [u32; 256],
    len: [u8; 256],
    bits: [u8; 16],
    vals: Vec<u8>,
}
impl HuffEnc {
    fn assign(&mut self, sym: u8, code: u32, len: u8) {
        self.code[sym as usize] = code;
        self.len[sym as usize] = len;
    }
    fn from_bits_vals(bits: &[u8; 16], vals: &[u8]) -> CResult<Self> {
        // Validate through the decode construction first.
        let _ = HuffDec::from_bits_vals(bits, vals)?;
        let mut t = HuffEnc { code: [0; 256], len: [0; 256], bits: *bits, vals: vals.to_vec() };
        let mut code: u32 = 0;
        let mut k = 0usize;
        for l in 1..=16u8 {
            for _ in 0..bits[(l - 1) as usize] {
                let sym = vals[k];
                t.assign(sym, code, l);
                k += 1;
                code += 1;
            }
            code <<= 1;
        }
        Ok(t)
    }
    /// Build from a (symbol, code-length) assignment, e.g. recovered
    /// from HUFFENC RAM where only lengths + truncated codes survive:
    /// canonical codes are reassigned in (length, symbol) order.
    fn from_symbol_lengths(pairs: &[(u8, u8)]) -> CResult<Self> {
        let mut bits = [0u8; 16];
        for (_, l) in pairs {
            if *l == 0 || *l > 16 { return Err(Invalid("bad huffman length")); }
            bits[(*l - 1) as usize] = bits[(*l - 1) as usize].saturating_add(1);
        }
        let mut sorted: Vec<(u8, u8)> = pairs.to_vec();
        sorted.sort_by_key(|&(s, l)| (l, s));
        let vals: Vec<u8> = sorted.iter().map(|&(s, _)| s).collect();
        Self::from_bits_vals(&bits, &vals)
    }
}

/// MSB-first bit writer with 0xFF byte stuffing (JPEG Annex B).
struct BitWriter {
    out: Vec<u8>,
    acc: u32,
    cnt: u32,
}
impl BitWriter {
    fn new() -> Self { BitWriter { out: Vec::new(), acc: 0, cnt: 0 } }
    fn put(&mut self, code: u32, len: u32) -> CResult<()> {
        if len == 0 { return Ok(()); }
        if len > 16 { return Err(Invalid("huffman code too long")); }
        self.acc = (self.acc << len) | (code & ((1u32 << len) - 1));
        self.cnt += len;
        while self.cnt >= 8 {
            self.cnt -= 8;
            let b = ((self.acc >> self.cnt) & 0xFF) as u8;
            self.out.push(b);
            if b == 0xFF { self.out.push(0x00); }
            if self.cnt > 0 { self.acc &= (1u32 << self.cnt) - 1; } else { self.acc = 0; }
        }
        Ok(())
    }
    fn align_pad(&mut self) {
        if self.cnt > 0 {
            let pad = 8 - self.cnt;
            let _ = self.put((1u32 << pad) - 1, pad);
        }
    }
    fn align_byte(&mut self) {
        // Restart-marker alignment: pad with 1-bits to the byte boundary.
        self.align_pad();
    }
}

/// MSB-first bit reader over entropy-coded scan data. Distinguishes
/// running out of bytes (Incomplete — more DIR words may follow) from
/// encountering a marker where entropy bits were expected (Invalid).
struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    acc: u64,
    cnt: u32,
}
impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self { BitReader { data, pos: 0, acc: 0, cnt: 0 } }
    fn read_data_byte(&mut self) -> CResult<u8> {
        if self.pos >= self.data.len() { return Err(Incomplete); }
        let b = self.data[self.pos];
        if b == 0xFF {
            if self.pos + 1 >= self.data.len() { return Err(Incomplete); }
            let nb = self.data[self.pos + 1];
            if nb == 0x00 {
                self.pos += 2;
                return Ok(0xFF);
            }
            return Err(Invalid("marker inside entropy data"));
        }
        self.pos += 1;
        Ok(b)
    }
    fn get_bits(&mut self, n: u32) -> CResult<u32> {
        if n == 0 { return Ok(0); }
        while self.cnt < n {
            let b = self.read_data_byte()?;
            self.acc = (self.acc << 8) | b as u64;
            self.cnt += 8;
        }
        let shift = self.cnt - n;
        let val = ((self.acc >> shift) & ((1u64 << n) - 1)) as u32;
        self.cnt -= n;
        if self.cnt == 0 { self.acc = 0; } else { self.acc &= (1u64 << self.cnt) - 1; }
        Ok(val)
    }
    fn align(&mut self) {
        let drop = self.cnt % 8;
        self.cnt -= drop;
        if self.cnt == 0 { self.acc = 0; } else { self.acc &= (1u64 << self.cnt) - 1; }
    }
    fn expect_rst(&mut self, expect: u8) -> CResult<()> {
        self.align();
        if self.pos + 1 >= self.data.len() { return Err(Incomplete); }
        if self.data[self.pos] != 0xFF || self.data[self.pos + 1] != expect {
            return Err(Invalid("bad restart marker"));
        }
        self.pos += 2;
        Ok(())
    }
}

fn extend(sign_bits: u32, cat: u32) -> i32 {
    if cat == 0 { return 0; }
    let v = sign_bits as i32;
    if (v as u32) < (1u32 << (cat - 1)) { v - (1i32 << cat) + 1 } else { v }
}

fn decode_symbol(br: &mut BitReader, tab: &HuffDec) -> CResult<u8> {
    let mut code: u32 = 0;
    for l in 1..=16usize {
        code = (code << 1) | br.get_bits(1)?;
        if tab.maxcode[l] >= 0 && (code as i32) <= tab.maxcode[l] && (code as i32) >= tab.mincode[l] {
            let idx = (tab.valptr[l] + (code as i32 - tab.mincode[l])) as usize;
            return tab.vals.get(idx).copied().ok_or(Invalid("huffman index out of range"));
        }
    }
    Err(Invalid("invalid huffman code"))
}

#[derive(Clone)]
struct CompInfo {
    id: u8,
    h: u8,
    v: u8,
    tq: u8,
    dc: u8,
    ac: u8,
}
impl CompInfo {
    fn blocks(&self) -> usize { self.h as usize * self.v as usize }
}

fn tally_mcus(width: u32, height: u32, comps: &[CompInfo]) -> CResult<usize> {
    let hmax = comps.iter().map(|c| c.h).max().unwrap_or(1) as u32;
    let vmax = comps.iter().map(|c| c.v).max().unwrap_or(1) as u32;
    if hmax == 0 || vmax == 0 { return Err(Invalid("zero sampling factor")); }
    let mx = ((width + 8 * hmax - 1) / (8 * hmax)) as usize;
    let my = ((height + 8 * vmax - 1) / (8 * vmax)) as usize;
    Ok(mx * my)
}

fn check_sampling(comps: &[CompInfo]) -> CResult<()> {
    let total: usize = comps.iter().map(|c| c.blocks()).sum();
    for c in comps {
        if c.h == 0 || c.h > 4 || c.v == 0 || c.v > 4 {
            return Err(Invalid("sampling factor out of range"));
        }
    }
    if total == 0 || total > 10 {
        return Err(Invalid("MCU block count out of range"));
    }
    Ok(())
}

/// Decode/encode one scan. `restart` = DRI interval in MCUs (decode
/// honours RST markers; encode emits them only via the internal
/// test path — register-driven encodes always pass 0).
struct DecPlan {
    comps: Vec<CompInfo>,
    total_mcus: usize,
    quant: [[u8; 64]; 4],
    dc: [HuffDec; 2],
    ac: [HuffDec; 2],
    restart: u16,
}

fn decode_scan(plan: &DecPlan, scan: &[u8]) -> CResult<Vec<u8>> {
    let mut br = BitReader::new(scan);
    let mut dc_pred = [0i32; 4];
    let mut out: Vec<u8> = Vec::with_capacity(plan.total_mcus * plan.comps.iter().map(|c| c.blocks()).sum::<usize>() * 64);
    for mcu in 0..plan.total_mcus {
        if plan.restart > 0 && mcu > 0 && (mcu as u32) % plan.restart as u32 == 0 {
            let expect = 0xD0 + ((mcu / plan.restart as usize) % 8) as u8 - if (mcu / plan.restart as usize) % 8 == 0 { 0 } else { 0 };
            let rst_idx = ((mcu / plan.restart as usize) - 1) % 8;
            let _ = expect;
            br.expect_rst(0xD0 + rst_idx as u8)?;
            dc_pred = [0; 4];
        }
        for (ci, comp) in plan.comps.iter().enumerate() {
            for _ in 0..comp.blocks() {
                let block = decode_block(&mut br, &plan.dc[comp.dc as usize], &plan.ac[comp.ac as usize], &mut dc_pred[ci], &plan.quant[comp.tq as usize])?;
                out.extend_from_slice(&block);
            }
        }
    }
    Ok(out)
}

fn decode_block(br: &mut BitReader, dc_tab: &HuffDec, ac_tab: &HuffDec, pred: &mut i32, qt_zigzag: &[u8; 64]) -> CResult<[u8; 64]> {
    let mut zz = [0i32; 64];
    let cat = decode_symbol(br, dc_tab)? as u32;
    if cat > 11 { return Err(Invalid("DC category out of range")); }
    let diff = extend(br.get_bits(cat)?, cat);
    *pred += diff;
    zz[0] = *pred;
    let mut k = 1usize;
    while k < 64 {
        let sym = decode_symbol(br, ac_tab)?;
        let run = (sym >> 4) as usize;
        let size = (sym & 0xF) as u32;
        if size == 0 {
            if run == 15 {
                k += 16;
                continue;
            } else if run == 0 {
                break; // EOB
            }
            return Err(Invalid("bad AC symbol"));
        }
        k += run;
        if k > 63 { return Err(Invalid("AC run past block end")); }
        zz[k] = extend(br.get_bits(size)?, size);
        k += 1;
    }
    let mut raster = [0i32; 64];
    for i in 0..64 {
        let q = qt_zigzag[i] as i32;
        if q == 0 { return Err(Invalid("zero quantization step")); }
        raster[ZIGZAG[i]] = zz[i] * q;
    }
    Ok(idct_block(&raster))
}

fn encode_block(bw: &mut BitWriter, dc_tab: &HuffEnc, ac_tab: &HuffEnc, pred: &mut i32, coeff_zz: &[i32; 64]) -> CResult<()> {
    let diff = coeff_zz[0] - *pred;
    *pred = coeff_zz[0];
    let cat = category(diff);
    emit_symbol(bw, dc_tab, cat as u8)?;
    if cat > 0 {
        let bits = if diff >= 0 { diff as u32 } else { (diff - 1) as u32 & ((1u32 << cat) - 1) };
        bw.put(bits, cat)?;
    }
    let mut run: usize = 0;
    let mut last_nz = 0usize;
    for k in 1..64 {
        if coeff_zz[k] != 0 { last_nz = k; }
    }
    for k in 1..64 {
        let c = coeff_zz[k];
        if c == 0 {
            run += 1;
            continue;
        }
        while run > 15 {
            emit_symbol(bw, ac_tab, 0xF0)?;
            run -= 16;
        }
        let sz = category(c);
        emit_symbol(bw, ac_tab, ((run as u8) << 4) | (sz as u8))?;
        let bits = if c >= 0 { c as u32 } else { (c - 1) as u32 & ((1u32 << sz) - 1) };
        bw.put(bits, sz)?;
        run = 0;
    }
    if last_nz < 63 {
        let _ = run;
        emit_symbol(bw, ac_tab, 0x00)?;
    }
    Ok(())
}

fn emit_symbol(bw: &mut BitWriter, tab: &HuffEnc, sym: u8) -> CResult<()> {
    let len = tab.len[sym as usize];
    if len == 0 { return Err(Invalid("symbol missing from huffman table")); }
    bw.put(tab.code[sym as usize], len as u32)
}

/// Parsed JPEG header (decode, HDR=1). Cached so a two-phase firmware
/// (header phase, then START again for the scan) keeps working even if
/// it flushes the input FIFO between phases.
#[derive(Clone)]
struct ParsedHeader {
    comps: Vec<CompInfo>,
    width: u32,
    height: u32,
    quant: [[u8; 64]; 4],
    qpresent: [bool; 4],
    dc: [Option<HuffDec>; 2],
    ac: [HuffDec; 2],
    restart: u16,
    // AC/DC rebuilt below via helper fields:
    ac_opt: [Option<HuffDec>; 2],
}

fn u16be(data: &[u8], pos: usize) -> CResult<u16> {
    if pos + 1 >= data.len() + 1 || pos + 2 > data.len() { return Err(Incomplete); }
    Ok(((data[pos] as u16) << 8) | data[pos + 1] as u16)
}

fn parse_header(data: &[u8]) -> CResult<(ParsedHeader, usize)> {
    use ConvErr::Incomplete as Inc;
    if data.len() < 2 { return Err(Inc); }
    if data[0] != 0xFF || data[1] != 0xD8 {
        return Err(Invalid("not a JPEG stream (missing SOI)"));
    }
    let mut quant = [[0u8; 64]; 4];
    let mut qpresent = [false; 4];
    let mut dc: [Option<HuffDec>; 2] = [None, None];
    let mut ac_t: [Option<HuffDec>; 2] = [None, None];
    let mut restart: u16 = 0;
    let mut comps: Vec<CompInfo> = Vec::new();
    let mut width = 0u32;
    let mut height = 0u32;
    let mut seen_sof = false;
    let mut pos = 2usize;
    loop {
        // Find next marker prefix.
        if pos >= data.len() { return Err(Inc); }
        if data[pos] != 0xFF { return Err(Invalid("expected marker prefix")); }
        // Skip 0xFF padding.
        while pos < data.len() && data[pos] == 0xFF { pos += 1; }
        if pos >= data.len() { return Err(Inc); }
        let marker = data[pos];
        pos += 1;
        match marker {
            0x01 => continue, // TEM
            0xD8 => return Err(Invalid("duplicate SOI")),
            0xD9 => return Err(Invalid("EOI before SOS")),
            0x00 => return Err(Invalid("stuffed byte outside scan")),
            0xD0..=0xD7 => continue, // stray RST outside scan: skip
            _ => {}
        }
        // All remaining markers carry a length.
        let len = u16be(data, pos)? as usize;
        if len < 2 { return Err(Invalid("segment length too small")); }
        let seg_start = pos + 2;
        let seg_end = pos + len;
        if seg_end > data.len() { return Err(Inc); }
        let seg = &data[seg_start..seg_end];
        match marker {
            0xDB => {
                // DQT: one or more tables.
                let mut i = 0usize;
                while i < seg.len() {
                    let pq = seg[i] >> 4;
                    let tq = (seg[i] & 0xF) as usize;
                    if pq != 0 { return Err(Invalid("16-bit quantization table unsupported")); }
                    if tq > 3 { return Err(Invalid("quantization table id out of range")); }
                    if i + 1 + 64 > seg.len() { return Err(Invalid("short DQT segment")); }
                    quant[tq].copy_from_slice(&seg[i + 1..i + 65]);
                    qpresent[tq] = true;
                    i += 65;
                }
            }
            0xC4 => {
                // DHT: one or more tables.
                let mut i = 0usize;
                while i < seg.len() {
                    let tc = seg[i] >> 4;
                    let th = (seg[i] & 0xF) as usize;
                    if th > 1 { return Err(Invalid("huffman table id out of range")); }
                    if i + 17 > seg.len() { return Err(Invalid("short DHT segment")); }
                    let mut bits = [0u8; 16];
                    bits.copy_from_slice(&seg[i + 1..i + 17]);
                    let n: usize = bits.iter().map(|&b| b as usize).sum();
                    if i + 17 + n > seg.len() { return Err(Invalid("DHT values overrun segment")); }
                    let tab = HuffDec::from_bits_vals(&bits, &seg[i + 17..i + 17 + n])?;
                    if tc == 0 { dc[th] = Some(tab); } else { ac_t[th] = Some(tab); }
                    i += 17 + n;
                }
            }
            0xC0 | 0xC1 => {
                if seen_sof { return Err(Invalid("duplicate SOF")); }
                if seg.len() < 6 { return Err(Invalid("short SOF segment")); }
                let prec = seg[0];
                if prec != 8 { return Err(Invalid("sample precision unsupported")); }
                height = ((seg[1] as u32) << 8) | seg[2] as u32;
                width = ((seg[3] as u32) << 8) | seg[4] as u32;
                let nf = seg[5] as usize;
                if nf == 0 || nf > 4 { return Err(Invalid("component count out of range")); }
                if seg.len() < 6 + 3 * nf { return Err(Invalid("short SOF components")); }
                if width == 0 || height == 0 { return Err(Invalid("zero image dimension")); }
                comps.clear();
                for c in 0..nf {
                    let id = seg[6 + 3 * c];
                    let hv = seg[7 + 3 * c];
                    let tq = seg[8 + 3 * c];
                    if tq > 3 { return Err(Invalid("SOF quant table id out of range")); }
                    comps.push(CompInfo { id, h: hv >> 4, v: hv & 0xF, tq, dc: 0, ac: 0 });
                }
                check_sampling(&comps)?;
                seen_sof = true;
            }
            0xC2 => return Err(Invalid("progressive JPEG unsupported")),
            0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF | 0xCC | 0xDA => {
                if marker == 0xDA { break; }
                return Err(Invalid("unsupported frame type (not baseline Huffman)"));
            }
            0xDD => {
                if seg.len() < 2 { return Err(Invalid("short DRI segment")); }
                restart = ((seg[0] as u16) << 8) | seg[1] as u16;
            }
            _ => {
                // APPn/COM/DNL/unknown length-carrying markers: skip.
            }
        }
        if marker == 0xDA { break; }
        pos = seg_end;
    }
    // pos points at SOS length bytes; re-derive segment for SOS fields.
    // (The loop above breaks with pos just past the marker byte.)
    if !seen_sof { return Err(Invalid("SOS before SOF")); }
    let len = u16be(data, pos)? as usize;
    if len < 2 { return Err(Invalid("short SOS segment")); }
    let seg_start = pos + 2;
    let seg_end = pos + len;
    if seg_end > data.len() { return Err(Inc); }
    let seg = &data[seg_start..seg_end];
    if seg.len() < 4 { return Err(Invalid("short SOS")); }
    let ns = seg[0] as usize;
    if ns != comps.len() { return Err(Invalid("scan component count mismatch")); }
    if seg.len() < 1 + 2 * ns + 3 { return Err(Invalid("short SOS components")); }
    for s in 0..ns {
        let id = seg[1 + 2 * s];
        let sel = seg[2 + 2 * s];
        let comp = comps.iter_mut().find(|c| c.id == id).ok_or(Invalid("SOS component not in frame"))?;
        comp.dc = sel >> 4;
        comp.ac = sel & 0xF;
        if comp.dc > 1 || comp.ac > 1 { return Err(Invalid("SOS huffman table id out of range")); }
    }
    let ss = seg[1 + 2 * ns];
    let se = seg[2 + 2 * ns];
    let ah_al = seg[3 + 2 * ns];
    if ss != 0 || se != 63 || ah_al != 0 {
        return Err(Invalid("non-baseline spectral parameters unsupported"));
    }
    for c in &comps {
        if !qpresent[c.tq as usize] { return Err(Invalid("scan references undefined quantization table")); }
        if dc[c.dc as usize].is_none() || ac_t[c.ac as usize].is_none() {
            return Err(Invalid("scan references undefined huffman table"));
        }
    }
    // Fill required (non-optional) AC slots with placeholders when unused.
    let ac_full: [HuffDec; 2] = [
        ac_t[0].clone().unwrap_or(HuffDec { mincode: [0; 17], maxcode: [-1; 17], valptr: [0; 17], vals: Vec::new() }),
        ac_t[1].clone().unwrap_or(HuffDec { mincode: [0; 17], maxcode: [-1; 17], valptr: [0; 17], vals: Vec::new() }),
    ];
    let dc_full_present = dc;
    let parsed = ParsedHeader {
        comps,
        width,
        height,
        quant,
        qpresent,
        dc: dc_full_present,
        ac: ac_full,
        ac_opt: ac_t,
        restart,
    };
    Ok((parsed, seg_end))
}

// ---------------------------------------------------------------- register model

pub struct Jpeg {
    jcen: bool,
    cr_ie: u32, // interrupt enables + DMA enables (bits stored from CR)
    confr1: u32,
    confr2: u32,
    confr3: u32,
    confr4567: [u32; 4],
    // flags
    eocf: bool,
    hpdf: bool,
    error: bool,
    last_error: &'static str,
    running: bool,
    finished: bool,
    // datapath buffers (byte streams; DIR/DOR words are little-endian)
    input: Vec<u8>,
    output: Vec<u8>,
    out_pos: usize,
    // table memories
    qmem: [[u8; 64]; 4],
    huffmin: [u32; 16],
    huffbase: [u32; 32],
    huffsymb: [u8; 336],
    dhtmem: [u8; 412],
    huffenc_ac: [[u32; 88]; 2],
    huffenc_dc: [[u32; 8]; 2],
    // cached parsed header for two-phase decode flows
    header_cache: Option<ParsedHeader>,
}

impl Default for Jpeg {
    fn default() -> Self {
        Jpeg {
            jcen: false,
            cr_ie: 0,
            confr1: 0,
            confr2: 0,
            confr3: 0,
            confr4567: [0; 4],
            eocf: false,
            hpdf: false,
            error: false,
            last_error: "",
            running: false,
            finished: false,
            input: Vec::new(),
            output: Vec::new(),
            out_pos: 0,
            qmem: [[0; 64]; 4],
            huffmin: [0; 16],
            huffbase: [0; 32],
            huffsymb: [0; 336],
            dhtmem: [0; 412],
            huffenc_ac: [[0; 88]; 2],
            huffenc_dc: [[0; 8]; 2],
            header_cache: None,
        }
    }
}

impl Jpeg {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "JPEG" { Some(Box::new(Self::default())) } else { None }
    }

    /// Latched conversion error (scope probe for tests; guest-visible
    /// via SR bit 0 + EOCF).
    pub fn error(&self) -> bool { self.error }
    pub fn last_error(&self) -> &'static str { self.last_error }

    fn decode_mode(&self) -> bool { self.confr1 & (1 << 3) != 0 }
    fn hdr(&self) -> bool { self.confr1 & (1 << 8) != 0 }
    fn ncomp(&self) -> usize { ((self.confr1 & 0x3) + 1) as usize }
    fn colspace(&self) -> usize { ((self.confr1 >> 4) & 0x3) as usize }
    fn xsize(&self) -> u32 { (self.confr3 >> 16) & 0xFFFF }
    fn ysize(&self) -> u32 { (self.confr1 >> 16) & 0xFFFF }
    fn nmcu_reg(&self) -> usize { (self.confr2 & 0x03FF_FFFF) as usize + 1 }

    fn comp_cfg(&self, i: usize) -> CompInfo {
        let w = self.confr4567[i];
        CompInfo {
            id: (i + 1) as u8,
            h: ((w >> 12) & 0xF) as u8,
            v: ((w >> 8) & 0xF) as u8,
            tq: ((w >> 2) & 0x3) as u8,
            dc: (w & 0x1) as u8,
            ac: ((w >> 1) & 0x1) as u8,
        }
    }
    fn comps(&self) -> Vec<CompInfo> {
        (0..self.ncomp()).map(|i| self.comp_cfg(i)).collect()
    }

    fn sr(&self) -> u32 {
        let mut sr = SR_IFNFF; // unbounded input buffering (documented)
        if (self.input.len() as u32) < 32 { sr |= SR_IFTF; }
        let remaining = self.output.len() - self.out_pos.min(self.output.len());
        if remaining > 0 { sr |= SR_OFNEF; }
        if remaining >= 32 { sr |= SR_OFTF; }
        if self.eocf { sr |= SR_EOCF; }
        if self.hpdf { sr |= SR_HPDF; }
        if self.running && !self.finished { sr |= SR_COF; }
        if self.error { sr |= SR_ERROR; }
        sr
    }

    fn pend_irq(&self, sys: &System) {
        let sr = self.sr();
        let fire = (sr & SR_IFTF != 0 && self.cr_ie & (1 << 1) != 0)
            || (sr & SR_IFNFF != 0 && self.cr_ie & (1 << 2) != 0)
            || (sr & SR_OFTF != 0 && self.cr_ie & (1 << 3) != 0)
            || (sr & SR_OFNEF != 0 && self.cr_ie & (1 << 4) != 0)
            || (sr & SR_EOCF != 0 && self.cr_ie & (1 << 5) != 0)
            || (sr & SR_HPDF != 0 && self.cr_ie & (1 << 6) != 0);
        if fire {
            sys.p.nvic.borrow_mut().set_intr_pending(JPEG_IRQ);
        }
    }

    fn set_error(&mut self, sys: &System, msg: &'static str) {
        self.error = true;
        self.last_error = msg;
        self.eocf = true;
        self.finished = true;
        self.running = false;
        self.pend_irq(sys);
    }

    fn finish_ok(&mut self, sys: &System, out: Vec<u8>) {
        self.output = out;
        self.out_pos = 0;
        self.eocf = true;
        self.finished = true;
        self.running = false;
        self.pend_irq(sys);
    }

    fn start(&mut self, sys: &System) {
        if !self.jcen { return; }
        if self.finished {
            if self.eocf {
                // RM0433: a new conversion needs CEOCF first; START
                // writes while EOCF is latched are ignored here.
                return;
            }
            // Previous conversion acknowledged: fresh buffers/flags.
            self.input.clear();
            self.output.clear();
            self.out_pos = 0;
            self.error = false;
            self.last_error = "";
            self.hpdf = false;
            self.header_cache = None;
            self.finished = false;
        }
        self.running = true;
        self.try_convert(sys);
    }

    fn try_convert(&mut self, sys: &System) {
        if !self.running || self.finished || !self.jcen { return; }
        if self.decode_mode() {
            self.try_decode(sys);
        } else {
            self.try_encode(sys);
        }
    }

    // ---- encode -------------------------------------------------------

    fn enc_expected(&self, comps: &[CompInfo]) -> CResult<usize> {
        check_sampling(comps)?;
        for (i, c) in comps.iter().enumerate() {
            let nb = ((self.confr4567[i] >> 4) & 0xF) as usize;
            if nb + 1 != c.blocks() {
                return Err(Invalid("NB does not match HSF*VSF"));
            }
        }
        let blocks: usize = comps.iter().map(|c| c.blocks()).sum();
        Ok(self.nmcu_reg() * blocks * 64)
    }

    fn try_encode(&mut self, sys: &System) {
        let comps = self.comps();
        let expected = match self.enc_expected(&comps) {
            Ok(n) => n,
            Err(Invalid(m)) => { self.set_error(sys, m); return; }
            Err(Incomplete) => return,
        };
        if self.input.len() < expected { return; }
        match self.encode_run(&comps, 0) {
            Ok(out) => self.finish_ok(sys, out),
            Err(Invalid(m)) => self.set_error(sys, m),
            Err(Incomplete) => self.set_error(sys, "encode internal incomplete"),
        }
    }

    fn parse_dhtmem(&self, idx: usize, is_ac: bool) -> Option<CResult<HuffEnc>> {
        let (off, cap) = match (idx, is_ac) {
            (0, false) => (0usize, 28usize),
            (0, true) => (28, 178),
            (1, false) => (206, 28),
            _ => (234, 178),
        };
        let seg = &self.dhtmem[off..off + cap];
        if seg.iter().all(|&b| b == 0) { return None; }
        let mut bits = [0u8; 16];
        bits.copy_from_slice(&seg[0..16]);
        let n: usize = bits.iter().map(|&b| b as usize).sum();
        if 16 + n > cap { return Some(Err(Invalid("DHTMEM table overruns its slot"))); }
        Some(HuffEnc::from_bits_vals(&bits, &seg[16..16 + n]))
    }

    fn parse_huffenc(&self, idx: usize, is_ac: bool) -> Option<CResult<HuffEnc>> {
        let mut pairs: Vec<(u8, u8)> = Vec::new();
        if is_ac {
            for (entry, word) in self.huffenc_ac[idx].iter().enumerate() {
                for half in 0..2 {
                    let e = entry * 2 + half;
                    if e > 161 { continue; }
                    let v = if half == 0 { word & 0xFFF } else { (word >> 16) & 0xFFF };
                    let len = ((v >> 8) & 0xF) as u8;
                    if len == 0 { continue; }
                    let sym: u8 = if e == 160 {
                        0x00
                    } else if e == 161 {
                        0xF0
                    } else {
                        let run = (e / 10) as u8;
                        let size = ((e % 10) + 1) as u8;
                        (run << 4) | size
                    };
                    pairs.push((sym, len + 1));
                }
            }
        } else {
            for (entry, word) in self.huffenc_dc[idx].iter().enumerate() {
                for half in 0..2 {
                    let e = entry * 2 + half;
                    if e > 11 { continue; }
                    let v = if half == 0 { word & 0xFFF } else { (word >> 16) & 0xFFF };
                    let len = ((v >> 8) & 0xF) as u8;
                    if len == 0 { continue; }
                    pairs.push((e as u8, len + 1));
                }
            }
        }
        if pairs.is_empty() {
            None
        } else {
            Some(HuffEnc::from_symbol_lengths(&pairs))
        }
    }

    fn enc_table(&self, idx: usize, is_ac: bool) -> CResult<HuffEnc> {
        if let Some(r) = self.parse_dhtmem(idx, is_ac) { return r; }
        if let Some(r) = self.parse_huffenc(idx, is_ac) { return r; }
        Err(Invalid("huffman table not programmed (DHTMEM/HUFFENC empty)"))
    }

    fn encode_run(&self, comps: &[CompInfo], restart_interval: u16) -> CResult<Vec<u8>> {
        // Build only the tables referenced by some component: an
        // unprogrammed table 1 must not fail a table-0-only encode.
        let mut dc_tabs: [Option<HuffEnc>; 2] = [None, None];
        let mut ac_tabs: [Option<HuffEnc>; 2] = [None, None];
        for c in comps {
            if dc_tabs[c.dc as usize].is_none() {
                dc_tabs[c.dc as usize] = Some(self.enc_table(c.dc as usize, false)?);
            }
            if ac_tabs[c.ac as usize].is_none() {
                ac_tabs[c.ac as usize] = Some(self.enc_table(c.ac as usize, true)?);
            }
        }
        for c in comps {
            if self.qmem[c.tq as usize].iter().any(|&q| q == 0) {
                return Err(Invalid("quantization table has zero entries (unprogrammed QMEM)"));
            }
        }
        let mut bw = BitWriter::new();
        let nmcu = self.nmcu_reg();
        let mut dc_pred = [0i32; 4];
        let mut cursor = 0usize;
        for mcu in 0..nmcu {
            if restart_interval > 0 && mcu > 0 && (mcu as u32) % restart_interval as u32 == 0 {
                bw.align_byte();
                bw.out.push(0xFF);
                bw.out.push(0xD0 + (((mcu / restart_interval as usize) - 1) % 8) as u8);
                dc_pred = [0; 4];
            }
            for (ci, comp) in comps.iter().enumerate() {
                for _ in 0..comp.blocks() {
                    let mut samples = [0u8; 64];
                    samples.copy_from_slice(&self.input[cursor..cursor + 64]);
                    cursor += 64;
                    let f = fdct_block(&samples);
                    let qt = &self.qmem[comp.tq as usize];
                    let mut zz = [0i32; 64];
                    for i in 0..64 {
                        zz[i] = quantize(f[ZIGZAG[i]], qt[i] as i32);
                    }
                    encode_block(&mut bw, dc_tabs[comp.dc as usize].as_ref().unwrap(), ac_tabs[comp.ac as usize].as_ref().unwrap(), &mut dc_pred[ci], &zz)?;
                }
            }
        }
        bw.align_pad();
        let scan = bw.out;
        if !self.hdr() && restart_interval == 0 {
            return Ok(scan);
        }
        // Header generation (HDR=1), or the internal restart test path.
        let mut out: Vec<u8> = Vec::new();
        if self.hdr() {
            out.extend_from_slice(&[0xFF, 0xD8]);
            let nqt = self.colspace() + 1;
            for tid in 0..nqt {
                out.extend_from_slice(&[0xFF, 0xDB, 0x00, 0x43, tid as u8]);
                out.extend_from_slice(&self.qmem[tid]);
            }
            // SOF0
            let sof_len = 8 + 3 * comps.len();
            out.extend_from_slice(&[0xFF, 0xC0]);
            out.extend_from_slice(&(sof_len as u16).to_be_bytes());
            out.push(8);
            out.extend_from_slice(&(self.ysize() as u16).to_be_bytes());
            out.extend_from_slice(&(self.xsize() as u16).to_be_bytes());
            out.push(comps.len() as u8);
            for c in comps {
                out.push(c.id);
                out.push((c.h << 4) | c.v);
                out.push(c.tq);
            }
            // DHT for referenced tables (DC then AC per index).
            let need_dc = [comps.iter().any(|c| c.dc == 0), comps.iter().any(|c| c.dc == 1)];
            let need_ac = [comps.iter().any(|c| c.ac == 0), comps.iter().any(|c| c.ac == 1)];
            for idx in 0..2 {
                if need_dc[idx] {
                    emit_dht(&mut out, 0, idx as u8, dc_tabs[idx].as_ref().unwrap());
                }
                if need_ac[idx] {
                    emit_dht(&mut out, 1, idx as u8, ac_tabs[idx].as_ref().unwrap());
                }
            }
            // SOS
            out.extend_from_slice(&[0xFF, 0xDA]);
            out.extend_from_slice(&((6 + 2 * comps.len()) as u16).to_be_bytes());
            out.push(comps.len() as u8);
            for c in comps {
                out.push(c.id);
                out.push((c.dc << 4) | c.ac);
            }
            out.extend_from_slice(&[0x00, 0x3F, 0x00]);
        }
        if restart_interval > 0 {
            // Internal test path only (no DRI register exists):
            // insert the DRI segment right after SOI when a header
            // was generated, else at the head of the scan output.
            let mut dri = vec![0xFF, 0xDD, 0x00, 0x04];
            dri.extend_from_slice(&restart_interval.to_be_bytes());
            let at = if out.len() >= 2 && out[0] == 0xFF && out[1] == 0xD8 { 2 } else { 0 };
            out.splice(at..at, dri);
        }
        out.extend_from_slice(&scan);
        if self.hdr() {
            out.extend_from_slice(&[0xFF, 0xD9]);
        }
        Ok(out)
    }

    // ---- decode -------------------------------------------------------

    fn try_decode(&mut self, sys: &System) {
        if self.hdr() {
            // Fresh header parse when the buffer starts a stream;
            // otherwise reuse the cached header (two-phase flows).
            let starts_stream = self.input.len() >= 2 && self.input[0] == 0xFF && self.input[1] == 0xD8;
            let (parsed, scan_start) = if starts_stream {
                match parse_header(&self.input) {
                    Ok(v) => v,
                    Err(Incomplete) => return,
                    Err(Invalid(m)) => { self.set_error(sys, m); return; }
                }
            } else if let Some(p) = &self.header_cache {
                (p.clone(), 0usize)
            } else if self.input.len() < 2 {
                return;
            } else {
                self.set_error(sys, "not a JPEG stream (missing SOI)");
                return;
            };
            self.header_cache = Some(parsed.clone());
            self.populate_from_parsed(&parsed);
            if !self.hpdf {
                self.hpdf = true;
                self.pend_irq(sys);
            }
            let total = match tally_mcus(parsed.width, parsed.height, &parsed.comps) {
                Ok(n) => n,
                Err(Invalid(m)) => { self.set_error(sys, m); return; }
                Err(Incomplete) => unreachable!(),
            };
            let plan = DecPlan {
                comps: parsed.comps.clone(),
                total_mcus: total,
                quant: parsed.quant,
                dc: [
                    parsed.dc[0].clone().unwrap_or(HuffDec { mincode: [0; 17], maxcode: [-1; 17], valptr: [0; 17], vals: Vec::new() }),
                    parsed.dc[1].clone().unwrap_or(HuffDec { mincode: [0; 17], maxcode: [-1; 17], valptr: [0; 17], vals: Vec::new() }),
                ],
                ac: parsed.ac.clone(),
                restart: parsed.restart,
            };
            let scan = &self.input[scan_start..];
            match decode_scan(&plan, scan) {
                Ok(out) => self.finish_ok(sys, out),
                Err(Incomplete) => { /* wait for more DIR data */ }
                Err(Invalid(m)) => self.set_error(sys, m),
            }
        } else {
            // Header parsing disabled: CONFR/QMEM/HUFF* memories rule.
            let comps = self.comps();
            if let Err(Invalid(m)) = check_sampling(&comps) {
                // Only error once a conversion was actually started
                // with data present; an all-zero config with no input
                // yet is just an unconfigured codec waiting.
                if !self.input.is_empty() || self.running {
                    self.set_error(sys, m);
                }
                return;
            }
            let plan = match self.plan_from_registers(&comps) {
                Ok(p) => p,
                Err(Invalid(m)) => {
                    if !self.input.is_empty() {
                        self.set_error(sys, m);
                    }
                    return;
                }
                Err(Incomplete) => return,
            };
            match decode_scan(&plan, &self.input.clone()) {
                Ok(out) => self.finish_ok(sys, out),
                Err(Incomplete) => {}
                Err(Invalid(m)) => self.set_error(sys, m),
            }
        }
    }

    fn plan_from_registers(&self, comps: &[CompInfo]) -> CResult<DecPlan> {
        let dc = [self.huffdec_from_ram(0, false)?, self.huffdec_from_ram(1, false)?];
        let ac = [self.huffdec_from_ram(0, true)?, self.huffdec_from_ram(1, true)?];
        let total = self.nmcu_reg();
        Ok(DecPlan {
            comps: comps.to_vec(),
            total_mcus: total,
            quant: self.qmem,
            dc,
            ac,
            restart: 0,
        })
    }

    /// Reconstruct a decode table from HUFFSYMB+HUFFBASE (inferred
    /// packing, see file header): BASE holds per-length first-symbol
    /// indices; symbol counts are the BASE diffs; canonical mincodes
    /// are recomputed from the counts.
    fn huffdec_from_ram(&self, idx: usize, is_ac: bool) -> CResult<HuffDec> {
        // Segment layout (inferred, RM segmentation): AC0 @0 (162),
        // DC shared @162 (12), AC1 @174 (162). BASE segments:
        // AC0 words 0..7, DC0 8..15, AC1 16..23, DC1 24..31.
        let (sym_off, sym_count, base_word0) = match (idx, is_ac) {
            (0, true) => (0usize, 162usize, 0usize),
            (0, false) => (162, 12, 8),
            (1, true) => (174, 162, 16),
            _ => (162, 12, 24), // DC1 shares the DC symbol segment
        };
        let mut valptr = [0i32; 17];
        for l in 1..=16usize {
            let e = l - 1;
            let word = self.huffbase[base_word0 + e / 2];
            valptr[l] = if e % 2 == 0 { (word & 0x1FF) as i32 } else { ((word >> 16) & 0x1FF) as i32 };
        }
        let mut counts = [0u16; 17];
        for l in 1..16usize {
            let d = valptr[l + 1] - valptr[l];
            if d < 0 { return Err(Invalid("HUFFBASE not monotonic")); }
            counts[l] = d as u16;
        }
        let last = valptr[16] - if counts[16] > 0 { 0 } else { 0 };
        let _ = last;
        let c16 = sym_count as i32 - valptr[16];
        if c16 < 0 { return Err(Invalid("HUFFBASE exceeds symbol segment")); }
        counts[16] = c16 as u16;
        let total: usize = counts.iter().map(|&c| c as usize).sum();
        if total > sym_count { return Err(Invalid("HUFFBASE counts exceed segment")); }
        let vals: Vec<u8> = self.huffsymb[sym_off..sym_off + total].to_vec();
        HuffDec::from_counts(&counts, &vals)
    }

    /// Header-parser side effects on the register file + memories.
    fn populate_from_parsed(&mut self, p: &ParsedHeader) {
        let nc = p.comps.len();
        let distinct_q = {
            let mut seen = [false; 4];
            for c in &p.comps { seen[c.tq as usize] = true; }
            seen.iter().filter(|&&s| s).count()
        };
        let colspace = if nc == 1 { 0 } else if nc == 4 { 3 } else if distinct_q > 2 { 2 } else { 1 };
        let mut c1 = self.confr1 & ((1 << 8) | (1 << 3)); // keep HDR, DE
        c1 |= (nc as u32 - 1) & 0x3;
        c1 |= ((nc as u32 - 1) & 0x3) << 6;
        c1 |= (colspace as u32) << 4;
        c1 |= (p.height & 0xFFFF) << 16;
        self.confr1 = c1;
        let total = tally_mcus(p.width, p.height, &p.comps).unwrap_or(1);
        self.confr2 = (total.saturating_sub(1) as u32) & 0x03FF_FFFF;
        self.confr3 = (p.width & 0xFFFF) << 16;
        for i in 0..4 {
            self.confr4567[i] = if i < nc {
                let c = &p.comps[i];
                ((c.h as u32) << 12) | ((c.v as u32) << 8)
                    | (((c.blocks() - 1) as u32) << 4)
                    | ((c.tq as u32) << 2) | ((c.ac as u32) << 1) | (c.dc as u32)
            } else {
                0
            };
        }
        for t in 0..4 {
            if p.qpresent[t] {
                self.qmem[t] = p.quant[t];
            }
        }
        // HUFFSYMB/BASE/MIN (inferred packing — see file header).
        self.huffsymb = [0; 336];
        self.huffbase = [0; 32];
        self.huffmin = [0; 16];
        let write_symb = |symb: &mut [u8; 336], off: usize, vals: &[u8]| {
            let n = vals.len().min(336 - off);
            symb[off..off + n].copy_from_slice(&vals[..n]);
        };
        if let Some(t) = &p.ac_opt[0] { write_symb(&mut self.huffsymb, 0, &t.vals); }
        if let Some(t) = &p.dc[0] { write_symb(&mut self.huffsymb, 162, &t.vals); }
        // DC1 shares the DC symbol slot when DC0 was not parsed.
        if p.dc[0].is_none() {
            if let Some(t) = &p.dc[1] { write_symb(&mut self.huffsymb, 162, &t.vals); }
        }
        if let Some(t) = &p.ac_opt[1] { write_symb(&mut self.huffsymb, 174, &t.vals); }
        let tables: [Option<&HuffDec>; 4] = [
            p.ac_opt[0].as_ref(), p.dc[0].as_ref(), p.ac_opt[1].as_ref(), p.dc[1].as_ref(),
        ];
        for (ti, tab) in tables.iter().enumerate() {
            let Some(tab) = tab else { continue };
            // BASE segment words ti*8..ti*8+7, entry l-1 = valptr[l]
            // (cumulative count before length l).
            let mut vptr = [0i32; 17];
            let mut minc = [0i32; 17];
            for l in 1..=16usize {
                vptr[l] = tab.valptr[l];
                minc[l] = tab.mincode[l];
            }
            for l in 1..=16usize {
                let e = l - 1;
                let w = ti * 8 + e / 2;
                if e % 2 == 0 {
                    self.huffbase[w] = (self.huffbase[w] & !0x1FF) | (vptr[l] as u32 & 0x1FF);
                } else {
                    self.huffbase[w] = (self.huffbase[w] & !(0x1FF << 16)) | (((vptr[l] as u32) & 0x1FF) << 16);
                }
            }
            // MIN: 100-bit field, mincode[l] in 6-bit slot l-1
            // (packed by hand across word boundaries; no u128 — the
            // wasm32 target would software-emulate it).
            for l in 1..=16usize {
                let v = (minc[l] as u32) & 0x3F;
                let bitpos = 6 * (l - 1);
                let w = ti * 4 + bitpos / 32;
                let sh = (bitpos % 32) as u32;
                self.huffmin[w] |= v << sh;
                if sh > 26 {
                    // Slot straddles into the next word.
                    self.huffmin[w + 1] |= v >> (32 - sh);
                }
            }
        }
    }

    // ---- register access ----------------------------------------------

    fn word_from_bytes(&self, bytes: &[u8]) -> u32 {
        let mut w = 0u32;
        for (i, b) in bytes.iter().enumerate() {
            w |= (*b as u32) << (8 * i);
        }
        w
    }
}

fn emit_dht(out: &mut Vec<u8>, tc: u8, tid: u8, tab: &HuffEnc) {
    let n = tab.vals.len();
    let len = (2 + 1 + 16 + n) as u16;
    out.extend_from_slice(&[0xFF, 0xC4]);
    out.extend_from_slice(&len.to_be_bytes());
    out.push((tc << 4) | tid);
    out.extend_from_slice(&tab.bits);
    out.extend_from_slice(&tab.vals);
}

impl Peripheral for Jpeg {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => 0, // CONFR0 START reads 0
            0x04 => self.confr1,
            0x08 => self.confr2,
            0x0C => self.confr3,
            0x10..=0x1C => self.confr4567[((offset - 0x10) / 4) as usize],
            0x30 => (self.cr_ie & (CR_IE_MASK | CR_EXTRA_MASK)) | if self.jcen { CR_JCEN } else { 0 },
            0x34 => self.sr(),
            0x38 => 0, // CFR is write-only (reads 0)
            0x40 => 0, // DIR is write-only
            0x44 => {
                // DOR: little-endian word from the output stream.
                if self.out_pos >= self.output.len() {
                    return 0;
                }
                let mut w = 0u32;
                for i in 0..4 {
                    let p = self.out_pos + i;
                    if p < self.output.len() {
                        w |= (self.output[p] as u32) << (8 * i);
                    }
                }
                self.out_pos = (self.out_pos + 4).min(self.output.len());
                self.pend_irq(sys);
                w
            }
            0x50..0x150 => {
                let idx = ((offset - 0x50) / 4) as usize;
                let t = idx / 16;
                let w = idx % 16;
                self.word_from_bytes(&self.qmem[t][w * 4..w * 4 + 4])
            }
            0x150..0x190 => self.huffmin[((offset - 0x150) / 4) as usize],
            0x190..0x210 => self.huffbase[((offset - 0x190) / 4) as usize],
            0x210..0x360 => {
                let w = ((offset - 0x210) / 4) as usize;
                self.word_from_bytes(&self.huffsymb[w * 4..w * 4 + 4])
            }
            0x360..0x4FC => {
                let w = ((offset - 0x360) / 4) as usize;
                self.word_from_bytes(&self.dhtmem[w * 4..(w + 1) * 4])
            }
            0x500..0x660 => self.huffenc_ac[0][((offset - 0x500) / 4) as usize],
            0x660..0x7C0 => self.huffenc_ac[1][((offset - 0x660) / 4) as usize],
            0x7C0..0x7E0 => self.huffenc_dc[0][((offset - 0x7C0) / 4) as usize],
            0x7E0..0x800 => self.huffenc_dc[1][((offset - 0x7E0) / 4) as usize],
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                if value & 1 != 0 {
                    self.start(sys);
                } else {
                    self.running = false;
                }
            }
            0x04 => { self.confr1 = value & 0xFFFF_01FB; }
            0x08 => { self.confr2 = value & 0x03FF_FFFF; }
            0x0C => { self.confr3 = value & 0xFFFF_0000; }
            0x10..=0x1C => {
                self.confr4567[((offset - 0x10) / 4) as usize] = value & 0xFFFF;
            }
            0x30 => {
                let new_jcen = value & CR_JCEN != 0;
                if self.jcen && !new_jcen {
                    // JCEN 1->0: internal registers reset (RM0433).
                    self.confr1 = 0;
                    self.confr2 = 0;
                    self.confr3 = 0;
                    self.confr4567 = [0; 4];
                    self.input.clear();
                    self.output.clear();
                    self.out_pos = 0;
                    self.eocf = false;
                    self.hpdf = false;
                    self.error = false;
                    self.last_error = "";
                    self.running = false;
                    self.finished = false;
                    self.header_cache = None;
                }
                self.jcen = new_jcen;
                self.cr_ie = value & (CR_IE_MASK | CR_EXTRA_MASK);
                if value & CR_IFF != 0 {
                    self.input.clear();
                }
                if value & CR_OFF != 0 {
                    self.output.clear();
                    self.out_pos = 0;
                }
                self.pend_irq(sys);
            }
            0x34 => {} // SR is read-only
            0x38 => {
                if value & (1 << 5) != 0 {
                    // CEOCF: only clearable with the output FIFO empty.
                    if self.out_pos >= self.output.len() {
                        self.eocf = false;
                        self.finished = false;
                    }
                }
                if value & (1 << 6) != 0 {
                    self.hpdf = false;
                }
            }
            0x40 => {
                // DIR: little-endian stream word.
                for i in 0..4 {
                    self.input.push(((value >> (8 * i)) & 0xFF) as u8);
                }
                if self.running {
                    self.try_convert(sys);
                }
                self.pend_irq(sys);
            }
            0x44 => {} // DOR is read-only
            0x50..0x150 => {
                let idx = ((offset - 0x50) / 4) as usize;
                let t = idx / 16;
                let w = idx % 16;
                for i in 0..4 {
                    self.qmem[t][w * 4 + i] = ((value >> (8 * i)) & 0xFF) as u8;
                }
            }
            0x150..0x190 => { self.huffmin[((offset - 0x150) / 4) as usize] = value; }
            0x190..0x210 => { self.huffbase[((offset - 0x190) / 4) as usize] = value; }
            0x210..0x360 => {
                let w = ((offset - 0x210) / 4) as usize;
                for i in 0..4 {
                    self.huffsymb[w * 4 + i] = ((value >> (8 * i)) & 0xFF) as u8;
                }
            }
            0x360..0x4FC => {
                let w = ((offset - 0x360) / 4) as usize;
                for i in 0..4 {
                    self.dhtmem[w * 4 + i] = ((value >> (8 * i)) & 0xFF) as u8;
                }
            }
            0x500..0x660 => { self.huffenc_ac[0][((offset - 0x500) / 4) as usize] = value; }
            0x660..0x7C0 => { self.huffenc_ac[1][((offset - 0x660) / 4) as usize] = value; }
            0x7C0..0x7E0 => { self.huffenc_dc[0][((offset - 0x7C0) / 4) as usize] = value; }
            0x7E0..0x800 => { self.huffenc_dc[1][((offset - 0x7E0) / 4) as usize] = value; }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIL16_JPG: &[u8] = &[
    0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x02, 0x01, 0x01, 0x01, 0x01, 0x01, 0x02,
    0x01, 0x01, 0x01, 0x02, 0x02, 0x02, 0x02, 0x02, 0x04, 0x03, 0x02, 0x02, 0x02, 0x02, 0x05, 0x04,
    0x04, 0x03, 0x04, 0x06, 0x05, 0x06, 0x06, 0x06, 0x05, 0x06, 0x06, 0x06, 0x07, 0x09, 0x08, 0x06,
    0x07, 0x09, 0x07, 0x06, 0x06, 0x08, 0x0b, 0x08, 0x09, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x06, 0x08,
    0x0b, 0x0c, 0x0b, 0x0a, 0x0c, 0x09, 0x0a, 0x0a, 0x0a, 0xff, 0xdb, 0x00, 0x43, 0x01, 0x02, 0x02,
    0x02, 0x02, 0x02, 0x02, 0x05, 0x03, 0x03, 0x05, 0x0a, 0x07, 0x06, 0x07, 0x0a, 0x0a, 0x0a, 0x0a,
    0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a,
    0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a,
    0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0xff, 0xc0,
    0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x10, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11,
    0x01, 0xff, 0xc4, 0x00, 0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09,
    0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05,
    0x05, 0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
    0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23,
    0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17,
    0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a,
    0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a,
    0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a,
    0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99,
    0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7,
    0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5,
    0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1,
    0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xff, 0xc4, 0x00, 0x1f, 0x01, 0x00, 0x03,
    0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x11, 0x00,
    0x02, 0x01, 0x02, 0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77, 0x00,
    0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13,
    0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15,
    0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27,
    0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88,
    0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6,
    0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4,
    0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2,
    0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9,
    0xfa, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0x28,
    0x03, 0x73, 0xe2, 0xc7, 0x59, 0x7e, 0x86, 0xbc, 0xff, 0x00, 0x0f, 0x7e, 0xc9, 0xf9, 0x0f, 0xd1,
    0x77, 0x7a, 0x1f, 0x23, 0x0e, 0xbd, 0x03, 0xf5, 0xe3, 0x73, 0xe2, 0xc7, 0x59, 0x7e, 0x86, 0xbc,
    0xff, 0x00, 0x0f, 0x7e, 0xc9, 0xf9, 0x0f, 0xd1, 0x77, 0x7a, 0x1f, 0x23, 0xff, 0xd9,
    ];

    fn scaled_quant(base: &[u8; 64], quality: u32, mul: u32) -> [u8; 64] {
        let scale = if quality < 50 { 5000 / quality } else { 200 - 2 * quality };
        let mut out = [0u8; 64];
        for i in 0..64 {
            let v = (base[i] as u32 * scale * mul + 50) / 100;
            out[i] = v.clamp(1, 255) as u8;
        }
        out
    }

    fn write_qmem(j: &mut Jpeg, sys: &System, tid: usize, zigzag_table: &[u8; 64]) {
        for w in 0..16 {
            let mut word = 0u32;
            for i in 0..4 {
                word |= (zigzag_table[w * 4 + i] as u32) << (8 * i);
            }
            j.write(sys, 0x50 + 0x40 * tid as u32 + 4 * w as u32, word);
        }
    }

    fn write_dhtmem(j: &mut Jpeg, sys: &System) {
        let mut buf = [0u8; 412];
        let put = |buf: &mut [u8; 412], off: usize, bits: &[u8], vals: &[u8]| {
            buf[off..off + 16].copy_from_slice(bits);
            buf[off + 16..off + 16 + vals.len()].copy_from_slice(vals);
        };
        put(&mut buf, 0, &STD_DC_LUM_BITS, &STD_DC_LUM_VALS);
        put(&mut buf, 28, &STD_AC_LUM_BITS, &STD_AC_LUM_VALS);
        put(&mut buf, 206, &STD_DC_CHROM_BITS, &STD_DC_CHROM_VALS);
        put(&mut buf, 234, &STD_AC_CHROM_BITS, &STD_AC_CHROM_VALS);
        for w in 0..103 {
            let word = u32::from_le_bytes([buf[w * 4], buf[w * 4 + 1], buf[w * 4 + 2], buf[w * 4 + 3]]);
            j.write(sys, 0x360 + 4 * w as u32, word);
        }
    }

    fn write_huffenc(j: &mut Jpeg, sys: &System) {
        // Mirror the HAL programming: canonical codes, low 8 bits +
        // (len-1) per entry, AC symbol index mapping of
        // JPEG_ACHuff_BitsVals_To_SizeCodes.
        let dc0 = HuffEnc::from_bits_vals(&STD_DC_LUM_BITS, &STD_DC_LUM_VALS).unwrap();
        let dc1 = HuffEnc::from_bits_vals(&STD_DC_CHROM_BITS, &STD_DC_CHROM_VALS).unwrap();
        let ac0 = HuffEnc::from_bits_vals(&STD_AC_LUM_BITS, &STD_AC_LUM_VALS).unwrap();
        let ac1 = HuffEnc::from_bits_vals(&STD_AC_CHROM_BITS, &STD_AC_CHROM_VALS).unwrap();
        let pack_dc = |j: &mut Jpeg, sys: &System, idx: usize, tab: &HuffEnc| {
            let base = 0x7C0 + 0x20 * idx;
            // entries 12..15 := 0x0FFF (HAL default fill)
            let mut entries = [0x0FFFu32; 16];
            for s in 0..12 {
                entries[s] = (((tab.len[s] as u32 - 1) & 0xF) << 8) | (tab.code[s] & 0xFF);
            }
            for w in 0..8 {
                let word = entries[w * 2] | (entries[w * 2 + 1] << 16);
                j.write(sys, base as u32 + 4 * w as u32, word);
            }
        };
        pack_dc(j, sys, 0, &dc0);
        pack_dc(j, sys, 1, &dc1);
        let pack_ac = |j: &mut Jpeg, sys: &System, idx: usize, tab: &HuffEnc| {
            let base = 0x500 + 0x160 * idx;
            let mut entries = [0x0FFFu32; 176];
            // internal locations 162..175 (HAL defaults)
            for e in 168..176 {
                entries[e] = 0x0FD0 + (e - 168) as u32;
            }
            for sym in 0..256usize {
                let len = tab.len[sym];
                if len == 0 { continue; }
                let e: usize = if sym == 0x00 {
                    160
                } else if sym == 0xF0 {
                    161
                } else {
                    ((sym >> 4) as usize) * 10 + ((sym & 0xF) as usize) - 1
                };
                entries[e] = (((len as u32 - 1) & 0xF) << 8) | (tab.code[sym] & 0xFF);
            }
            for w in 0..88 {
                let word = entries[w * 2] | (entries[w * 2 + 1] << 16);
                j.write(sys, base as u32 + 4 * w as u32, word);
            }
        };
        pack_ac(j, sys, 0, &ac0);
        pack_ac(j, sys, 1, &ac1);
    }

    fn program_tables(j: &mut Jpeg, sys: &System, quality: u32, quant_mul: u32) {
        write_qmem(j, sys, 0, &scaled_quant(&STD_QUANT_LUM, quality, quant_mul));
        write_qmem(j, sys, 1, &scaled_quant(&STD_QUANT_CHROM, quality, quant_mul));
        write_dhtmem(j, sys);
        write_huffenc(j, sys);
    }

    fn feed(j: &mut Jpeg, sys: &System, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() {
            let mut w = 0u32;
            for k in 0..4 {
                if i + k < bytes.len() {
                    w |= (bytes[i + k] as u32) << (8 * k);
                }
            }
            j.write(sys, 0x40, w);
            i += 4;
        }
    }

    fn drain(j: &mut Jpeg, sys: &System) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            if j.read(sys, 0x34) & SR_OFNEF == 0 { break; }
            let remaining = j.output.len() - j.out_pos;
            let w = j.read(sys, 0x44);
            for k in 0..remaining.min(4) {
                out.push(((w >> (8 * k)) & 0xFF) as u8);
            }
        }
        out
    }

    /// Raster YCbCr image -> MCU-block-ordered bytes for 4:4:4.
    fn raster_to_mcu444(img: &[(u8, u8, u8)], w: usize, h: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut by = 0;
        while by < h {
            let mut bx = 0;
            while bx < w {
                for c in 0..3 {
                    for y in 0..8 {
                        for x in 0..8 {
                            let p = img[(by + y) * w + bx + x];
                            out.push(match c { 0 => p.0, 1 => p.1, _ => p.2 });
                        }
                    }
                }
                bx += 8;
            }
            by += 8;
        }
        out
    }

    fn mcu444_to_raster(mcu: &[u8], w: usize, h: usize) -> Vec<(u8, u8, u8)> {
        let mut img = vec![(0u8, 0u8, 0u8); w * h];
        let mut cur = mcu.chunks_exact(64);
        let mut by = 0;
        while by < h {
            let mut bx = 0;
            while bx < w {
                let blocks: Vec<&[u8]> = (0..3).map(|_| cur.next().unwrap()).collect();
                for y in 0..8 {
                    for x in 0..8 {
                        let p = &mut img[(by + y) * w + bx + x];
                        p.0 = blocks[0][y * 8 + x];
                        p.1 = blocks[1][y * 8 + x];
                        p.2 = blocks[2][y * 8 + x];
                    }
                }
                bx += 8;
            }
            by += 8;
        }
        img
    }

    fn config_encode444(j: &mut Jpeg, sys: &System, w: u32, h: u32, hdr: bool) {
        j.write(sys, 0x30, CR_JCEN);
        let nmcu = (w / 8) * (h / 8);
        let mut c1 = ((h & 0xFFFF) << 16) | (2 << 0) | (1 << 4) | ((2) << 6);
        if hdr { c1 |= 1 << 8; }
        j.write(sys, 0x04, c1);
        j.write(sys, 0x08, nmcu - 1);
        j.write(sys, 0x0C, w << 16);
        let comp = |hsf: u32, vsf: u32, nb: u32, qt: u32, ha: u32, hd: u32| {
            (hsf << 12) | (vsf << 8) | (nb << 4) | (qt << 2) | (ha << 1) | hd
        };
        j.write(sys, 0x10, comp(1, 1, 0, 0, 0, 0));
        j.write(sys, 0x14, comp(1, 1, 0, 1, 1, 1));
        j.write(sys, 0x18, comp(1, 1, 0, 1, 1, 1));
        j.write(sys, 0x1C, 0);
    }

    fn test_image() -> Vec<(u8, u8, u8)> {
        // 16x16: left half solid grey 128, right half smooth gradients.
        let mut img = Vec::new();
        for y in 0..16u32 {
            for x in 0..16u32 {
                let (yy, cb, cr) = if x < 8 {
                    (128u8, 128u8, 128u8)
                } else {
                    let g = 32 + (x - 8) * 20;
                    (g as u8, (90 + x * 3) as u8, (168 - y * 4) as u8)
                };
                img.push((yy, cb, cr));
            }
        }
        img
    }

    #[test]
    fn reset_seats_match_rm0433() {
        let sys = crate::system::test_dummy_system();
        let mut j = Jpeg::default();
        // SR reset value 0x0000_0006: IFTF | IFNFF.
        assert_eq!(j.read(&sys, 0x34), 0x06, "SR reset: IFTF|IFNFF");
        assert_eq!(j.read(&sys, 0x00), 0, "CONFR0 reads 0");
        assert_eq!(j.read(&sys, 0x04), 0);
        assert_eq!(j.read(&sys, 0x08), 0);
        assert_eq!(j.read(&sys, 0x0C), 0);
        assert_eq!(j.read(&sys, 0x10), 0);
        assert_eq!(j.read(&sys, 0x30), 0, "CR reset 0 (JCEN off, no IEs)");
        assert_eq!(j.read(&sys, 0x44), 0, "DOR empty reads 0");
        assert_eq!(j.read(&sys, 0x50), 0, "QMEM0 word0 reset (model: 0; silicon XXXX)");
        assert!(!j.error());
    }

    #[test]
    fn register_write_masks_and_readbacks() {
        let sys = crate::system::test_dummy_system();
        let mut j = Jpeg::default();
        j.write(&sys, 0x04, 0xFFFF_FFFF);
        assert_eq!(j.read(&sys, 0x04), 0xFFFF_01FB, "CONFR1 reserved bits dropped");
        j.write(&sys, 0x08, 0xFFFF_FFFF);
        assert_eq!(j.read(&sys, 0x08), 0x03FF_FFFF, "CONFR2 NMCU is 26 bits");
        j.write(&sys, 0x0C, 0xFFFF_FFFF);
        assert_eq!(j.read(&sys, 0x0C), 0xFFFF_0000, "CONFR3 XSIZE<<16 only");
        j.write(&sys, 0x10, 0xFFFF_FFFF);
        assert_eq!(j.read(&sys, 0x10), 0x0000_FFFF, "CONFR4 low 16 bits only");
        j.write(&sys, 0x30, 0x7FFF);
        // stored: JCEN + IEs bits1..6 + IDMAEN/ODMAEN; IFF/OFF read 0.
        assert_eq!(j.read(&sys, 0x30), 0x187F, "CR enables stored (IEs + DMAENs + JCEN), flush bits read 0");
        j.write(&sys, 0x00, 1);
        assert_eq!(j.read(&sys, 0x00), 0, "CONFR0 START reads 0 even when started");
        j.write(&sys, 0x00, 0);
    }

    #[test]
    fn fdct_idct_known_vectors() {
        // Constant level-shifted block: only DC survives.
        let samples = [136u8; 64]; // 128+8
        let f = fdct_block(&samples);
        assert!((f[0] - 64).abs() <= 1, "DC of const+8 block = 64, got {}", f[0]);
        for (i, &c) in f.iter().enumerate().skip(1) {
            assert!(c.abs() <= 1, "AC[{i}] of constant block must vanish, got {c}");
        }
        // IDCT of that DC returns the constant.
        let back = idct_block(&f);
        for &s in &back {
            assert!((s as i32 - 136).abs() <= 1, "IDCT(const) sample {s} != 136+-1");
        }
        // FDCT->IDCT round trip without quantization stays within 1 LSB
        // on a smooth ramp block (the fixed-point transform accuracy pin).
        let mut ramp = [0u8; 64];
        for y in 0..8 {
            for x in 0..8 {
                ramp[y * 8 + x] = (100 + x * 8 + y * 4) as u8;
            }
        }
        let f2 = fdct_block(&ramp);
        let back2 = idct_block(&f2);
        let maxerr = ramp.iter().zip(back2.iter()).map(|(&a, &b)| (a as i32 - b as i32).abs()).max().unwrap();
        assert!(maxerr <= 1, "FDCT/IDCT round-trip max error {maxerr} exceeds 1 LSB");
        // Grey block (level shift 0) is exactly zero.
        let grey = [128u8; 64];
        let f3 = fdct_block(&grey);
        assert!(f3.iter().all(|&c| c == 0), "solid 128 block must have zero coefficients");
    }

    #[test]
    fn encode_444_roundtrip_and_header() {
        let sys = crate::system::test_dummy_system();
        let img = test_image();
        let mcu_input = raster_to_mcu444(&img, 16, 16);
        let mut j = Jpeg::default();
        j.write(&sys, 0x30, CR_JCEN);
        program_tables(&mut j, &sys, 92, 1);
        config_encode444(&mut j, &sys, 16, 16, true);
        j.write(&sys, 0x00, 1); // START
        feed(&mut j, &sys, &mcu_input);
        let sr = j.read(&sys, 0x34);
        assert_ne!(sr & SR_EOCF, 0, "EOCF set at completion (SR={sr:#x})");
        assert_eq!(sr & SR_COF, 0, "COF clears at completion");
        assert!(!j.error(), "encode error: {}", j.last_error());
        let stream = drain(&mut j, &sys);
        assert!(stream.len() > 100, "stream too small: {}", stream.len());
        assert_eq!(&stream[0..2], &[0xFF, 0xD8], "SOI");
        assert_eq!(&stream[stream.len() - 2..], &[0xFF, 0xD9], "EOI");
        // Decode it back with a fresh instance (header parsing).
        let mut d = Jpeg::default();
        d.write(&sys, 0x30, CR_JCEN | (1 << 5));
        d.write(&sys, 0x04, (1 << 8) | (1 << 3)); // HDR | DE
        d.write(&sys, 0x00, 1);
        feed(&mut d, &sys, &stream);
        let sr = d.read(&sys, 0x34);
        assert_ne!(sr & SR_EOCF, 0, "decode EOCF (SR={sr:#x}) err={}", d.last_error());
        assert_ne!(sr & SR_HPDF, 0, "HPDF set after header parse");
        assert!(!d.error(), "decode error: {}", d.last_error());
        let out = drain(&mut d, &sys);
        assert_eq!(out.len(), 4 * 192, "4 MCUs x 192 bytes");
        let rec = mcu444_to_raster(&out, 16, 16);
        let mut maxerr = 0i32;
        for (a, b) in img.iter().zip(rec.iter()) {
            maxerr = maxerr.max((a.0 as i32 - b.0 as i32).abs());
            maxerr = maxerr.max((a.1 as i32 - b.1 as i32).abs());
            maxerr = maxerr.max((a.2 as i32 - b.2 as i32).abs());
        }
        assert!(maxerr <= 2, "4:4:4 round-trip max error {maxerr} exceeds 2 LSB");
    }

    #[test]
    fn pil_vector_decodes_444() {
        let sys = crate::system::test_dummy_system();
        let mut d = Jpeg::default();
        d.write(&sys, 0x30, CR_JCEN);
        d.write(&sys, 0x04, (1 << 8) | (1 << 3)); // HDR | DE
        d.write(&sys, 0x00, 1);
        feed(&mut d, &sys, PIL16_JPG);
        let sr = d.read(&sys, 0x34);
        assert_ne!(sr & SR_EOCF, 0, "PIL decode EOCF (SR={sr:#x}) err={}", d.last_error());
        assert!(!d.error(), "PIL decode error: {}", d.last_error());
        // Header parser populated the configuration registers.
        let c1 = d.read(&sys, 0x04);
        assert_eq!((c1 >> 16) & 0xFFFF, 16, "YSIZE from SOF");
        assert_eq!(c1 & 0x3, 2, "NF=3 components from SOF");
        assert_eq!((d.read(&sys, 0x0C) >> 16) & 0xFFFF, 16, "XSIZE from SOF");
        assert_eq!(d.read(&sys, 0x08) & 0x03FF_FFFF, 3, "NMCU = 4-1");
        let c4 = d.read(&sys, 0x10);
        assert_eq!((c4 >> 12) & 0xF, 1, "Y HSF=1");
        assert_eq!((c4 >> 2) & 0x3, 0, "Y QT=0");
        let c5 = d.read(&sys, 0x14);
        assert_eq!((c5 >> 2) & 0x3, 1, "Cb QT=1");
        assert_eq!((c5 >> 1) & 1, 1, "Cb HA=1 (from SOS)");
        let out = drain(&mut d, &sys);
        assert_eq!(out.len(), 4 * 192);
        let ycbcr = mcu444_to_raster(&out, 16, 16);
        // Expected originals: left half grey 128; right: r=32+(x-8)*20,
        // g=255-r, b=100+(x-8)*8. Compare in RGB (JFIF matrix).
        let mut maxerr = 0i32;
        for y in 0..16u32 {
            for x in 0..16u32 {
                let (oy, ocb, ocr) = ycbcr[(y * 16 + x) as usize];
                let (r, g, b) = ycbcr_to_rgb(oy, ocb, ocr);
                let (er, eg, eb): (i32, i32, i32) = if x < 8 {
                    (128, 128, 128)
                } else {
                    let rv = 32 + (x - 8) as i32 * 20;
                    (rv, 255 - rv, 100 + (x - 8) as i32 * 8)
                };
                maxerr = maxerr.max((r - er).abs());
                maxerr = maxerr.max((g - eg).abs());
                maxerr = maxerr.max((b - eb).abs());
            }
        }
        eprintln!("PIL vector max RGB error: {maxerr}");
        assert!(maxerr <= 3, "PIL 4:4:4 decode max RGB error {maxerr} exceeds 3 LSB (measured 2)");
    }

    fn ycbcr_to_rgb(y: u8, cb: u8, cr: u8) -> (i32, i32, i32) {
        let y = y as f64;
        let cb = cb as f64 - 128.0;
        let cr = cr as f64 - 128.0;
        let r = y + 1.402 * cr;
        let g = y - 0.34414 * cb - 0.71414 * cr;
        let b = y + 1.772 * cb;
        (
            r.round().clamp(0.0, 255.0) as i32,
            g.round().clamp(0.0, 255.0) as i32,
            b.round().clamp(0.0, 255.0) as i32,
        )
    }

    #[test]
    fn table_programming_readback() {
        let sys = crate::system::test_dummy_system();
        let mut j = Jpeg::default();
        j.write(&sys, 0x30, CR_JCEN);
        program_tables(&mut j, &sys, 50, 1);
        // QMEM0 word0 = first four zig-zag lum coefficients at quality 50.
        let exp0 = u32::from_le_bytes(scaled_quant(&STD_QUANT_LUM, 50, 1)[0..4].try_into().unwrap());
        assert_eq!(j.read(&sys, 0x50), exp0, "QMEM0 word0 readback");
        let exp1 = u32::from_le_bytes(scaled_quant(&STD_QUANT_CHROM, 50, 1)[0..4].try_into().unwrap());
        assert_eq!(j.read(&sys, 0x90), exp1, "QMEM1 word0 readback");
        // DHTMEM word0 = DC lum BITS (16 bytes little-endian packed).
        let expd = u32::from_le_bytes([
            STD_DC_LUM_BITS[0], STD_DC_LUM_BITS[1], STD_DC_LUM_BITS[2], STD_DC_LUM_BITS[3],
        ]);
        assert_eq!(j.read(&sys, 0x360), expd, "DHTMEM DC0 bits readback");
        // HUFFENC_DC0 word0: entry0 (sym0: len2 code 00) low, entry1
        // (sym1: len2 code 01) high.
        let dc0 = HuffEnc::from_bits_vals(&STD_DC_LUM_BITS, &STD_DC_LUM_VALS).unwrap();
        let e0 = (((dc0.len[0] as u32 - 1) & 0xF) << 8) | (dc0.code[0] & 0xFF);
        let e1 = (((dc0.len[1] as u32 - 1) & 0xF) << 8) | (dc0.code[1] & 0xFF);
        assert_eq!(j.read(&sys, 0x7C0), e0 | (e1 << 16), "HUFFENC_DC0 word0 readback");
        // Custom quant value round-trips through QMEM3.
        j.write(&sys, 0x110, 0xA1B2_C3D4);
        assert_eq!(j.read(&sys, 0x110), 0xA1B2_C3D4, "QMEM3 arbitrary word readback");
    }

    #[test]
    fn quant_coarseness_shrinks_stream_and_pixels() {
        let sys = crate::system::test_dummy_system();
        let img = test_image();
        let mcu_input = raster_to_mcu444(&img, 16, 16);
        let encode = |qmul: u32| -> (Vec<u8>, i32) {
            let mut j = Jpeg::default();
            j.write(&sys, 0x30, CR_JCEN);
            program_tables(&mut j, &sys, 75, qmul);
            config_encode444(&mut j, &sys, 16, 16, true);
            j.write(&sys, 0x00, 1);
            feed(&mut j, &sys, &mcu_input);
            assert!(!j.error(), "encode err qmul={qmul}: {}", j.last_error());
            let stream = drain(&mut j, &sys);
            // Round-trip error through our decoder.
            let mut d = Jpeg::default();
            d.write(&sys, 0x30, CR_JCEN);
            d.write(&sys, 0x04, (1 << 8) | (1 << 3));
            d.write(&sys, 0x00, 1);
            feed(&mut d, &sys, &stream);
            assert!(!d.error(), "decode err: {}", d.last_error());
            let out = drain(&mut d, &sys);
            let rec = mcu444_to_raster(&out, 16, 16);
            let mut maxerr = 0i32;
            for (a, b) in img.iter().zip(rec.iter()) {
                maxerr = maxerr.max((a.0 as i32 - b.0 as i32).abs());
                maxerr = maxerr.max((a.1 as i32 - b.1 as i32).abs());
                maxerr = maxerr.max((a.2 as i32 - b.2 as i32).abs());
            }
            (stream, maxerr)
        };
        let (fine, fine_err) = encode(1);
        let (coarse, coarse_err) = encode(6);
        assert!(coarse.len() < fine.len(), "coarse quant must shrink stream: {} vs {}", coarse.len(), fine.len());
        assert!(coarse_err > fine_err, "coarse quant must increase pixel error: {coarse_err} vs {fine_err}");
    }

    #[test]
    fn garbage_and_progressive_streams_error() {
        let sys = crate::system::test_dummy_system();
        // Garbage: not a JPEG at all.
        let mut d = Jpeg::default();
        d.write(&sys, 0x30, CR_JCEN);
        d.write(&sys, 0x04, (1 << 8) | (1 << 3));
        d.write(&sys, 0x00, 1);
        feed(&mut d, &sys, b"this is definitely not a jpeg stream........");
        let sr = d.read(&sys, 0x34);
        assert_ne!(sr & SR_ERROR, 0, "garbage decode must latch the model error bit (SR={sr:#x})");
        assert_ne!(sr & SR_EOCF, 0, "error terminates the conversion with EOCF");
        assert!(d.error());
        // Progressive (SOF2): valid SOI+SOF2 header, unsupported frame.
        let mut p = Jpeg::default();
        p.write(&sys, 0x30, CR_JCEN);
        p.write(&sys, 0x04, (1 << 8) | (1 << 3));
        p.write(&sys, 0x00, 1);
        let prog: [u8; 25] = [
            0xFF, 0xD8, // SOI
            0xFF, 0xC2, 0x00, 0x0B, 0x08, 0x00, 0x10, 0x00, 0x10, 0x01, 0x01, 0x11, 0x00, // SOF2 len 11
            0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, // SOS (never reached)
        ];
        feed(&mut p, &sys, &prog);
        let sr = p.read(&sys, 0x34);
        assert_ne!(sr & SR_ERROR, 0, "progressive must latch error (SR={sr:#x}) err={}", p.last_error());
        assert!(matches!(p.last_error(), m if m.contains("progressive")));
    }

    #[test]
    fn grayscale_roundtrip() {
        let sys = crate::system::test_dummy_system();
        // 16x16 grayscale, gradient in both axes.
        let mut blocks: Vec<u8> = Vec::new();
        for by in 0..2 {
            for bx in 0..2 {
                for y in 0..8u32 {
                    for x in 0..8u32 {
                        blocks.push((40 + (bx * 8 + x) * 9 + (by * 8 + y) * 3) as u8);
                    }
                }
            }
        }
        let mut j = Jpeg::default();
        j.write(&sys, 0x30, CR_JCEN);
        program_tables(&mut j, &sys, 92, 1);
        let c1 = (16u32 << 16) | (0 << 0) | (0 << 4) | (1 << 8);
        j.write(&sys, 0x04, c1);
        j.write(&sys, 0x08, 3); // 4 MCUs
        j.write(&sys, 0x0C, 16 << 16);
        j.write(&sys, 0x10, (1 << 12) | (1 << 8) | (0 << 4) | (0 << 2));
        j.write(&sys, 0x00, 1);
        feed(&mut j, &sys, &blocks);
        assert!(!j.error(), "gray encode err: {}", j.last_error());
        let stream = drain(&mut j, &sys);
        let _ = c1;
        let mut d = Jpeg::default();
        d.write(&sys, 0x30, CR_JCEN);
        d.write(&sys, 0x04, (1 << 8) | (1 << 3));
        d.write(&sys, 0x00, 1);
        feed(&mut d, &sys, &stream);
        assert!(!d.error(), "gray decode err: {}", d.last_error());
        let out = drain(&mut d, &sys);
        assert_eq!(out.len(), blocks.len());
        let maxerr = blocks.iter().zip(out.iter()).map(|(&a, &b)| (a as i32 - b as i32).abs()).max().unwrap();
        assert!(maxerr <= 3, "grayscale round-trip max error {maxerr} exceeds 3 LSB");
    }

    #[test]
    fn encode_decode_422_subsampled() {
        let sys = crate::system::test_dummy_system();
        // 16x16, MCU = 2 Y blocks + Cb + Cr (4:2:2). MCU-ordered input:
        // 2 MCUs (one per row band of 8). Chroma blocks are smooth.
        let mut input: Vec<u8> = Vec::new();
        for band in 0..2u32 {
            // Y left block (x 0..8), Y right block (x 8..16)
            for xb in 0..2u32 {
                for y in 0..8u32 {
                    for x in 0..8u32 {
                        input.push((100 + (xb * 8 + x) * 6 + (band * 8 + y) * 2) as u8);
                    }
                }
            }
            // Cb (subsampled horizontally: 8 samples covering 16 px)
            for y in 0..8u32 {
                for x in 0..8u32 {
                    input.push((120 + x * 2 + y) as u8);
                }
            }
            // Cr
            for y in 0..8u32 {
                for x in 0..8u32 {
                    input.push((140 - x as i32 - y as i32) as u8);
                }
            }
        }
        let mut j = Jpeg::default();
        j.write(&sys, 0x30, CR_JCEN);
        program_tables(&mut j, &sys, 92, 1);
        let c1 = (16u32 << 16) | (2 << 0) | (1 << 4) | (2 << 6) | (1 << 8);
        j.write(&sys, 0x04, c1);
        j.write(&sys, 0x08, 1); // 2 MCUs
        j.write(&sys, 0x0C, 16 << 16);
        let comp = |hsf: u32, vsf: u32, nb: u32, qt: u32, ha: u32, hd: u32| {
            (hsf << 12) | (vsf << 8) | (nb << 4) | (qt << 2) | (ha << 1) | hd
        };
        j.write(&sys, 0x10, comp(2, 1, 1, 0, 0, 0)); // Y 2x1, NB=1
        j.write(&sys, 0x14, comp(1, 1, 0, 1, 1, 1));
        j.write(&sys, 0x18, comp(1, 1, 0, 1, 1, 1));
        j.write(&sys, 0x00, 1);
        feed(&mut j, &sys, &input);
        assert!(!j.error(), "422 encode err: {}", j.last_error());
        let stream = drain(&mut j, &sys);
        // SOF must carry the 2x1 sampling for Y.
        assert!(stream.windows(2).any(|w| w == [0xFF, 0xC0]), "SOF0 present");
        let mut d = Jpeg::default();
        d.write(&sys, 0x30, CR_JCEN);
        d.write(&sys, 0x04, (1 << 8) | (1 << 3));
        d.write(&sys, 0x00, 1);
        feed(&mut d, &sys, &stream);
        assert!(!d.error(), "422 decode err: {}", d.last_error());
        let out = drain(&mut d, &sys);
        assert_eq!(out.len(), input.len(), "422 MCU bytes preserved");
        let maxerr = input.iter().zip(out.iter()).map(|(&a, &b)| (a as i32 - b as i32).abs()).max().unwrap();
        assert!(maxerr <= 2, "4:2:2 round-trip max error {maxerr} exceeds 2 LSB");
    }

    #[test]
    fn fifo_flags_flush_and_eocf_clear_rule() {
        let sys = crate::system::test_dummy_system();
        let mut j = Jpeg::default();
        j.write(&sys, 0x30, CR_JCEN);
        // Feed 8 words (32 bytes): IFTF clears at the threshold.
        for _ in 0..8 { j.write(&sys, 0x40, 0xDEAD_BEEF); }
        assert_eq!(j.read(&sys, 0x34) & SR_IFTF, 0, "IFTF clear at 32 buffered bytes");
        assert_ne!(j.read(&sys, 0x34) & SR_IFNFF, 0, "IFNFF stays set (unbounded model FIFO)");
        // IFF flushes the input FIFO.
        j.write(&sys, 0x30, CR_JCEN | CR_IFF);
        assert_ne!(j.read(&sys, 0x34) & SR_IFTF, 0, "IFTF set again after IFF");
        // Complete a tiny grayscale encode, then prove EOCF cannot be
        // cleared while the output FIFO is non-empty.
        program_tables(&mut j, &sys, 92, 1);
        j.write(&sys, 0x04, (8u32 << 16) | (1 << 8));
        j.write(&sys, 0x08, 0);
        j.write(&sys, 0x0C, 8 << 16);
        j.write(&sys, 0x10, (1 << 12) | (1 << 8));
        j.write(&sys, 0x00, 1);
        feed(&mut j, &sys, &[200u8; 64]);
        assert!(!j.error(), "tiny encode err: {}", j.last_error());
        assert_ne!(j.read(&sys, 0x34) & SR_EOCF, 0);
        assert_ne!(j.read(&sys, 0x34) & SR_OFNEF, 0, "output pending");
        j.write(&sys, 0x38, 1 << 5); // CEOCF while output non-empty
        assert_ne!(j.read(&sys, 0x34) & SR_EOCF, 0, "CEOCF ignored while output FIFO non-empty");
        let out = drain(&mut j, &sys);
        assert!(!out.is_empty());
        assert_eq!(j.read(&sys, 0x34) & SR_OFNEF, 0, "output drained");
        j.write(&sys, 0x38, 1 << 5);
        assert_eq!(j.read(&sys, 0x34) & SR_EOCF, 0, "CEOCF clears once output empty");
    }

    #[test]
    fn eoc_irq_pends() {
        let sys = crate::system::test_dummy_system();
        let mut j = Jpeg::default();
        j.write(&sys, 0x30, CR_JCEN | (1 << 5)); // JEOCIE... EOCIE bit5
        program_tables(&mut j, &sys, 92, 1);
        j.write(&sys, 0x04, (8u32 << 16) | (1 << 8));
        j.write(&sys, 0x08, 0);
        j.write(&sys, 0x0C, 8 << 16);
        j.write(&sys, 0x10, (1 << 12) | (1 << 8));
        j.write(&sys, 0x00, 1);
        feed(&mut j, &sys, &[128u8; 64]);
        assert!(!j.error(), "err: {}", j.last_error());
        assert!(sys.p.nvic.borrow().irq_pending(JPEG_IRQ), "IRQ121 must pend on EOCF with EOCIE");
    }

    #[test]
    fn decode_restart_interval() {
        let sys = crate::system::test_dummy_system();
        // Internal-path encode with DRI=2 over 8 MCUs (32x16 4:4:4)
        // via encode_run directly (the register interface has no DRI
        // field, so production encodes never emit restart markers);
        // decode the result through the register interface.
        let mut img: Vec<(u8, u8, u8)> = Vec::new();
        for y in 0..16u32 {
            for x in 0..32u32 {
                img.push(((60 + x * 5 + y * 2) as u8, (100 + x * 2) as u8, (150 - y * 3) as u8));
            }
        }
        let mcu_input = raster_to_mcu444(&img, 32, 16);
        let mut j = Jpeg::default();
        j.write(&sys, 0x30, CR_JCEN);
        program_tables(&mut j, &sys, 92, 1);
        config_encode444(&mut j, &sys, 32, 16, true);
        feed(&mut j, &sys, &mcu_input);
        let comps = j.comps();
        let with_dri = j.encode_run(&comps, 2).expect("restart encode");
        assert_eq!(&with_dri[0..2], &[0xFF, 0xD8], "SOI first");
        assert_eq!(&with_dri[2..8], &[0xFF, 0xDD, 0x00, 0x04, 0x00, 0x02], "DRI=2 spliced after SOI");
        let mut d = Jpeg::default();
        d.write(&sys, 0x30, CR_JCEN);
        d.write(&sys, 0x04, (1 << 8) | (1 << 3));
        d.write(&sys, 0x00, 1);
        feed(&mut d, &sys, &with_dri);
        assert!(!d.error(), "restart decode err: {}", d.last_error());
        let out = drain(&mut d, &sys);
        assert_eq!(out.len(), mcu_input.len());
        let maxerr = mcu_input.iter().zip(out.iter()).map(|(&a, &b)| (a as i32 - b as i32).abs()).max().unwrap();
        assert!(maxerr <= 2, "restart-interval round-trip max error {maxerr} exceeds 2 LSB");
    }

    #[test]
    fn decode_without_header_parsing() {
        let sys = crate::system::test_dummy_system();
        // Encode scan-only (HDR=0), then decode HDR=0 from programmed
        // QMEM + HUFFMIN/BASE/SYMB reconstructed by `populate` logic:
        // program the RAMs via the same packing the header parser
        // would produce, using the standard tables.
        let img = test_image();
        let mcu_input = raster_to_mcu444(&img, 16, 16);
        let mut j = Jpeg::default();
        j.write(&sys, 0x30, CR_JCEN);
        program_tables(&mut j, &sys, 92, 1);
        config_encode444(&mut j, &sys, 16, 16, false);
        j.write(&sys, 0x00, 1);
        feed(&mut j, &sys, &mcu_input);
        assert!(!j.error(), "scan-only encode err: {}", j.last_error());
        let scan = drain(&mut j, &sys);
        assert_eq!(&scan[0..2], &[scan[0], scan[1]]);
        assert!(scan[0] != 0xFF || scan[1] != 0xD8, "HDR=0 output must not start with SOI");

        // Decoder instance: program QMEM + SYMB/BASE by hand.
        let mut d = Jpeg::default();
        d.write(&sys, 0x30, CR_JCEN);
        write_qmem(&mut d, &sys, 0, &scaled_quant(&STD_QUANT_LUM, 92, 1));
        write_qmem(&mut d, &sys, 1, &scaled_quant(&STD_QUANT_CHROM, 92, 1));
        program_symb_base(&mut d, &sys);
        let c1 = (16u32 << 16) | (2 << 0) | (1 << 4) | (2 << 6) | (1 << 3); // DE, no HDR
        d.write(&sys, 0x04, c1);
        d.write(&sys, 0x08, 3);
        d.write(&sys, 0x0C, 16 << 16);
        let comp = |hsf: u32, vsf: u32, nb: u32, qt: u32, ha: u32, hd: u32| {
            (hsf << 12) | (vsf << 8) | (nb << 4) | (qt << 2) | (ha << 1) | hd
        };
        d.write(&sys, 0x10, comp(1, 1, 0, 0, 0, 0));
        d.write(&sys, 0x14, comp(1, 1, 0, 1, 1, 1));
        d.write(&sys, 0x18, comp(1, 1, 0, 1, 1, 1));
        d.write(&sys, 0x00, 1);
        feed(&mut d, &sys, &scan);
        assert!(!d.error(), "HDR=0 decode err: {}", d.last_error());
        let out = drain(&mut d, &sys);
        assert_eq!(out.len(), mcu_input.len());
        let rec = mcu444_to_raster(&out, 16, 16);
        let mut maxerr = 0i32;
        for (a, b) in img.iter().zip(rec.iter()) {
            maxerr = maxerr.max((a.0 as i32 - b.0 as i32).abs());
            maxerr = maxerr.max((a.1 as i32 - b.1 as i32).abs());
            maxerr = maxerr.max((a.2 as i32 - b.2 as i32).abs());
        }
        assert!(maxerr <= 2, "HDR=0 decode round-trip max error {maxerr} exceeds 2 LSB");
    }

    fn program_symb_base(j: &mut Jpeg, sys: &System) {
        // SYMB: AC0 @0, DC shared @162, AC1 @174 (model packing).
        let mut symb = [0u8; 336];
        symb[0..162].copy_from_slice(&STD_AC_LUM_VALS);
        symb[162..174].copy_from_slice(&STD_DC_LUM_VALS);
        symb[174..336].copy_from_slice(&STD_AC_CHROM_VALS);
        for w in 0..84 {
            let word = u32::from_le_bytes([symb[w * 4], symb[w * 4 + 1], symb[w * 4 + 2], symb[w * 4 + 3]]);
            j.write(sys, 0x210 + 4 * w as u32, word);
        }
        // BASE: cumulative valptr per length for AC0/DC0/AC1/DC1.
        let segs: [([u8; 16], usize); 4] = [
            (STD_AC_LUM_BITS, 0),
            (STD_DC_LUM_BITS, 8),
            (STD_AC_CHROM_BITS, 16),
            (STD_DC_CHROM_BITS, 24),
        ];
        let mut base = [0u32; 32];
        for (bits, w0) in segs {
            let mut cum: u32 = 0;
            for l in 0..16 {
                let e = l;
                if e % 2 == 0 {
                    base[w0 + e / 2] |= cum & 0x1FF;
                } else {
                    base[w0 + e / 2] |= (cum & 0x1FF) << 16;
                }
                cum += bits[l] as u32;
            }
        }
        for w in 0..32 {
            j.write(sys, 0x190 + 4 * w as u32, base[w]);
        }
    }
}
