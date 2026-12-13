use crate::system::{System, DmaTransfer, DmaDir, set_dma_intr_info};
use super::Peripheral;

/// Global completion slot for a per-controller stream index: DMA1
/// streams occupy slots 0..8, DMA2 streams 8..16 (MDMA/BDMA own
/// 16..40 in system.rs). The slot is the ONLY index the completion
/// contract (DMA_COMPLETED / DMA_STREAM_IRQ / dma_set_completed)
/// sees, so DMA1 and DMA2 transfers on the same stream number can
/// never alias each other's completion latch, IRQ info, or TC
/// fan-out. `DmaTransfer.stream_idx` carries this global slot.
pub(crate) fn dma_global_slot(name: &str, stream: usize) -> usize {
    if name == "DMA2" { stream + 8 } else { stream }
}

#[derive(Default)]

pub struct Dma {
    name: String,
    streams: [Stream; 8],
    /// F1 channel layout (SVD-content detected in mod.rs: DMA1
    /// defining CCR1/CNDTR1, or DMA2 on an f1_family map): ISR/IFCR
    /// at 0x00/0x04 with 4-bit per-channel flag groups, channels at
    /// a 0x14 stride (CCR/CNDTR/CPAR/CMAR), F1 CCR bit positions.
    /// DMA1 channels 1..7 map to stream indices 0..6 (IRQs 11..17
    /// coincide with the F4 DMA1 seats); DMA2 (F1 high-density
    /// silicon, 5 channels per the F1 repo model) maps to 0..4
    /// (IRQs 56..60 coincide with the F4 DMA2 seats) — see
    /// `f1_channels`.
    f1_layout: bool,
    /// CSELR @0xA8 (L476 SVD: C1S..C7S nibbles, bits 3:0..27:24,
    /// reset 0x0000_0000) — the channel request-select register on
    /// F1-layout maps whose SVD defines it (L476 DMA1 + its derived
    /// DMA2; WB55 DMA2). HONEST SCOPE (same contract as the DMAMUX
    /// routing note in dmamux.rs): `do_xfer` stages at EN from
    /// CCR/CPAR/CMAR/CNDTR only — this model has no per-peripheral
    /// DMA request lines to gate on, and CPAR already names the
    /// source the guest programmed. CSELR is therefore exact
    /// reset/store/readback state (masked to the SVD fields) and
    /// deliberately does NOT gate, retarget, or block staging.
    /// Maps whose in-tree SVD defines no CSELR (F103/F303/G474
    /// DMA) share this branch; 0xA8 held no modeled register there
    /// before (read-0/write-drop) and holds only this store now.
    cselr: u32,
}

const CSELR_MASK: u32 = 0x0FFF_FFFF;

impl Dma {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // NOTE: prefix match would also swallow "DMA2D" (the Chrom-ART
        // engine, a separate model) and panic below in stream_irq — match
        // the two real controllers exactly.
        if name == "DMA1" || name == "DMA2" {
            Some(Box::new(Self { name: name.to_string(), ..Self::default() }))
        } else {
            None
        }
    }

    fn stream_irq(&self, stream: usize) -> i32 {
        match self.name.as_str() {
            "DMA1" => 11 + stream as i32,
            "DMA2" => 56 + stream as i32,
            _ => panic!("Unknown DMA controller: {}", self.name),
        }
    }

    /// Controller name ("DMA1"/"DMA2", for the with_dma driver lookup).
    pub fn controller_name(&self) -> &str {
        &self.name
    }

    /// SVD-content layout flip (mod.rs from_svd): the map's DMA1
    /// defines CCR1/CNDTR1, so this controller speaks the F1
    /// channel map instead of the F4 stream map.
    pub fn set_f1_layout(&mut self, f1: bool) {
        self.f1_layout = f1;
    }

    /// Current layout flag (scope probe for the detection pin).
    pub fn f1_layout(&self) -> bool {
        self.f1_layout
    }

    /// F1 channel count: DMA1 = 7 channels, DMA2 = 5 (F1 repo
    /// dma.rs: DMA2 carries channels 1..5, IRQs 56..60).
    fn f1_channels(&self) -> usize {
        if self.name == "DMA2" { 5 } else { 7 }
    }

    /// Base global slot of this controller (DMA1 = 0, DMA2 = 8).
    fn slot_base(&self) -> usize {
        dma_global_slot(&self.name, 0)
    }

    /// TC-moment settle for one GLOBAL completion slot (called from
    /// mark_dma_completed's fan-out over every peripheral slot).
    ///
    /// Ownership: the slot decodes to (controller, per-controller
    /// stream) — 0..8 DMA1, 8..16 DMA2, >=16 MDMA/BDMA (their own
    /// ISR-read latch owns them, never this fan-out). A `Dma` whose
    /// name does not own the slot returns untouched, so one
    /// controller's TC can never reload/zero the other's same-numbered
    /// stream (the pre-global-slot both-controllers fan-out defect).
    ///
    /// CIRC auto-requeue: with CIRC set and EN still live, CNDTR
    /// reloads from the EN-time value AND the transfer re-stages with
    /// the same parameters (subject to EN), so the next completion
    /// follows with no guest CCR/CR rewrite; the intr-info re-arm
    /// here lands AFTER mark_dma_completed consumed the finished
    /// transfer's info (it pends first), ready for the next TC.
    /// Non-CIRC settle is unchanged (F1: CNDTR=0 + EN clears; F4:
    /// DBM flip only).
    pub fn flip_stream_target(&mut self, sys: &System, slot: usize) {
        let (owner, stream_idx) = if slot < 8 {
            ("DMA1", slot)
        } else if slot < 16 {
            ("DMA2", slot - 8)
        } else {
            return;
        };
        if self.name != owner {
            return;
        }
        if self.f1_layout {
            // F1 terminal-count moment (same mark_dma_completed
            // fan-out the F4 DBM flip rides): CIRC reloads CNDTR
            // from the EN-time value and the channel stays enabled;
            // otherwise CNDTR reads 0 and EN clears, like silicon.
            let requeue = {
                let s = &mut self.streams[stream_idx];
                if s.cr & (1 << 5) != 0 {
                    s.ndtr = s.ndtr_reload;
                    s.cr & 1 != 0 && s.ndtr_reload > 0
                } else {
                    s.ndtr = 0;
                    s.cr &= !1;
                    false
                }
            };
            if requeue {
                self.streams[stream_idx].status &= !((1 << 4) | (1 << 3));
                self.streams[stream_idx].do_xfer(&self.name, sys, stream_idx, true);
                let cr = self.streams[stream_idx].cr;
                let flags = ((cr >> 1) & 1) as u8
                    | (((cr >> 2) & 1) as u8) << 1
                    | (((cr >> 3) & 1) as u8) << 2;
                set_dma_intr_info(slot, self.stream_irq(stream_idx), flags);
            }
            return;
        }
        // F4 streams: DBM target flip (unchanged), plus CIRC
        // (CR bit 8) reload + re-stage when EN is still live.
        self.streams[stream_idx].flip_dbm_target();
        let requeue = {
            let s = &mut self.streams[stream_idx];
            if s.cr & (1 << 8) != 0 && s.cr & 1 != 0 {
                s.ndtr = s.ndtr_reload;
                s.next_cr = None; // cancel any pending EN-clear dance
                s.ndtr_reload > 0
            } else {
                false
            }
        };
        if requeue {
            self.streams[stream_idx].status &= !((1 << 4) | (1 << 3));
            self.streams[stream_idx].do_xfer(&self.name, sys, stream_idx, false);
            let cr = self.streams[stream_idx].cr;
            let flags = ((cr >> 4) & 1) as u8
                | (((cr >> 3) & 1) as u8) << 1
                | (((cr >> 2) & 1) as u8) << 2;
            set_dma_intr_info(slot, self.stream_irq(stream_idx), flags);
        }
    }

    /// FEIF (FIFO error, status bit 0) scope probe for one stream.
    pub fn stream_feif(&self, stream_idx: usize) -> bool {
        stream_idx < 8 && self.streams[stream_idx].status & 1 != 0
    }

    /// CT (current target, CR bit 19 view) scope probe for one stream.
    pub fn stream_ct(&self, stream_idx: usize) -> bool {
        stream_idx < 8 && self.streams[stream_idx].ct()
    }

    /// FCR FIFO threshold in words (scope probe for the FTH contract).
    pub fn stream_fifo_threshold(&self, stream_idx: usize) -> u32 {
        if stream_idx < 8 { self.streams[stream_idx].fifo_threshold_words() } else { 0 }
    }
}

impl Peripheral for Dma {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        if self.f1_layout {
            return self.read_f1(_sys, offset);
        }
        match offset {
            0x00 => {
                let mut v = 0u32;
                let base = self.slot_base();
                for i in 0..=3 {
                    // Completion latches TCIF/HTIF into the stream status
                    // (real IFCR w1c semantics) so repeated reads keep
                    // seeing it until the guest clears it. The check
                    // uses the GLOBAL slot so DMA2's LISR0 can never
                    // consume DMA1 stream 0's completion (or reverse).
                    if _sys.dma_check_completion(base + i) {
                        self.streams[i].status |= (1 << 4) | (1 << 3);
                    }
                    v |= (self.streams[i].status as u32) << (i * 6);
                }
                v
            }
            0x04 => {
                let mut v = 0u32;
                let base = self.slot_base();
                for i in 0..=3 {
                    if _sys.dma_check_completion(base + i + 4) {
                        self.streams[i + 4].status |= (1 << 4) | (1 << 3);
                    }
                    v |= (self.streams[i + 4].status as u32) << (i * 6);
                }
                v
            }
            _ => {
                match Access::from_offset(offset) {
                    Access::StreamReg(i, o) => self.streams[i].read(&self.name, _sys, o, false),
                    _ => 0,
                }
            }
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if self.f1_layout {
            self.write_f1(sys, offset, value);
            return;
        }
        match offset {
            0x08 => {
                for i in 0..=3 {
                    let mask = (value >> (i * 6)) & 0x1F;
                    if mask != 0 { self.streams[i].status &= !(mask as u8); }
                }
            }
            0x0C => {
                for i in 0..=3 {
                    let mask = (value >> (i * 6)) & 0x1F;
                    if mask != 0 { self.streams[i + 4].status &= !(mask as u8); }
                }
            }
            _ => {
                match Access::from_offset(offset) {
                    Access::StreamReg(i, o) => {
                        self.streams[i].write(&self.name, sys, i, o, value, self.stream_irq(i), false);
                    }
                    _ => {}
                }
            }
        }
    }
}

impl Dma {
    /// F1 ISR (0x00): completion latches TCIF/HTIF exactly like the
    /// F4 LISR/HISR path (repeated reads keep seeing them until the
    /// guest clears via IFCR), then composes the 4-bit channel
    /// groups: GIF | TCIF<<1 | HTIF<<2 | TEIF<<3 per channel 1..7.
    /// GIF is the OR of the group's flag bits (silicon global flag).
    fn read_f1(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => {
                let nc = self.f1_channels();
                let base = self.slot_base();
                for ch in 0..nc {
                    if sys.dma_check_completion(base + ch) {
                        self.streams[ch].status |= (1 << 4) | (1 << 3);
                    }
                }
                let mut v = 0u32;
                for ch in 0..nc {
                    let st = self.streams[ch].status;
                    let tcif = (st >> 4) & 1;
                    let htif = (st >> 3) & 1;
                    let teif = (st >> 2) & 1;
                    let gif = if tcif | htif | teif != 0 { 1 } else { 0 };
                    v |= ((gif | (tcif << 1) | (htif << 2) | (teif << 3)) as u32) << (ch * 4);
                }
                v
            }
            0x04 => 0, // IFCR is write-only
            // CSELR (f1_layout only — see the `cselr` field note).
            0xA8 => self.cselr,
            _ => {
                if offset >= 0x08 {
                    let rel = offset - 0x08;
                    let ch = (rel / 0x14) as usize;
                    let o = rel % 0x14;
                    if ch < self.f1_channels() {
                        return self.streams[ch].read(&self.name, sys, o, true);
                    }
                }
                0
            }
        }
    }

    /// F1 IFCR (0x04) write-1-to-clear per 4-bit group (GIF clears
    /// the whole group) + channel writes at the 0x14 stride.
    fn write_f1(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {} // ISR is read-only
            0x04 => {
                for ch in 0..self.f1_channels() {
                    let m = (value >> (ch * 4)) & 0xF;
                    let s = &mut self.streams[ch].status;
                    if m & 1 != 0 { *s &= !((1 << 4) | (1 << 3) | (1 << 2)); }
                    if m & 2 != 0 { *s &= !(1 << 4); }
                    if m & 4 != 0 { *s &= !(1 << 3); }
                    if m & 8 != 0 { *s &= !(1 << 2); }
                }
            }
            // CSELR store (f1_layout only; masked to C1S..C7S). Store-only by design.
            0xA8 => { self.cselr = value & CSELR_MASK; }
            _ => {
                if offset >= 0x08 {
                    let rel = offset - 0x08;
                    let ch = (rel / 0x14) as usize;
                    let o = rel % 0x14;
                    if ch < self.f1_channels() {
                        let irq = self.stream_irq(ch);
                        self.streams[ch].write(&self.name, sys, ch, o, value, irq, true);
                    }
                }
            }
        }
    }
}

#[derive(Default)]
struct Stream {
    cr: u32,
    next_cr: Option<u32>,
    ndtr: u32,
    /// CNDTR value latched at F1 EN (the CIRC reload source).
    ndtr_reload: u32,
    par: u32,
    m0ar: u32,
    m1ar: u32,
    fcr: u32,
    status: u8,
    /// Double-buffer target latch (DBM bit 18): false = M0AR is the
    /// current target, true = M1AR. Flips at each TC (silicon swaps the
    /// memory target every full transfer); CT (CR bit 19) reads it back.
    /// Re-armed to M0AR whenever the stream is (re-)enabled.
    dbm_target_m1: bool,
}

impl Stream {
    fn channel(&self) -> u8 { ((self.cr >> 25) & 0b111) as u8 }
    fn dir(&self) -> Dir {
        match (self.cr >> 6) & 0b11 {
            0b00 => Dir::Read,
            0b01 => Dir::Write,
            0b10 => Dir::MemCopy,
            _ => Dir::Invalid,
        }
    }
    fn dma_size(bits: u32) -> usize {
        match bits { 0b00 => 1, 0b01 => 2, _ => 4 }
    }
    fn data_size(&self) -> usize {
        let msize = Self::dma_size((self.cr >> 13) & 0b11);
        let psize = Self::dma_size((self.cr >> 11) & 0b11);
        std::cmp::max(msize, psize) * self.ndtr as usize
    }
    /// F1 CCR direction: MEM2MEM (bit 14) wins; else DIR (bit 4)
    /// selects peripheral-write (1) vs peripheral-read (0).
    fn f1_dir(&self) -> Dir {
        if self.cr & (1 << 14) != 0 {
            Dir::MemCopy
        } else if self.cr & (1 << 4) != 0 {
            Dir::Write
        } else {
            Dir::Read
        }
    }
    /// F1 transfer size: MSIZE bits 11:10 / PSIZE bits 9:8, same
    /// max-width rule as the F4 data_size.
    fn data_size_f1(&self) -> usize {
        let msize = Self::dma_size((self.cr >> 10) & 0b11);
        let psize = Self::dma_size((self.cr >> 8) & 0b11);
        std::cmp::max(msize, psize) * self.ndtr as usize
    }
    fn data_addr(&self) -> u32 {
        if self.dbm_target_m1 { self.m1ar } else { self.m0ar }
    }

    /// FIFO threshold level in 32-bit words: FCR FTH[1:0] = 1/4-full,
    /// 1/2-full, 3/4-full, full of the 4-word FIFO → 1/2/3/4 words.
    fn fifo_threshold_words(&self) -> u32 {
        match (self.fcr >> 1) & 3 {
            0 => 1,
            1 => 2,
            2 => 3,
            _ => 4,
        }
    }

    /// Whether this stream runs the FIFO (DMDIS bit 2 set) vs direct
    /// mode (reset = direct, threshold ignored).
    fn fifo_mode(&self) -> bool {
        self.fcr & (1 << 2) != 0
    }

    /// FEIF (FIFO error) probe: in FIFO mode a burst wider than the
    /// threshold with an undersized NDTR cannot stage — silicon flags
    /// FEIF (status bit 0) and the stream stalls. Direct mode never
    /// flags (no FIFO to overrun).
    fn fifo_error(&self) -> bool {
        if !self.fifo_mode() {
            return false;
        }
        // Burst widths: MBURST (CR bits 24:23) / PBURST (bits 22:21):
        // 0 = single, 1 = INCR4, 2 = INCR8, 3 = INCR16 (beats per burst).
        let burst = |sel: u32| match sel { 1 => 4, 2 => 8, 3 => 16, _ => 1 };
        let beats = burst((self.cr >> 23) & 3).max(burst((self.cr >> 21) & 3));
        // A burst must fit the FIFO threshold AND the remaining NDTR:
        // fewer items left than one burst = FIFO underrun at commit.
        beats > self.fifo_threshold_words() || (self.ndtr as u32) < beats
    }

    /// Flip the double-buffer target (DBM): called when the JS/driver
    /// side completes a DBM transfer (the TC moment — silicon swaps M0/M1
    /// at terminal count). Outside DBM it is a no-op (CT reads M0).
    /// Returns the NEW target address (the buffer the NEXT transfer will
    /// fill — what firmware reads after seeing CT flip).
    pub fn flip_dbm_target(&mut self) -> u32 {
        if self.cr & (1 << 18) != 0 {
            self.dbm_target_m1 = !self.dbm_target_m1;
        }
        self.data_addr()
    }

    /// Whether this stream runs double-buffer mode (scope probe).
    pub fn dbm(&self) -> bool {
        self.cr & (1 << 18) != 0
    }

    fn do_xfer(&self, name: &str, sys: &System, stream_idx: usize, f1: bool) {
        let dir = if f1 { self.f1_dir() } else { self.dir() };
        let data_addr = self.data_addr();
        let size = if f1 { self.data_size_f1() } else { self.data_size() };
        let peri_addr = self.par;

        let dma_dir = match dir {
            Dir::Read => DmaDir::Read,
            Dir::Write => DmaDir::Write,
            Dir::MemCopy => DmaDir::MemCopy,
            Dir::Invalid => return,
        };

        let (src, dst) = match dir {
            Dir::Read => (peri_addr, self.m0ar),
            Dir::Write => (data_addr, peri_addr),
            Dir::MemCopy => (peri_addr, data_addr),
            Dir::Invalid => (0, 0),
        };

        let peripheral = dir != Dir::MemCopy;
        // PINC: F4 bit 9 (bit 10 is MINC); F1 bit 6 (bit 7 is MINC).
        let pinc = if f1 { self.cr & (1 << 6) != 0 } else { (self.cr >> 9) & 1 != 0 };
        let p_size = Self::dma_size(if f1 { (self.cr >> 8) & 0b11 } else { (self.cr >> 11) & 0b11 });
        sys.queue_dma_transfer(DmaTransfer {
            direction: dma_dir,
            // Global completion slot (DMA2 streams 8..16): the JS/core
            // driver echoes this back into dma_set_completed, and
            // mark_dma_completed decodes the owner from it.
            stream_idx: dma_global_slot(name, stream_idx),
            dma_name: name.to_string(),
            src, dst,
            size,
            peri_addr,
            peripheral,
            pinc,
            p_size,
        });

        log::debug!("{} queued DMA xfer stream={} dir={:?} src=0x{:08x} dst=0x{:08x} size={}",
            name, stream_idx, dir, src, dst, size);
    }

    /// Current-target probe for double-buffer mode (CT, CR bit 19):
    /// true = M1AR is the live target. Outside DBM it always reads M0.
    fn ct(&self) -> bool {
        (self.cr & (1 << 18) != 0) && self.dbm_target_m1
    }

    fn read(&mut self, _name: &str, _sys: &System, offset: u32, f1: bool) -> u32 {
        match offset {
            0x0000 if f1 => self.cr,
            0x0000 => {
                // CT (bit 19) is status, not storage: recompose it from
                // the double-buffer latch on every read (silicon flips it
                // at TC; a stored bit would go stale after completion).
                let mut v = self.cr & !(1 << 19);
                if self.ct() {
                    v |= 1 << 19;
                }
                if let Some(next_cr) = self.next_cr.take() {
                    self.cr = next_cr;
                }
                if self.dir() == Dir::Write && self.data_size() == 0 {
                    self.next_cr = Some(self.cr ^ 1);
                }
                v
            }
            0x0004 => self.ndtr,
            0x0008 => self.par,
            0x000c => self.m0ar,
            0x0010 => self.m1ar,
            0x0014 => self.fcr,
            // branch never sees (F4 takes read()/write() directly).
            _ => 0,
        }
    }

    /// FIFO-error check at EN time (see `fifo_error`): when the burst
    /// cannot stage, latch FEIF (status bit 0) + pend the error IRQ when
    /// TEIE is set, and do NOT queue the transfer (silicon stalls the
    /// stream before moving a byte). Returns true when stalled.
    fn check_fifo_error(&mut self, sys: &System, irq: i32) -> bool {
        if self.fifo_error() {
            self.status |= 1; // FEIF
            if (self.cr >> 2) & 1 != 0 {
                // TEIE covers transfer errors incl. FIFO error.
                sys.p.nvic.borrow_mut().set_intr_pending(irq);
            }
            return true;
        }
        false
    }

    fn write(&mut self, name: &str, sys: &System, stream_idx: usize, offset: u32, mut value: u32, irq: i32, f1: bool) {
        match offset {
            0x0000 if f1 => {
                // F1 CCR: only bits 14:0 are implemented (EN, TCIE,
                // HTIE, TEIE, DIR, CIRC, PINC, MINC, PSIZE, MSIZE,
                // PL, MEM2MEM); reserved bits read 0.
                value &= 0x7FFF;
                self.cr = value;
                if value & 1 != 0 {
                    self.ndtr_reload = self.ndtr;
                    self.do_xfer(name, sys, stream_idx, true);
                    // TCIF/HTIF latch at completion (ISR read path),
                    // never at EN — same contract as the F4 arm.
                    self.status &= !((1 << 4) | (1 << 3));
                    let tcie = ((value >> 1) & 1) as u8;
                    let htie = ((value >> 2) & 1) as u8;
                    let teie = ((value >> 3) & 1) as u8;
                    let flags = tcie | (htie << 1) | (teie << 2);
                    set_dma_intr_info(dma_global_slot(name, stream_idx), irq, flags);
                    if tcie != 0 || htie != 0 || teie != 0 {
                        sys.p.nvic.borrow_mut().set_intr_pending(irq);
                    }
                    // CNDTR stays live until the TC hook
                    // (flip_stream_target) zeroes it or reloads it
                    // for CIRC; EN likewise stays set until TC.
                }
                return;
            }
            0x0000 => {
                // CT (bit 19) is read-only status: a guest write cannot
                // set the target (silicon ignores it); mask it out so a
                // read-modify-write of CR never flips the latch.
                value &= !(1 << 19);
                self.cr = value;
                if value & 1 != 0 {
                    // DBM re-arm: enabling always restarts at M0AR.
                    if value & (1 << 18) != 0 {
                        self.dbm_target_m1 = false;
                    }
                    // Direct-mode error: DBM requires the FIFO (DMDIS
                    // set). DBM with direct mode is a configuration
                    // error — silicon flags TEIF + refuses EN; the
                    // model latches TEIF (status bit 2, +IRQ on TEIE)
                    // and drops the enable (CR stays as written but the
                    // transfer never queues — guest observes EN set
                    // with no completion, then TEIF).
                    if value & (1 << 18) != 0 && !self.fifo_mode() {
                        self.status |= 1 << 2; // TEIF
                        if (value >> 2) & 1 != 0 {
                            sys.p.nvic.borrow_mut().set_intr_pending(irq);
                        }
                        return;
                    }
                    if self.check_fifo_error(sys, irq) {
                        return; // stalled: no transfer queued
                    }
                    // CIRC reload source (F4 CR bit 8): latched before
                    // the EN-time NDTR zeroing below.
                    self.ndtr_reload = self.ndtr;
                    self.do_xfer(name, sys, stream_idx, false);
                    // TCIF/HTIF are NOT set here: completion flags appear only
                    // once the JS driver services the queue (dma_set_completed
                    // -> dma_check_completion in the LISR/HISR read path).
                    self.status &= !((1 << 4) | (1 << 3));
                    let tcie = ((value >> 4) & 1) as u8;
                    let htie = ((value >> 3) & 1) as u8;
                    let teie = ((value >> 2) & 1) as u8;
                    let flags = tcie | (htie << 1) | (teie << 2);
                    set_dma_intr_info(dma_global_slot(name, stream_idx), irq, flags);
                    if tcie != 0 || htie != 0 || teie != 0 {
                        sys.p.nvic.borrow_mut().set_intr_pending(irq);
                    }
                    value &= !1;
                    self.ndtr = 0;
                    // CIRC streams keep EN in the stored CR (no
                    // next_cr EN-clear): the TC requeue gate in
                    // flip_stream_target tests CR EN, and silicon
                    // never clears EN under CIRC.
                    self.next_cr = if value & (1 << 8) != 0 { None } else { Some(value) };
                }
            }
            0x0004 => { self.ndtr = value & 0xFFFF; }
            0x0008 => { self.par = value; }
            0x000c => { self.m0ar = value; }
            0x0010 => { self.m1ar = value; }
            0x0014 => { self.fcr = value; }
            _ => {}
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Dir { Read, Write, MemCopy, Invalid }

enum Access { Reg(u32), StreamReg(usize, u32) }

impl Access {
    fn from_offset(offset: u32) -> Self {
        if offset < 0x10 { Access::Reg(offset) }
        else {
            let stride = 0x18;
            let start = 0x10;
            let o = offset - start;
            Access::StreamReg((o / stride) as usize, o % stride)
        }
    }
}

#[cfg(test)]
mod gap10_tests {
    use super::*;
    use crate::system::test_dummy_system;

    fn stream(name: &str) -> (std::rc::Rc<crate::system::System>, Box<dyn Peripheral>) {
        let sys = test_dummy_system();
        let d = Dma::new(name).unwrap();
        (sys, d)
    }

    // FCR threshold contract: FTH field maps 0/1/2/3 → 1/2/3/4 words.
    #[test]
    fn fcr_threshold_maps_fth() {
        let (sys, mut d) = stream("DMA2");
        let b = d.as_any_mut().downcast_mut::<Dma>().unwrap();
        for (fth, words) in [(0u32, 1u32), (1, 2), (2, 3), (3, 4)] {
            b.streams[0].fcr = fth << 1;
            assert_eq!(b.streams[0].fifo_threshold_words(), words, "FTH={fth}");
        }
        let _ = &sys;
    }

    // INCR8 burst against a 1-word threshold stalls with FEIF (FIFO mode);
    // direct mode never flags.
    #[test]
    fn burst_over_threshold_stalls_feif() {
        let (sys, mut d) = stream("DMA2");
        let b = d.as_any_mut().downcast_mut::<Dma>().unwrap();
        // FIFO mode (DMDIS), FTH=00 (1 word), MBURST=INCR8, NDTR=16.
        b.streams[0].cr = (2 << 23) | (1 << 2);
        b.streams[0].fcr = 1 << 2; // DMDIS, FTH=00
        b.streams[0].ndtr = 16;
        b.streams[0].write("DMA2", &sys, 0, 0x0000, b.streams[0].cr | 1, 56 + 0, false);
        assert_ne!(b.streams[0].status & 1, 0, "FEIF latches on burst>threshold");
        // Direct mode (DMDIS clear): same shape never flags.
        let (sys2, mut d2) = stream("DMA2");
        let b2 = d2.as_any_mut().downcast_mut::<Dma>().unwrap();
        b2.streams[0].cr = 2 << 23;
        b2.streams[0].fcr = 0;
        b2.streams[0].ndtr = 16;
        b2.streams[0].write("DMA2", &sys2, 0, 0x0000, b2.streams[0].cr | 1, 56 + 0, false);
        assert_eq!(b2.streams[0].status & 1, 0, "direct mode never FEIFs");
    }

    // DBM without FIFO (direct mode) is a config error: TEIF latches,
    // no transfer queued.
    #[test]
    fn dbm_needs_fifo_or_teif() {
        let (sys, mut d) = stream("DMA2");
        let b = d.as_any_mut().downcast_mut::<Dma>().unwrap();
        b.streams[0].cr = 1 << 18; // DBM, direct mode (DMDIS clear)
        b.streams[0].fcr = 0;
        b.streams[0].ndtr = 8;
        let n0 = sys.pending_dma_count();
        b.streams[0].write("DMA2", &sys, 0, 0x0000, b.streams[0].cr | 1, 56 + 0, false);
        assert_ne!(b.streams[0].status & (1 << 2), 0, "TEIF on DBM+direct");
        assert_eq!(sys.pending_dma_count(), n0, "stalled: nothing queued");
    }

    // DBM+CT: EN arms M0 (CT reads 0); flip at TC points at M1 (CT=1).
    #[test]
    fn dbm_ct_flips_at_tc() {
        let (sys, mut d) = stream("DMA2");
        let b = d.as_any_mut().downcast_mut::<Dma>().unwrap();
        b.streams[0].m0ar = 0x20000000;
        b.streams[0].m1ar = 0x20001000;
        b.streams[0].cr = (1 << 18) | (1 << 2); // DBM + DMDIS
        b.streams[0].fcr = (1 << 2) | (3 << 1); // FIFO, full threshold
        b.streams[0].ndtr = 16;
        b.streams[0].write("DMA2", &sys, 0, 0x0000, b.streams[0].cr | 1, 56 + 0, false);
        assert!(!b.streams[0].ct(), "CT=M0 right after EN");
        let next = b.streams[0].flip_dbm_target();
        assert_eq!(next, 0x20001000, "TC flips target to M1");
        assert!(b.streams[0].ct(), "CT reads M1 after flip");
    }

    // ---- F1 channel layout (round-9 item 4) ----

    fn f1_dma() -> (std::rc::Rc<crate::system::System>, Box<dyn Peripheral>) {
        let sys = test_dummy_system();
        let mut d = Dma::new("DMA1").unwrap();
        d.as_any_mut().downcast_mut::<Dma>().unwrap().set_f1_layout(true);
        (sys, d)
    }

    // Channel config -> staging fields: MEM2MEM + 32-bit sizes stage
    // a MemCopy transfer with F1-decoded CCR bits, and CNDTR reads
    // back live pre-TC (the F4 arm zeroes it at EN; F1 must not).
    #[test]
    fn f1_channel_config_stages_fields() {
        let (sys, mut d) = f1_dma();
        // ch1: CPAR@0x10, CMAR@0x14, CNDTR@0x0C, CCR@0x08.
        d.write(&sys, 0x10, 0x2000_0100);
        d.write(&sys, 0x14, 0x2000_0200);
        d.write(&sys, 0x0C, 16);
        let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | (1 << 1) | 1;
        // MEM2MEM | MSIZE32 | PSIZE32 | MINC | TCIE | EN
        d.write(&sys, 0x08, ccr);
        assert_eq!(sys.pending_dma_count(), 1, "EN stages one transfer");
        let t = sys.take_pending_dma_transfer(0).expect("staged transfer");
        assert_eq!(t.direction, crate::system::DmaDir::MemCopy);
        assert_eq!(t.stream_idx, 0);
        assert_eq!((t.src, t.dst), (0x2000_0100, 0x2000_0200));
        assert_eq!(t.size, 16 * 4, "16 items x 32-bit");
        assert_eq!(t.p_size, 4);
        assert!(!t.pinc);
        assert!(!t.peripheral);
        assert_eq!(d.read(&sys, 0x08), ccr, "CCR reads back as written (EN live pre-TC)");
        assert_eq!(d.read(&sys, 0x0C), 16, "CNDTR live readback pre-TC");
    }

    // Peripheral-write channel: DIR=1, PSIZE=8-bit / MSIZE=16-bit,
    // PINC set — stages a Write transfer to CPAR, max-width size.
    #[test]
    fn f1_read_dir_stages_peripheral() {
        let (sys, mut d) = f1_dma();
        d.write(&sys, 0x10, 0x4001_3804); // CPAR = USART1 DR (F103 seat)
        d.write(&sys, 0x14, 0x2000_0300); // CMAR
        d.write(&sys, 0x0C, 4);           // CNDTR=4
        let ccr = (1 << 4) | (1 << 10) | (1 << 6) | 1; // DIR | MSIZE16 | PINC | EN
        d.write(&sys, 0x08, ccr);
        let t = sys.take_pending_dma_transfer(0).expect("staged transfer");
        assert_eq!(t.direction, crate::system::DmaDir::Write);
        assert_eq!((t.src, t.dst), (0x2000_0300, 0x4001_3804));
        assert_eq!(t.size, 4 * 2, "4 items x max(PSIZE1, MSIZE2)");
        assert_eq!(t.p_size, 1);
        assert!(t.pinc);
        assert!(t.peripheral);
    }

    // Completion: the TC hook (flip_stream_target — the exact call
    // mark_dma_completed fans out to slot-resident controllers) plus
    // the completion atomic latch the ISR group GIF|TCIF|HTIF;
    // IFCR w1c clears TCIF alone, then GIF clears the group;
    // non-CIRC CNDTR=0 and EN cleared at TC.
    #[test]
    fn f1_mem2mem_completion_isr_bits() {
        let (sys, mut d) = f1_dma();
        d.write(&sys, 0x10, 0x2000_0100);
        d.write(&sys, 0x14, 0x2000_0200);
        d.write(&sys, 0x0C, 16);
        let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | (1 << 1) | 1;
        d.write(&sys, 0x08, ccr);
        let _ = sys.take_pending_dma_transfer(0);
        sys.mark_dma_completed(0, true);
        d.as_any_mut().downcast_mut::<Dma>().unwrap().flip_stream_target(&sys, 0);
        assert!(sys.p.nvic.borrow().irq_pending(11), "TCIE pends DMA1 ch1 IRQ11 at TC");
        assert_eq!(d.read(&sys, 0x0C), 0, "non-CIRC CNDTR=0 at TC");
        assert_eq!(d.read(&sys, 0x08) & 1, 0, "EN cleared at TC");
        assert_eq!(d.read(&sys, 0x00) & 0xF, 0x7, "ISR ch1 = GIF|TCIF|HTIF");
        assert_eq!(d.read(&sys, 0x00) >> 4 & 0xF, 0, "ch2 group idle");
        d.write(&sys, 0x04, 0x2); // IFCR TCIF1
        assert_eq!(d.read(&sys, 0x00) & 0xF, 0x5, "IFCR TCIF clears TCIF only (GIF|HTIF left)");
        d.write(&sys, 0x04, 0x1); // IFCR GIF1
        assert_eq!(d.read(&sys, 0x00) & 0xF, 0, "IFCR GIF clears the group");
    }

    // CIRC: CNDTR reloads from the EN-time value at TC, EN stays set,
    // AND the transfer auto-requeues (no guest CCR rewrite): a second
    // completion follows with identical src/dst/size staged, CNDTR
    // reloads again, and TCIF latches per completion.
    #[test]
    fn f1_circ_reloads_cndtr() {
        let (sys, mut d) = f1_dma();
        d.write(&sys, 0x10, 0x2000_0100);
        d.write(&sys, 0x14, 0x2000_0200);
        d.write(&sys, 0x0C, 8);
        let ccr = (1 << 14) | (1 << 5) | (2 << 10) | (2 << 8) | 1; // MEM2MEM|CIRC|32b|EN
        d.write(&sys, 0x08, ccr);
        let t1 = sys.take_pending_dma_transfer(0).expect("first stage");
        sys.mark_dma_completed(0, true);
        d.as_any_mut().downcast_mut::<Dma>().unwrap().flip_stream_target(&sys, 0);
        assert_eq!(d.read(&sys, 0x0C), 8, "CIRC reloads CNDTR at TC");
        assert_eq!(d.read(&sys, 0x08) & 1, 1, "CIRC keeps EN set");
        // Requeue proof: the second transfer is already staged with
        // the first's exact parameters — this is what the core sync
        // drain / JS wProcessDma moves next, with no CCR rewrite.
        assert_eq!(sys.pending_dma_count(), 1, "CIRC auto-requeues at TC");
        let t2 = sys.take_pending_dma_transfer(0).expect("requeued stage");
        assert_eq!(t2.direction, t1.direction);
        assert_eq!((t2.stream_idx, t2.src, t2.dst, t2.size), (0, 0x2000_0100, 0x2000_0200, 32),
            "requeued transfer identical to the first");
        // Second completion: perturb CNDTR, TC reloads it again and a
        // third stage follows; the completion atom latches again.
        d.write(&sys, 0x0C, 3);
        sys.mark_dma_completed(0, true);
        d.as_any_mut().downcast_mut::<Dma>().unwrap().flip_stream_target(&sys, 0);
        assert_eq!(d.read(&sys, 0x0C), 8, "second TC reloads CNDTR again");
        assert_eq!(d.read(&sys, 0x08) & 1, 1, "EN still set after second TC");
        assert_eq!(sys.pending_dma_count(), 1, "second TC requeues again");
        assert!(sys.dma_check_completion(0), "TCIF latch fires per completion");
    }

    // F4-stream CIRC (CR bit 8): NDTR reloads at TC (latched at EN
    // before the model's EN-time zeroing), EN stays in the stored CR,
    // and the transfer re-stages — second completion follows with no
    // guest CR rewrite.
    #[test]
    fn f4_circ_requeue_reloads_and_restages() {
        let (sys, mut d) = stream("DMA1");
        // Stream0 (F4 stride 0x18 from 0x10): CR@0x10 NDTR@0x14 PAR@0x18 M0AR@0x1C.
        d.write(&sys, 0x18, 0x4001_3804); // PAR
        d.write(&sys, 0x1C, 0x2000_0200); // M0AR
        d.write(&sys, 0x14, 8);           // NDTR
        let cr = (1 << 8) | (1 << 4) | 1; // CIRC | TCIE | EN (DIR=Read)
        d.write(&sys, 0x10, cr);
        let t1 = sys.take_pending_dma_transfer(0).expect("first stage");
        assert_eq!((t1.stream_idx, t1.size), (0, 8));
        sys.mark_dma_completed(0, true);
        d.as_any_mut().downcast_mut::<Dma>().unwrap().flip_stream_target(&sys, 0);
        assert_eq!(d.read(&sys, 0x14), 8, "F4 CIRC reloads NDTR at TC");
        assert_eq!(d.read(&sys, 0x10) & 1, 1, "F4 CIRC keeps EN set (CR read)");
        assert_eq!(sys.pending_dma_count(), 1, "F4 CIRC auto-requeues at TC");
        let t2 = sys.take_pending_dma_transfer(0).expect("requeued stage");
        assert_eq!((t2.direction, t2.stream_idx, t2.src, t2.dst, t2.size),
            (t1.direction, 0, t1.src, t1.dst, 8), "requeued transfer identical");
        // Second completion requeues a third time.
        sys.mark_dma_completed(0, true);
        d.as_any_mut().downcast_mut::<Dma>().unwrap().flip_stream_target(&sys, 0);
        assert_eq!(d.read(&sys, 0x14), 8, "second TC reloads NDTR again");
        assert_eq!(sys.pending_dma_count(), 1, "second TC requeues again");
        assert!(sys.dma_check_completion(0), "TCIF latch fires per completion");
    }

    // Completion fan-out ownership through the REAL system map:
    // marking DMA1 ch1's global slot (0) must requeue DMA1 CIRC and
    // leave DMA2 ch1 (global slot 8) bit-for-bit untouched — the
    // both-controllers flip this replaces zeroed/reloaded stream 0
    // on whichever controller did NOT complete.
    #[test]
    fn f1_completion_fanout_isolates_dma1_dma2() {
        let sys = test_dummy_system();
        for slot in &sys.p.peripherals {
            let mut b = slot.peripheral.borrow_mut();
            if let Some(d) = b.as_any_mut().downcast_mut::<Dma>() {
                d.set_f1_layout(true);
            }
        }
        // DMA1 ch1 CIRC; DMA2 ch1 plain. Seats per the new_wasm map:
        // DMA1 @0x40006000 (its long-standing no-SVD seat), DMA2
        // @0x40026400 (silicon seat).
        // F1 ch1 regs: CCR@+0x08 CNDTR@+0x0C CPAR@+0x10 CMAR@+0x14.
        sys.p.write(&sys, 0x4000_6010, 4, 0x2000_0100);
        sys.p.write(&sys, 0x4000_6014, 4, 0x2000_0200);
        sys.p.write(&sys, 0x4000_600C, 4, 8);
        let ccr1 = (1 << 14) | (1 << 5) | (2 << 10) | (2 << 8) | 1;
        sys.p.write(&sys, 0x4000_6008, 4, ccr1);
        sys.p.write(&sys, 0x4002_6410, 4, 0x2000_0300);
        sys.p.write(&sys, 0x4002_6414, 4, 0x2000_0400);
        sys.p.write(&sys, 0x4002_640C, 4, 6);
        let ccr2 = (1 << 14) | (2 << 10) | (2 << 8) | 1;
        sys.p.write(&sys, 0x4002_6408, 4, ccr2);
        assert_eq!(sys.pending_dma_count(), 2, "both channels staged");
        let ta = sys.take_pending_dma_transfer(0).expect("DMA1 stage");
        let tb = sys.take_pending_dma_transfer(0).expect("DMA2 stage");
        assert_eq!((ta.dma_name.as_str(), ta.stream_idx), ("DMA1", 0), "DMA1 global slot");
        assert_eq!((tb.dma_name.as_str(), tb.stream_idx), ("DMA2", 8), "DMA2 global slot 8+0");
        // DMA1 completes: requeue on DMA1 only; DMA2 untouched.
        sys.mark_dma_completed(0, true);
        assert_eq!(sys.pending_dma_count(), 1, "DMA1 CIRC requeued exactly once");
        let t2 = sys.take_pending_dma_transfer(0).expect("DMA1 requeue");
        assert_eq!((t2.dma_name.as_str(), t2.stream_idx, t2.size), ("DMA1", 0, 32));
        assert_eq!(sys.p.read(&sys, 0x4002_640C, 4), 6, "DMA2 CNDTR untouched by DMA1 TC");
        assert_eq!(sys.p.read(&sys, 0x4002_6408, 4) & 1, 1, "DMA2 EN untouched by DMA1 TC");
        assert_eq!(sys.p.read(&sys, 0x4002_6400, 4) & 0xF, 0, "DMA2 ISR ch1 group idle (no aliased latch)");
        assert_eq!(sys.p.read(&sys, 0x4000_600C, 4), 8, "DMA1 CNDTR reloaded");
        // DMA2 completes (non-CIRC): settles itself, DMA1 undisturbed.
        sys.mark_dma_completed(8, true);
        assert_eq!(sys.p.read(&sys, 0x4002_640C, 4), 0, "DMA2 non-CIRC CNDTR=0 at own TC");
        assert_eq!(sys.p.read(&sys, 0x4002_6408, 4) & 1, 0, "DMA2 EN cleared at own TC");
        assert_eq!(sys.p.read(&sys, 0x4000_600C, 4), 8, "DMA1 CNDTR untouched by DMA2 TC");
        assert_eq!(sys.pending_dma_count(), 0, "non-CIRC DMA2 stages nothing");
    }

    // DMA2-on-F1 (variant decision): 5 channels, same CCR map; a
    // channel-5 (index 4) MEM2MEM stages with IRQ 60 (56+4), and
    // offsets past channel 5 are inert (F1 repo: DMA2 = 5 channels).
    #[test]
    fn f1_dma2_five_channels() {
        let sys = test_dummy_system();
        let mut d = Dma::new("DMA2").unwrap();
        d.as_any_mut().downcast_mut::<Dma>().unwrap().set_f1_layout(true);
        // ch5: CCR@0x08+4*0x14=0x58, CNDTR@0x5C, CPAR@0x60, CMAR@0x64.
        d.write(&sys, 0x60, 0x2000_0100);
        d.write(&sys, 0x64, 0x2000_0200);
        d.write(&sys, 0x5C, 4);
        let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 1) | 1;
        d.write(&sys, 0x58, ccr);
        assert_eq!(sys.pending_dma_count(), 1, "DMA2 ch5 EN stages");
        let t = sys.take_pending_dma_transfer(0).expect("staged transfer");
        assert_eq!(t.stream_idx, 12, "DMA2 ch5 -> GLOBAL slot 8+4=12 (DMA1 ch5 would be 4)");
        assert_eq!(t.size, 16, "4 items x 32-bit");
        assert!(sys.p.nvic.borrow().irq_pending(60), "TCIE pends DMA2 ch5 IRQ60");
        // Past-the-end offsets (would be ch6) are inert.
        d.write(&sys, 0x6C, 0x2000_0300); // ch6 CPAR slot on a 7ch map
        d.write(&sys, 0x78, 0x2000_0400);
        assert_eq!(d.read(&sys, 0x6C), 0, "DMA2 ch6 offset reads 0 (5ch bound)");
        assert_eq!(sys.pending_dma_count(), 0, "ch6 writes stage nothing");
    }
    // ---- CSELR @0xA8 (L4 lane) ----
    // L476 SVD seats: DMA1 @0x40020000 defines CSELR@0xA8 (C1S..C7S,
    // reset 0); DMA2 is derivedFrom DMA1, same register list. Both
    // flip to f1_layout by CCR1/CNDTR1 content (mod.rs detection).
    // Store semantics only (see the `cselr` field note): staging at
    // EN never reads it.

    // Reset reads 0, a full-pattern store reads back masked to the
    // SVD fields (bits 31:28 dropped), a second store overwrites,
    // and a channel configured AFTER the CSELR write still stages
    // exactly like the CSELR-untouched f1_channel_config_stages_fields.
    #[test]
    fn f1_cselr_reset_store_readback_and_staging() {
        let (sys, mut d) = f1_dma();
        assert_eq!(d.read(&sys, 0xA8), 0, "CSELR reset value (L476 SVD resetValue)");
        d.write(&sys, 0xA8, 0xFEDC_BA98);
        assert_eq!(d.read(&sys, 0xA8), 0x0EDC_BA98,
            "CSELR reads back C1S..C7S only (reserved bits 31:28 read 0)");
        d.write(&sys, 0xA8, 0x5);
        assert_eq!(d.read(&sys, 0xA8), 0x5, "CSELR store overwrites (no OR-accumulation)");
        // Channel config after the CSELR write stages unchanged.
        d.write(&sys, 0x10, 0x2000_0100);
        d.write(&sys, 0x14, 0x2000_0200);
        d.write(&sys, 0x0C, 16);
        let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | (1 << 1) | 1;
        d.write(&sys, 0x08, ccr);
        assert_eq!(sys.pending_dma_count(), 1, "EN stages one transfer after CSELR write");
        let t = sys.take_pending_dma_transfer(0).expect("staged transfer");
        assert_eq!(t.direction, crate::system::DmaDir::MemCopy);
        assert_eq!((t.src, t.dst), (0x2000_0100, 0x2000_0200));
        assert_eq!(t.size, 16 * 4, "16 items x 32-bit, CSELR-independent");
        assert_eq!(d.read(&sys, 0xA8), 0x5, "staging does not disturb CSELR");
    }

    // DMA2 (f1_layout): same CSELR seat and mask — the register
    // stores all seven SVD nibbles even though this model's DMA2
    // *staging* count is the F103 5-channel seat (f1_channels; a
    // pre-existing simplification vs the L476 derived 7-channel
    // DMA2, not changed by this lane).
    #[test]
    fn f1_dma2_cselr_store_readback() {
        let sys = test_dummy_system();
        let mut d = Dma::new("DMA2").unwrap();
        d.as_any_mut().downcast_mut::<Dma>().unwrap().set_f1_layout(true);
        assert_eq!(d.read(&sys, 0xA8), 0, "DMA2 CSELR reset");
        d.write(&sys, 0xA8, 0xFEDC_BA98);
        assert_eq!(d.read(&sys, 0xA8), 0x0EDC_BA98, "DMA2 CSELR masked readback");
    }

    // F4 guard (canary): without f1_layout, offset 0xA8 is stream 6
    // PAR on the stream map (0x10 + 6*0x18 + 0x08) and must stay
    // byte-identical — a CSELR-pattern write lands in PAR, and no
    // CSELR store exists.
    #[test]
    fn f4_offset_a8_stays_stream6_par() {
        let (sys, mut d) = stream("DMA1");
        assert!(!d.as_any_mut().downcast_ref::<Dma>().unwrap().f1_layout(),
            "F4 DMA1 defaults to the stream layout");
        assert_eq!(d.read(&sys, 0xA8), 0, "stream6 PAR reset");
        d.write(&sys, 0xA8, 0x2000_3000);
        assert_eq!(d.read(&sys, 0xA8), 0x2000_3000, "0xA8 is stream6 PAR on the F4 map");
        let b = d.as_any_mut().downcast_mut::<Dma>().unwrap();
        assert_eq!(b.streams[6].par, 0x2000_3000, "write landed in stream 6 PAR storage");
        assert_eq!(b.cselr, 0, "no CSELR store on the F4 layout");
        assert_eq!(d.read(&sys, 0xA0), 0, "stream6 CR untouched by the PAR write");
    }

    // L4 map pin: from_svd(stm32l476) flips DMA1 @0x40020000 and the
    // derived DMA2 @0x40020400 to f1_layout, and CSELR reset/store/
    // readback works through the real slots; a channel configured
    // through the DMA1 slot after the CSELR write still stages.
    #[test]
    fn l476_dma_slots_flip_and_cselr_roundtrip() {
        let sys = test_dummy_system();
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32l476.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        for base in [0x4002_0000u32, 0x4002_0400u32] {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no DMA slot at {base:#x} on the L476 map"));
            let mut b = slot.peripheral.borrow_mut();
            let d = b.as_any_mut().downcast_mut::<Dma>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a Dma"));
            assert!(d.f1_layout(), "L476 DMA slot {base:#x} flips to F1 layout");
            assert_eq!(d.read(&sys, 0xA8), 0, "CSELR reset at {base:#x}");
            d.write(&sys, 0xA8, 0xFEDC_BA98);
            assert_eq!(d.read(&sys, 0xA8), 0x0EDC_BA98, "CSELR masked readback at {base:#x}");
        }
        // Stage through the real L476 DMA1 slot after a CSELR write.
        let slot = p.peripherals.iter().find(|s| s.start == 0x4002_0000).unwrap();
        let mut b = slot.peripheral.borrow_mut();
        b.write(&sys, 0xA8, 0x21); // C1S=1, C2S=2
        b.write(&sys, 0x10, 0x2000_0100); // CPAR1
        b.write(&sys, 0x14, 0x2000_0200); // CMAR1
        b.write(&sys, 0x0C, 4);           // CNDTR1
        let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | 1; // MEM2MEM|32b|MINC|EN
        b.write(&sys, 0x08, ccr);
        assert_eq!(sys.pending_dma_count(), 1, "L476 DMA1 ch1 stages after CSELR write");
        let t = sys.take_pending_dma_transfer(0).expect("staged transfer");
        assert_eq!((t.src, t.dst, t.size), (0x2000_0100, 0x2000_0200, 16));
        assert_eq!(b.read(&sys, 0xA8), 0x21, "CSELR survives staging on the L476 slot");
    }
}
