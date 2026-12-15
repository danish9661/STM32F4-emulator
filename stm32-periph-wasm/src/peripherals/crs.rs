//! CRS clock-recovery system — STM32WB55 (SVD peripheral `CRS`).
//!
//! Sources:
//! - WB55 SVD (`site/vendor/stm32wb55xx.svd`): base 0x40006000, size
//!   0x400, IRQ 42 ("CRS_IT"). CR@0x00 (reset 0x00002000: CEN=1),
//!   CFGR@0x04 (reset 0x2022BB7F), ISR@0x08 (RO), ICR@0x0C.
//! - CMSIS `stm32wb55xx.h`: CR bits SYNCOKIE0, SYNCWARNIE1, ERRIE2,
//!   ESYNCIE3, CEN5, AUTOTRIMEN6, SWSYNC7, TRIM[13:8]; CFGR RELOAD
//!   [15:0], FELIM[23:16], SYNCDIV[26:24], SYNCSRC[29:28],
//!   SYNCPOL31; ISR SYNCOKF0, SYNCWARNF1, ERRF2, ESYNCF3, SYNCERR8,
//!   SYNCMISS9, TRIMOVF10, FEDIR15, FECAP[31:16]; ICR bits 0..3
//!   clear the four flag bits.
//! - ST LL driver (`stm32wbxx_ll_crs.h`): flag clears are plain ICR
//!   writes of the matching bit; enables are CR bits above.
//!
//! Modelled behaviour (register-level stub, documented):
//! - CR/CFGR are storage under their defined-bit masks; CR resets
//!   with CEN=1 and CFGR with the SVD reset value. SWSYNC is an
//!   action bit: never stored, a write with SWSYNC=1 generates one
//!   software SYNC event (RM0434: software-generated SYNC).
//! - A SYNC event (SWSYNC write, or harness injection via
//!   `crs_inject_sync` — e.g. a USB SOF edge) while CEN=1 latches
//!   SYNCOKF + ESYNCF and captures FECAP = CFGR.RELOAD with
//!   FEDIR=0: the stub assumes a perfectly locked source whose
//!   sync always arrives inside the expected window, so
//!   SYNCWARNF/SYNCERR/SYNCMISS/ERRF/TRIMOVF never set. With
//!   CEN=0 a SYNC event does nothing (counter disabled).
//! - AUTOTRIMEN/TRIM are stored only: HSI48 trimming itself is not
//!   modelled (no oscillator behind it in this emulator).
//! - ICR writes clear their flags (ERRC clears the error family
//!   ERRF|SYNCERR|SYNCMISS|TRIMOVF — RM0434 groups them under the
//!   error flag; documented inference). ISR is RO; ICR reads 0.
//! - IRQ 42 level-evaluated (ipcc.rs pattern): pends while any of
//!   SYNCOKF/SYNCWARNF/ERRF/ESYNCF is set with its CR enable bit;
//!   evaluated after every write and every SYNC event.

use super::Peripheral;
use crate::system::System;

/// CRS interrupt (WB55 SVD `CRS_IT` interrupt value).
pub const CRS_IRQ: i32 = 42;
pub const CRS_BASE: u32 = 0x4000_6000;

const CR_SYNCOKIE: u32 = 1 << 0;
const CR_SYNCWARNIE: u32 = 1 << 1;
const CR_ERRIE: u32 = 1 << 2;
const CR_ESYNCIE: u32 = 1 << 3;
const CR_CEN: u32 = 1 << 5;
const CR_AUTOTRIMEN: u32 = 1 << 6;
const CR_SWSYNC: u32 = 1 << 7;
const CR_MASK: u32 = CR_SYNCOKIE
    | CR_SYNCWARNIE
    | CR_ERRIE
    | CR_ESYNCIE
    | CR_CEN
    | CR_AUTOTRIMEN
    | (0x3F << 8); // TRIM

const CFGR_MASK: u32 = 0xFFFF          // RELOAD
    | (0xFF << 16)                     // FELIM
    | (0x7 << 24)                      // SYNCDIV
    | (0x3 << 28)                      // SYNCSRC
    | (1 << 31);                       // SYNCPOL

const ISR_SYNCOKF: u32 = 1 << 0;
const ISR_SYNCWARNF: u32 = 1 << 1;
const ISR_ERRF: u32 = 1 << 2;
const ISR_ESYNCF: u32 = 1 << 3;
const ISR_SYNCERR: u32 = 1 << 8;
const ISR_SYNCMISS: u32 = 1 << 9;
const ISR_TRIMOVF: u32 = 1 << 10;
const ISR_FEDIR: u32 = 1 << 15;
// FECAP occupies [31:16] of ISR directly.

const ICR_SYNCOKC: u32 = 1 << 0;
const ICR_SYNCWARNC: u32 = 1 << 1;
const ICR_ERRC: u32 = 1 << 2;
const ICR_ESYNCC: u32 = 1 << 3;

#[derive(Debug)]
pub struct Crs {
    cr: u32,
    cfgr: u32,
    isr: u32,
    /// NVIC vector (mod.rs from_svd injection from the SVD's own CRS
    /// interrupt entry: WB55=42 default, G4=75, L4=82, H5=75, H7=144,
    /// U5/L5=74 — census .pw-scratch/g4seats/CENSUS.md).
    irq: i32,
}

impl Default for Crs {
    fn default() -> Self {
        Self {
            cr: 0x0000_2000,    // SVD resetValue: CEN=1
            cfgr: 0x2022_BB7F,  // SVD resetValue
            isr: 0,
            irq: CRS_IRQ,
        }
    }
}

impl Crs {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "CRS" { Some(Box::new(Self::default())) } else { None }
    }

    /// Per-map NVIC vector injection (mod.rs from_svd, CEC pattern).
    pub fn set_irq(&mut self, irq: i32) { self.irq = irq; }
    pub fn irq(&self) -> i32 { self.irq }

    /// Level-evaluate the CRS IRQ from flag/enable state.
    fn evaluate(&self, sys: &System) {
        let asserted = (self.isr & ISR_SYNCOKF != 0 && self.cr & CR_SYNCOKIE != 0)
            || (self.isr & ISR_SYNCWARNF != 0 && self.cr & CR_SYNCWARNIE != 0)
            || (self.isr & ISR_ERRF != 0 && self.cr & CR_ERRIE != 0)
            || (self.isr & ISR_ESYNCF != 0 && self.cr & CR_ESYNCIE != 0);
        if self.irq < 0 {
            return;
        }
        let mut nvic = sys.p.nvic.borrow_mut();
        if asserted {
            nvic.set_intr_pending(self.irq);
        } else {
            nvic.clear_pending(self.irq);
        }
    }

    /// One SYNC event (the stub of module doc): with CEN=1 the
    /// event is in-window — SYNCOKF + ESYNCF latch and FECAP
    /// captures RELOAD (perfect lock). CEN=0: no-op.
    pub fn sync_event(&mut self, sys: &System) {
        if self.cr & CR_CEN == 0 {
            return;
        }
        self.isr &= 0x0000_FFFF; // drop previous FECAP, keep flags
        self.isr |= ISR_SYNCOKF | ISR_ESYNCF;
        self.isr |= (self.cfgr & 0xFFFF) << 16; // FECAP, FEDIR=0
        self.evaluate(sys);
    }
}

/// Harness injection, mirroring `lptim_ext_pulse`: deliver one
/// external SYNC edge (e.g. a USB SOF) to the CRS on `sys`.
pub fn crs_inject_sync(sys: &System) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(c) = b.as_any_mut().downcast_mut::<Crs>() {
            c.sync_event(sys);
        }
    }
}

impl Peripheral for Crs {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr,
            0x04 => self.cfgr,
            0x08 => self.isr,
            0x0C => 0, // ICR is the clear register (write-only)
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                // SWSYNC is an action bit, never stored.
                self.cr = value & CR_MASK & !CR_SWSYNC;
                if value & CR_SWSYNC != 0 {
                    self.sync_event(sys);
                }
            }
            0x04 => self.cfgr = value & CFGR_MASK,
            0x08 => {} // ISR is read-only; clear via ICR
            0x0C => {
                if value & ICR_SYNCOKC != 0 { self.isr &= !ISR_SYNCOKF; }
                if value & ICR_SYNCWARNC != 0 { self.isr &= !ISR_SYNCWARNF; }
                if value & ICR_ERRC != 0 {
                    self.isr &= !(ISR_ERRF | ISR_SYNCERR | ISR_SYNCMISS | ISR_TRIMOVF);
                }
                if value & ICR_ESYNCC != 0 { self.isr &= !ISR_ESYNCF; }
            }
            _ => {}
        }
        self.evaluate(sys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_values_match_svd() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Crs::new("CRS").unwrap();
        assert!(boxed.as_any_mut().downcast_mut::<Crs>().is_some());
        assert_eq!(boxed.read(&sys, 0x00), 0x0000_2000, "CR reset = CEN (SVD)");
        assert_eq!(boxed.read(&sys, 0x04), 0x2022_BB7F, "CFGR reset (SVD)");
        assert_eq!(boxed.read(&sys, 0x08), 0, "ISR reset");
        assert_eq!(boxed.read(&sys, 0x0C), 0, "ICR reads 0");
        assert!(Crs::new("CRS1").is_none(), "exact-name claim");
        assert!(Crs::new("CRC").is_none());
    }

    #[test]
    fn cr_cfgr_masks_and_swsync_self_clear() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Crs::new("CRS").unwrap();
        boxed.write(&sys, 0x04, 0xFFFF_FFFF);
        assert_eq!(boxed.read(&sys, 0x04), CFGR_MASK, "CFGR stores defined bits only");
        boxed.write(&sys, 0x04, 0);
        assert_eq!(boxed.read(&sys, 0x04), 0, "CFGR zero write");
        // All-ones CR: stored bits are the mask minus SWSYNC. The
        // SWSYNC bit also fires one software SYNC (CEN=1 here).
        boxed.write(&sys, 0x00, 0xFFFF_FFFF);
        assert_eq!(boxed.read(&sys, 0x00), CR_MASK, "CR mask, SWSYNC not stored");
        assert_ne!(boxed.read(&sys, 0x08) & ISR_SYNCOKF, 0, "SWSYNC generated a SYNC event");
    }

    #[test]
    fn sync_event_locks_flags_fecap_and_irq() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Crs::new("CRS").unwrap();
        // CEN=1 at reset; enable SYNCOK + ESYNC interrupts.
        boxed.write(&sys, 0x00, CR_CEN | CR_SYNCOKIE | CR_ESYNCIE);
        boxed.as_any_mut().downcast_mut::<Crs>().unwrap().sync_event(&sys);
        let isr = boxed.read(&sys, 0x08);
        assert_ne!(isr & ISR_SYNCOKF, 0, "SYNCOKF latched");
        assert_ne!(isr & ISR_ESYNCF, 0, "ESYNCF latched");
        assert_eq!(isr & (ISR_SYNCWARNF | ISR_ERRF | ISR_SYNCERR | ISR_SYNCMISS | ISR_TRIMOVF), 0,
            "stub source never warns/errors");
        assert_eq!(isr >> 16, 0xBB7F, "FECAP = RELOAD (reset value, perfect lock)");
        assert_eq!(isr & ISR_FEDIR, 0, "FEDIR=0 (positive direction)");
        assert!(sys.p.nvic.borrow().irq_pending(CRS_IRQ), "SYNCOKIE/ESYNCIE pend IRQ42");
        // ICR clears each flag; the level drops when both are gone.
        boxed.write(&sys, 0x0C, ICR_SYNCOKC);
        let isr = boxed.read(&sys, 0x08);
        assert_eq!(isr & ISR_SYNCOKF, 0, "SYNCOKC clears SYNCOKF");
        assert_ne!(isr & ISR_ESYNCF, 0, "ESYNCF survives SYNCOKC");
        boxed.write(&sys, 0x0C, ICR_ESYNCC);
        assert_eq!(boxed.read(&sys, 0x08) & (ISR_SYNCOKF | ISR_ESYNCF), 0, "ESYNCC clears ESYNCF");
        assert!(!sys.p.nvic.borrow().irq_pending(CRS_IRQ), "ICR re-evaluates IRQ42 low");
        // CEN=0: sync events do nothing.
        boxed.write(&sys, 0x00, CR_SYNCOKIE | CR_ESYNCIE);
        boxed.as_any_mut().downcast_mut::<Crs>().unwrap().sync_event(&sys);
        assert_eq!(boxed.read(&sys, 0x08) & (ISR_SYNCOKF | ISR_ESYNCF), 0, "CEN=0 gates SYNC");
        // Free-fn injection on an empty (dummy) system must not panic.
        crs_inject_sync(&sys);
    }

    #[test]
    fn icr_error_family_and_isr_readonly() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Crs::new("CRS").unwrap();
        // Seed the error family directly (the stub never sets it).
        {
            let c = boxed.as_any_mut().downcast_mut::<Crs>().unwrap();
            c.isr |= ISR_ERRF | ISR_SYNCERR | ISR_SYNCMISS | ISR_TRIMOVF | ISR_SYNCWARNF;
        }
        // ISR writes are ignored.
        boxed.write(&sys, 0x08, 0xFFFF_FFFF);
        assert_ne!(boxed.read(&sys, 0x08) & ISR_ERRF, 0, "ISR write ignored (RO)");
        // ERRC clears the whole error family, not SYNCWARNF.
        boxed.write(&sys, 0x0C, ICR_ERRC);
        let isr = boxed.read(&sys, 0x08);
        assert_eq!(isr & (ISR_ERRF | ISR_SYNCERR | ISR_SYNCMISS | ISR_TRIMOVF), 0,
            "ERRC clears ERRF|SYNCERR|SYNCMISS|TRIMOVF");
        assert_ne!(isr & ISR_SYNCWARNF, 0, "SYNCWARNF survives ERRC");
        boxed.write(&sys, 0x0C, ICR_SYNCWARNC);
        assert_eq!(boxed.read(&sys, 0x08) & ISR_SYNCWARNF, 0, "SYNCWARNC clears SYNCWARNF");
    }
}
