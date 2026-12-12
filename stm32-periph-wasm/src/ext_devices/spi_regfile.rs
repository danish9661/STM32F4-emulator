use std::collections::VecDeque;
use crate::system::System;
use super::ExtDevice;

pub struct SpiRegFileConfig {
    pub peripheral: String,
    pub cs: Option<String>,
    /// Register count (<=128 for the 7-bit address field).
    pub size: usize,
    /// Initial register contents (truncated/padded with 0x00 to size).
    pub init: Vec<u8>,
    /// Byte returned on MISO during the address-byte transfer
    /// (MFRC522: don't-care; CC1101/NRF24-style STATUS: set this).
    pub status: u8,
}

/// Synchronous model-side SPI register file (MFRC522/CC1101 framing):
/// byte 0 = address byte (bit7 = read, bits6:0 = register address);
/// following bytes are the data phase with auto-increment (burst reads
/// and writes stream). The address-phase transfer returns `status`;
/// read data returns regs[addr] then auto-increments; write data stores
/// then auto-increments. CS deassert resets to the address phase.
///
/// WHY model-side (mirrors sd_card.rs): the JS tap round-trip drains
/// between cpu.step() batches while spi.rs pops MISO synchronously per
/// DR write during the step, so a register read inside one coarse step
/// reads 0xFF — readback-sensitive parts (MFRC522/NRF24/CC1101) cannot
/// work over the tap at page step sizes. This device sees every byte in
/// order and answers in the same transfer.
pub struct SpiRegFile {
    pub config: SpiRegFileConfig,
    name: String,
    regs: Vec<u8>,
    reply: VecDeque<u8>,
    addr_phase: bool,
    is_read: bool,
    ptr: usize,
    cs_state: bool,
}

impl SpiRegFile {
    pub fn new(config: SpiRegFileConfig) -> Self {
        let size = config.size.clamp(1, 128);
        let mut regs = vec![0u8; size];
        let n = config.init.len().min(size);
        regs[..n].copy_from_slice(&config.init[..n]);
        SpiRegFile {
            config,
            name: String::new(),
            regs,
            reply: VecDeque::new(),
            addr_phase: true,
            is_read: false,
            ptr: 0,
            cs_state: true,
        }
    }

    /// Current register contents (harness scope probe).
    pub fn regs(&self) -> &[u8] {
        &self.regs
    }
}

impl ExtDevice<(), u8> for SpiRegFile {
    fn connect_peripheral(&mut self, peri_name: &str) -> String {
        self.name = format!("{} spi-regfile", peri_name);
        self.name.clone()
    }

    fn read(&mut self, _sys: &System, _addr: ()) -> u8 {
        self.reply.pop_front().unwrap_or(0xFF)
    }

    fn write(&mut self, _sys: &System, _addr: (), v: u8) {
        if self.addr_phase {
            self.is_read = v & 0x80 != 0;
            self.ptr = (v & 0x7F) as usize % self.regs.len();
            self.addr_phase = false;
            self.reply.push_back(self.config.status);
        } else if self.is_read {
            let b = self.regs[self.ptr % self.regs.len()];
            self.ptr = self.ptr.wrapping_add(1);
            self.reply.push_back(b);
        } else {
            let idx = self.ptr % self.regs.len();
            self.regs[idx] = v;
            self.ptr = self.ptr.wrapping_add(1);
            self.reply.push_back(0x00);
        }
    }

    fn cs_changed(&mut self, _sys: &System, asserted: bool) {
        self.cs_state = asserted;
        if !asserted {
            // Transfer over: next CS assertion starts at the address byte.
            self.addr_phase = true;
            self.reply.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    fn xfer(dev: &mut SpiRegFile, sys: &System, bytes: &[u8]) -> Vec<u8> {
        dev.cs_changed(sys, true);
        let mut out = Vec::new();
        for &b in bytes {
            dev.write(sys, (), b);
            out.push(dev.read(sys, ()));
        }
        dev.cs_changed(sys, false);
        out
    }

    #[test]
    fn regfile_write_then_burst_read() {
        let mut cfg_init = vec![0u8; 128];
        cfg_init[0x10] = 0x11; cfg_init[0x11] = 0x22; cfg_init[0x12] = 0x33;
        let mut dev = SpiRegFile::new(SpiRegFileConfig {
            peripheral: "SPI1".into(), cs: Some("PA4".into()), size: 128,
            init: cfg_init, status: 0x00,
        });
        let sys = test_dummy_system();
        // burst write 0x10=0x5A, 0x11=0xA5
        let _ = xfer(&mut dev, &sys, &[0x10, 0x5A, 0xA5]);
        // burst read 0x10..0x12 -> expect 5A A5 33 (status byte first)
        let r = xfer(&mut dev, &sys, &[0x90, 0x00, 0x00, 0x00]);
        assert_eq!(r, vec![0x00, 0x5A, 0xA5, 0x33]);
        // single read at 0x12 (non-burst, CS between)
        let r2 = xfer(&mut dev, &sys, &[0x92, 0x00]);
        assert_eq!(r2, vec![0x00, 0x33]);
    }

    #[test]
    fn regfile_status_byte_and_wrap() {
        let mut dev = SpiRegFile::new(SpiRegFileConfig {
            peripheral: "SPI1".into(), cs: None, size: 4,
            init: vec![0xA0, 0xA1, 0xA2, 0xA3], status: 0x7E,
        });
        let sys = test_dummy_system();
        dev.cs_changed(&sys, true);
        dev.write(&sys, (), 0x83); // read addr 3
        assert_eq!(dev.read(&sys, ()), 0x7E, "status during addr phase");
        dev.write(&sys, (), 0x00);
        assert_eq!(dev.read(&sys, ()), 0xA3);
        dev.write(&sys, (), 0x00);
        assert_eq!(dev.read(&sys, ()), 0xA0, "pointer wraps mod size");
        dev.cs_changed(&sys, false);
    }
}
