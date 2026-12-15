use crate::system::System;
use super::Peripheral;

/// STM32WB0 FLASH_CTRL (stm32wb05/09.svd FLASH_CTRL @0x40001000):
/// COMMAND@0x00 / CONFIG@0x04 / IRQSTAT@0x08 / IRQMASK@0x0C /
/// IRQRAW@0x10 / SIZE@0x14 / ADDRESS@0x18 / LFSRVAL@0x24 /
/// PAGEPROT0@0x34 / PAGEPROT1@0x38 / DATA0..3@0x40.
///
/// Programming model (determined 2026-12-15, model B — NOT the F4
/// CR/KEYR pattern): a COMMAND-register macro engine. Evidence: the
/// SVD COMMAND field enumerates ERASE 0x11 / MASSERASE 0x22 / WRITE
/// 0x33 / MASSREAD 0x55 / SLEEP 0xAA / WAKEUP 0xBB / BURSTWRITE 0xCC /
/// OTPWRITE 0xEE / KEYWRITE 0xFF, and stm32wb0x_hal_flash{,_ex}.c
/// drives it exactly so (ADDRESS = ((addr - NVM_BASE) >> 2), DATA0..3,
/// then COMMAND; completion polled on IRQRAW CMDDONE). There is no
/// KEYR/PG path and guest stores to the flash window never program
/// (mem.rs gates them on the F4 FLASH model's latch, absent here).
///
/// Execution mirrors flash.rs's JS-confirm channel: ERASE/MASSERASE
/// queue on the shared erase queue, WRITE/BURSTWRITE/OTPWRITE queue
/// on the program queue; the JS driver applies the mutation to guest
/// memory and confirms via `flash_erase_applied` /
/// `flash_program_applied`, completing the command (CMDDONE). A
/// tick-counted busy window completes the op in-model if no confirm
/// arrives (the flash.rs MER contract — memory then unchanged).
/// CONFIG is load-bearing beyond stores: HAL_RCC_ClockConfig RMWs
/// the wait-state bits [5:4] and reads them back, and
/// DIS_GROUP_WRITE [2] blocks BURSTWRITE down to a single write
/// (RM0505 §9.3.2). CMDSTART stays set until w1c-cleared (RM0505).
/// IRQSTAT is the IRQMASK-filtered view of IRQRAW; both are
/// write-1-to-clear (HAL __HAL_FLASH_CLEAR_FLAG/CLEAR_IT), and an
/// unmasked flag pends FLASH_IRQn (0 on all WB0 parts). PAGEPROT0/1
/// segments (RM0505 SIZE[7:0] pages from OFFSET[15:8]) block
/// WRITE/BURSTWRITE/ERASE of covered pages — the command completes
/// with nothing queued (RM defines no error bit for segment refusal;
/// MASSERASE is not segment-gated). The MASSREAD LFSR signature value
/// is a documented store (no guest poller depends on it).
/// Reset values are the SVD words (identical on stm32wb05/wb09):
/// CONFIG 0x10, IRQMASK 0x3F, IRQRAW 0x1, SIZE 0x6BFFF,
/// LFSRVAL/DATA0-3 0xFFFFFFFF.
pub struct FlashCtrl {
    store: [u32; 20],
    /// Busy-window ticks left (0 = idle). Ticked by `tick()`;
    /// the JS confirm completes early.
    busy_ticks: u32,
    /// FLASH_CMD_SLEEP latched: every command but WAKEUP is refused
    /// with the sleep-error bit (IRQRAW bit 5, SVD CMDSLEEPERR_RIS).
    sleeping: bool,
    /// Pending MASSREAD: READOK latches together with CMDDONE.
    pending_readok: bool,
}

/// WB0 geometry (all parts: CMSIS NVM_BASE, HAL FLASH_PAGE_SIZE).
const WB0_FLASH_BASE: u32 = 0x1004_0000;
/// Family-max window queued by MASSERASE (the JS driver clamps the
/// fill to the loaded image — flash.rs MER precedent).
const WB0_FLASH_WINDOW: u32 = 0x80000;
const WB0_PAGE_SIZE: u32 = 0x800;
const WB0_OTP_BASE: u32 = 0x1000_1800;

/// FLASH_CMD_* (stm32wb0x_hal_flash.h), keyed on the COMMAND byte.
const CMD_ERASE_PAGES: u32 = 0x11;
const CMD_MASSERASE: u32 = 0x22;
const CMD_WRITE: u32 = 0x33;
const CMD_MASSREAD: u32 = 0x55;
const CMD_SLEEP: u32 = 0xAA;
const CMD_WAKEUP: u32 = 0xBB;
const CMD_BURSTWRITE: u32 = 0xCC;
const CMD_OTPWRITE: u32 = 0xEE;
const CMD_KEYWRITE: u32 = 0xFF;

/// IRQRAW/IRQSTAT flag bits (CMSIS FLASH_IRQRAW_*_RIS positions;
/// bit 5 is CMDSLEEPERR_RIS raw / FNREADY_MIS masked — one latch).
const F_CMDDONE: u32 = 1 << 0;
const F_CMDSTART: u32 = 1 << 1;
const F_CMDERR: u32 = 1 << 2;
const F_ILLCMD: u32 = 1 << 3;
const F_READOK: u32 = 1 << 4;
const F_SLEEPERR: u32 = 1 << 5;
const F_ALL: u32 = 0x3F;

/// Busy windows in peripheral ticks (tick_peripherals slices).
const TICKS_WRITE: u32 = 16;
const TICKS_BURST: u32 = 32;
const TICKS_OTP: u32 = 16;
const TICKS_ERASE_PAGE: u32 = 128;
const TICKS_MASSERASE: u32 = 640; // flash.rs MER-scale window
const TICKS_QUICK: u32 = 4; // MASSREAD / KEYWRITE / SLEEP / WAKEUP

impl Default for FlashCtrl {
    fn default() -> Self {
        let mut store = [0u32; 20];
        store[1] = 0x10; // CONFIG
        store[3] = 0x3F; // IRQMASK
        store[4] = 0x1; // IRQRAW (CMDDONE set at reset, per SVD)
        store[5] = 0x6_BFFF; // SIZE
        store[9] = 0xFFFF_FFFF; // LFSRVAL
        for i in 16..20 { store[i] = 0xFFFF_FFFF; } // DATA0..3
        Self { store, busy_ticks: 0, sleeping: false, pending_readok: false }
    }
}

impl FlashCtrl {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "FLASH_CTRL" { Some(Box::new(Self::default())) } else { None }
    }

    fn raw(&self) -> u32 { self.store[4] }
    fn set_raw(&mut self, bits: u32) { self.store[4] |= bits & F_ALL; }
    fn data4(&self) -> [u32; 4] {
        [self.store[16], self.store[17], self.store[18], self.store[19]]
    }

    /// Pend FLASH_IRQn (0 on every WB0 part) when an unmasked flag
    /// stands (utimer pend idiom, per-core NVIC select).
    fn maybe_pend(&self, sys: &System) {
        if self.raw() & !self.store[3] & F_ALL != 0 {
            if crate::system::current_core() == 1 {
                sys.p.nvic2.borrow_mut().set_intr_pending(0);
            } else {
                sys.p.nvic.borrow_mut().set_intr_pending(0);
            }
        }
    }

    /// Start a command's busy window: CMDSTART rises (CMDDONE is
    /// software-cleared, HAL clears flags before issuing — no
    /// auto-clear here, silicon-faithful).
    fn begin(&mut self, ticks: u32) {
        self.busy_ticks = ticks;
        self.set_raw(F_CMDSTART);
    }

    /// Complete the running command: CMDDONE (and READOK for
    /// MASSREAD) latches. CMDSTART stays set until software clears
    /// it (RM0505: "goes and stays high until it is cleared").
    fn complete(&mut self) {
        self.busy_ticks = 0;
        self.set_raw(F_CMDDONE);
        if self.pending_readok {
            self.set_raw(F_READOK);
            self.pending_readok = false;
        }
    }

    /// Refused-at-idle sequence end (illegal command): error bit +
    /// CMDDONE so a HAL-style WaitForLastOperation poller terminates
    /// into its error path.
    fn refuse(&mut self, sys: &System, bits: u32) {
        self.set_raw(bits | F_CMDDONE);
        self.maybe_pend(sys);
    }

    /// PAGEPROT segment coverage (RM0505 §9.3.9: SEGx[7:0] = SIZE in
    /// 2 KB pages incl. the first, SEGx[15:8] = OFFSET first page;
    /// SIZE=0 disables the segment). Page numbers derive from the
    /// word-offset ADDRESS (512 words/page).
    fn page_protected(&self, _byte_off: u32) -> bool {
        let page = self.store[6] >> 9; // word offset / 512 words per page
        for i in 0..4 {
            let prot = if i < 2 { self.store[13] } else { self.store[14] };
            let seg = (prot >> (16 * (i % 2))) & 0xFFFF;
            let size = seg & 0xFF;
            let offset = (seg >> 8) & 0xFF;
            if size != 0 && page >= offset && page < offset.saturating_add(size) {
                return true;
            }
        }
        false
    }

    /// COMMAND write execution (see the header law). ADDRESS holds
    /// the word offset ((addr - base) >> 2 per HAL), so the byte
    /// offset is ADDRESS<<2 at WB0_FLASH_BASE (OTPWRITE rebases to
    /// the 1 KB OTP window at 0x10001800 with the ADDRESS page bits
    /// masked off — RM0505 §9.4.6 freezes the page on OTPWRITE and
    /// the HAL masks the byte offset to the window; the queued apply
    /// lands in the mem.rs OTP backing store, NOR, no erase. Absolute
    /// applies outside the window still drop in mem.rs).
    fn execute(&mut self, sys: &System, cmd: u32) {
        if self.busy_ticks > 0 {
            // COMMAND issued while busy: CMDERR, dropped; the
            // running op is untouched (no false CMDDONE).
            self.set_raw(F_CMDERR);
            self.maybe_pend(sys);
            return;
        }
        if self.sleeping && cmd != CMD_WAKEUP {
            self.set_raw(F_SLEEPERR);
            self.maybe_pend(sys);
            return;
        }
        let byte_off = self.store[6].wrapping_shl(2); // ADDRESS<<2
        match cmd {
            CMD_ERASE_PAGES => {
                if self.page_protected(byte_off) {
                    // PAGEPROT-blocked: completes, erases nothing (RM
                    // defines no error bit for segment refusal).
                    self.begin(TICKS_QUICK);
                } else {
                    crate::system::queue_flash_erase(
                        WB0_FLASH_BASE.wrapping_add(byte_off & !(WB0_PAGE_SIZE - 1)),
                        WB0_PAGE_SIZE);
                    self.begin(TICKS_ERASE_PAGE);
                }
            }
            CMD_MASSERASE => {
                crate::system::queue_flash_erase(WB0_FLASH_BASE, WB0_FLASH_WINDOW);
                self.begin(TICKS_MASSERASE);
            }
            CMD_WRITE => {
                if self.page_protected(byte_off) {
                    self.begin(TICKS_QUICK);
                } else {
                    crate::system::queue_flash_program(
                        WB0_FLASH_BASE.wrapping_add(byte_off), self.data4(), 1);
                    self.begin(TICKS_WRITE);
                }
            }
            CMD_BURSTWRITE => {
                if self.page_protected(byte_off) {
                    self.begin(TICKS_QUICK);
                } else if self.store[1] & (1 << 2) != 0 { // CONFIG.DIS_GROUP_WRITE
                    // RM0505 §9.3.2: burst blocked -> single write
                    // (DATA0 at ADDRESS, no error).
                    crate::system::queue_flash_program(
                        WB0_FLASH_BASE.wrapping_add(byte_off), self.data4(), 1);
                    self.begin(TICKS_WRITE);
                } else {
                    // RM0505: burst always starts on a 16-byte aligned
                    // address (ADDRESS[1:0] considered 0).
                    crate::system::queue_flash_program(
                        WB0_FLASH_BASE.wrapping_add(byte_off & !0xF), self.data4(), 4);
                    self.begin(TICKS_BURST);
                }
            }
            CMD_OTPWRITE => {
                // RM0505 §9.4.6: the OTP page is frozen by hardware
                // (ADDRESS page bits don't care) — mask into the 1 KB
                // window exactly as HAL FLASH_Program_OTPWord does.
                crate::system::queue_flash_program(
                    WB0_OTP_BASE.wrapping_add(byte_off & 0x3FF), self.data4(), 1);
                self.begin(TICKS_OTP);
            }
            CMD_MASSREAD => {
                self.pending_readok = true;
                self.begin(TICKS_QUICK);
            }
            CMD_KEYWRITE => {
                // Protection keys already staged in DATA0..3 (HAL
                // reads them back for the level); nothing else moves.
                self.begin(TICKS_QUICK);
            }
            CMD_SLEEP => {
                self.sleeping = true;
                self.begin(TICKS_QUICK);
            }
            CMD_WAKEUP => {
                self.sleeping = false;
                self.begin(TICKS_QUICK);
            }
            _ => self.refuse(sys, F_ILLCMD),
        }
    }
}

impl Peripheral for FlashCtrl {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn tick(&mut self, sys: &System) {
        if self.busy_ticks > 0 {
            self.busy_ticks -= 1;
            if self.busy_ticks == 0 {
                self.complete();
            }
        }
        self.maybe_pend(sys);
    }
    /// JS driver applied the queued erase (or program — one confirm
    /// channel serves both queues): complete the running command.
    fn flash_erase_applied(&mut self) {
        if self.busy_ticks > 0 { self.complete(); }
    }
    fn flash_program_applied(&mut self) {
        if self.busy_ticks > 0 { self.complete(); }
    }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            // IRQSTAT: masked view of the raw flags.
            0x08 => {
                self.maybe_pend(sys);
                self.raw() & !self.store[3]
            }
            0x04 | 0x0C | 0x10 | 0x14 | 0x18 | 0x24 | 0x34 | 0x38 | 0x40..=0x4C => {
                self.store[(offset / 4) as usize]
            }
            _ => 0, // COMMAND reads 0
        }
    }
    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => self.execute(sys, value & 0xFF),
            // IRQSTAT + IRQRAW are both write-1-to-clear on the raw
            // latch (HAL CLEAR_IT sets IRQSTAT, CLEAR_FLAG sets
            // IRQRAW; both land on the same flags).
            0x08 | 0x10 => { self.store[4] &= !(value & F_ALL); }
            0x0C => {
                self.store[3] = value;
                self.maybe_pend(sys);
            }
            0x04 | 0x14 | 0x18 | 0x24 | 0x34 | 0x38 | 0x40..=0x4C => {
                self.store[(offset / 4) as usize] = value;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const F_CMDDONE: u32 = 1 << 0;
    const F_CMDSTART: u32 = 1 << 1;
    const F_CMDERR: u32 = 1 << 2;
    const F_ILLCMD: u32 = 1 << 3;
    const F_READOK: u32 = 1 << 4;
    const F_SLEEPERR: u32 = 1 << 5;

    fn fresh() -> (std::rc::Rc<crate::system::System>, Box<dyn Peripheral>) {
        let sys = crate::system::test_dummy_system();
        // Drain leftovers on the shared queues (parallel-test hygiene,
        // same pattern as flash.rs tests).
        while crate::system::take_flash_erase().is_some() {}
        while crate::system::take_flash_program().is_some() {}
        (sys, FlashCtrl::new("FLASH_CTRL").unwrap())
    }

    fn fc(p: &mut dyn Peripheral) -> &mut FlashCtrl {
        p.as_any_mut().downcast_mut::<FlashCtrl>().unwrap()
    }

    /// HAL FLASH_Program_Word shape: clear flags (w1c IRQRAW), load
    /// ADDRESS = ((addr - 0x10040000) >> 2), DATA0, COMMAND=0x33.
    fn hal_write_word(sys: &crate::system::System, p: &mut dyn Peripheral, addr: u32, data: u32) {
        p.write(sys, 0x10, F_CMDDONE | F_CMDSTART | F_CMDERR | F_ILLCMD);
        p.write(sys, 0x18, (addr - 0x1004_0000) >> 2);
        p.write(sys, 0x40, data);
        p.write(sys, 0x00, 0x33);
    }

    // WB0 FLASH_CTRL: CONFIG wait-state RMW round-trips (the
    // HAL_RCC_ClockConfig confirm read), COMMAND stores nothing,
    // status reads 0.
    #[test]
    fn flash_ctrl_config_roundtrip() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = FlashCtrl::new("FLASH_CTRL").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<FlashCtrl>().unwrap();
        let v = (p.read(&sys, 0x04) & !0x30) | 0x10;
        p.write(&sys, 0x04, v);
        assert_eq!(p.read(&sys, 0x04) & 0x30, 0x10, "CONFIG wait-state bits round-trip");
        p.write(&sys, 0x00, 0xDEAD);
        assert_eq!(p.read(&sys, 0x00), 0, "COMMAND reads back 0 (not executed)");
        assert_eq!(p.read(&sys, 0x08), 0, "IRQSTAT reads 0 (masked view of the ILLCMD latch)");
        assert!(FlashCtrl::new("FLASH").is_none(), "only FLASH_CTRL claims");
    }

    // Pin: WRITE queues exactly one word at base + (ADDRESS<<2) with
    // DATA0, CMDSTART reads while busy, CMDDONE only after the JS
    // confirm (flash_program_applied).
    #[test]
    fn wb0_write_word_queues_program_and_completes_on_apply() {
        let (sys, mut p) = fresh();
        hal_write_word(&sys, &mut *p, 0x1004_0000 + 0x1234, 0xDEAD_BEEF);
        let raw = p.read(&sys, 0x10);
        assert_ne!(raw & F_CMDSTART, 0, "CMDSTART set while the write runs");
        assert_eq!(raw & F_CMDDONE, 0, "CMDDONE clear until applied");
        assert_eq!(
            crate::system::take_flash_program(),
            Some((0x1004_0000 + 0x1234, [0xDEAD_BEEF, 0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF], 1)),
            "WRITE queues (addr, DATA0..3, 1)"
        );
        p.flash_program_applied();
        let raw = p.read(&sys, 0x10);
        assert_ne!(raw & F_CMDDONE, 0, "CMDDONE after the JS confirm");
        // RM0505: CMDSTART "goes and stays high until it is cleared" —
        // completion does NOT drop it; only the w1c clear does.
        assert_ne!(raw & F_CMDSTART, 0, "CMDSTART stays until cleared (RM0505)");
        p.write(&sys, 0x10, F_CMDSTART);
        assert_eq!(p.read(&sys, 0x10) & F_CMDSTART, 0, "w1c clears CMDSTART");
    }

    // Pin: BURSTWRITE queues 4 words (DATA0..3) in order, n=4.
    #[test]
    fn wb0_burst_write_queues_four_words() {
        let (sys, mut p) = fresh();
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x18, (0x2000 >> 2) as u32);
        p.write(&sys, 0x40, 1);
        p.write(&sys, 0x44, 2);
        p.write(&sys, 0x48, 3);
        p.write(&sys, 0x4C, 4);
        p.write(&sys, 0x00, 0xCC);
        assert_eq!(
            crate::system::take_flash_program(),
            Some((0x1004_0000 + 0x2000, [1, 2, 3, 4], 4)),
            "BURSTWRITE queues 4 words"
        );
        p.flash_program_applied();
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "CMDDONE after burst confirm");
    }

    // Pin: CONFIG DIS_GROUP_WRITE=1 blocks the burst and results in
    // a SINGLE write (RM0505 §9.3.2): DATA0 lands at ADDRESS with
    // n=1, no CMDERR; a word WRITE still runs.
    #[test]
    fn wb0_dis_group_write_burst_lands_single_word() {
        let (sys, mut p) = fresh();
        p.write(&sys, 0x04, 0x10 | (1 << 2)); // WAIT_STATE=1, DIS_GROUP_WRITE
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x18, 4); // word 4 (byte +0x10)
        p.write(&sys, 0x40, 0xCAFE_0001);
        p.write(&sys, 0x44, 0xCAFE_0002);
        p.write(&sys, 0x48, 0xCAFE_0003);
        p.write(&sys, 0x4C, 0xCAFE_0004);
        p.write(&sys, 0x00, 0xCC);
        let raw = p.read(&sys, 0x10);
        assert_eq!(raw & F_CMDERR, 0, "DIS_GROUP_WRITE single-write is not an error");
        assert_eq!(
            crate::system::take_flash_program(),
            Some((0x1004_0000 + 0x10, [0xCAFE_0001, 0xCAFE_0002, 0xCAFE_0003, 0xCAFE_0004], 1)),
            "burst blocked -> single write of DATA0 at ADDRESS"
        );
        p.flash_program_applied();
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "single write completes on confirm");
        hal_write_word(&sys, &mut *p, 0x1004_0000, 0xCAFE);
        assert!(crate::system::take_flash_program().is_some(), "word write unaffected");
    }

    // Pin: OTPWRITE queues its single word at the OTP window
    // (0x10001800 + (ADDRESS<<2)) — the JS apply lands it in the
    // mem.rs OTP backing store (see
    // cpu::mem::wb0_otp_program_applies_nor_and_reads_back).
    #[test]
    fn wb0_otpwrite_queues_at_otp_base() {
        let (sys, mut p) = fresh();
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x18, 4); // word 4 (byte +0x10)
        p.write(&sys, 0x40, 0x5A5A_A5A5);
        p.write(&sys, 0x00, 0xEE); // OTPWRITE
        assert_eq!(
            crate::system::take_flash_program(),
            Some((0x1000_1800 + 0x10, [0x5A5A_A5A5, 0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF], 1)),
            "OTPWRITE queues (OTP base + ADDRESS<<2, DATA0..3, 1)"
        );
        p.flash_program_applied();
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "CMDDONE after OTP apply");
        assert_ne!(p.read(&sys, 0x10) & F_CMDSTART, 0, "CMDSTART stays until w1c (RM0505)");
    }

    // Pin (§177 residual 2, census): the OTP window is exactly 1 KB
    // (RM0505 Table 20: User OTP 0x10001800-0x10001BFF; DS14210 §3.4.4;
    // SEGGER ST_STM32WB0 bank table) and RM0505 §9.4.6 freezes the
    // ADDRESS page bits on OTPWRITE (ADDRESS[16:9] don't care; HAL
    // FLASH_Program_OTPWord masks the byte offset to the 1 KB window
    // before >>2). So ADDRESS word bits above [7:0] are ignored at
    // the register: 0x204 queues word 4 (byte +0x10), not a past-store
    // address. (Absolute applies outside the window still drop in
    // mem.rs — see wb0_otp_program_applies_nor_and_reads_back.)
    // Fail-pre: queued at OTP base + 0x810.
    #[test]
    fn wb0_otpwrite_address_high_bits_are_dont_care() {
        let (sys, mut p) = fresh();
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x18, 0x204); // word offset with page bits set
        p.write(&sys, 0x40, 0x0BAD_F00D);
        p.write(&sys, 0x00, 0xEE); // OTPWRITE
        assert_eq!(
            crate::system::take_flash_program(),
            Some((0x1000_1800 + 0x10, [0x0BAD_F00D, 0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF], 1)),
            "OTPWRITE ignores ADDRESS page bits (masked into the 1 KB window)"
        );
        p.flash_program_applied();
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "CMDDONE after masked OTP apply");
    }

    // Pin: ERASE_PAGES queues the 2 KB page at base + (ADDRESS<<2)
    // (HAL loads ADDRESS = ((page*0x800)>>2)); BSY equivalent is
    // CMDSTART; the erase confirm completes it.
    #[test]
    fn wb0_page_erase_queues_2k_page_and_completes_on_apply() {
        let (sys, mut p) = fresh();
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x18, ((7 * 0x800) >> 2) as u32); // page 7
        p.write(&sys, 0x00, 0x11);
        assert_ne!(p.read(&sys, 0x10) & F_CMDSTART, 0, "erase running");
        assert_eq!(
            crate::system::take_flash_erase(),
            Some((0x1004_0000 + 7 * 0x800, 0x800)),
            "page erase queues one 2 KB page"
        );
        p.flash_erase_applied();
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "CMDDONE after erase confirm");
    }

    // Pin: MASSERASE queues the whole family window (the JS driver
    // clamps to the loaded image, flash.rs MER precedent).
    #[test]
    fn wb0_mass_erase_queues_full_array() {
        let (sys, mut p) = fresh();
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x00, 0x22);
        assert_eq!(
            crate::system::take_flash_erase(),
            Some((0x1004_0000, 0x80000)),
            "mass erase queues the full window"
        );
        p.flash_erase_applied();
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "CMDDONE after mass-erase confirm");
    }

    // Pin: an unknown COMMAND byte latches ILLCMD (+ CMDDONE so a
    // HAL-style poller terminates into its error path) and queues
    // nothing on either channel.
    #[test]
    fn wb0_illegal_command_sets_illcmd_no_queue() {
        let (sys, mut p) = fresh();
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x00, 0x42);
        let raw = p.read(&sys, 0x10);
        assert_ne!(raw & F_ILLCMD, 0, "ILLCMD latched");
        assert_ne!(raw & F_CMDDONE, 0, "sequence ended");
        assert_eq!(crate::system::take_flash_program(), None, "no program queued");
        assert_eq!(crate::system::take_flash_erase(), None, "no erase queued");
    }

    // Pin: a COMMAND issued while an op is busy latches CMDERR and is
    // dropped; the running op still completes normally afterwards.
    #[test]
    fn wb0_command_while_busy_sets_cmderr_and_is_dropped() {
        let (sys, mut p) = fresh();
        hal_write_word(&sys, &mut *p, 0x1004_0000, 0x1111_2222);
        assert!(crate::system::take_flash_program().is_some(), "first op queued");
        p.write(&sys, 0x00, 0x33); // second WRITE while busy
        let raw = p.read(&sys, 0x10);
        assert_ne!(raw & F_CMDERR, 0, "busy command latches CMDERR");
        assert_eq!(raw & F_CMDDONE, 0, "first op still running (no false CMDDONE)");
        assert_eq!(crate::system::take_flash_program(), None, "second op dropped");
        p.flash_program_applied();
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "first op completes");
    }

    // Pin: the busy window is tick-counted when no JS confirm arrives
    // (flash.rs MER contract): a WRITE completes exactly at its tick
    // count, CMDSTART held until then.
    #[test]
    fn wb0_busy_window_completes_on_ticks() {
        let (sys, mut p) = fresh();
        hal_write_word(&sys, &mut *p, 0x1004_0000, 0x3333);
        let _ = crate::system::take_flash_program();
        for i in 0..15 {
            p.tick(&sys);
            assert_eq!(p.read(&sys, 0x10) & F_CMDDONE, 0, "still busy at tick {}", i + 1);
        }
        p.tick(&sys);
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "WRITE completes at tick 16");
        assert_ne!(p.read(&sys, 0x10) & F_CMDSTART, 0, "CMDSTART stays until w1c (RM0505)");
    }

    // Pin: SLEEP completes; commands other than WAKEUP latch the
    // sleep-error bit (IRQRAW bit5) and queue nothing; WAKEUP
    // re-enables programming.
    #[test]
    fn wb0_sleep_gates_program_until_wakeup() {
        let (sys, mut p) = fresh();
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x00, 0xAA); // SLEEP
        for _ in 0..4 { p.tick(&sys); }
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "SLEEP completes");
        p.write(&sys, 0x10, F_CMDDONE);
        hal_write_word(&sys, &mut *p, 0x1004_0000, 0x9999);
        let raw = p.read(&sys, 0x10);
        assert_ne!(raw & F_SLEEPERR, 0, "sleep-error bit latched");
        assert_eq!(raw & F_CMDDONE, 0, "no completion while asleep");
        assert_eq!(crate::system::take_flash_program(), None, "nothing queued asleep");
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x00, 0xBB); // WAKEUP
        for _ in 0..4 { p.tick(&sys); }
        hal_write_word(&sys, &mut *p, 0x1004_0000, 0x9999);
        assert!(crate::system::take_flash_program().is_some(), "programmable after WAKEUP");
    }

    // Pin: IRQSTAT is the masked view of IRQRAW (reset mask 0x3F
    // hides everything); unmasking reveals the flag; w1c on either
    // register clears the raw bit (HAL __HAL_FLASH_CLEAR_FLAG/IT).
    #[test]
    fn wb0_irqstat_masked_view_and_w1c_clears() {
        let (sys, mut p) = fresh();
        hal_write_word(&sys, &mut *p, 0x1004_0000, 0x55);
        let _ = crate::system::take_flash_program();
        p.flash_program_applied();
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "raw CMDDONE set");
        assert_eq!(p.read(&sys, 0x08), 0, "IRQSTAT masked at reset (0x3F)");
        p.write(&sys, 0x0C, 0x3E); // unmask CMDDONE
        assert_eq!(p.read(&sys, 0x08) & F_CMDDONE, F_CMDDONE, "unmasked flag reaches IRQSTAT");
        p.write(&sys, 0x10, F_CMDDONE); // w1c via IRQRAW (HAL CLEAR_FLAG)
        assert_eq!(p.read(&sys, 0x10) & F_CMDDONE, 0, "IRQRAW w1c clears");
        hal_write_word(&sys, &mut *p, 0x1004_0000, 0x66);
        let _ = crate::system::take_flash_program();
        p.flash_program_applied();
        p.write(&sys, 0x0C, 0x3E);
        p.write(&sys, 0x08, F_CMDDONE); // w1c via IRQSTAT (HAL CLEAR_IT)
        assert_eq!(p.read(&sys, 0x10) & F_CMDDONE, 0, "IRQSTAT w1c clears the raw bit");
    }

    // Pin: KEYWRITE (protection keys already staged in DATA0..3 by
    // HAL_FLASHEx_Protection_Config) and MASSREAD complete on ticks
    // with no queue traffic; MASSREAD also latches READOK.
    #[test]
    fn wb0_keywrite_and_massread_complete_without_queue() {
        let (sys, mut p) = fresh();
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x40, 0xAAAA_AAAA);
        p.write(&sys, 0x44, 0xAAAA_AAAA);
        p.write(&sys, 0x48, 0xC7EF_584D); // FLASH_DATAKEY2
        p.write(&sys, 0x4C, 0xB3A2_1096); // FLASH_DATAKEY3
        p.write(&sys, 0x00, 0xFF); // KEYWRITE
        assert_eq!(p.read(&sys, 0x10) & F_CMDDONE, 0, "KEYWRITE busy");
        for _ in 0..4 { p.tick(&sys); }
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "KEYWRITE completes");
        assert_eq!(p.read(&sys, 0x40), 0xAAAA_AAAA, "key words stay readable (HAL level read)");
        assert_eq!(crate::system::take_flash_program(), None, "no queue traffic");
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x00, 0x55); // MASSREAD
        for _ in 0..4 { p.tick(&sys); }
        let raw = p.read(&sys, 0x10);
        assert_ne!(raw & F_CMDDONE, 0, "MASSREAD completes");
        assert_ne!(raw & F_READOK, 0, "READOK latched");
        let _ = fc(&mut *p);
    }

    // Pin: PAGEPROT segment (RM0505 §9.3.9: SIZE[7:0] pages from
    // OFFSET[15:8]) blocks WRITE and ERASE of covered pages — the
    // command completes (CMDDONE) but nothing queues; clearing the
    // segment re-enables both. MASSERASE is not segment-gated.
    #[test]
    fn wb0_pageprot_blocks_write_and_erase() {
        let (sys, mut p) = fresh();
        p.write(&sys, 0x34, (2 << 8) | 1); // SEG0: offset page 2, size 1
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x18, 2 * 512); // page 2, word 0
        p.write(&sys, 0x40, 0x1234_5678);
        p.write(&sys, 0x00, 0x33); // WRITE into protected page
        assert_eq!(crate::system::take_flash_program(), None, "protected WRITE queues nothing");
        for _ in 0..4 { p.tick(&sys); }
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "blocked WRITE still completes");
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x00, 0x11); // ERASE protected page
        assert_eq!(crate::system::take_flash_erase(), None, "protected ERASE queues nothing");
        for _ in 0..4 { p.tick(&sys); }
        assert_ne!(p.read(&sys, 0x10) & F_CMDDONE, 0, "blocked ERASE still completes");
        // Unprotected page still programs under the same segment.
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x18, 3 * 512); // page 3
        p.write(&sys, 0x00, 0x33);
        assert!(crate::system::take_flash_program().is_some(), "page 3 WRITE queues");
        p.flash_program_applied();
        // Clearing the segment re-enables page 2.
        p.write(&sys, 0x34, 0);
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x18, 2 * 512);
        p.write(&sys, 0x00, 0x11);
        assert_eq!(crate::system::take_flash_erase(), Some((0x1004_0000 + 2 * 0x800, 0x800)),
            "unprotected ERASE queues the page");
        p.flash_erase_applied();
    }

    // Pin: BURSTWRITE aligns ADDRESS down to 16 bytes (RM0505:
    // ADDRESS[1:0] considered 0) and page ERASE aligns down to the
    // 2 KB page containing ADDRESS.
    #[test]
    fn wb0_burst_and_erase_address_alignment() {
        let (sys, mut p) = fresh();
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x18, (0x2000 >> 2) + 5); // byte +0x2014, unaligned
        p.write(&sys, 0x40, 1);
        p.write(&sys, 0x44, 2);
        p.write(&sys, 0x48, 3);
        p.write(&sys, 0x4C, 4);
        p.write(&sys, 0x00, 0xCC);
        assert_eq!(
            crate::system::take_flash_program(),
            Some((0x1004_0000 + 0x2010, [1, 2, 3, 4], 4)),
            "burst queues at the 16-byte-aligned base"
        );
        p.flash_program_applied();
        p.write(&sys, 0x10, 0xF);
        p.write(&sys, 0x18, (0x3800 >> 2) + 100); // mid page 7
        p.write(&sys, 0x00, 0x11);
        assert_eq!(
            crate::system::take_flash_erase(),
            Some((0x1004_0000 + 7 * 0x800, 0x800)),
            "erase queues the containing page"
        );
        p.flash_erase_applied();
    }
}
