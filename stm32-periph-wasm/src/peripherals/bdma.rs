//! BDMA (backup-domain DMA) — STM32H7xx.
//!
//! Register file per the STM32H743 SVD (`site/vendor/stm32h743.svd`,
//! peripheral `BDMA` @0x58025400): ISR @+0x00, IFCR @+0x04, then 8
//! channels at a 0x14 stride from +0x08 (CCR, CNDTR, CPAR, CM0AR,
//! CM1AR) — the F1 channel map (dma.rs `f1_layout`) plus a CM1AR
//! double-buffer word and per-channel IRQ lines 129..136
//! (BDMA_CH0..CH7 in the SVD). BDMA is its OWN model (not the F4/F1
//! `Dma` type): per-channel IRQs and the 32+ch completion slots keep
//! it out of the DMA1/DMA2 stream index space, and its completion
//! side effects (CIRC reload, DBM target flip, EN clear) run in its
//! own ISR-read latch instead of the system.rs flip fan-out.
//!
//! Datapath: identical contract to dma.rs F1 channels. An EN write
//! stages one `DmaTransfer` (dma_name "BDMA", stream_idx 32+ch):
//! MEM2MEM -> MemCopy non-peripheral (core drains synchronously after
//! the EN store); DIR=0 -> peripheral-to-memory Read; DIR=1 ->
//! memory-to-peripheral Write (both serviced by the JS `wProcessDma`
//! via dma_periph_read/write with pinc= PINC, p_size=PSIZE bytes).
//! Size = CNDTR x max(PSIZE, MSIZE) bytes (the F1 rule). Completion
//! flags latch on ISR read (TCIF|HTIF), EN/CNDTR settle there:
//! CIRC reloads CNDTR from the EN-time value and stays enabled, DBM
//! flips the memory target (CT reads the latch), otherwise CNDTR
//! reads 0 and EN clears. IFCR mirrors the F1 groups (GIF clears the
//! group, CTCIF/CHTIF/CTEIF per flag). IRQ129+ch pends at completion
//! (`mark_dma_completed`) when TCIE/HTIE/TEIE was set at EN.
//!
//! Honest residuals:
//! - HTIF latches with TCIF at the single completion moment (no
//!   half-transfer timing) — same simplification as the F4/F1 arms.
//! - DBM+MEM2MEM target flip is observed through CT/CM0AR/CM1AR only;
//!   the staged transfer always targets the address in CM0AR/CM1AR
//!   selected at EN time (silicon-identical for non-pipelined use).
//! - IRQ pends for BDMA vectors (129..136) land since the NVIC
//!   widening to 160 vectors / dual-u128 pending bitmap (2026-12);
//!   the completion pin asserts the pend explicitly.
//! - Request routing (which peripheral request drives a channel) is
//!   the DMAMUX register file (dmamux.rs): firmware-visible stores
//!   only; transfers start at EN regardless of the mux selection,
//!   exactly like the F1 model's MEM2MEM-first contract.

use crate::system::{System, DmaTransfer, DmaDir, set_dma_intr_info};
use super::Peripheral;

pub const BDMA_BASE: u32 = 0x5802_5400;
const NCH: usize = 8;
/// Completion-array offset (system.rs global slots: 32..40 BDMA).
const SLOT: usize = 32;
const CCR_MASK: u32 = 0x1_FFFF; // EN..CT (bits 0..16)

const ST_TEIF: u8 = 1 << 2;
const ST_HTIF: u8 = 1 << 3;
const ST_TCIF: u8 = 1 << 4;

#[derive(Default, Clone, Copy)]
struct Chan {
    cr: u32,
    ndtr: u32,
    ndtr_reload: u32,
    par: u32,
    m0ar: u32,
    m1ar: u32,
    status: u8,
    dbm_m1: bool,
}

#[derive(Default)]
pub struct Bdma {
    ch: [Chan; NCH],
}

fn dma_size(bits: u32) -> usize {
    match bits & 3 {
        0 => 1,
        1 => 2,
        _ => 4,
    }
}

impl Bdma {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "BDMA" {
            Some(Box::new(Self::default()))
        } else {
            None
        }
    }

    fn irq(ch: usize) -> i32 {
        129 + ch as i32 // BDMA_CH0..CH7 (H743 SVD)
    }

    fn data_addr(ch: &Chan) -> u32 {
        if ch.cr & (1 << 15) != 0 && ch.dbm_m1 {
            ch.m1ar
        } else {
            ch.m0ar
        }
    }

    fn stage(&mut self, sys: &System, c: usize) {
        let ch = &mut self.ch[c];
        ch.ndtr_reload = ch.ndtr;
        ch.status &= !(ST_TCIF | ST_HTIF);
        if ch.cr & (1 << 15) != 0 {
            ch.dbm_m1 = false; // DBM re-arms at CM0AR on EN
        }
        let msize = dma_size((ch.cr >> 10) & 3);
        let psize = dma_size((ch.cr >> 8) & 3);
        let size = msize.max(psize) * ch.ndtr as usize;
        let mem2mem = ch.cr & (1 << 14) != 0;
        let to_periph = ch.cr & (1 << 4) != 0;
        let (direction, peripheral, src, dst) = if mem2mem {
            (DmaDir::MemCopy, false, ch.par, Self::data_addr(ch))
        } else if to_periph {
            (DmaDir::Write, true, Self::data_addr(ch), ch.par)
        } else {
            (DmaDir::Read, true, ch.par, ch.m0ar)
        };
        // Seatless engine (H7 BDMA, geom 0): inherit CPU context.
        let (src_secure, dst_secure, privileged) = crate::system::inherit_dma_attrs();
        sys.queue_dma_transfer(DmaTransfer {
            direction,
            stream_idx: SLOT + c,
            dma_name: "BDMA".to_string(),
            src,
            dst,
            size,
            peri_addr: ch.par,
            peripheral,
            pinc: ch.cr & (1 << 6) != 0,
            p_size: psize,
            d_size: 0, pack_mode: 0, // BDMA has no packet packing
            src_stride: 0, dst_stride: 0, strided_flags: 0, endian_mask: 0, endian_width: 0,
            exch_mode: 0, src_burst: 0, dst_burst: 0, sao: 0, dao: 0, brsao: 0, brdao: 0,
            block_src: 0, nblocks: 0, sinc: false, dinc: false,
            src_secure, dst_secure, privileged,
        });
        let flags = (((ch.cr >> 1) & 1) as u8)
            | (((ch.cr >> 2) & 1) as u8) << 1
            | (((ch.cr >> 3) & 1) as u8) << 2;
        set_dma_intr_info(SLOT + c, Self::irq(c), flags);
    }

    /// ISR-read completion latch (the dma.rs F1 pattern): consume the
    /// atom, latch TCIF|HTIF, settle CNDTR/EN/CT for this channel.
    fn latch(&mut self, sys: &System, c: usize) {
        if !sys.dma_check_completion(SLOT + c) {
            return;
        }
        let ch = &mut self.ch[c];
        ch.status |= ST_TCIF | ST_HTIF;
        if ch.cr & (1 << 5) != 0 {
            ch.ndtr = ch.ndtr_reload; // CIRC: EN stays set
        } else {
            ch.ndtr = 0;
            ch.cr &= !1;
        }
        if ch.cr & (1 << 15) != 0 {
            ch.dbm_m1 = !ch.dbm_m1;
        }
    }
}

impl Peripheral for Bdma {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => {
                for c in 0..NCH {
                    self.latch(sys, c);
                }
                let mut v = 0u32;
                for (c, ch) in self.ch.iter().enumerate() {
                    let tcif = (ch.status >> 4) & 1;
                    let htif = (ch.status >> 3) & 1;
                    let teif = (ch.status >> 2) & 1;
                    let gif = if tcif | htif | teif != 0 { 1 } else { 0 };
                    v |= ((gif | (tcif << 1) | (htif << 2) | (teif << 3)) as u32) << (c * 4);
                }
                v
            }
            0x04 => 0, // IFCR write-only
            _ if offset >= 0x08 => {
                let rel = offset - 0x08;
                let c = (rel / 0x14) as usize;
                let o = rel % 0x14;
                if c >= NCH {
                    return 0;
                }
                let ch = &self.ch[c];
                match o {
                    0x00 => {
                        // CT (bit 16) is status: recompose from the latch.
                        let mut v = ch.cr & !(1 << 16);
                        if ch.cr & (1 << 15) != 0 && ch.dbm_m1 {
                            v |= 1 << 16;
                        }
                        v
                    }
                    0x04 => ch.ndtr,
                    0x08 => ch.par,
                    0x0C => ch.m0ar,
                    0x10 => ch.m1ar,
                    _ => 0,
                }
            }
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {} // ISR read-only
            0x04 => {
                for (c, ch) in self.ch.iter_mut().enumerate() {
                    let m = (value >> (c * 4)) & 0xF;
                    if m & 1 != 0 {
                        ch.status &= !(ST_TCIF | ST_HTIF | ST_TEIF);
                    }
                    if m & 2 != 0 {
                        ch.status &= !ST_TCIF;
                    }
                    if m & 4 != 0 {
                        ch.status &= !ST_HTIF;
                    }
                    if m & 8 != 0 {
                        ch.status &= !ST_TEIF;
                    }
                }
            }
            _ if offset >= 0x08 => {
                let rel = offset - 0x08;
                let c = (rel / 0x14) as usize;
                let o = rel % 0x14;
                if c >= NCH {
                    return;
                }
                match o {
                    0x00 => {
                        self.ch[c].cr = value & CCR_MASK & !(1 << 16);
                        if value & 1 != 0 {
                            let _ = sys.dma_check_completion(SLOT + c);
                            self.stage(sys, c);
                        }
                    }
                    0x04 => self.ch[c].ndtr = value & 0xFFFF,
                    0x08 => self.ch[c].par = value,
                    0x0C => self.ch[c].m0ar = value,
                    0x10 => self.ch[c].m1ar = value,
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    fn bdma() -> (std::rc::Rc<System>, Box<dyn Peripheral>) {
        (test_dummy_system(), Bdma::new("BDMA").unwrap())
    }

    fn ch_base(c: u32) -> u32 {
        0x08 + c * 0x14
    }

    #[test]
    fn reset_and_config_readback() {
        let (sys, mut b) = bdma();
        assert_eq!(b.read(&sys, 0x00), 0, "ISR reset 0");
        assert_eq!(b.read(&sys, ch_base(0)), 0, "CCR0 reset 0");
        b.write(&sys, ch_base(7) + 0x08, 0x4000_1234); // CPAR7
        b.write(&sys, ch_base(7) + 0x0C, 0x2400_0000); // CM0AR7
        b.write(&sys, ch_base(7) + 0x04, 0xBEEF);      // CNDTR7
        assert_eq!(b.read(&sys, ch_base(7) + 0x08), 0x4000_1234);
        assert_eq!(b.read(&sys, ch_base(7) + 0x0C), 0x2400_0000);
        assert_eq!(b.read(&sys, ch_base(7) + 0x04), 0xBEEF);
        assert_eq!(b.read(&sys, ch_base(7)), 0, "CCR7 still 0 (EN clear)");
    }

    #[test]
    fn mem2mem_stages_fields() {
        let (sys, mut b) = bdma();
        b.write(&sys, ch_base(0) + 0x08, 0x2000_0100); // CPAR
        b.write(&sys, ch_base(0) + 0x0C, 0x2000_0200); // CM0AR
        b.write(&sys, ch_base(0) + 0x04, 16);          // CNDTR
        let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | (1 << 1) | 1;
        // MEM2MEM|MSIZE32|PSIZE32|MINC|TCIE|EN
        b.write(&sys, ch_base(0), ccr);
        assert_eq!(sys.pending_dma_count(), 1);
        let t = sys.take_pending_dma_transfer(0).expect("staged");
        assert_eq!(t.direction, DmaDir::MemCopy);
        assert_eq!(t.dma_name, "BDMA");
        assert_eq!(t.stream_idx, SLOT);
        assert_eq!((t.src, t.dst), (0x2000_0100, 0x2000_0200));
        assert_eq!(t.size, 16 * 4);
        assert_eq!(t.p_size, 4);
        assert!(!t.peripheral && !t.pinc);
        assert_eq!(b.read(&sys, ch_base(0)), ccr, "CCR live until completion latch");
        assert_eq!(b.read(&sys, ch_base(0) + 0x04), 16, "CNDTR live pre-TC");
    }

    #[test]
    fn completion_flags_irq_and_ifcr() {
        let (sys, mut b) = bdma();
        b.write(&sys, ch_base(1) + 0x08, 0x2000_0100);
        b.write(&sys, ch_base(1) + 0x0C, 0x2000_0200);
        b.write(&sys, ch_base(1) + 0x04, 8);
        let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 1) | 1;
        b.write(&sys, ch_base(1), ccr);
        let _ = sys.take_pending_dma_transfer(0);
        sys.mark_dma_completed(SLOT + 1, true);
        // NVIC widened to 160 vectors (2026-12): BDMA_CH1 (130) pends.
        assert!(sys.p.nvic.borrow().irq_pending(130),
            "BDMA_CH1 pend lands post-widening");
        assert_eq!(b.read(&sys, 0x00) >> 4 & 0xF, 0x7, "ISR ch1 = GIF|TCIF|HTIF");
        assert_eq!(b.read(&sys, ch_base(1) + 0x04), 0, "non-CIRC CNDTR=0 at TC");
        assert_eq!(b.read(&sys, ch_base(1)) & 1, 0, "EN cleared at TC");
        b.write(&sys, 0x04, 0x20); // IFCR CTCIF ch1 (bit1 of group 1)
        assert_eq!(b.read(&sys, 0x00) >> 4 & 0xF, 0x5, "IFCR TCIF clears TCIF only");
        b.write(&sys, 0x04, 0x1 << 4); // IFCR CGIF1
        assert_eq!(b.read(&sys, 0x00) >> 4 & 0xF, 0, "CGIF clears the group");
    }

    #[test]
    fn circ_reloads_cndtr_and_keeps_en() {
        let (sys, mut b) = bdma();
        b.write(&sys, ch_base(0) + 0x08, 0x2000_0100);
        b.write(&sys, ch_base(0) + 0x0C, 0x2000_0200);
        b.write(&sys, ch_base(0) + 0x04, 8);
        let ccr = (1 << 14) | (1 << 5) | (2 << 10) | (2 << 8) | 1; // MEM2MEM|CIRC|32b|EN
        b.write(&sys, ch_base(0), ccr);
        let _ = sys.take_pending_dma_transfer(0);
        sys.mark_dma_completed(SLOT, true);
        let _ = b.read(&sys, 0x00); // latch
        assert_eq!(b.read(&sys, ch_base(0) + 0x04), 8, "CIRC reloads CNDTR");
        assert_eq!(b.read(&sys, ch_base(0)) & 1, 1, "CIRC keeps EN");
    }

    #[test]
    fn peripheral_read_stages() {
        let (sys, mut b) = bdma();
        b.write(&sys, ch_base(4) + 0x08, 0x5800_0100); // CPAR (peripheral)
        b.write(&sys, ch_base(4) + 0x0C, 0x2400_1000); // CM0AR
        b.write(&sys, ch_base(4) + 0x04, 4);
        // DIR=0 (periph->mem), MSIZE16, PSIZE8, PINC
        let ccr = (1 << 10) | (1 << 6) | 1;
        b.write(&sys, ch_base(4), ccr);
        let t = sys.take_pending_dma_transfer(0).expect("staged");
        assert_eq!(t.direction, DmaDir::Read);
        assert!(t.peripheral && t.pinc);
        assert_eq!((t.src, t.dst), (0x5800_0100, 0x2400_1000));
        assert_eq!(t.size, 4 * 2, "max(PSIZE1, MSIZE2) x CNDTR");
        assert_eq!(t.p_size, 1);
        assert_eq!(t.stream_idx, SLOT + 4);
    }

    #[test]
    fn dbm_ct_flips_at_tc() {
        let (sys, mut b) = bdma();
        b.write(&sys, ch_base(2) + 0x08, 0x2000_0100);
        b.write(&sys, ch_base(2) + 0x0C, 0x2000_0200); // CM0AR
        b.write(&sys, ch_base(2) + 0x10, 0x2000_0300); // CM1AR
        b.write(&sys, ch_base(2) + 0x04, 4);
        let ccr = (1 << 14) | (1 << 15) | (2 << 10) | (2 << 8) | 1; // MEM2MEM|DBM|32b|EN
        b.write(&sys, ch_base(2), ccr);
        assert_eq!(b.read(&sys, ch_base(2)) & (1 << 16), 0, "CT=M0 after EN");
        let _ = sys.take_pending_dma_transfer(0);
        sys.mark_dma_completed(SLOT + 2, true);
        let _ = b.read(&sys, 0x00);
        assert_ne!(b.read(&sys, ch_base(2)) & (1 << 16), 0, "CT=M1 after TC flip");
    }

    #[test]
    fn names_claimed_exactly() {
        assert!(Bdma::new("BDMA").is_some());
        assert!(Bdma::new("DMA1").is_none());
        assert!(Bdma::new("BDMA1").is_none());
    }
}
