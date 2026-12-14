use crate::system::System;
use super::Peripheral;
use std::collections::VecDeque;

// STM32 DFSDM1 (L476 @0x40016000): 8 sigma-delta channels + 4 sinc
// filters. Register file follows the L476 SVD exactly (channels at
// a 0x20 stride, filters at 0x100 + f*0x80); the datapath is a real
// sinc1..4 decimator driven by the harness bit feed
// `dfsmd_feed_bits` (the spdifrx_feed_bits pattern — the modulator
// bitstream is host-supplied, there is no pin to sample):
// bits map to +/-1, integrators run at the bit rate, combs at the
// decimated rate (FOSR+1 bits per output), normalized so a constant
// all-ones stream settles at +8388607 (JDATA[31:8], signed 24-bit)
// and all-zeros at -8388607, plus the channel OFFSET (CFGR2[31:8]).
// Injected conversions run from JSWSTART over the JCHGR channel
// mask (JSCAN walks the set bits; otherwise the lowest set bit is
// the conversion channel, reported in JDATACH); regular conversions
// run from RSWSTART on the CR1 RCH channel, continuously under
// RCONT. Analog watchdog (AWDCH/AWFSEL-selected group) latches
// AWDF + the per-channel AWSR bits outside [AWLTR, AWHTR].
// Documented simplifications: SITP input modes (Manchester/SPI) are
// stored but the feed is already serialized bits; the FAST sinc
// variant uses the FORD stage count and FOSR length like the sinc
// filters (silicon fast-sinc conversions use IOSR); IOSR stored
// only; CKABF resets to 0xFF and SCDF to 0x00 per the SVD ISR reset
// value 0x00FF0000 (no clock port is modeled) and clear via ICR.
// Decimator state runs continuously while DFEN is set (reset at
// DFEN rise), so JDATAR reaches the normalized steady state after
// ~FORD decimation lengths of a constant stream — the settling
// window the pins assert against.
pub struct Dfsdm {
    name: String,
    ch: [Channel; 8],
    flt: [Filter; 4],
    /// Per-filter IRQ vectors (default L476 DFSDM1 [61,62,63,42];
    /// from_svd overrides from the SVD's own interrupt entries —
    /// F767 DFSDM1_FLT = 99..102, F413 DFSDM2_FILTER1..4 = 98..101).
    flt_irq: [i32; 4],
}

#[derive(Default, Clone, Copy)]
struct Channel {
    cfgr1: u32,
    cfgr2: u32,
    awscdr: u32,
    wdatr: u32,
    datinr: u32,
    dlyr: u32,
}

/// Sinc decimator state: 4 integrators (bit rate) + comb delay line
/// (decimated rate). `comb[0]` holds the previous integrator-1 tap,
/// `comb[1..]` the previous comb stage outputs.
#[derive(Default, Clone, Copy)]
struct SincDec {
    integ: [i64; 4],
    comb: [i64; 4],
}

impl SincDec {
    fn reset(&mut self) {
        self.integ = [0; 4];
        self.comb = [0; 4];
    }
    fn step(&mut self, x: i64) {
        self.integ[0] += x;
        self.integ[1] += self.integ[0];
        self.integ[2] += self.integ[1];
        self.integ[3] += self.integ[2];
    }
    /// One decimated comb cascade over the current integrator taps:
    /// stage 1 differences the last integrator, later stages
    /// difference the previous comb output (the sinc cascade).
    fn decimate(&mut self, stages: usize) -> i64 {
        let mut v = self.integ[stages - 1];
        for s in 0..stages {
            let prev = self.comb[s];
            self.comb[s] = v;
            v -= prev;
        }
        v
    }
}

#[derive(Clone)]
struct Filter {
    cr1: u32,
    cr2: u32,
    flags: u32, // JEOCF0 REOCF1 JOVRF2 ROVRF3
    ckabf: u8,
    scdf: u8,
    jchgr: u32,
    fcr: u32,
    jdata: i32,
    jdata_ch: u8,
    rdata: i32,
    rdata_ch: u8,
    rpend: bool,
    awhtr: u32,
    awltr: u32,
    awsr_h: u8,
    awsr_l: u8,
    exmax: i32,
    exmin: i32,
    exmax_ch: u32,
    exmin_ch: u32,
    cnvcnt: u32,
    inj: SincDec,
    inj_bits: u32,
    inj_queue: VecDeque<u8>,
    reg: SincDec,
    reg_bits: u32,
    reg_active: bool,
    reg_ch: u8,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            cr1: 0, cr2: 0, flags: 0, ckabf: 0xFF, scdf: 0,
            jchgr: 1, fcr: 0,
            jdata: 0, jdata_ch: 0, rdata: 0, rdata_ch: 0, rpend: false,
            awhtr: 0, awltr: 0, awsr_h: 0, awsr_l: 0,
            exmax: -8388608, exmin: 8388607, exmax_ch: 0, exmin_ch: 0,
            cnvcnt: 0,
            inj: SincDec::default(), inj_bits: 0, inj_queue: VecDeque::new(),
            reg: SincDec::default(), reg_bits: 0, reg_active: false, reg_ch: 0,
        }
    }
}

const FLT_IRQ: [i32; 4] = [61, 62, 63, 42]; // L476 SVD DFSDM1_FLT0..3

fn sign24(v: u32) -> i32 {
    ((v & 0xFF_FFFF) << 8) as i32 >> 8
}

impl Dfsdm {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // "DFSDM" = ST-tool generic spelling (STM32L432 DFSDM1 and
        // STM32F767's block @0x40017400); "DFSDM2" = STM32F413's second
        // instance (4 filters, same register map).
        if name == "DFSDM1" || name == "DFSDM" || name == "DFSDM2" {
            Some(Box::new(Self {
                name: name.to_string(),
                ch: [Channel::default(); 8],
                flt: [Filter::default(), Filter::default(), Filter::default(), Filter::default()],
                flt_irq: FLT_IRQ,
            }))
        } else {
            None
        }
    }

    /// SVD-vector override (mod.rs from_svd, LPTIM pattern).
    pub fn set_flt_irq(&mut self, irq: [i32; 4]) {
        self.flt_irq = irq;
    }

    /// Current per-filter vectors (census-pin probe).
    pub fn flt_irq(&self) -> [i32; 4] {
        self.flt_irq
    }

    fn stages(f: &Filter) -> usize {
        match (f.fcr >> 29) & 0x7 {
            0 => 1,
            1 => 2,
            2 => 3,
            3 => 4,
            _ => 3,
        }
    }

    fn ratio(f: &Filter) -> u32 {
        ((f.fcr >> 16) & 0x3FF) + 1
    }

    fn normalize(&self, raw: i64, f: &Filter, ch: u8) -> i32 {
        let denom = (Self::ratio(f) as i128).pow(Self::stages(f) as u32);
        let v = (raw as i128 * 8388607) / denom;
        let off = sign24(self.ch[ch as usize].cfgr2 >> 8) as i128;
        (v + off).clamp(-8388608, 8388607) as i32
    }

    fn awd_check(&mut self, f: usize, ch: u8, out: i32, injected: bool) {
        let flt = &mut self.flt[f];
        // AWFSEL (CR1 bit30): 0 watches injected, 1 watches regular.
        let awfsel = flt.cr1 & (1 << 30) != 0;
        if awfsel != injected && ch == ((flt.cr2 >> 16) & 0xFF) as u8 {
            let ht = sign24(flt.awhtr >> 8);
            let lt = sign24(flt.awltr >> 8);
            if out > ht {
                flt.awsr_h |= 1 << ch;
            } else if out < lt {
                flt.awsr_l |= 1 << ch;
            }
        }
    }

    fn evaluate_irq(&self, sys: &System, f: usize) {
        let flt = &self.flt[f];
        let awdf = flt.awsr_h | flt.awsr_l != 0;
        let live = flt.flags
            | if awdf { 1 << 4 } else { 0 };
        let en = flt.cr2 & 0x1F; // JEOCIE REOCIE JOVRIE ROVRIE AWDIE
        if live & en != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(self.flt_irq[f]);
        }
    }

    fn injected_complete(&mut self, sys: &System, f: usize, ch: u8) {
        let stages = Self::stages(&self.flt[f]);
        let raw = self.flt[f].inj.decimate(stages);
        let out = self.normalize(raw, &self.flt[f], ch);
        let flt = &mut self.flt[f];
        if flt.flags & 1 != 0 {
            flt.flags |= 1 << 2; // JOVRF: previous JDATAR unread
        }
        flt.flags |= 1; // JEOCF
        flt.jdata = out;
        flt.jdata_ch = ch;
        flt.cnvcnt = flt.cnvcnt.wrapping_add(1);
        let exch = ((flt.cr2 >> 8) & 0xFF) as u8;
        if exch == ch {
            if out > flt.exmax { flt.exmax = out; flt.exmax_ch = ch as u32; }
            if out < flt.exmin { flt.exmin = out; flt.exmin_ch = ch as u32; }
        }
        self.awd_check(f, ch, out, true);
        self.evaluate_irq(sys, f);
        // Next scan channel: decimator state persists (continuous
        // modulator); only the bit counter rearms.
        self.flt[f].inj_bits = 0;
    }

    fn regular_complete(&mut self, sys: &System, f: usize, ch: u8) {
        let stages = Self::stages(&self.flt[f]);
        let raw = self.flt[f].reg.decimate(stages);
        let out = self.normalize(raw, &self.flt[f], ch);
        let flt = &mut self.flt[f];
        if flt.flags & (1 << 1) != 0 {
            flt.flags |= 1 << 3; // ROVRF
        }
        flt.flags |= 1 << 1; // REOCF
        flt.rdata = out;
        flt.rdata_ch = ch;
        flt.rpend = true;
        flt.reg_bits = 0;
        if flt.cr1 & (1 << 18) == 0 {
            flt.reg_active = false; // single-shot without RCONT
        }
        self.awd_check(f, ch, out, false);
        self.evaluate_irq(sys, f);
    }

    /// Harness bit feed (see `dfsmd_feed_bits`): bits arrive LSB
    /// first on one channel; each filter consumes them on its
    /// injected-current or regular channel only.
    pub fn feed_bits(&mut self, sys: &System, channel: u8, bits: u64, n: u32) {
        if channel as usize >= 8 || self.ch[channel as usize].cfgr1 & (1 << 7) == 0 {
            return; // disabled channel clocks nothing
        }
        for i in 0..n.min(64) {
            let x: i64 = if (bits >> i) & 1 == 1 { 1 } else { -1 };
            for f in 0..4 {
                let flt = &mut self.flt[f];
                if flt.cr1 & 1 == 0 {
                    continue; // DFEN off
                }
                let inj_ch = flt.inj_queue.front().copied();
                if inj_ch == Some(channel) {
                    flt.inj.step(x);
                    flt.inj_bits += 1;
                    if flt.inj_bits >= Self::ratio(flt) {
                        flt.inj_queue.pop_front();
                        self.injected_complete(sys, f, channel);
                    }
                    continue;
                }
                if flt.reg_active && flt.reg_ch == channel {
                    flt.reg.step(x);
                    flt.reg_bits += 1;
                    if flt.reg_bits >= Self::ratio(flt) {
                        self.regular_complete(sys, f, channel);
                    }
                }
            }
        }
    }

    fn isr(&self, f: usize) -> u32 {
        let flt = &self.flt[f];
        let mut v = flt.flags
            | if flt.awsr_h | flt.awsr_l != 0 { 1 << 4 } else { 0 }
            | if !flt.inj_queue.is_empty() { 1 << 13 } else { 0 }
            | if flt.reg_active { 1 << 14 } else { 0 }
            | ((flt.ckabf as u32) << 16)
            | ((flt.scdf as u32) << 24);
        v
    }
}

/// Harness modulator feed by channel (mirrors `spdifrx_feed_bits`):
/// delivers up to 64 serialized bits (LSB first) for one channel to
/// every DFSDM1 instance. No-op when no slot exists.
pub fn dfsdm_feed_bits(sys: &System, channel: u32, bits: u64, n: u32) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(d) = b.as_any_mut().downcast_mut::<Dfsdm>() {
            d.feed_bits(sys, channel as u8, bits, n);
            return;
        }
    }
}

impl Peripheral for Dfsdm {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        if offset < 0x100 {
            let c = &self.ch[(offset >> 5) as usize];
            return match offset & 0x1F {
                0x00 => c.cfgr1,
                0x04 => c.cfgr2,
                0x08 => c.awscdr,
                0x0C => c.wdatr,
                0x10 => c.datinr,
                0x14 => c.dlyr,
                _ => 0,
            };
        }
        let f = ((offset - 0x100) >> 7) as usize;
        if f >= 4 {
            return 0;
        }
        let flt = &mut self.flt[f];
        let v = match offset & 0x7F {
            0x00 => {
                // JSWSTART/RSWSTART read back their live activity
                // (hardware-cleared strobes on silicon).
                (flt.cr1 & !((1 << 1) | (1 << 17)))
                    | if !flt.inj_queue.is_empty() { 1 << 1 } else { 0 }
                    | if flt.reg_active { 1 << 17 } else { 0 }
            }
            0x04 => flt.cr2,
            0x08 => self.isr(f),
            0x10 => flt.jchgr,
            0x14 => flt.fcr,
            0x18 => {
                flt.flags &= !1; // JEOCF clears on JDATAR read
                ((flt.jdata as u32 & 0xFF_FFFF) << 8) | flt.jdata_ch as u32
            }
            0x1C => {
                let was_pend = flt.rpend;
                flt.flags &= !(1 << 1); // REOCF
                flt.rpend = false;
                ((flt.rdata as u32 & 0xFF_FFFF) << 8)
                    | if was_pend { 1 << 4 } else { 0 }
                    | flt.rdata_ch as u32
            }
            0x20 => flt.awhtr,
            0x24 => flt.awltr,
            0x28 => ((flt.awsr_h as u32) << 8) | flt.awsr_l as u32,
            0x30 => ((flt.exmax as u32 & 0xFF_FFFF) << 8) | flt.exmax_ch,
            0x34 => ((flt.exmin as u32 & 0xFF_FFFF) << 8) | flt.exmin_ch,
            0x38 => flt.cnvcnt << 4,
            _ => 0,
        };
        self.evaluate_irq(sys, f);
        v
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if offset < 0x100 {
            let c = &mut self.ch[(offset >> 5) as usize];
            match offset & 0x1F {
                0x00 => c.cfgr1 = value,
                0x04 => c.cfgr2 = value,
                0x08 => c.awscdr = value,
                0x0C => c.wdatr = value,
                0x10 => c.datinr = value,
                0x14 => c.dlyr = value,
                _ => {}
            }
            return;
        }
        let f = ((offset - 0x100) >> 7) as usize;
        if f >= 4 {
            return;
        }
        match offset & 0x7F {
            0x00 => {
                let flt = &mut self.flt[f];
                let was_en = flt.cr1 & 1 != 0;
                let was_jsw = flt.cr1 & (1 << 1) != 0;
                let was_rsw = flt.cr1 & (1 << 17) != 0;
                flt.cr1 = value;
                if !was_en && value & 1 != 0 {
                    // DFEN rise: decimator state resets (the
                    // documented settling epoch); conversions then
                    // run from the continuous modulator state.
                    flt.inj.reset();
                    flt.inj_bits = 0;
                    flt.inj_queue.clear();
                    flt.reg.reset();
                    flt.reg_bits = 0;
                }
                if value & 1 == 0 {
                    flt.inj_queue.clear();
                    flt.reg_active = false;
                } else {
                    if value & (1 << 1) != 0 && !was_jsw {
                        // JSWSTART: build the injected queue. The
                        // decimator state persists across conversions
                        // (continuous modulator); reset is at DFEN rise.
                        flt.inj_queue.clear();
                        flt.inj_bits = 0;
                        let mask = flt.jchgr & 0xFF;
                        if value & (1 << 4) != 0 {
                            // JSCAN: every set channel, in order.
                            for ch in 0..8u8 {
                                if mask & (1 << ch) != 0 {
                                    flt.inj_queue.push_back(ch);
                                }
                            }
                        } else {
                            let ch = (0..8u8).find(|&c| mask & (1 << c) != 0).unwrap_or(0);
                            flt.inj_queue.push_back(ch);
                        }
                    }
                    if value & (1 << 17) != 0 && !was_rsw {
                        flt.reg.reset();
                        flt.reg_bits = 0;
                        flt.reg_active = true;
                        flt.reg_ch = ((value >> 24) & 0x7) as u8;
                    }
                }
            }
            0x04 => self.flt[f].cr2 = value,
            0x0C => {
                // ICR: CLRROVRF3 CLRJOVRF2 CLRCKABF[23:16] CLRSCDF[31:24]
                let flt = &mut self.flt[f];
                if value & (1 << 3) != 0 { flt.flags &= !(1 << 3); }
                if value & (1 << 2) != 0 { flt.flags &= !(1 << 2); }
                flt.ckabf &= !((value >> 16) & 0xFF) as u8;
                flt.scdf &= !((value >> 24) & 0xFF) as u8;
            }
            0x10 => self.flt[f].jchgr = value & 0xFF,
            0x14 => self.flt[f].fcr = value,
            0x20 => self.flt[f].awhtr = value,
            0x24 => self.flt[f].awltr = value,
            0x2C => {
                // AWCFR: CLRAWHTF[15:8] CLRAWLTF[7:0]
                let flt = &mut self.flt[f];
                flt.awsr_h &= !((value >> 8) & 0xFF) as u8;
                flt.awsr_l &= !(value & 0xFF) as u8;
            }
            0x30 => self.flt[f].exmax_ch = value & 0x7,
            0x34 => self.flt[f].exmin_ch = value & 0x7,
            _ => {}
        }
        self.evaluate_irq(sys, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dfsdm_inst() -> Box<dyn Peripheral> {
        Dfsdm::new("DFSDM1").unwrap()
    }

    fn config_ones(d: &mut dyn Peripheral, sys: &System) {
        // CH0 enable (CHEN7) + DFSDMEN31; FLT0 sinc3 FOSR=15 (ratio 16).
        d.write(sys, 0x00, (1 << 31) | (1 << 7));
        d.write(sys, 0x114, (2 << 29) | (15 << 16)); // FCR: FORD=sinc3, FOSR=15
        d.write(sys, 0x110, 1); // JCHGR: channel 0
        d.write(sys, 0x100, 1 | (1 << 1)); // CR1: DFEN + JSWSTART
    }

    #[test]
    fn reset_registers_and_store() {
        let sys = crate::system::test_dummy_system();
        let mut d = dfsdm_inst();
        assert_eq!(d.read(&sys, 0x108), 0x00FF_0000, "FLT0 ISR reset (CKABF|SCDF bytes)");
        assert_eq!(d.read(&sys, 0x110), 1, "JCHGR reset = channel 0");
        assert_eq!(d.read(&sys, 0x130), 0x8000_0000, "EXMAX reset field");
        assert_eq!(d.read(&sys, 0x134), 0x7FFF_FF00, "EXMIN reset field");
        d.write(&sys, 0x104, 0x1F); // CR2 enables
        assert_eq!(d.read(&sys, 0x104), 0x1F);
        d.write(&sys, 0x010, 0xA5A5_5A5A); // CH0 DATINR @0x10
        assert_eq!(d.read(&sys, 0x010), 0xA5A5_5A5A, "CH0 DATINR store");
        // Variants r2: DFSDM (ST generic spelling, L432/F767) and DFSDM2
        // (F413 second instance) claim the same model; vectors are
        // SVD-driven per instance (mod.rs hook).
        assert!(Dfsdm::new("DFSDM").is_some(), "generic DFSDM claims");
        assert!(Dfsdm::new("DFSDM2").is_some(), "DFSDM2 claims");
        assert!(Dfsdm::new("DFSDM9").is_none(), "unknown DFSDM names do not claim");
    }

    // Constant all-ones / all-zeros bitstreams settle at the
    // signed-24 full-scale ends after ~FORD conversion lengths
    // (the documented settling window for the continuous modulator).
    #[test]
    fn constant_streams_settle_full_scale() {
        let sys = crate::system::test_dummy_system();
        let mut d = dfsdm_inst();
        config_ones(&mut *d, &sys);
        let mut run_conv = |d: &mut dyn Peripheral, bits: u64| {
            let me = d.as_any_mut().downcast_mut::<Dfsdm>().unwrap();
            me.feed_bits(&sys, 0, bits, 16); // 16 bits = 1 conversion (FOSR 15)
            drop(me);
        };
        run_conv(&mut *d, u64::MAX);
        assert_ne!(d.read(&sys, 0x108) & 1, 0, "JEOCF set");
        let _ = d.read(&sys, 0x118); // drain JEOCF
        // Conversions 2 and 3 (state persists): settled by the 3rd.
        d.write(&sys, 0x100, 1);
        d.write(&sys, 0x100, 1 | (1 << 1));
        run_conv(&mut *d, u64::MAX);
        let v2 = sign24(d.read(&sys, 0x118) >> 8);
        d.write(&sys, 0x100, 1);
        d.write(&sys, 0x100, 1 | (1 << 1));
        run_conv(&mut *d, u64::MAX);
        let jd = d.read(&sys, 0x118);
        let v = sign24(jd >> 8);
        assert!((8388607 - v).abs() <= 2, "ones settle at +FS (got {v}, conv2 {v2})");
        assert_eq!(jd & 0x7, 0, "JDATACH=0");
        assert_eq!(d.read(&sys, 0x108) & 1, 0, "JEOCF clears on JDATAR read");
        // Three zero conversions -> -FS.
        for _ in 0..3 {
            d.write(&sys, 0x100, 1);
            d.write(&sys, 0x100, 1 | (1 << 1));
            run_conv(&mut *d, 0);
            let _ = d.read(&sys, 0x118);
        }
        d.write(&sys, 0x100, 1);
        d.write(&sys, 0x100, 1 | (1 << 1));
        run_conv(&mut *d, 0);
        let v = sign24(d.read(&sys, 0x118) >> 8);
        assert!((v + 8388607).abs() <= 2, "zeros settle at -FS (got {v})");
    }

    // Analog watchdog: threshold 100, ones stream exceeds -> AWDF,
    // AWSR high bit 0, IRQ61 with AWDIE; AWCFR clears.
    #[test]
    fn watchdog_flags_and_irq() {
        let sys = crate::system::test_dummy_system();
        let mut d = dfsdm_inst();
        config_ones(&mut *d, &sys);
        d.write(&sys, 0x120, 100 << 8); // AWHTR
        d.write(&sys, 0x124, (-100i32 as u32 & 0xFF_FFFF) << 8); // AWLTR
        d.write(&sys, 0x104, (1 << 4) | (0 << 16)); // CR2: AWDIE, AWDCH=0
        let me = d.as_any_mut().downcast_mut::<Dfsdm>().unwrap();
        me.feed_bits(&sys, 0, u64::MAX, 16);
        drop(me);
        let isr = d.read(&sys, 0x108);
        assert_ne!(isr & (1 << 4), 0, "AWDF set");
        assert_eq!(d.read(&sys, 0x128) & 0xFF00, 1 << 8, "AWSR AWHTF ch0");
        assert!(sys.p.nvic.borrow().irq_pending(61), "AWDIE pends FLT0 IRQ 61");
        d.write(&sys, 0x12C, 1 << 8); // AWCFR clear high ch0
        assert_eq!(d.read(&sys, 0x108) & (1 << 4), 0, "AWDF clears with AWSR");
    }

    // JEOC interrupt + CNVTIMR counter + EXMAX tracking.
    #[test]
    fn jeoc_irq_counter_and_extremum() {
        let sys = crate::system::test_dummy_system();
        let mut d = dfsdm_inst();
        config_ones(&mut *d, &sys);
        d.write(&sys, 0x104, 1); // JEOCIE
        d.write(&sys, 0x134, 0x7); // EXMINCH store (bits[2:0])
        // Three conversions: EXMAX reaches the settled +FS.
        for _ in 0..3 {
            let me = d.as_any_mut().downcast_mut::<Dfsdm>().unwrap();
            me.feed_bits(&sys, 0, u64::MAX, 16);
            drop(me);
            let _ = d.read(&sys, 0x118);
            d.write(&sys, 0x100, 1);
            d.write(&sys, 0x100, 1 | (1 << 1));
        }
        assert!(sys.p.nvic.borrow().irq_pending(61), "JEOCIE pends IRQ 61");
        assert_eq!(d.read(&sys, 0x138), 3 << 4, "CNVTIMR count 3");
        let exmax = sign24(d.read(&sys, 0x130) >> 8);
        assert!((8388607 - exmax).abs() <= 2, "EXMAX tracks the conversion (got {exmax})");
    }
}
