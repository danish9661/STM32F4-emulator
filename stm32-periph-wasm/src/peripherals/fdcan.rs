//! STM32 FDCAN (Bosch M_CAN) — STM32G474 FDCAN1/2 and STM32H743
//! FDCAN1/2 share this model; the register map differs between the two
//! families (G4 has the compact map with fixed message-RAM layout, H7
//! has programmable RAM start addresses), so the variant is selected
//! by the slot base in mod.rs (`set_variant`), the same way HRTIM
//! seats its IRQ table.
//!
//! Sources (register/bit/element values cite these, per repo discipline):
//! - G474 SVD `site/vendor/stm32g474.svd`: FDCAN1 @0x40006400
//!   (IRQ 21/22), FDCAN2 @0x40006800 (IRQ 86/87), both derived from the
//!   "FDCAN" definition @0x4000A400 whose 0x400-byte block is the
//!   message-RAM window (SRAMCAN_BASE, see below). FDCAN3 in the SVD is
//!   a family-superset artifact (no G474 silicon) and stays unclaimed.
//! - H743 SVD `site/vendor/stm32h743.svd`: FDCAN1 @0x4000A000
//!   (IRQ 19/21), FDCAN2 @0x4000A400 (IRQ 20/22); CAN_CCU @0x4000A800
//!   stays a benign hole (clock-calibration unit, not modeled).
//! - CMSIS headers (Arduino core 2.12.0): `SRAMCAN_BASE` =
//!   APB1+0xA400 (G4) / D2_APB1+0xAC00 (H7); G4 fixed RAM layout and
//!   element sizes from `stm32g4xx_hal_fdcan.c` (SRAMCAN_FLSSA/FLESA/
//!   RF0SA/RF1SA/TEFSA/TFQSA byte offsets: std filters 28x4B @0,
//!   ext filters 8x8B, RxFIFO0/1 3x72B, TxEventFIFO 3x8B,
//!   TxFIFO/Queue 3x72B, node stride 0x350 B).
//! - HAL element builders (`FDCAN_CopyMessageToRAM`,
//!   `HAL_FDCAN_ConfigFilter`, `HAL_FDCAN_GetRxMessage` in
//!   stm32g4xx_hal_fdcan.c): element word0 = ESI(31)|XTD(30)|RTR(29)|
//!   ID (std ID at bits 28:18, ext at 28:0); word1 (TX) = MM[31:24]|
//!   EFC(23)|FDF(21)|BRS(20)|DLC[19:16]; word1 (RX) = ANMF(31)|
//!   FIDX[30:24]|FDF(21)|BRS(20)|DLC[19:16]|TS[15:0]. Standard filter
//!   word = SFT[31:30]|SFEC[29:27]|SFID1[26:16]|SFID2[10:0];
//!   extended filter words = EFEC[31:29]|EFID1[28:0], EFT[31:30]|
//!   EFID2[28:0]. SFEC/EFEC: 1/4/5 -> FIFO0, 2/6 -> FIFO1, 3 reject,
//!   0/7 disabled. SFT: 0 mask, 1 list, 2 range (3 = swapped range).
//!   EFT: 0 mask, 1 list-ID1, 2 list-ID2, 3 range.
//!
//! Modeled datapath:
//! - Message RAM: internal word array per node, exposed to the guest
//!   through a second MMIO slot at the SRAMCAN_BASE seat (G4:
//!   0x4000A400 + node*0x350; H7: 0x4000AC00 + node*0x1400) sharing the
//!   node core with the register slot — HAL writes filters/elements
//!   through pointers into this window exactly like silicon.
//! - Filters: dedicated standard/extended lists from RAM (counts and
//!   start addresses per variant above), then the RXGFC global filter
//!   (ANFS/ANFE non-matching actions, RRFE/RRFS remote rejection).
//! - RX FIFO0/1: ring put/get/fill in RAM elements, RXFxS status
//!   composed live, RXFxA acknowledgement advances the get index,
//!   overwrite mode (RXGFC F0OM/F1OM) vs block+RFxL on full.
//! - TX: TXBAR staging reads the element from RAM, computes the wire
//!   cost from NBTP/DBTP (real M_CAN field layout; arbitration bytes
//!   at nominal rate, FD payload at data rate iff BRS — the same
//!   two-rate split as can.rs `fd_frame_cost`), and defers completion
//!   to the shared bus arbitration in `arbitrate_bus` (called from
//!   WasmSystem::tick): lowest arbitration ID wins (11-bit base ID,
//!   then IDE, then extended ID, then node/buffer), losers restage.
//!   Completion sets TXBTO + IR.TC (+ Tx Event FIFO element when the
//!   element's EFC bit is set). TXBCR cancels a pending request.
//!   Internal loopback (TEST.LBCK) delivers only to the sender;
//!   otherwise a frame is stored by every *other* node (the sender
//!   sees only its TX completion, like M_CAN).
//! - Errors: ECR TEC/REC/CEL + PSR LEC/DLEC/EW/EP/BO composed live.
//!   Harness error events (`fdcan_note_error`) add TEC+8 and latch the
//!   code (bxCAN can.rs precedent); TEC>255 enters bus-off (PSR.BO,
//!   IR.BO, CCCR.INIT auto-set — documented simplification of the
//!   bus-off recovery sequence; clearing it via INIT 1->0 or the
//!   harness recover flag restarts the counters). REC stays 0 in this
//!   model (no RX error source is stimulated).
//! - IRQs: two lines (IT0/IT1) per ILS group routing and ILE enables;
//!   IE gates per-flag. HPMS tracks the last stored RX descriptor.
//!
//! Documented simplifications/stores:
//! - H7 TTAN registers (0x100..0x144, 0x300) and other unnamed offsets
//!   are plain stores. CAN_CCU (H7 clock calibration) unmodeled.
//! - RX timestamp (TS) = TSCV low bits at delivery; TSCV advances in
//!   tick() at 1/16 instruction rate (documented approximation).
//! - Tx FIFO/Queue ordering: TXFQS put/free indices are modeled as a
//!   free-running put counter over the FIFO buffer range; dedicated
//!   buffers (H7 TXBC NDTB) share the same staging path.
//! - When H7 RAM-offset registers are all zero (unprogrammed), the
//!   G4 fixed layout is used so zero-config probes work (documented
//!   fallback; HAL always programs the H7 offsets).
//! - No bxCAN<->FDCAN interop: no shipping chip carries both, and the
//!   two buses arbitrate independently.

use super::{Peripheral, Peripherals};
use crate::peripherals::can::fd_dlc_to_len;
use crate::system::{instruction_count, System};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq)]
pub enum Variant {
    G4,
    H7,
}

struct Staged {
    node: u8,
    buf: u32,
    id: u32,
    ext: bool,
    rtr: bool,
    fd: bool,
    brs: bool,
    dlc: u8,
    len: u8,
    data: [u8; 64],
    due: u64,
    loopback: bool,
    efc: bool,
    mm: u8,
}

static FDCAN_STAGED: Mutex<Vec<Staged>> = Mutex::new(Vec::new());

pub fn fdcan_clear_staged() {
    FDCAN_STAGED.lock().unwrap().clear();
}

fn arb_key(f: &Staged) -> (u32, u32, u32, u8, u32) {
    let base = if f.ext { (f.id >> 18) & 0x7FF } else { f.id & 0x7FF };
    (base, f.ext as u32, if f.ext { f.id } else { 0 }, f.node, f.buf)
}

/// FDCAN wire-time cost in virtual instructions from the real NBTP/
/// DBTP layouts (NBTP: NTSEG2[6:0], NTSEG1[15:8], NBRP[24:16],
/// NSJW[31:25]; DBTP: DSJW[3:0], DTSEG2[6:4], DTSEG1[12:8],
/// DBRP[20:16]). Zero register = unprogrammed reset costs
/// (nominal 500 kbit/s, data 2 Mbit/s equivalents, can.rs precedent).
fn frame_cost(nbtp: u32, dbtp: u32, fd: bool, brs: bool, payload: usize) -> u64 {
    fn per_byte_nom(reg: u32) -> u64 {
        if reg == 0 { return 336 * 8; }
        let brp = ((reg >> 16) & 0x1FF) as u64;
        let t1 = ((reg >> 8) & 0xFF) as u64;
        let t2 = (reg & 0x7F) as u64;
        (brp + 1) * (1 + t1 + t2).max(1) * 8
    }
    fn per_byte_data(reg: u32) -> u64 {
        if reg == 0 { return 84 * 8; }
        let brp = ((reg >> 16) & 0x1F) as u64;
        let t1 = ((reg >> 8) & 0x1F) as u64;
        let t2 = ((reg >> 4) & 0xF) as u64;
        (brp + 1) * (1 + t1 + t2).max(1) * 8
    }
    let nom = per_byte_nom(nbtp);
    let arb = 8 * nom;
    if !fd {
        return arb + payload as u64 * nom;
    }
    let rate = if brs { per_byte_data(dbtp) } else { nom };
    arb + payload as u64 * rate
}

pub struct Core {
    variant: Variant,
    node: u8,
    irq0: i32,
    irq1: i32,
    // stored configuration registers
    cccr: u32,
    nbtp: u32,
    dbtp: u32,
    test: u32,
    tscc: u32,
    tscv: u16,
    tscv_last: u64,
    tocc: u32,
    rwd: u32,
    tdcr: u32,
    ckdiv: u32,
    ie: u32,
    ils: u32,
    ile: u32,
    rxgfc: u32,
    xidam: u32,
    sidfc: u32,
    xidfc: u32,
    rxf0c: u32,
    rxf1c: u32,
    rxbc: u32,
    rxesc: u32,
    txesc: u32,
    txbc: u32,
    txefc: u32,
    txbtie: u32,
    txbcie: u32,
    store: [u32; 96], // unnamed/TT window documented stores
    // live state
    ir: u32,
    tec: u32,
    rec: u32,
    cel: u32,
    lec: u32,
    dlec: u32,
    busoff: bool,
    rx_put: [usize; 2],
    rx_get: [usize; 2],
    rx_fill: [usize; 2],
    rx_lost: [bool; 2],
    txev_put: usize,
    txev_get: usize,
    txev_fill: usize,
    tx_pending: u32,
    txbto: u32,
    txbcf: u32,
    tx_put_next: u32,
    hpms: u32,
    ram: Vec<u32>,
}

const G4_RAM_WORDS: usize = 0x350 / 4;
const H7_RAM_WORDS: usize = 0x1400 / 4;
/// G4 fixed layout (words): see header.
const G4_STD_OFF: usize = 0;
const G4_EXT_OFF: usize = 28;
const G4_RX0_OFF: usize = 44;
const G4_RX1_OFF: usize = 98;
const G4_TXEV_OFF: usize = 152;
const G4_TX_OFF: usize = 158;
const G4_ELEM_WORDS: usize = 18;

impl Core {
    fn new(node: u8, variant: Variant, irq0: i32, irq1: i32) -> Self {
        let words = match variant { Variant::G4 => G4_RAM_WORDS, Variant::H7 => H7_RAM_WORDS };
        Self {
            variant, node, irq0, irq1,
            cccr: 1, // INIT set at reset
            nbtp: 0, dbtp: 0, test: 0, tscc: 0, tscv: 0, tscv_last: instruction_count(), tocc: 0, rwd: 0,
            tdcr: 0, ckdiv: 0, ie: 0, ils: 0, ile: 0, rxgfc: 0, xidam: 0,
            sidfc: 0, xidfc: 0, rxf0c: 0, rxf1c: 0, rxbc: 0, rxesc: 0,
            txesc: 0, txbc: 0, txefc: 0, txbtie: 0, txbcie: 0,
            store: [0; 96],
            ir: 0, tec: 0, rec: 0, cel: 0, lec: 0, dlec: 0, busoff: false,
            rx_put: [0; 2], rx_get: [0; 2], rx_fill: [0; 2], rx_lost: [false; 2],
            txev_put: 0, txev_get: 0, txev_fill: 0,
            tx_pending: 0, txbto: 0, txbcf: 0, tx_put_next: 0, hpms: 0,
            ram: vec![0; words],
        }
    }

    fn h7_programmed(&self) -> bool {
        self.sidfc != 0 || self.xidfc != 0 || self.rxf0c != 0 || self.rxf1c != 0 || self.txbc != 0 || self.txefc != 0
    }

    fn addr2word(reg: u32) -> usize {
        ((reg & 0xFFFC) >> 2) as usize
    }

    fn std_off(&self) -> (usize, usize) {
        if self.variant == Variant::H7 && self.h7_programmed() {
            (Self::addr2word(self.sidfc), ((self.sidfc >> 16) & 0xFF) as usize)
        } else {
            (G4_STD_OFF, 28)
        }
    }
    fn ext_off(&self) -> (usize, usize) {
        if self.variant == Variant::H7 && self.h7_programmed() {
            (Self::addr2word(self.xidfc), ((self.xidfc >> 16) & 0xFF) as usize)
        } else {
            (G4_EXT_OFF, 8)
        }
    }
    fn ds_bytes(code: u32) -> usize {
        [8, 12, 16, 20, 24, 32, 48, 64][(code & 7) as usize]
    }
    fn rx_elem_words(&self, fifo: usize) -> usize {
        if self.variant == Variant::H7 && self.h7_programmed() {
            let code = if fifo == 0 { self.rxesc & 7 } else { (self.rxesc >> 4) & 7 };
            2 + Self::ds_bytes(code) / 4
        } else {
            G4_ELEM_WORDS
        }
    }
    fn rx_fifo(&self, fifo: usize) -> (usize, usize) {
        if self.variant == Variant::H7 && self.h7_programmed() {
            if fifo == 0 {
                (Self::addr2word(self.rxf0c), ((self.rxf0c >> 16) & 0xFF) as usize)
            } else {
                (Self::addr2word(self.rxf1c), ((self.rxf1c >> 16) & 0x7F) as usize)
            }
        } else if fifo == 0 {
            (G4_RX0_OFF, 3)
        } else {
            (G4_RX1_OFF, 3)
        }
    }
    fn txev_area(&self) -> (usize, usize) {
        if self.variant == Variant::H7 && self.h7_programmed() {
            (Self::addr2word(self.txefc), ((self.txefc >> 16) & 0x3F) as usize)
        } else {
            (G4_TXEV_OFF, 3)
        }
    }
    fn tx_area(&self) -> (usize, usize, usize) {
        // (base word, total buffers, first FIFO buffer index)
        if self.variant == Variant::H7 && self.h7_programmed() {
            let ded = ((self.txbc >> 16) & 0x3F) as usize;
            let fifo = ((self.txbc >> 24) & 0x3F) as usize;
            (Self::addr2word(self.txbc), ded + fifo, ded)
        } else {
            (G4_TX_OFF, 3, 0)
        }
    }
    fn tx_elem_words(&self) -> usize {
        if self.variant == Variant::H7 && self.h7_programmed() {
            2 + Self::ds_bytes(self.txesc & 7) / 4
        } else {
            G4_ELEM_WORDS
        }
    }
    fn tfqm(&self) -> bool {
        // TXBC.TFQM: bit24 G4, bit30 H7.
        if self.variant == Variant::H7 { (self.txbc >> 30) & 1 != 0 } else { (self.txbc >> 24) & 1 != 0 }
    }

    fn ram_rd(&self, idx: usize) -> u32 {
        self.ram.get(idx).copied().unwrap_or(0)
    }
    fn ram_wr(&mut self, idx: usize, v: u32) {
        if idx < self.ram.len() {
            self.ram[idx] = v;
        }
    }

    fn pend(&self, sys: &System) {
        // ILS group routing: bit groups map IR bits to line1 when the
        // group's ILS bit is set; ILE enables each line (1 = enabled).
        fn group(bit: u32) -> u32 {
            match bit {
                0..=2 => 0,   // RF0
                3..=5 => 1,   // RF1
                6..=8 => 2,   // HPM/TC/TCF (SMSG)
                9..=13 => 3,  // TFE/TEF/TSW (TFERR)
                14..=15 | 20 => 4, // MRAF/TOO/WDI (MISC)
                16..=19 => 5, // ELO/EP/EW/BO (BERR)
                _ => 6,       // PEA/PED/ARA (PERR)
            }
        }
        let mut l0: u32 = 0;
        let mut l1: u32 = 0;
        let mut bits = self.ir & self.ie;
        let mut b = 0u32;
        while bits != 0 {
            if bits & 1 != 0 {
                if (self.ils >> group(b)) & 1 != 0 { l1 |= 1 << b; } else { l0 |= 1 << b; }
            }
            bits >>= 1;
            b += 1;
        }
        if l0 != 0 && self.ile & 1 != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(self.irq0);
        }
        if l1 != 0 && self.ile & 2 != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(self.irq1);
        }
    }

    fn ecr(&self) -> u32 {
        let tec = self.tec.min(255);
        let rec = self.rec.min(127);
        let rp = if self.rec > 127 { 1 } else { 0 };
        tec | (rec << 8) | (rp << 15) | (self.cel.min(255) << 16)
    }

    fn psr(&self) -> u32 {
        let act: u32 = if self.busoff {
            3
        } else if self.tec > 127 || self.rec > 127 {
            2
        } else if self.tec > 96 || self.rec > 96 {
            1
        } else {
            0
        };
        let ep = if self.tec > 127 || self.rec > 127 { 1 } else { 0 };
        let ew = if self.tec > 96 || self.rec > 96 { 1 } else { 0 };
        let bo = if self.busoff { 1 } else { 0 };
        self.lec | (act << 3) | (ep << 5) | (ew << 6) | (bo << 7) | (self.dlec << 8)
    }

    /// Harness error event (fdcan_note_error analogue).
    pub fn note_error(&mut self, sys: &System, lec: u8, data_phase: bool, recover: bool) {
        if recover {
            self.tec = 0;
            self.rec = 0;
            self.cel = 0;
            self.lec = 0;
            self.dlec = 0;
            self.busoff = false;
            self.cccr &= !1; // INIT clear = normal operation resumes
            self.pend(sys);
            return;
        }
        self.tec += 8;
        self.cel = (self.cel + 1).min(255);
        if data_phase {
            self.dlec = (lec & 7) as u32;
        } else {
            self.lec = (lec & 7) as u32;
        }
        if self.tec > 96 { self.ir |= 1 << 18; } // EW
        if self.tec > 127 { self.ir |= 1 << 17; } // EP
        if self.tec > 255 {
            self.busoff = true;
            self.ir |= 1 << 19; // BO
            self.cccr |= 1; // INIT auto-set (documented simplification)
        }
        self.pend(sys);
    }

    /// Evaluate dedicated + global filters. Returns
    /// Some((fifo, filter_index, accepted_nonmatching)) or None (drop/reject).
    fn eval_filter(&self, f: &Staged) -> Option<(usize, u32, bool)> {
        let anfe = (self.rxgfc >> 2) & 3;
        let anfs = (self.rxgfc >> 4) & 3;
        let global = |fifo_act: u32| -> Option<(usize, u32, bool)> {
            match fifo_act {
                0 => Some((0, 0x7F, true)),
                1 => Some((1, 0x7F, true)),
                _ => None, // 2 reject; 3 reserved -> reject (documented)
            }
        };
        if f.ext {
            let (base, count) = self.ext_off();
            for i in 0..count {
                let w1 = self.ram_rd(base + i * 2);
                let w2 = self.ram_rd(base + i * 2 + 1);
                let efec = (w1 >> 29) & 7;
                if efec == 0 || efec == 7 { continue; }
                let id1 = w1 & 0x1FFF_FFFF;
                let id2 = w2 & 0x1FFF_FFFF;
                let eft = (w2 >> 30) & 3;
                let hit = match eft {
                    0 => (f.id & id2) == id1,
                    1 => f.id == id1,
                    2 => f.id == id2,
                    _ => (id1 <= f.id && f.id <= id2) || (id2 <= f.id && f.id <= id1),
                };
                if hit {
                    return match efec {
                        1 | 4 | 5 => Some((0, i as u32, false)),
                        2 | 6 => Some((1, i as u32, false)),
                        _ => None, // 3 reject
                    };
                }
            }
            global(anfe)
        } else {
            let (base, count) = self.std_off();
            for i in 0..count {
                let w = self.ram_rd(base + i);
                let sfec = (w >> 27) & 7;
                if sfec == 0 || sfec == 7 { continue; }
                let id1 = (w >> 16) & 0x7FF;
                let id2 = w & 0x7FF;
                let sft = (w >> 30) & 3;
                let hit = match sft {
                    0 => (f.id & id2) == id1,
                    1 => f.id == id1 || f.id == id2,
                    _ => (id1 <= f.id && f.id <= id2) || (id2 <= f.id && f.id <= id1),
                };
                if hit {
                    return match sfec {
                        1 | 4 | 5 => Some((0, i as u32, false)),
                        2 | 6 => Some((1, i as u32, false)),
                        _ => None,
                    };
                }
            }
            global(anfs)
        }
    }

    /// Store a received frame into a FIFO element. Returns true when the
    /// frame was consumed (stored or deliberately rejected/dropped).
    fn receive(&mut self, sys: &System, f: &Staged) {
        if self.cccr & 1 != 0 {
            return; // INIT: no reception
        }
        // Remote rejection (RXGFC RRFE/RRFS).
        if f.rtr {
            let rej = if f.ext { (self.rxgfc >> 1) & 1 != 0 } else { self.rxgfc & 1 != 0 };
            if rej { return; }
        }
        let Some((fifo, fidx, anmf)) = self.eval_filter(f) else { return };
        let (base, size) = self.rx_fifo(fifo);
        if size == 0 { return; }
        if self.rx_fill[fifo] >= size {
            let overwrite = (self.rxgfc >> (9 - fifo)) & 1 != 0; // F0OM bit9, F1OM bit8
            if overwrite {
                // Discard oldest, then store.
                self.rx_get[fifo] = (self.rx_get[fifo] + 1) % size;
                self.rx_fill[fifo] -= 1;
            } else {
                self.rx_lost[fifo] = true;
                self.ir |= (1 << (1 + fifo * 3)) | (1 << (2 + fifo * 3)); // RFxF|RFxL
                self.pend(sys);
                return;
            }
        }
        let words = self.rx_elem_words(fifo);
        let idx = self.rx_put[fifo];
        let at = base + idx * words;
        let w0 = (if f.ext { 1 << 30 } else { 0 })
            | (if f.rtr { 1 << 29 } else { 0 })
            | if f.ext { f.id & 0x1FFF_FFFF } else { (f.id & 0x7FF) << 18 };
        let w1 = ((anmf as u32) << 31)
            | ((fidx & 0x7F) << 24)
            | ((f.fd as u32) << 21)
            | ((f.brs as u32) << 20)
            | ((f.dlc as u32) << 16)
            | (self.tscv as u32);
        self.ram_wr(at, w0);
        self.ram_wr(at + 1, w1);
        let n = f.len as usize;
        for wi in 0..(n / 4) {
            let mut w = 0u32;
            for b in 0..4 {
                w |= (f.data[wi * 4 + b] as u32) << (8 * b);
            }
            self.ram_wr(at + 2 + wi, w);
        }
        if n % 4 != 0 {
            let wi = n / 4;
            let mut w = 0u32;
            for b in 0..(n % 4) {
                w |= (f.data[wi * 4 + b] as u32) << (8 * b);
            }
            self.ram_wr(at + 2 + wi, w);
        }
        self.rx_put[fifo] = (idx + 1) % size;
        self.rx_fill[fifo] += 1;
        // RFxN set; RFxF when full.
        self.ir |= 1 << (fifo * 3);
        if self.rx_fill[fifo] >= size {
            self.ir |= 1 << (1 + fifo * 3);
        }
        // HPMS: last stored descriptor.
        self.hpms = (idx as u32) | (0 << 6) | ((fidx & 0x1F) << 8);
        self.pend(sys);
    }

    fn rx_ack(&mut self, sys: &System, fifo: usize) {
        let (_base, size) = self.rx_fifo(fifo);
        if size == 0 { return; }
        if self.rx_fill[fifo] > 0 {
            self.rx_fill[fifo] -= 1;
            self.rx_get[fifo] = (self.rx_get[fifo] + 1) % size;
            // RFxL is cleared by the acknowledge (RM0440 RXF0A).
            self.rx_lost[fifo] = false;
        }
        if self.rx_fill[fifo] == 0 {
            self.ir &= !(1 << (fifo * 3)); // RFxN clears when drained
        }
        self.pend(sys);
    }

    /// Stage TXBAR-requested buffers onto the shared bus queue.
    fn stage_tx(&mut self, sys: &System, req: u32) {
        if self.cccr & 1 != 0 { return; } // INIT
        if self.cccr & (1 << 5) != 0 { return; } // MON (monitor): never transmits
        let (base, total, _first_fifo) = self.tx_area();
        let words = self.tx_elem_words();
        let now = instruction_count();
        let loopback = self.test & (1 << 4) != 0; // TEST.LBCK
        for buf in 0..32u32 {
            if req & (1 << buf) == 0 { continue; }
            if buf as usize >= total { continue; }
            if self.tx_pending & (1 << buf) != 0 { continue; }
            let at = base + buf as usize * words;
            let w0 = self.ram_rd(at);
            let w1 = self.ram_rd(at + 1);
            let ext = w0 & (1 << 30) != 0;
            let rtr = w0 & (1 << 29) != 0;
            let id = if ext { w0 & 0x1FFF_FFFF } else { (w0 >> 18) & 0x7FF };
            let fd = w1 & (1 << 21) != 0;
            let brs = w1 & (1 << 20) != 0;
            let dlc = ((w1 >> 16) & 0xF) as u8;
            let len = if fd { fd_dlc_to_len(dlc).min(64) } else { (dlc.min(8)) as usize };
            let mut data = [0u8; 64];
            for i in 0..len {
                let word = self.ram_rd(at + 2 + i / 4);
                data[i] = (word >> (8 * (i % 4))) as u8;
            }
            let cost = frame_cost(self.nbtp, self.dbtp, fd, brs, len);
            FDCAN_STAGED.lock().unwrap().push(Staged {
                node: self.node, buf, id, ext, rtr, fd, brs,
                dlc, len: len as u8, data,
                due: now + cost, loopback,
                efc: w1 & (1 << 23) != 0, mm: (w1 >> 24) as u8,
            });
            self.tx_pending |= 1 << buf;
            self.tx_put_next = buf + 1;
        }
        let _ = sys;
    }

    fn complete_tx(&mut self, sys: &System, f: &Staged) {
        self.tx_pending &= !(1 << f.buf);
        self.txbto |= 1 << f.buf;
        self.ir |= 1 << 7; // TC
        // Tx Event FIFO element (when EFC set in the TX element).
        if f.efc {
            let (base, size) = self.txev_area();
            if size > 0 && self.txev_fill < size {
                let at = base + self.txev_put * 2;
                let w0 = (if f.ext { 1 << 30 } else { 0 })
                    | (if f.rtr { 1 << 29 } else { 0 })
                    | if f.ext { f.id & 0x1FFF_FFFF } else { (f.id & 0x7FF) << 18 };
                let w1 = ((f.mm as u32) << 24) | ((f.dlc as u32) << 16) | (self.tscv as u32);
                self.ram_wr(at, w0);
                self.ram_wr(at + 1, w1);
                self.txev_put = (self.txev_put + 1) % size;
                self.txev_fill += 1;
                self.ir |= 1 << 10; // TEFN
                if self.txev_fill >= size { self.ir |= 1 << 11; } // TEFF
            }
        }
        // TFE when no FIFO/queue request remains pending.
        let (_b, total, first_fifo) = self.tx_area();
        let fifo_mask: u32 = if total >= 32 { u32::MAX } else { ((1u32 << total) - 1) & !((1u32 << first_fifo) - 1) };
        if self.tx_pending & fifo_mask == 0 {
            self.ir |= 1 << 9; // TFE
        }
        self.pend(sys);
    }

    fn cancel_tx(&mut self, sys: &System, req: u32) {
        let mut g = FDCAN_STAGED.lock().unwrap();
        for buf in 0..32u32 {
            if req & (1 << buf) == 0 { continue; }
            if self.tx_pending & (1 << buf) == 0 { continue; }
            g.retain(|f: &Staged| !(f.node == self.node && f.buf == buf));
            self.tx_pending &= !(1 << buf);
            self.txbcf |= 1 << buf;
            self.ir |= 1 << 8; // TCF
        }
        drop(g);
        self.pend(sys);
    }

    fn rxfifo_status(&self, fifo: usize) -> u32 {
        let (_b, size) = self.rx_fifo(fifo);
        let full = if size > 0 && self.rx_fill[fifo] >= size { 1 } else { 0 };
        let lost = if self.rx_lost[fifo] { 1 } else { 0 };
        (self.rx_fill[fifo] as u32)
            | ((self.rx_get[fifo] as u32) << 8)
            | ((self.rx_put[fifo] as u32) << 16)
            | (full << 24)
            | (lost << 25)
    }

    fn txfqs(&self) -> u32 {
        let (_b, total, first_fifo) = self.tx_area();
        let fifo_mask: u32 = if total >= 32 { u32::MAX } else { ((1u32 << total) - 1) & !((1u32 << first_fifo) - 1) };
        let pend_fifo = (self.tx_pending & fifo_mask).count_ones();
        let slots = fifo_mask.count_ones();
        let free = slots.saturating_sub(pend_fifo);
        let full = if free == 0 && slots > 0 { 1 } else { 0 };
        // TFGI: oldest pending FIFO buffer (lowest set bit); TFQPI: put counter.
        let geti = if pend_fifo > 0 {
            (0..32).find(|&b| self.tx_pending & (1 << b) != 0 && fifo_mask & (1 << b) != 0).unwrap_or(0)
        } else {
            self.tx_put_next
        };
        free | (geti << 8) | ((self.tx_put_next & 0x3F) << 16) | (full << 21)
    }

    fn txefs(&self) -> u32 {
        let (_b, size) = self.txev_area();
        let full = if size > 0 && self.txev_fill >= size { 1 } else { 0 };
        (self.txev_fill as u32)
            | ((self.txev_get as u32) << 8)
            | ((self.txev_put as u32) << 16)
            | (full << 24)
    }
}

/// Register-file peripheral (the node control registers).
pub struct Fdcan {
    core: Rc<RefCell<Core>>,
}

/// Message-RAM window peripheral (shares the node core).
pub struct FdcanRam {
    core: Rc<RefCell<Core>>,
}

impl Fdcan {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        let (node, irq0, irq1) = match name {
            "FDCAN1" => (1u8, 21, 22), // G474 SVD; H7 corrected by set_variant
            "FDCAN2" => (2u8, 86, 87),
            // Plain "FDCAN" (G474 @0x4000A400) is the message-RAM seat,
            // claimed as FdcanRam windows; FDCAN3 is a superset artifact.
            _ => return None,
        };
        Some(Box::new(Self { core: Rc::new(RefCell::new(Core::new(node, Variant::G4, irq0, irq1))) }))
    }

    /// Seat per slot base (mod.rs from_svd): 0x4000A000 = H743 map.
    pub fn set_variant(&mut self, base: u32) {
        if base == 0x4000_A000 {
            let mut c = self.core.borrow_mut();
            c.variant = Variant::H7;
            let (i0, i1) = if c.node == 1 { (19, 21) } else { (20, 22) };
            c.irq0 = i0;
            c.irq1 = i1;
            if c.ram.len() < H7_RAM_WORDS {
                c.ram.resize(H7_RAM_WORDS, 0);
            }
        }
    }

    pub fn core_rc(&self) -> Rc<RefCell<Core>> {
        self.core.clone()
    }
    pub fn node_index(&self) -> u8 { self.core.borrow().node }
    pub fn is_h7(&self) -> bool { self.core.borrow().variant == Variant::H7 }

    fn read_reg(&mut self, sys: &System, off: u32) -> u32 {
        let mut c = self.core.borrow_mut();
        match off {
            0x00 => 0x3321_0001, // CREL: Bosch M_CAN rel 3.2.1-class constant
            0x04 => 0x8765_4321, // ENDN
            0x0C => c.dbtp,
            0x10 => c.test,
            0x14 => c.rwd,
            0x18 => c.cccr,
            0x1C => c.nbtp,
            0x20 => c.tscc,
            0x24 => c.tscv as u32,
            0x28 => c.tocc,
            0x2C => 0, // TOCV (timeout counter never runs; documented)
            0x40 => c.ecr(),
            0x44 => c.psr(),
            0x48 => c.tdcr,
            0x50 => {
                let v = c.ir;
                let _ = sys;
                v
            }
            0x54 => c.ie,
            0x58 => c.ils,
            0x5C => c.ile,
            _ => {
                if c.variant == Variant::G4 {
                    match off {
                        0x80 => c.rxgfc,
                        0x84 => c.xidam,
                        0x88 => c.hpms,
                        0x90 => c.rxfifo_status(0),
                        0x98 => c.rxfifo_status(1),
                        0xC0 => c.txbc,
                        0xC4 => c.txfqs(),
                        0xC8 => c.tx_pending,
                        0xD4 => c.txbto,
                        0xD8 => c.txbcf,
                        0xDC => c.txbtie,
                        0xE0 => c.txbcie,
                        0xE4 => c.txefs(),
                        0x100 => c.ckdiv,
                        _ => c.store_get(off),
                    }
                } else {
                    match off {
                        0x80 => c.rxgfc,
                        0x84 => c.sidfc,
                        0x88 => c.xidfc,
                        0x90 => c.xidam,
                        0x94 => c.hpms,
                        0x98 => c.tx_pending & 0xFFFF,       // NDAT1
                        0x9C => (c.tx_pending >> 16) & 0xFFFF, // NDAT2
                        0xA0 => c.rxf0c,
                        0xA4 => c.rxfifo_status(0),
                        0xAC => c.rxbc,
                        0xB0 => c.rxf1c,
                        0xB4 => c.rxfifo_status(1),
                        0xBC => c.rxesc,
                        0xC0 => c.txbc,
                        0xC4 => c.txfqs(),
                        0xC8 => c.txesc,
                        0xCC => c.tx_pending,
                        0xD8 => c.txbto,
                        0xDC => c.txbcf,
                        0xE0 => c.txbtie,
                        0xE4 => c.txbcie,
                        0xF0 => c.txefc,
                        0xF4 => c.txefs(),
                        _ => c.store_get(off),
                    }
                }
            }
        }
    }

    fn write_reg(&mut self, sys: &System, off: u32, v: u32) {
        let mut c = self.core.borrow_mut();
        match off {
            0x0C => c.dbtp = v,
            0x10 => c.test = v,
            0x14 => c.rwd = v,
            0x18 => {
                let was_init = c.cccr & 1 != 0;
                c.cccr = v & 0xFFFF;
                // Bus-off recovery: INIT 1->0 after bus-off restarts counters.
                if c.busoff && was_init && v & 1 == 0 {
                    c.busoff = false;
                    c.tec = 0;
                    c.rec = 0;
                    c.lec = 0;
                    c.dlec = 0;
                }
                c.pend(sys);
                // Leaving INIT with pending TXBRP? Silicon starts them;
                // our staging happens on TXBAR writes only (documented).
            }
            0x1C => c.nbtp = v,
            0x20 => c.tscc = v,
            0x24 => c.tscv = (v & 0xFFFF) as u16,
            0x28 => c.tocc = v,
            0x48 => c.tdcr = v,
            0x50 => {
                c.ir &= !v; // IR w1c
                c.pend(sys);
            }
            0x54 => {
                c.ie = v;
                c.pend(sys);
            }
            0x58 => c.ils = v & 0x7F,
            0x5C => c.ile = v & 3,
            _ => {
                if c.variant == Variant::G4 {
                    match off {
                        0x80 => c.rxgfc = v,
                        0x84 => c.xidam = v,
                        0x94 => c.rx_ack(sys, 0),
                        0x9C => c.rx_ack(sys, 1),
                        0xC0 => c.txbc = v,
                        0xC8 => { /* TXBRP read-only */ }
                        0xCC => c.stage_tx(sys, v), // TXBAR
                        0xD0 => c.cancel_tx(sys, v), // TXBCR
                        0xD4 => {
                            c.txbto &= !v;
                            if c.txbto == 0 { c.ir &= !(1 << 7); }
                        }
                        0xD8 => c.txbcf &= !v,
                        0xDC => c.txbtie = v,
                        0xE0 => c.txbcie = v,
                        0xE8 => {
                            let (_b, size) = c.txev_area();
                            if size > 0 && c.txev_fill > 0 {
                                c.txev_fill -= 1;
                                c.txev_get = (c.txev_get + 1) % size;
                            }
                            if c.txev_fill == 0 { c.ir &= !(1 << 10); }
                            c.pend(sys);
                        }
                        0x100 => c.ckdiv = v,
                        _ => c.store_set(off, v),
                    }
                } else {
                    match off {
                        0x80 => c.rxgfc = v,
                        0x84 => c.sidfc = v,
                        0x88 => c.xidfc = v,
                        0x90 => c.xidam = v,
                        0xA0 => c.rxf0c = v,
                        0xA8 => c.rx_ack(sys, 0),
                        0xAC => c.rxbc = v,
                        0xB0 => c.rxf1c = v,
                        0xB8 => c.rx_ack(sys, 1),
                        0xBC => c.rxesc = v,
                        0xC0 => c.txbc = v,
                        0xC8 => c.txesc = v,
                        0xD0 => c.stage_tx(sys, v), // TXBAR
                        0xD4 => c.cancel_tx(sys, v), // TXBCR
                        0xD8 => {
                            c.txbto &= !v;
                            if c.txbto == 0 { c.ir &= !(1 << 7); }
                        }
                        0xDC => c.txbcf &= !v,
                        0xE0 => c.txbtie = v,
                        0xE4 => c.txbcie = v,
                        0xF0 => c.txefc = v,
                        0xF8 => {
                            let (_b, size) = c.txev_area();
                            if size > 0 && c.txev_fill > 0 {
                                c.txev_fill -= 1;
                                c.txev_get = (c.txev_get + 1) % size;
                            }
                            if c.txev_fill == 0 { c.ir &= !(1 << 10); }
                            c.pend(sys);
                        }
                        _ => c.store_set(off, v),
                    }
                }
            }
        }
    }
}

impl Core {
    fn store_get(&self, off: u32) -> u32 {
        let i = (off >> 2) as usize;
        if i < self.store.len() { self.store[i] } else { 0 }
    }
    fn store_set(&mut self, off: u32, v: u32) {
        let i = (off >> 2) as usize;
        if i < self.store.len() {
            self.store[i] = v;
        }
    }
}

impl Peripheral for Fdcan {
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        self.read_reg(sys, offset)
    }
    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        self.write_reg(sys, offset, value);
    }
    fn tick(&mut self, _sys: &System) {
        // Timestamp counter advances at 1/16 instruction rate (documented approx).
        let now = instruction_count();
        let mut c = self.core.borrow_mut();
        let d = now.wrapping_sub(c.tscv_last) / 16;
        if d > 0 {
            c.tscv_last = now;
            c.tscv = c.tscv.wrapping_add(d as u16);
        }
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl FdcanRam {
    pub fn new(core: Rc<RefCell<Core>>) -> Box<dyn Peripheral> {
        Box::new(Self { core })
    }
    pub fn core_rc(&self) -> Rc<RefCell<Core>> {
        self.core.clone()
    }
}

impl Peripheral for FdcanRam {
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        let c = self.core.borrow();
        c.ram_rd((offset >> 2) as usize)
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        let mut c = self.core.borrow_mut();
        c.ram_wr((offset >> 2) as usize, value);
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// Collect the distinct FDCAN cores registered in `peripherals`
/// (regs + RAM slots share cores; dedup by pointer identity).
fn collect_cores(peripherals: &Peripherals) -> Vec<Rc<RefCell<Core>>> {
    let mut out: Vec<Rc<RefCell<Core>>> = Vec::new();
    for slot in &peripherals.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        let rc = if let Some(f) = b.as_any_mut().downcast_mut::<Fdcan>() {
            Some(f.core_rc())
        } else if let Some(r) = b.as_any_mut().downcast_mut::<FdcanRam>() {
            Some(r.core_rc())
        } else {
            None
        };
        drop(b);
        if let Some(rc) = rc {
            if !out.iter().any(|x| Rc::ptr_eq(x, &rc)) {
                out.push(rc);
            }
        }
    }
    out
}

/// Shared-bus arbitration (called from WasmSystem::tick): the lowest
/// arbitration ID among due staged frames wins one round; losers and
/// not-yet-due frames restage. Delivery/logging semantics mirror the
/// bxCAN model (can.rs `arbitrate_bus`).
pub fn arbitrate_bus(sys: &System) {
    arbitrate_in(sys, &sys.p);
}

pub fn arbitrate_in(sys: &System, peripherals: &Peripherals) {
    let mut staged = std::mem::take(&mut *FDCAN_STAGED.lock().unwrap());
    if staged.is_empty() {
        return;
    }
    let now = instruction_count();
    let mut due: Vec<Staged> = Vec::new();
    let mut restage: Vec<Staged> = Vec::new();
    for f in staged.drain(..) {
        if f.due <= now { due.push(f); } else { restage.push(f); }
    }
    if due.is_empty() {
        FDCAN_STAGED.lock().unwrap().append(&mut restage);
        return;
    }
    due.sort_by_key(arb_key);
    let winner = due.remove(0);
    restage.extend(due);

    let cores = collect_cores(peripherals);
    // Delivery: sender in loopback, all other nodes otherwise.
    for rc in &cores {
        let is_sender = rc.borrow().node == winner.node;
        if winner.loopback {
            if is_sender {
                rc.borrow_mut().receive(sys, &winner);
            }
        } else if !is_sender {
            rc.borrow_mut().receive(sys, &winner);
        }
        if is_sender {
            rc.borrow_mut().complete_tx(sys, &winner);
        }
    }
    FDCAN_STAGED.lock().unwrap().append(&mut restage);
}

/// Host injection (can_inject analogue): deliver a frame from an
/// external transmitter into one node's RX path (`node` 1/2) or every
/// node (node 0), through the same filter/FIFO machinery as a wire
/// frame. `dlc` is the classic DLC code; FD frames pass `fd=true`
/// and up to 64 data bytes.
pub fn inject_in(
    sys: &System,
    peripherals: &Peripherals,
    node: u8,
    id: u32,
    data: &[u8],
    ext: bool,
    rtr: bool,
    fd: bool,
    brs: bool,
) {
    let mut arr = [0u8; 64];
    let n = data.len().min(64);
    arr[..n].copy_from_slice(&data[..n]);
    let len = if fd { n } else { n.min(8) };
    let dlc = if fd {
        if len <= 8 { len as u8 }
        else if len <= 12 { 9 } else if len <= 16 { 10 } else if len <= 20 { 11 }
        else if len <= 24 { 12 } else if len <= 32 { 13 } else if len <= 48 { 14 } else { 15 }
    } else {
        len as u8
    };
    let f = Staged {
        node: 0, buf: 0, id, ext, rtr, fd, brs,
        dlc, len: len as u8, data: arr,
        due: 0, loopback: false, efc: false, mm: 0,
    };
    for rc in collect_cores(peripherals) {
        if node == 0 || rc.borrow().node == node {
            rc.borrow_mut().receive(sys, &f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::{test_dummy_system, INSTRUCTION_COUNT};
    use std::rc::Rc;
    use std::sync::atomic::Ordering::Relaxed;

    static FDCAN_TEST_LOCK: Mutex<()> = Mutex::new(());

    const F1: u32 = 0x4000_6400;
    const F2: u32 = 0x4000_6800;
    const RAM1: u32 = 0x4000_A400;
    const RAM2: u32 = 0x4000_A750;
    const RX0_OFF: u32 = 44 * 4;
    const ELEM: u32 = 18 * 4;

    fn g474() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32g474.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn start(p: &Peripherals, sys: &Rc<System>, base: u32) {
        p.write(sys, base + 0x18, 4, 0); // CCCR: leave INIT
    }

    fn adv(p: &Peripherals, sys: &Rc<System>, n: u64) {
        INSTRUCTION_COUNT.fetch_add(n, Relaxed);
        arbitrate_in(sys, p);
    }

    /// Standard list filter (SFT=1) routing id -> destination SFEC.
    fn std_filter(p: &Peripherals, sys: &Rc<System>, ram: u32, idx: u32, id: u32, sfec: u32) {
        let w = (1 << 30) | (sfec << 27) | (id << 16) | id;
        p.write(sys, ram + idx * 4, 4, w);
    }

    fn tx_elem(p: &Peripherals, sys: &Rc<System>, ram: u32, buf: u32, id: u32, dlc: u32, data: &[u8], fd: bool, brs: bool, efc: bool) {
        let at = ram + 158 * 4 + buf * ELEM;
        p.write(sys, at, 4, id << 18);
        let w1 = ((efc as u32) << 23) | ((fd as u32) << 21) | ((brs as u32) << 20) | (dlc << 16);
        p.write(sys, at + 4, 4, w1);
        for i in 0..data.len() {
            let a = at + 8 + (i as u32 & !3);
            let cur = p.read(sys, a, 4);
            p.write(sys, a, 4, (cur & !(0xFF << (8 * (i % 4)))) | ((data[i] as u32) << (8 * (i % 4))));
        }
    }

    #[test]
    fn reset_state() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = g474();
        let sys = test_dummy_system();
        assert_eq!(p.read(&sys, F1 + 0x18, 4) & 1, 1, "CCCR.INIT at reset");
        assert_ne!(p.read(&sys, F1 + 0x00, 4), 0, "CREL nonzero");
        assert_eq!(p.read(&sys, F1 + 0x04, 4), 0x8765_4321, "ENDN");
        assert_eq!(p.read(&sys, F1 + 0x40, 4), 0, "ECR zero");
        assert_eq!(p.read(&sys, F1 + 0x44, 4), 0, "PSR zero");
        assert_eq!(p.read(&sys, F1 + 0x90, 4), 0, "RXF0S empty");
    }

    #[test]
    fn filter_accept_to_fifo0_reject_and_ack() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = g474();
        let sys = test_dummy_system();
        start(&p, &sys, F1);
        std_filter(&p, &sys, RAM1, 0, 0x123, 1); // list -> FIFO0
        p.fdcan_inject(&sys, 1, 0x123, b"HELLO", false, false, false, false);
        assert_eq!(p.read(&sys, F1 + 0x90, 4) & 0xF, 1, "F0FL=1 after match");
        let w0 = p.read(&sys, RAM1 + RX0_OFF, 4);
        assert_eq!(w0 >> 18, 0x123, "element ID");
        let w1 = p.read(&sys, RAM1 + RX0_OFF + 4, 4);
        assert_eq!((w1 >> 16) & 0xF, 5, "element DLC=5");
        assert_eq!(&p.read(&sys, RAM1 + RX0_OFF + 8, 4).to_le_bytes(), b"HELL");
        // Non-matching with ANFS=reject(2): dropped, fill unchanged.
        p.write(&sys, F1 + 0x80, 4, 2 << 4);
        p.fdcan_inject(&sys, 1, 0x7FF, b"NOPE!", false, false, false, false);
        assert_eq!(p.read(&sys, F1 + 0x90, 4) & 0xF, 1, "rejected frame not stored");
        // Acknowledge element 0 -> FIFO drains.
        p.write(&sys, F1 + 0x94, 4, 0);
        assert_eq!(p.read(&sys, F1 + 0x90, 4) & 0xF, 0, "F0FL=0 after ack");
    }

    #[test]
    fn tx_complete_and_peer_rx_then_cancel() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = g474();
        let sys = test_dummy_system();
        start(&p, &sys, F1);
        start(&p, &sys, F2);
        std_filter(&p, &sys, RAM2, 0, 0x200, 1);
        tx_elem(&p, &sys, RAM1, 0, 0x200, 4, b"PING", false, false, false);
        p.write(&sys, F1 + 0xCC, 4, 1); // TXBAR buf0
        assert_eq!(p.read(&sys, F1 + 0xC8, 4) & 1, 1, "TXBRP pending before arbitration");
        adv(&p, &sys, 200_000);
        assert_eq!(p.read(&sys, F1 + 0xC8, 4) & 1, 0, "TXBRP cleared on completion");
        assert_ne!(p.read(&sys, F1 + 0xD4, 4) & 1, 0, "TXBTO bit0");
        assert_ne!(p.read(&sys, F1 + 0x50, 4) & (1 << 7), 0, "IR.TC");
        assert_eq!(p.read(&sys, F1 + 0x90, 4) & 0xF, 0, "sender does not store own frame");
        assert_eq!(p.read(&sys, F2 + 0x90, 4) & 0xF, 1, "peer stored frame");
        assert_eq!(p.read(&sys, RAM2 + RX0_OFF, 4) >> 18, 0x200, "peer element ID");
        assert_eq!(&p.read(&sys, RAM2 + RX0_OFF + 8, 4).to_le_bytes(), b"PING");
        // Cancel a pending request before its due time.
        tx_elem(&p, &sys, RAM1, 1, 0x201, 2, b"AB", false, false, false);
        p.write(&sys, F1 + 0xCC, 4, 1 << 1);
        p.write(&sys, F1 + 0xD0, 4, 1 << 1); // TXBCR cancel buf1
        assert_eq!(p.read(&sys, F1 + 0xC8, 4) & (1 << 1), 0, "cancelled TXBRP clears");
        assert_ne!(p.read(&sys, F1 + 0xD8, 4) & (1 << 1), 0, "TXBCF bit1");
        adv(&p, &sys, 200_000);
        assert_eq!(p.read(&sys, F2 + 0x90, 4) & 0xF, 1, "cancelled frame never delivered");
    }

    #[test]
    fn arbitration_lower_id_wins() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = g474();
        let sys = test_dummy_system();
        start(&p, &sys, F1);
        start(&p, &sys, F2);
        std_filter(&p, &sys, RAM1, 0, 0, 1); // mask-ish list id0 won't match; use global below
        p.write(&sys, F1 + 0x80, 4, 0); // ANFS=0 -> FIFO0
        p.write(&sys, F2 + 0x80, 4, 0);
        tx_elem(&p, &sys, RAM1, 0, 0x300, 1, b"A", false, false, false);
        tx_elem(&p, &sys, RAM2, 0, 0x200, 1, b"B", false, false, false);
        p.write(&sys, F1 + 0xCC, 4, 1);
        p.write(&sys, F2 + 0xCC, 4, 1);
        adv(&p, &sys, 200_000); // one arbitration round fires (adv calls arbitrate once)
        assert_ne!(p.read(&sys, F2 + 0xD4, 4) & 1, 0, "lower ID 0x200 completed first");
        assert_eq!(p.read(&sys, F1 + 0xD4, 4) & 1, 0, "loser not complete yet");
        adv(&p, &sys, 200_000);
        assert_ne!(p.read(&sys, F1 + 0xD4, 4) & 1, 0, "loser completes next round");
        assert_eq!(p.read(&sys, F1 + 0x90, 4) & 0xF, 1, "node1 got 0x200 only");
        assert_eq!(p.read(&sys, F2 + 0x90, 4) & 0xF, 1, "node2 got 0x300 only");
    }

    #[test]
    fn fd_dlc_mapping_loopback_roundtrip() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = g474();
        let sys = test_dummy_system();
        start(&p, &sys, F1);
        p.write(&sys, F1 + 0x10, 4, 1 << 4); // TEST.LBCK loopback
        std_filter(&p, &sys, RAM1, 0, 0x111, 1);
        let mut data = [0u8; 64];
        for (i, b) in data.iter_mut().enumerate() { *b = i as u8; }
        tx_elem(&p, &sys, RAM1, 0, 0x111, 15, &data, true, true, false);
        p.write(&sys, F1 + 0xCC, 4, 1);
        adv(&p, &sys, 300_000);
        assert_eq!(p.read(&sys, F1 + 0x90, 4) & 0xF, 1, "loopback frame stored");
        let w1 = p.read(&sys, RAM1 + RX0_OFF + 4, 4);
        assert_ne!(w1 & (1 << 21), 0, "FDF set");
        assert_eq!((w1 >> 16) & 0xF, 15, "DLC code 15 = 64 bytes");
        let last = (p.read(&sys, RAM1 + RX0_OFF + 8 + 60, 4) >> 24) & 0xFF;
        assert_eq!(last, 63, "byte 63 round-trips");
        // DLC 9 -> 12 bytes.
        tx_elem(&p, &sys, RAM1, 1, 0x111, 9, &[10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21], true, false, false);
        p.write(&sys, F1 + 0xCC, 4, 1 << 1);
        adv(&p, &sys, 300_000);
        assert_eq!(p.read(&sys, F1 + 0x90, 4) & 0xF, 2, "second FD frame stored");
        let w1b = p.read(&sys, RAM1 + RX0_OFF + ELEM + 4, 4);
        assert_eq!((w1b >> 16) & 0xF, 9, "DLC code 9 = 12 bytes");
    }

    #[test]
    fn error_counters_busoff_and_recover() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = g474();
        let sys = test_dummy_system();
        start(&p, &sys, F1);
        for _ in 0..3 {
            p.fdcan_note_error(&sys, 1, 6, false, false);
        }
        assert_eq!(p.read(&sys, F1 + 0x40, 4) & 0xFF, 24, "TEC = 3 x 8");
        assert_eq!(p.read(&sys, F1 + 0x44, 4) & 7, 6, "LEC latched (CRC)");
        p.fdcan_note_error(&sys, 1, 2, true, false);
        assert_eq!((p.read(&sys, F1 + 0x44, 4) >> 8) & 7, 2, "DLEC latched (data phase)");
        for _ in 0..29 {
            p.fdcan_note_error(&sys, 1, 1, false, false);
        }
        // TEC = 32+232 = 264 > 255 -> bus-off.
        assert_ne!(p.read(&sys, F1 + 0x44, 4) & (1 << 7), 0, "PSR.BO");
        assert_ne!(p.read(&sys, F1 + 0x50, 4) & (1 << 19), 0, "IR.BO");
        assert_eq!(p.read(&sys, F1 + 0x18, 4) & 1, 1, "CCCR.INIT auto-set in bus-off");
        p.fdcan_note_error(&sys, 1, 0, false, true);
        assert_eq!(p.read(&sys, F1 + 0x40, 4) & 0xFF, 0, "TEC cleared on recover");
        assert_eq!(p.read(&sys, F1 + 0x44, 4) & (1 << 7), 0, "bus-off cleared");
    }

    #[test]
    fn rx_fifo_full_blocks_and_lost_flag() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = g474();
        let sys = test_dummy_system();
        start(&p, &sys, F1);
        std_filter(&p, &sys, RAM1, 0, 0x55, 1);
        for _ in 0..4 {
            p.fdcan_inject(&sys, 1, 0x55, b"X", false, false, false, false);
        }
        let s = p.read(&sys, F1 + 0x90, 4);
        assert_eq!(s & 0xF, 3, "FIFO0 capped at 3 (G4 size)");
        assert_ne!(s & (1 << 25), 0, "RF0L lost flag in status");
        assert_ne!(p.read(&sys, F1 + 0x50, 4) & (1 << 2), 0, "IR.RF0L");
        p.write(&sys, F1 + 0x94, 4, 0); // ack one
        let s2 = p.read(&sys, F1 + 0x90, 4);
        assert_eq!(s2 & 0xF, 2, "ack drains one");
        assert_eq!(s2 & (1 << 25), 0, "lost flag clears on drain");
    }

    #[test]
    fn ext_global_routes_to_fifo1() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = g474();
        let sys = test_dummy_system();
        start(&p, &sys, F1);
        p.write(&sys, F1 + 0x80, 4, 1 << 2); // RXGFC ANFE=1 -> FIFO1; ANFS=0 -> FIFO0
        p.fdcan_inject(&sys, 1, 0x12345, b"E", true, false, false, false);
        assert_eq!(p.read(&sys, F1 + 0x98, 4) & 0xF, 1, "F1FL=1 for global ext");
        assert_eq!(p.read(&sys, F1 + 0x90, 4) & 0xF, 0, "FIFO0 untouched");
        p.fdcan_inject(&sys, 1, 0x321, b"S", false, false, false, false);
        assert_eq!(p.read(&sys, F1 + 0x90, 4) & 0xF, 1, "F0FL=1 for global std");
    }

    #[test]
    fn h7_map_claims_and_variant_regs() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h743.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let sys = test_dummy_system();
        assert!(p.peripherals.iter().any(|s| s.start == 0x4000_A000), "H7 FDCAN1 regs claim");
        assert!(p.peripherals.iter().any(|s| s.start == 0x4000_AC00), "H7 FDCAN1 RAM window claims");
        assert_eq!(p.read(&sys, 0x4000_A000 + 0x18, 4) & 1, 1, "H7 CCCR.INIT");
        p.write(&sys, 0x4000_A000 + 0x84, 4, 0x0005_0004); // SIDFC
        assert_eq!(p.read(&sys, 0x4000_A000 + 0x84, 4), 0x0005_0004, "SIDFC readback (H7 offset)");
        p.write(&sys, 0x4000_AC00 + 0x10, 4, 0xDEAD_BEEF);
        assert_eq!(p.read(&sys, 0x4000_AC00 + 0x10, 4), 0xDEAD_BEEF, "RAM window round-trip");
    }
}
