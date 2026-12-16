use std::collections::VecDeque;
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use crate::system::System;
use super::ExtDevice;

/// Wire framing discriminator (SpiRegFileConfig::framing).
pub const FRAMING_MFRC: u8 = 0; // MFRC522/CC1101: addr byte bit7=read
pub const FRAMING_NRF24: u8 = 1; // nRF24L01+: cmd byte, STATUS-first
pub const FRAMING_RAMTRON: u8 = 2; // FM25V FRAM: cmd byte + 24-bit addr, RDID 0x9F
pub const FRAMING_BMI270: u8 = 3; // Bosch BMI270: addr bit7=read + 1 dummy turnaround byte before read data
pub const FRAMING_LSM6DSM: u8 = 4; // ST LSM6DSM: addr bit7=read, bit6=MS auto-increment, bits5:0 addr; CTRL3 SW_RESET self-clears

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
    /// Each entry records whether its command asked for an ACK
    /// match (0xA0 W_TX_PAYLOAD) or not (0xB0 W_TX_PAYLOAD_NOACK) — the
    /// air attempt at commit time needs it long after the CS frame.
    tx_fifo: VecDeque<(Vec<u8>, bool)>,
    tx_stage: Vec<u8>,
    /// Live TX_DS (0x20) / MAX_RT (0x10) STATUS IRQ bits: set by the
    /// air attempt, cleared write-1-to-clear via W_REGISTER STATUS.
    /// Seeded once from `config.status & 0x30` at construction (the
    /// old static seed) so W1C works for seeded bits too.
    tx_irq: u8,
    /// Linked NRF24 air peers (Weak — the registry in lib.rs owns the
    /// Rc's; native tests hold their own). Populated at registration
    /// by `add_spi_regfile*` (every NRF24 regfile on the system pairs
    /// with every other) or explicitly via `link_air_pair`.
    air_peers: Vec<Weak<RefCell<SpiRegFile>>>,
    /// NRF24 address storage, captured per-register on SPI writes.
    /// Silicon RX_ADDR_P0/P1 (5B each), RX_ADDR_P2..P5 (1B LSBs) and
    /// TX_ADDR (5B) are distinct registers whose starting addresses
    /// overlap in the flat `regs` byte file (P1 bytes sit on P0's
    /// tail, TX_ADDR bytes sit on RX_PW_P0..) — the flat file alone
    /// cannot hold e.g. P0 and P1 programmed to different
    /// addresses at once. These arrays are the air-match truth;
    /// `regs` remains the readback surface for everything else and
    /// the seed source at construction.
    nrf_rx_addr_p0: [u8; 5],
    nrf_rx_addr_p1: [u8; 5],
    nrf_rx_lsb: [u8; 4], // pipes 2..5
    nrf_tx_addr: [u8; 5],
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
    // ── LSM6DSM mode state ─────────────────────────────────────────────
    /// Bit6 (MS) of the active address byte: auto-increment enable.
    /// Unlike MFRC framing the pointer advances only when MS=1.
    lsm_ms: bool,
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
        let tx_irq_seed = config.status & 0x30;
        let seed5 = |base: usize| -> [u8; 5] {
            std::array::from_fn(|i| regs.get(base + i).copied().unwrap_or(0))
        };
        let (p0_seed, p1_seed, tx_seed, lsb_seed) = (
            seed5(0x0A), seed5(0x0B), seed5(0x10),
            std::array::from_fn(|i| regs.get(0x0C + i).copied().unwrap_or(0)),
        );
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
            tx_irq: tx_irq_seed,
            nrf_rx_addr_p0: p0_seed,
            nrf_rx_addr_p1: p1_seed,
            nrf_rx_lsb: lsb_seed,
            nrf_tx_addr: tx_seed,
            air_peers: Vec::new(),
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
            lsm_ms: false,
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
                    let idx = self.ptr % self.regs.len();
                    // STATUS (0x07) and FIFO_STATUS (0x17) compose
                    // live on register reads too, not just on the
                    // command-byte STATUS (drivers read both ways).
                    let b = if idx == 0x07 {
                        self.nrf_status()
                    } else if idx == 0x17 {
                        self.nrf_fifo_status()
                    } else if self.nrf_cmd == 0x0A && (0x0A..0x0F).contains(&idx) {
                        self.nrf_rx_addr_p0[idx - 0x0A]
                    } else if self.nrf_cmd == 0x0B && (0x0B..0x10).contains(&idx) {
                        self.nrf_rx_addr_p1[idx - 0x0B]
                    } else if (0x0C..=0x0F).contains(&self.nrf_cmd) && idx == self.nrf_cmd as usize {
                        self.nrf_rx_lsb[idx - 0x0C]
                    } else if self.nrf_cmd == 0x10 && (0x10..0x15).contains(&idx) {
                        self.nrf_tx_addr[idx - 0x10]
                    } else {
                        self.regs[idx]
                    };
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
                    if idx == 0x07 {
                        // STATUS: TX_DS/MAX_RT are write-1-to-clear;
                        // RX_DR/RX_P_PIPE/TX_FULL are read-only here
                        // (RX_DR derives from the RX FIFO). The flat
                        // regs[0x07] seed never shows (reads compose).
                        self.tx_irq &= !(v & 0x30);
                    } else if idx == 0x17 {
                        // FIFO_STATUS is read-only on silicon.
                    } else if (0x2C..=0x2F).contains(&self.nrf_cmd)
                        && idx == (self.nrf_cmd & 0x1F) as usize
                    {
                        // RX_ADDR_P2..P5: 1-byte LSB register with
                        // silicon storage separate from the flat
                        // P0/P1 byte at this offset — do not store
                        // into the flat file (would corrupt the P1
                        // prefix byte the flat file still carries).
                        self.nrf_rx_lsb[idx - 0x0C] = v;
                    } else {
                        // Address-register capture (air-match truth):
                        // burst writes land byte-wise while the
                        // pointer walks the register's flat span.
                        match self.nrf_cmd {
                            0x2A if (0x0A..0x0F).contains(&idx) => {
                                self.nrf_rx_addr_p0[idx - 0x0A] = v;
                            }
                            0x2B if (0x0B..0x10).contains(&idx) => {
                                self.nrf_rx_addr_p1[idx - 0x0B] = v;
                            }
                            0x30 if (0x10..0x15).contains(&idx) => {
                                self.nrf_tx_addr[idx - 0x10] = v;
                            }
                            _ => {}
                        }
                        self.regs[idx] = v;
                    }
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

    pub fn is_lsm6dsm(&self) -> bool {
        self.config.framing == FRAMING_LSM6DSM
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
        self.tx_fifo.iter().map(|(p, _)| p).collect()
    }

    /// Register read with the NRF24 index wrap the wire path uses.
    fn reg(&self, idx: usize) -> u8 {
        self.regs[idx % self.regs.len()]
    }

    /// Live NRF24 STATUS byte: TX_DS/MAX_RT from the live IRQ latch
    /// (seeded from config.status, W1C-cleared), RX_DR + RX_P_PIPE
    /// from the RX FIFO front (0b111 = empty — RX_DR therefore
    /// clears when the FIFO drains, the pre-air proven behavior),
    /// TX_FULL when the TX FIFO holds the silicon depth of 3.
    fn nrf_status(&self) -> u8 {
        let mut s = self.tx_irq & 0x30; // TX_DS|MAX_RT live bits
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

    /// Live FIFO_STATUS byte (0x17): TX_FULL/TX_EMPTY/RX_FULL/RX_EMPTY
    /// from the FIFO depths (TX_REUSE bit6 is never set — no reuse
    /// command is modeled).
    fn nrf_fifo_status(&self) -> u8 {
        let mut s = 0u8;
        if self.tx_fifo.len() >= 3 { s |= 0x20; }
        if self.tx_fifo.is_empty() { s |= 0x10; }
        if self.rx_fifo.len() >= 3 { s |= 0x02; }
        if self.rx_fifo.is_empty() { s |= 0x01; }
        s
    }

    /// Link another NRF24 regfile as an air peer (deduped by Rc
    /// identity; dead peers are pruned at attempt time). Linking a
    /// device to itself is refused by `link_air_pair`'s callers —
    /// the registry only ever links distinct registrations.
    pub fn link_air_peer(&mut self, peer: &Rc<RefCell<SpiRegFile>>) {
        for w in &self.air_peers {
            if let Some(p) = w.upgrade() {
                if Rc::ptr_eq(&p, peer) { return; }
            }
        }
        self.air_peers.push(Rc::downgrade(peer));
    }

    /// Bidirectionally link two NRF24 regfiles as air peers.
    pub fn link_air_pair(a: &Rc<RefCell<SpiRegFile>>, b: &Rc<RefCell<SpiRegFile>>) {
        if Rc::ptr_eq(a, b) { return; }
        a.borrow_mut().link_air_peer(b);
        b.borrow_mut().link_air_peer(a);
    }

    /// Attempt over-air transmission of queued TX payloads, head
    /// first (see `nrf_air_attempt`); returns true if any payload
    /// left the TX FIFO. This is the host's CE-pulse hook: the
    /// device model has no CE pin, so CS-deassert commits attempt
    /// automatically and a runner that observes a guest CE pulse
    /// can re-attempt explicitly via `spi_regfile_air_flush`.
    pub fn nrf_air_flush(&mut self) -> bool {
        let mut any = false;
        while self.nrf_air_attempt() { any = true; }
        any
    }

    /// One air attempt on the TX FIFO head. Returns true when the
    /// head payload left the FIFO (delivered, or fire-and-forget
    /// into the void). A lone node (no live peer) never attempts:
    /// payloads stage exactly as before the air link existed, so
    /// the §62 single-node surface (TX_FULL at depth 3, no TX_DS)
    /// is unchanged.
    /// Air-match rule (Enhanced ShockBurst): the peer receives iff
    /// all of the following hold —
    /// - roles: we are PTX (CONFIG PRIM_RX=0; a PRX node never
    ///   attempts, so it never sets TX_DS/MAX_RT) and the peer is
    ///   PRX (PRIM_RX=1; a PTX peer yields no RX_DR);
    /// - its RF_CH equals ours;
    /// - CRC mode matches: EN_CRC off = mode 0, EN_CRC on with
    ///   CRCO=0 = 1-byte (mode 1), CRCO=1 = 2-byte (mode 2) — wire
    ///   CRC bytes are not computed, mismatched modes drop;
    /// - data rate matches: RF_SETUP DR_LOW(bit5)/DR_HIGH(bit3)
    ///   pair (00 = 1 Mbps, 10 = 250 kbps, 01 = 2 Mbps);
    /// - an enabled pipe (EN_RXADDR bit) matches TX_ADDR at our
    ///   SETUP_AW width: pipe 0 vs RX_ADDR_P0, pipe 1 vs
    ///   RX_ADDR_P1 (full compare), pipes 2-5 vs their 1-byte
    ///   RX_ADDR_Pn LSB on the RX_ADDR_P1 prefix (bytes 1..);
    /// - RX_PW_Pn (when non-zero) equals the payload length
    ///   (RX_PW=0 keeps the pre-existing variable-length model —
    ///   silicon static widths are programmed non-zero by every
    ///   real driver, and the seeded test profiles carry 0).
    /// CONFIG PWR_UP is deliberately not gated (compat: the FE
    /// §62 seed 0x08 leaves it clear; real drivers set it).
    /// ACK generation follows our EN_AA pipe0 bit (pre-existing
    /// semantics) or the EN_AA bit of the delivering pipe.
    fn nrf_air_attempt(&mut self) -> bool {
        let Some((payload, ack_cmd)) = self.tx_fifo.front().cloned() else {
            return false;
        };
        // Prune dead peers; a lone node never attempts (legacy).
        self.air_peers.retain(|w| w.strong_count() > 0);
        if self.air_peers.is_empty() {
            return false;
        }
        let peers: Vec<Rc<RefCell<SpiRegFile>>> = self.air_peers.iter()
            .filter_map(|w| w.upgrade())
            .collect();
        if peers.is_empty() {
            return false;
        }
        // Role gate (TX side): a PRX-configured node does not
        // transmit — payload stays staged, no TX_DS/MAX_RT.
        if self.reg(0x00) & 0x01 != 0 {
            return false;
        }
        let crc_mode = |cfg: u8| -> u8 {
            if cfg & 0x08 == 0 { 0 } else if cfg & 0x04 != 0 { 2 } else { 1 }
        };
        let rate_code = |rf_setup: u8| -> u8 {
            (((rf_setup >> 5) & 1) << 1) | ((rf_setup >> 3) & 1)
        };
        let en_aa = self.reg(0x01);
        let aw = match self.reg(0x03) & 0x03 { 1 => 3, 2 => 4, _ => 5 }; // SETUP_AW
        let tx_addr = self.nrf_tx_addr;
        let ch = self.reg(0x05) & 0x7F; // RF_CH
        let tx_crc = crc_mode(self.reg(0x00));
        let tx_rate = rate_code(self.reg(0x06)); // RF_SETUP
        let mut delivered = false;
        let mut delivered_pipe = 0u8;
        for peer in &peers {
            let mut p = peer.borrow_mut();
            if p.reg(0x05) & 0x7F != ch {
                continue;
            }
            // Role gate (RX side): PTX peer yields no RX_DR.
            if p.reg(0x00) & 0x01 == 0 {
                continue;
            }
            if crc_mode(p.reg(0x00)) != tx_crc {
                continue;
            }
            if rate_code(p.reg(0x06)) != tx_rate {
                continue;
            }
            // RX FIFO full (depth 3): packet dropped, no ACK sent.
            if p.rx_fifo.len() >= 3 {
                continue;
            }
            let en_rxaddr = p.reg(0x02);
            let mut matched_pipe: Option<u8> = None;
            for pipe in 0..6u8 {
                if (en_rxaddr >> pipe) & 1 == 0 {
                    continue;
                }
                let addr_match = match pipe {
                    0 => (0..aw).all(|i| p.nrf_rx_addr_p0[i] == tx_addr[i]),
                    1 => (0..aw).all(|i| p.nrf_rx_addr_p1[i] == tx_addr[i]),
                    _ => {
                        // Pipes 2-5: own LSB byte + P1 prefix bytes 1..
                        p.nrf_rx_lsb[(pipe - 2) as usize] == tx_addr[0]
                            && (1..aw).all(|i| p.nrf_rx_addr_p1[i] == tx_addr[i])
                    }
                };
                if !addr_match {
                    continue;
                }
                let pw = p.reg(0x11 + pipe as usize) & 0x3F; // RX_PW_Pn
                if pw != 0 && pw as usize != payload.len() {
                    continue;
                }
                matched_pipe = Some(pipe);
                break;
            }
            let Some(pipe) = matched_pipe else { continue };
            p.push_rx_payload(pipe, &payload);
            delivered = true;
            delivered_pipe = pipe;
            break;
        }
        let ack_expected = ack_cmd
            && ((en_aa & 0x01) != 0
                || (delivered && (en_aa >> delivered_pipe) & 1 != 0));
        if delivered || !ack_expected {
            // Transmitted (ACK received, or fire-and-forget — the
            // transmitter cannot know nobody listened): TX_DS, pop.
            self.tx_fifo.pop_front();
            self.tx_irq |= 0x20; // TX_DS
            true
        } else {
            // ACK expected but none came: MAX_RT after the SETUP_RETR
            // retries (OBSERVE_TX ARC_CNT mirrors the retry count),
            // head payload retained until FLUSH_TX on silicon.
            self.tx_irq |= 0x10; // MAX_RT
            let arc = self.reg(0x04) & 0x0F; // SETUP_RETR ARC
            let idx = 8 % self.regs.len();
            self.regs[idx] = (self.regs[idx] & 0xE0) | arc;
            false
        }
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
            if self.is_lsm6dsm() {
                // ST LSM6DSM: bit6 is MS (auto-increment), address is
                // bits5:0 only. No dummy turnaround byte (unlike BMI270):
                // data starts at byte1. The address-phase MISO byte is
                // discarded by the ST driver; push `status` like MFRC.
                self.lsm_ms = v & 0x40 != 0;
                self.ptr = (v & 0x3F) as usize % self.regs.len();
            } else {
                self.ptr = (v & 0x7F) as usize % self.regs.len();
            }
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
            // LSM6DSM advances only under MS=1 (bit6 of the address
            // byte); MFRC/BMI270 always increment.
            if !self.is_lsm6dsm() || self.lsm_ms {
                self.ptr = self.ptr.wrapping_add(1);
            }
            self.reply.push_back(b);
        } else {
            let idx = self.ptr % self.regs.len();
            if self.ro_mask.get(idx).copied().unwrap_or(0) == 0 {
                // LSM6DSM CTRL3 (0x12) SW_RESET (bit0) self-clears when
                // the reset completes: the guest's reset_get polls it
                // to 0 right after reset_set's RMW write. Store with
                // bit0 dropped (other CTRL3 bits survive).
                self.regs[idx] = if self.is_lsm6dsm() && idx == 0x12 { v & !1 } else { v };
            }
            if !self.is_lsm6dsm() || self.lsm_ms {
                self.ptr = self.ptr.wrapping_add(1);
            }
            self.reply.push_back(0x00);
        }
    }

    fn cs_changed(&mut self, _sys: &System, asserted: bool) {
        self.cs_state = asserted;
        if !asserted {
            if self.is_nrf24() {
                // Commit staged TX payload; pop a read RX payload.
                let mut committed = false;
                if (self.nrf_cmd == 0xA0 || self.nrf_cmd == 0xB0) && !self.tx_stage.is_empty() {
                    let p = std::mem::take(&mut self.tx_stage);
                    // Silicon TX FIFO depth is 3 (see TX_FULL in
                    // nrf_status): commits beyond that drop, bounding
                    // guest-driven FIFO growth when FLUSH_TX never comes.
                    if self.tx_fifo.len() < 3 {
                        self.tx_fifo.push_back((p, self.nrf_cmd == 0xA0));
                        committed = true;
                    }
                }
                if self.rx_pop_pending {
                    self.rx_fifo.pop_front();
                    self.rx_pop_pending = false;
                }
                self.tx_stage.clear();
                self.nrf_cmd = 0;
                // Air attempt at commit time (the modeled CE pulse:
                // this device has no CE pin, so a committed payload
                // is transmitted immediately, head-of-FIFO first —
                // a retained MAX_RT head blocks later payloads,
                // exactly as on silicon without a FLUSH_TX).
                if committed {
                    self.nrf_air_flush();
                }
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

    // ── NRF24 air pair (two regfiles, one radio environment) ──────────
    fn nrf_air_rc(peripheral: &str, cs: &str) -> Rc<RefCell<SpiRegFile>> {
        Rc::new(RefCell::new(SpiRegFile::new(SpiRegFileConfig {
            peripheral: peripheral.into(), cs: Some(cs.into()), size: 32,
            init: vec![0x08, 0x3F, 0x03, 0x03, 0x03, 0x02, 0x0E, 0x0E],
            status: 0x00, framing: FRAMING_NRF24, ro_mask: vec![],
        })))
    }

    fn xfer_rc(dev: &Rc<RefCell<SpiRegFile>>, sys: &System, bytes: &[u8]) -> Vec<u8> {
        xfer(&mut dev.borrow_mut(), sys, bytes)
    }

    /// Configure a TX/RX pair on given channels: SETUP_AW=5B, EN_AA
    /// pipe0 on, A's TX_ADDR = B's RX_ADDR_P0 = 0xE7E7E7E7E7 (A also
    /// listens on the same pipe0 address, as Enhanced ShockBurst
    /// ACK reception requires).
    fn nrf_air_cfg(tx: &Rc<RefCell<SpiRegFile>>, rx: &Rc<RefCell<SpiRegFile>>,
                   sys: &System, tx_ch: u8, rx_ch: u8) {
        for (dev, ch, cfg) in [(tx, tx_ch, 0x0Au8), (rx, rx_ch, 0x0Bu8)] {
            let _ = xfer_rc(dev, sys, &[0x20, cfg]); // CONFIG: TX=PTX, RX=PRX
            let _ = xfer_rc(dev, sys, &[0x25, ch]); // RF_CH
            let _ = xfer_rc(dev, sys, &[0x23, 0x03]); // SETUP_AW = 5 bytes
            let _ = xfer_rc(dev, sys, &[0x21, 0x01]); // EN_AA pipe0
        }
        let addr = [0xE7u8; 5];
        let mut w = vec![0x30u8]; w.extend(addr.iter()); // TX_ADDR (A)
        let _ = xfer_rc(tx, sys, &w);
        let mut w = vec![0x2Au8]; w.extend(addr.iter()); // RX_ADDR_P0 (both)
        let _ = xfer_rc(rx, sys, &w);
        let _ = xfer_rc(tx, sys, &w);
    }

    #[test]
    fn nrf24_air_pair_delivers_payload_exact_and_tx_ds() {
        // Fail-pre (attempt stubbed): TX payload stayed staged, peer
        // RX empty, no TX_DS — all assertions below failed.
        let a = nrf_air_rc("SPI1", "PA4");
        let b = nrf_air_rc("SPI2", "PB12");
        SpiRegFile::link_air_pair(&a, &b);
        let sys = test_dummy_system();
        nrf_air_cfg(&a, &b, &sys, 0x28, 0x28);
        // W_TX_PAYLOAD "PING!" (ACK requested) commits + transmits.
        let _ = xfer_rc(&a, &sys, &[0xA0, b'P', b'I', b'N', b'G', b'!']);
        // A: TX_DS latched in STATUS, visible via NOP and R_REGISTER;
        // TX FIFO drained (FIFO_STATUS TX_EMPTY, no TX_FULL).
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x2E], "TX_DS|RX_P_PIPE=111");
        assert_eq!(xfer_rc(&a, &sys, &[0x07, 0x00]), vec![0x2E, 0x2E], "R_REGISTER STATUS composes live");
        assert_eq!(xfer_rc(&a, &sys, &[0x17, 0x00])[1], 0x11, "FIFO_STATUS TX_EMPTY|RX_EMPTY");
        assert_eq!(a.borrow().tx_payloads().len(), 0, "transmitted payload popped");
        // B: RX_DR on pipe 0, width 5, payload exact, pops clean.
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x40], "RX_DR pipe0");
        assert_eq!(xfer_rc(&b, &sys, &[0x60, 0x00]), vec![0x40, 0x05], "R_RX_PL_WID");
        assert_eq!(xfer_rc(&b, &sys, &[0x61, 0, 0, 0, 0, 0]), vec![0x40, b'P', b'I', b'N', b'G', b'!']);
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x0E], "RX drained");
        // A clears TX_DS write-1-to-clear via W_REGISTER STATUS.
        let _ = xfer_rc(&a, &sys, &[0x27, 0x20]);
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x0E], "TX_DS W1C cleared");
    }

    #[test]
    fn nrf24_air_wrong_channel_max_rt_then_flush_delivers() {
        let a = nrf_air_rc("SPI1", "PA4");
        let b = nrf_air_rc("SPI2", "PB12");
        SpiRegFile::link_air_pair(&a, &b);
        let sys = test_dummy_system();
        nrf_air_cfg(&a, &b, &sys, 0x28, 0x29); // channel mismatch
        let _ = xfer_rc(&a, &sys, &[0xA0, b'H', b'E', b'L', b'L', b'O']);
        // ACK requested, nobody listening on 0x28: MAX_RT, head kept.
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x1E], "MAX_RT|RX_P_PIPE=111");
        assert_eq!(a.borrow().tx_payloads().len(), 1, "MAX_RT payload retained");
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x0E], "wrong channel: nothing delivered");
        assert_eq!(xfer_rc(&b, &sys, &[0x17, 0x00])[1], 0x11, "B FIFO_STATUS RX_EMPTY");
        // Peer joins the channel; an explicit air flush (the modeled
        // CE pulse) delivers the retained head. MAX_RT stays latched
        // until W1C, alongside the new TX_DS.
        let _ = xfer_rc(&b, &sys, &[0x25, 0x28]);
        assert!(a.borrow_mut().nrf_air_flush(), "retained head transmitted");
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x3E], "TX_DS|MAX_RT latched");
        assert_eq!(xfer_rc(&b, &sys, &[0x61, 0, 0, 0, 0, 0]), vec![0x40, b'H', b'E', b'L', b'L', b'O']);
        let _ = xfer_rc(&a, &sys, &[0x27, 0x30]);
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x0E], "both IRQ bits W1C cleared");
    }

    #[test]
    fn nrf24_air_noack_wrong_channel_fire_and_forget() {
        let a = nrf_air_rc("SPI1", "PA4");
        let b = nrf_air_rc("SPI2", "PB12");
        SpiRegFile::link_air_pair(&a, &b);
        let sys = test_dummy_system();
        nrf_air_cfg(&a, &b, &sys, 0x28, 0x29);
        // W_TX_PAYLOAD_NOACK: no ACK expected even though EN_AA is on,
        // so the packet is fired into the void: TX_DS, popped, peer
        // (wrong channel) stays empty, MAX_RT never sets.
        let _ = xfer_rc(&a, &sys, &[0xB0, b'V', b'O', b'I', b'D']);
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x2E], "TX_DS without MAX_RT");
        assert_eq!(a.borrow().tx_payloads().len(), 0, "NOACK payload popped");
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x0E]);
    }

    #[test]
    fn nrf24_air_lone_node_keeps_staging_surface() {
        // §62 regression guard: with no linked peer the air attempt
        // is inert — three commits latch TX_FULL exactly as the FE
        // spec (stm32f4-nrf24.spec.js) asserts, no TX_DS appears.
        let mut dev = nrf_dev(vec![0x08, 0x3F, 0x03, 0x03, 0x03, 0x02, 0x0E, 0x0E]);
        let sys = test_dummy_system();
        for i in 0..3u8 {
            let _ = xfer(&mut dev, &sys, &[0xA0, 0x41 + i]);
        }
        assert_eq!(xfer(&mut dev, &sys, &[0xFF]), vec![0x0F], "TX_FULL|RX_P_PIPE=111, no TX_DS");
        assert_eq!(dev.tx_payloads().len(), 3);
        assert!(!dev.nrf_air_flush(), "lone node: flush is a no-op");
        assert_eq!(xfer(&mut dev, &sys, &[0xE1]), vec![0x0F], "FLUSH_TX cmd-byte STATUS is pre-flush");
        assert_eq!(xfer(&mut dev, &sys, &[0xFF]), vec![0x0E]);
    }

    #[test]
    fn nrf24_air_rx_fifo_full_drops_and_max_rts() {
        let a = nrf_air_rc("SPI1", "PA4");
        let b = nrf_air_rc("SPI2", "PB12");
        SpiRegFile::link_air_pair(&a, &b);
        let sys = test_dummy_system();
        nrf_air_cfg(&a, &b, &sys, 0x28, 0x28);
        for i in 0..3u8 { b.borrow_mut().push_rx_payload(0, &[0xF0 + i]); }
        let _ = xfer_rc(&a, &sys, &[0xA0, b'X']);
        // Receiver FIFO full: packet dropped, no ACK -> MAX_RT, head
        // retained, receiver queue untouched (front is still 0xF0).
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x1E], "MAX_RT on full RX FIFO");
        assert_eq!(a.borrow().tx_payloads().len(), 1);
        let r = xfer_rc(&b, &sys, &[0x61, 0x00]);
        assert_eq!(r, vec![0x40, 0xF0], "oldest queued payload still fronts");
        // Drain one slot, flush again: now it lands at the tail.
        assert!(a.borrow_mut().nrf_air_flush());
        assert_eq!(b.borrow().rx_fifo.len(), 3);
        assert_eq!(b.borrow().rx_fifo[2].1, vec![b'X']);
    }

    // ── NRF24 air pipes 1-5 / gating (FEATURES #8 simplifications) ─────
    fn nrf_wr(dev: &Rc<RefCell<SpiRegFile>>, sys: &System, reg: u8, val: u8) {
        let _ = xfer_rc(dev, sys, &[0x20 | reg, val]);
    }
    fn nrf_wr_burst(dev: &Rc<RefCell<SpiRegFile>>, sys: &System, cmd: u8, data: &[u8]) {
        let mut w = vec![cmd]; w.extend(data.iter());
        let _ = xfer_rc(dev, sys, &w);
    }
    fn nrf_rd_payload(dev: &Rc<RefCell<SpiRegFile>>, sys: &System, want: &[u8]) {
        let mut bytes = vec![0x61u8]; bytes.extend(std::iter::repeat(0u8).take(want.len()));
        let r = xfer_rc(dev, sys, &bytes);
        assert_eq!(&r[1..], want);
    }

    #[test]
    fn nrf24_air_pipe1_full_address_delivery_and_rx_p_no() {
        let a = nrf_air_rc("SPI1", "PA4");
        let b = nrf_air_rc("SPI2", "PB12");
        SpiRegFile::link_air_pair(&a, &b);
        let sys = test_dummy_system();
        nrf_air_cfg(&a, &b, &sys, 0x28, 0x28);
        nrf_wr(&a, &sys, 0x00, 0x0A); // PTX
        nrf_wr(&b, &sys, 0x00, 0x0B); // PRX
        let addr1 = [0xC1u8, 0xC2, 0xC3, 0xC4, 0xC5];
        nrf_wr_burst(&b, &sys, 0x2B, &addr1); // RX_ADDR_P1
        nrf_wr_burst(&a, &sys, 0x30, &addr1); // TX_ADDR = P1 address
        nrf_wr(&b, &sys, 0x02, 0x02); // EN_RXADDR: pipe1 only (pipe0 off)
        nrf_wr(&b, &sys, 0x12, 6); // RX_PW_P1
        nrf_wr(&a, &sys, 0x01, 0x03); // EN_AA p0+p1
        let _ = xfer_rc(&a, &sys, &[0xA0, b'P', b'I', b'P', b'E', b'1', b'!']);
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x2E], "TX_DS|RX_P_PIPE=111");
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x42], "RX_DR pipe1 (0x40|1<<1)");
        nrf_rd_payload(&b, &sys, b"PIPE1!");
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x0E], "RX drained");
        // P0 and P1 programmed to different addresses coexist on
        // the same node (the flat register file aliases their
        // spans; silicon storage is separate): enabling pipe0
        // with its own address still delivers on pipe 0.
        nrf_wr(&b, &sys, 0x02, 0x03); // EN_RXADDR p0+p1
        nrf_wr(&b, &sys, 0x11, 3); // RX_PW_P0
        nrf_wr_burst(&a, &sys, 0x30, &[0xE7u8; 5]); // TX_ADDR = P0 address
        let _ = xfer_rc(&a, &sys, &[0x27, 0x20]); // W1C TX_DS
        let _ = xfer_rc(&a, &sys, &[0xA0, b'P', b'0', b'!']);
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x40], "RX_DR pipe0 after pipe1");
        nrf_rd_payload(&b, &sys, b"P0!");
    }

    #[test]
    fn nrf24_air_pipes2_to5_lsb_match_on_pipe1_prefix() {
        let sys = test_dummy_system();
        let p1 = [0xC1u8, 0xC2, 0xC3, 0xC4, 0xC5];
        for pipe in 2..=5u8 {
            let a = nrf_air_rc("SPI1", "PA4");
            let b = nrf_air_rc("SPI2", "PB12");
            SpiRegFile::link_air_pair(&a, &b);
            nrf_air_cfg(&a, &b, &sys, 0x28, 0x28);
            nrf_wr(&a, &sys, 0x00, 0x0A);
            nrf_wr(&b, &sys, 0x00, 0x0B);
            let lsb = 0xD0 + pipe;
            let tx_addr = [lsb, p1[1], p1[2], p1[3], p1[4]];
            nrf_wr_burst(&b, &sys, 0x2B, &p1); // RX_ADDR_P1 prefix
            nrf_wr_burst(&b, &sys, 0x20 | (0x0A + pipe), &[lsb]); // RX_ADDR_Pn (1 byte)
            nrf_wr_burst(&a, &sys, 0x30, &tx_addr); // TX_ADDR
            nrf_wr(&b, &sys, 0x02, 1 << pipe); // EN_RXADDR: only this pipe
            nrf_wr(&b, &sys, 0x11 + pipe, 3); // RX_PW_Pn
            nrf_wr(&a, &sys, 0x01, 1 << pipe); // EN_AA this pipe
            let payload = [0x50 + pipe, 0x51, 0x52];
            let mut w = vec![0xA0u8]; w.extend(payload.iter());
            let _ = xfer_rc(&a, &sys, &w);
            assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x2E], "pipe{pipe} TX_DS");
            assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x40 | (pipe << 1)], "RX_DR pipe{pipe}");
            nrf_rd_payload(&b, &sys, &payload);
        }
        // LSB mismatch on pipe2: silence (MAX_RT, nothing delivered).
        let a = nrf_air_rc("SPI1", "PA4");
        let b = nrf_air_rc("SPI2", "PB12");
        SpiRegFile::link_air_pair(&a, &b);
        nrf_air_cfg(&a, &b, &sys, 0x28, 0x28);
        nrf_wr(&a, &sys, 0x00, 0x0A);
        nrf_wr(&b, &sys, 0x00, 0x0B);
        nrf_wr_burst(&b, &sys, 0x2B, &p1);
        nrf_wr_burst(&b, &sys, 0x2C, &[0xD2]); // RX_ADDR_P2 LSB
        nrf_wr(&b, &sys, 0x02, 0x04);
        nrf_wr_burst(&a, &sys, 0x30, &[0xD9, p1[1], p1[2], p1[3], p1[4]]);
        let _ = xfer_rc(&a, &sys, &[0xA0, b'X', b'Y', b'Z']);
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x1E], "LSB mismatch MAX_RT");
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x0E], "LSB mismatch: nothing delivered");
    }

    #[test]
    fn nrf24_air_en_rxaddr_disabled_pipe_silence() {
        let a = nrf_air_rc("SPI1", "PA4");
        let b = nrf_air_rc("SPI2", "PB12");
        SpiRegFile::link_air_pair(&a, &b);
        let sys = test_dummy_system();
        nrf_air_cfg(&a, &b, &sys, 0x28, 0x28);
        nrf_wr(&a, &sys, 0x00, 0x0A);
        nrf_wr(&b, &sys, 0x00, 0x0B);
        nrf_wr(&b, &sys, 0x02, 0x00); // EN_RXADDR all off
        let _ = xfer_rc(&a, &sys, &[0xA0, b'H', b'E', b'L', b'L', b'O']);
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x0E], "EN_RXADDR=0: no RX_DR");
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x1E], "no ACK -> MAX_RT");
        assert_eq!(a.borrow().tx_payloads().len(), 1, "head retained");
        nrf_wr(&b, &sys, 0x02, 0x01); // enable pipe0
        assert!(a.borrow_mut().nrf_air_flush(), "flush after enable delivers");
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x3E], "TX_DS|MAX_RT latched");
        nrf_rd_payload(&b, &sys, b"HELLO");
    }

    #[test]
    fn nrf24_air_crc_mode_mismatch_silence() {
        let a = nrf_air_rc("SPI1", "PA4");
        let b = nrf_air_rc("SPI2", "PB12");
        SpiRegFile::link_air_pair(&a, &b);
        let sys = test_dummy_system();
        nrf_air_cfg(&a, &b, &sys, 0x28, 0x28);
        // CRCO mismatch: A 2-byte CRC (0x0E), B 1-byte (0x0B).
        nrf_wr(&a, &sys, 0x00, 0x0E);
        nrf_wr(&b, &sys, 0x00, 0x0B);
        let _ = xfer_rc(&a, &sys, &[0xA0, b'C', b'R', b'C', b'1']);
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x0E], "CRC width mismatch: silence");
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x1E], "MAX_RT");
        nrf_wr(&b, &sys, 0x00, 0x0F); // B to 2-byte CRC
        assert!(a.borrow_mut().nrf_air_flush());
        nrf_rd_payload(&b, &sys, b"CRC1");
        // EN_CRC mismatch: A off (0x02), B 1-byte on (0x0B).
        let _ = xfer_rc(&a, &sys, &[0x27, 0x30]);
        nrf_wr(&a, &sys, 0x00, 0x02);
        nrf_wr(&b, &sys, 0x00, 0x0B);
        let _ = xfer_rc(&a, &sys, &[0xA0, b'C', b'R', b'C', b'2']);
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x0E], "EN_CRC mismatch: silence");
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x1E], "MAX_RT");
        nrf_wr(&b, &sys, 0x00, 0x03); // B CRC off too
        assert!(a.borrow_mut().nrf_air_flush());
        nrf_rd_payload(&b, &sys, b"CRC2");
    }

    #[test]
    fn nrf24_air_data_rate_mismatch_silence() {
        let a = nrf_air_rc("SPI1", "PA4");
        let b = nrf_air_rc("SPI2", "PB12");
        SpiRegFile::link_air_pair(&a, &b);
        let sys = test_dummy_system();
        nrf_air_cfg(&a, &b, &sys, 0x28, 0x28);
        nrf_wr(&a, &sys, 0x00, 0x0A);
        nrf_wr(&b, &sys, 0x00, 0x0B);
        nrf_wr(&a, &sys, 0x06, 0x08); // RF_SETUP DR_HIGH: 2 Mbps
        nrf_wr(&b, &sys, 0x06, 0x20); // RF_SETUP DR_LOW: 250 kbps
        let _ = xfer_rc(&a, &sys, &[0xA0, b'R', b'A', b'T', b'E']);
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x0E], "rate mismatch: silence");
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x1E], "MAX_RT");
        nrf_wr(&b, &sys, 0x06, 0x08);
        assert!(a.borrow_mut().nrf_air_flush());
        nrf_rd_payload(&b, &sys, b"RATE");
        // Both at 1 Mbps (DR bits clear) deliver too.
        let _ = xfer_rc(&a, &sys, &[0x27, 0x30]);
        nrf_wr(&a, &sys, 0x06, 0x00);
        nrf_wr(&b, &sys, 0x06, 0x00);
        let _ = xfer_rc(&a, &sys, &[0xA0, b'1', b'M', b'B']);
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x2E], "1 Mbps matched: TX_DS");
        nrf_rd_payload(&b, &sys, b"1MB");
    }

    #[test]
    fn nrf24_air_role_gating_prx_no_tx_and_ptx_no_rx() {
        let a = nrf_air_rc("SPI1", "PA4");
        let b = nrf_air_rc("SPI2", "PB12");
        SpiRegFile::link_air_pair(&a, &b);
        let sys = test_dummy_system();
        nrf_air_cfg(&a, &b, &sys, 0x28, 0x28);
        nrf_wr(&a, &sys, 0x00, 0x0A); // PTX
        nrf_wr(&b, &sys, 0x00, 0x0A); // B also PTX: must not receive
        let _ = xfer_rc(&a, &sys, &[0xA0, b'R', b'O', b'L', b'E', b'1']);
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x0E], "PTX peer yields no RX_DR");
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x1E], "MAX_RT (no ACK)");
        nrf_wr(&b, &sys, 0x00, 0x0B); // B to PRX
        assert!(a.borrow_mut().nrf_air_flush());
        nrf_rd_payload(&b, &sys, b"ROLE1");
        let _ = xfer_rc(&a, &sys, &[0x27, 0x30]); // clear TX_DS|MAX_RT
        // A as PRX must not transmit: no TX_DS, no MAX_RT, head kept.
        nrf_wr(&a, &sys, 0x00, 0x0B);
        let _ = xfer_rc(&a, &sys, &[0xA0, b'R', b'O', b'L', b'E', b'2']);
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x0E], "PRX sender: no TX_DS/MAX_RT");
        assert_eq!(a.borrow().tx_payloads().len(), 1, "PRX payload not transmitted");
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x0E], "peer received nothing");
        nrf_wr(&a, &sys, 0x00, 0x0A); // back to PTX
        assert!(a.borrow_mut().nrf_air_flush());
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x2E], "TX_DS after role flip");
        nrf_rd_payload(&b, &sys, b"ROLE2");
    }

    #[test]
    fn nrf24_air_rx_pw_mismatch_silence() {
        let a = nrf_air_rc("SPI1", "PA4");
        let b = nrf_air_rc("SPI2", "PB12");
        SpiRegFile::link_air_pair(&a, &b);
        let sys = test_dummy_system();
        nrf_air_cfg(&a, &b, &sys, 0x28, 0x28);
        nrf_wr(&a, &sys, 0x00, 0x0A);
        nrf_wr(&b, &sys, 0x00, 0x0B);
        nrf_wr(&b, &sys, 0x11, 4); // RX_PW_P0 = 4
        let _ = xfer_rc(&a, &sys, &[0xA0, b'W', b'I', b'D', b'E', b'5']);
        assert_eq!(xfer_rc(&b, &sys, &[0xFF]), vec![0x0E], "RX_PW mismatch: silence");
        assert_eq!(xfer_rc(&a, &sys, &[0xFF]), vec![0x1E], "MAX_RT");
        nrf_wr(&b, &sys, 0x11, 5);
        assert!(a.borrow_mut().nrf_air_flush());
        nrf_rd_payload(&b, &sys, b"WIDE5");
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
    fn lsm6dsm_whoami_ms_and_reset_self_clear() {
        // ST LSM6DSM SPI framing (FRAMING_LSM6DSM): byte0 bit7=read,
        // bit6=MS (auto-increment enable), bits5:0 = register address.
        // No dummy byte: data starts at byte1. CTRL3 (0x12) SW_RESET
        // bit0 self-clears (silicon clears it when the reset completes;
        // the OpenMV guest's reset_get polls it to 0). Proven fail-pre
        // against the MFRC fallback (framing 4 literal: MS=0 read gave
        // (0x11,0x22) instead of holding (0x11,0x11)).
        let mut init = vec![0u8; 128];
        init[0x0F] = 0x6A; // WHO_AM_I
        init[0x10] = 0x11;
        init[0x11] = 0x22;
        let mut dev = SpiRegFile::new(SpiRegFileConfig {
            peripheral: "LPSPI".into(), cs: None, size: 128,
            init, status: 0xFF, framing: FRAMING_LSM6DSM, ro_mask: vec![],
        });
        let sys = test_dummy_system();
        // WHO_AM_I read: addr byte, then data immediately (no dummy).
        let r = xfer(&mut dev, &sys, &[0x8F, 0x00]);
        assert_eq!(r[1], 0x6A, "WHO_AM_I at byte1 (no turnaround dummy)");
        // MS=0: consecutive data bytes read the SAME register.
        let r = xfer(&mut dev, &sys, &[0x90, 0x00, 0x00]);
        assert_eq!((r[1], r[2]), (0x11, 0x11), "MS=0 holds the pointer");
        // MS=1: burst auto-increments.
        let r = xfer(&mut dev, &sys, &[0xD0, 0x00, 0x00]);
        assert_eq!((r[1], r[2]), (0x11, 0x22), "MS=1 increments per byte");
        // Write with MS=0 lands once; CTRL3 SW_RESET self-clears.
        let _ = xfer(&mut dev, &sys, &[0x12, 0x05]);
        let r = xfer(&mut dev, &sys, &[0x92, 0x00]);
        assert_eq!(r[1], 0x04, "SW_RESET bit0 self-cleared, IF_INC kept");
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
