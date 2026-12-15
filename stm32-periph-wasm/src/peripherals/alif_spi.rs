use std::collections::VecDeque;
use crate::system::System;
use crate::ext_devices::{ExtDevice, ExtDevices, SpiDeviceEntry};
use super::Peripheral;

/// Alif Ensemble DW-SSP SPI controller (STM32N6 "SPI0" @0x48103000 and
/// "LPSPI" @0x43000000 on the AE3 board), as driven by OpenMV's
/// `omv_spi_*` layer: byte-at-a-time polling transfers against
/// CTRL0(+0x00)/CTRL1(+0x04)/SSIENR(+0x08)/SER(+0x10)/BAUDR(+0x14)/
/// TXFTLR(+0x18)/RXFTLR(+0x1C) at init, then DR(+0x60) writes with
/// SR(+0x28) TNF/RNE polling. Register offsets verified against the
/// AE3 HP ELF disassembly (omv_spi_transfer_start / spi_set_* helpers).
///
/// Synchronous clocking (the SpiFlash/sd_card precedent): a DR write
/// clocks the byte through the bound peer in the same transfer and
/// queues the response, so SR.TNF is always set, TXFLR always 0, and
/// RNE reflects the queued replies. This is what the guest's polling
/// loops need — with the AE3 LPSPI otherwise a benign hole this read
/// SR=0 and the IMU WHO_AM_I poll spun for its full 5 s timeout
/// (~2e9 instructions at the model's 1-tick/instruction UTIMER).
/// BUSY (SR bit0) reads 0: bytes complete at the DR write, and no
/// guest path in-tree polls BUSY. Interrupts are not modeled (the
/// firmware polls; IMR/ISR store verbatim).
///
/// CS comes from the AE3 board's GPIO pad bit (IMU on LPSPI: port 11
/// bit 7 @0x4900b000; display on SPI0: port 5 bit 2 @0x49005000 —
/// pin descriptors at ELF 0x8024c9f8 / 0x8024ca08), sampled from the
/// ALIF_PAD_WORDS atomics. Because a whole CS pulse can begin and end
/// between two DR accesses inside one cpu.step, edge replay uses the
/// publish stamp: a changed stamp with an unchanged level replays a
/// deassert+assert pair (framing reset), a changed level fires the
/// real edge. Taps observe bytes without answering (STM32 Spi
/// tap_observe parity); MISO is exclusive to the first peer.
pub const ALIF_SPI0_BASE: u32 = 0x4810_3000;
pub const ALIF_LPSPI_BASE: u32 = 0x4300_0000;
/// AE3 OSPI controller (DW-SSP programming port at 0x83000000 — the
/// ospi_flash_init obj's hw pointer, live-read from RAM). Same register
/// map; CS is the SER register (hardware slave-select), not a GPIO pad.
pub const ALIF_OSPI_BASE: u32 = 0x8300_0000;
/// Bounded RX queue (drop-newest): the guest drains promptly; the cap
/// only bounds a wedged guest's heap growth.
const RXQ_CAP: usize = 4096;

pub struct AlifSpi {
    regs: Vec<u32>,
    rxq: VecDeque<u8>,
    devices: Vec<SpiDeviceEntry>,
    /// CS pad word address (0 = SER-driven CS, the OSPI instance).
    cs_pad: u32,
    cs_bit: u32,
    cs_prev: bool,
    cs_stamp: u32,
    /// Last SER-decode CS level for pad-less instances.
    ser_prev: bool,
}

impl AlifSpi {
    pub fn new(name: &str, ext_devices: &ExtDevices) -> Option<Box<dyn Peripheral>> {
        let (cs_pad, cs_bit) = match name {
            "ALIF_SPI0" => (0x4900_5000u32, 2u32),
            "LPSPI" => (0x4900_b000u32, 7u32),
            "OSPI" => (0u32, 0u32),
            _ => return None,
        };
        Some(Box::new(Self {
            regs: vec![0; 0x400],
            rxq: VecDeque::new(),
            devices: ext_devices.find_serial_devices(name),
            cs_pad,
            cs_bit,
            cs_prev: false,
            cs_stamp: 0,
            ser_prev: false,
        }))
    }

    fn cs_level(&self) -> bool {
        // true = pad bit high = CS deasserted (active-low chip select).
        (crate::system::alif_pad_word(self.cs_pad) >> self.cs_bit) & 1 == 1
    }

    /// Replay CS edges since the last DR access (see module docs).
    /// Pad-less (OSPI) instances skip pad sampling: their CS edges
    /// come from SER writes (see the write arm).
    fn sync_cs(&mut self, sys: &System) {
        if self.cs_pad == 0 {
            return;
        }
        let stamp = crate::system::alif_pad_stamp(self.cs_pad);
        if stamp == self.cs_stamp {
            return;
        }
        let level = self.cs_level();
        if level != self.cs_prev {
            self.cs_prev = level;
            for d in &self.devices {
                d.device.borrow_mut().cs_changed(sys, !level);
            }
        } else {
            // A pulse (or unrelated writes to this pad word) happened
            // between accesses: reset framing exactly once.
            for _ in 0..1 {
                for d in &self.devices {
                    d.device.borrow_mut().cs_changed(sys, false);
                }
            }
            for d in &self.devices {
                d.device.borrow_mut().cs_changed(sys, !level);
            }
        }
        self.cs_stamp = stamp;
    }

    /// Clock one byte through the selected peer (first non-tap device)
    /// and queue the response; taps observe without answering.
    fn clock(&mut self, sys: &System, byte: u8) {
        self.sync_cs(sys);
        let mut resp = 0xFFu8;
        let mut answered = false;
        for d in &self.devices {
            if d.is_tap {
                d.device.borrow_mut().write(sys, (), byte);
                continue;
            }
            if !answered {
                let mut dev = d.device.borrow_mut();
                dev.write(sys, (), byte);
                resp = dev.read(sys, ());
                answered = true;
            }
        }
        if self.rxq.len() < RXQ_CAP {
            self.rxq.push_back(resp);
        }
    }
}

impl Peripheral for AlifSpi {
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset & !3 {
            // TXFLR: synchronous clocking leaves nothing pending.
            0x20 => 0,
            0x24 => self.rxq.len().min(0xFF) as u32,
            // SR: TNF(1) | TFE(2) always, RNE(3) when replies queue.
            0x28 => 0b110 | if self.rxq.is_empty() { 0 } else { 0b1000 },
            0x60 => self.rxq.pop_front().unwrap_or(0xFF) as u32,
            o => self.regs.get((o >> 2) as usize).copied().unwrap_or(0),
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset & !3 {
            0x60 => {
                // SSIENR (+0x08) bit0 gates the shifter (DW semantics).
                if self.regs[2] & 1 == 1 {
                    self.clock(sys, (value & 0xFF) as u8);
                }
            }
            // SER (+0x10): slave-select register. On pad-less instances
            // (OSPI) its edges ARE the CS edges peers frame on.
            0x10 => {
                if let Some(r) = self.regs.get_mut(0x10 >> 2) {
                    *r = value;
                }
                if self.cs_pad == 0 {
                    let asserted = value != 0;
                    if asserted != self.ser_prev {
                        self.ser_prev = asserted;
                        for d in &self.devices {
                            d.device.borrow_mut().cs_changed(sys, asserted);
                        }
                    }
                }
            }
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
    use crate::ext_devices::spi_regfile::{SpiRegFile, SpiRegFileConfig, FRAMING_LSM6DSM};
    use crate::system::test_dummy_system;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn alif_spi_lpspi_imu_whoami_round_trip() {
        // End-to-end on the model: pad CS + LPSPI DR/SR against a
        // registered LSM6DSM peer — the exact AE3 boot sequence
        // (platform_read: CS low, addr byte transfer, data transfer,
        // CS high). Pre-fix the LPSPI base was a benign hole (SR=0,
        // polls never complete).
        let sys = test_dummy_system();
        let mut ext = ExtDevices::default();
        let mut init = vec![0u8; 128];
        init[0x0F] = 0x6A;
        init[0x12] = 0x04;
        ext.spi_regfiles.push(Rc::new(RefCell::new(SpiRegFile::new(SpiRegFileConfig {
            peripheral: "LPSPI".into(), cs: None, size: 128,
            init, status: 0xFF, framing: FRAMING_LSM6DSM, ro_mask: vec![],
        }))));
        let mut spi = AlifSpi::new("LPSPI", &ext).unwrap();
        let dr = |s: &mut dyn Peripheral, sys: &System, v: u8| {
            s.write(sys, 0x60, v as u32);
            // RNE must be set after every clocked byte.
            assert_ne!(s.read(sys, 0x28) & 0b1000, 0, "RNE after DR write");
            assert_eq!(s.read(sys, 0x28) & 0b010, 0b010, "TNF always set");
            s.read(sys, 0x60) as u8
        };
        // SSI enable (guest spi_set_tmod leaves it set).
        spi.write(&sys, 0x08, 1);
        // CS sequence via the pad mirror (port 11 bit7: high=idle).
        crate::system::alif_pad_publish(0x4900_b000, 1 << 7);
        crate::system::alif_pad_publish(0x4900_b000, 0);
        let a = dr(&mut *spi, &sys, 0x8F); // addr|read WHO_AM_I
        let who = dr(&mut *spi, &sys, 0x00);
        assert_eq!(who, 0x6A, "WHO_AM_I data byte (addr byte={a:#x} discarded)");
        crate::system::alif_pad_publish(0x4900_b000, 1 << 7);
        // CTRL3 reset write + poll-back reads 0 (self-clear), IF_INC kept.
        crate::system::alif_pad_publish(0x4900_b000, 0);
        dr(&mut *spi, &sys, 0x12);
        dr(&mut *spi, &sys, 0x05);
        crate::system::alif_pad_publish(0x4900_b000, 1 << 7);
        crate::system::alif_pad_publish(0x4900_b000, 0);
        dr(&mut *spi, &sys, 0x92);
        let ctrl3 = dr(&mut *spi, &sys, 0x00);
        assert_eq!(ctrl3, 0x04, "SW_RESET self-cleared end-to-end");
        // Disabled SSI swallows DR writes (no RNE).
        spi.write(&sys, 0x08, 0);
        spi.write(&sys, 0x60, 0x8F);
        assert_eq!(spi.read(&sys, 0x28) & 0b1000, 0, "no clock while SSIENR=0");
    }

    #[test]
    fn alif_ospi_jedec_via_ser_framed_flash_peer() {
        // AE3 OSPI @0x83000000: SER-framed SpiFlash peer answers JEDEC.
        // Pre-fix "OSPI" had no constructor (None) and the base was a
        // benign hole (SR=0x0, guest ospi_send_blocking spins on &5==4).
        let sys = test_dummy_system();
        let mut ext = ExtDevices::default();
        ext.spi_flashes.push(Rc::new(RefCell::new(
            crate::ext_devices::spi_flash::SpiFlash::new(
                crate::ext_devices::spi_flash::SpiFlashConfig {
                    peripheral: "OSPI".into(), jedec_id: 0xEF4018,
                    content: vec![0xFF; 0x10000], size: 0x10000, cs: None,
                }))));
        let mut spi = AlifSpi::new("OSPI", &ext).expect("OSPI instance");
        spi.write(&sys, 0x08, 1); // SSIENR
        spi.write(&sys, 0x10, 1); // SER=1: CS assert edge
        // ospi_send_blocking shape: DR write, then SR&5==4 must hold.
        spi.write(&sys, 0x60, 0x9F);
        assert_eq!(spi.read(&sys, 0x28) & 5, 4, "TFE set, BUSY clear");
        let _dummy = spi.read(&sys, 0x60) as u8;
        let mut id = [0u8; 3];
        for b in &mut id {
            spi.write(&sys, 0x60, 0);
            *b = spi.read(&sys, 0x60) as u8;
        }
        assert_eq!(id, [0xEF, 0x40, 0x18], "JEDEC through SER-framed OSPI");
        spi.write(&sys, 0x10, 0); // SER=0: CS deassert commits/resets peer
    }
}
