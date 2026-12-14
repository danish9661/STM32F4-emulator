//! STM32G474 (and H743) HRTIM1 — Master timer + Timers A-F + Common block,
//! modeled as ONE peripheral object claimed over the whole 0x410-byte
//! window (Master at +0x00, Timers A..F at +0x80..+0x380, Common at
//! +0x380), because the blocks are not independent: the Common block owns
//! the output-enable register (ODSR) and fault inputs, the Master timer's
//! compare/period events reach every timer's set/reset crossbar, and
//! timers trigger each other's outputs through TIMEVNT1..9.
//!
//! Sources (register/bit values cite these, per repo discipline):
//! - G474 SVD `site/vendor/stm32g474.svd`: peripherals HRTIM_Master
//!   @0x40016800 (IRQ 67), HRTIM_TIMA..F @0x40016880..0x40016B00
//!   (IRQs 68,69,70,71,72,74), HRTIM_Common @0x40016B80 (IRQ 73
//!   HRTIM_TIM_FLT). Register offsets/fields as listed in the SVD.
//! - H743 SVD `site/vendor/stm32h743.svd`: same layout at
//!   0x40017400 (Master IRQ 103, A..E 104..108, FLT 109; the H7 SVD has
//!   no TIMF entry — Timer F registers still exist in the window and are
//!   modeled, its IRQ stays unpended on H7 maps).
//! - STM32G4 HAL header `stm32g4xx_hal_hrtim.h` (Arduino core 2.12.0):
//!   TIMEVNT1..9 source attribution per destination timer
//!   (`HRTIM_OUTPUTSET_TIMxEVn_*`), deadtime prescaler ratios
//!   (`HRTIM_TIMDEADTIME_PRESCALERRATIO_*`: DTPRSC 0..7 =
//!   fDTG = fHRCK * {8,4,2,1,1/2,1/4,1/8,1/16}), fault-level encoding
//!   (OUTR FAULTx: 00 none, 01 active, 10 inactive, 11 high-Z).
//!
//! Modeled datapath (the prioritized core):
//! - Prescalers: CK_PSC / CK_PSCx select div in {1,2,6,12,24,36,48,64}
//!   (RM0440/RM0435 clock prescaler table). Counters advance from the
//!   instruction clock (1 tick = 1 virtual instruction / div), exactly
//!   like tim.rs advances from INSTRUCTION_COUNT.
//! - Counters: 16-bit up-counters 0..PER, overflow reloads, repetition
//!   counter (update event every REP+1 periods), one-shot mode
//!   (CONT=0 stops at the first period end). Master counter identical
//!   with MPER/MREP. Compare units CMP1/2/3/4 fire ISR flags + IRQ.
//! - Set/reset crossbar: SETx1R/RSTx1R/SETx2R/RSTx2R evaluated per
//!   event source at register level — own CMP1..4 (bits 3..6), own PER
//!   (bit 2), own update (bit 31), RESYNC (bit 1, from Common CR2
//!   counter-reset writes), SST software set (bit 0, SET writes),
//!   master compares (bits 8..11), master period (bit 7), cross-timer
//!   compares via TIMEVNT1..9 (bits 12..20, HAL-attributed above).
//!   Simultaneous set+reset on one output: reset wins (documented
//!   choice; RM0440 gives reset priority when both events coincide).
//! - Deadtime: OUTR.DTEN inserts DTR (rising) / DTF (falling) deadtime
//!   between the complementary outputs of a timer. A rising latch
//!   blanks the sister output immediately and delays this output by
//!   DTR deadtime ticks (scaled by CK_PSCx div and the DTPRSC ratio —
//!   1 DT tick = 1 counter tick at DTPRSC=DIV1, the pin configuration).
//! - Output enable: Common ODSR gates every output (OENR write-1 sets,
//!   ODISR write-1 clears). Disabled outputs read the OUTR IDLES level.
//!   Polarity (POLx) inverts enabled outputs.
//! - Fault inputs: Common FLTINR1/2 enables + per-timer FLTR gates;
//!   an asserted+enabled fault forces outputs to their OUTR FAULTx
//!   level (high-Z reads 0 through the probe — no tri-state pin model),
//!   sets the Common FLTx flag and pends the FLT IRQ. SYSFLT (bit 5)
//!   never asserts (no system-fault source in the model).
//!
//! Capture units (live datapath): CPT1R/CPT2R latch the timer CNT on
//! the enabled CPTxCR sources — SWCPT (bit 0, software write trigger,
//! self-clears), UDPCPT (bit 1, at the repetition-expired update
//! event; latches PER, the end-of-period count) and EXEV1..10CPT
//! (bits 2..11, external events injected by the harness via
//! `hrtim_inject_event` — the model has no EEFx pin layer, the same
//! seam as tim_inject_capture). CPTx flags (ISR bits 7/8) latch and
//! pend via DIER CPTxIE; CPTxR is read-only on silicon (writes ignored
//! here too) and DIR (bit 16) reads 0 (up-count only). Cross-timer
//! capture trigger bits (CPTxCR[31:12]) stay stored: the HAL header
//! exports no capture-trigger attribution and the SVD blocks do not
//! cover the destination timer's own events, so the mapping is not
//! verifiable from in-repo sources — guessing it would be silent
//! wrongness.
//!
//! Documented stores (read-back correct, no datapath):
//! - Chopper (CHPxR): CHPFRQ's carrier-frequency table is RM0440-only
//!   (not in the in-repo SVD/HAL excerpts), so the carrier phase
//!   cannot be computed honestly; STRTPW/CHPDTY/CHPFRQ store.
//! - Burst mode (BMCR/BMTRG/BMCMPR/BMPER): the burst counter is
//!   clocked by BMCLK (timer counters or external-event pins — the
//!   EEV sources need the absent pin layer) with BMPRSC prescaler
//!   ratios and BMOM continuous/idle modes; a software-trigger-only
//!   subset would mis-model BMSTAT/BMPER timing, so stores stand.
//! - ADC trigger routing (ADCxR/ADCER/ADCUR/ADCPSx): no cross-
//!   peripheral trigger fabric exists (the DMAMUX-less seam documented
//!   in mdma.rs); the ADC models cannot be triggered from here.
//! - Push-pull/single-pulse modes in CR, external-event filtering
//!   (EECRx/EEFxR — EXEV capture reads the unfiltered event; the
//!   filter/latch datapath needs the pin layer), DLL calibration
//!   (DLLCR; DLLRDY never sets), DMA request enables (DIER high bits),
//!   burst-DMA update registers (BDMUPDR/BDTxUPR/BDMADR),
//!   O1STAT/O2STAT/CPPSTAT/IPPSTAT/DLYPRT status bits (read 0),
//!   synchronization inputs.
//! - Timer counters run independently (each from its own CK_PSCx);
//!   silicon's master-synchronous period alignment is not modeled.
//! - Cross-timer events apply at tick-batch granularity: events from
//!   earlier timers in the same tick window reach later timers in the
//!   same batch; the reverse direction applies next tick.

use super::{Peripheral, Peripherals};
use crate::system::{instruction_count, System};

/// CK_PSC divisor table (RM0440 §22.5.5 "Master timer clock prescaler").
const CKPSC_DIV: [u64; 8] = [1, 2, 6, 12, 24, 36, 48, 64];
/// DTPRSC deadtime-clock ratio as (num, den): fDTG = fHRCK * num/den
/// (HAL HRTIM_TIMDEADTIME_PRESCALERRATIO_*, DTPRSC 0..7).
const DTPRSC_RATIO: [(u64, u64); 8] = [(8, 1), (4, 1), (2, 1), (1, 1), (1, 2), (1, 4), (1, 8), (1, 16)];

/// TIMEVNT1..9 attribution per destination timer (HAL G4 header):
/// TIMEVNT[y][n] = (source timer, compare 0..3) whose match drives the
/// TIMEVNT(n+1) bit (SET/RST bit 12+n) of timer y.
const TIMEVNT: [[(usize, usize); 9]; 6] = [
    [(1, 0), (1, 1), (2, 1), (2, 2), (3, 0), (3, 1), (4, 2), (4, 3), (5, 3)], // A
    [(0, 0), (0, 1), (2, 2), (2, 3), (3, 2), (3, 3), (4, 0), (4, 1), (5, 2)], // B
    [(0, 1), (0, 2), (1, 1), (1, 2), (3, 1), (3, 3), (4, 2), (4, 3), (5, 1)], // C
    [(0, 0), (0, 3), (1, 1), (1, 3), (2, 3), (4, 0), (4, 3), (5, 0), (5, 2)], // D
    [(0, 3), (1, 2), (1, 3), (2, 0), (2, 1), (3, 0), (3, 1), (5, 2), (5, 3)], // E
    [(0, 2), (1, 0), (1, 3), (2, 0), (2, 3), (3, 2), (3, 3), (4, 1), (4, 2)], // F
];

const TIMER_X: usize = 6;

#[derive(Clone, Copy, PartialEq)]
enum EvKind {
    Cmp(usize),
    Per,
    Upd, // repetition-expired update (Per + rep==0)
}

struct HtTimer {
    cr: u32,
    isr: u32,
    dier: u32,
    cnt: u16,
    per: u16,
    rep: u8,
    rep_cnt: u8,
    cmp: [u16; 4],
    cmp1c: u16,
    cpt: [u16; 2],
    dt: u32,
    set: [u32; 2],
    rst: [u32; 2],
    eef1: u32,
    eef2: u32,
    rstsrc: u32,
    chp: u32,
    cptcr: [u32; 2],
    outr: u32,
    fltr: u32,
    cr2: u32,
    eef3: u32,
    latch: [bool; 2],
    phys: [bool; 2],
    pend: [Option<u64>; 2], // due instruction count for a delayed rise
    phase: u64,             // prescaler remainder (instructions)
}

impl Default for HtTimer {
    fn default() -> Self {
        Self {
            cr: 0, isr: 0, dier: 0, cnt: 0, per: 0xFFFF, rep: 0, rep_cnt: 0,
            cmp: [0; 4], cmp1c: 0, cpt: [0; 2], dt: 0,
            set: [0; 2], rst: [0; 2], eef1: 0, eef2: 0, rstsrc: 0, chp: 0,
            cptcr: [0; 2], outr: 0, fltr: 0, cr2: 0, eef3: 0,
            latch: [false; 2], phys: [false; 2], pend: [None; 2], phase: 0,
        }
    }
}

struct HtMaster {
    mcr: u32,
    misr: u32,
    mdier: u32,
    cnt: u16,
    per: u16,
    rep: u8,
    rep_cnt: u8,
    cmp: [u16; 4],
    phase: u64,
}

impl Default for HtMaster {
    fn default() -> Self {
        Self { mcr: 0, misr: 0, mdier: 0, cnt: 0, per: 0xFFFF, rep: 0, rep_cnt: 0, cmp: [0; 4], phase: 0 }
    }
}

pub struct Hrtim {
    master: HtMaster,
    timers: [HtTimer; TIMER_X],
    // Common block
    cr1: u32,
    isr: u32, // FLT bits only (DLLRDY/BMPER/SYSFLT never set)
    ier: u32,
    odsr: u32,
    bmcr: u32,
    bmtrg: u32,
    bmcmpr: u32,
    bmper: u32,
    dllcr: u32,
    fltinr1: u32,
    fltinr2: u32,
    misc: [u32; 64], // documented stores: EECR/ADC/BDUPR/FLTINR3-4 window
    // IRQ numbers: [master, A, B, C, D, E, F, FLT]; -1 = unpended.
    irqs: [i32; 8],
    fault_inputs: [bool; 6],
    last_tick: u64,
}

impl Default for Hrtim {
    fn default() -> Self {
        Self {
            master: HtMaster::default(),
            timers: Default::default(),
            cr1: 0, isr: 0, ier: 0, odsr: 0,
            bmcr: 0, bmtrg: 0, bmcmpr: 0, bmper: 0, dllcr: 0,
            fltinr1: 0, fltinr2: 0, misc: [0; 64],
            irqs: [67, 68, 69, 70, 71, 72, 74, 73], // G474 SVD
            fault_inputs: [false; 6],
            last_tick: instruction_count(),
        }
    }
}

impl Hrtim {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // One combined object, claimed only at the Master seat (the
        // mod.rs size special-case gives it the full 0x410 window).
        // The per-timer SVD names return None here.
        if name == "HRTIM_Master" {
            Some(Box::new(Self::default()))
        } else {
            None
        }
    }

    /// Seat the object per chip base (called by mod.rs from_svd):
    /// 0x40016800 = G474 IRQ table, 0x40017400 = H743 IRQ table.
    pub fn set_variant(&mut self, base: u32) {
        if base == 0x4001_7400 {
            self.irqs = [103, 104, 105, 106, 107, 108, -1, 109];
        }
    }

    fn pend(&self, sys: &System, irq: i32) {
        if irq >= 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(irq);
        }
    }

    fn pend_timer(&self, sys: &System, x: usize) {
        let t = &self.timers[x];
        if t.isr & t.dier & 0x7FFF != 0 {
            self.pend(sys, self.irqs[1 + x]);
        }
    }

    /// Latch a capture: CPTxR := val, CPTx flag set, IRQ pends when
    /// DIER.CPTxIE is on (pend_timer's mask covers ISR bits 7/8).
    fn do_capture(&mut self, sys: &System, x: usize, u: usize, val: u16) {
        self.timers[x].cpt[u] = val;
        self.timers[x].isr |= 1 << (7 + u);
        self.pend_timer(sys, x);
    }

    /// Harness external event: fire EXEV `ev` (1..=10) on timer `x`.
    /// Counters advance to the current instruction count first so the
    /// latched CNT is the live one. Units whose CPTCR has EXEVnCPT
    /// capture; others ignore it (EEFxR filtering is not modeled —
    /// see the module doc).
    pub fn inject_event(&mut self, sys: &System, x: usize, ev: u32) {
        if x >= TIMER_X || !(1..=10).contains(&ev) {
            return;
        }
        self.tick2(sys);
        for u in 0..2 {
            if self.timers[x].cptcr[u] & (1 << (1 + ev)) != 0 {
                let cnt = self.timers[x].cnt;
                self.do_capture(sys, x, u, cnt);
            }
        }
    }

    fn pend_master(&self, sys: &System) {
        if self.master.misr & self.master.mdier & 0x7F != 0 {
            self.pend(sys, self.irqs[0]);
        }
    }

    fn pend_common(&self, sys: &System) {
        if self.isr & self.ier & 0x7F != 0 {
            self.pend(sys, self.irqs[7]);
        }
    }

    fn fault_enabled(&self, f: usize) -> bool {
        // FLTINR1: FLT1E bit0, FLT2E bit8, FLT3E bit16, FLT4E bit24.
        // FLTINR2: FLT5E bit0, FLT6E bit8.
        match f {
            0..=3 => (self.fltinr1 >> (f * 8)) & 1 != 0,
            4 => self.fltinr2 & 1 != 0,
            _ => (self.fltinr2 >> 8) & 1 != 0,
        }
    }

    fn fault_bit(f: usize) -> u32 {
        // Common ISR: FLT1..5 bits 0..4, SYSFLT bit5, FLT6 bit6.
        if f < 5 { 1 << f } else { 1 << 6 }
    }

    fn refresh_faults(&mut self, sys: &System) {
        for f in 0..6 {
            if self.fault_inputs[f] && self.fault_enabled(f) {
                self.isr |= Self::fault_bit(f);
            }
        }
        self.pend_common(sys);
    }

    /// Harness fault input (the FLTx pin): assert/deassert fault f (0..5).
    pub fn set_fault_input(&mut self, sys: &System, f: usize, level: bool) {
        if f >= 6 { return; }
        self.fault_inputs[f] = level;
        self.refresh_faults(sys);
    }

    /// Any asserted+enabled fault routed to timer x (FLTR bit f).
    fn fault_active(&self, x: usize) -> bool {
        let t = &self.timers[x];
        (0..6).any(|f| self.fault_inputs[f] && self.fault_enabled(f) && (t.fltr >> f) & 1 != 0)
    }

    fn fault_mode(t: &HtTimer, o: usize) -> u32 {
        // OUTR FAULT1 bits[5:4], FAULT2 bits[21:20]: 0 none, 1 active,
        // 2 inactive, 3 high-Z (HAL HRTIM_OUTPUTFAULTLEVEL_*).
        if o == 0 { (t.outr >> 4) & 3 } else { (t.outr >> 20) & 3 }
    }

    fn dead_inst(t: &HtTimer, rising: bool) -> u64 {
        let counts = if rising { (t.dt & 0x1FF) as u64 } else { ((t.dt >> 16) & 0x1FF) as u64 };
        let div = CKPSC_DIV[(t.cr & 7) as usize];
        let (num, den) = DTPRSC_RATIO[((t.dt >> 10) & 7) as usize];
        // 1 deadtime tick = div/ (num/den) instructions at counter rate
        // (fDTG = fHRCK*num/den; counter tick = div instructions).
        let v = counts * div * den / num.max(1);
        v
    }

    fn flush_one(&mut self, x: usize, o: usize, now: u64) {
        let t = &mut self.timers[x];
        if let Some(due) = t.pend[o] {
            if now >= due {
                t.pend[o] = None;
                t.phys[o] = true;
            }
        }
    }

    fn flush_all(&mut self, now: u64) {
        for x in 0..TIMER_X {
            for o in 0..2 {
                self.flush_one(x, o, now);
            }
        }
    }

    /// Apply a new latch level to output (x, o) with deadtime insertion.
    fn apply_latch(&mut self, x: usize, o: usize, newv: bool, now: u64) {
        let t = &mut self.timers[x];
        if t.latch[o] == newv {
            return;
        }
        t.latch[o] = newv;
        let dten = t.outr & (1 << 8) != 0;
        if !dten {
            t.pend[o] = None;
            t.phys[o] = newv;
            return;
        }
        if newv {
            // Rising: sister output blanks now, this one after DTR.
            let other = 1 - o;
            t.phys[other] = false;
            t.pend[other] = None;
            let d = Self::dead_inst(t, true);
            if d == 0 {
                t.phys[o] = true;
                t.pend[o] = None;
            } else {
                t.phys[o] = false;
                t.pend[o] = Some(now + d);
            }
        } else {
            t.pend[o] = None;
            t.phys[o] = false;
        }
    }

    fn oden(&self, x: usize, o: usize) -> bool {
        // ODSR bit: TA1=0, TA2=1, TB1=2, ... TF2=11.
        (self.odsr >> (x * 2 + o)) & 1 != 0
    }

    /// Physical (pin) level of output o of timer x (0=A..5=F), after
    /// enable gating, deadtime, fault forcing and polarity. Fault
    /// high-Z reads 0 (documented: no tri-state pin model). This is
    /// the harness probe (tim_pwm-style); no MMIO register exposes it.
    pub fn output_level(&mut self, x: usize, o: usize) -> u32 {
        if x >= TIMER_X || o > 1 { return 0; }
        let now = instruction_count();
        self.flush_one(x, o, now);
        self.flush_one(x, 1 - o, now);
        let t = &self.timers[x];
        if self.fault_active(x) {
            match Self::fault_mode(t, o) {
                1 => return 1,
                2 | 3 => return 0,
                _ => {}
            }
        }
        if !self.oden(x, o) {
            // Idle level: IDLES1 bit3, IDLES2 bit19.
            let bit = if o == 0 { 3 } else { 19 };
            return ((t.outr >> bit) & 1) as u32;
        }
        let mut v = t.phys[o];
        let polbit = if o == 0 { 1 } else { 17 };
        if (t.outr >> polbit) & 1 != 0 {
            v = !v;
        }
        v as u32
    }

    /// Advance one 16-bit up-counter by `ticks` counter ticks, collecting
    /// compare/period events with their tick offset in the window.
    /// Returns true when a one-shot (CONT=0) period ended the run.
    fn step_counter(
        cnt: &mut u16,
        per: u16,
        cmps: &[u16; 4],
        mut ticks: u64,
        cont: bool,
        evs: &mut Vec<(u64, EvKind)>,
    ) -> bool {
        let period = per as u64 + 1;
        let mut elapsed: u64 = 0;
        while ticks > 0 {
            let cur = *cnt as u64;
            let mut jump = ticks;
            let mut fire: Option<EvKind> = None;
            for (i, &c) in cmps.iter().enumerate() {
                let c = c as u64;
                if c > cur && c <= per as u64 {
                    let d = c - cur;
                    if d <= jump { // == window end still fires this tick
                        jump = d;
                        fire = Some(EvKind::Cmp(i));
                    }
                }
            }
            let to_wrap = period - cur; // ticks until cnt wraps to 0
            if to_wrap < jump || (to_wrap == jump && fire.is_none()) {
                jump = to_wrap;
                fire = Some(EvKind::Per);
            }
            *cnt = (((cur + jump) % period) as u64) as u16;
            elapsed += jump;
            ticks -= jump;
            if let Some(f) = fire {
                match f {
                    EvKind::Per => {
                        evs.push((elapsed, EvKind::Per));
                        // CMPx == 0 matches at the wrap instant.
                        for i in 0..4 {
                            if cmps[i] == 0 {
                                evs.push((elapsed, EvKind::Cmp(i)));
                            }
                        }
                        if !cont {
                            return true;
                        }
                    }
                    other => evs.push((elapsed, other)),
                }
            }
        }
        false
    }

    fn crossbar_hit(reg: u32, dst: usize, ev: &EvSrc) -> bool {
        match *ev {
            EvSrc::MasterCmp(i) => (reg >> (8 + i)) & 1 != 0,
            EvSrc::MasterPer => (reg >> 7) & 1 != 0,
            EvSrc::TimerCmp { t, c } => {
                if t == dst {
                    (reg >> (3 + c)) & 1 != 0
                } else {
                    TIMEVNT[dst].iter().position(|&s| s == (t, c))
                        .map_or(false, |n| (reg >> (12 + n)) & 1 != 0)
                }
            }
            EvSrc::TimerPer { t } => t == dst && (reg >> 2) & 1 != 0,
            EvSrc::TimerUpd { t } => t == dst && (reg >> 31) & 1 != 0,
        }
    }

    fn tick2(&mut self, sys: &System) {
        let now = instruction_count();
        let dt = now.wrapping_sub(self.last_tick);
        if dt == 0 {
            return;
        }
        self.last_tick = now;
        self.flush_all(now);
        self.refresh_faults(sys);

        // ---- Master counter ----
        let mut mev: Vec<EvSrc> = Vec::new();
        if self.master.mcr & (1 << 16) != 0 {
            let div = CKPSC_DIV[(self.master.mcr & 7) as usize];
            let total = self.master.phase + dt;
            let ticks = total / div;
            self.master.phase = total % div;
            if ticks > 0 {
                let cont = self.master.mcr & (1 << 3) != 0;
                let mut evs: Vec<(u64, EvKind)> = Vec::new();
                let stopped = Self::step_counter(
                    &mut self.master.cnt, self.master.per, &self.master.cmp, ticks, cont, &mut evs,
                );
                for (_, e) in evs {
                    match e {
                        EvKind::Cmp(i) => {
                            self.master.misr |= 1 << i;
                            mev.push(EvSrc::MasterCmp(i));
                        }
                        EvKind::Per => {
                            mev.push(EvSrc::MasterPer);
                            if self.master.rep_cnt == 0 {
                                self.master.misr |= (1 << 4) | (1 << 6); // MREP|MUPD
                                self.master.rep_cnt = self.master.rep;
                            } else {
                                self.master.rep_cnt -= 1;
                            }
                        }
                        EvKind::Upd => {}
                    }
                }
                if stopped {
                    self.master.mcr &= !(1 << 16);
                }
                self.pend_master(sys);
            }
        }

        // ---- Sub-timers ----
        let mut tev: Vec<EvSrc> = Vec::new();
        for x in 0..TIMER_X {
            let cen_bit = 17 + x;
            if self.master.mcr & (1 << cen_bit) == 0 {
                continue;
            }
            let div = CKPSC_DIV[(self.timers[x].cr & 7) as usize];
            let total = self.timers[x].phase + dt;
            let ticks = total / div;
            self.timers[x].phase = total % div;
            if ticks == 0 {
                continue;
            }
            let cont = self.timers[x].cr & (1 << 3) != 0;
            let mut evs: Vec<(u64, EvKind)> = Vec::new();
            let stopped = Self::step_counter(
                &mut self.timers[x].cnt, self.timers[x].per, &self.timers[x].cmp, ticks, cont, &mut evs,
            );
            for (_, e) in evs {
                match e {
                    EvKind::Cmp(i) => {
                        self.timers[x].isr |= 1 << i;
                        tev.push(EvSrc::TimerCmp { t: x, c: i });
                    }
                    EvKind::Per => {
                        tev.push(EvSrc::TimerPer { t: x });
                        if self.timers[x].rep_cnt == 0 {
                            self.timers[x].isr |= (1 << 4) | (1 << 6); // REP|UPD
                            self.timers[x].rep_cnt = self.timers[x].rep;
                            tev.push(EvSrc::TimerUpd { t: x });
                            // UDPCPT: capture at the update event. The
                            // batch has already advanced past the wrap,
                            // so the latched value is PER (the
                            // end-of-period count) — documented.
                            for u in 0..2 {
                                if self.timers[x].cptcr[u] & (1 << 1) != 0 {
                                    let per = self.timers[x].per;
                                    self.do_capture(sys, x, u, per);
                                }
                            }
                        } else {
                            self.timers[x].rep_cnt -= 1;
                        }
                    }
                    EvKind::Upd => {}
                }
            }
            if stopped {
                self.master.mcr &= !(1 << cen_bit);
            }
            self.pend_timer(sys, x);
        }

        // ---- Set/reset crossbar (batch application, reset priority) ----
        if !mev.is_empty() || !tev.is_empty() {
            for x in 0..TIMER_X {
                for o in 0..2 {
                    let setreg = self.timers[x].set[o];
                    let rstreg = self.timers[x].rst[o];
                    let mut s = false;
                    let mut r = false;
                    for ev in mev.iter().chain(tev.iter()) {
                        if Self::crossbar_hit(setreg, x, ev) { s = true; }
                        if Self::crossbar_hit(rstreg, x, ev) { r = true; }
                    }
                    if s {
                        self.timers[x].isr |= if o == 0 { 1 << 9 } else { 1 << 11 };
                    }
                    if r {
                        self.timers[x].isr |= if o == 0 { 1 << 10 } else { 1 << 12 };
                    }
                    if s || r {
                        self.pend_timer(sys, x);
                        if r {
                            self.apply_latch(x, o, false, now);
                        } else if s {
                            self.apply_latch(x, o, true, now);
                        }
                    }
                }
            }
        }
    }

    fn timer_read(&mut self, x: usize, off: u32) -> u32 {
        let t = &self.timers[x];
        match off {
            0x00 => t.cr,
            0x04 => t.isr,
            0x0C => t.dier,
            0x10 => t.cnt as u32,
            0x14 => t.per as u32,
            0x18 => t.rep as u32,
            0x1C => t.cmp[0] as u32,
            0x20 => t.cmp1c as u32 | ((t.rep as u32) << 16),
            0x24 => t.cmp[1] as u32,
            0x28 => t.cmp[2] as u32,
            0x2C => t.cmp[3] as u32,
            0x30 => t.cpt[0] as u32,
            0x34 => t.cpt[1] as u32,
            0x38 => t.dt,
            0x3C => t.set[0],
            0x40 => t.rst[0],
            0x44 => t.set[1],
            0x48 => t.rst[1],
            0x4C => t.eef1,
            0x50 => t.eef2,
            0x54 => t.rstsrc,
            0x58 => t.chp,
            0x5C => t.cptcr[0],
            0x60 => t.cptcr[1],
            0x64 => t.outr,
            0x68 => t.fltr,
            0x6C => t.cr2,
            0x70 => t.eef3,
            _ => 0,
        }
    }

    fn timer_write(&mut self, sys: &System, x: usize, off: u32, v: u32) {
        match off {
            0x00 => self.timers[x].cr = v,
            0x08 => {
                self.timers[x].isr &= !v;
                self.pend_timer(sys, x);
            }
            0x0C => self.timers[x].dier = v,
            0x10 => self.timers[x].cnt = (v & 0xFFFF) as u16,
            0x14 => self.timers[x].per = (v & 0xFFFF) as u16,
            0x18 => self.timers[x].rep = (v & 0xFF) as u8,
            0x1C => self.timers[x].cmp[0] = (v & 0xFFFF) as u16,
            0x20 => {
                self.timers[x].cmp1c = (v & 0xFFFF) as u16;
                self.timers[x].rep = ((v >> 16) & 0xFF) as u8;
            }
            0x24 => self.timers[x].cmp[1] = (v & 0xFFFF) as u16,
            0x28 => self.timers[x].cmp[2] = (v & 0xFFFF) as u16,
            0x2C => self.timers[x].cmp[3] = (v & 0xFFFF) as u16,
            0x30 | 0x34 => { /* CPT1R/CPT2R are read-only (capture values) */ }
            0x38 => self.timers[x].dt = v,
            0x3C | 0x40 | 0x44 | 0x48 => {
                let o = if off >= 0x44 { 1 } else { 0 };
                let is_set = off == 0x3C || off == 0x44;
                if is_set {
                    self.timers[x].set[o] = v;
                } else {
                    self.timers[x].rst[o] = v;
                }
                // SST (bit 0 of SETxR): software set takes effect now.
                if is_set && v & 1 != 0 {
                    let now = instruction_count();
                    self.timers[x].isr |= if o == 0 { 1 << 9 } else { 1 << 11 };
                    self.apply_latch(x, o, true, now);
                    self.pend_timer(sys, x);
                }
            }
            0x4C => self.timers[x].eef1 = v,
            0x50 => self.timers[x].eef2 = v,
            0x54 => self.timers[x].rstsrc = v,
            0x58 => self.timers[x].chp = v,
            0x5C | 0x60 => {
                let u = if off == 0x60 { 1 } else { 0 };
                // SWCPT (bit 0): software capture trigger — captures
                // now and self-clears in the stored register.
                let sw = v & 1 != 0;
                self.timers[x].cptcr[u] = v & !1;
                if sw {
                    self.tick2(sys);
                    let cnt = self.timers[x].cnt;
                    self.do_capture(sys, x, u, cnt);
                }
            }
            0x64 => self.timers[x].outr = v,
            0x68 => {
                self.timers[x].fltr = v;
                self.refresh_faults(sys);
            }
            0x6C => self.timers[x].cr2 = v,
            0x70 => self.timers[x].eef3 = v,
            _ => {}
        }
    }

    fn master_read(&self, off: u32) -> u32 {
        let m = &self.master;
        match off {
            0x00 => m.mcr,
            0x04 => m.misr,
            0x0C => m.mdier,
            0x10 => m.cnt as u32,
            0x14 => m.per as u32,
            0x18 => m.rep as u32,
            0x1C => m.cmp[0] as u32,
            0x24 => m.cmp[1] as u32,
            0x28 => m.cmp[2] as u32,
            0x2C => m.cmp[3] as u32,
            _ => 0,
        }
    }

    fn master_write(&mut self, sys: &System, off: u32, v: u32) {
        let m = &mut self.master;
        match off {
            0x00 => m.mcr = v,
            0x08 => {
                m.misr &= !v;
                self.pend_master(sys);
            }
            0x0C => m.mdier = v,
            0x10 => m.cnt = (v & 0xFFFF) as u16,
            0x14 => m.per = (v & 0xFFFF) as u16,
            0x18 => m.rep = (v & 0xFF) as u8,
            0x1C => m.cmp[0] = (v & 0xFFFF) as u16,
            0x24 => m.cmp[1] = (v & 0xFFFF) as u16,
            0x28 => m.cmp[2] = (v & 0xFFFF) as u16,
            0x2C => m.cmp[3] = (v & 0xFFFF) as u16,
            _ => {}
        }
    }

    fn common_read(&self, off: u32) -> u32 {
        match off {
            0x00 => self.cr1,
            0x08 => self.isr,
            0x10 => self.ier,
            0x14 => 0, // OENR reads 0 (write-only command register)
            0x18 => 0, // ODISR read 0
            0x1C => self.odsr,
            0x20 => self.bmcr,
            0x24 => self.bmtrg,
            0x28 => self.bmcmpr,
            0x2C => self.bmper,
            0x4C => self.dllcr,
            0x50 => self.fltinr1,
            0x54 => self.fltinr2,
            _ => {
                if (0x30..0x90).contains(&off) {
                    self.misc[((off - 0x30) >> 2) as usize]
                } else {
                    0
                }
            }
        }
    }

    fn common_write(&mut self, sys: &System, off: u32, v: u32) {
        match off {
            0x00 => self.cr1 = v,
            0x04 => {
                // CR2: SWU bits 0..6 = software update, RST bits 8..14 =
                // counter reset (+ RESYNC crossbar), SWP bits 16..21 stored.
                let now = instruction_count();
                if v & (1 << 0) != 0 {
                    self.master.misr |= 1 << 6;
                    self.pend_master(sys);
                }
                for x in 0..TIMER_X {
                    if v & (1 << (1 + x)) != 0 {
                        self.timers[x].isr |= 1 << 6; // UPD
                        self.pend_timer(sys, x);
                    }
                }
                if v & (1 << 8) != 0 {
                    self.master.cnt = 0;
                }
                for x in 0..TIMER_X {
                    if v & (1 << (9 + x)) != 0 {
                        self.timers[x].cnt = 0;
                        // RESYNC (bit 1) crossbar fires for this timer.
                        for o in 0..2 {
                            if self.timers[x].rst[o] & (1 << 1) != 0 {
                                self.timers[x].isr |= if o == 0 { 1 << 10 } else { 1 << 12 };
                                self.apply_latch(x, o, false, now);
                            }
                            if self.timers[x].set[o] & (1 << 1) != 0 {
                                self.timers[x].isr |= if o == 0 { 1 << 9 } else { 1 << 11 };
                                self.apply_latch(x, o, true, now);
                            }
                        }
                        self.pend_timer(sys, x);
                    }
                }
            }
            0x0C => {
                self.isr &= !v;
                self.pend_common(sys);
            }
            0x10 => {
                self.ier = v;
                self.pend_common(sys);
            }
            0x14 => self.odsr |= v & 0xFFF,          // OENR write-1 set
            0x18 => self.odsr &= !(v & 0xFFF),        // ODISR write-1 clear
            0x1C => { /* ODSR is read-only */ }
            0x20 => self.bmcr = v & !(1u32 << 31),      // BMSTAT read-only, stays 0
            0x24 => self.bmtrg = v,
            0x28 => self.bmcmpr = v & 0xFFFF,
            0x2C => self.bmper = v & 0xFFFF,
            0x4C => self.dllcr = v,
            0x50 => {
                self.fltinr1 = v;
                self.refresh_faults(sys);
            }
            0x54 => {
                self.fltinr2 = v;
                self.refresh_faults(sys);
            }
            _ => {
                if (0x30..0x90).contains(&off) {
                    self.misc[((off - 0x30) >> 2) as usize] = v;
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum EvSrc {
    MasterCmp(usize),
    MasterPer,
    TimerCmp { t: usize, c: usize },
    TimerPer { t: usize },
    TimerUpd { t: usize },
}

impl Peripheral for Hrtim {
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        if offset < 0x80 {
            self.master_read(offset)
        } else if offset < 0x380 {
            let x = ((offset - 0x80) >> 7) as usize;
            if x < TIMER_X {
                self.timer_read(x, offset & 0x7F)
            } else {
                0
            }
        } else {
            self.common_read(offset - 0x380)
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if offset < 0x80 {
            self.master_write(sys, offset, value);
        } else if offset < 0x380 {
            let x = ((offset - 0x80) >> 7) as usize;
            if x < TIMER_X {
                self.timer_write(sys, x, offset & 0x7F, value);
            }
        } else {
            self.common_write(sys, offset - 0x380, value);
        }
    }

    fn tick(&mut self, sys: &System) {
        self.tick2(sys);
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// Harness = the EEFx pin: fire external event `ev` (1..=10) on
/// timer `timer` (0=A..5=F). Capture units with EXEVnCPT enabled
/// latch CNT (see `Hrtim::inject_event`). No-op when no HRTIM block
/// is claimed. Returns true iff a capture fired.
pub fn hrtim_inject_event(sys: &System, timer: u32, ev: u32) -> bool {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(h) = b.as_any_mut().downcast_mut::<Hrtim>() {
            let x = timer as usize;
            if x >= TIMER_X || !(1..=10).contains(&ev) {
                return false;
            }
            let before = h.timers[x].isr;
            h.inject_event(sys, x, ev);
            return h.timers[x].isr & !before & 0x180 != 0;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::{test_dummy_system, INSTRUCTION_COUNT};
    use std::rc::Rc;
    use std::sync::atomic::Ordering::Relaxed;

    const MST: u32 = 0x4001_6800;
    const TA: u32 = MST + 0x80;
    const TB: u32 = MST + 0x100;
    const COM: u32 = MST + 0x380;

    fn g474() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32g474.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn tick(p: &Peripherals, sys: &Rc<System>) {
        for slot in &p.peripherals {
            if slot.start == MST {
                slot.peripheral.borrow_mut().tick(sys);
            }
        }
    }

    fn adv(p: &Peripherals, sys: &Rc<System>, n: u64) {
        INSTRUCTION_COUNT.fetch_add(n, Relaxed);
        tick(p, sys);
    }

    fn out(p: &Peripherals, x: usize, o: usize) -> u32 {
        for slot in &p.peripherals {
            if slot.start == MST {
                let mut b = slot.peripheral.borrow_mut();
                return b.as_any_mut().downcast_mut::<Hrtim>().unwrap().output_level(x, o);
            }
        }
        panic!("no HRTIM slot");
    }

    fn fault(p: &Peripherals, sys: &Rc<System>, f: usize, lvl: bool) {
        for slot in &p.peripherals {
            if slot.start == MST {
                slot.peripheral.borrow_mut().as_any_mut()
                    .downcast_mut::<Hrtim>().unwrap().set_fault_input(sys, f, lvl);
            }
        }
    }

    #[test]
    fn reset_reads_zero() {
        let p = g474();
        let sys = test_dummy_system();
        assert_eq!(p.read(&sys, MST + 0x00, 4), 0, "MCR reset");
        assert_eq!(p.read(&sys, MST + 0x10, 4), 0, "MCNT reset");
        assert_eq!(p.read(&sys, TA + 0x14, 4), 0xFFFF, "PERA reset full-range");
        assert_eq!(p.read(&sys, COM + 0x1C, 4), 0, "ODSR reset (outputs disabled)");
        assert_eq!(p.read(&sys, COM + 0x08, 4), 0, "common ISR reset");
        assert_eq!(out(&p, 0, 0), 0, "TA1 idle at reset");
    }

    #[test]
    fn master_counter_advances_and_repeats() {
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, MST + 0x14, 4, 99); // MPER
        p.write(&sys, MST + 0x00, 4, (1 << 3) | (1 << 16)); // CONT|MCEN
        adv(&p, &sys, 150);
        assert_eq!(p.read(&sys, MST + 0x10, 4), 50, "MCNT = 150 mod 100");
        assert_ne!(p.read(&sys, MST + 0x04, 4) & (1 << 4), 0, "MREP fired at wrap");
    }

    #[test]
    fn timer_compare_event_and_irq() {
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, TA + 0x00, 4, 1 << 3); // TIMACR CONT
        p.write(&sys, TA + 0x14, 4, 99); // PERA
        p.write(&sys, TA + 0x1C, 4, 10); // CMP1A
        p.write(&sys, TA + 0x0C, 4, 1); // DIER CMP1IE
        p.write(&sys, MST + 0x00, 4, 1 << 17); // TACEN
        adv(&p, &sys, 15);
        assert_eq!(p.read(&sys, TA + 0x10, 4), 15, "CNTA advanced");
        assert_ne!(p.read(&sys, TA + 0x04, 4) & 1, 0, "CMP1 flag");
        assert!(sys.p.nvic.borrow().irq_pending(68), "HRTIM_TIMA IRQ pends on compare");
    }

    #[test]
    fn prescaler_divides_counter() {
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, TA + 0x00, 4, (1 << 3) | 1); // CONT | CK_PSCx=/2
        p.write(&sys, TA + 0x14, 4, 999);
        p.write(&sys, MST + 0x00, 4, 1 << 17);
        adv(&p, &sys, 100);
        assert_eq!(p.read(&sys, TA + 0x10, 4), 50, "CNTA = 100 inst / 2");
    }

    #[test]
    fn output_enable_gates_and_idle_level() {
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, TA + 0x00, 4, 1 << 3); // CONT
        p.write(&sys, TA + 0x14, 4, 99);
        p.write(&sys, TA + 0x1C, 4, 10); // CMP1A
        p.write(&sys, TA + 0x3C, 4, 1 << 3); // SETA1R: own CMP1
        p.write(&sys, MST + 0x00, 4, 1 << 17); // TACEN
        adv(&p, &sys, 15);
        assert_eq!(out(&p, 0, 0), 0, "disabled output stays at idle 0 despite set event");
        p.write(&sys, COM + 0x14, 4, 1); // OENR TA1OEN
        assert_eq!(out(&p, 0, 0), 1, "enabled output follows latch");
        p.write(&sys, COM + 0x18, 4, 1); // ODISR TA1ODIS
        p.write(&sys, TA + 0x64, 4, 1 << 3); // OUTAR IDLES1=1
        assert_eq!(out(&p, 0, 0), 1, "disabled output reads IDLES level");
        p.write(&sys, TA + 0x64, 4, 0);
        assert_eq!(out(&p, 0, 0), 0, "IDLES=0 reads 0");
    }

    #[test]
    fn deadtime_delays_rising_edge() {
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, TA + 0x00, 4, 1 << 3); // CONT, CK_PSCx=/1
        p.write(&sys, TA + 0x14, 4, 99); // PERA
        p.write(&sys, TA + 0x1C, 4, 10); // CMP1A -> SET
        p.write(&sys, TA + 0x38, 4, (3 << 10) | 5); // DTAR: DTPRSC=DIV1, DTR=5
        p.write(&sys, TA + 0x64, 4, 1 << 8); // OUTAR DTEN
        p.write(&sys, TA + 0x3C, 4, 1 << 3); // SETA1R CMP1
        p.write(&sys, TA + 0x40, 4, 1 << 2); // RSTA1R PER
        p.write(&sys, COM + 0x14, 4, 1); // OENR TA1
        p.write(&sys, MST + 0x00, 4, 1 << 17); // TACEN
        adv(&p, &sys, 10); // CMP1 fires; deadtime window opens
        assert_eq!(out(&p, 0, 0), 0, "TA1 blanked during deadtime");
        adv(&p, &sys, 4);
        assert_eq!(out(&p, 0, 0), 0, "still in 5-tick deadtime");
        adv(&p, &sys, 1);
        assert_eq!(out(&p, 0, 0), 1, "TA1 rises after DTR=5 ticks");
        adv(&p, &sys, 85); // cnt 15 -> 100: wrap -> PER resets TA1
        assert_eq!(out(&p, 0, 0), 0, "TA1 reset at period");
    }

    #[test]
    fn master_compare_sets_timer_output() {
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, MST + 0x14, 4, 99); // MPER
        p.write(&sys, MST + 0x1C, 4, 20); // MCMP1R
        p.write(&sys, TA + 0x3C, 4, 1 << 8); // SETA1R MSTCMP1
        p.write(&sys, COM + 0x14, 4, 1); // OENR TA1
        p.write(&sys, MST + 0x00, 4, (1 << 3) | (1 << 16)); // CONT|MCEN
        adv(&p, &sys, 25);
        assert_eq!(out(&p, 0, 0), 1, "master CMP1 set TA1 via crossbar");
    }

    #[test]
    fn cross_timer_timevnt_sets_output() {
        let p = g474();
        let sys = test_dummy_system();
        // Timer B runs; its CMP1 is TIMEVNT1 for Timer A (HAL attribution).
        p.write(&sys, TB + 0x00, 4, 1 << 3); // CONT
        p.write(&sys, TB + 0x14, 4, 99);
        p.write(&sys, TB + 0x1C, 4, 10); // CMP1B
        p.write(&sys, TA + 0x3C, 4, 1 << 12); // SETA1R TIMEVNT1
        p.write(&sys, COM + 0x14, 4, 1); // OENR TA1
        p.write(&sys, MST + 0x00, 4, 1 << 18); // TBCEN
        adv(&p, &sys, 15);
        assert_eq!(out(&p, 0, 0), 1, "TIMB CMP1 set TA1 via TIMEVNT1");
    }

    #[test]
    fn fault_forces_output_and_clears() {
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, COM + 0x50, 4, 1); // FLTINR1 FLT1E
        p.write(&sys, COM + 0x10, 4, 1); // IER FLT1IE
        p.write(&sys, TA + 0x68, 4, 1); // FLTAR FLT1EN
        p.write(&sys, TA + 0x64, 4, 2 << 4); // OUTAR FAULT1=inactive
        p.write(&sys, COM + 0x14, 4, 1); // OENR TA1
        p.write(&sys, TA + 0x3C, 4, 1); // SETA1R SST software set
        assert_eq!(out(&p, 0, 0), 1, "TA1 active before fault");
        fault(&p, &sys, 0, true);
        assert_eq!(out(&p, 0, 0), 0, "fault forces TA1 inactive");
        assert_ne!(p.read(&sys, COM + 0x08, 4) & 1, 0, "common FLT1 flag");
        assert!(sys.p.nvic.borrow().irq_pending(73), "HRTIM FLT IRQ pends");
        fault(&p, &sys, 0, false);
        p.write(&sys, COM + 0x0C, 4, 1); // ICR FLT1C
        assert_eq!(p.read(&sys, COM + 0x08, 4) & 1, 0, "FLT1 cleared via ICR");
        assert_eq!(out(&p, 0, 0), 1, "TA1 restored after fault clears");
    }

    fn inject(p: &Peripherals, sys: &Rc<System>, t: u32, ev: u32) -> bool {
        // Scan the LOCAL map like fault() does (the free fn scans
        // sys.p, whose dummy map has no HRTIM block; the free fn is
        // pinned end-to-end in site/test_hrtim_capture.mjs).
        for slot in &p.peripherals {
            if slot.start == MST {
                let mut b = slot.peripheral.borrow_mut();
                let h = b.as_any_mut().downcast_mut::<Hrtim>().unwrap();
                if (t as usize) >= TIMER_X {
                    return false;
                }
                let before = h.timers[t as usize].isr;
                h.inject_event(sys, t as usize, ev);
                return h.timers[t as usize].isr & !before & 0x180 != 0;
            }
        }
        false
    }

    #[test]
    fn capture_sw_captures_cnt_and_flags() {
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, TA + 0x10, 4, 0x1234); // CNTA preset
        p.write(&sys, TA + 0x0C, 4, 1 << 7); // DIER CPT1IE
        p.write(&sys, TA + 0x5C, 4, 1); // CPT1ACR SWCPT
        assert_eq!(p.read(&sys, TA + 0x30, 4), 0x1234, "CPT1A latched CNT");
        assert_ne!(p.read(&sys, TA + 0x04, 4) & (1 << 7), 0, "CPT1 flag");
        assert!(sys.p.nvic.borrow().irq_pending(68), "CPT1IE pends TIMA IRQ");
        assert_eq!(p.read(&sys, TA + 0x5C, 4) & 1, 0, "SWCPT self-clears");
        // ICR clears the flag (CPT1C bit 7).
        p.write(&sys, TA + 0x08, 4, 1 << 7);
        assert_eq!(p.read(&sys, TA + 0x04, 4) & (1 << 7), 0, "CPT1 cleared via ICR");
    }

    #[test]
    fn capture_exev_via_harness_inject() {
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, TA + 0x00, 4, 1 << 3); // CONT
        p.write(&sys, TA + 0x14, 4, 999); // PERA
        p.write(&sys, TA + 0x10, 4, 0x120); // CNTA
        p.write(&sys, TA + 0x5C, 4, 1 << 4); // CPT1ACR EXEV3CPT (bit 1+3)
        p.write(&sys, MST + 0x00, 4, 1 << 17); // TACEN
        adv(&p, &sys, 5);
        assert!(inject(&p, &sys, 0, 3), "EXEV3 fires a capture");
        assert_eq!(p.read(&sys, TA + 0x30, 4) & 0xFFFF, 0x125, "CPT1A = live CNT");
        assert_ne!(p.read(&sys, TA + 0x04, 4) & (1 << 7), 0, "CPT1 flag from EXEV");
        // EXEV2 is not enabled on this unit: no capture, value kept.
        p.write(&sys, TA + 0x10, 4, 0x200);
        assert!(!inject(&p, &sys, 0, 2), "disabled EXEV2 declines");
        assert_eq!(p.read(&sys, TA + 0x30, 4) & 0xFFFF, 0x125, "value unchanged");
        assert!(!inject(&p, &sys, 9, 3), "bad timer declines");
        assert!(!inject(&p, &sys, 0, 11), "bad event declines");
    }

    #[test]
    fn capture_upd_latches_period() {
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, TA + 0x00, 4, 1 << 3); // CONT
        p.write(&sys, TA + 0x14, 4, 99); // PERA
        p.write(&sys, TA + 0x60, 4, 1 << 1); // CPT2ACR UDPCPT
        p.write(&sys, MST + 0x00, 4, 1 << 17); // TACEN
        adv(&p, &sys, 100); // one full period -> update event
        assert_eq!(p.read(&sys, TA + 0x34, 4) & 0xFFFF, 99, "CPT2A = PER at update");
        assert_ne!(p.read(&sys, TA + 0x04, 4) & (1 << 8), 0, "CPT2 flag from UPD");
    }

    #[test]
    fn capture_reg_readonly_dir_clear() {
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, TA + 0x10, 4, 0x0777);
        p.write(&sys, TA + 0x5C, 4, 1); // SWCPT capture
        assert_eq!(p.read(&sys, TA + 0x30, 4), 0x0777, "captured value, DIR=0");
        p.write(&sys, TA + 0x30, 4, 0xBEEF); // CPT1R write: read-only reg
        assert_eq!(p.read(&sys, TA + 0x30, 4), 0x0777, "write ignored");
    }

    #[test]
    fn one_shot_stops_at_period() {
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, TA + 0x00, 4, 0); // CONT=0 one-shot
        p.write(&sys, TA + 0x14, 4, 9);
        p.write(&sys, MST + 0x00, 4, 1 << 17); // TACEN
        adv(&p, &sys, 50);
        assert_eq!(p.read(&sys, MST + 0x00, 4) & (1 << 17), 0, "TACEN self-cleared");
        assert_eq!(p.read(&sys, TA + 0x10, 4), 0, "CNTA stopped at wrap");
    }
}
