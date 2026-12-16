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
    /// DMA1 channels 1..7 map to stream indices 0..6; DMA2 (F1
    /// high-density silicon, 5 channels per the F1 repo model) maps
    /// to 0..4 — see `f1_channels`. IRQ seats come from `f1_seats`
    /// when the SVD stated them (mod.rs parses the block's own
    /// interrupt list: F1/F3/G4/L4/WB seat per-channel 11..17 /
    /// 56..60+, but F0/G0 group channels onto vectors 9/10/11 —
    /// CH1=9, CH2_3=10, CH4+=11 per the F0x0/G071 SVDs); without a
    /// parsed table the F4 formula below applies (11..17 / 56..60,
    /// which coincides with the F1 silicon seats).
    f1_layout: bool,
    /// Per-channel IRQ seats parsed from the SVD interrupt list
    /// (index = channel-1). None = formula seats (`stream_irq`).
    f1_seats: Option<[i32; 8]>,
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

/// F4 LISR/HISR within-field flag bits (RM0090 + SVD): FEIF+0,
/// DMEIF+2, TEIF+3, HTIF+4, TCIF+5 (bit1 reserved). The internal
/// `status` byte uses these same positions, so LISR/HISR compose is
/// a plain shift by field base and IFCR extraction is a plain mask.
pub(crate) const DMA_TCIF: u8 = 1 << 5;
pub(crate) const DMA_HTIF: u8 = 1 << 4;
pub(crate) const DMA_TEIF: u8 = 1 << 3;

/// LISR/HISR stream-field bases (both registers): streams 0/4 at 0,
/// 1/5 at 6, 2/6 at 16, 3/7 at 22 — reserved gap bits 12-15 and
/// 28-31 sit between fields. (The old contiguous `i*6` packing put
/// TCIF6 at bit16, the silicon FEIF6 seat, and TCIF0 at bit4, the
/// silicon HTIF0 seat: PX4/NuttX polling TCIF6 at bit21 never saw
/// DMA2S6 completion and timed out every SDIO transfer.)
const DMA_LISR_BASES: [u32; 4] = [0, 6, 16, 22];

impl Dma {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // NOTE: prefix match would also swallow "DMA2D" (the Chrom-ART
        // engine, a separate model) — match the real controllers
        // exactly. "DMA" alone = STM32WB0's single
        // controller (stm32wb09.svd DMA @0x48700000, F1 channel map,
        // 8 channels — see f1_channels).
        if name == "DMA1" || name == "DMA2" || name == "DMA" {
            Some(Box::new(Self { name: name.to_string(), ..Self::default() }))
        } else {
            None
        }
    }

    fn stream_irq(&self, stream: usize) -> i32 {
        // F1-layout maps pend their SVD-stated channel seats when
        // mod.rs parsed them (F0/G0 grouped 9/10/10/11…, WB55 DMA2
        // 55.., G474 CH8=96 — never the F4 stream formula).
        if self.f1_layout {
            if let Some(seats) = &self.f1_seats {
                return seats[stream.min(7)];
            }
        }
        // Silicon seats (F407 SVD): DMA1 streams 0-6 = IRQ11-17,
        // stream7 = IRQ47; DMA2 streams 0-4 = IRQ56-60, streams
        // 5/6/7 = IRQ68/69/70. (The old contiguous formulas put
        // DMA1S7 at 18 and DMA2S5-7 at 61-63 — 61/62 are ETH and
        // ETH_WKUP. PX4/NuttX enables IRQ69 for its SDIO DMA2S6
        // completion, so the model's IRQ62 pend was never delivered
        // and the sdmmc completion semaphore never posted.)
        match self.name.as_str() {
            "DMA1" => match stream {
                7 => 47,
                s => 11 + s as i32,
            },
            "DMA2" => match stream {
                5 => 68,
                6 => 69,
                7 => 70,
                s => 56 + s as i32,
            },
            // No formula seat exists (WB0's single "DMA" controller
            // without a parsed seat table, or any future name): -1 =
            // "no IRQ" — the DMA_STREAM_IRQ sentinel mark_dma_completed
            // already guards with `irq >= 0`. EN must never panic on
            // ANY map; the transfer still stages/completes and the
            // ISR flags latch, only the TC pend is absent. Real WB0
            // maps pend IRQ17 via the SVD-parsed table above (mod.rs
            // dma_f1_seats: the lone "DMA"=17 entry seats all channels).
            _ => -1,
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

    /// SVD-parsed per-channel IRQ seats (mod.rs, from the block's
    /// own interrupt list). None on maps whose SVD stated none.
    pub fn set_f1_seats(&mut self, seats: [i32; 8]) {
        self.f1_seats = Some(seats);
    }

    /// Current seat table (census pin).
    pub fn f1_seats(&self) -> Option<[i32; 8]> {
        self.f1_seats
    }

    /// F1 channel count: DMA1 = 7 channels, DMA2 = 5 (F1 repo
    /// dma.rs: DMA2 carries channels 1..5, IRQs 56..60); WB0's single
    /// "DMA" carries 8 (DMA_CCR1..DMA_CCR8 in stm32wb09.svd).
    fn f1_channels(&self) -> usize {
        match self.name.as_str() {
            "DMA2" => 5,
            "DMA" => 8,
            _ => 7,
        }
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
    /// Non-CIRC settle (both layouts): NDTR=0 + EN clears at TC
    /// (stream state was live from EN until this moment).
    pub fn flip_stream_target(&mut self, sys: &System, slot: usize) {
        let (owner, stream_idx) = if slot < 8 {
            // Slot-0 base hosts DMA1 — and WB0's single controller,
            // named plain "DMA" in stm32wb09/wb05.svd (dma_global_slot
            // already bases it at 0). Without the "DMA" arm the WB0
            // controller never settled EN/CNDTR or CIRC-requeued.
            ("DMA1", slot)
        } else if slot < 16 {
            ("DMA2", slot - 8)
        } else {
            return;
        };
        if self.name != owner && !(slot < 8 && self.name == "DMA") {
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
                self.streams[stream_idx].status &= !(DMA_TCIF | DMA_HTIF);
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
                // Non-CIRC terminal settle (silicon): NDTR reads 0
                // and EN clears HERE at TC — stream state stayed
                // live from EN until now (see the EN write arm).
                s.ndtr = 0;
                s.cr &= !1;
                s.next_cr = None;
                false
            }
        };
        if requeue {
            self.streams[stream_idx].status &= !(DMA_TCIF | DMA_HTIF);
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
                        self.streams[i].status |= DMA_TCIF | DMA_HTIF;
                    }
                    v |= (self.streams[i].status as u32) << DMA_LISR_BASES[i];
                }
                v
            }
            0x04 => {
                let mut v = 0u32;
                let base = self.slot_base();
                for i in 0..=3 {
                    if _sys.dma_check_completion(base + i + 4) {
                        self.streams[i + 4].status |= DMA_TCIF | DMA_HTIF;
                    }
                    v |= (self.streams[i + 4].status as u32) << DMA_LISR_BASES[i];
                }
                v
            }
            _ => {
                match Access::from_offset(offset) {
                    // Reserved offsets past Stream7 (0xD0+) decode to a
                    // stream index >= 8: read-as-0, never index-panic
                    // (a panic here poisons the borrow for every later
                    // peripheral call in the process).
                    Access::StreamReg(i, o) if i < self.streams.len() => {
                        self.streams[i].read(&self.name, _sys, o, false)
                    }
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
                    let mask = (value >> DMA_LISR_BASES[i]) & 0x3F;
                    if mask != 0 { self.streams[i].status &= !(mask as u8); }
                }
            }
            0x0C => {
                for i in 0..=3 {
                    let mask = (value >> DMA_LISR_BASES[i]) & 0x3F;
                    if mask != 0 { self.streams[i + 4].status &= !(mask as u8); }
                }
            }
            _ => {
                match Access::from_offset(offset) {
                    Access::StreamReg(i, o) if i < self.streams.len() => {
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
                        self.streams[ch].status |= DMA_TCIF | DMA_HTIF;
                    }
                }
                let mut v = 0u32;
                for ch in 0..nc {
                    let st = self.streams[ch].status;
                    let tcif = (st >> 5) & 1;
                    let htif = (st >> 4) & 1;
                    let teif = (st >> 3) & 1;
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
                    if m & 1 != 0 { *s &= !(DMA_TCIF | DMA_HTIF | DMA_TEIF); }
                    if m & 2 != 0 { *s &= !DMA_TCIF; }
                    if m & 4 != 0 { *s &= !DMA_HTIF; }
                    if m & 8 != 0 { *s &= !DMA_TEIF; }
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
        // Master security snapshot (system.rs DmaTransfer). L5 (geom 3,
        // F1 layout): CCR SECM(17)/SSEC(18)/DSEC(19)/PRIV(20) per
        // RM0438 Table 12/13 — effective side security is SECM-gated.
        // Every other map: F4 silicon has no seats, so the staging CPU
        // context is inherited (judge inert on geom-0 maps).
        let (src_secure, dst_secure, privileged) = if f1 && sys.p.gtzc_geom == 3 {
            let secm = self.cr & (1 << 17) != 0;
            (secm && self.cr & (1 << 18) != 0,
             secm && self.cr & (1 << 19) != 0,
             self.cr & (1 << 20) != 0)
        } else {
            crate::system::inherit_dma_attrs()
        };
        let xfer = DmaTransfer {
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
            d_size: 0, pack_mode: 0, // F4 DMA has no packet packing
            src_stride: 0, dst_stride: 0, strided_flags: 0, endian_mask: 0, endian_width: 0,
            exch_mode: 0, src_burst: 0, dst_burst: 0, sao: 0, dao: 0, brsao: 0, brdao: 0,
            block_src: 0, nblocks: 0, sinc: false, dinc: false,
            src_secure, dst_secure, privileged,
        };
        // ADC-DR pacing record (system.rs mark_dma_completed gate):
        // element count = bytes / PSIZE for peripheral-read streams.
        // Write-direction streams record too (elems unused there —
        // the gate keys on ADC DR addresses only): mark_dma_completed
        // needs the peri port for the SDIO TX DATAEND ordering gate
        // (sdio.rs), whose streams are Write direction.
        if peripheral {
            let elems = (size / p_size.max(1)) as u32;
            crate::system::set_dma_peri_info(
                xfer.stream_idx, peri_addr, elems, xfer.clone());
        }
        sys.queue_dma_transfer(xfer);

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
            if (self.cr >> 2) & 1 != 0 && irq >= 0 {
                // TEIE covers transfer errors incl. FIFO error.
                // (irq < 0 = unseated channel: flags latch, no pend.)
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
                // PL, MEM2MEM); reserved bits read 0. L5 (geom 3) adds
                // SECM(17)/SSEC(18)/DSEC(19)/PRIV(20) (RM0438 CCR field
                // map on stm32l552.svd) — kept so the stage-time
                // snapshot in do_xfer can decode them.
                value &= if sys.p.gtzc_geom == 3 { 0x1E7FFF } else { 0x7FFF };
                // Stage only on the EN 0->1 edge: silicon ignores an
                // EN=1 write while the stream is already enabled (no
                // NDTR reload, no restart). Re-staging on every EN=1
                // write duplicated transfers (Crazyflie cf2: the i2c
                // driver's Renode-workaround DMA_Cmd(ENABLE) in its EV
                // ISR re-staged the live I2C1 RX transfer; the JS
                // driver then serviced it twice, the second write
                // landing on the caller's dead stack frame).
                let en_edge = self.cr & 1 == 0 && value & 1 != 0;
                self.cr = value;
                if value & 1 != 0 && en_edge {
                    self.ndtr_reload = self.ndtr;
                    self.do_xfer(name, sys, stream_idx, true);
                    // TCIF/HTIF latch at completion (ISR read path),
                    // never at EN — same contract as the F4 arm.
                    self.status &= !(DMA_TCIF | DMA_HTIF);
                }
                if value & 1 != 0 {
                    // Interrupt enables are live-configurable (guest
                    // DMA_ITConfig after DMA_Cmd(ENABLE)): re-arm the
                    // intr-info snapshot on every EN=1 write, edge or not.
                    let tcie = ((value >> 1) & 1) as u8;
                    let htie = ((value >> 2) & 1) as u8;
                    let teie = ((value >> 3) & 1) as u8;
                    let flags = tcie | (htie << 1) | (teie << 2);
                    set_dma_intr_info(dma_global_slot(name, stream_idx), irq, flags);
                    // No pend at EN: silicon pends TCIE at terminal
                    // count (mark_dma_completed). An EN-time pend ran
                    // handlers twice per transfer (BF spiIrqHandler
                    // freed the segment list, then faulted on the
                    // completion pend with curSegment==BUS_SPI_FREE).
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
                // EN 0->1 edge only (see the F1 arm): an EN=1 rewrite
                // while enabled must not re-stage/reload. Crazyflie
                // cf2's I2C1 RX stream was re-staged by the driver's
                // DMA_Cmd(ENABLE) workaround in its EV ISR; the
                // duplicate service wrote past the caller's frame.
                let en_edge = self.cr & 1 == 0 && value & 1 != 0;
                self.cr = value;
                if value & 1 != 0 && en_edge {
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
                        self.status |= DMA_TEIF;
                        if (value >> 2) & 1 != 0 && irq >= 0 {
                            sys.p.nvic.borrow_mut().set_intr_pending(irq);
                        }
                        return;
                    }
                    if self.check_fifo_error(sys, irq) {
                        return; // stalled: no transfer queued
                    }
                    // CIRC reload source (F4 CR bit 8): latched at EN;
                    // NDTR itself stays live until the TC settle.
                    self.ndtr_reload = self.ndtr;
                    self.do_xfer(name, sys, stream_idx, false);
                    // TCIF/HTIF are NOT set here: completion flags appear only
                    // once the JS driver services the queue (dma_set_completed
                    // -> dma_check_completion in the LISR/HISR read path).
                    self.status &= !(DMA_TCIF | DMA_HTIF);
                }
                if value & 1 != 0 {
                    // Interrupt enables are live-configurable (guest
                    // DMA_ITConfig after DMA_Cmd(ENABLE) rewrites CR
                    // with EN still set): re-arm the intr-info snapshot
                    // on every EN=1 write, edge or not. Gating this
                    // with the stage starved TC pends (Crazyflie cf2:
                    // TCIE armed only by the EV-ISR ITConfig rewrite).
                    let tcie = ((value >> 4) & 1) as u8;
                    let htie = ((value >> 3) & 1) as u8;
                    let teie = ((value >> 2) & 1) as u8;
                    let flags = tcie | (htie << 1) | (teie << 2);
                    set_dma_intr_info(dma_global_slot(name, stream_idx), irq, flags);
                    // No pend at EN (see F1 arm): pends at TC only.
                    // NDTR + EN stay LIVE until the TC settle
                    // (flip_stream_target): silicon decrements NDTR
                    // per beat and clears EN at terminal count
                    // (non-CIRC). Zeroing NDTR / clearing EN at EN
                    // made NDTR/EN-polling consumers see an instant
                    // false completion on stale buffer contents
                    // (Pybricks prime btstack H4 RX: sz1/szN arms
                    // read as already-done, HCI_Reset replies
                    // discarded forever). CIRC reloads NDTR at TC.
                    self.next_cr = None;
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

    // Reserved offsets past Stream7 (0xD0+) must read-as-0 / ignore
    // writes, never index-panic (panics poison the peripherals RefCell
    // for every later call). Found by a harness probe reading
    // 0x400264EC on DMA2 (offset 0xEC -> stream index 9).
    #[test]
    fn reserved_stream_offsets_read_zero_no_panic() {
        let (sys, mut d) = stream("DMA2");
        for off in [0xD0u32, 0xEC, 0xF8, 0x100] {
            assert_eq!(d.read(&sys, off), 0, "offset {off:#x} reads 0");
            d.write(&sys, off, 0xFFFF_FFFF);
        }
        // Stream7 FCR (0xCC) still decodes to stream 7.
        assert_eq!(d.read(&sys, 0xCC), 0);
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

    // ADC-DR pacing gate (system.rs mark_dma_completed): a completion
    // for an ADC-DR stream requeues without TCIF until the staged-
    // conversion queue can fill the buffer (ArduPilot's ADC DMA IRQ
    // flood starved USB IRQ67 at ~98% duty).
    #[test]
    fn adc_dr_completion_paces_on_staged_samples() {
        let (sys, mut d) = stream("DMA2");
        let b = d.as_any_mut().downcast_mut::<Dma>().unwrap();
        while !crate::system::adc_take_dma().is_empty() {}
        b.streams[0].par = 0x4001_204C; // ADC1_DR
        b.streams[0].m0ar = 0x2000_0000;
        b.streams[0].ndtr = 4;
        b.streams[0].cr = (1 << 8) | (1 << 10) | (1 << 2); // CIRC | PSIZE=01<<10=bit10 | TCIE
        let n0 = sys.pending_dma_count();
        b.streams[0].write("DMA2", &sys, 0, 0x0000, b.streams[0].cr | 1, 56 + 0, false);
        assert_eq!(sys.pending_dma_count(), n0 + 1, "EN stages the ADC transfer");
        let _t = sys.take_pending_dma_transfer(0).expect("staged");
        sys.mark_dma_completed(8, true); // DMA2 stream0 global slot 8
        assert!(!sys.dma_check_completion(8), "no TCIF before staged samples fill the buffer");
        assert_eq!(sys.pending_dma_count(), n0 + 1, "gated completion requeues the transfer");
        for _ in 0..4 { crate::system::adc_stage_dma(0x800); }
        let _t = sys.take_pending_dma_transfer(0).expect("requeued");
        sys.mark_dma_completed(8, true);
        assert!(sys.dma_check_completion(8), "TCIF latches once staged samples fill the buffer");
    }

    // The ADC-DR pacing gate must cover every family's DR seat, not only
    // the F4 classic ones (0x4001204C/214C/224C): SVD census of the 41
    // vendor maps gives new-layout DR@+0x40 seats on H7 (ADC1 0x40022040,
    // ADC2 0x40022140, ADC3 0x58026040), U5/H5/L5 (0x42028040/0x42028140),
    // F3/G4 (0x50000040...), L4/WB55 (0x50040040...), F0/G0 (0x40012440),
    // F1 ADC2/3 (0x4001284C/0x40013C4C). Unpaced, the JS driver latches
    // TCIF every chunk (ArduPilot Pixhawk6X/H743 cad100: AnalogIn ADC
    // callback starved all threads, no console in 400M inst).
    #[test]
    fn adc_dr_pacing_gate_covers_all_family_dr_seats() {
        let (sys, mut d) = stream("DMA2");
        let b = d.as_any_mut().downcast_mut::<Dma>().unwrap();
        let seats = [
            0x40022040u32, // H7 ADC1 (also N657 ADC1)
            0x40022140,    // H7 ADC2
            0x58026040,    // H7 ADC3
            0x42028040,    // U5/H5/L5 ADC1
            0x42028140,    // U5/H5/L5 ADC2
            0x50000040,    // F3/G4 ADC1
            0x50040040,    // L4/WB55 ADC1
            0x40012440,    // F0/G0 ADC
            0x4001284C,    // F1 ADC2
            0x40013C4C,    // F1 ADC3
        ];
        for &par in &seats {
            while !crate::system::adc_take_dma().is_empty() {}
            b.streams[0].par = par;
            b.streams[0].m0ar = 0x2000_0000;
            b.streams[0].ndtr = 4;
            b.streams[0].cr = (1 << 8) | (1 << 10) | (1 << 2); // CIRC | PSIZE=01<<10 | TCIE
            b.streams[0].write("DMA2", &sys, 0, 0x0000, b.streams[0].cr | 1, 56 + 0, false);
            let _t = sys.take_pending_dma_transfer(0).expect("staged");
            sys.mark_dma_completed(8, true);
            assert!(
                !sys.dma_check_completion(8),
                "ADC DR seat {par:#010x} must pace on staged samples (no TCIF yet)"
            );
            for _ in 0..4 { crate::system::adc_stage_dma(0x800); }
            let _t = sys.take_pending_dma_transfer(0).expect("requeued");
            sys.mark_dma_completed(8, true);
            assert!(
                sys.dma_check_completion(8),
                "ADC DR seat {par:#010x} completes once staged samples fill the buffer"
            );
        }
    }

    // TCIE pends at terminal count, never at EN. An EN-time pend made
    // BF's spiIrqHandler run twice per SPI DMA exchange (once at
    // stream enable, once at completion): the first run advanced/
    // freed the segment list, the second dereferenced curSegment==0
    // (BUS_SPI_FREE) through the boot alias and blx'd into the vector
    // table (BMI270 gyro read hang, faultwatch-proven). Silicon sets
    // TCIF and pends only when the transfer completes.
    #[test]
    fn en_write_with_tcie_does_not_pend_until_completion() {
        let (sys, mut d) = stream("DMA2");
        let b = d.as_any_mut().downcast_mut::<Dma>().unwrap();
        sys.p.nvic.borrow_mut().clear_pending(56);
        b.streams[0].par = 0x4001_300C; // SPI1_DR (not ADC: no pacing gate)
        b.streams[0].m0ar = 0x2000_0000;
        b.streams[0].ndtr = 4;
        b.streams[0].cr = (1 << 10) | (1 << 4); // PSIZE=01 | TCIE (F4 CR bit4)
        b.streams[0].write("DMA2", &sys, 0, 0x0000, b.streams[0].cr | 1, 56, false);
        assert!(!sys.p.nvic.borrow().irq_pending(56), "EN write must not pend the TCIE IRQ");
        let _t = sys.take_pending_dma_transfer(0).expect("transfer staged at EN");
        sys.mark_dma_completed(8, true); // DMA2 stream0 global slot 8
        assert!(sys.p.nvic.borrow().irq_pending(56), "completion pends the TCIE IRQ");
        sys.p.nvic.borrow_mut().clear_pending(56);
        // Consume the process-global completion latch so later tests
        // reading DMA2's LISR don't inherit this slot's TCIF.
        let _ = sys.dma_check_completion(8);
    }

    // EN=1 rewrite while already enabled must not re-stage: silicon
    // treats it as a no-op (NDTR not reloaded, no restart). Crazyflie
    // cf2's I2C1 RX stream hit this via the i2c driver's EV-ISR
    // DMA_Cmd(ENABLE) workaround — the duplicate staging made the JS
    // driver service the transfer twice, and the second write landed
    // on the caller's dead stack frame (sensorsInit pop fault).
    #[test]
    fn en_rewrite_while_enabled_does_not_restage() {
        let (sys, mut d) = stream("DMA2");
        let b = d.as_any_mut().downcast_mut::<Dma>().unwrap();
        b.streams[0].par = 0x4001_300C; // SPI1_DR
        b.streams[0].m0ar = 0x2000_3000;
        b.streams[0].ndtr = 2;
        b.streams[0].cr = 1 << 10; // PSIZE=01, TCIE off at the edge
        let n0 = sys.pending_dma_count();
        sys.p.nvic.borrow_mut().clear_pending(56);
        b.streams[0].write("DMA2", &sys, 0, 0x0000, b.streams[0].cr | 1, 56, false);
        assert_eq!(sys.pending_dma_count(), n0 + 1, "EN edge stages");
        // Workaround + ITConfig shape: DMA_ITConfig(TCIE) and
        // DMA_Cmd(ENABLE) rewrites CR with EN still set. Neither may
        // re-stage, but the TCIE bit must re-arm the intr-info latch
        // (silicon TIE bits are live) or TC never pends.
        b.streams[0].write("DMA2", &sys, 0, 0x0000, b.streams[0].cr | (1 << 4), 56, false);
        assert_eq!(sys.pending_dma_count(), n0 + 1, "EN=1 rewrite must not re-stage");
        let t = sys.take_pending_dma_transfer(0).expect("staged at edge");
        assert_eq!(t.dst, 0x2000_3000);
        sys.mark_dma_completed(8, true); // DMA2 stream0 global slot 8
        assert!(sys.p.nvic.borrow().irq_pending(56), "TCIE armed by the EN=1 rewrite pends at TC");
        sys.p.nvic.borrow_mut().clear_pending(56);
        let _ = sys.dma_check_completion(8);
        assert_eq!(sys.pending_dma_count(), n0, "queue drained");
        // Disable, reprogram, re-enable: the new edge stages again.
        b.streams[0].write("DMA2", &sys, 0, 0x0000, b.streams[0].cr & !1, 56, false);
        b.streams[0].m0ar = 0x2000_4000;
        b.streams[0].write("DMA2", &sys, 0, 0x0000, b.streams[0].cr | 1, 56, false);
        assert_eq!(sys.pending_dma_count(), n0 + 1, "re-enable edge stages again");
        let t2 = sys.take_pending_dma_transfer(0).expect("re-staged");
        assert_eq!(t2.dst, 0x2000_4000);
        sys.mark_dma_completed(8, true);
        let _ = sys.dma_check_completion(8);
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
        assert_ne!(b.streams[0].status & DMA_TEIF, 0, "TEIF on DBM+direct");
        assert_eq!(sys.pending_dma_count(), n0, "stalled: nothing queued");
    }

    // Silicon LISR/HISR layout (RM0090/SVD): within-field FEIF+0,
    // TEIF+3, HTIF+4, TCIF+5; field bases [0, 6, 16, 22] for streams
    // 0-3 (LISR) and 4-7 (HISR). Regression pin for PX4/NuttX: its
    // SDIO completion waits on DMA2S6 TCIF at HISR bit21 — the old
    // contiguous i*6 packing latched it at bit16 (the FEIF6 seat),
    // so every SDIO transfer timed out in the guest.
    #[test]
    fn lisr_hisr_silicon_field_layout() {
        let (_sys, mut d) = stream("DMA2");
        let b = d.as_any_mut().downcast_mut::<Dma>().unwrap();
        // Drain any stale completion latch left in the process-global
        // DMA_COMPLETED slots by earlier tests (the LISR/HISR read
        // path latches TCIF|HTIF from it), then set fields directly.
        let _ = b.read(&_sys, 0x00);
        let _ = b.read(&_sys, 0x04);
        b.streams[0].status = DMA_TCIF; // LISR bit5
        b.streams[2].status = DMA_TCIF | DMA_HTIF; // LISR bits21,20
        b.streams[3].status = DMA_TCIF; // LISR bit27
        b.streams[6].status = DMA_TCIF | DMA_HTIF; // HISR bits21,20
        b.streams[7].status = DMA_TCIF; // HISR bit27
        assert_eq!(b.read(&_sys, 0x00), (1 << 5) | (1 << 21) | (1 << 20) | (1 << 27),
            "LISR fields at silicon bases");
        assert_eq!(b.read(&_sys, 0x04), (1 << 21) | (1 << 20) | (1 << 27),
            "HISR fields at silicon bases (TCIF6=bit21)");
        // IFCR w1c at the silicon positions clears exactly that flag.
        b.write(&_sys, 0x0C, 1 << 21); // HIFCR TCIF6
        assert_eq!(b.read(&_sys, 0x04), (1 << 20) | (1 << 27),
            "HIFCR bit21 clears TCIF6 only");
        b.write(&_sys, 0x08, 1 << 21); // LIFCR TCIF2
        assert_eq!(b.read(&_sys, 0x00), (1 << 5) | (1 << 20) | (1 << 27),
            "LIFCR bit21 clears TCIF2 only");
    }

    // Silicon stream IRQ seats (F407 SVD): DMA1S7=47 (not 18),
    // DMA2S5/6/7 = 68/69/70 (not 61/62/63 — those are ETH/ETH_WKUP).
    // Regression pin for PX4/NuttX SDIO: guest enables IRQ69 for
    // DMA2S6 completion; the old 56+6=62 pend was never delivered.
    #[test]
    fn stream_irq_silicon_seats() {
        let (_s1, mut d1) = stream("DMA1");
        let b1 = d1.as_any_mut().downcast_mut::<Dma>().unwrap();
        let want1: Vec<i32> = (0..8).map(|s| b1.stream_irq(s)).collect();
        assert_eq!(want1, vec![11, 12, 13, 14, 15, 16, 17, 47], "DMA1 seats");
        let (sys, mut d) = stream("DMA2");
        let b = d.as_any_mut().downcast_mut::<Dma>().unwrap();
        let want2: Vec<i32> = (0..8).map(|s| b.stream_irq(s)).collect();
        assert_eq!(want2, vec![56, 57, 58, 59, 60, 68, 69, 70], "DMA2 seats");
        // Behavioral: DMA2S6 TCIE completion pends IRQ69, never 62.
        b.streams[6].par = 0x4001_2C80; // SDIO FIFO (PX4 shape)
        b.streams[6].m0ar = 0x2000_4640;
        b.streams[6].ndtr = 512;
        b.streams[6].fcr = 0;
        b.streams[6].write("DMA2", &sys, 6, 0x0000, (1 << 4) | 1, b.stream_irq(6), false);
        let _ = sys.take_pending_dma_transfer(14);
        sys.p.nvic.borrow_mut().clear_pending(69);
        sys.mark_dma_completed(14, true);
        b.flip_stream_target(&sys, 14);
        assert!(sys.p.nvic.borrow().irq_pending(69), "DMA2S6 TC pends IRQ69");
        assert!(!sys.p.nvic.borrow().irq_pending(62), "DMA2S6 never pends IRQ62 (ETH_WKUP)");
    }

    // SDIO-FIFO DMA gate (PX4 lost wakeup): a transfer aimed at the
    // SDIO FIFO port stages into the deferred queue while the DPSM is
    // idle (guest dmastart precedes its data CMD on silicon — the DMA
    // waits for SDIO requests). The system tick releases it once a
    // data CMD arms the phase; non-SDIO DMA is never gated.
    #[test]
    fn sdio_fifo_dma_deferred_until_data_armed() {
        use crate::system::{DmaDir, DmaTransfer};
        crate::system::set_sdio_data_active(false);
        let sys = test_dummy_system();
        let sdio_xfer = DmaTransfer {
            direction: DmaDir::Read, stream_idx: 14, dma_name: "DMA2".to_string(),
            src: 0x4001_2C80, dst: 0x2000_4640, size: 512,
            peri_addr: 0x4001_2C80, peripheral: true, pinc: false, p_size: 4, d_size: 0, pack_mode: 0,
            src_stride: 0, dst_stride: 0, strided_flags: 0, endian_mask: 0, endian_width: 0,
            exch_mode: 0, src_burst: 0, dst_burst: 0, sao: 0, dao: 0, brsao: 0, brdao: 0,
            block_src: 0, nblocks: 0, sinc: false, dinc: false,
            src_secure: true, dst_secure: true, privileged: true,
        };
        sys.queue_dma_transfer(sdio_xfer);
        assert_eq!(sys.pending_dma_count(), 0, "SDIO FIFO DMA deferred while DPSM idle");
        sys.tick();
        assert_eq!(sys.pending_dma_count(), 0, "still deferred after a tick with DPSM idle");
        // CMD arm publishes the mirror (pinned in sdio.rs); tick releases.
        crate::system::set_sdio_data_active(true);
        sys.tick();
        assert_eq!(sys.pending_dma_count(), 1, "deferred SDIO DMA released at tick after CMD arm");
        let t = sys.take_pending_dma_transfer(0).expect("released transfer");
        assert_eq!(t.peri_addr, 0x4001_2C80);
        // Non-SDIO DMA stages immediately even with the mirror clear.
        crate::system::set_sdio_data_active(false);
        sys.queue_dma_transfer(DmaTransfer {
            direction: DmaDir::Read, stream_idx: 14, dma_name: "DMA2".to_string(),
            src: 0x4001_1004, dst: 0x2000_4640, size: 8,
            peri_addr: 0x4001_1004, peripheral: true, pinc: false, p_size: 4, d_size: 0, pack_mode: 0,
            src_stride: 0, dst_stride: 0, strided_flags: 0, endian_mask: 0, endian_width: 0,
            exch_mode: 0, src_burst: 0, dst_burst: 0, sao: 0, dao: 0, brsao: 0, brdao: 0,
            block_src: 0, nblocks: 0, sinc: false, dinc: false,
            src_secure: true, dst_secure: true, privileged: true,
        });
        assert_eq!(sys.pending_dma_count(), 1, "non-SDIO DMA stages immediately");
        let _ = sys.take_pending_dma_transfer(0);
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

    // F0/G0 grouped seats (SVD-parsed table): ch1+2 TC pends vectors
    // 9/10 — never the F4 stream seats 11/12. Fail-pre: without
    // set_f1_seats this pends 12 (the stream formula).
    #[test]
    fn f1_grouped_seats_pend_svd_vectors() {
        let (sys, mut d) = f1_dma();
        d.as_any_mut().downcast_mut::<Dma>().unwrap()
            .set_f1_seats([9, 10, 10, 11, 11, 11, 11, 11]);
        let dm = d.as_any_mut().downcast_mut::<Dma>().unwrap();
        assert_eq!(dm.f1_seats(), Some([9, 10, 10, 11, 11, 11, 11, 11]));
        assert_eq!(dm.stream_irq(0), 9, "CH1 seat");
        assert_eq!(dm.stream_irq(1), 10, "CH2 seat (grouped)");
        assert_eq!(dm.stream_irq(3), 11, "CH4 seat (grouped)");
        // Behavioral: complete a CH2 MEM2MEM transfer; TCIE pends 10.
        sys.p.nvic.borrow_mut().clear_pending(10);
        sys.p.nvic.borrow_mut().clear_pending(12);
        // ch2 (idx1): CCR@0x1C, CNDTR@0x20, CPAR@0x24, CMAR@0x28.
        d.write(&sys, 0x24, 0x2000_0100);
        d.write(&sys, 0x28, 0x2000_0200);
        d.write(&sys, 0x20, 16);
        let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | (1 << 1) | 1;
        d.write(&sys, 0x1C, ccr);
        let _ = sys.take_pending_dma_transfer(0);
        sys.mark_dma_completed(1, true);
        d.as_any_mut().downcast_mut::<Dma>().unwrap().flip_stream_target(&sys, 1);
        assert!(sys.p.nvic.borrow().irq_pending(10), "CH2 TC pends grouped IRQ10");
        assert!(!sys.p.nvic.borrow().irq_pending(12), "CH2 never pends F4-seat IRQ12");
        sys.p.nvic.borrow_mut().clear_pending(10);
        // Drain the global completion atomic for slot 1 (ISR read
        // latches it) — leaving it set poisons the next test's ISR.
        let _ = d.read(&sys, 0x00);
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

    // F4 stream state is LIVE until TC (silicon): NDTR reads the
    // programmed count pre-TC and EN stays set until terminal
    // count, where non-CIRC settles NDTR=0 + EN clear. The old
    // EN-time zeroing/clearing made NDTR/EN pollers see an instant
    // false completion (Pybricks prime btstack H4 RX stall:
    // HCI_Reset replies landed in the buffer but every poll read
    // "already done" on stale contents). Fails pre-fix on both
    // pre-TC asserts.
    #[test]
    fn f4_ndtr_and_en_live_until_tc() {
        let (sys, mut d) = stream("DMA1");
        d.write(&sys, 0x18, 0x4001_3804); // PAR (USART1 DR)
        d.write(&sys, 0x1C, 0x2000_0200); // M0AR
        d.write(&sys, 0x14, 8);           // NDTR
        let cr = (1 << 4) | 1;            // TCIE | EN (DIR=Read, non-CIRC)
        d.write(&sys, 0x10, cr);
        assert_eq!(d.read(&sys, 0x14), 8, "NDTR live readback pre-TC");
        assert_eq!(d.read(&sys, 0x10) & 1, 1, "EN stays set pre-TC");
        assert_eq!(d.read(&sys, 0x10) & 1, 1, "EN stays set on repeated CR reads pre-TC");
        assert_eq!(d.read(&sys, 0x14), 8, "NDTR still live on repeated reads pre-TC");
        let _t = sys.take_pending_dma_transfer(0).expect("staged");
        sys.mark_dma_completed(0, true);
        d.as_any_mut().downcast_mut::<Dma>().unwrap().flip_stream_target(&sys, 0);
        assert_eq!(d.read(&sys, 0x14), 0, "non-CIRC NDTR=0 at TC");
        assert_eq!(d.read(&sys, 0x10) & 1, 0, "non-CIRC EN clears at TC");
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
        // Silicon: TCIE pends at terminal count, not at EN (the EN-time
        // pend this asserted before was the BF spiIrqHandler double-run
        // defect — see en_write_with_tcie_does_not_pend_until_completion).
        assert!(!sys.p.nvic.borrow().irq_pending(60), "EN does not pend DMA2 ch5 IRQ60");
        sys.mark_dma_completed(12, true);
        assert!(sys.p.nvic.borrow().irq_pending(60), "TC pends DMA2 ch5 IRQ60");
        sys.p.nvic.borrow_mut().clear_pending(60);
        let _ = sys.dma_check_completion(12);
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

    // WB0 single controller ("DMA", stm32wb09/wb05.svd @0x48700000,
    // 8 F1 channels, ONE shared vector DMA=17): seated MEM2MEM TC
    // pends IRQ17 and settles (EN clear, CNDTR=0); CIRC on ch2
    // reloads + requeues. Fail-pre: stream_irq panics on "DMA" at EN.
    #[test]
    fn wb0_dma_seated_irq17_tc_settle_and_circ() {
        let sys = test_dummy_system();
        let mut d = Dma::new("DMA").unwrap();
        {
            let dm = d.as_any_mut().downcast_mut::<Dma>().unwrap();
            dm.set_f1_layout(true);
            dm.set_f1_seats([17; 8]);
            assert_eq!(dm.stream_irq(0), 17, "WB0 ch1 seat = shared DMA vector");
            assert_eq!(dm.stream_irq(7), 17, "WB0 ch8 seat = shared DMA vector");
        }
        sys.p.nvic.borrow_mut().clear_pending(17);
        // ch1 MEM2MEM (CCR@0x08 CNDTR@0x0C CPAR@0x10 CMAR@0x14).
        d.write(&sys, 0x10, 0x2000_0100);
        d.write(&sys, 0x14, 0x2000_0200);
        d.write(&sys, 0x0C, 16);
        let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | (1 << 1) | 1;
        d.write(&sys, 0x08, ccr);
        let t = sys.take_pending_dma_transfer(0).expect("WB0 ch1 staged at EN");
        assert_eq!(t.direction, crate::system::DmaDir::MemCopy);
        assert_eq!((t.dma_name.as_str(), t.stream_idx), ("DMA", 0), "WB0 global slot 0");
        assert_eq!((t.src, t.dst, t.size), (0x2000_0100, 0x2000_0200, 64));
        sys.mark_dma_completed(0, true);
        d.as_any_mut().downcast_mut::<Dma>().unwrap().flip_stream_target(&sys, 0);
        assert!(sys.p.nvic.borrow().irq_pending(17), "WB0 TC pends shared IRQ17");
        assert_eq!(d.read(&sys, 0x0C), 0, "WB0 non-CIRC CNDTR=0 at TC");
        assert_eq!(d.read(&sys, 0x08) & 1, 0, "WB0 EN cleared at TC (slot-0 owner settle)");
        assert_eq!(d.read(&sys, 0x00) & 0xF, 0x7, "WB0 ISR ch1 = GIF|TCIF|HTIF");
        sys.p.nvic.borrow_mut().clear_pending(17);
        // ch2 CIRC (CCR@0x1C CNDTR@0x20 CPAR@0x24 CMAR@0x28): reload +
        // auto-requeue with no guest rewrite.
        d.write(&sys, 0x24, 0x2000_0100);
        d.write(&sys, 0x28, 0x2000_0200);
        d.write(&sys, 0x20, 8);
        let ccr2 = (1 << 14) | (1 << 5) | (2 << 10) | (2 << 8) | (1 << 1) | 1;
        d.write(&sys, 0x1C, ccr2); // MEM2MEM|CIRC|32b|TCIE|EN
        let t2a = sys.take_pending_dma_transfer(0).expect("WB0 ch2 staged at EN");
        assert_eq!(t2a.stream_idx, 1, "WB0 ch2 global slot 1");
        sys.mark_dma_completed(1, true);
        d.as_any_mut().downcast_mut::<Dma>().unwrap().flip_stream_target(&sys, 1);
        assert!(sys.p.nvic.borrow().irq_pending(17), "WB0 CIRC TC pends IRQ17");
        assert_eq!(d.read(&sys, 0x20), 8, "WB0 CIRC CNDTR reloads at TC");
        assert_eq!(d.read(&sys, 0x1C) & 1, 1, "WB0 CIRC keeps EN set");
        assert_eq!(sys.pending_dma_count(), 1, "WB0 CIRC auto-requeues at TC");
        let _t2 = sys.take_pending_dma_transfer(0).expect("WB0 CIRC requeued stage");
        sys.p.nvic.borrow_mut().clear_pending(17);
        let _ = d.read(&sys, 0x00); // drain slot-1 completion latch
    }

    // Unseated "DMA" (no SVD seat table parsed): EN must degrade
    // fault-free — transfer still stages/completes, no IRQ pends
    // (seat -1 = none), settle still runs. Fail-pre: panic at EN.
    #[test]
    fn wb0_dma_unseated_en_degrades_without_panic() {
        let sys = test_dummy_system();
        let mut d = Dma::new("DMA").unwrap();
        d.as_any_mut().downcast_mut::<Dma>().unwrap().set_f1_layout(true);
        sys.p.nvic.borrow_mut().clear_pending(17);
        d.write(&sys, 0x10, 0x2000_0100);
        d.write(&sys, 0x14, 0x2000_0200);
        d.write(&sys, 0x0C, 4);
        let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 1) | 1;
        d.write(&sys, 0x08, ccr); // must not panic on the unseated seat lookup
        let t = sys.take_pending_dma_transfer(0).expect("unseated WB0 still stages");
        assert_eq!((t.src, t.dst, t.size), (0x2000_0100, 0x2000_0200, 16));
        sys.mark_dma_completed(0, true);
        d.as_any_mut().downcast_mut::<Dma>().unwrap().flip_stream_target(&sys, 0);
        assert!(!sys.p.nvic.borrow().irq_pending(17), "unseated seat pends nothing");
        assert_eq!(d.read(&sys, 0x0C), 0, "unseated settle: CNDTR=0 at TC");
        assert_eq!(d.read(&sys, 0x00) & 0xF, 0x7, "unseated ISR flags still latch");
    }
}
