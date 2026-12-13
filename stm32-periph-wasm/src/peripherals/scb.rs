use crate::system::System;
use super::Peripheral;

pub struct Scb {
    vtor: u32,       // 0x08
    icsr: u32,       // 0x04
    aircr: u32,      // 0x0C
    scr: u32,        // 0x10
    ccr: u32,        // 0x14
    shpr: [u32; 3],  // 0x18-0x20 system handler priorities (SHPR1-SHPR3)
    shcsr: u32,      // 0x24
    cfsr: u32,       // 0x28
    hfsr: u32,       // 0x2C
    dfsr: u32,       // 0x30
    mmfar: u32,      // 0x34
    bfar: u32,       // 0x38
    afsr: u32,       // 0x3C
    cpacr: u32,      // 0x88 (0x0 in the SVD's split FPU_CPACR slot)
    csselr: u32,     // 0x84 CSSELR (Cortex-M7 cache size selection)
    /// The cache-maintenance window at 0xE000EF50 (ICIALLU..BPIALL,
    /// CMSIS SCB_Type offsets 0x250..0x278) is its own slot — the SCB
    /// slot ends at ED90 and MPU/FPU slots sit between — so it gets a
    /// cache-only view of this struct (slot offset 0 == ICIALLU).
    cache_slot: bool,
    /// The SVD splits CPACR into its own `FPU_CPACR` peripheral at
    /// 0xE000ED88; that slot is a CPACR-only view (offset 0 == CPACR).
    cpacr_slot: bool,
    /// Dual-core phase 2 (WB55): this instance serves CPU2 (CM0+). Its
    /// ICSR pend/clear arms target `nvic2` instead of CPU1's `nvic`
    /// (each core pends its own PendSV/SysTick on its own NVIC, like
    /// silicon). The window dispatch in mod.rs selects the instance
    /// by `current_core()`; this flag selects the NVIC cell.
    core2: bool,
}

impl Default for Scb {
    fn default() -> Self {
        Self {
            vtor: 0x0800_0000,
            aircr: 0xFA05_0000,
            shcsr: 0x0000_0000,
            // CCR reset: STKALIGN=1 (bit 9) like silicon — exception entry
            // 8-byte-aligns the stack. UNALIGN_TRP/DIV_0_TRP reset 0 (our
            // lenient divide/unaligned behavior matches that default; the
            // opt-in trap bits are accepted on write but not enforced).
            ccr: 0x0000_0200,
            core2: false,
            ..unsafe { std::mem::zeroed() }
        }
    }
}

impl Scb {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "SCB" || name == "SCB_Trusted" {
            Some(Box::new(Self::default()))
        } else if name == "SCB_Cache" {
            Some(Box::new(Self { cache_slot: true, ..Self::default() }))
        } else if name == "FPU_CPACR" {
            Some(Box::new(Self { cpacr_slot: true, ..Self::default() }))
        } else {
            None
        }
    }

    pub fn vtor(&self) -> u32 { self.vtor }

    /// CPU2's SCB instance (dual-core phase 2): same reset state as
    /// CPU1's, ICSR arms routed to `nvic2` (see the `core2` field).
    pub fn for_core2() -> Self {
        Self { core2: true, ..Self::default() }
    }

    /// This instance's NVIC cell (CPU1's or CPU2's by `core2`).
    fn nvic_cell<'a>(sys: &'a System, core2: bool) -> &'a std::cell::RefCell<crate::peripherals::nvic::Nvic> {
        if core2 { &sys.p.nvic2 } else { &sys.p.nvic }
    }

    fn write_aircr(&mut self, value: u32) {
        // VECTKEY lives in the HIGH halfword (bits 31:16); the old gate
        // checked the LOW half, so no AIRCR write ever applied (PRIGROUP
        // stuck at reset 0, SYSRESETREQ dead).
        if (value >> 16) & 0xFFFF == 0x05FA {
            // Keep only the writable low bits (PRIGROUP [10:8]); the high
            // half always reads VECTKEYSTAT (0xFA05). The old mask kept the
            // high halfword instead, which silently dropped PRIGROUP even
            // past a correct key (second half of the dead-AIRCR bug).
            self.aircr = (0xFA05 << 16) | (value & 0x0000_0F00);
            let vectkey = (value >> 16) & 0xFFFF;
            if vectkey == 0x05FA {
                let sysreset = (value >> 2) & 1;
                if sysreset == 1 {
                    // System reset request (AIRCR SYSRESETREQ) — reboot the
                    // guest and latch RCC_CSR SFTRSTF (cause bit2): silicon
                    // sets it on software reset, and backup-domain state
                    // (RTC BKPDR) SURVIVES it. Firmware that parks a value
                    // in BKPDR and resets (Betaflight HSE_VALUE) depends on
                    // both halves.
                    crate::system::request_watchdog_reset(4);
                }
            }
        }
    }

    fn write_icsr(&mut self, value: u32, sys: &System) {
        use crate::peripherals::nvic::irq;
        // USERSETMPEND (CCR bit 1) gates unprivileged software pends: with
        // it clear, unprivileged PENDSVSET/PENDSTSET writes are ignored
        // (privileged writes always work). Reads CCR from self: going back
        // through the model here would re-borrow this slot (RefCell panic).
        let usersetmpend = self.ccr & 2 != 0;
        let unpriv_sw = !crate::system::current_privileged() && !usersetmpend;
        // A gated unprivileged write is ignored entirely (neither pends
        // nor records the SET bit — otherwise ICSR would read pending
        // with an empty model queue).
        let mut value = value;
        if unpriv_sw {
            value &= !((1 << 28) | (1 << 26));
        }
        // Set-pending (this instance's NVIC cell — CPU2's SCB pends CPU2).
        if value & (1 << 28) != 0 && !unpriv_sw {
            Self::nvic_cell(sys, self.core2).borrow_mut().set_intr_pending(irq::PENDSV);
        }
        if value & (1 << 26) != 0 && !unpriv_sw {
            Self::nvic_cell(sys, self.core2).borrow_mut().set_intr_pending(irq::SYSTICK);
        }
        // Clear-pending (also clears the stored SET bit so ICSR reads track
        // the model instead of going stale after a take).
        if value & (1 << 25) != 0 {
            Self::nvic_cell(sys, self.core2).borrow_mut().clear_pending(irq::SYSTICK);
            self.icsr &= !(1 << 26);
        }
        if value & (1 << 27) != 0 {
            Self::nvic_cell(sys, self.core2).borrow_mut().clear_pending(irq::PENDSV);
            self.icsr &= !(1 << 28);
        }
        self.icsr = (self.icsr & 0xE01F_FFFF) | (value & 0x1FE0_0000) | (value & 0x1FF);
    }
}

impl Peripheral for Scb {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        if self.cache_slot {
            // All maintenance registers are write-only (reads UNKNOWN on
            // silicon; 0 here).
            return 0;
        }
        if self.cpacr_slot {
            return match offset {
                0 => self.cpacr,
                _ => 0,
            };
        }
        match offset {
            0x00 => {
                // CPUID - r0p1 of Cortex-M4: Implementer/Variant/
                // Architecture/PartNo/Revision = 0x410FC241 with the
                // architecture nibble 0xF at bits [19:16] (0x410FC241).
                let implementer = 0x41; // ARM
                let variant = 0; // r0 variant
                let architecture = 0xF; // ARMv7-M
                let part = 0xC24; // Cortex-M4
                let revision = 1;
                (implementer << 24) | (variant << 20) | (architecture << 16) | (part << 4) | revision
            }
            0x04 => {
                // ICSR: live VECTACTIVE (low 9 bits, from the CPU's tracked
                // IPSR) plus the stored flag bits and current pend vector.
                // SET-pending bits track live model state (a stored SET bit
                // alone would read stale after a take cleared the model).
                let mut v = self.icsr & 0xE01F_FFFF;
                v |= (Self::nvic_cell(_sys, self.core2).borrow().get_pending_vector()) << 16;
                v |= crate::system::current_ipsr() & 0x1FF;
                if Self::nvic_cell(_sys, self.core2).borrow().irq_pending(-2) {
                    v |= 1 << 28; // PENDSVSET live
                }
                if Self::nvic_cell(_sys, self.core2).borrow().irq_pending(-1) {
                    v |= 1 << 26; // SYSTICKSET live
                }
                v
            }
            0x08 => self.vtor,
            0x0C => self.aircr,
            0x10 => self.scr,
            0x14 => self.ccr,
            0x18 => self.shpr[0],
            0x1C => self.shpr[1],
            0x20 => self.shpr[2],
            0x24 => self.shcsr,
            0x28 => self.cfsr,
            0x2C => self.hfsr,
            0x30 => self.dfsr,
            0x34 => self.mmfar,
            0x38 => self.bfar,
            0x3C => self.afsr,
            // 0x40-0x84 reserved
            0x88 => self.cpacr,
            // Cache topology (Cortex-M7; cortex-m crate RegisterBlock offsets).
            // All read RAZ while the host cache model is off (an M4 without
            // caches has no such registers — PM0253 §4.5.3: unconfigured
            // cache CCSIDR is RAZ). CLIDR CType1=3 (separate I/D L1), CTR
            // DminLine=IminLine=3 (log2 of 32-byte lines in words).
            0x78 => {
                if crate::cpu::mem::caches_master_on() { 0x3 } else { 0 }
            }
            0x7C => {
                if crate::cpu::mem::caches_master_on() { 0x0003_0003 } else { 0 }
            }
            0x80 => {
                if crate::cpu::mem::caches_master_on() {
                    crate::cpu::mem::cache_ccsidr(self.csselr & 1 != 0)
                } else {
                    0
                }
            }
            0x84 => self.csselr,
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if self.cache_slot {
            // Slot offset 0 == SCB offset 0x250 (ICIALLU). Queue the op
            // for the memory model (drained at the next cache access);
            // with the host cache model off these writes are no-ops,
            // exactly like the pre-existing benign-ignore behavior.
            if crate::cpu::mem::caches_master_on() {
                if let Some((crm, op2)) =
                    crate::cpu::mem::cache_mmio_op(offset.wrapping_add(0x250))
                {
                    crate::cpu::mem::queue_cache_maint(crm, op2, value);
                }
            }
            return;
        }
        if self.cpacr_slot {
            if offset == 0 {
                self.cpacr = value & 0x00F0_0000;
            }
            return;
        }
        match offset {
            0x04 => self.write_icsr(value, sys),
            0x08 => self.vtor = value & 0xFFFF_FC00,
            0x0C => self.write_aircr(value),
            0x10 => self.scr = value & 0x1E,
            0x14 => {
                // Bits 17 (IC) / 16 (DC) are the Cortex-M7 cache enables;
                // storing them (and mirroring into the memory model's
                // active flags) is what turns the functional caches on.
                // The mask was 0xFFFF (M4 view) which silently ate them.
                self.ccr = value & 0x0003_FFFF;
                crate::system::set_unalign_trp(value & 8 != 0);
                crate::cpu::mem::set_dc_cache_on(value & (1 << 16) != 0);
                crate::cpu::mem::set_ic_cache_on(value & (1 << 17) != 0);
            }
            0x18 => self.shpr[0] = value,
            0x1C => self.shpr[1] = value,
            0x20 => self.shpr[2] = value,
            0x24 => self.shcsr = value & 0x0007_FFFF,
            0x28 => self.cfsr = value & 0xFFFF_FFFF,
            0x2C => self.hfsr = value & 0x7FFF,
            0x30 => self.dfsr = value & 0xFFFF,
            0x34 => self.mmfar = value,
            0x38 => self.bfar = value,
            0x3C => self.afsr = value,
            0x88 => self.cpacr = value & 0x00F0_0000,
            0x84 => self.csselr = value & 0xF, // Level[3:1], InD[0]
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    #[test]
    fn ccr_cache_bits_store_and_mirror() {
        // Cache globals are process-wide: leave them OFF afterwards.
        crate::cpu::mem::set_cache_enabled(false);
        crate::cpu::mem::set_dc_cache_on(false);
        crate::cpu::mem::set_ic_cache_on(false);
        let sys = test_dummy_system();
        let mut scb = Scb::default();
        // CCR.IC|CCR.DC set (bits 17/16): stored AND mirrored.
        scb.write(&sys, 0x14, (1 << 16) | (1 << 17) | 0x200);
        assert_eq!(scb.read(&sys, 0x14) & 0x3_0000, 0x3_0000);
        assert!(crate::cpu::mem::dc_active() == false, "master off: not active yet");
        crate::cpu::mem::set_cache_enabled(true);
        assert!(crate::cpu::mem::caches_active(), "CCR bits + master -> active");
        // Clearing DC mirrors immediately.
        scb.write(&sys, 0x14, 1 << 17);
        assert_eq!(dcache_mirror_only_ic(), true);
        crate::cpu::mem::set_dc_cache_on(false);
        crate::cpu::mem::set_ic_cache_on(false);
        crate::cpu::mem::set_cache_enabled(false);
    }

    #[test]
    fn cache_slot_mmio_queues_only_when_master_on() {
        use crate::cpu::mem::Memory;
        crate::cpu::mem::set_cache_enabled(false);
        crate::cpu::mem::set_dc_cache_on(false);
        crate::cpu::mem::set_ic_cache_on(false);
        let sys = test_dummy_system();
        let mut scb = Scb { cache_slot: true, ..Scb::default() };
        // Slot offset 0x20 == SCB 0x270 (DCCIMVAC). Master off: no queue.
        let before = crate::cpu::mem::cache_maint_queue_len();
        scb.write(&sys, 0x20, 0x2000_4000);
        assert_eq!(crate::cpu::mem::cache_maint_queue_len(), before);
        crate::cpu::mem::set_cache_enabled(true);
        scb.write(&sys, 0x20, 0x2000_4000);
        assert_eq!(crate::cpu::mem::cache_maint_queue_len(), before + 1);
        // BPIALL (slot 0x28 == SCB 0x278) is accepted-and-ignored.
        scb.write(&sys, 0x28, 0);
        assert_eq!(crate::cpu::mem::cache_maint_queue_len(), before + 1);
        assert_eq!(scb.read(&sys, 0x20), 0, "maintenance regs are WO");
        // Drain the leftover so no other pin observes it.
        crate::cpu::mem::set_dc_cache_on(true);
        let mut m = crate::cpu::mem::FlatMemory::new(0x1000, 0x10000);
        m.write8(0x2000_0000, 0);
        assert_eq!(crate::cpu::mem::cache_maint_queue_len(), 0);
        crate::cpu::mem::set_dc_cache_on(false);
        crate::cpu::mem::set_cache_enabled(false);
    }

    fn dcache_mirror_only_ic() -> bool {
        // DC mirror cleared by the CCR write above; IC mirror still set.
        // (dc_active/ic_active are pub(crate); read them back directly.)
        !crate::cpu::mem::dc_active() && crate::cpu::mem::caches_active()
    }

    #[test]
    fn cache_topology_registers() {
        crate::cpu::mem::set_cache_enabled(false);
        let sys = test_dummy_system();
        let mut scb = Scb::default();
        // Master off: RAZ (M4-like).
        assert_eq!(scb.read(&sys, 0x78), 0);
        assert_eq!(scb.read(&sys, 0x80), 0);
        crate::cpu::mem::set_cache_enabled(true);
        assert_eq!(scb.read(&sys, 0x78), 0x3, "CLIDR CType1 = separate I/D");
        assert_eq!(scb.read(&sys, 0x7C), 0x0003_0003, "CTR min line 32B");
        // CSSELR reset 0 = L1 data; CCSIDR matches the geometry constants.
        assert_eq!(scb.read(&sys, 0x84), 0);
        assert_eq!(scb.read(&sys, 0x80), crate::cpu::mem::cache_ccsidr(false));
        scb.write(&sys, 0x84, 1); // InD=1 -> instruction cache
        assert_eq!(scb.read(&sys, 0x84), 1);
        assert_eq!(scb.read(&sys, 0x80), crate::cpu::mem::cache_ccsidr(true));
        crate::cpu::mem::set_cache_enabled(false);
    }
}
