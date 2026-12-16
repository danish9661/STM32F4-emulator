use crate::system::{System, instruction_count, adc_get_override};
use super::Peripheral;
use std::sync::atomic::Ordering;

fn adc_rand() -> u32 {
    let n = instruction_count();
    ((n.wrapping_mul(1103515245).wrapping_add(12345)) >> 12) as u32
}

/// Shared ADC common block (ADC_Common @ 0x40012300: CSR/CCR/CDR).
/// Silicon shares one multi-mode status/control/data register file across
/// ADC1-3; the model keeps the independent per-ADC state in `Adc` and
/// mirrors the small shared surface here:
/// - CSR (0x00): EOC1/2/3 (bits 1/9/17) + OVR1/2/3 (bits 5/13/21) mirror the
///   per-ADC SR flags (read-only; cleared by reading the ADC's own SR).
/// - CCR (0x04): stored mode/clock word (dual-mode config is accepted; the
///   model never interleaves conversions, documented below).
/// - CDR (0x08): combined data — low half = ADC1.DR, high half = ADC2.DR
///   (the dual regular-simultaneous layout; ADC3 has no CDR half).
pub struct AdcCommon {
    ccr: u32,
    /// Latched simultaneous pair (dual-mode CDR): (lo, hi, valid).
    dual_pair: (u16, u16, bool),
    /// Per-ADC regular-conversion generations at latch time: the latch
    /// refreshes only when BOTH have advanced since (EOC flags alone
    /// stay set forever under peek sampling).
    dual_g1: u64,
    dual_g2: u64,
    /// New-family common seats (H7 ADC12_Common/ADC3_Common; F303
    /// ADC1_2/ADC3_4 share them): CSR@0x00 CCR@0x08 CDR@0x0C
    /// CDR2@0x10, where F4 has CSR@0/CCR@4/CDR@8. Set by construction
    /// in `new()` from the SVD block name. `pair3` selects the ADC3
    /// common (master bits from ADC3 alone); otherwise ADC1 is the
    /// master and ADC2 the slave.
    new_layout: bool,
    pair3: bool,
    new_cdr2: u32,
}

impl AdcCommon {
    /// DUAL field (CCR bits 4:0): 1 = regular-simultaneous, 2 =
    /// injected-simultaneous; other values = independent mode.
    fn dual_mode(&self) -> bool {
        matches!(self.ccr & 0x1F, 1 | 2)
    }

    /// Snapshot (eoc, ovr, dr) of the ADC named `want`, found by slot
    /// type+name (NOT by F4 base: H7/G4/F3 seat ADC1/2/3 elsewhere).
    /// Non-consuming peek — never the SR/DR read arms.
    fn adc_snapshot(sys: &System, want: &str) -> Option<(bool, bool, u32, u64)> {
        for slot in &sys.p.peripherals {
            // try_borrow: callers run inside an ADC slot's own
            // read/write/tick dispatch (that slot's RefCell is held);
            // a contended slot is skipped — the snapshot is a
            // best-effort simultaneity latch and every caller maps
            // None to its no-data default. borrow_mut here panicked
            // on guest-reachable paths (MMIO fuzz, AGENTS §280).
            let Ok(mut b) = slot.peripheral.try_borrow_mut() else { continue };
            if let Some(a) = b.as_any_mut().downcast_mut::<Adc>() {
                if a.name == want {
                    return Some((a.sr_eoc(), a.sr_ovr(), a.dr, a.conv_gen));
                }
            }
        }
        None
    }

    /// Per-ADC regular-conversion generations (ADC1, ADC2): bumped in
    /// set_eoc. The CDR latch refreshes only when BOTH have advanced
    /// since the latch was taken — EOC flags alone stay set forever
    /// (peeks never consume), so one-sided reconversions made
    /// both_ready permanently true and the latch refreshed on every
    /// read under tick-driven completion.
    fn adc_gens(sys: &System) -> (u64, u64) {
        let g = |want: &str| Self::adc_snapshot(sys, want).map(|s| s.3).unwrap_or(0);
        (g("ADC1"), g("ADC2"))
    }

    /// Both ADC1+ADC2 conversion-ready (EOC set in their SR)?
    /// Non-consuming: peeks at the stored SR word, never touches DR/SR
    /// (a CDR read must not consume the conversions it samples — the
    /// latch holds them until BOTH sides are fresh).
    fn both_ready(sys: &System) -> bool {
        let r1 = Self::adc_snapshot(sys, "ADC1").map(|s| s.0).unwrap_or(false);
        let r2 = Self::adc_snapshot(sys, "ADC2").map(|s| s.0).unwrap_or(false);
        r1 && r2
    }

    /// Sample both DR halves WITHOUT consuming EOC (peek, not a DR read:
    /// Adc::read(0x4C) clears EOC, which would eat the other side's flag
    /// mid-sample and the latch could never hold across reads).
    fn peek_halves(sys: &System) -> (u16, u16) {
        let lo = Self::adc_snapshot(sys, "ADC1").map(|s| s.2).unwrap_or(0) as u16;
        let hi = Self::adc_snapshot(sys, "ADC2").map(|s| s.2).unwrap_or(0) as u16;
        (lo, hi)
    }

    /// Whether the last CDR read returned a latched simultaneous pair.
    /// Harness scope probe for dual-mode simultaneity.
    pub fn dual_latched(&self) -> bool {
        self.dual_pair.2
    }
}

fn adc_irq(name: &str) -> i32 {
    match name {
        "ADC3" => 47,
        "ADC4" => 61, // STM32F303 ADC4 (SVD ADC4 interrupt)
        _ => 18, // ADC1 and ADC2 share IRQ 18
    }
}

pub struct Adc {
    name: String,
    sr: u32,
    cr1: u32,
    cr2: u32,
    smpr1: u32,
    smpr2: u32,
    jofr: [u32; 4],
    htr: u32,
    ltr: u32,
    sqr1: u32,
    sqr2: u32,
    sqr3: u32,
    jsqr: u32,
    jdr: [u32; 4],
    dr: u32,
    last_conv_start: u64,
    /// Regular-conversion generation (bumped in set_eoc): the CDR
    /// dual-latch refresh condition compares these, not EOC flags.
    conv_gen: u64,
    /// Single-shot consumed latch: set when the one conversion armed by
    /// a SWSTART edge completes; cleared only by the next SWSTART edge.
    /// Without it, tick-driven start_conversion re-completed the same
    /// conversion on every tick past the deadline (gen churn broke the
    /// CDR dual-latch hold; DR kept re-converting in CONT-less mode).
    conv_consumed: bool,
    /// Cached ADC clock divider (PRESC x PPRE2), refreshed in tick().
    clk_div: u64,
    /// Injected-conversion timing anchor (virtual instruction clock),
    /// mirroring `last_conv_start` for the regular path.
    last_inj_start: u64,
    /// JSWSTART edge latch: JSWSTART (CR2 bit 22) is an edge trigger —
    /// a conversion starts on the 0→1 transition only, not while held.
    /// (Same edge discipline as the regular SWSTART path.)
    jsw_was_set: bool,
    /// New-family reseating (G4/F3/H7 ADC: ISR@0x00 IER@0x04 CR@0x08
    /// CFGR@0x0C CFGR2@0x10 SMPR1@0x14 SMPR2@0x18 ... DR@0x40
    /// JSQR@0x4C OFR1-4@0x60 JDR1-4@0x80; set from SVD content by
    /// `from_svd` — an ISR register present, where the F4 block names
    /// SR). Canonical fields keep F4 bit positions; the new layer
    /// translates offsets AND bit positions at the boundary (ISR
    /// EOC@2/OVR@4/JEOC@5/AWD1@7 <-> canonical SR; IER EOCIE@2/
    /// OVRIE@4/JEOCIE@5/AWD1IE@7 <-> canonical CR1; CR ADEN@0/
    /// ADSTART@2/JADSTART@3 <-> canonical CR2 ADON/SWSTART/JSWSTART;
    /// CFGR CONT@13/EXTEN@10-11/EXTSEL@5-9/AWD1SGL@22/AWD1EN@23/
    /// JAWD1EN@24/JAUTO@25/AWDCH1CH@26-30/DMNGT@0-1 <-> canonical
    /// CR1/CR2 watchdog+trigger fields). Seats with no canonical
    /// source (CFGR2 oversampling, PCSEL, SQR4, AWD2/3CR, DIFSEL,
    /// CALFACT, LTR2/3.., CR BOOST/ADCAL-family bits, IER extras,
    /// CFGR RES/DISC bits) store verbatim in `new_store` /
    /// new_cr_extra / new_ier_extra / new_cfgr_extra. H7 differs
    /// from G4 only in DIFSEL/CALFACT seats (0xC0/0xC4 vs 0xB0/0xB4)
    /// and PCSEL — verbatim-by-offset covers both. Off = F4 map.
    new_layout: bool,
    /// STM32WB0 layout (SVD-content detection in `from_svd`: a block
    /// defining VERSION_ID + DS_DATAOUT). The WB0 ADC is a different
    /// peripheral from every F4/G4 ADC (stm32wb09.svd / stm32wb09.h
    /// ADC_TypeDef): VERSION_ID@0 (reset 0x30) CONF@4 (reset 0x20002)
    /// CTRL@8 (ADC_ON_OFF@0 START_CONV@1 STOP_OP_MODE@2 TEST_MODE@4
    /// ADC_LDO_ENA@5) SWITCH@0x14 DS_CONF@0x1C SEQ_1/2@0x20 COMP_x@0x28
    /// (reset 0x555) COMP_SEL@0x38 WD_TH@0x3C (reset 0xFFF0000)
    /// WD_CONF@0x40 DS_DATAOUT@0x44 IRQ_STATUS@0x4C IRQ_ENABLE@0x50
    /// TIMER_CONF@0x54. Resets are the SVD resetValues; conversion
    /// completes on tick after START_CONV (EOC@IRQ_STATUS.0, EOS@3 for
    /// multi-rank sequences per CONF.SEQ_LEN, IRQ12 pend when
    /// IRQ_ENABLE.EOC set — HAL_ADC_Start/PollForConversion law in
    /// stm32wb0x_hal_adc.c). No analog source: DS_DATAOUT is a
    /// deterministic pseudo-value (same contract as the F4 channel
    /// values). Reserved words (0x0C/0x10/0x18/0x48) read 0.
    wb0_layout: bool,
    wb0_store: [u32; 22],
    wb0_status: u32,
    wb0_data: u32,
    wb0_pending_at: Option<u64>,
    /// SVD IRQ override (from_svd, LPTIM/TIM pattern): 0 = name
    /// default (ADC3 = 47 everywhere except H7 = 127).
    irq_override: i32,
    new_store: std::collections::HashMap<u32, u32>,
    new_cr_extra: u32,
    new_ier_extra: u32,
    new_cfgr_extra: u32,
    /// Full-width CFGR trigger fields (new layout): the canonical CR2
    /// seats carry only EXTSEL[8:5] (4 bits), dropping EXTSEL bit 9 —
    /// which is exactly where the HRTIM trigger selections live
    /// (RM0440 Table 67: EXTSEL 19..28). Stored verbatim at the CFGR
    /// write arm and used by `hrtim_adc_trigger` + the CFGR read
    /// compose. JEXTSEL/JEXTEN had no canonical home at all.
    extsel5: u32,
    exten2: u32,
    jextsel5: u32,
    jexten2: u32,
    /// ADCAL (new-layout CR bit31) completion deadline on the
    /// instruction clock: hardware auto-clears ADCAL ~82 ADC cycles
    /// after the guest sets it (RM0435 calibration law); None while
    /// bit31 is clear.
    adcal_deadline: Option<u64>,
}

impl Default for Adc {
    fn default() -> Self {
        Self {
            name: String::new(),
            sr: 0,
            cr1: 0,
            cr2: 0x0000_0001,
            smpr1: 0,
            smpr2: 0,
            jofr: [0; 4],
            htr: 0,
            ltr: 0,
            sqr1: 0,
            sqr2: 0,
            sqr3: 0,
            jsqr: 0,
            jdr: [0; 4],
            dr: 0,
            last_conv_start: 0,
            conv_consumed: false,
            conv_gen: 0,
            clk_div: 2,
            last_inj_start: 0,
            jsw_was_set: false,
            new_layout: false,
            wb0_layout: false,
            wb0_store: [0; 22],
            wb0_status: 0,
            wb0_data: 0,
            wb0_pending_at: None,
            irq_override: 0,
            new_store: std::collections::HashMap::new(),
            new_cr_extra: 0,
            new_ier_extra: 0,
            new_cfgr_extra: 0,
            extsel5: 0,
            exten2: 0,
            jextsel5: 0,
            jexten2: 0,
            adcal_deadline: None,
        }
    }
}

impl Adc {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // ADC1/2/3 only — "ADC_Common" is served by AdcCommon below, and a
        // prefix match here would swallow it (same class of bug as the
        // DMA1/DMA2 vs DMA2D prefix match).
        // ADC4: STM32F303's fourth ADC (same claim-by-name as ADC1-3;
        // the F3 register map differs — see the f3 census note in mod.rs).
        match name {
            "ADC1" | "ADC2" | "ADC3" | "ADC4" | "ADC5" => Some(Box::new(Self { name: name.to_string(), ..Self::default() })),
            // STM32F0/G0 name the single block plain "ADC" (ISR-seat
            // new-family map — the mod.rs ISR flip + SVD IRQ override
            // apply, same as ADC1 on G4/H7 maps).
            "ADC" => Some(Box::new(Self { name: name.to_string(), ..Self::default() })),
            _ => None,
        }
    }
    /// New-family reseating flip (SVD-content detection in
    /// `from_svd`: ISR register present). See the field doc.
    pub fn set_new_layout(&mut self, v: bool) {
        self.new_layout = v;
        if v {
            // New-family reset seats (RM0435/RM0440): CR ADVREGEN@29 and
            // CFGR bit31 read as set at reset (G4 census pin); canonical
            // ADON (cr2 bit0) resets clear on these families (ADEN=0).
            self.new_cr_extra |= 1 << 29;
            self.new_cfgr_extra |= 1 << 31;
            self.cr2 &= !(1 << 0);
        }
    }
    pub fn new_layout(&self) -> bool { self.new_layout }

    /// STM32WB0 flip (SVD-content detection in `from_svd`). Seeds the
    /// SVD reset values (VERSION_ID/CONF/COMP_1-4/WD_TH).
    pub fn set_wb0_layout(&mut self, v: bool) {
        self.wb0_layout = v;
        if v {
            self.wb0_store[0] = 0x30; // VERSION_ID
            self.wb0_store[1] = 0x0002_0002; // CONF
            for i in 0..4 { self.wb0_store[10 + i] = 0x555; } // COMP_1..4
            self.wb0_store[15] = 0x0FFF_0000; // WD_TH
        }
    }
    pub fn wb0_layout(&self) -> bool { self.wb0_layout }

    fn wb0_read(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => 0x30, // VERSION_ID (read-only)
            0x44 => self.wb0_data & 0xFFFF, // DS_DATAOUT
            0x4C => self.wb0_status, // IRQ_STATUS
            0x0C | 0x10 | 0x18 | 0x48 => 0, // RESERVED words
            o if o < 0x58 && o % 4 == 0 => self.wb0_store[(o / 4) as usize],
            _ => 0,
        }
    }

    fn wb0_write(&mut self, offset: u32, value: u32) {
        match offset {
            0x00 | 0x44 => {} // VERSION_ID / DS_DATAOUT read-only
            0x4C => { self.wb0_status &= !value; } // IRQ_STATUS w1c (LL_ADC_ClearActiveFlags)
            0x0C | 0x10 | 0x18 | 0x48 => {}
            0x08 => { // CTRL: START_CONV rising with ADC_ON_OFF starts a conversion
                let was = self.wb0_store[2];
                self.wb0_store[2] = value;
                if was & 0x2 == 0 && value & 0x2 != 0 && value & 0x1 != 0 {
                    self.wb0_pending_at = Some(crate::system::instruction_count() + 2000);
                }
            }
            o if o < 0x58 && o % 4 == 0 => { self.wb0_store[(o / 4) as usize] = value; }
            _ => {}
        }
    }

    /// SVD IRQ override (mod.rs from_svd, LPTIM/TIM pattern).
    pub(crate) fn set_irq(&mut self, irq: i32) { self.irq_override = irq; }

    /// Effective IRQ line (name default unless overridden).
    pub fn irq_num(&self) -> i32 {
        if self.irq_override != 0 { self.irq_override } else { adc_irq(&self.name) }
    }

    fn eoc_enabled(&self) -> bool { self.cr1 & (1 << 5) != 0 }
    fn ovr_enabled(&self) -> bool { self.cr1 & (1 << 4) != 0 }
    fn jeoc_enabled(&self) -> bool { self.cr1 & (1 << 7) != 0 }
    /// EOC flag peek for the common block's non-consuming mirrors
    /// (CSR/CDR must never clear flags — clearing happens only via the
    /// ADC's own SR/DR read arms).
    fn sr_eoc(&self) -> bool { self.sr & (1 << 1) != 0 }
    /// OVR flag peek (same non-consuming contract as sr_eoc).
    fn sr_ovr(&self) -> bool { self.sr & (1 << 5) != 0 }

    fn fire_interrupts(&mut self, sys: &System) {
        let irq = self.irq_num();
        if (self.sr & (1 << 1) != 0 && self.eoc_enabled()) ||
           (self.sr & (1 << 5) != 0 && self.ovr_enabled()) ||
           (self.sr & 1 != 0 && self.awd_enabled()) ||
           (self.sr & (1 << 2) != 0 && self.jeoc_enabled()) {
            sys.p.nvic.borrow_mut().set_intr_pending(irq);
        }
    }

    /// Analog watchdog: enabled via CR1 AWDEN (all regular channels) or
    /// JAWDEN (injected only — enforced per-group: with AWDEN set the
    /// injected conversions below skip the check, matching silicon where
    /// an injected-group watchdog needs JAWDEN, not AWDEN), optionally
    /// single-channel via AWDSGL+AWDCH. Fires when the converted value
    /// leaves [LTR, HTR]: sets SR bit 0 (AWD) and pends IRQ 18/47 when
    /// AWDIE (CR1 bit 6) is set. Checked on every completed conversion.
    fn awd_enabled(&self) -> bool { self.cr1 & (1 << 6) != 0 }

    /// Whether the watchdog watches a conversion from the given group:
    /// regular conversions need AWDEN (bit 23), injected need JAWDEN
    /// (bit 22) — the two enables are independent (silicon watches both
    /// groups when both bits are set; AWDEN-only ignores injected
    /// results and vice versa).
    /// NOTE: the AWDSGL channel-select (bit 9 + AWDCH) is applied by the
    /// callers, not here — this is the group gate only.
    fn awd_watches(&self, injected: bool) -> bool {
        // Read the CURRENT CR1 group bits (never a shadow: an earlier
        // draft gated injected on a stale copy and AWDEN-only runs
        // watched injected results — caught by the JAWDEN test, not
        // by review).
        let cr1 = self.cr1;
        if injected {
            cr1 & (1 << 22) != 0
        } else {
            cr1 & (1 << 23) != 0
        }
    }

    fn check_awd(&mut self, sys: &System, channel: u32, val: u32) {
        if !self.awd_watches(false) {
            return;
        }
        // AWDSGL (bit 9): watch only AWDCH (bits 4:0); otherwise all.
        // No-channel-selected edge: with AWDSGL set but AWDCH pointing at
        // a channel this conversion did not use, skip (the unwatched test
        // pins this: CH7 watched, CH5 converted → no latch).
        if self.cr1 & (1 << 9) != 0 && channel != (self.cr1 & 0x1F) {
            return;
        }
        // Sticky silicon AWD: once latched, only a DR read clears (the DR
        // arm does that); a fresh in-window conversion does NOT clear a
        // latched flag — but it must not RE-latch spuriously either. The
        // flag set below is idempotent, so no extra handling needed.
        if val < (self.ltr & 0xFFF) || val > (self.htr & 0xFFF) {
            self.sr |= 1; // AWD
            self.fire_interrupts(sys);
        }
    }

    fn set_eoc(&mut self, sys: &System) {
        self.conv_gen = self.conv_gen.wrapping_add(1);
        // Overrun: a new conversion completes while EOC is still set (the
        // previous DR was never read). Silicon latches OVR (SR bit 5) and
        // — with OVRIE — pends the IRQ; the new sample still lands in DR.
        if self.sr & (1 << 1) != 0 {
            self.sr |= 1 << 5; // OVR
        }
        self.sr |= 1 << 1; // EOC
        self.fire_interrupts(sys);
        // DMA request on EOC when CR2 DMA (bit 8) is set: stage one
        // half-word from this ADC's DR for the DMA driver. The driver
        // (emulator.js wProcessDma / native tests) drains staged ADC
        // samples via `adc_take_dma()`. DDS (bit 9) = continuous: keep
        // staging every conversion; without it, silicon issues requests
        // only until the stream disables — here: stage once per
        // conversion while DMA stays set (the guest clears DMA to stop,
        // same observable behavior).
        if self.cr2 & (1 << 8) != 0 {
            crate::system::adc_stage_dma(self.dr & 0xFFFF);
        }
    }

    /// CPU cycles per ADC clock cycle: ADCCLK = PCLK2 / PRESC, and one
    /// model instruction is one SYSCLK cycle, so a conversion taking N
    /// ADC cycles takes N*PRESC*PPRE2 model cycles. Without this scale
    /// conversions run PRESC*PPRE2 times too fast (ArduPilot's ADC1
    /// DMA IRQ floods at ~98% duty and priority-starves every slower
    /// IRQ — USB enumeration wedges after the first multi-packet
    /// transfer). CCR PRESC bits[17:16]: 00=/2 01=/4 10=/6 11=/8;
    /// RCC CFGR PPRE2 bits[13:11]: 0xx=/1, 100=/2, 101=/4, 110=/8,
    /// 111=/16. Benign reads (F1 maps, test dummy systems) give the
    /// reset-shaped /2 x /1, matching the pre-fix default behavior.
    fn adc_clk_div(&self, _sys: &System) -> u64 {
        self.clk_div
    }

    /// Refresh the cached divider. ONLY call from slot-safe contexts
    /// (tick sweep, never from a read arm): sys.p.read borrow_mut()s the
    /// CCR/RCC slots, and AdcCommon::read -> csr_bits -> adc.read chains
    /// already hold the common slot — reading it here panicked
    /// "already borrowed" (common_block_mirrors_flags_and_data).
    fn refresh_clk_div(&mut self, sys: &System) {
        if self.new_layout {
            // New-family (H7/U5/H5/...): PRESC lives in the paired
            // AdcCommon CCR (bits[21:18] on RM0433-family commons;
            // bits[17:16] classic-style where the 4-bit field is 0)
            // and the SYSCLK->PCLK2 divider is canonical Rcc state.
            // The classic branch below reads F4-absolute seats
            // (0x40012304/0x40023808), which bare-read 0 on H7 maps,
            // pinning clk_div=2 while silicon runs PRESC*PPRE2 —
            // conversions ran up to 8x too fast and the ADC DMA TC
            // flood starved every other thread at fine cadence
            // (Pixhawk6X AnalogIn, .pw-scratch/ardep1).
            let want3 = matches!(self.name.as_str(), "ADC3" | "ADC4" | "ADC5");
            let mut presc: u64 = 0;
            for slot in &sys.p.peripherals {
                let Ok(mut b) = slot.peripheral.try_borrow_mut() else { continue };
                if let Some(c) = b.as_any_mut().downcast_mut::<AdcCommon>() {
                    if c.pair3 == want3 {
                        presc = match (c.ccr >> 18) & 0xF {
                            0 => 0,
                            1 => 2, 2 => 3, 3 => 4, 4 => 6, 5 => 8, 6 => 10,
                            7 => 12, 8 => 16, 9 => 32, 10 => 64, 11 => 128,
                            _ => 256,
                        };
                        if presc == 0 {
                            presc = match (c.ccr >> 16) & 3 { 0 => 2, 1 => 4, 2 => 6, _ => 8 };
                        }
                    }
                }
            }
            if presc == 0 { presc = 2; }
            let mut ppre: u64 = 1;
            for slot in &sys.p.peripherals {
                let Ok(mut b) = slot.peripheral.try_borrow_mut() else { continue };
                if let Some(r) = b.as_any_mut().downcast_mut::<crate::peripherals::rcc::Rcc>() {
                    ppre = r.apb2_pre_div().max(1);
                }
            }
            self.clk_div = presc * ppre;
            return;
        }
        let ccr = sys.p.read(sys, 0x4001_2304, 4);
        let presc: u64 = match (ccr >> 16) & 3 { 0 => 2, 1 => 4, 2 => 6, _ => 8 };
        let cfgr = sys.p.read(sys, 0x4002_3808, 4);
        let ppre2: u64 = match (cfgr >> 13) & 7 { 0 | 1 => 1, 4 => 2, 5 => 4, 6 => 8, _ => 16 };
        self.clk_div = presc * ppre2;
    }

    /// ADCAL auto-clear (new layout): arm the ~82-ADC-cycle calibration
    /// window on first observation of CR bit31 set, clear the bit when
    /// the window elapses (RM0435 calibration law).
    fn adcal_check(&mut self) {
        if self.new_cr_extra & (1 << 31) == 0 {
            self.adcal_deadline = None;
            return;
        }
        let now = instruction_count();
        match self.adcal_deadline {
            None => self.adcal_deadline = Some(now + 82 * self.clk_div.max(1)),
            Some(t) if now >= t => {
                self.new_cr_extra &= !(1 << 31);
                self.adcal_deadline = None;
            }
            _ => {}
        }
    }

    /// HRTIM ADC trigger edge (RM0440 §28.3.20 + Table 67): HRTIM
    /// fires trigger `trg` (1..=10) on its hrtim_adc_trgx output; this
    /// instance converts iff its CFGR selection names that trigger
    /// (regular: EXTSEL/EXTEN, injected: JEXTSEL/JEXTEN) and the
    /// enable is rising-edge or both-edge. Falling-edge (EXTEN=10)
    /// never fires: HRTIM trigger outputs are pulses modeled at
    /// batch granularity, so a falling edge has no distinct time.
    /// Selection map (Table 67): ADC1/2 regular 21/22/23/24/25/26/27/28
    /// = trg1/3/5/6/7/8/9/10; ADC3/4/5 regular adds 19=trg2, 20=trg4;
    /// injected ADC1/2: 19/20/21..26 = trg2/4/5/6/7/8/9/10 (19,20
    /// first); injected ADC3/4/5: 19=trg2, 20=trg4, 21..26 =
    /// trg5..10, 27=trg1, 28=trg3. Arms the same anchors as the
    /// SWSTART/JSWSTART edges (completion runs in tick()).
    pub fn hrtim_adc_trigger(&mut self, trg: u32, injected: bool) {
        if !self.new_layout || self.wb0_layout || self.cr2 & 1 == 0 {
            return; // ADEN off: a trigger edge is dropped, like silicon
        }
        let group_b = matches!(self.name.as_str(), "ADC3" | "ADC4" | "ADC5");
        let (sel, en) = if injected {
            (self.jextsel5, self.jexten2)
        } else {
            (self.extsel5, self.exten2)
        };
        if en == 0 || en == 2 {
            return;
        }
        let want = match (injected, group_b) {
            (false, false) => match sel { 21 => 1, 22 => 3, 23 => 5, 24 => 6, 25 => 7, 26 => 8, 27 => 9, 28 => 10, _ => 0 },
            (false, true) => match sel { 19 => 2, 20 => 4, 21 => 1, 22 => 3, 23 => 5, 24 => 6, 25 => 7, 26 => 8, 27 => 9, 28 => 10, _ => 0 },
            (true, false) => match sel { 19 => 2, 20 => 4, 21 => 5, 22 => 6, 23 => 7, 24 => 8, 25 => 9, 26 => 10, _ => 0 },
            (true, true) => match sel { 19 => 2, 20 => 4, 21 => 5, 22 => 6, 23 => 7, 24 => 8, 27 => 1, 28 => 3, _ => 0 },
        };
        if want != trg || trg == 0 {
            return;
        }
        let now = instruction_count();
        if injected {
            self.last_inj_start = now;
            self.jsw_was_set = true;
        } else {
            self.last_conv_start = now;
            self.conv_consumed = false;
        }
    }

    fn start_conversion(&mut self, sys: &System) {
        let n = instruction_count();
        let elapsed = n.saturating_sub(self.last_conv_start);
        if elapsed > 12 {
            let smp = if self.sqr3 & 0x1F < 7 {
                (self.smpr2 & 0x7)
            } else {
                (self.smpr1 & 0x7) >> ((self.sqr3 & 0x1F) % 6 * 3)
            };
            let sampling_cycles = match smp {
                0 => 3, 1 => 15, 2 => 28, 3 => 56,
                4 => 84, 5 => 112, 6 => 144, 7 => 480,
                _ => 3,
            };
            let conv_cycles = sampling_cycles + 12;
            let conv_cpu = conv_cycles as u64 * self.adc_clk_div(sys);
            if elapsed >= conv_cpu {
                // Silicon converts by TIME, not by register reads: in
                // CONT mode every elapsed conversion completes now
                // (catch-up loop, anchored += so the remainder carries),
                // driven from tick() as well as CR2 reads. Single-shot
                // completes once per call past the deadline (existing
                // behavior; the SWSTART edge re-arms the anchor).
                let cont = self.cr2 & (1 << 1) != 0;
                let count = if cont {
                    ((elapsed / conv_cpu) as usize).min(4096)
                } else if self.conv_consumed {
                    0
                } else {
                    1
                };
                let channel = self.sqr3 & 0x1F;
                for _ in 0..count {
                    let mut val = adc_get_override(&self.name, channel).unwrap_or_else(|| match channel {
                        16 | 17 => 1200 + (adc_rand() % 50),
                        18 => 1500,
                        _ => adc_rand() % 4096,
                    });
                    // ALIGN (CR2 bit 11): left-aligned results sit at DR[15:4]
                    // (the 12-bit sample shifted up 4). Right-aligned (reset)
                    // is the plain value. Overrides are 12-bit samples too,
                    // so alignment applies to them the same way.
                    if self.cr2 & (1 << 11) != 0 {
                        val = (val & 0xFFF) << 4;
                    }
                    self.dr = val;
                    self.set_eoc(sys);
                    self.check_awd(sys, channel, val & 0xFFF);
                }
                if cont {
                    self.last_conv_start = self.last_conv_start
                        .wrapping_add(count as u64 * conv_cpu);
                } else if count > 0 {
                    // Single-shot: consume the SWSTART edge (see field doc).
                    self.conv_consumed = true;
                }
            }
        }
        // Injected group: serviced on the same clock while JSWSTART is
        // latched (edge-armed by the CR2 write arm below). JAUTO (CR1
        // bit 10) is the auto-injection variant: the injected sequence
        // follows every regular conversion automatically, with no JSWSTART
        // needed — silicon's "regular + injected back-to-back" mode.
        let jauto = self.cr1 & (1 << 10) != 0;
        if self.jsw_was_set || jauto {
            let jelapsed = n.saturating_sub(self.last_inj_start);
            if jelapsed > 12 {
                // JL (JSQR bits 21:20): sequence length 1..4 injected
                // channels. Silicon converts starting at JSQ4-JL
                // (RM0090 §13.13.12 note): JL=0 -> JSQ4 only, JL=1 ->
                // JSQ3,JSQ4, JL=2 -> JSQ2.., JL=3 -> JSQ1.. Conversions
                // land in JDR1.. in that order (JOFRi keys the i-th
                // converted channel, not the JSQi field).
                let jl = ((self.jsqr >> 20) & 3) + 1;
                let fields = [self.jsqr & 0x1F, (self.jsqr >> 5) & 0x1F,
                              (self.jsqr >> 10) & 0x1F, (self.jsqr >> 15) & 0x1F];
                let first_field = (4 - jl) as usize;
                let conv_cycles = 15 + 12; // default sample time + 12
                if jelapsed >= conv_cycles as u64 * self.adc_clk_div(sys) {
                    for i in 0..jl as usize {
                        let ch = fields[first_field + i] & 0x1F;
                        let v = adc_get_override(&self.name, ch).unwrap_or_else(|| match ch {
                            16 | 17 => 1200 + (adc_rand() % 50),
                            18 => 1500,
                            _ => adc_rand() % 4096,
                        }) & 0xFFF;
                        // JOFRx is SUBTRACTED from the raw conversion
                        // (RM0090 §13.4/§13.13.6); the result may go
                        // negative and is stored as signed 12-bit data,
                        // sign-extended into JDR (SEXT bits [15:12]
                        // right-aligned; bit15 + [14:3] left-aligned —
                        // exactly sext16(result12) shifted by ALIGN).
                        // 12-bit truncation is the RM0090 figure law
                        // (D11..D0 are the subtractor output bits; the
                        // F4 has no saturation bit). New-layout OFR
                        // field width/channel-select (OFFSET_CH/POS)
                        // stays the pre-existing 12-bit store above.
                        let off = (self.jofr[i] & 0xFFF) as i32;
                        let sub = (v as i32 - off) & 0xFFF;
                        let res12 = if sub & 0x800 != 0 { sub - 0x1000 } else { sub };
                        let sext = (res12 as i16) as u16 as u32;
                        self.jdr[i] = if self.cr2 & (1 << 11) != 0 { (sext << 4) & 0xFFFF } else { sext };
                        // Injected watchdog: JAWDEN-gated, same window.
                        // (Fires through fire_interrupts below so AWDIE
                        // pends the IRQ — the direct sr|= path skipped
                        // the pend and the AWD flag read looked dead.)
                        // Snapshot the gate inputs first: check_awd-style
                        // narrowing must not observe a half-updated CR1.
                        let watches_inj = self.cr1 & (1 << 22) != 0;
                        if watches_inj {
                            let single = self.cr1 & (1 << 9) != 0;
                            if !single || ch == (self.cr1 & 0x1F) {
                                if v < (self.ltr & 0xFFF) || v > (self.htr & 0xFFF) {
                                    self.sr |= 1; // AWD
                                    self.fire_interrupts(sys);
                                }
                            }
                        }
                    }
                    self.sr |= (1 << 3) | (1 << 2); // JSTRT + JEOC
                    self.fire_interrupts(sys);
                    self.last_inj_start = n;
                    // JSWSTART is edge-consumed (silicon clears the start
                    // condition once the sequence launches); JAUTO stays
                    // level (every regular conversion re-triggers).
                    // JSWSTART (CR2 bit22) is HW-cleared at launch
                    // (RM0090 §13.13.5) — clear the stored level too, so
                    // a guest re-trigger write (bit22=1, no explicit
                    // drop; BF shape) sees a fresh 0->1 edge.
                    self.cr2 &= !(1 << 22);
                    if !jauto {
                        self.jsw_was_set = false;
                    }
                }
            }
        }
    }
}

impl Adc {
    /// Canonical CR2 write (shared by the F4 arm and the new-family CR
    /// translation): SWSTART/JSWSTART edge arming + masks.
    fn write_cr2_canon(&mut self, value: u32) {
        let was_swstart = self.cr2 & (1 << 30);
        // JSWSTART (bit 22) is an edge trigger: capture the
        // pre-write level BEFORE the mask stores the new one.
        let was_jsw = self.cr2 & (1 << 22) != 0;
        // CR2 mask keeps DMA (bit 8) + DDS (bit 9): 0x7FF0_0EFF has
        // bit 8 = 0 (DMA was silently dropped on every write — no
        // DMA request could ever arm). Correct mask: 0x7FF0_0FFF.
        // (Bit 22 survives the mask and reads back the level.)
        self.cr2 = value & 0x7FF0_0FFF;
        // Launch arm: a 0→1 edge, OR any SWSTART=1 write after the
        // previous conversion consumed its edge (silicon HW-clears
        // SWSTART at launch, so the next =1 is a fresh edge; guests
        // that re-write SWSTART to retrigger rely on this).
        if value & (1 << 30) != 0 && (was_swstart == 0 || self.conv_consumed) {
            self.last_conv_start = instruction_count();
            self.conv_consumed = false;
        }
        // Arm one injected sequence on the 0→1 transition only
        // (silicon starts the injected group on the edge; holding
        // the bit does not retrigger). Writing 0 clears a pending
        // (not-yet-launched) arm; a launched sequence runs out.
        if value & (1 << 22) != 0 && !was_jsw {
            self.last_inj_start = instruction_count();
            self.jsw_was_set = true;
        } else if value & (1 << 22) == 0 {
            self.jsw_was_set = false;
        }
    }

    fn new_store_get(&self, off: u32) -> u32 { self.new_store.get(&off).copied().unwrap_or(0) }

    /// New-family read layer (see the field doc for the seat/bit map).
    /// EOS/EOSMP/JEOS/JQOVF/AWD2/AWD3 ISR bits have no canonical
    /// source and read 0 (documented, like other unmodeled status).
    fn new_read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => { // ISR compose (peek; STRT/JSTRT canon bits cleared like SR read)
                let sr = self.sr;
                let mut v = 0u32;
                if self.cr2 & 1 != 0 { v |= 1 << 0; }        // ADRDY = ADEN
                if sr & (1 << 1) != 0 { v |= 1 << 2; }       // EOC
                if sr & (1 << 5) != 0 { v |= 1 << 4; }       // OVR
                if sr & (1 << 2) != 0 { v |= 1 << 5; }       // JEOC
                if sr & 1 != 0 { v |= 1 << 7; }              // AWD1
                self.sr &= !((1 << 4) | (1 << 3));
                v
            }
            0x04 => { // IER compose
                let mut v = self.new_ier_extra;
                if self.cr1 & (1 << 5) != 0 { v |= 1 << 2; } // EOCIE
                if self.cr1 & (1 << 4) != 0 { v |= 1 << 4; } // OVRIE
                if self.cr1 & (1 << 7) != 0 { v |= 1 << 5; } // JEOCIE
                if self.cr1 & (1 << 6) != 0 { v |= 1 << 7; } // AWD1IE
                v
            }
            0x08 => { // CR compose; the read also drives conversion (canon CR2 law)
                if self.cr2 & 1 != 0 {
                    self.start_conversion(sys);
                }
                self.adcal_check();
                let mut v = self.new_cr_extra;
                if self.cr2 & 1 != 0 { v |= 1 << 0; }             // ADEN
                if self.cr2 & (1 << 30) != 0 { v |= 1 << 2; }     // ADSTART level
                if self.cr2 & (1 << 22) != 0 { v |= 1 << 3; }     // JADSTART level
                v
            }
            0x0C => { // CFGR compose
                let mut v = self.new_cfgr_extra
                    & ((0x7 << 2) | (1 << 12) | (1 << 16) | (0x7 << 17) | (1 << 20) | (1 << 21) | (1 << 31));
                if self.cr2 & (1 << 1) != 0 { v |= 1 << 13; }      // CONT
                if self.cr2 & (1 << 8) != 0 { v |= 1 << 0; }       // DMNGT=01 (DMA)
                v |= ((self.cr2 >> 16) & 0x3) << 10;               // EXTEN
                v |= (self.extsel5 & 0x1F) << 5;                   // EXTSEL (full 5 bits)
                v |= (self.jextsel5 & 0x1F) << 14;                 // JEXTSEL
                v |= (self.jexten2 & 0x3) << 19;                   // JEXTEN
                if self.cr1 & (1 << 9) != 0 { v |= 1 << 22; }      // AWD1SGL
                if self.cr1 & (1 << 23) != 0 { v |= 1 << 23; }     // AWD1EN
                if self.cr1 & (1 << 22) != 0 { v |= 1 << 24; }     // JAWD1EN
                if self.cr1 & (1 << 10) != 0 { v |= 1 << 25; }     // JAUTO
                v |= (self.cr1 & 0x1F) << 26;                      // AWDCH1CH
                v
            }
            0x14 => self.smpr1,
            0x18 => self.smpr2,
            0x20 => self.ltr,
            0x24 => self.htr,
            0x30 => self.sqr1,
            0x34 => self.sqr2,
            0x38 => self.sqr3,
            0x40 => { // DR: canonical clear discipline (EOC+OVR+AWD)
                let dr = self.dr;
                self.sr &= !((1 << 1) | (1 << 5) | 1);
                dr
            }
            0x4C => self.jsqr,
            0x60..=0x6C => { // OFR1-4 == canonical JOFR1-4
                let i = ((offset - 0x60) / 4) as usize;
                self.jofr.get(i).copied().unwrap_or(0)
            }
            0x80..=0x8C => { // JDR1-4: canonical drain discipline
                let i = ((offset - 0x80) / 4) as usize;
                let v = self.jdr.get(i).copied().unwrap_or(0);
                if i == 0 {
                    self.sr &= !(1 << 3); // JSTRT
                }
                let jl = ((self.jsqr >> 20) & 3) as usize;
                if i >= jl {
                    self.sr &= !(1 << 2); // JEOC
                }
                v
            }
            _ => self.new_store_get(offset),
        }
    }

    fn new_write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => { // ISR w1c onto the canonical flags
                if value & (1 << 2) != 0 { self.sr &= !(1 << 1); }
                if value & (1 << 4) != 0 { self.sr &= !(1 << 5); }
                if value & (1 << 5) != 0 { self.sr &= !(1 << 2); }
                if value & (1 << 7) != 0 { self.sr &= !1; }
                self.fire_interrupts(sys);
            }
            0x04 => { // IER -> canonical CR1 enables; extras verbatim
                self.new_ier_extra = value & ((1 << 0) | (1 << 1) | (1 << 3) | (1 << 6) | (0x7 << 8));
                let mut c = self.cr1 & !((1 << 5) | (1 << 4) | (1 << 7) | (1 << 6));
                if value & (1 << 2) != 0 { c |= 1 << 5; }
                if value & (1 << 4) != 0 { c |= 1 << 4; }
                if value & (1 << 5) != 0 { c |= 1 << 7; }
                if value & (1 << 7) != 0 { c |= 1 << 6; }
                self.cr1 = c;
                self.fire_interrupts(sys);
            }
            0x08 => { // CR -> canonical CR2 (edge logic in the helper)
                self.new_cr_extra = value
                    & ((1 << 8) | (1 << 16) | (0xF << 22) | (0xF << 28));
                let mut canon = self.cr2
                    & ((1 << 8) | (1 << 9) | (1 << 1) | (1 << 11) | (0xF << 12) | (0x3 << 16));
                if value & 1 != 0 { canon |= 1; }                 // ADEN -> ADON
                if value & (1 << 2) != 0 { canon |= 1 << 30; }    // ADSTART -> SWSTART
                if value & (1 << 3) != 0 { canon |= 1 << 22; }    // JADSTART -> JSWSTART
                self.write_cr2_canon(canon);
            }
            0x0C => { // CFGR -> canonical CR1/CR2 fields
                // Full-width trigger fields (canonical seats drop
                // EXTSEL bit 9 + JEXTSEL/JEXTEN entirely — see field doc).
                self.extsel5 = (value >> 5) & 0x1F;
                self.exten2 = (value >> 10) & 0x3;
                self.jextsel5 = (value >> 14) & 0x1F;
                self.jexten2 = (value >> 19) & 0x3;
                self.new_cfgr_extra = value
                    & ((0x7 << 2) | (1 << 12) | (1 << 16) | (0x7 << 17) | (1 << 20) | (1 << 21) | (1 << 31));
                let mut c1 = self.cr1 & !((1 << 9) | (1 << 23) | (1 << 22) | (1 << 10) | 0x1F);
                if value & (1 << 22) != 0 { c1 |= 1 << 9; }
                if value & (1 << 23) != 0 { c1 |= 1 << 23; }
                if value & (1 << 24) != 0 { c1 |= 1 << 22; }
                if value & (1 << 25) != 0 { c1 |= 1 << 10; }
                c1 |= (value >> 26) & 0x1F;
                self.cr1 = c1;
                let mut c2 = self.cr2 & !((1 << 1) | (1 << 8) | (0x3 << 16) | (0xF << 12));
                if value & (1 << 13) != 0 { c2 |= 1 << 1; }
                if value & 0x3 != 0 { c2 |= 1 << 8; } // DMNGT != 0 -> DMA
                c2 |= ((value >> 10) & 0x3) << 16;
                c2 |= ((value >> 5) & 0xF) << 12;
                self.cr2 = c2;
                self.fire_interrupts(sys);
            }
            0x14 => self.smpr1 = value,
            0x18 => self.smpr2 = value,
            0x20 => self.ltr = value & 0xFFF,
            0x24 => self.htr = value & 0xFFF,
            0x30 => self.sqr1 = value,
            0x34 => self.sqr2 = value,
            0x38 => self.sqr3 = value,
            0x4C => self.jsqr = value,
            0x60..=0x6C => {
                let i = ((offset - 0x60) / 4) as usize;
                if let Some(r) = self.jofr.get_mut(i) { *r = value & 0xFFF; }
            }
            0x40 | 0x80..=0x8C => {}
            _ => { self.new_store.insert(offset, value); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::{adc_set_override, adc_clear_override, INSTRUCTION_COUNT};
    use std::sync::atomic::Ordering;

    // MMIO-fuzz regression pin (AGENTS §280): adc_snapshot runs inside
    // an ADC slot's own dispatch (its RefCell held) — it must skip the
    // contended slot (try_borrow), never panic "already borrowed".
    #[test]
    fn adc_snapshot_skips_borrowed_slot() {
        let sys = crate::system::test_dummy_system();
        let mut idx = None;
        for (i, s) in sys.p.peripherals.iter().enumerate() {
            if let Ok(mut b) = s.peripheral.try_borrow_mut() {
                if b.as_any_mut().downcast_mut::<Adc>().is_some_and(|a| a.name == "ADC1") {
                    idx = Some(i);
                }
            }
        }
        let idx = idx.expect("ADC1 slot on the default map");
        let borrowed = sys.p.peripherals[idx].peripheral.try_borrow_mut();
        assert!(borrowed.is_ok());
        assert_eq!(AdcCommon::adc_snapshot(&sys, "ADC1"), None,
            "contended ADC1 skipped, no panic");
        assert!(AdcCommon::adc_snapshot(&sys, "ADC2").is_some(),
            "uncontended ADC2 still snapshots");
        drop(borrowed);
        assert!(AdcCommon::adc_snapshot(&sys, "ADC1").is_some());
    }

    // Injected group: JSWSTART edge runs the JL-length sequence
    // (JL=1 converts JSQ3 then JSQ4 — RM0090 §13.13.12), JDR holds
    // sample-JOFR offset sign-extended, JSTRT+JEOC latch; JDR reads
    // clear JSTRT (first) / JEOC (last); ALIGN shifts JDR too.
    #[test]
    fn injected_group_runs_jsqr_sequence() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        adc_set_override("ADC1", 7, 0xABC);
        adc_set_override("ADC1", 8, 0x123);
        adc.write(&sys, 0x38, (1 << 20) | (8 << 15) | (7 << 10)); // JL=1: JSQ3=7, JSQ4=8
        adc.write(&sys, 0x14, 16); // JOFR1 = 16 (subtracted)
        adc.write(&sys, 0x08, (1 << 22) | 1); // JSWSTART edge
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc.read(&sys, 0x3C), 0xFAAC, "JDR1 = sext12(sample - JOFR) = sext(0xABC-16)");
        assert_eq!(adc.read(&sys, 0x40), 0x123, "JDR2 = second channel");
        adc_clear_override("ADC1", 7);
        adc_clear_override("ADC1", 8);
    }

    // JEOC/JSTRT clear discipline: JDR1 read clears JSTRT, the last
    // sequence entry clears JEOC; JEOCIE (CR1 bit 7) pends the IRQ.
    #[test]
    fn injected_flags_clear_on_jdr_drain() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        adc_set_override("ADC1", 7, 0x100);
        adc.write(&sys, 0x38, 7 << 15); // JL=0: single channel JSQ4=7
        adc.write(&sys, 0x04, 1 << 7); // JEOCIE
        adc.write(&sys, 0x08, (1 << 22) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        // SR read does not consume (only JDR reads do).
        assert_ne!(adc.read(&sys, 0x00) & 0xC, 0, "JSTRT+JEOC latched");
        assert!(sys.p.nvic.borrow().irq_pending(18), "JEOCIE pends IRQ 18");
        // Re-run (SR read cleared flags), then drain JDR1 = last entry.
        adc.write(&sys, 0x08, 1); // drop JSWSTART level
        adc.write(&sys, 0x08, (1 << 22) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc.read(&sys, 0x3C), 0x100, "JDR1 sample");
        assert_eq!(adc.read(&sys, 0x00) & 0xC, 0, "JSTRT+JEOC clear after drain");
        adc_clear_override("ADC1", 7);
    }

    // JSWSTART HW-clear law (RM0090 §13.13.5: JSWSTART is set by
    // software and cleared by hardware when the injected conversion
    // starts): a guest that re-triggers by writing CR2 with bit22=1
    // again (full write or RMW — BF 4.5.1 STM32F405 shape, no
    // explicit drop first) must launch a fresh sequence. Pre-fix the
    // level stayed set in CR2 readback forever, so the second write
    // saw no 0->1 edge and JEOC never re-latched (guest poll spins).
    #[test]
    fn jswstart_retrigger_without_drop_relaunches_injected() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        adc_set_override("ADC1", 7, 0x100);
        adc.write(&sys, 0x38, 7 << 15); // JL=0: single channel JSQ4=7
        adc.write(&sys, 0x08, (1 << 22) | 1); // JSWSTART edge
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_ne!(adc.read(&sys, 0x00) & 0xC, 0, "JSTRT+JEOC latched (first run)");
        assert_eq!(adc.read(&sys, 0x3C), 0x100, "JDR1 sample (first run)");
        assert_eq!(adc.read(&sys, 0x00) & 0xC, 0, "JEOC clear after drain");
        // HW-clear: bit22 reads back 0 after launch.
        assert_eq!(adc.read(&sys, 0x08) & (1 << 22), 0, "JSWSTART HW-cleared in CR2 readback");
        // Re-trigger with NO drop: same full CR2 write again.
        adc.write(&sys, 0x08, (1 << 22) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_ne!(adc.read(&sys, 0x00) & 0xC, 0, "JSTRT+JEOC latched (retrigger, no drop)");
        assert_eq!(adc.read(&sys, 0x3C), 0x100, "JDR1 sample (retrigger)");
        adc_clear_override("ADC1", 7);
    }

    // JAWDEN-only watchdog watches injected conversions (and an
    // AWDEN-only watchdog ignores them).
    #[test]
    fn injected_watchdog_needs_jawden() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        adc_set_override("ADC1", 7, 3000);
        adc.write(&sys, 0x38, 7 << 15); // JL=0: JSQ4=CH7
        adc.write(&sys, 0x24, 2000); // HTR
        adc.write(&sys, 0x28, 100);  // LTR
        adc.write(&sys, 0x04, (1 << 22) | (1 << 6)); // JAWDEN+AWDIE (no AWDEN)
        adc.write(&sys, 0x08, (1 << 22) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_ne!(adc.sr & 1, 0, "JAWDEN watches injected OOR");
        // AWDEN-only: same conversion, no AWD. Fresh ADC state (the
        // first sequence's AWD latch + JSWSTART level belong to the
        // JAWDEN run — a new instance starts clean, like silicon after
        // a CR1 reprogram + flag clear). Pin SQR3 CH0 in-window too:
        // the CR2 read arm also services an incidental regular
        // conversion (ADON armed) on CH0 with a random value, which
        // would latch AWD on its own — the override keeps it in-window
        // so only the injected group is under test.
        adc_set_override("ADC1", 0, 500);
        let mut boxed2 = Adc::new("ADC1").unwrap();
        let adc2 = boxed2.as_any_mut().downcast_mut::<Adc>().unwrap();
        adc2.write(&sys, 0x38, 7 << 15); // JL=0: JSQ4=CH7
        adc2.write(&sys, 0x24, 2000);
        adc2.write(&sys, 0x28, 100);
        adc2.write(&sys, 0x04, (1 << 23) | (1 << 6)); // AWDEN+AWDIE (no JAWDEN)
        adc2.write(&sys, 0x08, (1 << 22) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc2.read(&sys, 0x08);
        assert_eq!(adc2.sr & 1, 0, "AWDEN-only ignores injected");
        adc_clear_override("ADC1", 0);
        adc_clear_override("ADC1", 7);
    }

    // JSQR field selection (RM0090 §13.13.12 note): conversions start
    // at JSQ4-JL — JL=0 converts ONLY JSQ4, JL=2 converts JSQ2,JSQ3,JSQ4
    // (into JDR1..3 in that order). Programming JSQ1 with a different
    // channel must not leak into short sequences.
    #[test]
    fn injected_jsqr_jl_selects_fields_from_jsq4() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        adc_set_override("ADC1", 5, 500);
        adc_set_override("ADC1", 7, 3000);
        adc_set_override("ADC1", 8, 0x123);
        // JL=0: JSQ4=5 only; JSQ1=8 is poison that silicon never runs.
        adc.write(&sys, 0x38, 8 | (5 << 15));
        adc.write(&sys, 0x08, (1 << 22) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc.read(&sys, 0x3C), 500, "JL=0 converts JSQ4 (CH5), not JSQ1 (CH8)");
        // JL=2: JSQ2=8, JSQ3=7, JSQ4=5 -> JDR1/2/3 in that order.
        adc.write(&sys, 0x08, 1); // drop JSWSTART level for a fresh edge
        adc.write(&sys, 0x38, (2 << 20) | (5 << 15) | (7 << 10) | (8 << 5) | 5);
        adc.write(&sys, 0x08, (1 << 22) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc.read(&sys, 0x3C), 0x123, "JL=2 first conversion is JSQ2 (CH8)");
        assert_eq!(adc.read(&sys, 0x40), 0xFBB8, "JL=2 second is JSQ3 (CH7=3000, sext12 = -1096)");
        assert_eq!(adc.read(&sys, 0x44), 500, "JL=2 third conversion is JSQ4 (CH5)");
        adc_clear_override("ADC1", 5);
        adc_clear_override("ADC1", 7);
        adc_clear_override("ADC1", 8);
    }

    // JOFR law (RM0090 §13.4 + §13.13.6): the offset is SUBTRACTED from
    // the raw conversion; the result is a signed 12-bit value stored
    // sign-extended (SEXT bits 15:12 right-aligned, bit15 left-aligned).
    // raw=1000, JOFR=16 -> 984; JOFR=1500 -> -500 = 0xFE0C (0xE0C0 left).
    #[test]
    fn injected_jofr_subtracts_and_sign_extends() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        adc_set_override("ADC1", 5, 1000);
        adc.write(&sys, 0x38, 5 << 15); // JL=0: JSQ4=CH5
        adc.write(&sys, 0x14, 16); // JOFR1
        adc.write(&sys, 0x08, (1 << 22) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc.read(&sys, 0x3C), 984, "JDR = raw - JOFR (1000-16)");
        // Negative result: sign-extended in JDR.
        adc.write(&sys, 0x08, 1);
        adc.write(&sys, 0x14, 1500);
        adc.write(&sys, 0x08, (1 << 22) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc.read(&sys, 0x3C), 0xFE0C, "-500 sign-extended right-aligned");
        // Left-aligned: SEXT at bit15, data at [14:3], zeros [2:0].
        adc.write(&sys, 0x08, (1 << 11) | 1); // ALIGN, drop JSWSTART
        adc.write(&sys, 0x08, (1 << 22) | (1 << 11) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc.read(&sys, 0x3C), 0xE0C0, "-500 sign-extended left-aligned");
        adc_clear_override("ADC1", 5);
    }

    // ALIGN (CR2 bit 11) left-shifts DR by 4; CONT (bit 1) re-anchors so
    // conversions repeat without a fresh SWSTART edge.
    #[test]
    fn align_shifts_and_cont_repeats() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        adc_set_override("ADC1", 5, 0xABC);
        adc.write(&sys, 0x34, 5);
        adc.write(&sys, 0x08, (1 << 30) | (1 << 11) | (1 << 1) | 1); // SWSTART+ALIGN+CONT
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc.read(&sys, 0x4C), 0xABC0, "ALIGN left-shifts DR");
        // CONT: a second conversion completes with no new SWSTART edge.
        adc.read(&sys, 0x4C); // drain (clears EOC)
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc.read(&sys, 0x4C), 0xABC0, "CONT repeats without edge");
        adc_clear_override("ADC1", 5);
    }

    #[test]
    fn channel_override_takes_priority_over_random() {
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        let sys = crate::system::test_dummy_system();

        adc_set_override("ADC1", 5, 0x0ABC);
        adc.write(&sys, 0x34, 5);              // SQR3: select channel 5
        adc.write(&sys, 0x08, (1 << 30) | 1);   // CR2: SWSTART, keep ADON set
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed); // elapse past conv_cycles
        adc.read(&sys, 0x08);                   // CR2 read drives start_conversion
        assert_eq!(adc.read(&sys, 0x4C), 0x0ABC, "DR should reflect the override, not LCG random");
        adc_clear_override("ADC1", 5);

        // Without an override, the channel falls back to the existing
        // pseudo-random behavior (still in the real 12-bit ADC range).
        adc.write(&sys, 0x08, (1 << 30) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert!(adc.read(&sys, 0x4C) < 4096);
    }

    #[test]
    fn conversion_time_scales_with_adc_prescaler_and_ppre2() {
        // Silicon: ADCCLK = PCLK2/PRESC, PCLK2 = SYSCLK/PPRE2. A 15-cycle
        // conversion (SMP=3 + 12) at PRESC=/4 x PPRE2=/2 takes 120 model
        // (SYSCLK) cycles, not 15. Unscaled, ArduPilot's ADC1 DMA IRQ
        // flooded at ~98% duty and priority-starved USB IRQ67 forever
        // (enumeration wedged after GET_CFG). Anti-vacuous: at +60 cycles
        // EOC must still be clear; past 120 it must set.
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        let sys = crate::system::test_dummy_system();
        sys.p.write(&sys, 0x4001_2304, 4, 1 << 16); // ADC_CCR PRESC=/4
        sys.p.write(&sys, 0x4002_3808, 4, 4 << 13); // RCC_CFGR PPRE2=/2
        adc_set_override("ADC1", 5, 0x0ABC);
        adc.write(&sys, 0x34, 5); // SQR3: channel 5 (SMPR2=0 -> 3 cycles)
        adc.write(&sys, 0x08, (1 << 30) | 1); // CR2: SWSTART + ADON
        Peripheral::tick(adc, &sys); // refresh cached divider (tick-safe context)
        INSTRUCTION_COUNT.fetch_add(60, Ordering::Relaxed);
        Peripheral::tick(adc, &sys);
        assert_eq!(adc.read(&sys, 0x00) & (1 << 1), 0, "EOC must wait out the scaled conversion time");
        INSTRUCTION_COUNT.fetch_add(200, Ordering::Relaxed);
        Peripheral::tick(adc, &sys);
        assert_ne!(adc.read(&sys, 0x00) & (1 << 1), 0, "EOC sets once 120-model-cycle conversion elapses");
        assert_eq!(adc.read(&sys, 0x4C), 0x0ABC);
        adc_clear_override("ADC1", 5);
        sys.p.write(&sys, 0x4001_2304, 4, 0);
        sys.p.write(&sys, 0x4002_3808, 4, 0);
    }

    #[test]
    fn cont_tick_completes_by_time_not_reads() {
        // Silicon converts by time: a CONT+DMA guest that never reads
        // CR2 still gets one DMA sample per conversion period (tick-
        // driven catch-up). Before tick() existed, completion waited
        // on CR2 reads, coupling the rate to the guest's poll cadence
        // (ArduPilot's ADC DMA IRQ flooded at poll rate and starved
        // every slower-priority IRQ).
        use crate::system::adc_take_dma;
        while !adc_take_dma().is_empty() {}
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        let sys = crate::system::test_dummy_system();
        adc.write(&sys, 0x34, 5);
        // CR2: SWSTART | CONT | DMA | ADON
        adc.write(&sys, 0x08, (1 << 30) | (1 << 8) | (1 << 1) | 1);
        INSTRUCTION_COUNT.fetch_add(1000, Ordering::Relaxed);
        Peripheral::tick(adc, &sys);
        let staged = adc_take_dma();
        assert!(staged.len() >= 2, "tick must complete >=2 conversions in 1000 cycles without CR2 reads, got {}", staged.len());
    }

    #[test]
    fn awd_fires_irq_only_outside_thresholds() {
        use crate::system::test_dummy_system;
        let sys = test_dummy_system();
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        // Watch channel 5 alone, window [100, 2000], AWDIE on.
        adc.write(&sys, 0x24, 2000); // HTR
        adc.write(&sys, 0x28, 100);  // LTR
        adc.write(&sys, 0x04, (1 << 23) | (1 << 9) | (1 << 6) | 5); // AWDEN+AWDSGL+AWDIE+CH5
        adc.write(&sys, 0x34, 5);
        // In-window value: no AWD, no IRQ.
        adc_set_override("ADC1", 5, 500);
        adc.write(&sys, 0x08, (1 << 30) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc.read(&sys, 0x00) & 1, 0, "in-window value must not set AWD");
        assert!(!sys.p.nvic.borrow().irq_pending(18), "no IRQ while in window");
        // Out-of-window high: AWD + IRQ 18.
        adc_set_override("ADC1", 5, 3000);
        adc.write(&sys, 0x08, (1 << 30) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_ne!(adc.read(&sys, 0x00) & 1, 0, "out-of-window value must set AWD");
        assert!(sys.p.nvic.borrow().irq_pending(18), "AWDIE must pend IRQ 18");
        // Other channel ignored under AWDSGL (AWD is sticky: clear the
        // latched flag first via a DR read, then prove no re-latch).
        sys.p.nvic.borrow_mut().clear_pending(18);
        adc.read(&sys, 0x4C); // drain DR: clears EOC + AWD latch
        adc.write(&sys, 0x04, (1 << 23) | (1 << 9) | (1 << 6) | 7); // watch CH7
        adc.write(&sys, 0x34, 5); // but convert CH5 (out of window)
        adc.write(&sys, 0x08, (1 << 30) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc.read(&sys, 0x00) & 1, 0, "unwatched channel must not set AWD");
        adc_clear_override("ADC1", 5);
    }

    #[test]
    fn dma_bit_stages_one_sample_per_conversion() {
        use crate::system::{test_dummy_system, adc_take_dma};
        // Drain first: the queue is process-global and an earlier test in
        // this binary may have staged samples (parallel cargo runs share
        // it; reset_globals only runs on emulator init, not per test).
        adc_take_dma();
        let sys = test_dummy_system();
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        adc_set_override("ADC1", 5, 0x0ABC);
        adc.write(&sys, 0x34, 5);
        // DMA clear: conversions complete (EOC sets) but stage nothing.
        adc.write(&sys, 0x08, (1 << 30) | 1);
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert!(adc_take_dma().is_empty(), "no staging while CR2 DMA=0");
        // DMA set: one sample per conversion, in order.
        adc.write(&sys, 0x08, (1 << 30) | 1 | (1 << 8)); // SWSTART+ADON+DMA
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        adc.write(&sys, 0x08, (1 << 30) | 1 | (1 << 8));
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc_take_dma(), vec![0x0ABC, 0x0ABC], "one staged sample per EOC");
        adc_clear_override("ADC1", 5);
    }

    #[test]
    fn common_block_mirrors_flags_and_data() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        // Drive ADC1 to EOC via a real conversion, ADC2 stays idle.
        // (last_conv_start anchors at the SWSTART write, so the clock must
        // advance AFTER the write, like the override test does.)
        for slot in &sys.p.peripherals {
            if slot.start == 0x4001_2000 {
                let mut b = slot.peripheral.borrow_mut();
                let a = b.as_any_mut().downcast_mut::<Adc>().unwrap();
                a.write(&sys, 0x34, 5);
                a.write(&sys, 0x08, (1 << 30) | 1);
            }
        }
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        // NOTE: read the CSR mirror BEFORE touching ADC1's own SR/DR —
        // the SR read clears EOC, which would clear the mirror too.
        let mut csr = 0u32;
        let mut cdr = 0u32;
        for slot in &sys.p.peripherals {
            if slot.start == 0x4001_2300 {
                let mut b = slot.peripheral.borrow_mut();
                let c = b.as_any_mut().downcast_mut::<AdcCommon>().unwrap();
                // Trigger the conversion through the CR2 read path first
                // (same path the override test uses), then sample CSR/CDR.
                for s2 in &sys.p.peripherals {
                    if s2.start == 0x4001_2000 {
                        let mut b2 = s2.peripheral.borrow_mut();
                        let a2 = b2.as_any_mut().downcast_mut::<Adc>().unwrap();
                        a2.read(&sys, 0x08);
                        break;
                    }
                }
                csr = c.read(&sys, 0x00);
                cdr = c.read(&sys, 0x08);
            }
        }
        let mut dr1 = 0u32;
        for slot in &sys.p.peripherals {
            if slot.start == 0x4001_2000 {
                let mut b = slot.peripheral.borrow_mut();
                let a = b.as_any_mut().downcast_mut::<Adc>().unwrap();
                dr1 = a.read(&sys, 0x4C);
            }
        }
        assert_ne!(csr & (1 << 1), 0, "CSR EOC1 mirrors ADC1 EOC");
        assert_eq!(csr & (1 << 9), 0, "CSR EOC2 clear while ADC2 idle");
        assert_eq!(cdr & 0xFFFF, dr1 & 0xFFFF, "CDR low half = ADC1.DR");
        // CCR stores; CSR is read-only (but EOC1 was already consumed by
        // the DR read above, so re-trigger before asserting read-only).
        for slot in &sys.p.peripherals {
            if slot.start == 0x4001_2000 {
                let mut b = slot.peripheral.borrow_mut();
                let a = b.as_any_mut().downcast_mut::<Adc>().unwrap();
                a.write(&sys, 0x08, (1 << 30) | 1);
            }
        }
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        for slot in &sys.p.peripherals {
            if slot.start == 0x4001_2000 {
                let mut b = slot.peripheral.borrow_mut();
                let a = b.as_any_mut().downcast_mut::<Adc>().unwrap();
                a.read(&sys, 0x08);
            }
            if slot.start == 0x4001_2300 {
                let mut b = slot.peripheral.borrow_mut();
                let c = b.as_any_mut().downcast_mut::<AdcCommon>().unwrap();
                c.write(&sys, 0x04, 0x0003_0001);
                assert_eq!(c.read(&sys, 0x04), 0x0003_0001, "CCR stores");
                c.write(&sys, 0x00, 0xFFFF_FFFF);
                assert_ne!(c.read(&sys, 0x00) & (1 << 1), 0, "CSR write ignored (EOC1 still set)");
            }
        }
    }

    #[test]
    fn f429_c_adc_alias_serves_common_block() {
        // The F429 Keil SVD names the shared block C_ADC (same base
        // 0x40012300, same CSR/CCR/CDR layout). from_svd must bind it to
        // AdcCommon so CSR/CDR work on F429 maps too — previously the
        // constructor rejected the name and the block read benign-0.
        assert!(AdcCommon::new("C_ADC").is_some(), "C_ADC alias accepted");
        assert!(AdcCommon::new("ADC_Common").is_some(), "ADC_Common still accepted");
        assert!(AdcCommon::new("ADC1").is_none(), "ADC1 is not a common block");
        let sys = crate::system::test_dummy_system();
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f429.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let slot = p.peripherals.iter().find(|s| s.start == 0x4001_2300);
        assert!(slot.is_some(), "C_ADC slot claimed at 0x40012300 on F429 map");
        let mut b = slot.unwrap().peripheral.borrow_mut();
        assert!(
            b.as_any_mut().downcast_mut::<AdcCommon>().is_some(),
            "F429 0x40012300 slot is an AdcCommon"
        );
        drop(b);
        drop(p);
        drop(sys);
    }

    // New-family seats (ISR@0 IER@4 CR@8 CFGR@0xC SMPR1@0x14 SQR3@0x38
    // DR@0x40): ADEN+ADSTART converts channel 5, EOC lands at ISR@2,
    // DR@0x40 reads the override; IER EOCIE@2 and CFGR AWD1EN@23/
    // CONT@13 translate to canonical CR1/CR2 bits and read back.
    #[test]
    fn new_family_seats_convert_and_flags() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        adc.set_new_layout(true);
        adc_set_override("ADC1", 5, 0xABC);
        adc.write(&sys, 0x38, 5); // SQR3 CH5
        adc.write(&sys, 0x04, 1 << 2); // IER EOCIE
        assert_eq!(adc.read(&sys, 0x04) & (1 << 2), 1 << 2, "IER EOCIE readback");
        adc.write(&sys, 0x0C, (1 << 23) | (1 << 13)); // CFGR AWD1EN + CONT
        let cfgr = adc.read(&sys, 0x0C);
        assert_ne!(cfgr & (1 << 23), 0, "CFGR AWD1EN readback");
        assert_ne!(cfgr & (1 << 13), 0, "CFGR CONT readback");
        adc.write(&sys, 0x08, 1 | (1 << 2)); // CR ADEN + ADSTART
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08); // CR read drives the conversion
        assert_ne!(adc.read(&sys, 0x00) & (1 << 2), 0, "ISR EOC@2 set");
        assert_eq!(adc.read(&sys, 0x40), 0xABC, "DR@0x40 override sample");
        adc_clear_override("ADC1", 5);
        // IRQ override: name default ADC3=47, H7 seat 127.
        let mut b3 = Adc::new("ADC3").unwrap();
        let a3 = b3.as_any_mut().downcast_mut::<Adc>().unwrap();
        assert_eq!(a3.irq_num(), 47, "ADC3 name default IRQ47");
        a3.set_irq(127);
        assert_eq!(a3.irq_num(), 127, "ADC3 SVD override IRQ127 (H7)");
    }

    // H7 map integration: from_svd flips ADC1/2/3 to the new layout
    // (ISR present), ADC3 pends 127, and ADC12_Common claims at the
    // new CCR@0x08/CDR@0x0C/CDR2@0x10 seats.
    #[test]
    fn h7_map_adc_new_family_claims() {
        let sys = crate::system::test_dummy_system();
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h743.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        for (base, name) in [(0x4002_2000u32, "ADC1"), (0x4002_2100, "ADC2"), (0x5802_6000, "ADC3")] {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no {name} slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let a = b.as_any_mut().downcast_mut::<Adc>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not an Adc"));
            assert!(a.new_layout(), "{name} must flip to the new-family layout on H7");
        }
        let adc3 = p.peripherals.iter().find(|s| s.start == 0x5802_6000).unwrap();
        let mut b3 = adc3.peripheral.borrow_mut();
        assert_eq!(b3.as_any_mut().downcast_mut::<Adc>().unwrap().irq_num(), 127,
            "H7 ADC3 slot pends IRQ127");
        drop(b3);
        let common = p.peripherals.iter().find(|s| s.start == 0x4002_2300)
            .expect("ADC12_Common slot claimed at 0x40022300 on H7 map");
        {
            let mut b = common.peripheral.borrow_mut();
            let c = b.as_any_mut().downcast_mut::<AdcCommon>()
                .expect("H7 0x40022300 slot is an AdcCommon");
            assert!(c.new_layout(), "ADC12_Common takes the new seats on H7");
        }
        p.write(&sys, 0x4002_2308, 4, 0x123); // CCR@0x08
        assert_eq!(p.read(&sys, 0x4002_2308, 4), 0x123, "ADC12_Common CCR readback");
        p.write(&sys, 0x4002_2310, 4, 0xDEAD_BEEF); // CDR2@0x10
        assert_eq!(p.read(&sys, 0x4002_2310, 4), 0xDEAD_BEEF, "ADC12_Common CDR2 readback");
        drop(p);
        drop(sys);
    }

    // H7 ADC3 ADCAL: writing CR ADCAL (bit31) starts calibration;
    // hardware auto-clears ADCAL after ~82 ADC cycles (RM0435 law —
    // Betaflight adcInit polls CR.ADCAL until clear). Pre-fix the bit
    // was stored verbatim in new_cr_extra and never cleared, so the
    // guest poll spun forever (BF H743 unified wall, .pw-scratch/bfh743).
    #[test]
    fn h7_adc3_adcal_auto_clears_after_calibration() {
        use std::sync::atomic::Ordering;
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h743.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let sys = crate::system::test_system_with_peripherals(p);
        let b = 0x5802_6000u32; // ADC3 (H7 SVD)
        let tick = |sys: &crate::system::System| {
            let slot = sys.p.peripherals.iter().find(|s| s.start == b).unwrap();
            slot.peripheral.borrow_mut().tick(sys);
        };
        sys.p.write(&sys, b + 0x08, 4, 1); // CR ADEN
        tick(&sys); // refresh clk_div
        sys.p.write(&sys, b + 0x08, 4, 1 | (1 << 31)); // CR ADEN|ADCAL
        let cr_kick = sys.p.read(&sys, b + 0x08, 4);
        let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
        crate::system::INSTRUCTION_COUNT.fetch_add(100_000, Ordering::Relaxed);
        for _ in 0..3 { tick(&sys); }
        let cr_done = sys.p.read(&sys, b + 0x08, 4);
        crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
        assert_ne!(cr_kick & (1 << 31), 0, "ADCAL reads set right after kick");
        assert_eq!(cr_done & (1 << 31), 0, "ADCAL auto-clears after calibration window");
        assert_ne!(cr_done & 1, 0, "ADEN still set after calibration");
    }

    // H7 new-layout clk_div (Pixhawk6X AnalogIn flood, .pw-scratch/ardep1):
    // refresh_clk_div read F4-absolute CCR/CFGR seats (0x40012304/
    // 0x40023808) which bare-read 0 on H7 maps, pinning clk_div=2 while
    // silicon runs PRESC(/4, CCR[21:18]=0011) x APB2(/4) = 16. A 15-cycle
    // conversion therefore takes 240 SYSCLK cycles, not 30: at +100 cycles
    // EOC must still be clear. Pre-fix it sets (100 >= 30) -> red.
    #[test]
    fn h7_clk_div_scales_with_presc_and_ppre2() {
        use std::sync::atomic::Ordering;
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h743.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let sys = crate::system::test_system_with_peripherals(p);
        let adc1 = 0x4002_2000u32; // ADC1 (H7 SVD)
        let common = 0x4002_2300u32; // ADC12_Common
        let rcc = 0x5802_4400u32; // RCC (H7 SVD)
        let tick = |sys: &crate::system::System| {
            let slot = sys.p.peripherals.iter().find(|s| s.start == adc1).unwrap();
            slot.peripheral.borrow_mut().tick(sys);
        };
        // PRESC=/4: CCR PRESC[21:18]=0011 (RM0433).
        sys.p.write(&sys, common + 0x08, 4, 3 << 18);
        // D1CFGR: D1CPRE=/2 (bits[11:8]=1000); D2CFGR: D2PPRE2=/4
        // (bits[10:8]=100). APB2 divider = 2*4 = 8 (SVD seats).
        sys.p.write(&sys, rcc + 0x18, 4, 8 << 8);
        sys.p.write(&sys, rcc + 0x1C, 4, 4 << 8);
        // ADC1: SMP1=0 (code 0), SQR1 L=0/SQ1=0, CR ADEN then ADSTART.
        sys.p.write(&sys, adc1 + 0x10, 4, 0);
        sys.p.write(&sys, adc1 + 0x30, 4, 0);
        sys.p.write(&sys, adc1 + 0x08, 4, 1); // ADEN
        tick(&sys); // refresh clk_div at new seats
        sys.p.write(&sys, adc1 + 0x08, 4, 1 | (1 << 2)); // ADEN|ADSTART
        tick(&sys);
        let _ = sys.p.read(&sys, adc1 + 0x40, 4); // DR read clears any catch-up EOC from the ADEN tick
        let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
        // Silicon conv time = 15 ADC cycles x PRESC4 x APBdiv8 = 480.
        crate::system::INSTRUCTION_COUNT.fetch_add(400, Ordering::Relaxed);
        tick(&sys);
        let isr_early = sys.p.read(&sys, adc1 + 0x00, 4);
        crate::system::INSTRUCTION_COUNT.fetch_add(400, Ordering::Relaxed);
        tick(&sys);
        let isr_late = sys.p.read(&sys, adc1 + 0x00, 4);
        crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
        assert_eq!(isr_early & (1 << 2), 0, "H7 EOC must wait out PRESCxPPRE2-scaled conversion (ISR={isr_early:#x})");
        assert_ne!(isr_late & (1 << 2), 0, "H7 EOC sets once the scaled conversion elapses (ISR={isr_late:#x})");
    }
}

impl Peripheral for Adc {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn tick(&mut self, sys: &System) {
        if self.wb0_layout {
            if let Some(at) = self.wb0_pending_at {
                let now = crate::system::instruction_count();
                if now >= at {
                    self.wb0_pending_at = None;
                    self.wb0_store[2] &= !(1 << 1); // START_CONV self-clears
                    self.wb0_data = ((now ^ (now >> 13)) & 0xFFFF) as u32;
                    self.wb0_status |= 1; // EOC
                    if (self.wb0_store[1] >> 2) & 0xF != 0 {
                        self.wb0_status |= 1 << 3; // EOS (multi-rank sequence)
                    }
                    if self.wb0_store[20] & 1 != 0 { // IRQ_ENABLE.EOC
                        sys.p.nvic.borrow_mut().set_intr_pending(12); // ADC_IRQn (stm32wb09.h)
                    }
                }
            }
            return;
        }
        // Time-driven conversion completion (silicon converts whether
        // or not the guest reads CR2 — DMA-mode drivers never do).
        // ADON-gated; single-shot guests still complete on schedule.
        if self.cr2 & 1 != 0 {
            self.refresh_clk_div(sys);
            self.start_conversion(sys);
        }
        if self.new_layout {
            self.adcal_check();
        }
    }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        if self.wb0_layout { return self.wb0_read(offset); }
        if self.new_layout { return self.new_read(sys, offset); }
        match offset {
            0x00 => {
                // SR read clears STRT/JSTRT (start flags are edge
                // observations) but preserves the latched result flags
                // EOC/JEOC/AWD/OVR — those clear on their DR/JDR reads
                // (silicon: status clears via the conversion-data reads;
                // only the start strobes are SR-read-consumed).
                let sr = self.sr;
                self.sr &= !((1 << 4) | (1 << 3));
                sr
            }
            0x04 => self.cr1,
            0x08 => {
                if self.cr2 & 1 != 0 {
                    self.start_conversion(sys);
                }
                self.cr2
            }
            0x0C => self.smpr1,
            0x10 => self.smpr2,
            0x14..=0x20 => {
                let i = ((offset - 0x14) / 4) as usize;
                self.jofr.get(i).copied().unwrap_or(0)
            }
            0x24 => self.htr,
            0x28 => self.ltr,
            0x2C => self.sqr1,
            0x30 => self.sqr2,
            0x34 => self.sqr3,
            0x38 => self.jsqr,
            0x3C..=0x48 => {
                let i = ((offset - 0x3C) / 4) as usize;
                let v = self.jdr.get(i).copied().unwrap_or(0);
                // JDR read clears JEOC once the whole injected sequence
                // has been drained (silicon: JEOC clears when all JDRs
                // are read; JSTRT clears on the first). Track per-index:
                // clear JSTRT on JDR1, JEOC when the last sequence entry
                // is read.
                if i == 0 {
                    self.sr &= !(1 << 3); // JSTRT
                }
                let jl = ((self.jsqr >> 20) & 3) as usize;
                if i >= jl {
                    self.sr &= !(1 << 2); // JEOC
                }
                v
            }
            0x4C => {
                let dr = self.dr;
                // DR read clears EOC + OVR + AWD (silicon: a DR read
                // acknowledges the latched result flags; only the STRT/
                // JSTRT start strobes clear on an SR read).
                self.sr &= !((1 << 1) | (1 << 5) | 1);
                dr
            }
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if self.wb0_layout { self.wb0_write(offset, value); return; }
        if self.new_layout { self.new_write(sys, offset, value); return; }
        match offset {
            0x00 => {
                self.sr = value & 0x3F;
                self.fire_interrupts(sys);
            }
            0x04 => {
                self.cr1 = value & 0x7FFF_FFFF;
                self.fire_interrupts(sys);
            }
            0x08 => self.write_cr2_canon(value),
            0x0C => self.smpr1 = value,
            0x10 => self.smpr2 = value,
            0x14..=0x20 => {
                let i = ((offset - 0x14) / 4) as usize;
                if let Some(r) = self.jofr.get_mut(i) { *r = value & 0xFFF; }
            }
            0x24 => self.htr = value & 0xFFF,
            0x28 => self.ltr = value & 0xFFF,
            0x2C => self.sqr1 = value,
            0x30 => self.sqr2 = value,
            0x34 => self.sqr3 = value,
            0x38 => self.jsqr = value,
            0x3C..=0x48 => {}
            0x4C => {}
            _ => {}
        }
    }
}

impl AdcCommon {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // F407 SVD names it ADC_Common; the F429 Keil SVD calls the same
        // block C_ADC (same base 0x40012300, same CSR/CCR/CDR layout).
        // New-family maps split the commons per ADC pair with the
        // CSR@0/CCR@8/CDR@0xC/CDR2@0x10 seats: STM32F303 ADC1_2/ADC3_4
        // and STM32H7 ADC12_Common/ADC3_Common (SVD-verified seats).
        let (new_layout, pair3) = match name {
            "ADC_Common" | "ADCCommon" | "C_ADC" => (false, false),
            // "ADC123_Common" = STM32L432 ST-tool SVD spelling (single
            // common block, new-family CSR/CCR/CDR seats).
            "ADC1_2" | "ADC12_Common" | "ADC123_Common" => (true, false),
            // "ADC12" = U5/N6 SVD spelling of the pair common (SVD
            // peripheral base = ADC1+0x300; register offsets in those
            // SVDs are ADC1-relative (+0x300 CSR), so slot-relative
            // CSR@0/CCR@8/CDR@0xC matches the CMSIS guest addresses
            // (ADC12_COMMON_BASE = ADC1+0x300, CCR at +0x308)).
            // "ADCC" = H5 spelling (same base/seats, SVD offsets
            // already slot-relative).
            "ADC12" | "ADCC" => (true, false),
            "ADC3_4" | "ADC3_Common" | "ADC345_Common" => (true, true),
            _ => return None,
        };
        Some(Box::new(Self {
            ccr: 0, dual_pair: (0, 0, false), dual_g1: 0, dual_g2: 0,
            new_layout, pair3, new_cdr2: 0,
        }))
    }

    /// New-family common flip state (scope probe for the census pin).
    pub fn new_layout(&self) -> bool { self.new_layout }
    pub fn set_new_layout(&mut self, v: bool) { self.new_layout = v; }

    /// CSR bit positions for ADCn (n = 0/1/2): EOC at 1+8n, OVR at 5+8n.
    fn csr_bits(&self, sys: &System) -> u32 {
        // Read-only mirror of the per-ADC EOC/OVR flags: must NOT consume
        // them. Clearing happens only via the ADC's own SR/DR reads.
        // NOTE: this reads the stored flag WORD directly (sr_eoc/sr_ovr),
        // never the SR read arm (which clears SR) — an early version went
        // through the arm, so sampling CSR ate both EOCs and the dual CDR
        // latch could never hold across reads (caught by the mock's
        // one-sided-reconversion pin, not by review).
        let mut v = 0u32;
        if self.new_layout {
            // New-family commons: MST (= first ADC of the pair) at
            // bits 0.., SLV at +16 (G474 ADC12_Common/ADC345_Common
            // seat law; EOC@+2, OVR@+4 within each half).
            let names: &[&str] = if self.pair3 { &["ADC3", "ADC4", "ADC5"] } else { &["ADC1", "ADC2"] };
            for (i, nm) in names.iter().enumerate() {
                let base = if i == 0 { 0 } else { 16 };
                if let Some((eoc, ovr, _, _)) = Self::adc_snapshot(sys, nm) {
                    if eoc { v |= 1 << (base + 2); }
                    if ovr { v |= 1 << (base + 4); }
                }
            }
            return v;
        }
        for (i, nm) in ["ADC1", "ADC2", "ADC3"].iter().enumerate() {
            if let Some((eoc, ovr, _, _)) = Self::adc_snapshot(sys, nm) {
                if eoc {
                    v |= 1 << (1 + 8 * i);
                }
                if ovr {
                    v |= 1 << (5 + 8 * i);
                }
            }
        }
        v
    }

    /// CDR halves: low = ADC1.DR, high = ADC2.DR.
    /// Dual regular-simultaneous mode (CCR DUAL[4:0] = 0b00001/0b00010):
    /// when the common block is in a dual mode AND both ADC1+ADC2 have a
    /// conversion ready (EOC set), CDR latches the SIMULTANEOUS pair —
    /// both halves update on the same read (the silicon guarantee: the
    /// two halves are the same conversion instant). Outside dual mode
    /// (or with only one side ready) each half follows its own ADC live
    /// (the old behavior — kept verbatim for the non-dual path).
    /// `dual_latched` reports whether the last CDR read was a latched
    /// simultaneous pair (harness scope probe for the simultaneity).
    fn cdr_halves(sys: &System) -> u32 {
        let lo = Self::adc_snapshot(sys, "ADC1").map(|s| s.2 & 0xFFFF).unwrap_or(0);
        let hi = Self::adc_snapshot(sys, "ADC2").map(|s| s.2 & 0xFFFF).unwrap_or(0);
        lo | (hi << 16)
    }
}

impl Peripheral for AdcCommon {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        if self.new_layout {
            // New-family seats: CSR@0x00 CCR@0x08 CDR@0x0C CDR2@0x10.
            // CSR composes the MST/SLV status groups (EOC/OVR only —
            // the remaining new-family bits have no canonical source);
            // CDR reuses the canonical dual-latch discipline.
            return match offset {
                0x00 => {
                    let mut v = 0u32;
                    let (mst, slv) = if self.pair3 {
                        (Self::adc_snapshot(sys, "ADC3"), None)
                    } else {
                        (Self::adc_snapshot(sys, "ADC1"), Self::adc_snapshot(sys, "ADC2"))
                    };
                    if let Some((eoc, ovr, _, _)) = mst {
                        if eoc { v |= 1 << 2; }
                        if ovr { v |= 1 << 4; }
                    }
                    if let Some((eoc, ovr, _, _)) = slv {
                        if eoc { v |= 1 << 18; }
                        if ovr { v |= 1 << 20; }
                    }
                    v
                }
                0x08 => self.ccr,
                0x0C => {
                    if self.dual_mode() && Self::both_ready(sys) && {
                        let (g1, g2) = Self::adc_gens(sys);
                        g1 > self.dual_g1 && g2 > self.dual_g2
                    } {
                        let (lo, hi) = Self::peek_halves(sys);
                        let (g1, g2) = Self::adc_gens(sys);
                        self.dual_pair = (lo, hi, true);
                        self.dual_g1 = g1;
                        self.dual_g2 = g2;
                        (lo as u32) | ((hi as u32) << 16)
                    } else if self.dual_pair.2 && self.dual_mode() {
                        (self.dual_pair.0 as u32) | ((self.dual_pair.1 as u32) << 16)
                    } else {
                        self.dual_pair.2 = false;
                        Self::cdr_halves(sys)
                    }
                }
                0x10 => self.new_cdr2,
                _ => 0,
            };
        }
        match offset {
            // CSR mirrors the per-ADC EOC/OVR flags (read-only; the ADC's
            // own SR read clears them).
            0x00 => self.csr_bits(sys),
            0x04 => self.ccr,
            // CDR: dual-mode simultaneous latch when DUAL[4:0] is 1/2 and
            // both sides are conversion-ready; else live halves. The
            // latched pair is what makes "simultaneous" observable: two
            // back-to-back CDR reads return the SAME pair even if a new
            // conversion lands on one side between them (the latch only
            // refreshes when both sides are ready again). Sampling is a
            // peek (no DR read: that would clear EOC and eat the other
            // side's flag mid-sample, so the latch could never hold).
            0x08 => {
                if self.dual_mode() && Self::both_ready(sys) && {
                    let (g1, g2) = Self::adc_gens(sys);
                    g1 > self.dual_g1 && g2 > self.dual_g2
                } {
                    let (lo, hi) = Self::peek_halves(sys);
                    let (g1, g2) = Self::adc_gens(sys);
                    self.dual_pair = (lo, hi, true);
                    self.dual_g1 = g1;
                    self.dual_g2 = g2;
                    (lo as u32) | ((hi as u32) << 16)
                } else if self.dual_pair.2 && self.dual_mode() {
                    (self.dual_pair.0 as u32) | ((self.dual_pair.1 as u32) << 16)
                } else {
                    self.dual_pair.2 = false;
                    Self::cdr_halves(sys)
                }
            }
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        if self.new_layout {
            match offset {
                0x08 => { // CCR verbatim; mode change drops the CDR latch
                    let was_dual = self.dual_mode();
                    self.ccr = value;
                    if self.dual_mode() != was_dual {
                        self.dual_pair.2 = false;
                    }
                }
                0x10 => self.new_cdr2 = value,
                _ => {}
            }
            return;
        }
        match offset {
            // CSR is read-only (flags clear via the ADC's own SR).
            // CCR: leaving/entering a dual mode drops the latch (fresh
            // pair required after a mode change — silicon re-arms).
            0x04 => {
                let was_dual = self.dual_mode();
                self.ccr = value & 0x00FF_FFFF;
                if self.dual_mode() != was_dual {
                    self.dual_pair.2 = false;
                }
            }
            _ => {}
        }
    }
}
