use crate::system::System;
use super::Peripheral;
use std::collections::VecDeque;

// STM32 SWPMI1 single-wire protocol master (L476 @0x40008800):
// CR/BRR/ISR/ICR/IER/RFL/TDR/RDR/OR. Half-duplex byte transfers on
// one wire: a TDR write puts a byte on the wire (its own turnaround
// echo lands in the RX FIFO when LPBK is set — the loopback path
// firmware uses to self-test), peer bytes arrive via the harness
// `swpmi_inject_byte` free fn (the lptim_ext_pulse / spdifrx_feed
// pattern: the wire is host-driven, there is no pin to sample).
// Transfers complete synchronously in-model (like the other host-
// driven peers): TCF latches at completion, TXE/TXBEF read empty
// once the byte is queued for take_tx. RX FIFO depth 4 (RXBFF).
pub struct Swpmi {
    name: String,
    /// This instance's IRQ line (SWPMI1=76 L476; SWPMI=115 H7 SVD).
    irq_num: i32,
    cr: u32,
    brr: u32,
    ier: u32,
    or: u32,
    rx: VecDeque<u8>,
    tx: VecDeque<u8>,
    // Latched ISR flags: TXBEF(1<<1) RXBERF(2) RXOVRF(3) TXUNRF(4)
    // TCF(7) SRF(8) DEACTF(10). Level bits RXBFF/RXNE/TXE/SUSP are
    // composed on read.
    flags: u32,
}

const RX_DEPTH: usize = 4;
pub const SWPMI_IRQ: i32 = 76; // L476 SVD SWPMI1 interrupt

impl Default for Swpmi {
    fn default() -> Self {
        Self {
            name: String::new(), irq_num: SWPMI_IRQ, cr: 0, brr: 1, ier: 0, or: 0,
            rx: VecDeque::new(), tx: VecDeque::new(),
            flags: (1 << 1) | (1 << 7), // TXBEF + TCF (ISR reset 0x2C2)
        }
    }
}

impl Swpmi {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // SWPMI1 = L476 spelling (IRQ76); digitless "SWPMI" = H7
        // spelling @0x40008800 (SVD interrupt 115), identical map.
        let irq = match name {
            "SWPMI1" => SWPMI_IRQ,
            "SWPMI" => 115,
            _ => return None,
        };
        Some(Box::new(Self { name: name.to_string(), irq_num: irq, ..Self::default() }))
    }

    fn isr(&self) -> u32 {
        let mut v = self.flags;
        if self.rx.len() >= RX_DEPTH { v |= 1 << 0; }        // RXBFF
        if !self.rx.is_empty() { v |= 1 << 5; }              // RXNE
        // TXE: transfers complete synchronously in-model (the byte
        // is on the wire at the TDR write), so the TX buffer reads
        // empty whenever polled — the tx queue is the harness wire
        // log (take_tx), not a guest-visible FIFO.
        v |= 1 << 6;                                          // TXE
        if self.cr & (1 << 5) == 0 { v |= 1 << 9; }          // SUSP
        v
    }

    fn evaluate_irq(&mut self, sys: &System) {
        if self.isr() & self.ier & 0x1FF != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(self.irq_num);
        }
    }

    /// Harness = the wire peer: one received byte into the RX FIFO.
    /// A byte arriving at a full FIFO latches RXOVRF and drops.
    pub fn inject_byte(&mut self, sys: &System, byte: u8) {
        if self.rx.len() >= RX_DEPTH {
            self.flags |= 1 << 3; // RXOVRF
        } else {
            self.rx.push_back(byte);
        }
        self.evaluate_irq(sys);
    }

    /// Harness drain of transmitted bytes (the wire log).
    pub fn take_tx(&mut self) -> Vec<u8> {
        self.tx.drain(..).collect()
    }
}

/// Harness peer injection by peripheral name (mirrors
/// `lptim_ext_pulse`): finds the named SWPMI slot and delivers one
/// wire byte. No-op when no such slot exists.
pub fn swpmi_inject_byte(sys: &System, name: &str, byte: u8) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(s) = b.as_any_mut().downcast_mut::<Swpmi>() {
            if s.name == name {
                s.inject_byte(sys, byte);
                return;
            }
        }
    }
}

/// Drain the named SWPMI's transmitted bytes (wire log probe).
pub fn swpmi_take_tx(sys: &System, name: &str) -> Vec<u8> {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(s) = b.as_any_mut().downcast_mut::<Swpmi>() {
            if s.name == name {
                return s.take_tx();
            }
        }
    }
    Vec::new()
}

impl Peripheral for Swpmi {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        let v = match offset {
            0x00 => self.cr,
            0x04 => self.brr,
            0x0C => self.isr(),
            0x14 => self.ier,
            0x18 => self.rx.len() as u32 & 0x1F, // RFL
            0x20 => self.rx.pop_front().unwrap_or(0) as u32, // RDR
            0x24 => self.or,
            _ => 0,
        };
        self.evaluate_irq(sys);
        v
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                // CR: RXDMA0 TXDMA1 RXMODE2 TXMODE3 LPBK4 SWPACT5
                // DEACT10 (strobe, self-clears). SWPACT rising edge
                // latches SRF (slave resume); DEACT deactivates.
                let was_active = self.cr & (1 << 5) != 0;
                self.cr = value & 0x3F;
                if value & (1 << 10) != 0 {
                    self.cr &= !(1 << 5);
                    self.flags |= 1 << 10; // DEACTF
                } else if !was_active && self.cr & (1 << 5) != 0 {
                    self.flags |= 1 << 8; // SRF
                }
            }
            0x04 => self.brr = value & 0x3F, // BR[5:0]
            0x10 => {
                // ICR: write-1 clears the latched flags (RXBFF is a
                // level and clears only by draining RDR).
                self.flags &= !(value & ((1 << 1) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 7) | (1 << 8)));
            }
            0x14 => self.ier = value & 0x1FF,
            0x1C => {
                // TDR: one byte on the wire. While suspended the
                // byte cannot go out: TXUNRF latches, nothing queues.
                if self.cr & (1 << 5) == 0 {
                    self.flags |= 1 << 4; // TXUNRF
                } else {
                    let byte = (value & 0xFF) as u8;
                    self.tx.push_back(byte);
                    self.flags |= (1 << 1) | (1 << 7); // TXBEF + TCF
                    if self.cr & (1 << 4) != 0 {
                        // LPBK: the wire turnaround echoes our own
                        // byte into the RX FIFO (RFL grows).
                        if self.rx.len() >= RX_DEPTH {
                            self.flags |= 1 << 3;
                        } else {
                            self.rx.push_back(byte);
                        }
                    }
                }
            }
            0x24 => self.or = value & 0x3, // SWP_TBYP + SWP_CLASS
            _ => {}
        }
        self.evaluate_irq(sys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swpmi_inst() -> Box<dyn Peripheral> {
        Swpmi::new("SWPMI1").unwrap()
    }

    // Reset (ISR 0x2C2, BRR 1), LPBK TDR->RFL echo, RXNE/TXE flow,
    // harness inject + take_tx, TXUNRF while suspended.
    #[test]
    fn reset_echo_and_flag_flow() {
        let sys = crate::system::test_dummy_system();
        let mut s = swpmi_inst();
        assert_eq!(s.read(&sys, 0x0C), 0x2C2, "ISR reset (TXBEF|TXE|TCF|SUSP)");
        assert_eq!(s.read(&sys, 0x04), 1, "BRR reset 1");
        assert_eq!(s.read(&sys, 0x18), 0, "RFL reset 0");
        // TDR while suspended: TXUNRF, nothing queued.
        s.write(&sys, 0x1C, 0xA5);
        assert_ne!(s.read(&sys, 0x0C) & (1 << 4), 0, "TXUNRF latched");
        s.write(&sys, 0x10, 1 << 4); // ICR clear TXUNRF
        assert_eq!(s.read(&sys, 0x0C) & (1 << 4), 0);
        // Activate + TXMODE + LPBK.
        s.write(&sys, 0x00, (1 << 5) | (1 << 3) | (1 << 4));
        let isr = s.read(&sys, 0x0C);
        assert_eq!(isr & (1 << 9), 0, "SUSP clears on SWPACT");
        assert_ne!(isr & (1 << 8), 0, "SRF latched on activation");
        s.write(&sys, 0x1C, 0xA5); // TDR
        assert_eq!(s.read(&sys, 0x18), 1, "RFL=1 after turnaround echo");
        assert_ne!(s.read(&sys, 0x0C) & (1 << 5), 0, "RXNE set");
        assert_ne!(s.read(&sys, 0x0C) & (1 << 6), 0, "TXE set (drained)");
        assert_eq!(s.read(&sys, 0x20), 0xA5, "RDR pops the echo byte");
        assert_eq!(s.read(&sys, 0x18), 0, "RFL back to 0");
        // Harness peer byte + wire log.
        let me = s.as_any_mut().downcast_mut::<Swpmi>().unwrap();
        me.inject_byte(&sys, 0x3C);
        assert_eq!(me.take_tx(), vec![0xA5], "transmitted byte on the wire log");
        drop(me);
        assert_eq!(s.read(&sys, 0x20), 0x3C, "peer byte via RDR");
        // IER + IRQ: RXNEIE pends 76 on inject.
        s.write(&sys, 0x14, 1 << 5);
        let me = s.as_any_mut().downcast_mut::<Swpmi>().unwrap();
        me.inject_byte(&sys, 0x11);
        drop(me);
        assert!(sys.p.nvic.borrow().irq_pending(SWPMI_IRQ), "RIE pends SWPMI IRQ 76");
    }

    // Free-fn + SVD claim: SWPMI1 is in the new_wasm map (its L4
    // base is a free gap on the F4 map), so the name-keyed harness
    // reaches it on a dummy system; the L476 SVD map seats it too.
    #[test]
    fn inject_free_fn_over_maps() {
        let sys = crate::system::test_dummy_system();
        swpmi_inject_byte(&sys, "SWPMI1", 0x5A);
        assert_eq!(sys.p.read(&sys, 0x4000_8818, 4), 1, "RFL=1 after harness byte");
        assert_eq!(sys.p.read(&sys, 0x4000_8820, 4), 0x5A, "RDR pops harness byte");
        assert!(swpmi_take_tx(&sys, "SWPMI1").is_empty());
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32l476.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let slot = p.peripherals.iter().find(|s| s.start == 0x4000_8800)
            .expect("SWPMI1 slot at 0x40008800");
        let mut b = slot.peripheral.borrow_mut();
        assert!(b.as_any_mut().downcast_mut::<Swpmi>().is_some(), "slot is a Swpmi");
    }
}
