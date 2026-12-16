use crate::system::{System, get_uart_output};
use crate::ext_devices::ExtDevices;
use super::Peripheral;

const USART_IRQ_OFFSET: i32 = 37;

fn usart_irq(name: &str) -> Option<i32> {
    match name {
        // STM32WB0 names its USART1 block plain "USART"
        // (stm32wb09.svd USART @0x41004000; USART1_IRQn = 8 in
        // stm32wb09.h). Only WB0 SVDs use the digitless name.
        "USART" => Some(8),
        "USART1" => Some(37),
        "USART2" => Some(38),
        "USART3" => Some(39),
        "UART4" => Some(52),
        "UART5" => Some(53),
        "USART6" => Some(71),
        "UART7" => Some(82),
        "UART8" => Some(83),
        // WB55 LPUART1 (SVD IRQ 37; derivedFrom USART1, so the
        // mod.rs wb_layout detection flips its layout like USART1).
        "LPUART1" => Some(37),
        // STM32G071 LPUART (SVD names the block plain "LPUART";
        // shares USART3_USART4_LPUART1 = IRQ29 per stm32g071.svd).
        // The mod.rs USART IRQ override keeps per-map seats exact
        // where the SVD declares interrupts on the block itself.
        "LPUART" => Some(29),
        // STM32F0 USART4/USART5 (F0x2 USART3_4 / F0x0
        // USART3_4_5_6 = IRQ29, stm32f0x2.svd / stm32f0x0.svd;
        // F4 maps name these UART4/UART5 instead).
        "USART4" => Some(29),
        "USART5" => Some(29),
        // High-numbered instances (defaults from the SVD that carries
        // them; the mod.rs USART override re-seats per map where the
        // SVD declares a matching interrupt): F413 UART9=83/UART10=53
        // (stm32f413.svd), H563 USART10=86/USART11=87/UART12=101
        // (stm32h563.svd). N657 seats differ (167/168) and ride the
        // override.
        "UART9" => Some(83),
        "UART10" => Some(53),
        "USART10" => Some(86),
        "USART11" => Some(87),
        "UART12" => Some(101),
        _ => None,
    }
}

pub struct Usart {
    sr: u32,
    dr: u32,
    brr: u32,
    cr1: u32,
    cr2: u32,
    cr3: u32,
    gtp: u32,
    /// Cumulative emitted-byte count since instance creation (the
    /// `uart_tx_len` scope probe). Bytes themselves are NOT retained:
    /// census (§261 fix) found no byte-content consumer — the real sink
    /// is the global UART_OUTPUT (take()-drained by the JS driver), and
    /// only the length is ever observed externally (CTSE-hold delta
    /// checks, Serial txLen display). Silicon's shifter retains nothing
    /// either; a Vec here grew ~308 B/HTTP-round forever (§261 soak).
    tx_count: u64,
    rx_buf: Vec<u8>,
    irq_num: i32,
    /// CTS input level from the harness (true = asserted, peer ready).
    /// Default asserted: with hardware flow control off it is never
    /// sampled, and `uart_cts` starts asserted so enabling CTSE never
    /// spuriously blocks TX.
    cts_asserted: bool,
    /// Framing/parity fault injection for the next received byte
    /// (harness = the noisy wire; see `uart_fault_rx`). Bit 0 = FE,
    /// bit 1 = PE. Consumed by the next rx_byte().
    rx_fault: u8,
    /// Queued TX break (SBK semantics): set by `sbk_request`, consumed by
    /// the next DR write (silicon transmits the break ahead of the byte).
    break_queued: bool,
    /// Smartcard NACK state: retries used on the current byte + armed flag
    /// (harness = the card rejecting a byte; see `sc_nack_next`).
    sc_retry: u8,
    sc_nack_armed: bool,
    /// WB-style register layout (STM32WB55 USART1, set from SVD content
    /// by `Peripherals::from_svd` — see `set_wb_layout`). Off = the F4
    /// SR/DR map this model always spoke; the F4 path is byte-identical
    /// when off.
    wb_layout: bool,
    /// WB CR1 bits with no canonical F4 home (UESM@1, MME@13, CMIE@14,
    /// FIFOEN/TXFEIE/RXFFIE@29-31, DEAT/DEDT@16-25, EOBIE@27, M1@28,
    /// RTOIE@26), stored verbatim for readback. Canonical CR1 keeps
    /// the shared-position bits + UE translated to bit 13.
    wb_cr1_hi: u32,
    /// WB-only storage (RTOR@0x14, PRESC@0x2C): readback-faithful
    /// registers with no protocol behind them in this model.
    rtor: u32,
    presc: u32,
}

impl Usart {
    pub fn new(name: &str, _ext: &ExtDevices) -> Option<Box<dyn Peripheral>> {
        usart_irq(name).map(|irq| {
            Box::new(Self {
                sr: 0x00C0,
                dr: 0, brr: 0, cr1: 0, cr2: 0, cr3: 0, gtp: 0,
                tx_count: 0,
                rx_buf: Vec::new(),
                irq_num: irq,
                cts_asserted: true,
                rx_fault: 0,
                break_queued: false,
                sc_retry: 0,
                sc_nack_armed: false,
                wb_layout: false,
                wb_cr1_hi: 0,
                rtor: 0,
                presc: 0,
            }) as Box<dyn Peripheral>
        })
    }

    /// LIN mode active (CR2 LINEN bit 14): the model stores the bit but
    /// does not speak LIN — TX/RX run the plain async path (documented
    /// substitute; firmware enabling LINEN observes stored-bit + working
    /// async, never LIN break/sync framing).
    pub fn lin_active(&self) -> bool {
        self.cr2 & (1 << 14) != 0
    }

    /// Smartcard mode active (CR3 SCEN bit 5 + NACK bit 4): stored only —
    /// no T=0/T=1 protocol, no guard-time handling (GTPR stores too).
    pub fn sc_active(&self) -> bool {
        self.cr3 & (1 << 5) != 0
    }

    /// IrDA mode active (CR3 IREN bit 1, IRLP bit 2 = low-power): stored
    /// only — no 3/16-pulse modulation (the TX byte still sinks to the
    /// UART console unmodulated; documented substitute).
    pub fn irda_active(&self) -> bool {
        self.cr3 & (1 << 1) != 0
    }

    // ── LIN master/slave break handling (CR2 LINEN) ─────────────────────
    // Silicon LIN: a 13-bit dominant break + 0x55 sync + ID. The model
    // tracks the observable register contract:
    // - TX break: SBK (CR1 bit 0) queues one break ahead of the next byte
    //   (silicon sends 10/11 zeros + stop). The break "transmits" on the
    //   next DR write (or SBK-clear) — TXE/TC follow the DR write as usual.
    // - RX break: the harness delivers a break via `lin_break()` (the LIN
    //   master on the wire). It latches LBD (SR bit 8) + RXNE with a 0x00
    //   data byte, and fires the IRQ when LBDIE (CR2 bit 6) is set.
    // No baud re-measurement (LBDL/LBCL) — length detection needs edge
    // timing the instruction clock cannot provide honestly.
    /// Harness = the LIN master: deliver a break frame (latches LBD +
    /// RXNE with 0x00 data; IRQ when LBDIE). Only when LINEN is set —
    /// a break on a non-LIN port is line noise (dropped, like silicon
    /// ignoring sub-break glitches outside LIN mode).
    pub fn lin_break(&mut self, sys: &System) {
        if self.cr2 & (1 << 14) == 0 {
            return;
        }
        if self.muted() {
            return; // muted receiver drops the break silently
        }
        if self.rx_buf.len() < 64 {
            self.rx_buf.push(0x00);
            self.sr |= (1 << 5) | (1 << 8); // RXNE + LBD
        } else {
            self.sr |= 1 << 3; // ORE
        }
        self.sr |= 0x00C0;
        if self.cr2 & (1 << 6) != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(self.irq_num);
        }
    }

    // ── Smartcard T=0 handling (CR3 SCEN) ───────────────────────────────
    // Silicon T=0: the card pulls I/O low during the guard time to signal
    // a bad parity byte (NACK); the F4 transmitter retries until ACK
    // (no SCARCNT field on F4 — the model caps at 8 so a dead card
    // terminates, documented substitute), then flags
    // retry-exhausted. The model implements the retry loop against the
    // harness NACK injector (`sc_nack_next`):
    // - NACK set (CR3 bit 4) + a NACK armed: the just-written byte is NOT
    //   sunk (card rejected it), TC stays clear, retry counter advances.
    // - After N+1 failed tries: byte dropped, NE latched (SR bit 2 — F4
    //   has no TEACK/FEACK bits; NE is the retry-exhausted observable).
    // - Without NACK armed: byte sinks normally, TC sets (card ACKed).
    // GTPR guard time (GT[15:8]) + prescaler (PSC[7:0]) are stored; the
    // guard delay itself is not timed (instruction clock has no baud
    // domain) — firmware polls GTPR readback, never the delay.
    /// Harness = the smartcard: NACK the next transmitted byte (parity
    /// error from the card's view). One-shot per call.
    pub fn sc_nack_next(&mut self) {
        self.sc_nack_armed = true;
    }

    /// Smartcard retry counter (scope probe: retries used on the current
    /// byte — lets a test assert the NACK loop retried, then exhausted).
    pub fn sc_retries(&self) -> u8 {
        self.sc_retry
    }

    /// Harness = the IR transmitter: inject a byte with a pulse-width class
    /// (0 = normal 3/16 pulse, 1 = low-power 1.6µs pulse). A class mismatch
    /// against the receiver's IRLP (CR3 bit 2) latches NE (noise error, SR
    /// bit 2) alongside RXNE — the honest observable of a pulse mismatch.
    /// Matching pulses land cleanly with no flags.
    pub fn irda_rx(&mut self, sys: &System, byte: u8, low_power: bool) {
        if self.muted() {
            return; // muted receiver drops the byte silently
        }
        let rx_low = low_power;
        let want_low = self.cr3 & (1 << 2) != 0;
        if self.rx_buf.len() < 64 {
            self.rx_buf.push(byte);
            self.sr |= 1 << 5; // RXNE
            if rx_low != want_low {
                self.sr |= 1 << 2; // NE: pulse-class mismatch
            }
        } else {
            self.sr |= 1 << 3; // ORE
        }
        self.sr |= 0x00C0;
        self.update_interrupt(sys);
    }

    // ── IrDA pulse envelope (CR3 IREN) ──────────────────────────────────
    // Silicon IrDA: TX bits are 3/16-bit-time pulses (normal) or 1.6µs
    // pulses (low-power, IRLP=1); RX expects the same. The model has no
    // baud-rate time base, so it implements the observable envelope:
    // - TX: each byte sinks to the console prefixed with its pulse-width
    //   class in the tx trace (normal vs low-power) — `irda_tx_class()`
    //   reports it; the byte itself sinks unchanged (the console is not
    //   an IR demodulator).
    // - RX: `irda_rx` injects a byte with a pulse-width class; out-of-
    //   class pulses (normal byte into a low-power receiver and vice
    //   versa) latch NE (noise error, SR bit 2) alongside RXNE — the
    //   honest observable of a pulse mismatch.
    /// Pulse class of the last TX byte under IREN (0 = normal 3/16 pulse,
    /// 1 = low-power 1.6µs pulse from IRLP). Meaningful only when the
    /// byte sank with IREN set; stale otherwise (not latched per byte —
    /// the console trace is the record).
    pub fn irda_tx_class(&self) -> u8 {
        if self.cr3 & (1 << 2) != 0 { 1 } else { 0 }
    }

    fn update_interrupt(&mut self, sys: &System) {
        let mut pending = false;
        if self.cr1 & (1 << 6) != 0 && self.sr & (1 << 6) != 0 { pending = true; } // TCIE + TC
        if self.cr1 & (1 << 7) != 0 && self.sr & (1 << 7) != 0 { pending = true; } // TXEIE + TXE
        if self.cr1 & (1 << 5) != 0 && self.sr & (1 << 5) != 0 { pending = true; } // RXNEIE + RXNE
        if self.cr1 & (1 << 4) != 0 && self.sr & (1 << 4) != 0 { pending = true; } // IDLEIE + IDLE
        if self.cr1 & (1 << 8) != 0 && self.sr & (1 << 0) != 0 { pending = true; } // PEIE + PE
        // EIE (CR3 bit 0): framing/overrun/noise faults pend the IRQ.
        if self.cr3 & 1 != 0
            && self.sr & ((1 << 1) | (1 << 2) | (1 << 3)) != 0
        {
            pending = true; // FE/NE/ORE + EIE (PE is on PEIE, not EIE)
        }
        // CTSIE (CR3 bit 10): CTS edge pends the IRQ.
        if self.cr3 & (1 << 10) != 0 && self.sr & (1 << 10) != 0 {
            pending = true; // CTSIF + CTSIE
        }
        // LBDIE (CR2 bit 6): LIN break detect pends the IRQ.
        if self.cr2 & (1 << 6) != 0 && self.sr & (1 << 8) != 0 {
            pending = true; // LBD + LBDIE
        }
        if pending {
            sys.p.nvic.borrow_mut().set_intr_pending(self.irq_num);
        }
    }

    /// CTS input level for hardware flow control (CR3 CTSE bit 9 gates
    /// TX, RTSE bit 8 drives RTS — see write_dr). Harness = the peer.
    pub fn set_cts(&mut self, asserted: bool) {
        self.cts_asserted = asserted;
    }

    // ── Mute mode / receiver wakeup (CR1 RWU bit 1, WAKE bit 11) ───────
    // Silicon mute: with RWU set the receiver ignores incoming bytes
    // (no RXNE, no faults — only the address/mute-exit logic watches).
    // Exit needs a WAKE-selected event: WAKE=0 (idle-line: the harness
    // `idle_event` clears RWU — the line went idle a full frame); WAKE=1
    // (address-mark: a received byte with MSB=1 clears RWU and IS
    // delivered — silicon compares ADD[3:0] when ADDIE... the F4 has no
    // address-compare engine, so any mark byte wakes; the byte itself is
    // the observable). While muted, rx_byte() and lin_break()/irda_rx()
    // deliveries are dropped silently (no flags, no IRQ — the receiver
    // is deaf, not erroring).
    /// Whether the receiver is muted (RWU set — scope probe).
    pub fn muted(&self) -> bool {
        self.cr1 & (1 << 1) != 0
    }

    /// Live CTS flag (SR bit 9, CTSF): the sampled CTS input level.
    /// Set on a CTS edge (cleared by writing it 0 — silicon clears CTSF
    /// by software sequence; here any SR write of the bit clears it and
    /// re-arms the edge detector). Read-only live level otherwise.
    fn cts_flag(&self) -> bool {
        self.sr & (1 << 10) != 0
    }

    /// Arm a framing (FE, SR bit 1) and/or parity (PE, SR bit 0) fault on
    /// the next received byte (harness = the noisy wire). The byte still
    /// lands in DR with RXNE set (silicon delivers data + flags); PE only
    /// latches when PCE (CR1 bit 10) is enabled.
    pub fn fault_rx(&mut self, fe: bool, pe: bool) {
        if fe {
            self.rx_fault |= 1;
        }
        if pe {
            self.rx_fault |= 2;
        }
    }

    fn read_dr(&mut self, sys: &System) -> u32 {
        let dr = if !self.rx_buf.is_empty() {
            self.rx_buf.remove(0) as u32
        } else {
            self.dr
        };
        if self.rx_buf.is_empty() {
            self.sr &= !(1 << 5); // Clear RXNE only when buffer empty
        }
        // A DR read clears latched PE/FE/NE/IDLE (silicon: read SR then DR;
        // the SR read is implied here — single-call model, same contract
        // as the SPI SR→DR sequence but consumed at once).
        self.sr &= !((1 << 0) | (1 << 1) | (1 << 2) | (1 << 4));
        self.sr |= 0x00C0; // TXE, TC
        self.update_interrupt(sys);
        dr
    }

    /// CTS-gated transmit: with CTSE (CR3 bit 9) set and CTS deasserted
    /// the byte is held (not sunk to the console, TXE/TC stay clear) —
    /// silicon blocks the shifter while CTS is high. Returns true when
    /// the byte was accepted. Smartcard NACK (SCEN + NACK armed, see
    /// `sc_nack_next`) rejects the byte first: TC stays clear and the
    /// retry counter advances; after SCARCNT+1 tries the byte drops with
    /// NE latched (retry-exhausted flag — F4 has no TEACK bit).
    fn write_dr(&mut self, value: u32, sys: &System) -> bool {
        if self.cr3 & (1 << 9) != 0 && !self.cts_asserted {
            // Held: TXE/TC clear so firmware polls correctly.
            self.sr &= !0x00C0;
            return false;
        }
        // Smartcard T=0 NACK loop (SCEN bit 5 + NACK bit 4 + armed).
        // NOTE: F4 USART_CR3[7:5] is DMAT/DMAR/SCEN — there is NO SCARCNT
        // field on F4 (it appears on F7/L4). F4 silicon retries a NACKed
        // byte until the card ACKs (firmware aborts by clearing UE); the
        // model caps consecutive retries at 8 so a dead card terminates
        // instead of hanging the harness (documented substitute).
        if self.cr3 & (1 << 5) != 0 && self.cr3 & (1 << 4) != 0 && self.sc_nack_armed {
            self.sc_nack_armed = false; // one NACK per arm
            let max = 8u8; // fixed cap (no SCARCNT on F4)
            self.sc_retry += 1;
            if self.sc_retry > max {
                // Retries exhausted: byte dropped, NE latched (the F4
                // retry-exhausted observable), counter resets.
                self.sc_retry = 0;
                self.sr |= 1 << 2; // NE
                self.sr |= 0x00C0;
                self.update_interrupt(sys);
                return true; // consumed (dropped), shifter free
            }
            // Retry: byte held for retransmission, TC stays clear (the
            // card hasn't ACKed yet), TXE set (DR free for the retry).
            self.sr = (self.sr & !(1 << 6)) | (1 << 7);
            return true;
        }
        self.sc_retry = 0; // clean ACK resets the retry counter
        // SBK break (queued by `sbk_request`): consumed ahead of the byte.
        // The byte sinks normally; the break is the observable (firmware
        // polls `break_pending()` or just relies on the wire order).
        self.break_queued = false;
        let ch = (value & 0xFF) as u8;
        self.tx_count = self.tx_count.saturating_add(1);
        get_uart_output().lock().unwrap().push(ch as char);
        self.sr |= 0x00C0; // TXE=1, TC=1
        self.update_interrupt(sys);
        true
    }

    /// Queued RX byte count (driver DMA-gating probe: a peri->mem DMA
    /// completion must wait until the guest's NDTR bytes actually
    /// arrived — phantom-zero completions desync byte-stream parsers).
    pub fn rx_available(&self) -> u32 {
        self.rx_buf.len() as u32
    }

    /// Cumulative TX bytes emitted by this instance since creation
    /// (harness scope probe: lets a test assert CTSE held bytes back,
    /// then released — held/dropped bytes never count). Monotonic for
    /// the life of the instance; resets only on reinit (new instance),
    /// exactly as the old Vec's length behaved.
    pub fn tx_len(&self) -> usize {
        usize::try_from(self.tx_count).unwrap_or(usize::MAX)
    }

    /// Harness = the idle line: latch IDLE (SR bit 4, line idle one frame).
    /// Fires the IRQ when IDLEIE (CR1 bit 4) is set. Cleared on the next
    /// DR read (same SR→DR contract as PE/FE/NE).
    pub fn idle_event(&mut self, sys: &System) {
        // Idle-line doubles as the WAKE=0 mute exit: the line went idle
        // a full frame, so a muted receiver wakes (RWU clears) — the
        // IDLE flag itself still latches only when the receiver can see
        // the line (unmuted, or the waking edge itself).
        if self.muted() {
            if self.cr1 & (1 << 11) == 0 {
                self.cr1 &= !(1 << 1); // RWU clears: idle-line wakeup
            } else {
                return; // WAKE=1 wants an address mark, not idle
            }
        }
        self.sr |= 1 << 4; // IDLE
        self.update_interrupt(sys);
    }

    /// Harness = queue a TX break: SBK (CR1 bit 0) sends one break ahead of
    /// the next byte. Silicon transmits 10/11 zeros + stop then sets SBK
    /// back; the model latches a `break_queued` flag consumed by the next
    /// DR write (which sinks the byte normally — the break itself is the
    /// observable: `break_pending()` reports it for the mock).
    pub fn sbk_request(&mut self) {
        self.break_queued = true;
    }

    /// Whether a TX break is queued (SBK semantics scope probe).
    pub fn break_pending(&self) -> bool {
        self.break_queued
    }

    // ── WB-style layout (STM32WB55 USART1) ──────────────────────────────
    // Guest map (WB SVD USART1, verified against
    // site/vendor/stm32wb55xx.svd): CR1@0x00 CR2@0x04 CR3@0x08 BRR@0x0C
    // GTPR@0x10 RTOR@0x14 RQR@0x18 ISR@0x1C ICR@0x20 RDR@0x24 TDR@0x28
    // PRESC@0x2C. Storage stays canonical (sr/dr/brr/cr1..gtp); the WB
    // arms below translate at the boundary:
    // - CR1: UE is bit 0 in WB (bit 13 canonical); bits 2..12 + OVER8@15
    //   share positions; WB-only bits (UESM/MME/CMIE/DEAT/FIFO…) live
    //   in wb_cr1_hi. Canonical RWU(bit 1) has no WB CR1 bit — mute is
    //   entered via RQR.MMRQ and preserved across CR1 writes.
    // - CR2/CR3: every modeled bit (LINEN, LBDIE, CTSE, SCEN, NACK,
    //   IREN, IRLP…) sits at the same position as F4, so the full WB
    //   word is stored (no 0xFFFF mask — bits above 15 read back).
    // - ISR: low bits 0..9 coincide with canonical SR (PE/FE/NF/ORE/
    //   IDLE/RXNE/TC/TXE/CTSIF); WB CTS (live level) is bit 10 and RWU
    //   (mute state) is bit 19. TXE/TC read set in idle, like F4.
    // - ICR: write-1-to-clear at the ISR positions (PECF0 FECF1 NCF2
    //   ORECF3 IDLECF4 TCCF6 LBDCF8 CTSCF9). Bit 7 is TCBGTCF in WB —
    //   NOT a TXE clear — and is ignored. TC re-sets on the next ISR
    //   read (the model's idle TXE/TC behavior, same as F4).
    // - RDR: pops like the F4 DR read, but WB clears PE/FE/NE/IDLE via
    //   ICR only — an RDR read here clears RXNE alone (WB-correct;
    //   the F4 combined SR→DR sequence clearing does not apply).
    // - RQR: RXFRQ flushes RX, MMRQ mutes (canonical RWU), SBKRQ queues
    //   the break. TXFRQ/ABRRQ are no-ops (bytes sink instantly in
    //   this model; no autobaud timing exists to request).
    /// Enable the WB-style register layout (called by
    /// `Peripherals::from_svd` when this slot's SVD block is WB-style:
    /// ISR+TDR+PRESC registers — see mod.rs).
    pub fn set_wb_layout(&mut self, v: bool) {
        self.wb_layout = v;
    }

    /// IRQ line override (SVD-content based, LPTIM pattern): the map's
    /// own interrupt value wins over the name default — LPUART1 is 37
    /// on WB55 but 91 on STM32G474.
    pub(crate) fn set_irq(&mut self, irq: i32) {
        self.irq_num = irq;
    }

    /// Current pend line (scope probe for the SVD IRQ-override pin).
    pub(crate) fn irq(&self) -> i32 { self.irq_num }

    /// Current IRQ line (scope probe for the from_svd override pin).
    pub(crate) fn irq_num(&self) -> i32 {
        self.irq_num
    }

    /// Whether this instance speaks the WB-style layout (scope probe +
    /// detection pin).
    pub fn wb_layout(&self) -> bool {
        self.wb_layout
    }

    /// RDR read: pop one byte, clear RXNE when drained (fault flags
    /// stay latched for ICR — see the WB section note above).
    fn read_rdr_wb(&mut self, sys: &System) -> u32 {
        let dr = if !self.rx_buf.is_empty() {
            self.rx_buf.remove(0) as u32
        } else {
            self.dr
        };
        if self.rx_buf.is_empty() {
            self.sr &= !(1 << 5); // RXNE
        }
        self.sr |= 0x00C0; // TXE, TC
        self.update_interrupt(sys);
        dr
    }

    fn read_wb(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            // CR1: shared bits (2..12, 15) at canonical positions,
            // UE bit13 -> bit0, WB-only bits from wb_cr1_hi.
            0x00 => {
                (self.cr1 & 0x9FFC)
                    | ((self.cr1 >> 13) & 1)
                    | self.wb_cr1_hi
            }
            0x04 => self.cr2,
            0x08 => self.cr3,
            0x0C => self.brr,
            0x10 => self.gtp,
            0x14 => self.rtor,
            0x18 => 0, // RQR is write-only
            0x1C => {
                // ISR: CTS live level at bit 10 (CTSIF bit 9 stays the
                // latched flag), RWU bit 19 mirrors the mute state.
                let mut isr = self.sr;
                if self.cts_asserted {
                    isr |= 1 << 10;
                } else {
                    isr &= !(1 << 10);
                }
                if self.muted() {
                    isr |= 1 << 19;
                } else {
                    isr &= !(1 << 19);
                }
                // TEACK (bit21) / REACK (bit22) mirror CR1 TE/RE:
                // HAL_UART_Init polls TEACK after setting UE|TE|RE —
                // never composed here, F7DISC MicroPython spun in that
                // wait forever (0x01FFFFFF-tick timeout).
                if self.cr1 & (1 << 3) != 0 { isr |= 1 << 21; } else { isr &= !(1 << 21); }
                if self.cr1 & (1 << 2) != 0 { isr |= 1 << 22; } else { isr &= !(1 << 22); }
                self.sr |= 0x00C0; // TXE and TC stay set after reading ISR
                isr
            }
            0x20 => 0, // ICR is write-only
            0x24 => self.read_rdr_wb(sys),
            0x28 => 0, // TDR is write-only
            0x2C => self.presc,
            _ => 0,
        }
    }

    fn write_wb(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                // CR1: UE bit0 -> canonical bit13; shared bits verbatim;
                // canonical RWU (bit 1) preserved (no WB CR1 RWU bit);
                // WB-only bits parked in wb_cr1_hi.
                self.wb_cr1_hi = value & 0xFFFF_6002;
                self.cr1 = (value & 0x9FFC) | ((value & 1) << 13) | (self.cr1 & (1 << 1));
                self.update_interrupt(sys);
            }
            0x04 => self.cr2 = value,
            0x08 => {
                // CR3: full word (modeled bits share F4 positions);
                // CTSE-release re-arms TXE/TC like the F4 arm.
                let old = self.cr3;
                self.cr3 = value;
                if old & (1 << 9) != 0 && value & (1 << 9) == 0 {
                    self.sr |= 0x00C0;
                }
                self.update_interrupt(sys);
            }
            0x0C => self.brr = value,
            0x10 => self.gtp = value,
            0x14 => self.rtor = value,
            0x18 => {
                // RQR request register (write-1 actions, self-clearing).
                if value & (1 << 3) != 0 {
                    self.rx_buf.clear(); // RXFRQ
                    self.sr &= !(1 << 5); // RXNE
                }
                if value & (1 << 2) != 0 {
                    self.cr1 |= 1 << 1; // MMRQ -> canonical RWU mute
                }
                if value & (1 << 1) != 0 {
                    self.break_queued = true; // SBKRQ (same sink as SBK)
                }
                // TXFRQ (bit 4) / ABRRQ (bit 0): no-ops, see section note.
                self.update_interrupt(sys);
            }
            0x1C => {} // ISR is read-only status
            0x20 => {
                // ICR clear flags at the shared SR positions. Bit 7
                // (TCBGTCF) and bit 5 (TXFECF) are NOT TXE/RXNE clears
                // in WB and are ignored here.
                self.sr &= !(value
                    & ((1 << 0)
                        | (1 << 1)
                        | (1 << 2)
                        | (1 << 3)
                        | (1 << 4)
                        | (1 << 6)
                        | (1 << 8)
                        | (1 << 9)));
                self.update_interrupt(sys);
            }
            0x24 => {} // RDR is read-only
            0x28 => {
                self.write_dr(value, sys);
            }
            0x2C => self.presc = value & 0xF,
            _ => {}
        }
    }
}

impl Peripheral for Usart {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        if self.wb_layout {
            return self.read_wb(sys, offset);
        }
        match offset {
            // SR: live CTS flag (bit 9) reflects the harness CTS level;
            // PE/FE/NE/ORE are latched fault bits (cleared on DR read).
            0x00 => {
                let mut sr = self.sr;
                if self.cts_asserted {
                    sr |= 1 << 9; // CTSF: CTS asserted
                } else {
                    sr &= !(1 << 9);
                }
                self.sr |= 0x00C0; // TXE and TC stay set after reading SR
                sr
            }
            0x04 => self.read_dr(sys),
            0x08 => self.brr,
            0x0C => self.cr1,
            0x10 => self.cr2,
            0x14 => self.cr3,
            0x18 => self.gtp,
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if self.wb_layout {
            self.write_wb(sys, offset, value);
            return;
        }
        match offset {
            0x00 => {
                // SR is w1c for CTSF (bit 9): writing the bit clears the
                // latched edge flag. Other bits ignore writes.
                if value & (1 << 9) != 0 {
                    self.sr &= !(1 << 9);
                }
            }
            0x04 => {
                self.write_dr(value, sys);
            }
            0x08 => self.brr = value,
            0x0C => {
                // SBK (bit 0) set queues a TX break ahead of the next byte
                // (silicon transmits zeros + stop, then self-clears SBK).
                // The model latches `break_queued` (consumed by the next DR
                // write) and clears the CR1 bit at once (write-then-clear
                // like the silicon self-clear — firmware polls the queued
                // flag via `break_pending`, never a stuck SBK).
                if value & 1 != 0 {
                    self.break_queued = true;
                }
                self.cr1 = (value & 0xFFFF) & !1;
                self.update_interrupt(sys);
            }
            // CR2: LINEN (bit 14), STOP (13:12), CLKEN/CPOL/CPHA/LBCL,
            // LBDIE/LBDL/ADD — stored verbatim (LIN mode itself is a
            // protocol the model does not speak; see lin_active()).
            0x10 => self.cr2 = value & 0xFFFF,
            // CR3: ONEBIT/CTSIE/CTSE/RTSE/DMAT/DMAR/SCEN/NACK/HDSEL/
            // IRLP/IREN/EIE — stored verbatim (Smartcard/IrDA modes are
            // protocols the model does not speak; see sc_active()).
            // CTSE (bit 9) gates TX on the harness CTS level; RTSE
            // (bit 8) is accepted (RTS output has no pin to drive —
            // firmware observes the stored bit).
            0x14 => {
                let old = self.cr3;
                self.cr3 = value & 0xFFFF;
                // Releasing CTSE (or CTS asserting) re-arms TXE/TC so a
                // subsequently unblocked write completes promptly.
                if old & (1 << 9) != 0 && value & (1 << 9) == 0 {
                    self.sr |= 0x00C0;
                }
                self.update_interrupt(sys);
            }
            0x18 => self.gtp = value,
            _ => {}
        }
    }

    fn rx_byte(&mut self, sys: &System, byte: u8) {
        // Mute mode (CR1 RWU): the receiver is deaf — bytes drop with no
        // flags and no IRQ. WAKE=1 (address-mark) exits on a mark byte
        // (MSB set): the byte IS delivered and RWU clears. WAKE=0
        // (idle-line) only exits via idle_event, so bytes keep dropping.
        if self.muted() {
            if self.cr1 & (1 << 11) != 0 && byte & 0x80 != 0 {
                self.cr1 &= !(1 << 1); // RWU clears: mark-byte wakeup
                // fall through: the waking byte is delivered normally
            } else {
                self.rx_fault = 0; // faults drop with the byte
                return;
            }
        }
        if self.rx_buf.len() < 64 {
            self.rx_buf.push(byte);
            self.sr |= 1 << 5; // RXNE
            // Injected wire faults land with the byte (silicon latches
            // FE/PE alongside RXNE; PE needs PCE enabled).
            if self.rx_fault & 1 != 0 {
                self.sr |= 1 << 1; // FE
            }
            if self.rx_fault & 2 != 0 && self.cr1 & (1 << 10) != 0 {
                self.sr |= 1 << 0; // PE (PCE-gated)
            }
            self.rx_fault = 0;
        } else {
            self.sr |= 1 << 3; // ORE
        }
        self.sr |= 0x00C0; // TXE, TC
        self.update_interrupt(sys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usart() -> (std::rc::Rc<System>, Box<dyn Peripheral>) {
        let sys = crate::system::test_dummy_system();
        let u = Usart::new("USART1", &crate::ext_devices::ExtDevices::default()).unwrap();
        (sys, u)
    }

    // §261 retention fix: TX emission is a COUNTER, never retained bytes.
    // Census: the only tx_data byte-content readers were the two test
    // asserts above; every external consumer reads length only
    // (uart_tx_len wasm export → facade uartTxLen → Serial txLen display
    // + mock CTSE delta checks). Real bytes sink to the global
    // UART_OUTPUT (take()-drained by the JS driver) — silicon's shifter
    // likewise retains nothing. Pin: counter exact over bulk writes;
    // CTS-held and smartcard-dropped bytes never count (parity with the
    // old push placement after both gates); UART_OUTPUT gets exactly the
    // counted bytes, byte-identical.
    #[test]
    fn tx_count_exact_cts_hold_and_sc_drop_do_not_count() {
        let (sys, mut boxed) = usart();
        let u = boxed.as_any_mut().downcast_mut::<Usart>().unwrap();
        let out0 = crate::system::get_uart_output().lock().unwrap().len();
        // Smartcard NACK loop: 8 retries then drop — none counted.
        u.write(&sys, 0x14, (1 << 5) | (1 << 4)); // CR3 SCEN+NACK
        for _ in 0..9 {
            u.sc_nack_next();
            u.write(&sys, 0x04, b'z' as u32);
        }
        assert_eq!(u.tx_len(), 0, "NACKed/dropped SC bytes must not count");
        u.write(&sys, 0x14, 0);
        // Bulk: counter exact, no per-byte storage to grow.
        for _ in 0..1000 {
            u.write(&sys, 0x04, b'x' as u32);
        }
        assert_eq!(u.tx_count, 1000);
        assert_eq!(u.tx_len(), 1000);
        // CTS hold: held byte uncounted; release + rewrite counts once.
        u.write(&sys, 0x14, 1 << 9); // CR3 CTSE
        u.set_cts(false);
        u.write(&sys, 0x04, b'y' as u32);
        assert_eq!(u.tx_len(), 1000, "CTS-held byte must not count");
        u.set_cts(true);
        u.write(&sys, 0x04, b'y' as u32);
        assert_eq!(u.tx_len(), 1001);
        // Sink parity: exactly the counted bytes, last byte 'y'.
        let out = crate::system::get_uart_output().lock().unwrap().clone();
        assert_eq!(out.len() - out0, 1001, "UART_OUTPUT grew by the counted bytes only");
        assert!(out.ends_with('y'));
    }

    // RX queue depth probe (driver DMA gate): counts queued bytes,
    // decrements on DR read — the JS driver holds UART RX DMA
    // completions until NDTR bytes are actually queued (Pybricks
    // prime BT HCI desync'd on phantom-zero completions).
    #[test]
    fn rx_available_counts_queue() {
        let (sys, mut boxed) = usart();
        let u = boxed.as_any_mut().downcast_mut::<Usart>().unwrap();
        assert_eq!(u.rx_available(), 0);
        u.rx_byte(&sys, 0x41);
        u.rx_byte(&sys, 0x42);
        u.rx_byte(&sys, 0x43);
        assert_eq!(u.rx_available(), 3);
        // Direct field pop mirrors read_dr's queue consumption.
        assert_eq!(u.rx_buf.remove(0), 0x41);
        assert_eq!(u.rx_available(), 2);
    }

    // G474 USART IRQ override (mod.rs from_svd, LPTIM pattern): the
    // SVD's interrupt values win over the name defaults — LPUART1
    // pends 91 on G474 (WB seat is 37); USART2 keeps 38 (the G474
    // SVD value matches the default). Also pins base-claimed slots.
    #[test]
    fn g474_usart_irq_override() {
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32g474.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        for (base, want) in [(0x4000_4400u32, 38), (0x4000_8000u32, 91)] {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no USART slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let u = b.as_any_mut().downcast_mut::<Usart>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a Usart"));
            assert_eq!(u.irq_num(), want, "slot {base:#x} IRQ");
        }
    }

    // Keil F407 SVD derived-block trap: UART7 (derivedFrom UART4) and
    // UART8 (derivedFrom UART5) carry interrupt blocks naming the
    // SOURCE peripheral (52/53). The from_svd override must reject
    // the inherited values (name mismatch) and keep the silicon
    // seats 82/83 — applying 52 pends UART7 TX on a vector nobody
    // enables (PX4 enables IRQ82), wedging console TX forever.
    #[test]
    fn f407_uart7_8_irq_not_inherited_from_derived_svd() {
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f407.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        for (base, want) in [
            (0x4001_1000u32, 37), // USART1
            (0x4000_4C00u32, 52), // UART4
            (0x4000_5000u32, 53), // UART5
            (0x4000_7800u32, 82), // UART7 (SVD says UART4/52 — rejected)
            (0x4000_7C00u32, 83), // UART8 (SVD says UART5/53 — rejected)
        ] {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no USART slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let u = b.as_any_mut().downcast_mut::<Usart>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a Usart"));
            assert_eq!(u.irq_num(), want, "slot {base:#x} IRQ");
        }
    }

    // Mute mode: RWU drops bytes silently (no RXNE, no faults); WAKE=0
    // exits on idle_event (RWU clears, IDLE latches); WAKE=1 ignores idle
    // and exits on a mark byte (MSB set), which IS delivered.
    #[test]
    fn mute_drops_until_wakeup() {
        let (sys, mut boxed) = usart();
        let u = boxed.as_any_mut().downcast_mut::<Usart>().unwrap();
        u.write(&sys, 0x0C, (1 << 13) | (1 << 2) | (1 << 1)); // UE+RE+RWU (WAKE=0)
        assert!(u.muted());
        u.rx_byte(&sys, 0x41);
        assert_eq!(u.sr & (1 << 5), 0, "muted: no RXNE");
        assert!(u.rx_buf.is_empty(), "muted: byte dropped");
        u.idle_event(&sys); // idle-line wakeup (WAKE=0)
        assert!(!u.muted(), "idle clears RWU when WAKE=0");
        assert_ne!(u.sr & (1 << 4), 0, "IDLE latches on the waking edge");
        u.rx_byte(&sys, 0x42);
        assert_ne!(u.sr & (1 << 5), 0, "unmuted: RXNE sets");
    }

    // WAKE=1: idle does NOT wake; a mark byte wakes AND delivers.
    #[test]
    fn mute_mark_wakeup_needs_msb() {
        let (sys, mut boxed) = usart();
        let u = boxed.as_any_mut().downcast_mut::<Usart>().unwrap();
        u.write(&sys, 0x0C, (1 << 13) | (1 << 2) | (1 << 1) | (1 << 11)); // UE+RE+RWU+WAKE
        u.idle_event(&sys);
        assert!(u.muted(), "WAKE=1: idle does not wake");
        assert_eq!(u.sr & (1 << 4), 0, "WAKE=1: idle latches no IDLE while muted");
        u.rx_byte(&sys, 0x41); // no MSB: drops, stays muted
        assert!(u.muted(), "non-mark byte keeps mute");
        assert!(u.rx_buf.is_empty());
        u.rx_byte(&sys, 0xC1); // mark byte: wakes + delivers
        assert!(!u.muted(), "mark byte wakes");
        assert_eq!(u.rx_buf, vec![0xC1], "waking byte delivered");
    }

    // ── WB-style layout pins (STM32WB55 USART1 map) ─────────────────────
    fn wb_usart() -> (std::rc::Rc<System>, Box<dyn Peripheral>) {
        let (sys, mut boxed) = usart();
        boxed
            .as_any_mut()
            .downcast_mut::<Usart>()
            .unwrap()
            .set_wb_layout(true);
        (sys, boxed)
    }

    #[test]
    fn wb_isr_shows_txe_tc_idle() {
        let (sys, mut boxed) = wb_usart();
        let u = boxed.as_any_mut().downcast_mut::<Usart>().unwrap();
        let isr = u.read(&sys, 0x1C);
        assert_eq!(isr & 0xC0, 0xC0, "ISR TXE|TC set when idle: {isr:#x}");
    }

    #[test]
    fn wb_isr_teack_reack_mirror_cr1() {
        // HAL_UART_Init polls ISR TEACK (bit21) after UE|TE|RE; never
        // composed, F7DISC MicroPython spun there forever. TEACK/REACK
        // mirror CR1 TE(bit3)/RE(bit2) live (WB CR1 readback layout).
        let (sys, mut boxed) = wb_usart();
        let u = boxed.as_any_mut().downcast_mut::<Usart>().unwrap();
        u.write(&sys, 0x00, 0xD); // WB CR1: UE|RE|TE
        let isr = u.read(&sys, 0x1C);
        assert_ne!(isr & (1 << 21), 0, "TEACK mirrors TE");
        assert_ne!(isr & (1 << 22), 0, "REACK mirrors RE");
        u.write(&sys, 0x00, 0x1); // UE only
        let isr = u.read(&sys, 0x1C);
        assert_eq!(isr & (1 << 21), 0, "TEACK drops with TE");
        assert_eq!(isr & (1 << 22), 0, "REACK drops with RE");
    }

    #[test]
    fn wb_tdr_write_sinks_byte() {
        let (sys, mut boxed) = wb_usart();
        let u = boxed.as_any_mut().downcast_mut::<Usart>().unwrap();
        u.write(&sys, 0x28, b'A' as u32); // TDR
        assert_eq!(u.tx_len(), 1, "TDR byte counted");
        assert!(crate::system::get_uart_output().lock().unwrap().ends_with('A'),
            "TDR byte reaches the UART_OUTPUT sink byte-identical");
    }

    #[test]
    fn wb_brr_and_cr1_ue_store() {
        let (sys, mut boxed) = wb_usart();
        let u = boxed.as_any_mut().downcast_mut::<Usart>().unwrap();
        u.write(&sys, 0x0C, 0x1234); // BRR
        assert_eq!(u.read(&sys, 0x0C), 0x1234, "BRR stored at +0x0C");
        u.write(&sys, 0x00, (1 << 0) | (1 << 2) | (1 << 3)); // CR1 UE|RE|TE
        let cr1 = u.read(&sys, 0x00);
        assert_eq!(cr1 & 0b1101, 0b1101, "CR1 UE|RE|TE read back: {cr1:#x}");
        assert_eq!((u.cr1 >> 13) & 1, 1, "canonical UE (bit13) set internally");
        // WB-only CR1 bits round-trip through wb_cr1_hi (FIFOEN@29).
        u.write(&sys, 0x00, (1 << 29) | (1 << 0));
        assert_ne!(u.read(&sys, 0x00) & (1 << 29), 0, "FIFOEN stored");
        assert_eq!(u.read(&sys, 0x00) & 1, 1, "UE survives alongside FIFOEN");
    }

    #[test]
    fn wb_icr_clears_tc_and_fe() {
        let (sys, mut boxed) = wb_usart();
        let u = boxed.as_any_mut().downcast_mut::<Usart>().unwrap();
        assert_ne!(u.read(&sys, 0x1C) & (1 << 6), 0, "TC set before clear");
        u.write(&sys, 0x20, 1 << 6); // ICR TCCF
        assert_eq!(
            u.read(&sys, 0x1C) & (1 << 6),
            0,
            "ICR TCCF clears TC on the next ISR read"
        );
        // FE latches with an injected framing fault; FECF clears it.
        u.fault_rx(true, false);
        u.rx_byte(&sys, b'x');
        assert_ne!(u.read(&sys, 0x1C) & (1 << 1), 0, "FE latched");
        u.write(&sys, 0x20, 1 << 1); // ICR FECF
        assert_eq!(u.read(&sys, 0x1C) & (1 << 1), 0, "ICR FECF clears FE");
    }

    #[test]
    fn wb_rdr_read_pops_and_clears_rxne() {
        let (sys, mut boxed) = wb_usart();
        let u = boxed.as_any_mut().downcast_mut::<Usart>().unwrap();
        u.rx_byte(&sys, b'Z');
        assert_ne!(u.read(&sys, 0x1C) & (1 << 5), 0, "RXNE set");
        assert_eq!(u.read(&sys, 0x24), b'Z' as u32, "RDR returns the byte");
        assert_eq!(u.read(&sys, 0x1C) & (1 << 5), 0, "RXNE cleared by RDR read");
        // RQR RXFRQ flushes a queued byte without delivering it.
        u.rx_byte(&sys, b'Q');
        u.write(&sys, 0x18, 1 << 3);
        assert!(u.rx_buf.is_empty(), "RXFRQ flushes the RX queue");
        assert_eq!(u.read(&sys, 0x1C) & (1 << 5), 0, "RXFRQ clears RXNE");
    }

    #[test]
    fn wb_rqr_mmrq_mutes_and_sbkrq_queues_break() {
        let (sys, mut boxed) = wb_usart();
        let u = boxed.as_any_mut().downcast_mut::<Usart>().unwrap();
        u.write(&sys, 0x18, 1 << 2); // RQR MMRQ
        assert!(u.muted(), "MMRQ mutes via canonical RWU");
        assert_ne!(u.read(&sys, 0x1C) & (1 << 19), 0, "ISR RWU mirrors mute");
        u.write(&sys, 0x18, 1 << 1); // RQR SBKRQ
        assert!(u.break_pending(), "SBKRQ queues a TX break");
    }

    // F4 layout unchanged when the flag is off (the default path).
    #[test]
    fn f4_layout_unchanged_when_flag_off() {
        let (sys, mut boxed) = usart();
        let u = boxed.as_any_mut().downcast_mut::<Usart>().unwrap();
        assert!(!u.wb_layout(), "flag defaults off");
        assert_eq!(u.read(&sys, 0x00) & 0xC0, 0xC0, "SR TXE|TC defaults");
        u.write(&sys, 0x04, b'B' as u32); // DR
        assert_eq!(u.tx_len(), 1, "DR write counted on the F4 map");
        assert!(crate::system::get_uart_output().lock().unwrap().ends_with('B'),
            "DR byte sinks to UART_OUTPUT byte-identical");
        u.write(&sys, 0x0C, 1 << 13); // CR1 UE at F4 position
        assert_eq!(u.read(&sys, 0x0C) & (1 << 13), 1 << 13, "CR1 UE stored");
        u.write(&sys, 0x08, 0x2345); // BRR
        assert_eq!(u.read(&sys, 0x08), 0x2345, "BRR stored at +0x08");
    }

    // SVD-content detection (mod.rs from_svd): WB55 USART1 flips,
    // F407 and F746 USART1 do not. Deviation pinned: the F746 SVD
    // block is ISR/TDR-shaped (F7-style) but carries no PRESC
    // register, and the shipped F746 firmware uses F4 offsets.
    #[test]
    fn wb_layout_detection_from_svd() {
        fn flag_at(svd: &str, base: u32) -> bool {
            let p = crate::peripherals::Peripherals::from_svd(
                svd,
                crate::system::dummy_gpio(),
                &crate::ext_devices::ExtDevices::default(),
            );
            let slot = p
                .peripherals
                .iter()
                .find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let u = b
                .as_any_mut()
                .downcast_mut::<Usart>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a Usart"));
            let v = u.wb_layout();
            drop(b);
            drop(p);
            v
        }
        assert!(
            flag_at(include_str!("../../../site/vendor/stm32wb55xx.svd"), 0x4001_3800),
            "WB55 USART1 (ISR+TDR+PRESC) flips to WB layout"
        );
        assert!(
            !flag_at(include_str!("../../../site/vendor/stm32f407.svd"), 0x4001_1000),
            "F407 USART1 (SR+DR) stays F4 layout"
        );
        assert!(
            flag_at(include_str!("../../../site/vendor/stm32f746.svd"), 0x4001_1000),
            "F746 USART1 (ISR+TDR via USART6-derived block) flips to WB layout"
        );
        // U575/U585 spell USART1's ISR as ISR_enabled/ISR_disabled
        // (unprefixed, unlike H5's USART_ISR_*): TF-M's HAL polls
        // ISR@0x1C TXE during UART init and timed out forever
        // (Arm S stall in UART_WaitOnFlagUntilTimeout, TF-M e2e2).
        assert!(
            flag_at(include_str!("../../../site/vendor/stm32u585.svd"), 0x4001_3800),
            "U585 USART1 (ISR_enabled+TDR) flips to WB layout"
        );
        assert!(
            flag_at(include_str!("../../../site/vendor/stm32u575.svd"), 0x4001_3800),
            "U575 USART1 (ISR_enabled+TDR) flips to WB layout"
        );
    }

    // LPUART1 claim (WB55 @0x40008000, derivedFrom USART1): the slot
    // must exist (Usart::new previously returned None for the name)
    // and the same SVD-content detection must flip it to WB layout.
    #[test]
    fn lpuart1_slot_flips_wb_layout() {
        assert!(Usart::new("LPUART1", &crate::ext_devices::ExtDevices::default()).is_some(),
            "LPUART1 name claimed");
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32wb55xx.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let slot = p.peripherals.iter().find(|s| s.start == 0x4000_8000)
            .expect("WB LPUART1 slot at 0x40008000");
        let mut b = slot.peripheral.borrow_mut();
        let u = b.as_any_mut().downcast_mut::<Usart>()
            .expect("LPUART1 slot is a Usart");
        assert!(u.wb_layout(), "LPUART1 (derivedFrom USART1) flips to WB layout");
    }
}
