use crate::system::{System, INSTRUCTION_COUNT};
use std::sync::atomic::Ordering;
use super::Peripheral;

fn bcd_add(a: u32, b: u32, max: u32) -> (u32, bool) {
    // Binary add with modulo wrap (59+1 -> 00 carry, 23+1 -> 00 carry).
    // The old digit-wise version stored the unwrapped tens digit on
    // overflow (0x60/0x24...), so TR ran into invalid BCD (seconds
    // 60-79, hours 24-63) indefinitely -- CircuitPython's BCD-to-binary
    // epoch conversion then fed garbage into its alarm/timezone math
    // (pyboard_v11 boot loop: TR readbacks like 0x61066 / 39:52:77).
    let tens_mask = if max >= 0x59 { 0x7 } else { 0x3 };
    let modulus = if max >= 0x59 { 60 } else { 24 };
    let to_bin = |x: u32| (((x >> 4) & tens_mask) * 10) + (x & 0xF);
    let sum = to_bin(a) + to_bin(b);
    let overflow = sum >= modulus;
    let v = sum % modulus;
    (((v / 10) << 4) | (v % 10), overflow)
}

fn bcd_inc_tr(tr: u32) -> u32 {
    let sec = (tr >> 0) & 0x7F;
    let min = (tr >> 8) & 0x7F;
    let hr  = (tr >> 16) & 0x3F;
    let (new_sec, carry_sec) = bcd_add(sec, 1, 0x59);
    let (new_min, carry_min) = if carry_sec { bcd_add(min, 1, 0x59) } else { (min, false) };
    let (new_hr, _) = if carry_min { bcd_add(hr, 1, 0x23) } else { (hr, false) };
    ((tr & 0xFF00_0000) | (new_hr << 16) | (new_min << 8) | new_sec)
}

/// BCD TR minus one second (SHIFTR borrow path): 00 seconds borrows a
/// minute, 00:00 borrows an hour (24h wrap). Date fields untouched —
/// the model's time is second-granularity (see apply_shiftr).
fn bcd_dec_tr(tr: u32) -> u32 {
    let sec = (tr >> 0) & 0x7F;
    let min = (tr >> 8) & 0x7F;
    let hr = (tr >> 16) & 0x3F;
    let to_bin = |b: u32| ((b >> 4) * 10) + (b & 0xF);
    let to_bcd = |v: u32| (((v / 10) << 4) | (v % 10)) & 0x7F;
    let (s, m, h) = (to_bin(sec), to_bin(min), to_bin(hr & 0x3F));
    let (ns, nm, nh) = if s > 0 {
        (s - 1, m, h)
    } else if m > 0 {
        (59, m - 1, h)
    } else {
        (59, 59, if h > 0 { h - 1 } else { 23 })
    };
    ((tr & 0xFF00_0000) | ((to_bcd(nh) & 0x3F) << 16) | (to_bcd(nm) << 8) | to_bcd(ns))
}

fn bcd_match(tr_bcd: u32, alarm_bcd: u32, mask_bits: u32) -> bool {
    // alarm_bcd has MSB bits per field indicating "don't care"
    let _ = mask_bits;
    // mask_bits: bit 7 of each byte = don't care
    let sec_match = if alarm_bcd & (1 << 7) != 0 { true } else { (tr_bcd & 0x7F) == (alarm_bcd & 0x7F) };
    let min_match = if alarm_bcd & (1 << 15) != 0 { true } else { ((tr_bcd >> 8) & 0x7F) == ((alarm_bcd >> 8) & 0x7F) };
    let hr_match = if alarm_bcd & (1 << 23) != 0 { true } else { ((tr_bcd >> 16) & 0x3F) == ((alarm_bcd >> 16) & 0x3F) };
    sec_match && min_match && hr_match
}

/// Smooth-calibration accumulator (net pulses over each 512-second
/// window). Process-global like INSTRUCTION_COUNT: the RTC advances on
/// the shared virtual clock, so one accumulator is correct. Module scope
/// (not function-local) so reset_globals can drain it between instances.
use std::sync::OnceLock;
static CAL_ACC: OnceLock<std::sync::Mutex<i64>> = OnceLock::new();
fn cal_accum() -> &'static std::sync::Mutex<i64> {
    CAL_ACC.get_or_init(|| std::sync::Mutex::new(0))
}
fn cal_accum_add(net: i64) -> (bool, bool) {
    let mut acc = cal_accum().lock().unwrap();
    *acc += net;
    // Returns (add_second, skip_second) for this window edge.
    if *acc >= 512 {
        *acc -= 512;
        (true, false)
    } else if *acc <= -512 {
        *acc += 512;
        (false, true)
    } else {
        (false, false)
    }
}

/// Drain the calibration accumulator (fresh-instance hygiene; called by
/// reset_globals so a partially-filled 512 s window never leaks across
/// emulator instances).
pub fn cal_accum_clear() {
    *cal_accum().lock().unwrap() = 0;
}

pub struct Rtc {
    tr: u32, dr: u32, cr: u32, isr: u32, prer: u32, wutr: u32,
    calibr: u32, alrmar: u32, alrmbr: u32, wpr: u32, ssr: u32,
    shiftr: u32, tstr: u32, tsdr: u32, tsssr: u32, calr: u32,
    tafcr: u32, alrmassr: u32, alrmbssr: u32,
    /// Backup registers @+0x50.. (20 on F4/WB, 32 on L432/L476/F303/F7,
    /// 5 on F0 — per-map count from the SVD register census, mod.rs;
    /// storage sized for the widest silicon, gated by bkp_count).
    bkp: [u32; 32],
    bkp_count: usize,
    last_inst: u64,
    /// Sub-second phase: prescaled RTCCLK ticks elapsed within the
    /// current second (0..PREDIV_S). SSR counts down (PREDIV_S - phase)
    /// inside advance_time; without this the model's SSR sat at its
    /// reset/write value forever while TR advanced in whole seconds,
    /// so guest epoch/subsecond code (CircuitPython
    /// rtc_get_epoch_ms) read a frozen sub-second byte.
    ssr_phase: u64,
    /// Wakeup-timer countdown state: reload value armed by a WUTR write
    /// while WUTE is set; counts down in whole seconds alongside TR.
    /// Silicon clocks it from RTCCLK/2/4/8/16 or 1Hz+WUCKSEL; here one
    /// second of virtual time decrements it by one (same clock as TR —
    /// the observable contract is the flag + IRQ, not the prescaler).
    wut_reload: u16,
    wut_count: u16,
    wut_armed: bool,
    /// ALRMASSR/ALRMBSSR programmed flags: the sub-second alarm gate
    /// only applies once firmware writes the register (see ss_match).
    ssa_set: bool,
    ssb_set: bool,
    /// Tamper-pin physics state: last pin level + consecutive-match filter
    /// count (see `tamper_pin`). Reset values: pull-up idle high.
    tamp_level: bool,
    tamp_filter: u32,
    /// New-family RTC reseating (G0/G4/L5/U5 ICSR silicon; SVD-content
    /// detection in mod.rs: RTC block defining ICSR+CR, no ISR).
    /// Seats vs canonical: TR@0x00, DR@0x04, SSR@0x08, ICSR@0x0C
    /// (same bit law as canonical ISR), PRER@0x10, WUTR@0x14,
    /// CR@0x18, WPR@0x24, CALR@0x28, SHIFTR@0x2C, TSTR/TSDR/TSSSR
    /// @0x30-0x38, ALRMAR@0x40, ALRMASSR@0x44, ALRMBR@0x48,
    /// ALRMBSSR@0x4C, SR@0x50/MISR@0x54 (flags translated to the
    /// new 0-5 bit positions), SCR@0x5C (write-clear). NO BKP
    /// registers and no CALIBR/TAFCR on this silicon — the bkp[]
    /// array and calibr/tafcr fields stay unreachable here.
    /// alarm_irq/wakeup_irq come from the SVD interrupt census
    /// (G071: RTC_STAMP=2 for both; G4: RTC_ALARM=41/RTC_WKUP=3;
    /// U5/L5: RTC=2). Off = canonical F4/F0/F3/L4/WB seat map.
    g0_layout: bool,
    alarm_irq: u32,
    wakeup_irq: u32,
}

impl Default for Rtc {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

impl Rtc {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "RTC" {
            Some(Box::new(Rtc {
                isr: 0x0000_0007, prer: 0x007F_00FF, ssr: 0x0000_7FFF,
                tr: 0x0000_2100, dr: 0x0000_2101,
                last_inst: INSTRUCTION_COUNT.load(Ordering::Relaxed),
                tamp_level: true,
                alarm_irq: 41, wakeup_irq: 2,
                bkp_count: 20,
                ..Default::default()
            }))
        } else { None }
    }

    /// New-family (ICSR) reseating flip (SVD-content detection in
    /// `from_svd`: RTC defines ICSR + CR). `alarm`/`wakeup` are the
    /// SVD interrupt values for the alarm and wakeup vectors.
    pub fn set_g0_layout(&mut self, v: bool, alarm_irq: u32, wakeup_irq: u32) {
        self.g0_layout = v;
        self.alarm_irq = alarm_irq;
        self.wakeup_irq = wakeup_irq;
    }
    pub fn g0_layout(&self) -> bool { self.g0_layout }

    /// BKPR census injection (mod.rs from_svd: BKPnR registers in the
    /// RTC SVD block — 32 on L432/L476/F303/F746-class, 20 on F4/WB,
    /// 5 on F0). Registers beyond the census read 0 and drop writes.
    pub fn set_bkp_count(&mut self, n: usize) { self.bkp_count = n.min(32); }
    pub fn bkp_count(&self) -> usize {
        if self.bkp_count == 0 { 20 } else { self.bkp_count }
    }

    /// Canonical ISR read composition (RSF bit5 re-latches on read
    /// outside init mode — see the canonical read arm's comment).
    /// Shared by the canonical ISR seat and the G0 ICSR seat (the
    /// ICSR control/status bits INIT/INITF/INITS/RSF/SHPF/RECALPF
    /// sit at the same positions, stm32g071.svd ICSR fields).
    fn isr_read(&mut self) -> u32 {
        if self.isr & (1 << 7) == 0 { self.isr |= 1 << 5; }
        self.isr
    }

    /// Canonical ISR write semantics (INIT is the only plain RW bit;
    /// INITF/INITS mirror it; flag bits clear on write-0; ALRAWF/
    /// ALRBWF/WUTWF/SHPF hardware-managed). Shared with the G0 ICSR
    /// seat. No alarm re-check here (see canonical arm comment).
    fn isr_write(&mut self, value: u32) {
        let mut v = self.isr;
        if value & (1 << 7) != 0 { v |= 1 << 7; } else { v &= !(1 << 7); }
        const FLAG_BITS: u32 = (1 << 5) | (0x7F << 8) | (1 << 16);
        v &= !(FLAG_BITS & !value);
        v = (v & !((1 << 6) | (1 << 4)))
            | if v & (1 << 7) != 0 { (1 << 6) | (1 << 4) } else { 0 };
        self.isr = v;
    }

    /// PRER write: prescaler change restarts SSR at PREDIV_S.
    fn prer_write(&mut self, value: u32) {
        self.prer = value;
        let sync = (value & 0x7FFF) as u64 + 1;
        self.ssr_phase = 0;
        self.ssr = ((sync - 1) & 0x7FFF) as u32;
        self.last_inst = INSTRUCTION_COUNT.load(Ordering::Relaxed);
    }

    /// SSR write: resync the down-counter phase from the value.
    fn ssr_write(&mut self, value: u32) {
        self.ssr = value;
        let sync = (self.prer & 0x7FFF) as u64 + 1;
        let v = (value & 0x7FFF) as u64;
        self.ssr_phase = if v < sync { sync - 1 - v } else { 0 };
    }

    /// WUTR write: arm the wakeup countdown from the written value.
    fn wutr_write(&mut self, value: u32) {
        self.wutr = value & 0xFFFF;
        self.wut_reload = (value & 0xFFFF) as u16;
        self.wut_armed = false; // re-arm on next tick
    }

    /// New-family SR flag translation: canonical ISR flag bits
    /// (ALRAF8/ALRBF9/WUTF10/TSF11/TSOVF12/TAMP1F13) land at SR
    /// bits 0-5 (stm32g071.svd SR fields). ITSF (bit5) mirrors the
    /// internal-timestamp flag — the model's tamper-edge flag is
    /// the closest inhabitant (documented approximation).
    fn sr_translate(&self) -> u32 {
        ((self.isr >> 8) & 1)
            | (((self.isr >> 9) & 1) << 1)
            | (((self.isr >> 10) & 1) << 2)
            | (((self.isr >> 11) & 1) << 3)
            | (((self.isr >> 12) & 1) << 4)
            | (((self.isr >> 13) & 1) << 5)
    }

    fn check_alarm(&mut self, sys: &System) {
        self.check_alarm_impl(sys);
    }

    /// SHIFTR (offset 0x2C) write semantics (RM0090 §26.3.7): the write
    /// applies atomically once per APB cycle — SUBFS (bits 14:0) seconds-
    /// fractions are SUBTRACTED from SSR, with borrow into TR when SSR
    /// underflows (one second less); ADD1S (bit 31) then ADDS one second
    /// to TR/calendar (applied after the subtract, so ADD1S+SUBFS = net
    /// shift of 1s − SUBFS fractions). SHPF (ISR bit 3) latches while the
    /// shift is pending and clears when it completes — the model applies
    /// the shift synchronously and leaves SHPF clear (no pending window
    /// is observable on the instruction clock). RSF (ISR bit 5) latches:
    /// the calendar shadow just changed outside the normal tick.
    /// No-op when the calendar is initializing (ISR bit 7 INIT set):
    /// silicon rejects shifts during init mode.
    fn apply_shiftr(&mut self, sys: &System, value: u32) {
        self.shiftr = value;
        if self.isr & (1 << 7) != 0 {
            return; // init mode: shift rejected
        }
        let subfs = value & 0x7FFF;
        let ssr = self.ssr & 0x7FFF;
        if subfs != 0 {
            if subfs <= ssr {
                self.ssr = (self.ssr & !0x7FFF) | (ssr - subfs);
            } else {
                // Borrow: SSR wraps within its PREDIV_S range and the
                // calendar loses one second (TR decrements by one BCD
                // second; date borrow is out of scope — seconds field
                // only, matching the model's second-granularity time).
                let pred = (self.prer & 0x7FFF) + 1;
                // Wrapping borrow within PREDIV_S range (mod 0x8000):
                // pred+ssr can be < subfs for guest-programmed SHIFTR —
                // wrapping_sub is the mod-2^15 result, never panics.
                self.ssr = (self.ssr & !0x7FFF) | (pred.wrapping_add(ssr).wrapping_sub(subfs) & 0x7FFF);
                self.tr = bcd_dec_tr(self.tr);
            }
        }
        if value & (1 << 31) != 0 {
            self.tr = bcd_inc_tr(self.tr);
        }
        self.isr &= !(1 << 3); // SHPF: no pending window
        self.isr |= 1 << 5; // RSF: shadow changed
        let _ = sys;
    }

    /// ALRMASSR/ALRMBSSR (offsets 0x44/0x48) sub-second alarm match:
    /// MASKSS (bits 27:24) selects how many SS field bits (14:0) must
    /// match SSR for the alarm to fire — 0 = all 15 bits, N = top 15−N
    /// bits (silicon masks the low N bits). The second-level alarm gate
    /// (`ss_match`) is ANDed with the TR date match in check_alarm_impl:
    /// with MASKSS=15 (all masked) the sub-second gate passes always.
    /// RESET VALUE: ALRMASSR resets to 0 (MASKSS=0, SS=0 — an exact-SS=0
    /// gate). Firmware that never programs ALRMASSR must NOT be gated by
    /// a stale SSR: the gate is only enforced once firmware WRITES the
    /// register (silicon's reset SS field only matters against a running
    /// sub-second counter; the model's SSR sits at reset 0x7FFF, which
    /// would spuriously block every never-programmed alarm). Tracked by
    /// `ssa_set`/`ssb_set`, armed by the write arms below.
    fn ss_match(alrmassr: u32, ssr: u32) -> bool {
        let maskss = ((alrmassr >> 24) & 0xF) as u32;
        if maskss >= 15 {
            return true;
        }
        let mask = !((1u32 << maskss) - 1) & 0x7FFF;
        ((alrmassr & 0x7FFF) & mask) == ((ssr & 0x7FFF) & mask)
    }

    /// Harness = the tamper pin: latch TAMP1F (ISR bit 13). Fires IRQ 2
    /// when TAMPIE (TAFCR bit 2) is set. Cleared by writing ISR bit 13
    /// (firmware's usual clear path).
    pub fn tamper(&mut self, sys: &System) {
        self.tamper_edge(sys);
    }

    /// Tamper-pin physics (TAFCR-gated): the pin event only fires when
    /// TAMP1E (bit 0) is set; TAMP1TRG (bit 1) selects rising (1) vs
    /// falling (0) edge — the harness `level` is the new pin level and an
    /// event fires only on the matching transition from the stored level.
    /// TAMPFLT (bits 12:11) demands N consecutive matching samples
    /// (0/2/4/8); TAMPPRCH (bits 14:13) + TAMPFREQ (bits 10:8) model the
    /// precharge/filter clock without timing it (the count of matching
    /// samples is the contract, not the RTCCLK cycles). A firing event
    /// clears all backup registers (silicon erases secrets on tamper)
    /// and, with TAMPTS (bit 7), captures a timestamp first (TSF path —
    /// TSOVF if a stamp was already pending).
    pub fn tamper_pin(&mut self, sys: &System, level: bool) {
        // Disabled pin: store the level, never fire.
        if self.tafcr & 1 == 0 {
            self.tamp_level = level;
            return;
        }
        let rising_edge = level && !self.tamp_level;
        let falling_edge = !level && self.tamp_level;
        self.tamp_level = level;
        let want_rising = self.tafcr & (1 << 1) != 0;
        let edge_ok = if want_rising { rising_edge } else { falling_edge };
        // Filter (TAMPFLT): N consecutive SAMPLES at the assertive level
        // (not N edges — alternating high/low calls would reset an edge
        // counter every other sample and x4/x8 could never fire). The
        // first matching edge starts the run; subsequent samples at the
        // assertive level extend it; any sample away resets.
        let need = match (self.tafcr >> 11) & 3 {
            0 => 1,
            1 => 2,
            2 => 4,
            _ => 8,
        };
        let assertive = if want_rising { level } else { !level };
        if edge_ok {
            self.tamp_filter = 1;
        } else if assertive {
            self.tamp_filter += 1;
        } else {
            self.tamp_filter = 0;
        }
        if self.tamp_filter >= need {
            self.tamp_filter = 0;
            // Timestamp first when TAMPTS is set (silicon captures the
            // tamper instant), then erase secrets, then flag.
            if self.tafcr & (1 << 7) != 0 {
                self.timestamp(sys);
            }
            self.bkp = [0; 32];
            self.tamper_edge(sys);
        }
    }

    /// Raw tamper event (unconditional — the legacy `tamper()` path and
    /// the filtered `tamper_pin()` path converge here): latch TAMP1F +
    /// IRQ2 when TAMPIE.
    fn tamper_edge(&mut self, sys: &System) {
        self.isr |= 1 << 13; // TAMP1F
        if self.tafcr & (1 << 2) != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(2); // TAMP_STAMP IRQ
        }
    }

    /// Harness = the timestamp pin event: capture current TR/DR/SSR into
    /// TSTR/TSDR/TSSSR and latch TSF (ISR bit 11). On a second event while
    /// TSF is still set, latch TSOVF (bit 12) instead of overwriting
    /// (silicon overrun). Fires IRQ 2 when TSIE (CR bit 15) is set.
    pub fn timestamp(&mut self, sys: &System) {
        if self.isr & (1 << 11) != 0 {
            self.isr |= 1 << 12; // TSOVF: previous stamp unread
            return;
        }
        self.tstr = self.tr;
        self.tsdr = self.dr;
        self.tsssr = self.ssr;
        self.isr |= 1 << 11; // TSF
        if self.cr & (1 << 15) != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(2);
        }
    }

    fn check_alarm_impl(&mut self, sys: &System) {
        let alra_enabled = self.cr & (1 << 8) != 0; // ALRAE
        let alrb_enabled = self.cr & (1 << 9) != 0; // ALRBE
        if !alra_enabled && !alrb_enabled { return; }

        // RTC_Alarm (ALRAF, ALRBF): canonical IRQ 41; the G0 flip
        // carries the SVD census value (G071 RTC_STAMP=2, U5/L5
        // RTC=2, G4 RTC_ALARM=41) — alarm_irq defaults to 41 in
        // `new`, so the canonical path is unchanged.
        let irq = if self.alarm_irq != 0 { self.alarm_irq as i32 } else { 41 };

        if alra_enabled && self.isr & (1 << 8) != 0 { // ALRAF already set
            if self.cr & (1 << 12) != 0 { // ALRAIE
                sys.p.nvic.borrow_mut().set_intr_pending(irq);
            }
            return;
        }

        if alrb_enabled && self.isr & (1 << 9) != 0 { // ALRBF already set
            if self.cr & (1 << 13) != 0 { // ALRBIE
                sys.p.nvic.borrow_mut().set_intr_pending(irq);
            }
            return;
        }

        // Sub-second gate (ALRMASSR/ALRMBSSR MASKSS): ANDed with the TR
        // date match below — with MASKSS=15 the gate passes always.
        // Unprogrammed registers (reset 0) do NOT gate: firmware that
        // never writes ALRMASSR (deep_sleep_demo, standby_demo) must
        // fire on the TR match alone.
        let ssa_ok = if self.ssa_set { Self::ss_match(self.alrmassr, self.ssr) } else { true };
        let ssb_ok = if self.ssb_set { Self::ss_match(self.alrmbssr, self.ssr) } else { true };

        // Compare alarm with current time
        if alra_enabled && !alrb_enabled {
            if ssa_ok && bcd_match(self.tr, self.alrmar, self.alrmar) {
                self.isr |= 1 << 8; // ALRAF
                if self.cr & (1 << 12) != 0 { // ALRAIE
                    sys.p.nvic.borrow_mut().set_intr_pending(irq);
                }
            }
        }

        if alrb_enabled && !alra_enabled {
            if ssb_ok && bcd_match(self.tr, self.alrmbr, self.alrmbr) {
                self.isr |= 1 << 9; // ALRBF
                if self.cr & (1 << 13) != 0 { // ALRBIE
                    sys.p.nvic.borrow_mut().set_intr_pending(irq);
                }
            }
        }

        if alra_enabled && alrb_enabled {
            let alra_match = ssa_ok && bcd_match(self.tr, self.alrmar, self.alrmar);
            let alrb_match = ssb_ok && bcd_match(self.tr, self.alrmbr, self.alrmbr);
            if alra_match {
                self.isr |= 1 << 8;
                if self.cr & (1 << 12) != 0 {
                    sys.p.nvic.borrow_mut().set_intr_pending(irq);
                }
            }
            if alrb_match {
                self.isr |= 1 << 9;
                if self.cr & (1 << 13) != 0 {
                    sys.p.nvic.borrow_mut().set_intr_pending(irq);
                }
            }
        }
    }

    fn advance_time(&mut self, sys: &System) {
        // The calendar runs unless INIT (ISR bit 7) holds it in
        // initialization mode (RM0090: in init mode the TR/DR/SR
        // registers are writable and the counter does not advance).
        // (This was gated on ISR bit 0, ALRAWF, which is a
        // hardware-managed write flag and says nothing about the
        // calendar -- with the ISR write semantics below it could
        // never clear, freezing time forever after any ISR write
        // that left ALRAWF set, e.g. HAL's enter-init 0xFFFFFFFF.)
        //
        // Sub-second ticks (elapsed / (PREDIV_A+1)) drive both the SSR
        // down-counter (PREDIV_S .. 0 within each second) and the
        // whole-second steps: (PREDIV_S+1) sub-ticks make one calendar
        // second, at which TR increments and the alarm comparator is
        // evaluated. Alarms latch ONLY on that calendar tick -- never
        // combinationally on CR/ALRMAR/ALRMASSR writes (see the write
        // arms): silicon sets ALRAF at the match event, so a
        // fully-masked alarm enabled mid-second fires at the next
        // second boundary, not in the same store sequence that armed
        // it (CircuitPython's almSched re-arm loop stormed IRQ41
        // twice per iteration that way and never reached its WFI).
        if self.isr & (1 << 7) == 0 {
            let now = INSTRUCTION_COUNT.load(Ordering::Relaxed);
            let elapsed = now.wrapping_sub(self.last_inst);
            if elapsed > 100 {
                let async_prer = ((self.prer >> 16) & 0x7F) as u64 + 1;
                let sync_prer = (self.prer & 0x7FFF) as u64 + 1;
                let sub_ticks = elapsed / async_prer;
                let phase = self.ssr_phase + sub_ticks;
                let secs = phase / sync_prer;
                self.ssr_phase = phase % sync_prer;
                self.ssr = ((sync_prer - 1 - self.ssr_phase) & 0x7FFF) as u32;
                if secs > 100 {
                    // Huge jump (sleep fast-forward / init exit after a
                    // long stall): cap the catch-up like before and drop
                    // the phase so SSR restarts at the top of a second.
                    self.ssr_phase = 0;
                    self.ssr = ((sync_prer - 1) & 0x7FFF) as u32;
                    self.last_inst = now;
                    for _ in 0..100 {
                        self.tr = bcd_inc_tr(self.tr);
                        self.tick_second(sys);
                        self.check_alarm(sys);
                    }
                } else {
                    for _ in 0..secs {
                        self.tr = bcd_inc_tr(self.tr);
                        self.tick_second(sys);
                        self.check_alarm(sys);
                    }
                    self.last_inst = now.wrapping_sub(elapsed % async_prer);
                }
            }
        }
    }

    /// One virtual second elapsed: sub-second reload, wakeup countdown,
    /// and smooth calibration accumulate.
    fn tick_second(&mut self, sys: &System) {
        // Wakeup timer: counts down while WUTE (CR bit 10) is set; at zero
        // latch WUTF (ISR bit 10), reload, and pend IRQ 2 when WUTIE
        // (CR bit 14) is set. Reload value comes from the last WUTR write
        // (WUTWF gating is a firmware sequencing detail — the model arms
        // on the write itself, like the alarm path arms on ALRMAR).
        if self.cr & (1 << 10) != 0 {
            if !self.wut_armed {
                self.wut_count = self.wut_reload;
                self.wut_armed = true;
            } else if self.wut_count > 0 {
                self.wut_count -= 1;
            }
            if self.wut_armed && self.wut_count == 0 {
                self.isr |= 1 << 10; // WUTF
                self.wut_count = self.wut_reload;
                if self.cr & (1 << 14) != 0 {
                    // RTC_WKUP: canonical IRQ 2 (wakeup_irq default);
                    // G4 census value 3 arrives via the G0 flip.
                    let wirq = if self.wakeup_irq != 0 { self.wakeup_irq as i32 } else { 2 };
                    sys.p.nvic.borrow_mut().set_intr_pending(wirq);
                }
            }
        } else {
            self.wut_armed = false;
        }
        // Smooth calibration (CALR): CALM[8:0] pulses added (+CALP) or
        // masked (−) over each 512-second window. The model applies the
        // net rate directly: effective seconds per window = 512 + CALP −
        // CALM — by stretching this second 1/(512+net) of the time is
        // overkill; instead accumulate the deficit and skip one TR second
        // per window when net is negative (CALM-only, the common case).
        // Positive net (CALP set, CALM=0) adds a second per window.
        let calm = (self.calr & 0x1FF) as i32;
        let calp = if self.calr & (1 << 15) != 0 { 512 } else { 0 };
        let net = calp - calm;
        if net != 0 {
            let (add, skip) = cal_accum_add(net as i64);
            if add {
                self.tr = bcd_inc_tr(self.tr); // extra second this window
            } else if skip {
                // Skip this second: hold last_inst back one second worth
                // so the next second takes twice as long (the observable
                // long-run rate is what firmware checks).
                self.last_inst = self.last_inst.wrapping_add(
                    (((self.prer >> 16) & 0x7F) + 1) as u64
                        * (((self.prer & 0x7FFF) + 1) as u64),
                );
            }
        }
    }
}

impl Peripheral for Rtc {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        self.advance_time(sys);
        if self.g0_layout {
            // New-family seats (see the field doc). MISR is SR
            // masked by the CR interrupt enables (ALRAIE12/ALRBIE13/
            // WUTIE14/TSIE15; TSOVF/ITSF gated by TSIE — documented
            // approximation). SCR reads 0 (clear-only). PRIVCR/
            // SECCFGR/SMCR/SMISR seats (U5/L5) read 0 — stores.
            return match offset {
                0x00 => self.tr, 0x04 => self.dr, 0x08 => self.ssr,
                0x0C => self.isr_read(),
                0x10 => self.prer, 0x14 => self.wutr, 0x18 => self.cr,
                0x24 => self.wpr, 0x28 => self.calr, 0x2C => self.shiftr,
                0x30 => self.tstr, 0x34 => self.tsdr, 0x38 => self.tsssr,
                0x40 => self.alrmar, 0x44 => self.alrmassr,
                0x48 => self.alrmbr, 0x4C => self.alrmbssr,
                0x50 => self.sr_translate(),
                0x54 => {
                    let sr = self.sr_translate();
                    let cr = self.cr;
                    let en = ((cr >> 12) & 1)
                        | (((cr >> 13) & 1) << 1)
                        | (((cr >> 14) & 1) << 2)
                        | (((cr >> 15) & 1) << 3)
                        | (((cr >> 15) & 1) << 4)
                        | (((cr >> 15) & 1) << 5);
                    sr & en
                }
                _ => 0,
            };
        }
        match offset {
            0x00 => self.tr, 0x04 => self.dr, 0x08 => self.cr,
            0x0C => {
                // RSF (bit 5): hardware sets it once the shadow
                // registers synchronize. Outside init mode that sync
                // is complete (silicon: within ~1 RTCCLK of the
                // software clear), so a HAL_RTC_WaitForSynchro clear
                // re-latches on the next read. In init mode the
                // shadow registers are not updated and RSF stays 0.
                self.isr_read()
            }
            0x10 => self.prer, 0x14 => self.wutr, 0x18 => self.calibr,
            0x1C => self.alrmar, 0x20 => self.alrmbr, 0x24 => self.wpr,
            0x28 => self.ssr, 0x2C => self.shiftr, 0x30 => self.tstr,
            0x34 => self.tsdr, 0x38 => self.tsssr, 0x3C => self.calr,
            0x40 => self.tafcr, 0x44 => self.alrmassr, 0x48 => self.alrmbssr,
            0x50..=0xCC => {
                let idx = ((offset - 0x50) / 4) as usize;
                if idx < self.bkp_count() { self.bkp[idx] } else { 0 }
            }
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if self.g0_layout {
            // New-family seats (see the field doc). SR/MISR are
            // read-only; SCR write-1 clears the translated flags
            // (bit0 ALRAF ... bit5 ITSF). No BKP/CALIBR/TAFCR seats
            // exist here — writes at 0x1C/0x20 (PRIVCR/SECCFGR/SMCR
            // on U5/L5) are documented stores (ignored).
            match offset {
                0x00 => self.tr = value,
                0x04 => self.dr = value,
                0x08 => self.ssr_write(value),
                0x0C => {
                    self.isr_write(value);
                    // No alarm re-check (canonical ISR arm comment):
                    // flags clear here and stay clear until the
                    // next calendar tick.
                }
                0x10 => self.prer_write(value),
                0x14 => self.wutr_write(value),
                0x18 => { self.cr = value; }
                0x24 => self.wpr = value,
                0x28 => self.calr = value,
                0x2C => self.apply_shiftr(sys, value),
                0x30 => self.tstr = value,
                0x34 => self.tsdr = value,
                0x38 => self.tsssr = value,
                0x40 => { self.alrmar = value; }
                0x44 => {
                    self.alrmassr = value;
                    self.ssa_set = true;
                }
                0x48 => { self.alrmbr = value; }
                0x4C => {
                    self.alrmbssr = value;
                    self.ssb_set = true;
                }
                0x5C => {
                    if value & (1 << 0) != 0 { self.isr &= !(1 << 8); }
                    if value & (1 << 1) != 0 { self.isr &= !(1 << 9); }
                    if value & (1 << 2) != 0 { self.isr &= !(1 << 10); }
                    if value & (1 << 3) != 0 { self.isr &= !(1 << 11); }
                    if value & (1 << 4) != 0 { self.isr &= !(1 << 12); }
                    if value & (1 << 5) != 0 { self.isr &= !(1 << 13); }
                }
                _ => {}
            }
            return;
        }
        match offset {
            0x00 => self.tr = value,
            0x04 => self.dr = value,
            0x08 => {
                // No alarm re-check: enabling ALRAE/ALRAIE must not
                // combinationally latch ALRAF/ALRBF mid-sequence.
                // Silicon latches at the calendar-match tick (see
                // advance_time); a masked alarm armed now fires at
                // the next second boundary.
                self.cr = value;
            }
            0x0C => {
                // RM0090 RTC_ISR write semantics:
                // - INIT (bit 7) is the only plain RW bit: writing 1
                //   enters init mode, 0 exits it.
                // - INITF (bit 6) and INITS (bit 4) are hardware
                //   status mirroring INIT; writes to them are
                //   ignored. (SPL enters init mode by writing
                //   0xFFFFFFFF, HAL by writing 0x80 to ISR — both
                //   must read INITF set afterwards; storing the
                //   write verbatim made the HAL form time out and
                //   the SPL form work only by accident.)
                // - Flag bits (RSF 5, ALRAF 8, ALRBF 9, WUTF 10,
                //   TSF 11, TSOVF 12, TAMP1F 13, TAMP2F 14,
                //   RECALPF 16) clear on writing 0, preserve on 1.
                // - ALRAWF/ALRBWF/WUTWF (2:0) and SHPF (3) are
                //   hardware managed; writes are ignored.
                self.isr_write(value);
                // No alarm re-check here: clearing ALRAF/ALRBF must not
                // combinationally re-latch them in the same write just
                // because TR still equals a masked alarm. Silicon latches
                // the flags at calendar-match events (the 1 Hz tick in
                // advance_time calls check_alarm), so a cleared flag stays
                // clear until the next tick — re-checking here made
                // HAL_RTC_AlarmIRQHandler's clear-and-deactivate sequence
                // storm IRQ41 forever whenever DeactivateAlarmA first
                // returned HAL_BUSY (handle lock held mid-SetAlarm):
                // clear -> instant relatch+pend -> handler -> busy -> ...
                // with the thread starved at the exception boundary.
                // (CircuitPython pyboard_v11 11.0.0 boot: live ISR=0x127,
                // CR=0x1123, masked ALRMAR — handler/wrapper PCs dominated
                // every sample; see cpyrtc probe.)
            }
            0x10 => self.prer_write(value),
            // Arming: reload the countdown from the written value
            // (firmware writes WUTR then sets WUTE; the count starts
            // at the programmed value on the next second).
            0x14 => self.wutr_write(value),
            0x18 => self.calibr = value,
            0x1C => {
                // No combinational re-check (see CR write): the new
                // alarm value takes effect at the next calendar tick.
                self.alrmar = value;
            }
            0x20 => {
                self.alrmbr = value;
            }
            0x24 => self.wpr = value,
            // Guest-programmed SSR: resync the down-counter phase
            // so advance_time continues counting down from it.
            0x28 => self.ssr_write(value),
            0x2C => self.apply_shiftr(sys, value),
            0x30 => self.tstr = value,
            0x34 => self.tsdr = value,
            0x38 => self.tsssr = value,
            0x3C => self.calr = value,
            0x40 => self.tafcr = value,
            0x44 => {
                self.alrmassr = value;
                self.ssa_set = true; // gate now enforced (see ss_match)
            }
            0x48 => {
                self.alrmbssr = value;
                self.ssb_set = true;
            }
            0x50..=0xCC => {
                let idx = ((offset - 0x50) / 4) as usize;
                if idx < self.bkp_count() { self.bkp[idx] = value; }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::INSTRUCTION_COUNT;
    use std::sync::atomic::Ordering;

    // SHIFTR SUBFS borrows one second when SSR underflows; ADD1S adds one.
    #[test]
    fn shiftr_subfs_borrows_and_add1s_adds() {
        let sys = crate::system::test_dummy_system();
        // Drive through a slot-bound instance instead (the leaked pointer
        // above is not slot-bound; rebuild properly here).
        let mut boxed = Rtc::new("RTC").unwrap();
        let r = boxed.as_any_mut().downcast_mut::<Rtc>().unwrap();
        r.write(&sys, 0x0C, 0); // exit init (clear INIT bit 7)
        r.write(&sys, 0x10, (0 << 16) | 999); // PRER: 1000 ticks/sec
        r.write(&sys, 0x00, 0x0012_3050); // TR 12:30:50
        r.write(&sys, 0x28, 100); // SSR=100 sub-seconds
        r.write(&sys, 0x2C, 200); // SUBFS=200 > SSR → borrow
        assert_eq!(r.tr & 0x7F, 0x49, "borrow: seconds 50→49, got {:#x}", r.tr & 0x7F);
        assert_eq!(r.isr & (1 << 5), 1 << 5, "RSF latches on shift");
        r.write(&sys, 0x2C, 1 << 31); // ADD1S
        assert_eq!(r.tr & 0x7F, 0x50, "ADD1S: seconds back to 50");
    }

    // MMIO-fuzz regression pin (AGENTS §280): SHIFTR borrow with
    // PREDIV_S=0 (pred=1), SSR=0, SUBFS=0x7FFF used to subtract-overflow
    // (debug panic); wrapping result is (1-0x7FFF) mod 0x8000 = 2.
    #[test]
    fn shiftr_borrow_wraps_without_overflow() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Rtc::new("RTC").unwrap();
        let r = boxed.as_any_mut().downcast_mut::<Rtc>().unwrap();
        r.write(&sys, 0x0C, 0);
        r.write(&sys, 0x10, 0); // PRER PREDIV_S = 0 -> pred = 1
        r.write(&sys, 0x00, 0x0012_3050);
        r.write(&sys, 0x28, 0); // SSR = 0
        r.write(&sys, 0x2C, 0x7FFF); // SUBFS max: borrow wraps mod 0x8000
        assert_eq!(r.ssr & 0x7FFF, 2, "wrapped SSR sub-seconds");
    }

    // BKPR0..19 storage round-trips; a filtered tamper event erases all
    // 20 backup registers and latches TAMP1F (silicon secret erase).
    #[test]
    fn bkpr_storage_and_tamper_erase() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Rtc::new("RTC").unwrap();
        let r = boxed.as_any_mut().downcast_mut::<Rtc>().unwrap();
        r.write(&sys, 0x50, 0xDEAD_BEEF); // BKPR0
        r.write(&sys, 0x9C, 0x1234_5678); // BKPR19
        assert_eq!(r.read(&sys, 0x50), 0xDEAD_BEEF, "BKPR0 storage");
        assert_eq!(r.read(&sys, 0x9C), 0x1234_5678, "BKPR19 storage");
        // Tamper: TAMP1E on, falling-edge trigger, TAMPFLT=0 (1 sample).
        r.write(&sys, 0x40, 1);
        r.tamp_level = true; // idle high (pull-up)
        r.tamper_pin(&sys, false);
        assert_eq!(r.read(&sys, 0x50), 0, "BKPR0 erased on tamper");
        assert_eq!(r.read(&sys, 0x9C), 0, "BKPR19 erased on tamper");
        assert_ne!(r.isr & (1 << 13), 0, "TAMP1F latched");
    }

    // ALRMASSR MASKSS gates the alarm on SSR: exact match fires, masked
    // mismatch blocks, MASKSS=15 passes regardless of SSR.
    #[test]
    fn alrmassr_maskss_gates_alarm() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Rtc::new("RTC").unwrap();
        let r = boxed.as_any_mut().downcast_mut::<Rtc>().unwrap();
        r.write(&sys, 0x0C, 0);
        r.write(&sys, 0x10, 999); // PRER: 1000 ticks/sec (async=1)
        r.write(&sys, 0x00, 0x0012_3050);
        r.write(&sys, 0x28, 0x100); // SSR
        r.write(&sys, 0x1C, 0x0012_3050 | (1 << 31) | (1 << 23) | (1 << 15) | (1 << 7)); // ALRMAR = TR, date masked
        r.write(&sys, 0x44, 0x100); // ALRMASSR SS=SSR, MASKSS=0 (all bits)
        r.write(&sys, 0x08, 1 << 8); // ALRAE
        // Alarms latch at the calendar tick, not on the enable write:
        // advance one second (2000 inst at PRER=999) to fire the match.
        r.last_inst = INSTRUCTION_COUNT.load(Ordering::Relaxed).wrapping_sub(2000);
        let _ = r.read(&sys, 0x00);
        assert_ne!(r.isr & (1 << 8), 0, "ALRAF with matching SSR");
        // Mismatch blocks (SSR drifts by one; tick to evaluate).
        r.write(&sys, 0x0C, 0); // (clear ALRAF: flag bits clear on write-0)
        r.isr &= !(1 << 8);
        r.write(&sys, 0x28, 0x101); // SSR drifts by one
        r.write(&sys, 0x08, 1 << 8); // re-arm check
        r.last_inst = INSTRUCTION_COUNT.load(Ordering::Relaxed).wrapping_sub(2000);
        let _ = r.read(&sys, 0x00);
        assert_eq!(r.isr & (1 << 8), 0, "ALRAF blocked on SSR mismatch");
        // MASKSS=15: gate passes regardless (next tick).
        r.write(&sys, 0x44, (15 << 24) | 0);
        r.write(&sys, 0x08, 1 << 8);
        r.last_inst = INSTRUCTION_COUNT.load(Ordering::Relaxed).wrapping_sub(2000);
        let _ = r.read(&sys, 0x00);
        assert_ne!(r.isr & (1 << 8), 0, "MASKSS=15 passes any SSR");
    }

    // HAL/SPL RTC init-mode handshake (the CircuitPython pyboard boot
    // path): INITF mirrors INIT on hardware, and RSF re-latches after
    // a software clear once init mode is exited. Storing ISR writes
    // verbatim made HAL's `ISR = RTC_ISR_INIT (0x80)` form never read
    // INITF set, and HAL_RTC_WaitForSynchro's RSF clear never set
    // again — both polls burned their full 1000-tick timeout.
    #[test]
    fn isr_initf_mirrors_init_and_rsf_resyncs() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Rtc::new("RTC").unwrap();
        let r = boxed.as_any_mut().downcast_mut::<Rtc>().unwrap();
        // HAL form: enter init mode by writing only the INIT bit.
        r.write(&sys, 0x0C, 1 << 7);
        let v = r.read(&sys, 0x0C);
        assert_ne!(v & (1 << 7), 0, "INIT set");
        assert_ne!(v & (1 << 6), 0, "INITF mirrors INIT (HAL 0x80 form)");
        assert_eq!(v & (1 << 5), 0, "RSF stays clear in init mode");
        // SPL form: writing all-ones also enters init mode.
        r.write(&sys, 0x0C, 0xFFFF_FFFF);
        let v = r.read(&sys, 0x0C);
        assert_ne!(v & (1 << 6), 0, "INITF set after 0xFFFFFFFF write");
        // Exit init + clear RSF exactly as HAL_RTC_WaitForSynchro does
        // (read-modify-write bic 0xA0): RSF must re-latch on hardware
        // synchronization, observable at the next read.
        r.write(&sys, 0x0C, v & !0xA0);
        let v = r.read(&sys, 0x0C);
        assert_eq!(v & (1 << 7), 0, "INIT cleared");
        assert_eq!(v & (1 << 6), 0, "INITF cleared with INIT");
        assert_ne!(v & (1 << 5), 0, "RSF re-latched after sync");
        // Flag bits: write-0 clears, write-1 preserves (never sets).
        r.isr |= 1 << 8; // ALRAF set by hardware
        r.write(&sys, 0x0C, r.isr & !(1 << 8));
        assert_eq!(r.isr & (1 << 8), 0, "ALRAF cleared by writing 0");
        r.write(&sys, 0x0C, r.isr | (1 << 8));
        assert_eq!(r.isr & (1 << 8), 0, "ALRAF not set by writing 1");
        // Calendar gate: TR frozen in init mode, advances outside it.
        r.write(&sys, 0x10, 999); // PRER: 1000 ticks/sec
        r.write(&sys, 0x00, 0x0012_3050);
        let isr_now = r.read(&sys, 0x0C);
        r.write(&sys, 0x0C, isr_now | (1 << 7)); // enter init
        r.last_inst = INSTRUCTION_COUNT.load(Ordering::Relaxed).wrapping_sub(10_000_000);
        assert_eq!(r.read(&sys, 0x00), 0x0012_3050u32, "TR frozen in init mode");
        let isr_now = r.read(&sys, 0x0C);
        r.write(&sys, 0x0C, isr_now & !(1 << 7)); // exit init
        r.last_inst = INSTRUCTION_COUNT.load(Ordering::Relaxed).wrapping_sub(10_000_000);
        assert_ne!(r.read(&sys, 0x00), 0x0012_3050u32, "TR advances outside init mode");
    }

    // SSR counts down from PREDIV_S within each second (advance_time):
    // at PRER=999 (1000 sub-ticks/sec) SSR walks 999 -> 0 while TR
    // holds, then reloads. The old model never decremented SSR, so
    // guest subsecond reads (CircuitPython epoch_ms) saw a frozen
    // byte forever.
    #[test]
    fn ssr_counts_down_within_second() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Rtc::new("RTC").unwrap();
        let r = boxed.as_any_mut().downcast_mut::<Rtc>().unwrap();
        r.write(&sys, 0x0C, 0);
        r.write(&sys, 0x10, 999); // PRER write reloads SSR to 999
        r.write(&sys, 0x00, 0x0012_3050);
        assert_eq!(r.ssr, 999, "SSR reloads to PREDIV_S on PRER write");
        // 250 sub-ticks (async=1): SSR 999 -> 749, TR unchanged.
        r.last_inst = INSTRUCTION_COUNT.load(Ordering::Relaxed).wrapping_sub(250);
        let _ = r.read(&sys, 0x28);
        assert_eq!(r.ssr, 749, "SSR counts down inside the second");
        assert_eq!(r.tr, 0x0012_3050, "TR holds inside the second");
        // 1000 ticks from phase 250: one second rolls over (phase 250
        // carried, TR +1s, SSR still 749 in the new second).
        r.last_inst = INSTRUCTION_COUNT.load(Ordering::Relaxed).wrapping_sub(1000);
        let _ = r.read(&sys, 0x28);
        assert_eq!(r.tr, 0x0012_3051, "TR increments at second boundary");
        assert_eq!(r.ssr, 749, "SSR phase carries across the boundary");
        // Guest SSR write resyncs the countdown from the written value:
        // 250 ticks later SSR has walked 100 -> (wrap) 850, TR +1s.
        r.write(&sys, 0x28, 100);
        r.last_inst = INSTRUCTION_COUNT.load(Ordering::Relaxed).wrapping_sub(250);
        let _ = r.read(&sys, 0x28);
        assert_eq!(r.ssr, 850, "SSR continues down from guest write (wrapped)");
        assert_eq!(r.tr, 0x0012_3052, "TR increments again");
    }

    // bcd_inc_tr must wrap BCD fields (59->00 with carry, 23->00): the
    // old bcd_add stored the unwrapped tens digit, so TR seconds ran
    // 60..79 and hours 24..63 indefinitely (invalid BCD a quarter of the
    // time), corrupting any guest BCD->binary conversion (CircuitPython
    // pyboard_v11 epoch/alarm math).
    #[test]
    fn bcd_inc_tr_wraps_fields() {
        assert_eq!(bcd_inc_tr(0x0000_5959), 0x0001_0000, "00:59:59 -> 01:00:00");
        assert_eq!(bcd_inc_tr(0x0023_5959), 0x0000_0000, "23:59:59 -> 00:00:00");
        assert_eq!(bcd_inc_tr(0x0012_5959), 0x0013_0000, "12:59:59 -> 13:00:00");
        assert_eq!(bcd_inc_tr(0x0000_0059), 0x0000_0100, "00:00:59 -> 00:01:00");
        assert_eq!(bcd_inc_tr(0x0000_0009), 0x0000_0010, "00:00:09 -> 00:00:10");
        // A full minute of ticks from 00:00:50 must stay valid BCD and
        // land on 00:01:00 at the 10th tick, 00:01:50 at the 60th.
        let mut tr = 0x0000_0050u32;
        for _ in 0..10 { tr = bcd_inc_tr(tr); }
        assert_eq!(tr, 0x0000_0100, "10 ticks: 00:01:00");
        for _ in 0..50 { tr = bcd_inc_tr(tr); }
        assert_eq!(tr, 0x0000_0150, "60 ticks: 00:01:50");
    }

    // G0 (ICSR) seats: SSR@0x08 (not CR), CR@0x18, CALR@0x28,
    // ALRMAR@0x40, SR@0x50 translated flags + SCR@0x5C clear, no
    // BKP storage. Alarm pends the census IRQ (2), not 41.
    #[test]
    fn g0_seats_are_reseated() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Rtc::new("RTC").unwrap();
        let r = boxed.as_any_mut().downcast_mut::<Rtc>().unwrap();
        r.set_g0_layout(true, 2, 2);
        assert!(r.g0_layout());
        r.write(&sys, 0x0C, 1 << 7); // ICSR INIT (calendar frozen)
        let v = r.read(&sys, 0x0C);
        assert_ne!(v & (1 << 7), 0, "ICSR INIT set");
        assert_ne!(v & (1 << 6), 0, "ICSR INITF mirrors INIT");
        r.write(&sys, 0x08, 0x123); // SSR G0 seat
        assert_eq!(r.read(&sys, 0x08), 0x123, "SSR@0x08 readback");
        r.write(&sys, 0x18, 0x1F3); // CR G0 seat
        assert_eq!(r.read(&sys, 0x18), 0x1F3, "CR@0x18 readback");
        assert_eq!(r.read(&sys, 0x08), 0x123, "SSR untouched by CR write");
        r.write(&sys, 0x00, 0x0012_3050); // TR
        r.write(&sys, 0x04, 0x0021_0903); // DR
        assert_eq!(r.read(&sys, 0x00), 0x0012_3050, "TR readback");
        assert_eq!(r.read(&sys, 0x04), 0x0021_0903, "DR readback");
        r.write(&sys, 0x28, 0x8005); // CALR G0 seat
        assert_eq!(r.read(&sys, 0x28), 0x8005, "CALR@0x28 readback");
        // SR translation: canonical ALRAF (isr bit8) -> SR bit0.
        r.isr |= 1 << 8;
        assert_eq!(r.read(&sys, 0x50), 1, "SR ALRAF translated to bit0");
        // MISR masks by ALRAIE (CR bit12, set in 0x1F3? bit12=0 -> 0).
        assert_eq!(r.read(&sys, 0x54), 0, "MISR masked without ALRAIE");
        r.write(&sys, 0x18, 0x1F3 | (1 << 12)); // CR + ALRAIE
        assert_eq!(r.read(&sys, 0x54), 1, "MISR ALRAMF with ALRAIE");
        // SCR bit0 clears ALRAF.
        r.write(&sys, 0x5C, 1);
        assert_eq!(r.read(&sys, 0x50), 0, "SCR clears ALRAF");
        // No BKP storage on G0 silicon: canonical BKP4 seat inert.
        r.write(&sys, 0x60, 0xDEAD_BEEF);
        assert_eq!(r.read(&sys, 0x60), 0, "no BKP storage at 0x60");
        // Alarm tick pends the census IRQ 2, never 41.
        r.write(&sys, 0x0C, 0); // exit init
        r.write(&sys, 0x10, 999); // PRER via G0 seat
        r.write(&sys, 0x40, (1 << 31) | (1 << 23) | (1 << 15) | (1 << 7)); // ALRMAR masked
        r.write(&sys, 0x18, (1 << 8) | (1 << 12)); // CR: ALRAE|ALRAIE
        r.last_inst = INSTRUCTION_COUNT.load(Ordering::Relaxed).wrapping_sub(2000);
        let _ = r.read(&sys, 0x00); // calendar tick
        assert_ne!(r.isr & (1 << 8), 0, "ALRAF latched at tick");
        assert!(sys.p.nvic.borrow().irq_pending(2), "alarm pends IRQ2 (RTC_STAMP)");
        assert!(!sys.p.nvic.borrow().irq_pending(41), "canonical IRQ41 not pended");
    }

    // Clearing ALRAF via an ISR write must not re-latch it in the same
    // write even when TR still matches a fully-masked alarm (the
    // CircuitPython pyboard boot storm: HAL_RTC_AlarmIRQHandler clears
    // ALRAF after a HAL_BUSY DeactivateAlarmA, and the instant re-check
    // re-latched + re-pended IRQ41 forever, starving the thread). The
    // next calendar tick re-latches (masked alarm matches every second).
    #[test]
    fn alarm_clear_does_not_relatch_until_next_tick() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Rtc::new("RTC").unwrap();
        let r = boxed.as_any_mut().downcast_mut::<Rtc>().unwrap();
        r.write(&sys, 0x0C, 0); // exit init
        r.write(&sys, 0x10, 999); // PRER: 1000 ticks/sec
        r.write(&sys, 0x00, 0x0012_3050); // TR 12:30:50
        // Fully-masked alarm A: matches every second.
        r.write(&sys, 0x1C, (1 << 31) | (1 << 23) | (1 << 15) | (1 << 7));
        r.write(&sys, 0x08, 1 << 8); // ALRAE: no combinational latch
        assert_eq!(r.isr & (1 << 8), 0, "ALRAF not latched on enable write (tick-only)");
        // Next calendar tick latches it (masked alarm matches).
        r.last_inst = INSTRUCTION_COUNT.load(Ordering::Relaxed).wrapping_sub(2000);
        let _ = r.read(&sys, 0x00);
        assert_ne!(r.isr & (1 << 8), 0, "ALRAF latched at calendar tick");
        // Clear ALRAF exactly as the IRQ handler does (write ISR bit8=0):
        // must stay clear despite TR still matching the masked alarm.
        r.write(&sys, 0x0C, r.isr & !(1 << 8));
        assert_eq!(r.isr & (1 << 8), 0, "ALRAF stays cleared after ISR write (no combinational relatch)");
        // Next calendar tick re-latches (masked alarm, next second).
        r.last_inst = INSTRUCTION_COUNT.load(Ordering::Relaxed).wrapping_sub(2000);
        let _ = r.read(&sys, 0x00); // advance_time ticks one second
        assert_ne!(r.isr & (1 << 8), 0, "ALRAF re-latches at next second tick");
    }
}
