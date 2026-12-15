use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};

use crate::system::System;
use super::Peripheral;

// STM32U5 OCTOSPI1/OCTOSPI2 (+OCTOSPIM/DLYB manager blocks), modeled
// from the TF-M BL2 BSP/HAL census (tfm_e2e2, disasm of
// BSP_OSPI_NOR_Init / MX25LM51245G_* / HAL_OSPI_* in bl2.elf):
//
// Register map (SVD STM32U585 OCTOSPI1; OCTOSPI2 derived spellings):
//   CR+0x00 DCR1+0x08 DCR2+0x0C DCR3+0x10 DCR4+0x14 SR+0x20 FCR+0x24
//   DLR+0x40 AR+0x48 DR+0x50 PSMKR+0x80 PSMAR+0x88 PIR+0x90 CCR+0x100
//   TCR+0x108 IR+0x110 ABR+0x120 LPTR+0x130 WPCCR+0x140 WPTCR+0x148
//   WPIR+0x150 WPABR+0x160 WCCR+0x180 WTCR+0x188 WIR+0x190 WABR+0x1A0
//   HLCR+0x200
// SR: TEF0 TCF1 FTF2 SMF3 TOF4 BUSY5 FLEVEL[13:8] (SVD-verified).
//
// Transfer model (synchronous completion at programming, like QSPI):
// HAL_OSPI_Command programs CCR (mode/dmode/address-size) and IR
// (instruction byte) via OSPI_ConfigCmd — CCR is written BEFORE IR
// in that flow, so execution triggers when the second of the pair
// lands after the previous transfer (ccr_fresh/ir_fresh pair).
// DMODE==0 completes command-only (TCF). DMODE!=0 indirect reads
// stage DLR+1 bytes (DR reads pop access-width bytes, LE); indirect
// writes collect DR bytes and commit to the bound flash image at
// completion. Auto-poll (CR.FMODE=2 writes from HAL_OSPI_AutoPolling)
// evaluates the status register against PSMKR/PSMAR immediately
// (device status 0x00 = ready, so SMF/TCF latch). CR.FMODE=3 sets
// the memory-mapped window live (OCTOSPI1 @0x70000000, OCTOSPI2
// @0x90000000 — mem.rs serves reads from the bound image).
//
// Device side: a bound external-flash image (octospi_register_flash,
// pre-init, QSPI pattern) backs reads/writes/erases. Unbound reads
// return erased 0xFF; register commands (RDSR 0x05, JEDEC 0x9F,
// RDSR2 0x35) answer from the MX25L51245G device model regardless.

static OCTO_FLASH: LazyLock<Mutex<HashMap<String, Vec<u8>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn octospi_register_flash(name: &str, data: &[u8]) {
    OCTO_FLASH.lock().unwrap().insert(name.to_string(), data.to_vec());
}

pub fn octospi_clear_flash() {
    OCTO_FLASH.lock().unwrap().clear();
}

#[cfg(test)]
pub fn octospi_flash_image(name: &str) -> Option<Vec<u8>> {
    OCTO_FLASH.lock().unwrap().get(name).cloned()
}

pub struct Octospi {
    name: String,
    regs: [u32; 256],
    // SR latches (composed on read; storage word holds the rest).
    tcf: bool,
    smf: bool,
    // Active indirect transfer.
    mode: u8, // 0 none, 1 read (staged), 2 write (collecting)
    addr: u32,
    remaining: u32, // write bytes still expected
    staged: VecDeque<u8>,
    write_buf: Vec<u8>,
    instr: u8,
    ccr_fresh: bool,
    ir_fresh: bool,
    mmap: bool,
    // MX25 device state: WEL latch (SR1 bit1; set by WREN 0x06,
    // cleared when a write/erase completes) and CR2 contents
    // (written via 0x71/0x72, read via 0x35; bit1 = QE).
    wel: bool,
    cfg2: [u8; 2],
    flash: Option<Vec<u8>>,
}

impl Default for Octospi {
    fn default() -> Self {
        Self {
            name: String::new(),
            regs: [0; 256],
            tcf: false,
            smf: false,
            mode: 0,
            addr: 0,
            remaining: 0,
            staged: VecDeque::new(),
            write_buf: Vec::new(),
            instr: 0,
            ccr_fresh: false,
            ir_fresh: false,
            mmap: false,
            wel: false,
            cfg2: [0, 0],
            flash: None,
        }
    }
}

impl Octospi {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // STM32N657 SVD spells the instances XSPI1/XSPI2 (census
        // 2026-12-15): same OCTOSPI-class block, mmap window
        // @0x70000000 — normalize to the OCTOSPI names every
        // consumer (flash registry, with_octospi) keys on.
        let name = match name {
            "OCTOSPI1" | "XSPI1" => "OCTOSPI1",
            "OCTOSPI2" | "XSPI2" => "OCTOSPI2",
            // H563/H573 ST SVD names the D3 instance plain "OCTOSPI"
            // (same register offsets as OCTOSPI1, SVD-verified).
            "OCTOSPI" => "OCTOSPI1",
            _ => return None,
        };
        let mut o = Self::default();
        o.name = name.to_string();
        if let Some(flash) = OCTO_FLASH.lock().unwrap().get(name) {
            o.flash = Some(flash.clone());
        }
        Some(Box::new(o))
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    #[cfg(test)]
    pub fn with_flash(name: &str, flash: Vec<u8>) -> Self {
        let mut o = Self::default();
        o.name = name.to_string();
        o.flash = Some(flash);
        o
    }

    fn reg(&self, off: u32) -> u32 {
        self.regs.get((off / 4) as usize).copied().unwrap_or(0)
    }
    fn set_reg(&mut self, off: u32, v: u32) {
        if let Some(r) = self.regs.get_mut((off / 4) as usize) {
            *r = v;
        }
    }

    fn data_len(&self) -> u32 {
        self.reg(0x40).wrapping_add(1)
    }

    /// Memory-mapped window read (image offset, LE-assembled like QSPI).
    pub fn mmap_read(&self, offset: u32) -> u32 {
        if !self.mmap {
            return 0xFFFF_FFFF;
        }
        match &self.flash {
            Some(flash) => {
                let a = offset as usize;
                let mut b = [0xFFu8; 4];
                for i in 0..4 {
                    b[i] = *flash.get(a + i).unwrap_or(&0xFF);
                }
                u32::from_le_bytes(b)
            }
            None => 0xFFFF_FFFF,
        }
    }

    pub fn mmap_live(&self) -> bool {
        self.mmap
    }

    /// MX25 SR1: WIP=0 (ready), WEL = write-enable latch.
    fn device_status(&self) -> u8 {
        if self.wel { 0x02 } else { 0x00 }
    }

    /// Status byte the auto-poll compares against PSMKR/PSMAR:
    /// follows the programmed instruction (0x35 -> CR2, else SR1).
    fn poll_status(&self) -> u8 {
        match self.instr {
            0x35 | 0x71 | 0x72 => self.cfg2[0],
            _ => self.device_status(),
        }
    }

    fn staged_bytes(&self, instr: u8, addr: u32, len: u32) -> Vec<u8> {
        // Register-class commands answer from the device model.
        let cfg2 = self.cfg2;
        let dev: Option<&[u8]> = match instr {
            0x05 => Some(&[self.device_status()]),
            // Security register read (0x48 STR / 0x2B DTR first byte):
            // BSP_OSPI_NOR_GetStatus rejects nonzero lock bits
            // (byte0 & 0x60 / & 0x0C) — unlocked part reads zeros.
            0x48 | 0x2B => Some(&[0x00, 0x00, 0x00]),
            0x35 | 0x71 | 0x72 => Some(&cfg2),
            0x15 => Some(&[0x00, 0x00]),
            0x9F => Some(&[0xC2, 0x25, 0x3A, 0x00, 0x00, 0x00]),
            _ => None,
        };
        if let Some(d) = dev {
            return (0..len).map(|i| d.get(i as usize).copied().unwrap_or(0xFF)).collect();
        }
        match &self.flash {
            Some(f) => (0..len)
                .map(|i| f.get(addr as usize + i as usize).copied().unwrap_or(0xFF))
                .collect(),
            None => vec![0xFF; len as usize],
        }
    }

    fn commit_write(&mut self) {
        let buf = std::mem::take(&mut self.write_buf);
        // CR2 write (0x71 STR / 0x72 DTR): first two bytes land in the
        // configuration register the 0x35 readback/poll observes.
        if self.instr == 0x71 || self.instr == 0x72 {
            for (i, b) in buf.iter().take(2).enumerate() {
                self.cfg2[i] = *b;
            }
        }
        self.wel = false; // write completes: latch drops
        if let Some(f) = &mut self.flash {
            let a = self.addr as usize;
            for (i, b) in buf.iter().enumerate() {
                if let Some(slot) = f.get_mut(a + i) {
                    *slot = *b;
                }
            }
        }
    }

    fn erase_range(&mut self, addr: u32, len: u32) {
        if let Some(f) = &mut self.flash {
            let a = addr as usize;
            for i in 0..len as usize {
                if let Some(slot) = f.get_mut(a + i) {
                    *slot = 0xFF;
                }
            }
        }
    }

    /// Execute one programmed transfer (CCR+IR pair complete).
    fn execute(&mut self, ccr: u32) {
        let dmode = (ccr >> 24) & 7;
        let admode = (ccr >> 8) & 7;
        // Instruction byte: ISIZE>=1 (2+ byte instructions, DTR) puts
        // the FIRST byte in IR[15:8] (bytes go out MSB-first: BL2's
        // ReadCfg2Register programs IR=0x718E = 0x71 + complement).
        let ir = self.reg(0x110);
        self.instr = if (ccr >> 4) & 3 >= 1 {
            ((ir >> 8) & 0xFF) as u8
        } else {
            (ir & 0xFF) as u8
        };
        self.addr = if admode != 0 { self.reg(0x48) } else { 0 };
        self.tcf = false;
        self.smf = false;
        self.staged.clear();
        self.write_buf.clear();
        // Erases apply immediately (command-only or with address phase).
        match self.instr {
            0x06 => self.wel = true, // WREN sets the latch
            0x20 => { self.erase_range(self.addr, 0x1000); self.wel = false; }
            0xD8 | 0x52 => { self.erase_range(self.addr, 0x1_0000); self.wel = false; }
            0x60 | 0xC7 => {
                let n = self.flash.as_ref().map(|f| f.len()).unwrap_or(0) as u32;
                self.erase_range(0, n);
                self.wel = false;
            }
            _ => {}
        }
        if dmode == 0 {
            self.mode = 0;
            self.tcf = true;
            return;
        }
        // Data phase armed: direction comes from the CR.FMODE write
        // HAL_Receive (FMODE=1) / HAL_Transmit (FMODE=0) performs
        // after HAL_OSPI_Command returns (BL2 census). Stage/collect
        // starts there, not at CCR.
        self.mode = 3;
        self.remaining = self.data_len();
    }

    /// CR.FMODE data-phase start for an armed transfer.
    fn start_data_phase(&mut self, fmode: u32) {
        if self.mode != 3 {
            return;
        }
        match fmode {
            1 => {
                self.staged = self
                    .staged_bytes(self.instr, self.addr, self.remaining)
                    .into();
                self.mode = 1;
                self.tcf = true;
            }
            0 => {
                self.mode = 2;
            }
            _ => {}
        }
    }

    fn maybe_execute(&mut self) {
        if self.ccr_fresh && self.ir_fresh {
            let ccr = self.reg(0x100);
            self.execute(ccr);
            self.ccr_fresh = false;
            self.ir_fresh = false;
        }
    }

    fn evaluate_poll(&mut self) {
        let mask = (self.reg(0x80) & 0xFF) as u8;
        let val = (self.reg(0x88) & 0xFF) as u8;
        let st = self.poll_status();
        // CR.PMM: 0 = AND (all masked bits equal), 1 = OR (any
        // masked bit equal to its match bit).
        let matched = if self.reg(0x00) & (1 << 23) != 0 {
            (!((st ^ val) & 0xFF)) & mask != 0
        } else {
            (st & mask) == (val & mask)
        };
        if matched {
            self.smf = true;
            self.tcf = true;
        }
    }

    fn sr(&self) -> u32 {
        let mut v = self.reg(0x20) & !(1 | 2 | 4 | 8 | 32 | (0x3F << 8));
        if self.tcf {
            v |= 1 << 1; // TCF
        }
        let ftf = match self.mode {
            1 => !self.staged.is_empty(),
            2 => self.remaining > 0,
            _ => false,
        };
        if ftf {
            v |= 1 << 2; // FTF
        }
        if self.smf {
            v |= 1 << 3; // SMF
        }
        // BUSY reflects an in-flight DATA phase only. An armed
        // command (mode 3, CCR+IR latched, data phase not yet raised
        // via CR.FMODE) reads BUSY=0 — HAL_OSPI_AutoPolling waits
        // BUSY=0 between HAL_OSPI_Command and its FMODE=2 write
        // (TF-M BL2 census: armed RDSR/poll commands hung there).
        if self.mode == 2 && self.remaining > 0 {
            v |= 1 << 5; // BUSY while collecting write data
        }
        let level = match self.mode {
            1 => (self.staged.len() as u32).min(0x3F),
            2 => (self.write_buf.len() as u32).min(0x3F),
            _ => 0,
        };
        v | (level << 8)
    }

    fn read_dr(&mut self) -> u32 {
        let n = crate::system::periph_access_width().unwrap_or(4).min(4) as u32;
        let mut v: u32 = 0;
        for i in 0..n {
            let b = self.staged.pop_front().unwrap_or(0xFF);
            v |= (b as u32) << (8 * i);
        }
        v
    }

    fn write_dr(&mut self, value: u32) {
        if self.mode != 2 {
            return;
        }
        let n = crate::system::periph_access_width().unwrap_or(4).min(4) as u32;
        for i in 0..n {
            if self.remaining == 0 {
                break;
            }
            self.write_buf.push((value >> (8 * i)) as u8);
            self.remaining -= 1;
        }
        if self.remaining == 0 {
            self.commit_write();
            self.mode = 0;
            self.tcf = true;
        }
    }
}

impl Peripheral for Octospi {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x20 => self.sr(),
            0x24 => 0, // FCR write-only
            0x50 => self.read_dr(),
            _ => self.reg(offset),
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                // CR: ABORT (bit1) drops any transfer; FMODE=2 starts
                // auto-poll; FMODE=3 enters memory-mapped mode.
                if value & (1 << 1) != 0 {
                    self.mode = 0;
                    self.remaining = 0;
                    self.staged.clear();
                    self.write_buf.clear();
                    self.tcf = false;
                    self.smf = false;
                    self.set_reg(0x00, value & !(1 << 1));
                    return;
                }
                self.set_reg(0x00, value);
                match (value >> 28) & 3 {
                    2 => self.evaluate_poll(),
                    3 => self.mmap = true,
                    f => {
                        self.mmap = false;
                        self.start_data_phase(f);
                    }
                }
            }
            0x24 => {
                // FCR: write-1-to-clear SR latches.
                if value & (1 << 1) != 0 {
                    self.tcf = false;
                }
                if value & (1 << 3) != 0 {
                    self.smf = false;
                }
                if value & 1 != 0 {
                    self.set_reg(0x20, self.reg(0x20) & !1);
                }
            }
            0x50 => self.write_dr(value),
            0x100 | 0x180 => {
                // CCR / WCCR: store + mark fresh; execute when IR also
                // landed (HAL order is CCR then IR; direct guests may
                // do IR then CCR — both orders fire exactly once).
                self.set_reg(offset, value);
                self.ccr_fresh = true;
                self.maybe_execute();
            }
            0x110 | 0x150 => {
                self.set_reg(offset, value);
                self.ir_fresh = true;
                self.maybe_execute();
            }
            0x20 => {} // SR read-only
            _ => self.set_reg(offset, value),
        }
    }
}

/// OCTOSPIM manager + DLYB delay blocks (verbatim storage, with the
/// DLYB CFGR readback composition the HAL clock-period scan needs:
/// bits 27:26 = DELAYUNIT ready (0b11) and bit 31 set, bit 16 set,
/// while SetDelay/GetDelay fields (bits 14:8, 3:0) round-trip
/// verbatim).
pub struct OctospiMgr {
    regs: [u32; 64],
    dlyb: bool,
}

impl Default for OctospiMgr {
    fn default() -> Self {
        Self { regs: [0; 64], dlyb: false }
    }
}

impl OctospiMgr {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        let dlyb = match name {
            // STM32N657 SVD spells the manager XSPIM (same block).
            "OCTOSPIM" | "XSPIM" => false,
            // DLYB1/2 = fallback names; DLYBSD1/2 = U5/H5 SVD names
            // for the same delay blocks (store model, same offsets).
            "DLYB1" | "DLYB2" | "DLYBSD1" | "DLYBSD2" => true,
            _ => return None,
        };
        let mut m = Self::default();
        m.dlyb = dlyb;
        Some(Box::new(m))
    }
}

impl Peripheral for OctospiMgr {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        let base = self.regs.get((offset / 4) as usize).copied().unwrap_or(0);
        if self.dlyb && offset == 0x04 {
            // LL_DLYB_GetClockPeriod scan (BL2 census): ready = bit31
            // set AND bits[26:16]!=0 AND bits[27:26]!=0b11 (0b11 units
            // are skipped as unavailable). 0b01 + delay bit16 satisfies
            // all three at unit 0; Set/GetDelay fields unaffected.
            base | (1 << 31) | (0b01 << 26) | (1 << 16)
        } else {
            base
        }
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        if let Some(r) = self.regs.get_mut((offset / 4) as usize) {
            *r = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    static OCTO_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn prog(o: &mut Octospi, sys: &System, instr: u8, addr: u32, dlen: u32, read: bool) {
        o.write(sys, 0x00, 1); // CR EN
        o.write(sys, 0x48, addr); // AR
        o.write(sys, 0x40, dlen.wrapping_sub(1)); // DLR
        let ccr = (1 << 24) | (3 << 12) | (1 << 8); // DMODE=1, ADSIZE=3, ADMODE=1
        o.write(sys, 0x100, ccr);
        o.write(sys, 0x110, instr as u32);
        // Data phase: CR.FMODE raise (HAL_Receive=1 / HAL_Transmit=0).
        o.write(sys, 0x00, 1 | if read { 1 << 28 } else { 0 });
    }

    #[test]
    fn command_only_completes_tcf() {
        let _l = OCTO_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let mut o = Octospi::with_flash("OCTOSPI2_T1", vec![0xFF; 64]);
        o.write(&sys, 0x00, 1);
        o.write(&sys, 0x100, 0x66); // CCR: instr-mode fields zero, DMODE=0
        assert_eq!(o.read(&sys, 0x20) & 2, 0, "no execute before IR pair");
        o.write(&sys, 0x110, 0x66); // RSTEN
        let sr = o.read(&sys, 0x20);
        assert_ne!(sr & 2, 0, "TCF after command-only pair: SR={sr:#x}");
        assert_eq!(sr & 32, 0, "BUSY clear");
        o.write(&sys, 0x24, 2); // FCR CTCF
        assert_eq!(o.read(&sys, 0x20) & 2, 0, "FCR clears TCF");
    }

    #[test]
    fn indirect_read_stages_flash_and_rdsr() {
        let _l = OCTO_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        crate::system::set_access_width(4);
        let mut img = vec![0u8; 64];
        img[0x10..0x14].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        let mut o = Octospi::with_flash("OCTOSPI2_T2", img);
        prog(&mut o, &sys, 0x0B, 0x10, 4, true);
        let sr = o.read(&sys, 0x20);
        assert_ne!(sr & 2, 0, "TCF latched on read stage");
        assert_ne!(sr & 4, 0, "FTF while staged");
        assert_eq!(o.read(&sys, 0x50), 0xEFBE_ADDE, "DR word LE from image");
        // RDSR answers device status 0x00 regardless of image content.
        crate::system::set_access_width(1);
        prog(&mut o, &sys, 0x05, 0, 1, true);
        assert_eq!(o.read(&sys, 0x50) & 0xFF, 0x00, "RDSR byte = ready");
        // Security register (0x48): unlocked zeros, not image bytes
        // (BSP_OSPI_NOR_GetStatus rejects lock bits in byte0).
        prog(&mut o, &sys, 0x48, 0x10, 3, true);
        assert_eq!(o.read(&sys, 0x50) & 0xFF, 0x00, "security reg byte0 = unlocked");
        // JEDEC id.
        prog(&mut o, &sys, 0x9F, 0, 3, true);
        let id = [o.read(&sys, 0x50) & 0xFF, o.read(&sys, 0x50) & 0xFF, o.read(&sys, 0x50) & 0xFF];
        assert_eq!(id, [0xC2, 0x25, 0x3A], "JEDEC MX25 id");
    }

    #[test]
    fn indirect_write_commits_and_erase_applies() {
        let _l = OCTO_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        crate::system::set_access_width(1);
        let mut o = Octospi::with_flash("OCTOSPI2_T3", vec![0xFF; 0x2000]);
        prog(&mut o, &sys, 0x02, 0x100, 4, false);
        let sr = o.read(&sys, 0x20);
        assert_ne!(sr & 4, 0, "FTF asserts for write collect");
        assert_ne!(sr & 32, 0, "BUSY while collecting");
        for b in [0x11u32, 0x22, 0x33, 0x44] {
            o.write(&sys, 0x50, b);
        }
        let sr = o.read(&sys, 0x20);
        assert_ne!(sr & 2, 0, "TCF after last byte");
        assert_eq!(&o.flash.as_ref().unwrap()[0x100..0x104], &[0x11, 0x22, 0x33, 0x44]);
        // Sector erase (0x20) refills 0xFF.
        prog(&mut o, &sys, 0x20, 0x100, 0, false);
        assert_eq!(o.flash.as_ref().unwrap()[0x100], 0xFF, "sector erased");
    }

    #[test]
    fn auto_poll_matches_status() {
        let _l = OCTO_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let mut o = Octospi::with_flash("OCTOSPI2_T4", vec![0xFF; 16]);
        o.write(&sys, 0x88, 0x00); // PSMAR: expect status & mask == 0
        o.write(&sys, 0x80, 0x01); // PSMKR: mask WIP bit0
        o.write(&sys, 0x24, 8); // FCR clear SMF (HAL pattern)
        o.write(&sys, 0x00, 1 | (2 << 28)); // CR FMODE=2 poll
        let sr = o.read(&sys, 0x20);
        assert_ne!(sr & 8, 0, "SMF latched on match: SR={sr:#x}");
        assert_ne!(sr & 2, 0, "TCF latched on match");
        o.write(&sys, 0x24, 8);
        assert_eq!(o.read(&sys, 0x20) & 8, 0, "FCR clears SMF");
    }

    #[test]
    fn wel_latch_and_cfg2_poll() {
        let _l = OCTO_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        crate::system::set_access_width(1);
        let mut o = Octospi::with_flash("OCTOSPI2_T5", vec![0xFF; 0x2000]);
        let poll_wel = |o: &mut Octospi| {
            o.write(&sys, 0x88, 0x02); // PSMAR: WEL=1
            o.write(&sys, 0x80, 0x02); // PSMKR: mask bit1
            o.write(&sys, 0x24, 8); // FCR clear SMF
            o.write(&sys, 0x00, 1 | (2 << 28));
            o.read(&sys, 0x20) & 8 != 0
        };
        assert!(!poll_wel(&mut o), "WEL=0 before WREN: no match");
        // WREN (0x06, command-only pair) sets the latch. CCR IMODE=1,
        // ISIZE=0 (STR) — a bare 0x66 would decode as ISIZE=2/DTR.
        o.write(&sys, 0x00, 1);
        o.write(&sys, 0x100, 0x01);
        o.write(&sys, 0x110, 0x06);
        assert!(poll_wel(&mut o), "WEL=1 after WREN: poll matches (WriteEnable flow)");
        // A completed write drops the latch.
        prog(&mut o, &sys, 0x02, 0x40, 1, false);
        o.write(&sys, 0x50, 0xAA);
        assert!(!poll_wel(&mut o), "WEL cleared after write commit");
        // CR2 write (0x71) with QE (bit1) then poll via 0x35 reads back.
        o.write(&sys, 0x00, 1);
        o.write(&sys, 0x100, 0x01);
        o.write(&sys, 0x110, 0x06); // WREN again
        prog(&mut o, &sys, 0x71, 0, 2, false);
        o.write(&sys, 0x50, 0x02); // CR2 = QE set
        o.write(&sys, 0x50, 0x00);
        prog(&mut o, &sys, 0x35, 0, 1, true);
        assert_eq!(o.read(&sys, 0x50) & 0xFF, 0x02, "RDSR2 reads back CR2 QE");
        // DTR readback: IR=0x718E with ISIZE=1 must decode instr 0x71
        // (first byte in IR[15:8]) and return the CR2 pair.
        o.write(&sys, 0x00, 1);
        o.write(&sys, 0x40, 1); // DLR=1 (2 bytes)
        o.write(&sys, 0x100, (1 << 24) | (1 << 4)); // DMODE=1, ISIZE=1
        o.write(&sys, 0x110, 0x718E);
        o.write(&sys, 0x00, 1 | (1 << 28));
        crate::system::set_access_width(1);
        assert_eq!(o.read(&sys, 0x50) & 0xFF, 0x02, "DTR ReadCfg2 byte0 = CR2");
        assert_eq!(o.read(&sys, 0x50) & 0xFF, 0x00, "DTR ReadCfg2 byte1");
    }

    #[test]
    fn auto_poll_or_mode_and_mmap_lifecycle() {
        let _l = OCTO_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let mut img = vec![0xFFu8; 64];
        img[0x20..0x24].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
        let mut o = Octospi::with_flash("OCTOSPI2_T6", img);
        o.write(&sys, 0x00, 1);
        o.write(&sys, 0x100, 0x01);
        o.write(&sys, 0x110, 0x06); // WREN -> SR1 = 0x02
        // OR mode (CR.PMM bit23): match when ANY masked bit equals
        // the match value. SR1=0x02, Mask=0x03, Match=0x01: bit0
        // differs (0 vs 1), bit1 differs (1 vs 0) — no wait: bit1
        // status=1 match=0 differs; bit0 status=0 match=1 differs
        // -> no equal masked bit -> no match.
        o.write(&sys, 0x88, 0x01); // PSMAR
        o.write(&sys, 0x80, 0x03); // PSMKR
        o.write(&sys, 0x24, 8);
        o.write(&sys, 0x00, 1 | (2 << 28) | (1 << 23));
        assert_eq!(o.read(&sys, 0x20) & 8, 0, "OR mode: no equal masked bit -> no SMF");
        // Match=0x02: bit1 equal (1==1) -> OR match.
        o.write(&sys, 0x88, 0x02);
        o.write(&sys, 0x24, 8);
        o.write(&sys, 0x00, 1 | (2 << 28) | (1 << 23));
        assert_ne!(o.read(&sys, 0x20) & 8, 0, "OR mode: bit1 equal -> SMF");
        assert_ne!(o.read(&sys, 0x20) & 2, 0, "OR mode match also latches TCF");
        // AND mode (PMM=0), Match=0x01: bit0 differs -> no match.
        o.write(&sys, 0x88, 0x01);
        o.write(&sys, 0x24, 8);
        o.write(&sys, 0x00, 1 | (2 << 28));
        assert_eq!(o.read(&sys, 0x20) & 8, 0, "AND mode: bit0 mismatch -> no SMF");
        // mmap lifecycle: FMODE=3 enters, image reads live; leaving drops.
        assert!(!o.mmap_live());
        o.write(&sys, 0x00, 1 | (3 << 28));
        assert!(o.mmap_live(), "mmap live after FMODE=3");
        assert_eq!(o.mmap_read(0x20), 0x4433_2211, "mmap word from image");
        assert_eq!(o.mmap_read(0x21), 0xFF44_3322, "mmap unaligned assembly");
        o.write(&sys, 0x00, 1);
        assert!(!o.mmap_live(), "mmap dropped on FMODE!=3");
    }

    #[test]
    fn dlyb_cfgr_ready_bits_and_roundtrip() {
        let sys = test_dummy_system();
        let mut d = OctospiMgr::new("DLYB2").unwrap();
        d.write(&sys, 0x04, 0x0C | (5 << 8)); // unit 5 select (GetClockPeriod scan)
        let v = d.read(&sys, 0x04);
        assert_ne!(v & (1 << 31), 0, "ready bit31");
        assert_eq!((v >> 26) & 3, 1, "DELAYUNIT ready (!=0b11 skipped by scan)");
        assert_ne!(v & (1 << 16), 0, "nonzero delay field");
        assert_eq!((v >> 8) & 0x7F, 5, "configured fields round-trip");
        d.write(&sys, 0x04, (0x2A << 8) | 0xB);
        let v = d.read(&sys, 0x04);
        assert_eq!((v >> 8) & 0x7F, 0x2A, "taps round-trip");
        assert_eq!(v & 0xF, 0xB, "low field round-trips");
    }

    #[test]
    fn u585_map_claims_octospi_and_dlyb() {
        let sys = crate::system::test_dummy_system();
        let mut p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32u585.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        // OCTOSPI2 CR round-trips through its slot (SEC mirror guest
        // accesses land here via addr-0x10000000).
        p.write(&sys, 0x420D_2400, 4, 0x1);
        assert_eq!(p.read(&sys, 0x420D_2400, 4) & 1, 1, "OCTOSPI2 CR EN stored");
        assert_eq!(p.read(&sys, 0x520D_2400, 4) & 1, 1, "SEC_OCTOSPI2 mirrors");
        // DLYB2 CFGR ready composition through the explicit slot.
        assert_ne!(p.read(&sys, 0x420C_F404, 4) & (1 << 31), 0, "DLYB2 CFGR ready");
        assert!(OctospiMgr::new("OCTOSPIM").is_some());
        assert!(Octospi::new("OCTOSPI1").is_some());
        assert!(Octospi::new("OCTOSPI9").is_none());
    }
}
