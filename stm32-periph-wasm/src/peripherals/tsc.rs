//! TSC touch-sense controller — STM32WB55 (SVD peripheral `TSC`).
//!
//! Sources:
//! - WB55 SVD (`site/vendor/stm32wb55xx.svd`): base 0x40024000, size
//!   0x400, IRQ 39 ("TSC"). CR@0x00, IER@0x04, ICR@0x08, ISR@0x0C,
//!   IOHCR@0x10 (reset 0xFFFFFFFF), IOASCR@0x18, IOSCR@0x20,
//!   IOCCR@0x28, IOGCSR@0x30, IOG1CR..IOG7CR@0x34..0x4C (CNT[13:0]).
//!   Reserved words at 0x14/0x1C/0x24/0x2C (CMSIS `TSC_TypeDef`
//!   RESERVED1..4) read 0.
//! - CMSIS `stm32wb55xx.h`: CR fields CTPH[31:28], CTPL[27:24],
//!   SSD[23:17], SSE16, SSPSC15, PGPSC[14:12], MCV[7:5], IODEF4,
//!   SYNCPOL3, AM2, START1, TSCE0; IER/ICR/ISR bits EOAIE/EOAF (0)
//!   and MCEIE/MCEF (1); IOGCSR GxS[22:16] (status, RO) +
//!   GxE[6:0] (enable, RW).
//! - CubeWB HAL (`stm32wbxx_hal_tsc.h/.c`): MCV constants
//!   255/511/1023/2047/4095/8191/16383 for MCV=0..6 (code 7 has no
//!   HAL constant — this model saturates it at 16383, the 14-bit
//!   counter width; documented inference). Init sequence: CR=TSCE
//!   then |= config, IOHCR=~IOs, IOCCR/IOSCR/IOGCSR programmed,
//!   IER cleared, flags cleared via ICR, START set. Polling waits
//!   ISR.EOAF; interrupt mode pends IRQ 39 on EOAF/MCEF.
//!
//! Modelled behaviour (register level):
//! - CR/IER and the four I/O control words (IOHCR/IOASCR/IOSCR/
//!   IOCCR, defined bits [27:0] = 7 groups × 4 IOs) are storage
//!   under their masks. IOHCR resets to the SVD 0xFFFFFFFF; writes
//!   keep only bits [27:0] (reserved bits read 0 after a write —
//!   HAL writes `~mask`, which would otherwise stick at all-ones).
//! - IOGCSR: writes keep only GxE[6:0]; reads compose GxE plus the
//!   RO GxS status bits [22:16].
//! - Acquisition (synchronous, PKA-style): a CR write with START=1
//!   while TSCE=1 completes inside the write (charge-transfer
//!   duration is not modelled — no fake timing). Per ENABLED group:
//!   the harness-injected count (default 0, persists across
//!   acquisitions like an electrode capacitance) is latched into
//!   its IOGxCR counter and GxS sets; if the count reaches the MCV
//!   maximum the counter clamps to that maximum and MCEF sets.
//!   EOAF sets when the acquisition completes; START self-clears
//!   (never stored). START with TSCE=0 is a no-op. AM (snapshot vs
//!   acquisition mode) is stored only — both complete the same way
//!   here (documented simplification).
//! - ISR flags EOAF/MCEF are RO (writes ignored), cleared via ICR
//!   (write-1-to-clear per bit; ICR reads 0). IOGxCR counters are
//!   RO (writes ignored).
//! - IRQ 39 level-evaluated (ipcc.rs pattern): pends while
//!   (EOAF & EOAIE) or (MCEF & MCEIE); evaluated after every write.
//! - Electrode capacitance, charge transfer, spread spectrum and
//!   the sync pin are not modelled; counts enter only through
//!   `tsc_set_group_count` (harness injection, lptim_ext_pulse
//!   pattern — Rust-side only, no wasm export in this change).

use super::Peripheral;
use crate::system::System;

/// TSC global interrupt (WB55 SVD `TSC` interrupt value).
pub const TSC_IRQ: i32 = 39;
pub const TSC_BASE: u32 = 0x4002_4000;

const CR_TSCE: u32 = 1 << 0;
const CR_START: u32 = 1 << 1;
const CR_MASK: u32 = (0xF << 28)     // CTPH
    | (0xF << 24)                    // CTPL
    | (0x7F << 17)                   // SSD
    | (1 << 16)                      // SSE
    | (1 << 15)                      // SSPSC
    | (0x7 << 12)                    // PGPSC
    | (0x7 << 5)                     // MCV
    | (1 << 4)                       // IODEF
    | (1 << 3)                       // SYNCPOL
    | (1 << 2)                       // AM
    | CR_START
    | CR_TSCE;

const FLAG_EOAF: u32 = 1 << 0;
const FLAG_MCEF: u32 = 1 << 1;
const FLAG_MASK: u32 = FLAG_EOAF | FLAG_MCEF;

const IO_MASK: u32 = 0x0FFF_FFFF; // G1_IO1..G7_IO4 at bits [27:0]
const GROUPS: usize = 7;

/// MCV code -> max charge-transfer count (HAL TSC_MCV_* values;
/// code 7 saturates at the 14-bit counter width — see module doc).
const MCV_MAX: [u32; 8] = [255, 511, 1023, 2047, 4095, 8191, 16383, 16383];

#[derive(Debug)]
pub struct Tsc {
    cr: u32,
    ier: u32,
    isr: u32,
    iohcr: u32,
    ioascr: u32,
    ioscr: u32,
    ioccr: u32,
    /// IOGCSR GxE bits [6:0] (guest-written enables).
    iogcsr_e: u32,
    /// IOGCSR GxS bits [6:0] internal (read back at [22:16]).
    gxs: u32,
    counters: [u32; GROUPS],
    /// Harness-injected per-group counts (electrode model).
    injected: [u32; GROUPS],
    /// IRQ vector (default TSC_IRQ=39, the WB55 seat; mod.rs
    /// re-seats from the SVD census — F0 TSC=8, L4 TSC=77).
    irq: i32,
}

impl Default for Tsc {
    fn default() -> Self {
        Self {
            cr: 0,
            ier: 0,
            isr: 0,
            iohcr: 0xFFFF_FFFF, // SVD resetValue
            ioascr: 0,
            ioscr: 0,
            ioccr: 0,
            iogcsr_e: 0,
            gxs: 0,
            counters: [0; GROUPS],
            injected: [0; GROUPS],
            irq: TSC_IRQ,
        }
    }
}

impl Tsc {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "TSC" { Some(Box::new(Self::default())) } else { None }
    }

    /// Inject the acquisition count for `group` (1..=7): the value
    /// the next (and subsequent, until re-injected) acquisitions
    /// latch into IOGxCR. Out-of-range groups are ignored.
    pub fn set_group_count(&mut self, group: u32, count: u32) {
        if (1..=GROUPS as u32).contains(&group) {
            self.injected[(group - 1) as usize] = count;
        }
    }

    /// SVD-vector override (mod.rs from_svd, CEC pattern).
    pub fn set_irq(&mut self, irq: i32) { self.irq = irq; }
    pub fn irq(&self) -> i32 { self.irq }

    /// Level-evaluate the TSC IRQ from flag/enable state.
    fn evaluate(&self, sys: &System) {
        let asserted = (self.isr & FLAG_EOAF != 0 && self.ier & FLAG_EOAF != 0)
            || (self.isr & FLAG_MCEF != 0 && self.ier & FLAG_MCEF != 0);
        let mut nvic = sys.p.nvic.borrow_mut();
        if asserted {
            nvic.set_intr_pending(self.irq);
        } else {
            nvic.clear_pending(self.irq);
        }
    }

    /// Complete one acquisition synchronously (see module doc).
    fn run_acquisition(&mut self) {
        if self.cr & CR_TSCE == 0 {
            return; // START with TSCE=0 has no effect
        }
        self.gxs = 0;
        let max_count = MCV_MAX[((self.cr >> 5) & 0x7) as usize];
        let mut mce = false;
        for g in 0..GROUPS {
            if self.iogcsr_e & (1 << g) == 0 {
                continue;
            }
            let inj = self.injected[g];
            if inj >= max_count {
                self.counters[g] = max_count.min(0x3FFF);
                mce = true;
            } else {
                self.counters[g] = inj & 0x3FFF;
            }
            self.gxs |= 1 << g;
        }
        self.isr |= FLAG_EOAF;
        if mce {
            self.isr |= FLAG_MCEF;
        }
    }
}

/// Harness injection, mirroring `lptim_ext_pulse`: set the
/// acquisition count for TSC `group` (1..=7) on the live system.
pub fn tsc_set_group_count(sys: &System, group: u32, count: u32) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(t) = b.as_any_mut().downcast_mut::<Tsc>() {
            t.set_group_count(group, count);
        }
    }
}

impl Peripheral for Tsc {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr,
            0x04 => self.ier,
            0x08 => 0, // ICR is the clear register (write-only)
            0x0C => self.isr,
            0x10 => self.iohcr,
            0x18 => self.ioascr,
            0x20 => self.ioscr,
            0x28 => self.ioccr,
            0x30 => (self.gxs << 16) | self.iogcsr_e,
            0x34..=0x4C => {
                let g = ((offset - 0x34) >> 2) as usize;
                self.counters.get(g).copied().unwrap_or(0) & 0x3FFF
            }
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                let start = value & CR_START != 0;
                // START self-clears (synchronous completion below);
                // it is never stored.
                self.cr = value & CR_MASK & !CR_START;
                if start {
                    self.run_acquisition();
                }
            }
            0x04 => self.ier = value & FLAG_MASK,
            0x08 => self.isr &= !(value & FLAG_MASK),
            0x0C => {} // ISR flags are read-only; clear via ICR
            0x10 => self.iohcr = value & IO_MASK,
            0x18 => self.ioascr = value & IO_MASK,
            0x20 => self.ioscr = value & IO_MASK,
            0x28 => self.ioccr = value & IO_MASK,
            0x30 => self.iogcsr_e = value & 0x7F, // GxS bits are RO
            _ => {} // counters are RO; reserved words ignore writes
        }
        self.evaluate(sys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled(sys: &System) -> Box<dyn Peripheral> {
        let mut b = Tsc::new("TSC").unwrap();
        b.write(sys, 0x00, CR_TSCE);
        b
    }

    #[test]
    fn reset_values_match_svd() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Tsc::new("TSC").unwrap();
        assert!(boxed.as_any_mut().downcast_mut::<Tsc>().is_some());
        assert_eq!(boxed.read(&sys, 0x00), 0, "CR reset");
        assert_eq!(boxed.read(&sys, 0x04), 0, "IER reset");
        assert_eq!(boxed.read(&sys, 0x0C), 0, "ISR reset");
        assert_eq!(boxed.read(&sys, 0x10), 0xFFFF_FFFF, "IOHCR reset (SVD)");
        assert_eq!(boxed.read(&sys, 0x18), 0, "IOASCR reset");
        assert_eq!(boxed.read(&sys, 0x20), 0, "IOSCR reset");
        assert_eq!(boxed.read(&sys, 0x28), 0, "IOCCR reset");
        assert_eq!(boxed.read(&sys, 0x30), 0, "IOGCSR reset");
        assert_eq!(boxed.read(&sys, 0x34), 0, "IOG1CR reset");
        assert_eq!(boxed.read(&sys, 0x4C), 0, "IOG7CR reset");
        assert_eq!(boxed.read(&sys, 0x14), 0, "reserved word reads 0");
        assert!(Tsc::new("TSC1").is_none(), "exact-name claim");
        assert!(Tsc::new("LCD").is_none());
    }

    #[test]
    fn register_storage_masks() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Tsc::new("TSC").unwrap();
        // CR without START: every defined bit stores, reserved drop.
        boxed.write(&sys, 0x00, 0xFFFF_FFFD);
        assert_eq!(boxed.read(&sys, 0x00), CR_MASK & !CR_START, "CR mask");
        // I/O words keep bits [27:0] only (HAL writes ~mask here).
        for off in [0x10, 0x18, 0x20, 0x28] {
            boxed.write(&sys, off, 0xFFFF_FFFF);
            assert_eq!(boxed.read(&sys, off), IO_MASK, "IO word @{off:#x} masked");
        }
        // IOGCSR: only GxE[6:0] writable; GxS reads back at [22:16].
        boxed.write(&sys, 0x30, 0xFFFF_FFFF);
        assert_eq!(boxed.read(&sys, 0x30), 0x7F, "IOGCSR stores enables only");
        boxed.write(&sys, 0x04, 0xFFFF_FFFF);
        assert_eq!(boxed.read(&sys, 0x04), FLAG_MASK, "IER mask");
        // Counters are RO.
        boxed.write(&sys, 0x34, 0x3FFF);
        assert_eq!(boxed.read(&sys, 0x34), 0, "IOG1CR write ignored (RO)");
    }

    #[test]
    fn acquisition_latches_injected_counts_and_pends_eoa() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = enabled(&sys);
        let t = boxed.as_any_mut().downcast_mut::<Tsc>().unwrap();
        t.set_group_count(1, 100);
        t.set_group_count(3, 200);
        t.set_group_count(0, 999); // out of range: ignored
        t.set_group_count(8, 999); // out of range: ignored
        drop(t);
        boxed.write(&sys, 0x30, 0x5); // enable groups 1 and 3
        boxed.write(&sys, 0x04, FLAG_EOAF); // EOAIE
        boxed.write(&sys, 0x08, FLAG_EOAF); // ICR: drop any stale flag
        boxed.write(&sys, 0x00, CR_TSCE | CR_START);
        assert_ne!(boxed.read(&sys, 0x0C) & FLAG_EOAF, 0, "EOAF set at completion");
        assert_eq!(boxed.read(&sys, 0x0C) & FLAG_MCEF, 0, "no max-count error");
        assert_eq!(boxed.read(&sys, 0x00) & CR_START, 0, "START self-clears");
        assert_eq!(boxed.read(&sys, 0x34), 100, "IOG1CR = injected count");
        assert_eq!(boxed.read(&sys, 0x3C), 200, "IOG3CR = injected count");
        assert_eq!(boxed.read(&sys, 0x38), 0, "disabled group counter untouched");
        let gcsr = boxed.read(&sys, 0x30);
        assert_eq!(gcsr & 0x7F, 0x5, "GxE readback");
        assert_eq!(gcsr & (0x7F << 16), 0x5 << 16, "G1S+G3S set, others clear");
        assert!(sys.p.nvic.borrow().irq_pending(TSC_IRQ), "EOAIE pends IRQ39");
        // ICR clears the flag and the level drops.
        boxed.write(&sys, 0x08, FLAG_EOAF);
        assert_eq!(boxed.read(&sys, 0x0C) & FLAG_EOAF, 0, "ICR clears EOAF");
        assert!(!sys.p.nvic.borrow().irq_pending(TSC_IRQ), "ICR re-evaluates IRQ39 low");
        // Injected counts persist: a second acquisition re-latches them.
        boxed.write(&sys, 0x00, CR_TSCE | CR_START);
        assert_eq!(boxed.read(&sys, 0x34), 100, "count persists across acquisitions");
    }

    #[test]
    fn max_count_error_clamps_and_tsce_gates_start() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = enabled(&sys);
        // MCV=0 -> max 255. Inject 300 on group 1 (over the max).
        boxed.as_any_mut().downcast_mut::<Tsc>().unwrap().set_group_count(1, 300);
        boxed.write(&sys, 0x30, 0x1);
        boxed.write(&sys, 0x04, FLAG_MCEF); // MCEIE
        boxed.write(&sys, 0x00, CR_TSCE | CR_START); // MCV=0 (reset cr has MCV=0)
        let isr = boxed.read(&sys, 0x0C);
        assert_ne!(isr & FLAG_MCEF, 0, "MCEF set at the max count");
        assert_ne!(isr & FLAG_EOAF, 0, "EOAF still set at completion");
        assert_eq!(boxed.read(&sys, 0x34), 255, "counter clamps to MCV max");
        assert!(sys.p.nvic.borrow().irq_pending(TSC_IRQ), "MCEIE pends IRQ39");
        // TSCE=0 gates START: flags (after ICR) stay clear, counts hold.
        sys.p.nvic.borrow_mut().clear_pending(TSC_IRQ);
        boxed.write(&sys, 0x08, FLAG_MASK);
        boxed.write(&sys, 0x00, CR_START); // TSCE=0
        assert_eq!(boxed.read(&sys, 0x0C), 0, "START with TSCE=0 does nothing");
        assert_eq!(boxed.read(&sys, 0x34), 255, "counter unchanged");
        // Free-fn injection reaches the same slot scan (dummy system
        // has no slots: must simply not panic).
        tsc_set_group_count(&sys, 2, 42);
    }
}
