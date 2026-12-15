//! Alif Ensemble CSI (camera capture) — AE3 stand-in maps only.
//!
//! Register law censused from the HP firmware (`alif_csi_config` /
//! `alif_csi_snapshot` / `alif_csi_abort` / `CAM_IRQHandler` @0x8009ca34,
//! llvm-objdump of firmware_M55_HP.elf; .pw-scratch/ae3cam/REPORT.md):
//! base 0x49030000 (the ops-init literal at [csi+0x7c]), IRQ 345
//! (snapshot enables it by direct NVIC stores: ICPR/ISER word10 bit25,
//! IPR byte 0x159 = priority 10; vector-table entry 16+345 =
//! CAM_IRQHandler).
//!
//! - +0x00 CR: guest sequences 0 -> 0x100 -> 0x1011 to start (snapshot
//!   cold path + IRQ handler re-arm); bit0 = enable/start. Abort writes
//!   0/0x100/0 and polls CR bit2 (busy) with a 200 ms timeout — this
//!   model completes the frame synchronously at the start write, so
//!   the stored CR never reads busy (documented simplification: the
//!   poll sees the post-frame state, which is what silicon shows once
//!   the frame lands).
//! - +0x04 IRQ status: bit0 = frame done (the only bit this model
//!   sets in healthy capture). Bits 4..6 take CAM_IRQHandler's
//!   ca68 path (mask 0x70: peek-free acquire, mark the filling
//!   buffer [slot+4]|=8); at frame-done a marked slot is cleared
//!   and RE-FILLED without release or callback (the discard
//!   path), so raising bits 4..6 during a healthy snapshot fill
//!   makes snapshot's ready-peek wait hang forever (ae3cam2
//!   probe1 experiment: stat 0x10/0x20/0x41 entries, ready empty,
//!   WALLCAP). Healthy silicon capture therefore does not raise
//!   bits 4..6 during the fill (error/watermark class on the
//!   discard path); the model likewise leaves them clear.
//!   W1C: the handler writes back the masked status it handled
//!   and snapshot cold-start writes 0x110071 to clear.
//! - +0x08 IRQ enable: snapshot ORs 0x110071, abort clears it. The
//!   frame-done pend is gated on enable bit0 set at trigger time.
//! - +0x10/+0x14 config (alif_csi_config fields, burst code in +0x14
//!   low bits): stored readback.
//! - +0x28 frame size: low 14 bits = bytes per line (guest stores
//!   width*src_bpp there), bits 16..27 = lines-1.
//! - +0x2c stored (config writes 9).
//! - +0x30 DMA destination: the guest transform-encodes the fb data
//!   pointer (0x02xxxxxx window -> 0x508xxxxx, low window ->
//!   0x5xxxxxxx, otherwise verbatim). `guest_addr` reverses it
//!   (the 0x508xxxxx band decodes to the 0x02 window — the guest
//!   fb arena form; see the fn doc on the residual overlap).
//!
//! Frame source: host-fed bytes via `csi_feed_frame` (system.rs,
//! dcmi_feed_frame pattern), tiled/truncated to the programmed frame
//! size; without a feed, a deterministic gradient is generated. The
//! fill itself stages as a guest-RAM job on the system (a peripheral
//! cannot write RAM) and the memory owner drains it in
//! `service_sync_dma` (CAM_IRQHandler's first CR store drains before
//! its queue ops, preserving the silicon order).
//!
//! Completion pacing (proven necessary, probe9/10): a CR start does
//! NOT complete instantly. The handler re-arms the CSI for the next
//! buffer inside CAM_IRQHandler; completing that re-armed capture
//! synchronously lets a second handler entry mutate the guest's
//! framebuffer queues before snapshot's acquire loop pops the ready
//! head (it then returns a never-filled slot). On silicon the
//! re-armed frame lands a frame period later. The model therefore
//! completes a start FRAME_DELAY_TICKS peripheral ticks later
//! (DCMI pixel-pacing precedent); a CR write clearing bit0 cancels a
//! pending capture (alif_csi_abort's 0/0x100/0 sequence).

use crate::system::System;
use super::Peripheral;

pub const ALIF_CSI_BASE: u32 = 0x4903_0000;
pub const ALIF_CSI_IRQ: i32 = 345;

/// Memory-owner view for CSI frame fills (FlatMemory in runs, a host
/// buffer in tests) — AlifUsbMem shape.
pub trait CsiMem {
    fn write(&mut self, addr: u32, data: &[u8]) -> bool;
}

/// One staged frame fill for the memory owner to drain.
#[derive(Clone, Debug)]
pub struct CsiFrameJob {
    pub dest: u32,
    pub data: Vec<u8>,
}

/// Reverse the guest's DMA-destination encoding (snapshot cold path +
/// CAM_IRQHandler next-buffer programming, both identical):
/// fbptr in [0x02000000, 0x02200000) -> (fbptr & 0xffffff) + 0x50800000;
/// fbptr < 0x02000000 -> (fbptr & 0xffffff) + 0x50000000; else verbatim.
/// The 0x50800000..0x51000000 band nominally overlaps the second form
/// (fbptr 0x00800000..0x00ffffff); the guest fb arena lives in the
/// 0x02 window, so the band decodes there.
pub fn guest_addr(dest: u32) -> u32 {
    if (0x5080_0000..0x50a0_0000).contains(&dest) {
        // 0x02-window form: dest = 0x50800000 + (fbptr - 0x02000000),
        // fbptr within the guest's 2 MB window check.
        (dest - 0x5080_0000) + 0x0200_0000
    } else if (0x5000_0000..0x5200_0000).contains(&dest) {
        dest - 0x5000_0000
    } else {
        dest
    }
}

/// Peripheral ticks between a CR start and frame completion
/// (frame-period pacing; see the module doc on why instant
/// completion breaks the guest's queue sequencing).
const FRAME_DELAY_TICKS: u64 = 10;

pub struct AlifCsi {
    regs: Vec<u32>,
    status: u32,
    ticks: u64,
    pending: Option<(u64, CsiFrameJob)>,
}

impl AlifCsi {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "ALIF_CSI" {
            Some(Box::new(Self { regs: vec![0; 0x400], status: 0, ticks: 0, pending: None }))
        } else {
            None
        }
    }

    /// Programmed frame length in bytes from +0x28 (bytes/line low14,
    /// lines-1 at bits 16..).
    fn frame_len(&self) -> usize {
        let size = self.regs[0x28 >> 2];
        let bpl = (size & 0x3FFF) as usize;
        let lines = (((size >> 16) & 0xFFF) + 1) as usize;
        bpl * lines
    }

    fn start_capture(&mut self) {
        let len = self.frame_len();
        if len == 0 {
            return;
        }
        let dest = guest_addr(self.regs[0x30 >> 2]);
        let data = match crate::system::csi_frame() {
            Some(fed) if !fed.is_empty() => {
                fed.iter().cycle().take(len).copied().collect()
            }
            _ => (0..len / 2)
                .flat_map(|p| (p as u16).to_le_bytes())
                .take(len)
                .collect(),
        };
        self.pending = Some((self.ticks + FRAME_DELAY_TICKS, CsiFrameJob { dest, data }));
    }

    fn complete_pending(&mut self, sys: &System) {
        if let Some((_, job)) = self.pending.take() {
            crate::system::queue_csi_frame_job(job);
            self.status |= 1; // frame done
            if self.regs[0x08 >> 2] & 1 != 0 {
                sys.p.nvic.borrow_mut().set_intr_pending(ALIF_CSI_IRQ);
            }
        }
    }
}

impl Peripheral for AlifCsi {
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset & !3 {
            0x00 => self.regs[0],
            0x04 => self.status,
            _ => self.regs[((offset & !3) >> 2) as usize % 0x400],
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset & !3 {
            0x00 => {
                self.regs[0] = value;
                if value & 1 != 0 {
                    self.start_capture();
                } else {
                    // Abort law: clearing CR cancels an in-flight capture.
                    self.pending = None;
                }
            }
            // W1C status clear (handler writeback / snapshot 0x110071).
            0x04 => self.status &= !value,
            _ => self.regs[((offset & !3) >> 2) as usize % 0x400] = value,
        }
    }

    fn tick(&mut self, sys: &System) {
        self.ticks += 1;
        if let Some((at, _)) = &self.pending {
            if self.ticks >= *at {
                self.complete_pending(sys);
            }
        }
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    #[test]
    fn csi_guest_addr_reverses_guest_encoding() {
        // 0x02-window fbptr -> 0x508xxxxx encoding -> back.
        assert_eq!(guest_addr(0x5080_0100), 0x0200_0100);
        assert_eq!(guest_addr(0x509f_ffff), 0x021f_ffff);
        // Low-window fbptr -> 0x5xxxxxxx encoding -> back.
        assert_eq!(guest_addr(0x5000_0100), 0x0000_0100);
        assert_eq!(guest_addr(0x51ff_ffff), 0x01ff_ffff);
        // Verbatim forms pass through.
        assert_eq!(guest_addr(0x2003_c000), 0x2003_c000);
        assert_eq!(guest_addr(0x0800_1000), 0x0800_1000);
    }

    #[test]
    fn csi_start_stages_fill_sets_frame_done_and_pends_irq345() {
        // Census sequence (snapshot cold path): EN |= 0x110071,
        // +0x28 = (lines-1)<<16 | bytes-per-line, +0x30 = encoded
        // dest, CR = 0 -> 0x100 -> 0x1011. Only bit0-starts trigger.
        let sys = test_dummy_system();
        crate::system::csi_clear();
        crate::system::csi_feed_frame(&[0x00, 0xF8]); // one red RGB565 px
        let mut csi = AlifCsi::new("ALIF_CSI").unwrap();
        csi.write(&sys, 0x08, 0x110071);
        csi.write(&sys, 0x28, (239 << 16) | 640); // 320x240 RGB565
        csi.write(&sys, 0x30, 0x5080_0100); // encodes fbptr 0x02000100
        csi.write(&sys, 0x00, 0);
        csi.write(&sys, 0x00, 0x100); // reset pulse: no capture
        assert_eq!(csi.read(&sys, 0x04), 0, "no frame done on pulse");
        assert!(crate::system::take_csi_frame_jobs_all().is_empty());
        csi.write(&sys, 0x00, 0x1011); // start
        assert_eq!(csi.read(&sys, 0x04) & 1, 0, "paced: not done at start write");
        assert!(crate::system::take_csi_frame_jobs_all().is_empty(), "paced: no job yet");
        for _ in 0..FRAME_DELAY_TICKS {
            csi.tick(&sys);
        }
        assert_eq!(csi.read(&sys, 0x04) & 1, 1, "frame-done status set after frame period");
        assert!(sys.p.nvic.borrow().irq_pending(ALIF_CSI_IRQ), "IRQ345 pended");
        let jobs = crate::system::take_csi_frame_jobs_all();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].dest, 0x0200_0100, "dest decoded to guest form");
        assert_eq!(jobs[0].data.len(), 640 * 240, "full frame staged");
        assert_eq!(&jobs[0].data[..4], &[0x00, 0xF8, 0x00, 0xF8], "fed pattern tiled");
        // Handler-style W1C writeback clears the done bit.
        csi.write(&sys, 0x04, 1);
        assert_eq!(csi.read(&sys, 0x04) & 1, 0, "W1C cleared frame-done");
        // Snapshot cold-start style clear of the whole enable mask.
        csi.write(&sys, 0x00, 0x1011);
        for _ in 0..FRAME_DELAY_TICKS {
            csi.tick(&sys);
        }
        assert_eq!(csi.read(&sys, 0x04) & 1, 1);
        csi.write(&sys, 0x04, 0x110071);
        assert_eq!(csi.read(&sys, 0x04), 0, "cold-start clear");
        let _ = crate::system::take_csi_frame_jobs_all();
        crate::system::csi_clear();
    }

    #[test]
    fn csi_healthy_fill_sets_only_frame_done_bit0() {
        // Census (CAM_IRQHandler @0x8009ca34, ae3cam2 probe1
        // experiment): bits 4..6 take the ca68 marking path; a
        // marked slot at frame-done is cleared and re-filled
        // WITHOUT release/callback, so snapshot's ready-peek
        // wait can never complete. Healthy capture therefore
        // raises only bit0. This pin locks that status sequence:
        // bits 4..6 stay clear for the whole fill, bit0 lands at
        // completion, and W1C of the handled mask clears it.
        let sys = test_dummy_system();
        crate::system::csi_clear();
        let mut csi = AlifCsi::new("ALIF_CSI").unwrap();
        csi.write(&sys, 0x08, 0x110071);
        csi.write(&sys, 0x28, (199 << 16) | 320);
        csi.write(&sys, 0x30, 0x2000_1000);
        sys.p.nvic.borrow_mut().clear_pending(ALIF_CSI_IRQ);
        csi.write(&sys, 0x00, 0x1011); // start
        for t in 1..FRAME_DELAY_TICKS {
            csi.tick(&sys);
            assert_eq!(csi.read(&sys, 0x04), 0, "no status bits during fill (tick {t})");
            assert!(!sys.p.nvic.borrow().irq_pending(ALIF_CSI_IRQ), "no pend during fill (tick {t})");
        }
        csi.tick(&sys);
        assert_eq!(csi.read(&sys, 0x04), 1, "only frame-done at completion");
        assert!(sys.p.nvic.borrow().irq_pending(ALIF_CSI_IRQ), "frame-done pended IRQ345");
        let jobs = crate::system::take_csi_frame_jobs_all();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].dest, 0x2000_1000, "verbatim dest");
        // Handler W1C writeback of the handled frame-done mask.
        csi.write(&sys, 0x04, 1);
        assert_eq!(csi.read(&sys, 0x04), 0, "W1C cleared frame-done");
        crate::system::csi_clear();
    }

    #[test]
    fn csi_no_pend_when_enable_bit0_clear() {
        let sys = test_dummy_system();
        crate::system::csi_clear();
        let mut csi = AlifCsi::new("ALIF_CSI").unwrap();
        csi.write(&sys, 0x08, 0x110070); // all but bit0
        csi.write(&sys, 0x28, (119 << 16) | 320);
        csi.write(&sys, 0x30, 0x2000_1000);
        sys.p.nvic.borrow_mut().clear_pending(ALIF_CSI_IRQ);
        csi.write(&sys, 0x00, 0x1011);
        // Abort law: CR=0/0x100/0 cancels the pending capture outright.
        csi.write(&sys, 0x00, 0);
        csi.write(&sys, 0x00, 0x100);
        csi.write(&sys, 0x00, 0);
        for _ in 0..FRAME_DELAY_TICKS {
            csi.tick(&sys);
        }
        assert_eq!(csi.read(&sys, 0x04) & 1, 0, "aborted capture never completes");
        assert!(crate::system::take_csi_frame_jobs_all().is_empty());
        csi.write(&sys, 0x00, 0x1011);
        for _ in 0..FRAME_DELAY_TICKS {
            csi.tick(&sys);
        }
        assert_eq!(csi.read(&sys, 0x04) & 1, 1, "status still latches");
        assert!(!sys.p.nvic.borrow().irq_pending(ALIF_CSI_IRQ), "no pend while disabled");
        let jobs = crate::system::take_csi_frame_jobs_all();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].dest, 0x2000_1000, "verbatim dest");
        crate::system::csi_clear();
    }
}
