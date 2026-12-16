use crate::system::System;
use super::Peripheral;

pub struct Pwr {
    cr: u32,
    csr: u32,
    /// Regulator/overdrive state machine (F429 carry-over; the F407 SVD has
    /// no ODEN/ODSWEN/UDEN/VOS fields, but guests written against the family
    /// header still poke them — model the handshake so they observe silicon
    /// behavior instead of stuck bits):
    /// - VOSRDY (CSR bit 14): set after a voltage-scaling settle delay
    ///   (fixed instruction-count window after a VOS write), clear while
    ///   settling. F407 guests never write VOS (no field), so they always
    ///   see ready — same as before.
    /// - Overdrive (ODEN/ODSWEN/UDEN at CR bits 16/17/18, F429 layout):
    ///   ODEN starts a settle window, then ODRDY (CSR 16) sets; ODSWEN
    ///   starts a second window, then ODSWRDY (CSR 17) sets; UDEN trims to
    ///   under-drive (UDRDY CSR 18 follows the same window). Windows are
    ///   instruction-count based, like every other ready delay in the model.
    vos_settle_until: u64,
    od_settle_until: u64,
    odsw_settle_until: u64,
    ud_settle_until: u64,
    overdrive_en: bool,
    overdrive_sw_en: bool,
    underdrive_en: bool,
    /// STOP-mode low-power regulator active (LPDS bit 0 or FPDS bit 9
    /// set in CR): while set, VOSRDY reads 0 (regulator not "ready"
    /// until wake + settle). Cleared on wake; see the CR write path.
    stop_regulator: bool,
    /// STM32L4 reseating (stm32l476.svd PWR @0x40007000; set from SVD
    /// content by `from_svd` — CR1+SR1 present). L4 seats: CR1@0x00
    /// (LPMS[2:0]/DBP@8/VOS[10:9]/LPR@14), CR2@0x04, CR3@0x08, CR4@0x0C,
    /// SR1@0x10 (WUF1@0/WUF2@1../SBF@8/WUFI@15), SR2@0x14 (REGLPS@8/
    /// VOSF@10/PVDO@11), SCR@0x18 (CWUF1@0/CSBF@8 write-1 clears),
    /// PUCRx/PDCRx@0x20..0x5C. The internal csr latch keeps the F4
    /// bit positions (WUF@0, SBF@1); the L4 read composes SR1/SR2
    /// from it. Off = F4/F429 seats, byte-identical.
    l4_layout: bool,
    l4_cr2: u32,
    l4_cr3: u32,
    l4_cr4: u32,
    /// PUCR/PDCR stores, indexed (offset-0x20)/4 for 0x20..=0x5C.
    l4_pucr: [u32; 16],
    /// STM32H743 reseating (stm32h743.svd PWR @0x58024800; set from SVD
    /// content by `from_svd` — CPUCR present, H7-unique). Seats:
    /// CR1@0x00 (LPDS@0/PVDE@4/PLS@5-7/DBP@8/FLPS@9/SVOS@14-15/
    /// AVDEN@16/ALS@17-18 — stored in the canonical `cr` field, whose
    /// PVDE/PLS/DBP/VOS positions coincide), CSR1@0x04 (PVDO@4/
    /// ACTVOSRDY@13/ACTVOS@14-15/AVDO@16 composed from cr + the VOS
    /// settle window), CR2@0x08, CR3@0x0C, CPUCR@0x10 (PDDS_D1-3
    /// writable bits 0-2 stored; SBF@6/SBF_D1@7 composed from the
    /// canonical csr latch), D3CR@0x18 (VOS@14-15 stored, VOSRDY@13
    /// composed like ACTVOSRDY), WKUPCR@0x20 (WKUPC1@0 clears the
    /// wakeup latch), WKUPFR@0x24 (WKUPF1@0 = wakeup latch),
    /// WKUPEPR@0x28 verbatim. Off = F4/L4 seats, byte-identical.
    /// NOTE: the L4 detector (CR1+SR1) cannot fire here — H7 spells
    /// the status register CSR1, not SR1.
    h7_layout: bool,
    /// G4-family seat map (SVD-content detected in mod.rs: a PWR block
    /// defining PWR_CR1+PWR_SR1): CR1@0x00 / CR2@0x04 / CR3@0x08 /
    /// CR4@0x0C / SR1@0x10 / SR2@0x14 / SCR@0x18 instead of the F4
    /// CR@0x00 / CSR@0x04 map. The wakeup/standby latches stay in `csr`
    /// (bit0 = WUF, bit1 = SBF) and translate at the boundary: SR1
    /// WUF1@0 <- csr0, SBF@8 <- csr1, WUFI@15 <- any WUF; SCR CWUF1@0 /
    /// CSBF@8 clear them (w1c). CR2/CR3/CR4/CR5 + PUCR/PDCR banks are
    /// plain stores (reset values per SVD: CR1 0x200, CR3 0x8000,
    /// CR5 0x100).
    g4_layout: bool,
    cr2: u32,
    cr3: u32,
    cr4: u32,
    cr5: u32,
    pucr_pdcr: [u32; 14],
    h7_cr2: u32,
    h7_cr3: u32,
    h7_cpucr: u32,
    h7_d3cr: u32,
    h7_wkupepr: u32,
    /// H7 CR2 backup-regulator settle stamp: BRRDY (CR2 bit16, read-only)
    /// composes 1 once BREN (bit0) has been set for this window.
    bren_settle_until: u64,
    /// STM32WB0 PWRC reseating (stm32wb09.svd PWRC @0x48500000; set from
    /// SVD content by `from_svd` — a PWRC block defining CR1+SR1).
    /// Seats: CR1@0x00/CR2@0x04/CR3@0x08/CR4@0x0C (verbatim stores in
    /// cr/cr2/cr3/cr4), SR1@0x10 (wakeup flags composed from the csr
    /// latch: WUF1@1 + IWUF@15), SR2@0x14 (SMPSRDY@2 composed = 1 —
    /// the SMPS is ready at reset on silicon; SystemInit polls it
    /// before configuring CR5 and spins forever against a hole —
    /// PVDO@11 follows the CR2 PVDE law), CR5@0x1C, PUCRA..CR7@
    /// 0x20..0x34 (pucr_pdcr[0..6]), SR3@0x38 reads 0 (standby flags
    /// not modeled), tail 0x3C..0x94 verbatim stores (ENGTRIM@0x94
    /// included — SystemInit RMWs it from the ROM-trim defaults).
    /// There is no SCR on WB0 (0x18 is reserved, reads 0).
    wb0_layout: bool,
    wb0_tail: [u32; 24],
    /// STM32U5 reseating (stm32u585.svd PWR @0x46020800; set from SVD
    /// content by `from_svd` — a PWR block defining PWR_VOSR and no
    /// SR1). Seats: CR1@0x00/CR2@0x04/CR3@0x08 verbatim stores,
    /// VOSR@0x0C (VOS[17:16]/BOOSTEN@18 stored; VOSRDY@15 and
    /// BOOSTRDY@14 composed after the post-write settle window —
    /// TF-M/HAL SystemInit writes VOS, polls VOSRDY, writes BOOSTEN,
    /// polls BOOSTRDY, and spins forever against the F4 default
    /// layout where +0x0C reads 0),
    /// SVMCR..PRIVCFGR@0x10..0x34 verbatim tail stores.
    u5_layout: bool,
    u5_vosr: u32,
    u5_tail: [u32; 16],
    /// STM32H5 reseating (stm32h563.svd / stm32h573.svd PWR @0x44020800;
    /// set from SVD content by `from_svd` — a PWR block defining
    /// PWR_VOSCR+PWR_VOSSR; N6 also spells a VOSCR but at +0x20 with
    /// packed status, no VOSSR). Seats: PMCR@0x00 (reset SVOS=0b11 ->
    /// 0xC), PMSR@0x04 (STOPF@5/SBF@6 from the csr latch), VOSCR@0x10
    /// (VOS[5:4] stored; a change re-arms the VOS settle window),
    /// VOSSR@0x14 (reset 0x8 = VOSRDY@3; after a VOSCR write + settle:
    /// VOSRDY@3 + ACTVOSRDY@13 + ACTVOS[15:14]=requested VOS),
    /// BDCR@0x20/DBPCR@0x24 verbatim, BDSR@0x28 (BRRDY@16 composed
    /// after the BREN settle window), UCPDR@0x2C/SCCR@0x30/VMCR@0x34/
    /// USBSCR@0x38 verbatim, VMSR@0x3C composed (PVDO@22 F4 law,
    /// AVDO@19 follows AVDEN, USB33RDY@24 follows USB33DEN/SV,
    /// VDDIO2RDY@20 = 1 rail present), WUSCR@0x40 (CWUF1 w1c clears
    /// the wakeup latch), WUSR@0x44 (WUF1@0), WUCR@0x48/IORETR@0x50
    /// verbatim, SECCFGR@0x100/PRIVCFGR@0x104 verbatim stores.
    /// Zephyr nucleo_h563zi clock init polls VOSSR.VOSRDY after its
    /// VOSCR write and spins forever on the F4 seats (+0x10/+0x14 = 0).
    h5_layout: bool,
    h5_pmcr: u32,
    h5_voscr: u32,
    h5_vos_written: bool,
    h5_bdcr: u32,
    h5_dbpcr: u32,
    h5_ucpdr: u32,
    h5_sccr: u32,
    h5_vmcr: u32,
    h5_usbscr: u32,
    h5_wucr: u32,
    h5_ioretr: u32,
    h5_seccfgr: u32,
    h5_privcfgr: u32,
}
// PVD/VOSRDY model note: PLS[7:5] is observable — PVDO (CSR bit 2) follows
// it against a fixed emulated supply. The emulator has no analog rail, so
// the supply is pinned above every threshold: with PVDE set, PVDO reads 0
// (supply above threshold — the normal powered-board case); with PVDE
// clear, PVDO reads 1 (detection off, output forced high — exactly what
// RM0090 documents for PVDE=0). VOSRDY (CSR bit 14) reads 1 once the
// settle window after a VOS write elapses (see struct fields).

impl Default for Pwr {
    fn default() -> Self {
        Self {
            cr: 0x0000_0000,
            csr: 0x0000_0000,
            vos_settle_until: 0,
            od_settle_until: 0,
            odsw_settle_until: 0,
            ud_settle_until: 0,
            overdrive_en: false,
            overdrive_sw_en: false,
            underdrive_en: false,
            stop_regulator: false,
            l4_layout: false,
            l4_cr2: 0, l4_cr3: 0, l4_cr4: 0,
            l4_pucr: [0; 16],
            h7_layout: false,
            g4_layout: false, cr2: 0, cr3: 0, cr4: 0, cr5: 0, pucr_pdcr: [0; 14],
            h7_cr2: 0, h7_cr3: 0, h7_cpucr: 0, h7_d3cr: 0, h7_wkupepr: 0,
            bren_settle_until: 0,
            wb0_layout: false,
            wb0_tail: [0; 24],
            u5_layout: false,
            u5_vosr: 0,
            u5_tail: [0; 16],
            h5_layout: false,
            h5_pmcr: 0,
            h5_voscr: 0,
            h5_vos_written: false,
            h5_bdcr: 0,
            h5_dbpcr: 0,
            h5_ucpdr: 0,
            h5_sccr: 0,
            h5_vmcr: 0,
            h5_usbscr: 0,
            h5_wucr: 0,
            h5_ioretr: 0,
            h5_seccfgr: 0,
            h5_privcfgr: 0,
        }
    }
}

impl Pwr {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // "PWRC" = STM32WB0 spelling (stm32wb09.svd PWRC @0x48500000);
        // the wb0 seat flip in from_svd reseats it.
        if name == "PWR" || name == "PWRC" { Some(Box::new(Self::default())) } else { None }
    }

    /// STM32WB0 PWRC reseating flip (SVD-content detected in
    /// `from_svd`). See the field doc for the seat table.
    pub fn set_wb0_layout(&mut self, v: bool) { self.wb0_layout = v; }
    pub fn wb0_layout(&self) -> bool { self.wb0_layout }

    /// STM32L4 reseating flip (SVD-content detection in `from_svd`).
    pub fn set_l4_layout(&mut self, v: bool) { self.l4_layout = v; }
    pub fn l4_layout(&self) -> bool { self.l4_layout }

    /// STM32H743 reseating flip (SVD-content detection in `from_svd`:
    /// CPUCR present). See the field doc for the seat table. Seeds
    /// CPUCR.HOLD2F (bit 3) = 1 on the flip: on dual-core H7 silicon
    /// CM4 resets held (RM0399 §5.3; `HAL_PWREx_ReleaseCore(CM4)`
    /// clears `PWR_CPUCR_HOLD2`). The SVD CPUCR field list omits
    /// HOLD1/HOLD2 (bits 3/4 sit in the gap between PDDS_D3@2 and
    /// STOPF@5); positions follow RM0399/HAL. Single-core H743 has
    /// no live HOLD2F consumer, and the seed only sets bit 3 (the
    /// PDDS/STOPF/SBF composition is unchanged).
    pub fn set_h7_layout(&mut self, v: bool) {
        self.h7_layout = v;
        if v { self.h7_cpucr |= 1 << 3; }
    }
    pub fn h7_layout(&self) -> bool { self.h7_layout }
    /// SVD-content layout flip (mod.rs from_svd). Seeds the G4 reset
    /// values (CR1 DBP@8 = 0x200, CR3 EIWUL@15 = 0x8000, CR5 R1MODE@8
    /// = 0x100) so reset readback matches silicon.
    pub fn set_g4_layout(&mut self, g4: bool) {
        self.g4_layout = g4;
        if g4 {
            self.cr = 0x200;
            self.cr3 = 0x8000;
            self.cr5 = 0x100;
        }
    }

    pub fn g4_layout(&self) -> bool { self.g4_layout }

    /// STM32U5 reseating flip (SVD-content detection in `from_svd`:
    /// PWR_VOSR present, no SR1). See the field doc for the seat map.
    pub fn set_u5_layout(&mut self, v: bool) { self.u5_layout = v; }
    pub fn u5_layout(&self) -> bool { self.u5_layout }

    /// STM32H5 reseating flip (SVD-content detection in `from_svd`:
    /// PWR_VOSCR+PWR_VOSSR present). Seeds the PMCR reset value
    /// (SVOS[3:2] = 0b11 -> 0xC per SVD).
    pub fn set_h5_layout(&mut self, v: bool) {
        if v && !self.h5_layout { self.h5_pmcr = 0xC; }
        self.h5_layout = v;
    }
    pub fn h5_layout(&self) -> bool { self.h5_layout }

    /// G4 SR1 view: WUF1 (bit0) <- csr WUF, SBF (bit8) <- csr SBF,
    /// WUFI (bit15) <- any wakeup flag present.
    fn g4_sr1(&self) -> u32 {
        let mut v = 0u32;
        if self.csr & 1 != 0 { v |= 1; }
        if self.csr & (1 << 1) != 0 { v |= 1 << 8; }
        if v & 0x1F != 0 { v |= 1 << 15; }
        v
    }

    /// G4 SR2 view: PVDO (bit11) follows the CR2 PVDE rule (0 while
    /// watching a healthy rail, 1 with detection off — same contract as
    /// F4 CSR.PVDO); VOSF (bit10) = voltage-scaling IN PROGRESS flag
    /// (RM0394: 1 while scaling settles, 0 when ready — HAL waits for
    /// VOSF==0; same law as the L4 SR2 arm below).
    fn g4_sr2(&self) -> u32 {
        use crate::system::instruction_count;
        let mut v = 0u32;
        if self.cr2 & 1 == 0 { v |= 1 << 11; }
        if instruction_count() < self.vos_settle_until { v |= 1 << 10; }
        v
    }


    /// Set the wakeup flag (WUF, CSR bit 0). The emulator sets this when
    /// the core wakes from a WFI/WFE low-power state so firmware can
    /// confirm the wakeup source by reading PWR->CSR.
    /// NOTE: WUF is CSR bit 0 on silicon (SVD: PWR_CSR.WUF @0; SBF @1).
    /// Wake also exits the STOP low-power regulator state (LPDS/FPDS):
    /// VOSRDY re-arms its settle window (flash/regulator need the delay
    /// before reads are valid), and the stop_regulator latch clears.
    pub fn wakeup(&mut self) {
        use crate::system::instruction_count;
        self.csr |= 1 << 0;
        if self.stop_regulator {
            self.stop_regulator = false;
            self.vos_settle_until = instruction_count().wrapping_add(1_000);
        }
    }

    /// Enter standby entry bookkeeping (PDDS=1 + SLEEPDEEP WFI path): set
    /// the standby flag (SBF, CSR bit 1) so firmware waking later can tell
    /// STANDBY apart from STOP. Called by the driver when it observes the
    /// guest enter WFI sleep with PDDS set.
    pub fn enter_standby(&mut self) {
        self.csr |= 1 << 1;
    }

    /// Wakeup from standby: set WUF (CSR bit 0). SBF stays set until the
    /// guest clears it via CR CSBF (bit 3) — silicon behavior.
    /// Like wakeup(), exits the STOP low-power regulator state.
    pub fn wakeup_standby(&mut self) {
        use crate::system::instruction_count;
        self.csr |= 1 << 0;
        if self.stop_regulator {
            self.stop_regulator = false;
            self.vos_settle_until = instruction_count().wrapping_add(1_000);
        }
    }

    /// Clear WUF (CR CWUF, bit 2) / SBF (CR CSBF, bit 3). Called from the
    /// CR write path below.
    fn clear_flags(&mut self, value: u32) {
        if value & (1 << 2) != 0 {
            self.csr &= !(1 << 0);
        }
        if value & (1 << 3) != 0 {
            self.csr &= !(1 << 1);
        }
    }
}

impl Peripheral for Pwr {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        if self.h7_layout {
            use crate::system::instruction_count;
            let vos_ready = !self.stop_regulator
                && instruction_count() >= self.vos_settle_until;
            return match offset {
                0x00 => self.cr, // CR1 (masked at write)
                // CSR1: PVDO@4 (1 while PVDE=0 — F4 PVDO law at the H7
                // seat), ACTVOSRDY@13 (VOS settle elapsed, not in STOP
                // regulator), ACTVOS@14-15 (live SVOS from CR1),
                // AVDO@16 (follows AVDEN immediately).
                0x04 => {
                    let mut v = ((self.cr >> 14) & 0x3) << 14;
                    if self.cr & (1 << 4) == 0 { v |= 1 << 4; }
                    if vos_ready { v |= 1 << 13; }
                    if self.cr & (1 << 16) != 0 { v |= 1 << 16; }
                    v
                }
                // CR2: BREN@0/MONEN@4 stored; BRRDY@16 composed (1 once
                // BREN's settle window elapses, 0 while BREN clear);
                // VBATL/VBATH@20-21 read 0 (no VBAT rail modeled).
                0x08 => {
                    let mut v = self.h7_cr2;
                    if self.h7_cr2 & 1 != 0 && instruction_count() >= self.bren_settle_until {
                        v |= 1 << 16;
                    } else {
                        v &= !(1 << 16);
                    }
                    v
                }
                // CR3: writables stored; USB33RDY@26 composes when either
                // supply path is enabled (USUSB33DEN@24 direct/VBUS or
                // USBREGEN@25 internal regulator — PX4 FMUv6x board init
                // clears USBREGEN, sets USB33DEN, polls RDY; §loopd).
                0x0C => {
                    let mut v = self.h7_cr3;
                    if v & ((1 << 24) | (1 << 25)) != 0 { v |= 1 << 26; } else { v &= !(1 << 26); }
                    v
                }
                // CPUCR: PDDS bits 0-2 + HOLD2F@3/HOLD1F@4 stored
                // (dual-core boot-hold flags; see set_h7_layout);
                // STOPF@5 mirrors the wakeup latch; SBF@6/SBF_D1@7
                // from the canonical standby latch.
                0x10 => {
                    (self.h7_cpucr & 0x1F)
                        | (((self.csr & 1) << 5))
                        | (((self.csr >> 1) & 1) << 6)
                        | (((self.csr >> 1) & 1) << 7)
                }
                // D3CR: VOS@14-15 stored; VOSRDY@13 composed like ACTVOSRDY.
                0x18 => self.h7_d3cr | if vos_ready { 1 << 13 } else { 0 },
                0x20 => 0, // WKUPCR: write-only clear register
                0x24 => self.csr & 1, // WKUPFR: WKUPF1 = wakeup latch
                0x28 => self.h7_wkupepr,
                _ => 0,
            };
        }
        if self.wb0_layout {
            return match offset {
                0x00 => self.cr,
                0x04 => self.cr2,
                0x08 => self.cr3,
                0x0C => self.cr4,
                // SR1: wakeup flags from the csr latch — WUF1@1 (the
                // generic wakeup() latch) + IWUF@15 (any wakeup flag).
                0x10 => {
                    let wuf = self.csr & 1;
                    (wuf << 1) | (wuf << 15)
                }
                // SR2: SMPSRDY@2 composed = 1 (SMPS ready at reset —
                // SystemInit's first PWRC poll); PVDO@11 follows the
                // CR2 PVDE law (1 while detection off).
                0x14 => (1 << 2) | if self.cr2 & 1 == 0 { 1 << 11 } else { 0 },
                0x18 => 0, // reserved (no SCR on WB0)
                0x1C => self.cr5,
                0x20..=0x34 => {
                    let i = ((offset - 0x20) / 4) as usize;
                    self.pucr_pdcr.get(i).copied().unwrap_or(0)
                }
                0x38 => 0, // SR3: reset value; standby flags not modeled
                0x3C..=0x94 => self.wb0_tail[((offset - 0x3C) / 4) as usize],
                _ => 0,
            };
        }
        if self.g4_layout {
            return match offset {
                0x00 => self.cr,
                0x04 => self.cr2,
                0x08 => self.cr3,
                0x0C => self.cr4,
                0x10 => self.g4_sr1(),
                0x14 => self.g4_sr2(),
                0x18 => 0, // SCR is write-only status-clear
                0x20..=0x54 => {
                    let i = ((offset - 0x20) / 4) as usize;
                    self.pucr_pdcr.get(i).copied().unwrap_or(0)
                }
                0x80 => self.cr5,
                _ => 0,
            };
        }
        if self.l4_layout {
            return match offset {
                0x00 => self.cr,
                0x04 => self.l4_cr2,
                0x08 => self.l4_cr3,
                0x0C => self.l4_cr4,
                // SR1: WUF1@0 from csr bit0, SBF@8 from csr bit1,
                // WUFI@15 = any modeled wakeup pending.
                0x10 => {
                    let wuf = self.csr & 1;
                    wuf | (((self.csr >> 1) & 1) << 8) | (wuf << 15)
                }
                // SR2: REGLPS@8 (STOP regulator active), VOSF@10
                // (VOS settling), PVDO@11 (1 while PVDE=0 in CR2,
                // 0 watching a healthy rail — F4 PVDO law at L4 seats).
                0x14 => {
                    use crate::system::instruction_count;
                    let mut v = 0u32;
                    if self.stop_regulator { v |= 1 << 8; }
                    if instruction_count() < self.vos_settle_until { v |= 1 << 10; }
                    if self.l4_cr2 & 1 == 0 { v |= 1 << 11; }
                    v
                }
                0x18 => 0, // SCR: write-only clear register
                0x20..=0x5C => self.l4_pucr[((offset - 0x20) / 4) as usize],
                _ => 0,
            };
        }
        if self.u5_layout {
            use crate::system::instruction_count;
            return match offset {
                0x00 => self.cr,
                0x04 => self.cr2,
                0x08 => self.cr3,
                // VOSR (RM0454): VOS[17:16] + BOOSTEN@18 stored;
                // VOSRDY@15 = 1 once the post-write settle window
                // elapses, BOOSTRDY@14 follows BOOSTEN once settled
                // (TF-M SystemInit polls both in sequence).
                0x0C => {
                    let mut v = self.u5_vosr & !((1 << 15) | (1 << 14));
                    if instruction_count() >= self.vos_settle_until {
                        v |= 1 << 15;
                        if self.u5_vosr & (1 << 18) != 0 { v |= 1 << 14; }
                    }
                    v
                }
                0x10..=0x4C => self.u5_tail[((offset - 0x10) / 4) as usize],
                _ => 0,
            };
        }
        if self.h5_layout {
            use crate::system::instruction_count;
            let vos_ready = !self.stop_regulator
                && instruction_count() >= self.vos_settle_until;
            return match offset {
                0x00 => self.h5_pmcr,
                // PMSR: STOPF@5 mirrors the wakeup latch (csr0), SBF@6
                // the standby latch (csr1).
                0x04 => (((self.csr & 1) << 5) | (((self.csr >> 1) & 1) << 6)),
                0x10 => self.h5_voscr,
                // VOSSR: reset leaf = VOSRDY@3 only (SVD 0x8). After a
                // VOSCR write settles: VOSRDY + ACTVOSRDY + ACTVOS.
                0x14 => {
                    let mut v = 0u32;
                    if vos_ready {
                        v |= 1 << 3;
                        if self.h5_vos_written {
                            v |= 1 << 13;
                            v |= (((self.h5_voscr >> 4) & 3) << 14);
                        }
                    }
                    v
                }
                0x20 => self.h5_bdcr,
                0x24 => self.h5_dbpcr,
                // BDSR: BRRDY@16 once BREN's settle window elapses.
                0x28 => {
                    if self.h5_bdcr & 1 != 0 && instruction_count() >= self.bren_settle_until {
                        1 << 16
                    } else { 0 }
                }
                0x2C => self.h5_ucpdr,
                0x30 => self.h5_sccr,
                0x34 => self.h5_vmcr,
                0x38 => self.h5_usbscr,
                // VMSR: PVDO@22 (F4 law: 1 while PVDE=0), AVDO@19
                // follows AVDEN@8, VDDIO2RDY@20 = 1 (rail present),
                // USB33RDY@24 follows USB33DEN/SV in USBSCR.
                0x3C => {
                    let mut v = 1 << 20;
                    if self.h5_vmcr & 1 == 0 { v |= 1 << 22; }
                    if self.h5_vmcr & (1 << 8) != 0 { v |= 1 << 19; }
                    if self.h5_usbscr & ((1 << 24) | (1 << 25)) != 0 { v |= 1 << 24; }
                    v
                }
                0x40 => 0, // WUSCR write-only clear
                0x44 => self.csr & 1, // WUSR WUF1@0
                0x48 => self.h5_wucr,
                0x50 => self.h5_ioretr,
                0x100 => self.h5_seccfgr,
                0x104 => self.h5_privcfgr,
                _ => 0,
            };
        }
        match offset {
            0x00 => self.cr,
            // CSR: live PVD/VOSRDY/overdrive bits ORed over the latched
            // WUF/SBF/EWUP state. PVDO (bit 2): 0 while PVDE watches a
            // healthy rail, 1 when detection is off. VOSRDY (bit 14): 1
            // once the post-VOS-write settle window elapses (F407 guests
            // never write VOS, so always 1 for them). ODRDY/ODSWRDY/UDRDY
            // (bits 16/17/18-19): 1 once their enable's settle window
            // elapses (F429 overdrive/under-drive handshake).
            0x04 => {
                use crate::system::instruction_count;
                let now = instruction_count();
                let mut v = self.csr;
                if self.cr & (1 << 4) != 0 { v &= !(1 << 2); } else { v |= 1 << 2; }
                // BRR (bit 3): backup regulator ready follows BRE
                // (bit 9). NuttX stm32_pwr_enablebkp sets BRE then
                // polls BRR; without this compose the wait never ends
                // (found by PX4 fmu-v3 boot, spinning at the poll).
                if self.csr & (1 << 9) != 0 { v |= 1 << 3; } else { v &= !(1 << 3); }
                // STOP low-power regulator (LPDS/FPDS): VOSRDY reads 0
                // while the regulator is in low-power (until wake + settle).
                if self.stop_regulator { v &= !(1 << 14); }
                else if now >= self.vos_settle_until { v |= 1 << 14; } else { v &= !(1 << 14); }
                if self.overdrive_en && now >= self.od_settle_until { v |= 1 << 16; } else { v &= !(1 << 16); }
                if self.overdrive_sw_en && now >= self.odsw_settle_until { v |= 1 << 17; } else { v &= !(1 << 17); }
                if self.underdrive_en && now >= self.ud_settle_until { v |= 3 << 18; } else { v &= !(3 << 18); }
                v
            }
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        if self.h7_layout {
            match offset {
                // CR1: LPDS@0, PVDE@4, PLS@5-7, DBP@8, FLPS@9,
                // SVOS@14-15, AVDEN@16, ALS@17-18. SVOS change re-arms
                // the settle window (ACTVOSRDY/D3CR VOSRDY); LPDS|FLPS
                // arms the STOP-regulator hold (cleared by wakeup()).
                0x00 => {
                    use crate::system::instruction_count;
                    let old_svos = (self.cr >> 14) & 0x3;
                    const CR1_MASK: u32 = 1 | (1 << 4) | (0x7 << 5) | (1 << 8)
                        | (1 << 9) | (0x3 << 14) | (1 << 16) | (0x3 << 17);
                    self.cr = value & CR1_MASK;
                    if ((value >> 14) & 0x3) != old_svos {
                        self.vos_settle_until =
                            instruction_count().wrapping_add(1_000);
                    }
                    self.stop_regulator = value & 1 != 0 || value & (1 << 9) != 0;
                }
                // CSR1 is read-only status (composed on read).
                0x04 => {}
                0x08 => {
                    use crate::system::instruction_count;
                    const CR2_MASK: u32 = 1 | (1 << 4); // BREN + MONEN only
                    let old_bren = self.h7_cr2 & 1;
                    self.h7_cr2 = value & CR2_MASK;
                    if old_bren == 0 && self.h7_cr2 & 1 != 0 {
                        self.bren_settle_until =
                            instruction_count().wrapping_add(1_000);
                    }
                }
                0x0C => {
                    const CR3_MASK: u32 = 1 | (1 << 1) | (1 << 2) | (1 << 8)
                        | (1 << 9) | (1 << 24) | (1 << 25);
                    self.h7_cr3 = value & CR3_MASK;
                }
                0x10 => self.h7_cpucr = value & 0x1F, // PDDS_D1-3 + HOLD2/HOLD1
                0x18 => self.h7_d3cr = value & (0x3 << 14), // VOS only
                // WKUPCR: WKUPC1@0 clears WKUPF1 (the wakeup latch).
                0x20 => {
                    if value & 1 != 0 { self.csr &= !(1 << 0); }
                }
                0x28 => self.h7_wkupepr = value,
                _ => {}
            }
            return;
        }
        if self.wb0_layout {
            match offset {
                // CR1..CR4/CR5 + PUCRA..CR7 + tail (ENGTRIM@0x94):
                // verbatim stores — SystemInit/HAL RMW these (RAMRET
                // set/clear, SMPS BOM/NOSMPS in CR5, ENGTRIM trims).
                0x00 => { self.cr = value; }
                0x04 => { self.cr2 = value; }
                0x08 => { self.cr3 = value; }
                0x0C => { self.cr4 = value; }
                0x1C => { self.cr5 = value; }
                0x20..=0x34 => {
                    let i = ((offset - 0x20) / 4) as usize;
                    if let Some(r) = self.pucr_pdcr.get_mut(i) { *r = value; }
                }
                0x3C..=0x94 => { self.wb0_tail[((offset - 0x3C) / 4) as usize] = value; }
                _ => {} // SR1/SR2/SR3 are read-only status
            }
            return;
        }
        if self.g4_layout {
            match offset {
                // CR1: LPMS[2:0] FPD_STOP3 DBP8 VOS[10:9] LPR14.
                // VOS change re-arms the settle window (VOSF@SR2.10
                // reads 1 until it elapses — L4 CR1 arm precedent).
                0x00 => {
                    use crate::system::instruction_count;
                    let old_vos = (self.cr >> 9) & 3;
                    self.cr = value & 0x471F;
                    if ((value >> 9) & 3) != old_vos {
                        self.vos_settle_until =
                            instruction_count().wrapping_add(1_000);
                    }
                }
                0x04 => { self.cr2 = value; }
                0x08 => { self.cr3 = value; }
                0x0C => { self.cr4 = value; }
                0x18 => {
                    // SCR: CWUF1..5 (bits0..4) clear WUF, CSBF (bit8)
                    // clears SBF — w1c status clear.
                    if value & 0x1F != 0 { self.csr &= !1; }
                    if value & (1 << 8) != 0 { self.csr &= !(1 << 1); }
                }
                0x20..=0x54 => {
                    let i = ((offset - 0x20) / 4) as usize;
                    if let Some(r) = self.pucr_pdcr.get_mut(i) { *r = value; }
                }
                0x80 => { self.cr5 = value; }
                _ => {}
            }
            return;
        }
        if self.l4_layout {
            match offset {
                // CR1: LPMS[2:0] (000 run, 001 STOP0, 010 STOP1,
                // 011 STOP2, 101 standby), DBP@8, VOS[10:9], LPR@14.
                0x00 => {
                    use crate::system::instruction_count;
                    let old_vos = (self.cr >> 9) & 3;
                    self.cr = value & 0x4707;
                    if ((value >> 9) & 3) != old_vos {
                        self.vos_settle_until =
                            instruction_count().wrapping_add(1_000);
                    }
                    self.stop_regulator = value & 7 != 0;
                }
                0x04 => self.l4_cr2 = value & 0xFFFF,
                0x08 => self.l4_cr3 = value & 0xFFFF,
                0x0C => self.l4_cr4 = value & 0xFFFF,
                // SCR: CWUF1@0 clears WUF1 (csr bit0), CSBF@8 clears
                // SBF (csr bit1) — write-1-to-clear like silicon.
                0x18 => {
                    if value & 1 != 0 { self.csr &= !(1 << 0); }
                    if value & (1 << 8) != 0 { self.csr &= !(1 << 1); }
                }
                0x20..=0x5C => {
                    self.l4_pucr[((offset - 0x20) / 4) as usize] = value & 0xFFFF;
                }
                _ => {}
            }
            return;
        }
        if self.u5_layout {
            match offset {
                0x00 => { self.cr = value; }
                0x04 => { self.cr2 = value; }
                0x08 => { self.cr3 = value; }
                // VOSR write re-arms the VOSF settle window.
                0x0C => {
                    use crate::system::instruction_count;
                    self.u5_vosr = value;
                    self.vos_settle_until =
                        instruction_count().wrapping_add(1_000);
                }
                0x10..=0x4C => {
                    self.u5_tail[((offset - 0x10) / 4) as usize] = value;
                }
                _ => {}
            }
            return;
        }
        if self.h5_layout {
            match offset {
                // PMCR writables: LPMS@0, SVOS@2-3, FLPS@9, BOOSTE@12,
                // ETHERNETSO@16, SRAM3SO@23, SRAM2_16SO@24,
                // SRAM2_48SO@25, SRAM1SO@26 (CSSF/AVD_READY read-only).
                0x00 => {
                    const PMCR_MASK: u32 = 1 | (3 << 2) | (1 << 9) | (1 << 12)
                        | (1 << 16) | (1 << 23) | (7 << 24);
                    self.h5_pmcr = value & PMCR_MASK;
                }
                // VOSCR: VOS[5:4]; a change re-arms the settle window
                // (VOSSR reads 0 until it elapses).
                0x10 => {
                    use crate::system::instruction_count;
                    let old_vos = (self.h5_voscr >> 4) & 3;
                    self.h5_voscr = value & (3 << 4);
                    self.h5_vos_written = true;
                    if ((value >> 4) & 3) != old_vos {
                        self.vos_settle_until = instruction_count().wrapping_add(1_000);
                    }
                }
                0x20 => {
                    use crate::system::instruction_count;
                    let old_bren = self.h5_bdcr & 1;
                    self.h5_bdcr = value;
                    if old_bren == 0 && self.h5_bdcr & 1 != 0 {
                        self.bren_settle_until = instruction_count().wrapping_add(1_000);
                    }
                }
                0x24 => { self.h5_dbpcr = value; }
                0x2C => { self.h5_ucpdr = value; }
                0x30 => { self.h5_sccr = value; }
                0x34 => { self.h5_vmcr = value; }
                0x38 => { self.h5_usbscr = value; }
                // WUSCR: CWUF1@0 clears the wakeup latch.
                0x40 => {
                    if value & 1 != 0 { self.csr &= !(1 << 0); }
                }
                0x48 => { self.h5_wucr = value; }
                0x50 => { self.h5_ioretr = value; }
                0x100 => { self.h5_seccfgr = value; }
                0x104 => { self.h5_privcfgr = value; }
                _ => {} // PMSR/VOSSR/BDSR/VMSR/WUSR are read-only status
            }
            return;
        }
        match offset {
            0x00 => {
                use crate::system::instruction_count;
                self.clear_flags(value);
                // F407 mask (low 13 bits) PLUS the F429 family fields
                // (VOS[15:14], ODEN/ODSWEN/UDEN[18:16]) so family-header
                // guests observe the handshake instead of stuck bits.
                // VOS write re-arms the VOSRDY settle window.
                //
                // STOP-mode regulator bits are live, not just stored:
                // - LPDS (bit 0): low-power regulator in STOP. Observable:
                //   while STOP is entered with LPDS set, VOSRDY reads 0
                //   (regulator in low-power, not "ready") until wake +
                //   settle; the emulator's sleep drain calls pwr_wakeup,
                //   which starts the VOS settle window like a VOS write.
                // - FPDS (bit 9): flash power-down in STOP. Observable:
                //   while set, a post-wake flash access window applies —
                //   modeled as VOSRDY held 0 for the same settle window
                //   (flash needs the regulator back before reads are
                //   valid; silicon guarantees this via the wakeup delay).
                // Both clear on wake like the low-power state itself.
                let old_vos = (self.cr >> 14) & 3;
                let old_lpds = self.cr & 1 != 0;
                let old_fpds = self.cr & (1 << 9) != 0;
                self.cr = (self.cr & 0xE000) | (value & 0x1FFF)
                    | (value & (0x3 << 14)) | (value & (0x7 << 16));
                if ((value >> 14) & 3) != old_vos {
                    self.vos_settle_until =
                        instruction_count().wrapping_add(1_000);
                }
                let new_lpds = value & 1 != 0;
                let new_fpds = value & (1 << 9) != 0;
                if (new_lpds != old_lpds || new_fpds != old_fpds) && (new_lpds || new_fpds) {
                    // Entering a low-power STOP flavor: regulator leaves
                    // "ready" until wake re-arms it (see wakeup()).
                    self.stop_regulator = true;
                } else if !new_lpds && !new_fpds {
                    self.stop_regulator = false;
                }
                // Overdrive handshake edges (F429 §5.3): ODEN starts the
                // ODRDY window; ODSWEN (only after ODRDY) starts the
                // ODSWRDY window; UDEN (2-bit field, any nonzero) starts
                // the UDRDY window. Clearing an enable drops its ready at
                // once (silicon clears ready when the enable drops).
                let now = instruction_count();
                let oden = value & (1 << 16) != 0;
                let odswen = value & (1 << 17) != 0;
                let uden = (value >> 18) & 3 != 0;
                if oden && !self.overdrive_en {
                    self.od_settle_until = now.wrapping_add(5_000);
                }
                if odswen && !self.overdrive_sw_en {
                    self.odsw_settle_until = now.wrapping_add(5_000);
                }
                if uden && !self.underdrive_en {
                    self.ud_settle_until = now.wrapping_add(5_000);
                }
                self.overdrive_en = oden;
                self.overdrive_sw_en = odswen;
                self.underdrive_en = uden;
            }
            // CSR bit 0 (WUF) clears via CR CWUF (bit 2); bit 1 (SBF)
            // clears via CR CSBF (bit 3). WUF/SBF themselves are NOT
            // writable (silicon: read-only, cleared via CR). The two
            // rw config bits EWUP (bit 8) and BRE (bit 9) replace
            // verbatim — OR-only (the old mask) could neither set BRE
            // at all nor clear EWUP/BRE on an RMW clear.
            0x04 => {
                self.csr = (self.csr & !0x300) | (value & 0x300);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peripherals::Peripheral;

    #[test]
    fn vos_settle_and_overdrive_handshake() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let mut boxed = Pwr::new("PWR").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<Pwr>().unwrap();
        // F407 path unchanged: VOSRDY reads 1 with no VOS write ever.
        assert_ne!(p.read(&sys, 0x04) & (1 << 14), 0, "VOSRDY settled at reset");
        // VOS write drops VOSRDY for the settle window, then it returns.
        p.write(&sys, 0x00, 1 << 14);
        assert_eq!(p.read(&sys, 0x04) & (1 << 14), 0, "VOSRDY clears during settle");
        crate::system::INSTRUCTION_COUNT.fetch_add(2_000, Ordering::Relaxed);
        assert_ne!(p.read(&sys, 0x04) & (1 << 14), 0, "VOSRDY returns after window");
        // Overdrive handshake: ODEN -> ODRDY after its window (not before).
        p.write(&sys, 0x00, (1 << 16) | (1 << 8)); // ODEN + DBP (keep PWR clocked look)
        assert_eq!(p.read(&sys, 0x04) & (1 << 16), 0, "ODRDY not yet");
        crate::system::INSTRUCTION_COUNT.fetch_add(6_000, Ordering::Relaxed);
        assert_ne!(p.read(&sys, 0x04) & (1 << 16), 0, "ODRDY after settle");
        // Clearing ODEN drops ODRDY at once.
        p.write(&sys, 0x00, 1 << 8);
        assert_eq!(p.read(&sys, 0x04) & (1 << 16), 0, "ODRDY drops with ODEN");
        // Under-drive: UDEN field nonzero -> UDRDY pair after window.
        p.write(&sys, 0x00, (1 << 18) | (1 << 8));
        crate::system::INSTRUCTION_COUNT.fetch_add(6_000, Ordering::Relaxed);
        assert_ne!(p.read(&sys, 0x04) & (3 << 18), 0, "UDRDY after settle");
    }

    #[test]
    fn u5_vosr_vosf_settles_after_write() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let mut boxed = Pwr::new("PWR").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<Pwr>().unwrap();
        p.set_u5_layout(true);
        // TF-M SystemInit: write VOS (bits 17:16 = 0b11), poll VOSRDY.
        p.write(&sys, 0x0C, 0x0003_0000);
        assert_eq!(p.read(&sys, 0x0C) & (1 << 15), 0, "VOSRDY 0 while settling");
        crate::system::INSTRUCTION_COUNT.fetch_add(2_000, Ordering::Relaxed);
        let v = p.read(&sys, 0x0C);
        assert_ne!(v & (1 << 15), 0, "VOSRDY 1 after settle window");
        assert_eq!(v & (0x3 << 16), 0x3 << 16, "VOS field stored");
        assert_eq!(v & (1 << 14), 0, "BOOSTRDY 0 while BOOSTEN clear");
        // BOOSTEN (@18): BOOSTRDY (@14) follows after its own settle.
        p.write(&sys, 0x0C, 0x0007_0000);
        assert_eq!(p.read(&sys, 0x0C) & (1 << 14), 0, "BOOSTRDY 0 while settling");
        crate::system::INSTRUCTION_COUNT.fetch_add(2_000, Ordering::Relaxed);
        assert_ne!(p.read(&sys, 0x0C) & (1 << 14), 0, "BOOSTRDY 1 after BOOSTEN settle");
        // Tail stores round-trip (DBPR@0x28 used by BL2 Reset_Handler).
        p.write(&sys, 0x28, 1);
        assert_eq!(p.read(&sys, 0x28), 1, "DBPR stored");
    }

    #[test]
    fn stop_regulator_lpds_fpds_hold_vosrdy_until_wake() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let mut boxed = Pwr::new("PWR").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<Pwr>().unwrap();
        // LPDS set: VOSRDY drops at once (regulator in low-power)...
        p.write(&sys, 0x00, 1 | (1 << 8)); // LPDS + DBP
        assert_eq!(p.read(&sys, 0x04) & (1 << 14), 0, "VOSRDY 0 with LPDS");
        // ...and stays 0 across time (no settle elapse while stopped).
        crate::system::INSTRUCTION_COUNT.fetch_add(50_000, Ordering::Relaxed);
        assert_eq!(p.read(&sys, 0x04) & (1 << 14), 0, "VOSRDY held 0 while LPDS");
        // Wake: WUF sets, VOSRDY re-arms its settle window, then returns.
        p.wakeup();
        assert_ne!(p.read(&sys, 0x04) & 1, 0, "WUF on wake");
        assert_eq!(p.read(&sys, 0x04) & (1 << 14), 0, "VOSRDY settling after wake");
        crate::system::INSTRUCTION_COUNT.fetch_add(2_000, Ordering::Relaxed);
        assert_ne!(p.read(&sys, 0x04) & (1 << 14), 0, "VOSRDY back after wake settle");
        // FPDS alone behaves the same (flash power-down in STOP).
        p.write(&sys, 0x00, (1 << 9) | (1 << 8)); // FPDS + DBP
        assert_eq!(p.read(&sys, 0x04) & (1 << 14), 0, "VOSRDY 0 with FPDS");
        p.wakeup_standby();
        crate::system::INSTRUCTION_COUNT.fetch_add(2_000, Ordering::Relaxed);
        assert_ne!(p.read(&sys, 0x04) & (1 << 14), 0, "VOSRDY back after standby wake");
        // Clearing both bits without wake also exits (guest abort path).
        p.write(&sys, 0x00, 1 << 8);
        crate::system::INSTRUCTION_COUNT.fetch_add(2_000, Ordering::Relaxed);
        assert_ne!(p.read(&sys, 0x04) & (1 << 14), 0, "VOSRDY with LPDS/FPDS clear");
    }

    /// BRE (CSR bit 9) latches on write and BRR (bit 3) follows it;
    /// EWUP (bit 8) likewise replaces. RMW clears must clear. WUF
    /// latch is untouched by CSR writes. (PX4 fmu-v3 boot spun forever
    /// polling BRR with BRE dropped by the old 0x100-only OR mask.)
    #[test]
    fn bre_brr_handshake_and_ewup_replace() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Pwr::new("PWR").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<Pwr>().unwrap();
        assert_eq!(p.read(&sys, 0x04) & (1 << 3), 0, "BRR 0 at reset (BRE=0)");
        p.write(&sys, 0x04, 1 << 9); // BRE on
        let v = p.read(&sys, 0x04);
        assert_ne!(v & (1 << 9), 0, "BRE latched");
        assert_ne!(v & (1 << 3), 0, "BRR ready follows BRE");
        p.write(&sys, 0x04, 0); // RMW clear (NuttX enablebkp(false) path)
        let v = p.read(&sys, 0x04);
        assert_eq!(v & (1 << 9), 0, "BRE cleared by write");
        assert_eq!(v & (1 << 3), 0, "BRR drops with BRE");
        p.write(&sys, 0x04, 1 << 8); // EWUP on
        assert_ne!(p.read(&sys, 0x04) & (1 << 8), 0, "EWUP latched");
        p.write(&sys, 0x04, 0);
        assert_eq!(p.read(&sys, 0x04) & (1 << 8), 0, "EWUP cleared by write");
        p.wakeup();
        p.write(&sys, 0x04, 0x300);
        assert_ne!(p.read(&sys, 0x04) & 1, 0, "WUF survives CSR writes");
    }

    // STM32L4 seats: CR1 LPMS=STOP2 stores + STOP latch; wakeup lands
    // at SR1 WUF1@0 (SBF@8 clear); standby latches SBF@8; SCR clears
    // land at the L4 bit positions; CR2/PUCRB verbatim.
    #[test]
    fn l4_seats_cr1_sr1_scr() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Pwr::new("PWR").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<Pwr>().unwrap();
        p.set_l4_layout(true);
        p.write(&sys, 0x00, 0x3 | (1 << 9)); // LPMS=011 STOP2, VOS=01
        assert_eq!(p.read(&sys, 0x00) & 0x4707, 0x3 | (1 << 9), "CR1 readback");
        assert_ne!(p.read(&sys, 0x14) & (1 << 8), 0, "SR2 REGLPS while STOP2 armed");
        p.wakeup();
        let sr1 = p.read(&sys, 0x10);
        assert_ne!(sr1 & 1, 0, "SR1 WUF1@0 on wake");
        assert_eq!(sr1 & (1 << 8), 0, "SR1 SBF@8 clear after STOP wake");
        p.enter_standby();
        assert_ne!(p.read(&sys, 0x10) & (1 << 8), 0, "SR1 SBF@8 after standby entry");
        p.write(&sys, 0x18, 1 << 8); // SCR CSBF
        assert_eq!(p.read(&sys, 0x10) & (1 << 8), 0, "SCR CSBF clears SBF");
        p.write(&sys, 0x18, 1); // SCR CWUF1
        assert_eq!(p.read(&sys, 0x10) & 1, 0, "SCR CWUF1 clears WUF1");
        p.write(&sys, 0x04, 0x00FF); // CR2 PVDE + PLS window
        assert_eq!(p.read(&sys, 0x04), 0x00FF, "CR2 readback");
        p.write(&sys, 0x28, 0x1234); // PUCRB
        assert_eq!(p.read(&sys, 0x28), 0x1234, "PUCRB readback");
        // F4 seats unaffected when the flip is off (fresh instance).
        let mut boxed2 = Pwr::new("PWR").unwrap();
        let q = boxed2.as_any_mut().downcast_mut::<Pwr>().unwrap();
        q.wakeup();
        assert_ne!(q.read(&sys, 0x04) & 1, 0, "F4 CSR WUF@0 unchanged");
        assert_eq!(q.read(&sys, 0x10), 0, "F4 SR1 offset reads 0");
    }

    // STM32H743 seats: CR1 SVOS write drops ACTVOSRDY/D3CR VOSRDY for
    // the settle window and CSR1 ACTVOS mirrors SVOS; PVDO@4 follows
    // PVDE in CR1; wakeup lands at WKUPFR WKUPF1@0 (cleared by WKUPCR
    // WKUPC1); standby latches CPUCR SBF@6/SBF_D1@7; CR2/CR3/WKUPEPR
    // round-trip at H7 seats; PDDS bits store in CPUCR.
    #[test]
    fn h7_seats_cr1_csr1_cpucr_wkupfr() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let mut boxed = Pwr::new("PWR").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<Pwr>().unwrap();
        p.set_h7_layout(true);
        // Reset: ACTVOSRDY ready, PVDO=1 (PVDE clear), ACTVOS=0.
        let csr1 = p.read(&sys, 0x04);
        assert_ne!(csr1 & (1 << 13), 0, "ACTVOSRDY ready at reset");
        assert_ne!(csr1 & (1 << 4), 0, "PVDO@4 with PVDE clear");
        // SVOS=01 write: ACTVOS mirrors, ready drops, then returns.
        p.write(&sys, 0x00, (1 << 4) | (1 << 14)); // PVDE + SVOS=01
        let csr1 = p.read(&sys, 0x04);
        assert_eq!((csr1 >> 14) & 0x3, 1, "ACTVOS mirrors SVOS");
        assert_eq!(csr1 & (1 << 13), 0, "ACTVOSRDY settling after SVOS write");
        assert_eq!(csr1 & (1 << 4), 0, "PVDO@4 watching a healthy rail (PVDE set)");
        assert_eq!(p.read(&sys, 0x18) & (1 << 13), 0, "D3CR VOSRDY settling");
        crate::system::INSTRUCTION_COUNT.fetch_add(2_000, Ordering::Relaxed);
        assert_ne!(p.read(&sys, 0x04) & (1 << 13), 0, "ACTVOSRDY after settle");
        assert_ne!(p.read(&sys, 0x18) & (1 << 13), 0, "D3CR VOSRDY after settle");
        // CR1 readback (PVDE+SVOS), CR2/CR3/WKUPEPR seats.
        assert_eq!(p.read(&sys, 0x00) & ((1 << 4) | (0x3 << 14)), (1 << 4) | (1 << 14), "CR1 readback");
        p.write(&sys, 0x08, 1 | (1 << 4));
        assert_eq!(p.read(&sys, 0x08), 1 | (1 << 4), "CR2 readback");
        p.write(&sys, 0x0C, (1 << 1) | (1 << 25)); // LDOEN + USBREGEN
        let cr3 = p.read(&sys, 0x0C);
        assert_ne!(cr3 & (1 << 1), 0, "CR3 LDOEN stored");
        assert_ne!(cr3 & (1 << 26), 0, "CR3 USB33RDY follows USBREGEN");
        p.write(&sys, 0x0C, 1 << 24); // USB33DEN only (PX4 FMUv6x init path)
        assert_ne!(p.read(&sys, 0x0C) & (1 << 26), 0, "CR3 USB33RDY follows USB33DEN");
        p.write(&sys, 0x0C, 0);
        assert_eq!(p.read(&sys, 0x0C) & (1 << 26), 0, "CR3 USB33RDY clears with both enables off");
        p.write(&sys, 0x28, 0x3 | (1 << 8));
        assert_eq!(p.read(&sys, 0x28), 0x3 | (1 << 8), "WKUPEPR readback");
        // Wakeup flag at WKUPFR, cleared via WKUPCR.
        p.wakeup();
        assert_ne!(p.read(&sys, 0x24) & 1, 0, "WKUPF1@0 on wake");
        p.write(&sys, 0x20, 1); // WKUPC1
        assert_eq!(p.read(&sys, 0x24) & 1, 0, "WKUPC1 clears WKUPF1");
        // Standby latch at CPUCR SBF@6/SBF_D1@7; PDDS bits store.
        p.enter_standby();
        let cpucr = p.read(&sys, 0x10);
        assert_ne!(cpucr & (1 << 6), 0, "CPUCR SBF@6");
        assert_ne!(cpucr & (1 << 7), 0, "CPUCR SBF_D1@7");
        p.write(&sys, 0x10, 0x5); // PDDS_D1 + PDDS_D3
        assert_eq!(p.read(&sys, 0x10) & 0x7, 0x5, "CPUCR PDDS readback");
        // D3CR VOS store.
        p.write(&sys, 0x18, 2 << 14);
        assert_eq!((p.read(&sys, 0x18) >> 14) & 0x3, 2, "D3CR VOS readback");
        // Dual-core boot hold: HOLD2F (bit 3) seeds set on the H7 flip
        // (CM4 held in reset on silicon); HAL release = clear bit 3
        // (HAL_PWREx_ReleaseCore); HOLD1F (bit 4) stores likewise.
        // PDDS bits survive a HOLD round-trip.
        let mut boxed3 = Pwr::new("PWR").unwrap();
        let r = boxed3.as_any_mut().downcast_mut::<Pwr>().unwrap();
        r.set_h7_layout(true);
        assert_ne!(r.read(&sys, 0x10) & (1 << 3), 0, "HOLD2F set at H7 reset (CM4 held)");
        r.write(&sys, 0x10, (1 << 3) | 0x5); // HOLD2 + PDDS_D1/D3
        assert_eq!(r.read(&sys, 0x10) & 0x1F, 0xD, "CPUCR HOLD2+PDDS store");
        r.write(&sys, 0x10, 0x5); // release CM4: HOLD2 cleared
        assert_eq!(r.read(&sys, 0x10) & 0x1F, 0x5, "CPUCR HOLD2 release");
        r.write(&sys, 0x10, (1 << 4) | 0x2); // HOLD1 + PDDS_D2
        assert_eq!(r.read(&sys, 0x10) & 0x1F, 0x12, "CPUCR HOLD1 store");
    }

    // H7 CR2 BRRDY: read-only, composes 1 after BREN's settle window,
    // 0 while BREN clear; VBATL/VBATH read-only 0. (OpenMV4 burned its
    // 1000-tick HAL timeout in HAL_PWREx_EnableBkUpReg polling BRRDY.)
    #[test]
    fn h7_cr2_brrdy_after_bren_settle() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let mut boxed = Pwr::new("PWR").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<Pwr>().unwrap();
        p.set_h7_layout(true);
        assert_eq!(p.read(&sys, 0x08) & (1 << 16), 0, "BRRDY 0 at reset (BREN clear)");
        p.write(&sys, 0x08, 1); // BREN on
        assert_eq!(p.read(&sys, 0x08) & (1 << 16), 0, "BRRDY settling");
        crate::system::INSTRUCTION_COUNT.fetch_add(2_000, Ordering::Relaxed);
        assert_ne!(p.read(&sys, 0x08) & (1 << 16), 0, "BRRDY after settle");
        p.write(&sys, 0x08, 0); // BREN off
        assert_eq!(p.read(&sys, 0x08) & (1 << 16), 0, "BRRDY drops with BREN");
        // Read-only VBAT bits ignore writes.
        p.write(&sys, 0x08, 0xF << 20);
        assert_eq!(p.read(&sys, 0x08) & (0xF << 20), 0, "VBATL/VBATH read-only 0");
    }
    // WB0 PWRC seats (stm32wb09.svd PWRC @0x48500000): SR2 SMPSRDY@2
    // composes 1 at reset (SystemInit polls it before the CR5 SMPS
    // config — against a benign hole the guest spins forever);
    // SR1/SR3 reset 0 (the wakeup-restore gate stays closed); CR2
    // RAMRET RMW round-trips; ENGTRIM@0x94 stores.
    #[test]
    fn wb0_pwrc_seats_and_smpsrdy() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Pwr::new("PWRC").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<Pwr>().unwrap();
        p.set_wb0_layout(true);
        assert_ne!(p.read(&sys, 0x14) & (1 << 2), 0, "SMPSRDY set at reset");
        assert_ne!(p.read(&sys, 0x14) & (1 << 11), 0, "PVDO=1 while PVDE clear");
        assert_eq!(p.read(&sys, 0x10), 0, "SR1 reset 0 (no spurious wakeup restore)");
        assert_eq!(p.read(&sys, 0x38), 0, "SR3 reset 0");
        // RAMRET1|2|3 set then GPIORET clear (the SystemInit sequence).
        let v = p.read(&sys, 0x04) | (0x7 << 5);
        p.write(&sys, 0x04, v);
        assert_eq!(p.read(&sys, 0x04) & (0x7 << 5), 0x7 << 5, "CR2 RAMRET round-trip");
        let v = p.read(&sys, 0x04) & !(1 << 8);
        p.write(&sys, 0x04, v);
        // PVDE on (CR2 bit0): PVDO drops (healthy rail).
        let v = p.read(&sys, 0x04) | 1;
        p.write(&sys, 0x04, v);
        assert_eq!(p.read(&sys, 0x14) & (1 << 11), 0, "PVDO=0 watching PVDE");
        assert_ne!(p.read(&sys, 0x14) & (1 << 2), 0, "SMPSRDY stays composed");
        // CR5 + ENGTRIM verbatim stores (SystemInit RMW paths).
        p.write(&sys, 0x1C, 0x1234);
        assert_eq!(p.read(&sys, 0x1C), 0x1234, "CR5 round-trip");
        p.write(&sys, 0x94, 0xABCD);
        assert_eq!(p.read(&sys, 0x94), 0xABCD, "ENGTRIM round-trip");
        // SR2 is read-only status: writes ignored.
        p.write(&sys, 0x14, 0);
        assert_ne!(p.read(&sys, 0x14) & (1 << 2), 0, "SR2 write ignored");
    }

    #[test]
    fn g4_seats_cr1_sr1_scr() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = Pwr::new("PWR").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<Pwr>().unwrap();
        p.set_g4_layout(true);
        assert_eq!(p.read(&sys, 0x00), 0x200, "CR1 reset DBP");
        assert_eq!(p.read(&sys, 0x08), 0x8000, "CR3 reset EIWUL");
        p.write(&sys, 0x00, 0x200 | (1 << 9)); // DBP + VOS=01
        assert_eq!(p.read(&sys, 0x00), 0x200 | (1 << 9), "CR1 store");
        p.write(&sys, 0x04, 1); // CR2 PVDE on
        assert_eq!(p.read(&sys, 0x14) & (1 << 11), 0, "SR2 PVDO 0 with PVDE");
        p.enter_standby();
        assert_ne!(p.read(&sys, 0x10) & (1 << 8), 0, "SR1 SBF@8 after standby entry");
        p.wakeup();
        let sr1 = p.read(&sys, 0x10);
        assert_ne!(sr1 & 1, 0, "SR1 WUF1@0 after wakeup");
        assert_ne!(sr1 & (1 << 15), 0, "SR1 WUFI@15 with wakeup pending");
        p.write(&sys, 0x18, 1); // SCR CWUF1
        assert_eq!(p.read(&sys, 0x10) & 1, 0, "SCR CWUF1 clears WUF1");
        p.write(&sys, 0x18, 1 << 8); // SCR CSBF
        assert_eq!(p.read(&sys, 0x10) & (1 << 8), 0, "SCR CSBF clears SBF");
        // PUCR bank store.
        p.write(&sys, 0x20, 0x5);
        assert_eq!(p.read(&sys, 0x20), 0x5, "PUCRA store");
    }

    // G4 SR2.VOSF polarity (RM0394: 1 = scaling in progress, 0 = ready;
    // HAL_PWREx_ControlVoltageScaling waits for VOSF==0). The old
    // compose set VOSF=1 at rest forever (inverted) and the CR1 arm
    // never re-armed the settle window.
    #[test]
    fn g4_vosf_settles_to_zero() {
        use crate::system::INSTRUCTION_COUNT;
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let mut boxed = Pwr::new("PWR").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<Pwr>().unwrap();
        p.set_g4_layout(true);
        assert_eq!(p.read(&sys, 0x14) & (1 << 10), 0, "VOSF ready (0) at rest");
        p.write(&sys, 0x00, 0x200 | (2 << 9)); // DBP + VOS=10 (change from reset 01)
        assert_ne!(p.read(&sys, 0x14) & (1 << 10), 0, "VOSF=1 during settle after VOS write");
        INSTRUCTION_COUNT.fetch_add(2_000, Ordering::Relaxed);
        assert_eq!(p.read(&sys, 0x14) & (1 << 10), 0, "VOSF back to 0 after settle");
        // Same-value rewrite does not restart the window.
        p.write(&sys, 0x00, 0x200 | (2 << 9));
        assert_eq!(p.read(&sys, 0x14) & (1 << 10), 0, "VOSF stays 0 on RMW rewrite");
    }
}
