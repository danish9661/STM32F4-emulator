use crate::system::{System, instruction_count};
use super::Peripheral;

fn tim_irq(name: &str) -> Option<i32> {
    match name {
        "TIM1" => Some(24), "TIM2" => Some(28), "TIM3" => Some(29),
        "TIM4" => Some(30), "TIM5" => Some(50), "TIM6" => Some(54),
        "TIM7" => Some(55), "TIM8" => Some(44), "TIM9" => Some(24),
        "TIM10" => Some(25), "TIM11" => Some(26), "TIM12" => Some(43),
        "TIM13" => Some(44), "TIM14" => Some(45),
        // WB55 (SVD interrupt list): TIM17 shares TIM1_TRG_COM_TIM17
        // (26, named in the SVD); TIM16 shares the TIM1_UP vector (25)
        // — the WB SVD names that line TIM1_UP without the TIM16
        // suffix, but the WB55 family vector assignment (TIM1_UP_TIM16)
        // is 25. No F4/F746 SVD defines TIM16/TIM17, so no map collides.
        "TIM16" => Some(25), "TIM17" => Some(26),
        // G474 (stm32g474.svd): TIM15 shares the TIM1_BRK_TIM15 vector
        // (24 — the same seat the TIM1 model already pends on); TIM20
        // is a third advanced timer (TIM20_UP = 78).
        "TIM15" => Some(24), "TIM20" => Some(78),
        // STM32N657 TIM18 (SVD interrupt 135; TIM-family override in
        // mod.rs re-asserts from the map).
        "TIM18" => Some(135),
        _ => None,
    }
}

/// Counter width. On the STM32F407 only TIM2 and TIM5 are 32-bit
/// (RM0090 §17 "TIM2 to TIM5" — TIM2/TIM5 have 32-bit counters, TIM3/TIM4
/// are 16-bit); every other timer is 16-bit.  This governs CNT, ARR and the
/// capture/compare registers together — they are all the same width as the
/// counter, so masking them differently is always a bug.
fn counter_mask(name: &str) -> u32 {
    match name {
        "TIM2" | "TIM5" => 0xFFFF_FFFF,
        _ => 0xFFFF,
    }
}

pub struct Timer {
    cr1: u32,
    cr2: u32,
    smcr: u32,
    dier: u32,
    sr: u32,
    ccmr1: u32,
    ccmr2: u32,
    ccer: u32,
    cnt: u32,
    psc: u32,
    arr: u32,
    ccr: [u32; 4],
    rcr: u32,
    dcr: u32,
    dmar: u32,
    or_: u32,
    // Extended
    ccmr3: u32,
    ccr5: u32,
    ccr6: u32,
    /// Break-and-dead-time register (TIM1/TIM8 only, offset 0x44):
    /// MOE (bit 15) gates the OC outputs, AOE (bit 14) re-arms MOE on
    /// the next update event, BKE/BKP (bits 12/13) enable the break
    /// input + polarity, OSSR/OSSI (bits 11/10) the off-state modes,
    /// LOCK (bits 9:8) write-protection, DTG (bits 7:0) dead-time.
    /// Stored on every timer; honored only by TIM1/TIM8 (the only
    /// timers with complementary outputs — silicon has no BDTR
    /// elsewhere, and the SVD gives the other timers no 0x44 slot).
    bdtr: u32,
    /// Repetition counter (TIM1/TIM8 only, RCR offset 0x30): the update
    /// event (UIF + TRGO + DMA) fires only each (RCR+1)-th overflow.
    /// Stored on every timer, honored on TIM1/TIM8 like BDTR.
    rcr_shadow: u32,
    /// Live down-counter for the repetition window (counts overflows
    /// remaining before the next update event).
    rep_count: u32,
    pwm_duty: [u32; 4],
    /// OCxREF state for the stateful compare modes (frozen / active-on-
    /// match / inactive-on-match / toggle): flipped by the advance()
    /// match arm, read by the pin-level publisher. PWM/force modes
    /// derive their level combinationally from CNT instead.
    oc_ref: [bool; 4],
    /// Dead-time edge stamps for the stateful/force OC modes: elapsed
    /// counter ticks (tick_total domain, tDTS/prescaler) of the last
    /// OCxREF rise/fall, plus the last published ref level. PWM modes
    /// derive the same distance analytically from CNT (post_dt_refs);
    /// these stamps cover the modes with no CNT-anchored edge.
    dt_rise_tick: [u64; 4],
    dt_fall_tick: [u64; 4],
    prev_ref: [bool; 4],
    /// Total elapsed counter ticks since construction (accumulated in
    /// advance() even with CEN=0 — the dead-time generator runs on
    /// the timer input clock, not the counter enable).
    tick_total: u64,
    last_tick: u64,
    /// TRGO update/resets pulses emitted (MMS 0/2, pulse_trgo) since
    /// construction. Consumer: HRTIM burst-clock/trigger sampling
    /// (RM0440 Table 225/226: tim17_trgo clocks, tim7_trgo triggers) —
    /// the internal trigger bus fan-out only reaches slave TIMs.
    trgo_pulses: u64,
    irq_num: i32,
    name: String,
}

impl Timer {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        tim_irq(name).map(|irq| {
            Box::new(Self {
                cr1: 0, cr2: 0, smcr: 0, dier: 0, sr: 0,
                ccmr1: 0, ccmr2: 0, ccer: 0, cnt: 0, psc: 0,
                // Free-running by default, but only as wide as the counter
                // actually is (0xFFFF on the 16-bit timers).
                arr: counter_mask(name),
                ccr: [0; 4], rcr: 0, dcr: 0, dmar: 0, or_: 0,
                ccmr3: 0, ccr5: 0, ccr6: 0, bdtr: 0, rcr_shadow: 0,
                rep_count: 0, pwm_duty: [0; 4], oc_ref: [false; 4],
                dt_rise_tick: [0; 4], dt_fall_tick: [0; 4], prev_ref: [false; 4],
                tick_total: 0,
                trgo_pulses: 0,
                last_tick: instruction_count(),
                irq_num: irq,
                name: name.to_string(),
            }) as Box<dyn Peripheral>
        })
    }

    /// Any update/compare IRQ armed (CEN + UIE/CCxIE) — TB latch
    /// deliverability snapshot input (§332).
    pub(crate) fn any_irq_armed(&self) -> bool {
        self.cr1 & 1 != 0 && self.dier & 0x1F != 0
    }

    fn prescaler(&self) -> u64 {
        // Silicon law (RM0090 §18.4.1): the counter clocks at fCK/(PSC+1).
        // (Was max(PSC,1) — off by one for every PSC>0; the PWM period
        // probe at line ~345 and the JS buzzer/Pwm probes already used
        // PSC+1, so advance() disagreed with every probe.)
        self.psc as u64 + 1
    }

    /// Master-mode trigger output level (CR2 MMS[6:4]): the TRGO signal this
    /// timer broadcasts on the internal trigger bus. Only the level-sensitive
    /// selections are modeled: 0 = reset (UG bit / counter reset — pulsed on
    /// update events), 1 = enable (CNT running), 2 = update (pulsed on every
    /// update event: overflow/underflow + UG). Compare-pulse / OCxREF
    /// selections (3-7) need edge-precise waveform timing the
    /// instruction-count clock cannot provide honestly — they read back via
    /// CR2 but never assert TRGO (documented, not silent).
    fn trgo_level(&self) -> bool {
        match (self.cr2 >> 4) & 0x7 {
            1 => self.cr1 & 1 != 0, // enable: level while running
            _ => false,             // reset/update are pulsed in advance()
        }
    }

    /// Pulse TRGO on an update event (overflow/underflow/UG) when MMS
    /// selects reset (0) or update (2). Routes to every slave timer whose
    /// SMCR TS points at this master (ITR mapping below), which then applies
    /// its own SMS mode (reset / gated / trigger). Deferred through the
    /// system queue: advance() runs with the master's slot borrow held
    /// (tick() borrows each slot in turn), so routing directly would
    /// double-borrow. The queue drains at the END of the system tick, after
    /// all slots are released (see WasmSystem::tick).
    fn pulse_trgo_n(&mut self, sys: &System, fires: u64) {
        match (self.cr2 >> 4) & 0x7 {
            0 | 2 => {}
            _ => return,
        }
        self.trgo_pulses += fires;
        sys.queue_trigger_bulk(self.name.clone(), fires.min(u32::MAX as u64) as u32);
    }

    /// OCxREF level in the reference domain (before polarity/MOE) —
    /// pub(crate) seam for HRTIM burst-clock sampling of tim16_oc1 /
    /// tim17_oc1 (RM0440 Table 225). Same level publish_pins uses.
    pub(crate) fn oc_ref_level_pub(&self, ch: usize) -> bool {
        self.oc_ref_level(ch)
    }

    /// TRGO pulses emitted so far (MMS 0/2 update/reset selections).
    pub(crate) fn trgo_pulses(&self) -> u64 {
        self.trgo_pulses
    }

    /// Level form of the TRGO signal for the level selections of CR2
    /// MMS[6:4] (RM0090/RM0440 CR2 table: 001 enable, 100 OC1REF,
    /// 101 OC2REF, 110 OC3REF, 111 OC4REF). MMS 0/2 are the counted
    /// pulses (trgo_pulses); MMS 3 (compare pulse) stays unasserted,
    /// the pre-existing TRGO compare-pulse limit. pub(crate) seam for
    /// HRTIM tim17_trgo burst clocks / tim7_trgo OCHPEV triggers,
    /// which sample this level + the pulse counter at tick-batch
    /// granularity (the cross-timer-capture simplification class).
    pub(crate) fn trgo_signal_level(&self) -> bool {
        match (self.cr2 >> 4) & 0x7 {
            1 => self.cr1 & 1 != 0,
            4 => self.oc_ref_level(0),
            5 => self.oc_ref_level(1),
            6 => self.oc_ref_level(2),
            7 => self.oc_ref_level(3),
            _ => false,
        }
    }

    /// ITR mapping: which master drives ITRx of `slave` (RM0090 tables
    /// 40/41/43/45 — TIM1/8 row shown; TIM2-5/6-7 share the same shape).
    /// Returns the master name for TS value 0-3, None for external/ETRF.
    fn itr_master(slave: &str, ts: u32) -> Option<&'static str> {
        match slave {
            "TIM1" => match ts { 0 => Some("TIM5"), 1 => Some("TIM2"), 2 => Some("TIM3"), 3 => Some("TIM4"), _ => None },
            "TIM8" => match ts { 0 => Some("TIM1"), 1 => Some("TIM2"), 2 => Some("TIM4"), 3 => Some("TIM5"), _ => None },
            "TIM2" => match ts { 0 => Some("TIM1"), 1 => Some("TIM2"), 2 => Some("TIM3"), 3 => Some("TIM4"), _ => None },
            "TIM3" => match ts { 0 => Some("TIM1"), 1 => Some("TIM2"), 2 => Some("TIM5"), 3 => Some("TIM4"), _ => None },
            "TIM4" => match ts { 0 => Some("TIM1"), 1 => Some("TIM2"), 2 => Some("TIM3"), 3 => Some("TIM4"), _ => None },
            "TIM5" => match ts { 0 => Some("TIM2"), 1 => Some("TIM3"), 2 => Some("TIM4"), 3 => Some("TIM1"), _ => None },
            _ => None,
        }
    }

    /// Apply one master's TRGO pulse to one slave per the slave's SMS mode:
    /// 0 (disabled) = ignore; 4 (reset) = CNT=0 + UIF; 5 (gated) = enable
    /// counting while TRGO level holds; 6 (trigger) = start counting
    /// (CEN=1). Modes 1-3/7 (encoder/OC/reset-variants) are not modeled.
    /// pub(crate): called by the free route_trgo fan-out (same module).
    pub(crate) fn route_trigger_pub(sys: &System, master: &str, slave: &str) {
        Self::route_trigger(sys, master, slave);
    }

    fn route_trigger(sys: &System, master: &str, slave: &str) {
        for slot in &sys.p.peripherals {
            let mut b = slot.peripheral.borrow_mut();
            let Some(t) = b.as_any_mut().downcast_mut::<Timer>() else { continue };
            if t.name != slave {
                continue;
            }
            let sms = t.smcr & 0x7;
            let ts = (t.smcr >> 4) & 0x7;
            if sms == 0 || ts > 3 {
                return;
            }
            if Self::itr_master(slave, ts) != Some(master) {
                return;
            }
            match sms {
                4 => {
                    // Reset mode: counter reset + update flag (no IRQ unless
                    // UIE set — same path as generate_update).
                    t.cnt = 0;
                    t.sr |= 1;
                    if t.dier & 1 != 0 {
                        t.pend(sys, 0);
                    }
                }
                5 => {
                    // Gated mode: run while the master's TRGO level holds.
                    // The pulse call itself proves the level was asserted at
                    // least now; enable counting (CEN=1) so subsequent
                    // advance() ticks count, matching the "run while high"
                    // observable for a pulsed master.
                    t.cr1 |= 1;
                }
                6 => {
                    // Trigger mode: start the counter.
                    if t.cr1 & 1 == 0 {
                        t.cr1 |= 1;
                        t.cnt = 0;
                    }
                }
                _ => {}
            }
            return;
        }
    }
}

/// Fan one master's queued TRGO pulse out to every slaved timer.
/// Called from WasmSystem::tick via drain_triggers, with no slot
/// borrows held. Free function (not a method): the routing helpers live
/// in `impl Timer` taking &mut self borrows, which is exactly what the
/// deferred drain avoids holding.
pub(crate) fn route_trgo(sys: &System, master: &str, count: u32) {
    // Slave routing is final-state equivalent under repetition (reset
    // re-zeroes, gated/trigger only arm once), so one fan-out per
    // drained batch suffices; DAC triggers are per-pulse and loop.
    for slave in ["TIM1", "TIM2", "TIM3", "TIM4", "TIM5", "TIM6", "TIM7", "TIM8"] {
        if slave != master {
            Timer::route_trigger_pub(sys, master, slave);
        }
    }
    // DAC trigger inputs (RM0090 DAC_CR TSEL): TIM6=0, TIM8=1, TIM7=2,
    // TIM5=3, TIM2=4, TIM4=5. The CubeF4 DAC_SignalsGeneration example
    // runs entirely on TIM6 TRGO (triangle + escalator DMA); without
    // this fan-out DOR never loads under TEN.
    let dac_src = match master {
        "TIM6" => 0, "TIM8" => 1, "TIM7" => 2, "TIM5" => 3, "TIM2" => 4, "TIM4" => 5,
        _ => return,
    };
    for _ in 0..count {
        sys.p.dac_hw_trigger_routed(1, dac_src);
        sys.p.dac_hw_trigger_routed(2, dac_src);
    }
}

impl Timer {
    fn elapsed_ticks(&self) -> u64 {
        let now = instruction_count();
        let delta = now.wrapping_sub(self.last_tick);
        delta / self.prescaler()
    }

    pub(crate) fn advance(&mut self, sys: &System) {
        // Partition-invariant bulk advance (§328): end state identical
        // for any splitting of elapsed time — prescaler remainder stays
        // in last_tick (only whole prescaler quanta consumed), and
        // counter/wrap/compare/repetition arithmetic below is
        // closed-form. The old per-tick loop capped at 100 ticks/call
        // and re-anchored last_tick, discarding the rest.
        let psc = self.prescaler();
        let delta = instruction_count().wrapping_sub(self.last_tick);
        let ticks = delta / psc;
        if ticks == 0 { return; }
        self.last_tick = self.last_tick.wrapping_add(ticks * psc);
        let tick_base = self.tick_total;
        self.tick_total += ticks;

        let enabled = self.cr1 & 1;
        if enabled == 0 { return; }
        // DBGMCU freeze: while a debugger holds the core and this timer's
        // APBx freeze bit is set, the counter neither advances nor fires
        // (RM0090 §38.16). Wall time still passes (last_tick re-anchored
        // above), so no catch-up burst fires on resume.
        if crate::peripherals::dbgmcu::dbgmcu_frozen(sys, &self.name) {
            return;
        }
        // Encoder modes (SMS=001/010/011): the counter advances ONLY on
        // TI1/TI2 pin edges. Harness = the quadrature source: each call to
        // `encoder_step` advances (or retreats) the counter by one step,
        // honoring SMS direction gating (mode 1 = TI1 only, mode 2 = TI2
        // only, mode 3 = both) and the CCER TI1P/TI2P polarity (inverted
        // edge counts down in mode 3; in x1 modes polarity selects which
        // physical edge steps). With no steps the counter holds at
        // whatever the guest wrote (slave-mode reset/trigger routing
        // below still applies; only the free-running time-base is
        // suppressed). (RM0090 §18.3.3.)
        if (self.smcr & 0x7) >= 1 && (self.smcr & 0x7) <= 3 {
            return;
        }

        let dir = (self.cr1 >> 4) & 1;
        let cms = (self.cr1 >> 5) & 0x3;
        // Closed-form bulk counting (§328): reproduces the former
        // per-tick loop's end state for any tick count and any
        // partitioning. Center-aligned keeps the up-count
        // simplification. Steps are 1-indexed within this call;
        // absolute stamps are tick_base + step. OPM quirk preserved:
        // CEN self-clears at the first effective update but this call
        // keeps counting (the loop never rechecked CEN).
        let down = cms == 0 && dir == 1;
        let period = self.arr as u64 + 1;
        let cnt0 = self.cnt as u64;
        let oc_gated = self.is_advanced() && self.bdtr & (1 << 15) == 0;
        // Per-channel match segments (first_abs_step, count, period),
        // at most 2 (transient + periodic orbit).
        let mut ch_segs: [[(u64, u64, u64); 2]; 4] = [[(0, 0, 0); 2]; 4];
        let mut ch_nseg = [0usize; 4];
        let mut ch_count = [0u64; 4];
        let mut ch_last = [0u64; 4];
        let mut add_seg = |ch: usize, first: u64, count: u64, per: u64,
                           segs: &mut [[(u64, u64, u64); 2]; 4],
                           nseg: &mut [usize; 4], tot: &mut [u64; 4], last: &mut [u64; 4]| {
            if count == 0 { return; }
            let i = nseg[ch];
            if i < 2 { segs[ch][i] = (first, count, per); nseg[ch] += 1; }
            tot[ch] += count;
            last[ch] = first + (count - 1) * per;
        };
        let mut wraps: u64 = 0;
        let mut newcnt: u32 = self.cnt;
        if !down {
            // Up: orbit [0..=ARR]; a guest-written CNT >= period wraps
            // on the first step, then periodic from 0.
            let (mut off, mut rem, mut cstart) = (0u64, ticks, cnt0);
            if cnt0 >= period {
                wraps += 1;
                for ch in 0..4 {
                    if !oc_gated && self.ccs(ch) == 0 && self.ccr[ch] as u64 == 0 {
                        add_seg(ch, 1, 1, period, &mut ch_segs, &mut ch_nseg, &mut ch_count, &mut ch_last);
                    }
                }
                off = 1; rem -= 1; cstart = 0;
            }
            wraps += (cstart + rem) / period;
            newcnt = ((cstart + rem) % period) as u32;
            for ch in 0..4 {
                if oc_gated || self.ccs(ch) != 0 { continue; }
                let ccr = self.ccr[ch] as u64;
                if ccr >= period { continue; }
                let mut first = (ccr + period - cstart) % period;
                if first == 0 { first = period; }
                if first <= rem {
                    let count = 1 + (rem - first) / period;
                    add_seg(ch, off + first, count, period, &mut ch_segs, &mut ch_nseg, &mut ch_count, &mut ch_last);
                }
            }
        } else {
            // Down: transient descent from a guest-written CNT above
            // ARR (wrap at step cnt0+1 onto ARR), then periodic orbit.
            let (mut off, mut rem, mut cstart) = (0u64, ticks, cnt0);
            if cnt0 >= period {
                let tw = cnt0 + 1; // transient length incl. wrap step
                if ticks >= tw {
                    wraps += 1;
                    for ch in 0..4 {
                        if oc_gated || self.ccs(ch) != 0 { continue; }
                        let ccr = self.ccr[ch] as u64;
                        if ccr < cnt0 {
                            let s = cnt0 - ccr;
                            add_seg(ch, s, 1, period, &mut ch_segs, &mut ch_nseg, &mut ch_count, &mut ch_last);
                        }
                        if ccr == self.arr as u64 {
                            add_seg(ch, tw, 1, period, &mut ch_segs, &mut ch_nseg, &mut ch_count, &mut ch_last);
                        }
                    }
                    off = tw; rem = ticks - tw; cstart = self.arr as u64;
                    newcnt = self.arr; // rem==0: periodic segment skipped, cnt==ARR after wrap step
                } else {
                    // Entirely inside the transient descent.
                    newcnt = (cnt0 - ticks) as u32;
                    for ch in 0..4 {
                        if oc_gated || self.ccs(ch) != 0 { continue; }
                        let ccr = self.ccr[ch] as u64;
                        if ccr < cnt0 {
                            let s = cnt0 - ccr;
                            if s <= ticks {
                                add_seg(ch, s, 1, period, &mut ch_segs, &mut ch_nseg, &mut ch_count, &mut ch_last);
                            }
                        }
                    }
                    // (newcnt set; skip periodic segment below)
                    rem = 0; cstart = 0; off = 0;
                    // fall through with rem==0 periodic no-op
                    newcnt = (cnt0 - ticks) as u32;
                }
            }
            if cnt0 < period || ticks > cnt0 + 1 {
                // Periodic down-orbit segment [off, off+rem) from cstart.
                let firstw = { let f = (cstart + 1) % period; if f == 0 { period } else { f } };
                if firstw <= rem { wraps += 1 + (rem - firstw) / period; }
                newcnt = (((cstart as i128) - (rem as i128)).rem_euclid(period as i128)) as u32;
                for ch in 0..4 {
                    if oc_gated || self.ccs(ch) != 0 { continue; }
                    let ccr = self.ccr[ch] as u64;
                    if ccr >= period { continue; }
                    let mut first = (cstart + period - ccr) % period;
                    if first == 0 { first = period; }
                    if first <= rem {
                        let count = 1 + (rem - first) / period;
                        add_seg(ch, off + first, count, period, &mut ch_segs, &mut ch_nseg, &mut ch_count, &mut ch_last);
                    }
                }
            }
        }
        self.cnt = newcnt;
        // Effective update fires through the repetition counter
        // (advanced timers): overflows 1..=wraps, fire at indices
        // rep0+1, rep0+1+(rcr+1), ... (update_event semantics).
        let cr = self.rcr_shadow as u64;
        let (fires, rep_final) = if self.is_advanced() && cr != 0 {
            let r0 = self.rep_count as u64;
            let per = cr + 1;
            if wraps == 0 {
                (0, self.rep_count)
            } else if wraps > r0 {
                let f = 1 + (wraps - 1 - r0) / per;
                let last_i = (r0 + 1) + (f - 1) * per;
                (f, (cr - (wraps - last_i)) as u32)
            } else {
                (0, (r0 - wraps) as u32)
            }
        } else {
            (wraps, self.rep_count)
        };
        self.rep_count = rep_final;
        if fires > 0 {
            self.sr |= 1; // UIF
            if self.cr1 & (1 << 3) != 0 { self.cr1 &= !1; } // OPM self-clear
            if self.is_advanced() && self.bdtr & (1 << 14) != 0 { self.bdtr |= 1 << 15; } // AOE re-arm
            if self.dier & 1 != 0 { self.pend(sys, 0); }
            self.pulse_trgo_n(sys, fires);
        }
        // Compare-match flags, pends, OCxREF stamps.
        for ch in 0..4 {
            let m = ch_count[ch];
            if m == 0 { continue; }
            self.sr |= 1 << (1 + ch); // CC1IF-CC4IF
            if (self.dier >> (1 + ch)) & 1 != 0 {
                self.pend(sys, 3);
            }
            let last_stamp = tick_base + ch_last[ch];
            match self.oc_mode(ch) {
                1 => {
                    self.oc_ref[ch] = true;
                    self.dt_rise_tick[ch] = last_stamp;
                    self.prev_ref[ch] = true;
                }
                2 => {
                    self.oc_ref[ch] = false;
                    self.dt_fall_tick[ch] = last_stamp;
                    self.prev_ref[ch] = false;
                }
                3 => {
                    let ref0 = self.oc_ref[ch];
                    let fin = ref0 ^ (m & 1 == 1);
                    // Absolute step of global match index k (1-based).
                    let step_of = |k: u64| -> u64 {
                        let mut acc = 0u64;
                        for si in 0..ch_nseg[ch] {
                            let (f, c, p) = ch_segs[ch][si];
                            if k <= acc + c { return f + (k - acc - 1) * p; }
                            acc += c;
                        }
                        ch_last[ch]
                    };
                    // Largest match index with given parity: rise at
                    // post-flip true (k odd iff !ref0), fall at post-flip
                    // false (k odd iff ref0).
                    let last_with_parity = |want_odd: bool| -> u64 {
                        let mut k = m;
                        while k >= 1 && ((k & 1 == 1) != want_odd) { k -= 1; }
                        k
                    };
                    let kr = last_with_parity(!ref0);
                    let kf = last_with_parity(ref0);
                    if kr >= 1 { self.dt_rise_tick[ch] = tick_base + step_of(kr); }
                    if kf >= 1 { self.dt_fall_tick[ch] = tick_base + step_of(kf); }
                    self.oc_ref[ch] = fin;
                    self.prev_ref[ch] = fin;
                }
                _ => {}
            }
        }

        // Update PWM duty based on CCR/ARR. u64 math: ARR==0xFFFFFFFF
        // (reset default on 32-bit timers, or a transient config window with
        // CC already enabled) would otherwise make (arr+1) wrap to zero and
        // trap, and CCR*100 can overflow u32 for large CCR values. A full-
        // range period yields ~0% duty, which is the honest answer.
        for ch in 0..4 {
            if self.ccer & (1 << (ch * 4)) != 0 && self.arr > 0 {
                // Dead-time narrows the main active pulse (CCxNE only;
                // identical to raw CCR duty otherwise).
                let eff_ccr = if self.dead_time_applies(ch) {
                    (self.ccr[ch] as u64).saturating_sub(self.dead_counter_ticks())
                } else {
                    self.ccr[ch] as u64
                };
                self.pwm_duty[ch] = ((eff_ccr * 100) / ((self.arr as u64) + 1)) as u32;
            }
        }
        self.publish_pins();
    }

    /// Instruction stamp of the next IRQ-enabled timer event (wrap /
    /// compare) at/after the last advance boundary, or u64::MAX when
    /// none is armed (disabled / encoder / frozen / all DIER bits
    /// clear). Mirrors advance()'s bulk segment math (§328); the CPU
    /// loop wakes timers when instruction_count reaches this stamp.
    pub(crate) fn next_due_stamp(&self, sys: &System) -> u64 {
        if self.cr1 & 1 == 0 { return u64::MAX; }
        if (self.smcr & 0x7) >= 1 && (self.smcr & 0x7) <= 3 { return u64::MAX; }
        if crate::peripherals::dbgmcu::dbgmcu_frozen(sys, &self.name) { return u64::MAX; }
        let psc = self.prescaler();
        let period = self.arr as u64 + 1;
        let cnt0 = self.cnt as u64;
        let down = (self.cr1 >> 5) & 0x3 == 0 && (self.cr1 >> 4) & 1 == 1;
        let oc_gated = self.is_advanced() && self.bdtr & (1 << 15) == 0;
        let mut best: u64 = u64::MAX;
        let mut consider = |steps: u64, best: &mut u64| {
            let due = self.last_tick.wrapping_add(steps.saturating_mul(psc));
            if due < *best { *best = due; }
        };
        if !down {
            // Visit sequence v(s) = (base+s) mod period, base clamped
            // for guest-written CNT >= period (first step wraps).
            let base = cnt0.min(period - 1);
            let first_of = |ccr: u64| -> Option<u64> {
                if ccr >= period { return None; }
                let f = (ccr + period - base) % period;
                Some(if f == 0 { period } else { f })
            };
            if self.dier & 1 != 0 {
                if let Some(wf) = first_of(0) {
                    let steps = if self.is_advanced() && self.rcr_shadow != 0 {
                        wf + self.rep_count as u64 * period
                    } else { wf };
                    consider(steps, &mut best);
                }
            }
            for ch in 0..4 {
                if (self.dier >> (1 + ch)) & 1 == 0 || oc_gated || self.ccs(ch) != 0 { continue; }
                if let Some(s) = first_of(self.ccr[ch] as u64) { consider(s, &mut best); }
            }
        } else if cnt0 >= period {
            // Transient descent then periodic orbit from ARR.
            if self.dier & 1 != 0 {
                let wf = if self.is_advanced() && self.rcr_shadow != 0 {
                    cnt0 + 1 + self.rep_count as u64 * period
                } else { cnt0 + 1 };
                consider(wf, &mut best);
            }
            for ch in 0..4 {
                if (self.dier >> (1 + ch)) & 1 == 0 || oc_gated || self.ccs(ch) != 0 { continue; }
                let ccr = self.ccr[ch] as u64;
                if ccr < cnt0 {
                    consider(cnt0 - ccr, &mut best);
                } else if ccr == self.arr as u64 {
                    consider(cnt0 + 1, &mut best);
                }
            }
        } else {
            let first_of = |ccr: u64| -> Option<u64> {
                if ccr >= period { return None; }
                let f = (cnt0 + period - ccr) % period;
                Some(if f == 0 { period } else { f })
            };
            if self.dier & 1 != 0 {
                // First wrap step: s = cnt0+1 (mod period).
                let wf = { let f = (cnt0 + 1) % period; if f == 0 { period } else { f } };
                let steps = if self.is_advanced() && self.rcr_shadow != 0 {
                    wf + self.rep_count as u64 * period
                } else { wf };
                consider(steps, &mut best);
            }
            for ch in 0..4 {
                if (self.dier >> (1 + ch)) & 1 == 0 || oc_gated || self.ccs(ch) != 0 { continue; }
                if let Some(s) = first_of(self.ccr[ch] as u64) { consider(s, &mut best); }
            }
        }
        best
    }

    /// Output-compare mode of channel `ch` (OCxM 3-bit field from
    /// CCMR1/CCMR2: 0 frozen, 1 active-on-match, 2 inactive-on-match,
    /// 3 toggle, 4 force-inactive, 5 force-active, 6/7 PWM mode 1/2).
    /// Servo/printer firmware lives in PWM mode 1/2; toggle/force modes
    /// are the stepper-pulse shapes. Scope probe for the mode contract.
    pub fn oc_mode(&self, ch: usize) -> u32 {
        if ch > 3 {
            return 0;
        }
        let ccmr = if ch < 2 { self.ccmr1 } else { self.ccmr2 };
        let shift = if ch % 2 == 0 { 4 } else { 12 };
        (ccmr >> shift) & 7
    }

    /// Dead-time decode (BDTR DTG[7:0], RM0090 §17.5): the insertion
    /// delay in tDTS units (timer input-clock periods). Ranges:
    /// 0xxxxxxx → DTG·tDTS; 10xxxxxx → (64+DTG[5:0])·tDTS;
    /// 110xxxxx → (32+DTG[4:0])·2·tDTS; 111xxxxx → (32+DTG[4:0])·8·tDTS.
    /// Advanced timers only (TIM1/TIM8 have the DTG register).
    pub fn dead_time_ticks(&self) -> u64 {
        if !self.is_advanced() {
            return 0;
        }
        let dtg = (self.bdtr & 0xFF) as u64;
        match dtg {
            0x00..=0x7F => dtg,
            0x80..=0xBF => 64 + (dtg & 0x3F),
            0xC0..=0xDF => (32 + (dtg & 0x1F)) * 2,
            _ => (32 + (dtg & 0x1F)) * 8,
        }
    }

    /// CCxNE (CCER bit 4·ch+2): complementary output enabled.
    fn ccxne(&self, ch: usize) -> bool {
        self.ccer & (1 << (ch * 4 + 2)) != 0
    }

    /// Whether dead-time insertion shapes this channel's outputs:
    /// advanced timer + complementary output enabled. (With CCxNE=0
    /// the complementary stage is off and pulses are unshaped — the
    /// pre-dead-time behavior, kept byte-identical.)
    fn dead_time_applies(&self, ch: usize) -> bool {
        self.is_advanced() && self.ccxne(ch)
    }

    /// Dead time in counter ticks (the CCR/ARR unit): tDTS decoded
    /// above, divided by the prescaler (1 counter tick = PSC+1 input
    /// clocks in this model's instruction-clock timebase, matching
    /// elapsed_ticks()). Integer division — sub-tick remainders are
    /// below the tapped-waveform resolution anyway.
    fn dead_counter_ticks(&self) -> u64 {
        self.dead_time_ticks() / self.prescaler()
    }

    /// CCxP (CCER bit 4·ch+1): OCx polarity (1 = inverted at the pad).
    fn ccxp(&self, ch: usize) -> bool {
        self.ccer & (1 << (ch * 4 + 1)) != 0
    }

    /// CCxNP (CCER bit 4·ch+3): OCxN polarity (1 = inverted at the pad).
    fn ccxnp(&self, ch: usize) -> bool {
        self.ccer & (1 << (ch * 4 + 3)) != 0
    }

    /// OCxREF (pre-dead-time, pre-polarity) for the PWM1 segment:
    /// upcounting (incl. the center-aligned modes this model's counter
    /// treats as upcounting) active while CNT < CCR; downcounting
    /// active while CNT <= CCR (RM0090 OC1M text).
    fn pwm1_ref(&self, ch: usize) -> bool {
        let down = (self.cr1 >> 4) & 1 != 0 && (self.cr1 >> 5) & 0x3 == 0;
        if down {
            self.cnt <= self.ccr[ch]
        } else {
            self.cnt < self.ccr[ch]
        }
    }

    /// OCxREF level in the reference domain (before polarity/MOE).
    fn oc_ref_level(&self, ch: usize) -> bool {
        match self.oc_mode(ch) {
            6 => self.pwm1_ref(ch),
            7 => !self.pwm1_ref(ch),
            4 => false, // force inactive
            5 => true,  // force active
            _ => self.oc_ref[ch], // frozen / active / inactive / toggle
        }
    }

    /// Post-dead-time (OCx, OCxN) reference-domain levels. Dead time
    /// delays each output's rising edge by DT after its reference
    /// rises (falling immediate), leaving a both-off gap of DT around
    /// every reference transition, in EVERY OC mode (RM0090 dead-time
    /// generator sits behind OCxREF regardless of mode). PWM1/PWM2
    /// compute the distance since the segment rise analytically from
    /// CNT (edges are CNT-anchored every period; saturated duties
    /// CCR=0/CCR>ARR up, CCR>=ARR down never transition and saturate
    /// the distance); the stateful modes
    /// (active/inactive/toggle-on-match) and force modes use the
    /// exact edge stamps (match arm / publish_pins prev_ref tracking)
    /// in tick_total ticks. DT is in counter ticks (tDTS/PSC+1),
    /// matching dead_counter_ticks(). Combined-channel OCREF
    /// combining itself is not modeled (pre-existing, DT-independent);
    /// the shaping keys off whatever ref edges exist, so it applies
    /// unchanged if combining ever lands.
    fn post_dt_refs(&self, ch: usize) -> (bool, bool) {
        let r = self.oc_ref_level(ch);
        let mode = self.oc_mode(ch);
        if !self.dead_time_applies(ch) {
            return (r, !r);
        }
        if mode != 6 && mode != 7 {
            let dt = self.dead_counter_ticks();
            return (
                r && self.tick_total.saturating_sub(self.dt_rise_tick[ch]) >= dt,
                !r && self.tick_total.saturating_sub(self.dt_fall_tick[ch]) >= dt,
            );
        }
        let dt = self.dead_counter_ticks();
        let cnt = self.cnt as u64;
        let ccr = self.ccr[ch] as u64;
        let arr = self.arr as u64;
        let down = (self.cr1 >> 4) & 1 != 0 && (self.cr1 >> 5) & 0x3 == 0;
        // Distance since the OCx / OCxN segments last rose, along the
        // direction of travel. Up PWM1: OCx rises at wrap (cnt=0),
        // OCxN rises at CCR. Down PWM1: OCx rises when CNT decrements
        // to CCR, OCxN rises at the reload to ARR. PWM2 swaps them.
        let (since_oc, since_ocn) = if !down {
            if mode == 6 { (cnt, cnt.saturating_sub(ccr)) } else { (cnt.saturating_sub(ccr), cnt) }
        } else if mode == 6 {
            (ccr.saturating_sub(cnt), arr.saturating_sub(cnt))
        } else {
            (arr.saturating_sub(cnt), ccr.saturating_sub(cnt))
        };
        // Saturated duties never transition OCxREF (up: CCR==0 or
        // CCR>ARR; down: CCR>=ARR), so the constant level's rising
        // edge is infinitely far past — no per-period DT gap may
        // appear on it. The CNT distances above are exact only
        // inside the switching range (0<CCR<=ARR up, CCR<ARR down),
        // where DT>=segment correctly swallows the pulse.
        let (since_oc, since_ocn) = if !down {
            match (mode, ccr == 0, ccr > arr) {
                (6, true, _) | (7, _, true) => (since_oc, u64::MAX),
                (6, _, true) | (7, true, _) => (u64::MAX, since_ocn),
                _ => (since_oc, since_ocn),
            }
        } else if ccr >= arr {
            if mode == 6 { (u64::MAX, since_ocn) } else { (since_oc, u64::MAX) }
        } else {
            (since_oc, since_ocn)
        };
        (r && since_oc >= dt, !r && since_ocn >= dt)
    }

    /// Publish the packed pin-level word for this timer (system.rs
    /// TIM_PIN_WORDS): pad levels + driven flags per channel, polarity
    /// and MOE/OSSI/OSSR idle applied. Called at the end of advance(),
    /// write(), encoder_step(), break_input() and sw_event() so the
    /// GPIO IDR resolution (atomics only) always sees the last
    /// computed waveform state. No-op for timer numbers outside the
    /// mirror table (TIM16/17/20 have no F4 AF pin entries).
    fn publish_pins(&mut self) {
        let Some(n) = self.name.strip_prefix("TIM")
            .and_then(|s| s.parse::<u32>().ok())
        else { return };
        let adv = self.is_advanced();
        let moe = self.moe();
        let ossi = self.bdtr & (1 << 10) != 0;
        let ossr = self.bdtr & (1 << 11) != 0;
        let mut word: u32 = 0;
        for ch in 0..4 {
            if self.ccs(ch) != 0 {
                continue; // input-capture channel: pin is an input
            }
            // Stamp combinational ref edges the match arm did not
            // (force modes, mode/register switches): prev_ref holds
            // the last published level, the match arm pre-syncs it.
            let r_now = self.oc_ref_level(ch);
            if r_now && !self.prev_ref[ch] {
                self.dt_rise_tick[ch] = self.tick_total;
            }
            if !r_now && self.prev_ref[ch] {
                self.dt_fall_tick[ch] = self.tick_total;
            }
            self.prev_ref[ch] = r_now;
            let (post, post_n) = self.post_dt_refs(ch);
            if self.ccer & (1 << (ch * 4)) != 0 { // CCxE
                word |= 1 << (8 + ch);
                let lvl = if adv && !moe { ossi ^ self.ccxp(ch) } else { post ^ self.ccxp(ch) };
                if lvl { word |= 1 << ch; }
            }
            if adv && self.ccxne(ch) {
                word |= 1 << (12 + ch);
                let lvl = if !moe { ossr ^ self.ccxnp(ch) } else { post_n ^ self.ccxnp(ch) };
                if lvl { word |= 1 << (4 + ch); }
            }
        }
        crate::system::tim_pin_publish(n, word);
    }

    /// Live PWM pulse width in microseconds for channel `ch` at a
    /// `clock_hz` timer clock (servo convention: 1–2 ms pulse in a
    /// 20 ms frame = 0–180°). Returns 0 unless the channel is enabled
    /// (CCxE), the counter runs (CEN), and the mode is PWM 1/2 — a
    /// toggle/force-mode channel has no pulse width to report (silicon
    /// drives levels, not pulses, there). On advanced timers MOE=0
    /// also gates the probe to 0 (outputs idle, silicon).
    ///
    /// Dead-time (advanced + CCxNE): silicon delays the rising edge of
    /// OCx by DT after OCxREF rises (falling edge immediate), so the
    /// main active pulse narrows by DT, clamped at 0. Model
    /// simplification, documented: the delay applies to the
    /// CCR-proportional pulse this probe reports (PWM1/PWM2 share the
    /// pre-existing frac=CCR/(ARR+1) simplification), in exact seconds
    /// (decoded tDTS / clock_hz) rather than counter-tick quantized.
    /// f64 math: 168 MHz × 20000 ARR overflows u64 numerators, so
    /// divide first.
    pub fn pwm_pulse_us(&self, ch: usize, clock_hz: f64) -> f64 {
        if ch > 3 || clock_hz <= 0.0 {
            return 0.0;
        }
        let mode = self.oc_mode(ch);
        if mode != 6 && mode != 7 {
            return 0.0;
        }
        if self.cr1 & 1 == 0 || self.ccer & (1 << (ch * 4)) == 0 || self.arr == 0 {
            return 0.0;
        }
        if self.is_advanced() && !self.moe() {
            return 0.0;
        }
        let period_s = ((self.psc as f64) + 1.0) * ((self.arr as f64) + 1.0) / clock_hz;
        let frac = (self.ccr[ch] as f64) / ((self.arr as f64) + 1.0);
        let mut us = period_s * frac * 1e6;
        if self.dead_time_applies(ch) {
            let dead_us = self.dead_time_ticks() as f64 / clock_hz * 1e6;
            us = (us - dead_us).max(0.0);
        }
        us
    }

    /// Live complementary-output (OCxN) PWM pulse width in µs: the
    /// active pulse of the inverted channel — (ARR+1−CCR) counter
    /// ticks, narrowed by the same dead-time (OCxN rising delayed DT
    /// after OCxREF falls, falling immediate). 0 unless advanced,
    /// MOE set, CCxNE set, CEN set, and mode is PWM 1/2. Same
    /// PWM1/PWM2 simplification as pwm_pulse_us (the N channel's
    /// active segment is the complement of the main CCR segment).
    pub fn pwm_pulse_us_n(&self, ch: usize, clock_hz: f64) -> f64 {
        if ch > 3 || clock_hz <= 0.0 {
            return 0.0;
        }
        let mode = self.oc_mode(ch);
        if mode != 6 && mode != 7 {
            return 0.0;
        }
        if self.cr1 & 1 == 0 || !self.ccxne(ch) || self.arr == 0 {
            return 0.0;
        }
        if self.is_advanced() && !self.moe() {
            return 0.0;
        }
        let period_ticks = (self.arr as f64) + 1.0;
        let active_ticks = (period_ticks - self.ccr[ch] as f64).max(0.0);
        let mut us = active_ticks * ((self.psc as f64) + 1.0) / clock_hz * 1e6;
        if self.dead_time_applies(ch) {
            let dead_us = self.dead_time_ticks() as f64 / clock_hz * 1e6;
            us = (us - dead_us).max(0.0);
        }
        us
    }

    /// Whether this timer has the advanced feature set (BDTR/MOE,
    /// repetition counter, complementary outputs): TIM1/TIM8 only.
    fn is_advanced(&self) -> bool {
        // TIM1/TIM8 (F4/F7) + TIM15/TIM16/TIM17/TIM20 (G474/F303 advanced
        // timers — BDTR @0x44 and REP @0x30 at the same offsets,
        // verified in the G474/F303 SVD register lists; TIM16/17 also
        // advanced on WB55).
        matches!(self.name.as_str(), "TIM1" | "TIM8" | "TIM15" | "TIM16" | "TIM17" | "TIM20")
    }

    /// Timer instance name (for the `with_tim` driver lookup).
    pub fn timer_name(&self) -> &str {
        &self.name
    }

    /// SVD-content IRQ override (mod.rs from_svd, LPTIM pattern):
    /// the map's own vector seat wins over the name default. Used
    /// for TIM1 on F1 maps: the name default is the F4 BRK seat
    /// (24), while F1 TIM1_UP is 25.
    pub(crate) fn set_irq(&mut self, irq: i32) {
        self.irq_num = irq;
    }

    /// Current IRQ line (scope probe for the from_svd override pin).
    pub(crate) fn irq_num(&self) -> i32 {
        self.irq_num
    }

    /// Per-event IRQ seat. TIM1/TIM8 have four vectors each on F4
    /// (BRK/UP/TRG_COM/CC = 24/25/26/27 and 43/44/45/46 — the shared
    /// seats TIM9/TIM10/TIM11 and TIM12/TIM13/TIM14 ride); every other
    /// timer has one global vector (irq_num). Kinds: 0=update,
    /// 1=break, 2=trigger/commutation, 3=capture/compare.
    fn irq_for(&self, kind: u8) -> i32 {
        match (self.name.as_str(), kind) {
            ("TIM1", 0) => 25, ("TIM1", 1) => 24, ("TIM1", 2) => 26, ("TIM1", 3) => 27,
            ("TIM8", 0) => 44, ("TIM8", 1) => 43, ("TIM8", 2) => 45, ("TIM8", 3) => 46,
            _ => self.irq_num,
        }
    }

    fn pend(&self, sys: &System, kind: u8) {
        sys.p.nvic.borrow_mut().set_intr_pending(self.irq_for(kind));
    }

    /// One counter overflow/underflow: the repetition gate, then the
    /// update event. On TIM1/TIM8 with RCR programmed, the first RCR
    /// overflows only reload the repetition down-counter — UIF, the UIE
    /// IRQ, TRGO, and (via the callers) OPM all wait for the (RCR+1)-th
    /// overflow (RM0090 §17.3.1 "repetition counter"). RCR=0 (reset) is
    /// the pass-through every timer had before.
    fn update_event(&mut self, sys: &System) {
        if self.is_advanced() && self.rcr_shadow != 0 {
            if self.rep_count > 0 {
                self.rep_count -= 1;
                return; // swallowed by the repetition counter
            }
            self.rep_count = self.rcr_shadow;
        }
        self.sr |= 1; // UIF
        // OPM (CR1 bit 3): one-pulse — CEN self-clears at the update
        // event (counter stops until re-armed).
        if self.cr1 & (1 << 3) != 0 {
            self.cr1 &= !1;
        }
        // AOE (BDTR bit 14, advanced timers): MOE re-arms on the next
        // update event after a break cleared it (silicon automatic
        // output enable — without AOE firmware sets MOE itself).
        if self.is_advanced() && self.bdtr & (1 << 14) != 0 {
            self.bdtr |= 1 << 15;
        }
        if self.dier & 1 != 0 { // UIE
            self.pend(sys, 0);
        }
        if self.dier & (1 << 8) != 0 { //UDE - DMA request
            // would trigger DMA
        }
        // Update event: pulse TRGO to slave timers (MMS reset/update
        // selections) so chained slaves observe the same event.
        self.pulse_trgo_n(sys, 1);
    }

    /// Harness = the break input: drive the advanced-timer break line.
    /// `asserted` = the (BKP-polarity-adjusted) break is active. With
    /// BKE (BDTR bit 12) set, an active break clears MOE at once
    /// (outputs idle) and latches BIF (SR bit 7, + IRQ when BIE/DIER
    /// bit 7 is set). With AOE (bit 14), MOE re-arms on the next update
    /// event; otherwise firmware must set MOE again itself. No-op on
    /// non-advanced timers and with BKE clear (break input disabled).
    pub fn break_input(&mut self, sys: &System, asserted: bool) {
        if !self.is_advanced() || self.bdtr & (1 << 12) == 0 {
            return;
        }
        if asserted && self.bdtr & (1 << 15) != 0 {
            self.bdtr &= !(1 << 15); // MOE falls, outputs idle
        }
        if asserted {
            self.sr |= 1 << 7; // BIF
            if self.dier & (1 << 7) != 0 {
                self.pend(sys, 1);
            }
        }
        self.publish_pins();
    }

    /// MOE (BDTR bit 15) scope probe: are the advanced outputs enabled?
    pub fn moe(&self) -> bool {
        self.bdtr & (1 << 15) != 0
    }

    /// Software event injection (EGR, offset 0x14, write-only): UG (bit 0)
    /// reinitializes the counter + prescaler and raises UIF (the same
    /// path as the UG write arm); TG (bit 6) latches TIF + fires when
    /// TIE is set; COMG (bit 5) latches COMIF + fires when COMIE is set;
    /// BG (bit 7) drives the break path (MOE falls + BIF when BKE);
    /// CCxG (bits 1-4) latch the CCxIF flags (+ IRQ when CCxIE is set).
    /// Silicon EGR reads return 0 (write-only); every write dispatches
    /// through here (the UG arm is shared with generate_update).
    pub fn sw_event(&mut self, sys: &System, value: u32) {
        if value & 1 != 0 {
            self.generate_update(sys);
        }
        if value & (1 << 6) != 0 {
            self.sr |= 1 << 6; // TIF
            if self.dier & (1 << 6) != 0 {
                self.pend(sys, 2);
            }
        }
        if value & (1 << 5) != 0 {
            self.sr |= 1 << 5; // COMIF
            if self.dier & (1 << 5) != 0 {
                self.pend(sys, 2);
            }
        }
        if value & (1 << 7) != 0 {
            self.break_input(sys, true);
        }
        for ch in 0..4 {
            if value & (1 << (1 + ch)) != 0 {
                self.sr |= 1 << (1 + ch); // CCxIF
                if (self.dier >> (1 + ch)) & 1 != 0 {
                    self.pend(sys, 3);
                }
            }
        }
        self.publish_pins();
    }

    fn generate_update(&mut self, sys: &System) {
        self.cnt = 0;
        // UG reloads the repetition down-counter too (silicon reloads
        // the shadow on every update event, software or overflow).
        if self.is_advanced() {
            self.rep_count = self.rcr_shadow;
        }
        self.update_event(sys);
    }

    /// CCxS field (input/output selection) for a capture/compare channel.
    /// 0 = output compare; != 0 = input capture (from TIx / TRC).
    fn ccs(&self, ch: usize) -> u32 {
        match ch {
            0 => (self.ccmr1 >> 0) & 0x3,
            1 => (self.ccmr1 >> 8) & 0x3,
            2 => (self.ccmr2 >> 0) & 0x3,
            3 => (self.ccmr2 >> 8) & 0x3,
            _ => 0,
        }
    }

    fn is_input_capture(&self, ch: usize) -> bool {
        self.ccs(ch) != 0
    }

    /// Latch the current counter into CCR[ch] on a (simulated) capture edge.
    /// Mirrors the real TIM: on a match the counter is frozen into the
    /// capture register, CCxIF is set, and CCxOF is set if a previous capture
    /// was not yet serviced.
    fn capture_trigger(&mut self, ch: usize, sys: &System) {
        if ch >= 4 || !self.is_input_capture(ch) {
            return;
        }
        if self.sr & (1 << (1 + ch)) != 0 {
            self.sr |= 1 << (9 + ch); // CCxOF (overrun)
        }
        self.ccr[ch] = self.cnt & counter_mask(&self.name);
        self.sr |= 1 << (1 + ch); // CCxIF
        if (self.dier >> (1 + ch)) & 1 != 0 {
            self.pend(sys, 3);
        }
    }

    /// Harness = the quadrature encoder: one TI edge step. `ti` selects
    /// the input (0 = TI1, 1 = TI2), `rising` the edge polarity.
    /// - SMS mode 1 (TI1-only): only TI1 steps count; mode 2 (TI2-only):
    ///   only TI2 steps count; mode 3 (both): every step counts.
    /// - Direction: CCER TI1P (bit 1) / TI2P (bit 5) invert the sense —
    ///   a rising edge on an inverted input (or falling on a normal one)
    ///   counts DOWN in mode 3; x1 modes count UP on their selected edge
    ///   (rising when non-inverted, falling when inverted) and ignore the
    ///   other edge. Counter wraps at ARR (up) / 0 (down, reload ARR).
    /// No-op unless the timer is in an encoder SMS mode.
    pub fn encoder_step(&mut self, ti: usize, rising: bool) {
        let sms = (self.smcr & 0x7) as u8;
        if sms < 1 || sms > 3 {
            return;
        }
        if sms == 1 && ti != 0 {
            return;
        }
        if sms == 2 && ti != 1 {
            return;
        }
        let inverted = if ti == 0 {
            self.ccer & (1 << 1) != 0 // TI1P
        } else {
            self.ccer & (1 << 5) != 0 // TI2P
        };
        let up = if sms == 3 {
            // x2/x4: inverted sense flips direction.
            rising != inverted
        } else {
            // x1: only the selected edge steps (up); other edge ignored.
            if rising == inverted {
                return;
            }
            true
        };
        if up {
            if self.cnt < self.arr {
                self.cnt += 1;
            } else {
                self.cnt = 0;
                self.sr |= 1; // UIF on wrap (silicon update event)
            }
        } else if self.cnt > 0 {
            self.cnt -= 1;
        } else {
            self.cnt = self.arr;
            self.sr |= 1;
        }
        self.publish_pins();
    }
}

/// Host/JS-driven capture edge: simulate a TIx edge on `name` channel `ch` and
/// latch the live counter into its capture register (only if the channel is
/// configured for input capture). Used by tests that have no external signal
/// source.
pub fn tim_inject_capture(sys: &System, name: &str, ch: u32) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        let Some(t) = b.as_any_mut().downcast_mut::<Timer>() else { continue };
        if t.name == name {
            t.capture_trigger(ch as usize, sys);
        }
    }
}

/// Host/JS-driven quadrature step: one TI edge (`ti` 0 = TI1, 1 = TI2,
/// `rising` = edge polarity) on the encoder-mode timer `name`. Counts per
/// SMS/polarity rules in `encoder_step`; no-op outside encoder modes.
pub fn tim_encoder_step(sys: &System, name: &str, ti: u32, rising: bool) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        let Some(t) = b.as_any_mut().downcast_mut::<Timer>() else { continue };
        if t.name == name {
            t.encoder_step(ti as usize, rising);
        }
    }
}

impl Peripheral for Timer {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn tick(&mut self, sys: &System) {
        self.advance(sys);
    }

    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        // §24 (restored): CNT reads advance first like every other
        // register — the live counter value is the silicon-visible
        // one (DHT22-class guests poll CNT mid-step). The stale
        // early-return made CNT step-granular.
        self.advance(sys);
        match offset {
            0x00 => self.cr1,
            0x04 => self.cr2,
            0x08 => self.smcr,
            0x0C => self.dier,
            0x10 => self.sr,
            0x14 => 0, // EGR is write-only (sw_event dispatches)
            0x18 => self.ccmr1,
            0x1C => self.ccmr2,
            0x20 => self.ccer,
            0x24 => self.cnt,
            0x28 => self.psc,
            0x2C => self.arr,
            0x30 => self.rcr,
            0x34..=0x40 => {
                let i = ((offset - 0x34) / 4) as usize;
                self.ccr.get(i).copied().unwrap_or(0)
            }
            // BDTR (advanced timers only): the stored word; general-
            // purpose timers have no 0x44 slot (reads 0).
            0x44 => if self.is_advanced() { self.bdtr } else { 0 },
            0x48 => self.dcr,
            0x4C => self.dmar,
            0x50 => self.or_,
            0x54 => self.ccmr3,
            0x58 => self.ccr5,
            0x5C => self.ccr6,
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        self.advance(sys);
        match offset {
            0x00 => {
                let was_enabled = self.cr1 & 1;
                self.cr1 = value & 0xFFFE_F17F;
                if self.cr1 & 1 != 0 && was_enabled == 0 {
                    // Enable: reset counter to 0
                    self.cnt = 0;
                }
                // OPM (bit 3): when set, CEN self-clears at the next update
                // event (handled in advance()'s overflow arms below).
            }
            0x04 => self.cr2 = value & 0x3F7F,
            0x08 => self.smcr = value & 0xFFFF,
                0x0C => {
                    self.dier = value & 0xFFFF;
                }
            0x10 => self.sr &= value,
            0x14 => {
                // EGR is write-only (dispatches sw_event); reads inert-0.
                self.sw_event(sys, value & 0xFF);
            }
            0x18 => self.ccmr1 = value,
            0x1C => self.ccmr2 = value,
            0x20 => self.ccer = value & 0xFFFF,
            // CNT/ARR/CCRx are all the counter's width: 32-bit on TIM2/TIM5,
            // 16-bit everywhere else.  This used to mask CNT and CCRx to
            // 16 bits while letting ARR take a full 32 — a combination that
            // matches NO real timer: TIM2/TIM5 (32-bit, used for long or
            // high-resolution timing) had their counter truncated at 0xFFFF,
            // and the 16-bit timers accepted an out-of-range ARR.
            0x24 => self.cnt = value & counter_mask(&self.name),
            0x28 => self.psc = value & 0xFFFF,
            0x2C => self.arr = value & counter_mask(&self.name),
            0x30 => {
                self.rcr = value & 0xFF;
                // RCR programs the repetition window; reload the live
                // down-counter so the new window takes effect at once
                // (silicon reloads the shadow on the next update event;
                // re-arming here is the same observable for a stopped or
                // freshly-programmed timer, and UG reloads it anyway).
                if self.is_advanced() {
                    self.rcr_shadow = value & 0xFF;
                    self.rep_count = value & 0xFF;
                }
            }
            0x34..=0x40 => {
                let mask = counter_mask(&self.name);
                let i = ((offset - 0x34) / 4) as usize;
                if let Some(ccr) = self.ccr.get_mut(i) {
                    *ccr = value & mask;
                }
            }
            // BDTR (advanced timers only, offset 0x44): MOE/AOE/BKE/BKP/
            // OSSR/OSSI/LOCK/DTG. LOCK (bits 9:8) write-freezes the
            // BDTR level once raised (silicon LOCK is one-way until
            // reset): level 1 freezes DTG+LOCK+OSSI/OSSR, level 2 adds
            // CC polarity + OISx, level 3 adds CC control bits. An
            // active break (break_input) clears MOE regardless of LOCK.
            // Non-advanced timers have no 0x44 slot (reads 0, writes
            // ignored — matches the SVD, which gives them no register).
            0x44 => {
                if self.is_advanced() {
                    let lock = (self.bdtr >> 8) & 3;
                    let mut v = value & 0xFFFF;
                    if lock >= 1 {
                        // Level 1+: DTG (7:0), OSSI/OSSR (11:10), LOCK stay.
                        v = (v & !0x0CFF) | (self.bdtr & 0x0CFF);
                    }
                    if lock >= 2 {
                        // Level 2+: CC polarity (CC1P/CC1NP..) + OISx freeze.
                        // (Polarity lives in CCER; OISx in CR2 — the freeze
                        // is enforced at those arms, recorded here by LOCK.)
                    }
                    // MOE (bit 15) is always writable (firmware arms it);
                    // LOCK itself only rises (never falls until reset).
                    let new_lock = (v >> 8) & 3;
                    if new_lock < lock {
                        v = (v & !(3 << 8)) | (lock << 8);
                    }
                    // AOE (bit 14): MOE re-arms on the next update event
                    // (handled in update_event below).
                    self.bdtr = v;
                }
                // Non-advanced timers have no 0x44 slot: writes ignored.
            }
            0x48 => self.dcr = value & 0x1F1F,
            0x4C => self.dmar = value,
            0x50 => self.or_ = value & 0xFF,
            0x54 => self.ccmr3 = value,
            0x58 => self.ccr5 = value & 0xFFFF,
            0x5C => self.ccr6 = value & 0xFFFF,
            _ => {}
        }
        // Any config write can pull the next IRQ event earlier than
        // the current hint: recheck at the next cycle boundary (§328).
        crate::system::tim_hint_at(instruction_count());
        self.publish_pins();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Regression: CNT/ARR/CCR must follow the counter width. The model used
    // to mask CNT+CCR to 16 bits while ARR took 32 — no real timer behaves
    // that way, and it silently truncated TIM2/TIM5 (the 32-bit timers).
    #[test]
    fn counter_width_follows_the_timer() {
        let sys = crate::system::test_dummy_system();
        for (name, wide) in [("TIM2", true), ("TIM5", true), ("TIM3", false), ("TIM4", false)] {
            let mut boxed = Timer::new(name).unwrap();
            let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
            let expect: u32 = if wide { 0x1234_5678 } else { 0x5678 };
            t.write(&sys, 0x24, 0x1234_5678);            // CNT
            assert_eq!(t.read(&sys, 0x24), expect, "{name} CNT");
            t.write(&sys, 0x2C, 0x1234_5678);            // ARR
            assert_eq!(t.read(&sys, 0x2C), expect, "{name} ARR");
            t.write(&sys, 0x34, 0x1234_5678);            // CCR1
            assert_eq!(t.read(&sys, 0x34), expect, "{name} CCR1");
        }
    }

    // ARR == 0 is legal and means "reload every tick".  The counter used to
    // compute `self.arr - 1`, which underflows there: a debug panic, and in
    // release a wrap to 0xFFFFFFFF that silently turned it free-running.
    #[test]
    fn arr_zero_does_not_underflow() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM3").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x2C, 0);        // ARR = 0
        t.write(&sys, 0x00, 1);        // CR1: CEN
        crate::system::INSTRUCTION_COUNT.fetch_add(50, std::sync::atomic::Ordering::Relaxed);
        t.tick(&sys);                  // must not panic
        assert_eq!(t.read(&sys, 0x24), 0, "CNT stays 0 when ARR==0");
        assert_ne!(t.read(&sys, 0x10) & 1, 0, "UIF set");
    }

    // Input capture: a capture edge latches the live counter into CCR, sets
    // CCxIF, and sets CCxOF on a second edge before the first is cleared.
    #[test]
    fn input_capture_latches_counter() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM3").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x18, 0x01);     // CCMR1: CC1S = 0b01 (input capture TI1)
        assert!(t.is_input_capture(0));
        t.cnt = 1234;
        t.capture_trigger(0, &sys);
        assert_eq!(t.ccr[0], 1234, "capture latches CNT");
        assert!(t.sr & (1 << 1) != 0, "CC1IF set on capture");
        // Second edge without servicing -> overrun flag.
        t.capture_trigger(0, &sys);
        assert!(t.sr & (1 << 9) != 0, "CC1OF set on overrun");
    }

    // Output-compare channels must NOT latch on a capture trigger.
    #[test]
    fn output_compare_ignores_capture_trigger() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM3").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x18, 0x00);     // CCMR1: CC1S = 0 (output compare)
        assert!(!t.is_input_capture(0));
        t.cnt = 99;
        t.ccr[0] = 0;
        t.capture_trigger(0, &sys);
        assert_eq!(t.ccr[0], 0, "output channel is not captured");
        assert!(t.sr & (1 << 1) == 0, "no CC1IF for output channel");
    }

    // Compare-match flags are NOT gated by CCxE (RM0090: CC1IF sets when
    // CNT reaches CCR1; CC1E only routes OC1 to the pin). ChibiOS's
    // STM32F4 systimer alarm (st_lld) is the canonical consumer: it
    // programs TIM5 CCR1 + DIER CC1IE and never touches CCER, so a CC1E
    // gate freezes every ChibiOS timed sleep (ArduPilot boots to the
    // idle thread and never wakes). Anti-vacuous: CCER=0 throughout.
    #[test]
    fn compare_match_sets_ccif_without_ccxe() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM5").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x18, 0x00); // CCMR1: CC1S=0 (output compare)
        t.write(&sys, 0x20, 0x00); // CCER: CC1E=0 (pin not driven: the alarm pattern)
        t.write(&sys, 0x34, 5);    // CCR1 = 5
        t.write(&sys, 0x2C, 1000); // ARR
        t.write(&sys, 0x0C, 1 << 1); // DIER: CC1IE
        t.write(&sys, 0x00, 1);    // CR1: CEN
        crate::system::INSTRUCTION_COUNT.fetch_add(10, Ordering::Relaxed);
        t.tick(&sys);
        assert_ne!(t.read(&sys, 0x10) & (1 << 1), 0, "CC1IF sets on CNT==CCR1 with CC1E=0");
        assert!(sys.p.nvic.borrow().irq_pending(50), "CC1IE pends TIM5 IRQ50");
    }

    // Master/slave trigger routing: TIM2 update (MMS=010) resets TIM3
    // (SMS=100, TS=001 -> ITR1 = TIM2). Uses the shared dummy system so
    // routing crosses real peripheral slots, not one detached Timer.
    #[test]
    fn trgo_update_resets_slaved_timer() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        // TIM2: master, MMS=010 (update), ARR small, enabled.
        // TIM3: slave, SMS=100 (reset), TS=001 (ITR1 -> TIM2).
        for slot in &sys.p.peripherals {
            let mut b = slot.peripheral.borrow_mut();
            if let Some(t) = b.as_any_mut().downcast_mut::<Timer>() {
                if t.name == "TIM2" {
                    t.write(&sys, 0x04, 2 << 4); // CR2 MMS=010
                    t.write(&sys, 0x2C, 9);      // ARR=9 (period 10)
                    t.write(&sys, 0x00, 1);      // CEN
                } else if t.name == "TIM3" {
                    t.write(&sys, 0x08, (1 << 4) | 4); // SMCR TS=001,SMS=100
                    t.write(&sys, 0x2C, 0xFFFF);
                    t.write(&sys, 0x24, 0x1234); // CNT seeded nonzero
                }
            }
        }
        // Run TIM2 past one full period via the shared system tick (which
        // drains the deferred TRGO queue): its update must reset TIM3 CNT.
        crate::system::INSTRUCTION_COUNT.fetch_add(50, Ordering::Relaxed);
        sys.tick();
        let mut cnt3 = 0xFFFF;
        let mut uif3 = 0;
        for slot in &sys.p.peripherals {
            let mut b = slot.peripheral.borrow_mut();
            if let Some(t) = b.as_any_mut().downcast_mut::<Timer>() {
                if t.name == "TIM3" {
                    cnt3 = t.read(&sys, 0x24);
                    uif3 = t.read(&sys, 0x10) & 1;
                }
            }
        }
        assert_eq!(cnt3, 0, "slave CNT reset by master update, got {cnt3:#X}");
        assert_ne!(uif3, 0, "slave UIF set on reset-mode trigger");
    }

    // Trigger mode (SMS=110): master's update starts a stopped slave.
    #[test]
    fn trgo_trigger_starts_slaved_timer() {
        let sys = crate::system::test_dummy_system();
        for slot in &sys.p.peripherals {
            let mut b = slot.peripheral.borrow_mut();
            if let Some(t) = b.as_any_mut().downcast_mut::<Timer>() {
                if t.name == "TIM2" {
                    t.write(&sys, 0x04, 2 << 4);
                    t.write(&sys, 0x2C, 9);
                    t.write(&sys, 0x00, 1);
                } else if t.name == "TIM4" {
                    // TS=011 -> ITR2 -> TIM3 is NOT TIM2: must NOT start.
                    t.write(&sys, 0x08, (3 << 4) | 6); // SMS=110 trigger
                } else if t.name == "TIM3" {
                    // TS=001 -> ITR1 -> TIM2: must start.
                    t.write(&sys, 0x08, (1 << 4) | 6);
                }
            }
        }
        use std::sync::atomic::Ordering;
        crate::system::INSTRUCTION_COUNT.fetch_add(50, Ordering::Relaxed);
        // Shared system tick: TIM2's update queues TRGO, the end-of-tick
        // drain routes it to TIM3 (TIM4's TS points elsewhere: stays put).
        sys.tick();
        let (mut c3, mut c4) = (0, 0);
        for slot in &sys.p.peripherals {
            let mut b = slot.peripheral.borrow_mut();
            if let Some(t) = b.as_any_mut().downcast_mut::<Timer>() {
                if t.name == "TIM3" {
                    c3 = t.read(&sys, 0x00) & 1;
                } else if t.name == "TIM4" {
                    c4 = t.read(&sys, 0x00) & 1;
                }
            }
        }
        assert_ne!(c3, 0, "routed slave starts on master update");
        assert_eq!(c4, 0, "unrouted timer stays stopped");
    }
}

#[cfg(test)]
mod advanced_tests {
    use super::*;

    // BDTR/MOE/break on TIM1: MOE arms outputs, OC matches set flags;
    // a break with BKE clears MOE + latches BIF (+IRQ with BIE); AOE
    // re-arms MOE on the next update event.
    #[test]
    fn bdtr_moe_gates_oc_and_break_recovers() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM1").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        // CH1 output compare, CC1E, CCR1=5, ARR=9, MOE armed.
        t.write(&sys, 0x18, 0x00); // CCMR1: OC mode
        t.write(&sys, 0x20, 0x01); // CCER: CC1E
        t.write(&sys, 0x34, 5);    // CCR1
        t.write(&sys, 0x2C, 9);    // ARR
        t.write(&sys, 0x44, 1 << 15); // BDTR: MOE
        assert!(t.moe());
        t.write(&sys, 0x00, 1); // CEN
        crate::system::INSTRUCTION_COUNT.fetch_add(60, std::sync::atomic::Ordering::Relaxed);
        t.tick(&sys);
        assert_ne!(t.read(&sys, 0x10) & (1 << 1), 0, "CC1IF sets with MOE");
        // MOE clear gates matches: clear flags, drop MOE, run again.
        t.write(&sys, 0x10, 0); // SR clear (w1c-ish: value&sr)
        t.write(&sys, 0x44, 0); // MOE=0
        assert!(!t.moe());
        crate::system::INSTRUCTION_COUNT.fetch_add(60, std::sync::atomic::Ordering::Relaxed);
        t.tick(&sys);
        assert_eq!(t.read(&sys, 0x10) & (1 << 1), 0, "no CC1IF without MOE");
        // Break path: BKE + BIE, MOE armed, break asserts.
        t.write(&sys, 0x10, 0);
        t.write(&sys, 0x0C, 1 << 7); // DIER: BIE
        t.write(&sys, 0x44, (1 << 15) | (1 << 12)); // MOE + BKE
        t.break_input(&sys, true);
        assert!(!t.moe(), "break clears MOE");
        assert_ne!(t.read(&sys, 0x10) & (1 << 7), 0, "BIF latches");
        assert!(sys.p.nvic.borrow().irq_pending(24), "BIE pends TIM1_BRK(24)");
        // AOE: next update event re-arms MOE.
        t.write(&sys, 0x44, (1 << 15) | (1 << 12) | (1 << 14)); // MOE+BKE+AOE
        t.break_input(&sys, true); // break again (MOE falls)
        assert!(!t.moe());
        t.sw_event(&sys, 1); // UG = update event
        assert!(t.moe(), "AOE re-arms MOE on update");
    }

    // Non-advanced timers have no BDTR: reads 0, writes ignored, break
    // is a no-op (and never pends).
    #[test]
    fn bdtr_absent_off_advanced() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM3").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x44, 0xFFFF);
        assert_eq!(t.read(&sys, 0x44), 0, "no BDTR slot off TIM1/TIM8");
        t.write(&sys, 0x0C, 1 << 7);
        t.break_input(&sys, true);
        assert_eq!(t.read(&sys, 0x10) & (1 << 7), 0, "no BIF off advanced");
        assert!(!sys.p.nvic.borrow().irq_pending(29), "no break IRQ off advanced");
    }

    // RCR: with RCR=2 the update event (UIF + UIE IRQ) fires every 3rd
    // overflow; RCR=0 passes every overflow through.
    #[test]
    fn rcr_gates_update_every_n_plus_one() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM1").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x2C, 1); // ARR=1 (overflow every 2 ticks)
        t.write(&sys, 0x30, 2); // RCR=2
        t.write(&sys, 0x0C, 1); // UIE
        t.write(&sys, 0x00, 1); // CEN
        // 9 overflows, one per loop: each loop advances exactly one
        // overflow worth of ticks (ARR+1 = 2; PSC=0 divides by PSC+1=1,
        // so 2 clock units = 2 counter ticks = 1 overflow).
        let mut uifs = 0;
        for _ in 0..9 {
            crate::system::INSTRUCTION_COUNT.fetch_add(2, Ordering::Relaxed);
            t.tick(&sys);
            if t.read(&sys, 0x10) & 1 != 0 {
                uifs += 1;
                t.write(&sys, 0x10, 0);
            }
        }
        assert_eq!(uifs, 3, "9 overflows / (RCR=2 → every 3rd) = 3 UIFs, got {uifs}");
    }

    // PSC law (RM0090): counter rate = fCK/(PSC+1). Pins the fix from
    // max(PSC,1): PSC=1 must HALVE the rate vs PSC=0, PSC=83 must divide
    // by 84 (the servo-frame prescaler). advance() caps at 100 counted
    // ticks per call, so increments are sized under the cap and exact-
    // divisible (6972 = 83*84 separates /83 from /84: 84 vs 83 a call).
    #[test]
    fn prescaler_divides_by_psc_plus_one() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM2").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x2C, 0xFFFF); // ARR max: no overflow interference
        t.write(&sys, 0x00, 1);      // CEN
        // One measurement: set PSC, drain timebase, zero CNT, inject
        // `inst` instruction-units in `calls` tick-separated chunks.
        let measure = |t: &mut Timer, psc: u32, inst: u64, calls: u64| -> u32 {
            t.write(&sys, 0x28, psc);
            t.tick(&sys); // drain elapsed under the old PSC
            t.write(&sys, 0x24, 0);
            let chunk = inst / calls;
            for _ in 0..calls {
                crate::system::INSTRUCTION_COUNT.fetch_add(chunk, Ordering::Relaxed);
                t.tick(&sys);
            }
            t.read(&sys, 0x24) // CNT read advances first (§24 live CNT)
        };
        assert_eq!(measure(t, 0, 50, 1), 50, "PSC=0: pass-through");
        assert_eq!(measure(t, 1, 100, 1), 50, "PSC=1: half rate (pre-fix: 100)");
        assert_eq!(measure(t, 83, 6972 * 2, 2), 83 * 2, "PSC=83: /84 (pre-fix: 168)");
    }

    // EGR software events: CC1G latches CC1IF (+IRQ), TG latches TIF
    // (+IRQ), COMG latches COMIF (+IRQ), EGR reads 0.
    #[test]
    fn egr_software_events_fire() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM3").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x0C, (1 << 1) | (1 << 6) | (1 << 5)); // CC1IE+TIE+COMIE
        t.write(&sys, 0x14, (1 << 1) | (1 << 6) | (1 << 5)); // CC1G+TG+COMG
        let sr = t.read(&sys, 0x10);
        assert_ne!(sr & (1 << 1), 0, "CC1IF via CC1G");
        assert_ne!(sr & (1 << 6), 0, "TIF via TG");
        assert_ne!(sr & (1 << 5), 0, "COMIF via COMG");
        assert!(sys.p.nvic.borrow().irq_pending(29), "TIM3 IRQ pends");
        assert_eq!(t.read(&sys, 0x14), 0, "EGR reads 0");
    }
}

#[cfg(test)]
mod servo_tests {
    use super::*;

    // OC mode decodes the CCMR field per channel; pulse width is live
    // from PSC/ARR/CCR at the given clock, PWM modes only.
    #[test]
    fn oc_mode_and_servo_pulse() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM2").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        // PWM mode 1 on CH1: OC1M=110 at CCMR1 bits 6:4.
        t.write(&sys, 0x18, 6 << 4);
        assert_eq!(t.oc_mode(0), 6, "CH1 PWM1");
        assert_eq!(t.oc_mode(1), 0, "CH2 frozen");
        // 50 Hz servo frame at 84 MHz: PSC=83 (1 MHz tick), ARR=19999.
        t.write(&sys, 0x28, 83);
        t.write(&sys, 0x2C, 19999);
        t.write(&sys, 0x34, 1500); // CCR1 = 1.5 ms pulse
        t.write(&sys, 0x20, 0x01); // CC1E
        t.write(&sys, 0x00, 1); // CEN
        let us = t.pwm_pulse_us(0, 84e6);
        assert!((us - 1500.0).abs() < 1.0, "1.5 ms pulse, got {us}");
        // Toggle mode has no pulse width.
        t.write(&sys, 0x18, 3 << 4);
        assert_eq!(t.oc_mode(0), 3, "CH1 toggle");
        assert_eq!(t.pwm_pulse_us(0, 84e6), 0.0, "toggle reports no pulse");
    }
}

#[cfg(test)]
mod deadtime_tests {
    use super::*;

    // DTG decode (RM0090): one case per range + boundaries.
    #[test]
    fn dtg_decode_ranges() {
        let mut boxed = Timer::new("TIM1").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        let cases: [(u32, u64); 8] = [
            (0x00, 0),
            (0x7F, 127),        // 0xxxxxxx: DTG * tDTS
            (0x80, 64),         // 10xxxxxx: (64+0) * tDTS
            (0xBF, 127),        // (64+63)
            (0xC0, 64),         // 110xxxxx: (32+0)*2
            (0xDF, 126),        // (32+31)*2
            (0xE0, 256),        // 111xxxxx: (32+0)*8
            (0xFF, 504),        // (32+31)*8
        ];
        for (dtg, want) in cases {
            t.bdtr = dtg;
            assert_eq!(t.dead_time_ticks(), want, "DTG={dtg:#04x}");
        }
        // Non-advanced timers have no DTG (reads 0 regardless of stored bits).
        let mut boxed2 = Timer::new("TIM2").unwrap();
        let t2 = boxed2.as_any_mut().downcast_mut::<Timer>().unwrap();
        t2.bdtr = 0xFF;
        assert_eq!(t2.dead_time_ticks(), 0, "no DTG off TIM1/TIM8");
    }

    fn tim1_pwm(ccer: u32, bdtr: u32) -> (std::rc::Rc<crate::system::System>, Box<dyn Peripheral>) {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM1").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x18, 6 << 4); // OC1M = PWM1
        t.write(&sys, 0x28, 0);      // PSC = 0 (1 counter tick = 1 tDTS)
        t.write(&sys, 0x2C, 999);    // ARR: 1000-tick frame
        t.write(&sys, 0x34, 250);    // CCR1 = 250
        t.write(&sys, 0x20, ccer);   // CCER
        t.write(&sys, 0x44, bdtr);   // BDTR
        t.write(&sys, 0x00, 1);      // CEN
        (sys, boxed)
    }

    // The dead-time law on tapped pulses: with CC1NE set, CH1 narrows
    // by DT and CH1N is (period−CCR)−DT; DTG=0 is byte-identical to
    // the pre-dead-time probe; CCxNE=0 leaves the main channel raw.
    #[test]
    fn deadtime_narrows_both_pulses() {
        // 84 MHz timer clock, PSC=0 → 1 tick = 1/84 µs.
        let clk = 84e6;
        let tick_us = 1e6 / clk;
        // DTG=100 tDTS, MOE set (bit15), CC1E|CC1NE.
        let (_s, mut b) = tim1_pwm(0x01 | 0x04, (1 << 15) | 100);
        let t = b.as_any_mut().downcast_mut::<Timer>().unwrap();
        let main = t.pwm_pulse_us(0, clk);
        let neg = t.pwm_pulse_us_n(0, clk);
        assert!((main - (250.0 - 100.0) * tick_us).abs() < 0.01, "CH1 = CCR−DT, got {main}");
        assert!((neg - (750.0 - 100.0) * tick_us).abs() < 0.01, "CH1N = (period−CCR)−DT, got {neg}");
        // DTG=0: raw pulses (anti-vacuous vs pre-fix).
        let (_s2, mut b2) = tim1_pwm(0x01 | 0x04, 1 << 15);
        let t2 = b2.as_any_mut().downcast_mut::<Timer>().unwrap();
        assert!((t2.pwm_pulse_us(0, clk) - 250.0 * tick_us).abs() < 0.01, "DTG=0 main raw");
        assert!((t2.pwm_pulse_us_n(0, clk) - 750.0 * tick_us).abs() < 0.01, "DTG=0 N raw");
        // CC1NE clear: main stays raw even with DTG>0; N reports 0.
        let (_s3, mut b3) = tim1_pwm(0x01, (1 << 15) | 100);
        let t3 = b3.as_any_mut().downcast_mut::<Timer>().unwrap();
        assert!((t3.pwm_pulse_us(0, clk) - 250.0 * tick_us).abs() < 0.01, "CC1NE=0 main unshaped");
        assert_eq!(t3.pwm_pulse_us_n(0, clk), 0.0, "CC1NE=0 → no N pulse");
        // Clamp: DT > CCR → main pulse 0, never negative.
        let (_s4, mut b4) = tim1_pwm(0x01 | 0x04, (1 << 15) | 0xFF);
        let t4 = b4.as_any_mut().downcast_mut::<Timer>().unwrap();
        assert_eq!(t4.pwm_pulse_us(0, clk), 0.0, "DT>CCR clamps to 0 (504>250)");
    }

    // MOE=0 gates every advanced output probe, dead-time or not.
    #[test]
    fn moe_zero_gates_pulses() {
        let clk = 84e6;
        let (_s, mut b) = tim1_pwm(0x01 | 0x04, 100); // DTG=100, MOE clear
        let t = b.as_any_mut().downcast_mut::<Timer>().unwrap();
        assert_eq!(t.pwm_pulse_us(0, clk), 0.0, "MOE=0 main gated");
        assert_eq!(t.pwm_pulse_us_n(0, clk), 0.0, "MOE=0 N gated");
        t.bdtr |= 1 << 15; // MOE set
        assert!(t.pwm_pulse_us(0, clk) > 0.0, "MOE set releases main");
        assert!(t.pwm_pulse_us_n(0, clk) > 0.0, "MOE set releases N");
    }

    // WB55 TIM16/TIM17 claim: Timer::new must produce slots (the
    // tim_irq gate is the claim) and update events must pend at the
    // WB numbers (TIM16 shares TIM1_UP=25, TIM17 shares
    // TIM1_TRG_COM_TIM17=26 — see tim_irq). Also pins the from_svd
    // slot at the WB TIM16 base 0x40014400.
    #[test]
    fn tim16_tim17_claim_wb_irqs() {
        use std::sync::atomic::Ordering;
        for (name, irq) in [("TIM16", 25), ("TIM17", 26)] {
            let sys = crate::system::test_dummy_system();
            let mut boxed = Timer::new(name)
                .unwrap_or_else(|| panic!("{name} must claim a slot"));
            let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
            assert_eq!(t.irq_num, irq, "{name} IRQ number");
            t.write(&sys, 0x2C, 3); // ARR=3
            t.write(&sys, 0x0C, 1); // DIER: UIE
            t.write(&sys, 0x00, 1); // CR1: CEN
            crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
            t.tick(&sys);
            assert_ne!(t.read(&sys, 0x10) & 1, 0, "{name} UIF set");
            assert!(sys.p.nvic.borrow().irq_pending(irq), "{name} update pends IRQ{irq}");
        }
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32wb55xx.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        for (base, name) in [(0x4001_4400u32, "TIM16"), (0x4001_4800u32, "TIM17")] {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let t = b.as_any_mut().downcast_mut::<Timer>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a Timer"));
            assert_eq!(t.timer_name(), name, "slot {base:#x} is {name}");
        }
    }

    // G474 TIM15/TIM20 claim: both are advanced timers present only on
    // G4 maps (SVD bases 0x40014000/0x40015000). TIM15 pends on the
    // shared TIM1_BRK_TIM15 vector (24); TIM20 on TIM20_UP (78). BDTR
    // storage proves the advanced seat (offsets verified vs SVD).
    #[test]
    fn g474_tim15_tim20_claim() {
        use std::sync::atomic::Ordering;
        for (name, irq) in [("TIM15", 24), ("TIM20", 78)] {
            let sys = crate::system::test_dummy_system();
            let mut boxed = Timer::new(name)
                .unwrap_or_else(|| panic!("{name} must claim a slot"));
            let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
            assert_eq!(t.irq_num, irq, "{name} IRQ number");
            t.write(&sys, 0x44, 0x8000); // BDTR MOE
            assert_eq!(t.read(&sys, 0x44), 0x8000, "{name} BDTR stored (advanced)");
            t.write(&sys, 0x2C, 3); // ARR=3
            t.write(&sys, 0x0C, 1); // DIER: UIE
            t.write(&sys, 0x00, 1); // CR1: CEN
            crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
            t.tick(&sys);
            assert_ne!(t.read(&sys, 0x10) & 1, 0, "{name} UIF set");
            assert!(sys.p.nvic.borrow().irq_pending(irq), "{name} update pends IRQ{irq}");
        }
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32g474.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        for (base, name) in [(0x4001_4000u32, "TIM15"), (0x4001_5000u32, "TIM20")] {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let t = b.as_any_mut().downcast_mut::<Timer>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a Timer"));
            assert_eq!(t.timer_name(), name, "slot {base:#x} is {name}");
        }
    }

    // F1 TIM1 IRQ override (mod.rs from_svd, LPTIM pattern): on F1
    // maps (GPIO CRL/CRH flip present) TIM1 pends update on IRQ25
    // (TIM1_UP), not the F4 BRK seat 24 the name default carries;
    // F407 keeps 24. Functional half: a UG update event on the
    // F103 TIM1 slot pends 25 only.
    #[test]
    fn tim1_f1_irq_override() {
        fn tim1_irq_at(svd: &str, base: u32) -> i32 {
            let p = crate::peripherals::Peripherals::from_svd(
                svd,
                crate::system::dummy_gpio(),
                &crate::ext_devices::ExtDevices::default(),
            );
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no TIM1 slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let t = b.as_any_mut().downcast_mut::<Timer>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a Timer"));
            assert_eq!(t.timer_name(), "TIM1");
            let v = t.irq_num();
            drop(b);
            drop(p);
            v
        }
        assert_eq!(
            tim1_irq_at(include_str!("../../../site/vendor/stm32f103cb.svd"), 0x4001_2C00), 25,
            "F103 TIM1 slot pends TIM1_UP(25)");
        assert_eq!(
            tim1_irq_at(include_str!("../../../site/vendor/stm32f407.svd"), 0x4001_0000), 24,
            "F407 TIM1 slot keeps the BRK seat(24)");

        let sys = crate::system::test_dummy_system();
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f103cb.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let slot = p.peripherals.iter().find(|s| s.start == 0x4001_2C00).unwrap();
        let mut b = slot.peripheral.borrow_mut();
        let t = b.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x0C, 1); // DIER: UIE
        t.write(&sys, 0x14, 1); // EGR: UG -> update event
        assert!(sys.p.nvic.borrow().irq_pending(25), "F103 TIM1 update pends IRQ25");
        assert!(!sys.p.nvic.borrow().irq_pending(24), "F103 TIM1 update must not pend BRK seat 24");
    }
    // Shared-vector timers + TIM1/TIM8 per-event seats (F4 silicon):
    // TIM9 rides TIM1_BRK (24), TIM13 rides TIM8_UP (44), TIM14 rides
    // TIM8_TRG_COM (45) — the old name table had 20/54/51 (dead seats,
    // ODrive's TIM14 HAL tick never arrived). TIM1/TIM8 pend per event:
    // UP/BRK/TRG_COM/CC = 25/24/26/27 and 44/43/45/46.
    #[test]
    fn tim_shared_and_per_event_irqs() {
        for (name, irq) in [("TIM9", 24), ("TIM13", 44), ("TIM14", 45)] {
            let sys = crate::system::test_dummy_system();
            let mut boxed = Timer::new(name).unwrap();
            let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
            assert_eq!(t.irq_num, irq, "{name} IRQ number");
            t.write(&sys, 0x0C, 1); // DIER: UIE
            t.write(&sys, 0x14, 1); // EGR: UG -> update event
            assert!(sys.p.nvic.borrow().irq_pending(irq), "{name} update pends IRQ{irq}");
        }
        // TIM1 per-event: update->25, break->24, CC->27.
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM1").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x0C, 1); // UIE
        t.write(&sys, 0x14, 1); // UG update
        assert!(sys.p.nvic.borrow().irq_pending(25), "TIM1 update pends UP(25)");
        assert!(!sys.p.nvic.borrow().irq_pending(24), "TIM1 update must not pend BRK(24)");
        // TIM8 per-event: update->44.
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM8").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x0C, 1);
        t.write(&sys, 0x14, 1);
        assert!(sys.p.nvic.borrow().irq_pending(44), "TIM8 update pends UP(44)");
        assert!(!sys.p.nvic.borrow().irq_pending(70), "TIM8 update must not pend legacy 70");
    }

    // TIM8 IRQ seat: the name default in tim_irq is the UP seat (44);
    // from_svd overrides the stored default from the SVD's first TIM8
    // interrupt (TIM8_BRK=43 on both F3 and F4 maps — pre-existing
    // all-maps fix, LPTIM pattern). Per-event pends (irq_for) ignore
    // the stored default for TIM8. TIM15's H7 divergence (its own
    // 123 seat vs the shared 24) is NOT touched by this override.
}

#[cfg(test)]
mod pin_tests {
    use super::*;

    // OCx/OCxN pin levels observable in GPIO IDR (AF-muxed): dead-time
    // narrowing (both-off gaps at both transitions), DTG=0 complementary
    // square, MOE=0 idle levels (OSSI/OSSR), CCxNP polarity, and the
    // not-muxed / not-driven fallbacks. CNT is positioned by direct
    // writes (each write re-publishes), so the assertions are exact
    // regardless of the shared instruction clock. One test fn: the
    // pin words are process-global atomics, so phases run sequentially
    // (the suite's --test-threads=1 gate covers cross-test races).
    #[test]
    fn tim1_ocxn_pin_levels_in_idr() {
        let sys = crate::system::test_dummy_system();
        let w = |addr: u32, v: u32| sys.p.write(&sys, addr, 4, v);
        let r = |addr: u32| sys.p.read(&sys, addr, 4);
        let tim1 = 0x4001_0000u32;
        let gpioa = 0x4002_0000u32;
        let gpiob = 0x4002_0400u32;
        let pa8 = |sys: &crate::system::System| (sys.p.read(&sys, gpioa + 0x10, 4) >> 8) & 1;
        let pb13 = |sys: &crate::system::System| (sys.p.read(&sys, gpiob + 0x10, 4) >> 13) & 1;

        // PA8 = TIM1_CH1 (AF1), PB13 = TIM1_CH1N (AF1).
        w(gpioa + 0x00, 2 << 16);            // PA8 AF mode
        w(gpioa + 0x24, 1);                  // PA8 AF1 (AFRH nibble 0)
        w(gpiob + 0x00, 2 << 26);            // PB13 AF mode
        w(gpiob + 0x24, 1 << 20);            // PB13 AF1 (AFRH nibble 5)

        // TIM1 PWM1 CH1: PSC=0, ARR=999, CCR1=250, CC1E|CC1NE, MOE|DTG=100.
        w(tim1 + 0x28, 0);                   // PSC
        w(tim1 + 0x2C, 999);                 // ARR
        w(tim1 + 0x18, 6 << 4);              // OC1M = PWM1
        w(tim1 + 0x34, 250);                 // CCR1
        w(tim1 + 0x20, 0x01 | 0x04);         // CC1E|CC1NE
        w(tim1 + 0x44, (1 << 15) | 100);     // BDTR: MOE + DTG=100
        w(tim1 + 0x00, 0);                   // CEN=0: CNT-positioned sampling

        let at = |cnt: u32| {
            w(tim1 + 0x24, cnt);
            (pa8(&sys), pb13(&sys))
        };
        // Dead-time gaps: both off within DT after each transition.
        assert_eq!(at(50), (0, 0), "CNT<DT=100 after OCx rise: both off");
        assert_eq!(at(150), (1, 0), "inside narrowed OCx pulse");
        assert_eq!(at(300), (0, 0), "within DT after OCx fall: both off");
        assert_eq!(at(400), (0, 1), "inside narrowed OCxN pulse");

        // DTG=0: exact complementary square, no gaps.
        w(tim1 + 0x44, 1 << 15);
        assert_eq!(at(50), (1, 0), "DTG=0 OCx active");
        assert_eq!(at(300), (0, 1), "DTG=0 OCxN active");

        // MOE=0: both outputs idle LOW (OSSI=OSSR=0), any CNT.
        w(tim1 + 0x44, 0);
        assert_eq!(at(150), (0, 0), "MOE=0 idle low (OCx)");
        assert_eq!(at(400), (0, 0), "MOE=0 idle low (OCxN)");

        // OSSI|OSSR=1: idle levels drive both pins HIGH (pre-polarity).
        w(tim1 + 0x44, (1 << 10) | (1 << 11));
        assert_eq!(at(150), (1, 1), "MOE=0 + OSSI/OSSR=1 idle high");

        // CC1NP polarity: with MOE back on and DTG=0 the N pin inverts.
        w(tim1 + 0x44, 1 << 15);
        w(tim1 + 0x20, 0x01 | 0x04 | 0x08);  // CC1E|CC1NE|CC1NP
        assert_eq!(at(50), (1, 1), "CC1NP=1: OCxN inverted high in OCx segment");
        assert_eq!(at(400), (0, 0), "CC1NP=1: OCxN low in its segment");
        w(tim1 + 0x20, 0x01 | 0x04);         // polarity back off

        // Not driven: CC1E=0 leaves PA8 to its normal (input/pull) path.
        w(tim1 + 0x20, 0x04);                // CC1NE only
        assert_eq!(at(150).0, 0, "CC1E=0: PA8 not driven by TIM1");
        w(tim1 + 0x20, 0x01 | 0x04);

        // Not muxed: PA8 back to input mode ignores the timer level.
        w(gpioa + 0x00, 0);
        assert_eq!(at(150).0, 0, "MODER=input: TIM level not on PA8");
        w(gpioa + 0x00, 2 << 16);
        assert_eq!(at(150).0, 1, "AF1 restored: TIM level back on PA8");

        // Cleanup: undrive everything so the global words go quiet.
        w(tim1 + 0x20, 0);
        w(tim1 + 0x44, 0);
        w(tim1 + 0x00, 0);
        w(gpioa + 0x00, 0);
        w(gpiob + 0x00, 0);
        assert_eq!(r(tim1 + 0x20), 0, "cleanup: CCER clear");
    }

    // General-purpose channel (TIM2 PA0 AF1): no MOE/BDTR on TIM2, so
    // the pin follows OC1M directly; PWM2 inverts the segment.
    #[test]
    fn tim2_oc_pin_level_in_idr() {
        let sys = crate::system::test_dummy_system();
        let w = |addr: u32, v: u32| sys.p.write(&sys, addr, 4, v);
        let tim2 = 0x4000_0000u32;
        let gpioa = 0x4002_0000u32;
        let pa0 = (sys.p.read(&sys, gpioa + 0x10, 4) >> 0) & 1;
        assert_eq!(pa0, sys.p.read(&sys, gpioa + 0x10, 4) & 1, "baseline readable");
        w(gpioa + 0x00, 2);                  // PA0 AF mode
        w(gpioa + 0x20, 1);                  // PA0 AF1 (TIM2_CH1)
        w(tim2 + 0x28, 0);
        w(tim2 + 0x2C, 999);
        w(tim2 + 0x18, 6 << 4);              // OC1M = PWM1
        w(tim2 + 0x34, 250);
        w(tim2 + 0x20, 0x01);                // CC1E
        w(tim2 + 0x00, 0);
        let at = |cnt: u32| {
            w(tim2 + 0x24, cnt);
            (sys.p.read(&sys, gpioa + 0x10, 4) >> 0) & 1
        };
        assert_eq!(at(100), 1, "TIM2 PWM1 active segment on PA0");
        assert_eq!(at(400), 0, "TIM2 PWM1 inactive segment on PA0");
        w(tim2 + 0x18, 7 << 4);              // OC1M = PWM2
        assert_eq!(at(100), 0, "TIM2 PWM2 inverts the segment");
        assert_eq!(at(400), 1, "TIM2 PWM2 active in upper segment");
        // Cleanup.
        w(tim2 + 0x20, 0);
        w(tim2 + 0x00, 0);
        w(gpioa + 0x00, 0);
    }

    // Dead-time shaping is NOT PWM-only (RM0090 dead-time generator:
    // OCxREF edges feed the generator in every OC mode; rising edges
    // delayed DT, falling immediate, pulse swallowed if shorter).
    // Toggle-on-match + force-active through the same law, exact
    // stamps: advances are 100-inst draws (the advance loop caps at
    // 100 ticks/call), CCR=250, DTG=100, PSC=0.
    #[test]
    fn tim1_toggle_force_dt_pin_levels() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let mut boxed = Timer::new("TIM1").unwrap();
        let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
        t.write(&sys, 0x28, 0);            // PSC=0
        t.write(&sys, 0x2C, 999);          // ARR
        t.write(&sys, 0x18, 3 << 4);       // OC1M = toggle on match
        t.write(&sys, 0x34, 250);          // CCR1
        t.write(&sys, 0x20, 0x01 | 0x04);  // CC1E|CC1NE
        t.write(&sys, 0x44, (1 << 15) | 100); // MOE + DTG=100
        t.write(&sys, 0x00, 1);            // CEN
        t.tick(&sys);                      // anchor the timebase
        // 13 draws of 100: CNT 100..900,0(wrap),100,200,300. Match at
        // CNT=250 in draw 3 rises OCxREF (stamp 250); match in draw 13
        // falls it (stamp 1250).
        let step = |t: &mut Timer| {
            crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
            t.tick(&sys);
            t.post_dt_refs(0)
        };
        assert_eq!(step(t), (false, true), "draw1 pre-match: OCxN on (rise at enable long past)");
        assert_eq!(step(t), (false, true), "draw2 pre-match");
        assert_eq!(step(t), (false, false), "draw3: rose 50 ticks ago (<DT) both off");
        assert_eq!(step(t), (true, false), "draw4: 150 ticks since rise, OCx on");
        for _ in 0..8 { step(t); }         // draws 5..12 (wrap + 100/200)
        assert_eq!(step(t), (false, false), "draw13: fell 50 ticks ago (<DT) both off");
        assert_eq!(step(t), (false, true), "draw14: 150 ticks since fall, OCxN on");

        // Force-active: OCxREF rises at the mode write; DT delays OCx.
        t.write(&sys, 0x18, 5 << 4);
        assert_eq!(t.post_dt_refs(0), (false, false), "force-active rise held off by DT");
        assert_eq!(step(t), (true, false), "force-active on after DT elapsed");

        // Cleanup: undrive so the global pin word goes quiet.
        t.write(&sys, 0x20, 0);
        t.write(&sys, 0x44, 0);
        t.write(&sys, 0x00, 0);
    }

    // Saturated PWM duties (CCR=0 / CCR>ARR up-counting, CCR>=ARR
    // down-counting): OCxREF never transitions, so no per-period
    // dead-time gap may appear on the constant level. The CNT-
    // distance law is exact only inside the switching range
    // (0<CCR<=ARR up, CCR<ARR down); at saturation the distance is
    // unbounded. CNT-positioned (CEN=0 writes publish), like the
    // pin levels test above. ARR=999, DTG=100, PSC=0 throughout.
    #[test]
    fn tim1_pwm_dt_saturated_duty_pin_levels() {
        let sys = crate::system::test_dummy_system();
        let w = |addr: u32, v: u32| sys.p.write(&sys, addr, 4, v);
        let tim1 = 0x4001_0000u32;
        let gpioa = 0x4002_0000u32;
        let gpiob = 0x4002_0400u32;
        let pa8 = |sys: &crate::system::System| (sys.p.read(&sys, gpioa + 0x10, 4) >> 8) & 1;
        let pb13 = |sys: &crate::system::System| (sys.p.read(&sys, gpiob + 0x10, 4) >> 13) & 1;

        w(gpioa + 0x00, 2 << 16);            // PA8 AF mode
        w(gpioa + 0x24, 1);                  // PA8 AF1 (TIM1_CH1)
        w(gpiob + 0x00, 2 << 26);            // PB13 AF mode
        w(gpiob + 0x24, 1 << 20);            // PB13 AF1 (TIM1_CH1N)
        w(tim1 + 0x28, 0);                   // PSC
        w(tim1 + 0x2C, 999);                 // ARR
        w(tim1 + 0x18, 6 << 4);              // OC1M = PWM1
        w(tim1 + 0x34, 250);                 // CCR1
        w(tim1 + 0x20, 0x01 | 0x04);         // CC1E|CC1NE
        w(tim1 + 0x44, (1 << 15) | 100);     // BDTR: MOE + DTG=100
        w(tim1 + 0x00, 0);                   // CEN=0: CNT-positioned

        let at = |cnt: u32| {
            w(tim1 + 0x24, cnt);
            (pa8(&sys), pb13(&sys))
        };

        // PWM1 CCR=0: OCxREF constant 0 — OCxN constant 1, no gap at wrap.
        w(tim1 + 0x34, 0);
        assert_eq!(at(0), (0, 1), "PWM1 CCR=0: OCxN on at CNT=0");
        assert_eq!(at(50), (0, 1), "PWM1 CCR=0: OCxN on inside first DT window");
        assert_eq!(at(500), (0, 1), "PWM1 CCR=0: OCxN on mid-period");

        // PWM1 CCR>ARR: OCxREF constant 1 — OCx constant 1.
        w(tim1 + 0x34, 1000);
        assert_eq!(at(0), (1, 0), "PWM1 CCR>ARR: OCx on at CNT=0");
        assert_eq!(at(50), (1, 0), "PWM1 CCR>ARR: OCx on inside first DT window");
        assert_eq!(at(999), (1, 0), "PWM1 CCR>ARR: OCx on at CNT=ARR");

        // PWM1 CCR==ARR boundary: real transitions, DT gaps remain.
        w(tim1 + 0x34, 999);
        assert_eq!(at(50), (0, 0), "PWM1 CCR==ARR: gap after wrap rise");
        assert_eq!(at(150), (1, 0), "PWM1 CCR==ARR: narrowed pulse");
        assert_eq!(at(999), (0, 0), "PWM1 CCR==ARR: falls at CNT==CCR");

        // PWM2 swaps the saturated levels.
        w(tim1 + 0x18, 7 << 4);
        w(tim1 + 0x34, 0);
        assert_eq!(at(0), (1, 0), "PWM2 CCR=0: OCx constant 1");
        assert_eq!(at(50), (1, 0), "PWM2 CCR=0: no wrap gap");
        w(tim1 + 0x34, 1000);
        assert_eq!(at(0), (0, 1), "PWM2 CCR>ARR: OCxN constant 1");
        assert_eq!(at(50), (0, 1), "PWM2 CCR>ARR: no wrap gap");

        // Down-counting saturation at CCR>=ARR: OCxREF stays set.
        w(tim1 + 0x18, 6 << 4);
        w(tim1 + 0x34, 999);
        w(tim1 + 0x00, 1 << 4);              // DIR=1, CEN=0
        assert_eq!(at(999), (1, 0), "down PWM1 CCR==ARR: OCx on at reload");
        assert_eq!(at(950), (1, 0), "down PWM1 CCR==ARR: no gap after reload");
        w(tim1 + 0x18, 7 << 4);
        assert_eq!(at(999), (0, 1), "down PWM2 CCR==ARR: OCxN on at reload");
        assert_eq!(at(950), (0, 1), "down PWM2 CCR==ARR: no gap after reload");

        // Cleanup: undrive everything so the global words go quiet.
        w(tim1 + 0x20, 0);
        w(tim1 + 0x44, 0);
        w(tim1 + 0x00, 0);
        w(gpioa + 0x00, 0);
        w(gpiob + 0x00, 0);
    }

    // GPIO IDR reads advance the timers first (live evaluation, the
    // §24 pattern for polled model state): pin levels observed via
    // IDR inside one guest step slice track the counter at the read
    // point, not the last step-end tick. No tick() call between the
    // instruction-count advances and the IDR reads — increments stay
    // <=100 so the advance loop cap never truncates CNT.
    #[test]
    fn tim_idr_read_advances_timer_pins() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let w = |addr: u32, v: u32| sys.p.write(&sys, addr, 4, v);
        let tim1 = 0x4001_0000u32;
        let gpioa = 0x4002_0000u32;
        let gpiob = 0x4002_0400u32;
        let at = |sys: &crate::system::System| {
            ((sys.p.read(&sys, gpioa + 0x10, 4) >> 8) & 1,
             (sys.p.read(&sys, gpiob + 0x10, 4) >> 13) & 1)
        };

        w(gpioa + 0x00, 2 << 16);
        w(gpioa + 0x24, 1);
        w(gpiob + 0x00, 2 << 26);
        w(gpiob + 0x24, 1 << 20);
        w(tim1 + 0x28, 0);
        w(tim1 + 0x2C, 999);
        w(tim1 + 0x18, 6 << 4);              // OC1M = PWM1
        w(tim1 + 0x34, 250);                 // CCR1
        w(tim1 + 0x20, 0x01 | 0x04);         // CC1E|CC1NE
        w(tim1 + 0x44, (1 << 15) | 100);     // MOE + DTG=100
        w(tim1 + 0x00, 1);                   // CEN (CNT reset to 0)
        sys.tick();                          // anchor the timebase

        let bump = |n: u64| {
            crate::system::INSTRUCTION_COUNT.fetch_add(n, Ordering::Relaxed);
        };
        bump(80);
        assert_eq!(at(&sys), (0, 0), "CNT=80: inside DT gap after wrap rise");
        bump(80);
        assert_eq!(at(&sys), (1, 0), "CNT=160: IDR read advanced, OCx on");
        bump(100);
        assert_eq!(at(&sys), (0, 0), "CNT=260: inside DT gap after fall");
        bump(100);
        assert_eq!(at(&sys), (0, 1), "CNT=360: IDR read advanced, OCxN on");

        // Cleanup.
        w(tim1 + 0x20, 0);
        w(tim1 + 0x44, 0);
        w(tim1 + 0x00, 0);
        w(gpioa + 0x00, 0);
        w(gpiob + 0x00, 0);
    }

    // CubeF4 DAC_SignalsGeneration law: TIM6 TRGO (update) is DAC
    // trigger source 0 (TSEL1=000). Triangle phase: DOR follows the
    // triangle counter per TIM6 update; escalator phase: a DMA-staged
    // DHR8R1 sample loads DOR on the next TIM6 update, and a further
    // update with nothing staged latches DMAUDR and holds DOR.
    #[test]
    fn tim6_trgo_routes_to_dac_trigger() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        const TIM6: u32 = 0x4000_1000;
        const DAC: u32 = 0x4000_7400;
        let w = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let r = |a: u32| sys.p.read(&sys, a, 4);
        // TIM6: ARR=9 (period 10 ticks), MMS=000 (update TRGO), CEN.
        w(TIM6 + 0x2C, 9);
        w(TIM6 + 0x00, 1);
        sys.tick(); // anchor timebase
        // Triangle phase: EN1|TEN1|TSEL1=TIM6(0)|WAVE1=10|MAMP1=9.
        w(DAC + 0x00, 1 | (1 << 2) | (0b10 << 6) | (9 << 8));
        w(DAC + 0x08, 0x100); // DHR12R1 staged (ignored by triangle)
        crate::system::INSTRUCTION_COUNT.fetch_add(200, Ordering::Relaxed);
        sys.tick();
        let dor_tri = r(DAC + 0x2C) & 0xFFF;
        assert_ne!(dor_tri, 0, "TIM6 TRGO advances DAC triangle DOR, got 0");
        // Escalator phase: plain wave + DMAEN1; stage one 8-bit sample.
        w(DAC + 0x00, 1 | (1 << 2) | (1 << 12)); // EN1|TEN1|DMAEN1, TSEL=TIM6
        w(DAC + 0x10, 0x99); // DHR8R1 (the DMA beat)
        crate::system::INSTRUCTION_COUNT.fetch_add(200, Ordering::Relaxed);
        sys.tick();
        assert_eq!(r(DAC + 0x2C) & 0xFFF, 0x990, "TIM6 TRGO loads DMA-staged escalator sample");
        // Next update with nothing staged: DMAUDR latches, DOR holds.
        crate::system::INSTRUCTION_COUNT.fetch_add(200, Ordering::Relaxed);
        sys.tick();
        assert_eq!(r(DAC + 0x2C) & 0xFFF, 0x990, "DOR holds on unstaged trigger");
        assert_ne!(r(DAC + 0x34) & (1 << 13), 0, "DMAUDR1 latched");
    }

    // §328 partition-invariance pins: advance(a+b) == advance(a);
    // advance(b) for the bulk advance (any splitting), incl. the old
    // 100-tick cap boundary, prescaler phase, wrap/compare coincidence,
    // down-counting, guest CNT>ARR transients, and the repetition
    // counter. Elapsed time is simulated by rewinding last_tick
    // (delta = instruction_count - last_tick), so no global-counter
    // coupling beyond the read itself.
    #[test]
    fn advance_partition_invariance() {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _g = LOCK.lock().unwrap();
        let sys = crate::system::test_dummy_system();
        type Snap = (u32, u32, u64, u64, [bool; 4], [u64; 4], [u64; 4], u32);
        fn run(sys: &System, name: &str, cfg: &dyn Fn(&mut Timer, &System), parts: &[u64]) -> Snap {
            let mut boxed = Timer::new(name).unwrap();
            let t = boxed.as_any_mut().downcast_mut::<Timer>().unwrap();
            cfg(t, sys);
            for &chunk in parts {
                crate::system::INSTRUCTION_COUNT.fetch_add(chunk, std::sync::atomic::Ordering::Relaxed);
                t.advance(sys);
            }
            (t.cnt, t.sr, t.tick_total, t.trgo_pulses, t.oc_ref, t.dt_rise_tick, t.dt_fall_tick, t.rep_count)
        }
        fn ones(n: u64) -> Vec<u64> { vec![1; n as usize] }
        // Case 1: up + compare toggle + UIE/CC1IE.
        let cfg1 = |t: &mut Timer, s: &System| {
            t.write(s, 0x2C, 999); // ARR
            t.write(s, 0x34, 123); // CCR1
            t.write(s, 0x18, 0x30); // CCMR1 OC1M=toggle
            t.write(s, 0x0C, 0x3); // DIER UIE|CC1IE
            t.write(s, 0x00, 1); // CR1 CEN
        };
        let base = run(&sys, "TIM3", &cfg1, &[2500]);
        assert_eq!(base.0, 500, "cnt 2500 mod 1000");
        assert_ne!(base.1 & 1, 0, "UIF set");
        assert_ne!(base.1 & 2, 0, "CC1IF set");
        assert_eq!(base.3, 2, "two update fires");
        for p in [&[1][..], &[100, 2400][..], &[99, 1, 2400][..], &[1000, 1500][..], &[37, 2463][..]] {
            let parts: Vec<u64> = if p.len() == 1 && p[0] == 1 { ones(2500) } else { p.to_vec() };
            assert_eq!(run(&sys, "TIM3", &cfg1, &parts), base, "case1 partition {:?}", &parts[..parts.len().min(3)]);
        }
        // Case 2: prescaler phase (psc=2 -> 3 insts/tick), remainder kept.
        let cfg2 = |t: &mut Timer, s: &System| {
            t.write(s, 0x2C, 99);
            t.write(s, 0x28, 2);
            t.write(s, 0x00, 1);
        };
        let b2 = run(&sys, "TIM3", &cfg2, &[1000]);
        assert_eq!(b2.2, 333, "floor(1000/3) ticks");
        for parts in [vec![333u64, 333, 334], vec![999, 1], ones(1000)] {
            assert_eq!(run(&sys, "TIM3", &cfg2, &parts), b2, "case2 prescaler partition");
        }
        // Case 3: down-counting.
        let cfg3 = |t: &mut Timer, s: &System| {
            t.write(s, 0x2C, 99);
            t.write(s, 0x24, 50);
            t.write(s, 0x34, 25);
            t.write(s, 0x0C, 0x3);
            t.write(s, 0x00, 0x11); // CEN|DIR
        };
        let b3 = run(&sys, "TIM3", &cfg3, &[250]);
        for parts in [vec![1u64; 250], vec![125, 125], vec![249, 1], vec![51, 199]] {
            assert_eq!(run(&sys, "TIM3", &cfg3, &parts), b3, "case3 down partition");
        }
        // Case 4: coincident UIF+CC1IF (CCR=0 matches on wrap steps).
        let cfg4 = |t: &mut Timer, s: &System| {
            t.write(s, 0x2C, 100);
            t.write(s, 0x34, 0);
            t.write(s, 0x0C, 0x3);
            t.write(s, 0x00, 1);
        };
        let b4 = run(&sys, "TIM3", &cfg4, &[303]);
        assert_eq!(b4.1 & 3, 3, "UIF+CC1IF coincident");
        for parts in [vec![101u64, 202], vec![1, 302], ones(303)] {
            assert_eq!(run(&sys, "TIM3", &cfg4, &parts), b4, "case4 coincident partition");
        }
        // Case 5: old cap boundary (ticks around 100).
        let cfg5 = |t: &mut Timer, s: &System| {
            t.write(s, 0x2C, 10000);
            t.write(s, 0x00, 1);
        };
        let b5 = run(&sys, "TIM3", &cfg5, &[250]);
        for parts in [vec![99u64, 151], vec![100, 150], vec![101, 149], vec![1, 249]] {
            assert_eq!(run(&sys, "TIM3", &cfg5, &parts), b5, "case5 cap-boundary partition");
        }
        // Case 6: repetition counter (TIM1 advanced, RCR=2, MOE on).
        let cfg6 = |t: &mut Timer, s: &System| {
            t.write(s, 0x44, 0x8000); // BDTR MOE
            t.write(s, 0x30, 2); // RCR=2 (rep_count=2)
            t.write(s, 0x2C, 9); // ARR period 10
            t.write(s, 0x34, 5000); // CCR1 > ARR: no matches
            t.write(s, 0x0C, 0x1);
            t.write(s, 0x00, 1);
        };
        let b6 = run(&sys, "TIM1", &cfg6, &[95]);
        assert_eq!(b6.3, 3, "fires at wraps 3,6,9 of 9");
        assert_eq!(b6.7, 2, "rep_count reloaded at last fire");
        for parts in [vec![10u64, 85], vec![9, 86], vec![30, 65], ones(95)] {
            assert_eq!(run(&sys, "TIM1", &cfg6, &parts), b6, "case6 rep partition");
        }
        // Case 7: guest CNT > ARR transient (up walks to 0 first).
        let cfg7 = |t: &mut Timer, s: &System| {
            t.write(s, 0x2C, 999);
            t.write(s, 0x24, 20000);
            t.write(s, 0x00, 1);
        };
        let b7 = run(&sys, "TIM3", &cfg7, &[2500]);
        for parts in [vec![1u64, 2499], vec![2000, 500], ones(2500)] {
            assert_eq!(run(&sys, "TIM3", &cfg7, &parts), b7, "case7 up-transient partition");
        }
        // Case 8: down transient from CNT >> ARR.
        let cfg8 = |t: &mut Timer, s: &System| {
            t.write(s, 0x2C, 99);
            t.write(s, 0x24, 20000);
            t.write(s, 0x34, 25);
            t.write(s, 0x0C, 0x3);
            t.write(s, 0x00, 0x11);
        };
        let b8 = run(&sys, "TIM3", &cfg8, &[25000]);
        for parts in [vec![20001u64, 4999], vec![1, 24999], vec![10000, 15000]] {
            assert_eq!(run(&sys, "TIM3", &cfg8, &parts), b8, "case8 down-transient partition");
        }
    }
}
