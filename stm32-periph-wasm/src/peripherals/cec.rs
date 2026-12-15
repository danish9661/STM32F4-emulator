//! CEC (HDMI Consumer Electronics Control) — STM32F746 only in this
//! family set (absent from the F401/F407/F411/F429 SVDs).
//!
//! Registers from the STM32F746 SVD (`site/vendor/stm32f746.svd`,
//! peripheral `CEC` @ 0x40006C00, interrupt `HDMI_CEC` = 94):
//!
//! | offset | name | reset | writable bits |
//! |--------|------|-------|---------------|
//! | 0x00   | CR   | 0     | TXEOM[2], TXSOM[1], CECEN[0] |
//! | 0x04   | CFGR | 0     | SFT[2:0], RXTOL[3], BRESTP[4], BREGEN[5], LBPEGEN[6], BRDNOGEN[7], SFTOP[8], OAR[30:16], LSTN[31] |
//! | 0x08   | TXDR | 0     | TXD[7:0] |
//! | 0x0C   | RXDR | 0     | RXDR[7:0] (read buffer) |
//! | 0x10   | ISR  | 0     | status bits 12..0 (below) |
//! | 0x14   | IER  | 0     | enable bits 12..0 (mirrors ISR) |
//!
//! ISR bits (SVD): 12 TXMISACKERR, 11 TXERR, 10 TXUNDERR (TX-Buffer
//! Underrun), 9 TXEND, 8 TXBR (Tx-Byte Request), 7 ARBLOST,
//! 6 RXMISACKERR, 5 RXLBPE, 4 RXSBPE, 3 RXBRE, 2 RXOVR, 1 RXEND,
//! 0 RXP. Guest clears ISR bits by writing 1 (w1c); RXP additionally
//! clears on RXDR read.
//!
//! Wire engine (tick-driven on the virtual instruction clock):
//! - Timing model: `CEC_INST_PER_MS = 168_000` (the model's virtual
//!   clock at the F746's nominal 168 MHz — the same instruction-count
//!   domain every other tick() model uses). HDMI CEC bit periods
//!   (CEC spec): logical 1 = 2.4 ms total, logical 0 = 1.5 ms,
//!   start bit = 4.5 ms. TX is bit-banged in tick() across those
//!   durations: start bit, 8 data bits (MSB first), EOM bit (value =
//!   TXEOM latched when the byte was loaded), ACK slot (one 0-bit
//!   duration; see limits). TXEND sets only when the final byte's
//!   ACK slot completes — never early (pinned).
//! - TX flow mirrors the HAL contract: load TXDR, set TXEOM if last,
//!   set TXSOM to start. Between bytes (TXEOM=0) TXBR raises and the
//!   engine waits for the next TXDR write. Hardware clears TXSOM /
//!   TXEOM in CR at completion/abort. TXSOM with CECEN=0 is ignored.
//! - RX: harness feed (`cec_feed_frame`) queues a whole frame
//!   (cap `RX_QUEUE_CAP` = 16 bytes, drop-newest + RXOVR past the
//!   cap); tick() delivers one byte per minimum bit period (1.5 ms)
//!   into RXDR with RXP, and RXEND with the last byte. A byte
//!   delivered while RXP is still set latches RXOVR. Bytes fed
//!   while CECEN=0 are dropped (receiver off). CFGR listen/OAR
//!   filtering is stored only (see limits).
//! - Abort: `cec_abort_tx` (harness) latches ARBLOST + TXERR and
//!   clears TXSOM — the arbitration-loss failure path, pinned.
//!
//! Honest limits (each with its reason, no silent gaps):
//! - ACK slot always reads as acknowledged: there is no second CEC
//!   node on the modeled bus, so TXMISACKERR/RXMISACKERR cannot be
//!   produced by a real peer; the harness abort covers the failure
//!   flag path instead. (Broadcast ACK generation, CFGR BRDNOGEN.)
//! - SFT signal-free time, RXTOL/BRESTP/BREGEN/LBPEGEN error-bit
//!   generation and OAR/LSTN receive filtering are stored registers
//!   only: SFT delays bus-free signalling (invisible to a guest that
//!   polls TXEND), error-bit generation needs a bit-level bus the
//!   frame-level feed does not model, and address filtering needs a
//!   peer address space. RX timing errors (SBPE/LBPE/BRE) therefore
//!   never latch from `cec_feed_frame`.
//! - No DMA path (the F746 CEC has none either).

use std::collections::VecDeque;

use crate::system::System;
use super::Peripheral;

/// CEC global IRQ (F746 SVD interrupt `HDMI_CEC`).
pub const CEC_IRQ: i32 = 94;

/// Virtual instructions per millisecond (168 MHz nominal, see doc).
pub const CEC_INST_PER_MS: u64 = 168_000;
/// Start-bit period (4.5 ms, HDMI CEC spec).
pub const CEC_START_TICKS: u64 = CEC_INST_PER_MS * 45 / 10;
/// Logical-1 bit period (2.4 ms, HDMI CEC spec).
pub const CEC_BIT1_TICKS: u64 = CEC_INST_PER_MS * 24 / 10;
/// Logical-0 bit period (1.5 ms, HDMI CEC spec); also the RX
/// byte-delivery cadence and the ACK-slot duration.
pub const CEC_BIT0_TICKS: u64 = CEC_INST_PER_MS * 3 / 2;
/// RX frame queue cap in bytes (drop-newest beyond this, + RXOVR).
pub const RX_QUEUE_CAP: usize = 16;

/// CR writable bits: TXEOM[2] | TXSOM[1] | CECEN[0].
const CR_MASK: u32 = 0x7;
/// CFGR writable bits: LSTN[31] | OAR[30:16] | SFTOP[8] | BRDNOGEN[7] |
/// LBPEGEN[6] | BREGEN[5] | BRESTP[4] | RXTOL[3] | SFT[2:0].
const CFGR_MASK: u32 = 0x8000_0000 | (0x7FFF << 16) | 0x1FF;
/// ISR/IER bits 12..0.
const ISR_MASK: u32 = 0x1FFF;
// ISR bit positions
const ISR_RXP: u32 = 1 << 0;
const ISR_RXEND: u32 = 1 << 1;
const ISR_RXOVR: u32 = 1 << 2;
const ISR_ARBLOST: u32 = 1 << 7;
const ISR_TXBR: u32 = 1 << 8;
const ISR_TXEND: u32 = 1 << 9;
const ISR_TXERR: u32 = 1 << 11;
// CR bit positions
const CR_TXEOM: u32 = 1 << 2;
const CR_TXSOM: u32 = 1 << 1;
const CR_CECEN: u32 = 1 << 0;

#[derive(Clone, Copy, PartialEq)]
enum TxPhase {
    Idle,
    Start,
    Bits,
    EomBit,
    AckBit,
    WaitByte,
}

#[derive(Default)]
pub struct Cec {
    /// This instance's IRQ line (F746 CEC=94, F446 HDMI_CEC=93 via the
    /// mod.rs SVD override, G0 HDMI_CEC=30 per stm32g071xx.h CEC_IRQn).
    irq_num: i32,
    cr: u32,
    cfgr: u32,
    txdr: u32,
    rxdr: u32,
    isr: u32,
    ier: u32,
    // TX engine
    phase: TxPhase,
    tx_shift: u32,
    tx_bits_left: u32,
    tx_eom: bool,
    tx_bit_ticks_left: u64,
    // RX engine
    rx_queue: VecDeque<u8>,
    rx_accum: u64,
    // tick bookkeeping (lazy baseline: first tick sets it, delta 0)
    last_tick: Option<u64>,
}

// TxPhase needs a Default for the derived Default above.
impl Default for TxPhase {
    fn default() -> Self { TxPhase::Idle }
}

impl Cec {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // "CEC" = F746/F7/F0 spelling (94 default; mod.rs override
        // re-seats from the SVD per map, e.g. F0x2 = 30). "HDMI_CEC" =
        // F446/G071 spelling, identical register map (SVD-verified);
        // G0 default 30 (stm32g071xx.h), F446 override sets 93.
        let irq = match name {
            "CEC" => CEC_IRQ,
            "HDMI_CEC" => 30,
            _ => return None,
        };
        Some(Box::new(Self { irq_num: irq, ..Self::default() }))
    }

    /// SVD IRQ override (mod.rs, LPTIM pattern).
    pub fn set_irq(&mut self, irq: i32) { self.irq_num = irq; }

    fn fire(&self, sys: &System) {
        if self.isr & self.ier != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(if self.irq_num != 0 { self.irq_num } else { CEC_IRQ });
        }
    }

    fn bit_ticks(bit: bool) -> u64 {
        if bit { CEC_BIT1_TICKS } else { CEC_BIT0_TICKS }
    }

    /// (Re)arm the engine for one byte: 8 bits MSB-first, then the
    /// EOM bit (value = `eom`), then the ACK slot.
    fn load_byte(&mut self, byte: u8, eom: bool) {
        self.tx_shift = byte as u32;
        self.tx_bits_left = 8;
        self.tx_eom = eom;
        self.phase = TxPhase::Bits;
        self.tx_bit_ticks_left = Cec::bit_ticks(byte & 0x80 != 0);
    }

    fn tx_advance(&mut self, delta: u64, sys: &System) {
        let mut d = delta;
        loop {
            match self.phase {
                TxPhase::Idle | TxPhase::WaitByte => break,
                _ => {
                    if d < self.tx_bit_ticks_left {
                        self.tx_bit_ticks_left -= d;
                        break;
                    }
                    d -= self.tx_bit_ticks_left;
                    match self.phase {
                        TxPhase::Start => {
                            self.load_byte(self.txdr as u8, self.cr & CR_TXEOM != 0);
                        }
                        TxPhase::Bits => {
                            self.tx_shift <<= 1;
                            self.tx_bits_left -= 1;
                            if self.tx_bits_left == 0 {
                                self.phase = TxPhase::EomBit;
                                self.tx_bit_ticks_left = Cec::bit_ticks(self.tx_eom);
                            } else {
                                // After the shift, the next bit to send
                                // (originally bit6, then bit5, ...) sits
                                // at position 7.
                                self.tx_bit_ticks_left =
                                    Cec::bit_ticks(self.tx_shift & 0x80 != 0);
                            }
                        }
                        TxPhase::EomBit => {
                            self.phase = TxPhase::AckBit;
                            self.tx_bit_ticks_left = CEC_BIT0_TICKS;
                        }
                        TxPhase::AckBit => {
                            if self.tx_eom {
                                self.isr |= ISR_TXEND;
                                self.cr &= !(CR_TXSOM | CR_TXEOM);
                                self.phase = TxPhase::Idle;
                                self.fire(sys);
                                break;
                            }
                            self.isr |= ISR_TXBR;
                            self.phase = TxPhase::WaitByte;
                            self.fire(sys);
                            break;
                        }
                        _ => break,
                    }
                }
            }
        }
    }

    fn rx_advance(&mut self, delta: u64, sys: &System) {
        self.rx_accum = self.rx_accum.saturating_add(delta);
        while self.rx_accum >= CEC_BIT0_TICKS {
            match self.rx_queue.pop_front() {
                None => {
                    self.rx_accum = 0;
                    break;
                }
                Some(b) => {
                    self.rx_accum -= CEC_BIT0_TICKS;
                    if self.isr & ISR_RXP != 0 {
                        self.isr |= ISR_RXOVR;
                    }
                    self.rxdr = b as u32;
                    self.isr |= ISR_RXP;
                    if self.rx_queue.is_empty() {
                        self.isr |= ISR_RXEND;
                    }
                    self.fire(sys);
                }
            }
        }
    }

    /// Harness RX feed: queue one frame's bytes for tick-paced
    /// delivery into RXDR. Returns the number of bytes accepted
    /// (0 while CECEN=0). Past `RX_QUEUE_CAP` the newest bytes drop
    /// and RXOVR latches.
    pub fn feed_frame(&mut self, sys: &System, bytes: &[u8]) -> usize {
        if self.cr & CR_CECEN == 0 {
            return 0;
        }
        let mut accepted = 0;
        for &b in bytes {
            if self.rx_queue.len() >= RX_QUEUE_CAP {
                self.isr |= ISR_RXOVR;
                self.fire(sys);
                break;
            }
            self.rx_queue.push_back(b);
            accepted += 1;
        }
        accepted
    }

    /// Harness abort: arbitration lost mid-transmission.
    pub fn abort_tx(&mut self, sys: &System) {
        if self.phase == TxPhase::Idle {
            return;
        }
        self.isr |= ISR_ARBLOST | ISR_TXERR;
        self.cr &= !(CR_TXSOM | CR_TXEOM);
        self.phase = TxPhase::Idle;
        self.fire(sys);
    }
}

impl Peripheral for Cec {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr,
            0x04 => self.cfgr,
            0x08 => self.txdr,
            0x0C => {
                let v = self.rxdr;
                self.isr &= !ISR_RXP; // RXDR read acknowledges the byte
                v
            }
            0x10 => self.isr,
            0x14 => self.ier,
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                self.cr = value & CR_MASK;
                // TXSOM rising with the peripheral enabled starts a
                // transmission from the current TXDR (TXEOM latched
                // when the start bit completes, in load_byte).
                if value & CR_TXSOM != 0 && value & CR_CECEN != 0
                    && self.phase == TxPhase::Idle
                {
                    self.phase = TxPhase::Start;
                    self.tx_bit_ticks_left = CEC_START_TICKS;
                }
            }
            0x04 => self.cfgr = value & CFGR_MASK,
            0x08 => {
                self.txdr = value & 0xFF;
                // Mid-message byte: the engine was waiting for it.
                // Clear TXBR (guest consumed the request) and use
                // the CR.TXEOM the guest programmed alongside.
                if self.phase == TxPhase::WaitByte {
                    self.isr &= !ISR_TXBR;
                    self.load_byte(self.txdr as u8, self.cr & CR_TXEOM != 0);
                }
            }
            // RXDR is a read buffer on silicon; the storage write is
            // kept (lands in the same register the engine fills).
            0x0C => {
                self.rxdr = value & 0xFF;
                self.isr &= !ISR_RXP;
            }
            // ISR bits clear on write-1.
            0x10 => self.isr &= !(value & ISR_MASK),
            0x14 => self.ier = value & ISR_MASK,
            _ => {}
        }
        self.fire(sys);
    }

    fn tick(&mut self, sys: &System) {
        let now = crate::system::instruction_count();
        let base = match self.last_tick {
            None => {
                self.last_tick = Some(now);
                return; // baseline only: no spurious delta from other users of the global clock
            }
            Some(b) => b,
        };
        let delta = now.saturating_sub(base);
        self.last_tick = Some(now);
        if delta == 0 {
            return;
        }
        self.tx_advance(delta, sys);
        self.rx_advance(delta, sys);
    }
}

/// Harness = the CEC peer: feed one received frame (header + data
/// bytes) to the CEC instance on the current system. Returns bytes
/// accepted into the RX queue. Mirrors `can_inject`.
pub fn cec_feed_frame(sys: &System, bytes: &[u8]) -> usize {
    for slot in &sys.p.peripherals {
        if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
            if let Some(c) = b.as_any_mut().downcast_mut::<Cec>() {
                return c.feed_frame(sys, bytes);
            }
        }
    }
    0
}

/// Harness = a bus collision: abort any in-flight CEC transmission
/// (ARBLOST + TXERR latch). Mirrors `can_inject`.
pub fn cec_abort_tx(sys: &System) {
    for slot in &sys.p.peripherals {
        if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
            if let Some(c) = b.as_any_mut().downcast_mut::<Cec>() {
                c.abort_tx(sys);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn adv(c: &mut dyn Peripheral, sys: &System, n: u64) {
        crate::system::INSTRUCTION_COUNT.fetch_add(n, Ordering::Relaxed);
        c.tick(sys);
    }

    #[test]
    fn reset_values_match_f746_svd() {
        let sys = crate::system::test_dummy_system();
        let mut c = Cec::new("CEC").unwrap();
        assert!(c.as_any_mut().downcast_mut::<Cec>().is_some());
        for off in [0x00u32, 0x04, 0x08, 0x0C, 0x10, 0x14] {
            assert_eq!(c.read(&sys, off), 0, "CEC +0x{off:X} reset 0 (SVD resetValue)");
        }
        assert!(Cec::new("CEC1").is_none(), "exact-name claim");
        // "HDMI_CEC" is the F446/G071 SVD peripheral name (identical
        // register map, SVD-verified) — it claims the same model.
        assert!(Cec::new("HDMI_CEC").is_some(), "HDMI_CEC SVD-name claim");
    }

    #[test]
    fn storage_round_trip_and_masks() {
        let sys = crate::system::test_dummy_system();
        let mut c = Cec::new("CEC").unwrap();
        c.write(&sys, 0x00, 0xFFFF_FFFF);
        assert_eq!(c.read(&sys, 0x00), CR_MASK, "CR stores TXEOM|TXSOM|CECEN only");
        c.write(&sys, 0x04, 0xFFFF_FFFF);
        assert_eq!(c.read(&sys, 0x04), CFGR_MASK, "CFGR stores documented fields only");
        // A realistic config: LSTN + OAR=0x12 + SFTOP + SFT=5.
        let v = (1 << 31) | (0x12 << 16) | (1 << 8) | 5;
        c.write(&sys, 0x04, v);
        assert_eq!(c.read(&sys, 0x04), v, "CFGR realistic value round-trips");
        c.write(&sys, 0x08, 0x1AB);
        assert_eq!(c.read(&sys, 0x08), 0xAB, "TXDR is 8-bit");
        c.write(&sys, 0x0C, 0x1CD);
        assert_eq!(c.read(&sys, 0x0C), 0xCD, "RXDR storage is 8-bit");
        c.write(&sys, 0x14, 0xFFFF_FFFF);
        assert_eq!(c.read(&sys, 0x14), ISR_MASK, "IER stores bits 12..0 only");
        // ISR writes clear bits (w1c); with ISR==0 the read stays 0.
        c.write(&sys, 0x10, 0xFFFF_FFFF);
        assert_eq!(c.read(&sys, 0x10), 0, "ISR w1c on a clear register reads 0");
        assert!(!sys.p.nvic.borrow().irq_pending(CEC_IRQ),
            "ISR==0 pends nothing even with IER fully set");
    }

    #[test]
    fn tx_completion_not_before_expected_ticks() {
        let sys = crate::system::test_dummy_system();
        let mut c = Cec::new("CEC").unwrap();
        c.tick(&sys); // baseline
        c.write(&sys, 0x08, 0xFF); // TXDR = all-ones byte
        c.write(&sys, 0x00, CR_CECEN | CR_TXSOM | CR_TXEOM);
        // Expected: start + 8xbit1 + EOM(1) + ACK(0-bit).
        let total = CEC_START_TICKS + 9 * CEC_BIT1_TICKS + CEC_BIT0_TICKS;
        adv(&mut *c, &sys, total - 1);
        assert_eq!(c.read(&sys, 0x10) & ISR_TXEND, 0, "TXEND must not set early");
        adv(&mut *c, &sys, 1);
        assert_ne!(c.read(&sys, 0x10) & ISR_TXEND, 0, "TXEND sets at the exact tick");
        assert_eq!(c.read(&sys, 0x00) & CR_TXSOM, 0, "HW clears TXSOM at completion");
    }

    #[test]
    fn tx_multibyte_raises_txbr_then_txend() {
        let sys = crate::system::test_dummy_system();
        let mut c = Cec::new("CEC").unwrap();
        c.tick(&sys);
        c.write(&sys, 0x08, 0x00); // byte1 all-zero, not last
        c.write(&sys, 0x00, CR_CECEN | CR_TXSOM);
        let first = CEC_START_TICKS + 9 * CEC_BIT0_TICKS + CEC_BIT0_TICKS; // +EOM0 +ACK
        adv(&mut *c, &sys, first);
        assert_ne!(c.read(&sys, 0x10) & ISR_TXBR, 0, "TXBR after non-final byte");
        assert_eq!(c.read(&sys, 0x10) & ISR_TXEND, 0, "no TXEND yet");
        // Guest loads byte2 as final: TXDR write resumes the engine.
        c.write(&sys, 0x00, CR_CECEN | CR_TXSOM | CR_TXEOM);
        c.write(&sys, 0x08, 0xFF);
        adv(&mut *c, &sys, 9 * CEC_BIT1_TICKS + CEC_BIT0_TICKS);
        assert_ne!(c.read(&sys, 0x10) & ISR_TXEND, 0, "TXEND after final byte");
    }

    #[test]
    fn tx_abort_latches_arblost_txerr() {
        let sys = crate::system::test_dummy_system();
        let mut c = Cec::new("CEC").unwrap();
        c.tick(&sys);
        c.write(&sys, 0x08, 0x55);
        c.write(&sys, 0x00, CR_CECEN | CR_TXSOM | CR_TXEOM);
        adv(&mut *c, &sys, CEC_START_TICKS / 2); // mid start-bit
        {
            let me = c.as_any_mut().downcast_mut::<Cec>().unwrap();
            me.abort_tx(&sys);
        }
        let isr = c.read(&sys, 0x10);
        assert_ne!(isr & ISR_ARBLOST, 0, "ARBLOST latched on abort");
        assert_ne!(isr & ISR_TXERR, 0, "TXERR latched on abort");
        adv(&mut *c, &sys, 10_000_000);
        assert_eq!(c.read(&sys, 0x10) & ISR_TXEND, 0, "aborted TX never ends cleanly");
    }

    #[test]
    fn rx_feed_delivers_bytes_rxend_and_overrun() {
        let sys = crate::system::test_dummy_system();
        let mut c = Cec::new("CEC").unwrap();
        c.tick(&sys);
        // Receiver off: feed drops.
        {
            let me = c.as_any_mut().downcast_mut::<Cec>().unwrap();
            assert_eq!(me.feed_frame(&sys, &[0xAB]), 0, "CECEN=0 drops RX");
        }
        c.write(&sys, 0x00, CR_CECEN);
        {
            let me = c.as_any_mut().downcast_mut::<Cec>().unwrap();
            assert_eq!(me.feed_frame(&sys, &[0xAB, 0xCD]), 2, "frame queued");
        }
        adv(&mut *c, &sys, CEC_BIT0_TICKS - 1);
        assert_eq!(c.read(&sys, 0x10) & ISR_RXP, 0, "no byte before a bit period");
        adv(&mut *c, &sys, 1);
        assert_ne!(c.read(&sys, 0x10) & ISR_RXP, 0, "RXP with first byte");
        assert_eq!(c.read(&sys, 0x0C), 0xAB, "first byte in RXDR");
        assert_eq!(c.read(&sys, 0x10) & ISR_RXP, 0, "RXDR read clears RXP");
        adv(&mut *c, &sys, CEC_BIT0_TICKS);
        assert_eq!(c.read(&sys, 0x0C), 0xCD, "second byte in RXDR");
        assert_ne!(c.read(&sys, 0x10) & ISR_RXEND, 0, "RXEND with the last byte");
        // Overflow: queue cap + unread-byte overrun.
        {
            let me = c.as_any_mut().downcast_mut::<Cec>().unwrap();
            let big = [0x11u8; 20];
            assert_eq!(me.feed_frame(&sys, &big), RX_QUEUE_CAP, "cap accepts 16 of 20");
        }
        assert_ne!(c.read(&sys, 0x10) & ISR_RXOVR, 0, "RXOVR latched past the cap");
    }
}
