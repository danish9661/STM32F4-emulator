use crate::system::System;
use super::Peripheral;

const SDIO_IRQ: i32 = 49;
/// H7 SDMMC2 vector (RM0433 SDMMC2_IRQn). The H743 SVD derives SDMMC2
/// from SDMMC1 and lists no interrupt of its own on the derived entry,
/// so the IRQ is name-assigned here (and re-asserted by the mod.rs
/// SVD-override block, LPTIM pattern); SDMMC1/F4 SDIO keep 49.
pub const SDMMC2_IRQ: i32 = 124;

/// TX staging retention bound (words): pushes past this drop. 64K words
/// (256KiB) is far beyond any single CMD24/25 transfer in tests or
/// typical firmware (one CMD25 session committing more would stage
/// through multiple completions) while still bounding guest-driven
/// growth inside one tick-timed window.
const TX_STAGE_CAP: usize = 1 << 16;

/// Card programming settle after a write data window (virtual
/// instructions, ~3 ms at 168 MHz): DAT0 stays low (busy) this long
/// past the wire window before the D0 mirror releases high.
const SDIO_WRITE_SETTLE: u64 = 500_000;

#[derive(Clone, Copy, PartialEq)]
enum SdState { Idle, Ready, Ident, Stby, Tran }

pub struct Sdio {
    power: u32, clkcr: u32, arg: u32, cmd: u32, respcmd: u32,
    resp: [u32; 4], dtimer: u32, dlen: u32, dctrl: u32, dcount: u32,
    sta: u32, icr: u32, mask: u32, fifocnt: u32, fifo: u32,
    sd_state: SdState, rca: u16, data_xfer_active: bool,
    /// Card image for block read/write (harness = the flash array):
    /// 512-byte blocks, indexed by block number (ARG for CMD17/18/24).
    /// Bound by `sdio_bind_card` AFTER init on the live model (emulator.js
    /// binds after init_svd and re-binds after every model reset).
    /// UNBOUND (`card == None`) is silicon SLOT-EMPTY, not an erased card:
    /// commands get no response at all (see `cmd_slot_empty`) — no
    /// CMDREND, no DATAEND, no card state advance — so firmware poll loops
    /// reach their own timeouts and report e.g. FR_DISK_ERR, exactly as
    /// on hardware with no card in the slot. (Completing reads with
    /// erased 0xFF data here made CircuitPython's init718 f_mount see a
    /// filesystem-less "card", f_mkfs into the void, then reset-loop.)
    /// Alternative considered and REJECTED: seeding a formatted-FAT image
    /// by default so f_mount succeeds — that invents a card silicon does
    /// not have; the harness binds an image explicitly when it wants one.
    /// CMD24 writes land here, so a write-then-read round-trips.
    card: Option<Vec<u8>>,
    /// TX staging for CMD24 (host-to-card): words the guest pushed to
    /// the FIFO port while the transfer is armed. Drained into `card`
    /// at completion (silicon streams them onto DAT; the model commits
    /// them to the image — the observable contract is the round-trip).
    /// Bounded at TX_STAGE_CAP words (pushes beyond drop): the staging
    /// window is tick-timed, and a guest spinning FIFO writes against a
    /// long DLEN window must not grow this without limit.
    tx_stage: Vec<u32>,
    /// APP_CMD latch (CMD55 completed, next command is ACMD<n>).
    app_pending: bool,
    /// Wide-bus select (CLKCR WIDBUS bits 12:11, latched from the last
    /// ACMD6): 0 = 1-bit, 1 = 4-bit, 2 = 8-bit. Stored + readable via a
    /// scope probe; the data path is width-agnostic (same bytes), so this
    /// is the observable contract, not a timing change.
    wide_bus: u8,
    /// SDIO interrupt latch (STA SDIOIT bit 22): set by the harness via
    /// `sdio_card_irq` (card asserts the DAT1 interrupt outside a transfer),
    /// cleared by ICR SDIOITC (bit 22). Gated on MASK SDIOITIE like the
    /// other flags for IRQ49.
    sdio_it: bool,
    /// Data-path timing state (instruction-count clock):
    /// - `data_start`: clock value when the current CMD17/18 transfer
    ///   began (for DTIMER timeout + width-scaled duration).
    /// - `data_done_at`: clock value when the transfer completes
    ///   (DATAEND/DBCKEND latch there, not instantly at CMD time).
    /// - `xfer_len`: latched DLEN snapshot for the in-flight transfer.
    data_start: u64,
    data_done_at: u64,
    xfer_len: u32,
    /// Data CRC fault injection (harness = the bad card): the next
    /// CMD17/18 data completion latches DCRCFAIL instead of DATAEND.
    data_crc_fault: bool,
    /// Direction latch: true when the ARMED transfer is a CMD24
    /// host-to-card write (FIFO words stage for commit). Latched at CMD
    /// time — self.cmd is overwritten by the next command while the
    /// transfer is still in flight, so every arm below must consult the
    /// latch, never cmd.
    xfer_is_write: bool,
    /// Drained-bytes snapshot for the FIFO image path: bytes already
    /// served to the guest from the current transfer. Completion zeroes
    /// DCOUNT (silicon: DCOUNT reads 0 after DATAEND) but the FIFO words
    /// stay readable — firmware drains AFTER polling DATAEND — so the
    /// offset must survive completion (reset only by the next CMD arm).
    fifo_done: u32,
    /// Data transfer paused before/at start: a data CMD was issued but
    /// DTEN went (back) to 0, or has not risen yet. A DTEN 0->1 edge
    /// restarts the window (PX4/NuttX writes DCTRL with DTEN=0 after
    /// CMD24, then sets DTEN to start the DPSM — arming at CMD and
    /// aborting on that write wedged mkfatfs writes forever).
    xfer_pending: bool,
    /// ACMD51 SCR transfer latch: FIFO reads serve the canned SCR
    /// words instead of the card image. Cleared at every CMD issue,
    /// set only by a prefixed ACMD51 arm.
    scr_xfer: bool,
    /// Vector number this instance pends on (49 default; 124 for SDMMC2).
    irq: i32,
    /// Slot-empty command timeout (unbound card only): clock at which a
    /// response-expecting command latches CTIMEOUT (STA bit 2), and
    /// whether one is pending. Bound-card commands complete at CMD time
    /// in this model and never arm it.
    cmd_to_at: u64,
    cmd_no_card_pending: bool,
    /// Peripheral base (set by mod.rs from_svd; 0 = unregistered unit
    /// instance). FIFO port = base+0x80. The TX DATAEND gate below keys
    /// on it; unregistered instances stay ungated (legacy unit-test path).
    base: u32,
    /// DCTRL DMAEN bit for this instance's family: F4/F7 SDIO = bit3;
    /// H7/U5-class SDMMC (base >= 0x48000000) = bit14 (RM0433; the H7
    /// SVD omits the field). Derived in set_base.
    dmaen_bit: u32,
    /// Set by note_dma_tc (system.rs mark_dma_completed for a stream
    /// whose port is this FIFO); cleared at each CMD data arm. One of
    /// the two gate-release evidences (queue drain is the other).
    dma_tc_done: bool,
}

impl Sdio {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // F7 SVDs name the same controller (same 0x40012C00 base, IRQ 49)
        // SDMMC1; F4 SVDs call it SDIO. H7 SDMMC2 is derived-identical
        // in the SVD (derivedFrom SDMMC1, @0x48022400) and claims the
        // same model with its own vector (123..124 class: SDMMC2=124).
        // "SDMMC" = the STM32L432 ST-tool SVD spelling (@0x40012800,
        // SDMMC1_IRQn 49 in its SVD — same IRQ default as SDMMC1).
        if name == "SDIO" || name == "SDMMC1" || name == "SDMMC2" || name == "SDMMC" {
            let irq = if name == "SDMMC2" { SDMMC2_IRQ } else { SDIO_IRQ };
            Some(Box::new(Sdio { sta: 0x7E48_0000, irq, ..Default::default() }))
        } else { None }
    }

    /// SVD-vector override (mod.rs from_svd, LPTIM pattern).
    pub fn set_irq(&mut self, irq: i32) {
        self.irq = irq;
    }

    /// Current vector (scope probe for the override pins).
    pub fn irq(&self) -> i32 {
        self.irq
    }

    /// Register the peripheral base (mod.rs from_svd slot start) and
    /// derive the family DMAEN bit. SDMMC2 (0x48022400) and the
    /// 0x52007000-class SDMMC1 blocks carry DMAEN at bit14; F4/F7-class
    /// SDIO/SDMMC at bit3.
    pub fn set_base(&mut self, base: u32) {
        self.base = base;
        self.dmaen_bit = if self.irq == SDMMC2_IRQ || base >= 0x4800_0000 { 14 } else { 3 };
    }

    /// Kernel-clock cycles per SDMMC_CK clock (the wire-window
    /// divider). H7-class (dmaen_bit 14, RM0433/SVD CLKCR.CLKDIV):
    /// SDMMC_CK = SDMMCCLK / (2 * CLKDIV), field [9:0], CLKDIV=0 is
    /// division 1. F4/F7-class: (CLKDIV & 0xFF) + 1 (the documented
    /// estimate in data_cost — ordering contract, unchanged).
    /// Before this split the F4 law ran on H7 too: CLKDIV=4 gave
    /// div 5 vs silicon 8, mis-phasing every H7 TX wire window.
    fn clk_div(&self) -> u64 {
        if self.dmaen_bit == 14 {
            let f = (self.clkcr & 0x3FF) as u64;
            if f == 0 { 1 } else { 2 * f }
        } else {
            ((self.clkcr & 0xFF) as u64) + 1
        }
    }

    /// FIFO port address (base+0x80); 0x80 when unregistered.
    pub fn fifo_port(&self) -> u32 {
        self.base.wrapping_add(0x80)
    }

    /// DMA-side completion note (system.rs mark_dma_completed): a DMA
    /// stream whose target port is this FIFO finished its transfer —
    /// releases the TX DATAEND gate.
    pub fn note_dma_tc(&mut self) {
        self.dma_tc_done = true;
    }

    /// Wire-window state for a TX (host-to-card) FIFO DMA transfer:
    /// 0 = hold (write window armed, still open — silicon DMA cannot
    /// have completed the last FIFO push yet), 1 = ready (window
    /// elapsed, not timed out — the in-step drain may complete the
    /// transfer and release DATAEND at this boundary), 2 = legacy
    /// (no active write transfer, or the window already timed out —
    /// the JS step-end drain keeps its pre-existing completion).
    /// Mirrors poll_data_done's DTIMEOUT arm exactly (elapsed SDIO
    /// clocks vs DTIMER, divider-scaled) so a timed-out transfer is
    /// never wire-drained ahead of its DTIMEOUT latch.
    pub fn tx_dma_ready_state(&self) -> i32 {
        if !self.data_xfer_active || !self.xfer_is_write {
            return 2;
        }
        use crate::system::instruction_count;
        let now = instruction_count();
        let div = self.clk_div();
        if now.wrapping_sub(self.data_start) / div > self.dtimer as u64 {
            return 2; // DTIMEOUT arm owns this transfer (poll path)
        }
        if now >= self.data_done_at { 1 } else { 0 }
    }

    /// Next wire-due hint for this instance: Some(data_done_at) while a
    /// write transfer is armed, None otherwise (reads never hint — RX
    /// stays on the JS drain per §285's RX silicon order law).
    pub fn tx_next_due_at(&self) -> Option<u64> {
        if self.data_xfer_active && self.xfer_is_write {
            Some(self.data_done_at)
        } else {
            None
        }
    }

    /// Publish this instance's wire window to the in-step drain hint
    /// (called at CMD arm / DTEN restart, after data_done_at is set).
    fn arm_due_hint(&self) {
        if self.xfer_is_write {
            crate::system::sdio_dma_hint_at(self.data_done_at);
        }
    }

    /// Run the DATAEND poll now (memory-owner drain path: after the
    /// DMA TC note lands at the wire boundary, DATAEND latches at the
    /// same boundary instead of waiting for the next STA read / tick).
    pub fn poll_data_done_now(&mut self, sys: &System) {
        self.poll_data_done(sys);
    }


    fn fire_interrupts(&mut self, sys: &System) {
        if self.sta & self.mask != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(self.irq);
        }
    }

    /// SD R1 status word for the current card state: bits 12:9 current
    /// state (0 idle, 1 ready, 2 ident, 3 stby, 4 tran), bit 8 ready for
    /// data (set once out of idle), bit 5 APP_CMD (CMD55 only). Every
    /// other error bit is 0 — a healthy card. (The previous canned
    /// 0x001D0000 — really CMD3's R6 RCA pattern — trips NuttX's
    /// MMCSD_R1_ERRORMASK 0xfdffe088 on bits 20,22,23,24, so
    /// mmcsd_recv_r1(CMD55) failed forever and ACMD41 was never sent:
    /// PX4/NuttX identify looped on CMD55 indefinitely.)
    fn r1(&self, app_cmd: bool) -> u32 {
        let state = match self.sd_state {
            SdState::Idle => 0,
            SdState::Ready => 1,
            SdState::Ident => 2,
            SdState::Stby => 3,
            SdState::Tran => 4,
        };
        (state << 9)
            | if self.sd_state == SdState::Idle { 0 } else { 1 << 8 }
            | if app_cmd { 1 << 5 } else { 0 }
    }
}

impl Default for Sdio {
    fn default() -> Self {
        Self {
            power: 0, clkcr: 0, arg: 0, cmd: 0, respcmd: 0,
            resp: [0; 4], dtimer: 0, dlen: 0, dctrl: 0, dcount: 0,
            sta: 0, icr: 0, mask: 0, fifocnt: 0, fifo: 0,
            sd_state: SdState::Idle, rca: 0, data_xfer_active: false,
            card: None, tx_stage: Vec::new(),
            app_pending: false,
            wide_bus: 0, sdio_it: false,
            data_start: 0, data_done_at: 0, xfer_len: 0,
            data_crc_fault: false, xfer_is_write: false, fifo_done: 0, scr_xfer: false,
            xfer_pending: false,
            irq: SDIO_IRQ,
            cmd_to_at: 0, cmd_no_card_pending: false,
            base: 0, dmaen_bit: 3, dma_tc_done: false,
        }
    }
}

impl Sdio {
    /// Raw STA bits (scope probe: lets host pins observe a latched
    /// DATAEND without a STA read, whose poll arm would latch it).
    pub fn sta_bits(&self) -> u32 {
        self.sta
    }

    /// Current bus width select (CLKCR WIDBUS via ACMD6): 0 = 1-bit,
    /// 1 = 4-bit, 2 = 8-bit. Scope probe for the wide-bus contract.
    pub fn bus_width(&self) -> u8 {
        self.wide_bus
    }

    /// Harness = the card's DAT1 interrupt line: latch SDIOIT (STA bit 22).
    /// Fires IRQ49 when MASK SDIOITIE is set, like every other flag.
    /// Cleared by writing ICR SDIOITC (bit 22).
    pub fn card_irq(&mut self, sys: &System, set: bool) {
        self.sdio_it = set;
        if set {
            self.sta |= 1 << 22; // SDIOIT
            self.fire_interrupts(sys);
        } else {
            self.sta &= !(1 << 22);
        }
    }

    /// Harness = the bad card: the next CMD17/18 data completion latches
    /// DCRCFAIL (STA bit 1) instead of DATAEND/DBCKEND. One-shot (consumed
    /// by the completion, like a real single bad block).
    pub fn fault_data_crc(&mut self) {
        self.data_crc_fault = true;
    }

    /// Bind a card image (harness = the flash array): `blocks` 512-byte
    /// blocks, erased 0xFF. Call AFTER init on the live model (emulator.js
    /// binds after init_svd and re-binds after every model reset — unlike
    /// QSPI/FSMC there is no pre-init global to seed; a bind before init
    /// is lost when init installs the fresh peripheral tree). Unbound
    /// (card_blocks() == 0) is silicon slot-empty: commands get no
    /// response (CTIMEOUT / CMDSENT only, never CMDREND/DATAEND — see
    /// `cmd_slot_empty`). CMD17/18 read from the image; CMD24 writes
    /// land in it, so a guest write-then-read round-trips through the
    /// image.
    pub fn bind_card(&mut self, blocks: u32) {
        let n = (blocks.max(1) as usize) * 512;
        self.card = Some(vec![0xFF; n]);
    }

    /// Read one 512-byte block from the bound image (erased 0xFF when
    /// unbound). Scope probe for the round-trip contract.
    pub fn read_block(&self, block: u32) -> Vec<u8> {
        match &self.card {
            Some(c) => {
                let o = block as usize * 512;
                if o + 512 <= c.len() { c[o..o + 512].to_vec() } else { vec![0xFF; 512] }
            }
            None => vec![0xFF; 512],
        }
    }

    /// Card block count (0 = unbound).
    pub fn card_blocks(&self) -> u32 {
        match &self.card { Some(c) => (c.len() / 512) as u32, None => 0 }
    }

    /// Data-path timing: virtual-instruction cost of one CMD17/18 transfer
    /// of `len` bytes. Scales with the latched bus width (1/4/8 data lines
    /// move 1/4/8 bits per SDIO clock) and the CLKCR clock divider, on top
    /// of a fixed command overhead. 1 SDIO clock = 1 virtual instruction
    /// at CLKDIV=0 (the model's 1:1 instruction clock); the divider scales
    /// linearly. Documented estimate (not silicon-cycle-exact): the
    /// observable contract is ordering (DBCKEND/DATAEND after the window,
    /// DTIMEOUT when DTIMER is shorter) and width-monotonicity.
    fn data_cost(&self, len: u32) -> u64 {
        let lines = match self.wide_bus {
            1 => 4,
            2 => 8,
            _ => 1,
        } as u64;
        let div = self.clk_div();
        // Bits on the wire, spread over `lines` data lines, clocked at
        // 1/div virtual instructions per SDIO clock, plus 64 clocks of
        // command/response overhead.
        (len as u64 * 8 / lines) * div + 64 * div
    }
}

impl Sdio {
    /// Application-command prefix state: set by CMD55 (APP_CMD), consumed
    /// by the next command (ACMD<n>). Tracked explicitly: `app_pending`
    /// latches on a completed CMD55 and clears on the following command
    /// (real cards hold APP_CMD only until the next command arrives).
    fn app_cmd_pending(&self) -> bool {
        self.app_pending
    }

    /// Poll the in-flight data transfer toward completion. Called at CMD
    /// time (zero-wait fast path when the window is already elapsed, e.g.
    /// tiny transfers), on every STA read, and from tick(). Latches, in
    /// order: DTIMEOUT (DTIMER shorter than the cost) else DCRCFAIL (fault
    /// armed) else DBCKEND + DATAEND. RXOVERR/TXUNDERR stay on the arm
    /// path (a drained-then-re Fed FIFO is a driver-sequencing artifact,
    /// not silicon behavior — not modeled).
    fn poll_data_done(&mut self, sys: &System) {
        if !self.data_xfer_active {
            return;
        }
        use crate::system::instruction_count;
        let now = instruction_count();
        // DTIMER is in SDIO-clock units: timeout when the elapsed window
        // exceeds DTIMER clocks (scaled like the cost: divider applies).
        let div = self.clk_div();
        let elapsed_clocks = now.wrapping_sub(self.data_start) / div;
        if elapsed_clocks > self.dtimer as u64 {
            self.sta |= 1 << 3; // DTIMEOUT
            self.data_xfer_active = false;
            crate::system::set_sdio_data_active(false);
            self.xfer_pending = false;
            self.fifocnt = 0;
            self.sta &= !(1 << 11); // CMDACT clears (CPSM idle again)
            if self.card.is_none() {
                // Slot-empty transfer: staged words went nowhere (no
                // card exists to commit them to) — drop them so a later
                // bound transfer cannot inherit stale TX data.
                self.tx_stage.clear();
            }
            self.fire_interrupts(sys);
            return;
        }
        // TX DMA ordering gate (silicon pend order): a DMA-armed write
        // latches DATAEND only after the DMA stream's TC — TC (last
        // FIFO push) strictly precedes DATAEND (card accepted last
        // bits + CRC) on the wire. The DTIMEOUT arm above stays
        // ungated. RX untouched (DATAEND may precede the FIFO-backlog
        // drain TC on silicon).
        // DMAEN read LIVE from DCTRL (not latched at arm): PX4/NuttX
        // toggles DMAEN around the DTEN start write (setup write with
        // DMAEN=1, start write with DMAEN=0, re-set during the window)
        // — an arm-time latch permanently misses the re-set and the
        // gate never engages (ring-proven on FMUv3). Silicon semantics
        // are the live wire property: DMA driving the FIFO now.
        let dma_live = self.base != 0 && (self.dctrl >> self.dmaen_bit) & 1 != 0;
        // Engine-agnostic pending evidence: a staged DMA transfer whose
        // peripheral port is this FIFO is driving the transfer right
        // now (covers H7-class guests whose DCTRL DMAEN reads 0 at
        // poll time — PX4/NuttX H7 writes DCTRL=DBCKEN-only around the
        // window; ring-proven on FMUv6C). Queue presence is ground
        // truth across classic DMA / GPDMA / BDMA staging.
        let dma_pending = self.base != 0
            && sys.dma_pending_for_range(self.fifo_port(), self.fifo_port().wrapping_add(1));
        if self.xfer_is_write && (dma_live || dma_pending) && !self.dma_tc_done {
            return;
        }
        if now < self.data_done_at {
            return; // window still open
        }
        // Window elapsed: complete (or CRC-fail when armed).
        self.data_xfer_active = false;
        crate::system::set_sdio_data_active(false);
        self.xfer_pending = false;
        self.dcount = 0;
        self.fifocnt = 0;
        // TXACT/RXACT + CMDACT clear: silicon drops CMDACT when the
        // response completes; leaving it set wedges drivers whose
        // DATAEND handler gates the event post on the CPSM being
        // idle (PX4/NuttX stm32_sdmmc never posted its completion
        // semaphore with CMDACT stuck — mount timed out 512 B reads
        // that had in fact completed in the model).
        self.sta &= !((1 << 11) | (1 << 12) | (1 << 13));
        if self.data_crc_fault {
            self.data_crc_fault = false;
            self.sta |= 1 << 1; // DCRCFAIL
            self.tx_stage.clear(); // bad block: staged TX words dropped
        } else {
            // CMD24 (host-to-card write): commit staged FIFO words into
            // the bound image at completion (silicon streams them onto
            // DAT during the window; the commit lands here so the
            // round-trip is observable right at DATAEND).
            if self.xfer_is_write {
                self.commit_tx_stage();
            }
            self.sta |= (1 << 8) | (1 << 10); // DATAEND + DBCKEND
        }
        self.fire_interrupts(sys);
    }

    /// Latch CTIMEOUT for a slot-empty response-expecting command once
    /// its response window has elapsed (called on STA reads and tick()).
    /// Clears CMDACT — the CPSM abandons the command, as on silicon.
    fn poll_cmd_timeout(&mut self, sys: &System) {
        if !self.cmd_no_card_pending {
            return;
        }
        use crate::system::instruction_count;
        if instruction_count() < self.cmd_to_at {
            return;
        }
        self.cmd_no_card_pending = false;
        self.sta |= 1 << 2; // CTIMEOUT
        self.sta &= !(1 << 11); // CMDACT clears
        self.fire_interrupts(sys);
    }

    /// Slot-empty command issue (`card == None`): silicon with no card in
    /// the slot clocks the command out and hears nothing back. No
    /// response registers fill, the card state machine does not advance,
    /// APP_CMD does not latch, ACMD6 does not latch a bus width — the
    /// NEXT command therefore also gets no response, and firmware error
    /// paths (HAL flag poll / tick timeout -> FR_DISK_ERR) are what
    /// terminate the sequence, exactly as on hardware.
    /// - WAITRESP == 0 (no response expected, e.g. CMD0): CMDSENT
    ///   latches (the command was sent; nothing was expected back).
    ///   NB: STA bit 7 is CMDSENT on silicon; the bound path's bit 6 is
    ///   CMDREND (legacy firmware labels it CMDSENT — same bit here).
    /// - WAITRESP != 0: CMDACT sets and CTIMEOUT latches after a
    ///   128-SDIO-clock response window (poll_cmd_timeout).
    /// - Data commands (17/18/24/25): the DPSM never starts, so DATAEND
    ///   can never latch — the transfer is armed only to end in
    ///   DTIMEOUT after DTIMER clocks (existing poll_data_done path),
    ///   with data_done_at pinned at u64::MAX.
    fn cmd_slot_empty(&mut self, sys: &System, value: u32, waitresp: u32) {
        use crate::system::instruction_count;
        let cmd_index = value as u8 & 0x3F;
        self.respcmd = cmd_index as u32;
        self.resp = [0; 4];
        self.app_pending = false;
        self.cmd_no_card_pending = false;
        if waitresp == 0 {
            self.sta |= 1 << 7; // CMDSENT (no response required)
            self.sta &= !(1 << 11); // CMDACT
        } else {
            let div = self.clk_div();
            self.cmd_to_at = instruction_count().wrapping_add(128 * div);
            self.cmd_no_card_pending = true;
            self.sta |= 1 << 11; // CMDACT: awaiting a response that never comes
        }
        if matches!(cmd_index, 17 | 18 | 24 | 25) {
            self.xfer_is_write = cmd_index == 24 || cmd_index == 25;
            self.fifo_done = 0;
            self.tx_stage.clear();
            let now = instruction_count();
            self.xfer_len = self.dlen;
            self.data_start = now;
            self.data_done_at = u64::MAX; // DATAEND never latches slot-empty
            self.data_xfer_active = true;
            crate::system::set_sdio_data_active(true);
            if self.xfer_is_write {
                crate::system::set_sdio_d0_busy_until(
                    now.wrapping_add(self.data_cost(self.dlen)).wrapping_add(SDIO_WRITE_SETTLE));
            }
            self.dcount = self.dlen;
            self.sta |= 1 << 11; // CMDACT
            self.sta |= (1 << 12) | (1 << 13); // TXACT+RXACT (armed, doomed)
            self.fifocnt = self.dlen.min(512);
            if self.dlen == 0 {
                if self.dctrl & (1 << 1) != 0 {
                    self.sta |= 1 << 4; // TXUNDERR (to card)
                } else {
                    self.sta |= 1 << 5; // RXOVERR (from card)
                }
            }
        }
        self.fire_interrupts(sys);
    }

    /// Commit CMD24/CMD25 staged TX words into the card image at the
    /// latched block address (ARG at CMD time), spanning consecutive
    /// blocks linearly (the image is contiguous, like the CMD18
    /// read-back offset). Short stages (≤512 B, the CMD24 shape)
    /// zero-pad to one block (silicon clocks exactly DLEN bytes;
    /// unwritten tail stays erased).
    fn commit_tx_stage(&mut self) {
        // Latch BEFORE the card borrow (both touch &mut self — split the
        // borrow like the I2C PEC path does, or the borrow checker sees
        // the RefMut destructor as a use of the immutable borrow).
        let block = self.arg;
        let staged: Vec<u32> = self.tx_stage.clone();
        if let Some(card) = self.card.as_mut() {
            let o = block as usize * 512;
            if o < card.len() {
                let mut bytes = Vec::with_capacity(staged.len() * 4);
                for w in &staged {
                    bytes.extend_from_slice(&w.to_le_bytes());
                }
                if bytes.len() <= 512 {
                    bytes.resize(512, 0);
                }
                let n = (o + bytes.len()).min(card.len()) - o;
                card[o..o + n].copy_from_slice(&bytes[..n]);
            }
        }
        self.tx_stage.clear();
    }
}

impl Peripheral for Sdio {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.power,
            0x04 => self.clkcr,
            0x08 => self.arg,
            0x0C => self.cmd,
            0x10 => self.respcmd,
            0x14 => self.resp[0],
            0x18 => self.resp[1],
            0x1C => self.resp[2],
            0x20 => self.resp[3],
            0x24 => self.dtimer,
            0x28 => self.dlen,
            0x2C => self.dctrl,
            0x30 => self.dcount,
            0x34 => {
                self.poll_cmd_timeout(sys);
                self.poll_data_done(sys);
                self.sta
            }
            0x38 => self.icr,
            0x3C => self.mask,
            0x48 => self.fifocnt,
            0x80 => {
                // FIFO read port: card-to-host words come from the bound
                // image at latched block + drained offset (CMD17/18 path).
                // Offset = xfer_len - dcount (bytes already drained).
                // (Direction from the CMD-time latch, not self.cmd —
                // see the write arm: cmd is already the NEXT command by
                // the time a completion-adjacent read lands.)
                if self.xfer_is_write {
                    self.fifo // write path: reads return last pushed word
                } else if self.data_xfer_active || self.xfer_len > 0 {
                    // Offset = bytes already served (fifo_done snapshot —
                    // survives completion, when DCOUNT reads 0 but the
                    // words stay in the FIFO for post-DATAEND draining).
                    let done = self.fifo_done as usize;
                    let block = self.arg;

                    // ACMD51 SCR: canned words, laid out for the STM32
                    // FIFO word order NuttX decodes (LE: SD_VERSION in
                    // scr[0] bits 3:0 = 2, SD_BUS_WIDTHS at bits 11:8 =
                    // 0b0101 (1-bit + 4-bit), CMD23 support at bit 25).
                    let w = if self.scr_xfer {
                        match done {
                            0 => 0x0200_0502,
                            4 => 0,
                            _ => 0xFFFF_FFFF,
                        }
                    } else {
                        match &self.card {
                            Some(c) => {
                                let o = block as usize * 512 + done;
                                let mut b = [0xFFu8; 4];
                                for i in 0..4 {
                                    b[i] = *c.get(o + i).unwrap_or(&0xFF);
                                }
                                u32::from_le_bytes(b)
                            }
                            None => 0xFFFF_FFFF,
                        }
                    };
                    if self.data_xfer_active && self.dcount > 0 {
                        self.dcount = self.dcount.saturating_sub(4);
                        self.fifocnt = self.dcount.min(512);
                    }
                    // Snapshot AFTER serving (next read serves done+4).
                    // Clamp to the transfer length (over-drain past the
                    // block reads erased — same as the image OOB path).
                    self.fifo_done = (self.fifo_done + 4).min(self.xfer_len);
                    self.fifo = w;
                    w
                } else {
                    self.fifo
                }
            }
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                self.power = value & 3;
                crate::system::set_sdio_d0_powered(self.power != 0);
            }
            0x04 => self.clkcr = value & 0x3FFF,
            0x08 => self.arg = value,
            0x0C => {
                self.cmd = value & 0xFFFF;
                // Command issue trigger (silicon: CPSMEN enables the CPSM;
                // legacy drivers also pulse CMDTRANS 0x40). CPSMEN sits at
                // bit 11 on F4/F7 SDIO and bit 12 on H7 SDMMC — NuttX H7
                // sendcmd sets ONLY CPSMEN|WAITRESP for non-data commands
                // (no CMDTRANS), so a 0x40-only gate dropped every PX4
                // FMUv6x SDMMC2 command and stm32_waitresponse spun in its
                // LONGTIMEOUT poll forever (PX4 v1.18 uses SDMMC2, slot 0).
                // WAITRESP decode follows the same layout split: H7
                // writes (CPSMEN12) carry it at bits [9:8]; F4/F7 writes
                // keep the legacy (>>6)&3 decode (CMDTRANS-only test
                // writes still arm the response-timeout path).
                let issued = value & 0x40 != 0 || value & 0x400 != 0 || value & 0x1800 != 0;
                let waitresp = if value & 0x1000 != 0 { (value >> 8) & 3 } else { (value >> 6) & 3 };
                // Slot-empty gate: with no card bound, an issued command
                // gets no response at all — see cmd_slot_empty.
                if issued && self.card.is_none() {
                    self.cmd_slot_empty(sys, value, waitresp);
                } else if issued {
                    let cmd_index = value as u8 & 0x3F;
                    self.respcmd = cmd_index as u32;
                    self.resp = [0; 4];
                    self.scr_xfer = false;
                    // ACMD prefix: this command arrived under APP_CMD.
                    let acmd = self.app_pending;
                    // The prefix is consumed by whatever comes next
                    // (ACMD or plain command alike — silicon clears it).
                    self.app_pending = false;

                    match (self.sd_state, cmd_index) {
                        (SdState::Idle, 0)  => { self.resp[0] = 0x00FF_FF80; }
                        (SdState::Idle, 2)  => { self.resp[0] = 0x00FF_FF80; self.sd_state = SdState::Ident; }
                        (SdState::Idle, 5)  => { self.resp[0] = 0x20_FF80; }
                        (SdState::Idle, 55) => { self.resp[0] = self.r1(true); }
                        (SdState::Idle, _)  if cmd_index >= 41 && cmd_index <= 52 =>
                            { self.resp[0] = 0x50_FF80; self.sd_state = SdState::Ready; }
                        (SdState::Ready, 41) => { self.resp[0] = 0x50_FF80; }
                        (SdState::Ready, 55) => { self.resp[0] = self.r1(true); }
                        (SdState::Ready, 5)  => { self.resp[0] = 0x20_FF80; }
                        (SdState::Ready, 2)  => { self.resp[0] = 0x00FF_FF80; self.sd_state = SdState::Ident; }
                        (SdState::Ident, 2)  => { self.resp[0] = 0x00FF_FF80; }
                        (SdState::Ident, 3)  => { self.rca = 0x01D0; self.resp[0] = 0x01D0_0000; self.sd_state = SdState::Stby; }
                        (SdState::Ident, 9)  => { self.resp[0] = 0x10_FFFF; self.resp[1] = 0x7F_FF80_9A; }
                        (SdState::Ident, 10) => { self.resp[0] = 0x10_FFFF; self.resp[1] = 0x7F_FF80_9A; }
                        // R1 carries the state at RECEIPT (silicon): CMD7's
                        // response still reads STBY even though the card
                        // transitions to Tran completing it.
                        (SdState::Stby, 7)  => { if (self.arg >> 16) as u16 == self.rca { self.resp[0] = self.r1(false); self.sd_state = SdState::Tran; } }
                        (SdState::Stby, 3)  => { self.resp[0] = self.r1(false); }
                        (SdState::Stby, 9)  => { self.resp[0] = 0x10_FFFF; self.resp[1] = 0x7F_FF80_9A; }
                        (SdState::Stby, 10) => { self.resp[0] = 0x10_FFFF; self.resp[1] = 0x7F_FF80_9A; }
                        // CMD13 (SEND_STATUS) in STBY: mmcsd_verifystate
                        // polls exactly this after CMD3 (NuttX SD init).
                        (SdState::Stby, 13) => { self.resp[0] = self.r1(false); }
                        (SdState::Tran, 7)  => { self.resp[0] = self.r1(false); }
                        (SdState::Tran, 13) => { self.resp[0] = self.r1(false); }
                        (SdState::Tran, 16) => { self.resp[0] = self.r1(false); }
                        (SdState::Tran, 17) => { self.resp[0] = self.r1(false); }
                        (SdState::Tran, 18) => { self.resp[0] = self.r1(false); }
                        // CMD24 WRITE_BLOCK: single-block host-to-card
                        // write. R1 response like a read; the data path
                        // arms below (shared with 17/18) with DTDIR=write
                        // semantics (DCTRL bit 1 set by firmware selects
                        // card-programming direction; TX words stream via
                        // the FIFO port and commit at completion).
                        (SdState::Tran, 24) => { self.resp[0] = self.r1(false); }
                        // CMD25 WRITE_MULTIPLE_BLOCK: R1 like CMD24; the
                        // data arm below shares the write path and the
                        // commit spans every staged block (DLEN bytes
                        // past ARG, image is contiguous). CMD12
                        // STOP_TRANSMISSION terminates CMD18/25 streams
                        // (real drivers always send it) — R1b here.
                        (SdState::Tran, 25) => { self.resp[0] = self.r1(false); }
                        (SdState::Tran, 12) => { self.resp[0] = self.r1(false); }
                        (SdState::Tran, 55) => { self.resp[0] = self.r1(true); }
                        (_, 8) => { self.resp[0] = 0x1AA; }
                        _ => {}
                    }
                    // ACMD handling (application-specific commands, only
                    // valid under the CMD55 prefix):
                    // - ACMD41 (SD_SEND_OP_COND): OCR busy bit follows the
                    //   voltage window — report ready (bit 31) with the
                    //   canned OCR; without the prefix it is an illegal
                    //   command (no response, like silicon).
                    // - ACMD6 (SET_BUS_WIDTH): ARG[1:0] latches WIDBUS
                    //   (1 = 4-bit, 2 = 8-bit); the data path is
                    //   width-agnostic, so the latch IS the contract.
                    // - ACMD13 (SD_STATUS): 512-bit status, canned ready.
                    // - ACMD51 (SEND_SCR): configuration register, canned.
                    if acmd {
                        match cmd_index {
                            // OCR: busy (bit31) | HCS (bit30 — NuttX uses
                            // it to pick block addressing) | window 2.7-3.6V.
                            41 => { self.resp[0] = 0xC0FF_8000; }
                            6 => {
                                self.wide_bus = (self.arg & 3) as u8;
                                self.clkcr = (self.clkcr & !(3 << 11))
                                    | (((self.arg & 3) as u32) << 11);
                                self.resp[0] = self.r1(false);
                            }
                            13 => { self.resp[0] = self.r1(false); }
                            42 => { self.resp[0] = self.r1(false); }
                            // ACMD51 SEND_SCR: 8-byte data transfer like
                            // CMD17 (NuttX mmcsd_get_scr waits DATAEND and
                            // drains the FIFO); canned SCR words are
                            // served by the FIFO read arm (scr_xfer).
                            51 => {
                                self.resp[0] = self.r1(false);
                                self.scr_xfer = true;
                                self.xfer_is_write = false;
                                self.fifo_done = 0;
                                use crate::system::instruction_count;
                                let now = instruction_count();
                                self.xfer_len = if self.dlen > 0 { self.dlen } else { 8 };
                                self.data_start = now;
                                self.data_done_at = now.wrapping_add(self.data_cost(self.xfer_len));
                                self.data_xfer_active = true;
                                crate::system::set_sdio_data_active(true);
                                self.xfer_pending = false;
                                self.dcount = self.xfer_len;
                                self.sta |= 1 << 11;
                                self.sta |= (1 << 12) | (1 << 13);
                                self.fifocnt = self.xfer_len.min(512);
                            }
                            _ => {}
                        }
                    } else if cmd_index == 41 || cmd_index == 51 {
                        // Bare ACMD without prefix: illegal (silicon sends
                        // no response). Clear the decode above.
                        if (self.sd_state, cmd_index) == (SdState::Ready, 41)
                            || (self.sd_state, cmd_index) == (SdState::Idle, 41)
                        {
                            self.resp = [0; 4];
                        }
                        if cmd_index == 51 {
                            self.resp = [0; 4];
                        }
                    }
                    // CMD55 latches the prefix for the NEXT command.
                    if cmd_index == 55 {
                        self.app_pending = true;
                    }

                    // No-response commands (WAITRESP==0, e.g. CMD0) latch
                    // CMDSENT (bit 7) — NuttX H7 waitresponse polls exactly
                    // that bit for MMCSD_NO_RESPONSE; response commands
                    // latch CMDREND (bit 6) below.
                    if waitresp == 0 {
                        self.sta |= 1 << 7; // CMDSENT
                    }
                    // CMDREND latches at CMD time (the response path is
                    // immediate in the model). DBCKEND/DATAEND latch ONLY
                    // at data-block completion (poll_data_done) — never
                    // here: an earlier revision set DBCKEND from the CMD
                    // wait-type bits, so every command arrived with
                    // DBCKEND pre-set and drivers polling DBCKEND exited
                    // before the completion window elapsed (CMD24 commits
                    // never ran — the write vanished while flags looked
                    // normal).
                    self.sta |= 1 << 6;

                    if cmd_index == 17 || cmd_index == 18 || cmd_index == 24 || cmd_index == 25 {
                        // Latch the direction NOW (see xfer_is_write docs)
                        // and reset the FIFO drain snapshot (new transfer,
                        // FIFO refills from the block start).
                        self.xfer_is_write = cmd_index == 24 || cmd_index == 25;
                        self.fifo_done = 0;
                        // New transfer generation: prior sectors' DMA
                        // TC must not release this transfer's gate.
                        self.dma_tc_done = false;
                        // Data transfer: arm the timed completion (DATAEND/
                        // DBCKEND latch at data_done_at, not instantly).
                        // DTIMER timeout: if the programmed data timeout is
                        // shorter than the width-scaled cost, the transfer
                        // ends in DTIMEOUT instead (silicon watchdog).
                        use crate::system::instruction_count;
                        let now = instruction_count();
                        let cost = self.data_cost(self.dlen);
                        self.xfer_len = self.dlen;
                        self.data_start = now;
                        self.data_done_at = now.wrapping_add(cost);
                        self.arm_due_hint();
                        self.data_xfer_active = true;
                        crate::system::set_sdio_data_active(true);
                        if self.xfer_is_write {
                            crate::system::set_sdio_d0_busy_until(
                                self.data_done_at.wrapping_add(SDIO_WRITE_SETTLE));
                        }
                        self.xfer_pending = false;
                        self.dcount = self.dlen;
                        // CMDACT + TXACT/RXACT reflect an ARMED transfer at
                        // once (firmware polls these before DATAEND);
                        // DBCKEND/DATAEND wait for the window. Error flags
                        // NEVER latch here — only the completion, timeout,
                        // and fault paths set them (an earlier revision
                        // ORed DCRCFAIL + DTIMEOUT at arm, poisoning every
                        // transfer's status from issue time).
                        self.sta |= 1 << 11; // CMDACT
                        self.sta |= (1 << 12) | (1 << 13); // TXACT+RXACT
                        self.fifocnt = self.dlen.min(512);
                        // Overrun/underrun staging: a zero-length transfer
                        // with the data path enabled is a firmware bug —
                        // silicon flags RXOVERR (read) / TXUNDERR (write)
                        // by direction. Latched now (not timed).
                        if self.dlen == 0 {
                            if self.dctrl & (1 << 1) != 0 {
                                self.sta |= 1 << 4; // TXUNDERR (to card)
                            } else {
                                self.sta |= 1 << 5; // RXOVERR (from card)
                            }
                        }
                        self.poll_data_done(sys);
                    }

                    self.fire_interrupts(sys);
                }
            }
            0x24 => self.dtimer = value,
            0x28 => { self.dlen = value & 0x1FF_FFFF; self.dcount = value & 0x1FF_FFFF; }
            0x2C => {
                let old_dten = self.dctrl & 1;
                // 0x5F3F: legacy fields + bit14 (H7-class SDMMC DMAEN,
                // RM0433 — the H7 SVD omits the field; F4 reserved).
                self.dctrl = value & 0x5F3F;
                // No DMAEN capture needed here: the TX DATAEND gate in
                // poll_data_done reads DMAEN live from dctrl (PX4
                // toggles DMAEN around the DTEN writes; ring-proven).
                // DTEN clear while a transfer is in flight pauses it to
                // pending (silicon: the data path stops, TXACT/RXACT
                // drop; a later DTEN set restarts the DPSM — PX4/NuttX
                // stm32_sdmmc writes DTEN=0 after CMD24 then sets DTEN
                // to start the write, and aborting permanently there
                // wedged mkfatfs forever). A clean halt latches no
                // error flags — only ICR clears flags, and only the
                // completion/timeout/fault paths set them (an earlier
                // revision treated DTEN *set* as the abort and latched
                // DTIMEOUT + RXOVERR, so every normal pre-CMD DCTRL
                // configuration poisoned STA with errors).
                if self.dctrl & 1 == 0 && self.data_xfer_active {
                    self.data_xfer_active = false;
                    crate::system::set_sdio_data_active(false);
                    self.xfer_pending = true;
                    self.sta &= !((1 << 12) | (1 << 13));
                    self.fifocnt = 0;
                } else if old_dten == 0 && self.dctrl & 1 == 1 && self.xfer_pending && !self.data_xfer_active {
                    // DTEN rising edge: (re)start the data window.
                    use crate::system::instruction_count;
                    let now = instruction_count();
                    self.xfer_len = self.dlen;
                    self.data_start = now;
                    self.data_done_at = now.wrapping_add(self.data_cost(self.dlen));
                    self.arm_due_hint();
                    self.data_xfer_active = true;
                    crate::system::set_sdio_data_active(true);
                    self.xfer_pending = false;
                    self.dcount = self.dlen;
                    self.fifocnt = self.dlen.min(512);
                    self.sta |= 1 << 11; // CMDACT
                    self.sta |= (1 << 12) | (1 << 13); // TXACT+RXACT
                    self.poll_data_done(sys);
                }
            }
            0x38 => {
                self.sta &= !value;
                // SDIOITC (bit 22) clears the card-interrupt latch too.
                if value & (1 << 22) != 0 {
                    self.sdio_it = false;
                }
            }
            0x3C => {
                self.mask = value & 0x7FFF_FFFF;
                self.fire_interrupts(sys);
            }
            0x80 => {
                // FIFO port, direction-aware (latched at CMD time in
                // `xfer_is_write` — self.cmd is overwritten by the NEXT
                // command before completion polls, so re-deriving the
                // direction from cmd here would misroute: after CMD24
                // stages words, a following CMD17 would flip cmd to 17
                // while the CMD24 completion is still pending).
                // - reads (CMD17/18): a CPU-side word drains the
                //   in-flight transfer (DCOUNT/FIFOCNT follow down).
                // - CMD24 (host-to-card write): the word is STAGED (not
                //   drained): DCOUNT/FIFOCNT still follow down (silicon
                //   TXFIFO level), and the staged words commit into the
                //   card image at completion (see poll_data_done).
                // Stage write words even while paused (pending): the JS
                // DMA driver may drain the whole transfer at a step
                // boundary that lands before the guest's DTEN rising
                // edge — those words must still commit at completion.
                if self.xfer_is_write && (self.data_xfer_active || self.xfer_pending)
                    && self.tx_stage.len() < TX_STAGE_CAP {
                    self.tx_stage.push(value);
                }
                if self.data_xfer_active && self.dcount > 0 {
                    self.dcount = self.dcount.saturating_sub(4);
                    self.fifocnt = self.dcount.min(512);
                }
                self.fifo = value;
            }
            _ => {}
        }
    }
    fn tick(&mut self, sys: &System) {
        self.poll_cmd_timeout(sys);
        self.poll_data_done(sys);
    }
}

#[cfg(test)]
mod gap10_tests {
    use super::*;

    fn sdio() -> (std::rc::Rc<System>, Box<dyn Peripheral>) {
        let sys = crate::system::test_dummy_system();
        let mut s = Sdio::new("SDIO").unwrap();
        {
            let d = s.as_any_mut().downcast_mut::<Sdio>().unwrap();
            d.bind_card(4);
        }
        (sys, s)
    }

    fn cmd(sys: &System, s: &mut Box<dyn Peripheral>, idx: u8, arg: u32) {
        s.write(sys, 0x08, arg);
        s.write(sys, 0x0C, 0x40 | idx as u32);
    }

    // CMD24 single-block write commits staged FIFO words; CMD17 reads
    // them back through the FIFO port (image round-trip).
    #[test]
    fn cmd24_write_round_trips_through_cmd17() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let (sys, mut s) = sdio();
        // Tran state: CMD7 select (rca programmed by CMD3 path is 0x1D0
        // only after Ident; force Tran via CMD7 with matching RCA after
        // walking Idle->Ident->Stby quickly).
        cmd(&sys, &mut s, 0, 0);
        cmd(&sys, &mut s, 2, 0);
        cmd(&sys, &mut s, 3, 0);
        s.write(&sys, 0x08, 0x01D0_0000);
        cmd(&sys, &mut s, 7, 0x01D0_0000);
        // CMD24 block 2: stage 4 words via FIFO, generous DTIMER.
        s.write(&sys, 0x24, 0xFFFFF);
        s.write(&sys, 0x28, 512);
        s.write(&sys, 0x2C, 0); // DTDIR=read-path but CMD24 forces TX stage
        cmd(&sys, &mut s, 24, 2);
        for w in [0x11111111u32, 0x22222222, 0x33333333, 0x44444444] {
            s.write(&sys, 0x80, w);
        }
        INSTRUCTION_COUNT.fetch_add(20000, Ordering::Relaxed);
        let sta = s.read(&sys, 0x34);
        assert_ne!(sta & (1 << 8), 0, "DATAEND after CMD24, sta={:#x}", sta);
        // CMD17 the same block back: first FIFO word = staged word 0.
        s.write(&sys, 0x28, 512);
        cmd(&sys, &mut s, 17, 2);
        INSTRUCTION_COUNT.fetch_add(20000, Ordering::Relaxed);
        let _ = s.read(&sys, 0x34);
        assert_eq!(s.read(&sys, 0x80), 0x11111111, "round-trip word 0");
        assert_eq!(s.read(&sys, 0x80), 0x22222222, "round-trip word 1");
    }

    // TX DMA pend order (PX4 mkfatfs INVPC): a DMA-armed CMD24 must
    // not latch DATAEND before the DMA stream's TC (silicon: TC = last
    // FIFO push, strictly before DATAEND = card accepted + CRC).
    // Fail-pre: DATAEND latched at window end with no TC note.
    #[test]
    fn tx_dma_gate_defers_dataend_until_dma_tc() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let (sys, mut s) = sdio();
        {
            let d = s.as_any_mut().downcast_mut::<Sdio>().unwrap();
            d.set_base(0x40012C00);
        }
        cmd(&sys, &mut s, 0, 0);
        cmd(&sys, &mut s, 2, 0);
        cmd(&sys, &mut s, 3, 0);
        s.write(&sys, 0x08, 0x01D0_0000);
        cmd(&sys, &mut s, 7, 0x01D0_0000);
        s.write(&sys, 0x24, 0xFFFFF);
        s.write(&sys, 0x28, 512);
        s.write(&sys, 0x2C, 0x8); // DMAEN (bit3), DTEN=0 pre-arm (PX4 shape)
        cmd(&sys, &mut s, 24, 2);
        s.write(&sys, 0x80, 0x11111111);
        INSTRUCTION_COUNT.fetch_add(20000, Ordering::Relaxed);
        let sta = s.read(&sys, 0x34);
        assert_eq!(sta & (1 << 8), 0, "DATAEND gated until DMA TC, sta={:#x}", sta);
        assert_eq!(sta & (1 << 3), 0, "no DTIMEOUT while gated, sta={:#x}", sta);
        // DMA TC lands (system.rs mark_dma_completed -> note_dma_tc).
        s.as_any_mut().downcast_mut::<Sdio>().unwrap().note_dma_tc();
        let sta = s.read(&sys, 0x34);
        assert_ne!(sta & (1 << 8), 0, "DATAEND after DMA TC, sta={:#x}", sta);
    }

    // Gate scope: PIO writes (DMAEN clear) latch DATAEND at the window
    // as before; a DMA-armed write with a short DTIMER still times out
    // (DTIMEOUT arm is ungated, ahead of the gate).
    #[test]
    fn tx_gate_scope_pio_and_timeout_ungated() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let (sys, mut s) = sdio();
        s.as_any_mut().downcast_mut::<Sdio>().unwrap().set_base(0x40012C00);
        cmd(&sys, &mut s, 0, 0);
        cmd(&sys, &mut s, 2, 0);
        cmd(&sys, &mut s, 3, 0);
        s.write(&sys, 0x08, 0x01D0_0000);
        cmd(&sys, &mut s, 7, 0x01D0_0000);
        // PIO: DMAEN clear.
        s.write(&sys, 0x24, 0xFFFFF);
        s.write(&sys, 0x28, 512);
        s.write(&sys, 0x2C, 0);
        cmd(&sys, &mut s, 24, 1);
        INSTRUCTION_COUNT.fetch_add(20000, Ordering::Relaxed);
        let sta = s.read(&sys, 0x34);
        assert_ne!(sta & (1 << 8), 0, "PIO DATAEND ungated, sta={:#x}", sta);
        // DMA-armed but DTIMER=0: DTIMEOUT fires despite the gate.
        s.write(&sys, 0x38, (1 << 8) | (1 << 3)); // ICR clear sticky flags
        s.write(&sys, 0x24, 0);
        s.write(&sys, 0x28, 512);
        s.write(&sys, 0x2C, 0x8);
        cmd(&sys, &mut s, 24, 1);
        INSTRUCTION_COUNT.fetch_add(20000, Ordering::Relaxed);
        let sta = s.read(&sys, 0x34);
        assert_ne!(sta & (1 << 3), 0, "DTIMEOUT ungated, sta={:#x}", sta);
        assert_eq!(sta & (1 << 8), 0, "no DATAEND on timeout, sta={:#x}", sta);
    }

    // H7 wire window (RM0433/SVD CLKCR.CLKDIV): SDMMC_CK =
    // SDMMCCLK/(2*CLKDIV), CLKDIV=0 -> division 1. With CLKDIV=4 the
    // 1-bit 512 B window is (512*8)*8 + 64*8 = 33280 insts; the old
    // F4 div law ((clkcr&0xFF)+1 = 5) closed it at 20800. State must
    // still hold at +25000 and release by +34000.
    // Fail-pre: F4-law div makes state 1 at +25000.
    #[test]
    fn h7_clkdiv_window_uses_twice_field_law() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let (sys, mut s) = sdio();
        s.as_any_mut().downcast_mut::<Sdio>().unwrap().set_base(0x4802_2400);
        cmd(&sys, &mut s, 0, 0);
        cmd(&sys, &mut s, 2, 0);
        cmd(&sys, &mut s, 3, 0);
        s.write(&sys, 0x08, 0x01D0_0000);
        cmd(&sys, &mut s, 7, 0x01D0_0000);
        s.write(&sys, 0x04, 4); // CLKCR CLKDIV=4 (H7 [9:0])
        s.write(&sys, 0x24, 0xFFFFF);
        s.write(&sys, 0x28, 512);
        s.write(&sys, 0x2C, 1 << 14); // H7-class DMAEN bit14
        cmd(&sys, &mut s, 24, 2);
        let state = |s: &mut Box<dyn Peripheral>| {
            s.as_any_mut().downcast_mut::<Sdio>().unwrap().tx_dma_ready_state()
        };
        INSTRUCTION_COUNT.fetch_add(25000, Ordering::Relaxed);
        assert_eq!(state(&mut s), 0, "H7 window still open at +25000 (div=8 law)");
        INSTRUCTION_COUNT.fetch_add(9000, Ordering::Relaxed);
        assert_eq!(state(&mut s), 1, "H7 window elapsed by +34000");
    }

    // CMD25 multi-block write: R1 armed, data path arms as write, and
    // the commit spans consecutive blocks (not just the first 512 B).
    // CMD12 answers R1 (drivers terminate CMD18/25 streams with it).
    #[test]
    fn cmd25_write_spans_two_blocks_and_cmd12_answers() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let (sys, mut s) = sdio();
        cmd(&sys, &mut s, 0, 0);
        cmd(&sys, &mut s, 2, 0);
        cmd(&sys, &mut s, 3, 0);
        s.write(&sys, 0x08, 0x01D0_0000);
        cmd(&sys, &mut s, 7, 0x01D0_0000);
        s.write(&sys, 0x24, 0xFFFFF);
        s.write(&sys, 0x28, 1024);
        s.write(&sys, 0x2C, 0);
        cmd(&sys, &mut s, 25, 1);
        assert_eq!(s.read(&sys, 0x14), 0x900, "CMD25 R1 response (Tran|ready)");
        let pat = |i: u32| 0xC0FF_EE00u32.wrapping_add(i);
        for i in 0..256u32 {
            s.write(&sys, 0x80, pat(i));
        }
        let mut sta = 0;
        for _ in 0..50 {
            INSTRUCTION_COUNT.fetch_add(20000, Ordering::Relaxed);
            sta = s.read(&sys, 0x34);
            if sta & (1 << 8) != 0 { break; }
        }
        assert_ne!(sta & (1 << 8), 0, "DATAEND after CMD25, sta={:#x}", sta);
        let d = s.as_any_mut().downcast_mut::<Sdio>().unwrap();
        let b1 = d.read_block(1);
        let b2 = d.read_block(2);
        for i in 0..128u32 {
            let w1 = u32::from_le_bytes(b1[(i as usize) * 4..(i as usize) * 4 + 4].try_into().unwrap());
            let w2 = u32::from_le_bytes(b2[(i as usize) * 4..(i as usize) * 4 + 4].try_into().unwrap());
            assert_eq!(w1, pat(i), "block1 word {i}");
            assert_eq!(w2, pat(128 + i), "block2 word {i}");
        }
        cmd(&sys, &mut s, 12, 0);
        assert_eq!(s.read(&sys, 0x14), 0x900, "CMD12 R1 response (Tran|ready)");
    }

    // PX4/NuttX write order: CMD24 issued, DCTRL written with DTEN=0,
    // then DTEN set to start the DPSM. The DTEN=0 write must PAUSE the
    // armed transfer (TXACT drops, no DATAEND), staged FIFO words must
    // survive the pause, and the DTEN rising edge must restart the
    // window to a normal DATAEND commit.
    #[test]
    fn cmd24_dten_pause_and_restart() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let (sys, mut s) = sdio();
        cmd(&sys, &mut s, 0, 0);
        cmd(&sys, &mut s, 2, 0);
        cmd(&sys, &mut s, 3, 0);
        s.write(&sys, 0x08, 0x01D0_0000);
        cmd(&sys, &mut s, 7, 0x01D0_0000);
        s.write(&sys, 0x24, 0xFFFFF);
        s.write(&sys, 0x28, 512);
        s.write(&sys, 0x2C, 0); // DTEN=0 config
        cmd(&sys, &mut s, 24, 1);
        s.write(&sys, 0x2C, 0); // DTEN=0 after CMD: pause, not death
        let sta = s.read(&sys, 0x34);
        assert_eq!(sta & (1 << 8), 0, "no DATAEND while paused, sta={:#x}", sta);
        assert_eq!(sta & (1 << 12), 0, "TXACT dropped on pause, sta={:#x}", sta);
        // FIFO words staged while paused (early DMA drain shape).
        for w in [0xAAAA_0001u32, 0xBBBB_0002, 0xCCCC_0003, 0xDDDD_0004] {
            s.write(&sys, 0x80, w);
        }
        s.write(&sys, 0x2C, 1); // DTEN rising edge restarts the window
        INSTRUCTION_COUNT.fetch_add(20000, Ordering::Relaxed);
        let sta = s.read(&sys, 0x34);
        assert_ne!(sta & (1 << 8), 0, "DATAEND after DTEN restart, sta={:#x}", sta);
        assert_eq!(sta & (1 << 11), 0, "CMDACT cleared at completion, sta={:#x}", sta);
        let d = s.as_any_mut().downcast_mut::<Sdio>().unwrap();
        let b = d.read_block(1);
        let w0 = u32::from_le_bytes(b[0..4].try_into().unwrap());
        let w3 = u32::from_le_bytes(b[12..16].try_into().unwrap());
        assert_eq!((w0, w3), (0xAAAA_0001, 0xDDDD_0004), "paused-stage words committed");
    }

    // DPSM mirror publication (PX4 SDIO-DMA gate): a data CMD arm sets
    // SDIO_DATA_ACTIVE (the DMA queue releases only then); the DTIMEOUT
    // completion clears it again.
    #[test]
    fn cmd17_arm_publishes_dpsm_mirror() {
        use crate::system::{set_sdio_data_active, sdio_data_active, INSTRUCTION_COUNT};
        use std::sync::atomic::Ordering;
        set_sdio_data_active(false);
        let (sys, mut s) = sdio_unbound();
        s.write(&sys, 0x24, 10_000); // DTIMER
        s.write(&sys, 0x28, 512); // DLEN
        cmd(&sys, &mut s, 17, 0);
        assert!(sdio_data_active(), "CMD17 arm publishes DPSM active");
        INSTRUCTION_COUNT.fetch_add(200_000, Ordering::Relaxed);
        let _ = s.read(&sys, 0x34); // STA poll: DTIMEOUT completion
        assert!(!sdio_data_active(), "DTIMEOUT completion clears the mirror");
    }

    // DAT0 busy-line mirror: a write CMD holds D0 low through the data
    // window + programming settle, releases high after; the GPIO PC8
    // IDR mirror follows (powered-gated). PX4/NuttX WRCOMPLETE waits
    // on this line — without it mkfatfs never leaves the first write.
    #[test]
    fn d0_busy_mirror_write_window() {
        use crate::system::{sdio_d0_busy, set_sdio_d0_powered, INSTRUCTION_COUNT};
        use std::sync::atomic::Ordering;
        set_sdio_d0_powered(false);
        crate::system::set_sdio_d0_busy_until(0);
        let (sys, mut s) = sdio_unbound();
        s.write(&sys, 0x28, 512); // DLEN
        cmd(&sys, &mut s, 24, 0); // write arm publishes busy_until (unpowered)
        assert!(!sdio_d0_busy(), "unpowered: D0 mirror inert");
        s.write(&sys, 0x00, 3); // POWER on
        assert!(sdio_d0_busy(), "write window: card busy, D0 low");
        let idr_busy = sys.p.gpio.borrow_mut().read_port(&sys, 2);
        assert_eq!(idr_busy & (1 << 8), 0, "PC8 IDR low while busy: {:#x}", idr_busy);
        INSTRUCTION_COUNT.fetch_add(2_000_000, Ordering::Relaxed);
        assert!(!sdio_d0_busy(), "settle elapsed: card ready, D0 high");
        let idr_ready = sys.p.gpio.borrow_mut().read_port(&sys, 2);
        assert_ne!(idr_ready & (1 << 8), 0, "PC8 IDR high when ready: {:#x}", idr_ready);
    }

    // Slot-empty instance (no bind_card): silicon with no card in the
    // slot. Commands must never complete — see cmd_slot_empty.
    fn sdio_unbound() -> (std::rc::Rc<System>, Box<dyn Peripheral>) {
        let sys = crate::system::test_dummy_system();
        (sys, Sdio::new("SDIO").unwrap())
    }

    // Unbound CMD0 (legacy 0x40 trigger, WAITRESP=short): no CMDREND /
    // DATAEND ever, CTIMEOUT after the response window, CMDACT cleared,
    // response registers stay zero. Bound CMD0 still CMDRENDs instantly
    // (existing pins above walk the full bound sequence).
    #[test]
    fn unbound_cmd0_never_cmdrend_latches_ctimeout() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let (sys, mut s) = sdio_unbound();
        cmd(&sys, &mut s, 0, 0);
        let sta = s.read(&sys, 0x34);
        assert_eq!(sta & (1 << 6), 0, "no CMDREND immediately after unbound CMD0, sta={:#x}", sta);
        INSTRUCTION_COUNT.fetch_add(200_000, Ordering::Relaxed);
        let sta = s.read(&sys, 0x34);
        assert_eq!(sta & (1 << 6), 0, "no CMDREND after window, sta={:#x}", sta);
        assert_eq!(sta & (1 << 8), 0, "no DATAEND, sta={:#x}", sta);
        assert_ne!(sta & (1 << 2), 0, "CTIMEOUT latched after response window, sta={:#x}", sta);
        assert_eq!(sta & (1 << 11), 0, "CMDACT cleared at timeout, sta={:#x}", sta);
        assert_eq!(s.read(&sys, 0x14), 0, "RESP1 stays zero slot-empty");
    }

    // Unbound CMD17: no CMDREND/DATAEND/DBCKEND ever. The armed data
    // path can only end in DTIMEOUT once DTIMER clocks elapse.
    #[test]
    fn unbound_cmd17_never_dataend_times_out_data() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let (sys, mut s) = sdio_unbound();
        s.write(&sys, 0x24, 10_000); // DTIMER
        s.write(&sys, 0x28, 512); // DLEN
        cmd(&sys, &mut s, 17, 0);
        INSTRUCTION_COUNT.fetch_add(200_000, Ordering::Relaxed);
        let sta = s.read(&sys, 0x34);
        assert_eq!(sta & (1 << 6), 0, "no CMDREND, sta={:#x}", sta);
        assert_eq!(sta & (1 << 8), 0, "no DATAEND slot-empty, sta={:#x}", sta);
        assert_eq!(sta & (1 << 10), 0, "no DBCKEND slot-empty, sta={:#x}", sta);
        assert_ne!(sta & (1 << 2), 0, "CTIMEOUT latched, sta={:#x}", sta);
        assert_ne!(sta & (1 << 3), 0, "DTIMEOUT latched past DTIMER, sta={:#x}", sta);
        assert_eq!(s.read(&sys, 0x14), 0, "RESP1 stays zero slot-empty");
    }

    // Unbound CMD55 must not latch APP_CMD: a following ACMD41 gets no
    // OCR response and ACMD6 does not latch a bus width — the card state
    // machine never advances without a card.
    #[test]
    fn unbound_cmd55_does_not_latch_app_cmd() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let (sys, mut s) = sdio_unbound();
        cmd(&sys, &mut s, 55, 0);
        cmd(&sys, &mut s, 41, 0);
        INSTRUCTION_COUNT.fetch_add(200_000, Ordering::Relaxed);
        let sta = s.read(&sys, 0x34);
        assert_eq!(sta & (1 << 6), 0, "no CMDREND for unbound ACMD41, sta={:#x}", sta);
        assert_eq!(s.read(&sys, 0x14), 0, "no OCR response slot-empty");
        cmd(&sys, &mut s, 55, 0);
        s.write(&sys, 0x08, 1);
        cmd(&sys, &mut s, 6, 1);
        let d = s.as_any_mut().downcast_mut::<Sdio>().unwrap();
        assert_eq!(d.bus_width(), 0, "ACMD6 width not latched slot-empty");
        assert_eq!(d.card_blocks(), 0, "still unbound");
    }

    // H7 SDMMC2 CPSMEN trigger (PX4 FMUv6x spin): NuttX stm32_sendcmd
    // issues non-data commands with CPSMEN(bit12)|WAITRESP[9:8] only —
    // no CMDTRANS. Pre-fix the 0x40-only gate dropped the write, so
    // CMDREND never latched and stm32_waitresponse (mask 0x45, timeout
    // SDMMC_LONGTIMEOUT) spun forever.
    #[test]
    fn h7_sdmmc2_cpsmen_trigger_bound_cmdrend() {
        let sys = crate::system::test_dummy_system();
        let mut s = Sdio::new("SDMMC2").unwrap();
        s.as_any_mut().downcast_mut::<Sdio>().unwrap().bind_card(4);
        s.write(&sys, 0x08, 0);
        s.write(&sys, 0x0C, 0x1000 | 0x100 | 55); // CPSMEN | SHORT resp | CMD55
        let sta = s.read(&sys, 0x34);
        assert_ne!(sta & (1 << 6), 0, "CMDREND latched on CPSMEN issue, sta={:#x}", sta);
        assert_eq!(s.read(&sys, 0x14), 0x20, "CMD55 idle R1 = APP_CMD only");
    }

    // Same H7 issue encoding on an UNBOUND SDMMC2 (the pre-bind-fix
    // harness shape): CTIMEOUT must latch after the response window,
    // which is what lets a cardless waitresponse exit at all.
    #[test]
    fn h7_sdmmc2_cpsmen_trigger_unbound_ctimeout() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let mut s = Sdio::new("SDMMC2").unwrap();
        s.write(&sys, 0x08, 0);
        s.write(&sys, 0x0C, 0x1000 | 0x100 | 0); // CPSMEN | SHORT resp | CMD0
        INSTRUCTION_COUNT.fetch_add(200_000, Ordering::Relaxed);
        let sta = s.read(&sys, 0x34);
        assert_eq!(sta & (1 << 6), 0, "no CMDREND slot-empty, sta={:#x}", sta);
        assert_ne!(sta & (1 << 2), 0, "CTIMEOUT latched after response window, sta={:#x}", sta);
    }

    // Bound NO_RESPONSE command (H7 CMD0 encoding) latches CMDSENT
    // (bit 7) — the bit NuttX H7 waitresponse polls for CMD0.
    #[test]
    fn h7_bound_cmd0_latches_cmdsent() {
        let sys = crate::system::test_dummy_system();
        let mut s = Sdio::new("SDMMC2").unwrap();
        s.as_any_mut().downcast_mut::<Sdio>().unwrap().bind_card(4);
        s.write(&sys, 0x08, 0);
        s.write(&sys, 0x0C, 0x1000 | 0); // CPSMEN | NO_RESPONSE | CMD0
        let sta = s.read(&sys, 0x34);
        assert_ne!(sta & (1 << 7), 0, "CMDSENT latched for CMD0, sta={:#x}", sta);
    }

    // Retention cap (round-6 audit): guest FIFO spam inside one CMD24
    // window stages at most TX_STAGE_CAP words.
    #[test]
    fn tx_stage_capped() {
        let (sys, mut s) = sdio();
        cmd(&sys, &mut s, 0, 0);
        cmd(&sys, &mut s, 2, 0);
        cmd(&sys, &mut s, 3, 0);
        s.write(&sys, 0x08, 0x01D0_0000);
        cmd(&sys, &mut s, 7, 0x01D0_0000);
        s.write(&sys, 0x24, 0xFFFFF);
        s.write(&sys, 0x28, ((super::TX_STAGE_CAP + 100) * 4) as u32);
        cmd(&sys, &mut s, 24, 0);
        for _ in 0..(super::TX_STAGE_CAP + 100) {
            s.write(&sys, 0x80, 0xDEADBEEF);
        }
        let d = s.as_any_mut().downcast_mut::<Sdio>().unwrap();
        assert_eq!(d.tx_stage.len(), super::TX_STAGE_CAP, "tx_stage capped");
    }

    // PX4/NuttX identify walk (mmcsd_cardidentify + sdinitialize):
    // CMD0 -> CMD55 (R1 clean, APP_CMD set) -> ACMD41 (OCR busy|HCS) ->
    // CMD2 -> CMD3 (R6) -> CMD13 in STBY (verifystate) -> CMD9 ->
    // CMD7 (R1 still STBY) -> CMD16 -> CMD55+ACMD51 (SCR data, DATAEND)
    // -> CMD55+ACMD6. Every R1 must have zero bits under NuttX's
    // MMCSD_R1_ERRORMASK (0xfdffe088) — the canned 0x001D0000 looped
    // PX4 on CMD55 forever.
    #[test]
    fn nuttx_identify_sequence_r1_clean_and_scr_arms() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        const R1_ERR: u32 = 0xfdff_e088;
        let (sys, mut s) = sdio();
        let r1 = s.read(&sys, 0x14);
        assert_eq!(r1 & R1_ERR, 0);
        cmd(&sys, &mut s, 0, 0);
        cmd(&sys, &mut s, 55, 0);
        let resp = s.read(&sys, 0x14);
        assert_eq!(resp, 0x20, "CMD55 idle R1 = APP_CMD only: {resp:#x}");
        assert_eq!(resp & R1_ERR, 0, "CMD55 R1 error bits: {resp:#x}");
        cmd(&sys, &mut s, 41, 0x51FF_8000);
        let ocr = s.read(&sys, 0x14);
        assert_eq!(ocr, 0xC0FF_8000, "ACMD41 OCR busy|HCS|window: {ocr:#x}");
        cmd(&sys, &mut s, 2, 0);
        cmd(&sys, &mut s, 3, 0);
        assert_eq!(s.read(&sys, 0x14), 0x01D0_0000, "CMD3 R6 RCA");
        cmd(&sys, &mut s, 13, 0x01D0_0000);
        let resp = s.read(&sys, 0x14);
        assert_eq!(resp, 0x700, "CMD13 STBY R1: {resp:#x}");
        assert_eq!(resp & R1_ERR, 0);
        cmd(&sys, &mut s, 9, 0x01D0_0000);
        assert_eq!(s.read(&sys, 0x14), 0x10_FFFF, "CMD9 CSD word0 in STBY");
        cmd(&sys, &mut s, 7, 0x01D0_0000);
        let resp = s.read(&sys, 0x14);
        assert_eq!(resp, 0x700, "CMD7 R1 = state at receipt (STBY): {resp:#x}");
        assert_eq!(resp & R1_ERR, 0);
        // SCR read: CMD16(8) then CMD55+ACMD51 with DLEN=8 armed.
        s.write(&sys, 0x24, 0xFFFFF);
        s.write(&sys, 0x28, 8);
        cmd(&sys, &mut s, 16, 8);
        assert_eq!(s.read(&sys, 0x14), 0x900, "CMD16 Tran R1");
        cmd(&sys, &mut s, 55, 0x01D0_0000);
        let resp = s.read(&sys, 0x14);
        assert_eq!(resp, 0x920, "CMD55 Tran R1 = Tran|ready|APP_CMD: {resp:#x}");
        assert_eq!(resp & R1_ERR, 0);
        cmd(&sys, &mut s, 51, 0);
        let resp = s.read(&sys, 0x14);
        assert_eq!(resp, 0x900, "ACMD51 R1: {resp:#x}");
        assert_eq!(resp & R1_ERR, 0);
        let w0 = s.read(&sys, 0x80);
        assert_eq!(w0 & 0xF, 2, "SCR SD_VERSION=2: {w0:#x}");
        assert_eq!((w0 >> 8) & 0xF, 0b0101, "SCR bus widths 1+4bit: {w0:#x}");
        INSTRUCTION_COUNT.fetch_add(200_000, Ordering::Relaxed);
        let sta = s.read(&sys, 0x34);
        assert_ne!(sta & (1 << 8), 0, "DATAEND after ACMD51 SCR, sta={sta:#x}");
        assert_eq!(sta & (1 << 11), 0, "CMDACT cleared at completion, sta={sta:#x}");
        // Wide-bus: CMD55+ACMD42, CMD55+ACMD6, CMD24 all clean R1.
        cmd(&sys, &mut s, 55, 0x01D0_0000);
        cmd(&sys, &mut s, 42, 0);
        assert_eq!(s.read(&sys, 0x14), 0x900, "ACMD42 Tran R1");
        cmd(&sys, &mut s, 55, 0x01D0_0000);
        cmd(&sys, &mut s, 6, 2);
        let resp = s.read(&sys, 0x14);
        assert_eq!(resp, 0x900, "ACMD6 Tran R1: {resp:#x}");
        assert_eq!(resp & R1_ERR, 0);
        cmd(&sys, &mut s, 24, 0);
        let resp = s.read(&sys, 0x14);
        assert_eq!(resp, 0x900, "CMD24 Tran R1: {resp:#x}");
        assert_eq!(resp & R1_ERR, 0);
    }
}
