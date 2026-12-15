use crate::system::System;
use super::Peripheral;

pub struct Exti {
    imr: u32, emr: u32, rtsr: u32, ftsr: u32, swier: u32, pr: u32,
    last_state: u32,
    snapshot_init: bool,
    /// WB55 EXTI reseating (stm32wb55xx.svd EXTI @0x58000800): the
    /// trigger/pending group splits into *1 (lines 0-21+31) at
    /// 0x00-0x0C and *2 (lines 33, 40-41) at 0x20-0x2C, and the masks
    /// move to C1IMR1/C1EMR1 @0x80/0x84 + C1IMR2/C1EMR2 @0x90/0x94.
    /// Canonical fields keep lines 0-21 (the model's scan range);
    /// *2 registers and the CPU2 (C2*) masks are WB-only storage.
    /// Off = F4 IMR/EMR/RTSR/FTSR/SWIER/PR map, byte-identical.
    wb_layout: bool,
    /// F303 EXTI (stm32f303.svd @0x40010400): canonical F4 seats
    /// (IMR1/PR1 @0x00/0x14) plus the *2 group (IMR2/PR2 @0x18/0x2C,
    /// internal lines 32-35) — the *2 registers already decode on
    /// the canonical path. The flip only reroutes group-IRQ
    /// delivery for COMP output lines 21-27 to COMP123=64 /
    /// COMP456=65 / COMP7=66 (SVD-content detection in mod.rs:
    /// IMR2 present + SYSCFG_COMP_OPAMP present).
    f3_layout: bool,
    rtsr2: u32, ftsr2: u32, swier2: u32, pr2: u32,
    imr2: u32, emr2: u32,
    /// C2IMR1/C2EMR1/C2IMR2/C2EMR2 @0xC0/0xC4/0xD0/0xD4: CPU2 wakeup
    /// masks — stored verbatim for readback (single-core model: no
    /// effect, like silicon's second core absent).
    c2imr1: u32, c2emr1: u32, c2imr2: u32, c2emr2: u32,
    /// STM32G474 EXTI (stm32g474.svd @0x40010400; SVD-content
    /// detection in mod.rs: IMR2 present + a COMP block carrying
    /// COMP_C7CSR, so F303's IMR2 does not flip). Seats are the
    /// canonical F4 ones for bank 1 (IMR1/PR1 @0x00/0x14 carry
    /// lines 0-31 — the G4 canonical write mask widens from
    /// 0x7FFFFF to full word so lines 29-31 (COMP3/4/5) store) and
    /// IMR2/PR2 @0x20/0x2C-class seats for bank 2 (lines 32-43 at
    /// bits 0-11; COMP6/7 = lines 32/33 = bits 0/1). The flip
    /// routes COMP group IRQs: lines 21,22,29 -> COMP1_2_3=64,
    /// lines 30,31,32 -> COMP4_5_6=65, line 33 -> COMP7=66
    /// (RM0440 Table 87 + G474 SVD interrupt values), and *2-group
    /// edges enter via `fire_line` (last_state2 tracks them).
    g4_layout: bool,
    last_state2: u32,
    /// STM32H743 reseating (stm32h743.svd EXTI @0x58000000; set from
    /// SVD content by `from_svd` — CPUIMR1 present). Seats:
    /// RTSR1/FTSR1/SWIER1@0x00-0x08, D3PMR1/D3PCR1L/H@0x0C-0x14,
    /// RTSR2/FTSR2/SWIER2@0x20-0x28, D3PMR2/D3PCR2L/H@0x2C-0x34,
    /// RTSR3/FTSR3/SWIER3@0x40-0x48, CPUIMR1/CPUEMR1/CPUPR1@0x80-0x88,
    /// CPUIMR2/CPUEMR2/CPUPR2@0x90-0x98, CPUIMR3/CPUEMR3/CPUPR3
    /// @0xA0-0xA8. The *1/*2 trigger+mask seats coincide with the WB
    /// reseat; the differences are PR at CPUPR1@0x88 (WB: PR1@0x0C,
    /// which is D3PMR1 here) and the *3 group. Canonical fields serve
    /// lines 0-21 (*1), imr2/pr2 serve *2, imr3/pr3 serve *3; D3*
    /// deep-sleep PMR/PCR seats store verbatim in `h7_store`. PR
    /// writes stay w1c at the CPUPR seats. Off = F4/WB maps.
    h7_layout: bool,
    rtsr3: u32, ftsr3: u32, pr3: u32,
    imr3: u32, emr3: u32,
    h7_store: std::collections::HashMap<u32, u32>,
    /// STM32G071 reseating (stm32g071.svd EXTI @0x40021800; SVD-content
    /// detection in mod.rs: bare RPR1+IMR1 registers with the grouped
    /// EXTI0_1 interrupt — L5 shares the register seats but routes
    /// per-line IRQs, U5/H5/N6 spell the registers EXTI_-prefixed).
    /// Seats: RTSR1/FTSR1/SWIER1@0x00-0x08, RPR1/FPR1@0x0C/0x10
    /// (split rising/falling pendings, w1c), EXTICR1-4@0x60-0x6C
    /// (3-bit port fields, 4 lines/reg), IMR1/EMR1@0x80/0x84,
    /// IMR2/EMR2@0x90/0x94. IRQ delivery is grouped: lines 0-1 -> 5,
    /// 2-3 -> 6, 4-15 -> 7 (SVD interrupt values); lines >=16 are
    /// wakeup-only. Canonical fields serve group 1 (rtsr/ftsr/imr/emr
    /// + combined pr); rpr1/fpr1 track the split pendings (union ==
    /// pr on G0 edges; SWIER1 sets both). Off = F4/WB/H7/G4 maps.
    g0_layout: bool,
    rpr1: u32, fpr1: u32,
    exticr_g0: [u32; 4],
    /// ARMv8-M (U5/H5/L5/N6) split-register reseating: same seat
    /// law as G0 for bank 1 (RTSR1/FTSR1/SWIER1@0x00-0x08, split
    /// RPR1/FPR1@0x0C/0x10 w1c, EXTICR1-4@0x60-0x6C in-block,
    /// IMR1/EMR1@0x80/0x84) plus bank2 (lines 32-57: trigger group
    /// @0x20-0x30, IMR2/EMR2@0x90/0x94; H5/L5/N6 silicon, absent on
    /// U5) and bank3 (lines 64-77: group@0x40-0x50, IMR3/EMR3
    /// @0xA0/0xA4; N6 silicon only). Differences vs G0: per-line
    /// NVIC vectors EXTI0..15 at `v8m_irq0`..+15 (11 on U5/H5/L5,
    /// 20 on N6, from the SVD census in mod.rs) instead of the
    /// grouped 5/6/7; EXTICR port codes are full bytes (N6 codes
    /// run past 7: PN=8, PO=9..), not G0's 3-bit fields;
    /// SECCFGRn/PRIVCFGRn/LOCKR seats store verbatim in
    /// `v8m_store` (L5 spells PRIVCFGR2@0x34/SECCFGR2@0x38 swapped
    /// vs H5/N6 @0x34/0x38 — offset-keyed storage is correct under
    /// both spellings; NS-write event judgement lives in
    /// gtzc.rs `gtzc_judge_aware` at the same per-geom offsets).
    /// SVD-content detection in mod.rs: IMR1-like register at
    /// offset 0x80 + RPR1-like + SECCFGR1-like (bare or
    /// EXTI_-prefixed; excludes G071 grouped, canonical IMR1@0x00
    /// maps, WB C1IMR1 and H7 CPUIMR1). The SEC_* alias blocks
    /// (SEC_EXTI/EXTI_S, derivedFrom EXTI) claim no slot —
    /// sec_window mirror retries them at -0x10000000 onto this
    /// instance, so no alias handling is needed here.
    v8m_layout: bool,
    v8m_irq0: i32,
    v8m_bank2: bool,
    v8m_bank3: bool,
    rpr2: u32, fpr2: u32,
    rpr3: u32, fpr3: u32,
    last_state3: u32,
    v8m_store: std::collections::HashMap<u32, u32>,
}

impl Default for Exti {
    fn default() -> Self {
        Self {
            imr: 0, emr: 0, rtsr: 0, ftsr: 0, swier: 0, pr: 0,
            last_state: 0,
            snapshot_init: false,
            wb_layout: false,
            f3_layout: false,
            g4_layout: false,
            last_state2: 0,
            rtsr2: 0, ftsr2: 0, swier2: 0, pr2: 0,
            imr2: 0, emr2: 0,
            c2imr1: 0, c2emr1: 0, c2imr2: 0, c2emr2: 0,
            h7_layout: false,
            rtsr3: 0, ftsr3: 0, pr3: 0,
            imr3: 0, emr3: 0,
            h7_store: std::collections::HashMap::new(),
            g0_layout: false,
            rpr1: 0, fpr1: 0,
            exticr_g0: [0; 4],
            v8m_layout: false,
            v8m_irq0: 11,
            v8m_bank2: false,
            v8m_bank3: false,
            rpr2: 0, fpr2: 0,
            rpr3: 0, fpr3: 0,
            last_state3: 0,
            v8m_store: std::collections::HashMap::new(),
        }
    }
}

impl Exti {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "EXTI" { Some(Box::new(Self::default())) } else { None }
    }

    /// WB55 reseating flip (SVD-content detection in `from_svd`:
    /// C1IMR1 present). See the field doc for the seat table.
    pub fn set_wb_layout(&mut self, v: bool) { self.wb_layout = v; }
    pub fn wb_layout(&self) -> bool { self.wb_layout }

    /// F303 COMP group-IRQ flip (SVD-content detection: EXTI IMR2 +
    /// SYSCFG_COMP_OPAMP present). See the field doc.
    pub fn set_f3_layout(&mut self, v: bool) { self.f3_layout = v; }
    pub fn f3_layout(&self) -> bool { self.f3_layout }

    /// G474 COMP group-IRQ flip (SVD-content detection: EXTI IMR2 +
    /// COMP block with COMP_C7CSR present). See the field doc.
    pub fn set_g4_layout(&mut self, v: bool) { self.g4_layout = v; }
    pub fn g4_layout(&self) -> bool { self.g4_layout }

    /// STM32H743 reseating flip (SVD-content detection in `from_svd`:
    /// CPUIMR1 present). See the field doc for the seat table.
    pub fn set_h7_layout(&mut self, v: bool) { self.h7_layout = v; }
    pub fn h7_layout(&self) -> bool { self.h7_layout }

    /// STM32G071 reseating flip (SVD-content detection in `from_svd`:
    /// bare RPR1 + IMR1 + grouped EXTI0_1 interrupt). See field doc.
    pub fn set_g0_layout(&mut self, v: bool) { self.g0_layout = v; }
    pub fn g0_layout(&self) -> bool { self.g0_layout }

    /// ARMv8-M split-register flip (SVD-content detection in
    /// `from_svd`: IMR1-like@0x80 + RPR1-like + SECCFGR1-like).
    /// `irq0` is the SVD EXTI0 vector (11 U5/H5/L5, 20 N6);
    /// `bank2`/`bank3` are SVD silicon presence (IMR2/IMR3 seats).
    pub fn set_v8m_layout(&mut self, v: bool, irq0: i32, bank2: bool, bank3: bool) {
        self.v8m_layout = v;
        self.v8m_irq0 = irq0;
        self.v8m_bank2 = bank2;
        self.v8m_bank3 = bank3;
    }
    pub fn v8m_layout(&self) -> bool { self.v8m_layout }

    fn v8m_store_get(&self, off: u32) -> u32 { self.v8m_store.get(&off).copied().unwrap_or(0) }

    fn h7_store_get(&self, off: u32) -> u32 { self.h7_store.get(&off).copied().unwrap_or(0) }

    /// Current logical level of an EXTI line: the GPIO pin value of the port
    /// selected by SYSCFG EXTICR (defaults to port A per reset value).
    fn line_level(&mut self, sys: &System, line: u8) -> bool {
        // G071: EXTICR1-4 live in the EXTI block (SYSCFG has none) —
        // 3-bit port fields, 4 lines per register, line L at
        // EXTICR[L/4] bits [8*(L%4) +2 : 8*(L%4)] (CMSIS G071
        // EXTI_EXTICR1_EXTI0_Msk 0x7 << (8*i)).
        if (self.g0_layout || self.v8m_layout) && line < 16 {
            // G0: 3-bit port fields. v8m: full-byte port codes
            // (U5/H5/L5 PA-PH = 0-7; N6 continues PN=8, PO=9...).
            let mask: u32 = if self.v8m_layout { 0xFF } else { 0x7 };
            let port = ((self.exticr_g0[(line / 4) as usize] >> (8 * (line % 4))) & mask) as u8;
            let mut gpio = sys.p.gpio.borrow_mut();
            return (gpio.read_port(sys, port) >> line) & 1 != 0;
        }
        let port = sys.p.syscfg.borrow().line_port(line)
            .unwrap_or_else(|| (line as u8) % 11);
        let mut gpio = sys.p.gpio.borrow_mut();
        (gpio.read_port(sys, port) >> line) & 1 != 0
    }

    fn scan_lines(&mut self, sys: &System) {
        let mut pr_new = 0u32;
        let mut pr_rise = 0u32;
        let mut pr_fall = 0u32;
        for line in 0..16 {
            let bit = 1 << line;
            let level = self.line_level(sys, line as u8);
            let was = (self.last_state >> line) & 1 != 0;
            if level != was {
                if level && self.rtsr & bit != 0 { pr_new |= bit; pr_rise |= bit; }
                if !level && self.ftsr & bit != 0 { pr_new |= bit; pr_fall |= bit; }
            }
            if level { self.last_state |= bit; } else { self.last_state &= !bit; }
        }
        if pr_new != 0 {
            self.pr |= pr_new;
            if self.g0_layout || self.v8m_layout {
                self.rpr1 |= pr_rise;
                self.fpr1 |= pr_fall;
            }
            self.fire_interrupts(sys);
        }
    }

    fn fire_interrupts(&mut self, sys: &System) {
        if self.v8m_layout {
            // Per-line vectors EXTI0..15 at v8m_irq0..+15 (SVD
            // census: 11 on U5/H5/L5, 20 on N6). Lines >=16
            // (bank1 bits 16-31 and bank2/3) are wakeup/event
            // only — no NVIC vectors exist for them.
            let active = self.pr & self.imr;
            for i in 0..16 {
                if active & (1 << i) != 0 {
                    sys.p.nvic.borrow_mut().set_intr_pending(self.v8m_irq0 + i as i32);
                }
            }
            return;
        }
        if self.g0_layout {
            // STM32G071 grouped vectors (stm32g071.svd): EXTI0_1=5,
            // EXTI2_3=6, EXTI4_15=7; pending condition is
            // (RPR1|FPR1) & IMR1. Lines >=16 have no NVIC vector
            // (wakeup/combined-COMP only) — the WB IRQ22 arm and the
            // canonical 6-10/23/40 arms must not fire here.
            let active = (self.rpr1 | self.fpr1) & self.imr;
            if active & 0x3 != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(5);
            }
            if active & 0xC != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(6);
            }
            if active & 0xFFF0 != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(7);
            }
            return;
        }
        let active = self.pr & self.imr;
        if active == 0 { return; }
        // Lines 0-4: IRQs 6,7,8,9,10
        for i in 0..=4 {
            if active & (1 << i) != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(6 + i as i32);
            }
        }
        // Lines 5-9: IRQ 23 (EXTI9_5)
        if active & 0x3E0 != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(23);
        }
        // Lines 10-15: IRQ 40 (EXTI15_10)
        if active & 0xFC00 != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(40);
        }
        // Lines 20/21: COMP1/COMP2 outputs (STM32WB55: HAL
        // COMP_EXTI_LINE_COMP1 = LL_EXTI_LINE_20, COMP2 = LINE_21;
        // both route to the shared COMP interrupt, WB SVD value 22).
        // Canonical imr/pr/rtsr/ftsr carry lines 0-21 in BOTH layouts
        // (WB reseat: C1IMR1/RTSR1/PR1 seat the same fields), so this
        // arm is layout-agnostic.
        // F303 (f3_layout): COMP outputs are lines 21-27 with group
        // IRQs COMP123=64 (21-23) / COMP456=65 (24-26) / COMP7=66 (27)
        // — line 21 means COMP1 there, not COMP2, so the WB arm must
        // not fire. On non-F3 maps lines 21-27 never latch (no COMP
        // source), so the F3 arms are inert without the flip.
        if self.f3_layout {
            if active & 0x00E0_0000 != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(64);
            }
            if active & 0x0700_0000 != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(65);
            }
            if active & (1 << 27) != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(66);
            }
        } else if self.g4_layout {
            // STM32G474 (RM0440 Table 87): COMP1/2/3 = lines 21/22/29
            // -> COMP1_2_3=64; COMP4/5 = lines 30/31 -> COMP4_5_6=65;
            // COMP6 = line 32 and COMP7 = line 33 live in the *2 group
            // (pr2/imr2 bits 0/1) -> 65 / 66. Line 21 here is COMP1,
            // not WB's COMP2 — the WB arm below must not fire.
            if active & ((1 << 21) | (1 << 22) | (1 << 29)) != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(64);
            }
            if active & ((1 << 30) | (1 << 31)) != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(65);
            }
            let active2 = self.pr2 & self.imr2;
            if active2 & 1 != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(65);
            }
            if active2 & (1 << 1) != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(66);
            }
        } else if self.h7_layout {
            // STM32H743: EXTI lines 20/21 are COMP1/COMP2 wakeup lines
            // (RM0433 EXTI connections table) with NO NVIC vector in
            // the H743 SVD (no EXTI20_21 interrupt; the COMP CPU
            // interrupt is the direct comp_it -> IRQ137, pended by
            // the COMP1 model itself). The WB IRQ22 arm must not
            // fire here — PR bits still latch via fire_line.
        } else if active & ((1 << 20) | (1 << 21)) != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(22);
        }
    }

    /// Edge-fire hook for non-GPIO EXTI sources: a sibling peripheral
    /// reports a new output level on `line`; the pending bit latches
    /// when the configured trigger edge (RTSR/FTSR) matches, exactly
    /// like a GPIO edge in `scan_lines`. IRQ delivery follows IMR via
    /// `fire_interrupts`. Called from COMP output-change points
    /// (COMP slot borrowed; EXTI is a different slot, so safe).
    pub fn fire_line(&mut self, sys: &System, line: u32, level: bool) {
        if line >= 32 {
            // *2-group lines (G4 COMP6/7 = lines 32/33 at bits 0/1 of
            // rtsr2/ftsr2/pr2/imr2): same edge discipline on last_state2.
            if self.g4_layout && line < 64 {
                let bit = 1u32 << (line - 32);
                let was = self.last_state2 & bit != 0;
                if level && !was && self.rtsr2 & bit != 0 { self.pr2 |= bit; }
                if !level && was && self.ftsr2 & bit != 0 { self.pr2 |= bit; }
                if level { self.last_state2 |= bit; } else { self.last_state2 &= !bit; }
                if self.pr2 & bit != 0 {
                    self.fire_interrupts(sys);
                }
            }
            // v8m bank2 (lines 32-63 at bits line-32 of the *2
            // fields; H5/L5/N6 silicon) and bank3 (lines 64-95 at
            // bits line-64 of the *3 fields; N6 only): split
            // RPR/FPR pendings, wakeup/event only (no NVIC).
            if self.v8m_layout && self.v8m_bank2 && line < 64 {
                let bit = 1u32 << (line - 32);
                let was = self.last_state2 & bit != 0;
                if level && !was && self.rtsr2 & bit != 0 {
                    self.pr2 |= bit;
                    self.rpr2 |= bit;
                }
                if !level && was && self.ftsr2 & bit != 0 {
                    self.pr2 |= bit;
                    self.fpr2 |= bit;
                }
                if level { self.last_state2 |= bit; } else { self.last_state2 &= !bit; }
            }
            if self.v8m_layout && self.v8m_bank3 && line >= 64 && line < 96 {
                let bit = 1u32 << (line - 64);
                let was = self.last_state3 & bit != 0;
                if level && !was && self.rtsr3 & bit != 0 {
                    self.pr3 |= bit;
                    self.rpr3 |= bit;
                }
                if !level && was && self.ftsr3 & bit != 0 {
                    self.pr3 |= bit;
                    self.fpr3 |= bit;
                }
                if level { self.last_state3 |= bit; } else { self.last_state3 &= !bit; }
            }
            return;
        }
        let bit = 1u32 << line;
        let was = self.last_state & bit != 0;
        if level && !was && self.rtsr & bit != 0 {
            self.pr |= bit;
            if self.g0_layout || self.v8m_layout { self.rpr1 |= bit; }
        }
        if !level && was && self.ftsr & bit != 0 {
            self.pr |= bit;
            if self.g0_layout || self.v8m_layout { self.fpr1 |= bit; }
        }
        if level { self.last_state |= bit; } else { self.last_state &= !bit; }
        if self.pr & bit != 0 {
            self.fire_interrupts(sys);
        }
    }
}

impl Peripheral for Exti {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        if self.h7_layout {
            // H7 seats (stm32h743.svd EXTI): RTSR1/FTSR1@0x00/0x04,
            // SWIER1@0x08 (WO), *2 group@0x20-0x28, *3 group@0x40-0x48,
            // CPUIMR1/CPUEMR1/CPUPR1@0x80-0x88, *2 masks@0x90-0x98,
            // *3 masks@0xA0-0xA8; D3PMR/D3PCR seats verbatim.
            return match offset {
                0x00 => self.rtsr,
                0x04 => self.ftsr,
                0x08 => 0,
                0x20 => self.rtsr2,
                0x24 => self.ftsr2,
                0x28 => 0,
                0x40 => self.rtsr3,
                0x44 => self.ftsr3,
                0x48 => 0,
                0x80 => self.imr,
                0x84 => self.emr,
                0x88 => self.pr,
                0x90 => self.imr2,
                0x94 => self.emr2,
                0x98 => self.pr2,
                0xA0 => self.imr3,
                0xA4 => self.emr3,
                0xA8 => self.pr3,
                _ => self.h7_store_get(offset),
            };
        }
        if self.g0_layout {
            // G071 seats (stm32g071.svd EXTI): RTSR1/FTSR1/SWIER1
            // @0x00-0x08, split RPR1/FPR1@0x0C/0x10, EXTICR1-4
            // @0x60-0x6C (EXTI-owned, unlike F4's SYSCFG seats),
            // IMR1/EMR1@0x80/0x84, IMR2/EMR2@0x90/0x94. SWIER1 reads 0
            // (write-only). HWCFGR/VERR/IPIDR/SIDR @0x3D8+ read 0.
            return match offset {
                0x00 => self.rtsr,
                0x04 => self.ftsr,
                0x08 => 0,
                0x0C => self.rpr1,
                0x10 => self.fpr1,
                0x60 => self.exticr_g0[0],
                0x64 => self.exticr_g0[1],
                0x68 => self.exticr_g0[2],
                0x6C => self.exticr_g0[3],
                0x80 => self.imr,
                0x84 => self.emr,
                0x90 => self.imr2,
                0x94 => self.emr2,
                _ => 0,
            };
        }
        if self.v8m_layout {
            // v8m seats (U5/H5/L5/N6 SVD census): bank1 trigger
            // group @0x00-0x10, SECCFGR/PRIVCFGR bank1 @0x14/0x18
            // (verbatim store), bank2 group @0x20-0x30 + SEC/PRIV2
            // @0x34/0x38 (H5/L5/N6; L5 swaps the two names — the
            // store is offset-keyed), bank3 group @0x40-0x50 +
            // SEC/PRIV3 @0x54/0x58 (N6), EXTICR1-4@0x60-0x6C,
            // LOCKR@0x70 (store), IMR1/EMR1@0x80/0x84, IMR2/EMR2
            // @0x90/0x94, IMR3/EMR3@0xA0/0xA4. SWIER reads 0.
            // Absent-bank seats (U5 bank2/3, non-N6 bank3) read 0.
            return match offset {
                0x00 => self.rtsr,
                0x04 => self.ftsr,
                0x08 => 0,
                0x0C => self.rpr1,
                0x10 => self.fpr1,
                0x14 | 0x18 => self.v8m_store_get(offset),
                0x20 if self.v8m_bank2 => self.rtsr2,
                0x24 if self.v8m_bank2 => self.ftsr2,
                0x28 if self.v8m_bank2 => 0,
                0x2C if self.v8m_bank2 => self.rpr2,
                0x30 if self.v8m_bank2 => self.fpr2,
                0x34 | 0x38 if self.v8m_bank2 => self.v8m_store_get(offset),
                0x40 if self.v8m_bank3 => self.rtsr3,
                0x44 if self.v8m_bank3 => self.ftsr3,
                0x48 if self.v8m_bank3 => 0,
                0x4C if self.v8m_bank3 => self.rpr3,
                0x50 if self.v8m_bank3 => self.fpr3,
                0x54 | 0x58 if self.v8m_bank3 => self.v8m_store_get(offset),
                0x60 => self.exticr_g0[0],
                0x64 => self.exticr_g0[1],
                0x68 => self.exticr_g0[2],
                0x6C => self.exticr_g0[3],
                0x70 => self.v8m_store_get(offset),
                0x80 => self.imr,
                0x84 => self.emr,
                0x90 if self.v8m_bank2 => self.imr2,
                0x94 if self.v8m_bank2 => self.emr2,
                0xA0 if self.v8m_bank3 => self.imr3,
                0xA4 if self.v8m_bank3 => self.emr3,
                _ => 0,
            };
        }
        if self.wb_layout {
            // WB55 seats (stm32wb55xx.svd EXTI): RTSR1/FTSR1/SWIER1/PR1
            // @0x00-0x0C serve canonical rtsr/ftsr/0/pr; the *2 group
            // @0x20-0x2C and C1IMR2/C1EMR2 @0x90/0x94 are WB-only
            // storage; C1IMR1/C1EMR1 @0x80/0x84 serve imr/emr.
            return match offset {
                0x00 => self.rtsr,
                0x04 => self.ftsr,
                0x08 => 0, // SWIER1 write-only (canonical reads 0 too)
                0x0C => self.pr,
                0x20 => self.rtsr2,
                0x24 => self.ftsr2,
                0x28 => 0,
                0x2C => self.pr2,
                0x80 => self.imr,
                0x84 => self.emr,
                0x90 => self.imr2,
                0x94 => self.emr2,
                0xC0 => self.c2imr1,
                0xC4 => self.c2emr1,
                0xD0 => self.c2imr2,
                0xD4 => self.c2emr2,
                _ => 0,
            };
        }
        match offset {
            0x00 => self.imr,
            0x04 => self.emr,
            0x08 => self.rtsr,
            0x0C => self.ftsr,
            0x10 => 0,
            0x14 => self.pr,
            // STM32F303 *2 group (IMR2/EMR2/RTSR2/FTSR2/SWIER2/PR2 for
            // internal lines 32-35): canonical seats 0x18-0x2C. F4
            // firmware never reaches these offsets; WB takes its own
            // reseated path above. SWIER2 reads 0 (write-only, as SWIER1).
            0x18 => self.imr2,
            0x1C => self.emr2,
            0x20 => self.rtsr2,
            0x24 => self.ftsr2,
            0x28 => 0,
            0x2C => self.pr2,
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if self.h7_layout {
            // H7 writes mirror the WB arm's discipline (SWIER gated on
            // the matching IMR, PR w1c at CPUPR), with PR at CPUPR1/
            // CPUPR2/CPUPR3 and the *3 group added; D3* seats verbatim.
            match offset {
                0x00 => self.rtsr = value,
                0x04 => self.ftsr = value,
                0x08 => {
                    let bits = value & self.imr;
                    self.swier = bits;
                    self.pr |= bits;
                    if bits != 0 { self.fire_interrupts(sys); }
                }
                0x20 => self.rtsr2 = value,
                0x24 => self.ftsr2 = value,
                0x28 => {
                    let bits = value & self.imr2;
                    self.swier2 = bits;
                    self.pr2 |= bits;
                }
                0x40 => self.rtsr3 = value,
                0x44 => self.ftsr3 = value,
                0x48 => {
                    let bits = value & self.imr3;
                    self.pr3 |= bits;
                }
                0x80 => self.imr = value,
                0x84 => self.emr = value,
                0x88 => { self.pr &= !value; }
                0x90 => self.imr2 = value,
                0x94 => self.emr2 = value,
                0x98 => { self.pr2 &= !value; }
                0xA0 => self.imr3 = value,
                0xA4 => self.emr3 = value,
                0xA8 => { self.pr3 &= !value; }
                _ => { self.h7_store.insert(offset, value); }
            }
            return;
        }
        if self.g0_layout {
            // G071 writes: SWIER1 gated on IMR1 sets BOTH split
            // pendings (RM0444: software interrupt sets RPR1 and
            // FPR1); RPR1/FPR1 are w1c into their own field and the
            // combined pr (so a fully-cleared line stops matching).
            match offset {
                0x00 => self.rtsr = value,
                0x04 => self.ftsr = value,
                0x08 => {
                    let bits = value & self.imr;
                    self.swier = bits;
                    self.pr |= bits;
                    self.rpr1 |= bits;
                    self.fpr1 |= bits;
                    if bits != 0 { self.fire_interrupts(sys); }
                }
                0x0C => { self.rpr1 &= !value; self.pr &= !value; }
                0x10 => { self.fpr1 &= !value; self.pr &= !value; }
                0x60 => self.exticr_g0[0] = value,
                0x64 => self.exticr_g0[1] = value,
                0x68 => self.exticr_g0[2] = value,
                0x6C => self.exticr_g0[3] = value,
                0x80 => self.imr = value,
                0x84 => self.emr = value,
                0x90 => self.imr2 = value,
                0x94 => self.emr2 = value,
                _ => {}
            }
            return;
        }
        if self.v8m_layout {
            // v8m writes mirror the G0 discipline per bank: SWIERn
            // gated on IMRn sets BOTH split pendings (RPRn+FPRn)
            // and the combined prn; RPRn/FPRn are w1c into their
            // own field and the combined prn. SECCFGR/PRIVCFGR/
            // LOCKR store verbatim (NS-write judgement is the
            // gtzc.rs aware arm at mem level). Bank1 SWIER pends
            // the per-line vector via fire_interrupts; bank2/3
            // pendings are wakeup/event only.
            match offset {
                0x00 => self.rtsr = value,
                0x04 => self.ftsr = value,
                0x08 => {
                    let bits = value & self.imr;
                    self.swier = bits;
                    self.pr |= bits;
                    self.rpr1 |= bits;
                    self.fpr1 |= bits;
                    if bits != 0 { self.fire_interrupts(sys); }
                }
                0x0C => { self.rpr1 &= !value; self.pr &= !value; }
                0x10 => { self.fpr1 &= !value; self.pr &= !value; }
                0x14 | 0x18 => { self.v8m_store.insert(offset, value); }
                0x20 if self.v8m_bank2 => self.rtsr2 = value,
                0x24 if self.v8m_bank2 => self.ftsr2 = value,
                0x28 if self.v8m_bank2 => {
                    let bits = value & self.imr2;
                    self.swier2 = bits;
                    self.pr2 |= bits;
                    self.rpr2 |= bits;
                    self.fpr2 |= bits;
                }
                0x2C if self.v8m_bank2 => { self.rpr2 &= !value; self.pr2 &= !value; }
                0x30 if self.v8m_bank2 => { self.fpr2 &= !value; self.pr2 &= !value; }
                0x34 | 0x38 if self.v8m_bank2 => { self.v8m_store.insert(offset, value); }
                0x40 if self.v8m_bank3 => self.rtsr3 = value,
                0x44 if self.v8m_bank3 => self.ftsr3 = value,
                0x48 if self.v8m_bank3 => {
                    let bits = value & self.imr3;
                    self.pr3 |= bits;
                    self.rpr3 |= bits;
                    self.fpr3 |= bits;
                }
                0x4C if self.v8m_bank3 => { self.rpr3 &= !value; self.pr3 &= !value; }
                0x50 if self.v8m_bank3 => { self.fpr3 &= !value; self.pr3 &= !value; }
                0x54 | 0x58 if self.v8m_bank3 => { self.v8m_store.insert(offset, value); }
                0x60 => self.exticr_g0[0] = value,
                0x64 => self.exticr_g0[1] = value,
                0x68 => self.exticr_g0[2] = value,
                0x6C => self.exticr_g0[3] = value,
                0x70 => { self.v8m_store.insert(offset, value); }
                0x80 => self.imr = value,
                0x84 => self.emr = value,
                0x90 if self.v8m_bank2 => self.imr2 = value,
                0x94 if self.v8m_bank2 => self.emr2 = value,
                0xA0 if self.v8m_bank3 => self.imr3 = value,
                0xA4 if self.v8m_bank3 => self.emr3 = value,
                _ => {}
            }
            return;
        }
        if self.wb_layout {
            // WB55 writes (no 0x7FFFFF mask on the *1 group: bit 31
            // (PVD line) is a real WB seat and stores verbatim; the
            // F4 write path below keeps its canonical mask).
            match offset {
                0x00 => self.rtsr = value,
                0x04 => self.ftsr = value,
                0x08 => {
                    let bits = value & self.imr;
                    self.swier = bits;
                    self.pr |= bits;
                    if bits != 0 { self.fire_interrupts(sys); }
                }
                0x0C => { self.pr &= !value; }
                0x20 => self.rtsr2 = value,
                0x24 => self.ftsr2 = value,
                0x28 => {
                    let bits = value & self.imr2;
                    self.swier2 = bits;
                    self.pr2 |= bits;
                }
                0x2C => { self.pr2 &= !value; }
                0x80 => self.imr = value,
                0x84 => self.emr = value,
                0x90 => self.imr2 = value,
                0x94 => self.emr2 = value,
                0xC0 => self.c2imr1 = value,
                0xC4 => self.c2emr1 = value,
                0xD0 => self.c2imr2 = value,
                0xD4 => self.c2emr2 = value,
                _ => {}
            }
            return;
        }
        // G4 widening: IMR1/RTSR1/... carry lines 0-31 on G474
        // (COMP3/4/5 = 29/30/31); F4/F3 keep the 0x7FFFFF seat mask.
        let m: u32 = if self.g4_layout { u32::MAX } else { 0x7F_FFFF };
        match offset {
            0x00 => self.imr = value & m,
            0x04 => self.emr = value & m,
            0x08 => self.rtsr = value & m,
            0x0C => self.ftsr = value & m,
            0x10 => {
                let bits = value & m & self.imr;
                self.swier = bits;
                self.pr |= bits;
                if bits != 0 {
                    self.fire_interrupts(sys);
                }
            }
            0x14 => {
                self.pr &= !(value & m);
            }
            // F303 *2 group (see the read arm): IMR2/EMR2 carry lines
            // 32-35 (bits 0-3), RTSR2/FTSR2 lines 32-33 (bits 0-1);
            // SWIER2 gates on IMR2 exactly like SWIER1 on IMR.
            0x18 => self.imr2 = value & 0xF,
            0x1C => self.emr2 = value & 0xF,
            0x20 => self.rtsr2 = value & 0x3,
            0x24 => self.ftsr2 = value & 0x3,
            0x28 => {
                let bits = value & 0xF & self.imr2;
                self.swier2 = bits;
                self.pr2 |= bits;
                // G4: SWIER2 on lines 32/33 (COMP6/7) pends the group
                // IRQs through fire_interrupts like SWIER1 does.
                if bits != 0 && self.g4_layout {
                    self.fire_interrupts(sys);
                }
            }
            0x2C => {
                self.pr2 &= !(value & 0xF);
            }
            _ => {}
        }
    }

    fn tick(&mut self, sys: &System) {
        if !self.snapshot_init {
            for line in 0..16 {
                let level = self.line_level(sys, line as u8);
                if level { self.last_state |= 1 << line; } else { self.last_state &= !(1 << line); }
            }
            self.snapshot_init = true;
        } else {
            self.scan_lines(sys);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exti(wb: bool) -> Box<dyn Peripheral> {
        let mut b = Exti::new("EXTI").unwrap();
        if wb {
            b.as_any_mut().downcast_mut::<Exti>().unwrap().set_wb_layout(true);
        }
        b
    }

    /// WB55 seats are shifted vs F4 (SVD audit): RTSR1@0x00 (F4: IMR),
    /// FTSR1@0x04, SWIER1@0x08, PR1@0x0C, C1IMR1@0x80, C1EMR1@0x84.
    /// Writing the WB seats must land in the canonical fields; the F4
    /// seats on a WB instance must NOT alias (0x10/0x14 read 0).
    #[test]
    fn wb_seats_are_reseated() {
        let sys = crate::system::test_dummy_system();
        let mut e = exti(true);
        e.write(&sys, 0x80, 1 << 5); // C1IMR1 line5
        e.write(&sys, 0x00, 1 << 5); // RTSR1 line5
        assert_eq!(e.read(&sys, 0x80), 1 << 5, "C1IMR1 readback");
        assert_eq!(e.read(&sys, 0x00), 1 << 5, "RTSR1 readback");
        e.write(&sys, 0x08, 1 << 5); // SWIER1
        assert_ne!(e.read(&sys, 0x0C) & (1 << 5), 0, "PR1 latched by SWIER1");
        e.write(&sys, 0x0C, 1 << 5); // PR1 w1c
        assert_eq!(e.read(&sys, 0x0C) & (1 << 5), 0, "PR1 w1c cleared");
        // *2 group stores independently (lines 33/40-41 storage).
        e.write(&sys, 0x20, (1 << 1) | (1 << 8));
        assert_eq!(e.read(&sys, 0x20), (1 << 1) | (1 << 8), "RTSR2 readback");
        e.write(&sys, 0x90, 1 << 1); // C1IMR2
        e.write(&sys, 0x28, 1 << 1); // SWIER2 gated by imr2
        assert_ne!(e.read(&sys, 0x2C) & (1 << 1), 0, "PR2 latched");
        // F4 seats do not alias on WB: 0x10 (F4 SWIER) / 0x14 (F4 PR) inert.
        assert_eq!(e.read(&sys, 0x14), 0, "F4 PR seat inert on WB");
        e.write(&sys, 0x14, 0xFFFF_FFFF);
        assert_eq!(e.read(&sys, 0x0C), 0, "F4 PR write does not clear WB PR1");
        // F4 instance unchanged: IMR@0x00, RTSR@0x08, PR@0x14.
        let mut f = exti(false);
        f.write(&sys, 0x00, 1 << 5);
        f.write(&sys, 0x10, 1 << 5); // SWIER
        assert_ne!(f.read(&sys, 0x14) & (1 << 5), 0, "F4 PR latched");
        assert_eq!(f.read(&sys, 0x0C), 0, "F4 FTSR seat untouched by SWIER");
    }

    /// H7 seats are reseated vs F4 AND vs WB: RTSR1@0x00, CPUIMR1@0x80,
    /// CPUPR1@0x88 (0x0C is D3PMR1 here, NOT PR — the WB trap), *3 group
    /// at 0x40/0xA0. SWIER1 latches CPUPR1 gated by CPUIMR1; CPUPR1 w1c
    /// clears; the F4 PR seat 0x14 and WB PR seat 0x0C must not alias.
    #[test]
    fn h7_seats_are_reseated() {
        let sys = crate::system::test_dummy_system();
        let mut b = Exti::new("EXTI").unwrap();
        let e = b.as_any_mut().downcast_mut::<Exti>().unwrap();
        e.set_h7_layout(true);
        e.write(&sys, 0x80, 1 << 5); // CPUIMR1 line5
        e.write(&sys, 0x00, 1 << 5); // RTSR1 line5
        assert_eq!(e.read(&sys, 0x80), 1 << 5, "CPUIMR1 readback");
        assert_eq!(e.read(&sys, 0x00), 1 << 5, "RTSR1 readback");
        e.write(&sys, 0x08, 1 << 5); // SWIER1
        assert_ne!(e.read(&sys, 0x88) & (1 << 5), 0, "CPUPR1 latched by SWIER1");
        e.write(&sys, 0x88, 1 << 5); // CPUPR1 w1c
        assert_eq!(e.read(&sys, 0x88) & (1 << 5), 0, "CPUPR1 w1c cleared");
        // D3PMR1@0x0C stores verbatim and is NOT PR on H7.
        e.write(&sys, 0x0C, 0x1234);
        assert_eq!(e.read(&sys, 0x0C), 0x1234, "D3PMR1 verbatim");
        assert_eq!(e.read(&sys, 0x88), 0, "D3PMR1 write does not alias CPUPR1");
        // *3 group: CPUIMR3 gates SWIER3 into CPUPR3.
        e.write(&sys, 0xA0, 1 << 1); // CPUIMR3
        e.write(&sys, 0x40, 1 << 1); // RTSR3
        e.write(&sys, 0x48, 1 << 1); // SWIER3
        assert_ne!(e.read(&sys, 0xA8) & (1 << 1), 0, "CPUPR3 latched");
        e.write(&sys, 0xA8, 1 << 1); // CPUPR3 w1c
        assert_eq!(e.read(&sys, 0xA8) & (1 << 1), 0, "CPUPR3 w1c cleared");
        // F4 seats inert on H7: 0x14 (F4 PR) reads 0.
        assert_eq!(e.read(&sys, 0x14), 0, "F4 PR seat inert on H7");
    }

    /// G4 seats: canonical bank-1 registers store lines 29-31 (the
    /// widened mask), line 29 edges via fire_line into PR1 + IRQ64,
    /// and *2-group line 33 (COMP7) edges into PR2 + IRQ66. Without
    /// the flip the canonical mask drops bit 29 (0x7FFFFF seat).
    #[test]
    fn g4_seats_and_comp_group_irqs() {
        let sys = crate::system::test_dummy_system();
        let mut b = Exti::new("EXTI").unwrap();
        let e = b.as_any_mut().downcast_mut::<Exti>().unwrap();
        e.set_g4_layout(true);
        e.write(&sys, 0x00, (1 << 21) | (1 << 29)); // IMR1
        e.write(&sys, 0x08, (1 << 21) | (1 << 29)); // RTSR1
        assert_eq!(e.read(&sys, 0x00) & (1 << 29), 1 << 29, "IMR1 bit29 stores on G4");
        e.fire_line(&sys, 29, true);
        assert_eq!(e.read(&sys, 0x14) & (1 << 29), 1 << 29, "PR1 line29 latched");
        assert!(sys.p.nvic.borrow().irq_pending(64), "COMP1_2_3 IRQ64 pended");
        // *2 group: line 33 = IMR2/RTSR2 bit1.
        e.write(&sys, 0x18, 1 << 1); // IMR2
        e.write(&sys, 0x20, 1 << 1); // RTSR2
        e.fire_line(&sys, 33, true);
        assert_eq!(e.read(&sys, 0x2C) & (1 << 1), 1 << 1, "PR2 line33 latched");
        assert!(sys.p.nvic.borrow().irq_pending(66), "COMP7 IRQ66 pended");
        assert!(!sys.p.nvic.borrow().irq_pending(22), "WB IRQ22 not pended on G4");
        // F4 mask unchanged without the flip.
        let mut f = Exti::new("EXTI").unwrap();
        let fe = f.as_any_mut().downcast_mut::<Exti>().unwrap();
        fe.write(&sys, 0x00, 1 << 29);
        assert_eq!(fe.read(&sys, 0x00) & (1 << 29), 0, "F4 IMR drops bit29 (seat mask kept)");
    }

    /// G071 seats: RTSR1@0x00, split RPR1/FPR1@0x0C/0x10, EXTICR in
    /// the EXTI block @0x60 (3-bit fields), IMR1@0x80, IMR2@0x90.
    /// SWIER1 latches both split pendings gated by IMR1 and pends
    /// the grouped vector (line5 -> EXTI4_15 = 7, not F4's 23);
    /// GPIO edges latch RPR1 only (rising) / FPR1 only (falling)
    /// through the EXTICR-selected port.
    #[test]
    fn g0_seats_are_reseated() {
        let sys = crate::system::test_dummy_system();
        let mut b = Exti::new("EXTI").unwrap();
        let e = b.as_any_mut().downcast_mut::<Exti>().unwrap();
        e.set_g0_layout(true);
        e.write(&sys, 0x80, 1 << 5); // IMR1 line5
        e.write(&sys, 0x00, 1 << 5); // RTSR1 line5
        assert_eq!(e.read(&sys, 0x80), 1 << 5, "IMR1 readback");
        assert_eq!(e.read(&sys, 0x00), 1 << 5, "RTSR1 readback");
        e.write(&sys, 0x08, 1 << 5); // SWIER1
        assert_ne!(e.read(&sys, 0x0C) & (1 << 5), 0, "RPR1 latched by SWIER1");
        assert_ne!(e.read(&sys, 0x10) & (1 << 5), 0, "FPR1 latched by SWIER1");
        assert!(sys.p.nvic.borrow().irq_pending(7), "EXTI4_15 IRQ7 pended");
        assert!(!sys.p.nvic.borrow().irq_pending(23), "F4 EXTI9_5 IRQ23 not pended");
        e.write(&sys, 0x0C, 1 << 5); // RPR1 w1c
        assert_eq!(e.read(&sys, 0x0C) & (1 << 5), 0, "RPR1 w1c cleared");
        assert_ne!(e.read(&sys, 0x10) & (1 << 5), 0, "FPR1 survives RPR1 w1c");
        e.write(&sys, 0x10, 1 << 5); // FPR1 w1c
        assert_eq!(e.read(&sys, 0x10) & (1 << 5), 0, "FPR1 w1c cleared");
        // F4 seats inert on G0: PR@0x14 reads 0 and writes nowhere.
        assert_eq!(e.read(&sys, 0x14), 0, "F4 PR seat inert on G0");
        e.write(&sys, 0x14, 1 << 5);
        assert_eq!(e.read(&sys, 0x0C), 0, "F4 PR write does not alias RPR1");
        // EXTICR2 (lines 4-7) routes line5 to port B (code 1 @8);
        // a rising GPIO edge on PB5 latches RPR1 only + IRQ7.
        e.write(&sys, 0x64, 1 << 8); // EXTICR2 line5 <- PB
        assert_eq!(e.read(&sys, 0x64), 1 << 8, "EXTICR2 readback");
        e.tick(&sys); // snapshot (PB5 low)
        sys.p.gpio.borrow_mut().set_input_pin(1, 5, true);
        e.tick(&sys); // scan: rising edge
        assert_ne!(e.read(&sys, 0x0C) & (1 << 5), 0, "RPR1 latched by PB5 rising");
        assert_eq!(e.read(&sys, 0x10) & (1 << 5), 0, "FPR1 untouched by rising edge");
        sys.p.nvic.borrow_mut().clear_pending(7);
        // Falling edge needs FTSR1: enable it, drive low.
        e.write(&sys, 0x04, 1 << 5); // FTSR1
        sys.p.gpio.borrow_mut().set_input_pin(1, 5, false);
        e.tick(&sys);
        assert_ne!(e.read(&sys, 0x10) & (1 << 5), 0, "FPR1 latched by PB5 falling");
    }

    /// v8m seats: G0-like bank1 (RTSR1@0x00, RPR1/FPR1@0x0C/0x10,
    /// IMR1@0x80) but per-line IRQs (irq0=11: line5 -> 16, not the
    /// F4 grouped 23 or G0 grouped 7), full-byte EXTICR port codes,
    /// bank2 (lines 32+) and bank3 (lines 64+, N6) trigger/pending
    /// groups, SECCFGR1 verbatim store at the F4 PR seat 0x14
    /// (writing it must not clear pendings).
    #[test]
    fn v8m_seats_are_reseated() {
        let sys = crate::system::test_dummy_system();
        let mut b = Exti::new("EXTI").unwrap();
        let e = b.as_any_mut().downcast_mut::<Exti>().unwrap();
        e.set_v8m_layout(true, 11, true, true);
        e.write(&sys, 0x80, 1 << 5); // IMR1 line5
        e.write(&sys, 0x00, 1 << 5); // RTSR1 line5
        assert_eq!(e.read(&sys, 0x80), 1 << 5, "IMR1 readback");
        assert_eq!(e.read(&sys, 0x00), 1 << 5, "RTSR1 readback");
        e.write(&sys, 0x08, 1 << 5); // SWIER1
        assert_ne!(e.read(&sys, 0x0C) & (1 << 5), 0, "RPR1 latched by SWIER1");
        assert_ne!(e.read(&sys, 0x10) & (1 << 5), 0, "FPR1 latched by SWIER1");
        assert!(sys.p.nvic.borrow().irq_pending(16), "EXTI5 IRQ16 pended (irq0=11)");
        assert!(!sys.p.nvic.borrow().irq_pending(23), "F4 EXTI9_5 IRQ23 not pended");
        assert!(!sys.p.nvic.borrow().irq_pending(7), "G0 EXTI4_15 IRQ7 not pended");
        e.write(&sys, 0x0C, 1 << 5); // RPR1 w1c
        assert_eq!(e.read(&sys, 0x0C) & (1 << 5), 0, "RPR1 w1c cleared");
        assert_ne!(e.read(&sys, 0x10) & (1 << 5), 0, "FPR1 survives RPR1 w1c");
        e.write(&sys, 0x10, 1 << 5); // FPR1 w1c
        assert_eq!(e.read(&sys, 0x10) & (1 << 5), 0, "FPR1 w1c cleared");
        // SECCFGR1@0x14 (F4 PR seat): stores, does not clear pendings.
        e.write(&sys, 0x08, 1 << 5); // re-pend via SWIER1
        e.write(&sys, 0x14, 1 << 5);
        assert_eq!(e.read(&sys, 0x14), 1 << 5, "SECCFGR1 verbatim store");
        assert_ne!(e.read(&sys, 0x0C) & (1 << 5), 0, "0x14 write does not alias PR1");
        e.write(&sys, 0x0C, 1 << 5);
        e.write(&sys, 0x10, 1 << 5);
        // Bank2: line 46 = bit14 (H5 RT46). SWIER2 gated by IMR2.
        e.write(&sys, 0x90, 1 << 14); // IMR2
        e.write(&sys, 0x20, 1 << 14); // RTSR2
        e.write(&sys, 0x28, 1 << 14); // SWIER2
        assert_ne!(e.read(&sys, 0x2C) & (1 << 14), 0, "RPR2 latched by SWIER2");
        assert_ne!(e.read(&sys, 0x30) & (1 << 14), 0, "FPR2 latched by SWIER2");
        e.write(&sys, 0x2C, 1 << 14); // RPR2 w1c
        assert_eq!(e.read(&sys, 0x2C) & (1 << 14), 0, "RPR2 w1c cleared");
        assert_ne!(e.read(&sys, 0x30) & (1 << 14), 0, "FPR2 survives RPR2 w1c");
        // fire_line bank2 route (line 46 rising -> RPR2 only).
        e.write(&sys, 0x30, 1 << 14);
        e.fire_line(&sys, 46, true);
        assert_ne!(e.read(&sys, 0x2C) & (1 << 14), 0, "fire_line 46 rising -> RPR2");
        assert_eq!(e.read(&sys, 0x30) & (1 << 14), 0, "rising edge leaves FPR2 clear");
        // Bank3 (N6): line 66 = bit2.
        e.write(&sys, 0xA0, 1 << 2); // IMR3
        e.write(&sys, 0x40, 1 << 2); // RTSR3
        e.write(&sys, 0x48, 1 << 2); // SWIER3
        assert_ne!(e.read(&sys, 0x4C) & (1 << 2), 0, "RPR3 latched by SWIER3");
        assert_ne!(e.read(&sys, 0x50) & (1 << 2), 0, "FPR3 latched by SWIER3");
        // fire_line bank3 route: clear both, FTSR3 falling -> FPR3 only.
        e.write(&sys, 0x4C, 1 << 2);
        e.write(&sys, 0x50, 1 << 2);
        e.write(&sys, 0x44, 1 << 2); // FTSR3
        e.fire_line(&sys, 66, true); // rising (RTSR3 still set)
        e.fire_line(&sys, 66, false); // falling
        assert_ne!(e.read(&sys, 0x50) & (1 << 2), 0, "fire_line 66 falling -> FPR3");
        // EXTICR2 (lines 4-7) routes line5 to port B (code 1 @8,
        // full byte); rising PB5 edge latches RPR1 only + IRQ16.
        e.write(&sys, 0x64, 1 << 8); // EXTICR2 line5 <- PB
        assert_eq!(e.read(&sys, 0x64), 1 << 8, "EXTICR2 readback");
        e.tick(&sys); // snapshot (PB5 low)
        sys.p.gpio.borrow_mut().set_input_pin(1, 5, true);
        e.tick(&sys); // scan: rising edge
        assert_ne!(e.read(&sys, 0x0C) & (1 << 5), 0, "RPR1 latched by PB5 rising");
        assert_eq!(e.read(&sys, 0x10) & (1 << 5), 0, "FPR1 untouched by rising edge");
        assert!(sys.p.nvic.borrow().irq_pending(16), "PB5 rising pends EXTI5 IRQ16");
    }

    /// Absent-bank seats stay inert: U5-shaped instance (no bank2,
    /// no bank3) reads 0 at IMR2/IMR3 even after writes.
    #[test]
    fn v8m_absent_banks_are_inert() {
        let sys = crate::system::test_dummy_system();
        let mut b = Exti::new("EXTI").unwrap();
        let e = b.as_any_mut().downcast_mut::<Exti>().unwrap();
        e.set_v8m_layout(true, 11, false, false);
        e.write(&sys, 0x90, 0xFFFF);
        assert_eq!(e.read(&sys, 0x90), 0, "IMR2 inert without bank2 silicon");
        e.write(&sys, 0xA0, 0xFFFF);
        assert_eq!(e.read(&sys, 0xA0), 0, "IMR3 inert without bank3 silicon");
        e.write(&sys, 0x20, 0xFFFF);
        assert_eq!(e.read(&sys, 0x20), 0, "RTSR2 inert without bank2 silicon");
    }

    /// H7: COMP1/2 wakeup lines 20/21 latch PR via fire_line but pend
    /// NO NVIC IRQ (no EXTI20_21 vector in the H743 SVD; the direct
    /// comp_it IRQ137 belongs to the COMP1 model). The WB IRQ22 arm
    /// must stay silent on the H7 layout.
    #[test]
    fn h7_comp_lines_latch_without_irq22() {
        let sys = crate::system::test_dummy_system();
        let mut b = Exti::new("EXTI").unwrap();
        let e = b.as_any_mut().downcast_mut::<Exti>().unwrap();
        e.set_h7_layout(true);
        e.write(&sys, 0x80, 1 << 20); // CPUIMR1 line20 (COMP1 wkup)
        e.write(&sys, 0x00, 1 << 20); // RTSR1 line20
        e.fire_line(&sys, 20, true);
        assert_eq!(e.read(&sys, 0x88) & (1 << 20), 1 << 20, "CPUPR1 line20 latched on H7");
        assert!(!sys.p.nvic.borrow().irq_pending(22), "no WB IRQ22 on H7 COMP line20");
    }
}
