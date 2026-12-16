use crate::{system::System, ext_devices::{ExtDevices, I2cDeviceEntry}};
use super::Peripheral;

#[derive(Clone, PartialEq)]
enum I2cState { Idle, StartSent, AddrSent { is_read: bool }, Active { is_read: bool } }

impl Default for I2cState { fn default() -> Self { I2cState::Idle } }

pub(crate) fn i2c_irqs(name: &str) -> Option<(i32, i32)> {
    match name {
        "I2C1" => Some((31, 32)),
        "I2C2" => Some((33, 34)),
        "I2C3" => Some((72, 73)),
        // F746 I2C4 (stm32f746.svd: I2C4_EV=95, I2C4_ER=96). F4 maps have
        // no I2C4 peripheral, so this only claims the slot on F746 maps.
        "I2C4" => Some((95, 96)),
        // FMPI2C (F446/F413 @0x40006000): FMPI2C1_EV/ER = 95/96 in both
        // CMSIS headers (stm32f446xx.h / stm32f413xx.h). The F413 SVD's
        // lone interrupt entry (76) is a misfile (same class as its
        // DFSDM2/LPTIM entries); the CMSIS pair seats the vectors.
        "FMPI2C" => Some((95, 96)),
        // STM32C031 spells its sole I2C instance bare "I2C" with one
        // combined vector (I2C_IRQn=23 in its SVD + CMSIS header):
        // EV and ER share the line.
        "I2C" => Some((23, 23)),
        _ => None,
    }
}

// SR1/SR2 flag seats (RM0090 §27.6.7/8, CMSIS-verified). A prior revision
// had TXE/RXNE/BTF rotated (TXE@6, RXNE@5, BTF@7): owner bare-metal tests
// passed against those seats while real HAL/Arduino firmware polling the
// silicon seats (TXE@7, RXNE@6, BTF@2) stalled forever — Wire/LL transfers
// never complete and manual flag-spins never exit. All seats below are the
// silicon ones; firmware in this repo was re-based to match (2026-10-06).
const SR1_SB: u32 = 1 << 0;
const SR1_ADDR: u32 = 1 << 1;
const SR1_BTF: u32 = 1 << 2;
/// ADD10 (10-bit address ACK in master mode, RM0090 SR1 bit 3):
/// set when the 11110xx0 header is ACKed, cleared by the SR1-read
/// then SR2-read sequence (same clear law as ADDR).
const SR1_ADD10: u32 = 1 << 3;
const SR1_STOPF: u32 = 1 << 4;
const SR1_RXNE: u32 = 1 << 6;
const SR1_TXE: u32 = 1 << 7;
const SR1_BERR: u32 = 1 << 8;
const SR1_ARLO: u32 = 1 << 9;
const SR1_AF: u32 = 1 << 10;
const SR1_OVR: u32 = 1 << 11;
const SR1_PECERR: u32 = 1 << 12;
const SR1_TIMEOUT: u32 = 1 << 14;
const SR1_SMBALERT: u32 = 1 << 15;
const SR2_MSL: u32 = 1 << 0;
const SR2_BUSY: u32 = 1 << 1;
const SR2_TRA: u32 = 1 << 2;

#[derive(Clone)]
pub struct I2c {
    name: String,
    devices: Vec<I2cDeviceEntry>,
    active_device: Option<usize>,
    cr1: u32,
    cr2: u32,
    sr1: u32,
    sr2: u32,
    dr: u32,
    oar1: u32,
    oar2: u32,
    ccr: u32,
    trise: u32,
    state: I2cState,
    /// Classic master 10-bit addressing: a 11110xx0 header-write ACK
    /// latches ADD10 and arms this; the next DR write is the low
    /// address byte (consumed, ACK -> ADDR), never device data.
    addr10_low_pending: bool,
    sr1_read_with_addr: bool,
    /// STOPF clear sequence arm (RM0090: STOPF clears by reading SR1
    /// followed by writing CR1): set on an SR1 read that observes STOPF.
    sr1_read_with_stopf: bool,
    irq_ev: i32,
    irq_er: i32,
    /// SMBus/PEC engine: running CRC-8 (poly x^8+x^2+x+1, init 0) over
    /// address + data bytes of the current transaction (reset at START,
    /// like silicon's PEC counter). Checked/transmitted only when ENPEC
    /// (CR1 bit 5) is set; PECERR (SR1 bit 12) latches on mismatch.
    pec_acc: u8,
    /// Multi-master arbitration: when `arb_lose_next` is armed (harness =
    /// the other master), the next address phase loses arbitration — ARLO
    /// (SR1 bit 9) latches, the transaction aborts to Idle, no device is
    /// selected (silicon releases the bus; the winner's bytes never arrive).
    arb_lose_next: bool,
    /// SMBus timeout counter: consecutive Active-state ticks with SMBUS
    /// mode on (reset on state change / STOP). TIMEOUT latches at 32.
    smbus_ticks: u32,
    /// General-call transaction in progress (address 0x00 matched with
    /// ENGC): data bytes are broadcast (no device), GENCALL stays flagged
    /// in SR2 until STOP.
    smbus_gencall: bool,
    /// Harness-armed SMBus alert source address (host-notify): returned in
    /// DR on an Alert-Response-Address read. 0x00 = none pending.
    smbus_alert_addr: u8,
    /// Slave-mode receive buffer (harness = the external master): bytes
    /// the master wrote to OUR address, drained by guest DR reads. When
    /// OUR address matches (see `own_address_match`), incoming DR writes
    /// from the harness land here with ADDR+RXNE flagged — silicon's
    /// slave-receiver path, driven from the other side of the wire.
    slave_rx: std::collections::VecDeque<u8>,
    /// Slave-mode transmit queue (guest = the slave transmitter): bytes
    /// the guest wrote to DR while addressed as slave-transmitter,
    /// drained by harness DR reads (`i2c_slave_read`).下一位 silicon
    /// stretches SCL until the guest provides the byte; here the harness
    /// observes TXE-cleared-while-empty (the observable contract).
    slave_tx: std::collections::VecDeque<u8>,
    /// Slave addressed state: None = not addressed; Some(is_read) = the
    /// external master addressed OUR OAR and the direction bit selected
    /// receiver (false: master writes → slave receives) or transmitter
    /// (true: master reads → slave transmits).
    slave_active: Option<bool>,
    /// Master-receiver clock-stretch pending: a tap-backed read byte was
    /// requested while the JS tap queue was still empty (fill lands
    /// between execute() calls). RXNE stays clear (silicon stretches SCL
    /// in exactly this spot) and tick() completes the byte once data
    /// arrives. Cleared on STOP/START/reset.
    rx_pending: bool,
    /// Master-transmitter BTF lag: a DR write posts TXE at once (byte
    /// accepted into the shift register) but BTF only a peripheral
    /// tick later (tick() TX arm, the RX lag-BTF mirror) — silicon
    /// sets BTF a byte-time after TXE, and IRQ drivers that test BTF
    /// before TXE in their event handler (Crazyflie's i2cdrv)
    /// complete the transfer on a premature BTF and never send the
    /// payload byte. Posting on the SR1-read edge was tried first
    /// (hunt-6 A2 follow-up): every handler entry's SR1 read re-posted
    /// BTF which the next DR write cleared again, so the BTF branch
    /// never fired and the guest looped — the tick is the byte-time.
    btf_lag: bool,
    /// New-style (WB55/L4/F7) register layer (stm32wb55xx.svd I2C1;
    /// set_wb_layout from `from_svd` on TIMINGR+ISR presence). The
    /// transfer engine underneath (state machine, ExtDevices routing,
    /// taps/regfiles, SMBus special-match, slave harness) is shared;
    /// this layer translates guest CR2 START/STOP/NBYTES/AUTOEND/RELOAD
    /// and ISR/ICR bit seats onto it. Off = F4 CR1/SR1/SR2 map,
    /// byte-identical.
    wb_layout: bool,
    /// WB CR1 stored verbatim (IE/DNF/DMA/SMB bits with no F4 seat);
    /// shared-position config (PE/GCEN/ALERTEN/PECEN/SMBEN) is mirrored
    /// into canonical cr1 on write.
    wb_cr1: u32,
    /// WB CR2 stored (SADD/RD_WRN/ADD10/NBYTES/RELOAD/AUTOEND/NACK;
    /// START/STOP self-clear after the action runs).
    wb_cr2: u32,
    timingr: u32,
    timeoutr: u32,
    /// WB ISR STOPF/TC/TCR latches (no F4-internal seat): STOPF sets on
    /// a generated STOP completing a transaction, clears via ICR STOPCF;
    /// TC sets when the NBYTES count drains (AUTOEND then stops), TCR
    /// instead when RELOAD is set.
    wb_stopf: bool,
    wb_tc: bool,
    wb_tcr: bool,
    /// Remaining master bytes (u32::MAX = unlimited, NBYTES=0); armed at
    /// START from CR2.NBYTES, decremented per TXDR write / RXDR read.
    wb_tx_left: u32,
    wb_rx_left: u32,
    /// ISR ADDCODE[23:17] for a slave address match (own addr << 1).
    wb_addcode: u32,
    /// WB OAR1/OAR2 stored verbatim (canonical oar1/oar2 carry the
    /// translated engine seats alongside).
    wb_oar1: u32,
    wb_oar2: u32,
}

impl Default for I2c {
    fn default() -> Self {
        Self {
            name: String::new(), devices: Vec::new(), active_device: None,
            cr1: 0, cr2: 0, sr1: 0, sr2: 0, dr: 0,
            oar1: 0, oar2: 0, ccr: 0, trise: 2,
            state: I2cState::Idle, addr10_low_pending: false, sr1_read_with_addr: false, sr1_read_with_stopf: false,
            irq_ev: 0, irq_er: 0,
            pec_acc: 0,
            arb_lose_next: false,
            smbus_ticks: 0,
            smbus_gencall: false,
            smbus_alert_addr: 0,
            slave_rx: std::collections::VecDeque::new(),
            slave_tx: std::collections::VecDeque::new(),
            slave_active: None,
            rx_pending: false,
            btf_lag: false,
            wb_layout: false,
            wb_cr1: 0, wb_cr2: 0,
            timingr: 0, timeoutr: 0,
            wb_stopf: false, wb_tc: false, wb_tcr: false,
            wb_tx_left: u32::MAX, wb_rx_left: u32::MAX,
            wb_addcode: 0,
            wb_oar1: 0, wb_oar2: 0,
        }
    }
}

impl I2c {
    pub fn new(name: &str, ext_devices: &ExtDevices) -> Option<Box<dyn Peripheral>> {
        // FMPI2C (F446/F413 fast-mode-plus instance) speaks the same
        // new-layout register map (CR1/CR2/OAR/TIMINGR/TIMEOUTR/ISR…,
        // SVD-verified identical offsets) — claim it here; the
        // wb_layout flip lands via the mod.rs TIMINGR+ISR detection.
        if !name.starts_with("I2C") && name != "FMPI2C" { return None; }
        let (irq_ev, irq_er) = i2c_irqs(name)?;
        let devices = ext_devices.find_i2c_devices(name);
        Some(Box::new(Self { name: name.to_string(), devices, irq_ev, irq_er, ..Default::default() }))
    }

    /// New-style layout flip (SVD-content detection in `from_svd`:
    /// TIMINGR+ISR present — WB55 and F746 share this map).
    pub fn set_wb_layout(&mut self, v: bool) { self.wb_layout = v; }
    pub fn wb_layout(&self) -> bool { self.wb_layout }

    /// IRQ pair override (the `from_svd` hook passes the SVD values:
    /// WB55 I2C1 is EV30/ER31 where F4 is 31/32; F746 matches F4).
    pub fn set_irqs(&mut self, ev: i32, er: i32) { self.irq_ev = ev; self.irq_er = er; }
    pub fn irqs(&self) -> (i32, i32) { (self.irq_ev, self.irq_er) }

    /// RX DMA enable, live bit: classic CR2.DMAEN (bit11 — SVD law:
    /// stm32f407.svd CR2 DMAEN@11/LAST@12; CF's SPL I2C_DMACmd sets
    /// 0x800) / WB CR1.RXDMAEN (bit15, wb55/f746 SVDs). Set = the DMA
    /// engine owns RXNE beats (see the posting-suppression note at
    /// `activate_addr`).
    fn rx_dma_en(&self) -> bool {
        if self.wb_layout { self.wb_cr1 & (1 << 15) != 0 } else { self.cr2 & (1 << 11) != 0 }
    }

    /// True when `offset` (guest addr − slot base) is this instance's
    /// RX data seat (classic DR@0x10 / WB RXDR@0x24). The JS DMA
    /// drain's I2C gate keys on the seat (slot-typed, like the UART
    /// RX gate) so pre-START staged transfers stay queued until the
    /// wire phase actually owns the beats.
    pub fn is_dr_offset(&self, offset: u32) -> bool {
        if self.wb_layout { offset == 0x24 } else { offset == 0x10 }
    }

    /// True when a classic-DMA RX transfer aimed at this instance's
    /// DR seat (`offset` = peri_addr − slot base) can drain in-step:
    /// DMAEN live, master-read address phase complete (byte0
    /// prefetched in DR), no clock-stretch pending, and the active
    /// slave serves beats synchronously. Tap slaves are excluded —
    /// their fills land between steps, so their RX DMA stays with
    /// the JS step-end drain (existing contract). Queried by the
    /// memory owner (`service_sync_dma`, cpu/mem.rs) at every
    /// peripheral-store boundary.
    pub fn rx_dma_ready_at(&self, offset: u32) -> bool {
        if self.rx_pending || self.slave_active.is_some() || !self.rx_dma_en() {
            return false;
        }
        let read_phase = matches!(self.state,
            I2cState::AddrSent { is_read: true } | I2cState::Active { is_read: true });
        if !read_phase {
            return false;
        }
        match self.active_device {
            Some(idx) if !self.devices[idx].name.contains("i2c-tap") => {}
            _ => return false,
        }
        if self.wb_layout { offset == 0x24 } else { offset == 0x10 }
    }

    fn reset(&mut self) {
        self.sr1 = 0; self.sr2 = 0; self.dr = 0;
        self.active_device = None; self.state = I2cState::Idle;
        self.addr10_low_pending = false;
        self.sr1_read_with_addr = false;
        self.sr1_read_with_stopf = false;
        self.smbus_gencall = false;
        self.slave_active = None;
        self.rx_pending = false;
        self.btf_lag = false;
        self.wb_stopf = false; self.wb_tc = false; self.wb_tcr = false;
        self.wb_tx_left = u32::MAX; self.wb_rx_left = u32::MAX;
        self.wb_addcode = 0;
    }

    /// True when the active device is a JS tap slave whose RX queue has
    /// not been filled yet — the only case where a master-receiver pull
    /// must defer (clock-stretch) instead of serving phantom 0xFF.
    /// Regfile/eeprom devices answer synchronously and never defer.
    fn tap_rx_empty(&self, idx: usize) -> bool {
        self.devices[idx].name.contains("i2c-tap")
            && crate::system::i2c_tap_rx_is_empty(&self.name, self.devices[idx].address)
    }

    /// Address of the active tap device (0xFF legacy when none active).
    fn active_tap_addr(&self) -> u8 {
        self.active_device
            .filter(|&idx| self.devices[idx].name.contains("i2c-tap"))
            .map(|idx| self.devices[idx].address)
            .unwrap_or(crate::system::I2C_TAP_LEGACY_ADDR)
    }

    /// STOP-condition unwind (guest-generated STOP on the master path).
    /// Unlike `reset()` (SWRST/PE-clear: whole block to reset values), a
    /// STOP only idles the bus — and it must preserve the transfer tail:
    /// silicon keeps DR and the buffer flags readable after STOP, and HAL
    /// tail flows read DR *after* generating STOP (the 2-byte RX BTF
    /// handler does STOP then two DR reads; wiping active_device here
    /// served both reads the same stale byte). So: BUSY/ADDR release,
    /// latch/gencall/ticks/slave-address clear — but state, device
    /// selection, DR and TXE/RXNE/BTF survive for post-STOP tail reads.
    /// A non-Active transaction (StartSent/AddrSent) has no tail to
    /// serve, so it falls back to Idle. The next START re-arms everything.
    fn stop_unwind(&mut self) {
        // Everything queued by now belongs to the finished transaction:
        // mark it stale so the next read address phase discards the
        // unread remainder (host prefills after this STOP survive).
        // Per-address: only the active tap slave's queue (plus legacy).
        let tap_addr = self.active_tap_addr();
        crate::system::i2c_tap_rx_mark_stale(&self.name, tap_addr);
        if !matches!(self.state, I2cState::Active { .. }) {
            self.state = I2cState::Idle;
            self.active_device = None;
            // Deferred tap byte aborted with the transaction (no tail).
            self.rx_pending = false;
        }
        self.sr1 &= !(SR1_ADDR | SR1_ADD10 | SR1_TIMEOUT);
        self.addr10_low_pending = false;
        self.sr1_read_with_addr = false;
        self.smbus_gencall = false;
        self.smbus_ticks = 0;
        self.slave_active = None;
        self.sr2 &= !SR2_BUSY;
        // STOPF (RM0090 SR1 bit4): set when a STOP is detected on the
        // bus at the end of a transaction. HAL EV handlers take their
        // completion/READY transition in the STOPF case — never setting
        // it wedges HAL_I2C_Master_*_IT state machines BUSY forever
        // (Pybricks prime IMU init froze mid-sequence exactly here).
        self.sr1 |= SR1_STOPF;
    }

    /// Own-address match (slave mode): the 7-bit address programmed in
    /// OAR1 (bits 7:1; bit 0 ADDMODE selects 10-bit, unmodeled — 7-bit
    /// only, like every firmware in this repo) or OAR2 (bits 7:1, DUAL
    /// bit 5 = dual-address enable). Returns true when `addr` selects
    /// THIS peripheral as a slave. OAR1 reset is 0 (general-call only);
    /// a zero OAR1 never matches (silicon: address 0x00 is GCALL, not
    /// the own address — the model answers it via smbus_special_match
    /// when ENGC is set, never here).
    fn own_address_match(&self, addr: u8) -> bool {
        let oar1 = ((self.oar1 >> 1) & 0x7F) as u8;
        if oar1 != 0 && oar1 == addr {
            return true;
        }
        // OAR2 dual addressing: ENDUAL (bit 0 of the OAR2 high field —
        // RM0090: OAR2 bit 0 is ENDUAL on F4) gates the OAR2 ADD match.
        if self.oar2 & 1 != 0 {
            let oar2 = ((self.oar2 >> 1) & 0x7F) as u8;
            if oar2 != 0 && oar2 == addr {
                return true;
            }
        }
        false
    }

    /// Harness = the external master addressing OUR OAR: latch ADDR
    /// (SR1 bit 1) + the direction-read SR2 view (TRA bit 2 set when the
    /// master wants to READ from us = slave-transmitter), flag BUSY+MSL
    /// like a hardware match, and pend the event IRQ. Cleared by the
    /// SR1→SR2 read sequence (the shared AddrSent path below).
    /// Returns true when the address was ours (caller stops there).
    fn slave_address_match(&mut self, sys: &System, addr: u8, is_read: bool) -> bool {
        if !self.own_address_match(addr) {
            return false;
        }
        self.slave_active = Some(is_read);
        self.wb_addcode = (addr as u32) << 1; // ISR ADDCODE (WB layer)
        self.active_device = None;
        // ADDR + BTF-cleared view: SR1 ADDR, SR2 MSL+BUSY+TRA-on-read.
        // OR the flag (never assign): a repeated-START re-address must
        // not wipe pending RXNE/BTF from an already-received byte (the
        // gap10_i2c TX phase overwrote a live RXNE and the guest hung
        // in its RXNE wait — caught by firmware, not review).
        self.sr1 |= SR1_ADDR;
        self.sr2 = (1 << 0) | (1 << 1) | (if is_read { 1 << 2 } else { 0 });
        self.state = I2cState::AddrSent { is_read };
        self.fire_interrupts(sys);
        true
    }

    /// Harness = the external master writing a byte TO us (slave-receiver
    /// path): queue it for guest DR reads, flag RXNE (+BTF when a previous
    /// byte is still unread — silicon double-buffers DR+shift). No-op
    /// unless we are addressed as slave-receiver.
    pub fn slave_write(&mut self, sys: &System, byte: u8) {
        if self.slave_active != Some(false) {
            return;
        }
        if !self.slave_rx.is_empty() {
            self.sr1 |= SR1_BTF; // BTF: byte still unread
        }
        self.slave_rx.push_back(byte);
        self.dr = byte as u32;
        self.sr1 |= SR1_RXNE; // RXNE
        self.fire_interrupts(sys);
    }

    /// Harness = the external master reading a byte FROM us
    /// (slave-transmitter path): pop the guest-staged byte (queued by a
    /// guest DR write while addressed — see the DR write arm). Empty
    /// queue reads 0xFF (silicon stretches SCL; the harness observes the
    /// empty level instead of blocking forever).
    pub fn slave_read(&mut self, sys: &System) -> u8 {
        if self.slave_active != Some(true) {
            return 0xFF;
        }
        let b = self.slave_tx.pop_front().unwrap_or(0xFF);
        if self.slave_tx.is_empty() {
            self.sr1 |= SR1_BTF; // BTF: nothing left to send
        }
        self.sr1 |= SR1_TXE; // TXE: DR free for the next guest byte
        self.fire_interrupts(sys);
        b
    }

    /// Slave status probe: 0 = idle, 1 = addressed-receiver, 2 =
    /// addressed-transmitter, 3 = RX bytes pending. Lets the harness
    /// assert the addressed state without touching flags.
    pub fn slave_status(&self) -> u8 {
        match self.slave_active {
            None => 0,
            Some(false) => if self.slave_rx.is_empty() { 1 } else { 3 },
            Some(true) => 2,
        }
    }

    /// Harness = the external master putting OUR address on the wire
    /// (with the R/W direction bit). This is the slave-mode entry point:
    /// the guest never writes START/ADDR here — it programs OAR1/OAR2,
    /// enables the peripheral (PE), and waits for ADDR. Beyond the
    /// address phase the harness drives bytes via `slave_write` (master
    /// writes → we receive) and drains them via `slave_read` (master
    /// reads ← we transmit); a STOP (real or harness `slave_stop`)
    /// releases back to Idle.
    pub fn slave_address(&mut self, sys: &System, addr: u8, is_read: bool) -> bool {
        // Only when the peripheral is enabled (PE bit 0); a disabled
        // block never answers its own address (silicon clocks it off).
        if self.cr1 & 1 == 0 {
            return false;
        }
        self.slave_address_match(sys, addr, is_read)
    }

    /// Harness = the external master's STOP condition (releases our
    /// addressed state back to Idle, like the guest STOP arm does for
    /// the master path). Also clears ADDR if still latched.
    pub fn slave_stop(&mut self) {
        self.slave_active = None;
        self.sr1 &= !SR1_ADDR; // ADDR
    }

    /// CRC-8/SMBus step (poly 0x07, init 0 — the SMBus PEC polynomial):
    /// folds one byte into the running PEC accumulator.
    fn pec_feed(&mut self, b: u8) {
        let mut crc = self.pec_acc ^ b;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 { (crc << 1) ^ 0x07 } else { crc << 1 };
        }
        self.pec_acc = crc;
    }

    /// Harness = the other master: arm arbitration loss on the next
    /// address phase (one-shot). Models a contending master winning the
    /// bus — the loser sees ARLO and releases SDA/SCL.
    pub fn arm_arb_loss(&mut self) {
        self.arb_lose_next = true;
    }

    /// Harness = the SMBus alerting device (host-notify source): arm the
    /// address returned in DR on the next Alert-Response-Address read.
    /// 0x00 clears (none pending).
    pub fn arm_smbus_alert(&mut self, addr: u8) {
        self.smbus_alert_addr = addr & 0x7F;
    }

    /// Current PEC accumulator (harness scope probe: firmware reads the
    /// transmitted PEC back via the DR path; the harness reads it here).
    pub fn pec(&self) -> u8 {
        self.pec_acc
    }

    fn fire_interrupts(&mut self, sys: &System) {
        if self.wb_layout { self.fire_wb(sys); return; }
        // CR2 IT seats (RM0090 §27.6.2, CMSIS-verified — a prior revision
        // had these rotated and interrupt-gated firmware stalled).
        let itevten = (self.cr2 >> 9) & 1;
        let iterren = (self.cr2 >> 8) & 1;
        let itbufen = (self.cr2 >> 10) & 1;

        // Silicon event classes: EVT covers SB/ADDR/BTF/STOPF (+ADD10,
        // unmodeled here), BUF covers TXE/RXNE, ERR covers BERR/ARLO/AF/OVR.
        let ev_flags = self.sr1 & (SR1_SB | SR1_ADDR | SR1_BTF | SR1_STOPF);
        let buf_flags = self.sr1 & (SR1_RXNE | SR1_TXE);
        let err_flags = self.sr1 & (SR1_BERR | SR1_ARLO | SR1_AF | SR1_OVR);

        if ev_flags != 0 && itevten != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(self.irq_ev);
        }
        if buf_flags != 0 && itbufen != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(self.irq_ev);
        }
        if err_flags != 0 && iterren != 0 {
            // ER pend deferred by bus time (flags stay instant for
            // polling guests): on silicon AF/BERR latch only after the
            // address byte's 9th SCL, so an ER pend cannot land inside
            // the address-phase EV handler that is about to read the
            // same SR1 capture. Instant pend let ER nest inside the EV
            // handler at the same cycle (PX4 FMUv3: nested I2C1_ER take
            // during I2C1_EV handler, handler stack descent overwrote
            // the nested frame's stacked PC -> INVSTATE). Same deferral
            // law as the WB layout above (i2c_defer_irq); tick()
            // re-checks the level condition before the pend lands.
            crate::system::i2c_defer_irq(self.irq_er);
        }
    }

    /// START generation (shared F4 CR1 arm + WB CR2 arm): enter
    /// StartSent with SB latched, stale AF dropped, PEC restarted.
    /// The START tap event stays deferred to address match (dr_write).
    fn gen_start(&mut self, sys: &System) {
        self.state = I2cState::StartSent;
        self.addr10_low_pending = false;
        self.sr1 = SR1_SB;
        // AF (acknowledge failure, SR1 bit 10) is sticky until firmware
        // clears it — but a fresh START begins a new transaction, so it
        // must not inherit the previous transaction's AF (see the F4
        // CR1 arm history). Assigned (=1), not ORed.
        self.sr1 &= !SR1_AF;
        self.sr2 = SR2_MSL | SR2_BUSY;
        self.active_device = None;
        // PEC counter resets at START (silicon behavior); a repeated
        // START mid-transaction restarts it too.
        self.pec_acc = 0;
        self.cr1 &= !(1 << 8);
        self.fire_interrupts(sys);
    }

    /// STOP generation (shared F4 CR1 arm + WB CR2 arm): unwinds an
    /// open transaction, idles BUSY on a closed one, pushes the STOP
    /// tap event. Returns true when a transaction was open.
    fn gen_stop(&mut self) -> bool {
        let was_open = matches!(self.state, I2cState::StartSent | I2cState::AddrSent { .. } | I2cState::Active { .. });
        if was_open {
            self.stop_unwind();
        } else {
            // STOP idles the bus even when no transaction was open
            // (e.g. after a NACK abort, whose state is already Idle):
            // silicon clears BUSY on STOP, and both HAL and bare-metal
            // drivers wait BUSY==0 before the next START.
            self.sr2 &= !SR2_BUSY;
        }
        self.cr1 &= !(1 << 9);
        self.btf_lag = false; // STOP: no byte-time remains to lag into
        // Silicon clears TC/TCR when STOP is generated (writing CR2.STOP
        // clears TC; RM0455 I2C "TC ... cleared by hardware when START
        // or STOP is programmed"). Without this, TC stays latched after
        // STOPF and level-ish re-pending re-enters the guest ISR forever
        // (NuttX stm32h7 TC branch re-sends STOP each entry — PX4 FMUv6x
        // at24c validation read spun STOP events indefinitely, traced).
        self.wb_tc = false;
        self.wb_tcr = false;
        crate::system::i2c_tap_push_event(&self.name, 1 << 31);
        was_open
    }

    /// ADDR clear activation (F4 SR2-read sequence; WB ICR ADDRCF):
    /// AddrSent -> Active, first-byte RXNE/TXE posture.
    fn activate_addr(&mut self) {
        // SR1-read-then-SR2-read sequence clears ADDR and ADD10 alike
        // (RM0090 SR1 descriptions). During a 10-bit write-header
        // phase the state is still StartSent: only the flags clear,
        // no TXE/RXNE posts until the low byte ACKs ADDR.
        self.sr1 &= !(SR1_ADDR | SR1_ADD10);
        self.sr1_read_with_addr = false;
        let mut was_addr_sent = false;
        let is_read = match std::mem::replace(&mut self.state, I2cState::Idle) {
            I2cState::AddrSent { is_read } => {
                was_addr_sent = true;
                self.state = I2cState::Active { is_read };
                is_read
            }
            s => { self.state = s; false }
        };
        if !was_addr_sent { return; }
        if is_read {
            // First byte was prefetched into DR at the address phase.
            // BTF (two bytes buffered) is claimed only for POS-positioned
            // reads (CR1 bit 11: the HAL sets POS for its 2-byte
            // BTF-wait flow); single-byte reads complete on RXNE alone
            // and a spurious BTF would over-read them. A clock-stretched
            // first byte (rx_pending) keeps RXNE clear until tick()
            // completes it — silicon holds RXNE low while SCL is
            // stretched waiting for the slave.
            // RX DMA ownership (Crazyflie cf2): with DMAEN live the DMA
            // engine consumes the beat in hardware before the CPU EV
            // ISR can re-enter, so RXNE/BTF never read set for the CPU.
            // Posting them anyway let the EV ISR's ReceiveData branch
            // steal bytes from the staged DMA transfer (deferred JS
            // drain then read shifted/frozen DR). Suppression is keyed
            // on the live DMAEN bit — clearing it restores CPU posting.
            if !self.rx_pending && !self.rx_dma_en() {
                self.sr1 |= SR1_RXNE;
                if self.cr1 & (1 << 11) != 0 {
                    self.sr1 |= SR1_BTF;
                }
            }
        } else {
            self.sr1 |= SR1_TXE;
        }
    }

    fn dr_read(&mut self, sys: &System) -> u32 {
        // Slave-receiver DR read: drain the harness-queued byte
        // (RXNE clears when the queue empties; BTF clears once the
        // guest catches up — silicon double-buffer release).
        if self.slave_active == Some(false) {
            let v = self.slave_rx.pop_front().map(|b| b as u32).unwrap_or(self.dr);
            if self.slave_rx.is_empty() {
                self.sr1 &= !(SR1_RXNE | SR1_BTF);
            }
            self.dr = v;
            self.fire_interrupts(sys);
            return v;
        }
        let v = self.dr;
        // Consume the served byte, then immediately pull the next
        // one: devices answer instantly (no clock stretch), so the
        // double-buffer is always full while bytes remain — the
        // refill below re-asserts RXNE (+BTF per the BUF rule).
        self.sr1 &= !(SR1_RXNE | SR1_BTF);
        if let Some(idx) = self.active_device {
            // AddrSent counts too: the SR2-read activation is a
            // software protocol state, not a wire state — silicon
            // clocks the next byte whenever DR empties. The RX-DMA
            // in-step drain (CR2.DMAEN write, before the guest's
            // SR2 read activates) reads through here and must pull
            // per beat, or every beat re-serves the prefetched
            // byte0 (the stuck-byte delivery censused in cf2).
            let in_read_phase = matches!(self.state,
                I2cState::Active { is_read: true } | I2cState::AddrSent { is_read: true });
            if in_read_phase && self.tap_rx_empty(idx) {
                // Tap queue not filled yet (facade drains between
                // steps): clock-stretch — RXNE stays clear and
                // tick() completes the refill when data lands.
                self.rx_pending = true;
            } else if in_read_phase {
                // Drop the device borrow before feeding PEC (both
                // touch &mut self — the borrow checker sees the RefMut
                // destructor as a use of the immutable borrow).
                let nb = {
                    let mut d = self.devices[idx].device.borrow_mut();
                    d.read(sys, ()) as u8
                };
                // PEC receive path: when ENPEC + PEC positioned
                // (CR1 PEC bit 12 set = "next byte is the PEC"),
                // compare the wire byte against the accumulator and
                // latch PECERR on mismatch (silicon checks, NACKs).
                if self.cr1 & (1 << 5) != 0 && self.cr1 & (1 << 12) != 0 {
                    self.cr1 &= !(1 << 12);
                    if nb != self.pec_acc {
                        self.sr1 |= SR1_PECERR;
                    }
                } else {
                    if self.cr1 & (1 << 5) != 0 {
                        self.pec_feed(nb);
                    }
                    self.dr = nb as u32;
                }
                // RXNE: a fresh byte is in DR. BTF (double-buffered)
                // asserts only once the guest stops draining per byte:
                // with the BUF interrupt enabled the guest streams on
                // RXNE and BTF would misroute multi-byte tails into
                // the BTF handler early; with BUF off (HAL tail at
                // XferCount<=3, or plain polling) BTF is what the
                // guest waits on. One extra device pull per transfer
                // tail may occur (prefetch); pointer devices advance
                // past the last read byte like silicon does.
                // Under RX DMAEN the pull still happens (the DMA drain
                // reads through here) but RXNE/BTF do not post for the
                // CPU — DMA owns the beats (see activate_addr).
                if !self.rx_dma_en() {
                    self.sr1 |= SR1_RXNE;
                    if self.cr2 & (1 << 10) == 0 {
                        self.sr1 |= SR1_BTF;
                    }
                }
            }
        }
        self.fire_interrupts(sys);
        v
    }

    fn dr_write(&mut self, sys: &System, value: u32) {
        match self.state {
            I2cState::StartSent => {
                // 10-bit second address byte: the low 8 bits after a
                // 11110xx0 header-write ACK (ADD10 phase). The slave
                // ACKs a matching low byte -> ADDR latches and the
                // address phase completes (state AddrSent); the byte
                // is consumed here, never delivered as data. The
                // device matched on the header (registry key = the
                // header-derived (byte>>1)&0x7F over the reserved
                // 11110xx range — no legit 7-bit slave owns it).
                if self.addr10_low_pending {
                    self.addr10_low_pending = false;
                    if self.cr1 & (1 << 5) != 0 {
                        self.pec_feed(value as u8);
                    }
                    self.sr1 = SR1_ADDR;
                    self.sr2 = SR2_MSL | SR2_BUSY | SR2_TRA;
                    self.state = I2cState::AddrSent { is_read: false };
                    self.fire_interrupts(sys);
                    return;
                }
                let addr = ((value >> 1) & 0x7F) as u8;
                let is_read = (value & 1) != 0;
                // 10-bit header prefix 11110 A9 A8 R/W (RM0090 §27.5):
                // write headers (R/W=0) ACK with ADD10 only and expect
                // the low byte next; read headers (R/W=1, after the
                // repeated START) complete the address phase at once.
                let is10_header = (value & 0xF8) == 0xF0;

                // Multi-master arbitration: an armed loss aborts
                // here — ARLO latches, no device selected, bus
                // released (state Idle). One-shot: disarm.
                if self.arb_lose_next {
                    self.arb_lose_next = false;
                    self.sr1 = SR1_ARLO;
                    self.sr2 = SR2_MSL | SR2_BUSY;
                    self.state = I2cState::Idle;
                    self.active_device = None;
                    self.fire_interrupts(sys);
                    return;
                }

                let found = self.devices.iter().position(|d| d.address == addr);

                // SMBus special addresses first (GCALL/ALERT/ARP):
                // answered in hardware when enabled, no device needed.
                if found.is_none() && self.smbus_special_match(sys, addr, is_read) {
                    return;
                }

                // Own-address (slave mode): the EXTERNAL master
                // addresses OUR OAR1/OAR2. Checked before the
                // attached-device list (our own address wins over
                // a same-addressed tap device — silicon answers
                // its own address in hardware). Harness-driven
                // via i2c_slave_address (no guest START involved:
                // the guest IS the slave here).
                if found.is_none() && self.slave_address_match(sys, addr, is_read) {
                    return;
                }

                if let Some(idx) = found {
                    self.active_device = Some(idx);
                    // START event with the matched 7-bit address at
                    // bits 14:8 (consumers demux multi-slave buses
                    // by it; legacy consumers test bits 31:30 only).
                    crate::system::i2c_tap_push_event(
                        &self.name,
                        (1 << 31) | (1 << 30) | (((addr & 0x7F) as u32) << 8),
                    );
                    self.devices[idx].device.borrow_mut().reset();
                    // PEC covers the address byte too (silicon
                    // includes ADDR+R/W in the CRC when ENPEC set).
                    if self.cr1 & (1 << 5) != 0 {
                        self.pec_feed(value as u8);
                    }
                    if is10_header && !is_read {
                        // 10-bit write header ACK: ADD10 only (ADDR
                        // follows the low byte); stay in StartSent so
                        // the next DR write is consumed as that byte.
                        // PEC covers the low byte too when ENPEC: it is
                        // fed at consumption time below via pec_feed in
                        // the pending arm (header already fed here).
                        self.sr1 = SR1_ADD10;
                        self.sr2 = SR2_MSL | SR2_BUSY | SR2_TRA;
                        self.addr10_low_pending = true;
                        self.state = I2cState::StartSent;
                        self.fire_interrupts(sys);
                        return;
                    }
                    // Read headers also latch ADD10 (cleared with ADDR
                    // by the SR1->SR2 sequence at activation).
                    self.sr1 = SR1_ADDR | if is10_header { SR1_ADD10 } else { 0 };
                    // TRA (SR2 bit 2) selects the HAL EV dispatch
                    // branch: transmitter for writes, receiver for
                    // reads. Without it the HAL takes the receiver
                    // branch for a write transfer and stalls.
                    self.sr2 = SR2_MSL | SR2_BUSY | (if is_read { 0 } else { SR2_TRA });
                    if is_read {
                        // Tapped slave (JS-visible device): the
                        // master is about to clock bytes OUT of us.
                        // The tap answers DR reads from its
                        // pre-pushed RX queue (0xFF when empty), but
                        // JS only learns about the read after the
                        // fact — so announce the address phase NOW
                        // with a read-request marker, (1<<30)|addr7,
                        // on the event stream. Bit30-without-bit31
                        // is unambiguous (data bytes are low-8,
                        // START/STOP carry bit31); parseI2c
                        // dispatches onRead on it and the handler's
                        // pushRx fill serves the DR reads that follow
                        // (small step budgets required — fills land
                        // between steps; a cold bus still answers
                        // 0xFF on the very first byte). Non-tap
                        // devices (eeprom/regfile) serve real data
                        // and get no marker.
                        // Clock-stretch: drop stale leftovers from a
                        // previous transaction's chunk fill, announce
                        // the read, and if the queue is still empty
                        // defer the byte (rx_pending) instead of
                        // serving phantom 0xFF — tick() completes it
                        // once the facade fill lands between steps.
                        self.rx_pending = false;
                        if self.devices[idx].name.contains("i2c-tap") {
                            crate::system::i2c_tap_rx_clear_stale(&self.name, addr);
                            crate::system::i2c_tap_push_event(
                                &self.name,
                                (1 << 30) | ((addr & 0x7F) as u32),
                            );
                            if crate::system::i2c_tap_rx_is_empty(&self.name, addr) {
                                self.rx_pending = true;
                            } else {
                                let mut d = self.devices[idx].device.borrow_mut();
                                self.dr = d.read(sys, ()) as u32;
                            }
                        } else {
                            let mut d = self.devices[idx].device.borrow_mut();
                            self.dr = d.read(sys, ()) as u32;
                        }
                    }
                    // WB/new-style master flow (RM0434 master
                    // transmitter/receiver flowcharts): TXIS/TXE
                    // assert on address ACK, RXNE on the first
                    // received byte — there is NO ADDRCF step in
                    // master mode (ADDRCF clears the slave-mode
                    // ADDR bit; Flipper's polling driver never
                    // writes it and stalls forever against an
                    // ADDRCF-gated TXE). Go straight to Active with
                    // the buffer flags posted (prefetch above has
                    // already loaded DR / set rx_pending); a guest
                    // ADDRCF write afterwards is a harmless no-op
                    // (activate_addr keeps Active). F4 flow keeps
                    // the SR2-read ADDR-clear sequence (AddrSent).
                    if self.wb_layout {
                        if is_read {
                            if !self.rx_pending && !self.rx_dma_en() { self.sr1 |= SR1_RXNE; }
                        } else {
                            self.sr1 |= SR1_TXE;
                        }
                        self.state = I2cState::Active { is_read };
                    } else {
                        // Silicon: the shift register empties as ADDR
                        // sets on ACK, so TxE (write) / first-byte RxNE
                        // (read, unless a tap byte is clock-stretched
                        // pending) coexist with ADDR in the same SR1
                        // capture. SPL-style combined-event checks
                        // (SR1|SR2 snapshot vs ADDR+buf+MSL+BUSY+TRA
                        // mask) can never pass if the buf flag waits
                        // for the SR2-read activation below, which is
                        // the very read that clears ADDR (iNav F405
                        // I2C state machine mask 0x70082 timed out
                        // forever). activate_addr re-asserts both.
                        if is_read {
                            if !self.rx_pending && !self.rx_dma_en() { self.sr1 |= SR1_RXNE; }
                        } else {
                            self.sr1 |= SR1_TXE;
                        }
                        self.state = I2cState::AddrSent { is_read };
                    }
                } else {
                    // No ACK: AF (acknowledge failure, SR1 bit 10)
                    // latches — ARLO (bit 9) is arbitration loss
                    // only (see the armed-loss path above).
                    self.sr1 = SR1_AF;
                    self.sr2 = SR2_MSL | SR2_BUSY | (if is_read { 0 } else { SR2_TRA });
                    self.state = I2cState::Idle;
                }
                self.fire_interrupts(sys);
            }
            I2cState::Active { .. } | I2cState::AddrSent { .. } | I2cState::Idle => {
                // Slave-transmitter DR write: the guest stages the
                // next byte FOR the external master (drained by
                // slave_read). TXE clears while staged bytes wait
                // (silicon: DR full); BTF clears once the harness
                // takes one. No-op when not addressed as slave
                // (a master-mode DR write below owns that path —
                // the two never overlap: slave_active is only set
                // by slave_address_match, never by master flow).
                // NOTE: match AddrSent too — the guest stages the
                // first byte right after ADDR, before the SR1→SR2
                // clear sequence moves AddrSent→Active (silicon
                // double-buffers exactly this early byte). Match
                // Idle too — the guest may stage BEFORE the master
                // addresses (pre-loaded DR, silicon holds it for
                // the first read); the address phase preserves it
                // (slave_tx is never cleared on address). But an
                // Idle DR write with NO slave addressing at all is
                // meaningless (master never STARTed) — silicon
                // ignores it, so return before the master path
                // below (which would latch TXE and break the
                // periph_test SR1==0-after-reset check).
                if self.slave_active == Some(true) {
                    self.slave_tx.push_back(value as u8);
                    self.sr1 &= !SR1_TXE; // TXE: staged, DR full
                    self.sr1 &= !SR1_BTF; // BTF: bytes waiting
                    self.fire_interrupts(sys);
                    return;
                }
                if matches!(self.state, I2cState::Idle) {
                    return; // unaddressed Idle DR write: ignored
                }
                // General-call broadcast: no device, bytes sink
                // (firmware observes GENCALL in SR2, not data).
                if self.smbus_gencall {
                    if self.cr1 & (1 << 5) != 0 {
                        self.pec_feed(value as u8);
                    }
                    self.sr1 = (self.sr1 | SR1_TXE) & !SR1_BTF;
                    self.btf_lag = true;
                    self.fire_interrupts(sys);
                    return;
                }
                if let Some(idx) = self.active_device {
                    let mut d = self.devices[idx].device.borrow_mut();
                    d.write(sys, (), value as u8);
                }
                // PEC transmit path: ENPEC feeds every data byte;
                // firmware sends the PEC itself via CR1 PEC bit 12
                // (PEC transfer request) — the byte written IS the
                // accumulated CRC, so feed-then-compare trivially
                // holds; the observable is pec_acc + no PECERR.
                if self.cr1 & (1 << 5) != 0 {
                    self.pec_feed(value as u8);
                }
                // TXE: DR accepted the byte (it moved to the shift
                // register). BTF lags a peripheral tick (byte-time,
                // tick() TX arm): posting both atomically let
                // BTF-first IRQ handlers (Crazyflie i2cdrv: BTF branch
                // tested before TXE) complete a write transfer after
                // the register-pointer byte and never send the
                // payload. A fresh DR write clears BTF again (byte
                // queued behind the shift byte) and re-arms the lag.
                self.sr1 = (self.sr1 | SR1_TXE) & !SR1_BTF;
                self.btf_lag = true;
                self.fire_interrupts(sys);
            }
            _ => {}
        }
    }

    // ── WB55/new-style register layer ──────────────────────────────────
    // Guest seats (stm32wb55xx.svd I2C): CR1@0x00 (PE@0, TXIE@1, RXIE@2,
    // ADDRIE@3, NACKIE@4, STOPIE@5, TCIE@6, ERRIE@7, DNF@8-11, ANFOFF@12,
    // TXDMAEN@14, RXDMAEN@15, SBC@16, NOSTRETCH@17, WUPEN@18, GCEN@19,
    // SMBHEN@20, SMBDEN@21, ALERTEN@22, PECEN@23), CR2@0x04 (SADD@0-9,
    // RD_WRN@10, ADD10@11, HEAD10R@12, START@13, STOP@14, NACK@15,
    // NBYTES@16-23, RELOAD@24, AUTOEND@25, PECBYTE@26), OAR1@0x08
    // (OA1@0-9, OA1MODE@10, OA1EN@15), OAR2@0x0C (OA2@1-7, OA2MSK@8-10,
    // OA2EN@15), TIMINGR@0x10, TIMEOUTR@0x14, ISR@0x18 (TXE@0, TXIS@1,
    // RXNE@2, ADDR@3, NACKF@4, STOPF@5, TC@6, TCR@7, BERR@8, ARLO@9,
    // OVR@10, PECERR@11, TIMEOUT@12, ALERT@13, BUSY@15, DIR@16,
    // ADDCODE@17-23), ICR@0x1C (w1c incl. ADDRCF@3), PECR@0x20,
    // RXDR@0x24, TXDR@0x28. F746 I2C shares this map byte-for-byte.

    fn wb_isr(&self) -> u32 {
        let mut v = 0u32;
        if self.sr1 & SR1_TXE != 0 { v |= (1 << 0) | (1 << 1); } // TXE|TXIS
        if self.sr1 & SR1_RXNE != 0 { v |= 1 << 2; }
        if self.sr1 & SR1_ADDR != 0 { v |= 1 << 3; }
        if self.sr1 & SR1_AF != 0 { v |= 1 << 4; } // NACKF
        if self.wb_stopf { v |= 1 << 5; }
        if self.wb_tc { v |= 1 << 6; }
        if self.wb_tcr { v |= 1 << 7; }
        if self.sr1 & SR1_BERR != 0 { v |= 1 << 8; }
        if self.sr1 & SR1_ARLO != 0 { v |= 1 << 9; }
        if self.sr1 & SR1_OVR != 0 { v |= 1 << 10; }
        if self.sr1 & SR1_PECERR != 0 { v |= 1 << 11; }
        if self.sr1 & SR1_TIMEOUT != 0 { v |= 1 << 12; }
        if self.sr1 & SR1_SMBALERT != 0 { v |= 1 << 13; }
        if self.sr2 & SR2_BUSY != 0 { v |= 1 << 15; }
        if self.sr2 & SR2_TRA != 0 { v |= 1 << 16; } // DIR (master write / slave-read)
        v | (self.wb_addcode << 17)
    }

    fn fire_wb(&mut self, sys: &System) {
        // WB-layout pends are deferred by I2C_IRQ_DELAY instructions
        // (bus time): flags stay instantly visible to polling drivers,
        // but interrupt delivery lands after the waiting thread has
        // registered its wait (NuttX sem race otherwise — see system.rs).
        let _ = sys;
        let isr = self.wb_isr();
        let ie = self.wb_cr1;
        let ev = isr & ((1 << 3) | (1 << 5) | (1 << 6) | (1 << 7)); // ADDR/STOPF/TC/TCR
        let buf = isr & ((1 << 0) | (1 << 1) | (1 << 2)); // TXE/TXIS/RXNE
        let err = isr & ((1 << 8) | (1 << 9) | (1 << 10) | (1 << 11) | (1 << 12) | (1 << 13));
        if ev != 0 && ie & (1 << 6) != 0 {
            crate::system::i2c_defer_irq(self.irq_ev);
        }
        if ev != 0 && (ie & ((1 << 3) | (1 << 5)) != 0) {
            crate::system::i2c_defer_irq(self.irq_ev);
        }
        if buf != 0 && ie & ((1 << 1) | (1 << 2)) != 0 {
            crate::system::i2c_defer_irq(self.irq_ev);
        }
        if err != 0 && ie & (1 << 7) != 0 {
            crate::system::i2c_defer_irq(self.irq_er);
        }
        if isr & (1 << 4) != 0 && ie & (1 << 4) != 0 { // NACKF -> ERR line
            crate::system::i2c_defer_irq(self.irq_er);
        }
    }

    /// One master byte moved (TXDR write / RXDR read accounting):
    /// drain the NBYTES counter; at zero latch TC (or TCR under RELOAD)
    /// and AUTOEND-stop. No-op for unlimited (NBYTES=0) transfers.
    ///
    /// Buffer-flag lifecycle (silicon): TXIS/TXE clear on TXDR write and
    /// RXNE clears on RXDR read, so at TC/TCR neither flag reads set.
    /// Our transfers are synchronous, so TXE re-asserts at once when
    /// more bytes remain (or the transfer is unlimited); at zero it
    /// stays clear through the TC wait. Without this the flags stay
    /// latched and interrupt drivers whose ISR is an else-if chain
    /// (TXIS before TC — NuttX stm32h7) re-enter the TXIS/RXNE branch
    /// with dcnt==0 at transfer-complete, mark BAD_STATE and fail
    /// every transfer with -EIO (PX4 FMUv6x MTD at24c probe, traced;
    /// pin `wb_txis_rxne_clear_at_tc`).
    fn wb_byte_done(&mut self, sys: &System, is_read: bool) {
        let left = if is_read { &mut self.wb_rx_left } else { &mut self.wb_tx_left };
        if *left == u32::MAX {
            if !is_read { self.sr1 |= SR1_TXE; } // unlimited: ready again
            self.fire_interrupts(sys);
            return;
        }
        if *left == 0 { return; }
        *left -= 1;
        if *left == 0 {
            if self.wb_cr2 & (1 << 24) != 0 { // RELOAD
                self.wb_tcr = true;
            } else {
                self.wb_tc = true;
                if self.wb_cr2 & (1 << 25) != 0 { // AUTOEND
                    self.gen_stop();
                    self.wb_stopf = true;
                }
            }
            if is_read { self.sr1 &= !SR1_RXNE; } // TC wait: no byte buffered
            // TX: TXE stays cleared (cleared in the TXDR arm).
        } else if !is_read {
            self.sr1 |= SR1_TXE; // byte shifted out instantly; next ready
        }
        self.fire_interrupts(sys);
    }

    fn wb_read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.wb_cr1,
            0x04 => self.wb_cr2 & !((1 << 13) | (1 << 14)),
            0x08 => self.wb_oar1,
            0x0C => self.wb_oar2,
            0x10 => self.timingr,
            0x14 => self.timeoutr,
            0x18 => self.wb_isr(),
            0x20 => self.pec_acc as u32, // PECR
            0x24 => { // RXDR
                let was_active = matches!(self.state, I2cState::Active { is_read: true } | I2cState::AddrSent { is_read: true });
                let v = self.dr_read(sys);
                if was_active { self.wb_byte_done(sys, true); }
                v
            }
            _ => 0,
        }
    }

    fn wb_write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => { // CR1
                let prev_pe = self.wb_cr1 & 1;
                self.wb_cr1 = value & 0x00FF_DFFF;
                // Mirror shared config into the canonical CR1 seats the
                // engine reads (PE@0, SMBUS@1, ENPEC@5, ENGC@6, ALERT@13).
                let mut c = value & 1;
                if value & (1 << 20) != 0 || value & (1 << 21) != 0 { c |= 1 << 1; }
                if value & (1 << 23) != 0 { c |= 1 << 5; }
                if value & (1 << 19) != 0 { c |= 1 << 6; }
                if value & (1 << 22) != 0 { c |= 1 << 13; }
                self.cr1 = c;
                if prev_pe != 0 && value & 1 == 0 {
                    self.reset();
                    self.wb_cr1 = value & 0x00FF_DFFF;
                    self.cr1 = 0;
                }
                self.fire_interrupts(sys);
            }
            0x04 => { // CR2
                self.wb_cr2 = value & !(1 << 13) & !(1 << 14) | (value & ((1 << 13) | (1 << 14)));
                let sadd = value & 0x3FF;
                let is_read = value & (1 << 10) != 0;
                let nbytes = (value >> 16) & 0xFF;
                let reload = value & (1 << 24) != 0;
                // RELOAD re-arms the counter mid-transfer (guest writes
                // a fresh NBYTES once TCR latched). The rearm fires on
                // ANY START-less CR2 rewrite while TCR is pending —
                // STM32Cube sequential segments rewrite NBYTES+AUTOEND
                // with RELOAD cleared (Flipper gauge driver, traced);
                // the RELOAD bit in the new value only selects
                // TCR-vs-TC at the next completion.
                if (reload || self.wb_tcr) && value & (1 << 13) == 0 {
                    if is_read { self.wb_rx_left = if nbytes == 0 { u32::MAX } else { nbytes }; }
                    else { self.wb_tx_left = if nbytes == 0 { u32::MAX } else { nbytes }; }
                    self.wb_tcr = false;
                    // New segment ready: TXE (write) / RXNE (byte already
                    // prefetched in DR by the refill) assert again.
                    if is_read {
                        if matches!(self.state, I2cState::Active { is_read: true }) && !self.rx_dma_en() { self.sr1 |= SR1_RXNE; }
                    } else if matches!(self.state, I2cState::Active { is_read: false }) {
                        self.sr1 |= SR1_TXE;
                    }
                }
                if value & (1 << 14) != 0 { // STOP
                    // STOPF sets after a STOP generated on a busy bus
                    // (incl. the post-NACK Idle state, where gen_stop
                    // reports "not open" but BUSY was still latched).
                    let was_busy = self.sr2 & SR2_BUSY != 0;
                    if self.gen_stop() || was_busy { self.wb_stopf = true; }
                    self.fire_interrupts(sys);
                }
                if value & (1 << 13) != 0 && self.wb_cr1 & 1 != 0 { // START (PE on)
                    self.gen_start(sys);
                    // 7-bit address = SADD>>1. 10-bit (ADD10@11): the
                    // engine matches 7-bit device addresses; the low
                    // bits are used (documented gap — no 10-bit peer
                    // exists in the device list).
                    let addr7 = if value & (1 << 11) != 0 { (sadd >> 2) & 0x7F } else { (sadd >> 1) & 0x7F };
                    let byte = (addr7 << 1) | if is_read { 1 } else { 0 };
                    self.dr_write(sys, byte);
                    if is_read {
                        self.wb_rx_left = if nbytes == 0 { u32::MAX } else { nbytes };
                    } else {
                        self.wb_tx_left = if nbytes == 0 { u32::MAX } else { nbytes };
                    }
                    self.wb_tc = false;
                    self.wb_tcr = false;
                    // AUTOEND stop generation at the address phase
                    // (RM0433): with AUTOEND set the peripheral
                    // generates STOP by itself when the transfer is
                    // already complete at address match — a NACKed
                    // address (NACKF latched by dr_write above) or an
                    // ACKed address with NBYTES=0 (no data phase).
                    // STOPF then sets and BUSY drops; without this,
                    // HAL_I2C_IsDeviceReady's STOPF wait burns its
                    // full timeout per probed address (OpenMV
                    // omv_i2c_scan: 112 addrs x 100ms). dr_write's
                    // NACK path already idled the state machine, so
                    // gen_stop() may report "not open" — STOPF still
                    // sets: a STOP was generated on a busy bus.
                    let autoend = value & (1 << 25) != 0;
                    let nacked = self.sr1 & SR1_AF != 0;
                    let acked = self.sr1 & SR1_ADDR != 0;
                    if autoend && (nacked || (acked && nbytes == 0)) {
                        self.gen_stop();
                        self.wb_stopf = true;
                    }
                    self.fire_interrupts(sys);
                }
                // START/STOP are self-clearing on readback.
                self.wb_cr2 &= !((1 << 13) | (1 << 14));
            }
            0x08 => { // OAR1: OA1@0-9, OA1MODE@10, OA1EN@15 -> canonical oar1 (addr@7:1)
                self.wb_oar1 = value;
                self.oar1 = if value & (1 << 15) != 0 { ((value & 0x7F) << 1) } else { 0 };
            }
            0x0C => { // OAR2: OA2@1-7, OA2MSK@8-10 (mask unmodeled), OA2EN@15
                self.wb_oar2 = value;
                self.oar2 = (((value >> 1) & 0x7F) << 1) | if value & (1 << 15) != 0 { 1 } else { 0 };
            }
            0x10 => self.timingr = value,
            0x14 => self.timeoutr = value,
            0x18 => { /* ISR read-only */ }
            0x1C => { // ICR w1c
                if value & (1 << 3) != 0 && self.sr1 & SR1_ADDR != 0 { // ADDRCF
                    self.activate_addr();
                    self.wb_addcode = 0;
                }
                if value & (1 << 4) != 0 { self.sr1 &= !SR1_AF; } // NACKCF
                if value & (1 << 5) != 0 { self.wb_stopf = false; } // STOPCF
                if value & (1 << 8) != 0 { self.sr1 &= !SR1_BERR; }
                if value & (1 << 9) != 0 { self.sr1 &= !SR1_ARLO; }
                if value & (1 << 10) != 0 { self.sr1 &= !SR1_OVR; }
                if value & (1 << 11) != 0 { self.sr1 &= !SR1_PECERR; }
                if value & (1 << 12) != 0 { self.sr1 &= !SR1_TIMEOUT; }
                if value & (1 << 13) != 0 { self.sr1 &= !SR1_SMBALERT; }
                self.fire_interrupts(sys);
            }
            0x28 => { // TXDR
                let was = !matches!(self.state, I2cState::Idle);
                let is_slave_tx = self.slave_active == Some(true);
                self.dr_write(sys, value);
                // Silicon clears TXE/TXIS on TXDR write (see wb_byte_done).
                self.sr1 &= !SR1_TXE;
                if was && !is_slave_tx { self.wb_byte_done(sys, false); }
            }
            _ => {}
        }
    }

    /// SMBus special-address match (GCALL 0x00 / ALERT 0x0C / ARP 0x61):
    /// these addresses are answered at the MODEL level (no registered
    /// device needed — silicon answers them in hardware when the matching
    /// enable is set):
    /// - GCALL (general call, 0x00): answered iff ENGC (CR1 bit 6). Sets
    ///   GENCALL (SR2 bit 4) so firmware can tell it from a normal match.
    /// - ALERT response (0x0C): answered iff ALERT (CR1 bit 13, SMBus
    ///   alert). Sets SMBALERT (SR1 bit 15); firmware reads the alerting
    ///   device's address from DR (the model returns the harness-armed
    ///   alert address, default 0x00 = none pending).
    /// - ARP (0x61, bit-shifted 0xC2/0xC3 on the wire): answered iff
    ///   ENARP (CR1 bit 4). Returns HSTS-ready semantics: the transaction
    ///   proceeds and firmware runs the ARP command bytes itself.
    /// Returns true when the address was claimed by special handling.
    fn smbus_special_match(&mut self, sys: &System, addr: u8, is_read: bool) -> bool {
        if addr == 0x00 && self.cr1 & (1 << 6) != 0 {
            // General call: accept, flag GENCALL.
            self.active_device = None;
            self.sr1 = SR1_ADDR;
            self.sr2 = SR2_MSL | SR2_BUSY | (1 << 4) | SR2_TRA; // +GENCALL; broadcast is a write
            self.smbus_gencall = true;
            self.state = I2cState::AddrSent { is_read };
            self.fire_interrupts(sys);
            return true;
        }
        if addr == 0x0C && self.cr1 & (1 << 13) != 0 {
            // Alert Response Address: accept, flag SMBALERT, DR carries
            // the harness-armed alerting address (host-notify source).
            self.active_device = None;
            self.sr1 = SR1_ADDR | SR1_SMBALERT;
            self.sr2 = SR2_MSL | SR2_BUSY | (if is_read { 0 } else { SR2_TRA });
            if is_read {
                self.dr = self.smbus_alert_addr as u32;
            }
            self.state = I2cState::AddrSent { is_read };
            self.fire_interrupts(sys);
            return true;
        }
        if addr == 0x61 && self.cr1 & (1 << 4) != 0 {
            // ARP address: accept; firmware owns the command protocol.
            self.active_device = None;
            self.sr1 = SR1_ADDR;
            self.sr2 = SR2_MSL | SR2_BUSY | (if is_read { 0 } else { SR2_TRA });
            self.state = I2cState::AddrSent { is_read };
            self.fire_interrupts(sys);
            return true;
        }
        false
    }
}

impl Peripheral for I2c {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        if self.wb_layout { return self.wb_read(sys, offset); }
        match offset {
            0x00 => self.cr1,
            0x04 => self.cr2,
            0x08 => self.oar1,
            0x0C => self.oar2,
            0x10 => self.dr_read(sys),
            0x14 => {
                // ADDR or ADD10 observed: arms the SR2-read clear.
                self.sr1_read_with_addr = (self.sr1 & (SR1_ADDR | SR1_ADD10)) != 0;
                self.sr1_read_with_stopf = (self.sr1 & SR1_STOPF) != 0;
                self.sr1
            }
            0x18 => {
                if self.sr1_read_with_addr {
                    self.activate_addr();
                }
                self.fire_interrupts(sys);
                self.sr2
            }
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if self.wb_layout { self.wb_write(sys, offset, value); return; }
        match offset {
            0x00 => {
                // STOPF clear sequence: an SR1 read observing STOPF arms
                // the clear; the next CR1 write completes it (RM0090).
                if self.sr1_read_with_stopf {
                    self.sr1 &= !SR1_STOPF;
                    self.sr1_read_with_stopf = false;
                }
                let prev_start = self.cr1 & (1 << 8);
                let prev_pe = self.cr1 & 1;
                // START/STOP are action bits: a write carrying START or STOP
                // ORs the action into the stored CR1 so config bits (ENPEC,
                // SMBUS, ARP, ENGC, ALERT, ...) survive like silicon (a
                // START write of 0x101 must not clear ENPEC). A plain
                // config write (no START/STOP) replaces CR1 verbatim so
                // firmware CAN clear config bits (write 1 without them).
                // PE-clear and SWRST still take the full-write path below.
                if value & ((1 << 8) | (1 << 9)) != 0 {
                    let keep = self.cr1 & ((1 << 1) | (1 << 4) | (1 << 5) | (1 << 6) | (1 << 13));
                    self.cr1 = value | keep;
                } else {
                    self.cr1 = value;
                }

                if value & (1 << 15) != 0 {
                    self.reset();
                    self.cr1 = value & 1;
                    return;
                }
                if prev_pe != 0 && value & 1 == 0 {
                    self.reset();
                    return;
                }
                // DBGMCU freeze: while halted with this bus's SMBUS-timeout
                // freeze bit set, the bus clock is stopped — START/STOP edge
                // sequencing holds (writes latch CR1 but move no state, raise
                // no flags, push no tap events). Clears on resume with no
                // catch-up (same rule as TIM/WWDG/IWDG).
                if crate::peripherals::dbgmcu::dbgmcu_frozen(sys, &self.name) {
                    self.cr1 &= !((1 << 8) | (1 << 9));
                    return;
                }

                let start = value & (1 << 8);
                let stop = value & (1 << 9);

                if start != 0 && prev_start == 0 {
                    self.gen_start(sys);
                }

                if stop != 0 {
                    self.gen_stop();
                }
            }
            0x04 => {
                let prev_cr2 = self.cr2;
                // CR2 seats (stm32f407.svd): FREQ[5:0], ITERREN@8,
                // ITEVTEN@9, ITBUFEN@10, DMAEN@11, LAST@12. The old
                // 0x07FF mask silently dropped DMAEN+LAST — the RX-DMA
                // ownership arbitration below keys on the live bit.
                self.cr2 = value & 0x1FFF;
                // Level-sensitive IRQ lines: silicon pends the event/
                // buffer/error IRQ whenever flag AND enable are set,
                // regardless of order. The HAL Seq_* IT drivers enable
                // the ITs AFTER generating START (see
                // HAL_I2C_Master_Seq_Transmit_IT), so a flag-first
                // sequence would never IRQ without this re-evaluation
                // (observed: Wire stuck at SB forever, zero EV pends).
                //
                // Idle bus hygiene on the same write: when BUSY is clear
                // (post-STOP tail state) any TXE/RXNE/BTF still set is
                // transfer residue, not live data — the completed HAL
                // flows consumed exactly what they asked for, and the
                // over-pulled prefetch byte must not outlive the
                // transfer. Left set with BUF enabled it re-pends the EV
                // IRQ on every handler return (the dispatcher reads SR2
                // each entry), tail-chaining forever and starving the
                // thread (observed: completed 2-byte read with RXNE
                // residue + BUF on spinning EV with State==READY while
                // requestFrom never returns). Silicon has no such
                // residue (no new byte arrives after STOP/NACK), so
                // drop it here; error flags (AF/BERR/...) are sticky by
                // design and survive this. Mid-transfer (BUSY set) this
                // is inert, so tails that legitimately need the flags
                // (BTF wait with BUF freshly disabled) are unaffected.
                if (self.sr2 & SR2_BUSY) == 0 {
                    self.sr1 &= !(SR1_TXE | SR1_RXNE | SR1_BTF);
                    self.btf_lag = false;
                }
                self.fire_interrupts(sys);
                // Level-line drop: a BUF-disable (CR2 bit10 1->0) with
                // no EVT/ERR flag live deasserts the EV line — a TXE
                // pend latched by the just-sent byte must not survive
                // into a spurious handler entry. Silicon TXE re-asserts
                // a byte-time after the DR write, by which time the
                // handler has usually disabled BUF (Crazyflie i2cdrv
                // disables BUF at TX count==size; the model's instant
                // pend otherwise re-enters the TXE branch, which sends
                // buf[size] garbage into the next register). Re-enable
                // re-pends via the fire above (level re-evaluation).
                let buf_fell = (prev_cr2 >> 10) & 1 == 1 && self.cr2 & (1 << 10) == 0;
                if buf_fell
                    && (self.sr1 & (SR1_SB | SR1_ADDR | SR1_BTF | SR1_STOPF)) == 0
                    && (self.sr1 & (SR1_BERR | SR1_ARLO | SR1_AF | SR1_OVR)) == 0
                {
                    sys.p.nvic.borrow_mut().clear_pending(self.irq_ev);
                }
            }
            0x08 => self.oar1 = value,
            0x0C => self.oar2 = value,
            // SR1 flag clear by software (RM0090: BERR/ARLO/AF/OVR/PECERR/
            // TIMEOUT clear by writing 0; the HAL ER handler does exactly
            // this). Only those error bits are writable — status bits
            // (SB/ADDR/BTF/RXNE/TXE/...) clear by their hardware sequences,
            // never by direct write, so they are preserved here.
            0x14 => {
                self.sr1 &= value | !(SR1_BERR | SR1_ARLO | SR1_AF | SR1_OVR | SR1_PECERR | SR1_TIMEOUT);
                self.fire_interrupts(sys);
            }
            0x10 => self.dr_write(sys, value),
            0x1C => self.ccr = value & 0xFFF,
            0x20 => self.trise = value & 0x3F,
            _ => {}
        }
    }

    fn tick(&mut self, sys: &System) {
        // Land deferred IRQ pends whose bus-time delay has elapsed.
        crate::system::i2c_drain_due_irqs(sys);
        // Classic ER is level-triggered on silicon: a deferred pend
        // whose error flags the guest already cleared (e.g. AF handled
        // in the EV handler) must not land. WB-layout pends keep the
        // drain-verbatim behavior above.
        if !self.wb_layout {
            let iterren = (self.cr2 >> 8) & 1;
            let err_live = self.sr1 & (SR1_BERR | SR1_ARLO | SR1_AF | SR1_OVR);
            if iterren == 0 || err_live == 0 {
                sys.p.nvic.borrow_mut().clear_pending(self.irq_er);
            }
        }
        // Clock-stretch completion: a tap-backed read byte was deferred
        // because the JS fill had not landed at pull time. Once data is
        // queued, complete the byte here (RXNE + the same BTF posture as
        // the site that deferred: POS-addressed reads latch BTF with the
        // byte, BUF-off streaming reads latch it per the DR-refill rule;
        // the lag-BTF emulation below covers the rest).
        if self.rx_pending {
            let in_read = matches!(self.state, I2cState::Active { is_read: true })
                || matches!(self.state, I2cState::AddrSent { is_read: true });
            if in_read {
                if let Some(idx) = self.active_device {
                    if !self.tap_rx_empty(idx) {
                        self.rx_pending = false;
                        let from_addr = matches!(self.state, I2cState::AddrSent { .. });
                        let nb = {
                            let mut d = self.devices[idx].device.borrow_mut();
                            d.read(sys, ()) as u8
                        };
                        // RX DMAEN live: byte lands in DR for the DMA
                        // drain but RXNE/BTF do not post for the CPU
                        // (ownership arbitration, see activate_addr).
                        let post_rx = !self.rx_dma_en();
                        if from_addr {
                            self.dr = nb as u32;
                            if post_rx {
                                self.sr1 |= SR1_RXNE;
                                if self.cr1 & (1 << 11) != 0 {
                                    self.sr1 |= SR1_BTF;
                                }
                            }
                        } else if self.cr1 & (1 << 5) != 0 && self.cr1 & (1 << 12) != 0 {
                            self.cr1 &= !(1 << 12);
                            if nb != self.pec_acc {
                                self.sr1 |= SR1_PECERR;
                            }
                            if post_rx {
                                self.sr1 |= SR1_RXNE;
                                if self.cr2 & (1 << 10) == 0 {
                                    self.sr1 |= SR1_BTF;
                                }
                            }
                        } else {
                            if self.cr1 & (1 << 5) != 0 {
                                self.pec_feed(nb);
                            }
                            self.dr = nb as u32;
                            if post_rx {
                                self.sr1 |= SR1_RXNE;
                                if self.cr2 & (1 << 10) == 0 {
                                    self.sr1 |= SR1_BTF;
                                }
                            }
                        }
                        self.fire_interrupts(sys);
                    }
                }
            }
        }
        // Master-receiver lag BTF: silicon sets BTF once DR holds a byte
        // while the shift register completes the next one (the guest is a
        // byte behind). The model serves bytes instantly, so no lag forms
        // on its own — but HAL flows WAIT on it: a 3-byte IT read parks in
        // its RXNE handler (which handles only >3 and <=1) until BTF
        // arrives. Emulate the lag in virtual time: an unread RXNE held
        // across a peripheral tick means the next byte has "arrived", so
        // latch BTF. Single-byte flows complete inside one step (no tick
        // passes first), so they still observe RXNE-only.
        if matches!(self.state, I2cState::Active { is_read: true })
            && (self.sr1 & SR1_RXNE) != 0
            && (self.sr1 & SR1_BTF) == 0
            && (self.sr2 & SR2_BUSY) != 0
            && !crate::peripherals::dbgmcu::dbgmcu_frozen(sys, &self.name)
        {
            self.sr1 |= SR1_BTF;
            self.fire_interrupts(sys);
        }
        // Master-transmitter lag BTF (TX mirror of the RX arm above):
        // dr_write posted TXE and set btf_lag; one peripheral tick of
        // byte-time later the shift register has drained — post BTF
        // if the transfer is still open. Handler entries inside the
        // same step observed TXE-only snapshots (payload branch
        // reachable); the BTF branch fires from the next step on.
        if self.btf_lag
            && matches!(self.state, I2cState::Active { is_read: false })
            && (self.sr2 & SR2_BUSY) != 0
            && !crate::peripherals::dbgmcu::dbgmcu_frozen(sys, &self.name)
        {
            self.btf_lag = false;
            self.sr1 |= SR1_BTF;
            self.fire_interrupts(sys);
        }
        // SMBus timeout: while SMBUS mode is on (CR1 bit 1), a transaction
        // held in Active with SCL effectively stuck latches TIMEOUT (SR1
        // bit 14). The model has no SCL line to watch, so the harness arms
        // the timeout by holding Active across N ticks with SMBUS set and
        // the freeze-free clock running — after 32 consecutive Active
        // ticks the TIMEOUT bit latches (one-shot per transaction; STOP
        // clears it via reset). Deterministic stand-in for the 25 ms
        // silicon rule; polled firmware observes the same flag.
        if self.cr1 & (1 << 1) != 0
            && matches!(self.state, I2cState::Active { .. })
            && (self.sr2 & SR2_BUSY) != 0
            && !crate::peripherals::dbgmcu::dbgmcu_frozen(sys, &self.name)
        {
            self.smbus_ticks = self.smbus_ticks.wrapping_add(1);
            if self.smbus_ticks == 32 {
                self.sr1 |= SR1_TIMEOUT;
                self.fire_interrupts(sys);
            }
        } else {
            self.smbus_ticks = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ext_devices::i2c_regfile::{I2cRegFile, I2cRegFileConfig};

    const I2C1: u32 = 0x4000_5400;

    fn system_with_regfile() -> std::rc::Rc<crate::system::System> {
        let mut ext = crate::ext_devices::ExtDevices::default();
        ext.i2c_regfiles.push(std::rc::Rc::new(std::cell::RefCell::new(
            I2cRegFile::new(I2cRegFileConfig {
                peripheral: "I2C1".into(),
                address: 0x50,
                size: 16,
                init: vec![0; 16],
                clear_on_read: vec![],
                ptr_bytes: 1,
            }),
        )));
        crate::system::test_system_with(&ext)
    }

    fn w(sys: &std::rc::Rc<crate::system::System>, addr: u32, v: u32) {
        sys.p.write(sys, addr, 4, v);
    }
    fn r(sys: &std::rc::Rc<crate::system::System>, addr: u32) -> u32 {
        sys.p.read(sys, addr, 4)
    }

    /// START -> ADDR(write) -> SR1/SR2 latch -> one data byte, then read
    /// back the running PEC (ENPEC on). Proves the address byte feeds CRC.
    fn write_one(sys: &std::rc::Rc<crate::system::System>, addr_byte: u32, data: u8) {
        w(sys, I2C1, 1 | (1 << 8)); // PE + START
        w(sys, I2C1 + 0x10, addr_byte);
        assert_ne!(r(sys, I2C1 + 0x14) & (1 << 1), 0, "ADDR set");
        let _ = r(sys, I2C1 + 0x14);
        let _ = r(sys, I2C1 + 0x18); // SR2 latch -> Active
        w(sys, I2C1 + 0x10, data as u32);
    }

    #[test]
    fn pec_tx_accumulates_addr_plus_data() {
        let sys = system_with_regfile();
        // ENPEC (bit 5) + SMBUS (bit 1, so timeout logic stays out).
        w(&sys, I2C1, 1 | (1 << 1) | (1 << 5));
        write_one(&sys, 0xA0, 0x5A); // addr 0x50 write + data
        // CRC-8/SMBus over [0xA0, 0x5A], init 0.
        fn crc8(bytes: &[u8]) -> u8 {
            let mut crc = 0u8;
            for &b in bytes {
                crc ^= b;
                for _ in 0..8 {
                    crc = if crc & 0x80 != 0 { (crc << 1) ^ 0x07 } else { crc << 1 };
                }
            }
            crc
        }
        assert_eq!(sys.p.i2c_pec(I2C1), crc8(&[0xA0, 0x5A]), "PEC(addr,data)");
        w(&sys, I2C1, 1 | (1 << 1) | (1 << 5) | (1 << 9)); // STOP (clean)
    }

    #[test]
    fn pec_rx_mismatch_latches_pecerr() {
        let sys = system_with_regfile();
        w(&sys, I2C1, 1 | (1 << 1) | (1 << 5)); // PE + SMBUS + ENPEC
        // Write path first (feeds addr into a *write* txn), then a read
        // txn whose PEC byte we deliberately corrupt via the position bit.
        w(&sys, I2C1, 1 | (1 << 1) | (1 << 5) | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA1); // addr 0x50 read
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 1), 0, "ADDR set (read)");
        let _ = r(&sys, I2C1 + 0x14);
        let _ = r(&sys, I2C1 + 0x18);
        // Position the PEC check, then read one byte: regfile byte 0 is 0,
        // but pec_acc covers [0xA1] only — mismatch is near-certain unless
        // the CRC of [0xA1] happens to equal the data byte (it is 0x7B).
        w(&sys, I2C1, 1 | (1 << 1) | (1 << 5) | (1 << 12)); // PEC position
        let _ = r(&sys, I2C1 + 0x10);
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 12), 0, "PECERR on wrong PEC");
        w(&sys, I2C1, 1 | (1 << 1) | (1 << 5) | (1 << 9)); // STOP (clean)
    }

    /// Silicon SR1 seats (CMSIS: TXE=bit7, RXNE=bit6, BTF=bit2) + TRA in
    /// SR2 on master writes. Guards the 2026-10-06 fix: the model previously
    /// served TXE@6/RXNE@5/BTF@7, which real HAL/Arduino firmware polling
    /// the silicon seats never observes (Wire stalled, manual spins hung).
    #[test]
    fn silicon_flag_seats_and_tra_on_master_write() {
        let sys = system_with_regfile();
        w(&sys, I2C1, 1); // PE
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA0); // addr 0x50 write
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 1), 0, "ADDR set");
        let _ = r(&sys, I2C1 + 0x14);
        let sr2 = r(&sys, I2C1 + 0x18); // SR2 latch -> Active
        assert_ne!(sr2 & (1 << 2), 0, "TRA set on master write");
        // Post-ADDR: TXE (bit7) set, RXNE/BTF clear.
        let sr1 = r(&sys, I2C1 + 0x14);
        assert_ne!(sr1 & (1 << 7), 0, "TXE at bit7 after ADDR clear");
        assert_eq!(sr1 & ((1 << 6) | (1 << 2)), 0, "no RXNE/BTF before first byte");
        // Data write: TXE at once; BTF (bit2) lags a peripheral tick
        // (silicon byte-time: DR→shift posts TXE, shift empty posts
        // BTF). Same-step snapshots see TXE-only; after one tick BTF
        // joins. Stale seats stay clear throughout.
        w(&sys, I2C1 + 0x10, 0x5A);
        let sr1 = r(&sys, I2C1 + 0x14);
        assert_ne!(sr1 & (1 << 7), 0, "TXE at bit7 after data write");
        assert_eq!(sr1 & (1 << 2), 0, "BTF lags a tick behind TXE (silicon byte-time)");
        sys.p.peripherals.iter().for_each(|s| {
            if s.start == I2C1 { s.peripheral.borrow_mut().tick(&sys); }
        });
        let sr1 = r(&sys, I2C1 + 0x14);
        assert_ne!(sr1 & (1 << 2), 0, "BTF at bit2 after one tick");
        assert_eq!(sr1 & (1 << 6), 0, "bit6 is RXNE seat: clear on TX path");
        assert_eq!(sr1 & (1 << 5), 0, "bit5 reserved: never set");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP (clean)
    }

    /// Crazyflie i2cdrv TX sequencing (cf2 guest, hunt-6 A2 follow-up):
    /// the EV ISR tests BTF before TXE in its event decode, so the
    /// payload byte is sent only if the SR1 snapshot taken at the
    /// TXE event after the register-pointer byte shows BTF=0 (silicon:
    /// pointer still in the shift register). Atomic TXE|BTF posting
    /// made the BTF branch complete the transfer after the pointer
    /// byte — payload never sent, config writes silently lost
    /// (gyro self-test measured -100% forever, EEPROM format failed).
    #[test]
    fn tx_btf_lags_txe_so_btf_first_isr_sends_payload() {
        let sys = system_with_regfile();
        w(&sys, I2C1, 1); // PE
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA0); // addr 0x50 write
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 1), 0, "ADDR set");
        let _ = r(&sys, I2C1 + 0x14);
        let _ = r(&sys, I2C1 + 0x18); // SR2 latch -> Active
        // TXE event #1 (posted at ACK): pointer byte goes out.
        let sr1 = r(&sys, I2C1 + 0x14);
        assert_ne!(sr1 & (1 << 7), 0, "TXE for pointer byte");
        assert_eq!(sr1 & (1 << 2), 0, "no BTF before pointer byte");
        w(&sys, I2C1 + 0x10, 0x05); // register pointer
        // TXE event #2: snapshot must show TXE=1 with BTF=0 — the
        // BTF-first branch must NOT fire here or payload is lost.
        let sr1 = r(&sys, I2C1 + 0x14);
        assert_ne!(sr1 & (1 << 7), 0, "TXE for payload byte");
        assert_eq!(sr1 & (1 << 2), 0, "BTF lags: payload branch reachable");
        w(&sys, I2C1 + 0x10, 0xAB); // payload
        // Completion: same-step snapshot still TXE-only; BTF posts
        // one peripheral tick (byte-time) later.
        let sr1 = r(&sys, I2C1 + 0x14);
        assert_eq!(sr1 & (1 << 2), 0, "no BTF in the payload's own step");
        sys.p.peripherals.iter().for_each(|s| {
            if s.start == I2C1 { s.peripheral.borrow_mut().tick(&sys); }
        });
        let sr1 = r(&sys, I2C1 + 0x14);
        assert_ne!(sr1 & (1 << 2), 0, "BTF after one tick");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP
        // Read back reg 0x05 over the bus: payload landed.
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA0); // addr write
        let _ = r(&sys, I2C1 + 0x14);
        let _ = r(&sys, I2C1 + 0x18);
        w(&sys, I2C1 + 0x10, 0x05); // pointer = 5
        w(&sys, I2C1, 1 | (1 << 8)); // repeated START
        w(&sys, I2C1 + 0x10, 0xA1); // addr read
        let _ = r(&sys, I2C1 + 0x14);
        let _ = r(&sys, I2C1 + 0x18);
        assert_eq!(r(&sys, I2C1 + 0x10) & 0xFF, 0xAB, "payload byte landed at reg 5");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP
    }

    /// BUF-disable drops a TXE-only EV pend (level-line semantics):
    /// Crazyflie's i2cdrv disables I2C_IT_BUF in its TXE handler when
    /// the byte count completes; silicon TXE re-asserts a byte-time
    /// after the DR write, i.e. after the disable, so no spurious
    /// entry occurs. The model's instant TXE pend at the DR write
    /// otherwise survives the disable and re-enters the TXE branch,
    /// which sends buf[size] garbage into the next register.
    #[test]
    fn buf_disable_drops_txe_only_ev_pend() {
        let sys = system_with_regfile();
        let ev_pending = |sys: &std::rc::Rc<crate::system::System>| sys.p.nvic.borrow().irq_pending(31);
        w(&sys, I2C1, 1); // PE
        w(&sys, I2C1 + 0x04, (1 << 10) | (1 << 9)); // CR2: BUF+EVT enable
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA0); // addr 0x50 write
        let _ = r(&sys, I2C1 + 0x14);
        let _ = r(&sys, I2C1 + 0x18); // activate
        assert!(ev_pending(&sys), "TXE pended EV at ACK");
        sys.p.nvic.borrow_mut().clear_pending(31); // handler entry consumes it
        w(&sys, I2C1 + 0x10, 0x05); // pointer byte -> TXE re-pends
        assert!(ev_pending(&sys), "TXE pended EV after pointer byte");
        sys.p.nvic.borrow_mut().clear_pending(31); // TXE handler entry
        w(&sys, I2C1 + 0x10, 0xAB); // payload byte -> TXE re-pends instantly
        assert!(ev_pending(&sys), "TXE re-pended at payload DR write");
        // Handler finishes the count and disables BUF (EVT stays on):
        // level line drops, pend must clear (no EVT/ERR flag live).
        w(&sys, I2C1 + 0x04, 1 << 9);
        assert!(!ev_pending(&sys), "BUF disable dropped the TXE-only pend");
        // Re-enabling BUF re-pends level-wise (TXE flag still set).
        w(&sys, I2C1 + 0x04, (1 << 10) | (1 << 9));
        assert!(ev_pending(&sys), "BUF re-enable re-pends level-wise");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP (clean)
    }

    /// Combined-event snapshot at address ACK (silicon): the shift
    /// register empties as ADDR sets, so TxE (write) / RxNE (read,
    /// first byte prefetched) coexist with ADDR in the same SR1
    /// capture — SPL-style drivers check `(SR1|SR2<<16) & mask` for
    /// ADDR+TxE+MSL+BUSY+TRA in ONE snapshot (iNav MATEKF405 I2C
    /// state machine: mask 0x70082). Gating TxE/RxNE on the SR2-read
    /// activation made that snapshot unsatisfiable (ADDR clears on
    /// the SR2 read that sets TxE) and the guest timed out forever.
    #[test]
    fn addr_and_buf_flags_coexist_at_ack_for_combined_event_check() {
        // Write direction: ADDR + TxE in the pre-SR2-read capture.
        let sys = system_with_regfile();
        w(&sys, I2C1, 1); // PE
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA0); // addr 0x50 write -> ACK
        let sr1 = r(&sys, I2C1 + 0x14); // capture before SR2 activation
        assert_ne!(sr1 & (1 << 1), 0, "ADDR set at ACK (write)");
        assert_ne!(sr1 & (1 << 7), 0, "TXE already set at ACK (write)");
        let sr2 = r(&sys, I2C1 + 0x18);
        assert_eq!(sr2 & 0x7, 0x7, "MSL+BUSY+TRA with ADDR in combined snapshot (write)");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP (clean)
        // Read direction: ADDR + RxNE in the pre-SR2-read capture.
        let sys = system_with_regfile();
        w(&sys, I2C1, 1); // PE
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA1); // addr 0x50 read -> ACK
        let sr1 = r(&sys, I2C1 + 0x14);
        assert_ne!(sr1 & (1 << 1), 0, "ADDR set at ACK (read)");
        assert_ne!(sr1 & (1 << 6), 0, "RXNE already set at ACK (read)");
        let _ = r(&sys, I2C1 + 0x18);
        w(&sys, I2C1, 1 | (1 << 9)); // STOP (clean)
    }

    /// STOPF (SR1 bit4): set on STOP detection at transaction end;
    /// clears by reading SR1 followed by writing CR1 (RM0090). HAL EV
    /// handlers take their READY/completion transition in the STOPF
    /// case — Pybricks prime IMU init wedged BUSY forever without it
    /// (F4 path never set the bit; only the WB latch existed).
    #[test]
    fn stopf_sets_on_stop_and_clears_by_sr1_cr1_sequence() {
        let sys = system_with_regfile();
        w(&sys, I2C1, 1); // PE
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA0); // addr 0x50 write
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 1), 0, "ADDR set");
        let _ = r(&sys, I2C1 + 0x14);
        let _ = r(&sys, I2C1 + 0x18); // SR2 latch -> Active
        w(&sys, I2C1 + 0x10, 0x5A); // data byte
        assert_eq!(r(&sys, I2C1 + 0x14) & (1 << 4), 0, "no STOPF mid-transaction");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 4), 0, "STOPF set after STOP");
        // SR1 read just happened (arms); CR1 write completes the clear.
        w(&sys, I2C1, 1);
        assert_eq!(r(&sys, I2C1 + 0x14) & (1 << 4), 0, "STOPF cleared by SR1-read + CR1-write");
    }

    /// NACK (AF) followed by STOP must idle the bus: BUSY clears so the
    /// next transfer's BUSY-wait (HAL + bare-metal) can proceed.
    #[test]
    fn stop_after_nack_clears_busy() {
        let sys = system_with_regfile();
        w(&sys, I2C1, 1); // PE
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0x7E); // unregistered addr -> NACK
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 10), 0, "AF latched");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP
        let sr2 = r(&sys, I2C1 + 0x18);
        assert_eq!(sr2 & (1 << 1), 0, "BUSY clear after STOP");
        // Bus usable again immediately.
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA0);
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 1), 0, "ADDR set on retry");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP (clean)
    }

    /// PX4/NuttX bus reset: general-call write (addr 0x00, byte 0x06).
    /// Without ENGC and with no device at 0, silicon latches AF only
    /// (SR1 bit 10) — the GC ACK is optional per slave, so a bus with
    /// no GC-ACKing device NACKs. ERRIE (CR2 bit 8) then pends the ER
    /// IRQ (32). With ENGC set the address matches in hardware
    /// (ADDR + GENCALL, no AF). Pins the PX4 fmu-v3 boot epoch where
    /// this exact transfer pended IRQ32 at ~21.67M instructions.
    #[test]
    fn gencall_addr0_no_engc_latches_af_only_and_pends_er() {
        let sys = system_with_regfile();
        w(&sys, I2C1 + 4, 1 << 8); // CR2 ERRIE
        w(&sys, I2C1, 1); // PE, ENGC clear
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0x00); // general-call address, write
        assert_eq!(r(&sys, I2C1 + 0x14), 1 << 10, "AF only");
        // ER pend is bus-time deferred (AF latches at the 9th SCL on
        // silicon): flag reads back instantly, pend lands after the
        // delay + a tick with the error still live.
        assert!(!sys.p.nvic.borrow().irq_pending(32), "ER pend deferred by bus time");
        let save = crate::system::INSTRUCTION_COUNT.load(std::sync::atomic::Ordering::Relaxed);
        crate::system::INSTRUCTION_COUNT.store(save + 4096, std::sync::atomic::Ordering::Relaxed);
        for s in sys.p.peripherals.iter() {
            if s.start == I2C1 { s.peripheral.borrow_mut().tick(&sys); }
        }
        crate::system::INSTRUCTION_COUNT.store(save, std::sync::atomic::Ordering::Relaxed);
        assert!(sys.p.nvic.borrow().irq_pending(32), "ER pended by ERRIE after bus-time delay");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP

        let sys = system_with_regfile();
        w(&sys, I2C1, 1 | (1 << 6)); // PE + ENGC
        w(&sys, I2C1, 1 | (1 << 6) | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0x00);
        assert_eq!(r(&sys, I2C1 + 0x14), 1 << 1, "ADDR, no AF");
        let _ = r(&sys, I2C1 + 0x14);
        assert_ne!(r(&sys, I2C1 + 0x18) & (1 << 4), 0, "GENCALL in SR2");
        w(&sys, I2C1, 1 | (1 << 6) | (1 << 9)); // STOP
    }

    /// Classic ER level semantics under bus-time deferral: if the guest
    /// clears AF (NACKCF) inside the delay window (the EV-handler shape),
    /// the deferred pend must not land. Fail-pre: instant pend fired at
    /// the AF latch itself (and a defer without the tick recheck would
    /// land spuriously after the clear).
    #[test]
    fn classic_er_deferred_pend_dropped_when_af_cleared_in_window() {
        let sys = system_with_regfile();
        w(&sys, I2C1 + 4, 1 << 8); // CR2 ERRIE
        w(&sys, I2C1, 1); // PE
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0x7e); // absent slave address, write -> AF
        assert_eq!(r(&sys, I2C1 + 0x14), 1 << 10, "AF latched (flag instant)");
        assert!(!sys.p.nvic.borrow().irq_pending(32), "ER not yet pended (bus-time deferral)");
        w(&sys, I2C1 + 0x14, 0); // SR1 write-0 clears AF (guest handles in window)
        let save = crate::system::INSTRUCTION_COUNT.load(std::sync::atomic::Ordering::Relaxed);
        crate::system::INSTRUCTION_COUNT.store(save + 4096, std::sync::atomic::Ordering::Relaxed);
        for s in sys.p.peripherals.iter() {
            if s.start == I2C1 { s.peripheral.borrow_mut().tick(&sys); }
        }
        crate::system::INSTRUCTION_COUNT.store(save, std::sync::atomic::Ordering::Relaxed);
        assert!(!sys.p.nvic.borrow().irq_pending(32), "ER pend dropped: AF cleared in window");
    }

    /// Master read seats: RXNE at bit6 after ADDR clear; BTF joins only
    /// for POS-positioned reads (the HAL 2-byte flow), never for plain
    /// single-byte reads (a spurious BTF would over-read them).
    #[test]
    fn master_read_rxne_seat_and_pos_gated_btf() {
        let sys = system_with_regfile();
        w(&sys, I2C1, 1); // PE
        // Plain read (no POS): RXNE only.
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA1); // addr 0x50 read
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 1), 0, "ADDR set (read)");
        let _ = r(&sys, I2C1 + 0x14);
        let _ = r(&sys, I2C1 + 0x18);
        let sr1 = r(&sys, I2C1 + 0x14);
        assert_ne!(sr1 & (1 << 6), 0, "RXNE at bit6");
        assert_eq!(sr1 & (1 << 2), 0, "no BTF without POS");
        assert_eq!(sr1 & (1 << 7), 0, "no TXE on read path");
        let sr2 = r(&sys, I2C1 + 0x18);
        assert_eq!(sr2 & (1 << 2), 0, "no TRA on master read");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP (clean)
        // POS read: RXNE + BTF together.
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA1);
        let _ = r(&sys, I2C1 + 0x14);
        w(&sys, I2C1, 1 | (1 << 11)); // POS (no START/STOP action bits)
        let _ = r(&sys, I2C1 + 0x14);
        let _ = r(&sys, I2C1 + 0x18);
        let sr1 = r(&sys, I2C1 + 0x14);
        assert_ne!(sr1 & ((1 << 6) | (1 << 2)), 0, "RXNE+BTF with POS");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP (clean)
        crate::system::drain_tap_queues();
    }

    #[test]
    fn arb_loss_aborts_with_arlo_and_no_device() {
        let sys = system_with_regfile();
        w(&sys, I2C1, 1); // PE
        sys.p.i2c_arm_arb_loss(I2C1);
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA0); // address phase loses
        let sr1 = r(&sys, I2C1 + 0x14);
        assert_ne!(sr1 & (1 << 9), 0, "ARLO latched");
        assert_eq!(sr1 & (1 << 1), 0, "no ADDR (no device selected)");
        // One-shot: next transaction proceeds normally.
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0xA0);
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 1), 0, "ADDR set after disarm");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP (clean)
    }

    fn system_with_tap() -> std::rc::Rc<crate::system::System> {
        use crate::ext_devices::i2c_tap::{I2cTap, I2cTapConfig};
        let mut ext = crate::ext_devices::ExtDevices::default();
        ext.i2c_taps.push(std::rc::Rc::new(std::cell::RefCell::new(
            I2cTap::new(I2cTapConfig {
                peripheral: "I2C1".into(),
                address: 0x3C,
            }),
        )));
        crate::system::test_system_with(&ext)
    }

    /// Master READ of a tapped slave pushes a read-request marker,
    /// (1<<30)|addr7, at the address phase; a master WRITE pushes none.
    /// The marker (not a data byte, not START/STOP) is what parseI2c
    /// dispatches onRead on.
    #[test]
    fn tap_read_pushes_request_marker() {
        let sys = system_with_tap();
        // Drain any edge events other parallel tests left on I2C1; assert
        // with contains, never exact equality (shared queue).
        let _ = crate::system::i2c_tap_take_tx("I2C1");
        // Write transaction first: START -> ADDR(W) -> latch -> data.
        w(&sys, I2C1, 1 | (1 << 8)); // PE + START
        w(&sys, I2C1 + 0x10, 0x78); // 0x3C write
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 1), 0, "ADDR set (write)");
        let _ = r(&sys, I2C1 + 0x14);
        let _ = r(&sys, I2C1 + 0x18);
        w(&sys, I2C1 + 0x10, 0xAB); // data byte
        w(&sys, I2C1, 1 | (1 << 9)); // STOP
        let ev = crate::system::i2c_tap_take_tx("I2C1");
        assert!(ev.iter().any(|&v| v == (1 << 31) | (1 << 30) | (0x3C << 8)), "START edge with addr");
        assert!(!ev.iter().any(|&v| (v & 0x4000_0000) != 0 && (v & 0x8000_0000) == 0),
            "no read marker on a write transaction");
        // Read transaction: START -> ADDR(R) -> latch. The marker must be
        // in the queue even though no data byte was ever written.
        w(&sys, I2C1, 1 | (1 << 8)); // PE + START
        w(&sys, I2C1 + 0x10, 0x79); // 0x3C read
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 1), 0, "ADDR set (read)");
        let _ = r(&sys, I2C1 + 0x14);
        let _ = r(&sys, I2C1 + 0x18);
        let ev = crate::system::i2c_tap_take_tx("I2C1");
        assert!(ev.iter().any(|&v| v == (1 << 30) | 0x3C), "read marker");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP the read transaction
        // Prefilled RX serves the DR read that follows a fresh address
        // phase (the match itself pops the head of the RX queue into DR).
        crate::system::i2c_tap_rx_push("I2C1", &[0x42]);
        w(&sys, I2C1, 1 | (1 << 8)); // fresh START
        w(&sys, I2C1 + 0x10, 0x79); // 0x3C read
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 1), 0, "ADDR set (refill)");
        let _ = r(&sys, I2C1 + 0x14);
        let _ = r(&sys, I2C1 + 0x18);
        let got = r(&sys, I2C1 + 0x10); // DR read: the prefilled byte
        assert_eq!(got & 0xFF, 0x42, "prefilled RX byte served");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP (clean)
        crate::system::drain_tap_queues();
    }

    /// drain_tap_queues() clears stale bus events without unregistering
    /// devices (reset hygiene: nothing observed pre-reset leaks through).
    #[test]
    fn drain_tap_queues_clears_stale_events() {
        let sys = system_with_tap();
        let _ = crate::system::i2c_tap_take_tx("I2C1");
        w(&sys, I2C1, 1 | (1 << 8)); // START
        w(&sys, I2C1 + 0x10, 0x78); // 0x3C write — match stages the START event
        assert!(!crate::system::i2c_tap_take_tx("I2C1").is_empty(), "setup staged an event");
        w(&sys, I2C1, 1 | (1 << 8)); // another edge
        crate::system::drain_tap_queues();
        assert!(crate::system::i2c_tap_take_tx("I2C1").is_empty(), "drained");
        w(&sys, I2C1, 1 | (1 << 9)); // STOP (clean)
        crate::system::drain_tap_queues();
    }

    #[test]
    fn smbus_timeout_latches_after_32_active_ticks() {
        let sys = system_with_regfile();
        // SMBUS on (bit 1), no ENPEC needed.
        w(&sys, I2C1, 1 | (1 << 1));
        write_one(&sys, 0xA0, 0x00); // enter Active(write)
        assert_eq!(r(&sys, I2C1 + 0x14) & (1 << 14), 0, "no TIMEOUT yet");
        for _ in 0..31 {
            sys.p.peripherals.iter().for_each(|s| {
                if s.start == I2C1 {
                    s.peripheral.borrow_mut().tick(&sys);
                }
            });
        }
        assert_eq!(r(&sys, I2C1 + 0x14) & (1 << 14), 0, "still clean at 31");
        sys.p.peripherals.iter().for_each(|s| {
            if s.start == I2C1 {
                s.peripheral.borrow_mut().tick(&sys);
            }
        });
        assert_ne!(r(&sys, I2C1 + 0x14) & (1 << 14), 0, "TIMEOUT at 32");
        w(&sys, I2C1, 1 | (1 << 1) | (1 << 9)); // STOP clears via reset
        assert_eq!(r(&sys, I2C1 + 0x14) & (1 << 14), 0, "STOP clears TIMEOUT");
    }
    // ── WB55/new-style layer pins ──────────────────────────────────────

    fn wb_flip(sys: &std::rc::Rc<crate::system::System>) {
        for s in sys.p.peripherals.iter() {
            if let Some(i) = s.peripheral.borrow_mut().as_any_mut().downcast_mut::<I2c>() {
                i.set_wb_layout(true);
                i.set_irqs(30, 31); // WB55 I2C1 EV/ER (SVD)
            }
        }
    }

    fn system_with_regfile_init(init: Vec<u8>) -> std::rc::Rc<crate::system::System> {
        let mut ext = crate::ext_devices::ExtDevices::default();
        ext.i2c_regfiles.push(std::rc::Rc::new(std::cell::RefCell::new(
            I2cRegFile::new(I2cRegFileConfig {
                peripheral: "I2C1".into(),
                address: 0x50,
                size: 16,
                init,
                clear_on_read: vec![],
                ptr_bytes: 1,
            }),
        )));
        crate::system::test_system_with(&ext)
    }

    const WB_CR1: u32 = I2C1;
    const WB_CR2: u32 = I2C1 + 0x04;
    const WB_ISR: u32 = I2C1 + 0x18;
    const WB_ICR: u32 = I2C1 + 0x1C;
    const WB_RXDR: u32 = I2C1 + 0x24;
    const WB_TXDR: u32 = I2C1 + 0x28;

    /// WB master TX: CR2 START+SADD+NBYTES=2+AUTOEND -> ADDR@3, ICR
    /// ADDRCF activates (TXE@0), two TXDR bytes drain the counter ->
    /// TC@6 + STOPF@5, bytes land in the regfile at ptr 0x11 setup.
    #[test]
    fn wb_master_tx_nbytes_autoend() {
        let sys = system_with_regfile_init(vec![0; 16]);
        wb_flip(&sys);
        w(&sys, WB_CR1, 1); // PE
        // pointer=0x10 write txn first (1 byte, manual STOP via CR2)
        w(&sys, WB_CR2, 0xA0 | (1 << 13) | (1 << 16));
        assert_ne!(r(&sys, WB_ISR) & (1 << 3), 0, "ADDR@3 after START");
        w(&sys, WB_ICR, 1 << 3); // ADDRCF -> Active
        assert_ne!(r(&sys, WB_ISR) & 1, 0, "TXE@0 after ADDRCF");
        w(&sys, WB_TXDR, 0x10); // regfile pointer
        assert_ne!(r(&sys, WB_ISR) & (1 << 6), 0, "TC@6 after 1/1 bytes");
        w(&sys, WB_CR2, 1 << 14); // STOP
        assert_ne!(r(&sys, WB_ISR) & (1 << 5), 0, "STOPF@5 after STOP");
        w(&sys, WB_ICR, 1 << 5); // STOPCF
        assert_eq!(r(&sys, WB_ISR) & (1 << 5), 0, "STOPF cleared by ICR");
        // data txn: pointer byte + AB + CD, NBYTES=3 + AUTOEND
        // (the regfile re-arms its pointer phase at each address match)
        w(&sys, WB_CR2, 0xA0 | (1 << 13) | (3 << 16) | (1 << 25));
        w(&sys, WB_ICR, 1 << 3);
        w(&sys, WB_TXDR, 0x10); // pointer byte
        w(&sys, WB_TXDR, 0xAB);
        assert_eq!(r(&sys, WB_ISR) & (1 << 6), 0, "no TC after 2/3 bytes");
        w(&sys, WB_TXDR, 0xCD);
        let isr = r(&sys, WB_ISR);
        // AUTOEND: completion is STOPF only — TC never sets (the STOP
        // generation clears it; RM0455 AUTOEND mode).
        assert_eq!(isr & (1 << 6), 0, "no TC in AUTOEND mode");
        assert_ne!(isr & (1 << 5), 0, "AUTOEND raised STOPF");
        assert_eq!(isr & (1 << 15), 0, "BUSY clear after AUTOEND stop");
        // bytes landed in the regfile at 0x10/0x11: read them back (RX pin below shares this system via a fresh read txn)
        w(&sys, WB_CR2, 0xA0 | (1 << 13) | (1 << 16));
        w(&sys, WB_ICR, 1 << 3);
        w(&sys, WB_TXDR, 0x10); // pointer back to 0x10
        w(&sys, WB_CR2, 0xA1 | (1 << 10) | (1 << 13) | (2 << 16)); // read 2
        w(&sys, WB_ICR, 1 << 3);
        assert_ne!(r(&sys, WB_ISR) & (1 << 2), 0, "RXNE@2 on WB read");
        assert_eq!(r(&sys, WB_RXDR) & 0xFF, 0xAB, "regfile[0x10] landed");
        assert_eq!(r(&sys, WB_RXDR) & 0xFF, 0xCD, "regfile[0x11] landed");
        assert_ne!(r(&sys, WB_ISR) & (1 << 6), 0, "RX TC after NBYTES reads");
    }

    /// Buffer flags clear at TC (silicon): TXIS/TXE clear on TXDR write
    /// and stay clear through the TC wait; RXNE clears on the last RXDR
    /// read. Interrupt drivers with an else-if ISR chain (TXIS before
    /// TC — NuttX stm32h7) otherwise re-enter the TXIS/RXNE branch with
    /// dcnt==0 at transfer-complete, mark BAD_STATE and fail every
    /// transfer (PX4 FMUv6x MTD at24c probe: -5 on every retry).
    #[test]
    fn wb_txis_rxne_clear_at_tc() {
        let mut init = vec![0u8; 16];
        init[0] = 0xAB; init[1] = 0xCD;
        let sys = system_with_regfile_init(init);
        wb_flip(&sys);
        w(&sys, WB_CR1, 1); // PE
        // Software-end write of 2 bytes (no AUTOEND): TC ends it.
        w(&sys, WB_CR2, 0xA0 | (1 << 13) | (2 << 16));
        assert_ne!(r(&sys, WB_ISR) & (1 << 1), 0, "TXIS@1 after ACK");
        w(&sys, WB_TXDR, 0x02); // pointer byte (16-byte regfile: keep clear of the wrap)
        assert_ne!(r(&sys, WB_ISR) & (1 << 1), 0, "TXIS again after 1/2 bytes");
        w(&sys, WB_TXDR, 0x55);
        let isr = r(&sys, WB_ISR);
        assert_ne!(isr & (1 << 6), 0, "TC@6 after 2/2 bytes");
        assert_eq!(isr & (1 << 1), 0, "TXIS clear at TC");
        assert_eq!(isr & 1, 0, "TXE clear at TC");
        // Pointer write (ptr=0), then read of 1 byte.
        w(&sys, WB_CR2, 0xA0 | (1 << 13) | (1 << 16));
        w(&sys, WB_TXDR, 0x00);
        w(&sys, WB_CR2, 0xA1 | (1 << 10) | (1 << 13) | (1 << 16));
        assert_ne!(r(&sys, WB_ISR) & (1 << 2), 0, "RXNE@2 after read ACK");
        assert_eq!(r(&sys, WB_RXDR) & 0xFF, 0xAB, "seeded byte read");
        let isr = r(&sys, WB_ISR);
        assert_ne!(isr & (1 << 6), 0, "RX TC after 1/1 bytes");
        assert_eq!(isr & (1 << 2), 0, "RXNE clear at TC");
        // STOP generation clears TC (silicon): without it the latched TC
        // re-pends the EV IRQ forever (guest ISR re-sends STOP per entry).
        w(&sys, WB_CR2, 1 << 14); // STOP
        let isr = r(&sys, WB_ISR);
        assert_eq!(isr & (1 << 6), 0, "TC clear after STOP");
        assert_ne!(isr & (1 << 5), 0, "STOPF set after STOP");
    }

    /// WB EV IRQ delivery is deferred by bus time: flags (TXIS) read
    /// instantly for polling drivers, but the NVIC pend lands only
    /// after I2C_IRQ_DELAY instructions + a tick drain. Without the
    /// deferral the synchronous model completes the whole transfer
    /// before a semaphore-waiting driver thread registers its wait
    /// (NuttX stm32h7 intstate race — PX4 FMUv6x at24c validation
    /// timed out on every attempt, traced).
    #[test]
    fn wb_irq_pend_deferred_by_bus_time() {
        let sys = system_with_regfile_init(vec![0; 16]);
        wb_flip(&sys);
        w(&sys, WB_CR1, 1 | (1 << 1)); // PE|TXIE
        w(&sys, WB_CR2, 0xA0 | (1 << 13) | (1 << 16)); // START write 1 byte
        assert_ne!(r(&sys, WB_ISR) & (1 << 1), 0, "TXIS flag immediate");
        assert!(!sys.p.nvic.borrow().irq_pending(30), "EV IRQ deferred");
        let save = crate::system::INSTRUCTION_COUNT
            .load(std::sync::atomic::Ordering::Relaxed);
        crate::system::INSTRUCTION_COUNT
            .store(save + 4096, std::sync::atomic::Ordering::Relaxed);
        for s in sys.p.peripherals.iter() {
            if s.start == I2C1 {
                s.peripheral.borrow_mut().tick(&sys);
            }
        }
        assert!(sys.p.nvic.borrow().irq_pending(30), "EV IRQ pended after delay+drain");
        crate::system::INSTRUCTION_COUNT.store(save, std::sync::atomic::Ordering::Relaxed);
    }

    /// WB master + I2cEeprom (24LC64T) round-trip in the exact shape the
    /// NuttX at24c driver uses: one 5-byte write transfer ([addrHi,
    /// addrLo, d0, d1, d2] — the transfer PX4 FMUv6x MTD loops on),
    /// STOP, a 2-byte pointer write, STOP, then a 3-byte read transfer.
    /// Pins data persistence + TC/RXNE flag lifecycle end to end.
    #[test]
    fn wb_eeprom_write_read_roundtrip() {
        use crate::ext_devices::i2c_eeprom::{I2cEeprom, I2cEepromConfig};
        let mut ext = crate::ext_devices::ExtDevices::default();
        ext.i2c_eeproms.push(std::rc::Rc::new(std::cell::RefCell::new(
            I2cEeprom::new(I2cEepromConfig {
                peripheral: "I2C1".into(), address: 0x51, size: 8192,
                content: vec![0xFF; 8192],
            }),
        )));
        let sys = crate::system::test_system_with(&ext);
        wb_flip(&sys);
        w(&sys, WB_CR1, 0xD7); // PE + all ints (NuttX driver mask)
        // Write [0x01, 0x02, 11, 22, 33] to 0x51, software end.
        w(&sys, WB_CR2, 0xA2 | (1 << 13) | (5 << 16));
        for b in [0x01u32, 0x02, 0x11, 0x22, 0x33] { w(&sys, WB_TXDR, b); }
        let isr = r(&sys, WB_ISR);
        assert_ne!(isr & (1 << 6), 0, "TC after 5/5 write bytes");
        assert_eq!(isr & (1 << 1), 0, "TXIS clear at TC");
        w(&sys, WB_CR2, 1 << 14); // STOP
        assert_ne!(r(&sys, WB_ISR) & (1 << 5), 0, "STOPF after STOP");
        w(&sys, WB_ICR, 1 << 5); // STOPCF
        // Pointer write [0x01, 0x02] (separate transfer, like at24c_read).
        w(&sys, WB_CR2, 0xA2 | (1 << 13) | (2 << 16));
        w(&sys, WB_TXDR, 0x01);
        w(&sys, WB_TXDR, 0x02);
        assert_ne!(r(&sys, WB_ISR) & (1 << 6), 0, "TC after pointer write");
        w(&sys, WB_CR2, 1 << 14); // STOP
        w(&sys, WB_ICR, 1 << 5); // STOPCF
        // Read 3 bytes.
        w(&sys, WB_CR2, 0xA3 | (1 << 10) | (1 << 13) | (3 << 16));
        assert_ne!(r(&sys, WB_ISR) & (1 << 2), 0, "RXNE@2 on read");
        assert_eq!(r(&sys, WB_RXDR) & 0xFF, 0x11, "byte0 round-trips");
        assert_eq!(r(&sys, WB_RXDR) & 0xFF, 0x22, "byte1 round-trips");
        assert_eq!(r(&sys, WB_RXDR) & 0xFF, 0x33, "byte2 round-trips");
        let isr = r(&sys, WB_ISR);
        assert_ne!(isr & (1 << 6), 0, "RX TC after 3/3");
        assert_eq!(isr & (1 << 2), 0, "RXNE clear at TC");
        w(&sys, WB_CR2, 1 << 14); // STOP
        assert_ne!(r(&sys, WB_ISR) & (1 << 5), 0, "STOPF after read STOP");
    }

    /// WB master flow per RM0434 flowcharts: TXIS asserts on address
    /// ACK with NO ADDRCF step (ADDRCF clears the slave-mode ADDR
    /// bit only). Flipper's polling gauge driver waits TXIS
    /// directly and never writes ADDRCF — against an ADDRCF-gated
    /// TXE it timed out every transaction ("Device is not
    /// responding" retry loop). RXNE likewise on read ACK.
    #[test]
    fn wb_master_tx_txis_without_addrcf() {
        let sys = system_with_regfile_init(vec![0; 16]);
        wb_flip(&sys);
        w(&sys, WB_CR1, 1); // PE
        // Write txn, NO ADDRCF: TXIS@1 must assert on ACK alone.
        w(&sys, WB_CR2, 0xA0 | (1 << 13) | (1 << 16));
        let isr = r(&sys, WB_ISR);
        assert_ne!(isr & (1 << 1), 0, "TXIS@1 on address ACK (no ADDRCF)");
        assert_ne!(isr & 1, 0, "TXE@0 on address ACK (no ADDRCF)");
        w(&sys, WB_TXDR, 0x10); // pointer byte — accepted in AddrSent->Active flow
        assert_ne!(r(&sys, WB_ISR) & (1 << 6), 0, "TC@6 after 1/1 bytes");
        w(&sys, WB_CR2, 1 << 14); // STOP
        // Read txn, NO ADDRCF: RXNE must assert on ACK alone.
        w(&sys, WB_CR2, 0xA1 | (1 << 10) | (1 << 13) | (1 << 16));
        assert_ne!(r(&sys, WB_ISR) & (1 << 2), 0, "RXNE@2 on read ACK (no ADDRCF)");
        let _ = r(&sys, WB_RXDR);
        assert_ne!(r(&sys, WB_ISR) & (1 << 6), 0, "RX TC after 1/1 reads");
    }

    /// WB RELOAD continuation (Flipper gauge driver, guest-traced):
    /// phase 1 writes the register pointer with RELOAD (TCR latches);
    /// phase 2 rewrites CR2 with a fresh NBYTES + AUTOEND but RELOAD
    /// CLEARED and no START (same transfer, STM32Cube sequential
    /// shape). Silicon rearms the byte counter on the TCR-pending
    /// rewrite — the RELOAD bit in the new value only selects
    /// TCR-vs-TC at the NEXT completion. Against a RELOAD-gated
    /// rearm the counter stays 0, TC/STOPF never fire, and the
    /// driver's STOPF poll burns its timeout ("Device is not
    /// responding" retry on real Flipper core1).
    #[test]
    fn wb_tcr_reload_rearm_without_reload_bit() {
        let sys = system_with_regfile_init(vec![0; 16]);
        wb_flip(&sys);
        w(&sys, WB_CR1, 1); // PE
        // Phase 1: START + NBYTES=1 + RELOAD; ptr byte -> TCR.
        w(&sys, WB_CR2, 0xA0 | (1 << 13) | (1 << 16) | (1 << 24));
        assert_ne!(r(&sys, WB_ISR) & (1 << 1), 0, "TXIS@1 on ACK");
        w(&sys, WB_TXDR, 0x00); // regfile pointer
        let isr = r(&sys, WB_ISR);
        assert_ne!(isr & (1 << 7), 0, "TCR@7 after RELOAD phase");
        assert_eq!(isr & (1 << 6), 0, "no TC in RELOAD phase");
        // Phase 2: CR2 rewrite NBYTES=2 + AUTOEND, RELOAD clear, no START.
        w(&sys, WB_CR2, 0xA0 | (2 << 16) | (1 << 25));
        w(&sys, WB_TXDR, 0x01);
        assert_eq!(r(&sys, WB_ISR) & (1 << 5), 0, "no early STOPF after 1/2 bytes");
        w(&sys, WB_TXDR, 0x02);
        let isr = r(&sys, WB_ISR);
        assert_eq!(isr & (1 << 6), 0, "no TC in AUTOEND mode (rearmed)");
        assert_ne!(isr & (1 << 5), 0, "AUTOEND STOPF@5 after rearmed completion");
        assert_eq!(isr & (1 << 15), 0, "BUSY clear after AUTOEND stop");
        // Bytes landed as data at regs 0/1 (no re-address): read back.
        w(&sys, WB_CR2, 0xA0 | (1 << 13) | (1 << 16) | (1 << 25));
        w(&sys, WB_TXDR, 0x00); // pointer back to 0
        w(&sys, WB_CR2, 0xA1 | (1 << 10) | (1 << 13) | (2 << 16));
        assert_eq!(r(&sys, WB_RXDR) & 0xFF, 0x01, "regfile[0] holds phase-2 byte 1");
        assert_eq!(r(&sys, WB_RXDR) & 0xFF, 0x02, "regfile[1] holds phase-2 byte 2");
    }

    /// WB RX from a seeded regfile + NACKF on an unmapped address.
    #[test]
    fn wb_master_rx_and_nackf() {
        let mut init = vec![0u8; 16];
        init[0] = 0xBE;
        init[1] = 0xEF;
        let sys = system_with_regfile_init(init);
        wb_flip(&sys);
        w(&sys, WB_CR1, 1);
        w(&sys, WB_CR2, 0xA1 | (1 << 10) | (1 << 13) | (2 << 16));
        assert_ne!(r(&sys, WB_ISR) & (1 << 3), 0, "ADDR@3 read txn");
        w(&sys, WB_ICR, 1 << 3);
        assert_eq!(r(&sys, WB_RXDR) & 0xFF, 0xBE, "first seeded byte");
        assert_eq!(r(&sys, WB_RXDR) & 0xFF, 0xEF, "second seeded byte");
        // invalid address 0x51: NACKF@4, ICR NACKCF clears
        w(&sys, WB_CR2, 1 << 14); // STOP prior txn leftovers
        w(&sys, WB_CR2, 0xA2 | (1 << 13) | (1 << 16)); // 0x51 write
        assert_ne!(r(&sys, WB_ISR) & (1 << 4), 0, "NACKF@4 on invalid address");
        w(&sys, WB_ICR, 1 << 4);
        assert_eq!(r(&sys, WB_ISR) & (1 << 4), 0, "NACKF cleared by ICR");
    }

    /// WB AUTOEND at the address phase (RM0433): a NACKed address or
    /// an ACKed address with NBYTES=0 generates STOP by itself —
    /// STOPF@5 sets and BUSY@15 drops without any TXDR traffic.
    /// HAL_I2C_IsDeviceReady polls exactly this pair after START;
    /// OpenMV's omv_i2c_scan probes 112 addresses this way (each
    /// burned its full 100ms timeout before this fix).
    #[test]
    fn wb_autoend_stop_at_address_phase() {
        let sys = system_with_regfile_init(vec![0u8; 16]); // device @0x50
        wb_flip(&sys);
        w(&sys, WB_CR1, 1); // PE
        // NACK + AUTOEND (0x51 unmapped, NBYTES=0): STOPF + BUSY drop.
        w(&sys, WB_CR2, 0xA2 | (1 << 13) | (1 << 25));
        let isr = r(&sys, WB_ISR);
        assert_ne!(isr & (1 << 4), 0, "NACKF@4 on unmapped AUTOEND probe");
        assert_ne!(isr & (1 << 5), 0, "AUTOEND STOPF@5 after NACK");
        assert_eq!(isr & (1 << 15), 0, "BUSY clear after AUTOEND stop (NACK)");
        w(&sys, WB_ICR, (1 << 4) | (1 << 5)); // NACKCF|STOPCF
        assert_eq!(r(&sys, WB_ISR) & 0x30, 0, "NACKF/STOPF cleared by ICR");
        // ACK + NBYTES=0 + AUTOEND (0x50 present): STOPF, no NACKF.
        w(&sys, WB_CR2, 0xA0 | (1 << 13) | (1 << 25));
        let isr = r(&sys, WB_ISR);
        assert_eq!(isr & (1 << 4), 0, "no NACKF on ACKed probe");
        assert_ne!(isr & (1 << 5), 0, "AUTOEND STOPF@5 after ACK+NBYTES0");
        assert_eq!(isr & (1 << 15), 0, "BUSY clear after AUTOEND stop (ACK)");
        w(&sys, WB_ICR, 1 << 5); // STOPCF
        // No AUTOEND + NACK: no STOPF, BUSY stays; explicit STOP sets it.
        w(&sys, WB_CR2, 0xA2 | (1 << 13));
        let isr = r(&sys, WB_ISR);
        assert_ne!(isr & (1 << 4), 0, "NACKF@4 without AUTOEND");
        assert_eq!(isr & (1 << 5), 0, "no STOPF without AUTOEND");
        assert_ne!(isr & (1 << 15), 0, "BUSY held without AUTOEND");
        w(&sys, WB_CR2, 1 << 14); // STOP
        let isr = r(&sys, WB_ISR);
        assert_ne!(isr & (1 << 5), 0, "STOPF@5 after explicit STOP post-NACK");
        assert_eq!(isr & (1 << 15), 0, "BUSY clear after explicit STOP");
    }

    /// WB slave mode falls out of the shared engine: OAR1 (OA1EN@15,
    /// OA1@0-6) match -> ISR ADDR@3 + ADDCODE, ADDRCF activates, RXDR
    /// drains harness bytes.
    #[test]
    fn wb_slave_rx_via_oar1() {
        let sys = system_with_regfile();
        wb_flip(&sys);
        w(&sys, I2C1 + 0x08, (1 << 15) | 0x30); // OAR1: EN + 0x30
        w(&sys, WB_CR1, 1); // PE
        assert!(sys.p.i2c_slave_address(&sys, I2C1, 0x30, false), "WB OAR1 match");
        let isr = r(&sys, WB_ISR);
        assert_ne!(isr & (1 << 3), 0, "ADDR@3 slave");
        assert_eq!((isr >> 17) & 0x7F, 0x30 << 1, "ADDCODE[7:1] carries own addr");
        w(&sys, WB_ICR, 1 << 3); // ADDRCF
        sys.p.i2c_slave_write(&sys, I2C1, 0x77);
        assert_eq!(r(&sys, WB_RXDR) & 0xFF, 0x77, "slave byte via RXDR");
    }

    /// SVD-content detection for the whole WB-layout hook (mod.rs
    /// from_svd): WB55 flips RCC/I2C/RNG/EXTI; F407 flips none; F746
    /// flips I2C (new-style TIMINGR+ISR map, incl. I2C4 95/96) but not
    /// RCC/RNG/EXTI (no APB1ENR1, no IPCC, F4 EXTI seats).
    #[test]
    fn wb_layout_detection_from_svd_all() {
        fn flags(svd: &str, base: u32) -> (bool, Option<(i32, i32)>) {
            let p = crate::peripherals::Peripherals::from_svd(
                svd,
                crate::system::dummy_gpio(),
                &crate::ext_devices::ExtDevices::default(),
            );
            let slot = p.peripherals.iter().find(|s| s.start == base);
            let slot = match slot { Some(s) => s, None => return (false, None) };
            let mut b = slot.peripheral.borrow_mut();
            let any = b.as_any_mut();
            if let Some(r) = any.downcast_mut::<crate::peripherals::rcc::Rcc>() {
                return (r.wb_layout(), None);
            }
            if let Some(i) = any.downcast_mut::<I2c>() {
                return (i.wb_layout(), Some(i.irqs()));
            }
            if let Some(g) = any.downcast_mut::<crate::peripherals::rng::Rng>() {
                return (g.wb_layout(), None);
            }
            if let Some(e) = any.downcast_mut::<crate::peripherals::exti::Exti>() {
                return (e.wb_layout(), None);
            }
            (false, None)
        }
        let wb = include_str!("../../../site/vendor/stm32wb55xx.svd");
        let f407 = include_str!("../../../site/vendor/stm32f407.svd");
        let f746 = include_str!("../../../site/vendor/stm32f746.svd");
        // WB55: all four flip.
        assert!(flags(wb, 0x5800_0000).0, "WB RCC flips");
        assert_eq!(flags(wb, 0x4000_5400), (true, Some((30, 31))), "WB I2C1 flips, SVD IRQ pair");
        assert!(flags(wb, 0x5800_1000).0, "WB RNG flips (IPCC present)");
        assert!(flags(wb, 0x5800_0800).0, "WB EXTI flips");
        // F407: none flip (APB1ENR not APB1ENR1, SR1/SR2 I2C, no IPCC).
        assert!(!flags(f407, 0x4002_3800).0, "F407 RCC stays");
        assert_eq!(flags(f407, 0x4000_5400), (false, Some((31, 32))), "F407 I2C stays F4 pair");
        assert!(!flags(f407, 0x5006_0800).0, "F407 RNG stays");
        assert!(!flags(f407, 0x4001_3C00).0, "F407 EXTI stays");
        // F746: I2C (incl. I2C4) flips to new-style; RCC/RNG/EXTI stay.
        assert!(!flags(f746, 0x4002_3800).0, "F746 RCC stays (APB1ENR)");
        assert_eq!(flags(f746, 0x4000_5400), (true, Some((31, 32))), "F746 I2C1 new-style, F7 pair");
        assert_eq!(flags(f746, 0x4000_6000), (true, Some((95, 96))), "F746 I2C4 claims + flips");
        assert!(!flags(f746, 0x5006_0800).0, "F746 RNG stays (no IPCC)");
        assert!(!flags(f746, 0x4001_3C00).0, "F746 EXTI stays");
    }

    /// F746 I2C4 claims a slot (95/96) without disturbing F4 names.
    #[test]
    fn i2c4_claims_f746_pair() {
        let ext = crate::ext_devices::ExtDevices::default();
        let mut boxed = I2c::new("I2C4", &ext).expect("I2C4 claims");
        let i = boxed.as_any_mut().downcast_mut::<I2c>().unwrap();
        assert_eq!(i.irqs(), (95, 96), "F746 I2C4_EV/ER");
        assert!(!i.wb_layout(), "flag off by default");
        assert!(I2c::new("I2C1", &ext).is_some());
    }

}


#[cfg(test)]
mod gap10_tests {
    use super::*;
    use crate::system::test_dummy_system;

    const B: u32 = 0x4000_5400; // I2C1

    fn w(sys: &std::rc::Rc<crate::system::System>, off: u32, v: u32) {
        sys.p.write(sys, B + off, 4, v);
    }
    fn r(sys: &std::rc::Rc<crate::system::System>, off: u32) -> u32 {
        sys.p.read(sys, B + off, 4)
    }

    // Slave-receiver: OAR1 match → ADDR; harness bytes drain in order
    // via guest DR reads (RXNE while pending); STOP releases to idle.
    #[test]
    fn slave_receiver_addrs_and_drains() {
        let sys = test_dummy_system();
        w(&sys, 0x08, (0x42 << 1) as u32); // OAR1 = 0x42
        w(&sys, 0x00, 1); // PE
        assert!(sys.p.i2c_slave_address(&sys, B, 0x42, false), "OAR1 match");
        assert_eq!(sys.p.i2c_slave_status(B), 1, "addressed-receiver");
        assert_ne!(r(&sys, 0x14) & (1 << 1), 0, "ADDR latches");
        let _ = r(&sys, 0x18); // SR1→SR2 clears ADDR (driver sequence)
        sys.p.i2c_slave_write(&sys, B, 0xAA);
        sys.p.i2c_slave_write(&sys, B, 0xBB);
        assert_eq!(sys.p.i2c_slave_status(B), 3, "RX pending");
        assert_eq!(r(&sys, 0x10), 0xAA, "guest drains byte 0");
        assert_eq!(r(&sys, 0x10), 0xBB, "guest drains byte 1");
        sys.p.i2c_slave_stop(B);
        assert_eq!(sys.p.i2c_slave_status(B), 0, "STOP releases");
    }

    // Slave-transmitter: guest stages via DR writes (TXE clears while
    // staged); harness reads pop in order; empty reads 0xFF.
    #[test]
    fn slave_transmitter_stages_and_serves() {
        let sys = test_dummy_system();
        w(&sys, 0x08, (0x42 << 1) as u32);
        w(&sys, 0x00, 1);
        assert!(sys.p.i2c_slave_address(&sys, B, 0x42, true), "OAR1 match read");
        assert_eq!(sys.p.i2c_slave_status(B), 2, "addressed-transmitter");
        let _ = r(&sys, 0x18);
        w(&sys, 0x10, 0x11); // guest stages byte 0
        w(&sys, 0x10, 0x22); // guest stages byte 1
        assert_eq!(sys.p.i2c_slave_read(&sys, B), 0x11, "harness pops staged 0");
        assert_eq!(sys.p.i2c_slave_read(&sys, B), 0x22, "harness pops staged 1");
        assert_eq!(sys.p.i2c_slave_read(&sys, B), 0xFF, "empty reads 0xFF");
        sys.p.i2c_slave_stop(B);
        assert_eq!(sys.p.i2c_slave_status(B), 0, "STOP releases");
    }

    // Non-matching address never addresses; disabled peripheral (PE=0)
    // never answers its own address.
    #[test]
    fn slave_ignores_mismatch_and_pe_clear() {
        let sys = test_dummy_system();
        w(&sys, 0x08, (0x42 << 1) as u32);
        w(&sys, 0x00, 1);
        assert!(!sys.p.i2c_slave_address(&sys, B, 0x43, false), "mismatch ignored");
        assert_eq!(sys.p.i2c_slave_status(B), 0, "still idle");
        w(&sys, 0x00, 0); // PE clear
        assert!(!sys.p.i2c_slave_address(&sys, B, 0x42, false), "PE=0 answers nothing");
        assert_eq!(sys.p.i2c_slave_status(B), 0, "still idle");
    }

    /// RX DMA ownership arbitration (Crazyflie cf2 hunt-6 follow-up):
    /// with CR2.DMAEN (bit11, SVD) set the DMA engine consumes each
    /// RXNE beat in hardware before the CPU EV ISR can re-enter — so
    /// the CPU-visible RXNE/BTF flags must not post while DMAEN is
    /// live, or the EV ISR's ReceiveData branch steals bytes from the
    /// staged DMA transfer (the deferred JS drain then reads shifted/
    /// frozen DR). Fail-pre: CR2 mask 0x07FF drops DMAEN (readback 0)
    /// and RXNE posts at ACK/activate/refill regardless.
    #[test]
    fn rx_dmaen_stores_and_suppresses_cpu_rxne_posting() {
        use crate::ext_devices::i2c_regfile::{I2cRegFile, I2cRegFileConfig};
        let mut ext = crate::ext_devices::ExtDevices::default();
        ext.i2c_regfiles.push(std::rc::Rc::new(std::cell::RefCell::new(
            I2cRegFile::new(I2cRegFileConfig {
                peripheral: "I2C1".into(),
                address: 0x50,
                size: 16,
                init: (0..16u8).map(|i| 0xA0 + i).collect(),
                clear_on_read: vec![],
                ptr_bytes: 1,
            }),
        )));
        let sys = crate::system::test_system_with(&ext);
        let ev_pending = |sys: &std::rc::Rc<crate::system::System>| sys.p.nvic.borrow().irq_pending(31);
        w(&sys, 0x00, 1); // PE
        // CR2: DMAEN(11) + BUF(10) + EVT(9) — the cf2 i2cdrv posture
        // (SPL I2C_DMACmd sets 0x800; SVD DMAEN@11).
        w(&sys, 0x04, (1 << 11) | (1 << 10) | (1 << 9));
        assert_ne!(r(&sys, 0x04) & (1 << 11), 0, "CR2 DMAEN stores (bit11 readback)");
        w(&sys, 0x00, 1 | (1 << 8)); // START
        w(&sys, 0x10, 0xA1); // addr 0x50 read -> ACK, byte0 prefetched
        let sr1 = r(&sys, 0x14);
        assert_ne!(sr1 & (1 << 1), 0, "ADDR set at ACK");
        assert_eq!(sr1 & (1 << 6), 0, "RXNE suppressed at ACK while DMAEN owns RX");
        sys.p.nvic.borrow_mut().clear_pending(31); // ADDR handler entry consumed
        let _ = r(&sys, 0x18); // SR2 latch -> activate
        assert_eq!(r(&sys, 0x14) & (1 << 6), 0, "RXNE still clear after activation");
        assert!(!ev_pending(&sys), "no BUF re-pend under DMAEN (EV ISR must not steal bytes)");
        // A DMA beat (DR read) returns byte0; the refill pull must not
        // re-post RXNE for the CPU while DMAEN is live.
        assert_eq!(r(&sys, 0x10) & 0xFF, 0xA0, "DMA beat reads reg0");
        assert_eq!(r(&sys, 0x14) & (1 << 6), 0, "refill pull does not post RXNE under DMAEN");
        // DMAEN cleared: CPU posting restored (suppression is keyed on
        // the live bit, not a latch).
        w(&sys, 0x04, (1 << 10) | (1 << 9));
        assert_eq!(r(&sys, 0x10) & 0xFF, 0xA1, "CPU read returns reg1");
        assert_ne!(r(&sys, 0x14) & (1 << 6), 0, "RXNE posts again with DMAEN off");
        w(&sys, 0x00, 1 | (1 << 9)); // STOP
    }

    // CubeF4 I2C_TwoBoards_ComPolling is a 10-bit master (0x30F):
    // header-write byte (11110 A9 A8 0 = 0xF6) ACK sets ADD10 (SR1
    // bit3) with ADDR still clear; the low address byte (0x0F) is
    // consumed (ACK -> ADDR), never delivered as data; data bytes
    // then land at the device. Header-read (0xF7) after a restart
    // ACK sets ADDR and the slave transmits.
    #[test]
    fn classic_10bit_header_add10_low_byte_then_data() {
        use crate::ext_devices::i2c_regfile::{I2cRegFile, I2cRegFileConfig};
        use std::rc::Rc;
        let dev = Rc::new(std::cell::RefCell::new(I2cRegFile::new(I2cRegFileConfig {
            peripheral: "I2C1".into(),
            // Header-derived registry key: (0xF6 >> 1) & 0x7F = 0x7B
            // (11110xxR is the reserved 10-bit header prefix range,
            // so no legit 7-bit slave owns this key).
            address: 0x7B,
            size: 32,
            init: vec![0; 32],
            clear_on_read: vec![],
            ptr_bytes: 1,
        })));
        let mut ext = crate::ext_devices::ExtDevices::default();
        ext.i2c_regfiles.push(dev.clone());
        let sys = crate::system::test_system_with(&ext);
        w(&sys, 0x00, 1); // PE on (HAL init order: PE before START)
        w(&sys, 0x00, 1 | (1 << 8)); // START
        w(&sys, 0x10, 0xF6); // 10-bit header write (0x30F)
        let sr1 = r(&sys, 0x14);
        assert_ne!(sr1 & (1 << 3), 0, "ADD10 set on header ACK, SR1={sr1:#X}");
        assert_eq!(sr1 & (1 << 1), 0, "ADDR still clear until low byte, SR1={sr1:#X}");
        let _ = r(&sys, 0x18); // SR1+SR2 sequence clears ADD10
        w(&sys, 0x10, 0x0F); // low address byte
        assert_ne!(r(&sys, 0x14) & (1 << 1), 0, "ADDR set after low byte ACK");
        let _ = r(&sys, 0x18); // activate -> TXE
        w(&sys, 0x10, 0x05); // ptr byte
        w(&sys, 0x10, 0xAB); // data -> regs[5]
        w(&sys, 0x00, 1 | (1 << 9)); // STOP
        {
            let d = dev.borrow();
            assert_eq!(d.get(5), 0xAB, "data landed at ptr 5 (low byte consumed, not delivered)");
            assert_eq!(d.get(0x0F), 0x00, "low byte 0x0F never became a data/ptr byte");
        }
        // Pointer-set write (header + low byte + ptr byte only), the
        // HAL_Mem_Read shape: rewinds the regfile pointer to 5.
        w(&sys, 0x00, 1 | (1 << 8)); // START
        w(&sys, 0x10, 0xF6); // header write
        w(&sys, 0x10, 0x0F); // low byte
        let _ = r(&sys, 0x14);
        let _ = r(&sys, 0x18); // activate
        w(&sys, 0x10, 0x05); // ptr byte
        w(&sys, 0x00, 1 | (1 << 9)); // STOP
        // Read phase: RESTART + header-read -> ADDR -> byte from ptr.
        w(&sys, 0x00, 1 | (1 << 8)); // START
        w(&sys, 0x10, 0xF7); // 10-bit header read
        assert_ne!(r(&sys, 0x14) & (1 << 1), 0, "ADDR set on header-read ACK");
        let _ = r(&sys, 0x18); // activate (prefetched byte0)
        w(&sys, 0x00, 1 | (1 << 9)); // STOP (POS not set; byte already in DR)
        assert_eq!(r(&sys, 0x10) & 0xFF, 0xAB, "slave returns regs[ptr] on header-read");
    }
}
