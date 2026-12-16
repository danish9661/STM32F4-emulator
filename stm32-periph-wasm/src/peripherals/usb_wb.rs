use crate::system::System;
use super::Peripheral;

/// STM32WB55 USB full-speed device (F1-style EP/CNTR block @0x40006800).
/// This is *not* the DWC2 OTG controller in `usb.rs` — different silicon:
/// CNTR/ISTR/FNR/DADDR + EP0R..EP7R + a packet-memory (PMA) descriptor
/// table and buffers, 16-bit registers packed two per word.
///
/// Ground truth (sourced):
/// - Register map, bit fields, base 0x40006800, IRQs USB_HP=19 /
///   USB_LP=20, addressBlock size 0x800: `site/vendor/stm32wb55xx.svd`
///   peripheral `USB` (EP0R..EP7R @0x00..0x1C, CNTR @0x40, ISTR @0x44,
///   FNR @0x48, DADDR @0x4C, BTABLE @0x50, COUNT/ADDR descriptors,
///   LPMCSR @0x54, BCDR @0x58).
/// - Packet RAM geometry: 512 bytes. RM0450 (STM32WB55 reference manual,
///   USB chapter: full-speed device with 512-byte buffer RAM, the
///   F1/F373-family core); consistent with the SVD 0x800 window covering
///   registers + PMA. Buffer/descriptor addresses in the table are PMA
///   byte offsets (ADDR fields hold offset>>1 in bits 15:1).
/// - EPR STAT_TX/STAT_RX 2-bit encoding (00 DISABLED, 01 STALL, 10 NAK,
///   11 VALID), DTOG toggle-by-inversion, CTRx/SETUP write-0-to-clear,
///   EP_TYPE (00 bulk, 01 control, 10 isochronous, 11 interrupt):
///   RM0450 EPRnR description (same wording as RM0008 §USB_EPnR).
/// - HP interrupt = CTR/RESET/SOF/ESOF, LP = SUSP/WKUP/ERR/PMAOVR/L1REQ
///   (RM0450 interrupt chapter; SVD interrupt names USB_HP/USB_LP).
/// - No RCC clock-enable bit for USB exists in the WB SVD (RCC AHB2ENR
///   defines only GPIOA/B/C/E/H); USB power is CNTR.PDWN. Verified
///   against the SVD RCC block — firmware must not invent a USBENR bit.
///
/// Descriptor-table access: silicon keeps the table *in* PMA at the
/// BTABLE-programmed offset; firmware reaches it through the PMA window.
/// This model exposes PMA in the MMIO window at USB+0x100..0x300 (512 B,
/// inside the SVD 0x800 block and clear of the register window) and also
/// aliases the SVD's flattened descriptor offsets (0x52..0x8F at
/// BTABLE=0) onto `PMA[bt_off + (off-0x50)]`. Real MMIO at 0x50 (BTABLE),
/// 0x54 (LPMCSR) and 0x58 (BCDR) wins over the alias — so ADDR0_TX/
/// ADDR0_RX are reachable only through the PMA window, exactly like
/// silicon (the SVD flattening overlaps them with BTABLE/LPMCSR).
/// Firmware in `firmware/usb_wb_test/` uses the PMA window exclusively.
///
/// Harness pattern mirrors `usb.rs` (whole-blob ready slots): IN
/// captures synchronously when firmware raises STAT_TX=VALID (rising
/// edge), `take_in` completes the wire transfer (DTOG_TX flip + CTR_TX);
/// OUT/SETUP bytes land in PMA at the programmed RX buffer with
/// COUNT_RX updated, CTR_RX + DTOG_RX flip. Unarmed (non-VALID,
/// non-STALL) RX drops the packet silently (silicon NAK); SETUP is
/// accepted regardless of STAT_RX except STALL (silicon SETUP override).
pub const USB_WB_BASE: u32 = 0x4000_6800;
pub const USB_WB_HP_IRQ: i32 = 19;
pub const USB_WB_LP_IRQ: i32 = 20;

const N_EPS: usize = 8;
const PMA_SIZE: usize = 512;
const PMA_MMIO_OFF: u32 = 0x100;
/// 1 ms frame in virtual instructions (64 MHz nominal / 1 kHz). Frame
/// counting is a firmware-visible counter only (FNR.FN); exact wall
/// pacing is unobservable without a bus analyser.
const FRAME_INST: u64 = 64_000;

// STAT_TX/STAT_RX encodings.
const STAT_DISABLED: u8 = 0;
const STAT_STALL: u8 = 1;
const STAT_NAK: u8 = 2;
const STAT_VALID: u8 = 3;
// EP_TYPE encodings.
const EP_BULK: u8 = 0;
const EP_CONTROL: u8 = 1;

#[derive(Default, Clone)]
struct EpWb {
    ea: u8,
    ep_type: u8,
    ep_kind: bool,
    dtog_tx: bool,
    dtog_rx: bool,
    stat_tx: u8,
    stat_rx: u8,
    ctr_tx: bool,
    ctr_rx: bool,
    setup: bool,
}

pub struct UsbWb {
    /// NVIC lines (defaults USB_WB_HP/LP = 19/20, the WB55 AND G474
    /// USB_FS_device seats per both SVDs; mod.rs overrides from the
    /// SVD's own interrupt values so a future map with different seats
    /// pends the right vector). The G474 WKUP line (42) has no model
    /// source — wakeup-from-suspend is not modeled (documented).
    hp_irq: i32,
    lp_irq: i32,
    /// PMA MMIO window offset from the slot base. WB55/G474 silicon
    /// puts packet RAM at +0x100 inside the register block; F0/F1/F3
    /// silicon (USB @0x40005C00) puts it in the SEPARATE 512 B block
    /// at +0x400 (0x40006000) — mod.rs flips this per SVD base.
    pma_off: u32,
    cntr: u16,
    /// SW-clearable ISTR bits (L1REQ/ESOF/SOF/RESET/SUSP/WKUP/ERR/PMAOVR).
    istr_bits: u16,
    ep_id: u8,
    dir_rx: bool,
    enumerated: bool,
    sof_last: u64,
    fn_num: u16,
    daddr: u16,
    btable: u16,
    lpmcsr: u16,
    bcdr: u16,
    ep: [EpWb; N_EPS],
    pma: [u8; PMA_SIZE],
    in_ready: [Option<Vec<u8>>; N_EPS],
    in_stall: [bool; N_EPS],
    out_stall: [bool; N_EPS],
}

impl Default for UsbWb {
    fn default() -> Self {
        let mut u = Self {
            hp_irq: USB_WB_HP_IRQ,
            lp_irq: USB_WB_LP_IRQ,
            pma_off: PMA_MMIO_OFF,
            cntr: 0,
            istr_bits: 0,
            ep_id: 0,
            dir_rx: false,
            enumerated: false,
            sof_last: 0,
            fn_num: 0,
            daddr: 0,
            btable: 0,
            lpmcsr: 0,
            bcdr: 0,
            ep: Default::default(),
            pma: [0; PMA_SIZE],
            in_ready: Default::default(),
            in_stall: [false; N_EPS],
            out_stall: [false; N_EPS],
        };
        u.ep_reset_values();
        u
    }
}

impl UsbWb {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // "USB" = WB55 block; "USB_FS_device" = G474 block — same core,
        // same seats (EP0R@0/CNTR@0x40/ISTR@0x44/FNR@0x48/DADDR@0x4C/
        // BTABLE@0x50 + PMA window), claimed at the SVD base with the
        // PMA span (mod.rs sizes the slot; the G474 SVD block ends at
        // +0x54 but firmware reaches PMA through the same +0x100 window).
        if name == "USB" || name == "USB_FS_device" || name == "USB_FS" {
            Some(Box::new(Self::default()))
        } else {
            None
        }
    }

    /// SVD interrupt-value override (mod.rs from_svd).
    pub fn set_irqs(&mut self, hp: i32, lp: i32) {
        self.hp_irq = hp;
        self.lp_irq = lp;
    }

    /// Silicon PMA window offset flip (mod.rs from_svd, base-keyed:
    /// 0x40005C00 -> +0x400 separate block; WB/G474 keep +0x100).
    pub fn set_pma_off(&mut self, off: u32) {
        self.pma_off = off;
    }

    pub fn pma_off(&self) -> u32 { self.pma_off }

    pub fn irqs(&self) -> (i32, i32) { (self.hp_irq, self.lp_irq) }

    fn ep_reset_values(&mut self) {
        for (n, e) in self.ep.iter_mut().enumerate() {
            e.ea = 0;
            e.ep_type = if n == 0 { EP_CONTROL } else { EP_BULK };
            e.ep_kind = false;
            e.dtog_tx = false;
            e.dtog_rx = false;
            e.ctr_tx = false;
            e.ctr_rx = false;
            e.setup = false;
            e.stat_tx = if n == 0 { STAT_NAK } else { STAT_DISABLED };
            e.stat_rx = if n == 0 { STAT_VALID } else { STAT_DISABLED };
        }
    }

    /// BTABLE-programmed descriptor-table PMA offset (bits 15:3).
    fn bt_off(&self) -> usize {
        ((self.btable & 0xFFF8) as usize) % PMA_SIZE
    }

    fn pma16(&self, off: usize) -> u16 {
        let o = off % PMA_SIZE;
        let o2 = (o + 1) % PMA_SIZE;
        (self.pma[o] as u16) | ((self.pma[o2] as u16) << 8)
    }

    fn set_pma16(&mut self, off: usize, v: u16) {
        let o = off % PMA_SIZE;
        let o2 = (o + 1) % PMA_SIZE;
        self.pma[o] = (v & 0xFF) as u8;
        self.pma[o2] = ((v >> 8) & 0xFF) as u8;
    }

    /// Descriptor halfwords for EP `ep`: fields 0=ADDR_TX, 1=COUNT_TX,
    /// 2=ADDR_RX, 3=COUNT_RX at `bt_off + ep*8 + field*2` in PMA.
    fn desc(&self, ep: usize, field: usize) -> u16 {
        self.pma16(self.bt_off() + ep * 8 + field * 2)
    }

    fn set_desc_count_rx(&mut self, ep: usize, payload_len: u16) {
        let off = self.bt_off() + ep * 8 + 6;
        let cur = self.pma16(off);
        // COUNT_RX[9:0] is HW-owned; NUM_BLOCK/BL_SIZE stay as programmed.
        self.set_pma16(off, (cur & 0xFC00) | (payload_len & 0x3FF));
    }

    fn buf_offset(&self, ep: usize, tx: bool) -> usize {
        let hw = self.desc(ep, if tx { 0 } else { 2 });
        ((hw & 0xFFFE) as usize) % PMA_SIZE
    }

    /// RX buffer capacity from COUNT_RX NUM_BLOCK/BL_SIZE (RM0450):
    /// BL_SIZE=0 -> NUM_BLOCK*2 bytes (NUM_BLOCK=0 means 62 bytes),
    /// BL_SIZE=1 -> NUM_BLOCK*32+32 bytes. Unprogrammed (0) accepts the
    /// whole packet clamped to the PMA end (documented leniency).
    fn rx_capacity(&self, ep: usize) -> usize {
        let c = self.desc(ep, 3);
        let bl = (c >> 15) & 1;
        let num = ((c >> 10) & 0x1F) as usize;
        if bl == 1 {
            num * 32 + 32
        } else if num == 0 {
            PMA_SIZE
        } else {
            num * 2
        }
    }

    fn istr(&self) -> u16 {
        let mut v = self.istr_bits & 0x7F80;
        v |= (self.ep_id as u16) & 0xF;
        if self.dir_rx {
            v |= 1 << 4;
        }
        // CTR (bit 15) reads as "a CTR event is latched" — set whenever
        // any endpoint CTR bit is pending (silicon holds it until the
        // endpoint bit clears).
        if self.ep.iter().any(|e| e.ctr_tx || e.ctr_rx) {
            v |= 1 << 15;
        }
        v
    }

    fn fnr(&self) -> u16 {
        // FN[10:0] | LSOF=0 | LCK=0 | RXDM=0 | RXDP=1 (idle bus).
        (self.fn_num & 0x7FF) | (1 << 15)
    }

    fn epr(&self, ep: usize) -> u16 {
        let e = &self.ep[ep];
        ((e.ea & 0xF) as u16)
            | (((e.stat_tx & 3) as u16) << 4)
            | ((e.dtog_tx as u16) << 6)
            | ((e.ctr_tx as u16) << 7)
            | ((e.ep_kind as u16) << 8)
            | (((e.ep_type & 3) as u16) << 9)
            | ((e.setup as u16) << 11)
            | (((e.stat_rx & 3) as u16) << 12)
            | ((e.dtog_rx as u16) << 14)
            | ((e.ctr_rx as u16) << 15)
    }

    /// Level IRQ evaluate (usb.rs pattern: set-only; the NVIC pending
    /// bit clears via the guest ISR ICPR or the next bus reset).
    fn update_irq(&self, sys: &System) {
        let i = self.istr_bits;
        let c = self.cntr;
        let ctr_live = self.ep.iter().any(|e| e.ctr_tx || e.ctr_rx);
        // HP = endpoint-dedicated line: CTR on isochronous or
        // double-buffered-bulk endpoints, independent of CTRM (RM0440
        // §45 USB_ISTR; rsemu usbfs `irq_hp_asserted`). The generic CTR
        // (CTRM-gated) rides LP below for every endpoint, EP0 included —
        // routing EP0 CTR only to HP deadlocked BF-on-G474, which enables
        // only USB_LP (fwhunt11 lane-A7 census: ISPR19 pended, ISER19=0).
        let hp_ctr = self.ep.iter().any(|e| {
            (e.ctr_tx || e.ctr_rx)
                && (e.ep_type == 2 || (e.ep_type == 0 && e.ep_kind))
        });
        let hp = hp_ctr
            || (i & (1 << 10) != 0 && c & (1 << 10) != 0)
            || (i & (1 << 9) != 0 && c & (1 << 9) != 0)
            || (i & (1 << 8) != 0 && c & (1 << 8) != 0);
        if hp {
            sys.p.nvic.borrow_mut().set_intr_pending(self.hp_irq);
        }
        let lp = (ctr_live && c & (1 << 15) != 0)
            || (i & (1 << 11) != 0 && c & (1 << 11) != 0)
            || (i & (1 << 12) != 0 && c & (1 << 12) != 0)
            || (i & (1 << 13) != 0 && c & (1 << 13) != 0)
            || (i & (1 << 14) != 0 && c & (1 << 14) != 0)
            || (i & (1 << 7) != 0 && c & (1 << 7) != 0);
        if lp {
            sys.p.nvic.borrow_mut().set_intr_pending(self.lp_irq);
        }
    }

    /// IN capture at the STAT_TX -> VALID rising edge (whole blob from
    /// PMA at ADDR_TX, COUNT_TX bytes; ZLP = empty blob).
    fn capture_in(&mut self, ep: usize) {
        let off = self.buf_offset(ep, true);
        let n = (self.desc(ep, 1) & 0x3FF) as usize;
        let n = n.min(PMA_SIZE - off);
        self.in_ready[ep] = Some(self.pma[off..off + n].to_vec());
    }

    /// Shared reset. `fres` = CNTR.FRES (full peripheral reset: CNTR
    /// masks cleared); bus reset preserves CNTR/BTABLE/LPMCSR/BCDR and
    /// PMA contents (silicon does not clear packet RAM on bus reset).
    /// Both latch ISTR.RESET and clear DADDR (RM0450).
    fn reset_session(&mut self, sys: &System, fres: bool) {
        if fres {
            self.cntr = 0;
            self.btable = 0;
            self.lpmcsr = 0;
            self.bcdr = 0;
            self.pma = [0; PMA_SIZE];
        }
        self.daddr = 0;
        self.fn_num = 0;
        self.enumerated = false;
        self.ep_id = 0;
        self.dir_rx = false;
        self.istr_bits = 1 << 10; // RESET
        self.ep_reset_values();
        self.in_ready = Default::default();
        self.in_stall = [false; N_EPS];
        self.out_stall = [false; N_EPS];
        sys.p.nvic.borrow_mut().clear_pending(self.hp_irq);
        sys.p.nvic.borrow_mut().clear_pending(self.lp_irq);
        self.update_irq(sys);
    }

    // ---- harness API (played by the node probe, mirrors usb.rs) ----

    /// Harness bus reset: fresh session, ISTR.RESET latched.
    pub fn host_reset(&mut self, sys: &System) {
        self.reset_session(sys, false);
    }

    /// Harness enumeration-done: frame counter starts (FNR ticks);
    /// EP0 SETUP flow itself needs no gate (silicon enumerates purely
    /// through control transfers).
    pub fn host_enumerated(&mut self, sys: &System) {
        self.enumerated = true;
        self.sof_last = crate::system::instruction_count();
        self.update_irq(sys);
    }

    /// Inject an 8-byte SETUP packet to EP0 (always accepted unless
    /// EP0 RX is stalled — the silicon SETUP override).
    pub fn inject_setup(&mut self, sys: &System, data: &[u8]) {
        if self.ep[0].stat_rx == STAT_STALL {
            self.out_stall[0] = true;
            return;
        }
        let off = self.buf_offset(0, false);
        let n = data.len().min(8).min(self.rx_capacity(0)).min(PMA_SIZE - off);
        self.pma[off..off + n].copy_from_slice(&data[..n]);
        self.set_desc_count_rx(0, n as u16);
        self.ep[0].setup = true;
        self.ep[0].ctr_rx = true;
        self.ep[0].dtog_rx = !self.ep[0].dtog_rx;
        self.ep_id = 0;
        self.dir_rx = true;
        self.update_irq(sys);
    }

    /// Inject an OUT packet (bulk/control data stage). STALLed RX
    /// answers STALL (nothing moves); non-VALID RX NAK-drops silently.
    pub fn inject_out(&mut self, sys: &System, ep: usize, data: &[u8]) {
        if ep >= N_EPS {
            return;
        }
        if self.ep[ep].stat_rx == STAT_STALL {
            self.out_stall[ep] = true;
            self.update_irq(sys);
            return;
        }
        if self.ep[ep].stat_rx != STAT_VALID {
            return;
        }
        let off = self.buf_offset(ep, false);
        let n = data.len().min(self.rx_capacity(ep)).min(PMA_SIZE - off);
        self.pma[off..off + n].copy_from_slice(&data[..n]);
        self.set_desc_count_rx(ep, n as u16);
        self.ep[ep].ctr_rx = true;
        self.ep[ep].dtog_rx = !self.ep[ep].dtog_rx;
        self.ep_id = ep as u8;
        self.dir_rx = true;
        self.update_irq(sys);
    }

    /// IN status: 0 none, 1 data ready, 2 STALL handshake.
    pub fn in_status(&self, ep: usize) -> u32 {
        if ep >= N_EPS {
            return 0;
        }
        if self.in_stall[ep] || self.out_stall[ep] {
            2
        } else if self.in_ready[ep].is_some() {
            1
        } else {
            0
        }
    }

    /// OUT status: 0 none, 2 STALL handshake.
    pub fn out_status(&self, ep: usize) -> u32 {
        if ep >= N_EPS {
            return 0;
        }
        if self.out_stall[ep] { 2 } else { 0 }
    }

    /// Drain a completed IN blob and complete the wire transfer:
    /// DTOG_TX flip + CTR_TX (ISTR CTR, DIR=IN), and hardware
    /// auto-disarms STAT_TX to NAK (RM0091 EPnR — software re-arms
    /// VALID for the next packet; HAL's toggle-delta arm math reads
    /// the register, so a stale VALID would make the re-arm a no-op).
    /// Empty when nothing is pending (check `in_status` first to
    /// tell a ZLP apart).
    pub fn take_in(&mut self, sys: &System, ep: usize) -> Vec<u8> {
        if ep >= N_EPS {
            return Vec::new();
        }
        let Some(blob) = self.in_ready[ep].take() else {
            return Vec::new();
        };
        self.ep[ep].dtog_tx = !self.ep[ep].dtog_tx;
        self.ep[ep].ctr_tx = true;
        self.ep[ep].stat_tx = STAT_NAK;
        self.ep_id = ep as u8;
        self.dir_rx = false;
        self.update_irq(sys);
        blob
    }

    // ---- 16-bit register accessors (bus layer packs two per word) ----

    fn read16(&self, off: u32) -> u16 {
        match off {
            0x00..=0x1C => {
                let ep = ((off & 0x1C) >> 2) as usize;
                if off & 3 == 0 {
                    self.epr(ep)
                } else {
                    0
                }
            }
            0x40 => self.cntr,
            0x44 => self.istr(),
            0x48 => self.fnr(),
            0x4C => self.daddr,
            0x50 => self.btable,
            0x54 => self.lpmcsr,
            0x58 => self.bcdr,
            // SVD descriptor alias window (BTABLE=0 flattening).
            0x52..=0x8E => self.pma16(self.bt_off() + (off as usize - 0x50)),
            o if o >= self.pma_off && o < self.pma_off + PMA_SIZE as u32 => {
                self.pma16((o - self.pma_off) as usize)
            }
            _ => 0,
        }
    }

    fn write16(&mut self, sys: &System, off: u32, v: u16) {
        match off {
            0x00..=0x1C => {
                let ep = ((off & 0x1C) >> 2) as usize;
                if off & 3 == 0 {
                    self.write_epr(sys, ep, v);
                }
            }
            0x40 => {
                // CNTR: FRES self-clears via the reset; masks/config store.
                let fres = v & 1 != 0;
                self.cntr = v & !1u16;
                if fres {
                    // Full reset clears CNTR (incl. the value just
                    // stored) — silicon FRES resets the whole block.
                    self.reset_session(sys, true);
                } else {
                    self.update_irq(sys);
                }
            }
            0x44 => {
                // ISTR SW-clearable bits: write-0 clears, write-1 keeps.
                // (EP_ID/DIR/CTR are HW-owned; writes to them ignored.)
                self.istr_bits &= v | !0x7F80u16;
                self.update_irq(sys);
            }
            0x4C => {
                self.daddr = v;
            }
            0x50 => {
                self.btable = v & 0xFFF8;
            }
            0x54 => {
                self.lpmcsr = v;
            }
            0x58 => {
                // BCDR: SW-owned bits store; status bits are RO (read 0
                // here — no charger attached in the harness world).
                self.bcdr = v & 0x800F;
            }
            0x52..=0x8E => {
                let idx = self.bt_off() + (off as usize - 0x50);
                self.set_pma16(idx, v);
            }
            o if o >= self.pma_off && o < self.pma_off + PMA_SIZE as u32 => {
                self.set_pma16((o - self.pma_off) as usize, v);
            }
            _ => {}
        }
    }

    fn write_epr(&mut self, sys: &System, ep: usize, v: u16) {
        let e = &mut self.ep[ep];
        let prev_tx = e.stat_tx;
        let prev_rx = e.stat_rx;
        e.ea = (v & 0xF) as u8;
        e.ep_kind = (v >> 8) & 1 != 0;
        e.ep_type = ((v >> 9) & 3) as u8;
        // STAT_TX/STAT_RX: toggle encoding — new = old XOR written
        // (writing 00 keeps; to SET a value write old^desired).
        e.stat_tx ^= ((v >> 4) & 3) as u8;
        e.stat_rx ^= ((v >> 12) & 3) as u8;
        // DTOG bits: plain storage (writing the opposite toggles).
        e.dtog_tx = (v >> 6) & 1 != 0;
        e.dtog_rx = (v >> 14) & 1 != 0;
        // CTR/SETUP: write-0 clears, write-1 keeps. Clearing CTR_RX
        // also clears SETUP in hardware (RM0091 EPRnR) — STM32 HAL
        // relies on the coupling (PCD_CLEAR_RX_EP_CTR preserves the
        // read-back SETUP bit in its write value).
        if v & (1 << 7) == 0 {
            e.ctr_tx = false;
        }
        if v & (1 << 15) == 0 {
            e.ctr_rx = false;
            e.setup = false;
        }
        if v & (1 << 11) == 0 {
            e.setup = false;
        }
        let now_tx = e.stat_tx;
        let now_rx = e.stat_rx;
        // Rising VALID on TX captures the IN blob from PMA.
        if now_tx == STAT_VALID && prev_tx != STAT_VALID {
            self.capture_in(ep);
        }
        if now_tx == STAT_STALL {
            self.in_stall[ep] = true;
            self.in_ready[ep] = None;
        } else if prev_tx == STAT_STALL {
            self.in_stall[ep] = false;
        }
        if now_rx == STAT_STALL {
            self.out_stall[ep] = true;
        } else if prev_rx == STAT_STALL {
            self.out_stall[ep] = false;
        }
        self.update_irq(sys);
    }
}

impl Peripheral for UsbWb {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn tick(&mut self, sys: &System) {
        // Frame counter (FNR.FN) while enumerated and powered: each
        // 1 ms frame latches ISTR.SOF. Cheap branch otherwise.
        if !self.enumerated || self.cntr & (1 << 1) != 0 || self.cntr & (1 << 3) != 0 {
            self.sof_last = crate::system::instruction_count();
            return;
        }
        let now = crate::system::instruction_count();
        let mut el = now.saturating_sub(self.sof_last);
        if el < FRAME_INST {
            return;
        }
        let mut fired = false;
        while el >= FRAME_INST {
            el -= FRAME_INST;
            self.sof_last += FRAME_INST;
            self.fn_num = (self.fn_num + 1) & 0x7FF;
            self.istr_bits |= 1 << 9; // SOF
            fired = true;
        }
        if fired {
            self.update_irq(sys);
        }
    }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        // `offset` is word-aligned by the bus layer; pack the two
        // halfwords (lo at `offset`, hi at `offset+2`).
        (self.read16(offset) as u32) | ((self.read16(offset + 2) as u32) << 16)
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        let lo = (value & 0xFFFF) as u16;
        let hi = ((value >> 16) & 0xFFFF) as u16;
        self.write16(sys, offset, lo);
        self.write16(sys, offset + 2, hi);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wb() -> (std::rc::Rc<System>, Box<UsbWb>) {
        let sys = crate::system::test_dummy_system();
        (sys, Box::new(UsbWb::default()))
    }

    fn w16(u: &mut UsbWb, sys: &System, off: u32, v: u16) {
        // Bus-layer shape: word RMW preserving the neighbour halfword.
        let shift = (off & 2) * 8;
        let word = u.read(sys, off & !3);
        let merged = (word & !(0xFFFFu32 << shift)) | ((v as u32) << shift);
        u.write(sys, off & !3, merged);
    }

    fn r16(u: &mut UsbWb, sys: &System, off: u32) -> u16 {
        let word = u.read(sys, off & !3);
        ((word >> ((off & 2) * 8)) & 0xFFFF) as u16
    }

    /// Program EP0 descriptors + EPR (CONTROL, RX VALID, TX NAK) via the
    /// PMA window, BTABLE=0 — the firmware init sequence.
    fn init_ep0(u: &mut UsbWb, sys: &System) {
        w16(u, sys, 0x50, 0); // BTABLE = 0
        // EP0 TX buf @PMA 0x80, RX buf @PMA 0x40 (ADDR = off>>1 in bits15:1).
        w16(u, sys, PMA_MMIO_OFF + 0x00, (0x80 >> 1) << 1); // ADDR0_TX
        w16(u, sys, PMA_MMIO_OFF + 0x04, (0x40 >> 1) << 1); // ADDR0_RX
        w16(u, sys, PMA_MMIO_OFF + 0x06, 0); // COUNT0_RX prog (NUM_BLOCK=0)
        // EPR0: TYPE=CONTROL(01). STAT fields must be written 0 to
        // preserve (toggle encoding: written value XORs) — writing back
        // the read value would flip NAK->DISABLED. Reset already leaves
        // EP0 RX=VALID/TX=NAK.
        let cur = r16(u, sys, 0x00);
        w16(u, sys, 0x00, (cur & !(3 << 9) & !(3 << 4) & !(3 << 12)) | (1 << 9));
    }

    #[test]
    fn f0_pma_window_flips_to_0x400() {
        let (sys, mut u) = wb();
        // Default (WB55/G474): PMA16 at +0x100 round-trips.
        w16(&mut u, &sys, PMA_MMIO_OFF, 0xABCD);
        assert_eq!(r16(&mut u, &sys, PMA_MMIO_OFF), 0xABCD, "WB PMA window at +0x100");
        // F0 flip: window moves to +0x400; +0x100 reads 0.
        u.set_pma_off(0x400);
        assert_eq!(u.pma_off(), 0x400);
        assert_eq!(r16(&mut u, &sys, PMA_MMIO_OFF), 0, "old window vacated");
        w16(&mut u, &sys, 0x400, 0x1234);
        assert_eq!(r16(&mut u, &sys, 0x400), 0x1234, "F0 PMA window at +0x400");
        // Descriptor addressing follows the flip (BTABLE=0 layout).
        w16(&mut u, &sys, 0x400 + 0x02, 7); // COUNT0_TX
        assert_eq!(u.desc(0, 1), 7, "descriptor read sees flipped PMA");
    }

    #[test]
    fn reset_values_and_fres() {
        let (sys, mut u) = wb();
        assert_eq!(r16(&mut u, &sys, 0x40), 0, "CNTR reset");
        assert_eq!(r16(&mut u, &sys, 0x44), 0, "ISTR reset (no RESET until FRES/bus)");
        assert_eq!(r16(&mut u, &sys, 0x4C), 0, "DADDR reset");
        assert_eq!(r16(&mut u, &sys, 0x50), 0, "BTABLE reset");
        assert_eq!(r16(&mut u, &sys, 0x48), 1 << 15, "FNR reset (RXDP idle)");
        let e0 = r16(&mut u, &sys, 0x00);
        assert_eq!((e0 >> 4) & 3, STAT_NAK as u16, "EP0 STAT_TX reset NAK");
        assert_eq!((e0 >> 12) & 3, STAT_VALID as u16, "EP0 STAT_RX reset VALID");
        assert_eq!((e0 >> 9) & 3, EP_CONTROL as u16, "EP0 TYPE reset CONTROL");
        // FRES: self-clears, latches ISTR.RESET, clears DADDR.
        w16(&mut u, &sys, 0x4C, 0x85); // ADD=5|EF
        w16(&mut u, &sys, 0x40, 1); // CNTR.FRES
        assert_eq!(r16(&mut u, &sys, 0x40) & 1, 0, "FRES self-clears");
        assert_ne!(r16(&mut u, &sys, 0x44) & (1 << 10), 0, "ISTR.RESET set");
        assert_eq!(r16(&mut u, &sys, 0x4C), 0, "DADDR cleared by reset");
        // SW clears RESET by writing 0.
        let cur = r16(&mut u, &sys, 0x44);
        w16(&mut u, &sys, 0x44, cur & !(1 << 10));
        assert_eq!(r16(&mut u, &sys, 0x44) & (1 << 10), 0, "ISTR.RESET SW-cleared");
    }

    #[test]
    fn setup_sets_ctr_rx_and_flips_dtog() {
        let (sys, mut u) = wb();
        init_ep0(&mut u, &sys);
        // CTRM on (CNTR bit15).
        w16(&mut u, &sys, 0x40, 1 << 15);
        let dtog0 = (r16(&mut u, &sys, 0x00) >> 14) & 1;
        u.inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00]);
        let e0 = r16(&mut u, &sys, 0x00);
        assert_ne!(e0 & (1 << 15), 0, "CTR_RX set");
        assert_ne!(e0 & (1 << 11), 0, "SETUP set");
        assert_eq!((e0 >> 14) & 1, dtog0 ^ 1, "DTOG_RX flipped");
        assert_eq!(r16(&mut u, &sys, PMA_MMIO_OFF + 0x06) & 0x3FF, 8, "COUNT0_RX=8");
        assert_eq!(r16(&mut u, &sys, PMA_MMIO_OFF + 0x40), 0x0680, "SETUP bytes in PMA");
        let istr = r16(&mut u, &sys, 0x44);
        assert_ne!(istr & (1 << 15), 0, "ISTR.CTR set");
        assert_eq!(istr & 0xF, 0, "ISTR.EP_ID=0");
        assert_ne!(istr & (1 << 4), 0, "ISTR.DIR=RX(OUT)");
        // Generic CTR rides LP (CTRM-gated); EP0 control is not a
        // priority-class endpoint, so HP stays clear (see
        // ctr_routing_ep0_to_lp_priority_eps_also_hp).
        assert!(sys.p.nvic.borrow().irq_pending(USB_WB_LP_IRQ), "LP pended (CTRM)");
        assert!(!sys.p.nvic.borrow().irq_pending(USB_WB_HP_IRQ), "EP0 control CTR does not pend HP");
    }

    #[test]
    fn ctr_routing_ep0_to_lp_priority_eps_also_hp() {
        // Silicon (RM0440 §45 USB_ISTR + rsemu usbfs law): the generic
        // CTR interrupt rides LP (USB_LP, CTRM-gated) for every endpoint;
        // HP (USB_HP) is the endpoint-dedicated line for isochronous /
        // double-buffered-bulk endpoints only, independent of CTRM.
        // BF-on-G474 enables only USB_LP for EP0 SETUP — routing EP0 CTR
        // to HP left its handler dead (fwhunt11 lane-A7 census).
        let (sys, mut u) = wb();
        init_ep0(&mut u, &sys);
        w16(&mut u, &sys, 0x40, 1 << 15); // CTRM
        u.inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00]);
        assert!(sys.p.nvic.borrow().irq_pending(USB_WB_LP_IRQ), "EP0 SETUP CTR pends LP");
        assert!(!sys.p.nvic.borrow().irq_pending(USB_WB_HP_IRQ), "EP0 control CTR does not pend HP");
        // Priority endpoint (isochronous EP1) CTR: HP too (CTRM-independent).
        sys.p.nvic.borrow_mut().clear_pending(USB_WB_LP_IRQ);
        u.ep[0].ctr_rx = false;
        u.ep[1].ep_type = 2; // ISO
        u.ep[1].ctr_rx = true;
        u.update_irq(&sys);
        assert!(sys.p.nvic.borrow().irq_pending(USB_WB_HP_IRQ), "ISO EP CTR pends HP");
        // Double-buffered bulk EP2 CTR_TX: HP as well.
        sys.p.nvic.borrow_mut().clear_pending(USB_WB_HP_IRQ);
        u.ep[1].ctr_rx = false;
        u.ep[2].ep_type = 0; // BULK
        u.ep[2].ep_kind = true; // DBL_BUF
        u.ep[2].ctr_tx = true;
        u.update_irq(&sys);
        assert!(sys.p.nvic.borrow().irq_pending(USB_WB_HP_IRQ), "DBL-bulk EP CTR_TX pends HP");
        // Single bulk EP3 CTR_TX: LP only (generic CTR), no HP.
        sys.p.nvic.borrow_mut().clear_pending(USB_WB_HP_IRQ);
        sys.p.nvic.borrow_mut().clear_pending(USB_WB_LP_IRQ);
        u.ep[2].ctr_tx = false;
        u.ep[3].ep_type = 0;
        u.ep[3].ep_kind = false;
        u.ep[3].ctr_tx = true;
        u.update_irq(&sys);
        assert!(sys.p.nvic.borrow().irq_pending(USB_WB_LP_IRQ), "single-bulk CTR_TX pends LP (CTRM)");
        assert!(!sys.p.nvic.borrow().irq_pending(USB_WB_HP_IRQ), "single-bulk CTR does not pend HP");
    }

    #[test]
    fn setup_clears_with_ctr_rx_clear() {
        // Silicon (RM0091/RM0450 EPRnR): the SETUP flag is cleared by
        // hardware together with CTR_RX. STM32 HAL relies on this —
        // PCD_CLEAR_RX_EP_CTR writes back the read EPR with bit15=0
        // and bit11 preserved (USB_EPREG_MASK includes SETUP), and no
        // HAL path ever writes bit11=0 explicitly. Zephyr F072
        // cdc_acm (HAL PCD) otherwise re-reads every later CTR_RX
        // (e.g. the control-read status ZLP) as a fresh SETUP.
        let (sys, mut u) = wb();
        init_ep0(&mut u, &sys);
        w16(&mut u, &sys, 0x40, 1 << 15);
        u.inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00]);
        let e0 = r16(&mut u, &sys, 0x00);
        assert_ne!(e0 & (1 << 15), 0, "CTR_RX set");
        assert_ne!(e0 & (1 << 11), 0, "SETUP set");
        // HAL PCD_CLEAR_RX_EP_CTR shape: bit15=0, bit11 preserved, bit7=1.
        let cur = r16(&mut u, &sys, 0x00);
        w16(&mut u, &sys, 0x00, (cur & 0x7FFF) | (1 << 7));
        let e1 = r16(&mut u, &sys, 0x00);
        assert_eq!(e1 & (1 << 15), 0, "CTR_RX cleared by write-0");
        assert_eq!(e1 & (1 << 11), 0, "SETUP cleared with CTR_RX (HW coupling)");
    }

    #[test]
    fn in_stage_delivers_blob_and_sets_ctr_tx_on_take() {
        let (sys, mut u) = wb();
        init_ep0(&mut u, &sys);
        w16(&mut u, &sys, 0x40, 1 << 15);
        // Fill EP0 TX buffer (PMA 0x80) with "WB!!", COUNT_TX=4.
        w16(&mut u, &sys, PMA_MMIO_OFF + 0x80, 0x2121); // '!!' LE? bytes 'W','B'
        w16(&mut u, &sys, PMA_MMIO_OFF + 0x82, 0x2121);
        w16(&mut u, &sys, PMA_MMIO_OFF + 0x02, 4); // COUNT0_TX
        // Raise STAT_TX to VALID via toggle delta (NAK(10)^VALID(11)=01).
        let cur = r16(&mut u, &sys, 0x00);
        w16(&mut u, &sys, 0x00, (cur & !(3 << 4)) | (1 << 4));
        assert_eq!(u.in_status(0), 1, "IN ready at VALID edge");
        let dtog0 = (r16(&mut u, &sys, 0x00) >> 6) & 1;
        let blob = u.take_in(&sys, 0);
        assert_eq!(blob, vec![0x21, 0x21, 0x21, 0x21], "blob from PMA");
        let e0 = r16(&mut u, &sys, 0x00);
        assert_ne!(e0 & (1 << 7), 0, "CTR_TX set on take");
        assert_eq!((e0 >> 6) & 1, dtog0 ^ 1, "DTOG_TX flipped on take");
        assert_eq!(u.in_status(0), 0, "drained");
        assert_eq!(r16(&mut u, &sys, 0x44) & (1 << 4), 0, "ISTR.DIR=TX(IN)");
    }

    #[test]
    fn take_in_disarms_tx_to_nak() {
        // Silicon auto-NAKs STAT_TX on IN completion; HAL re-arms by
        // toggling from the register read, so a stale VALID would
        // turn the re-arm into a delta-0 no-op (Zephyr F072 cdc_acm
        // cfg-descriptor stage hung exactly there).
        let (sys, mut u) = wb();
        init_ep0(&mut u, &sys);
        w16(&mut u, &sys, 0x40, 1 << 15);
        w16(&mut u, &sys, PMA_MMIO_OFF + 0x02, 4); // COUNT0_TX
        let cur = r16(&mut u, &sys, 0x00);
        w16(&mut u, &sys, 0x00, (cur & !(3 << 4)) | (((cur >> 4) & 3 ^ STAT_VALID as u16) << 4));
        assert_eq!(u.in_status(0), 1, "IN armed");
        let blob = u.take_in(&sys, 0);
        assert_eq!(blob.len(), 4);
        let e0 = r16(&mut u, &sys, 0x00);
        assert_eq!((e0 >> 4) & 3, STAT_NAK as u16, "STAT_TX auto-NAK after IN");
        // HAL-style re-arm from the register read.
        let cur = r16(&mut u, &sys, 0x00);
        w16(&mut u, &sys, 0x00, (cur & !(3 << 4)) | (((cur >> 4) & 3 ^ STAT_VALID as u16) << 4));
        assert_eq!(u.in_status(0), 1, "re-arm captures again");
        assert_eq!(u.take_in(&sys, 0).len(), 4);
    }

    #[test]
    fn stall_set_clear_via_stat_tx_toggle() {
        let (sys, mut u) = wb();
        init_ep0(&mut u, &sys);
        // NAK(10) -> STALL(01): delta = 10^01 = 11 (write both bits).
        let cur = r16(&mut u, &sys, 0x00);
        w16(&mut u, &sys, 0x00, (cur & !(3 << 4)) | (3 << 4));
        assert_eq!((r16(&mut u, &sys, 0x00) >> 4) & 3, STAT_STALL as u16, "STAT_TX=STALL");
        assert_eq!(u.in_status(0), 2, "harness sees STALL");
        // STALL(01) -> NAK(10): delta = 11 again.
        let cur = r16(&mut u, &sys, 0x00);
        w16(&mut u, &sys, 0x00, (cur & !(3 << 4)) | (3 << 4));
        assert_eq!((r16(&mut u, &sys, 0x00) >> 4) & 3, STAT_NAK as u16, "STAT_TX=NAK");
        assert_eq!(u.in_status(0), 0, "stall cleared");
    }

    #[test]
    fn out_packet_lands_with_count_and_ctr() {
        let (sys, mut u) = wb();
        init_ep0(&mut u, &sys);
        // EP1: EA=1 BULK, STAT_RX VALID (from DISABLED: delta 11), COUNT_RX prog 0.
        w16(&mut u, &sys, PMA_MMIO_OFF + 0x08, (0xC0 >> 1) << 1); // ADDR1_TX unused
        w16(&mut u, &sys, PMA_MMIO_OFF + 0x0C, (0xC0 >> 1) << 1); // ADDR1_RX
        let cur = r16(&mut u, &sys, 0x04);
        w16(&mut u, &sys, 0x04, (cur & !0xF) | 1 | (3 << 12)); // STAT_TX delta 0 = preserve
        assert_eq!((r16(&mut u, &sys, 0x04) >> 12) & 3, STAT_VALID as u16, "STAT_RX VALID");
        u.inject_out(&sys, 1, &[72, 101, 108, 108, 111]);
        let e1 = r16(&mut u, &sys, 0x04);
        assert_ne!(e1 & (1 << 15), 0, "CTR_RX set");
        assert_eq!(r16(&mut u, &sys, PMA_MMIO_OFF + 0x0E) & 0x3FF, 5, "COUNT1_RX=5");
        assert_eq!(r16(&mut u, &sys, PMA_MMIO_OFF + 0xC0), 0x6548, "bytes in PMA (H,e LE)");
        // Unarmed EP2 drops silently (no CTR).
        u.inject_out(&sys, 2, &[1, 2, 3]);
        assert_eq!(r16(&mut u, &sys, 0x08) & (1 << 15), 0, "NAK drop, no CTR");
    }
}
