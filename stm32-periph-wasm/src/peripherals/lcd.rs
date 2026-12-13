//! LCD glass controller — STM32WB55 (SVD peripheral `LCD`).
//!
//! Sources:
//! - WB55 SVD (`site/vendor/stm32wb55xx.svd`): base 0x40002400, size
//!   0x400, IRQ 49 ("LCD"). CR@0x00, FCR@0x04, SR@0x08 (reset
//!   0x00000020 = FCRSF set), CLR@0x0C. The SVD names display RAM
//!   words RAM_COM0..7 at stride 8 (0x14, 0x1C, …, 0x4C) — only the
//!   even words.
//! - CMSIS device header `stm32wb55xx.h` (Arduino STM32 core 2.12.0,
//!   `…/CMSIS/Device/ST/STM32WBxx/Include/`): `LCD_TypeDef { CR, FCR,
//!   SR, CLR, RESERVED, RAM[16] }` — 16 CONSECUTIVE RAM words at
//!   0x14..0x50. The CubeWB HAL (`stm32wbxx_hal_lcd.c`) agrees: it
//!   clears/writes `RAM[0..15]` by consecutive index. This model
//!   follows CMSIS/HAL (16 words, stride 4); the SVD's stride-8 COM
//!   names land on RAM[0], RAM[2], … RAM[14]. Documented inference
//!   from the two sources disagreeing.
//! - HAL poll semantics (`stm32wbxx_hal_lcd.c`): init writes FCR then
//!   polls SR.FCRSF; polls SR.ENS then SR.RDY after setting LCDEN;
//!   `HAL_LCD_Write` waits SR.UDR==0, writes RAM, and
//!   `HAL_LCD_UpdateDisplayRequest` sets SR.UDR (SR is RMW'd by the
//!   HAL, so UDR is the only guest-writable SR bit).
//!
//! Modelled behaviour (register level):
//! - CR/FCR are plain storage under their defined-bit masks.
//! - SR.ENS and SR.RDY both mirror CR.LCDEN live (no booster ramp is
//!   modelled — documented simplification; HAL's post-enable polls
//!   terminate). SR.FCRSF resets set (SVD), clears on an FCR write
//!   and re-sets once `FCR_SYNC_TICKS` instruction-clock ticks have
//!   elapsed (lazy on SR read/tick; the constant is a model choice,
//!   NOT an RM0434 number — the LCDCLK synchronisation time is not
//!   modelled precisely).
//! - SR.UDR is guest-set (SR write bit 2; writing 0 has no effect —
//!   hardware owns the clear). The display update completes at the
//!   next `tick()` while LCDEN=1: UDR clears, UDD and SOF set (the
//!   frame boundary is that tick — no frame clock/divider timing).
//!   RAM writes are ignored while UDR=1 (RM0434: LCD_RAM is write
//!   protected during the update; HAL writes RAM only with UDR==0).
//! - CLR (write-only, reads 0): UDDC clears UDD, SOFC clears SOF.
//! - IRQ 49 is level-evaluated (ipcc.rs pattern): pends while
//!   (SOF & FCR.SOFIE) or (UDD & FCR.UDDIE), clears otherwise.
//!   Evaluated on every state-changing write and on tick.
//! - Waveforms, bias/duty drive, blink, contrast and the glass
//!   itself are not modelled (no pin/pixel sink for this block).

use crate::system::{instruction_count, System};
use super::Peripheral;

/// LCD global interrupt (WB55 SVD `LCD` interrupt value).
pub const LCD_IRQ: i32 = 49;
pub const LCD_BASE: u32 = 0x4000_2400;

const CR_MASK: u32 = (1 << 0)        // LCDEN
    | (1 << 1)                       // VSEL
    | (0x7 << 2)                     // DUTY
    | (0x3 << 5)                     // BIAS
    | (1 << 7)                       // MUX_SEG
    | (1 << 8);                      // BUFEN
const FCR_MASK: u32 = 1              // HD
    | (1 << 1)                       // SOFIE
    | (1 << 3)                       // UDDIE
    | (0x7 << 4)                     // PON
    | (0x7 << 7)                     // DEAD
    | (0x7 << 10)                    // CC
    | (0x7 << 13)                    // BLINKF
    | (0x3 << 16)                    // BLINK
    | (0xF << 18)                    // DIV
    | (0xF << 22);                   // PS

const SR_ENS: u32 = 1 << 0;
const SR_SOF: u32 = 1 << 1;
const SR_UDR: u32 = 1 << 2;
const SR_UDD: u32 = 1 << 3;
const SR_RDY: u32 = 1 << 4;
const SR_FCRSF: u32 = 1 << 5;

const FCR_SOFIE: u32 = 1 << 1;
const FCR_UDDIE: u32 = 1 << 3;

const CLR_SOFC: u32 = 1 << 1;
const CLR_UDDC: u32 = 1 << 3;

/// Model delay before FCRSF re-sets after an FCR write (see doc).
const FCR_SYNC_TICKS: u64 = 1024;

const RAM_BASE_OFF: u32 = 0x14;
const RAM_WORDS: usize = 16;

#[derive(Debug)]
pub struct Lcd {
    cr: u32,
    fcr: u32,
    ram: [u32; RAM_WORDS],
    udr: bool,
    udd: bool,
    sof: bool,
    fcrsf: bool,
    fcr_sync_pending: bool,
    fcr_sync_at: u64,
}

impl Default for Lcd {
    fn default() -> Self {
        Self {
            cr: 0,
            fcr: 0,
            ram: [0; RAM_WORDS],
            udr: false,
            udd: false,
            sof: false,
            fcrsf: true, // SVD SR resetValue 0x20 (FCRSF)
            fcr_sync_pending: false,
            fcr_sync_at: 0,
        }
    }
}

impl Lcd {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "LCD" { Some(Box::new(Self::default())) } else { None }
    }

    fn lcden(&self) -> bool {
        self.cr & 1 != 0
    }

    /// FCRSF re-set once the model synchronisation delay elapsed.
    fn refresh_sync(&mut self) {
        if self.fcr_sync_pending && instruction_count() >= self.fcr_sync_at {
            self.fcr_sync_pending = false;
            self.fcrsf = true;
        }
    }

    fn sr_value(&mut self) -> u32 {
        self.refresh_sync();
        let mut v = 0;
        if self.lcden() {
            v |= SR_ENS | SR_RDY;
        }
        if self.sof { v |= SR_SOF; }
        if self.udr { v |= SR_UDR; }
        if self.udd { v |= SR_UDD; }
        if self.fcrsf { v |= SR_FCRSF; }
        v
    }

    /// Level-evaluate IRQ 49 from the flag/enable state (pend while
    /// asserted, clear while deasserted — ipcc.rs pattern).
    fn evaluate(&self, sys: &System) {
        let asserted = (self.sof && self.fcr & FCR_SOFIE != 0)
            || (self.udd && self.fcr & FCR_UDDIE != 0);
        let mut nvic = sys.p.nvic.borrow_mut();
        if asserted {
            nvic.set_intr_pending(LCD_IRQ);
        } else {
            nvic.clear_pending(LCD_IRQ);
        }
    }

    fn ram_index(offset: u32) -> Option<usize> {
        if offset >= RAM_BASE_OFF && offset < RAM_BASE_OFF + 4 * RAM_WORDS as u32 {
            Some(((offset - RAM_BASE_OFF) >> 2) as usize)
        } else {
            None
        }
    }
}

impl Peripheral for Lcd {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }

    fn tick(&mut self, sys: &System) {
        self.refresh_sync();
        // Display update completes at this tick (frame boundary
        // simplification documented in the module doc).
        if self.udr && self.lcden() {
            self.udr = false;
            self.udd = true;
            self.sof = true;
        }
        self.evaluate(sys);
    }

    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr,
            0x04 => self.fcr,
            0x08 => self.sr_value(),
            0x0C => 0, // CLR is write-only
            _ => match Self::ram_index(offset) {
                Some(i) => self.ram[i],
                None => 0,
            },
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => self.cr = value & CR_MASK,
            0x04 => {
                self.fcr = value & FCR_MASK;
                // Hardware clears FCRSF on the FCR write; it re-sets
                // after the LCDCLK-domain synchronisation (modelled
                // as FCR_SYNC_TICKS on the instruction clock).
                self.fcrsf = false;
                self.fcr_sync_pending = true;
                self.fcr_sync_at = instruction_count().wrapping_add(FCR_SYNC_TICKS);
            }
            0x08 => {
                // Only UDR (bit 2) is guest-writable in SR: setting
                // it requests the display update (and starts a fresh
                // transfer, dropping UDD). Writing 0 is a no-op.
                if value & SR_UDR != 0 {
                    if !self.udr {
                        self.udd = false;
                    }
                    self.udr = true;
                }
            }
            0x0C => {
                if value & CLR_UDDC != 0 { self.udd = false; }
                if value & CLR_SOFC != 0 { self.sof = false; }
            }
            _ => {
                if let Some(i) = Self::ram_index(offset) {
                    // LCD_RAM is write-protected while an update is
                    // pending (UDR=1) — writes are dropped.
                    if !self.udr {
                        self.ram[i] = value;
                    }
                }
            }
        }
        self.evaluate(sys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn bump(n: u64) {
        crate::system::INSTRUCTION_COUNT.fetch_add(n, Ordering::Relaxed);
    }

    #[test]
    fn reset_values_match_svd() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Lcd::new("LCD").unwrap();
        assert!(boxed.as_any_mut().downcast_mut::<Lcd>().is_some());
        assert_eq!(boxed.read(&sys, 0x00), 0, "CR reset");
        assert_eq!(boxed.read(&sys, 0x04), 0, "FCR reset");
        assert_eq!(boxed.read(&sys, 0x08), SR_FCRSF, "SR reset = FCRSF only (SVD 0x20)");
        assert_eq!(boxed.read(&sys, 0x0C), 0, "CLR reads 0");
        assert_eq!(boxed.read(&sys, 0x14), 0, "RAM0 reset");
        assert_eq!(boxed.read(&sys, 0x50), 0, "RAM15 reset");
        assert!(Lcd::new("LCD1").is_none(), "exact-name claim");
        assert!(Lcd::new("TSC").is_none());
    }

    #[test]
    fn cr_fcr_masks_and_ens_rdy_follow_lcden() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Lcd::new("LCD").unwrap();
        boxed.write(&sys, 0x00, 0xFFFF_FFFF);
        assert_eq!(boxed.read(&sys, 0x00), CR_MASK, "CR stores defined bits only");
        let sr = boxed.read(&sys, 0x08);
        assert_ne!(sr & SR_ENS, 0, "ENS mirrors LCDEN=1");
        assert_ne!(sr & SR_RDY, 0, "RDY mirrors LCDEN=1");
        boxed.write(&sys, 0x04, 0xFFFF_FFFF);
        assert_eq!(boxed.read(&sys, 0x04), FCR_MASK, "FCR stores defined bits only");
        boxed.write(&sys, 0x00, 0);
        let sr = boxed.read(&sys, 0x08);
        assert_eq!(sr & (SR_ENS | SR_RDY), 0, "ENS/RDY drop with LCDEN=0");
    }

    #[test]
    fn fcr_sync_re_sets_after_delay() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Lcd::new("LCD").unwrap();
        boxed.write(&sys, 0x04, 0x7 << 10); // CC field, LCD disabled (HAL order)
        assert_eq!(boxed.read(&sys, 0x08) & SR_FCRSF, 0, "FCRSF cleared by the FCR write");
        bump(FCR_SYNC_TICKS + 1);
        assert_ne!(boxed.read(&sys, 0x08) & SR_FCRSF, 0, "FCRSF re-set after sync delay");
    }

    #[test]
    fn udr_update_flow_ram_protection_and_clr_irq() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Lcd::new("LCD").unwrap();
        // Enable LCD + UDD/SOF interrupts, let FCRSF settle.
        boxed.write(&sys, 0x04, FCR_SOFIE | FCR_UDDIE);
        boxed.write(&sys, 0x00, 1); // LCDEN
        // RAM roundtrip (UDR=0: writable), incl. the last word.
        boxed.write(&sys, 0x14, 0xDEAD_BEEF);
        boxed.write(&sys, 0x50, 0x1234_5678);
        assert_eq!(boxed.read(&sys, 0x14), 0xDEAD_BEEF, "RAM0 roundtrip");
        assert_eq!(boxed.read(&sys, 0x50), 0x1234_5678, "RAM15 roundtrip");
        // Request the update: UDR sets, RAM writes are now dropped.
        boxed.write(&sys, 0x08, SR_UDR);
        let sr = boxed.read(&sys, 0x08);
        assert_ne!(sr & SR_UDR, 0, "UDR set by guest write");
        assert_eq!(sr & SR_UDD, 0, "UDD clear while update pending");
        boxed.write(&sys, 0x14, 0xFFFF_FFFF);
        assert_eq!(boxed.read(&sys, 0x14), 0xDEAD_BEEF, "RAM write protected while UDR=1");
        // Writing SR with UDR=0 does not cancel the request.
        boxed.write(&sys, 0x08, 0);
        assert_ne!(boxed.read(&sys, 0x08) & SR_UDR, 0, "UDR clear is hardware-owned");
        // The tick completes the update: UDD+SOF set, IRQ49 pends.
        boxed.tick(&sys);
        let sr = boxed.read(&sys, 0x08);
        assert_eq!(sr & SR_UDR, 0, "UDR cleared by hardware at completion");
        assert_ne!(sr & SR_UDD, 0, "UDD set at completion");
        assert_ne!(sr & SR_SOF, 0, "SOF set at the frame boundary");
        assert!(sys.p.nvic.borrow().irq_pending(LCD_IRQ), "UDDIE/SOFIE pend IRQ49");
        // RAM writable again; CLR drops the flags and the IRQ line.
        boxed.write(&sys, 0x0C, CLR_UDDC | CLR_SOFC);
        assert_eq!(boxed.read(&sys, 0x08) & (SR_UDD | SR_SOF), 0, "CLR clears UDD/SOF");
        assert!(!sys.p.nvic.borrow().irq_pending(LCD_IRQ), "CLR re-evaluates IRQ49 low");
        boxed.write(&sys, 0x14, 0x0BAD_F00D);
        assert_eq!(boxed.read(&sys, 0x14), 0x0BAD_F00D, "RAM writable after completion");
    }

    #[test]
    fn udr_stays_pending_while_disabled() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Lcd::new("LCD").unwrap();
        boxed.write(&sys, 0x08, SR_UDR);
        boxed.tick(&sys);
        assert_ne!(boxed.read(&sys, 0x08) & SR_UDR, 0, "no update completes with LCDEN=0");
        boxed.write(&sys, 0x00, 1); // LCDEN
        boxed.tick(&sys);
        let sr = boxed.read(&sys, 0x08);
        assert_eq!(sr & SR_UDR, 0, "update completes once enabled");
        assert_ne!(sr & SR_UDD, 0, "UDD set after enabled completion");
    }
}
