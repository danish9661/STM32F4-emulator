use regex::Regex;
use crate::system::System;
use super::Peripheral;

// 17 ports (A..Q): STM32N657 carries banks N,O,P,Q beyond the
// F4/H7 A..K set (census pin n657_map_claims_svd_seats panicked
// "Invalid GPIO port N" before this extension, 2026-12-15).
const NUM_PORTS: usize = 17;

#[derive(Clone, Copy)]
pub struct Pin {
    port: u8,
    pin: u8,
}

impl Pin {
    pub fn from_str(name: &str) -> Self {
        let name = name.to_uppercase();
        let re = Regex::new(r"^P?([A-Z])(\d+)$").unwrap();
        let captures = re.captures(&name).expect("Pin name invalid");
        let port = captures.get(1).unwrap().as_str().chars().next().unwrap();
        let port = GpioPorts::port_index(port);
        let pin: u8 = captures.get(2).unwrap().as_str().parse().unwrap();
        assert!(pin < 16);
        Self { port, pin }
    }

    pub fn new(port: u8, pin: u8) -> Self {
        Self { port, pin }
    }
}

pub struct GpioPorts {
    pub read_callbacks: [Vec<(u8, Box<dyn FnMut(&System) -> bool>)>; NUM_PORTS],
    pub write_callbacks: [Vec<(u8, Box<dyn FnMut(&System, bool)>)>; NUM_PORTS],
    // Input state set from external (JS bridge)
    input_state: [u16; NUM_PORTS],
    // Tri-state mask: pins the harness has ever driven via
    // set_input_pin. Undriven input pins resolve through their
    // internal pull (PUPDR) on IDR reads; driven pins read the
    // harness level (an external driver always wins over a weak
    // internal pull, on silicon and here).
    input_driven: [u16; NUM_PORTS],
    // Output state from ODR writes
    output_state: [u16; NUM_PORTS],
}

impl Default for GpioPorts {
    fn default() -> Self {
        let read_callbacks: [Vec<(u8, Box<dyn FnMut(&System) -> bool>)>; NUM_PORTS] =
            Default::default();
        let write_callbacks: [Vec<(u8, Box<dyn FnMut(&System, bool)>)>; NUM_PORTS] =
            Default::default();
        let mut g = GpioPorts {
            read_callbacks,
            write_callbacks,
            input_state: [0; NUM_PORTS],
            input_driven: [0; NUM_PORTS],
            output_state: [0; NUM_PORTS],
        };
        g.register_eth_mirrors();
        g.register_sdio_d0_mirror();
        g
    }
}

impl GpioPorts {
    pub fn port_index(letter: char) -> u8 {
        match letter {
            'A'..='Q' => letter as u8 - b'A',
            _ => panic!("Invalid GPIO port {}", letter),
        }
    }

    pub fn add_read_callback(&mut self, pin: Pin, cb: impl FnMut(&System) -> bool + 'static) {
        self.read_callbacks[pin.port as usize].push((pin.pin, Box::new(cb)));
    }

    /// Ethernet MII/RMII pin mirrors (RMII AF11 wiring + MII COL): live
    /// activity levels ORed into IDR reads. TX_EN (PB11) is HIGH across
    /// the paced TX wire time; CRS_DV (PA7) and the RXD activity mirror
    /// (PC4/PC5) across the RX wire time; COL (PA3) from an applied
    /// collision until that TX's wire end; MDIO (PA2)/MDC (PC1) idle
    /// HIGH (pull-ups; MDIO ops complete within a tick). RMII mirrors
    /// apply when SYSCFG PMC selects RMII, COL when it selects MII;
    /// firmware muxes AF itself (the model ORs like any input — leave
    /// ODR alone on these pins). Nibble data and clocks are electrical-
    /// only: no firmware can sample 25/50 MHz data, so activity levels
    /// are the complete observable contract.
    ///
    /// PPS pin mirror (PTP PPS output, RMII AF11-adjacent PB5 on the
    /// Discovery rig): `eth_pps_pin(sys)` reads the live PPS square-wave
    /// level (50% duty at the PTPPPSCR rate, TSE-gated) ORed into IDR —
    /// the firmware-visible "PPS pin itself" (the edge counter stays the
    /// scope probe; this mirror is what guest code polls).
    pub fn register_eth_mirrors(&mut self) {
        // SYSCFG PMC bit 23: 1 = RMII, 0 = MII.
        fn rmii(sys: &System) -> bool {
            sys.p.syscfg.borrow().pmc & 0x80_0000 != 0
        }
        self.add_read_callback(Pin::new(1, 11), move |sys: &System| {
            rmii(sys) && crate::peripherals::eth::eth_mii_signals(sys).0
        });
        self.add_read_callback(Pin::new(0, 7), move |sys: &System| {
            rmii(sys) && crate::peripherals::eth::eth_mii_signals(sys).1
        });
        self.add_read_callback(Pin::new(2, 4), move |sys: &System| {
            rmii(sys) && crate::peripherals::eth::eth_mii_signals(sys).1
        });
        self.add_read_callback(Pin::new(2, 5), move |sys: &System| {
            rmii(sys) && crate::peripherals::eth::eth_mii_signals(sys).1
        });
        self.add_read_callback(Pin::new(0, 2), |_| true); // MDIO idle
        self.add_read_callback(Pin::new(2, 1), |_| true); // MDC idle
        self.add_read_callback(Pin::new(0, 3), move |sys: &System| {
            !rmii(sys) && crate::peripherals::eth::eth_mii_signals(sys).2
        });
        // PPS pin mirror (PB5): live PPS square-wave level, TSE-gated.
        // Reads the PTP block WITHOUT the with_ptp slot scan (that scan
        // borrows every peripheral slot — calling it from inside this
        // read callback, which itself runs under the GPIO slot borrow
        // held by the IDR read path, panics "already borrowed"). The
        // math below duplicates eth_pps_level on the directly-held PTP
        // block — INCLUDING the ptp_advance(now) freshness step (a pure
        // residue read goes stale whenever the dashboard is the only
        // reader: the PTP-block tick may last have run many idle ticks
        // ago, and eth_pps_level's own advance can't help from here).
        self.add_read_callback(Pin::new(1, 5), move |sys: &System| {
            for slot in &sys.p.peripherals {
                // PTP block: MAC base +0x700 (0x40028700 on F407).
                if slot.start == 0x4002_8700 {
                    let mut b = match slot.peripheral.try_borrow_mut() {
                        Ok(b) => b,
                        Err(_) => return false,
                    };
                    if let Some(mac) = b.as_any_mut().downcast_mut::<crate::peripherals::eth::EthernetMac>() {
                        mac.ptp_advance(sys, crate::system::instruction_count());
                        return mac.pps_pin_level();
                    }
                    return false;
                }
            }
            false
        });
    }

    /// SDIO DAT0 busy-line mirror (PC8 on F4 SDIO boards): the card
    /// holds DAT0 low while a write block programs (`sdio_d0_busy`,
    /// gated on the SDIO POWER bits so PC8 reads normally until the
    /// guest powers the SDIO block). NuttX's write-complete wait
    /// polls this pin / takes its EXTI rising edge — without the
    /// mirror it never releases (PX4 mkfatfs hang). Atomic-only read
    /// (reentrancy rule, same as the ETH mirrors).
    pub fn register_sdio_d0_mirror(&mut self) {
        self.add_read_callback(Pin::new(2, 8), |_| crate::system::sdio_d0_ready());
        // H7 SDMMC2 DAT0 = PB14 (RM0433): same busy-line contract —
        // PX4/NuttX mmcsd_waitstatus polls PB14 via IDR before every
        // write CMD; without this mirror the undriven pin reads 0
        // forever and mkfatfs parks in eventwait (FMUv6C census).
        // POWERED-gated like PC8 (inert until an SDMMC POW write).
        self.add_read_callback(Pin::new(1, 14), |_| crate::system::sdio_d0_ready());
    }

    pub fn add_write_callback(&mut self, pin: Pin, cb: impl FnMut(&System, bool) + 'static) {
        self.write_callbacks[pin.port as usize].push((pin.pin, Box::new(cb)));
    }

    pub fn set_input_pin(&mut self, port: u8, pin: u8, value: bool) {
        // Out-of-range port/pin (register-derived mux fields can carry
        // any byte): no such pin on silicon — inert no-op, never panic.
        if (port as usize) >= NUM_PORTS || pin >= 16 {
            return;
        }
        self.input_driven[port as usize] |= 1 << pin;
        if value {
            self.input_state[port as usize] |= 1 << pin;
        } else {
            self.input_state[port as usize] &= !(1 << pin);
        }
    }

    pub fn read_input_pin(&self, port: u8, pin: u8) -> bool {
        if (port as usize) >= NUM_PORTS || pin >= 16 {
            return false;
        }
        (self.input_state[port as usize] >> pin) & 1 != 0
    }

    /// Packed reset-carve-out snapshot for one port: low 16 bits =
    /// harness-driven levels (`input_state`), high 16 bits = driven
    /// mask (`input_driven`). Undriven pins MUST round-trip as
    /// undriven (mask bit clear) so PUPDR pulls keep resolving after
    /// a watchdog reboot — restoring every pin through
    /// `set_input_pin` would mark undriven pull-up pins driven-low
    /// forever (MicroPython WB55 USRSW PC4 census, fwhunt11b).
    /// Out-of-range port reads 0.
    pub fn input_snapshot(&self, port: u8) -> u32 {
        if (port as usize) >= NUM_PORTS {
            return 0;
        }
        (self.input_state[port as usize] as u32) | ((self.input_driven[port as usize] as u32) << 16)
    }

    pub fn read_output_pin(&self, port: u8, pin: u8) -> bool {
        if (port as usize) >= NUM_PORTS || pin >= 16 {
            return false;
        }
        (self.output_state[port as usize] >> pin) & 1 != 0
    }

    /// Raw pad level peek for analog consumers (COMP pin inputs):
    /// input|output state WITHOUT the read callbacks. Callbacks may
    /// borrow sibling named fields (the ETH mirrors read SYSCFG PMC),
    /// which panics when the caller runs under the SYSCFG borrow —
    /// exactly the F3 COMP-in-SYSCFG case. Mirror pins are ETH
    /// activity, not analog pad inputs, so excluding them is right.
    pub fn pin_level_raw(&self, port: u8, pin: u8) -> bool {
        if (port as usize) >= NUM_PORTS || pin >= 16 {
            return false;
        }
        (self.input_state[port as usize] | self.output_state[port as usize]) >> pin & 1 != 0
    }

    pub fn read_port(&mut self, sys: &System, port: u8) -> u16 {
        self.read_port_inner(sys, port, None)
    }

    /// IDR read path: `read_port` plus internal pull resolution.
    /// An undriven pin in input (MODER=00) or AF (MODER=10) mode
    /// reads its PUPDR pull
    /// (01 = pull-up → 1, 10 = pull-down → 0); a harness-driven pin
    /// reads the driven level regardless of pull. Needed by real
    /// strap-read code (PX4 board-ID: configure pull-down, read;
    /// configure pull-up, read — an undriven pulled-up pin MUST
    /// read 1 or the strap decodes wrong). Internal consumers
    /// (EXTI/SPI/CS/COMP pad peeks) keep `read_port`'s raw levels.
    pub fn read_port_idr(&mut self, sys: &System, port: u8, mode: u32, pupd: u32) -> u16 {
        self.read_port_inner(sys, port, Some((mode, pupd)))
    }

    fn read_port_inner(&mut self, sys: &System, port: u8, pulls: Option<(u32, u32)>) -> u16 {
        // Register-derived port codes (v8m EXTI EXTICR full-byte field,
        // COMP muxes) can name ports beyond NUM_PORTS: silicon has no
        // such port — the line/pin reads 0. Never index out of bounds.
        if (port as usize) >= NUM_PORTS {
            return 0;
        }
        // A pin driven as output (ODR/BSRR) reads back as that level on STM32.
        let mut v = self.input_state[port as usize] | self.output_state[port as usize];
        if let Some((mode, pupd)) = pulls {
            let driven = self.input_driven[port as usize];
            for pin in 0..16u8 {
                if driven & (1 << pin) != 0 {
                    continue;
                }
                // Pulls resolve in input (00) and alternate-function
                // (10) modes — RM0433 §11.3.12 "the weak pull-up and
                // pull-down resistors are activated or not depending
                // on PUPDR" in AF configuration (SDMMC2 DAT0 idle-high
                // via pull-up; PX4 FMUv6C waitstatus reads it here).
                // Output mode (01) is driver-dominated; analog (11)
                // disables pulls by hardware (§11.3.13).
                let m = (mode >> (pin * 2)) & 0x3;
                if m == 0b01 || m == 0b11 {
                    continue;
                }
                match (pupd >> (pin * 2)) & 0x3 {
                    0b01 => v |= 1 << pin,
                    0b10 => v &= !(1 << pin),
                    _ => {}
                }
            }
        }
        for (pin, cb) in &mut self.read_callbacks[port as usize] {
            if cb(sys) {
                v |= 1 << *pin;
            }
        }
        // TIM OCx/OCxN pad resolution (AF-muxed outputs): REPLACE the
        // bit, not OR — a timer driving LOW must override a stale ODR
        // bit or pull residue, like silicon. Runs after the OR
        // callbacks so a TIM AF function wins on shared pins (PB11
        // TIM2_CH4 AF1 vs ETH TX_EN, PC8 TIM8_CH3 AF3 vs SDIO DAT0):
        // the AF nibble selects exactly one function. Atomics only
        // (system::tim_pin_pad_level) — this runs under the GPIO
        // borrow, so slot scans would panic "already borrowed".
        for pin in 0..16u8 {
            // F1 AFIO-remap resolver as the fallback (F4 maps never
            // publish AFIO_F1_PRESENT, so this is None there): the
            // MAPR field, not an AFR nibble, routes the TIM channel.
            let resolved = crate::system::tim_pin_pad_level(port, pin)
                .or_else(|| crate::system::f1_tim_pad_level(port, pin));
            if let Some(level) = resolved {
                if level {
                    v |= 1 << pin;
                } else {
                    v &= !(1 << pin);
                }
            }
        }
        v
    }

    pub fn write_port(&mut self, sys: &System, port: u8, pin: u8, value: bool) {
        if (port as usize) >= NUM_PORTS {
            return;
        }
        for (pin_cb, cb) in &mut self.write_callbacks[port as usize] {
            if *pin_cb == pin {
                cb(sys, value);
            }
        }
    }

    pub fn set_output_pin(&mut self, port: u8, pin: u8, value: bool) {
        if (port as usize) >= NUM_PORTS || pin >= 16 {
            return;
        }
        if value {
            self.output_state[port as usize] |= 1 << pin;
        } else {
            self.output_state[port as usize] &= !(1 << pin);
        }
    }
}

#[derive(Default)]
pub struct Gpio {
    port_letter: char,
    port: u8,
    mode: u32,
    otype: u32,
    ospeed: u32,
    pupd: u32,
    od: u32,
    id: u32,
    lck: u32,
    /// LCKR lock-key sequence state (see the 0x1C write arm): 0 = idle,
    /// 1/2 = steps completed; `lck_pending` holds the step-1 LCKk bits.
    lck_seq: u8,
    lck_pending: u32,
    afrl: u32,
    afrh: u32,
    bsrr: u32,
    /// F103 (F1) layout flip (SVD-content detection in `from_svd` — see
    /// `set_f1_layout`): the guest sees CRL@0x00/CRH@0x04 nibbles
    /// (MODE[1:0]+CNF[3:2] per pin), IDR@0x08, ODR@0x0C, BSRR@0x10,
    /// BRR@0x14, LCKR@0x18 instead of the F4 MODER/OTYPER/... map.
    /// Canonical internal state stays F4-style (`mode`/`otype`/`pupd`/
    /// `ospeed`/`od` above); translation happens at the read/write
    /// boundary like the WB USART/RCC seats. The raw nibbles are kept
    /// in `f1_crl`/`f1_crh` because the canonical fields collapse
    /// distinctions the guest can read back (output rate MODE 01/10/11,
    /// input analog vs floating) — writes decode nibble -> canonical
    /// AND store the nibble; reads compose from the nibble store.
    /// Off = F4 map, byte-identical.
    f1_layout: bool,
    f1_crl: u32,
    f1_crh: u32,
    /// BRR register present (STM32F0/G0 GPIO @0x28 — the reset-only
    /// sibling of BSRR; F4 silicon has no BRR, the seat is reserved).
    /// Set from SVD content by `from_svd` (a GPIO block defining
    /// BRR). STM32Duino's digitalWrite LOW path stores to BRR on
    /// F0/G0 builds (objdump-verified), so without it LED-off never
    /// lands on those maps. Off = F4 map, byte-identical.
    has_brr: bool,
}

impl Gpio {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if let Some(block) = name.strip_prefix("GPIO") {
            let port_letter = block.chars().next().unwrap();
            let port = GpioPorts::port_index(port_letter);
            Some(Box::new(Self { port_letter, port, ..Self::default() }))
        } else {
            None
        }
    }

    /// F103 layout flip (SVD-content detection in `from_svd`: a GPIO
    /// block defining CRL+CRH and no MODER). Seeds the F1 reset state
    /// (CRL=CRH=0x44444444, all pins floating inputs) on first flip.
    pub fn set_f1_layout(&mut self, v: bool) {
        self.f1_layout = v;
        if v && self.f1_crl == 0 && self.f1_crh == 0 {
            self.f1_crl = 0x4444_4444;
            self.f1_crh = 0x4444_4444;
        }
        if v {
            // Publish the seeded words so the F1 TIM pad resolver sees
            // the reset state (all floating inputs: never AF).
            crate::system::f1_gpio_store(self.port as usize, false, self.f1_crl);
            crate::system::f1_gpio_store(self.port as usize, true, self.f1_crh);
        }
    }
    pub fn f1_layout(&self) -> bool { self.f1_layout }

    /// BRR-present flip (SVD-content detection in `from_svd`: a GPIO
    /// block defining BRR — F0/G0 maps).
    pub fn set_has_brr(&mut self, v: bool) { self.has_brr = v; }
    pub fn has_brr(&self) -> bool { self.has_brr }

    fn f1_nibble(&self, pin: u8) -> u32 {
        if pin < 8 {
            (self.f1_crl >> (pin * 4)) & 0xF
        } else {
            (self.f1_crh >> ((pin - 8) * 4)) & 0xF
        }
    }

    /// Decode one F1 nibble (MODE=bits1:0, CNF=bits3:2) into the
    /// canonical F4 fields for `pin`:
    /// - MODE=00 input: canonical MODER=00; CNF=10 (pull) -> PUPDR
    ///   from the ODR bit (01 up / 10 down, re-synced on ODR writes);
    ///   CNF=00 analog / 01 floating / 11 reserved -> PUPDR=00.
    /// - MODE!=00 output: canonical MODER=01 (CNF 00/01) or 10 AF
    ///   (CNF 10/11); OTYPER = CNF&1 (open-drain); OSPEEDR witnesses
    ///   the F1 rate (01->med, 10->low, 11->high; internal only — F1
    ///   has no OSPEEDR register to read back).
    fn f1_apply_nibble(&mut self, pin: u8, nib: u32) {
        let mode = nib & 0x3;
        let cnf = (nib >> 2) & 0x3;
        let m2 = pin * 2;
        if mode == 0 {
            self.mode &= !(0b11 << m2);
            self.pupd &= !(0b11 << m2);
            if cnf == 2 {
                // Input pull-up/down: ODR bit selects the direction.
                let upd = if (self.od >> pin) & 1 != 0 { 0b01 } else { 0b10 };
                self.pupd |= upd << m2;
            }
        } else {
            let moder = if cnf >= 2 { 0b10 } else { 0b01 };
            self.mode = (self.mode & !(0b11 << m2)) | (moder << m2);
            if cnf & 1 != 0 {
                self.otype |= 1 << pin;
            } else {
                self.otype &= !(1 << pin);
            }
            let ospeed = match mode { 1 => 0b01, 2 => 0b00, _ => 0b10 };
            self.ospeed = (self.ospeed & !(0b11 << m2)) | (ospeed << m2);
        }
    }

    /// Re-sync the canonical PUPDR field of an F1 input-pull pin from
    /// its ODR bit (F1 hardware: ODR selects pull-up vs pull-down for
    /// CNF=10 input pins). No-op for every other pin shape.
    fn f1_sync_pupd(&mut self, pin: u8) {
        let nib = self.f1_nibble(pin);
        if nib & 0x3 == 0 && (nib >> 2) & 0x3 == 2 {
            let m2 = pin * 2;
            self.pupd &= !(0b11 << m2);
            let upd = if (self.od >> pin) & 1 != 0 { 0b01 } else { 0b10 };
            self.pupd |= upd << m2;
        }
    }

    /// Locked-pin nibble mask for CRL (pins 0-7) / CRH (pins 8-15),
    /// from an engaged LCKR (LCKK bit16 + LCKk bits) — same lock the
    /// F4 arms consult via `self.lck`.
    fn f1_lock_mask(&self, hi: bool) -> u32 {
        if self.lck & (1 << 16) == 0 {
            return 0;
        }
        let mut m = 0u32;
        for p in 0..8u8 {
            let pin = if hi { p + 8 } else { p };
            if self.lck & (1 << pin) != 0 {
                m |= 0xF << (p * 4);
            }
        }
        m
    }

    /// Debug-port reservation (AFIO MAPR SWJ_CFG, F1 repo gpio.rs
    /// `dbg_reserved`): with the debug port enabled these pins belong
    /// to SWJ/JTAG and GPIO config writes are ignored (nibbles keep
    /// their old value). 000 full SWJ: PA13/14/15 + PB3/4 reserved.
    /// 001 (no NJTRST): PB4 free. 010 (JTAG off, SW on): PA15/PB3/PB4
    /// free, PA13/14 stay SWD. 100 (all off): all five free.
    fn f1_swj_mask(&self, sys: &System, hi: bool) -> u32 {
        let swj = sys.p.syscfg.borrow().swj_cfg();
        let mut m = 0u32;
        for p in 0..8u8 {
            let pin = if hi { p + 8 } else { p };
            let reserved = match (self.port, pin) {
                (0, 13) | (0, 14) => swj != 0b100,
                (0, 15) | (1, 3) => swj != 0b010 && swj != 0b100,
                (1, 4) => swj != 0b001 && swj != 0b010 && swj != 0b100,
                _ => false,
            };
            if reserved { m |= 0xF << (p * 4); }
        }
        m
    }

    /// F1 CRL/CRH write: locked nibbles keep their old value; changed
    /// nibbles decode into canonical state; pins entering output mode
    /// re-drive their ODR level (F1 repo behavior — a preset ODR bit
    /// appears on the pin as soon as the mode flips to output), pins
    /// leaving output clear the shared output state (F4 MODER arm).
    /// SWJ-reserved nibbles lock exactly like LCKR-locked ones
    /// (`f1_swj_mask`); syscfg is a named field (not a slot), so the
    /// borrow here cannot re-enter this GPIO slot.
    fn f1_write_cr(&mut self, sys: &System, hi: bool, value: u32) {
        let locked = self.f1_lock_mask(hi) | self.f1_swj_mask(sys, hi);
        let old_word = if hi { self.f1_crh } else { self.f1_crl };
        let new_word = (value & !locked) | (old_word & locked);
        if hi {
            self.f1_crh = new_word;
        } else {
            self.f1_crl = new_word;
        }
        Self::iter_port_reg_changes(old_word, new_word, 4, |pin, nib| {
            let pin = if hi { pin + 8 } else { pin };
            let nib = nib as u32;
            self.f1_apply_nibble(pin, nib);
            let odr_bit = (self.od >> pin) & 1 != 0;
            if nib & 0x3 != 0 {
                sys.p.gpio.borrow_mut().set_output_pin(self.port, pin, odr_bit);
                sys.p.gpio.borrow_mut().write_port(sys, self.port, pin, odr_bit);
            } else {
                sys.p.gpio.borrow_mut().set_output_pin(self.port, pin, false);
            }
        });
        // Publish the post-lock composed word for the F1 TIM pad
        // resolver (system::f1_tim_pad_level). Locked/SWJ-reserved
        // nibbles keep their old value in `new_word`, so the mirror
        // always matches what the guest reads back.
        crate::system::f1_gpio_store(self.port as usize, hi, new_word);
    }

    /// LCKR lock-key sequence, shared by the F4 (0x1C) and F1 (0x18)
    /// seats (extracted verbatim from the F4 write arm).
    fn write_lck_seq(&mut self, value: u32) {
        const KEY: u32 = 1 << 16;
        if value & KEY != 0 && self.lck & KEY == 0 && self.lck_seq == 0 {
            self.lck_seq = 1;
            self.lck_pending = value & 0xFFFF;
        } else if value & KEY == 0 && self.lck_seq == 1 {
            if value & 0xFFFF == self.lck_pending {
                self.lck_seq = 2;
            } else {
                self.lck_seq = 0;
            }
        } else if value & KEY != 0 && self.lck_seq == 2 {
            if value & 0xFFFF == self.lck_pending {
                self.lck = KEY | self.lck_pending;
            }
            self.lck_seq = 0;
        } else {
            self.lck_seq = 0;
            if self.lck & KEY == 0 {
                self.lck = value & 0x1FFFF;
            }
        }
    }

    fn iter_port_reg_changes(old_value: u32, new_value: u32, stride: u8, mut f: impl FnMut(u8, u8)) {
        let mut changes = old_value ^ new_value;
        let stride_mask = 0xFF >> (8 - stride);
        while changes != 0 {
            let right_most_bit = changes.trailing_zeros() as u8;
            let pin = right_most_bit / stride;
            if pin < 16 {
                let v = (new_value >> (pin * stride)) as u8 & stride_mask;
                f(pin, v);
            }
            changes &= !(stride_mask as u32) << (pin * stride);
        }
    }
}

impl Peripheral for Gpio {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        if self.f1_layout {
            return match offset {
                0x00 => self.f1_crl,
                0x04 => self.f1_crh,
                0x08 => {
                    sys.advance_timers_for_idr();
                    let port_idr = sys.p.gpio.borrow_mut().read_port_idr(sys, self.port, self.mode, self.pupd);
                    port_idr as u32
                }
                0x0C => self.od,
                // BSRR/BRR are write-only on F1 silicon (read 0, same
                // canonical choice as the F4 BSRR seat below).
                0x10 => 0,
                0x14 => 0,
                0x18 => self.lck,
                _ => 0,
            };
        }
        match offset {
            0x00 => {
                // MODER
                self.mode
            }
            0x04 => self.otype,
            0x08 => self.ospeed,
            0x0C => self.pupd,
            0x10 => {
                // IDR - read pin states (with internal pull resolution).
                // Advance timers first so TIM pad levels resolved
                // below are counter-accurate at this read point.
                sys.advance_timers_for_idr();
                let port_idr = sys.p.gpio.borrow_mut().read_port_idr(sys, self.port, self.mode, self.pupd);
                port_idr as u32
            }
            0x14 => {
                // ODR
                self.od
            }
            0x18 => {
                // BSRR (write-only)
                0
            }
            0x1C => self.lck,
            0x20 => self.afrl,
            0x24 => self.afrh,
            _ => 0,
        }
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if self.f1_layout {
            match offset {
                0x00 => self.f1_write_cr(sys, false, value),
                0x04 => self.f1_write_cr(sys, true, value),
                0x08 => { /* IDR is read-only */ }
                0x0C => {
                    let old = self.od;
                    self.od = value;
                    Self::iter_port_reg_changes(old, value, 1, |pin, val| {
                        let is_set = val != 0;
                        sys.p.gpio.borrow_mut().set_output_pin(self.port, pin, is_set);
                        sys.p.gpio.borrow_mut().write_port(sys, self.port, pin, is_set);
                        self.f1_sync_pupd(pin);
                    });
                }
                0x10 => {
                    // BSRR (F1 seat): low half set, high half reset —
                    // identical semantics to the F4 BSRR arm below.
                    let set = value & 0xFFFF;
                    let reset = (value >> 16) & 0xFFFF;
                    for pin in 0..16u8 {
                        if set & (1 << pin) != 0 {
                            self.od |= 1 << pin;
                            sys.p.gpio.borrow_mut().set_output_pin(self.port, pin, true);
                            sys.p.gpio.borrow_mut().write_port(sys, self.port, pin, true);
                            self.f1_sync_pupd(pin);
                        }
                        if reset & (1 << pin) != 0 {
                            self.od &= !(1 << pin);
                            sys.p.gpio.borrow_mut().set_output_pin(self.port, pin, false);
                            sys.p.gpio.borrow_mut().write_port(sys, self.port, pin, false);
                            self.f1_sync_pupd(pin);
                        }
                    }
                }
                0x14 => {
                    // BRR (F1-only): clear ODR bits 15:0.
                    let reset = value & 0xFFFF;
                    for pin in 0..16u8 {
                        if reset & (1 << pin) != 0 {
                            self.od &= !(1 << pin);
                            sys.p.gpio.borrow_mut().set_output_pin(self.port, pin, false);
                            sys.p.gpio.borrow_mut().write_port(sys, self.port, pin, false);
                            self.f1_sync_pupd(pin);
                        }
                    }
                }
                0x18 => self.write_lck_seq(value),
                _ => {}
            }
            return;
        }
        match offset {
            0x00 => {
                // MODER: locked pins (LCKR LCKk + LCKK engaged) ignore
                // writes (silicon freezes the whole port config until
                // reset). Only the unlocked pins take the new mode.
                let mut value = value;
                if self.lck & (1 << 16) != 0 {
                    let locked = self.lck & 0xFFFF;
                    for pin in 0..16u8 {
                        if locked & (1 << pin) != 0 {
                            let mask = 0b11 << (pin * 2);
                            value = (value & !mask) | (self.mode & mask);
                        }
                    }
                }
                let old = self.mode;
                self.mode = value;
                Self::iter_port_reg_changes(old, value, 2, |pin, new_mode| {
                    let is_output = new_mode == 0b01 || new_mode == 0b10;
                    if !is_output {
                        sys.p.gpio.borrow_mut().set_output_pin(self.port, pin, false);
                    }
                });
            }
            // OTYPER/OSPEEDR/PUPDR/AFRL/AFRH freeze under an engaged
            // LCKK for the selected pins (same rule as MODER above).
            0x04 => {
                let mut value = value;
                if self.lck & (1 << 16) != 0 {
                    let locked = self.lck & 0xFFFF;
                    value = (value & !locked) | (self.otype & locked);
                }
                self.otype = value;
            }
            0x08 => {
                let mut value = value;
                if self.lck & (1 << 16) != 0 {
                    for pin in 0..16u8 {
                        if self.lck & (1 << pin) != 0 {
                            let mask = 0b11 << (pin * 2);
                            value = (value & !mask) | (self.ospeed & mask);
                        }
                    }
                }
                self.ospeed = value;
            }
            0x0C => {
                let mut value = value;
                if self.lck & (1 << 16) != 0 {
                    for pin in 0..16u8 {
                        if self.lck & (1 << pin) != 0 {
                            let mask = 0b11 << (pin * 2);
                            value = (value & !mask) | (self.pupd & mask);
                        }
                    }
                }
                self.pupd = value;
            }
            0x10 => { /* IDR is read-only */ }
            0x14 => {
                let old = self.od;
                self.od = value;
                Self::iter_port_reg_changes(old, value, 1, |pin, val| {
                    let is_set = val != 0;
                    sys.p.gpio.borrow_mut().set_output_pin(self.port, pin, is_set);
                    sys.p.gpio.borrow_mut().write_port(sys, self.port, pin, is_set);
                });
            }
            0x18 => {
                // BSRR
                let set = value & 0xFFFF;
                let reset = (value >> 16) & 0xFFFF;
                for pin in 0..16u8 {
                    if set & (1 << pin) != 0 {
                        self.od |= 1 << pin;
                        sys.p.gpio.borrow_mut().set_output_pin(self.port, pin, true);
                        sys.p.gpio.borrow_mut().write_port(sys, self.port, pin, true);
                    }
                    if reset & (1 << pin) != 0 {
                        self.od &= !(1 << pin);
                        sys.p.gpio.borrow_mut().set_output_pin(self.port, pin, false);
                        sys.p.gpio.borrow_mut().write_port(sys, self.port, pin, false);
                    }
                }
            }
            0x1C => {
                // LCKR: the lock key sequence is W(1<<16|LCKk) → W(LCKk) →
                // W(1<<16|LCKk) → R(LCKK set confirms). Once LCKK (bit 16)
                // reads set, the selected LCKk pins are frozen (see
                // MODER/OTYPER/OSPEEDR/PUPDR/AFRL/AFRH arms).
                self.write_lck_seq(value);
            }
            0x20 => {
                let mut value = value;
                if self.lck & (1 << 16) != 0 {
                    for pin in 0..8u8 {
                        if self.lck & (1 << pin) != 0 {
                            let mask = 0xF << (pin * 4);
                            value = (value & !mask) | (self.afrl & mask);
                        }
                    }
                }
                self.afrl = value;
            }
            0x24 => {
                let mut value = value;
                if self.lck & (1 << 16) != 0 {
                    for pin in 8..16u8 {
                        if self.lck & (1 << pin) != 0 {
                            let mask = 0xF << ((pin - 8) * 4);
                            value = (value & !mask) | (self.afrh & mask);
                        }
                    }
                }
                self.afrh = value;
            }
            0x28 => {
                // BRR (F0/G0 only, SVD-gated): reset ODR bits [15:0].
                if self.has_brr {
                    let reset = value & 0xFFFF;
                    for pin in 0..16u8 {
                        if reset & (1 << pin) != 0 {
                            self.od &= !(1 << pin);
                            sys.p.gpio.borrow_mut().set_output_pin(self.port, pin, false);
                            sys.p.gpio.borrow_mut().write_port(sys, self.port, pin, false);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> &'static crate::system::WasmSystem {
        let sys = crate::system::WasmSystem::new();
        crate::init_for_test(sys);
        crate::sys()
    }

    fn wr(sys: &crate::system::System, addr: u32, v: u32) { sys.p.write(sys, addr, 4, v); }
    fn rd(sys: &crate::system::System, addr: u32) -> u32 { sys.p.read(sys, addr, 4) }

    fn flip_f1(sys: &crate::system::System, base: u32, v: bool) {
        let mut seen = false;
        for s in sys.p.peripherals.iter() {
            if s.start == base {
                if let Some(g) = s.peripheral.borrow_mut().as_any_mut().downcast_mut::<Gpio>() {
                    seen = true;
                    g.set_f1_layout(v);
                }
            }
        }
        assert!(seen, "GPIO slot at {base:#x} found");
    }

    // F103 pilot pin: PC13 output push-pull via the CRH nibble, driven
    // through BSRR/BRR/ODR at F1 seats; IDR reads the driven level back.
    // Canonical state (MODER/OTYPER) must mirror the nibble decode.
    #[test]
    fn f1_pc13_via_crh_bsrr_brr() {
        let sys = setup();
        let c = 0x4002_0800u32; // GPIOC on the default (F4) test map; the
                                // f1 seats are offset-based, base-free.
        flip_f1(&sys, c, true);
        // CRH reset reads back 0x44444444 (floating inputs).
        assert_eq!(rd(&sys, c + 0x04), 0x4444_4444, "CRH reset value");
        // PC13 -> output PP 50 MHz: nibble 0b0011 at bits [23:20].
        let crh = (0x4444_4444u32 & !(0xFu32 << 20)) | (0x3 << 20);
        wr(&sys, c + 0x04, crh);
        assert_eq!((rd(&sys, c + 0x04) >> 20) & 0xF, 0x3, "CRH PC13 nibble readback");
        assert_eq!(rd(&sys, c + 0x04) & 0xF, 0x4, "other nibbles untouched");
        // Canonical mirror: MODER pin13 = 01 (output), OTYPER = 0 (PP).
        {
            let mut checked = false;
            for s in sys.p.peripherals.iter() {
                if s.start == c {
                    let mut b = s.peripheral.borrow_mut();
                    if let Some(g) = b.as_any_mut().downcast_ref::<Gpio>() {
                        checked = true;
                        assert_eq!((g.mode >> 26) & 0x3, 0b01, "canonical MODER PC13 = output");
                        assert_eq!((g.otype >> 13) & 1, 0, "canonical OTYPER PC13 = PP");
                    }
                }
            }
            assert!(checked, "GPIOC slot downcast");
        }
        // BSRR set bit13 (F1 seat 0x10) -> ODR + IDR both show it.
        wr(&sys, c + 0x10, 1 << 13);
        assert_ne!(rd(&sys, c + 0x0C) & (1 << 13), 0, "ODR PC13 after BSRR set");
        assert_ne!(rd(&sys, c + 0x08) & (1 << 13), 0, "IDR PC13 reads driven level");
        // BRR (F1 seat 0x14) clears it.
        wr(&sys, c + 0x14, 1 << 13);
        assert_eq!(rd(&sys, c + 0x0C) & (1 << 13), 0, "ODR PC13 after BRR");
        assert_eq!(rd(&sys, c + 0x08) & (1 << 13), 0, "IDR PC13 after BRR");
        // ODR write drives too.
        wr(&sys, c + 0x0C, 1 << 13);
        assert_ne!(rd(&sys, c + 0x08) & (1 << 13), 0, "IDR PC13 after ODR set");
        // Pull input on CRL pin0: CNF=10 nibble 0x8; ODR bit0 selects
        // pull-down (0) then pull-up (1) in canonical PUPDR.
        wr(&sys, c + 0x00, 0x4444_4448);
        wr(&sys, c + 0x0C, (1 << 13)); // bit0=0 -> pull-down
        {
            let mut checked = false;
            for s in sys.p.peripherals.iter() {
                if s.start == c {
                    if let Some(g) = s.peripheral.borrow_mut().as_any_mut().downcast_ref::<Gpio>() {
                        checked = true;
                        assert_eq!(g.pupd & 0x3, 0b10, "PUPDR pin0 pull-down");
                        assert_eq!((g.mode) & 0x3, 0, "pin0 stays input");
                    }
                }
            }
            assert!(checked);
        }
        wr(&sys, c + 0x0C, (1 << 13) | 1); // bit0=1 -> pull-up
        for s in sys.p.peripherals.iter() {
            if s.start == c {
                if let Some(g) = s.peripheral.borrow_mut().as_any_mut().downcast_ref::<Gpio>() {
                    assert_eq!(g.pupd & 0x3, 0b01, "PUPDR pin0 pull-up after ODR bit0=1");
                }
            }
        }
        // Flip back: F4 seats restored (offset 0x00 reads canonical MODER).
        flip_f1(&sys, c, false);
        assert_eq!((rd(&sys, c + 0x00) >> 26) & 0x3, 0b01, "F4 MODER PC13 after flip back");
    }

    #[test]
    fn idr_resolves_internal_pulls() {
        // Undriven input pins resolve through PUPDR on IDR reads
        // (pull-up → 1, pull-down → 0); a harness-driven pin reads
        // the driven level regardless of pull. This is the PX4
        // board-ID strap read (PB4: pull-down read, then pull-up
        // read — floating strap decodes only if the pull-up reads 1).
        let sys = setup();
        let b = 0x4002_0400u32; // GPIOB
        let idr4 = |sys: &crate::system::System| (rd(sys, b + 0x10) >> 4) & 1;
        // PB4 input (MODER reset 0), pull-down: reads 0.
        wr(sys, b + 0x0C, 0b10 << 8);
        assert_eq!(idr4(sys), 0, "undriven pull-down reads 0");
        // Pull-up: reads 1 (pre-fix model read 0 here).
        wr(sys, b + 0x0C, 0b01 << 8);
        assert_eq!(idr4(sys), 1, "undriven pull-up reads 1");
        // Harness-driven low wins over the pull-up.
        sys.p.gpio.borrow_mut().set_input_pin(1, 4, false);
        assert_eq!(idr4(sys), 0, "driven low beats pull-up");
        // Harness-driven high wins over a pull-down.
        wr(sys, b + 0x0C, 0b10 << 8);
        sys.p.gpio.borrow_mut().set_input_pin(1, 4, true);
        assert_eq!(idr4(sys), 1, "driven high beats pull-down");
        // Output mode: pull config is inert, IDR reads the driven ODR.
        sys.p.gpio.borrow_mut().set_input_pin(1, 4, false);
        wr(sys, b + 0x0C, 0b01 << 8);
        wr(sys, b + 0x00, 0b01 << 8); // PB4 output
        assert_eq!(idr4(sys), 0, "output mode ignores pull-up (ODR=0)");
        wr(sys, b + 0x14, 1 << 4);
        assert_eq!(idr4(sys), 1, "output mode reads ODR back");
    }

    #[test]
    fn idr_pull_resolves_in_af_mode() {
        // RM0433 §11.3.12: in alternate-function mode "the weak
        // pull-up and pull-down resistors are activated or not
        // depending on PUPDR" — pulls resolve in AF mode too, not
        // only input mode (§11.3.13: analog disables them). PX4
        // FMUv6C shape: SDMMC2 DAT0 = PB14, guest configures AF +
        // pull-up (idle-high DAT0), then mmcsd_waitstatus reads the
        // pin via IDR (stm32_gpioread) — pre-fix it read 0 forever
        // and mkfatfs parked in eventwait after the first sector.
        let sys = setup();
        let b = 0x4002_0400u32; // GPIOB (F4 seats in this test rig)
        let idr14 = |sys: &crate::system::System| (rd(sys, b + 0x10) >> 14) & 1;
        // PB14 = AF (MODER 10), pull-up (PUPDR 01): undriven reads 1.
        wr(sys, b + 0x0C, 0b01 << 28);
        wr(sys, b + 0x00, 0b10 << 28);
        assert_eq!(idr14(sys), 1, "AF pull-up reads 1 (RM0433 §11.3.12)");
        // AF pull-down: reads 0.
        wr(sys, b + 0x0C, 0b10 << 28);
        assert_eq!(idr14(sys), 0, "AF pull-down reads 0");
        // Harness drive still wins in AF mode.
        wr(sys, b + 0x0C, 0b10 << 28);
        sys.p.gpio.borrow_mut().set_input_pin(1, 14, true);
        assert_eq!(idr14(sys), 1, "driven high beats AF pull-down");
        sys.p.gpio.borrow_mut().set_input_pin(1, 14, false);
        wr(sys, b + 0x0C, 0b01 << 28);
        assert_eq!(idr14(sys), 0, "driven low beats AF pull-up");
    }

    #[test]
    fn sdmmc2_d0_pb14_mirror_ready_high_busy_low() {
        // H7 SDMMC2 DAT0 = PB14 (RM0433 pinout; PX4 FMUv6C board).
        // The DAT0 line idles HIGH via the board pull-up while the
        // slot is powered and no write is programming, and reads LOW
        // during the write window + settle — same contract as the
        // F4 SDIO DAT0 (PC8) mirror. PX4/NuttX mmcsd_waitstatus
        // polls this pin (stm32_gpioread) before every write CMD;
        // without the mirror it reads 0 forever and mkfatfs parks
        // in eventwait after the first sector (FMUv6C census).
        use crate::system::{set_sdio_d0_busy_until, set_sdio_d0_powered, INSTRUCTION_COUNT};
        use std::sync::atomic::Ordering;
        let sys = setup();
        let idr14 = |sys: &crate::system::System| {
            (sys.p.gpio.borrow_mut().read_port(sys, 1) >> 14) & 1
        };
        set_sdio_d0_powered(false);
        set_sdio_d0_busy_until(0);
        assert_eq!(idr14(sys), 0, "unpowered: PB14 mirror inert");
        set_sdio_d0_powered(true);
        set_sdio_d0_busy_until(0);
        assert_eq!(idr14(sys), 1, "powered+ready: PB14 DAT0 idle high");
        INSTRUCTION_COUNT.fetch_add(16, Ordering::Relaxed);
        set_sdio_d0_busy_until(INSTRUCTION_COUNT.load(Ordering::Relaxed) + 1_000_000);
        assert_eq!(idr14(sys), 0, "write window: PB14 DAT0 low (busy)");
        set_sdio_d0_busy_until(0);
        set_sdio_d0_powered(false);
    }

    // F1 AFIO remap pin: TIM2_CH1's OC pad follows TIM2_REMAP between
    // PA0 (field 00) and PA15 (field 10) in the GPIO IDR read path.
    // PA15 needs SWJ_CFG=010 first (default 000 locks the JTDI pin).
    #[test]
    fn f1_tim_remap_moves_oc_pad() {
        let sys = setup();
        flip_f1(&sys, 0x4002_0000, true); // GPIOA
        sys.p.syscfg.borrow_mut().set_f1_layout(true);
        // TIM2 CH1 drives HIGH (level bit0 + driven bit8 of the pin word).
        crate::system::tim_pin_publish(2, 0x101);
        // SWJ_CFG=010 (SW-DP only, PA15 released) + TIM2_REMAP=2.
        sys.p.syscfg.borrow_mut().write(&sys, 0x04, (0b010 << 24) | (2 << 8));
        // PA15 = AF push-pull 50 MHz (nibble CNF=10,MODE=11 = 0xB);
        // PA0 likewise in CRL.
        wr(&sys, 0x4002_0000 + 0x04, (0x4444_4444 & !(0xFu32 << 28)) | (0xB << 28));
        wr(&sys, 0x4002_0000 + 0x00, (0x4444_4444 & !0xFu32) | 0xB);
        assert_eq!((rd(&sys, 0x4002_0000 + 0x08) >> 15) & 1, 1, "TIM2_CH1 remapped onto PA15");
        assert_eq!(rd(&sys, 0x4002_0000 + 0x08) & 1, 0, "PA0 unrouted at TIM2_REMAP=2");
        // TIM2_REMAP=0: CH1 returns to PA0, PA15 goes quiet.
        sys.p.syscfg.borrow_mut().write(&sys, 0x04, 0b010 << 24);
        assert_eq!(rd(&sys, 0x4002_0000 + 0x08) & 1, 1, "TIM2_CH1 back on PA0");
        assert_eq!((rd(&sys, 0x4002_0000 + 0x08) >> 15) & 1, 0, "PA15 quiet at TIM2_REMAP=0");
    }

    // MMIO-fuzz regression pins (AGENTS §280): register-derived
    // port/pin values must never panic the GPIO model — ODR bit16
    // used to reach set_output_pin(pin=16) (shift overflow), and
    // v8m EXTI EXTICR full-byte port codes (e.g. 128) indexed the
    // port arrays out of bounds.
    #[test]
    fn odr_bit16_and_oob_port_pin_never_panic() {
        let sys = setup();
        let a = 0x4002_0000u32; // GPIOA on the default map
        wr(&sys, a + 0x14, 1 << 16); // ODR: change bit16 only
        wr(&sys, a + 0x14, 0);
        let mut g = sys.p.gpio.borrow_mut();
        assert_eq!(g.read_port(&sys, 128), 0, "nonexistent port reads 0");
        assert!(!g.pin_level_raw(200, 3));
        assert!(!g.read_input_pin(19, 0));
        assert!(!g.read_output_pin(0, 16));
        g.set_input_pin(128, 0, true);
        g.set_output_pin(0, 16, true);
        g.write_port(&sys, 255, 0, true);
    }

    #[test]
    fn f1_layout_defaults_off() {
        let g = Gpio::default();
        assert!(!g.f1_layout(), "flag defaults off (F4 byte-identical)");
    }

    // WB55-map GPIOC PC4 pull-up must resolve IDR bit4=1 undriven
    // (MicroPython NUCLEO_WB55 boot polls the USRSW pin PC4 with a
    // PUPDR pull-up; the from-SVD route is silicon-true — the live
    // failure was the JS watchdog-restore snapshot, pinned below).
    #[test]
    fn wb55_gpioc_pullup_idr_discrimination() {
        let sys = crate::system::test_dummy_system();
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32wb55xx.svd"),
            crate::peripherals::gpio::GpioPorts::default(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let c = 0x4800_0800u32; // GPIOC on WB55
        let mut found = false;
        for s in &p.peripherals {
            if s.start == c {
                let mut b = s.peripheral.borrow_mut();
                if let Some(g) = b.as_any_mut().downcast_ref::<Gpio>() {
                    found = true;
                    eprintln!("WB55 GPIOC slot: port={} f1_layout={}", g.port, g.f1_layout());
                }
            }
        }
        assert!(found, "GPIOC slot at 0x48000800 on WB55 map");
        // PC4 input + pull-up (board USRSW config).
        p.write(&sys, c + 0x00, 4, 0); // MODER all input
        p.write(&sys, c + 0x0C, 4, 0b01 << 8); // PUPDR pin4 pull-up
        assert_eq!(p.read(&sys, c + 0x0C, 4) & 0x300, 0x100, "PUPDR readback");
        let idr = p.read(&sys, c + 0x10, 4);
        eprintln!("WB55 GPIOC IDR=0x{idr:x}");
        assert_ne!(idr & (1 << 4), 0, "undriven pull-up PC4 must read 1 on IDR");
        // Control: GPIOA PA0 pull-up on the same map.
        let a = 0x4800_0000u32;
        p.write(&sys, a + 0x0C, 4, 0b01);
        assert_ne!(p.read(&sys, a + 0x10, 4) & 1, 0, "undriven pull-up PA0 must read 1");
    }

    #[test]
    fn input_snapshot_roundtrip_restores_only_driven_pins() {
        // Reset carve-out contract (JS watchdogReboot): the packed
        // snapshot carries levels + driven mask; restoring only the
        // driven bits reproduces the word exactly and leaves
        // undriven pins undriven so PUPDR pulls keep resolving
        // (pre-fix restore drove EVERY pin, poisoning undriven
        // pull-ups low — MicroPython WB55 USRSW census).
        let mut b = GpioPorts::default();
        b.set_input_pin(2, 4, false); // driven low (would block a pull-up)
        b.set_input_pin(0, 0, true); // driven high
        let snap_c = b.input_snapshot(2);
        assert_eq!(snap_c & 0xFFFF, 0, "PC4 driven-low level bits");
        assert_ne!(snap_c & (0x10 << 16), 0, "PC4 driven-mask bit");
        assert_eq!(b.input_snapshot(0), 0x0001_0001, "PA0 driven-high word");
        assert_eq!(b.input_snapshot(1), 0, "undriven port reads 0");
        assert_eq!(b.input_snapshot(99), 0, "out-of-range port reads 0");
        // Restore into a fresh bank, replaying driven bits only.
        let mut b2 = GpioPorts::default();
        for port in [0u8, 2] {
            let w = [b.input_snapshot(0), 0, b.input_snapshot(2)][port as usize];
            for pin in 0..16u8 {
                if (w >> (16 + pin)) & 1 != 0 {
                    b2.set_input_pin(port, pin, (w >> pin) & 1 != 0);
                }
            }
        }
        assert_eq!(b2.input_snapshot(2), snap_c, "restore reproduces PC snapshot");
        assert_eq!(b2.input_snapshot(0), 0x0001_0001, "restore reproduces PA snapshot");
        assert_eq!(b2.input_snapshot(1), 0, "undriven port stays undriven");
    }
}
