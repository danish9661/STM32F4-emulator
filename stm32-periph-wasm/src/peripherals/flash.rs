use crate::system::System;
use super::Peripheral;

// F407 flash layout (1 MB): 4x16KB + 1x64KB + 7x128KB
pub const FLASH_BASE: u32 = 0x0800_0000;
pub const FLASH_SIZE: u32 = 0x0010_0000;

fn sector_range(sector: u32) -> Option<(u32, u32)> {
    let (start, len) = match sector {
        0..=3 => (FLASH_BASE + sector * 0x4000, 0x4000),
        4 => (FLASH_BASE + 4 * 0x4000, 0x10000),
        5..=11 => (FLASH_BASE + 0x20000 + (sector - 5) * 0x20000, 0x20000),
        _ => return None,
    };
    Some((start, len))
}

// Boot state matches hardware: CR reads back 0x80000000 (LOCK set), so the
// flash is LOCKED until the firmware performs the KEYR unlock sequence.
pub struct Flash {
    acr: u32,
    keyr: u32,
    optkeyr: u32,
    sr: u32,
    cr: u32,
    optcr: u32,
    optcr1: u32,
    flash_locked: bool,
    opt_locked: bool,
    cr_psize: u32,
    erase_pending: bool,
    /// Mass-erase-in-progress countdown (MER + STRT latches BSY for a
    /// width-scaled window, not instantly: a 1 MB array erases slower
    /// than a 16 KB sector — the observable contract is BSY-then-EOP
    /// with MER taking longer than SER). Ticked down by `tick()`;
    /// `flash_erase_applied` (JS confirm) still completes it early.
    mer_ticks_left: u32,
    /// STM32L4 layout (set_l4_layout, flipped by the mod.rs
    /// SVD-content hook when the FLASH block defines PDKEYR): seats
    /// shift by one word (PDKEYR@4 KEYR@8 OPTKEYR@C SR@0x10 CR@0x14)
    /// and erase is page-based (PER + PNB[10:3] 2 KB pages, BKER
    /// bank select, MER1/MER2 per-bank mass erase) instead of the
    /// F4 sector map. The L4 CR lock bits (LOCK31/OPTLOCK30) compose
    /// on read from the same latches the F4 path uses.
    l4_layout: bool,
    pd_unlocked: bool,
    optr: u32,
    eccr: u32,
    /// PCROP1SR/ER, WRP1AR/BR, PCROP2SR/ER, WRP2AR/BR @0x24..0x50
    /// (verbatim store behind OPTLOCK; SVD reset values).
    pcrop_wrp: [u32; 8],
    /// block defining FLASH_PDKEYR): PDKEYR@0x04 / KEYR@0x08 /
    /// OPTKEYR@0x0C / SR@0x10 / CR@0x14 / OPTR@0x20 instead of the F4
    /// KEYR@0x04 / OPTKEYR@0x08 / SR@0x0C / CR@0x10 / OPTCR@0x14 map.
    /// SR bit positions (EOP0/WRPERR4/PGAERR5/PGSERR7/BSY16) and the
    /// CR LOCK bit (31) + key values are shared, so only the seats move;
    /// PDKEYR gets its own key-sequence slot (power-down unlock) whose
    /// completion also clears LOCK in this model (documented: silicon
    /// gates programming on both unlocks; KEYR alone is what firmware
    /// sequences against, and either completion must unstick CR.LOCK
    /// readback for HAL drivers that only run one of them).
    g4_layout: bool,
    pdkeyr: u32,
    /// STM32L0 layout (set_l0_layout, flipped by the mod.rs
    /// SVD-content hook when the FLASH/"Flash" block defines
    /// PEKEYR — L052-unique in the vendor census): seats ACR@0x00
    /// PECR@0x04 PDKEYR@0x08 PEKEYR@0x0C PRGKEYR@0x10 OPTKEYR@0x14
    /// SR@0x18 OPTR@0x1C. PECR lock bits compose on read from the
    /// shared latches (PELOCK@0 = flash_locked, PRGLOCK@1 =
    /// !prg_unlocked, OPTLOCK@2 = opt_locked; reset reads 0x7).
    /// PECR.ERASE/PROG page programming is a documented store
    /// (mode bits store; the CR-driven erase queues do not apply
    /// to the L0 PECR matrix).
    l0_layout: bool,
    pecr: u32,
    prgkeyr: u32,
    prg_unlocked: bool,
    /// F1 layout flip (SVD-content detection in mod.rs: a FLASH block
    /// defining AR+WRPR and no OPTCR). F1 seats: CR@0x10 (LOCK7/STRT6/
    /// PER2/MER1/OPG0 — no PG/PSIZE/SNB), AR@0x14, OBR@0x1C, WRPR@0x20;
    /// SR bits BSY0/PGERR1/WRPRTERR4/EOP5. Canonical internal state
    /// stays F4-shaped (sr BSY=16/EOP=0/WRPERR=4/PGSERR=7, cr bit0 =
    /// program-enable in both families); translation happens at the
    /// F1 read/write boundary. Erases queue through the same
    /// `queue_flash_erase` path the JS driver applies. Off = F4.
    f1_layout: bool,
    /// F1-only seats (stored at F1 positions): AR (page/program
    /// address), OBR (option-byte status), WRPR (write-protect bits,
    /// one per 4 KB block — F1 repo semantics: bit set = protected,
    /// reset 0 = nothing protected), KEYR two-step state (the F4 arm
    /// derives it from the stored `keyr` value instead).
    f1_ar: u32,
    f1_obr: u32,
    f1_wrpr: u32,
    f1_key_step: u8,
    /// STM32H743 reseating (stm32h743.svd Flash @0x52002000; set from
    /// SVD content by `from_svd` — name "Flash" at the H7 base).
    /// Bank-1 seats: ACR@0x00, KEYR1@0x04, OPTKEYR@0x08 (coincide with
    /// canonical), CR1@0x0C, SR1@0x10, CCR1@0x14, OPTCR@0x18; all
    /// further seats (OPTSR_CUR/PRG@0x1C/0x20, OPTCCR, PRAR/SCAR/WPSN,
    /// BOOT, CRC/ECC windows, and the whole bank-2 mirror @0x100+)
    /// store verbatim in `h7_store` with no modeled semantics.
    /// Canonical fields keep F4 bit positions (PG@0/SER@1/MER@2/
    /// SNB@3-6/PSIZE@8-9/STRT@16/LOCK@31 in cr; EOP@0/WRPERR@4/
    /// PGAERR@5/PGSERR@7/BSY@16 in sr); the H7 layer translates at
    /// the register boundary (CR1 PG1@1/SER1@2/BER1@3/PSIZE1@4-5/
    /// START1@7/SNB1@8-10 compose into canonical cr; SR1 BSY1@0/
    /// EOP1@16/WRPERR1@17/PGSERR1@18 compose out of canonical sr).
    /// Off = F4/F3 seats, byte-identical.
    h7_layout: bool,
    h7_cr1: u32,
    h7_optcr: u32,
    h7_store: std::collections::HashMap<u32, u32>,
    /// STM32WB55 reseating (stm32wb55xx.svd Flash @0x58004000): ACR@0x00,
    /// KEYR@0x08, OPTKEYR@0x0C, SR@0x10, CR@0x14, ECCR@0x18, OPTR@0x20,
    /// PCROP/WRP/IPCCBR/C2ACR/C2SR/C2CR/SFR/SRRVR tail stored verbatim
    /// in `wb_store`. ACR is real storage — Flipper's clock init writes
    /// LATENCY=3 and polls it back, which spun forever against the old
    /// benign hole (reads 0). CR LOCK@31 is live from the latch; START
    /// latches EOP only (WB erase/program queues are the updater's
    /// business, not modeled here).
    wb_layout: bool,
    wb_store: std::collections::HashMap<u32, u32>,
    /// STM32U5 reseating (stm32u585.svd FLASH @0x40022000; set from SVD
    /// content by `from_svd` — FLASH_OPTR + FLASH_SECWM1R1 present).
    /// Seats: ACR@0x00, NSKEYR@0x08, SECKEYR@0x0C, OPTKEYR@0x10,
    /// PDKEY1R@0x18, PDKEY2R@0x1C, NSSR@0x20, SECSR@0x24, NSCR@0x28,
    /// SECCR@0x2C, ECCR@0x30, OPSR@0x34, OPTR@0x40, NSBOOTADD0R@0x44,
    /// NSBOOTADD1R@0x48, SECBOOTADD0R@0x4C, SECWM1R1@0x50, SECWM1R2@0x54,
    /// WRP1AR/BR@0x58/0x5C, SECWM2R1/R2@0x60/0x64, WRP2AR/BR@0x68/0x6C,
    /// OEM keys@0x70/0x74, SEC1BBR1..@0x80, PRIVCFGR@0xC4, PRIV1BBR*@0xD0.
    /// Verbatim word storage seeded with SVD reset values; KEYR writes
    /// with the canonical keys clear the NSCR/SECCR LOCK fields (the
    /// only sequenced semantics TF-M's unlock polls observe). SR BSY
    /// reads stored (0 = idle; guest flash ops complete via the JS
    /// erase/program path, not these registers).
    u5_layout: bool,
    u5_store: [u32; 64],
}

impl Default for Flash {
    fn default() -> Self {
        Self {
            acr: 0, keyr: 0, optkeyr: 0, sr: 0, cr: 0, optcr: 0x0FFF_AAED, optcr1: 0,
            flash_locked: true, opt_locked: true, cr_psize: 0, erase_pending: false,
            mer_ticks_left: 0,
            l4_layout: false, pd_unlocked: false,
            optr: 0xF000_0000, eccr: 0,
            pcrop_wrp: [0xFFFF_0000, 0x0FFF_0000, 0xFF00_FF00, 0xFF00_FF00,
                        0xFFFF_0000, 0xFFFF_0000, 0xFF00_FF00, 0xFF00_FF00],
            g4_layout: false, pdkeyr: 0,
            l0_layout: false, pecr: 0, prgkeyr: 0, prg_unlocked: false,
            f1_layout: false, f1_ar: 0, f1_obr: 0, f1_wrpr: 0, f1_key_step: 0,
            h7_layout: false, h7_cr1: 0, h7_optcr: 0,
            h7_store: std::collections::HashMap::new(),
            wb_layout: false,
            wb_store: std::collections::HashMap::new(),
            u5_layout: false,
            u5_store: [0; 64],
        }
    }
}

impl Flash {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // "Flash" = the STM32F767 ST-tool SVD spelling (same block).
        if name == "FLASH" || name == "FLASH_Trusted" || name == "Flash" { Some(Box::new(Self::default())) } else { None }
    }

    /// F1 layout flip (SVD-content detection in `from_svd` — a FLASH
    /// block defining AR+WRPR and no OPTCR). Seeds the F1 reset state
    /// (ACR=0x30, OBR=0x03FF_FFFF per the F1 repo model) on first flip.
    pub fn set_f1_layout(&mut self, v: bool) {
        self.f1_layout = v;
        if v {
            if self.acr == 0 { self.acr = 0x30; }
            if self.f1_obr == 0 { self.f1_obr = 0x03FF_FFFF; }
        }
    }
    pub fn f1_layout(&self) -> bool { self.f1_layout }
    /// Seed the ACR reset value from the map's SVD register
    /// resetValue (generic census seeding in mod.rs from_svd):
    /// most families reset ACR nonzero (G0/L4/WB55 0x600, G4
    /// 0x40601, H7 0x37 — H745 0x600, H5 0x13, F0/F3/F1 0x30,
    /// C0/U0 0x40600) while the canonical init is 0. No-op for a
    /// zero seed or when a layout flip already seeded (F1 0x30).
    /// U5-layout instances keep ACR in u5_store[0], seeded there.
    pub fn seed_acr_reset(&mut self, v: u32) {
        if v == 0 { return; }
        if self.u5_layout {
            if self.u5_store[0] == 0 { self.u5_store[0] = v; }
        } else if self.acr == 0 {
            self.acr = v;
        }
    }
    pub fn set_h7_layout(&mut self, v: bool) { self.h7_layout = v; }
    pub fn h7_layout(&self) -> bool { self.h7_layout }
    pub fn set_wb_layout(&mut self, v: bool) { self.wb_layout = v; }
    pub fn wb_layout(&self) -> bool { self.wb_layout }
    /// STM32U5 reseating flip (SVD-content detection in `from_svd`:
    /// FLASH_OPTR + FLASH_SECWM1R1). Seeds SVD reset values.
    pub fn set_u5_layout(&mut self, v: bool) {
        self.u5_layout = v;
        if v {
            self.u5_store = [0; 64];
            self.u5_store[0x28 / 4] = 0xC000_0000; // NSCR reset
            self.u5_store[0x2C / 4] = 0x8000_0000; // SECCR reset
            self.u5_store[0x44 / 4] = 0x0000_000F; // NSBOOTADD0R reset
            self.u5_store[0x50 / 4] = 0xFF00_FF00; // SECWM1R1 reset
            self.u5_store[0x54 / 4] = 0x0F00_0F00; // SECWM1R2 reset
        }
    }
    pub fn u5_layout(&self) -> bool { self.u5_layout }

    /// U5-layout word store read (GTZC judge predicate source: the
    /// §7.5.1 FLASH/FLASH_REG arms read SECWMxR1/SECBBx/PRIVCFGR from
    /// here — the same u5_store the register dispatch serves).
    pub(crate) fn u5_word(&self, offset: u32) -> u32 { self.u5_read(offset) }

    fn u5_read(&self, offset: u32) -> u32 {
        let idx = (offset / 4) as usize;
        if idx < self.u5_store.len() { self.u5_store[idx] } else { 0 }
    }

    fn u5_write(&mut self, offset: u32, value: u32) {
        let idx = (offset / 4) as usize;
        if idx >= self.u5_store.len() { return; }
        self.u5_store[idx] = value;
        // Canonical FLASH unlock keys (NSKEYR/SECKEYR share the F4
        // pair): correct sequence clears the LOCK field so HAL's
        // unlock check (LOCK==0) passes; wrong keys leave it set.
        match offset {
            0x08 if value == 0x4567_0123 || value == 0xCDEF_89AB => {
                self.u5_store[0x28 / 4] &= !0xC000_0000; // NSCR LOCK
            }
            0x0C if value == 0x4567_0123 || value == 0xCDEF_89AB => {
                self.u5_store[0x2C / 4] &= !0x8000_0000; // SECCR LOCK
            }
            _ => {}
        }
    }
    /// SVD-content layout flip (mod.rs from_svd): the map's FLASH defines
    /// FLASH_PDKEYR, so this controller speaks the G4 seat map.
    pub fn set_g4_layout(&mut self, g4: bool) {
        self.g4_layout = g4;
        if g4 {
            // OPTR storage starts at the F4 OPTCR reset word's RDP byte
            // shape (0xAA = level 0 in bits 7:0 on G4): seed RDP=0xAA so
            // rdp_level() reads 0 before any option programming.
            self.optcr = (self.optcr & !0xFF) | 0xAA;
        }
    }

    pub fn g4_layout(&self) -> bool { self.g4_layout }
    /// SVD-content layout flip (mod.rs from_svd): the map's FLASH
    /// block defines PDKEYR, so this instance speaks the L4 seat
    /// map + page erase instead of the F4 sector map.
    pub fn set_l4_layout(&mut self, v: bool) {
        self.l4_layout = v;
    }

    /// Whether this instance speaks the L4 map (detection pin).
    pub fn l4_layout(&self) -> bool {
        self.l4_layout
    }

    /// SVD-content layout flip (mod.rs from_svd): the map's FLASH
    /// block defines PEKEYR, so this instance speaks the L0 seat
    /// map (stm32l052.svd Flash @0x40022000).
    pub fn set_l0_layout(&mut self, v: bool) {
        self.l0_layout = v;
        if v {
            // OPTR SVD resetValue on L052 (RDP/window fields).
            self.optr = 0x00F8_0000;
        }
    }

    /// Whether this instance speaks the L0 map (detection pin).
    pub fn l0_layout(&self) -> bool {
        self.l0_layout
    }

    fn read_l0(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => self.acr,
            0x04 => (self.pecr & 0x000F_0718)
                | if self.flash_locked { 1 << 0 } else { 0 } // PELOCK
                | if self.prg_unlocked { 0 } else { 1 << 1 } // PRGLOCK
                | if self.opt_locked { 1 << 2 } else { 0 }, // OPTLOCK
            0x08 => self.pdkeyr,
            0x0C => self.keyr, // PEKEYR latch
            0x10 => self.prgkeyr,
            0x14 => self.optkeyr,
            0x18 => {
                // L0 SR: BSY@0 EOP@1 HVOFF@2 READY@3 WRPERR@8
                // PGAERR@9 SIZERR@10 (canonical internal bits
                // BSY16/EOP0/WRPERR4/PGAERR5/PGSERR7 translated).
                let busy = self.sr & (1 << 16) != 0;
                (if busy { 1 } else { 0 })
                    | if self.sr & 1 != 0 { 1 << 1 } else { 0 }
                    | if busy { 0 } else { (1 << 2) | (1 << 3) }
                    | if self.sr & (1 << 4) != 0 { 1 << 8 } else { 0 }
                    | if self.sr & (1 << 5) != 0 { 1 << 9 } else { 0 }
                    | if self.sr & (1 << 7) != 0 { 1 << 10 } else { 0 }
            }
            0x1C => self.optr,
            _ => 0,
        }
    }

    fn write_l0(&mut self, offset: u32, value: u32) {
        match offset {
            0x00 => {
                // ACR: LATENCY@0 PRFTEN@1 ICEN@2 SLEEP_PD@3 RUN_PD@4
                // DISAB_BUF@5 PRE_READ@6 (stm32l052xx.h fields).
                self.acr = value & 0x7F;
                crate::system::publish_flash_acr(self.acr);
            }
            // PECR mode/interrupt bits store (PROG@3 DATA@4 FIX@8
            // ERASE@9 FPRG@10 EOPIE@16 ERRIE@17 OBL_LAUNCH@18
            // HALF_ARRAY@19); lock bits are hardware state.
            0x04 => {
                self.pecr = value & 0x000F_0718;
            }
            0x08 => {
                // PDKEYR: 0x04152637 then 0xFAFBFCFD.
                if self.pdkeyr == 0x0415_2637 && value == 0xFAFB_FCFD {
                    self.pd_unlocked = true;
                } else if value != 0x0415_2637 && self.pdkeyr == 0x0415_2637 {
                    self.sr |= 1 << 7; // PGSERR (broken sequence)
                }
                self.pdkeyr = value;
            }
            0x0C => {
                // PEKEYR: 0x89ABCDEF then 0x02030405 clears PELOCK.
                if self.keyr == 0x89AB_CDEF && value == 0x0203_0405 {
                    self.flash_locked = false;
                } else if value != 0x89AB_CDEF && self.keyr == 0x89AB_CDEF {
                    self.sr |= 1 << 7;
                }
                self.keyr = value;
                self.refresh_programming();
            }
            0x10 => {
                // PRGKEYR: 0x8C9DAEBF then 0x13141516 clears PRGLOCK.
                if self.prgkeyr == 0x8C9D_AEBF && value == 0x1314_1516 {
                    self.prg_unlocked = true;
                } else if value != 0x8C9D_AEBF && self.prgkeyr == 0x8C9D_AEBF {
                    self.sr |= 1 << 7;
                }
                self.prgkeyr = value;
            }
            0x14 => {
                // OPTKEYR: 0xFBEAD9C8 then 0x24252627 (canonical
                // broken-sequence discipline: wrong 2nd key relocks).
                if self.optkeyr == 0xFBEA_D9C8 && value == 0x2425_2627 {
                    self.opt_locked = false;
                } else if value != 0xFBEA_D9C8 && self.optkeyr == 0xFBEA_D9C8 {
                    self.sr |= 1 << 7;
                    self.opt_locked = true;
                }
                self.optkeyr = value;
            }
            0x18 => {
                // SR w1c translated to canonical internal bits.
                if value & (1 << 1) != 0 { self.sr &= !1; }
                if value & (1 << 8) != 0 { self.sr &= !(1 << 4); }
                if value & (1 << 9) != 0 { self.sr &= !(1 << 5); }
                if value & (1 << 10) != 0 { self.sr &= !(1 << 7); }
                self.refresh_programming();
            }
            0x1C => {
                if self.opt_locked {
                    self.sr |= 1 << 4; // WRPERR
                } else {
                    self.optr = value;
                    self.sr |= 1 << 0; // EOP
                }
            }
            _ => {}
        }
    }

    /// Queue one erase range for the JS driver (shared F4/L4 tail
    /// of start_erase): BSY held until the driver confirms, mass
    /// erases stretch BSY across ticks.
    fn queue_range(&mut self, start: u32, len: u32, is_mass: bool) {
        self.erase_pending = true;
        self.sr |= 1 << 16; // BSY held until JS confirms the erase
        crate::system::queue_flash_erase(start, len);
        self.cr &= !(1 << 16); // clear STRT
        if is_mass {
            self.mer_ticks_left = 640;
        }
        self.refresh_programming();
    }


    /// KEYR/PDKEYR unlock sequence (shared keys 0x45670123 -> 0xCDEF89AB):
    /// completes the unlock; a wrong second key after a correct first
    /// latches PGSERR (the F4 arm's contract, kept for both key regs).
    fn write_unlock_key(&mut self, slot: &mut u32, value: u32) {
        if *slot == 0x45670123 && value == 0xCDEF89AB {
            self.flash_locked = false;
            self.cr &= !(1 << 31); // clear LOCK
        } else if value == 0x45670123 {
            // first half: no state change yet
        } else if *slot == 0x45670123 {
            self.sr |= 1 << 7; // PGSERR
        }
        *slot = value;
        self.refresh_programming();
    }


    /// F1 SR read composition: canonical sr (BSY16/EOP0/WRPERR4/
    /// PGSERR7) -> F1 seats (BSY0/PGERR1/WRPRTERR4/EOP5, RM0008 §6.3).
    fn f1_sr_read(&self) -> u32 {
        let mut v = 0u32;
        if self.sr & (1 << 16) != 0 { v |= 1 << 0; }  // BSY
        if self.sr & (1 << 7) != 0 { v |= 1 << 1; }   // PGERR
        if self.sr & (1 << 4) != 0 { v |= 1 << 4; }   // WRPRTERR
        if self.sr & 1 != 0 { v |= 1 << 5; }          // EOP
        v
    }

    /// F1 STRT rising-edge operation (RM0008 §6.4; F1 repo flash.rs):
    /// PER = 1 KB page erase (AR page-aligned down), MER = mass erase,
    /// OPG = program (no queue — stores gate via refresh_programming,
    /// OPG is CR bit 0 in both families). Wrong-address handling
    /// (F1 has no PSIZE/SNB at all):
    /// AR outside the flash array latches PGERR and queues nothing;
    /// a WRPR-protected 4 KB block latches WRPRTERR and queues nothing.
    fn f1_start_op(&mut self) {
        self.cr &= !(1 << 6); // STRT self-clears (repo semantics)
        let op = self.cr & 0b111;
        if op == 0 || self.erase_pending || self.sr & (1 << 16) != 0 {
            return;
        }
        let is_per = self.cr & (1 << 2) != 0;
        let is_mer = self.cr & (1 << 1) != 0;
        if !is_per && !is_mer {
            return; // OPG-only: programming, nothing to queue
        }
        let ar = self.f1_ar;
        let in_flash = ar >= FLASH_BASE && ar < FLASH_BASE + FLASH_SIZE;
        if !in_flash {
            self.sr |= 1 << 7; // canonical PGSERR -> F1 PGERR (SR bit 1)
            return;
        }
        let block = (ar - FLASH_BASE) >> 12;
        if block < 32 && (self.f1_wrpr >> block) & 1 != 0 {
            self.sr |= 1 << 4; // WRPRTERR (bit 4 in both families)
            return;
        }
        let range = if is_per {
            (ar & !0x3FF, 0x400) // 1 KB page containing AR
        } else {
            (FLASH_BASE, FLASH_SIZE) // MER (driver clamps to the loaded image)
        };
        self.erase_pending = true;
        self.sr |= 1 << 16; // canonical BSY until the JS confirm
        crate::system::queue_flash_erase(range.0, range.1);
        self.refresh_programming();
    }

    fn refresh_programming(&mut self) {
        let pg = !self.flash_locked
            && self.cr & (1 << 0) != 0   // PG
            && self.sr & (1 << 16) == 0  // !BSY
            && !self.erase_pending;
        crate::system::set_flash_programming(pg);
    }

    /// Called by the JS driver after it applied the queued erase to guest
    /// memory: clears BSY (firmware's busy-wait can proceed), sets EOP.
    fn start_erase(&mut self) {
        if self.flash_locked || self.sr & (1 << 16) != 0 || self.erase_pending { return; }
        // PSIZE (programming parallelism) is a function of the supply
        // voltage range, NOT of the sector size: SPL/HAL drivers set it
        // from VoltageRange (2.7-3.6 V -> x32, PSIZE=2) and then erase
        // any sector, e.g. Betaflight erases sector 1 (16 KB config
        // sector at 0x08004000) with PSIZE=x32 on real F405 hardware.
        // There is no silicon PSIZE-vs-SNB gate at STRT, so no check
        // here (same leniency as program_error's width rule). Only an
        // out-of-range SNB is a programming-sequence error.
        let range = if self.cr & (1 << 2) != 0 { // MER: mass erase
            Some((FLASH_BASE, FLASH_SIZE))
        } else if self.cr & (1 << 1) != 0 { // SER: sector erase
            let snb = (self.cr >> 3) & 0xF;
            // H7 bank-1 geometry (RM0433): 8 sectors x 128 KB from
            // FLASH_BASE (SNB1 is 3 bits in CR1, canon-translated here).
            // The F4 sector_range would queue a 16 KB fill at the wrong
            // address for H7 SNB>=1 (proven live: BF H743 config sector
            // erase SNB=1 must target 0x08020000..0x08040000).
            let range = if self.h7_layout {
                if snb <= 7 { Some((FLASH_BASE + snb * 0x2_0000, 0x2_0000)) } else { None }
            } else {
                sector_range(snb)
            };
            if range.is_none() {
                // No such sector: programming-sequence error, no erase.
                self.sr |= 1 << 7; // PGSERR
                self.cr &= !(1 << 16); // clear STRT
                return;
            }
            range
        } else { None };
        if let Some((start, len)) = range {
            let is_mer = self.cr & (1 << 2) != 0;
            self.erase_pending = true;
            self.sr |= 1 << 16; // BSY held until JS confirms the erase
            crate::system::queue_flash_erase(start, len);
            self.cr &= !(1 << 16); // clear STRT
            if is_mer {
                // Mass erase takes ~64x a 16 KB sector erase (1 MB / 16 KB):
                // hold BSY across ticks even if the JS confirm races ahead
                // (the confirm still wins — this only stretches a polled
                // BSY, the documented timing contract).
                self.mer_ticks_left = 640;
            }
            self.refresh_programming();
        }
    }

    /// Tick the MER window down. When it reaches zero with no JS confirm
    /// yet, complete the erase in-model (BSY clear + EOP) so a polling
    /// firmware always terminates even if the driver never confirms.
    /// SER path is unaffected (JS confirm owns it, as before).
    fn tick_inner(&mut self) {
        if self.mer_ticks_left > 0 {
            self.mer_ticks_left -= 1;
            if self.mer_ticks_left == 0 && self.erase_pending {
                self.erase_pending = false;
                self.sr &= !(1 << 16); // !BSY
                self.sr |= 1 << 0;     // EOP
                self.refresh_programming();
            }
        }
    }

    /// Readout protection level from OPTCR RDP (bits 15:8):
    /// - 0xAA = level 0 (no protection, reset-adjacent default),
    /// - 0xCC = level 2 (chip protection, irreversible),
    /// - anything else = level 1 (protected: debug readout disabled).
    /// Scope probe for the RDP contract (see `flash_rdp_level`).
    pub fn rdp_level(&self) -> u8 {
        // F4 OPTCR carries RDP at bits 15:8; G4 OPTR at bits 7:0.
        let byte = if self.l4_layout { self.optr & 0xFF } else if self.g4_layout { self.optcr & 0xFF } else { (self.optcr >> 8) & 0xFF };
        match byte {
            0xAA => 0,
            0xCC => 2,
            _ => 1,
        }
    }

    /// Harness = the option-byte programmer: set the RDP byte (OPTCR
    /// bits 15:8) as an unlocked OPTSTRT program would (respects OPTLOCK
    /// like the register path; latches WRPERR when locked). Lets a test
    /// reach levels 1/2 without hand-driving the full OPTSTRT sequence.
    pub fn set_rdp(&mut self, level_byte: u8) {
        if self.opt_locked {
            self.sr |= 1 << 4; // WRPERR
            return;
        }
        if self.l4_layout {
            self.optr = (self.optr & !0xFF) | (level_byte as u32);
        } else if self.g4_layout {
            self.optcr = (self.optcr & !0xFF) | (level_byte as u32);
        } else {
            self.optcr = (self.optcr & !(0xFF << 8)) | ((level_byte as u32) << 8);
        }
        self.sr |= 1 << 0; // EOP
    }

    /// Program-sequence error check for a guest flash store at `addr`.
    /// Called from mem.rs before the NOR write applies: returns true when
    /// the store must fault (flag latched, write dropped). Silicon raises
    /// PGSERR when PG is set but the access breaks the sequence rules —
    /// an address outside the main flash array. Width-vs-PSIZE mismatch
    /// is deliberately NOT checked: the reset PSIZE (x8) would fault every
    /// word program, but all in-repo firmware (flash_test included)
    /// programs words at reset PSIZE and silicon's voltage-range table
    /// makes the legal widths configuration-dependent — faulting here
    /// would break working firmware to enforce a rule no guest observes.
    /// Locked flash is NOT an error here (writes are silently ignored,
    /// matching the old behavior and the flash_test flow).
    pub(crate) fn program_error(&mut self, addr: u32, width: u8) -> bool {
        if self.flash_locked || self.sr & (1 << 16) != 0 || self.erase_pending {
            return false;
        }
        if self.cr & 1 == 0 {
            return false; // PG clear: not a program access
        }
        let _ = width;
        if !(addr >= FLASH_BASE && addr < FLASH_BASE + FLASH_SIZE) {
            self.sr |= 1 << 7; // PGSERR
            return true;
        }
        false
    }

    /// Write-protection error check: OPTCR nWRP bit for the sector clear
    /// (programmed 0) means the sector is protected — an erase or program
    /// there latches WRPERR and does nothing. OPTCR reset value protects
    /// nothing (all nWRP bits 1); firmware clears bits to protect.
    /// `sector` is the SNB number (0-11); MER checks every sector.
    /// Out-of-range SNB is NOT a WRP error (it is PGSERR — the caller
    /// checks the range first).
    fn wrp_error(&mut self, sector: u32) -> bool {
        // nWRP[11:0] at OPTCR[27:16]: bit set = unprotected.
        if (self.optcr >> (16 + sector)) & 1 == 0 {
            self.sr |= 1 << 4; // WRPERR
            self.cr &= !(1 << 16); // clear STRT
            return true;
        }
        false
    }
    /// F1 write arms (seats per RM0008 §6.3 / CMSIS FLASH_TypeDef;
    /// note the F1 repo model's SR-at-0x08 seat disagrees with both
    /// CMSIS and the SVD — silicon/CMSIS wins here, as at BKP).
    fn f1_write(&mut self, offset: u32, value: u32) {
        match offset {
            0x00 => {
                self.acr = value & 0xFF;
                crate::system::publish_flash_acr(self.acr);
            }
            0x04 => {
                // KEYR two-key unlock (repo step logic; a broken
                // sequence just resets the step — F1 has no PGSERR
                // latch on the key sequence itself).
                self.keyr = value;
                match self.f1_key_step {
                    0 => { if value == 0x4567_0123 { self.f1_key_step = 1; } }
                    1 => {
                        if value == 0xCDEF_89AB {
                            self.flash_locked = false;
                        }
                        self.f1_key_step = 0;
                    }
                    _ => self.f1_key_step = 0,
                }
                self.refresh_programming();
            }
            0x08 => { self.optkeyr = value; }
            0x0C => {
                // SR w1c at F1 seats -> canonical clears.
                if value & (1 << 5) != 0 { self.sr &= !1; }        // EOP
                if value & (1 << 4) != 0 { self.sr &= !(1 << 4); } // WRPRTERR
                if value & (1 << 1) != 0 { self.sr &= !(1 << 7); } // PGERR
                self.refresh_programming();
            }
            0x10 => {
                // CR: LOCK7/STRT6/PER2/MER1/OPG0. Locked: LOCK cannot
                // clear via CR (keys only). Unlocked + bit7: re-lock.
                let was_locked = self.flash_locked;
                let start_edge = value & (1 << 6) != 0 && self.cr & (1 << 6) == 0;
                let mut cr = value & 0x3FFF;
                if was_locked { cr |= 1 << 7; }
                self.cr = cr;
                if !was_locked && value & (1 << 7) != 0 {
                    self.flash_locked = true;
                }
                if start_edge && !was_locked && !self.flash_locked {
                    self.f1_start_op();
                } else {
                    self.cr &= !(1 << 6); // STRT never sticks (self-clear)
                }
                self.refresh_programming();
            }
            0x14 => { self.f1_ar = value; }
            0x1C => {
                // OBR USER bits[9:2] directly settable (repo lenient
                // option model); other status bits accumulate.
                self.f1_obr = ((self.f1_obr | value) & !0x3FC) | (value & 0x3FC);
            }
            0x20 => { self.f1_wrpr = value; }
            _ => {}
        }
    }

    fn write_acr(&mut self, value: u32, mask: u32) {
        self.acr = value & mask;
        crate::system::publish_flash_acr(self.acr);
    }

    fn write_keyr(&mut self, value: u32) {
        // KEYR: write unlock key sequence
        // First write 0x45670123, second write 0xCDEF89AB unlocks
        if self.keyr == 0x45670123 && value == 0xCDEF89AB {
            self.flash_locked = false;
            self.cr &= !(1 << 31); // clear LOCK
        } else if value == 0x45670123 {
            // first half: no state change yet (keyr records it)
        } else if self.keyr == 0x45670123 {
            // Second key wrong after a correct first key: the
            // sequence is broken (silicon latches PGSERR). Flag
            // regardless of lock state — the sequence itself is
            // wrong (an already-unlocked flash still reports the
            // broken sequence; LOCK is orthogonal).
            self.sr |= 1 << 7; // PGSERR
        }
        self.keyr = value;
        self.refresh_programming();
    }

    fn write_optkeyr(&mut self, value: u32) {
        // OPTKEYR: same two-key sequence unlocks option bytes
        // (0x08192A3B then 0x4C5D6E7F). Only a completed wrong
        // sequence latches PGSERR: a lone first-half write is the
        // normal start of an unlock, not an error (silicon only
        // flags when the second key mismatches).
        if self.optkeyr == 0x08192A3B && value == 0x4C5D6E7F {
            self.opt_locked = false;
        } else if value != 0x08192A3B
            && self.optkeyr == 0x08192A3B
        {
            // Second key wrong after a correct first key: broken
            // sequence latches PGSERR AND relocks the option bytes
            // (silicon: a wrong sequence leaves OPTLOCK set).
            self.sr |= 1 << 7; // PGSERR
            self.opt_locked = true;
        }
        self.optkeyr = value;
    }

    /// Canonical CR write (F4 seat 0x10): PG/SER/MER/SNB/PSIZE/STRT/
    /// LOCK with the PGAERR/WRPERR/PGSERR gates. Shared verbatim by
    /// the H7 CR1 translation.
    fn write_cr_canon(&mut self, value: u32) {
        if !self.flash_locked {
            // Starting an erase/program op while BSY latches PGAERR
            // (silicon: programming already in progress).
            if value & (1 << 16) != 0 && self.sr & (1 << 16) != 0 {
                self.sr |= 1 << 5; // PGAERR
                self.refresh_programming();
                return;
            }
            let locked = value & (1 << 31);
            self.cr = (value & 0x7FFF_FFFF) | locked;
            if locked != 0 {
                self.flash_locked = true;
            }
            self.cr_psize = (value >> 8) & 0x3;
            if value & (1 << 16) != 0 { // STRT
                // WRP gate: protected sector (or any protected
                // sector under MER) latches WRPERR, no erase.
                // Range check first: invalid SNB is PGSERR, and
                // must not consult nWRP bit 31 (reserved, reads 0).
                let snb = (self.cr >> 3) & 0xF;
                let range_bad = (self.cr & (1 << 1) != 0) && sector_range(snb).is_none();
                let blocked = if range_bad {
                    false // start_erase reports PGSERR
                } else if self.cr & (1 << 2) != 0 {
                    (0..12).any(|s| (self.optcr >> (16 + s)) & 1 == 0)
                } else if self.cr & (1 << 1) != 0 {
                    self.wrp_error(snb)
                } else {
                    false
                };
                if !blocked {
                    self.start_erase();
                }
            }
        }
        self.refresh_programming();
    }

    fn h7_store_get(&self, off: u32) -> u32 { self.h7_store.get(&off).copied().unwrap_or(0) }

    /// H7 SR1 read composition from canonical sr (BSY1@0, EOP1@16,
    /// WRPERR1@17, PGSERR1@18; the remaining SR1 status bits have no
    /// canonical source and read 0).
    fn h7_read_sr1(&self) -> u32 {
        let mut v = 0u32;
        if self.sr & (1 << 16) != 0 { v |= 1 << 0; }
        // QW1 (wait queue): asserts while a flash operation is pending
        // (erase queued awaiting the JS confirm, or BSY held). Betaflight's
        // H7 wait helper polls QW1==0 before programming (proven live:
        // with QW1 hard-0 the guest programs mid-erase-pending and every
        // store drops in refresh_programming; silicon's queue flag is
        // what its erase->program sequence waits on, RM0433 FLASH_SR1).
        if self.erase_pending || self.sr & (1 << 16) != 0 { v |= 1 << 2; }
        if self.sr & 1 != 0 { v |= 1 << 16; }
        if self.sr & (1 << 4) != 0 { v |= 1 << 17; }
        if self.sr & (1 << 7) != 0 { v |= 1 << 18; }
        v
    }

    /// H7 SR1/CCR1 w1c flags (EOP1/WRPERR1/PGSERR1 positions) onto the
    /// canonical sr latch.
    fn h7_clear_sr(&mut self, value: u32) {
        if value & (1 << 16) != 0 { self.sr &= !1; }
        if value & (1 << 17) != 0 { self.sr &= !(1 << 4); }
        if value & (1 << 18) != 0 { self.sr &= !(1 << 7); }
        self.refresh_programming();
    }

    /// H7 bank-1 read layer. ACR/KEYR1/OPTKEYR seats coincide with
    /// canonical; CR1 composes from the stored verbatim write with
    /// LOCK1 live from the latch (START1 self-clears at write).
    fn h7_read(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => self.acr,
            0x04 => self.keyr,
            0x08 => self.optkeyr,
            0x0C => (self.h7_cr1 & !0x80 & !1) | if self.flash_locked { 1 } else { 0 },
            0x10 => self.h7_read_sr1(),
            0x14 => 0, // CCR1: write-only clear register
            0x18 => (if self.opt_locked { 1 } else { 0 })
                | (self.h7_optcr & ((1 << 4) | (1 << 31))),
            _ => self.h7_store_get(offset),
        }
    }

    fn h7_write(&mut self, offset: u32, value: u32) {
        match offset {
            0x00 => self.write_acr(value, 0x3F), // LATENCY + WRHIGHFREQ
            0x04 => self.write_keyr(value),
            0x08 => self.write_optkeyr(value),
            0x0C => {
                const CR1_MASK: u32 = 1 | (1 << 1) | (1 << 2) | (1 << 3)
                    | (0x3 << 4) | (1 << 6) | (1 << 7) | (0x7 << 8)
                    | (1 << 15) | (0x1FF << 16);
                self.h7_cr1 = value & CR1_MASK;
                // Compose the canonical CR word and run the shared
                // write path (erase gates, programming latch).
                let mut canon = ((value >> 1) & 1)          // PG1 -> PG
                    | (((value >> 2) & 1) << 1)             // SER1 -> SER
                    | (((value >> 3) & 1) << 2)             // BER1 -> MER
                    | (((value >> 8) & 0x7) << 3)           // SNB1 -> SNB
                    | (((value >> 4) & 0x3) << 8)           // PSIZE1 -> PSIZE
                    | (((value >> 7) & 1) << 16);           // START1 -> STRT
                if value & 1 != 0 || self.flash_locked {
                    canon |= 1 << 31; // LOCK1 -> LOCK
                }
                self.write_cr_canon(canon);
                self.h7_cr1 &= !(1 << 7); // START1 self-clears
            }
            0x10 => self.h7_clear_sr(value), // SR1 w1c
            0x14 => self.h7_clear_sr(value), // CCR1 CLR_* w1c
            0x18 => {
                self.h7_optcr = value & ((1 << 4) | (1 << 31)); // MER + SWAP_BANK
                if value & 2 != 0 { // OPTSTART
                    if self.opt_locked {
                        self.sr |= 1 << 4; // WRPERR (canonical seat)
                    } else {
                        self.sr |= 1 << 0; // EOP (instant program, as canonical)
                    }
                }
            }
            _ => { self.h7_store.insert(offset, value); }
        }
    }

    /// WB55 read layer (RM0434 seats): ACR/KEYR/OPTKEYR/SR canonical
    /// fields at the WB offsets; CR composes LOCK live from the latch;
    /// the tail (ECCR..SRRVR) is verbatim storage.
    fn wb_read(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => self.acr,
            0x08 => self.keyr,
            0x0C => self.optkeyr,
            0x10 => self.sr,
            0x14 => self.wb_store.get(&0x14).copied().unwrap_or(0)
                | if self.flash_locked { 1 << 31 } else { 0 },
            _ => self.wb_store.get(&offset).copied().unwrap_or(0),
        }
    }

    fn wb_write(&mut self, offset: u32, value: u32) {
        match offset {
            // LATENCY[2:0]|PRFTEN@8|ICEN@9|DCEN@10|RUN_PD@11 (storage:
            // the LATENCY readback poll is boot-critical).
            0x00 => self.write_acr(value, 0xF07),
            0x08 => self.write_keyr(value),
            0x0C => self.write_optkeyr(value),
            // SR w1c (EOP@0/WRPERR@4/PGAERR@5 canonical positions).
            0x10 => { self.sr &= !(value & 0x37); }
            0x14 => {
                if value & (1 << 31) != 0 {
                    self.flash_locked = true;
                }
                self.wb_store.insert(0x14, value & !(1 << 31));
                if value & (1 << 16) != 0 {
                    // START: WB erase queue unmodeled — latch EOP so a
                    // poller terminates instead of spinning (boot paths
                    // never erase; updater lane owns the real queue).
                    self.sr |= 1;
                }
                self.refresh_programming();
            }
            _ => { self.wb_store.insert(offset, value); }
        }
    }

    fn write_cr(&mut self, value: u32) {
        if !self.flash_locked {
            if value & (1 << 16) != 0 && self.sr & (1 << 16) != 0 {
                self.sr |= 1 << 5; // PGAERR
                self.refresh_programming();
                return;
            }
            let locked = value & (1 << 31);
            self.cr = (value & 0x7FFF_FFFF) | locked;
            if locked != 0 {
                self.flash_locked = true;
            }
            self.cr_psize = (value >> 8) & 0x3;
            if value & (1 << 16) != 0 { // STRT/START
                let snb = (self.cr >> 3) & 0xF;
                let range_bad = (self.cr & (1 << 1) != 0) && sector_range(snb).is_none();
                let blocked = if range_bad {
                    false
                } else if self.cr & (1 << 2) != 0 {
                    (0..12).any(|s| (self.optcr >> (16 + s)) & 1 == 0)
                } else if self.cr & (1 << 1) != 0 {
                    self.wrp_error(snb)
                } else {
                    false
                };
                if !blocked {
                    self.start_erase();
                }
            }
        }
        self.refresh_programming();
    }



    fn read_l4(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => self.acr,
            0x04 => self.pdkeyr,
            0x08 => self.keyr,
            0x0C => self.optkeyr,
            0x10 => self.sr,
            0x14 => self.cr
                | if self.flash_locked { 1 << 31 } else { 0 }
                | if self.opt_locked { 1 << 30 } else { 0 },
            0x18 => self.eccr,
            0x20 => self.optr,
            0x24 | 0x28 | 0x2C | 0x30 | 0x44 | 0x48 | 0x4C | 0x50 => {
                let i = match offset {
                    0x24 => 0, 0x28 => 1, 0x2C => 2, 0x30 => 3,
                    0x44 => 4, 0x48 => 5, 0x4C => 6, _ => 7,
                };
                self.pcrop_wrp[i]
            }
            _ => 0,
        }
    }

    fn write_l4(&mut self, offset: u32, value: u32) {
        match offset {
            0x00 => {
                // ACR LATENCY[2:0] PRFTEN8 ICEN9 DCEN10 (ICRST11/
                // DCRST12/RUN_PD13/SLEEP_PD14 are strobes/config the
                // fetch accounting does not consume; same mask as F4).
                self.acr = value & 0x70F;
                crate::system::publish_flash_acr(self.acr);
            }
            0x04 => {
                // PDKEYR: 0xF9D8F12D then 0xA8F451D4 unlocks power-down
                // mode; a wrong second key latches PGSERR (same
                // broken-sequence discipline as KEYR).
                if self.pdkeyr == 0xF9D8F12D && value == 0xA8F451D4 {
                    self.pd_unlocked = true;
                } else if value != 0xF9D8F12D && self.pdkeyr == 0xF9D8F12D {
                    self.sr |= 1 << 7; // PGSERR
                }
                self.pdkeyr = value;
            }
            0x08 => {
                // KEYR: same two keys as F4 unlock the flash.
                if self.keyr == 0x45670123 && value == 0xCDEF89AB {
                    self.flash_locked = false;
                } else if self.keyr == 0x45670123 && value != 0x45670123 {
                    self.sr |= 1 << 7; // PGSERR
                }
                self.keyr = value;
                self.refresh_programming();
            }
            0x0C => {
                // OPTKEYR: same two keys as F4 unlock option bytes.
                if self.optkeyr == 0x08192A3B && value == 0x4C5D6E7F {
                    self.opt_locked = false;
                } else if value != 0x08192A3B && self.optkeyr == 0x08192A3B {
                    self.sr |= 1 << 7; // PGSERR
                    self.opt_locked = true;
                }
                self.optkeyr = value;
            }
            0x10 => {
                self.sr &= !value;
                self.refresh_programming();
            }
            0x14 => {
                if self.flash_locked {
                    self.refresh_programming();
                    return;
                }
                if value & (1 << 30) != 0 {
                    self.opt_locked = true; // OPTLOCK self-set
                }
                // Stored fields exclude the lock bits (composed on
                // read) and the START/OPTSTRT strobes (self-clear).
                self.cr = value & !((1 << 31) | (1 << 30) | (1 << 16) | (1 << 17));
                if value & (1 << 31) != 0 {
                    self.flash_locked = true;
                }
                if value & (1 << 17) != 0 { // OPTSTRT
                    if self.opt_locked {
                        self.sr |= 1 << 4; // WRPERR
                    } else {
                        self.sr |= 1 << 0; // EOP (instant program)
                    }
                }
                if value & (1 << 16) != 0 // START
                    && !self.erase_pending
                    && self.sr & (1 << 16) == 0
                {
                    let mer1 = self.cr & (1 << 2) != 0;
                    let mer2 = self.cr & (1 << 15) != 0;
                    if mer1 || mer2 {
                        let (start, len) = match (mer1, mer2) {
                            (true, true) => (FLASH_BASE, FLASH_SIZE),
                            (true, false) => (FLASH_BASE, 0x80000),
                            _ => (FLASH_BASE + 0x80000, FLASH_SIZE - 0x80000),
                        };
                        self.queue_range(start, len, true);
                    } else if self.cr & (1 << 1) != 0 { // PER: page erase
                        let pnb = (self.cr >> 3) & 0xFF;
                        let bker = (self.cr >> 11) & 1;
                        let start = FLASH_BASE + bker * 0x80000 + pnb * 0x800;
                        if start + 0x800 > FLASH_BASE + FLASH_SIZE {
                            self.sr |= 1 << 7; // PGSERR: page outside array
                        } else {
                            self.queue_range(start, 0x800, false);
                        }
                    }
                }
                self.refresh_programming();
            }
            0x18 => {
                // ECCR: ECCC[30] is a strobe and reads 0.
                self.eccr = value & !(1 << 30);
            }
            0x20 => {
                // OPTR programs only while OPTLOCK is clear (the
                // OPTSTRT in CR commits it; the store is instant).
                if !self.opt_locked {
                    self.optr = value;
                }
            }
            0x24 | 0x28 | 0x2C | 0x30 | 0x44 | 0x48 | 0x4C | 0x50 => {
                if !self.opt_locked {
                    let i = match offset {
                        0x24 => 0, 0x28 => 1, 0x2C => 2, 0x30 => 3,
                        0x44 => 4, 0x48 => 5, 0x4C => 6, _ => 7,
                    };
                    self.pcrop_wrp[i] = value;
                }
            }
            _ => {}
        }
    }
}

impl Peripheral for Flash {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn tick(&mut self, _sys: &System) {
        Self::tick_inner(self);
    }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        if self.u5_layout { return self.u5_read(offset); }
        if self.h7_layout { return self.h7_read(offset); }
        if self.wb_layout { return self.wb_read(offset); }
        if self.g4_layout {
            return match offset {
                0x00 => self.acr,
                0x04 => self.pdkeyr,
                0x08 => self.keyr,
                0x0C => self.optkeyr,
                0x10 => self.sr,
                // CR reset reads 0xC0000000 (LOCK + OPTLOCK) on G4 silicon.
                0x14 => self.cr | if self.flash_locked { 1 << 31 } else { 0 }
                    | if self.opt_locked { 1 << 30 } else { 0 },
                0x20 => self.optcr,
                _ => 0,
            };
        }
        if self.l4_layout { return self.read_l4(offset); }
        if self.l0_layout { return self.read_l0(offset); }
        if self.f1_layout {
            return match offset {
                0x00 => self.acr,
                0x04 => self.keyr,
                0x08 => self.optkeyr,
                0x0C => self.f1_sr_read(),
                0x10 => self.cr | if self.flash_locked { 1 << 7 } else { 0 },
                0x14 => self.f1_ar,
                0x1C => self.f1_obr,
                0x20 => self.f1_wrpr,
                _ => 0,
            };
        }
        match offset {
            0x00 => self.acr,
            0x04 => self.keyr,
            0x08 => self.optkeyr,
            0x0C => self.sr,
            0x10 => self.cr | if self.flash_locked { 1 << 31 } else { 0 },
            0x14 => self.optcr,
            0x18 => self.optcr1,
            _ => 0,
        }
    }

    /// The JS driver applied the queued erase to guest memory: clear BSY
    /// (firmware's busy-wait can proceed) and set EOP.
    fn flash_erase_applied(&mut self) {
        if self.erase_pending {
            self.erase_pending = false;
            self.sr &= !(1 << 16); // !BSY
            self.sr |= 1 << 0;     // EOP
            self.refresh_programming();
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        if self.u5_layout { self.u5_write(offset, value); return; }
        if self.h7_layout { self.h7_write(offset, value); return; }
        if self.wb_layout { self.wb_write(offset, value); return; }
        if self.g4_layout {
            match offset {
                0x00 => {
                    self.acr = value & 0x70F;
                    crate::system::publish_flash_acr(self.acr);
                }
                0x04 => { let mut s = std::mem::take(&mut self.pdkeyr); self.write_unlock_key(&mut s, value); self.pdkeyr = s; }
                0x08 => { let mut s = std::mem::take(&mut self.keyr); self.write_unlock_key(&mut s, value); self.keyr = s; }
                0x0C => {
                    if self.optkeyr == 0x08192A3B && value == 0x4C5D6E7F {
                        self.opt_locked = false;
                    } else if value != 0x08192A3B && self.optkeyr == 0x08192A3B {
                        self.sr |= 1 << 7; // PGSERR
                        self.opt_locked = true;
                    }
                    self.optkeyr = value;
                }
                0x10 => {
                    self.sr &= !value;
                    self.refresh_programming();
                }
                0x14 => self.write_cr(value),
                0x20 => {
                    // OPTR: option bytes program only when unlocked
                    // (OPTKEYR latch kept in-model; CR.OPTLOCK reads back
                    // the latch on G4). Locked writes change nothing.
                    if self.opt_locked {
                        self.sr |= 1 << 4; // WRPERR
                    } else {
                        self.optcr = value;
                        self.sr |= 1 << 0; // EOP
                    }
                }
                _ => {}
            }
            return;
        }
        if self.l4_layout { self.write_l4(offset, value); return; }
        if self.l0_layout { self.write_l0(offset, value); return; }
        if self.f1_layout {
            self.f1_write(offset, value);
            return;
        }
        match offset {
            0x00 => {
                // ACR: LATENCY[3:0], PRFTEN(8), ICEN(9), DCEN(10) — all rw
                // on silicon. (The old 0x1F7 mask dropped LATENCY bit3 and
                // ICEN/DCEN; widened to 0x70F so readback is silicon-true
                // and the run loop's ART-lite fetch accounting sees the
                // programmed wait states via the system.rs mirror.)
                self.acr = value & 0x70F;
                crate::system::publish_flash_acr(self.acr);
            }
            0x04 => {
                // KEYR: write unlock key sequence
                // First write 0x45670123, second write 0xCDEF89AB unlocks
                if self.keyr == 0x45670123 && value == 0xCDEF89AB {
                    self.flash_locked = false;
                    self.cr &= !(1 << 31); // clear LOCK
                } else if value == 0x45670123 {
                    // first half: no state change yet (keyr records it)
                } else if self.keyr == 0x45670123 {
                    // Second key wrong after a correct first key: the
                    // sequence is broken (silicon latches PGSERR). Flag
                    // regardless of lock state — the sequence itself is
                    // wrong (an already-unlocked flash still reports the
                    // broken sequence; LOCK is orthogonal).
                    self.sr |= 1 << 7; // PGSERR
                }
                self.keyr = value;
                self.refresh_programming();
            }
            0x08 => {
                // OPTKEYR: same two-key sequence unlocks option bytes
                // (0x08192A3B then 0x4C5D6E7F). Only a completed wrong
                // sequence latches PGSERR: a lone first-half write is the
                // normal start of an unlock, not an error (silicon only
                // flags when the second key mismatches).
                if self.optkeyr == 0x08192A3B && value == 0x4C5D6E7F {
                    self.opt_locked = false;
                } else if value != 0x08192A3B
                    && self.optkeyr == 0x08192A3B
                {
                    // Second key wrong after a correct first key: broken
                    // sequence latches PGSERR AND relocks the option bytes
                    // (silicon: a wrong sequence leaves OPTLOCK set).
                    self.sr |= 1 << 7; // PGSERR
                    self.opt_locked = true;
                }
                self.optkeyr = value;
            }
            0x0C => {
                // SR: clear error flags by writing 1
                self.sr &= !value;
                self.refresh_programming();
            }
            0x10 => {
                if !self.flash_locked {
                    // Starting an erase/program op while BSY latches PGAERR
                    // (silicon: programming already in progress).
                    if value & (1 << 16) != 0 && self.sr & (1 << 16) != 0 {
                        self.sr |= 1 << 5; // PGAERR
                        self.refresh_programming();
                        return;
                    }
                    let locked = value & (1 << 31);
                    self.cr = (value & 0x7FFF_FFFF) | locked;
                    if locked != 0 {
                        self.flash_locked = true;
                    }
                    self.cr_psize = (value >> 8) & 0x3;
                    if value & (1 << 16) != 0 { // STRT
                        // WRP gate: protected sector (or any protected
                        // sector under MER) latches WRPERR, no erase.
                        // Range check first: invalid SNB is PGSERR, and
                        // must not consult nWRP bit 31 (reserved, reads 0).
                        let snb = (self.cr >> 3) & 0xF;
                        let range_bad = (self.cr & (1 << 1) != 0) && sector_range(snb).is_none();
                        let blocked = if range_bad {
                            false // start_erase reports PGSERR
                        } else if self.cr & (1 << 2) != 0 {
                            (0..12).any(|s| (self.optcr >> (16 + s)) & 1 == 0)
                        } else if self.cr & (1 << 1) != 0 {
                            self.wrp_error(snb)
                        } else {
                            false
                        };
                        if !blocked {
                            self.start_erase();
                        }
                    }
                }
                self.refresh_programming();
            }
            0x14 => {
                // OPTCR: option bytes program only when unlocked (model
                // OPTLOCK latch — on F407 silicon OPTLOCK is not an MMIO
                // bit; the model latches it: correct OPTKEYR sequence
                // clears it, any broken sequence sets it). A locked write
                // with OPTSTRT latches WRPERR (silicon: option bytes are
                // write-protected). OPTSTRT self-clears; BSY pulses while
                // the (instant) program completes.
                if self.opt_locked {
                    if value & 2 != 0 {
                        self.sr |= 1 << 4; // WRPERR
                    }
                    // Reads still show stored OPTCR; locked writes change
                    // nothing except the error flag.
                } else {
                    self.optcr = value & 0x0FFF_FFFF;
                    if value & 2 != 0 {
                        self.optcr &= !2; // OPTSTRT self-clears
                        self.sr |= 1 << 16; // BSY pulse
                        self.sr &= !(1 << 16);
                        self.sr |= 1 << 0; // EOP
                    }
                }
            }
            0x18 => {
                self.optcr1 = value & 1;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod f1_tests {
    use super::*;
    use crate::peripherals::Peripheral as _;

    fn f1_flash() -> (std::rc::Rc<System>, Box<dyn Peripheral>) {
        let sys = crate::system::test_dummy_system();
        let mut f = Flash::new("FLASH").unwrap();
        f.as_any_mut().downcast_mut::<Flash>().unwrap().set_f1_layout(true);
        // Drain any erase queued by an earlier test on the shared queue.
        while crate::system::take_flash_erase().is_some() {}
        (sys, f)
    }

    fn unlock(sys: &System, f: &mut dyn Peripheral) {
        f.write(sys, 0x04, 0x4567_0123); // KEYR key1
        f.write(sys, 0x04, 0xCDEF_89AB); // KEYR key2 -> LOCK clears
        assert_eq!(f.read(sys, 0x10) & (1 << 7), 0, "F1 LOCK cleared by keys");
    }

    // Pin 1 (page erase range): PER+STRT with AR mid-page queues exactly
    // the 1 KB page containing AR (align-down translation), BSY reads
    // at the F1 SR seat while pending, STRT self-clears, and the JS
    // confirm (flash_erase_applied) drops BSY and sets EOP.
    #[test]
    fn f1_page_erase_queues_1kb_page() {
        let (sys, mut f) = f1_flash();
        unlock(&sys, &mut *f);
        f.write(&sys, 0x14, FLASH_BASE + 0x1234); // AR mid-page
        f.write(&sys, 0x10, (1 << 6) | (1 << 2)); // STRT|PER
        assert_eq!(crate::system::take_flash_erase(), Some((FLASH_BASE + 0x1000, 0x400)),
            "PER queues the 1KB page containing AR");
        assert_ne!(f.read(&sys, 0x0C) & 1, 0, "F1 SR.BSY while erase pending");
        assert_eq!(f.read(&sys, 0x10) & (1 << 6), 0, "STRT self-cleared");
        f.flash_erase_applied();
        let sr = f.read(&sys, 0x0C);
        assert_eq!(sr & 1, 0, "BSY drops on confirm");
        assert_ne!(sr & (1 << 5), 0, "F1 SR.EOP sets on confirm");
    }

    // Pin 2 (wrong-size handling as documented): F1 has no PSIZE — the
    // documented analog is (a) AR outside the array latches PGERR
    // (SR bit 1) and queues nothing; (b) a WRPR-protected 4 KB block
    // latches WRPRTERR (SR bit 4) and queues nothing. A broken KEYR
    // sequence leaves LOCK set (no unlock, no erase).
    #[test]
    fn f1_wrong_address_and_wrp_gate() {
        let (sys, mut f) = f1_flash();
        unlock(&sys, &mut *f);
        // (a) out-of-array AR.
        f.write(&sys, 0x14, FLASH_BASE + FLASH_SIZE + 0x1000);
        f.write(&sys, 0x10, (1 << 6) | (1 << 2));
        assert_eq!(crate::system::take_flash_erase(), None, "bad AR queues nothing");
        assert_ne!(f.read(&sys, 0x0C) & (1 << 1), 0, "PGERR latched");
        // SR w1c at the F1 seat clears it.
        f.write(&sys, 0x0C, 1 << 1);
        assert_eq!(f.read(&sys, 0x0C) & (1 << 1), 0, "PGERR clears w1c");
        // (b) WRPR bit for the AR block (block 2 = +0x2000).
        f.write(&sys, 0x20, 1 << 2); // WRPR
        f.write(&sys, 0x14, FLASH_BASE + 0x2345);
        f.write(&sys, 0x10, (1 << 6) | (1 << 2));
        assert_eq!(crate::system::take_flash_erase(), None, "protected page queues nothing");
        assert_ne!(f.read(&sys, 0x0C) & (1 << 4), 0, "WRPRTERR latched");
    }

    // STM32U5 seats (SVD @0x40022000): OPTR@0x40 storage with the
    // TZEN bit, SECWM1R1 SVD reset, NSCR/SECCR LOCK reset + key
    // unlock clear. TF-M BL2's LL_SECU_CheckStaticProtections reads
    // OPTR/BOOTADD0/SECWM via HAL_OBGetConfig and Error_Handler'd
    // against the F4-layout model (TF-M probe, 2026-12-14).
    #[test]
    fn u5_seats_optr_secwm_and_unlock() {
        let sys = crate::system::test_dummy_system();
        let mut f = Flash::new("FLASH").unwrap();
        f.as_any_mut().downcast_mut::<Flash>().unwrap().set_u5_layout(true);
        assert_eq!(f.read(&sys, 0x28), 0xC000_0000, "NSCR reset LOCK");
        assert_eq!(f.read(&sys, 0x2C), 0x8000_0000, "SECCR reset LOCK");
        assert_eq!(f.read(&sys, 0x50), 0xFF00_FF00, "SECWM1R1 SVD reset");
        assert_eq!(f.read(&sys, 0x40), 0, "OPTR reset 0");
        f.write(&sys, 0x40, 0x8060_0000); // TZEN|DUALBANK|SWAP_BANK
        assert_eq!(f.read(&sys, 0x40), 0x8060_0000, "OPTR round-trip");
        f.write(&sys, 0x08, 0x4567_0123); // NSKEYR key1
        assert_eq!(f.read(&sys, 0x28), 0, "NSCR LOCK cleared by key");
        f.write(&sys, 0x0C, 0x4567_0123); // SECKEYR key1
        assert_eq!(f.read(&sys, 0x2C), 0, "SECCR LOCK cleared by key");
    }

    // Pin 3 (seats): ACR reset 0x30 / write mask 0xFF, OBR reset
    // 0x03FF_FFFF with USER-bit programming, AR/WRPR roundtrip, and a
    // locked CR write cannot start an erase (LOCK seat reads set).
    #[test]
    fn f1_seats_and_locked_no_erase() {
        let (sys, mut f) = f1_flash();
        assert_eq!(f.read(&sys, 0x00), 0x30, "ACR reset 0x30");
        assert_eq!(f.read(&sys, 0x1C), 0x03FF_FFFF, "OBR reset");
        assert_ne!(f.read(&sys, 0x10) & (1 << 7), 0, "LOCK set at reset");
        // Locked: STRT|PER is inert (LOCK bit forced back on store).
        f.write(&sys, 0x14, FLASH_BASE + 0x400);
        f.write(&sys, 0x10, (1 << 6) | (1 << 2));
        assert_eq!(crate::system::take_flash_erase(), None, "locked erase queues nothing");
        assert_ne!(f.read(&sys, 0x10) & (1 << 7), 0, "LOCK survives CR write while locked");
        // OBR USER bits[9:2] program, status bits accumulate.
        f.write(&sys, 0x1C, 0x0000_0004); // USER bit2 = 1
        assert_eq!(f.read(&sys, 0x1C) & 0x3FC, 0x4, "OBR USER programmed");
        f.write(&sys, 0x00, 0x1FF);
        assert_eq!(f.read(&sys, 0x00), 0xFF, "ACR write mask 0xFF");
    }

    // Pin (Betaflight F405): PSIZE is a voltage-range setting, not a
    // sector-size gate. BF erases sector 1 (the 16 KB config sector at
    // 0x08004000) with PSIZE=x32 (2<<8, VoltageRange 2.7-3.6 V) via
    // CR=0x1020A; silicon accepts it. The old snb_ok gate latched
    // PGSERR here, the BF SPL poll returned error, the EEPROM write
    // failed and BF fell into failureMode(5) before any sensor init.
    #[test]
    fn f4_sector_erase_accepts_any_psize() {
        let sys = crate::system::test_dummy_system();
        let mut f = Flash::new("FLASH").unwrap();
        while crate::system::take_flash_erase().is_some() {}
        f.write(&sys, 0x04, 0x4567_0123); // KEYR1
        f.write(&sys, 0x04, 0xCDEF_89AB); // KEYR2 -> unlocked
        assert_eq!(f.read(&sys, 0x10) & (1 << 31), 0, "F4 LOCK cleared by keys");
        // Sector 1 @ PSIZE=x32 (the BF config-sector erase).
        f.write(&sys, 0x10, (1 << 16) | (2 << 8) | (1 << 3) | (1 << 1));
        assert_eq!(crate::system::take_flash_erase(), Some((0x0800_4000, 0x4000)),
            "sector1 erase queues at PSIZE=x32");
        let sr = f.read(&sys, 0x0C);
        assert_ne!(sr & (1 << 16), 0, "BSY while sector1 erase pending");
        assert_eq!(sr & (1 << 7), 0, "no PGSERR at PSIZE=x32 on sector1");
        f.flash_erase_applied();
        let sr = f.read(&sys, 0x0C);
        assert_eq!(sr & (1 << 16), 0, "BSY drops on confirm");
        assert_ne!(sr & 1, 0, "EOP sets on confirm");
        // Sector 4 (64 KB) at the reset PSIZE=x8 also erases.
        f.write(&sys, 0x10, (1 << 16) | (4 << 3) | (1 << 1));
        assert_eq!(crate::system::take_flash_erase(), Some((0x0801_0000, 0x1_0000)),
            "sector4 erase queues at PSIZE=x8");
        assert_eq!(f.read(&sys, 0x0C) & (1 << 7), 0, "no PGSERR at PSIZE=x8 on sector4");
        f.flash_erase_applied();
        // Out-of-range SNB is still a programming-sequence error.
        f.write(&sys, 0x10, (1 << 16) | (12 << 3) | (1 << 1));
        assert_eq!(crate::system::take_flash_erase(), None, "SNB=12 queues nothing");
        assert_ne!(f.read(&sys, 0x0C) & (1 << 7), 0, "PGSERR on invalid SNB");
        assert_eq!(f.read(&sys, 0x10) & (1 << 16), 0, "STRT self-clears on error");
    }
    #[test]
    fn wb_seats_acr_keyr_sr_cr() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Flash::new("FLASH").unwrap();
        let f = boxed.as_any_mut().downcast_mut::<Flash>().unwrap();
        f.set_wb_layout(true);
        assert!(f.wb_layout());
        // ACR is storage at the WB seat: Flipper clock init writes
        // LATENCY=3 and polls (acr&7)==3 — the poll must pass (it
        // spun forever against the old benign hole at 0x58004000).
        f.write(&sys, 0x00, 3);
        assert_eq!(f.read(&sys, 0x00) & 7, 3, "ACR LATENCY readback");
        f.write(&sys, 0x00, 0xF3);
        assert_eq!(f.read(&sys, 0x00), 0xF3 & 0xF07, "ACR mask");
        // CR LOCK live at reset; KEYR sequence at the WB seat clears it.
        assert_ne!(f.read(&sys, 0x14) & (1 << 31), 0, "WB CR LOCK set at reset");
        f.write(&sys, 0x08, 0x45670123);
        f.write(&sys, 0x08, 0xCDEF89AB);
        assert_eq!(f.read(&sys, 0x14) & (1 << 31), 0, "KEYR sequence clears LOCK");
        // SR w1c at 0x10: START latches EOP, w1c clears it.
        f.write(&sys, 0x14, 1 << 16);
        assert_ne!(f.read(&sys, 0x10) & 1, 0, "START latches EOP");
        f.write(&sys, 0x10, 1);
        assert_eq!(f.read(&sys, 0x10) & 1, 0, "SR w1c clears EOP");
        // Tail verbatim storage (OPTR / C2ACR round-trip).
        f.write(&sys, 0x20, 0xDEADBEEF);
        assert_eq!(f.read(&sys, 0x20), 0xDEADBEEF, "OPTR verbatim");
        f.write(&sys, 0x5C, 0x12345678);
        assert_eq!(f.read(&sys, 0x5C), 0x12345678, "C2ACR verbatim");
        // Canonical seats unaffected when the flip is off (control).
        let mut boxed2 = Flash::new("FLASH").unwrap();
        let g = boxed2.as_any_mut().downcast_mut::<Flash>().unwrap();
        assert!(!g.wb_layout());
        g.write(&sys, 0x00, 3);
        assert_eq!(g.read(&sys, 0x00) & 7, 3, "F4 ACR seat unchanged");
    }

    #[test]
    fn h7_seats_keyr_cr1_sr1_ccr1() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Flash::new("FLASH").unwrap();
        let f = boxed.as_any_mut().downcast_mut::<Flash>().unwrap();
        f.set_h7_layout(true);
        assert_ne!(f.read(&sys, 0x0C) & 1, 0, "CR1 LOCK1 set at reset");
        assert_ne!(f.read(&sys, 0x18) & 1, 0, "OPTCR OPTLOCK@0 at reset");
        f.write(&sys, 0x04, 0x45670123); // KEYR1 first key
        f.write(&sys, 0x04, 0xCDEF89AB); // KEYR1 second key
        assert_eq!(f.read(&sys, 0x0C) & 1, 0, "CR1 LOCK1 cleared by KEYR1 sequence");
        f.write(&sys, 0x0C, (1 << 2) | (5 << 8) | (1 << 7)); // SER1 + SNB1=5 + START1
        assert_ne!(f.read(&sys, 0x10) & 1, 0, "SR1 BSY1@0 while erase pending");
        assert_eq!(f.read(&sys, 0x0C) & (1 << 7), 0, "CR1 START1 self-cleared");
        <Flash as Peripheral>::flash_erase_applied(f);
        let sr1 = f.read(&sys, 0x10);
        assert_eq!(sr1 & 1, 0, "SR1 BSY1 dropped after erase applied");
        assert_ne!(sr1 & (1 << 16), 0, "SR1 EOP1@16 after erase");
        f.write(&sys, 0x14, 1 << 16); // CCR1 CLR_EOP1
        assert_eq!(f.read(&sys, 0x10) & (1 << 16), 0, "CCR1 CLR_EOP1 clears EOP1");
        // Canonical seats unaffected when the flip is off.
        let mut boxed2 = Flash::new("FLASH").unwrap();
        let g = boxed2.as_any_mut().downcast_mut::<Flash>().unwrap();
        g.write(&sys, 0x04, 0x45670123);
        g.write(&sys, 0x04, 0xCDEF89AB);
        assert_eq!(g.read(&sys, 0x10) & (1 << 31), 0, "F4 CR LOCK cleared at canonical seat");
    }

    // BF H743 config-streamer proof (fail-pre: QW1 read 0 while erase
    // pending and the queued erase range was the F4 sector map):
    // SR1.QW1@2 asserts while the sector erase is pending (guest waits
    // it before programming), the queued fill is the H7 128 KB sector
    // at 0x08020000 for SNB1=1, and both clear on erase confirm.
    #[test]
    fn h7_sr1_qw1_while_erase_pending_and_sector_geometry() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Flash::new("FLASH").unwrap();
        let f = boxed.as_any_mut().downcast_mut::<Flash>().unwrap();
        f.set_h7_layout(true);
        f.write(&sys, 0x04, 0x45670123);
        f.write(&sys, 0x04, 0xCDEF89AB);
        assert_eq!(f.read(&sys, 0x10) & (1 << 2), 0, "SR1 QW1 clear at idle");
        f.write(&sys, 0x0C, (1 << 2) | (1 << 8) | (1 << 7)); // SER1 + SNB1=1 + START1
        let sr1 = f.read(&sys, 0x10);
        assert_ne!(sr1 & 1, 0, "SR1 BSY1 while erase pending");
        assert_ne!(sr1 & (1 << 2), 0, "SR1 QW1 set while erase pending (guest wait)");
        let q = crate::system::take_flash_erase();
        assert_eq!(q, Some((0x0802_0000, 0x2_0000)), "H7 sector-1 erase range queued");
        <Flash as Peripheral>::flash_erase_applied(f);
        let sr1 = f.read(&sys, 0x10);
        assert_eq!(sr1 & 1, 0, "SR1 BSY1 dropped after confirm");
        assert_eq!(sr1 & (1 << 2), 0, "SR1 QW1 dropped after confirm");
    }
    fn g4_flash() -> (std::rc::Rc<crate::system::WasmSystem>, Box<dyn Peripheral>) {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Flash::new("FLASH").unwrap();
        boxed.as_any_mut().downcast_mut::<Flash>().unwrap().set_g4_layout(true);
        (sys, boxed)
    }

    #[test]
    fn g4_seat_unlock_sr_cr_optr() {
        let (sys, mut f) = g4_flash();
        assert_eq!(f.read(&sys, 0x14), 0xC000_0000, "G4 CR reset LOCK|OPTLOCK");
        // PDKEYR sequence unlocks.
        f.write(&sys, 0x04, 0x4567_0123);
        f.write(&sys, 0x04, 0xCDEF_89AB);
        assert_eq!(f.read(&sys, 0x14) & (1 << 31), 0, "PDKEYR unlock clears LOCK");
        // KEYR half-sequence records; CR store at 0x14.
        f.write(&sys, 0x08, 0x4567_0123);
        assert_eq!(f.read(&sys, 0x08), 0x4567_0123, "KEYR seat readback");
        f.write(&sys, 0x14, 1); // PG
        assert_eq!(f.read(&sys, 0x14) & 1, 1, "CR PG stores at G4 seat");
        // SR w1c at 0x10: force a PGSERR via a broken KEYR sequence, then clear.
        f.write(&sys, 0x08, 0xDEAD_BEEF);
        assert_ne!(f.read(&sys, 0x10) & (1 << 7), 0, "SR PGSERR at G4 seat");
        f.write(&sys, 0x10, 1 << 7);
        assert_eq!(f.read(&sys, 0x10) & (1 << 7), 0, "SR w1c clears");
        // OPTKEYR unlock then OPTR store + RDP level from bits 7:0.
        f.write(&sys, 0x0C, 0x0819_2A3B);
        f.write(&sys, 0x0C, 0x4C5D_6E7F);
        f.write(&sys, 0x20, 0x1234_56CC);
        assert_eq!(f.read(&sys, 0x20), 0x1234_56CC, "OPTR stores at G4 seat");
        let fl = f.as_any_mut().downcast_mut::<Flash>().unwrap();
        assert_eq!(fl.rdp_level(), 2, "RDP 0xCC = level 2 from OPTR bits7:0");
    }
    fn flash_l4() -> Box<dyn Peripheral> {
        let mut f = Flash::new("FLASH").unwrap();
        f.as_any_mut().downcast_mut::<Flash>().unwrap().set_l4_layout(true);
        f
    }

    fn unlock_all(f: &mut dyn Peripheral, sys: &System) {
        f.write(sys, 0x04, 0xF9D8F12D); // PDKEYR1
        f.write(sys, 0x04, 0xA8F451D4); // PDKEYR2
        f.write(sys, 0x08, 0x45670123); // KEYR1
        f.write(sys, 0x08, 0xCDEF89AB); // KEYR2
        f.write(sys, 0x0C, 0x08192A3B); // OPTKEYR1
        f.write(sys, 0x0C, 0x4C5D6E7F); // OPTKEYR2
    }

    // L4 seat map: PDKEYR@4/KEYR@8/OPTKEYR@C/SR@0x10/CR@0x14 with
    // LOCK+OPTLOCK composed on CR read (reset 0xC0000000), the full
    // unlock sequence clearing both, and a broken PDKEYR sequence
    // latching PGSERR.
}
