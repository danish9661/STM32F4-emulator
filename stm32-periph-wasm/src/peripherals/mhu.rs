//! Arm MHU (message handling unit) — STM32N6 HP/HE/SE interconnect.
//!
//! Register contract derived from the AE3 firmware drivers (Alif-style
//! `MHU_driver_initialize`/`MHU_send_message` in both M55 images):
//! two channel pairs, each a sender frame page + a receiver frame page:
//!   pair 0: recv @0x40040000, send @0x40050000  (core <-> SECPU)
//!   pair 1: recv @0x40080000, send @0x40090000  (HP <-> HE)
//! Both cores configure the IDENTICAL base lists, so each page is a
//! per-core view (current_core() selects): a core's sender page pair1
//! talks to the peer's receiver page pair1 and vice versa. Pair 0's
//! peer is the SECPU, whose firmware is not ours to run: the model
//! consumes pair-0 payloads and echoes them back as receiver-pending
//! (the SERVICES heartbeat reply is exactly that echo; see below).
//!
//! Channel frames are 0x20-byte strides; channels 0 and 1 are used.
//! Sender page (bit positions are the LOW bits — the driver tests
//! them via `lsls #31/#30/#29` + BMI/BPL, i.e. original bits 0/1/2):
//!   +0xF88 CTRL (RW storage; bit0 set around a send, cleared on timeout)
//!   +0xF8C STAT (RO bit0 = transmit-ready: 1 while no payload of this
//!         direction is receiver-unconsumed; the driver's send poll)
//!   +0xF90 INT_STAT (RO: bit2 = tx-complete pending; bits0/1 stored
//!         error bits, never set by this model)
//!   +0xF94 INT_CLR (WO: bit n clears stat bit n; sender init writes 7,
//!         the IRQ handler writes 1/2 on the error paths)
//!   +0xF98 INT_EN (RW; sender init bic/orr 7 — bit2 gates the
//!         tx-complete IRQ line)
//!   +0xFA0 CH_STAT (RO bits1:0 = tx-complete per channel; cleared by
//!         the handler's ch+0x14=1 write)
//!   ch+0x00 (RO 0; the send-IRQ handler requires 0 to fire its callback)
//!   ch+0x0C DATA (WO payload — the write IS the doorbell; RO last value)
//!   ch+0x14 ACK (WO bit0 = clear this channel's CH_STAT bit; the
//!         handler writes it BEFORE reading ch+0x18, so it must not
//!         clear the +0x18 pending bit)
//!   ch+0x18 (bit0 = tx-complete pending: HW-set at DATA, guest clears
//!         by writing back bic #1; write-1 is a no-op — send_message
//!         writes 1 pre-send as the arm)
//! Receiver page:
//!   +0xF98 INT_EN (RW; receiver init ORs 4 — bit2 gates the RX IRQ)
//!   +0xFA0 STAT (RO bit0 = ch0 pending, bit1 = ch1 pending)
//!   ch+0x00 DATA (RO payload of the pending message)
//!   ch+0x08 CLEAR (WO any = consume: clears pending + sender-ready)
//!
//! IRQ lines (vector census of both AE3 images, same numbers per core):
//! pair0 RX=37 (MHU_SECPU_<core>_0_RX), TX=38; pair1 RX=41, TX=42.
//! TX pends on the sender core's NVIC, RX on the receiver core's —
//! level semantics like IPCC (evaluate on every state-changing write).
//!
//! SECPU stub: pair-0 DATA written by either core is consumed at once
//! (tx-complete fires, sender-ready stays 1) and echoed into that
//! core's pair-0 receiver page on the SAME channel, pending its RX
//! IRQ37. That is the whole SERVICES heartbeat handshake
//! (SERVICES_synchronize_with_se): the reply payload equals the sent
//! (translated packet-buffer) address, which is what the guest's
//! rx callback matches on. Packet contents are guest RAM — the stub
//! never touches them (status halfword is the guest's own memset 0).

use crate::system::{current_core, System};
use super::Peripheral;

/// Pair 0 (core <-> SECPU) RX IRQ (vector census, both images).
pub const MHU_RX_SE_IRQ: i32 = 37;
/// Pair 0 TX-complete IRQ.
pub const MHU_TX_SE_IRQ: i32 = 38;
/// Pair 1 (HP <-> HE) RX IRQ.
pub const MHU_RX_PEER_IRQ: i32 = 41;
/// Pair 1 TX-complete IRQ.
pub const MHU_TX_PEER_IRQ: i32 = 42;

/// Slot base: the four frame pages span 0x40040000..0x400A0000.
pub const MHU_BASE: u32 = 0x4004_0000;
pub const MHU_END: u32 = 0x400A_0000;

const PAGE_RECV0: u32 = 0x0;
const PAGE_SEND0: u32 = 0x1_0000;
const PAGE_RECV1: u32 = 0x4_0000;
const PAGE_SEND1: u32 = 0x5_0000;

/// One directed channel pair: sender core `from` -> peer (other core,
/// or the SECPU stub for pair 0). dir index = from*2 + pair.
#[derive(Clone, Copy, Default, Debug)]
struct Dir {
    data: [u32; 2],
    /// Receiver-unconsumed payload (pair1 only; pair0 is stub-consumed).
    pending: [bool; 2],
    /// Tx-complete CH_STAT bit (sender +0xFA0 / INT_STAT bit2 source);
    /// cleared by the handler's ch+0x14=1 write.
    tx_stat: [bool; 2],
    /// Tx-complete pending bit read at ch+0x18 bit0; HW-set at DATA,
    /// cleared only by a guest write of 0 there (the bic #1 writeback).
    tx_pend18: [bool; 2],
    sent: u32,
}

#[derive(Debug)]
pub struct Mhu {
    dirs: [Dir; 4],
    /// SECPU echo replies per (core, channel).
    se_data: [[u32; 2]; 2],
    se_pending: [[bool; 2]; 2],
    se_replies: [u32; 2],
    /// Sender-view regs per (core, pair): ctrl at +0xF88.
    send_ctrl: [[u32; 2]; 2],
    send_int_en: [[u32; 2]; 2],
    /// Stored INT_STAT error bits (31/30); never set by this model.
    send_stat_err: [[u32; 2]; 2],
    /// Receiver-view INT_EN (+0xF98) per (core, pair).
    recv_int_en: [[u32; 2]; 2],
}

impl Default for Mhu {
    fn default() -> Self {
        Self {
            dirs: [Dir::default(); 4],
            se_data: [[0; 2]; 2],
            se_pending: [[false; 2]; 2],
            se_replies: [0; 2],
            send_ctrl: [[0; 2]; 2],
            send_int_en: [[0; 2]; 2],
            send_stat_err: [[0; 2]; 2],
            recv_int_en: [[0; 2]; 2],
        }
    }
}

fn dir_idx(from: usize, pair: usize) -> usize { from * 2 + pair }

impl Mhu {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "MHU" || name.starts_with("MHU_") || name.starts_with("MHU") && name.len() > 3 && name[3..].starts_with(|c: char| c.is_ascii_digit()) {
            Some(Box::new(Self::default()))
        } else {
            None
        }
    }

    /// Diagnostic counters: [sent HP->SE, HP->HE, HE->SE, HE->HP,
    /// se_replies HP, se_replies HE].
    pub fn stats(&self) -> [u32; 6] {
        [
            self.dirs[0].sent,
            self.dirs[1].sent,
            self.dirs[2].sent,
            self.dirs[3].sent,
            self.se_replies[0],
            self.se_replies[1],
        ]
    }

    fn evaluate(&self, sys: &System) {
        for core in 0..2usize {
            for pair in 0..2usize {
                let dir = &self.dirs[dir_idx(core, pair)];
                let en = self.send_int_en[core][pair];
                let complete = dir.tx_stat[0] || dir.tx_stat[1];
                let tx_line = (en & 4 != 0 && complete)
                    || (en & 1 != 0 && self.send_stat_err[core][pair] & 1 != 0)
                    || (en & 2 != 0 && self.send_stat_err[core][pair] & 2 != 0);
                let tx_irq = if pair == 0 { MHU_TX_SE_IRQ } else { MHU_TX_PEER_IRQ };
                let rx_irq = if pair == 0 { MHU_RX_SE_IRQ } else { MHU_RX_PEER_IRQ };
                let rx_pending = if pair == 0 {
                    self.se_pending[core][0] || self.se_pending[core][1]
                } else {
                    let d = &self.dirs[dir_idx(1 - core, 1)];
                    d.pending[0] || d.pending[1]
                };
                let rx_line = self.recv_int_en[core][pair] & 4 != 0 && rx_pending;
                let mut nvic = if core == 0 {
                    sys.p.nvic.borrow_mut()
                } else {
                    sys.p.nvic2.borrow_mut()
                };
                if tx_line { nvic.set_intr_pending(tx_irq); } else { nvic.clear_pending(tx_irq); }
                if rx_line { nvic.set_intr_pending(rx_irq); } else { nvic.clear_pending(rx_irq); }
            }
        }
    }

    fn send_read(&self, core: usize, pair: usize, off: u32) -> u32 {
        let dir = &self.dirs[dir_idx(core, pair)];
        match off {
            0xF88 => self.send_ctrl[core][pair],
            0xF8C => {
                // Transmit-ready (bit0): pair0 is stub-consumed instantly;
                // pair1 ready while receiver holds nothing unconsumed.
                let ready = pair == 0 || !(dir.pending[0] || dir.pending[1]);
                if ready { 1 } else { 0 }
            }
            0xF90 => {
                self.send_stat_err[core][pair]
                    | if dir.tx_stat[0] || dir.tx_stat[1] { 4 } else { 0 }
            }
            0xF94 => 0,
            0xF98 => self.send_int_en[core][pair],
            0xFA0 => (dir.tx_stat[0] as u32) | ((dir.tx_stat[1] as u32) << 1),
            _ => {
                let ch = (off >> 5) as usize;
                let reg = off & 0x1F;
                if ch < 2 {
                    match reg {
                        0x00 => 0,
                        0x0C => dir.data[ch],
                        0x18 => (dir.tx_pend18[ch] as u32),
                        _ => 0,
                    }
                } else {
                    0
                }
            }
        }
    }

    fn send_write(&mut self, sys: &System, core: usize, pair: usize, off: u32, value: u32) {
        match off {
            0xF88 => self.send_ctrl[core][pair] = value,
            0xF94 => {
                self.send_stat_err[core][pair] &= !(value & 0b11);
            }
            0xF98 => self.send_int_en[core][pair] = value,
            _ => {
                let ch = (off >> 5) as usize;
                let reg = off & 0x1F;
                if ch < 2 {
                    match reg {
                        0x0C => {
                            let d = &mut self.dirs[dir_idx(core, pair)];
                            d.data[ch] = value;
                            d.tx_stat[ch] = true;
                            d.tx_pend18[ch] = true;
                            d.sent += 1;
                            if pair == 0 {
                                // SECPU stub: consumed + echoed reply.
                                self.se_data[core][ch] = value;
                                self.se_pending[core][ch] = true;
                                self.se_replies[core] += 1;
                            } else {
                                d.pending[ch] = true;
                            }
                        }
                        0x14 => {
                            if value & 1 != 0 {
                                self.dirs[dir_idx(core, pair)].tx_stat[ch] = false;
                            }
                        }
                        0x18 => {
                            // SW clear only: writing 0 clears the HW
                            // pending bit; writing 1 (send arm) is a no-op.
                            if value & 1 == 0 {
                                self.dirs[dir_idx(core, pair)].tx_pend18[ch] = false;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        self.evaluate(sys);
    }

    fn recv_data(&self, core: usize, pair: usize, ch: usize) -> (u32, bool) {
        if pair == 0 {
            (self.se_data[core][ch], self.se_pending[core][ch])
        } else {
            let d = &self.dirs[dir_idx(1 - core, 1)];
            (d.data[ch], d.pending[ch])
        }
    }

    fn recv_read(&self, core: usize, pair: usize, off: u32) -> u32 {
        match off {
            0xF98 => self.recv_int_en[core][pair],
            0xFA0 => {
                let (_, p0) = self.recv_data(core, pair, 0);
                let (_, p1) = self.recv_data(core, pair, 1);
                (p0 as u32) | ((p1 as u32) << 1)
            }
            _ => {
                let ch = (off >> 5) as usize;
                let reg = off & 0x1F;
                if ch < 2 && reg == 0x00 {
                    self.recv_data(core, pair, ch).0
                } else {
                    0
                }
            }
        }
    }

    fn recv_write(&mut self, sys: &System, core: usize, pair: usize, off: u32, value: u32) {
        match off {
            0xF98 => self.recv_int_en[core][pair] = value,
            _ => {
                let ch = (off >> 5) as usize;
                let reg = off & 0x1F;
                if ch < 2 && reg == 0x08 {
                    let _ = value;
                    if pair == 0 {
                        self.se_pending[core][ch] = false;
                    } else {
                        self.dirs[dir_idx(1 - core, 1)].pending[ch] = false;
                    }
                }
            }
        }
        self.evaluate(sys);
    }
}

impl Peripheral for Mhu {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        let core = current_core() as usize;
        if offset < PAGE_RECV0 + 0x1000 {
            self.recv_read(core, 0, offset)
        } else if (PAGE_SEND0..PAGE_SEND0 + 0x1000).contains(&offset) {
            self.send_read(core, 0, offset - PAGE_SEND0)
        } else if (PAGE_RECV1..PAGE_RECV1 + 0x1000).contains(&offset) {
            self.recv_read(core, 1, offset - PAGE_RECV1)
        } else if (PAGE_SEND1..PAGE_SEND1 + 0x1000).contains(&offset) {
            self.send_read(core, 1, offset - PAGE_SEND1)
        } else {
            0
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        let core = current_core() as usize;
        if offset < PAGE_RECV0 + 0x1000 {
            self.recv_write(sys, core, 0, offset, value);
        } else if (PAGE_SEND0..PAGE_SEND0 + 0x1000).contains(&offset) {
            self.send_write(sys, core, 0, offset - PAGE_SEND0, value);
        } else if (PAGE_RECV1..PAGE_RECV1 + 0x1000).contains(&offset) {
            self.recv_write(sys, core, 1, offset - PAGE_RECV1, value);
        } else if (PAGE_SEND1..PAGE_SEND1 + 0x1000).contains(&offset) {
            self.send_write(sys, core, 1, offset - PAGE_SEND1, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // current_core() is process-global; serialize the pins and always
    // restore core 0 (the cargo gate runs single-threaded regardless).
    static CORE_LOCK: Mutex<()> = Mutex::new(());

    fn boxed(sys: &System) -> Box<dyn Peripheral> {
        crate::system::set_current_core(0);
        let _ = sys;
        Mhu::new("MHU").unwrap()
    }

    #[test]
    fn reset_ready_and_claims() {
        let _g = CORE_LOCK.lock().unwrap();
        let sys = crate::system::test_dummy_system();
        let mut p = boxed(&sys);
        // Sender pair0 STAT ready bit31 = 1 at reset (the poll the
        // firmware spins on), ctrl/int_en 0, receiver stat 0.
        assert_eq!(p.read(&sys, PAGE_SEND0 + 0xF8C), 1, "SEND0 ready bit0 at reset");
        assert_eq!(p.read(&sys, PAGE_SEND1 + 0xF8C), 1, "SEND1 ready bit0 at reset");
        assert_eq!(p.read(&sys, PAGE_SEND0 + 0xF88), 0, "CTRL reset 0");
        assert_eq!(p.read(&sys, PAGE_SEND0 + 0xF98), 0, "INT_EN reset 0");
        assert_eq!(p.read(&sys, PAGE_RECV0 + 0xFA0), 0, "RECV0 stat reset 0");
        assert_eq!(p.read(&sys, PAGE_RECV1 + 0xFA0), 0, "RECV1 stat reset 0");
        assert!(Mhu::new("MHU").is_some());
        assert!(Mhu::new("MHU1").is_some());
        assert!(Mhu::new("IPCC").is_none());
        assert!(Mhu::new("MH").is_none());
        crate::system::set_current_core(0);
    }

    #[test]
    fn pair1_send_lands_in_peer_receiver_and_pends_both_lines() {
        let _g = CORE_LOCK.lock().unwrap();
        let sys = crate::system::test_dummy_system();
        let mut p = boxed(&sys);
        // Enable RX (core1 view, pair1) + TX-complete (core0, pair1).
        crate::system::set_current_core(1);
        p.write(&sys, PAGE_RECV1 + 0xF98, 4);
        crate::system::set_current_core(0);
        p.write(&sys, PAGE_SEND1 + 0xF98, 7);
        // Driver send sequence: arm (+0x14/+0x18 = 1), DATA write.
        p.write(&sys, PAGE_SEND1 + 0x14, 1);
        p.write(&sys, PAGE_SEND1 + 0x18, 1);
        p.write(&sys, PAGE_SEND1 + 0x0C, 0x5003_A888);
        // Receiver view (core1): stat bit31, data, RX IRQ41 on nvic2 only.
        crate::system::set_current_core(1);
        assert_eq!(p.read(&sys, PAGE_RECV1 + 0xFA0), 1, "RECV1 ch0 pending bit0");
        assert_eq!(p.read(&sys, PAGE_RECV1 + 0x00), 0x5003_A888, "payload crosses cores");
        assert!(sys.p.nvic2.borrow().irq_pending(MHU_RX_PEER_IRQ), "RX41 pends nvic2");
        assert!(!sys.p.nvic.borrow().irq_pending(MHU_RX_PEER_IRQ), "RX41 not on nvic");
        crate::system::set_current_core(0);
        // Sender view: tx-complete stat bits + TX IRQ42 on nvic only;
        // ready bit31 dropped while unconsumed; ch+0x18 bit31 set.
        assert_eq!(p.read(&sys, PAGE_SEND1 + 0xFA0) & 1, 1, "CH_STAT ch0 complete");
        assert_ne!(p.read(&sys, PAGE_SEND1 + 0xF90) & 4, 0, "INT_STAT bit2 complete");
        assert_eq!(p.read(&sys, PAGE_SEND1 + 0x18) & 1, 1, "ch+0x18 bit0 pending");
        assert_eq!(p.read(&sys, PAGE_SEND1 + 0x00), 0, "ch+0x00 reads 0 (handler gate)");
        assert_eq!(p.read(&sys, PAGE_SEND1 + 0xF8C), 0, "ready drops while pending");
        assert!(sys.p.nvic.borrow().irq_pending(MHU_TX_PEER_IRQ), "TX42 pends nvic");
        assert!(!sys.p.nvic2.borrow().irq_pending(MHU_TX_PEER_IRQ), "TX42 not on nvic2");
        // Sender ack (ch+0x14=1) clears tx-complete + TX line.
        p.write(&sys, PAGE_SEND1 + 0x14, 1);
        assert_eq!(p.read(&sys, PAGE_SEND1 + 0xFA0) & 1, 0, "ack clears CH_STAT");
        assert!(!sys.p.nvic.borrow().irq_pending(MHU_TX_PEER_IRQ), "TX42 drops after ack");
        // Receiver clear (ch+0x08 = -1): pending + ready restore.
        crate::system::set_current_core(1);
        p.write(&sys, PAGE_RECV1 + 0x08, 0xFFFF_FFFF);
        assert_eq!(p.read(&sys, PAGE_RECV1 + 0xFA0), 0, "clear drops RECV stat");
        assert!(!sys.p.nvic2.borrow().irq_pending(MHU_RX_PEER_IRQ), "RX41 drops after clear");
        crate::system::set_current_core(0);
        assert_eq!(p.read(&sys, PAGE_SEND1 + 0xF8C), 1, "ready back after consume");
        crate::system::set_current_core(0);
    }

    #[test]
    fn pair0_secpu_stub_echoes_and_pends() {
        let _g = CORE_LOCK.lock().unwrap();
        let sys = crate::system::test_dummy_system();
        let mut p = boxed(&sys);
        p.write(&sys, PAGE_RECV0 + 0xF98, 4);
        p.write(&sys, PAGE_SEND0 + 0xF98, 7);
        p.write(&sys, PAGE_SEND0 + 0x0C, 0x5003_A888);
        // Echo reply pending in the SAME core's receiver view, ch0.
        assert_eq!(p.read(&sys, PAGE_RECV0 + 0xFA0), 1, "SE echo pending ch0 bit0");
        assert_eq!(p.read(&sys, PAGE_RECV0 + 0x00), 0x5003_A888, "echo payload = sent payload");
        assert!(sys.p.nvic.borrow().irq_pending(MHU_RX_SE_IRQ), "RX37 pends");
        assert!(sys.p.nvic.borrow().irq_pending(MHU_TX_SE_IRQ), "TX38 pends (consumed)");
        // Sender ready stays 1 (stub consumed instantly).
        assert_eq!(p.read(&sys, PAGE_SEND0 + 0xF8C), 1, "pair0 ready stays up");
        // HE view (core1) sees none of core0's pair0 traffic.
        crate::system::set_current_core(1);
        assert_eq!(p.read(&sys, PAGE_RECV0 + 0xFA0), 0, "per-core views isolated");
        crate::system::set_current_core(0);
        // Consume the echo: pending + RX line drop.
        p.write(&sys, PAGE_RECV0 + 0x08, 0xFFFF_FFFF);
        assert_eq!(p.read(&sys, PAGE_RECV0 + 0xFA0), 0, "echo consumed");
        assert!(!sys.p.nvic.borrow().irq_pending(MHU_RX_SE_IRQ), "RX37 drops");
        crate::system::set_current_core(0);
    }

    #[test]
    fn int_en_gates_both_lines() {
        let _g = CORE_LOCK.lock().unwrap();
        let sys = crate::system::test_dummy_system();
        let mut p = boxed(&sys);
        // No INT_EN anywhere: DATA lands but neither line pends.
        p.write(&sys, PAGE_SEND1 + 0x0C, 0x1234);
        assert!(!sys.p.nvic.borrow().irq_pending(MHU_TX_PEER_IRQ), "TX gated by INT_EN");
        crate::system::set_current_core(1);
        assert!(!sys.p.nvic2.borrow().irq_pending(MHU_RX_PEER_IRQ), "RX gated by INT_EN");
        // Enabling RX after the fact asserts the level (IPCC law).
        p.write(&sys, PAGE_RECV1 + 0xF98, 4);
        assert!(sys.p.nvic2.borrow().irq_pending(MHU_RX_PEER_IRQ), "unmask asserts RX41");
        crate::system::set_current_core(0);
        crate::system::set_current_core(0);
    }

    #[test]
    fn he_to_hp_direction_is_independent() {
        let _g = CORE_LOCK.lock().unwrap();
        let sys = crate::system::test_dummy_system();
        let mut p = boxed(&sys);
        crate::system::set_current_core(1);
        p.write(&sys, PAGE_SEND1 + 0x0C, 0xDEAD_BEEF);
        crate::system::set_current_core(0);
        p.write(&sys, PAGE_RECV1 + 0xF98, 4);
        assert_eq!(p.read(&sys, PAGE_RECV1 + 0x00), 0xDEAD_BEEF, "HE->HP payload");
        assert!(sys.p.nvic.borrow().irq_pending(MHU_RX_PEER_IRQ), "RX41 on HP nvic");
        // HP's own sender view unaffected (no tx-complete on HP send dir).
        assert_eq!(p.read(&sys, PAGE_SEND1 + 0xFA0), 0, "HP send dir quiet");
        crate::system::set_current_core(0);
    }
}
