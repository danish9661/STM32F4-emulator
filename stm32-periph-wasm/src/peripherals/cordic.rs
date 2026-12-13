use crate::system::System;
use super::Peripheral;

/// STM32G474 CORDIC accelerator (@0x40020C00): CSR@0 / WDATA@4 / RDATA@8.
///
/// Scaling contract (documented model): WDATA/RDATA words are Q1.31
/// fixed point (signed word / 2^31). CSR.SCALE shifts the engineering
/// argument: effective_arg = q31 * 2^SCALE; the engine result is
/// shifted back: result_q31 = func(effective) * 2^-SCALE. PRECISION is
/// stored but does not gate accuracy — silicon iterates PRECISION
/// CORDIC rotations (converging to ~2^-PRECISION), this model evaluates
/// the f64 libm equivalent directly, so results are at least as
/// accurate as silicon at every PRECISION setting. That is the honest
/// precision note: numeric pins use epsilon asserts against libm
/// values, never bit-exact CORDIC-iteration expectations.
pub struct Cordic {
    csr: u32,
    args: [f64; 2],
    nargs_seen: usize,
    results: Vec<f64>,
}

impl Default for Cordic {
    fn default() -> Self {
        Self { csr: 0, args: [0.0, 0.0], nargs_seen: 0, results: Vec::new() }
    }
}

fn q31_to_eng(word: u32, scale: u32) -> f64 {
    (word as i32 as f64 / 2147483648.0) * (1u32 << scale) as f64
}

fn eng_to_q31(v: f64, scale: u32) -> u32 {
    let q = v * (1.0 / (1u32 << scale) as f64) * 2147483648.0;
    q.clamp(-2147483648.0, 2147483647.0) as i32 as u32
}

impl Cordic {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "CORDIC" { Some(Box::new(Self::default())) } else { None }
    }

    fn func(&self) -> u32 { self.csr & 0xF }
    fn scale(&self) -> u32 { (self.csr >> 8) & 0x7 }
    fn nargs(&self) -> usize { if self.csr & (1 << 20) != 0 { 2 } else { 1 } }

    fn compute(&mut self) {
        let (a, b) = (self.args[0], self.args[1]);
        let r = match self.func() {
            0 => a.cos(),
            1 => a.sin(),
            2 | 3 => b.atan2(a), // phase/atan2(y=a, x=b): first arg is Y
            4 => a.sinh(),
            5 => a.cosh(),
            6 => a.tanh(),
            7 => a.atanh(),
            8 => a.ln(),
            9 => a.sqrt(),
            10 => a.exp(),
            _ => 0.0,
        };
        self.results.push(r);
        self.nargs_seen = 0;
    }
}

impl Peripheral for Cordic {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => {
                let mut v = self.csr & !(1 << 31);
                if !self.results.is_empty() { v |= 1 << 31; } // RRDY
                v
            }
            0x08 => {
                // RDATA: pop the oldest result as a Q1.31 word.
                if self.results.is_empty() {
                    0
                } else {
                    let r = self.results.remove(0);
                    eng_to_q31(r, self.scale())
                }
            }
            _ => 0,
        }
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                self.csr = value & !(1 << 31);
                self.nargs_seen = 0;
            }
            0x04 => {
                let eng = q31_to_eng(value, self.scale());
                if self.nargs_seen < 2 {
                    self.args[self.nargs_seen] = eng;
                }
                self.nargs_seen += 1;
                if self.nargs_seen >= self.nargs() {
                    self.compute();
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

    fn q31(v: f64) -> u32 { (v * 2147483648.0) as i32 as u32 }
    fn from_q31(w: u32) -> f64 { w as i32 as f64 / 2147483648.0 }

    // sin/cos at SCALE=0 against libm values (epsilon, not bit-exact).
    #[test]
    fn sin_cos_match_libm() {
        let sys = test_dummy_system();
        let mut boxed = Cordic::new("CORDIC").unwrap();
        let c = boxed.as_any_mut().downcast_mut::<Cordic>().unwrap();
        c.write(&sys, 0x00, 1); // FUNC=sin
        c.write(&sys, 0x04, q31(0.5));
        assert_ne!(c.read(&sys, 0x00) & (1 << 31), 0, "RRDY after arg");
        let got = from_q31(c.read(&sys, 0x08));
        assert!((got - 0.5f64.sin()).abs() < 1e-6, "sin(0.5)={got} vs {}", 0.5f64.sin());
        c.write(&sys, 0x00, 0); // FUNC=cos
        c.write(&sys, 0x04, q31(0.5));
        let got = from_q31(c.read(&sys, 0x08));
        assert!((got - 0.5f64.cos()).abs() < 1e-6, "cos(0.5)={got}");
    }

    // atan2 takes two args (NARGS=1): atan2(y=1scaled, x=1scaled)=pi/4-ish
    // via equal q31 args; FUNC select + SCALE shift behavior pinned.
    #[test]
    fn atan2_two_args_and_scale() {
        let sys = test_dummy_system();
        let mut boxed = Cordic::new("CORDIC").unwrap();
        let c = boxed.as_any_mut().downcast_mut::<Cordic>().unwrap();
        // FUNC=3 (atan2), NARGS=1 (bit20), SCALE=1 (bit8): effective args
        // double; equal args still give pi/4, result shifted back by 2.
        c.write(&sys, 0x00, 3 | (1 << 20) | (1 << 8));
        c.write(&sys, 0x04, q31(0.25)); // y_eff = 0.5
        assert_eq!(c.read(&sys, 0x00) & (1 << 31), 0, "not ready after 1 of 2 args");
        c.write(&sys, 0x04, q31(0.25)); // x_eff = 0.5
        assert_ne!(c.read(&sys, 0x00) & (1 << 31), 0, "ready after 2nd arg");
        let got = from_q31(c.read(&sys, 0x08)) * 2.0; // undo result scale
        assert!((got - std::f64::consts::FRAC_PI_4).abs() < 1e-6, "atan2(0.5,0.5)={got}");
        // sqrt(0.25)=0.5 at SCALE=0.
        c.write(&sys, 0x00, 9);
        c.write(&sys, 0x04, q31(0.25));
        let got = from_q31(c.read(&sys, 0x08));
        assert!((got - 0.5).abs() < 1e-6, "sqrt(0.25)={got}");
        // CSR function-select readback.
        assert_eq!(c.read(&sys, 0x00) & 0xF, 9, "FUNC reads back");
    }

    #[test]
    fn exp_ln_roundtrip() {
        let sys = test_dummy_system();
        let mut boxed = Cordic::new("CORDIC").unwrap();
        let c = boxed.as_any_mut().downcast_mut::<Cordic>().unwrap();
        c.write(&sys, 0x00, 10); // exp(-0.5): exp(0.5)=1.65 overflows Q31 range by design
        c.write(&sys, 0x04, q31(-0.5));
        let got = from_q31(c.read(&sys, 0x08));
        assert!((got - (-0.5f64).exp()).abs() < 1e-6, "exp(-0.5)={got}");
        c.write(&sys, 0x00, 8); // ln(0.5)
        c.write(&sys, 0x04, q31(0.5));
        let got = from_q31(c.read(&sys, 0x08));
        assert!((got - 0.5f64.ln()).abs() < 1e-6, "ln(0.5)={got}");
    }
}
