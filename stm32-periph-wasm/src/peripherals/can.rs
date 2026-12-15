use crate::system::{CanFrame, System, can_restage, can_stage_tx, can_take_staged};
use super::Peripheral;

#[derive(Clone, Copy)]
struct Mailbox {
    tir: u32, tdtr: u32, tdlr: u32, tdhr: u32,
}

pub struct Can {
    mcr: u32, msr: u32, tsr: u32, rf0r: u32, rf1r: u32,
    ier: u32, esr: u32, btr: u32,
    /// FDCAN bit-timing extension (model registers past the bxCAN map, in
    /// the FD window guard band — real FD needs an FDCAN block; this is
    /// the documented emulation surface):
    /// - NBTP (nominal bit timing, FDCAN_NBTP layout): BRP[7:0] + TSEG1 +
    ///   TSEG2 + SJW. Programs the arbitration-phase bit rate; the model
    ///   converts it to a virtual-instruction cost per classic byte and
    ///   per arbitration byte of FD frames (arbitration always runs at
    ///   the nominal rate, like silicon).
    /// - DBTP (data bit timing, FDCAN_DBTP layout): same fields for the
    ///   FD data phase; BRS frames pay the data rate for payload bytes.
    /// - TEST/PSR-style status is folded into ESR (no extra regs).
    /// Reset: nominal 500 kbit/s, data 2 Mbit/s equivalents (see
    /// `fd_timing_cost`); a zero BRP field means "unprogrammed" and keeps
    /// the reset cost (silicon would not transmit; the model stays
    /// lenient and reports the reset cost — documented, not silent).
    nbtp: u32,
    dbtp: u32,
    tx: [Mailbox; 3],
    // 3 mailboxes per FIFO: rx[fif*3 + slot] (RIR at 0x1B0/0x1C0/0x1D0 for
    // FIFO0, 0x1E0/0x1F0/0x200 for FIFO1 — the real F407 map).
    rx: [Mailbox; 6],
    /// CAN FD payload window: 6 slots x 64 bytes + valid lengths. Filled
    /// on FD delivery, cleared on classic delivery, drained by RFOM like
    /// the classic FIFO (release shifts the window with the slots).
    fd_rx: [[u8; 64]; 6],
    fd_len: [u8; 6],
    fmr: u32, fm1r: u32, fs1r: u32, ffa1r: u32, fa1r: u32,
    filter: [u32; 56],
    /// Event IRQ seats [TX, RX0, RX1, SCE]. Defaults are the F4
    /// segregated vectors (CAN1 19-22, CAN2 63-66); mod.rs overwrites
    /// from the SVD interrupt list — on F0 (F042/F072) all four
    /// events share the single CEC_CAN vector 30.
    irq_seats: [i32; 4],
    node: u8,
    /// Mailboxes (bits 0..2) whose TX request was latched while the node
    /// clock was DBGMCU-frozen (halt + freeze bit): TXRQ set, mailbox
    /// busy, frame NOT staged. tick() stages them on resume — bxCAN has
    /// no counter-advance path like TIM, so the freeze hold lives here
    /// and in the receive gate (§165 residual close).
    tx_held: u8,
    /// Claimed MMIO base (mod.rs sets it at map construction, like
    /// set_irq_seats): CAN3's DBGMCU freeze bit is seat-positioned
    /// (0x40006C00 -> APB1_FZ bit27, 0x40003400 -> bit13), and the
    /// instance must know its seat because freeze queries run with
    /// this slot borrowed.
    base: u32,
    // Filter-bank pool ownership (RM0430 §32.9.4/32.9.5, ST HAL
    // HAL_CAN_ConfigFilter): CAN1+CAN2 share 28 banks configured ONLY via
    // the CAN1 aperture; the pool storage lives on the CAN1 (master)
    // instance and CAN2's aperture is a compat window starting at CANSB
    // (silicon CAN2 has no filter registers at +0x200..0x31C). CAN3 and
    // single-CAN parts own a private pool of 14 banks on their instance.
}

/// Snapshot of a bxCAN filter pool (28 global banks x 2 words).
/// For dual CAN1/CAN2 the live pool is the CAN1 master's instance
/// fields; CAN3/single-CAN pools are the node's own fields.
#[derive(Clone, Copy)]
struct FilterPool {
    fm1r: u32, fs1r: u32, ffa1r: u32, fa1r: u32,
    words: [u32; 56],
}

impl FilterPool {
    /// Test whether `f` passes global filter `bank` (0..28):
    /// fa1r enables, fm1r mask/list, fs1r 32/16-bit; mask in word 2b+1.
    fn pass(&self, f: &CanFrame, bank: usize) -> bool {
        if bank >= 28 { return false; }
        if (self.fa1r >> bank) & 1 == 0 { return false; }
        let w0 = self.words[2 * bank];
        let w1 = self.words[2 * bank + 1];
        let fbit = if f.ext {
            (f.id << 3) | (1 << 2)
        } else {
            (f.id << 21)
        } | (if f.rtr { 1 << 1 } else { 0 });
        if (self.fm1r >> bank) & 1 == 0 {
            // mask mode
            if (self.fs1r >> bank) & 1 != 0 {
                (fbit & w1) == (w0 & w1)
            } else {
                // 16-bit: two standard-frame filters (STID at bits 15:5 / 31:21)
                if f.ext { return false; }
                let id_a = (w0 >> 5) & 0x7FF; let msk_a = (w1 >> 5) & 0x7FF;
                let id_b = (w0 >> 21) & 0x7FF; let msk_b = (w1 >> 21) & 0x7FF;
                (((f.id ^ id_a) & msk_a) == 0) || (((f.id ^ id_b) & msk_b) == 0)
            }
        } else {
            // list mode (exact match)
            if (self.fs1r >> bank) & 1 != 0 {
                (fbit & 0x1FFF_FFFE) == (w0 & 0x1FFF_FFFE)
            } else {
                if f.ext { return false; }
                let id_a = (w0 >> 5) & 0x7FF;
                let id_b = (w0 >> 21) & 0x7FF;
                f.id == id_a || f.id == id_b
            }
        }
    }

    /// Window bitmask for global banks [lo,hi) within 0..28.
    fn window_mask(lo: usize, hi: usize) -> u32 {
        if lo >= hi { return 0; }
        let hi = hi.min(28);
        (((1u32 << (hi - lo)) - 1) << lo)
    }

}

impl Can {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        let (irq_seats, node) = match name {
            "CAN1" => ([19, 20, 21, 22], 1u8),
            "CAN2" => ([63, 64, 65, 66], 2u8),
            // CAN3 (F413 @0x40006C00 seats 74..77; F765/F767/F769
            // @0x40003400 seats 104..107 — mod.rs overwrites these
            // defaults from the SVD): single/master bxCAN with its own
            // dedicated 14 filter banks sharing no pool with CAN1/CAN2
            // (RM0430 Table 219; HAL `#if defined(CAN3)` branch). There
            // is no CAN3SB field — FMR CANSB bits are reserved here.
            "CAN3" => ([104, 105, 106, 107], 3u8),
            // STM32F303 carries a single bxCAN node the ST SVD names
            // plain "CAN" @0x40006400 (the CAN1 seat; shared vectors
            // USB_HP_CAN_TX=19 etc). Same register map as CAN1.
            // (F042/F072 also name it plain "CAN", but silicon seats
            // all events on the shared CEC_CAN vector 30 — mod.rs
            // overwrites these defaults from the SVD.)
            "CAN" => ([19, 20, 21, 22], 1u8),
            _ => return None,
        };
        Some(Box::new(Can {
            mcr: 0x0001_0002, msr: 0x0000_0C02, tsr: 0x1C00_0000,
            irq_seats, node,
            ..Self::default()
        }))
    }

    /// bxCAN node number (1=CAN1/"CAN", 2=CAN2 slave, 3=CAN3).
    pub fn node(&self) -> u8 {
        self.node
    }

    /// DBGMCU freeze-bit name for this node (CAN1 bit25 / CAN2 bit26 in
    /// APB1_FZ on every map; CAN3's bit is family-positioned — see
    /// dbgmcu_frozen). The plain-"CAN" single-node maps (F0/F3) ride the
    /// CAN1 seat.
    fn node_name(&self) -> &'static str {
        match self.node {
            3 => "CAN3",
            2 => "CAN2",
            _ => "CAN1",
        }
    }

    fn dbg_frozen(&self, sys: &System) -> bool {
        if self.node == 3 {
            crate::peripherals::dbgmcu::dbgmcu_frozen_can3(sys, self.base)
        } else {
            crate::peripherals::dbgmcu::dbgmcu_frozen(sys, self.node_name())
        }
    }

    /// Claimed MMIO base (mod.rs seat assignment, like set_irq_seats).
    pub fn set_mmio_base(&mut self, base: u32) {
        self.base = base;
    }

    /// CANSB (SVD: CAN2SB) split from an FMR value, clamped to the
    /// 28-bank pool: CAN1 owns banks [0,cansb), CAN2 [cansb,28).
    /// Reset value 14 (FMR reset 0x2A1C0E01).
    fn cansb_of(fmr: u32) -> usize {
        (((fmr >> 8) & 0x3F) as usize).min(28)
    }

    fn own_pool(&self) -> FilterPool {
        FilterPool {
            fm1r: self.fm1r, fs1r: self.fs1r, ffa1r: self.ffa1r,
            fa1r: self.fa1r, words: self.filter,
        }
    }

    /// Snapshot of the CAN1 master's filter pool + FMR (the shared
    /// CAN1/CAN2 pool lives on the master instance). Scans with
    /// try_borrow_mut: the caller's own slot is currently borrowed
    /// and is skipped, so a CAN1 peer is found exactly when this
    /// instance is CAN2. None = no master present (or transiently
    /// borrowed by an outer probe — callers fall back to own fields).
    fn master_snapshot(sys: &System) -> Option<(FilterPool, u32)> {
        for slot in &sys.p.peripherals {
            if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
                if let Some(c) = b.as_any_mut().downcast_mut::<Can>() {
                    if c.node == 1 {
                        let pool = c.own_pool();
                        let fmr = c.fmr;
                        return Some((pool, fmr));
                    }
                }
            }
        }
        None
    }

    /// Run `f` on the CAN1 master instance (pool mutation from the
    /// CAN2 compat window). Same try_borrow scan discipline.
    fn with_master<R>(sys: &System, f: impl FnOnce(&mut Can) -> R) -> Option<R> {
        for slot in &sys.p.peripherals {
            if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
                if let Some(c) = b.as_any_mut().downcast_mut::<Can>() {
                    if c.node == 1 {
                        return Some(f(c));
                    }
                }
            }
        }
        None
    }

    /// True when a CAN2 slave instance is claimed on this system
    /// (dual-CAN silicon: CANSB defines the split; single-CAN parts
    /// ignore CANSB and own banks 0..14).
    fn has_slave(sys: &System) -> bool {
        for slot in &sys.p.peripherals {
            if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
                if let Some(c) = b.as_any_mut().downcast_ref::<Can>() {
                    if c.node == 2 {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// (pool, window) governing this node's acceptance matching.
    /// node1: own pool, [0,CANSB) dual else [0,14). node2: master pool
    /// [CANSB,28), legacy own-pool [14,28) when no master is present.
    /// node3: own pool [0,14).
    fn receive_pool(&self, sys: &System) -> (FilterPool, usize, usize) {
        match self.node {
            2 => {
                if let Some((pool, fmr)) = Self::master_snapshot(sys) {
                    let lo = Self::cansb_of(fmr);
                    (pool, lo, 28)
                } else {
                    (self.own_pool(), 14, 28)
                }
            }
            3 => (self.own_pool(), 0, 14),
            _ => {
                if Self::has_slave(sys) {
                    let hi = Self::cansb_of(self.fmr);
                    (self.own_pool(), 0, hi)
                } else {
                    (self.own_pool(), 0, 14)
                }
            }
        }
    }

    /// CAN2 compat-window start bank + pool FMR: master's CANSB when a
    /// master is present, else the legacy fixed 14.
    fn window_start(&self, sys: &System) -> usize {
        match Self::master_snapshot(sys) {
            Some((_, fmr)) => Self::cansb_of(fmr),
            None => 14,
        }
    }

    fn get_reg(&self, sel: u8) -> u32 {
        match sel { 0 => self.fm1r, 1 => self.fs1r, 2 => self.ffa1r, _ => self.fa1r }
    }

    fn set_reg(&mut self, sel: u8, v: u32) {
        match sel { 0 => self.fm1r = v, 1 => self.fs1r = v, 2 => self.ffa1r = v, _ => self.fa1r = v }
    }

    /// Filter bit-register read (sel: 0=FM1R 1=FS1R 2=FFA1R 3=FA1R).
    /// CAN1/CAN3 aperture: global bits as stored. CAN2 compat window:
    /// bits [CANSB..28) of the shared pool shifted down to bit 0.
    fn filter_reg_read(&self, sys: &System, sel: u8) -> u32 {
        if self.node != 2 {
            return self.get_reg(sel);
        }
        let (pool, lo, hi) = self.receive_pool(sys);
        let v = match sel { 0 => pool.fm1r, 1 => pool.fs1r, 2 => pool.ffa1r, _ => pool.fa1r };
        let width = hi.saturating_sub(lo).min(28);
        (v >> lo) & (((1u32 << width) - 1) & 0xFFFF_FFFF)
    }

    /// Filter bit-register write. CAN2 window: merge into the shared
    /// pool's window bits on the master (own fields only as fallback).
    fn filter_reg_write(&mut self, sys: &System, sel: u8, value: u32) {
        if self.node != 2 {
            self.set_reg(sel, value);
            return;
        }
        let lo = self.window_start(sys);
        let mask = FilterPool::window_mask(lo, 28);
        let done = Self::with_master(sys, |m| {
            let cur = m.get_reg(sel);
            m.set_reg(sel, (cur & !mask) | ((value << lo) & mask));
        }).is_some();
        if !done {
            let cur = self.get_reg(sel);
            self.set_reg(sel, (cur & !mask) | ((value << lo) & mask));
        }
    }

    /// FINIT mirror on a pool holder (CAN2 window). Silicon FINIT entry
    /// does NOT clear the filter configuration registers (RM0090
    /// §32.9.4: FINIT only deactivates reception while configuring;
    /// HAL deactivates each bank explicitly via FA1R). The pre-fix
    /// emulator cleared fm1r/fa1r/ffa1r on FINIT=1, which silently
    /// wiped previously programmed banks on any re-init — removed.
    fn finit_window(c: &mut Can, finit: u32) {
        c.fmr = (c.fmr & !1) | finit;
    }

    /// FMR write. CAN1/CAN3 aperture (silicon): FINIT=bit0, CANSB stored
    /// from bits 13:8 — with one documented compat carve-out: a written
    /// CANSB of 0 keeps the previous split (reset 14), because bare-metal
    /// guests ubiquitously full-write FMR=FINIT / FMR=0 ignoring the field
    /// (RMW/HAL guests always write back a nonzero split; on silicon
    /// CANSB=0 would assign all banks to CAN2). FINIT entry does NOT
    /// clear the filter registers (see finit_window). CAN2 aperture
    /// (compat window only; silicon has no CAN2 FMR): FINIT bit only,
    /// CANSB bits ignored.
    fn fmr_write(&mut self, sys: &System, value: u32) {
        if self.node == 2 {
            let finit = value & 1;
            if Self::with_master(sys, |m| Self::finit_window(m, finit)).is_none() {
                Self::finit_window(self, finit);
            }
            return;
        }
        let written = (value >> 8) & 0x3F;
        let cansb = if written != 0 { written << 8 } else { self.fmr & (0x3F << 8) };
        self.fmr = (self.fmr & !0x3F01) | (value & 1) | cansb;
    }

    /// SVD-parsed event seats [TX, RX0, RX1, SCE] (mod.rs).
    pub fn set_irq_seats(&mut self, seats: [i32; 4]) {
        self.irq_seats = seats;
    }

    /// Current event seats (census pin).
    pub fn irq_seats(&self) -> [i32; 4] {
        self.irq_seats
    }

    fn fire_interrupts(&mut self, sys: &System) {
        let seats = self.irq_seats;
        // TX (TMEIE bit 0) — fires when a mailbox completes (TME 16..18,
        // historically also CODE bits 24..26 set at request time)
        if self.ier & 0x01 != 0 && self.tsr & 0x0707_0000 != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(seats[0]);
        }
        // RX0 (FMPIE0 bit 1, FFIE0 bit 2, FOVIE0 bit 3)
        if self.ier & 0x0E != 0 && self.rf0r & 0x03 != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(seats[1]);
        }
        // RX1 (FMPIE1 bit 4, FFIE1 bit 5, FOVIE1 bit 6)
        if self.ier & 0x70 != 0 && self.rf1r & 0x03 != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(seats[2]);
        }
        // SCE (EWGIE bit 7, EPVIE bit 8, BOFIE bit 9, LECIE bit 10, ERRIE bit 11)
        if self.ier & 0xF80 != 0 && self.esr != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(seats[3]);
        }
    }

    /// Stage a TX-requested mailbox onto the shared bus. Completion (TSR
    /// TXOK|TME|RQCP) is deferred to bus arbitration so two nodes can
    /// contend in the same round.
    fn stage_mailbox(&mut self, i: usize, sys: &System) {
        let m = self.tx[i];
        self.tsr |= 1 << i;                        // TXRQ — stays set (historic behavior)
        self.tsr &= !(1 << (8 + i));               // clear stale TXOK
        self.tsr &= !(1 << (16 + i));              // clear TME (mailbox busy)
        let rqcp = (self.tsr >> 26) & 7;
        self.tsr = (self.tsr & !(7 << 26)) | ((rqcp & !(1 << i)) << 26);
        if self.dbg_frozen(sys) {
            // Clock stopped (halt + DBG_CANx_STOP): the request stays
            // latched in the mailbox (TXRQ set, TME clear above) and is
            // staged by tick() when the core resumes — silicon would
            // not start transmitting with the CAN clock frozen.
            self.tx_held |= 1 << i;
            return;
        }
        let ext = m.tir & (1 << 2) != 0;
        let id = if ext { (m.tir >> 3) & 0x1FFF_FFFF } else { (m.tir >> 21) & 0x7FF };
        let b = [
            (m.tdlr & 0xFF) as u8, ((m.tdlr >> 8) & 0xFF) as u8,
            ((m.tdlr >> 16) & 0xFF) as u8, ((m.tdlr >> 24) & 0xFF) as u8,
            (m.tdhr & 0xFF) as u8, ((m.tdhr >> 8) & 0xFF) as u8,
            ((m.tdhr >> 16) & 0xFF) as u8, ((m.tdhr >> 24) & 0xFF) as u8,
        ];
        can_stage_tx(CanFrame {
            node: self.node,
            mailbox: i,
            id,
            ext,
            rtr: m.tir & (1 << 1) != 0,
            dlc: (m.tdtr & 0xF) as u8,
            data: b,
            loopback: self.btr & (1 << 30) != 0,
            // Classic bxCAN path: never FD (FD frames enter via
            // can_inject_fd / the FD mailbox window below).
            fd: false,
            fd_len: 0,
            fd_data: [0; 64],
        });
        self.fire_interrupts(sys);
    }

    /// Mark a mailbox transmission complete (won arbitration).
    fn complete_tx(&mut self, sys: &System, i: usize) {
        if i >= 3 { return; }
        self.tsr |= 1 << (8 + i);                  // TXOK
        self.tsr |= 1 << (16 + i);                 // TME (mailbox empty again)
        self.tsr |= 1 << (31 - 4 * i);             // RQCP (bits 31/27/23)
        self.note_success(); // clean TX recovers TEC toward 0, clears LEC
        self.fire_interrupts(sys);
    }

    /// Deliver a won frame into the RX FIFO chosen by the first passing
    /// filter bank. Returns false if no active filter matched.
    /// CAN FD frames (f.fd) share the filter + FIFO path (arbitration on
    /// the ID is identical); the first 8 payload bytes land in the classic
    /// mailbox words (guest reads them without knowing FD), the full
    /// payload in the FD window, and TDTR carries DLC + FDF (bit 16).
    /// FINIT (FMR bit0) reception gate state for this node (RM0090
    /// §32.4.1 Note: "When FINIT=1, CAN reception is deactivated").
    /// Dual-CAN: FINIT lives in the CAN1 master's FMR and gates both
    /// nodes (the CAN2 compat window mirrors onto the master); CAN3
    /// and single-CAN parts gate on their own FMR bit0.
    fn finit_active(&self, sys: &System) -> bool {
        if self.node == 2 {
            match Self::master_snapshot(sys) {
                Some((_, fmr)) => fmr & 1 != 0,
                None => self.fmr & 1 != 0,
            }
        } else {
            self.fmr & 1 != 0
        }
    }

    fn receive_frame(&mut self, sys: &System, f: &CanFrame) -> bool {
        if self.dbg_frozen(sys) {
            // Clock stopped (halt + DBG_CANx_STOP): nothing is received
            // or filter-qualified while frozen, like FINIT reception off.
            return false;
        }
        if self.finit_active(sys) {
            // RM0090 §32.4.1: FINIT=1 deactivates reception — the frame
            // is lost (no FIFO store, no RX flags/overrun). TX is not
            // FINIT-gated (filter-init mode only gates reception).
            return false;
        }
        // Ownership-gated matching: only banks inside this node's
        // CANSB window (see receive_pool) can accept for this node.
        let (pool, lo, hi) = self.receive_pool(sys);
        let mut fifo = None;
        for bank in lo..hi {
            if pool.pass(f, bank) {
                fifo = Some(if (pool.ffa1r >> bank) & 1 != 0 { 1 } else { 0 });
                break;
            }
        }
        let Some(fif) = fifo else { return false };
        let r = if fif == 0 { &mut self.rf0r } else { &mut self.rf1r };
        let fmp = *r & 0x3;
        if fmp >= 3 {
            *r |= 1 << 3;                          // FOVR — FIFO full, drop newest
            return true;
        }
        let slot = fmp as usize;
        let mx = &mut self.rx[fif * 3 + slot];
        mx.tir = if f.ext {
            (f.id << 3) | (1 << 2) | (if f.rtr { 1 << 1 } else { 0 })
        } else {
            (f.id << 21) | (if f.rtr { 1 << 1 } else { 0 })
        };
        mx.tdtr = f.dlc as u32 | (if f.fd { 1 << 16 } else { 0 }); // FDF
        if f.fd {
            // First 8 payload bytes in the classic words (guest-compatible),
            // full 64 in the FD window (slot-indexed, see can_fd_read).
            for i in 0..8 {
                let b = f.fd_data.get(i).copied().unwrap_or(0) as u32;
                if i < 4 {
                    mx.tdlr |= b << (8 * i);
                } else {
                    mx.tdhr |= b << (8 * (i - 4));
                }
            }
            let base = fif * 3 + slot;
            if let Some(dst) = self.fd_rx.get_mut(base) {
                dst[..f.fd_len as usize].copy_from_slice(&f.fd_data[..f.fd_len as usize]);
                self.fd_len[base] = f.fd_len;
            }
        } else {
            mx.tdlr = f.data[0] as u32 | (f.data[1] as u32) << 8
                | (f.data[2] as u32) << 16 | (f.data[3] as u32) << 24;
            mx.tdhr = f.data[4] as u32 | (f.data[5] as u32) << 8
                | (f.data[6] as u32) << 16 | (f.data[7] as u32) << 24;
            let base = fif * 3 + slot;
            if let Some(dst) = self.fd_rx.get_mut(base) {
                dst.fill(0);
                self.fd_len[base] = 0;
            }
        }
        *r = (*r & !0x3) | (fmp + 1);              // FMP++
        self.fire_interrupts(sys);
        true
    }

    /// Read one byte of the FD payload window for (`fifo`, `slot`, `idx`):
    /// 2 FIFOs x 3 slots x 64 bytes. Classic frames read 0 past byte 8
    /// (their window was cleared on delivery).
    pub fn fd_byte(&self, fifo: usize, slot: usize, idx: usize) -> u8 {
        if fifo > 1 || slot > 2 || idx >= 64 {
            return 0;
        }
        self.fd_rx[fifo * 3 + slot][idx]
    }

    /// Valid FD payload length for (`fifo`, `slot`) — 0 for classic frames.
    pub fn fd_payload_len(&self, fifo: usize, slot: usize) -> u8 {
        if fifo > 1 || slot > 2 {
            return 0;
        }
        self.fd_len[fifo * 3 + slot]
    }

    /// FDCAN bit-timing cost model (virtual instructions per byte).
    /// Nominal rate from NBTP (FDCAN layout: BRP[7:0], TSEG1[15:8],
    /// TSEG2[22:16], SJW[26:24]); data rate from DBTP (same layout).
    /// bit_time = (BRP+1) * (1 + TSEG1 + TSEG2) virtual clocks per bit;
    /// cost per byte = 8 * bit_time. A zero BRP (unprogrammed) keeps the
    /// reset cost (nominal 500 kbit/s = 336 inst/bit, data 2 Mbit/s =
    /// 84 inst/bit on the 168 MHz clock). Returns (nominal_per_byte,
    /// data_per_byte).
    pub fn fd_timing_cost(&self) -> (u64, u64) {
        fn per_byte(reg: u32, reset_per_bit: u64) -> u64 {
            let brp = (reg & 0xFF) as u64;
            if brp == 0 && reg & 0xFFFF00 == 0 {
                return reset_per_bit * 8;
            }
            let tseg1 = ((reg >> 8) & 0xFF) as u64;
            let tseg2 = ((reg >> 16) & 0x7F) as u64;
            let tq = 1 + tseg1 + tseg2;
            (brp + 1) * tq.max(1) * 8
        }
        (per_byte(self.nbtp, 336), per_byte(self.dbtp, 84))
    }

    /// Wire-time cost of one frame in virtual instructions: arbitration
    /// bytes (11/29-bit ID + control ≈ 8 bytes equivalent) at the nominal
    /// rate; FD payload bytes at the data rate iff BRS else nominal;
    /// classic payload at nominal. Matches silicon's two-rate split —
    /// a BRS frame with a fast data phase costs strictly less than the
    /// same bytes at nominal (the mock pins the ratio).
    pub fn fd_frame_cost(&self, fd: bool, brs: bool, payload_bytes: usize) -> u64 {
        let (nom, data) = self.fd_timing_cost();
        let arb = 8 * nom;
        if !fd {
            return arb + payload_bytes as u64 * nom;
        }
        let rate = if brs { data } else { nom };
        arb + payload_bytes as u64 * rate
    }

    /// Error counters + bus-off state (classic bxCAN, observable subset):
    /// - TEC/REC live in ESR bits 23:16 / 31:24. The model counts TX
    ///   completions down toward 0 (errors would count up — the harness
    ///   drives errors via `can_note_error`, see below); a quiet bus
    ///   reads 0/0 like silicon after reset.
    /// - BOFF (ESR bit 2): set when TEC exceeds 255 (classic bus-off
    ///   entry); cleared when the harness recovers the bus
    ///   (`can_note_error` with recover=true models 128x11 recessive
    ///   bits). EPVF (bit 1, TEC/REC > 127) and EWGF (bit 0, > 96)
    ///   derive live from the counters like silicon.
    /// - LEC (bits 6:4): last error code, latched by `can_note_error`
    ///   (0 none, 1 stuff, 2 form, 3 ack, 4 bit-recessive, 5 bit-dominant,
    ///   6 CRC, 7 custom). Cleared on a clean completion or by writing
    ///   ESR (silicon: LEC clears on read after a good frame; the write
    ///   path here mirrors the mock's needs — documented, not silent).
    pub fn note_error(&mut self, sys: &System, lec: u8, recover: bool) {
        if recover {
            self.esr &= !((0xFF << 16) | (0xFF << 24) | (1 << 2) | (7 << 4));
            self.msr &= !(1 << 2); // clear ERRI-adjacent latched state view
            self.fire_interrupts(sys);
            return;
        }
        // One error event: TEC +8 (transmit error), LEC latched.
        let tec = ((self.esr >> 16) & 0xFF).saturating_add(8).min(256);
        if tec >= 256 {
            self.esr |= 1 << 2; // BOFF
            self.esr = (self.esr & !(0xFF << 16)) | (0xFF << 16);
        } else {
            self.esr = (self.esr & !(0xFF << 16)) | ((tec & 0xFF) << 16);
        }
        self.esr = (self.esr & !(7 << 4)) | ((lec as u32 & 7) << 4);
        self.fire_interrupts(sys);
    }

    /// Successful TX completion decrements TEC toward 0 (classic
    /// error-passive recovery direction) and clears a latched LEC.
    fn note_success(&mut self) {
        let tec = (self.esr >> 16) & 0xFF;
        if tec > 0 {
            let nt = tec.saturating_sub(1);
            self.esr = (self.esr & !(0xFF << 16)) | (nt << 16);
            if nt <= 127 {
                self.esr &= !(1 << 2); // leave bus-off below threshold
            }
        }
    }

    /// Live ESR view: EPVF/EWGF derived from TEC/REC thresholds (silicon
    /// computes them continuously; the stored ESR holds TEC/REC/LEC/BOFF).
    fn esr_live(&self) -> u32 {
        let mut v = self.esr;
        let tec = (v >> 16) & 0xFF;
        let rec = (v >> 24) & 0xFF;
        if tec > 96 || rec > 96 { v |= 1; } else { v &= !1; } // EWGF
        if tec > 127 || rec > 127 { v |= 1 << 1; } else { v &= !(1 << 1); } // EPVF
        v
    }

    /// Free a FIFO entry (RFOM write-1). Mirrors the real F407: the oldest
    /// entry is released and FULL cleared. The FD window shifts with the
    /// classic slots so fd_byte(fifo, 0, i) always reads the oldest frame.
    fn release_fifo(&mut self, fifo: usize) {
        let r = if fifo == 0 { &mut self.rf0r } else { &mut self.rf1r };
        let fmp = *r & 0x3;
        if fmp != 0 {
            *r = (*r & !0x3) | (fmp - 1);
            *r &= !0x4;                            // clear FULL
            let base = fifo * 3;
            for s in 0..2 {
                self.fd_rx[base + s] = self.fd_rx[base + s + 1];
                self.fd_len[base + s] = self.fd_len[base + s + 1];
            }
            self.fd_rx[base + 2] = [0; 64];
            self.fd_len[base + 2] = 0;
            // Classic mailbox words shift too (RX mailboxes are a FIFO).
            for s in 0..2 {
                self.rx[base + s] = self.rx[base + s + 1];
            }
            self.rx[base + 2] = Mailbox { tir: 0, tdtr: 0, tdlr: 0, tdhr: 0 };
        }
    }
}

impl Default for Can {
    fn default() -> Self {
        Self {
            mcr: 0, msr: 0, tsr: 0, rf0r: 0, rf1r: 0, ier: 0, esr: 0, btr: 0,
            // Reset costs: nominal 500 kbit/s, data 2 Mbit/s equivalents
            // on the 168 MHz virtual clock (see fd_timing_cost).
            nbtp: 0x0000_0000,
            dbtp: 0x0000_0000,
            tx: [Mailbox { tir: 0, tdtr: 0, tdlr: 0, tdhr: 0 }; 3],
            rx: [Mailbox { tir: 0, tdtr: 0, tdlr: 0, tdhr: 0 }; 6],
            fd_rx: [[0; 64]; 6],
            fd_len: [0; 6],
            fmr: 0x2A1C_0E01, fm1r: 0, fs1r: 0xFFFF_FFFF, ffa1r: 0, fa1r: 0,
            filter: [0; 56],
            irq_seats: [0; 4], node: 0, tx_held: 0, base: 0,
        }
    }
}

impl Peripheral for Can {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x000 => self.mcr,
            0x004 => self.msr,
            0x008 => self.tsr,
            0x00C => self.rf0r,
            0x010 => self.rf1r,
            0x014 => self.ier,
            0x018 => self.esr_live(),
            0x01C => self.btr,
            0x180..=0x1AC => {
                let i = ((offset - 0x180) / 0x10) as usize;
                if i >= 3 { return 0; }
                match (offset - 0x180) % 0x10 {
                    0x00 => self.tx[i].tir,
                    0x04 => self.tx[i].tdtr,
                    0x08 => self.tx[i].tdlr,
                    0x0C => self.tx[i].tdhr,
                    _ => 0,
                }
            }
            0x1B0..=0x1EC => {
                let off = offset - 0x1B0;
                let m = (off / 0x10) as usize;
                if m >= 6 { return 0; }
                match off % 0x10 {
                    0x00 => self.rx[m].tir,
                    0x04 => self.rx[m].tdtr,
                    0x08 => self.rx[m].tdlr,
                    0x0C => self.rx[m].tdhr,
                    _ => 0,
                }
            }
            0x200 => {
                // CAN2 aperture reads the master's FMR (compat window;
                // silicon CAN2 has no FMR — registers 0x200+ exist only
                // in CAN1 and CAN3, RM0430 §32.9.5).
                if self.node == 2 {
                    match Self::master_snapshot(sys) {
                        Some((_, fmr)) => fmr,
                        None => self.fmr,
                    }
                } else {
                    self.fmr
                }
            }
            0x204 => self.filter_reg_read(sys, 0),
            0x20C => self.filter_reg_read(sys, 1),
            0x214 => self.filter_reg_read(sys, 2),
            0x21C => self.filter_reg_read(sys, 3),
            0x240..=0x31C => {
                let i = ((offset - 0x240) / 4) as usize;
                if self.node == 2 {
                    let (pool, lo, _hi) = self.receive_pool(sys);
                    let g = lo + i / 2;
                    if g >= 28 { 0 } else { pool.words[2 * g + i % 2] }
                } else {
                    self.filter.get(i).copied().unwrap_or(0)
                }
            }
            // ---- FDCAN bit-timing registers (model extension in the FD
            // guard band): NBTP @0x3E0, DBTP @0x3E4 (between F0 slots
            // ending at 0x3E0 and the F1 window at 0x3E8). FDCAN layouts,
            // stored verbatim; cost derived by fd_timing_cost().
            0x3E0 => self.nbtp,
            0x3E4 => self.dbtp,
            // ---- CAN FD payload window (model extension, bxCAN has no FD
            // registers — real FD needs an FDCAN block; this window is the
            // documented emulation surface): F0 slots at 0x320+slot*0x40
            // (0x320/0x360/0x3A0), F1 slot 0 at 0x3E8 (past NBTP/DBTP at
            // 0x3E0/0x3E4), F1 slots 1-2 shadow F0 slot 0/1 (documented
            // alias: the window covers 5 of 6 slots; F1 slot 2 is
            // unreachable — firmware uses FIFO0 for FD, like silicon
            // routes FD traffic to the configured FIFO). 16 LE words per
            // slot (word w at +w*4).
            o if (0x320..0x400).contains(&o) => {
                let (fifo, srel) = if o < 0x3E8 {
                    (0, o - 0x320)
                } else {
                    (1, o - 0x3E8)
                };
                let slot = (srel / 0x40) as usize;
                let word = ((srel % 0x40) / 4) as usize;
                if slot > 2 || word >= 16 {
                    return 0;
                }
                // F1 alias rule (see above): F1 slot s shadows F0 slot s
                // for s in 0..=1; F1 slot 2 reads 0.
                let (rfifo, rslot) = if fifo == 1 {
                    if slot == 2 {
                        return 0;
                    }
                    (0, slot)
                } else {
                    (0, slot)
                };
                let base = word * 4;
                (self.fd_byte(rfifo, rslot, base) as u32)
                    | ((self.fd_byte(rfifo, rslot, base + 1) as u32) << 8)
                    | ((self.fd_byte(rfifo, rslot, base + 2) as u32) << 16)
                    | ((self.fd_byte(rfifo, rslot, base + 3) as u32) << 24)
            }
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x000 => {
                let mask = 0x7F3F;
                self.mcr = (self.mcr & !mask) | (value & mask);
                let inrq = value & 1;
                let sleep = (value >> 1) & 1;
                if inrq != 0 {
                    self.msr |= 1; self.msr &= !2;
                } else {
                    self.msr &= !1; self.msr |= 2;
                }
                if sleep != 0 { self.msr |= 2; }
                else if inrq == 0 { self.msr &= !2; }
            }
            0x004 => self.msr = (self.msr & !0x0C0B) | (value & 0x0C0B),
            0x008 => self.tsr &= !(value & 0x0007_0707),
            0x00C => {
                let rtom = value & 0x10;
                if value & 0x20 != 0 { self.release_fifo(0); }  // RFOM w1c
                self.rf0r = (self.rf0r & 0xFFFF_FFCF) | rtom;   // FMP/FULL/FOVR untouched
                self.fire_interrupts(sys);
            }
            0x010 => {
                let rtom = value & 0x10;
                if value & 0x20 != 0 { self.release_fifo(1); }  // RFOM w1c
                self.rf1r = (self.rf1r & 0xFFFF_FFCF) | rtom;
                self.fire_interrupts(sys);
            }
            0x014 => {
                self.ier = value & 0x7FF;
                self.fire_interrupts(sys);
            }
            // BTR fields (SVD): BRP[9:0] | TS1[19:16] | TS2[23:20] |
            // SJW[25:24] | LBKM[30] | SILM[31]; 29:26 reserved. The old
            // 0x3FFF_FFFF mask dropped both mode bits, so loopback/
            // silent programming read back cleared (§193 residual).
            0x01C => self.btr = value & 0xC3FF_FFFF,
            0x180..=0x1AC => {
                let i = ((offset - 0x180) / 0x10) as usize;
                if i >= 3 { return; }
                match (offset - 0x180) % 0x10 {
                    0x00 => self.tx[i].tir = value,
                    0x04 => self.tx[i].tdtr = value,
                    0x08 => self.tx[i].tdlr = value,
                    0x0C => self.tx[i].tdhr = value,
                    _ => {}
                }
                if (offset - 0x180) % 0x10 == 0 && value & 1 != 0 {
                    if self.msr & 1 == 0 {
                        self.stage_mailbox(i, sys);
                    }
                }
            }
            0x1B0..=0x1EC => {
                let off = offset - 0x1B0;
                let m = (off / 0x10) as usize;
                if m >= 6 { return; }
                match off % 0x10 {
                    0x00 => self.rx[m].tir = value,
                    0x04 => self.rx[m].tdtr = value,
                    0x08 => self.rx[m].tdlr = value,
                    0x0C => self.rx[m].tdhr = value,
                    _ => {}
                }
            }
            0x200 => self.fmr_write(sys, value),
            0x204 => self.filter_reg_write(sys, 0, value),
            0x20C => self.filter_reg_write(sys, 1, value),
            0x214 => self.filter_reg_write(sys, 2, value),
            0x21C => self.filter_reg_write(sys, 3, value),
            0x240..=0x31C => {
                let i = ((offset - 0x240) / 4) as usize;
                if self.node == 2 {
                    // Compat window word -> global bank CANSB + i/2 on the
                    // master's pool (own fields only as fallback, lo=14).
                    let lo = self.window_start(sys);
                    let g = lo + i / 2;
                    if g < 28 {
                        let idx = 2 * g + i % 2;
                        if Self::with_master(sys, |m| m.filter[idx] = value).is_none() {
                            self.filter[idx] = value;
                        }
                    }
                } else if let Some(f) = self.filter.get_mut(i) { *f = value; }
            }
            0x3E0 => self.nbtp = value,
            0x3E4 => self.dbtp = value,
            _ => {}
        }
    }

    fn tick(&mut self, sys: &System) {
        // Resume path for freeze-held TX mailboxes (see tx_held): once
        // unfrozen, stage from the current mailbox registers; System::
        // tick arbitrates right after this, so the frame completes in
        // the same slice. No direct staging while frozen (clock stopped).
        if self.tx_held != 0 && !self.dbg_frozen(sys) {
            let held = std::mem::take(&mut self.tx_held);
            for i in 0..3 {
                if held & (1 << i) != 0 {
                    self.stage_mailbox(i, sys);
                }
            }
        }
    }
}

/// One arbitration round on the shared CAN bus: among all staged frames,
/// the lowest arbitration ID wins (ties: lower node, then mailbox index).
/// The winner's mailbox completes on its node and the frame is delivered to
/// every node's RX that passes its filters (loopback frames only to the
/// transmitting node). Losers are re-staged for the next free round.
pub fn arbitrate_bus(sys: &System) {
    let mut staged = can_take_staged();
    if staged.is_empty() { return; }
    staged.sort_by_key(|f| (f.id, f.node, f.mailbox));
    let winner = staged.remove(0);
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        let Some(can) = b.as_any_mut().downcast_mut::<Can>() else { continue };
        if winner.loopback {
            if can.node == winner.node {
                can.receive_frame(sys, &winner);
            }
        } else {
            can.receive_frame(sys, &winner);
        }
        if can.node == winner.node {
            can.complete_tx(sys, winner.mailbox);
        }
    }
    if !staged.is_empty() {
        can_restage(staged);
    }
}

/// Inject a frame from an external transmitter onto the shared bus. Delivered
/// to every CAN node whose accept filters pass it (real bus broadcast), so the
/// guest's RX FIFO sees it exactly as if another node on the wire sent it.
/// `ext` selects a 29-bit extended ID; `rtr` marks a remote-transmit frame.
pub fn can_inject(sys: &System, id: u32, dlc: u32, data: &[u8], ext: bool, rtr: bool) {
    let mut d = [0u8; 8];
    let n = data.len().min(8);
    d[..n].copy_from_slice(&data[..n]);
    let f = CanFrame {
        node: 0,
        mailbox: 0,
        id,
        ext,
        rtr,
        dlc: dlc.min(8) as u8,
        data: d,
        loopback: false,
        fd: false,
        fd_len: 0,
        fd_data: [0; 64],
    };
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        let Some(can) = b.as_any_mut().downcast_mut::<Can>() else { continue };
        can.receive_frame(sys, &f);
    }
}

/// CAN FD data-length code: classic 0..=8 map 1:1; FD codes 9..=15 map to
/// 12/16/20/24/32/48/64 bytes (ISO 11898-1 Table 8). Values > 15 clamp.
pub fn fd_dlc_to_len(dlc: u8) -> usize {
    match dlc {
        0..=8 => dlc as usize,
        9 => 12, 10 => 16, 11 => 20, 12 => 24, 13 => 32, 14 => 48,
        _ => 64,
    }
}

/// Inject a CAN FD frame from an external transmitter (FDF set, BRS
/// optional). Up to 64 data bytes; `len` over 64 clamps. Delivered through
/// the same filter + FIFO path as classic frames (arbitration on the
/// 11/29-bit ID is identical); the FD payload lands in the per-node FD
/// mailbox window (see `can_fd_read`) and TDTR reports DLC + FDF.
/// `brs` marks bit-rate-switch (data phase at the FD rate — a flag only;
/// the virtual clock has no second bit-time to model).
pub fn can_inject_fd(sys: &System, id: u32, data: &[u8], ext: bool, brs: bool) {
    let mut fd_data = [0u8; 64];
    let n = data.len().min(64);
    fd_data[..n].copy_from_slice(&data[..n]);
    // DLC code for the byte count (smallest code covering n).
    let dlc = if n <= 8 { n as u8 }
    else if n <= 12 { 9 } else if n <= 16 { 10 } else if n <= 20 { 11 }
    else if n <= 24 { 12 } else if n <= 32 { 13 } else if n <= 48 { 14 }
    else { 15 };
    let f = CanFrame {
        node: 0,
        mailbox: 0,
        id,
        ext,
        rtr: false, // FD has no RTR (RRS reserved; RTR frames are classic)
        dlc,
        data: [0; 8],
        loopback: false,
        fd: true,
        fd_len: n as u8,
        fd_data,
    };
    let _ = brs;
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        let Some(can) = b.as_any_mut().downcast_mut::<Can>() else { continue };
        can.receive_frame(sys, &f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::{test_dummy_system, can_stage_tx};
    use std::rc::Rc;

    // The staged TX queue is process-global (shared by the node wrappers),
    // so CAN tests must run serially — otherwise parallel tests steal each
    // other's staged frames mid-arbitration.
    static CAN_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    const CAN1: u32 = 0x4000_6400;
    const CAN2: u32 = 0x4000_6800;

    /// Send a frame from the given node over the real register interface.
    /// Writes TDTR/TDLR/TDHR first, then TIR with TXRQ, returning nothing.
    fn tx_frame(sys: &Rc<System>, base: u32, id: u32, payload: &[u8; 8]) {
        sys.p.write(&sys, base + 0x184, 4, 8);
        let l = payload[0] as u32 | (payload[1] as u32) << 8
            | (payload[2] as u32) << 16 | (payload[3] as u32) << 24;
        let h = payload[4] as u32 | (payload[5] as u32) << 8
            | (payload[6] as u32) << 16 | (payload[7] as u32) << 24;
        sys.p.write(&sys, base + 0x188, 4, l);
        sys.p.write(&sys, base + 0x18C, 4, h);
        sys.p.write(&sys, base + 0x180, 4, (id << 21) | 1); // TIR0 TXRQ
    }

    /// Enable a pass-all filter (bank 0, 32-bit mask mode, FIFO0) + RX irqs.
    /// FMR writes preserve CAN2SB=14 (the reset split): a bare `1`/`0`
    /// write would set CAN2SB=0 (all banks to CAN2) on silicon/RM0090
    /// §32.9.4. For CAN2 these filter writes are the local-alias view
    /// (bank 14) — silicon programs CAN2 filters via the CAN1 block;
    /// the alias is the model's documented compat surface.
    fn enable_rx(sys: &Rc<System>, base: u32) {
        sys.p.write(&sys, base + 0x200, 4, (14 << 8) | 1); // FMR FINIT, CAN2SB=14
        sys.p.write(&sys, base + 0x204, 4, 0);       // FM1R mask mode
        sys.p.write(&sys, base + 0x20C, 4, 0xFFFF_FFFF); // FS1R all 32-bit
        sys.p.write(&sys, base + 0x214, 4, 0);       // FFA1R FIFO0
        sys.p.write(&sys, base + 0x240, 4, 0);       // filter0 id=0
        sys.p.write(&sys, base + 0x244, 4, 0);       // filter0 mask=0 (pass all)
        sys.p.write(&sys, base + 0x21C, 4, 1);       // FA1R bank 0 active
        sys.p.write(&sys, base + 0x200, 4, 14 << 8); // leave FINIT, CAN2SB=14
        sys.p.write(&sys, base + 0x014, 4, 0x7F);    // IER: all TX/RX interrupts
    }

    #[test]
    fn arbitration_lowest_id_wins_and_broadcasts() {
        let _g = CAN_TEST_LOCK.lock().unwrap();
        let sys = test_dummy_system();
        enable_rx(&sys, CAN1);
        enable_rx(&sys, CAN2);
        // Stage node 1 (id 0x300) and node 2 (id 0x200) in the same round.
        tx_frame(&sys, CAN1, 0x300, b"HI-CAN1!");
        tx_frame(&sys, CAN2, 0x200, b"HELLO-2!");
        arbitrate_bus(&sys);
        // 0x200 wins: both nodes have it in RX.
        let r00 = sys.p.read(&sys, CAN1 + 0x00C, 4) & 0x3;
        let r01 = sys.p.read(&sys, CAN2 + 0x00C, 4) & 0x3;
        assert_eq!(r00, 1, "CAN1 FMP0 after win");
        assert_eq!(r01, 1, "CAN2 FMP0 after win");
        let tir1 = sys.p.read(&sys, CAN1 + 0x1B0, 4);
        assert_eq!((tir1 >> 21) & 0x7FF, 0x200, "CAN1 RX id");
        let l = sys.p.read(&sys, CAN1 + 0x1B8, 4);
        assert_eq!(&l.to_le_bytes(), b"HELL", "CAN1 RX data L");
        // Winner (CAN2) completed TX: TXOK0 + TME0 + RQCP0.
        let tsr2 = sys.p.read(&sys, CAN2 + 0x008, 4);
        assert_ne!(tsr2 & (1 << 8), 0, "CAN2 TXOK0");
        assert_ne!(tsr2 & (1 << 16), 0, "CAN2 TME0");
        assert_ne!(tsr2 & (1 << 31), 0, "CAN2 RQCP0");
        // Loser (CAN1) is still pending: no TXOK yet.
        let tsr1 = sys.p.read(&sys, CAN1 + 0x008, 4);
        assert_eq!(tsr1 & (1 << 8), 0, "CAN1 TXOK0 deferred for loser");
        assert_eq!(tsr1 & (1 << 16), 0, "CAN1 TME0 deferred");
        // Next round: loser completes alone and both receive the 0x300 frame.
        arbitrate_bus(&sys);
        let tsr1b = sys.p.read(&sys, CAN1 + 0x008, 4);
        assert_ne!(tsr1b & (1 << 8), 0, "CAN1 TXOK0 after free round");
        assert_ne!(tsr1b & (1 << 16), 0, "CAN1 TME0 after free round");
        let r00b = sys.p.read(&sys, CAN1 + 0x00C, 4) & 0x3;
        assert_eq!(r00b, 2, "CAN1 FMP0 = 2 frames");
    }

    #[test]
    fn loopback_delivers_only_to_sender() {
        let _g = CAN_TEST_LOCK.lock().unwrap();
        let sys = test_dummy_system();
        enable_rx(&sys, CAN1);
        // CAN2 has no filter enabled — remains empty.
        sys.p.write(&sys, CAN2 + 0x21C, 4, 0);
        sys.p.write(&sys, CAN1 + 0x01C, 4, 1 << 30); // BTR LBKM
        tx_frame(&sys, CAN1, 0x123, b"CANLOOP!");
        arbitrate_bus(&sys);
        let r0 = sys.p.read(&sys, CAN1 + 0x00C, 4) & 0x3;
        assert_eq!(r0, 1, "loopback self-delivery");
        let tir = sys.p.read(&sys, CAN1 + 0x1B0, 4);
        assert_eq!((tir >> 21) & 0x7FF, 0x123);
        assert_eq!(sys.p.read(&sys, CAN2 + 0x00C, 4) & 0x3, 0, "peer not delivered");
        let tsr = sys.p.read(&sys, CAN1 + 0x008, 4);
        assert_ne!(tsr & (1 << 16), 0, "loopback TX completes");
    }

    #[test]
    fn btr_lbkm_silm_and_timing_bits_persist() {
        // SVD BTR fields (stm32f407.svd): BRP[9:0], TS1[19:16], TS2[23:20],
        // SJW[25:24], LBKM[30], SILM[31]; 29:26 reserved. The store mask
        // must keep both mode bits (pre-fix 0x3FFF_FFFF dropped LBKM/SILM,
        // so guest loopback programming read back 0).
        let _g = CAN_TEST_LOCK.lock().unwrap();
        let sys = test_dummy_system();
        sys.p.write(&sys, CAN1 + 0x01C, 4, 0xFFFF_FFFF);
        assert_eq!(sys.p.read(&sys, CAN1 + 0x01C, 4), 0xC3FF_FFFF,
            "BTR stores defined fields incl LBKM(30)/SILM(31), drops reserved 29:26");
        // LBKM=1 alone persists (loopback engages off this stored bit).
        sys.p.write(&sys, CAN1 + 0x01C, 4, 0x0012_0014 | (1 << 30));
        let btr = sys.p.read(&sys, CAN1 + 0x01C, 4);
        assert_eq!(btr & (1 << 30), 1 << 30, "LBKM persists on readback");
        assert_eq!(btr & 0x03FF_FFFF, 0x0012_0014, "timing fields persist");
    }

    #[test]
    fn filter_gated_delivery() {
        let _g = CAN_TEST_LOCK.lock().unwrap();
        let sys = test_dummy_system();
        sys.p.write(&sys, CAN1 + 0x200, 4, (14 << 8) | 1); // FINIT, CAN2SB=14
        sys.p.write(&sys, CAN1 + 0x21C, 4, 1);       // bank 0 active
        sys.p.write(&sys, CAN1 + 0x240, 4, 0x300 << 21); // only id 0x300 passes
        sys.p.write(&sys, CAN1 + 0x244, 4, 0x7FF << 21); // mask = STID
        sys.p.write(&sys, CAN1 + 0x20C, 4, 0xFFFF_FFFF); // 32-bit scale
        sys.p.write(&sys, CAN1 + 0x200, 4, 14 << 8);
        sys.p.write(&sys, CAN1 + 0x014, 4, 0x7F);
        tx_frame(&sys, CAN2, 0x200, b"HELLO-2!");
        arbitrate_bus(&sys);
        assert_eq!(sys.p.read(&sys, CAN1 + 0x00C, 4) & 0x3, 0, "unmatched id dropped");
        tx_frame(&sys, CAN2, 0x300, b"HI-CAN1!");
        arbitrate_bus(&sys);
        assert_eq!(sys.p.read(&sys, CAN1 + 0x00C, 4) & 0x3, 1, "matched id delivered");
    }

    #[test]
    fn fifo_release_and_fill_to_overflow() {
        let _g = CAN_TEST_LOCK.lock().unwrap();
        let sys = test_dummy_system();
        enable_rx(&sys, CAN1);
        sys.p.write(&sys, CAN2 + 0x21C, 4, 0);
        for i in 0..3 {
            tx_frame(&sys, CAN2, 0x400 + i, &[i as u8; 8]);
            arbitrate_bus(&sys);
        }
        let fmp = sys.p.read(&sys, CAN1 + 0x00C, 4);
        assert_eq!(fmp & 0x3, 3, "FMP fills to 3");
        assert_eq!(fmp & (1 << 3), 0, "FOVR not yet");
        // 4th frame: FOVR set, FMP stays 3.
        tx_frame(&sys, CAN2, 0x403, &[9; 8]);
        arbitrate_bus(&sys);
        let r = sys.p.read(&sys, CAN1 + 0x00C, 4);
        assert_eq!(r & 0x3, 3);
        assert_ne!(r & (1 << 3), 0, "FOVR0 set on overflow");
        // RFOM release shifts the FIFO.
        sys.p.write(&sys, CAN1 + 0x00C, 4, 0x20);
        let r2 = sys.p.read(&sys, CAN1 + 0x00C, 4);
        assert_eq!(r2 & 0x3, 2, "FMP decremented on RFOM");
        assert_eq!(r2 & 0x4, 0, "FULL0 cleared");
    }

    #[test]
    fn fd_roundtrip_64b_dlc_fdf_window_and_release() {
        use super::{can_inject_fd, fd_dlc_to_len};
        let _g = CAN_TEST_LOCK.lock().unwrap();
        // DLC table pins (ISO 11898-1).
        assert_eq!(fd_dlc_to_len(8), 8);
        assert_eq!(fd_dlc_to_len(9), 12);
        assert_eq!(fd_dlc_to_len(13), 32);
        assert_eq!(fd_dlc_to_len(15), 64);
        let sys = test_dummy_system();
        enable_rx(&sys, CAN1);
        // 64-byte FD frame: first 8 bytes visible in the classic words,
        // full payload in the FD window, TDTR = DLC|FDF.
        let payload: Vec<u8> = (0u8..64).collect();
        can_inject_fd(&sys, 0x123, &payload, false, false);
        let tdtr = sys.p.read(&sys, CAN1 + 0x1B4, 4);
        assert_eq!(tdtr & 0xF, 15, "DLC=15 for 64B, got {tdtr:#x}");
        assert_ne!(tdtr & (1 << 16), 0, "FDF set");
        let tdlr = sys.p.read(&sys, CAN1 + 0x1B8, 4);
        assert_eq!(tdlr, 0x0302_0100, "classic words carry first bytes");
        // FD window via the harness path + via MMIO (F0 base 0x320 /
        // F1 base 0x3A0, slot stride 0x40, 16 LE words per slot).
        assert_eq!(sys.p.can_fd_len(CAN1, 0, 0), 64, "fd_len 64");
        for i in [0usize, 7, 8, 31, 63] {
            assert_eq!(sys.p.can_fd_byte(CAN1, 0, 0, i), i as u8, "fd byte {i}");
            let w = sys.p.read(&sys, CAN1 + 0x320 + (i & !3) as u32, 4);
            assert_eq!(((w >> (8 * (i % 4))) & 0xFF) as u8, i as u8, "mmio fd byte {i}");
        }
        // RFOM release shifts the FD window with the FIFO (oldest gone).
        let p2: Vec<u8> = (100u8..116).collect(); // 16 bytes -> DLC 10
        can_inject_fd(&sys, 0x124, &p2, false, true);
        sys.p.write(&sys, CAN1 + 0x00C, 4, 0x20); // RFOM
        assert_eq!(sys.p.can_fd_len(CAN1, 0, 0), 16, "window shifted to 2nd frame");
        assert_eq!(sys.p.can_fd_byte(CAN1, 0, 0, 0), 100, "2nd frame first byte");
        let tdtr2 = sys.p.read(&sys, CAN1 + 0x1B4, 4);
        assert_eq!(tdtr2 & 0xF, 10, "DLC=10 for 16B");
        // Classic frame after FD: window cleared for that slot.
        tx_frame(&sys, CAN2, 0x200, &[7; 8]);
        arbitrate_bus(&sys);
        sys.p.write(&sys, CAN1 + 0x00C, 4, 0x20); // release the 16B FD frame
        assert_eq!(sys.p.can_fd_len(CAN1, 0, 0), 0, "classic slot has no FD length");
    }

    // F0 shared seat (CEC_CAN=30, SVD-parsed in mod.rs): every event
    // pends vector 30 — never the segregated 19-22 defaults.
    // Fail-pre: without set_irq_seats this pends 19/20/21/22.
    #[test]
    fn shared_seat_pends_vector30_for_all_events() {
        let _g = CAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let mut c = Can::new("CAN").unwrap();
        let can = c.as_any_mut().downcast_mut::<Can>().unwrap();
        can.set_irq_seats([30, 30, 30, 30]);
        assert_eq!(can.irq_seats(), [30, 30, 30, 30]);
        // TX-complete + RX0-nonempty + SCE conditions all live.
        can.ier = 0xFFFF;
        can.tsr |= 1 << 16; // TME0
        can.rf0r |= 1;      // FMP0
        can.esr = 1;        // LEC
        can.fire_interrupts(&sys);
        assert!(sys.p.nvic.borrow().irq_pending(30), "events pend shared CEC_CAN 30");
        for v in [19, 20, 21, 22] {
            assert!(!sys.p.nvic.borrow().irq_pending(v), "never segregated seat {v}");
        }
    }

    // ── CAN2SB split + CAN3 pins (2026-12-15) ──────────────────────────
    // Law: RM0430 §32.9.4/§32.9.5 + Table 219, ST HAL HAL_CAN_ConfigFilter:
    // CAN1/CAN2 share 28 banks via the CAN1 aperture only; CAN1 FMR
    // CANSB[13:8] (SVD CAN2SB, reset 14) splits [0,CANSB)->CAN1,
    // [CANSB,28)->CAN2. CAN3 is a single/master bxCAN with its own 14
    // banks (no CAN3SB field exists).

    /// Write CANSB via the CAN1 (master) aperture, HAL RMW style values.
    fn set_cansb(sys: &Rc<System>, cansb: u32) {
        sys.p.write(&sys, CAN1 + 0x200, 4, (cansb << 8) | 1); // FINIT|CANSB
        sys.p.write(&sys, CAN1 + 0x200, 4, cansb << 8);        // leave FINIT
    }

    /// Configure one GLOBAL bank via the CAN1 aperture (HAL style):
    /// 32-bit mask mode, mask=0 (pass all), FIFO0, active.
    fn global_bank_passall(sys: &Rc<System>, bank: u32) {
        sys.p.write(&sys, CAN1 + 0x200, 4, (14 << 8) | 1); // FINIT (CANSB=14 kept sane)
        let bit = 1u32 << bank;
        let fa = sys.p.read(&sys, CAN1 + 0x21C, 4);
        sys.p.write(&sys, CAN1 + 0x21C, 4, fa & !bit); // deactivate while configuring
        sys.p.write(&sys, CAN1 + 0x204, 4, sys.p.read(&sys, CAN1 + 0x204, 4) & !bit); // mask mode
        let fs = sys.p.read(&sys, CAN1 + 0x20C, 4);
        sys.p.write(&sys, CAN1 + 0x20C, 4, fs | bit); // 32-bit scale
        let ffa = sys.p.read(&sys, CAN1 + 0x214, 4);
        sys.p.write(&sys, CAN1 + 0x214, 4, ffa & !bit); // FIFO0
        sys.p.write(&sys, CAN1 + 0x240 + bank * 8, 4, 0);     // id = 0
        sys.p.write(&sys, CAN1 + 0x240 + bank * 8 + 4, 4, 0); // mask = 0
        let fa = sys.p.read(&sys, CAN1 + 0x21C, 4);
        sys.p.write(&sys, CAN1 + 0x21C, 4, fa | bit); // activate
        sys.p.write(&sys, CAN1 + 0x200, 4, 14 << 8); // leave FINIT, CANSB=14
    }

    fn fmp0(sys: &Rc<System>, base: u32) -> u32 {
        sys.p.read(&sys, base + 0x00C, 4) & 0x3
    }

    #[test]
    fn fmr_cansb_field_stored_and_reset_is_14() {
        let _g = CAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        let reset = sys.p.read(&sys, CAN1 + 0x200, 4);
        assert_eq!((reset >> 8) & 0x3F, 14, "reset CANSB=14 (FMR 0x2A1C0E01), got {reset:#x}");
        assert_ne!(reset & 1, 0, "reset FINIT=1");
        // Written CANSB must stick (pre-fix: fmr = value & 0x3F dropped it).
        set_cansb(&sys, 20);
        let v = sys.p.read(&sys, CAN1 + 0x200, 4);
        assert_eq!((v >> 8) & 0x3F, 20, "written CANSB=20 readback, got {v:#x}");
        assert_eq!(v & 1, 0, "FINIT cleared after leaving init");
        // COMPAT (documented): a FINIT-only full write (CANSB field 0, the
        // in-tree bare-metal style) leaves the programmed split untouched.
        sys.p.write(&sys, CAN1 + 0x200, 4, 1);
        let v = sys.p.read(&sys, CAN1 + 0x200, 4);
        assert_eq!((v >> 8) & 0x3F, 20, "CANSB=0 write keeps split (compat), got {v:#x}");
        assert_ne!(v & 1, 0, "FINIT set by the FINIT-only write");
    }

    #[test]
    fn cansb_split_boundary_gates_acceptance_per_owner() {
        let _g = CAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        // Split at 20: CAN1 owns banks 0..19, CAN2 owns 20..27.
        set_cansb(&sys, 20);
        // Only bank 19 (CAN1-owned, configured via CAN1 aperture) active.
        global_bank_passall(&sys, 19);
        set_cansb(&sys, 20);
        can_inject(&sys, 0x111, 2, b"AB", false, false);
        assert_eq!(fmp0(&sys, CAN1), 1, "bank19 < CANSB=20 accepts for CAN1");
        assert_eq!(fmp0(&sys, CAN2), 0, "bank19 must not accept for CAN2");
        // Release + reconfigure: only bank 20 (CAN2-owned) active.
        sys.p.write(&sys, CAN1 + 0x200, 4, (20 << 8) | 1);
        sys.p.write(&sys, CAN1 + 0x21C, 4, 0); // all banks off (FINIT clear side effect aside)
        sys.p.write(&sys, CAN1 + 0x200, 4, 20 << 8);
        sys.p.write(&sys, CAN1 + 0x00C, 4, 0x20); // RFOM release CAN1 FIFO
        global_bank_passall(&sys, 20);
        set_cansb(&sys, 20);
        can_inject(&sys, 0x222, 2, b"CD", false, false);
        assert_eq!(fmp0(&sys, CAN2), 1, "bank20 >= CANSB=20 accepts for CAN2");
        assert_eq!(fmp0(&sys, CAN1), 0, "bank20 must not accept for CAN1");
    }

    #[test]
    fn can2_window_aperture_shares_pool_at_cansb() {
        let _g = CAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        // Legacy in-tree style: configure CAN2 via its own aperture local
        // bank 0. With reset CANSB=14 that is global bank 14 in the shared
        // pool (visible through the CAN1 aperture — pre-fix private copies
        // kept CAN1's FA1R bit14 at 0).
        enable_rx(&sys, CAN2);
        let fa1 = sys.p.read(&sys, CAN1 + 0x21C, 4);
        assert_ne!(fa1 & (1 << 14), 0, "CAN2-window bank0 lands on global bank14, CAN1 FA1R={fa1:#x}");
        can_inject(&sys, 0x123, 8, b"CANLOOP!", false, false);
        assert_eq!(fmp0(&sys, CAN2), 1, "CAN2 receives via its window bank");
        assert_eq!(fmp0(&sys, CAN1), 0, "CAN1 has no active bank (bank0 unconfigured)");
    }

    #[test]
    fn can3_claimed_on_f413_with_own_14_banks() {
        let _g = CAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use crate::ext_devices::ExtDevices;
        let ext = ExtDevices::default();
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f413.svd"),
            crate::system::dummy_gpio(),
            &ext,
        );
        let sys = crate::system::test_system_with_peripherals(p);
        const CAN3: u32 = 0x4000_6C00;
        // Slot claims as a Can node 3 with SVD seats 74..77.
        let slot = sys.p.peripherals.iter().find(|s| s.start == CAN3)
            .expect("CAN3 slot must claim at 0x40006C00 on the F413 map");
        {
            let mut b = slot.peripheral.borrow_mut();
            let c = b.as_any_mut().downcast_mut::<Can>().expect("CAN3 slot is a Can");
            assert_eq!(c.node(), 3, "CAN3 node id");
            assert_eq!(c.irq_seats(), [74, 75, 76, 77], "F413 CAN3 SVD seats");
        }
        // CAN3 bank 13 (last of its dedicated 14) pass-all via its aperture.
        sys.p.write(&sys, CAN3 + 0x200, 4, 1); // FINIT (own FMR)
        sys.p.write(&sys, CAN3 + 0x204, 4, 0);
        sys.p.write(&sys, CAN3 + 0x20C, 4, 0xFFFF_FFFF);
        sys.p.write(&sys, CAN3 + 0x214, 4, 0);
        sys.p.write(&sys, CAN3 + 0x240 + 13 * 8, 4, 0);
        sys.p.write(&sys, CAN3 + 0x240 + 13 * 8 + 4, 4, 0);
        sys.p.write(&sys, CAN3 + 0x21C, 4, 1 << 13);
        sys.p.write(&sys, CAN3 + 0x200, 4, 0);
        can_inject(&sys, 0x321, 2, b"XY", false, false);
        assert_eq!(fmp0(&sys, CAN3), 1, "CAN3 bank13 accepts");
        assert_eq!(fmp0(&sys, CAN1), 0, "CAN3 bank must not leak into CAN1");
        assert_eq!(fmp0(&sys, CAN2), 0, "CAN3 bank must not leak into CAN2");
        // Bank 14 does not exist on CAN3 (single-CAN 14-bank law): even if
        // configured+activated via the aperture, it must never accept.
        sys.p.write(&sys, CAN3 + 0x00C, 4, 0x20); // release FIFO0
        sys.p.write(&sys, CAN3 + 0x21C, 4, (1 << 13) | (1 << 14));
        sys.p.write(&sys, CAN3 + 0x240 + 14 * 8, 4, 0);
        sys.p.write(&sys, CAN3 + 0x240 + 14 * 8 + 4, 4, 0);
        sys.p.write(&sys, CAN3 + 0x21C, 4, 1 << 14); // only bank14 active now
        can_inject(&sys, 0x322, 2, b"ZW", false, false);
        assert_eq!(fmp0(&sys, CAN3), 0, "CAN3 has no bank14 (14 dedicated banks)");
    }

    #[test]
    fn can3_claimed_f767_tx_and_cansb28_all_to_can1() {
        let _g = CAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use crate::ext_devices::ExtDevices;
        let ext = ExtDevices::default();
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f767.svd"),
            crate::system::dummy_gpio(),
            &ext,
        );
        let sys = crate::system::test_system_with_peripherals(p);
        const CAN3: u32 = 0x4000_3400;
        let slot = sys.p.peripherals.iter().find(|s| s.start == CAN3)
            .expect("CAN3 slot must claim at 0x40003400 on the F767 map");
        {
            let mut b = slot.peripheral.borrow_mut();
            let c = b.as_any_mut().downcast_mut::<Can>().expect("CAN3 slot is a Can");
            assert_eq!(c.node(), 3, "CAN3 node id");
            assert_eq!(c.irq_seats(), [104, 105, 106, 107], "F767 CAN3 SVD seats");
        }
        // TX from CAN3 arbitrates/completes on the shared bus model.
        tx_frame(&sys, CAN3, 0x210, b"F767-TX!");
        arbitrate_bus(&sys);
        let tsr3 = sys.p.read(&sys, CAN3 + 0x008, 4);
        assert_ne!(tsr3 & (1 << 16), 0, "CAN3 TX completes (TME0)");
        assert_ne!(tsr3 & (1 << 8), 0, "CAN3 TXOK0 set");
        // CANSB=28 extreme (RM0090 §32.9.4): every bank belongs to CAN1.
        set_cansb(&sys, 28);
        global_bank_passall(&sys, 27); // last bank, CAN1-owned at sb=28
        set_cansb(&sys, 28);
        can_inject(&sys, 0x777, 2, b"HI", false, false);
        assert_eq!(fmp0(&sys, CAN1), 1, "CANSB=28: bank27 accepts for CAN1");
        assert_eq!(fmp0(&sys, CAN2), 0, "CANSB=28: CAN2 owns no banks");
    }

    // ── DBGMCU CAN3 freeze consumer (2026-12-15, §165 residual) ───────
    // Law: ST CMSIS headers — F413 DBG_CAN3_STOP = APB1_FZ bit27;
    // F765/F767/F769 = APB1_FZ bit13 (bit-position pin lives in
    // dbgmcu.rs). While halted+frozen the CAN3 clock is stopped: frames
    // are not received, and a TX request is held (TXRQ latched, mailbox
    // busy) until the core resumes, when it stages and completes.
    #[test]
    fn can3_freeze_gates_rx_and_holds_tx_until_resume() {
        let _g = CAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use crate::ext_devices::ExtDevices;
        let ext = ExtDevices::default();
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f413.svd"),
            crate::system::dummy_gpio(),
            &ext,
        );
        let sys = crate::system::test_system_with_peripherals(p);
        const CAN3: u32 = 0x4000_6C00;
        const DBG: u32 = 0xE004_2000;
        enable_rx(&sys, CAN3);
        // Control: unfrozen CAN3 receives.
        can_inject(&sys, 0x321, 2, b"XY", false, false);
        assert_eq!(fmp0(&sys, CAN3), 1, "control: CAN3 receives unfrozen");
        sys.p.write(&sys, CAN3 + 0x00C, 4, 0x20); // RFOM release FIFO0
        // Halt + F413 CAN3 freeze bit (APB1_FZ bit27).
        sys.p.write(&sys, DBG + 0x08, 4, 1 << 27);
        crate::peripherals::dbgmcu::dbgmcu_set_halt(true);
        can_inject(&sys, 0x322, 2, b"ZW", false, false);
        let frozen_fmp = fmp0(&sys, CAN3);
        // TX request while frozen: latched/busy, not staged — arbitration
        // must not complete it.
        tx_frame(&sys, CAN3, 0x210, b"F413-TX!");
        arbitrate_bus(&sys);
        let frozen_tsr = sys.p.read(&sys, CAN3 + 0x008, 4);
        // Resume (freeze bit stays set; halt alone gates): the held TX
        // stages on tick and completes in the same tick's arbitration.
        crate::peripherals::dbgmcu::dbgmcu_set_halt(false);
        sys.tick();
        let resumed_tsr = sys.p.read(&sys, CAN3 + 0x008, 4);
        // The resumed TX frame also lands in CAN3's own RX FIFO (the bus
        // model delivers the winner to every node) — FMP0=1 from it.
        let echo_fmp = fmp0(&sys, CAN3);
        // RX works again after resume.
        can_inject(&sys, 0x323, 2, b"OK", false, false);
        let resumed_fmp = fmp0(&sys, CAN3);
        crate::peripherals::dbgmcu::dbgmcu_set_halt(false);
        assert_eq!(frozen_fmp, 0, "frozen CAN3 clock must not receive");
        assert_eq!(frozen_tsr & (1 << 16), 0, "frozen CAN3 TX held (TME0 clear)");
        assert_ne!(frozen_tsr & (1 << 0), 0, "TXRQ0 latched while held");
        assert_ne!(resumed_tsr & (1 << 16), 0, "held TX completes after resume (TME0)");
        assert_ne!(resumed_tsr & (1 << 8), 0, "held TX completes after resume (TXOK0)");
        assert_eq!(echo_fmp, 1, "resumed TX delivered to CAN3 RX FIFO");
        assert_eq!(resumed_fmp, 2, "CAN3 receives injected frames again after resume");
    }

    // ── FINIT reception gate (RM0090 §32.4.1) ─────────────────────────
    // "Note: When FINIT=1, CAN reception is deactivated." Frames arriving
    // while FINIT=1 are lost (no FIFO store, no RX flags); FINIT entry
    // must NOT clear the filter configuration (§165 silicon law).
    #[test]
    fn finit_gates_reception_until_cleared() {
        let _g = CAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        enable_rx(&sys, CAN1); // pass-all bank0, FINIT left 0
        // Control: FINIT=0 receives.
        can_inject(&sys, 0x120, 2, b"OK", false, false);
        assert_eq!(fmp0(&sys, CAN1), 1, "control: FINIT=0 receives");
        sys.p.write(&sys, CAN1 + 0x00C, 4, 0x20); // RFOM release
        // Enter FINIT: reception deactivated.
        sys.p.write(&sys, CAN1 + 0x200, 4, (14 << 8) | 1);
        can_inject(&sys, 0x123, 2, b"AB", false, false);
        assert_eq!(sys.p.read(&sys, CAN1 + 0x00C, 4), 0,
            "FINIT=1: injected frame lost, no RX flags");
        // Loopback TX under FINIT completes but self-reception is gated.
        sys.p.write(&sys, CAN1 + 0x01C, 4, 1 << 30);
        tx_frame(&sys, CAN1, 0x124, b"LOOPBACK");
        arbitrate_bus(&sys);
        assert_eq!(fmp0(&sys, CAN1), 0, "FINIT=1: loopback frame not stored");
        assert_ne!(sys.p.read(&sys, CAN1 + 0x008, 4) & (1 << 16), 0,
            "TX still completes under FINIT (reception-only gate)");
        // FINIT entry did not clear the filter configuration.
        assert_ne!(sys.p.read(&sys, CAN1 + 0x21C, 4) & 1, 0,
            "FINIT entry keeps filter config (FA1R bank0)");
        // Leave FINIT: the same injection now lands.
        sys.p.write(&sys, CAN1 + 0x200, 4, 14 << 8);
        can_inject(&sys, 0x125, 2, b"CD", false, false);
        assert_eq!(fmp0(&sys, CAN1), 1, "FINIT=0: reception resumes");
        assert_eq!((sys.p.read(&sys, CAN1 + 0x1B0, 4) >> 21) & 0x7FF, 0x125);
    }

    #[test]
    fn finit_gates_can2_via_master_fmr() {
        let _g = CAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sys = test_dummy_system();
        enable_rx(&sys, CAN2); // window bank14 pass-all, FINIT left 0
        can_inject(&sys, 0x120, 2, b"OK", false, false);
        assert_eq!(fmp0(&sys, CAN2), 1, "control: CAN2 receives with FINIT=0");
        sys.p.write(&sys, CAN2 + 0x00C, 4, 0x20); // RFOM release
        // FINIT lives in the CAN1 (master) FMR on dual-CAN silicon; the
        // CAN2 compat window mirrors onto it.
        sys.p.write(&sys, CAN1 + 0x200, 4, (14 << 8) | 1);
        can_inject(&sys, 0x126, 2, b"EF", false, false);
        assert_eq!(fmp0(&sys, CAN2), 0, "FINIT=1 (master FMR): CAN2 reception gated");
        sys.p.write(&sys, CAN1 + 0x200, 4, 14 << 8);
        can_inject(&sys, 0x127, 2, b"GH", false, false);
        assert_eq!(fmp0(&sys, CAN2), 1, "FINIT cleared: CAN2 receives again");
    }
}