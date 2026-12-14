use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::{LazyLock, Mutex};

use crate::system::System;
use super::Peripheral;

// 32-byte FIFO = 8 × u32, matching the real QUADSPI data FIFO.
const QSPI_FIFO_WORDS: usize = 8;

// Optional external flash backend, keyed by peripheral name. Populated by
// `qspi_register_flash()` *before* init() (mirrors the SPI/FSMC tap
// registration pattern). Guarded by a Mutex because cargo runs lib tests in
// parallel threads and they would otherwise race on the shared map.
static QSPI_FLASH: LazyLock<Mutex<HashMap<String, Vec<u8>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Register an external QSPI flash image for the named peripheral. Call this
/// before init() so the model can service indirect read/write transfers.
pub fn qspi_register_flash(name: &str, data: &[u8]) {
    QSPI_FLASH
        .lock()
        .unwrap()
        .insert(name.to_string(), data.to_vec());
}

/// Drain the flash-image registry (fresh-instance hygiene; called by
/// reset_globals so a bound image never leaks across emulator instances —
/// without this, instance N+1's Qspi::new clones instance N's image even
/// when the new harness registered nothing).
pub fn qspi_clear_flash() {
    QSPI_FLASH.lock().unwrap().clear();
}

pub struct Qspi {
    name: String,
    cr: u32,
    dcr: u32,
    sr: u32,
    dlr: u32,
    ccr: u32,
    ar: u32,
    abr: u32,
    psmkr: u32,
    psmar: u32,
    pir: u32,
    lptr: u32,
    fifo: VecDeque<u32>,
    // Active indirect transfer state.
    xfer_mode: u8, // 0 none, 1 indirect read, 2 indirect write, 3 auto-poll
    xfer_addr: u32,
    xfer_remaining: u32, // bytes not yet delivered to/from the guest
    flash: Option<Vec<u8>>,
}

impl Default for Qspi {
    fn default() -> Self {
        Self {
            name: String::new(),
            cr: 0,
            dcr: 0,
            sr: 0,
            dlr: 0,
            ccr: 0,
            ar: 0,
            abr: 0,
            psmkr: 0,
            psmar: 0,
            pir: 0,
            lptr: 0,
            fifo: VecDeque::new(),
            xfer_mode: 0,
            xfer_addr: 0,
            xfer_remaining: 0,
            flash: None,
        }
    }
}

impl Qspi {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name != "QUADSPI" {
            return None;
        }
        let mut q = Self::default();
        q.name = name.to_string();
        if let Some(flash) = QSPI_FLASH.lock().unwrap().get(name) {
            q.flash = Some(flash.clone());
        }
        Some(Box::new(q))
    }

    #[cfg(test)]
    pub fn with_flash(name: &str, flash: Vec<u8>) -> Self {
        let mut q = Self::default();
        q.name = name.to_string();
        q.flash = Some(flash);
        q
    }

    fn data_len(&self) -> u32 {
        if self.dlr == 0xFFFF_FFFF {
            1
        } else {
            self.dlr.wrapping_add(1)
        }
    }

    fn read_flash_word(&self, addr: u32) -> u32 {
        match &self.flash {
            Some(flash) => {
                let a = addr as usize;
                if a + 4 <= flash.len() {
                    u32::from_le_bytes([flash[a], flash[a + 1], flash[a + 2], flash[a + 3]])
                } else if a < flash.len() {
                    let mut b = [0u8; 4];
                    for i in 0..4 {
                        b[i] = *flash.get(a + i).unwrap_or(&0);
                    }
                    u32::from_le_bytes(b)
                } else {
                    0xFFFF_FFFF
                }
            }
            None => 0xFFFF_FFFF,
        }
    }

    fn write_flash_word(&mut self, addr: u32, value: u32) {
        if let Some(flash) = &mut self.flash {
            let a = addr as usize;
            let bytes = value.to_le_bytes();
            if a + 4 <= flash.len() {
                flash[a..a + 4].copy_from_slice(&bytes);
            } else if a < flash.len() {
                for i in 0..4 {
                    if a + i < flash.len() {
                        flash[a + i] = bytes[i];
                    }
                }
            }
        }
    }

    fn update_status(&mut self) {
        // FLEVEL/FTF are BYTE-based on silicon (SR.FLEVEL[13:8] counts
        // bytes; FTHRES is a byte threshold): a tail of one word is
        // level 4 >= FTHRES=3 and must still assert FTF or the guest's
        // word-drain loop (OpenMV4P qspi_read_cmd_qaddr_qdata) spins
        // forever with TC latched and 2 words stranded in the FIFO.
        let level = ((self.fifo.len() as u32) * 4) & 0x3F;
        self.sr = (self.sr & !0x3F00) | (level << 8);
        let thr = ((self.cr >> 8) & 0x1F) as usize;
        let thr = if thr == 0 { 1 } else { thr };
        // FT (SR bit2): read mode asserts at level >= threshold (data
        // available). Indirect-WRITE mode asserts while the FIFO has
        // room (level < capacity): HAL/OpenMV write loops poll FTF
        // before the FIRST DR write of a transfer, at level 0 — the
        // read rule never asserts there and the guest spins forever
        // (OpenMV4P qspi_write_cmd_data, 2026-12-13).
        let ft = if self.xfer_mode == 2 {
            self.fifo.len() < QSPI_FIFO_WORDS
        } else {
            (self.fifo.len() * 4) >= thr
        };
        if ft {
            self.sr |= 1 << 2; // FT
        } else {
            self.sr &= !(1 << 2);
        }
    }

    fn complete(&mut self) {
        self.sr |= 1 << 1; // TC
        self.sr &= !(1 << 5); // clear BUSY
        // Preserve a live memory-mapped window across indirect-command
        // completions (xfer_mode 4): an indirect read/write finishing
        // must NOT take the AHB window down — silicon keeps mmap live
        // until the next FMODE switch. Only indirect modes (1/2) and
        // auto-poll (3) return to idle (0).
        if self.xfer_mode != 4 {
            self.xfer_mode = 0;
        }
        self.xfer_remaining = 0;
        self.fifo.clear();
        self.update_status();
    }

    fn flush_fifo(&mut self) {
        while let Some(w) = self.fifo.pop_front() {
            self.write_flash_word(self.xfer_addr, w);
            self.xfer_addr = self.xfer_addr.wrapping_add(4);
        }
    }

    fn refill_fifo(&mut self) {
        // Fill to FIFO *capacity* (8 words), not the FTHRESH interrupt
        // threshold: silicon streams bytes into the FIFO as they arrive;
        // FTHRESH only gates the FT flag/interrupt, not the transfer.
        while self.fifo.len() < QSPI_FIFO_WORDS && self.xfer_remaining > 0 {
            let w = self.read_flash_word(self.xfer_addr);
            self.fifo.push_back(w);
            self.xfer_addr = self.xfer_addr.wrapping_add(4);
            self.xfer_remaining = self.xfer_remaining.saturating_sub(4);
        }
        self.update_status();
    }

    /// Advance an indirect read: pull flash bytes into FIFO space and
    /// latch TC (+ clear BUSY) once the last byte has landed — silicon
    /// completes the transfer into the FIFO, and the guest drains DR
    /// *after* seeing TC (HAL_QSPI_Receive polls TCF first). Latching TC
    /// only on DR drain deadlocked that pattern (OpenMV4P qspi_read_cmd
    /// polled TCF forever, SR stuck BUSY|FT). xfer_mode stays 1 until
    /// read_dr empties the FIFO so post-TC reads still pop words.
    fn advance_xfer(&mut self) {
        if self.xfer_mode != 1 {
            return;
        }
        self.refill_fifo();
        if self.xfer_remaining == 0 {
            self.sr |= 1 << 1; // TC
            self.sr &= !(1 << 5); // BUSY clears at completion
        }
    }

    fn start_xfer(&mut self) {
        if self.cr & 1 == 0 {
            return; // peripheral not enabled
        }
        // CCR layout per SVD (STM32F746 + STM32H743 agree): FMODE at
        // [27:26], DMODE at [25:24]. (The old >>28 decode matched
        // neither silicon layout — OpenMV4P's H7 guest programs
        // FMODE=01 at [27:26] (CCR=0x05000105) and the model decoded
        // FMODE=0/indirect-write, so SR TCF never latched and
        // qspi_read_cmd polled forever.)
        let fmode = (self.ccr >> 26) & 3;
        let dmode = (self.ccr >> 24) & 3;
        self.sr |= 1 << 5; // BUSY
        self.sr &= !(1 << 1); // clear TC
        match fmode {
            0 => {
                // indirect write
                if dmode != 0 {
                    self.xfer_mode = 2;
                    self.xfer_addr = self.ar;
                    self.xfer_remaining = self.data_len();
                } else {
                    self.complete(); // command-only
                }
            }
            1 => {
                // indirect read
                if dmode != 0 {
                    self.xfer_mode = 1;
                    self.xfer_addr = self.ar;
                    self.xfer_remaining = self.data_len();
                    self.refill_fifo();
                } else {
                    self.complete();
                }
            }
            2 => {
                // auto status polling
                let v = self.read_flash_word(self.ar);
                if (v & self.psmkr) == (self.psmar & self.psmkr) {
                    self.sr |= 1 << 3; // SMF
                }
                self.complete();
            }
            _ => {
                // Memory-mapped mode (FMODE=11): the flash image is
                // directly addressable through the AHB window
                // (0x90000000 + offset, DCR FSIZE-sized). There is no
                // transfer to run — reads are served live from the
                // image by `mmap_read` (see the cpu/mem.rs window
                // below); completing here just clears BUSY + latches TC
                // like silicon does when the mode switch settles.
                self.xfer_mode = 4; // mmap live (not an indirect xfer)
                self.complete();
                self.xfer_mode = 4; // complete() clears it; restore
            }
        }
    }

    /// Memory-mapped window read (AHB 0x90000000 + byte offset into the
    /// flash image). Live while the last completed mode switch was
    /// memory-mapped (xfer_mode == 4); inert 0xFFFFFFFF otherwise (no
    /// image mapped — silicon reads erased/unmapped as all-ones too).
    /// Unaligned offsets assemble LE from the image bytes (the AHB
    /// fabric serves byte/halfword/word accesses alike).
    pub fn mmap_read(&self, offset: u32) -> u32 {
        if self.xfer_mode != 4 {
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

    /// Whether the memory-mapped window is live (scope probe).
    pub fn mmap_live(&self) -> bool {
        self.xfer_mode == 4
    }

    fn read_dr(&mut self) -> u32 {
        if self.xfer_mode != 1 {
            return 0;
        }
        if self.fifo.is_empty() {
            if self.xfer_remaining > 0 {
                self.refill_fifo();
            } else {
                // Transfer fully drained AND the guest keeps reading:
                // silicon holds the last word on the bus (no underrun
                // flag on QSPI) — but the model's complete() already
                // cleared the FIFO. Return the last word is wrong too
                // (no shadow kept); the honest answer is completion:
                // TC already latched, BUSY clear, read 0 past the end.
                self.complete();
                return 0;
            }
        }
        let w = self.fifo.pop_front().unwrap_or(0);
        self.update_status();
        // Completion when the FIFO drains AND nothing remains: TC
        // latches, BUSY falls — BUT the just-popped word is still the
        // return value (silicon presents the word WITH the flag, not
        // after it). complete() here would clear the FIFO (already
        // empty — harmless) and latch TC alongside the word.
        if self.fifo.is_empty() && self.xfer_remaining == 0 {
            // Latch TC/BUSY-clear WITHOUT clearing anything else (the
            // word is already popped into `w`).
            self.sr |= 1 << 1; // TC
            self.sr &= !(1 << 5); // clear BUSY
            self.xfer_mode = 0;
            self.update_status();
        }
        w
    }

    fn write_dr(&mut self, value: u32) {
        if self.xfer_mode != 2 {
            return;
        }
        self.fifo.push_back(value);
        self.xfer_remaining = self.xfer_remaining.saturating_sub(4);
        if self.fifo.len() >= QSPI_FIFO_WORDS || self.xfer_remaining == 0 {
            self.flush_fifo();
        }
        self.update_status();
        if self.xfer_remaining == 0 {
            self.complete();
        }
    }
}

impl Peripheral for Qspi {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr,
            0x04 => self.dcr,
            0x08 => {
                self.advance_xfer();
                self.update_status();
                self.sr
            }
            0x0C => 0, // FCR is write-only (flag clear)
            0x10 => self.dlr,
            0x14 => self.ccr,
            0x18 => self.ar,
            0x1C => self.abr,
            0x20 => self.read_dr(),
            0x24 => self.psmkr,
            0x28 => self.psmar,
            0x2C => self.pir,
            0x30 => self.lptr,
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                self.cr = value & 0xFC7F_0F1F;
                if self.cr & (1 << 1) != 0 {
                    // ABORT: clear all status flags and pending transfer
                    self.sr &= !((1 << 5) | (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4));
                    self.fifo.clear();
                    self.xfer_mode = 0;
                    self.xfer_remaining = 0;
                    self.cr &= !(1 << 1);
                }
            }
            0x04 => self.dcr = value & 0x00FF_FFFF,
            0x08 => {} // SR is read-only
            0x0C => {
                // FCR: clear the flagged bits
                self.sr &= !(value & 0x1F);
                self.update_status();
            }
            0x10 => self.dlr = value,
            0x14 => {
                self.ccr = value;
                // CCR programs AR-sized addressing: silicon latches the
                // transfer when the CCR is written (AR must be programmed
                // FIRST — the guest order is AR-then-CCR; a CCR write with
                // a stale AR targets the previous address, which is why
                // the firmware sequence matters, not just the values).
                self.start_xfer();
            }
            0x18 => self.ar = value,
            0x1C => self.abr = value,
            0x20 => self.write_dr(value),
            0x24 => self.psmkr = value,
            0x28 => self.psmar = value,
            0x2C => self.pir = value,
            0x30 => self.lptr = value,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    // The flash map is process-global; serialize QSPI tests that touch it.
    static QSPI_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn registers_read_write() {
        let _l = QSPI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let mut q = Qspi::with_flash("QUADSPI_T1", vec![]);
        q.write(&sys, 0x00, 0x0000_0001); // EN
        assert_eq!(q.read(&sys, 0x00), 0x0000_0001);
        q.write(&sys, 0x04, 0x0000_0F05); // DCR: CSHT=0xF, CKDIV=5
        assert_eq!(q.read(&sys, 0x04) & 0x00FF_FFFF, 0x0000_0F05);
        q.write(&sys, 0x10, 0x1234); // DLR
        assert_eq!(q.read(&sys, 0x10), 0x1234);
    }

    #[test]
    fn indirect_read_returns_flash_bytes() {
        let _l = QSPI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let flash = vec![
            0x11u8, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC,
        ];
        let mut q = Qspi::with_flash("QUADSPI_T2", flash);
        q.write(&sys, 0x00, 1); // CR EN
        q.write(&sys, 0x18, 0x00); // AR = 0
        q.write(&sys, 0x10, 3); // DLR = 3 -> 4 bytes
        let ccr = (1 << 26) | (1 << 24) | 0xEB; // FMODE read, DMODE 1-line, cmd 0xEB
        q.write(&sys, 0x14, ccr);
        // Silicon completes into the FIFO: TC latches before any DR read.
        let sr = q.read(&sys, 0x08);
        assert!(sr & (1 << 1) != 0, "TC set before DR drain (bytes in FIFO)");
        assert!(sr & (1 << 5) == 0, "BUSY cleared at completion");
        let w0 = q.read(&sys, 0x20);
        assert_eq!(w0, 0x44_33_22_11, "first word little-endian from flash");
        let sr = q.read(&sys, 0x08);
        assert!(sr & (1 << 1) != 0, "TC stays latched while draining");
    }

    #[test]
    fn indirect_write_stores_flash_bytes() {
        let _l = QSPI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let mut q = Qspi::with_flash("QUADSPI_T3", vec![0u8; 8]);
        q.write(&sys, 0x00, 1);
        q.write(&sys, 0x18, 0x00);
        q.write(&sys, 0x10, 3); // 4 bytes
        let ccr = (0 << 26) | (1 << 24) | 0x02; // FMODE write, DMODE 1-line
        q.write(&sys, 0x14, ccr);
        q.write(&sys, 0x20, 0xDD_CC_BB_AA);
        let sr = q.read(&sys, 0x08);
        assert!(sr & (1 << 1) != 0, "TC set after write complete");
        assert!(sr & (1 << 5) == 0, "BUSY cleared");
        assert_eq!(q.read_flash_word(0), 0xDD_CC_BB_AA, "flash updated");
    }

    #[test]
    fn multi_word_transfer() {
        let _l = QSPI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let flash = vec![0u8; 16];
        let mut q = Qspi::with_flash("QUADSPI_T4", flash);
        q.write(&sys, 0x00, 1);
        q.write(&sys, 0x18, 0x00);
        q.write(&sys, 0x10, 15); // 16 bytes = 4 words
        let ccr = (1 << 26) | (1 << 24) | 0xEB; // indirect read
        q.write(&sys, 0x14, ccr);
        let w0 = q.read(&sys, 0x20);
        let w1 = q.read(&sys, 0x20);
        let w2 = q.read(&sys, 0x20);
        let w3 = q.read(&sys, 0x20);
        assert_eq!([w0, w1, w2, w3], [0, 0, 0, 0]); // blank flash
        assert!(q.read(&sys, 0x08) & (1 << 1) != 0, "TC after 4 words");
    }

    #[test]
    fn indirect_read_tc_before_drain_and_large_transfer() {
        let _l = QSPI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        // 64-byte flash image, word i = 0x1000 + i.
        let mut img = vec![0u8; 64];
        for i in 0..16u32 {
            img[(i as usize) * 4..(i as usize) * 4 + 4]
                .copy_from_slice(&(0x1000 + i).to_le_bytes());
        }
        let mut q = Qspi::with_flash("QUADSPI_T7", img);
        q.write(&sys, 0x00, 1);
        q.write(&sys, 0x10, 63); // 64 bytes: two FIFO fills
        q.write(&sys, 0x14, (1 << 26) | (1 << 24) | 0x03);
        // First poll: FIFO full (8 words), 32 bytes still in flight.
        let sr = q.read(&sys, 0x08);
        assert!(sr & (1 << 5) != 0, "BUSY while in flight");
        assert!(sr & (1 << 1) == 0, "TC not yet (bytes outstanding)");
        for i in 0..8u32 {
            assert_eq!(q.read(&sys, 0x20), 0x1000 + i, "word {i}");
        }
        // Next poll refills the rest and latches TC (still before drain).
        let sr = q.read(&sys, 0x08);
        assert!(sr & (1 << 1) != 0, "TC after final refill, before drain");
        assert!(sr & (1 << 5) == 0, "BUSY cleared");
        for i in 8..16u32 {
            assert_eq!(q.read(&sys, 0x20), 0x1000 + i, "word {i}");
        }
        assert_eq!(q.read(&sys, 0x20), 0, "past-end read returns 0");
    }

    #[test]
    fn abort_clears_flags() {
        let _l = QSPI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let mut q = Qspi::with_flash("QUADSPI_T5", vec![0u8; 16]);
        q.write(&sys, 0x00, 1);
        q.write(&sys, 0x10, 63); // 64 bytes > FIFO: still in flight after a poll
        q.write(&sys, 0x14, (1 << 26) | (1 << 24));
        assert!(q.read(&sys, 0x08) & (1 << 5) != 0, "BUSY set while in flight");
        q.write(&sys, 0x00, 1 | (1 << 1)); // ABORT
        let sr = q.read(&sys, 0x08);
        assert!(
            sr & ((1 << 5) | (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4)) == 0,
            "all flags cleared after abort"
        );
    }

    #[test]
    fn command_only_completes() {
        let _l = QSPI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let mut q = Qspi::with_flash("QUADSPI_T6", vec![]);
        q.write(&sys, 0x00, 1);
        // FMODE write, DMODE 0 (no data) -> command-only transfer completes
        q.write(&sys, 0x14, (0 << 26) | 0x06); // WREN
        let sr = q.read(&sys, 0x08);
        assert!(sr & (1 << 1) != 0, "TC set for command-only transfer");
        assert!(sr & (1 << 5) == 0, "BUSY cleared");
    }

    /// H7 CCR layout pin (OpenMV4P stall, 2026-12-13): the guest's
    /// qspi_read_cmd programs CCR=0x05000105 (FMODE=01 at [27:26],
    /// DMODE=01 at [25:24], IMODE=01, INSTR=0x05) with CR=0x311 and
    /// DLKR=0, then polls SR.TCF before reading DR. The model must
    /// decode indirect-read and latch TC on the SR poll.
    #[test]
    fn h7_ccr_layout_openmv_guest_ccr() {
        let _l = QSPI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let mut q = Qspi::with_flash("QUADSPI_H7CCR", vec![0xEF, 0x40, 0x15, 0x00, 0xAA, 0xBB, 0xCC, 0xDD]);
        q.write(&sys, 0x00, 0x311); // CR as guest (EN + DMAEN/TCIE bits)
        q.write(&sys, 0x04, 0x180100); // DCR as guest
        q.write(&sys, 0x0C, 2); // FCR: clear TC (CTCF)
        q.write(&sys, 0x10, 0); // DLKR = 0 (1 data byte)
        q.write(&sys, 0x14, 0x0500_0105); // CCR exactly as guest
        let sr = q.read(&sys, 0x08);
        assert_ne!(sr & (1 << 1), 0, "TCF latched on poll: SR={sr:#x}");
        assert_eq!(sr & (1 << 5), 0, "BUSY clear at completion: SR={sr:#x}");
        let w = q.read(&sys, 0x20);
        assert_eq!(w & 0xFF, 0xEF, "DR first byte from flash image");
    }

    /// Indirect-write FTF pin (OpenMV4P qspi_write_cmd_data): the
    /// guest polls SR.FTF (bit2) BEFORE its first DR write, at FIFO
    /// level 0. FT must assert in write mode with an empty FIFO, and
    /// the single DR byte must complete the transfer (TC latch).
    #[test]
    fn indirect_write_ftf_asserts_at_empty() {
        let _l = QSPI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let mut q = Qspi::with_flash("QUADSPI_WFTF", vec![0u8; 16]);
        q.write(&sys, 0x00, 0x311); // EN + FTHRES=3 (as guest)
        q.write(&sys, 0x10, 0); // DLKR=0 (1 byte)
        q.write(&sys, 0x14, (0 << 26) | (1 << 24) | (1 << 8) | 0x06); // FMODE=write, DMODE=single, IMODE=single, WREN-ish
        let sr = q.read(&sys, 0x08);
        assert_ne!(sr & (1 << 2), 0, "FTF asserted at empty write FIFO: SR={sr:#x}");
        q.write(&sys, 0x20, 0x5A); // single DR byte completes (DLKR=0)
        let sr = q.read(&sys, 0x08);
        assert_ne!(sr & (1 << 1), 0, "TC after DR byte: SR={sr:#x}");
        assert_eq!(q.read_flash_word(0) & 0xFF, 0x5A, "byte landed in flash");
    }

    /// Byte-level FTF pin (OpenMV4P qaddr_qdata tail): with
    /// FTHRES=3, a single-word tail (level 4 bytes) must still assert
    /// FTF so the guest's word-drain loop can pop its last word.
    #[test]
    fn read_ftf_byte_level_tail_word() {
        let _l = QSPI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let mut q = Qspi::with_flash("QUADSPI_FTFB", vec![0xAA, 0xBB, 0xCC, 0xDD, 0x11, 0x22, 0x33, 0x44]);
        q.write(&sys, 0x00, 0x311); // EN + FTHRES=3 (guest CR)
        q.write(&sys, 0x10, 3); // DLKR=3 (4 bytes = 1 word tail)
        q.write(&sys, 0x14, (1 << 26) | (1 << 24) | 0x03);
        let sr = q.read(&sys, 0x08);
        assert_ne!(sr & (1 << 2), 0, "FTF asserted for 1-word tail (4B >= thr 3): SR={sr:#x}");
        assert_eq!((sr >> 8) & 0x3F, 4, "FLEVEL counts bytes");
        assert_eq!(q.read(&sys, 0x20), 0xDDCC_BBAA, "tail word pops");
    }
}

#[cfg(test)]
mod gap10_tests {
    use super::*;
    use crate::system::test_dummy_system;

    // Memory-mapped mode: FMODE=11 switch latches mmap-live; window reads
    // come straight from the image; unmapped tail reads erased.
    #[test]
    fn mmap_window_reads_image_live() {
        let sys = test_dummy_system();
        let mut q = Qspi::with_flash("QUADSPI_MMAP", vec![0x11, 0x22, 0x33, 0x44, 0x55]);
        assert!(!q.mmap_live(), "mmap off before mode switch");
        assert_eq!(q.mmap_read(0), 0xFFFF_FFFF, "window inert before switch");
        q.write(&sys, 0x00, 1); // EN
        q.write(&sys, 0x14, (3 << 26) | (3 << 24)); // FMODE=mmap, DMODE=quad
        assert!(q.mmap_live(), "mmap live after FMODE=11");
        assert_eq!(q.mmap_read(0), 0x44332211, "image word 0 LE");
        assert_eq!(q.mmap_read(1), 0x55443322, "unaligned window offset");
        assert_eq!(q.mmap_read(64), 0xFFFF_FFFF, "past-end reads erased");
    }
}
