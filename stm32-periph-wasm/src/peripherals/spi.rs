use crate::{system::System, ext_devices::{ExtDevice, SpiDeviceEntry, ExtDevices}};
use super::{Peripheral, gpio::{GpioPorts, Pin}};
use std::{rc::Rc, cell::RefCell};

#[derive(Default)]
pub struct Spi {
    pub name: String,
    pub cr1: u32,
    pub cr2: u32,
    pub srm: u32,
    pub dr: u32,
    pub crcpr: u32,
    pub rxcrcr: u32,
    pub txcrcr: u32,
    pub rx_buffer: u32,
    pub ready_toggle: bool,
    pub i2scfgr: u32,
    pub i2spr: u32,
    wave_counter: u16,
    devices: Vec<SpiDeviceEntry>,
    last_device: Option<Rc<RefCell<dyn ExtDevice<(), u8>>>>,
    /// Live CRC shift registers (TX and RX paths). Reset to all-ones on
    /// CRCEN set and on SPE set (silicon resets the CRC calculation when
    /// the peripheral is enabled); advanced per transferred byte/word
    /// with the CRCPR polynomial while CRCEN is set. RXCRCR/TXCRCR reads
    /// return these (masked to the frame width).
    crc_tx: u16,
    crc_rx: u16,
    /// Error-flag latches (SR bits, cleared by the SR-followed-by-DR
    /// sequence — i.e. a DR access after an SR read — plus OVR's extra
    /// CR2 ERRIE path; see read_sr/read_dr below):
    /// - OVR (bit 6): a new transfer completed while rx_buffer was still
    ///   unread (previous byte never drained).
    /// - MODF (bit 5): master-mode fault — NSS pulled low while MSTR+SSM=0
    ///   (hardware slave management). The harness drives NSS via
    ///   `spi_fault_modf` (no pin layer exists to pull it).
    /// - FRE (bit 8): TI-mode frame-format error — set when FRF (CR2 bit 4)
    ///   is set and a transfer completes (header desync substitute).
    /// - CRCERR (bit 4): CRC mismatch — set when the CRCNEXT (CR1 bit 12)
    ///   transfer's received CRC word differs from the computed RX CRC.
    modf_latched: bool,
    ovr_latched: bool,
    fre_latched: bool,
    crc_err_latched: bool,
    /// Transfer-in-flight latch for SR BSY (bit 7). Master transfers
    /// clear it at the end of the byte time (silicon: BSY while the
    /// shift register is moving — HAL polls BSY without reading DR);
    /// slave preloads/clocks keep it latched until a DR read (the mock
    /// pins preload BSY). `bsy_until` is the instruction-count deadline.
    bsy_flight: bool,
    bsy_until: u64,
    /// SR read arms the DR-clear sequence: the next DR read/write clears
    /// OVR/MODF/FRE (silicon: read SR then access DR). Tracked per access
    /// so a lone DR access without a preceding SR read does NOT clear.
    sr_seen: bool,
    /// Slave-select state (harness = the master NSS pin, see
    /// `slave_select`): true = NSS asserted (low). Meaningful only with
    /// MSTR=0 + SSM=0; otherwise stored and ignored.
    slave_nss_asserted: bool,
    /// Slave TX preload (silicon TX buffer): a DR write while the slave
    /// gate is closed preloads the next MISO word instead of clocking the
    /// bus (no SCK from the slave side). Shipped out by `slave_clock`.
    slave_tx: u32,
    slave_tx_valid: bool,
    /// H7-family register layout (CFG1@0x08, CFG2@0x0C, IER@0x10,
    /// SR@0x14, IFCR@0x18, TXDR@0x20, RXDR@0x30, ...). Selected at claim
    /// time from the SVD (the peripheral's register list contains CFG1);
    /// F4/F7 parts keep the CR1/CR2/SR@0x08/DR@0x0C layout. Mixing them
    /// reads TXE from the wrong register forever (OpenMV-H7 stall).
    h7: bool,
    cfg1: u32,
    cfg2: u32,
    ier: u32,
    cgfr: u32,
    /// RX-data-pending latch for the H7 SR RXNE-family bits (RXP/RXWNE/
    /// RXPLVL): set by a completed transfer, cleared by an RXDR read.
    rx_pending: bool,
    /// H7 SR.SUSP (bit 11): set when a CR1.CSUSP write completes the
    /// cancellation (HAL/NuttX poll SR.SUSP==1 right after CSUSP);
    /// cleared by IFCR bit11 or a CSTART write.
    h7_susp: bool,
    /// H7 RX FIFO: received frames awaiting RXDR reads, oldest first.
    /// SR RXPLVL reports the packing level in BYTES (1/2/3) and RXWNE
    /// asserts only once a full 32-bit word is packed — the HAL
    /// polling loops decode exactly that (byte path at level 01,
    /// halfword at 10, word at RXWNE); a single-slot buffer with
    /// RXWNE tied to "any byte pending" sends 8-bit transfers down
    /// the word path and wraps RxCount (OpenMV PAJ6100 stall).
    rx_queue: std::collections::VecDeque<u32>,
    /// F4 master RX backlog: bytes clocked by DMA-serviced DR writes
    /// (system::dma_write_active) queue here; DR reads pop
    /// oldest-first. Silicon interleaves DMA TX/RX beats byte-by-byte,
    /// but the JS driver services whole DMA streams atomically (TX
    /// stream clocks every byte, then the RX stream drains DR) —
    /// without this queue the RX stream saw only the last byte + zeros
    /// (ArduPilot ChibiOS DMA SPI RDID unreadable). Polled DR writes
    /// do NOT queue: write-only polled transactions (WREN) must not
    /// leave readable residue in the single-slot rx_buffer semantics.
    rx_fifo: std::collections::VecDeque<u32>,
    udr_latched: bool,
    /// IRQ seat override (USART set_irq pattern): the F4-layout
    /// name map below inherits the Keil derivedFrom trap
    /// (SPI4->35, SPI5->36, SPI6->51); explicit-slot claims on the
    /// F405/F415 maps (RM0090 seats 84/85/86) set this instead.
    irq_override: Option<i32>,
}

impl Spi {
    pub fn new(name: &str, ext_devices: &ExtDevices) -> Option<Box<dyn Peripheral>> {
        if name.starts_with("SPI") {
            let mut devices = ext_devices.find_serial_devices(name);
            if devices.is_empty() {
                if let Some(d) = ext_devices.find_serial_device(name) {
                    let n = d.borrow_mut().connect_peripheral(name);
                    devices.push(SpiDeviceEntry { cs: None, device: d, name: n.clone(), is_tap: false });
                }
            } else {
                for d in &mut devices {
                    d.name = d.device.borrow_mut().connect_peripheral(&d.name);
                }
            }
            Some(Box::new(Self { name: name.to_string(), devices, ..Default::default() }))
        } else { None }
    }

    /// Layout-selecting constructor (from_svd passes the SVD-derived
    /// H7 flag; the hardcoded new_wasm map is F4-layout).
    pub fn new_layout(name: &str, ext_devices: &ExtDevices, h7: bool) -> Option<Box<dyn Peripheral>> {
        let mut boxed = Self::new(name, ext_devices)?;
        if h7 {
            if let Some(s) = boxed.as_any_mut().downcast_mut::<Self>() {
                s.h7 = true;
            }
        }
        Some(boxed)
    }

    /// BSY live state: flight latched and byte time not yet elapsed.
    fn bsy_live(&self) -> bool {
        self.bsy_flight && crate::system::instruction_count() < self.bsy_until
    }
    fn arm_bsy(&mut self, insts: u64) {
        self.bsy_flight = true;
        self.bsy_until = crate::system::instruction_count().saturating_add(insts);
    }
    /// Master DR write: the byte is clocked synchronously through the
    /// attached device, so BSY clears one byte-time later (bits × BR
    /// prescaler, in instruction-clock units — an approximation of the
    /// PCLK-scaled silicon duration; no guest can depend on the exact
    /// value, but HAL's BSY poll must observe it clear without a DR read).
    fn arm_master_bsy(&mut self) {
        let br = ((self.cr1 >> 3) & 7) as u64;
        let presc = 1u64 << (br + 1);
        let bits: u64 = if self.is_16bits() { 16 } else { 8 };
        self.arm_bsy(bits * presc);
    }

    pub(crate) fn set_irq(&mut self, irq: i32) { self.irq_override = Some(irq); }

    /// Effective IRQ seat: override when set, else the legacy F4
    /// name map (SPI1..3 identity; SPI4/5/6 inherited-trap seats).
    pub fn irq_num(&self) -> i32 {
        self.irq_override.unwrap_or(match self.name.as_str() {
            "SPI1" | "SPI4" => 35,
            "SPI2" | "SPI5" => 36,
            "SPI3" | "SPI6" => 51,
            _ => -1,
        })
    }

    pub fn is_16bits(&self) -> bool {
        if self.h7 {
            (self.cfg1 & 0x1F) >= 8 // DSIZE field is bits-1
        } else {
            self.cr1 & (1 << 11) != 0
        }
    }
    fn is_i2s(&self) -> bool {
        if self.h7 {
            self.cgfr & 1 != 0 // CGFR.I2SMOD
        } else {
            self.i2scfgr & 1 != 0 // I2SMOD
        }
    }
    fn crc_enabled(&self) -> bool {
        if self.h7 {
            self.cfg1 & (1 << 22) != 0
        } else {
            self.cr1 & (1 << 13) != 0
        }
    }

    /// Slave mode selected (CR1 MSTR bit 2 clear): when set, transfers
    /// are NSS-gated (see `slave_gate_open`) and SCK comes from the
    /// harness (`spi_slave_clock`), not from DR writes alone.
    pub fn slave_selected(&self) -> bool {
        if self.h7 {
            self.cfg2 & (1 << 22) == 0 // CFG2.MASTER
        } else {
            self.cr1 & (1 << 2) == 0 // CR1.MSTR
        }
    }

    /// Slave gate state: true when a slave transfer may proceed — MSTR=0
    /// (slave) AND NSS asserted (harness `spi_slave_select`) AND the
    /// peripheral enabled (SPE). With SSM=1 + SSI=1 the internal NSS is
    /// high (software slave management) and the gate is open without the
    /// harness (silicon: SSI drives NSS internally). Otherwise the harness
    /// NSS level decides (no pin layer exists to pull it).
    pub fn slave_gate_open(&self) -> bool {
        if !self.slave_selected() {
            return true; // master: no gate
        }
        if self.h7 {
            // CFG2.SSM (bit 26) + SSIOP (bit 28): internal NSS selected.
            if self.cfg2 & (1 << 26) != 0 && self.cfg2 & (1 << 28) != 0 {
                return true;
            }
        } else if self.cr1 & (1 << 9) != 0 && self.cr1 & (1 << 8) != 0 {
            return true; // SSM+SSI: internally selected
        }
        self.slave_nss_asserted
    }

    /// Harness = the SPI master: drive the slave's NSS level (true =
    /// asserted/low). Only meaningful with MSTR=0 and SSM=0 (hardware
    /// slave management); elsewhere it is stored and ignored.
    pub fn slave_select(&mut self, asserted: bool) {
        self.slave_nss_asserted = asserted;
    }

    /// Harness = the SPI master clock: shift one frame through the slave.
    /// `mosi` is the byte/word the master clocks in; returns the MISO
    /// byte/word the slave shifts out (the preloaded slave TX word — set
    /// by a DR write while the gate is closed, like silicon's TX buffer;
    /// 0xFF when nothing was preloaded). The received word lands in
    /// rx_buffer + RXNE semantics + CRC advance, exactly like a master
    /// transfer. No-op (returns 0xFF/0xFFFF, flags untouched) when the
    /// gate is closed or the peripheral is in master mode — clocking a
    /// deselected slave moves no bits, like silicon.
    pub fn slave_clock(&mut self, sys: &System, mosi: u32) -> u32 {
        if !self.slave_selected() || !self.slave_gate_open() {
            return if self.is_16bits() { 0xFFFF } else { 0xFF };
        }
        let miso = if self.slave_tx_valid {
            self.slave_tx_valid = false;
            self.slave_tx
        } else {
            0xFF
        };
        let had_unread = self.rx_buffer != 0;
        self.rx_buffer = mosi & if self.is_16bits() { 0xFFFF } else { 0xFF };
        // The slave-landed word is the single-slot RX content: a stale
        // master-DMA FIFO backlog must not shadow it on the next DR
        // read (mock t_spi_slave_gate: MOSI lands in rx_buffer).
        self.rx_fifo.clear();
        if had_unread {
            self.ovr_latched = true;
        }
        if self.cr2 & (1 << 4) != 0 {
            self.fre_latched = true;
        }
        self.crc_advance(mosi, self.rx_buffer);
        self.arm_bsy(u64::MAX);
        self.rx_pending = true;
        if self.h7 {
            // H7 slave RX lands in the same FIFO the master path uses.
            self.rx_queue.push_back(self.rx_buffer);
        }
        miso
    }

    /// CRC-16 step with the CRCPR polynomial (MSB-first, no reflection —
    /// the STM32 SPI CRC block). `crc` is the running register, `data`
    /// the newly transferred byte.
    fn crc_step(&self, mut crc: u16, data: u8) -> u16 {
        let poly = (self.crcpr & 0xFFFF) as u16;
        crc ^= (data as u16) << 8;
        for _ in 0..8 {
            if crc & 0x8000 != 0 {
                crc = (crc << 1) ^ poly;
            } else {
                crc <<= 1;
            }
        }
        crc
    }

    /// Advance both CRC registers over one transferred frame unit (byte
    /// in 8-bit mode, both bytes MSB-first in 16-bit mode). No-op unless
    /// CRCEN (CR1 bit 13) is set. DFF width mismatch between the peers
    /// is a firmware bug, not modeled — both sides advance identically.
    fn crc_advance(&mut self, value: u32, rx: u32) {
        if !self.crc_enabled() {
            return;
        }
        if self.is_16bits() {
            for b in [(value >> 8) as u8, value as u8] {
                self.crc_tx = self.crc_step(self.crc_tx, b);
            }
            for b in [(rx >> 8) as u8, rx as u8] {
                self.crc_rx = self.crc_step(self.crc_rx, b);
            }
        } else {
            self.crc_tx = self.crc_step(self.crc_tx, value as u8);
            self.crc_rx = self.crc_step(self.crc_rx, rx as u8);
        }
        self.rxcrcr = self.crc_rx as u32;
        self.txcrcr = self.crc_tx as u32;
    }

    /// Harness = the NSS pin fault: latch a master-mode fault (MODF, SR
    /// bit 5). Silicon sets it when NSS is pulled low on a master with
    /// hardware slave management (SSM=0); the emulator has no NSS pin, so
    /// the harness drives the fault directly. Cleared by the SR→DR
    /// sequence like a real MODF (plus MSTR/SPE handling in read_dr).
    pub fn fault_modf(&mut self) {
        self.modf_latched = true;
    }

    fn active_device(&mut self, sys: &System) -> Option<Rc<RefCell<dyn ExtDevice<(), u8>>>> {
        let selected = self.sel_state(sys);
        selected.0.clone()
    }

    /// Broadcast one master-clocked byte to every tap observer on this
    /// bus (excluding the selected device itself, which already got the
    /// byte through the normal exchange). Taps are passive: with a
    /// CS'd peer present `sel_state` always picks the peer, so without
    /// this broadcast a tap sharing the bus would starve silently
    /// (proven live: iNav MATEKF405 SPI1 traffic invisible to a
    /// CS-less tap while the MPU6000 regfile was attached). A tap
    /// observes the byte when it has no CS pin (always selected) or
    /// its CS pin is currently asserted (low). MISO stays exclusive
    /// to the selected device — taps never answer reads here.
    fn tap_observe(&self, sys: &System, active: &Option<Rc<RefCell<dyn ExtDevice<(), u8>>>>, byte: u8) {
        // Decide selection first, then write with no GPIO borrow held
        // (SpiTap::write samples its DC pin through the GPIO slot).
        let mut targets: Vec<Rc<RefCell<dyn ExtDevice<(), u8>>>> = Vec::new();
        {
            let mut gpio = sys.p.gpio.borrow_mut();
            for e in &self.devices {
                if !e.is_tap { continue; }
                if let Some(a) = active {
                    if Rc::ptr_eq(a, &e.device) { continue; }
                }
                let selected = match e.cs {
                    Some((port, pin)) => (gpio.read_port(sys, port) >> pin) & 1 == 0,
                    None => true,
                };
                if selected { targets.push(e.device.clone()); }
            }
        }
        for d in targets {
            d.borrow_mut().write(sys, (), byte);
        }
    }

    fn sel_state(&self, sys: &System) -> (Option<Rc<RefCell<dyn ExtDevice<(), u8>>>>, bool) {
        let mut gpio = sys.p.gpio.borrow_mut();
        for d in &self.devices {
            let low = match d.cs {
                Some((port, pin)) => (gpio.read_port(sys, port) >> pin) & 1 == 0,
                None => true,
            };
            if low { return (Some(d.device.clone()), true); }
        }
        // Fall back to a CS-less device (e.g. usart_probe) only when no other
        // device exists; a device with a CS pin must be explicitly selected.
        let first = match self.devices.first() {
            Some(f) => f,
            None => return (None, false),
        };
        if first.cs.is_none() {
            (Some(first.device.clone()), true)
        } else {
            (None, false)
        }
    }

    /// Register a GPIO write callback for each device's CS pin so CS edges
    /// (asserted/deasserted) reach the device immediately, exactly like the
    /// software-SPI path. CS is active-low; GPIO 1 = deselected.
pub fn register_cs_callbacks(&mut self, gpio: &mut GpioPorts) {
        for entry in &self.devices {
            if let Some((port, pin)) = entry.cs {
                let d = entry.device.clone();
                let pin = Pin::new(port, pin);
                gpio.add_write_callback(pin, move |sys, value| {
                    d.borrow_mut().cs_changed(sys, !value);
                });
            }
        }
    }

    fn generate_i2s_audio(&mut self) -> u32 {
        let idx = self.wave_counter;
        self.wave_counter = self.wave_counter.wrapping_add(1);
        let phase = idx & 0xFF;
        let sample = if phase < 128 { phase } else { 255 - phase };
        let sample_16 = ((sample as u32) << 7) | (sample as u32);
        if idx & 1 != 0 { sample_16 } else { sample_16 ^ 0x8000 }
    }

    fn fire_interrupts(&mut self, sys: &System) {
        if self.h7 {
            if self.name.starts_with("SPI") && !self.is_i2s() {
                // H7 vector numbers (SVD): SPI1 35, SPI2 36, SPI3 51,
                // SPI4 84, SPI5 85, SPI6 86.
                let irq = match self.name.as_str() {
                    "SPI1" => Some(35),
                    "SPI2" => Some(36),
                    "SPI3" => Some(51),
                    "SPI4" => Some(84),
                    "SPI5" => Some(85),
                    "SPI6" => Some(86),
                    _ => None,
                };
                if let Some(irq) = irq {
                    let ready = self.ready_toggle || self.rx_pending;
                    let err = (self.ier & (1 << 5) != 0 && self.udr_latched)
                        || (self.ier & (1 << 6) != 0 && self.ovr_latched)
                        || (self.ier & (1 << 7) != 0 && self.crc_err_latched)
                        || (self.ier & (1 << 8) != 0 && self.fre_latched)
                        || (self.ier & (1 << 9) != 0 && self.modf_latched);
                    if (self.ier & 1 != 0 && ready)
                        || (self.ier & 2 != 0 && self.ready_toggle)
                        || (self.ier & 8 != 0 && !self.bsy_live())
                        || err
                    {
                        sys.p.nvic.borrow_mut().set_intr_pending(irq);
                    }
                }
            }
            return;
        }
        if self.name.starts_with("SPI") && !self.is_i2s() {
            // SPI mode: fire when TXEIE or RXNEIE enabled and ready
            let legacy = match self.name.as_str() {
                "SPI1" | "SPI4" => Some(35),
                "SPI2" | "SPI5" => Some(36),
                "SPI3" | "SPI6" => Some(51),
                _ => None,
            };
            let irq = self.irq_override.filter(|&v| v >= 0).or(legacy);
            if let Some(irq) = irq {
                let txeie = (self.cr2 >> 1) & 1;
                let rxneie = self.cr2 & 1;
                // Level flags as composed in SR: TXE is always set in the
                // instant-completion model (TX buffer empty), RXNE while a
                // received word waits unread. (The pre-fix ready_toggle
                // gate pended on alternating SR reads — same defect class
                // as the SR compose, fwhunt5d2.)
                if txeie != 0 || (rxneie != 0 && self.rx_pending) {
                    sys.p.nvic.borrow_mut().set_intr_pending(irq);
                }
                // ERRIE (CR2 bit 5): any latched error flag pends the
                // same IRQ (silicon ORs MODF/OVR/FRE/CRCERR into it).
                if self.cr2 & (1 << 5) != 0
                    && (self.ovr_latched
                        || self.modf_latched
                        || self.fre_latched
                        || self.crc_err_latched)
                {
                    sys.p.nvic.borrow_mut().set_intr_pending(irq);
                }
            }
        }
    }

    /// Harness = the faulty peer: corrupt the next received CRC word so a
    /// CRCNEXT compare mismatches and latches CRCERR. (With an honest
    /// loopback the CRC always matches, so no test could observe the
    /// flag otherwise.) Corrupts the computed register itself (a bit-flip
    /// on the wire is equivalent), so the RXCRCR read path — which serves
    /// the live register while CRCEN is set — shows the corruption too.
    pub fn fault_crc(&mut self) {
        self.crc_rx ^= 0x00FF;
        if !self.crc_enabled() {
            self.rxcrcr = self.crc_rx as u32;
        }
    }

    // ── H7-family layout ──────────────────────────────────────────────
    // Register offsets (H743 SVD SPI1): CR1@0x00, CR2@0x04, CFG1@0x08,
    // CFG2@0x0C, IER@0x10, SR@0x14, IFCR@0x18, TXDR@0x20, RXDR@0x30,
    // CRCPOLY@0x40, TXCRC@0x44, RXCRC@0x48, UDRDR@0x4C, CGFR@0x50.
    // Transfer clocking is synchronous on the TXDR write (same model
    // contract as the F4 DR path), so a completed master transfer is
    // immediately TXC/EOT-complete; RX data waits in RXDR.

    fn h7_frame_bits(&self) -> u32 {
        (self.cfg1 & 0x1F) + 1
    }

    /// Bytes currently packed in the H7 RX FIFO (frames × frame size).
    fn h7_rx_bytes(&self) -> u32 {
        let bits = self.h7_frame_bits().max(1);
        self.rx_queue.len() as u32 * ((bits + 7) / 8)
    }

    fn read_h7(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            // CSTART (bit9) / CSUSP (bit10) are self-clearing on silicon:
            // they read 0 (masking here keeps guest RMW of CR1 from
            // re-presenting stale request bits — PX4 FMUv6x SPI5 spin).
            0x0000 => self.cr1 & !((1 << 9) | (1 << 10)),
            0x0004 => self.cr2,
            0x0008 => self.cfg1,
            0x000C => self.cfg2,
            0x0010 => self.ier,
            0x0014 => {
                // SR: TXP(1) is level-true (the synchronous model drains
                // the TX FIFO instantly, so it is always empty); RXP(0)/
                // DXP(2) mirror a pending RX word. RXWNE(15) +
                // RXPLVL(14:13)=01 likewise. (The F4 ready-toggle
                // alternation must NOT be used here: the H7 HAL reads SR
                // twice per loop iteration — TXP test, then RXNE test —
                // and an alternating TXP is sampled clear forever.)
                // EOT(3)/TXC(12) assert once no transfer is in flight.
                // TXTF(4) mirrors the (never-full) TX FIFO.
                self.ready_toggle = !self.ready_toggle;
                self.sr_seen = true;
                let mut sr = (1 << 4) | (1 << 1); // TXTF | TXP
                // RX packing level (bytes): RXPLVL = partial-word byte
                // count (01/10/11), RXWNE = a full 32-bit word packed.
                // (Legacy slave-clock pending with an empty queue
                // reports one frame's worth, like the pre-queue model.)
                let rx_bytes = {
                    let qb = self.h7_rx_bytes();
                    if qb == 0 && self.rx_pending {
                        // legacy slave-clock pending (single rx_buffer)
                        ((self.h7_frame_bits().max(1) + 7) / 8)
                    } else {
                        qb
                    }
                };
                if rx_bytes >= 4 {
                    sr |= 1 << 15; // RXWNE: full word packed
                }
                let lvl = if rx_bytes >= 4 { (rx_bytes % 4).min(3) } else { rx_bytes.min(3) };
                sr |= lvl << 13; // RXPLVL
                if rx_bytes > 0 {
                    sr |= 0b101; // RXP | DXP
                }
                if !self.bsy_flight {
                    sr |= (1 << 3) | (1 << 12); // EOT | TXC
                }
                if self.h7_susp { sr |= 1 << 11; } // SUSP (post-CSUSP)
                if self.udr_latched { sr |= 1 << 5; }
                if self.ovr_latched { sr |= 1 << 6; }
                if self.crc_err_latched { sr |= 1 << 7; }
                if self.fre_latched { sr |= 1 << 8; }
                if self.modf_latched { sr |= 1 << 9; }
                if self.is_i2s() {
                    let v = if self.ready_toggle { 0b11 } else { 0 };
                    self.sr_seen = false;
                    return v;
                }
                self.fire_interrupts(sys);
                sr
            }
            0x0018 => 0, // IFCR reads 0
            0x0020 => 0, // TXDR is write-only
            0x0030 => {
                if self.is_i2s() {
                    let v = crate::system::audio_source_next()
                        .map(|s| s as u32 & 0xFFFF)
                        .unwrap_or_else(|| self.generate_i2s_audio());
                    self.rx_buffer = 0;
                    self.rx_pending = false;
                    self.bsy_flight = false;
                    return v;
                }
                // FIFO pop (master + slave-clock frames); the legacy
                // single rx_buffer serves slave_clock pushes that
                // predate the queue when the queue is empty.
                if let Some(f) = self.rx_queue.pop_front() {
                    self.rx_pending = !self.rx_queue.is_empty();
                    self.bsy_flight = false;
                    return f;
                }
                let v = self.rx_buffer;
                self.rx_buffer = 0;
                self.rx_pending = false;
                self.bsy_flight = false;
                v
            }
            0x0040 => self.crcpr,
            0x0044 => {
                if self.crc_enabled() { self.crc_tx as u32 } else { self.txcrcr }
            }
            0x0048 => {
                if self.crc_enabled() { self.crc_rx as u32 } else { self.rxcrcr }
            }
            0x004C => 0,
            0x0050 => self.cgfr,
            _ => 0,
        }
    }

    fn write_h7(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x0000 => {
                let old = self.cr1;
                self.cr1 = value;
                // CSUSP (bit10) write completes a suspension cancel: SR.SUSP
                // asserts; the next CSTART (bit9) clears it (RM0433/HAL poll).
                // CSUSP wins in a combined write (guest RMW may carry a
                // stale CSTART bit — readback masks it, but be safe).
                if value & (1 << 10) != 0 { self.h7_susp = true; }
                else if value & (1 << 9) != 0 { self.h7_susp = false; }
                if value & 1 != 0 && old & 1 == 0 && self.crc_enabled() {
                    self.crc_tx = 0xFFFF;
                    self.crc_rx = 0xFFFF;
                }
                // SPE clear (1->0, e.g. HAL SPI_CloseTransfer between
                // transfers, or a MODF recovery) flushes the RX FIFO:
                // a byte received during Transmit must not surface as
                // the first Receive byte of the next transfer.
                if value & 1 == 0 && old & 1 != 0 && !self.is_i2s() {
                    self.rx_queue.clear();
                    self.rx_pending = false;
                }
            }
            0x0004 => {
                self.cr2 = value;
                self.fire_interrupts(sys);
            }
            0x0008 => {
                let old = self.cfg1;
                self.cfg1 = value;
                if value & (1 << 22) != 0 && old & (1 << 22) == 0 {
                    self.crc_tx = 0xFFFF;
                    self.crc_rx = 0xFFFF;
                }
            }
            0x000C => self.cfg2 = value,
            0x0010 => {
                self.ier = value;
                self.fire_interrupts(sys);
            }
            0x0014 => {}
            0x0018 => {
                // IFCR (RM0433/SVD): each clear bit drops only its SR
                // flag — UDRC(5), OVRC(6), CRCEC(7), TIFREC(8),
                // MODFC(9), SUSPC(11); EOTC(3)/TXTFC(4)/TSERFC(10)
                // flag state here is level-composed in the SR read.
                // MODFC must NOT clear CFG2.MASTER or CR1.SPE (the
                // pre-fix arm did: ChibiOS spi_lld_start writes
                // CFG2|MASTER then IFCR=0xFFFFFFFF, leaving MASTER=0
                // and every master TXDR write in the slave preload
                // path — ArduPilot Pixhawk6X FRAM RDID returned
                // zeros, "Unknown RAMTRON device", fwhunt5a).
                if value & (1 << 11) != 0 { self.h7_susp = false; }
                if value & (1 << 5) != 0 { self.udr_latched = false; }
                if value & (1 << 6) != 0 { self.ovr_latched = false; }
                if value & (1 << 7) != 0 { self.crc_err_latched = false; }
                if value & (1 << 8) != 0 { self.fre_latched = false; }
                if value & (1 << 9) != 0 { self.modf_latched = false; }
            }
            0x0020 => {
                if self.is_i2s() {
                    crate::system::audio_capture_push(value as u16);
                    self.rx_buffer = self.generate_i2s_audio();
                    self.rx_pending = true;
                    return;
                }
                let bits = self.h7_frame_bits();
                let mask: u32 = if bits >= 32 { u32::MAX } else { (1u32 << bits) - 1 };
                if self.cfg2 & (1 << 22) == 0 {
                    self.slave_tx = value & mask;
                    self.slave_tx_valid = true;
                    self.arm_bsy(u64::MAX);
                    return;
                }
                let nbytes = ((bits + 7) / 8) as i32;
                let device = self.active_device(sys);
                let mut rx: u32 = 0;
                for i in (0..nbytes).rev() {
                    let byte = ((value >> (8 * i)) & 0xFF) as u8;
                    let rbyte = if let Some(ref d) = device {
                        let mut d = d.borrow_mut();
                        d.write(sys, (), byte);
                        d.read(sys, ()) as u32
                    } else {
                        0xFF
                    };
                    self.tap_observe(sys, &device, byte);
                    rx = (rx << 8) | rbyte;
                }
                // FIFO push (4 words deep): overrun latches only when
                // the queue is already holding 4 words of frames.
                if self.h7_rx_bytes() >= 16 && !self.rx_queue.is_empty() {
                    self.ovr_latched = true;
                }
                self.rx_queue.push_back(rx);
                self.rx_buffer = rx;
                self.rx_pending = true;
                self.crc_advance(value & mask, rx);
                self.bsy_flight = false;
            }
            0x0030 => {}
            0x0040 => self.crcpr = value,
            0x0044 => {
                if !self.crc_enabled() {
                    self.txcrcr = value;
                }
            }
            0x0048 => {
                if !self.crc_enabled() {
                    self.rxcrcr = value;
                }
            }
            0x004C => {}
            0x0050 => self.cgfr = value,
            _ => {}
        }
    }
}

impl Peripheral for Spi {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        if self.h7 {
            return self.read_h7(sys, offset);
        }
        match offset {
            0x0000 => self.cr1,
            0x0004 => self.cr2,
            0x0008 => {
                self.ready_toggle = !self.ready_toggle;
                // Live SR: TXE and RXNE are INDEPENDENT silicon flags
                // (RM0090/RM0434 SPI_SR): TXE=1 whenever the TX buffer is
                // empty (the instant-completion transfer model empties it
                // in the DR write itself, so TXE reads 1 always, SR reset
                // value included); RXNE=1 only while a received word waits
                // unread (rx_pending, set on transfer completion, cleared
                // on DR read). The pre-fix per-read ready_toggle composed
                // both flags from one alternating bit: firmware that reads
                // SR exactly twice per loop iteration (TXE test, then RXNE
                // test — Flipper's furi_hal_spi_bus_trx) phase-locks with
                // one flag sampled clear forever and never writes DR
                // (fwhunt5d2 pin classic_sr_txe_rxne_independent_paired_
                // reads; same law already applied to the H7 arm above).
                // BSY follows a transfer in flight; OVR/MODF/FRE are the
                // latched error flags; CRCERR is computed on CRCNEXT
                // compares (see DR write path). Reading SR arms the
                // SR→DR clear sequence for the latched flags.
                self.sr_seen = true;
                let mut sr = 0b10; // TXE
                if self.rx_pending { sr |= 0b01; } // RXNE
                // BSY follows an actual transfer in flight: set on a DR
                // write; master clears at byte-time end, slave preload
                // clears when the byte is drained by a DR read
                // (silicon: BSY while the shift register is moving). It is
                // NOT bare SPE — CR1=0xF7 has SPE set with nothing moving,
                // and the firmware SR-default check pins SR=0x3 there.
                if self.bsy_live() {
                    sr |= 1 << 7;
                }
                if self.ovr_latched { sr |= 1 << 6; }
                if self.modf_latched { sr |= 1 << 5; }
                if self.fre_latched { sr |= 1 << 8; }
                if self.crc_err_latched { sr |= 1 << 4; }
                if self.is_i2s() {
                    // I2S SR: RXNE, TXE, etc (no SPI error flags)
                    let v = if self.ready_toggle { 0b11 } else { 0 };
                    self.sr_seen = false;
                    return v;
                }
                self.fire_interrupts(sys);
                sr
            }
            0x000C => {
                let v = if self.is_i2s() {
                    // I2S mode: consume the WAV source when loaded (DMA
                    // PERIPH->MEM reads go through this path), else the
                    // synthetic generator.
                    crate::system::audio_source_next()
                        .map(|s| s as u32 & 0xFFFF)
                        .unwrap_or_else(|| self.generate_i2s_audio())
                } else {
                    // Oldest queued byte first (DMA atomic servicing);
                    // empty queue falls back to the legacy single slot.
                    // RXNE follows the unread backlog (cleared here when
                    // the last waiting word is drained).
                    match self.rx_fifo.pop_front() {
                        Some(v) => { self.rx_pending = !self.rx_fifo.is_empty(); v }
                        None => { self.rx_pending = false; self.rx_buffer }
                    }
                };
                self.rx_buffer = 0;
                // Draining the byte ends the flight (BSY clears).
                self.bsy_flight = false;
                // DR read completes the SR→DR sequence: clear latched
                // error flags only if an SR read armed it (a lone DR read
                // with no preceding SR read leaves flags set, like silicon).
                // MODF additionally forces master mode off (MSTR clear +
                // SPE clear per RM0090 — the peripheral drops to slave).
                if self.sr_seen {
                    self.ovr_latched = false;
                    self.fre_latched = false;
                    self.crc_err_latched = false;
                    if self.modf_latched {
                        self.modf_latched = false;
                        self.cr1 &= !((1 << 2) | (1 << 6)); // MSTR+SPE clear
                    }
                    self.sr_seen = false;
                }
                v
            }
             0x0010 => self.crcpr,
             0x0014 => {
                 // RXCRCR reads the live RX CRC register when CRCEN is set
                 // (computed over received frames); with CRCEN clear it is
                 // plain storage (legacy spi_tft_test writes 0xAA there).
                 if self.cr1 & (1 << 13) != 0 {
                     self.crc_rx as u32
                 } else {
                     self.rxcrcr
                 }
             }
             0x0018 => {
                 if self.cr1 & (1 << 13) != 0 {
                     self.crc_tx as u32
                 } else {
                     self.txcrcr
                 }
             }
             0x001C => self.i2scfgr,
             0x0020 => self.i2spr,
            _ => 0
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if self.h7 {
            self.write_h7(sys, offset, value);
            return;
        }
        match offset {
            // CR1 stores verbatim (MSTR bit 2 selects master/slave, SSM/SSI
            // software-slave management, LSBFIRST/BR/CPOL/CPHA, CRCEN/CRCNEXT
            // CRC control, BIDIMODE/BIDIOE, RXONLY). Slave mode (MSTR=0) is
            // stored but transfers still run the master path: the model has
            // no external SCK driver, so NSS never gates and DR writes still
            // clock the attached device (documented substitute — firmware
            // probing MSTR=0 observes the stored bit + working transfers,
            // never slave-gated behavior). CRCEN/CRCNEXT store; the CRC
            // registers (RXCRCR/TXCRCR) are readable/writable storage, never
            // computed (documented substitute).
            0x0000 => {
                let old = self.cr1;
                self.cr1 = value;
                // CRC calculation resets when CRCEN is newly set or when
                // the peripheral is newly enabled (silicon behavior).
                if value & (1 << 13) != 0 && old & (1 << 13) == 0 {
                    self.crc_tx = 0xFFFF;
                    self.crc_rx = 0xFFFF;
                }
                if value & (1 << 6) != 0 && old & (1 << 6) == 0 {
                    self.crc_tx = 0xFFFF;
                    self.crc_rx = 0xFFFF;
                }
            }
            0x0004 => {
                self.cr2 = value;
                self.fire_interrupts(sys);
            }
             0x000C => {
                if self.is_i2s() {
                    // I2S mode: TX data push to the capture FIFO; RX mirror
                    // comes from the generator.
                    crate::system::audio_capture_push(value as u16);
                    self.rx_buffer = self.generate_i2s_audio();
                } else if self.cr1 & (1 << 2) == 0 {
                    // Slave mode (MSTR=0): DR writes PRELOAD the slave TX
                    // buffer when the gate is closed (no SCK from the slave
                    // side — silicon buffers for the master's clock). When
                    // the gate is open (SSM+SSI software select), the write
                    // still preloads (a slave never self-clocks); the byte
                    // ships on the next `slave_clock`. RXNE/BSY follow the
                    // preload so firmware polls correctly.
                    self.slave_tx = value & if self.is_16bits() { 0xFFFF } else { 0xFF };
                    self.slave_tx_valid = true;
                    self.rx_pending = true; // RXNE follows the preload (above)
                    self.arm_bsy(u64::MAX);
                    // A DR write also completes the SR→DR sequence.
                    if self.sr_seen {
                        self.ovr_latched = false;
                        self.fre_latched = false;
                        self.crc_err_latched = false;
                        if self.modf_latched {
                            self.modf_latched = false;
                            self.cr1 &= !((1 << 2) | (1 << 6));
                        }
                        self.sr_seen = false;
                    }
                } else {
                    // CRCNEXT (CR1 bit 12): this transfer carries the CRC
                    // word, not data — compare the received word against
                    // the computed RX CRC and latch CRCERR on mismatch
                    // (silicon checks the peer's CRC here). CRCNEXT
                    // self-clears after the transfer.
                    if self.cr1 & (1 << 12) != 0 {
                        let device = self.active_device(sys);
                        let rx = if let Some(ref d) = device {
                            let mut d = d.borrow_mut();
                            if self.is_16bits() {
                                d.write(sys, (), (value >> 8) as u8);
                                let hi = d.read(sys, ()) as u32;
                                d.write(sys, (), value as u8);
                                (hi << 8) | d.read(sys, ()) as u32
                            } else {
                                d.write(sys, (), value as u8);
                                d.read(sys, ()) as u32
                            }
                        } else {
                            0xFF
                        };
                        if self.is_16bits() {
                            self.tap_observe(sys, &device, (value >> 8) as u8);
                            self.tap_observe(sys, &device, value as u8);
                        } else {
                            self.tap_observe(sys, &device, value as u8);
                        }
                        let mask = if self.is_16bits() { 0xFFFF } else { 0xFF };
                        if (rx & mask) != (self.crc_rx as u32 & mask) {
                            self.crc_err_latched = true;
                        }
                        self.rx_buffer = rx;
                        self.rx_pending = true; // RXNE: CRC word waiting
                        if crate::system::dma_write_active() && self.rx_fifo.len() < 8192 {
                            self.rx_fifo.push_back(rx);
                        }
                        self.cr1 &= !(1 << 12); // CRCNEXT self-clears
                        // NOTE: no SR→DR clear here (unlike the data path):
                        // the firmware must observe CRCERR with an SR read
                        // AFTER this transfer, and the transfer itself was
                        // a DR write — clearing here would wipe the flag
                        // before any SR read could arm. The next SR→DR
                        // sequence clears it normally.
                        return;
                    }
                    let had_unread = self.rx_buffer != 0;
                    let device = self.active_device(sys);
                    if let Some(ref d) = device {
                        let mut d = d.borrow_mut();
                        if self.is_16bits() {
                            d.write(sys, (), (value >> 8) as u8);
                            self.rx_buffer = (d.read(sys, ()) as u32) << 8;
                            d.write(sys, (), value as u8);
                            self.rx_buffer |= d.read(sys, ()) as u32;
                        } else {
                            let v = value as u8;
                            d.write(sys, (), v);
                            self.rx_buffer = d.read(sys, ()) as u32;
                        }
                    } else {
                        self.rx_buffer = 0xFF;
                    }
                    if self.is_16bits() {
                        self.tap_observe(sys, &device, (value >> 8) as u8);
                        self.tap_observe(sys, &device, value as u8);
                    } else {
                        self.tap_observe(sys, &device, value as u8);
                    }
                    // Queue for DMA RX draining (see rx_fifo doc);
                    // polled writes keep single-slot semantics.
                    if crate::system::dma_write_active() && self.rx_fifo.len() < 8192 {
                        self.rx_fifo.push_back(self.rx_buffer);
                    }
                    // OVR: the previous byte was never drained. (rx_buffer
                    // is 0 both reset and after a DR read, so any nonzero
                    // residue means unread data — 0x00 data reads as no-OVR,
                    // the one honest blind spot, documented.)
                    if had_unread {
                        self.ovr_latched = true;
                    }
                    // FRE: TI-mode header desync substitute.
                    if self.cr2 & (1 << 4) != 0 {
                        self.fre_latched = true;
                    }
                    // CRC advances over the transferred TX/RX pair.
                    self.crc_advance(value, self.rx_buffer);
                    // The received word waits unread: RXNE asserts until
                    // the DR read drains it (SR compose above).
                    self.rx_pending = true;
                    // The transfer is now in flight (BSY) for one byte
                    // time; it clears without a DR read (silicon).
                    self.arm_master_bsy();
                    // A DR write also completes the SR→DR sequence.
                    if self.sr_seen {
                        self.ovr_latched = false;
                        self.fre_latched = false;
                        self.crc_err_latched = false;
                        if self.modf_latched {
                            self.modf_latched = false;
                            self.cr1 &= !((1 << 2) | (1 << 6));
                        }
                        self.sr_seen = false;
                    }
                }
            }
             0x0010 => self.crcpr = value & 0xFFFF,
             0x0014 => self.rxcrcr = value & 0xFFFF,
             0x0018 => self.txcrcr = value & 0xFFFF,
             0x001C => self.i2scfgr = value & 0xFFF,
             0x0020 => self.i2spr = value & 0x3FF,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sys_with_flash() -> ::std::rc::Rc<crate::system::System> {
        let mut ext = crate::system::get_ext_devices().lock().unwrap();
        let flash = crate::ext_devices::spi_flash::SpiFlash::new(
            crate::ext_devices::spi_flash::SpiFlashConfig {
                peripheral: "SPI3".into(), jedec_id: 0xEF4015,
                content: vec![0xFF; 0x1000], size: 0x1000, cs: Some("PB12".into()),
            });
        ext.spi_flashes.push(std::rc::Rc::new(std::cell::RefCell::new(flash)));
        drop(ext);
        ::std::rc::Rc::new(crate::system::WasmSystem::new())
    }

    fn w(sys: &crate::system::System, addr: u32, v: u32) {
        sys.p.write(sys, addr, 4, v);
    }
    fn r(sys: &crate::system::System, addr: u32) -> u32 {
        sys.p.read(sys, addr, 4)
    }

    #[test]
    fn firmware_flow_via_gpio_cs() {
        let sys = sys_with_flash();
        // GPIOB MODER: PB12 output, PB13-15 AF5
        w(&sys, 0x40020400, (1u32 << 24) | (2 << 26) | (2 << 28) | (2 << 30));
        w(&sys, 0x40020414, 1 << 12); // cs high
        w(&sys, 0x40003C00, 0x364);   // SPI3 CR1
        w(&sys, 0x40003C00, 0x364 | 0x40); // SPE
        // JEDEC
        w(&sys, 0x40020414, 1 << (12+16)); // cs low
        w(&sys, 0x40003C0C, 0x9F);
        let _dummy = r(&sys, 0x40003C0C); // MISO during cmd byte
        w(&sys, 0x40003C0C, 0);
        let j0 = r(&sys, 0x40003C0C);
        w(&sys, 0x40003C0C, 0);
        let j1 = r(&sys, 0x40003C0C);
        w(&sys, 0x40003C0C, 0);
        let j2 = r(&sys, 0x40003C0C);
        w(&sys, 0x40020414, 1 << 12); // cs high
        assert_eq!((j0 & 0xFF, j1 & 0xFF, j2 & 0xFF), (0xEF, 0x40, 0x15), "jedec");
        // WEL
        w(&sys, 0x40020414, 1 << (12+16));
        w(&sys, 0x40003C0C, 0x06);
        w(&sys, 0x40020414, 1 << 12);
        // status
        w(&sys, 0x40020414, 1 << (12+16));
        w(&sys, 0x40003C0C, 0x05);
        let _st_dummy = r(&sys, 0x40003C0C);
        w(&sys, 0x40003C0C, 0x00);
        let st = r(&sys, 0x40003C0C);
        w(&sys, 0x40020414, 1 << 12);
        assert_eq!(st & 0xFF, 0x02, "WEL");
        // page program 3 bytes at 0x10
        w(&sys, 0x40020414, 1 << (12+16));
        w(&sys, 0x40003C0C, 0x02);
        w(&sys, 0x40003C0C, 0x00);
        w(&sys, 0x40003C0C, 0x00);
        w(&sys, 0x40003C0C, 0x10);
        w(&sys, 0x40003C0C, b'A' as u32);
        w(&sys, 0x40003C0C, b'B' as u32);
        w(&sys, 0x40003C0C, b'C' as u32);
        w(&sys, 0x40020414, 1 << 12); // cs high -> commit, WEL cleared
        // status: WEL cleared after program
        w(&sys, 0x40020414, 1 << (12+16));
        w(&sys, 0x40003C0C, 0x05);
        let _st2_dummy = r(&sys, 0x40003C0C);
        w(&sys, 0x40003C0C, 0x00);
        let st2 = r(&sys, 0x40003C0C);
        w(&sys, 0x40020414, 1 << 12);
        assert_eq!(st2 & 0xFF, 0x00, "WEL cleared after program");
        // read back
        w(&sys, 0x40020414, 1 << (12+16));
        w(&sys, 0x40003C0C, 0x03);
        w(&sys, 0x40003C0C, 0x00);
        w(&sys, 0x40003C0C, 0x00);
        w(&sys, 0x40003C0C, 0x10);
        let _b_dummy = r(&sys, 0x40003C0C);
        w(&sys, 0x40003C0C, 0);
        let b0 = r(&sys, 0x40003C0C);
        w(&sys, 0x40003C0C, 0);
        let b1 = r(&sys, 0x40003C0C);
        w(&sys, 0x40003C0C, 0);
        let b2 = r(&sys, 0x40003C0C);
        w(&sys, 0x40020414, 1 << 12);
        assert_eq!((b0 & 0xFF, b1 & 0xFF, b2 & 0xFF), (b'A' as u32, b'B' as u32, b'C' as u32), "readback");
        // WREN + sector erase 4k, then verify content is 0xFF again
        w(&sys, 0x40020414, 1 << (12+16));
        w(&sys, 0x40003C0C, 0x06);
        w(&sys, 0x40020414, 1 << 12);
        w(&sys, 0x40020414, 1 << (12+16));
        w(&sys, 0x40003C0C, 0x20);
        w(&sys, 0x40003C0C, 0x00);
        w(&sys, 0x40003C0C, 0x00);
        w(&sys, 0x40003C0C, 0x00);
        w(&sys, 0x40020414, 1 << 12);
        // status: WEL cleared after erase
        w(&sys, 0x40020414, 1 << (12+16));
        w(&sys, 0x40003C0C, 0x05);
        let _st3_dummy = r(&sys, 0x40003C0C);
        w(&sys, 0x40003C0C, 0x00);
        let st3 = r(&sys, 0x40003C0C);
        w(&sys, 0x40020414, 1 << 12);
        assert_eq!(st3 & 0xFF, 0x00, "WEL cleared after erase");
        // read back: all 0xFF
        w(&sys, 0x40020414, 1 << (12+16));
        w(&sys, 0x40003C0C, 0x03);
        w(&sys, 0x40003C0C, 0x00);
        w(&sys, 0x40003C0C, 0x00);
        w(&sys, 0x40003C0C, 0x10);
        let _e_dummy = r(&sys, 0x40003C0C);
        w(&sys, 0x40003C0C, 0);
        let e0 = r(&sys, 0x40003C0C);
        w(&sys, 0x40003C0C, 0);
        let e1 = r(&sys, 0x40003C0C);
        w(&sys, 0x40003C0C, 0);
        let e2 = r(&sys, 0x40003C0C);
        w(&sys, 0x40020414, 1 << 12);
        assert_eq!((e0 & 0xFF, e1 & 0xFF, e2 & 0xFF), (0xFF, 0xFF, 0xFF), "erased");
    }

    /// Classic-layout SR TXE/RXNE independence (Flipper Zero 1.5.1 stall,
    /// fwhunt5d2): Flipper's furi_hal_spi_bus_trx reads SR exactly twice
    /// per loop iteration (TXE test, then RXNE test) and writes DR only
    /// when the TXE read passes (r4 latch). The pre-fix ready_toggle
    /// alternation composes both flags from one per-read toggle, so the
    /// paired reads phase-lock and the DR-write path is never taken
    /// again — proven live by a 40k single-step census looping at
    /// 0x800e9a8..0xe9ca forever (LR in cc1101_spi_trx, no fault, no
    /// transfer). Silicon (RM0434/RM0090 SPI_SR): TXE and RXNE are
    /// independent flags (TXE=1 with TX buffer empty, RXNE=1 with an
    /// RX word waiting). The H7 arm already carries this fix for the
    /// identical shape (see the read_h7 SR comment); this pin covers
    /// the classic layout the WB55/F4 HAL uses.
    #[test]
    fn classic_sr_txe_rxne_independent_paired_reads() {
        let sys = sys_with_flash();
        let ext_devs = crate::system::get_ext_devices();
        let mut ext = ext_devs.lock().unwrap();
        let mut boxed = Spi::new_layout("SPI1", &ext, false).expect("SPI1");
        drop(ext);
        let spi = boxed.as_any_mut().downcast_mut::<Spi>().unwrap();
        assert!(!spi.h7);
        spi.write(&sys, 0x00, 0x354); // CR1 SPE|MSTR|SSM|SSI|BR=/8 (Flipper)
        // Idle SR: TXE set, RXNE clear, stable across repeated reads.
        let s0 = spi.read(&sys, 0x08);
        assert_eq!(s0 & 0b11, 0b10, "idle SR TXE=1 RXNE=0: {:#x}", s0);
        let s1 = spi.read(&sys, 0x08);
        assert_eq!(s1 & 0b11, 0b10, "idle SR stable on re-read: {:#x}", s1);
        // Flipper loop shape: one TXE read (write DR if set), one RXNE
        // read (consume if set), bounded iterations. No peer: MISO=0xFF.
        let mut rx = None;
        for _ in 0..100 {
            if spi.read(&sys, 0x08) & 0b10 != 0 {
                spi.write(&sys, 0x0C, 0x30); // DR: SRES strobe byte
            }
            if spi.read(&sys, 0x08) & 0b01 != 0 {
                rx = Some(spi.read(&sys, 0x0C) & 0xFF);
                break;
            }
        }
        assert_eq!(rx, Some(0xFF), "paired-read loop must complete");
        // RXNE clears after the DR read.
        assert_eq!(spi.read(&sys, 0x08) & 0b01, 0, "RXNE cleared after DR read");
    }

    /// H7-layout pin (OpenMV4 stall, 2026-12-13): an SPI3 built with the
    /// H7 register map must (a) present TXP at SR+0x14 so HAL TX polls
    /// terminate, (b) clock bytes on TXDR+0x20 writes and return MISO on
    /// RXDR+0x30 reads (JEDEC round-trip through the registered flash),
    /// (c) assert TXC/EOT after a master write, and (d) clear OVR via
    /// IFCR, not via SR reads.
    #[test]
    fn h7_layout_tx_poll_and_jedec() {
        let sys = sys_with_flash();
        let ext_devs = crate::system::get_ext_devices();
        let mut ext = ext_devs.lock().unwrap();
        let mut boxed = Spi::new_layout("SPI3", &ext, true).expect("SPI3");
        drop(ext);
        let spi = boxed.as_any_mut().downcast_mut::<Spi>().unwrap();
        assert!(spi.h7);
        let sr = |s: &mut Spi| s.read(&sys, 0x14);
        let txdr = |s: &mut Spi, v: u32| s.write(&sys, 0x20, v);
        let rxdr = |s: &mut Spi| s.read(&sys, 0x30);
        spi.write(&sys, 0x0C, 1 << 22); // CFG2.MASTER
        spi.write(&sys, 0x08, 7); // CFG1.DSIZE=7 (8-bit)
        spi.write(&sys, 0x00, 1); // CR1.SPE
        let mut seen_txp = false;
        for _ in 0..4 {
            if sr(spi) & 0b10 != 0 { seen_txp = true; break; }
        }
        assert!(seen_txp, "H7 SR TXP never set");
        w(&sys, 0x40020400, (1u32 << 24) | (2 << 26) | (2 << 28) | (2 << 30));
        w(&sys, 0x40020414, 1 << 12);
        w(&sys, 0x40020414, 1 << (12 + 16));
        txdr(spi, 0x9F);
        let _dummy = rxdr(spi);
        txdr(spi, 0);
        let j0 = rxdr(spi);
        txdr(spi, 0);
        let j1 = rxdr(spi);
        txdr(spi, 0);
        let j2 = rxdr(spi);
        w(&sys, 0x40020414, 1 << 12);
        assert_eq!((j0 & 0xFF, j1 & 0xFF, j2 & 0xFF), (0xEF, 0x40, 0x15), "h7 jedec");
        let s = sr(spi);
        assert_ne!(s & (1 << 12), 0, "TXC set: {:#x}", s);
        assert_ne!(s & (1 << 3), 0, "EOT set: {:#x}", s);
        w(&sys, 0x40020414, 1 << (12 + 16));
        // RX FIFO (4 words): flooding without RXDR reads latches OVR
        // only once 4 words are already queued (the pre-queue model
        // latched on the second unread byte — silicon packs bytes).
        for _ in 0..20 { txdr(spi, 0x05); }
        let mut seen_ovr = false;
        for _ in 0..4 {
            if sr(spi) & (1 << 6) != 0 { seen_ovr = true; break; }
        }
        assert!(seen_ovr, "H7 OVR latched");
        spi.write(&sys, 0x18, 1 << 6); // IFCR.OVRC
        let mut cleared = false;
        for _ in 0..4 {
            if sr(spi) & (1 << 6) == 0 { cleared = true; break; }
        }
        assert!(cleared, "IFCR cleared OVR");
    }

    /// H7 IFCR (ArduPilot Pixhawk6X RDID stall, fwhunt5a): ChibiOS
    /// spi_lld_start writes CFG2=(cfg2|MASTER|SSOE), then
    /// IFCR=0xFFFFFFFF, then CR1|=SPE. IFCR.MODFC (bit 9) clears only
    /// the MODF flag and IFCR.SUSPC (bit 11) only SUSP (RM0433/SVD) —
    /// neither may clear CFG2.MASTER or CR1.SPE. The pre-fix bit11 arm
    /// cleared both, so MASTER stayed 0, TXDR writes took the slave
    /// preload path, and the FRAM RDID read back zeros ("Unknown
    /// RAMTRON device" panic on real ArduPilot Pixhawk6X firmware).
    #[test]
    fn h7_ifcr_all_ones_after_cfg2_keeps_master_and_clocks() {
        let sys = sys_with_flash();
        let ext_devs = crate::system::get_ext_devices();
        let mut ext = ext_devs.lock().unwrap();
        let mut boxed = Spi::new_layout("SPI3", &ext, true).expect("SPI3");
        drop(ext);
        let spi = boxed.as_any_mut().downcast_mut::<Spi>().unwrap();
        assert!(spi.h7);
        // ChibiOS SPIv3 spi_lld_start order: CR1=MASRX, CFG1, CFG2 with
        // MASTER|SSOE (MODE3 CPOL|CPHA here), IER, IFCR=0xFFFFFFFF,
        // then CR1|=SPE.
        spi.write(&sys, 0x00, 1 << 8); // CR1.MASRX
        spi.write(&sys, 0x08, 7 | (1 << 14) | (1 << 15)); // CFG1 DSIZE=8 + DMAEN
        spi.write(&sys, 0x0C, (1 << 22) | (1 << 29) | (1 << 25) | (1 << 24)); // CFG2 MASTER|SSOE|CPOL|CPHA
        spi.write(&sys, 0x10, 1 << 6); // IER.OVRIE
        spi.write(&sys, 0x18, 0xFFFF_FFFF); // IFCR all-ones
        let cr1 = spi.read(&sys, 0x00);
        spi.write(&sys, 0x00, cr1 | 1); // CR1 |= SPE (guest RMW)
        assert_ne!(spi.read(&sys, 0x0C) & (1 << 22), 0,
            "IFCR must not clear CFG2.MASTER: {:#x}", spi.read(&sys, 0x0C));
        assert_ne!(spi.read(&sys, 0x00) & 1, 0, "CR1.SPE set after configure");
        // MODFC (bit 9) clears the MODF latch only.
        spi.fault_modf();
        assert_ne!(spi.read(&sys, 0x14) & (1 << 9), 0, "SR.MODF latched");
        spi.write(&sys, 0x18, 1 << 9); // IFCR.MODFC
        assert_eq!(spi.read(&sys, 0x14) & (1 << 9), 0, "MODFC cleared MODF");
        assert_ne!(spi.read(&sys, 0x0C) & (1 << 22), 0, "MODFC keeps CFG2.MASTER");
        // Master clocking still reaches the registered flash peer.
        w(&sys, 0x40020400, (1u32 << 24) | (2 << 26) | (2 << 28) | (2 << 30));
        w(&sys, 0x40020414, 1 << 12);
        w(&sys, 0x40020414, 1 << (12 + 16)); // CS low (PB12)
        let txdr = |s: &mut Spi, v: u32| s.write(&sys, 0x20, v);
        let rxdr = |s: &mut Spi| s.read(&sys, 0x30);
        txdr(spi, 0x9F);
        let _dummy = rxdr(spi);
        txdr(spi, 0);
        let j0 = rxdr(spi);
        txdr(spi, 0);
        let j1 = rxdr(spi);
        txdr(spi, 0);
        let j2 = rxdr(spi);
        w(&sys, 0x40020414, 1 << 12);
        assert_eq!((j0 & 0xFF, j1 & 0xFF, j2 & 0xFF), (0xEF, 0x40, 0x15),
            "JEDEC clocks after IFCR-all-ones configure");
    }

    /// H7 SR.SUSP (bit 11): asserts after a CR1.CSUSP write (the HAL/
    /// NuttX cancel-suspension poll — PX4 FMUv6x SPI5 init spun forever
    /// on it, §loopd), cleared by CSTART or IFCR bit11.
    #[test]
    fn h7_susp_follows_csusp() {
        let sys = crate::system::test_system_with(&crate::ext_devices::ExtDevices::default());
        let ext = crate::ext_devices::ExtDevices::default();
        let mut boxed = Spi::new_layout("SPI5", &ext, true).expect("SPI5");
        let spi = boxed.as_any_mut().downcast_mut::<Spi>().unwrap();
        assert_eq!(spi.read(&sys, 0x14) & (1 << 11), 0, "SUSP clear at reset");
        spi.write(&sys, 0x00, 1 | (1 << 10)); // SPE + CSUSP
        assert_ne!(spi.read(&sys, 0x14) & (1 << 11), 0, "SUSP set after CSUSP");
        spi.write(&sys, 0x00, 1 | (1 << 9)); // SPE + CSTART
        assert_eq!(spi.read(&sys, 0x14) & (1 << 11), 0, "SUSP cleared by CSTART");
        spi.write(&sys, 0x00, 1 | (1 << 10));
        assert_ne!(spi.read(&sys, 0x14) & (1 << 11), 0, "SUSP set again");
        spi.write(&sys, 0x18, 1 << 11); // IFCR.SUSPC
        assert_eq!(spi.read(&sys, 0x14) & (1 << 11), 0, "SUSP cleared by IFCR");
        // CSTART/CSUSP read back 0 (self-clearing); a combined write
        // (guest RMW carrying stale CSTART) still asserts SUSP via CSUSP.
        spi.write(&sys, 0x00, 1 | (1 << 9) | (1 << 10));
        assert_eq!(spi.read(&sys, 0x00) & ((1 << 9) | (1 << 10)), 0, "CR1 request bits self-clear on read");
        assert_ne!(spi.read(&sys, 0x14) & (1 << 11), 0, "CSUSP wins combined write");
    }

    /// H7 RX packing levels (OpenMV PAJ6100 stall, 2026-12-13): with
    /// 8-bit frames, SR RXPLVL counts packed BYTES (01/10/11) and
    /// RXWNE asserts only at a full 32-bit word — the HAL polling
    /// loops decode byte/half/word reads from exactly that, so a
    /// single pending byte must NOT raise RXWNE. RXDR pops oldest
    /// first; clearing SPE flushes the FIFO (CloseTransfer between
    /// HAL calls must not leak a Transmit-phase byte into Receive).
    #[test]
    fn h7_rx_packing_levels() {
        let sys = crate::system::test_system_with(&crate::ext_devices::ExtDevices::default());
        let ext = crate::ext_devices::ExtDevices::default();
        let mut boxed = Spi::new_layout("SPI3", &ext, true).expect("SPI3");
        let spi = boxed.as_any_mut().downcast_mut::<Spi>().unwrap();
        let sr = |s: &mut Spi| s.read(&sys, 0x14);
        let txdr = |s: &mut Spi, v: u32| s.write(&sys, 0x20, v);
        let rxdr = |s: &mut Spi| s.read(&sys, 0x30);
        let lvl = |s: &mut Spi| (sr(s) >> 13) & 0b11;
        let wne = |s: &mut Spi| sr(s) & (1 << 15) != 0;
        spi.write(&sys, 0x0C, 1 << 22); // CFG2.MASTER
        spi.write(&sys, 0x08, 7); // CFG1.DSIZE=7 (8-bit)
        spi.write(&sys, 0x00, 1); // CR1.SPE
        assert_eq!(lvl(spi), 0, "empty: RXPLVL=00");
        assert!(!wne(spi), "empty: RXWNE=0");
        txdr(spi, 0x11);
        assert_eq!(lvl(spi), 0b01, "1 byte: RXPLVL=01");
        assert!(!wne(spi), "1 byte: RXWNE=0 (HAL byte path)");
        txdr(spi, 0x22);
        assert_eq!(lvl(spi), 0b10, "2 bytes: RXPLVL=10");
        assert!(!wne(spi), "2 bytes: RXWNE=0");
        txdr(spi, 0x33);
        assert_eq!(lvl(spi), 0b11, "3 bytes: RXPLVL=11");
        txdr(spi, 0x44);
        assert!(wne(spi), "4 bytes: RXWNE=1 (full word packed)");
        // Pops drain oldest-first and walk the levels back down.
        assert_eq!(rxdr(spi) & 0xFF, 0xFF, "no-device MISO=0xFF");
        assert!(!wne(spi), "3 left: RXWNE=0 again");
        assert_eq!(lvl(spi), 0b11, "3 left: RXPLVL=11");
        let _ = rxdr(spi);
        assert_eq!(lvl(spi), 0b10, "2 left");
        let _ = rxdr(spi);
        assert_eq!(lvl(spi), 0b01, "1 left");
        let _ = rxdr(spi);
        assert_eq!(lvl(spi), 0, "drained: RXPLVL=00");
        assert_eq!(sr(spi) & 1, 0, "drained: RXP=0");
        // SPE clear flushes (Transmit byte must not leak into Receive).
        txdr(spi, 0x55);
        txdr(spi, 0x66);
        assert_eq!(lvl(spi), 0b10, "2 queued before flush");
        spi.write(&sys, 0x00, 0); // CR1.SPE=0
        assert_eq!(lvl(spi), 0, "SPE clear flushed RX FIFO");
        assert_eq!(sr(spi) & 1, 0, "flush: RXP=0");
    }

    /// F4 DMA-backlog drain (ArduPilot ChibiOS DMA SPI): the JS driver
    /// services a TX DMA stream atomically (every byte clocked before
    /// any DR read), so received bytes must queue and drain oldest-
    /// first. Pre-FIFO, DR reads returned [last, 0, 0, ...] and any
    /// DMA readback (RDID, register reads) was garbage.
    #[test]
    fn f4_rx_fifo_drains_dma_backlog_in_order() {
        use crate::ext_devices::spi_regfile::{SpiRegFile, SpiRegFileConfig, FRAMING_MFRC};
        let mut init = vec![0u8; 128];
        init[0x10] = 0xA1; init[0x11] = 0xB2; init[0x12] = 0xC3;
        let dev = SpiRegFile::new(SpiRegFileConfig {
            peripheral: "SPI1".into(), cs: None, size: 128,
            init, status: 0x00, framing: FRAMING_MFRC, ro_mask: vec![],
        });
        let mut ext = crate::ext_devices::ExtDevices::default();
        ext.spi_regfiles.push(std::rc::Rc::new(std::cell::RefCell::new(dev)));
        let sys = crate::system::test_system_with(&ext);
        let mut boxed = Spi::new("SPI1", &ext).expect("SPI1");
        let spi = boxed.as_any_mut().downcast_mut::<Spi>().unwrap();
        // CR1: SPE | MSTR (8-bit, MSB first).
        spi.write(&sys, 0x00, (1 << 6) | (1 << 2));
        let wr = |s: &mut Spi, v: u32| s.write(&sys, 0x0C, v);
        let rd = |s: &mut Spi| s.read(&sys, 0x0C) & 0xFF;
        // DMA-TX pattern: clock the read-addr byte + 3 dummies with NO
        // intervening DR reads (the atomic TX-stream servicing — the
        // DMA-write flag is what queues RX bytes; polled writes don't).
        crate::system::set_dma_write_active(true);
        wr(spi, 0x80 | 0x10);
        wr(spi, 0x00); wr(spi, 0x00); wr(spi, 0x00);
        crate::system::set_dma_write_active(false);
        // DMA-RX pattern: drain DR — status byte first, then regs in
        // order (MFRC framing), NOT [last, 0, 0].
        assert_eq!(rd(spi), 0x00, "addr-phase status");
        assert_eq!(rd(spi), 0xA1);
        assert_eq!(rd(spi), 0xB2);
        assert_eq!(rd(spi), 0xC3);
        // Polled pattern still works: write-then-read returns that byte.
        // (MFRC framing re-arms its address phase on CS deassert.)
        spi.devices[0].device.borrow_mut().cs_changed(&sys, false);
        wr(spi, 0x80 | 0x10);
        assert_eq!(rd(spi), 0x00);
        wr(spi, 0x00);
        assert_eq!(rd(spi), 0xA1);
        // Slave-role landing supersedes a master-DMA FIFO backlog:
        // queue a DMA byte, then clock MOSI in as slave — the DR read
        // must return the slave byte, not the stale FIFO front
        // (mock-consumer t_spi_slave_gate regression).
        crate::system::set_dma_write_active(true);
        wr(spi, 0x00);
        crate::system::set_dma_write_active(false);
        assert!(!spi.rx_fifo.is_empty(), "DMA byte queued");
        spi.write(&sys, 0x00, 0); // CR1: slave mode, SPE clear
        spi.slave_nss_asserted = true;
        assert_eq!(spi.slave_clock(&sys, 0xA5), 0xFF, "nothing preloaded");
        assert!(spi.rx_fifo.is_empty(), "slave landing cleared the backlog");
        assert_eq!(rd(spi), 0xA5, "MOSI lands in rx_buffer");
    }

    #[test]
    fn master_bsy_clears_at_byte_time_without_dr_read() {
        // Silicon: BSY clears when the shift register empties — HAL's
        // SPI_WaitOnFlagUntilTimeout polls BSY with NO intervening DR
        // read. The old latch-until-drained semantics hung Pybricks
        // (STM32F413) in its IMU SPI wait inside the DMA1_Stream4 IRQ
        // (SysTick starved behind it, tick frozen, timeout unreachable).
        let sys = sys_with_flash();
        let ext = crate::system::get_ext_devices().lock().unwrap();
        let mut boxed = Spi::new("SPI3", &ext).expect("SPI3");
        let spi = boxed.as_any_mut().downcast_mut::<Spi>().unwrap();
        // CR1: SPE | MSTR, BR=7 (prescaler 256) -> byte time 8*256=2048
        // inst (wide margin vs parallel-test count bumps).
        spi.write(&sys, 0x00, (1 << 6) | (1 << 2) | (7 << 3));
        spi.write(&sys, 0x0C, 0x42);
        let sr = spi.read(&sys, 0x08);
        assert!(sr & (1 << 7) != 0, "BSY set right after DR write: SR=0x{:x}", sr);
        crate::system::INSTRUCTION_COUNT.fetch_add(4096, std::sync::atomic::Ordering::Relaxed);
        let sr = spi.read(&sys, 0x08);
        assert!(sr & (1 << 7) == 0, "BSY cleared at byte time, no DR read: SR=0x{:x}", sr);
    }

    /// Tap broadcast: a CS-less tap sharing a bus with a CS'd regfile
    /// peer starved silently — `sel_state` always picked the peer
    /// (the MISO source), so the tap (last in the device list) never
    /// received a byte (proven live: iNav MATEKF405 SPI1 traffic was
    /// invisible to a tap while the MPU6000 regfile was attached).
    /// Taps now observe every master byte by broadcast (when their
    /// own CS — if any — is asserted); MISO stays the peer's, and a
    /// tap-only selection must not double-deliver.
    #[test]
    fn tap_observes_bytes_while_cs_peer_selected() {
        use crate::ext_devices::spi_regfile::{SpiRegFile, SpiRegFileConfig, FRAMING_MFRC};
        use crate::ext_devices::spi_tap::{SpiTap, SpiTapConfig};
        let mut init = vec![0u8; 128];
        init[0x75] = 0x68;
        let dev = SpiRegFile::new(SpiRegFileConfig {
            peripheral: "SPI1".into(), cs: Some("PC2".into()), size: 128,
            init, status: 0x00, framing: FRAMING_MFRC, ro_mask: vec![],
        });
        let tap = SpiTap::with_idx(SpiTapConfig {
            peripheral: "SPI1".into(), cs: None, dc: None,
        }, 0);
        let mut ext = crate::ext_devices::ExtDevices::default();
        ext.spi_regfiles.push(::std::rc::Rc::new(::std::cell::RefCell::new(dev)));
        ext.spi_taps.push(::std::rc::Rc::new(::std::cell::RefCell::new(tap)));
        let sys = crate::system::test_system_with(&ext);
        let mut boxed = Spi::new("SPI1", &ext).expect("SPI1");
        let spi = boxed.as_any_mut().downcast_mut::<Spi>().unwrap();
        let wr = |s: &mut Spi, v: u32| s.write(&sys, 0x0C, v);
        let rd = |s: &mut Spi| s.read(&sys, 0x0C) & 0xFF;
        // GPIOC: PC2 output (MODER field 01 at bits 5:4), idle HIGH.
        w(&sys, 0x40020800, 1 << 4);
        w(&sys, 0x40020814, 1 << 2);
        spi.write(&sys, 0x00, (1 << 6) | (1 << 2)); // SPE | MSTR
        // Deselected peer: the CS-less tap itself is selected — the
        // byte must arrive exactly once (selection path, no broadcast
        // double-delivery).
        wr(spi, 0x11);
        assert_eq!(crate::system::spi_tap_take_events("SPI1"), vec![0x11]);
        // Asserted peer (BSRR reset PC2): regfile answers MISO and the
        // tap still observes both bytes (broadcast path — pre-fix the
        // tap queue stayed empty here).
        w(&sys, 0x40020818, 1 << (2 + 16));
        wr(spi, 0x22);
        assert_eq!(rd(spi), 0x00, "MISO from the peer (MFRC status), not the tap");
        wr(spi, 0x33);
        assert_eq!(crate::system::spi_tap_take_events("SPI1"), vec![0x22, 0x33]);
        // Deselected again: single delivery via selection.
        w(&sys, 0x40020818, 1 << 2);
        wr(spi, 0x44);
        assert_eq!(crate::system::spi_tap_take_events("SPI1"), vec![0x44]);
    }
}
