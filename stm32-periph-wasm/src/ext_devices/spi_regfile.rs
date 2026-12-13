use std::collections::VecDeque;
use crate::system::System;
use super::ExtDevice;

/// Wire framing discriminator (SpiRegFileConfig::framing).
pub const FRAMING_MFRC: u8 = 0; // MFRC522/CC1101: addr byte bit7=read
pub const FRAMING_NRF24: u8 = 1; // nRF24L01+: cmd byte, STATUS-first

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
}

impl SpiRegFile {
    pub fn new(config: SpiRegFileConfig) -> Self {
        let size = config.size.clamp(1, 128);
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

    pub fn is_nrf24(&self) -> bool {
        self.config.framing == FRAMING_NRF24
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
}
