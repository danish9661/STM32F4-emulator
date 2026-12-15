//! STM32 FDCAN (Bosch M_CAN) — one model for all families; the register
//! map differs between the compact families (G4/U5/H5/L5: fixed
//! message-RAM layout) and the programmable families (H7/N6:
//! SIDFC/XIDFC/RXF0C… programmable RAM start addresses), so the variant
//! is selected in mod.rs by SVD content (SIDFC presence), and the two
//! IT0/IT1 IRQ numbers come from the SVD <interrupt> entries — never
//! from the chip name. Message-RAM (SRAMCAN) windows are per node:
//!
//! Sources (register/bit/element values cite these, per repo discipline):
//! - G474: DS12229 datasheet "The three CAN modules (FDCAN1, FDCAN2 and
//!   FDCAN3)" — FDCAN3 IS G474 silicon (an earlier header called it a
//!   superset artifact; that was wrong). SVD `stm32g474.svd`: FDCAN1
//!   @0x40006400 (IRQ 21/22), FDCAN2 @0x40006800 (IRQ 86/87), FDCAN3
//!   @0x40006C00 (IRQ 88/89), compact map; SRAMCAN @0x4000A400 stride
//!   0x350/node (CMSIS stm32g474xx.h SRAMCAN_BASE; RM0440 §44 FDCAN
//!   message-RAM 212 words/instance).
//! - H743 SVD `site/vendor/stm32h743.svd`: FDCAN1 @0x4000A000
//!   (IRQ 19/21), FDCAN2 @0x4000A400 (IRQ 20/22); CAN_CCU @0x4000A800
//!   stays a benign hole (clock-calibration unit, not modeled).
//!   SRAMCAN @0x4000AC00 stride 0x1400 (CMSIS stm32h743xx.h).
//! - N657 SVD `stm32n657.svd`: FDCAN1 @0x4000A000 (IRQ 180/181 + CU
//!   186), FDCAN2 @0x4000A400 (182/183), FDCAN3 @0x4000E800 (184/185),
//!   programmable map. RM0486 §71.1: three modules, shared 10-Kbyte
//!   message RAM (up to 2560 words, §71.4.3); CMSIS SRAMCAN_BASE =
//!   APB1+0xC000. No fixed per-node partition exists in RM law — guest
//!   HAL partitions via MessageRAMOffset; the static windows here
//!   follow Zephyr's stm32n6.dtsi partition (bytes 0 / 0xD54 / 0x1AA8).
//!   TT registers (FDCAN1 only, RM0486 §71.6) and the CCU (§71.7) are
//!   plain stores / unclaimed like CAN_CCU above.
//! - U5/H5/L5 compact: FDCAN1 regs @0x4000A400 (H5 FDCAN2 @0x4000A800),
//!   SRAMCAN @0x4000AC00 stride 0x350 (U575 SVD FDCAN1_RAM entry;
//!   CMSIS stm32h563xx.h/stm32u585xx.h SRAMCAN_BASE_NS).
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
//!   0 disabled. SFT: 0 mask, 1 list, 2 range (3 = swapped range).
//!   EFT: 0 mask, 1 list-ID1, 2 list-ID2, 3 range. SFEC/EFEC=7
//!   (FDCAN_FILTER_TO_RXBUFFER, H7 HAL ConfigFilter) exists only on
//!   the programmable variant (compact HAL defines configs 0..6 and
//!   its SVDs have no NDAT/RXBC seats): SFEC=7 matches SFID1 only
//!   (FilterType ignored) and stores to Rx Buffer index = filter
//!   word bits[5:0]; EFEC=7 matches EFID1 only and takes the index
//!   from filter word2 bits[5:0]. Element = RBSA + index *
//!   elem_words(RXESC RBDS), NDAT1/2 New-Data bit set (w1c), IR.DRX
//!   (bit19, stm32h743xx.h) + HPMS (BIDX=index, MSI=2, FIDX, FLST).
//!
//! Modeled datapath:
//! - Message RAM: ONE shared word array for the whole SRAMCAN window
//!   (all nodes share it, so guest-chosen partitions alias exactly as
//!   on silicon), exposed to the guest through a second MMIO slot per
//!   node at the node's static SRAMCAN partition seat (geometry table
//!   in the header Sources; pushed by mod.rs from `configure`) sharing
//!   the node core with the register slot — HAL writes
//!   filters/elements through pointers into this window exactly like
//!   silicon. Programmable-variant area registers (FLSSA/FLESA/F0SA/
//!   F1SA/RBSA/EFSA/TBSA: word offset at bits[15:2] of each config
//!   register — HAL `FDCAN_CalcultateRamBlockAddresses` shifts the
//!   word offset by `*_Pos` (2); Zephyr `can_mcan_configure_mram`
//!   masks the byte offset with GENMASK(15,2) from the SRAMCAN base)
//!   hold ABSOLUTE SRAMCAN word addresses and index the shared array
//!   directly. Counts/sizes per SVD field law: LSS/LSE/F0S at
//!   [23:16] (8b), F1S at [23:16] (7b), NDTB at [21:16], TFQS at
//!   [29:24], EFS at [21:16]; element sizes from RXESC F0DS[2:0] /
//!   F1DS[6:4] and TXESC TBDS[2:0] (0=8B..7=64B data field, element =
//!   2 header words + data/4). The compact/fixed layout (and the
//!   unprogrammed H7 fallback) indexes the node's static partition
//!   (`ram_partition_words` + fixed relative offset) instead.
//! - Filters: dedicated standard/extended lists from RAM (counts and
//!   start addresses per variant above), then the RXGFC global filter
//!   (ANFS/ANFE non-matching actions, RRFE/RRFS remote rejection).
//! - RX FIFO0/1: ring put/get/fill in RAM elements, RXFxS status
//!   composed live, RXFxA acknowledgement advances the get index,
//!   overwrite mode (RXGFC F0OM/F1OM) vs block+RFxL on full.
//! - Dedicated Rx Buffers (programmable variant only, SFEC/EFEC=7):
//!   element written at RBSA + RxBufferIndex*elem_words in the shared
//!   SRAMCAN array (§211 absolute law), NDAT1/2 bit set, IR.DRX pended
//!   (IE bit19; ILS bit19 routes to IT1 — the one H7-layout bit routed
//!   per-bit in pend(), the remaining IR/ILS positions keep the
//!   compact group mapping this model has always used, e.g. the
//!   fdcan_h7_test guest polls compact TC bit7: pre-existing).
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

/// Filter-match destination: an Rx FIFO (0/1) or a dedicated Rx
/// Buffer (SFEC/EFEC=7, index 0..63 from the filter element).
#[derive(Clone, Copy, PartialEq)]
enum RxDest {
    Fifo(usize),
    RxBuf(u32),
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
    /// Dedicated-Rx-Buffer New-Data flags (NDAT1 bits0..31 =
    /// buffers 0..31, NDAT2 bits32..63); set on RxBuffer store,
    /// cleared by writing 1 to NDAT1/2 (programmable variant seats).
    ndta: u64,
    txbto: u32,
    txbcf: u32,
    tx_put_next: u32,
    hpms: u32,
    /// Shared SRAMCAN word array (one per system, all FDCAN nodes):
    /// index = absolute SRAMCAN word offset. The guest MMIO window
    /// slots tile the window statically, but the datapath follows the
    /// guest-programmed absolute word addresses, so any partition the
    /// guest chooses (HAL equal-split, Zephyr 0x350-byte partitions,
    /// …) lands at the physical SRAMCAN word it programmed.
    ram: Rc<RefCell<Vec<u32>>>,
    /// Absolute SRAMCAN word offset of this node's STATIC MMIO window
    /// (partition seat from mod.rs `configure`). Used only to index
    /// the compact fixed layout and the unprogrammed H7 fallback
    /// (`ram_partition_words` + fixed relative offset) and to map this
    /// node's MMIO RAM slot into the shared array. NOT subtracted
    /// from programmed area fields (those are absolute — see header).
    ram_partition_words: usize,
    /// Absolute guest window [base, base+size) pushed by mod.rs.
    ram_abs_base: u32,
    ram_abs_size: u32,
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
            tx_pending: 0, ndta: 0, txbto: 0, txbcf: 0, tx_put_next: 0, hpms: 0,
            ram: Rc::new(RefCell::new(vec![0; words])),
            ram_partition_words: 0, ram_abs_base: 0, ram_abs_size: 0,
        }
    }

    fn h7_programmed(&self) -> bool {
        self.sidfc != 0 || self.xidfc != 0 || self.rxf0c != 0 || self.rxf1c != 0 || self.txbc != 0 || self.txefc != 0
    }

    /// Area-register start field (bits[15:2]) = absolute SRAMCAN word
    /// offset (HAL `word << Pos(2)`; Zephyr byte offset & GENMASK(15,2)).
    fn addr2word(reg: u32) -> usize {
        ((reg & 0xFFFC) >> 2) as usize
    }

    /// Shared-array index for an area start: the programmed absolute
    /// SRAMCAN word on H7-programmed configs, else the fixed relative
    /// offset inside this node's static partition (compact law /
    /// unprogrammed fallback — byte-identical to the pre-fix model).
    fn area_idx(&self, programmed_word: usize, fallback_rel: usize) -> usize {
        if self.variant == Variant::H7 && self.h7_programmed() {
            programmed_word
        } else {
            self.ram_partition_words + fallback_rel
        }
    }

    fn std_off(&self) -> (usize, usize) {
        if self.variant == Variant::H7 && self.h7_programmed() {
            (Self::addr2word(self.sidfc), ((self.sidfc >> 16) & 0xFF) as usize)
        } else {
            (self.area_idx(0, G4_STD_OFF), 28)
        }
    }
    fn ext_off(&self) -> (usize, usize) {
        if self.variant == Variant::H7 && self.h7_programmed() {
            (Self::addr2word(self.xidfc), ((self.xidfc >> 16) & 0xFF) as usize)
        } else {
            (self.area_idx(0, G4_EXT_OFF), 8)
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
            (self.area_idx(0, G4_RX0_OFF), 3)
        } else {
            (self.area_idx(0, G4_RX1_OFF), 3)
        }
    }
    /// Dedicated Rx Buffer area: (base word, element words).
    /// Programmed RBSA (absolute SRAMCAN word, §211 law) when the
    /// programmable variant is configured; element size from RXESC
    /// RBDS[10:8] (H7 SVD), else the compact 18-word element. The
    /// unprogrammed-H7 fallback has no fixed RxBuffer area in the
    /// compact layout it borrows — seat it just past the compact TX
    /// area (partition + 212w, documented choice; only reachable by
    /// an SFEC/EFEC=7 filter in an otherwise unprogrammed config).
    fn rxbuf_area(&self) -> (usize, usize) {
        if self.variant == Variant::H7 && (self.h7_programmed() || self.rxbc != 0) {
            (Self::addr2word(self.rxbc), 2 + Self::ds_bytes((self.rxesc >> 8) & 7) / 4)
        } else {
            (self.ram_partition_words + G4_TX_OFF + 3 * G4_ELEM_WORDS, G4_ELEM_WORDS)
        }
    }
    fn txev_area(&self) -> (usize, usize) {
        if self.variant == Variant::H7 && self.h7_programmed() {
            (Self::addr2word(self.txefc), ((self.txefc >> 16) & 0x3F) as usize)
        } else {
            (self.area_idx(0, G4_TXEV_OFF), 3)
        }
    }
    fn tx_area(&self) -> (usize, usize, usize) {
        // (base word, total buffers, first FIFO buffer index)
        if self.variant == Variant::H7 && self.h7_programmed() {
            let ded = ((self.txbc >> 16) & 0x3F) as usize;
            let fifo = ((self.txbc >> 24) & 0x3F) as usize;
            (Self::addr2word(self.txbc), ded + fifo, ded)
        } else {
            (self.area_idx(0, G4_TX_OFF), 3, 0)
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
        // Out-of-window absolute words (guest misprogram) read 0 and
        // drop writes — bounds-checked, never panics (MRAM size law
        // beyond the modelled SRAMCAN window is a documented store).
        self.ram.borrow().get(idx).copied().unwrap_or(0)
    }
    fn ram_wr(&mut self, idx: usize, v: u32) {
        let mut ram = self.ram.borrow_mut();
        if idx < ram.len() {
            ram[idx] = v;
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
                // IR.DRX (bit19, programmable variant) is routed by
                // its own ILS bit19 (stm32h743xx.h FDCAN_ILS_DRXE);
                // every other bit keeps the compact group mapping.
                let line1 = if self.variant == Variant::H7 && b == 19 {
                    (self.ils >> 19) & 1 != 0
                } else {
                    (self.ils >> group(b)) & 1 != 0
                };
                if line1 { l1 |= 1 << b; } else { l0 |= 1 << b; }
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
    /// Some((destination, filter_index, accepted_nonmatching)) or
    /// None (drop/reject).
    fn eval_filter(&self, f: &Staged) -> Option<(RxDest, u32, bool)> {
        let anfe = (self.rxgfc >> 2) & 3;
        let anfs = (self.rxgfc >> 4) & 3;
        let global = |fifo_act: u32| -> Option<(RxDest, u32, bool)> {
            match fifo_act {
                0 => Some((RxDest::Fifo(0), 0x7F, true)),
                1 => Some((RxDest::Fifo(1), 0x7F, true)),
                _ => None, // 2 reject; 3 reserved -> reject (documented)
            }
        };
        if f.ext {
            let (base, count) = self.ext_off();
            for i in 0..count {
                let w1 = self.ram_rd(base + i * 2);
                let w2 = self.ram_rd(base + i * 2 + 1);
                let efec = (w1 >> 29) & 7;
                if efec == 0 { continue; }
                let id1 = w1 & 0x1FFF_FFFF;
                if efec == 7 {
                    // TO_RXBUFFER: matches EFID1 only (EFT ignored);
                    // buffer index = filter word2 bits[5:0] (HAL
                    // ConfigFilter ext encoding). Programmable
                    // variant only — compact treats 7 as disabled.
                    if self.variant == Variant::H7 && f.id == id1 {
                        return Some((RxDest::RxBuf(w2 & 0x3F), i as u32, false));
                    }
                    continue;
                }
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
                        1 | 4 | 5 => Some((RxDest::Fifo(0), i as u32, false)),
                        2 | 6 => Some((RxDest::Fifo(1), i as u32, false)),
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
                if sfec == 0 { continue; }
                let id1 = (w >> 16) & 0x7FF;
                if sfec == 7 {
                    // TO_RXBUFFER: matches SFID1 only (SFT ignored);
                    // buffer index = filter word bits[5:0] (HAL
                    // ConfigFilter std encoding; bit8 = calibration
                    // flag, ignored here). Programmable only.
                    if self.variant == Variant::H7 && f.id == id1 {
                        return Some((RxDest::RxBuf(w & 0x3F), i as u32, false));
                    }
                    continue;
                }
                let id2 = w & 0x7FF;
                let sft = (w >> 30) & 3;
                let hit = match sft {
                    0 => (f.id & id2) == id1,
                    1 => f.id == id1 || f.id == id2,
                    _ => (id1 <= f.id && f.id <= id2) || (id2 <= f.id && f.id <= id1),
                };
                if hit {
                    return match sfec {
                        1 | 4 | 5 => Some((RxDest::Fifo(0), i as u32, false)),
                        2 | 6 => Some((RxDest::Fifo(1), i as u32, false)),
                        _ => None,
                    };
                }
            }
            global(anfs)
        }
    }

    /// Write one RX element (word0/word1/data words, HAL
    /// FDCAN_CopyMessageToRAM packing) at an absolute SRAMCAN word.
    /// Shared by the FIFO and dedicated-Rx-Buffer store paths.
    fn write_rx_element(&mut self, at: usize, f: &Staged, fidx: u32, anmf: bool) {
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
    }

    /// Store a received frame into a FIFO element or a dedicated Rx
    /// Buffer. Returns when the frame was consumed (stored or
    /// deliberately rejected/dropped).
    fn receive(&mut self, sys: &System, f: &Staged) {
        if self.cccr & 1 != 0 {
            return; // INIT: no reception
        }
        // Remote rejection (RXGFC RRFE/RRFS).
        if f.rtr {
            let rej = if f.ext { (self.rxgfc >> 1) & 1 != 0 } else { self.rxgfc & 1 != 0 };
            if rej { return; }
        }
        let Some((dest, fidx, anmf)) = self.eval_filter(f) else { return };
        match dest {
            RxDest::Fifo(fifo) => {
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
                self.write_rx_element(at, f, fidx, anmf);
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
            RxDest::RxBuf(buf) => {
                // Dedicated Rx Buffer: overwrite-in-place store at
                // RBSA + buf*elem_words (HAL GetRxMessage RxBufferSA
                // law), NDAT New-Data bit + IR.DRX, HPMS descriptor
                // (BIDX=buf, MSI=2 = RxBuffer, FIDX, FLST=ext).
                let (base, words) = self.rxbuf_area();
                let at = base + (buf as usize) * words;
                self.write_rx_element(at, f, fidx, anmf);
                self.ndta |= 1u64 << (buf & 63);
                self.ir |= 1 << 19; // DRX: message stored to dedicated Rx Buffer
                self.hpms = (buf & 0x3F) | (2 << 6) | ((fidx & 0x7F) << 8) | ((f.ext as u32) << 15);
                self.pend(sys);
            }
        }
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
            // Name defaults are the G474 SVD seats (stm32g474.svd);
            // mod.rs `configure` overrides them from each map's own
            // SVD <interrupt> entries (H7 19/21…, N6 180/181…, U5 39/40).
            "FDCAN1" => (1u8, 21, 22),
            "FDCAN2" => (2u8, 86, 87),
            "FDCAN3" => (3u8, 88, 89),
            // Plain "FDCAN" (G474 @0x4000A400 definition block) and
            // "FDCAN1_RAM" (U575 @0x4000AC00) are message-RAM seats,
            // claimed as FdcanRam windows by mod.rs — no reg slot here.
            _ => return None,
        };
        Some(Box::new(Self { core: Rc::new(RefCell::new(Core::new(node, Variant::G4, irq0, irq1))) }))
    }

    /// Seat this node from SVD facts computed in mod.rs from_svd:
    /// `programmable` = the block defines SIDFC (H7/N6 register map);
    /// `ram_abs_base`/`ram_abs_size` = this node's static guest
    /// message-RAM MMIO window; `ram_partition_words` = that window's
    /// absolute SRAMCAN word offset; `shared_ram` = the system's one
    /// SRAMCAN array (all FDCAN nodes share it — see Core::ram);
    /// irq0/irq1 < 0 keeps the name default.
    #[allow(clippy::too_many_arguments)]
    pub fn configure(&mut self, programmable: bool, ram_abs_base: u32, ram_abs_size: u32,
                     ram_partition_words: usize, irq0: i32, irq1: i32,
                     shared_ram: Rc<RefCell<Vec<u32>>>) {
        let mut c = self.core.borrow_mut();
        if programmable {
            c.variant = Variant::H7;
        }
        c.ram = shared_ram;
        // Grow the shared array to cover this node's static window
        // (later nodes extend it further; build-time only).
        let need = ram_partition_words + (ram_abs_size / 4).max(1) as usize;
        {
            let mut ram = c.ram.borrow_mut();
            if ram.len() < need {
                ram.resize(need, 0);
            }
        }
        c.ram_abs_base = ram_abs_base;
        c.ram_abs_size = ram_abs_size;
        c.ram_partition_words = ram_partition_words;
        if irq0 >= 0 { c.irq0 = irq0; }
        if irq1 >= 0 { c.irq1 = irq1; }
    }

    pub fn core_rc(&self) -> Rc<RefCell<Core>> {
        self.core.clone()
    }
    pub fn node_index(&self) -> u8 { self.core.borrow().node }
    pub fn is_h7(&self) -> bool { self.core.borrow().variant == Variant::H7 }
    /// Guest message-RAM window (start, end) for mod.rs to push.
    pub fn ram_window(&self) -> (u32, u32) {
        let c = self.core.borrow();
        (c.ram_abs_base, c.ram_abs_base + c.ram_abs_size)
    }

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
                        0x98 => c.ndta as u32,                // NDAT1 New Data buffers 0..31
                        0x9C => (c.ndta >> 32) as u32,        // NDAT2 New Data buffers 32..63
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
            // Compact ILS is the 7-group select; the programmable
            // variant additionally routes IR.DRX by ILS bit19.
            0x58 => c.ils = if c.variant == Variant::H7 { v } else { v & 0x7F },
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
                        0x98 => c.ndta &= !(v as u64),           // NDAT1 w1c clear
                        0x9C => c.ndta &= !((v as u64) << 32),  // NDAT2 w1c clear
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
        // MMIO window offset -> absolute SRAMCAN word in the shared array.
        c.ram_rd(c.ram_partition_words + (offset >> 2) as usize)
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        let mut c = self.core.borrow_mut();
        let idx = c.ram_partition_words + (offset >> 2) as usize;
        c.ram_wr(idx, value);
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
    fn h7_programmed_layout_node1_hal_partition() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        fdcan_clear_staged();
        let p = Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h743.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let sys = test_dummy_system();
        let (f1, ram) = (0x4000_A000u32, 0x4000_AC00u32);
        let wr = |a: u32, v: u32| p.write(&sys, a, 4, v);
        let rd = |a: u32| p.read(&sys, a, 4);
        // HAL FDCAN_CalcultateRamBlockAddresses shape, MessageRAMOffset=0:
        // words: std@0(2), ext@2(1x2w), rx0@4(3x4w), rx1@16(2x5w),
        // rxbuf@26(0), txev@26(3x2w), txbuf@32(ded1+fifo2, 4w each).
        wr(f1 + 0x84, 2 << 16); // SIDFC FLSSA=0 LSS=2
        wr(f1 + 0x88, (1 << 16) | (2 << 2)); // XIDFC FLESA=2 LSE=1
        wr(f1 + 0xA0, (3 << 16) | (4 << 2)); // RXF0C F0SA=4 F0S=3
        wr(f1 + 0xB0, (2 << 16) | (16 << 2)); // RXF1C F1SA=16 F1S=2
        wr(f1 + 0xAC, 26 << 2); // RXBC RBSA=26
        wr(f1 + 0xF0, (3 << 16) | (26 << 2)); // TXEFC EFSA=26 EFS=3
        wr(f1 + 0xC0, (2 << 24) | (1 << 16) | (32 << 2)); // TXBC TBSA=32 NDTB=1 TFQS=2
        wr(f1 + 0xBC, 1 << 4); // RXESC F0DS=0 (8B) F1DS=1 (12B)
        wr(f1 + 0xC8, 0); // TXESC TBDS=0 (8B)
        wr(f1 + 0x1C, 0x0007_0C06); // NBTP
        wr(f1 + 0x18, 0); // CCCR leave INIT
        wr(f1 + 0x10, 1 << 4); // TEST LBCK
        // std filter0 @word0: list 0x123 -> FIFO0; filter1 @word1: 0x124 -> FIFO1
        wr(ram, (1 << 30) | (1 << 27) | (0x123 << 16) | 0x123);
        wr(ram + 4, (1 << 30) | (2 << 27) | (0x124 << 16) | 0x124);
        // ext filter @word2: EFEC=2 (FIFO1) EFT=1 id1=0x12345
        wr(ram + 8, (2 << 29) | 0x12345);
        wr(ram + 12, (1 << 30) | 0x12345);
        // TX dedicated buf0 @word32: id 0x123 DLC4 "PING" EFC=1
        let at = ram + 32 * 4;
        wr(at, 0x123 << 18);
        wr(at + 4, (1 << 23) | (4 << 16));
        wr(at + 8, 0x474E_4950);
        // TX FIFO buf1 @word36: id 0x124 DLC2 "AB"
        let at2 = ram + 36 * 4;
        wr(at2, 0x124 << 18);
        wr(at2 + 4, 2 << 16);
        wr(at2 + 8, 0x0000_4241);
        wr(f1 + 0xD0, 0b11); // TXBAR buf0+buf1
        adv(&p, &sys, 300_000);
        // first (lowest ID) frame looped back into RXFIFO0 @word4
        assert_eq!(rd(f1 + 0xA4) & 0xF, 1, "RXF0S F0FL=1 after buf0 loopback");
        assert_eq!(rd(ram + 4 * 4) >> 18, 0x123, "RX0 elem0 @word4 ID");
        assert_eq!(&rd(ram + 4 * 4 + 8).to_le_bytes(), b"PING", "RX0 elem0 data");
        // event FIFO @word26
        assert_eq!(rd(ram + 26 * 4) >> 18, 0x123, "TXEV elem0 @word26 ID");
        adv(&p, &sys, 300_000);
        // second frame via std filter1 -> RXFIFO1 @word16
        assert_eq!(rd(f1 + 0xB4) & 0xF, 1, "RXF1S F1FL=1 after buf1 loopback");
        assert_eq!(rd(ram + 16 * 4) >> 18, 0x124, "RX1 elem0 @word16 ID");
        assert_eq!(&rd(ram + 16 * 4 + 8).to_le_bytes()[..2], b"AB", "RX1 elem0 data");
        // second FIFO0 frame lands at elem1 = word4+4 (8B element size)
        p.fdcan_inject(&sys, 1, 0x123, b"WXYZ", false, false, false, false);
        assert_eq!(rd(ram + 8 * 4) >> 18, 0x123, "RX0 elem1 @word8 ID (inject)");
        assert_eq!(&rd(ram + 8 * 4 + 8).to_le_bytes(), b"WXYZ", "RX0 elem1 data (inject)");
        // extended frame via ext filter -> FIFO1 elem1 @word16+5 (12B element)
        p.fdcan_inject(&sys, 1, 0x12345, b"EXT!", true, false, false, false);
        assert_eq!(rd(ram + 21 * 4) & 0x1FFF_FFFF, 0x12345, "RX1 elem1 @word21 ext ID");
    }

    #[test]
    fn h7_programmed_layout_node2_hal_equal_split() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        fdcan_clear_staged();
        let p = Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h743.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let sys = test_dummy_system();
        let (f2, ram2) = (0x4000_A400u32, 0x4000_AC00u32 + 0x1400);
        let wr = |a: u32, v: u32| p.write(&sys, a, 4, v);
        let rd = |a: u32| p.read(&sys, a, 4);
        // HAL equal-split convention: MessageRAMOffset = 0x1400/4 = 0x500 words.
        let base_w: u32 = 0x500;
        // Same HAL-shaped config as node1, shifted by base_w words.
        wr(f2 + 0x84, (2 << 16) | (base_w << 2)); // SIDFC FLSSA=0x500 LSS=2
        wr(f2 + 0x88, (1 << 16) | ((base_w + 2) << 2)); // XIDFC FLESA
        wr(f2 + 0xA0, (3 << 16) | ((base_w + 4) << 2)); // RXF0C
        wr(f2 + 0xB0, (2 << 16) | ((base_w + 16) << 2)); // RXF1C
        wr(f2 + 0xAC, (base_w + 26) << 2); // RXBC
        wr(f2 + 0xF0, (3 << 16) | ((base_w + 26) << 2)); // TXEFC
        wr(f2 + 0xC0, (2 << 24) | (1 << 16) | ((base_w + 32) << 2)); // TXBC
        wr(f2 + 0xBC, 1 << 4); // RXESC
        wr(f2 + 0xC8, 0); // TXESC
        wr(f2 + 0x1C, 0x0007_0C06);
        wr(f2 + 0x18, 0);
        wr(f2 + 0x10, 1 << 4); // LBCK
        wr(ram2, (1 << 30) | (1 << 27) | (0x321 << 16) | 0x321); // std filter @partition+0
        let at = ram2 + 32 * 4;
        wr(at, 0x321 << 18);
        wr(at + 4, 2 << 16);
        wr(at + 8, 0x0000_4241); // "AB"
        wr(f2 + 0xD0, 1); // TXBAR buf0
        adv(&p, &sys, 300_000);
        assert_eq!(rd(f2 + 0xA4) & 0xF, 1, "FDCAN2 RXF0S F0FL=1 (HAL offset partition)");
        assert_eq!(rd(ram2 + 4 * 4) >> 18, 0x321, "FDCAN2 RX0 elem ID @partition+word4");
        assert_eq!(&rd(ram2 + 4 * 4 + 8).to_le_bytes()[..2], b"AB", "FDCAN2 RX0 data");
    }

    // Fail-pre pin for the §207 programmed-layout defect: with the old
    // per-node arrays + base subtraction, this Zephyr-partition config
    // stored the RX element in node2's private array (physical word 0
    // of the 0x4000C000 window) instead of SRAMCAN word 0xD4+44 — the
    // guest read at SRAMCAN+0x350+44*4 saw 0.
    #[test]
    fn h7_programmed_layout_node2_zephyr_partition() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        fdcan_clear_staged();
        let p = Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h743.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let sys = test_dummy_system();
        let (f2, sram) = (0x4000_A400u32, 0x4000_AC00u32);
        let wr = |a: u32, v: u32| p.write(&sys, a, 4, v);
        let rd = |a: u32| p.read(&sys, a, 4);
        // Zephyr stm32h7.dtsi fdcan2: message_ram @SRAMCAN+0x350 bytes,
        // mram-cfg <0x350 28 8 3 3 0 3 3>: byte offset 0x350 = word 0xD4.
        // Elements are 72B (18w) in Zephyr classic config.
        let base_w: u32 = 0x350 / 4;
        // words: std@0(28), ext@28(8x2w), rx0@44(3x18w), rx1@98(3x18w),
        // rxbuf@152(0), txev@152(3x2w), tx@158(3x18w) -- relative layout.
        wr(f2 + 0x84, (28 << 16) | (base_w << 2));
        wr(f2 + 0x88, (8 << 16) | ((base_w + 28) << 2));
        wr(f2 + 0xA0, (3 << 16) | ((base_w + 44) << 2));
        wr(f2 + 0xB0, (3 << 16) | ((base_w + 98) << 2));
        wr(f2 + 0xAC, (base_w + 152) << 2);
        wr(f2 + 0xF0, (3 << 16) | ((base_w + 152) << 2));
        wr(f2 + 0xC0, (3 << 24) | ((base_w + 158) << 2)); // TFQS=3 queue
        wr(f2 + 0xBC, (7) | (7 << 4) | (7 << 8)); // RXESC all 64B codes
        wr(f2 + 0xC8, 7); // TXESC 64B
        wr(f2 + 0x1C, 0x0007_0C06);
        wr(f2 + 0x18, 0);
        wr(f2 + 0x10, 1 << 4);
        let ram2 = sram + 0x350;
        wr(ram2, (1 << 30) | (1 << 27) | (0x321 << 16) | 0x321); // std filter0
        let at = ram2 + 158 * 4;
        wr(at, 0x321 << 18);
        wr(at + 4, (1 << 23) | (4 << 16)); // EFC=1, DLC=4
        wr(at + 8, 0x474E_4950); // "PING"
        wr(f2 + 0xD0, 1);
        adv(&p, &sys, 300_000);
        assert_eq!(rd(f2 + 0xA4) & 0xF, 1, "FDCAN2 RXF0S F0FL=1 (Zephyr 0x350B partition)");
        assert_eq!(rd(ram2 + 44 * 4) >> 18, 0x321, "FDCAN2 RX0 elem ID @+0x350+word44");
        assert_eq!(&rd(ram2 + 44 * 4 + 8).to_le_bytes(), b"PING", "FDCAN2 RX0 elem data");
        // Tx event FIFO element lands at the programmed EFSA (word 152).
        assert_eq!(rd(ram2 + 152 * 4) >> 18, 0x321, "FDCAN2 TXEV elem ID @+0x350+word152");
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

    // Dedicated Rx Buffer datapath (SFEC/EFEC=7, FDCAN_FILTER_TO_RXBUFFER).
    // Law (H7 HAL stm32h7xx_hal_fdcan.c HAL_FDCAN_ConfigFilter +
    // IsRxBufferMessageAvailable; stm32h743xx.h FDCAN_IR_DRX@19,
    // NDAT1/2 New-Data flags, RXESC RBDS): a std filter with SFEC=7
    // matches SFID1 only (FilterType ignored) and stores into Rx
    // Buffer RxBufferIndex (filter word bits[5:0]) at RBSA +
    // idx*elem_words(RBDS); an ext filter with EFEC=7 matches EFID1
    // only and takes the buffer index from filter word2 bits[5:0].
    // NDAT1/2 bit idx is set on store and cleared by writing 1;
    // IR.DRX (bit19) pends IT0/IT1 by IE bit19 + ILS bit19.
    #[test]
    fn h7_rxbuffer_dedicated_std_ext_ndta_drx() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        fdcan_clear_staged();
        let p = Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h743.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let sys = test_dummy_system();
        let (f1, ram) = (0x4000_A000u32, 0x4000_AC00u32);
        let wr = |a: u32, v: u32| p.write(&sys, a, 4, v);
        let rd = |a: u32| p.read(&sys, a, 4);
        // HAL-shaped programmed layout (words): std@0(2), ext@2(1x2w),
        // rx0@4(3x4w), rx1@16(2x5w), rxbuf@26(RBDS=16B=6w),
        // txev@300(3x2w), tx@306(ded1+fifo2, 4w each).
        wr(f1 + 0x84, 2 << 16); // SIDFC FLSSA=0 LSS=2
        wr(f1 + 0x88, (1 << 16) | (2 << 2)); // XIDFC FLESA=2 LSE=1
        wr(f1 + 0xA0, (3 << 16) | (4 << 2)); // RXF0C F0SA=4 F0S=3
        wr(f1 + 0xB0, (2 << 16) | (16 << 2)); // RXF1C F1SA=16 F1S=2
        wr(f1 + 0xAC, 26 << 2); // RXBC RBSA=26
        wr(f1 + 0xF0, (3 << 16) | (300 << 2)); // TXEFC EFSA=300 EFS=3
        wr(f1 + 0xC0, (2 << 24) | (1 << 16) | (306 << 2)); // TXBC TBSA=306 NDTB=1 TFQS=2
        wr(f1 + 0xBC, (2 << 8) | (1 << 4)); // RXESC F0DS=0 F1DS=1 RBDS=2 (16B)
        wr(f1 + 0xC8, 0); // TXESC TBDS=0 (8B)
        wr(f1 + 0x1C, 0x0007_0C06); // NBTP
        wr(f1 + 0x80, 2 << 4); // RXGFC ANFS=2 (reject non-matching std)
        wr(f1 + 0x18, 0); // CCCR leave INIT
        wr(f1 + 0x54, 1 << 19); // IE.DRXE
        wr(f1 + 0x5C, 1); // ILE.EIE0 (line0)
        // std filter0: SFEC=7 list 0x321 -> Rx Buffer 5 (HAL encoding:
        // (7<<27)|(ID1<<16)|RxBufferIndex, SFT bits zero).
        wr(ram, (7 << 27) | (0x321 << 16) | 5);
        // std filter1: SFEC=1 list 0x322 -> FIFO0 (regression path).
        wr(ram + 4, (1 << 30) | (1 << 27) | (0x322 << 16) | 0x322);
        // ext filter0: EFEC=7 EFID1=0x12345, word2 = Rx Buffer 40.
        wr(ram + 8, (7 << 29) | 0x12345);
        wr(ram + 12, 40);
        let buf5 = ram + (26 + 5 * 6) * 4; // RBSA + 5*6w = word56
        p.fdcan_inject(&sys, 1, 0x321, b"PING", false, false, false, false);
        assert_eq!(rd(f1 + 0xA4) & 0xF, 0, "SFEC=7 frame NOT stored to FIFO0");
        assert_eq!(rd(buf5) >> 18, 0x321, "RxBuf5 element ID");
        let w1 = rd(buf5 + 4);
        assert_eq!((w1 >> 16) & 0xF, 4, "RxBuf5 DLC=4");
        assert_eq!((w1 >> 24) & 0x7F, 0, "RxBuf5 FIDX=filter0");
        assert_eq!(&rd(buf5 + 8).to_le_bytes(), b"PING", "RxBuf5 data");
        assert_eq!(rd(f1 + 0x98), 1 << 5, "NDAT1 bit5 set");
        assert_eq!(rd(f1 + 0x9C), 0, "NDAT2 clear");
        assert_ne!(rd(f1 + 0x50) & (1 << 19), 0, "IR.DRX set");
        let hpms = rd(f1 + 0x94);
        assert_eq!(hpms & 0x3F, 5, "HPMS.BIDX=5");
        assert_eq!((hpms >> 6) & 3, 2, "HPMS.MSI=2 (RxBuffer)");
        assert!(sys.p.nvic.borrow().irq_pending(19), "DRX pends IT0 (FDCAN1_IT0=19)");
        assert!(!sys.p.nvic.borrow().irq_pending(21), "DRX does not pend IT1 by default");
        // Second frame overwrites the dedicated buffer; NDTA stays set.
        p.fdcan_inject(&sys, 1, 0x321, b"PONG", false, false, false, false);
        assert_eq!(&rd(buf5 + 8).to_le_bytes(), b"PONG", "RxBuf5 overwritten by new frame");
        // NDTA clear is write-1-to-clear (HAL IsRxBufferMessageAvailable).
        wr(f1 + 0x98, 1 << 5);
        assert_eq!(rd(f1 + 0x98), 0, "NDAT1 bit5 cleared by w1c write");
        // Extended filter EFEC=7 -> Rx Buffer 40 (NDAT2 bit8).
        let buf40 = ram + (26 + 40 * 6) * 4; // word266
        p.fdcan_inject(&sys, 1, 0x12345, b"EXT!", true, false, false, false);
        assert_eq!(rd(buf40) & 0x1FFF_FFFF, 0x12345, "RxBuf40 ext ID");
        assert_ne!(rd(buf40) & (1 << 30), 0, "RxBuf40 XTD set");
        assert_eq!(&rd(buf40 + 8).to_le_bytes(), b"EXT!", "RxBuf40 data");
        assert_eq!(rd(f1 + 0x9C), 1 << 8, "NDAT2 bit8 (buffer40) set");
        let hpms = rd(f1 + 0x94);
        assert_eq!(hpms & 0x3F, 40, "HPMS.BIDX=40");
        assert_eq!((hpms >> 6) & 3, 2, "HPMS.MSI=2 (RxBuffer, ext)");
        assert_ne!(hpms & (1 << 15), 0, "HPMS.FLST=ext list");
        // Non-matching std frame rejected by global filter (ANFS=2):
        // NDTA unchanged, FIFO0 untouched.
        p.fdcan_inject(&sys, 1, 0x7FF, b"NOPE", false, false, false, false);
        assert_eq!(rd(f1 + 0xA4) & 0xF, 0, "rejected frame not stored");
        assert_eq!(rd(f1 + 0x98), 0, "no new NDAT1 after reject");
        // FIFO0-matched filter in the same config still lands in FIFO0.
        p.fdcan_inject(&sys, 1, 0x322, b"FIFO", false, false, false, false);
        assert_eq!(rd(f1 + 0xA4) & 0xF, 1, "FIFO0 path unchanged alongside RxBuffer filters");
        assert_eq!(rd(ram + 4 * 4) >> 18, 0x322, "FIFO0 elem0 ID");
        // ILS bit19 routes DRX to line1 (IT1=21), not line0.
        sys.p.nvic.borrow_mut().clear_pending(19);
        wr(f1 + 0x50, 1 << 19); // IR w1c DRX
        wr(f1 + 0x58, 1 << 19); // ILS.DRXE
        wr(f1 + 0x5C, 2); // ILE.EIE1
        wr(f1 + 0x98, 1 << 5); // (already clear; keeps NDAT1 at 0)
        p.fdcan_inject(&sys, 1, 0x321, b"PING", false, false, false, false);
        assert!(sys.p.nvic.borrow().irq_pending(21), "DRX pends IT1 with ILS bit19 (FDCAN1_IT1=21)");
        assert!(!sys.p.nvic.borrow().irq_pending(19), "DRX does not pend IT0 with ILS bit19");
        // Wire loopback: dedicated TX buffer frame returns into RxBuf5.
        wr(f1 + 0x58, 0); // ILS back to line0 routing
        wr(f1 + 0x5C, 1);
        wr(f1 + 0x10, 1 << 4); // TEST.LBCK
        let at = ram + 306 * 4;
        wr(at, 0x321 << 18);
        wr(at + 4, 4 << 16); // DLC=4
        wr(at + 8, 0x4B42_434C); // "LCBK" little-endian word
        wr(f1 + 0xD0, 1); // TXBAR buf0 (dedicated)
        adv(&p, &sys, 300_000);
        assert_eq!(&rd(buf5 + 8).to_le_bytes(), b"LCBK", "loopback TX landed in RxBuf5");
        assert_eq!(rd(f1 + 0x98), 1 << 5, "NDAT1 bit5 set again by loopback frame");
    }

    // Compact variant (G4/U5/H5/L5 fixed layout): the HAL filter
    // config set has no TO_RXBUFFER (stm32g4xx_hal_fdcan.h defines
    // SFEC/EFEC 0..6 only) and the compact SVDs carry no NDAT/RXBC
    // registers — SFEC=7 stays disabled there, as before.
    #[test]
    fn g4_sfec7_stays_disabled_no_rxbuffer() {
        let _g = FDCAN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = g474();
        let sys = test_dummy_system();
        start(&p, &sys, F1);
        p.write(&sys, F1 + 0x80, 4, 2 << 4); // RXGFC ANFS=2 reject (isolates the filter)
        std_filter(&p, &sys, RAM1, 0, 0x123, 7); // SFEC=7 on compact map
        p.fdcan_inject(&sys, 1, 0x123, b"HELLO", false, false, false, false);
        assert_eq!(p.read(&sys, F1 + 0x90, 4) & 0xF, 0, "compact SFEC=7 does not store to FIFO0");
        assert_eq!(p.read(&sys, RAM1 + RX0_OFF, 4), 0, "compact SFEC=7 leaves FIFO0 elem zero");
    }
}
