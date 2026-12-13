use crate::system::System;
use super::Peripheral;

/// STM32G474 FMAC filter accelerator (@0x40021400): X1BUFCFG@0 /
/// X2BUFCFG@4 / YBUFCFG@8 / PARAM@0xC / CR@0x10 / SR@0x14 / WDATA@0x18 /
/// RDATA@0x1C.
///
/// Documented simplified sequencing (the full silicon flow interleaves
/// buffer watermarks with DMA-paced WDATA writes; the observable
/// contract firmware depends on is: preload coefficients to X1, preload
/// samples to X2, set PARAM.START, read results from Y):
/// - WDATA writes route by count against PARAM: the first P words go
///   to X1 (coefficients), the next Q words to X2 (samples).
/// - PARAM.FUNC == 0 (FIR): START runs the full linear convolution
///   y = x1 * x2 (zero-padded, saturating to i16) into the Y queue.
/// - Other FUNC values (IIR etc.): configuration stores only — the
///   convolution is NOT executed (documented store-only path; FIR is
///   the common path and the one pinned here).
/// - CR.RESET (bit16) clears all buffers. SR.YEMPTY (bit0) = Y drained,
///   SR.X1FULL (bit1) = X1 reached P words.
pub struct Fmac {
    x1cfg: u32,
    x2cfg: u32,
    ycfg: u32,
    param: u32,
    cr: u32,
    x1: Vec<i32>,
    x2: Vec<i32>,
    y: Vec<i16>,
}

impl Default for Fmac {
    fn default() -> Self {
        Self { x1cfg: 0, x2cfg: 0, ycfg: 0, param: 0, cr: 0, x1: Vec::new(), x2: Vec::new(), y: Vec::new() }
    }
}

impl Fmac {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "FMAC" { Some(Box::new(Self::default())) } else { None }
    }

    fn p(&self) -> usize { (self.param & 0xFF) as usize }
    fn q(&self) -> usize { ((self.param >> 8) & 0xFF) as usize }
    fn func(&self) -> u32 { (self.param >> 24) & 0x7F }

    fn run_fir(&mut self) {
        let (x1, x2) = (self.x1.clone(), self.x2.clone());
        if x1.is_empty() || x2.is_empty() { return; }
        let mut out = vec![0i32; x1.len() + x2.len() - 1];
        for (i, &a) in x1.iter().enumerate() {
            for (j, &b) in x2.iter().enumerate() {
                out[i + j] += a * b;
            }
        }
        self.y = out.iter().map(|&v| v.clamp(-32768, 32767) as i16).collect();
    }

    fn sr(&self) -> u32 {
        let mut v = 0u32;
        if self.y.is_empty() { v |= 1; }
        if self.x1.len() >= self.p() && self.p() > 0 { v |= 1 << 1; }
        v
    }
}

impl Peripheral for Fmac {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.x1cfg,
            0x04 => self.x2cfg,
            0x08 => self.ycfg,
            0x0C => self.param,
            0x10 => self.cr,
            0x14 => self.sr(),
            0x1C => {
                if self.y.is_empty() { 0 } else { (self.y.remove(0) as u32) & 0xFFFF }
            }
            _ => 0,
        }
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => { self.x1cfg = value; }
            0x04 => { self.x2cfg = value; }
            0x08 => { self.ycfg = value; }
            0x0C => {
                self.param = value;
                if value & (1 << 31) != 0 && self.func() == 0 {
                    self.run_fir();
                }
            }
            0x10 => {
                self.cr = value;
                if value & (1 << 16) != 0 {
                    self.x1.clear();
                    self.x2.clear();
                    self.y.clear();
                }
            }
            0x18 => {
                let v = ((value & 0xFFFF) as i16) as i32;
                if self.x1.len() < self.p() {
                    self.x1.push(v);
                } else if self.x2.len() < self.q() {
                    self.x2.push(v);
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

    fn w16(c: &mut Fmac, sys: &System, off: u32, v: u32) { c.write(sys, off, v); }
    fn r16(c: &mut Fmac, sys: &System, off: u32) -> u32 { c.read(sys, off) }

    // FIR: coeffs [1,1] (P=2) x samples [1,2,3] (Q=3) -> [1,3,5,3].
    #[test]
    fn fir_convolution_exact() {
        let sys = test_dummy_system();
        let mut boxed = Fmac::new("FMAC").unwrap();
        let f = boxed.as_any_mut().downcast_mut::<Fmac>().unwrap();
        assert_ne!(r16(f, &sys, 0x14) & 1, 0, "YEMPTY at reset");
        w16(f, &sys, 0x0C, 2 | (3 << 8)); // P=2 Q=3 FUNC=0
        for v in [1u32, 1, 1, 2, 3] { w16(f, &sys, 0x18, v); }
        assert_ne!(r16(f, &sys, 0x14) & (1 << 1), 0, "X1FULL after P words");
        w16(f, &sys, 0x0C, (1 << 31) | 2 | (3 << 8)); // START
        assert_eq!(r16(f, &sys, 0x14) & 1, 0, "Y nonempty after START");
        let mut got = Vec::new();
        for _ in 0..4 { got.push((r16(f, &sys, 0x1C) as i16) as i32); }
        assert_eq!(got, vec![1, 3, 5, 3], "FIR convolution");
        assert_ne!(r16(f, &sys, 0x14) & 1, 0, "YEMPTY after drain");
    }

    #[test]
    fn config_stores_and_reset() {
        let sys = test_dummy_system();
        let mut boxed = Fmac::new("FMAC").unwrap();
        let f = boxed.as_any_mut().downcast_mut::<Fmac>().unwrap();
        w16(f, &sys, 0x00, 0x0102_0304);
        w16(f, &sys, 0x04, 0x11);
        w16(f, &sys, 0x08, 0x22);
        assert_eq!(r16(f, &sys, 0x00), 0x0102_0304, "X1BUFCFG stores");
        assert_eq!(r16(f, &sys, 0x04), 0x11, "X2BUFCFG stores");
        assert_eq!(r16(f, &sys, 0x08), 0x22, "YBUFCFG stores");
        // Non-FIR FUNC: START stores only, no Y produced (documented).
        w16(f, &sys, 0x0C, 2 | (3 << 8));
        for v in [1u32, 1, 1, 2, 3] { w16(f, &sys, 0x18, v); }
        w16(f, &sys, 0x0C, (1 << 31) | (1 << 24) | 2 | (3 << 8)); // FUNC=1 IIR
        assert_ne!(r16(f, &sys, 0x14) & 1, 0, "IIR START produces no Y (store-only)");
        w16(f, &sys, 0x10, 1 << 16); // CR.RESET
        assert_eq!(r16(f, &sys, 0x14) & (1 << 1), 0, "RESET clears X1");
    }
}
