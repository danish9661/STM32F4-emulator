//! COMP1/COMP2 (analog comparators) — STM32WB55.
//!
//! Register layout and reset values from the STM32WB55 SVD
//! (`site/vendor/stm32wb55xx.svd`): one `COMP` peripheral at
//! 0x40010200, COMP1_CSR @0x0, COMP2_CSR @0x4, both reset 0x00000000,
//! IRQ 22 in the vector table.
//!
//! CSR fields (SVD): EN[0], PWRMODE[3:2], INMSEL[6:4], INPSEL[8:7],
//! POLARITY[15] (COMP2 also WINMODE[9]), HYST[17:16],
//! BLANKING[20:18], BRGEN[22], SCALEN[23], INMESEL (bits 27:25
//! stored; HAL uses the low two), VALUE[30] (read-only output),
//! LOCK[31].
//!
//! Analog compare (real where the model has a source, fixed-assumption
//! only where it provably has none). Input encodings are the
//! STM32WB HAL COMP_InputMinus/InputPlus tables (stm32wbxx_hal_comp.h,
//! fetched for this change — the WB SVD carries no enumerated values):
//! - INM (minus), SCALEN=0: (INMESEL,INMSEL) = (0,6)=IO1, (0,7)=IO2,
//!   (1,7)=IO3, (2,7)=IO4, (3,7)=IO5. COMP1 IO pins: PB1/PC4/PA0/
//!   PA4/PA5; COMP2: PB3/PB7/PA2/PA4/PA5.
//! - INM, SCALEN=1: internal VREFINT fractions (1/4, 1/2, 3/4, full
//!   VREFINT by INMSEL, BRGEN selects the scaler bridge).
//! - INP (plus): INPSEL 0=IO1, 1=IO2, 2=IO3. COMP1: PC5/PB2/PA1;
//!   COMP2: PB4/PB6/PA3 (WINMODE in COMP2_CSR reroutes plus to
//!   COMP1's INPSEL). INPSEL=3 is not a HAL selection (reserved).
//!
//! Sources, honestly per selection:
//! - IO4 minus = the PA4 pad = DAC1_OUT1; IO5 minus = PA5 =
//!   DAC1_OUT2. These read the DAC pin atomics published by dac.rs
//!   (no slot borrow — §29 reentrancy rule), so DAC-vs-pin compares
//!   are real end-to-end (DHR write / SWTRIG / DMA trigger -> COMP
//!   VALUE). If the DAC channel is disabled the pin is undriven and
//!   that side falls back to the fixed assumption below.
//! - Other IO pins (minus IO1..IO3, plus IO1..IO3) read the GPIO IDR
//!   level through the harness-driven input state: a driven-high pin
//!   = full scale (4095), low = 0. Digital-only, but a real source
//!   the harness can drive (gpio_set_input), unlike a constant.
//! - VREFINT fractions and reserved/undefined encodings: FIXED
//!   ASSUMPTION remains (raw compare 0). Reason, precisely: no
//!   VREFINT source exists in the model — SYSCFG VREFBUF is the
//!   external reference OUTPUT buffer, not the COMP internal scaler
//!   tap, and the model has no VDD rail to ratio VREFINT (~1.2 V typ)
//!   against, so any numeric level would be invented precision.
//!   When either side is assumption-only the raw compare reads 0
//!   (the pre-existing behavior for every selection).
//! - HYST / BLANKING / PWRMODE: stored, not applied. Hysteresis needs
//!   an analog band around an input the model only knows at
//!   digital/DAC resolution; blanking needs a TIM OC edge source;
//!   power mode is propagation-delay/power only (datasheet figures,
//!   no guest-observable register). Stated, not silent.
//!
//! EXTI: COMP1/COMP2 outputs route to EXTI lines 20/21 on WB55
//! (HAL COMP_EXTI_LINE_COMP1=LL_EXTI_LINE_20 / COMP2=LINE_21 — NOT
//! the F4 pattern 17/18; COMP does not exist on F4 silicon). Output
//! changes fire `Exti::fire_line`, evaluated at every COMP CSR read,
//! every CSR write and every tick — so a DAC-level change (which
//! lands between guest steps) edges EXTI on the next tick at the
//! latest, and never needs a DAC->COMP cross-slot call. LOCK freezes
//! CSR writes until reset (silicon semantics, unchanged).
//!
//! STM32G474 COMP1..7 (the `g4_layout` flip, SVD-content detection
//! in mod.rs: a COMP block carrying COMP_C1CSR — WB/L4 name their
//! registers COMP1_CSR, G4 names them COMP_C1CSR..; G474 has seven
//! CSRs, G491/G431 only COMP_C1..C4CSR, census-counted in mod.rs):
//! separate COMP block @0x40010200 (NOT F303's SYSCFG_COMP_OPAMP
//! seats — the G474 SYSCFG @0x40010000 carries no COMP CSRs), seven
//! CSRs @+0x0 stride 4, reset 0. CSR fields per stm32g474.svd +
//! RM0440 §23.6.1: EN[0], INMSEL[6:4], INPSEL[8], POL[15],
//! HYST[18:16] (3 bits), BLANKSEL[21:19], BRGEN[22], SCALEN[23],
//! VALUE[30] (RO), LOCK[31] — no PWRMODE/INMESEL/WINMODE (the WB
//! bits at those positions are reserved on G4). Input selection
//! per RM0440 Tables 188/189 (plus INPSEL 0/1; minus INMSEL
//! 000-011 = VREFINT scaler fractions -> fixed assumption like WB,
//! 100 = DAC3/DAC4 channels -> no published pin atomics (dac.rs
//! publishes DAC1 only) -> fixed assumption, 101 = DAC1_CH1/CH2
//! (COMP6/7 select DAC2_CH1 -> assumption), 110/111 = IO pins).
//! EXTI lines (RM0440 Table 87): COMP1..7 = 21,22,29,30,31,32,33;
//! group IRQs COMP1_2_3=64 / COMP4_5_6=65 / COMP7=66 (SVD values),
//! delivered by the Exti G4 flip. HYST/BLANKSEL stored, not applied
//! (same documented limits as WB above).
//!
//! STM32G0 COMP1/COMP2 (the `g0_layout` flip, SVD-content detection
//! in mod.rs: a COMP block whose COMP1_CSR carries a field named
//! BLANKSEL — G4 blocks are claimed by the COMP_C1CSR arm first;
//! WB/L4 name the same field BLANKING and carry INMESEL): fields
//! per stm32g071.svd + stm32g0xx_ll_comp.h: EN[0], INMSEL[7:4]
//! (4-bit: 0-3 = VREFINT scaler fractions -> fixed assumption,
//! 4 = DAC1_OUT1, 5 = DAC1_OUT2, 6/7/8 = IO1/IO2/IO3 pins),
//! INPSEL[9:8] (0/1/2 = IO1/IO2/IO3 — same pin tables as WB),
//! WINMODE[11] (COMP2), WINOUT[14] (RO), POLARITY[15], HYST[17:16],
//! PWRMODE[19:18], BLANKSEL[24:20], VALUE[30] (RO), LOCK[31] — no
//! INMESEL/SCALEN/BRGEN. EXTI lines 17/18 (CMSIS stm32g071xx.h
//! SYSCFG_ITLINE12_SR_COMP1/2). HYST/BLANKSEL/PWRMODE stored.
//!
//! STM32U031 COMP (the `u0_layout` flip, SVD-content detection in
//! mod.rs: a block named "COMP1" whose COMP1_CSR carries a
//! BLANKSEL field, claimed as Comp at the 0x40010200 base): G0-
//! shaped fields (EN[0], INMSEL[7:4], INPSEL[10:8] 3-bit,
//! WINMODE[11], POLARITY[15], HYST[17:16], PWRMODE[19:18],
//! BLANKSEL[24:20], VALUE[30], LOCK[31]) with U0 pin tables per
//! stm32u0xx_ll_comp.h (COMP1 plus PC5/PB2/PA1/PA9/PC6, COMP2 plus
//! PB4/PB6/PA3/PD10; minus DAC1 at INMSEL=4, IO pins at 5..9,
//! VREFINT fractions 0..3 = documented assumption). EXTI 17/18
//! (CMSIS stm32u031xx.h SYSCFG_ITLINE12_SR_COMP1 -> exti[17]).

use crate::system::System;
use super::Peripheral;

/// RW bits of COMP1_CSR (everything except VALUE bit30).
const COMP1_MASK: u32 = (1 << 0)      // EN
    | (0x3 << 2)                      // PWRMODE
    | (0x7 << 4)                      // INMSEL
    | (0x3 << 7)                      // INPSEL
    | (1 << 15)                       // POLARITY
    | (0x3 << 16)                     // HYST
    | (0x7 << 18)                     // BLANKING
    | (1 << 22)                       // BRGEN
    | (1 << 23)                       // SCALEN
    | (0x7 << 25)                     // INMESEL (stored 3b; HAL uses low 2)
    | (1 << 31);                      // LOCK
/// RW bits of COMP2_CSR: COMP1 fields plus WINMODE bit9.
const COMP2_MASK: u32 = COMP1_MASK | (1 << 9);

/// RW bits of a G0 COMP1_CSR (stm32g071.svd fields; VALUE30/WINOUT14 RO).
const COMP_G0_MASK: u32 = (1 << 0)      // EN
    | (0xF << 4)                        // INMSEL (4 bits)
    | (0x3 << 8)                        // INPSEL
    | (1 << 15)                         // POLARITY
    | (0x3 << 16)                       // HYST
    | (0x3 << 18)                       // PWRMODE
    | (0x1F << 20)                      // BLANKSEL
    | (1 << 31);                        // LOCK
/// RW bits of a G0 COMP2_CSR: COMP1 fields plus WINMODE bit11.
const COMP2_G0_MASK: u32 = COMP_G0_MASK | (1 << 11);

/// EXTI lines for G0 COMP1/COMP2 outputs (CMSIS ITLINE12 law).
pub const G0_COMP1_EXTI_LINE: u32 = 17;
pub const G0_COMP2_EXTI_LINE: u32 = 18;

/// EXTI lines for COMP1/COMP2 outputs (WB HAL, see module doc).
pub const COMP1_EXTI_LINE: u32 = 20;
pub const COMP2_EXTI_LINE: u32 = 21;

/// Full-scale level for a digital IO pin read high (12-bit compare
/// domain shared with the DAC atomics: DAC level 0..=4095 vs VDD).
const PIN_HIGH: u32 = 4095;

/// RW bits of a G474 COMP_CxCSR (SVD fields; VALUE bit30 is RO).
const COMP_G4_MASK: u32 = (1 << 0)      // EN
    | (0x7 << 4)                        // INMSEL
    | (1 << 8)                          // INPSEL
    | (1 << 15)                         // POL
    | (0x7 << 16)                       // HYST (3 bits on G4)
    | (0x7 << 19)                       // BLANKSEL
    | (1 << 22)                         // BRGEN
    | (1 << 23)                         // SCALEN
    | (1 << 31);                        // LOCK

/// G474 EXTI lines for COMP1..7 outputs (RM0440 Table 87).
pub const G4_COMP_EXTI_LINES: [u32; 7] = [21, 22, 29, 30, 31, 32, 33];

/// G4 plus-side pins (RM0440 Table 188): [COMP1..7][INPSEL 0/1].
const G4_PLUS: [[(u8, u8); 2]; 7] = [
    [(0, 1), (1, 1)],   // COMP1 PA1/PB1
    [(0, 7), (0, 3)],   // COMP2 PA7/PA3
    [(0, 0), (2, 1)],   // COMP3 PA0/PC1
    [(1, 0), (4, 7)],   // COMP4 PB0/PE7
    [(1, 13), (3, 12)], // COMP5 PB13/PD12
    [(1, 11), (3, 11)], // COMP6 PB11/PD11
    [(1, 14), (3, 14)], // COMP7 PB14/PD14
];

/// G4 minus-side IO pins (RM0440 Table 189): INMSEL=6 / INMSEL=7.
const G4_MINUS6: [(u8, u8); 7] = [
    (0, 4), (0, 5), (5, 1), (4, 8), (1, 10), (3, 10), (3, 15), // PA4 PA5 PF1 PE8 PB10 PD10 PD15
];
const G4_MINUS7: [(u8, u8); 7] = [
    (0, 0), (0, 2), (2, 0), (1, 2), (3, 13), (1, 15), (1, 12), // PA0 PA2 PC0 PB2 PD13 PB15 PB12
];

/// G4 INMSEL=5 DAC1 channels (RM0440 Table 189): Some(true)=DAC1_OUT1,
/// Some(false)=DAC1_OUT2; COMP6/7 select DAC2_CH1 (not published by
/// dac.rs -> fixed assumption, None).
const G4_INMSEL5_DAC1: [Option<bool>; 7] = [
    Some(true), Some(false), Some(true), Some(true), Some(false), None, None,
];

#[derive(Debug, Default)]
pub struct Comp {
    csr1: u32,
    csr2: u32,
    last1: bool,
    last2: bool,
    /// G474 flip (see module doc): seven CSRs + last outputs.
    /// Unused (all-zero) on WB/L4 maps.
    g4_layout: bool,
    /// G4 CSR census (mod.rs from_svd: number of COMP_CnCSR registers —
    /// 7 on G474, 4 on G491/G431). 0 = unset (defaults to 7 when the flip
    /// is set without a census, the G474/unit-test shape).
    g4_count: usize,
    g4_csr: [u32; 7],
    g4_last: [bool; 7],
    /// G0 flip (see module doc): WB pin tables at G0 field offsets.
    g0_layout: bool,
    /// U0 flip (STM32U031 COMP1 block @0x40010200): G0-shaped fields
    /// (INMSEL@4 4-bit, INPSEL@8 3-bit, BLANKSEL@20) with U0 pin
    /// tables (stm32u0xx_ll_comp.h) — see module doc addition.
    u0_layout: bool,
}

/// GPIO IDR level of one pad as a compare level (the harness input
/// state plus output readback — same source EXTI lines sample).
fn pin_level(sys: &System, port: u8, pin: u8) -> u32 {
    let mut gpio = sys.p.gpio.borrow_mut();
    if (gpio.read_port(sys, port) >> pin) & 1 != 0 { PIN_HIGH } else { 0 }
}

/// Minus-side level: Some(level) when the model has a source for the
/// selection, None = the documented fixed assumption (module doc).
fn minus_level(sys: &System, csr: u32, comp2: bool) -> Option<u32> {
    if csr & (1 << 23) != 0 {
        return None; // SCALEN: VREFINT fraction — no model source (doc)
    }
    let inmse = (csr >> 25) & 7;
    let inmsel = (csr >> 4) & 7;
    // IO4/IO5 are the DAC pads (PA4/PA5) on both comparators.
    match (inmse, inmsel) {
        (2, 7) => match crate::peripherals::dac::dac_out1_level() {
            Some(v) => Some(v),
            None => None, // DAC disabled: pad undriven -> assumption
        },
        (3, 7) => match crate::peripherals::dac::dac_out2_level() {
            Some(v) => Some(v),
            None => None,
        },
        (0, 6) => Some(pin_level(sys, 1, if comp2 { 3 } else { 1 })),  // PB3/PB1
        (0, 7) => Some(pin_level(sys, 1, if comp2 { 7 } else { 4 })),  // PB7/PC4
        (1, 7) => Some(pin_level(sys, 0, if comp2 { 2 } else { 0 })),  // PA2/PA0
        _ => None, // reserved/undefined encoding -> assumption
    }
}

/// Plus-side level (WINMODE on COMP2 reroutes to COMP1's INPSEL).
fn plus_level(sys: &System, csr1: u32, csr2: u32, comp2: bool) -> Option<u32> {
    let src = if comp2 && csr2 & (1 << 9) != 0 { csr1 } else if comp2 { csr2 } else { csr1 };
    match (src >> 7) & 3 {
        0 => Some(pin_level(sys, if comp2 { 1 } else { 2 }, if comp2 { 4 } else { 5 })), // PB4/PC5
        1 => Some(pin_level(sys, 1, if comp2 { 6 } else { 2 })),                          // PB6/PB2
        2 => Some(pin_level(sys, 0, if comp2 { 3 } else { 1 })),                          // PA3/PA1
        _ => None, // INPSEL=3: no HAL selection (reserved)
    }
}

/// Raw (pre-polarity) compare output for one comparator.
fn raw_output(sys: &System, csr1: u32, csr2: u32, comp2: bool) -> bool {
    let csr = if comp2 { csr2 } else { csr1 };
    match (plus_level(sys, csr1, csr2, comp2), minus_level(sys, csr, comp2)) {
        (Some(p), Some(m)) => p > m,
        _ => false, // an assumption-only side reads raw 0 (documented)
    }
}

fn value_bit(sys: &System, csr1: u32, csr2: u32, comp2: bool) -> u32 {
    let csr = if comp2 { csr2 } else { csr1 };
    if csr & 1 == 0 { 0 } else { (raw_output(sys, csr1, csr2, comp2) as u32) ^ ((csr >> 15) & 1) }
}

/// G0 minus-side level: single 4-bit INMSEL (no INMESEL/SCALEN on G0).
/// 4/5 = DAC1_OUT1/2, 6/7/8 = IO1/IO2/IO3 pins (stm32g0xx_ll_comp.h:
/// COMP1 PB1/PC4/PA0, COMP2 PB3/PB7/PA2); 0-3 VREFINT -> assumption.
fn g0_minus_level(sys: &System, csr: u32, comp2: bool) -> Option<u32> {
    match (csr >> 4) & 0xF {
        4 => crate::peripherals::dac::dac_out1_level(),
        5 => crate::peripherals::dac::dac_out2_level(),
        6 => Some(pin_level(sys, 1, if comp2 { 3 } else { 1 })), // PB3/PB1
        7 => Some(pin_level(sys, if comp2 { 1 } else { 2 }, if comp2 { 7 } else { 4 })), // PB7/PC4
        8 => Some(pin_level(sys, 0, if comp2 { 2 } else { 0 })), // PA2/PA0
        _ => None, // VREFINT fractions: no model source (documented)
    }
}

/// G0 plus-side level: INPSEL@8 (WB pin tables at the G0 offset);
/// WINMODE on COMP2 (bit11) reroutes to COMP1's INPSEL.
fn g0_plus_level(sys: &System, csr1: u32, csr2: u32, comp2: bool) -> Option<u32> {
    let src = if comp2 && csr2 & (1 << 11) != 0 { csr1 } else if comp2 { csr2 } else { csr1 };
    match (src >> 8) & 3 {
        0 => Some(pin_level(sys, if comp2 { 1 } else { 2 }, if comp2 { 4 } else { 5 })), // PB4/PC5
        1 => Some(pin_level(sys, 1, if comp2 { 6 } else { 2 })),                          // PB6/PB2
        2 => Some(pin_level(sys, 0, if comp2 { 3 } else { 1 })),                          // PA3/PA1
        _ => None, // INPSEL=3: no HAL selection (reserved)
    }
}

fn g0_value_bit(sys: &System, csr1: u32, csr2: u32, comp2: bool) -> u32 {
    let csr = if comp2 { csr2 } else { csr1 };
    if csr & 1 == 0 {
        return 0;
    }
    let raw = match (g0_plus_level(sys, csr1, csr2, comp2), g0_minus_level(sys, csr, comp2)) {
        (Some(p), Some(m)) => p > m,
        _ => false, // an assumption-only side reads raw 0
    };
    (raw as u32) ^ ((csr >> 15) & 1)
}

/// RW bits of a U0 COMP_CSR (stm32u031.svd fields; VALUE30/WINOUT14 RO).
const COMP_U0_MASK: u32 = (1 << 0)      // EN
    | (0xF << 4)                        // INMSEL (4 bits)
    | (0x7 << 8)                        // INPSEL (3 bits)
    | (1 << 11)                         // WINMODE
    | (1 << 15)                         // POLARITY
    | (0x3 << 16)                       // HYST
    | (0x3 << 18)                       // PWRMODE
    | (0x1F << 20)                      // BLANKSEL
    | (1 << 31);                        // LOCK

/// U0 EXTI lines for COMP1/COMP2 outputs (CMSIS stm32u031xx.h
/// SYSCFG_ITLINE12_SR_COMP1 -> exti[17]; COMP2 -> exti[18], the G0
/// ITLINE12 pair law).
pub const U0_COMP1_EXTI_LINE: u32 = 17;
pub const U0_COMP2_EXTI_LINE: u32 = 18;

/// U0 minus-side level (stm32u0xx_ll_comp.h pin tables): INMSEL 4 =
/// DAC1_OUT1, 5..9 = IO pins; 0..3 = VREFINT fractions (no model
/// source -> documented assumption).
fn u0_minus_level(sys: &System, csr: u32, comp2: bool) -> Option<u32> {
    match (csr >> 4) & 0xF {
        4 => crate::peripherals::dac::dac_out1_level(),
        5 => Some(pin_level(sys, if comp2 { 1 } else { 2 }, if comp2 { 7 } else { 4 })), // PB7/PC4
        6 => Some(pin_level(sys, 1, if comp2 { 3 } else { 1 })),  // PB3/PB1
        7 => Some(pin_level(sys, 0, if comp2 { 2 } else { 0 })),  // PA2/PA0
        8 => Some(pin_level(sys, 0, 4)),                          // PA4 both
        9 => Some(pin_level(sys, 0, 5)),                          // PA5 both
        _ => None, // VREFINT fractions: no model source (documented)
    }
}

/// U0 plus-side level: INPSEL@8 3-bit (COMP1: PC5/PB2/PA1/PA9/PC6;
/// COMP2: PB4/PB6/PA3/PD10); WINMODE on COMP2 reroutes to COMP1's
/// INPSEL (G0-shaped law).
fn u0_plus_level(sys: &System, csr1: u32, csr2: u32, comp2: bool) -> Option<u32> {
    let src = if comp2 && csr2 & (1 << 11) != 0 { csr1 } else if comp2 { csr2 } else { csr1 };
    let sel = (src >> 8) & 7;
    match (comp2, sel) {
        (false, 0) => Some(pin_level(sys, 2, 5)),  // PC5
        (false, 1) => Some(pin_level(sys, 1, 2)),  // PB2
        (false, 2) => Some(pin_level(sys, 0, 1)),  // PA1
        (false, 3) => Some(pin_level(sys, 0, 9)),  // PA9
        (false, 4) => Some(pin_level(sys, 2, 6)),  // PC6
        (true, 0) => Some(pin_level(sys, 1, 4)),   // PB4
        (true, 1) => Some(pin_level(sys, 1, 6)),   // PB6
        (true, 2) => Some(pin_level(sys, 0, 3)),   // PA3
        (true, 3) => Some(pin_level(sys, 3, 10)),  // PD10
        _ => None, // reserved INPSEL encodings
    }
}

fn u0_value_bit(sys: &System, csr1: u32, csr2: u32, comp2: bool) -> u32 {
    let csr = if comp2 { csr2 } else { csr1 };
    if csr & 1 == 0 {
        return 0;
    }
    let raw = match (u0_plus_level(sys, csr1, csr2, comp2), u0_minus_level(sys, csr, comp2)) {
        (Some(p), Some(m)) => p > m,
        _ => false, // an assumption-only side reads raw 0
    };
    (raw as u32) ^ ((csr >> 15) & 1)
}

impl Comp {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "COMP" { Some(Box::new(Self::default())) } else { None }
    }

    fn write_csr(csr: &mut u32, value: u32, mask: u32) {
        if *csr & (1 << 31) != 0 {
            return; // LOCK engaged: CSR frozen until reset
        }
        *csr = value & mask;
    }

    /// G474 flip (mod.rs: COMP block carrying COMP_C1CSR — present in
    /// every G4 SVD; G491/G431 have COMP_C1..C4CSR only). See doc.
    pub fn set_g4_layout(&mut self, v: bool) { self.g4_layout = v; }
    pub fn g4_layout(&self) -> bool { self.g4_layout }

    /// G4 CSR census from the SVD (mod.rs). Only the first `n` CSRs
    /// exist on the map (G491/G431: 4, G474: 7).
    pub fn set_g4_count(&mut self, n: usize) { self.g4_count = n; }
    pub fn g4_count(&self) -> usize {
        let n = if self.g4_count == 0 { 7 } else { self.g4_count };
        n.min(7)
    }

    /// G0 flip (mod.rs: COMP1_CSR carrying a BLANKSEL field).
    pub fn set_g0_layout(&mut self, v: bool) { self.g0_layout = v; }
    pub fn g0_layout(&self) -> bool { self.g0_layout }

    /// U0 flip (mod.rs: a "COMP1" block whose COMP1_CSR carries a
    /// BLANKSEL field — STM32U031; H7 COMP1 blocks carry SR/CFGR
    /// registers instead and stay with CompH7).
    pub fn set_u0_layout(&mut self, v: bool) { self.u0_layout = v; }
    pub fn u0_layout(&self) -> bool { self.u0_layout }

    /// Recompute both U0 outputs; fire EXTI 17/18 edges.
    fn evaluate_u0(&mut self, sys: &System) {
        let v1 = u0_value_bit(sys, self.csr1, self.csr2, false) != 0;
        let v2 = u0_value_bit(sys, self.csr1, self.csr2, true) != 0;
        if v1 != self.last1 {
            self.last1 = v1;
            fire_exti(sys, U0_COMP1_EXTI_LINE, v1);
        }
        if v2 != self.last2 {
            self.last2 = v2;
            fire_exti(sys, U0_COMP2_EXTI_LINE, v2);
        }
    }

    /// Recompute both G0 outputs; fire EXTI 17/18 edges.
    fn evaluate_g0(&mut self, sys: &System) {
        let v1 = g0_value_bit(sys, self.csr1, self.csr2, false) != 0;
        let v2 = g0_value_bit(sys, self.csr1, self.csr2, true) != 0;
        if v1 != self.last1 {
            self.last1 = v1;
            fire_exti(sys, G0_COMP1_EXTI_LINE, v1);
        }
        if v2 != self.last2 {
            self.last2 = v2;
            fire_exti(sys, G0_COMP2_EXTI_LINE, v2);
        }
    }

    /// Pad level as a compare level. Raw peek (no read callbacks):
    /// evaluate runs under the COMP slot borrow — same rule as the
    /// SYSCFG F3 datapath (syscfg.rs pin_level).
    fn g4_pin_level(sys: &System, port: u8, pin: u8) -> u32 {
        if sys.p.gpio.borrow().pin_level_raw(port, pin) { PIN_HIGH } else { 0 }
    }

    fn g4_plus_level(sys: &System, csr: u32, i: usize) -> u32 {
        let sel = ((csr >> 8) & 1) as usize;
        let (p, n) = G4_PLUS[i][sel];
        Self::g4_pin_level(sys, p, n)
    }

    /// Minus-side level: None = documented fixed assumption
    /// (VREFINT scaler selections, DAC3/DAC4/DAC2 channels with no
    /// published pin atomics — see module doc).
    fn g4_minus_level(sys: &System, csr: u32, i: usize) -> Option<u32> {
        match (csr >> 4) & 7 {
            5 => match G4_INMSEL5_DAC1[i] {
                Some(true) => crate::peripherals::dac::dac_out1_level(),
                Some(false) => crate::peripherals::dac::dac_out2_level(),
                None => None,
            },
            6 => { let (p, n) = G4_MINUS6[i]; Some(Self::g4_pin_level(sys, p, n)) }
            7 => { let (p, n) = G4_MINUS7[i]; Some(Self::g4_pin_level(sys, p, n)) }
            _ => None, // 0..=3 VREFINT scaler, 4 = DAC3/DAC4: assumption
        }
    }

    /// Recompute G4 outputs; fire EXTI edges (lines 21,22,29..33).
    /// Only the census comparators exist (G491/G431: COMP1..4).
    fn g4_evaluate(&mut self, sys: &System) {
        for i in 0..self.g4_count() {
            let csr = self.g4_csr[i];
            let v = if csr & 1 == 0 {
                false
            } else {
                let raw = match (Some(Self::g4_plus_level(sys, csr, i)),
                                 Self::g4_minus_level(sys, csr, i)) {
                    (Some(p), Some(m)) => p > m,
                    _ => false, // an assumption-only side reads raw 0
                };
                raw ^ ((csr >> 15) & 1 != 0)
            };
            if v != self.g4_last[i] {
                self.g4_last[i] = v;
                fire_exti(sys, G4_COMP_EXTI_LINES[i], v);
            }
        }
    }

    /// Recompute both outputs; fire EXTI line edges for changes.
    /// Borrow note: runs under the COMP slot borrow; EXTI is a
    /// different slot (try_borrow_mut skips our own slot in the scan).
    fn evaluate(&mut self, sys: &System) {
        let v1 = value_bit(sys, self.csr1, self.csr2, false) != 0;
        let v2 = value_bit(sys, self.csr1, self.csr2, true) != 0;
        if v1 != self.last1 {
            self.last1 = v1;
            fire_exti(sys, COMP1_EXTI_LINE, v1);
        }
        if v2 != self.last2 {
            self.last2 = v2;
            fire_exti(sys, COMP2_EXTI_LINE, v2);
        }
    }
}

/// Deliver a COMP output edge to the EXTI slot (if the map has one).
fn fire_exti(sys: &System, line: u32, level: bool) {
    for slot in &sys.p.peripherals {
        if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
            if let Some(e) = b.as_any_mut().downcast_mut::<crate::peripherals::exti::Exti>() {
                e.fire_line(sys, line, level);
                break;
            }
        }
    }
}

impl Peripheral for Comp {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        if self.g4_layout {
            self.g4_evaluate(sys);
            if offset % 4 == 0 && (offset / 4) < self.g4_count() as u32 {
                let i = (offset / 4) as usize;
                return self.g4_csr[i] | ((self.g4_last[i] as u32) << 30);
            }
            return 0;
        }
        // Evaluate first: a DAC change since the last write/tick must
        // edge EXTI and show in VALUE on this very read (live rule).
        if self.u0_layout { self.evaluate_u0(sys); }
        else if self.g0_layout { self.evaluate_g0(sys); } else { self.evaluate(sys); }
        match offset {
            0x0 => self.csr1 | ((self.last1 as u32) << 30),
            0x4 => self.csr2 | ((self.last2 as u32) << 30),
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if self.g4_layout {
            if offset % 4 == 0 && (offset / 4) < self.g4_count() as u32 {
                let i = (offset / 4) as usize;
                Self::write_csr(&mut self.g4_csr[i], value, COMP_G4_MASK);
            }
            self.g4_evaluate(sys);
            return;
        }
        let (m1, m2) = if self.u0_layout {
            (COMP_U0_MASK, COMP_U0_MASK)
        } else if self.g0_layout {
            (COMP_G0_MASK, COMP2_G0_MASK)
        } else {
            (COMP1_MASK, COMP2_MASK)
        };
        match offset {
            0x0 => Self::write_csr(&mut self.csr1, value, m1),
            0x4 => Self::write_csr(&mut self.csr2, value, m2),
            _ => {}
        }
        if self.u0_layout { self.evaluate_u0(sys); }
        else if self.g0_layout { self.evaluate_g0(sys); } else { self.evaluate(sys); }
    }

    fn tick(&mut self, sys: &System) {
        // Catches DAC-level changes (they land between guest steps)
        // even when the guest never polls CSR.
        if self.g4_layout { self.g4_evaluate(sys); }
        else if self.u0_layout { self.evaluate_u0(sys); }
        else if self.g0_layout { self.evaluate_g0(sys); }
        else { self.evaluate(sys); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peripherals::dac::Dac;

    fn en_dac(sys: &System, ch: u8, level: u32) {
        // Real DAC write path: CR EN + DHR12R -> DOR + atomic publish.
        let mut d = Dac::default();
        d.write(sys, 0x00, if ch == 1 { 1 } else { 1 << 16 });
        d.write(sys, if ch == 1 { 0x08 } else { 0x14 }, level);
    }

    #[test]
    fn reset_values_and_csr_round_trip() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Comp::new("COMP").unwrap();
        assert!(boxed.as_any_mut().downcast_mut::<Comp>().is_some());
        assert_eq!(boxed.read(&sys, 0x0), 0, "COMP1_CSR reset");
        assert_eq!(boxed.read(&sys, 0x4), 0, "COMP2_CSR reset");
        // EN | INMSEL=3 | INPSEL=2 | HYST=1 : VALUE follows polarity (0).
        let v1 = 1 | (3 << 4) | (2 << 7) | (1 << 16);
        boxed.write(&sys, 0x0, v1);
        assert_eq!(boxed.read(&sys, 0x0), v1, "COMP1_CSR round-trips, VALUE=0");
        // COMP2 with WINMODE + POLARITY: VALUE = POLARITY while enabled.
        let v2 = 1 | (1 << 9) | (1 << 15) | (2 << 18);
        boxed.write(&sys, 0x4, v2);
        assert_eq!(boxed.read(&sys, 0x4), v2 | (1 << 30), "COMP2 VALUE=polarity");
        // Reserved/VALUE bits never stick on write.
        boxed.write(&sys, 0x0, 0xFFFF_FFFF & !(1 << 30) & !(1 << 31));
        let r = boxed.read(&sys, 0x0);
        assert_eq!(r & COMP1_MASK & !(1 << 31), COMP1_MASK & !(1 << 31), "all RW fields store");
    }

    #[test]
    fn value_follows_polarity_only_when_enabled() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Comp::new("COMP").unwrap();
        // POLARITY set but EN clear: output reads 0.
        boxed.write(&sys, 0x0, 1 << 15);
        assert_eq!(boxed.read(&sys, 0x0) >> 30, 0, "disabled COMP1 VALUE=0");
        // EN set: VALUE = POLARITY under the documented assumption.
        boxed.write(&sys, 0x0, 1 | (1 << 15));
        assert_eq!(boxed.read(&sys, 0x0) >> 30, 1, "enabled+polarity VALUE=1");
        boxed.write(&sys, 0x0, 1);
        assert_eq!(boxed.read(&sys, 0x0) >> 30, 0, "enabled, no polarity VALUE=0");
    }

    #[test]
    fn dac_out1_vs_pin_compare_is_real() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Comp::new("COMP").unwrap();
        // COMP1: INPSEL=2 (PA1, driven low by default) vs INM = IO4
        // (INMESEL=2, INMSEL=7) = DAC1_OUT1.
        // COMP1: INPSEL=2 (PA1) vs INM = IO4 (INMESEL=2, INMSEL=7) =
        // DAC1_OUT1 on the MINUS side: VALUE=1 iff PA1 > DAC level.
        en_dac(&sys, 1, 0x800);
        let csr = 1 | (7 << 4) | (2 << 7) | (2 << 25);
        boxed.write(&sys, 0x0, csr);
        assert_eq!(boxed.read(&sys, 0x0) >> 30, 0, "PA1 low (0) > DAC 0x800: raw 0");
        sys.p.gpio.borrow_mut().set_input_pin(0, 1, true); // PA1 high
        assert_eq!(boxed.read(&sys, 0x0) >> 30, 1, "PA1 high (4095) > DAC 0x800: raw 1");
        en_dac(&sys, 1, 0xFFF);
        assert_eq!(boxed.read(&sys, 0x0) >> 30, 0, "PA1 4095 > DAC 0xFFF: raw 0 (equal)");
        // Polarity inverts the real compare too.
        en_dac(&sys, 1, 0x800);
        boxed.write(&sys, 0x0, csr | (1 << 15));
        assert_eq!(boxed.read(&sys, 0x0) >> 30, 0, "inverted raw 1: VALUE=0");
        // DAC disabled -> assumption side -> raw 0 -> VALUE=polarity.
        let mut d = Dac::default();
        d.write(&sys, 0x00, 0);
        assert_eq!(boxed.read(&sys, 0x0) >> 30, 1, "DAC off: raw 0, VALUE=polarity=1");
    }

    #[test]
    fn dac_change_edges_exti_line20_and_irq22() {
        // Real WB system (COMP + reseated EXTI slots on one map —
        // evaluate's EXTI delivery scans THIS system's slots; the
        // new_wasm dummy map carries no EXTI slot at all).
        let sys = crate::system::WasmSystem::new_svd(
            include_str!("../../../site/vendor/stm32wb55xx.svd"));
        let p = &sys.p;
        let comp_slot = p.peripherals.iter().find(|s| s.start == 0x4001_0200)
            .expect("COMP slot on WB map");
        let exti_slot = p.peripherals.iter().find(|s| s.start == 0x5800_0800)
            .expect("EXTI slot on WB map");
        // Arm WB EXTI line 20 rising + C1IMR1 mask (reseated seats).
        {
            let mut b = exti_slot.peripheral.borrow_mut();
            let e = b.as_any_mut().downcast_mut::<crate::peripherals::exti::Exti>().unwrap();
            assert!(e.wb_layout(), "WB reseat engaged on the WB map");
            e.write(&sys, 0x80, 1 << 20); // C1IMR1
            e.write(&sys, 0x00, 1 << 20); // RTSR1
        }
        // Deterministic start: DAC at full scale on the minus side,
        // PA1 low -> raw 0. Raising PA1 (plus) above it edges EXTI.
        en_dac(&sys, 1, 0xFFF);
        let csr = 1 | (7 << 4) | (2 << 7) | (2 << 25); // EN, PA1 vs DAC_OUT1
        {
            let mut b = comp_slot.peripheral.borrow_mut();
            b.write(&sys, 0x0, csr);
        }
        en_dac(&sys, 1, 0x800); // minus drops; PA1 still low: still raw 0
        sys.p.gpio.borrow_mut().set_input_pin(0, 1, true); // PA1 high
        {
            // COMP slot borrowed here: evaluate's EXTI delivery must
            // take the EXTI slot separately (try_borrow_mut scan).
            let mut b = comp_slot.peripheral.borrow_mut();
            b.tick(&sys); // output 0->1: rising edge on line 20
        }
        let pr = {
            let mut b = exti_slot.peripheral.borrow_mut();
            let e = b.as_any_mut().downcast_mut::<crate::peripherals::exti::Exti>().unwrap();
            e.read(&sys, 0x0C) // PR1 (reseated seat)
        };
        assert_eq!(pr & (1 << 20), 1 << 20, "EXTI PR1 line20 latched on COMP1 rising");
        assert!(sys.p.nvic.borrow().irq_pending(22), "shared COMP IRQ22 pended");
    }

    #[test]
    fn lock_freezes_csr() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Comp::new("COMP").unwrap();
        let locked = 1 | (1 << 31);
        boxed.write(&sys, 0x0, locked);
        assert_eq!(boxed.read(&sys, 0x0) & (1 << 31), 1 << 31, "LOCK set");
        boxed.write(&sys, 0x0, 0);
        assert_eq!(boxed.read(&sys, 0x0) & 1, 1, "locked CSR ignores config writes");
        // The other comparator is independent.
        boxed.write(&sys, 0x4, 1 << 15);
        assert_eq!(boxed.read(&sys, 0x4) & (1 << 15), 1 << 15, "COMP2 unaffected");
    }

    fn g4_boxed() -> Box<dyn Peripheral> {
        let mut b = Comp::new("COMP").unwrap();
        b.as_any_mut().downcast_mut::<Comp>().unwrap().set_g4_layout(true);
        b
    }

    #[test]
    fn g4_csr_reset_store_mask_and_lock() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = g4_boxed();
        // Reset seats: all seven CSRs read 0.
        for off in [0x0u32, 0x4, 0x8, 0xC, 0x10, 0x14, 0x18] {
            assert_eq!(boxed.read(&sys, off), 0, "COMP_CxCSR reset at +{off:#x}");
        }
        // COMP1 store: EN | INMSEL=5 | INPSEL=1 | HYST=7 | BLANKSEL=5
        // (G4 3-bit fields at [18:16]/[21:19]) + reserved bits set —
        // reserved (bits 9..14, 24..29) must drop, VALUE(30) composes.
        let v = 1 | (5 << 4) | (1 << 8) | (7 << 16) | (5 << 19)
            | (0x3F << 9) | (0x3F << 24);
        boxed.write(&sys, 0x0, v);
        let r = boxed.read(&sys, 0x0);
        assert_eq!(r & !((1 << 30) | (1 << 31)), v & COMP_G4_MASK & !((1 << 30) | (1 << 31)),
            "G4 COMP1_CSR stores SVD fields only");
        assert_eq!(r & (0x3F << 9), 0, "reserved bits 14:9 dropped");
        // LOCK freezes COMP1 only; COMP2 stays writable.
        boxed.write(&sys, 0x0, v | (1 << 31));
        boxed.write(&sys, 0x0, 0);
        assert_eq!(boxed.read(&sys, 0x0) & 1, 1, "locked G4 COMP1 ignores writes");
        boxed.write(&sys, 0x4, 1 << 15);
        assert_eq!(boxed.read(&sys, 0x4) & (1 << 15), 1 << 15, "G4 COMP2 unaffected");
        // WB layout untouched by the flip default.
        let mut wb = Comp::new("COMP").unwrap();
        assert!(!wb.as_any_mut().downcast_mut::<Comp>().unwrap().g4_layout(),
            "WB default has no G4 flip");
    }

    #[test]
    fn g4_dac_vs_pin_compare_is_real() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = g4_boxed();
        // COMP1: INPSEL=0 -> PA1; INMSEL=5 -> DAC1_CH1 (RM0440 T.189).
        en_dac(&sys, 1, 0x800);
        let csr1 = 1 | (5 << 4);
        boxed.write(&sys, 0x0, csr1);
        assert_eq!(boxed.read(&sys, 0x0) >> 30, 0, "PA1 low > DAC 0x800: raw 0");
        sys.p.gpio.borrow_mut().set_input_pin(0, 1, true); // PA1 high
        assert_eq!(boxed.read(&sys, 0x0) >> 30, 1, "PA1 4095 > DAC 0x800: raw 1");
        en_dac(&sys, 1, 0xFFF);
        assert_eq!(boxed.read(&sys, 0x0) >> 30, 0, "equal levels: raw 0");
        // COMP7 (+0x18 seat): INPSEL=0 -> PB14, INMSEL=6 -> PD15.
        let csr7 = 1 | (6 << 4);
        boxed.write(&sys, 0x18, csr7);
        assert_eq!(boxed.read(&sys, 0x18) >> 30, 0, "PB14 low > PD15 low: raw 0");
        sys.p.gpio.borrow_mut().set_input_pin(1, 14, true); // PB14 high
        assert_eq!(boxed.read(&sys, 0x18) >> 30, 1, "PB14 high > PD15 low: raw 1");
        sys.p.gpio.borrow_mut().set_input_pin(3, 15, true); // PD15 high
        assert_eq!(boxed.read(&sys, 0x18) >> 30, 0, "PB14 high > PD15 high: raw 0");
        // COMP2 INMSEL=5 -> DAC1_CH2 (PA7 plus, low): raw 0; PA7 high -> 1.
        en_dac(&sys, 2, 0x800);
        boxed.write(&sys, 0x4, 1 | (5 << 4));
        assert_eq!(boxed.read(&sys, 0x4) >> 30, 0, "PA7 low > DAC1_CH2: raw 0");
        sys.p.gpio.borrow_mut().set_input_pin(0, 7, true);
        assert_eq!(boxed.read(&sys, 0x4) >> 30, 1, "PA7 high > DAC1_CH2: raw 1");
    }

    #[test]
    fn g4_real_system_exti_lines_and_group_irqs() {
        let sys = crate::system::WasmSystem::new_svd(
            include_str!("../../../site/vendor/stm32g474.svd"));
        let p = &sys.p;
        let comp_slot = p.peripherals.iter().find(|s| s.start == 0x4001_0200)
            .expect("COMP slot on G474 map");
        let exti_slot = p.peripherals.iter().find(|s| s.start == 0x4001_0400)
            .expect("EXTI slot on G474 map");
        {
            let mut b = comp_slot.peripheral.borrow_mut();
            assert!(b.as_any_mut().downcast_mut::<Comp>().unwrap().g4_layout(),
                "G4 COMP flip engaged on G474 map");
        }
        {
            let mut b = exti_slot.peripheral.borrow_mut();
            let e = b.as_any_mut().downcast_mut::<crate::peripherals::exti::Exti>().unwrap();
            assert!(e.g4_layout(), "G4 EXTI flip engaged on G474 map");
            // Line 21 (COMP1) + line 29 (COMP3) rising, canonical IMR1.
            e.write(&sys, 0x00, (1 << 21) | (1 << 29));
            e.write(&sys, 0x08, (1 << 21) | (1 << 29));
            assert_eq!(e.read(&sys, 0x00) & (1 << 29), 1 << 29,
                "G4 IMR1 stores bit29 (widened mask)");
            // Line 33 (COMP7) rising via the *2 group (IMR2 bit1).
            e.write(&sys, 0x18, 1 << 1);
            e.write(&sys, 0x20, 1 << 1);
        }
        // COMP1: PA1 high > DAC1_CH1 mid -> line21 rising -> IRQ64.
        en_dac(&sys, 1, 0x800);
        sys.p.gpio.borrow_mut().set_input_pin(0, 1, true);
        {
            let mut b = comp_slot.peripheral.borrow_mut();
            b.write(&sys, 0x0, 1 | (5 << 4));
        }
        // COMP3: PA0 high > PF1 low (INMSEL=6) -> line29 rising -> IRQ64.
        sys.p.gpio.borrow_mut().set_input_pin(0, 0, true);
        {
            let mut b = comp_slot.peripheral.borrow_mut();
            b.write(&sys, 0x8, 1 | (6 << 4));
        }
        // COMP7: PB14 high > PD15 low -> line33 rising -> IRQ66.
        sys.p.gpio.borrow_mut().set_input_pin(1, 14, true);
        {
            let mut b = comp_slot.peripheral.borrow_mut();
            b.write(&sys, 0x18, 1 | (6 << 4));
        }
        let (pr1, pr2) = {
            let mut b = exti_slot.peripheral.borrow_mut();
            let e = b.as_any_mut().downcast_mut::<crate::peripherals::exti::Exti>().unwrap();
            (e.read(&sys, 0x14), e.read(&sys, 0x2C))
        };
        assert_eq!(pr1 & (1 << 21), 1 << 21, "EXTI PR1 line21 latched (COMP1)");
        assert_eq!(pr1 & (1 << 29), 1 << 29, "EXTI PR1 line29 latched (COMP3)");
        assert_eq!(pr2 & (1 << 1), 1 << 1, "EXTI PR2 line33 latched (COMP7)");
        assert!(sys.p.nvic.borrow().irq_pending(64), "COMP1_2_3 IRQ64 pended");
        assert!(sys.p.nvic.borrow().irq_pending(66), "COMP7 IRQ66 pended");
        assert!(!sys.p.nvic.borrow().irq_pending(22), "WB COMP IRQ22 not pended on G4");
    }

    #[test]
    fn names_claimed_exactly() {
        assert!(Comp::new("COMP").is_some());
        assert!(Comp::new("COMP1").is_none(), "SVD peripheral is the single COMP block");
        assert!(Comp::new("DAC1").is_none());
    }
}
