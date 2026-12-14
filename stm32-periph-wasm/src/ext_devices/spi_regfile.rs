use std::collections::VecDeque;
use crate::system::System;
use super::ExtDevice;

/// Wire framing discriminator (SpiRegFileConfig::framing).
pub const FRAMING_MFRC: u8 = 0; // MFRC522/CC1101: addr byte bit7=read
pub const FRAMING_NRF24: u8 = 1; // nRF24L01+: cmd byte, STATUS-first
pub const FRAMING_RAMTRON: u8 = 2; // FM25V FRAM: cmd byte + 24-bit addr, RDID 0x9F
pub const FRAMING_BMI270: u8 = 3; // Bosch BMI270: addr bit7=read + 1 dummy turnaround byte before read data

/// FM25V10-profile RDID response (9 bytes after cmd 0x9F). Bytes [7..8]
/// are the match key ArduPilot's AP_RAMTRON checks for its 128KB /
/// 3-address-byte table entry (id 0x24,0x00); bytes [0..1] (0x00,0x04)
/// and [2..6] zeros match none of its earlier type-1/type-2 entries.
pub const RAMTRON_RDID: [u8; 9] = [0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x24, 0x00];

pub struct SpiRegFileConfig {
    pub peripheral: String,
    pub cs: Option<String>,
    /// Register count (<=128 for the 7-bit MFRC address field; NRF24
    /// masks register addresses to 5 bits).
    pub size: usize,
    /// Initial register contents (truncated/padded with 0x00 to size).
    pub init: Vec<u8>,
    /// MFRC framing: byte returned on MISO during the address-byte
    /// transfer. NRF24 framing: static STATUS bits TX_DS (bit5) /
    /// MAX_RT (bit4) seeded into every STATUS byte (RX_DR/RX_P_PIPE/
    /// TX_FULL are computed live from the payload FIFOs).
    pub status: u8,
    /// FRAMING_MFRC (default) or FRAMING_NRF24.
    pub framing: u8,
    /// Per-register read-only mask (1 = writes ignored, reads still
    /// return the seeded value). Empty/short = all writable. Parts
    /// with read-only status/ID registers overload writable config
    /// bits the guest writes then polls (e.g. MAX7456 VM0: guest
    /// writes 0x02, then polls the VP status bit the write would
    /// otherwise clobber).
    pub ro_mask: Vec<u8>,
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
    ro_mask: Vec<u8>,
    reply: VecDeque<u8>,
    addr_phase: bool,
    is_read: bool,
    ptr: usize,
    cs_state: bool,
    // ── NRF24 mode state ──────────────────────────────────────────────
    /// Active command byte (second+ transfers of a CS assertion).
    nrf_cmd: u8,
    /// RX payload FIFO: (pipe, bytes) entries, front = next to pop.
    rx_fifo: VecDeque<(u8, Vec<u8>)>,
    /// TX payload staging (W_TX_PAYLOAD bytes collect here per CS
    /// assertion and commit on CS deassert, like the real FIFO push).
    tx_fifo: VecDeque<Vec<u8>>,
    tx_stage: Vec<u8>,
    /// Remaining bytes of the front RX payload being clocked out
    /// (R_RX_PAYLOAD pops the whole entry on commit at CS deassert —
    /// silicon pops on CS rise after the read; we pop here at entry
    /// end when the width was fully clocked OR on deassert, whichever
    /// the guest does; simplest exact rule: pop at CS deassert).
    rx_pop_pending: bool,
    // ── RAMTRON (FM25V) mode state ────────────────────────────────────
    /// Active command byte (0x9F/0x03/0x02/0x06/0x05/0x01).
    ram_cmd: u8,
    /// 0 = cmd phase, 1 = address phase, 2 = data phase, 3 = swallow.
    ram_phase: u8,
    /// Address accumulator (24-bit, big-endian on the wire).
    ram_addr: u32,
    /// Address bytes still expected in phase 1.
    ram_addr_left: u8,
    /// RDID/RDSR index within the data phase.
    ram_ptr: usize,
    /// Status register (RDSR/WRSR); FRAM has no write-protect by default.
    ram_status: u8,
    /// Address bytes per READ/WRITE command (FM25V10 = 3, FM25V02 = 2).
    /// Default 3 (the FM25V10 profile `RAMTRON_RDID` was built for);
    /// `set_ramtron_profile` selects another part (PX4 FMUv6x FM25V02A).
    ram_addr_len: u8,
    /// RDID data-phase bytes (9 after cmd 0x9F); see `RAMTRON_RDID`.
    ram_rdid: [u8; 9],
    // ── BMI270 mode state ───────────────────────────────────────────────
    /// One dummy turnaround byte still owed on the current read: the
    /// byte after the addr|0x80 byte returns `status` (silicon content
    /// undefined, BF discards it) before register data starts.
    bmi_dummy: bool,
}

impl SpiRegFile {
    pub fn new(config: SpiRegFileConfig) -> Self {
        // RAMTRON memory is a flat byte array (up to 1 MiB for the big
        // FM25V parts); the register framings stay capped at 128.
        let max_size = if config.framing == FRAMING_RAMTRON { 1 << 20 } else { 128 };
        let size = config.size.clamp(1, max_size);
        let mut regs = vec![0u8; size];
        let n = config.init.len().min(size);
        regs[..n].copy_from_slice(&config.init[..n]);
        let ro_mask = config.ro_mask.clone();
        SpiRegFile {
            config,
            name: String::new(),
            regs,
            ro_mask,
            reply: VecDeque::new(),
            addr_phase: true,
            is_read: false,
            ptr: 0,
            cs_state: true,
            nrf_cmd: 0,
            rx_fifo: VecDeque::new(),
            tx_fifo: VecDeque::new(),
            tx_stage: Vec::new(),
            rx_pop_pending: false,
            ram_cmd: 0,
            ram_phase: 0,
            ram_addr: 0,
            ram_addr_left: 0,
            ram_ptr: 0,
            ram_status: 0,
            ram_addr_len: 3,
            ram_rdid: RAMTRON_RDID,
            bmi_dummy: false,
        }
    }

    /// Current register contents (harness scope probe).
    pub fn regs(&self) -> &[u8] {
        &self.regs
    }

    /// nRF24L01+ command handling. First byte of a CS assertion is the
    /// command; its transfer returns STATUS. Data phase by command:
    /// R_REGISTER streams regs (flat byte file — multi-byte registers
    /// like TX_ADDR read across into following bytes), W_REGISTER
    /// stores, R_RX_PL_WID returns the front payload width once,
    /// R_RX_PAYLOAD streams the front payload (popped at CS deassert),
    /// W_TX_PAYLOAD(_NOACK) stages bytes (committed at CS deassert),
    /// FLUSH_TX/RX clear the FIFOs, everything else returns 0x00.
    fn nrf_write(&mut self, v: u8) {
        if self.addr_phase {
            self.nrf_cmd = v;
            self.addr_phase = false;
            self.reply.push_back(self.nrf_status());
            match v {
                0x00..=0x1F => { self.is_read = true; self.ptr = (v as usize) % self.regs.len(); }
                0x20..=0x3F => { self.is_read = false; self.ptr = ((v & 0x1F) as usize) % self.regs.len(); }
                0x60 | 0x61 => { self.is_read = true; self.ptr = 0; if v == 0x61 { self.rx_pop_pending = true; } }
                0xA0 | 0xB0 => { self.is_read = false; self.tx_stage.clear(); }
                0xE1 => { self.tx_fifo.clear(); self.tx_stage.clear(); self.is_read = false; }
                0xE2 => { self.rx_fifo.clear(); self.rx_pop_pending = false; self.is_read = false; }
                _ => { self.is_read = false; }
            }
            return;
        }
        if self.is_read {
            let b = match self.nrf_cmd {
                0x00..=0x1F => {
                    let b = self.regs[self.ptr % self.regs.len()];
                    self.ptr = self.ptr.wrapping_add(1);
                    b
                }
                0x60 => {
                    let w = if self.ptr == 0 {
                        self.rx_fifo.front().map(|(_, d)| d.len() as u8).unwrap_or(0)
                    } else { 0 };
                    self.ptr = self.ptr.wrapping_add(1);
                    w
                }
                0x61 => {
                    let b = self.rx_fifo.front()
                        .and_then(|(_, d)| d.get(self.ptr).copied())
                        .unwrap_or(0x00);
                    self.ptr = self.ptr.wrapping_add(1);
                    b
                }
                _ => 0x00,
            };
            self.reply.push_back(b);
        } else {
            match self.nrf_cmd {
                0x20..=0x3F => {
                    let idx = self.ptr % self.regs.len();
                    self.regs[idx] = v;
                    self.ptr = self.ptr.wrapping_add(1);
                }
                // Silicon payload width is 32 bytes; guest clocking more
                // in one CS assertion stages nothing beyond that (and
                // bounds guest-driven staging growth).
                0xA0 | 0xB0 => { if self.tx_stage.len() < 32 { self.tx_stage.push(v); } }
                _ => {}
            }
            self.reply.push_back(0x00);
        }
    }

    /// RAMTRON FM25V framing: first byte of a CS assertion is the
    /// command; READ (0x03) / WRITE (0x02) take an `addr_len`-byte
    /// big-endian address (profile-dependent, default 3) then stream
    /// the flat memory image (auto-increment, wrapping at the image
    /// size); RDID (0x9F) streams the active profile's ID bytes;
    /// WREN (0x06) is a no-op (FRAM needs no write enable latch);
    /// RDSR (0x05) / WRSR (0x01) round-trip the status byte. MISO
    /// during cmd/address phases is 0xFF (guest discards it).
    fn ramtron_write(&mut self, v: u8) {
        match self.ram_phase {
            0 => {
                self.ram_cmd = v;
                self.ram_ptr = 0;
                self.reply.push_back(0xFF);
                self.ram_phase = match v {
                    0x9F | 0x05 => 2, // RDID / RDSR: data right away
                    0x03 | 0x02 => { self.ram_addr = 0; self.ram_addr_left = self.ram_addr_len; 1 }
                    0x01 => 2,        // WRSR: one data byte
                    _ => 3,           // WREN and anything else: swallow
                };
            }
            1 => {
                self.ram_addr = (self.ram_addr << 8) | v as u32;
                self.reply.push_back(0xFF);
                self.ram_addr_left -= 1;
                if self.ram_addr_left == 0 { self.ram_phase = 2; }
            }
            2 => {
                let len = self.regs.len() as u32;
                match self.ram_cmd {
                    0x9F => {
                        let b = self.ram_rdid.get(self.ram_ptr).copied().unwrap_or(0xFF);
                        self.reply.push_back(b);
                        self.ram_ptr += 1;
                    }
                    0x03 => {
                        self.reply.push_back(self.regs[(self.ram_addr % len) as usize]);
                        self.ram_addr = self.ram_addr.wrapping_add(1);
                    }
                    0x02 => {
                        let idx = (self.ram_addr % len) as usize;
                        if self.ro_mask.get(idx).copied().unwrap_or(0) == 0 {
                            self.regs[idx] = v;
                        }
                        self.reply.push_back(0xFF);
                        self.ram_addr = self.ram_addr.wrapping_add(1);
                    }
                    0x05 => {
                        let b = if self.ram_ptr == 0 { self.ram_status } else { 0xFF };
                        self.reply.push_back(b);
                        self.ram_ptr += 1;
                    }
                    0x01 => {
                        self.ram_status = v;
                        self.reply.push_back(0xFF);
                        self.ram_phase = 3;
                    }
                    _ => self.reply.push_back(0xFF),
                }
            }
            _ => self.reply.push_back(0xFF),
        }
    }

    pub fn is_nrf24(&self) -> bool {
        self.config.framing == FRAMING_NRF24
    }

    pub fn is_ramtron(&self) -> bool {
        self.config.framing == FRAMING_RAMTRON
    }

    /// Select the FM25V part profile: address length (2 for <=64KB parts
    /// like the FM25V02A on PX4 FMUv6x, 3 for FM25V10-class) and the 9
    /// RDID data bytes (bytes [7..8] are the capacity/part match key
    /// NuttX ramtron_readid checks: FM25V02A = 0x22/0x08). Short ID
    /// slices pad with 0xFF; only 2/3 address lengths are honored.
    pub fn set_ramtron_profile(&mut self, addr_len: u8, rdid: &[u8]) {
        self.ram_addr_len = if addr_len == 2 { 2 } else { 3 };
        self.ram_rdid = [0xFF; 9];
        for (i, b) in rdid.iter().take(9).enumerate() {
            self.ram_rdid[i] = *b;
        }
    }

    pub fn is_bmi270(&self) -> bool {
        self.config.framing == FRAMING_BMI270
    }

    /// Queue an RX payload on `pipe` (0-5): the next R_RX_PAYLOAD pops
    /// it (host = the air interface). STATUS RX_DR/RX_P_PIPE derive
    /// from the queue front.
    pub fn push_rx_payload(&mut self, pipe: u8, data: &[u8]) {
        // Silicon RX FIFO depth is 3 payloads: pushes beyond that are
        // dropped (drop-newest), which also bounds host-driven retention
        // when the guest never pops.
        if self.rx_fifo.len() < 3 {
            self.rx_fifo.push_back((pipe & 0x07, data.to_vec()));
        }
    }

    /// Queued TX payloads (W_TX_PAYLOAD commits), oldest first.
    pub fn tx_payloads(&self) -> Vec<&Vec<u8>> {
        self.tx_fifo.iter().collect()
    }

    /// Live NRF24 STATUS byte: config-seeded TX_DS/MAX_RT bits, RX_DR +
    /// RX_P_PIPE from the RX FIFO front (0b111 = empty), TX_FULL when
    /// the TX FIFO holds the silicon depth of 3 payloads.
    fn nrf_status(&self) -> u8 {
        let mut s = self.config.status & 0x30; // TX_DS|MAX_RT seeds
        if let Some((pipe, _)) = self.rx_fifo.front() {
            s |= 0x40; // RX_DR
            s |= (pipe & 0x07) << 1;
        } else {
            s |= 0x0E; // RX_P_PIPE = 111 (FIFO empty)
        }
        if self.tx_fifo.len() >= 3 {
            s |= 0x01; // TX_FULL
        }
        s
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
        if self.is_nrf24() {
            self.nrf_write(v);
            return;
        }
        if self.is_ramtron() {
            self.ramtron_write(v);
            return;
        }
        if self.addr_phase {
            self.is_read = v & 0x80 != 0;
            self.ptr = (v & 0x7F) as usize % self.regs.len();
            self.addr_phase = false;
            // BMI270 reads insert one dummy turnaround byte between
            // the address byte and the data phase (BF bmi270RegisterRead
            // discards data[0]); writes stream data immediately.
            self.bmi_dummy = self.is_bmi270() && self.is_read;
            self.reply.push_back(self.config.status);
        } else if self.is_read && self.bmi_dummy {
            self.bmi_dummy = false;
            self.reply.push_back(self.config.status);
        } else if self.is_read {
            let b = self.regs[self.ptr % self.regs.len()];
            self.ptr = self.ptr.wrapping_add(1);
            self.reply.push_back(b);
        } else {
            let idx = self.ptr % self.regs.len();
            if self.ro_mask.get(idx).copied().unwrap_or(0) == 0 {
                self.regs[idx] = v;
            }
            self.ptr = self.ptr.wrapping_add(1);
            self.reply.push_back(0x00);
        }
    }

    fn cs_changed(&mut self, _sys: &System, asserted: bool) {
        self.cs_state = asserted;
        if !asserted {
            if self.is_nrf24() {
                // Commit staged TX payload; pop a read RX payload.
                if (self.nrf_cmd == 0xA0 || self.nrf_cmd == 0xB0) && !self.tx_stage.is_empty() {
                    let p = std::mem::take(&mut self.tx_stage);
                    // Silicon TX FIFO depth is 3 (see TX_FULL in
                    // nrf_status): commits beyond that drop, bounding
                    // guest-driven FIFO growth when FLUSH_TX never comes.
                    if self.tx_fifo.len() < 3 {
                        self.tx_fifo.push_back(p);
                    }
                }
                if self.rx_pop_pending {
                    self.rx_fifo.pop_front();
                    self.rx_pop_pending = false;
                }
                self.tx_stage.clear();
                self.nrf_cmd = 0;
            }
            if self.is_ramtron() {
                // Transfer over: next CS assertion starts at the cmd byte.
                self.ram_cmd = 0;
                self.ram_phase = 0;
                self.ram_addr = 0;
                self.ram_addr_left = 0;
                self.ram_ptr = 0;
            }
            // Transfer over: next CS assertion starts at the address byte.
            self.addr_phase = true;
            self.bmi_dummy = false;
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
            init: cfg_init, status: 0x00, framing: FRAMING_MFRC, ro_mask: vec![],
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

    fn nrf_dev(init: Vec<u8>) -> SpiRegFile {
        SpiRegFile::new(SpiRegFileConfig {
            peripheral: "SPI1".into(), cs: Some("PA4".into()), size: 32,
            init, status: 0x00, framing: FRAMING_NRF24, ro_mask: vec![],
        })
    }

    #[test]
    fn nrf24_status_first_and_register_rw() {
        let mut dev = nrf_dev(vec![0x0E, 0x3F, 0x03, 0x03, 0x02, 0x0F, 0x07, 0x0E]);
        let sys = test_dummy_system();
        // NOP: STATUS only — RX FIFO empty -> RX_P_PIPE=111, no flags.
        assert_eq!(xfer(&mut dev, &sys, &[0xFF]), vec![0x0E]);
        // W_REGISTER CONFIG(0x00)=0x0A, RF_CH(0x05)=0x4C: status first.
        assert_eq!(xfer(&mut dev, &sys, &[0x20, 0x0A]), vec![0x0E, 0x00]);
        assert_eq!(xfer(&mut dev, &sys, &[0x25, 0x4C]), vec![0x0E, 0x00]);
        // R_REGISTER CONFIG/RF_CH read back.
        assert_eq!(xfer(&mut dev, &sys, &[0x00, 0x00]), vec![0x0E, 0x0A]);
        assert_eq!(xfer(&mut dev, &sys, &[0x05, 0x00]), vec![0x0E, 0x4C]);
        assert_eq!(dev.regs()[0x00], 0x0A);
        assert_eq!(dev.regs()[0x05], 0x4C);
    }

    #[test]
    fn nrf24_payload_width_pop_and_flush() {
        let mut dev = nrf_dev(vec![0; 32]);
        let sys = test_dummy_system();
        dev.push_rx_payload(2, b"HELLO");
        dev.push_rx_payload(0, b"BYE");
        // STATUS: RX_DR=1, RX_P_PIPE=2 -> 0x40|0x04 = 0x44.
        assert_eq!(xfer(&mut dev, &sys, &[0xFF]), vec![0x44]);
        // R_RX_PL_WID -> 5.
        assert_eq!(xfer(&mut dev, &sys, &[0x60, 0x00]), vec![0x44, 0x05]);
        // R_RX_PAYLOAD pops "HELLO" (pop commits at CS deassert).
        let r = xfer(&mut dev, &sys, &[0x61, 0, 0, 0, 0, 0]);
        assert_eq!(r, vec![0x44, b'H', b'E', b'L', b'L', b'O']);
        // Next front is pipe 0 "BYE": STATUS 0x40|0x00.
        assert_eq!(xfer(&mut dev, &sys, &[0xFF]), vec![0x40]);
        // FLUSH_RX: its own cmd-byte transfer returns the PRE-flush
        // STATUS (0x40, silicon samples STATUS at the command byte);
        // the NEXT status shows the emptied FIFO (0x0E).
        assert_eq!(xfer(&mut dev, &sys, &[0xE2]), vec![0x40]);
        assert_eq!(xfer(&mut dev, &sys, &[0xFF]), vec![0x0E]);
        assert_eq!(xfer(&mut dev, &sys, &[0x60, 0x00]), vec![0x0E, 0x00]);
    }

    #[test]
    fn nrf24_tx_payload_stage_flush_tx() {
        let mut dev = nrf_dev(vec![0; 32]);
        let sys = test_dummy_system();
        // W_TX_PAYLOAD "PING" commits at CS deassert.
        let _ = xfer(&mut dev, &sys, &[0xA0, b'P', b'I', b'N', b'G']);
        assert_eq!(dev.tx_payloads().len(), 1);
        assert_eq!(dev.tx_payloads()[0].as_slice(), b"PING");
        // FLUSH_TX clears the staging FIFO.
        assert_eq!(xfer(&mut dev, &sys, &[0xE1]), vec![0x0E]);
        assert_eq!(dev.tx_payloads().len(), 0);
    }

    #[test]
    fn regfile_status_byte_and_wrap() {
        let mut dev = SpiRegFile::new(SpiRegFileConfig {
            peripheral: "SPI1".into(), cs: None, size: 4,
            init: vec![0xA0, 0xA1, 0xA2, 0xA3], status: 0x7E, framing: FRAMING_MFRC, ro_mask: vec![],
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

    #[test]
    fn regfile_ro_mask_ignores_writes() {
        // MAX7456-shaped case: VM0 (0x00) is read-only in the peer
        // image (guest writes 0x02, VP status bit must survive);
        // VZERO (0x04) stays writable.
        let mut init = vec![0u8; 128];
        init[0x00] = 0x12; init[0x04] = 0x00;
        let mut ro = vec![0u8; 128];
        ro[0x00] = 1; ro[0x0A] = 1;
        let mut dev = SpiRegFile::new(SpiRegFileConfig {
            peripheral: "SPI2".into(), cs: Some("PB10".into()), size: 128,
            init, status: 0x00, framing: FRAMING_MFRC, ro_mask: ro,
        });
        let sys = test_dummy_system();
        // Write VM0=0x02 (ignored), VZERO=0x04 (stored).
        let _ = xfer(&mut dev, &sys, &[0x00, 0x02]);
        let _ = xfer(&mut dev, &sys, &[0x04, 0x04]);
        assert_eq!(dev.regs()[0x00], 0x12, "RO VM0 write ignored");
        assert_eq!(dev.regs()[0x04], 0x04, "writable VZERO stored");
        // Burst write across the RO byte still advances the pointer.
        let _ = xfer(&mut dev, &sys, &[0x00, 0xFF, 0xEE, 0xDD, 0xCC, 0xBB]);
        assert_eq!(dev.regs()[0x00], 0x12);
        assert_eq!(dev.regs()[0x01], 0xEE);
        assert_eq!(dev.regs()[0x04], 0xBB);
        // Readback of the RO register returns the seeded value.
        let r = xfer(&mut dev, &sys, &[0x80, 0x00]);
        assert_eq!(r, vec![0x00, 0x12]);
    }

    // Retention caps (round-6 audit): host RX pushes, guest TX staging,
    // and guest TX commits are all bounded at silicon FIFO depths so a
    // non-draining peer cannot grow the device without limit.
    #[test]
    fn fifo_caps_bound_retention() {
        let mut dev = nrf_dev(vec![0; 32]);
        let sys = test_dummy_system();
        // RX: pushes beyond depth 3 drop; front order preserved.
        for p in 0..5u8 { dev.push_rx_payload(p, &[p]); }
        assert_eq!(dev.rx_fifo.len(), 3, "rx fifo capped at silicon depth");
        assert_eq!(dev.rx_fifo[0].0, 0, "oldest payload kept");
        // TX stage: payload wider than 32B truncates at the silicon width.
        let mut bytes = vec![0xA0u8];
        bytes.extend(std::iter::repeat(0xAB).take(40));
        let _ = xfer(&mut dev, &sys, &bytes);
        assert_eq!(dev.tx_payloads().len(), 1);
        assert_eq!(dev.tx_payloads()[0].len(), 32, "tx payload capped at 32B");
        // TX FIFO: commits beyond depth 3 drop.
        for _ in 0..4 {
            let _ = xfer(&mut dev, &sys, &[0xA0, 0x01]);
        }
        assert_eq!(dev.tx_payloads().len(), 3, "tx fifo capped at silicon depth");
    }

    fn ramtron_dev(size: usize) -> SpiRegFile {
        SpiRegFile::new(SpiRegFileConfig {
            peripheral: "SPI2".into(), cs: Some("PD10".into()), size,
            init: vec![], status: 0x00, framing: FRAMING_RAMTRON, ro_mask: vec![],
        })
    }

    #[test]
    fn ramtron_rdid_matches_ardupilot_entry8() {
        // ArduPilot AP_RAMTRON::init reads 9 bytes after 0x9F and matches
        // buf[7..8] against its table; entry 8 (0x24,0x00, 128KB, 3
        // address bytes) must be the hit, so the full RDID stream and
        // the two match bytes are pinned exactly.
        let mut dev = ramtron_dev(131072);
        let sys = test_dummy_system();
        let r = xfer(&mut dev, &sys, &[0x9F, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(r[0], 0xFF, "cmd phase discarded");
        assert_eq!(&r[1..10], &RAMTRON_RDID[..], "RDID stream");
        assert_eq!((RAMTRON_RDID[7], RAMTRON_RDID[8]), (0x24, 0x00), "entry-8 match bytes");
        // Bytes before the match key must not trip earlier table entries:
        // type-1 keys are (27,03)/(05,09)/(24,03)/(25,03) at buf[2..3],
        // type-2 needs buf[0..1]==(62,8c).
        assert_ne!((RAMTRON_RDID[2], RAMTRON_RDID[3]), (0x27, 0x03));
        assert_ne!((RAMTRON_RDID[0], RAMTRON_RDID[1]), (0x62, 0x8C));
    }

    #[test]
    fn ramtron_write_then_read_24bit() {
        let mut dev = ramtron_dev(131072);
        let sys = test_dummy_system();
        // WREN (separate CS assertion, like AP_HAL write()).
        let _ = xfer(&mut dev, &sys, &[0x06]);
        // WRITE "AB" at 0x010000 (24-bit big-endian address).
        let _ = xfer(&mut dev, &sys, &[0x02, 0x01, 0x00, 0x00, b'A', b'B']);
        // READ back at 0x010000 and at 0 (untouched).
        let r = xfer(&mut dev, &sys, &[0x03, 0x01, 0x00, 0x00, 0, 0]);
        assert_eq!(&r[4..6], &[b'A', b'B']);
        let r = xfer(&mut dev, &sys, &[0x03, 0x00, 0x00, 0x00, 0]);
        assert_eq!(r[4], 0x00, "address 0 untouched");
        // Auto-increment across the boundary the guest chunks at (128B).
        let mut wr = vec![0x02, 0x00, 0x00, 0x7F];
        wr.extend(std::iter::repeat(0x5A).take(4));
        let _ = xfer(&mut dev, &sys, &wr);
        let r = xfer(&mut dev, &sys, &[0x03, 0x00, 0x00, 0x80, 0, 0, 0]);
        assert_eq!(&r[4..7], &[0x5A, 0x5A, 0x5A]);
    }

    #[test]
    fn ramtron_fm25v02a_profile_rdid_and_2byte_addr() {
        // PX4 FMUv6x FM25V02A (SPI5): NuttX ramtron_readid clocks 9
        // bytes after 0x9F and matches bytes [7..8] = (0x22, 0x08);
        // READ/WRITE carry 2-byte addresses. The FM25V10 default
        // (0x24/0x00, 3-byte) must not leak into this profile.
        let mut dev = ramtron_dev(32768);
        dev.set_ramtron_profile(2, &[0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0xC2, 0x22, 0x08]);
        let sys = test_dummy_system();
        let r = xfer(&mut dev, &sys, &[0x9F, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&r[1..10], &[0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0xC2, 0x22, 0x08], "FM25V02A RDID stream");
        let _ = xfer(&mut dev, &sys, &[0x06]); // WREN, own CS assertion
        let _ = xfer(&mut dev, &sys, &[0x02, 0x01, 0x02, b'X', b'Y']); // WRITE @0x0102
        let r = xfer(&mut dev, &sys, &[0x03, 0x01, 0x02, 0, 0]);
        assert_eq!(&r[3..5], &[b'X', b'Y'], "2-byte-addr readback");
        let r = xfer(&mut dev, &sys, &[0x03, 0x00, 0x02, 0]);
        assert_eq!(r[3], 0x00, "0x0002 untouched under 2-byte addressing");
        assert_eq!(dev.regs()[0x0102], b'X');
    }

    #[test]
    fn bmi270_dummy_turnaround_byte_before_read_data() {
        // Bosch BMI270 SPI reads (BF accgyro_spi_bmi270.c): byte0 =
        // addr|0x80, byte1 = dummy turnaround (guest reads it into
        // data[0] and discards; silicon content is undefined, BF
        // expects 0), data starts at byte2. Writes have NO dummy:
        // addr byte then data immediately. Pin the exact wire reply
        // sequence so the MFRC-shaped first-data-byte return (the old
        // behavior, which made every read land one byte early and
        // CHIP_ID never match) cannot regress.
        let mut init = vec![0u8; 128];
        init[0x00] = 0x24; // CHIP_ID
        init[0x01] = 0xAB;
        let mut dev = SpiRegFile::new(SpiRegFileConfig {
            peripheral: "SPI1".into(), cs: Some("PA4".into()), size: 128,
            init, status: 0x00, framing: FRAMING_BMI270, ro_mask: vec![],
        });
        let sys = test_dummy_system();
        // Single CHIP_ID read: addr, dummy clock, data.
        assert_eq!(xfer(&mut dev, &sys, &[0x80, 0x00, 0x00]), vec![0x00, 0x00, 0x24]);
        // Burst read auto-increments after the dummy.
        assert_eq!(xfer(&mut dev, &sys, &[0x80, 0x00, 0x00, 0x00]), vec![0x00, 0x00, 0x24, 0xAB]);
        // Write has no turnaround byte: addr, value lands at once.
        assert_eq!(xfer(&mut dev, &sys, &[0x10, 0x5A]), vec![0x00, 0x00]);
        assert_eq!(dev.regs()[0x10], 0x5A, "write data stored without dummy shift");
        // Read back through the dummy.
        assert_eq!(xfer(&mut dev, &sys, &[0x90, 0x00, 0x00]), vec![0x00, 0x00, 0x5A]);
        // CS deassert re-arms: a second single read still skips one dummy.
        assert_eq!(xfer(&mut dev, &sys, &[0x81, 0x00, 0x00]), vec![0x00, 0x00, 0xAB]);
    }

    #[test]
    fn ramtron_status_roundtrip() {
        let mut dev = ramtron_dev(1024);
        let sys = test_dummy_system();
        assert_eq!(xfer(&mut dev, &sys, &[0x05, 0x00]), vec![0xFF, 0x00]);
        let _ = xfer(&mut dev, &sys, &[0x01, 0x0C]);
        assert_eq!(xfer(&mut dev, &sys, &[0x05, 0x00]), vec![0xFF, 0x0C]);
    }
}
