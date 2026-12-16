#[derive(Clone, Copy, Debug)]
pub struct Regs {
    pub r: [u32; 16],
    pub xpsr: u32,
    pub primask: u32,
    /// BASEPRI mask value, raw as written (firmware writes its shifted
    /// priority, e.g. 0x50 for 4-bit fields). 0 = mask disabled. Compared
    /// raw against raw priority bytes, which orders identically.
    pub basepri: u8,
    /// FAULTMASK: when set, only NMI can activate.
    pub faultmask: bool,
    pub control: u32,
    /// Banked stacks. `r[13]` always mirrors the CURRENT SP (MSP in handler
    /// mode; MSP or PSP per CONTROL.SPSEL in thread mode). FreeRTOS switches
    /// tasks by writing PSP via MRS/MSR while in handler mode.
    pub msp: u32,
    pub psp: u32,
    /// ARMv8-M stack limits (MSPLIM/PSPLIM, SYSm 10/11): the lowest legal
    /// value of the respective stack pointer. 0 at reset (never violated:
    /// every SP is >= 0). Bits [2:0] are RES0 (masked on MSR).
    pub msplim: u32,
    pub psplim: u32,
    /// VFPv4-SP single-precision file S0-S31 (raw f32 bits; Dd aliases
    /// S(2d)/S(2d+1)). Reset to 0 (hardware UNKNOWN; zero is the sane pick).
    pub s: [u32; 32],
    /// Double-precision high file D16-D31 (fp_dp profile only; see
    /// `d_read`/`d_write`). Kept separate from `s` so the SP file shape
    /// (and the `get_sregs` export built on it) is unchanged: no SP
    /// encoding can address S32-S63, so D16-D31 are reachable only via
    /// DP encodings, where this storage is indistinguishable from
    /// S(2d)/S(2d+1) pairs.
    pub dhi: [u64; 16],
    /// FPSCR (NZCV/QC/DN/FZ/RMode/exception flags). Reset 0.
    pub fpscr: u32,
    /// ARMv8.1-M vector predication register (VPR, DDI0553 MVE
    /// chapter): P0[15:0] current predicate, MASK01[19:16] /
    /// MASK23[23:20] the VPST beat masks. Reset P0 = all-ones
    /// (unpredicated), masks 0. Only consulted under v8m (M55);
    /// off-v8m this state is never touched.
    pub vpr: u32,
    /// Predicate registers P1-P7 (P0 lives in `vpr`). Reachable
    /// only via VMRS/VMSR; VCMP/VCTP/VPNOT write P0 only.
    pub p: [u16; 7],
}

impl Regs {
    pub fn new(sp: u32, pc: u32) -> Self {
        // Reset vector SP[1:0] are dropped: DDI 0403E B1.5.5 reset
        // pseudocode `SP_main = MemA[vectortable,4] AND 0xFFFFFFFC`
        // (rsemu reset_sequence `r[13] = sp & !3` likewise). cf2 links
        // `_estack = 0x2001FFFF` in production (Bitcraze DEF_CLOAD.ld)
        // and boots on F405 silicon only because of this mask (§266).
        let sp = sp & !3;
        let mut r = [0u32; 16];
        r[13] = sp;
        r[14] = 0xFFFFFFFD;
        r[15] = pc | 1;
        Self { r, xpsr: 0x01000000, primask: 0, basepri: 0, faultmask: false, control: 0, msp: sp, psp: 0, msplim: 0, psplim: 0, s: [0u32; 32], dhi: [0u64; 16], fpscr: 0, vpr: 0x0000_FFFF, p: [0u16; 7] }
    }

    /// Read double register D`i` (0..31, little-endian pair):
    /// D0-D15 alias S(2i) (low) / S(2i+1) (high); D16-D31 use `dhi`.
    pub fn d_read(&self, i: usize) -> u64 {
        if i < 16 {
            self.s[2 * i] as u64 | (self.s[2 * i + 1] as u64) << 32
        } else {
            self.dhi[i - 16]
        }
    }

    /// Write double register D`i` (0..31); see `d_read` for placement.
    pub fn d_write(&mut self, i: usize, v: u64) {
        if i < 16 {
            self.s[2 * i] = v as u32;
            self.s[2 * i + 1] = (v >> 32) as u32;
        } else {
            self.dhi[i - 16] = v;
        }
    }

    // ---- MVE vector registers Q0-Q7 (128-bit), aliased over the
    // S file: Qn lane words are s[4n..4n+4] (Qn = D(2n) low64 +
    // D(2n+1) high64, so VLDR D6/D7 + VSTRW Q3 interlock exactly
    // like silicon — AE3's ospi_flash_init does precisely that). ----
    pub fn q_read(&self, n: usize) -> [u32; 4] {
        [self.s[4 * n], self.s[4 * n + 1], self.s[4 * n + 2], self.s[4 * n + 3]]
    }

    pub fn q_write(&mut self, n: usize, v: [u32; 4]) {
        self.s[4 * n..4 * n + 4].copy_from_slice(&v);
    }
}

/// Extract element `e` (of `esize` bytes) from a Q-register word array.
pub fn q_elem(w: &[u32; 4], esize: usize, e: usize) -> u32 {
    let bit = e * esize * 8;
    let m = if esize >= 4 { 0xFFFF_FFFF } else { (1u32 << (esize * 8)) - 1 };
    (w[bit >> 5] >> (bit & 31)) & m
}

/// Store element `e` (of `esize` bytes) into a Q-register word array.
pub fn q_set_elem(w: &mut [u32; 4], esize: usize, e: usize, v: u32) {
    let bit = e * esize * 8;
    let m = if esize >= 4 { 0xFFFF_FFFF } else { (1u32 << (esize * 8)) - 1 };
    let sh = bit & 31;
    w[bit >> 5] = (w[bit >> 5] & !(m << sh)) | ((v & m) << sh);
}

/// Sign-extend the low `bits` of `v`.
pub fn sx_bits(v: u32, bits: u32) -> i64 {
    if bits >= 32 {
        v as i32 as i64
    } else {
        let sh = 32 - bits;
        ((v << sh) as i32 >> sh) as i64
    }
}
