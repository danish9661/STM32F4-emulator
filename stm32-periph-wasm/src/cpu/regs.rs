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
}

impl Regs {
    pub fn new(sp: u32, pc: u32) -> Self {
        let mut r = [0u32; 16];
        r[13] = sp;
        r[14] = 0xFFFFFFFD;
        r[15] = pc | 1;
        Self { r, xpsr: 0x01000000, primask: 0, basepri: 0, faultmask: false, control: 0, msp: sp, psp: 0, msplim: 0, psplim: 0, s: [0u32; 32], dhi: [0u64; 16], fpscr: 0 }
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
}
