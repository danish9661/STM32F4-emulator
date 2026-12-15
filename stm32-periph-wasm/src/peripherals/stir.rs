use crate::system::System;
use super::Peripheral;

/// STIR — software trigger interrupt register (0xE000EF00, write-only).
/// A write pends the external IRQ in the low 9 bits iff that line is
/// implemented on this map (per-map `Nvic::irq_count`, SVD-derived:
/// F407 = 90 lines, so STIR 500 pends nothing there; AE3-class maps
/// keep the 512 capacity so UTIMER 467 can pend); reads return 0.
/// Like the ICSR pend bits, unprivileged writes are ignored unless
/// CCR.USERSETMPEND is set.
pub struct Stir;

impl Stir {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "STIR" {
            Some(Box::new(Self))
        } else {
            None
        }
    }
}

impl Peripheral for Stir {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, _offset: u32) -> u32 {
        0
    }
    fn write(&mut self, sys: &System, _offset: u32, value: u32) {
        let irq = (value & 0x1FF) as i32;
        if !sys.p.nvic.borrow().irq_implemented(irq) {
            return;
        }
        if !crate::system::current_privileged() {
            let usersetmpend = sys.p.read(sys, 0xE000ED14, 4) & 2 != 0;
            if !usersetmpend {
                return;
            }
        }
        // S5c (rsemu STIR_NS arm, MIT): from Non-secure state (incl.
        // Secure code reaching STIR_NS through the 0xE002E000 alias,
        // which presents Non-secure here) only IRQs whose ITNS bit
        // targets Non-secure may be pended.
        if crate::system::tz_active() && !crate::system::current_secure()
            && !sys.p.nvic.borrow().targets_ns(irq)
        {
            return;
        }
        sys.p.nvic.borrow_mut().set_intr_pending(irq);
    }
}
