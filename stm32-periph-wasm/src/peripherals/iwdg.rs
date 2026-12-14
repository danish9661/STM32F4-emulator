use std::sync::atomic::Ordering;
use crate::system::{System, INSTRUCTION_COUNT, request_watchdog_reset};
use super::Peripheral;

pub struct Iwdg {
    kr: u32, pr: u32, rlr: u32, sr: u32,
    counter: u32, last_tick: u64, enabled: bool, sr_tick: u64,
}

impl Iwdg {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // IWDG1/IWDG2 = H745 dual/watchdog names for the same block.
        if name == "IWDG" || name == "IWDG1" || name == "IWDG2" {
            Some(Box::new(Iwdg { kr: 0, pr: 0, rlr: 0xFFF, sr: 0, counter: 0xFFF, last_tick: 0, enabled: false, sr_tick: 0 }))
        } else { None }
    }

    fn prescaler_div(&self) -> u64 {
        match self.pr & 7 { 0 => 4, 1 => 8, 2 => 16, 3 => 32, 4 => 64, 5 => 128, 6 => 256, 7 => 256, _ => 4 }
    }
    fn tick_instructions(&self) -> u64 {
        // LSI ≈ 32 kHz (silicon tolerance ±30%): one IWDG tick lasts
        // prescaler/32000 s = prescaler × SYSCLK/32000 CPU cycles. The old
        // flat 128×prescaler expired Klipper's 512 ms watchdog (PR=0,
        // RLR=0xFFF) in ~2M instructions instead of ~86M cycles at 168 MHz
        // and reset-looped the board (§loopd klipper hunt).
        (self.prescaler_div() * crate::system::sysclk_hz() / 32_000).max(1)
    }

    /// Continuous countdown driven by the virtual (instruction-count) clock,
    /// like the real IWDG running off LSI independent of CPU accesses.
    fn tick_counter(&mut self) {
        let now = INSTRUCTION_COUNT.load(Ordering::Relaxed);
        if self.sr != 0 && now.saturating_sub(self.sr_tick) >= self.tick_instructions() { self.sr = 0; }
        if !self.enabled { return; }
        // DBGMCU freeze needs the System handle, which this signature
        // lacks — see the tick() arm below (freezing is enforced there,
        // before tick_counter runs, with the same re-anchor rule).
        let elapsed = now.saturating_sub(self.last_tick);
        let ticks = elapsed / self.tick_instructions();
        if ticks == 0 { return; }
        // Advance by whole ticks ONLY (never `= now`): the sub-tick
        // remainder must carry, or coarse tick_n chunks (the WFI sleep
        // fast-forward's 120,000-cycle slices) discard up to a tick per
        // call and expiry drifts late in virtual time — the delta-
        // partition contract lib.rs promises for tick_n batching.
        self.last_tick += ticks * self.tick_instructions();
        if self.counter <= ticks as u32 {
            self.counter = 0;
            request_watchdog_reset(1);
            // Latch the reset and disable until the firmware re-enables (0xCCCC),
            // so the MCU reset the JS driver performs doesn't immediately re-fire.
            self.enabled = false;
            self.counter = self.rlr;
        } else {
            self.counter -= ticks as u32;
        }
    }
}

impl Peripheral for Iwdg {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn tick(&mut self, sys: &System) {
        // DBGMCU freeze (same rule as TIM.advance/WWDG): no countdown while
        // halted+frozen; re-anchor so resume doesn't burst.
        if crate::peripherals::dbgmcu::dbgmcu_frozen(sys, "IWDG") {
            self.last_tick = INSTRUCTION_COUNT.load(Ordering::Relaxed);
            return;
        }
        self.tick_counter();
    }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x04 => self.pr, 0x08 => self.rlr,
            0x0C => { let sr = self.sr; self.sr = 0; sr }
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                self.kr = value;
                match value & 0xFFFF {
                    0x5555 => {}
                    0xAAAA => { self.counter = self.rlr & 0xFFF; self.last_tick = INSTRUCTION_COUNT.load(Ordering::Relaxed); }
                    0xCCCC => { self.enabled = true; self.counter = self.rlr & 0xFFF; self.last_tick = INSTRUCTION_COUNT.load(Ordering::Relaxed); }
                    _ => {}
                }
            }
            0x04 => { if self.kr == 0x5555 { self.pr = value & 7; self.sr |= 1; self.sr_tick = INSTRUCTION_COUNT.load(Ordering::Relaxed); } }
            0x08 => { if self.kr == 0x5555 { self.rlr = value & 0xFFF; self.sr |= 2; self.sr_tick = INSTRUCTION_COUNT.load(Ordering::Relaxed); } }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    static IWDG_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn iwdg_expires_at_lsi_rate() {
        // PR=0 (÷4), RLR=0xFFF at 168 MHz: tick = 4×168M/32k = 21000 cycles,
        // expiry = 4095 ticks ≈ 86M cycles (~512 ms) — NOT the old flat
        // 128×prescaler rate (~2M cycles), which reset-looped Klipper.
        let _g = IWDG_TEST_LOCK.lock().unwrap();
        let (sys, mut p) = {
            let s = crate::system::test_dummy_system();
            let p = Iwdg::new("IWDG").unwrap();
            (s, p)
        };
        crate::system::clear_watchdog_reset_flags();
        crate::system::mco_publish(0, 1, 0, 1, 168_000_000);
        INSTRUCTION_COUNT.store(1_000_000, Ordering::Relaxed);
        p.write(&sys, 0x00, 0x5555);
        p.write(&sys, 0x04, 0);
        p.write(&sys, 0x08, 0xFFF);
        p.write(&sys, 0x00, 0xCCCC);
        INSTRUCTION_COUNT.fetch_add(80_000_000, Ordering::Relaxed);
        p.tick(&sys);
        assert_eq!(crate::system::iwdg_reset_flag(), false, "must not expire at 80M cycles");
        INSTRUCTION_COUNT.fetch_add(10_000_000, Ordering::Relaxed);
        p.tick(&sys);
        assert_eq!(crate::system::iwdg_reset_flag(), true, "must expire by 90M cycles (~512ms at LSI/4)");
        crate::system::clear_watchdog_reset_flags();
        crate::system::mco_publish(0, 1, 0, 1, 0);
        INSTRUCTION_COUNT.store(0, Ordering::Relaxed);
    }

    #[test]
    fn iwdg_coarse_chunks_expire_at_same_virtual_total() {
        // tick_n delta-partition contract (lib.rs): batching time into
        // coarse chunks must expire at the same virtual total as fine
        // ticks. The WFI sleep fast-forward delivers 120,000-cycle
        // chunks; the pre-fix `last_tick = now` discarded the
        // (chunk mod tick) remainder per call (24,013 cycles per
        // 120,013 chunk at PR=4 / 16 MHz) and expired 25% late in
        // virtual time (probe: spin 48,000,200 vs WFI 60,006,700).
        let _g = IWDG_TEST_LOCK.lock().unwrap();
        crate::system::mco_publish(0, 1, 0, 1, 16_000_000);
        let run = |chunk: u64| -> u64 {
            crate::system::clear_watchdog_reset_flags();
            let sys = crate::system::test_dummy_system();
            let mut p = Iwdg::new("IWDG").unwrap();
            INSTRUCTION_COUNT.store(1_000_000, Ordering::Relaxed);
            p.write(&sys, 0x00, 0x5555);
            p.write(&sys, 0x04, 4);
            p.write(&sys, 0x08, 1500);
            p.write(&sys, 0x00, 0xCCCC);
            let start = INSTRUCTION_COUNT.load(Ordering::Relaxed);
            for _ in 0..10_000_000 {
                INSTRUCTION_COUNT.fetch_add(chunk, Ordering::Relaxed);
                p.tick(&sys);
                if crate::system::iwdg_reset_flag() { break; }
            }
            INSTRUCTION_COUNT.load(Ordering::Relaxed) - start
        };
        let fine = run(256);
        let coarse = run(120_013);
        // tick = 64*16e6/32000 = 32000; expiry >= 1500*32000 = 48,000,000.
        assert!(fine >= 48_000_000 && fine < 48_000_000 + 256, "fine expiry {fine}");
        assert!(coarse >= 48_000_000 && coarse < 48_000_000 + 120_013,
            "coarse expiry {coarse} must match fine within one chunk");
        crate::system::clear_watchdog_reset_flags();
        crate::system::mco_publish(0, 1, 0, 1, 0);
        INSTRUCTION_COUNT.store(0, Ordering::Relaxed);
    }
}
