//! WASM-native Thumb-2 (Cortex-M4) interpreter core.
//!
//! Decodes and executes integer Thumb/Thumb-2 instructions against a
//! [`Memory`](super::mem::Memory) and the shared peripheral model. Every
//! encoding here was verified against `arm-none-eabi-as`/`objdump` output
//! for the repo's own firmware (see the `t32.s`/`it3.s` probes): the op
//! nibble `X=(op1>>5)&0xF` maps `{0:AND,1:BIC,2:ORR,3:MVN,4:EOR,8:ADD,
//! 10:ADC,11:SBC,13:SUB,14:RSB}` uniformly across the F (modified-immediate)
//! and EA/EB (shifted-register) groups; `S=(op1>>4)&1`; `Rn=op1&0xF`.
//! `ThumbExpandImm` follows the ARM ARM (rotation uses `'1':imm12[6:0]`
//! rotated by `imm12[11:7]`). IT predication: instruction j>=2 uses `cond`
//! iff mask bit (5-j) equals cond bit 0 (verified against GAS for 13
//! IT forms — identical patterns assemble to different masks per cond).
//!
//! Anything not yet implemented (SVC, coprocessor, FPU, exception entry,
//! RSC/SRS, ...) records a [`CpuFault`](super::CpuFault) and stops, so gaps
//! are loud and precisely located instead of silently wrong.

use super::{mem::{Memory, FlatMemory}, Cpu};
use crate::system::WasmSystem;

pub(crate) fn len(op: u16) -> usize {
    let t = op >> 11;
    if t == 0b11101 || t == 0b11110 || t == 0b11111 {
        4
    } else {
        2
    }
}

#[inline]
fn sx(v: u32, b: u32) -> u32 {
    let s = 32 - b;
    ((v as i32) << s >> s) as u32
}
/// Signed 32-bit saturate of a 64-bit value. Returns (result, saturated).
#[inline]
fn sat32x(w: i64) -> (i32, bool) {
    if w > i32::MAX as i64 {
        (i32::MAX, true)
    } else if w < i32::MIN as i64 {
        (i32::MIN, true)
    } else {
        (w as i32, false)
    }
}
/// Saturate i64 `v` to a `bits`-wide lane (8/16), signed or unsigned.
/// Returns (masked lane value, saturated?). Used by the parallel Q/UQ ops.
#[inline]
fn sat_lane(v: i64, bits: u32, unsigned: bool) -> (u32, bool) {
    let (lo, hi) = if unsigned {
        (0i64, (1i64 << bits) - 1)
    } else {
        (-(1i64 << (bits - 1)), (1i64 << (bits - 1)) - 1)
    };
    if v > hi {
        (hi as u32 & ((1 << bits) - 1), true)
    } else if v < lo {
        (lo as u32 & ((1 << bits) - 1), true)
    } else {
        (v as u32 & ((1 << bits) - 1), false)
    }
}
/// One 16-bit lane combine for the parallel Q/UQ/SH/UH ops (ADD16/SUB16/
/// ASX/SAX families). `ah`/`bh` are raw 16-bit lane values; `sub` selects
/// subtract (vs add); `flavor` is the o2[7:4] nibble (1=Q signed-saturate,
/// 5=UQ unsigned-saturate, 2=SH halve-arithmetic, 6=UH halve-logical).
/// Returns (masked 16-bit result, saturated?).
#[inline]
fn lane16(ah: u32, bh: u32, sub: bool, flavor: u32) -> (u32, bool) {
    match flavor {
        1 => {
            let (a, b) = (ah as i16 as i64, bh as i16 as i64);
            sat_lane(if sub { a - b } else { a + b }, 16, false)
        }
        5 => {
            let (a, b) = (ah as i64, bh as i64);
            sat_lane(if sub { a - b } else { a + b }, 16, true)
        }
        2 => {
            let (a, b) = (ah as i16 as i32, bh as i16 as i32);
            (((if sub { a - b } else { a + b }) >> 1) as u32 & 0xFFFF, false)
        }
        _ => {
            (((if sub {
                ah.wrapping_sub(bh)
            } else {
                ah.wrapping_add(bh)
            }) >> 1)
                & 0xFFFF,
            false)
        }
    }
}
#[inline]
fn ror32(v: u32, s: u32) -> u32 {
    let s = s & 31;
    if s == 0 {
        v
    } else {
        (v >> s) | (v << (32 - s))
    }
}
/// VFP immediate expansion (ARM ARM VFPExpandImm, N=32): encodable value =
/// sign:exponent:fraction with exp = NOT(b):b*5:c:d. Pinned by GAS probes:
/// 0x70->1.0, 0x00->2.0, 0xE0->-0.5, 0x1B->6.75 (fpu.s/fpu7.s).
#[inline]
fn vfp_expand_imm(imm8: u32) -> u32 {
    let b = (imm8 >> 6) & 1;
    let exp = (((b ^ 1) << 7) | (b << 6) | (b << 5) | (b << 4) | (b << 3) | (b << 2)
        | (((imm8 >> 5) & 1) << 1)
        | ((imm8 >> 4) & 1)) as u32;
    (((imm8 >> 7) & 1) << 31) | (exp << 23) | ((imm8 & 0xF) << 19)
}

// ---- VFPv4-SP datapath helpers (FPU (c)) ----
// FPSCR cumulative exception flags.
const FPSCR_IOC: u32 = 1; // invalid operation
const FPSCR_DZC: u32 = 1 << 1; // divide by zero
const FPSCR_OFC: u32 = 1 << 2; // overflow
const FPSCR_UFC: u32 = 1 << 3; // underflow (v1: subnormal result; see below)
const FPSCR_IXC: u32 = 1 << 4; // inexact (v1: vcvt/f16 only, + OFC/UFC)

#[inline]
fn fpu_rmode(fpscr: u32) -> u32 {
    (fpscr >> 22) & 3 // 0 RNE, 1 +inf, 2 -inf, 3 zero
}
#[inline]
fn f32_subnormal(w: u32) -> bool {
    w & 0x7F800000 == 0 && w & 0x007F_FFFF != 0
}
#[inline]
fn f32_nan(w: u32) -> bool {
    w & 0x7F800000 == 0x7F800000 && w & 0x007F_FFFF != 0
}
#[inline]
fn f32_snan(w: u32) -> bool {
    f32_nan(w) && w & 0x0040_0000 == 0
}
#[inline]
fn f32_inf(w: u32) -> bool {
    w & 0x7FFF_FFFF == 0x7F800000
}
/// Flush-to-zero (FPSCR FZ, bit 24): subnormal inputs become signed zero.
/// Sign-preserving, per the ARM ARM flush pseudocode. Documented choice.
#[inline]
fn fpu_flush(w: u32, fpscr: u32) -> u32 {
    if fpscr & (1 << 24) != 0 && f32_subnormal(w) {
        w & 0x8000_0000
    } else {
        w
    }
}
/// Default NaN (FPSCR DN, bit 25): any NaN result is 0x7FC00000.
#[inline]
fn fpu_dn(w: u32, fpscr: u32) -> u32 {
    if fpscr & (1 << 25) != 0 && f32_nan(w) {
        0x7FC0_0000
    } else {
        w
    }
}
/// NaN-operand scan. Returns Some((result, ioc)) when any input is NaN:
/// SNaN anywhere -> IOC (+ DN ? default : quieted first SNaN); else the
/// first QNaN propagates quietly. None = no NaN inputs.
fn fpu_nan_scan(fpscr: u32, ops: &[u32]) -> Option<(u32, u32)> {
    let mut qnan: Option<u32> = None;
    for &o in ops {
        if f32_snan(o) {
            let r = if fpscr & (1 << 25) != 0 { 0x7FC0_0000 } else { o | 0x0040_0000 };
            return Some((r, FPSCR_IOC));
        }
        if qnan.is_none() && f32_nan(o) {
            qnan = Some(o);
        }
    }
    qnan.map(|q| (fpu_dn(q, fpscr), 0))
}
/// Overflow/underflow flags for a computed f32 result with all-finite,
/// non-NaN inputs (callers handle inf-input and invalid cases explicitly).
/// v1 approximation (documented): subnormal nonzero result -> UFC (+IXC);
/// +-inf result -> OFC (+IXC). Plain rounding never touches IXC here.
fn fpu_ou_flags(r: u32) -> u32 {
    if f32_inf(r) {
        FPSCR_OFC | FPSCR_IXC
    } else if f32_subnormal(r) {
        FPSCR_UFC | FPSCR_IXC
    } else {
        0
    }
}
/// Final rounding for add/sub/mul/div/sqrt. IXC fires whenever the
/// delivered result differs from the infinitely-precise value (exactness
/// via f64: add/sub/mul of f32 operands are exact in f64; div/sqrt carry
/// the standard double-rounding caveat — truth within half-f64-ulp of an
/// f32 boundary can mis-set it — documented). RNE takes the f32 result
/// directly (bit-identical to the historical path); other modes round the
/// f64-exact value.
fn fpu_final(fpscr: u32, r_rne: u32, exact: f64) -> (u32, u32) {
    if fpu_rmode(fpscr) == 0 {
        let mut fl = fpu_ou_flags(r_rne);
        if f32::from_bits(r_rne) as f64 != exact {
            fl |= FPSCR_IXC;
        }
        return (fpu_dn(r_rne, fpscr), fl);
    }
    let (rb, inexact) = fpu_round_f32(exact, fpu_rmode(fpscr));
    let mut fl = fpu_ou_flags(rb);
    if inexact {
        fl |= FPSCR_IXC;
    }
    (fpu_dn(rb, fpscr), fl)
}
/// f32 add/sub (sub flips b). Invalid (inf + -inf) -> NaN + IOC.
fn fpu_add(fpscr: u32, a: u32, b: u32, sub: bool) -> (u32, u32) {
    let a = fpu_flush(a, fpscr);
    let b = fpu_flush(b, fpscr);
    if let Some(n) = fpu_nan_scan(fpscr, &[a, b]) {
        return n;
    }
    let af = f32::from_bits(a);
    let bf = f32::from_bits(b);
    if af.is_infinite() && bf.is_infinite() && (af.is_sign_negative() != bf.is_sign_negative()) == !sub {
        return (fpu_dn(0x7FC0_0000, fpscr), FPSCR_IOC);
    }
    let r = if sub { af - bf } else { af + bf };
    let exact = if sub { af as f64 - bf as f64 } else { af as f64 + bf as f64 };
    fpu_final(fpscr, r.to_bits(), exact)
}
/// f32 multiply (neg flips an input sign up front — exact, so directed
/// rounding sees final signs). 0*inf -> NaN + IOC.
fn fpu_mul(fpscr: u32, a: u32, b: u32, neg: bool) -> (u32, u32) {
    let a = fpu_flush(a, fpscr);
    let b = fpu_flush(b, fpscr);
    let a = if neg { a ^ 0x8000_0000 } else { a };
    if let Some(n) = fpu_nan_scan(fpscr, &[a, b]) {
        return n;
    }
    let af = f32::from_bits(a);
    let bf = f32::from_bits(b);
    if (af == 0.0 && bf.is_infinite()) || (af.is_infinite() && bf == 0.0) {
        return (fpu_dn(0x7FC0_0000, fpscr), FPSCR_IOC);
    }
    fpu_final(fpscr, (af * bf).to_bits(), af as f64 * bf as f64)
}
/// f32 divide. 0/0 and inf/inf -> NaN + IOC; x/0 -> inf + DZC.
fn fpu_div(fpscr: u32, a: u32, b: u32) -> (u32, u32) {
    let a = fpu_flush(a, fpscr);
    let b = fpu_flush(b, fpscr);
    if let Some(n) = fpu_nan_scan(fpscr, &[a, b]) {
        return n;
    }
    let af = f32::from_bits(a);
    let bf = f32::from_bits(b);
    if bf == 0.0 {
        if af == 0.0 {
            return (fpu_dn(0x7FC0_0000, fpscr), FPSCR_IOC);
        }
        let r = (if af.is_sign_negative() != bf.is_sign_negative() { f32::NEG_INFINITY } else { f32::INFINITY }).to_bits();
        return (r, FPSCR_DZC);
    }
    if af.is_infinite() && bf.is_infinite() {
        return (fpu_dn(0x7FC0_0000, fpscr), FPSCR_IOC);
    }
    if bf.is_infinite() {
        // Finite/inf: exact zero, but the true quotient is tiny-nonzero.
        let r = (if af.is_sign_negative() != bf.is_sign_negative() { -0.0 } else { 0.0f32 }).to_bits();
        let fl = if af == 0.0 { 0 } else { FPSCR_UFC | FPSCR_IXC };
        return (r, fl);
    }
    if fpu_rmode(fpscr) == 0 {
        let rb = (af / bf).to_bits();
        fpu_final(fpscr, rb, af as f64 / bf as f64)
    } else {
        // Directed: exact integer long division (no f64 rounding anywhere).
        let (kept, sticky, exp, rs) = fpu_div_exact(a, b);
        fpu_pack(kept, sticky, exp, rs, fpu_rmode(fpscr))
    }
}
/// Accumulate: acc +/- (a*b), unfused (separate f32 mul then add, like
/// silicon — never mul_add). VNMLA/VNMLS negation is folded into the
/// operand signs up front (exact).
fn fpu_mla(fpscr: u32, acc: u32, a: u32, b: u32, sub: bool, neg: bool) -> (u32, u32) {
    // Negation is exact: fold it into the operand signs up front so the
    // add's zero-sign rules and directed rounding see the final signs.
    let (acc, a) = if neg { (acc ^ 0x8000_0000, a ^ 0x8000_0000) } else { (acc, a) };
    let (p, f1) = fpu_mul(fpscr, a, b, false);
    // A NaN product propagates through the add (flags OR, idempotent).
    let (r, f2) = fpu_add(fpscr, acc, p, sub);
    (fpu_dn(r, fpscr), f1 | f2)
}
/// f32 square root. Negative (nonzero) -> NaN + IOC.
fn fpu_sqrt(fpscr: u32, a: u32) -> (u32, u32) {
    let a = fpu_flush(a, fpscr);
    if let Some(n) = fpu_nan_scan(fpscr, &[a]) {
        return n;
    }
    let af = f32::from_bits(a);
    if af < 0.0 {
        return (fpu_dn(0x7FC0_0000, fpscr), FPSCR_IOC);
    }
    if af == 0.0 {
        return (a, 0); // sqrt(+-0) = +-0, exact
    }
    if fpu_rmode(fpscr) == 0 {
        let rb = af.sqrt().to_bits();
        fpu_final(fpscr, rb, (af as f64).sqrt())
    } else {
        // Directed: exact digit-recurrence sqrt (no f64 rounding anywhere).
        let (kept, sticky, exp, rs) = fpu_sqrt_exact(a);
        fpu_pack(kept, sticky, exp, rs, fpu_rmode(fpscr))
    }
}
/// Normalize a finite nonzero f32 to (sign, unbiased exp, 24-bit mantissa
/// with hidden 1 at bit 23). Subnormals are normalized (FZ flushing is the
/// caller's job); zeros/infs/NaNs must not reach here.
fn fpu_norm(w: u32) -> (u32, i32, u32) {
    let s = w >> 31;
    let e = ((w >> 23) & 0xFF) as i32;
    let f = w & 0x7FFF_FF;
    if e == 0 {
        // Subnormal f x 2^-149, top bit q = 22-sh: exp q-149, mantissa
        // normalized to bit 23 (same pattern as f16_to_f32_bits, tested).
        let sh = f.leading_zeros() - 9; // 23-bit frac in u32
        (s, -127 - sh as i32, ((f << (sh + 1)) & 0x7FFF_FF) | 0x8000_00)
    } else {
        (s, e - 127, f | 0x8000_00)
    }
}
/// Fused acc +/- (a*b): SINGLE rounding (VFPv4 VFMA/VFMS/VFNMA/VFNMS),
/// exact via u128 integer arithmetic — never f64 (which can double-round
/// near f32 rounding boundaries). Negation folded into operand signs up
/// front (exact), so zero-sign rules and directed rounding see final signs.
fn fpu_fma(fpscr: u32, acc: u32, a: u32, b: u32, sub: bool, neg: bool) -> (u32, u32) {
    let (acc, a) = if neg { (acc ^ 0x8000_0000, a ^ 0x8000_0000) } else { (acc, a) };
    let acc = fpu_flush(acc, fpscr);
    let a = fpu_flush(a, fpscr);
    let b = fpu_flush(b, fpscr);
    if let Some(n) = fpu_nan_scan(fpscr, &[acc, a, b]) {
        return n;
    }
    let rmode = fpu_rmode(fpscr);
    // 0 * inf (either order) is invalid even fused.
    if (a == 0 && f32_inf(b)) || (f32_inf(a) && b == 0) {
        return (fpu_dn(0x7FC0_0000, fpscr), FPSCR_IOC);
    }
    // Exact-zero-product path (no inf involved): acc +/- 0 is exact.
    if a == 0 || b == 0 {
        let ps = (a >> 31) ^ (b >> 31) ^ (sub as u32); // signed term sign
        if acc == 0 {
            // Exact-zero add on effective signs (negation already folded).
            let sa = acc >> 31;
            let zs = match rmode {
                2 => 1,       // toward -inf: -0
                0 => sa & ps, // RNE: -0 only if both negative
                _ => 0,       // toward +inf / zero: +0
            };
            return (zs << 31, 0);
        }
        // acc +/- 0: exact, sign of acc, no flags.
        return (acc, 0);
    }
    // Infinity propagation (no zeros reach here).
    let a_inf = f32_inf(a);
    let b_inf = f32_inf(b);
    let acc_inf = f32_inf(acc);
    if a_inf || b_inf {
        let ps = (a >> 31) ^ (b >> 31) ^ (sub as u32);
        if acc_inf {
            if (acc >> 31) != ps {
                return (fpu_dn(0x7FC0_0000, fpscr), FPSCR_IOC);
            }
            return (acc & 0x8000_0000 | 0x7F80_0000, 0);
        }
        return (ps << 31 | 0x7F80_0000, 0);
    }
    if acc_inf {
        return (acc, 0);
    }
    if acc == 0 {
        // Fused with a zero addend is exactly the correctly-rounded
        // product (single rounding) — and keeps fpu_norm away from zero.
        return fpu_mul(fpscr, a, b, sub);
    }
    // All finite nonzero: exact integer accumulation.
    let (sa, ea, ma) = fpu_norm(acc);
    let (s1, e1, m1) = fpu_norm(a);
    let (s2, e2, m2) = fpu_norm(b);
    let sb = s1 ^ s2 ^ (sub as u32); // effective product sign
    let p_exp = e1 + e2;
    let p_mant = m1 as u128 * m2 as u128; // <= 2^48
    // Align to the larger exponent, sticky-shifting the smaller. Scales:
    // p_mant is 48-bit (value x 2^(p_exp-46)); the addend is lifted to the
    // same 46-scale via <<23 (value ma x 2^(ea-23) = (ma<<23) x 2^(ea-46)).
    let shr_sticky = |v: u128, sh: i32| -> (u128, bool) {
        if sh <= 0 {
            (v, false)
        } else if sh >= 128 {
            (0, v != 0)
        } else {
            (v >> sh, (v & ((1u128 << sh) - 1)) != 0)
        }
    };
    let (pm, cm, base_exp, sticky0) = if p_exp >= ea {
        let (c, st) = shr_sticky((ma as u128) << 23, p_exp - ea);
        (p_mant, c, p_exp, st)
    } else {
        let (p, st) = shr_sticky(p_mant, ea - p_exp);
        (p, (ma as u128) << 23, ea, st)
    };
    // Add/sub magnitudes (A=acc/cm, B=term/pm, same scale now).
    let (mag, rs) = if sa == sb {
        (pm + cm, sa)
    } else if cm >= pm {
        (cm - pm, sa)
    } else {
        (pm - cm, sb)
    };
    if mag == 0 {
        // Exact cancellation: RNE sign rule on effective signs.
        let zs = match rmode {
            2 => 1,
            0 => sa & sb,
            _ => 0,
        };
        return (zs << 31, 0);
    }
    // Normalize to a 25-bit kept (bit 24 = hidden 1) + rest. kept's value
    // is kept x 2^(E'-46) with kept in [2^24, 2^25), i.e. unbiased exp E'-22.
    let l = 128 - mag.leading_zeros() as i32; // bit length, >= 1
    let (kept, rest, exp) = if l > 25 {
        let drop = (l - 25) as u32;
        (mag >> drop, mag & ((1u128 << drop) - 1), base_exp + drop as i32 - 22)
    } else {
        (mag << (25 - l) as u32, 0, base_exp - (25 - l) - 22)
    };
    let sticky_base = sticky0 || rest != 0;
    fpu_pack(kept, sticky_base, exp, rs, rmode)
}
/// Round a normalized 25-bit mantissa (bit 24 set) + below-sticky to f32.
///
/// Shared tail for exact single-rounding paths (fused MLA, directed
/// divide/sqrt): `kept` holds 25 significant bits with value
/// kept x 2^(exp-24) (unbiased exp), `sticky` is OR of everything below
/// kept's bit 0. Handles overflow (inf + OFC|IXC), normals (24-bit round
/// + IXC on inexact) and subnormals (via fpu_fma_subnormal).
fn fpu_pack(kept: u128, sticky: bool, exp: i32, rs: u32, rmode: u32) -> (u32, u32) {
    if exp > 127 {
        return fpu_overflow(rs, rmode);
    }
    if exp >= -126 {
        // Round 25 -> 24 bits (guard = bit 0, sticky below).
        let lsb = ((kept & 2) >> 1) as u32;
        let guard = (kept & 1) as u32;
        let up = fpu_round_up((guard << 1) | (sticky as u32), 2, lsb, rmode, rs != 0);
        let mut k = ((kept >> 1) as u32) + if up { 1 } else { 0 };
        let mut e = exp;
        if k == 0x100_0000 {
            k = 0x8000_00;
            e += 1;
        }
        if e > 127 {
            return fpu_overflow(rs, rmode);
        }
        let fl = if guard != 0 || sticky { FPSCR_IXC } else { 0 };
        return (rs << 31 | ((e + 127) as u32) << 23 | (k & 0x7FFF_FF), fl);
    }
    // Subnormal: round kept25 to multiples of 2^-149 (sh = -125-exp >= 2).
    let sh = -125 - exp;
    if sh >= 128 {
        return (rs << 31, FPSCR_UFC | FPSCR_IXC); // nonzero inputs -> tiny
    }
    fpu_fma_subnormal(kept, sticky, rs, rmode, sh as u32)
}
/// Overflow result per RMode: infinities round outward; directed modes
/// clamp to finite max on the bounded side (toward +inf of negative
/// overflow is -max, etc.). OFC|IXC always accompany (overflow is inexact).
fn fpu_overflow(rs: u32, rmode: u32) -> (u32, u32) {
    let inf = rs << 31 | 0x7F80_0000;
    let max = rs << 31 | 0x7F7F_FFFF;
    let r = match rmode {
        0 => inf,
        1 => {
            if rs == 0 {
                inf
            } else {
                max
            }
        }
        2 => {
            if rs == 0 {
                max
            } else {
                inf
            }
        }
        _ => max,
    };
    (r, FPSCR_OFC | FPSCR_IXC)
}
/// Round a normalized 25-bit fused-mantissa (bit 24 set) + below-sticky to
/// an f32 subnormal/zero: units of 2^-149, sh = -125-exp >= 1.
fn fpu_fma_subnormal(kept: u128, sticky_below: bool, rs: u32, rmode: u32, sh: u32) -> (u32, u32) {
    let q = (kept >> sh) as u32;
    let rem = kept & ((1u128 << sh) - 1);
    let guard = ((rem >> (sh - 1)) & 1) as u32;
    let sticky = sticky_below || (rem & ((1u128 << (sh - 1)) - 1)) != 0;
    let up = fpu_round_up((guard << 1) | (sticky as u32), 2, q & 1, rmode, rs != 0);
    let k = q + if up { 1 } else { 0 };
    if k >= 0x80_0000 {
        // Rounded up into the smallest normal.
        return (rs << 31 | 0x0080_0000, FPSCR_UFC | FPSCR_IXC);
    }
    let fl = if guard != 0 || sticky { FPSCR_UFC | FPSCR_IXC } else { 0 };
    (rs << 31 | k, fl)
}
fn fpu_round_int(v: f64, signed: bool, rmode: u32) -> (u32, bool) {
    if v.is_nan() {
        return (0, true);
    }
    let r = match rmode {
        0 => v.round_ties_even(),
        1 => v.ceil(),
        2 => v.floor(),
        4 => v.round(), // ties away from zero (VCVTN forced mode)
        _ => v.trunc(),
    };
    if signed {
        if r < -2147483648.0 || r >= 2147483648.0 {
            return (0, true);
        }
        (r as i64 as u32, false)
    } else {
        if r < 0.0 || r >= 4294967296.0 {
            return (0, true);
        }
        (r as u64 as u32, false)
    }
}
/// Integer square root (floor) for u128 via Newton iteration from a
/// power-of-two overestimate. Used by exact directed sqrt.
fn isqrt_u128(n: u128) -> u128 {
    if n == 0 {
        return 0;
    }
    let mut x = 1u128 << ((128 - n.leading_zeros() + 1) / 2);
    loop {
        let y = (x + n / x) >> 1;
        if y >= x {
            return x;
        }
        x = y;
    }
}
/// Exact directed division core: finite nonzero a/b (already flushed) into
/// the shared pack form — (kept25 with bit 24 set, below-sticky, unbiased
/// exp for kept x 2^(exp-24)). Long division to 27 quotient bits makes the
/// rounding decision exact (no f64 anywhere).
fn fpu_div_exact(a: u32, b: u32) -> (u128, bool, i32, u32) {
    let (sa, ea, ma) = fpu_norm(a);
    let (sb, eb, mb) = fpu_norm(b);
    let rs = sa ^ sb;
    // Q = (ma<<26)/mb lies in (2^25, 2^27); value = Q x 2^(ea-eb-26).
    // (ma/mb in (0.5, 2): ma >= 2^23 > mb/2 and ma < 2*mb always hold.)
    let num = (ma as u128) << 26;
    let q = num / mb as u128;
    let r = num % mb as u128;
    // Normalize to 25 bits (see fpu_pack contract).
    let (kept, rest, exp) = if q >= (1u128 << 26) {
        (q >> 2, q & 3, ea - eb)
    } else {
        (q >> 1, q & 1, ea - eb - 1)
    };
    (kept, rest != 0 || r != 0, exp, rs)
}
/// Exact directed square-root core: finite positive nonzero w (already
/// flushed; caller handles zero/sign/NaN) into the shared pack form.
/// Digit-recurrence via integer sqrt makes rounding exact.
fn fpu_sqrt_exact(w: u32) -> (u128, bool, i32, u32) {
    let (s, e, m) = fpu_norm(w); // value = m x 2^(e-23), m 24-bit
    // Even-ize the exponent so F is integral: value = M x 2^(2F) with
    // M in [2^23, 2^25). (Only even numerators are halved — Rust `/`
    // truncates, so the parity branch matters, not just the value.)
    let (mm, f) = if (e - 23) & 1 != 0 {
        ((m as u128) << 1, (e - 24) / 2)
    } else {
        (m as u128, (e - 23) / 2)
    };
    // S = floor(sqrt(M) x 2^26) lies in [2^37, 2^39).
    let big = mm << 52; // < 2^77, no overflow
    let sq = isqrt_u128(big);
    // kept25 needs bit 24 set: shift 14 if S >= 2^38 else 13.
    let (kept, sh) = if sq >= (1u128 << 38) { (sq >> 14, 14u32) } else { (sq >> 13, 13u32) };
    let rem = sq & ((1u128 << sh) - 1);
    let sticky = rem != 0 || sq * sq != big;
    // result = kept x 2^(F+sh-26) = kept x 2^(exp-24).
    (kept, sticky, f + sh as i32 - 2, s)
}
/// Round an exact f64 to f32 per RMode (int->float and fixed->float need
/// this; plain `as` is RNE-only). Returns (bits, inexact).
fn fpu_round_f32(v: f64, rmode: u32) -> (u32, bool) {
    let r = v as f32; // RNE
    if rmode == 0 || (r as f64) == v {
        return (r.to_bits(), (r as f64) != v);
    }
    let adj = match rmode {
        1 => (r as f64) < v,
        2 => (r as f64) > v,
        _ => {
            if v > 0.0 {
                (r as f64) > v
            } else {
                (r as f64) < v
            }
        }
    };
    if !adj {
        return (r.to_bits(), true);
    }
    let r2 = match rmode {
        1 => r.next_up(),
        2 => r.next_down(),
        _ => {
            if v > 0.0 {
                r.next_down()
            } else {
                r.next_up()
            }
        }
    };
    (r2.to_bits(), true)
}
/// f16 (bits) -> f32 (bits), exact widening (NaN payload preserved).
fn f16_to_f32_bits(h: u16) -> u32 {
    let s = ((h >> 15) & 1) as u32;
    let e = ((h >> 10) & 0x1F) as u32;
    let f = (h & 0x3FF) as u32;
    match e {
        31 => {
            if f == 0 {
                (s << 31) | 0x7F800000
            } else {
                // QNaN passes; SNaN (bit9 clear) is quieted (caller sets IOC).
                (s << 31) | 0x7F800000 | (f << 13) | if f & 0x200 == 0 { 0x0040_0000 } else { 0 }
            }
        }
        0 => {
            if f == 0 {
                s << 31
            } else {
                // Normalize the subnormal: f = 0x200>>sh-style value f x 2^-24
                // with top bit p = 9-sh -> 1.xxx x 2^(p-24), exp 103+p.
                let sh = f.leading_zeros() - 22; // 10-bit frac in u32
                let e32 = 112 - sh as i32;
                let m32 = (f << (sh + 1)) & 0x3FF;
                (s << 31) | ((e32 as u32) << 23) | (m32 << 13)
            }
        }
        _ => (s << 31) | ((e + 112) << 23) | (f << 13),
    }
}
/// Round-to-nearest-or-directed helper over dropped bits.
/// `kept` = value after shifting out `drop` bits, `rest` = dropped bits,
/// `lsb` = kept bit 0. Returns whether to round up (magnitude).
fn fpu_round_up(rest: u32, drop: u32, lsb: u32, rmode: u32, neg: bool) -> bool {
    if rest == 0 {
        return false;
    }
    match rmode {
        0 => {
            let guard = (rest >> (drop - 1)) & 1;
            let sticky = rest & ((1 << (drop - 1)) - 1);
            guard == 1 && (sticky != 0 || lsb == 1)
        }
        1 => !neg,
        2 => neg,
        _ => false,
    }
}
/// f32 (bits) -> f16 (bits) per RMode. Returns (half, flags).
fn f32_to_f16_bits(w: u32, rmode: u32) -> (u16, u32) {
    let s = w >> 31;
    let neg = s != 0;
    let e = ((w >> 23) & 0xFF) as i32;
    let f = w & 0x7FFF_FF;
    if e == 0xFF {
        if f == 0 {
            return ((s << 15 | 0x7C00) as u16, 0); // inf exact, no flag
        }
        let mut h = 0x7E00 | ((f >> 13) as u16 & 0x3FF);
        if f & 0x0040_0000 == 0 {
            h |= 0x0200; // quiet an SNaN (caller sets IOC)
        }
        if h & 0x3FF == 0 {
            h |= 1; // payload must stay nonzero (still NaN)
        }
        return ((s << 15) as u16 | h, 0);
    }
    // Normalized (exp, 24-bit mantissa with hidden 1).
    let (exp, mant): (i32, u32) = if e == 0 {
        if f == 0 {
            return ((s << 15) as u16, 0);
        }
        // f32 subnormal f x 2^-149, top bit q = 22-sh -> exp q-149.
        let sh = f.leading_zeros() - 9; // 23-bit frac in u32
        (-127 - sh as i32, ((f << sh) & 0x7FFF_FF) | 0x8000_00)
    } else {
        (e - 127, f | 0x8000_00)
    };
    let h_exp = exp + 15;
    if h_exp >= 31 {
        return ((s << 15 | 0x7C00) as u16, FPSCR_OFC | FPSCR_IXC);
    }
    if h_exp <= 0 {
        // Subnormal (or zero): total dropped bits = 14 - h_exp.
        let drop = (14 - h_exp) as u32;
        if drop >= 32 {
            return ((s << 15) as u16, FPSCR_UFC | FPSCR_IXC);
        }
        let kept = mant >> drop;
        let rest = mant & ((1 << drop) - 1);
        let up = fpu_round_up(rest, drop, kept & 1, rmode, neg);
        let k = kept + if up { 1 } else { 0 };
        if k >= 0x400 {
            // Rounded up into the smallest normal.
            return ((s << 15 | 0x0400) as u16, FPSCR_UFC | FPSCR_IXC);
        }
        let fl = if rest != 0 { FPSCR_UFC | FPSCR_IXC } else { 0 };
        return ((s << 15 | k) as u16, fl);
    }
    // Normal: drop 13 bits (23 -> 10).
    let kept = mant >> 13;
    let rest = mant & 0x1FFF;
    let up = fpu_round_up(rest, 13, kept & 1, rmode, neg);
    let k = kept + if up { 1 } else { 0 };
    if k >= 0x800 {
        // Mantissa overflow carries into the exponent.
        if h_exp + 1 >= 31 {
            return ((s << 15 | 0x7C00) as u16, FPSCR_OFC | FPSCR_IXC);
        }
        return ((s << 15 | (((h_exp + 1) as u32) << 10)) as u16, if rest != 0 { FPSCR_IXC } else { 0 });
    }
    ((s << 15 | ((h_exp as u32) << 10) | (k & 0x3FF)) as u16, if rest != 0 { FPSCR_IXC } else { 0 })
}
// ---- VFP double-precision (fpv5, sz=1) exact integer cores ----
// NO f64 arithmetic anywhere below (the SP double-rounding ban,
 // generalized): every DP result is an exact integer significand plus a
// positive sticky (< 1 ulp at the significand's scale) rounded ONCE by
// `pack_exact` to the target precision. Invariant for pack inputs with
// sticky=true: the significand's bit length exceeds the target precision
// (all callers keep a >=55-bit window below the leading bit when they
// truncate), so guard/sticky comparisons against the half-way point are
// exact (rest is an integer count of significand ulps; sticky adds <1).
struct FmtP {
    p: u32,      // significand bits incl. hidden
    emin: i32,   // min normal exponent (unbiased)
    emax: i32,   // max normal exponent
    ebits: u32,  // exponent field width
}
const FMT_DP: FmtP = FmtP { p: 53, emin: -1022, emax: 1023, ebits: 11 };
const FMT_SP: FmtP = FmtP { p: 24, emin: -126, emax: 127, ebits: 8 };

#[inline]
fn dp_round_up(frac_pos: bool, gt_half: bool, eq_half: bool, lsb: u32, rmode: u32, neg: bool) -> bool {
    if !frac_pos {
        return false;
    }
    match rmode {
        0 => gt_half || (eq_half && lsb == 1),
        1 => !neg,
        2 => neg,
        4 => gt_half || eq_half, // ties away (magnitude up; sign outside)
        _ => false,
    }
}
fn pack_overflow(sign: u32, rmode: u32, fmt: &FmtP) -> (u64, u32) {
    let inf_exp = ((1u64 << fmt.ebits) - 1) << (fmt.p - 1);
    let inf = (sign as u64) << 63 | inf_exp;
    let maxf = (sign as u64) << 63 | (inf_exp - (1u64 << (fmt.p - 1))) | ((1u64 << (fmt.p - 1)) - 1);
    let r = match rmode {
        0 => inf,
        1 => if sign == 0 { inf } else { maxf },
        2 => if sign == 0 { maxf } else { inf },
        _ => maxf,
    };
    (r, FPSCR_OFC | FPSCR_IXC)
}
/// Round exact value `mag x 2^scale (+ delta, 0<=delta<2^scale iff
/// sticky)` to `fmt`. Returns (bits-in-u64 (low 32 for SP fmt), flags).
/// Handles normals, subnormals (UFC|IXC when inexact), overflow
/// (per-RMode clamp via pack_overflow) and carries into the next binade.
fn pack_exact(sign: u32, mag: u128, scale: i32, sticky: bool, rmode: u32, fmt: &FmtP) -> (u64, u32) {
    let sbit = (sign as u64) << 63;
    if mag == 0 {
        // Zero (sticky-only callers are excluded by construction: a true
        // tiny nonzero is carried by a nonzero significand instead).
        return (sbit, if sticky { FPSCR_UFC | FPSCR_IXC } else { 0 });
    }
    let p = fmt.p as i32;
    let bias = (1i32 << (fmt.ebits - 1)) - 1;
    let l = 128 - mag.leading_zeros() as i32;
    let e = scale + l - 1; // floor(log2(value)) ignoring delta (<1ulp)
    if e > fmt.emax {
        return pack_overflow(sign, rmode, fmt);
    }
    if e >= fmt.emin {
        // Normal: round l-bit significand to p bits.
        let drop = l - p;
        let (kept, frac_pos, gt, eq) = if drop > 0 {
            let d = drop as u32;
            let kept = mag >> d;
            let rest = mag & ((1u128 << d) - 1);
            let half = 1u128 << (d - 1);
            (
                kept,
                rest != 0 || sticky,
                rest > half || (rest == half && sticky),
                rest == half && !sticky,
            )
        } else {
            // Exact significand widening (sticky unreachable here by the
            // caller invariant above; kept exact for sticky=false).
            (mag << (-drop) as u32, sticky, false, false)
        };
        let up = dp_round_up(frac_pos, gt, eq, (kept & 1) as u32, rmode, sign != 0);
        let mut k: u128 = kept + up as u128;
        let mut ee = e;
        if k == (1u128 << fmt.p) {
            k >>= 1;
            ee += 1;
        }
        if ee > fmt.emax {
            return pack_overflow(sign, rmode, fmt);
        }
        let bits = sbit
            | (((ee + bias) as u64) << (fmt.p - 1))
            | ((k as u64) & ((1u64 << (fmt.p - 1)) - 1));
        return (bits, if frac_pos { FPSCR_IXC } else { 0 });
    }
    // Subnormal (or zero): units of 2^(emin-(p-1)).
    let ulp_exp = fmt.emin - (p - 1);
    let uexp = scale - ulp_exp; // value_units = mag x 2^uexp
    let (q0, frac_pos, gt, eq): (u128, bool, bool, bool) = if uexp >= 0 {
        // Exact (uexp<128 bounded by e<emin => units < 2^(p-1)).
        (mag << uexp as u32, false, false, false)
    } else {
        let drop = (-uexp) as u32;
        if drop >= 128 {
            (0, true, false, false)
        } else {
            let q = mag >> drop;
            let rest = mag & ((1u128 << drop) - 1);
            let half = 1u128 << (drop - 1);
            (q, rest != 0 || sticky, rest > half || (rest == half && sticky), rest == half && !sticky)
        }
    };
    let up = dp_round_up(frac_pos, gt, eq, (q0 & 1) as u32, rmode, sign != 0);
    let k = q0 + up as u128;
    let fl = if frac_pos { FPSCR_UFC | FPSCR_IXC } else { 0 };
    if k >= (1u128 << (fmt.p - 1)) {
        // Rounded up into the smallest normal.
        return (sbit | (1u64 << (fmt.p - 1)), fl);
    }
    (sbit | k as u64, fl)
}
#[inline]
fn dp_subn(w: u64) -> bool {
    (w >> 52) & 0x7FF == 0 && w & 0x000F_FFFF_FFFF_FFFF != 0
}
#[inline]
fn dp_nan(w: u64) -> bool {
    (w >> 52) & 0x7FF == 0x7FF && w & 0x000F_FFFF_FFFF_FFFF != 0
}
#[inline]
fn dp_snan(w: u64) -> bool {
    dp_nan(w) && (w >> 51) & 1 == 0
}
#[inline]
fn dp_inf(w: u64) -> bool {
    w & 0x7FFF_FFFF_FFFF_FFFF == 0x7FF0_0000_0000_0000
}
#[inline]
fn dp_flush(w: u64, fpscr: u32) -> u64 {
    if fpscr & (1 << 24) != 0 && dp_subn(w) {
        w & 0x8000_0000_0000_0000
    } else {
        w
    }
}
#[inline]
fn dp_dn(w: u64, fpscr: u32) -> u64 {
    if fpscr & (1 << 25) != 0 && dp_nan(w) {
        0x7FF8_0000_0000_0000
    } else {
        w
    }
}
fn dp_nan_scan(fpscr: u32, ops: &[u64]) -> Option<(u64, u32)> {
    let mut qnan: Option<u64> = None;
    for &o in ops {
        if dp_snan(o) {
            let r = if fpscr & (1 << 25) != 0 { 0x7FF8_0000_0000_0000 } else { o | (1u64 << 51) };
            return Some((r, FPSCR_IOC));
        }
        if qnan.is_none() && dp_nan(o) {
            qnan = Some(o);
        }
    }
    qnan.map(|q| (dp_dn(q, fpscr), 0))
}
/// Normalize finite nonzero DP to (sign, unbiased exp, 53-bit mantissa
/// with hidden bit at 52): value = m x 2^(e-52).
fn dp_norm(w: u64) -> (u32, i32, u64) {
    let s = (w >> 63) as u32;
    let ef = ((w >> 52) & 0x7FF) as i32;
    let f = w & 0x000F_FFFF_FFFF_FFFF;
    if ef == 0 {
        let sh = (52 - (63 - f.leading_zeros())) as i32;
        (s, -1022 - sh, f << sh)
    } else {
        (s, ef - 1023, f | (1u64 << 52))
    }
}
#[inline]
fn shr_sticky128(v: u128, sh: i32) -> (u128, bool) {
    if sh <= 0 {
        (v, false)
    } else if sh >= 128 {
        (0, v != 0)
    } else {
        (v >> sh, (v & ((1u128 << sh) - 1)) != 0)
    }
}
#[inline]
fn dp_zero_result(sa: u32, sb_eff: u32, rmode: u32) -> u32 {
    match rmode {
        2 => 1,
        0 => sa & sb_eff,
        _ => 0,
    }
}
/// DP add/sub (sub flips b's effective sign). Exact: 64-bit window below
/// the larger operand (117-bit significand in u128) + positive sticky.
fn dp_addsub(fpscr: u32, a0: u64, b0: u64, sub: bool) -> (u64, u32) {
    let a = dp_flush(a0, fpscr);
    let b = dp_flush(b0, fpscr);
    if let Some(n) = dp_nan_scan(fpscr, &[a, b]) {
        return n;
    }
    let rmode = fpu_rmode(fpscr);
    let sa = (a >> 63) as u32;
    let sb_eff = ((b >> 63) as u32) ^ (sub as u32);
    let beff = if sub { b ^ (1u64 << 63) } else { b };
    if dp_inf(a) || dp_inf(beff) {
        if dp_inf(a) && dp_inf(beff) && sa != sb_eff {
            return (dp_dn(0x7FF8_0000_0000_0000, fpscr), FPSCR_IOC);
        }
        let s = if dp_inf(a) { sa } else { sb_eff };
        return ((s as u64) << 63 | 0x7FF0_0000_0000_0000, 0);
    }
    let az = a & 0x7FFF_FFFF_FFFF_FFFF == 0;
    let bz = beff & 0x7FFF_FFFF_FFFF_FFFF == 0;
    if az && bz {
        return ((dp_zero_result(sa, sb_eff, rmode) as u64) << 63, 0);
    }
    if az {
        return (beff, 0);
    }
    if bz {
        return (a, 0);
    }
    let (gsa, ea, ma) = dp_norm(a);
    let (gsb, eb, mb) = dp_norm(beff);
    let _ = (gsa, gsb);
    // Dominant operand first (same-sign sums are order-free).
    let (big_e, big_m, big_s, small_e, small_m, small_s) = if ea > eb || (ea == eb && ma >= mb) {
        (ea, ma, sa, eb, mb, sb_eff)
    } else {
        (eb, mb, sb_eff, ea, ma, sa)
    };
    let scale = big_e - 52 - 64;
    let big_wide = (big_m as u128) << 64;
    let (small_trunc, small_sticky) = shr_sticky128((small_m as u128) << 64, big_e - small_e);
    if sa == sb_eff {
        pack_exact(sa, big_wide + small_trunc, scale, small_sticky, rmode, &FMT_DP)
    } else {
        let mag_trunc = big_wide - small_trunc;
        if mag_trunc == 0 {
            // Exact cancellation (sticky cannot occur here: equal
            // magnitudes imply a small exponent gap, hence no truncation).
            return ((dp_zero_result(sa, sb_eff, rmode) as u64) << 63, 0);
        }
        // True magnitude = mag_trunc - delta; floor form: (mag_trunc-1)
        // plus a positive sticky of (1 ulp - delta).
        let (mag, sticky) = if small_sticky { (mag_trunc - 1, true) } else { (mag_trunc, false) };
        pack_exact(big_s, mag, scale, sticky, rmode, &FMT_DP)
    }
}
/// DP multiply (neg flips a's sign up front — exact).
fn dp_mul(fpscr: u32, a0: u64, b0: u64, neg: bool) -> (u64, u32) {
    let a = dp_flush(a0, fpscr);
    let b = dp_flush(b0, fpscr);
    let a = if neg { a ^ (1u64 << 63) } else { a };
    if let Some(n) = dp_nan_scan(fpscr, &[a, b]) {
        return n;
    }
    let sa = (a >> 63) as u32;
    let sb = (b >> 63) as u32;
    let rs = sa ^ sb;
    let az = a & 0x7FFF_FFFF_FFFF_FFFF == 0;
    let bz = b & 0x7FFF_FFFF_FFFF_FFFF == 0;
    if dp_inf(a) || dp_inf(b) {
        if az || bz {
            return (dp_dn(0x7FF8_0000_0000_0000, fpscr), FPSCR_IOC);
        }
        return ((rs as u64) << 63 | 0x7FF0_0000_0000_0000, 0);
    }
    if az || bz {
        return ((rs as u64) << 63, 0);
    }
    let (_, ea, ma) = dp_norm(a);
    let (_, eb, mb) = dp_norm(b);
    let mag = ma as u128 * mb as u128;
    pack_exact(rs, mag, ea + eb - 104, false, fpu_rmode(fpscr), &FMT_DP)
}
/// DP divide: scaled long division to 60-61 quotient bits + remainder
/// sticky (exact for every rounding mode).
fn dp_div(fpscr: u32, a0: u64, b0: u64) -> (u64, u32) {
    let a = dp_flush(a0, fpscr);
    let b = dp_flush(b0, fpscr);
    if let Some(n) = dp_nan_scan(fpscr, &[a, b]) {
        return n;
    }
    let sa = (a >> 63) as u32;
    let sb = (b >> 63) as u32;
    let rs = sa ^ sb;
    let az = a & 0x7FFF_FFFF_FFFF_FFFF == 0;
    let bz = b & 0x7FFF_FFFF_FFFF_FFFF == 0;
    if bz {
        if az {
            return (dp_dn(0x7FF8_0000_0000_0000, fpscr), FPSCR_IOC);
        }
        return ((rs as u64) << 63 | 0x7FF0_0000_0000_0000, FPSCR_DZC);
    }
    if dp_inf(a) && dp_inf(b) {
        return (dp_dn(0x7FF8_0000_0000_0000, fpscr), FPSCR_IOC);
    }
    if dp_inf(a) {
        return ((rs as u64) << 63 | 0x7FF0_0000_0000_0000, 0);
    }
    if dp_inf(b) {
        let fl = if az { 0 } else { FPSCR_UFC | FPSCR_IXC };
        return ((rs as u64) << 63, fl);
    }
    if az {
        return ((rs as u64) << 63, 0);
    }
    let (_, ea, ma) = dp_norm(a);
    let (_, eb, mb) = dp_norm(b);
    let num = (ma as u128) << 60;
    let q = num / mb as u128;
    let sticky = num % mb as u128 != 0;
    pack_exact(rs, q, ea - eb - 60, sticky, fpu_rmode(fpscr), &FMT_DP)
}
/// DP square root: scaled integer sqrt (55 quotient bits) + exactness
/// sticky (S*S != scaled), single rounding for every RMode.
fn dp_sqrt(fpscr: u32, a0: u64) -> (u64, u32) {
    let a = dp_flush(a0, fpscr);
    if let Some(n) = dp_nan_scan(fpscr, &[a]) {
        return n;
    }
    let s = (a >> 63) as u32;
    let az = a & 0x7FFF_FFFF_FFFF_FFFF == 0;
    if s == 1 && !az {
        return (dp_dn(0x7FF8_0000_0000_0000, fpscr), FPSCR_IOC);
    }
    if az {
        return (a, 0);
    }
    if dp_inf(a) {
        return (a, 0);
    }
    let (_, e, m) = dp_norm(a); // value = m x 2^(e-52)
    let (mm, f) = if (e - 52) & 1 != 0 {
        ((m as u128) << 1, (e - 53) / 2)
    } else {
        (m as u128, (e - 52) / 2)
    };
    let scaled = mm << 56; // < 2^110
    let sq = isqrt_u128(scaled); // floor(sqrt(mm) x 2^28), 55 bits
    let sticky = sq * sq != scaled;
    pack_exact(s, sq, f - 28, sticky, fpu_rmode(fpscr), &FMT_DP)
}
/// DP unfused accumulate: acc +/- (a*b) with separate roundings (never
/// fused); negation folded into operand signs up front (exact).
fn dp_mla(fpscr: u32, acc0: u64, a0: u64, b0: u64, sub: bool, neg: bool) -> (u64, u32) {
    let (acc, a) = if neg { (acc0 ^ (1u64 << 63), a0 ^ (1u64 << 63)) } else { (acc0, a0) };
    let (p, f1) = dp_mul(fpscr, a, b0, false);
    let (r, f2) = dp_addsub(fpscr, acc, p, sub);
    (dp_dn(r, fpscr), f1 | f2)
}
/// DP fused acc +/- (a*b): SINGLE rounding, exact u128 accumulation
/// (106-bit product + aligned addend, sticky-shifted smaller term in
/// floor form). Negation folded into signs up front.
fn dp_fma(fpscr: u32, acc0: u64, a0: u64, b0: u64, sub: bool, neg: bool) -> (u64, u32) {
    let (acc0, a0) = if neg { (acc0 ^ (1u64 << 63), a0 ^ (1u64 << 63)) } else { (acc0, a0) };
    let acc = dp_flush(acc0, fpscr);
    let a = dp_flush(a0, fpscr);
    let b = dp_flush(b0, fpscr);
    if let Some(n) = dp_nan_scan(fpscr, &[acc, a, b]) {
        return n;
    }
    let rmode = fpu_rmode(fpscr);
    let az = a & 0x7FFF_FFFF_FFFF_FFFF == 0;
    let bz = b & 0x7FFF_FFFF_FFFF_FFFF == 0;
    if (az && dp_inf(b)) || (dp_inf(a) && bz) {
        return (dp_dn(0x7FF8_0000_0000_0000, fpscr), FPSCR_IOC);
    }
    let sa = (acc >> 63) as u32;
    let ps = ((a >> 63) as u32) ^ ((b >> 63) as u32) ^ (sub as u32);
    if az || bz {
        if acc & 0x7FFF_FFFF_FFFF_FFFF == 0 {
            return ((dp_zero_result(sa, ps, rmode) as u64) << 63, 0);
        }
        return (acc, 0);
    }
    if dp_inf(a) || dp_inf(b) {
        if dp_inf(acc) {
            if sa != ps {
                return (dp_dn(0x7FF8_0000_0000_0000, fpscr), FPSCR_IOC);
            }
            return (acc, 0);
        }
        return ((ps as u64) << 63 | 0x7FF0_0000_0000_0000, 0);
    }
    if dp_inf(acc) {
        return (acc, 0);
    }
    if acc & 0x7FFF_FFFF_FFFF_FFFF == 0 {
        return dp_mul(fpscr, a, b, sub);
    }
    let (_, ea, ma) = dp_norm(acc);
    let (_, e1, m1) = dp_norm(a);
    let (_, e2, m2) = dp_norm(b);
    let sb = ps;
    let p_exp = e1 + e2;
    let pmant = m1 as u128 * m2 as u128; // value pmant x 2^(p_exp-104)
    // Common scale base_e-106: product lifted <<2, addend lifted <<54,
    // smaller term sticky-shifted to the common exponent.
    let (pm, cm, base_e, sticky0) = if p_exp >= ea {
        let (c, st) = shr_sticky128((ma as u128) << 54, p_exp - ea);
        (pmant << 2, c, p_exp, st)
    } else {
        let (p, st) = shr_sticky128(pmant << 2, ea - p_exp);
        (p, (ma as u128) << 54, ea, st)
    };
    let scale = base_e - 106;
    if sa == sb {
        pack_exact(sa, pm + cm, scale, sticky0, rmode, &FMT_DP)
    } else {
        let (mag_trunc, rs) = if cm >= pm { (cm - pm, sa) } else { (pm - cm, sb) };
        if mag_trunc == 0 {
            return ((dp_zero_result(sa, sb, rmode) as u64) << 63, 0);
        }
        let (mag, sticky) = if sticky0 { (mag_trunc - 1, true) } else { (mag_trunc, false) };
        pack_exact(rs, mag, scale, sticky, rmode, &FMT_DP)
    }
}
/// int32 -> DP (exact: |x| < 2^53; RMode cannot bite).
fn dp_from_int(iv: u32, signed: bool) -> u64 {
    let (sign, mag) = if signed && (iv as i32) < 0 {
        (1u32, (iv as i32).unsigned_abs() as u128)
    } else {
        (0u32, iv as u128)
    };
    pack_exact(sign, mag, 0, false, 0, &FMT_DP).0
}
/// DP -> int with `extra` extra fractional scale bits (fixed-point
/// to-fixed uses extra=N; plain vcvt uses 0). Exact integer rounding
/// per RMode; saturate + IOC on NaN/invalid/overflow (SP vcvt shape).
fn dp_to_int(w0: u64, fpscr: u32, signed: bool, extra: i32) -> (u32, u32) {
    dp_to_int_r(w0, fpscr, signed, extra, fpu_rmode(fpscr))
}
fn dp_to_int_r(w0: u64, fpscr: u32, signed: bool, extra: i32, rmode: u32) -> (u32, u32) {
    let w = dp_flush(w0, fpscr);
    if dp_nan(w) {
        return (0, FPSCR_IOC);
    }
    let s = (w >> 63) as u32;
    let sat_pos = if signed { 0x7FFF_FFFF } else { 0xFFFF_FFFF };
    let sat_neg = if signed { 0x8000_0000 } else { 0 };
    if dp_inf(w) {
        return (if s == 0 { sat_pos } else { sat_neg }, FPSCR_IOC);
    }
    if w & 0x7FFF_FFFF_FFFF_FFFF == 0 {
        return (0, 0);
    }
    let (_, e, m) = dp_norm(w); // value = m x 2^(e-52+extra)
    let shift = e - 52 + extra;
    let (q0, frac_pos, gt, eq, huge): (u128, bool, bool, bool, bool) = if shift >= 0 {
        if shift >= 128 {
            (0, false, false, false, true)
        } else {
            ((m as u128) << shift, false, false, false, false)
        }
    } else {
        let drop = (-shift) as u32;
        if drop >= 64 {
            (0, m != 0, false, false, false)
        } else {
            let q = (m >> drop) as u128;
            let rest = m & ((1u64 << drop) - 1);
            let half = 1u64 << (drop - 1);
            (q, rest != 0, rest > half, rest == half, false)
        }
    };
    let up = !huge && dp_round_up(frac_pos, gt, eq, (q0 & 1) as u32, rmode, s != 0);
    let mag = q0 + up as u128;
    if huge || (signed && s == 0 && mag > 0x7FFF_FFFF) || (signed && s == 1 && mag > 0x8000_0000) {
        return (if s == 0 { sat_pos } else { sat_neg }, FPSCR_IOC);
    }
    if !signed && s == 1 && mag > 0 {
        return (0, FPSCR_IOC);
    }
    if !signed && s == 0 && mag > 0xFFFF_FFFF {
        return (sat_pos, FPSCR_IOC);
    }
    let bits = if s == 1 {
        ((-(mag as i128)) as u32)
    } else {
        mag as u32
    };
    (bits, if frac_pos { FPSCR_IXC } else { 0 })
}
/// f32 -> DP widening (exact). Source flushed first (FZ); SNaN quieted
/// + IOC; DN canonicalizes NaNs.
fn f32_to_dp(w0: u32, fpscr: u32) -> (u64, u32) {
    let w = fpu_flush(w0, fpscr);
    if f32_nan(w) {
        let frac = (w & 0x007F_FFFF) as u64;
        let mut r = ((w >> 31) as u64) << 63 | 0x7FF0_0000_0000_0000 | (frac << 29);
        let mut fl = 0;
        if f32_snan(w) {
            r |= 1u64 << 51;
            fl = FPSCR_IOC;
        }
        return (dp_dn(r, fpscr), fl);
    }
    if f32_inf(w) {
        return (((w >> 31) as u64) << 63 | 0x7FF0_0000_0000_0000, 0);
    }
    if w & 0x7FFF_FFFF == 0 {
        return (((w >> 31) as u64) << 63, 0);
    }
    let (s, e, m) = fpu_norm(w);
    (pack_exact(s, m as u128, e - 23, false, 0, &FMT_DP).0, 0)
}
/// DP -> f32 narrowing (single exact rounding via the shared pack).
fn dp_to_f32(w0: u64, fpscr: u32) -> (u32, u32) {
    let w = dp_flush(w0, fpscr);
    if dp_nan(w) {
        let frac52 = w & 0x000F_FFFF_FFFF_FFFF;
        let mut frac24 = (frac52 >> 29) as u32;
        if frac24 == 0 {
            frac24 = 1; // payload must stay nonzero (still NaN)
        }
        let mut r = ((w >> 63) as u32) << 31 | 0x7F80_0000 | frac24;
        let mut fl = 0;
        if dp_snan(w) {
            r |= 0x0040_0000;
            fl = FPSCR_IOC;
        }
        return (fpu_dn(r, fpscr), fl);
    }
    if dp_inf(w) {
        return (((w >> 63) as u32) << 31 | 0x7F80_0000, 0);
    }
    if w & 0x7FFF_FFFF_FFFF_FFFF == 0 {
        return (((w >> 63) as u32) << 31, 0);
    }
    let (s, e, m) = dp_norm(w);
    let (bits, fl) = pack_exact(s, m as u128, e - 52, false, fpu_rmode(fpscr), &FMT_SP);
    // pack_exact puts the sign at bit 63 (DP layout); the SP result
    // must carry it at bit 31 (latent scalar vcvt.f32.f64 sign loss).
    ((bits & 0x7FFF_FFFF) as u32 | (s << 31), fl)
}
/// VFPExpandImm for 64-bit (GAS-pinned, docs/encodings/fpdp.s:
/// 0x70->1.0, 0x00->2.0, 0xE0->-0.5, 0x1B->6.75): exponent field is
/// ~b : b(by 8) : c : d with b=imm8[6], c=imm8[5], d=imm8[4].
#[inline]
fn vfp_expand_imm64(imm8: u32) -> u64 {
    let b = (imm8 >> 6) & 1;
    let exp: u64 = (((b ^ 1) << 10) | (b * 0x3FC) | (((imm8 >> 5) & 1) << 1) | ((imm8 >> 4) & 1)) as u64;
    (((imm8 >> 7) & 1) as u64) << 63 | exp << 52 | ((imm8 & 0xF) as u64) << 48
}
/// Register read with Thumb PC semantics: reads of R15 see `(pc+4)&!3`.
#[inline]
fn rr(c: &Cpu, n: usize, pc: u32) -> u32 {
    if n == 15 {
        (pc + 4) & !3
    } else {
        c.regs.r[n]
    }
}
#[inline]
fn adv(c: &mut Cpu, pc: u32, l: u32) {
    c.regs.r[15] = pc.wrapping_add(l) | 1;
}
fn fault(c: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory, pc: u32, op1: u16, op2: u16, l: u8) -> bool {
    // ARMv6-M strict: every synchronous decoder fault (undefined insn,
    // BKPT, SETEND, reserved hint, bad system register, ARM-state
    // branch) is a precise HardFault take at the faulting instruction —
    // r15 still holds pc|1 here (no `adv` yet on any fault path), so
    // take_exception stacks exactly pc. With delivery off raise_sync
    // keeps the loud-halt behavior, same as the SVC arm.
    if c.m0_strict {
        c.raise_sync(sys, mem, -13);
        return c.fault.is_none();
    }
    // Cortex-M3 strict: undefined instructions (and BKPT, sharing this
    // path) take the UsageFault ladder — vector 6 when SHCSR
    // USGFAULTENA is set, else HardFault escalation — instead of the
    // loud halt. r15 still holds pc|1 (no `adv` yet), so the take is
    // precise at the faulting instruction, like silicon. Undefined
    // encodings latch UFSR.UNDEFINSTR (CFSR bit 16) before the take
    // (rsemu v7m Trap::UNDEFINED status; silicon law) — BKPT-shaped
    // halfwords (BE00, len 2) keep their pre-existing no-latch path.
    if c.m3_strict {
        if !(l == 2 && (op1 & 0xFF00) == 0xBE00) {
            let cfsr = sys.p.read(sys, 0xE000ED28, 4);
            sys.p.write(sys, 0xE000ED28, 4, cfsr | (1 << 16));
        }
        c.raise_sync(sys, mem, Cpu::usage_target(sys));
        return c.fault.is_none();
    }
    // ARMv8-M: undefined encodings latch UFSR.UNDEFINSTR (CFSR bit 16)
    // and take the UsageFault ladder, like silicon (DDI 0553). Only
    // under the opt-in v8m mode; the v7-M loud halt is unchanged.
    if c.v8m {
        let cfsr = sys.p.read(sys, 0xE000ED28, 4);
        sys.p.write(sys, 0xE000ED28, 4, cfsr | (1 << 16));
        c.raise_sync(sys, mem, Cpu::usage_target(sys));
        return c.fault.is_none();
    }
    c.fault = Some(super::CpuFault { pc, op1, op2, len: l });
    false
}
/// ARMv8-M STKOF on an instruction SP write: latch UFSR.STKOF (CFSR
/// bit 20) and raise through the UsageFault ladder. SP keeps its old
/// value and nothing was written — callers check BEFORE any access
/// (rsemu check_sp_writeback shape). PC still points at the faulting
/// instruction (no `adv` yet), so the take is precise.
fn stkof_fault(c: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory) -> bool {
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    sys.p.write(sys, 0xE000ED28, 4, cfsr | (1 << 20));
    c.raise_sync(sys, mem, Cpu::usage_target(sys));
    c.fault.is_none()
}

/// ARMv8-M acquire/release alignment: mandatory whatever
/// CCR.UNALIGN_TRP says. Latch UFSR.UNALIGNED (CFSR bit 24) and raise;
/// the stacked PC is the faulting instruction (rsemu `check_alignment`
/// trap, S6 class 2: the old `adv` stacked pc+4 — one wide instruction
/// too far, and a returning handler then skipped the LDA entirely).
/// Callers check alignment before any register write and before `adv`,
/// so r15 still holds `pc|1` here and the take is precise. (The
/// div-by-zero trap above keeps its own precise-at-next convention —
/// a different architectural case with its own pins.)
/// Multi-access abort check (DDI 0403E.b B1.5.10 partial bind): true when
/// a deferred fault latched since `seq` (snapshot `system::fault_seq()`
/// before the element loop). Aborting arms stop after the faulting
/// element WITHOUT writing its destination, skip writeback, and return
/// with r15 still at the instruction — the loop-top raise then stacks
/// exactly that partial state (rsemu `correct_block_load` boundary).
#[inline]
fn fault_since(seq: u32) -> bool {
    crate::system::fault_seq() != seq
}

fn acqrel_align_fault(cpu: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory, pc: u32) -> bool {
    let _ = pc;
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    sys.p.write(sys, 0xE000ED28, 4, cfsr | (1 << 24));
    cpu.raise_sync(sys, mem, Cpu::usage_target(sys));
    cpu.fault.is_none()
}
/// CCR.DIV_0_TRP handling for SDIV/UDIV with a zero divisor: latch
/// DIVBYZERO (UFSR bit 9) and raise; trap clear returns 0 like silicon.
/// Returns true when the divide must not execute (caller returns the
/// fault state). PC is advanced first: the fault is precise at the next
/// instruction, matching the other synchronous raises.
fn div0_trap(cpu: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory, pc: u32) -> bool {
    if sys.p.read(sys, 0xE000ED14, 4) & (1 << 4) == 0 {
        return false;
    }
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    sys.p.write(sys, 0xE000ED28, 4, cfsr | (1 << 25));
    adv(cpu, pc, 4);
    cpu.raise_sync(sys, mem, Cpu::usage_target(sys));
    true
}
/// Holds the MPU unprivileged-override for exactly one access (LDRT/STRT
/// probe as-unprivileged even in handler mode). Drop clears it, so every
/// exit path — including the rt==15 faults/branches below — is covered.
struct UnprivAccess;
impl UnprivAccess {
    fn arm() -> Self {
        crate::system::set_mpu_force_unpriv(true);
        Self
    }
}
impl Drop for UnprivAccess {
    fn drop(&mut self) {
        crate::system::set_mpu_force_unpriv(false);
    }
}
/// PC-write kinds (DDI 0403 A2.3.1) for `branch_k`'s even-target arm:
/// `BR_NORMAL` = immediate branches (callers force `|1`; never even) and
/// the wide data-processing-to-PC arms (historic decoder-fault behavior);
/// `BR_BX` = BXWritePC forms (BX/BLX-reg, LDR pc, POP/LDM pc), where an
/// even target clears EPSR.T and the *fetch* faults INVSTATE;
/// `BR_ALU` = ALUWritePC (16-bit hi-reg ADD/MOV to PC), where an even
/// result just drops bit 0 and execution stays in Thumb state.
const BR_NORMAL: u8 = 0;
const BR_BX: u8 = 1;
const BR_ALU: u8 = 2;

/// INVSTATE: a BXWritePC branch to an even target asks for ARM state,
/// which Cortex-M does not have — the fetch at the target faults
/// (rsemu `bx_write_pc`/`execute_one`, MIT; DDI 0403 FetchInstr). The
/// stacked PC is the even target and the stacked xPSR carries T=0, so
/// PC/T are set before the raise (the entry stacks live xPSR verbatim).
/// INVSTATE is a *defined* architectural fault (UFSR bit 17, ARMv7-M
/// and ARMv8-M alike), so it takes the UsageFault ladder on every
/// profile instead of the decoder-gap loud halt; ARMv6-M strict has
/// no UsageFault vector, so it escalates straight to HardFault. With
/// delivery off `raise_sync` still loud-halts (polling firmware), with
/// the sticky latched. Under TrustZone an NS branch into Secure
/// non-NSC memory is INVEP (SecureFault) first (rsemu FetchInstr).
fn invstate_fault(c: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory, t: u32) -> bool {
    c.regs.r[15] = t & !1;
    c.regs.xpsr &= !0x0100_0000;
    if c.tz && c.v8m && !c.secure {
        if let Some(a) = sys.p.tz_attribution(t & !1) {
            if !a.ns {
                c.raise_secure(sys, mem, 1 << 0, None);
                return c.fault.is_none();
            }
        }
    }
    if c.m0_strict {
        c.raise_sync(sys, mem, -13);
        return c.fault.is_none();
    }
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    sys.p.write(sys, 0xE000ED28, 4, cfsr | (1 << 17));
    c.raise_sync(sys, mem, Cpu::usage_target(sys));
    c.fault.is_none()
}

/// Interworking branch. An EXC_RETURN value performs an exception return
/// through the stacked context instead. The mask ignores bit 4 (FType):
/// FP-extended returns (0xFFFFFFE9/0xFFFFFFED) must route here exactly like
/// F9/FD — masking with 0x0FFFFFF0 strands them (bx lr then "branches" to
/// wilderness with bit0 set). An even non-EXC_RETURN target is handled
/// per PC-write kind (see `BR_*`): BXWritePC forms fault INVSTATE
/// (defined architectural fault, not a decoder gap), ALUWritePC forms
/// stay in Thumb state, and everything else keeps the historic
/// decoder-fault arm.
fn branch(
    c: &mut Cpu,
    sys: &WasmSystem,
    mem: &mut FlatMemory,
    t: u32,
    pc: u32,
    op1: u16,
    op2: u16,
    l: u8,
) -> bool {
    branch_k(c, sys, mem, t, pc, op1, op2, l, BR_NORMAL)
}

#[allow(clippy::too_many_arguments)]
fn branch_k(
    c: &mut Cpu,
    sys: &WasmSystem,
    mem: &mut FlatMemory,
    t: u32,
    pc: u32,
    op1: u16,
    op2: u16,
    l: u8,
    kind: u8,
) -> bool {
    // S4: FNC_RETURN (0xFEFFFFFF, Thumb bit either way) routes to
    // function_return under the TrustZone tier — checked FIRST because
    // it also matches the EXC_RETURN mask below (rsemu FunctionReturn).
    if c.tz && c.v8m && (t | 1) == crate::cpu::FNC_RETURN {
        return c.function_return(sys, mem, pc);
    }
    // v8-M EXC_RETURNs (0xFFFFFFBx) fail the v7-M mask above; under
    // v8m any 0xFF-prefixed branch target routes to exception_return,
    // which validates it (illegal = INVPC). EXC_RETURN recognition is
    // a HANDLER-mode act only (rsemu `bx_write_pc`: `in_handler() &&
    // is_magic`; DDI 0403 B1.5.8): a Thread-mode branch to an
    // 0xFFFFFFxx value is an ordinary BXWritePC branch (odd fetches
    // there, even faults INVSTATE below). S6 §229 class C variant
    // (rand927 thread BX to even 0xFFB40000: ours INVPC vs rsemu
    // INVSTATE at fetch).
    if c.ipsr != 0
        && ((t & 0x0FFFFFE0) == 0x0FFFFFE0 || (c.v8m && t & 0xFF00_0000 == 0xFF00_0000))
    {
        return c.exception_return(sys, mem, t, pc);
    }
    if t & 1 == 0 {
        return match kind {
            BR_BX => invstate_fault(c, sys, mem, t),
            BR_ALU => {
                c.regs.r[15] = t & !1;
                true
            }
            _ => fault(c, sys, mem, pc, op1, op2, l),
        };
    }
    c.regs.r[15] = t;
    true
}

// ---- flags ----
#[inline]
fn nz(c: &mut Cpu, v: u32) {
    c.regs.xpsr = (c.regs.xpsr & !0xC0000000)
        | if v == 0 { 0x40000000 } else { 0 }
        | if v & 0x80000000 != 0 { 0x80000000 } else { 0 };
}
fn add_flags(c: &mut Cpu, a: u32, b: u32, ci: u32) -> u32 {
    let r = a.wrapping_add(b).wrapping_add(ci);
    let carry = (a as u64) + (b as u64) + (ci as u64) > 0xFFFF_FFFF;
    let over = ((a ^ r) & (b ^ r) & 0x80000000) != 0;
    c.regs.xpsr = (c.regs.xpsr & !0xF0000000)
        | if r == 0 { 0x40000000 } else { 0 }
        | if r & 0x80000000 != 0 { 0x80000000 } else { 0 }
        | if carry { 0x20000000 } else { 0 }
        | if over { 0x10000000 } else { 0 };
    r
}
fn sub_flags(c: &mut Cpu, a: u32, b: u32, ci: u32) -> u32 {
    // ci here is "carry in" (1 = no borrow). NOT carry = borrow.
    let r = a.wrapping_sub(b).wrapping_sub(1 - ci);
    let borrow = (a as u64) < (b as u64) + (1 - ci) as u64;
    let over = ((a ^ b) & (a ^ r) & 0x80000000) != 0;
    c.regs.xpsr = (c.regs.xpsr & !0xF0000000)
        | if r == 0 { 0x40000000 } else { 0 }
        | if r & 0x80000000 != 0 { 0x80000000 } else { 0 }
        | if !borrow { 0x20000000 } else { 0 }
        | if over { 0x10000000 } else { 0 };
    r
}
#[inline]
fn carry(c: &Cpu) -> u32 {
    (c.regs.xpsr >> 29) & 1
}
fn cond_ok(c: &Cpu, cc: u32) -> bool {
    let x = c.regs.xpsr;
    let n = x & 0x80000000 != 0;
    let z = x & 0x40000000 != 0;
    let cy = x & 0x20000000 != 0;
    let v = x & 0x10000000 != 0;
    match cc {
        0 => z,
        1 => !z,
        2 => cy,
        3 => !cy,
        4 => n,
        5 => !n,
        6 => v,
        7 => !v,
        8 => cy && !z,
        9 => !cy || z,
        10 => n == v,
        11 => n != v,
        12 => !z && n == v,
        13 => z || n != v,
        14 => true,
        _ => false,
    }
}
/// ITSTATE encoding into EPSR bits (rsemu `itstate`/`set_itstate`,
/// DDI 0403 A2.5.2): byte = firstcond:mask maps to xPSR[15:10] (high 6)
/// and xPSR[26:25] (low 2). Silicon carries ITSTATE ONLY here — entry
/// stacks it, return restores it — so guest-crafted frames (ChibiOS
/// epilogue xPSR=0x01000000) legitimately clear it. The executor fields
/// (cond/mask/n/idx) are the working form; sync keeps xPSR in step.
pub(crate) fn itstate_xpsr_bits(c: &Cpu) -> u32 {
    let remaining = c.it_n.saturating_sub(c.it_idx);
    if remaining == 0 {
        return 0;
    }
    // Condition of remaining slot s (1-based within the remaining block):
    // original slot j = idx+s, per the it_ok rule.
    let slot_cond = |s: u8| -> u8 {
        let j = c.it_idx + s;
        if j == 1 {
            c.it_cond
        } else {
            let b = (c.it_mask >> (5 - j)) & 1;
            if b == (c.it_cond & 1) { c.it_cond } else { c.it_cond ^ 1 }
        }
    };
    let first = slot_cond(1);
    // Terminator bit at position 4-remaining; free bits above it encode
    // the later slots' then/else choice against `first`.
    let mut maskp: u8 = 1 << (4 - remaining);
    for s in 2..=remaining {
        let bit = 5 - s; // mask' bit deciding slot s (slot2 -> bit3)
        // Slot cond = first iff mask'bit == first[0]; pick the bit so the
        // decoded slot condition matches the original slot's condition.
        let need = if slot_cond(s) == first { first & 1 } else { (first & 1) ^ 1 };
        if need == 1 {
            maskp |= 1 << bit;
        }
    }
    let byte = ((first as u32) << 4) | maskp as u32;
    ((byte >> 2) << 10) | ((byte & 3) << 25)
}

/// Mirror the executor IT fields into live xPSR ITSTATE bits.
pub(crate) fn sync_it_xpsr(c: &mut Cpu) {
    c.regs.xpsr = (c.regs.xpsr & !((0x3Fu32 << 10) | (3 << 25))) | itstate_xpsr_bits(c);
}

/// Decode ITSTATE from a stacked xPSR (exception return). Returns
/// (cond, mask, n); idx restarts at 0 (remaining slots are a fresh
/// block whose firstcond is the next slot's condition).
pub(crate) fn it_fields_from_xpsr(xpsr: u32) -> (u8, u8, u8) {
    let byte = (((xpsr >> 10) & 0x3F) << 2) | ((xpsr >> 25) & 3);
    let mask = (byte & 0xF) as u8;
    if byte == 0 || mask == 0 {
        return (0, 0, 0);
    }
    ((byte >> 4) as u8, mask, 4 - mask.trailing_zeros() as u8)
}

/// IT-block predication. Returns true when the current instruction executes.
/// Always consumes one IT slot. GAS-verified rule: slot j>=2 uses `cond`
/// iff mask bit (5-j) equals cond bit 0, else the inverse condition.
/// Slot 1 always uses `cond`. `n = 4 - trailing_zeros(mask)`.
fn it_ok(c: &mut Cpu, sys: &WasmSystem) -> bool {
    if c.it_n == 0 {
        return true;
    }
    c.it_idx += 1;
    let cc = if c.it_idx == 1 {
        c.it_cond
    } else {
        let b = (c.it_mask >> (5 - c.it_idx)) & 1;
        if b == (c.it_cond & 1) {
            c.it_cond
        } else {
            c.it_cond ^ 1
        }
    };
    let take = cond_ok(c, cc as u32);
    if c.it_idx >= c.it_n {
        c.it_n = 0;
        c.it_idx = 0;
    }
    sync_it_xpsr(c);
    if !take {
        // Predicated-skipped slot: zero guest cycles on silicon (DWT FOLD).
        sys.p.dwt_count_fold(sys);
    }
    take
}
/// ARM ARM ThumbExpandImm_C. Returns (value, carry_out).
fn expand_imm(imm12: u32, carry_in: u32) -> (u32, u32) {
    let imm8 = imm12 & 0xFF;
    if imm12 & 0xC00 == 0 {
        let v = match (imm12 >> 8) & 3 {
            0 => imm8,
            1 => (imm8 << 16) | imm8, // 0x00:imm8:0x00:imm8
            2 => (imm8 << 24) | (imm8 << 8), // imm8:0x00:imm8:0x00
            _ => imm8 | (imm8 << 8) | (imm8 << 16) | (imm8 << 24),
        };
        (v, carry_in)
    } else {
        let unrot = 0x80 | (imm12 & 0x7F); // '1' : imm12[6:0]
        let rot = (imm12 >> 7) & 0x1F;
        let v = ror32(unrot, rot);
        let co = if rot == 0 {
            carry_in
        } else {
            (unrot >> ((rot - 1) & 31)) & 1
        };
        (v, co)
    }
}
/// Shifted-register operand. Returns (result, carry_out).
/// Shifted-register operand. Returns (result, carry_out).
/// `reg` distinguishes Rs&0xFF amounts (0 = no shift, carry preserved) from
/// immediate #0 (LSR/ASR #0 = 32). Getting this wrong zeroes every
/// `(x >> (i*8))` with i==0 (DOOM printed patch id 0x120 not 0x123).
fn shift_op(v: u32, typ: u32, amt: u32, ci: u32, reg: bool) -> (u32, u32) {
    if reg && amt == 0 {
        return (v, ci);
    }
    match typ {
        0 => {
            // LSL
            if amt == 0 {
                (v, ci)
            } else if amt < 32 {
                (v.wrapping_shl(amt), (v >> (32 - amt)) & 1)
            } else if amt == 32 {
                (0, v & 1)
            } else {
                (0, 0)
            }
        }
        1 => {
            // LSR
            if amt == 0 || amt == 32 {
                (0, (v >> 31) & 1)
            } else if amt < 32 {
                (v >> amt, (v >> (amt - 1)) & 1)
            } else {
                (0, 0)
            }
        }
        2 => {
            // ASR
            if amt == 0 || amt >= 32 {
                let s = if v & 0x80000000 != 0 { 0xFFFF_FFFF } else { 0 };
                (s, (v >> 31) & 1)
            } else {
                (((v as i32) >> amt) as u32, (v >> (amt - 1)) & 1)
            }
        }
        _ => {
            // ROR / RRX
            if amt == 0 {
                ((ci << 31) | (v >> 1), v & 1)
            } else {
                let s = amt & 31;
                if s == 0 {
                    (v, (v >> 31) & 1)
                } else {
                    (ror32(v, s), (v >> (s - 1)) & 1)
                }
            }
        }
    }
}

/// Fused countdown-spin triple: [SUBS Rd,#imm8 @P] [B.cond -> P-2 @P+2]
/// (the NOP in the measured pairs sits at the loop top P-2 and executes
/// normally — the fuse covers SUBS+BNE only). Measured 74% of eth DHCP
/// dynamic (objdump-verified: `while(--r3){}` + nop padding: NOP@0xAA0,
/// SUBS@0xAA2, BNE->0xAA0@0xAA4; exit falls to normal code at P+4).
/// Fuses SUBS+BNE into one dispatch; taken lands on NOP@P-2, exit falls
/// to P+4, both executing normally — 3 dispatches become 2 per loop
/// iteration, and the fused members skip their bank syncs (r13
/// provably untouched — exact) and 2 of 3 delivery points (documented
/// ns-scale jitter; SysTick-scale timing unaffected).
///
/// Exactness case (each verified, bail to the normal path otherwise):
/// - it_n == 0 AND !it_pred at entry (SUBS flag write + B.cond read the
///   live flags; predicated forms preserve — never fuse those).
/// - TRACE_ON clear (tracing needs per-pc records).
/// - P..P+5 all mapped (fetch slow path can pend bus faults / touch the
///   model — the fused check must be side-effect free).
/// - op2 is B.cond targeting exactly P-2; mem[P+4] is NOP (the shape).
/// - MPU XN re-checked for P+2/P+4 when the MPU is on (loop-top owns P).
/// - Register-only members (SUBS Rd is r0-r7 by encoding, B/NOP touch
///   nothing): no MPU data path, no fault arm reachable — and r13 is
///   provably untouched, so the caller's per-instruction bank sync stays
///   exact when skipped. Interrupt delivery skips 2 points (documented
///   ns-scale jitter; SysTick-scale timing unaffected).
/// SUBS/B semantics are arm-for-arm with the exec16 arms (sub_flags,
/// cond_ok, same target math); the taken branch writes r15 directly,
/// which is exactly what branch() does for an odd non-EXC_RETURN target
/// (proven: target = P-2|1, mapped by the fetch-range check above).
/// Returns true when fused (pc advanced; caller adds done/cycles).
#[cfg(test)]
pub(crate) static FUSED_SPIN_FIRES: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

pub(crate) fn fused_spin(c: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory, pc: u32, op: u16) -> u32 {
    if op & 0xF800 != 0x3800 {
        return 0;
    }
    let p2 = pc.wrapping_add(2);
    let p4 = pc.wrapping_add(4);
    if !(mem.is_mapped(pc) && mem.is_mapped(p2) && mem.is_mapped(p4)) {
        return 0;
    }
    let o2 = mem.fetch16(p2);
    if o2 & 0xF000 != 0xD000 {
        return 0;
    }
    // NOTE: no check on mem[P+4] — the exit path falls through to
    // whatever is there and it executes normally (the measured loop
    // exits to an LDR, not a NOP; requiring NOP here fused nothing —
    // caught by objdump, not by review).
    let cc = (o2 >> 8) & 0xF;
    // Branch origin is the B.cond's own address (P+2) + 4 = P+6 — NOT P+4.
    // (The first cut used P+4, which selects imm=-6; real loops carry
    // imm=-8, so the shape NEVER matched and the fuse never fired —
    // caught by the memcpy fire-counter test, not by review or A/B.
    // The identical wrong-origin bug in fused_poll below is fixed too.)
    let target = pc.wrapping_add(6).wrapping_add(sx(((o2 & 0xFF) << 1) as u32, 9));
    if target != pc.wrapping_sub(2) {
        return 0;
    }
    if crate::system::is_mpu_enabled() {
        if sys.p.mpu_check(p2, 2, false, true).is_some()
            || sys.p.mpu_check(p4, 2, false, true).is_some()
        {
            return 0;
        }
    }
    // SUBS Rd,#imm8 (arm-for-arm with the 0x3800 exec16 arm; Rd < 8 by
    // encoding so rr()'s PC semantics never apply — direct read exact).
    let rd = ((op >> 8) & 7) as usize;
    let a = c.regs.r[rd];
    let imm = (op & 0xFF) as u32;
    c.regs.r[rd] = a.wrapping_sub(imm);
    let _ = sub_flags(c, a, imm, 1);
    // B.cond (arm-for-arm with the 0xD000 exec16 arm).
    if cond_ok(c, cc as u32) {
        // Taken: back to the NOP@P-2, which executes normally next (so a
        // loop iteration costs one fused dispatch + one NOP dispatch).
        c.regs.r[15] = target | 1;
    } else {
        // Not taken: fall through to P+4 (verified NOP above), which
        // executes normally — the fused step accounts SUBS+BNE only.
        adv(c, pc, 4);
    }
    // ART: the entry SUBS fetch (pc) was charged at the run-loop top;
    // the BNE fetch (p2) happens inside this fusion — charge it here.
    // The taken target (P-2) / fallthrough (P+4) fetch next dispatch.
    c.art_fetch(p2);
    #[cfg(test)]
    FUSED_SPIN_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    2
}

/// Fused flag-poll triple: [LDR Rd,[Rn,#imm] @P] [LSLS Rd2,Rs,#n @P+2]
/// [B.cond -> P @P+4] — measured ~13% of eth DHCP dynamic
/// (objdump-verified flag poll: LDR r3,[r2,#0] / LSLS r4,r3,#24 /
/// BPL->top). Executes all three members with one dispatch instead of
#[cfg(test)]
pub(crate) static FUSED_POLL_FIRES: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// three. Same exactness case as fused_spin (shape/mapped/MPU/trace/IT
/// bails; r13 untouched so bank-sync skip is exact; 2 delivery points
/// skipped, documented jitter) with one addition: the LDR goes through
/// mem.read32, so the MPU data path, MMIO side effects and deferred
/// faults behave exactly as the unfused arm (a faulting load pends and
/// raises at the next loop-top, same as normal). LSLS/B semantics are
/// arm-for-arm (shift_op/carry/nz/C-bit, cond_ok). Taken branches to P
/// (loop top executes normally next); exit falls to P+6. done+=3.
pub(crate) fn fused_poll(c: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory, pc: u32, op: u16) -> u32 {
    if op & 0xF800 != 0x6800 {
        return 0;
    }
    let p2 = pc.wrapping_add(2);
    let p4 = pc.wrapping_add(4);
    if !(mem.is_mapped(pc) && mem.is_mapped(p2) && mem.is_mapped(p4)) {
        return 0;
    }
    let o2 = mem.fetch16(p2);
    // LSLS-imm T1 shape (0x0000 mask). Dataflow needs no check: sequential
    // execution is exact for any registers, fused or not.
    if o2 & 0xF800 != 0x0000 {
        return 0;
    }
    let o3 = mem.fetch16(p4);
    if o3 & 0xF000 != 0xD000 {
        return 0;
    }
    let cc = (o3 >> 8) & 0xF;
    // Branch origin is the B.cond's own address (P+4) + 4 = P+8 — NOT P+4
    // (same wrong-origin bug as fused_spin's first cut: P+4 selects imm=-4
    // while real loops carry imm=-8, so the fuse never fired).
    let target = pc.wrapping_add(8).wrapping_add(sx(((o3 & 0xFF) << 1) as u32, 9));
    if target != pc {
        return 0;
    }
    if crate::system::is_mpu_enabled() {
        if sys.p.mpu_check(p2, 2, false, true).is_some()
            || sys.p.mpu_check(p4, 2, false, true).is_some()
        {
            return 0;
        }
    }
    // LDR Rd,[Rn,#imm] (arm-for-arm with the 0x6800 exec16 arm; Rn/Rt < 8
    // by encoding so rr()'s PC semantics never apply — direct reads exact).
    let rn = ((op >> 3) & 7) as usize;
    let rt = (op & 7) as usize;
    let addr = c.regs.r[rn].wrapping_add((((op >> 6) & 0x1F) as u32) * 4);
    c.regs.r[rt] = mem.read32(addr);
    // LSLS Rd,Rs,#n (arm-for-arm with the 0x0000 exec16 arm).
    let rd = ((o2 & 7) & 7) as usize;
    let rs = ((o2 >> 3) & 7) as usize;
    let im = ((o2 >> 6) & 0x1F) as u32;
    let v = c.regs.r[rs];
    let (r, co) = shift_op(v, 0, im, carry(c), false);
    c.regs.r[rd] = r;
    nz(c, r);
    c.regs.xpsr = (c.regs.xpsr & !0x20000000) | (co << 29);
    // B.cond (arm-for-arm with the 0xD000 exec16 arm).
    if cond_ok(c, cc as u32) {
        c.regs.r[15] = target | 1;
    } else {
        adv(c, pc, 6);
    }
    // ART: entry LDR fetch charged at the loop top; charge the LSLS
    // (p2) and B.cond (p4) fetches executed inside this fusion.
    c.art_fetch(p2);
    c.art_fetch(p4);
    #[cfg(test)]
    FUSED_POLL_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    3
}

#[cfg(test)]
pub(crate) static FUSED_AUDIOLOOP_FIRES: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// Fused audio sample loop (audio_play_test inner body, objdump-verified
/// @0x08000136 F401): [LDR Rt,[Rn,#simm] @P] [LSLS Rt,Rt,#n @P+2]
/// [B.cond -> P @P+4] (flag poll; the classic SPI/I2S SR toggle makes it
/// repeat ~1.5x/sample) [CMP Rn2,Rm2 @P+6] [UXTB Rt,Rm2 @P+8]
/// [STR Rt2,[Rn,#simm+4] @P+10] (SR->DR stride) [B.cond -> exit @P+12]
/// [LDRH.W Rt2,[Rn3,Rt,LSL#sh] @P+14] [ADDS Rm2,#imm @P+18] [B -> P @P+20].
/// ~11.5 insns/sample at ~30 MIPS interp (page pace1 0.17-0.40x): the
/// poll triple fused (fused_poll) but every body insn paid a full
/// run-loop dispatch. This fusion executes up to 256 samples in one
/// dispatch, arm-for-arm via mem.read32/write32/read16 (MMIO side
/// effects exact: SR toggle/seen, DR capture push, table load) with
/// shift_op/sub_flags/add_flags/cond_ok identical to the decoder arms
/// (UXTB sets no flags). Exactness case as fused_poll (shape/mapped/
/// MPU-fetch/IT/trace bails before any execution — the mod.rs gate
/// covers IT/trace/fusions_off; r13/r15 anywhere and base/write aliasing
/// bail so direct register reads and the bank-sync skip stay exact),
/// plus: delivery yield (bail at entry when an IRQ is deliverable —
/// §311 selfbranch law — and re-check every 32 samples, stopping at a
/// sample boundary), a deferred-fault stop after the faulting access
/// (fault_since; the loop-top raise then owns it, fused residual class),
/// and self-modify guards (a data address inside the body range stops
/// the bulk at that instruction boundary so the next dispatch re-decodes
/// fresh bytes). ART: the entry poll fetch was charged at the run-loop
/// top; every other fetch executed inside is charged via art_fetch at
/// its execution point (wide LDRH.W at its first halfword only).
/// Returns executed insns, else 0.
pub(crate) fn fused_audioloop(
    c: &mut Cpu,
    sys: &WasmSystem,
    mem: &mut FlatMemory,
    pc: u32,
    op: u16,
    budget_left: u32,
) -> u32 {
    if budget_left < 3 {
        return 0;
    }
    if c.deliver_irqs && c.pending_ready(sys) {
        return 0;
    }
    let rn = ((op >> 3) & 7) as usize;
    let rt = (op & 7) as usize;
    let imm_s = (((op >> 6) & 0x1F) as u32) * 4;
    let p2 = pc.wrapping_add(2);
    let p4 = pc.wrapping_add(4);
    let p6 = pc.wrapping_add(6);
    let p8 = pc.wrapping_add(8);
    let p10 = pc.wrapping_add(10);
    let p12 = pc.wrapping_add(12);
    let p14 = pc.wrapping_add(14);
    let p16 = pc.wrapping_add(16);
    let p18 = pc.wrapping_add(18);
    let p20 = pc.wrapping_add(20);
    if !(mem.is_mapped(p2) && mem.is_mapped(p4) && mem.is_mapped(p6)
        && mem.is_mapped(p8) && mem.is_mapped(p10) && mem.is_mapped(p12)
        && mem.is_mapped(p14) && mem.is_mapped(p16) && mem.is_mapped(p18)
        && mem.is_mapped(p20))
    {
        return 0;
    }
    // Poll triple (same shape law as fused_poll, plus Rd==Rs==Rt).
    let o_lsls = mem.fetch16(p2);
    if o_lsls & 0xF800 != 0x0000 {
        return 0;
    }
    let rs_s = ((o_lsls >> 3) & 7) as usize;
    let rd_s = (o_lsls & 7) as usize;
    let im_s = ((o_lsls >> 6) & 0x1F) as u32;
    if rd_s != rt || rs_s != rt {
        return 0;
    }
    let o_bpl = mem.fetch16(p4);
    if o_bpl & 0xF000 != 0xD000 {
        return 0;
    }
    let cc_poll = ((o_bpl >> 8) & 0xF) as u32;
    if cc_poll >= 14 {
        return 0;
    }
    let target_poll = pc.wrapping_add(8).wrapping_add(sx(((o_bpl & 0xFF) << 1) as u32, 9));
    if target_poll != pc {
        return 0;
    }
    // CMP-reg T1 (sop 10): Rn = op&7, Rm = (op>>3)&7.
    let o_cmp = mem.fetch16(p6);
    if o_cmp & 0xFFC0 != 0x4280 {
        return 0;
    }
    let rn_cmp = (o_cmp & 7) as usize;
    let rm_cmp = ((o_cmp >> 3) & 7) as usize;
    // UXTB T1 (sub-op 3): no flags in the decoder arm.
    let o_uxtb = mem.fetch16(p8);
    if o_uxtb & 0xFF00 != 0xB200 || ((o_uxtb >> 6) & 3) != 3 {
        return 0;
    }
    let rs_u = ((o_uxtb >> 3) & 7) as usize;
    let rd_u = (o_uxtb & 7) as usize;
    // STR Rt2,[Rn,#imm] at the SR+4 stride.
    let o_str = mem.fetch16(p10);
    if o_str & 0xF800 != 0x6000 {
        return 0;
    }
    let rn_str = ((o_str >> 3) & 7) as usize;
    let rt_str = (o_str & 7) as usize;
    let imm_d = (((o_str >> 6) & 0x1F) as u32) * 4;
    if rn_str != rn || imm_d != imm_s.wrapping_add(4) {
        return 0;
    }
    // Exit branch: forward, outside the body.
    let o_beq = mem.fetch16(p12);
    if o_beq & 0xF000 != 0xD000 {
        return 0;
    }
    let cc_exit = ((o_beq >> 8) & 0xF) as u32;
    if cc_exit >= 14 {
        return 0;
    }
    let exit_t = pc.wrapping_add(16).wrapping_add(sx(((o_beq & 0xFF) << 1) as u32, 9));
    let exit_diff = exit_t.wrapping_sub(pc);
    if exit_diff < 22 || exit_diff >= 0x8000 {
        return 0;
    }
    // LDRH.W T3 register-offset: c==3 (unsigned halfword load), Rn!=15.
    let o1l = mem.fetch16(p14);
    let o2l = mem.fetch16(p16);
    if o1l & 0xF800 != 0xF800 || o1l >= 0xF900 || ((o1l >> 4) & 0xF) != 3 {
        return 0;
    }
    if o2l & 0xC00 != 0 {
        return 0;
    }
    let rn_l = (o1l & 0xF) as usize;
    let rt_l = ((o2l >> 12) & 0xF) as usize;
    let rm_l = (o2l & 0xF) as usize;
    let sh_l = ((o2l >> 4) & 3) as u32;
    // ADDS imm8 counter += imm; B.n -> P.
    let o_adds = mem.fetch16(p18);
    if o_adds & 0xF800 != 0x3000 {
        return 0;
    }
    let rd_a = ((o_adds >> 8) & 7) as usize;
    let imm_a = (o_adds & 0xFF) as u32;
    let o_b = mem.fetch16(p20);
    if o_b & 0xF800 != 0xE000 {
        return 0;
    }
    let target_b = pc.wrapping_add(24).wrapping_add(sx(((o_b & 0x7FF) << 1) as u32, 12));
    if target_b != pc {
        return 0;
    }
    // Dataflow identities of the measured shape + register safety:
    // uxtb consumes the cmp counter and produces the poll/index reg;
    // ldrh loads the next sample into the stored reg from the uxtb index.
    if rd_u != rt || rs_u != rm_cmp || rd_a != rs_u || rm_l != rd_u || rt_l != rt_str {
        return 0;
    }
    for r in [rn, rn_l, rt, rt_str, rn_cmp, rm_cmp, rd_a] {
        if r == 13 || r == 15 {
            return 0;
        }
    }
    // Writes (rt poll/index, rt_str sample, rd_a counter) must not move
    // either base register, so SR/DR/table bases stay read-stable.
    for w in [rt, rt_str, rd_a] {
        if w == rn || w == rn_l {
            return 0;
        }
    }
    if crate::system::is_mpu_enabled() {
        for off in [2u32, 4, 6, 8, 10, 12, 14, 16, 18, 20] {
            if sys.p.mpu_check(pc.wrapping_add(off), 2, false, true).is_some() {
                return 0;
            }
        }
    }
    let in_body = |addr: u32| addr.wrapping_sub(pc) < 22;
    let seq = crate::system::fault_seq();
    let mut count: u32 = 0;
    let mut samples: u32 = 0;
    'samples: loop {
        if samples >= 256 {
            break;
        }
        if samples > 0 && samples & 31 == 0 && c.deliver_irqs && c.pending_ready(sys) {
            break;
        }
        // Poll sub-loop (exact repeats of the unfused triple).
        loop {
            if count + 3 > budget_left {
                if count == 0 {
                    return 0;
                }
                c.regs.r[15] = pc | 1;
                #[cfg(test)]
                FUSED_AUDIOLOOP_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return count;
            }
            let sr_addr = c.regs.r[rn].wrapping_add(imm_s);
            if in_body(sr_addr) {
                if count == 0 {
                    return 0;
                }
                c.regs.r[15] = pc | 1;
                #[cfg(test)]
                FUSED_AUDIOLOOP_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return count;
            }
            if count > 0 {
                c.art_fetch(pc);
            }
            c.regs.r[rt] = mem.read32(sr_addr);
            count += 1;
            if fault_since(seq) {
                c.regs.r[15] = pc | 1;
                #[cfg(test)]
                FUSED_AUDIOLOOP_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return count;
            }
            c.art_fetch(p2);
            let v = c.regs.r[rs_s];
            let (r, co) = shift_op(v, 0, im_s, carry(c), false);
            c.regs.r[rd_s] = r;
            nz(c, r);
            c.regs.xpsr = (c.regs.xpsr & !0x20000000) | (co << 29);
            count += 1;
            c.art_fetch(p4);
            count += 1;
            if !cond_ok(c, cc_poll) {
                break;
            }
        }
        if count + 4 > budget_left {
            c.regs.r[15] = p6 | 1;
            #[cfg(test)]
            FUSED_AUDIOLOOP_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return count;
        }
        c.art_fetch(p6);
        sub_flags(c, c.regs.r[rn_cmp], c.regs.r[rm_cmp], 1);
        count += 1;
        c.art_fetch(p8);
        c.regs.r[rd_u] = c.regs.r[rs_u] & 0xFF;
        count += 1;
        let dr_addr = c.regs.r[rn].wrapping_add(imm_d);
        if in_body(dr_addr) {
            c.regs.r[15] = p10 | 1;
            #[cfg(test)]
            FUSED_AUDIOLOOP_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return count;
        }
        c.art_fetch(p10);
        mem.write32(dr_addr, c.regs.r[rt_str]);
        count += 1;
        if fault_since(seq) {
            c.regs.r[15] = p10 | 1;
            #[cfg(test)]
            FUSED_AUDIOLOOP_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return count;
        }
        c.art_fetch(p12);
        count += 1;
        if cond_ok(c, cc_exit) {
            c.regs.r[15] = exit_t | 1;
            #[cfg(test)]
            FUSED_AUDIOLOOP_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return count;
        }
        if count + 3 > budget_left {
            c.regs.r[15] = p14 | 1;
            #[cfg(test)]
            FUSED_AUDIOLOOP_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return count;
        }
        let t_addr = c.regs.r[rn_l].wrapping_add(c.regs.r[rm_l].wrapping_shl(sh_l));
        if in_body(t_addr) || in_body(t_addr.wrapping_add(1)) {
            c.regs.r[15] = p14 | 1;
            #[cfg(test)]
            FUSED_AUDIOLOOP_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return count;
        }
        c.art_fetch(p14);
        c.regs.r[rt_l] = mem.read16(t_addr) as u32;
        count += 1;
        if fault_since(seq) {
            c.regs.r[15] = p14 | 1;
            #[cfg(test)]
            FUSED_AUDIOLOOP_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return count;
        }
        c.art_fetch(p18);
        let a = c.regs.r[rd_a];
        c.regs.r[rd_a] = a.wrapping_add(imm_a);
        let _ = add_flags(c, a, imm_a, 0);
        count += 1;
        c.art_fetch(p20);
        count += 1; // unconditional B back to the poll top
        samples += 1;
        continue 'samples;
    }
    // Sample/delivery cap: resume at the poll top.
    if count == 0 {
        return 0;
    }
    c.regs.r[15] = pc | 1;
    #[cfg(test)]
    FUSED_AUDIOLOOP_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    count
}

#[cfg(test)]
pub(crate) static FUSED_SELFBRANCH_FIRES: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// Fused self-branch spin: [B.cond/B.n/B.W -> P @P] — the guest idle
/// shape (`while (1);` / Arduino loop() tail = `b .`, measured 100% of
/// comprehensive_test_f413 + arduino_nucleo_f767zi steady-state PCs at
/// ~25-35 MIPS interp). A taken branch to its own address changes no
/// register and no flag (branches never write flags), so N iterations
/// are exactly the one-iteration state with done += N. Charges up to
/// 32768 iterations per dispatch (delivery jitter class of
/// fused_memcntdn, which bulk-charges far more); the entry fetch was
/// charged at the run-loop top, iterations 2..n re-fetch pc (charged
/// via art_fetch_seq, wide form included — the interpreter charges a
/// wide fetch at its first halfword only). Bails (0) on any non-self
/// target, unmapped/MPU-denied fetch, or a not-taken condition (the
/// normal path then executes the single fallthrough exactly).
pub(crate) fn fused_selfbranch(
    c: &mut Cpu,
    sys: &WasmSystem,
    mem: &mut FlatMemory,
    pc: u32,
    op: u16,
    budget_left: u32,
) -> u32 {
    if budget_left == 0 {
        return 0;
    }
    // Delivery yield: bulk-charging would starve a ready IRQ until the
    // charge ends (budget-stepped guests: the irq_test_image spin +
    // BASEPRI tests measure handler entry within a 100-insn budget).
    // Bail to the normal path whenever an interrupt is actually
    // deliverable right now; masked/pending-but-gated IRQs still bulk.
    if c.deliver_irqs && c.pending_ready(sys) {
        return 0;
    }
    let (target, len): (u32, u32) = if (op & 0xF800) == 0xE000 {
        // B.n unconditional (mirror of decode_tail / exec16 B arm).
        (pc.wrapping_add(4).wrapping_add(sx(((op & 0x7FF) << 1) as u32, 12)), 2)
    } else if (op & 0xF000) == 0xD000 {
        // B.cond (mirror of the exec16 0xD000 arm): taken only while
        // the condition holds — flags never change inside the spin,
        // so one cond_ok evaluation decides every iteration. cond>=14
        // is the UDF encoding space (0xDEFE = udf #254, pinned by
        // m3_strict_undef_usagefault) — never fuse it.
        let cc = ((op >> 8) & 0xF) as u32;
        if cc >= 14 || !cond_ok(c, cc) {
            return 0;
        }
        (pc.wrapping_add(4).wrapping_add(sx(((op & 0xFF) << 1) as u32, 9)), 2)
    } else if (op & 0xF800) == 0xF000 {
        // B.W wide (mirror of decode_tail / exec32 B.W arm). Never fuse
        // under ARMv6-M strict: B.W is not a Thumb-1 encoding and the
        // strict interpreter must fault it (mod.rs gate already skips
        // this arm under strict — guard here keeps direct calls safe).
        if c.m0_strict {
            return 0;
        }
        let p2 = pc.wrapping_add(2);
        if !mem.is_mapped(p2) {
            return 0;
        }
        let o2 = mem.fetch16(p2);
        if o2 & 0xC000 != 0x8000 || o2 & 0x1000 == 0 {
            return 0;
        }
        let s = (op >> 10) & 1;
        let j1 = (o2 >> 13) & 1;
        let j2 = (o2 >> 11) & 1;
        let off = sx(((s as u32) << 24) | (((j1 ^ s ^ 1) as u32) << 23) | (((j2 ^ s ^ 1) as u32) << 22)
            | (((op & 0x3FF) as u32) << 12) | (((o2 & 0x7FF) as u32) << 1), 25);
        (pc.wrapping_add(4).wrapping_add(off), 4)
    } else {
        return 0;
    };
    if target != pc || !mem.is_mapped(pc) {
        return 0;
    }
    if crate::system::is_mpu_enabled() && sys.p.mpu_check(pc, len, false, true).is_some() {
        return 0;
    }
    let n = budget_left.min(1 << 15);
    c.regs.r[15] = pc | 1;
    if n > 1 {
        c.art_fetch_seq(&[pc], n - 1);
    }
    #[cfg(test)]
    FUSED_SELFBRANCH_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    n
}

#[cfg(test)]
pub(crate) static FUSED_DELAY_FIRES: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// One peeked leaf step: a 16-bit insn executed via exec16, or a tail
/// branch (`tail != 0` = target) executed via branch().
#[derive(Clone, Copy)]
struct LeafStep {
    pc: u32,
    op: u16,
    tail: u32,
}

struct LeafPeek {
    steps: [LeafStep; 8],
    n: usize,
}

/// 16-bit insns a fused leaf may contain: loads + reg/imm ALU + NOP —
/// every arm exec16 executes exactly, none writes r13 (the caller's
/// bank-sync skip stays exact), none stores (a leaf store could
/// self-modify the peeked shape between peek and execute).
fn leaf_allow16(op: u16) -> bool {
    (op & 0xF800) == 0x0000 // LSLS-imm T1
        || (0x2000..=0x3800).contains(&(op & 0xF800)) // MOVS/CMP/SUBS/ADDS imm8
        || (op & 0xFE00) == 0x1800 || (op & 0xFE00) == 0x1A00 // ADD/SUB-reg T1
        || (op & 0xFE00) == 0x1C00 || (op & 0xFE00) == 0x1E00 // ADD/SUB-imm3 T1
        || (op & 0xFFC0) == 0x4280 // CMP-reg T1
        || (op & 0xF800) == 0x4800 // LDR-literal T1
        || (op & 0xF800) == 0x6800 || (op & 0xF800) == 0x7800 || (op & 0xF800) == 0x8800 // LDR/LDRB/LDRH imm
        || op == 0xBF00 // NOP
}

/// Decode an unconditional tail branch at `pc` (B.W wide or B.N): Some
/// (target) only for the unconditional forms. Mirror of the exec32
/// B.W arm (I-inversion) and the exec16 B.N arm.
fn decode_tail(mem: &FlatMemory, pc: u32, op: u16, addrs: &mut Vec<u32>) -> Option<u32> {
    if (op & 0xF800) == 0xE000 {
        let imm = sx(((op & 0x7FF) << 1) as u32, 12);
        return Some(pc.wrapping_add(4).wrapping_add(imm));
    }
    if (op & 0xF800) == 0xF000 {
        if !mem.is_mapped(pc.wrapping_add(2)) {
            return None;
        }
        addrs.push(pc.wrapping_add(2));
        let o2 = mem.fetch16(pc.wrapping_add(2));
        if o2 & 0xC000 == 0x8000 && o2 & 0x1000 != 0 {
            let s = (op >> 10) & 1;
            let j1 = (o2 >> 13) & 1;
            let j2 = (o2 >> 11) & 1;
            let off = sx(((s as u32) << 24) | (((j1 ^ s ^ 1) as u32) << 23) | (((j2 ^ s ^ 1) as u32) << 22)
                | (((op & 0x3FF) as u32) << 12) | (((o2 & 0x7FF) as u32) << 1), 25);
            return Some(pc.wrapping_add(4).wrapping_add(off));
        }
    }
    None
}

/// Peek a leaf function at `target`: straight-line 16-bit insns from
/// the allowlist (plus at most ONE unconditional tail branch, followed)
/// ending in `bx lr`. Total insns (incl. tail + bx) <= 8 — the Arduino
/// core's `yield` (bx lr alone) and `getCurrentMillis` (b.w to
/// HAL_GetTick: ldr-lit; ldr; bx lr) are the measured shapes. Records
/// every fetched address in `addrs` for the caller's mapped/MPU gate.
/// No side effects (fetch16 on mapped addrs only).
fn peek_leaf(mem: &FlatMemory, target: u32, addrs: &mut Vec<u32>) -> Option<LeafPeek> {
    let mut pk = LeafPeek { steps: [LeafStep { pc: 0, op: 0, tail: 0 }; 8], n: 0 };
    let mut pc = target & !1;
    let mut tail_used = false;
    loop {
        if pk.n >= 8 {
            return None;
        }
        if !mem.is_mapped(pc) {
            return None;
        }
        addrs.push(pc);
        let op = mem.fetch16(pc);
        if op == 0x4770 {
            pk.steps[pk.n] = LeafStep { pc, op, tail: 0 };
            pk.n += 1;
            return Some(pk);
        }
        if !tail_used {
            if let Some(t) = decode_tail(mem, pc, op, addrs) {
                if !mem.is_mapped(t & !1) {
                    return None;
                }
                pk.steps[pk.n] = LeafStep { pc, op, tail: t & !1 };
                pk.n += 1;
                tail_used = true;
                pc = t & !1;
                continue;
            }
        }
        if len(op) != 2 || !leaf_allow16(op) {
            return None;
        }
        pk.steps[pk.n] = LeafStep { pc, op, tail: 0 };
        pk.n += 1;
        pc = pc.wrapping_add(2);
    }
}

/// Execute a peeked leaf one insn at a time via the real arms (exec16
/// for the allowlisted insns incl. bx lr returning through the LR the
/// caller set, branch() for the tail). False = a fault latched
/// mid-leaf; the caller returns the ticks executed so far and the run
/// loop's fault check stops — identical end state to unfused execution
/// up to that insn.
fn exec_leaf(c: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory, pk: &LeafPeek) -> bool {
    for st in pk.steps[..pk.n].iter() {
        // ART: every leaf insn fetch (incl. the tail branch and bx lr)
        // is charged here — unfused, each would hit the run-loop hook.
        c.art_fetch(st.pc);
        if st.tail != 0 {
            if !branch(c, sys, mem, st.tail | 1, st.pc, st.op, 0, 4) {
                return false;
            }
        } else if !exec16(c, sys, mem, st.op, st.pc) {
            return false;
        }
    }
    true
}

/// Fused Arduino `delay()` tail: [BL leaf1] [BL leaf2] [SUBS-reg]
/// [CMP-reg] [B.cond -> BL1] — the STM32 Arduino core's delay loop
/// (objdump of arduino_board.ino.elf delay+0xc: `bl yield` /
/// `bl getCurrentMillis` / `subs r3,r0,r5` / `cmp r3,r4` / `bcc.n`
/// back; yield = `bx lr`, getCurrentMillis = `b.w HAL_GetTick`).
/// Neither BL is translatable today (no loop region spans a call), so
/// delay() ran pure-interpreter at full call/return + dispatch cost
/// per iteration (~10 insns). This fusion executes ONE whole iteration
/// (both leaf bodies inlined via peek + exec16, arm-for-arm) in one
/// dispatch and charges the exact guest insn count (2 BLs + leaf insns
/// incl. tail/bx + SUBS/CMP/BCC).
///
/// Exactness case as fused_poll: shape/mapped/MPU/trace/IT bails happen
/// BEFORE any execution (all peeks are side-effect-free fetch16 on
/// mapped addrs; MPU fetch checks cover every peeked addr). Leaf
/// insns never write r13 (allowlist) so the bank-sync skip is exact;
/// LR is set exactly as the BL arm sets it (the leaf bx lr returns
/// through it, and the post-call LR matches unfused execution).
/// Delivery runs once per fused iteration (10 insns of jitter —
/// SysTick-scale timing unaffected, documented class).
/// Returns ticks executed (10 for the measured shape), else 0.
pub(crate) fn fused_delay(
    c: &mut Cpu,
    sys: &WasmSystem,
    mem: &mut FlatMemory,
    pc: u32,
    op: u16,
    budget_left: u32,
) -> u32 {
    if op & 0xF800 != 0xF000 {
        return 0;
    }
    let p2 = pc.wrapping_add(2);
    if !mem.is_mapped(pc) || !mem.is_mapped(p2) {
        return 0;
    }
    let o2 = mem.fetch16(p2);
    // BL only: o2[15:14]==11 with bit12 set (the exec32 BL arm; BLX-imm
    // has bit12 clear and faults there — decline so it stays loud).
    if o2 & 0xC000 != 0xC000 || o2 & 0x1000 == 0 {
        return 0;
    }
    let bl_target = |base: u32, o1: u16, o2w: u16| -> u32 {
        let s = (o1 >> 10) & 1;
        let j1 = (o2w >> 13) & 1;
        let j2 = (o2w >> 11) & 1;
        let off = sx(((s as u32) << 24) | (((j1 ^ s ^ 1) as u32) << 23) | (((j2 ^ s ^ 1) as u32) << 22)
            | (((o1 & 0x3FF) as u32) << 12) | (((o2w & 0x7FF) as u32) << 1), 25);
        base.wrapping_add(4).wrapping_add(off)
    };
    let t1 = bl_target(pc, op, o2);
    let p4 = pc.wrapping_add(4);
    let p6 = pc.wrapping_add(6);
    let p8 = pc.wrapping_add(8);
    let p10 = pc.wrapping_add(10);
    let p12 = pc.wrapping_add(12);
    if !(mem.is_mapped(p4) && mem.is_mapped(p6) && mem.is_mapped(p8)
        && mem.is_mapped(p10) && mem.is_mapped(p12))
    {
        return 0;
    }
    let op1b = mem.fetch16(p4);
    let o2b = mem.fetch16(p6);
    if op1b & 0xF800 != 0xF000 || o2b & 0xC000 != 0xC000 || o2b & 0x1000 == 0 {
        return 0;
    }
    let t2 = bl_target(p4, op1b, o2b);
    let subs = mem.fetch16(p8);
    if subs & 0xFE00 != 0x1A00 {
        return 0; // SUBS-reg T1 only (the measured tail)
    }
    let cmp_op = mem.fetch16(p10);
    if cmp_op & 0xFFC0 != 0x4280 {
        return 0; // CMP-reg T1
    }
    let bcc = mem.fetch16(p12);
    if bcc & 0xF000 != 0xD000 {
        return 0;
    }
    let cc = (bcc >> 8) & 0xF;
    if cc >= 14 {
        return 0;
    }
    // Branch origin is the B.cond's own address (P+12) + 4 = P+16.
    let target = pc.wrapping_add(16).wrapping_add(sx(((bcc & 0xFF) << 1) as u32, 9));
    if target != pc {
        return 0;
    }
    let mut addrs: Vec<u32> = vec![pc, p2, p4, p6, p8, p10, p12];
    let leaf1 = match peek_leaf(mem, t1, &mut addrs) {
        Some(x) => x,
        None => return 0,
    };
    let leaf2 = match peek_leaf(mem, t2, &mut addrs) {
        Some(x) => x,
        None => return 0,
    };
    let ticks = 2 + (leaf1.n + leaf2.n) as u32 + 3;
    if budget_left < ticks {
        return 0;
    }
    if crate::system::is_mpu_enabled() {
        for a in &addrs {
            if sys.p.mpu_check(*a, 2, false, true).is_some() {
                return 0;
            }
        }
    }
    // Execute ONE iteration arm-for-arm (see exec_leaf).
    let mut done = 0u32;
    c.regs.r[14] = p4 | 1; // BL1: LR = (P+4)|1 exactly as the BL arm
    done += 1;
    if !exec_leaf(c, sys, mem, &leaf1) {
        return done;
    }
    done += leaf1.n as u32;
    c.regs.r[14] = p8 | 1; // BL2 at P+4: LR = (P+8)|1
    done += 1;
    // ART: BL2 fetch (p4) + tail fetches below; BL1 (pc) was charged
    // at the run-loop top, leaf bodies inside exec_leaf.
    c.art_fetch(p4);
    if !exec_leaf(c, sys, mem, &leaf2) {
        return done;
    }
    done += leaf2.n as u32;
    c.art_fetch(p8);
    if !exec16(c, sys, mem, subs, p8) {
        return done;
    }
    done += 1;
    c.art_fetch(p10);
    if !exec16(c, sys, mem, cmp_op, p10) {
        return done;
    }
    done += 1;
    c.art_fetch(p12);
    if !exec16(c, sys, mem, bcc, p12) {
        return done;
    }
    done += 1;
    #[cfg(test)]
    FUSED_DELAY_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    done
}

#[cfg(test)]
pub(crate) static FUSED_MEMCOUNT_FIRES: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// Fused stack-counter loop (blinky-style `for(n=0;n<4000;n++)` with the
/// counter kept in a stack slot): six instructions per iteration —
/// [LDR Rt,[sp,#off] @P] [ADDS Rt,#inc @P+2] [STR Rt,[sp,#off] @P+4]
/// [LDR Rt,[sp,#off] @P+6] [CMP.W Rt,#lim @P+8..P+11]
/// [B.cond -> P @P+12]. Measured 100% of blinky's dynamic pairs (§42).
/// Every member is arm-for-arm with its decoder arm: the loads/stores go
/// through mem.read32/write32 (MPU/MMIO/deferred faults exact), ADDS uses
/// add_flags, CMP.W uses expand_imm + alu_op(test), B.cond uses cond_ok.
/// Branch origin is the B.cond's own address (P+12)+4 = P+16 — the
/// wrong-origin bug that made fusion #1/#2 never fire (§43) is avoided.
/// Charge six instructions per iteration; bail with zero on any shape,
/// MPU, IT, trace or budget mismatch (the normal path then executes it).
pub(crate) fn fused_memcntdn(
    c: &mut Cpu,
    sys: &WasmSystem,
    mem: &mut FlatMemory,
    pc: u32,
    op: u16,
    budget_left: u32,
) -> u32 {
    if budget_left < 6 || (op & 0xF800) != 0x9800 {
        return 0;
    }
    let rt = ((op >> 8) & 7) as usize;
    let off = ((op & 0xFF) as u32) * 4;
    let p2 = pc.wrapping_add(2);
    let p4 = pc.wrapping_add(4);
    let p6 = pc.wrapping_add(6);
    let p8 = pc.wrapping_add(8);
    let p10 = pc.wrapping_add(10);
    let p12 = pc.wrapping_add(12);
    if !(mem.is_mapped(p2) && mem.is_mapped(p4) && mem.is_mapped(p6)
        && mem.is_mapped(p8) && mem.is_mapped(p10) && mem.is_mapped(p12))
    {
        return 0;
    }
    let o2 = mem.fetch16(p2);
    if o2 & 0xF800 != 0x3000 || ((o2 >> 8) & 7) as usize != rt {
        return 0; // ADDS Rt,#imm8
    }
    let inc = (o2 & 0xFF) as u32;
    let o3 = mem.fetch16(p4);
    // STR (sp) is 0x9000|Rt<<8|imm8 (bit11 clear); LDR (sp) is 0x9800
    // (bit11 set). Getting this backwards silently declined every loop.
    if o3 & 0xF800 != 0x9000 || ((o3 >> 8) & 7) as usize != rt || (o3 & 0xFF) as u32 * 4 != off {
        return 0; // STR Rt,[sp,#off]
    }
    let o4 = mem.fetch16(p6);
    if o4 & 0xF800 != 0x9800 || ((o4 >> 8) & 7) as usize != rt || (o4 & 0xFF) as u32 * 4 != off {
        return 0; // LDR Rt,[sp,#off]
    }
    let o5 = mem.fetch16(p8);
    let o6 = mem.fetch16(p10);
    if o6 & 0x8000 != 0 || (o5 & 0xF000) != 0xF000 {
        return 0; // wide modified-immediate
    }
    let opc = (((o5 >> 8) & 1) << 3) | (((o5 >> 7) & 1) << 2)
        | (((o5 >> 6) & 1) << 1) | ((o5 >> 5) & 1);
    if opc != 13 || (o5 & 0x10) == 0 || (o5 & 0xF) as usize != rt || ((o6 >> 8) & 0xF) != 15 {
        return 0; // SUBS/CMP.W Rt,#imm (Rd=15 = test)
    }
    let imm12 = ((((o5 >> 10) & 1) as u32) << 11)
        | ((((o6 >> 12) & 7) as u32) << 8) | ((o6 & 0xFF) as u32);
    let o7 = mem.fetch16(p12);
    if o7 & 0xF000 != 0xD000 {
        return 0;
    }
    let cc = (o7 >> 8) & 0xF;
    let target = pc.wrapping_add(16).wrapping_add(sx(((o7 & 0xFF) << 1) as u32, 9));
    if target != pc {
        return 0;
    }
    if crate::system::is_mpu_enabled() {
        for f in [p2, p4, p6, p8, p10, p12] {
            if sys.p.mpu_check(f, 2, false, true).is_some() {
                return 0;
            }
        }
    }
    let addr = c.regs.r[13].wrapping_add(off);
    if !mem.is_mapped(addr) || !mem.is_mapped(addr.wrapping_add(3)) {
        return 0;
    }
    if crate::system::is_mpu_enabled() {
        if sys.p.mpu_check(addr, 4, false, false).is_some()
            || sys.p.mpu_check(addr, 4, true, false).is_some()
        {
            return 0;
        }
    }
    let max_iter = (budget_left / 6).min(1 << 20);
    let mut n = 0u32;
    let mut taken = false;
    while n < max_iter {
        let v = mem.read32(addr);
        let nv = add_flags(c, v, inc, 0);
        c.regs.r[rt] = nv;
        mem.write32(addr, nv);
        let v2 = mem.read32(addr);
        c.regs.r[rt] = v2;
        let ci = carry(c) as u32;
        let (imm, co) = expand_imm(imm12, ci);
        let _ = alu_op(c, 13, true, v2, imm, ci, co, true);
        n += 1;
        taken = cond_ok(c, cc as u32);
        if !taken {
            break;
        }
    }
    if n == 0 {
        return 0;
    }
    if taken {
        c.regs.r[15] = target | 1; // resume at loop top
    } else {
        adv(c, pc, 14); // BLT not taken: next instruction after the loop
    }
    // ART: entry LDR fetch (pc) charged at the loop top for iteration
    // 1. Every later fetch (incl. pc on iterations 2..n) is charged
    // here: per iteration the charged PCs are p2/p4/p6/p8/p12 (p10 is
    // CMP.W's second halfword — the interpreter charges at p8 only).
    // art_fetch_seq skips whole ART-state cycles arithmetically, so a
    // 1M-iteration run costs a handful of simulations, not 6M compares.
    c.art_fetch_seq(&[p2, p4, p6, p8, p12], 1);
    if n > 1 {
        c.art_fetch_seq(&[pc, p2, p4, p6, p8, p12], n - 1);
    }
    #[cfg(test)]
    FUSED_MEMCOUNT_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    n * 6
}

#[cfg(test)]
pub(crate) static FUSED_MEMCPY_FIRES: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// Largest byte span one bulk memcpy dispatch will move (see fused_memcpy).
pub(crate) const FUSED_MEMCPY_BULK_MAX: u32 = 4096;

/// Test-only: total bytes moved by the bulk path (proves it fires, and that
/// it moves the right volume — a fire counter alone would accept a no-op).
#[cfg(test)]
pub(crate) static FUSED_MEMCPY_BYTES: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// Fused byte-copy loop: [LDRB.W Rt,[Rn],#imm @P] [STRB.W Rt2,[Rn2],#imm @P+4]
/// [CMP-reg @P+8] [B.cond -> P @P+10] — newlib memcpy's inner loop
/// (objdump-verified doom.elf memcpy+0xe @0x0801c5ce: F811 4B01 / F803 4F01
/// / 4291 / D1F9; the memcpy shape is 35% of gameplay chunk-starts). Executes
/// all four members in one dispatch instead of four; done+=4. Same exactness
/// case as fused_spin/poll (shape/mapped/MPU/trace/IT bails; any r13/r15
/// involved bails so the bank-sync skip and direct reads stay exact;
/// delivery runs once per fused step, documented jitter) with these
/// arm-for-arm notes from the F8 T3-PUW arm:
/// - Both transfers go through mem.read8/write8, so the MPU data path, MMIO
///   side effects and deferred faults behave exactly as the unfused arms
///   (a faulting access pends and raises at the next loop-top, same as
///   normal — one delivery point later at most).
/// - Writeback BEFORE the load's register write (silicon order — the F8 arm
///   writes back first so Rt==Rn loads win; same ordering here, so
///   `ldrb.w r1,[r1],#1` leaves the byte in r1, not base+off).
/// - Any PUW combination fuses (post/pre, +/-imm, W or not — sequential
///   execution is exact for any of them); register-offset ((o2&0xC00)==0)
///   and unpriv T-variants ((o2&0xF00)==0xE00) bail (different paths).
/// - CMP is the sop-10 T1 form with sub_flags(a,b,1) unconditionally (it is
///   one of the three flag-setting IT exceptions — same as the arm).
/// Bulk extension (2026-10-22): when the shape is exactly newlib's memcpy
/// inner loop (`ldrb.w Rt,[Rn],#1` / `strb.w Rt,[Rn2,#1]!` / `cmp Rn,Rend`
/// / `bne P`), the WHOLE remaining run is copied in one dispatch instead of
/// one byte per dispatch. Measured need: memcpy is 42.8% of DOOM gameplay
/// instructions (PC sampler, 12.9k samples over 40M inst) and the byte loop
/// is 4 instructions per byte — at 60KB/frame that dominates the frame.
/// Exactness: the register/flag end state is computed arm-for-arm
/// (Rn = src+n, Rn2 = base+n, Rt = last byte, flags = CMP(src+n, end)); the
/// charge is 4*n instructions, so the virtual clock and frame pacing are
/// unchanged. The byte transfers go through `read_range`/`write_range`,
/// which are `fast_plain()`-gated (MPU off + no UNALIGN_TRP) and refuse
/// flash, MMIO and multi-region spans — every refusal falls back to the
/// one-iteration fusion below, which keeps the exact per-byte path. Chunk
/// size: 4096 bytes (16k inst) normally, 128 bytes (512 inst) while guest
/// exception delivery is on, so a memcpy can delay an IRQ by at most 512
/// instructions. Overlapping/backward copies bail: memcpy's overlap is UB
/// and the forward byte loop's smear is not reproducible with a bulk move.
///
/// Returns 4 (one iteration) or 4*n (bulk) when fused, else 0.
pub(crate) fn fused_memcpy(c: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory, pc: u32, op: u16, budget_left: u32) -> u32 {
    // Guard: F8 LDRB (c nibble == 1). Filters everything else with zero
    // fetches (F9 signed forms have c==1 too but op>=0xFA00 excludes them).
    if op & 0xF800 != 0xF800 || op >= 0xFA00 || (op >> 4) & 0xF != 1 {
        return 0;
    }
    let p2 = pc.wrapping_add(2);
    let p4 = pc.wrapping_add(4);
    let p6 = pc.wrapping_add(6);
    let p8 = pc.wrapping_add(8);
    let p10 = pc.wrapping_add(10);

    if !(mem.is_mapped(pc)
        && mem.is_mapped(p2)
        && mem.is_mapped(p4)
        && mem.is_mapped(p6)
        && mem.is_mapped(p8)
        && mem.is_mapped(p10))
    {
        return 0;
    }
    // LDRB.W T3-PUW (any P/U/W; reg-offset and unpriv bail).
    let o2a = mem.fetch16(p2);
    if (o2a & 0xC00) == 0 || (o2a & 0xF00) == 0xE00 {
        return 0;
    }
    // STRB.W T3-PUW (c nibble == 0).
    let o1b = mem.fetch16(p4);
    if o1b & 0xF800 != 0xF800 || o1b >= 0xFA00 || (o1b >> 4) & 0xF != 0 {
        return 0;
    }
    let o2b = mem.fetch16(p6);
    if (o2b & 0xC00) == 0 || (o2b & 0xF00) == 0xE00 {
        return 0;
    }

    // CMP-reg T1 (sop == 10).
    let o4 = mem.fetch16(p8);
    if o4 & 0xFFC0 != 0x4280 {
        return 0;
    }
    // B.cond targeting exactly P.
    let o5 = mem.fetch16(p10);
    if o5 & 0xF000 != 0xD000 {
        return 0;
    }

    let cc = (o5 >> 8) & 0xF;
    // Branch origin is the B.cond's own address (P+10) + 4 = P+14 — NOT P+4
    // (the P+4 cut selects imm=-6; the real loop carries imm=-14, so the
    // shape never matched — same wrong-origin bug as spin/poll's first cut).
    let target = pc.wrapping_add(14).wrapping_add(sx(((o5 & 0xFF) << 1) as u32, 9));
    if target != pc {
        return 0;
    }
    // Register file: r13 would break the bank-sync skip, r15 needs
    // rr()/branch() semantics — bail on either, anywhere in the shape.
    // (r14 is a plain data register here; direct access is exact.)
    let rta = ((o2a >> 12) & 0xF) as usize;
    let rna = (op & 0xF) as usize;
    let rtb = ((o2b >> 12) & 0xF) as usize;
    let rnb = (o1b & 0xF) as usize;
    let rn2 = (o4 & 7) as usize;
    let rm2 = ((o4 >> 3) & 7) as usize;
    for r in [rta, rna, rtb, rnb, rn2, rm2] {
        if r == 13 || r == 15 {
            return 0;
        }
    }
    // Rt==Rn on the load bails: the interpreter's F8 arm writes back TWICE
    // (before AND after the Rt write), so an unfused `ldrb.w r1,[r1],#1`
    // leaves base+off while silicon order would leave the loaded byte
    // (observed live: r1=src+2 after one step, not src+1). The corner is
    // UNPREDICTABLE on silicon and never compiler-emitted — it stays
    // interpreted (exact by definition) rather than fused.
    if rta == rna {
        return 0;
    }
    if crate::system::is_mpu_enabled() {
        if sys.p.mpu_check(p2, 10, false, true).is_some() {
            return 0;
        }
    }
    // LDRB.W (silicon order: read, writeback base, then Rt — so Rt==Rn
    // leaves the loaded byte, matching the F8 arm).
    let pa = (o2a >> 10) & 1;
    let ua = (o2a >> 9) & 1;
    let wa = (o2a >> 8) & 1;
    let imm8a = (o2a & 0xFF) as u32;
    let offa = if ua == 1 { imm8a } else { imm8a.wrapping_neg() };
    let ba = c.regs.r[rna];
    let addra = if pa == 1 { ba.wrapping_add(offa) } else { ba };
    // STRB.W (value read before writeback, matching the F8 arm — matters
    // when Rtb==Rnb).
    let pb = (o2b >> 10) & 1;
    let ub = (o2b >> 9) & 1;
    let wb = (o2b >> 8) & 1;
    let imm8b = (o2b & 0xFF) as u32;
    let offb = if ub == 1 { imm8b } else { imm8b.wrapping_neg() };
    let bb = c.regs.r[rnb];
    let addrb = if pb == 1 { bb.wrapping_add(offb) } else { bb };

    // ---- Bulk path: exactly newlib's memcpy inner loop ----
    // `ldrb.w Rt,[Rn],#1` / `strb.w Rt,[Rn2,#1]!` / `cmp Rn,Rend` / `bne P`
    // walks src and dst upward one byte per iteration and stops when the
    // source pointer equals the end pointer, so the remaining iteration
    // count is exactly `end - src`. Any other shape keeps the one-iteration
    // fusion below (exact, just not bulk).
    if rta == rtb
        // Load: POST-indexed by +1 (F811 4B01 = P=0,U=1,W=1,imm=1), so the
        // byte read is at the base and the base advances by one.
        && pa == 0 && ua == 1 && wa == 1 && offa == 1
        // Store: PRE-indexed by +1 (F803 4F01 = P=1,U=1,W=1,imm=1), so the
        // byte written is at base+1 and the base advances by one.
        && pb == 1 && ub == 1 && wb == 1 && offb == 1
        && rn2 == rna
        && rm2 != rna && rm2 != rnb
        && rna != rnb && rta != rnb
        && budget_left >= 4
    {
        let src = ba;
        let end = c.regs.r[rm2];
        let remaining = end.wrapping_sub(src);
        // Forward walk only, and a sane length: a wraparound "walk" would be
        // 4G iterations, which the unfused loop owns.
        if remaining > 0 && remaining <= (1 << 24) {
            let dst = addrb;
            // Overlap with dst > src: the byte loop smears; a bulk move
            // cannot reproduce that. Keep it interpreted (UB in C anyway).
            let overlaps_fwd = dst > src && dst.wrapping_sub(src) < remaining;
            // Chunk caps: the plain fast path moves up to 4096 bytes per
            // dispatch (16k inst); with guest exception delivery on, cap so
            // an IRQ can be delayed by at most 512 instructions.
            let cap: u32 = if c.deliver_irqs { 128 } else { 4096 };
            let n = remaining
                .min(cap)
                .min(budget_left / 4)
                .min(FUSED_MEMCPY_BULK_MAX) as usize;
            // Bulk copies through read_range/write_range (memory truth,
            // the DMA bypass) — incoherent under the functional caches;
            // the one-iteration arm below stays exact via read8/write8.
            if !overlaps_fwd && n > 0 && !crate::cpu::mem::caches_active() {
                let mut buf = [0u8; FUSED_MEMCPY_BULK_MAX as usize];
                if mem.read_range(src, &mut buf[..n]) && mem.write_range(dst, &buf[..n]) {
                    let nn = n as u32;
                    c.regs.r[rna] = src.wrapping_add(nn);
                    c.regs.r[rnb] = bb.wrapping_add(nn);
                    c.regs.r[rta] = buf[n - 1] as u32;
                    // The last iteration's CMP runs with the updated base.
                    let a = c.regs.r[rn2];
                    let b = c.regs.r[rm2];
                    sub_flags(c, a, b, 1);
                    if nn == remaining {
                        // Loop exited: the BNE is not taken.
                        adv(c, pc, 12);
                    } else {
                        // Budget/chunk split: still inside the loop, so the
                        // next dispatch re-enters the fusion.
                        c.regs.r[15] = pc | 1;
                    }
                    // ART: entry LDRB.W fetch (pc) charged at the loop
                    // top for iteration 1; charge the STRB.W/CMP/BNE
                    // fetches of every iteration (p2/p6 are second
                    // halfwords — uncharged by the interpreter too).
                    // Cycle-skipping keeps a 4096-byte chunk at a
                    // handful of simulations.
                    c.art_fetch_seq(&[p4, p8, p10], 1);
                    if nn > 1 {
                        c.art_fetch_seq(&[pc, p4, p8, p10], nn - 1);
                    }
                    #[cfg(test)]
                    FUSED_MEMCPY_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    #[cfg(test)]
                    FUSED_MEMCPY_BYTES.fetch_add(nn, std::sync::atomic::Ordering::Relaxed);
                    return 4 * nn;
                }
            }
        }
    }

    let v = mem.read8(addra) as u32;
    if wa == 1 || pa == 0 {
        c.regs.r[rna] = ba.wrapping_add(offa);
    }
    c.regs.r[rta] = v;
    mem.write8(addrb, (c.regs.r[rtb] & 0xFF) as u8);
    if wb == 1 || pb == 0 {
        c.regs.r[rnb] = bb.wrapping_add(offb);
    }
    // CMP-reg (sop 10: sub_flags unconditionally — IT exception, same as
    // the 0x4000 arm).
    let a = c.regs.r[rn2];
    let b = c.regs.r[rm2];
    sub_flags(c, a, b, 1);
    // B.cond (arm-for-arm with the 0xD000 exec16 arm).
    if cond_ok(c, cc as u32) {
        c.regs.r[15] = target | 1;
    } else {
        adv(c, pc, 12);
    }
    // ART: entry fetch charged at the loop top; charge this
    // iteration's STRB.W/CMP/BNE fetches (see the bulk arm above).
    c.art_fetch(p4);
    c.art_fetch(p8);
    c.art_fetch(p10);
    #[cfg(test)]
    FUSED_MEMCPY_FIRES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    4
}

pub fn exec16(cpu: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory, op: u16, pc: u32) -> bool {
    let o = op as u32;
    // Diagnostic snapshot at the fmuv3 exit-from-isr trampoline (svc):
    // full IT/gate state BEFORE it_ok consumption.
    if pc == 0x0800_5466 {
        cpu.dbg_svc_tramp = [
            cpu.it_n as u32,
            cpu.it_idx as u32,
            cpu.it_cond as u32,
            cpu.it_mask as u32,
            cpu.regs.basepri as u32,
            cpu.regs.xpsr >> 28,
            cpu.ipsr,
            0,
            0,
            cpu.exc_priority_inst(sys, -5, cpu.inst_ns_of(-5)) as u32,
        ];
    }
    // Snapshot predication BEFORE it_ok consumes/resets the slot.
    cpu.it_pred = cpu.it_n > 0;
    // IT predication: a not-taken instruction is still a 2-byte NOP for PC
    // purposes (and still consumes its IT slot).
    if !it_ok(cpu, sys) {
        adv(cpu, pc, 2);
        return true;
    }
    // LSL/LSR/ASR imm, ADD/SUB reg+imm3 (all flag-setting outside IT;
    // inside IT, 16-bit insns other than CMP/CMN/TST preserve flags).
    if o & 0xF800 == 0x0000 {
        let (rd, rs) = ((o & 7) as usize, ((o >> 3) & 7) as usize);
        let im = (o >> 6) & 0x1F;
        let v = rr(cpu, rs, pc);
        let (r, co) = shift_op(v, 0, im, carry(cpu), false);
        cpu.regs.r[rd] = r;
        if !cpu.it_pred {
            nz(cpu, r);
            cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
        }
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0x0800 {
        let (rd, rs) = ((o & 7) as usize, ((o >> 3) & 7) as usize);
        let mut im = (o >> 6) & 0x1F;
        if im == 0 {
            im = 32;
        }
        let v = rr(cpu, rs, pc);
        let (r, co) = shift_op(v, 1, im, carry(cpu), false);
        cpu.regs.r[rd] = r;
        if !cpu.it_pred {
            nz(cpu, r);
            cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
        }
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0x1000 {
        let (rd, rs) = ((o & 7) as usize, ((o >> 3) & 7) as usize);
        let mut im = (o >> 6) & 0x1F;
        if im == 0 {
            im = 32;
        }
        let v = rr(cpu, rs, pc);
        let (r, co) = shift_op(v, 2, im, carry(cpu), false);
        cpu.regs.r[rd] = r;
        if !cpu.it_pred {
            nz(cpu, r);
            cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
        }
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xFE00 == 0x1800 {
        // ADD (register) T1 sets flags (GAS assembles `adds` here) — except
        // predicated (in-IT), where flags are preserved (same rule as MOVS:
        // S_Start's `addle` must not kill N before `suble`'s LE test).
        let (rd, rs, rn) = ((o & 7) as usize, ((o >> 3) & 7) as usize, ((o >> 6) & 7) as usize);
        let a = rr(cpu, rs, pc);
        let b = rr(cpu, rn, pc);
        cpu.regs.r[rd] = a.wrapping_add(b);
        if !cpu.it_pred {
            let _ = add_flags(cpu, a, b, 0);
        }
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xFE00 == 0x1A00 {
        // SUB (register) T1 likewise (`subs`; predicated preserves).
        let (rd, rs, rn) = ((o & 7) as usize, ((o >> 3) & 7) as usize, ((o >> 6) & 7) as usize);
        let a = rr(cpu, rs, pc);
        let b = rr(cpu, rn, pc);
        cpu.regs.r[rd] = a.wrapping_sub(b);
        if !cpu.it_pred {
            let _ = sub_flags(cpu, a, b, 1);
        }
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xFE00 == 0x1C00 {
        // ADD imm3 (flag-setting outside IT; preserves inside, like ADD-reg).
        let (rd, rn) = ((o & 7) as usize, ((o >> 3) & 7) as usize);
        let im = (o >> 6) & 7;
        let a = rr(cpu, rn, pc);
        let r = a.wrapping_add(im);
        cpu.regs.r[rd] = r;
        if !cpu.it_pred {
            let _ = add_flags(cpu, a, im, 0);
        }
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xFE00 == 0x1E00 {
        // SUB imm3 likewise.
        let (rd, rn) = ((o & 7) as usize, ((o >> 3) & 7) as usize);
        let im = (o >> 6) & 7;
        let a = rr(cpu, rn, pc);
        let r = a.wrapping_sub(im);
        cpu.regs.r[rd] = r;
        if !cpu.it_pred {
            let _ = sub_flags(cpu, a, im, 1);
        }
        adv(cpu, pc, 2);
        return true;
    }
    // MOVS/CMP/ADDS/SUBS imm8
    if o & 0xF800 == 0x2000 {
        let rd = ((o >> 8) & 7) as usize;
        cpu.regs.r[rd] = o & 0xFF;
        // Predicated (in-IT) T1 MOVS preserves flags (matches Unicorn and
        // GCC's expectation: D_PageTicker's `itt lt; movlt; strlt` needs N
        // live for strlt; clobbering it hangs the title forever). Bare movs
        // still sets N/Z (V cleared, C preserved).
        if !cpu.it_pred {
            nz(cpu, o & 0xFF);
            cpu.regs.xpsr &= !0x10000000;
        }
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0x2800 {
        // CMP imm8: one of the three flag-setting exceptions inside IT.
        let rn = ((o >> 8) & 7) as usize;
        sub_flags(cpu, rr(cpu, rn, pc), o & 0xFF, 1);
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0x3000 {
        // ADDS imm8 (preserves inside IT — only CMP/CMN/TST set flags there).
        let rd = ((o >> 8) & 7) as usize;
        let a = rr(cpu, rd, pc);
        let r = a.wrapping_add(o & 0xFF);
        cpu.regs.r[rd] = r;
        if !cpu.it_pred {
            let _ = add_flags(cpu, a, o & 0xFF, 0);
        }
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0x3800 {
        // SUBS imm8 likewise.
        let rd = ((o >> 8) & 7) as usize;
        let a = rr(cpu, rd, pc);
        let r = a.wrapping_sub(o & 0xFF);
        cpu.regs.r[rd] = r;
        if !cpu.it_pred {
            let _ = sub_flags(cpu, a, o & 0xFF, 1);
        }
        adv(cpu, pc, 2);
        return true;
    }
    // ALU ops (16-bit data-processing: flag-setting outside IT, but
    // inside an IT block only CMP/CMN/TST set flags — everything else
    // preserves. ARM ARM: "16-bit instructions in the IT block, other
    // than CMP, CMN and TST, do not set the condition flags". So each
    // writeback arm computes + stores unconditionally and only calls
    // the flag setter when !it_pred.)
    if o & 0xFC00 == 0x4000 {
        let sop = (o >> 6) & 0xF;
        let (rs, rd) = (((o >> 3) & 7) as usize, (o & 7) as usize);
        let a = rr(cpu, rd, pc);
        let b = rr(cpu, rs, pc);
        let ip = cpu.it_pred;
        match sop {
            0 => {
                let r = a & b;
                cpu.regs.r[rd] = r;
                if !ip {
                    nz(cpu, r);
                }
            }
            1 => {
                let r = a ^ b;
                cpu.regs.r[rd] = r;
                if !ip {
                    nz(cpu, r);
                }
            }
            2 => {
                let (r, co) = shift_op(a, 0, b & 0xFF, carry(cpu), true);
                cpu.regs.r[rd] = r;
                if !ip {
                    nz(cpu, r);
                    cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
                }
            }
            3 => {
                let (r, co) = shift_op(a, 1, b & 0xFF, carry(cpu), true);
                cpu.regs.r[rd] = r;
                if !ip {
                    nz(cpu, r);
                    cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
                }
            }
            4 => {
                let (r, co) = shift_op(a, 2, b & 0xFF, carry(cpu), true);
                cpu.regs.r[rd] = r;
                if !ip {
                    nz(cpu, r);
                    cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
                }
            }
            5 => {
                // ADC: a + b + carry. Writeback always; flags only outside IT.
                let ci = carry(cpu);
                let r = a.wrapping_add(b).wrapping_add(ci);
                cpu.regs.r[rd] = r;
                if !ip {
                    let _ = add_flags(cpu, a, b, ci);
                }
            }
            6 => {
                // SBC: a - b - !carry. Same split.
                let ci = carry(cpu);
                let r = a.wrapping_sub(b).wrapping_sub(1 - ci);
                cpu.regs.r[rd] = r;
                if !ip {
                    let _ = sub_flags(cpu, a, b, ci);
                }
            }
            7 => {
                let (r, co) = shift_op(a, 3, b & 0xFF, carry(cpu), true);
                cpu.regs.r[rd] = r;
                if !ip {
                    nz(cpu, r);
                    cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
                }
            }
            8 => {
                // TST (test, no writeback): N/Z from Rd&Rs, Rd
                // preserved, C/V untouched (nz() only writes N/Z).
                nz(cpu, a & b);
            }
            9 => {
                // RSB (negate): Rd = 0 - Rs. Writeback always; flags only outside IT.
                let r = (0u32).wrapping_sub(b);
                cpu.regs.r[rd] = r;
                if !ip {
                    let _ = sub_flags(cpu, 0, b, 1);
                }
            }
            10 => {
                // CMP: one of the three flag-setting exceptions inside IT.
                sub_flags(cpu, a, b, 1);
            }
            11 => {
                // CMN: likewise always sets flags.
                add_flags(cpu, a, b, 0);
            }
            12 => {
                let r = a | b;
                cpu.regs.r[rd] = r;
                if !ip {
                    nz(cpu, r);
                }
            }
            13 => {
                let r = a.wrapping_mul(b);
                cpu.regs.r[rd] = r;
                if !ip {
                    nz(cpu, r);
                }
            }
            14 => {
                let r = a & !b;
                cpu.regs.r[rd] = r;
                if !ip {
                    nz(cpu, r);
                }
            }
            _ => {
                let r = !b;
                cpu.regs.r[rd] = r;
                if !ip {
                    nz(cpu, r);
                }
            }
        }
        adv(cpu, pc, 2);
        return true;
    }
    // high-register ops + BX/BLX (op select is bits[9:8])
    if o & 0xFC00 == 0x4400 {
        let h = (o >> 8) & 3;
        let rs = ((o >> 3) & 0xF) as usize;
        let rd = ((o & 7) | ((o >> 4) & 8)) as usize;
        match h {
            0 => {
                let r = rr(cpu, rd, pc).wrapping_add(rr(cpu, rs, pc));
                if rd == 15 {
                    return branch_k(cpu, sys, mem, r, pc, op, 0, 2, BR_ALU);
                }
                cpu.regs.r[rd] = r;
            }
            1 => {
                sub_flags(cpu, rr(cpu, rd, pc), rr(cpu, rs, pc), 1);
            }
            2 => {
                let v = rr(cpu, rs, pc);
                if rd == 15 {
                    return branch_k(cpu, sys, mem, v, pc, op, 0, 2, BR_ALU);
                }
                cpu.regs.r[rd] = v;
            }
            _ => {
                // BXNS/BLXNS (hw[2:0]==100): UNDEFINED without the
                // Security Extension (rsemu v8m tier shape); under
                // TrustZone a Secure-state branch to NS (rsemu bxns,
                // MIT), UNDEFINED from NS state. ARMv7-M keeps BX/BLX
                // on the same bits, bit7 = link.
                if cpu.v8m && o & 7 == 4 {
                    if !cpu.tz || !cpu.secure {
                        return fault(cpu, sys, mem, pc, op, 0, 2);
                    }
                    let t = rr(cpu, rs, pc);
                    return cpu.bxns(sys, mem, o & 0x80 != 0, t, pc);
                }
                let t = rr(cpu, rs, pc);
                if o & 0x80 != 0 {
                    // BLX reg: LR = next addr; even target faults
                    // INVSTATE at fetch (BXWritePC), LR already set.
                    cpu.regs.r[14] = (pc + 2) | 1;
                }
                return branch_k(cpu, sys, mem, t, pc, op, 0, 2, BR_BX);
            }
        }
        adv(cpu, pc, 2);
        return true;
    }
    // LDR literal
    if o & 0xF800 == 0x4800 {
        let rt = ((o >> 8) & 7) as usize;
        let base = (pc + 4) & !3;
        cpu.regs.r[rt] = mem.read32(base.wrapping_add((o & 0xFF) * 4));
        adv(cpu, pc, 2);
        return true;
    }
    // STR/LDR register-offset (class is op[11:9]; Ro=op[8:6], Rn=op[5:3], Rt=op[2:0])
    if o & 0xF000 == 0x5000 {
        let (ro, rn, rt) = (((o >> 6) & 7) as usize, ((o >> 3) & 7) as usize, (o & 7) as usize);
        let addr = rr(cpu, rn, pc).wrapping_add(rr(cpu, ro, pc));
        match (o >> 9) & 7 {
            0 => mem.write32(addr, rr(cpu, rt, pc)),
            1 => mem.write16(addr, (rr(cpu, rt, pc) & 0xFFFF) as u16),
            2 => mem.write8(addr, (rr(cpu, rt, pc) & 0xFF) as u8),
            3 => {
                let v = mem.read8(addr) as u32;
                cpu.regs.r[rt] = sx(v, 8);
            }
            4 => cpu.regs.r[rt] = mem.read32(addr),
            5 => cpu.regs.r[rt] = mem.read16(addr) as u32,
            6 => cpu.regs.r[rt] = mem.read8(addr) as u32,
            _ => {
                let v = mem.read16(addr) as u32;
                cpu.regs.r[rt] = sx(v, 16);
            }
        }
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0x6000 {
        let (rn, rt) = (((o >> 3) & 7) as usize, (o & 7) as usize);
        let addr = rr(cpu, rn, pc).wrapping_add(((o >> 6) & 0x1F) * 4);
        mem.write32(addr, rr(cpu, rt, pc));
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0x6800 {
        let (rn, rt) = (((o >> 3) & 7) as usize, (o & 7) as usize);
        let addr = rr(cpu, rn, pc).wrapping_add(((o >> 6) & 0x1F) * 4);
        cpu.regs.r[rt] = mem.read32(addr);
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0x7000 {
        let (rn, rt) = (((o >> 3) & 7) as usize, (o & 7) as usize);
        let addr = rr(cpu, rn, pc).wrapping_add((o >> 6) & 0x1F);
        mem.write8(addr, (rr(cpu, rt, pc) & 0xFF) as u8);
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0x7800 {
        let (rn, rt) = (((o >> 3) & 7) as usize, (o & 7) as usize);
        let addr = rr(cpu, rn, pc).wrapping_add((o >> 6) & 0x1F);
        cpu.regs.r[rt] = mem.read8(addr) as u32;
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0x8000 {
        let (rn, rt) = (((o >> 3) & 7) as usize, (o & 7) as usize);
        let addr = rr(cpu, rn, pc).wrapping_add(((o >> 6) & 0x1F) * 2);
        mem.write16(addr, (rr(cpu, rt, pc) & 0xFFFF) as u16);
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0x8800 {
        let (rn, rt) = (((o >> 3) & 7) as usize, (o & 7) as usize);
        let addr = rr(cpu, rn, pc).wrapping_add(((o >> 6) & 0x1F) * 2);
        cpu.regs.r[rt] = mem.read16(addr) as u32;
        adv(cpu, pc, 2);
        return true;
    }
    // SP-relative + ADR
    if o & 0xF800 == 0x9000 {
        let rt = ((o >> 8) & 7) as usize;
        mem.write32(cpu.regs.r[13].wrapping_add((o & 0xFF) * 4), rr(cpu, rt, pc));
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0x9800 {
        let rt = ((o >> 8) & 7) as usize;
        cpu.regs.r[rt] = mem.read32(cpu.regs.r[13].wrapping_add((o & 0xFF) * 4));
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0xA000 {
        let rd = ((o >> 8) & 7) as usize;
        cpu.regs.r[rd] = ((pc + 4) & !3).wrapping_add((o & 0xFF) * 4);
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0xA800 {
        let rd = ((o >> 8) & 7) as usize;
        cpu.regs.r[rd] = cpu.regs.r[13].wrapping_add((o & 0xFF) * 4);
        adv(cpu, pc, 2);
        return true;
    }
    // ADD/SUB SP imm (1011_0000_0/1_xxxxxxx)
    if o & 0xFF00 == 0xB000 {
        let im = (o & 0x7F) * 4;
        let new_sp = if o & 0x80 == 0 {
            cpu.regs.r[13].wrapping_add(im)
        } else {
            cpu.regs.r[13].wrapping_sub(im)
        };
        // ARMv8-M stack limit: the write is refused (SP unchanged,
        // STKOF) when it would cross below the limit.
        if cpu.sp_violates(sys, new_sp) {
            return stkof_fault(cpu, sys, mem);
        }
        cpu.regs.r[13] = new_sp;
        adv(cpu, pc, 2);
        return true;
    }
    // SXTH/SXTB/UXTH/UXTB (B200-B2FF)
    if o & 0xFF00 == 0xB200 {
        let (rs, rd) = (((o >> 3) & 7) as usize, (o & 7) as usize);
        let v = rr(cpu, rs, pc);
        cpu.regs.r[rd] = match (o >> 6) & 3 {
            0 => sx(v & 0xFFFF, 16),
            1 => sx(v & 0xFF, 8),
            2 => v & 0xFFFF,
            _ => v & 0xFF,
        };
        adv(cpu, pc, 2);
        return true;
    }
    // CPS (PRIMASK/FAULTMASK). Bit 4 is the value (id=1/ie=0), bit 0 the
    // target (i=PRIMASK/f=FAULTMASK): cpsid f is B673, cpsie i is B662.
    // SETEND faults (never emitted by firmware).
    if o & 0xFF00 == 0xB600 {
        if o & 0x20 != 0 {
            let v = (o >> 4) & 1;
            if o & 1 != 0 {
                // ARMv6-M has no FAULTMASK: cpsid/cpsie f is undefined.
                if cpu.m0_strict {
                    return fault(cpu, sys, mem, pc, op, 0, 2);
                }
                cpu.regs.faultmask = v != 0;
            } else {
                cpu.regs.primask = v;
            }
            adv(cpu, pc, 2);
            return true;
        }
        return fault(cpu, sys, mem, pc, op, 0, 2);
    }
    // PUSH / POP
    if o & 0xFE00 == 0xB400 {
        let list = o & 0xFF;
        let nl = list.count_ones() + if o & 0x100 != 0 { 1 } else { 0 };
        let mut sp = cpu.regs.r[13].wrapping_sub(nl * 4);
        // ARMv8-M: checked before any store below the limit is made.
        if cpu.sp_violates(sys, sp) {
            return stkof_fault(cpu, sys, mem);
        }
        let orig_sp = cpu.regs.r[13];
        let fseq = crate::system::fault_seq();
        cpu.regs.r[13] = sp;
        for i in 0..8 {
            if (list >> i) & 1 == 1 {
                mem.write32(sp, cpu.regs.r[i as usize]);
                if fault_since(fseq) {
                    // Partial push: committed stores stand, SP restored.
                    cpu.regs.r[13] = orig_sp;
                    return true;
                }
                sp += 4;
            }
        }
        if o & 0x100 != 0 {
            mem.write32(sp, cpu.regs.r[14]);
            if fault_since(fseq) {
                cpu.regs.r[13] = orig_sp;
                return true;
            }
        }
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xFE00 == 0xBC00 {
        let list = o & 0xFF;
        let topc = o & 0x100 != 0;
        let mut sp = cpu.regs.r[13];
        let orig_sp = sp;
        let fseq = crate::system::fault_seq();
        for i in 0..8 {
            if (list >> i) & 1 == 1 {
                let v = mem.read32(sp);
                if fault_since(fseq) {
                    return true; // faulting Rd unwritten, SP untouched
                }
                cpu.regs.r[i as usize] = v;
                sp += 4;
            }
        }
        cpu.regs.r[13] = sp.wrapping_add(if topc { 4 } else { 0 });
        if topc {
            let t = mem.read32(sp);
            if fault_since(fseq) {
                cpu.regs.r[13] = orig_sp; // base restored (B1.5.10)
                return true;
            }
            return branch_k(cpu, sys, mem, t, pc, op, 0, 2, BR_BX);
        }
        adv(cpu, pc, 2);
        return true;
    }
    // REV / REV16 / REVSH (BA00-BAFF, op is bits[7:6])
    if o & 0xFF00 == 0xBA00 {
        let (rs, rd) = (((o >> 3) & 7) as usize, (o & 7) as usize);
        let v = rr(cpu, rs, pc);
        cpu.regs.r[rd] = match (o >> 6) & 3 {
            0 => v.swap_bytes(),
            1 => {
                ((v & 0xFF) << 8)
                    | ((v >> 8) & 0xFF)
                    | ((v & 0xFF0000) << 8)
                    | ((v & 0xFF000000) >> 8)
            }
            3 => sx(((v & 0xFF) << 8) | ((v >> 8) & 0xFF), 16),
            _ => return fault(cpu, sys, mem, pc, op, 0, 2),
        };
        adv(cpu, pc, 2);
        return true;
    }
    // BKPT: stays a loud fault (debug breakpoints; no firmware here uses them
    // for control flow — FreeRTOS configASSERT loops, it doesn't trap).
    if o & 0xFF00 == 0xBE00 {
        return fault(cpu, sys, mem, pc, op, 0, 2);
    }
    // SVC: synchronous exception. With delivery on, raise it through the
    // priority gate (an SVC that cannot preempt escalates to HardFault,
    // silicon rule); otherwise loud fault (polling firmware never SVCs,
    // so hitting one is a bug worth surfacing).
    if o & 0xFF00 == 0xDF00 {
        if !cpu.deliver_irqs {
            return fault(cpu, sys, mem, pc, op, 0, 2);
        }
        // Diagnostic outcome at the fmuv3 exit-from-isr trampoline svc
        // (snapshot itself is taken at the exec16 head, pre-it_ok).
        let tramp_diag = pc == 0x0800_5466;
        adv(cpu, pc, 2);
        cpu.raise_sync(sys, mem, -5);
        if tramp_diag {
            cpu.dbg_svc_tramp[7] = (cpu.ipsr == 11) as u32;
            cpu.dbg_svc_tramp[8] = cpu.fault.is_some() as u32;
        }
        return cpu.fault.is_none();
    }
    if o & 0xFF00 == 0xDE00 {
        return fault(cpu, sys, mem, pc, op, 0, 2);
    }
    // CBZ / CBNZ (base pc+4; offset is imm5*2 + op[9]*64, GAS-verified)
    if o & 0xF500 == 0xB100 {
        // CBZ/CBNZ are ARMv7-M (Thumb-2) only — GAS rejects them for
        // cortex-m0plus. In strict mode the encoding is undefined.
        if cpu.m0_strict {
            return fault(cpu, sys, mem, pc, op, 0, 2);
        }
        let nz = ((o >> 3) & 0x1F) * 2 + ((o >> 9) & 1) * 64;
        let rn = (o & 7) as usize;
        let take = if o & 0x800 == 0 {
            rr(cpu, rn, pc) == 0
        } else {
            rr(cpu, rn, pc) != 0
        };
        if take {
            return branch(cpu, sys, mem, (pc.wrapping_add(4).wrapping_add(nz)) | 1, pc, op, 0, 2);
        }
        adv(cpu, pc, 2);
        return true;
    }
    // hints + IT
    if o & 0xFF00 == 0xBF00 {
        if op == 0xBF00 {
            adv(cpu, pc, 2);
            return true;
        }
        // WFI: with delivery on, halt until an interrupt is pending
        // (JS advances virtual time and wakes us). The instruction is
        // complete at halt, so on wake we resume AFTER it. Without
        // delivery this is a plain nop (polling path).
        if op == 0xBF30 {
            adv(cpu, pc, 2);
            if cpu.deliver_irqs {
                // A pending exception that could preempt right now means no
                // sleep (it is taken on the next run-loop iteration instead).
                if cpu.select_pending_for_sleep(sys) {
                    cpu.sleeping = true;
                }
            }
            return true;
        }
        // WFE: like WFI, but a registered event (SEV, or a recent exception
        // entry/return) means clear-and-continue with no sleep. SEVONPEND
        // (SCR bit 4) additionally wakes on any enabled-pending exception,
        // even one that could never be entered from here.
        if op == 0xBF20 {
            adv(cpu, pc, 2);
            if cpu.deliver_irqs {
                if cpu.event_register {
                    cpu.event_register = false;
                } else {
                    let sevonpend = sys.p.read(sys, 0xE000ED10, 4) & (1 << 4) != 0;
                    let pending_wake =
                        sevonpend && cpu.nvic_cell(sys).borrow().has_pending();
                    if !pending_wake && cpu.select_pending_for_sleep(sys) {
                        cpu.sleeping = true;
                    }
                }
            }
            return true;
        }
        // SEV: set the event register (a following WFE clears it and skips
        // sleep; single core, so there is no cross-core event to send).
        if op == 0xBF40 {
            adv(cpu, pc, 2);
            cpu.event_register = true;
            return true;
        }
        // YIELD/WFE/WFI/SEV/SEVL(/other reserved hints): no-op for the
        // polling firmware the wasm core runs today.
        if o & 0x0F == 0 && (o & 0xF0) <= 0x50 {
            adv(cpu, pc, 2);
            return true;
        }
        if o & 0x0F == 0 {
            return fault(cpu, sys, mem, pc, op, 0, 2);
        }
        cpu.it_cond = ((o >> 4) & 0xF) as u8;
        cpu.it_mask = (o & 0xF) as u8;
        cpu.it_n = 4 - cpu.it_mask.trailing_zeros() as u8;
        cpu.it_idx = 0;
        sync_it_xpsr(cpu);
        adv(cpu, pc, 2);
        return true;
    }
    // STMIA / LDMIA
    if o & 0xF800 == 0xC000 {
        let rn = ((o >> 8) & 7) as usize;
        let list = o & 0xFF;
        let mut a = rr(cpu, rn, pc);
        let fseq = crate::system::fault_seq();
        for i in 0..8 {
            if (list >> i) & 1 == 1 {
                mem.write32(a, cpu.regs.r[i as usize]);
                if fault_since(fseq) {
                    return true; // committed stores stand, no writeback
                }
                a += 4;
            }
        }
        // T1 STM always writes back (Rn==PC excluded by construction)
        cpu.regs.r[rn] = a;
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0xC800 {
        let rn = ((o >> 8) & 7) as usize;
        let list = o & 0xFF;
        let mut a = cpu.regs.r[rn];
        let fseq = crate::system::fault_seq();
        for i in 0..8 {
            if (list >> i) & 1 == 1 {
                let v = mem.read32(a);
                if fault_since(fseq) {
                    return true; // faulting Rd unwritten, no writeback
                }
                cpu.regs.r[i as usize] = v;
                a += 4;
            }
        }
        if (list >> rn) & 1 == 0 {
            cpu.regs.r[rn] = a;
        }
        adv(cpu, pc, 2);
        return true;
    }
    // B.cond / B (base is pc+4: Thumb PC reads as addr+4)
    if o & 0xF000 == 0xD000 {
        let cc = (o >> 8) & 0xF;
        let imm = sx(((o & 0xFF) << 1) as u32, 9);
        if cond_ok(cpu, cc) {
            return branch(cpu, sys, mem, (pc.wrapping_add(4).wrapping_add(imm)) | 1, pc, op, 0, 2);
        }
        adv(cpu, pc, 2);
        return true;
    }
    if o & 0xF800 == 0xE000 {
        let imm = sx(((o & 0x7FF) << 1) as u32, 12);
        return branch(cpu, sys, mem, (pc.wrapping_add(4).wrapping_add(imm)) | 1, pc, op, 0, 2);
    }
    fault(cpu, sys, mem, pc, op, 0, 2)
}

// Apply a data-processing ALU op. Returns Some(writeback value) or None for
// test ops (TST/TEQ/CMP/CMN: S=1 and Rd=15). Flags set iff `s`.
fn alu_op(
    cpu: &mut Cpu,
    op: u32,
    s: bool,
    a: u32,
    b: u32,
    ci: u32,
    co: u32,
    rd_is_test: bool,
) -> Option<u32> {
    match op {
        0 => {
            let r = a & b;
            if s {
                nz(cpu, r);
                cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
            }
            if rd_is_test {
                None
            } else {
                Some(r)
            }
        }
        1 => {
            let r = a & !b;
            if s {
                nz(cpu, r);
                cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
            }
            Some(r)
        }
        2 => {
            let r = a | b;
            if s {
                nz(cpu, r);
                cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
            }
            Some(r)
        }
        3 => {
            let r = a | !b;
            if s {
                nz(cpu, r);
                cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
            }
            Some(r)
        }
        4 => {
            let r = a ^ b;
            if s {
                nz(cpu, r);
                cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
            }
            if rd_is_test {
                None
            } else {
                Some(r)
            }
        }
        8 => {
            let r = if s {
                add_flags(cpu, a, b, 0)
            } else {
                a.wrapping_add(b)
            };
            if rd_is_test {
                None
            } else {
                Some(r)
            }
        }
        10 => {
            // ADC: a + b + carry
            let r = if s {
                add_flags(cpu, a, b, ci)
            } else {
                a.wrapping_add(b).wrapping_add(ci)
            };
            Some(r)
        }
        11 => {
            // SBC: a - b - !carry
            let r = if s {
                sub_flags(cpu, a, b, ci)
            } else {
                a.wrapping_sub(b).wrapping_sub(1 - ci)
            };
            Some(r)
        }
        13 => {
            let r = if s {
                sub_flags(cpu, a, b, 1)
            } else {
                a.wrapping_sub(b)
            };
            if rd_is_test {
                None
            } else {
                Some(r)
            }
        }
        14 => {
            // RSB: b - a... note operand order: RSB Rd,Rn,op2 = op2 - Rn.
            // Callers pass (a=Rn, b=op2) so RSB must compute b-a.
            let r = if s {
                sub_flags(cpu, b, a, 1)
            } else {
                b.wrapping_sub(a)
            };
            Some(r)
        }
        _ => {
            // 5,6,7,9,12,15 are unallocated in the integer subset
            let _ = co;
            None // caller turns this into a fault via a flag; see below
        }
    }
}

/// Cortex-M3 strict gate: true for encodings the ARMv7-M base profile
/// (no DSP extension, no VFP) leaves undefined but the M4F decoder
/// executes — see the call site in `exec32` for the family list.
fn m3_unsupported(o1: u32, o2: u32) -> bool {
    // VFP coprocessor space (vldm/vstm/vmrs/vmov/MCR/MRC live here in
    // the decoder) + the FE00 rounding-VCVT space.
    if (0xEC00..=0xEFFF).contains(&o1) || (o1 & 0xFF00) == 0xFE00 {
        return true;
    }
    // NOTE: TBB/TBH (E8D0|Rn + F000/F010) are ARMv7-M instructions and
    // stay legal under m3_strict (GNU as -mcpu=cortex-m3 accepts them,
    // rsemu v7m exec.rs TableBranch; an earlier "M4-only" reading was
    // wrong and HardFaulted real F100/F103 guests at their jump tables).
    // FB multiply space: DSP-extension ops 1-4 wholesale; op 12 only
    // the SMLALD sub-form (sub==0xC; plain SMLAL stays legal); op 13
    // only the non-SDIV shape (SMLSLD; the F:F shape is SDIV).
    if (o1 & 0xFF00) == 0xFB00 {
        return match (o1 >> 4) & 0xF {
            1 | 2 | 3 | 4 => true,
            12 => ((o2 >> 4) & 0xF) == 0xC,
            13 => (o2 & 0xF0F0) != 0xF0F0,
            _ => false,
        };
    }
    // SSAT16/USAT16 (op 10010/11010 with imm3:imm2 shift == 0) are
    // ARMv7E-M DSP-extension only; on ARMv7-M the SSAT/USAT decode
    // (sh=1, shift=0, !HaveDSPExt) is UNDEFINED (DDI0403E A7-415).
    let sh = (((o2 >> 12) & 0x7) << 2) | ((o2 >> 6) & 0x3);
    if o2 < 0x8000 && sh == 0 && ((o1 & 0xFFE0) == 0xF320 || (o1 & 0xFFF0) == 0xF3A0) {
        return true;
    }
    false
}

// ---- ARMv8.1-M Helium (MVE) integer core (S7b phase 1) ----
// Spec: DDI0553 MVE chapter (VPR/VPST/VCTP predication, VLDR/VSTR,
// VDUP, vector 2-operand + scalar integer ops). Encoding ground
// truth: clang -mcpu=cortex-m55 probes in
// .pw-scratch/helium_s7b/probes (p1/p2/p3.s) cross-checked against
// the QEMU mve.decode patterns (spec-oracle only; code original).
// Semantics follow the ARM pseudocode GetCurInstrBeat / AdvanceVPT
// and the saturating-op definitions. v8m-gated: with v8m off no
// shape below is claimed and every encoding keeps its pre-S7b
// fate bit-identically. The claim is exact-shape and runs ahead
// of the FPU arm (MVE shares the EC/ED/EE/EF coprocessor space;
// §25 lesson). Deferred until the AE3 trace reaches them (loud
// fault via fallthrough): gather/scatter, deinterleave, horizontal
// reductions. Phase 2 (2026-12-14) landed: immediate-shift
// narrowing/widening (VSHRN/VQSHRN/VRSHRN/VQRSHRN/VSHRUN/VQSHRUN/
// VRHUN-forms + VMOVLB/LT/VSHLLB/T), VSLI/VSRI insert shifts,
// VMULLB/T long multiply, VFMA.f32 vector, VCVT vector (f32<->int),
// VMOV lane<-GP. VMOV register (q,q) was already the Logic ORR alias.
const FPSCR_QC: u32 = 1 << 27;

fn mve_elem_mask(cpu: &Cpu) -> u16 {
    let vpr = cpu.regs.vpr;
    let mut mask = (vpr & 0xFFFF) as u16;
    if vpr & 0xF_0000 == 0 {
        mask |= 0x00FF;
    }
    if vpr & 0xF0_0000 == 0 {
        mask |= 0xFF00;
    }
    // Tail predication (DLSTP/WLSTP): in the last iteration
    // (LR <= VLMAX(dt)) only the low LR*esize predicate bits live.
    if let Some(dt) = cpu.tail_dt {
        let vlmax = 1u32 << (4 - dt as u32);
        if cpu.regs.r[14] <= vlmax {
            let masklen = ((cpu.regs.r[14] << dt) & 0xFFFF).min(16);
            mask &= if masklen == 0 { 0 } else { ((1u32 << masklen) - 1) as u16 };
        }
    }
    mask
}

fn mve_advance_vpt(cpu: &mut Cpu) {
    let mut vpr = cpu.regs.vpr;
    let mask01 = (vpr >> 16) & 0xF;
    let mask23 = (vpr >> 20) & 0xF;
    if mask01 == 0 && mask23 == 0 {
        return;
    }
    // Atomic execution: every beat executed, so invert per the
    // beat masks (a mask field <= 8 means its half does not invert)
    // and shift both fields left (beat 1 and beat 3 always run).
    let mut inv: u32 = 0xFFFF;
    if mask01 <= 8 {
        inv &= !0xFF;
    }
    if mask23 <= 8 {
        inv &= !0xFF00;
    }
    vpr ^= inv;
    vpr = (vpr & !(0xFu32 << 16)) | (((mask01 << 1) & 0xF) << 16);
    vpr = (vpr & !(0xFu32 << 20)) | (((mask23 << 1) & 0xF) << 20);
    cpu.regs.vpr = vpr;
}

/// CP10/CP11 access gate for MVE (mirrors the FPU arm): full
/// CPACR + FPEXC.EN + FPCCR.USER, else the NOCP UsageFault ladder.
/// Returns Some(result) when the caller must return immediately.
fn mve_gate(cpu: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory, pc: u32, op1: u16, op2: u16) -> Option<bool> {
    let (cpacr_ok, fpexc_en, fpccr_user) = sys.p.fpu_gate_fast();
    let user_ok = crate::system::current_privileged() || fpccr_user;
    if !cpacr_ok || !fpexc_en || !user_ok {
        let cfsr = sys.p.read(sys, 0xE000ED28, 4);
        sys.p.write(sys, 0xE000ED28, 4, cfsr | 0x0008_0000);
        if !cpu.deliver_irqs {
            return Some(fault(cpu, sys, mem, pc, op1, op2, 4));
        }
        adv(cpu, pc, 4);
        let target = if sys.p.read(sys, 0xE000ED24, 4) & (1 << 18) != 0 { -10 } else { -13 };
        cpu.raise_sync(sys, mem, target);
        return Some(cpu.fault.is_none());
    }
    None
}

/// Lazy FP stacking completion (shared by the FPU arm and MVE):
/// stacks S0-S15 (+FPSCR) into the FPCAR frame on first FP/MVE use
/// in handler mode. Returns true when an MLSPERR fault latched
/// (caller returns fault()).
fn fp_lazy_complete(cpu: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory, pc: u32, op1: u16, op2: u16) -> bool {
    if cpu.ipsr == 0 {
        return false;
    }
    let fpccr = sys.p.read(sys, 0xE000EF34, 4);
    if fpccr & 1 == 0 {
        return false;
    }
    let fpcar = sys.p.read(sys, 0xE000EF38, 4);
    let vlstm = cpu.exc_stack.last().map_or(false, |e| e.fp_size == 168);
    if crate::system::is_mpu_enabled()
        && sys.p.mpu_check(fpcar, if vlstm { 128 } else { 64 }, true, false).is_some()
    {
        crate::system::latch_memmanage_fault(sys, 1 << 5, None);
        let _ = (pc, op1, op2);
        return true;
    }
    for i in 0..16 {
        mem.write32(fpcar.wrapping_add(4 * i as u32), cpu.regs.s[i]);
    }
    if vlstm {
        for i in 16..32 {
            mem.write32(fpcar.wrapping_add(0x48 + 4 * (i as u32 - 16)), cpu.regs.s[i]);
        }
        for i in 0..32 {
            cpu.regs.s[i] = 0;
        }
        cpu.regs.fpscr = 0;
    }
    sys.p.write(sys, 0xE000EF34, 4, fpccr & !1);
    false
}

#[derive(Clone, Copy)]
enum MveKind {
    LdSt { load: bool, widening: bool, p: bool, a: bool, w: bool, rn: usize, qd: usize, imm: u32, esize: usize, msize: usize, signed: bool },
    Vdup { qd: usize, rt: usize, esize: usize },
    Vimm { qd: usize, imm8: u32, cmode: u32, op: bool },
    Vmov2Gp { to_gp: bool, qd: usize, rt: usize, rt2: usize, idx: usize },
    Logic { op: u8, qd: usize, qn: usize, qm: usize },
    Arith { op: u8, unsigned: bool, sz: usize, qd: usize, qn: usize, qm: usize },
    ShiftVec { sat: bool, round: bool, signed: bool, sz: usize, qd: usize, qsrc: usize, qshift: usize },
    Scalar { op: u8, sz: usize, qd: usize, qn: usize, rm: usize },
    Vcmp { cond: u32, sz: usize, scalar: bool, qn: usize, qm_rm: u32, mask: u32 },
    Vpsel { qd: usize, qn: usize, qm: usize },
    Vpst { mask: u32 },
    Vpnot,
    VmrsP0 { rt: usize },
    VmrsVpr { rt: usize },
    VmsrP0 { rt: usize },
    VmsrVpr { rt: usize },
    Misc1 { op: u8, sz: usize, qd: usize, qm: usize },
    // Phase 2: imm6 = bits21:16, shift already decoded (see decode).
    NarrowImm { mode: u8, top: bool, shift: u32, srcbits: u32, qd: usize, qm: usize },
    WidenImm { unsigned: bool, top: bool, shift: u32, srcbits: u32, qd: usize, qm: usize },
    ShiftIns { left: bool, esize: usize, shift: u32, qd: usize, qm: usize },
    Vmull { unsigned: bool, top: bool, sz: usize, qd: usize, qn: usize, qm: usize },
    VfmaVec { qd: usize, qn: usize, qm: usize },
    VcvtVec { to_f32: bool, unsigned: bool, qd: usize, qm: usize },
    VmovLane { to_gp: bool, qd: usize, rt: usize, esize: usize, idx: usize },
    // Phase 3 (2026-12-14): reductions, structure/gather load-store,
    // complex FP, narrowing moves, VIDUP/VSHLC, FP vector arith.
    StructLdSt { load: bool, n: usize, lane: usize, w: bool, rn: usize, qd: usize, esize: usize },
    Gather { load: bool, rn: usize, qd: usize, qm: usize, esize: usize, msize: usize, signed: bool, uxtw: bool },
    // Vector-base immediate scatter/gather (VLDRW/VSTRW/VLDRD/VSTRD
    // sg_imm): addr[e] = Qm[e] + offset; w writes addr back per lane.
    SgImm { load: bool, w: bool, qd: usize, qm: usize, offset: i32, esize: usize },
    // FP scalar-by-GP (.F32 only): op 0 mul, 1 fma, 2 fmas, 3 add, 4 sub.
    FpScalar { op: u8, qd: usize, qn: usize, rm: usize },
    FpCmpScalar { cond: u32, qn: usize, rm: usize, mask: u32 },
    ShlScalar { sat: bool, round: bool, signed: bool, sz: usize, qda: usize, rm: usize },
    Reduce { acc: bool, mul: bool, minmax: i8, unsigned: bool, esize: usize, rd: usize, qa: usize, qb: usize },
    ComplexFp { op: u8, rot: u8, qd: usize, qn: usize, qm: usize },
    FpArith { op: u8, qd: usize, qn: usize, qm: usize },
    NarrowMove { mode: u8, top: bool, dst_esize: usize, qd: usize, qm: usize },
    Vidup { dec: bool, qd: usize, rt: usize, esize: usize, code: u32 },
    Viwdup { dec: bool, qd: usize, rn: usize, rm: usize, esize: usize, code: u32 },
    Vshlc { qd: usize, rt: usize, imm: u32 },
    ImmShift { left: bool, round: bool, signed: bool, esize: usize, amt: u32, qd: usize, qm: usize },
    FpMaxNm { min: bool, qd: usize, qn: usize, qm: usize },
    FpNeg { qd: usize, qm: usize },
    // VRINTA/N/P/M/Z/X.F32 vector (mode: 0=A ties-away, 1=N ties-even,
    // 2=P +inf, 3=M -inf, 4=Z trunc, 5=X FPSCR-mode+IXC).
    VrintVec { mode: u8, qd: usize, qm: usize },
}

fn mve_decode(i: u32) -> Option<MveKind> {
    let b = |bit: u32| (i >> bit) & 1;
    let qd = ((((i >> 22) & 1) << 3) | ((i >> 13) & 7)) as usize;
    let qn = ((((i >> 7) & 1) << 3) | ((i >> 17) & 7)) as usize;
    let qm = ((((i >> 5) & 1) << 3) | ((i >> 1) & 7)) as usize;
    let sz = ((i >> 20) & 3) as usize;
    let u28 = b(28) == 1;
    // VMRS/VMSR P0 / VPR (exact o1 + op2lo 0xA10 shape).
    let o1 = (i >> 16) as u16;
    let o2 = (i & 0xFFFF) as u16;
    if matches!(o1, 0xEEFD | 0xEEFC | 0xEEED | 0xEEEC) && (o2 & 0x00FF) == 0x10 && ((o2 >> 8) & 0xF) == 0xA {
        let rt = ((o2 >> 12) & 0xF) as usize;
        if rt != 15 {
            return Some(match o1 {
                0xEEFD => MveKind::VmrsP0 { rt },
                0xEEFC => MveKind::VmrsVpr { rt },
                0xEEED => MveKind::VmsrP0 { rt },
                _ => MveKind::VmsrVpr { rt },
            });
        }
        return None;
    }
    // VPST / VPNOT / VCMP / VPSEL (FE space).
    if (i >> 24) == 0xFE && b(23) == 0 && b(16) == 1 && ((i >> 8) & 0xF) == 0xF {
        let mask = ((b(22) << 3) | ((i >> 13) & 7)) as u32;
        if sz == 3 && ((i >> 17) & 7) == 0 && ((i >> 4) & 0xF) == 4 && (i & 0xF) == 0xD {
            // VPST (mask!=0) / VPNOT (mask==0, exact shape).
            return Some(if mask != 0 { MveKind::Vpst { mask } } else { MveKind::Vpnot });
        }
        if sz == 3 {
            if b(12) == 0 && b(6) == 0 && b(0) == 1 && qd < 8 && qn < 8 && qm < 8 {
                return Some(MveKind::Vpsel { qd, qn, qm });
            }
            return None; // FP compare space: loud via fallthrough.
        }
        if !u28 {
            return None; // integer VCMP carries bit28=1; FP forms stay loud.
        }
        let scalar = b(6) == 1;
        let cond = if scalar {
            (b(12) << 2) | (b(7) << 1) | b(5)
        } else {
            if qm >= 8 {
                return None;
            }
            (b(12) << 2) | (b(7) << 1) | b(0)
        };
        // Qn is bits19:17 only (3 bits, q0-q7): bit7 is cond[1] in
        // both forms, NOT Qn[3] — folding it in rejected every cond
        // with bit7=1 (AE3: vcmp.i32 ne FE23 0FC3, vcmp.s16 lt
        // FE17 1F80, GAS-verified .pw-scratch/mvetail/gas/probe1.s).
        let qn3 = ((i >> 17) & 7) as usize;
        if b(4) != 0 {
            return None;
        }
        return Some(MveKind::Vcmp { cond, sz, scalar, qn: qn3, qm_rm: if scalar { i & 0xF } else { qm as u32 }, mask });
    }
    // ---- Phase 3: structure + gather (clang grids p2/p3/p4 in
    // .pw-scratch/helium3; DDI0553 VLD2/VLD4/VLDRB pseudocode) ----
    // VLD2/VLD4/VST2/VST4 beat slices: 1111110 0 1 D W L Rn Qd 1 111
    // sz(8:7) lane(6:5) 000 ncode(1:0). lane selects the per-register
    // element slice (n=2 halves, n=4 quarters); the memory column
    // starts at Rn + lane*slice*n*esize. Only plain/post-index forms
    // exist (clang rejects imm offsets). Placed before the LdSt arms:
    // their (p||w) inner gates return None on these P=0,W=0 forms.
    if (i >> 25) == 0x7E && b(24) == 0 && b(23) == 1 && b(12) == 1 && ((i >> 9) & 7) == 7 && ((i >> 2) & 7) == 0 {
        let scode = ((i >> 7) & 3) as usize;
        let (n, lane) = match i & 3 {
            0 => (2usize, ((i >> 5) & 1) as usize),
            1 => (4usize, ((i >> 5) & 3) as usize),
            _ => (0, 0),
        };
        let rn_s = ((i >> 16) & 0xF) as usize;
        if n != 0 && scode != 3 && rn_s != 15 && qd + n <= 8 {
            return Some(MveKind::StructLdSt {
                load: b(20) == 1, n, lane, w: b(21) == 1, rn: rn_s, qd, esize: 1 << scode,
            });
        }
        // fall through: invalid slices keep their old fate.
    }
    // Vector-indexed gather/scatter: load 1111110 0 1 D 0 1 Rn Qd 0
    // 111 sz(8:7) Qm uxtw; store 1110110 0 1 D 0 0 Rn Qd 0 111 sz Qm
    // uxtw. uxtw shifts the index by log2(esize). The P=0,W=0 form is
    // what separates gather from the widening LdSt space.
    // Transfer size (bits6,4 = msize code) can differ from the element
    // size (bits8:7): widening gathers load msize bytes sign/zero-
    // extended to esize lanes, stores write the low msize bytes, and
    // os (bit0) scales the index by msize (QEMU trans_VLDR_S_sg /
    // trans_VLDR_U_sg / trans_VSTR_sg tables; GAS grid
    // .pw-scratch/mvetail2/gas/grid.s). Signed loads are the EC/L=1
    // space (AE3 vldrbt.s32 EC90 6F02, previously loud here).
    if b(24) == 0 && b(23) == 1 && b(21) == 0 && b(12) == 0 && ((i >> 9) & 7) == 7 {
        let load_u = (i >> 25) == 0x7E && b(20) == 1;
        let load_s = (i >> 25) == 0x76 && b(20) == 1;
        let store_g = (i >> 25) == 0x76 && b(20) == 0;
        if load_u || load_s || store_g {
            let scode = ((i >> 7) & 3) as usize;
            let mcode = ((((i >> 6) & 1) << 1) | ((i >> 4) & 1)) as usize;
            let (esize, msize) = (1usize << scode, 1usize << mcode);
            let os = b(0) == 1;
            let valid = if load_s {
                (!os && matches!((msize, esize), (1, 2) | (1, 4) | (2, 4)))
                    || (os && msize == 2 && esize == 4)
            } else if os {
                matches!((msize, esize), (2, 2) | (2, 4) | (4, 4) | (8, 8))
            } else {
                matches!((msize, esize), (1, 1) | (1, 2) | (1, 4) | (2, 2) | (2, 4) | (4, 4) | (8, 8))
            };
            let rn_g = ((i >> 16) & 0xF) as usize;
            if valid && rn_g != 15 && qd < 8 && qm < 8 {
                return Some(MveKind::Gather {
                    load: load_u || load_s, rn: rn_g, qd, qm, esize, msize,
                    signed: load_s, uxtw: os,
                });
            }
        }
        // fall through: unclaimed shapes keep their old fate.
    }
    // Vector-base immediate scatter/gather (QEMU VLDRW_sg_imm /
    // VLDRD_sg_imm / VSTRW_sg_imm / VSTRD_sg_imm):
    // 111 1 1101 a D w L Qn 0 Qd 1 111x imm7, x=0 word / 1 dword.
    // addr[e] = Qm[e] + (a ? +imm : -imm) with imm = imm7 << log2(esize);
    // the w form writes addr[e] back into Qm[e] (per-lane writeback,
    // QEMU DO_VLDR_SG WB / DO_VLDR64_SG WB). GAS grid FD90 5E04 /
    // FD00 9E0A / FDB0 3E10 / FD90 5F02 (AE3 arm_cfft shapes).
    // Placed before the widening LdSt gate, whose size==0 arm would
    // otherwise hard-return None on this space (bit12=1 here vs the
    // widening template's bit12=0 keeps them disjoint).
    if ((i >> 29) & 7) == 7 && b(28) == 1 && ((i >> 24) & 0xF) == 0xD && b(16) == 0
        && b(12) == 1 && ((i >> 9) & 7) == 7 && qd < 8 && qn < 8
    {
        let esize: usize = if b(8) == 1 { 8 } else { 4 };
        let off = ((i & 0x7F) << esize.trailing_zeros()) as i32;
        let offset = if b(23) == 1 { off } else { -off };
        return Some(MveKind::SgImm {
            load: b(20) == 1, w: b(21) == 1, qd, qm: qn, offset, esize,
        });
    }
    // VLDR/VSTR non-widening: 1110110 P a D 1 W L Rn Qd 1111 sz imm7.
    if (i >> 25) == 0x76 && ((i >> 9) & 0xF) == 0xF && ((i >> 7) & 3) != 3 {
        let (p, w) = (b(24) == 1, b(21) == 1);
        let rn = ((i >> 16) & 0xF) as usize;
        if (p || w) && rn != 15 && !(rn == 13 && w) && qd < 8 {
            let size = ((i >> 7) & 3) as usize;
            return Some(MveKind::LdSt {
                load: b(20) == 1, widening: false, p, a: b(23) == 1, w, rn, qd,
                imm: i & 0x7F, esize: 1 << size, msize: 1 << size, signed: false,
            });
        }
        return None;
    }
    // VLDR/VSTR widening/narrowing: 111 U 110 P a 0 W L 0 Rn3 Qd 0 111 sz imm7.
    if ((i >> 29) & 7) == 7 && ((i >> 25) & 7) == 6 && b(12) == 0 && ((i >> 9) & 7) == 7
        && matches!((i >> 7) & 3, 1 | 2) && b(22) == 0
    {
        let (p, w) = (b(24) == 1, b(21) == 1);
        let size = ((i >> 7) & 3) as usize;
        let halfmem = b(19) == 1;
        if (p || w) && !(halfmem && size == 1) && qd < 8 {
            return Some(MveKind::LdSt {
                load: b(20) == 1, widening: true, p, a: b(23) == 1, w,
                rn: ((i >> 16) & 7) as usize, qd, imm: i & 0x7F,
                esize: 1 << size, msize: if halfmem { 2 } else { 1 }, signed: !u28,
            });
        }
        return None;
    }
    // VDUP (register): EE 1 BE 10 Qn 0 Rt 1011 . 0 E 1 0000 (B/E encode size).
    if (i >> 24) == 0xEE && b(23) == 1 && ((i >> 20) & 3) == 2 && b(16) == 0
        && ((i >> 8) & 0xF) == 0xB && b(6) == 0 && b(4) == 1 && (i & 0xF) == 0
    {
        let esize = match (b(22), b(5)) {
            (1, 0) => 1,
            (0, 1) => 2,
            (0, 0) => 4,
            _ => return None,
        };
        if qn < 8 {
            return Some(MveKind::Vdup { qd: qn, rt: ((i >> 12) & 0xF) as usize, esize });
        }
        return None;
    }
    // VMOV/VORR/VBIC immediate (Vimm_1r): 111 . 1111 1 D 00 0 nnn Qd 0 cmode . op . 1 imm4.
    if ((i >> 29) & 7) == 7 && ((i >> 24) & 0xF) == 0xF && b(23) == 1 && ((i >> 20) & 3) == 0
        && b(19) == 0 && b(12) == 0 && b(6) == 1 && b(4) == 1 && qd < 8
    {
        let cmode = (i >> 8) & 0xF;
        let op = b(5) == 1;
        if cmode == 15 && op {
            return None; // unallocated in the MVE Vimm_1r space.
        }
        let imm8 = (b(28) << 7) | (((i >> 16) & 7) << 4) | (i & 0xF);
        return Some(MveKind::Vimm { qd, imm8, cmode, op });
    }
    // VMOV two lanes <-> two GP registers (EC space).
    if (i >> 24) == 0xEC && b(23) == 0 && ((i >> 8) & 0xF) == 0xF && ((i >> 5) & 7) == 0 && b(12) == 0 {
        let to_gp = match (i >> 20) & 3 {
            0 => true,
            1 => false,
            _ => return None,
        };
        let (rt, rt2) = (((i >> 16) & 0xF) as usize, (i & 0xF) as usize);
        if qd < 8 && rt != 13 && rt != 15 && rt2 != 13 && rt2 != 15 && (!to_gp || rt != rt2) {
            return Some(MveKind::Vmov2Gp { to_gp, qd, rt, rt2, idx: ((i >> 4) & 1) as usize });
        }
        return None;
    }
    // Logic 2-operand (VAND/VBIC/VORR/VORN/VEOR): b23=0 b16=0 b12=0 op=0001 b6=1 b4=1 b0=0.
    if b(23) == 0 && b(16) == 0 && b(12) == 0 && ((i >> 8) & 0xF) == 1 && b(6) == 1 && b(4) == 1 && b(0) == 0
        && qd < 8 && qn < 8 && qm < 8
    {
        let top = (i >> 24) & 0xFF;
        let lop = ((i >> 20) & 3) as u8;
        if top == 0xEF {
            return Some(MveKind::Logic { op: lop, qd, qn, qm });
        }
        if top == 0xFF && lop == 0 {
            return Some(MveKind::Logic { op: 4, qd, qn, qm });
        }
        // fall through: arith space shares the prefix bits.
    }
    // Vector 2-operand arith/shifts (b16=0 b12=0 b6=1 b0=0, opcode b11:8).
    if b(23) == 0 && b(16) == 0 && b(12) == 0 && b(6) == 1 && b(0) == 0 && sz != 3 && qd < 8 && qn < 8 && qm < 8 {
        let top4 = (i >> 28) & 0xF;
        let opc = ((i >> 8) & 0xF) as u8;
        let bit4 = b(4) == 1;
        // VADD/VSUB/VMUL/VQDMULH/VQRDMULH: top4 1110/1111 with b27:24=1111.
        if ((i >> 24) & 0xF) == 0xF {
            match (top4, opc, bit4) {
                (14, 8, false) => return Some(MveKind::Arith { op: 0, unsigned: false, sz, qd, qn, qm }),
                (15, 8, false) => return Some(MveKind::Arith { op: 1, unsigned: false, sz, qd, qn, qm }),
                (14, 9, true) => return Some(MveKind::Arith { op: 2, unsigned: false, sz, qd, qn, qm }),
                (14, 11, false) => return Some(MveKind::Arith { op: 11, unsigned: false, sz, qd, qn, qm }),
                (15, 11, false) => return Some(MveKind::Arith { op: 12, unsigned: false, sz, qd, qn, qm }),
                _ => {}
            }
        }
        // VMAX/VMIN/VABD/VHADD/VHSUB/VRHADD/VQADD/VQSUB/shifts: 111 U 1111 prefix.
        if ((i >> 24) & 0xF) == 0xF && ((i >> 29) & 7) == 7 {
            match (opc, bit4) {
                (6, false) => return Some(MveKind::Arith { op: 3, unsigned: u28, sz, qd, qn, qm }),
                (6, true) => return Some(MveKind::Arith { op: 4, unsigned: u28, sz, qd, qn, qm }),
                (7, false) => return Some(MveKind::Arith { op: 5, unsigned: u28, sz, qd, qn, qm }),
                (0, false) => return Some(MveKind::Arith { op: 6, unsigned: u28, sz, qd, qn, qm }),
                (0, true) => return Some(MveKind::Arith { op: 9, unsigned: u28, sz, qd, qn, qm }),
                (2, false) => return Some(MveKind::Arith { op: 7, unsigned: u28, sz, qd, qn, qm }),
                (2, true) => return Some(MveKind::Arith { op: 10, unsigned: u28, sz, qd, qn, qm }),
                (1, false) => return Some(MveKind::Arith { op: 8, unsigned: u28, sz, qd, qn, qm }),
                (4, b) => return Some(MveKind::ShiftVec { sat: b, round: false, signed: !u28, sz, qd, qsrc: qm, qshift: qn }),
                (5, b) => return Some(MveKind::ShiftVec { sat: b, round: true, signed: !u28, sz, qd, qsrc: qm, qshift: qn }),
                _ => {}
            }
        }
    }
    // VMULH/VRMULH: 111 U 1110 0 D ss Vn 1 Qd 0 1110 . 0 . 0 Vm 1 (b16=1 b12 varies).
    if ((i >> 29) & 7) == 7 && ((i >> 24) & 0xF) == 0xE && b(23) == 0 && b(16) == 1
        && ((i >> 8) & 0xF) == 0xE && b(6) == 0 && b(4) == 0 && b(0) == 1 && sz != 3 && qd < 8 && qn < 8 && qm < 8
    {
        return Some(MveKind::Arith { op: if b(12) == 1 { 14 } else { 13 }, unsigned: u28, sz, qd, qn, qm });
    }
    // ---- Phase 3: VIDUP / VSHLC (before Phase 2: their EE prefix
    // would otherwise enter the NarrowImm gate space) ----
    // VIDUP: EE 00 ss Rt1 1 Qd 1111 110 imm1 111 imm0, Rt even
    // (bits19:17 = Rt[3:1], bit16=1 opcode). imm code (bit7,bit0):
    // step = 1<<code (assembly #1/#2/#4/#8 only, clang-verified).
    // Semantics (DDI0553 VIDUP): Elem[i] = Rt + i*step, truncated.
    // bit12 splits VIDUP (0, increment) from VDDUP (1, decrement);
    // bits3:1=111 selects the no-wrap forms. VIWDUP/VDWDUP share the
    // template with bits3:1 = Rm[3:1] (Rm odd; Rm=13 UNDEFINED,
    // Rm=15 unreachable — claimed by VIDUP above): Elem[i] = offset,
    // offset += step wrapping to 0 at Rm (VIWDUP) / offset -= step
    // wrapping to Rm at 0 (VDWDUP), Rn written back (QEMU
    // do_viwdup oracle). AE3 vdebayer: viwdup.u8 EE03 2F62.
    if (i >> 24) == 0xEE && b(23) == 0 && b(22) == 0 && b(16) == 1 && sz != 3
        && ((i >> 8) & 0xF) == 0xF && ((i >> 4) & 0x7) == 6 && qd < 8
    {
        let rt = ((((i >> 17) & 7) as usize) << 1);
        let code = ((b(7) as u32) << 1) | b(0);
        if ((i >> 1) & 7) == 7 {
            return Some(MveKind::Vidup { dec: b(12) == 1, qd, rt, esize: 1usize << sz, code });
        }
        let rm = ((((i >> 1) & 7) as usize) << 1) | 1;
        if rm == 13 {
            return None; // UNDEFINED (SP as wrap register)
        }
        return Some(MveKind::Viwdup { dec: b(12) == 1, qd, rn: rt, rm, esize: 1usize << sz, code });
    }
    // VSHLC: EE 10 imm6 Qd 1111 1100 Rt. imm6>=32; imm = imm6-32 with
    // 0 meaning 32 (clang range [1,32]). 32-bit lanes; the Rt carry
    // word feeds imm bits into successive active lanes (DDI0553).
    if (i >> 24) == 0xEE && b(23) == 1 && b(22) == 0 && ((i >> 8) & 0xF) == 0xF
        && ((i >> 4) & 0xF) == 0xC && qd < 8 && b(21) == 1
    {
        let imm6 = (i >> 16) & 0x3F;
        let imm = if imm6 == 32 { 32 } else { imm6 - 32 };
        return Some(MveKind::Vshlc { qd, rt: (i & 0xF) as usize, imm });
    }
    // ---- Phase 2 families (clang-verified grids in
    // .pw-scratch/helium2/probes g/h.s; DDI0553 MVE chapter) ----
    // Narrowing/widening immediate shifts + VMOVLB/LT + VSHLLB/T:
    // 111 U 1110 1 D imm6 Qd 0 1111 0 top 1 op1 op2 0 Vm 0.
    // imm6>=32 widens (srcbits 8 if imm6<48 else 16, shift =
    // imm6-32-srcbits); imm6<32 narrows (srcbits 16 if imm6<16
    // else 32, shift = srcbits-imm6, must be <= dstbits).
    // Narrow mode from (U,b7,b0): (0,1,1) plain, (1,1,1) plain-round,
    // (0,0,0) sat s->s, (1,0,0) sat u->u, (0,1,0) sat s->u,
    // (1,1,0) sat-round s->u, (0,0,1) sat-round s->s.
    if ((i >> 29) & 7) == 7 && ((i >> 24) & 0xF) == 0xE && b(23) == 1 && ((i >> 8) & 0xF) == 0xF && b(6) == 1 && b(4) == 0 && qd < 8 && qm < 8 {
        let imm6 = ((i >> 16) & 0x3F) as i64;
        let top = b(12) == 1;
        if imm6 >= 32 {
            if b(7) == 0 && b(0) == 0 {
                let srcbits = if imm6 < 48 { 8 } else { 16 };
                let shift = (imm6 - 32 - srcbits) as u32;
                if shift < srcbits as u32 {
                    return Some(MveKind::WidenImm { unsigned: u28, top, shift, srcbits: srcbits as u32, qd, qm });
                }
            }
            // fall through: unclaimed shapes keep their old fate.
        } else {
            let srcbits: i64 = if imm6 < 16 { 16 } else { 32 };
            let shift = srcbits - imm6;
            let mode = match (u28, b(7) == 1, b(0) == 1) {
                (false, true, true) => 0u8,
                (true, true, true) => 1,
                (false, false, false) => 2,
                (true, false, false) => 3,
                (false, true, false) => 4,
                (true, true, false) => 5,
                (false, false, true) => 6,
                _ => 255,
            };
            if mode != 255 && shift >= 1 && shift <= srcbits / 2 {
                return Some(MveKind::NarrowImm { mode, top, shift: shift as u32, srcbits: srcbits as u32, qd, qm });
            }
            // fall through: unclaimed shapes keep their old fate.
        }
    }
    // VSLI/VSRI (shift-and-insert immediate): FF space, opc 5/4.
    // imm6 = bits21:16; esize from imm6>>4 (0->1B, 1->2B, else 4B),
    // shift = imm6 - esize_bits (clang grid h.s: .32 #16 sz=3 fits).
    if ((i >> 24) & 0xFF) == 0xFF && b(23) == 1 && b(12) == 0 && b(6) == 1 && b(4) == 1 && b(0) == 0 && qd < 8 && qm < 8 {
        let opc = (i >> 8) & 0xF;
        if opc == 4 || opc == 5 {
            let imm6 = ((i >> 16) & 0x3F) as i64;
            let esize: usize = match imm6 >> 4 {
                0 => 1,
                1 => 2,
                _ => 4,
            };
            let shift = imm6 - (esize * 8) as i64;
            if shift >= 0 && shift < (esize * 8) as i64 {
                return Some(MveKind::ShiftIns { left: opc == 5, esize, shift: shift as u32, qd, qm });
            }
            // fall through: unclaimed shapes keep their old fate.
        }
    }
    // VMULLB/T (long multiply): EE/FE b23=0 b16=1 opc=E b6=0 b4=0 b0=0
    // (b0 separates it from VMULH above; sz = src size code).
    if ((i >> 29) & 7) == 7 && ((i >> 24) & 0xF) == 0xE && b(23) == 0 && b(16) == 1
        && ((i >> 8) & 0xF) == 0xE && b(6) == 0 && b(4) == 0 && b(0) == 0 && sz <= 2 && qd < 8 && qn < 8 && qm < 8
    {
        return Some(MveKind::Vmull { unsigned: u28, top: b(12) == 1, sz, qd, qn, qm });
    }
    // ---- Phase 3: FP vector arith + complex FP (clang grids p2/p3;
    // DDI0553 VCADD/VCMUL/VCMLA + VADD/VSUB/VMUL/VFMS .F32) ----
    // VADD.F32 (EF, opc D, sz=0), VSUB.F32 (EF, opc D, sz=2),
    // VMUL.F32 (FF, opc D, sz=0), VFMS.F32 (EF, opc C, sz=2).
    // VFMA (EF, opc C, sz=0) stays with VfmaVec below.
    if ((i >> 24) & 0xFF) == 0xEF || ((i >> 24) & 0xFF) == 0xFF {
        let top8 = (i >> 24) & 0xFF;
        let opc = (i >> 8) & 0xF;
        if b(23) == 0 && b(16) == 0 && b(6) == 1 && b(0) == 0 && qd < 8 && qn < 8 && qm < 8 {
            if opc == 0xD && top8 == 0xEF && sz == 0 {
                return Some(MveKind::FpArith { op: 0, qd, qn, qm });
            }
            if opc == 0xD && top8 == 0xEF && sz == 2 {
                return Some(MveKind::FpArith { op: 1, qd, qn, qm });
            }
            if opc == 0xD && top8 == 0xFF && sz == 0 {
                return Some(MveKind::FpArith { op: 2, qd, qn, qm });
            }
            if opc == 0xC && top8 == 0xEF && sz == 2 {
                return Some(MveKind::FpArith { op: 3, qd, qn, qm });
            }
            // fall through: other EF/FF shapes keep their old fate.
        }
    }
    // VCADD.F32: FC/FD 10010 Vn Qd 1000 0100 Qm 0; rot90 (FC) / rot270 (FD).
    if ((i >> 24) & 0xFE) == 0xFC && b(23) == 1 && b(21) == 0 && ((i >> 8) & 0xF) == 8
        && ((i >> 4) & 0xF) == 4 && b(0) == 0 && qd < 8 && qn < 8 && qm < 8
    {
        return Some(MveKind::ComplexFp { op: 0, rot: if b(24) == 1 { 3 } else { 1 }, qd, qn, qm });
    }
    // VCMLA.F32: FC/FD 00110 Vn Qd 1000 0100 Qm 0; rot = bits24:23.
    if ((i >> 24) & 0xFE) == 0xFC && ((i >> 8) & 0xF) == 8 && ((i >> 4) & 0xF) == 4
        && b(21) == 1 && b(22) == 0 && b(20) == 1 && b(0) == 0 && qd < 8 && qn < 8 && qm < 8
    {
        return Some(MveKind::ComplexFp { op: 2, rot: ((b(24) as u8) << 1) | b(23) as u8, qd, qn, qm });
    }
    // VCMUL.F32: FE 00110 Vn Qd 1110 0000 Qm rot0 (bit0: 0=#0, 1=#90).
    if (i >> 24) == 0xFE && b(23) == 0 && b(20) == 1 && ((i >> 8) & 0xF) == 0xE
        && ((i >> 4) & 0xF) == 0 && b(16) == 0 && b(12) == 0 && qd < 8 && qn < 8 && qm < 8
    {
        return Some(MveKind::ComplexFp { op: 1, rot: b(0) as u8, qd, qn, qm });
    }
    // VRINTA/N/P/M/Z/X.F32 vector: FF 10 11 1010 Qd opc . 01 00 Qm 0
    // (bits19:17=101 is template — without it VMVN-reg FFB0 05C4,
    // opc5/b7=1, misdecodes as VRINTZ; GAS pin mve_tail_* + Misc1 pin).
    // (GAS grid .pw-scratch/mvetail/gas/vr.s: vrinta FFBA 0542,
    // vrintn FFBA 0442, vrintp FFBA 07C2, vrintm FFBA 06C2,
    // vrintx FFBA 04C2, vrintz FFBA 05C2; (opc,b7) selects the mode,
    // (6,0)/(7,0) unallocated — there is no vector VRINTR). Placed
    // before VNEG/Misc1: the FF-prefix @1op gate would otherwise
    // claim/hard-None this whole space.
    if (i >> 24) == 0xFF && b(23) == 1 && b(22) == 0 && sz == 3 && ((i >> 17) & 7) == 5 && b(16) == 0
        && b(12) == 0 && b(6) == 1 && b(4) == 0 && b(0) == 0 && qd < 8 && qm < 8
    {
        let mode = match ((i >> 8) & 0xF, b(7) == 1) {
            (5, false) => Some(0u8), // VRINTA
            (4, false) => Some(1),   // VRINTN
            (7, true) => Some(2),    // VRINTP
            (6, true) => Some(3),    // VRINTM
            (5, true) => Some(4),    // VRINTZ
            (4, true) => Some(5),    // VRINTX
            _ => None,
        };
        if let Some(mode) = mode {
            return Some(MveKind::VrintVec { mode, qd, qm });
        }
        // fall through: unallocated modes keep their old fate.
    }
    // VNEG.F32 vector: FF 10 11 1111 Qd 0111 1100 Qm 0 (bits7:4=1100
    // separates it from the imm-shift opc space below).
    if matches!((i >> 24) & 0xFF, 0xEF | 0xFF) && b(23) == 1 && b(22) == 0 && sz == 3 && b(16) == 1
        && ((i >> 8) & 0xF) == 7 && ((i >> 4) & 0xF) == 0xC && b(0) == 0 && qd < 8 && qm < 8
    {
        return Some(MveKind::FpNeg { qd, qm });
    }
    // VFMA.f32 vector: EF b23=0 b16=0 b12=0 opc=C b6=1 b4=1 b0=0 sz=0.
    if ((i >> 24) & 0xFF) == 0xEF && b(23) == 0 && b(16) == 0 && b(12) == 0 && ((i >> 8) & 0xF) == 0xC
        && b(6) == 1 && b(4) == 1 && b(0) == 0 && sz == 0 && qd < 8 && qn < 8 && qm < 8
    {
        return Some(MveKind::VfmaVec { qd, qn, qm });
    }
    // VCVT vector f32<->int (32-bit lanes): FF b23=1 sz=3 b16=1
    // opc 6 (to f32) / 7 (to int), b7 = unsigned (src or dst).
    // Placed before Misc1, whose loose gate would otherwise claim it.
    if ((i >> 24) & 0xFF) == 0xFF && b(23) == 1 && sz == 3 && b(16) == 1 && b(12) == 0 && b(6) == 1 && b(4) == 0 && b(0) == 0 && qd < 8 && qm < 8 {
        let opc = (i >> 8) & 0xF;
        if opc == 6 || opc == 7 {
            return Some(MveKind::VcvtVec { to_f32: opc == 6, unsigned: b(7) == 1, qd, qm });
        }
        // fall through: Misc1 shares this space (VABS/VREV...).
    }
    // VMOV lane <-> GP register (both directions): EE ss Qn 0 Rt
    // 1011 idxlo 1 0000, Rt=bits15:12, Qd in the Qn field. Size:
    // bit22=1 ->8, bit5=1 ->16, else 32. Direction lane->GP: .8 by
    // bit23, .16/.32 by bit20. Index: .8 bit16<<3|bit21<<2|
    // bits6:5, .16 bit16<<2|bit21<<1|bit6, .32 bit21 (clang grids
    // pmv.s/pmv2.s; AE3 vdebayer_load_rows_inner: vmov.u8 r0,d0[1]
    // EED0 0B30, vmov.8 d1[7],r0 EE61 0B70). The phase-2 GP->lane
    // gate ((i>>16)&0xF)==6 only claimed Qd=3 forms and took size16
    // from Rt bit0 (b12) — grid forms EE40 (q0) / EE20 (.16)
    // faulted or misdecoded on AE3.
    if ((i >> 24) & 0xFF) == 0xEE && ((i >> 8) & 0xF) == 0xB && b(4) == 1 && b(0) == 0
        && (i & 0xF) == 0 && qn < 8
    {
        let rt = ((i >> 12) & 0xF) as usize;
        if rt != 13 && rt != 15 {
            let esize = if b(22) == 1 { 1 } else if b(5) == 1 { 2 } else { 4 };
            let to_gp = if esize == 1 { b(23) == 1 } else { b(20) == 1 };
            let idx = match esize {
                1 => ((b(16) as usize) << 3) | ((b(21) as usize) << 2) | ((i >> 5) & 3) as usize,
                2 => ((b(16) as usize) << 2) | ((b(21) as usize) << 1) | (b(6) as usize),
                _ => b(21) as usize,
            };
            return Some(MveKind::VmovLane { to_gp, qd: qn, rt, esize, idx });
        }
        // fall through: Rt=13/15 keeps its old fate.
    }
    // ---- Phase 3: horizontal reductions + narrowing moves ----
    // VADDVA/VADDV: 111 U 1111 1 rsz D 1111 0 acc 0 Qm 0 (rsz =
    // bits19:18: 0=.8,1=.16,2=.32; acc=bit5; src = bits3:1).
    // VMLAVA/VMLAV: same prefix, size from (bit16,bit8):
    // (0,1)=.8 (0,0)=.16 (1,0)=.32; Qn = standard field, Qm = bits3:1.
    // VMAXV/VMINV: 111 U 1110 0 rsz D 1111 min 000 Qm 0 (min=bit7).
    // Rd = bits15:12 (GP dest, never PC). DDI0553 reduction pseudocode.
    if ((i >> 29) & 7) == 7 && ((i >> 24) & 0xF) == 0xE && b(6) == 0 && b(4) == 0 && b(0) == 0 {
        let rd = ((i >> 12) & 0xF) as usize;
        let src = ((i >> 1) & 7) as usize;
        let acc = b(5) == 1;
        let rsz = ((i >> 18) & 3) as usize;
        if ((i >> 20) & 0xF) == 0xF && b(16) == 1 && b(7) == 0 && ((i >> 8) & 0xF) == 0xF && rsz != 3 && rd != 15 {
            return Some(MveKind::Reduce {
                acc, mul: false, minmax: -1, unsigned: u28, esize: 1usize << rsz, rd, qa: src, qb: 0,
            });
        }
        // bits11:9=111 is part of the MLAVA template (GAS grid:
        // vmlava.s8 EEF2 2F28 / .s16 EEF2 2E28 / .s32 EEF3 2E28) —
        // without it the arm claimed VFP VMOV-imm EEF7 7A00
        // (vmov.f32 s15,#1.0, bits11:9=101) and zeroed GP Rd.
        if ((i >> 20) & 0xF) == 0xF && b(7) == 0 && ((i >> 9) & 7) == 7 && qn < 8 {
            let msz = match (b(16), b(8)) {
                (0, 1) => Some(1usize),
                (0, 0) => Some(2),
                (1, 0) => Some(4),
                _ => None,
            };
            if let Some(esize) = msz {
                if rd != 15 {
                    return Some(MveKind::Reduce {
                        acc, mul: true, minmax: -1, unsigned: u28, esize, rd, qa: qn, qb: src,
                    });
                }
            }
        }
        if ((i >> 20) & 0xF) == 0xE && b(16) == 0 && ((i >> 8) & 0xF) == 0xF && rsz != 3 && rd != 15 {
            return Some(MveKind::Reduce {
                acc: false, mul: false, minmax: if b(7) == 1 { 1 } else { 0 },
                unsigned: u28, esize: 1usize << rsz, rd, qa: src, qb: 0,
            });
        }
        // fall through: unclaimed shapes keep their old fate.
    }
    // Narrowing moves VMOVNB/T + VQMOVNB/T/U: 111 U 1110 0 11 szhi
    // Vn1 Qd(top=bit12) 1110 fam Qm 1. mode: 0 plain (U=1,17=0,7=1),
    // 1 sat signed (U=0,17=1,7=0), 2 sat signed->unsigned (0,0,1),
    // 3 sat unsigned->signed (1,1,0). dst = src/2 lanes (DDI0553).
    if ((i >> 29) & 7) == 7 && ((i >> 24) & 0xF) == 0xE && b(23) == 0 && b(22) == 0 && sz == 3
        && b(16) == 1 && ((i >> 8) & 0xF) == 0xE && ((i >> 4) & 7) == 0 && b(0) == 1 && qd < 8 && qm < 8
    {
        let mode = match (u28, b(17) == 1, b(7) == 1) {
            (true, false, true) => Some(0u8),
            (false, true, false) => Some(1),
            (false, false, true) => Some(2),
            (true, true, false) => Some(3),
            _ => None,
        };
        if let Some(mode) = mode {
            let dst_esize = if mode == 0 {
                if b(18) == 1 { 4 } else { 2 }
            } else if b(18) == 1 { 2 } else { 1 };
            return Some(MveKind::NarrowMove { mode, top: b(12) == 1, dst_esize, qd, qm });
        }
        // fall through: unclaimed shapes keep their old fate.
    }
    // FP scalar-by-GP (@2op_fp_scalar, .F32 only: bits21:20=11,
    // bit28=0; QEMU VMUL_fp_scalar/VFMA_scalar/VFMAS_scalar/
    // VADD_fp_scalar/VSUB_fp_scalar; GAS grid EE35 4E68 ee35 0e41
    // EE35 1E41 EE34 0F41 EE34 1F41). The integer Scalar arm below
    // excludes sz==3, which is exactly this FP space. Rm=13/15
    // UNPREDICTABLE (QEMU do_2op_scalar) -> fall through loud.
    if b(23) == 0 && ((i >> 24) & 0xF) == 0xE && sz == 3 && !u28 && b(6) == 1 && qd < 8 && qn < 8 {
        let rm = (i & 0xF) as usize;
        let opc = (i >> 8) & 0xF;
        let tail = (i >> 4) & 7;
        if rm != 13 && rm != 15 {
            let op = match (opc, b(16), b(12), tail) {
                (0xE, 1, 0, 6) => Some(0u8), // VMUL.F32 scalar
                (0xE, 1, 0, 4) => Some(1),   // VFMA.F32 scalar
                (0xE, 1, 1, 4) => Some(2),   // VFMAS.F32 scalar
                (0xF, 0, 0, 4) => Some(3),   // VADD.F32 scalar (GAS EE34 0F41)
                (0xF, 0, 1, 4) => Some(4),   // VSUB.F32 scalar (GAS EE34 1F41; b16=0 — the b16=1,F form is VCMPGE)
                _ => None,
            };
            if let Some(op) = op {
                return Some(MveKind::FpScalar { op, qd, qn, rm });
            }
        }
        // fall through: unclaimed shapes keep their old fate.
    }
    // FP scalar compare (@vcmp_fp_scalar .F32 set, bit28=0; GAS grid
    // EE3B 1FCF lt / 0F41 eq / 0FC1 ne / 1F41 ge / 1F61 gt / 1FE1 le).
    // Cond bits are (b12,b7,b5) as in the integer VCMP; Rm=15 is the
    // zero operand (AE3 vcmp.f32 lt,q5,zr). Mask field = bits22,15:13
    // (fused VPST, applied like the integer Vcmp arm).
    if b(23) == 0 && ((i >> 24) & 0xF) == 0xE && sz == 3 && !u28 && b(16) == 1
        && ((i >> 8) & 0xF) == 0xF && b(6) == 1 && b(4) == 0
    {
        let cond = (b(12) << 2) | (b(7) << 1) | b(5);
        if matches!(cond, 0 | 2 | 4 | 5 | 6 | 7) {
            let qn3 = ((i >> 17) & 7) as usize;
            let mask = ((b(22) << 3) | ((i >> 13) & 7)) as u32;
            return Some(MveKind::FpCmpScalar { cond, qn: qn3, rm: (i & 0xF) as usize, mask });
        }
        // fall through: unclaimed shapes keep their old fate.
    }
    // Scalar shift-by-GP (@shl_scalar, QEMU VSHL/VRSHL/VQSHL/VQRSHL
    // _scalar): in-place Qd shift by Rm. Size code is bits19:18
    // (bits21:20=11 fixed); bits17:16 = 01 plain / 11 rounding;
    // bit7 saturate; bit28 signed (0) / unsigned (1). GAS grid
    // EE39 5E64 / EE3B 5E64 / EE39 5EE4 / EE35 5E64 / FE39 5E64.
    if b(23) == 0 && ((i >> 24) & 0xF) == 0xE && b(21) == 1 && b(20) == 1 && b(12) == 1
        && ((i >> 8) & 0xF) == 0xE && b(6) == 1 && b(5) == 1 && b(4) == 0 && b(16) == 1 && qd < 8
    {
        let scode = ((i >> 18) & 3) as usize;
        let rm = (i & 0xF) as usize;
        if scode != 3 && rm != 13 && rm != 15 {
            return Some(MveKind::ShlScalar {
                sat: b(7) == 1, round: b(17) == 1, signed: !u28, sz: scode, qda: qd, rm,
            });
        }
        // fall through: unclaimed shapes keep their old fate.
    }
    // Scalar arith (@2scalar, Rm = bits3:0): b16 split accumulate
    // forms (MLA/MLAHS) from plain (VMLA/VMLAS/VQDMULH...), b12 the
    // subtract/shifted-accumulate variants, bits5:4 the op tail.
    if b(23) == 0 && ((i >> 24) & 0xF) == 0xE && ((i >> 29) & 7) == 7 && qd < 8 && qn < 8 && sz != 3 {
        let rm = (i & 0xF) as usize;
        let opc = (i >> 8) & 0xF;
        let tail = (i >> 4) & 3;
        if rm == 13 || b(6) != 1 || b(7) != 0 {
            return None;
        }
        let op = match (b(28), b(16), b(12), opc, tail) {
            (0, 1, 0, 0xF, 0) => 0,  // VADD.scalar
            (0, 1, 1, 0xF, 0) => 1,  // VSUB.scalar
            (0, 1, 1, 0xE, 2) => 2,  // VMUL.scalar
            (_, 1, 0, 0xE, 0) => 3,  // VMLA (scalar, accumulate Qn*Rm+Qd)
            (_, 1, 1, 0xE, 0) => 4,  // VMLAS (scalar, Qn*Qd+Rm)
            (0, 1, 0, 0xE, 2) => 5,  // VQDMULH.scalar
            (1, 1, 0, 0xE, 2) => 6,  // VQRDMULH.scalar
            (0, 0, 0, 0xE, 2) => 7,  // VQDMLAH
            (0, 0, 1, 0xE, 2) => 9,  // VQDMLASH
            (0, 0, 0, 0xE, 0) => 8,  // VQRDMLAH
            (0, 0, 1, 0xE, 0) => 10, // VQRDMLASH
            _ => return None,
        };
        return Some(MveKind::Scalar { op, sz, qd, qn, rm });
    }
    // ---- Phase 3 ext: immediate shifts + VMAXNM/VMINNM + VNEG.F32
    // (must precede Misc1, whose sz1==3 arm hard-returns None here).
    // imm6 (bits21:16) jointly encodes esize+amount (DDI0553):
    // right: amt = 2*esizebits-imm6; left: amt = imm6-esizebits.
    // opc (bits11:8): 0=shr, 2=vrshr (bit9 round), 5=shl, 7=vneg.f32.
    // NOTE: no b16 gate — imm6 bit0 is amount parity, and requiring it
    // (the phase-3 grid used only odd amounts) left every even-amount
    // shift loud (AE3 census §188-lane: vshr.u16 #2 FF9E 0050 et al.).
    // VNEG/Vcvt stay disjoint via opc 7/6-7 + b7/b4.
    if matches!((i >> 24) & 0xFF, 0xEF | 0xFF) && b(23) == 1 && b(22) == 0
        && b(6) == 1 && b(4) == 1 && b(7) == 0 && b(0) == 0 && qd < 8 && qm < 8
    {
        let opc = (i >> 8) & 0xF;
        let imm6 = ((i >> 16) & 0x3F) as i64;
        if opc == 0 || opc == 2 {
            let (esize, amt) = if imm6 <= 16 {
                (1usize, 16 - imm6)
            } else if imm6 <= 32 {
                (2, 32 - imm6)
            } else {
                (4, 64 - imm6)
            };
            if amt >= 1 {
                return Some(MveKind::ImmShift {
                    left: false, round: opc == 2, signed: !u28, esize, amt: amt as u32, qd, qm,
                });
            }
        } else if opc == 5 {
            let (esize, amt) = if imm6 >= 32 {
                (4usize, imm6 - 32)
            } else if imm6 >= 16 {
                (2, imm6 - 16)
            } else {
                (1, imm6 - 8)
            };
            if amt >= 0 {
                return Some(MveKind::ImmShift {
                    left: true, round: false, signed: false, esize, amt: amt as u32, qd, qm,
                });
            }
        }
        // fall through: unclaimed shapes keep their old fate.
    }
    // VMAXNM/VMINNM.F32 vector: FF 00/10 Vn Qd 1111 0101 Qm 0.
    // sz (bits21:20) selects: 00=max, 10=min — b21 is sz[1], so no
    // b21==0 gate (it made VMINNM undecodable; AE3 FF20 0F5A).
    if (i >> 24) == 0xFF && b(23) == 0 && b(22) == 0 && ((i >> 8) & 0xF) == 0xF
        && ((i >> 4) & 0xF) == 5 && b(0) == 0 && (sz == 0 || sz == 2) && qd < 8 && qn < 8 && qm < 8
    {
        return Some(MveKind::FpMaxNm { min: sz == 2, qd, qn, qm });
    }
    // 1-operand misc (VREV/VCLS/VCLZ/VMVN/VABS/VNEG/VQABS/VQNEG):
    // 111111111 D 11 ss CC Qd 0 op1 op2 . 0 Vm 0 — size is bits19:18
    // in the @1op format (probes: vabs.s16 FFB5 = size1@19:18,
    // vcls.s32 FFB8 = size2), bits17:16 the class (00 plain, 01 abs/neg).
    if ((i >> 23) & 0x1FF) == 0x1FF && ((i >> 20) & 3) == 3 && b(12) == 0 && b(4) == 0 && b(0) == 0 && qd < 8 && qm < 8 {
        let sz1 = ((i >> 18) & 3) as usize;
        if sz1 == 3 {
            return None;
        }
        let hi2 = ((i >> 16) & 3) as u8;
        let op1 = ((i >> 8) & 0xF) as u8;
        let op2 = ((i >> 6) & 3) as u8;
        let op = match (hi2, op1, op2) {
            (0, 0, 1) => 0, // VREV64
            (0, 0, 3) => 1, // VREV32
            (0, 1, 1) => 2, // VREV16
            (0, 4, 1) => 3, // VCLS
            (0, 4, 3) => 4, // VCLZ
            (1, 3, 1) => 5, // VABS
            (1, 3, 3) => 6, // VNEG
            (0, 7, 1) => 7, // VQABS
            (0, 7, 3) => 8, // VQNEG
            (0, 5, 3) if sz1 == 0 => 9, // VMVN
            _ => return None,
        };
        return Some(MveKind::Misc1 { op, sz: sz1, qd, qm });
    }
    None
}

fn mve_sat_s(val: i64, bits: u32) -> (u32, bool) {
    let max = if bits >= 32 { i32::MAX as i64 } else { (1i64 << (bits - 1)) - 1 };
    let min = if bits >= 32 { i32::MIN as i64 } else { -(1i64 << (bits - 1)) };
    if val > max {
        (max as u32, true)
    } else if val < min {
        (min as u32, true)
    } else {
        (val as u32, false)
    }
}

fn mve_sat_u(val: i64, bits: u32) -> (u32, bool) {
    let max = if bits >= 32 { 0xFFFF_FFFFu32 } else { ((1u64 << bits) - 1) as u32 };
    if val < 0 {
        (0, true)
    } else if val as u64 > max as u64 {
        (max, true)
    } else {
        (val as u32, false)
    }
}

/// Vector shift by element amount (DDI0553 VSHL/VRSHL/VQSHL pseudocode,
/// do_sqrshl_bhs shape): amt<0 shifts right, rounding adds the
/// (v >> (r-1) >> 1) + lsb term. Returns (value-bits, saturated).
fn mve_shift_elem(vraw: u32, bits: u32, amt: i64, signed: bool, sat: bool, round: bool) -> (u32, bool) {
    let emask = if bits >= 32 { 0xFFFF_FFFF } else { (1u32 << bits) - 1 };
    if signed {
        let v = crate::cpu::regs::sx_bits(vraw, bits) as i128;
        if amt <= -(bits as i64) {
            if round {
                return (0, false);
            }
            return (if v < 0 { emask } else { 0 }, false);
        }
        if amt < 0 {
            let r = (-amt) as u32;
            let res = if round {
                let t = v >> (r - 1);
                (t >> 1) + (t & 1)
            } else {
                v >> r
            };
            return (res as u32 & emask, false);
        }
        if amt < bits as i64 {
            let val = v << (amt as u32);
            if !sat {
                return (val as u32 & emask, false);
            }
            let (r, q) = mve_sat_s(val as i64, bits);
            return (r, q);
        }
        if !sat || v == 0 {
            return (0, false);
        }
        return (if v >= 0 { emask >> 1 } else { (emask >> 1) + 1 }, true);
    }
    let v = (vraw & emask) as i128;
    if amt <= -(bits as i64 + round as i64) {
        return (0, false);
    }
    if amt < 0 {
        let r = (-amt) as u32;
        let res = if round {
            let t = v >> (r - 1);
            (t >> 1) + (t & 1)
        } else {
            v >> r
        };
        return (res as u32 & emask, false);
    }
    if amt < bits as i64 {
        let val = (v << (amt as u32)) as u128;
        if !sat {
            return (val as u32 & emask, false);
        }
        if val > emask as u128 {
            return (emask, true);
        }
        return (val as u32, false);
    }
    if !sat || v == 0 {
        return (0, false);
    }
    (emask, true)
}

/// AdvSIMDExpandImm (DDI0553): expand imm8 per cmode to the 32-bit
/// constant (op inverts, VMVN form). cmode 14 op=1 uses the 64-bit
/// bit-expand and is handled by the caller.
fn mve_imm_expand(imm8: u32, cmode: u32, op: bool) -> u32 {
    let mut imm = imm8;
    match cmode {
        0 | 1 => {}
        2 | 3 => imm <<= 8,
        4 | 5 => imm <<= 16,
        6 | 7 => imm <<= 24,
        8 | 9 => imm |= imm << 16,
        10 | 11 => imm = (imm << 8) | (imm << 24),
        12 => imm = (imm << 8) | 0xFF,
        13 => imm = (imm << 16) | 0xFFFF,
        14 => imm |= (imm << 8) | (imm << 16) | (imm << 24),
        _ => {
            // cmode 15 op=0: FP-style pattern in 32 bits.
            imm = ((imm & 0x80) << 24) | ((imm & 0x3F) << 19) | if imm & 0x40 != 0 { 0x1F << 25 } else { 1 << 30 };
        }
    }
    if op {
        imm = !imm;
    }
    imm
}

fn mve_active(mask: u16, esize: usize, e: usize) -> bool {
    (mask >> (e * esize)) & 1 == 1
}

fn exec_mve(cpu: &mut Cpu, sys: &WasmSystem, mem: &mut FlatMemory, pc: u32, op1: u16, op2: u16) -> bool {
    let i = ((op1 as u32) << 16) | op2 as u32;
    let Some(kind) = mve_decode(i) else {
        return fault(cpu, sys, mem, pc, op1, op2, 4);
    };
    if let Some(r) = mve_gate(cpu, sys, mem, pc, op1, op2) {
        return r;
    }
    if fp_lazy_complete(cpu, sys, mem, pc, op1, op2) {
        return fault(cpu, sys, mem, pc, op1, op2, 4);
    }
    cpu.regs.control |= 4;
    let mask = mve_elem_mask(cpu);
    match kind {
        MveKind::LdSt { load, widening, p, a, w, rn, qd, imm, esize, msize, signed } => {
            let off = imm << (msize.trailing_zeros());
            let base = rr(cpu, rn, pc);
            let eff = if p {
                if a { base.wrapping_add(off) } else { base.wrapping_sub(off) }
            } else {
                base
            };
            let src = cpu.regs.q_read(qd);
            let mut out = src;
            let mut addr = eff;
            for e in 0..(16 / esize) {
                if mve_active(mask, esize, e) {
                    if load {
                        let mut raw = 0u32;
                        for k in 0..msize {
                            raw |= (mem.read8(addr.wrapping_add(k as u32)) as u32) << (8 * k);
                        }
                        let v = if widening && signed {
                            crate::cpu::regs::sx_bits(raw, (msize * 8) as u32) as u32
                        } else {
                            raw
                        };
                        crate::cpu::regs::q_set_elem(&mut out, esize, e, v);
                    } else {
                        let v = crate::cpu::regs::q_elem(&src, esize, e);
                        for k in 0..msize {
                            mem.write8(addr.wrapping_add(k as u32), ((v >> (8 * k)) & 0xFF) as u8);
                        }
                    }
                } else if load {
                    crate::cpu::regs::q_set_elem(&mut out, esize, e, 0);
                }
                addr = addr.wrapping_add(msize as u32);
            }
            if load {
                cpu.regs.q_write(qd, out);
            }
            if w {
                cpu.regs.r[rn] = if p {
                    eff
                } else if a {
                    base.wrapping_add(off)
                } else {
                    base.wrapping_sub(off)
                };
            }
            mve_advance_vpt(cpu);
        }
        MveKind::Vdup { qd, rt, esize } => {
            let emask = if esize >= 4 { 0xFFFF_FFFF } else { (1u32 << (esize * 8)) - 1 };
            let val = rr(cpu, rt, pc) & emask;
            let mut out = cpu.regs.q_read(qd);
            for e in 0..(16 / esize) {
                if mve_active(mask, esize, e) {
                    crate::cpu::regs::q_set_elem(&mut out, esize, e, val);
                }
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::Vimm { qd, imm8, cmode, op } => {
            let mut out = cpu.regs.q_read(qd);
            let is_logic = (cmode & 1) == 1 && cmode < 12;
            if cmode == 14 && op && !is_logic {
                // VMVN.i8 bit-expand: byte = 0xFF per set imm bit.
                let mut c64: u64 = 0;
                for n in 0..8 {
                    if imm8 & (1 << n) != 0 {
                        c64 |= 0xFFu64 << (n * 8);
                    }
                }
                let bytes = c64.to_le_bytes();
                for b in 0..16 {
                    if mve_active(mask, 1, b) {
                        let sh = (b & 3) * 8;
                        out[b >> 2] = (out[b >> 2] & !(0xFF << sh)) | ((bytes[b & 7] as u32) << sh);
                    }
                }
            } else {
                let c = mve_imm_expand(imm8, cmode, if is_logic { false } else { op });
                for b in 0..16 {
                    if mve_active(mask, 1, b) {
                        let sh = (b & 3) * 8;
                        let cb = (c >> (sh)) & 0xFF;
                        let old = (out[b >> 2] >> sh) & 0xFF;
                        let nv = if is_logic && op {
                            old & !cb
                        } else if is_logic {
                            old | cb
                        } else {
                            cb
                        };
                        out[b >> 2] = (out[b >> 2] & !(0xFF << sh)) | (nv << sh);
                    }
                }
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::Vmov2Gp { to_gp, qd, rt, rt2, idx } => {
            if to_gp {
                let w = cpu.regs.q_read(qd);
                cpu.regs.r[rt] = w[2 * idx];
                cpu.regs.r[rt2] = w[2 * idx + 1];
            } else {
                let (v0, v1) = (rr(cpu, rt, pc), rr(cpu, rt2, pc));
                let mut out = cpu.regs.q_read(qd);
                out[2 * idx] = v0;
                out[2 * idx + 1] = v1;
                cpu.regs.q_write(qd, out);
            }
        }
        MveKind::Logic { op, qd, qn, qm } => {
            let n = cpu.regs.q_read(qn);
            let m = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            for b in 0..16 {
                if mve_active(mask, 1, b) {
                    let sh = (b & 3) * 8;
                    let nb = (n[b >> 2] >> sh) & 0xFF;
                    let mb = (m[b >> 2] >> sh) & 0xFF;
                    let nv = match op {
                        0 => nb & mb,
                        1 => nb & !mb,
                        2 => nb | mb,
                        3 => nb | !mb,
                        _ => nb ^ mb,
                    };
                    out[b >> 2] = (out[b >> 2] & !(0xFF << sh)) | ((nv & 0xFF) << sh);
                }
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::Arith { op, unsigned, sz, qd, qn, qm } => {
            let n = cpu.regs.q_read(qn);
            let m = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            let esize = 1usize << sz;
            let bits = (esize * 8) as u32;
            let mut qc = false;
            for e in 0..(16 / esize) {
                if !mve_active(mask, esize, e) {
                    continue;
                }
                let av = crate::cpu::regs::q_elem(&n, esize, e);
                let bv = crate::cpu::regs::q_elem(&m, esize, e);
                let (asx, bsx) = (crate::cpu::regs::sx_bits(av, bits), crate::cpu::regs::sx_bits(bv, bits));
                let emask = if bits >= 32 { 0xFFFF_FFFF } else { ((1u64 << bits) - 1) as u32 };
                let r = match op {
                    0 => av.wrapping_add(bv) & emask,
                    1 => av.wrapping_sub(bv) & emask,
                    2 => av.wrapping_mul(bv) & emask,
                    3 => {
                        if unsigned { av.max(bv) } else { (asx.max(bsx)) as u32 }
                    }
                    4 => {
                        if unsigned { av.min(bv) } else { (asx.min(bsx)) as u32 }
                    }
                    5 => (asx - bsx).abs() as u32 & emask,
                    6 => {
                        if unsigned { (((av as u64 + bv as u64) >> 1) as u32) } else { ((asx + bsx) >> 1) as u32 }
                    }
                    7 => {
                        if unsigned { (((av as i64 - bv as i64) >> 1) as u32) } else { ((asx - bsx) >> 1) as u32 }
                    }
                    8 => {
                        if unsigned { (((av as u64 + bv as u64 + 1) >> 1) as u32) } else { (((asx + bsx + 1) >> 1) as u32) }
                    }
                    9 => {
                        let (v, q) = if unsigned { mve_sat_u(av as i64 + bv as i64, bits) } else { mve_sat_s(asx + bsx, bits) };
                        qc |= q;
                        v
                    }
                    10 => {
                        let (v, q) = if unsigned { mve_sat_u(av as i64 - bv as i64, bits) } else { mve_sat_s(asx - bsx, bits) };
                        qc |= q;
                        v
                    }
                    11 => {
                        let (v, q) = mve_sat_s((asx * bsx) >> (bits - 1), bits);
                        qc |= q;
                        v
                    }
                    12 => {
                        let (v, q) = mve_sat_s((asx * bsx + (1i64 << (bits - 2))) >> (bits - 1), bits);
                        qc |= q;
                        v
                    }
                    13 => {
                        let (a2, b2) = if unsigned { (av as i64, bv as i64) } else { (asx, bsx) };
                        ((a2 * b2) >> bits) as u32 & emask
                    }
                    _ => {
                        let (a2, b2) = if unsigned { (av as i64, bv as i64) } else { (asx, bsx) };
                        ((a2 * b2 + (1i64 << (bits - 1))) >> bits) as u32 & emask
                    }
                };
                crate::cpu::regs::q_set_elem(&mut out, esize, e, r & emask);
            }
            if qc {
                cpu.regs.fpscr |= FPSCR_QC;
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::ShiftVec { sat, round, signed, sz, qd, qsrc, qshift } => {
            let src = cpu.regs.q_read(qsrc);
            let shv = cpu.regs.q_read(qshift);
            let mut out = cpu.regs.q_read(qd);
            let esize = 1usize << sz;
            let bits = (esize * 8) as u32;
            let mut qc = false;
            for e in 0..(16 / esize) {
                if !mve_active(mask, esize, e) {
                    continue;
                }
                let amt = crate::cpu::regs::sx_bits(crate::cpu::regs::q_elem(&shv, esize, e), bits);
                let (r, q) = mve_shift_elem(crate::cpu::regs::q_elem(&src, esize, e), bits, amt, signed, sat, round);
                qc |= q;
                crate::cpu::regs::q_set_elem(&mut out, esize, e, r);
            }
            if qc {
                cpu.regs.fpscr |= FPSCR_QC;
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::Scalar { op, sz, qd, qn, rm } => {
            let n = cpu.regs.q_read(qn);
            let mut out = cpu.regs.q_read(qd);
            let esize = 1usize << sz;
            let bits = (esize * 8) as u32;
            let emask = if bits >= 32 { 0xFFFF_FFFF } else { ((1u64 << bits) - 1) as u32 };
            let rmv = rr(cpu, rm, pc) & emask;
            let rm_s = crate::cpu::regs::sx_bits(rmv, bits);
            let mut qc = false;
            for e in 0..(16 / esize) {
                if !mve_active(mask, esize, e) {
                    continue;
                }
                let nv = crate::cpu::regs::q_elem(&n, esize, e);
                let dv = crate::cpu::regs::q_elem(&out, esize, e);
                let nsx = crate::cpu::regs::sx_bits(nv, bits);
                let dsx = crate::cpu::regs::sx_bits(dv, bits);
                let r = match op {
                    0 => nv.wrapping_add(rmv) & emask,
                    1 => nv.wrapping_sub(rmv) & emask,
                    2 => nv.wrapping_mul(rmv) & emask,
                    3 => dv.wrapping_add(nv.wrapping_mul(rmv)) & emask,
                    4 => nv.wrapping_mul(dv).wrapping_add(rmv) & emask,
                    5 => {
                        let (v, q) = mve_sat_s((nsx * rm_s) >> (bits - 1), bits);
                        qc |= q;
                        v
                    }
                    6 => {
                        let (v, q) = mve_sat_s((nsx * rm_s + (1i64 << (bits - 2))) >> (bits - 1), bits);
                        qc |= q;
                        v
                    }
                    7 | 8 | 9 | 10 => {
                        let round: i128 = if op == 8 || op == 10 { 1 << (bits - 1) } else { 0 };
                        let (a, b, c) = if op >= 9 { (nsx as i128, dsx as i128, rm_s as i128) } else { (nsx as i128, rm_s as i128, dsx as i128) };
                        let scaled = a * b * 2 + (c << bits) + round;
                        let dbl_max: i128 = (1i128 << (2 * bits - 1)) - 1;
                        let dbl_min: i128 = -(1i128 << (2 * bits - 1));
                        if scaled > dbl_max {
                            qc = true;
                            emask >> 1
                        } else if scaled < dbl_min {
                            qc = true;
                            (emask >> 1) + 1
                        } else {
                            (scaled >> bits) as u32 & emask
                        }
                    }
                    _ => unreachable!(),
                };
                crate::cpu::regs::q_set_elem(&mut out, esize, e, r & emask);
            }
            if qc {
                cpu.regs.fpscr |= FPSCR_QC;
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::Vcmp { cond, sz, scalar, qn, qm_rm, mask: vmask } => {
            let n = cpu.regs.q_read(qn);
            let esize = 1usize << sz;
            let bits = (esize * 8) as u32;
            let emask = if bits >= 32 { 0xFFFF_FFFF } else { ((1u64 << bits) - 1) as u32 };
            let mut beat: u32 = 0;
            for e in 0..(16 / esize) {
                let av = crate::cpu::regs::q_elem(&n, esize, e);
                let bv = if scalar {
                    let rv = if qm_rm == 15 { 0 } else { rr(cpu, qm_rm as usize, pc) };
                    rv & emask
                } else {
                    let m = cpu.regs.q_read(qm_rm as usize);
                    crate::cpu::regs::q_elem(&m, esize, e)
                };
                let (asx, bsx) = (crate::cpu::regs::sx_bits(av, bits), crate::cpu::regs::sx_bits(bv, bits));
                let r = match cond {
                    0 => av == bv,
                    1 => av >= bv,
                    2 => av != bv,
                    3 => av > bv,
                    4 => asx >= bsx,
                    5 => asx > bsx,
                    6 => asx < bsx,
                    _ => asx <= bsx,
                };
                if r {
                    // Predicate bits replicate across the element's
                    // byte lanes: esize bits per element in P0 space.
                    beat |= ((1u32 << esize) - 1) << (e * esize);
                }
            }
            let p0 = (beat as u16) & mask;
            cpu.regs.vpr = (cpu.regs.vpr & !0xFFFF) | p0 as u32;
            mve_advance_vpt(cpu);
            if vmask != 0 {
                cpu.regs.vpr = (cpu.regs.vpr & 0xFFFF) | (vmask << 16) | (vmask << 20);
            }
        }
        MveKind::Vpsel { qd, qn, qm } => {
            let n = cpu.regs.q_read(qn);
            let m = cpu.regs.q_read(qm);
            let p0 = (cpu.regs.vpr & 0xFFFF) as u16;
            let mut out = cpu.regs.q_read(qd);
            for b in 0..16 {
                if mve_active(mask, 1, b) {
                    let sh = (b & 3) * 8;
                    let srcw = if (p0 >> b) & 1 == 1 { n } else { m };
                    let byte = (srcw[b >> 2] >> sh) & 0xFF;
                    out[b >> 2] = (out[b >> 2] & !(0xFF << sh)) | (byte << sh);
                }
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::Vpst { mask: vmask } => {
            cpu.regs.vpr = (cpu.regs.vpr & 0xFFFF) | (vmask << 16) | (vmask << 20);
        }
        MveKind::Vpnot => {
            let p0 = (cpu.regs.vpr & 0xFFFF) as u16;
            let nv = (!p0) & mask;
            cpu.regs.vpr = (cpu.regs.vpr & !0xFFFF) | nv as u32;
            mve_advance_vpt(cpu);
        }
        MveKind::VmrsP0 { rt } => {
            cpu.regs.r[rt] = cpu.regs.vpr & 0xFFFF;
        }
        MveKind::VmrsVpr { rt } => {
            cpu.regs.r[rt] = cpu.regs.vpr;
        }
        MveKind::VmsrP0 { rt } => {
            let v = rr(cpu, rt, pc);
            cpu.regs.vpr = (cpu.regs.vpr & !0xFFFF) | (v & 0xFFFF);
        }
        MveKind::VmsrVpr { rt } => {
            let v = rr(cpu, rt, pc);
            cpu.regs.vpr = v & 0x00FF_FFFF;
        }
        MveKind::Misc1 { op, sz, qd, qm } => {
            let src = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            let esize = 1usize << sz;
            let bits = (esize * 8) as u32;
            let emask = if bits >= 32 { 0xFFFF_FFFF } else { ((1u64 << bits) - 1) as u32 };
            let mut qc = false;
            match op {
                0 | 1 | 2 => {
                    // VREV64/VREV32/VREV16: reverse bytes in 8/4/2-byte chunks.
                    let chunk = match op { 0 => 8, 1 => 4, _ => 2 };
                    let mut full = [0u32; 4];
                    for c in 0..(16 / chunk) {
                        for k in 0..chunk {
                            let sb = c * chunk + k;
                            let db = c * chunk + (chunk - 1 - k);
                            let byte = (src[sb >> 2] >> ((sb & 3) * 8)) & 0xFF;
                            full[db >> 2] |= byte << ((db & 3) * 8);
                        }
                    }
                    for c in 0..(16 / chunk) {
                        if mve_active(mask, chunk, c) {
                            for k in 0..chunk {
                                let db = c * chunk + k;
                                let sh = (db & 3) * 8;
                                out[db >> 2] = (out[db >> 2] & !(0xFF << sh)) | (full[db >> 2] & (0xFF << sh));
                            }
                        }
                    }
                }
                _ => {
                    for e in 0..(16 / esize) {
                        if !mve_active(mask, esize, e) {
                            continue;
                        }
                        let v = crate::cpu::regs::q_elem(&src, esize, e);
                        let sx = crate::cpu::regs::sx_bits(v, bits);
                        let r = match op {
                            3 => {
                                // VCLS: leading sign-bit count.
                                let sign = (v >> (bits - 1)) & 1;
                                let mut cnt = 0u32;
                                let mut bit = bits;
                                while bit > 0 {
                                    bit -= 1;
                                    if ((v >> bit) & 1) == sign {
                                        cnt += 1;
                                    } else {
                                        break;
                                    }
                                }
                                cnt
                            }
                            4 => {
                                // VCLZ
                                if v == 0 { bits } else { v.leading_zeros() - (32 - bits) }
                            }
                            5 => (sx.abs()) as u32 & emask,
                            6 => (sx.wrapping_neg()) as u32 & emask,
                            7 => {
                                if v == (1u32 << (bits - 1)) {
                                    qc = true;
                                    emask >> 1
                                } else {
                                    sx.abs() as u32 & emask
                                }
                            }
                            8 => {
                                if v == (1u32 << (bits - 1)) {
                                    qc = true;
                                    emask >> 1
                                } else {
                                    (sx.wrapping_neg()) as u32 & emask
                                }
                            }
                            _ => !v & emask, // VMVN
                        };
                        crate::cpu::regs::q_set_elem(&mut out, esize, e, r & emask);
                    }
                }
            }
            if qc {
                cpu.regs.fpscr |= FPSCR_QC;
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        // ---- Phase 2 exec arms ----
        MveKind::NarrowImm { mode, top, shift, srcbits, qd, qm } => {
            // mode: 0 plain s, 1 plain-round, 2 sat s->s, 3 sat u->u,
            // 4 sat s->u, 5 sat-round s->u, 6 sat-round s->s.
            let src_signed = mode != 3;
            let dst_unsigned = matches!(mode, 3 | 4 | 5);
            let sat = mode >= 2;
            let round = matches!(mode, 1 | 5 | 6);
            let srcbytes = (srcbits / 8) as usize;
            let dstbytes = srcbytes / 2;
            let dstbits = srcbits / 2;
            let srccount = 16 / srcbytes;
            let dstcount = 16 / dstbytes;
            let dstmask = if dstbits >= 32 { 0xFFFF_FFFF } else { ((1u64 << dstbits) - 1) as u32 };
            let src = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            let mut qc = false;
            for e in 0..dstcount {
                let inhalf = if top { e >= srccount } else { e < srccount };
                if !inhalf || !mve_active(mask, dstbytes, e) {
                    continue;
                }
                let vraw = crate::cpu::regs::q_elem(&src, srcbytes, e % srccount);
                let (shifted, _) = mve_shift_elem(vraw, srcbits, -(shift as i64), src_signed, false, round);
                let r = if !sat {
                    shifted & dstmask
                } else if dst_unsigned {
                    let v = if src_signed { crate::cpu::regs::sx_bits(shifted, srcbits) } else { shifted as i64 };
                    if v < 0 {
                        qc = true;
                        0
                    } else if v as u64 > dstmask as u64 {
                        qc = true;
                        dstmask
                    } else {
                        v as u32
                    }
                } else {
                    let v = crate::cpu::regs::sx_bits(shifted, srcbits);
                    let (r, q) = mve_sat_s(v, dstbits);
                    qc |= q;
                    r
                };
                crate::cpu::regs::q_set_elem(&mut out, dstbytes, e, r & dstmask);
            }
            if qc {
                cpu.regs.fpscr |= FPSCR_QC;
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::WidenImm { unsigned, top, shift, srcbits, qd, qm } => {
            let srcbytes = (srcbits / 8) as usize;
            let dstbytes = srcbytes * 2;
            let dstcount = 16 / dstbytes;
            let dstmask = if srcbits * 2 >= 32 { 0xFFFF_FFFF } else { ((1u64 << (srcbits * 2)) - 1) as u32 };
            let src = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            for e in 0..dstcount {
                if !mve_active(mask, dstbytes, e) {
                    continue;
                }
                let si = e + if top { dstcount } else { 0 };
                let vraw = crate::cpu::regs::q_elem(&src, srcbytes, si);
                let v = if unsigned { vraw as i64 } else { crate::cpu::regs::sx_bits(vraw, srcbits) };
                let r = ((v << shift) as u32) & dstmask;
                crate::cpu::regs::q_set_elem(&mut out, dstbytes, e, r);
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::ShiftIns { left, esize, shift, qd, qm } => {
            let bits = (esize * 8) as u32;
            let emask: u32 = if bits >= 32 { 0xFFFF_FFFF } else { ((1u64 << bits) - 1) as u32 };
            let src = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            for e in 0..(16 / esize) {
                if !mve_active(mask, esize, e) {
                    continue;
                }
                let sv = crate::cpu::regs::q_elem(&src, esize, e);
                let dv = crate::cpu::regs::q_elem(&out, esize, e);
                let r = if shift == 0 {
                    sv
                } else if left {
                    ((sv << shift) & emask) | (dv & ((1u64 << shift) - 1) as u32)
                } else {
                    (sv >> shift) | (dv & (((emask as u64) << (bits - shift)) as u32 & emask))
                };
                crate::cpu::regs::q_set_elem(&mut out, esize, e, r & emask);
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::Vmull { unsigned, top, sz, qd, qn, qm } => {
            let srcbytes = 1usize << sz;
            let srcbits = (srcbytes * 8) as u32;
            let dstbytes = srcbytes * 2;
            let dstcount = 16 / dstbytes;
            let dstmask: u32 = if srcbits * 2 >= 32 { 0xFFFF_FFFF } else { ((1u64 << (srcbits * 2)) - 1) as u32 };
            let n = cpu.regs.q_read(qn);
            let m = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            for e in 0..dstcount {
                if !mve_active(mask, dstbytes, e) {
                    continue;
                }
                let si = e + if top { dstcount } else { 0 };
                let av = crate::cpu::regs::q_elem(&n, srcbytes, si);
                let bv = crate::cpu::regs::q_elem(&m, srcbytes, si);
                let p = if unsigned {
                    (av as u64) * (bv as u64)
                } else {
                    (crate::cpu::regs::sx_bits(av, srcbits) * crate::cpu::regs::sx_bits(bv, srcbits)) as u64
                };
                if dstbytes >= 8 {
                    // 64-bit dst lanes: q_elem/q_set_elem masks overflow
                    // at esize 8; write the u64 page directly.
                    out[2 * e] = p as u32;
                    out[2 * e + 1] = (p >> 32) as u32;
                } else {
                    crate::cpu::regs::q_set_elem(&mut out, dstbytes, e, (p as u32) & dstmask);
                }
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::VfmaVec { qd, qn, qm } => {
            let fpscr0 = cpu.regs.fpscr;
            let n = cpu.regs.q_read(qn);
            let m = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            let mut flags = 0u32;
            for e in 0..4 {
                if !mve_active(mask, 4, e) {
                    continue;
                }
                let (r, fl) = fpu_fma(fpscr0, crate::cpu::regs::q_elem(&out, 4, e), crate::cpu::regs::q_elem(&n, 4, e), crate::cpu::regs::q_elem(&m, 4, e), false, false);
                flags |= fl;
                crate::cpu::regs::q_set_elem(&mut out, 4, e, r);
            }
            cpu.regs.fpscr |= flags;
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::VcvtVec { to_f32, unsigned, qd, qm } => {
            let fpscr0 = cpu.regs.fpscr;
            let src = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            let mut flags = 0u32;
            for e in 0..4 {
                if !mve_active(mask, 4, e) {
                    continue;
                }
                let sv = crate::cpu::regs::q_elem(&src, 4, e);
                let (r, fl) = if to_f32 {
                    let v = if unsigned { sv as f64 } else { (sv as i32) as f64 };
                    dp_to_f32(v.to_bits(), fpscr0)
                } else {
                    let (dpbits, _) = f32_to_dp(sv, fpscr0);
                    dp_to_int(dpbits, fpscr0, !unsigned, 0)
                };
                flags |= fl;
                crate::cpu::regs::q_set_elem(&mut out, 4, e, r);
            }
            cpu.regs.fpscr |= flags;
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::VmovLane { to_gp, qd, rt, esize, idx } => {
            if to_gp {
                let out = cpu.regs.q_read(qd);
                cpu.regs.r[rt] = crate::cpu::regs::q_elem(&out, esize, idx);
            } else {
                let emask: u32 = if esize >= 4 { 0xFFFF_FFFF } else { ((1u32 << (esize * 8)) - 1) };
                let v = rr(cpu, rt, pc) & emask;
                let mut out = cpu.regs.q_read(qd);
                crate::cpu::regs::q_set_elem(&mut out, esize, idx, v);
                cpu.regs.q_write(qd, out);
            }
        }
        // ---- Phase 3 exec arms ----
        MveKind::StructLdSt { load, n, lane, w, rn, qd, esize } => {
            // Beat-slice deinterleave (DDI0553 VLD2/VLD4): lane L covers
            // per-register element slice [L*slice,(L+1)*slice); memory
            // column offset = L*slice*n*esize. Inactive load lanes zero,
            // inactive store lanes skip (VLDR/VSTR law).
            let vlmax = 16 / esize;
            let slice = vlmax / n;
            let base = rr(cpu, rn, pc);
            let mut col = base.wrapping_add((lane * slice * n * esize) as u32);
            let mut outs: Vec<[u32; 4]> = (0..n).map(|r| cpu.regs.q_read(qd + r)).collect();
            for jj in 0..slice {
                let j = lane * slice + jj;
                for r in 0..n {
                    if mve_active(mask, esize, j) {
                        if load {
                            let mut raw = 0u32;
                            for k in 0..esize {
                                raw |= (mem.read8(col.wrapping_add(k as u32)) as u32) << (8 * k);
                            }
                            crate::cpu::regs::q_set_elem(&mut outs[r], esize, j, raw);
                        } else {
                            let v = crate::cpu::regs::q_elem(&outs[r], esize, j);
                            for k in 0..esize {
                                mem.write8(col.wrapping_add(k as u32), ((v >> (8 * k)) & 0xFF) as u8);
                            }
                        }
                    } else if load {
                        crate::cpu::regs::q_set_elem(&mut outs[r], esize, j, 0);
                    }
                    col = col.wrapping_add(esize as u32);
                }
            }
            if load {
                for r in 0..n {
                    let o = outs[r];
                    cpu.regs.q_write(qd + r, o);
                }
            }
            if w {
                cpu.regs.r[rn] = base.wrapping_add((vlmax * n * esize) as u32);
            }
            mve_advance_vpt(cpu);
        }
        MveKind::Gather { load, rn, qd, qm, esize, msize, signed, uxtw } => {
            // VLDRB/H/W + VSTRB/H/W (DDI0553): address per active lane
            // = Rn + (Qm[i] << (uxtw ? log2(msize) : 0)). Transfers are
            // msize bytes; loads extend (sign when signed) to esize
            // lanes, stores write the low msize bytes. Inactive load
            // lanes zero, inactive store lanes skip.
            let base = rr(cpu, rn, pc);
            let idxv = cpu.regs.q_read(qm);
            let sh = if uxtw { msize.trailing_zeros() } else { 0 };
            let mut out = cpu.regs.q_read(qd);
            if esize >= 8 {
                // VLDRD/VSTRD gather (.64 lanes): full 64-bit indices,
                // 8-byte transfers through the word pair directly.
                for e in 0..2 {
                    let ix = (idxv[2 * e] as u64) | ((idxv[2 * e + 1] as u64) << 32);
                    let addr = base.wrapping_add((ix << sh) as u32);
                    if mve_active(mask, 8, e) {
                        if load {
                            for k in 0..8 {
                                let byte = mem.read8(addr.wrapping_add(k as u32));
                                let wi = 2 * e + (k >> 2) as usize;
                                let bs = (k & 3) * 8;
                                out[wi] = (out[wi] & !(0xFFu32 << bs)) | ((byte as u32) << bs);
                            }
                        } else {
                            for k in 0..8 {
                                let wi = 2 * e + (k >> 2) as usize;
                                let byte = ((out[wi] >> ((k & 3) * 8)) & 0xFF) as u8;
                                mem.write8(addr.wrapping_add(k as u32), byte);
                            }
                        }
                    } else if load {
                        out[2 * e] = 0;
                        out[2 * e + 1] = 0;
                    }
                }
                if load {
                    cpu.regs.q_write(qd, out);
                }
                mve_advance_vpt(cpu);
                adv(cpu, pc, 4);
                return true;
            }
            for e in 0..(16 / esize) {
                let ix = crate::cpu::regs::q_elem(&idxv, esize, e);
                let addr = base.wrapping_add(ix << sh);
                if mve_active(mask, esize, e) {
                    if load {
                        let mut raw = 0u32;
                        for k in 0..msize {
                            raw |= (mem.read8(addr.wrapping_add(k as u32)) as u32) << (8 * k);
                        }
                        let v = if signed {
                            crate::cpu::regs::sx_bits(raw, (msize * 8) as u32) as u32
                        } else {
                            raw
                        };
                        crate::cpu::regs::q_set_elem(&mut out, esize, e, v);
                    } else {
                        let v = crate::cpu::regs::q_elem(&out, esize, e);
                        for k in 0..msize {
                            mem.write8(addr.wrapping_add(k as u32), ((v >> (8 * k)) & 0xFF) as u8);
                        }
                    }
                } else if load {
                    crate::cpu::regs::q_set_elem(&mut out, esize, e, 0);
                }
            }
            if load {
                cpu.regs.q_write(qd, out);
            }
            mve_advance_vpt(cpu);
        }
        MveKind::SgImm { load, w, qd, qm, offset, esize } => {
            // Vector-base immediate (QEMU DO_VLDR_SG/DO_VSTR_SG with
            // ADDR_ADD, base=offset): addr[e] = Qm[e] + offset; the
            // wb form stores addr back into Qm[e] for every lane.
            // .64 lanes pair up on the even .32 word of Qm (DO_*64_SG).
            let base = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            let mut base_out = base;
            if esize >= 8 {
                for pair in 0..2usize {
                    let paddr = base[2 * pair].wrapping_add(offset as u32);
                    if w {
                        base_out[2 * pair] = paddr;
                    }
                    for hk in 0..2usize {
                        let e = 2 * pair + hk;
                        let addr = paddr.wrapping_add((4 * hk) as u32);
                        let wi = e;
                        if mve_active(mask, 8, pair) {
                            if load {
                                for k in 0..4usize {
                                    let byte = mem.read8(addr.wrapping_add(k as u32));
                                    let bs = k * 8;
                                    out[wi] = (out[wi] & !(0xFFu32 << bs)) | ((byte as u32) << bs);
                                }
                            } else {
                                for k in 0..4usize {
                                    let byte = ((out[wi] >> (k * 8)) & 0xFF) as u8;
                                    mem.write8(addr.wrapping_add(k as u32), byte);
                                }
                            }
                        } else if load {
                            out[wi] = 0;
                        }
                    }
                }
            } else {
                for e in 0..(16 / esize) {
                    let addr = crate::cpu::regs::q_elem(&base, esize, e).wrapping_add(offset as u32);
                    if w {
                        crate::cpu::regs::q_set_elem(&mut base_out, esize, e, addr);
                    }
                    if mve_active(mask, esize, e) {
                        if load {
                            let mut raw = 0u32;
                            for k in 0..esize {
                                raw |= (mem.read8(addr.wrapping_add(k as u32)) as u32) << (8 * k);
                            }
                            crate::cpu::regs::q_set_elem(&mut out, esize, e, raw);
                        } else {
                            let v = crate::cpu::regs::q_elem(&out, esize, e);
                            for k in 0..esize {
                                mem.write8(addr.wrapping_add(k as u32), ((v >> (8 * k)) & 0xFF) as u8);
                            }
                        }
                    } else if load {
                        crate::cpu::regs::q_set_elem(&mut out, esize, e, 0);
                    }
                }
            }
            if load {
                cpu.regs.q_write(qd, out);
            }
            if w {
                cpu.regs.q_write(qm, base_out);
            }
            mve_advance_vpt(cpu);
        }
        MveKind::FpScalar { op, qd, qn, rm } => {
            // FP scalar-by-GP (.F32): Rm broadcasts to every lane.
            // VFMA = Qn*Rm+Qd, VFMAS = Qn*Qd+Rm, both fused.
            let fpscr0 = cpu.regs.fpscr;
            let n = cpu.regs.q_read(qn);
            let mut out = cpu.regs.q_read(qd);
            let rmv = rr(cpu, rm, pc);
            let mut flags = 0u32;
            for e in 0..4 {
                if !mve_active(mask, 4, e) {
                    continue;
                }
                let nv = crate::cpu::regs::q_elem(&n, 4, e);
                let dv = crate::cpu::regs::q_elem(&out, 4, e);
                let (r, fl) = match op {
                    0 => fpu_mul(fpscr0, nv, rmv, false),
                    1 => fpu_fma(fpscr0, dv, nv, rmv, false, false),
                    2 => fpu_fma(fpscr0, rmv, nv, dv, false, false),
                    3 => fpu_add(fpscr0, nv, rmv, false),
                    _ => fpu_add(fpscr0, nv, rmv, true),
                };
                flags |= fl;
                crate::cpu::regs::q_set_elem(&mut out, 4, e, r);
            }
            cpu.regs.fpscr |= flags;
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::FpCmpScalar { cond, qn, rm, mask: vmask } => {
            // FP scalar compare (.F32): Qn lanes vs Rm broadcast
            // (Rm=15 is +0.0). Exact compare via the f32->f64 dp
            // round-trip (FpMaxNm precedent); unordered lanes make
            // NE true and every other condition false (IEEE).
            let fpscr0 = cpu.regs.fpscr;
            let n = cpu.regs.q_read(qn);
            let rmv = if rm == 15 { 0 } else { rr(cpu, rm, pc) };
            let mut beat: u32 = 0;
            for e in 0..4 {
                let av = fpu_flush(crate::cpu::regs::q_elem(&n, 4, e), fpscr0);
                let bv = fpu_flush(rmv, fpscr0);
                let (ad, _) = f32_to_dp(av, fpscr0);
                let (bd, _) = f32_to_dp(bv, fpscr0);
                let (x, y) = (f64::from_bits(ad), f64::from_bits(bd));
                let r = match cond {
                    0 => x == y,
                    2 => x != y,
                    4 => x >= y,
                    5 => x > y,
                    6 => x < y,
                    _ => x <= y,
                };
                if r {
                    beat |= 0xF << (e * 4);
                }
            }
            let p0 = (beat as u16) & mask;
            cpu.regs.vpr = (cpu.regs.vpr & !0xFFFF) | p0 as u32;
            mve_advance_vpt(cpu);
            if vmask != 0 {
                cpu.regs.vpr = (cpu.regs.vpr & 0xFFFF) | (vmask << 16) | (vmask << 20);
            }
        }
        MveKind::ShlScalar { sat, round, signed, sz, qda, rm } => {
            // In-place scalar shift: Qd lanes shifted by the GP Rm
            // amount (masked + sign-extended at element size).
            let esize = 1usize << sz;
            let bits = (esize * 8) as u32;
            let emask: u32 = if bits >= 32 { 0xFFFF_FFFF } else { ((1u64 << bits) - 1) as u32 };
            let amt = crate::cpu::regs::sx_bits(rr(cpu, rm, pc) & emask, bits);
            let mut out = cpu.regs.q_read(qda);
            let mut qc = false;
            for e in 0..(16 / esize) {
                if !mve_active(mask, esize, e) {
                    continue;
                }
                let (r, q) = mve_shift_elem(crate::cpu::regs::q_elem(&out, esize, e), bits, amt, signed, sat, round);
                qc |= q;
                crate::cpu::regs::q_set_elem(&mut out, esize, e, r);
            }
            if qc {
                cpu.regs.fpscr |= FPSCR_QC;
            }
            cpu.regs.q_write(qda, out);
            mve_advance_vpt(cpu);
        }
        MveKind::Reduce { acc, mul, minmax, unsigned, esize, rd, qa, qb } => {
            // Horizontal reductions (DDI0553): only active lanes fold.
            // Add/mul accumulate in 64-bit, truncated to 32-bit Rd.
            // Max/min with no active lane yields 0 (DDI-undefined case;
            // compiler code never observes it under a live VPT).
            let bits = (esize * 8) as u32;
            let a = cpu.regs.q_read(qa);
            let bsrc = if mul { cpu.regs.q_read(qb) } else { a };
            let mut result: u32 = if acc && minmax < 0 { rr(cpu, rd, pc) } else { 0 };
            let mut acc_s: i64 = result as i32 as i64;
            let mut acc_u: u64 = result as u64;
            let mut best_s: i64 = 0;
            let mut best_u: u32 = 0;
            let mut seen = false;
            for e in 0..(16 / esize) {
                if !mve_active(mask, esize, e) {
                    continue;
                }
                let av = crate::cpu::regs::q_elem(&a, esize, e);
                let bv = crate::cpu::regs::q_elem(&bsrc, esize, e);
                if minmax >= 0 {
                    if unsigned {
                        if !seen || (minmax == 0 && av > best_u) || (minmax == 1 && av < best_u) {
                            best_u = av;
                            seen = true;
                        }
                    } else {
                        let sx = crate::cpu::regs::sx_bits(av, bits);
                        if !seen || (minmax == 0 && sx > best_s) || (minmax == 1 && sx < best_s) {
                            best_s = sx;
                            seen = true;
                        }
                    }
                } else if mul {
                    if unsigned {
                        acc_u = acc_u.wrapping_add((av as u64) * (bv as u64));
                    } else {
                        acc_s = acc_s.wrapping_add(crate::cpu::regs::sx_bits(av, bits) * crate::cpu::regs::sx_bits(bv, bits));
                    }
                } else if unsigned {
                    acc_u = acc_u.wrapping_add(av as u64);
                } else {
                    acc_s = acc_s.wrapping_add(crate::cpu::regs::sx_bits(av, bits));
                }
            }
            result = if minmax >= 0 {
                if !seen {
                    0
                } else if unsigned {
                    best_u
                } else {
                    best_s as u32
                }
            } else if unsigned {
                acc_u as u32
            } else {
                acc_s as u32
            };
            cpu.regs.r[rd] = result;
            mve_advance_vpt(cpu);
        }
        MveKind::ComplexFp { op, rot, qd, qn, qm } => {
            // VCADD/VCMUL/VCMLA.F32 (DDI0553): complex pairs are
            // (even,odd) .32 lanes; rot rotates the Qm operand by
            // rot*90 degrees CCW first. Unfused mul-then-add rounding
            // (VCMLA is NOT single-rounding FMA on silicon).
            let fpscr0 = cpu.regs.fpscr;
            let n = cpu.regs.q_read(qn);
            let m = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            let mut flags = 0u32;
            let rot_pair = |re: u32, im: u32| -> (u32, u32) {
                match rot {
                    1 => (im ^ 0x8000_0000, re),
                    2 => (re ^ 0x8000_0000, im ^ 0x8000_0000),
                    3 => (im, re ^ 0x8000_0000),
                    _ => (re, im),
                }
            };
            for p in 0..2 {
                if !mve_active(mask, 4, 2 * p) || !mve_active(mask, 4, 2 * p + 1) {
                    continue;
                }
                let (an_re, an_im) = (
                    crate::cpu::regs::q_elem(&n, 4, 2 * p),
                    crate::cpu::regs::q_elem(&n, 4, 2 * p + 1),
                );
                let (bm_re0, bm_im0) = (
                    crate::cpu::regs::q_elem(&m, 4, 2 * p),
                    crate::cpu::regs::q_elem(&m, 4, 2 * p + 1),
                );
                let (bm_re, bm_im) = rot_pair(bm_re0, bm_im0);
                let (r_re, r_im) = match op {
                    0 => {
                        let (a, f1) = fpu_add(fpscr0, an_re, bm_re, false);
                        let (b, f2) = fpu_add(fpscr0, an_im, bm_im, false);
                        flags |= f1 | f2;
                        (a, b)
                    }
                    1 => {
                        let (p1, f1) = fpu_mul(fpscr0, an_re, bm_re, false);
                        let (p2, f2) = fpu_mul(fpscr0, an_im, bm_im, false);
                        let (q1, f3) = fpu_mul(fpscr0, an_re, bm_im, false);
                        let (q2, f4) = fpu_mul(fpscr0, an_im, bm_re, false);
                        let (a, f5) = fpu_add(fpscr0, p1, p2, true);
                        let (b, f6) = fpu_add(fpscr0, q1, q2, false);
                        flags |= f1 | f2 | f3 | f4 | f5 | f6;
                        (a, b)
                    }
                    _ => {
                        let acc_re = crate::cpu::regs::q_elem(&out, 4, 2 * p);
                        let acc_im = crate::cpu::regs::q_elem(&out, 4, 2 * p + 1);
                        let (p1, f1) = fpu_mul(fpscr0, an_re, bm_re, false);
                        let (p2, f2) = fpu_mul(fpscr0, an_im, bm_im, false);
                        let (q1, f3) = fpu_mul(fpscr0, an_re, bm_im, false);
                        let (q2, f4) = fpu_mul(fpscr0, an_im, bm_re, false);
                        let (t1, f5) = fpu_add(fpscr0, p1, p2, true);
                        let (t2, f6) = fpu_add(fpscr0, q1, q2, false);
                        let (a, f7) = fpu_add(fpscr0, acc_re, t1, false);
                        let (b, f8) = fpu_add(fpscr0, acc_im, t2, false);
                        flags |= f1 | f2 | f3 | f4 | f5 | f6 | f7 | f8;
                        (a, b)
                    }
                };
                crate::cpu::regs::q_set_elem(&mut out, 4, 2 * p, r_re);
                crate::cpu::regs::q_set_elem(&mut out, 4, 2 * p + 1, r_im);
            }
            cpu.regs.fpscr |= flags;
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::FpArith { op, qd, qn, qm } => {
            let fpscr0 = cpu.regs.fpscr;
            let n = cpu.regs.q_read(qn);
            let m = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            let mut flags = 0u32;
            for e in 0..4 {
                if !mve_active(mask, 4, e) {
                    continue;
                }
                let (r, f) = match op {
                    0 => fpu_add(fpscr0, crate::cpu::regs::q_elem(&n, 4, e), crate::cpu::regs::q_elem(&m, 4, e), false),
                    1 => fpu_add(fpscr0, crate::cpu::regs::q_elem(&n, 4, e), crate::cpu::regs::q_elem(&m, 4, e), true),
                    2 => fpu_mul(fpscr0, crate::cpu::regs::q_elem(&n, 4, e), crate::cpu::regs::q_elem(&m, 4, e), false),
                    _ => fpu_fma(fpscr0, crate::cpu::regs::q_elem(&out, 4, e), crate::cpu::regs::q_elem(&n, 4, e), crate::cpu::regs::q_elem(&m, 4, e), true, false),
                };
                flags |= f;
                crate::cpu::regs::q_set_elem(&mut out, 4, e, r);
            }
            cpu.regs.fpscr |= flags;
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::NarrowMove { mode, top, dst_esize, qd, qm } => {
            // VMOVNB/T + VQMOVNB/T/U (DDI0553): dst lanes (bottom or
            // top half) = narrow(src lanes 0..half) from 2x-sized src
            // elements. mode 0 plain truncate, 1 sat s->s, 2 sat s->u,
            // 3 sat u->s. Saturation sets FPSCR.QC.
            let src_esize = dst_esize * 2;
            let dstbits = (dst_esize * 8) as u32;
            let dstcount = 16 / dst_esize;
            let half = dstcount / 2;
            let src = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            let mut qc = false;
            for k in 0..half {
                let di = k + if top { half } else { 0 };
                if !mve_active(mask, dst_esize, di) {
                    continue;
                }
                let sval: u32 = if src_esize >= 8 {
                    // .64 src lane: narrow takes its low 32 bits.
                    src[2 * k]
                } else {
                    crate::cpu::regs::q_elem(&src, src_esize, k)
                };
                let srcbits = (src_esize * 8) as u32;
                let r = match mode {
                    0 => sval & ((1u64 << dstbits) - 1) as u32,
                    1 => {
                        let (v, q) = mve_sat_s(crate::cpu::regs::sx_bits(sval, srcbits), dstbits);
                        qc |= q;
                        v
                    }
                    2 => {
                        let v = crate::cpu::regs::sx_bits(sval, srcbits);
                        let dmax = ((1u64 << dstbits) - 1) as i64;
                        if v < 0 {
                            qc = true;
                            0
                        } else if v > dmax {
                            qc = true;
                            dmax as u32
                        } else {
                            v as u32
                        }
                    }
                    _ => {
                        let v = sval as i64;
                        let dmax: i64 = if dstbits >= 32 { i32::MAX as i64 } else { (1i64 << (dstbits - 1)) - 1 };
                        if v > dmax {
                            qc = true;
                            dmax as u32
                        } else {
                            v as u32
                        }
                    }
                };
                crate::cpu::regs::q_set_elem(&mut out, dst_esize, di, r);
            }
            if qc {
                cpu.regs.fpscr |= FPSCR_QC;
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::Vidup { dec, qd, rt, esize, code } => {
            // Elem[i] = Rt +/- i*(1<<code), truncated to esize (DDI0553).
            let bits = (esize * 8) as u32;
            let emask: u32 = if bits >= 32 { 0xFFFF_FFFF } else { ((1u64 << bits) - 1) as u32 };
            let start = rr(cpu, rt, pc) & emask;
            let step = 1u32 << code;
            let mut out = cpu.regs.q_read(qd);
            for e in 0..(16 / esize) {
                if mve_active(mask, esize, e) {
                    let d = (e as u32).wrapping_mul(step);
                    let v = if dec { start.wrapping_sub(d) } else { start.wrapping_add(d) } & emask;
                    crate::cpu::regs::q_set_elem(&mut out, esize, e, v);
                }
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::Viwdup { dec, qd, rn, rm, esize, code } => {
            // offset=Rn; per element: store offset, then advance with
            // wrap at Rm (VIWDUP: +step, ==Rm -> 0; VDWDUP: at 0 ->
            // Rm first, then -step). Rn written back after all
            // elements (advance is unconditional, QEMU do_viwdup).
            let step = 1u32 << code;
            let wrap = rr(cpu, rm, pc);
            let mut offset = rr(cpu, rn, pc);
            let mut out = cpu.regs.q_read(qd);
            for e in 0..(16 / esize) {
                if mve_active(mask, esize, e) {
                    crate::cpu::regs::q_set_elem(&mut out, esize, e, offset);
                }
                offset = if dec {
                    let o = if offset == 0 { wrap } else { offset };
                    o.wrapping_sub(step)
                } else {
                    let o = offset.wrapping_add(step);
                    if o == wrap { 0 } else { o }
                };
            }
            cpu.regs.q_write(qd, out);
            cpu.regs.r[rn] = offset;
            mve_advance_vpt(cpu);
        }
        MveKind::Vshlc { qd, rt, imm } => {
            // 32-bit lanes: lane = (old << imm) | next imm bits of the
            // Rt carry word; carry shifts right per active lane.
            let mut carry: u64 = rr(cpu, rt, pc) as u64;
            let mut out = cpu.regs.q_read(qd);
            let cmask: u32 = if imm >= 32 { 0xFFFF_FFFF } else { ((1u64 << imm) - 1) as u32 };
            for e in 0..4 {
                if mve_active(mask, 4, e) {
                    let old = crate::cpu::regs::q_elem(&out, 4, e);
                    let shifted = if imm >= 32 { 0 } else { old << imm };
                    crate::cpu::regs::q_set_elem(&mut out, 4, e, shifted | (carry as u32 & cmask));
                    carry >>= imm.min(63);
                }
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::ImmShift { left, round, signed, esize, amt, qd, qm } => {
            let src = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            let bits = (esize * 8) as u32;
            for e in 0..(16 / esize) {
                if !mve_active(mask, esize, e) {
                    continue;
                }
                let a = if left { amt as i64 } else { -(amt as i64) };
                let (r, _) = mve_shift_elem(crate::cpu::regs::q_elem(&src, esize, e), bits, a, signed, false, round);
                crate::cpu::regs::q_set_elem(&mut out, esize, e, r);
            }
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::FpMaxNm { min, qd, qn, qm } => {
            // VMAXNM/VMINNM.F32 (DDI0553; rsemu FPMaxNum): only a QUIET
            // NaN yields the other operand unchanged; an SNaN propagates
            // quieted + IOC even against a number; two quiet NaNs
            // propagate the first, quieted.
            let fpscr0 = cpu.regs.fpscr;
            let n = cpu.regs.q_read(qn);
            let m = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            let mut flags = 0u32;
            for e in 0..4 {
                if !mve_active(mask, 4, e) {
                    continue;
                }
                let av = fpu_flush(crate::cpu::regs::q_elem(&n, 4, e), fpscr0);
                let bv = fpu_flush(crate::cpu::regs::q_elem(&m, 4, e), fpscr0);
                let a_nan = av & 0x7F80_0000 == 0x7F80_0000 && av & 0x7FFF_FF != 0;
                let b_nan = bv & 0x7F80_0000 == 0x7F80_0000 && bv & 0x7FFF_FF != 0;
                let a_snan = a_nan && av & 0x0040_0000 == 0;
                let b_snan = b_nan && bv & 0x0040_0000 == 0;
                let r = if a_snan || b_snan {
                    flags |= FPSCR_IOC;
                    if a_snan { av | 0x0040_0000 } else { bv | 0x0040_0000 }
                } else if a_nan && b_nan {
                    av | 0x0040_0000
                } else if a_nan {
                    bv
                } else if b_nan {
                    av
                } else {
                    // Exact compare via f64 round-trip (f32 values are
                    // exact in f64); +/-0 sign law for equal zeros.
                    let (ad, _) = f32_to_dp(av, fpscr0);
                    let (bd, _) = f32_to_dp(bv, fpscr0);
                    let (x, y) = (f64::from_bits(ad), f64::from_bits(bd));
                    if x == y {
                        if x == 0.0 {
                            if min {
                                av | bv
                            } else {
                                av & bv
                            }
                        } else {
                            av
                        }
                    } else if (x > y) != min {
                        av
                    } else {
                        bv
                    }
                };
                crate::cpu::regs::q_set_elem(&mut out, 4, e, r);
            }
            cpu.regs.fpscr |= flags;
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::FpNeg { qd, qm } => {
            let mut out = cpu.regs.q_read(qd);
            let src = cpu.regs.q_read(qm);
            let mut flags = 0u32;
            for e in 0..4 {
                if !mve_active(mask, 4, e) {
                    continue;
                }
                let v = crate::cpu::regs::q_elem(&src, 4, e);
                let snan = v & 0x7F80_0000 == 0x7F80_0000 && v & 0x7FFF_FF != 0 && v & 0x0040_0000 == 0;
                let r = if snan {
                    flags |= FPSCR_IOC;
                    v ^ 0x8000_0000 | 0x0040_0000
                } else {
                    v ^ 0x8000_0000
                };
                crate::cpu::regs::q_set_elem(&mut out, 4, e, r);
            }
            cpu.regs.fpscr |= flags;
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
        MveKind::VrintVec { mode, qd, qm } => {
            // VRINTA/N/P/M/Z/X.F32 vector (DDI0553): lane-wise mirror
            // of the scalar FE/plain arms — A ties-away, N ties-even,
            // P ceil, M floor, Z trunc (none signal IXC); X rounds by
            // FPSCR.RMode and signals IXC on inexact. SNaN quiets +
            // IOC; QNaN/Inf pass through. Rounding via f64 is exact:
            // |x|>=2^23 is already integral in f32.
            let fpscr0 = cpu.regs.fpscr;
            let src = cpu.regs.q_read(qm);
            let mut out = cpu.regs.q_read(qd);
            let mut flags = 0u32;
            for e in 0..4 {
                if !mve_active(mask, 4, e) {
                    continue;
                }
                let v = fpu_flush(crate::cpu::regs::q_elem(&src, 4, e), fpscr0);
                let r = if f32_nan(v) {
                    if f32_snan(v) {
                        flags |= FPSCR_IOC;
                    }
                    v | 0x0040_0000
                } else if f32_inf(v) {
                    v
                } else {
                    let x = f64::from_bits(f32_to_dp(v, fpscr0).0);
                    let y = if x.abs() >= 8388608.0 {
                        x
                    } else {
                        match mode {
                            0 => if x >= 0.0 { (x + 0.5).floor() } else { (x - 0.5).ceil() },
                            1 => x.round_ties_even(),
                            2 => x.ceil(),
                            3 => x.floor(),
                            4 => x.trunc(),
                            _ => match fpu_rmode(fpscr0) {
                                0 => x.round_ties_even(),
                                1 => x.ceil(),
                                2 => x.floor(),
                                _ => x.trunc(),
                            },
                        }
                    };
                    if mode == 5 && y != x {
                        flags |= FPSCR_IXC;
                    }
                    (y as f32).to_bits()
                };
                crate::cpu::regs::q_set_elem(&mut out, 4, e, r);
            }
            cpu.regs.fpscr |= flags;
            cpu.regs.q_write(qd, out);
            mve_advance_vpt(cpu);
        }
    }
    adv(cpu, pc, 4);
    true
}

pub fn exec32(
    cpu: &mut Cpu,
    sys: &WasmSystem,
    mem: &mut FlatMemory,
    op1: u16,
    op2: u16,
    pc: u32,
) -> bool {
    let o1 = op1 as u32;
    let o2 = op2 as u32;
    cpu.it_pred = cpu.it_n > 0;
    if !it_ok(cpu, sys) {
            adv(cpu, pc, 4);
            return true;
        }
        // ARMv6-M strict: the 32-bit space is undefined except BL
        // (defined on v6-M — how M0 code calls; without the carve-out
        // every real M0 firmware HardFaults at its first bl, caught
        // booting Arduino NUCLEO_F072RB: stacked PC at `bl SystemInit`),
        // DSB/DMB/ISB barriers (NOPs on v6-M silicon; same boot caught
        // the DSB in HAL_NVIC_DisableIRQ — see the gate below) and
        // MRS/MSR (restricted register set). The carve-outs mirror
        // the BL/MRS/MSR arm shapes below exactly (BL: o1&0xF800==0xF000
        // && o2&0xF000==0xF000, exec32 arm at the F000 branch block) and
        // exclude the v7-M-only system registers our decoder maps to
        // BASEPRI/BASEPRI_MAX/FAULTMASK (sysm 17/18/19); everything else
        // — MOVW, wide ALU, FPU, DSP, coprocessor, B.W, BLX-imm —
        // faults to HardFault via `fault`. One predicted branch on
        // the hot path.
        if cpu.m0_strict {
            let sysm = o2 & 0xFF;
            let mrs_v6 = o1 & 0xFFF0 == 0xF3E0
                && o2 & 0xF000 == 0x8000
                && matches!(sysm, 0 | 1 | 2 | 3 | 5 | 6 | 7 | 8 | 9 | 16 | 20);
            let msr_v6 = o1 & 0xFFF0 == 0xF380
                && o2 & 0xFF00 == 0x8800
                && matches!(sysm, 0 | 1 | 2 | 3 | 8 | 9 | 16 | 20);
            let bl_v6 = o1 & 0xF800 == 0xF000 && o2 & 0xF000 == 0xF000;
            // Barriers (DSB/DMB/ISB, F3BF 8F4x/5x/6x): v7-M encodings
            // that GAS accepts for cortex-m0plus and ST HAL emits for
            // F0/G0 (__DSB() in HAL_NVIC_DisableIRQ) — executed as
            // NOPs on ARMv6-M silicon (in-order, no barriers to
            // implement). Without the carve-out Arduino F0/G0 boots
            // HardFault at the first HAL_NVIC_* call. CLREX (8F2F)
            // and DBG hints stay faulted (genuinely v7-M).
            let barrier_v6 = o1 == 0xF3BF && matches!(o2 & 0xFFF0, 0x8F40 | 0x8F50 | 0x8F60);
            if !mrs_v6 && !msr_v6 && !bl_v6 && !barrier_v6 {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
        }
        // Cortex-M3 strict: the M4-only surfaces are undefined on the
        // ARMv7-M base profile — the whole VFP coprocessor space
        // (decoder arm: o1 in EC00-EFFF, plus the FE00 rounding-VCVT
        // space) and the DSP-extension multiply families
        // (TBB/TBH are ARMv7-M and stay legal — see m3_unsupported)
        // (FB ops 1-4 = SMLAXY/SMULXY, SMLAD/SMUAD, SMLAW/SMULW,
        // SMLSD/SMUSD; op 12 sub==0xC = SMLALD; op 13 non-SDIV shape =
        // SMLSLD). SDIV/UDIV (ops 9/13 F:F shapes), SMLAL/UMLAL/UMAAL,
        // SMMLA/SMMLS and USAD8 stay legal — ARMv7-M/ARMv6T2. One
        // predicted branch on the hot path, mirroring the m0 gate.
        if cpu.m3_strict && m3_unsupported(o1, o2) {
            return fault(cpu, sys, mem, pc, op1, op2, 4);
        }
        // ARMv8.1-M low-overhead loops (DDI0553, MVE chapter; no rsemu
        // source — spec + assembler/decoder probes in
        // .pw-scratch/heliumspike_s7a, clang -mcpu=cortex-m55):
        //   DLS     F04x E001   LR := R[Rn]            (x = Rn, bit6=1)
        //   DLSTP   F0dx E001   LR := R[Rn], dt := d   (d: 0=.8 1=.16 2=.32 3=.64)
        //   LE      F00F Cxxx   LR -= 1; branch while LR != 0
        //   LETP    F01F Cxxx   LR -= VLMAX(dt); branch while LR > 0
        //   WLS     F04x Cxxx   Rn==0 ? branch label : LR := R[Rn]
        //   WLSTP   F0dx Cxxx   Rn==0 ? branch label : LR := R[Rn], dt := d
        // Branch imm (LE/LETP backward, WLS/WLSTP forward label):
        //   mag_hw = imm11 - (1 - J2), imm11 = op2[10:0], J2 = op2[11];
        //   target = PC+4 -/+ 2*mag_hw. Fitted to clang assembler output
        //   and LLVM/GNU decoder sweeps over the full imm11/J2 grid
        //   (19/19 firmware sites: memset DLS/LE, CMSIS WLS/WLSTP/LETP).
        // Even imm11 is not a loop encoding (LLVM <unknown>, assemblers
        // never emit it): left to the branch-space fault below,
        // unchanged. Rn==15 likewise faults (GNU: DLS lr,pc is
        // UNPREDICTABLE). Flags are never touched by this family.
        // v8m-gated: with v8m off every shape keeps its current
        // BLX-space fault fate bit-identically.
        if cpu.v8m {
            let rn = (o1 & 0xF) as usize;
            let dt = ((o1 >> 4) & 0x3) as usize;
            // VCTP.<sz> Rn (DDI0553): o2 == 0xE801, size = o1[5:4],
            // Rn = o1[3:0] (probes p1.s: F022 E801 = vctp.32 r2).
            // P0 := (masklen bits) & elem_mask, then AdvanceVPT.
            // masklen = Rn <= VLMAX ? Rn<<sz : 16.
            if o2 == 0xE801 && (o1 & 0xFFC0) == 0xF000 {
                if dt == 3 || rn == 13 || rn == 15 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                if let Some(r) = mve_gate(cpu, sys, mem, pc, op1, op2) {
                    return r;
                }
                if fp_lazy_complete(cpu, sys, mem, pc, op1, op2) {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                cpu.regs.control |= 4;
                let cnt = rr(cpu, rn, pc);
                let vlmax = 1u32 << (4 - dt as u32);
                let masklen = if cnt <= vlmax { cnt << dt } else { 16 };
                let newmask: u16 = if masklen >= 16 {
                    0xFFFF
                } else if masklen == 0 {
                    0
                } else {
                    ((1u32 << masklen) - 1) as u16
                };
                let em = mve_elem_mask(cpu);
                cpu.regs.vpr = (cpu.regs.vpr & !0xFFFF) | ((newmask & em) as u32);
                mve_advance_vpt(cpu);
                adv(cpu, pc, 4);
                return true;
            }
            // LCTP (F00F FE01): clear tail-predication datatype.
            if o1 == 0xF00F && o2 == 0xFE01 {
                if let Some(r) = mve_gate(cpu, sys, mem, pc, op1, op2) {
                    return r;
                }
                cpu.tail_dt = None;
                adv(cpu, pc, 4);
                return true;
            }
            if o2 == 0xE001
                && (o1 & 0xFFC0 == 0xF000 || o1 & 0xFFF0 == 0xF040)
                && rn != 15
            {
                cpu.regs.r[14] = rr(cpu, rn, pc);
                if o1 & 0x40 == 0 {
                    cpu.tail_dt = Some(dt as u8);
                }
                adv(cpu, pc, 4);
                return true;
            }
            let imm11 = (o2 & 0x7FF) as i32;
            if o2 & 0xF000 == 0xC000 && imm11 & 1 == 1 {
                let mag = imm11 - (1 - ((o2 >> 11) & 1) as i32);
                let back = pc.wrapping_add(4).wrapping_sub((mag * 2) as u32);
                let fwd = pc.wrapping_add(4).wrapping_add((mag * 2) as u32);
                if o1 == 0xF00F {
                    cpu.regs.r[14] = cpu.regs.r[14].wrapping_sub(1);
                    if cpu.regs.r[14] != 0 {
                        return branch(cpu, sys, mem, back | 1, pc, op1, op2, 4);
                    }
                    adv(cpu, pc, 4);
                    return true;
                }
                if o1 == 0xF01F {
                    let Some(tdt) = cpu.tail_dt else {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    };
                    const VLMAX: [u32; 4] = [16, 8, 4, 2];
                    cpu.regs.r[14] = cpu.regs.r[14].wrapping_sub(VLMAX[tdt as usize]);
                    if (cpu.regs.r[14] as i32) > 0 {
                        return branch(cpu, sys, mem, back | 1, pc, op1, op2, 4);
                    }
                    // Loop exit clears the tail datatype (LTPSIZE := 4
                    // in the manual's terms) so MVE element masks
                    // stop tail-masking after the loop.
                    cpu.tail_dt = None;
                    adv(cpu, pc, 4);
                    return true;
                }
                if o1 & 0xFFF0 == 0xF040 && rn != 15 {
                    if rr(cpu, rn, pc) == 0 {
                        return branch(cpu, sys, mem, fwd | 1, pc, op1, op2, 4);
                    }
                    cpu.regs.r[14] = rr(cpu, rn, pc);
                    adv(cpu, pc, 4);
                    return true;
                }
                if o1 & 0xFFC0 == 0xF000 && rn != 15 {
                    if rr(cpu, rn, pc) == 0 {
                        return branch(cpu, sys, mem, fwd | 1, pc, op1, op2, 4);
                    }
                    cpu.regs.r[14] = rr(cpu, rn, pc);
                    cpu.tail_dt = Some(dt as u8);
                    adv(cpu, pc, 4);
                    return true;
                }
            }
        }
        // USAT / SSAT (saturate). Shares hw1 with MSR (0xF380|Rn) but o2[15]
        // is always 0 here (imm5 lives in o2[14:10]); MSR needs o2>=0x8800,
        // so the two are disjoint. GAS-verified: usat=F380, ssat=F300/F322.
        if o1 & 0xFFF0 == 0xF380 && o2 < 0x8000 {
            // USAT Rd, #sat, Rn [, LSL #sh]. The input is SIGNED (negatives
            // clamp to 0) — the old code zero-extended, so USAT8(-129) came
            // out 255 instead of 0 (fuzz-found).
            let sat = (o2 & 0x1F) as u32;
            // Shift is imm3:imm2 = o2[14:12]:o2[7:6] (GAS: lsl#3=0x08C7,
            // lsl#7=0x18C7, lsl#15=0x38C7) — NOT contiguous o2[14:10].
            // The old contiguous read added Rd[3]/o2[10] into the amount,
            // so any Rd>=8 shifted by garbage (SSAT16(127) came out 508).
            let sh = (((o2 >> 12) & 0x7) << 2) | ((o2 >> 6) & 0x3);
            let v = (rr(cpu, (o1 & 0xF) as usize, pc) as i32).wrapping_shl(sh);
            let max: i64 = if sat >= 32 { 0xFFFF_FFFF } else { (1i64 << sat) - 1 };
            let s = v as i64;
            let r = s.clamp(0, max) as i32 as u32;
            if s < 0 || s > max {
                cpu.regs.xpsr |= 0x08000000; // Q sticky
            }
            cpu.regs.r[((o2 >> 8) & 0xF) as usize] = r;
            adv(cpu, pc, 4);
            return true;
        }
        if o1 & 0xFFC0 == 0xF300 && o2 < 0x8000 {
            // SSAT Rd, #sat, Rn [, LSL/ASL #sh] (sh-type is o1[5]).
            // o2[15]==0 keeps B.W/Bcc.W/BL (op2[15]=1) falling through.
            // Unlike USAT, the sat field encodes N-1 (GAS: ssat#8=o2:0x07,
            // ssat#16=0x0F; usat#16=0x10 direct). Shift is imm3:imm2 like
            // USAT (see above) — the old contiguous o2[14:10] read shifted
            // by garbage whenever Rd>=8.
            let sat = ((o2 & 0x1F) + 1) as u32;
            let sh = (((o2 >> 12) & 0x7) << 2) | ((o2 >> 6) & 0x3);
            let a = rr(cpu, (o1 & 0xF) as usize, pc);
            if (o1 >> 5) & 1 == 1 && sh == 0 && (o2 & 0x30) == 0 {
                // SSAT16 (DDI0403E A7-416, ARMv7E-M; GAS: ssat16
                // r4,#8,r0 = F320 0407): the ASR#0 encoding saturates
                // each signed halfword independently to sat_imm[3:0]+1
                // bits, sign-extended per half; Q if either saturates.
                // (Previously executed as SSAT32 ASR#0 — wrong word.)
                let sat16 = (o2 & 0xF) + 1;
                let (lo_b, hi_b): (i64, i64) =
                    (-(1i64 << (sat16 - 1)), (1i64 << (sat16 - 1)) - 1);
                let sat_half = |v: i64| {
                    ((v.clamp(lo_b, hi_b) as u32) & 0xFFFF, v < lo_b || v > hi_b)
                };
                let (lo_r, lo_sat) = sat_half(a as u16 as i16 as i64);
                let (hi_r, hi_sat) = sat_half((a >> 16) as u16 as i16 as i64);
                if lo_sat || hi_sat {
                    cpu.regs.xpsr |= 0x08000000; // Q sticky
                }
                cpu.regs.r[((o2 >> 8) & 0xF) as usize] = (hi_r << 16) | lo_r;
                adv(cpu, pc, 4);
                return true;
            }
            let v = if (o1 >> 5) & 1 == 0 {
                a.wrapping_shl(sh)
            } else {
                ((a as i32).wrapping_shr(sh.min(31))) as u32
            };
            let (lo, hi): (i64, i64) = if sat == 0 || sat >= 32 {
                (i64::MIN, i64::MAX)
            } else {
                (-(1i64 << (sat - 1)), (1i64 << (sat - 1)) - 1)
            };
            let s = v as i32 as i64;
            let r = s.clamp(lo, hi) as i32 as u32;
            if s < lo || s > hi {
                cpu.regs.xpsr |= 0x08000000; // Q sticky
            }
            cpu.regs.r[((o2 >> 8) & 0xF) as usize] = r;
            adv(cpu, pc, 4);
            return true;
        }
        if o1 & 0xFFF0 == 0xF3A0 && o2 < 0x8000 {
            // USAT16 (DDI0403E A7-491, ARMv7E-M; GAS: usat16 r4,#8,r0 =
            // F3A0 0408): op=11010 with imm3:imm2 shift == 0 and hw2
            // bits[5:4]==0 saturates each *signed* halfword to the
            // unsigned range [0, 2^sat_imm-1], zero-extended; Q if
            // either half saturates. Other F3A0 shapes keep the F3
            // misc block's fault fate below (LLVM: <unknown>).
            let sh = (((o2 >> 12) & 0x7) << 2) | ((o2 >> 6) & 0x3);
            if sh == 0 && (o2 & 0x30) == 0 {
                let a = rr(cpu, (o1 & 0xF) as usize, pc);
                let max = (1i64 << ((o2 & 0xF) as u32)) - 1;
                let sat_half = |v: i64| {
                    ((v.clamp(0, max) as u32) & 0xFFFF, v < 0 || v > max)
                };
                let (lo_r, lo_sat) = sat_half(a as u16 as i16 as i64);
                let (hi_r, hi_sat) = sat_half((a >> 16) as u16 as i16 as i64);
                if lo_sat || hi_sat {
                    cpu.regs.xpsr |= 0x08000000; // Q sticky
                }
                cpu.regs.r[((o2 >> 8) & 0xF) as usize] = (hi_r << 16) | lo_r;
                adv(cpu, pc, 4);
                return true;
            }
        }
    // ---- F3: misc (hints, barriers, MRS/MSR, bitfield) ----
    // NOTE: F3xx overlaps Bcc.W's op1 range (F000-F3FF), so this must only
    // claim exact/shape-checked F3 forms and let Bcc.W-shaped op2 fall
    // through to the branch decoder below. MRS/MSR are safe to prioritize:
    // Bcc.W never validly uses their op1 (cond would be NV/AL, which
    // assemblers don't emit — B.W covers AL).
    if o1 & 0xFF00 == 0xF300 {
        if o1 == 0xF3AF && o2 == 0x8000 {
            adv(cpu, pc, 4); // NOP.W
            return true;
        }
        if o1 == 0xF3BF && (o2 & 0xFF00) == 0x8F00 {
            adv(cpu, pc, 4); // DMB/DSB/ISB/CLREX
            return true;
        }
        if o1 & 0xFFF0 == 0xF3E0 && o2 & 0xF000 == 0x8000 {
            // MRS Rd, SYSm
            let sysm = (o2 & 0xFF) as u32;
            let rd = ((o2 >> 8) & 0xF) as usize;
                cpu.regs.r[rd] = match sysm {
                    // MRS APSR/IAPSR/EAPSR returns NZCVQ **and GE[19:16]**
                    // (masking to NZCVQ hid GE and made UADD8/USUB8 look
                    // broken when only the READ was — fuzz-found).
                    0 | 1 | 2 => cpu.regs.xpsr & 0xF80F0000,
                3 => cpu.regs.xpsr,                     // XPSR
                5 => cpu.ipsr,                          // IPSR (live exception number)
                6 | 7 => cpu.regs.xpsr & 0x0700FC00,    // EPSR/IEPSR
                8 => cpu.read_msp(),
                9 => cpu.read_psp(),
                16 => cpu.regs.primask,                 // PRIMASK
                // SYSm numbers per GAS (arm-none-eabi-as, cortex-m4):
                // mrs r0, basepri = F3EF 8011; basepri_max = F3EF 8012;
                // faultmask = F3EF 8013. (Was swapped 17<->19 here.)
                17 | 18 => cpu.regs.basepri as u32,     // BASEPRI(+_MAX reads BASEPRI)
                19 => cpu.regs.faultmask as u32,        // FAULTMASK (real state now)
                20 => cpu.regs.control,                 // CONTROL
                // ARMv8-M stack limits (SYSm 10/11): privileged reads
                // only — unprivileged reads 0 (rsemu read_special shape).
                10 | 11 => {
                    if !cpu.v8m {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    if cpu.ipsr == 0 && cpu.regs.control & 1 != 0 {
                        0
                    } else if sysm == 10 {
                        cpu.regs.msplim
                    } else {
                        cpu.regs.psplim
                    }
                }
                // _NS aliases (MSP_NS/PSP_NS/MSPLIM_NS/PSPLIM_NS =
                // 0x88..0x8B, PRIMASK_NS..CONTROL_NS = 0x90..0x94,
                // SP_NS = 0x98): zero without the Security Extension;
                // under TrustZone, Secure-privileged reads of the NS
                // bank, zero from NS state (rsemu read_special_ns, MIT).
                0x88 | 0x89 | 0x8A | 0x8B | 0x90 | 0x91 | 0x93 | 0x94 | 0x98 => {
                    if !cpu.v8m {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    if !cpu.tz || !cpu.secure {
                        0
                    } else {
                        let privileged = cpu.ipsr != 0 || cpu.regs.control & 1 == 0;
                        match sysm {
                            0x88 if privileged => cpu.other.msp,
                            0x89 if privileged => cpu.other.psp,
                            0x8A if privileged => cpu.other.msplim,
                            0x8B if privileged => cpu.other.psplim,
                            0x90 if privileged => cpu.other.primask as u32,
                            0x91 if privileged => cpu.other.basepri as u32,
                            0x93 if privileged => cpu.other.faultmask as u32,
                            0x94 => cpu.other.control | (cpu.regs.control & 4),
                            0x98 => {
                                let psp_sel = cpu.ipsr == 0 && cpu.other.control & 2 != 0;
                                if psp_sel { cpu.other.psp } else { cpu.other.msp }
                            }
                            _ => 0,
                        }
                    }
                }
                _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
            };
            adv(cpu, pc, 4);
            return true;
        }
        if o1 & 0xFFF0 == 0xF380 && o2 & 0xFF00 == 0x8800 {
            // MSR SYSm, Rn
            let sysm = (o2 & 0xFF) as u32;
            let v = rr(cpu, (o1 & 0xF) as usize, pc);
            match sysm {
                0 | 1 | 2 | 3 => {
                    cpu.regs.xpsr = (cpu.regs.xpsr & !0xF8000000) | (v & 0xF8000000)
                }
                8 => cpu.write_msp(v),
                9 => cpu.write_psp(v),
                16 => cpu.regs.primask = v & 1,
                // SYSm per GAS: msr basepri = F38x 8811; basepri_max =
                // F38x 8812; faultmask = F38x 8813. (Was swapped here.)
                17 => cpu.regs.basepri = (v & 0xFF) as u8, // BASEPRI
                // BASEPRI_MAX raises the mask only (never lowers it).
                18 => {
                    let b = (v & 0xFF) as u8;
                    if b > cpu.regs.basepri {
                        cpu.regs.basepri = b;
                    }
                }
                19 => cpu.regs.faultmask = v & 1 != 0, // FAULTMASK
                // ARMv8-M stack limits: privileged writes only, bits
                // [2:0] RES0. Unprivileged writes are no-ops (not faults).
                10 | 11 => {
                    if !cpu.v8m {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    if cpu.ipsr != 0 || cpu.regs.control & 1 == 0 {
                        if sysm == 10 {
                            cpu.regs.msplim = v & !7;
                        } else {
                            cpu.regs.psplim = v & !7;
                        }
                    }
                }
                // _NS aliases ignore writes without the Security
                // Extension; under TrustZone, Secure-privileged writes
                // land in the NS bank (rsemu write_special_tz, MIT).
                // From NS state every _NS write is ignored.
                0x88 | 0x89 | 0x8A | 0x8B | 0x90 | 0x91 | 0x93 | 0x94 | 0x98 => {
                    if !cpu.v8m {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    if cpu.tz && cpu.secure {
                        let privileged = cpu.ipsr != 0 || cpu.regs.control & 1 == 0;
                        if sysm == 0x98 {
                            let psp_sel = cpu.ipsr == 0 && cpu.other.control & 2 != 0;
                            if psp_sel {
                                cpu.other.psp = v & !3;
                            } else {
                                cpu.other.msp = v & !3;
                            }
                        } else if privileged {
                            match sysm {
                                0x88 => cpu.other.msp = v & !3,
                                0x89 => cpu.other.psp = v & !3,
                                0x8A => cpu.other.msplim = v & !7,
                                0x8B => cpu.other.psplim = v & !7,
                                0x90 => cpu.other.primask = v & 1 != 0,
                                0x91 => cpu.other.basepri = (v & 0xFF) as u8,
                                0x93 => {
                                    if v & 1 == 0 || cpu.execution_priority(sys) > -1 {
                                        cpu.other.faultmask = v & 1 != 0;
                                    }
                                }
                                0x94 => {
                                    cpu.other.control = v & 3;
                                }
                                _ => {}
                            }
                        }
                    }
                }
                20 => {
                    // MSR CONTROL: an SPSEL change switches the current stack
                    // (hardware swaps r13 with the other bank). From
                    // unprivileged Thread mode the nPRIV/SPSEL bits are
                    // ignored (no escalation by MSR); privileged writes go
                    // through (the MPU-test unpriv/priv dance proves both).
                    // S4: SFPA (bit 3) is Secure-writable (rsemu
                    // write_special_tz); NS writes preserve it.
                    let sfpa_in = v & 8;
                    let mut v = v & 3;
                    if cpu.ipsr == 0 && cpu.regs.control & 1 != 0 {
                        v = cpu.regs.control & 3;
                    }
                    // SPSEL is writable only in Thread mode (rsemu MSR
                    // sysm-20 arm: `if !in_handler`); a handler-mode write
                    // preserves the (entry-cleared) bit and never swaps r13.
                    if cpu.ipsr != 0 {
                        v = (v & 1) | (cpu.regs.control & 2);
                    }
                    let sfpa_next = if cpu.tz && cpu.secure { sfpa_in } else { cpu.regs.control & 8 };
                    if (v ^ cpu.regs.control) & 2 != 0 {
                        if v & 2 != 0 {
                            cpu.regs.msp = cpu.regs.r[13];
                            cpu.regs.r[13] = cpu.regs.psp;
                        } else {
                            cpu.regs.psp = cpu.regs.r[13];
                            cpu.regs.r[13] = cpu.regs.msp;
                        }
                    }
                    // FPCA (bit 2) is read-only sticky state (set by
                    // hardware on thread FPU use, never by MSR): preserve
                    // it across the write. Clearing it here made the next
                    // exception entry take a basic frame and lose the
                    // thread's FP context (ArduPilot/ChibiOS lane).
                    // SFPA (bit 3, S4) rides along per sfpa_next above.
                    cpu.regs.control = (cpu.regs.control & 4) | v | sfpa_next;
                    // Privilege may have changed (nPRIV bit): refresh the
                    // MPU cache (handlers stay privileged regardless).
                    crate::system::set_cpu_context(
                        cpu.ipsr != 0 || (v & 1) == 0,
                        cpu.ipsr == 2 || cpu.ipsr == 3,
                    );
                }
                _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
            }
            adv(cpu, pc, 4);
            return true;
        }
        if o2 < 0x8000 {
            // Bitfield with op2[15]=0 (Bcc.W/BL always have op2[15]=1).
            if o1 & 0xFFF0 == 0xF3C0 || o1 & 0xFFF0 == 0xF340 {
                // UBFX / SBFX
                let rn = (o1 & 0xF) as usize;
                let rd = ((o2 >> 8) & 0xF) as usize;
                let lsb = (((o2 >> 12) & 7) << 2) | ((o2 >> 6) & 3);
                let w = (o2 & 0x1F) + 1;
                let v = rr(cpu, rn, pc).wrapping_shr(lsb);
                let v = if w >= 32 { v } else { v & ((1u32 << w) - 1) };
                cpu.regs.r[rd] = if o1 & 0xFFF0 == 0xF340 { sx(v, w) } else { v };
                adv(cpu, pc, 4);
                return true;
            }
            if o1 & 0xFFF0 == 0xF360 {
                // BFI / BFC (Rn==15)
                let rn = (o1 & 0xF) as usize;
                let rd = ((o2 >> 8) & 0xF) as usize;
                let lsb = (((o2 >> 12) & 7) << 2) | ((o2 >> 6) & 3);
                let msb = o2 & 0x1F;
                if msb < lsb || msb >= 32 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let w = msb - lsb + 1;
                let mask = if w >= 32 {
                    0xFFFF_FFFF
                } else {
                    ((1u32 << w) - 1) << lsb
                };
                if rn == 15 {
                    cpu.regs.r[rd] &= !mask;
                } else {
                    cpu.regs.r[rd] =
                        (cpu.regs.r[rd] & !mask) | ((rr(cpu, rn, pc) << lsb) & mask);
                }
                adv(cpu, pc, 4);
                return true;
            }
            return fault(cpu, sys, mem, pc, op1, op2, 4);
        }
        // else: op2 >= 0x8000 with F3xx op1 and no exact match above.
        // Falls through to the F-bucket branch decoder (Bcc.W with F3xx
        // op1) or faults there. Do NOT return here.
    }
    // ---- F000-F7FF prefix: branches, MOVW/MOVT, modified-immediate ----
    if o1 & 0xF800 == 0xF000 {
        // branches (op2[15:14] == 10)
        if o2 & 0xC000 == 0x8000 {
            let s = (o1 >> 10) & 1;
            let imm10 = o1 & 0x3FF;
            let imm11 = o2 & 0x7FF;
            let j1 = (o2 >> 13) & 1;
            let j2 = (o2 >> 11) & 1;
            let i1 = j1 ^ s ^ 1;
            let i2 = j2 ^ s ^ 1;
            let off = sx((s << 24) | (i1 << 23) | (i2 << 22) | (imm10 << 12) | (imm11 << 1), 25);
            if o2 & 0x1000 != 0 {
                // B.W unconditional
                return branch(cpu, sys, mem, pc.wrapping_add(4).wrapping_add(off) | 1, pc, op1, op2, 4);
            }
            // Bcc.W: cond in op1[9:6]. 21-bit offset S:J1:J2:imm6:imm11:0
            // with J used DIRECTLY as the offset bits (no S inversion —
            // GAS-verified incl. an S=1 backward bne.w: I1=I2=J1=J2=1).
            let cc = (o1 >> 6) & 0xF;
            if cc == 0xF {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let imm6 = o1 & 0x3F;
            let off = sx(
                (s << 20) | (j1 << 19) | (j2 << 18) | (imm6 << 12) | (imm11 << 1),
                21,
            );
            if cc == 0xE || cond_ok(cpu, cc) {
                return branch(cpu, sys, mem, pc.wrapping_add(4).wrapping_add(off) | 1, pc, op1, op2, 4);
            }
            adv(cpu, pc, 4);
            return true;
        }
        // BL (Fxxx) / BLX-imm (Exxx, ARM state: impossible on Cortex-M)
        if o2 & 0xC000 == 0xC000 {
            if o2 & 0xF000 == 0xF000 {
                let s = (o1 >> 10) & 1;
                let imm10 = o1 & 0x3FF;
                let imm11 = o2 & 0x7FF;
                let j1 = (o2 >> 13) & 1;
                let j2 = (o2 >> 11) & 1;
                let i1 = j1 ^ s ^ 1;
                let i2 = j2 ^ s ^ 1;
                let off = sx((s << 24) | (i1 << 23) | (i2 << 22) | (imm10 << 12) | (imm11 << 1), 25);
                cpu.regs.r[14] = (pc + 4) | 1;
                return branch(cpu, sys, mem, pc.wrapping_add(4).wrapping_add(off) | 1, pc, op1, op2, 4);
            }
            // BLX-imm (Exxx) targets ARM state, Cxxx/Dxxx unallocated here.
            return fault(cpu, sys, mem, pc, op1, op2, 4);
        }
        // MOVW / MOVT (F2 group, exact masks so F6/F7 never match)
        if o1 & 0xFBF0 == 0xF240 {
            let rd = ((o2 >> 8) & 0xF) as usize;
            let i = (o1 >> 10) & 1;
            let imm = (i << 11) | ((o1 & 0xF) << 12) | (((o2 >> 12) & 7) << 8) | (o2 & 0xFF);
            cpu.regs.r[rd] = imm;
            adv(cpu, pc, 4);
            return true;
        }
        if o1 & 0xFBF0 == 0xF2C0 {
            let rd = ((o2 >> 8) & 0xF) as usize;
            let i = (o1 >> 10) & 1;
            let imm = (i << 11) | ((o1 & 0xF) << 12) | (((o2 >> 12) & 7) << 8) | (o2 & 0xFF);
            cpu.regs.r[rd] = (cpu.regs.r[rd] & 0xFFFF) | (imm << 16);
            adv(cpu, pc, 4);
            return true;
        }
        // ADDW / SUBW (F2 group): plain 12-bit immediate, NO ThumbExpand,
        // no flags. GAS-verified: addw=F20x, subw=F2Ax (i-bit in o1[10]
        // flips F2->F6, e.g. subw#4095=F6A1). Must precede modified-imm:
        // ADDW's o1[8:5]=0 decodes as AND-imm (silently wrong), SUBW's =5
        // faults. (ADDSW/SUBSW F3 S-variants still fault loudly.)
        if o1 & 0xFBF0 == 0xF200 || o1 & 0xFBF0 == 0xF2A0 {
            let sub = (o1 & 0xFBF0) == 0xF2A0;
            let rn = (o1 & 0xF) as usize;
            let rd = ((o2 >> 8) & 0xF) as usize;
            let imm = (((o1 >> 10) & 1) << 11) | (((o2 >> 12) & 7) << 8) | (o2 & 0xFF);
            cpu.regs.r[rd] = if sub {
                rr(cpu, rn, pc).wrapping_sub(imm)
            } else {
                rr(cpu, rn, pc).wrapping_add(imm)
            };
            adv(cpu, pc, 4);
            return true;
        }
        // F6/F7 + data op2: SSAT/USAT/coprocessor zone (no samples) -> fault
        if o1 >= 0xF600 {
            return fault(cpu, sys, mem, pc, op1, op2, 4);
        }
        // modified-immediate data processing (F000-F5FF, op2 < 0x8000)
        if o2 & 0x8000 == 0 {
            let b8 = (o1 >> 8) & 1;
            let b7 = (o1 >> 7) & 1;
            let b6 = (o1 >> 6) & 1;
            let b5 = (o1 >> 5) & 1;
            let s = (o1 & 0x10) != 0;
            // GAS-verified op table (uniform across F and EA/EB groups)
            let op = match (b8 << 3) | (b7 << 2) | (b6 << 1) | b5 {
                0b0000 => 0,  // AND
                0b0001 => 1,  // BIC
                0b0010 => 2,  // ORR
                0b0011 => 3,  // MVN/ORN
                0b0100 => 4,  // EOR
                0b1000 => 8,  // ADD
                0b1010 => 10, // ADC
                0b1011 => 11, // SBC
                0b1101 => 13, // SUB
                0b1110 => 14, // RSB
                _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
            };
            let rn = (o1 & 0xF) as usize;
            let rd = ((o2 >> 8) & 0xF) as usize;
            let imm12 = (((o1 >> 10) & 1) << 11) | (((o2 >> 12) & 7) << 8) | (o2 & 0xFF);
            let ci = carry(cpu);
            let (imm, co) = expand_imm(imm12, ci);
            let a = rr(cpu, rn, pc);
            // MOV/MVN: Rn==15 selects move form
            if op == 2 && rn == 15 {
                if rd == 15 {
                    if s {
                        // MOVS pc: exception return (not supported yet)
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    return branch(cpu, sys, mem, imm, pc, op1, op2, 4);
                }
                cpu.regs.r[rd] = imm;
                if s {
                    nz(cpu, imm);
                    cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
                }
                adv(cpu, pc, 4);
                return true;
            }
            if op == 3 && rn == 15 {
                if rd == 15 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                cpu.regs.r[rd] = !imm;
                if s {
                    nz(cpu, !imm);
                    cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
                }
                adv(cpu, pc, 4);
                return true;
            }
            let test = s && rd == 15;
            match alu_op(cpu, op, s, a, imm, ci, co, test) {
                Some(r) => {
                    if rd == 15 {
                        return branch(cpu, sys, mem, r, pc, op1, op2, 4);
                    }
                    cpu.regs.r[rd] = r;
                    adv(cpu, pc, 4);
                    true
                }
                None => {
                    if test {
                        adv(cpu, pc, 4);
                        true
                    } else {
                        fault(cpu, sys, mem, pc, op1, op2, 4)
                    }
                }
            }
        } else {
            fault(cpu, sys, mem, pc, op1, op2, 4)
        }
        // ---- F8/F9: single data transfer (word/byte/half/signed) ----
    } else if o1 & 0xF800 == 0xF800 && o1 < 0xFA00 {
        let c = (o1 >> 4) & 0xF; // class nibble
        let rn = (o1 & 0xF) as usize;
        let rt = ((o2 >> 12) & 0xF) as usize;
        // size/load operation by class:
        // F8 T3 (c 0..5): 0 STRB,1 LDRB,2 STRH,3 LDRH,4 STR,5 LDR (imm8-PUW or reg)
        // F8 T2 (c 8..13): 8 STRB,9 LDRB,10 STRH,11 LDRH,12 STR,13 LDR (imm12)
        // F9 T1 (c 9,11): 9 LDRSB,11 LDRSH (imm12); F9 T2 (c 1,3): PUW forms
        // NOTE: the class nibble c INCLUDES bit 4 of the F8xx opcode word
        // (o1 = F8xy, c = y>>... precisely (o1>>4)&0xF). Bit 0 of the Rn
        // field is NOT part of the class: F803 (Rn=3) is c=0 STRB and
        // F813 (Rn=3) is c=1 LDRB — the load/store bit is o1[4], which is
        // c[0]. (An earlier note here claimed F803 decodes as LDRB; it
        // does not — F803 is STRB. The mcmp loop's second load is F812,
        // c=1, LDRB. Corrected 2026-09-13.)
        let f9 = o1 >= 0xF900;
        let (is_load, size, signed) = if !f9 {
            match c {
                0 => (false, 1, false),
                1 => (true, 1, false),
                2 => (false, 2, false),
                3 => (true, 2, false),
                4 => (false, 4, false),
                5 => (true, 4, false),
                8 => (false, 1, false),
                9 => (true, 1, false),
                10 => (false, 2, false),
                11 => (true, 2, false),
                12 => (false, 4, false),
                13 => (true, 4, false),
                _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
            }
        } else {
            match c {
                1 => (true, 1, true),
                3 => (true, 2, true),
                9 => (true, 1, true),
                11 => (true, 2, true),
                _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
            }
        };
        // PC-relative literal (T2): Rn==15 in ANY class — never the T3
        // register-offset/PUW arms below. c bit3 is U: c>=8 adds imm12,
        // c<8 subtracts it (GAS: ldr.w pc,[pc] = F8DF F000,
        // ldr.w pc,[pc,#-8] = F85F F008; the F7DISC firmware's long-call
        // veneers are exactly F85F F000, which the old c>=8-only literal
        // arm misrouted into register-offset with Rm=R0). Stores have no
        // literal form. Rt==15: in the word space it is a load-to-PC
        // branch; in the byte/half/signed spaces it is PLD/PLI (GAS:
        // pld [pc] = F89F F000, pli [pc] = F99F F000).
        if rn == 15 {
            if !is_load {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let imm12 = o2 & 0xFFF;
            let base = (pc + 4) & !3;
            let addr = if c >= 8 {
                base.wrapping_add(imm12)
            } else {
                base.wrapping_sub(imm12)
            };
            if rt == 15 {
                if size == 4 && !signed {
                    let v = mem.read32(addr);
                    cpu.regs.r[15] = v;
                    return branch_k(cpu, sys, mem, v, pc, op1, op2, 4, BR_BX);
                }
                adv(cpu, pc, 4); // PLD/PLI literal: hint, writes nothing
                return true;
            }
            let v = mem.read32(addr);
            cpu.regs.r[rt] = match (size, signed) {
                (1, false) => v & 0xFF,
                (2, false) => v & 0xFFFF,
                (1, true) => sx(v & 0xFF, 8),
                (2, true) => sx(v & 0xFFFF, 16),
                _ => v,
            };
            adv(cpu, pc, 4);
            return true;
        }
        // addressing: T2-imm12 (c>=8) vs T3-PUW/register (c<8); Rn!=15 here
        if c >= 8 {
            let imm12 = o2 & 0xFFF;
            if rt == 15 {
                if is_load && size == 4 && !signed {
                    // LDR.W pc,[rn,#imm12]: interworking branch (GAS:
                    // ldr.w pc,[r0,#8] = F8D0 F008), not PLD.
                    let addr = rr(cpu, rn, pc).wrapping_add(imm12);
                    let v = mem.read32(addr);
                    cpu.regs.r[15] = v;
                    return branch_k(cpu, sys, mem, v, pc, op1, op2, 4, BR_BX);
                }
                if is_load {
                    adv(cpu, pc, 4); // PLD/PLI (byte/half/signed spaces)
                    return true;
                }
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let addr = rr(cpu, rn, pc).wrapping_add(imm12);
            if is_load {
                let v = match size {
                    1 => mem.read8(addr) as u32,
                    2 => mem.read16(addr) as u32,
                    _ => mem.read32(addr),
                };
                cpu.regs.r[rt] = if signed {
                    sx(v, size * 8)
                } else {
                    v
                };
                if rt == 15 {
                    // LDR pc literal already handled; imm12 LDR pc: interwork
                    let t = cpu.regs.r[15];
                    return branch(cpu, sys, mem, t, pc, op1, op2, 4);
                }
            } else {
                let v = rr(cpu, rt, pc);
                match size {
                    1 => mem.write8(addr, (v & 0xFF) as u8),
                    2 => mem.write16(addr, (v & 0xFFFF) as u16),
                    _ => mem.write32(addr, v),
                }
            }
            adv(cpu, pc, 4);
            return true;
        }
        // T3: c<8. Register-offset iff op2[11:10]==00 (GAS-verified:
        // strh [r9,r3,lsl#1]=o2:0x2013, str [r4,r7,lsl#2]=0x0027,
        // strb [r9,r3]=0x2003, ldr [r3,r0,lsl#2]=0x4020; imm forms like
        // str [r4],#4 (0x0B04) have [11:10]!=00). Applies to every data
        // class (STRB/LDRB/STRH/LDRH/STR/LDR), not just words — routing
        // only c4/5 here sent strh-reg into imm8 post-indexed writeback
        // (r9 -= imm8 per store), which corrupted DOOM's collump pointer.
        if (o2 & 0xC00) == 0 {
            // Register-offset (also F9 LDRSB/LDRSH-reg, e.g. DOOM's vertex
            // loads; same o2[11:10]==00 discriminator, GAS-verified).
            // Signed word is unallocated (F8 word loads are unsigned).
            if signed && size == 4 {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let rm = (o2 & 0xF) as usize;
            let sh = (o2 >> 4) & 3;
            let off = rr(cpu, rm, pc).wrapping_shl(sh);
            let addr = rr(cpu, rn, pc).wrapping_add(off);
            if is_load {
                if rt == 15 {
                    if size != 4 {
                        // Rt=PC on a non-word register-offset load is a
                        // preload hint, not a load (DDI 0403 LDRB
                        // (register): Rt == '1111' SEE PLD; LDRH/LDRSB/
                        // LDRSH register: PLI / unallocated hints). Hints
                        // generate no exceptions and touch no memory.
                        adv(cpu, pc, 4);
                        return true;
                    }
                    cpu.regs.r[15] = mem.read32(addr);
                    let t = cpu.regs.r[15];
                    return branch_k(cpu, sys, mem, t, pc, op1, op2, 4, BR_BX);
                }
                cpu.regs.r[rt] = match (size, signed) {
                    (1, false) => mem.read8(addr) as u32,
                    (2, false) => mem.read16(addr) as u32,
                    (1, true) => sx(mem.read8(addr) as u32, 8),
                    (2, true) => sx(mem.read16(addr) as u32, 16),
                    _ => mem.read32(addr),
                };
            } else {
                if rt == 15 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let v = rr(cpu, rt, pc);
                match size {
                    1 => mem.write8(addr, (v & 0xFF) as u8),
                    2 => mem.write16(addr, (v & 0xFFFF) as u16),
                    _ => mem.write32(addr, v),
                }
            }
            adv(cpu, pc, 4);
            return true;
        }
        // imm8 P/U/W form. op2[11:8]==0xE marks the unprivileged T-variants
        // (LDRBT/LDRHT/STRBT/STRHT/LDRT/STRT/LDRSBT/LDRSHT — GAS tform.s:
        // privileged PUW uses 0xB/0xC/0xF, never 0xE), which probe memory
        // as-unprivileged even in handler mode. Address/direction decode
        // identically; only the MPU privilege differs.
        let p = (o2 >> 10) & 1;
        let u = (o2 >> 9) & 1;
        let w = (o2 >> 8) & 1;
        let imm8 = o2 & 0xFF;
        let off = if u == 1 { imm8 } else { imm8.wrapping_neg() };
        let base = rr(cpu, rn, pc);
        let addr = if p == 1 { base.wrapping_add(off) } else { base };
        let _unpriv = if (o2 & 0xF00) == 0xE00 { Some(UnprivAccess::arm()) } else { None };
        if is_load {
            // Non-word Rt=PC hints must be claimed BEFORE any load: a
            // hint touches no memory, so reading first would latch a
            // bad-access/BusFault for a preload to an unmapped (or
            // FIFO) address that silicon silently discards.
            if rt == 15 && (size != 4 || signed) {
                // Non-word Rt=PC in imm8-PUW form: only P=1,U=0,W=0 is
                // a defined encoding (PLD (immediate) T2 for LDRB,
                // PLI for LDRSB, unallocated hint for LDRH/LDRSH —
                // DDI 0403 A7.7.93; hints touch no memory and never
                // write back). Every other PUW pattern with Rt=PC is
                // UNPREDICTABLE (`t == 15 && (P == '0' || U == '1' ||
                // W == '1')`) and stays a loud decoder fault.
                if p == 1 && u == 0 && w == 0 {
                    adv(cpu, pc, 4);
                    return true;
                }
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let v = match size {
                1 => mem.read8(addr) as u32,
                2 => mem.read16(addr) as u32,
                _ => mem.read32(addr),
            };
            let v = if signed { sx(v, size * 8) } else { v };
            if rt == 15 {
                cpu.regs.r[15] = v;
                if w == 1 || p == 0 {
                    cpu.regs.r[rn] = base.wrapping_add(off);
                }
                return branch_k(cpu, sys, mem, v, pc, op1, op2, 4, BR_BX);
            }
            // Writeback BEFORE the register write (silicon order): when
            // Rt == Rn (pre-indexed `ldrb.w r0, [r2, #1]!` — mcmp's
            // second load), the loaded value must win. The old order
            // (load-write first, writeback second) overwrote the loaded
            // byte with base+off whenever Rt == Rn — every second mcmp
            // compare read the POINTER, not the byte (observed: IPCO
            // content-match failing with the frame sitting in RAM).
            // (Post-indexed with Rt == Rn is equally covered: P=0 also
            // writes back here, same ordering rule.)
            if w == 1 || p == 0 {
                cpu.regs.r[rn] = base.wrapping_add(off);
            }
            cpu.regs.r[rt] = v;
        } else {
            if rt == 15 {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let v = rr(cpu, rt, pc);
            match size {
                1 => mem.write8(addr, (v & 0xFF) as u8),
                2 => mem.write16(addr, (v & 0xFFFF) as u16),
                _ => mem.write32(addr, v),
            }
        }
        if w == 1 || p == 0 {
            cpu.regs.r[rn] = base.wrapping_add(off);
        }
        adv(cpu, pc, 4);
        return true;
        // ---- FA: shifted-reg, extend, CLZ/RBIT/REV ----
    } else if o1 & 0xFF00 == 0xFA00 {
        let op = (o1 >> 4) & 0xF;
        let rn = (o1 & 0xF) as usize;
        let rd = ((o2 >> 8) & 0xF) as usize;
        let rm = (o2 & 0xF) as usize;
        match op {
            0 => {
                // LSL-reg (op2[7:4]==0) or SXT AH/SXTH (op2[7:4]==8)
                if o2 & 0xF000 != 0xF000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                match (o2 >> 4) & 0xF {
                    0 => {
                        // Rd = Rn << (Rm & 0xFF): value is Rn (op1), amount Rm (op2)
                        let amt = rr(cpu, rm, pc) & 0xFF;
                        let (r, _) = shift_op(rr(cpu, rn, pc), 0, amt, carry(cpu), true);
                        cpu.regs.r[rd] = r;
                        adv(cpu, pc, 4);
                        return true;
                    }
                    8..=11 => {
                        if o2 & 0xC0 != 0x80 {
                            return fault(cpu, sys, mem, pc, op1, op2, 4);
                        }
                        let rot = ((o2 >> 4) & 3) * 8;
                        let v = sx(ror32(rr(cpu, rm, pc), rot) & 0xFFFF, 16);
                        cpu.regs.r[rd] = if rn == 15 {
                            v
                        } else {
                            rr(cpu, rn, pc).wrapping_add(v)
                        };
                        adv(cpu, pc, 4);
                        return true;
                    }
                    _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
                }
            }
            1 => {
                // LSLS-reg (sub 0) / UXT AH/UXTH (sub 8, o2 = F:Rd:10:rot:Rm).
                // GAS: `lsls.w r0,r1,r2`=fa11 f002.
                if o2 & 0xF000 != 0xF000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                match (o2 >> 4) & 0xF {
                    0 => {
                        let amt = rr(cpu, rm, pc) & 0xFF;
                        let (r, co) =
                            shift_op(rr(cpu, rn, pc), 0, amt, carry(cpu), true);
                        cpu.regs.r[rd] = r;
                        nz(cpu, r);
                        cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
                        adv(cpu, pc, 4);
                        return true;
                    }
                    8..=11 => {
                        // UXT AH / UXTH (op2 = F:Rd:10:rot:Rm)
                        if o2 & 0xF0C0 != 0xF080 {
                            return fault(cpu, sys, mem, pc, op1, op2, 4);
                        }
                        let rot = ((o2 >> 4) & 3) * 8;
                        let v = ror32(rr(cpu, rm, pc), rot) & 0xFFFF;
                        cpu.regs.r[rd] = if rn == 15 {
                            v
                        } else {
                            rr(cpu, rn, pc).wrapping_add(v)
                        };
                        adv(cpu, pc, 4);
                        return true;
                    }
                    _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
                }
            }
            2 | 6 => {
                // LSR / ROR (register): Rd = Rn <op> (Rm & 0xFF).
                // SXTAB16 shares op 2 (o2 = F:Rd:10:rot:Rm, sub 8/9;
                // GAS: `sxtab16 r0,r1,r2`=fa21 f082, `,ror #8`=fa21 f092).
                if o2 & 0xF000 != 0xF000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let sub = (o2 >> 4) & 0xF;
                if op == 2 && (8..=11).contains(&sub) {
                    if o2 & 0xF0C0 != 0xF080 {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    let rot = ((o2 >> 4) & 3) * 8;
                    let m = ror32(rr(cpu, rm, pc), rot);
                    let an = rr(cpu, rn, pc);
                    let lo =
                        (an & 0xFFFF).wrapping_add(sx(m & 0xFFFF, 16)) & 0xFFFF;
                    let hi = ((an >> 16)
                        .wrapping_add(sx((m >> 16) & 0xFFFF, 16)))
                        & 0xFFFF;
                    cpu.regs.r[rd] = (hi << 16) | lo;
                    adv(cpu, pc, 4);
                    return true;
                }
                if sub != 0 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let typ = op >> 1; // 1, 3
                let amt = rr(cpu, rm, pc) & 0xFF;
                let (r, _) = shift_op(rr(cpu, rn, pc), typ, amt, carry(cpu), true);
                cpu.regs.r[rd] = r;
                adv(cpu, pc, 4);
                return true;
            }
            3 => {
                // LSRS-reg (sub 0) / UXTAB16 (sub 8/9, o2 = F:Rd:10:rot:Rm).
                // GAS: `lsrs.w r0,r1,r2`=fa31 f002,
                // `uxtab16 r0,r1,r2`=fa31 f082.
                if o2 & 0xF000 != 0xF000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                match (o2 >> 4) & 0xF {
                    0 => {
                        let amt = rr(cpu, rm, pc) & 0xFF;
                        let (r, co) =
                            shift_op(rr(cpu, rn, pc), 1, amt, carry(cpu), true);
                        cpu.regs.r[rd] = r;
                        nz(cpu, r);
                        cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
                        adv(cpu, pc, 4);
                        return true;
                    }
                    8..=11 => {
                        if o2 & 0xF0C0 != 0xF080 {
                            return fault(cpu, sys, mem, pc, op1, op2, 4);
                        }
                        let rot = ((o2 >> 4) & 3) * 8;
                        let m = ror32(rr(cpu, rm, pc), rot);
                        let an = rr(cpu, rn, pc);
                        let lo =
                            (an & 0xFFFF).wrapping_add(m & 0xFFFF) & 0xFFFF;
                        let hi = ((an >> 16).wrapping_add((m >> 16) & 0xFFFF))
                            & 0xFFFF;
                        cpu.regs.r[rd] = (hi << 16) | lo;
                        adv(cpu, pc, 4);
                        return true;
                    }
                    _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
                }
            }
            7 => {
                // RORS-reg (sub 0). GAS: `rors.w r0,r1,r2`=fa71 f002.
                if (o2 & 0xF0F0) != 0xF000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let amt = rr(cpu, rm, pc) & 0xFF;
                let (r, co) = shift_op(rr(cpu, rn, pc), 3, amt, carry(cpu), true);
                cpu.regs.r[rd] = r;
                nz(cpu, r);
                cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
                adv(cpu, pc, 4);
                return true;
            }
            4 => {
                // ASR-reg (op2[7:4]==0) or SXTAB/SXTB (op2[7:4]==8)
                if o2 & 0xF000 != 0xF000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                match (o2 >> 4) & 0xF {
                    0 => {
                        let amt = rr(cpu, rm, pc) & 0xFF;
                        let (r, _) = shift_op(rr(cpu, rn, pc), 2, amt, carry(cpu), true);
                        cpu.regs.r[rd] = r;
                        adv(cpu, pc, 4);
                        return true;
                    }
                    8..=11 => {
                        if o2 & 0xC0 != 0x80 {
                            return fault(cpu, sys, mem, pc, op1, op2, 4);
                        }
                        let rot = ((o2 >> 4) & 3) * 8;
                        let v = sx(ror32(rr(cpu, rm, pc), rot) & 0xFF, 8);
                        cpu.regs.r[rd] = if rn == 15 {
                            v
                        } else {
                            rr(cpu, rn, pc).wrapping_add(v)
                        };
                        adv(cpu, pc, 4);
                        return true;
                    }
                    _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
                }
            }
            5 => {
                // ASRS-reg (sub 0) / UXTAB/UXTB (sub 8, o2 = F:Rd:10:rot:Rm).
                // GAS: `asrs.w r0,r1,r2`=fa51 f002.
                if o2 & 0xF000 != 0xF000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                match (o2 >> 4) & 0xF {
                    0 => {
                        let amt = rr(cpu, rm, pc) & 0xFF;
                        let (r, co) =
                            shift_op(rr(cpu, rn, pc), 2, amt, carry(cpu), true);
                        cpu.regs.r[rd] = r;
                        nz(cpu, r);
                        cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
                        adv(cpu, pc, 4);
                        return true;
                    }
                    8..=11 => {
                        // UXTAB / UXTB (op2 = F:Rd:10:rot:Rm; nibble is
                        // 10:rot = 8..11, so rot!=0 must not fault —
                        // Crazyflie strcmp via eprintf hit ror #24 here)
                        if o2 & 0xF0C0 != 0xF080 {
                            return fault(cpu, sys, mem, pc, op1, op2, 4);
                        }
                        let rot = ((o2 >> 4) & 3) * 8;
                        let v = ror32(rr(cpu, rm, pc), rot) & 0xFF;
                        cpu.regs.r[rd] = if rn == 15 {
                            v
                        } else {
                            rr(cpu, rn, pc).wrapping_add(v)
                        };
                        adv(cpu, pc, 4);
                        return true;
                    }
                    _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
                }
            }
            9 => {
                // REV.W / REV16.W / REVSH.W / RBIT (op2[7:4] selects)
                if o2 & 0xF000 != 0xF000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                // Parallel ADD16 (sub 1/2/5/6 = Q/SH/UQ/UH lane flavor).
                // GAS: `qadd16 r0,r1,r2`=fa91 f012, `uqadd16`=fa91 f052,
                // `shadd16`=fa91 f022, `uhadd16`=fa91 f062. Two 16-bit lanes.
                let sub9 = (o2 >> 4) & 0xF;
                if sub9 == 1 || sub9 == 2 || sub9 == 5 || sub9 == 6 {
                    let an = rr(cpu, rn, pc);
                    let am = rr(cpu, rm, pc);
                    let (hi, q1) =
                        lane16(an >> 16, am >> 16, false, sub9);
                    let (lo, q2) =
                        lane16(an & 0xFFFF, am & 0xFFFF, false, sub9);
                    cpu.regs.r[rd] = (hi << 16) | lo;
                    if q1 || q2 {
                        cpu.regs.xpsr |= 0x08000000; // Q sticky
                    }
                    adv(cpu, pc, 4);
                    return true;
                }
                let v = rr(cpu, rm, pc);
                cpu.regs.r[rd] = match (o2 >> 4) & 0xF {
                    8 => v.swap_bytes(),
                    9 => {
                        ((v & 0xFF) << 8)
                            | ((v >> 8) & 0xFF)
                            | ((v & 0xFF0000) << 8)
                            | ((v & 0xFF000000) >> 8)
                    }
                    10 => v.reverse_bits(),
                    11 => sx(((v & 0xFF) << 8) | ((v >> 8) & 0xFF), 16),
                    _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
                };
                adv(cpu, pc, 4);
                return true;
            }
            11 => {
                // CLZ / RBIT
                if o2 & 0xF000 != 0xF000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let v = rr(cpu, rm, pc);
                cpu.regs.r[rd] = match (o2 >> 4) & 0xF {
                    8 => v.leading_zeros(),
                    10 => v.reverse_bits(),
                    _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
                };
                adv(cpu, pc, 4);
                return true;
            }
            8 => {
                // QADD/QSUB/QDADD/QDSUB (op2[7:4]: 8/A/9/B; Rd=o2[11:8] is
                // variable — e.g. `qadd sl,r1,r0` is fa80 fa81, so gate
                // only o2[15:12]==F). Field layout is positional like
                // normal data-processing (Rn=op1-field, Rm=op2-field);
                // only the assembly TEXT lists Rm first (QADD Rd, Rm, Rn),
                // which once caused these to be computed swapped (QSUB
                // gave Rn-Rm: fuzz-found, 0x80000002 vs 0x7FFFFFFE).
                // Saturate + set Q on any saturation. (Fuzz-found hole.)
                if o2 & 0xF000 != 0xF000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let sub = (o2 >> 4) & 0xF;
                if sub == 4 {
                    // UADD8: per-byte add, GE[i] = carry out of lane i.
                    // (Drives memchr's SIMD search via SEL below; fuzz-found
                    // hole: faulted here.)
                    let an = rr(cpu, rn, pc);
                    let am = rr(cpu, rm, pc);
                    let mut r: u32 = 0;
                    let mut ge: u32 = 0;
                    for i in 0..4 {
                        let s = ((an >> (i * 8)) & 0xFF) + ((am >> (i * 8)) & 0xFF);
                        r |= (s & 0xFF) << (i * 8);
                        ge |= ((s >> 8) & 1) << i;
                    }
                    cpu.regs.r[rd] = r;
                    cpu.regs.xpsr =
                        (cpu.regs.xpsr & !0xF0000) | (ge << 16);
                    adv(cpu, pc, 4);
                    return true;
                }
                // Parallel ADD8 (sub 1/2/5/6 = Q/SH/UQ/UH lane flavor).
                // GAS: `qadd8 r0,r1,r2`=fa81 f012, `uqadd8`=fa81 f052,
                // `shadd8`=fa81 f022, `uhadd8`=fa81 f062. Four 8-bit lanes.
                if sub == 1 || sub == 2 || sub == 5 || sub == 6 {
                    if o2 & 0xF000 != 0xF000 {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    let an = rr(cpu, rn, pc);
                    let am = rr(cpu, rm, pc);
                    let mut r: u32 = 0;
                    let mut q = false;
                    for i in 0..4 {
                        let a = ((an >> (i * 8)) & 0xFF) as u32;
                        let b = ((am >> (i * 8)) & 0xFF) as u32;
                        let (v, qq) = match sub {
                            // QADD8: signed saturate.
                            1 => {
                                let (sv, sq) = sat_lane(
                                    (a as i8 as i64) + (b as i8 as i64), 8, false,
                                );
                                (sv, sq)
                            }
                            // UQADD8: unsigned saturate.
                            5 => {
                                let (sv, sq) =
                                    sat_lane(a as i64 + b as i64, 8, true);
                                (sv, sq)
                            }
                            // SHADD8: (a+b)>>1 arithmetic.
                            2 => {
                                (((a as i8 as i32 + b as i8 as i32) >> 1) as u32
                                    & 0xFF, false)
                            }
                            // UHADD8: (a+b)>>1 logical.
                            _ => (((a + b) >> 1) & 0xFF, false),
                        };
                        r |= v << (i * 8);
                        q = q || qq;
                    }
                    cpu.regs.r[rd] = r;
                    if q {
                        cpu.regs.xpsr |= 0x08000000; // Q sticky
                    }
                    adv(cpu, pc, 4);
                    return true;
                }
                if sub != 8 && sub != 0xA && sub != 9 && sub != 0xB {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let m = rr(cpu, rm, pc) as i32 as i64;
                let n = rr(cpu, rn, pc) as i32 as i64;
                let (w, q) = match sub {
                    8 => {
                        let (r, q) = sat32x(m.wrapping_add(n));
                        (r as i64, q)
                    }
                    0xA => {
                        let (r, q) = sat32x(m.wrapping_sub(n));
                        (r as i64, q)
                    }
                    9 => {
                        let (d, q1) = sat32x(n.wrapping_mul(2));
                        let (r, q2) = sat32x(m.wrapping_add(d as i64));
                        (r as i64, q1 || q2)
                    }
                    _ => {
                        let (d, q1) = sat32x(n.wrapping_mul(2));
                        let (r, q2) = sat32x(m.wrapping_sub(d as i64));
                        (r as i64, q1 || q2)
                    }
                };
                cpu.regs.r[rd] = w as u32;
                if q {
                    cpu.regs.xpsr |= 0x08000000; // Q sticky
                }
                adv(cpu, pc, 4);
                return true;
            }
            10 => {
                // Parallel ASX (sub 1/2/5/6): exchange Rm's halves, then
                // ADD the top pair and SUBTRACT the bottom pair, per lane
                // flavor. GAS: `qasx r0,r1,r2`=faa1 f012 (UQ/SH/UH: o2
                // 0xF052/0xF022/0xF062; SAX forms live in op 0xE below).
                let suba = (o2 >> 4) & 0xF;
                if (suba == 1 || suba == 2 || suba == 5 || suba == 6)
                    && o2 & 0xF000 == 0xF000
                {
                    let an = rr(cpu, rn, pc);
                    let am = rr(cpu, rm, pc);
                    let (hi, q1) = lane16(an >> 16, am & 0xFFFF, false, suba);
                    let (lo, q2) = lane16(an & 0xFFFF, am >> 16, true, suba);
                    cpu.regs.r[rd] = (hi << 16) | lo;
                    if q1 || q2 {
                        cpu.regs.xpsr |= 0x08000000; // Q sticky
                    }
                    adv(cpu, pc, 4);
                    return true;
                }
                // SEL: per-byte select on GE (set by UADD8/USUB8 above).
                // Rd[i] = GE[i] ? Rn[i] : Rm[i]. No flags affected.
                // (Census-found hole: doom's memchr SIMD needs it.)
                if (o2 & 0xF0F0) != 0xF080 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let an = rr(cpu, rn, pc);
                let am = rr(cpu, rm, pc);
                let ge = (cpu.regs.xpsr >> 16) & 0xF;
                let mut r: u32 = 0;
                for i in 0..4 {
                    let b = if (ge >> i) & 1 == 1 {
                        (an >> (i * 8)) & 0xFF
                    } else {
                        (am >> (i * 8)) & 0xFF
                    };
                    r |= b << (i * 8);
                }
                cpu.regs.r[rd] = r;
                adv(cpu, pc, 4);
                return true;
            }
            12 => {
                // Parallel SUB8 (sub 1/2/5/6 = Q/SH/UQ/UH lane flavor).
                // GAS: `qsub8 r0,r1,r2`=fac1 f012 (UQ/SH/UH: o2
                // 0xF052/0xF022/0xF062). Four 8-bit lanes.
                let subc = (o2 >> 4) & 0xF;
                if (subc == 1 || subc == 2 || subc == 5 || subc == 6)
                    && o2 & 0xF000 == 0xF000
                {
                    let an = rr(cpu, rn, pc);
                    let am = rr(cpu, rm, pc);
                    let mut r: u32 = 0;
                    let mut q = false;
                    for i in 0..4 {
                        let a = ((an >> (i * 8)) & 0xFF) as u32;
                        let b = ((am >> (i * 8)) & 0xFF) as u32;
                        let (v, qq) = match subc {
                            1 => {
                                let (sv, sq) = sat_lane(
                                    (a as i8 as i64) - (b as i8 as i64), 8, false,
                                );
                                (sv, sq)
                            }
                            5 => {
                                let (sv, sq) =
                                    sat_lane(a as i64 - b as i64, 8, true);
                                (sv, sq)
                            }
                            2 => {
                                (((a as i8 as i32 - b as i8 as i32) >> 1) as u32
                                    & 0xFF, false)
                            }
                            _ => (
                                ((a.wrapping_sub(b)) >> 1) & 0xFF,
                                false,
                            ),
                        };
                        r |= v << (i * 8);
                        q = q || qq;
                    }
                    cpu.regs.r[rd] = r;
                    if q {
                        cpu.regs.xpsr |= 0x08000000; // Q sticky
                    }
                    adv(cpu, pc, 4);
                    return true;
                }
                // USUB8 (op2[7:4]==4): per-byte subtract, GE[i] = NOT
                // borrow (Rn[i] >= Rm[i]). Sibling of UADD8 above.
                if (o2 & 0xF0F0) != 0xF040 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let an = rr(cpu, rn, pc);
                let am = rr(cpu, rm, pc);
                let mut r: u32 = 0;
                let mut ge: u32 = 0;
                for i in 0..4 {
                    let a = ((an >> (i * 8)) & 0xFF) as i32;
                    let b = ((am >> (i * 8)) & 0xFF) as i32;
                    r |= ((a.wrapping_sub(b) as u32) & 0xFF) << (i * 8);
                    ge |= ((a >= b) as u32) << i;
                }
                cpu.regs.r[rd] = r;
                cpu.regs.xpsr = (cpu.regs.xpsr & !0xF0000) | (ge << 16);
                adv(cpu, pc, 4);
                return true;
            }
            13 => {
                // Parallel SUB16 (sub 1/2/5/6 = Q/SH/UQ/UH lane flavor).
                // GAS: `qsub16 r0,r1,r2`=fad1 f012 (UQ/SH/UH: o2
                // 0xF052/0xF022/0xF062). Two 16-bit lanes, both subtract.
                let subd = (o2 >> 4) & 0xF;
                if (subd == 1 || subd == 2 || subd == 5 || subd == 6)
                    && o2 & 0xF000 == 0xF000
                {
                    let an = rr(cpu, rn, pc);
                    let am = rr(cpu, rm, pc);
                    let (hi, q1) =
                        lane16(an >> 16, am >> 16, true, subd);
                    let (lo, q2) =
                        lane16(an & 0xFFFF, am & 0xFFFF, true, subd);
                    cpu.regs.r[rd] = (hi << 16) | lo;
                    if q1 || q2 {
                        cpu.regs.xpsr |= 0x08000000; // Q sticky
                    }
                    adv(cpu, pc, 4);
                    return true;
                }
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            14 => {
                // Parallel SAX (sub 1/2/5/6): exchange Rm's halves, then
                // SUBTRACT the top pair and ADD the bottom pair, per lane
                // flavor. GAS: `qsax r0,r1,r2`=fae1 f012 (UQ/SH/UH: o2
                // 0xF052/0xF022/0xF062).
                let sube = (o2 >> 4) & 0xF;
                if (sube == 1 || sube == 2 || sube == 5 || sube == 6)
                    && o2 & 0xF000 == 0xF000
                {
                    let an = rr(cpu, rn, pc);
                    let am = rr(cpu, rm, pc);
                    let (hi, q1) = lane16(an >> 16, am & 0xFFFF, true, sube);
                    let (lo, q2) = lane16(an & 0xFFFF, am >> 16, false, sube);
                    cpu.regs.r[rd] = (hi << 16) | lo;
                    if q1 || q2 {
                        cpu.regs.xpsr |= 0x08000000; // Q sticky
                    }
                    adv(cpu, pc, 4);
                    return true;
                }
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
        }
        // ---- FB: multiply / divide ----
    } else if o1 & 0xFF00 == 0xFB00 {
        let op = (o1 >> 4) & 0xF;
        let rn = (o1 & 0xF) as usize;
        let ra = ((o2 >> 12) & 0xF) as usize;
        let rd = ((o2 >> 8) & 0xF) as usize;
        let rm = (o2 & 0xF) as usize;
        match op {
            0 => {
                let sub = (o2 >> 4) & 0xF;
                if sub == 0 {
                    if ra == 15 {
                        cpu.regs.r[rd] =
                            rr(cpu, rn, pc).wrapping_mul(rr(cpu, rm, pc));
                    } else {
                        cpu.regs.r[rd] = rr(cpu, ra, pc).wrapping_add(
                            rr(cpu, rn, pc).wrapping_mul(rr(cpu, rm, pc)),
                        );
                    }
                    adv(cpu, pc, 4);
                    return true;
                } else if sub == 1 {
                    if ra == 15 {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    cpu.regs.r[rd] = rr(cpu, ra, pc).wrapping_sub(
                        rr(cpu, rn, pc).wrapping_mul(rr(cpu, rm, pc)),
                    );
                    adv(cpu, pc, 4);
                    return true;
                }
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            1 => {
                // SMLAXY (Ra!=15) / SMULXY (Ra==15). X/Y = bottom/top half
                // of Rn/Rm via op2[5]/op2[4] (0=B/low, 1=T/high).
                let an = rr(cpu, rn, pc);
                let am = rr(cpu, rm, pc);
                let hn = if (o2 >> 5) & 1 == 1 {
                    (an >> 16) as i16 as i32
                } else {
                    (an & 0xFFFF) as i16 as i32
                };
                let hm = if (o2 >> 4) & 1 == 1 {
                    (am >> 16) as i16 as i32
                } else {
                    (am & 0xFFFF) as i16 as i32
                };
                let p = hn.wrapping_mul(hm);
                cpu.regs.r[rd] = if ra == 15 {
                    p as u32
                } else {
                    (rr(cpu, ra, pc) as i32).wrapping_add(p) as u32
                };
                adv(cpu, pc, 4);
                return true;
            }
            2 => {
                // SMLAD (Ra!=15) / SMUAD (Ra==15), dual 16x16 + accumulate.
                // Only the plain form ([7:4]==0); X/SD variants fault loudly.
                // Q set on dual-sum OR accumulate signed overflow (this is
                // observable: fuzz showed Unicorn setting Q where we didn't).
                if o2 & 0xF0 != 0 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let an = rr(cpu, rn, pc);
                let am = rr(cpu, rm, pc);
                let lo = ((an & 0xFFFF) as i16 as i32)
                    .wrapping_mul((am & 0xFFFF) as i16 as i32);
                let hi = ((an >> 16) as i16 as i32)
                    .wrapping_mul((am >> 16) as i16 as i32);
                let s = lo.wrapping_add(hi);
                let mut q = (lo as i64 + hi as i64) != s as i64;
                let r = if ra == 15 {
                    s
                } else {
                    let acc = rr(cpu, ra, pc) as i32;
                    let r = acc.wrapping_add(s);
                    q |= (acc as i64 + s as i64) != r as i64;
                    r
                };
                cpu.regs.r[rd] = r as u32;
                if q {
                    cpu.regs.xpsr |= 0x08000000; // Q sticky
                }
                adv(cpu, pc, 4);
                return true;
            }
            3 => {
                // SMULW (Ra==15) / SMLAW: 32x16 -> top 32 bits.
                // Half via op2[4] (0=B/low, 1=T/high).
                let an = rr(cpu, rn, pc) as i32 as i64;
                let am = rr(cpu, rm, pc);
                let half = if (o2 >> 4) & 1 == 1 {
                    (am >> 16) as i16 as i64
                } else {
                    (am & 0xFFFF) as i16 as i64
                };
                let p = (an.wrapping_mul(half) >> 16) as u32;
                cpu.regs.r[rd] = if ra == 15 {
                    p
                } else {
                    rr(cpu, ra, pc).wrapping_add(p)
                };
                adv(cpu, pc, 4);
                return true;
            }
            4 => {
                // SMLSD (Ra!=15) / SMUSD (Ra==15): dual 16x16 SUBTRACT
                // plus accumulate. GAS: `smlsd` assembles to op 4 (e.g.
                // fb41 3002), NOT op 2 — the old code had no arm 4 and
                // faulted on it (fuzz-found stall right after SMLAD).
                // X-swapped-half variants (op2[7:4]!=0) fault loudly.
                if o2 & 0xF0 != 0 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let an = rr(cpu, rn, pc);
                let am = rr(cpu, rm, pc);
                let lo = ((an & 0xFFFF) as i16 as i32)
                    .wrapping_mul((am & 0xFFFF) as i16 as i32);
                let hi = ((an >> 16) as i16 as i32)
                    .wrapping_mul((am >> 16) as i16 as i32);
                let p = lo.wrapping_sub(hi);
                let mut q = (lo as i64 - hi as i64) != p as i64;
                let r = if ra == 15 {
                    p
                } else {
                    let acc = rr(cpu, ra, pc) as i32;
                    let r = acc.wrapping_add(p);
                    q |= (acc as i64 + p as i64) != r as i64;
                    r
                };
                cpu.regs.r[rd] = r as u32;
                if q {
                    cpu.regs.xpsr |= 0x08000000; // Q sticky
                }
                adv(cpu, pc, 4);
                return true;
            }
            8 => {
                // SMULL
                let a = rr(cpu, rn, pc) as i32 as i64;
                let b = rr(cpu, rm, pc) as i32 as i64;
                let p = a.wrapping_mul(b) as u64;
                cpu.regs.r[((o2 >> 12) & 0xF) as usize] = p as u32;
                cpu.regs.r[((o2 >> 8) & 0xF) as usize] = (p >> 32) as u32;
                adv(cpu, pc, 4);
                return true;
            }
            9 => {
                // SDIV (1111_Rd_1111_Rm op2 shape) shares op 9 with SMLAL,
                // exactly like UDIV/UMLAL share op 11 (see arm 11 below).
                // Missing this ran every sdiv as multiply-accumulate (the
                // quotient came back as the dividend's high word, i.e. the
                // dividend itself — DOOM's (10*168/10) stayed 1680).
                if o2 & 0xF0F0 == 0xF0F0 {
                    let b = rr(cpu, rm, pc) as i32;
                    if b == 0 && div0_trap(cpu, sys, mem, pc) {
                        return cpu.fault.is_none();
                    }
                    cpu.regs.r[rd] = if b == 0 {
                        0
                    } else {
                        (rr(cpu, rn, pc) as i32).wrapping_div(b) as u32
                    };
                    adv(cpu, pc, 4);
                    return true;
                }
                // SMLAL
                let a = rr(cpu, rn, pc) as i32 as i64;
                let b = rr(cpu, rm, pc) as i32 as i64;
                let lo = ((o2 >> 12) & 0xF) as usize;
                let hi = ((o2 >> 8) & 0xF) as usize;
                let acc = ((cpu.regs.r[hi] as u64) << 32) | cpu.regs.r[lo] as u64;
                let p = (acc as i64).wrapping_add(a.wrapping_mul(b)) as u64;
                cpu.regs.r[lo] = p as u32;
                cpu.regs.r[hi] = (p >> 32) as u32;
                adv(cpu, pc, 4);
                return true;
            }
            10 => {
                // UMULL
                let p = (rr(cpu, rn, pc) as u64).wrapping_mul(rr(cpu, rm, pc) as u64);
                cpu.regs.r[((o2 >> 12) & 0xF) as usize] = p as u32;
                cpu.regs.r[((o2 >> 8) & 0xF) as usize] = (p >> 32) as u32;
                adv(cpu, pc, 4);
                return true;
            }
            11 => {
                // UDIV (1111_Rd_1111_Rm) or UMLAL
                if o2 & 0xF0F0 == 0xF0F0 {
                    let b = rr(cpu, rm, pc);
                    if b == 0 && div0_trap(cpu, sys, mem, pc) {
                        return cpu.fault.is_none();
                    }
                    cpu.regs.r[rd] = if b == 0 { 0 } else { rr(cpu, rn, pc) / b };
                    adv(cpu, pc, 4);
                    return true;
                }
                let lo = ((o2 >> 12) & 0xF) as usize;
                let hi = ((o2 >> 8) & 0xF) as usize;
                let acc = ((cpu.regs.r[hi] as u64) << 32) | cpu.regs.r[lo] as u64;
                let p = acc.wrapping_add(
                    (rr(cpu, rn, pc) as u64).wrapping_mul(rr(cpu, rm, pc) as u64),
                );
                cpu.regs.r[lo] = p as u32;
                cpu.regs.r[hi] = (p >> 32) as u32;
                adv(cpu, pc, 4);
                return true;
            }
            12 => {
                // SMLAL (plain long MAC, o2[7:4]==0) or SMLALD (dual
                // 16x16 add into 64 bits, o2[7:4]==0xC). GAS assembles every
                // `smlal` (including high regs, e.g. `smlal r8, lr, r1, r0` =
                // fbc1 8e00) to op 12, which this decoder never had —
                // it faulted LOUDLY (fuzz-found; any firmware doing a
                // 64-bit accumulate with high regs died here). Field
                // layout mirrors the arm-9 form (lo=o2[15:12],
                // hi=o2[11:8]). Other o2[7:4] shapes fault loudly —
                // unimplemented, never silent.
                // (GAS: `smlald r0,r1,r2,r3` = fbc2 01c3.)
                let sub = (o2 >> 4) & 0xF;
                if sub != 0 && sub != 0xC {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let lo = ((o2 >> 12) & 0xF) as usize;
                let hi = ((o2 >> 8) & 0xF) as usize;
                let acc = ((cpu.regs.r[hi] as u64) << 32) | cpu.regs.r[lo] as u64;
                let p = if sub == 0 {
                    let a = rr(cpu, rn, pc) as i32 as i64;
                    let b = rr(cpu, rm, pc) as i32 as i64;
                    (acc as i64).wrapping_add(a.wrapping_mul(b)) as u64
                } else {
                    // SMLALD: acc += lo*lo + hi*hi (signed 16-bit halves).
                    let an = rr(cpu, rn, pc);
                    let am = rr(cpu, rm, pc);
                    let plo = (an as i16) as i64 * ((am as i16) as i64);
                    let phi = ((an >> 16) as i16) as i64 * (((am >> 16) as i16) as i64);
                    (acc as i64).wrapping_add(plo).wrapping_add(phi) as u64
                };
                cpu.regs.r[lo] = p as u32;
                cpu.regs.r[hi] = (p >> 32) as u32;
                adv(cpu, pc, 4);
                return true;
            }
            13 => {
                // SDIV or SMLSLD: SDIV has the same F:F op2 shape
                if o2 & 0xF0F0 == 0xF0F0 {
                    let b = rr(cpu, rm, pc) as i32;
                    if b == 0 && div0_trap(cpu, sys, mem, pc) {
                        return cpu.fault.is_none();
                    }
                    cpu.regs.r[rd] = if b == 0 {
                        0
                    } else {
                        (rr(cpu, rn, pc) as i32).wrapping_div(b) as u32
                    };
                    adv(cpu, pc, 4);
                    return true;
                }
                // SMLSLD (dual 16x16 subtract into 64 bits, o2[7:4]==0xC;
                // GAS: `smlsld r0,r1,r2,r3` = fbd2 01c3): acc += lo*lo-hi*hi.
                // Other non-F:F shapes fault loudly — unimplemented.
                if (o2 & 0xF0) != 0xC0 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let lo = ((o2 >> 12) & 0xF) as usize;
                let hi = ((o2 >> 8) & 0xF) as usize;
                let acc = ((cpu.regs.r[hi] as u64) << 32) | cpu.regs.r[lo] as u64;
                let an = rr(cpu, rn, pc);
                let am = rr(cpu, rm, pc);
                let plo = (an as i16) as i64 * ((am as i16) as i64);
                let phi = ((an >> 16) as i16) as i64 * (((am >> 16) as i16) as i64);
                let p = (acc as i64).wrapping_add(plo).wrapping_sub(phi) as u64;
                cpu.regs.r[lo] = p as u32;
                cpu.regs.r[hi] = (p >> 32) as u32;
                adv(cpu, pc, 4);
                return true;
            }
            14 => {
                // UMLAL (plain, o2[7:4]==0; GAS: `umlal r0,r1,r2,r3` =
                // fbe2 0103) or UMAAL (unsigned dual accumulate, o2[7:4]==6;
                // GAS: `umaal r4,r5,r6,r7` = fbe6 4567): result = Rn*Rm +
                // RdLo + RdHi (all unsigned 64-bit). Other op-14 forms fault
                // loudly. (Census-found hole: 3 sites in doom; unreached in
                // all exercised paths so far.)
                let sub = (o2 >> 4) & 0xF;
                if sub != 0 && sub != 6 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let lo = ((o2 >> 12) & 0xF) as usize;
                let hi = ((o2 >> 8) & 0xF) as usize;
                let p = if sub == 0 {
                    let acc = ((cpu.regs.r[hi] as u64) << 32) | cpu.regs.r[lo] as u64;
                    acc.wrapping_add(
                        (rr(cpu, rn, pc) as u64).wrapping_mul(rr(cpu, rm, pc) as u64),
                    )
                } else {
                    // UMAAL: result = Rn*Rm + RdLo + RdHi (the halves are
                    // added as full 64-bit values, not via acc, which would
                    // double-count them).
                    (rr(cpu, rn, pc) as u64)
                        .wrapping_mul(rr(cpu, rm, pc) as u64)
                        .wrapping_add(cpu.regs.r[lo] as u64)
                        .wrapping_add(cpu.regs.r[hi] as u64)
                };
                cpu.regs.r[lo] = p as u32;
                cpu.regs.r[hi] = (p >> 32) as u32;
                adv(cpu, pc, 4);
                return true;
            }
            5 => {
                // SMMUL (o2[15:12]==F, no accumulate) / SMMLA (elsewhere):
                // Rd = top32(Rn*Rn... precisely RoundDown(Rn*Rm) [+ Ra].
                // R=o2[4] rounds via +0x80000000 before the shift. Rd/Ra are
                // data (o2[15:8]) — the gate must NOT include them (faulted
                // every nonzero-Rd form; firmware-found).
                // GAS: `smmul r0,r1,r2`=fb51 f002, `smmulr`=fb51 f012,
                // `smmla r0,r1,r2,r3`=fb51 3002, `smmlar`=fb51 3012.
                if o2 & 0x00E0 != 0x0000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let round = (o2 & 0x10) != 0;
                let mut p = (rr(cpu, rn, pc) as i32 as i64)
                    .wrapping_mul(rr(cpu, rm, pc) as i32 as i64);
                if round {
                    p = p.wrapping_add(0x8000_0000);
                }
                let mut r = (p >> 32) as u32;
                if o2 & 0xF000 != 0xF000 {
                    r = rr(cpu, ra, pc).wrapping_add(r);
                }
                cpu.regs.r[rd] = r;
                adv(cpu, pc, 4);
                return true;
            }
            6 => {
                // SMMLS/SMMLSR: Rd = Ra - RoundDown(Rn*Rm) (R=o2[4] rounds).
                // Rd/Ra are data — gate excludes them (see op 5 note).
                // GAS: `smmls r0,r1,r2,r3`=fb61 3002, `smmlsr`=fb61 3012.
                if o2 & 0x00E0 != 0x0000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let round = (o2 & 0x10) != 0;
                let mut p = (rr(cpu, rn, pc) as i32 as i64)
                    .wrapping_mul(rr(cpu, rm, pc) as i32 as i64);
                if round {
                    p = p.wrapping_add(0x8000_0000);
                }
                let r = rr(cpu, ra, pc).wrapping_sub((p >> 32) as u32);
                cpu.regs.r[rd] = r;
                adv(cpu, pc, 4);
                return true;
            }
            7 => {
                // USAD8 (o2[15:12]==F: no accumulate) / USADA8 (elsewhere):
                // Rd = sum |Rn.byte[i]-Rm.byte[i]| (+ Ra). Rd/Ra are data
                // (o2[15:8]) — the gate must NOT include them (faulted every
                // nonzero-Rd form; firmware-found via usada8 r4,r1,lr,r3).
                // GAS: `usad8 r0,r1,r2`=fb71 f002, `usada8 r0,r1,r2,r3`=fb71 3002.
                if o2 & 0x00F0 != 0x0000 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let an = rr(cpu, rn, pc);
                let am = rr(cpu, rm, pc);
                let mut r = 0u32;
                for i in 0..4 {
                    let a = ((an >> (i * 8)) & 0xFF) as i32;
                    let b = ((am >> (i * 8)) & 0xFF) as i32;
                    r += (a - b).unsigned_abs();
                }
                if o2 & 0xF000 != 0xF000 {
                    r = r.wrapping_add(rr(cpu, ra, pc));
                }
                cpu.regs.r[rd] = r;
                adv(cpu, pc, 4);
                return true;
            }
            _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
        }
        // ---- ARMv8.1-M conditional select (CSEL/CSINC/CSINV/CSNEG) ----
        // T32: 1110101 0010 1 Rn | 10 op Rd fcond Rm. v8m-gated (AE3 M55
        // MicroPython's `cinc r11,r11,ne` = EA5B 9B0B); Rm=13 is the
        // related MVE-shift space and stays with the arm below. Reg 15
        // reads as zero (not PC); flags untouched.
    } else if cpu.v8m
        && (o1 & 0xFFF0) == 0xEA50
        && (o2 & 0xC000) == 0x8000
        && (o2 & 0xF) != 13
    {
        let rn = (o1 & 0xF) as usize;
        let op = (o2 >> 12) & 3;
        let rd = ((o2 >> 8) & 0xF) as usize;
        let fcond = (o2 >> 4) & 0xF;
        let rm = (o2 & 0xF) as usize;
        if rd == 13 || rd == 15 || rn == 13 || fcond >= 14 {
            return fault(cpu, sys, mem, pc, op1, op2, 4);
        }
        let rn_v = if rn == 15 { 0 } else { rr(cpu, rn, pc) };
        let rm_raw = if rm == 15 { 0 } else { rr(cpu, rm, pc) };
        let rm_v = match op {
            0 => rm_raw,
            1 => rm_raw.wrapping_add(1),
            2 => !rm_raw,
            _ => 0u32.wrapping_sub(rm_raw),
        };
        cpu.regs.r[rd] = if cond_ok(cpu, fcond as u32) { rn_v } else { rm_v };
        adv(cpu, pc, 4);
        return true;
        // ---- EA/EB: shifted-register data processing ----
    } else if o1 & 0xFF00 == 0xEA00 || o1 & 0xFF00 == 0xEB00 {
        let b8 = (o1 >> 8) & 1;
        let b7 = (o1 >> 7) & 1;
        let b6 = (o1 >> 6) & 1;
        let b5 = (o1 >> 5) & 1;
        let s = (o1 & 0x10) != 0;
        let op = match (b8 << 3) | (b7 << 2) | (b6 << 1) | b5 {
            0b0010 => 2,  // ORR
            0b1000 => 8,  // ADD
            0b1010 => 10, // ADC
            0b1011 => 11, // SBC
            0b1101 => 13, // SUB
            0b1110 => 14, // RSB
            0b0000 => 0,  // AND
            0b0001 => 1,  // BIC
            0b0011 => 3,  // MVN/ORN
            0b0100 => 4,  // EOR
            0b0110 => 6,  // PKHBT/PKHTB
            _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
        };
        let rn = (o1 & 0xF) as usize;
        let rd = ((o2 >> 8) & 0xF) as usize;
        let rm = (o2 & 0xF) as usize;
        if op == 6 {
            // PKHBT (Tb=o2[5]==0) / PKHTB (Tb==1): the BOTTOM halfword
            // always comes from Rn, the TOP from Rm (shifted). I.e. BT:
            // Rd = Rn[15:0] | (Rm LSL sh)[31:16]; TB: Rd = Rn[31:16] |
            // (Rm ASR sh)[15:0] (ASR #0 means #32). No flags affected.
            // (First version had top/bottom sources swapped — fuzz-found
            // against Unicorn: PKHBT(11223344,AABBCCDD) must be AABB3344.)
            if s {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let tb = (o2 >> 5) & 1;
            let sh = (((o2 >> 12) & 0x7) << 2) | ((o2 >> 6) & 0x3);
            let an = rr(cpu, rn, pc);
            let am = rr(cpu, rm, pc);
            let r = if tb == 0 {
                (an & 0x0000FFFF) | (am.wrapping_shl(sh) & 0xFFFF0000)
            } else {
                let a = if sh == 0 { 32 } else { sh };
                (an & 0xFFFF0000)
                    | ((((am as i32).wrapping_shr(a.min(32)) as u32)) & 0x0000FFFF)
            };
            cpu.regs.r[rd] = r;
            adv(cpu, pc, 4);
            return true;
        }
        let typ = (o2 >> 4) & 3;
        let amt = (((o2 >> 12) & 7) << 2) | ((o2 >> 6) & 3);
        let ci = carry(cpu);
        let (sv, co) = shift_op(rr(cpu, rm, pc), typ, amt, ci, false);
        let a = rr(cpu, rn, pc);
        if op == 2 && rn == 15 {
            // MOV (register)
            if rd == 15 {
                if s {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                return branch(cpu, sys, mem, sv, pc, op1, op2, 4);
            }
            cpu.regs.r[rd] = sv;
            if s {
                nz(cpu, sv);
                cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
            }
            adv(cpu, pc, 4);
            return true;
        }
        if op == 3 && rn == 15 {
            if rd == 15 {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            cpu.regs.r[rd] = !sv;
            if s {
                nz(cpu, !sv);
                cpu.regs.xpsr = (cpu.regs.xpsr & !0x20000000) | (co << 29);
            }
            adv(cpu, pc, 4);
            return true;
        }
        let test = s && rd == 15;
        match alu_op(cpu, op, s, a, sv, ci, co, test) {
            Some(r) => {
                if rd == 15 {
                    return branch(cpu, sys, mem, r, pc, op1, op2, 4);
                }
                cpu.regs.r[rd] = r;
                adv(cpu, pc, 4);
                true
            }
            None => {
                if test {
                    adv(cpu, pc, 4);
                    true
                } else {
                    fault(cpu, sys, mem, pc, op1, op2, 4)
                }
            }
        }
        // ---- E8/E9: LDM/STM, STRD/LDRD, LDREX/STREX, TBB/TBH ----
    } else if (o1 & 0xF000) == 0xE000 && o1 < 0xEC00 {
        let rn = (o1 & 0xF) as usize;
        // TBB / TBH: E8D0|Rn + F000/F010 op2. The table index is the
        // VALUE in Rm (rr), not the register number — using the number
        // dispatched every switch on Rm's encoding (DOOM always played
        // demo2: tbb [pc,r3] used table[3] for any demosequence).
        // Table base is pc+4 with NO word masking: a halfword-aligned TBB
        // (like D_Display's at 0x1CA6) is followed immediately by its table;
        // masking back to 0x1CA8 reads entries shifted by 2 (case 3 went to
        // the status-bar tail instead of D_PageDrawer, so no title drew).
        if (o1 & 0x0FF0) == 0x08D0 && (o2 & 0xFFF0) == 0xF000 {
            let tab = if rn == 15 { pc.wrapping_add(4) } else { rr(cpu, rn, pc) };
            let idx = rr(cpu, rm_of(o2) as usize, pc);
            let t = pc.wrapping_add(4).wrapping_add((mem.read8(tab.wrapping_add(idx)) as u32) * 2);
            return branch(cpu, sys, mem, t | 1, pc, op1, op2, 4);
        }
        if (o1 & 0x0FF0) == 0x08D0 && (o2 & 0xFFF0) == 0xF010 {
            let tab = if rn == 15 { pc.wrapping_add(4) } else { rr(cpu, rn, pc) };
            let idx = rr(cpu, rm_of(o2) as usize, pc);
            let t = pc
                .wrapping_add(4)
                .wrapping_add((mem.read16(tab.wrapping_add(idx.wrapping_mul(2))) as u32) * 2);
            return branch(cpu, sys, mem, t | 1, pc, op1, op2, 4);
        }
        // SG (E97F E97F): claimed before the LDRD-literal shape below
        // (rsemu decode order). A NOP without the Security Extension;
        // under TrustZone the veneer check (rsemu secure_gateway, MIT):
        // in Secure/NSC memory from NS it enters Secure state.
        if cpu.v8m && o1 == 0xE97F && o2 == 0xE97F {
            if cpu.tz {
                cpu.secure_gateway(sys, pc);
            }
            adv(cpu, pc, 4);
            return true;
        }
        // LDREX / STREX. Store nibbles: 0x0840 (word, o2 = Rt:Rd:imm8,
        // imm scaled x4) or 0x08C0 (byte/halfword, o2 = Rt:F:size:Rd, no
        // offset). Load nibbles below. GAS: `strex r0,r1,[r2]`=e842 1000,
        // `strexb r0,r1,[r2]`=e8c2 1f40. Single-threaded, so STREX always
        // reports success (Rd-status = 0).
        if (o1 & 0x0FF0) == 0x0840 || (o1 & 0x0FF0) == 0x08C0 {
            let rt = ((o2 >> 12) & 0xF) as usize;
            if (o1 & 0x0FF0) == 0x08C0 {
                // ARMv8-M STL*/STLEX*: op3=o2[7:4] 8/9/A plain (o2[3:0]=F)
                // or C/D/E exclusive (o2[3:0]=Rd). Alignment is mandatory.
                if cpu.v8m {
                    let op3 = (o2 >> 4) & 0xF;
                    let bytes = [1u32, 2, 4][(op3 & 3) as usize];
                    let plain = matches!(op3, 8 | 9 | 10) && o2 & 0xF == 0xF;
                    let excl = matches!(op3, 12 | 13 | 14);
                    if plain || excl {
                        let addr = rr(cpu, rn, pc);
                        if addr % bytes != 0 {
                            return acqrel_align_fault(cpu, sys, mem, pc);
                        }
                        let v = rr(cpu, rt, pc);
                        let put = |mem: &mut FlatMemory| match bytes {
                            1 => mem.write8(addr, v as u8),
                            2 => {
                                mem.write8(addr, v as u8);
                                mem.write8(addr.wrapping_add(1), (v >> 8) as u8);
                            }
                            _ => mem.write32(addr, v),
                        };
                        if excl {
                            let ok = cpu.excl_addr == Some(addr);
                            if ok {
                                put(mem);
                            }
                            cpu.excl_addr = None;
                            cpu.regs.r[(o2 & 0xF) as usize] = if ok { 0 } else { 1 };
                        } else {
                            put(mem);
                        }
                        adv(cpu, pc, 4);
                        return true;
                    }
                }
                // Byte/halfword: o2 = Rt:F:size:Rd, no offset form exists.
                if o2 & 0x0F00 != 0x0F00 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let size = (o2 >> 4) & 0xF;
                if size != 4 && size != 5 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let rd = (o2 & 0xF) as usize;
                let v = rr(cpu, rt, pc);
                if size == 4 {
                    mem.write8(rr(cpu, rn, pc), (v & 0xFF) as u8);
                } else {
                    let a = rr(cpu, rn, pc);
                    // STREXH: halfword alignment mandatory (rsemu
                    // check_alignment always=true; §aligndual).
                    if a % 2 != 0 {
                        return acqrel_align_fault(cpu, sys, mem, pc);
                    }
                    mem.write8(a, (v & 0xFF) as u8);
                    mem.write8(a.wrapping_add(1), ((v >> 8) & 0xFF) as u8);
                }
                cpu.regs.r[rd] = 0;
                adv(cpu, pc, 4);
                return true;
            }
            // Word form (nibble 0x0840 only): o2 = Rt:Rd:imm8.
            let rd = ((o2 >> 8) & 0xF) as usize;
            // TT/TTT/TTA/TTAT share this space: Rt==15 && o2[5:0]==0
            // (an STREX with Rt==PC is UNPREDICTABLE in both arches).
            // TTA* (alt bit7) is UNDEFINED without the Security
            // Extension, and also from Non-secure state on a TrustZone
            // part (rsemu `test_target`: `alt && ns` -> UNDEFINED,
            // exec/tz.rs:761); from Secure state under TrustZone it
            // asks the other state's MPU (rsemu tt_response_tz, MIT).
            // S6 rand054 family: NS TTA executed here while rsemu
            // faulted UNDEFINED (escalating to Secure HardFault with
            // the NS USG enable clear), splitting every later insn.
            if cpu.v8m && rt == 15 && o2 & 0x3F == 0 {
                if o2 & 0x80 != 0 && (!cpu.tz || !cpu.secure) {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let resp = cpu.tt_response(sys, rr(cpu, rn, pc), o2 & 0x40 != 0, o2 & 0x80 != 0);
                cpu.regs.r[rd] = resp;
                adv(cpu, pc, 4);
                return true;
            }
            let addr =
                rr(cpu, rn, pc).wrapping_add((o2 & 0xFF).wrapping_mul(4));
            // STREX word: word alignment mandatory regardless of
            // CCR.UNALIGN_TRP/mappedness (rsemu LoadStoreExclusive
            // check_alignment(.., true) before write_mem). TT above
            // returns first (no memory access, no alignment fault).
            if addr % 4 != 0 {
                return acqrel_align_fault(cpu, sys, mem, pc);
            }
            mem.write32(addr, rr(cpu, rt, pc));
            cpu.regs.r[rd] = 0;
            adv(cpu, pc, 4);
            return true;
        }
        if (o1 & 0x0FF0) == 0x0850 || (o1 & 0x0FF0) == 0x08D0 {
            if o2 & 0x0F00 != 0x0F00 {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let rt = ((o2 >> 12) & 0xF) as usize;
            if (o1 & 0x0FF0) == 0x08D0 {
                // ARMv8-M LDA*/LDAEX*: op3=o2[7:4] 8/9/A plain or C/D/E
                // exclusive, o2[3:0]=F. Alignment is mandatory.
                if cpu.v8m {
                    let op3 = (o2 >> 4) & 0xF;
                    if matches!(op3, 8 | 9 | 10 | 12 | 13 | 14) && o2 & 0xF == 0xF {
                        let bytes = [1u32, 2, 4][(op3 & 3) as usize];
                        let addr = rr(cpu, rn, pc);
                        if addr % bytes != 0 {
                            return acqrel_align_fault(cpu, sys, mem, pc);
                        }
                        let v = match bytes {
                            1 => mem.read8(addr) as u32,
                            2 => (mem.read8(addr) as u32)
                                | ((mem.read8(addr.wrapping_add(1)) as u32) << 8),
                            _ => mem.read32(addr),
                        };
                        if op3 >= 12 {
                            cpu.excl_addr = Some(addr);
                        }
                        cpu.regs.r[rt] = v;
                        adv(cpu, pc, 4);
                        return true;
                    }
                }
                // Byte/halfword: [3:0] fixed F (no offset form exists).
                let size = (o2 >> 4) & 0xF;
                if (size != 4 && size != 5) || o2 & 0xF != 0xF {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let addr = rr(cpu, rn, pc);
                // LDREXH: halfword alignment mandatory (rsemu
                // check_alignment always=true; §aligndual).
                if size == 5 && addr % 2 != 0 {
                    return acqrel_align_fault(cpu, sys, mem, pc);
                }
                cpu.regs.r[rt] = if size == 4 {
                    mem.read8(addr) as u32
                } else {
                    (mem.read8(addr) as u32)
                        | ((mem.read8(addr.wrapping_add(1)) as u32) << 8)
                };
                adv(cpu, pc, 4);
                return true;
            }
            // Word form (nibble 0x0850): imm8 is address bits (scaled x4),
            // never a size select — even 0x4x/0x5x values are offsets.
            let addr =
                rr(cpu, rn, pc).wrapping_add((o2 & 0xFF).wrapping_mul(4));
            // LDREX word: word alignment mandatory regardless of
            // CCR.UNALIGN_TRP/mappedness (rsemu check_alignment true).
            if addr % 4 != 0 {
                return acqrel_align_fault(cpu, sys, mem, pc);
            }
            cpu.regs.r[rt] = mem.read32(addr);
            adv(cpu, pc, 4);
            return true;
        }
        // LDM / STM (bits[11:9]==100, bit6==0; IA iff bit8==0, W=bit5, L=bit4)
        if (o1 & 0x0E40) == 0x0800 {
            let ia = o1 & 0x0100 == 0;
            let w = o1 & 0x0020 != 0;
            let l = o1 & 0x0010 != 0;
            let list = o2;
            let n = list.count_ones() as u32;
            if n == 0 {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let mut a = cpu.regs.r[rn];
            // ARMv8-M STMDB SP!: refuse the whole store before any
            // write below the limit (PUSH.W shares this arm).
            if !ia && w && rn == 13 && cpu.sp_violates(sys, a.wrapping_sub(n * 4)) {
                return stkof_fault(cpu, sys, mem);
            }
            if !ia {
                a = a.wrapping_sub(n * 4);
                if w {
                    cpu.regs.r[rn] = a;
                }
            }
            let mut newpc: Option<u32> = None;
            // Partial-bind abort (B1.5.10): on a latched fault stop after
            // the faulting element — earlier loads stay bound, the
            // faulting/later registers keep pre-load values, base restored
            // (unless Rn itself already loaded: the loaded value wins).
            let orig_base = cpu.regs.r[rn];
            let mut rn_loaded = false;
            let fseq = crate::system::fault_seq();
            for i in 0..16 {
                if (list >> i) & 1 == 1 {
                    if l {
                        let v = mem.read32(a);
                        if fault_since(fseq) {
                            if w && rn_loaded {
                                // loaded Rn value stands (no restore)
                            } else if w && ia {
                                // IA writeback happens at the end; nothing written yet
                            } else if w {
                                cpu.regs.r[rn] = orig_base;
                            }
                            return true;
                        }
                        if i == rn {
                            rn_loaded = true;
                        }
                        if i == 15 {
                            newpc = Some(v);
                        } else {
                            // (If Rn itself is in a writeback list the
                            // loaded value wins; firmware never does this.)
                            cpu.regs.r[i as usize] = v;
                        }
                    } else {
                        let v = if i == 15 { (pc + 4) & !3 } else { cpu.regs.r[i as usize] };
                        mem.write32(a, v);
                        if fault_since(fseq) {
                            if w && !ia {
                                cpu.regs.r[rn] = orig_base;
                            }
                            return true;
                        }
                    }
                    a += 4;
                }
            }
            if w && ia && !(l && (list >> rn) & 1 == 1) {
                cpu.regs.r[rn] = a;
            }
            if let Some(t) = newpc {
                return branch_k(cpu, sys, mem, t, pc, op1, op2, 4, BR_BX);
            }
            adv(cpu, pc, 4);
            return true;
        }
        // STRD / LDRD: same bits[11:9]==100 as LDM/STM but bit6==1
        // (complementary patterns 0x0800 vs 0x0840; GAS-verified).
        if (o1 & 0x0E40) == 0x0840 {
            let p = o1 & 0x0100 != 0;
            let u = o1 & 0x0080 != 0;
            let w = o1 & 0x0020 != 0;
            let l = o1 & 0x0010 != 0;
            if !p && !w {
                return fault(cpu, sys, mem, pc, op1, op2, 4); // P=0,W=0: UNDEFINED
            }
            // GAS-verified: first reg Rt = op2[15:12], second Rt2 = op2[11:8].
            let rt = ((o2 >> 12) & 0xF) as usize;
            let rt2 = ((o2 >> 8) & 0xF) as usize;
            // LDRD/STRD imm8 is word-scaled (GAS: `ldrd [r3],#8` = op2 0x02).
            let off = (o2 & 0xFF) * 4;
            let base = rr(cpu, rn, pc);
            // Post-indexed (P=0, e.g. `ldrd r1,r2,[r3],#8` — used for
            // 64-bit struct copies; faulted here before): access at the
            // unmodified base, writeback after.
            let addr = if p {
                if u {
                    base.wrapping_add(off)
                } else {
                    base.wrapping_sub(off)
                }
            } else {
                base
            };
            // LDRD/STRD are always word-aligned, whatever UNALIGN_TRP
            // says (rsemu check_alignment(addr,4,true), DDI 0403
            // A7.7.49) — checked before any access/bind/writeback, so
            // the trap precedes MPU/bus outcome in every space.
            if addr % 4 != 0 {
                return acqrel_align_fault(cpu, sys, mem, pc);
            }
            // Partial-bind abort per element (B1.5.10): a fault on word1
            // binds Rt only; on word2 Rt stands, Rt2/writeback skipped.
            let fseq = crate::system::fault_seq();
            if l {
                let v1 = mem.read32(addr);
                if fault_since(fseq) {
                    return true;
                }
                cpu.regs.r[rt] = v1;
                let v2 = mem.read32(addr.wrapping_add(4));
                if fault_since(fseq) {
                    return true;
                }
                cpu.regs.r[rt2] = v2;
            } else {
                mem.write32(addr, rr(cpu, rt, pc));
                if fault_since(fseq) {
                    return true;
                }
                mem.write32(addr.wrapping_add(4), rr(cpu, rt2, pc));
                if fault_since(fseq) {
                    return true;
                }
            }
            if w {
                cpu.regs.r[rn] = if p {
                    addr
                } else if u {
                    base.wrapping_add(off)
                } else {
                    base.wrapping_sub(off)
                };
            }
            adv(cpu, pc, 4);
            return true;
        }
        return fault(cpu, sys, mem, pc, op1, op2, 4);
    } else if cpu.v8m && mve_decode(((o1 as u32) << 16) | o2 as u32).is_some() {
        // ---- ARMv8.1-M Helium integer core (S7b): exact-shape claim
        // ahead of the FPU arm (shared coprocessor space). v8m off:
        // never claimed, FPU/fault fates bit-identical. ----
        return exec_mve(cpu, sys, mem, pc, op1, op2);
    } else if (o1 & 0xF000) == 0xE000 || (o1 & 0xFF00) == 0xFE00 {
        // ---- EC/ED/EE/EF + FE rounding-VCVT: FPU (VFPv4-SP, coproc 10/11) ----
        // Bitfield ground truth: docs/encodings/fpu*.s (see README there).
        // (Sd=(Vd<<1)|D, Sn=(Vn<<1)|N, Sm=(Vm<<1)|M; D-lists use D:Vd with
        // D HIGH; VLDM counts imm8 S-regs / imm8/2 D-regs; VCVT frac =
        // 32-2*imm4-opbit; VFPExpandImm pinned by vmov #1.0/#2.0/#-0.5/#6.75).
        // No other coprocessor exists on the M4F: non-0xA/0xB is a fault.
        // ---- cp15 cache maintenance + ID (Cortex-M7) ----
        // MCR: hw1 1110 1110 op1 CRn / hw2 Rt 1111 op2 CRm; MRC: hw1 EFxx
        // (GAS-probed -mcpu=cortex-m7). Claimed forms only: MCR p15,0,Rt,c7
        // (maintenance -> mem.cache_cp15_maint) and cache ID reads CLIDR
        // (mrc p15,1,Rt,c0,c0,1) / CCSIDR (mrc p15,1,Rt,c0,c0,0) / CTR
        // (mrc p15,0,Rt,c0,c0,1) / CSSELR (mrc/mcr p15,2,Rt,c0,c0,0),
        // routed through the SCB MMIO arms (single storage in scb.rs).
        // Privileged only; unprivileged -> UsageFault NOCP class.
        if (o2 >> 8) & 0xF == 0xF {
            let is_mcr = (o1 & 0xFF00) == 0xEE00;
            let is_mrc = (o1 & 0xFF00) == 0xEF00;
            if is_mcr || is_mrc {
                let op1c = (o1 >> 5) & 7;
                let crn = o1 & 0xF;
                let rt = ((o2 >> 12) & 0xF) as usize;
                let op2c = (o2 >> 5) & 7;
                let crm = o2 & 0xF;
                if !crate::system::current_privileged() {
                    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
                    sys.p.write(sys, 0xE000ED28, 4, cfsr | 0x0008_0000);
                    if !cpu.deliver_irqs {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    adv(cpu, pc, 4);
                    let target = if sys.p.read(sys, 0xE000ED24, 4) & (1 << 18) != 0 { -10 } else { -13 };
                    cpu.raise_sync(sys, mem, target);
                    return cpu.fault.is_none();
                }
                if crn == 7 && op1c == 0 {
                    if !is_mcr || !mem.cache_cp15_maint(crm, op2c, rr(cpu, rt, pc)) {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    adv(cpu, pc, 4);
                    return true;
                }
                let handled = match (crn, crm, op1c, op2c, is_mcr) {
                    (0, 0, 1, 1, false) => { cpu.regs.r[rt] = sys.p.read(sys, 0xE000ED78, 4); true } // CLIDR
                    (0, 0, 1, 0, false) => { cpu.regs.r[rt] = sys.p.read(sys, 0xE000ED80, 4); true } // CCSIDR
                    (0, 0, 0, 1, false) => { cpu.regs.r[rt] = sys.p.read(sys, 0xE000ED7C, 4); true } // CTR
                    (0, 0, 2, 0, false) => { cpu.regs.r[rt] = sys.p.read(sys, 0xE000ED84, 4); true } // CSSELR read
                    (0, 0, 2, 0, true) => { sys.p.write(sys, 0xE000ED84, 4, rr(cpu, rt, pc)); true } // CSSELR write
                    _ => false,
                };
                if !handled {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                adv(cpu, pc, 4);
                return true;
            }
        }
        if (o2 >> 8) & 0xF != 0xA && (o2 >> 8) & 0xF != 0xB {
            return fault(cpu, sys, mem, pc, op1, op2, 4);
        }
        // CPACR gate: CP10+CP11 need full access AND FPEXC.EN set, plus
        // FPCCR.USER for unprivileged use — else UsageFault NOCP (UFSR
        // bit 3 = CFSR bit 19 latched; without delivery this is a loud
        // fault like SVC — polling firmware never touches the FPU without
        // enabling it, so hitting this is a bug worth surfacing). Without
        // SHCSR.USGFAULTENA it escalates to HardFault. Each successful FPU
        // arm sets CONTROL.FPCA like hardware (drives lazy stacking on
        // exception entry).
        let (cpacr_ok, fpexc_en, fpccr_user) = sys.p.fpu_gate_fast();
        let user_ok = crate::system::current_privileged() || fpccr_user;
        if !cpacr_ok || !fpexc_en || !user_ok {
            let cfsr = sys.p.read(sys, 0xE000ED28, 4);
            sys.p.write(sys, 0xE000ED28, 4, cfsr | 0x0008_0000);
            if !cpu.deliver_irqs {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            adv(cpu, pc, 4);
            let target = if sys.p.read(sys, 0xE000ED24, 4) & (1 << 18) != 0 { -10 } else { -13 };
            cpu.raise_sync(sys, mem, target);
            return cpu.fault.is_none();
        }
        // Lazy-stacking completion (shared with MVE; see the helper).
        if fp_lazy_complete(cpu, sys, mem, pc, op1, op2) {
            return fault(cpu, sys, mem, pc, op1, op2, 4);
        }
        // ---- (b) moves + MF/VMSR + VLDR/VSTR/VLDM/VSTM ----
        // S-numbering (probe-verified): Sd=(Vd<<1)|D, Sn=(Vn<<1)|N,
        // Sm=(Vm<<1)|M with D=o1[6], N=o2[7], M=o2[5]. D-lists use D:Vd
        // (D HIGH). sz=o2[8] must be 0 (no double-precision datapath on
        // FPv4-SP). Every successful arm sets CONTROL.FPCA like hardware.
        let vd4 = ((o2 >> 12) & 0xF) as usize;
        let dbit = ((o1 >> 6) & 1) as usize;
        let nbit = ((o2 >> 7) & 1) as usize;
        let mbit = ((o2 >> 5) & 1) as usize;
        let sd = (vd4 << 1) | dbit;
        let sn = (((o1 & 0xF) as usize) << 1) | nbit;
        let sm = (((o2 & 0xF) as usize) << 1) | mbit;
        // ---- FE-space scalar VMAXNM/VMINNM.F32 ----
        // GAS-verified shape: 1111 1110 1 D 00 Vn / Vd 1010 N op M 0 Vm
        // (op = o2 bit6: 1=min, 0=max; vminnm s13,s13,s14 = FEC6 6AC7,
        // hit by Betaflight F722 unified). Claimed BEFORE the rounding-
        // VCVT arm below: Vn>=13 forms carry opc2>=0xD and were silently
        // misdecoded as VCVT there (VCVT has o1 bits5:4=11, disjoint).
        // NaN law mirrors the MVE vector arm (NaN yields the other
        // operand quieted, IOC on SNaN; equal zeros -> av|bv / av&bv).
        if (o1 & 0xFF00) == 0xFE00 && (o1 >> 7) & 1 == 1 && (o1 >> 5) & 1 == 0
            && (o1 >> 4) & 1 == 0 && (o2 >> 8) & 1 == 0 && (o2 >> 4) & 1 == 0
        {
            let min = (o2 >> 6) & 1 == 1;
            let fpscr0 = cpu.regs.fpscr;
            let av = fpu_flush(cpu.regs.s[sn], fpscr0);
            let bv = fpu_flush(cpu.regs.s[sm], fpscr0);
            let a_nan = av & 0x7F80_0000 == 0x7F80_0000 && av & 0x7FFF_FF != 0;
            let b_nan = bv & 0x7F80_0000 == 0x7F80_0000 && bv & 0x7FFF_FF != 0;
            let a_snan = a_nan && av & 0x0040_0000 == 0;
            let b_snan = b_nan && bv & 0x0040_0000 == 0;
            // rsemu FPMaxNum law: only a QUIET NaN is substituted by
            // the other operand (unchanged); a signaling NaN propagates
            // (quieted) + IOC even against a number.
            let r = if a_snan || b_snan {
                cpu.regs.fpscr |= FPSCR_IOC;
                if a_snan { av | 0x0040_0000 } else { bv | 0x0040_0000 }
            } else if a_nan && b_nan {
                av | 0x0040_0000
            } else if a_nan {
                bv
            } else if b_nan {
                av
            } else {
                let (ad, _) = f32_to_dp(av, fpscr0);
                let (bd, _) = f32_to_dp(bv, fpscr0);
                let x = f64::from_bits(ad);
                let y = f64::from_bits(bd);
                if x == y {
                    if x == 0.0 {
                        if min { av | bv } else { av & bv }
                    } else {
                        av
                    }
                } else if (x > y) != min {
                    av
                } else {
                    bv
                }
            };
            cpu.regs.s[sd] = r;
            cpu.regs.control |= 4;
            adv(cpu, pc, 4);
            return true;
        }
        // ---- FE-space scalar VSEL<cc>.F32 (FPv5) ----
        // rsemu fpisa decode_v5: bit23=0, o2 bits6:4 gate 0, cc = bits21:20
        // (00 EQ, 01 VS, 10 GE, 11 GT) tested against the INTEGER APSR
        // NZCV; Sd = cond ? Sn : Sm as a bit move. BF F722 hit
        // vseleq s13,s13,s14 = FE46 6A87. SP only (sz bit8 = 0).
        if (o1 & 0xFF00) == 0xFE00 && (o1 >> 7) & 1 == 0 && (o2 >> 6) & 1 == 0
            && (o2 >> 4) & 1 == 0 && (o2 >> 8) & 1 == 0
        {
            let xpsr = cpu.regs.xpsr;
            let n = (xpsr >> 31) & 1 == 1;
            let z = (xpsr >> 30) & 1 == 1;
            let v = (xpsr >> 28) & 1 == 1;
            let take_n = match (o1 >> 4) & 3 {
                0 => z,
                1 => v,
                2 => n == v,
                _ => !z && n == v,
            };
            cpu.regs.s[sd] = if take_n { cpu.regs.s[sn] } else { cpu.regs.s[sm] };
            cpu.regs.control |= 4;
            adv(cpu, pc, 4);
            return true;
        }
        // ---- FE-space VRINTA/N/P/M.F32 (FPv5) ----
        // rsemu fpisa decode_v5: bit23=1, cc=11, bits19:18=10,
        // o2 bits7:6=01, mode=o1 bits1:0 (00 ties-away, 01 ties-even,
        // 10 +inf, 11 -inf). BF F722: vrinta s14,s0 = FEB8 7A40.
        // SP only. Rounding via f64 is exact here: |x|>=2^23 is already
        // integral in f32; below that the integer result is exact in
        // f64 and representable in f32 on the way back.
        if (o1 & 0xFF00) == 0xFE00 && (o1 >> 7) & 1 == 1 && ((o1 >> 4) & 3) == 3
            && ((o1 >> 2) & 3) == 2 && ((o2 >> 6) & 3) == 1 && (o2 >> 8) & 1 == 0
        {
            let fpscr0 = cpu.regs.fpscr;
            let src = fpu_flush(cpu.regs.s[sm], fpscr0);
            let r = if src & 0x7F80_0000 == 0x7F80_0000 && src & 0x7FFF_FF != 0 {
                if src & 0x0040_0000 == 0 {
                    cpu.regs.fpscr |= FPSCR_IOC;
                }
                src | 0x0040_0000
            } else if src & 0x7F80_0000 == 0x7F80_0000 {
                src
            } else {
                let x = f64::from_bits(f32_to_dp(src, fpscr0).0);
                let y = if x.abs() >= 8388608.0 {
                    x
                } else {
                    match o1 & 3 {
                        0 => if x >= 0.0 { (x + 0.5).floor() } else { (x - 0.5).ceil() },
                        1 => x.round_ties_even(),
                        2 => x.ceil(),
                        _ => x.floor(),
                    }
                };
                // rsemu rint_mode: VRINTA/N/P/M signal=false — no IXC.
                (y as f32).to_bits()
            };
            cpu.regs.s[sd] = r;
            cpu.regs.control |= 4;
            adv(cpu, pc, 4);
            return true;
        }
        // ---- FE-space rounding VCVT (vcvtp/m/n.<dt>.f32/f64) ----
        // GAS (.pw-scratch/vcvtprobe*.s): FEF[x] with opc2[1:0] = 01=N
        // (nearest, ties away), 10=P (+inf), 11=M (-inf); opc2==0xC (mode
        // 00) and opc2<0xC are unallocated. Signedness is opb3 (the
        // op2[7,6,4] selector): 6 = signed, 2 = unsigned. sz (op2[8])
        // selects the f32 (SP numbering) vs f64 (D numbering, fp_dp only)
        // source. Body mirrors the plain VCVT-to-int arms with the
        // rounding mode forced instead of FPSCR.RMode (mode 4 = ties
        // away). OpenMV4 faulted here: vcvtp.s32.f32 FEFE 7AC7.
        if (o1 & 0xFF00) == 0xFE00 {
            let opc2 = o1 & 0xF;
            let opb3 = (((o2 >> 6) & 0x3) << 1) | ((o2 >> 4) & 0x1);
            if opc2 < 0xD || (opb3 != 6 && opb3 != 2) {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let rmode = match opc2 & 3 {
                1 => 4,
                2 => 1,
                _ => 2,
            };
            let signed = opb3 == 6;
            let fpscr0 = cpu.regs.fpscr;
            if (o2 >> 8) & 1 == 0 {
                let x = f32::from_bits(fpu_flush(cpu.regs.s[sm], fpscr0)) as f64;
                let (r, invalid) = fpu_round_int(x, signed, rmode);
                if invalid {
                    let sat = if x.is_nan() {
                        0
                    } else if x > 0.0 {
                        if signed { 0x7FFF_FFFF } else { 0xFFFF_FFFF }
                    } else if signed {
                        0x8000_0000
                    } else {
                        0
                    };
                    cpu.regs.s[sd] = sat;
                    cpu.regs.fpscr |= FPSCR_IOC;
                } else {
                    cpu.regs.s[sd] = r;
                    let exact = if signed { (r as i32) as f64 == x } else { r as f64 == x };
                    if !exact {
                        cpu.regs.fpscr |= FPSCR_IXC;
                    }
                }
            } else {
                if !cpu.fp_dp {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let mm = (mbit << 4) | (o2 & 0xF) as usize;
                let (r, fl) = dp_to_int_r(cpu.regs.d_read(mm), fpscr0, signed, 0, rmode);
                cpu.regs.s[sd] = r;
                cpu.regs.fpscr |= fl;
            }
            cpu.regs.control |= 4;
            adv(cpu, pc, 4);
            return true;
        }
        // ---- EE: VMRS/VMSR + VMOV family (prefix-gated: the opc1/op
        // shapes below also match EC/ED multiples — e.g. VPOP ECBD 0A04
        // hits the VMOV-imm shape — so the EE prefix must be verified).
        if (o1 & 0xFF00) == 0xEE00 {
        // VMRS / VMSR (op1 selects the register — GAS fpu16.s — AND op2lo
        // == 0x10 AND sz == 0; Rt = Vd field, 0xF = APSR_nzcv for FPSCR).
        // op1: EEE1 = VMSR FPSCR; EEF1 = VMRS FPSCR; EEF7 = MVFR0;
        // EEF6 = MVFR1; EEF5 = MVFR2 (per-chip IDs, read via MMIO below);
        // EEF8/EEE8 = VMRS/VMSR FPEXC.
        // FPEXC: bit 31 (EX) is live LSPACT (outstanding lazy state);
        // bit 30 (EN) is CPACR-full && the VMSR-writable EN shadow (reset
        // set). Clearing EN bricks FPU access until reset — including the
        // VMSR that would re-enable it — which is exactly what silicon
        // does (a disabled coprocessor faults ALL cp10/11 insns).
        // Full-shape gate (as with VMOV-core): B-group ops with a high odd
        // dest (e.g. vsqrt s17,s18 = EEF1 8AC9) share these op1s and must
        // fall through (same lesson as VMOV-core vs VMLA below).
        if (o1 == 0xEEF1 || o1 == 0xEEE1 || o1 == 0xEEF7 || o1 == 0xEEF6
            || o1 == 0xEEF5 || o1 == 0xEEF8 || o1 == 0xEEE8)
            && (o2 & 0xFF) == 0x10
            && (o2 >> 8) & 1 == 0
        {
            if o1 == 0xEEF1 {
                if vd4 == 0xF {
                    cpu.regs.xpsr = (cpu.regs.xpsr & !0xF000_0000) | (cpu.regs.fpscr & 0xF000_0000);
                } else {
                    if vd4 == 13 {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    cpu.regs.r[vd4] = cpu.regs.fpscr;
                }
            } else if o1 == 0xEEE1 {
                if vd4 == 13 || vd4 == 15 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                cpu.regs.fpscr = (cpu.regs.fpscr & !0xFFC0_01FF)
                    | (rr(cpu, vd4, pc) & 0xFFC0_01FF);
            } else if o1 == 0xEEF8 {
                // VMRS FPEXC: EX = live LSPACT, EN = effective enable.
                if vd4 == 13 || vd4 == 15 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let ex = (sys.p.read(sys, 0xE000EF34, 4) & 1) << 31;
                let en = u32::from(
                    sys.p.read(sys, 0xE000ED88, 4) & 0x00F0_0000 == 0x00F0_0000
                        && sys.p.fpu_fpexc_en(),
                ) << 30;
                cpu.regs.r[vd4] = ex | en;
            } else if o1 == 0xEEE8 {
                // VMSR FPEXC: only EN (bit 30) is writable.
                if vd4 == 13 || vd4 == 15 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                sys.p.set_fpu_fpexc_en(rr(cpu, vd4, pc) & (1 << 30) != 0);
            } else {
                // MVFR0/1/2: read-only ID values (no APSR form: Rt=15
                // UNPREDICTABLE here, unlike the FPSCR form above).
                if vd4 == 13 || vd4 == 15 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                // MVFR values come from the FPU slot's per-chip
                // constants (M4F default, M7 via the chip hint) so
                // VMRS and the MMIO MVFR0-2 reads always agree.
                cpu.regs.r[vd4] = sys.p.read(sys, if o1 == 0xEEF7 {
                    0xE000_EF40
                } else if o1 == 0xEEF6 {
                    0xE000_EF44
                } else {
                    0xE000_EF48
                }, 4);
            }
            cpu.regs.control |= 4;
            adv(cpu, pc, 4);
            return true;
        }
        // VMOV core<->S (Vn field varies in o1 low nibble). The op1 shape
        // (EE10/EE00) is SHARED with VNMLA/VNMLS/VMLA/VMLS, so the full
        // shape (op2lo == 0x10|N<<7, sz == 0) must match before claiming;
        // otherwise fall through to the 3-reg arm. Rt=13/15 UNPREDICTABLE.
        if ((o1 & 0xFFF0) == 0xEE10 || (o1 & 0xFFF0) == 0xEE00)
            && ((o2 & 0xFF) == 0x10 || (o2 & 0xFF) == 0x90)
            && (o2 >> 8) & 1 == 0
        {
            if vd4 == 13 || vd4 == 15 {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            if (o1 & 0xFFF0) == 0xEE10 {
                cpu.regs.r[vd4] = cpu.regs.s[sn];
            } else {
                cpu.regs.s[sn] = rr(cpu, vd4, pc);
            }
            cpu.regs.control |= 4;
            adv(cpu, pc, 4);
            return true;
        }
        // VMOV-imm DP (sz=1, fp_dp only; docs/encodings/fpdp.s:
        // vmov.f64 d16,#1.0=EEF7 0B00, d31,#-0.5=EEFE FB00). Dest is a
        // D register: Dd = (D<<4)|Vd with D=o1[6] (HIGH bit, unlike the
        // SP Sd field). imm8 and the opc1 B|F shape are shared with SP.
        if (((o1 >> 4) & 0xF) == 0xB || ((o1 >> 4) & 0xF) == 0xF) && (o2 & 0xF0) == 0x00 && (o2 >> 8) & 1 != 0 {
            if !cpu.fp_dp {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let dd = (dbit << 4) | vd4;
            cpu.regs.d_write(dd, vfp_expand_imm64(((o1 & 0xF) << 4) | (o2 & 0xF)));
            cpu.regs.control |= 4;
            adv(cpu, pc, 4);
            return true;
        }
        // VMOV-imm (opc1-field==1D11, i.e. 0xB/0xF covering D=0/1, with
        // op2[7:4]==0): imm8 = opc2:op2[3:0]. sz must be 0. (The D bit
        // lives inside the opc1 nibble for this form, hence B|F.)
        if (((o1 >> 4) & 0xF) == 0xB || ((o1 >> 4) & 0xF) == 0xF) && (o2 & 0xF0) == 0x00 && (o2 >> 8) & 1 == 0 {
            cpu.regs.s[sd] = vfp_expand_imm(((o1 & 0xF) << 4) | (o2 & 0xF));
            cpu.regs.control |= 4;
            adv(cpu, pc, 4);
            return true;
        }
        // ---- Plain VRINTR/Z/X.F32 (rsemu data-other) ----
        // opc1 1x11, opc2=o1&0xF, opc3_high=o2 bit7: opc2=6,bit7=1 ->
        // RintZ (BF F722: vrintz s15,s15 = EEF6 7AE7); opc2=6,bit7=0 ->
        // RintR (FPSCR mode, no IXC); opc2=7,bit7=0 -> RintX (FPSCR
        // mode, IXC on inexact). SP only (sz bit8=0), o2 bit6=1 fixed.
        // Claimed ahead of the DP selector (opc=15 there for EEF6):
        // the bit23=1 term is load-bearing — without it, VSUB forms
        // with Vn=7 (EE77, bit23=0, DP opc=7) matched opc2=7 and
        // executed as VRINTX (copy of Vm), found by the fpu_g4 guest
        // (2.25-1.5 -> 2.0). Genuine VRINT forms are EEF6/EEF7 (bit23=1).
        if ((o1 >> 7) & 1) == 1 && ((o1 >> 4) & 3) == 3
            && ((o1 & 0xF) == 6 || ((o1 & 0xF) == 7 && (o2 >> 7) & 1 == 0))
            && (o2 >> 6) & 1 == 1 && (o2 >> 8) & 1 == 0 && (o2 >> 4) & 1 == 0
        {
            let fpscr0 = cpu.regs.fpscr;
            let src = fpu_flush(cpu.regs.s[sm], fpscr0);
            let r = if f32_nan(src) {
                if f32_snan(src) {
                    cpu.regs.fpscr |= FPSCR_IOC;
                }
                src | 0x0040_0000
            } else if f32_inf(src) {
                src
            } else {
                let x = f64::from_bits(f32_to_dp(src, fpscr0).0);
                let mode = if (o1 & 0xF) == 6 && (o2 >> 7) & 1 == 1 {
                    3u32 // RintZ: toward zero
                } else {
                    fpu_rmode(fpscr0)
                };
                let y = if x.abs() >= 8388608.0 {
                    x
                } else {
                    match mode {
                        0 => x.round_ties_even(),
                        1 => x.ceil(),
                        2 => x.floor(),
                        _ => x.trunc(),
                    }
                };
                if (o1 & 0xF) == 7 && y != x {
                    cpu.regs.fpscr |= FPSCR_IXC;
                }
                (y as f32).to_bits()
            };
            cpu.regs.s[sd] = r;
            cpu.regs.control |= 4;
            adv(cpu, pc, 4);
            return true;
        }
        // ---- (c) EE data-processing op selector ----
        // The D bit (o1[6]) is NOT part of the opcode: opc = bit23 :
        // bits21:20 : op2[6] (4 bits). The old (o1>>4)&0xF form included
        // D and misdecoded every odd-high-reg arithmetic op (firmware hit
        // vadd s15,s13,s15 = EE76 7AA7). GAS table (fpu*.s, fpu11-13.s):
        // 0 MLA, 1 MLS, 2 NMLS, 3 NMLA, 4 MUL, 5 NMUL, 6 ADD, 7 SUB,
        // 8 DIV, 10 FNMS, 11 FNMA, 12 FMA, 13 FMS (9 = no op).
        // MLA/MLS are UNFUSED (mul then add in f32 — never mul_add);
        // fused forms use single rounding (exact u128 path).
        // sz (o2[8]) must be 0 and op2[4] must be 0 throughout (both
        // GAS-verified fixed; fault otherwise, never silent).
        let opc = (((o1 >> 7) & 1) << 3) | (((o1 >> 4) & 0x3) << 1) | ((o2 >> 6) & 1);
        let fpscr0 = cpu.regs.fpscr;
        if opc <= 8 || opc == 10 || opc == 11 || opc == 12 || opc == 13 {
            if (o2 >> 8) & 1 != 0 {
                // DP 3-reg (sz=1, fp_dp only; docs/encodings/fpdp.s).
                // Register fields are D registers: Dd=(D<<4)|Vd,
                // Dn=(N<<4)|Vn, Dm=(M<<4)|Vm — the extension bit is
                // the HIGH bit here (unlike SP Sd=(Vd<<1)|D).
                if !cpu.fp_dp || (o2 & 0x10) != 0 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let dd = (dbit << 4) | vd4;
                // Dn/Dm = (ext<<4)|field — the 1-bit extension is the
                // HIGH bit (the <<4 belongs on nbit/mbit, not the fields;
                // swapped here once produced D indices 32..241).
                let nn = (nbit << 4) | (o1 & 0xF) as usize;
                let mm = (mbit << 4) | (o2 & 0xF) as usize;
                let (r, fl) = match opc {
                    6 => dp_addsub(fpscr0, cpu.regs.d_read(nn), cpu.regs.d_read(mm), false),
                    7 => dp_addsub(fpscr0, cpu.regs.d_read(nn), cpu.regs.d_read(mm), true),
                    4 => dp_mul(fpscr0, cpu.regs.d_read(nn), cpu.regs.d_read(mm), false),
                    5 => dp_mul(fpscr0, cpu.regs.d_read(nn), cpu.regs.d_read(mm), true),
                    8 => dp_div(fpscr0, cpu.regs.d_read(nn), cpu.regs.d_read(mm)),
                    0 => dp_mla(fpscr0, cpu.regs.d_read(dd), cpu.regs.d_read(nn), cpu.regs.d_read(mm), false, false),
                    1 => dp_mla(fpscr0, cpu.regs.d_read(dd), cpu.regs.d_read(nn), cpu.regs.d_read(mm), true, false),
                    3 => dp_mla(fpscr0, cpu.regs.d_read(dd), cpu.regs.d_read(nn), cpu.regs.d_read(mm), false, true),
                    2 => dp_mla(fpscr0, cpu.regs.d_read(dd), cpu.regs.d_read(nn), cpu.regs.d_read(mm), true, true),
                    12 => dp_fma(fpscr0, cpu.regs.d_read(dd), cpu.regs.d_read(nn), cpu.regs.d_read(mm), false, false),
                    13 => dp_fma(fpscr0, cpu.regs.d_read(dd), cpu.regs.d_read(nn), cpu.regs.d_read(mm), true, false),
                    11 => dp_fma(fpscr0, cpu.regs.d_read(dd), cpu.regs.d_read(nn), cpu.regs.d_read(mm), false, true),
                    10 => dp_fma(fpscr0, cpu.regs.d_read(dd), cpu.regs.d_read(nn), cpu.regs.d_read(mm), true, true),
                    _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
                };
                cpu.regs.d_write(dd, r);
                cpu.regs.fpscr |= fl;
                cpu.regs.control |= 4;
                adv(cpu, pc, 4);
                return true;
            }
            if (o2 & 0x10) != 0 {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let (r, fl) = match opc {
                6 => fpu_add(fpscr0, cpu.regs.s[sn], cpu.regs.s[sm], false),
                7 => fpu_add(fpscr0, cpu.regs.s[sn], cpu.regs.s[sm], true),
                4 => fpu_mul(fpscr0, cpu.regs.s[sn], cpu.regs.s[sm], false),
                5 => fpu_mul(fpscr0, cpu.regs.s[sn], cpu.regs.s[sm], true),
                8 => fpu_div(fpscr0, cpu.regs.s[sn], cpu.regs.s[sm]),
                0 => fpu_mla(fpscr0, cpu.regs.s[sd], cpu.regs.s[sn], cpu.regs.s[sm], false, false),
                1 => fpu_mla(fpscr0, cpu.regs.s[sd], cpu.regs.s[sn], cpu.regs.s[sm], true, false),
                3 => fpu_mla(fpscr0, cpu.regs.s[sd], cpu.regs.s[sn], cpu.regs.s[sm], false, true),
                2 => fpu_mla(fpscr0, cpu.regs.s[sd], cpu.regs.s[sn], cpu.regs.s[sm], true, true),
                12 => fpu_fma(fpscr0, cpu.regs.s[sd], cpu.regs.s[sn], cpu.regs.s[sm], false, false),
                13 => fpu_fma(fpscr0, cpu.regs.s[sd], cpu.regs.s[sn], cpu.regs.s[sm], true, false),
                11 => fpu_fma(fpscr0, cpu.regs.s[sd], cpu.regs.s[sn], cpu.regs.s[sm], false, true),
                10 => fpu_fma(fpscr0, cpu.regs.s[sd], cpu.regs.s[sn], cpu.regs.s[sm], true, true),
                _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
            };
            cpu.regs.s[sd] = r;
            cpu.regs.fpscr |= fl;
            cpu.regs.control |= 4;
            adv(cpu, pc, 4);
            return true;
        }
        // ---- (c) B-group misc: MOV-reg/ABS/NEG/SQRT/CMP/VCVT ----
        // Zone: bit23==1 && bits21:20==3 (opc 14/15). The op selector is
        // op2[7,6,4] (opb3, 3 bits) — op2[5] is M (Sm data) and MUST NOT
        // participate: the old op2[7:4]-nibble match baked in M=1 and
        // missed every even-Sm form (faulted valid vcvt/f16/vmov/cmp).
        // sz (o2[8]) must be 0. GAS: fpu*.s + fpu12.s (vcmpe) + fpu13.s.
        {
            if opc < 14 {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            // ---- DP B-group (sz=1, fp_dp only) + vcvt.f64.f32 ----
            // Same (opc2, opb3) selectors as SP (docs/encodings/fpdp.s,
            // fpdp2.s for the f16 rejections). Register fields are D
            // registers (extension bit HIGH) except the single-precision
            // side of VCVT, which keeps SP numbering. Two exceptions to
            // "sz=1 means DP": (7,6) with sz=0 is vcvt.f64.f32 and
            // (7,6) with sz=1 is vcvt.f32.f64 (direction is sz there);
            // (2,*)/(3,*) with sz=1 (f16<->f64) do not exist -> fault.
            {
                let dp_opc2 = o1 & 0xF;
                let dp_opb3 = (((o2 >> 6) & 0x3) << 1) | ((o2 >> 4) & 0x1);
                let dp_sz = (o2 >> 8) & 1;
                if dp_sz == 1 || (dp_opc2 == 7 && dp_opb3 == 6) {
                    if !cpu.fp_dp {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    let dd = (dbit << 4) | vd4;
                    let mm = (mbit << 4) | (o2 & 0xF) as usize; // ext is HIGH bit
                    match (dp_opc2, dp_opb3) {
                        (0, 2) => {
                            cpu.regs.d_write(dd, cpu.regs.d_read(mm)); // vmov.f64 reg
                        }
                        (0, 6) => {
                            cpu.regs.d_write(dd, cpu.regs.d_read(mm) & !(1u64 << 63)); // vabs.f64
                        }
                        (1, 2) => {
                            cpu.regs.d_write(dd, cpu.regs.d_read(mm) ^ (1u64 << 63)); // vneg.f64
                        }
                        (1, 6) => {
                            let (r, fl) = dp_sqrt(fpscr0, cpu.regs.d_read(mm));
                            cpu.regs.d_write(dd, r);
                            cpu.regs.fpscr |= fl;
                        }
                        (4, 2) | (5, 2) | (4, 6) | (5, 6) => {
                            // vcmp/vcmpe.f64 (reg / #0): first source is
                            // the Dd field, NZCV -> FPSCR, unordered=C|V,
                            // IOC on SNaN always / any NaN for E forms.
                            if dp_opc2 == 5 && mbit != 0 {
                                return fault(cpu, sys, mem, pc, op1, op2, 4);
                            }
                            let exc = dp_opb3 == 6;
                            let a = dp_flush(cpu.regs.d_read(dd), fpscr0);
                            let b = if dp_opc2 == 5 { 0 } else { dp_flush(cpu.regs.d_read(mm), fpscr0) };
                            let mut fl = 0;
                            let nzcv = if dp_nan(a) || dp_nan(b) {
                                if dp_snan(a) || dp_snan(b) || exc {
                                    fl |= FPSCR_IOC;
                                }
                                0x3
                            } else {
                                // Total-order key (sign-magnitude flip);
                                // -0 == +0 by the both-zero case.
                                let ord = |w: u64| -> u64 {
                                    if w >> 63 == 1 { !w } else { w | (1u64 << 63) }
                                };
                                let both_zero = a & 0x7FFF_FFFF_FFFF_FFFF == 0
                                    && b & 0x7FFF_FFFF_FFFF_FFFF == 0;
                                let lt = !both_zero && ord(a) < ord(b);
                                let eq = both_zero || a == b;
                                ((lt as u32) << 3) | ((eq as u32) << 2) | ((!lt as u32) << 1)
                            };
                            cpu.regs.fpscr = (fpscr0 & !0xF000_0000) | (nzcv << 28);
                            cpu.regs.fpscr |= fl;
                        }
                        (8, 6) | (8, 2) => {
                            // vcvt.f64.s32/u32: int source is the S reg
                            // named by the Sm field (SP numbering).
                            let signed = dp_opb3 == 6;
                            cpu.regs.d_write(dd, dp_from_int(cpu.regs.s[sm], signed));
                        }
                        (0xC, 6) | (0xD, 6) | (0xC, 2) | (0xD, 2) => {
                            // vcvt.s32/u32.f64 (opb3=6, FPSCR RMode) /
                            // vcvtr.s32/u32.f64 (opb3=2, forced ties-away,
                            // rmode 4; GAS EEBD/EEBC 0B40): int dest is
                            // the S reg named by the Sd field (SP numbering).
                            let signed = dp_opc2 == 0xD;
                            let rm = if dp_opb3 == 6 { fpu_rmode(fpscr0) } else { 4 };
                            let (r, fl) = dp_to_int_r(cpu.regs.d_read(mm), fpscr0, signed, 0, rm);
                            cpu.regs.s[sd] = r;
                            cpu.regs.fpscr |= fl;
                        }
                        (0xA, _) | (0xB, _) | (0xE, _) | (0xF, _) => {
                            // vcvt fixed<->f64: single D field (dest ==
                            // source, GAS-rejected otherwise); the fixed
                            // operand is the low 32 bits of Dd (SP fixed
                            // semantics at DP width), to-fixed stores the
                            // result zero-extended over the whole Dd.
                            let hi = (o2 >> 4) & 0xF;
                            if hi != 0xC && hi != 0xE {
                                return fault(cpu, sys, mem, pc, op1, op2, 4);
                            }
                            let imm4 = o2 & 0xF;
                            let n = 32 - 2 * imm4 as i32 - ((o2 >> 5) & 1) as i32;
                            if n < 1 || n > 32 {
                                return fault(cpu, sys, mem, pc, op1, op2, 4);
                            }
                            let signed = (dp_opc2 & 1) == 0;
                            let to_fixed = (dp_opc2 & 4) != 0;
                            if !to_fixed {
                                let iv = cpu.regs.d_read(dd) as u32;
                                let (sign, mag) = if signed && (iv as i32) < 0 {
                                    (1u32, (iv as i32).unsigned_abs() as u128)
                                } else {
                                    (0u32, iv as u128)
                                };
                                let r = pack_exact(sign, mag, -n, false, fpu_rmode(fpscr0), &FMT_DP);
                                cpu.regs.d_write(dd, r.0);
                                cpu.regs.fpscr |= r.1;
                            } else {
                                let (r, fl) = dp_to_int(cpu.regs.d_read(dd), fpscr0, signed, n);
                                cpu.regs.d_write(dd, r as u64);
                                cpu.regs.fpscr |= fl;
                            }
                        }
                        (7, 6) => {
                            if dp_sz == 0 {
                                // vcvt.f64.f32 (dest Dd, source Sm-as-S)
                                let (r, fl) = f32_to_dp(cpu.regs.s[sm], fpscr0);
                                cpu.regs.d_write(dd, r);
                                cpu.regs.fpscr |= fl;
                            } else {
                                // vcvt.f32.f64 (dest Sd-as-S, source Dm)
                                let (r, fl) = dp_to_f32(cpu.regs.d_read(mm), fpscr0);
                                cpu.regs.s[sd] = r;
                                cpu.regs.fpscr |= fl;
                            }
                        }
                        _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
                    }
                    cpu.regs.control |= 4;
                    adv(cpu, pc, 4);
                    return true;
                }
            }
            if (o2 >> 8) & 1 != 0 {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            let opc2 = o1 & 0xF;
            let opb3 = (((o2 >> 6) & 0x3) << 1) | ((o2 >> 4) & 0x1);
            match (opc2, opb3) {
                (0, 2) => {
                    cpu.regs.s[sd] = cpu.regs.s[sm]; // VMOV-reg
                }
                (0, 6) => {
                    cpu.regs.s[sd] = cpu.regs.s[sm] & !0x8000_0000; // VABS (no flags, even SNaN)
                }
                (1, 2) => {
                    cpu.regs.s[sd] = cpu.regs.s[sm] ^ 0x8000_0000; // VNEG (no flags)
                }
                (1, 6) => {
                    let (r, fl) = fpu_sqrt(fpscr0, cpu.regs.s[sm]);
                    cpu.regs.s[sd] = r;
                    cpu.regs.fpscr |= fl;
                }
                (4, 2) | (5, 2) | (4, 6) | (5, 6) => {
                    // VCMP reg / #0 and VCMPE reg / #0 (quiet opb3=2,
                    // signaling-E opb3=6; GAS fpu12.s). NZCV -> FPSCR (never
                    // xPSR); unordered (any NaN) = N=0,Z=0,C=1,V=1. IOC on
                    // SNaN always, and on QNaN too for the E form. #0 forms
                    // (opc2=5) have no Sm: M must be 0.
                    // NOTE: the first source lives in the Sd field
                    // (Vd<<1|D), NOT Sn — op1[19:16] is opc2=4/5 here.
                    if opc2 == 5 && mbit != 0 {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    let exc = opb3 == 6;
                    let a = fpu_flush(cpu.regs.s[sd], fpscr0);
                    let b = if opc2 == 5 { 0 } else { fpu_flush(cpu.regs.s[sm], fpscr0) };
                    let mut fl = 0;
                    let nzcv = if f32_nan(a) || f32_nan(b) {
                        if f32_snan(a) || f32_snan(b) || exc {
                            fl |= FPSCR_IOC;
                        }
                        0x3
                    } else {
                        let af = f32::from_bits(a);
                        let bf = f32::from_bits(b);
                        ((af < bf) as u32) << 3 | ((af == bf) as u32) << 2 | (!(af < bf) as u32) << 1
                    };
                    cpu.regs.fpscr = (fpscr0 & !0xF000_0000) | (nzcv << 28);
                    cpu.regs.fpscr |= fl;
                }
                (8, 6) | (8, 2) => {
                    // VCVT.f32.s32/u32 (opb3: 6=signed, 2=unsigned — the
                    // sign lives in op2[7:6], M:Vm is the source). RNE via
                    // `as`; other RModes need explicit adjust.
                    let signed = opb3 == 6;
                    let iv = cpu.regs.s[sm];
                    let v: f64 = if signed { (iv as i32) as f64 } else { iv as f64 };
                    let (r, inexact) = fpu_round_f32(v, fpu_rmode(fpscr0));
                    cpu.regs.s[sd] = r;
                    if inexact {
                        cpu.regs.fpscr |= FPSCR_IXC;
                    }
                }
                (0xC, 6) | (0xD, 6) | (0xC, 2) | (0xD, 2) => {
                    // VCVT.s32/u32.f32 (opc2[0] = signed; opb3==6 already
                    // gates bit7=1,bit6=1,bit4=0 while M:Vm stay data).
                    // RMode rounding, saturate + IOC on invalid/overflow.
                    // opb3==2 is VCVTR (GAS EEFD/EEFC 7A67): forced
                    // nearest-ties-away (rmode 4), FPSCR RMode ignored —
                    // AE3 imlib_get_histogram faulted here.
                    let signed = opc2 == 0xD;
                    let x = f32::from_bits(fpu_flush(cpu.regs.s[sm], fpscr0)) as f64;
                    let rm = if opb3 == 6 { fpu_rmode(fpscr0) } else { 4 };
                    let (r, invalid) = fpu_round_int(x, signed, rm);
                    if invalid {
                        let sat = if x.is_nan() {
                            0
                        } else if x > 0.0 {
                            if signed { 0x7FFF_FFFF } else { 0xFFFF_FFFF }
                        } else if signed {
                            0x8000_0000
                        } else {
                            0
                        };
                        cpu.regs.s[sd] = sat;
                        cpu.regs.fpscr |= FPSCR_IOC;
                    } else {
                        cpu.regs.s[sd] = r;
                        // Inexact-but-valid rounding. Signed compare must go
                        // via i32 (r=0x80000000 as f64 is +2^31, != x=-2^31).
                        let exact = if signed { (r as i32) as f64 == x } else { r as f64 == x };
                        if !exact {
                            cpu.regs.fpscr |= FPSCR_IXC;
                        }
                    }
                }
                (0xA, _) | (0xB, _) | (0xE, _) | (0xF, _) => {
                    // VCVT fixed<->float. frac N = 32-2*imm4-opbit (GAS:
                    // 0xC8->16, 0xEF->1, 0xC0->32, 0xE0->31, 0xCF->2).
                    // opc2[2]: 0 = to-float (A/B), 1 = to-fixed (E/F);
                    // opc2[0]: 0 = signed (A/E), 1 = unsigned (B/F).
                    let hi = (o2 >> 4) & 0xF;
                    if hi != 0xC && hi != 0xE {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    let imm4 = o2 & 0xF;
                    let n = 32 - 2 * imm4 as i32 - ((o2 >> 5) & 1) as i32;
                    if n < 1 || n > 32 {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    let signed = (opc2 & 1) == 0;
                    let to_fixed = (opc2 & 4) != 0;
                    // Fixed-point VCVT requires Sd == Sm (GAS rejects
                    // distinct regs), so the single operand lives in sd.
                    if !to_fixed {
                        let iv = cpu.regs.s[sd];
                        let base: f64 = if signed { (iv as i32) as f64 } else { iv as f64 };
                        let v = base / 2f64.powi(n);
                        let (r, inexact) = fpu_round_f32(v, fpu_rmode(fpscr0));
                        cpu.regs.s[sd] = r;
                        let mut fl = if inexact { FPSCR_IXC } else { 0 };
                        fl |= fpu_ou_flags(r);
                        cpu.regs.fpscr |= fl;
                    } else {
                        let x = f32::from_bits(fpu_flush(cpu.regs.s[sd], fpscr0)) as f64 * 2f64.powi(n);
                        let (r, invalid) = fpu_round_int(x, signed, fpu_rmode(fpscr0));
                        if invalid {
                            let sat = if x.is_nan() {
                                0
                            } else if x > 0.0 {
                                if signed { 0x7FFF_FFFF } else { 0xFFFF_FFFF }
                            } else if signed {
                                0x8000_0000
                            } else {
                                0
                            };
                            cpu.regs.s[sd] = sat;
                            cpu.regs.fpscr |= FPSCR_IOC;
                        } else {
                            cpu.regs.s[sd] = r;
                            let exact = if signed { (r as i32) as f64 == x } else { r as f64 == x };
                            if !exact {
                                cpu.regs.fpscr |= FPSCR_IXC;
                            }
                        }
                    }
                }
                (2, 2) | (2, 6) | (3, 2) | (3, 6) => {
                    // VCVT f16<->f32. opc2[0]: 0 = f16->f32, 1 = f32->f16;
                    // opb3: 2 = bottom half (op2[7]=0), 6 = top (op2[7]=1).
                    let from_half = opc2 == 2;
                    let top = opb3 == 6;
                    if from_half {
                        let sh = cpu.regs.s[sm];
                        let h = if top { (sh >> 16) as u16 } else { sh as u16 };
                        if (h & 0x7C00) == 0x7C00 && (h & 0x3FF) != 0 && (h & 0x200) == 0 {
                            cpu.regs.fpscr |= FPSCR_IOC; // f16 SNaN
                        }
                        let r = f16_to_f32_bits(h);
                        cpu.regs.s[sd] = fpu_dn(r, fpscr0);
                    } else {
                        let w = fpu_flush(cpu.regs.s[sm], fpscr0);
                        if f32_snan(w) {
                            cpu.regs.fpscr |= FPSCR_IOC;
                        }
                        let (h, fl) = f32_to_f16_bits(w, fpu_rmode(fpscr0));
                        // DN: a NaN narrow result becomes the default NaN
                        // (sign preserved).
                        let hn = if (h & 0x7C00) == 0x7C00 && (h & 0x3FF) != 0 && fpscr0 & (1 << 25) != 0 {
                            (h & 0x8000) | 0x7E00
                        } else {
                            h
                        };
                        let dst = cpu.regs.s[sd];
                        cpu.regs.s[sd] = if top {
                            (dst & 0xFFFF) | ((hn as u32) << 16)
                        } else {
                            (dst & 0xFFFF_0000) | hn as u32
                        };
                        cpu.regs.fpscr |= fl;
                    }
                }
                _ => return fault(cpu, sys, mem, pc, op1, op2, 4),
            }
            cpu.regs.control |= 4;
            adv(cpu, pc, 4);
            return true;
        }
        } // end EE prefix gate
        // ---- EC/ED: VLDM/VSTM/VPUSH/VPOP (multi) vs VLDR/VSTR (single) ----
        // Selected by P/U/W, not by prefix: IA (P=0,U=1) multiples happen
        // to assemble under EC, DB (P=1,U=0, needs W=1) under ED, and the
        // offset single (P=1,U=1,W=0) under ED. GAS-probed: DB without W
        // and VLDR/VSTR writeback forms do not exist.
        if (o1 & 0xFF00) == 0xEC00 || (o1 & 0xFF00) == 0xED00 {
            // VMOV Rt,Rt2,Dm / Dm,Rt,Rt2 (EC-only, op1[20] selects direction;
            // Dm = M:Vm <= 15). Must precede the P/U/W logic (P=0,U=0 here).
            if (o1 & 0xFFF0) == 0xEC50 || (o1 & 0xFFF0) == 0xEC40 {
                if (o2 & 0xD0) != 0x10 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let dm = (mbit << 4) | (o2 & 0xF) as usize;
                let rt2 = (o1 & 0xF) as usize;
                if (dm > 15 && !cpu.fp_dp) || vd4 == 13 || vd4 == 15 || rt2 == 13 || rt2 == 15 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                if (o1 & 0xFFF0) == 0xEC50 {
                    let v = cpu.regs.d_read(dm);
                    cpu.regs.r[vd4] = v as u32;
                    cpu.regs.r[rt2] = (v >> 32) as u32;
                } else {
                    let v = rr(cpu, vd4, pc) as u64 | (rr(cpu, rt2, pc) as u64) << 32;
                    cpu.regs.d_write(dm, v);
                }
                cpu.regs.control |= 4;
                adv(cpu, pc, 4);
                return true;
            }
            let p = (o1 >> 8) & 1;
            let u = (o1 >> 7) & 1;
            let w = (o1 >> 5) & 1;
            let l = (o1 >> 4) & 1;
            let rn = (o1 & 0xF) as usize;
            let single = (o2 >> 8) & 1 == 0;
            let imm8 = (o2 & 0xFF) as usize;
            if p == 1 && w == 0 {
                // VLDR / VSTR (offset-only, either sign). Rn=15: literal
                // (pc+4)&!3. (Negative-offset single form P=1,U=0,W=0 is
                // valid — iNav F405 firmware faults at its first
                // `vstr s13,[r3,#-12]` without this.)
                let off = ((o2 & 0xFF) * 4) as u32;
                let base = rr(cpu, rn, pc);
                let addr = if u == 1 { base.wrapping_add(off) } else { base.wrapping_sub(off) };
                if single {
                    if l == 1 {
                        cpu.regs.s[sd] = mem.read32(addr);
                    } else {
                        mem.write32(addr, cpu.regs.s[sd]);
                    }
                } else {
                    let d = (dbit << 4) | vd4;
                    if d > 15 && !cpu.fp_dp {
                        return fault(cpu, sys, mem, pc, op1, op2, 4);
                    }
                    if l == 1 {
                        let lo = mem.read32(addr) as u64;
                        let hi = mem.read32(addr.wrapping_add(4)) as u64;
                        cpu.regs.d_write(d, lo | hi << 32);
                    } else {
                        let v = cpu.regs.d_read(d);
                        mem.write32(addr, v as u32);
                        mem.write32(addr.wrapping_add(4), (v >> 32) as u32);
                    }
                }
                cpu.regs.control |= 4;
                adv(cpu, pc, 4);
                return true;
            }
            if !((p == 0 && u == 1) || (p == 1 && u == 0 && w == 1)) {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            if rn == 15 {
                return fault(cpu, sys, mem, pc, op1, op2, 4);
            }
            // Work in S slots: D-reg d == S(2d)/S(2d+1) for d<=15; with
            // fp_dp the D-file extends to d32 and listed D16-D31 ride
            // `d_read`/`d_write` (identical values for d<=15).
            let (s0slot, nslots) = if single {
                if imm8 == 0 || sd + imm8 > 32 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                (sd, imm8)
            } else {
                if imm8 == 0 || imm8 & 1 != 0 {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                let d = (dbit << 4) | vd4;
                let dlim = if cpu.fp_dp { 32 } else { 16 };
                if d + imm8 / 2 > dlim {
                    return fault(cpu, sys, mem, pc, op1, op2, 4);
                }
                (2 * d, imm8)
            };
            let base = rr(cpu, rn, pc);
            let addr = if p == 0 { base } else { base.wrapping_sub(4 * nslots as u32) };
            // Partial-bind abort per element (rsemu VLDM part-way law):
            // bound elements stand, faulting/later slots untouched, no
            // writeback. FPCA is still set (ExecuteFPCheck precedes the
            // access fault in the pseudocode).
            let fseq = crate::system::fault_seq();
            if single {
                for i in 0..nslots {
                    let a = addr.wrapping_add(4 * i as u32);
                    if l == 1 {
                        let v = mem.read32(a);
                        if fault_since(fseq) {
                            cpu.regs.control |= 4;
                            return true;
                        }
                        cpu.regs.s[s0slot + i] = v;
                    } else {
                        mem.write32(a, cpu.regs.s[s0slot + i]);
                        if fault_since(fseq) {
                            cpu.regs.control |= 4;
                            return true;
                        }
                    }
                }
            } else {
                let d0 = (dbit << 4) | vd4;
                for i in 0..(nslots / 2) {
                    let a = addr.wrapping_add(8 * i as u32);
                    if l == 1 {
                        let lo = mem.read32(a) as u64;
                        if fault_since(fseq) {
                            cpu.regs.control |= 4;
                            return true;
                        }
                        let hi = mem.read32(a.wrapping_add(4)) as u64;
                        if fault_since(fseq) {
                            cpu.regs.control |= 4;
                            return true;
                        }
                        cpu.regs.d_write(d0 + i, lo | hi << 32);
                    } else {
                        let v = cpu.regs.d_read(d0 + i);
                        mem.write32(a, v as u32);
                        if fault_since(fseq) {
                            cpu.regs.control |= 4;
                            return true;
                        }
                        mem.write32(a.wrapping_add(4), (v >> 32) as u32);
                        if fault_since(fseq) {
                            cpu.regs.control |= 4;
                            return true;
                        }
                    }
                }
            }
            if w == 1 {
                cpu.regs.r[rn] = if p == 0 {
                    base.wrapping_add(4 * nslots as u32)
                } else {
                    addr
                };
            }
            cpu.regs.control |= 4;
            adv(cpu, pc, 4);
            return true;
        }
        // (c) EE data-processing (B-group misc + 3-reg arith) lands here.
        return fault(cpu, sys, mem, pc, op1, op2, 4);
    } else {
        fault(cpu, sys, mem, pc, op1, op2, 4)
    }
}

#[inline]
fn rm_of(o2: u32) -> u32 {
    o2 & 0xF
}



