//! STM32WB55 PKA (public key accelerator) — register file, 894-word RAM
//! window, and synchronous execution of every HAL-exposed operation over
//! a hand-rolled bignum (u32 limbs, u64/u128 intermediates, no crates).
//!
//! Sources (register/bit/opcode values cite these, per repo discipline):
//! - WB55 SVD `site/vendor/stm32wb55xx.svd`, peripheral `PKA`
//!   @ 0x58002000 (size 0x2000, IRQ 29 "Private key accelerator"):
//!   CR +0x00 (EN0, START1, SECLVL2, MODE8..13, PROCENDIE17, RAMERRIE19,
//!   ADDRERRIE20), SR +0x04 (BUSY16, PROCENDF17, RAMERRF19, ADDRERRF20),
//!   CLRFR +0x08 (same bits), VERR +0x1FF4 = 0x10, IPIDR +0x1FF8 =
//!   0x00170061, SIDR +0x1FFC = 0xA3C5DD08. The SVD names no RAM window.
//! - CMSIS device header `stm32wb55xx.h` (STMicroelectronics/cmsis_device_wb):
//!   `PKA_TypeDef { CR, SR, CLRFR, Reserved1[253], RAM[894] }` — RAM at
//!   +0x400..0x11F8, and every `PKA_*_IN/OUT_*` word index used below as
//!   `((byteoff - 0x400) >> 2)` (e.g. arithmetic op1 0x8B4 -> word 301,
//!   out 0xBD0 -> 500, modulus 0xD5C -> 599; Montgomery param out 0x594
//!   -> 101; modular-exp result 0x724 -> 201).
//! - CubeWB HAL (STMicroelectronics/stm32wbxx-hal-driver,
//!   `stm32wbxx_hal_pka.h/.c`): MODE constants (MODULAR_EXP 0x00,
//!   MONTGOMERY_PARAM 0x01, MOD_EXP_FAST 0x02, RSA_CRT_EXP 0x07,
//!   MODULAR_INV 0x08, ARITHMETIC_ADD/SUB/MUL/CMP 0x09..0x0C,
//!   MODULAR_RED 0x0D, MODULAR_ADD 0x0E, MODULAR_SUB 0x0F,
//!   MONTGOMERY_MUL 0x10, ECC_MUL 0x20, ECC_MUL_FAST 0x22,
//!   ECDSA_SIGN 0x24, ECDSA_VERIF 0x26, POINT_CHECK 0x28), PKA_RAM_SIZE
//!   894, `PKA_Process` (MODE+START, poll PROCENDF), the `*_Set`
//!   functions (which slot each operand is loaded into, plus the
//!   trailing zero word after every operand — `__PKA_RAM_PARAM_END`),
//!   and the `*_GetResult` functions (which slot each result is read
//!   from). There is no plain "MODMUL" mode in the HAL: modular
//!   multiplication is composed from MONTGOMERY_MUL + the R2 parameter
//!   (RM0453 §24.4.5), which is what is implemented here.
//! - RM0434 (STM32WB55 PKA chapter, via docs.dirba.io): operation
//!   semantics/tables — Montgomery conversion identities (op computes
//!   A*B*R^-1 mod n: `A * r2modn` enters the Montgomery domain,
//!   `BR * 1` leaves it), arithmetic-subtraction wrap formula,
//!   comparison codes (A=B->0, A>B->1, A<B->2; the magic 0xED2C.. codes
//!   are the newer WBA part, not WB), ECC point-at-infinity note,
//!   ECDSA sign error codes (0 ok, 1 r=0, 2 s=0) and verify result
//!   (0 = valid), point-check result (0 = on curve), RSA CRT
//!   (m1=A^dP mod p, m2=A^dQ mod q, h=qInv*(m1-m2) mod p, m=m2+h*q),
//!   EN=0 keeps RAM accessible, RAM errors while busy (unreachable in
//!   this synchronous model).
//!
//! Operand representation in RAM (RM0434 §26.4.1 + HAL byte<->word
//! copies): least-significant word first at the slot base, an extra
//! zero word after the most-significant operand word.
//!
//! Deliberate inferences (documented, not silent):
//! - R for Montgomery ops is 2^(32*ceil(nbBits/32)) (word-aligned, the
//!   ROS/EOS convention; HAL arithmetic paths always pass a
//!   word-multiple nbBits, where this coincides with 2^nbBits).
//! - Execution is synchronous inside the CR START write: BUSY is never
//!   observable and RAM is never busy, so RAMERRF only sets when an
//!   operand span overruns the 894-word RAM (clamped reads).
//! - Unknown MODE: RAMERRF + PROCENDF set (polling firmware terminates
//!   instead of hanging); no result written.
//! - Non-invertible MODINV (gcd != 1): result register written 0.
//! - Point-check failure writes 1 (RM: "not 0x0"); ECDSA verify
//!   failure writes 1 (RM: "not 0x0").
//! - ECC scalar mul at infinity writes (0,0) (RM notes (0,1) when
//!   b = 0, but b is not an ECCMul input, so the hardware-visible
//!   distinction cannot be sourced; (0,0) is the documented choice).
//! - ECDSA sign uses the full supplied e in s = k^-1 (e + r d) mod n
//!   (identical to the RM's leftmost-Ln-bits z once reduced mod n for
//!   every HAL-sized input).

use super::Peripheral;
use crate::system::System;

pub const PKA_BASE: u32 = 0x5800_2000;
pub const PKA_IRQ: i32 = 29; // WB55 SVD PKA interrupt value
const RAM_OFFSET: u32 = 0x400;
const RAM_WORDS: usize = 894; // HAL PKA_RAM_SIZE; CMSIS RAM[894]
const RAM_END: u32 = RAM_OFFSET + (RAM_WORDS as u32) * 4; // 0x11F8

const CR_EN: u32 = 1 << 0;
const CR_START: u32 = 1 << 1;
const CR_SECLVL: u32 = 1 << 2;
const CR_MODE_MASK: u32 = 0x3F << 8;
const CR_PROCENDIE: u32 = 1 << 17;
const CR_RAMERRIE: u32 = 1 << 19;
const CR_ADDRERRIE: u32 = 1 << 20;
const SR_BUSY: u32 = 1 << 16;
const SR_PROCENDF: u32 = 1 << 17;
const SR_RAMERRF: u32 = 1 << 19;
const SR_ADDRERRF: u32 = 1 << 20;

// MODE values (HAL stm32wbxx_hal_pka.h PKA_MODE_*).
const MODE_MOD_EXP: u32 = 0x00;
const MODE_MONT_PARAM: u32 = 0x01;
const MODE_MOD_EXP_FAST: u32 = 0x02;
const MODE_RSA_CRT: u32 = 0x07;
const MODE_MOD_INV: u32 = 0x08;
const MODE_ADD: u32 = 0x09;
const MODE_SUB: u32 = 0x0A;
const MODE_MUL: u32 = 0x0B;
const MODE_CMP: u32 = 0x0C;
const MODE_MOD_RED: u32 = 0x0D;
const MODE_MOD_ADD: u32 = 0x0E;
const MODE_MOD_SUB: u32 = 0x0F;
const MODE_MONT_MUL: u32 = 0x10;
const MODE_ECC_MUL: u32 = 0x20;
const MODE_ECC_MUL_FAST: u32 = 0x22;
const MODE_ECDSA_SIGN: u32 = 0x24;
const MODE_ECDSA_VERIF: u32 = 0x26;
const MODE_POINT_CHECK: u32 = 0x28;

// RAM word slots (CMSIS PKA_*_IN/OUT_* == (byteoff-0x400)>>2).
const W_EXP_BITS: usize = 0; // 0x400
const W_OP_BITS: usize = 1; // 0x404
const W_A_SIGN: usize = 2; // 0x408
const W_MONT_PARAM: usize = 101; // 0x594
const W_MODEXP_OUT: usize = 201; // 0x724
const W_ARI_OP1: usize = 301; // 0x8B4
const W_ARI_OP2: usize = 401; // 0xA44
const W_ARI_OUT: usize = 500; // 0xBD0
const W_MOD599: usize = 599; // 0xD5C (modulus for most modes)
const W_ECC_A: usize = 3; // 0x40C
const W_ECC_P: usize = 24; // 0x460
const W_ECC_K: usize = 66; // 0x508
const W_ECC_X: usize = 87; // 0x55C
const W_ECC_Y: usize = 108; // 0x5B0
const W_POINT_B: usize = 255; // 0x7FC
const W_SIGN_R: usize = 192; // 0x700
const W_SIGN_S: usize = 213; // 0x754
const W_SIGN_HASH: usize = 634; // 0xDE8
const W_SIGN_D: usize = 655; // 0xE3C
const W_SIGN_ORDER: usize = 677; // 0xE94
const W_SIGN_ERR: usize = 698; // 0xEE8
const W_SIGN_FX: usize = 783; // 0x103C
const W_SIGN_FY: usize = 804; // 0x1090
const W_VERIF_ASIGN: usize = 23; // 0x45C
const W_VERIF_MODBITS: usize = 45; // 0x4B4
const W_VERIF_P: usize = 46; // 0x4B8
const W_VERIF_GX: usize = 122; // 0x5E8
const W_VERIF_GY: usize = 143; // 0x63C
const W_VERIF_S: usize = 401; // 0xA44
const W_VERIF_QX: usize = 720; // 0xF40
const W_VERIF_QY: usize = 741; // 0xF94
const W_VERIF_HASH: usize = 762; // 0xFE8
const W_VERIF_R: usize = 806; // 0x1098
const W_CRT_DP: usize = 151; // 0x65C
const W_CRT_QINV: usize = 251; // 0x7EC
const W_CRT_P: usize = 351; // 0x97C
const W_CRT_A: usize = 699; // 0xEEC

pub struct Pka {
    cr: u32, // stored bits (START never stored: self-clearing)
    sr_flags: u32, // PROCENDF/RAMERRF/ADDRERRF only (BUSY never set)
    ram: Vec<u32>,
    /// IRQ vector (default PKA_IRQ=29, the WB55 seat; mod.rs
    /// re-seats from the SVD census — WB0 PKA=13).
    irq: i32,
}

impl Default for Pka {
    fn default() -> Self {
        // RM: on reset release the PKA RAM is cleared automatically.
        Self { cr: 0, sr_flags: 0, ram: vec![0; RAM_WORDS], irq: PKA_IRQ }
    }
}

impl Pka {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "PKA" { Some(Box::new(Self::default())) } else { None }
    }

    /// SVD-vector override (mod.rs from_svd, CEC pattern).
    pub fn set_irq(&mut self, irq: i32) { self.irq = irq; }
    pub fn irq(&self) -> i32 { self.irq }

    fn maybe_pend(&self, sys: &System) {
        let pend = (self.cr & CR_PROCENDIE != 0 && self.sr_flags & SR_PROCENDF != 0)
            || (self.cr & CR_RAMERRIE != 0 && self.sr_flags & SR_RAMERRF != 0)
            || (self.cr & CR_ADDRERRIE != 0 && self.sr_flags & SR_ADDRERRF != 0);
        if pend {
            sys.p.nvic.borrow_mut().set_intr_pending(self.irq);
        }
    }

    fn ram_read_word(&self, idx: usize) -> u32 {
        self.ram.get(idx).copied().unwrap_or(0)
    }

    /// Read a little-endian-limb operand of `bits` bits at word `start`,
    /// masked to `bits`. Sets `overrun` if the span leaves the RAM.
    fn read_op(&self, start: usize, bits: u32, overrun: &mut bool) -> Big {
        let words = words_for(bits);
        if start.checked_add(words).map_or(true, |e| e > RAM_WORDS) {
            *overrun = true;
        }
        let mut v: Vec<u32> = (0..words).map(|i| self.ram_read_word(start + i)).collect();
        mask_bits(&mut v, bits);
        Big::from_limbs(v)
    }

    fn write_op(&mut self, start: usize, val: &Big, words: usize) {
        for i in 0..words {
            if start + i < RAM_WORDS {
                self.ram[start + i] = val.limb(i);
            }
        }
    }

    fn set_ramerr(&mut self) {
        self.sr_flags |= SR_RAMERRF;
    }

    fn execute(&mut self, mode: u32) {
        let mut overrun = false;
        match mode {
            MODE_MONT_PARAM => {
                let bits = self.ram_read_word(W_OP_BITS);
                let n = self.read_op(W_MOD599, bits, &mut overrun);
                let words = words_for(bits);
                let res = if n.is_zero() {
                    self.set_ramerr();
                    Big::zero()
                } else {
                    // R = 2^(32*words); result R^2 mod n.
                    let r2 = Big::one() << (64 * words as u32);
                    r2.rem(&n)
                };
                self.write_op(W_MONT_PARAM, &res, words);
            }
            MODE_MOD_EXP | MODE_MOD_EXP_FAST => {
                let exp_bits = self.ram_read_word(W_EXP_BITS);
                let op_bits = self.ram_read_word(W_OP_BITS);
                let a = self.read_op(W_ARI_OP2, op_bits, &mut overrun);
                let e = self.read_op(W_ARI_OUT, exp_bits, &mut overrun);
                let n = self.read_op(W_MOD599, op_bits, &mut overrun);
                let words = words_for(op_bits);
                let res = modpow(&a, &e, &n, self);
                self.write_op(W_MODEXP_OUT, &res, words);
            }
            MODE_RSA_CRT => {
                let bits = self.ram_read_word(W_OP_BITS);
                let words = words_for(bits);
                let dp = self.read_op(W_CRT_DP, bits / 2, &mut overrun);
                let dq = self.read_op(W_ARI_OUT, bits / 2, &mut overrun);
                let qinv = self.read_op(W_CRT_QINV, bits / 2, &mut overrun);
                let p = self.read_op(W_CRT_P, bits / 2, &mut overrun);
                let q = self.read_op(W_MOD599, bits / 2, &mut overrun);
                let a = self.read_op(W_CRT_A, bits, &mut overrun);
                let res = if p.is_zero() || q.is_zero() {
                    self.set_ramerr();
                    Big::zero()
                } else {
                    let m1 = modpow(&a, &dp, &p, self);
                    let m2 = modpow(&a, &dq, &q, self);
                    let m2modp = m2.rem(&p);
                    let diff = if m1 >= m2modp { m1.sub(&m2modp) } else { m1.add(&p).sub(&m2modp) };
                    let h = qinv.mul(&diff).rem(&p);
                    m2.add(&h.mul(&q))
                };
                self.write_op(W_MODEXP_OUT, &res, words);
            }
            MODE_MOD_INV => {
                let bits = self.ram_read_word(W_OP_BITS);
                let a = self.read_op(W_ARI_OP1, bits, &mut overrun);
                let n = self.read_op(W_ARI_OP2, bits, &mut overrun);
                let words = words_for(bits);
                let res = modinv(&a, &n).unwrap_or_else(Big::zero);
                self.write_op(W_ARI_OUT, &res, words);
            }
            MODE_MOD_RED => {
                let op_bits = self.ram_read_word(W_EXP_BITS);
                let mod_bits = self.ram_read_word(W_OP_BITS);
                let a = self.read_op(W_ARI_OP1, op_bits, &mut overrun);
                let n = self.read_op(W_ARI_OP2, mod_bits, &mut overrun);
                let words = words_for(mod_bits);
                let res = if n.is_zero() { self.set_ramerr(); Big::zero() } else { a.rem(&n) };
                self.write_op(W_ARI_OUT, &res, words);
            }
            MODE_ADD | MODE_SUB | MODE_MUL | MODE_CMP | MODE_MOD_ADD | MODE_MOD_SUB | MODE_MONT_MUL => {
                let bits = self.ram_read_word(W_OP_BITS);
                let words = words_for(bits);
                let a = self.read_op(W_ARI_OP1, bits, &mut overrun);
                let b = self.read_op(W_ARI_OP2, bits, &mut overrun);
                match mode {
                    MODE_ADD => {
                        let r = a.add(&b);
                        self.write_op(W_ARI_OUT, &r, words + 1);
                    }
                    MODE_SUB => {
                        // RM0434 arithmetic-subtraction wrap formula.
                        let r = if a >= b {
                            a.sub(&b)
                        } else if bits % 32 > 0 {
                            let k = (bits / 32) * 32 + 1;
                            a.add(&(Big::one() << k)).sub(&b)
                        } else {
                            let k = (bits / 32) * 32;
                            a.add(&(Big::one() << k)).sub(&b)
                        };
                        self.write_op(W_ARI_OUT, &r, words);
                    }
                    MODE_MUL => {
                        let r = a.mul(&b);
                        self.write_op(W_ARI_OUT, &r, words * 2);
                    }
                    MODE_CMP => {
                        let code = if a == b { 0 } else if a > b { 1 } else { 2 };
                        self.write_op(W_ARI_OUT, &Big::from_u64(code), 1);
                    }
                    MODE_MOD_ADD | MODE_MOD_SUB | MODE_MONT_MUL => {
                        let n = self.read_op(W_MOD599, bits, &mut overrun);
                        let r = if n.is_zero() {
                            self.set_ramerr();
                            Big::zero()
                        } else if mode == MODE_MOD_ADD {
                            a.add(&b).rem(&n)
                        } else if mode == MODE_MOD_SUB {
                            let ra = a.rem(&n);
                            let rb = b.rem(&n);
                            if ra >= rb { ra.sub(&rb) } else { ra.add(&n).sub(&rb) }
                        } else {
                            // Montgomery: (A*B) * R^-1 mod n, R = 2^(32*words).
                            let rmod = (Big::one() << (32 * words as u32)).rem(&n);
                            match modinv(&rmod, &n) {
                                Some(rinv) => a.mul(&b).rem(&n).mul(&rinv).rem(&n),
                                None => { self.set_ramerr(); Big::zero() }
                            }
                        };
                        self.write_op(W_ARI_OUT, &r, words);
                    }
                    _ => unreachable!(),
                }
            }
            MODE_POINT_CHECK => {
                let bits = self.ram_read_word(W_OP_BITS);
                let p = self.read_op(W_ECC_P, bits, &mut overrun);
                let a = ecc_a(self, W_ECC_A, W_A_SIGN, bits, &p, &mut overrun);
                let b = self.read_op(W_POINT_B, bits, &mut overrun);
                let x = self.read_op(W_ECC_X, bits, &mut overrun);
                let y = self.read_op(W_ECC_Y, bits, &mut overrun);
                let code = if p.is_zero() {
                    self.set_ramerr();
                    1
                } else {
                    let lhs = y.mul(&y).rem(&p);
                    let rhs = x.mul(&x).mul(&x).rem(&p)
                        .add(&a.mul(&x.rem(&p)).rem(&p)).add(&b.rem(&p)).rem(&p);
                    if lhs == rhs { 0 } else { 1 }
                };
                self.write_op(W_EXP_BITS, &Big::from_u64(code), 1);
            }
            MODE_ECC_MUL | MODE_ECC_MUL_FAST => {
                let kbits = self.ram_read_word(W_EXP_BITS);
                let bits = self.ram_read_word(W_OP_BITS);
                let words = words_for(bits);
                let p = self.read_op(W_ECC_P, bits, &mut overrun);
                let a = ecc_a(self, W_ECC_A, W_A_SIGN, bits, &p, &mut overrun);
                let k = self.read_op(W_ECC_K, kbits, &mut overrun);
                let x = self.read_op(W_ECC_X, bits, &mut overrun);
                let y = self.read_op(W_ECC_Y, bits, &mut overrun);
                let (ox, oy) = if p.is_zero() {
                    self.set_ramerr();
                    (Big::zero(), Big::zero())
                } else {
                    ec_mul(&k, &(x.rem(&p), y.rem(&p)), &a, &p)
                };
                self.write_op(W_ECC_X, &ox, words);
                self.write_op(W_ECC_Y, &oy, words);
            }
            MODE_ECDSA_SIGN => {
                let obits = self.ram_read_word(W_EXP_BITS);
                let bits = self.ram_read_word(W_OP_BITS);
                let ow = words_for(obits);
                let words = words_for(bits);
                let p = self.read_op(W_ECC_P, bits, &mut overrun);
                let a = ecc_a(self, W_ECC_A, W_A_SIGN, bits, &p, &mut overrun);
                let k = self.read_op(W_ECC_K, obits, &mut overrun);
                let gx = self.read_op(W_ECC_X, bits, &mut overrun);
                let gy = self.read_op(W_ECC_Y, bits, &mut overrun);
                let e = self.read_op(W_SIGN_HASH, obits, &mut overrun);
                let d = self.read_op(W_SIGN_D, obits, &mut overrun);
                let n = self.read_op(W_SIGN_ORDER, obits, &mut overrun);
                let (r, s, err, fx, fy) = ecdsa_sign(&p, &a, &n, &k, &(gx, gy), &e, &d, self);
                self.write_op(W_SIGN_R, &r, ow);
                self.write_op(W_SIGN_S, &s, ow);
                self.write_op(W_SIGN_ERR, &Big::from_u64(err), 1);
                self.write_op(W_SIGN_FX, &fx, words);
                self.write_op(W_SIGN_FY, &fy, words);
            }
            MODE_ECDSA_VERIF => {
                let obits = self.ram_read_word(W_OP_BITS);
                let bits = self.ram_read_word(W_VERIF_MODBITS);
                let p = self.read_op(W_VERIF_P, bits, &mut overrun);
                let a = ecc_a(self, W_ECC_P, W_VERIF_ASIGN, bits, &p, &mut overrun); // verif |a| @0x460=word24
                let gx = self.read_op(W_VERIF_GX, bits, &mut overrun);
                let gy = self.read_op(W_VERIF_GY, bits, &mut overrun);
                let qx = self.read_op(W_VERIF_QX, bits, &mut overrun);
                let qy = self.read_op(W_VERIF_QY, bits, &mut overrun);
                let r = self.read_op(W_VERIF_R, obits, &mut overrun);
                let s = self.read_op(W_VERIF_S, obits, &mut overrun);
                let e = self.read_op(W_VERIF_HASH, obits, &mut overrun);
                let n = self.read_op(W_MOD599, obits, &mut overrun);
                let code = ecdsa_verify(&p, &a, &n, &(gx, gy), &(qx, qy), &r, &s, &e, self);
                self.write_op(W_ECC_Y, &Big::from_u64(code), 1);
            }
            _ => {
                // Unknown MODE (inferred policy, documented above).
                self.set_ramerr();
            }
        }
        if overrun {
            self.set_ramerr();
        }
        self.sr_flags |= SR_PROCENDF;
    }
}

fn words_for(bits: u32) -> usize {
    ((bits + 31) / 32) as usize
}

fn mask_bits(limbs: &mut Vec<u32>, bits: u32) {
    if bits == 0 {
        limbs.clear();
        return;
    }
    let excess = match limbs.len().checked_mul(32).and_then(|t| t.checked_sub(bits as usize)) {
        Some(e) if e > 0 && e < 32 => e,
        _ => 0,
    };
    if excess > 0 {
        if let Some(top) = limbs.last_mut() {
            *top &= u32::MAX >> excess;
        }
    }
}

fn ecc_a(pka: &Pka, slot: usize, sign_slot: usize, bits: u32, p: &Big, overrun: &mut bool) -> Big {
    let mag = pka.read_op(slot, bits, overrun);
    if pka.ram_read_word(sign_slot) & 1 != 0 && !p.is_zero() {
        let m = mag.rem(p);
        if m.is_zero() { Big::zero() } else { p.sub(&m) }
    } else {
        mag
    }
}

fn modpow(a: &Big, e: &Big, n: &Big, pka: &mut Pka) -> Big {
    if n.is_zero() {
        pka.set_ramerr();
        return Big::zero();
    }
    if n.limbs.len() == 1 && n.limbs[0] == 1 {
        return Big::zero();
    }
    let mut result = Big::one();
    let base = a.rem(n);
    let bl = e.bitlen();
    for i in (0..bl).rev() {
        result = result.mul(&result).rem(n);
        if e.bit(i) {
            result = result.mul(&base).rem(n);
        }
    }
    result
}

fn modinv(a: &Big, n: &Big) -> Option<Big> {
    if n.is_zero() || n.is_one() {
        return None;
    }
    // Extended Euclid over magnitudes with signed coefficients.
    let mut old_r = a.rem(n);
    let mut r = n.clone();
    let mut old_s = SBig::one();
    let mut s = SBig::zero();
    while !r.is_zero() {
        let (q, rem) = old_r.divmod(&r);
        let next_s = old_s.sub(&s.mul_big(&q));
        old_r = r;
        r = rem;
        old_s = s;
        s = next_s;
    }
    if !old_r.is_one() {
        return None;
    }
    Some(old_s.to_mod(n))
}

// --- elliptic curve (affine, short Weierstrass y^2 = x^3 + a x + b) ---

type Point = Option<(Big, Big)>;

fn fadd(a: &Big, b: &Big, p: &Big) -> Big { a.add(b).rem(p) }
fn fsub(a: &Big, b: &Big, p: &Big) -> Big {
    let ra = a.rem(p);
    let rb = b.rem(p);
    if ra >= rb { ra.sub(&rb) } else { ra.add(p).sub(&rb) }
}

fn ec_add(p1: &Point, p2: &Point, a: &Big, p: &Big) -> Point {
    let (x1, y1) = match p1 { Some(q) => q, None => return p2.clone() };
    let (x2, y2) = match p2 { Some(q) => q, None => return p1.clone() };
    if x1 == x2 && fadd(y1, y2, p).is_zero() {
        return None;
    }
    let lam = if x1 == x2 && y1 == y2 {
        // doubling: (3x^2+a)/(2y)
        if y1.is_zero() { return None; }
        let num = fadd(&x1.mul(x1).rem(p).mul_u32(3), a, p);
        let den = y1.mul_u32(2).rem(p);
        let inv = match modinv(&den, p) { Some(v) => v, None => return None };
        num.mul(&inv).rem(p)
    } else {
        let num = fsub(y2, y1, p);
        let den = fsub(x2, x1, p);
        let inv = match modinv(&den, p) { Some(v) => v, None => return None };
        num.mul(&inv).rem(p)
    };
    let x3 = fsub(&lam.mul(&lam).rem(p), &fadd(x1, x2, p), p);
    let y3 = fsub(&lam.mul(&fsub(x1, &x3, p)).rem(p), y1, p);
    Some((x3, y3))
}

fn ec_mul_raw(k: &Big, pt: &(Big, Big), a: &Big, p: &Big) -> Point {
    let mut res: Point = None;
    let mut base: Point = Some(pt.clone());
    let bl = k.bitlen();
    for i in 0..bl {
        if k.bit(i) {
            res = ec_add(&res, &base, a, p);
        }
        base = ec_add(&base, &base.clone(), a, p);
    }
    res
}

fn ec_mul(k: &Big, pt: &(Big, Big), a: &Big, p: &Big) -> (Big, Big) {
    match ec_mul_raw(k, pt, a, p) {
        Some((x, y)) => (x, y),
        None => (Big::zero(), Big::zero()), // infinity encoding (see module docs)
    }
}

fn ec_mul_point(k: &Big, pt: &(Big, Big), a: &Big, p: &Big) -> Point {
    ec_mul_raw(k, pt, a, p)
}

fn ecdsa_sign(p: &Big, a: &Big, n: &Big, k: &Big, g: &(Big, Big), e: &Big, d: &Big, pka: &mut Pka) -> (Big, Big, u64, Big, Big) {
    if p.is_zero() || n.is_zero() {
        pka.set_ramerr();
        return (Big::zero(), Big::zero(), 1, Big::zero(), Big::zero());
    }
    let (fx, fy) = ec_mul(k, g, a, p);
    let r = fx.rem(n);
    if r.is_zero() {
        return (r, Big::zero(), 1, fx, fy);
    }
    let kinv = match modinv(k, n) { Some(v) => v, None => return (r, Big::zero(), 2, fx, fy) };
    let s = kinv.mul(&e.rem(n).add(&r.mul(&d.rem(n)).rem(n)).rem(n)).rem(n);
    if s.is_zero() {
        (r, s, 2, fx, fy)
    } else {
        (r, s, 0, fx, fy)
    }
}

fn ecdsa_verify(p: &Big, a: &Big, n: &Big, g: &(Big, Big), q: &(Big, Big), r: &Big, s: &Big, e: &Big, pka: &mut Pka) -> u64 {
    if p.is_zero() || n.is_zero() {
        pka.set_ramerr();
        return 1;
    }
    if r.is_zero() || s.is_zero() || *r >= *n || *s >= *n {
        return 1;
    }
    let w = match modinv(s, n) { Some(v) => v, None => return 1 };
    let u1 = e.rem(n).mul(&w).rem(n);
    let u2 = r.mul(&w).rem(n);
    let p1 = ec_mul_point(&u1, g, a, p);
    let p2 = ec_mul_point(&u2, q, a, p);
    match ec_add(&p1, &p2, a, p) {
        Some((x, _)) => if x.rem(n) == *r { 0 } else { 1 },
        None => 1,
    }
}

// --- signed coefficient for extended Euclid ---

#[derive(Clone, PartialEq)]
struct SBig {
    neg: bool,
    mag: Big,
}

impl SBig {
    fn zero() -> Self { SBig { neg: false, mag: Big::zero() } }
    fn one() -> Self { SBig { neg: false, mag: Big::one() } }
    fn mul_big(&self, m: &Big) -> SBig {
        if self.mag.is_zero() || m.is_zero() { return SBig::zero(); }
        SBig { neg: self.neg, mag: self.mag.mul(m) }
    }
    fn sub(&self, o: &SBig) -> SBig {
        // self - o
        let oneg = SBig { neg: !o.neg, mag: o.mag.clone() };
        self.add(&oneg)
    }
    fn add(&self, o: &SBig) -> SBig {
        if self.mag.is_zero() { return o.clone(); }
        if o.mag.is_zero() { return self.clone(); }
        if self.neg == o.neg {
            SBig { neg: self.neg, mag: self.mag.add(&o.mag) }
        } else if self.mag >= o.mag {
            SBig { neg: self.neg, mag: self.mag.sub(&o.mag) }
        } else {
            SBig { neg: o.neg, mag: o.mag.sub(&self.mag) }
        }
    }
    fn to_mod(&self, n: &Big) -> Big {
        let m = self.mag.rem(n);
        if self.neg && !m.is_zero() { n.sub(&m) } else { m }
    }
}

// --- Big: little-endian u32 limbs, trimmed (empty == zero) ---

#[derive(Clone, PartialEq, Eq)]
pub struct Big {
    limbs: Vec<u32>,
}

// Numeric order (limbs are little-endian + trimmed): by length, then
// from the most-significant limb down. (Derived Vec order would compare
// the least-significant limb first — wrong for multi-limb values.)
impl PartialOrd for Big {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Big {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        if self.limbs.len() != o.limbs.len() {
            return self.limbs.len().cmp(&o.limbs.len());
        }
        for i in (0..self.limbs.len()).rev() {
            match self.limbs[i].cmp(&o.limbs[i]) {
                Ordering::Equal => continue,
                c => return c,
            }
        }
        Ordering::Equal
    }
}

impl Big {
    fn zero() -> Big { Big { limbs: Vec::new() } }
    fn one() -> Big { Big { limbs: vec![1] } }
    fn from_u64(v: u64) -> Big {
        let mut b = Big { limbs: vec![(v & 0xFFFF_FFFF) as u32, (v >> 32) as u32] };
        b.trim();
        b
    }
    fn from_limbs(v: Vec<u32>) -> Big {
        let mut b = Big { limbs: v };
        b.trim();
        b
    }
    fn is_zero(&self) -> bool { self.limbs.is_empty() }
    fn is_one(&self) -> bool { self.limbs.len() == 1 && self.limbs[0] == 1 }
    fn trim(&mut self) {
        while self.limbs.last() == Some(&0) { self.limbs.pop(); }
    }
    fn limb(&self, i: usize) -> u32 { self.limbs.get(i).copied().unwrap_or(0) }
    fn bitlen(&self) -> u32 {
        match self.limbs.last() {
            None => 0,
            Some(&top) => (self.limbs.len() as u32 - 1) * 32 + (32 - top.leading_zeros()),
        }
    }
    fn bit(&self, i: u32) -> bool {
        let limb = (i / 32) as usize;
        self.limb(limb) >> (i % 32) & 1 == 1
    }
    fn shl_limbs(&self, limbs: usize) -> Big {
        if self.is_zero() { return Big::zero(); }
        let mut v = vec![0u32; limbs];
        v.extend_from_slice(&self.limbs);
        Big { limbs: v }
    }
    /// Left shift by `bits` bits (Shl<u32> sugar would hide intent).
    fn shl(&self, bits: u32) -> Big {
        if self.is_zero() || bits == 0 { return self.clone(); }
        let limb_shift = (bits / 32) as usize;
        let bit_shift = bits % 32;
        let base = self.shl_limbs(limb_shift);
        if bit_shift == 0 { return base; }
        let mut v = vec![0u32; base.limbs.len() + 1];
        for i in 0..base.limbs.len() {
            v[i] |= base.limbs[i] << bit_shift;
            v[i + 1] |= base.limbs[i] >> (32 - bit_shift);
        }
        let mut b = Big { limbs: v };
        b.trim();
        b
    }
    fn shr_limbs_bits(&self, bits: u32) -> Big {
        if bits == 0 { return self.clone(); }
        let limb_shift = (bits / 32) as usize;
        let bit_shift = bits % 32;
        if limb_shift >= self.limbs.len() { return Big::zero(); }
        let mut v = Vec::with_capacity(self.limbs.len() - limb_shift);
        for i in limb_shift..self.limbs.len() {
            let mut w = self.limbs[i] >> bit_shift;
            if bit_shift > 0 && i + 1 < self.limbs.len() {
                w |= self.limbs[i + 1] << (32 - bit_shift);
            }
            v.push(w);
        }
        Big::from_limbs(v)
    }
    fn add(&self, o: &Big) -> Big {
        let n = self.limbs.len().max(o.limbs.len());
        let mut v = Vec::with_capacity(n + 1);
        let mut carry: u64 = 0;
        for i in 0..n {
            let t = self.limb(i) as u64 + o.limb(i) as u64 + carry;
            v.push(t as u32);
            carry = t >> 32;
        }
        if carry > 0 { v.push(carry as u32); }
        Big::from_limbs(v)
    }
    /// self - o; requires self >= o.
    fn sub(&self, o: &Big) -> Big {
        debug_assert!(self >= o);
        let mut v = Vec::with_capacity(self.limbs.len());
        let mut borrow: i64 = 0;
        for i in 0..self.limbs.len() {
            let t = self.limbs[i] as i64 - o.limb(i) as i64 - borrow;
            if t < 0 {
                v.push((t + (1i64 << 32)) as u32);
                borrow = 1;
            } else {
                v.push(t as u32);
                borrow = 0;
            }
        }
        Big::from_limbs(v)
    }
    fn mul_u32(&self, m: u32) -> Big {
        if m == 0 || self.is_zero() { return Big::zero(); }
        let mut v = Vec::with_capacity(self.limbs.len() + 1);
        let mut carry: u64 = 0;
        for &l in &self.limbs {
            let t = l as u64 * m as u64 + carry;
            v.push(t as u32);
            carry = t >> 32;
        }
        if carry > 0 { v.push(carry as u32); }
        Big::from_limbs(v)
    }
    fn mul(&self, o: &Big) -> Big {
        if self.is_zero() || o.is_zero() { return Big::zero(); }
        let mut v = vec![0u32; self.limbs.len() + o.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            let mut carry: u128 = 0;
            for (j, &b) in o.limbs.iter().enumerate() {
                let t = v[i + j] as u128 + a as u128 * b as u128 + carry;
                v[i + j] = t as u32;
                carry = t >> 32;
            }
            let mut k = i + o.limbs.len();
            let mut c = carry;
            while c > 0 {
                let t = v[k] as u128 + c;
                v[k] = t as u32;
                c = t >> 32;
                k += 1;
            }
        }
        Big::from_limbs(v)
    }
    fn divmod(&self, v: &Big) -> (Big, Big) {
        assert!(!v.is_zero(), "PKA bignum divmod by zero");
        if self < v {
            return (Big::zero(), self.clone());
        }
        if v.limbs.len() == 1 {
            let d = v.limbs[0] as u64;
            let mut q = vec![0u32; self.limbs.len()];
            let mut rem: u64 = 0;
            for i in (0..self.limbs.len()).rev() {
                let cur = (rem << 32) | self.limbs[i] as u64;
                q[i] = (cur / d) as u32;
                rem = cur % d;
            }
            return (Big::from_limbs(q), Big::from_limbs(vec![rem as u32]));
        }
        // Knuth Algorithm D (TAOCP 4.3.1), base 2^32.
        let n = v.limbs.len();
        let m = self.limbs.len() - n;
        let shift = v.limbs[n - 1].leading_zeros();
        let vn = v.shl(shift);
        let mut un = self.shl(shift);
        un.limbs.resize(self.limbs.len() + 1, 0);
        let mut q = vec![0u32; m + 1];
        let b: u128 = 1 << 32;
        for jj in (0..=m).rev() {
            let j = jj;
            let num = ((un.limbs[j + n] as u128) << 32) | un.limbs[j + n - 1] as u128;
            let top = vn.limbs[n - 1] as u128;
            let mut qhat = num / top;
            let mut rhat = num % top;
            loop {
                if qhat >= b || qhat * vn.limbs[n - 2] as u128 > ((rhat << 32) | un.limbs[j + n - 2] as u128) {
                    qhat -= 1;
                    rhat += top;
                    if qhat < b && rhat < b {
                        // re-test with the corrected estimates
                        if qhat * vn.limbs[n - 2] as u128 <= ((rhat << 32) | un.limbs[j + n - 2] as u128) {
                            break;
                        }
                    }
                } else {
                    break;
                }
            }
            if qhat >= b { qhat = b - 1; }
            // un[j..j+n] -= qhat * vn[0..n]; add-back loop guards the estimate.
            loop {
                let prod = vn.mul_u32(qhat as u32);
                let seg: Vec<u32> = un.limbs[j..=j + n].to_vec();
                let seg_big = Big { limbs: seg.clone() };
                let mut prod_limbs = prod.limbs.clone();
                prod_limbs.resize(n + 1, 0);
                let prod_big = Big::from_limbs(prod_limbs);
                if seg_big >= prod_big {
                    // subtract with borrow
                    let mut borrow: i64 = 0;
                    for i in 0..=n {
                        let t = seg[i] as i64 - prod_big.limb(i) as i64 - borrow;
                        if t < 0 {
                            un.limbs[j + i] = (t + (1i64 << 32)) as u32;
                            borrow = 1;
                        } else {
                            un.limbs[j + i] = t as u32;
                            borrow = 0;
                        }
                    }
                    debug_assert_eq!(borrow, 0);
                    break;
                }
                qhat -= 1;
            }
            q[j] = qhat as u32;
        }
        let rem_full = Big { limbs: un.limbs[..n].to_vec() };
        let rem = rem_full.shr_limbs_bits(shift);
        (Big::from_limbs(q), rem)
    }
    fn rem(&self, v: &Big) -> Big {
        self.divmod(v).1
    }
}

impl std::ops::Shl<u32> for Big {
    type Output = Big;
    fn shl(self, rhs: u32) -> Big { Big::shl(&self, rhs) }
}

impl Peripheral for Pka {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr,
            0x04 => self.sr_flags, // BUSY (bit16) never set: synchronous
            0x08 => 0, // CLRFR is write-to-clear; reads return 0
            0x1FF4 => 0x10, // VERR (SVD resetValue)
            0x1FF8 => 0x0017_0061, // IPIDR (SVD resetValue)
            0x1FFC => 0xA3C5_DD08, // SIDR (SVD resetValue)
            _ if (RAM_OFFSET..RAM_END).contains(&offset) => {
                self.ram_read_word(((offset - RAM_OFFSET) >> 2) as usize)
            }
            _ if offset >= RAM_END && offset < 0x1FF4 => {
                self.sr_flags |= SR_ADDRERRF;
                0
            }
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                let mode = (value & CR_MODE_MASK) >> 8;
                self.cr = value & (CR_EN | CR_SECLVL | CR_MODE_MASK | CR_PROCENDIE | CR_RAMERRIE | CR_ADDRERRIE);
                if value & CR_START != 0 && value & CR_EN != 0 {
                    self.execute(mode);
                }
                self.maybe_pend(sys);
            }
            0x08 => {
                if value & SR_PROCENDF != 0 { self.sr_flags &= !SR_PROCENDF; }
                if value & SR_RAMERRF != 0 { self.sr_flags &= !SR_RAMERRF; }
                if value & SR_ADDRERRF != 0 { self.sr_flags &= !SR_ADDRERRF; }
            }
            _ if (RAM_OFFSET..RAM_END).contains(&offset) => {
                let idx = ((offset - RAM_OFFSET) >> 2) as usize;
                self.ram[idx] = value;
            }
            _ if offset >= RAM_END && offset < 0x1FF4 => {
                self.sr_flags |= SR_ADDRERRF;
                self.maybe_pend(sys);
            }
            _ => {}
        }
    }
}

impl Big {
    #[cfg(test)]
    fn from_u128(v: u128) -> Big {
        Big::from_limbs(vec![v as u32, (v >> 32) as u32, (v >> 64) as u32, (v >> 96) as u32])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peripherals::Peripheral;
    use std::rc::Rc;

    fn setup() -> (Rc<System>, Pka) {
        let sys = crate::system::test_dummy_system();
        (sys, Pka::default())
    }

    fn wr(p: &mut Pka, sys: &System, off: u32, v: u32) {
        p.write(sys, off, v);
    }

    fn ram_wr(p: &mut Pka, sys: &System, word: usize, v: u32) {
        wr(p, sys, RAM_OFFSET + 4 * word as u32, v);
    }

    fn ram_rd(p: &mut Pka, sys: &System, word: usize) -> u32 {
        p.read(sys, RAM_OFFSET + 4 * word as u32)
    }

    fn wr_words(p: &mut Pka, sys: &System, start: usize, words: &[u32]) {
        for (i, &w) in words.iter().enumerate() {
            ram_wr(p, sys, start + i, w);
        }
    }

    fn start_op(p: &mut Pka, sys: &System, mode: u32) {
        wr(p, sys, 0x00, CR_EN | CR_START | (mode << 8));
        assert_ne!(p.read(sys, 0x04) & SR_PROCENDF, 0, "PROCENDF after mode {mode:#x}");
        assert_eq!(p.read(sys, 0x04) & SR_BUSY, 0, "BUSY never observable (synchronous)");
        wr(p, sys, 0x08, SR_PROCENDF);
        assert_eq!(p.read(sys, 0x04) & SR_PROCENDF, 0, "CLRFR clears PROCENDF");
    }

    // Independent tiny powmod over u128 (written differently from the
    // production Knuth-D path on purpose).
    fn powmod_small(base: u128, exp: u32, m: u128) -> u128 {
        let mut r: u128 = 1 % m;
        let mut b = base % m;
        let mut e = exp;
        while e > 0 {
            if e & 1 == 1 { r = r * b % m; }
            b = b * b % m;
            e >>= 1;
        }
        r
    }

    #[test]
    fn reset_values_match_svd() {
        let (sys, mut p) = setup();
        assert_eq!(p.read(&sys, 0x00), 0, "CR reset");
        assert_eq!(p.read(&sys, 0x04), 0, "SR reset");
        assert_eq!(p.read(&sys, 0x08), 0, "CLRFR reads 0");
        assert_eq!(p.read(&sys, 0x1FF4), 0x10, "VERR SVD resetValue");
        assert_eq!(p.read(&sys, 0x1FF8), 0x0017_0061, "IPIDR SVD resetValue");
        assert_eq!(p.read(&sys, 0x1FFC), 0xA3C5_DD08, "SIDR SVD resetValue");
        assert_eq!(ram_rd(&mut p, &sys, 0), 0, "RAM cleared at reset");
        assert_eq!(ram_rd(&mut p, &sys, RAM_WORDS - 1), 0, "RAM last word cleared");
        assert_eq!(Pka::new("PKAX").is_none(), true, "exact-name construction only");
    }

    #[test]
    fn ram_window_roundtrip_and_address_error() {
        let (sys, mut p) = setup();
        ram_wr(&mut p, &sys, 0, 0xDEAD_BEEF);
        ram_wr(&mut p, &sys, 500, 0x1234_5678);
        ram_wr(&mut p, &sys, RAM_WORDS - 1, 0xABCD_EF01);
        assert_eq!(ram_rd(&mut p, &sys, 0), 0xDEAD_BEEF);
        assert_eq!(ram_rd(&mut p, &sys, 500), 0x1234_5678);
        assert_eq!(ram_rd(&mut p, &sys, RAM_WORDS - 1), 0xABCD_EF01);
        // Reserved gap reads 0, no error flag.
        assert_eq!(p.read(&sys, 0x100), 0);
        assert_eq!(p.read(&sys, 0x04) & SR_ADDRERRF, 0);
        // First word past RAM end: ADDRERRF (+ clear via CLRFR).
        assert_eq!(p.read(&sys, RAM_END), 0);
        assert_ne!(p.read(&sys, 0x04) & SR_ADDRERRF, 0, "ADDRERRF on out-of-RAM access");
        wr(&mut p, &sys, 0x08, SR_ADDRERRF);
        assert_eq!(p.read(&sys, 0x04) & SR_ADDRERRF, 0, "CLRFR clears ADDRERRF");
    }

    #[test]
    fn modexp_small_known_vector() {
        let (sys, mut p) = setup();
        // 5^117 mod 23 = 17 (hand-derived; cross-checked independently).
        assert_eq!(powmod_small(5, 117, 23), 17);
        ram_wr(&mut p, &sys, W_EXP_BITS, 32);
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_ARI_OP2, 5); // base A @0xA44
        ram_wr(&mut p, &sys, W_ARI_OUT, 117); // exponent @0xBD0
        ram_wr(&mut p, &sys, W_MOD599, 23);
        start_op(&mut p, &sys, MODE_MOD_EXP);
        assert_eq!(ram_rd(&mut p, &sys, W_MODEXP_OUT), 17, "5^117 mod 23");
    }

    #[test]
    fn modexp_256bit_vector() {
        let (sys, mut p) = setup();
        // n = 2^255-19, A = 0x1234..CDEF (256-bit constant) mod n,
        // E = 65537. Expected = A^E mod n computed independently
        // (Python pow) and hard-coded here as little-endian words.
        let a_words: [u32; 8] = [0x90AB_CDEF, 0x1234_5678, 0x90AB_CDEF, 0x1234_5678,
                                  0x90AB_CDEF, 0x1234_5678, 0x90AB_CDEF, 0x1234_5678];
        let n_words: [u32; 8] = [0xFFFF_FFED, 0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF,
                                  0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF, 0x7FFF_FFFF];
        let expect: [u32; 8] = [0x0F9D_5933, 0xB95D_3E8C, 0x6ACD_BA27, 0xAB5E_A36E,
                                 0x9C2E_71BC, 0xB028_6EC8, 0x50F2_8D6E, 0x52F3_4BF4];
        ram_wr(&mut p, &sys, W_EXP_BITS, 32);
        ram_wr(&mut p, &sys, W_OP_BITS, 256);
        wr_words(&mut p, &sys, W_ARI_OP2, &a_words);
        ram_wr(&mut p, &sys, W_ARI_OUT, 65537);
        wr_words(&mut p, &sys, W_MOD599, &n_words);
        start_op(&mut p, &sys, MODE_MOD_EXP);
        for (i, &e) in expect.iter().enumerate() {
            assert_eq!(ram_rd(&mut p, &sys, W_MODEXP_OUT + i), e, "word {i}");
        }
    }

    #[test]
    fn montgomery_param_vector() {
        let (sys, mut p) = setup();
        // n=23, nbBits=32 -> R=2^32, R^2 mod 23 = 6. Independent check:
        // successive doubling mod 23 over u128, 64 steps.
        let mut acc: u128 = 1;
        for _ in 0..64 { acc = (acc * 2) % 23; }
        assert_eq!(acc, 6);
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_MOD599, 23);
        start_op(&mut p, &sys, MODE_MONT_PARAM);
        assert_eq!(ram_rd(&mut p, &sys, W_MONT_PARAM), 6, "R^2 mod 23");
    }

    #[test]
    fn montmul_identity_and_direct() {
        let (sys, mut p) = setup();
        // Montgomery identity: BR x 1 -> B, with B=5, R=2^32, n=23.
        // BR = 5*R mod 23 computed independently over u128.
        let br = (5u128 * ((1u128 << 32) % 23)) % 23;
        assert_eq!(br, 14);
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_MOD599, 23);
        ram_wr(&mut p, &sys, W_ARI_OP1, br as u32);
        ram_wr(&mut p, &sys, W_ARI_OP2, 1);
        start_op(&mut p, &sys, MODE_MONT_MUL);
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT), 5, "BR x 1 leaves Montgomery domain");
        // Direct: mont(5,7) = 35 * R^-1 mod 23 = 70 mod 23 = 1.
        assert_eq!((5u128 * 7 * 2) % 23, 1); // R^-1 mod 23 == 2 since R mod 23 == 12
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_MOD599, 23);
        ram_wr(&mut p, &sys, W_ARI_OP1, 5);
        ram_wr(&mut p, &sys, W_ARI_OP2, 7);
        start_op(&mut p, &sys, MODE_MONT_MUL);
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT), 1, "mont(5,7) mod 23");
    }

    #[test]
    fn modinv_small_vectors() {
        let (sys, mut p) = setup();
        // 5^-1 mod 23 = 14 (5*14=70=69+1).
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_ARI_OP1, 5);
        ram_wr(&mut p, &sys, W_ARI_OP2, 23);
        start_op(&mut p, &sys, MODE_MOD_INV);
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT), 14);
        // 10^-1 mod 23 = 7 (10*7=70).
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_ARI_OP1, 10);
        ram_wr(&mut p, &sys, W_ARI_OP2, 23);
        start_op(&mut p, &sys, MODE_MOD_INV);
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT), 7);
    }

    #[test]
    fn arithmetic_ops_small() {
        let (sys, mut p) = setup();
        // ADD with carry-out word: 0xFFFFFFFF + 1.
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_ARI_OP1, 0xFFFF_FFFF);
        ram_wr(&mut p, &sys, W_ARI_OP2, 1);
        start_op(&mut p, &sys, MODE_ADD);
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT), 0);
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT + 1), 1, "ADD overflow word");
        // SUB wrap (M=32 multiple of 32): 5 - 7 + 2^32 = 0xFFFFFFFE.
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_ARI_OP1, 5);
        ram_wr(&mut p, &sys, W_ARI_OP2, 7);
        start_op(&mut p, &sys, MODE_SUB);
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT), 0xFFFF_FFFE);
        // MUL: 0xFFFFFFFF^2 = 0xFFFFFFFE00000001.
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_ARI_OP1, 0xFFFF_FFFF);
        ram_wr(&mut p, &sys, W_ARI_OP2, 0xFFFF_FFFF);
        start_op(&mut p, &sys, MODE_MUL);
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT), 0x0000_0001);
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT + 1), 0xFFFF_FFFE);
        // CMP codes: =0, >1, <2.
        for (a, b, code) in [(9u32, 9u32, 0u32), (9, 4, 1), (4, 9, 2)] {
            ram_wr(&mut p, &sys, W_OP_BITS, 32);
            ram_wr(&mut p, &sys, W_ARI_OP1, a);
            ram_wr(&mut p, &sys, W_ARI_OP2, b);
            start_op(&mut p, &sys, MODE_CMP);
            assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT), code, "cmp {a} vs {b}");
        }
    }

    #[test]
    fn modular_add_sub_red_small() {
        let (sys, mut p) = setup();
        // MODADD: (20+10) mod 23 = 7.
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_ARI_OP1, 20);
        ram_wr(&mut p, &sys, W_ARI_OP2, 10);
        ram_wr(&mut p, &sys, W_MOD599, 23);
        start_op(&mut p, &sys, MODE_MOD_ADD);
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT), 7);
        // MODSUB: (5-10) mod 23 = 18.
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_ARI_OP1, 5);
        ram_wr(&mut p, &sys, W_ARI_OP2, 10);
        ram_wr(&mut p, &sys, W_MOD599, 23);
        start_op(&mut p, &sys, MODE_MOD_SUB);
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT), 18);
        // MODRED: 100 mod 23 = 8. (op length @word0, mod length @word1)
        ram_wr(&mut p, &sys, W_EXP_BITS, 32);
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_ARI_OP1, 100);
        ram_wr(&mut p, &sys, W_ARI_OP2, 23);
        start_op(&mut p, &sys, MODE_MOD_RED);
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT), 8);
    }

    fn ecc_setup(p: &mut Pka, sys: &System) {
        // Tiny curve y^2 = x^3 + x + 3 over p=17; G=(2,8) on curve,
        // 2G=(12,3) (derived independently, see module docs vectors).
        ram_wr(p, sys, W_EXP_BITS, 32); // k / order bits
        ram_wr(p, sys, W_OP_BITS, 32); // modulus bits
        ram_wr(p, sys, W_A_SIGN, 0);
        ram_wr(p, sys, W_ECC_A, 1);
        ram_wr(p, sys, W_ECC_P, 17);
        ram_wr(p, sys, W_POINT_B, 3);
        ram_wr(p, sys, W_ECC_X, 2);
        ram_wr(p, sys, W_ECC_Y, 8);
    }

    #[test]
    fn ecc_point_check_and_mul() {
        let (sys, mut p) = setup();
        ecc_setup(&mut p, &sys);
        start_op(&mut p, &sys, MODE_POINT_CHECK);
        assert_eq!(ram_rd(&mut p, &sys, W_EXP_BITS), 0, "G on curve");
        ram_wr(&mut p, &sys, W_ECC_X, 0);
        ram_wr(&mut p, &sys, W_ECC_Y, 0);
        start_op(&mut p, &sys, MODE_POINT_CHECK);
        assert_ne!(ram_rd(&mut p, &sys, W_EXP_BITS), 0, "(0,0) off curve");
        // ECCMul: 2*G = (12,3).
        ecc_setup(&mut p, &sys);
        ram_wr(&mut p, &sys, W_ECC_K, 2);
        start_op(&mut p, &sys, MODE_ECC_MUL);
        assert_eq!(ram_rd(&mut p, &sys, W_ECC_X), 12, "2G.x");
        assert_eq!(ram_rd(&mut p, &sys, W_ECC_Y), 3, "2G.y");
    }

    #[test]
    fn ecdsa_sign_and_verify_tiny_curve() {
        let (sys, mut p) = setup();
        // Curve/order as in ecc_setup (p=17, a=1, b=3, n=17, G=(2,8)).
        // d=5, k=7, e=9 -> kG=(11,6), r=11, s=14; Q=dG=(7,9).
        ecc_setup(&mut p, &sys);
        ram_wr(&mut p, &sys, W_ECC_K, 7);
        ram_wr(&mut p, &sys, W_SIGN_HASH, 9);
        ram_wr(&mut p, &sys, W_SIGN_D, 5);
        ram_wr(&mut p, &sys, W_SIGN_ORDER, 17);
        start_op(&mut p, &sys, MODE_ECDSA_SIGN);
        assert_eq!(ram_rd(&mut p, &sys, W_SIGN_ERR), 0, "sign no error");
        assert_eq!(ram_rd(&mut p, &sys, W_SIGN_R), 11, "r");
        assert_eq!(ram_rd(&mut p, &sys, W_SIGN_S), 14, "s");
        assert_eq!(ram_rd(&mut p, &sys, W_SIGN_FX), 11, "kG.x");
        assert_eq!(ram_rd(&mut p, &sys, W_SIGN_FY), 6, "kG.y");
        // Verify (distinct slots per CMSIS): valid -> 0 at word 108.
        ram_wr(&mut p, &sys, W_OP_BITS, 32); // order bits @0x404 = word1
        ram_wr(&mut p, &sys, W_VERIF_MODBITS, 32);
        ram_wr(&mut p, &sys, W_VERIF_ASIGN, 0);
        ram_wr(&mut p, &sys, W_ECC_P, 1); // verif |a| @0x460 = word 24
        ram_wr(&mut p, &sys, W_VERIF_P, 17);
        ram_wr(&mut p, &sys, W_VERIF_GX, 2);
        ram_wr(&mut p, &sys, W_VERIF_GY, 8);
        ram_wr(&mut p, &sys, W_VERIF_QX, 7);
        ram_wr(&mut p, &sys, W_VERIF_QY, 9);
        ram_wr(&mut p, &sys, W_VERIF_R, 11);
        ram_wr(&mut p, &sys, W_VERIF_S, 14);
        ram_wr(&mut p, &sys, W_VERIF_HASH, 9);
        ram_wr(&mut p, &sys, W_MOD599, 17);
        start_op(&mut p, &sys, MODE_ECDSA_VERIF);
        assert_eq!(ram_rd(&mut p, &sys, W_ECC_Y), 0, "valid signature");
        // Tampered s=15 -> invalid (u1G+u2Q x = 12 != r=11, derived).
        ram_wr(&mut p, &sys, W_VERIF_S, 15);
        start_op(&mut p, &sys, MODE_ECDSA_VERIF);
        assert_ne!(ram_rd(&mut p, &sys, W_ECC_Y), 0, "tampered signature invalid");
    }

    #[test]
    fn rsa_crt_small_vector() {
        let (sys, mut p) = setup();
        // p=101, q=103, d=17: dp=dq=17, qInv=q^-1 mod p=51, A=1234.
        // Expected A^d mod pq = 8493 (independently computed).
        assert_eq!(powmod_small(1234, 17, 101 * 103), 8493);
        ram_wr(&mut p, &sys, W_OP_BITS, 32); // total bits (1 word class)
        ram_wr(&mut p, &sys, W_CRT_DP, 17);
        ram_wr(&mut p, &sys, W_ARI_OUT, 17); // dq @0xBD0
        ram_wr(&mut p, &sys, W_CRT_QINV, 51);
        ram_wr(&mut p, &sys, W_CRT_P, 101);
        ram_wr(&mut p, &sys, W_MOD599, 103); // q
        ram_wr(&mut p, &sys, W_CRT_A, 1234);
        start_op(&mut p, &sys, MODE_RSA_CRT);
        assert_eq!(ram_rd(&mut p, &sys, W_MODEXP_OUT), 8493, "CRT result");
    }

    #[test]
    fn irq_pends_and_en_gates_start() {
        let (sys, mut p) = setup();
        // EN=0 + START: no execution, PROCENDF stays clear.
        ram_wr(&mut p, &sys, W_OP_BITS, 32);
        ram_wr(&mut p, &sys, W_ARI_OP1, 5);
        ram_wr(&mut p, &sys, W_ARI_OP2, 23);
        wr(&mut p, &sys, 0x00, CR_START | (MODE_MOD_INV << 8));
        assert_eq!(p.read(&sys, 0x04) & SR_PROCENDF, 0, "EN=0 gates START");
        // EN=1 + START + PROCENDIE: completes and pends IRQ 29.
        wr(&mut p, &sys, 0x00, CR_EN | CR_START | CR_PROCENDIE | (MODE_MOD_INV << 8));
        assert_ne!(p.read(&sys, 0x04) & SR_PROCENDF, 0);
        assert!(sys.p.nvic.borrow().irq_pending(PKA_IRQ), "PKA IRQ29 pended");
        assert_eq!(p.read(&sys, 0x00) & CR_START, 0, "START self-clears");
        assert_eq!(ram_rd(&mut p, &sys, W_ARI_OUT), 14);
    }

    #[test]
    fn new_wasm_dispatch_covers_ram_window() {
        // Full MMIO dispatch (new_wasm map): the explicit 0x2000 slot at
        // 0x58002000 must cover CR/SR and the RAM window at +0x400 —
        // a 0x400-capped slot (the regs-table default) would miss RAM.
        let sys = crate::system::test_dummy_system();
        let ram0 = PKA_BASE + RAM_OFFSET;
        sys.p.write(&sys, ram0, 4, 0xCAFE_BABE);
        assert_eq!(sys.p.read(&sys, ram0, 4), 0xCAFE_BABE, "RAM via dispatch");
        assert_eq!(sys.p.read(&sys, PKA_BASE + 0x1FF8, 4), 0x0017_0061, "IPIDR via dispatch");
        // MODEXP through the dispatch too: 5^117 mod 23 = 17.
        let wr = |addr: u32, v: u32| sys.p.write(&sys, addr, 4, v);
        wr(ram0 + 4 * W_EXP_BITS as u32, 32);
        wr(ram0 + 4 * W_OP_BITS as u32, 32);
        wr(ram0 + 4 * W_ARI_OP2 as u32, 5);
        wr(ram0 + 4 * W_ARI_OUT as u32, 117);
        wr(ram0 + 4 * W_MOD599 as u32, 23);
        wr(PKA_BASE, CR_EN | CR_START | (MODE_MOD_EXP << 8));
        assert_ne!(sys.p.read(&sys, PKA_BASE + 4, 4) & SR_PROCENDF, 0);
        assert_eq!(sys.p.read(&sys, ram0 + 4 * W_MODEXP_OUT as u32, 4), 17);
    }

    #[test]
    fn from_svd_slot_covers_ram_window() {
        // WB55 SVD map: PKA slot must span the full 0x2000 block (the
        // generic 0x400 size cap would cut off the RAM at +0x400).
        let gpio = crate::peripherals::gpio::GpioPorts::default();
        let ext = crate::ext_devices::ExtDevices::default();
        let per = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32wb55xx.svd"), gpio, &ext);
        let slot = per.peripherals.iter().find(|s| s.start == PKA_BASE)
            .expect("PKA slot registered from WB SVD");
        assert_eq!(slot.end, PKA_BASE + 0x2000, "PKA slot spans RAM + ID regs");
        let sys = crate::system::test_dummy_system();
        per.write(&sys, PKA_BASE + RAM_OFFSET, 4, 0x0BAD_F00D);
        assert_eq!(per.read(&sys, PKA_BASE + RAM_OFFSET, 4), 0x0BAD_F00D);
    }

    #[test]
    fn bignum_divmod_against_u128() {
        // Direct Knuth-D cross-check vs u128 arithmetic on fixed vectors
        // (independent computation path).
        let cases: [(u128, u128); 4] = [
            (123_456_789_012_345_678, 97),
            (u128::MAX, 0xFFFF_FFFF_FFFF_FFFF),
            (1u128 << 100, (1u128 << 61) - 1),
            (0xDEAD_BEEF_CAFE_F00D_u128, 0x1234_5678_9ABC_DEF0),
        ];
        for (u, v) in cases {
            let ub = Big::from_u128(u);
            let vb = Big::from_u128(v);
            let (q, r) = ub.divmod(&vb);
            let q128 = q.limb(0) as u128 | (q.limb(1) as u128) << 32 | (q.limb(2) as u128) << 64 | (q.limb(3) as u128) << 96;
            let r128 = r.limb(0) as u128 | (r.limb(1) as u128) << 32 | (r.limb(2) as u128) << 64 | (r.limb(3) as u128) << 96;
            assert_eq!(q128, u / v, "quotient {u:#x}/{v:#x}");
            assert_eq!(r128, u % v, "remainder {u:#x}/{v:#x}");
        }
    }
}
