use crate::system::System;
use super::Peripheral;

/// STM32F303 SYSCFG_COMP_OPAMP block (comp/opamp CSRs inside SYSCFG).
///
/// On F3 the SYSCFG (0x40010000) carries COMP1..7_CSR @0x1C stride 4
/// and OPAMP1..4_CSR @0x38 stride 4 alongside the SYSCFG register
/// window (CFGR1@0x00, RCR@0x04, EXTICR1-4@0x08.., CFGR2@0x18,
/// CFGR4@0x48, CFGR3@0x50) — detected by SVD content (the
/// SYSCFG_COMP_OPAMP peripheral name in mod.rs `from_svd` flip:
/// `set_f3_layout`). COMP_CSR bitfields per stm32f303.svd:
/// EN@0, COMP1_INP_DAC@1 (COMP1 only), MODE@2:2, INSEL@4:3,
/// INPSEL@7 (COMP2-7), INMSEL@9 (COMP2), WINMODE@9 (COMP4/6),
/// OUT_SEL@10:4, POL@15, HYST@16:2, BLANKING@18:3, OUT@30 (RO),
/// LOCK@31.
///
/// Analog datapath (sources the model provably has, WB COMP pattern):
/// - DAC-selected inputs read the DAC pin atomics (dac.rs publishes
///   DOR levels lock-free): COMP1 plus INP_DAC=1 -> DAC1_OUT1;
///   minus INSEL=4 -> DAC1_OUT1, INSEL=5 -> DAC1_OUT2 (PA4/PA5 pads),
///   COMP2 INMSEL=1 -> DAC1_OUT2. DAC-vs-pin compares are real
///   end-to-end (DHR write -> COMP OUT).
/// - Pin inputs read the GPIO IDR level (driven-high = 4095, low = 0)
///   per the STM32F3 HAL LL_COMP pin tables (stm32f3xx_ll_comp.h,
///   F303xC/xE branch): plus IO1/IO2 and minus IO1/IO2 below.
/// - WINMODE (COMP4/COMP6): the plus side takes the companion
///   comparator's output (COMP3/COMP5) as a digital level — the
///   window-comparator routing.
/// - Minus INSEL 0..3 (VREFINT fractions): FIXED ASSUMPTION (raw 0) —
///   no VREFINT source exists in the model (same verdict as the WB
///   COMP scaler). HYST/BLANKING/MODE/OUT_SEL stored, not applied
///   (propagation/fanout only, no guest-observable behaviour).
///
/// Output edges fire EXTI lines 21..27 (evaluate on every COMP CSR
/// read/write — live rule, like WB COMP); the EXTI model's F3 flip
/// pends the group IRQs COMP123=64 / COMP456=65 / COMP7=66.
/// LOCK freezes CSR writes until reset (silicon semantics).
/// OPAMP CSRs: store + LOCK freeze (trims/gain/selection bits;
/// no analog output datapath — OPAMP outputs feed no modeled load).
pub struct Syscfg {
    pub memrm: u32,
    pub pmc: u32,
    pub exticr: [u32; 4],
    cmpc_read: bool,
    /// VREFBUF lives INSIDE the SYSCFG window on L4/WB silicon
    /// (CSR@+0x30, CCR@+0x34 relative to the SYSCFG base). Where the
    /// SVD lists VREFBUF as a separate peripheral (G0/G4/L4/L5 at
    /// 0x40010030), the bus routes those addresses to the Vrefbuf
    /// slot model ahead of this window (Peripherals::vrefbuf_slot_covers,
    /// §209 defect) — the regs below then serve only combined-window
    /// maps with no separate slot (WB55 SYSCFG_VREFBUF shape) and the
    /// direct unit pin. Presence is SVD-gated (set_vrefbuf from the
    /// mod.rs hook when a VREFBUF / SYSCFG_VREFBUF peripheral exists):
    /// on F4 maps +0x30 stays the read-0 hole it always was.
    vrefbuf: bool,
    vref_csr: u32,
    vref_ccr: u32,
    /// F1 AFIO layout (SVD-content detection in mod.rs: an "AFIO" block
    /// claims the syscfg dispatch window instead of F4 SYSCFG). Offsets
    /// 0x08..0x14 (EXTICR1..4) coincide with the F4 map, so `exticr`
    /// is shared; 0x00/0x04 split into EVCR/MAPR (vs MEMRMP/PMC) and
    /// 0x1C gains MAPR2. Off = F4 map, byte-identical.
    f1_layout: bool,
    evcr: u32,
    mapr: u32,
    mapr2: u32,
    /// F303 SYSCFG_COMP_OPAMP layout flip (SVD-content detection:
    /// the SYSCFG_COMP_OPAMP peripheral name). Mutually exclusive
    /// with f1_layout by construction (one flip per map family).
    f3_layout: bool,
    /// F3 SYSCFG window stores.
    cfgr1: u32,
    rcr: u32,
    cfgr2: u32,
    cfgr3: u32,
    cfgr4: u32,
    /// COMP1..7 CSR config words (OUT bit composed on read).
    comp_csr: [u32; 7],
    /// Last evaluated comparator outputs (OUT bits + edge detect).
    comp_out: [bool; 7],
    /// STM32F0 SYSCFG_COMP layout flip (SVD-content detection: the
    /// SYSCFG_COMP peripheral name). F0 packs COMP1 (low half) and
    /// COMP2 (high half) into ONE COMP_CSR word @0x1C — not the F3
    /// stride-4 CSR array. Halves share one field layout (CMSIS
    /// stm32f072xb.h COMP_CSR_*_Pos): EN[0], MODE[2:1] (COMP2) /
    /// SW1[1] (COMP1 only), INSEL[6:4], WNDWEN[7] (COMP2 only),
    /// OUTSEL[10:8], POL[11], HYST[13:12], OUT[14] (RO), LOCK[15].
    f0_layout: bool,
    /// F0 packed COMP halves (stored masked; OUT composed on read).
    comp_f0: [u32; 2],
    comp_f0_out: [bool; 2],
    /// STM32L0 SYSCFG_COMP layout flip (SVD-content detection: the
    /// SYSCFG_COMP block carries full-word COMP1_CSR@0x18 /
    /// COMP2_CSR@0x1C registers — NOT the F0 packed word. Distinct
    /// from f0_layout by register name (COMP1_CSR vs COMP_CSR)).
    l0_layout: bool,
    /// L0 COMP CSR words (stored masked; VALUE@30 composed on read).
    comp_l0: [u32; 2],
    comp_l0_out: [bool; 2],
    /// OPAMP1..4 CSR config words.
    opamp_csr: [u32; 4],
}

/// RW mask of COMP1_CSR (F3): EN, INP_DAC, MODE, INSEL, OUT_SEL,
/// POL, HYST, BLANKING, LOCK (OUT@30 is read-only).
const COMP1_F3_MASK: u32 = (1 << 0) | (1 << 1) | (0x3 << 2) | (0x7 << 4)
    | (0xF << 10) | (1 << 15) | (0x3 << 16) | (0x7 << 18) | (1 << 31);
/// COMP2..7 base: COMP1 fields minus INP_DAC, plus INPSEL@7.
const COMPX_F3_MASK: u32 = (1 << 0) | (0x3 << 2) | (0x7 << 4) | (1 << 7)
    | (0xF << 10) | (1 << 15) | (0x3 << 16) | (0x7 << 18) | (1 << 31);

fn comp_mask(i: usize) -> u32 {
    match i {
        0 => COMP1_F3_MASK,
        1 => COMPX_F3_MASK | (1 << 9), // COMP2INMSEL
        3 | 5 => COMPX_F3_MASK | (1 << 9), // COMP4/COMP6 WINMODE
        _ => COMPX_F3_MASK,
    }
}

/// RW mask of OPAMPx_CSR (F3): every config field from the SVD
/// except OUTCAL@30 (read-only calibration result on silicon).
const OPAMP_F3_MASK: u32 = (1 << 0) | (1 << 1) | (0x3 << 2) | (0x3 << 5)
    | (1 << 7) | (1 << 8) | (0x3 << 9) | (1 << 11) | (0x3 << 12)
    | (0xF << 14) | (1 << 18) | (0x1F << 19) | (0x1F << 24) | (1 << 29)
    | (1 << 31);

/// SYSCFG_CFGR1 RW mask (F3 SVD fields).
const CFGR1_F3_MASK: u32 = 0x3 | (1 << 5) | (1 << 6) | (1 << 7) | (1 << 8)
    | (1 << 11) | (1 << 12) | (1 << 13) | (1 << 14) | (0x3F << 16)
    | (0x3 << 22) | (0x3F << 26);

/// Full-scale compare level for a digital pin read high (12-bit
/// domain shared with the DAC atomics: DAC level 0..=4095 vs VDD).
const PIN_HIGH: u32 = 4095;

/// COMP plus-side pin tables (port, pin) per comparator index
/// 0..6 = COMP1..7: IO1 / IO2 (STM32F3 HAL LL_COMP, F303 branch).
/// COMP1 has no INPSEL (PA1 / DAC-switched, handled separately).
const PLUS_IO1: [(u8, u8); 7] = [
    (0, 1),  // COMP1 PA1
    (0, 7),  // COMP2 PA7
    (1, 14), // COMP3 PB14
    (1, 0),  // COMP4 PB0
    (3, 12), // COMP5 PD12
    (3, 11), // COMP6 PD11
    (0, 0),  // COMP7 PA0
];
const PLUS_IO2: [(u8, u8); 7] = [
    (0, 1),  // COMP1: same pin (no INPSEL)
    (0, 3),  // COMP2 PA3
    (3, 14), // COMP3 PD14
    (4, 7),  // COMP4 PE7
    (1, 13), // COMP5 PB13
    (1, 11), // COMP6 PB11
    (2, 1),  // COMP7 PC1
];

/// COMP minus-side IO1 pins (INSEL=6).
const MINUS_IO1: [(u8, u8); 7] = [
    (0, 0),  // COMP1 PA0
    (0, 2),  // COMP2 PA2
    (3, 15), // COMP3 PD15
    (4, 8),  // COMP4 PE8
    (3, 13), // COMP5 PD13
    (3, 10), // COMP6 PD10
    (2, 0),  // COMP7 PC0
];

/// COMP minus-side IO2 pins (INSEL=7; COMP3-6 only).
const MINUS_IO2: [Option<(u8, u8)>; 7] = [
    None,
    None,
    Some((1, 12)), // COMP3 PB12
    Some((1, 2)),  // COMP4 PB2
    Some((1, 10)), // COMP5 PB10
    Some((1, 15)), // COMP6 PB15
    None,
];

impl Default for Syscfg {
    fn default() -> Self {
        Self { memrm: 0, pmc: 0, exticr: [0; 4], cmpc_read: false,
               vrefbuf: false, vref_csr: 0x2, vref_ccr: 0,
               f1_layout: false, evcr: 0, mapr: 0, mapr2: 0,
               f3_layout: false, cfgr1: 0, rcr: 0, cfgr2: 0, cfgr3: 0,
               cfgr4: 0, comp_csr: [0; 7], comp_out: [false; 7],
               f0_layout: false, comp_f0: [0; 2], comp_f0_out: [false; 2],
               l0_layout: false, comp_l0: [0; 2], comp_l0_out: [false; 2],
               opamp_csr: [0; 4] }
    }
}

impl Syscfg {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // Handled as a named field in Peripherals (EXTI needs EXTICR access)
        let _ = name;
        None
    }

    /// F1 AFIO flip (mod.rs: the map's SVD names an AFIO block).
    /// Publishing the F1 presence here arms the GPIO-side TIM pad
    /// resolver (`system::f1_tim_pad_level`); MAPR writes publish the
    /// remap word alongside the store (atomics only — the IDR read
    /// path runs under the GPIO slot borrow).
    pub fn set_f1_layout(&mut self, v: bool) {
        self.f1_layout = v;
        crate::system::afio_f1_set_present(v);
        if v {
            crate::system::afio_f1_publish(self.mapr);
        }
    }
    pub fn f1_layout(&self) -> bool { self.f1_layout }

    /// F303 SYSCFG_COMP_OPAMP flip (SVD-content detection in mod.rs:
    /// the SYSCFG_COMP_OPAMP peripheral name). F4/F1 seats untouched.
    pub fn set_f3_layout(&mut self, v: bool) { self.f3_layout = v; }
    pub fn f3_layout(&self) -> bool { self.f3_layout }

    /// F0 SYSCFG_COMP flip (mod.rs: the SYSCFG_COMP peripheral name).
    pub fn set_f0_layout(&mut self, v: bool) { self.f0_layout = v; }
    pub fn f0_layout(&self) -> bool { self.f0_layout }

    /// L0 SYSCFG_COMP flip (mod.rs: SYSCFG_COMP carrying COMP1_CSR).
    pub fn set_l0_layout(&mut self, v: bool) { self.l0_layout = v; }
    pub fn l0_layout(&self) -> bool { self.l0_layout }

    /// L0 COMP CSR masks (stm32l052.svd fields).
    fn l0_mask(i: usize) -> u32 {
        if i == 0 {
            // COMP1_CSR: EN0 INNSEL[5:4] WM8 LPTIMIN1@12 POL@15 LOCK@31
            (1 << 0) | (0x3 << 4) | (1 << 8) | (1 << 12) | (1 << 15) | (1 << 31)
        } else {
            // COMP2_CSR: EN0 SPEED@3 INNSEL[6:4] INPSEL[10:8]
            // LPTIMIN1@12 LPTIMIN2@13 POL@15 LOCK@31
            (1 << 0) | (1 << 3) | (0x7 << 4) | (0x7 << 8) | (1 << 12) | (1 << 13)
                | (1 << 15) | (1 << 31)
        }
    }

    /// L0 evaluate (stm32l0xx_ll_comp.h pin tables): COMP1 plus is
    /// fixed PA1; COMP1 minus INNSEL[1:0]: 0=VREFINT (assumption),
    /// 1=PA0, 2=DAC_OUT1, 3=DAC_OUT2. COMP2 plus INPSEL[2:0]:
    /// 0=PA3 1=PB4 2=PA5 3=PB6 4=PB7 5=PA7; COMP2 minus INNSEL[2:0]:
    /// 0=VREFINT, 1=PA2, 2=DAC_OUT1, 3=DAC_OUT2, 4/5/6=VREFINT
    /// fractions (assumption), 7=PB3. VALUE@30 = raw ^ POLARITY@15
    /// when EN. COMP1 WM (window mode) and EXTI delivery are
    /// documented stores (F0 evaluate precedent).
    fn evaluate_l0(&mut self, sys: &System) {
        for i in 0..2 {
            let csr = self.comp_l0[i];
            let v = if csr & 1 == 0 {
                false
            } else {
                let plus = if i == 0 {
                    Some(Self::pin_level(sys, 0, 1)) // PA1 fixed
                } else {
                    match (csr >> 8) & 7 {
                        0 => Some(Self::pin_level(sys, 0, 3)), // PA3
                        1 => Some(Self::pin_level(sys, 1, 4)), // PB4
                        2 => Some(Self::pin_level(sys, 0, 5)), // PA5
                        3 => Some(Self::pin_level(sys, 1, 6)), // PB6
                        4 => Some(Self::pin_level(sys, 1, 7)), // PB7
                        5 => Some(Self::pin_level(sys, 0, 7)), // PA7
                        _ => None,
                    }
                };
                let minus = if i == 0 {
                    match (csr >> 4) & 3 {
                        1 => Some(Self::pin_level(sys, 0, 0)), // PA0
                        2 => crate::peripherals::dac::dac_out1_level(),
                        3 => crate::peripherals::dac::dac_out2_level(),
                        _ => None, // VREFINT: no model source
                    }
                } else {
                    match (csr >> 4) & 7 {
                        1 => Some(Self::pin_level(sys, 0, 2)), // PA2
                        2 => crate::peripherals::dac::dac_out1_level(),
                        3 => crate::peripherals::dac::dac_out2_level(),
                        7 => Some(Self::pin_level(sys, 1, 3)), // PB3
                        _ => None, // VREFINT fractions: assumption
                    }
                };
                let raw = match (plus, minus) {
                    (Some(p), Some(m)) => p > m,
                    _ => false,
                };
                raw ^ ((csr >> 15) & 1 != 0)
            };
            self.comp_l0_out[i] = v;
        }
    }

    /// F0 COMP half masks (CMSIS stm32f072xb.h COMP_CSR positions):
    /// COMP1 has SW1@1 (plus = DAC_OUT1 switch), COMP2 has MODE@2:1
    /// and WNDWEN@7 instead.
    fn f0_mask(i: usize) -> u32 {
        if i == 0 {
            (1 << 0) | (1 << 1) | (0x3 << 2) | (0x7 << 4) | (0x7 << 8)
                | (1 << 11) | (0x3 << 12) | (1 << 15)
        } else {
            (1 << 0) | (0x3 << 1) | (0x7 << 4) | (1 << 7) | (0x7 << 8)
                | (1 << 11) | (0x3 << 12) | (1 << 15)
        }
    }

    /// F0 evaluate: COMP1 plus = SW1 ? DAC_OUT1 : PA1; COMP2 plus =
    /// WNDWEN ? COMP1 output : PA3 (window mode, F3 COMP4 law);
    /// minus INSEL@4: 4 = DAC_OUT1, 5 = DAC_OUT2, 6 = IO pin
    /// (PA0/PA2), 0-3 = VREFINT fractions (no model source, like
    /// the F3 path). POL@11. EXTI delivery is NOT fired: the F0
    /// COMP->EXTI line mapping is not stated in the CMSIS/HAL
    /// headers this model cites (documented store; OUT bits are
    /// the guest-observable contract here).
    fn evaluate_f0(&mut self, sys: &System) {
        for i in 0..2 {
            let csr = self.comp_f0[i];
            let v = if csr & 1 == 0 {
                false
            } else {
                let plus = if i == 0 {
                    if csr & (1 << 1) != 0 {
                        crate::peripherals::dac::dac_out1_level()
                    } else {
                        Some(Self::pin_level(sys, 0, 1)) // PA1
                    }
                } else if csr & (1 << 7) != 0 {
                    Some(if self.comp_f0_out[0] { PIN_HIGH } else { 0 })
                } else {
                    Some(Self::pin_level(sys, 0, 3)) // PA3
                };
                let minus = match (csr >> 4) & 7 {
                    4 => crate::peripherals::dac::dac_out1_level(),
                    5 => crate::peripherals::dac::dac_out2_level(),
                    6 => Some(Self::pin_level(sys, 0, if i == 0 { 0 } else { 2 })),
                    _ => None,
                };
                let raw = match (plus, minus) {
                    (Some(p), Some(m)) => p > m,
                    _ => false,
                };
                raw ^ ((csr >> 11) & 1 != 0)
            };
            self.comp_f0_out[i] = v;
        }
    }
    /// SVD-content detection (mod.rs hook): the map carries VREFBUF
    /// silicon inside the SYSCFG window.
    pub fn set_vrefbuf(&mut self, v: bool) {
        self.vrefbuf = v;
    }

    /// Pad level as a compare level. Raw peek (no read callbacks):
    /// evaluate runs under the SYSCFG borrow, and the ETH pin
    /// mirrors' callbacks borrow SYSCFG PMC — read_port would panic
    /// "already borrowed" (caught by the F3 EXTI pin).
    fn pin_level(sys: &System, port: u8, pin: u8) -> u32 {
        if sys.p.gpio.borrow().pin_level_raw(port, pin) { PIN_HIGH } else { 0 }
    }

    /// Plus-side level for comparator `i`: Some when the model has a
    /// source for the selection, None = documented fixed assumption.
    fn plus_level(&self, sys: &System, i: usize) -> Option<u32> {
        let csr = self.comp_csr[i];
        if i == 0 {
            // COMP1: INP_DAC routes DAC1_OUT1 to the plus input.
            if csr & (1 << 1) != 0 {
                return crate::peripherals::dac::dac_out1_level();
            }
            let (p, n) = PLUS_IO1[0];
            return Some(Self::pin_level(sys, p, n));
        }
        // COMP4/COMP6 window mode: plus = companion output (COMP3/COMP5).
        if (i == 3 || i == 5) && csr & (1 << 9) != 0 {
            return Some(if self.comp_out[i - 1] { PIN_HIGH } else { 0 });
        }
        let sel = ((csr >> 7) & 1) as usize;
        let (p, n) = if sel == 0 { PLUS_IO1[i] } else { PLUS_IO2[i] };
        Some(Self::pin_level(sys, p, n))
    }

    /// Minus-side level for comparator `i` (see module doc).
    fn minus_level(&self, sys: &System, i: usize) -> Option<u32> {
        let csr = self.comp_csr[i];
        // COMP2INMSEL routes DAC1_OUT2 to COMP2's minus input.
        if i == 1 && csr & (1 << 9) != 0 {
            return crate::peripherals::dac::dac_out2_level();
        }
        match (csr >> 4) & 7 {
            4 => crate::peripherals::dac::dac_out1_level(),
            5 => crate::peripherals::dac::dac_out2_level(),
            6 => { let (p, n) = MINUS_IO1[i]; Some(Self::pin_level(sys, p, n)) }
            7 => MINUS_IO2[i].map(|(p, n)| Self::pin_level(sys, p, n)),
            _ => None, // VREFINT fractions: no model source (doc)
        }
    }

    /// Raw (pre-polarity) compare output for comparator `i`.
    fn raw_output(&self, sys: &System, i: usize) -> bool {
        match (self.plus_level(sys, i), self.minus_level(sys, i)) {
            (Some(p), Some(m)) => p > m,
            _ => false, // an assumption-only side reads raw 0 (documented)
        }
    }

    /// Recompute all seven outputs; fire EXTI edges (lines 21..27)
    /// for changes. Runs under the named-field borrow; EXTI is a
    /// slot (try_borrow_mut skips our own field), so safe.
    fn evaluate(&mut self, sys: &System) {
        for i in 0..7 {
            let csr = self.comp_csr[i];
            let v = if csr & 1 == 0 {
                false
            } else {
                self.raw_output(sys, i) ^ ((csr >> 15) & 1 != 0)
            };
            if v != self.comp_out[i] {
                self.comp_out[i] = v;
                fire_exti(sys, (21 + i) as u32, v);
            }
        }
    }

    fn write_comp_csr(&mut self, sys: &System, i: usize, value: u32) {
        if self.comp_csr[i] & (1 << 31) == 0 {
            self.comp_csr[i] = value & comp_mask(i);
        }
        self.evaluate(sys);
    }

    fn write_opamp_csr(&mut self, i: usize, value: u32) {
        if self.opamp_csr[i] & (1 << 31) == 0 {
            self.opamp_csr[i] = value & OPAMP_F3_MASK;
        }
    }

    /// SWJ_CFG debug-port mode (AFIO MAPR[26:24], RM0008 §9.2.4):
    /// 000 full SWJ, 001 full SWJ without NJTRST, 010 JTAG-DP off +
    /// SW-DP on, 100 everything off. 0 on F4 maps (no AFIO).
    pub fn swj_cfg(&self) -> u32 {
        if self.f1_layout { (self.mapr >> 24) & 7 } else { 0 }
    }

    /// MAPR remap field for a peripheral name (bit positions per the
    /// F103 SVD AFIO_MAPR: CAN_REMAP is [14:13], not the bit22 the
    /// F1-repo probe used). TIM1-4 fields are LIVE: MAPR writes publish
    /// the word to `system::afio_f1_publish` and the GPIO IDR resolver
    /// (`system::f1_tim_pad_level`) routes TIM OCx/OCxN pads by them.
    /// SPI1/I2C1/USART1-3/CAN1 fields are stored + readable here but
    /// move no pad — those F1 peripheral models have no pin-level
    /// routing consumer (bytes are harness/poll driven), so only the
    /// RM0008 readback is observable. SPI2/CAN2 have no MAPR field on
    /// F103 (fixed pins) and decline, as do the MAPR2 TIM9-14 fields
    /// (those timers do not exist on F103CB silicon).
    pub fn remap_status(&self, name: &str) -> Option<u32> {
        if !self.f1_layout { return None; }
        let bits = match name {
            "SPI1" => (self.mapr >> 0) & 0x1,
            "I2C1" => (self.mapr >> 1) & 0x1,
            "USART1" => (self.mapr >> 2) & 0x1,
            "USART2" => (self.mapr >> 3) & 0x1,
            "USART3" => (self.mapr >> 4) & 0x3,
            "TIM1" => (self.mapr >> 6) & 0x3,
            "TIM2" => (self.mapr >> 8) & 0x3,
            "TIM3" => (self.mapr >> 10) & 0x3,
            "TIM4" => (self.mapr >> 12) & 0x1,
            "CAN" | "CAN1" => (self.mapr >> 13) & 0x3,
            _ => return None,
        };
        Some(bits)
    }

    /// Port selected for EXTI line (0-15): 0=A, 1=B, ... 10=K
    pub fn line_port(&self, line: u8) -> Option<u8> {
        if line >= 16 { return None; }
        let port = (self.exticr[(line / 4) as usize] >> (4 * (line % 4))) & 0xF;
        // F1 EXTICR port codes stop at E (4); F4 codes run to K (10).
        let max = if self.f1_layout { 4 } else { 10 };
        if port <= max { Some(port as u8) } else { None }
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

impl Peripheral for Syscfg {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        if self.f3_layout {
            return match offset {
                0x00 => self.cfgr1,
                0x04 => self.rcr,
                0x08 => self.exticr[0],
                0x0C => self.exticr[1],
                0x10 => self.exticr[2],
                0x14 => self.exticr[3],
                0x18 => self.cfgr2,
                0x48 => self.cfgr4,
                0x50 => self.cfgr3,
                0x1C..=0x34 => {
                    // COMP1..7_CSR: live-evaluate first (a DAC change
                    // since the last write must show in OUT here).
                    self.evaluate(sys);
                    let i = ((offset - 0x1C) / 4) as usize;
                    self.comp_csr[i] | ((self.comp_out[i] as u32) << 30)
                }
                0x38..=0x44 => {
                    let i = ((offset - 0x38) / 4) as usize;
                    self.opamp_csr[i]
                }
                _ => 0,
            };
        }
        if self.f1_layout {
            return match offset {
                0x00 => self.evcr,
                0x04 => self.mapr,
                0x08 => self.exticr[0],
                0x0C => self.exticr[1],
                0x10 => self.exticr[2],
                0x14 => self.exticr[3],
                0x1C => self.mapr2,
                _ => 0,
            };
        }
        match offset {
            0x00 => self.memrm & 0x03,
            0x04 => self.pmc & 0x80_0000,
            0x08 => self.exticr[0],
            0x0C => self.exticr[1],
            0x10 => self.exticr[2],
            0x14 => self.exticr[3],
            0x20 => {
                let v = if self.cmpc_read { 0x100 } else { 0 };
                self.cmpc_read = true;
                v
            }
            // L0 full-word COMP CSRs (+0x18/+0x1C): live-evaluate,
            // VALUE@30 composed on read.
            0x18 if self.l0_layout => {
                self.evaluate_l0(sys);
                self.comp_l0[0] | ((self.comp_l0_out[0] as u32) << 30)
            }
            0x1C if self.l0_layout => {
                self.evaluate_l0(sys);
                self.comp_l0[1] | ((self.comp_l0_out[1] as u32) << 30)
            }
            // F0 packed COMP_CSR (+0x1C): live-evaluate, then compose
            // halves with OUT bits @14 (COMP1) / @30 (COMP2).
            0x1C if self.f0_layout => {
                self.evaluate_f0(sys);
                self.comp_f0[0]
                    | (self.comp_f0[1] << 16)
                    | ((self.comp_f0_out[0] as u32) << 14)
                    | ((self.comp_f0_out[1] as u32) << 30)
            }
            // VREFBUF CSR (+0x30): ENVR[0] HIZ[1] VRS[2] stored;
            // VRR[3] (reference-ready) composed: the reference is
            // ready when enabled and not in high-impedance — the
            // observable contract firmware polls before scaling.
            0x30 if self.vrefbuf => {
                let ready = (self.vref_csr & 1 != 0) && (self.vref_csr & 2 == 0);
                self.vref_csr | if ready { 1 << 3 } else { 0 }
            }
            0x34 if self.vrefbuf => self.vref_ccr,
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if self.f3_layout {
            match offset {
                0x00 => self.cfgr1 = value & CFGR1_F3_MASK,
                0x04 => self.rcr = value & 0xFF,
                0x08 => self.exticr[0] = value,
                0x0C => self.exticr[1] = value,
                0x10 => self.exticr[2] = value,
                0x14 => self.exticr[3] = value,
                0x18 => self.cfgr2 = value & 0x117,
                0x48 => self.cfgr4 = value & 0x3FFF,
                0x50 => self.cfgr3 = value & 0x3FF,
                0x1C..=0x34 => {
                    let i = ((offset - 0x1C) / 4) as usize;
                    self.write_comp_csr(sys, i, value);
                }
                0x38..=0x44 => {
                    let i = ((offset - 0x38) / 4) as usize;
                    self.write_opamp_csr(i, value);
                }
                _ => {}
            }
            return;
        }
        if self.f1_layout {
            match offset {
                0x00 => self.evcr = value & 0xFF,
                // MAPR RW mask (RM0008 §9.4.4 / F103 SVD): remap fields
                // [20:0] + SWJ_CFG [26:24]; bits [23:21] and [31:27]
                // are reserved and read 0.
                0x04 => {
                    self.mapr = value & 0x071F_FFFF;
                    crate::system::afio_f1_publish(self.mapr);
                }
                0x08 => self.exticr[0] = value,
                0x0C => self.exticr[1] = value,
                0x10 => self.exticr[2] = value,
                0x14 => self.exticr[3] = value,
                // MAPR2 RW mask (F103 SVD): TIM9/10/11/13/14_REMAP
                // [9:5] + FSMC_NADV [10]. (The old 0x07 mask predates
                // the SVD fields — bits 5..10 never stored.)
                0x1C => self.mapr2 = value & 0x07E0,
                _ => {}
            }
            return;
        }
        match offset {
            0x00 => self.memrm = value & 0x03,
            0x04 => self.pmc = value & 0x80_0000,
            0x08 => self.exticr[0] = value,
            0x0C => self.exticr[1] = value,
            0x10 => self.exticr[2] = value,
            0x14 => self.exticr[3] = value,
            0x20 => self.cmpc_read = false,
            // L0 COMP CSRs: LOCK (bit31) freezes writes until reset.
            0x18 if self.l0_layout => {
                if self.comp_l0[0] & (1 << 31) == 0 {
                    self.comp_l0[0] = value & Self::l0_mask(0);
                }
                self.evaluate_l0(sys);
            }
            0x1C if self.l0_layout => {
                if self.comp_l0[1] & (1 << 31) == 0 {
                    self.comp_l0[1] = value & Self::l0_mask(1);
                }
                self.evaluate_l0(sys);
            }
            // F0 packed COMP_CSR: per-half LOCK (bit15 of the half)
            // freezes that half's writes until reset.
            0x1C if self.f0_layout => {
                for i in 0..2 {
                    if self.comp_f0[i] & (1 << 15) == 0 {
                        self.comp_f0[i] = ((value >> (16 * i)) & 0xFFFF) & Self::f0_mask(i);
                    }
                }
                self.evaluate_f0(sys);
            }
            0x30 if self.vrefbuf => self.vref_csr = value & 0x7, // ENVR/HIZ/VRS
            0x34 if self.vrefbuf => self.vref_ccr = value & 0x3F, // TRIM[5:0]
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // AFIO storage (RM0008/F103 SVD seats): EVCR masked 0xFF, MAPR
    // masked to its RW fields [20:0]+[26:24] (SWJ_CFG decodes),
    // MAPR2 masked [10:5], EXTICR roundtrip at the shared
    // F4-coincident offsets; F1 port codes above E decline in
    // line_port.
    #[test]
    fn afio_storage_and_swjc() {
        let sys = crate::system::test_dummy_system();
        let mut s = Syscfg::default();
        s.set_f1_layout(true);
        s.write(&sys, 0x00, 0x1FF);
        assert_eq!(s.read(&sys, 0x00), 0xFF, "EVCR mask 0xFF");
        s.write(&sys, 0x04, (0b010 << 24) | (1 << 13) | (3 << 8) | (3 << 4) | 0b1111);
        assert_eq!(s.swj_cfg(), 0b010, "SWJ_CFG decode [26:24]");
        // CAN_REMAP is [14:13] per the F103 SVD (the F1-repo probe's
        // bit22 was wrong and is pinned dead here: bits [23:21] are
        // reserved and never store).
        assert_eq!(s.remap_status("CAN1"), Some(1), "CAN remap [14:13]");
        assert_eq!(s.remap_status("TIM2"), Some(3), "TIM2 remap bits9:8");
        assert_eq!(s.remap_status("USART3"), Some(3), "USART3 remap [5:4]");
        assert_eq!(s.remap_status("I2C1"), Some(1), "I2C1 remap bit1");
        assert_eq!(s.remap_status("SPI2"), None, "unmapped name declines");
        s.write(&sys, 0x04, 0xFFFF_FFFF);
        assert_eq!(s.read(&sys, 0x04), 0x071F_FFFF, "MAPR RM0008 RW mask [20:0]+[26:24]");
        s.write(&sys, 0x1C, 0xFFFF);
        assert_eq!(s.read(&sys, 0x1C), 0x07E0, "MAPR2 mask [10:5] per F103 SVD");
        s.write(&sys, 0x08, 0x3210);
        assert_eq!(s.line_port(0), Some(0), "EXTI0 <- PA");
        assert_eq!(s.line_port(3), Some(3), "EXTI3 <- PD");
        s.write(&sys, 0x0C, 0x0005);
        assert_eq!(s.line_port(4), None, "F1 port code 5 declines");
        // F4 layout untouched: PMC seat masks as before, swj_cfg = 0.
        let mut f4 = Syscfg::default();
        f4.write(&sys, 0x04, 0xFFFF_FFFF);
        assert_eq!(f4.read(&sys, 0x04), 0x80_0000, "F4 PMC mask unchanged");
        assert_eq!(f4.swj_cfg(), 0, "F4 swj_cfg = 0");
        assert_eq!(f4.remap_status("CAN1"), None, "F4 remap declines");
    }

    fn en_dac(sys: &System, ch: u8, level: u32) {
        // Real DAC write path: CR EN + DHR12R -> DOR + atomic publish.
        use crate::peripherals::dac::Dac;
        let mut d = Dac::default();
        d.write(sys, 0x00, if ch == 1 { 1 } else { 1 << 16 });
        d.write(sys, if ch == 1 { 0x08 } else { 0x14 }, level);
    }

    #[test]
    fn f3_csr_reset_store_and_lock() {
        let sys = crate::system::test_dummy_system();
        let mut s = Syscfg::default();
        s.set_f3_layout(true);
        // Reset seats: COMP/OPAMP CSRs read 0; CFGR1 reads 0.
        assert_eq!(s.read(&sys, 0x00), 0, "SYSCFG_CFGR1 reset");
        assert_eq!(s.read(&sys, 0x1C), 0, "COMP1_CSR reset");
        assert_eq!(s.read(&sys, 0x34), 0, "COMP7_CSR reset");
        assert_eq!(s.read(&sys, 0x38), 0, "OPAMP1_CSR reset");
        // COMP2_CSR round-trip (INMSEL stored; OUT composed 0 while
        // disabled — raw compare is EN-gated).
        let v2 = 1 | (3 << 4) | (1 << 7) | (1 << 9) | (2 << 16);
        s.write(&sys, 0x20, v2);
        assert_eq!(s.read(&sys, 0x20) & !((1 << 30) | (1 << 31)), v2,
            "COMP2_CSR stores RW fields (0x20 is COMP2 on F3, not the F4 phantom)");
        // COMP1_INP_DAC + OPAMP1 store.
        s.write(&sys, 0x1C, 1 | (1 << 1));
        assert_eq!(s.read(&sys, 0x1C) & 0x3, 0x3, "COMP1 EN|INP_DAC stored");
        s.write(&sys, 0x38, 1 | (3 << 2) | (2 << 5) | (5 << 14));
        assert_eq!(s.read(&sys, 0x38) & OPAMP_F3_MASK, 1 | (3 << 2) | (2 << 5) | (5 << 14),
            "OPAMP1_CSR stores");
        // LOCK freezes OPAMP1 and COMP1 writes until reset.
        s.write(&sys, 0x38, 1 | (3 << 2) | (2 << 5) | (5 << 14) | (1 << 31));
        s.write(&sys, 0x38, 0);
        assert_ne!(s.read(&sys, 0x38) & 1, 0, "locked OPAMP1 ignores writes");
        s.write(&sys, 0x1C, 1 | (1 << 1) | (1 << 31));
        s.write(&sys, 0x1C, 0);
        assert_ne!(s.read(&sys, 0x1C) & 1, 0, "locked COMP1 ignores writes");
    }

    #[test]
    fn f3_comp1_dac_vs_pin_compare_is_real() {
        let sys = crate::system::test_dummy_system();
        let mut s = Syscfg::default();
        s.set_f3_layout(true);
        // COMP1: plus = DAC1_OUT1 (INP_DAC), minus = IO1 PA0 (INSEL=6,
        // driven low by default): OUT = (DAC > 0).
        en_dac(&sys, 1, 0x800);
        let csr = 1 | (1 << 1) | (6 << 4);
        s.write(&sys, 0x1C, csr);
        assert_eq!(s.read(&sys, 0x1C) >> 30, 1, "DAC 0x800 > PA0 low: OUT=1");
        en_dac(&sys, 1, 0);
        assert_eq!(s.read(&sys, 0x1C) >> 30, 0, "DAC 0 > PA0 low: OUT=0 (equal)");
        // Raise PA0 (minus) above a mid DAC: raw flips off.
        en_dac(&sys, 1, 0x800);
        sys.p.gpio.borrow_mut().set_input_pin(0, 0, true);
        assert_eq!(s.read(&sys, 0x1C) >> 30, 0, "PA0 high (4095) > DAC 0x800: OUT=0");
        // Polarity inverts the real compare; EN clear forces 0.
        s.write(&sys, 0x1C, csr | (1 << 15));
        assert_eq!(s.read(&sys, 0x1C) >> 30, 1, "inverted raw 0: OUT=1");
        s.write(&sys, 0x1C, csr & !1 | (1 << 15));
        assert_eq!(s.read(&sys, 0x1C) >> 30, 0, "COMP1 disabled: OUT=0");
    }

    #[test]
    fn f3_comp1_edges_exti21_and_pends_irq64() {
        // Real F303 system: from_svd must flip SYSCFG_COMP_OPAMP +
        // EXTI f3_layout (group IRQ 64 for lines 21-23).
        let sys = crate::system::WasmSystem::new_svd(
            include_str!("../../../site/vendor/stm32f303.svd"));
        assert!(sys.p.syscfg.borrow().f3_layout(), "F3 SYSCFG flip engaged");
        // Arm EXTI line 21 rising + mask via the EXTI slot (canonical
        // seats: IMR1@0x00, RTSR1@0x08, PR1@0x14).
        for slot in &sys.p.peripherals {
            if slot.start == 0x4001_0400 {
                let mut b = slot.peripheral.borrow_mut();
                let e = b.as_any_mut().downcast_mut::<crate::peripherals::exti::Exti>().unwrap();
                assert!(e.f3_layout(), "F3 EXTI flip engaged");
                e.write(&sys, 0x00, 1 << 21);
                e.write(&sys, 0x08, 1 << 21);
                break;
            }
        }
        // DAC at mid-scale on COMP1 plus (INP_DAC), PA0 low (minus):
        // OUT 0->1 on the CSR write edges EXTI line 21.
        en_dac(&sys, 1, 0x800);
        sys.p.syscfg.borrow_mut().write(&sys, 0x1C, 1 | (1 << 1) | (6 << 4));
        let pr = {
            let mut found = -1i64;
            for slot in &sys.p.peripherals {
                if slot.start == 0x4001_0400 {
                    let mut b = slot.peripheral.borrow_mut();
                    let e = b.as_any_mut().downcast_mut::<crate::peripherals::exti::Exti>().unwrap();
                    found = e.read(&sys, 0x14) as i64;
                    break;
                }
            }
            found
        };
        assert!(pr >= 0 && (pr as u32) & (1 << 21) != 0, "EXTI PR1 line21 latched");
        assert!(sys.p.nvic.borrow().irq_pending(64), "COMP123 IRQ64 pended");
        assert!(!sys.p.nvic.borrow().irq_pending(22), "WB COMP IRQ22 not pended on F3");
    }

    #[test]
    fn f4_syscfg_seats_unchanged() {
        // The F4 path must behave exactly as before the F3 flip:
        // MEMRM@0x00 (2 bits), PMC@0x04, EXTICR, and the 0x20 phantom.
        let sys = crate::system::test_dummy_system();
        let mut s = Syscfg::default();
        assert!(!s.f3_layout(), "default layout is F4");
        s.write(&sys, 0x00, 0xFFFF_FFFF);
        assert_eq!(s.read(&sys, 0x00), 3, "MEMRM 2-bit mask kept on F4");
        s.write(&sys, 0x04, 0xFFFF_FFFF);
        assert_eq!(s.read(&sys, 0x04), 0x80_0000, "PMC mask kept on F4");
        assert_eq!(s.read(&sys, 0x20), 0, "F4 0x20 phantom first read 0");
        assert_eq!(s.read(&sys, 0x20), 0x100, "F4 0x20 phantom second read 0x100");
    }
    // VREFBUF inside the SYSCFG window: absent on F4 maps (hole
    // reads 0, writes ignored), present when the SVD hook flips it.
    #[test]
    fn vrefbuf_gated_by_detection() {
        let sys = crate::system::test_dummy_system();
        let mut s = Syscfg::default();
        assert_eq!(s.read(&sys, 0x30), 0, "F4: +0x30 hole reads 0");
        s.write(&sys, 0x34, 0x3F);
        assert_eq!(s.read(&sys, 0x34), 0, "F4: CCR write ignored");
        s.set_vrefbuf(true);
        assert_eq!(s.read(&sys, 0x30), 0x2, "L4 CSR reset = HIZ");
        s.write(&sys, 0x30, 1); // ENVR on, HIZ off
        assert_eq!(s.read(&sys, 0x30), 0x9, "ENVR + VRR ready composed");
        s.write(&sys, 0x30, 0xFFFF_FFFF);
        assert_eq!(s.read(&sys, 0x30), 0x7, "stored bits masked; HIZ set -> not ready");
        s.write(&sys, 0x34, 0xABCD_EF39);
        assert_eq!(s.read(&sys, 0x34), 0x39, "TRIM[5:0] store");
    }

}
