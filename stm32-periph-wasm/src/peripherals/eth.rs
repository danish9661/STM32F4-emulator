use crate::system::{System, self};
use super::Peripheral;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console)]
    fn error(s: &str);
}

// Interrupt bits for DMASR (CMSIS stm32f407xx.h: ETH_DMASR_*_Pos)
const DMA_TS:  u32 = 1 << 0;  // Transmit status
const DMA_TPSS: u32 = 1 << 1; // Transmit process stopped
const DMA_TBUS: u32 = 1 << 2; // Transmit buffer unavailable
const DMA_TJTS: u32 = 1 << 3; // Transmit jabber timeout
const DMA_ROS:  u32 = 1 << 4;  // Receive overflow
const DMA_TUS:  u32 = 1 << 5;  // Transmit underflow
const DMA_RS:  u32 = 1 << 6;  // Receive status
const DMA_RBUS: u32 = 1 << 7;  // Receive buffer unavailable
const DMA_RPSS: u32 = 1 << 8;  // Receive process stopped
const DMA_RWTS: u32 = 1 << 9;  // Receive watchdog timeout status (NOT pause:
                               // silicon has no PWTS bit; the TX-stall hold
                               // time is reported via a process atomic and
                               // ORed into DMASR reads, never latched here)
const DMA_ETS:  u32 = 1 << 10; // Early transmit status
const DMA_FBES: u32 = 1 << 13; // Fatal bus error status
const DMA_ERS:  u32 = 1 << 14; // Early receive status
const DMA_AIS:  u32 = 1 << 15; // Abnormal interrupt summary
const DMA_NIS:  u32 = 1 << 16; // Normal interrupt summary

// Interrupt enable bits for DMAIER (CMSIS: ETH_DMAIER_*_Pos; same positions)
const DMAIER_NISE: u32 = 1 << 16;
const DMAIER_AISE: u32 = 1 << 15;
const DMAIER_ERIE: u32 = 1 << 14;
const DMAIER_FBEIE: u32 = 1 << 13;
const DMAIER_ETIE: u32 = 1 << 10;
const DMAIER_RWTIE: u32 = 1 << 9;
const DMAIER_RPSIE: u32 = 1 << 8;
const DMAIER_RBUIE: u32 = 1 << 7;
const DMAIER_RIE: u32 = 1 << 6;
const DMAIER_TUIE: u32 = 1 << 5;
const DMAIER_ROIE: u32 = 1 << 4;
const DMAIER_TJTIE: u32 = 1 << 3;
const DMAIER_TBUIE: u32 = 1 << 2;
const DMAIER_TPSIE: u32 = 1 << 1;
const DMAIER_TIE: u32 = 1 << 0;

const ETH_IRQ: i32 = 61;

const WRITE1CLEAR: u32 = DMA_TS | DMA_TPSS | DMA_TBUS | DMA_TJTS | DMA_ROS | DMA_TUS
    | DMA_RS | DMA_RBUS | DMA_RPSS | DMA_RWTS | DMA_ETS | DMA_FBES | DMA_ERS;

enum BlockType { Mac, Mmc, Ptp, Dma }

pub struct EthernetMac {
    block: BlockType,
    maccr: u32, macffr: u32, machthr: u32, machtlr: u32,
    macmiiar: u32, macmiidr: u32, macfcr: u32, macvlantr: u32,
    macpmtcsr: u32, macsr: u32, macimr: u32,
    maca0hr: u32, maca0lr: u32,
    maca1hr: u32, maca1lr: u32,
    maca2hr: u32, maca2lr: u32,
    maca3hr: u32, maca3lr: u32,
    mmccr: u32, mmcrir: u32, mmctir: u32,
    mmcrimr: u32, mmctimr: u32,
    mmctgfsccr: u32, mmctgfmsccr: u32, mmctgfcr: u32,
    mmcrfcecr: u32, mmcrfaecr: u32, mmcrgufcr: u32,
    ptptscr: u32, ptpssir: u32,
    ptptshur: u32, ptptslur: u32, ptptsar: u32,
    ptptthr: u32, ptpttlr: u32, ptptssr: u32, ptpppscr: u32,
    dmabmr: u32, dmatpdr: u32, dmarpdr: u32,
    dmardlar: u32, dmatdlar: u32, dmasr: u32, dmaomr: u32,
    dmaier: u32, dmamfbocr: u32, dmarswtr: u32,
    dmachtdr: u32, dmachrdr: u32,
    dmachtbar: u32, dmachrbar: u32,
    rx_enabled: bool, tx_enabled: bool,
    pending_tx_done: bool, pending_rx_done: bool,
    // MDIO/MII operation latched by a MACMIIAR write with MB set; completed
    // on the next tick (firmware polls MB). Data for MW comes from MACMIIDR.
    mii_pending: bool, mii_mw: bool, mii_phy: u8, mii_reg: u8, mii_wdata: u16,
    // PHY peer (DP83848-compatible register set at address 0): BCR, AN
    // advertisement, partner ability, and the negotiated outcome. BMSR link
    // is always up (the peer is the cable); AN completes ~20000 virtual
    // instructions after enable/restart. The outcome is reported, never
    // forced into MACCR — like silicon, the driver programs FES/DM itself.
    phy_bcr: u16, phy_anar: u16, phy_anlpar: u16,
    phy_speed100: bool, phy_full: bool, phy_an_done: bool, phy_done_at: u64,
    // Link/carrier state (the wire peer). Default up; dropped by
    // eth_set_link (harness-driven — firmware cannot change the wire).
    // Gates BMSR/PHYSTS link bits and TX completion (dead wire = no TS,
    // NC status); deferral (DB) keys off rx_busy_until in half-duplex.
    phy_link: bool,
    // TX wire pacing: virtual-instruction count until the wire is free.
    // Set by eth_tx_wire_busy(len); TS completion waits for it.
    tx_busy_until: u64,
    // COL stretch: set to the TX wire end when an armed collision is
    // consumed (take). The COL pin reads HIGH until then — a collided
    // transmission's observable footprint (documented model choice: on
    // silicon COL pulses mid-frame, too fast for firmware to sample).
    col_until: u64,
    col_pending: bool,
    // One-shot pause-frame emission (MACFCR FCB/BPA with TFCE): consumed
    // by the driver, which builds the 64 B pause frame itself. (The RX
    // stall hold-time and the target-reached latch are cross-block state
    // and live in system.rs globals, next to the wire mirrors — fields
    // here are per-block-instance and invisible across blocks.)
    pending_pause_tx: bool,
    // RX wire pacing (same clock): set by eth_rx_wire_busy(len) at frame
    // delivery; RS completion waits for it.
    rx_busy_until: u64,
    // Single-node collision injection (half-duplex error-reporting path):
    // armed by eth_arm_collision, consumed once by eth_take_collision.
    // There is no contending peer, so this models the MAC's error
    // response (EC + CC status), not backoff timing.
    tx_collide_armed: bool,
    // PTP timebase (binary 2^31 rollover): current time, update shadow,
    // target + armed flag, and the last tick the clock was advanced on.
    ptp_sec: u32, ptp_sub: u32,
    ptp_tsec: u32, ptp_tsub: u32, ptp_target_armed: bool, ptp_last: u64,
    // Fine-correction accumulator (silicon algorithm): pacc grows by the
    // LATCHED addend every core tick and each 2^32 wrap adds latched SSINC
    // to the subseconds. SAR/SSINC writes take effect only on TSFCU
    // (like silicon); addend 0 (reset) = clock stopped.
    ptp_acc: u64, ptp_addend: u32, ptp_ssinc: u32,
    // PPS output: edge counter + subsecond residue. Frequency from
    // PTPPPSCR[3:0] as 2^n Hz (0000 = 1 Hz .. 1111 = 32768 Hz), gated by
    // TSE. The counter is the observable sink (read via eth_pps_count,
    // e.g. by a test harness like a scope probe on the pin).
    pps_count: u32, pps_acc: u64,
    // Wakeup frame filter (4 filters; Synopsys DWC_gmac layout per the
    // ESP32 EMAC header, same core family): sequential writes to MACRWUFFR
    // (0x28), pointer reset by PMTCTL WFFRPR —
    //   words 0-3: Filter0-3 Byte Mask (bits 30:0; MSB must be zero —
    //     bit j covers frame byte [offset+j]);
    //   word 4: Filter3..0 Command bytes (byte i = filter i command;
    //     command bit 3 = multicast-only: pattern applies to multicast
    //     packets only);
    //   word 5: Filter3..0 Offset bytes (byte i = filter i frame offset);
    //   word 6: Filter1 CRC (high) | Filter0 CRC (low);
    //   word 7: Filter3 CRC (high) | Filter2 CRC (low).
    // CRC-16 poly 0x1021 init 0xFFFF over the selected bytes. A filter
    // matches when the CRC matches AND the DA type allows it: multicast/
    // broadcast always eligible; unicast only when GLOBU (PMTCTL bit 9)
    // is set (and never when the filter is multicast-only).
    wff: [u32; 8], wff_ptr: usize,
    // Deferred IRQ62 flag (WOL path): set inside the with_mac_mut closure
    // in eth_check_wol, drained after the scan. The NVIC borrow would
    // panic ("already borrowed") if taken inside the peripheral borrow
    // held by with_mac_mut — and eth_check_wol itself runs inside the
    // driver's wDeliverRx, which may already hold OTHER borrows.
    pmt_irq62: bool,
}

impl EthernetMac {
    fn new_default(block: BlockType) -> Self {
        Self {
            block,
            maccr: 0x0008000, macffr: 0, machthr: 0, machtlr: 0,
            macmiiar: 0, macmiidr: 0, macfcr: 0, macvlantr: 0,
            macpmtcsr: 0, macsr: 0, macimr: 0,
            maca0hr: 0x0010FFFF, maca0lr: 0xFFFFFFFF,
            maca1hr: 0x0000FFFF, maca1lr: 0xFFFFFFFF,
            maca2hr: 0x0000FFFF, maca2lr: 0xFFFFFFFF,
            maca3hr: 0x0000FFFF, maca3lr: 0xFFFFFFFF,
            mmccr: 0, mmcrir: 0, mmctir: 0,
            mmcrimr: 0, mmctimr: 0,
            mmctgfsccr: 0, mmctgfmsccr: 0, mmctgfcr: 0,
            mmcrfcecr: 0, mmcrfaecr: 0, mmcrgufcr: 0,
            ptptscr: 0x00002000, ptpssir: 0,
            ptptshur: 0, ptptslur: 0, ptptsar: 0,
            ptptthr: 0, ptpttlr: 0, ptptssr: 0, ptpppscr: 0,
            dmabmr: 0x00002101, dmatpdr: 0, dmarpdr: 0,
            dmardlar: 0, dmatdlar: 0, dmasr: 0, dmaomr: 0,
            dmaier: 0, dmamfbocr: 0, dmarswtr: 0,
            dmachtdr: 0, dmachrdr: 0,
            dmachtbar: 0, dmachrbar: 0,
            rx_enabled: false, tx_enabled: false,
            pending_tx_done: false, pending_rx_done: false,
            mii_pending: false, mii_mw: false, mii_phy: 0, mii_reg: 0, mii_wdata: 0,
            phy_bcr: 0x3100, phy_anar: 0x01E1, phy_anlpar: 0x45E1,
            phy_speed100: true, phy_full: true, phy_an_done: true, phy_done_at: 0,
            phy_link: true,
            tx_busy_until: 0,
            col_until: 0,
            col_pending: false,
            pending_pause_tx: false,
            rx_busy_until: 0,
            tx_collide_armed: false,
            ptp_sec: 0, ptp_sub: 0,
            ptp_tsec: 0, ptp_tsub: 0, ptp_target_armed: false, ptp_last: 0,
            ptp_acc: 0, ptp_addend: 0, ptp_ssinc: 0,
            pps_count: 0, pps_acc: 0,
            wff: [0; 8], wff_ptr: 0, pmt_irq62: false,
        }
    }

    fn block_id(&self) -> u8 {
        match self.block {
            BlockType::Mac => 0, BlockType::Mmc => 1,
            BlockType::Ptp => 2, BlockType::Dma => 3,
        }
    }

    fn mac_addr(&self) -> [u8; 6] {
        [(self.maca0hr >> 8) as u8, self.maca0hr as u8,
         (self.maca0lr >> 24) as u8, (self.maca0lr >> 16) as u8,
         (self.maca0lr >> 8) as u8, self.maca0lr as u8]
    }

    /// Live BMSR: abilities + MF-suppress + AN-complete (live) + AN-able +
    /// link (live — the peer is the cable, droppable via eth_set_link) +
    /// extended-status.
    fn phy_bmsr(&self) -> u16 {
        0x7849 | if self.phy_link { 0x0004 } else { 0 } | if self.phy_an_done { 0x0020 } else { 0 }
    }

    /// DP83848-style PHYSTS (reg 0x10): link + speed + duplex + AN-done.
    fn phy_physts(&self) -> u16 {
        (if self.phy_link { 1 << 0 } else { 0 })
            | (if self.phy_speed100 { 0 } else { 1 << 1 })
            | (if self.phy_full { 1 << 2 } else { 0 })
            | (if self.phy_an_done { 1 << 4 } else { 0 })
    }

    fn phy_reg_read(&self, reg: u8) -> u16 {
        match reg {
            0 => self.phy_bcr,
            1 => self.phy_bmsr(),
            2 => 0x0007, // PHYID1 (LAN8720A OUI)
            3 => 0xC0F1, // PHYID2 (LAN8720A model + rev)
            4 => self.phy_anar,
            5 => self.phy_anlpar,
            0x10 => self.phy_physts(),
            0x1F => (1 << 0) // link, same low bits as PHYSTS
                | (if self.phy_speed100 { 0 } else { 1 << 1 })
                | (if self.phy_full { 1 << 2 } else { 0 }),
            _ => 0,
        }
    }

    /// Highest common denominator of our advertisement and the partner's:
    /// 100FD > 100HD > 10FD > 10HD (ability bits 8:5 shared by ANAR/ANLPAR).
    fn phy_resolve(&mut self) {
        let common = self.phy_anar & self.phy_anlpar & 0x01E0;
        if common & 0x0100 != 0 {
            self.phy_speed100 = true; self.phy_full = true;
        } else if common & 0x0080 != 0 {
            self.phy_speed100 = true; self.phy_full = false;
        } else if common & 0x0040 != 0 {
            self.phy_speed100 = false; self.phy_full = true;
        } else {
            self.phy_speed100 = false; self.phy_full = false;
        }
    }

    fn phy_reg_write(&mut self, reg: u8, data: u16, now: u64) {
        match reg {
            0 => {
                if data & 0x8000 != 0 {
                    // Reset: defaults back, AN re-runs to completion.
                    self.phy_bcr = 0x3100;
                    self.phy_anar = 0x01E1;
                    self.phy_speed100 = true; self.phy_full = true;
                    self.phy_an_done = false;
                    self.phy_done_at = now + 20_000;
                    return;
                }
                self.phy_bcr = data;
                if data & 0x1000 != 0 {
                    // AN enabled: restart (explicit or via the enable edge)
                    // completes later; outcome resolves then.
                    if data & 0x0200 != 0 || !self.phy_an_done {
                        self.phy_an_done = false;
                        self.phy_done_at = now + 20_000;
                    }
                } else {
                    // Forced: outcome is immediate. done_at is parked in
                    // the future so the completion check below does not
                    // instantly "resolve" AN over the forced state.
                    self.phy_an_done = false;
                    self.phy_done_at = u64::MAX;
                    self.phy_speed100 = data & 0x2000 != 0;
                    self.phy_full = data & 0x0100 != 0;
                }
            }
            4 => self.phy_anar = data & 0x1FFF,
            _ => {}
        }
    }

    /// Complete a latched MDIO operation and clear MB (called from tick, so
    /// firmware polling MB observes it set, then clear — like silicon).
    fn phy_tick(&mut self, now: u64) {
        if !self.phy_an_done && now >= self.phy_done_at {
            self.phy_an_done = true;
            self.phy_resolve();
        }
        if self.mii_pending {
            self.mii_pending = false;
            if self.mii_phy == 0 {
                if self.mii_mw {
                    self.phy_reg_write(self.mii_reg, self.mii_wdata, now);
                } else {
                    self.macmiidr = self.phy_reg_read(self.mii_reg) as u32;
                }
            } else {
                // No other PHY on the MDIO bus: reads return 0xFFFF
                // (pulled-up MDIO), writes go nowhere.
                if !self.mii_mw {
                    self.macmiidr = 0xFFFF;
                }
            }
            self.macmiiar &= !1; // MB clears on completion
        }
    }
}

impl EthernetMac {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        match name {
            // H750 SVD merges MAC+MTL+DMA into one "ETH" block
            // @0x40028000 (size 0x11F0): claim it as the MAC block;
            // from_svd clamps the slot to the MAC window and the
            // Ethernet_DMA fallback claims +0x1000 (H745 pattern).
            "ETH" => Some(Box::new(Self::new_default(BlockType::Mac))),
            "Ethernet_MAC" => Some(Box::new(Self::new_default(BlockType::Mac))),
            "Ethernet_MMC" => Some(Box::new(Self::new_default(BlockType::Mmc))),
            "Ethernet_PTP" => Some(Box::new(Self::new_default(BlockType::Ptp))),
            "Ethernet_DMA" => Some(Box::new(Self::new_default(BlockType::Dma))),
            _ => None,
        }
    }

    fn deliver_pending_done(&mut self, sys: &System) {
        let now = system::instruction_count();
        // TX wire pacing: TS completion waits until the frame has
        // left the wire (set by eth_tx_wire_busy from the frame length
        // and MACCR FES). A received pause frame extends the silence
        // the same way (flow control, cross-block global).
        let tx_hold = self.tx_busy_until.max(system::eth_tx_pause_until());
        if self.pending_tx_done && (self.dmasr & DMA_TS) == 0 && now >= tx_hold {
            self.dmasr |= DMA_TS;
            self.pending_tx_done = false;
        }
        if self.pending_rx_done && (self.dmasr & DMA_RS) == 0 {
            // NOTE: RS fires at delivery (frame in guest memory), NOT after
            // the wire time — the guest must observe the frame while the
            // wire is still busy, or half-duplex deferral (which keys off
            // rx_busy_until) is unobservable by construction. Gating RS on
            // wire time was tried and made DEFER untestable; reverted.
            self.dmasr |= DMA_RS;
            self.pending_rx_done = false;
        }
        self.update_interrupt(sys);
    }

    /// Time math only (no target check): shared by tick and live reads.
    /// Silicon fine-correction algorithm: the TSFCU-latched addend
    /// accumulates every core tick and each 2^32 wrap adds latched SSINC
    /// subsecond units (binary 2^31 rollover into seconds). Addend 0
    /// (reset) = clock stopped. PPS edges accumulate alongside at
    /// 2^n Hz from PTPPPSCR (gated by TSE like the clock).
    fn ptp_now_advance(&mut self, now: u64) {
        if self.ptptscr & 1 == 0 {
            self.ptp_last = now;
            return;
        }
        let el = now.saturating_sub(self.ptp_last);
        self.ptp_last = now;
        if el > 0 {
            self.ptp_acc += self.ptp_addend as u64 * el;
            let wraps = (self.ptp_acc >> 32) as u32;
            self.ptp_acc &= 0xFFFF_FFFF;
            if wraps > 0 && self.ptp_ssinc != 0 {
                let (sub, carry) = self.ptp_sub.overflowing_add(wraps.wrapping_mul(self.ptp_ssinc));
                self.ptp_sub = sub;
                if carry {
                    self.ptp_sec = self.ptp_sec.wrapping_add(1);
                }
                let n = (self.ptpppscr & 0xF) as u32;
                if n < 31 {
                    let period = 1u64 << (31 - n);
                    self.pps_acc += wraps as u64 * self.ptp_ssinc as u64;
                    while self.pps_acc >= period {
                        self.pps_acc -= period;
                        self.pps_count = self.pps_count.wrapping_add(1);
                    }
                }
            }
        }
    }

    /// Advance the PTP clock to `now` (binary 2^31 subsecond rollover)
    /// and fire the target interrupt. TSE gates everything, like silicon.
    /// The target latches TSTS (MACSR + DMASR mirror) whether or not the
    /// interrupt is enabled; the IRQ itself needs TSITE and TSTIM.
    /// NOTE: the GPIO PB5 mirror calls pps_pin_level() directly on a
    /// held borrow (a slot scan inside a peripheral borrow would panic
    /// "already borrowed"), so the advance must ALSO run there — it does
    /// (see the IDR arm in gpio.rs). Any new TSE-gated dashboard reader
    /// must advance first or it will go stale the same way.
    pub fn ptp_advance(&mut self, sys: &System, now: u64) {
        self.ptp_now_advance(now);
        if self.ptp_target_armed
            && (self.ptp_sec > self.ptp_tsec
                || (self.ptp_sec == self.ptp_tsec && self.ptp_sub >= self.ptp_tsub))
        {
            self.ptp_target_armed = false;
            system::eth_set_tsts();
            system::eth_mirror_or(1 << 29);
            // Target-time interrupt (TSITE + TSTIM). TSTIM (MACIMR[9])
            // lives on the MAC block, invisible here — route through the
            // MAC instance (a direct field read would use the WRONG
            // block's macimr, which is always 0).
            if self.ptptscr & (1 << 4) != 0 && with_mac(sys, |m| (m.macimr >> 9) & 1) != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(ETH_IRQ);
            }
        }
    }

    fn update_interrupt(&mut self, sys: &System) {
        let pending = self.dmasr & self.dmaier;
        let has_abnormal = pending & (DMA_TPSS | DMA_TBUS | DMA_TJTS | DMA_ROS | DMA_TUS | DMA_RBUS | DMA_RPSS | DMA_FBES) != 0;
        let has_normal = pending & (DMA_TS | DMA_RS) != 0;
        let ais = has_abnormal;
        let nis = has_normal || has_abnormal;
        let mut set = 0u32;
        if ais { set |= DMA_AIS; }
        if nis { set |= DMA_NIS; }
        self.dmasr = (self.dmasr & !(DMA_AIS | DMA_NIS)) | set;
        if (self.dmasr & self.dmaier) != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(ETH_IRQ);
        }
    }
}

impl Peripheral for EthernetMac {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match self.block {
            BlockType::Mac => match offset {
                0x00 => self.maccr, 0x04 => self.macffr,
                0x08 => self.machthr, 0x0C => self.machtlr,
                0x10 => self.macmiiar, 0x14 => self.macmiidr,
                0x18 => self.macfcr, 0x1C => self.macvlantr,
                // RWUFFR reads return the most recently written word
                // (writes are sequential, silicon-style).
                0x28 => self.wff[(self.wff_ptr + 7) % 8],
                // PMT status (MPR/RWKPR) is READ-TO-CLEAR (DWC_gmac, per
                // the ESP32 EMAC header for this core family) — not W1C.
                // Control bits store; status reads clear; status writes
                // are ignored. WFFRPR(31) resets the filter pointer.
                0x2C => {
                    let v = self.macpmtcsr;
                    self.macpmtcsr &= !0x60;
                    if self.macpmtcsr & 0x60 == 0 {
                        system::eth_mirror_clear(1 << 28);
                    }
                    v
                }
                0x34 => 0,
                // MACSR is live composition, not storage: PMTS follows
                // the PMT status bits (read-to-clear cascade), MMCS/
                // MMCRS/MMCTS follow the MMC interrupt registers, TSTS
                // is the target-reached latch. Stale stored bits outside
                // the live mask are kept for readback compat.
                0x38 => {
                    let mut v = self.macsr & !0x278;
                    if self.macpmtcsr & 0x60 != 0 {
                        v |= 1 << 3;
                    }
                    if self.mmcrir != 0 || self.mmctir != 0 {
                        v |= 1 << 4;
                    }
                    if self.mmcrir != 0 {
                        v |= 1 << 5;
                    }
                    if self.mmctir != 0 {
                        v |= 1 << 6;
                    }
                    if system::eth_tsts() {
                        v |= 1 << 9;
                    }
                    v
                }
                0x3C => self.macimr,
                0x40 => self.maca0hr | (1 << 31), 0x44 => self.maca0lr,
                0x48 => self.maca1hr, 0x4C => self.maca1lr,
                0x50 => self.maca2hr, 0x54 => self.maca2lr,
                0x58 => self.maca3hr, 0x5C => self.maca3lr,
                _ => 0,
            },
            BlockType::Mmc => match offset {
                0x00 => self.mmccr, 0x04 => self.mmcrir_rd(),
                0x08 => self.mmctir_rd(),
                0x0C => self.mmcrimr,
                0x10 => self.mmctimr,
                0x4C => self.mmc_counter_rd(0), 0x50 => self.mmc_counter_rd(1),
                0x68 => self.mmc_counter_rd(2),
                0x94 => self.mmc_counter_rd(3), 0x98 => self.mmc_counter_rd(4),
                0xC4 => self.mmc_counter_rd(5),
                _ => 0,
            },
            BlockType::Ptp => match offset {
                0x00 => self.ptptscr, 0x04 => self.ptpssir,
                // Live time: advance on read so back-to-back reads
                // observe the running clock even between ticks.
                0x08 => { let n = system::instruction_count(); self.ptp_now_advance(n); self.ptp_sec }
                0x0C => { let n = system::instruction_count(); self.ptp_now_advance(n); self.ptp_sub }
                0x10 => self.ptptshur, 0x14 => self.ptptslur,
                0x18 => self.ptptsar,
                0x1C => self.ptptthr, 0x20 => self.ptpttlr,
                0x28 => self.ptptssr, 0x2C => self.ptpppscr,
                _ => 0,
            },
            BlockType::Dma => match offset {
                0x00 => self.dmabmr, 0x04 => self.dmatpdr,
                0x08 => self.dmarpdr, 0x0C => self.dmardlar,
                0x10 => self.dmatdlar,
                // RPS/TPS process state composes from ST/SR (running vs
                // stopped — the instant model never suspends mid-list);
                // MMCS/PMTS/TSTS mirror the MAC block (kept in a process
                // atomic since the read can't borrow across slots); the
                // pause-hold stall is ORed live from the TX-pause atomic
                // (bit 9 RWTS slot — silicon's own watchdog bit, reused
                // as the observable stall flag; never latched in dmasr).
                0x14 => {
                    let mut v = self.dmasr;
                    v |= system::eth_dmasr_mirror();
                    if system::instruction_count() < system::eth_tx_pause_until() {
                        v |= DMA_RWTS;
                    }
                    if self.rx_enabled {
                        v |= 0b011 << 17;
                    }
                    if self.tx_enabled {
                        v |= 0b011 << 20;
                    }
                    v
                }
                0x18 => self.dmaomr, 0x1C => self.dmaier,
                0x20 => self.dmamfbocr, 0x24 => self.dmarswtr,
                0x48 => self.dmachtdr, 0x4C => self.dmachrdr,
                0x50 => self.dmachtbar, 0x54 => self.dmachrbar,
                _ => 0,
            },
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match self.block {
            BlockType::Mac => match offset {
                // Mask keeps every SVD field (RE/TE/DC/BL/APCS/RD/IPCO/
                // DM/LM/ROD/FES/CSD/IFG/JD/WD/CSTF) plus SARC[29:28]
                // (source-address insert/replace on TX, honored by the
                // driver on capture). IFG/APCS/CSTF have no observable
                // effect at frame level (no FCS on our frames; pacing
                // covers the rate) and are stored.
                0x00 => {
                    self.maccr = value & 0x32CF7EFC;
                }
                0x04 => self.macffr = value & 0x800007FF,
                // NOTE (CMSIS stm32f407xx.h ETH_MACFFR_*_Pos): SAF=9,
                // SAIF=8, HPF=10, PCF=7:6 (NOT 8/7/9/6 as older drafts of
                // this file had it — the SVD field names are right, the
                // old bit numbers were each off by one). Mask 0x800007FF
                // keeps PM/HU/HM/DAIF/PAM/BFD/PCF/SAIF/SAF/HPF/RA.
                0x08 => self.machthr = value,
                0x0C => self.machtlr = value,
                0x10 => {
                    // Latch the MDIO op; MB stays set until phy_tick
                    // completes it (firmware polls MB, like silicon).
                    if value & 1 != 0 && !self.mii_pending {
                        self.mii_pending = true;
                        self.mii_mw = value & 2 != 0;
                        self.mii_reg = ((value >> 6) & 0x1F) as u8;
                        self.mii_phy = ((value >> 11) & 0x1F) as u8;
                        self.mii_wdata = (self.macmiidr & 0xFFFF) as u16;
                    }
                    self.macmiiar = value & 0xFFFF;
                }
                0x14 => self.macmiidr = value & 0xFFFF,
                // Full field mask (FCB/TFCE/RFCE/UPFD/PLT/ZQPD/PT).
                // FCB/BPA with TFCE initiates one pause frame (PT quanta,
                // or zero-quanta when ZQPD is set — otherwise a no-op);
                // the bit self-clears and the driver emits the frame.
                0x18 => {
                    self.macfcr = value & 0xFFFF00BF;
                    if value & 1 != 0 {
                        let fcr = value & 0xFFFF00BF;
                        if fcr & (1 << 1) != 0 && (fcr >> 16 != 0 || fcr & (1 << 7) != 0) {
                            self.pending_pause_tx = true;
                        }
                        self.macfcr &= !1;
                    }
                }
                // VLANTI is 16 bits (15:0); bit 16 selects 12/16-bit
                // compare, bit 17 inverts the match. The old mask kept
                // only the low 8 VID bits.
                0x1C => self.macvlantr = value & 0x3FFFF,
                // Wakeup-frame-filter data register (sequential words,
                // pointer reset by PMTCTL WFFRPR).
                0x28 => {
                    self.wff[self.wff_ptr] = value;
                    self.wff_ptr = (self.wff_ptr + 1) % 8;
                }
                // PMT (CMSIS stm32f407xx.h ETH_MACPMTCSR_*: PD=0, MPE=1,
                // WFE=2, MPR=5, WFR=6, GU=9, WFFRPR=31). Control bits
                // stored (status MPR/WFR is read-to-clear, so writes never
                // touch them); WFFRPR(31) resets the wakeup-filter write
                // pointer and reads back 0. NOTE: bits 7+10 are NOT strobes
                // (the old mask 0x687 stored them as if W1C) — the only
                // W1C-ish behavior in this block is the READ-side clear of
                // MPR/WFR. Unknown control writes are stored, not dropped.
                0x2C => {
                    if value & (1 << 31) != 0 {
                        self.wff_ptr = 0;
                    }
                    self.macpmtcsr = (self.macpmtcsr & 0x60) | (value & 0x207);
                }
                0x38 => {
                    self.macsr &= !(value & 0x4F8);
                    // The TSTS latch is cleared by an explicit write of
                    // its bit (re-arming the target clears it too).
                    if value & (1 << 9) != 0 {
                        system::eth_clear_tsts();
                        system::eth_mirror_clear(1 << 29);
                    }
                }
                0x3C => self.macimr = value & 0x208,
                0x40 => self.maca0hr = value & 0xFFFF,
                0x44 => self.maca0lr = value,
                0x48 => self.maca1hr = value,
                0x4C => self.maca1lr = value,
                0x50 => self.maca2hr = value,
                0x54 => self.maca2lr = value,
                0x58 => self.maca3hr = value,
                0x5C => self.maca3lr = value,
                _ => {}
            },
            BlockType::Mmc => match offset {
                0x00 => {
                    // CR resets the counters; MCP presets them (to
                    // half-full with MCFHP, all-ones otherwise) on the
                    // write edge. ROR/MCF/CSR gate counting (see bumps).
                    if value & 1 != 0 {
                        self.mmctgfsccr = 0; self.mmctgfmsccr = 0; self.mmctgfcr = 0;
                        self.mmcrfcecr = 0; self.mmcrfaecr = 0; self.mmcrgufcr = 0;
                    }
                    if value & (1 << 4) != 0 {
                        let p = if value & (1 << 5) != 0 { 0x80000000 } else { 0xFFFFFFFF };
                        self.mmctgfsccr = p; self.mmctgfmsccr = p; self.mmctgfcr = p;
                        self.mmcrfcecr = p; self.mmcrfaecr = p; self.mmcrgufcr = p;
                        self.mmc_half_check();
                    }
                    self.mmccr = value & 0x3F;
                }
                // Interrupt status is cleared by reads (return-then-clear)
                // and by write-1-clear stores.
                0x04 => self.mmcrir &= !value,
                0x08 => self.mmctir &= !value,
                0x0C => self.mmcrimr = value,
                0x10 => self.mmctimr = value,
                _ => {}
            },
            BlockType::Ptp => match offset {
                0x00 => {
                    // Command bits act on write and self-clear (edge
                    // semantics): TSSTI inits time from SHUR/SLUR, TSSTU
                    // adds SHUR/SLUR, TTSARU arms the target from
                    // PTPTTHR/PTPTTLR, TSFCU latches SAR/SSIR into the
                    // working addend (rate changes only apply here).
                    let now = system::instruction_count();
                    if value & (1 << 2) != 0 {
                        self.ptp_sec = self.ptptshur;
                        self.ptp_sub = self.ptptslur;
                        self.ptp_acc = 0;
                        self.ptp_last = now;
                    }
                    if value & (1 << 3) != 0 {
                        let (s, c) = self.ptp_sub.overflowing_add(self.ptptslur);
                        self.ptp_sub = s;
                        self.ptp_sec = self.ptp_sec.wrapping_add(self.ptptshur + c as u32);
                        self.ptp_last = now;
                    }
                    if value & (1 << 5) != 0 {
                        self.ptp_tsec = self.ptptthr;
                        self.ptp_tsub = self.ptpttlr;
                        self.ptp_target_armed = true;
                        system::eth_clear_tsts();
                        system::eth_mirror_clear(1 << 29);
                    }
                    if value & (1 << 1) != 0 {
                        // TSFCU: latch the programmed addend/SSINC.
                        self.ptp_addend = self.ptptsar;
                        self.ptp_ssinc = self.ptpssir & 0xFF;
                    }
                    self.ptptscr = value & 0x7FDFF & !(0x2E);
                }
                0x04 => self.ptpssir = value & 0xFF,
                // PTPTSHR/SLR are read-only current time on silicon;
                // writes are ignored.
                0x10 => self.ptptshur = value,
                0x14 => self.ptptslur = value,
                0x18 => self.ptptsar = value,
                0x1C => {
                    self.ptptthr = value;
                    self.ptp_tsec = value;
                    self.ptp_target_armed = true;
                    system::eth_clear_tsts();
                    system::eth_mirror_clear(1 << 29);
                }
                0x20 => {
                    self.ptpttlr = value;
                    self.ptp_tsub = value;
                    self.ptp_target_armed = true;
                    system::eth_clear_tsts();
                    system::eth_mirror_clear(1 << 29);
                }
                0x2C => {
                    // Frequency change preserves divider phase (rescales
                    // the residue) instead of replaying stale backlog as
                    // a burst of phantom edges — the residue belongs to
                    // the old period.
                    let old_n = (self.ptpppscr & 0xF) as u32;
                    let new_n = (value & 0xF) as u32;
                    if old_n != new_n {
                        let old_p = if old_n < 31 { 1u64 << (31 - old_n) } else { 0 };
                        let new_p = if new_n < 31 { 1u64 << (31 - new_n) } else { 0 };
                        self.pps_acc = if old_p > 0 && new_p > 0 {
                            self.pps_acc * new_p / old_p
                        } else {
                            0
                        };
                    }
                    self.ptpppscr = value & 0x0F;
                }
                _ => {}
            },
            BlockType::Dma => match offset {
                0x00 => {
                    if value & 1 != 0 {
                        let block = std::mem::replace(&mut self.block, BlockType::Dma);
                        *self = Self::new_default(block);
                        return;
                    }
                    // Mask keeps every SVD field (SR/DA/DSL/EDFE/PBL/PM/
                    // FB/RDP/USP/FPM/AAB/MB). EDFE (bit 7) selects the
                    // enhanced 32-byte descriptor layout (Desc2/3 =
                    // buffer2-address/word instead of link pointers, RDES4
                    // extended status; the snapshot words RDES6/7+TDES6/7
                    // exist ONLY in this layout — see the snapshot arms).
                    self.dmabmr = value & 0x7FE7FFF;
                }
                0x04 => {
                    self.dmatpdr = value;
                    // Signal whenever the OWN bit is set (a live request),
                    // not only when the DMA is already enabled: firmware
                    // programs DMATDLAR *then* DMATPDR, and a poll armed
                    // against a stale (zero) list base is dropped by the
                    // driver anyway. Gating on tx_enabled lost the very
                    // first frame whenever the enable write raced the
                    // first poll.
                    system::eth_signal_tx_poll(self.dmatdlar);
                }
                0x08 => {
                    self.dmarpdr = value;
                    // Same: signal whenever headed (the driver drops
                    // stale polls with an empty queue, and delivery
                    // requires a DMA-owned head — so an early/extra
                    // signal is harmless but a missing one starves RX).
                    system::eth_signal_rx_poll(self.dmardlar);
                    // NOTE: no RBUS clear here. RBUS is sticky status (like
                    // silicon): it clears on delivery success
                    // (eth_rx_stall_clear) or guest W1C to DMASR bit 7. A
                    // re-arm with a still-busy head re-latches on the next
                    // delivery attempt; clearing here let the guest's own
                    // re-arm loop erase the latch before sampling it.
                }
                0x0C => self.dmardlar = value & !3,
                0x10 => self.dmatdlar = value & !3,
                0x14 => {
                    self.dmasr &= !(value & WRITE1CLEAR);
                    // W1C clear must recompute the summaries NOW (silicon
                    // clears NIS the instant its last source clears — the
                    // guest's flag-poll loop samples DMASR directly and a
                    // stale NIS re-fires the ISR between the clear and the
                    // wait, stealing the RX completion: the ISR consumed
                    // the flag but the waiter never saw gen advance, so
                    // the frame sat delivered-but-uncollected. Observed:
                    // the 1500 B WD loopback delivered (rx_desc=0x3C0000)
                    // while the waiter spun to timeout, len 0).
                    self.deliver_pending_done(sys);
                }
                0x18 => {
                    // RSF/TSF/DFRF/DTCEFD stored (bit 20 FTF is a
                    // write-1-to-flush: no FIFO exists to flush, so it
                    // just self-clears). FEF/DTCEFD gate error-frame
                    // delivery in the driver.
                    let mut v = value & 0x731E0DE;
                    v &= !(1 << 20);
                    self.dmaomr = v;
                    self.rx_enabled = (value >> 1) & 1 != 0;
                    self.tx_enabled = (value >> 13) & 1 != 0;
                    if self.rx_enabled {
                        system::eth_signal_rx_poll(self.dmardlar);
                    }
                    if self.tx_enabled {
                        system::eth_signal_tx_poll(self.dmatdlar);
                    }
                }
                0x1C => {
                    self.dmaier = value & 0x1FFFF;
                    self.deliver_pending_done(sys);
                }
                0x20 => {} // MFBOCR counters are read-only (missed-frame
                // events count in the driver; OFOC saturates, never set
                // by stores),
                0x24 => self.dmarswtr = value & 0x3FF,
                _ => {}
            },
        }
    }

    fn tick(&mut self, sys: &System) {
        let now = system::instruction_count();
        match self.block {
            BlockType::Mac => self.phy_tick(now),
            BlockType::Ptp => self.ptp_advance(sys, now),
            BlockType::Dma => {
                let done = system::eth_take_done();
                if done & 1 != 0 {
                    self.pending_tx_done = true;
                }
                if done & 4 != 0 {
                    // Immediate error completion (dead-wire NC / jabber):
                    // TS now, no wire wait (the status word — written by
                    // the driver before signalling — carries the error).
                    self.dmasr |= DMA_TS;
                }
                if done & 2 != 0 {
                    self.pending_rx_done = true;
                }
                self.deliver_pending_done(sys);
            }
            BlockType::Mmc => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Frame-level helpers shared by the JS driver (accept filtering, checksum
// offload status, Wake-on-LAN, wire pacing, PTP snapshots). The driver owns
// guest descriptor memory, so these pure/model functions answer questions
// about a frame; the driver writes the descriptor bits.
// ---------------------------------------------------------------------------

/// Standard Ethernet CRC32 (reflected, poly 0xEDB88320).
fn eth_crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// CRC-16 (poly 0x1021, init 0xFFFF) for the wakeup frame filter.
fn eth_crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

/// Internet checksum (one's complement) over `data`.
fn ip_cksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut i = 0;
    while i + 1 < data.len() {
        sum += ((data[i] as u32) << 8) | data[i + 1] as u32;
        i += 2;
    }
    if i < data.len() {
        sum += (data[i] as u32) << 8;
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// Split an Ethernet frame into (l3_offset, is_ipv4). Skips one 802.1Q tag.
fn eth_l3(frame: &[u8]) -> Option<(usize, bool)> {
    if frame.len() < 14 {
        return None;
    }
    let mut off = 12;
    let mut et = ((frame[off] as u16) << 8) | frame[off + 1] as u16;
    off += 2;
    if et == 0x8100 {
        if frame.len() < 18 {
            return None;
        }
        off += 2;
        et = ((frame[off] as u16) << 8) | frame[off + 1] as u16;
        off += 2;
    }
    Some((off, et == 0x0800))
}

fn with_mac(sys: &System, f: impl FnOnce(&EthernetMac) -> u32) -> u32 {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(mac) = b.as_any_mut().downcast_mut::<EthernetMac>() {
            if mac.block_id() == 0 {
                return f(mac);
            }
        }
    }
    0
}

fn with_mac_u64(sys: &System, f: impl FnOnce(&EthernetMac) -> u64) -> u64 {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(mac) = b.as_any_mut().downcast_mut::<EthernetMac>() {
            if mac.block_id() == 0 {
                return f(mac);
            }
        }
    }
    0
}

fn with_mac_mut(sys: &System, f: impl FnOnce(&mut EthernetMac)) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(mac) = b.as_any_mut().downcast_mut::<EthernetMac>() {
            if mac.block_id() == 0 {
                f(mac);
                return;
            }
        }
    }
}

fn with_dma_mut(sys: &System, f: impl FnOnce(&mut EthernetMac)) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(mac) = b.as_any_mut().downcast_mut::<EthernetMac>() {
            if mac.block_id() == 3 {
                f(mac);
                return;
            }
        }
    }
}

fn with_dma_mut_ret<T>(sys: &System, f: impl FnOnce(&mut EthernetMac) -> T, dflt: T) -> T {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(mac) = b.as_any_mut().downcast_mut::<EthernetMac>() {
            if mac.block_id() == 3 {
                return f(mac);
            }
        }
    }
    dflt
}

/// MMC-block accessor: the counters live here (firmware MMIO hits this
/// block), while TX/RX completions surface on the DMA block — the note
/// entries route here so counting and reads share one instance.
fn with_mmc_mut(sys: &System, f: impl FnOnce(&mut EthernetMac)) {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(mac) = b.as_any_mut().downcast_mut::<EthernetMac>() {
            if mac.block_id() == 1 {
                f(mac);
                return;
            }
        }
    }
}

fn with_ptp(sys: &System, f: impl FnOnce(&EthernetMac) -> u64) -> u64 {
    for slot in &sys.p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(mac) = b.as_any_mut().downcast_mut::<EthernetMac>() {
            if mac.block_id() == 2 {
                // Advance the PTP clock to the live instruction count
                // BEFORE the read: ptp_advance only runs on PTP-block
                // ticks, but TSE-gated dashboard reads (eth_pps_level,
                // eth_pps_count, ptp_sec/sub) must observe a fresh clock
                // even when the dashboard is the only reader (e.g. a
                // scope loop that never touches registers, or a PB5 IDR
                // read on another block's tick). `now` monotonicity is
                // guarded inside (saturating elapsed), so double-advance
                // is a no-op.
                mac.ptp_advance(sys, crate::system::instruction_count());
                return f(mac);
            }
        }
    }
    0
}

impl EthernetMac {
    /// MAC destination-address filtering (perfect slots + hash table +
    /// broadcast/multicast/promiscuous rules) plus VLAN tag filtering.
    /// Mirrors the silicon accept path; the driver drops rejected frames.
    fn accept(&self, frame: &[u8]) -> bool {
        // PWRDWN: the receiver drops everything until a magic/wakeup
        // frame (WOL inspection runs before filtering, so it still sees).
        if self.macpmtcsr & 1 != 0 {
            return false;
        }
        if frame.len() < 14 {
            return false; // runt
        }
        // VLAN tag gate (applies even in promiscuous mode, like silicon).
        let vlanti = self.macvlantr & 0xFFFF;
        // VLANTI==0 disables the gate (silicon: comparison disabled
        // when the VID field is all zeros — the firmware writes back 0
        // after the VLAN phase and expects open reception again).
        if vlanti != 0 {
            let tagged = frame.len() >= 18 && frame[12] == 0x81 && frame[13] == 0x00;
            // Untagged under an INVERTED gate passes (absent tag never
            // matches; invert turns that into accept). Untagged under a
            // normal gate drops (no match). Either way the frame never
            // reaches the tag parse below.
            if !tagged {
                if self.macvlantr & (1 << 17) != 0 {
                    // inverted: fall through to the DA path (accept so far)
                } else {
                    return false;
                }
            } else {
                let vid12 = (((frame[14] & 0x0F) as u32) << 8) | frame[15] as u32;
                let full16 = ((frame[14] as u32) << 8) | frame[15] as u32;
                let want = if self.macvlantr & (1 << 16) != 0 { vid12 } else { full16 & 0xFFFF };
                let hit = want == vlanti;
                // Bit 17 inverts the match.
                let reject = if self.macvlantr & (1 << 17) != 0 { hit } else { !hit };
                if reject {
                    return false;
                }
            }
        }
        let ff = self.macffr;
        // RA (receive-all) accepts everything past the VLAN gate (like
        // PR, but a separate silicon path — CRC-error frames would also
        // pass, and our frames carry no FCS to be bad).
        // PM (pass-all-multicast) accepts multicast DAs (dst[0]&1) past
        // the VLAN gate — including broadcast FF:..:FF, which carries
        // the multicast bit; BFD then re-gates broadcast below (silicon:
        // the broadcast disable applies after the multicast pass).
        if ff & (1 << 31) != 0 {
            return true; // RA: promiscuous
        }
        let dst = &frame[0..6];
        let src = &frame[6..12];
        let bcast = dst == &[0xFF; 6];
        let mcast = dst[0] & 1 != 0;
        if bcast {
            // Broadcast: BFD drops unconditionally (even under PM/RA —
            // RA returned above, so reaching here means RA clear; PM
            // passes it to this arm, BFD kills it). Otherwise the DA
            // path below (perfect/hash would both miss a non-station
            // broadcast, so accept = !BFD).
            return self.sa_check(src, ff & (1 << 5) == 0);
        }
        if ff & 1 != 0 {
            return true; // PR: promiscuous
        }
        if mcast && ff & (1 << 0) != 0 {
            return self.sa_check(src, true); // PM: all multicast pass
        }
        // Pause/control frames (etype 0x8808) with the receiver NOT in
        // flow-control: PCF selects 00 drop-all-control, 01 forward all
        // except pause, 10 forward all, 11 normal DA filtering. (With
        // RFCE set, pause frames terminate in eth_pause_rx and never
        // reach here; other control frames still take this path.)
        if frame.len() >= 14 {
            let et = ((frame[12] as u16) << 8) | frame[13] as u16;
            if et == 0x8808 {
                let is_pause = frame.len() >= 16
                    && frame[14] == 0 && frame[15] == 1;
                match (ff >> 6) & 3 {
                    0 => return false,
                    1 => {
                        if is_pause {
                            return false;
                        }
                        return true;
                    }
                    2 => return true,
                    _ => {}
                }
            }
        }
        // ROD (receive-own disable): drop our own frames (loopback path).
        if self.maccr & (1 << 13) != 0 && src == &self.mac_addr() {
            return false;
        }
        // Perfect-match slots 0..3 (slot 0 is always enabled when the MAC
        // is programmed; slots 1..3 honor AE + MBC byte masks + SA/DA).
        let slots = [
            (self.maca0hr, self.maca0lr, true, 0u32, false),
            (self.maca1hr, self.maca1lr, self.maca1hr & (1 << 31) != 0,
                (self.maca1hr >> 24) & 0x3F, self.maca1hr & (1 << 30) != 0),
            (self.maca2hr, self.maca2lr, self.maca2hr & (1 << 31) != 0,
                (self.maca2hr >> 24) & 0x3F, self.maca2hr & (1 << 30) != 0),
            (self.maca3hr, self.maca3lr, self.maca3hr & (1 << 31) != 0,
                (self.maca3hr >> 24) & 0x3F, self.maca3hr & (1 << 30) != 0),
        ];
        let mut perfect = false;
        for (hr, lr, enabled, mbc, sa) in slots {
            if !enabled {
                continue;
            }
            let want = [
                (hr >> 8) as u8, hr as u8,
                (lr >> 24) as u8, (lr >> 16) as u8, (lr >> 8) as u8, lr as u8,
            ];
            // MBC bit x set = byte x is don't-care (slots 1..3; slot 0
            // passes mbc=0 so every byte compares).
            let cmp = if sa { src } else { dst };
            if cmp.iter().zip(want.iter()).enumerate()
                .all(|(i, (&a, &b))| (mbc >> i) & 1 != 0 || a == b)
            {
                perfect = true;
                break;
            }
        }
        // Hash table (HU unicast / HM multicast): CRC32 upper 6 bits.
        let hash_hit = || {
            let idx = (eth_crc32(dst) >> 26) as u32;
            let bit = if idx < 32 {
                (self.machtlr >> idx) & 1
            } else {
                (self.machthr >> (idx - 32)) & 1
            };
            bit != 0
        };
        // (Broadcast already returned above; bcast arm removed — the
        // early return covers it with the PM/BFD ordering documented
        // there.)
        // HPF (hash-or-perfect, CMSIS bit 10): with HMC/HUC set and HPF
        // clear the frame passes on the hash result alone (perfect
        // ignored); with HPF set either match passes; with neither
        // enable bit the perfect slots decide alone.
        let hpf = ff & (1 << 10) != 0;
        if mcast {
            let da = if ff & (1 << 4) != 0 {
                true // PAM: pass all multicast
            } else if ff & (1 << 2) == 0 {
                perfect
            } else {
                hash_hit() || (hpf && perfect)
            };
            return self.sa_check(src, da);
        }
        if ff & (1 << 1) == 0 {
            return self.sa_check(src, perfect);
        }
        let hit = hash_hit() || (hpf && perfect);
        // DAIF inverts unicast destination filtering.
        let da = if ff & (1 << 3) != 0 { !hit } else { hit };
        self.sa_check(src, da)
    }

    /// Source-address filter (SAF/SAIF, CMSIS bits 9/8): with SAF set,
    /// frames are dropped unless the SA check passes; SAIF inverts the
    /// check (matching SAs are dropped). Compares against the station
    /// address (MACA0).
    fn sa_check(&self, src: &[u8], da_pass: bool) -> bool {
        if !da_pass {
            return false;
        }
        if self.macffr & (1 << 9) == 0 {
            return true; // SAF clear: no source filtering
        }
        let sa_ok = src == &self.mac_addr();
        let pass = sa_ok ^ (self.macffr & (1 << 8) != 0);
        pass
    }

    /// Arm (or cancel, on zero quanta) a flow-control TX stall. Pure
    /// model math, no sys needed — shared by the driver entry and tests.
    /// Cross-block state (set here on the MAC block, gated in the DMA
    /// block's completion path) lives in a process global.
    fn arm_pause(&mut self, q: u16) {
        let mhz: u64 = if (self.maccr >> 14) & 1 != 0 { 100 } else { 10 };
        let now = system::instruction_count();
        if q == 0 {
            system::eth_set_tx_pause_until(0); // cancel outstanding pause
        } else {
            system::eth_set_tx_pause_until(now + q as u64 * 512 * 168 / mhz);
        }
    }

    /// Pause-frame parse for flow control: (quanta) when this is a
    /// pause frame addressed for us — the multicast pause DA, or our
    /// own DA with UPFD set — ethertype 0x8808, opcode 1.
    fn pause_quanta(&self, frame: &[u8]) -> Option<u16> {
        if frame.len() < 18 {
            return None;
        }
        let pause_da = frame[0..6] == [0x01, 0x80, 0xC2, 0x00, 0x00, 0x01];
        let own_da = frame[0..6] == self.mac_addr();
        if !pause_da && !(own_da && self.macfcr & (1 << 3) != 0) {
            return None;
        }
        if ((frame[12] as u16) << 8) | frame[13] as u16 != 0x8808 {
            return None;
        }
        if frame[14] != 0 || frame[15] != 1 {
            return None;
        }
        Some(((frame[16] as u16) << 8) | frame[17] as u16)
    }

    /// Wakeup frame filter match: any programmed filter whose CRC-16 over
    /// the mask-selected bytes equals its stored CRC, with DA-type gating
    /// (multicast/broadcast eligible; unicast needs GLOBU, never when the
    /// filter's command bit 3 marks multicast-only).
    fn wol_filter_match(&self, frame: &[u8]) -> bool {
        if frame.len() < 14 {
            return false;
        }
        let dst_mcast = frame[0] & 1 != 0; // covers broadcast (FF:..:FF)
        let dst_unicast_us = !dst_mcast && frame[0..6] == self.mac_addr();
        for i in 0..4 {
            let mask = self.wff[i] & 0x7FFF_FFFF; // MSB must be zero
            if mask == 0 {
                continue; // filter unused
            }
            let cmd = (self.wff[4] >> (8 * i)) & 0xFF;
            let off = ((self.wff[5] >> (8 * i)) & 0xFF) as usize;
            let want = ((self.wff[6 + i / 2] >> (16 * (i % 2))) & 0xFFFF) as u16;
            // DA-type gate.
            let type_ok = if dst_mcast {
                true
            } else if cmd & 0x08 != 0 {
                false // multicast-only filter vs unicast frame
            } else {
                (self.macpmtcsr & 0x200) != 0 && dst_unicast_us // GLOBU
            };
            if !type_ok {
                continue;
            }
            let mut sel = [0u8; 31];
            let mut n = 0;
            for j in 0..31 {
                if mask >> j & 1 != 0 && off + j < frame.len() {
                    sel[n] = frame[off + j];
                    n += 1;
                }
            }
            if n > 0 && eth_crc16(&sel[..n]) == want {
                return true;
            }
        }
        false
    }

    /// MMC counter increment with CSR (stop-rollover saturate) semantics.
    /// MCF (freeze) is checked by the callers via mmc_running().
    fn mmc_bump(&mut self, idx: usize) {
        let c = match idx {
            0 => &mut self.mmctgfsccr, 1 => &mut self.mmctgfmsccr,
            2 => &mut self.mmctgfcr, 3 => &mut self.mmcrfcecr,
            4 => &mut self.mmcrfaecr, _ => &mut self.mmcrgufcr,
        };
        if self.mmccr & (1 << 1) != 0 {
            *c = (*c).saturating_add(1); // CSR: stop at all-ones
        } else {
            *c = (*c).wrapping_add(1);
        }
        self.mmc_half_check();
    }

    fn mmc_running(&self) -> bool {
        self.mmccr & (1 << 3) == 0 // MCF freezes the counters
    }

    /// Half-full interrupt status: any modeled counter at/above
    /// 0x80000000 raises its IR bit (cleared by reads/W1C). Normal
    /// traffic never reaches it; MCP+MCFHP presets do.
    fn mmc_half_check(&mut self) {
        if self.mmcrgufcr >= 0x80000000 {
            self.mmcrir |= 1 << 17; // RGUFS
        }
        if self.mmctgfsccr >= 0x80000000 {
            self.mmctir |= 1 << 14; // TGFSCS
        }
        if self.mmctgfmsccr >= 0x80000000 {
            self.mmctir |= 1 << 15; // TGFMSCS
        }
        if self.mmctgfcr >= 0x80000000 {
            self.mmctir |= 1 << 21; // TGFS
        }
        if self.mmcrir != 0 || self.mmctir != 0 {
            system::eth_mirror_or(1 << 27);
        }
    }

    /// Good-TX completion: TGFC always; armed-collision completions
    /// (reported CC=15) also count more-than-single. Single-collision
    /// TGFSCC has no source in the single-node model (retries always
    /// succeed instantly) and stays 0.
    fn mmc_note_tx(&mut self, collided: bool) {
        if !self.mmc_running() {
            return;
        }
        self.mmc_bump(2);
        if collided {
            self.mmc_bump(1);
        }
    }

    /// Accepted RX frame: good-unicast counter only (the F4 exposes no
    /// good-multicast/broadcast RX counter; error counters have no
    /// source — our frames carry no FCS to be bad).
    fn mmc_note_rx(&mut self, frame: &[u8]) {
        if !self.mmc_running() || frame.len() < 6 {
            return;
        }
        if frame[0] & 1 == 0 {
            self.mmc_bump(5);
        }
    }

    /// Counter read with ROR (reset-on-read): returns the value, then
    /// zeroes it when ROR is set.
    fn mmc_counter_rd(&mut self, idx: usize) -> u32 {
        let v = match idx {
            0 => self.mmctgfsccr, 1 => self.mmctgfmsccr,
            2 => self.mmctgfcr, 3 => self.mmcrfcecr,
            4 => self.mmcrfaecr, _ => self.mmcrgufcr,
        };
        if self.mmccr & (1 << 2) != 0 {
            match idx {
                0 => self.mmctgfsccr = 0, 1 => self.mmctgfmsccr = 0,
                2 => self.mmctgfcr = 0, 3 => self.mmcrfcecr = 0,
                4 => self.mmcrfaecr = 0, _ => self.mmcrgufcr = 0,
            }
        }
        v
    }

    /// Interrupt-status reads clear (return-then-clear); the DMASR
    /// mirror follows (MACSR composes the same bits live).
    fn mmcrir_rd(&mut self) -> u32 {
        let v = self.mmcrir;
        self.mmcrir = 0;
        if self.mmctir == 0 {
            system::eth_mirror_clear(1 << 27);
        }
        v
    }

    fn mmctir_rd(&mut self) -> u32 {
        let v = self.mmctir;
        self.mmctir = 0;
        if self.mmcrir == 0 {
            system::eth_mirror_clear(1 << 27);
        }
        v
    }
}

/// Driver entry: does the MAC accept this received frame?
pub fn eth_mac_accept(sys: &System, frame: &[u8]) -> bool {
    with_mac(sys, |m| m.accept(frame) as u32) != 0
}

/// Driver entry: RX checksum status for descriptor bits.
/// Bit 0 = has IPv4, bit 1 = IP header OK, bit 2 = has TCP/UDP/ICMP,
/// bit 3 = L4 checksum OK. Maps to RDES0 IPHCE(7)/PCE(0).
pub fn eth_rx_csum_status(frame: &[u8]) -> u32 {
    let Some((l3, is_ip)) = eth_l3(frame) else { return 0 };
    if !is_ip || frame.len() < l3 + 20 {
        return 0;
    }
    let ihl = ((frame[l3] & 0x0F) as usize) * 4;
    if ihl < 20 || frame.len() < l3 + ihl {
        return 0;
    }
    let mut st = 1u32;
    if ip_cksum(&frame[l3..l3 + ihl]) == 0 {
        st |= 2;
    }
    let proto = frame[l3 + 9];
    let l4 = l3 + ihl;
    let ok = match proto {
        6 => {
            // TCP over pseudo-header.
            if frame.len() < l4 + 20 {
                return st;
            }
            let tcp_len = frame.len() - l4;
            let mut pseudo = Vec::with_capacity(12 + tcp_len);
            pseudo.extend_from_slice(&frame[l3 + 12..l3 + 20]);
            pseudo.push(0);
            pseudo.push(6);
            pseudo.push((tcp_len >> 8) as u8);
            pseudo.push((tcp_len & 0xFF) as u8);
            pseudo.extend_from_slice(&frame[l4..]);
            st |= 4;
            ip_cksum(&pseudo) == 0
        }
        17 => {
            if frame.len() < l4 + 8 {
                return st;
            }
            let udp_len = (((frame[l4 + 4] as usize) << 8) | frame[l4 + 5] as usize).max(8);
            if frame[l4 + 6] == 0 && frame[l4 + 7] == 0 {
                // Checksum field zero = sender omitted it (RFC 768: the
                // transmitter puts zero, meaning "no checksum computed" —
                // every stack does this for loopback/local UDP, including
                // this firmware's own TX path). The receiver MUST skip
                // validation (NOT flag PCE): with the field zeroed the
                // pseudo-header sum can never be 0, so validating would
                // mark every legitimate no-checksum frame bad. (Observed:
                // the DEFER probe's own loopback frames carry a zeroed UDP
                // field — the model flagged PCE and the driver dropped
                // them, failing DEFER even though delivery was correct.)
                st |= 4; // has-L4 for the status bits, but OK by omission
                return st | 8;
            }
            // Length check: the UDP length field must fit the frame
            // (else the checksum is over bytes we don't have — a
            // truncated/oversized claim, which silicon flags as an
            // error, NOT as "good"). The old code clamped `take` to
            // frame.len() and checksummed the truncation, which passes
            // vacuously whenever the claimed length exceeds the frame.
            if l4 + udp_len > frame.len() {
                st |= 4;
                return st; // PCE: length mismatch, no OK bit
            }
            let take = l4 + udp_len;
            let mut pseudo = Vec::with_capacity(12 + take - l4);
            pseudo.extend_from_slice(&frame[l3 + 12..l3 + 20]);
            pseudo.push(0);
            pseudo.push(17);
            pseudo.push((udp_len >> 8) as u8);
            pseudo.push((udp_len & 0xFF) as u8);
            pseudo.extend_from_slice(&frame[l4..take]);
            st |= 4;
            ip_cksum(&pseudo) == 0
        }
        1 => {
            if frame.len() < l4 + 4 {
                return st;
            }
            st |= 4;
            ip_cksum(&frame[l4..]) == 0
        }
        _ => return st,
    };
    if ok {
        st |= 8;
    }
    st
}

/// Driver entry: Wake-on-LAN inspection. Returns bit 0 on a magic packet
/// (latches MPR when MPE is set) and bit 1 on a wakeup-filter match
/// (latches RWKPR when WFE is set); either pends the PMT interrupt
/// (IRQ 62) when PMTIM is unmasked.
/// NOTE: no with_* slot scan may run while a slot is already borrowed
/// (Peripheral::read/write/tick hold the borrow — re-scanning panics
/// "already borrowed"). All model state here is therefore threaded
/// through ONE with_mac_mut closure per arm (read + latch atomically).
pub fn eth_check_wol(sys: &System, frame: &[u8]) -> u32 {
    // Magic scan is pure frame math (needs only the station address):
    // hoist the MAC bytes out first so no slot is held during the scan.
    // (with_mac returns u32: pack high/low halves in two calls.)
    let mac_hi = with_mac(sys, |m| {
        let a = m.mac_addr();
        ((a[0] as u32) << 16) | ((a[1] as u32) << 8) | a[2] as u32
    });
    let mac_lo = with_mac(sys, |m| {
        let a = m.mac_addr();
        ((a[3] as u32) << 16) | ((a[4] as u32) << 8) | a[5] as u32
    });
    let mac = [(mac_hi >> 16) as u8, (mac_hi >> 8) as u8, mac_hi as u8,
               (mac_lo >> 16) as u8, (mac_lo >> 8) as u8, mac_lo as u8];
    let mut magic = false;
    if frame.len() >= 102 {
        'scan: for off in 0..=(frame.len() - 102) {
            if frame[off..off + 6] != [0xFF; 6] {
                continue;
            }
                for r in 0..16 {
                    if frame[off + 6 + r * 6..off + 12 + r * 6] != mac {
                        continue 'scan;
                    }
                }
            magic = true;
            break;
        }
    }
    let filtered = with_mac(sys, |m| m.wol_filter_match(frame) as u32) != 0;
    let mut out = 0;
    if magic {
        with_mac_mut(sys, |m| {
            if m.macpmtcsr & 0x2 != 0 {
                m.macpmtcsr |= 0x20; // MPR
                system::eth_mirror_or(1 << 28); // DMASR PMTS mirror
                if m.macimr & 0x8 != 0 {
                    // NVIC borrow: safe here — with_mac_mut DROPPED the
                    // peripheral borrow on return... except this closure
                    // still runs INSIDE it. Use try_borrow_mut and defer:
                    // set a flag the caller drains after the scan.
                    m.pmt_irq62 = true;
                }
            }
        });
        out |= 1;
    }
    if filtered {
        with_mac_mut(sys, |m| {
            if m.macpmtcsr & 0x4 != 0 {
                m.macpmtcsr |= 0x40; // RWKPR
                system::eth_mirror_or(1 << 28); // DMASR PMTS mirror
                if m.macimr & 0x8 != 0 {
                    m.pmt_irq62 = true;
                }
            }
        });
        out |= 2;
    }
    // Drain deferred IRQ62 outside any peripheral borrow.
    let fire = with_mac(sys, |m| m.pmt_irq62 as u32) != 0;
    if fire {
        with_mac_mut(sys, |m| m.pmt_irq62 = false);
        sys.p.nvic.borrow_mut().set_intr_pending(62);
    }
    out
}

/// Driver entry: arm TX wire pacing for a frame of `len` bytes.
/// Wire time = (len + preamble/SFD + IFG) at MACCR FES speed on a
/// 168 MHz virtual clock; TS completion waits for it.
pub fn eth_tx_wire_busy(sys: &System, len: u32) {
    let mhz: u64 = if with_mac(sys, |m| (m.maccr >> 14) & 1) != 0 { 100 } else { 10 };
    let inst = (len as u64 + 20) * 8 * 168 / mhz;
    let until = system::instruction_count() + inst;
    system::eth_set_wire_tx_busy_until(until);
    with_dma_mut(sys, |d| {
        d.tx_busy_until = until;
        // A consumed collision stretches COL across this wire time.
        if d.col_pending {
            d.col_pending = false;
            d.col_until = until;
            system::eth_set_wire_col_until(until);
        }
    });
}

/// Driver entry: arm RX wire pacing for a delivered `len`-byte frame.
/// RS completion waits for it (mirrors the TX path).
pub fn eth_rx_wire_busy(sys: &System, len: u32) {
    let mhz: u64 = if with_mac(sys, |m| (m.maccr >> 14) & 1) != 0 { 100 } else { 10 };
    let inst = (len as u64 + 20) * 8 * 168 / mhz;
    let until = system::instruction_count() + inst;
    system::eth_set_wire_rx_busy_until(until);
    with_dma_mut(sys, |d| d.rx_busy_until = until);
}

/// Arm a single-node collision for the next TX completion (half-duplex
/// error-reporting path). Consumed once by eth_take_collision.
pub fn eth_arm_collision(sys: &System) {
    with_dma_mut(sys, |d| d.tx_collide_armed = true);
}

/// Take a pending armed collision (one-shot). The driver ORs EC + CC=15
/// into the TX writeback when the MAC is in half-duplex (DM==0); in
/// full-duplex the arm is silently dropped (silicon never collides).
pub fn eth_take_collision(sys: &System) -> bool {
    let mut out = false;
    // COL stretches only for applied (half-duplex) collisions — a
    // full-duplex dropped arm leaves no footprint, like silicon.
    let half = with_mac(sys, |m| (m.maccr >> 11) & 1) == 0;
    with_dma_mut(sys, |d| {
        out = d.tx_collide_armed;
        d.tx_collide_armed = false;
        if (out && half) {
            d.col_pending = true;
        }
    });
    out
}

/// Set the wire link state (harness-driven — firmware observes the wire,
/// it cannot change it). Down drops BMSR/PHYSTS link bits and kills TX
/// completion (no carrier: NC status, firmware times out).
pub fn eth_set_link(sys: &System, up: bool) {
    with_mac_mut(sys, |m| m.phy_link = up);
}

/// Wire link currently up.
pub fn eth_link_up(sys: &System) -> bool {
    with_mac(sys, |m| m.phy_link as u32) != 0
}

/// CSMA/CD deferral check for a TX completing now: half-duplex (DM==0)
/// while a receive is still on the wire (inside rx_busy_until). The
/// driver reports DB in the writeback; transmission still completes
/// after deferral (TS normal).
pub fn eth_tx_deferred(sys: &System) -> bool {
    if with_mac(sys, |m| (m.maccr >> 11) & 1) != 0 {
        return false; // full-duplex never defers
    }
    let mut busy = 0u64;
    with_dma_mut(sys, |d| busy = d.rx_busy_until);
    system::instruction_count() < busy
}

/// Driver entry: current MACCR (FES/DM/LM/ROD checks).
pub fn eth_get_maccr(sys: &System) -> u32 {
    with_mac(sys, |m| m.maccr)
}

/// Driver entry: enhanced-descriptor format enabled (DMABMR EDFE, SVD
/// bit 7)? Selects the 32-byte descriptor layout: Desc2/3 are
/// buffer-2 words, RDES4 carries extended status, RDES6/7 + TDES6/7
/// carry PTP snapshots. With EDFE clear the same frame/word offsets
/// are link pointers and RDES6/7+TDES6/7 do not exist (the driver
/// must not write them — see the stride gate in emulator.js).
pub fn eth_enhanced_desc(sys: &System) -> bool {
    with_dma_mut_ret(sys, |d| (d.dmabmr >> 7) & 1 != 0, false)
}

/// Driver entry: descriptor-chain walk for one TX/RX service step.
/// Reads TDES1/RDES1-word control bits of the descriptor at `desc` in
/// guest memory (via `rd32`) and returns the next descriptor address:
/// - TCH/RCH set (bit 20 TX / bit 14 RX): next = Desc3 (chained link).
/// - TER/RER set (bit 21 TX / bit 15 RX): next = list base (ring wrap).
/// - Neither: next = desc + stride (linear advance).
/// Pure function of guest words + base + stride — no model state, so
/// the driver implements the walk itself; this helper only documents
/// the addresses. Kept as the single source of truth for the bit
/// positions (CMSIS ETH_DMATXDESC_TER/TCH, ETH_DMARXDESC_RER/RCH).
pub fn eth_desc_next(is_tx: bool, ctrl: u32, desc: u32, next_ptr: u32, base: u32, stride: u32) -> u32 {
    if is_tx {
        if ctrl & (1 << 20) != 0 {
            return next_ptr; // TCH: chained via TDES3
        }
        if ctrl & (1 << 21) != 0 {
            return base; // TER: ring wrap
        }
    } else {
        if ctrl & (1 << 14) != 0 {
            return next_ptr; // RCH: chained via RDES3
        }
        if ctrl & (1 << 15) != 0 {
            return base; // RER: ring wrap
        }
    }
    desc.wrapping_add(stride) // linear advance
}

/// Driver entry: RDES4 extended status word for a delivered frame.
/// HAL bit layout (ETH_DMAPTPRXDESC_*): IPV4PR/IPV6PR (bit 6/7),
/// IPCB/IPPE/IPHE (5/4/3), IPPT (2:0 = UDP/TCP/ICMP), PTP version
/// (bit 13), PTP frame type (bit 12), PTP message type (11:8, from the
/// 0x88F7 payload nibble / UDP 319-320 event kind). Valid only in the
/// enhanced layout (EDFE) — the driver writes RDES4 only then.
pub fn eth_rx_ext_status(frame: &[u8]) -> u32 {
    let mut st = 0u32;
    let Some((l3, is_ip)) = eth_l3(frame) else { return 0 };
    if !is_ip || frame.len() < l3 + 20 {
        return 0;
    }
    let ihl = ((frame[l3] & 0x0F) as usize) * 4;
    if ihl < 20 || frame.len() < l3 + ihl {
        return 0;
    }
    st |= 0x40; // IPV4PR
    let csum = eth_rx_csum_status(frame);
    if (csum & 1) != 0 && (csum & 2) == 0 {
        st |= 0x08; // IPHE
    }
    let proto = frame[l3 + 9];
    let l4 = l3 + ihl;
    match proto {
        17 => {
            st |= 0x01; // IPPT_UDP
            if (csum & 4) != 0 && (csum & 8) == 0 {
                st |= 0x10; // IPPE
            }
        }
        6 => {
            st |= 0x02; // IPPT_TCP
            if (csum & 4) != 0 && (csum & 8) == 0 {
                st |= 0x10; // IPPE
            }
        }
        1 => {
            st |= 0x03; // IPPT_ICMP
            if (csum & 4) != 0 && (csum & 8) == 0 {
                st |= 0x10; // IPPE
            }
        }
        _ => {}
    }
    // PTP event-message annotation (same gate as the snapshot path:
    // 0x88F7 any-payload, or IPv4/IPv6 UDP dport 319/320).
    let is_event = if frame.len() >= 14 {
        let et0 = ((frame[12] as u16) << 8) | frame[13] as u16;
        if et0 == 0x88F7 {
            true
        } else if (et0 == 0x0800 || et0 == 0x86DD) && frame.len() >= l4 + 4 && proto == 17 {
            let dport = ((frame[l4 + 2] as u16) << 8) | frame[l4 + 3] as u16;
            dport == 319 || dport == 320
        } else {
            false
        }
    } else {
        false
    };
    if is_event {
        st |= 0x1000; // PTPFT: PTP over Ethernet
        // PTP message type from the first payload nibble (Sync=0 ...).
        if frame.len() >= 15 {
            let mtype = (frame[14] & 0x0F) as u32;
            st |= (mtype << 8) & 0x0F00; // PTPMT
        }
    }
    st
}

/// Driver entry: single-node CSMA/CD backoff probe (half-duplex
/// error-reporting path). Returns the IEEE 802.3 truncated-binary-
/// exponential slot count for attempt `n` (1..16) with a deterministic
/// harness seed: `slot = (seed >> (16 - k)) & ((1 << k) - 1)` where
/// `k = min(n, 10)`. On silicon the slot comes from the PHY's TRNG and
/// the MAC waits `slot * 512` bit-times; here the MODEL waits nothing
/// (single node, no contender — the wire is always free after the
/// paced frame time) and the COUNT is the observable: the driver ORs
/// the reported CC into the TX writeback. Deterministic so firmware
/// self-tests can assert exact CC values.
pub fn eth_backoff_slots(attempt: u32, seed: u32) -> u32 {
    if attempt == 0 || attempt > 16 {
        return 0;
    }
    let k = attempt.min(10);
    let mask = if k >= 32 { u32::MAX } else { (1u32 << k) - 1 };
    (seed >> (16 - k.min(16))) & mask
}

/// Driver entry: station address (MACA0) packed as u64 (48 bits used).
pub fn eth_station_addr(sys: &System) -> u64 {
    with_mac_u64(sys, |m| {
        let a = m.mac_addr();
        ((a[0] as u64) << 40) | ((a[1] as u64) << 32) | ((a[2] as u64) << 24)
            | ((a[3] as u64) << 16) | ((a[4] as u64) << 8) | a[5] as u64
    })
}

/// Driver entry: SARC mode (MACCR[29:28]): 0/1 off, 2 insert-if-present,
/// 3 replace. Our frames always carry a full SA field, so insert and
/// replace collapse to the same byte swap on the captured frame.
pub fn eth_tx_sarc(sys: &System) -> u32 {
    with_mac(sys, |m| (m.maccr >> 28) & 3)
}

/// Driver entry: IPCO (MACCR[10]) gates the RX checksum status — with it
/// clear the engine is off and IPHCE/PCE read 0, like silicon.
pub fn eth_ipco_on(sys: &System) -> bool {
    with_mac(sys, |m| (m.maccr >> 10) & 1) != 0
}

/// Driver entry: forward checksum-bad frames (FEF) or drop-disable
/// (DTCEFD). Otherwise frames that would raise IPHCE/PCE are dropped
/// before delivery, like silicon (defaults drop).
pub fn eth_fwd_csum_bad(sys: &System) -> bool {
    with_dma_mut_ret(sys, |d| (d.dmaomr >> 7) & 1 != 0 || (d.dmaomr >> 26) & 1 != 0, false)
}

/// Driver entry: TX jabber limit from MACCR WD — 2048 with the watchdog
/// on, 16383 with it disabled. Longer frames complete with JT status
/// and never reach the wire.
pub fn eth_tx_jabber_limit(sys: &System) -> u32 {
    if with_mac(sys, |m| (m.maccr >> 23) & 1) != 0 {
        16383
    } else {
        2048
    }
}

/// Driver entry: RX flow-control step. Returns true when the frame is a
/// pause frame for us (RFCE set, full-duplex): the pause is armed
/// (quanta*512 bit-times stall TX, PWTS raised; zero quanta cancels)
/// and the frame terminates here — never delivered, never counted.
/// Anything else returns false and takes the normal accept path.
pub fn eth_pause_rx(sys: &System, frame: &[u8]) -> bool {
    let mut out = false;
    with_mac_mut(sys, |m| {
        if m.macfcr & (1 << 2) == 0 {
            return; // RFCE clear: pause ignored (PCF path in accept)
        }
        if ((m.maccr >> 11) & 1) == 0 {
            return; // pause is a full-duplex feature: ignore in half-duplex
        }
        let Some(q) = m.pause_quanta(frame) else { return };
        m.arm_pause(q);
        out = true;
    });
    out
}

/// Driver entry: take a pending pause-frame emission (MACFCR FCB/BPA
/// with TFCE). Returns (1<<31)|quanta, or 0 when none is pending. The
/// driver builds the 64 B pause frame (multicast pause DA, station SA,
/// 0x8808/0001, quanta) onto the wire/loopback itself.
pub fn eth_take_pause_tx(sys: &System) -> u32 {
    let mut out = 0;
    with_mac_mut(sys, |m| {
        if m.pending_pause_tx {
            m.pending_pause_tx = false;
            out = (1 << 31) | ((m.macfcr >> 16) & 0xFFFF);
        }
    });
    out
}

/// Driver entry: good-TX completion for the MMC counters (TGFC always;
/// armed-collision completions also count more-than-single).
pub fn eth_note_tx(sys: &System, collided: bool) {
    with_mmc_mut(sys, |d| d.mmc_note_tx(collided));
}

/// Driver entry: accepted-RX delivery for the MMC counters (good
/// unicast only — the F4 exposes no other RX frame counter).
pub fn eth_note_rx(sys: &System, frame: &[u8]) {
    with_mmc_mut(sys, |d| d.mmc_note_rx(frame));
}

/// Driver entry: RX queue-full drop — missed-frame counter (+OFOC on
/// saturate) and ROS, the RX-FIFO-overflow analog.
pub fn eth_note_missed(sys: &System) {
    with_dma_mut(sys, |d| {
        let v = d.dmamfbocr & 0xFFFF;
        if v == 0xFFFF {
            d.dmamfbocr |= 1 << 28; // OFOC
        } else {
            d.dmamfbocr = (d.dmamfbocr & !0xFFFF) | (v + 1);
        }
        d.dmasr |= DMA_ROS;
    });
}

/// Driver entry: delivery deferred — the polled head is still
/// CPU-owned (silicon RBUS). Cleared on the next delivery or re-arm.
pub fn eth_note_rx_stall(sys: &System) {
    with_dma_mut(sys, |d| {
        d.dmasr |= DMA_RBUS;
    });
}

/// Driver entry: clear a latched RX stall (delivery succeeded).
pub fn eth_rx_stall_clear(sys: &System) {
    with_dma_mut(sys, |d| {
        d.dmasr &= !DMA_RBUS;
    });
}

/// Driver entry: TX jabber completion (over the WD limit) — TJTS.
pub fn eth_note_jabber(sys: &System) {
    with_dma_mut(sys, |d| {
        d.dmasr |= DMA_TJTS;
    });
}

/// MII/RMII pin-mirror levels for the GPIO IDR hook: (tx_en, crs_dv,
/// col). Reads the process-global wire mirrors (plain atomics — safe
/// inside a peripheral slot borrow, unlike the with_* slot scanners).
/// TX_EN is HIGH across the paced TX wire time; CRS_DV across the RX
/// wire time; COL from an applied collision until that TX's wire end.
pub fn eth_mii_signals(_sys: &System) -> (bool, bool, bool) {
    let now = system::instruction_count();
    (
        now < system::eth_wire_tx_busy_until(),
        now < system::eth_wire_rx_busy_until(),
        now < system::eth_wire_col_until(),
    )
}

/// Driver entry: loopback active (MACCR LM). The driver re-injects the
/// transmitted frame into RX; ROD filtering happens in accept().
pub fn eth_loopback_tx(sys: &System) -> bool {
    with_mac(sys, |m| (m.maccr >> 12) & 1) != 0
}

/// Driver entry: PTP TSE enabled (gates RX/TX snapshots).
pub fn eth_ptp_tse(sys: &System) -> bool {
    with_ptp(sys, |p| (p.ptptscr & 1) as u64) != 0
}

/// Driver entry: PTP seconds / subseconds for TDES6/7 + RDES6/7 snapshots.
pub fn eth_ptp_sec(sys: &System) -> u32 {
    with_ptp(sys, |p| p.ptp_sec as u64) as u32
}
pub fn eth_ptp_sub(sys: &System) -> u32 {
    with_ptp(sys, |p| p.ptp_sub as u64) as u32
}

/// Driver entry: PPS edge count (the observable sink for the PPS pin).
pub fn eth_pps_count(sys: &System) -> u32 {
    with_ptp(sys, |p| p.pps_count as u64) as u32
}

/// Driver entry: PPS pin level (square wave at the PTPPPSCR rate, 50%
/// duty from the edge residue). The readable model of the PPS output —
/// a harness samples this like a logic analyzer on the pin. Also wired
/// to the PB5 IDR mirror (see gpio register_eth_mirrors) so guest
/// firmware polling the pin observes the same level.
pub fn eth_pps_level(sys: &System) -> bool {    with_ptp(sys, |p| {
        if p.ptptscr & 1 == 0 {
            return 0;
        }
        let n = (p.ptpppscr & 0xF) as u32;
        if n >= 31 {
            return 0;
        }
        ((p.pps_acc >= (1u64 << (30 - n))) as u64)
    }) != 0
}

/// GPIO IDR mirror source for the PPS pin (PB5): same level eth_pps_level
/// reports (TSE-gated 50% square wave). Plain function of PTP state —
/// safe to call from inside the GPIO read-callback borrow.
/// (Kept for API compat; the live IDR path calls pps_pin_level() on the
/// held PTP block directly — this wrapper would re-scan slots and panic
/// "already borrowed" inside a peripheral borrow, so never call it from
/// one. It also advances the clock first, so dashboard-vs-mirror reads
/// in either order agree.)
pub fn eth_pps_pin(sys: &System) -> bool {
    eth_pps_level(sys)
}

impl EthernetMac {
    /// PPS square-wave level for the PB5 IDR mirror (same math as
    /// eth_pps_level, callable on a directly-held borrow — no slot scan,
    /// so no "already borrowed" panic inside GPIO read callbacks).
    /// TSE-gated ONLY (like eth_pps_level): the PTP tick advances the
    /// clock whenever TSE is set, regardless of which block ticks, so
    /// pps_acc is fresh for any block's read path — but NOT for a raw
    /// eth_pps_level() call that advances nothing (it is a pure read).
    pub fn pps_pin_level(&self) -> bool {
        if self.ptptscr & 1 == 0 {
            return false;
        }
        let n = (self.ptpppscr & 0xF) as u32;
        if n >= 31 {
            return false;
        }
        self.pps_acc >= (1u64 << (30 - n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    static ETH_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    const MAC: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];

    fn mac_with_addr() -> EthernetMac {
        let mut m = EthernetMac::new_default(BlockType::Mac);
        // Wire MAC 02:00:00:00:00:01: HR = first two octets (MSB
        // first per IEEE), LR = remaining four.
        m.maca0hr = 0x0200;
        m.maca0lr = 0x00000001;
        assert_eq!(m.mac_addr(), MAC);
        m
    }

    fn frame_to(dst: &[u8; 6], payload_len: usize) -> Vec<u8> {
        let mut f = vec![0u8; 14 + payload_len];
        f[0..6].copy_from_slice(dst);
        f[6..12].copy_from_slice(&MAC);
        f[12] = 0x08;
        f[13] = 0x00;
        f
    }

    /// Minimal IPv4/UDP frame with correct checksums (for csum tests).
    fn udp_frame() -> Vec<u8> {
        let mut f = frame_to(&MAC, 28);
        f[14] = 0x45; // version/IHL
        f[16] = 0; f[17] = 28; // total length
        f[22] = 64; // TTL
        f[23] = 17; // UDP
        f[26..30].copy_from_slice(&[192, 168, 4, 1]); // src
        f[30..34].copy_from_slice(&[192, 168, 4, 2]); // dst
        let ihl = 20;
        let ck = ip_cksum(&f[14..14 + ihl]);
        f[24] = (ck >> 8) as u8; f[25] = (ck & 0xFF) as u8;
        let uo = 34;
        f[uo] = 0; f[uo + 1] = 53; // sport
        f[uo + 2] = 0xC0; f[uo + 3] = 1; // dport
        f[uo + 4] = 0; f[uo + 5] = 8; // len
        // UDP checksum over pseudo-header.
        let mut pseudo = Vec::new();
        pseudo.extend_from_slice(&f[26..30]);
        pseudo.extend_from_slice(&f[30..34]);
        pseudo.extend_from_slice(&[0, 17, 0, 8]);
        pseudo.extend_from_slice(&f[uo..uo + 8]);
        let uck = ip_cksum(&pseudo);
        f[uo + 6] = (uck >> 8) as u8; f[uo + 7] = (uck & 0xFF) as u8;
        f
    }

    #[test]
    fn crc32_standard_vector() {
        assert_eq!(eth_crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn accept_unicast_broadcast_other() {
        let m = mac_with_addr();
        assert!(m.accept(&frame_to(&MAC, 20)));
        assert!(m.accept(&frame_to(&[0xFF; 6], 20)));
        assert!(!m.accept(&frame_to(&[0x02, 0, 0, 0, 0, 0x02], 20)));
        assert!(!m.accept(&[0u8; 10])); // runt
    }

    #[test]
    fn accept_promiscuous_and_dbroadcast() {
        let mut m = mac_with_addr();
        m.macffr = 1; // PR
        assert!(m.accept(&frame_to(&[0x02, 0, 0, 0, 0, 0x02], 20)));
        let mut m2 = mac_with_addr();
        m2.macffr = 1 << 5; // DBF
        assert!(!m2.accept(&frame_to(&[0xFF; 6], 20)));
    }

    #[test]
    fn accept_hash_multicast() {
        let group = [0x01, 0x00, 0x5E, 0x00, 0x00, 0x07];
        let idx = (eth_crc32(&group) >> 26) as u32;
        let mut m = mac_with_addr();
        // Program the hash bit for the group, enable HM only.
        if idx < 32 { m.machtlr |= 1 << idx; } else { m.machthr |= 1 << (idx - 32); }
        m.macffr = 1 << 2; // HM
        assert!(m.accept(&frame_to(&group, 20)));
        let other = [0x01, 0x00, 0x5E, 0x00, 0x00, 0x08];
        let idx2 = (eth_crc32(&other) >> 26) as u32;
        if idx2 != idx {
            assert!(!m.accept(&frame_to(&other, 20)));
        }
        // PM passes all multicast regardless of the table.
        m.macffr = 1 << 4;
        assert!(m.accept(&frame_to(&other, 20)));
    }

    #[test]
    fn accept_perfect_slot_with_mask() {
        let mut m = mac_with_addr();
        // Slot 1: AE + MBC bit 0 (want[0], the first wire octet,
        // don't-care). want = [xx,09,02,00,00,09].
        m.maca1hr = (1 << 31) | (1 << 24) | 0x0009;
        m.maca1lr = 0x02000009;
        let mut hit = frame_to(&[0x55, 0x09, 0x02, 0x00, 0x00, 0x09], 20);
        assert!(m.accept(&hit));
        hit[0] = 0xAA; // masked octet: still passes
        assert!(m.accept(&hit));
        hit[1] = 0xFF; // unmasked octet must match
        assert!(!m.accept(&hit));
    }

    #[test]
    fn accept_vlan_gate() {
        let mut m = mac_with_addr();
        m.macvlantr = 7; // VLANTI=7, 16-bit compare
        assert!(!m.accept(&frame_to(&MAC, 20))); // untagged dropped
        let mut tagged = frame_to(&MAC, 24);
        tagged[12] = 0x81; tagged[13] = 0x00;
        tagged[14] = 0x00; tagged[15] = 0x07;
        assert!(m.accept(&tagged));
        tagged[15] = 0x08;
        assert!(!m.accept(&tagged));
        // 12-bit compare (VLANTC bit 16): VID in low 12 bits only.
        m.macvlantr = 7 | (1 << 16);
        tagged[14] = 0x10; tagged[15] = 0x07; // TCI 0x1007: low-12 = 7
        assert!(m.accept(&tagged));
        tagged[14] = 0x20; // TCI 0x2007: low-12 = 0x007? no: 0x007&0xFFF=7 — still hit
        assert!(m.accept(&tagged));
        tagged[15] = 0x08; // TCI 0x2008: low-12 = 8 — miss
        assert!(!m.accept(&tagged));
        // Invert (bit 17): match drops, mismatch passes, untagged passes.
        m.macvlantr = 7 | (1 << 16) | (1 << 17);
        tagged[14] = 0x00; tagged[15] = 0x07;
        assert!(!m.accept(&tagged)); // hit -> reject
        tagged[15] = 0x08;
        assert!(m.accept(&tagged)); // miss -> accept
        assert!(m.accept(&frame_to(&MAC, 20))); // untagged -> accept
    }

    /// Pause frame builder: multicast pause DA, our SA, 0x8808/0001.
    fn pause_frame(quanta: u16) -> Vec<u8> {
        let mut f = vec![0u8; 64];
        f[0..6].copy_from_slice(&[0x01, 0x80, 0xC2, 0x00, 0x00, 0x01]);
        f[6..12].copy_from_slice(&MAC);
        f[12] = 0x88; f[13] = 0x08;
        f[14] = 0; f[15] = 1;
        f[16] = (quanta >> 8) as u8; f[17] = (quanta & 0xFF) as u8;
        f
    }

    #[test]
    fn accept_receive_all() {
        let mut m = mac_with_addr();
        m.macffr = 1 << 31; // RA
        assert!(m.accept(&frame_to(&[0x02, 0, 0, 0, 0, 0x09], 20)));
    }

    #[test]
    fn accept_hpf_strict_vs_or() {
        // Slot 1 matches g2 exactly; hash table holds g1's bit only.
        let g1 = [0x01, 0x00, 0x5E, 0x00, 0x00, 0x07];
        let g2 = [0x01, 0x00, 0x5E, 0x00, 0x00, 0x08];
        let h1 = (eth_crc32(&g1) >> 26) as u32;
        let h2 = (eth_crc32(&g2) >> 26) as u32;
        let mut m = mac_with_addr();
        m.maca1hr = (1 << 31) | 0x0100;
        m.maca1lr = 0x5E000008;
        if h1 < 32 { m.machtlr |= 1 << h1; } else { m.machthr |= 1 << (h1 - 32); }
        m.macffr = 1 << 2; // HM, HPF clear: hash-only — g2's perfect hit is ignored
        if h1 != h2 {
            assert!(!m.accept(&frame_to(&g2, 20)));
        }
        m.macffr |= 1 << 10; // HPF (CMSIS bit 10): either match passes
        assert!(m.accept(&frame_to(&g2, 20)));
    }

    #[test]
    fn accept_source_filter() {
        let mut m = mac_with_addr();
        m.macffr = 1 << 9; // SAF (CMSIS bit 9)
        assert!(m.accept(&frame_to(&MAC, 20))); // SA == station
        let mut forged = frame_to(&MAC, 20);
        forged[6..12].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF, 0, 1]);
        assert!(!m.accept(&forged));
        m.macffr |= 1 << 8; // SAIF (CMSIS bit 8) inverts: matching SA now drops
        assert!(!m.accept(&frame_to(&MAC, 20)));
        assert!(m.accept(&forged));
    }

    #[test]
    fn accept_pm_bfd_paths() {
        // PM (bit 0) passes all multicast regardless of the hash table;
        // BFD (bit 5) drops broadcast even with a matching hash/unfiltered
        // path. Both were previously write-stored but never asserted.
        let g = [0x01, 0x00, 0x5E, 0x00, 0x00, 0x07];
        let mut m = mac_with_addr();
        m.macffr = 1 << 0; // PM
        assert!(m.accept(&frame_to(&g, 20)));
        m.macffr = 0;
        assert!(!m.accept(&frame_to(&g, 20))); // no HM, no perfect: dropped
        let mut b = mac_with_addr();
        b.macffr = (1 << 0) | (1 << 5); // PM + BFD
        assert!(b.accept(&frame_to(&g, 20))); // multicast still passes
        // Broadcast under PM+BFD: BFD (broadcast-frame-disable) drops it.
        // (Broadcast is NOT multicast: PM covers dst[0]&1 frames, and
        // FF:..:FF takes the bcast arm gated on BFD clear — so with BFD
        // set it drops even though PM is set.)
        assert!(!b.accept(&frame_to(&[0xFF; 6], 20))); // broadcast dropped
        let mut nb = mac_with_addr();
        nb.macffr = 1 << 0; // PM, no BFD
        assert!(nb.accept(&frame_to(&[0xFF; 6], 20))); // broadcast passes
    }

    #[test]
    fn accept_pcf11_da_path() {
        // PCF=11 is NOT "drop": control frames take the normal DA path
        // (multicast pause DA needs PAM/HM to pass). The old test only
        // asserted the drop half (no PAM set).
        let p = pause_frame(10);
        let mut m = mac_with_addr();
        m.macffr = (3 << 6) | (1 << 4); // PCF=11 + PAM
        assert!(m.accept(&p));
        m.macffr = 3 << 6; // PCF=11, no PAM
        assert!(!m.accept(&p));
    }

    #[test]
    fn accept_pcf_control_frames() {
        let p = pause_frame(10);
        let mut m = mac_with_addr();
        // PCF=00 drops all control frames (RFCE clear so no termination).
        m.macffr = 0;
        assert!(!m.accept(&p));
        // PCF=01 forwards everything except pause.
        m.macffr = 1 << 6;
        assert!(!m.accept(&p));
        // PCF=10 forwards all control frames.
        m.macffr = 2 << 6;
        assert!(m.accept(&p));
        // PCF=11 falls back to the DA path (multicast pause DA: dropped).
        m.macffr = 3 << 6;
        assert!(!m.accept(&p));
    }

    #[test]
    fn pause_parse_and_arm() {
        let mut m = mac_with_addr();
        m.maccr |= 1 << 11; // DM: pause is full-duplex only
        m.macfcr |= 1 << 2; // RFCE
        assert_eq!(m.pause_quanta(&pause_frame(100)), Some(100));
        // Unicast pause to someone else: not ours (no UPFD).
        let mut other = pause_frame(100);
        other[0..6].copy_from_slice(&[0x02, 0, 0, 0, 0, 0x09]);
        assert_eq!(m.pause_quanta(&other), None);
        // ...unless UPFD accepts our own DA.
        let mut own = pause_frame(100);
        own[0..6].copy_from_slice(&MAC);
        assert_eq!(m.pause_quanta(&own), None);
        m.macfcr |= 1 << 3; // UPFD
        assert_eq!(m.pause_quanta(&own), Some(100));
        // Arming sets a future hold (FES clear = 10M clock).
        let now = system::instruction_count();
        m.arm_pause(100);
        assert!(system::eth_tx_pause_until() > now);
        m.arm_pause(0); // zero quanta cancels (no global leaks into other tests)
        assert_eq!(system::eth_tx_pause_until(), 0);
    }

    #[test]
    fn mmc_counts_resets_and_freeze() {
        let sys = test_dummy_system();
        let mut d = EthernetMac::new_default(BlockType::Mmc);
        // Drive counting, then CR, through the real MMCCR write arm.
        d.mmc_note_tx(false);
        d.mmc_note_tx(true);
        assert_eq!(d.mmctgfcr, 2); // every good TX
        assert_eq!(d.mmctgfmsccr, 1); // collided one counts more-than-single
        assert_eq!(d.mmctgfsccr, 0); // no single-collision source
        d.mmc_note_rx(&frame_to(&MAC, 20)); // unicast to us
        assert_eq!(d.mmcrgufcr, 1);
        d.mmc_note_rx(&frame_to(&[0xFF; 6], 20)); // broadcast: no counter
        assert_eq!(d.mmcrgufcr, 1);
        d.write(&sys, 0x00, 1); // CR zeroes everything
        assert_eq!(d.mmctgfcr, 0);
        assert_eq!(d.mmcrgufcr, 0);
        assert_eq!(d.mmctgfmsccr, 0);
        // MCF freezes counting.
        d.write(&sys, 0x00, 1 << 3);
        d.mmc_note_tx(false);
        assert_eq!(d.mmctgfcr, 0);
        d.write(&sys, 0x00, 0);
        d.mmc_note_tx(false);
        assert_eq!(d.mmctgfcr, 1);
    }

    #[test]
    fn mmc_ror_resets_on_read() {
        // Drive ROR through the real MMCCR + counter read arms.
        let sys = test_dummy_system();
        let mut d = EthernetMac::new_default(BlockType::Mmc);
        d.mmc_note_tx(false);
        d.write(&sys, 0x00, 1 << 2); // ROR
        assert_eq!(d.read(&sys, 0x68), 1); // returns, then clears
        assert_eq!(d.read(&sys, 0x68), 0);
    }

    #[test]
    fn macsr_live_bits() {
        let sys = test_dummy_system();
        let mut m = mac_with_addr();
        assert_eq!(m.read(&sys, 0x38) & 0x278, 0); // nothing latched
        m.macpmtcsr = 0x20; // MPR latched
        assert_eq!(m.read(&sys, 0x38) & (1 << 3), 1 << 3); // PMTS live
        m.macpmtcsr = 0;
        system::eth_set_tsts(); // target fired
        assert_eq!(m.read(&sys, 0x38) & (1 << 9), 1 << 9); // TSTS latched
        m.write(&sys, 0x38, 1 << 9); // explicit clear
        assert_eq!(m.read(&sys, 0x38) & (1 << 9), 0);
        m.mmcrir = 1 << 17; // RGUFS
        assert_eq!(m.read(&sys, 0x38) & 0x30, 0x30); // MMCS + MMCRS
    }

    #[test]
    fn csum_good_bad() {
        let f = udp_frame();
        assert_eq!(eth_rx_csum_status(&f), 0b1111);
        let mut bad_ip = f.clone();
        bad_ip[24] ^= 0xFF;
        assert_eq!(eth_rx_csum_status(&bad_ip) & 0b0011, 0b0001);
        let mut bad_udp = f.clone();
        bad_udp[40] ^= 0xFF;
        let st = eth_rx_csum_status(&bad_udp);
        assert_eq!(st & 0b1100, 0b0100);
        // Length mismatch: UDP length field exceeds the frame — PCE
        // with no OK bit (silicon flags the truncation as an error).
        // (Guards the jabber-WD class: a 1500 B frame claiming 2066 B
        // of UDP must not verify against its own truncation.)
        let mut bad_len = f.clone();
        bad_len[38] = 0x08; bad_len[39] = 0x12; // claim 2066, frame has 8
        let st2 = eth_rx_csum_status(&bad_len);
        assert_eq!(st2 & 0b1100, 0b0100);
    }

    #[test]
    fn phy_an_restart_and_force() {
        let mut m = EthernetMac::new_default(BlockType::Mac);
        assert_eq!(m.phy_reg_read(1) & 0x24, 0x24); // AN done + link
        // Restart AN: done clears, completes later with full resolution.
        m.phy_reg_write(0, 0x3300, 1000);
        assert_eq!(m.phy_an_done, false);
        m.phy_tick(1000);
        assert_eq!(m.phy_an_done, false);
        m.phy_tick(1000 + 20_000);
        assert_eq!(m.phy_an_done, true);
        assert!(m.phy_speed100 && m.phy_full);
        // Partner advertises 10HD only -> resolve down.
        m.phy_anlpar = 0x0021;
        m.phy_reg_write(0, 0x3300, 50000);
        m.phy_tick(50000 + 20_000);
        assert!(!m.phy_speed100 && !m.phy_full);
        // Forced 10 half: immediate, AN-done stays clear.
        m.phy_reg_write(0, 0x0000, 80000);
        assert!(!m.phy_speed100 && !m.phy_full && !m.phy_an_done);
        // PHYSTS mirrors the outcome (bit1 = 10M, bit2 = full).
        assert_eq!(m.phy_reg_read(0x10) & 0x07, 0x03);
    }

    #[test]
    fn wol_magic_and_exports() {
        let _g = ETH_TEST_LOCK.lock().unwrap();
        let sys = test_dummy_system();
        // Program MACA0 + MPE through the real MMIO write arms.
        sys.p.write(&sys, 0x4002_8044, 4, 0x00000001); // MACA0LR
        sys.p.write(&sys, 0x4002_8040, 4, 0x0200); // MACA0HR
        sys.p.write(&sys, 0x4002_802C, 4, 0x2); // PMTCTL MPE
        // Magic packet: 6xFF + 16x MAC, MPE armed.
        let mut f = vec![0u8; 14 + 110];
        f[0..6].copy_from_slice(&MAC);
        f[6..12].copy_from_slice(&MAC);
        f[12] = 0x08; f[13] = 0x00;
        f[14..20].copy_from_slice(&[0xFF; 6]);
        for r in 0..16 {
            f[20 + r * 6..26 + r * 6].copy_from_slice(&MAC);
        }
        assert_eq!(eth_check_wol(&sys, &f), 1);
        assert_eq!(sys.p.read(&sys, 0x4002_802C, 4) & 0x20, 0x20); // MPR latched
        // Read-to-clear: the first read observed it, the next reads 0.
        assert_eq!(sys.p.read(&sys, 0x4002_802C, 4) & 0x20, 0);
        // A status write does NOT clear (only reads do).
        assert_eq!(eth_check_wol(&sys, &f), 1);
        sys.p.write(&sys, 0x4002_802C, 4, 0x20 | 0x2);
        assert_eq!(sys.p.read(&sys, 0x4002_802C, 4) & 0x20, 0x20); // still latched
        // Non-magic gets nothing.
        assert_eq!(eth_check_wol(&sys, &f[..60]), 0);
        // Accept still works through the export (slot0 programmed).
        assert!(eth_mac_accept(&sys, &f[..60]));
        // MACCR round-trips through the export.
        sys.p.write(&sys, 0x4002_8000, 4, 1 << 14);
        assert_eq!(eth_get_maccr(&sys) & (1 << 14), 1 << 14);
        assert!(!eth_loopback_tx(&sys));
    }
}

#[cfg(test)]
mod gap_tests {
    use super::*;

    #[test]
    fn wol_filter_crc_match_and_mismatch() {
        let mut m = EthernetMac::new_default(BlockType::Mac);
        m.maca0hr = 0x0200;
        m.maca0lr = 0x00000001;
        // Sourced layout: filter 0 mask (word 0), command (word 4 byte 0),
        // offset (word 5 byte 0), CRC (word 6 low). "WAKE" at [42..46].
        let payload = b"WAKE";
        let crc = eth_crc16(payload);
        m.wff[0] = 0x0F;
        m.wff[4] = 0x00; // command: unicast-eligible
        m.wff[5] = 42;
        m.wff[6] = crc as u32;
        let mac = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];
        let mut frame = vec![0u8; 60];
        frame[0..6].copy_from_slice(&mac); // unicast to us
        frame[42..46].copy_from_slice(payload);
        // No GLOBU: unicast never matches, even with a CRC hit.
        assert!(!m.wol_filter_match(&frame));
        // GLOBU: unicast-to-us matches.
        m.macpmtcsr |= 0x200;
        assert!(m.wol_filter_match(&frame));
        frame[43] ^= 0xFF;
        assert!(!m.wol_filter_match(&frame));
        frame[43] ^= 0xFF;
        // Multicast-only command: unicast silent even with GLOBU...
        m.wff[4] = 0x08;
        assert!(!m.wol_filter_match(&frame));
        // ...but the same payload to broadcast matches.
        frame[0..6].copy_from_slice(&[0xFF; 6]);
        assert!(m.wol_filter_match(&frame));
        // Mask MSB (bit 31) is ignored, like silicon.
        m.wff[0] = 0x8000_000F;
        assert!(m.wol_filter_match(&frame));
        // Unused filters (mask 0) never match, even on empty frames.
        let m2 = EthernetMac::new_default(BlockType::Mac);
        assert!(!m2.wol_filter_match(&frame));
        assert!(!m2.wol_filter_match(&[]));
    }

    #[test]
    fn pwrdwn_drops_all_but_wol_sees() {
        let mut m = EthernetMac::new_default(BlockType::Mac);
        m.maca0hr = 0x0200;
        m.maca0lr = 0x00000001;
        let mac = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];
        let mut f = vec![0u8; 60];
        f[0..6].copy_from_slice(&mac);
        f[6..12].copy_from_slice(&mac);
        assert!(m.accept(&f));
        m.macpmtcsr |= 0x1; // PWRDWN
        assert!(!m.accept(&f));
        assert!(!m.accept(&vec![0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn ptp_addend_ratio_and_tsfcu_latch() {
        let mut p = EthernetMac::new_default(BlockType::Ptp);
        p.ptptscr |= 1; // TSE
        // Program addend + SSINC but do NOT apply: rate stays stopped.
        p.ptptsar = 0x8000_0000;
        p.ptpssir = 26;
        p.ptp_now_advance(100000);
        assert_eq!(p.ptp_sub, 0);
        // TSFCU latches: 0x80000000 wraps every 2 ticks, +26 each.
        p.ptp_addend = p.ptptsar;
        p.ptp_ssinc = p.ptpssir & 0xFF;
        p.ptp_now_advance(100000 + 1_000_000);
        let full = p.ptp_sub;
        assert_eq!(full, 500_000 * 26);
        // Halve the addend + re-latch: half rate over the same span.
        p.ptptsar = 0x4000_0000;
        p.ptp_addend = p.ptptsar;
        let s0 = p.ptp_sub;
        p.ptp_now_advance(100000 + 2_000_000);
        assert_eq!(p.ptp_sub - s0, full / 2);
    }

    #[test]
    fn pps_edges_follow_freq() {
        let mut p = EthernetMac::new_default(BlockType::Ptp);
        p.ptptscr |= 1;
        p.ptp_addend = 0x8000_0000; // wrap every 2 ticks
        p.ptp_ssinc = 26; // 13 sub-units per tick
        p.ptpppscr = 15; // 32768 Hz -> period 65536 sub-units
        p.ptp_now_advance(2_000_000);
        // 2M ticks * 13 = 26M sub-units / 65536 ~= 396 edges.
        assert!(p.pps_count >= 390 && p.pps_count <= 402, "pps={}", p.pps_count);
        // TSE off: frozen, no edges.
        let c = p.pps_count;
        p.ptptscr &= !1;
        p.ptp_now_advance(4_000_000);
        assert_eq!(p.pps_count, c);
    }
}

#[cfg(test)]
mod gap2_tests {
    use super::*;
    use crate::system::test_dummy_system;

    static G2_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    const MAC: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];

    #[test]
    fn wol_filter_mmio_to_irq() {
        let _g = G2_LOCK.lock().unwrap();
        let sys = test_dummy_system();
        sys.p.write(&sys, 0x4002_8044, 4, 0x00000001);
        sys.p.write(&sys, 0x4002_8040, 4, 0x0200);
        // Program filter 0 via sequential RWUFFR writes (WFFRPR first):
        // mask, command (unicast-eligible), offset, CRC — plus GLOBU so
        // unicast-to-us is eligible at all.
        sys.p.write(&sys, 0x4002_802C, 4, (1 << 31) | 0x206); // WFFRPR+MPE+WFE+GLOBU
        let crc = eth_crc16(b"WAKE");
        sys.p.write(&sys, 0x4002_8028, 4, 0x0F); // word 0: mask
        sys.p.write(&sys, 0x4002_8028, 4, 0x00); // word 1: (filter 1 mask, unused)
        sys.p.write(&sys, 0x4002_8028, 4, 0x00); // word 2
        sys.p.write(&sys, 0x4002_8028, 4, 0x00); // word 3
        sys.p.write(&sys, 0x4002_8028, 4, 0x00); // word 4: commands
        sys.p.write(&sys, 0x4002_8028, 4, 42); // word 5: filter 0 offset
        sys.p.write(&sys, 0x4002_8028, 4, crc as u32); // word 6: filter 0 CRC
        sys.p.write(&sys, 0x4002_8028, 4, 0x00); // word 7
        // Matching frame: dst=us, "WAKE" at [42..46].
        let mut f = vec![0u8; 60];
        f[0..6].copy_from_slice(&MAC);
        f[6..12].copy_from_slice(&MAC);
        f[12] = 0x08;
        f[42..46].copy_from_slice(b"WAKE");
        sys.p.write(&sys, 0x4002_803C, 4, 0x8); // MACIMR PMTIM
        let r = eth_check_wol(&sys, &f);
        assert_eq!(r & 2, 2, "filter bit not set");
        assert_eq!(sys.p.read(&sys, 0x4002_802C, 4) & 0x40, 0x40); // RWKPR
        assert!(sys.p.nvic.borrow().irq_pending(62), "IRQ62 not pending");
        // Read-to-clear: observed once, then gone (no W1C write needed).
        assert_eq!(sys.p.read(&sys, 0x4002_802C, 4) & 0x40, 0);
        f[43] = b'X';
        // (drain the pending IRQ first so the mismatch assert is clean)
        sys.p.nvic.borrow_mut().get_and_clear_next_intr_pending();
        let r2 = eth_check_wol(&sys, &f);
        assert_eq!(r2 & 2, 0, "mismatch matched");
        assert_eq!(sys.p.read(&sys, 0x4002_802C, 4) & 0x40, 0);
    }
}

#[cfg(test)]
mod gap3_tests {
    use super::*;
    use crate::system::test_dummy_system;

    static G3_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn collision_arm_take_once() {
        let _g = G3_LOCK.lock().unwrap();
        let sys = test_dummy_system();
        assert!(!eth_take_collision(&sys));
        eth_arm_collision(&sys);
        assert!(eth_take_collision(&sys));
        assert!(!eth_take_collision(&sys)); // one-shot
    }

    #[test]
    fn rx_pacing_arms_busy_not_rs() {
        let _g = G3_LOCK.lock().unwrap();
        let sys = test_dummy_system();
        // FES on (100M): 1200B -> ~16.7k inst of wire time.
        sys.p.write(&sys, 0x4002_8000, 4, (1 << 14) | (1 << 2) | (1 << 3));
        eth_rx_wire_busy(&sys, 1200);
        system::eth_set_done(2);
        // RS fires at delivery (immediate, frame in memory) while the
        // wire is still busy — that is what makes deferral observable.
        sys.p.peripherals.iter().for_each(|s| s.peripheral.borrow_mut().tick(&sys));
        let sr = sys.p.read(&sys, 0x4002_9014, 4);
        assert_ne!(sr & (1 << 6), 0, "RS missing at delivery");
        assert!(eth_tx_deferred(&sys), "not deferred inside wire time");
    }

    #[test]
    fn pps_level_toggles() {
        let _g = G3_LOCK.lock().unwrap();
        let sys = test_dummy_system();
        // TSE + addend/SSINC + TSFCU + 32768 Hz, all via MMIO.
        sys.p.write(&sys, 0x4002_8700, 4, 1);
        sys.p.write(&sys, 0x4002_8718, 4, 0x8000_0000); // SAR
        sys.p.write(&sys, 0x4002_8704, 4, 26); // SSIR
        sys.p.write(&sys, 0x4002_8700, 4, 1 | (1 << 1)); // TSE + TSFCU
        sys.p.write(&sys, 0x4002_872C, 4, 15); // PPSFREQ
        system::INSTRUCTION_COUNT.fetch_add(1000, std::sync::atomic::Ordering::Relaxed);
        sys.p.peripherals.iter().for_each(|sl| sl.peripheral.borrow_mut().tick(&sys));
        let mut seen = [eth_pps_level(&sys), false];
        for _ in 0..40 {
            system::INSTRUCTION_COUNT.fetch_add(1000, std::sync::atomic::Ordering::Relaxed);
            sys.p.peripherals.iter().for_each(|sl| sl.peripheral.borrow_mut().tick(&sys));
            let l = eth_pps_level(&sys);
            if l != seen[0] {
                seen[1] = true;
                break;
            }
        }
        assert!(seen[1], "PPS level never toggled through the export");
    }
}

#[cfg(test)]
mod gap4_tests {
    use super::*;
    use crate::system::{test_dummy_system, test_system_with};
    use crate::ext_devices::ExtDevices;

    fn count_ptp(sys: &std::rc::Rc<crate::system::System>) -> usize {
        sys.p.peripherals.iter().filter(|s| {
            s.peripheral.borrow_mut().as_any_mut().downcast_mut::<EthernetMac>().map(|m| m.block_id()) == Some(2)
        }).count()
    }

    #[test]
    fn single_ptp_new_wasm() {
        assert_eq!(count_ptp(&test_dummy_system()), 1);
    }

    #[test]
    fn single_ptp_keil_f429() {
        let svd = include_str!("../../../site/vendor/stm32f429.svd");
        let sys = test_system_with(&ExtDevices::default());
        let _ = svd;
        // from_svd path needs full init; emulate via Peripherals::from_svd directly
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f429.svd"),
            crate::system::dummy_gpio(), &ExtDevices::default());
        let n = p.peripherals.iter().filter(|s| {
            s.peripheral.borrow_mut().as_any_mut().downcast_mut::<EthernetMac>().map(|m| m.block_id()) == Some(2)
        }).count();
        assert_eq!(n, 1, "keil map has {} PTP instances", n);
        let _ = sys;
    }
}

#[cfg(test)]
mod gap5_tests {
    use super::*;
    use crate::system::test_dummy_system;

    static G5_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn link_state_reports_and_gates() {
        let _g = G5_LOCK.lock().unwrap();
        let sys = test_dummy_system();
        assert!(eth_link_up(&sys));
        eth_set_link(&sys, false);
        assert!(!eth_link_up(&sys));
        // BMSR link bit (0x04) clear, PHYSTS link (bit 0) clear.
        assert_eq!(with_mac(&sys, |mm| (mm.phy_bmsr() & 0x04) as u32), 0);
        assert_eq!(with_mac(&sys, |mm| (mm.phy_physts() & 0x01) as u32), 0);
        eth_set_link(&sys, true);
        assert!(eth_link_up(&sys));
        assert_eq!(with_mac(&sys, |mm| (mm.phy_bmsr() & 0x04) as u32), 0x04);
    }

    #[test]
    fn deferral_half_duplex_only() {
        let _g = G5_LOCK.lock().unwrap();
        let sys = test_dummy_system();
        // Full-duplex default (DM set by new_default? ensure it): no defer.
        with_mac_mut(&sys, |m| m.maccr |= 1 << 11);
        eth_rx_wire_busy(&sys, 1200);
        assert!(!eth_tx_deferred(&sys));
        // Half-duplex inside the paced window: deferred.
        with_mac_mut(&sys, |m| m.maccr &= !(1 << 11));
        eth_rx_wire_busy(&sys, 1200);
        assert!(eth_tx_deferred(&sys));
    }
}

#[cfg(test)]
mod gap6_tests {
    use super::*;
    use crate::system::test_dummy_system;

    static G6_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    const GPIOA_IDR: u32 = 0x40020010;
    const GPIOB_IDR: u32 = 0x40020410;
    const GPIOC_IDR: u32 = 0x40020810;
    const SYSCFG_PMC: u32 = 0x40013804;

    fn idr(sys: &std::rc::Rc<crate::system::System>, addr: u32, bit: u32) -> bool {
        sys.p.read(sys, addr, 4) & (1 << bit) != 0
    }

    fn clean_busy() {
        // Wire mirrors are process-global (like the other ETH_* atomics);
        // zero them so parallel tests don't leak state into each other.
        crate::system::eth_set_wire_tx_busy_until(0);
        crate::system::eth_set_wire_rx_busy_until(0);
        crate::system::eth_set_wire_col_until(0);
    }

    #[test]
    fn rmii_mirrors_follow_wire() {
        let _g = G6_LOCK.lock().unwrap();
        clean_busy();
        let sys = test_dummy_system();
        sys.p.write(&sys, SYSCFG_PMC, 4, 1 << 23); // RMII
        sys.p.write(&sys, 0x4002_8000, 4, (1 << 14) | (1 << 2) | (1 << 3)); // FES
        // Idle: TX_EN/CRS/RXD low, MDIO/MDC high, COL low (MII-gated).
        assert!(!idr(&sys, GPIOB_IDR, 11));
        assert!(!idr(&sys, GPIOA_IDR, 7));
        assert!(!idr(&sys, GPIOC_IDR, 4));
        assert!(idr(&sys, GPIOA_IDR, 2));
        assert!(idr(&sys, GPIOC_IDR, 1));
        assert!(!idr(&sys, GPIOA_IDR, 3));
        // TX wire busy -> TX_EN high; RX busy -> CRS/RXD high.
        eth_tx_wire_busy(&sys, 1200);
        eth_rx_wire_busy(&sys, 1200);
        assert!(idr(&sys, GPIOB_IDR, 11));
        assert!(idr(&sys, GPIOA_IDR, 7));
        assert!(idr(&sys, GPIOC_IDR, 4));
        assert!(idr(&sys, GPIOC_IDR, 5));
    }

    #[test]
    fn col_mirror_mii_gated() {
        let _g = G6_LOCK.lock().unwrap();
        clean_busy();
        let sys = test_dummy_system();
        sys.p.write(&sys, 0x4002_8000, 4, (1 << 14) | (1 << 2) | (1 << 3)); // FES, DM=0
        sys.p.write(&sys, SYSCFG_PMC, 4, 0); // MII
        eth_arm_collision(&sys);
        assert!(eth_take_collision(&sys));
        eth_tx_wire_busy(&sys, 1200);
        assert!(idr(&sys, GPIOA_IDR, 3)); // COL high across the wire time
        // RMII select hides COL again.
        sys.p.write(&sys, SYSCFG_PMC, 4, 1 << 23);
        assert!(!idr(&sys, GPIOA_IDR, 3));
    }
}
