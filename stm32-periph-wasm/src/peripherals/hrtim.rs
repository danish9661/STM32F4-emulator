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
//! event; latches PER, the end-of-period count), EXEV1..10CPT (bits
//! 2..11, external events injected by the harness via
//! `hrtim_inject_event` — the model has no EEFx pin layer, the same
//! seam as tim_inject_capture) and the cross-timer sources (bits
//! 12..31: RM0440 §28.3.14 Capture + per-timer SVD CPT1xCR fields —
//! five 4-bit groups [SET,RST,CMP1,CMP2] for the five other timers,
//! rotation table CPT_SRC below; output-1 set/reset edges come from
//! the apply_latch choke point, compares from the tick batch).
//! CPTx flags (ISR bits 7/8) latch and pend via DIER CPTxIE; CPTxR is
//! read-only on silicon (writes ignored here too) and DIR (bit 16)
//! reads 0 (up-count only). Cross-timer captures latch the
//! destination CNT at tick-batch granularity (same documented
//! simplification as the TIMEVNT crossbar).
//!
//! Chopper (live datapath, OUTR CHPx): RM0440 §28.3.16 — the output
//! is ANDed with a carrier: an unmodulated start pulse of
//! (STRPW+1)*16 fHRTIM ticks, then carrier period 16*(CARFRQ+1)
//! ticks at CARDTY/8 duty (CARDTY=0: start pulse only). Applied in
//! `output_level` before polarity (Figure 269 order), phase anchored
//! at the physical rising edge; fault/idle overrides still win. The
//! HAL table the earlier header called RM-only is in
//! `stm32g4xx_hal_hrtim.h` (HRTIM_CHOPPER_* defines) — same numbers.
//!
//! Burst mode (live datapath): RM0440 §28.3.15 + BMCR/BMTRGR register
//! descriptions. Trigger (SW bit — software, self-clearing — or the
//! BMTRG timer/master event bits) enters the idle phase for
//! BMCMPR+1 burst clocks, then RUN until BMPER+1; single-shot ends
//! at the period wrap (BMSTAT clears, BMPER flag ISR bit 17 pends
//! via BMPERIE), continuous repeats until BMSTAT is written 0
//! (rc_w0) or BME clears. Burst clocks: BMCLK=0..5/11 roll-over
//! events or 10 = fHRTIM/(1<<BMPRSC). BMCLK=6/7/8 are the on-chip
//! GP-timer clocks of RM0440 Table 225 (tim16_oc1 / tim17_oc1 rising
//! OC1REF edges, tim17_trgo level rises + MMS 0/2 update pulses),
//! sampled from the Timer slots each tick (tick-batch granularity,
//! the cross-timer-capture simplification class); BMCLK=9 is
//! Reserved in Table 225 (no source — burst counter stalls, store).
//! The OCHPEV trigger (BMTRGR bit 31) is the tim7_trgo rising edge
//! of Table 226, sampled the same way. During idle, outputs with
//! IDLEM=1 sit at IDLES (DIDL delays entry by the output deadtime),
//! and TxBM/MTBM timers are held reset. Documented simplifications:
//! idle phase is anchored at the trigger (Figure 263's continuous
//! rotation offset differs; lengths are exact); the EEV7/EEV8
//! triggers ride `hrtim_inject_event` (TAEEV7/TDEEV8 arm a
//! pending flag consumed at the next period); BMPREN preload
//! transfers on BME enable / period end with the RM write-ordering
//! quirk (a BMPER write blocks transfer until BMCMPR is written).
//!
//! ADC triggers (live datapath): RM0440 §28.3.20 + Figure 278/279 +
//! ADC1R..4R/ADCER register descriptions. Events matching
//! ADC1R..4R (ORed source bits per trigger) or the single-source
//! ADCER fields (triggers 5..10) fire through the per-trigger
//! postscaler (ADCPSx: every PSC+1-th event) into every Adc instance,
//! which converts iff its CFGR EXTSEL/JEXTSEL names that trigger
//! (RM Table 67; see `Adc::hrtim_adc_trigger`). External-event
//! sources ride `hrtim_inject_event`. Stores (sharpened): ADCUR
//! update-source selection — ADC1R..4R/ADCER writes are immediate
//! here (the documented PREEN-off behavior); the missing machinery
//! is the model-wide preload/update engine (shadow registers for
//! PER/CMP/DT/SET/RST/ADCxR + the REPU/RSTU/MSTU/TxU/UPDGAT/BRSTDMA/
//! RSYNCU/MUDIS transfer conditions of RM0440 §28.3.11 — ADCUR bits
//! store verbatim until that lands, an ADC-only shadow would
//! mis-transfer UPDGAT≠0 / cross-timer-update guests) — and ADROM
//! center-aligned postscaler gating, which needs the up-down (UDM)
//! counting mode itself (direction state, crest/valley roll-over
//! events, phase-inverted crossbar of §28.3.6; ADROM is inert
//! unless UDM=1, CR2 stores verbatim).
//!
//! Documented stores (read-back correct, no datapath):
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

/// Cross-timer capture groups (RM0440 §28.3.14 Capture; per-timer SVD
/// CPT1xCR fields): CPTxCR bits 12..31 hold five 4-bit groups
/// [SET,RST,CMP1,CMP2] (low->high) for the five OTHER timers.
/// CPT_SRC[dst][g] = source timer of group g (bit 12+4g).
const CPT_SRC: [[usize; 5]; 6] = [
    [5, 1, 2, 3, 4], // A: F,B,C,D,E
    [0, 5, 2, 3, 4], // B: A,F,C,D,E
    [0, 1, 5, 3, 4], // C: A,B,F,D,E
    [0, 1, 2, 5, 4], // D: A,B,C,F,E
    [0, 1, 2, 3, 5], // E: A,B,C,D,F
    [0, 1, 2, 3, 4], // F: A,B,C,D,E
];

/// BMTRG timer-event bit positions (RM0440 BMTRGR register desc +
/// CMSIS HRTIM_BMTRGR_*_Pos; -1 = no such bit for that timer):
/// [rst, rep, cmp1, cmp2] per timer A..F. Master sits at bits
/// 1..6 (RST, REP, CMP1..4).
const BMTRG_TIMER_BITS: [[i32; 4]; 6] = [
    [7, 8, 9, 10],   // A
    [11, 12, 13, 14], // B
    [15, 16, 17, -1], // C (no CMP2)
    [19, 20, -1, 22], // D (no CMP1)
    [-1, 24, 25, 26], // E (no RST)
    [18, 21, 23, -1], // F (no CMP2)
];

/// One event as seen by the ADC-trigger source decode (RM0440
/// §28.3.20 Figures 278/279). TimerPer doubles as the reset/
/// roll-over source (up-counting model: reset == roll-over).
#[derive(Clone, Copy)]
enum AdcEv {
    MCmp(usize),
    MPer,
    TCmp { t: usize, c: usize },
    TPer { t: usize },
    Ext(u32),
}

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
    rise_at: [u64; 2], // instruction count of the last physical rise (chopper phase anchor)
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
            latch: [false; 2], phys: [false; 2], rise_at: [0; 2], pend: [None; 2], phase: 0,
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
    /// Active burst compare/period (BMPER/BMCMPR writes land here
    /// directly when BMPREN=0; preload copies transfer on BME enable
    /// and period end when BMPREN=1 — RM0440 §28.3.15).
    bmcmpr: u32,
    bmper: u32,
    bmcmpr_pre: u32,
    bmper_pre: u32,
    /// RM quirk: a BMPER write blocks the preload transfer until
    /// BMCMPR is written again (register-pair consistency).
    bmper_blocked: bool,
    bm_active: bool, // BMSTAT
    bm_cnt: u16,
    bm_phase: u64, // prescaled-fHRTIM burst-clock remainder (instructions)
    bm_idle_since: u64,
    // GP-timer sampling state for BMCLK=6/7/8 + OCHPEV (RM0440
    // Tables 225/226): previous OC1REF/TRGO levels + consumed TRGO
    // pulse counts, refreshed every tick2 from the Timer slots.
    gp_prev_oc16: bool,
    gp_prev_oc17: bool,
    gp_prev_trgo17: bool,
    gp_trgo17_seen: u64,
    gp_prev_trgo7: bool,
    gp_trgo7_seen: u64,
    bm_pend_a7: bool, // TAEEV7 armed by an injected EEV7
    bm_pend_d8: bool, // TDEEV8 armed by an injected EEV8
    /// ADC trigger source registers ADC1R..4R + ADCER, postscaler
    /// registers ADCPS1/2 and per-trigger event counters.
    adc_trg: [u32; 4],
    adcer: u32,
    adcur: u32, // store (update-source selection, see module doc)
    adcps1: u32,
    adcps2: u32,
    adc_psc_cnt: [u32; 10],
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
            bmcr: 0, bmtrg: 0, bmcmpr: 0, bmper: 0,
            bmcmpr_pre: 0, bmper_pre: 0, bmper_blocked: false,
            bm_active: false, bm_cnt: 0, bm_phase: 0, bm_idle_since: 0,
            gp_prev_oc16: false, gp_prev_oc17: false, gp_prev_trgo17: false,
            gp_trgo17_seen: 0, gp_prev_trgo7: false, gp_trgo7_seen: 0,
            bm_pend_a7: false, bm_pend_d8: false,
            adc_trg: [0; 4], adcer: 0, adcur: 0, adcps1: 0, adcps2: 0,
            adc_psc_cnt: [0; 10],
            dllcr: 0,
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
        // ADC trigger external-event sources (ADC1R bits 5..9 =
        // EEV1..5 on trig 1/3, ADC2R bits 5..9 = EEV6..10 on trig
        // 2/4; ADCER single-source decodes in adc_src_matches).
        for trg in 1..=10u32 {
            if Self::adc_src_matches(trg, AdcEv::Ext(ev), &self.adc_trg, self.adcer) {
                self.adc_postscale_fire(sys, trg);
            }
        }
        // Burst external triggers: EEV7/EEV8 immediate (BMTRG bits
        // 29/30), TAEEV7/TDEEV8 (bits 27/28) arm a pending flag the
        // next timer period consumes in tick2.
        if ev == 7 {
            if self.bmtrg & (1 << 27) != 0 {
                self.bm_pend_a7 = true;
            }
            if self.bmtrg & (1 << 29) != 0 {
                self.burst_trigger(sys);
            }
        }
        if ev == 8 {
            if self.bmtrg & (1 << 28) != 0 {
                self.bm_pend_d8 = true;
            }
            if self.bmtrg & (1 << 30) != 0 {
                self.burst_trigger(sys);
            }
        }
    }

    /// Cross-timer capture on a timer output-1 latch edge (RM0440
    /// §28.3.14): SET bits fire on inactive->active, RST bits on
    /// active->inactive, of the SOURCE timer's output 1. Called from
    /// `apply_latch` (the single latch choke point) with the
    /// destination CNT at batch granularity.
    fn capture_on_out1_edge(&mut self, sys: &System, src: usize, rising: bool) {
        for dst in 0..TIMER_X {
            if dst == src {
                continue;
            }
            let g = CPT_SRC[dst].iter().position(|&s| s == src).unwrap();
            let bit = 12 + 4 * g + if rising { 0 } else { 1 };
            for u in 0..2 {
                if self.timers[dst].cptcr[u] & (1 << bit) != 0 {
                    let cnt = self.timers[dst].cnt;
                    self.do_capture(sys, dst, u, cnt);
                }
            }
        }
    }

    /// ADC-trigger source decode (RM0440 §28.3.20): triggers 1/3
    /// share the ADC1R bitfield, 2/4 the ADC2R bitfield; 5..10 are
    /// single-source ADCER fields (5-bit codes at offsets
    /// 0/5/10/16/21/26; odd triggers use the EEV1..5/CMP3,4 code
    /// table, even triggers EEV6..10/CMP2,4 — ADCER register desc).
    fn adc_src_matches(trg: u32, ev: AdcEv, adc_trg: &[u32; 4], adcer: u32) -> bool {
        // Per-timer bit/code bases. trig1fam timer bits (ADC1R):
        // CMP2 base [10,15,20,24,28] (F absent), PER [13,18,23,27,31],
        // RST [14,19,-,-,-]. trig2fam (ADC2R): CMP2 base
        // [10,14,18,23,28], PER [13,17,21,26,-], RST [-,-,22,27,31].
        const B1: [i32; 6] = [10, 15, 20, 24, 28, -1];
        const P1: [i32; 6] = [13, 18, 23, 27, 31, -1];
        const R1: [i32; 6] = [14, 19, -1, -1, -1, -1];
        const B2: [i32; 6] = [10, 14, 18, 23, 28, -1];
        const P2: [i32; 6] = [13, 17, 21, 26, -1, -1];
        const R2: [i32; 6] = [-1, -1, 22, 27, 31, -1];
        // ADCER odd (5/7/9): CMP3 base codes [10,14,18,21,24], TF
        // CMP2=27; PER [12,16,20,23,26,30], RST [13,17,-,-,-,31].
        // ADCER even (6/8/10): CMP2 base [10,13,16,20,24,28];
        // PER [12,15,18,22,-,31], RST [-,-,19,23,27,-].
        const AC: [i32; 6] = [10, 14, 18, 21, 24, 27];
        const AP: [i32; 6] = [12, 16, 20, 23, 26, 30];
        const AR: [i32; 6] = [13, 17, -1, -1, -1, 31];
        const BC: [i32; 6] = [10, 13, 16, 20, 24, 28];
        const BP: [i32; 6] = [12, 15, 18, 22, -1, 31];
        const BR: [i32; 6] = [-1, -1, 19, 23, 27, -1];
        let bit = |reg: u32, b: i32| b >= 0 && (reg >> b) & 1 != 0;
        if trg <= 4 {
            let reg = adc_trg[(trg - 1) as usize];
            let fam2 = trg % 2 == 0; // trig 2/4 use the ADC2R bitfield
            let (cb, pb, rb) = if fam2 { (B2, P2, R2) } else { (B1, P1, R1) };
            return match ev {
                AdcEv::MCmp(i) => bit(reg, i as i32),
                AdcEv::MPer => bit(reg, 4),
                AdcEv::Ext(n) => {
                    // bits 5..9: trig1/3 = EEV1..5, trig2/4 = EEV6..10
                    let idx = if fam2 { n.wrapping_sub(6) } else { n.wrapping_sub(1) };
                    idx < 5 && bit(reg, 5 + idx as i32)
                }
                AdcEv::TCmp { t, c } => {
                    // ADC sources are CMP2/3/4 (c = 1,2,3 here)
                    c >= 1 && bit(reg, cb[t] + (c as i32 - 1))
                }
                AdcEv::TPer { t } => bit(reg, pb[t]) || bit(reg, rb[t]),
            };
        }
        // Triggers 5..10: single-source ADCER decode.
        const OFF: [u32; 6] = [0, 5, 10, 16, 21, 26];
        let code = (adcer >> OFF[(trg - 5) as usize]) & 0x1F;
        let odd = trg % 2 == 1;
        let (cb, pb, rb) = if odd { (AC, AP, AR) } else { (BC, BP, BR) };
        let code_of = |ev: AdcEv| -> Option<u32> {
            match ev {
                AdcEv::MCmp(i) => Some(i as u32),
                AdcEv::MPer => Some(4),
                AdcEv::Ext(n) => {
                    if odd {
                        (1..=5).contains(&n).then_some(4 + n)
                    } else {
                        (6..=10).contains(&n).then_some(n - 1)
                    }
                }
                AdcEv::TCmp { t, c } => {
                    // Odd table codes CMP3 (c=2) at base, CMP4 (c=3)
                    // at base+1, CMP2 (c=1) only for timer F (27);
                    // even table codes CMP2 (c=1) at base, CMP4 at
                    // base+1 (E also has CMP3 at base+1, CMP4 base+2).
                    let b = cb[t];
                    if b < 0 {
                        return None;
                    }
                    let v = if odd {
                        match (t, c) {
                            (5, 1) => 27, // odd table: TF codes are 27/28/29
                            (5, 2) => 28,
                            (5, 3) => 29,
                            (_, 2) => b as u32,
                            (_, 3) => b as u32 + 1,
                            _ => return None,
                        }
                    } else if t == 4 {
                        match c {
                            1 => 24,
                            2 => 25,
                            3 => 26,
                            _ => return None,
                        }
                    } else {
                        match c {
                            1 => b as u32,
                            3 => b as u32 + 1,
                            _ => return None,
                        }
                    };
                    Some(v)
                }
                AdcEv::TPer { t } => {
                    // PER and RST codes differ; either may be the
                    // programmed source — encode PER here and let the
                    // caller also test the RST code via TPerRst below.
                    let p = pb[t];
                    if p >= 0 { Some(p as u32) } else { None }
                }
            }
        };
        if code_of(ev) == Some(code) {
            return true;
        }
        // Reset-source codes fire on the same roll-over event.
        if let AdcEv::TPer { t } = ev {
            let r = rb[t];
            return r >= 0 && code == r as u32;
        }
        false
    }

    /// Per-trigger postscaler (ADCPSx[4:0]): fire on every
    /// (PSC+1)-th matched event, then broadcast to all ADC
    /// instances (each converts iff its EXTSEL names the trigger).
    fn adc_postscale_fire(&mut self, sys: &System, trg: u32) {
        let (reg, off) = if trg <= 5 {
            (self.adcps1, (trg - 1) * 6)
        } else {
            (self.adcps2, (trg - 6) * 6)
        };
        let psc = (reg >> off) & 0x1F;
        self.adc_psc_cnt[(trg - 1) as usize] += 1;
        if self.adc_psc_cnt[(trg - 1) as usize] % (psc + 1) != 0 {
            return;
        }
        for slot in &sys.p.peripherals {
            // try_borrow: our own slot is borrowed by the tick/write
            // caller right now; ADC slots never are. Skip borrowed.
            let Ok(mut b) = slot.peripheral.try_borrow_mut() else { continue };
            if let Some(adc) = b.as_any_mut().downcast_mut::<crate::peripherals::adc::Adc>() {
                adc.hrtim_adc_trigger(trg, false);
                adc.hrtim_adc_trigger(trg, true);
            }
        }
    }

    /// Burst idle phase (BMSTAT set and counter inside the idle
    /// window BMCMPR+1 clocks — RM0440 §28.3.15).
    fn bm_idle_phase(&self) -> bool {
        self.bm_active && (self.bm_cnt as u32) <= self.bmcmpr
    }

    /// Start a burst operation (RM0440 §28.3.15): no-op while BME=0
    /// or a burst is already on going (not re-triggerable).
    fn burst_trigger(&mut self, sys: &System) {
        let _ = sys;
        if self.bmcr & 1 == 0 || self.bm_active {
            return;
        }
        self.bm_active = true;
        self.bm_cnt = 0;
        self.bm_idle_since = instruction_count();
        if self.bmcr & (1 << 16) != 0 {
            self.master.cnt = 0;
        }
        for x in 0..TIMER_X {
            if self.bmcr & (1 << (17 + x)) != 0 {
                self.timers[x].cnt = 0;
            }
        }
    }

    /// Burst period wrap: BMPER flag + IRQ, preload transfer,
    /// single-shot termination (RM0440 §28.3.15).
    fn burst_period_end(&mut self, sys: &System) {
        self.isr |= 1 << 17;
        self.pend_common(sys);
        if self.bmcr & (1 << 10) != 0 && !self.bmper_blocked {
            self.bmcmpr = self.bmcmpr_pre;
            self.bmper = self.bmper_pre;
        }
        self.bm_idle_since = instruction_count();
        if self.bmcr & (1 << 1) == 0 {
            self.bm_active = false; // single-shot: idle sequence done
        }
    }

    /// One burst-clock tick (roll-over clocked sources).
    fn burst_clock(&mut self, sys: &System) {
        if !self.bm_active {
            return;
        }
        self.bm_cnt += 1;
        if (self.bm_cnt as u32) > self.bmper {
            self.bm_cnt = 0;
            self.burst_period_end(sys);
        }
    }

    /// Sample the GP-timer burst-clock/trigger signals (RM0440
    /// Table 225: BMCLK 6=tim16_oc1, 7=tim17_oc1, 8=tim17_trgo;
    /// Table 226: OCHPEV=tim7_trgo) from the Timer slots. Returns
    /// (oc16, oc17, trgo17, ochp) rising-edge/pulse counts since the
    /// last tick. Level rises count once; MMS 0/2 TRGO update pulses
    /// count per pulse (Timer::trgo_pulses). Tick-batch granularity:
    /// edges land in the tick that samples them, the cross-timer
    /// capture simplification class. try_borrow skips a slot the tick
    /// loop currently holds (the adc_postscale_fire pattern).
    fn gp_sample(&mut self, sys: &System) -> (u64, u64, u64, u64) {
        let (mut oc16, mut oc17, mut trgo17, mut ochp) = (0u64, 0u64, 0u64, 0u64);
        for slot in &sys.p.peripherals {
            let Ok(mut b) = slot.peripheral.try_borrow_mut() else { continue };
            let Some(t) = b.as_any_mut().downcast_mut::<crate::peripherals::tim::Timer>() else { continue };
            match t.timer_name() {
                "TIM16" => {
                    let lvl = t.oc_ref_level_pub(0);
                    if lvl && !self.gp_prev_oc16 { oc16 += 1; }
                    self.gp_prev_oc16 = lvl;
                }
                "TIM17" => {
                    let lvl = t.oc_ref_level_pub(0);
                    if lvl && !self.gp_prev_oc17 { oc17 += 1; }
                    self.gp_prev_oc17 = lvl;
                    let tl = t.trgo_signal_level();
                    if tl && !self.gp_prev_trgo17 { trgo17 += 1; }
                    self.gp_prev_trgo17 = tl;
                    let pulses = t.trgo_pulses();
                    trgo17 += pulses.saturating_sub(self.gp_trgo17_seen);
                    self.gp_trgo17_seen = pulses;
                }
                "TIM7" => {
                    let tl = t.trgo_signal_level();
                    if tl && !self.gp_prev_trgo7 { ochp += 1; }
                    self.gp_prev_trgo7 = tl;
                    let pulses = t.trgo_pulses();
                    ochp += pulses.saturating_sub(self.gp_trgo7_seen);
                    self.gp_trgo7_seen = pulses;
                }
                _ => {}
            }
        }
        (oc16, oc17, trgo17, ochp)
    }

    fn pend_master(&self, sys: &System) {
        if self.master.misr & self.master.mdier & 0x7F != 0 {
            self.pend(sys, self.irqs[0]);
        }
    }

    fn pend_common(&self, sys: &System) {
        // FLT1..6/SYSFLT (bits 0..6) + BMPER (bit 17).
        if self.isr & self.ier & (0x7F | (1 << 17)) != 0 {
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
                t.rise_at[o] = due;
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

    /// Chopper carrier level at instruction `now` (RM0440 §28.3.16):
    /// start pulse (STRPW+1)*16 ticks unmodulated, then a carrier of
    /// period 16*(CARFRQ+1) at CARDTY/8 duty (0 = start pulse only).
    /// 1 fHRTIM tick = 1 instruction in this model (counter law).
    fn chopper_high(&self, x: usize, o: usize, now: u64) -> bool {
        let t = &self.timers[x];
        let chp_bit = if o == 0 { 6 } else { 22 };
        if t.outr & (1 << chp_bit) == 0 {
            return true;
        }
        let carfrq = (t.chp & 0xF) as u64;
        let cardty = (t.chp >> 4) & 0x7;
        let strpw = ((t.chp >> 7) & 0xF) as u64;
        let start = (strpw + 1) * 16;
        let el = now.saturating_sub(t.rise_at[o]);
        if el < start {
            return true;
        }
        if cardty == 0 {
            return false;
        }
        let period = 16 * (carfrq + 1);
        ((el - start) % period) * 8 < period * cardty as u64
    }

    /// Apply a new latch level to output (x, o) with deadtime insertion.
    fn apply_latch(&mut self, sys: &System, x: usize, o: usize, newv: bool, now: u64) {
        if self.timers[x].latch[o] == newv {
            return;
        }
        // Cross-timer capture on output-1 edges (the latch is the
        // set/reset event source; deadtime shapes phys, not the event).
        if o == 0 {
            self.capture_on_out1_edge(sys, x, newv);
        }
        let t = &mut self.timers[x];
        t.latch[o] = newv;
        let dten = t.outr & (1 << 8) != 0;
        if !dten {
            t.pend[o] = None;
            t.phys[o] = newv;
            if newv {
                t.rise_at[o] = now;
            }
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
                t.rise_at[o] = now;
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
        // Burst idle phase (RM0440 §28.3.15 Table 250): IDLEM=1
        // outputs sit at IDLES (DIDL delays entry by this output's
        // deadtime, output inactive meanwhile). IDLEM=0 outputs are
        // unaffected. Fault above still wins (RM priority law).
        let idlem_bit = if o == 0 { 2 } else { 18 };
        if self.bm_idle_phase() && (t.outr >> idlem_bit) & 1 != 0 {
            let didl_bit = if o == 0 { 7 } else { 23 };
            if (t.outr >> didl_bit) & 1 != 0
                && now < self.bm_idle_since + Self::dead_inst(t, o == 0)
            {
                return 0;
            }
            let bit = if o == 0 { 3 } else { 19 };
            return ((t.outr >> bit) & 1) as u32;
        }
        if !self.oden(x, o) {
            // Idle level: IDLES1 bit3, IDLES2 bit19.
            let bit = if o == 0 { 3 } else { 19 };
            return ((t.outr >> bit) & 1) as u32;
        }
        // Chopper (Figure 269: carrier AND before polarity insertion).
        let mut v = t.phys[o] && self.chopper_high(x, o, now);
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
        // GP-timer burst signals (BMCLK 6/7/8, OCHPEV) sampled once
        // per tick; counts feed the trigger + burst-clock sections.
        let (gp_oc16, gp_oc17, gp_trgo17, gp_ochp) = self.gp_sample(sys);

        // ---- Master counter ----
        let mut mev: Vec<EvSrc> = Vec::new();
        let mut mrep = false; // master repetition event this batch
        // Burst hold (MTBM): counter stopped + reset during idle phase.
        if self.bm_idle_phase() && (self.bmcr >> 16) & 1 != 0 {
            self.master.cnt = 0;
        } else if self.master.mcr & (1 << 16) != 0 {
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
                                mrep = true;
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
            // Burst hold (TxBM): counter stopped + reset during idle.
            if self.bm_idle_phase() && (self.bmcr >> (17 + x)) & 1 != 0 {
                self.timers[x].cnt = 0;
                continue;
            }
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
                            self.apply_latch(sys, x, o, false, now);
                        } else if s {
                            self.apply_latch(sys, x, o, true, now);
                        }
                    }
                }
            }
        }

        // ---- Cross-timer compare captures (batch granularity) ----
        for ev in &tev {
            if let EvSrc::TimerCmp { t, c } = *ev {
                if c >= 2 {
                    continue;
                }
                for dst in 0..TIMER_X {
                    if dst == t {
                        continue;
                    }
                    let g = CPT_SRC[dst].iter().position(|&s| s == t).unwrap();
                    let bit = 12 + 4 * g + 2 + c;
                    for u in 0..2 {
                        if self.timers[dst].cptcr[u] & (1 << bit) != 0 {
                            let cnt = self.timers[dst].cnt;
                            self.do_capture(sys, dst, u, cnt);
                        }
                    }
                }
            }
        }

        // ---- Burst triggers (not re-triggerable while active) ----
        if self.bmcr & 1 != 0 && !self.bm_active {
            let bt = self.bmtrg;
            let has_mper = mev.iter().any(|e| matches!(e, EvSrc::MasterPer));
            let mut trig = (bt & 2 != 0 && has_mper) || (bt & 4 != 0 && mrep);
            for i in 0..4 {
                if bt & (1 << (3 + i)) != 0
                    && mev.iter().any(|e| matches!(e, EvSrc::MasterCmp(j) if *j == i))
                {
                    trig = true;
                }
            }
            for t in 0..TIMER_X {
                let b = BMTRG_TIMER_BITS[t];
                let hit = |bit: i32, p: &dyn Fn(&EvSrc) -> bool| {
                    bit >= 0 && bt & (1u32 << bit) != 0 && tev.iter().any(|e| p(e))
                };
                if hit(b[0], &|e| matches!(e, EvSrc::TimerPer { t: tt } if *tt == t))
                    || hit(b[1], &|e| matches!(e, EvSrc::TimerUpd { t: tt } if *tt == t))
                    || hit(b[2], &|e| matches!(e, EvSrc::TimerCmp { t: tt, c: 0 } if *tt == t))
                    || hit(b[3], &|e| matches!(e, EvSrc::TimerCmp { t: tt, c: 1 } if *tt == t))
                {
                    trig = true;
                }
            }
            // OCHPEV (BMTRGR bit 31): tim7_trgo rising edge (Table 226).
            if self.bmtrg & (1 << 31) != 0 && gp_ochp > 0 {
                trig = true;
            }
            if trig {
                self.burst_trigger(sys);
            }
        }
        // TAEEV7/TDEEV8: armed by inject_event, consumed at the next
        // period of timer A/D (RM0440 §28.3.15 Figure 264).
        if self.bm_pend_a7 && tev.iter().any(|e| matches!(e, EvSrc::TimerPer { t: 0 })) {
            self.bm_pend_a7 = false;
            self.burst_trigger(sys);
        }
        if self.bm_pend_d8 && tev.iter().any(|e| matches!(e, EvSrc::TimerPer { t: 3 })) {
            self.bm_pend_d8 = false;
            self.burst_trigger(sys);
        }

        // ---- Burst clocks ----
        if self.bm_active {
            match (self.bmcr >> 2) & 0xF {
                0 => {
                    let n = mev.iter().filter(|e| matches!(e, EvSrc::MasterPer)).count();
                    for _ in 0..n {
                        self.burst_clock(sys);
                    }
                }
                11 => {
                    let n = tev.iter().filter(|e| matches!(e, EvSrc::TimerPer { t: 5 })).count();
                    for _ in 0..n {
                        self.burst_clock(sys);
                    }
                }
                c @ 1..=5 => {
                    let t = (c - 1) as usize;
                    let n = tev.iter().filter(|e| matches!(e, EvSrc::TimerPer { t: tt } if *tt == t)).count();
                    for _ in 0..n {
                        self.burst_clock(sys);
                    }
                }
                10 => {
                    // Prescaled fHRTIM: 1 burst tick per 2^BMPRSC
                    // instructions (model clock law).
                    let div = 1u64 << ((self.bmcr >> 6) & 0xF);
                    let total = self.bm_phase + dt;
                    let n = total / div;
                    self.bm_phase = total % div;
                    if n > 0 && self.bm_active {
                        let tot = self.bm_cnt as u64 + n;
                        let per = self.bmper as u64 + 1;
                        if tot >= per {
                            self.bm_cnt = (tot % per) as u16;
                            self.burst_period_end(sys);
                        } else {
                            self.bm_cnt = tot as u16;
                        }
                    }
                }
                6 => {
                    // tim16_oc1 rising edges (Table 225).
                    for _ in 0..gp_oc16 { self.burst_clock(sys); }
                }
                7 => {
                    // tim17_oc1 rising edges (Table 225).
                    for _ in 0..gp_oc17 { self.burst_clock(sys); }
                }
                8 => {
                    // tim17_trgo level rises + update pulses (Table 225).
                    for _ in 0..gp_trgo17 { self.burst_clock(sys); }
                }
                _ => {} // 9: Reserved in Table 225 — no source, store
            }
        }

        // ---- ADC trigger routing (postscaled, broadcast) ----
        {
            let mut fires: Vec<u32> = Vec::new();
            let mut consider = |aev: AdcEv, fires: &mut Vec<u32>| {
                for trg in 1..=10u32 {
                    if Self::adc_src_matches(trg, aev, &self.adc_trg, self.adcer) {
                        fires.push(trg);
                    }
                }
            };
            for ev in &mev {
                match *ev {
                    EvSrc::MasterCmp(i) => consider(AdcEv::MCmp(i), &mut fires),
                    EvSrc::MasterPer => consider(AdcEv::MPer, &mut fires),
                    _ => {}
                }
            }
            for ev in &tev {
                match *ev {
                    EvSrc::TimerCmp { t, c } => consider(AdcEv::TCmp { t, c }, &mut fires),
                    EvSrc::TimerPer { t } => consider(AdcEv::TPer { t }, &mut fires),
                    _ => {}
                }
            }
            for trg in fires {
                self.adc_postscale_fire(sys, trg);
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
                // SRT (bit 0 of RSTxR): software reset, symmetric.
                if is_set && v & 1 != 0 {
                    let now = instruction_count();
                    self.timers[x].isr |= if o == 0 { 1 << 9 } else { 1 << 11 };
                    self.apply_latch(sys, x, o, true, now);
                    self.pend_timer(sys, x);
                }
                if !is_set && v & 1 != 0 {
                    let now = instruction_count();
                    self.timers[x].isr |= if o == 0 { 1 << 10 } else { 1 << 12 };
                    self.apply_latch(sys, x, o, false, now);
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
            0x20 => self.bmcr | if self.bm_active { 1 << 31 } else { 0 }, // BMSTAT
            0x24 => self.bmtrg,
            0x28 => self.bmcmpr,
            0x2C => self.bmper,
            0x3C => self.adc_trg[0],
            0x40 => self.adc_trg[1],
            0x44 => self.adc_trg[2],
            0x48 => self.adc_trg[3],
            0x78 => self.adcer,
            0x7C => self.adcur,
            0x80 => self.adcps1,
            0x84 => self.adcps2,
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
                                self.apply_latch(sys, x, o, false, now);
                            }
                            if self.timers[x].set[o] & (1 << 1) != 0 {
                                self.timers[x].isr |= if o == 0 { 1 << 9 } else { 1 << 11 };
                                self.apply_latch(sys, x, o, true, now);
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
            0x20 => {
                // BMSTAT is rc_w0: writing bit31=0 terminates the burst
                // early (RM0440 BMCR desc); BME 0->1 with BMPREN
                // transfers the preload pair (unless BMPER-blocked).
                if v & (1 << 31) == 0 {
                    self.bm_active = false;
                }
                if v & 1 != 0 && self.bmcr & 1 == 0
                    && (v >> 10) & 1 != 0 && !self.bmper_blocked
                {
                    self.bmcmpr = self.bmcmpr_pre;
                    self.bmper = self.bmper_pre;
                }
                if v & 1 == 0 {
                    self.bm_active = false; // BME=0 terminates too
                }
                self.bmcr = v & !(1u32 << 31);
            }
            0x24 => {
                // SW (bit 0) is set-by-software / cleared-by-hardware.
                self.bmtrg = v & !1;
                if v & 1 != 0 {
                    self.burst_trigger(sys);
                }
            }
            0x28 => {
                // BMCMPR write unblocks a pending BMPER preload transfer.
                if (self.bmcr >> 10) & 1 != 0 {
                    self.bmcmpr_pre = v & 0xFFFF;
                    self.bmper_blocked = false;
                } else {
                    self.bmcmpr = v & 0xFFFF;
                }
            }
            0x2C => {
                if (self.bmcr >> 10) & 1 != 0 {
                    self.bmper_pre = v & 0xFFFF;
                    self.bmper_blocked = true;
                } else {
                    self.bmper = v & 0xFFFF;
                }
            }
            0x3C => self.adc_trg[0] = v,
            0x40 => self.adc_trg[1] = v,
            0x44 => self.adc_trg[2] = v,
            0x48 => self.adc_trg[3] = v,
            0x78 => self.adcer = v,
            0x7C => self.adcur = v,
            0x80 => self.adcps1 = v,
            0x84 => self.adcps2 = v,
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
    fn chopper_carrier_modulates_output() {
        // RM0440 §28.3.16: carrier period 16*(CARFRQ+1) fHRTIM ticks,
        // duty CARDTY/8, start pulse (STRPW+1)*16 ticks unmodulated.
        // Model clock: 1 instruction = 1 fHRTIM tick.
        let p = g474();
        let sys = test_dummy_system();
        // CHPAR: CARFRQ=0 (period 16), CARDTY=4 (50%), STRPW=0 (start 16)
        p.write(&sys, TA + 0x58, 4, 4 << 4);
        p.write(&sys, TA + 0x64, 4, 1 << 6); // OUTAR CHP1
        p.write(&sys, COM + 0x14, 4, 1); // OENR TA1
        p.write(&sys, TA + 0x3C, 4, 1); // SETA1R SST: reference rises now
        assert_eq!(out(&p, 0, 0), 1, "start pulse high at rise");
        adv(&p, &sys, 15);
        assert_eq!(out(&p, 0, 0), 1, "still in start pulse (16 ticks)");
        adv(&p, &sys, 1); // t=16: carrier phase 0
        assert_eq!(out(&p, 0, 0), 1, "carrier high phase");
        adv(&p, &sys, 8); // t=24: carrier low half
        assert_eq!(out(&p, 0, 0), 0, "carrier low half chops the output");
        adv(&p, &sys, 8); // t=32: next carrier period
        assert_eq!(out(&p, 0, 0), 1, "carrier high again");
        // CARDTY=0: only the start pulse, then silence while latched.
        p.write(&sys, TA + 0x64, 4, 0); // CHP1 off (silicon: may not edit while active; model stores)
        p.write(&sys, TA + 0x58, 4, 0); // CARDTY=0
        p.write(&sys, TA + 0x40, 4, 1); // RSTA1R SRT: reference falls
        assert_eq!(out(&p, 0, 0), 0, "reference reset");
        p.write(&sys, TA + 0x64, 4, 1 << 6); // CHP1 on again
        p.write(&sys, TA + 0x3C, 4, 1); // SST: rises again
        adv(&p, &sys, 15);
        assert_eq!(out(&p, 0, 0), 1, "CARDTY=0 start pulse present");
        adv(&p, &sys, 1);
        assert_eq!(out(&p, 0, 0), 0, "CARDTY=0: no carrier after start pulse");
        p.write(&sys, TA + 0x64, 4, 0); // chopper off exposes the latch
        assert_eq!(out(&p, 0, 0), 1, "latch still high under CARDTY=0 silence");
    }

    #[test]
    fn burst_single_shot_sw_trigger_idles_outputs() {
        // RM0440 §28.3.15 + BMCR/BMTRG register desc: SW trigger enters
        // idle (BMCMPR+1 burst clocks), run resumes, single-shot ends
        // at BMPER wrap with the BMPER flag (common ISR bit 17).
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, TA + 0x00, 4, 1 << 3); // CONT
        p.write(&sys, TA + 0x14, 4, 99); // PERA
        p.write(&sys, TA + 0x64, 4, 1 << 2); // IDLEM1=1, IDLES1=0 (idle forces 0)
        p.write(&sys, COM + 0x14, 4, 1); // OENR TA1
        p.write(&sys, TA + 0x3C, 4, 1); // SST latch high
        p.write(&sys, MST + 0x00, 4, 1 << 17); // TACEN
        assert_eq!(out(&p, 0, 0), 1, "running before burst");
        // BMCLK=1010 (prescaled fHRTIM), BMPRSC=2 (/4), BME=1, single-shot
        p.write(&sys, COM + 0x28, 4, 2); // BMCMPR idle = 3 clocks
        p.write(&sys, COM + 0x2C, 4, 4); // BMPER period = 5 clocks
        p.write(&sys, COM + 0x10, 4, 1 << 17); // IER BMPERIE
        p.write(&sys, COM + 0x20, 4, (10 << 2) | (2 << 6) | 1); // BMCR
        p.write(&sys, COM + 0x24, 4, 1); // BMTRG SW
        assert_ne!(p.read(&sys, COM + 0x20, 4) & (1 << 31), 0, "BMSTAT set on trigger");
        assert_eq!(out(&p, 0, 0), 0, "idle phase forces IDLES1=0");
        adv(&p, &sys, 11);
        assert_eq!(out(&p, 0, 0), 0, "still idle (3 clocks x 4 inst)");
        adv(&p, &sys, 1); // 3rd burst clock: cnt=3 > BMCMPR -> run
        assert_eq!(out(&p, 0, 0), 1, "run resumes after idle period");
        adv(&p, &sys, 8); // period wrap (5 clocks) ends single-shot
        assert_eq!(p.read(&sys, COM + 0x20, 4) & (1 << 31), 0, "BMSTAT clears at burst end");
        assert_ne!(p.read(&sys, COM + 0x08, 4) & (1 << 17), 0, "BMPER flag latched");
        assert!(sys.p.nvic.borrow().irq_pending(73), "BMPERIE pends FLT IRQ");
    }

    #[test]
    fn capture_cross_timer_cmp_and_output_set() {
        // RM0440 §28.3.14 Capture: other timers' CMP1/2 and output-1
        // set/reset trigger captures. SVD CPT1ACR (Timer A): bits
        // 16..19 = TB group [SET,RST,CMP1,CMP2] low->high.
        let p = g474();
        let sys = test_dummy_system();
        p.write(&sys, TB + 0x00, 4, 1 << 3); // CONT
        p.write(&sys, TB + 0x14, 4, 99); // PERB
        p.write(&sys, TB + 0x1C, 4, 10); // CMP1B
        p.write(&sys, TA + 0x10, 4, 0x200); // CNTA preset (A not running)
        p.write(&sys, TA + 0x5C, 4, 1 << 18); // CPT1ACR TBCMP1
        p.write(&sys, MST + 0x00, 4, 1 << 18); // TBCEN
        adv(&p, &sys, 15);
        assert_eq!(p.read(&sys, TA + 0x30, 4) & 0xFFFF, 0x200, "TB CMP1 captured CNTA");
        assert_ne!(p.read(&sys, TA + 0x04, 4) & (1 << 7), 0, "CPT1 flag from cross-timer CMP");
        // Output-1 set: TB1 SST rising edge -> CPT2A via TB1SET (bit 16).
        p.write(&sys, TA + 0x08, 4, 1 << 7); // clear CPT1
        p.write(&sys, TA + 0x60, 4, 1 << 16); // CPT2ACR TB1SET
        p.write(&sys, TB + 0x3C, 4, 1); // SETB1R SST: TB1 rises
        assert_eq!(p.read(&sys, TA + 0x34, 4) & 0xFFFF, 0x200, "TB1 set captured CNTA");
        assert_ne!(p.read(&sys, TA + 0x04, 4) & (1 << 8), 0, "CPT2 flag from TB1SET");
    }

    #[test]
    fn adc_trigger_from_master_cmp_converts() {
        // RM0440 §28.3.20 + Table 67: ADC1 regular EXTSEL=21 selects
        // hrtim_adc_trg1; HRTIM ADC1R bit0 (AD1MC1) fires it on master
        // CMP1. Real-map system so the cross-peripheral seam sees the
        // ADC slot in sys.p.
        use crate::system::adc_set_override;
        adc_set_override("ADC1", 5, 0x555);
        let p = g474();
        let sys = crate::system::test_system_with_peripherals(
            Peripherals::from_svd(
                include_str!("../../../site/vendor/stm32g474.svd"),
                crate::system::dummy_gpio(),
                &crate::ext_devices::ExtDevices::default(),
            ),
        );
        let _ = &p; // local map unused; all traffic via sys.p below
        const ADC1: u32 = 0x5000_0000;
        sys.p.write(&sys, ADC1 + 0x38, 4, 5); // SQR3 SQ1=ch5 (model conversion seat)
        sys.p.write(&sys, ADC1 + 0x0C, 4, (21 << 5) | (1 << 10)); // CFGR EXTSEL=21 EXTEN=rising
        assert_eq!((sys.p.read(&sys, ADC1 + 0x0C, 4) >> 5) & 0x1F, 21, "EXTSEL readback keeps bit9");
        sys.p.write(&sys, ADC1 + 0x08, 4, 1); // CR ADEN
        sys.p.write(&sys, COM + 0x3C, 4, 1); // HRTIM ADC1R AD1MC1
        sys.p.write(&sys, MST + 0x14, 4, 99); // MPER
        sys.p.write(&sys, MST + 0x1C, 4, 10); // MCMP1
        sys.p.write(&sys, MST + 0x00, 4, (1 << 3) | (1 << 16)); // CONT|MCEN
        for _ in 0..60 {
            INSTRUCTION_COUNT.fetch_add(10, Relaxed);
            for slot in &sys.p.peripherals {
                slot.peripheral.borrow_mut().tick(&sys);
            }
            if sys.p.read(&sys, ADC1 + 0x00, 4) & (1 << 2) != 0 { break; }
        }
        assert_ne!(sys.p.read(&sys, ADC1 + 0x00, 4) & (1 << 2), 0, "EOC from HRTIM trigger");
        assert_eq!(sys.p.read(&sys, ADC1 + 0x40, 4) & 0xFFF, 0x555, "DR = channel 5 override");
        // Source deselected: no further conversions.
        sys.p.write(&sys, COM + 0x3C, 4, 0);
        let _ = sys.p.read(&sys, ADC1 + 0x40, 4); // EOC cleared by DR read
        let _ = sys.p.read(&sys, ADC1 + 0x00, 4); // ISR read
        for _ in 0..30 {
            INSTRUCTION_COUNT.fetch_add(10, Relaxed);
            for slot in &sys.p.peripherals {
                slot.peripheral.borrow_mut().tick(&sys);
            }
        }
        assert_eq!(sys.p.read(&sys, ADC1 + 0x00, 4) & (1 << 2), 0, "no EOC after deselect");
        crate::system::adc_clear_override("ADC1", 5);
    }

    fn g474_sys() -> Rc<System> {
        crate::system::test_system_with_peripherals(g474())
    }

    fn tick_all(sys: &Rc<System>) {
        for slot in &sys.p.peripherals {
            slot.peripheral.borrow_mut().tick(sys);
        }
    }

    fn adv_all(sys: &Rc<System>, n: u64) {
        for _ in 0..n {
            INSTRUCTION_COUNT.fetch_add(1, Relaxed);
            tick_all(sys);
        }
    }

    /// Shared burst-output rig: TA1 latched high, IDLEM forces idle 0.
    fn burst_rig(sys: &Rc<System>) {
        sys.p.write(sys, TA + 0x00, 4, 1 << 3); // CONT
        sys.p.write(sys, TA + 0x14, 4, 99); // PERA
        sys.p.write(sys, TA + 0x64, 4, 1 << 2); // IDLEM1, IDLES1=0
        sys.p.write(sys, COM + 0x14, 4, 1); // OENR TA1
        sys.p.write(sys, TA + 0x3C, 4, 1); // SST latch high
        sys.p.write(sys, MST + 0x00, 4, 1 << 17); // TACEN
        assert_eq!(out(&sys.p, 0, 0), 1, "TA1 running before burst");
    }

    fn burst_runs_to_end(sys: &Rc<System>) {
        // Idle (1 burst clock) -> run -> single-shot end (2nd clock).
        assert_ne!(sys.p.read(sys, COM + 0x20, 4) & (1 << 31), 0, "BMSTAT set on trigger");
        assert_eq!(out(&sys.p, 0, 0), 0, "idle phase forces TA1 to IDLES=0");
        let mut ran = false;
        for _ in 0..600 {
            adv_all(sys, 1);
            if out(&sys.p, 0, 0) == 1 { ran = true; break; }
        }
        assert!(ran, "run phase reached on the GP-timer burst clock");
        let mut ended = false;
        for _ in 0..600 {
            adv_all(sys, 1);
            if sys.p.read(sys, COM + 0x20, 4) & (1 << 31) == 0 { ended = true; break; }
        }
        assert!(ended, "single-shot burst ended on the 2nd burst clock");
        assert_ne!(sys.p.read(sys, COM + 0x08, 4) & (1 << 17), 0, "BMPER flag latched");
    }

    #[test]
    fn bmclk6_tim16_oc1_edges_clock_burst() {
        // RM0440 Table 225: BMCLK=0110 = tim16_oc1. TIM16 PWM1
        // (ARR=9, CCR1=5): OC1REF rises at each wrap (period 10).
        let sys = g474_sys();
        const TIM16: u32 = 0x4001_4400;
        sys.p.write(&sys, TIM16 + 0x2C, 4, 9); // ARR
        sys.p.write(&sys, TIM16 + 0x34, 4, 5); // CCR1
        sys.p.write(&sys, TIM16 + 0x18, 4, 6 << 4); // CCMR1 OC1M=PWM1
        sys.p.write(&sys, TIM16 + 0x20, 4, 1); // CCER CC1E
        sys.p.write(&sys, TIM16 + 0x00, 4, 1); // CR1 CEN
        burst_rig(&sys);
        adv_all(&sys, 3); // sync sampler prev-levels before triggering
        sys.p.write(&sys, COM + 0x28, 4, 0); // BMCMPR: idle 1 clock
        sys.p.write(&sys, COM + 0x2C, 4, 1); // BMPER: period 2 clocks
        sys.p.write(&sys, COM + 0x20, 4, (6 << 2) | 1); // BMCR BMCLK=6 BME
        sys.p.write(&sys, COM + 0x24, 4, 1); // BMTRG SW
        burst_runs_to_end(&sys);
    }

    #[test]
    fn bmclk7_tim17_oc1_and_bmclk8_tim17_trgo_clock_burst() {
        // RM0440 Table 225: BMCLK=0111 = tim17_oc1 (PWM1 edges),
        // BMCLK=1000 = tim17_trgo (MMS=2 update pulses). Two phases
        // on one TIM17 rig (ARR=9: both signals pulse per wrap).
        let sys = g474_sys();
        const TIM17: u32 = 0x4001_4800;
        sys.p.write(&sys, TIM17 + 0x2C, 4, 9); // ARR
        sys.p.write(&sys, TIM17 + 0x34, 4, 5); // CCR1
        sys.p.write(&sys, TIM17 + 0x18, 4, 6 << 4); // CCMR1 OC1M=PWM1
        sys.p.write(&sys, TIM17 + 0x20, 4, 1); // CCER CC1E
        sys.p.write(&sys, TIM17 + 0x04, 4, 2 << 4); // CR2 MMS=2 (update TRGO)
        sys.p.write(&sys, TIM17 + 0x00, 4, 1); // CR1 CEN
        burst_rig(&sys);
        adv_all(&sys, 3);
        sys.p.write(&sys, COM + 0x28, 4, 0);
        sys.p.write(&sys, COM + 0x2C, 4, 1);
        sys.p.write(&sys, COM + 0x20, 4, (7 << 2) | 1); // BMCLK=7 tim17_oc1
        sys.p.write(&sys, COM + 0x24, 4, 1); // SW
        burst_runs_to_end(&sys);
        // Phase 2: same rig, TRGO-pulse clocked.
        sys.p.write(&sys, COM + 0x20, 4, (8 << 2) | 1); // BMCLK=8 tim17_trgo
        sys.p.write(&sys, COM + 0x24, 4, 1); // SW
        burst_runs_to_end(&sys);
    }

    #[test]
    fn ochpev_tim7_trgo_rising_triggers_burst() {
        // RM0440 Table 226 + BMTRGR bit 31: tim7_trgo (MMS=2 update
        // pulses, one per TIM7 wrap) starts the burst. Burst clock
        // is prescaled fHRTIM here so only the trigger is GP-sourced.
        let sys = g474_sys();
        const TIM7: u32 = 0x4000_1400;
        sys.p.write(&sys, TIM7 + 0x2C, 4, 9); // ARR: wrap every 10 inst
        sys.p.write(&sys, TIM7 + 0x04, 4, 2 << 4); // CR2 MMS=2
        sys.p.write(&sys, TIM7 + 0x00, 4, 1); // CR1 CEN
        burst_rig(&sys);
        adv_all(&sys, 3); // sampler synced, no wrap yet
        assert_eq!(sys.p.read(&sys, COM + 0x20, 4) & (1 << 31), 0, "no burst before TIM7 TRGO");
        sys.p.write(&sys, COM + 0x28, 4, 2); // BMCMPR idle 3 clocks
        sys.p.write(&sys, COM + 0x2C, 4, 40); // BMPER long period
        sys.p.write(&sys, COM + 0x20, 4, (10 << 2) | 1); // BMCLK=10+BMPRSC0, BME single-shot
        sys.p.write(&sys, COM + 0x24, 4, 1 << 31); // BMTRGR OCHPEV only
        let mut fired = false;
        for _ in 0..300 {
            adv_all(&sys, 1);
            if sys.p.read(&sys, COM + 0x20, 4) & (1 << 31) != 0 { fired = true; break; }
        }
        assert!(fired, "OCHPEV tim7_trgo edge triggered the burst");
        assert_eq!(out(&sys.p, 0, 0), 0, "burst idle forces TA1 low right after trigger");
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
