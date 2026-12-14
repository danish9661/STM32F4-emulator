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
            let mut b = slot.peripheral.borrow_mut();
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
    /// SVD IRQ override (from_svd, LPTIM/TIM pattern): 0 = name
    /// default (ADC3 = 47 everywhere except H7 = 127).
    irq_override: i32,
    new_store: std::collections::HashMap<u32, u32>,
    new_cr_extra: u32,
    new_ier_extra: u32,
    new_cfgr_extra: u32,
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
            irq_override: 0,
            new_store: std::collections::HashMap::new(),
            new_cr_extra: 0,
            new_ier_extra: 0,
            new_cfgr_extra: 0,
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
        let ccr = sys.p.read(sys, 0x4001_2304, 4);
        let presc: u64 = match (ccr >> 16) & 3 { 0 => 2, 1 => 4, 2 => 6, _ => 8 };
        let cfgr = sys.p.read(sys, 0x4002_3808, 4);
        let ppre2: u64 = match (cfgr >> 13) & 7 { 0 | 1 => 1, 4 => 2, 5 => 4, 6 => 8, _ => 16 };
        self.clk_div = presc * ppre2;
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
                // channels, JSQ4..JSQ1 fields, converted JSQ1-first.
                let jl = ((self.jsqr >> 20) & 3) + 1;
                let fields = [self.jsqr & 0x1F, (self.jsqr >> 5) & 0x1F,
                              (self.jsqr >> 10) & 0x1F, (self.jsqr >> 15) & 0x1F];
                let conv_cycles = 15 + 12; // default sample time + 12
                if jelapsed >= conv_cycles as u64 * self.adc_clk_div(sys) {
                    for i in 0..jl as usize {
                        let ch = fields[i] & 0x1F;
                        let v = adc_get_override(&self.name, ch).unwrap_or_else(|| match ch {
                            16 | 17 => 1200 + (adc_rand() % 50),
                            18 => 1500,
                            _ => adc_rand() % 4096,
                        }) & 0xFFF;
                        // JDR holds sample + JOFRx offset (signed add,
                        // clamped to 12-bit range — RM0090 §11.5.3).
                        let off = (self.jofr[i] & 0xFFF) as i32;
                        let jv = ((v as i32 + off).clamp(0, 0xFFF)) as u32;
                        self.jdr[i] = if self.cr2 & (1 << 11) != 0 { (jv & 0xFFF) << 4 } else { jv };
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
                v |= ((self.cr2 >> 12) & 0xF) << 5;                // EXTSEL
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

    // Injected group: JSWSTART edge runs the JL-length sequence from
    // JSQ1-first, JDR holds sample+JOFR offset, JSTRT+JEOC latch; JDR
    // reads clear JSTRT (first) / JEOC (last); ALIGN shifts JDR too.
    #[test]
    fn injected_group_runs_jsqr_sequence() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        adc_set_override("ADC1", 7, 0xABC);
        adc_set_override("ADC1", 8, 0x123);
        adc.write(&sys, 0x38, (1 << 20) | (8 << 5) | 7); // JL=1: JSQ2=8, JSQ1=7
        adc.write(&sys, 0x14, 16); // JOFR1 = +16
        adc.write(&sys, 0x08, (1 << 22) | 1); // JSWSTART edge
        INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
        adc.read(&sys, 0x08);
        assert_eq!(adc.read(&sys, 0x3C), 0xACC, "JDR1 = sample + offset");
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
        adc.write(&sys, 0x38, 7); // JL=0: single channel JSQ1=7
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

    // JAWDEN-only watchdog watches injected conversions (and an
    // AWDEN-only watchdog ignores them).
    #[test]
    fn injected_watchdog_needs_jawden() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Adc::new("ADC1").unwrap();
        let adc = boxed.as_any_mut().downcast_mut::<Adc>().unwrap();
        adc_set_override("ADC1", 7, 3000);
        adc.write(&sys, 0x38, 7);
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
        adc2.write(&sys, 0x38, 7);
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
}

impl Peripheral for Adc {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn tick(&mut self, sys: &System) {
        // Time-driven conversion completion (silicon converts whether
        // or not the guest reads CR2 — DMA-mode drivers never do).
        // ADON-gated; single-shot guests still complete on schedule.
        if self.cr2 & 1 != 0 {
            self.refresh_clk_div(sys);
            self.start_conversion(sys);
        }
    }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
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
