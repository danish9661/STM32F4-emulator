use crate::system::{System, INSTRUCTION_COUNT};
use std::sync::atomic::Ordering;
use super::Peripheral;

pub struct SysTick {
    csr: u32,
    rvr: u32,
    /// Last VAL value materialized while enabled (also the frozen value
    /// read back while disabled — silicon holds the counter stopped).
    cvr: u32,
    calib: u32,
    /// TrustZone (S4): the other security state's CSR/RVR/CVR (a part
    /// with the extension has two SysTick timers — rsemu SysBank).
    bank_csr: u32,
    bank_rvr: u32,
    bank_cvr: u32,
    /// Dual-core phase 2 (WB55): this instance serves CPU2. The fire
    /// state (period/last-reload/COUNTFLAG) lives in the NVIC struct,
    /// so this flag selects `nvic2` vs `nvic` for every arm below —
    /// each core's SysTick pends its own NVIC. The register file
    /// (csr/rvr/cvr) is per-instance state.
    core2: bool,
}

/// Live down-counter value for a given reload + last-reload stamp:
/// `LOAD - phase`, phase = instructions since the last reload modulo
/// (LOAD + 1). At the reload instant phase == 0 and VAL == LOAD; at
/// phase == LOAD the counter sits at 0 (COUNTFLAG territory) and the
/// next instruction fires + reloads. The NVIC fire path resets its
/// stamp at the fire, so in practice phases stay within one period;
/// the modulo only matters when ticks were dropped (large tick_n
/// jumps with delivery off — maybe_set fires once and re-stamps).
fn val_at(rvr: u32, last_reload: u64, now: u64) -> u32 {
    if rvr == 0 {
        return 0;
    }
    let elapsed = now.wrapping_sub(last_reload);
    let phase = elapsed % (rvr as u64 + 1);
    rvr - phase as u32
}

impl Default for SysTick {
    fn default() -> Self {
        Self { csr: 0, rvr: 0, cvr: 0, calib: 0, bank_csr: 0, bank_rvr: 0, bank_cvr: 0, core2: false }
    }
}

impl SysTick {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "SysTick" || name == "STK" {
            Some(Box::new(Self { csr: 0, rvr: 0, cvr: 0, calib: 0, bank_csr: 0, bank_rvr: 0, bank_cvr: 0, core2: false }))
        } else {
            None
        }
    }

    /// CPU2's SysTick instance (dual-core phase 2).
    pub fn for_core2() -> Self {
        Self { csr: 0, rvr: 0, cvr: 0, calib: 0, bank_csr: 0, bank_rvr: 0, bank_cvr: 0, core2: true }
    }

    /// S4: exchange the live register file with the banked copy.
    pub fn tz_swap_regs(&mut self) {
        std::mem::swap(&mut self.csr, &mut self.bank_csr);
        std::mem::swap(&mut self.rvr, &mut self.bank_rvr);
        std::mem::swap(&mut self.cvr, &mut self.bank_cvr);
    }

    /// This instance's NVIC cell (fire state lives there).
    fn nvic_cell<'a>(sys: &'a System, core2: bool) -> &'a std::cell::RefCell<crate::peripherals::nvic::Nvic> {
        if core2 { &sys.p.nvic2 } else { &sys.p.nvic }
    }

    fn now() -> u64 {
        INSTRUCTION_COUNT.load(Ordering::Relaxed)
    }
}

impl Peripheral for SysTick {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => {
                // COUNTFLAG (bit 16): set by the NVIC fire path when the
                // counter reaches 0, or live here when the phase sits at
                // LOAD (counter at 0) but the model tick has not fired
                // yet (mid-step reads). Read-to-clear (silicon); the
                // cleared-at stamp stops the live derivation from
                // re-setting it on a same-count re-read.
                let now = Self::now();
                let (flag, last, cleared_at) = {
                    let n = Self::nvic_cell(sys, self.core2).borrow();
                    (n.systick_countflag, n.last_systick_trigger, n.systick_cf_cleared_at)
                };
                let phase_hit = if self.csr & 1 != 0 && self.rvr != 0 {
                    let elapsed = now.wrapping_sub(last);
                    elapsed % (self.rvr as u64 + 1) == self.rvr as u64
                } else {
                    false
                };
                let show = (flag || phase_hit) && cleared_at != now;
                if show {
                    let mut n = Self::nvic_cell(sys, self.core2).borrow_mut();
                    n.systick_countflag = false;
                    n.systick_cf_cleared_at = now;
                }
                (self.csr & 0x7) | ((show as u32) << 16)
            }
            0x04 => self.rvr,
            0x08 => {
                if self.csr & 1 != 0 {
                    let last = Self::nvic_cell(sys, self.core2).borrow().last_systick_trigger;
                    self.cvr = val_at(self.rvr, last, Self::now());
                }
                self.cvr
            }
            0x0C => self.calib,
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                let was_enabled = self.csr & 1 != 0;
                let enabled = value & 1 != 0;
                if was_enabled && !enabled {
                    // Freeze the counter at its live value (silicon:
                    // disabling stops the down-count where it stands).
                    let last = Self::nvic_cell(sys, self.core2).borrow().last_systick_trigger;
                    self.cvr = val_at(self.rvr, last, Self::now());
                }
                self.csr = value & 0x7;
                let mut nvic = Self::nvic_cell(sys, self.core2).borrow_mut();
                nvic.systick_tickint = value & (1 << 1) != 0;
                if enabled {
                    // LOAD=0 included: silicon loads 0 and fires every
                    // cycle — arming period 0 (not None) is the faithful
                    // posture (see the RVR arm and the LOAD=0 pins).
                    nvic.systick_period = Some(self.rvr);
                    if !was_enabled {
                        // 0->1 enable: silicon loads the counter from
                        // LOAD; without re-stamping, a stale `last`
                        // from a previous run fires a spurious tick on
                        // the first model check.
                        nvic.last_systick_trigger = Self::now();
                    }
                } else {
                    nvic.systick_period = None;
                }
            }
            0x04 => {
                let old_rvr = self.rvr;
                self.rvr = value & 0x00FF_FFFF;
                if self.csr & 1 != 0 {
                    // Silicon LOAD is live: the fire period is the LOAD
                    // field itself, so a rewrite while enabled changes
                    // the period at the next reload (Zephyr tickless
                    // writes LOAD+VAL with no CTRL rewrite; latching the
                    // period only at CSR writes left NVIC firing at the
                    // stale period while VAL composed against the new
                    // LOAD — phase-locked elapsed() in the f072rb idle
                    // poll). Re-base the stamp so the running counter
                    // value survives: VAL_live under the old LOAD becomes
                    // the phase under the new one. VAL_live > new LOAD
                    // (shrink corner) snaps to the new LOAD — a stamp
                    // model cannot represent VAL > LOAD; silicon counts
                    // down from VAL_live without reloading first.
                    let mut nvic = Self::nvic_cell(sys, self.core2).borrow_mut();
                    let now = Self::now();
                    let val_live = val_at(old_rvr, nvic.last_systick_trigger, now);
                    if self.rvr == 0 {
                        // LOAD is only the reload value: the running
                        // counter continues from val_live to 0, fires,
                        // then reloads 0 and fires every cycle until
                        // reprogrammed. Klipper's timer_set_diff relies
                        // on this (LOAD=diff; VAL=0; LOAD=0) — setting
                        // period None here left SysTick dead forever,
                        // turning a guest lost-wake window into a
                        // permanent wedge (Klipper identify, 2026-12-15).
                        // Stamp model: period 0 with the stamp pushed
                        // val_live into the future, so the saturating
                        // delta stays 0 until the preserved countdown
                        // expires, then fires every cycle. (VAL reads 0
                        // during the transient via val_at(0) — a
                        // pre-existing simplification; no known guest
                        // reads VAL in this window.)
                        nvic.systick_period = Some(0);
                        nvic.last_systick_trigger = now.wrapping_add(val_live as u64);
                    } else {
                        nvic.systick_period = Some(self.rvr);
                        nvic.last_systick_trigger = if val_live <= self.rvr {
                            now.wrapping_sub((self.rvr - val_live) as u64)
                        } else {
                            now
                        };
                    }
                }
            }
            0x08 => {
                // Any write reloads the counter (VAL reads LOAD next)
                // and clears COUNTFLAG.
                self.cvr = self.rvr;
                let mut nvic = Self::nvic_cell(sys, self.core2).borrow_mut();
                nvic.last_systick_trigger = Self::now();
                nvic.systick_countflag = false;
            }
            0x0C => {}
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    fn setup(rvr: u32) -> ::std::rc::Rc<crate::system::System> {
        let sys = test_dummy_system();
        sys.p.write(&sys, 0xE000_E014, 4, rvr); // RVR
        sys.p.write(&sys, 0xE000_E010, 4, 0x7); // CSR: ENABLE|TICKINT|CLKSOURCE
        sys
    }

    fn advance(n: u64) {
        INSTRUCTION_COUNT.fetch_add(n, Ordering::Relaxed);
    }

    // NOTE: INSTRUCTION_COUNT is process-global; these pins assume the
    // single-threaded battery (`--test-threads=1`, the repo convention
    // for clock-sensitive pins). Elapsed assertions are computed from
    // stamps taken inside the test, never from absolute counts.
    #[test]
    fn val_counts_down_from_load() {
        let sys = setup(999);
        // Enable stamped `last`; a VAL write re-stamps to the same
        // instruction quantum, so VAL reads back LOAD exactly.
        sys.p.write(&sys, 0xE000_E018, 4, 0);
        assert_eq!(sys.p.read(&sys, 0xE000_E018, 4), 999);
        advance(250);
        assert_eq!(sys.p.read(&sys, 0xE000_E018, 4), 749);
        advance(749);
        assert_eq!(sys.p.read(&sys, 0xE000_E018, 4), 0);
    }

    #[test]
    fn val_write_reloads_and_clears_countflag() {
        let sys = setup(49);
        sys.p.write(&sys, 0xE000_E018, 4, 0);
        advance(49); // counter at 0: COUNTFLAG territory
        sys.p.write(&sys, 0xE000_E018, 4, 0xDEAD); // any write reloads
        assert_eq!(sys.p.read(&sys, 0xE000_E018, 4), 49);
        let csr = sys.p.read(&sys, 0xE000_E010, 4);
        assert_eq!(csr & 0x10000, 0, "VAL write cleared COUNTFLAG");
    }

    #[test]
    fn val_wraps_at_period() {
        let sys = setup(99);
        sys.p.write(&sys, 0xE000_E018, 4, 0);
        advance(100); // one full period: counter has reloaded
        assert_eq!(sys.p.read(&sys, 0xE000_E018, 4), 99);
        advance(1);
        assert_eq!(sys.p.read(&sys, 0xE000_E018, 4), 98);
    }

    #[test]
    fn csr_countflag_sets_at_zero_and_reads_clear() {
        let sys = setup(49);
        sys.p.write(&sys, 0xE000_E018, 4, 0);
        advance(49); // phase == LOAD: counter at 0
        let csr = sys.p.read(&sys, 0xE000_E010, 4);
        assert_eq!(csr & 0x10000, 0x10000, "COUNTFLAG set at zero");
        let csr2 = sys.p.read(&sys, 0xE000_E010, 4);
        assert_eq!(csr2 & 0x10000, 0, "COUNTFLAG read-to-clear");
    }

    // Silicon: with TICKINT=0 the counter wraps and COUNTFLAG sets,
    // but the exception never pends (TF-M BL2 polls VAL with
    // TICKINT clear and hung in its weak SysTick stub when the model
    // pended unconditionally). Found by the TF-M probe, 2026-12-14.
    #[test]
    fn tickint_zero_wraps_without_pending() {
        let sys = test_dummy_system();
        sys.p.write(&sys, 0xE000_E014, 4, 99); // RVR
        sys.p.write(&sys, 0xE000_E010, 4, 0x5); // CSR: ENABLE|CLKSOURCE, TICKINT=0
        advance(250); // 2.5 periods
        sys.p.nvic.borrow_mut().maybe_set_systick_intr_pending();
        {
            let n = sys.p.nvic.borrow();
            assert!(!n.irq_pending(crate::peripherals::nvic::irq::SYSTICK),
                "no pend with TICKINT=0");
            assert!(n.systick_countflag, "COUNTFLAG still sets on wrap");
        }
        // TICKINT on: the next wrap pends.
        sys.p.write(&sys, 0xE000_E010, 4, 0x7);
        advance(100);
        sys.p.nvic.borrow_mut().maybe_set_systick_intr_pending();
        assert!(sys.p.nvic.borrow()
            .irq_pending(crate::peripherals::nvic::irq::SYSTICK), "pends once TICKINT=1");
    }

    /// Silicon LOAD is live: rewriting RVR while ENABLE=1 (Zephyr's
    /// tickless `sys_clock_set_period` shape: read VAL, write LOAD,
    /// write VAL — no CTRL rewrite) changes the fire period at the next
    /// reload and does NOT snap the running counter. The NVIC period
    /// latch must follow RVR, and the stamp must be re-based so the
    /// live VAL survives the rewrite. Pre-fix the period stayed at the
    /// CSR-write value (4799 in the f072rb trace while RVR read
    /// 0xffe87f), VAL phase-locked under WFI fast-forward, and Zephyr's
    /// elapsed() never advanced.
    #[test]
    fn rvr_write_while_enabled_updates_period_and_preserves_val() {
        let sys = setup(49);
        sys.p.write(&sys, 0xE000_E018, 4, 0); // VAL write: restamp
        advance(25);
        assert_eq!(sys.p.read(&sys, 0xE000_E018, 4), 24, "VAL=24 at LOAD=49 phase 25");
        sys.p.write(&sys, 0xE000_E014, 4, 99); // LOAD rewrite while enabled
        assert_eq!(sys.p.read(&sys, 0xE000_E018, 4), 24,
            "LOAD rewrite preserves live VAL (counter continuity)");
        advance(24);
        assert_eq!(sys.p.read(&sys, 0xE000_E018, 4), 0, "counter reaches 0 under new LOAD");
        advance(1); // wrap at the new period boundary
        sys.p.nvic.borrow_mut().maybe_set_systick_intr_pending();
        assert!(sys.p.nvic.borrow()
            .irq_pending(crate::peripherals::nvic::irq::SYSTICK),
            "fires at the NEW period (100 cycles), not the old 50");
        assert_eq!(sys.p.read(&sys, 0xE000_E018, 4), 99, "reloaded from new LOAD");
    }

    #[test]
    fn disabled_val_holds_and_enable_restamps() {
        let sys = setup(999);
        sys.p.write(&sys, 0xE000_E018, 4, 0);
        advance(100);
        sys.p.write(&sys, 0xE000_E010, 4, 0x6); // ENABLE=0
        let frozen = sys.p.read(&sys, 0xE000_E018, 4);
        assert_eq!(frozen, 899);
        advance(5000);
        assert_eq!(sys.p.read(&sys, 0xE000_E018, 4), 899, "disabled: frozen");
        // Re-enable must re-stamp (no spurious immediate fire / wrap):
        // VAL restarts from LOAD, not from the stale phase.
        sys.p.write(&sys, 0xE000_E010, 4, 0x7);
        assert_eq!(sys.p.read(&sys, 0xE000_E018, 4), 999);
    }

    /// Klipper timer_set_diff law (found by the Klipper identify wedge,
    /// 2026-12-15): LOAD=diff; VAL=0; LOAD=0. Silicon: LOAD is only the
    /// reload value — the running counter continues from VAL (diff) to
    /// 0, fires, then reloads 0 and fires every cycle until the handler
    /// reprograms. Pre-fix the LOAD=0 write set systick_period=None, so
    /// SysTick could never fire again; a guest RX wakeup landing in the
    /// cpsie->WFI window then slept forever (no SysTick wake) instead of
    /// the silicon-bounded delay to the next timer fire.
    #[test]
    fn load_zero_continues_countdown_then_fires_every_cycle() {
        let sys = setup(999);
        sys.p.write(&sys, 0xE000_E014, 4, 5000); // LOAD=diff (live rebase)
        sys.p.write(&sys, 0xE000_E018, 4, 0); // VAL=0: reloads diff, restamps
        advance(100); // counter at 4900
        sys.p.write(&sys, 0xE000_E014, 4, 0); // LOAD=0 (Klipper's third store)
        {
            let n = sys.p.nvic.borrow();
            assert_eq!(n.systick_period, Some(0), "LOAD=0 arms reload-0, not unarmed");
            assert_eq!(n.systick_next_delta(), Some(4901), "first fire at VAL point");
        }
        sys.p.nvic.borrow_mut().maybe_set_systick_intr_pending();
        assert!(!sys.p.nvic.borrow().irq_pending(crate::peripherals::nvic::irq::SYSTICK),
            "no early fire while counting down");
        advance(4900); // counter reaches 0 (VAL territory, fire next cycle)
        sys.p.nvic.borrow_mut().maybe_set_systick_intr_pending();
        assert!(!sys.p.nvic.borrow().irq_pending(crate::peripherals::nvic::irq::SYSTICK),
            "no fire at exactly VAL==0 delta");
        advance(1);
        sys.p.nvic.borrow_mut().maybe_set_systick_intr_pending();
        assert!(sys.p.nvic.borrow().irq_pending(crate::peripherals::nvic::irq::SYSTICK),
            "fires when the preserved countdown expires");
        // Reload 0: fires again on the very next cycle (silicon).
        sys.p.nvic.borrow_mut().clear_pending(crate::peripherals::nvic::irq::SYSTICK);
        advance(1);
        sys.p.nvic.borrow_mut().maybe_set_systick_intr_pending();
        assert!(sys.p.nvic.borrow().irq_pending(crate::peripherals::nvic::irq::SYSTICK),
            "reload-0 fires every cycle");
    }

    /// Enabling SysTick with LOAD=0: silicon loads 0 and fires every
    /// cycle (COUNTFLAG + pend with TICKINT) — it must not leave the
    /// timer unarmed (period None) forever.
    #[test]
    fn enable_with_load_zero_fires_every_cycle() {
        let sys = test_dummy_system();
        sys.p.write(&sys, 0xE000_E010, 4, 0x7); // CSR: ENABLE|TICKINT|CLKSOURCE, RVR=0
        assert_eq!(sys.p.nvic.borrow().systick_period, Some(0), "enable+LOAD0 arms period 0");
        advance(1);
        sys.p.nvic.borrow_mut().maybe_set_systick_intr_pending();
        assert!(sys.p.nvic.borrow().irq_pending(crate::peripherals::nvic::irq::SYSTICK),
            "LOAD=0 pends after one cycle");
    }

    /// Dual-core phase 2 pin: CPU2's SysTick register file + fire state
    /// are independent — programming under `current_core()==1` arms
    /// nvic2 only (period latched there, SysTick pends there after one
    /// period), while CPU1's nvic stays unarmed; CPU2's RVR readback
    /// does not appear in CPU1's register file.
    #[test]
    fn core2_systick_arms_nvic2_only() {
        let sys = crate::system::test_dummy_system();
        crate::system::set_current_core(1);
        sys.p.write(&sys, 0xE000_E014, 4, 99); // RVR2
        sys.p.write(&sys, 0xE000_E010, 4, 0x7); // CSR2: ENABLE|TICKINT|CLKSOURCE
        assert_eq!(sys.p.nvic2.borrow().systick_period, Some(99), "nvic2 armed");
        assert_eq!(sys.p.nvic.borrow().systick_period, None, "CPU1 nvic armed by CPU2 write");
        assert_eq!(sys.p.read(&sys, 0xE000_E014, 4), 99, "CPU2 RVR readback");
        // One period later the SysTick exception pends on nvic2 only.
        advance(100);
        sys.p.nvic2.borrow_mut().maybe_set_systick_intr_pending();
        assert!(sys.p.nvic2.borrow().irq_pending(crate::peripherals::nvic::irq::SYSTICK),
            "SysTick pended on nvic2");
        assert!(!sys.p.nvic.borrow().irq_pending(crate::peripherals::nvic::irq::SYSTICK),
            "SysTick leaked to CPU1 nvic");
        // CPU1 register file untouched.
        crate::system::set_current_core(0);
        assert_eq!(sys.p.read(&sys, 0xE000_E014, 4), 0, "CPU1 RVR leaked from CPU2 write");
        crate::system::set_current_core(0);
    }
}
