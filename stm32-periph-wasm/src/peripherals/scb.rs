use crate::system::System;
use super::Peripheral;

pub struct Scb {
    vtor: u32,       // 0x08
    /// TrustZone (S4): the other security state's VTOR, swapped with
    /// `vtor` on every security transition (rsemu SysBank). Reset mirrors
    /// `vtor` (both banks vector at flash base until programmed).
    vtor_ns: u32,
    icsr: u32,       // 0x04
    aircr: u32,      // 0x0C
    scr: u32,        // 0x10
    ccr: u32,        // 0x14
    shpr: [u32; 3],  // 0x18-0x20 system handler priorities (SHPR1-SHPR3), Secure instances
    /// S5c: Non-secure SHPR words (SHPR1_NS..3_NS storage for the
    /// non-banked bytes — BusFault exc5 under BFHFNMINS, DebugMon
    /// exc12 — which rsemu keeps in the single `priority` array; the
    /// banked bytes live in the NVIC cell's `ns_priority`). Selected
    /// by the live security state, never swapped (an alias access
    /// flips CURRENT_SECURE, so the view selection follows it).
    shpr_ns: [u32; 3],
    shcsr: u32,      // 0x24 (Secure instance enables; banked act/pend bits composed live)
    /// S5c: Non-secure SHCSR instance enables (MEMFAULTENA/
    /// USGFAULTENA/BUSFAULTENA banked halves in rsemu's SysBank).
    shcsr_ns: u32,
    cfsr: u32,       // 0x28
    /// S6 CFSR banking (§170 lane): the other security state's banked
    /// CFSR part (MMFSR 7:0 + UFSR 23:16, mask 0xFFFF_00FF — rsemu
    /// `CFSR_BANKED`/`swap_masked`). The live `cfsr` field IS the
    /// current state's bank (exchanged by `tz_swap_cfsr` on every
    /// security transition); BFSR bits 15:8 never swap — one shared
    /// register, as rsemu (`sys.cfsr |= trap.status` for BusFault).
    cfsr_ns: u32,
    hfsr: u32,       // 0x2C
    dfsr: u32,       // 0x30
    mmfar: u32,      // 0x34
    /// S6 CFSR banking: the other state's MMFAR (rsemu SysBank swaps
    /// the whole `mmfar`; BFAR/HFSR stay shared/single).
    mmfar_ns: u32,
    bfar: u32,       // 0x38
    afsr: u32,       // 0x3C
    cpacr: u32,      // 0x88 (0x0 in the SVD's split FPU_CPACR slot)
    /// S5c: CPACR_NS bank (swapped with `cpacr` on every security
    /// transition — rsemu SysBank `cpacr`, MIT).
    cpacr_ns: u32,
    /// S5c: NSACR at 0x8C (Secure-writable; gates the NS CPACR view
    /// through rsemu's `spread`). Reset 0: NS CPACR reads/writes are
    /// RAZ/WI until Secure opens coprocessors to NS.
    nsacr: u32,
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
            vtor_ns: 0x0800_0000,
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

    /// S4: exchange VTOR with the banked copy on a security transition.
    pub fn tz_swap_vtor(&mut self) {
        std::mem::swap(&mut self.vtor, &mut self.vtor_ns);
    }

    /// S5c: exchange CPACR with its Non-secure bank on a security
    /// transition (rsemu SysBank `cpacr`).
    pub fn tz_swap_cpacr(&mut self) {
        std::mem::swap(&mut self.cpacr, &mut self.cpacr_ns);
    }

    /// S6 CFSR banking: rsemu `CFSR_BANKED` — MMFSR+UFSR swap masked,
    /// BFSR stays in the live word (shared); MMFAR swaps whole.
    pub const CFSR_BANKED: u32 = 0xFFFF_00FF;

    pub fn tz_swap_cfsr(&mut self) {
        let t = (self.cfsr ^ self.cfsr_ns) & Self::CFSR_BANKED;
        self.cfsr ^= t;
        self.cfsr_ns ^= t;
        std::mem::swap(&mut self.mmfar, &mut self.mmfar_ns);
    }

    /// S6 CFSR banking: latch fault bits into the TARGET state's bank
    /// (rsemu `set_cfsr_of`): BFSR bits always land in the shared live
    /// word; banked MMFSR/UFSR bits land in the live field when the
    /// target is the live state, else in the banked copy. With the
    /// TrustZone tier off the live field is the only store (bit-
    /// identical pre-banking behaviour). Used by paths that latch
    /// AFTER a security switch (entry-STKOF derives) — ordinary fault
    /// raises latch pre-switch through the live-view RMW and land in
    /// the faulting state's bank the same way.
    pub fn latch_cfsr_of(&mut self, target_ns: bool, bits: u32) {
        self.cfsr |= bits & !Self::CFSR_BANKED;
        let live_ns = crate::system::tz_active() && !crate::system::current_secure();
        if !crate::system::tz_active() || target_ns == live_ns {
            self.cfsr |= bits & Self::CFSR_BANKED;
        } else {
            self.cfsr_ns |= bits & Self::CFSR_BANKED;
        }
    }

    /// S5c: AIRCR.BFHFNMINS from the stored AIRCR (Secure-owned bit;
    /// stored only under the TrustZone tier).
    fn bfhfnmins(&self) -> bool {
        self.aircr & (1 << 13) != 0
    }

    /// S5c: NSACR spread to CPACR two-bit fields (rsemu `spread`):
    /// NSACR bit n set => CPn field reads/writes as fully granted.
    fn nsacr_spread(&self) -> u32 {
        let mut m = 0u32;
        for n in 0..12 {
            if self.nsacr & (1 << n) != 0 {
                m |= 3 << (2 * n);
            }
        }
        m
    }

    /// S5c: CPACR as the live view sees it (rsemu `read_word_tz`
    /// ED88 arm): Non-secure reads the NS bank gated by NSACR. The
    /// live `cpacr` field IS the current state's bank (tz_swap_cpacr
    /// exchanges it with `cpacr_ns` on transitions), so the view is
    /// a mask on the live field, never the banked copy.
    pub(crate) fn cpacr_view(&self) -> u32 {
        if crate::system::tz_active() && !crate::system::current_secure() {
            self.cpacr & self.nsacr_spread()
        } else {
            self.cpacr
        }
    }

    /// S5c: live-view SHPR word (rsemu `shpr_byte`/`read_word_tz`,
    /// MIT): from Non-secure state the banked bytes read
    /// `ns_priority` (NVIC cell), BusFault reads its Secure byte only
    /// under BFHFNMINS, DebugMon (exc 12) reads the shared byte, and
    /// every other byte reads 0. Secure (or tz off): the stored word.
    fn shpr_word(&self, sys: &System, idx: usize, ns: bool) -> u32 {
        if !ns {
            return self.shpr[idx];
        }
        let first = 4 + idx * 4;
        let mut v = 0u32;
        for k in 0..4 {
            let n = first + k;
            let byte = match n {
                4 | 6 | 11 | 14 | 15 => {
                    Self::nvic_cell(sys, self.core2).borrow().ns_priority_byte(n as u32)
                }
                12 => ((self.shpr_ns[idx] >> (8 * k)) & 0xFF) as u8,
                5 if self.bfhfnmins() => ((self.shpr[idx] >> (8 * k)) & 0xFF) as u8,
                _ => 0,
            };
            v |= (byte as u32) << (8 * k);
        }
        v
    }

    /// S5c: priority byte of exception `n` for the given instance
    /// (Secure instances from `shpr`, Non-secure banked from the NVIC
    /// cell's `ns_priority`, non-banked from the shared words). The
    /// CPU's selection reads through here so both instances arbitrate
    /// correctly whichever state is live.
    pub fn shpr_byte_inst(&self, sys: &System, exc_num: u32, ns_inst: bool) -> u8 {
        if ns_inst && crate::peripherals::nvic::Nvic::is_banked_exc(exc_num as i32 - 16) {
            return Self::nvic_cell(sys, self.core2).borrow().ns_priority_byte(exc_num);
        }
        if exc_num < 4 || exc_num > 15 {
            return 0;
        }
        let idx = ((exc_num - 4) / 4) as usize;
        let shift = 8 * ((exc_num - 4) % 4);
        let word = if ns_inst { self.shpr_ns[idx] } else { self.shpr[idx] };
        // Non-banked system exceptions share the Secure byte (BusFault
        // under BFHFNMINS, DebugMon always): map their NS-instance
        // query onto the Secure word when no NS byte was stored.
        let word = if ns_inst && word == 0 && !crate::peripherals::nvic::Nvic::is_banked_exc(exc_num as i32 - 16) {
            self.shpr[idx]
        } else {
            word
        };
        ((word >> shift) & 0xFF) as u8
    }

    /// S5c: the live SHCSR word with banked pend/active bits composed
    /// from the NVIC cell's per-instance masks (rsemu `shcsr_view`):
    /// enables come from the live instance's stored word; MemManage/
    /// UsageFault/SVCall/PendSV/SysTick active+pending bits read the
    /// live state's instance. BusFault/NMI/SecureFault/DebugMon bits
    /// stay on the stored bits (single instances, as before).
    fn shcsr_view(&self, sys: &System, ns: bool) -> u32 {
        let mut v = if ns { self.shcsr_ns } else { self.shcsr };
        let tz = crate::system::tz_active();
        // Banked ACTIVE bits (0/3/7/10/11) compose from the NVIC
        // cell's masks in every mode (S5c moved their storage there;
        // tz off reads the Secure instance). Banked PEND bits
        // (12/13/15/21) compose only under TrustZone — with tz off
        // they keep the pre-S5c stored-word behavior.
        v &= !((1 << 0) | (1 << 3) | (1 << 7) | (1 << 10) | (1 << 11));
        if tz {
            v &= !((1 << 12) | (1 << 13) | (1 << 15) | (1 << 21));
        }
        if ns {
            // Secure-only bits hidden from NS (rsemu shcsr_view).
            v &= !((1 << 19) | (1 << 20));
            // BUSFAULTENA is a single shared storage (the Secure
            // word in this tree; rsemu keeps it unbanked): the NS
            // view shows it only under BFHFNMINS.
            if self.bfhfnmins() {
                let secure_bit17 = self.shcsr & (1 << 17);
                v = (v & !(1 << 17)) | secure_bit17;
            } else {
                v &= !(1 << 17);
            }
        }
        let nvic = Self::nvic_cell(sys, self.core2).borrow();
        let banked_bits: [(i32, u32, u32); 5] = [
            (-12, 1 << 0, 1 << 13),  // MemManage act/pend
            (-10, 1 << 3, 1 << 12),  // UsageFault act/pend
            (-5, 1 << 7, 1 << 15),   // SVCall act/pend
            (-2, 1 << 10, 0),        // PendSV act (pend via ICSR)
            (-1, 1 << 11, 0),        // SysTick act (pend via ICSR)
        ];
        for (irq, act, pend) in banked_bits {
            if nvic.is_active_inst(irq, ns) {
                v |= act;
            }
            if tz && pend != 0 && nvic.irq_pending_inst(irq, ns) {
                v |= pend;
            }
        }
        if tz && !ns && nvic.irq_pending_inst(-13, false) {
            v |= 1 << 21; // HARDFAULTPND (Secure instance)
        }
        if tz && ns && nvic.irq_pending_inst(-13, true) {
            v |= 1 << 21; // HARDFAULTPND (Non-secure instance)
        }
        v
    }

    /// S5c: instance enable bit of SHCSR (MEMFAULTENA bit16 /
    /// USGFAULTENA bit18) for arbitration's `enabled_for` gate.
    pub fn shcsr_enable_inst(&self, bit: u32, ns_inst: bool) -> bool {
        let word = if ns_inst { self.shcsr_ns } else { self.shcsr };
        word & (1 << bit) != 0
    }

    /// S5c: CPACR write as the live view sees it (rsemu ED88 write
    /// arm): from Non-secure state only the NSACR-spread fields of
    /// the NS bank are writable; Secure writes the Secure bank.
    fn write_cpacr(&mut self, value: u32) {
        if crate::system::tz_active() && !crate::system::current_secure() {
            // Live field is the NS bank (see cpacr_view).
            let writable = 0x00F0_0000 & self.nsacr_spread();
            self.cpacr = (self.cpacr & !writable) | (value & writable);
        } else {
            self.cpacr = value & 0x00F0_0000;
        }
    }

    /// S5c: SHPR write as the live view sees it (rsemu ED18-ED20
    /// write arm): banked bytes go to `ns_priority` from NS state,
    /// DebugMon (exc12) to the shared NS word, BusFault (exc5) to
    /// the Secure word only under BFHFNMINS; Secure writes as before.
    fn write_shpr(&mut self, sys: &System, idx: usize, value: u32) {
        if !(crate::system::tz_active() && !crate::system::current_secure()) {
            self.shpr[idx] = value & 0xF0F0_F0F0;
            return;
        }
        let first = 4 + idx * 4;
        for k in 0..4 {
            let n = first + k;
            let byte = ((value >> (8 * k)) & 0xF0) as u8;
            match n {
                4 | 6 | 11 | 14 | 15 => {
                    Self::nvic_cell(sys, self.core2).borrow_mut().set_ns_priority(n as u32, byte);
                }
                12 => {
                    let shift = 8 * k;
                    self.shpr_ns[idx] = (self.shpr_ns[idx] & !(0xFF << shift)) | ((byte as u32) << shift);
                }
                5 if self.bfhfnmins() => {
                    let shift = 8 * k;
                    self.shpr[idx] = (self.shpr[idx] & !(0xFF << shift)) | ((byte as u32) << shift);
                }
                _ => {}
            }
        }
    }

    /// S5c: SHCSR write as the live view sees it (rsemu ED24 write
    /// arm): enables store into the live instance's word; the
    /// banked active/pending bit positions drive the NVIC cell's
    /// per-instance masks (this is also how the CPU core's
    /// set/clear_shcsr_active RMW lands). BusFault active/pend and
    /// DebugMon active stay stored bits (single instances).
    fn write_shcsr(&mut self, sys: &System, value: u32) {
        let ns = crate::system::tz_active() && !crate::system::current_secure();
        if ns {
            self.shcsr_ns = value & 0x000F_FFFF;
            // BUSFAULTENA shared storage (see shcsr_view): an NS
            // write under BFHFNMINS updates the canonical Secure word.
            if self.bfhfnmins() {
                if value & (1 << 17) != 0 {
                    self.shcsr |= 1 << 17;
                } else {
                    self.shcsr &= !(1 << 17);
                }
            }
        } else {
            self.shcsr = value & 0x000F_FFFF;
        }
        // Active drives run in every mode (shcsr_view composes them
        // from the masks unconditionally); pending drives only under
        // TrustZone (tz-off SHCSR pend bits keep stored-word law).
        let on = |bit: u32| value & (1 << bit) != 0;
        let mut nvic = Self::nvic_cell(sys, self.core2).borrow_mut();
        nvic.activate_inst(-12, ns, on(0));
        nvic.activate_inst(-10, ns, on(3));
        nvic.activate_inst(-5, ns, on(7));
        nvic.activate_inst(-2, ns, on(10));
        nvic.activate_inst(-1, ns, on(11));
        if crate::system::tz_active() {
            nvic.pend_inst(-10, ns, on(12));
            nvic.pend_inst(-12, ns, on(13));
            nvic.pend_inst(-5, ns, on(15));
            nvic.pend_inst(-13, ns, on(21));
        }
    }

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
            // PRIGROUP always writable; the Secure-state AIRCR bits
            // (PRIS bit14, BFHFNMINS bit13, SYSRESETREQS bit3 — rsemu
            // `tz::aircr`) store only under the TrustZone tier, so the
            // pre-S4 readback law is bit-identical with the tier off.
            let secure_bits = if crate::system::tz_active() { 0x6108 } else { 0 };
            self.aircr = (0xFA05 << 16) | (value & (0x0000_0F00 | secure_bits));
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
        // VECTACTIVE[8:0] (and VECTPENDING[21:12]/ISRPENDING[22]) are
        // read-only live-composed fields: a guest RMW (`SCB->ICSR |=
        // PENDSVSET`, Zephyr exc_exit) writes the readback value back
        // including the then-active exception number — storing those
        // bits OR-accumulates them into every later read (BusFault 5
        // read back as 83|15|5=95 → Zephyr "Spurious interrupt IRQ79").
        // Never store them; clear any stale stored low fields too.
        self.icsr = (self.icsr & 0xE01F_FFFF & !0x7F_FFFF) | (value & 0x1FE0_0000);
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
                0 => self.cpacr_view(),
                _ => 0,
            };
        }
        let ns_live = crate::system::tz_active() && !crate::system::current_secure();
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
                // Stored low fields (VECTACTIVE/VECTPENDING/ISRPENDING)
                // are RO on silicon and live-composed below — mask them
                // out of the stored base so stale bits can never OR in.
                let mut v = (self.icsr & 0xE01F_FFFF) & !(1 << 11) & !0x7F_FFFF;
                // S5c: VECTPENDING is the live security view's vector
                // (banked instances of the live state + its external
                // IRQs); tz off keeps the single-instance read.
                let pend_vec = Self::nvic_cell(_sys, self.core2).borrow()
                    .get_pending_vector_inst(ns_live);
                v |= (pend_vec & 0x3FF) << 12; // VECTPENDING[21:12]
                if pend_vec != 0 {
                    v |= 1 << 22; // ISRPENDING
                }
                // RETTOBASE[11]: 1 iff an exception is active and it is
                // the only active one (external IABR bits + SHCSR system
                // active bits 0,1,3,7,10,11). HardFault/NMI active state
                // lives outside both (HFSR), so a sole-active read there
                // has total 0 — covered by the <= 1 arm.
                if crate::system::current_ipsr() != 0 {
                    let ext = Self::nvic_cell(_sys, self.core2).borrow().active_count();
                    // S5c: RETTOBASE counts the live view's composed
                    // SHCSR active bits (per-instance) under tz.
                    let sysact = (self.shcsr_view(_sys, ns_live) & 0xC8B).count_ones();
                    if ext + sysact <= 1 {
                        v |= 1 << 11;
                    }
                }
                v |= crate::system::current_ipsr() & 0x1FF;
                // S5c: SET-pending bits read the LIVE state's instance.
                if Self::nvic_cell(_sys, self.core2).borrow().irq_pending_inst(-2, ns_live) {
                    v |= 1 << 28; // PENDSVSET live
                }
                if Self::nvic_cell(_sys, self.core2).borrow().irq_pending_inst(-1, ns_live) {
                    v |= 1 << 26; // SYSTICKSET live
                }
                v
            }
            0x08 => self.vtor,
            0x0C => {
                // S4 NS view (rsemu read_word_tz): Non-secure state sees
                // PRIGROUP + BFHFNMINS only (PRIS/SYSRESETREQS are Secure).
                if crate::system::tz_active() && !crate::system::current_secure() {
                    self.aircr & (0xFFFF_0000 | 0x0F00 | (1 << 13))
                } else {
                    self.aircr
                }
            }
            0x10 => self.scr,
            // ARMv8-M: NONBASETHRDENA (bit 0) and STKALIGN (bit 9) are
            // RES1 (Cortex-M33 TRM reset CCR = 0x201) — compose them on
            // read while v8m mode is active.
            0x14 => self.ccr | if crate::system::v8m_active() { 0x201 } else { 0 },
            // S5c: SHPR reads compose the live security view.
            0x18 => self.shpr_word(_sys, 0, ns_live),
            0x1C => self.shpr_word(_sys, 1, ns_live),
            0x20 => self.shpr_word(_sys, 2, ns_live),
            0x24 => {
                // S5c: full per-instance view (rsemu `shcsr_view`); tz
                // off keeps the S4 stored-word read plus the live
                // SECUREFAULTPND (bit 20) — now composed inside the
                // view helper for the Secure instance.
                let mut v = self.shcsr_view(_sys, ns_live);
                if crate::system::tz_active() && crate::system::current_secure()
                    && Self::nvic_cell(_sys, self.core2).borrow().irq_pending(-9)
                {
                    v |= 1 << 20;
                }
                v
            }
            0x28 => self.cfsr,
            0x2C => self.hfsr,
            0x30 => self.dfsr,
            0x34 => self.mmfar,
            0x38 => self.bfar,
            0x3C => self.afsr,
            // 0x40-0x84 reserved
            0x88 => self.cpacr_view(),
            // S5c NSACR: Secure-readable, RAZ from NS (and with tz off,
            // the pre-existing no-arm RAZ behavior).
            0x8C => if crate::system::tz_active() && crate::system::current_secure() {
                self.nsacr
            } else {
                0
            },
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
                self.write_cpacr(value);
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
            // SHPR priority bytes: top nibble only (same 4-bit NVIC
            // implementation as IPR — see nvic.rs). S5c: live-view
            // routing (NS bytes to ns_priority/shared NS word).
            0x18 => self.write_shpr(sys, 0, value),
            0x1C => self.write_shpr(sys, 1, value),
            0x20 => self.write_shpr(sys, 2, value),
            // Bit 19 (SECUREFAULTENA) joins the writable set under the
            // TrustZone tier; the pre-S4 mask law holds with it off
            // (bit 19 stored-but-inert: nothing reads it without tz).
            // S5c: instance-routed store + banked act/pend drives.
            0x24 => self.write_shcsr(sys, value),
            0x28 => self.cfsr = value & 0xFFFF_FFFF,
            0x2C => self.hfsr = value & 0x7FFF,
            0x30 => self.dfsr = value & 0xFFFF,
            0x34 => self.mmfar = value,
            0x38 => self.bfar = value,
            0x3C => self.afsr = value,
            0x88 => self.write_cpacr(value),
            // S5c NSACR: Secure-writable under the TrustZone tier.
            0x8C => {
                if crate::system::tz_active() && crate::system::current_secure() {
                    self.nsacr = value & 0x0C00;
                }
            }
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

    // ICSR live composition: VECTPENDING sits at bits [21:12] with
    // ISRPENDING (bit22), and RETTOBASE (bit11) reads 1 iff an exception
    // is active and it is the only one (ChibiOS's ARMCM4 IRQ epilogue
    // gates its reschedule check on RETTOBASE; ArduPilot's TIM5 alarm
    // handler never rescheduled with it stuck at 0).
    #[test]
    fn icsr_rettobase_and_vectpending_compose() {
        let sys = test_dummy_system();
        let mut scb = Scb::default();
        crate::system::set_current_ipsr(0); // thread mode (global shared across tests)
        // Enable IRQ51 (ISER1 word at slot offset 0x04) and pend it.
        sys.p.nvic.borrow_mut().write(&sys, 0x04, 1 << 19);
        sys.p.nvic.borrow_mut().set_intr_pending(51);
        let v = scb.read(&sys, 0x04);
        assert_eq!((v >> 12) & 0x3FF, 67, "VECTPENDING=exc67 at bits[21:12]");
        assert_ne!(v & (1 << 22), 0, "ISRPENDING set");
        assert_eq!(v & (1 << 11), 0, "RETTOBASE=0 in thread mode");
        // Enter IRQ50 as the sole active exception: RETTOBASE=1.
        sys.p.nvic.borrow_mut().write(&sys, 0x04, 1 << 18);
        sys.p.nvic.borrow_mut().set_intr_pending(50);
        sys.p.nvic.borrow_mut().take_pending_irq(50);
        crate::system::set_current_ipsr(66);
        let v = scb.read(&sys, 0x04);
        assert_eq!(v & 0x1FF, 66, "VECTACTIVE=66");
        assert_ne!(v & (1 << 11), 0, "RETTOBASE=1 sole active");
        // Nest IRQ51: RETTOBASE drops while two exceptions are active.
        sys.p.nvic.borrow_mut().take_pending_irq(51);
        crate::system::set_current_ipsr(67);
        let v = scb.read(&sys, 0x04);
        assert_eq!(v & (1 << 11), 0, "RETTOBASE=0 nested");
        sys.p.nvic.borrow_mut().clear_active(50);
        sys.p.nvic.borrow_mut().clear_active(51);
        crate::system::set_current_ipsr(0);
    }

    // ICSR VECTACTIVE is read-only: Zephyr's `SCB->ICSR |= PENDSVSET`
    // RMW (exc_exit.c) inside handlers wrote the then-active exception
    // number back; storing+OR-accumulating it made a later BusFault
    // (exc 5) read VECTACTIVE=83|15|5=95, so Zephyr reported a
    // spurious IRQ79 (nucleo_f746zg cdc_acm serial-string fetch).
    // Writes must never store the RO low fields; reads compose live.
    #[test]
    fn icsr_vectactive_ignores_rmw_writeback() {
        let sys = test_dummy_system();
        let mut scb = Scb::default();
        crate::system::set_current_ipsr(0);
        // RMW inside IRQ67 handler (exc 83): readback | PENDSVSET.
        crate::system::set_current_ipsr(83);
        let v = scb.read(&sys, 0x04);
        assert_eq!(v & 0x1FF, 83, "live VECTACTIVE in handler");
        scb.write(&sys, 0x04, v | (1 << 28));
        // RMW inside SysTick handler (exc 15).
        crate::system::set_current_ipsr(15);
        let v = scb.read(&sys, 0x04);
        scb.write(&sys, 0x04, v | (1 << 28));
        // BusFault taken (exc 5): readback must be exactly 5, not 95.
        crate::system::set_current_ipsr(5);
        let v = scb.read(&sys, 0x04);
        assert_eq!(v & 0x1FF, 5, "VECTACTIVE is live-only, RMW-proof");
        // A direct write of garbage low bits is ignored the same way.
        scb.write(&sys, 0x04, 0x1FF);
        let v = scb.read(&sys, 0x04);
        assert_eq!(v & 0x1FF, 5, "writeback low bits never stored");
        crate::system::set_current_ipsr(0);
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
