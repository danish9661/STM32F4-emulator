use crate::system::System;
use super::ExtDevice;

/// Pointer-addressed register file (DS3231 RTC style).
///
/// Chip-side plumbing only: the first byte of every write transaction is the
/// register pointer, subsequent write bytes land at `ptr++`, and reads
/// return `regs[ptr++]`. The pointer survives across address matches (real
/// RTCs read from the last-accessed register), and `reset()` only re-arms
/// the pointer-byte phase for the next write transaction.
pub struct I2cRegFileConfig {
    pub peripheral: String,
    pub address: u8,
    pub size: usize,
    pub init: Vec<u8>,
    /// Per-register clear-on-read masks (self-clearing status/reset bits,
    /// e.g. LSM6DS3TR-C CTRL3 SW_RESET): a read returns the masked bits
    /// set, then clears them in storage. Empty/short = no masks.
    pub clear_on_read: Vec<u8>,
    /// Register-pointer width in bytes (big-endian): 1 = classic
    /// DS3231-style single pointer byte; 2 = SCCB camera sensors
    /// (PAG7936: `omv_i2c_read_reg` writes a 2-byte BE pointer, data
    /// auto-increments). 0 is treated as 1.
    pub ptr_bytes: u8,
}

pub struct I2cRegFile {
    pub config: I2cRegFileConfig,
    name: String,
    regs: Vec<u8>,
    clear_on_read: Vec<u8>,
    ptr: usize,
    phase: RegFilePhase,
    /// Pointer-byte accumulation for ptr_bytes > 1 (big-endian).
    ptr_acc: u32,
    ptr_left: u8,
}

enum RegFilePhase {
    Addr,
    Data,
}

impl I2cRegFile {
    pub fn new(config: I2cRegFileConfig) -> Self {
        let mut regs = config.init.clone();
        regs.resize(config.size, 0);
        let mut clear_on_read = config.clear_on_read.clone();
        clear_on_read.resize(config.size, 0);
        let ptr_left = config.ptr_bytes.max(1);
        I2cRegFile {
            config,
            name: String::new(),
            regs,
            clear_on_read,
            ptr: 0,
            phase: RegFilePhase::Addr,
            ptr_acc: 0,
            ptr_left,
        }
    }

    pub fn get(&self, offset: usize) -> u8 {
        self.regs.get(offset).copied().unwrap_or(0)
    }

    pub fn set(&mut self, offset: usize, v: u8) {
        if offset < self.regs.len() {
            self.regs[offset] = v;
        }
    }
}

impl ExtDevice<(), u8> for I2cRegFile {
    fn connect_peripheral(&mut self, peri_name: &str) -> String {
        self.name = format!("{} i2c-regfile", peri_name);
        self.name.clone()
    }

    fn reset(&mut self) {
        self.phase = RegFilePhase::Addr;
        self.ptr_acc = 0;
        self.ptr_left = self.config.ptr_bytes.max(1);
    }

    fn read(&mut self, _sys: &System, _addr: ()) -> u8 {
        self.phase = RegFilePhase::Data;
        let v = self.regs.get(self.ptr).copied().unwrap_or(0);
        // Self-clearing bits: the read observes them set, storage clears.
        if let Some(&mask) = self.clear_on_read.get(self.ptr) {
            if mask != 0 {
                if let Some(r) = self.regs.get_mut(self.ptr) {
                    *r &= !mask;
                }
            }
        }
        self.ptr = (self.ptr + 1) % self.config.size.max(1);
        v
    }

    fn write(&mut self, _sys: &System, _addr: (), v: u8) {
        match self.phase {
            RegFilePhase::Addr => {
                // Big-endian multi-byte pointer (ptr_bytes=1 is the
                // classic single-byte case: acc=v, left hits 0 at once).
                self.ptr_acc = ((self.ptr_acc << 8) | v as u32) & 0x00FF_FFFF;
                self.ptr = (self.ptr_acc as usize) % self.config.size.max(1);
                self.ptr_left = self.ptr_left.saturating_sub(1);
                if self.ptr_left == 0 {
                    self.phase = RegFilePhase::Data;
                }
            }
            RegFilePhase::Data => {
                if self.ptr < self.regs.len() {
                    self.regs[self.ptr] = v;
                }
                self.ptr = (self.ptr + 1) % self.config.size.max(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev() -> I2cRegFile {
        I2cRegFile::new(I2cRegFileConfig {
            peripheral: "I2C1".into(),
            address: 0x68,
            size: 8,
            init: vec![0x11, 0x22, 0x33],
            clear_on_read: vec![],
                ptr_bytes: 1,
        })
    }

    #[test]
    fn pointer_write_then_read_transaction_starts_at_pointer() {
        let mut d = dev();
        d.reset();
        d.write(&crate::system::test_dummy_system(), (), 0x02); // pointer
        d.reset(); // new read transaction (address match)
        assert_eq!(d.read(&crate::system::test_dummy_system(), ()), 0x33); // init[2]
        assert_eq!(d.read(&crate::system::test_dummy_system(), ()), 0x00); // regs[3]
        assert_eq!(d.read(&crate::system::test_dummy_system(), ()), 0x00); // auto-inc
    }

    #[test]
    fn data_write_auto_increments_from_pointer() {
        let mut d = dev();
        d.reset();
        d.write(&crate::system::test_dummy_system(), (), 0x01); // pointer
        d.write(&crate::system::test_dummy_system(), (), 0xEE); // regs[1]
        d.write(&crate::system::test_dummy_system(), (), 0xDD); // regs[2]
        assert_eq!(d.get(1), 0xEE);
        assert_eq!(d.get(2), 0xDD);
        d.reset();
        // reads continue from the register after the last write (ptr=3)
        assert_eq!(d.read(&crate::system::test_dummy_system(), ()), 0x00);
        assert_eq!(d.read(&crate::system::test_dummy_system(), ()), 0x00);
    }

    #[test]
    fn clear_on_read_bits_self_clear_after_read() {
        // LSM6DS3TR-C CTRL3 SW_RESET shape: guest writes bit0=1, polls
        // reset_get until it reads 0. First read observes 1 and clears;
        // second read observes 0. Non-masked bits survive both reads.
        let mut d = I2cRegFile::new(I2cRegFileConfig {
            peripheral: "I2C2".into(),
            address: 0x6A,
            size: 0x80,
            init: vec![],
            clear_on_read: {
                let mut m = vec![0u8; 0x80];
                m[0x12] = 0x01;
                m
            },
            ptr_bytes: 1,
        });
        d.reset();
        d.write(&crate::system::test_dummy_system(), (), 0x12); // pointer
        d.write(&crate::system::test_dummy_system(), (), 0x05); // CTRL3 = SW_RESET|BDU
        d.reset();
        d.write(&crate::system::test_dummy_system(), (), 0x12);
        assert_eq!(d.read(&crate::system::test_dummy_system(), ()), 0x05, "first poll sees SW_RESET set");
        assert_eq!(d.get(0x12), 0x04, "SW_RESET self-cleared in storage, BDU survives");
        d.reset();
        d.write(&crate::system::test_dummy_system(), (), 0x12);
        assert_eq!(d.read(&crate::system::test_dummy_system(), ()), 0x04, "second poll sees reset done");
    }

    #[test]
    fn out_of_range_pointer_clamps_to_size() {
        let mut d = dev();
        d.reset();
        d.write(&crate::system::test_dummy_system(), (), 0xFF); // % 8 = 7
        d.write(&crate::system::test_dummy_system(), (), 0x99);
        assert_eq!(d.get(7), 0x99);
        d.reset();
        // pointer wrapped to 0 after the data write
        assert_eq!(d.read(&crate::system::test_dummy_system(), ()), 0x11);
        assert_eq!(d.read(&crate::system::test_dummy_system(), ()), 0x22);
    }

    #[test]
    fn sccb_16bit_pointer_id_and_burst() {
        // PAG7936 SCCB shape (AE3 omv_csi_probe): 2-byte BE pointer,
        // ID bytes [0x36, 0x79] at regs 0x0000/0x0001 (guest swaps to
        // 0x7936), data auto-increments, writes land past the pointer.
        // Pre-fix the 1-byte pointer treated the high byte as the
        // register and the low byte as data (ID read clobbered).
        let mut init = vec![0u8; 0x10000];
        init[0x0000] = 0x36;
        init[0x0001] = 0x79;
        init[0x300A] = 0xAB;
        init[0x300B] = 0xCD;
        let mut d = I2cRegFile::new(I2cRegFileConfig {
            peripheral: "I2C0".into(),
            address: 0x2A,
            size: 0x10000,
            init,
            clear_on_read: vec![],
            ptr_bytes: 2,
        });
        let sys = crate::system::test_dummy_system();
        // ID read: pointer {0x00,0x00}, read 2.
        d.reset();
        d.write(&sys, (), 0x00);
        d.write(&sys, (), 0x00);
        d.reset(); // repeated start: Addr phase, ptr persists
        let b0 = d.read(&sys, ());
        let b1 = d.read(&sys, ());
        assert_eq!((b0, b1), (0x36, 0x79), "PAG7936 ID bytes");
        assert_eq!(d.get(0), 0x36, "pointer bytes did not clobber ID");
        // Burst read at 0x300A auto-increments.
        d.reset();
        d.write(&sys, (), 0x30);
        d.write(&sys, (), 0x0A);
        d.reset();
        assert_eq!(d.read(&sys, ()), 0xAB);
        assert_eq!(d.read(&sys, ()), 0xCD);
        // Write past a 2-byte pointer lands at ptr, ptr+1.
        d.reset();
        d.write(&sys, (), 0x30);
        d.write(&sys, (), 0x0C);
        d.write(&sys, (), 0x11);
        d.write(&sys, (), 0x22);
        assert_eq!((d.get(0x300C), d.get(0x300D)), (0x11, 0x22));
    }
}
