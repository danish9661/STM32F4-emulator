use std::sync::atomic::{AtomicU32, Ordering};

use crate::system::System;
use super::Peripheral;

/// DAC channel pin levels published for sibling analog peripherals
/// (COMP inputs on STM32WB55: PA4 = DAC1_OUT1 feeds COMPx_INM IO4,
/// PA5 = DAC1_OUT2 feeds COMPx_INM IO5). Encoding: bit31 = channel
/// enabled (pin driven), bits 11..0 = the 12-bit DOR level. Updated on
/// every DOR load path (`update_dor1/2`: TEN=0 DHR writes, SWTRIG,
/// hw_trigger loads incl. DMA-staged samples) and on CR writes (EN
/// changes), so a COMP read through a DIFFERENT slot borrow can compare
/// against the DAC pin without borrowing this slot (the §29 reentrancy
/// rule: slot scanners must never run inside a slot-held read).
pub static DAC_OUT1_LEVEL: AtomicU32 = AtomicU32::new(0);
pub static DAC_OUT2_LEVEL: AtomicU32 = AtomicU32::new(0);

/// Published DAC1_OUT1 level (None = channel disabled / pin undriven).
pub fn dac_out1_level() -> Option<u32> {
    let v = DAC_OUT1_LEVEL.load(Ordering::Relaxed);
    if v & (1 << 31) != 0 { Some(v & 0xFFF) } else { None }
}
/// Published DAC1_OUT2 level (None = channel disabled / pin undriven).
pub fn dac_out2_level() -> Option<u32> {
    let v = DAC_OUT2_LEVEL.load(Ordering::Relaxed);
    if v & (1 << 31) != 0 { Some(v & 0xFFF) } else { None }
}

pub struct Dac {
    /// Claiming SVD name ("DAC" on F4 maps; "DAC1".."DAC4" on G4 maps).
    /// Only the first instance publishes the COMP-visible pin atomics —
    /// four G4 DACs would otherwise clobber each other's levels.
    name: String,
    /// G4-only register stores past SR@0x34 (CCR@0x38, MCR@0x3C,
    /// SHSR1@0x40, SHSR2@0x44, SHHR@0x48, SHRR@0x4C, STR1@0x58,
    /// STR2@0x5C, STMODR@0x60, plus one pad): word-indexed by
    /// (offset-0x38)/4. The G4 seat audit (G474 SVD) shows CR/SWTRGR/
    /// DHR*/DOR*/SR at F4-identical offsets, so the F4 channel model
    /// claims DAC1-4 by name with no layout flip.
    extra: [u32; 10],
    cr: u32,
    swtrigr: u32,
    dhr12r1: u32,
    dhr12l1: u32,
    dhr8r1: u32,
    dhr12r2: u32,
    dhr12l2: u32,
    dhr8r2: u32,
    dhr12rd: u32,
    dhr12ld: u32,
    dhr8rd: u32,
    dor1: u32,
    dor2: u32,
    /// Canonical 12-bit right-aligned input per channel: every DHR
    /// write form (12R/12L/8R, single or dual) updates this, and DOR
    /// loads from it (12L shifts >>4, 8R shifts <<4 — silicon scaling).
    in1: u32,
    in2: u32,
    sr: u32,
    // Noise/triangle state
    lfsr1: u16,
    lfsr2: u16,
    tri_cnt1: u16,
    tri_cnt2: u16,
    tri_dir1: bool,
    tri_dir2: bool,
    /// Fresh-sample staged flags for the routed (timer-TRGO) trigger
    /// path: set by any DHR write (DMA beats land here via the JS
    /// drain, CPU writes likewise — documented simplification),
    /// cleared when a trigger converts the sample. DMAEN triggers
    /// with nothing staged latch DMAUDR (RM0090 §13.5).
    staged1: bool,
    staged2: bool,
}

impl Default for Dac {
    fn default() -> Self {
        // Fresh instance: both channel pins undriven (atomics are
        // process-global; publish the reset state so a stale level from
        // a previous instance never leaks into a COMP compare).
        DAC_OUT1_LEVEL.store(0, Ordering::Relaxed);
        DAC_OUT2_LEVEL.store(0, Ordering::Relaxed);
        Self {
            name: String::new(),
            extra: [0; 10],
            cr: 0, swtrigr: 0,
            dhr12r1: 0, dhr12l1: 0, dhr8r1: 0,
            dhr12r2: 0, dhr12l2: 0, dhr8r2: 0,
            dhr12rd: 0, dhr12ld: 0, dhr8rd: 0,
            dor1: 0, dor2: 0, in1: 0, in2: 0,
            sr: 0x0000_0000,
            lfsr1: 0xAAAA,
            lfsr2: 0xAAAA,
            tri_cnt1: 0, tri_cnt2: 0,
            tri_dir1: true,
            tri_dir2: true,
            staged1: false, staged2: false,
        }
    }
}

impl Dac {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // F4 maps name the single block "DAC"; G474 lists DAC1..DAC4
        // (DAC2-4 derived from DAC1 in the SVD) at F4-identical seats
        // through SR@0x34 — claim by name, no flip (see `extra`).
        match name {
            "DAC" | "DAC1" | "DAC2" | "DAC3" | "DAC4" => {
                Some(Box::new(Self { name: name.to_string(), ..Self::default() }))
            }
            _ => None,
        }
    }

    /// Only the first DAC instance feeds the COMP pin atomics. The
    /// empty name is the legacy `Dac::default()` construction (unit
    /// tests + the new_wasm "DAC" slot before naming) — it publishes
    /// like "DAC" so existing COMP/DAC contracts are unchanged.
    fn publishes_pins(&self) -> bool {
        self.name.is_empty() || self.name == "DAC" || self.name == "DAC1"
    }

    // CR field seats (RM0090 DAC_CR): WAVE1 bits7:6, MAMP1 bits11:8,
    // DMAEN1 bit12; WAVE2 bits23:22, MAMP2 bits27:24, DMAEN2 bit28.
    // (Was wave/mamp shifted by 2 and 4 — mamp1 read the DMAEN bit.)
    fn mamp1(&self) -> u32 { (self.cr >> 8) & 0xF }
    fn mamp2(&self) -> u32 { (self.cr >> 24) & 0xF }
    fn wave1(&self) -> u32 { (self.cr >> 6) & 0x3 }
    fn wave2(&self) -> u32 { (self.cr >> 22) & 0x3 }

    /// Trigger-source select (TSEL1 bits 5:3 / TSEL2 bits 21:19):
    /// 0 = TIM6 TRGO, 1 = TIM8 TRGO, 2 = TIM7 TRGO, 3 = TIM5 TRGO,
    /// 4 = TIM2 TRGO, 5 = TIM4 TRGO, 6 = EXTI9, 7 = SWTRIG (software).
    fn tsel1(&self) -> u32 { (self.cr >> 3) & 7 }
    fn tsel2(&self) -> u32 { (self.cr >> 19) & 7 }

    /// Whether a trigger source fires the channel now: TENx (bit 2/18)
    /// gates hardware triggers; SWTRIG (SWTRIGR bit 0/1) always fires
    /// (software trigger ignores TEN — RM0090 §13.5.5). `src` is 0..7
    /// for TIM6/TIM8/TIM7/TIM5/TIM2/TIM4/EXTI9/SW; only the matching
    /// TSEL fires when TEN is set.
    fn trigger_fires(&self, ch: u8, src: u8) -> bool {
        let (tsel, ten) = if ch == 1 { (self.tsel1(), self.cr & (1 << 2) != 0) }
                          else { (self.tsel2(), self.cr & (1 << 18) != 0) };
        if src == 7 {
            return true; // SWTRIG always fires
        }
        ten && tsel == src as u32
    }

    /// DMA underrun flag (DMAUDR1 bit 13 / DMAUDR2 bit 29): set when a
    /// DMA-fed trigger arrives with no fresh DHR staged (the DMA engine
    /// did not keep up — silicon holds DOR and flags it). Cleared by
    /// writing the bit (w1c-ish: the SR write arm clears on 1).
    fn flag_underrun(&mut self, ch: u8) {
        if ch == 1 { self.sr |= 1 << 13; } else { self.sr |= 1 << 29; }
    }

    /// DOR load from the canonical input with waveform modulation
    /// (RM0090 §13.5.6): WAVE=00 → plain; WAVE=01 (noise) → the low
    /// MAMP+1 bits are replaced by the LFSR value; WAVE=10/11
    /// (triangle) → the triangle counter (DHR ignored, test-waveform
    /// generator). State advances in advance_waveform() per trigger.
    fn shaped(&self, ch: u8, inp: u32) -> u32 {
        let (wave, mamp) = if ch == 1 { (self.wave1(), self.mamp1()) } else { (self.wave2(), self.mamp2()) };
        match wave {
            0b01 => {
                let mask = if mamp >= 11 { 0xFFF } else { (1u32 << (mamp + 1)) - 1 };
                let lfsr = if ch == 1 { self.lfsr1 } else { self.lfsr2 } as u32;
                ((inp & !mask) | (lfsr & mask)) & 0xFFF
            }
            0b10 | 0b11 => {
                let cnt = if ch == 1 { self.tri_cnt1 } else { self.tri_cnt2 } as u32;
                cnt & 0xFFF
            }
            _ => inp & 0xFFF,
        }
    }

    fn update_dor1(&mut self) {
        if self.cr & 1 != 0 { // EN1
            let v = self.shaped(1, self.in1);
            self.dor1 = v;
        }
        self.publish1();
    }

    fn update_dor2(&mut self) {
        if self.cr & (1 << 16) != 0 { // EN2
            let v = self.shaped(2, self.in2);
            self.dor2 = v;
        }
        self.publish2();
    }

    /// Mirror the pin level to the COMP-visible atomics (see
    /// DAC_OUT1_LEVEL). Pure atomic stores: safe under the DAC slot
    /// borrow, and the ONLY cross-slot channel COMP reads.
    fn publish1(&self) {
        if !self.publishes_pins() { return; }
        let v = if self.cr & 1 != 0 { (1 << 31) | (self.dor1 & 0xFFF) } else { 0 };
        DAC_OUT1_LEVEL.store(v, Ordering::Relaxed);
    }
    fn publish2(&self) {
        if !self.publishes_pins() { return; }
        let v = if self.cr & (1 << 16) != 0 { (1 << 31) | (self.dor2 & 0xFFF) } else { 0 };
        DAC_OUT2_LEVEL.store(v, Ordering::Relaxed);
    }

    /// TENx==0: DHR writes transfer straight to DOR (no trigger source
    /// configured — RM0090 §13.5.5). With TENx=1 the write only stages;
    /// DOR loads on the next matching trigger.
    fn ten1(&self) -> bool { self.cr & (1 << 2) != 0 }
    fn ten2(&self) -> bool { self.cr & (1 << 18) != 0 }

    /// Hardware trigger arrival on channel `ch` from source `src`
    /// (0..7 = TIM6/TIM8/TIM7/TIM5/TIM2/TIM4/EXTI9/SW). With DMAENx set
    /// and no fresh sample staged since the last trigger, latches
    /// DMAUDR (the underrun contract); otherwise advances the waveform
    /// (noise/triangle) and loads DOR from DHR ( copied sample).
    /// `dma_staged` = the DMA engine delivered a fresh DHR since the
    /// last trigger (harness tracks it via `dac_dma_stage`).
    pub fn hw_trigger(&mut self, ch: u8, src: u8, dma_staged: bool) {
        if !self.trigger_fires(ch, src) {
            return;
        }
        let dmaen = if ch == 1 { self.cr & (1 << 12) != 0 } else { self.cr & (1 << 28) != 0 };
        if dmaen && !dma_staged {
            self.flag_underrun(ch);
            return; // DOR holds (no fresh sample — silicon stalls it)
        }
        self.advance_waveform(ch);
        if ch == 1 { self.update_dor1(); self.staged1 = false; } else { self.update_dor2(); self.staged2 = false; }
    }

    /// Routed timer-TRGO arrival (TIM6/TIM8/TIM7/TIM5/TIM2/TIM4 update
    /// pulses fan out here from `tim::route_trgo`): the staged-sample
    /// question is answered from the DHR-write flags above, unlike
    /// the harness-driven `hw_trigger` whose caller supplies it.
    pub fn hw_trigger_routed(&mut self, ch: u8, src: u8) {
        let staged = if ch == 1 { self.staged1 } else { self.staged2 };
        self.hw_trigger(ch, src, staged);
    }

    fn advance_waveform(&mut self, ch: u8) {
        let wave = if ch == 1 { self.wave1() } else { self.wave2() };
        let mamp = if ch == 1 { self.mamp1() } else { self.mamp2() };
        match wave {
            0b01 => {
                let lfsr = if ch == 1 { &mut self.lfsr1 } else { &mut self.lfsr2 };
                let bit = ((*lfsr >> 0) ^ (*lfsr >> 2) ^ (*lfsr >> 6) ^ (*lfsr >> 7)) & 1;
                *lfsr = ((*lfsr >> 1) | (bit << 10)) & 0x7FF;
            }
            0b10 | 0b11 => {
                let cnt = if ch == 1 { &mut self.tri_cnt1 } else { &mut self.tri_cnt2 };
                let dir = if ch == 1 { &mut self.tri_dir1 } else { &mut self.tri_dir2 };
                let lsb_mask = if mamp == 0 { 0 } else { (1 << (mamp - 1)) - 1 };
                let max_cnt = lsb_mask;
                if *dir {
                    *cnt = cnt.wrapping_add(1);
                    if *cnt >= max_cnt as u16 { *dir = false; }
                } else {
                    *cnt = cnt.wrapping_sub(1);
                    if *cnt == 0 { *dir = true; }
                }
            }
            _ => {}
        }
    }

    /// Physical-sink sample probe (harness scope): the 12-bit value the
    /// analog pin would carry right now = DOR when the channel is enabled,
    /// else undriven (None → harness reads "floating"). There is no analog
    /// pin layer — this is the documented substitute: DOR readback IS the
    /// sink value (register model real), and firmware polling DOR observes
    /// exactly what the probe reports.
    pub fn sink_sample(&self, ch: u8) -> Option<u16> {
        match ch {
            1 => if self.cr & 1 != 0 { Some((self.dor1 & 0xFFF) as u16) } else { None },
            2 => if self.cr & (1 << 16) != 0 { Some((self.dor2 & 0xFFF) as u16) } else { None },
            _ => None,
        }
    }

    /// DMAUDR underrun latched for channel `ch` (scope probe).
    pub fn underrun(&self, ch: u8) -> bool {
        if ch == 1 { self.sr & (1 << 13) != 0 } else { self.sr & (1 << 29) != 0 }
    }
}

impl Peripheral for Dac {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr,
            0x04 => self.swtrigr,
            0x08 => self.dhr12r1,
            0x0C => self.dhr12l1,
            0x10 => self.dhr8r1,
            0x14 => self.dhr12r2,
            0x18 => self.dhr12l2,
            0x1C => self.dhr8r2,
            0x20 => self.dhr12rd,
            0x24 => self.dhr12ld,
            0x28 => self.dhr8rd,
            0x2C => self.dor1,
            0x30 => self.dor2,
            0x34 => self.sr,
            0x38..=0x60 => {
                let i = ((offset - 0x38) / 4) as usize;
                self.extra.get(i).copied().unwrap_or(0)
            }
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => { self.cr = value & 0x3F3F_FFFF; self.publish1(); self.publish2(); }
            0x04 => {
                self.swtrigr = value;
                if value & 1 != 0 { self.advance_waveform(1); self.update_dor1(); }
                if value & (1 << 1) != 0 { self.advance_waveform(2); self.update_dor2(); }
            }
            0x08 => { self.dhr12r1 = value & 0xFFF; self.in1 = value & 0xFFF; self.staged1 = true; if !self.ten1() { self.update_dor1(); } }
            0x0C => { self.dhr12l1 = value & 0xFFF0; self.in1 = (value >> 4) & 0xFFF; self.staged1 = true; if !self.ten1() { self.update_dor1(); } }
            0x10 => { self.dhr8r1 = value & 0xFF; self.in1 = (value & 0xFF) << 4; self.staged1 = true; if !self.ten1() { self.update_dor1(); } }
            0x14 => { self.dhr12r2 = value & 0xFFF; self.in2 = value & 0xFFF; self.staged2 = true; if !self.ten2() { self.update_dor2(); } }
            0x18 => { self.dhr12l2 = value & 0xFFF0; self.in2 = (value >> 4) & 0xFFF; self.staged2 = true; if !self.ten2() { self.update_dor2(); } }
            0x1C => { self.dhr8r2 = value & 0xFF; self.in2 = (value & 0xFF) << 4; self.staged2 = true; if !self.ten2() { self.update_dor2(); } }
            // Dual synchronous writes split into both channels
            // (RM0090: 12RD ch1 bits11:0 / ch2 bits27:16; 12LD ch1
            // bits15:4 / ch2 bits31:16-lane; 8RD ch1 bits7:0 / ch2 15:8).
            0x20 => {
                self.dhr12rd = value;
                self.dhr12r1 = value & 0xFFF; self.in1 = value & 0xFFF;
                self.dhr12r2 = (value >> 16) & 0xFFF; self.in2 = (value >> 16) & 0xFFF;
                self.staged1 = true; self.staged2 = true;
                if !self.ten1() { self.update_dor1(); }
                if !self.ten2() { self.update_dor2(); }
            }
            0x24 => {
                self.dhr12ld = value;
                self.dhr12l1 = value & 0xFFF0; self.in1 = (value >> 4) & 0xFFF;
                self.dhr12l2 = value & 0xFFF0_0000; self.in2 = (value >> 20) & 0xFFF;
                self.staged1 = true; self.staged2 = true;
                if !self.ten1() { self.update_dor1(); }
                if !self.ten2() { self.update_dor2(); }
            }
            0x28 => {
                self.dhr8rd = value;
                self.dhr8r1 = value & 0xFF; self.in1 = (value & 0xFF) << 4;
                self.dhr8r2 = (value >> 8) & 0xFF; self.in2 = ((value >> 8) & 0xFF) << 4;
                self.staged1 = true; self.staged2 = true;
                if !self.ten1() { self.update_dor1(); }
                if !self.ten2() { self.update_dor2(); }
            }
            0x2C | 0x30 => {} // DOR is read-only
            // SR: DMAUDR1 (bit 13) / DMAUDR2 (bit 29) clear on 1-write
            // (silicon w1c for the underrun flags; other bits reserved).
            0x34 => {
                if value & (1 << 13) != 0 { self.sr &= !(1 << 13); }
                if value & (1 << 29) != 0 { self.sr &= !(1 << 29); }
            }
            0x38..=0x60 => {
                let i = ((offset - 0x38) / 4) as usize;
                if let Some(r) = self.extra.get_mut(i) { *r = value; }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod gap10_tests {
    use super::*;
    use crate::system::test_dummy_system;

    // TSEL trigger mux: TEN-gated source match loads DOR; SW always
    // fires; wrong source with TEN set does not; TEN clear ignores
    // hardware sources (SW still fires).
    #[test]
    fn tsel_mux_gates_triggers() {
        let _sys = test_dummy_system();
        let mut d = Dac::default();
        d.cr = 1 | (4 << 3) | (1 << 2); // EN1 + TSEL1=TIM2(4) + TEN1
        d.write(&_sys, 0x08, 0xABC); // DHR12R1 via the real write path
        d.hw_trigger(1, 4, true); // TIM2: match → DOR loads
        assert_eq!(d.dor1, 0xABC, "matching TSEL fires");
        d.dor1 = 0;
        d.hw_trigger(1, 0, true); // TIM6: mismatch → held
        assert_eq!(d.dor1, 0, "wrong source held under TEN");
        d.hw_trigger(1, 7, true); // SW: always fires
        assert_eq!(d.dor1, 0xABC, "SW fires regardless of TSEL");
        d.cr &= !(1 << 2); // TEN clear
        d.dor1 = 0;
        d.hw_trigger(1, 4, true); // hardware source ignored now
        assert_eq!(d.dor1, 0, "TEN clear blocks hardware trigger");
        d.hw_trigger(1, 7, true);
        assert_eq!(d.dor1, 0xABC, "SW still fires with TEN clear");
    }

    // DMAUDR: DMAEN + trigger with nothing staged latches the underrun
    // and holds DOR; a staged sample loads DOR with no flag; w1c clears.
    #[test]
    fn dmaudr_latches_without_staged_sample() {
        let _sys = test_dummy_system();
        let mut d = Dac::default();
        d.cr = 1 | (4 << 3) | (1 << 2) | (1 << 12); // EN1+TSEL+TEN1+DMAEN1
        d.write(&_sys, 0x08, 0x123);
        d.hw_trigger(1, 4, false); // nothing staged → underrun
        assert!(d.underrun(1), "DMAUDR1 latches");
        assert_eq!(d.dor1, 0, "DOR holds on underrun");
        d.hw_trigger(1, 4, true); // staged → loads, flag stays (sticky)
        assert_eq!(d.dor1, 0x123, "staged sample loads DOR");
        assert!(d.underrun(1), "DMAUDR sticky until cleared");
        d.write(&_sys, 0x34, 1 << 13); // w1c clear
        assert!(!d.underrun(1), "DMAUDR clears on 1-write");
    }

    // WAVE/MAMP seats (RM0090): WAVE1 bits7:6, MAMP1 bits11:8,
    // WAVE2 bits23:22, MAMP2 bits27:24. Pre-fix decode read DMAEN/MAMP.
    #[test]
    fn wave_mamp_decode_seats() {
        let mut d = Dac::default();
        d.cr = (1 << 6) | (3 << 8) | (2 << 22) | (5 << 24); // W1=01 M1=3 W2=10 M2=5
        assert_eq!((d.wave1(), d.mamp1()), (1, 3), "ch1 wave/mamp");
        assert_eq!((d.wave2(), d.mamp2()), (2, 5), "ch2 wave/mamp");
    }

    // TEN law: DHR writes load DOR immediately only with TEN=0;
    // with TEN=1 they stage until a trigger (SWTRIG always converts).
    #[test]
    fn ten_gates_dhr_write_update() {
        let sys = test_dummy_system();
        let mut d = Dac::default();
        d.cr = 1; // EN1, TEN clear
        d.write(&sys, 0x08, 0x111);
        assert_eq!(d.dor1, 0x111, "TEN=0: write loads DOR");
        d.cr = 1 | (1 << 2); // TEN1 set
        d.write(&sys, 0x08, 0x222);
        assert_eq!(d.dor1, 0x111, "TEN=1: write only stages");
        d.write(&sys, 0x04, 1); // SWTRIG1
        assert_eq!(d.dor1, 0x222, "SWTRIG converts the staged value");
    }

    // Format scaling: 12L shifts >>4, 8R shifts <<4 into DOR.
    #[test]
    fn dhr_left_and_8bit_scaling() {
        let sys = test_dummy_system();
        let mut d = Dac::default();
        d.cr = 1; // EN1, TEN=0 → immediate loads
        d.write(&sys, 0x0C, 0xABC0); // DHR12L1
        assert_eq!(d.dor1, 0xABC, "12L >>4");
        d.write(&sys, 0x10, 0xAB); // DHR8R1
        assert_eq!(d.dor1, 0xAB0, "8R <<4");
        assert_eq!(d.read(&sys, 0x0C), 0xABC0, "12L readback stays left-aligned");
        assert_eq!(d.read(&sys, 0x10), 0xAB, "8R readback raw");
    }

    // Dual synchronous write splits into both channels (fields + DORs).
    #[test]
    fn dual_write_splits_channels() {
        let sys = test_dummy_system();
        let mut d = Dac::default();
        d.cr = 1 | (1 << 16); // EN1+EN2, TEN=0
        d.write(&sys, 0x20, 0x0DEF_0ABC); // DHR12RD: ch2 hi, ch1 lo
        assert_eq!(d.read(&sys, 0x08), 0xABC, "DHR12R1 gets low half");
        assert_eq!(d.read(&sys, 0x14), 0xDEF, "DHR12R2 gets high half");
        assert_eq!((d.dor1, d.dor2), (0xABC, 0xDEF), "both DORs load");
        d.write(&sys, 0x28, 0x34AB); // DHR8RD
        assert_eq!((d.dor1, d.dor2), (0xAB0, 0x340), "8-bit dual scaling");
    }

    // Waveform modulation reaches DOR: noise replaces the low
    // MAMP+1 bits with the LFSR; triangle outputs the counter.
    #[test]
    fn waveform_modulates_dor() {
        let sys = test_dummy_system();
        let mut d = Dac::default();
        d.cr = 1 | (1 << 6); // EN1 + WAVE1=noise(01), MAMP1=0 (1 LSB)
        d.write(&sys, 0x08, 0x800); // bit0=0 staged (TEN=0 loads shaped)
        // LFSR init 0xAAAA; one advance: bit=(b0^b2^b6^b7)=1 → 0x5955,
        // low bit 1 replaces DHR bit0=0 → DOR 0x801 after SWTRIG.
        d.write(&sys, 0x04, 1);
        assert_eq!(d.dor1, 0x801, "noise LSB replaced by LFSR");
        // Triangle: WAVE=10, MAMP=2 → counter peaks at (1<<(2-1))-1 = 1.
        let mut d2 = Dac::default();
        d2.cr = 1 | (2 << 6) | (2 << 8);
        d2.write(&sys, 0x08, 0x777);
        d2.write(&sys, 0x04, 1);
        assert_eq!(d2.dor1, 1, "triangle counter reaches its peak");
    }

    // G474 audit outcome: DAC1-4 claim by name at F4-identical seats
    // (CR@0..SR@0x34); G4-only CCR/MCR stores read back; DAC5 unclaimed.
    #[test]
    fn g4_dac_claims_and_extra_stores() {
        let sys = test_dummy_system();
        for n in ["DAC1", "DAC2", "DAC3", "DAC4"] {
            assert!(Dac::new(n).is_some(), "{n} claimed");
        }
        assert!(Dac::new("DAC5").is_none(), "DAC5 is not G474 silicon");
        let mut boxed = Dac::new("DAC3").unwrap();
        let d = boxed.as_any_mut().downcast_mut::<Dac>().unwrap();
        d.write(&sys, 0x00, 1); // EN1, TEN=0
        d.write(&sys, 0x08, 0x555); // DHR12R1
        assert_eq!(d.read(&sys, 0x2C), 0x555, "DOR1 at F4 seat on DAC3");
        d.write(&sys, 0x3C, 0x1234); // MCR
        assert_eq!(d.read(&sys, 0x3C), 0x1234, "MCR store at G4 seat");
        d.write(&sys, 0x38, 0x9); // CCR
        assert_eq!(d.read(&sys, 0x38), 0x9, "CCR store at G4 seat");
    }
}
