use std::sync::atomic::Ordering;
use crate::system::{System, INSTRUCTION_COUNT, request_watchdog_reset};
use super::Peripheral;

pub struct Wwdg {
    cr: u32,
    cfr: u32,
    sr: u32,
    last_tick: u64,
    initialized: bool,
}

impl Wwdg {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // WWDG1/WWDG2 = H745 names for the same block (H743 SVD also
        // names its WWDG "WWDG1" — previously a benign hole there too).
        if name == "WWDG" || name == "WWDG1" || name == "WWDG2" {
            Some(Box::new(Wwdg { cr: 0x7F, cfr: 0x7F, sr: 0, last_tick: 0, initialized: false }))
        } else { None }
    }

    fn wdga_enabled(&self) -> bool { self.cr & 0x80 != 0 }
    fn prescaler(&self) -> u32 {
        match (self.cfr >> 7) & 3 { 0 => 1, 1 => 2, 2 => 4, 3 => 8, _ => 1 }
    }
    fn tick_instructions(&self) -> u64 {
        // Silicon law (RM0090): the counter clocks at PCLK1/(4096×
        // prescaler), so one tick lasts 4096×prescaler PCLK1 cycles =
        // 4096×prescaler×SYSCLK/PCLK1 instruction-clock cycles. The old
        // flat 256×prescaler expired ~64× too fast at the F407's usual
        // SYSCLK/4 PCLK1 (the WWDG twin of the IWDG LSI fix).
        (4096 * self.prescaler() as u64 * crate::system::sysclk_hz()
            / crate::system::pclk1_hz()).max(1)
    }

    fn early_wakeup(&mut self, sys: &System) {
        self.sr |= 1;
        if self.cfr & 0x200 != 0 { sys.p.nvic.borrow_mut().set_intr_pending(0); }
    }

    /// Continuous countdown driven by the virtual clock (PCLK1/4096/prescaler),
    /// independent of CPU accesses to the WWDG registers.
    /// NOTE: no WDGA gate here — on real hardware the counter runs whenever
    /// the peripheral is clocked; WDGA only gates *reset generation*. This
    /// lets firmware observe the EWIF edge with WDGA=0, reset-free (which is
    /// exactly what new_periph_test does).
    fn tick_counter(&mut self, sys: &System) {
        let now = INSTRUCTION_COUNT.load(Ordering::Relaxed);
        // Not started (no CR write yet): don't count, just track time, so a
        // default-state SR read stays 0. Starting happens in the CR-write
        // path below, WDGA or not.
        if !self.initialized { self.last_tick = now; return; }
        // DBGMCU freeze (same rule as TIM.advance): no countdown while
        // halted+frozen; re-anchor so resume doesn't burst.
        if crate::peripherals::dbgmcu::dbgmcu_frozen(sys, "WWDG") {
            self.last_tick = now;
            return;
        }
        let elapsed = now.saturating_sub(self.last_tick);
        let ticks = elapsed / self.tick_instructions();
        if ticks == 0 { return; }
        // Whole ticks only (never `= now`): carry the sub-tick remainder
        // so coarse tick_n chunks expire at the same virtual total as
        // fine ticks (IWDG twin; see iwdg.rs tick_counter).
        self.last_tick += ticks * self.tick_instructions();
        let counter = self.cr & 0x7F;
        if counter < ticks as u32 {
            // Underflow: wrap and keep counting. A reset is generated only
            // when WDGA was set (captured before overwriting CR); with WDGA
            // clear the watchdog is purely observational.
            let wdga = self.wdga_enabled();
            self.cr = 0x7F; // clear WDGA + counter; re-enabled only when firmware re-sets it
            self.early_wakeup(sys);
            if wdga {
                self.initialized = false;
                request_watchdog_reset(2);
            }
        } else {
            let new_counter = counter - ticks as u32;
            self.cr = (self.cr & !0x7F) | new_counter;
            if new_counter <= 0x3F && counter > 0x3F { self.early_wakeup(sys); }
        }
    }
}

impl Peripheral for Wwdg {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn tick(&mut self, sys: &System) { self.tick_counter(sys); }

    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr,
            0x04 => self.cfr,
            // Evaluate the countdown live: the EWIF edge can fall between the
            // enable write and the SR read inside a single emulation step,
            // before any tick() runs. Consumes the pending delta, so tick()
            // later finds nothing left to do (no double advance).
            0x08 => { self.tick_counter(sys); self.sr },
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                if value & 0x80 != 0 {
                    // Window violation: a refresh while the live counter is
                    // still above the window (counter > W) resets the MCU.
                    // The initial enable loads the counter and must not trip
                    // this; only subsequent refreshes are gated.
                    if self.initialized && (self.cr & 0x7F) > (self.cfr & 0x7F) {
                        request_watchdog_reset(2);
                    }
                }
                self.cr = value & 0xFF;
                self.last_tick = INSTRUCTION_COUNT.load(Ordering::Relaxed);
                self.initialized = true;
            }
            0x04 => self.cfr = value & 0x7FFF,
            0x08 => self.sr &= !(value & 1),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::{
        clear_watchdog_reset_flags, test_dummy_system, wwdg_reset_flag, INSTRUCTION_COUNT,
    };
    use std::sync::atomic::Ordering;

    #[test]
    fn window_violation_reset() {
        clear_watchdog_reset_flags();
        let mut boxed = Wwdg::new("WWDG").unwrap();
        let w = boxed.as_any_mut().downcast_mut::<Wwdg>().unwrap();
        let sys = test_dummy_system();
        // WDGTB=3, window W=0x50 (early-window restriction active).
        w.write(&sys, 0x04, (3u32 << 7) | 0x50);
        // Enable + reload counter to 0x7F.
        w.write(&sys, 0x00, 0x80 | 0x7F);
        // Refresh again immediately while counter (0x7F) is still above the
        // window (0x50) -> window violation -> reset requested.
        w.write(&sys, 0x00, 0x80 | 0x7F);
        assert!(wwdg_reset_flag(), "window violation must request a WWDG reset");
    }

    // Rate law pin: counter clocked from PCLK1/(4096×prescaler)
    // (RM0090 WWDG). At SYSCLK=168 MHz / PCLK1=42 MHz (PPRE1=/4) with
    // WDGTB=3 (/8): tick = 4096×8×(168/42) = 131072 SYSCLK cycles;
    // underflow from 0x7F needs 128 ticks ≈ 16.8M cycles — NOT the old
    // flat 256×prescaler rate (2048 inst/tick, expiry ~262k cycles),
    // the same class as the IWDG LSI fix (`iwdg_expires_at_lsi_rate`).
    #[test]
    fn wwdg_expires_at_pclk_rate() {
        use std::sync::Mutex;
        static WWDG_TEST_LOCK: Mutex<()> = Mutex::new(());
        let _g = WWDG_TEST_LOCK.lock().unwrap();
        clear_watchdog_reset_flags();
        crate::system::mco_publish(0, 1, 0, 1, 168_000_000);
        crate::system::pclk1_publish(42_000_000);
        let mut boxed = Wwdg::new("WWDG").unwrap();
        let w = boxed.as_any_mut().downcast_mut::<Wwdg>().unwrap();
        let sys = test_dummy_system();
        w.write(&sys, 0x04, (3u32 << 7) | 0x7F); // WDGTB=3 (/8), W=0x7F
        INSTRUCTION_COUNT.store(1_000_000, Ordering::Relaxed);
        w.write(&sys, 0x00, 0x80 | 0x7F); // enable + load 0x7F
        // 16M cycles = 122 ticks: counter 5 left, no reset yet.
        INSTRUCTION_COUNT.fetch_add(16_000_000, Ordering::Relaxed);
        w.tick(&sys);
        assert!(!wwdg_reset_flag(), "must not expire at 16M cycles (PCLK1/4096/8 law)");
        // +1M more: 7 further ticks crosses underflow (5 < 7) -> reset.
        INSTRUCTION_COUNT.fetch_add(1_000_000, Ordering::Relaxed);
        w.tick(&sys);
        assert!(wwdg_reset_flag(), "must expire by 17M cycles (~128 ticks at PCLK1/4096/8)");
        clear_watchdog_reset_flags();
        crate::system::mco_publish(0, 1, 0, 1, 0);
        crate::system::pclk1_publish(0);
        INSTRUCTION_COUNT.store(0, Ordering::Relaxed);
    }

    // Coarse-chunk twin of the IWDG pin: tick_n batching must expire at
    // the same virtual total regardless of chunk size (the pre-fix
    // `last_tick = now` discarded the remainder per call).
    #[test]
    fn wwdg_coarse_chunks_expire_at_same_virtual_total() {
        use std::sync::Mutex;
        static WWDG_TEST_LOCK2: Mutex<()> = Mutex::new(());
        let _g = WWDG_TEST_LOCK2.lock().unwrap();
        crate::system::mco_publish(0, 1, 0, 1, 16_000_000);
        crate::system::pclk1_publish(16_000_000);
        let run = |chunk: u64| -> u64 {
            clear_watchdog_reset_flags();
            let mut boxed = Wwdg::new("WWDG").unwrap();
            let w = boxed.as_any_mut().downcast_mut::<Wwdg>().unwrap();
            let sys = test_dummy_system();
            w.write(&sys, 0x04, (3u32 << 7) | 0x7F); // WDGTB=3 (/8), W=0x7F
            INSTRUCTION_COUNT.store(1_000_000, Ordering::Relaxed);
            w.write(&sys, 0x00, 0x80 | 0x7F);
            let start = INSTRUCTION_COUNT.load(Ordering::Relaxed);
            for _ in 0..10_000_000 {
                INSTRUCTION_COUNT.fetch_add(chunk, Ordering::Relaxed);
                w.tick(&sys);
                if wwdg_reset_flag() { break; }
            }
            INSTRUCTION_COUNT.load(Ordering::Relaxed) - start
        };
        let fine = run(256);
        let coarse = run(120_013);
        // tick = 4096*8 = 32768; underflow at 128 ticks = 4,194,304.
        assert!(fine >= 4_194_304 && fine < 4_194_304 + 256, "fine expiry {fine}");
        assert!(coarse >= 4_194_304 && coarse < 4_194_304 + 120_013,
            "coarse expiry {coarse} must match fine within one chunk");
        clear_watchdog_reset_flags();
        crate::system::mco_publish(0, 1, 0, 1, 0);
        crate::system::pclk1_publish(0);
        INSTRUCTION_COUNT.store(0, Ordering::Relaxed);
    }

    #[test]
    fn ewi_fires_at_window() {
        clear_watchdog_reset_flags();
        // Self-contained clocks: earlier suite tests leave SYSCLK/PCLK1
        // publications behind (process globals), which would change
        // tick_instructions() under this pin.
        crate::system::mco_publish(0, 1, 0, 1, 16_000_000);
        crate::system::pclk1_publish(16_000_000);
        let mut boxed = Wwdg::new("WWDG").unwrap();
        let w = boxed.as_any_mut().downcast_mut::<Wwdg>().unwrap();
        let sys = test_dummy_system();
        // WDGTB=3, W=0x50, EWI enabled (CFR bit 9).
        w.write(&sys, 0x04, (3u32 << 7) | 0x50 | (1u32 << 9));
        INSTRUCTION_COUNT.store(1_000_000, Ordering::Relaxed);
        // Enable + reload counter to 0x7F; last_tick anchored at 1_000_000.
        w.write(&sys, 0x00, 0x80 | 0x7F);
        // Advance the clock far enough that the counter drops to <= 0x3F,
        // crossing the window edge and firing the early-wakeup interrupt.
        // PCLK1 law at reset clocks (SYSCLK=PCLK1=16 MHz): tick =
        // 4096×8 = 32768 cycles, so 64 ticks ≈ 2.1M cycles to 0x3F.
        INSTRUCTION_COUNT.fetch_add(2_200_000, Ordering::Relaxed);
        w.tick(&sys);
        let sr = w.read(&sys, 0x08);
        crate::system::mco_publish(0, 1, 0, 1, 0);
        crate::system::pclk1_publish(0);
        assert!(sr & 1 != 0, "EWIF should be set at the window edge");
        assert!(
            sys.p.nvic.borrow().irq_pending(0),
            "WWDG early-wakeup interrupt (IRQ 0) should be pending"
        );
    }
}
