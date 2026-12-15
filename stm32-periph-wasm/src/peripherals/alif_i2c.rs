use std::collections::VecDeque;
use crate::system::System;
use crate::ext_devices::{ExtDevice, ExtDevices, I2cDeviceEntry};
use super::Peripheral;

/// Alif Ensemble DW-APB-I2C master (STM32N6 I2C0 @0x49010000, I2C1
/// @0x49011000, I2C3 @0x49013000, I3C @0x49034000 on the AE3 board —
/// bases from the omv_i2c_init literal pool in the HP ELF). Register
/// map is the Synopsys DW subset the OpenMV `omv_ixc_transfer_timeout`
/// engine drives: IC_CON(0x00)/IC_TAR(0x04)/IC_DATA_CMD(0x10)/
/// IC_INTR_MASK(0x30)/IC_RAW_INTR_STAT(0x34)/IC_ENABLE(0x6C)/
/// IC_STATUS(0x70)/IC_TXFLR(0x74)/IC_RXFLR(0x78)/
/// IC_TX_ABRT_SOURCE(0x80 in DW; the guest error path reads +0x54 —
/// storage either way)/IC_ENABLE_STATUS(0x9C).
///
/// Synchronous transfers (SpiFlash precedent): a DATA_CMD write
/// clocks the byte through the bound regfile peer in the same access
/// (reads queue their byte), so STATUS.TFNF/TFE always read set and
/// RFNE tracks the queue — exactly the bits the guest polls
/// (STATUS bit1 TFNF, bit2 TFE, bit3 RFNE; RAW_INTR_STAT mask 0x4B
/// error check reads 0 = no abort). IC_ENABLE_STATUS composes from
/// the last IC_ENABLE write: bit0 mirrors it and bit31 mirrors it
/// (the guest's disable poll waits bit0==0 after ENABLE=0, its
/// enable poll waits bit31==1 after ENABLE=1 — with the AE3 I2C a
/// benign hole those reads were 0 forever and HP boot hung inside
/// i2c_master_set_clock). Peerless addresses NACK: TX_ABRT (bit6)
/// latches in RAW_INTR_STAT (inside the guest's 0x4B error mask)
/// until CLR_TX_ABRT (+0x54) / TX_ABRT_SOURCE (+0x80) is read —
/// omv_i2c_scan depends on it (silent peerless ACKs filled the scan
/// buffer with junk addrs and truncated before the real sensor).
/// Peerless read data still returns 0xFF. Interrupts are not
/// modeled (the firmware polls RAW_INTR_STAT; INTR_STAT is the
/// mask-gated RAW view).
pub const ALIF_I2C0_BASE: u32 = 0x4901_0000;
pub const ALIF_I2C1_BASE: u32 = 0x4901_1000;
pub const ALIF_I2C3_BASE: u32 = 0x4901_3000;
pub const ALIF_I3C_BASE: u32 = 0x4903_4000;
const RXQ_CAP: usize = 4096;

pub struct AlifI2c {
    regs: Vec<u32>,
    rxq: VecDeque<u8>,
    devices: Vec<I2cDeviceEntry>,
    /// Next DATA_CMD write starts a transaction (peer reset to its
    /// address phase). Set at init and after every STOP bit.
    need_start: bool,
    /// TX_ABRT latch: a DATA_CMD access with no peer at IC_TAR
    /// (address-phase NACK). Cleared by reading +0x54/+0x80.
    aborted: bool,
}

impl AlifI2c {
    pub fn new(name: &str, ext_devices: &ExtDevices) -> Option<Box<dyn Peripheral>> {
        match name {
            "I2C0" | "I2C1" | "I2C3" | "I3C" => Some(Box::new(Self {
                regs: vec![0; 0x400],
                rxq: VecDeque::new(),
                devices: ext_devices.find_i2c_devices(name),
                need_start: true,
                aborted: false,
            })),
            _ => None,
        }
    }

    fn peer(&self) -> Option<&I2cDeviceEntry> {
        let tar = (self.regs[1] & 0x3FF) as u16;
        self.devices.iter().find(|d| d.address as u16 == tar)
    }

    fn data_cmd_write(&mut self, sys: &System, v: u32) {
        let rd = (v >> 8) & 1 == 1;
        let stop = (v >> 9) & 1 == 1;
        let restart = (v >> 10) & 1 == 1;
        if restart {
            self.need_start = true;
        }
        if self.need_start {
            if let Some(d) = self.peer() {
                d.device.borrow_mut().reset();
            }
            self.need_start = false;
        }
        if self.peer().is_none() {
            self.aborted = true; // address-phase NACK (TX_ABRT)
        }
        if rd {
            // Peered: queue the byte. Peerless: the address phase
            // NACKed — no byte arrives (queueing a phantom 0xFF
            // would poison the FIFO: the guest aborts without
            // draining, and the stale byte fronts every later read).
            if let Some(d) = self.peer() {
                let b = d.device.borrow_mut().read(sys, ());
                if self.rxq.len() < RXQ_CAP {
                    self.rxq.push_back(b);
                }
            }
        } else if let Some(d) = self.peer() {
            d.device.borrow_mut().write(sys, (), (v & 0xFF) as u8);
        }
        if stop {
            self.need_start = true;
        }
    }
}

impl Peripheral for AlifI2c {
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset & !3 {
            // IC_STATUS: TFNF(1<<1) | TFE(1<<2) | RFNE(1<<3 when queued).
            0x70 => 0b110 | if self.rxq.is_empty() { 0 } else { 0b1000 },
            0x74 => 0,
            0x78 => self.rxq.len().min(0xFF) as u32,
            // IC_ENABLE_STATUS: bit0 + bit31 mirror the last ENABLE.
            0x9C => {
                let en = self.regs[0x6C >> 2] & 1;
                en | (en << 31)
            }
            0x10 => self.rxq.pop_front().unwrap_or(0xFF) as u32,
            // CLR_TX_ABRT read: clears the abort latch, reads 0.
            0x54 => {
                self.aborted = false;
                0
            }
            // TX_ABRT_SOURCE read: bit0 = 7B address NACK; clears.
            0x80 => {
                let a = self.aborted;
                self.aborted = false;
                a as u32
            }
            // RAW_INTR_STAT: TX_ABRT (bit6) while latched.
            // INTR_STAT: RAW gated by the stored IC_INTR_MASK.
            0x34 => {
                if self.aborted { 0x40 } else { 0 }
            }
            0x2C => {
                let raw = if self.aborted { 0x40 } else { 0 };
                raw & self.regs.get(0x30 >> 2).copied().unwrap_or(0)
            }
            o => self.regs.get((o >> 2) as usize).copied().unwrap_or(0),
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset & !3 {
            0x10 => self.data_cmd_write(sys, value),
            o => {
                if let Some(r) = self.regs.get_mut((o >> 2) as usize) {
                    *r = value;
                }
            }
        }
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ext_devices::i2c_regfile::{I2cRegFile, I2cRegFileConfig};
    use crate::system::test_dummy_system;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn alif_i2c_enable_status_law_and_regfile_round_trip() {
        // Fail-pre: module absent. The guest's clock-config polls
        // ENABLE_STATUS bit0 (disable) and bit31 (enable); transfers
        // poll STATUS TFNF/RFNE. Peer: regfile @0x68 on I2C0.
        let sys = test_dummy_system();
        let mut ext = ExtDevices::default();
        ext.i2c_regfiles.push(Rc::new(RefCell::new(I2cRegFile::new(I2cRegFileConfig {
            peripheral: "I2C0".into(), address: 0x68, size: 16,
            init: vec![0x11, 0x22, 0x33], clear_on_read: vec![],
                ptr_bytes: 1,
        }))));
        let mut i2c = AlifI2c::new("I2C0", &ext).unwrap();
        // Disable poll law: ENABLE=0 -> ENABLE_STATUS bit0/bit31 clear.
        i2c.write(&sys, 0x6C, 0);
        assert_eq!(i2c.read(&sys, 0x9C), 0);
        // Enable poll law: ENABLE=1 -> bit0 and bit31 set.
        i2c.write(&sys, 0x6C, 1);
        assert_eq!(i2c.read(&sys, 0x9C), 1 | (1 << 31));
        // STATUS idle: TFNF|TFE set, RFNE clear.
        assert_eq!(i2c.read(&sys, 0x70), 0b110);
        // Write pointer 0x01 + STOP, read one byte (RESTART-less
        // STOP/START pair like the guest's sub-address sequence).
        i2c.write(&sys, 0x04, 0x68); // IC_TAR
        i2c.write(&sys, 0x10, 0x01 | (1 << 9)); // ptr byte + STOP
        i2c.write(&sys, 0x10, 1 << 8); // read cmd
        assert_eq!(i2c.read(&sys, 0x70), 0b1110, "RFNE after read cmd");
        assert_eq!(i2c.read(&sys, 0x10), 0x22, "regs[0x01] via peer");
        // Peered transfer leaves RAW_INTR_STAT clear.
        assert_eq!(i2c.read(&sys, 0x34), 0, "RAW clear after peered transfer");
        // Peerless address NACKs: TX_ABRT (bit6, inside the guest's
        // 0x4B error mask) latches in RAW_INTR_STAT — AE3's
        // omv_i2c_scan relies on it (peerless silence filled the scan
        // buffer with junk addrs 9..18 and truncated before 0x40).
        // Reading CLR_TX_ABRT (+0x54, the guest's error-path read)
        // clears it. Read data still returns 0xFF peerless.
        let mut bare = AlifI2c::new("I2C1", &ext).unwrap();
        bare.write(&sys, 0x6C, 1);
        bare.write(&sys, 0x04, 0x3C);
        bare.write(&sys, 0x10, 1 << 8);
        // NACKed address phase: no data byte arrives (silicon RX
        // FIFO stays empty — a phantom queued 0xFF would be consumed
        // by the NEXT peered read, as AE3's scan proved).
        assert_eq!(bare.read(&sys, 0x70), 0b110, "no RFNE after peerless read cmd");
        assert_eq!(bare.read(&sys, 0x10), 0xFF);
        assert_eq!(bare.read(&sys, 0x34), 0x40, "RAW TX_ABRT on peerless NACK");
        let _ = bare.read(&sys, 0x54);
        assert_eq!(bare.read(&sys, 0x34), 0, "CLR_TX_ABRT read clears abort");
    }
}
