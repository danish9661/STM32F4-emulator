use crate::system::System;
use std::collections::VecDeque;
use super::Peripheral;

/// USB OTG FS device-mode model (combined 0x50000000 block: global +
/// device + EP regs + PWRCLK + FIFO window to 0x50005000). The same core
/// also serves OTG_HS in FS mode (`UsbHsFs` wrapper at 0x40040000, IRQ 77):
/// the HS controller in FS mode is register-compatible with FS for the
/// device subset this model covers, so the wrapper reuses the core with a
/// different IRQ line and HS-speed ENUMSPD.
/// Minimal host mode (this slice): when firmware sets GUSBCFG FHMOD
/// (bit 29), the same window exposes DWC2 host registers — HCSIZ (0x400,
/// channel count 12), HPRT0 (0x440), HAINT/HAINTMSK (0x520/0x524) and 12
/// channels at 0x500+n*0x20 (HCCHAR/HCINTMSK/HCINT/HCTSIZ/HDMA). With
/// FHMOD=0 every host offset reads 0 and writes are ignored exactly as
/// before (device behavior byte-identical; the device tests are the
/// regression net). Host transfers complete whole-blob like device IN:
/// the harness plays the attached device (`usb_host_attach` /
/// `usb_host_in_data` / `usb_host_take_out` / `usb_host_stall` in lib.rs),
/// IN bytes land in the DFIFO window reads with XFRSIZ residue + PID
/// toggle + XFRC/CHHLT like silicon, OUT bytes are staged from DFIFO
/// writes and drained by the harness. Host DMA (GAHBCFG DMAEN bit 5,
/// RM0090 AHB configuration + DWC2 host-channel DMA law): with DMAEN set,
/// IN completions write the delivered bytes directly to guest RAM at the
/// channel HDMA address and OUT arms pre-stage XFRSIZ bytes from guest
/// RAM at HDMA — HDMA itself is hardware-updated (advances by the bytes
/// moved) exactly like silicon, and DFIFO staging is bypassed. The RAM
/// moves ride staged jobs (`UsbHostDmaJob`, drained by the memory owner
/// in `service_sync_dma` — a peripheral cannot read guest RAM), the
/// AE3-USB/CSI job pattern; register completion (residue/PID toggle/
/// XFRC+CHHLT, HDMA advance) is applied at completion time. DMAEN=0 is
/// the FIFO path above, byte-identical. Absent by design: HNP/SRP,
/// periodic (isochronous/interrupt) scheduling, split transfers, VBUS
/// pulsing. GTZC judging of host-DMA moves is a documented store (the
/// DWC2 HDMA register carries no secure/privilege attribution fields;
/// same class as the AE3/CSI job drains).
///
/// Coverage is the functional subset a polling CDC firmware needs:
/// - Core: GOTGCTL/GOTGINT/GAHBCFG/GUSBCFG/GRSTCTL (CSRST + TX/RX flush,
///   self-clearing) / GINTSTS+GINTMSK (USBRST, ENUMDNE, RXFLVL, NPTXFE,
///   IEPINT, OEPINT; W1C) / GRXSTSP+GRXSTSR (pop/peek) / GRXFSIZ /
///   GNPTXFSIZ+DIEPTXF1-3 / GNPTXSTS / GCCFG / CID(=0).
/// - Device: DCFG/DCTL/DSTS (ENUMSPD set by enum_done) / DIEPMSK+DOEPMSK /
///   DAINT(+MSK, live-computed) / DVBUSDIS+PULSE / DIEPEMPMSK.
/// - Endpoints 0-3 both directions: CTL/INT (XFRC + EPDISD, W1C) /
///   TSIZ / DMA / DTXFSTS (IN, computed from programmed FIFO sizes).
/// - FIFO window 0x50001000+i*0x1000 (ST headers: reads at EP0 pop the
///   RXFIFO, other slots read 0; writes push the addressed TX FIFO).
///
/// Deliberately host-driven (like netsim for ETH): a test harness plays
/// USB host through the `usb_*` exports (reset, enum-done, SETUP/OUT
/// injection, IN take). IN transfers complete synchronously at EPENA
/// (whole-blob semantics: the harness slices by MPSIZ itself); OUT
/// completes on short-packet or when the armed XFRSIZ drains. EP0 needs
/// no arming (always enabled after reset). Everything undecided is
/// lenient (accept, never NAK-drop) and documented at the spot.
/// SOF generation, suspend/resume, VBUS sensing (BSVLD), DMA and GNPINNAK
/// gating for the device subset are modelled as documented above; host
/// mode is the minimal slice after the FHMOD paragraph at the top.
pub const USB_IRQ: i32 = 67; // OTG_FS_IRQn
/// OTG_HS global interrupt (HS controller in FS mode). The HS core shares
/// the FS device register subset; only the IRQ line and the base differ.
pub const USB_HS_IRQ: i32 = 77; // OTG_HS_IRQn
/// HS controller base (SVD OTG_HS_GLOBAL): same 0x5000 window shape as FS.
pub const USB_HS_BASE: u32 = 0x4004_0000;
/// H7 second OTG core base (SVD OTG2_HS_GLOBAL @0x40080000; DFIFO pages at
/// model offsets +0x1000+n*0x1000 like every other DWC2 seat). This is the
/// FS-capable core on STM32H743/H745 (the F4-style seat at 0x50000000 is
/// LTDC silicon there): FS personality (ENUMSPD=FS, 12 Mbit/s ULPI report),
/// IRQ 101 (OTG_FS global, per the H7 SVD interrupt attached to
/// OTG2_HS_GLOBAL).
pub const USB_OTG2_BASE: u32 = 0x4008_0000;
pub const USB_OTG2_IRQ: i32 = 101; // OTG_FS_IRQn (H7 OTG2 global)
/// STM32N657 OTG1 base (SVD peripheral "OTG1" @0x48040000, IRQ 177):
/// DWC2 HS-capable core, same 0x5000 window shape. Claimed in
/// from_svd only when the SVD describes OTG1 (OTG2 pattern).
pub const USB_OTG1_BASE: u32 = 0x4804_0000;
pub const USB_OTG1_IRQ: i32 = 177; // OTG1 global (N6 SVD)
/// Alif Ensemble (STM32N6 / AE3) USB base: no in-tree SVD describes
/// it; the guest reaches it through a runtime pointer
/// (*(0x20000014) in the HP image). IRQ 101 (guest vector index 117).
/// The core itself is the mailbox variant modeled in alif_usb.rs
/// (this const is only its address/IRQ home); claimed span-free in
/// from_svd only, under the svd_has_mhu gate.
pub const USB_AE3_BASE: u32 = 0x4820_C100;
pub const USB_AE3_IRQ: i32 = 101;

const N_EPS: usize = 4;

/// Retention bound per USB byte queue (device RXFIFO staging, per-EP TX
/// data, host channel OUT staging, host IN pending): 64KiB, drop-newest
/// past the cap. Silicon FIFOs are small and backpressure through
/// NPTXFE/XFRSIZ accounting; these queues are drained by the guest or
/// the harness, and an undrained queue (guest DFIFO spam, host injecting
/// faster than the guest reads) must not grow the wasm heap unboundedly.
const USB_QUEUE_CAP: usize = 1 << 16;

/// Host channels modelled (silicon F4 DWC2 host channel count, reported
/// in HCSIZ): channels live at 0x500+n*0x20 for n in 0..N_HC.
const N_HC: usize = 12;

/// HCCHAR bits (RM0090): MPSIZ[10:0] EPNUM[14:11] EPDIR[15] EPTYPE[19:18]
/// CHENA[30] CHDIS[31].
const HC_MPSIZ: u32 = 0x7FF;
const HC_EPDIR: u32 = 1 << 15;
const HC_CHENA: u32 = 1 << 30;
const HC_CHDIS: u32 = 1 << 31;
/// HCINT bits modeled: XFRC[0] CHHLT[1] STALL[3].
const HCI_XFRC: u32 = 1 << 0;
const HCI_CHHLT: u32 = 1 << 1;
const HCI_STALL: u32 = 1 << 3;
/// HCTSIZ fields: XFRSIZ[18:0] PKTCNT[28:19] PID[30:29]
/// (PID: 0=DATA0, 2=DATA1 — flipped per completed packet here).
const HCT_XFRSIZ: u32 = 0x7FFFF;
/// HPRT0 bits modeled: PRTCONN[0] PRTEN[1] PRTENA[3] PRTRST[12]
/// PRTSPD[18:17] (0=HS, 1=FS, 2=LS — harness-set via usb_host_attach).
const HPR_CONN: u32 = 1 << 0;
const HPR_EN: u32 = 1 << 1;
const HPR_ENA: u32 = 1 << 3;
const HPR_RST: u32 = 1 << 12;
/// Port-reset duration in virtual instructions (silicon resets for
/// >=50ms; the model completes after a short tick-count delay like the
/// PHY auto-negotiation timing — firmware polls PRTEN/PRTRST either way).
const HPR_RST_DELAY: u64 = 20_000;

/// GAHBCFG DMAEN (bit 5): enables the core's internal DMA engine — here
/// the host-channel DMA path (HDMA buffer in guest RAM). The device-mode
/// subset keys its byte accounting off the same bit.
const GAHB_DMAEN: u32 = 1 << 5;

/// One staged host-DMA guest-RAM move (see the module header): queued on
/// the system by `UsbFs` at completion/arm time, drained by the memory
/// owner (`service_sync_dma`). `irq` identifies the originating UsbFs
/// instance (FS/HS/OTG2 cores share this model; their IRQ lines differ).
pub struct UsbHostDmaJob {
    pub irq: i32,
    pub kind: UsbHostDmaKind,
}

pub enum UsbHostDmaKind {
    /// IN completion: write the delivered bytes to guest RAM at `addr`
    /// (the channel HDMA snapshot at completion).
    Write { addr: u32, data: Vec<u8> },
    /// OUT arm: pre-stage `len` bytes from guest RAM at `addr` into
    /// channel `ch`'s OUT staging queue (the send itself, and the HDMA
    /// advance by the bytes taken, happen at `host_take_out`).
    ReadStage { ch: usize, addr: u32, len: usize },
}

/// Guest-RAM view the memory owner exposes to host-DMA job drains
/// (FlatMemory in cpu runs; a host buffer in model-only contexts).
pub trait UsbHostMem {
    fn read(&mut self, addr: u32, buf: &mut [u8]) -> bool;
    fn write(&mut self, addr: u32, data: &[u8]) -> bool;
}

/// One host channel's register file. `armed` tracks CHENA between the
/// HCCHAR write that sets it and completion/halt; OUT staging bytes are
/// the guest's DFIFO writes for this channel (drained by the harness).
#[derive(Default, Clone)]
struct UsbHc {
    ch: u32,
    int: u32,
    intmsk: u32,
    tsiz: u32,
    dma: u32,
    armed: bool,
    out_staged: VecDeque<u8>,
}

#[derive(Default, Clone)]
struct UsbEp {
    ctl: u32,
    int: u32,
    tsiz: u32,
    dma: u32,
    /// OUT: bytes still expected this transfer (from DOEPTSIZ writes).
    out_expected: u32,
}

pub struct UsbFs {
    /// IRQ line this instance pends (67 = FS, 77 = HS-in-FS). Set at
    /// construction; the register core is identical.
    irq: i32,
    /// HS-mode instance: ENUMDNE reports HS speed (DSTS ENUMSPD 0b00)
    /// instead of FS (0b11). HS-phy features (ULPI, dedicated FIFO sizes)
    /// are not modeled — the device subset is register-compatible.
    hs: bool,
    /// SOF generation (instruction-count clock): frames tick at 1 kHz while
    /// the device is out of suspend (DSTS SUSPSTS clear) and either RWUSIG
    /// resume signaling or traffic keeps the link alive. `sof_frame`
    /// mirrors DSTS FNSOF; each wrap latches GINTSTS SOF (W1C) when SOFM
    /// is set. Suspended (SUSPSTS set) or unenumerated devices never tick.
    sof_frame: u16,
    sof_last: u64,
    /// VBUS sensing: BSVLD (GOTGCTL bit 19) follows the harness-driven
    /// `vbus_present` (default true — a plugged cable). `usb_set_vbus`
    /// (harness = the cable) drops it: suspend fires, SOF stops, and
    /// session-end is observable in GOTGINT SEDET. Default-present keeps
    /// every existing session green.
    vbus_present: bool,
    /// Internal DMA (buffer-descriptor mode behind GAHBCFG HBSTLEN/DMAEN):
    /// when armed, an IN EPENA moves the TX FIFO bytes straight into the
    /// completed blob WITHOUT a CPU FIFO-window write (same whole-blob
    /// contract, DMAEN-gated), and an OUT completion latches the byte
    /// count into the EP DMA address register (firmware polls it instead
    /// of GRXSTSP). Pure register-file behavior — no guest-memory access
    /// (the core has no DMA window into guest RAM; the driver owns moves).
    /// Gated on GAHBCFG bit 5 (DMAEN); HBSTLEN (bits 3:1) stores only.
    dma_moved_in: [u64; N_EPS],
    dma_moved_out: [u64; N_EPS],
    gotgctl: u32,
    gotgint: u32,
    gahbcfg: u32,
    gusbcfg: u32,
    grstctl: u32,
    gint_sticky: u32, // W1C event bits (USBRST/ENUMDNE/IEPINT/OEPINT...)
    /// Enumerated SESSION state (host_enumerated sets, bus/core reset
    /// clears): SOF generation keys off this, NOT the W1C ENUMDNE
    /// sticky — drivers clear ENUMDNE on entry and silicon SOFs continue.
    enumerated: bool,
    gintmsk: u32,
    rxfifo_depth: u32,
    nptxfifo: u32,      // GNPTXFSIZ / DIEPTXF0 (EP0 TX)
    ptxfifo: [u32; 3],  // DIEPTXF1-3 (EP1-3 TX)
    gccfg: u32,
    dcfg: u32,
    dctl: u32,
    dsts: u32,
    diepmsk: u32,
    doepmsk: u32,
    daintmsk: u32,
    dvbusdis: u32,
    dvbuspulse: u32,
    die_pempmsk: u32,
    pcgcctl: u32,
    in_ep: [UsbEp; N_EPS],
    out_ep: [UsbEp; N_EPS],
    rx_status: VecDeque<u32>, // GRXSTSP queue (POP on read)
    // Parallel to rx_status: ep+1 when this OUT packet's XFRC completion
    // is deferred to the GRXSTSP pop (FIFO mode; see inject_out), else 0.
    rx_xfrc: VecDeque<u8>,
    rx_data: VecDeque<u8>,    // RXFIFO bytes (read via 0x50001000)
    tx_data: [VecDeque<u8>; N_EPS],
    in_ready: [Option<Vec<u8>>; N_EPS], // completed IN blob (empty = ZLP)
    in_stall: [bool; N_EPS],            // STALL handshake pending (IN)
    in_pending: [bool; N_EPS],          // EPENA armed, awaiting FIFO data to reach XFRSIZ
    out_stall: [bool; N_EPS],           // STALL handshake pending (OUT)
    // ---- minimal host mode (FHMOD=1; inert while FHMOD=0) ----
    hc: [UsbHc; N_HC],
    haintmsk: u32,
    /// DFIFO bytes delivered by completed host IN transfers (guest reads
    /// them back through the 0x1000 FIFO window in host mode).
    host_fifo: VecDeque<u8>,
    /// Harness-queued IN answers keyed by USB endpoint address
    /// (bit 7 = IN, bits 3:0 = EPNUM), drained at channel completion.
    host_in_pending: Vec<(u32, VecDeque<u8>)>,
    /// Harness-armed STALLs keyed by endpoint address index
    /// ((addr>>7)&1)*16 + (addr&0xF): [0..16] OUT, [16..32] IN.
    host_stall: [bool; 32],
    /// HPRT0 live state: attach (harness cable) + reset-in-flight.
    hprt_conn: bool,
    hprt_en: bool,
    hprt_speed: u32, // 0=HS 1=FS 2=LS (HPRT PRTSPD encoding)
    hprt_reset_at: Option<u64>,
}

impl Default for UsbFs {
    fn default() -> Self {
        let mut u = Self {
            irq: USB_IRQ,
            hs: false,
            sof_frame: 0,
            sof_last: 0,
            vbus_present: true,
            dma_moved_in: [0; N_EPS],
            dma_moved_out: [0; N_EPS],
            gotgctl: 0,
            gotgint: 0,
            gahbcfg: 0,
            gusbcfg: 0,
            grstctl: 0,
            gint_sticky: 0,
            enumerated: false,
            gintmsk: 0,
            rxfifo_depth: 0,
            nptxfifo: 0,
            ptxfifo: [0; 3],
            gccfg: 0,
            dcfg: 0,
            dctl: 0,
            dsts: 0,
            diepmsk: 0,
            doepmsk: 0,
            daintmsk: 0,
            dvbusdis: 0,
            dvbuspulse: 0,
            die_pempmsk: 0,
            pcgcctl: 0,
            in_ep: Default::default(),
            out_ep: Default::default(),
            rx_status: VecDeque::new(),
            rx_xfrc: VecDeque::new(),
            rx_data: VecDeque::new(),
            tx_data: Default::default(),
            in_ready: Default::default(),
            in_stall: [false; N_EPS],
            in_pending: [false; N_EPS],
            out_stall: [false; N_EPS],
            hc: Default::default(),
            haintmsk: 0,
            host_fifo: VecDeque::new(),
            host_in_pending: Vec::new(),
            host_stall: [false; 32],
            hprt_conn: false,
            hprt_en: false,
            hprt_speed: 1, // FS until the harness attaches otherwise
            hprt_reset_at: None,
        };
        // EP0 is active out of reset (USBACTEP); MPSIZ field 0 reads as 64.
        u.in_ep[0].ctl = 1 << 15;
        u.out_ep[0].ctl = 1 << 15;
        u
    }
}

impl UsbFs {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "USB_OTG_FS" {
            Some(Box::new(Self::default()))
        } else if name == "OTG_FS" {
            // STM32U575/U585 SVD spelling ("OTG_FS" @0x42040000,
            // SVD interrupt OTG_FS = 73): FS personality core.
            let mut u = Self::default();
            u.irq = 73;
            Some(Box::new(u))
        } else if name == "USB_OTG_HS" {
            // HS controller in FS mode: same device core, HS IRQ line.
            let mut u = Self::default();
            u.irq = USB_HS_IRQ;
            u.hs = true;
            Some(Box::new(u))
        } else if name == "OTG1" {
            // STM32N657 OTG1 @0x48040000 (SVD census 2026-12-15):
            // DWC2 HS-capable core; SVD IRQ 177 (past the modeled
            // 160-line NVIC — pends are range-guarded no-ops, the
            // polling contract is exact, same class as UTIMER).
            let mut u = Self::default();
            u.irq = 177;
            u.hs = true;
            Some(Box::new(u))
        } else if name == "USB_OTG2_HS" {
            // H7 OTG2 core (0x40080000): the FS core — FS personality
            // (hs=false: ENUMSPD reports FS, ULPI rate 12), IRQ 101.
            let mut u = Self::default();
            u.irq = USB_OTG2_IRQ;
            Some(Box::new(u))
        } else if name == "USB_AE3" {
            // The AE3 core is the mailbox variant in alif_usb.rs —
            // the standard DWC2 register map cannot enum it (census
            // proven). Deliberately no UsbFs personality here.
            None
        } else {
            None
        }
    }

    /// Shared-core constructor for fragmented seats (mod.rs from_svd):
    /// pages of the FS span split around SVD-owned neighbors (H743
    /// LTDC/WWDG) each get a UsbFsFrag slot over ONE core (the
    /// FdcanRam pattern), so registers and the free FIFO pages stay
    /// one device.
    pub fn new_rc(name: &str) -> Option<std::rc::Rc<std::cell::RefCell<Self>>> {
        match name {
            "USB_OTG_FS" => Some(std::rc::Rc::new(std::cell::RefCell::new(Self::default()))),
            _ => None,
        }
    }

    pub(crate) fn irq(&self) -> i32 {
        self.irq
    }

    /// Apply one staged host-DMA job from the memory-owner drain
    /// (`UsbHostMem`): IN bytes land in guest RAM; OUT staging reads
    /// guest RAM into the channel queue the harness drains at send time.
    pub(crate) fn apply_host_dma_job(&mut self, job: &UsbHostDmaJob, mem: &mut dyn UsbHostMem) {
        match &job.kind {
            UsbHostDmaKind::Write { addr, data } => {
                let _ = mem.write(*addr, data);
            }
            UsbHostDmaKind::ReadStage { ch, addr, len } => {
                let (ch, addr, len) = (*ch, *addr, *len);
                if ch >= N_HC {
                    return;
                }
                let n = len.min(USB_QUEUE_CAP.saturating_sub(self.hc[ch].out_staged.len()));
                if n == 0 {
                    return;
                }
                let mut buf = vec![0u8; n];
                let _ = mem.read(addr, &mut buf);
                self.hc[ch].out_staged.extend(buf);
            }
        }
    }

    /// Shared reset (CSRST + harness usb_reset): FIFOs/queues drained,
    /// address cleared, EPs back to reset (EP0 active). Keeps the IRQ line,
    /// HS personality, VBUS presence, and the host cable state (attach +
    /// port speed): a bus reset must not turn an HS instance into FS, nor
    /// unplug the cable — PRTCONN is PHY connect-detect state, and CSRST
    /// does not detach a plugged device on silicon either.
    fn reset_core(&mut self) {
        let (irq, hs, vbus, conn, speed) = (
            self.irq, self.hs, self.vbus_present, self.hprt_conn, self.hprt_speed,
        );
        let fresh = Self::default();
        // Keep nothing across reset: a fresh session starts unconfigured.
        *self = fresh;
        self.irq = irq;
        self.hs = hs;
        self.vbus_present = vbus;
        self.hprt_conn = conn;
        self.hprt_speed = speed;
    }

    /// Bus reset (host signaling, harness `usb_reset`): session state is
    /// cleared (queues, EP enables, address, stalls, SOF counters) but
    /// firmware-programmed core CONFIG survives — silicon bus reset does
    /// not clear GAHBCFG/GINTMSK/FIFO sizing/EP MPSIZ; only CSRST (the
    /// full `reset_core` above, GRSTCTL path) does. Without this a
    /// mid-session bus reset (re-enumeration) silently wiped the guest's
    /// interrupt masks and FIFO programming.
    fn reset_session(&mut self) {
        let cfg = (
            self.gotgctl, self.gahbcfg, self.gusbcfg, self.gintmsk,
            self.rxfifo_depth, self.nptxfifo, self.ptxfifo, self.gccfg,
            self.dcfg & !0x780, // DEVADDR (bits 10:7) is session state
            self.diepmsk, self.doepmsk, self.daintmsk, self.dvbusdis,
            self.dvbuspulse, self.die_pempmsk, self.pcgcctl,
        );
        let mut in_mpsiz = [0u32; N_EPS];
        let mut out_mpsiz = [0u32; N_EPS];
        for ep in 0..N_EPS {
            in_mpsiz[ep] = self.in_ep[ep].ctl & 0x7FF;
            out_mpsiz[ep] = self.out_ep[ep].ctl & 0x7FF;
        }
        self.reset_core();
        (self.gotgctl, self.gahbcfg, self.gusbcfg, self.gintmsk,
            self.rxfifo_depth, self.nptxfifo, self.ptxfifo, self.gccfg,
            self.dcfg, self.diepmsk, self.doepmsk, self.daintmsk,
            self.dvbusdis, self.dvbuspulse, self.die_pempmsk,
            self.pcgcctl) = cfg;
        for ep in 0..N_EPS {
            self.in_ep[ep].ctl |= in_mpsiz[ep];
            self.out_ep[ep].ctl |= out_mpsiz[ep];
        }
    }

    /// MPSIZ in bytes: EP0 field 0/1/2/3 means 64/32/16/8; other EPs use
    /// the raw field value (firmware always programs them explicitly).
    fn mpsiz(&self, ep: usize, out: bool) -> u32 {
        let f = if out {
            self.out_ep[ep].ctl
        } else {
            self.in_ep[ep].ctl
        } & 0x7FF;
        if ep == 0 {
            match f {
                0 => 64,
                1 => 32,
                2 => 16,
                _ => 8,
            }
        } else if f == 0 {
            64
        } else {
            f
        }
    }

    /// TX FIFO depth in words for IN EP (from programmed sizes; 0 until
    /// the firmware programs FSIZ, exactly like silicon reset).
    fn tx_depth_words(&self, ep: usize) -> u32 {
        // GNPTXFSIZ/DIEPTXF layout: [31:16] TXnFSTADDR (start),
        // [15:0] TXnFDEP (depth in words). The old extraction took the
        // START field as depth (PYBV11: GNPTXFSIZ=0x00200080 -> space
        // reported 32 instead of 128).
        let v = if ep == 0 { self.nptxfifo } else { self.ptxfifo[ep - 1] };
        v & 0xFFFF
    }

    fn tx_space_words(&self, ep: usize) -> u32 {
        let used = self.tx_data[ep].len().div_ceil(4) as u32;
        self.tx_depth_words(ep).saturating_sub(used)
    }

    /// DIEPINT.TXFE (bit 7): read-only status, asserted while the IN
    /// endpoint's TX FIFO is empty, its DIEPEMPMSK bit is set, and the
    /// endpoint is enabled (EPENA) (RM0090/DWC2). FIFO-mode IN drivers
    /// depend on it: TinyUSB dwc2 arms EPENA + DIEPEMPMSK in
    /// dcd_edpt_xfer and pushes the payload from the TXFE interrupt
    /// (ep_fifo_write in the ISR). Polling firmware never reads bit 7,
    /// which hid its absence until PYBV11 (TinyUSB FIFO mode) stalled
    /// with EPENA armed, DIEPEMPMSK=1 and no data ever pushed
    /// (DIEPEMPMSK gate in ep_in_int_status). The EPENA gate matters
    /// symmetrically: without it TXFE stays level-asserted after a
    /// completed control transfer (DIEPEMPMSK remains set), and
    /// CircuitPython 9.2.9's dwc2 ISR pushes a stale zero buffer into
    /// the FIFO while disarmed — the next arming then transmits those
    /// staged zeros (cfg9 = nine zero bytes; fine-trace proven).
    fn txfe(&self, ep: usize) -> bool {
        (self.die_pempmsk >> ep) & 1 != 0
            && self.tx_depth_words(ep) > 0
            && self.tx_data[ep].is_empty()
            && (self.in_ep[ep].ctl >> 31) & 1 != 0
    }

    /// GSNPSID (+0x40) silicon ID per instance. TinyUSB's dwc2 driver
    /// gates core init on it: `dwc2_core_init` compares the read
    /// against 0x4F540000 (dedicated FS PHY) / 0x55310000 and
    /// 0x55320000 (HS cores) and returns failure WITHOUT touching any
    /// register on a mismatch — with the model's read-as-0, OpenMV
    /// (H743, OTG2) silently never initialised USB at all (no fault,
    /// no register writes, REPL idle forever). FS seat = 0x4F540000;
    /// HS + H7 OTG2 seats = 0x55310000 (both accepted by the gate).
    fn gsnpsid(&self) -> u32 {
        if self.irq == USB_IRQ {
            0x4F54_0000
        } else {
            0x5531_0000
        }
    }

    /// GHWCFG2 (+0x48): DWC2 hardware-config register. TinyUSB's dwc2
    /// ISR bounds BOTH the IN and OUT endpoint loops by
    /// `ubfx(GHWCFG2, 10, 4) + 1` (CircuitPython pyboard: ISR at
    /// 0x8034566 IN / 0x80346c0 OUT) — the read-as-0 here made those
    /// loops process EP0 only, so EP2 IN XFRC (CDC TX) and EP2 OUT
    /// (CDC RX) were never serviced: the first CDC packet went out,
    /// then the dwc2 event queue stayed empty forever (no xfer-complete
    /// event was ever posted for EP>=1). Field [13:10] is NUM_IN_EPS-1
    /// (guest adds 1); the model has N_EPS endpoints per direction.
    /// All other GHWCFG2 fields read 0 (the FS core-init path this
    /// firmware takes does not consume them; PYBV11's driver caches
    /// its endpoint count elsewhere and is unaffected).
    fn ghwcfg2(&self) -> u32 {
        ((N_EPS as u32 - 1) & 0xF) << 10
    }

    /// GRXST status word (STM32 GRXSTSP_Device layout per SVD):
    /// EPNUM[3:0] BCNT[14:4] DPID[16:15] PKTSTS[20:17] FRMNUM[24:21].
    /// (Generic DWC_otg puts PKTSTS at [24:21]; STM32 silicon — and every
    /// HAL/TinyUSB guest — decodes [20:17]. PYBV11's handler masked
    /// 0x1E0000 and silently discarded our SETUPs as pktsts=0/global-NAK.)
    fn rx_status_word(ep: u32, bcnt: u32, dpid: u32, pktsts: u32) -> u32 {
        (ep & 0xF) | ((bcnt & 0x7FF) << 4) | ((dpid & 3) << 15) | ((pktsts & 0xF) << 17)
    }

    /// FHMOD (GUSBCFG bit 29, stored value): host registers exposed.
    /// The GUSBCFG read path ORs the ULPI rate into bits 31:20, whose bit
    /// 29 overlaps FHMOD — on the HS personality the readback therefore
    /// shows bit 29 set in device mode too. Mode selection always keys
    /// off the STORED bit, never the readback composition.
    fn host_mode(&self) -> bool {
        self.gusbcfg & (1 << 29) != 0
    }

    /// HAINT live value: bit n set when channel n has unmasked HCINT.
    fn haint(&self) -> u32 {
        let mut v = 0u32;
        for (n, c) in self.hc.iter().enumerate() {
            if c.int & c.intmsk != 0 {
                v |= 1 << n;
            }
        }
        v
    }

    /// GINTSTS live value: stored W1C bits plus computed RXFLVL/NPTXFE/
    /// IEPINT/OEPINT/SOF/ESUSP/CMOD(host=1, device=0)/HCHINT. SOF latches
    /// in tick(); ESUSP mirrors DSTS SUSPSTS.
    fn gintsts(&self) -> u32 {
        let mut v = self.gint_sticky;
        if self.host_mode() {
            v |= 1 << 0; // CMOD = host (device mode reads 0, RM0090)
        }
        if self.host_mode() && self.haint() & self.haintmsk != 0 {
            v |= 1 << 17; // HCHINT: masked host-channel interrupt live
        }
        if !self.rx_status.is_empty() {
            v |= 1 << 4; // RXFLVL
        }
        if self.tx_space_words(0) > 0 {
            v |= 1 << 5; // NPTXFE (EP0 TX space)
        }
        let mut iep = false;
        let mut oep = false;
        for i in 0..N_EPS {
            // NB: test the DAINTMSK bit and the masked int separately —
            // `(int & msk) & bit` drops every int whose lowest set bit
            // isn't bit0 (STUP-only DOEPINT: (8 & 0xB) & 1 == 0, so
            // OEPINT never asserted and TinyUSB never saw EP0 SETUPs).
            if self.in_ep[i].int & self.diepmsk != 0 && (self.daintmsk >> i) & 1 != 0 {
                iep = true;
            }
            // TXFE asserts IEPINT through DAINTMSK alone (its mask is
            // DIEPEMPMSK, not DIEPINTMSK).
            if self.txfe(i) && (self.daintmsk >> i) & 1 != 0 {
                iep = true;
            }
            if self.out_ep[i].int & self.doepmsk != 0 && (self.daintmsk >> (16 + i)) & 1 != 0 {
                oep = true;
            }
        }
        if iep {
            v |= 1 << 18;
        }
        if oep {
            v |= 1 << 19;
        }
        // SUSPSTS (DSTS bit 0) mirrors into ESUSP (bit 10) like silicon:
        // the suspend state is readable both places, the IRQ via the mask.
        if self.dsts & 1 != 0 {
            v |= 1 << 10; // ESUSP
        }
        // VBUS session-end: cable unplugged (vbus_present false) latches
        // GOTGINT SEDET (bit 2) — the OTG session-end observable.
        if !self.vbus_present {
            v |= 1 << 2; // OTGINT (session change; SEDET in GOTGINT)
        }
        v
    }

    /// SOF generation + HS microframes (instruction-count clock).
    /// FS: 1 frame per 168000 virtual instructions (168 MHz / 1 kHz); each
    /// frame latches GINTSTS SOF (bit 3, W1C) and advances DSTS FNSOF
    /// (14-bit frame number at bits 8..21).
    /// HS (`hs` instance): the same 1 kHz frame is divided into 8
    /// microframes (125 us each, 21000 virt inst). Each microframe latches
    /// SOF too (silicon raises the HS SOF IRQ per microframe) and bumps
    /// the microframe counter (DSTS FNSOF low 3 bits = microframe index
    /// 0..7); every 8th microframe rolls the 14-bit frame number and sets
    /// EOPF (bit 15, end-of-periodic-frame — the HS periodic-schedule
    /// observable). Suspended, unenumerated, or VBUS-lost devices never
    /// tick (silicon gates SOF on the session).
    /// ULPI PHY rate report: `ulpi_rate()` derives the packet wire rate
    /// from the HS personality (HS = 480 Mbit/s, FS = 12 Mbit/s) — the
    /// observable contract for firmware that sizes DMA/FIFO budgets.
    fn tick_sof(&mut self, sys: &System, now: u64) {
        // Gate: enumerated session + out of suspend + VBUS present.
        // (NOT the ENUMDNE sticky: drivers W1C-clear it on entry and
        // silicon SOF frames continue regardless.)
        if !self.enumerated {
            self.sof_last = now;
            return;
        }
        if self.dsts & 1 != 0 || !self.vbus_present {
            self.sof_last = now;
            return;
        }
        // Microframe step: HS = 21000 inst (125 us), FS = 168000 (1 ms).
        const FS_FRAME: u64 = 168_000;
        const HS_UFRAME: u64 = 21_000;
        let step = if self.hs { HS_UFRAME } else { FS_FRAME };
        let mut el = now.saturating_sub(self.sof_last);
        if el < step {
            return;
        }
        let mut fired = false;
        while el >= step {
            el -= step;
            self.sof_last += step;
            if self.hs {
                // HS microframe: low 3 bits of FNSOF = uframe 0..7.
                let uf = (self.sof_frame & 7) + 1;
                if uf >= 8 {
                    self.sof_frame = self.sof_frame.wrapping_add(1) & 0x3FFF;
                    self.gint_sticky |= 1 << 15; // EOPF at frame roll
                } else {
                    self.sof_frame = (self.sof_frame & !7) | (uf & 7);
                }
            } else {
                self.sof_frame = self.sof_frame.wrapping_add(1) & 0x3FFF;
            }
            // DSTS FNSOF follows the counter (bits 8..21).
            self.dsts = (self.dsts & !(0x3FFF << 8)) | ((self.sof_frame as u32) << 8);
            self.gint_sticky |= 1 << 3; // SOF
            fired = true;
        }
        if fired {
            self.update_irq(sys);
        }
    }

    /// ULPI PHY packet wire rate in Mbit/s: 480 for the HS personality,
    /// 12 for FS. Derived from the instance personality (the HS core runs
    /// in FS mode register-wise, but the PHY rate is a link property the
    /// harness reports like a scope on the ULPI bus). Firmware sizing
    /// DMA/FIFO budgets by rate observes exactly this contract.
    pub fn ulpi_rate_mbps(&self) -> u32 {
        if self.hs { 480 } else { 12 }
    }

    /// Current microframe index (DSTS FNSOF low 3 bits): 0..7 on HS
    /// (125 us microframes), always 0 on FS (1 ms frames, no microframes).
    pub fn uframe(&self) -> u32 {
        if self.hs { (self.sof_frame & 7) as u32 } else { 0 }
    }

    /// Harness = the cable: plug or unplug VBUS. Unplug latches GOTGINT
    /// SEDET (session end) + suspends the device (SUSPSTS set, SOF stops);
    /// re-plug clears SEDET path (fresh session needs usb_reset + enum).
    /// Default-present keeps every existing session green.
    pub fn set_vbus(&mut self, sys: &System, present: bool) {
        if present == self.vbus_present {
            return;
        }
        self.vbus_present = present;
        if !present {
            self.gotgint |= 1 << 2; // SEDET: session end detected
            self.dsts |= 1; // SUSPSTS: suspended while unplugged
            self.gint_sticky |= 1 << 11; // USBSUSP
            self.update_irq(sys);
        } else {
            // Re-plug: session-end condition clears; firmware re-enumerates
            // (USBRST path) to clear SUSPSTS — like silicon, plug alone
            // does not resume the old session.
            self.gotgint &= !(1 << 2);
        }
    }

    /// GOTGCTL live value: stored bits plus BSVLD (bit 19) following the
    /// harness VBUS state, and CIDSTS/DBCT session bits. BSVLD clear is
    /// the firmware-visible "cable gone" signal alongside SEDET.
    fn gotgctl(&self) -> u32 {
        let mut v = self.gotgctl;
        if self.vbus_present {
            v |= 1 << 19; // BSVLD: B-session valid while plugged
            v |= 1 << 18; // ASVLD likewise (device attached to host)
        } else {
            v &= !((1 << 19) | (1 << 18));
        }
        v
    }

    /// DAINT live value: IN[i] = DIEPINT[i] nonzero (TXFE counts —
    /// silicon raises DAINT.IN on the TXFE condition), OUT in bits 16+.
    fn daint(&self) -> u32 {
        let mut v = 0u32;
        for i in 0..N_EPS {
            if self.in_ep[i].int != 0 || self.txfe(i) {
                v |= 1 << i;
            }
            if self.out_ep[i].int != 0 {
                v |= 1 << (16 + i);
            }
        }
        v
    }

    /// Raise the NVIC line when masked interrupts are live and the global
    /// interrupt bit is set (for future IRQ-driven firmware; the polling
    /// path never needs it).
    fn update_irq(&self, sys: &System) {
        if (self.gintsts() & self.gintmsk) != 0 && self.gahbcfg & 1 != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(self.irq());
        }
    }

    /// Complete an IN transfer synchronously at EPENA (whole-blob: move up
    /// to XFRSIZ bytes into the ready slot, raise XFRC). GNPINNAK-defers
    /// and STALL handshakes handled; NAK state is otherwise lenient.
    /// Internal-DMA mode (GAHBCFG DMAEN): the same whole-blob contract,
    /// but the move is attributed to DMA — the byte count latches into
    /// `dma_moved_in[ep]` (firmware polls progress there instead of the
    /// FIFO window) and no CPU FIFO write was needed.
    fn in_send(&mut self, sys: &System, ep: usize) {
        if (self.in_ep[ep].ctl >> 21) & 1 != 0 {
            // STALL handshake: nothing moves; the harness sees status.
            self.in_stall[ep] = true;
            self.in_pending[ep] = false;
            return;
        }
        if self.dctl & (1 << 7) != 0 {
            // GNPINNAK set: defer until cleared (see DCTL write path).
            self.in_pending[ep] = true;
            return;
        }
        let xfrsiz = self.in_ep[ep].tsiz & 0x7FFFF;
        // FIFO mode (DMAEN clear): guests may arm EPENA *before*
        // pushing the payload (TinyUSB dcd_edpt_xfer: TSIZ -> EPENA ->
        // FIFO words). Silicon completes when the last byte lands;
        // completing at EPENA with an empty FIFO yielded a premature
        // XFRC + empty blob. Defer until tx_data reaches XFRSIZ (the
        // DFIFO write arm retries); ZLP (XFRSIZ=0) completes at once.
        // DMA mode keeps the synchronous contract (attributed at EPENA,
        // no CPU FIFO writes — as before).
        if self.gahbcfg & (1 << 5) == 0 && self.tx_data[ep].len() < xfrsiz as usize {
            self.in_pending[ep] = true;
            return;
        }
        let n = (xfrsiz as usize).min(self.tx_data[ep].len());
        let mut pkt = Vec::with_capacity(n);
        for _ in 0..n {
            pkt.push(self.tx_data[ep].pop_front().unwrap());
        }
        // The pushed FIFO words drain with the packet on silicon —
        // including pad bytes past XFRSIZ in the final word (guest
        // push loops write ceil(len/4) words). Leftover pad in
        // tx_data would keep TXFE (FIFO-empty) deasserted after the
        // first transfer and stall every later IN.
        self.tx_data[ep].clear();
        // Internal DMA attribution: when GAHBCFG DMAEN (bit 5) is set the
        // move counts as a DMA move — latch the count where firmware polls
        // it. Same bytes, same completion; only the accounting differs.
        if self.gahbcfg & (1 << 5) != 0 {
            self.dma_moved_in[ep] = self.dma_moved_in[ep].wrapping_add(n as u64);
        }
        self.in_ready[ep] = Some(pkt);
        self.in_pending[ep] = false;
        // Transfer complete clears EPENA like silicon (re-arming
        // re-triggers); XFRC reports it.
        self.in_ep[ep].ctl &= !(1 << 31);
        self.in_ep[ep].int |= 1; // XFRC
        self.update_irq(sys);
    }

    // ---- host-side API (driven by the test harness) ----

    /// Bus reset from the host: fresh session (config preserved, see
    /// `reset_session`), USBRST latched.
    pub fn host_reset(&mut self, sys: &System) {
        self.reset_session();
        self.gint_sticky |= 1 << 12; // USBRST
        sys.p.nvic.borrow_mut().clear_pending(self.irq());
        self.update_irq(sys);
    }

    /// Enumeration done: ENUMDNE + DSTS speed. FS reports 0b11; an HS
    /// instance in FS mode reports HS speed 0b00 (the only observable
    /// difference — the device subset is register-compatible).
    /// Encoding verified against RM0090 Rev 23 DSTS tables (OTG_FS and
    /// OTG_HS, bits 2:1 ENUMSPD): 00 = High speed, 11 = Full speed (PHY
    /// clock running at 48 MHz), 01/10 = Reserved on both controllers.
    /// (The generic DWC2 kernel names ENUMSPD_FS=1 / ENUMSPD_FS48=3 —
    /// STM32's dedicated FS PHY is the FS48 personality, hence 0b11;
    /// 0b01 is reserved here. Do not "fix" FS to 0b01.)
    pub fn host_enumerated(&mut self, sys: &System) {
        self.enumerated = true;
        self.gint_sticky |= 1 << 13; // ENUMDNE
        self.dsts = (self.dsts & !6) | if self.hs { 0 } else { 6 };
        self.update_irq(sys);
    }

    /// Inject an 8-byte SETUP packet to EP0 (status 6). STUP is
    /// DEFERRED until the guest pops the SETUP status word from
    /// GRXSTSP (see the 0x020 read arm): HAL_PCD_IRQHandler services
    /// OEPINT (STUP -> SetupStageCallback) *before* the RXFLVL pop in
    /// the same invocation, so a pre-set STUP made it dispatch an
    /// all-zero setup and stall EP0 (PYBV11, step-traced).
    pub fn inject_setup(&mut self, sys: &System, data: &[u8]) {
        if self.rx_data.len() + 8 > USB_QUEUE_CAP {
            return; // RX staging full: drop the packet (see USB_QUEUE_CAP)
        }
        // DWC2 hardware clears the EP0 STALL bits when a SETUP packet is
        // received (both directions) — HAL's control-transfer state
        // machine relies on it (Pybricks prime: EP0 IN left stalled after
        // the devdesc status stage; without the hardware clear every
        // later control read stalls forever).
        self.in_stall[0] = false;
        self.out_stall[0] = false;
        self.in_ep[0].ctl &= !(1 << 21);
        self.out_ep[0].ctl &= !(1 << 21);
        for b in data.iter().take(8) {
            self.rx_data.push_back(*b);
        }
        self.rx_status
            .push_back(Self::rx_status_word(0, 8, 0, 6)); // SETUP received
        self.rx_xfrc.push_back(0);
        // DWC2 silicon then pushes a SETUP_DATA_COMPLETE status word
        // (PKTSTS=4, BCNT=0): dwc2 generations that queue
        // DCD_EVENT_SETUP_RECEIVED on the complete word (OpenMV's
        // TinyUSB fork) never fire the event without it — the setup
        // packet sits in the driver buffer forever (step-traced:
        // bytes copied, event never called). Newer dwc2 queues on the
        // data word and ignores/validates the complete word.
        self.rx_status
            .push_back(Self::rx_status_word(0, 0, 0, 4)); // SETUP complete
        self.rx_xfrc.push_back(0);
        self.update_irq(sys);
    }

    /// Inject an OUT data packet (status 2; completes on short packet or
    /// when the armed XFRSIZ drains, raising XFRC like silicon). A STALLed
    /// OUT endpoint answers with a STALL handshake instead: nothing is
    /// queued, no data moves, and the harness observes the stall status.
    pub fn inject_out(&mut self, sys: &System, ep: usize, data: &[u8]) {
        if ep >= N_EPS {
            return;
        }
        if (self.out_ep[ep].ctl >> 21) & 1 != 0 {
            self.out_stall[ep] = true;
            self.update_irq(sys);
            return;
        }
        if self.rx_data.len() + data.len() > USB_QUEUE_CAP {
            return; // RX staging full: drop the packet (see USB_QUEUE_CAP)
        }
        for b in data {
            self.rx_data.push_back(*b);
        }
        self.rx_status.push_back(Self::rx_status_word(
            ep as u32,
            data.len() as u32,
            0,
            2,
        )); // OUT data received
        // DOEPTSIZ residue decrements per received packet like silicon
        // (XFRSIZ -= bytes, PKTCNT -= 1): HAL's DataOutStage computes the
        // transferred length as programmed_len - XFRSIZ_residue, so a
        // stale residue reports a zero-length packet and the guest drops
        // the payload (PYBV11 EP3 OUT, step-traced: XFRSIZ stayed 64).
        {
            let tsiz = self.out_ep[ep].tsiz;
            let xfrsiz = (tsiz & 0x7_FFFF).saturating_sub(data.len() as u32);
            let pktcnt = ((tsiz >> 19) & 0x1FF).saturating_sub(1);
            self.out_ep[ep].tsiz =
                (tsiz & !0x7_FFFF & !(0x1FF << 19)) | xfrsiz | (pktcnt << 19);
        }
        let mpsiz = self.mpsiz(ep, true);
        let completing =
            (data.len() as u32) < mpsiz || data.len() as u32 >= self.out_ep[ep].out_expected;
        let dma = self.gahbcfg & (1 << 5) != 0;
        if completing {
            self.out_ep[ep].out_expected = 0;
            if dma {
                // Internal-DMA mode: silicon completes at packet end and
                // latches the received count into the EP DMA register
                // (firmware polls DIEPDMA/DOEPDMA instead of GRXSTSP).
                // Same completion; only the accounting differs.
                // Complete clears EPENA like silicon (firmware re-arms).
                self.out_ep[ep].ctl &= !(1 << 31);
                self.out_ep[ep].int |= 1; // XFRC
                self.dma_moved_out[ep] = self.dma_moved_out[ep].wrapping_add(data.len() as u64);
                self.out_ep[ep].dma = self.dma_moved_out[ep] as u32;
                self.rx_xfrc.push_back(0);
            } else if data.is_empty() {
                // Zero-length OUT (control status stage): nothing for a
                // callback to copy, and polling firmware legitimately
                // waits XFRC without popping GRXSTSP first — complete
                // immediately like silicon packet completion.
                self.out_ep[ep].ctl &= !(1 << 31);
                self.out_ep[ep].int |= 1; // XFRC
                self.rx_xfrc.push_back(0);
            } else {
                // FIFO mode: XFRC (+ EPENA clear) is DEFERRED until the
                // guest pops this packet's GRXSTSP status word — the
                // same deferral inject_setup applies to STUP. ST-lib
                // handlers (Betaflight F4) service OEPINT before the
                // RXFLVL pop in one invocation; a pre-set XFRC made the
                // DataOut callback copy a stale zero count and strand
                // the packet one transfer behind (MATEKF405TE '#'). The
                // pop in the RXFLVL path raises XFRC, so the OEPINT
                // loop later in the same invocation sees the filled
                // buffer.
                self.rx_xfrc.push_back((ep as u8) + 1);
                // DWC2 silicon then queues an OUT_TRANSFER_COMPLETE
                // status word (PKTSTS=3, BCNT=0) when the transfer
                // completes. dwc2 generations that raise the bulk-RX
                // event from the complete word's dispatch (OpenMV's
                // TinyUSB fork: RXFLVL TBB on PKTSTS=3 -> DOEPINT XFRC
                // -> dcd_event_handler, step-traced) never fire the
                // event without it — the payload is copied into the
                // guest FIFO and then dropped on the floor.
                self.rx_status
                    .push_back(Self::rx_status_word(ep as u32, 0, 0, 3));
                self.rx_xfrc.push_back(0);
            }
        } else {
            self.out_ep[ep].out_expected -= data.len() as u32;
            self.rx_xfrc.push_back(0);
        }
        self.update_irq(sys);
    }

    /// IN transfer status for the harness: 0 none, 1 data ready, 2 stall.
    /// OUT stall reports on the same code: querying an OUT endpoint (or
    /// either direction after a stall) surfaces a pending STALL handshake.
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

    /// OUT transfer status for the harness: 0 none, 2 stalled (OUT has no
    /// data-ready slot — reception completes via the endpoint interrupt).
    pub fn out_status(&self, ep: usize) -> u32 {
        if ep >= N_EPS {
            return 0;
        }
        if self.out_stall[ep] { 2 } else { 0 }
    }

    /// Drain a completed IN blob (empty vec = ZLP or nothing pending;
    /// check in_status first to tell them apart).
    pub fn take_in(&mut self, ep: usize) -> Vec<u8> {
        if ep >= N_EPS {
            return Vec::new();
        }
        self.in_ready[ep].take().unwrap_or_default()
    }

    /// Internal-DMA progress counters (harness scope probe): bytes moved by
    /// DMA on IN (in_send) / OUT (inject_out completion) while GAHBCFG
    /// DMAEN was set. Firmware polls the EP DMA address registers; the
    /// harness reads the counters directly.
    pub fn dma_progress(&self, ep: usize) -> (u64, u64) {
        if ep >= N_EPS {
            return (0, 0);
        }
        (self.dma_moved_in[ep], self.dma_moved_out[ep])
    }

    // ---- minimal host mode (FHMOD=1) ----

    /// Endpoint-address key for a channel: (EPDIR<<7)|EPNUM, the USB
    /// wire convention the harness exports use.
    fn hc_ep_addr(ch: u32) -> u32 {
        (((ch & HC_EPDIR) >> 15) << 7) | ((ch >> 11) & 0xF)
    }

    fn host_stall_idx(ep_addr: u32) -> usize {
        (((ep_addr >> 7) & 1) * 16 + (ep_addr & 0xF)) as usize
    }

    /// HPRT0 live value (host mode only; reads 0 in device mode).
    fn hprt0(&self) -> u32 {
        let mut v = (self.hprt_speed & 3) << 17; // PRTSPD
        if self.hprt_conn {
            v |= HPR_CONN;
        }
        if self.hprt_en {
            v |= HPR_EN | HPR_ENA;
        }
        if self.hprt_reset_at.is_some() {
            v |= HPR_RST;
        }
        v
    }

    /// Port-reset completion (tick path): PRTRST self-clears after the
    /// instruction-count delay; with a device attached the port enables
    /// (PRTEN+PRTENA+PRTCONN), otherwise it stays disabled — firmware
    /// polling PRTEN sees exactly the silicon sequence, shortened.
    fn tick_host(&mut self, sys: &System) {
        if let Some(at) = self.hprt_reset_at {
            if crate::system::instruction_count() >= at {
                self.hprt_reset_at = None;
                self.hprt_en = self.hprt_conn;
                self.update_irq(sys);
            }
        }
    }

    /// Complete an armed IN channel from harness-queued answer bytes
    /// (whole-blob = one packet simplification, mirroring device IN):
    /// deliver min(queued, XFRSIZ) into the DFIFO read queue, decrement
    /// XFRSIZ/PKTCNT, flip the HCTSIZ PID DATA0<->DATA1, raise
    /// XFRC+CHHLT and drop CHENA like silicon. A harness-armed STALL
    /// answers STALL+CHHLT instead and moves nothing.
    fn host_complete_in(&mut self, sys: &System, ch: usize) {
        let addr = Self::hc_ep_addr(self.hc[ch].ch);
        if self.host_stall[Self::host_stall_idx(addr)] {
            self.hc[ch].int |= HCI_STALL | HCI_CHHLT;
            self.hc[ch].ch &= !HC_CHENA;
            self.hc[ch].armed = false;
            self.update_irq(sys);
            return;
        }
        let xfrsiz = self.hc[ch].tsiz & HCT_XFRSIZ;
        let mut delivered = 0u32;
        // DMA mode (GAHBCFG DMAEN): delivered bytes go straight to guest
        // RAM at HDMA (staged job for the memory owner; HDMA advances
        // here like silicon), never through the DFIFO read queue.
        let dma_en = self.gahbcfg & GAHB_DMAEN != 0;
        let mut dma_bytes: Vec<u8> = Vec::new();
        if let Some((_, q)) = self.host_in_pending.iter_mut().find(|(a, _)| *a == addr) {
            let n = (xfrsiz as usize).min(q.len());
            for _ in 0..n {
                let b = q.pop_front().unwrap();
                if dma_en {
                    dma_bytes.push(b);
                } else {
                    self.host_fifo.push_back(b);
                }
            }
            delivered = n as u32;
        }
        if dma_en && delivered > 0 {
            let buf_addr = self.hc[ch].dma;
            self.hc[ch].dma = buf_addr.wrapping_add(delivered);
            sys.queue_usb_host_dma_job(UsbHostDmaJob {
                irq: self.irq,
                kind: UsbHostDmaKind::Write { addr: buf_addr, data: dma_bytes },
            });
        }
        let mut t = self.hc[ch].tsiz;
        t = (t & !HCT_XFRSIZ) | (xfrsiz.saturating_sub(delivered));
        let pktcnt = (t >> 19) & 0x3FF;
        t = (t & !(0x3FF << 19)) | (pktcnt.saturating_sub(1) << 19);
        // PID toggle: DATA0(0) <-> DATA1(2); other encodings reset to DATA0.
        let pid = (t >> 29) & 3;
        let npid = if pid == 0 { 2 } else { 0 };
        t = (t & !(3 << 29)) | (npid << 29);
        self.hc[ch].tsiz = t;
        self.hc[ch].int |= HCI_XFRC | HCI_CHHLT;
        self.hc[ch].ch &= !HC_CHENA;
        self.hc[ch].armed = false;
        self.update_irq(sys);
    }

    /// Harness: attach a device at `speed` (HPRT PRTSPD encoding:
    /// 0=HS, 1=FS, 2=LS; other values clamp to FS). Sets PRTCONN; the
    /// port enables only after firmware drives a reset (HPRT PRTRST).
    pub fn host_attach(&mut self, sys: &System, speed: u32) {
        self.hprt_conn = true;
        self.hprt_speed = match speed {
            0 | 1 | 2 => speed,
            _ => 1,
        };
        self.update_irq(sys);
    }

    /// Harness: the attached device answers IN on `ep_addr` (bit7=IN)
    /// with `data`. Queued until the matching channel is armed (or
    /// completes it immediately when already armed).
    pub fn host_in_data(&mut self, sys: &System, ep_addr: u32, data: &[u8]) {
        match self.host_in_pending.iter_mut().find(|(a, _)| *a == ep_addr) {
            Some((_, q)) => {
                let room = USB_QUEUE_CAP.saturating_sub(q.len());
                q.extend(data.iter().copied().take(room));
            }
            None => {
                // Bound distinct pending addresses too (host-invented
                // ep_addrs must not grow the Vec without limit).
                if self.host_in_pending.len() < 16 && data.len() <= USB_QUEUE_CAP {
                    self.host_in_pending
                        .push((ep_addr, data.iter().copied().collect()));
                }
            }
        }
        // Complete any already-armed matching IN channel now.
        let mut done: Option<usize> = None;
        for (n, c) in self.hc.iter().enumerate() {
            if c.armed && c.ch & HC_EPDIR != 0 && Self::hc_ep_addr(c.ch) == ep_addr {
                done = Some(n);
                break;
            }
        }
        if let Some(ch) = done {
            self.host_complete_in(sys, ch);
        }
    }

    /// Harness: drain staged OUT bytes for `ep_addr` (bit7=0). Drains up
    /// to XFRSIZ staged guest bytes (short packet completes leniently,
    /// like device OUT), decrements residue, flips PID, raises
    /// XFRC+CHHLT. A harness-armed STALL refuses the transfer instead.
    /// Returns empty when nothing is armed.
    pub fn host_take_out(&mut self, sys: &System, ep_addr: u32) -> Vec<u8> {
        let mut found: Option<usize> = None;
        for (n, c) in self.hc.iter().enumerate() {
            if c.armed && c.ch & HC_EPDIR == 0 && Self::hc_ep_addr(c.ch) == ep_addr {
                found = Some(n);
                break;
            }
        }
        let Some(ch) = found else {
            return Vec::new();
        };
        if self.host_stall[Self::host_stall_idx(ep_addr)] {
            self.hc[ch].int |= HCI_STALL | HCI_CHHLT;
            self.hc[ch].ch &= !HC_CHENA;
            self.hc[ch].armed = false;
            self.update_irq(sys);
            return Vec::new();
        }
        let xfrsiz = self.hc[ch].tsiz & HCT_XFRSIZ;
        let n = (xfrsiz as usize).min(self.hc[ch].out_staged.len());
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.hc[ch].out_staged.pop_front().unwrap());
        }
        // DMA mode: HDMA advanced by the bytes taken from the buffer
        // (pre-staged from guest RAM at arm time; see write_hc).
        if self.gahbcfg & GAHB_DMAEN != 0 {
            self.hc[ch].dma = self.hc[ch].dma.wrapping_add(n as u32);
        }
        let mut t = self.hc[ch].tsiz;
        t = (t & !HCT_XFRSIZ) | (xfrsiz.saturating_sub(n as u32));
        let pktcnt = (t >> 19) & 0x3FF;
        t = (t & !(0x3FF << 19)) | (pktcnt.saturating_sub(1) << 19);
        let pid = (t >> 29) & 3;
        let npid = if pid == 0 { 2 } else { 0 };
        t = (t & !(3 << 29)) | (npid << 29);
        self.hc[ch].tsiz = t;
        self.hc[ch].int |= HCI_XFRC | HCI_CHHLT;
        self.hc[ch].ch &= !HC_CHENA;
        self.hc[ch].armed = false;
        self.update_irq(sys);
        out
    }

    /// Harness: arm/clear a STALL answer on `ep_addr`. The next
    /// completion attempt in that direction reports STALL (HCINT) and
    /// moves nothing, until cleared — the host-side mirror of the
    /// device CTL STALL bit.
    pub fn host_stall(&mut self, ep_addr: u32, stall: bool) {
        self.host_stall[Self::host_stall_idx(ep_addr)] = stall;
    }

    fn read_hc(&mut self, ch: usize, off: u32) -> u32 {
        match off {
            0x00 => self.hc[ch].ch,
            0x04 => self.hc[ch].intmsk,
            0x08 => self.hc[ch].int,
            0x10 => self.hc[ch].tsiz,
            0x14 => self.hc[ch].dma,
            _ => 0,
        }
    }

    fn write_hc(&mut self, sys: &System, ch: usize, off: u32, value: u32) {
        match off {
            0x00 => {
                let was_ena = self.hc[ch].ch & HC_CHENA != 0;
                // CHDIS+CHENA halts the channel (silicon halt sequence).
                if value & HC_CHDIS != 0 && value & HC_CHENA != 0 {
                    self.hc[ch].ch = value & !HC_CHENA;
                    self.hc[ch].armed = false;
                    self.hc[ch].int |= HCI_CHHLT;
                    self.update_irq(sys);
                    return;
                }
                self.hc[ch].ch = value;
                let ena = value & HC_CHENA != 0;
                self.hc[ch].armed = ena;
                if ena && !was_ena && value & HC_EPDIR == 0 && self.gahbcfg & GAHB_DMAEN != 0 {
                    // DMA OUT arm: pre-stage XFRSIZ bytes from guest RAM
                    // at HDMA (staged job; the send + HDMA advance happen
                    // at host_take_out). Whole-blob snapshot at arm time,
                    // matching the model's completion granularity.
                    let len = (self.hc[ch].tsiz & HCT_XFRSIZ) as usize;
                    if len > 0 {
                        sys.queue_usb_host_dma_job(UsbHostDmaJob {
                            irq: self.irq,
                            kind: UsbHostDmaKind::ReadStage {
                                ch,
                                addr: self.hc[ch].dma,
                                len,
                            },
                        });
                    }
                }
                if ena && !was_ena && value & HC_EPDIR != 0 {
                    // IN arm: complete now if the harness already queued
                    // an answer (or a STALL) for this endpoint.
                    let addr = Self::hc_ep_addr(value);
                    let queued = self
                        .host_in_pending
                        .iter()
                        .any(|(a, q)| *a == addr && !q.is_empty());
                    if queued || self.host_stall[Self::host_stall_idx(addr)] {
                        self.host_complete_in(sys, ch);
                        return;
                    }
                }
                self.update_irq(sys);
            }
            0x04 => self.hc[ch].intmsk = value,
            0x08 => {
                self.hc[ch].int &= !value; // HCINT W1C
                self.update_irq(sys);
            }
            0x10 => self.hc[ch].tsiz = value,
            0x14 => self.hc[ch].dma = value,
            _ => {}
        }
    }

    fn read_ep_in(&mut self, _sys: &System, ep: usize, off: u32) -> u32 {
        match off {
            0x00 => self.in_ep[ep].ctl,
            // TXFE (bit 7) is read-only live status, never stored in
            // `int` (DIEPINT W1C writes therefore cannot clear it).
            0x08 => self.in_ep[ep].int | if self.txfe(ep) { 1 << 7 } else { 0 },
            0x10 => self.in_ep[ep].tsiz,
            0x14 => self.in_ep[ep].dma,
            0x18 => self.tx_space_words(ep), // DTXFSTS: space in words
            _ => 0,
        }
    }

    fn write_ep_in(&mut self, sys: &System, ep: usize, off: u32, value: u32) {
        match off {
            0x00 => {
                let was_ena = self.in_ep[ep].ctl & (1 << 31) != 0;
                let was_stall = self.in_ep[ep].ctl & (1 << 21) != 0;
                // STALL set + EPENA in one write must stall, not race the
                // enable edge below: capture the intent before storing, and
                // report the handshake immediately (in_send would do it, but
                // the edge is now suppressed — so latch here). A STALL-only
                // write (no EPENA edge) also latches immediately: on real
                // silicon the device answers the next IN token with STALL
                // as soon as the application sets the bit, without waiting
                // for a transfer to be armed (the usb_cdc_test ep0_stall()
                // path sets STALL with no EPENA edge at all).
                let stalling = value & (1 << 21) != 0;
                self.in_ep[ep].ctl = value;
                if stalling && !was_stall {
                    self.in_stall[ep] = true;
                }
                // STALL handshake set/clear: firmware sets bit 21 to stall
                // the endpoint, clears it to resume. Clearing drops a
                // pending STALL report (silicon clears the handshake state
                // when the application clears STALL); setting it while a
                // transfer is armed stalls immediately at the next EPENA.
                if value & (1 << 21) == 0 && was_stall {
                    self.in_stall[ep] = false;
                }
                if value & (1 << 31) != 0 {
                    // EPENA set in the same write wins over EPDIS: hardware
                    // clears EPDIS on enable. HAL's EPStartXfer RMW ORs
                    // EPENA|CNAK onto the readback (EPDIS=1 included), so
                    // treating the written EPDIS as a disable command left
                    // every OUT endpoint permanently disabled (PYBV11).
                    self.in_ep[ep].ctl &= !(1 << 30);
                } else if value & (1 << 30) != 0 {
                    // EPDIS: halt the endpoint, report disabled.
                    self.in_ep[ep].ctl &= !(1 << 31);
                    self.in_ep[ep].int |= 1 << 1; // EPDISD
                    self.in_pending[ep] = false;
                }
                if !was_ena && value & (1 << 31) != 0 && !stalling {
                    self.in_send(sys, ep);
                }
                self.update_irq(sys);
            }
            // W1C interrupts.
            0x08 => {
                self.in_ep[ep].int &= !value;
                self.update_irq(sys);
            }
            0x10 => self.in_ep[ep].tsiz = value,
            0x14 => self.in_ep[ep].dma = value,
            _ => {}
        }
    }

    fn read_ep_out(&mut self, _sys: &System, ep: usize, off: u32) -> u32 {
        match off {
            0x00 => self.out_ep[ep].ctl,
            0x08 => self.out_ep[ep].int,
            0x10 => self.out_ep[ep].tsiz,
            0x14 => self.out_ep[ep].dma,
            _ => 0,
        }
    }

    fn write_ep_out(&mut self, sys: &System, ep: usize, off: u32, value: u32) {
        match off {
            0x00 => {
                let was_stall = self.out_ep[ep].ctl & (1 << 21) != 0;
                self.out_ep[ep].ctl = value;
                // STALL set/clear mirrors the IN path (OUT STALL makes the
                // device answer the next OUT token with a STALL handshake;
                // clearing resumes normal reception). Like IN, a STALL-only
                // write latches immediately — no EPENA edge is required.
                if value & (1 << 21) != 0 && !was_stall {
                    self.out_stall[ep] = true;
                }
                if value & (1 << 21) == 0 && was_stall {
                    self.out_stall[ep] = false;
                }
                if value & (1 << 31) != 0 {
                    // EPENA+EPDIS in one write: enable wins (see IN arm).
                    self.out_ep[ep].ctl &= !(1 << 30);
                } else if value & (1 << 30) != 0 {
                    self.out_ep[ep].ctl &= !(1 << 31);
                    self.out_ep[ep].int |= 1 << 1; // EPDISD
                }
                self.update_irq(sys);
            }
            0x08 => {
                self.out_ep[ep].int &= !value;
                self.update_irq(sys);
            }
            0x10 => {
                self.out_ep[ep].tsiz = value;
                // Arming a transfer: track the expected byte count so the
                // completion rule (short-or-drained) works.
                self.out_ep[ep].out_expected = value & 0x7FFFF;
            }
            0x14 => self.out_ep[ep].dma = value,
            _ => {}
        }
    }
}

impl Peripheral for UsbFs {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn tick(&mut self, sys: &System) {
        // SOF generation runs on the instruction-count clock (1 kHz while
        // enumerated + out of suspend + VBUS present). Gated inside
        // tick_sof so unenumerated/suspended sessions cost one branch.
        self.tick_sof(sys, crate::system::instruction_count());
        // Host port-reset completion (no-op unless a reset is in flight).
        self.tick_host(sys);
        // NOTE: no blanket update_irq here — TXFE pend edges are the
        // DIEPEMPMSK write and the DFIFO/completion arms (both call
        // update_irq); a per-tick level pend re-raised NVIC67 for
        // polling firmware between harness steps (test_usb regressed).
    }

    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            // ---- core global block ----
            0x000 => self.gotgctl(),
            0x004 => self.gotgint,
            0x008 => self.gahbcfg,
            // GUSBCFG live: stored bits plus the ULPI PHY rate report.
            // Bits 31:20 are reserved on silicon; the model reports the
            // link rate there (480 = HS ULPI, 12 = FS) so firmware sizing
            // DMA/FIFO budgets by rate observes the harness contract
            // without a second read path. All other bits read stored.
            0x00C => {
                (self.gusbcfg & 0x000F_FFFF)
                    | (self.ulpi_rate_mbps() << 20)
                    // FHMOD (bit 29) reads back from the stored value in
                    // host mode (see host_mode() on the rate-field overlap).
                    | (self.gusbcfg & (1 << 29))
            }
            // GRSTCTL reads AHBIDL set (always idle here).
            0x010 => self.grstctl | (1 << 31),
            0x014 => self.gintsts(),
            0x018 => self.gintmsk,
            0x01C => *self.rx_status.front().unwrap_or(&0), // GRXSTSR peek
            0x020 => {
                // GRXSTSP pop: popping a SETUP status word (PKTSTS==6)
                // raises DOEPINT0.STUP now (deferred from inject_setup,
                // q.v.) so OEPINT-driven setup callbacks always see the
                // FIFO-filled buffer. Popping an OUT-data word whose
                // completion was deferred (FIFO mode, q.v. inject_out)
                // likewise raises that EP's XFRC (+ EPENA clear) now.
                let w = self.rx_status.pop_front().unwrap_or(0);
                let xfrc_ep = self.rx_xfrc.pop_front().unwrap_or(0);
                let mut raised = false;
                if xfrc_ep != 0 {
                    let ep = (xfrc_ep - 1) as usize;
                    self.out_ep[ep].int |= 1; // XFRC
                    self.out_ep[ep].ctl &= !(1 << 31);
                    raised = true;
                }
                if (w >> 17) & 0xF == 6 {
                    self.out_ep[0].int |= 1 << 3; // STUP
                    raised = true;
                }
                if raised {
                    self.update_irq(sys);
                }
                w
            }
            0x024 => self.rxfifo_depth,
            0x028 => self.nptxfifo,
            0x02C => {
                // GNPTXSTS: NPTXFSAV[15:0] space, queue top/depth 0.
                self.tx_space_words(0) & 0xFFFF
            }
            0x038 => self.gccfg,
            0x040 => self.gsnpsid(), // GSNPSID: dwc2 core-init gate
            0x048 => self.ghwcfg2(), // GHWCFG2: dwc2 ISR endpoint-loop bound
            0x03C => 0, // CID: informational only
            0x100 => 0, // HPTXFSIZ (host-only)
            // ---- host block (FHMOD=1 only; reads 0 in device mode) ----
            0x400 => {
                if self.host_mode() {
                    N_HC as u32 // HCSIZ: host channel count
                } else {
                    0
                }
            }
            0x440 => {
                if self.host_mode() {
                    self.hprt0()
                } else {
                    0
                }
            }
            // HAINT/HAINTMSK literals precede the channel range: at the
            // briefed DWC2 offsets (HAINT 0x520, HAINTMSK 0x524,
            // HCCHARn 0x500+n*0x20) they alias channel 1's first two
            // registers. The aggregate registers win; channel 1's
            // HCCHAR/HCINTMSK are shadowed (use ch0/ch2+ for transfers).
            0x520 => {
                if self.host_mode() {
                    self.haint()
                } else {
                    0
                }
            }
            0x524 => {
                if self.host_mode() {
                    self.haintmsk
                } else {
                    0
                }
            }
            o if (0x500..0x500 + (N_HC as u32) * 0x20).contains(&o) => {
                if self.host_mode() {
                    let ch = ((o - 0x500) / 0x20) as usize;
                    self.read_hc(ch, (o - 0x500) % 0x20)
                } else {
                    0
                }
            }
            0x104 => self.ptxfifo[0],
            0x108 => self.ptxfifo[1],
            0x10C => self.ptxfifo[2],
            // ---- device block ----
            0x800 => self.dcfg,
            0x804 => self.dctl,
            0x808 => self.dsts,
            0x810 => self.diepmsk,
            0x814 => self.doepmsk,
            0x818 => self.daint(),
            0x81C => self.daintmsk,
            0x828 => self.dvbusdis,
            0x82C => self.dvbuspulse,
            0x834 => self.die_pempmsk,
            0x834 => self.die_pempmsk,
            // ---- endpoint blocks ----
            o if (0x900..0x980).contains(&o) => {
                let ep = ((o - 0x900) / 0x20) as usize;
                if ep < N_EPS {
                    self.read_ep_in(sys, ep, (o - 0x900) % 0x20)
                } else {
                    0
                }
            }
            o if (0xB00..0xB80).contains(&o) => {
                let ep = ((o - 0xB00) / 0x20) as usize;
                if ep < N_EPS {
                    self.read_ep_out(sys, ep, (o - 0xB00) % 0x20)
                } else {
                    0
                }
            }
            0xE00 => self.pcgcctl,
            // ---- FIFO window (offset from slot base 0x50000000) ----
            // NOTE: the RXFIFO pop is pop-per-ACCESS-WIDTH, not pop-4-words:
            // the generic bus layer merges sub-word accesses (a guest byte
            // load arrives here as a full-word read of the aligned word).
            // Popping 4 bytes per access would eat the next 3 queued bytes
            // every time firmware reads one byte — observed as SETUP bytes
            // vanishing (REQ 0680 re-read as zeros) whenever the guest
            // mixed byte and word accesses to FIFO0.
            o if (0x1000..0x5000).contains(&o) => {
                let ep = ((o - 0x1000) / 0x1000) as usize;
                let sub = (o - 0x1000) % 0x1000;
                if ep >= N_EPS || sub != 0 {
                    return 0;
                }
                if ep == 0 {
                    // Host mode: DFIFO reads pop completed IN bytes;
                    // device mode: RXFIFO pop (see below).
                    if self.host_mode() {
                        let n = crate::system::periph_access_width().unwrap_or(4).min(4);
                        let mut v = 0u32;
                        for i in 0..n {
                            if let Some(b) = self.host_fifo.pop_front() {
                                v |= (b as u32) << (8 * i);
                            } else {
                                break;
                            }
                        }
                        return v;
                    }
                    // RXFIFO pop (LE, zero-padded tail). Width-aware: the
                    // bus layer passes the access width through `size`, and
                    // the FIFO POP MUST consume exactly that many bytes —
                    // popping a whole word on every access (even a byte
                    // load, which the bus layer widens to a full-word model
                    // read) eats queued bytes the guest never asked for.
                    let n = crate::system::periph_access_width().unwrap_or(4).min(4);
                    let mut v = 0u32;
                    for i in 0..n {
                        if let Some(b) = self.rx_data.pop_front() {
                            v |= (b as u32) << (8 * i);
                        } else {
                            break;
                        }
                    }
                    v
                } else {
                    0 // TX FIFOs are write-only
                }
            }
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x000 => self.gotgctl = value,
            0x004 => self.gotgint &= !value, // W1C-ish
            0x008 => {
                self.gahbcfg = value;
                self.update_irq(sys);
            }
            0x00C => self.gusbcfg = value,
            0x010 => {
                // GRSTCTL: CSRST + TX/RX flush are action bits (self-clear).
                if value & 1 != 0 {
                    self.reset_core();
                    sys.p.nvic.borrow_mut().clear_pending(self.irq());
                    return;
                }
                if value & (1 << 5) != 0 {
                    // TXFFLSH: TXFNUM 0x10 flushes all.
                    let n = ((value >> 6) & 0x1F) as usize;
                    if n == 0x10 {
                        for f in self.tx_data.iter_mut() {
                            f.clear();
                        }
                        self.in_ready = Default::default();
                    } else if n < N_EPS {
                        self.tx_data[n].clear();
                        self.in_ready[n] = None;
                    }
                }
                if value & (1 << 4) != 0 {
                    self.rx_status.clear();
                    self.rx_xfrc.clear();
                    self.rx_data.clear();
                }
                self.grstctl = value & !(1 | (1 << 4) | (1 << 5));
            }
            // GINTSTS: W1C event bits (RO computed bits unaffected).
            0x014 => {
                self.gint_sticky &= !value;
                self.update_irq(sys);
            }
            0x018 => {
                self.gintmsk = value;
                self.update_irq(sys);
            }
            0x024 => self.rxfifo_depth = value,
            0x028 => self.nptxfifo = value,
            0x038 => self.gccfg = value,
            0x104 => self.ptxfifo[0] = value,
            0x108 => self.ptxfifo[1] = value,
            0x10C => self.ptxfifo[2] = value,
            // ---- host block writes (FHMOD=1 only; ignored in device mode) ----
            0x440 => {
                if self.host_mode() && value & HPR_RST != 0 {
                    self.hprt_reset_at = Some(
                        crate::system::instruction_count() + HPR_RST_DELAY,
                    );
                }
            }
            0x524 => {
                if self.host_mode() {
                    self.haintmsk = value;
                    self.update_irq(sys);
                }
            }
            o if (0x500..0x500 + (N_HC as u32) * 0x20).contains(&o) => {
                if self.host_mode() {
                    let ch = ((o - 0x500) / 0x20) as usize;
                    self.write_hc(sys, ch, (o - 0x500) % 0x20, value);
                }
            }
            0x800 => self.dcfg = value,
            0x804 => {
                let prev = self.dctl;
                // RWUSIG (bit 0, remote-wakeup signaling): set while
                // suspended clears SUSPSTS (resume path) — silicon wakes
                // on the host's resume. RWUSIG self-holds until firmware
                // clears it; the SOF tick resumes on the next tick.
                if value & 1 != 0 && self.dsts & 1 != 0 {
                    self.dsts &= !1; // exit suspend via remote wakeup
                    self.gint_sticky |= 1 << 31; // WKUPINT (resume observed)
                    self.update_irq(sys);
                }
                self.dctl = value;
                // CGNPINNAK (bit 8): release deferred IN transfers.
                if prev & (1 << 7) != 0 && value & (1 << 8) != 0 {
                    self.dctl &= !(1 << 7);
                    for ep in 0..N_EPS {
                        if self.in_ep[ep].ctl & (1 << 31) != 0 && self.in_ready[ep].is_none() && !self.in_stall[ep] {
                            self.in_send(sys, ep);
                        }
                    }
                }
            }
            0x810 => {
                self.diepmsk = value;
                self.update_irq(sys);
            }
            0x814 => {
                self.doepmsk = value;
                self.update_irq(sys);
            }
            0x81C => {
                self.daintmsk = value;
                self.update_irq(sys);
            }
            0x828 => self.dvbusdis = value,
            0x82C => self.dvbuspulse = value,
            0x834 => {
                self.die_pempmsk = value;
                self.update_irq(sys);
            }
            o if (0x900..0x980).contains(&o) => {
                let ep = ((o - 0x900) / 0x20) as usize;
                if ep < N_EPS {
                    self.write_ep_in(sys, ep, (o - 0x900) % 0x20, value);
                }
            }
            o if (0xB00..0xB80).contains(&o) => {
                let ep = ((o - 0xB00) / 0x20) as usize;
                if ep < N_EPS {
                    self.write_ep_out(sys, ep, (o - 0xB00) % 0x20, value);
                }
            }
            0xE00 => self.pcgcctl = value,
            // ---- FIFO window ----
            o if (0x1000..0x5000).contains(&o) => {
                let ep = ((o - 0x1000) / 0x1000) as usize;
                let sub = (o - 0x1000) % 0x1000;
                if ep >= N_EPS || sub != 0 {
                    return;
                }
                if self.host_mode() {
                    // DMA mode: OUT data comes from guest RAM at HDMA
                    // (pre-staged at arm); DFIFO writes move nothing on
                    // silicon's DMA path, so stage nothing here.
                    if self.gahbcfg & GAHB_DMAEN != 0 {
                        self.update_irq(sys);
                        return;
                    }
                    // DFIFO write: stage LE bytes into the first armed
                    // OUT channel for the harness to drain. No armed OUT
                    // channel — the bytes go nowhere (lenient drop; a
                    // broken guest program reads back empty drains).
                    for c in self.hc.iter_mut() {
                        if c.armed && c.ch & HC_EPDIR == 0 {
                            for i in 0..4 {
                                if c.out_staged.len() < USB_QUEUE_CAP {
                                    c.out_staged.push_back(((value >> (8 * i)) & 0xFF) as u8);
                                }
                            }
                            break;
                        }
                    }
                    self.update_irq(sys);
                    return;
                }
                // Word push into the addressed TX FIFO (LE bytes).
                for i in 0..4 {
                    if self.tx_data[ep].len() < USB_QUEUE_CAP {
                        self.tx_data[ep].push_back(((value >> (8 * i)) & 0xFF) as u8);
                    }
                }
                // EPENA-before-data guests complete here, when the
                // push reaches XFRSIZ (see in_send deferral).
                if self.in_pending[ep] {
                    self.in_send(sys, ep);
                }
                self.update_irq(sys);
            }
            _ => {}
        }
    }
}

/// One 0x1000 page of a fragmented FS seat (see UsbFs::new_rc): forwards
/// accesses to the shared core at `off_base + offset`, so a FIFO page
/// seated at 0x50002000 still drives model offset 0x2000 (EP1 DFIFO).
/// Tick forwards too (idempotent at a fixed instruction count: SOF
/// advances by elapsed delta, port-reset clears once), so ticking the
/// core once per fragment slot is harmless.
pub struct UsbFsFrag {
    core: std::rc::Rc<std::cell::RefCell<UsbFs>>,
    off_base: u32,
}

impl UsbFsFrag {
    pub fn new(core: std::rc::Rc<std::cell::RefCell<UsbFs>>, off_base: u32) -> Box<dyn Peripheral> {
        Box::new(Self { core, off_base })
    }

    pub fn core_rc(&self) -> std::rc::Rc<std::cell::RefCell<UsbFs>> {
        self.core.clone()
    }
}

impl Peripheral for UsbFsFrag {
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        let mut c = self.core.borrow_mut();
        c.read(sys, self.off_base + offset)
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        let mut c = self.core.borrow_mut();
        c.write(sys, self.off_base + offset, value);
    }

    fn tick(&mut self, sys: &System) {
        let mut c = self.core.borrow_mut();
        c.tick(sys);
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::UsbFs;
    use crate::peripherals::Peripheral;

    // Model-level EP0 IN roundtrip through the real map: program FIFO
    // sizes, arm a 4-byte IN transfer, enable, take the blob. No guest.
    #[test]
    fn ep0_in_roundtrip() {
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        // Find the USB slot like lib.rs does and drive it directly.
        let mut found = false;
        for slot in &sys.p.peripherals {
            if slot.start == 0x5000_0000 {
                found = true;
                let mut u = slot.peripheral.borrow_mut();
                let usb = u.as_any_mut().downcast_mut::<UsbFs>().unwrap();
                usb.write(sys, 0x028, 0x00400040); // GNPTXFSIZ depth 64
                usb.write(sys, 0x910, 4 | (1 << 19)); // DIEPTSIZ0: 4B,1pkt
                // FIFO push "Hi!\0" (word LE).
                usb.write(sys, 0x1000, 0x00216948);
                // EPENA (keep USBACTEP/CNAK shape simple: just set bit31).
                let ctl = usb.read(sys, 0x900);
                usb.write(sys, 0x900, ctl | (1 << 26) | (1 << 31));
                assert_eq!(usb.in_status(0), 1, "IN data ready");
                assert_eq!(usb.take_in(0), vec![0x48, 0x69, 0x21, 0x00]);
                assert_eq!(usb.in_status(0), 0, "drained");
                // XFRC latched on the endpoint.
                assert_ne!(usb.read(sys, 0x908) & 1, 0, "XFRC set");
            }
        }
        assert!(found, "USB slot registered in new_wasm map");
    }

    // SOF generation keys off the enumerated SESSION, not the ENUMDNE
    // sticky bit: drivers W1C-clear ENUMDNE on entry (ChibiOS handler
    // writes back GINTSTS&GINTMSK) and silicon SOF frames continue.
    #[test]
    fn sof_continues_after_enumdne_cleared() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        for slot in &sys.p.peripherals {
            if slot.start == 0x5000_0000 {
                let mut u = slot.peripheral.borrow_mut();
                let usb = u.as_any_mut().downcast_mut::<UsbFs>().unwrap();
                usb.host_enumerated(sys);
                crate::system::INSTRUCTION_COUNT.fetch_add(200_000, Ordering::Relaxed);
                usb.tick(sys);
                assert_ne!(usb.read(sys, 0x014) & (1 << 3), 0, "SOF latched after enumerated");
                usb.write(sys, 0x014, 0xFFFF_FFFF); // W1C clear all (incl ENUMDNE)
                assert_eq!(usb.read(sys, 0x014) & (1 << 13), 0, "ENUMDNE cleared by W1C");
                crate::system::INSTRUCTION_COUNT.fetch_add(200_000, Ordering::Relaxed);
                usb.tick(sys);
                assert_ne!(usb.read(sys, 0x014) & (1 << 3), 0, "SOF continues after ENUMDNE clear");
                return;
            }
        }
        panic!("USB slot missing");
    }

    #[test]
    fn csrst_self_clears_and_flushes() {
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        for slot in &sys.p.peripherals {
            if slot.start == 0x5000_0000 {
                let mut u = slot.peripheral.borrow_mut();
                let usb = u.as_any_mut().downcast_mut::<UsbFs>().unwrap();
                usb.write(sys, 0x1000, 0xDEADBEEF);
                usb.inject_setup(sys, &[0, 1, 2, 3, 4, 5, 6, 7]);
                usb.write(sys, 0x010, 1); // CSRST
                assert_eq!(usb.read(sys, 0x010) & 1, 0, "CSRST self-clears");
                assert_eq!(usb.in_status(0), 0, "queues flushed");
                assert_eq!(usb.read(sys, 0x014) & (1 << 12), 0, "no USBRST yet");
                return;
            }
        }
        panic!("USB slot missing");
    }

    /// Bus reset (host_reset) preserves firmware-programmed config
    /// (GINTMSK/GAHBCFG/FIFO depth/EP MPSIZ) while clearing session
    /// state (queues, EP enables, address) and latching USBRST —
    /// silicon does not clear core config on bus reset (only CSRST
    /// does, pinned by csrst_self_clears_and_flushes above).
    #[test]
    fn bus_reset_preserves_config_clears_session() {
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        for slot in &sys.p.peripherals {
            if slot.start == 0x5000_0000 {
                let mut u = slot.peripheral.borrow_mut();
                let usb = u.as_any_mut().downcast_mut::<UsbFs>().unwrap();
                // Program config + session state.
                usb.write(sys, 0x018, 0x0000_1234); // GINTMSK
                usb.write(sys, 0x008, 0x0000_00F1); // GAHBCFG
                usb.write(sys, 0x028, 0x00400040); // GNPTXFSIZ depth 64
                usb.write(sys, 0x900, (1 << 15) | 17); // DIEPCTL0: USBACTEP | MPSIZ 17
                let ctl1_before = usb.read(sys, 0x920); // DIEPCTL1
                usb.write(sys, 0x920, ctl1_before | (33 << 0) | (1 << 31)); // MPSIZ 33 + EPENA
                usb.inject_setup(sys, &[0, 1, 2, 3, 4, 5, 6, 7]); // session RX state
                usb.host_reset(sys);
                // Config preserved.
                assert_eq!(usb.read(sys, 0x018), 0x0000_1234, "GINTMSK preserved");
                assert_eq!(usb.read(sys, 0x008), 0x0000_00F1, "GAHBCFG preserved");
                assert_eq!(usb.read(sys, 0x028), 0x00400040, "GNPTXFSIZ preserved");
                assert_eq!(usb.read(sys, 0x900) & 0x7FF, 17, "EP0 MPSIZ preserved");
                // Session cleared: EP1 enable gone, MPSIZ kept, USBRST set.
                assert_eq!(usb.read(sys, 0x920) & (1 << 31), 0, "EP1 EPENA cleared");
                assert_eq!(usb.read(sys, 0x920) & 0x7FF, 33, "EP1 MPSIZ preserved");
                assert_ne!(usb.read(sys, 0x014) & (1 << 12), 0, "USBRST latched");
                assert_eq!(usb.in_status(0), 0, "no stale IN");
                return;
            }
        }
        panic!("USB slot missing");
    }

    #[test]
    fn stall_handshake_set_and_clear_both_directions() {
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        for slot in &sys.p.peripherals {
            if slot.start == 0x5000_0000 {
                let mut u = slot.peripheral.borrow_mut();
                let usb = u.as_any_mut().downcast_mut::<UsbFs>().unwrap();
                // IN: STALL bit set + EPENA stalls instead of moving data.
                usb.write(sys, 0x1000, 0xAABBCCDD); // TX FIFO has bytes
                usb.write(sys, 0x910, 4 | (1 << 19)); // DIEPTSIZ0: 4B,1pkt
                let ctl = usb.read(sys, 0x900);
                usb.write(sys, 0x900, ctl | (1 << 21) | (1 << 31)); // STALL+EPENA
                assert_eq!(usb.in_status(0), 2, "IN STALL reported");
                assert_eq!(usb.read(sys, 0x908) & 1, 0, "no XFRC on STALL");
                // Clearing STALL resumes: next EPENA completes normally.
                // (The stalled EPENA stayed armed — the STALL write only
                // reported the handshake, it did not consume the enable —
                // so plain EPENA (already set in ctl2) with STALL cleared
                // is a fresh edge only if EPENA toggles: drop it first,
                // then re-arm explicitly, like firmware re-arming after
                // the stall clears.)
                let ctl2 = usb.read(sys, 0x900) & !(1 << 21);
                usb.write(sys, 0x900, ctl2 & !(1 << 31)); // drop stale EPENA
                usb.write(sys, 0x910, 4 | (1 << 19)); // re-arm 4B,1pkt
                usb.write(sys, 0x900, ctl2 | (1 << 31));
                assert_eq!(usb.in_status(0), 1, "IN data ready after clear");
                assert_eq!(usb.take_in(0).len(), 4, "stalled bytes not lost");
                // OUT: STALL bit set makes inject_out report stall, move nothing.
                let octl = usb.read(sys, 0xB00);
                usb.write(sys, 0xB00, octl | (1 << 21)); // STALL EP0-OUT
                usb.write(sys, 0xB10, (1 << 19) | 64); // arm 64B OUT
                usb.inject_out(sys, 0, &[1, 2, 3, 4]);
                assert_eq!(usb.out_status(0), 2, "OUT STALL reported");
                assert_eq!(usb.in_status(0), 2, "STALL visible on IN status too");
                assert!(usb.rx_status.is_empty(), "stalled OUT queued nothing");
                // Clearing resumes normal reception.
                let octl2 = usb.read(sys, 0xB00) & !(1 << 21);
                usb.write(sys, 0xB00, octl2);
                usb.inject_out(sys, 0, &[1, 2, 3, 4]);
                assert_eq!(usb.out_status(0), 0, "OUT clear resumes");
                assert!(!usb.rx_status.is_empty(), "normal OUT queues again");
                return;
            }
        }
        panic!("USB slot missing");
    }

    #[test]
    fn setup_packet_clears_ep0_stall() {
        // DWC2: receiving a SETUP packet clears EP0 STALL (both dirs) in
        // hardware — the guest never writes the bit clear itself (ST HAL
        // DataOutStage leaves EP0 IN stalled after a control read, and
        // the next SETUP must recover it: Pybricks prime enumeration).
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        for slot in &sys.p.peripherals {
            if slot.start == 0x5000_0000 {
                let mut u = slot.peripheral.borrow_mut();
                let usb = u.as_any_mut().downcast_mut::<UsbFs>().unwrap();
                // Stall both EP0 directions the way firmware does.
                let ctl = usb.read(sys, 0x900);
                usb.write(sys, 0x900, ctl | (1 << 21)); // DIEPCTL0 STALL
                let octl = usb.read(sys, 0xB00);
                usb.write(sys, 0xB00, octl | (1 << 21)); // DOEPCTL0 STALL
                assert_eq!(usb.in_status(0), 2, "IN STALL latched");
                assert_eq!(usb.out_status(0), 2, "OUT STALL latched");
                // A SETUP packet clears both, in the handshake state and
                // in the guest-visible CTL readbacks.
                usb.inject_setup(sys, &[0x80, 6, 0, 2, 0, 0, 9, 0]);
                assert_eq!(usb.in_status(0), 0, "SETUP cleared IN stall");
                assert_eq!(usb.out_status(0), 0, "SETUP cleared OUT stall");
                assert_eq!(usb.read(sys, 0x900) & (1 << 21), 0, "DIEPCTL0 STALL bit cleared");
                assert_eq!(usb.read(sys, 0xB00) & (1 << 21), 0, "DOEPCTL0 STALL bit cleared");
                return;
            }
        }
        panic!("USB slot missing");
    }

    #[test]
    fn rxfifo_pop_consumes_access_width_only() {
        // Regression: the bus layer widens sub-word guest accesses to
        // full-word model reads. The RXFIFO pop used to consume 4 bytes per
        // access regardless, so a guest byte-load of FIFO0 ate the next 3
        // queued bytes — SETUP packets vanished whenever firmware mixed
        // byte and word accesses (observed: REQ 0680 handled, reply read
        // as zeros). Width 1 pops 1 byte, width 4 pops 4.
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        for slot in &sys.p.peripherals {
            if slot.start == 0x5000_0000 {
                let mut u = slot.peripheral.borrow_mut();
                let usb = u.as_any_mut().downcast_mut::<UsbFs>().unwrap();
                usb.inject_setup(sys, &[0xAA, 0xBB, 0xCC, 0xDD, 0x11, 0x22, 0x33, 0x44]);
                // Byte access pops exactly one byte (low byte of the word).
                crate::system::set_access_width(1);
                assert_eq!(usb.read(sys, 0x1000) & 0xFF, 0xAA, "byte pop 1");
                crate::system::set_access_width(1);
                assert_eq!(usb.read(sys, 0x1000) & 0xFF, 0xBB, "byte pop 2");
                // Word access pops the next whole word (CC DD 11 22 LE).
                crate::system::set_access_width(4);
                assert_eq!(usb.read(sys, 0x1000), 0x2211_DDCC, "word pop continues queue");
                crate::system::set_access_width(4);
                return;
            }
        }
        panic!("USB slot missing");
    }

    #[test]
    fn hs_block_enum_reports_hs_speed_and_roundtrips() {
        use super::{USB_HS_BASE, USB_HS_IRQ};
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        // Both blocks registered, distinct windows.
        let mut saw_fs = false;
        let mut saw_hs = false;
        for slot in &sys.p.peripherals {
            if slot.start == 0x5000_0000 {
                saw_fs = true;
            }
            if slot.start == USB_HS_BASE {
                saw_hs = true;
            }
        }
        assert!(saw_fs, "FS slot registered");
        assert!(saw_hs, "HS slot registered at 0x40040000");
        // HS enum reports HS speed (ENUMSPD 0b00), FS reports 0b11
        // (FS48 — RM0090 DSTS ENUMSPD tables; see host_enumerated).
        sys.p.usb_hs_enumerated(sys);
        let hs_dsts = sys.p.read(sys, USB_HS_BASE + 0x808, 4);
        assert_eq!(hs_dsts & 6, 0, "HS ENUMSPD=HS, got {hs_dsts:#x}");
        assert_ne!(sys.p.read(sys, USB_HS_BASE + 0x014, 4) & (1 << 13), 0, "HS ENUMDNE latched");
        sys.p.usb_enumerated(sys);
        let fs_dsts = sys.p.read(sys, 0x5000_0000 + 0x808, 4);
        assert_eq!(fs_dsts & 6, 6, "FS ENUMSPD=FS, got {fs_dsts:#x}");
        // HS MMIO round-trip through the window: program EP0 TX size,
        // push a word, EPENA, take the blob via the HS host API.
        sys.p.write(sys, USB_HS_BASE + 0x028, 4, 0x00400040);
        sys.p.write(sys, USB_HS_BASE + 0x910, 4, 4 | (1 << 19));
        sys.p.write(sys, USB_HS_BASE + 0x1000, 4, 0x00216948);
        let ctl = sys.p.read(sys, USB_HS_BASE + 0x900, 4);
        sys.p.write(sys, USB_HS_BASE + 0x900, 4, ctl | (1 << 26) | (1 << 31));
        assert_eq!(sys.p.usb_hs_in_status(0), 1, "HS IN data ready");
        assert_eq!(sys.p.usb_hs_take_in(0), vec![0x48, 0x69, 0x21, 0x00]);
        // HS IRQ line is 77, independent of the FS line (67).
        assert_eq!(USB_HS_IRQ, 77, "HS IRQ number");
        // FS block untouched by the HS session.
        assert_eq!(sys.p.usb_in_status(0), 0, "FS IN idle while HS runs");
    }

    #[test]
    fn hs_microframes_tick_8x_with_eopf_at_roll() {
        use super::USB_HS_BASE;
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        sys.p.usb_hs_enumerated(sys);
        // One FS frame of ticks = 8 HS microframes: EOPF latches at the
        // roll, uframe counts 0..7, FNSOF frame number advances by 1.
        // (Parallel cargo threads share INSTRUCTION_COUNT, so read the
        // frame delta relatively — another thread's ticks only add whole
        // extra frames, never a partial one... except they CAN land
        // mid-window. Pin the delta by snapshotting sof_last via two
        // back-to-back windows instead: first window syncs, second counts.)
        sys.p.peripherals.iter().for_each(|s| {
            if s.start == USB_HS_BASE {
                s.peripheral.borrow_mut().tick(sys);
            }
        });
        let f0 = sys.p.read(sys, USB_HS_BASE + 0x808, 4);
        crate::system::INSTRUCTION_COUNT
            .fetch_add(168_000, std::sync::atomic::Ordering::Relaxed);
        sys.p.peripherals.iter().for_each(|s| {
            if s.start == USB_HS_BASE {
                s.peripheral.borrow_mut().tick(sys);
            }
        });
        let f1 = sys.p.read(sys, USB_HS_BASE + 0x808, 4);
        let d = (((f1 >> 8) & 0x3FFF).wrapping_sub((f0 >> 8) & 0x3FFF)) & 0x3FFF;
        assert!(d >= 1, "HS frame advances per 168k, d={d}");
        assert_ne!(sys.p.read(sys, USB_HS_BASE + 0x014, 4) & (1 << 15), 0, "EOPF at roll");
        // FS block over the same window: exactly 1 frame, EOPF never sets
        // (FS has no microframes — the HS detail stays on the HS block).
        sys.p.usb_enumerated(sys);
        crate::system::INSTRUCTION_COUNT
            .fetch_add(168_000, std::sync::atomic::Ordering::Relaxed);
        sys.p.peripherals.iter().for_each(|s| {
            if s.start == 0x5000_0000 {
                s.peripheral.borrow_mut().tick(sys);
            }
        });
        assert_eq!(sys.p.read(sys, 0x5000_0000 + 0x014, 4) & (1 << 15), 0, "no EOPF on FS");
    }

    #[test]
    fn ulpi_rate_report_matches_personality() {
        use super::USB_HS_BASE;
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        // Reserved field of GUSBCFG carries the rate (480 HS / 12 FS).
        assert_eq!((sys.p.read(sys, USB_HS_BASE + 0x00C, 4) >> 20) & 0xFFF, 480, "HS rate field = 480");
        assert_eq!((sys.p.read(sys, 0x5000_0000 + 0x00C, 4) >> 20) & 0xFFF, 12, "FS rate field = 12");
        assert_eq!(sys.p.usb_ulpi_rate(), 12, "FS ulpi_rate 12");
        assert_eq!(sys.p.usb_hs_ulpi_rate(), 480, "HS ulpi_rate 480");
        assert_eq!(sys.p.usb_hs_uframe(), 0, "uframe 0 pre-tick");
    }

    #[test]
    fn sof_ticks_at_1khz_while_enumerated() {
        use super::USB_HS_BASE;
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        // Unenumerated: no SOF no matter how long the clock runs.
        sys.p.write(sys, 0x5000_0000 + 0x018, 4, 0);
        for _ in 0..10 {
            sys.p.peripherals.iter().for_each(|s| {
                if s.start == 0x5000_0000 {
                    s.peripheral.borrow_mut().tick(sys);
                }
            });
            crate::system::INSTRUCTION_COUNT
                .fetch_add(200_000, std::sync::atomic::Ordering::Relaxed);
        }
        assert_eq!(sys.p.read(sys, 0x5000_0000 + 0x014, 4) & (1 << 3), 0, "no SOF before enum");
        // Enumerate: SOF latches within one frame window + FNSOF advances.
        sys.p.usb_enumerated(sys);
        let f0 = sys.p.read(sys, 0x5000_0000 + 0x808, 4);
        crate::system::INSTRUCTION_COUNT
            .fetch_add(200_000, std::sync::atomic::Ordering::Relaxed);
        sys.p.peripherals.iter().for_each(|s| {
            if s.start == 0x5000_0000 {
                s.peripheral.borrow_mut().tick(sys);
            }
        });
        assert_ne!(sys.p.read(sys, 0x5000_0000 + 0x014, 4) & (1 << 3), 0, "SOF latched");
        let f1 = sys.p.read(sys, 0x5000_0000 + 0x808, 4);
        assert_ne!((f0 >> 8) & 0x3FFF, (f1 >> 8) & 0x3FFF, "FNSOF advanced");
        // W1C clear works.
        sys.p.write(sys, 0x5000_0000 + 0x014, 4, 1 << 3);
        assert_eq!(sys.p.read(sys, 0x5000_0000 + 0x014, 4) & (1 << 3), 0, "SOF W1C clears");
        let _ = USB_HS_BASE;
    }

    #[test]
    fn vbus_unplug_suspends_and_replug_needs_reset() {
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        sys.p.usb_enumerated(sys);
        // Unplug: BSVLD clears, SEDET latches, SUSPSTS sets, SOF stops.
        sys.p.usb_set_vbus(sys, false);
        assert_eq!(sys.p.read(sys, 0x5000_0000, 4) & (1 << 19), 0, "BSVLD clear on unplug");
        assert_ne!(sys.p.read(sys, 0x5000_0000 + 0x004, 4) & (1 << 2), 0, "SEDET latched");
        assert_ne!(sys.p.read(sys, 0x5000_0000 + 0x808, 4) & 1, 0, "SUSPSTS set");
        crate::system::INSTRUCTION_COUNT
            .fetch_add(500_000, std::sync::atomic::Ordering::Relaxed);
        sys.p.peripherals.iter().for_each(|s| {
            if s.start == 0x5000_0000 {
                s.peripheral.borrow_mut().tick(sys);
            }
        });
        // Re-plug: SEDET path clears, but the session stays suspended
        // until firmware re-enumerates (USBRST path).
        sys.p.usb_set_vbus(sys, true);
        assert_ne!(sys.p.read(sys, 0x5000_0000, 4) & (1 << 19), 0, "BSVLD back on replug");
        assert_ne!(sys.p.read(sys, 0x5000_0000 + 0x808, 4) & 1, 0, "still suspended until reset");
        sys.p.usb_reset(sys);
        sys.p.usb_enumerated(sys);
        assert_eq!(sys.p.read(sys, 0x5000_0000 + 0x808, 4) & 1, 0, "fresh session runs");
    }

    #[test]
    fn internal_dma_moves_count_without_fifo_writes() {
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        // DMAEN on (GAHBCFG bit 5): IN EPENA attributes the move to DMA.
        sys.p.write(sys, 0x5000_0000 + 0x008, 4, (1 << 5) | 1);
        sys.p.write(sys, 0x5000_0000 + 0x028, 4, 0x00400040);
        sys.p.write(sys, 0x5000_0000 + 0x910, 4, 4 | (1 << 19));
        sys.p.write(sys, 0x5000_0000 + 0x1000, 4, 0x00216948);
        let ctl = sys.p.read(sys, 0x5000_0000 + 0x900, 4);
        sys.p.write(sys, 0x5000_0000 + 0x900, 4, ctl | (1 << 26) | (1 << 31));
        assert_eq!(sys.p.usb_in_status(0), 1, "IN ready");
        assert_eq!(sys.p.usb_take_in(0), vec![0x48, 0x69, 0x21, 0x00]);
        let (moved_in, _) = sys.p.usb_dma_progress(0);
        assert_eq!(moved_in, 4, "DMA counted the 4-byte IN move");
        // OUT completion latches the count into the EP DMA register.
        sys.p.write(sys, 0x5000_0000 + 0xB10, 4, (1 << 19) | 64);
        sys.p.usb_inject_out(sys, 0, &[1, 2, 3, 4]);
        assert_eq!(sys.p.read(sys, 0x5000_0000 + 0xB14, 4), 4, "DOEPDMA latched OUT count");
        // DMAEN off: moves stop counting (same contract, CPU-attributed).
        sys.p.write(sys, 0x5000_0000 + 0x008, 4, 1);
        sys.p.write(sys, 0x5000_0000 + 0x910, 4, 4 | (1 << 19));
        sys.p.write(sys, 0x5000_0000 + 0x1000, 4, 0x00216948);
        let ctl2 = sys.p.read(sys, 0x5000_0000 + 0x900, 4);
        sys.p.write(sys, 0x5000_0000 + 0x900, 4, (ctl2 | (1 << 26) | (1 << 31)) & !(1 << 31) | (1 << 31));
        let (moved_in2, _) = sys.p.usb_dma_progress(0);
        assert_eq!(moved_in2, 4, "counter frozen with DMAEN off");
    }

    #[test]
    fn oepint_asserts_on_stup_only_int() {
        // Regression (PYBV11): DOEPINT0 = STUP only (bit3), DOEPMSK=0xB,
        // DAINTMSK bit16 set -> GINTSTS.OEPINT (bit19) must assert. The
        // old `(int & msk) & daint_bit` composition computed
        // (8 & 0xB) & 1 == 0 and OEPINT never fired, so TinyUSB never
        // saw EP0 SETUPs (guest handler beq'd past the DAINT loop).
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x814, 0xB); // DOEPMSK: XFRC|EPDISD|STUP
            usb.write(sys, 0x81C, 1 << 16); // DAINTMSK: OUT0 (SVD: DAINTMSK@0x81C)
            usb.write(sys, 0x018, 1 << 19); // GINTMSK: OEPINT
            usb.write(sys, 0x008, 1); // GAHBCFG: global int unmask
            usb.inject_setup(sys, &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00]);
            // STUP deferred until the SETUP status word is popped
            // (HAL services OEPINT before the RXFLVL pop in one
            // invocation; pre-set STUP dispatched an empty setup).
            assert_eq!(usb.read(sys, 0x014) & (1 << 19), 0, "OEPINT clear before GRXSTSP pop");
            assert_eq!(usb.read(sys, 0x020), (6 << 17) | (8 << 4), "SETUP status word popped");
            assert_ne!(usb.read(sys, 0x014) & (1 << 19), 0, "OEPINT asserts on STUP after pop");
        });
    }

    #[test]
    fn in_epena_before_fifo_data_defers_until_filled() {
        // TinyUSB dcd_edpt_xfer arms EPENA before pushing payload
        // bytes (TSIZ -> DIEPCTL EPENA -> FIFO words). The transfer
        // must complete on the push that reaches XFRSIZ, not at EPENA
        // with an empty blob + premature XFRC.
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x028, 0x0040_0040); // GNPTXFSIZ depth 64
            usb.write(sys, 0x910, 8 | (1 << 19)); // DIEPTSIZ0: 8 bytes, 1 pkt
            let ctl = usb.read(sys, 0x900);
            usb.write(sys, 0x900, ctl | (1 << 31)); // EPENA, no FIFO data yet
            assert_eq!(usb.in_status(0), 0, "not complete before data lands");
            assert_eq!(usb.read(sys, 0x908) & 1, 0, "no premature XFRC");
            usb.write(sys, 0x1000, 0x4433_2211); // DFIFO word 0
            assert_eq!(usb.in_status(0), 0, "still short (4/8 bytes)");
            usb.write(sys, 0x1000, 0x8877_6655); // DFIFO word 1 -> complete
            assert_eq!(usb.in_status(0), 1, "complete when XFRSIZ reached");
            assert_eq!(usb.take_in(0), vec![0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
            assert_ne!(usb.read(sys, 0x908) & 1, 0, "XFRC after completion");
        });
    }

    #[test]
    fn gnptxsts_reports_programmed_depth() {
        // GNPTXFSIZ layout: [31:16]=start addr, [15:0]=depth. The old
        // tx_depth_words took the start field (0x20) as depth, so
        // GNPTXSTS/DIEPTXFSTS reported 32 words for a 128-word FIFO.
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x028, 0x0020_0080); // GNPTXFSIZ: start 32, depth 128
            assert_eq!(usb.read(sys, 0x02C), 128, "GNPTXSTS space = programmed depth");
            usb.write(sys, 0x104, 0x0040_0020); // DIEPTXF1: start 64, depth 32
            assert_eq!(usb.read(sys, 0x918) & 0xFFFF, 128, "EP0 DTXFSTS still GNPTX depth");
            let ep1sts = usb.read(sys, 0x938) & 0xFFFF; // DIEPTXFSTS1 (ep1 block +0x18)
            assert_eq!(ep1sts, 32, "EP1 DTXFSTS = DIEPTXF1 depth");
        });
    }

    #[test]
    fn txfe_asserts_when_emp_masked_and_fifo_empty() {
        // PYBV11 (TinyUSB dwc2, FIFO mode): dcd_edpt_xfer arms EPENA +
        // DIEPEMPMSK[0] and the payload is pushed from the TXFE
        // interrupt. The model never composed DIEPINT.TXFE, so DAINT.IN0
        // and GINTSTS.IEPINT never asserted and the push never ran
        // (EP0 IN stalled armed). TXFE is read-only live status:
        // emp bit set + programmed depth + empty TX FIFO.
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x028, 0x0020_0080); // GNPTXFSIZ depth 128 (EP0)
            usb.write(sys, 0x81C, 1); // DAINTMSK: IN0
            // dcd_edpt_xfer arms EPENA + DIEPEMPMSK; TXFE needs both
            // (EPENA gate pinned by txfe_requires_epena).
            usb.write(sys, 0x910, 9 | (1 << 19)); // DIEPTSIZ0
            usb.write(sys, 0x900, 1 << 31); // EPENA (deferred: no data yet)
            assert_eq!(usb.read(sys, 0x908) & (1 << 7), 0, "no TXFE before emp");
            usb.write(sys, 0x834, 1); // DIEPEMPMSK[0]
            assert_ne!(usb.read(sys, 0x908) & (1 << 7), 0, "TXFE on emp + empty");
            assert_ne!(usb.read(sys, 0x818) & 1, 0, "DAINT.IN0 on TXFE");
            assert_ne!(usb.read(sys, 0x014) & (1 << 18), 0, "GINTSTS.IEPINT on TXFE");
            // A DFIFO push makes the FIFO non-empty: TXFE drops.
            usb.write(sys, 0x1000, 0xAABB_CCDD);
            assert_eq!(usb.read(sys, 0x908) & (1 << 7), 0, "TXFE drops when non-empty");
            // W1C ack of bit7 must not stick (read-only status).
            usb.write(sys, 0x908, 1 << 7);
            assert_eq!(usb.read(sys, 0x908) & (1 << 7), 0, "still dropped (non-empty)");
            // Clearing emp drops TXFE even with data drained.
            usb.tx_data[0].clear();
            usb.write(sys, 0x834, 0);
            assert_eq!(usb.read(sys, 0x908) & (1 << 7), 0, "no TXFE without emp");
            usb.write(sys, 0x834, 1);
            assert_ne!(usb.read(sys, 0x908) & (1 << 7), 0, "TXFE back: emp + empty");
        });
    }

    #[test]
    fn txfe_reasserts_after_completion_drains_fifo() {
        // Push loops write ceil(len/4) words: an 18-byte packet lands
        // as 20 FIFO bytes. Completion must drain the pad too, or
        // FIFO-empty TXFE never re-asserts for the next transfer
        // (PYBV11 cfg9 SETUP timed out after a good devdesc).
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x028, 0x0020_0080); // GNPTXFSIZ depth 128
            usb.write(sys, 0x81C, 1); // DAINTMSK IN0
            usb.write(sys, 0x834, 1); // DIEPEMPMSK[0]
            usb.write(sys, 0x910, 18 | (1 << 19)); // DIEPTSIZ0: 18B, 1 pkt
            let ctl = usb.read(sys, 0x900);
            usb.write(sys, 0x900, ctl | (1 << 31)); // EPENA before data
            assert_eq!(usb.in_status(0), 0, "deferred until pushed");
            for i in 0..5u32 {
                usb.write(sys, 0x1000, 0x4040_4040 + i); // 20B pushed
            }
            assert_eq!(usb.in_status(0), 1, "complete at XFRSIZ");
            assert_eq!(usb.take_in(0).len(), 18, "blob is XFRSIZ bytes");
            assert_eq!(usb.read(sys, 0x02C), 128, "FIFO fully drained (pad gone)");
            // Completion auto-cleared EPENA: TXFE stays off until the
            // next transfer re-arms (EPENA gate, txfe_requires_epena)…
            assert_eq!(usb.read(sys, 0x908) & (1 << 7), 0, "no TXFE while disarmed");
            let ctl = usb.read(sys, 0x900);
            usb.write(sys, 0x900, ctl | (1 << 31)); // EPENA re-arm (deferred)
            assert_ne!(usb.read(sys, 0x908) & (1 << 7), 0, "TXFE re-asserts on re-arm");
        });
    }

    #[test]
    fn txfe_requires_epena() {
        // DWC2 TXFE generates only while the endpoint is enabled:
        // DIEPEMPMSK + empty FIFO with EPENA=0 must NOT assert TXFE
        // (no DIEPINT bit, no DAINT.IN, no GINTSTS.IEPINT). Without the
        // gate, a level TXFE after a completed control transfer makes
        // TinyUSB 9.2.9's dwc2 ISR push a stale zero buffer into the
        // FIFO while disarmed; the next arming then transmits those
        // staged zeros (CircuitPython 9.2.9 cfg9 = nine zero bytes).
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x028, 0x0020_0080); // GNPTXFSIZ depth 128 (EP0)
            usb.write(sys, 0x81C, 1); // DAINTMSK: IN0
            usb.write(sys, 0x834, 1); // DIEPEMPMSK[0]; EPENA still 0
            assert_eq!(usb.read(sys, 0x908) & (1 << 7), 0, "no TXFE while EPENA=0");
            assert_eq!(usb.read(sys, 0x818) & 1, 0, "no DAINT.IN0 while EPENA=0");
            assert_eq!(usb.read(sys, 0x014) & (1 << 18), 0, "no GINTSTS.IEPINT while EPENA=0");
            usb.write(sys, 0x910, 9 | (1 << 19)); // DIEPTSIZ0: 9B, 1 pkt
            usb.write(sys, 0x900, 1 << 31); // EPENA (deferred: no data yet)
            assert_ne!(usb.read(sys, 0x908) & (1 << 7), 0, "TXFE once EPENA set");
            assert_ne!(usb.read(sys, 0x818) & 1, 0, "DAINT.IN0 once EPENA set");
        });
    }

    #[test]
    fn out_tsiz_residue_decrements_and_epena_wins_over_epdis() {
        // PYBV11 EP3 OUT (TinyUSB dwc2 + STM32 HAL): EPStartXfer arms with
        // an RMW that ORs EPENA|CNAK onto the CTL readback (EPDIS=1 from
        // the open/disable state included) — enable must win and hardware
        // clears EPDIS. And HAL's DataOutStage computes the received
        // length as programmed_len - DOEPTSIZ.XFRSIZ residue, so the
        // residue must decrement per packet or the payload reads as a
        // zero-length packet and is dropped (EP0 masks this via the
        // GRXSTSP BCNT path; EP1-3 do not).
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0xB20, 64 | (1 << 15)); // DOEPCTL1: USBAEP|MPSIZ64
            usb.write(sys, 0xB30, 64 | (1 << 19)); // DOEPTSIZ1: XFRSIZ64 PKTCNT1
            usb.write(sys, 0xB20, 64 | (1 << 15) | (1 << 30) | (1 << 31) | (1 << 26));
            assert_ne!(usb.read(sys, 0xB20) & (1 << 31), 0, "EPENA wins over written EPDIS");
            assert_eq!(usb.read(sys, 0xB20) & (1 << 30), 0, "EPDIS cleared by enable");
            assert_eq!(usb.read(sys, 0xB28) & (1 << 1), 0, "no EPDISD on enable win");
            usb.inject_out(sys, 1, &[0xAA; 15]);
            let tsiz = usb.read(sys, 0xB30);
            assert_eq!(tsiz & 0x7_FFFF, 49, "XFRSIZ residue 64-15");
            assert_eq!((tsiz >> 19) & 0x1FF, 0, "PKTCNT drained");
            // FIFO-mode XFRC is deferred to the GRXSTSP pop (see
            // out_xfrc_defers_until_grxstsp_pop): pop, then XFRC.
            assert_eq!(usb.read(sys, 0xB28) & 1, 0, "XFRC deferred until pop");
            let _ = usb.read(sys, 0x020);
            assert_ne!(usb.read(sys, 0xB28) & 1, 0, "XFRC on short packet after pop");
            // EPDIS alone still disables.
            usb.write(sys, 0xB20, 64 | (1 << 30));
            assert_eq!(usb.read(sys, 0xB20) & (1 << 31), 0, "EPENA clear on sole EPDIS");
            assert_ne!(usb.read(sys, 0xB28) & (1 << 1), 0, "EPDISD on sole EPDIS");
        });
    }

    #[test]
    fn setup_pushes_data_then_complete_status_words() {
        // DWC2 silicon queues SETUP_DATA (PKTSTS=6, BCNT=8) followed by
        // SETUP_DATA_COMPLETE (PKTSTS=4, BCNT=0). dwc2 generations that
        // raise DCD_EVENT_SETUP_RECEIVED on the complete word (OpenMV's
        // TinyUSB fork) stall forever without it.
        with_fs_usb(|usb, sys| {
            usb.inject_setup(sys, &[0x80, 0x06, 0x00, 0x01, 0, 0, 64, 0]);
            let w1 = usb.read(sys, 0x020);
            assert_eq!((w1 >> 17) & 0xF, 6, "first word: SETUP data");
            assert_eq!((w1 >> 4) & 0x7FF, 8, "BCNT=8");
            assert_eq!(usb.read(sys, 0x1000) & 0xFF, 0x80, "setup byte0 in DFIFO");
            let _ = usb.read(sys, 0x1000); let _ = usb.read(sys, 0x1000); let _ = usb.read(sys, 0x1000);
            let _ = usb.read(sys, 0x1000); let _ = usb.read(sys, 0x1000); let _ = usb.read(sys, 0x1000);
            let _ = usb.read(sys, 0x1000);
            let w2 = usb.read(sys, 0x020);
            assert_eq!((w2 >> 17) & 0xF, 4, "second word: SETUP complete");
            assert_eq!((w2 >> 4) & 0x7FF, 0, "BCNT=0 on complete");
            assert_eq!(w2 & 0xF, 0, "EPNUM 0");
        });
    }

    #[test]
    fn out_xfrc_defers_until_grxstsp_pop() {
        // BF F4 (ST-lib handler): OEPINT is serviced before the RXFLVL
        // pop in one invocation, so a pre-set XFRC callbacks with a
        // stale zero count and strands the packet one transfer behind
        // (MATEKF405TE '#' sat in xfer_buff, APP_Tx ring empty). FIFO
        // mode defers XFRC (+ EPENA clear) to the GRXSTSP pop — the
        // STUP pattern from the SETUP deferral. DMA mode (GAHBCFG
        // DMAEN) keeps immediate completion.
        with_fs_usb(|usb, sys| {
            // Arm EP1 OUT: TSIZ 64B/1pkt, MPSIZ 64 + EPENA.
            usb.write(sys, 0xB30, 64 | (1 << 19)); // DOEPTSIZ1
            let octl = usb.read(sys, 0xB20);
            usb.write(sys, 0xB20, (octl & !0x7F) | 64 | (1 << 31));
            usb.inject_out(sys, 1, &[0x23]);
            assert_eq!(usb.read(sys, 0xB28) & 1, 0, "no XFRC before GRXSTSP pop");
            assert_ne!(usb.read(sys, 0xB20) & (1 << 31), 0, "EPENA held until pop");
            let st = usb.read(sys, 0x020); // GRXSTSP pop
            assert_eq!((st >> 17) & 0xF, 2, "OUT data status word");
            assert_eq!(st & 0xF, 1, "EPNUM 1");
            assert_ne!(usb.read(sys, 0xB28) & 1, 0, "XFRC raised by the pop");
            assert_eq!(usb.read(sys, 0xB20) & (1 << 31), 0, "EPENA cleared by the pop");
            assert_eq!(usb.read(sys, 0x1000) & 0xFF, 0x23, "DFIFO byte intact (shared RXFIFO at EP0 window)");
            // Completion queues a second status word (PKTSTS=3, BCNT=0)
            // for the transfer-complete dispatch (OpenMV dwc2 fork).
            let cw = usb.read(sys, 0x01C); // GRXSTSR peek
            assert_eq!((cw >> 17) & 0xF, 3, "complete word: PKTSTS=3");
            assert_eq!((cw >> 4) & 0x7FF, 0, "BCNT=0 on complete word");
            assert_eq!(cw & 0xF, 1, "EPNUM 1 on complete word");
            let cw2 = usb.read(sys, 0x020); // pop it
            assert_eq!(cw2, cw, "complete word pops verbatim");
            assert_eq!(usb.read(sys, 0x01C), 0, "status queue drained");
            // Partial packet (len == MPSIZ, more expected): pop raises
            // nothing; the completing packet defers, then raises.
            usb.write(sys, 0xB28, 1); // ack XFRC
            usb.write(sys, 0xB30, 128 | (2 << 19)); // DOEPTSIZ1: 128B, 2pkts
            let octl = usb.read(sys, 0xB20);
            usb.write(sys, 0xB20, octl | (1 << 31));
            usb.inject_out(sys, 1, &vec![0xAA; 64]);
            let _ = usb.read(sys, 0x020);
            assert_eq!(usb.read(sys, 0xB28) & 1, 0, "partial: no XFRC on pop");
            usb.inject_out(sys, 1, &vec![0xBB; 64]);
            assert_eq!(usb.read(sys, 0xB28) & 1, 0, "completing packet: still deferred");
            let _ = usb.read(sys, 0x020);
            assert_ne!(usb.read(sys, 0xB28) & 1, 0, "XFRC after completing pop");
            // Zero-length OUT (control status stage) completes at once:
            // polling firmware waits XFRC without popping GRXSTSP.
            usb.write(sys, 0xB28, 1); // ack XFRC
            let octl = usb.read(sys, 0xB20);
            usb.write(sys, 0xB20, octl | (1 << 31));
            usb.inject_out(sys, 1, &[]);
            assert_ne!(usb.read(sys, 0xB28) & 1, 0, "zero-length OUT: immediate XFRC");
        });
    }

    #[test]
    fn in_epena_wins_over_epdis_in_same_write() {
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x910, 4 | (1 << 19)); // DIEPTSIZ0: 4B, 1 pkt
            usb.write(sys, 0x1000, 0xAABB_CCDD); // TX FIFO has the 4B
            let ctl = usb.read(sys, 0x900);
            usb.write(sys, 0x900, ctl | (1 << 30) | (1 << 31)); // EPDIS readback + EPENA
            assert_eq!(usb.in_status(0), 1, "IN completes on the EPENA edge");
            assert_eq!(usb.read(sys, 0x900) & (1 << 30), 0, "EPDIS cleared by enable");
        });
    }

    /// dwc2 core-init gate: GSNPSID must read a silicon ID or TinyUSB
    /// returns failure untouched (OpenMV H743 sat at REPL idle with USB
    /// never initialised). FS=0x4F540000, HS/OTG2=0x55310000.
    #[test]
    fn gsnpsid_matches_silicon_ids() {
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        let accepted = [0x4F54_0000u32, 0x5531_0000, 0x5532_0000];
        for (name, want) in [
            ("USB_OTG_FS", 0x4F54_0000u32),
            ("USB_OTG_HS", 0x5531_0000),
            ("USB_OTG2_HS", 0x5531_0000),
        ] {
            let mut boxed = UsbFs::new(name).expect(name);
            let usb = boxed.as_any_mut().downcast_mut::<UsbFs>().unwrap();
            let id = usb.read(sys, 0x040);
            assert!(accepted.contains(&id), "{name} GSNPSID {id:#x} not accepted");
            assert_eq!(id, want, "{name} GSNPSID");
        }
    }

    /// GHWCFG2 (+0x48) NUM_IN_EPS field [13:10] must be N_EPS-1: dwc2
    /// ISRs loop `for (ep = 0; ep <= field; ep++)`, so a 0 read (the
    /// old model) confined every EP>=1 completion to never being
    /// serviced (CircuitPython CDC TX/RX stall after packet 1).
    #[test]
    fn ghwcfg2_num_in_eps_covers_model_endpoints() {
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        for name in ["USB_OTG_FS", "USB_OTG_HS", "USB_OTG2_HS"] {
            let mut boxed = UsbFs::new(name).expect(name);
            let usb = boxed.as_any_mut().downcast_mut::<UsbFs>().unwrap();
            let v = usb.read(sys, 0x048);
            assert_eq!((v >> 10) & 0xF, (super::N_EPS as u32) - 1, "{name} GHWCFG2 NUM_IN_EPS-1");
        }
    }

    // ---- minimal host mode pins (FHMOD=1) ----

    /// Run `f` against the FS UsbFs in a fresh test system (same slot
    /// walk the older tests inline).
    fn with_fs_usb<F: FnOnce(&mut UsbFs, &crate::system::System)>(f: F) {
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        for slot in &sys.p.peripherals {
            if slot.start == 0x5000_0000 {
                let mut u = slot.peripheral.borrow_mut();
                let usb = u.as_any_mut().downcast_mut::<UsbFs>().unwrap();
                f(usb, sys);
                return;
            }
        }
        panic!("USB slot missing");
    }

    #[test]
    fn fhmod0_host_regs_read_zero_device_intact() {
        with_fs_usb(|usb, sys| {
            // FHMOD=0 (reset state): host window reads 0, CMOD = device.
            assert_eq!(usb.read(sys, 0x400), 0, "HCSIZ reads 0 in device mode");
            assert_eq!(usb.read(sys, 0x440), 0, "HPRT reads 0 in device mode");
            assert_eq!(usb.read(sys, 0x520), 0, "HAINT reads 0 in device mode");
            assert_eq!(usb.read(sys, 0x500), 0, "HCCHAR0 reads 0 in device mode");
            assert_eq!(usb.read(sys, 0x014) & 1, 0, "CMOD=device bit0 clear (RM0090: 0=device)");
            assert_eq!(usb.read(sys, 0x014) & (1 << 17), 0, "no HCHINT in device mode");
        });
    }

    #[test]
    fn fhmod_set_exposes_host_regs_sets_cmod() {
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x00C, 1 << 29); // GUSBCFG FHMOD
            assert_ne!(usb.read(sys, 0x00C) & (1 << 29), 0, "FHMOD readback");
            assert_eq!(usb.read(sys, 0x400), 12, "HCSIZ reports 12 channels");
            assert_ne!(usb.read(sys, 0x014) & 1, 0, "CMOD=host bit0 set");
        });
    }

    #[test]
    fn host_reset_sequence_enables_port() {
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x00C, 1 << 29);
            usb.host_attach(sys, 1); // harness attaches an FS device
            let mut v = usb.read(sys, 0x440);
            assert_ne!(v & super::HPR_CONN, 0, "PRTCONN after attach");
            assert_eq!(v & super::HPR_EN, 0, "not enabled before reset");
            usb.write(sys, 0x440, super::HPR_RST); // firmware drives reset
            assert_ne!(usb.read(sys, 0x440) & super::HPR_RST, 0, "PRTRST latched");
            crate::system::INSTRUCTION_COUNT
                .fetch_add(30_000, std::sync::atomic::Ordering::Relaxed);
            usb.tick(sys);
            v = usb.read(sys, 0x440);
            assert_eq!(v & super::HPR_RST, 0, "PRTRST self-cleared");
            assert_ne!(v & super::HPR_EN, 0, "PRTEN set");
            assert_ne!(v & super::HPR_ENA, 0, "PRTENA set");
            assert_ne!(v & super::HPR_CONN, 0, "PRTCONN held");
            assert_eq!((v >> 17) & 3, 1, "PRTSPD = FS");
        });
    }

    /// Cable state (attach + port speed) is PHY/harness state, not core
    /// register state: CSRST (and the bus-reset session path through it)
    /// must not unplug the device. Proven by the usb_host_dma_test guest,
    /// whose boot CSRST wiped the harness attach so HPRT PRTEN never set
    /// (PRTCONN reads the PHY connect-detect on silicon, CSRST or not).
    #[test]
    fn host_attach_cable_state_survives_csrst() {
        with_fs_usb(|usb, sys| {
            usb.host_attach(sys, 1); // FS device on the cable (pre-FHMOD)
            usb.write(sys, 0x00C, 1 << 29); // FHMOD
            usb.write(sys, 0x010, 1); // CSRST (boot sequence)
            usb.write(sys, 0x00C, 1 << 29); // FHMOD again, after CSRST
            let v = usb.read(sys, 0x440);
            assert_ne!(v & super::HPR_CONN, 0, "PRTCONN survives CSRST");
            assert_eq!((v >> 17) & 3, 1, "PRTSPD survives CSRST");
            // And the standard reset->enable sequence completes.
            usb.write(sys, 0x440, super::HPR_RST);
            crate::system::INSTRUCTION_COUNT
                .fetch_add(30_000, std::sync::atomic::Ordering::Relaxed);
            usb.tick(sys);
            assert_ne!(usb.read(sys, 0x440) & super::HPR_EN, 0, "PRTEN after reset");
        });
    }

    #[test]
    fn host_in_completion_residue_toggle_xfrc() {
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x00C, 1 << 29);
            usb.host_attach(sys, 1);
            usb.write(sys, 0x440, super::HPR_RST);
            crate::system::INSTRUCTION_COUNT
                .fetch_add(30_000, std::sync::atomic::Ordering::Relaxed);
            usb.tick(sys);
            // Arm ch0: IN EP0, MPSIZ 64. HCTSIZ: XFRSIZ 64, PKTCNT 1.
            usb.write(sys, 0x500, (1 << 15) | (1 << 30) | 64);
            usb.write(sys, 0x510, 64 | (1 << 19));
            usb.write(sys, 0x504, 0xFFFF_FFFF); // HCINTMSK ch0
            usb.write(sys, 0x524, 0xFFFF_FFFF); // HAINTMSK
            usb.write(sys, 0x018, 1 << 17); // GINTMSK HCHINT
            usb.write(sys, 0x008, 1); // GAHBCFG GEA
            // Device answers 4 bytes on EP0-IN (0x80).
            usb.host_in_data(sys, 0x80, &[1, 2, 3, 4]);
            let t = usb.read(sys, 0x510);
            assert_eq!(t & super::HCT_XFRSIZ, 60, "XFRSIZ residue 64-4");
            assert_eq!((t >> 19) & 0x3FF, 0, "PKTCNT decremented");
            assert_eq!((t >> 29) & 3, 2, "PID flipped DATA0->DATA1");
            let hcint = usb.read(sys, 0x508);
            assert_ne!(hcint & super::HCI_XFRC, 0, "XFRC set");
            assert_ne!(hcint & super::HCI_CHHLT, 0, "CHHLT set");
            assert_eq!(usb.read(sys, 0x500) & super::HC_CHENA, 0, "CHENA dropped");
            assert_ne!(usb.read(sys, 0x520) & 1, 0, "HAINT ch0 live");
            assert_ne!(usb.read(sys, 0x014) & (1 << 17), 0, "HCHINT in GINTSTS");
            // DFIFO window reads deliver the IN bytes (width pops 4).
            crate::system::set_access_width(4);
            assert_eq!(usb.read(sys, 0x1000), 0x0403_0201, "DFIFO IN bytes");
            crate::system::set_access_width(4);
        });
    }

    #[test]
    fn host_out_staging_drains_with_residue() {
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x00C, 1 << 29);
            usb.host_attach(sys, 1);
            // Arm ch2 (ch1's HCCHAR is shadowed by HAINT, see read path):
            // OUT EP1 (EPNUM=1), MPSIZ 64. HCTSIZ2: XFRSIZ 8, PKTCNT 1.
            usb.write(sys, 0x540, (1 << 11) | (1 << 30) | 64);
            usb.write(sys, 0x550, 8 | (1 << 19));
            // Guest stages "ABCD" via DFIFO writes.
            crate::system::set_access_width(4);
            usb.write(sys, 0x1000, 0x4443_4241);
            crate::system::set_access_width(4);
            let out = usb.host_take_out(sys, 0x01);
            assert_eq!(out, vec![0x41, 0x42, 0x43, 0x44], "staged OUT drained");
            let t = usb.read(sys, 0x550);
            assert_eq!(t & super::HCT_XFRSIZ, 4, "XFRSIZ residue 8-4");
            assert_eq!((t >> 29) & 3, 2, "PID flipped on OUT completion");
            let hcint = usb.read(sys, 0x548);
            assert_ne!(hcint & super::HCI_XFRC, 0, "XFRC set on OUT");
            assert_eq!(
                usb.read(sys, 0x540) & super::HC_CHENA,
                0,
                "CHENA dropped after drain"
            );
            // Second drain: nothing armed anymore.
            assert!(usb.host_take_out(sys, 0x01).is_empty(), "disarmed drains empty");
        });
    }

    #[test]
    fn host_stall_reports_stall_moves_nothing() {
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x00C, 1 << 29);
            usb.host_attach(sys, 1);
            usb.host_stall(0x80, true); // device STALLs EP0-IN
            // Arm ch0 IN EP0 — completion attempt answers STALL.
            usb.write(sys, 0x510, 64 | (1 << 19));
            usb.write(sys, 0x500, (1 << 15) | (1 << 30) | 64);
            let hcint = usb.read(sys, 0x508);
            assert_ne!(hcint & super::HCI_STALL, 0, "STALL latched");
            assert_ne!(hcint & super::HCI_CHHLT, 0, "CHHLT latched");
            assert_eq!(hcint & super::HCI_XFRC, 0, "no XFRC on STALL");
            assert_eq!(
                usb.read(sys, 0x510) & super::HCT_XFRSIZ,
                64,
                "XFRSIZ untouched on STALL"
            );
            crate::system::set_access_width(4);
            assert_eq!(usb.read(sys, 0x1000), 0, "no DFIFO bytes on STALL");
            crate::system::set_access_width(4);
        });
    }

    // Retention caps (round-6 audit): guest DFIFO spam and repeated host
    // injection must not grow the byte queues past USB_QUEUE_CAP.
    #[test]
    fn queue_caps_bound_retention() {
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        let sys = crate::sys();
        let mut found = false;
        for slot in &sys.p.peripherals {
            if slot.start == 0x5000_0000 {
                found = true;
                let mut u = slot.peripheral.borrow_mut();
                let usb = u.as_any_mut().downcast_mut::<UsbFs>().unwrap();
                // Guest DFIFO spam on EP0 TX: stops at the cap.
                for _ in 0..(super::USB_QUEUE_CAP / 4 + 64) {
                    usb.write(sys, 0x1000, 0xAABBCCDD);
                }
                assert_eq!(usb.tx_data[0].len(), super::USB_QUEUE_CAP, "tx_data capped");
                // Host OUT injection past the cap drops whole packets.
                let pkt = vec![0x5Au8; 1024];
                for _ in 0..(super::USB_QUEUE_CAP / 1024 + 8) {
                    usb.inject_out(sys, 0, &pkt);
                }
                assert!(usb.rx_data.len() <= super::USB_QUEUE_CAP, "rx_data capped: {}", usb.rx_data.len());
                // Host IN staging: per-address extend truncates at the cap.
                usb.host_in_data(sys, 0x81, &vec![0x33u8; super::USB_QUEUE_CAP]);
                usb.host_in_data(sys, 0x81, &[0x44u8; 16]);
                let q = usb.host_in_pending.iter().find(|(a, _)| *a == 0x81).map(|(_, q)| q.len());
                assert_eq!(q, Some(super::USB_QUEUE_CAP), "host_in_pending capped");
            }
        }
        assert!(found, "USB slot registered in new_wasm map");
    }

    // ---- host DMA pins (GAHBCFG DMAEN, RM0090 DWC2 host DMA) ----

    #[test]
    fn host_dma_in_writes_guest_ram_and_advances_hdma() {
        use crate::cpu::mem::Memory as _;
        // Phases split at the drain: the memory-owner drain re-borrows
        // the slot, so it must run with no UsbFs borrow held (in runs
        // service_sync_dma drains after the guest store returns).
        let mut mem = crate::cpu::mem::FlatMemory::new(0x1000, 0x4000);
        let buf: u32 = 0x2000_0100;
        for i in 0..8u32 {
            mem.write8(buf + i, 0xEE);
        }
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x00C, 1 << 29); // FHMOD
            usb.host_attach(sys, 1);
            usb.write(sys, 0x008, 1 | (1 << 5)); // GAHBCFG GEA + DMAEN
            // Arm ch0 IN EP0 MPSIZ 64; HCTSIZ XFRSIZ 64 PKTCNT 1; HDMA=buf.
            usb.write(sys, 0x510, 64 | (1 << 19));
            usb.write(sys, 0x514, buf);
            usb.write(sys, 0x500, (1 << 15) | (1 << 30) | 64);
            usb.host_in_data(sys, 0x80, &[1, 2, 3, 4]);
            // Register law applies at completion (HDMA is hardware-updated).
            assert_eq!(usb.read(sys, 0x514), buf + 4, "HDMA advanced by delivered");
            let t = usb.read(sys, 0x510);
            assert_eq!(t & super::HCT_XFRSIZ, 60, "XFRSIZ residue 64-4");
            let hcint = usb.read(sys, 0x508);
            assert_ne!(hcint & super::HCI_XFRC, 0, "XFRC set");
            assert_ne!(hcint & super::HCI_CHHLT, 0, "CHHLT set");
            assert_eq!(usb.read(sys, 0x500) & super::HC_CHENA, 0, "CHENA dropped");
            crate::system::set_access_width(4);
            assert_eq!(usb.read(sys, 0x1000), 0, "DMA mode: nothing lands in DFIFO");
            crate::system::set_access_width(4);
        });
        let sys = crate::sys();
        assert_eq!(sys.drain_usb_host_dma_jobs(&mut mem), 1, "one DMA job drained");
        for (i, want) in [1u8, 2, 3, 4].iter().enumerate() {
            assert_eq!(mem.read8(buf + i as u32), *want, "IN byte {i} in guest RAM");
        }
        assert_eq!(mem.read8(buf + 4), 0xEE, "past-delivered byte untouched");
    }

    #[test]
    fn host_dma_out_reads_guest_ram_and_advances_hdma() {
        use crate::cpu::mem::Memory as _;
        let mut mem = crate::cpu::mem::FlatMemory::new(0x1000, 0x4000);
        let buf: u32 = 0x2000_0200;
        let payload: &[u8] = b"WXYZ1234";
        for (i, b) in payload.iter().enumerate() {
            mem.write8(buf + i as u32, *b);
        }
        with_fs_usb(|usb, sys| {
            usb.write(sys, 0x00C, 1 << 29); // FHMOD
            usb.host_attach(sys, 1);
            usb.write(sys, 0x008, 1 | (1 << 5)); // GAHBCFG GEA + DMAEN
            // Arm ch2 OUT EP1 MPSIZ 64; HCTSIZ XFRSIZ 8 PKTCNT 1; HDMA=buf.
            usb.write(sys, 0x550, 8 | (1 << 19));
            usb.write(sys, 0x554, buf);
            usb.write(sys, 0x540, (1 << 11) | (1 << 30) | 64);
            // Memory-owner apply stages the RAM bytes for the send.
            // (Single-phase: with_fs_usb re-inits the global system, and
            // the slot drain path is covered by the IN pin above.)
            let jobs = sys.take_usb_host_dma_jobs_all();
            assert_eq!(jobs.len(), 1, "one DMA job staged at arm");
            for j in &jobs {
                usb.apply_host_dma_job(j, &mut mem);
            }
            let out = usb.host_take_out(sys, 0x01);
            assert_eq!(out, payload.to_vec(), "OUT bytes sourced from guest RAM");
            assert_eq!(usb.read(sys, 0x554), buf + 8, "HDMA advanced by sent");
            let t = usb.read(sys, 0x550);
            assert_eq!(t & super::HCT_XFRSIZ, 0, "XFRSIZ drained");
            let hcint = usb.read(sys, 0x548);
            assert_ne!(hcint & super::HCI_XFRC, 0, "XFRC set on OUT");
            assert_eq!(usb.read(sys, 0x540) & super::HC_CHENA, 0, "CHENA dropped");
        });
    }
}
