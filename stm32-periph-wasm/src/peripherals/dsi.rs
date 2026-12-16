use crate::system::{instruction_count, System};
use super::Peripheral;
use std::collections::HashMap;

// DSI host (DSI/DSIHOST @0x40016C00, IRQ98) and MDIOS
// (@0x40017800, IRQ109). Present in the F767/F769 SVDs (F469
// spells DSIHOST, WPCR numbering shifted by one name only) but
// previously benign-0 unclaimed (§244 claim-store skeleton).
//
// Completion layer (this lane; law = ST HAL stm32f7xx_hal_dsi.c
// init/write sequences, which poll exactly these sources before
// any panel traffic):
// - WISR status composed: RRS after WRPCR.REGEN settle, PLLLS
//   after WRPCR.PLLEN settle (needs REGEN ready), BUSY while
//   either is settling; RRIF/PLLLIF latch on completion, PLLUIF
//   on losing lock; WIFCR w1c clears flags at their WISR bit
//   positions (TEIF0/ERIF1/PLLLIF9/PLLUIF10/RRIF13), never the
//   RRS/PLLLS status bits. WISR writes ignored, WIFCR reads 0.
// - GPSR composed idle 0x15 (CMDFE|PWRFE|PRDFE; the F469 SVD
//   reset value — the F7 SVD omits the reset): instant-completion
//   model, GHCR/GPDR writes always accepted, FIFOs never fill.
// - PSR composed from PCTLR (DEN1/CKE2) + PCONFR.NL + ULPS state:
//   stop bits PSS0/PSS1/PSSC, UAN bits invert the PUCR-requested
//   ULPS state (PUCR URCL0/UECL1/URDL2/UEDL3 are HW-cleared
//   trigger bits: consumed on write, read back 0).
// - ISR0/ISR1 latch bits; FIR0/FIR1 writes force the matching
//   ISR bits; ISR writes clear w1c. IRQ98 pends on
//   (WISR&WIER)|(ISR0&IER0)|(ISR1&IER1).
// - Settle windows are instruction-cycle model constants
//   (REG 2k, PLL 20k ~12/119 us at 168 MHz): HAL inserts a 1 ms
//   delay before polling PLLLS and polls RRS with a 1 s timeout,
//   so any window well under those is completion-equivalent.
// All other registers store verbatim (skeleton law kept).
//
// Documented remaining store — panel datapath (frontend
// component concern, no engine peer exists): generic/DCS reads
// returning panel bytes (HAL_DSI_Read waits GPSR.PRDFE==0, which
// never asserts without a panel), TEIF/ERIF generation (no
// panel TE pin, no video refresh engine), video-mode pixel
// output to a DSI panel, EoTp/BTA wire behaviour. A no-panel
// HAL guest times out in LongRead exactly as on a panel-less
// board; init + write-only command sequences complete.
//
// Reset census (F767 SVD): DSI_VR@0x00 = 0x3133302A (read-only),
// DSI_WPCR4@0x424 = 0x3133302A, others compose/store from 0.
pub const DSI_IRQ: i32 = 98;
const REG_SETTLE: u64 = 2_000;
const PLL_SETTLE: u64 = 20_000;
// WISR flag bits (latch-able, WIFCR-clearable at same positions).
const WIF_TEIF: u32 = 1 << 0;
const WIF_ERIF: u32 = 1 << 1;
const WIF_BUSY: u32 = 1 << 2;
const WIF_PLLLS: u32 = 1 << 8;
const WIF_PLLLIF: u32 = 1 << 9;
const WIF_PLLUIF: u32 = 1 << 10;
const WIF_RRS: u32 = 1 << 12;
const WIF_RRIF: u32 = 1 << 13;
const WIF_FLAG_MASK: u32 = WIF_TEIF | WIF_ERIF | WIF_PLLLIF | WIF_PLLUIF | WIF_RRIF;

pub struct DsiHost {
    store: HashMap<u32, u32>,
    /// Latched WISR interrupt flags (RRIF/PLLLIF/PLLUIF; TEIF/ERIF
    /// possible positions, never set without a panel/refresh).
    wisr_flags: u32,
    isr0: u32,
    isr1: u32,
    reg_ready: bool,
    reg_deadline: Option<u64>,
    pll_locked: bool,
    pll_deadline: Option<u64>,
    ulps_clock: bool,
    ulps_data: bool,
}

impl DsiHost {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "DSI" || name == "DSIHOST" {
            let mut store = HashMap::new();
            store.insert(0x00, 0x3133_302Au32); // DSI_VR
            store.insert(0x424, 0x3133_302Au32); // DSI_WPCR4 (F469 WPCR3)
            Some(Box::new(Self {
                store,
                wisr_flags: 0,
                isr0: 0,
                isr1: 0,
                reg_ready: false,
                reg_deadline: None,
                pll_locked: false,
                pll_deadline: None,
                ulps_clock: false,
                ulps_data: false,
            }))
        } else { None }
    }

    fn stored(&self, off: u32) -> u32 {
        self.store.get(&off).copied().unwrap_or(0)
    }

    /// Settle regulator/PLL deadlines against the instruction
    /// clock and latch completion flags. Called from tick() and
    /// lazily from the WISR read path (tight HAL poll loops read
    /// inside a step slice, before any tick runs).
    fn refresh(&mut self, sys: &System) {
        let now = instruction_count();
        let wrupcr = self.stored(0x430);
        let regen = wrupcr & (1 << 24) != 0;
        let pllen = wrupcr & 1 != 0;
        if !regen {
            if self.reg_ready || self.reg_deadline.is_some() {
                self.reg_ready = false;
                self.reg_deadline = None;
            }
            if self.pll_locked {
                self.pll_locked = false;
                self.wisr_flags |= WIF_PLLUIF;
            }
            self.pll_deadline = None;
        } else if !self.reg_ready {
            match self.reg_deadline {
                None => self.reg_deadline = Some(now + REG_SETTLE),
                Some(t) if now >= t => {
                    self.reg_ready = true;
                    self.reg_deadline = None;
                    self.wisr_flags |= WIF_RRIF;
                }
                _ => {}
            }
        }
        if pllen && self.reg_ready && !self.pll_locked {
            match self.pll_deadline {
                None => self.pll_deadline = Some(now + PLL_SETTLE),
                Some(t) if now >= t => {
                    self.pll_locked = true;
                    self.pll_deadline = None;
                    self.wisr_flags |= WIF_PLLLIF;
                }
                _ => {}
            }
        } else if !pllen {
            if self.pll_locked {
                self.wisr_flags |= WIF_PLLUIF;
            }
            self.pll_locked = false;
            self.pll_deadline = None;
        }
        self.pend_check(sys);
    }

    fn wisr_composed(&self) -> u32 {
        let wrupcr = self.stored(0x430);
        let busy = (wrupcr & (1 << 24) != 0 && !self.reg_ready)
            || (wrupcr & 1 != 0 && wrupcr & (1 << 24) != 0 && !self.pll_locked);
        (self.wisr_flags & WIF_FLAG_MASK)
            | if self.reg_ready { WIF_RRS } else { 0 }
            | if self.pll_locked { WIF_PLLLS } else { 0 }
            | if busy { WIF_BUSY } else { 0 }
    }

    fn psr_composed(&self) -> u32 {
        let den = self.stored(0xA0) & (1 << 1) != 0; // PCTLR.DEN
        let cke = self.stored(0xA0) & (1 << 2) != 0; // PCTLR.CKE
        let nl = self.stored(0xA4) & 3; // PCONFR.NL (0 = one lane)
        (if cke && den && !self.ulps_clock { 1 << 2 } else { 0 }) // PSSC
            | if !self.ulps_clock { 1 << 3 } else { 0 } // UANC
            | if den && !self.ulps_data { 1 << 4 } else { 0 } // PSS0
            | if !self.ulps_data { 1 << 5 } else { 0 } // UAN0
            | if den && nl >= 1 && !self.ulps_data { 1 << 7 } else { 0 } // PSS1
            | if !self.ulps_data { 1 << 8 } else { 0 } // UAN1
    }

    fn pend_check(&self, sys: &System) {
        let hot = (self.wisr_composed() & self.stored(0x408) != 0)
            || (self.isr0 & self.stored(0xC4) != 0)
            || (self.isr1 & self.stored(0xC8) != 0);
        if hot {
            sys.p.nvic.borrow_mut().set_intr_pending(DSI_IRQ);
        }
    }
}

impl Peripheral for DsiHost {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        match offset & !3 {
            0x40C => { self.refresh(sys); self.wisr_composed() }
            0x410 => 0, // WIFCR write-only flag clear
            0x74 => 0x15, // GPSR idle: CMDFE|PWRFE|PRDFE
            0xB0 => self.psr_composed(),
            0xBC => self.isr0,
            0xC0 => self.isr1,
            off => self.stored(off),
        }
    }
    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        let off = offset & !3;
        match off {
            0x00 => {} // DSI_VR read-only version
            0x40C | 0x74 | 0xB0 => {} // read-only status registers
            0x410 => { self.wisr_flags &= !(value & WIF_FLAG_MASK); }
            0xBC => { self.isr0 &= !value; }
            0xC0 => { self.isr1 &= !value; }
            0xD8 => { self.isr0 |= value; self.store.insert(off, value); self.pend_check(sys); }
            0xDC => { self.isr1 |= value; self.store.insert(off, value); self.pend_check(sys); }
            0x408 | 0xC4 | 0xC8 => { self.store.insert(off, value); self.refresh(sys); }
            0x430 => { self.store.insert(off, value); self.refresh(sys); }
            0xA8 => {
                // PUCR ULPS requests are HW-cleared triggers: act on
                // the write, read back 0 (HAL ULPM entry checks read 0).
                if value & (1 << 0) != 0 { self.ulps_clock = true; }
                if value & (1 << 2) != 0 { self.ulps_data = true; }
                if value & (1 << 1) != 0 { self.ulps_clock = false; }
                if value & (1 << 3) != 0 { self.ulps_data = false; }
                self.store.insert(off, 0);
            }
            _ => { self.store.insert(off, value); }
        }
    }
    fn tick(&mut self, sys: &System) {
        self.refresh(sys);
    }
}

/// MDIOS (media independent interface) skeleton: same verbatim
/// store law, all SVD resets 0 (stm32f767.svd census).
pub struct Mdios {
    store: HashMap<u32, u32>,
}

impl Mdios {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "MDIOS" {
            Some(Box::new(Self { store: HashMap::new() }))
        } else { None }
    }
}

impl Peripheral for Mdios {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        self.store.get(&(offset & !3)).copied().unwrap_or(0)
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        self.store.insert(offset & !3, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dsi_mdios_skeleton_resets_and_stores() {
        let sys = crate::system::test_dummy_system();
        let mut d = DsiHost::new("DSI").unwrap();
        assert!(DsiHost::new("DSIHOST").is_some());
        assert!(DsiHost::new("MDIOS").is_none());
        let d = d.as_any_mut().downcast_mut::<DsiHost>().unwrap();
        assert_eq!(d.read(&sys, 0x00), 0x3133_302A, "DSI_VR SVD reset");
        assert_eq!(d.read(&sys, 0x424), 0x3133_302A, "DSI_WPCR4 SVD reset");
        assert_eq!(d.read(&sys, 0x04), 0, "DSI_CR reset 0");
        d.write(&sys, 0x00, 0xFFFF_FFFF);
        assert_eq!(d.read(&sys, 0x00), 0x3133_302A, "DSI_VR write ignored");
        d.write(&sys, 0x04, 0x1234);
        assert_eq!(d.read(&sys, 0x04), 0x1234, "DSI_CR store roundtrip");

        let mut m = Mdios::new("MDIOS").unwrap();
        assert!(Mdios::new("DSI").is_none());
        let m = m.as_any_mut().downcast_mut::<Mdios>().unwrap();
        assert_eq!(m.read(&sys, 0x00), 0, "MDIOS_CR reset 0");
        m.write(&sys, 0x00, 0xABCD);
        assert_eq!(m.read(&sys, 0x00), 0xABCD, "MDIOS_CR store roundtrip");
    }

    fn adv(n: u64) {
        crate::system::INSTRUCTION_COUNT.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
    }

    // HAL_DSI_Init poll 1+2 (stm32f7xx_hal_dsi.c:363/389): REGEN ->
    // WISR.RRS, then PLLEN -> WISR.PLLLS after settle; RRIF/PLLLIF
    // latch on completion; PLLEN drop loses PLLLS and sets PLLUIF.
    #[test]
    fn dsi_regulator_ready_and_pll_lock_after_settle() {
        let sys = crate::system::test_dummy_system();
        let mut d = DsiHost::new("DSI").unwrap();
        let d = d.as_any_mut().downcast_mut::<DsiHost>().unwrap();
        let wisr = |d: &mut DsiHost| d.read(&sys, 0x40C);
        assert_eq!(wisr(d) & (1 << 12), 0, "RRS clear at reset");
        // REGEN (WRPCR bit24): ready only after the settle window.
        d.write(&sys, 0x430, 1 << 24);
        assert_eq!(wisr(d) & (1 << 12), 0, "RRS clear during regulator settle");
        adv(100_000);
        d.tick(&sys);
        assert_ne!(wisr(d) & (1 << 12), 0, "RRS set after regulator settle");
        assert_ne!(wisr(d) & (1 << 13), 0, "RRIF latched on regulator ready");
        // PLLEN with NDIV/IDF/ODF programmed: lock after settle.
        d.write(&sys, 0x430, (1 << 24) | (10 << 2) | (1 << 11) | 1);
        assert_eq!(wisr(d) & (1 << 8), 0, "PLLLS clear during PLL settle");
        adv(100_000);
        d.tick(&sys);
        assert_ne!(wisr(d) & (1 << 8), 0, "PLLLS set after PLL settle");
        assert_ne!(wisr(d) & (1 << 9), 0, "PLLLIF latched on lock");
        // PLLEN drop: lock lost, PLLUIF latched, RRIF/RRS unaffected.
        d.write(&sys, 0x430, 1 << 24);
        assert_eq!(wisr(d) & (1 << 8), 0, "PLLLS drops with PLLEN");
        assert_ne!(wisr(d) & (1 << 10), 0, "PLLUIF latched on unlock");
        assert_ne!(wisr(d) & (1 << 12), 0, "RRS unaffected by PLLEN drop");
    }

    // GPSR idle law (F469 SVD reset 0x15): CMDFE|PWRFE|PRDFE set,
    // FIFO-full and RCB clear; GPSR is read-only. PSR stop states
    // follow PCTLR DEN|CKE + PCONFR.NL (HAL init poll 3); ULPS
    // request/exit bits move UAN/PSS (Enter/ExitULPM polls).
    #[test]
    fn dsi_gpsr_empty_and_psr_stop_and_ulps_states() {
        let sys = crate::system::test_dummy_system();
        let mut d = DsiHost::new("DSIHOST").unwrap();
        let d = d.as_any_mut().downcast_mut::<DsiHost>().unwrap();
        assert_eq!(d.read(&sys, 0x74), 0x15, "GPSR idle: CMDFE|PWRFE|PRDFE");
        d.write(&sys, 0x74, 0xFFFF_FFFF);
        assert_eq!(d.read(&sys, 0x74), 0x15, "GPSR writes ignored (read-only status)");
        // GHCR write accepted instantly (completion model): FIFO stays empty.
        d.write(&sys, 0x6C, 0x0000_1234);
        assert_eq!(d.read(&sys, 0x74) & 1, 1, "CMDFE still set after GHCR write");
        // PSR: nothing enabled -> no stop states, UAN bits set (not in ULPS).
        let psr = d.read(&sys, 0xB0);
        assert_eq!(psr & (1 << 2), 0, "PSSC clear while CKE=0");
        assert_eq!(psr & (1 << 4), 0, "PSS0 clear while DEN=0");
        assert_ne!(psr & (1 << 5), 0, "UAN0 set at reset (not in ULPS)");
        // NL=1 (two data lanes) + DEN|CKE: PSS0|PSS1|PSSC.
        d.write(&sys, 0xA4, 1); // PCONFR.NL = 1
        d.write(&sys, 0xA0, (1 << 1) | (1 << 2)); // PCTLR DEN|CKE
        let psr = d.read(&sys, 0xB0);
        assert_ne!(psr & (1 << 2), 0, "PSSC set with DEN|CKE");
        assert_ne!(psr & (1 << 4), 0, "PSS0 set with DEN");
        assert_ne!(psr & (1 << 7), 0, "PSS1 set with DEN and NL=1");
        // NL=0 (one data lane): PSS1 drops, PSS0 stays.
        d.write(&sys, 0xA4, 0);
        let psr = d.read(&sys, 0xB0);
        assert_eq!(psr & (1 << 7), 0, "PSS1 clear with NL=0");
        assert_ne!(psr & (1 << 4), 0, "PSS0 stays with NL=0");
        // ULPS enter on data lanes: UAN0/PSS0 drop; exit restores.
        d.write(&sys, 0xA8, 1 << 2); // PUCR.URDL
        let psr = d.read(&sys, 0xB0);
        assert_eq!(psr & (1 << 5), 0, "UAN0 clear in data ULPS");
        assert_eq!(psr & (1 << 4), 0, "PSS0 clear in data ULPS");
        d.write(&sys, 0xA8, 1 << 3); // PUCR.UEDL
        let psr = d.read(&sys, 0xB0);
        assert_ne!(psr & (1 << 5), 0, "UAN0 restored on ULPS exit");
        assert_ne!(psr & (1 << 4), 0, "PSS0 restored on ULPS exit");
    }

    // FIR force -> ISR latch -> IRQ98 pend (IER-gated); ISR w1c
    // clear; WIFCR clears wrapper flags at their WISR positions
    // without touching the RRS/PLLLS status bits.
    #[test]
    fn dsi_fir_latches_isr_w1c_and_wifcr_clears_flags() {
        let sys = crate::system::test_dummy_system();
        let mut d = DsiHost::new("DSI").unwrap();
        let d = d.as_any_mut().downcast_mut::<DsiHost>().unwrap();
        // Force with IER clear: ISR latches, no pend.
        d.write(&sys, 0xD8, 1 << 2); // FIR0.AE2
        assert_ne!(d.read(&sys, 0xBC) & (1 << 2), 0, "FIR0 latches ISR0 bit2");
        assert!(!sys.p.nvic.borrow().irq_pending(98), "no pend while IER0=0");
        // Enable: pend asserts.
        d.write(&sys, 0xC4, 1 << 2); // IER0.AE2IE
        assert!(sys.p.nvic.borrow().irq_pending(98), "IRQ98 pends on ISR0&IER0");
        // ISR1 force + w1c clear discipline.
        d.write(&sys, 0xDC, 1 << 4); // FIR1.CRCE
        assert_ne!(d.read(&sys, 0xC0) & (1 << 4), 0, "FIR1 latches ISR1 bit4");
        d.write(&sys, 0xBC, 0); // w1c with 0: nothing clears
        assert_ne!(d.read(&sys, 0xBC) & (1 << 2), 0, "ISR0 w1c-0 keeps bit");
        d.write(&sys, 0xBC, 1 << 2);
        assert_eq!(d.read(&sys, 0xBC) & (1 << 2), 0, "ISR0 w1c clears bit2");
        // Wrapper flags: settle both, then WIFCR-clear each flag.
        // (REGEN+PLLEN in one write: PLL settle starts only once the
        // regulator is ready, so two settle windows elapse.)
        d.write(&sys, 0x430, (1 << 24) | 1);
        adv(200_000);
        d.tick(&sys);
        adv(200_000);
        d.tick(&sys);
        let w = d.read(&sys, 0x40C);
        assert_ne!(w & (1 << 13), 0, "RRIF set");
        assert_ne!(w & (1 << 9), 0, "PLLLIF set");
        d.write(&sys, 0x410, (1 << 9) | (1 << 13)); // WIFCR CPLLLIF|CRRIF
        let w = d.read(&sys, 0x40C);
        assert_eq!(w & (1 << 9), 0, "PLLLIF cleared by WIFCR");
        assert_eq!(w & (1 << 13), 0, "RRIF cleared by WIFCR");
        assert_ne!(w & (1 << 8), 0, "PLLLS status survives flag clear");
        assert_ne!(w & (1 << 12), 0, "RRS status survives flag clear");
        assert_eq!(d.read(&sys, 0x410), 0, "WIFCR reads 0 (write-only clear)");
    }
}
