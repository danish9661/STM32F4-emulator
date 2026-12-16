use crate::system::System;
use super::Peripheral;

// ── I2S frame-format law (RM0090 §28.4.3 / §28.5.2, classic layout) ──
//
// I2SCFGR fields: bits5:4 I2SSTD (00 Philips, 01 MSB-justified,
// 10 LSB-justified, 11 PCM), bits2:1 DATLEN (00=16-bit data,
// 01=24-bit, 10=32-bit, 11 not allowed), bit0 CHLEN (0=16-bit
// channel, 1=32-bit channel; write ignored unless DATLEN=00, where
// the channel is fixed 32-bit by hardware).
//
// The classic DR is a 16-bit register, so the wire slot reaches
// software as one or two DR accesses per sample:
// - 16-bit data (16-bit or extended 32-bit channel): ONE access.
//   Philips/MSB: the sample is the slot's MSB halfword (slot =
//   sample<<16, low half forced 0 by HW, Fig.268/269); LSB: the
//   LSB halfword (slot = 0x0000||sample, Fig.277/278). The DR
//   access value is the sample either way.
// - 24-bit data in a 32-bit slot: TWO accesses. Philips/MSB:
//   first = data[23:8], second = data[7:0] in [15:8] (Fig.266,
//   RM example 0x8EAA33 -> [0x8EAA, 0x33XX]). LSB: first = 0xXX||
//   data[23:16] (MSB byte forced 0 on the wire), second =
//   data[15:0] (Fig.275, example 0x3478AE -> [0xXX34, 0x78AE]).
// - 32-bit data: TWO accesses [31:16], [15:0]; no difference
//   between standards (Fig.270/273).
// - PCM standard: DR splitting follows the non-LSB arm above
//   (RM groups PCM with MSB/Philips for the access sequence).
//
// Host stream placement (model law for the PCM16 source/sink): a
// 16-bit sample is placed MSB-aligned into the data width
// (sample << (data_width-16), amplitude-preserving), then split
// into accesses per the figures. TX capture reassembles the
// accesses and pushes ONE PCM16 per sample (data >> (width-16),
// the top 16 bits) — for 24-bit Philips that is exactly the first
// access; for 32-bit the top halfword (the 16-bit speaker sink
// cannot carry the low half). MCKDIV/MCKOE/I2SDIV stay
// register-stored: they set the bit clock only, and this model's
// audio path is sample-count based (DR accesses are
// instantaneous), so no observable depends on them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct I2sFrame {
    pub std: u32,
    pub datlen: u32,
    pub chlen: u32,
}

impl I2sFrame {
    pub(crate) fn decode(cfgr: u32) -> Self {
        Self {
            std: (cfgr >> 4) & 0x3,
            datlen: (cfgr >> 1) & 0x3,
            chlen: cfgr & 0x1,
        }
    }
    fn is_lsb(&self) -> bool { self.std == 2 }

    /// RX: DR access sequence for one host PCM16 sample.
    /// Returns (first_access, Option<second_access>).
    pub(crate) fn rx_accesses(&self, sample: u16) -> (u32, Option<u32>) {
        match self.datlen {
            1 => {
                // 24-bit data: host16 MSB-aligned into 24 bits.
                let data24 = ((sample as i16 as i32) << 8) as u32 & 0x00FF_FFFF;
                if self.is_lsb() {
                    // Fig.276: low byte of first access only.
                    ((data24 >> 16) & 0xFF, Some(data24 & 0xFFFF))
                } else {
                    // Fig.267: [23:8], then [7:0]<<8.
                    ((data24 >> 8) & 0xFFFF, Some((data24 & 0xFF) << 8))
                }
            }
            2 => {
                // 32-bit data: top halfword first (all standards).
                let data32 = ((sample as i16 as i32) << 16) as u32;
                (data32 >> 16, Some(data32 & 0xFFFF))
            }
            // 00 = 16-bit data (both channel lengths, one access);
            // 11 = not allowed by RM — fall back to the 16-bit path.
            _ => (sample as u32, None),
        }
    }
}

/// TX reassembly state: latch for the first halfword of a two-access
/// (24/32-bit data) sample. Reset on any I2SCFGR write (RM: format
/// bits are configured while the peripheral is disabled).
#[derive(Clone, Copy, Default)]
pub(crate) struct I2sTxHalf {
    second: bool,
    latch: u32,
}

impl I2sTxHalf {
    pub(crate) fn reset(&mut self) {
        self.second = false;
        self.latch = 0;
    }

    /// Feed one guest DR write; returns the captured PCM16 sample
    /// when a full sample completes (16-bit formats: every write,
    /// byte-identical to the pre-transform stream).
    pub(crate) fn push(&mut self, fmt: I2sFrame, value: u32) -> Option<u16> {
        match fmt.datlen {
            1 => {
                if !self.second {
                    self.latch = value;
                    self.second = true;
                    None
                } else {
                    self.second = false;
                    if fmt.is_lsb() {
                        // Fig.275: first access [7:0] = data[23:16]
                        // (high byte forced 0 by HW), second = [15:0].
                        let data24 = ((self.latch & 0xFF) << 16) | (value & 0xFFFF);
                        Some((data24 >> 8) as u16)
                    } else {
                        // Fig.266: first access IS data[23:8]; the
                        // second access's low byte is don't-care.
                        Some(self.latch as u16)
                    }
                }
            }
            2 => {
                if !self.second {
                    self.latch = value & 0xFFFF;
                    self.second = true;
                    None
                } else {
                    self.second = false;
                    Some(self.latch as u16)
                }
            }
            _ => Some(value as u16),
        }
    }
}

/// H7-layout frame format (RM0433 Rev 9 §50.9.10 Fig.641 +
/// §50.11.14 SPI_I2SCFGR CGFR): I2SSTD bits5:4, DATLEN bits9:8
/// (00=16-bit, 01=24-bit, 10=32-bit, 11 not allowed), CHLEN bit10,
/// DATFMT bit14. Census (H7/H5/N6 SVDs): all share these seats at
/// CGFR@+0x50.
///
/// Unlike the classic layout there is NO halfword splitting: TXDR/
/// RXDR are FIFOs accessed at the APB access size, and Fig.641
/// packing is keyed by DATLEN + DATFMT + access size — I2SSTD is
/// wire timing vs WS only and does NOT move bits in the register
/// (Philips/MSB/LSB-justified pack identically), and CHLEN (wire
/// channel length, constrained DATLEN <= CHLEN) likewise does not
/// enter the packing. Per Fig.641:
/// - DATLEN=16, 16-bit access: one sample in [15:0] (either DATFMT).
/// - DATLEN=16, 32-bit access: TWO samples packed — N (left) in
///   [15:0], N+1 (right) in [31:16] (either DATFMT).
/// - DATLEN=24, 32-bit access: DATFMT=0 right-aligned [23:0]
///   (top byte zero), DATFMT=1 left-aligned [31:8] (low byte zero).
/// - DATLEN=32, 32-bit access: [31:0] either DATFMT.
/// Accesses narrower than the data length are RM-forbidden; they
/// keep the pre-transform identity stream as a compat fallback
/// (as does the not-allowed DATLEN=11, classic precedent).
///
/// Host stream law mirrors the classic path (§275): the host is
/// PCM16, placed MSB-aligned into the data width; TX capture pushes
/// ONE PCM16 per sample (data >> (width-16), the top 16 bits — for
/// packed 16-bit words, both halfword samples in L-then-R order).
/// MCKOE/ODD/I2SDIV stay register-stored (rate-only, sample-count
/// model). No partial-access state exists on this layout (a word
/// access is atomic), so there is nothing to reset beyond the
/// classic fields spi.rs clears on CGFR writes for hygiene.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct I2sH7Frame {
    pub std: u32,
    pub datlen: u32,
    pub chlen: u32,
    pub datfmt: u32,
}

impl I2sH7Frame {
    pub(crate) fn decode_h7(cgfr: u32) -> Self {
        Self {
            std: (cgfr >> 4) & 0x3,
            datlen: (cgfr >> 8) & 0x3,
            chlen: (cgfr >> 10) & 0x1,
            datfmt: (cgfr >> 14) & 0x1,
        }
    }

    /// TX: PCM16 capture(s) for one TXDR write of `width` bytes.
    /// Returns (first, Option<second>) — the second entry only for
    /// the packed-stereo 32-bit access at DATLEN=16 (Fig.641).
    pub(crate) fn capture(&self, value: u32, width: u32) -> (u16, Option<u16>) {
        match self.datlen {
            1 if width >= 4 => {
                let data24 = if self.datfmt == 1 { value >> 8 } else { value & 0x00FF_FFFF };
                ((data24 >> 8) as u16, None)
            }
            2 if width >= 4 => ((value >> 16) as u16, None),
            0 if width >= 4 => (value as u16, Some((value >> 16) as u16)),
            _ => (value as u16, None),
        }
    }

    /// RX single-sample placement for one RXDR read of `width`
    /// bytes. DATLEN=16 at width>=4 is packed stereo and handled by
    /// the caller via `rx_packed16` (two samples consumed).
    pub(crate) fn rx_access(&self, sample: u16, width: u32) -> u32 {
        match self.datlen {
            1 if width >= 4 => {
                let data24 = ((sample as i16 as i32) << 8) as u32 & 0x00FF_FFFF;
                if self.datfmt == 1 { data24 << 8 } else { data24 }
            }
            2 if width >= 4 => ((sample as i16 as i32) << 16) as u32,
            _ => sample as u32,
        }
    }

    /// RX packed-stereo word at DATLEN=16, width=4 (Fig.641):
    /// sample N (left) low, sample N+1 (right) high.
    pub(crate) fn rx_packed16(first: u16, second: u16) -> u32 {
        first as u32 | ((second as u32) << 16)
    }
}

fn i2s_irq(name: &str) -> Option<i32> {
    match name {
        "I2S1" => Some(35),
        "I2S2" => Some(36),
        "I2S3" => Some(51),
        "I2S2ext" => Some(36),
        "I2S3ext" => Some(51),
        _ => None,
    }
}

fn i2s_base(name: &str) -> Option<u32> {
    match name {
        "I2S1" => Some(0x40013000),
        "I2S2" => Some(0x40003800),
        "I2S3" => Some(0x40003C00),
        "I2S2ext" => Some(0x40003400),
        "I2S3ext" => Some(0x40004000),
        _ => None,
    }
}

pub struct I2s {
    name: String,
    cr1: u32, cr2: u32,
    sr: u32, dr: u32,
    crcpr: u32, rxcrcr: u32, txcrcr: u32,
    i2scfgr: u32, i2spr: u32,
    rx_buffer: u32, tx_buffer: u32,
    irq_num: i32,
    audio_data_counter: u16,
    base_addr: u32,
    /// Frame-format state: latched first halfword of a two-access TX
    /// sample + the pending second RX access (see I2sFrame above).
    tx_half: I2sTxHalf,
    rx_second: Option<u32>,
}

impl I2s {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        let irq_num = i2s_irq(name)?;
        let base_addr = i2s_base(name).unwrap_or(0);
        Some(Box::new(Self {
            name: name.to_string(),
            irq_num,
            base_addr,
            sr: 0x03,
            ..Self::default()
        }))
    }

    fn generate_audio_data(&mut self) -> u32 {
        let idx = self.audio_data_counter;
        self.audio_data_counter = self.audio_data_counter.wrapping_add(1);
        let phase = idx & 0xFF;
        let sample = if phase < 128 { phase } else { 255 - phase };
        let sample_16 = ((sample as u32) << 7) | (sample as u32);
        if idx & 1 != 0 { sample_16 } else { sample_16 ^ 0x8000 }
    }

    fn update_sr_and_fire(&mut self, sys: &System, new_bits: u32) {
        self.sr |= new_bits;
        let txeie = (self.cr2 >> 1) & 1;
        let rxneie = self.cr2 & 1;
        let errie = (self.cr2 >> 2) & 1;
        let tx_irq = txeie != 0 && self.sr & (1 << 1) != 0;
        let rx_irq = rxneie != 0 && self.sr & 1 != 0;
        let err_irq = errie != 0 && self.sr & ((1 << 3) | (1 << 4) | (1 << 7)) != 0;
        if tx_irq || rx_irq || err_irq {
            sys.p.nvic.borrow_mut().set_intr_pending(self.irq_num);
        }
    }
}

impl Default for I2s {
    fn default() -> Self {
        Self {
            name: String::new(),
            cr1: 0, cr2: 0,
            sr: 0x03, dr: 0,
            crcpr: 0, rxcrcr: 0, txcrcr: 0,
            i2scfgr: 0, i2spr: 0,
            rx_buffer: 0, tx_buffer: 0,
            irq_num: 0,
            audio_data_counter: 0,
            base_addr: 0,
            tx_half: I2sTxHalf::default(),
            rx_second: None,
        }
    }
}

impl Peripheral for I2s {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr1,
            0x04 => self.cr2,
            0x08 => self.sr,
            0x0C => {
                // RX: consume from the WAV source when loaded (DMA PERIPH->MEM
                // reads go through this path), else the synthetic generator.
                // Two-access formats return the pending second halfword
                // without consuming a new source sample.
                let v = if let Some(second) = self.rx_second.take() {
                    second
                } else {
                    let sample = crate::system::audio_source_next()
                        .map(|s| s as u16)
                        .unwrap_or_else(|| self.generate_audio_data() as u16);
                    let (first, second) = I2sFrame::decode(self.i2scfgr).rx_accesses(sample);
                    self.rx_second = second;
                    first
                };
                self.rx_buffer = v;
                self.update_sr_and_fire(sys, 1 << 1);
                self.sr &= !1;
                v
            }
            0x10 => self.crcpr,
            0x14 => self.rxcrcr,
            0x18 => self.txcrcr,
            0x1C => self.i2scfgr,
            0x20 => self.i2spr,
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                self.cr1 = value;
            }
            0x04 => {
                self.cr2 = value & 0xFFF7;
                self.update_sr_and_fire(sys, 0);
            }
            0x0C => {
                self.tx_buffer = value;
                if let Some(pcm) = self.tx_half.push(I2sFrame::decode(self.i2scfgr), value) {
                    crate::system::audio_capture_push(pcm);
                }
                self.rx_buffer = self.generate_audio_data();
                self.update_sr_and_fire(sys, 3);
            }
            0x10 => {
                self.crcpr = value & 0xFFFF;
            }
            0x14 => {
                self.rxcrcr = value & 0xFFFF;
            }
            0x18 => {
                self.txcrcr = value & 0xFFFF;
            }
            0x1C => {
                self.i2scfgr = value & 0xFFF;
                self.tx_half.reset();
                self.rx_second = None;
            }
            0x20 => {
                self.i2spr = value & 0x3FF;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Minimal PCM16 mono WAV builder (mirrors system.rs test helper).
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

    fn fresh() -> (std::rc::Rc<System>, Box<dyn Peripheral>) {
        crate::system::audio_clear();
        let sys = crate::system::test_dummy_system();
        let boxed = I2s::new("I2S2ext").expect("I2S2ext");
        (sys, boxed)
    }

    const DR: u32 = 0x0C;
    const CFGR: u32 = 0x1C;
    // I2SCFGR (RM0090 §28.5.2): bit11 I2SMOD, bits5:4 I2SSTD
    // (00 Philips, 01 MSB, 10 LSB, 11 PCM), bits2:1 DATLEN
    // (00=16b, 01=24b, 10=32b), bit0 CHLEN (0=16b, 1=32b channel).
    const fn cfgr(std: u32, datlen: u32, chlen: u32) -> u32 {
        (1 << 11) | (std << 4) | (datlen << 1) | chlen
    }

    #[test]
    fn i2sframe_tx_capture_per_format_ext_block() {
        // Philips 16/16: identity (the pre-existing byte-exact path).
        {
            let (sys, mut p) = fresh();
            p.write(&sys, CFGR, cfgr(0, 0, 0));
            p.write(&sys, DR, 0x1234);
            assert_eq!(crate::system::audio_take_capture(), vec![0x1234u16],
                "Philips 16/16 TX identity");
        }
        // Philips 16-in-32 extended (RM0090 Fig.268/269): one DR access,
        // sample is the MSB halfword of the slot (slot = sample<<16,
        // low half forced 0 by HW) — capture identity, one push.
        {
            let (sys, mut p) = fresh();
            p.write(&sys, CFGR, cfgr(0, 0, 1));
            p.write(&sys, DR, 0x76A3);
            assert_eq!(crate::system::audio_take_capture(), vec![0x76A3u16],
                "Philips 16-in-32 extended TX identity, single access");
        }
        // LSB 16-in-32 extended (Fig.277/278): one access, sample is the
        // LSB halfword (slot = 0x0000_76A3, top half forced 0) — DR
        // access value and capture are still the sample itself.
        {
            let (sys, mut p) = fresh();
            p.write(&sys, CFGR, cfgr(2, 0, 1));
            p.write(&sys, DR, 0x76A3);
            assert_eq!(crate::system::audio_take_capture(), vec![0x76A3u16],
                "LSB 16-in-32 extended TX identity, single access");
        }
        // MSB-justified 16/16: data fills the slot; identity at DR level.
        {
            let (sys, mut p) = fresh();
            p.write(&sys, CFGR, cfgr(1, 0, 0));
            p.write(&sys, DR, 0xBEEF);
            assert_eq!(crate::system::audio_take_capture(), vec![0xBEEFu16],
                "MSB 16/16 TX identity");
        }
        // Philips 24-in-32 (Fig.266, RM example 0x8EAA33): two accesses —
        // first = data[23:8], second = data[7:0] in [15:8] (low byte
        // don't-care). Capture pushes ONE PCM16 (data>>8) at completion.
        {
            let (sys, mut p) = fresh();
            p.write(&sys, CFGR, cfgr(0, 1, 1));
            p.write(&sys, DR, 0x8EAA);
            assert_eq!(crate::system::audio_take_capture(), Vec::<u16>::new(),
                "Philips 24 TX: nothing captured after first halfword");
            p.write(&sys, DR, 0x33AB); // 0xAB low byte must be ignored
            assert_eq!(crate::system::audio_take_capture(), vec![0x8EAAu16],
                "Philips 24 TX: one PCM16 = data24>>8 at completion");
        }
        // LSB 24-in-32 (Fig.275, RM example 0x3478AE): first access low
        // byte = data[23:16] (high byte forced 0 on the wire), second =
        // data[15:0]. Capture PCM16 = data24>>8.
        {
            let (sys, mut p) = fresh();
            p.write(&sys, CFGR, cfgr(2, 1, 1));
            p.write(&sys, DR, 0xFF34); // high byte forced/ignored by HW
            assert_eq!(crate::system::audio_take_capture(), Vec::<u16>::new(),
                "LSB 24 TX: nothing captured after first halfword");
            p.write(&sys, DR, 0x78AE);
            assert_eq!(crate::system::audio_take_capture(), vec![0x3478u16],
                "LSB 24 TX: PCM16 = 0x3478AE>>8");
        }
        // 32-in-32 (Fig.270/273 — no difference MSB/LSB full-accuracy):
        // two accesses [31:16] then [15:0]; 16-bit sink takes the top.
        for std in [0u32, 1, 2] {
            let (sys, mut p) = fresh();
            p.write(&sys, CFGR, cfgr(std, 2, 1));
            p.write(&sys, DR, 0x1234);
            p.write(&sys, DR, 0x5678);
            assert_eq!(crate::system::audio_take_capture(), vec![0x1234u16],
                "32-bit std={std} TX: top halfword is the PCM16 sample");
        }
        crate::system::audio_clear();
    }

    #[test]
    fn i2sframe_pure_transform_examples() {
        // Decode seats (RM0090 §28.5.2): I2SSTD[5:4], DATLEN[2:1], CHLEN[0].
        let f = I2sFrame::decode((1 << 11) | (2 << 4) | (1 << 1) | 1);
        assert_eq!(f, I2sFrame { std: 2, datlen: 1, chlen: 1 });
        // RX access splits (host16 MSB-aligned into the data width).
        assert_eq!(I2sFrame::decode(cfgr(0, 1, 1)).rx_accesses(0x8EAA), (0x8EAA, Some(0)));
        assert_eq!(I2sFrame::decode(cfgr(2, 1, 1)).rx_accesses(0x3478), (0x0034, Some(0x7800)));
        assert_eq!(I2sFrame::decode(cfgr(2, 1, 1)).rx_accesses(0xF0F0), (0x00F0, Some(0xF000)));
        assert_eq!(I2sFrame::decode(cfgr(1, 2, 1)).rx_accesses(0x1234), (0x1234, Some(0)));
        assert_eq!(I2sFrame::decode(cfgr(0, 0, 1)).rx_accesses(0x76A3), (0x76A3, None));
        assert_eq!(I2sFrame::decode(cfgr(2, 0, 1)).rx_accesses(0x76A3), (0x76A3, None));
        // TX reassembly (RM Fig.266/275 examples, verbatim guest writes).
        let mut tx = I2sTxHalf::default();
        let philips24 = I2sFrame::decode(cfgr(0, 1, 1));
        assert_eq!(tx.push(philips24, 0x8EAA), None);
        assert_eq!(tx.push(philips24, 0x33AB), Some(0x8EAA));
        let lsb24 = I2sFrame::decode(cfgr(2, 1, 1));
        assert_eq!(tx.push(lsb24, 0xFF34), None);
        assert_eq!(tx.push(lsb24, 0x78AE), Some(0x3478));
        let ext16 = I2sFrame::decode(cfgr(2, 0, 1));
        assert_eq!(tx.push(ext16, 0x76A3), Some(0x76A3));
    }

    #[test]
    fn i2sframe_rx_accesses_per_format_ext_block() {
        // Host source is PCM16; the model places it MSB-aligned into the
        // data width (amplitude-preserving) then splits per RM figures.
        // Philips 24: source 0x8EAA -> data24 0x8EAA00 ->
        // reads [0x8EAA, 0x0000] (second access [15:8]=data[7:0]=0).
        {
            let (sys, mut p) = fresh();
            assert!(crate::system::audio_load_wav(&wav16(&[0x8EAA_u16 as i16, 0x1111])).is_ok());
            p.write(&sys, CFGR, cfgr(0, 1, 1));
            assert_eq!(p.read(&sys, DR), 0x8EAA, "Philips24 RX first = data[23:8]");
            assert_eq!(p.read(&sys, DR), 0x0000, "Philips24 RX second = data[7:0]<<8");
            assert_eq!(p.read(&sys, DR), 0x1111, "Philips24 RX next sample first access");
        }
        // LSB 24: source 0x3478 -> data24 0x347800 ->
        // reads [0x0034, 0x7800]; guest reassembly
        // ((r1&0xFF)<<16)|r2 = 0x347800 (Fig.276 law).
        {
            let (sys, mut p) = fresh();
            assert!(crate::system::audio_load_wav(&wav16(&[0x3478, -3856])).is_ok());
            p.write(&sys, CFGR, cfgr(2, 1, 1));
            let r1 = p.read(&sys, DR);
            let r2 = p.read(&sys, DR);
            assert_eq!((r1, r2), (0x0034, 0x7800), "LSB24 RX access pair");
            assert_eq!(((r1 & 0xFF) << 16) | r2, 0x347800, "LSB24 guest reassembly");
            // Negative source -3856 = 0xF0F0 -> data24 0xF0F000.
            let r1 = p.read(&sys, DR);
            let r2 = p.read(&sys, DR);
            assert_eq!(((r1 & 0xFF) << 16) | r2, 0xF0F000, "LSB24 negative reassembly");
        }
        // 16-in-32 extended, both justifications: single access = sample
        // (Fig.269 Philips slot=sample<<16; Fig.278 LSB slot=0x0000||sample
        // — the DR-visible access is the sample either way).
        for std in [0u32, 2] {
            let (sys, mut p) = fresh();
            assert!(crate::system::audio_load_wav(&wav16(&[0x76A3_u16 as i16, 0x2222])).is_ok());
            p.write(&sys, CFGR, cfgr(std, 0, 1));
            assert_eq!(p.read(&sys, DR), 0x76A3, "ext16 std={std} RX first");
            assert_eq!(p.read(&sys, DR), 0x2222, "ext16 std={std} RX next sample (no phantom half)");
        }
        // 32-bit: reads [sample, 0] — host16 placed in the top half.
        {
            let (sys, mut p) = fresh();
            assert!(crate::system::audio_load_wav(&wav16(&[0x1234, 0x3333])).is_ok());
            p.write(&sys, CFGR, cfgr(0, 2, 1));
            assert_eq!(p.read(&sys, DR), 0x1234, "32 RX first = top halfword");
            assert_eq!(p.read(&sys, DR), 0x0000, "32 RX second = low halfword");
            assert_eq!(p.read(&sys, DR), 0x3333, "32 RX next sample");
        }
        crate::system::audio_clear();
    }
}
