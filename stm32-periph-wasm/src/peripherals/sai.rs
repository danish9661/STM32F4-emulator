use crate::system::System;
use super::Peripheral;

/// SAI1 global IRQ (F407/F429/F746 SVDs: interrupt `SAI1` = 87).
pub const SAI1_IRQ: i32 = 87;
/// SAI2 global IRQ (STM32F746 SVD: interrupt `SAI2` = 91). SAI2 is an
/// SVD `derivedFrom="SAI1"` peripheral at 0x40015C00 — identical register
/// offsets (GCR + A/B blocks), only the base and IRQ differ.
pub const SAI2_IRQ: i32 = 91;
pub const SAI3_IRQ: i32 = 114; // H743 SVD SAI3 interrupt
pub const SAI4_IRQ: i32 = 146; // H743 SVD SAI4 interrupt

#[derive(Clone, Copy, Default)]
struct SaiBlock {
    cr1: u32, cr2: u32, frcr: u32, slotr: u32,
    im: u32, sr: u32, clrfr: u32, dr: u32,
    /// Set on any CR1 write: arms the DS decode (see ds_bits).
    ds_programmed: bool,
}

impl SaiBlock {
    /// Effective data size in bits (RM0090 §29.6: CR1 DS[2:0] at
    /// bits7:5 — 010=8, 011=10, 100=16, 101=20, 110=24, 111=32;
    /// 000/001 are "not used" and fall back to 16).
    ///
    /// Compat shim (§225 MDMA precedent): an UNWRITTEN CR1 keeps the
    /// pre-existing 16-bit stream. The silicon reset value 0x40 reads
    /// DS=010 (8-bit), but every pre-existing pin/guest streams
    /// 16-bit samples at reset config (RM: DS must be configured
    /// while disabled; no guest can depend on the reset field).
    /// Any explicit CR1 write arms the silicon decode.
    fn ds_bits(&self) -> u32 {
        if !self.ds_programmed {
            return 16;
        }
        match (self.cr1 >> 5) & 0x7 {
            2 => 8,
            3 => 10,
            4 => 16,
            5 => 20,
            6 => 24,
            7 => 32,
            _ => 16,
        }
    }

    fn ds_mask(&self) -> u32 {
        let ds = self.ds_bits();
        if ds >= 32 { u32::MAX } else { (1u32 << ds) - 1 }
    }

    /// Place a host PCM16 sample into the DS-bit data field
    /// (right-aligned in DR, §29.10), amplitude-preserving:
    /// sample << (DS-16) for DS>=16, arithmetic >> below.
    fn data_from_pcm(&self, s: i16) -> u32 {
        let ds = self.ds_bits();
        let v = s as i32;
        let placed = if ds > 16 {
            v << (ds - 16)
        } else if ds < 16 {
            v >> (16 - ds)
        } else {
            v
        };
        placed as u32 & self.ds_mask()
    }

    /// Derive the 16-bit PCM capture sample from a guest DR write:
    /// the DS-bit data (right-aligned) sign-extended to i32, then
    /// scaled to 16-bit (>> (DS-16) above 16, << below).
    fn pcm_from_data(&self, value: u32) -> u16 {
        let ds = self.ds_bits();
        if ds == 16 {
            return value as u16;
        }
        let data = value & self.ds_mask();
        // Sign-extend the DS-bit field to i32 (ds<32; ds==32 is raw).
        let v = if ds >= 32 {
            data as i32
        } else {
            ((data << (32 - ds)) as i32) >> (32 - ds)
        };
        let pcm = if ds > 16 { v >> (ds - 16) } else { v << (16 - ds) };
        pcm as u16
    }

    fn read(&mut self, sys: &System, offset: u32, irq: i32) -> u32 {
        if offset == 0x1C {
            let v = crate::system::audio_source_next()
                .map(|s| self.data_from_pcm(s))
                .unwrap_or_else(|| self.dr & self.ds_mask());
            self.sr = 0x08;
            self.fire_interrupts(sys, irq);
            v
        } else {
            match offset {
                0x00 => self.cr1,
                0x04 => self.cr2,
                0x08 => self.frcr,
                0x0C => self.slotr,
                0x10 => self.im,
                0x14 => self.sr,
                0x18 => self.clrfr,
                _ => 0,
            }
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32, irq: i32) {
        match offset {
            0x00 => {
                self.cr1 = value & 0x3F3F_FFFF;
                self.ds_programmed = true;
            }
            0x04 => self.cr2 = value & 0x7FFF,
            0x08 => self.frcr = value & 0x7_FFFF,
            0x0C => self.slotr = value & 0x1F_FFFF,
            0x10 => self.im = value & 0x7F,
            0x18 => {
                self.clrfr = value & 0x77;
                self.sr &= !self.clrfr;
                self.fire_interrupts(sys, irq);
            }
            0x1C => {
                self.dr = value;
                // Capture = PCM16 scaled from the DS-bit data field
                // (right-aligned in DR; identity at DS=16).
                let pcm = self.pcm_from_data(value);
                crate::system::audio_capture_push(pcm);
                self.sr = 0x13;
                self.fire_interrupts(sys, irq);
            }
            _ => {}
        }
    }

    fn fire_interrupts(&self, sys: &System, irq: i32) {
        if self.sr & self.im != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(irq);
        }
    }
}

pub struct Sai {
    blocks: [SaiBlock; 2],
    gcr: u32,
    /// This instance's global IRQ line (SAI1_IRQ vs SAI2_IRQ).
    irq: i32,
}

impl Default for Sai {
    fn default() -> Self {
        // Default instance = SAI1 (the pre-SAI2 behavior, unchanged).
        Self::with_irq(SAI1_IRQ)
    }
}

impl Sai {
    fn with_irq(irq: i32) -> Self {
        Self {
            blocks: [
                SaiBlock { cr1: 0x40, frcr: 0x07, sr: 0x08, ..SaiBlock::default() },
                SaiBlock { cr1: 0x40, frcr: 0x07, sr: 0x08, ..SaiBlock::default() },
            ],
            gcr: 0,
            irq,
        }
    }

    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        match name {
            // "SAI" is the F429 SVD's name for the same block (IRQ 87).
            "SAI1" | "SAI" => Some(Box::new(Self::with_irq(SAI1_IRQ))),
            // F746 SAI2: derivedFrom SAI1 in the SVD (same offsets).
            "SAI2" => Some(Box::new(Self::with_irq(SAI2_IRQ))),
            // H7 SAI3 (derivedFrom SAI1) / SAI4 (own block, same map).
            "SAI3" => Some(Box::new(Self::with_irq(SAI3_IRQ))),
            "SAI4" => Some(Box::new(Self::with_irq(SAI4_IRQ))),
            _ => None,
        }
    }

    /// SVD-vector override (mod.rs from_svd, CEC pattern): the SAI
    /// vectors differ per family (F4 SAI1=87/SAI2=91, G4 SAI=76,
    /// L4 SAI1=74 per their SVDs), so the name-keyed defaults are
    /// re-seated from the map's own interrupt census.
    pub fn set_irq(&mut self, irq: i32) { self.irq = irq; }
    pub fn irq(&self) -> i32 { self.irq }
}

impl Peripheral for Sai {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x000 => self.gcr,
            0x004..=0x020 => self.blocks[0].read(_sys, offset - 0x004, self.irq),
            0x024..=0x040 => self.blocks[1].read(_sys, offset - 0x024, self.irq),
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x000 => self.gcr = value & 0xFF,
            0x004..=0x020 => self.blocks[0].write(_sys, offset - 0x004, value, self.irq),
            0x024..=0x040 => self.blocks[1].write(_sys, offset - 0x024, value, self.irq),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sai2_claims_and_responds_at_its_offsets() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Sai::new("SAI2").expect("SAI2 claimed");
        assert!(boxed.as_any_mut().downcast_mut::<Sai>().is_some());
        // SVD reset values: ACR1/BCR1 = 0x40, AFRCR/BFRCR = 0x07.
        assert_eq!(boxed.read(&sys, 0x04), 0x40, "SAI2 ACR1 reset");
        assert_eq!(boxed.read(&sys, 0x24), 0x40, "SAI2 BCR1 reset");
        assert_eq!(boxed.read(&sys, 0x0C), 0x07, "SAI2 AFRCR reset");
        assert_eq!(boxed.read(&sys, 0x2C), 0x07, "SAI2 BFRCR reset");
        assert_eq!(boxed.read(&sys, 0x00), 0, "SAI2 GCR reset");
        // Storage round-trip on a config register (mask 0x3F3F_FFFF).
        boxed.write(&sys, 0x04, 0x0012_3456);
        assert_eq!(boxed.read(&sys, 0x04), 0x0012_3456 & 0x3F3F_FFFF);
        // Instances are independent: SAI1 keeps its own storage.
        let mut sai1 = Sai::new("SAI1").unwrap();
        assert_eq!(sai1.read(&sys, 0x04), 0x40, "SAI1 ACR1 unaffected by SAI2 write");
    }

    #[test]
    fn sai2_irqs_pend_91_not_87_sai1_pends_87() {
        // DR write latches SR=0x13 and fires when SR & IM != 0.
        let sys = crate::system::test_dummy_system();
        let mut s2 = Sai::new("SAI2").unwrap();
        s2.write(&sys, 0x14, 0x01); // AIM.OVRUDRIE
        s2.write(&sys, 0x20, 0xBEEF); // ADR write -> SR=0x13, fire
        assert!(sys.p.nvic.borrow().irq_pending(SAI2_IRQ), "SAI2 DR write pends IRQ91");
        assert!(!sys.p.nvic.borrow().irq_pending(SAI1_IRQ), "SAI2 never pends IRQ87");
        // First instance unchanged: SAI1 still pends 87, not 91.
        let sys1 = crate::system::test_dummy_system();
        let mut s1 = Sai::new("SAI1").unwrap();
        s1.write(&sys1, 0x14, 0x01);
        s1.write(&sys1, 0x20, 0x1234);
        assert!(sys1.p.nvic.borrow().irq_pending(SAI1_IRQ), "SAI1 DR write pends IRQ87");
        assert!(!sys1.p.nvic.borrow().irq_pending(SAI2_IRQ), "SAI1 never pends IRQ91");
        // F429 alias name still claims the 87 instance.
        assert!(Sai::new("SAI").is_some());
        // H7 SAI3/SAI4 claim the same block model (SAI3_IRQ/SAI4_IRQ).
        assert!(Sai::new("SAI3").is_some(), "SAI3 H7 claim");
        assert!(Sai::new("SAI4").is_some(), "SAI4 H7 claim");
        assert!(Sai::new("SAI2ext").is_none(), "exact-name claim");
    }

    // ── SAI data-size transforms (RM0090 §29.6/§29.8/§29.10) ──────────
    // DS (CR1 bits7:5): 010=8, 011=10, 100=16, 101=20, 110=24, 111=32.
    // DR data is RIGHT-aligned in the DS field (§29.10) for every
    // protocol: MSB/Philips vs LSB justification on the wire is the
    // FBOFF slot offset (§29.8), never a DR shift. The 16-bit host
    // stream scales to DS (RX: sample << (DS-16); TX capture: data
    // >> (DS-16), arithmetic) so amplitude is preserved.
    // Compat shim (§225 MDMA precedent): an UNWRITTEN CR1 keeps the
    // pre-existing 16-bit stream (reset DS field reads 010=8-bit, but
    // every pre-existing pin/guest streams 16-bit at reset config);
    // any explicit CR1 write arms the DS decode.
    fn wav16(samples: &[i16]) -> Vec<u8> {
        let data_len = samples.len() * 2;
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
        w.extend_from_slice(b"WAVE");
        w.extend_from_slice(b"fmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&44100u32.to_le_bytes());
        w.extend_from_slice(&88200u32.to_le_bytes());
        w.extend_from_slice(&2u16.to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&(data_len as u32).to_le_bytes());
        for s in samples { w.extend_from_slice(&s.to_le_bytes()); }
        w
    }

    #[test]
    fn sai_frame_ds_transforms_block_a() {
        let sys = crate::system::test_dummy_system();
        let mk = || {
            crate::system::audio_clear();
            Sai::new("SAI1").unwrap()
        };
        // Legacy reset config (CR1 never written): 16-bit identity.
        {
            let mut p = mk();
            p.write(&sys, 0x20, 0xBEEF); // block A DR
            assert_eq!(crate::system::audio_take_capture(), vec![0xBEEFu16],
                "SAI reset-config TX identity (pre-existing path)");
        }
        // DS=16 programmed (100<<5): identity both ways.
        {
            let mut p = mk();
            p.write(&sys, 0x04, 4 << 5); // ACR1 DS=16
            p.write(&sys, 0x20, 0xBEEF);
            assert_eq!(crate::system::audio_take_capture(), vec![0xBEEFu16],
                "SAI DS16 TX identity");
            assert!(crate::system::audio_load_wav(&wav16(&[-1])).is_ok());
            assert_eq!(p.read(&sys, 0x20), 0x0000_FFFF, "SAI DS16 RX = sample");
        }
        // DS=24 (110<<5): TX data24 0x3478AE -> PCM 0x3478; RX sample
        // 0x3478 -> DR 0x347800 (right-aligned data24 = sample<<8).
        {
            let mut p = mk();
            p.write(&sys, 0x04, 6 << 5);
            p.write(&sys, 0x20, 0x3478AE);
            assert_eq!(crate::system::audio_take_capture(), vec![0x3478u16],
                "SAI DS24 TX capture = data24>>8");
            assert!(crate::system::audio_load_wav(&wav16(&[0x3478])).is_ok());
            assert_eq!(p.read(&sys, 0x20), 0x0034_7800, "SAI DS24 RX right-aligned");
        }
        // DS=24 + SLOTSZ=32 + FBOFF=8 (slot32-data24): wire LSB-justified
        // (§29.8 Fig.288) — DR placement UNCHANGED (right-aligned law).
        {
            let mut p = mk();
            p.write(&sys, 0x04, 6 << 5);
            p.write(&sys, 0x10, (2 << 6) | 8); // SLOTR: SLOTSZ=32b, FBOFF=8
            assert!(crate::system::audio_load_wav(&wav16(&[0x3478])).is_ok());
            assert_eq!(p.read(&sys, 0x20), 0x0034_7800,
                "SAI DS24 FBOFF=8 RX still right-aligned (wire-only offset)");
            p.write(&sys, 0x20, 0x3478AE);
            assert_eq!(crate::system::audio_take_capture(), vec![0x3478u16],
                "SAI DS24 FBOFF=8 TX capture unchanged");
        }
        // DS=32 (111<<5): TX 0x12345678 -> PCM top16; RX -> sample<<16.
        {
            let mut p = mk();
            p.write(&sys, 0x04, 7 << 5);
            p.write(&sys, 0x20, 0x1234_5678);
            assert_eq!(crate::system::audio_take_capture(), vec![0x1234u16],
                "SAI DS32 TX capture = data>>16");
            assert!(crate::system::audio_load_wav(&wav16(&[0x1234])).is_ok());
            assert_eq!(p.read(&sys, 0x20), 0x1234_0000, "SAI DS32 RX = sample<<16");
        }
        // DS=8 (010<<5): TX data byte sign-extends <<8; RX truncates
        // arithmetically (0x1234 -> 0x12).
        {
            let mut p = mk();
            p.write(&sys, 0x04, 2 << 5);
            p.write(&sys, 0x20, 0xEF); // -17 as i8
            assert_eq!(crate::system::audio_take_capture(), vec![0xEF00u16],
                "SAI DS8 TX capture sign-extends to PCM16");
            assert!(crate::system::audio_load_wav(&wav16(&[0x1234, -1])).is_ok());
            assert_eq!(p.read(&sys, 0x20), 0x12, "SAI DS8 RX = 0x1234>>8");
            assert_eq!(p.read(&sys, 0x20), 0xFF, "SAI DS8 RX = -1>>8 (sign)");
        }
        crate::system::audio_clear();
    }
}
