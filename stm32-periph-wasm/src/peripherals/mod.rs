pub mod rcc;
pub mod spi;
pub mod usart;
pub mod systick;
pub mod gpio;
pub mod dma;
pub mod i2c;
pub mod nvic;
pub mod scb;
pub mod tim;
pub mod adc;
pub mod flash;
pub mod pwr;
pub mod wwdg;
pub mod iwdg;
pub mod rtc;
pub mod rtc_f1;
pub mod bkp;
pub mod crc;
pub mod rng;
pub mod dac;
pub mod can;
pub mod sdio;
pub mod dcmi;
pub mod fsmc;
pub mod i2s;
pub mod sai;
pub mod sw_spi;
pub mod ltdc;
pub mod exti;
pub mod syscfg;
pub mod dbgmcu;
pub mod cryp;
pub mod hash;
pub mod eth;
pub mod qspi;
pub mod fpu;
pub mod mpu;
pub mod dwt;
pub mod itm;
pub mod stir;
pub mod usb;
pub mod usb_wb;
pub mod dma2d;
pub mod ipcc;
pub mod cec;
pub mod spdifrx;
pub mod hsem;
pub mod octospi;
pub mod hrtim;
pub mod fdcan;
pub mod comp;
pub mod comp_h7;
pub mod lptim;
pub mod pka;
pub mod lcd;
pub mod tsc;
pub mod crs;
pub mod jpeg;
pub mod mdma;
pub mod bdma;
pub mod dmamux;
pub mod opamp;
pub mod vrefbuf;
pub mod cordic;
pub mod fmac;
pub mod ucpd;
pub mod tamp;
pub mod swpmi;
pub mod dfsdm;
pub mod firewall;
pub mod gtzc;
pub mod mhu;
pub mod utimer;
pub mod system_ctrl;
pub mod flash_ctrl;

use std::cell::RefCell;
use std::collections::HashMap;
use crate::system::System;
use crate::ext_devices::ExtDevices;
use fsmc::Fsmc;
use i2s::I2s;
use sai::Sai;
use sw_spi::{SoftwareSpi, SoftwareSpiConfig};
use ltdc::Ltdc;
use exti::Exti;
use syscfg::Syscfg;
use dbgmcu::Dbgmcu;
use cryp::Cryp;
use hash::Hash;
use eth::EthernetMac;
use qspi::Qspi;
use octospi::Octospi;
use fpu::Fpu;
use mpu::Mpu;
use dwt::{Dwt, Demcr};
use itm::Itm;
use stir::Stir;
use usb::{UsbFs, UsbFsFrag};
use usb_wb::UsbWb;
use dma2d::Dma2d;
use ipcc::Ipcc;
use mhu::Mhu;
use utimer::Utimer;
use cec::Cec;
use spdifrx::SpdifRx;
use hsem::Hsem;
use hrtim::Hrtim;
use fdcan::{Fdcan, FdcanRam};
use comp::Comp;
use comp_h7::CompH7;
use lptim::Lptim;
use pka::Pka;
use lcd::Lcd;
use tsc::Tsc;
use crs::Crs;
use jpeg::Jpeg;
use mdma::Mdma;
use bdma::Bdma;
use dmamux::Dmamux;
use opamp::Opamp;
use vrefbuf::Vrefbuf;
use cordic::Cordic;
use fmac::Fmac;
use ucpd::Ucpd;
use tamp::Tamp;
use swpmi::Swpmi;
use dfsdm::Dfsdm;
use firewall::Firewall;
use bkp::Bkp;
use rtc_f1::RtcF1;
use gpio::GpioPorts;
use svd_parser::svd::{MaybeArray, PeripheralInfo};

pub trait Peripheral: std::any::Any {
    fn read(&mut self, sys: &System, offset: u32) -> u32;
    fn write(&mut self, sys: &System, offset: u32, value: u32);
    fn tick(&mut self, _sys: &System) {}
    fn rx_byte(&mut self, _sys: &System, _byte: u8) {}
    /// JS driver called this after applying the queued FLASH erase to guest
    /// memory; default no-op, overridden by FLASH.
    fn flash_erase_applied(&mut self) {}
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
}

pub struct PeripheralSlot<T> {
    pub start: u32,
    pub end: u32,
    pub peripheral: T,
}

pub struct Peripherals {
pub(crate) peripherals: Vec<PeripheralSlot<RefCell<Box<dyn Peripheral>>>>,
    pub nvic: RefCell<nvic::Nvic>,
    /// CPU2 (CM0+) NVIC view for dual-core phase 1 (WB55): only the
    /// E000E100-window MMIO dispatch selects it (by `current_core()`).
    /// Everything else — peripheral IRQ pends, CPU1 exception delivery,
    /// SysTick state (which lives in `nvic`) — serves CPU1 only; CPU2
    /// delivery is phase 2. See lib.rs `cpu2_step`.
    pub nvic2: RefCell<nvic::Nvic>,
    /// Per-core SCB instances (dual-core phase 2, WB55): the
    /// E000ED00..E000ED90 window dispatch (below, before slot lookup)
    /// selects by `current_core()` — CPU1 gets `scb`, CPU2 `scb2`, so
    /// VTOR/CCR/SHPR/CPACR(+0x88) are independent per core. The SVD /
    /// ensure_core SCB slot objects still register (the window shadows
    /// them; nothing downcasts a slot Scb). MPU stays single-instance
    /// (see the dispatch note); FPU is M4F-only silicon.
    pub scb: RefCell<scb::Scb>,
    pub scb2: RefCell<scb::Scb>,
    /// Per-core SysTick register files (phase 2): the
    /// E000E010..E000E020 window selects by `current_core()`. Fire
    /// state (period/last/COUNTFLAG) lives in each core's `Nvic`, and
    /// `System::tick` ticks both (see system.rs).
    pub systick: RefCell<SysTick>,
    pub systick2: RefCell<SysTick>,
    pub gpio: RefCell<GpioPorts>,
    pub syscfg: RefCell<syscfg::Syscfg>,
    /// Base of the named-field SYSCFG dispatch window. Follows the map's
    /// SVD SYSCFG base (F4/F7 0x40013800; WB55 SYSCFG_VREFBUF 0x40010000);
    /// defaults to the F4 base on the no-SVD map.
    pub syscfg_base: u32,
    /// F1-family map (SVD-content detected in from_svd: a GPIO block
    /// defining CRL+CRH and no MODER). Gates the superset-SVD
    /// suppressions (CAN2 slot, MPU slot) whose silicon is absent on
    /// F1 parts. False on the no-SVD (new_wasm) F4 map.
    pub(crate) f1_family: bool,
    /// Peripheral bitband alias (0x42000000..0x44000000) live. True on
    /// F1/F4-family maps; from_svd clears it when any SVD peripheral
    /// base sits inside the alias window (M33 U5/H5/L5 APB region:
    /// GPIOA @0x42020000 is a real register block there, and ARMv8-M
    /// has no bitbanding — the alias would hijack every such access).
    /// SVD-content based, never chip name (S5a census defect).
    pub(crate) bitband: bool,
    /// Secure-window mirror live (STM32U5/H5/L5 TrustZone maps): the
    /// SVD's SEC_* blocks (same registers at base+0x10000000, e.g.
    /// SEC_RCC 0x56020C00 vs RCC 0x46020C00) are not separate slots —
    /// dispatch retries a slot-miss in [0x50000000,0x60000000) at
    /// addr-0x10000000 so secure firmware (TF-M SystemInit polls
    /// SEC_RCC CR ready bits) sees the one shared instance. Set in
    /// from_svd iff the SVD carries any SEC_ peripheral; false on
    /// every other map (F4-class 0x50000000 holes stay benign-0).
    pub(crate) sec_window: bool,
}

pub const SYSCFG_BASE: u32 = 0x4001_3800;
pub const SYSCFG_END: u32 = 0x4001_3900;
pub const FLASH_REGS_BASE: u32 = 0x4002_3C00;

impl Peripherals {
    /// The JS driver applied the queued FLASH erase to guest memory; tell the
    /// FLASH model so it can clear BSY and let the firmware's busy-wait exit.
    pub fn flash_erase_applied(&self) {
        // Downcast scan, not the F4 base: FLASH_REGS_BASE is the F407
        // seat (0x40023C00); F3/F1 maps seat the controller at
        // 0x40022000, where the old base-equality lookup never found it
        // and erase_busy never cleared. Only one Flash slot exists.
        for slot in &self.peripherals {
            if slot.peripheral.borrow_mut().as_any_mut()
                .downcast_mut::<crate::peripherals::flash::Flash>().is_some()
            {
                slot.peripheral.borrow_mut().flash_erase_applied();
                break;
            }
        }
    }

    /// Mark the PWR peripheral as having woken from low-power (sets CSR WUF).
    /// Called by the emulator when the core resumes after a WFI/WFE halt.
    /// Whether the last CDR read returned a latched simultaneous pair
    /// (dual-mode simultaneity scope probe).
    pub fn adc_dual_latched(&self) -> bool {
        for slot in &self.peripherals {
            if let Some(u) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<crate::peripherals::adc::AdcCommon>() {
                return u.dual_latched();
            }
        }
        false
    }

    /// Harness = the failing oscillator: mark RCC HSE (bit 0) / PLL
    /// (bit 1) dead or alive (SWS falls back to HSI while dead).
    /// A CSS event (HSE died with HSEON+CSSON+CSSIE on) pends RCC IRQ 5.
    pub fn rcc_inject_failure(&self, src_mask: u32, dead: bool) {
        let mut pend = false;
        for slot in &self.peripherals {
            if slot.start == 0x4002_3800 {
                if let Some(u) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<crate::peripherals::rcc::Rcc>() {
                    pend = u.inject_failure(src_mask, dead);
                }
                break;
            }
        }
        if pend {
            self.nvic.borrow_mut().set_intr_pending(crate::peripherals::rcc::RCC_IRQ);
        }
    }
    /// Run a closure on the DAC peripheral (single instance).
    /// Phase 1 of the harness slot scans: index of the first slot
    /// whose peripheral is a `T` passing `pred`, found with
    /// try_borrow_mut so a slot currently borrowed by a caller probe
    /// is SKIPPED instead of panicking the scan (regression:
    /// m0_tests::f0x2_map_claims held a USART4 probe borrow across
    /// usbwb_reset — the old borrow_mut scan hit it before the USB
    /// slot and panicked at with_usb_wb). Phase 2 (in each with_*)
    /// borrow_mut's only the found slot, so a genuinely re-entered
    /// target still fails loudly.
    fn slot_index_where<T: 'static>(&self, pred: impl Fn(&T) -> bool) -> Option<usize> {
        self.peripherals.iter().position(|slot| {
            slot.peripheral.try_borrow_mut().map(|mut b| {
                b.as_any_mut().downcast_ref::<T>().map(|t| pred(t)).unwrap_or(false)
            }).unwrap_or(false)
        })
    }

    fn with_dac<R>(&self, f: impl FnOnce(&mut crate::peripherals::dac::Dac) -> R) -> Option<R> {
        let idx = self.slot_index_where::<crate::peripherals::dac::Dac>(|_| true)?;
        let mut binding = self.peripherals[idx].peripheral.borrow_mut();
        let u = binding.as_any_mut()
            .downcast_mut::<crate::peripherals::dac::Dac>()?;
        Some(f(u))
    }

    /// Harness = a DMA-fed trigger arrival on DAC channel `ch` from
    /// source `src` (0..7, see TSEL): with DMAEN set and no fresh sample
    /// staged (`dma_staged` false) latches DMAUDR; otherwise loads DOR.
    pub fn dac_hw_trigger(&self, ch: u8, src: u8, dma_staged: bool) {
        // NOTE: no &System needed (no IRQ on this path) — pass the only
        // system handle available via with_dac's caller. DAC takes none,
        // so call the inherent method directly (no sys borrow games).
        self.with_dac(|u| u.hw_trigger(ch, src, dma_staged));
    }

    /// DMAUDR underrun latched for DAC channel `ch` (scope probe).
    pub fn dac_underrun(&self, ch: u8) -> bool {
        self.with_dac(|u| u.underrun(ch)).unwrap_or(false)
    }

    /// Run a closure on the LTDC peripheral (single instance).
    fn with_ltdc<R>(&self, f: impl FnOnce(&mut crate::peripherals::ltdc::Ltdc) -> R) -> Option<R> {
        let idx = self.slot_index_where::<crate::peripherals::ltdc::Ltdc>(|_| true)?;
        let mut binding = self.peripherals[idx].peripheral.borrow_mut();
        let u = binding.as_any_mut()
            .downcast_mut::<crate::peripherals::ltdc::Ltdc>()?;
        Some(f(u))
    }

    /// CLUT entry (scope probe for the LUT-indexed render path).
    pub fn ltdc_clut_entry(&self, layer: u32, idx: u8) -> u32 {
        self.with_ltdc(|u| u.clut_entry(layer as usize, idx)).unwrap_or(0)
    }

    /// Indexed framebuffer byte → ARGB8888 through the layer CLUT.
    pub fn ltdc_lut_pixel(&self, layer: u32, pf: u32, byte: u8) -> u32 {
        self.with_ltdc(|u| u.lut_pixel(layer as usize, pf, byte)).unwrap_or(0xFF00_0000)
    }

    /// Run a closure on the QUADSPI peripheral (single instance).
    fn with_qspi<R>(&self, f: impl FnOnce(&mut crate::peripherals::qspi::Qspi) -> R) -> Option<R> {
        let idx = self.slot_index_where::<crate::peripherals::qspi::Qspi>(|_| true)?;
        let mut binding = self.peripherals[idx].peripheral.borrow_mut();
        let u = binding.as_any_mut()
            .downcast_mut::<crate::peripherals::qspi::Qspi>()?;
        Some(f(u))
    }

    /// QSPI memory-mapped window live (scope probe for the mmap path).
    /// Hot-path note: mem.rs calls this on EVERY fetch whose PC lands in
    /// 0x90000000..0xA0000000 (range check first — one integer compare).
    /// The slot scan below runs only for those fetches, i.e. never for
    /// normal firmware (PC lives in flash 0x080xxxxx). Doom/QSPI guests
    /// pay it per fetch while executing from the window — correct, since
    /// the mode bit can flip mid-run via CCR writes.
    pub fn qspi_mmap_live(&self) -> bool {
        self.with_qspi(|u| u.mmap_live()).unwrap_or(false)
    }

    /// Run a closure on the MHU peripheral (single instance, if claimed).
    fn with_mhu<R>(&self, f: impl FnOnce(&mut crate::peripherals::mhu::Mhu) -> R) -> Option<R> {
        let idx = self.slot_index_where::<crate::peripherals::mhu::Mhu>(|_| true)?;
        let mut binding = self.peripherals[idx].peripheral.borrow_mut();
        let u = binding.as_any_mut()
            .downcast_mut::<crate::peripherals::mhu::Mhu>()?;
        Some(f(u))
    }

    /// MHU diagnostic counters ([sent HP->SE, HP->HE, HE->SE, HE->HP,
    /// se_replies HP, se_replies HE]); zeros when unclaimed.
    pub fn mhu_stats(&self) -> [u32; 6] {
        self.with_mhu(|u| u.stats()).unwrap_or([0; 6])
    }

    /// QSPI memory-mapped window word read (AHB offset, byte-addressed).
    pub fn qspi_mmap_read(&self, offset: u32) -> u32 {
        self.with_qspi(|u| u.mmap_read(offset)).unwrap_or(0xFFFF_FFFF)
    }

    /// Run a closure on a named OCTOSPI instance.
    fn with_octospi<R>(&self, name: &str, f: impl FnOnce(&mut crate::peripherals::octospi::Octospi) -> R) -> Option<R> {
        let idx = self.slot_index_where::<crate::peripherals::octospi::Octospi>(|u| u.name() == name)?;
        let mut binding = self.peripherals[idx].peripheral.borrow_mut();
        let u = binding.as_any_mut()
            .downcast_mut::<crate::peripherals::octospi::Octospi>()?;
        Some(f(u))
    }

    /// OCTOSPI memory-mapped window for `addr` (OCTOSPI1 @0x70000000,
    /// OCTOSPI2 @0x90000000): Some(offset) when that instance's window
    /// is live for this address. Range check first (hot path).
    pub fn octospi_mmap_offset(&self, addr: u32) -> Option<u32> {
        if (0x7000_0000..0x8000_0000).contains(&addr) {
            if self.with_octospi("OCTOSPI1", |u| u.mmap_live()).unwrap_or(false) {
                return Some(addr - 0x7000_0000);
            }
        } else if (0x9000_0000..0xA000_0000).contains(&addr) {
            if self.with_octospi("OCTOSPI2", |u| u.mmap_live()).unwrap_or(false) {
                return Some(addr - 0x9000_0000);
            }
        }
        None
    }

    pub fn octospi_mmap_read(&self, addr: u32, offset: u32) -> u32 {
        let name = if addr < 0x8000_0000 { "OCTOSPI1" } else { "OCTOSPI2" };
        self.with_octospi(name, |u| u.mmap_read(offset)).unwrap_or(0xFFFF_FFFF)
    }

    /// Bind an SD-card image for CMD17/18/24 (harness = the flash array)
    /// on EVERY SDIO/SDMMC slot. Boards populate one slot, but which
    /// controller the guest firmware drives is board-specific — PX4
    /// FMUv6x v1.18 uses SDMMC2 (CONFIG_STM32H7_SDMMC2, slot 0) while
    /// SDMMC1 is also claimed on the H743 map; first-slot-only binding
    /// left the actually-used controller slot-empty and PX4 spun in
    /// stm32_waitresponse forever. Each slot gets its own image copy
    /// (single-slot boards unaffected).
    pub fn sdio_bind_card(&self, blocks: u32) {
        for slot in &self.peripherals {
            if let Some(u) = slot.peripheral.borrow_mut().as_any_mut()
                .downcast_mut::<crate::peripherals::sdio::Sdio>() {
                u.bind_card(blocks);
            }
        }
    }

    /// Read one 512-byte card block (scope probe for the round-trip):
    /// first BOUND slot (bind-anywhere probe coherence).
    pub fn sdio_read_block(&self, block: u32) -> Vec<u8> {
        for slot in &self.peripherals {
            if let Some(u) = slot.peripheral.borrow_mut().as_any_mut()
                .downcast_mut::<crate::peripherals::sdio::Sdio>() {
                if u.card_blocks() > 0 {
                    return u.read_block(block);
                }
            }
        }
        vec![0xFF; 512]
    }

    /// Bound card block count, 0 = unbound (scope probe): first bound
    /// slot, else 0.
    pub fn sdio_card_blocks(&self) -> u32 {
        for slot in &self.peripherals {
            if let Some(u) = slot.peripheral.borrow_mut().as_any_mut()
                .downcast_mut::<crate::peripherals::sdio::Sdio>() {
                let n = u.card_blocks();
                if n > 0 {
                    return n;
                }
            }
        }
        0
    }

    /// Run a closure on the I2C peripheral with the given base address.
    fn with_i2c<R>(&self, base: u32, f: impl FnOnce(&mut crate::peripherals::i2c::I2c) -> R) -> Option<R> {
        for slot in &self.peripherals {
            if slot.start == base {
                if let Some(u) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<crate::peripherals::i2c::I2c>() {
                    return Some(f(u));
                }
                break;
            }
        }
        None
    }

    /// Harness = the other master: arm arbitration loss on the next address
    /// phase of the I2C block at `base` (one-shot; ARLO latches, bus lost).
    pub fn i2c_arm_arb_loss(&self, base: u32) {
        self.with_i2c(base, |u| u.arm_arb_loss());
    }

    /// Run a closure on the SPI peripheral with the given base address.
    fn with_spi<R>(&self, base: u32, f: impl FnOnce(&mut crate::peripherals::spi::Spi) -> R) -> Option<R> {
        for slot in &self.peripherals {
            if slot.start == base {
                if let Some(u) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<crate::peripherals::spi::Spi>() {
                    return Some(f(u));
                }
                break;
            }
        }
        None
    }

    /// Harness = the NSS pin fault: latch MODF on the SPI block at `base`.
    pub fn spi_fault_modf(&self, base: u32) {
        self.with_spi(base, |u| u.fault_modf());
    }

    /// Harness = the faulty peer: corrupt the RX CRC so the next CRCNEXT
    /// compare on the SPI block at `base` mismatches (latches CRCERR).
    pub fn spi_fault_crc(&self, base: u32) {
        self.with_spi(base, |u| u.fault_crc());
    }

    /// Run a closure on the USART peripheral with the given base address.
    fn with_usart<R>(&self, base: u32, f: impl FnOnce(&mut crate::peripherals::usart::Usart) -> R) -> Option<R> {
        for slot in &self.peripherals {
            if slot.start == base {
                if let Some(u) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<crate::peripherals::usart::Usart>() {
                    return Some(f(u));
                }
                break;
            }
        }
        None
    }

    /// Harness = the CTS peer: drive the CTS input of the USART at `base`.
    pub fn uart_set_cts(&self, base: u32, asserted: bool) {
        self.with_usart(base, |u| u.set_cts(asserted));
    }

    /// Harness = the noisy wire: arm FE/PE on the next received byte of
    /// the USART at `base`.
    pub fn uart_fault_rx(&self, base: u32, fe: bool, pe: bool) {
        self.with_usart(base, |u| u.fault_rx(fe, pe));
    }

    /// Queued TX length of the USART at `base` (scope probe for CTSE-hold).
    pub fn uart_tx_len(&self, base: u32) -> usize {
        self.with_usart(base, |u| u.tx_len()).unwrap_or(0)
    }

    /// Queued RX byte count of the USART at `base` (driver DMA gate).
    pub fn uart_rx_available(&self, base: u32) -> u32 {
        self.with_usart(base, |u| u.rx_available()).unwrap_or(0)
    }

    /// Harness = the idle line: latch IDLE on the USART at `base`.
    pub fn uart_idle(&self, sys: &System, base: u32) {
        self.with_usart(base, |u| u.idle_event(sys));
    }

    /// Harness = queue a TX break on the USART at `base` (SBK semantics).
    pub fn uart_break_tx(&self, base: u32) {
        self.with_usart(base, |u| u.sbk_request());
    }

    /// Whether a TX break is queued on the USART at `base` (scope probe).
    pub fn uart_break_pending(&self, base: u32) -> bool {
        self.with_usart(base, |u| u.break_pending()).unwrap_or(false)
    }

    /// Run a closure on a named timer (TIM1..TIM14).
    fn with_tim<R>(&self, name: &str, f: impl FnOnce(&mut crate::peripherals::tim::Timer) -> R) -> Option<R> {
        let idx = self.slot_index_where::<crate::peripherals::tim::Timer>(|t| t.timer_name() == name)?;
        let mut binding = self.peripherals[idx].peripheral.borrow_mut();
        let u = binding.as_any_mut()
            .downcast_mut::<crate::peripherals::tim::Timer>()?;
        Some(f(u))
    }

    /// Harness = the break input: drive the break line of timer `name`.
    /// No-op on non-advanced timers and with BKE clear.
    pub fn tim_break_input(&self, sys: &System, name: &str, asserted: bool) {
        self.with_tim(name, |u| u.break_input(sys, asserted));
    }

    /// MOE (BDTR bit 15) of timer `name` (scope probe; false off-map).
    pub fn tim_moe(&self, name: &str) -> bool {
        self.with_tim(name, |u| u.moe()).unwrap_or(false)
    }

    /// Output-compare mode of channel `ch` (0-3) on timer `name`
    /// (scope probe for the PWM-vs-toggle contract).
    pub fn tim_oc_mode(&self, name: &str, ch: u32) -> u32 {
        self.with_tim(name, |u| u.oc_mode(ch as usize)).unwrap_or(0)
    }

    /// Live PWM pulse width in microseconds for channel `ch` on timer
    /// `name` at `clock_hz` (scope probe backing the Servo component).
    pub fn tim_pwm_pulse_us(&self, name: &str, ch: u32, clock_hz: f64) -> f64 {
        self.with_tim(name, |u| u.pwm_pulse_us(ch as usize, clock_hz)).unwrap_or(0.0)
    }

    /// Live complementary (OCxN) PWM pulse width in microseconds —
    /// dead-time-shaped (see Timer::pwm_pulse_us_n). Needed because
    /// the N-channel pulse is otherwise unobservable from JS: the
    /// stub probes compute duty from raw CCR.
    pub fn tim_pwm_pulse_us_n(&self, name: &str, ch: u32, clock_hz: f64) -> f64 {
        self.with_tim(name, |u| u.pwm_pulse_us_n(ch as usize, clock_hz)).unwrap_or(0.0)
    }

    /// Whether the USART receiver at `base` is muted (RWU set).
    pub fn uart_muted(&self, base: u32) -> bool {
        self.with_usart(base, |u| u.muted()).unwrap_or(false)
    }

    /// Harness = the external master putting OUR address on the wire
    /// of the I2C block at `base` (slave-mode entry; guest programmed
    /// OAR1/OAR2 + PE and waits for ADDR). Returns true on a match.
    pub fn i2c_slave_address(&self, sys: &System, base: u32, addr: u8, is_read: bool) -> bool {
        self.with_i2c(base, |u| u.slave_address(sys, addr, is_read)).unwrap_or(false)
    }

    /// Harness = the external master writing a byte TO us (slave-receiver).
    pub fn i2c_slave_write(&self, sys: &System, base: u32, byte: u8) {
        self.with_i2c(base, |u| u.slave_write(sys, byte));
    }

    /// Harness = the external master reading a byte FROM us
    /// (slave-transmitter): pops the guest-staged byte (0xFF when empty).
    pub fn i2c_slave_read(&self, sys: &System, base: u32) -> u8 {
        self.with_i2c(base, |u| u.slave_read(sys)).unwrap_or(0xFF)
    }

    /// Harness = the external master's STOP (releases slave state).
    pub fn i2c_slave_stop(&self, base: u32) {
        self.with_i2c(base, |u| u.slave_stop());
    }

    /// Slave status probe (0 idle / 1 rx-addressed / 2 tx-addressed /
    /// 3 RX pending) for the I2C block at `base`.
    pub fn i2c_slave_status(&self, base: u32) -> u8 {
        self.with_i2c(base, |u| u.slave_status()).unwrap_or(0)
    }

    /// Harness = the SPI master: drive the slave's NSS level.
    pub fn spi_slave_select(&self, base: u32, asserted: bool) {
        self.with_spi(base, |u| u.slave_select(asserted));
    }

    /// Harness = the SPI master clock: shift one frame through the slave
    /// at `base` (`mosi` in, MISO word out).
    pub fn spi_slave_clock(&self, sys: &System, base: u32, mosi: u32) -> u32 {
        self.with_spi(base, |u| u.slave_clock(sys, mosi)).unwrap_or(0xFF)
    }

    /// Slave gate state of the SPI block at `base` (scope probe).
    pub fn spi_slave_gate(&self, base: u32) -> bool {
        self.with_spi(base, |u| u.slave_gate_open()).unwrap_or(false)
    }

    /// Harness = the LIN master: deliver a break frame to the USART.
    pub fn uart_lin_break(&self, sys: &System, base: u32) {
        self.with_usart(base, |u| u.lin_break(sys));
    }

    /// Harness = the smartcard: NACK the next transmitted byte.
    pub fn uart_sc_nack(&self, base: u32) {
        self.with_usart(base, |u| u.sc_nack_next());
    }

    /// Smartcard retry counter of the USART at `base` (scope probe).
    pub fn uart_sc_retries(&self, base: u32) -> u8 {
        self.with_usart(base, |u| u.sc_retries()).unwrap_or(0)
    }

    /// Harness = the IR transmitter: inject a byte with a pulse class.
    pub fn uart_irda_rx(&self, sys: &System, base: u32, byte: u8, low_power: bool) {
        self.with_usart(base, |u| u.irda_rx(sys, byte, low_power));
    }

    /// Pulse class of the last TX byte (scope probe for IrDA mode).
    pub fn uart_irda_tx_class(&self, base: u32) -> u8 {
        self.with_usart(base, |u| u.irda_tx_class()).unwrap_or(0)
    }

    /// Run a closure on the SDIO controller (single instance per map).
    fn with_sdio<R>(&self, f: impl FnOnce(&mut crate::peripherals::sdio::Sdio) -> R) -> Option<R> {
        let idx = self.slot_index_where::<crate::peripherals::sdio::Sdio>(|_| true)?;
        let mut binding = self.peripherals[idx].peripheral.borrow_mut();
        let u = binding.as_any_mut()
            .downcast_mut::<crate::peripherals::sdio::Sdio>()?;
        Some(f(u))
    }

    /// Current bus-width select of the SDIO card (0 = 1-bit, 1 = 4-bit,
    /// 2 = 8-bit; latched from ACMD6). Scope probe for the wide-bus path.
    pub fn sdio_bus_width(&self) -> u8 {
        self.with_sdio(|u| u.bus_width()).unwrap_or(0)
    }

    /// Harness = the card's DAT1 interrupt line: latch/clear SDIOIT.
    pub fn sdio_card_irq(&self, sys: &System, set: bool) {
        self.with_sdio(|u| u.card_irq(sys, set));
    }

    /// Run a closure on the RTC (single instance per map).
    fn with_rtc<R>(&self, f: impl FnOnce(&mut crate::peripherals::rtc::Rtc) -> R) -> Option<R> {
        let idx = self.slot_index_where::<crate::peripherals::rtc::Rtc>(|_| true)?;
        let mut binding = self.peripherals[idx].peripheral.borrow_mut();
        let u = binding.as_any_mut()
            .downcast_mut::<crate::peripherals::rtc::Rtc>()?;
        Some(f(u))
    }

    /// Harness = the tamper pin: latch TAMP1F (fires IRQ 2 when TAMPIE).
    pub fn rtc_tamper(&self, sys: &System) {
        self.with_rtc(|u| u.tamper(sys));
    }

    /// Harness = the tamper pin with physics: level transition filtered
    /// by TAMP1E/TRG/FLT (erases backup registers + optional timestamp).
    pub fn rtc_tamper_pin(&self, sys: &System, level: bool) {
        self.with_rtc(|u| u.tamper_pin(sys, level));
    }

    /// FLASH readout-protection level from OPTCR RDP (0/1/2).
    pub fn flash_rdp_level(&self) -> u8 {
        self.with_flash(|u| u.rdp_level()).unwrap_or(0)
    }

    /// Harness = the option-byte programmer: set the RDP byte (respects
    /// OPTLOCK like the register path).
    pub fn flash_set_rdp(&self, level_byte: u8) {
        self.with_flash(|u| u.set_rdp(level_byte));
    }

    /// Harness = the SD card with a bad block: next CMD17/18 completion
    /// latches DCRCFAIL instead of DATAEND.
    pub fn sdio_fault_data_crc(&self) {
        self.with_sdio(|u| u.fault_data_crc());
    }

    /// Harness = the timestamp pin event: capture TR/DR/SSR, latch TSF
    /// (TSOVF on overrun; IRQ 2 when TSIE).
    pub fn rtc_timestamp(&self, sys: &System) {
        self.with_rtc(|u| u.timestamp(sys));
    }

    /// Harness = the SMBus alerting device: arm the address returned in DR
    /// on the next Alert-Response-Address read of the block at `base`.
    pub fn i2c_arm_smbus_alert(&self, base: u32, addr: u8) {
        self.with_i2c(base, |u| u.arm_smbus_alert(addr));
    }

    /// Current PEC accumulator of the I2C block at `base` (scope probe).
    pub fn i2c_pec(&self, base: u32) -> u8 {
        self.with_i2c(base, |u| u.pec()).unwrap_or(0)
    }

    /// Run a closure on the FSMC controller (single instance per map).
    fn with_fsmc<R>(&self, f: impl FnOnce(&mut crate::peripherals::fsmc::Fsmc) -> R) -> Option<R> {
        let idx = self.slot_index_where::<crate::peripherals::fsmc::Fsmc>(|_| true)?;
        let mut binding = self.peripherals[idx].peripheral.borrow_mut();
        let u = binding.as_any_mut()
            .downcast_mut::<crate::peripherals::fsmc::Fsmc>()?;
        Some(f(u))
    }

    /// Harness = the NAND flash array: bind an erased (0xFF) backing array
    /// of `size` bytes to FSMC bank `bank` (0-3). Data-space accesses
    /// without a tap go to this array (program clears bits, reads return
    /// stored bytes); a tap still wins when present.
    pub fn fsmc_bind_nand(&self, bank: usize, size: usize) {
        self.with_fsmc(|u| u.bind_nand(bank, size));
    }

    /// Erase one NAND page (restore 0xFF) at byte `offset`, `len` bytes.
    /// Models the silicon block-erase (firmware erases before reprogram).
    pub fn fsmc_nand_erase(&self, bank: usize, offset: usize, len: usize) {
        self.with_fsmc(|u| u.nand_erase(bank, offset, len));
    }

    /// Run a closure on the CAN node whose register block starts at `base`
    /// (0x40006400 = CAN1, 0x40006800 = CAN2).
    fn with_can<R>(&self, base: u32, f: impl FnOnce(&mut crate::peripherals::can::Can) -> R) -> Option<R> {
        for slot in &self.peripherals {
            if slot.start == base {
                if let Some(u) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<crate::peripherals::can::Can>() {
                    return Some(f(u));
                }
                break;
            }
        }
        None
    }

    /// CAN FD payload byte for (`base`, `fifo`, `slot`, `idx`) — the FD
    /// window read path for harnesses (firmware uses the MMIO window).
    pub fn can_fd_byte(&self, base: u32, fifo: usize, slot: usize, idx: usize) -> u8 {
        self.with_can(base, |u| u.fd_byte(fifo, slot, idx)).unwrap_or(0)
    }

    /// Valid FD payload length for (`base`, `fifo`, `slot`).
    pub fn can_fd_len(&self, base: u32, fifo: usize, slot: usize) -> u8 {
        self.with_can(base, |u| u.fd_payload_len(fifo, slot)).unwrap_or(0)
    }

    /// FDCAN wire-time cost (virtual instructions) for a frame:
    /// arbitration at nominal, FD payload at data rate iff BRS.
    pub fn can_fd_cost(&self, base: u32, fd: bool, brs: bool, payload_bytes: usize) -> u64 {
        self.with_can(base, |u| u.fd_frame_cost(fd, brs, payload_bytes)).unwrap_or(0)
    }

    /// Harness = the wire fault: one error event on the CAN node at `base`
    /// (TEC +8, LEC latched; BOFF at TEC > 255). `recover=true` models
    /// 128x11 recessive bits (bus recovery, counters + LEC cleared).
    pub fn can_note_error(&self, sys: &System, base: u32, lec: u8, recover: bool) {
        self.with_can(base, |u| u.note_error(sys, lec, recover));
    }

    /// Host injection onto one FDCAN node (`node` 1/2; 0 = all nodes),
    /// through the real filter/FIFO path (can_inject analogue).
    pub fn fdcan_inject(&self, sys: &System, node: u32, id: u32, data: &[u8], ext: bool, rtr: bool, fd: bool, brs: bool) {
        crate::peripherals::fdcan::inject_in(sys, self, node as u8, id, data, ext, rtr, fd, brs);
    }

    /// Harness error event on FDCAN node `node` (1/2): TEC+8, LEC
    /// latched (DLEC when `data_phase`); `recover=true` models the
    /// bus-off recovery restart (counters + flags cleared).
    pub fn fdcan_note_error(&self, sys: &System, node: u32, lec: u8, data_phase: bool, recover: bool) {
        for slot in &self.peripherals {
            let mut b = slot.peripheral.borrow_mut();
            if let Some(f) = b.as_any_mut().downcast_mut::<Fdcan>() {
                if f.node_index() as u32 == node {
                    f.core_rc().borrow_mut().note_error(sys, lec, data_phase, recover);
                    return;
                }
            }
        }
    }

    /// Physical HRTIM output level probe (timer 0=A..5=F, out 0/1)
    /// after enable/deadtime/fault/polarity — the tim_pwm-style scope.
    pub fn hrtim_output(&self, timer: u32, out: u32) -> u32 {
        for slot in &self.peripherals {
            let mut b = slot.peripheral.borrow_mut();
            if let Some(h) = b.as_any_mut().downcast_mut::<Hrtim>() {
                return h.output_level(timer as usize, out as usize);
            }
        }
        0
    }

    /// Harness HRTIM fault input (flt 0..5 = FLT1..6 pin level).
    pub fn hrtim_fault_input(&self, sys: &System, flt: u32, level: bool) {
        for slot in &self.peripherals {
            let mut b = slot.peripheral.borrow_mut();
            if let Some(h) = b.as_any_mut().downcast_mut::<Hrtim>() {
                h.set_fault_input(sys, flt as usize, level);
                return;
            }
        }
    }

    /// Run a closure on the internal FLASH controller (single instance).
    fn with_flash<R>(&self, f: impl FnOnce(&mut crate::peripherals::flash::Flash) -> R) -> Option<R> {
        let idx = self.slot_index_where::<crate::peripherals::flash::Flash>(|_| true)?;
        let mut binding = self.peripherals[idx].peripheral.borrow_mut();
        let u = binding.as_any_mut()
            .downcast_mut::<crate::peripherals::flash::Flash>()?;
        Some(f(u))
    }

    /// Program-sequence error check for a guest flash store: latches
    /// PGSERR and reports true when the store must be dropped (wrong
    /// width for PSIZE, or address outside the flash array). Called from
    /// the core memory path with the access width, so halfword/byte
    /// programs fault exactly like silicon.
    pub fn flash_program_error(&self, addr: u32, width: u8) -> bool {
        self.with_flash(|u| u.program_error(addr, width)).unwrap_or(false)
    }
    /// Run a closure on the ITM stimulus console (multi-port trace drain).
    fn with_itm<R>(&self, f: impl FnOnce(&mut Itm) -> R) -> Option<R> {
        for slot in &self.peripherals {
            if slot.start == 0xE000_0000 {
                if let Some(u) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Itm>() {
                    return Some(f(u));
                }
                break;
            }
        }
        None
    }

    /// Drain one ITM stimulus port's queued bytes (oldest first).
    pub fn itm_take_port(&self, port: u32) -> Vec<u8> {
        self.with_itm(|u| u.take_port(port as usize)).unwrap_or_default()
    }

    /// Queued backlog for one ITM stimulus port.
    pub fn itm_port_pending(&self, port: u32) -> usize {
        self.with_itm(|u| u.port_pending(port as usize)).unwrap_or(0)
    }

    /// Run a closure on the USB OTG model at one exact slot start
    /// (host-side test API). Both seat shapes work: a monolithic UsbFs
    /// slot and a fragmented-seat UsbFsFrag page over a shared core.
    fn with_usb_at<R>(&self, base: u32, f: impl FnOnce(&mut UsbFs) -> R) -> Option<R> {
        use crate::peripherals::usb::{UsbFs, UsbFsFrag};
        let idx = self.peripherals.iter().position(|s| s.start == base)?;
        let slot = &self.peripherals[idx];
        let mut b = slot.peripheral.borrow_mut();
        let any = b.as_any_mut();
        if let Some(u) = any.downcast_mut::<UsbFs>() {
            Some(f(u))
        } else if let Some(fr) = any.downcast_mut::<UsbFsFrag>() {
            let rc = fr.core_rc();
            let mut c = rc.borrow_mut();
            Some(f(&mut c))
        } else {
            None
        }
    }

    /// True when the slot at `base` exists but is a fragmented-seat
    /// UsbFsFrag page (the H743 phantom FS seat around LTDC), i.e. not a
    /// monolithic USB core — used to demote it below the real OTG2 core.
    fn usb_slot_is_fragmented(&self, base: u32) -> bool {
        use crate::peripherals::usb::UsbFsFrag;
        self.peripherals.iter()
            .find(|s| s.start == base)
            .map(|s| s.peripheral.borrow_mut().as_any_mut()
                .downcast_mut::<UsbFsFrag>().is_some())
            .unwrap_or(false)
    }

    /// Run a closure on a USB OTG device model (host-side test API).
    /// `hs=false` selects the FS block (0x50000000), `hs=true` the HS block
    /// (0x40040000, FS-mode personality). Falls back to whichever USB block
    /// exists so single-controller maps keep working.
    ///
    /// H7 demotion: when the FS seat at 0x50000000 is only the fragmented
    /// phantom (UsbFsFrag pages around LTDC silicon) and the OTG2 core
    /// (@0x40080000, the real H7 FS core) is registered, the FS harness
    /// prefers OTG2 — F4-compiled firmware cannot complete EP0 over the
    /// fragmented seat (its DFIFO0 page is LTDC's). Maps without OTG2
    /// (every F4/F7 map, monolithic FS) resolve exactly as before:
    /// exact base first, then the other seat.
    fn with_usb_hs<R>(&self, hs: bool, f: impl FnOnce(&mut UsbFs) -> R) -> Option<R> {
        use crate::peripherals::usb::{USB_HS_BASE, USB_OTG2_BASE};
        const FS_BASE: u32 = 0x5000_0000;
        let otg2_present = self.peripherals.iter().any(|s| s.start == USB_OTG2_BASE);
        let chain: &[u32] = if hs {
            &[USB_HS_BASE, USB_OTG2_BASE, FS_BASE]
        } else if otg2_present && self.usb_slot_is_fragmented(FS_BASE) {
            &[USB_OTG2_BASE, FS_BASE, USB_HS_BASE]
        } else {
            &[FS_BASE, USB_OTG2_BASE, USB_HS_BASE]
        };
        // Pick the first chain base with a slot (type-checked inside
        // with_usb_at, exactly as the old position+downcast did), then
        // apply f once.
        let base = chain.iter().copied()
            .find(|&b| self.peripherals.iter().any(|s| s.start == b))?;
        self.with_usb_at(base, f)
    }

    /// Run a closure on the USB OTG FS device model (host-side test API).
    fn with_usb<R>(&self, f: impl FnOnce(&mut UsbFs) -> R) -> Option<R> {
        self.with_usb_hs(false, f)
    }

    pub fn usb_reset(&self, sys: &System) {
        if self.with_usb(|u| u.host_reset(sys)).is_some() {
            sys.p.nvic.borrow_mut().clear_pending(crate::peripherals::usb::USB_IRQ);
        }
    }

    pub fn usb_enumerated(&self, sys: &System) {
        self.with_usb(|u| u.host_enumerated(sys));
    }

    pub fn usb_inject_setup(&self, sys: &System, data: &[u8]) {
        self.with_usb(|u| u.inject_setup(sys, data));
    }

    pub fn usb_inject_out(&self, sys: &System, ep: u32, data: &[u8]) {
        self.with_usb(|u| u.inject_out(sys, ep as usize, data));
    }

    pub fn usb_take_in(&self, ep: u32) -> Vec<u8> {
        self.with_usb(|u| u.take_in(ep as usize)).unwrap_or_default()
    }

    pub fn usb_in_status(&self, ep: u32) -> u32 {
        self.with_usb(|u| u.in_status(ep as usize)).unwrap_or(0)
    }

    pub fn usb_out_status(&self, ep: u32) -> u32 {
        self.with_usb(|u| u.out_status(ep as usize)).unwrap_or(0)
    }

    /// Harness = the cable: plug/unplug VBUS on the FS block (default
    /// present). Unplug suspends the device, stops SOF, latches SEDET.
    pub fn usb_set_vbus(&self, sys: &System, present: bool) {
        self.with_usb(|u| u.set_vbus(sys, present));
    }

    /// Internal-DMA progress (bytes moved while DMAEN set): (in, out).
    pub fn usb_dma_progress(&self, ep: u32) -> (u64, u64) {
        self.with_usb(|u| u.dma_progress(ep as usize)).unwrap_or((0, 0))
    }

    /// HS microframe index (DSTS FNSOF low 3 bits) for the FS block —
    /// harness scope probe for the microframe schedule (FS stays 0:
    /// 1 ms frames have no microframes; HS counts 0..7).
    pub fn usb_uframe(&self) -> u32 {
        self.with_usb(|u| u.uframe()).unwrap_or(0)
    }

    /// ULPI PHY packet wire rate in Mbit/s (480 HS / 12 FS) for the FS
    /// block — mirrors the GUSBCFG rate report for harness checks.
    pub fn usb_ulpi_rate(&self) -> u32 {
        self.with_usb(|u| u.ulpi_rate_mbps()).unwrap_or(0)
    }

    /// HS variants of the host-side test API (same semantics, HS block).
    /// Each falls back to the FS block when no HS slot exists.
    pub fn usb_hs_reset(&self, sys: &System) {
        use crate::peripherals::usb::USB_HS_IRQ;
        if self.with_usb_hs(true, |u| u.host_reset(sys)).is_some() {
            sys.p.nvic.borrow_mut().clear_pending(USB_HS_IRQ);
        }
    }

    pub fn usb_hs_enumerated(&self, sys: &System) {
        self.with_usb_hs(true, |u| u.host_enumerated(sys));
    }

    pub fn usb_hs_inject_setup(&self, sys: &System, data: &[u8]) {
        self.with_usb_hs(true, |u| u.inject_setup(sys, data));
    }

    pub fn usb_hs_inject_out(&self, sys: &System, ep: u32, data: &[u8]) {
        self.with_usb_hs(true, |u| u.inject_out(sys, ep as usize, data));
    }

    pub fn usb_hs_take_in(&self, ep: u32) -> Vec<u8> {
        self.with_usb_hs(true, |u| u.take_in(ep as usize)).unwrap_or_default()
    }

    pub fn usb_hs_in_status(&self, ep: u32) -> u32 {
        self.with_usb_hs(true, |u| u.in_status(ep as usize)).unwrap_or(0)
    }

    pub fn usb_hs_out_status(&self, ep: u32) -> u32 {
        self.with_usb_hs(true, |u| u.out_status(ep as usize)).unwrap_or(0)
    }

    /// Harness = the cable on the HS block.
    pub fn usb_hs_set_vbus(&self, sys: &System, present: bool) {
        self.with_usb_hs(true, |u| u.set_vbus(sys, present));
    }

    /// HS internal-DMA progress (bytes moved while DMAEN set).
    pub fn usb_hs_dma_progress(&self, ep: u32) -> (u64, u64) {
        self.with_usb_hs(true, |u| u.dma_progress(ep as usize)).unwrap_or((0, 0))
    }

    /// HS microframe index (DSTS FNSOF low 3 bits) for the HS block.
    pub fn usb_hs_uframe(&self) -> u32 {
        self.with_usb_hs(true, |u| u.uframe()).unwrap_or(0)
    }

    /// ULPI rate for the HS block.
    pub fn usb_hs_ulpi_rate(&self) -> u32 {
        self.with_usb_hs(true, |u| u.ulpi_rate_mbps()).unwrap_or(0)
    }

    /// Run a closure on the F1-style USB device model (UsbWb): the
    /// FIRST UsbWb slot on the map, whatever its base — WB55 sits at
    /// 0x40006800 but F0/F1/F3 claim the same model at 0x40005C00, and
    /// a base-keyed lookup silently no-ops every harness export on
    /// those maps (proven: F0 usbwb_* did nothing pre-fix).
    fn with_usb_wb<R>(&self, f: impl FnOnce(&mut UsbWb) -> R) -> Option<R> {
        let idx = self.slot_index_where::<UsbWb>(|_| true)?;
        let mut binding = self.peripherals[idx].peripheral.borrow_mut();
        let u = binding.as_any_mut()
            .downcast_mut::<UsbWb>()?;
        Some(f(u))
    }

    /// Harness bus reset on the WB USB block (ISTR.RESET latched).
    pub fn usbwb_reset(&self, sys: &System) {
        // Clear the INSTANCE irq seats (WB defaults 19/20; F303
        // USB_FS overrides to 74/75 via set_irqs in from_svd).
        if let Some((hp, lp)) = self.with_usb_wb(|u| u.irqs()) {
            self.with_usb_wb(|u| u.host_reset(sys));
            sys.p.nvic.borrow_mut().clear_pending(hp);
            sys.p.nvic.borrow_mut().clear_pending(lp);
        }
    }

    pub fn usbwb_enumerated(&self, sys: &System) {
        self.with_usb_wb(|u| u.host_enumerated(sys));
    }

    pub fn usbwb_inject_setup(&self, sys: &System, data: &[u8]) {
        self.with_usb_wb(|u| u.inject_setup(sys, data));
    }

    pub fn usbwb_inject_out(&self, sys: &System, ep: u32, data: &[u8]) {
        self.with_usb_wb(|u| u.inject_out(sys, ep as usize, data));
    }

    pub fn usbwb_take_in(&self, sys: &System, ep: u32) -> Vec<u8> {
        self.with_usb_wb(|u| u.take_in(sys, ep as usize)).unwrap_or_default()
    }

    pub fn usbwb_in_status(&self, ep: u32) -> u32 {
        self.with_usb_wb(|u| u.in_status(ep as usize)).unwrap_or(0)
    }

    pub fn usbwb_out_status(&self, ep: u32) -> u32 {
        self.with_usb_wb(|u| u.out_status(ep as usize)).unwrap_or(0)
    }

    /// DWT EXCCNT tick: one exception entry (called from every take path
    /// in the CPU). Gated on DEMCR.TRCENA like the rest of the unit.
    pub fn dwt_count_exc(&self, sys: &System) {
        if sys.p.read(sys, 0xE000EDFC, 4) & (1 << 24) == 0 {
            return;
        }
        for slot in &self.peripherals {
            if slot.start == 0xE000_1000 {
                use crate::peripherals::dwt::Dwt;
                if let Some(dwt) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Dwt>() {
                    dwt.count_exc();
                }
                break;
            }
        }
    }

    /// DWT FOLDCNT tick: one predicated-skipped instruction (called from
    /// the decoder's IT machinery). Same TRCENA gate.
    pub fn dwt_count_fold(&self, sys: &System) {
        if sys.p.read(sys, 0xE000EDFC, 4) & (1 << 24) == 0 {
            return;
        }
        for slot in &self.peripherals {
            if slot.start == 0xE000_1000 {
                use crate::peripherals::dwt::Dwt;
                if let Some(dwt) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Dwt>() {
                    dwt.count_fold();
                }
                break;
            }
        }
    }

    pub fn pwr_wakeup(&self) {
        // Downcast scan, not the F4 base: H7 PWR sits at 0x58024800.
        for slot in &self.peripherals {
            use crate::peripherals::pwr::Pwr;
            if let Some(pwr) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Pwr>() {
                pwr.wakeup();
                break;
            }
        }
    }

    /// Record STANDBY entry (PDDS=1 + SLEEPDEEP WFI path): sets SBF
    /// (PWR CSR bit 1) so later wakeup firmware can tell STANDBY from STOP.
    pub fn pwr_enter_standby(&self) {
        for slot in &self.peripherals {
            use crate::peripherals::pwr::Pwr;
            if let Some(pwr) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Pwr>() {
                pwr.enter_standby();
                break;
            }
        }
    }

    /// Wakeup from STANDBY: set WUF (CSR bit 0), keep SBF until the guest
    /// clears it via CR CSBF.
    pub fn pwr_wakeup_standby(&self) {
        for slot in &self.peripherals {
            use crate::peripherals::pwr::Pwr;
            if let Some(pwr) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Pwr>() {
                pwr.wakeup_standby();
                break;
            }
        }
    }

    /// Run a closure on the named DMA controller's Dma block.
    fn with_dma<R>(&self, dma: &str, f: impl FnOnce(&mut crate::peripherals::dma::Dma) -> R) -> Option<R> {
        for slot in &self.peripherals {
            if let Some(u) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<crate::peripherals::dma::Dma>() {
                if u.controller_name() == dma {
                    return Some(f(u));
                }
            }
        }
        None
    }

    /// FEIF (FIFO error) on DMA stream `stream` of controller `dma`
    /// ("DMA1"/"DMA2", scope probe for the FIFO-threshold contract).
    pub fn dma_stream_feif(&self, dma: &str, stream: u32) -> bool {
        self.with_dma(dma, |u| u.stream_feif(stream as usize)).unwrap_or(false)
    }

    /// CT (current double-buffer target) on DMA stream `stream` of
    /// controller `dma` (scope probe for the DBM flip contract).
    pub fn dma_stream_ct(&self, dma: &str, stream: u32) -> bool {
        self.with_dma(dma, |u| u.stream_ct(stream as usize)).unwrap_or(false)
    }

    /// FCR FIFO threshold in words on DMA stream `stream` of controller
    /// `dma` (scope probe for the FTH contract: 1/2/3/4 words).
    pub fn dma_stream_fifo_threshold(&self, dma: &str, stream: u32) -> u32 {
        self.with_dma(dma, |u| u.stream_fifo_threshold(stream as usize)).unwrap_or(0)
    }

    /// Complete the staged DMA2D transfer (called by the JS driver after it
    /// moved the pixels): TCIF + IRQ56 when TCIE is set.
    pub fn dma2d_job_done(&self, sys: &System) {
        for slot in &self.peripherals {
            if slot.start == 0x4002_B000 {
                use crate::peripherals::dma2d::Dma2d;
                if let Some(d) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Dma2d>() {
                    d.job_done(sys);
                }
                break;
            }
        }
    }

    /// FPEXC.EN shadow for the VMRS/VMSR path (see cpu/thumb.rs). Effective
    /// FPU enable is CPACR-full && this bit; reset set (CPACR gates alone
    /// out of reset, matching every M4 startup sequence).
    pub fn fpu_fpexc_en(&self) -> bool {
        for slot in &self.peripherals {
            if slot.start == 0xE000_EF34 {
                if let Some(fpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Fpu>() {
                    return fpu.fpexc_en();
                }
                break;
            }
        }
        true
    }

    pub fn set_fpu_fpexc_en(&self, v: bool) {
        for slot in &self.peripherals {
            if slot.start == 0xE000_EF34 {
                if let Some(fpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Fpu>() {
                    fpu.set_fpexc_en(v);
                }
                break;
            }
        }
    }

    /// MPU access check for a CPU access range. Returns Some(true) on an
    /// execute violation, Some(false) on data, None when allowed (or when
    /// the MPU is disabled / has no slot — fail-open, the pre-MPU path).
    /// Fast gate first: one predictable-false branch when disabled.
    ///
    /// Dual-core phase-2 limit (documented, deliberate): the MPU is
    /// SHARED — one slot instance + the global `MPU_ENABLED` atomic
    /// gate both cores. Splitting it needs per-core enforcement state
    /// (the enable sticky, CURRENT_PRIV/HFNMI context, and this scan
    /// would all key off the running core), which buys nothing while
    /// CPU2 runs M0-strict (faults collapse to HardFault and the
    /// decoder never programs regions the delivery path consults).
    /// CPU1-only MPU enforcement is retained as-is; a CPU2 CTRL write
    /// flips the shared regions/enable exactly like a CPU1 write.
    pub fn mpu_check(&self, addr: u32, size: u32, write: bool, exec: bool) -> Option<bool> {
        if !crate::system::is_mpu_enabled() {
            return None;
        }
        let priv_ = crate::system::current_privileged();
        let hfnmi = crate::system::current_hfnmi();
        // LDRT/STRT probe as-unprivileged even in handler mode (the decoder
        // holds the override for exactly one access).
        let priv_ = priv_ && !crate::system::mpu_force_unpriv();
        // The MPU slot is found by its fixed base, NOT by the access
        // address (which usually lives in RAM/FLASH, not in any slot).
        for slot in &self.peripherals {
            if slot.start == 0xE000_ED90 {
                if let Some(mpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Mpu>() {
                    return mpu.check_range(addr, size, write, exec, priv_, hfnmi);
                }
                break;
            }
        }
        // No MPU slot (minimal map): fail open.
        None
    }

    /// TT-query variant of `mpu_check` with an explicit privilege (the
    /// queried privilege, not the running one — `TTT` asks as
    /// unprivileged). Same slot search; None = allowed (or MPU off /
    /// slotless, fail open like `mpu_check`).
    pub fn mpu_check_priv(&self, addr: u32, size: u32, write: bool, exec: bool, priv_: bool, hfnmi: bool) -> Option<bool> {
        if !crate::system::is_mpu_enabled() {
            return None;
        }
        for slot in &self.peripherals {
            if slot.start == 0xE000_ED90 {
                if let Some(mpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Mpu>() {
                    return mpu.check_range(addr, size, write, exec, priv_, hfnmi);
                }
                break;
            }
        }
        None
    }

    /// Highest matching MPU region number for `addr` (TT's MREGION), or
    /// None when unmatched/off/slotless. PMSAv7 semantics until S2.
    pub fn mpu_tt_region(&self, addr: u32) -> Option<u32> {
        if !crate::system::is_mpu_enabled() {
            return None;
        }
        for slot in &self.peripherals {
            if slot.start == 0xE000_ED90 {
                if let Some(mpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Mpu>() {
                    return mpu.tt_region(addr);
                }
                break;
            }
        }
        None
    }

    /// PMSAv8 permit query for `TT` (S2): explicit privilege and
    /// negative-priority (in-handler) from the caller. Slotless (no
    /// MPU silicon) answers the default map only, like rsemu's
    /// regions==0 arm.
    pub fn mpu_permits_v8(&self, addr: u32, write: bool, exec: bool, priv_: bool, neg_prio: bool) -> bool {
        for slot in &self.peripherals {
            if slot.start == 0xE000_ED90 {
                if let Some(mpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Mpu>() {
                    return mpu.permits_v8(addr, write, exec, priv_, neg_prio);
                }
                break;
            }
        }
        !(exec && crate::peripherals::mpu::default_map_xn(addr))
    }

    /// SAU/IDAU attribution for `TT`'s security half (S3 SecureOnly):
    /// None outside the tier (or slotless) — the caller then zeroes
    /// the security fields, as in the Absent tier.
    pub fn sau_attribution(&self, addr: u32) -> Option<crate::peripherals::mpu::Attribution> {
        if !crate::system::secure_only_active() {
            return None;
        }
        for slot in &self.peripherals {
            if slot.start == 0xE000_ED90 {
                if let Some(mpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Mpu>() {
                    return Some(mpu.security_attribution(addr));
                }
                break;
            }
        }
        None
    }

    /// S4: SAU/IDAU attribution under the TrustZone tier (the enforcement
    /// query — `sau_attribution` above is the SecureOnly/TT reporting
    /// query; same computation, different latch).
    pub fn tz_attribution(&self, addr: u32) -> Option<crate::peripherals::mpu::Attribution> {
        if !crate::system::tz_active() {
            return None;
        }
        for slot in &self.peripherals {
            if slot.start == 0xE000_ED90 {
                if let Some(mpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Mpu>() {
                    return Some(mpu.security_attribution(addr));
                }
                break;
            }
        }
        None
    }

    /// S4: `TTA` permit query against the OTHER state's banked MPU.
    pub fn mpu_permits_v8_banked(&self, addr: u32, write: bool, exec: bool, priv_: bool, neg_prio: bool) -> bool {
        for slot in &self.peripherals {
            if slot.start == 0xE000_ED90 {
                if let Some(mpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Mpu>() {
                    return mpu.permits_v8_banked(addr, write, exec, priv_, neg_prio);
                }
                break;
            }
        }
        !(exec && crate::peripherals::mpu::default_map_xn(addr))
    }

    /// S4: banked-set region number for `TTA`'s MREGION (None unless
    /// exactly one banked region covers the address).
    pub fn mpu_tt_region_banked(&self, addr: u32) -> Option<u32> {
        for slot in &self.peripherals {
            if slot.start == 0xE000_ED90 {
                if let Some(mpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Mpu>() {
                    return match mpu.match_v8_banked(addr) {
                        crate::peripherals::mpu::V8Match::One(n) => Some(n as u32),
                        _ => None,
                    };
                }
                break;
            }
        }
        None
    }

    /// S4: latch SecureFault status into the MPU slot's SFSR/SFAR.
    pub fn latch_secure_status(&self, bits: u32, addr: Option<u32>) {
        for slot in &self.peripherals {
            if slot.start == 0xE000_ED90 {
                if let Some(mpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Mpu>() {
                    mpu.latch_secure(bits, addr);
                }
                break;
            }
        }
    }

    /// S4: exchange every banked register set with the other security
    /// state's copy (rsemu `Sys::swap_bank`): SCB VTOR, the MPU set, the
    /// SysTick register file + fire state. Called by the CPU's
    /// switch_security — the caller has already swapped the core regs.
    /// Slotless pieces are simply absent (minimal maps bank core-only).
    pub fn tz_swap_banks(&self, sys: &System) {
        for slot in &self.peripherals {
            match slot.start {
                0xE000_ED00 => {
                    if let Some(scb) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Scb>() {
                        scb.tz_swap_vtor();
                        scb.tz_swap_cpacr();
                    }
                }
                0xE000_ED90 => {
                    if let Some(mpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Mpu>() {
                        mpu.tz_swap();
                    }
                }
                0xE000_EF34 => {
                    // S5c: FPCCR/FPCAR/FPDSCR + FPEXC.EN shadow bank
                    // (rsemu SysBank fpccr/fpcar/fpdscr rows).
                    if let Some(fpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<crate::peripherals::fpu::Fpu>() {
                        fpu.tz_swap();
                    }
                }
                _ => {}
            }
        }
        // SysTick register files live in dedicated fields (shortcut
        // dispatch at SYSTICK_REGS_BASE), fire state in the NVICs —
        // swap both for the executing core.
        // S5c: the per-core SCB FIELDS are what the ED00-window
        // dispatch actually serves (the slot instance above is shadowed
        // by that intercept) — swap VTOR+CPACR on the executing core's
        // field too, or the S4 VTOR banking never reached guest reads.
        if crate::system::current_core() == 1 {
            self.systick2.borrow_mut().tz_swap_regs();
            self.nvic2.borrow_mut().tz_swap_systick();
            self.scb2.borrow_mut().tz_swap_vtor();
            self.scb2.borrow_mut().tz_swap_cpacr();
        } else {
            self.systick.borrow_mut().tz_swap_regs();
            self.nvic.borrow_mut().tz_swap_systick();
            self.scb.borrow_mut().tz_swap_vtor();
            self.scb.borrow_mut().tz_swap_cpacr();
        }
        let _ = sys;
    }

    /// S5c: system-handler priority byte of exception `exc_num` for one
    /// security instance (the CPU selection's per-instance read;
    /// MMIO SHPR reads only ever show the live view).
    pub fn sys_priority_byte(&self, sys: &System, exc_num: u32, ns_inst: bool) -> u8 {
        if crate::system::current_core() == 1 {
            self.scb2.borrow().shpr_byte_inst(sys, exc_num, ns_inst)
        } else {
            self.scb.borrow().shpr_byte_inst(sys, exc_num, ns_inst)
        }
    }

    /// S5c: SHCSR instance enable bit (MEMFAULTENA=16/USGFAULTENA=18)
    /// for arbitration's per-instance enabled gate.
    pub fn shcsr_enable_inst(&self, bit: u32, ns_inst: bool) -> bool {
        if crate::system::current_core() == 1 {
            self.scb2.borrow().shcsr_enable_inst(bit, ns_inst)
        } else {
            self.scb.borrow().shcsr_enable_inst(bit, ns_inst)
        }
    }

    /// S4: AIRCR.PRIS (bit 14) / BFHFNMINS (bit 13) from the live SCB
    /// register (the Secure bank's bits are stored there; reads from NS
    /// mask PRIS out but the arbitration needs the Secure truth).
    pub fn tz_aircr_bit(&self, sys: &System, bit: u32) -> bool {
        self.read(sys, 0xE000_ED0C, 4) & (1 << bit) != 0
    }

    /// Device-memory query for the unaligned-Device rule (see Mpu): false
    /// with the MPU off, unmatched, or slotless (background Normal for
    /// the memory paths that consult this).
    pub fn mpu_is_device(&self, addr: u32) -> bool {
        if !crate::system::is_mpu_enabled() {
            return false;
        }
        for slot in &self.peripherals {
            if slot.start == 0xE000_ED90 {
                if let Some(mpu) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Mpu>() {
                    return mpu.is_device(addr);
                }
                break;
            }
        }
        false
    }
}

fn extract_svd_max_offset(p: &PeripheralInfo) -> u32 {
    let mut max_off = 0u32;

    use svd_parser::svd::register::{address_offsets as reg_offsets};
    use svd_parser::svd::array::{names as arr_names};
    use svd_parser::svd::cluster::{address_offsets as clus_offsets};

    for reg in p.registers() {
        match reg {
            MaybeArray::Single(r) => max_off = max_off.max(r.address_offset + 4),
            MaybeArray::Array(r, dim) => {
                for (off, _) in reg_offsets(r, dim).zip(arr_names(r, dim)) {
                    max_off = max_off.max(off + 4);
                }
            }
        }
    }

    for cluster in p.clusters() {
        match cluster {
            MaybeArray::Single(c) => {
                let base = c.address_offset;
                for reg in c.registers() {
                    match reg {
                        MaybeArray::Single(r) => max_off = max_off.max(base + r.address_offset + 4),
                        MaybeArray::Array(r, dim) => {
                            for (off, _) in reg_offsets(r, dim).zip(arr_names(r, dim)) {
                                max_off = max_off.max(base + off + 4);
                            }
                        }
                    }
                }
            }
            MaybeArray::Array(c, dim) => {
                for (clus_off, _) in clus_offsets(c, dim).zip(dim.indexes()) {
                    let base = c.address_offset + clus_off as u32;
                    for reg in c.registers() {
                        match reg {
                            MaybeArray::Single(r) => max_off = max_off.max(base + r.address_offset + 4),
                            MaybeArray::Array(r, d) => {
                                for (off, _) in reg_offsets(r, d).zip(arr_names(r, d)) {
                                    max_off = max_off.max(base + off + 4);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    max_off
}

impl Peripherals {
    pub const NVIC_REGS_BASE: u32 = 0xE000_E100;
    pub const NVIC_REGS_END: u32 = 0xE000_E500;
    /// Per-core SCB window (phase 2): [ED00, ED90) — the exact span
    /// `ensure_core_system_slots` claims for the SCB slot and new_wasm
    /// sizes it to (next neighbor MPU at ED90). Includes CPACR at
    /// ED88 (the Scb model's 0x88 arm; on F407 maps this window also
    /// shadows the separate FPU_CPACR slot — one cpacr store per core
    /// field either way, observably identical). Excludes MPU (ED90),
    /// DEMCR (EDFC), FPU (EF34): those stay slot-dispatched/shared.
    pub const SCB_REGS_BASE: u32 = 0xE000_ED00;
    pub const SCB_REGS_END: u32 = 0xE000_ED90;
    /// Per-core SysTick window (phase 2): [E010, E020).
    pub const SYSTICK_REGS_BASE: u32 = 0xE000_E010;
    pub const SYSTICK_REGS_END: u32 = 0xE000_E020;

    pub const MEMORY_MAPS: [(u32, u32); 2] = [
        (0x4000_0000, 0xB000_0000),
        (0xE000_0000, 0xE100_0000),
    ];

    pub fn from_svd(svd_xml: &str, gpio: GpioPorts, ext_devices: &ExtDevices) -> Self {
        let mut device: svd_parser::svd::Device = svd_parser::parse(svd_xml)
            .expect("Failed to parse SVD XML");

        device.peripherals.sort_by_key(|p| p.base_address);

        // MCO pin mirrors (PA8/PC9): atomics-only IDR callbacks (see
        // the MCO mirrors in system.rs); registered here because every
        // production construction funnels through from_svd/new_wasm.
        let mut gpio = gpio;
        gpio.add_read_callback(gpio::Pin::new(0, 8), |_| crate::system::mco1_pin_level());
        gpio.add_read_callback(gpio::Pin::new(2, 9), |_| crate::system::mco2_pin_level());

        let mut peripherals = Peripherals {
            peripherals: Vec::new(),
            nvic: RefCell::new(nvic::Nvic::default()),
            nvic2: RefCell::new(nvic::Nvic::default()),
            scb: RefCell::new(scb::Scb::default()),
            scb2: RefCell::new(scb::Scb::for_core2()),
            systick: RefCell::new(SysTick::default()),
            systick2: RefCell::new(SysTick::for_core2()),
            gpio: RefCell::new(gpio),
            syscfg: RefCell::new(syscfg::Syscfg::default()),
            syscfg_base: SYSCFG_BASE,
            f1_family: false,
            bitband: true,
            sec_window: false,
        };

        let svd_map: HashMap<&str, &PeripheralInfo> = device.peripherals.iter()
            .filter_map(|p| match p {
                MaybeArray::Single(p) => Some((p.name.as_str(), p)),
                MaybeArray::Array(_, _) => None,
            })
            .collect();

        // Secure-window mirror (see the sec_window field doc): any
        // SEC_* block in the SVD marks a TrustZone-window map.
        peripherals.sec_window = device.peripherals.iter().any(|p| match p {
            MaybeArray::Single(p) => p.name.starts_with("SEC_"),
            MaybeArray::Array(_, _) => false,
        });

        // F1-family pre-scan (SVD-content based, same predicate as the
        // GPIO-flip block further down): a GPIO block defining
        // CRL+CRH and no MODER marks an F1 map. Computed BEFORE the
        // registration loop so superset-SVD artifacts absent on F1
        // silicon never claim slots: CAN2 (the family SVD derives it
        // from CAN1 although F103 parts carry a single bxCAN node)
        // and the MPU block (F103's Cortex-M3 has no MPU — an inert
        // slot would let guest CTRL writes enable enforcement that
        // silicon cannot). Suppressed windows read as benign-0 holes.
        let mut seen_syscfg = false;
        let f1_family = {
            fn has_reg(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            device.peripherals.iter().filter_map(|p| match p {
                MaybeArray::Single(p) => Some(p),
                MaybeArray::Array(_, _) => None,
            }).any(|p| {
                if !p.name.starts_with("GPIO") { return false; }
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                has_reg(resolved, "CRL") && has_reg(resolved, "CRH")
                    && !has_reg(resolved, "MODER")
            })
        };
        peripherals.f1_family = f1_family;
        // Bitband-alias suppression (S5a): an SVD peripheral base inside
        // 0x42000000..0x44000000 means that window is a real APB region
        // on this silicon (M33 U5/H5/L5 GPIO @0x42020000), not the F4
        // peripheral bitband alias — ARMv8-M has no bitbanding.
        peripherals.bitband = !device.peripherals.iter().any(|p| match p {
            MaybeArray::Single(p) => {
                let b = p.base_address as u32;
                (0x4200_0000..0x4400_0000).contains(&b)
            }
            MaybeArray::Array(_, _) => false,
        });

        for p in &device.peripherals {
            let p = match p {
                MaybeArray::Single(p) => p,
                MaybeArray::Array(_, _) => continue,
            };

            // F1 superset artifacts: never claim (see the pre-scan).
            if f1_family && (p.name == "CAN2" || p.name == "MPU") {
                continue;
            }

            let resolved = p.derived_from.as_ref()
                .and_then(|d| svd_map.get(d.as_str()).copied())
                .unwrap_or(p);

            let name = &p.name;
            let size = extract_svd_max_offset(resolved).max(0x10).min(0x400);
            // F103 SVD lists registers only on GPIOA — derived blocks
            // (GPIOC..) would claim the 0x10 floor and lose BSRR@+0x10.
            // BKP: the SVD omits the reserved word at +0x00 (DR1 listed
            // at +0x00, silicon +0x04 — see bkp.rs), so its max offset
            // (0xBC) would cut DR42's silicon seat (+0xBC..+0xC0).
            let size = if name.as_str() == "BKP" {
                size.max(0xC0)
            } else if name.as_str().starts_with("GPIO") {
                size.max(0x1C)
            } else { size };
            let (start, end) = if (name.as_str() == "FSMC" || name.as_str() == "FMC")
                && (p.base_address as u32) >= 0x6000_0000 {
                // F4-style seat: one full-span slot (regs at +0x4000_0000).
                // H7 FMC's SVD base is the register window itself
                // (0x52004000 < 0x60000000) — the else arm claims it there
                // and the reg_off flip marks it regs_at_zero.
                (0x6000_0000, 0xA000_1000)
            } else if name.as_str() == "MPU" {
                // PMSAv8/SAU seat (S2/S3): the SVD describes TYPE..RASR
                // (+0x14) but the RBAR/RLAR aliases + MAIR run to +0x38
                // and the SAU to +0x54 — claim through +0x58 (verified:
                // no peripheral base sits inside (ED90,EDE8) on any of
                // the 29 SVDs; finish_registration asserts the rest).
                // The FPU_CPACR precedent below. (new_wasm and
                // ensure_core_system_slots already claim wider.)
                (0xE000_ED90, 0xE000_ED90 + size.max(0x58))
            } else if name.as_str() == "FPU" {
                // The SVD only describes FPCCR/FPCAR/FPDSCR (0x10 bytes) but
                // the MVFR0-2 ID regs follow at +0xC/+0x10/+0x14: claim them.
                (0xE000_EF34, 0xE000_EF34 + 0x18)
            } else if name.as_str() == "USB" || name.as_str() == "USB_FS_device" || name.as_str() == "USB_FS" {
                // WB55 USB (F1-style @0x40006800): the SVD registers end at
                // +0x92 but the packet-RAM window lives at +0x100..+0x300
                // (inside the SVD 0x800 addressBlock) — claim the full
                // register+PMA span or PMA accesses fall outside the slot.
                // Follow the SVD base (WB55 = 0x40006800; F103's USB sits
                // elsewhere on its superset map and must not collide with
                // CAN2's slot on that map).
                // F0/F1/F3 seat (0x40005C00): PMA is the SEPARATE 512 B
                // block at +0x400 (0x40006000..0x40006200) — span it too
                // (CAN sits at +0x800 on F0x2, no overlap).
                let span = if (p.base_address as u32) == 0x4000_5C00 { 0x600 } else { 0x400 };
                (p.base_address as u32, p.base_address as u32 + span)
            } else if name.as_str() == "JPEG" {
                // The SVD describes only CONFR0..DOR (+0x48), but RM0433
                // places QMEM/HUFFMIN/BASE/SYMB/DHTMEM/HUFFENC memories
                // out to +0x800 — claim the full window or every table
                // access falls outside the slot (same class as PKA).
                (p.base_address as u32, p.base_address as u32 + 0x800)
            } else if name.as_str() == "ETH" {
                // H750's merged ETH block (MAC+MTL+DMA, size 0x11F0):
                // claim only the MAC window (0xC00, the H743
                // Ethernet_MAC size class) as the Mac block; the
                // Ethernet_DMA fallback below then claims +0x1000.
                // MTL/MMC/PTP offsets in between stay benign holes,
                // exactly as on H745 today.
                (p.base_address as u32, p.base_address as u32 + 0xC00)
            } else if name.as_str() == "HRTIM_Master" {
                // One combined HRTIM object (Master+Timers+Common)
                // claims the whole window: Common ends at +0x380+0x90
                // on both G474 (0x40016800) and H743 (0x40017400).
                (p.base_address as u32, p.base_address as u32 + 0x410)
            } else if name.as_str() == "MDMA" {
                // 16 channels x 0x40 from +0x40: regs end at +0x438
                // (C15 MDR), past the generic 0x400 cap. Claim through
                // +0x440 (next SVD neighbor DMA2D is at +0x1000).
                (p.base_address as u32, p.base_address as u32 + 0x440)
            } else if name.as_str() == "PKA" {
                // The generic size cap (0x400) would cut the slot at the
                // RAM window (+0x400); the PKA block is 0x2000 deep
                // (RAM 894 words at +0x400, ID regs at +0x1FF4).
                (p.base_address as u32, p.base_address as u32 + 0x2000)
            } else if name.as_str() == "LCD" {
                // The SVD names only the even RAM words (RAM_COM0..7 at
                // stride 8, last at +0x4C -> generic size 0x50), but
                // CMSIS/HAL use 16 consecutive RAM words ending at
                // +0x50: claim through the last word or RAM[15]
                // falls outside the slot.
                (p.base_address as u32, p.base_address as u32 + 0x54)
            } else if name.as_str() == "FPU_CPACR" {
                // Single register (CPACR at +0x0); the SVD-derived 0x10
                // would overlap the MPU slot at 0xE000ED90 (hard fault).
                (0xE000_ED88, 0xE000_ED8C)
            } else {
                (p.base_address as u32, p.base_address as u32 + size)
            };
            // SYSCFG is named-field-only (Syscfg::new = None): point the
            // dispatch window at this map's SYSCFG base when the SVD has one.
            if name.starts_with("SYSCFG") || name.as_str() == "AFIO" {
                peripherals.syscfg_base = start;
                seen_syscfg = true;
                // F1 AFIO block: the named-field Syscfg speaks the
                // EVCR/MAPR/EXTICR/MAPR2 map (see syscfg.rs) and the
                // SWJ_CFG byte gates GPIO config via Gpio::f1_swj_mask.
                if name.as_str() == "AFIO" {
                    peripherals.syscfg.borrow_mut().set_f1_layout(true);
                }
            }
            // F1 RTC counter claim (SVD-content based, sibling of the
            // f1_family pre-scan): an RTC block defining CRL+CNTH and
            // no TR (the F4 BCD calendar's first register) is the F1
            // counter peripheral — claim rtc_f1 instead of rtc.
            let rtc_is_f1 = name.as_str() == "RTC" && {
                let has = |want: &str| resolved.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                });
                has("CRL") && has("CNTH") && !has("TR")
            };
            // H7-family SPI layout (SVD-content based): an SPI block
            // defining CFG1 (with TXDR) uses the CR1/CR2/CFG1/CFG2/SR@0x14
            // register map, not the F4/F7 SR@0x08/DR@0x0C one. Mixing
            // them makes TXE read as RXCRCR storage (0) forever.
            let spi_is_h7 = name.starts_with("SPI") && {
                let has = |want: &str| resolved.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                });
                has("CFG1") && has("TXDR")
            };
            let peri: Option<Box<dyn Peripheral>> = None
                .or_else(|| nvic::NvicWrapper::new(name))
                .or_else(|| SysTick::new(name))
                .or_else(|| Scb::new(name))
                .or_else(|| Gpio::new(name))
                .or_else(|| Usart::new(name, ext_devices))
                .or_else(|| Rcc::new(name))
                // F3 names the block "Flash" (ST SVD) at 0x40022000 with
                // the F1/F4 offset map (KEYR@+0x04) — claim it there only.
                // H7 "Flash" @0x52002000 and WB55 "Flash" @0x58004000
                // (KEYR@+0x08, OPTR map) also claim, each flipped to its
                // own seat layout below (set_h7_layout / set_wb_layout);
                // the WB seat was a benign hole until Flipper's clock
                // init polled FLASH_ACR.LATENCY forever against it.
                .or_else(|| if name.as_str() == "Flash"
                    && (p.base_address as u32 == 0x4002_2000
                        || p.base_address as u32 == 0x5200_2000
                        || p.base_address as u32 == 0x5800_4000) {
                    Flash::new("FLASH")
                } else {
                    Flash::new(name)
                })
                .or_else(|| Pwr::new(name))
                .or_else(|| Wwdg::new(name))
                .or_else(|| Iwdg::new(name))
                .or_else(|| if rtc_is_f1 { RtcF1::new(name) } else { None })
                .or_else(|| Rtc::new(name))
                .or_else(|| Bkp::new(name))
                .or_else(|| Crc::new(name))
                .or_else(|| Rng::new(name))
                .or_else(|| Dac::new(name))
                .or_else(|| I2c::new(name, ext_devices))
                .or_else(|| Dma::new(name))
                .or_else(|| Dma2d::new(name))
                .or_else(|| Spi::new_layout(name, ext_devices, spi_is_h7))
                .or_else(|| Timer::new(name))
                .or_else(|| Hrtim::new(name))
                .or_else(|| Adc::new(name))
                .or_else(|| adc::AdcCommon::new(name))
                .or_else(|| Can::new(name))
                .or_else(|| Fdcan::new(name))
                .or_else(|| Sdio::new(name))
                .or_else(|| Dcmi::new(name))
                .or_else(|| Fsmc::new(name, ext_devices))
                .or_else(|| I2s::new(name))
                .or_else(|| Sai::new(name))
                .or_else(|| Cec::new(name))
                .or_else(|| SpdifRx::new(name))
                .or_else(|| Ltdc::new(name))
                .or_else(|| Exti::new(name))
                .or_else(|| Syscfg::new(name))
                .or_else(|| Cryp::new(name))
                .or_else(|| Hash::new(name))
                .or_else(|| Dbgmcu::new(name))
                .or_else(|| EthernetMac::new(name))
                .or_else(|| Qspi::new(name))
                .or_else(|| Octospi::new(name))
                .or_else(|| crate::peripherals::octospi::OctospiMgr::new(name))
                .or_else(|| Jpeg::new(name))
                .or_else(|| Mpu::new(name))
                .or_else(|| Fpu::new(name))
                .or_else(|| Dwt::new(name))
                .or_else(|| Demcr::new(name))
                .or_else(|| Stir::new(name))
                .or_else(|| Ipcc::new(name))
                .or_else(|| Hsem::new(name))
                .or_else(|| Comp::new(name))
                .or_else(|| CompH7::new(name))
                .or_else(|| Lptim::new(name))
                .or_else(|| Pka::new(name))
                .or_else(|| Lcd::new(name))
                .or_else(|| Tsc::new(name))
                .or_else(|| Crs::new(name))
                .or_else(|| UsbWb::new(name))
                .or_else(|| Mdma::new(name))
                .or_else(|| Bdma::new(name))
                .or_else(|| Dmamux::new(name))
                .or_else(|| Opamp::new(name))
                .or_else(|| Vrefbuf::new(name))
                .or_else(|| Cordic::new(name))
                .or_else(|| Fmac::new(name))
                .or_else(|| Ucpd::new(name))
                .or_else(|| Tamp::new(name))
                .or_else(|| Swpmi::new(name))
                .or_else(|| Dfsdm::new(name))
                .or_else(|| Firewall::new(name))
                .or_else(|| gtzc::Gtzc::new(name))
                .or_else(|| system_ctrl::SystemCtrl::new(name))
                .or_else(|| flash_ctrl::FlashCtrl::new(name))
            ;

            if let Some(peri) = peri {
                let mut peri = peri;
                if name.starts_with("HRTIM") {
                    if let Some(h) = peri.as_any_mut().downcast_mut::<Hrtim>() {
                        h.set_variant(start);
                    }
                }
                if name.starts_with("FDCAN") {
                    if let Some(f) = peri.as_any_mut().downcast_mut::<Fdcan>() {
                        f.set_variant(start);
                    }
                }
                if name == "OPAMP" {
                    if let Some(o) = peri.as_any_mut().downcast_mut::<Opamp>() {
                        let has_tcmr = resolved.registers().any(|r| match r {
                            MaybeArray::Single(reg) => reg.name == "TCMR1",
                            MaybeArray::Array(reg, _) => reg.name == "TCMR1",
                        });
                        o.set_variant(start, has_tcmr);
                    }
                }
                if (name == "USB" || name == "USB_FS" || name == "USB_FS_device")
                    && start == 0x4000_5C00 {
                    // F0/F1/F3 silicon: PMA at the separate +0x400 block.
                    if let Some(u) = peri.as_any_mut().downcast_mut::<UsbWb>() {
                        u.set_pma_off(0x400);
                    }
                }
                peripherals.peripherals.push(PeripheralSlot {
                    start, end,
                    peripheral: RefCell::new(peri),
                });
            }
        }

        // SYSCFG dispatch-window suppression (S5a census): an SVD with
        // no SYSCFG/AFIO block (STM32H563's ST SVD omits it) must not
        // leave the window at the F4 default base 0x40013800 — that
        // seat is USART1 on H5 and the window would hijack it (the
        // wb-flip pin in gtzc.rs proved the slot itself was fine).
        if !seen_syscfg {
            peripherals.syscfg_base = u32::MAX;
        }

        // QUADSPI is absent from the F407 SVD; register it explicitly at its
        // conventional base so SVD-based init also models it. Guarded like
        // the FSMC fallback below: SVDs that DO describe it (F746) already
        // registered it in the loop above — an unconditional push panics
        // on the overlap assert in finish_registration.
        if !peripherals.peripherals.iter().any(|p| p.start == 0xA000_1000) {
            if let Some(p) = Qspi::new("QUADSPI") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: 0xA000_1000,
                    end: 0xA000_1400,
                    peripheral: RefCell::new(p),
                });
            }
        }
        // DLYB1/DLYB2 delay blocks (U5 OCTOSPIM family): silicon seats
        // 0x420CF000/0x420CF400 sit far outside the OCTOSPIM SVD span
        // (CR/P1CR/P2CR only), so TF-M's HAL_OSPI_DLYB_* accesses would
        // land in benign-0 holes (TF-M e2e2 census). Register explicitly
        // when an OCTOSPI slot was claimed — on F4 maps these addresses
        // are bitband-alias window and must stay holes.
        {
            let has_octo = peripherals.peripherals.iter().any(|s| {
                s.peripheral.try_borrow_mut().map(|mut b| {
                    b.as_any_mut().downcast_ref::<crate::peripherals::octospi::Octospi>().is_some()
                }).unwrap_or(false)
            });
            if has_octo {
                for (base, nm) in [(0x420C_F000u32, "DLYB1"), (0x420C_F400u32, "DLYB2")] {
                    let end = base + 0x400;
                    if !peripherals.peripherals.iter().any(|p| p.start < end && base < p.end) {
                        if let Some(p) = crate::peripherals::octospi::OctospiMgr::new(nm) {
                            peripherals.peripherals.push(PeripheralSlot {
                                start: base,
                                end,
                                peripheral: RefCell::new(p),
                            });
                        }
                    }
                }
            }
        }
        // I2S2ext/I2S3ext: silicon blocks at 0x40003400/0x40004000 (shared
        // with SPI2/SPI3) that some ST SVDs omit (STM32F446.svd lists
        // neither) while the silicon has them (RM0390). Register explicitly
        // when no claimed slot overlaps the window — same guarded pattern
        // as QUADSPI above. (Found by the F446 board-matrix i2s_sai run:
        // the ext sections read benign-0 while the SAI section passed.)
        for (base, nm) in [(0x4000_3400u32, "I2S2ext"), (0x4000_4000u32, "I2S3ext")] {
            let end = base + 0x400;
            if !peripherals.peripherals.iter().any(|p| p.start < end && base < p.end) {
                if let Some(p) = I2s::new(nm) {
                    peripherals.peripherals.push(PeripheralSlot {
                        start: base,
                        end,
                        peripheral: RefCell::new(p),
                    });
                }
            }
        }
        // Same for the DWT cycle counter + DEMCR TRCENA gate (both absent
        // from the SVD; tight slots — the map asserts on overlaps).
        if let Some(p) = Dwt::new("DWT") {
            peripherals.peripherals.push(PeripheralSlot {
                start: 0xE000_1000,
                end: 0xE000_1020,
                peripheral: RefCell::new(p),
            });
        }
        if let Some(p) = Demcr::new("DEMCR") {
            peripherals.peripherals.push(PeripheralSlot {
                start: 0xE000_EDFC,
                end: 0xE000_EE00,
                peripheral: RefCell::new(p),
            });
        }
        // ITM stimulus console (absent from the SVD too): one slot covering
        // STIM0-31 plus TER/TPR/TCR. No neighbor anywhere near it.
        if let Some(p) = Itm::new("ITM") {
            peripherals.peripherals.push(PeripheralSlot {
                start: 0xE000_0000,
                end: 0xE000_0F00,
                peripheral: RefCell::new(p),
            });
        }
        // STIR software trigger (absent from the SVD too): one word at
        // 0xE000EF00, clear of DEMCR (..EE00) and FPU (EF34..).
        if let Some(p) = Stir::new("STIR") {
            peripherals.peripherals.push(PeripheralSlot {
                start: 0xE000_EF00,
                end: 0xE000_EF04,
                peripheral: RefCell::new(p),
            });
        }
        // Core ARM system block: some SVDs (Keil DFP family files) omit
        // every system peripheral (no SCB/MPU/SysTick/FPU). Register whichever
        // bases came up empty, with the same windows new_wasm uses — without
        // this, VTOR reads 0 and every interrupt vectors into the void.
        // (SVDs that describe them, like the F407 vendor file, hit the skip rule instead.)
        peripherals.ensure_core_system_slots();
        // USB OTG FS device block (regs + EP0-3 FIFO strides to 0x50005000).
        // The four SVD OTG_FS_* entries stay dropped (UsbFs::new only
        // matches the combined name). HS-in-FS gets its own slot below.
        // Guarded on occupancy like QSPI/FSMC above: on maps where
        // 0x50000000 belongs to a real peripheral (STM32G474 ADC1 —
        // and every other ADC/DAC at 0x50000000), the unconditional
        // push overlapped that slot and finish_registration panicked
        // (G474 boot probe: "Overlap: 0x50000000-0x500000c4 vs
        // 0x50000000-0x50005000"). Such maps have no OTG-FS silicon
        // at this base, so the slot simply stays unregistered.
        // Range-overlap (not start-equality): STM32H743 seats LTDC at
        // 0x50001000 *inside* the FS span — the start-only guard still
        // panicked there (H7 census pin). SVD slots win; skip ours.
        let usb_range_free = |peripherals: &Peripherals, start: u32, end: u32| {
            !peripherals.peripherals.iter().any(|p| p.start < end && start < p.end)
        };
        // MHU (STM32N6 HP/HE/SE interconnect, frames at
        // 0x40040000..0x400A0000 — inside what would otherwise be the
        // USB_HS/OTG2 fallback spans below). Claimed ONLY when the SVD
        // itself describes MHU blocks: on H743 maps the same span is
        // real USB_HS/OTG2 silicon and the fallbacks below must win
        // (h743_otg2_hs_fs_seat_smoke; the minimal map keeps its HS
        // seat likewise — new_wasm claims no MHU). The N6 has no
        // in-tree SVD yet; probes inject an MHU peripheral entry into
        // a stand-in SVD (see .pw-scratch/ae3dual/boot_ae3.mjs).
        let svd_has_mhu = device.peripherals.iter().any(|p| match p {
            MaybeArray::Single(p) => p.name.starts_with("MHU"),
            MaybeArray::Array(_, _) => false,
        });
        if svd_has_mhu && usb_range_free(&peripherals, mhu::MHU_BASE, mhu::MHU_END) {
            if let Some(p) = Mhu::new("MHU") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: mhu::MHU_BASE,
                    end: mhu::MHU_END,
                    peripheral: RefCell::new(p),
                });
            }
        }
        // UTIMER (STM32N6 universal timers @0x48000000..0x4800D000):
        // no in-tree SVD describes the block yet (the AE3 probes run
        // the minimal/H743 stand-in maps), so claim it explicitly
        // whenever the span is free — QSPI/MHU guard pattern. On maps
        // where 0x48000000 is real silicon (F0/G0/L4 GPIOA) the range
        // check fails and nothing is claimed, byte-identical to the
        // benign-hole path those maps had before.
        if usb_range_free(&peripherals, utimer::UTIMER_BASE, utimer::UTIMER_END) {
            if let Some(p) = Utimer::new("UTIMER") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: utimer::UTIMER_BASE,
                    end: utimer::UTIMER_END,
                    peripheral: RefCell::new(p),
                });
            }
        }
        if usb_range_free(&peripherals, 0x5000_0000, 0x5000_5000) {
            if let Some(p) = UsbFs::new("USB_OTG_FS") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: 0x5000_0000,
                    end: 0x5000_5000,
                    peripheral: RefCell::new(p),
                });
            }
        } else if usb_range_free(&peripherals, 0x5000_0000, 0x5000_1000) {
            // Fragmented seat (H743): the register page at 0x50000000 is
            // free (the H7 SVD claims no peripheral there), but LTDC
            // (0x50001000, 0x1000) and WWDG (0x50003000, 0x400 — its page
            // starts occupied) carve pages out of the F4 span. Claim
            // each wholly-free 0x1000 page over ONE shared core
            // (FdcanRam pattern): regs page + EP1/EP3 DFIFO pages on H7.
            // The EP0 DFIFO page belongs to LTDC, so F4-compiled
            // firmware (USB_BASE 0x50000000, FIFO0 at +0x1000) still
            // lands its EP0 traffic on LTDC — H7 silicon's FS-capable
            // second core is OTG2 at 0x40080000, not this seat (see the
            // h743 census pin for the full layout finding).
            // Maps whose base page is occupied (G474 ADC1) claim nothing.
            if let Some(core) = UsbFs::new_rc("USB_OTG_FS") {
                for i in 0..5u32 {
                    let (s, e) = (0x5000_0000 + i * 0x1000, 0x5000_0000 + (i + 1) * 0x1000);
                    if usb_range_free(&peripherals, s, e) {
                        peripherals.peripherals.push(PeripheralSlot {
                            start: s,
                            end: e,
                            peripheral: RefCell::new(UsbFsFrag::new(core.clone(), i * 0x1000)),
                        });
                    }
                }
            }
        }
        // USB OTG HS in FS mode (SVD OTG_HS_GLOBAL @0x40040000, IRQ 77):
        // same device core as FS, own register window + IRQ line. The
        // SVD's OTG_HS_* sub-entries stay dropped like the FS ones.
        if usb_range_free(&peripherals, crate::peripherals::usb::USB_HS_BASE,
                          crate::peripherals::usb::USB_HS_BASE + 0x5000) {
            if let Some(p) = UsbFs::new("USB_OTG_HS") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: crate::peripherals::usb::USB_HS_BASE,
                    end: crate::peripherals::usb::USB_HS_BASE + 0x5000,
                    peripheral: RefCell::new(p),
                });
            }
        }
        // H7 second OTG core (SVD OTG2_HS_GLOBAL @0x40080000, IRQ 101
        // OTG_FS): the FS-capable core on STM32H743/H745 — the F4-style
        // seat at 0x50000000 is fragmented around LTDC there, so EP0
        // data over that seat is lost. Same 0x5000 window shape (regs +
        // EP0-3 DFIFO pages at +0x1000+n*0x1000); the SVD's OTG2_HS_*
        // sub-entries stay dropped like the FS/HS ones. SVD-presence
        // gated (any OTG2_HS_* peripheral): maps without it (F4/F7/…)
        // never claim the window, and a range collision keeps the SVD
        // owner's slot (usb_range_free).
        let otg2_present = device.peripherals.iter().any(|p| match p {
            MaybeArray::Single(p) => p.name.starts_with("OTG2_HS"),
            MaybeArray::Array(_, _) => false,
        });
        if otg2_present
            && usb_range_free(&peripherals, crate::peripherals::usb::USB_OTG2_BASE,
                              crate::peripherals::usb::USB_OTG2_BASE + 0x5000)
        {
            if let Some(p) = UsbFs::new("USB_OTG2_HS") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: crate::peripherals::usb::USB_OTG2_BASE,
                    end: crate::peripherals::usb::USB_OTG2_BASE + 0x5000,
                    peripheral: RefCell::new(p),
                });
            }
        }
        // Ethernet DMA fallback (H745 SVDs list Ethernet_MAC @0x40028000
        // but no Ethernet_DMA block — CM7-view SVDs carry it @0x40029000
        // size 0x400, MTL benign-hole there as on H743 today). Push the
        // DMA block only when the MAC slot claimed and the range is free.
        {
            let mac_present = peripherals.peripherals.iter().any(|p| p.start == 0x4002_8000);
            if mac_present && usb_range_free(&peripherals, 0x4002_9000, 0x4002_9400) {
                if let Some(p) = EthernetMac::new("Ethernet_DMA") {
                    peripherals.peripherals.push(PeripheralSlot {
                        start: 0x4002_9000,
                        end: 0x4002_9400,
                        peripheral: RefCell::new(p),
                    });
                }
            }
        }

        // FSMC full-range fallback (new_wasm registers it unconditionally;
        // the SVD loop above only covers maps with an "FSMC" entry — Keil
        // calls it "FMC" (F429) or omits it (F401/F411), though the F429
        // silicon has the controller. Without this, BCR1 reads 0).
        if !peripherals.peripherals.iter().any(|p| p.start == 0x6000_0000) {
            if let Some(p) = Fsmc::new("FSMC", ext_devices) {
                peripherals.peripherals.push(PeripheralSlot {
                    start: 0x6000_0000,
                    end: 0xA000_1000,
                    peripheral: RefCell::new(p),
                });
            }
        }

        // FDCAN message-RAM windows (SRAMCAN_BASE seats): each claimed
        // FDCAN node's RAM is a second MMIO slot sharing the node core
        // (G4: 0x4000A400 + node*0x350, H7: 0x4000AC00 + node*0x1400).
        // Pushed only when the range is free (SVD seats win).
        {
            let mut ram_pushes: Vec<(u8, bool, std::rc::Rc<std::cell::RefCell<fdcan::Core>>)> = Vec::new();
            for slot in &peripherals.peripherals {
                let mut b = slot.peripheral.borrow_mut();
                if let Some(f) = b.as_any_mut().downcast_mut::<Fdcan>() {
                    ram_pushes.push((f.node_index(), f.is_h7(), f.core_rc()));
                }
            }
            for (node, h7, core) in ram_pushes {
                let (rb, re) = if h7 {
                    (0x4000_AC00 + (node as u32 - 1) * 0x1400, 0x4000_AC00 + node as u32 * 0x1400)
                } else {
                    (0x4000_A400 + (node as u32 - 1) * 0x350, 0x4000_A400 + node as u32 * 0x350)
                };
                if usb_range_free(&peripherals, rb, re) {
                    peripherals.peripherals.push(PeripheralSlot {
                        start: rb,
                        end: re,
                        peripheral: RefCell::new(FdcanRam::new(core)),
                    });
                }
            }
        }
        // New-style USART layout detection (SVD-content based, never
        // chip name): a USART/UART block defining ISR+TDR registers
        // uses the CR1@0x00/BRR@0x0C/ISR@0x1C/ICR@0x20/RDR@0x24/TDR@0x28
        // map (WB55 USART1/LPUART1; F746 USART/UART blocks derive
        // from USART6 and share it) instead of the F4 SR@0x00/DR@0x04
        // map — see Usart::set_wb_layout. Blocks with no Usart slot
        // are skipped by the base lookup.
        {
            let mut wb_bases: Vec<u32> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if !(p.name.starts_with("USART") || p.name.starts_with("UART")
                    || p.name.starts_with("LPUART"))
                {
                    continue;
                }
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                let (mut has_isr, mut has_tdr) = (false, false);
                for reg in resolved.registers() {
                    // Register-name scan only (USART blocks have no
                    // clusters/arrays in the shipped SVDs).
                    let rname = match reg {
                        MaybeArray::Single(r) => r.name.as_str(),
                        MaybeArray::Array(r, _) => r.name.as_str(),
                    };
                    // H5 SVDs suffix the names (USART_ISR_enabled,
                    // USART_TDR) — accept the prefixed spellings too
                    // (S5a census: H563 USART1 silently stayed F4-map).
                    // U575/U585 spell them unprefixed-suffixed
                    // (ISR_enabled/ISR_disabled): same acceptance
                    // (TF-M e2e2 Arm S TXE poll stall).
                    has_isr |= rname == "ISR" || rname.starts_with("ISR_")
                        || rname.contains("_ISR");
                    has_tdr |= rname == "TDR" || rname.contains("_TDR");
                }
                if has_isr && has_tdr {
                    wb_bases.push(p.base_address as u32);
                }
            }
            if !wb_bases.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if wb_bases.contains(&slot.start) {
                        if let Some(u) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<usart::Usart>()
                        {
                            u.set_wb_layout(true);
                        }
                    }
                }
            }
        }

        // WB55 register-layout detection (SVD-content based, sibling of
        // the USART hook above):
        // - RCC reseating when APB1ENR1 is present (WB-unique; F407/F746
        //   carry APB1ENR — AHB2ENR exists on all three and is NOT a
        //   discriminator). See Rcc::set_wb_layout.
        // - New-style I2C when TIMINGR+ISR are present (WB55 + F746
        //   share this map); the EV/ER IRQ pair comes from the SVD
        //   interrupt values (WB55 I2C1 = 30/31 where F4 is 31/32).
        // - RNG WB bits (SR DRDY@0, CR BYP@6, IRQ53) when an IPCC
        //   peripheral exists — the WB-family signal, since RNG
        //   register names (CR/SR/DR) are identical across families.
        // - EXTI reseating when C1IMR1 is present.
        {
            fn svd_has_reg(p: &PeripheralInfo, want: &str) -> bool {
                // G4 SVDs prefix RCC registers (RCC_APB1ENR1): tolerate
                // the RCC_ prefix so the WB RCC reseat fires on G431/
                // G474/G491 maps (exact match silently missed them —
                // HAL_RCC_OscConfig timed out on G431 Arduino boot).
                p.registers().any(|reg| match reg {
                    // WB0 I2C SVDs prefix registers too (I2C_TIMINGR/
                    // I2C_ISR) — same tolerance for the I2C flip below.
                    MaybeArray::Single(r) => r.name == want
                        || r.name.strip_prefix("RCC_") == Some(want)
                        || r.name.strip_prefix("I2C_") == Some(want),
                    MaybeArray::Array(r, _) => r.name == want
                        || r.name.strip_prefix("RCC_") == Some(want)
                        || r.name.strip_prefix("I2C_") == Some(want),
                })
            }
            let mut rcc_bases: Vec<u32> = Vec::new();
            let mut rcc_wb0_bases: Vec<u32> = Vec::new();
            let mut rcc_u5_bases: Vec<u32> = Vec::new();
            let mut hsi48_bases: Vec<u32> = Vec::new();
            let mut i2c_flips: Vec<(u32, i32, i32)> = Vec::new();
            let mut exti_bases: Vec<u32> = Vec::new();
            let wb_family = svd_map.contains_key("IPCC");
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                if p.name == "RCC" && svd_has_reg(resolved, "APB1ENR1")
                    && svd_has_reg(resolved, "ICSCR1")
                {
                    // STM32U5: WB-like CR/CFGR1 bits at U5 seats
                    // (CFGR1@0x1C) — the wb flip's 0x08 CFGR seat would
                    // swallow CFGR1 writes (TF-M SystemInit SWS poll).
                    rcc_u5_bases.push(p.base_address as u32);
                } else if p.name == "RCC" && (svd_has_reg(resolved, "APB1ENR1")
                    // STM32WB0 discriminator: its RCC spells the enable
                    // APB1ENR @0x58 (no APB1ENR1), but CR/CFGR seats +
                    // ready-bit positions are the WB map (HSIRDY@10/
                    // HSERDY@17, SW[1:0]/SWS[3:2]) — wb_read_cr/
                    // wb_read_cfgr compose them correctly; ENR seats
                    // differ in storage only (documented residual).
                    || svd_has_reg(resolved, "RFSWHSECR")) {
                    rcc_bases.push(p.base_address as u32);
                    if svd_has_reg(resolved, "RFSWHSECR") {
                        rcc_wb0_bases.push(p.base_address as u32);
                    }
                    // HSI48 CRRCR@0x98 exists on G4 (RCC_CRRCR) and L432
                    // (CRRCR) maps only — WB55/L476 have no register at
                    // 0x98. svd_has_reg tolerates the RCC_ prefix.
                    if svd_has_reg(resolved, "CRRCR") {
                        hsi48_bases.push(p.base_address as u32);
                    }
                }
                if p.name.starts_with("I2C")
                    && svd_has_reg(resolved, "TIMINGR")
                    && svd_has_reg(resolved, "ISR")
                {
                    // Interrupts come from the peripheral itself when
                    // declared (F746 I2C2/3/4 derive registers from I2C1
                    // but carry their own EV/ER values); fall back to
                    // the derived-from block only when undeclared.
                    let ints: &Vec<svd_parser::svd::Interrupt> =
                        if p.interrupt.is_empty() { &resolved.interrupt } else { &p.interrupt };
                    let mut ev = None;
                    let mut er = None;
                    for int in ints.iter() {
                        if int.name.ends_with("_EV") { ev = Some(int.value as i32); }
                        if int.name.ends_with("_ER") { er = Some(int.value as i32); }
                    }
                    // WB0 SVDs carry no <interrupt> entries at all:
                    // fall back to the name-default seats so the
                    // layout flip still lands (seats stay the F4
                    // defaults — WB0 silicon seats I2C1 at 3, a
                    // documented residual; polling paths unaffected).
                    let (ev, er) = match (ev, er) {
                        (Some(ev), Some(er)) => (ev, er),
                        _ => match i2c::i2c_irqs(&p.name) {
                            Some(d) => d,
                            None => continue,
                        },
                    };
                    i2c_flips.push((p.base_address as u32, ev, er));
                }
                if p.name == "EXTI" && svd_has_reg(resolved, "C1IMR1") {
                    exti_bases.push(p.base_address as u32);
                }
            }
            let rng_base: Option<u32> = if wb_family {
                svd_map.get("RNG").map(|r| r.base_address as u32)
            } else { None };
            // GPIO BRR exists on all WB-layout silicon (WB55/L4/G4 @0x28;
            // STM32Duino digitalWrite LOW stores there), but the ST
            // STM32L432 SVD omits the BRR register from its GPIO blocks
            // (L476/G474 SVDs define it) — set has_brr family-wide on
            // WB-flip maps so L432 LED-off lands (objdump-proven).
            let gpio_brr_bases: Vec<u32> = if rcc_bases.is_empty() && rcc_u5_bases.is_empty() {
                Vec::new()
            } else {
                device.peripherals.iter().filter_map(|p| match p {
                    MaybeArray::Single(p) if p.name.starts_with("GPIO") =>
                        Some(p.base_address as u32),
                    _ => None,
                }).collect()
            };
            if !rcc_bases.is_empty() || !rcc_u5_bases.is_empty() || !i2c_flips.is_empty()
                || !exti_bases.is_empty() || rng_base.is_some()
                || !hsi48_bases.is_empty() || !gpio_brr_bases.is_empty()
            {
                for slot in &mut peripherals.peripherals {
                    if rcc_bases.contains(&slot.start) {
                        if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rcc::Rcc>()
                        {
                            r.set_wb_layout(true);
                        }
                    }
                    if rcc_u5_bases.contains(&slot.start) {
                        if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rcc::Rcc>()
                        {
                            r.set_u5_layout(true);
                        }
                    }
                    if rcc_wb0_bases.contains(&slot.start) {
                        if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rcc::Rcc>()
                        {
                            r.set_wb0_layout(true);
                        }
                    }
                    if hsi48_bases.contains(&slot.start) {
                        if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rcc::Rcc>()
                        {
                            r.set_hsi48_layout(true);
                        }
                    }
                    if gpio_brr_bases.contains(&slot.start) {
                        if let Some(g) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<gpio::Gpio>()
                        {
                            g.set_has_brr(true);
                        }
                    }
                    for (base, ev, er) in &i2c_flips {
                        if slot.start == *base {
                            if let Some(i) = slot.peripheral.borrow_mut().as_any_mut()
                                .downcast_mut::<i2c::I2c>()
                            {
                                i.set_wb_layout(true);
                                i.set_irqs(*ev, *er);
                            }
                        }
                    }
                    if exti_bases.contains(&slot.start) {
                        if let Some(e) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<exti::Exti>()
                        {
                            e.set_wb_layout(true);
                        }
                    }
                    if rng_base == Some(slot.start) {
                        if let Some(g) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rng::Rng>()
                        {
                            g.set_wb_layout(true);
                        }
                    }
                }
            }
        }

        // WB55 AES layout flip (name-based, sibling of the USART
        // hook above): AES1/AES2 blocks speak the shifted WB map
        // (KEYR @0x10, IVR @0x20, SUSP @0x40, WB CR/SR bitfields)
        // instead of the F4 CRYP map — see Cryp::set_wb_layout.
        // CRYP-named blocks (F4/F7) keep the canonical layout.
        {
            let mut aes_bases: Vec<u32> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name == "AES1" || p.name == "AES2" || p.name == "AES" {
                    aes_bases.push(p.base_address as u32);
                }
            }
            if !aes_bases.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if aes_bases.contains(&slot.start) {
                        if let Some(c) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<cryp::Cryp>()
                        {
                            c.set_wb_layout(true);
                        }
                    }
                }
            }
        }

        // TIM-family IRQ override (SVD-content based, LPTIM/USART
        // pattern): collect (base, first-interrupt) for TIM* blocks
        // whose first interrupt NAME starts with the block name, and
        // apply it over the tim_irq() name default. The name-prefix
        // filter matters: several SVDs list SHARED vectors first on
        // a block (F303 TIM20 lists TIM1_CC first — not TIM20's seat;
        // F407 TIM9 lists only TIM1_BRK_TIM9, which does not start
        // with TIM9, so TIM9 keeps its name default). Blocks with no
        // own-named interrupt (G474/F303 TIM15/16/17 share TIM1
        // vectors named on the TIM1 entry) keep their name defaults
        // (24/25/26 — the shared seats). Resolves per map: TIM15
        // H7=116 vs G474/F303=24; TIM16 H7=117 vs 25; TIM8 H7=46
        // (TIM8_CC first) vs G474/F303/F407=43 (TIM8_BRK first);
        // TIM20 G474/F303=77 (TIM20_BRK) vs name default 78.
        // Placement is deliberately BEFORE the F1 block below: the
        // F103 TIM1 override (UP=25) must win over this block's
        // first-interrupt seat (BRK=24) on F1 maps.
        {
            let mut tim_irqs: Vec<(u32, i32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                let nm = p.name.as_str();
                if !(nm.starts_with("TIM") && nm.len() > 3
                    && nm[3..].chars().all(|c| c.is_ascii_digit()))
                {
                    continue;
                }
                if let Some(intr) = p.interrupt.iter().find(|i| i.name.starts_with(nm)) {
                    tim_irqs.push((p.base_address as u32, intr.value as i32));
                }
            }
            if !tim_irqs.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if let Some(&(_, irq)) = tim_irqs.iter().find(|&&(b, _)| b == slot.start) {
                        if let Some(t) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<tim::Timer>()
                        {
                            t.set_irq(irq);
                        }
                    }
                }
            }
        }

        // USART-family IRQ override (SVD-content based, TIM pattern):
        // collect (base, first-interrupt) for USART/UART/LPUART blocks
        // whose first interrupt NAME starts with the block name, and
        // apply it over the usart_irq() name default. F0/G0 number
        // USART1/2 as 27/28 (F4 defaults 37/38) and share USART3_4
        // (29) across USART3/USART4/LPUART1 — the name defaults must
        // not pend those families' IRQs onto F4 vectors. Blocks with
        // no own-named interrupt (F0 USART4, G071 LPUART) keep their
        // name-arm seats; F4/F7 maps override to the same values the
        // defaults already carry.
        {
            let mut usart_irqs: Vec<(u32, i32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                let nm = p.name.as_str();
                if !(nm.starts_with("USART") || nm.starts_with("UART")
                    || nm.starts_with("LPUART"))
                {
                    continue;
                }
                if let Some(intr) = p.interrupt.iter().find(|i| i.name.starts_with(nm)) {
                    usart_irqs.push((p.base_address as u32, intr.value as i32));
                }
            }
            if !usart_irqs.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if let Some(&(_, irq)) = usart_irqs.iter().find(|&&(b, _)| b == slot.start) {
                        if let Some(u) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<usart::Usart>()
                        {
                            u.set_irq(irq);
                        }
                    }
                }
            }
        }

        // F103 (F1) layout detection (SVD-content based, sibling of the
        // USART hook above): a GPIO block defining CRL+CRH and no MODER
        // flips every GPIO slot to the F1 nibble map (this SVD lists
        // registers only on GPIOA — GPIOB..G are empty derived blocks,
        // so the flip is family-wide on any match); an RCC defining
        // CIR+AHBENR and no APB1ENR1 (the WB discriminator) flips to
        // the F1 seat map. See Gpio::set_f1_layout / Rcc::set_f1_layout.
        {
            fn svd_has_reg_f1(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            let mut f1_gpio = false;
            let mut gpio_has_brr = false;
            let mut rcc_f1_bases: Vec<u32> = Vec::new();
            let mut rcc_f3_bases: Vec<u32> = Vec::new();
            let mut rcc_g0_bases: Vec<u32> = Vec::new();
            let mut rcc_hsi48_bases: Vec<u32> = Vec::new();
            let mut tim1_bases: Vec<u32> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                if p.name.starts_with("GPIO")
                    && svd_has_reg_f1(resolved, "CRL")
                    && svd_has_reg_f1(resolved, "CRH")
                    && !svd_has_reg_f1(resolved, "MODER")
                {
                    f1_gpio = true;
                }
                // BRR present (F0/G0 GPIO @0x28; F4 blocks define no
                // BRR) — see Gpio::set_has_brr. Family-wide on any
                // match, like the F1 GPIO flip above.
                if p.name.starts_with("GPIO")
                    && svd_has_reg_f1(resolved, "BRR")
                {
                    gpio_has_brr = true;
                }
                if p.name == "RCC"
                    && svd_has_reg_f1(resolved, "AHBENR")
                    && svd_has_reg_f1(resolved, "CIR")
                    && !svd_has_reg_f1(resolved, "APB1ENR1")
                    && !svd_has_reg_f1(resolved, "CFGR3")
                {
                    rcc_f1_bases.push(p.base_address as u32);
                }
                // STM32F303 RCC: same AHBENR/CIR seats as F1 but CFGR3
                // present (F103 has none) and F3 ENR bit seats — see
                // Rcc::set_f3_layout. Excluded from the F1 flip above.
                if p.name == "RCC"
                    && svd_has_reg_f1(resolved, "AHBENR")
                    && svd_has_reg_f1(resolved, "CFGR3")
                {
                    rcc_f3_bases.push(p.base_address as u32);
                }
                if p.name == "TIM1" {
                    tim1_bases.push(p.base_address as u32);
                }
                // STM32G0 RCC: RCC_CRRCR present (G0 register names
                // are RCC_-prefixed, so the plain-name F1/F3 predicates
                // above cannot fire) — see Rcc::set_g0_layout.
                // EXCLUSION: G4 also carries RCC_CRRCR, but G4 has
                // RCC_APB1ENR1 (G0 spells it RCC_APBENR1) and takes the
                // WB reseat flip above; with both flags set the g0 read
                // path wins dispatch (h7 > g0 > wb) and G4 clock bring-
                // up silently fails (G431 Arduino OscConfig timeout).
                if p.name == "RCC"
                    && svd_has_reg_f1(resolved, "RCC_CRRCR")
                    && !svd_has_reg_f1(resolved, "RCC_APB1ENR1")
                {
                    rcc_g0_bases.push(p.base_address as u32);
                }
                // STM32F0 RCC_CR2 (HSI48ON@16/HSI48RDY@17): the F303
                // SVD omits CR2 entirely, so CR2 presence separates
                // F0 from F303 on the shared F3 flip — see
                // Rcc::set_hsi48_layout (CANtact's generic clock
                // config runs SYSCLK from HSI48 and polls RDY).
                if p.name == "RCC"
                    && svd_has_reg_f1(resolved, "CR2")
                {
                    rcc_hsi48_bases.push(p.base_address as u32);
                }
            }
            if f1_gpio || gpio_has_brr || !rcc_f1_bases.is_empty() || !rcc_f3_bases.is_empty() || !rcc_g0_bases.is_empty() || !rcc_hsi48_bases.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if f1_gpio {
                        if let Some(g) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<gpio::Gpio>()
                        {
                            g.set_f1_layout(true);
                        }
                    }
                    if gpio_has_brr {
                        if let Some(g) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<gpio::Gpio>()
                        {
                            g.set_has_brr(true);
                        }
                    }
                    if rcc_hsi48_bases.contains(&slot.start) {
                        if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rcc::Rcc>()
                        {
                            r.set_hsi48_layout(true);
                        }
                    }
                    if rcc_g0_bases.contains(&slot.start) {
                        if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rcc::Rcc>()
                        {
                            r.set_g0_layout(true);
                        }
                    } else if rcc_f3_bases.contains(&slot.start) {
                        if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rcc::Rcc>()
                        {
                            r.set_f3_layout(true);
                        }
                    } else if rcc_f1_bases.contains(&slot.start) {
                        if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rcc::Rcc>()
                        {
                            r.set_f1_layout(true);
                        }
                    }
                    // TIM1 IRQ override (F1 GPIO flip present): the
                    // Timer name default pends TIM1 events on IRQ24
                    // (the F4 BRK seat); on F1 maps TIM1_UP is 25
                    // (this family SVD names it on its TIM10 entry),
                    // so the update line must pend 25. LPTIM-style
                    // set_irq override; F4 maps keep 24.
                    if f1_gpio && tim1_bases.contains(&slot.start) {
                        if let Some(t) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<tim::Timer>()
                        {
                            t.set_irq(25);
                        }
                    }
                }
            }
        }

        // LPTIM IRQ override (SVD-content based): the LPTIM1 vector
        // differs per chip (WB55 = 47, F746 = 93), so the name default
        // in Lptim::new (WB) is overridden from the SVD's own
        // interrupt value for that peripheral's base.
        {
            let mut lptim_irqs: Vec<(u32, i32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name != "LPTIM1" && p.name != "LPTIM2" && p.name != "LPTIM3"
                    && p.name != "LPTIM4" && p.name != "LPTIM5" {
                    continue;
                }
                if let Some(intr) = p.interrupt.first() {
                    lptim_irqs.push((p.base_address as u32, intr.value as i32));
                }
            }
            if !lptim_irqs.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if let Some(&(_, irq)) = lptim_irqs.iter().find(|&&(b, _)| b == slot.start) {
                        if let Some(l) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<lptim::Lptim>()
                        {
                            l.set_irq(irq);
                        }
                    }
                }
            }
        }

        // SDMMC2 IRQ override (LPTIM pattern): the H743 SVD derives
        // SDMMC2 from SDMMC1 (@0x48022400) with no interrupt entry of
        // its own; SDMMC2_IRQn = 124 (RM0433) vs SDMMC1's 49. The
        // Sdio name default already assigns 124; re-assert from the
        // SVD peripheral name so a future SVD with an explicit entry
        // (or a default change) cannot silently pend the wrong vector.
        {
            let mut sdmmc2_bases: Vec<u32> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name == "SDMMC2" {
                    sdmmc2_bases.push(p.base_address as u32);
                }
            }
            if !sdmmc2_bases.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if sdmmc2_bases.contains(&slot.start) {
                        if let Some(sd) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<sdio::Sdio>()
                        {
                            sd.set_irq(crate::peripherals::sdio::SDMMC2_IRQ);
                        }
                    }
                }
            }
        }

        // DFSDM filter-IRQ override (SVD-content based, LPTIM
        // pattern): the model default is the L476 DFSDM1 quad
        // [61,62,63,42]; the F767 SVD carries DFSDM1_FLT0..3 = 99..102
        // and the F413 SVD carries DFSDM2_FILTER1..4 = 98..101, so the
        // vectors come from the map's own interrupt entries (trailing
        // digit = filter index, FILTER1..4 map to filters 0..3).
        // COLLECTED GLOBALLY BY NAME: the F413 ST SVD misfiles
        // DFSDM2_FILTER1/FILTER3 under the TIM6 block, so a
        // per-peripheral read loses half the quad.
        {
            let mut flt1: [Option<i32>; 4] = [None; 4];
            let mut flt2: [Option<i32>; 4] = [None; 4];
            let mut dfsdm_irqs: Vec<(u32, [Option<i32>; 4])> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                for intr in &p.interrupt {
                    let n = intr.name.as_str();
                    let dig = n.chars().rev().find(|c| c.is_ascii_digit());
                    let Some(d) = dig.and_then(|c| c.to_digit(10)) else { continue };
                    if let Some(rest) = n.strip_prefix("DFSDM1_FLT") {
                        if rest.len() == 1 && (d as usize) < 4 {
                            flt1[d as usize] = Some(intr.value as i32);
                        }
                    } else if let Some(rest) = n.strip_prefix("DFSDM2_FILTER") {
                        if rest.len() == 1 && d >= 1 && d <= 4 {
                            flt2[(d - 1) as usize] = Some(intr.value as i32);
                        }
                    }
                }
            }
            // Second pass (after the global collect): pair each DFSDM
            // peripheral's base with its instance quad.
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name.starts_with("DFSDM") {
                    dfsdm_irqs.push((p.base_address as u32,
                        if p.name == "DFSDM2" { flt2 } else { flt1 }));
                }
            }
            if !dfsdm_irqs.is_empty() {
                const DFSDFLT: [i32; 4] = [61, 62, 63, 42];
                for slot in &mut peripherals.peripherals {
                    if let Some(&(_, quad)) = dfsdm_irqs.iter().find(|&&(b, _)| b == slot.start) {
                        let mut merged = DFSDFLT;
                        for i in 0..4 {
                            if let Some(v) = quad[i] { merged[i] = v; }
                        }
                        if let Some(d) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<dfsdm::Dfsdm>()
                        {
                            d.set_flt_irq(merged);
                        }
                    }
                }
            }
        }

        // USART-family IRQ override (SVD-content based, LPTIM
        // pattern): usart_irq() name defaults are the F4/WB seats
        // (USART1=37, USART2=38, ..., LPUART1=37 WB); the SVD's own
        // interrupt value wins when it differs — STM32G474 LPUART1
        // is 91 (its USART1-3/UART4/5 values happen to match the F4
        // defaults, so the override is a no-op there).
        //
        // DERIVED-BLOCK TRAP (Keil F407 SVD): UART7/UART8 are
        // derivedFrom UART4/UART5 and their <interrupt> blocks still
        // name the SOURCE peripheral (UART4=52 / UART5=53) — a DFP
        // bug; silicon UART7=82, UART8=83. Applying the inherited
        // value pends UART7 TX interrupts on IRQ52 while PX4 (rightly)
        // enables IRQ82: the TX ISR never runs, the console TX ring
        // never drains, and any writer past the polled boot prints
        // blocks forever on the TX-drain semaphore. So the SVD value
        // applies only when the interrupt NAME belongs to this
        // peripheral (prefix-tolerant both ways: G474/H7 name the
        // LPUART1 interrupt "LPUART", F303 names UART4's
        // "UART4_EXTI34" — both must still apply; "UART4" on a UART7
        // peripheral matches neither direction and is rejected,
        // leaving the usart_irq() name default).
        {
            let mut usart_irqs: Vec<(u32, i32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if !(p.name.starts_with("USART") || p.name.starts_with("UART")
                    || p.name.starts_with("LPUART"))
                {
                    continue;
                }
                if let Some(intr) = p.interrupt.first() {
                    let pn = p.name.to_ascii_uppercase();
                    let iname = intr.name.to_ascii_uppercase();
                    if pn.starts_with(&iname) || iname.starts_with(&pn) {
                        usart_irqs.push((p.base_address as u32, intr.value as i32));
                    }
                }
            }
            if !usart_irqs.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if let Some(&(_, irq)) = usart_irqs.iter().find(|&&(b, _)| b == slot.start) {
                        if let Some(u) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<usart::Usart>()
                        {
                            u.set_irq(irq);
                        }
                    }
                }
            }
        }

        // F303 completion flips (SVD-content based):
        // - SYSCFG_COMP_OPAMP present -> Syscfg F3 layout (COMP1-7 +
        //   OPAMP1-4 CSRs inside SYSCFG); EXTI with an IMR2 register
        //   (and SYSCFG_COMP_OPAMP present, so H7's IMR2 does not
        //   flip) -> Exti F3 layout (COMP123/456/7 group IRQs).
        // - G474 COMP flips: a COMP block carrying COMP_C7CSR (G4
        //   names its CSRs COMP_C1CSR..C7CSR; WB/L4 use COMP1_CSR)
        //   -> Comp G4 layout (7 CSRs, G4 masks/pins); EXTI with an
        //   IMR2 register on such a map -> Exti G4 layout (COMP
        //   group IRQs 64/65/66 on lines 21,22,29,30,31,32,33).
        // - USB_FS -> UsbWb with HP/LP seats from its SVD interrupts
        //   (F303: 74/75; WKUP=42 rides LP — residual, see usb_wb.rs).
        // - FMC/FSMC SVD base -> Fsmc reg_off (base - 0x60000000):
        //   F3 regs @0xA0000400 vs F4/F429 @0xA0000000.
        // - TIM8 first SVD interrupt -> Timer.set_irq (the BRK seat;
        //   the name default 70 matches no chip's quad). LPTIM
        //   pattern; F4/F3 both resolve to 43.
        // (ADC new-family flips landed with the G4/H7 work above;
        // the F3 ADC4 IRQ61 residual is in adc.rs.)
        {
            fn svd_reg_named(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            let mut f3_syscfg = false;
            let mut comp_g4_bases: Vec<u32> = Vec::new();
            let mut exti_f3_bases: Vec<u32> = Vec::new();
            let mut usb_irqs: Vec<(u32, i32, i32)> = Vec::new();
            let mut fsmc_reg_off: Option<(u32, u32)> = None; // (SVD base, base-0x60000000)
            let mut tim8_irqs: Vec<(u32, i32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                let base = p.base_address as u32;
                if p.name == "SYSCFG_COMP_OPAMP" {
                    f3_syscfg = true;
                }
                if p.name == "COMP" && svd_reg_named(resolved, "COMP_C7CSR") {
                    comp_g4_bases.push(base);
                }
                if p.name == "EXTI" && svd_reg_named(resolved, "IMR2") {
                    exti_f3_bases.push(base);
                }
                if p.name == "USB_FS" {
                    let mut hp = crate::peripherals::usb_wb::USB_WB_HP_IRQ;
                    let mut lp = crate::peripherals::usb_wb::USB_WB_LP_IRQ;
                    for intr in &p.interrupt {
                        if intr.name.contains("HP") { hp = intr.value as i32; }
                        if intr.name.contains("LP") { lp = intr.value as i32; }
                    }
                    usb_irqs.push((base, hp, lp));
                }
                if p.name == "FMC" || p.name == "FSMC" {
                    if fsmc_reg_off.is_none() {
                        // ST's F413 SVD seats the block at the BANKS base
                        // (0x60000000) — off would be 0 and the register
                        // window would land on bank 1. Silicon FSMC regs
                        // are always at 0xA0000000 (+0x400 on F303), so a
                        // zero offset means the standard F4 window.
                        let off = base.wrapping_sub(0x6000_0000);
                        let off = if off == 0 { 0x4000_0000 } else { off };
                        fsmc_reg_off = Some((base, off));
                    }
                }
                if p.name == "TIM8" {
                    if let Some(intr) = p.interrupt.first() {
                        tim8_irqs.push((base, intr.value as i32));
                    }
                }
            }
            if f3_syscfg {
                peripherals.syscfg.borrow_mut().set_f3_layout(true);
            }
            let exti_f3 = f3_syscfg && !exti_f3_bases.is_empty();
            let exti_g4 = !comp_g4_bases.is_empty() && !exti_f3_bases.is_empty();
            for slot in &mut peripherals.peripherals {
                if exti_f3 && exti_f3_bases.contains(&slot.start) {
                    if let Some(e) = slot.peripheral.borrow_mut().as_any_mut()
                        .downcast_mut::<exti::Exti>() {
                        e.set_f3_layout(true);
                    }
                }
                if !comp_g4_bases.is_empty() && comp_g4_bases.contains(&slot.start) {
                    if let Some(c) = slot.peripheral.borrow_mut().as_any_mut()
                        .downcast_mut::<comp::Comp>() {
                        c.set_g4_layout(true);
                    }
                }
                if exti_g4 && exti_f3_bases.contains(&slot.start) {
                    if let Some(e) = slot.peripheral.borrow_mut().as_any_mut()
                        .downcast_mut::<exti::Exti>() {
                        e.set_g4_layout(true);
                    }
                }
                if let Some(&(_, hp, lp)) = usb_irqs.iter().find(|&&(b, _, _)| b == slot.start) {
                    if let Some(u) = slot.peripheral.borrow_mut().as_any_mut()
                        .downcast_mut::<usb_wb::UsbWb>() {
                        u.set_irqs(hp, lp);
                    }
                }
                if let Some((fbase, off)) = fsmc_reg_off {
                    // The SVD-seat slot (start == FMC/FSMC base) always
                    // takes the flip. The 0x60000000 full-span fallback
                    // takes it too for non-wrapped bases (F303: regs at
                    // slot+0x40000400) — but for wrapped H7 bases it must
                    // keep the default (its data windows would otherwise
                    // translate into the register table).
                    if slot.start == fbase || (slot.start == 0x6000_0000 && off < 0x8000_0000) {
                        if let Some(f) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<fsmc::Fsmc>() {
                            f.set_reg_off(off);
                        }
                    }
                }
                if let Some(&(_, irq)) = tim8_irqs.iter().find(|&&(b, _)| b == slot.start) {
                    if let Some(t) = slot.peripheral.borrow_mut().as_any_mut()
                        .downcast_mut::<tim::Timer>() {
                        t.set_irq(irq);
                    }
                }
            }
        }

        // STM32L4 RCC/PWR layout detection (SVD-content based):
        // - RCC seats are WB-identical on L4 (APB1ENR1 @0x58 flips
        //   wb_layout above) but the ENR/RSTR bit maps carry L4-only
        //   enables (TIM3-7, SPI2/3, USART2/3, I2C2/3, LPUART1...) the
        //   WB masks drop. PLLSAI2CFGR is L4-unique (WB names only
        //   PLLSAI1CFGR; F7 calls it PLLSAICFGR) — set_l4_layout
        //   widens the WB-seat stores to verbatim + L4 CSR watchdog
        //   bits (see rcc.rs).
        // - PWR CR1+SR1 register names are L4-unique (F4 spells
        //   CR/CSR) — set_l4_layout reseats SR1@0x10/SCR@0x18 (pwr.rs).
        {
            fn svd_has_reg_l4(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            let mut rcc_l4_bases: Vec<u32> = Vec::new();
            let mut hsi48_l4_bases: Vec<u32> = Vec::new();
            let mut pwr_l4_bases: Vec<u32> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                // Small L4 parts (L432/L433/L442/L443, RM0394) carry only
                // PLLSAI1CFGR (no PLLSAI2) — the wide arm admits them
                // while SMPSCR (WB-unique) keeps WB55 maps out (they
                // take the WB flip above, never this one).
                if p.name == "RCC"
                    && (svd_has_reg_l4(resolved, "PLLSAI2CFGR")
                        || svd_has_reg_l4(resolved, "PLLSAI1CFGR"))
                    && svd_has_reg_l4(resolved, "APB1ENR1")
                    && !svd_has_reg_l4(resolved, "SMPSCR")
                {
                    rcc_l4_bases.push(p.base_address as u32);
                    // L432 carries CRRCR@0x98 (HSI48); L476 does not.
                    if svd_has_reg_l4(resolved, "CRRCR") {
                        hsi48_l4_bases.push(p.base_address as u32);
                    }
                }
                if p.name == "PWR" && svd_has_reg_l4(resolved, "CR1")
                    && svd_has_reg_l4(resolved, "SR1")
                {
                    pwr_l4_bases.push(p.base_address as u32);
                }
            }
            if !rcc_l4_bases.is_empty() || !pwr_l4_bases.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if rcc_l4_bases.contains(&slot.start) {
                        if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rcc::Rcc>()
                        {
                            r.set_l4_layout(true);
                        }
                    }
                    if hsi48_l4_bases.contains(&slot.start) {
                        if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rcc::Rcc>()
                        {
                            r.set_hsi48_layout(true);
                        }
                    }
                    if pwr_l4_bases.contains(&slot.start) {
                        if let Some(p) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<pwr::Pwr>()
                        {
                            p.set_l4_layout(true);
                        }
                    }
                }
            }
        }

        // STM32U5 PWR layout (SVD-content based): a PWR block defining
        // PWR_VOSR (and no SR1 — L552's bare-name block takes the L4
        // flip above) carries VOSR@0x0C with the VOSF ready bit; the
        // F4 default layout reads +0x0C as 0 and TF-M SystemInit's
        // VOSF poll never exits. See pwr.rs u5_layout.
        {
            fn has_reg_u5(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            let mut pwr_u5_bases: Vec<u32> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                if p.name == "PWR"
                    && has_reg_u5(resolved, "PWR_VOSR")
                    && !has_reg_u5(resolved, "SR1")
                {
                    pwr_u5_bases.push(p.base_address as u32);
                }
            }
            if !pwr_u5_bases.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if pwr_u5_bases.contains(&slot.start) {
                        if let Some(p) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<pwr::Pwr>()
                        {
                            p.set_u5_layout(true);
                        }
                    }
                }
            }
        }

        // STM32WB0 reseating (SVD-content based):
        // - PWRC defining CR1+SR1 -> WB0 PWR seats (SR2 SMPSRDY
        //   composed; see Pwr::set_wb0_layout). Without the claim +
        //   flip the block is a benign-0 hole and SystemInit's SMPSRDY
        //   poll never exits (probe-proven on NUCLEO_WB09KE).
        // - SYSTEM_CTRL JTAG_ID: WB06/WB07 SVDs carry SPI1/SPI2 and
        //   reset JTAG_ID to 0x0201E041 where WB05/WB09 read
        //   0x02028041 (both SVD resetValues, sourced).
        {
            fn svd_has_reg_wb0(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            let mut pwrc_wb0_bases: Vec<u32> = Vec::new();
            let mut sysctrl_bases: Vec<u32> = Vec::new();
            let mut has_spi1 = false;
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                if p.name == "PWRC" && svd_has_reg_wb0(resolved, "CR1")
                    && svd_has_reg_wb0(resolved, "SR1")
                {
                    pwrc_wb0_bases.push(p.base_address as u32);
                }
                if p.name == "SYSTEM_CTRL" {
                    sysctrl_bases.push(p.base_address as u32);
                }
                if p.name == "SPI1" {
                    has_spi1 = true;
                }
            }
            if !pwrc_wb0_bases.is_empty() || !sysctrl_bases.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if pwrc_wb0_bases.contains(&slot.start) {
                        if let Some(p) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<pwr::Pwr>()
                        {
                            p.set_wb0_layout(true);
                        }
                    }
                    if has_spi1 && sysctrl_bases.contains(&slot.start) {
                        if let Some(s) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<system_ctrl::SystemCtrl>()
                        {
                            s.set_jtag_id(0x0201_E041);
                        }
                    }
                }
            }
        }

        // DMA1/DMA2 F1-layout detection (SVD-content based): a DMA1
        // block defining CCR1+CNDTR1 uses the F1 channel register map
        // (ISR/IFCR + per-channel CCR/CNDTR/CPAR/CMAR, 0x14 stride)
        // instead of the F4 stream map — see Dma::set_f1_layout.
        // F4/F7 DMA1 blocks define no such registers. DMA2 flips by
        // content too (F303, below) and, on f1_family maps, by family:
        // the F103 superset SVD lists DMA2 with an empty register
        // block, but high-density F103 silicon carries a real
        // 5-channel DMA2 on the same channel map (Dma::f1_channels).
        //
        // IRQ seats ride along, parsed from each block's OWN SVD
        // interrupt list (channel numbers out of names like
        // DMA1_CH2_3 / DMA1_Channel4_5_6_7_DMAMUX_DMA2_Channel1_2_3_4_5;
        // parsing stops at the next controller token). F1/F3/G4/L4
        // seat per-channel (11.., 56..) but F0/G0 GROUP channels
        // onto vectors 9/10/11 (F0x0/G071 SVDs) — the F4 stream
        // formula pends 11..17 there and guest handlers on 9/10
        // never fire. The F0x2 SVD lists only DMA1_CH1=9; the
        // grouped fill (9,10,10,11…) keys off that stated CH1 seat.
        // G071 DMA2 states no interrupts of its own — its channels
        // ride the DMA1 block's shared vector-11 name segment.
        {
            fn svd_has_reg_dma(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            // Channel numbers a DMA interrupt name seats for `ctrl`:
            // tokens after the controller token, stopping at the next
            // DMA* token (DMAMUX / DMA2 segment boundaries).
            fn dma_seat_channels(name: &str, ctrl: &str) -> Vec<usize> {
                let toks: Vec<&str> = name.split('_').collect();
                let Some(start) = toks.iter().position(|t| *t == ctrl) else {
                    return Vec::new();
                };
                let mut out = Vec::new();
                for t in &toks[start + 1..] {
                    if t.starts_with("DMA") {
                        break;
                    }
                    let digits: String = t.chars()
                        .skip_while(|c| !c.is_ascii_digit()).collect();
                    if let Ok(n) = digits.parse::<usize>() {
                        if (1..=8).contains(&n) {
                            out.push(n);
                        }
                    }
                }
                out
            }
            fn dma_f1_seats(
                device: &svd_parser::svd::Device,
                p: &PeripheralInfo,
                ctrl: &str,
            ) -> Option<[i32; 8]> {
                let mut seats = [-1i32; 8];
                let mut any = false;
                for intr in &p.interrupt {
                    for ch in dma_seat_channels(&intr.name, ctrl) {
                        seats[ch - 1] = intr.value as i32;
                        any = true;
                    }
                }
                if !any && ctrl == "DMA2" {
                    // Shared-line listing on the sibling DMA1 block
                    // (G071 vector 11 names DMA2 channels 1-5).
                    for other in &device.peripherals {
                        let other = match other {
                            MaybeArray::Single(q) if q.name == "DMA1" => q,
                            _ => continue,
                        };
                        for intr in &other.interrupt {
                            for ch in dma_seat_channels(&intr.name, ctrl) {
                                seats[ch - 1] = intr.value as i32;
                                any = true;
                            }
                        }
                    }
                }
                if !any {
                    return None;
                }
                // Grouped-family fill (F0/G0: CH1=9 states the family;
                // the F0x2 SVD lists no CH2_3/CH4_5 entries).
                if seats[0] == 9 {
                    let grouped = [9, 10, 10, 11, 11, 11, 11, 11];
                    for i in 0..8 {
                        if seats[i] < 0 {
                            seats[i] = grouped[i];
                        }
                    }
                }
                // Sequential fill anchored on CH1 for any remaining
                // gap (per-channel families state every channel;
                // this only runs on partial lists).
                if seats[0] >= 0 {
                    for i in 0..8 {
                        if seats[i] < 0 {
                            seats[i] = seats[0] + i as i32;
                        }
                    }
                }
                Some(seats)
            }
            let mut dma_f1_bases: Vec<u32> = Vec::new();
            let mut dma_f1_seat_map: Vec<(u32, [i32; 8])> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                // DMA2 too: F303's DMA2 derives from DMA1 (CCR1 map);
                // F4 DMA2 defines stream registers, never CCR1.
                // "DMA" = STM32WB0's single controller (DMA_CCR1 map,
                // 8 channels — same F1 channel layout).
                if p.name != "DMA1" && p.name != "DMA2" && p.name != "DMA" {
                    continue;
                }
                // F103 DMA2: empty superset block (no CCR1 to detect),
                // but f1_family silicon has the 5-channel DMA2 — flip
                // by family (complements the content test below).
                if p.name == "DMA2" && f1_family {
                    dma_f1_bases.push(p.base_address as u32);
                    if let Some(s) = dma_f1_seats(&device, p, &p.name.clone()) {
                        dma_f1_seat_map.push((p.base_address as u32, s));
                    }
                    continue;
                }
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                // STM32G0 SVDs prefix DMA registers (DMA_CCR1/
                // DMA_CNDTR1) — same F1 channel map, accept both
                // spellings (F4/F7 stream blocks define neither).
                if (svd_has_reg_dma(resolved, "CCR1") && svd_has_reg_dma(resolved, "CNDTR1"))
                    || (svd_has_reg_dma(resolved, "DMA_CCR1")
                        && svd_has_reg_dma(resolved, "DMA_CNDTR1")) {
                    dma_f1_bases.push(p.base_address as u32);
                    // Seats from the block's own interrupt list (or
                    // its derived-from parent's, for derived blocks).
                    let seats = dma_f1_seats(&device, p, &p.name.clone())
                        .or_else(|| dma_f1_seats(&device, resolved, &p.name.clone()));
                    if let Some(s) = seats {
                        dma_f1_seat_map.push((p.base_address as u32, s));
                    }
                }
            }
            if !dma_f1_bases.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if dma_f1_bases.contains(&slot.start) {
                        if let Some(d) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<dma::Dma>()
                        {
                            d.set_f1_layout(true);
                            if let Some(&(_, seats)) = dma_f1_seat_map
                                .iter().find(|&&(b, _)| b == slot.start)
                            {
                                d.set_f1_seats(seats);
                            }
                        }
                    }
                }
            }
        }

        // CAN event-seat override (SVD-content based): parse each
        // CAN/CAN1/CAN2 block's own interrupt list into
        // [TX, RX0, RX1, SCE] seats (name suffixes; F103 states only
        // RX1/SCE — anchored fill derives the hidden bases). A block
        // stating NO interrupts rides a sibling CEC block's shared
        // CAN vector when one exists (F0x2: CEC_CAN=30 seats every
        // CAN event; the F303 plain-CAN block states 19-22 itself).
        {
            fn can_seat_of(name: &str) -> Option<usize> {
                if name.contains("RX0") {
                    Some(1)
                } else if name.contains("RX1") {
                    Some(2)
                } else if name.contains("SCE") {
                    Some(3)
                } else if name.contains("TX") {
                    Some(0)
                } else {
                    None
                }
            }
            // Shared CEC_CAN vector stated anywhere on the map.
            let cec_can_seat: Option<i32> = device.peripherals.iter()
                .filter_map(|p| match p {
                    MaybeArray::Single(p) if p.name.starts_with("CEC") => Some(p),
                    _ => None,
                })
                .flat_map(|p| p.interrupt.iter())
                .find(|i| i.name.contains("CAN"))
                .map(|i| i.value as i32);
            let mut can_seat_map: Vec<(u32, [i32; 4])> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    _ => continue,
                };
                if p.name != "CAN" && p.name != "CAN1" && p.name != "CAN2" {
                    continue;
                }
                let mut seats = [-1i32; 4];
                for intr in &p.interrupt {
                    if let Some(k) = can_seat_of(&intr.name) {
                        seats[k] = intr.value as i32;
                    }
                }
                if seats.iter().all(|&s| s < 0) {
                    if let Some(v) = cec_can_seat {
                        seats = [v; 4];
                    } else {
                        continue; // keep the name defaults
                    }
                } else if let Some(k) = seats.iter().position(|&s| s >= 0) {
                    // Anchored fill: one stated seat fixes the base.
                    let base = seats[k] - k as i32;
                    for i in 0..4 {
                        if seats[i] < 0 {
                            seats[i] = base + i as i32;
                        }
                    }
                }
                can_seat_map.push((p.base_address as u32, seats));
            }
            if !can_seat_map.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if let Some(&(_, seats)) = can_seat_map
                        .iter().find(|&&(b, _)| b == slot.start)
                    {
                        if let Some(c) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<can::Can>()
                        {
                            c.set_irq_seats(seats);
                        }
                    }
                }
            }
        }

        // STM32H7 reseating flips (SVD-content based) + new-family ADC
        // flip (family-wide: G4/F3/H7 share the ISR-seat ADC map):
        // - RCC: PLL1DIVR present (H7-unique register name; the shared
        //   PLLCFGR name exists on F7 too) -> Rcc::set_h7_layout.
        // - PWR: CPUCR present (H7-unique) -> Pwr::set_h7_layout. The
        //   L4 detector above (CR1+SR1) cannot fire here (H7: CSR1).
        // - EXTI: CPUIMR1 present -> Exti::set_h7_layout (WB uses the
        //   C1IMR1 name — distinct).
        // - Flash: "Flash" block at the H7 base 0x52002000 ->
        //   Flash::set_h7_layout; at the WB55 base 0x58004000 ->
        //   Flash::set_wb_layout.
        // - ADC1-4: ISR register present (F4 blocks name SR) ->
        //   Adc::set_new_layout; the block's first interrupt overrides
        //   the name IRQ default (H7 ADC3 = 127 vs 47 elsewhere).
        {
            fn h7_has_reg(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            let mut rcc_bases: Vec<u32> = Vec::new();
            let mut pwr_bases: Vec<u32> = Vec::new();
            let mut exti_bases: Vec<u32> = Vec::new();
            let mut flash_bases: Vec<u32> = Vec::new();
            let mut flash_wb_bases: Vec<u32> = Vec::new();
            let mut flash_u5_bases: Vec<u32> = Vec::new();
            let mut adc_flips: Vec<(u32, Option<i32>)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                match p.name.as_str() {
                    "RCC" if h7_has_reg(resolved, "PLL1DIVR") => {
                        rcc_bases.push(p.base_address as u32);
                    }
                    // H750's ST SVD prefixes PWR registers (PWR_CPUCR)
                    // where H742/H743 spell them bare (CPUCR) — accept
                    // both, or the H7 PWR reseat silently never fires
                    // on H750 (WeAct Arduino ExitRun0Mode spun polling
                    // ACTVOSRDY through the F4-layout PWR, 2026-12-14).
                    "PWR" if h7_has_reg(resolved, "CPUCR")
                        || h7_has_reg(resolved, "PWR_CPUCR") => {
                        pwr_bases.push(p.base_address as u32);
                    }
                    "EXTI" if h7_has_reg(resolved, "CPUIMR1") => {
                        exti_bases.push(p.base_address as u32);
                    }
                    "Flash" if p.base_address as u32 == 0x5200_2000 => {
                        flash_bases.push(p.base_address as u32);
                    }
                    "Flash" if p.base_address as u32 == 0x5800_4000 => {
                        flash_wb_bases.push(p.base_address as u32);
                    }
                    // STM32U5 FLASH (FLASH_OPTR + FLASH_SECWM1R1 are
                    // U5-unique spellings; L5 bare names and H5's
                    // FLASH_OPTR-less block miss both arms).
                    "FLASH" if h7_has_reg(resolved, "FLASH_OPTR")
                        && h7_has_reg(resolved, "FLASH_SECWM1R1") => {
                        flash_u5_bases.push(p.base_address as u32);
                    }
                    // "ADC" = STM32F0/G0 single block (G0 spells the
                    // register ADC_ISR; F4 blocks name SR, so neither
                    // spelling can fire on an F4 map).
                    "ADC1" | "ADC2" | "ADC3" | "ADC4" | "ADC"
                        if h7_has_reg(resolved, "ISR") || h7_has_reg(resolved, "ADC_ISR") => {
                        let irq = p.interrupt.first().map(|i| i.value as i32);
                        adc_flips.push((p.base_address as u32, irq));
                    }
                    _ => {}
                }
            }
            if !rcc_bases.is_empty() || !pwr_bases.is_empty() || !exti_bases.is_empty()
                || !flash_bases.is_empty() || !flash_wb_bases.is_empty()
                || !flash_u5_bases.is_empty() || !adc_flips.is_empty()
            {
                for slot in &mut peripherals.peripherals {
                    if rcc_bases.contains(&slot.start) {
                        if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rcc::Rcc>()
                        {
                            r.set_h7_layout(true);
                        }
                    }
                    if pwr_bases.contains(&slot.start) {
                        if let Some(p) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<pwr::Pwr>()
                        {
                            p.set_h7_layout(true);
                        }
                    }
                    if exti_bases.contains(&slot.start) {
                        if let Some(e) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<exti::Exti>()
                        {
                            e.set_h7_layout(true);
                        }
                    }
                    if flash_bases.contains(&slot.start) {
                        if let Some(f) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<flash::Flash>()
                        {
                            f.set_h7_layout(true);
                        }
                    }
                    if flash_wb_bases.contains(&slot.start) {
                        if let Some(f) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<flash::Flash>()
                        {
                            f.set_wb_layout(true);
                        }
                    }
                    if flash_u5_bases.contains(&slot.start) {
                        if let Some(f) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<flash::Flash>()
                        {
                            f.set_u5_layout(true);
                        }
                    }
                    for (base, irq) in &adc_flips {
                        if slot.start == *base {
                            if let Some(a) = slot.peripheral.borrow_mut().as_any_mut()
                                .downcast_mut::<adc::Adc>()
                            {
                                a.set_new_layout(true);
                                if let Some(irq) = irq {
                                    a.set_irq(*irq);
                                }
                            }
                        }
                    }
                }
            }
        }

        // FLASH F1-layout detection (SVD-content based): a FLASH
        // block defining AR+WRPR and no OPTCR uses the F1 page-erase
        // seat map (CR LOCK7/STRT6/PER2/MER1/OPG0, AR@0x14, OBR@0x1C,
        // WRPR@0x20; SR BSY0/PGERR1/WRPRTERR4/EOP5) instead of the F4
        // sector map — see Flash::set_f1_layout. F4/F7 FLASH blocks
        // define OPTCR/OPTCR1 and no AR/WRPR.
        {
            fn svd_has_reg_flash(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            let mut flash_f1_bases: Vec<u32> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name != "FLASH" {
                    continue;
                }
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                if svd_has_reg_flash(resolved, "AR") && svd_has_reg_flash(resolved, "WRPR")
                    && !svd_has_reg_flash(resolved, "OPTCR")
                {
                    flash_f1_bases.push(p.base_address as u32);
                }
            }
            if !flash_f1_bases.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if flash_f1_bases.contains(&slot.start) {
                        if let Some(f) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<flash::Flash>()
                        {
                            f.set_f1_layout(true);
                        }
                    }
                }
            }
        }

        // G474-family seat flips (SVD-content based, WB-seat pattern):
        // - FLASH defining FLASH_PDKEYR -> G4 seat map (PDKEYR@4/KEYR@8/
        //   OPTKEYR@C/SR@0x10/CR@0x14/OPTR@0x20). See Flash::set_g4_layout.
        // - PWR defining PWR_CR1+PWR_SR1 -> G4 map (CR1/SR1/SCR).
        //   See Pwr::set_g4_layout.
        // - ADCn defining ISR@0x00+CFGR@0x0C -> new-family map; the
        //   slot's SVD interrupt value overrides the name-default IRQ
        //   (G474 ADC5=62 differs from every F4 default). Common blocks
        //   (ADC12_Common/ADC345_Common) flip with them.
        // - USB_FS_device: HP/LP IRQ lines come from the SVD's own
        //   interrupt values (G474 seats 19/20 match the UsbWb defaults;
        //   the override keeps future maps honest).
        {
            fn svd_has_reg_g4(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            let mut flash_bases: Vec<u32> = Vec::new();
            let mut pwr_bases: Vec<u32> = Vec::new();
            let mut adc_flips: Vec<(u32, i32)> = Vec::new();
            let mut adc_common_bases: Vec<u32> = Vec::new();
            let mut usb_irqs: Vec<(u32, i32, i32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                let base = p.base_address as u32;
                if p.name == "FLASH" && svd_has_reg_g4(resolved, "FLASH_PDKEYR") {
                    flash_bases.push(base);
                }
                if p.name == "PWR" && svd_has_reg_g4(resolved, "PWR_CR1") && svd_has_reg_g4(resolved, "PWR_SR1") {
                    pwr_bases.push(base);
                }
                if (p.name.starts_with("ADC") && p.name.len() == 4 && svd_has_reg_g4(resolved, "ISR") && svd_has_reg_g4(resolved, "CFGR")) {
                    let irq = p.interrupt.first().map(|i| i.value as i32).unwrap_or(18);
                    adc_flips.push((base, irq));
                }
                if p.name == "ADC12_Common" || p.name == "ADC345_Common" {
                    adc_common_bases.push(base);
                }
                if p.name == "USB_FS_device" || p.name == "USB_FS" || p.name == "USB" {
                    let mut hp = None;
                    let mut lp = None;
                    let mut single = None;
                    for int in &p.interrupt {
                        if int.name.contains("HP") { hp = Some(int.value as i32); }
                        else if int.name.contains("LP") { lp = Some(int.value as i32); }
                        else { single = Some(int.value as i32); }
                    }
                    if let (Some(hp), Some(lp)) = (hp, lp) {
                        usb_irqs.push((base, hp, lp));
                    } else if hp.is_none() && lp.is_none() {
                        // Single-IRQ silicon (F0 "USB"=31, F1/F3-class):
                        // HP and LP events pend the ONE vector.
                        if let Some(v) = single {
                            usb_irqs.push((base, v, v));
                        }
                    }
                }
            }
            if !flash_bases.is_empty() || !pwr_bases.is_empty() || !adc_flips.is_empty()
                || !usb_irqs.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if flash_bases.contains(&slot.start) {
                        if let Some(f) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<flash::Flash>() {
                            f.set_g4_layout(true);
                        }
                    }
                    if pwr_bases.contains(&slot.start) {
                        if let Some(pw) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<pwr::Pwr>() {
                            pw.set_g4_layout(true);
                        }
                    }
                    for (base, irq) in &adc_flips {
                        if slot.start == *base {
                            if let Some(a) = slot.peripheral.borrow_mut().as_any_mut()
                                .downcast_mut::<adc::Adc>() {
                                a.set_new_layout(true);
                                a.set_irq(*irq);
                            }
                        }
                    }
                    for (base, hp, lp) in &usb_irqs {
                        if slot.start == *base {
                            if let Some(u) = slot.peripheral.borrow_mut().as_any_mut()
                                .downcast_mut::<usb_wb::UsbWb>() {
                                u.set_irqs(*hp, *lp);
                            }
                        }
                    }
                }
            }
        }



        // STM32L4 FLASH/ADC layout detection (SVD-content based,
        // sibling of the RCC/PWR hook above):
        // - FLASH defining PDKEYR speaks the L4 seat map + page
        //   erase (flash.rs set_l4_layout).
        // - An ADC block defining ISR+CFGR speaks the L4
        //   new-family map (adc.rs set_l4_layout); the common block
        //   at ADC1-base+0x300 (CDR@0xC seats) flips with it.
        // - A VREFBUF / SYSCFG_VREFBUF peripheral enables the
        //   SYSCFG-window VREFBUF regs at +0x30/+0x34 (syscfg.rs).
        // - "AES" (L4) flips with the AES1/AES2 hook above: its SVD
        //   seats are the WB map verbatim (cryp.rs audit).
        {
            fn svd_has_reg_l4b(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            let mut flash_l4_bases: Vec<u32> = Vec::new();
            let mut adc_l4_bases: Vec<u32> = Vec::new();
            let mut common_bases: Vec<u32> = Vec::new();
            let mut has_vrefbuf = false;
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                match p.name.as_str() {
                    "FLASH" if svd_has_reg_l4b(resolved, "PDKEYR") => {
                        flash_l4_bases.push(p.base_address as u32);
                    }
                    "ADC1" | "ADC2" | "ADC3"
                        if svd_has_reg_l4b(resolved, "ISR") && svd_has_reg_l4b(resolved, "CFGR") => {
                        adc_l4_bases.push(p.base_address as u32);
                    }
                    "ADC_Common" | "C_ADC" => {
                        common_bases.push(p.base_address as u32);
                    }
                    "VREFBUF" | "SYSCFG_VREFBUF" => {
                        has_vrefbuf = true;
                    }
                    _ => {}
                }
            }
            if has_vrefbuf {
                peripherals.syscfg.borrow_mut().set_vrefbuf(true);
            }
            if !flash_l4_bases.is_empty() || !adc_l4_bases.is_empty() {
                let adc1_base = adc_l4_bases.iter().min().copied();
                for slot in &mut peripherals.peripherals {
                    if flash_l4_bases.contains(&slot.start) {
                        if let Some(f) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<flash::Flash>()
                        {
                            f.set_l4_layout(true);
                        }
                    }
                    if adc_l4_bases.contains(&slot.start) {
                        if let Some(a) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<adc::Adc>()
                        {
                            a.set_new_layout(true);
                        }
                    }
                    if let Some(b0) = adc1_base {
                        if slot.start == b0 + 0x300 && common_bases.contains(&slot.start) {
                            if let Some(c) = slot.peripheral.borrow_mut().as_any_mut()
                                .downcast_mut::<adc::AdcCommon>()
                            {
                                c.set_new_layout(true);
                            }
                        }
                    }
                }
            }
        }

        // DMA1 F1-layout detection (SVD-content based): a DMA1 block
        // defining CCR1+CNDTR1 uses the F1 channel register map
        // (ISR/IFCR + per-channel CCR/CNDTR/CPAR/CMAR, 0x14 stride)
        // instead of the F4 stream map — see Dma::set_f1_layout.
        // F4/F7 DMA1 blocks define no such registers.
        {
            fn svd_has_reg_dma(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            let mut dma_f1_bases: Vec<u32> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name != "DMA1" {
                    continue;
                }
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                // STM32G0 SVDs prefix DMA registers (DMA_CCR1/
                // DMA_CNDTR1) — same F1 channel map, accept both
                // spellings (F4/F7 stream blocks define neither).
                if (svd_has_reg_dma(resolved, "CCR1") && svd_has_reg_dma(resolved, "CNDTR1"))
                    || (svd_has_reg_dma(resolved, "DMA_CCR1")
                        && svd_has_reg_dma(resolved, "DMA_CNDTR1")) {
                    dma_f1_bases.push(p.base_address as u32);
                }
            }
            if !dma_f1_bases.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if dma_f1_bases.contains(&slot.start) {
                        if let Some(d) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<dma::Dma>()
                        {
                            d.set_f1_layout(true);
                        }
                    }
                }
            }
        }


        peripherals.wire_spi_flash_cs_callbacks();
        peripherals.finish_registration();
        peripherals
    }

    fn wire_spi_flash_cs_callbacks(&mut self) {
        // Wire SPI-flash CS pins to GPIO write callbacks so deassert edges
        // (which commit flash transactions) are observed immediately.
        let mut gpio = self.gpio.borrow_mut();
        for slot in &mut self.peripherals {
            let mut p = slot.peripheral.borrow_mut();
            let any = p.as_any_mut();
            if let Some(spi) = any.downcast_mut::<spi::Spi>() {
                spi.register_cs_callbacks(&mut *gpio);
            }
        }
        drop(gpio);
    }

    pub fn new_wasm(gpio: GpioPorts, ext_devices: &ExtDevices) -> Self {
        // MCO pin mirrors (PA8/PC9) — see from_svd.
        let mut gpio = gpio;
        gpio.add_read_callback(gpio::Pin::new(0, 8), |_| crate::system::mco1_pin_level());
        gpio.add_read_callback(gpio::Pin::new(2, 9), |_| crate::system::mco2_pin_level());

        let mut peripherals = Peripherals {
            peripherals: Vec::new(),
            nvic: RefCell::new(nvic::Nvic::default()),
            nvic2: RefCell::new(nvic::Nvic::default()),
            scb: RefCell::new(scb::Scb::default()),
            scb2: RefCell::new(scb::Scb::for_core2()),
            systick: RefCell::new(SysTick::default()),
            systick2: RefCell::new(SysTick::for_core2()),
            gpio: RefCell::new(gpio),
            syscfg: RefCell::new(syscfg::Syscfg::default()),
            syscfg_base: SYSCFG_BASE,
            f1_family: false,
            bitband: true,
            sec_window: false,
        };

        // STM32F407 peripheral base addresses (sorted)
        let regs: Vec<(u32, &str)> = vec![
            (0x4000_0000, "TIM2"),  (0x4000_0400, "TIM3"),  (0x4000_0800, "TIM4"),
            (0x4000_0C00, "TIM5"),  (0x4000_1000, "TIM6"),  (0x4000_1400, "TIM7"),
            (0x4000_1800, "TIM12"), (0x4000_1C00, "TIM13"), (0x4000_2000, "TIM14"),
            // LPTIM1 at its F746 base (0x40002400) — a free gap on the
            // F4 map. The WB55 base (0x40007C00) aliases F4 UART8 here,
            // so WB LPTIM1 is from_svd-only (as are TIM16/TIM17, whose
            // WB bases 0x40014400/0x40014800 alias F4 TIM10/TIM11).
            (0x4000_2400, "LPTIM1"),
            (0x4000_2800, "RTC"),  (0x4000_2C00, "WWDG"),  (0x4000_3000, "IWDG"),
            (0x4000_3400, "I2S2ext"), (0x4000_3800, "SPI2"),  (0x4000_3C00, "SPI3"),
            (0x4000_4000, "I2S3ext"),
            (0x4000_4400, "USART2"), (0x4000_4800, "USART3"),
            (0x4000_4C00, "UART4"),  (0x4000_5000, "UART5"),
            (0x4000_5400, "I2C1"), (0x4000_5800, "I2C2"), (0x4000_5C00, "I2C3"),
            (0x4000_6000, "DMA1"),
            (0x4000_6400, "CAN1"), (0x4000_6800, "CAN2"), (0x4000_6C00, "CEC"),
            (0x4000_7000, "PWR"),  (0x4000_7400, "DAC"),  (0x4000_7800, "UART7"),
            (0x4000_7C00, "UART8"),
            // WB55 blocks at F4-map gaps (harmless there; from_svd
            // seats them at the same bases on WB maps): LPUART1
            // @0x40008000, LPTIM2 @0x40009400, COMP @0x40010200.
            (0x4000_8000, "LPUART1"), (0x4000_8800, "SWPMI1"), (0x4000_9400, "LPTIM2"),
            // TIM1 @0x40010000 (was missing from the minimal map — TIM1
            // firmware on the no-SVD path read benign-0; CAN precedent).
            (0x4001_0000, "TIM1"), (0x4001_0200, "COMP"),
            (0x4001_1000, "USART1"), (0x4001_1400, "USART6"), (0x4001_1C00, "FIREWALL"),
            (0x4001_2000, "ADC1"), (0x4001_2100, "ADC2"), (0x4001_2200, "ADC3"),
            (0x4001_2300, "ADC_Common"),
            (0x4001_2C00, "TIM8"),  (0x4001_3000, "SPI1"),
            (0x4001_3400, "SPI4"),  (0x4001_4000, "TIM9"),  (0x4001_4400, "TIM10"),
            (0x4001_4800, "TIM11"), (0x4001_5000, "SPI5"), (0x4001_5400, "SPI6"),
            (0x4001_5800, "SAI1"),  (0x4001_5C00, "SAI2"),  (0x4001_6000, "DFSDM1"),  (0x4001_6800, "LTDC"),
            (0x4002_0000, "GPIOA"), (0x4002_0400, "GPIOB"), (0x4002_0800, "GPIOC"),
            (0x4002_0C00, "GPIOD"), (0x4002_1000, "GPIOE"), (0x4002_1400, "GPIOF"),
            (0x4002_1800, "GPIOG"), (0x4002_1C00, "GPIOH"), (0x4002_2000, "GPIOI"),
            (0x4002_3000, "CRC"),  (0x4002_3800, "RCC"),  (0x4002_3C00, "FLASH"),
            // WB55 TSC @0x40024000: a free gap on the F4 map (FLASH
            // above caps at 0x400, so this entry is collision-free).
            (0x4002_4000, "TSC"),
            (0x4002_6400, "DMA2"),
            (0x4002_8000, "Ethernet_MAC"),
            (0x4002_8100, "Ethernet_MMC"),
            (0x4002_8700, "Ethernet_PTP"),
            (0x4002_9000, "Ethernet_DMA"),
            (0x5005_0000, "DCMI"),
            // RNG real base is 0x5006_0800 (SVD) — the old 0x4002_5800
            // entry in the AHB1 run was wrong (no-svd path only;
            // from_svd registers it by SVD name at the right base).
            // AES1 (WB55 @0x50060000) claims via the Cryp name alias
            // (offset shift documented at Cryp::new); gap before RNG.
            (0x5006_0000, "AES1"),
            (0x5006_0800, "RNG"),
            // IPCC (STM32WB55 @0x58000C00, SVD claim in from_svd): also
            // present on the no-SVD map so WB firmware poking it works
            // unmapped-map probes; harmless on F4 maps (no silicon there).
            (0x5800_0C00, "IPCC"),
            // HSEM @0x58001400 + AES2 @0x58001800 (WB55, same deal).
            (0x5800_1400, "HSEM"), (0x5800_1800, "AES2"),
            // QUADSPI is not in the F407 SVD (the F4 family lacks it), but we
            // model it anyway at its conventional base for completeness.
            (0xA000_1000, "QUADSPI"),
            // DWT cycle counter (not in the SVD either): explicit slot sized
            // to end before SysTick (the map asserts on overlaps).
            (0xE000_1000, "DWT"),
            (0xE000_E000, "NVIC"), (0xE000_E010, "SysTick"), (0xE000_ED00, "SCB"),
            (0xE000_ED90, "MPU"),
            // DEMCR lives in its own 4-byte slot: the SCB slots end before
            // EDFC and a wider claim would overlap MPU/FPU (assert-guarded).
            // STIR follows for the same reason (it sizes DEMCR to 4 bytes;
            // second explicit push below would double-cover it).
            (0xE000_EDFC, "DEMCR"),
            (0xE000_EF00, "STIR"),
            (0xE000_EF34, "FPU"),
            (0xE000_EF50, "SCB_Cache"),
            (0xE004_2000, "DBGMCU"),
        ];

        for (i, &(base, name)) in regs.iter().enumerate() {
            let size = regs.get(i + 1)
                .map(|&(next, _)| (next - base).min(0x400))
                .unwrap_or(0x100);
            let (start, end) = (base, base + size);

            let p: Option<Box<dyn Peripheral>> = None
                .or_else(|| nvic::NvicWrapper::new(name))
                .or_else(|| SysTick::new(name))
                .or_else(|| Scb::new(name))
                .or_else(|| Gpio::new(name))
                .or_else(|| Usart::new(name, ext_devices))
                .or_else(|| Rcc::new(name))
                .or_else(|| Flash::new(name))
                .or_else(|| Pwr::new(name))
                .or_else(|| Wwdg::new(name))
                .or_else(|| Iwdg::new(name))
                .or_else(|| Rtc::new(name))
                .or_else(|| Crc::new(name))
                .or_else(|| Rng::new(name))
                .or_else(|| Dac::new(name))
                .or_else(|| I2c::new(name, ext_devices))
                .or_else(|| Dma::new(name))
                .or_else(|| Spi::new(name, ext_devices))
                .or_else(|| Timer::new(name))
                .or_else(|| Adc::new(name))
                .or_else(|| adc::AdcCommon::new(name))
                .or_else(|| Can::new(name))
                .or_else(|| Sdio::new(name))
                .or_else(|| Dcmi::new(name))
                .or_else(|| Fsmc::new(name, ext_devices))
                .or_else(|| I2s::new(name))
                .or_else(|| Sai::new(name))
                .or_else(|| Cec::new(name))
                .or_else(|| SpdifRx::new(name))
                .or_else(|| Ltdc::new(name))
                .or_else(|| Exti::new(name))
                .or_else(|| Syscfg::new(name))
                .or_else(|| Cryp::new(name))
                .or_else(|| Hash::new(name))
                .or_else(|| Dbgmcu::new(name))
                .or_else(|| EthernetMac::new(name))
                .or_else(|| Qspi::new(name))
                .or_else(|| Octospi::new(name))
                .or_else(|| crate::peripherals::octospi::OctospiMgr::new(name))
                .or_else(|| Jpeg::new(name))
                .or_else(|| Mpu::new(name))
                .or_else(|| Fpu::new(name))
                .or_else(|| Dwt::new(name))
                .or_else(|| Demcr::new(name))
                .or_else(|| Stir::new(name))
                .or_else(|| Ipcc::new(name))
                .or_else(|| Hsem::new(name))
                .or_else(|| Comp::new(name))
                .or_else(|| CompH7::new(name))
                .or_else(|| Lptim::new(name))
                .or_else(|| Pka::new(name))
                .or_else(|| Lcd::new(name))
                .or_else(|| Tsc::new(name))
                .or_else(|| Crs::new(name))
                .or_else(|| Swpmi::new(name))
                .or_else(|| Dfsdm::new(name))
                .or_else(|| Firewall::new(name))
            ;

            if let Some(p) = p {
                peripherals.peripherals.push(PeripheralSlot { start, end, peripheral: RefCell::new(p) });
            }
        }

        // FSMC has a huge range (0x6000_0000-0xA000_1000), register separately
        if let Some(p) = Fsmc::new("FSMC", ext_devices) {
            peripherals.peripherals.push(PeripheralSlot { start: 0x6000_0000, end: 0xA000_1000, peripheral: RefCell::new(p) });
        }

        // UTIMER (STM32N6 @0x48000000..0x4800D000) on the minimal map:
        // free span here (nothing in the table above reaches it —
        // assert-guarded like the QSPI entry). from_svd claims it the
        // same way whenever the SVD leaves the span free.
        if !peripherals.peripherals.iter().any(|p| p.start < utimer::UTIMER_END && utimer::UTIMER_BASE < p.end) {
            if let Some(p) = Utimer::new("UTIMER") {
                peripherals.peripherals.push(PeripheralSlot { start: utimer::UTIMER_BASE, end: utimer::UTIMER_END, peripheral: RefCell::new(p) });
            }
        }

        // ITM stimulus console: STIM block + TER/TPR/TCR in one slot
        // (nothing else lives in 0xE0000000-0xE0000F00 on either map).
        // (STIR needs no explicit push here: the regs table above already
        // sizes it via the DEMCR->STIR->FPU adjacency.)
        if let Some(p) = Itm::new("ITM") {
            peripherals.peripherals.push(PeripheralSlot { start: 0xE000_0000, end: 0xE000_0F00, peripheral: RefCell::new(p) });
        }
        // USB OTG FS device block (regs + EP0-3 FIFO strides to 0x50005000;
        // no neighbor anywhere near it on either map). HS-in-FS below.
        if let Some(p) = UsbFs::new("USB_OTG_FS") {
            peripherals.peripherals.push(PeripheralSlot { start: 0x5000_0000, end: 0x5000_5000, peripheral: RefCell::new(p) });
        }
        // USB OTG HS in FS mode (SVD OTG_HS_GLOBAL @0x40040000, IRQ 77):
        // same device core as FS (own window + IRQ line). The SVD's
        // OTG_HS_* sub-entries stay dropped like the FS ones.
        // NOTE: no MHU slot on the minimal map — the STM32N6 MHU frames
        // (0x40040000..0x400A0000) overlap this window, and the minimal
        // map's HS seat is pinned by the usb HS tests; from_svd claims
        // MHU instead when the SVD describes it (see there).
        if let Some(p) = UsbFs::new("USB_OTG_HS") {
            peripherals.peripherals.push(PeripheralSlot {
                start: crate::peripherals::usb::USB_HS_BASE,
                end: crate::peripherals::usb::USB_HS_BASE + 0x5000,
                peripheral: RefCell::new(p),
            });
        }
        // WB55 USB device block (F1-style @0x40006800; regs + PMA window
        // to +0x400). Address-shared with F4 CAN2, so the fallthrough is
        // guarded like QSPI/FSMC: on the F4 map CAN2 owns the slot and
        // this stays unregistered; from_svd claims it via the SVD "USB"
        // name on WB maps (WB SVD has no CAN2).
        if !peripherals.peripherals.iter().any(|p| p.start == crate::peripherals::usb_wb::USB_WB_BASE) {
        if let Some(p) = UsbWb::new("USB") {
            peripherals.peripherals.push(PeripheralSlot {
                start: crate::peripherals::usb_wb::USB_WB_BASE,
                end: crate::peripherals::usb_wb::USB_WB_BASE + 0x400,
                peripheral: RefCell::new(p),
            });
        }
        }

        // Wire SPI-flash CS pins to GPIO write callbacks so deassert edges
        // (which commit flash transactions) are observed immediately.
                // PKA (WB55 @0x58002000): explicit 0x2000 slot — the regs-table
        // sizing above caps at 0x400, which would cut off the RAM window
        // at +0x400. No neighbor anywhere near it on either map.
        if let Some(p) = Pka::new("PKA") {
            peripherals.peripherals.push(PeripheralSlot {
                start: 0x5800_2000,
                end: 0x5800_2000 + 0x2000,
                peripheral: RefCell::new(p),
            });
        }

                // WB55 LCD (@0x40002400) and CRS (@0x40006000): both bases are
        // owned on this F4-oriented map (LPTIM1 at its F746 base and
        // DMA1), so — like WB USB above and WB LPTIM1 in the table —
        // they register here only if the base ever comes up empty;
        // from_svd claims them by SVD name on WB maps. Slots sized
        // through the last register (LCD RAM[15] ends at +0x54;
        // CRS ends at +0x10).
        if !peripherals.peripherals.iter().any(|p| p.start == crate::peripherals::lcd::LCD_BASE) {
            if let Some(p) = Lcd::new("LCD") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: crate::peripherals::lcd::LCD_BASE,
                    end: crate::peripherals::lcd::LCD_BASE + 0x54,
                    peripheral: RefCell::new(p),
                });
            }
        }
        if !peripherals.peripherals.iter().any(|p| p.start == crate::peripherals::crs::CRS_BASE) {
            if let Some(p) = Crs::new("CRS") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: crate::peripherals::crs::CRS_BASE,
                    end: crate::peripherals::crs::CRS_BASE + 0x10,
                    peripheral: RefCell::new(p),
                });
            }
        }

                // JPEG codec (H7 @0x52003000): explicit 0x800 slot (through the
        // HUFFENC_DC1 memory) — the regs-table sizing caps at 0x400.
        // No neighbor anywhere near it on either map; guarded anyway.
        if !peripherals.peripherals.iter().any(|p| p.start <= 0x5200_3000 && 0x5200_3000 < p.end) {
            if let Some(p) = Jpeg::new("JPEG") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: 0x5200_3000,
                    end: 0x5200_3000 + 0x800,
                    peripheral: RefCell::new(p),
                });
            }
        }

                // H7 DMA-family blocks (MDMA/BDMA/DMAMUX1/DMAMUX2/SDMMC2/OPAMP/
        // VREFBUF): explicit guarded slots on the no-SVD map at their
        // H743 bases (harmless on F4 maps — every base is a free gap
        // there; from_svd claims them by SVD name on H7 maps). MDMA
        // sized +0x440 (regs end +0x438, past the 0x400 table cap);
        // BDMA +0x400 would touch DMAMUX2's base exactly, so +0xA8
        // through its last register suffices and stays disjoint.
        for (start, end, p) in [
            (0x5200_0000u32, 0x5200_0440u32, Mdma::new("MDMA")),
            (0x5802_5400, 0x5802_5400 + 0xA8, Bdma::new("BDMA")),
            (0x4002_0800, 0x4002_0800 + 0x150, Dmamux::new("DMAMUX1")),
            (0x5802_5800, 0x5802_5800 + 0x150, Dmamux::new("DMAMUX2")),
            (0x4802_2400, 0x4802_2400 + 0x400, Sdio::new("SDMMC2")),
            (0x4000_9000, 0x4000_9000 + 0x1C, Opamp::new("OPAMP")),
            (0x5800_3C00, 0x5800_3C00 + 0x08, Vrefbuf::new("VREFBUF")),
        ] {
            if !peripherals.peripherals.iter().any(|s| s.start < end && start < s.end) {
                if let Some(p) = p {
                    peripherals.peripherals.push(PeripheralSlot {
                        start, end, peripheral: RefCell::new(p),
                    });
                }
            }
        }

                // WB55 LCD (@0x40002400) and CRS (@0x40006000): both bases are
        // owned on this F4-oriented map (LPTIM1 at its F746 base and
        // DMA1), so — like WB USB above and WB LPTIM1 in the table —
        // they register here only if the base ever comes up empty;
        // from_svd claims them by SVD name on WB maps. Slots sized
        // through the last register (LCD RAM[15] ends at +0x54;
        // CRS ends at +0x10).
        if !peripherals.peripherals.iter().any(|p| p.start == crate::peripherals::lcd::LCD_BASE) {
            if let Some(p) = Lcd::new("LCD") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: crate::peripherals::lcd::LCD_BASE,
                    end: crate::peripherals::lcd::LCD_BASE + 0x54,
                    peripheral: RefCell::new(p),
                });
            }
        }
        if !peripherals.peripherals.iter().any(|p| p.start == crate::peripherals::crs::CRS_BASE) {
            if let Some(p) = Crs::new("CRS") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: crate::peripherals::crs::CRS_BASE,
                    end: crate::peripherals::crs::CRS_BASE + 0x10,
                    peripheral: RefCell::new(p),
                });
            }
        }


        peripherals.wire_spi_flash_cs_callbacks();

        peripherals.finish_registration();
        peripherals
    }

    pub fn register_software_spi(&self, name: &str, cs: Option<String>, clk: &str, miso: &str, mosi: &str, ext_devices: &ExtDevices) {
        let config = SoftwareSpiConfig {
            name: name.to_string(),
            cs,
            clk: clk.to_string(),
            miso: miso.to_string(),
            mosi: mosi.to_string(),
        };
        SoftwareSpi::register(config, &mut self.gpio.borrow_mut(), ext_devices);
    }

    /// Register core ARM system slots (SysTick/SCB/MPU/FPU) whose bases
    /// came up empty — for SVDs that omit the system block entirely (Keil
    /// DFP family files). Skips any base an SVD entry already claims, so
    /// fully-described maps (F407 vendor SVD) are untouched. Windows mirror new_wasm.
    fn ensure_core_system_slots(&mut self) {
        let want: [(u32, u32, &str); 5] = [
            (0xE000_E010, 0xE000_E020, "SysTick"),
            (0xE000_ED00, 0xE000_ED90, "SCB"),
            (0xE000_ED90, 0xE000_EDFC, "MPU"),
            (0xE000_EF34, 0xE000_EF50, "FPU"),
            // SCB cache-maintenance window (ICIALLU..BPIALL, EF50..EF7C):
            // separate slot (SCB ends ED90, MPU/FPU sit between).
            (0xE000_EF50, 0xE000_EF80, "SCB_Cache"),
        ];
        for (start, end, name) in want {
            // F1 maps carry no MPU silicon (see the from_svd pre-scan):
            // an SVD that omits the block must not resurrect it here.
            if name == "MPU" && self.f1_family {
                continue;
            }
            if self.peripherals.iter().any(|p| p.start == start) {
                continue;
            }
            let peri: Option<Box<dyn Peripheral>> = match name {
                "SysTick" => SysTick::new(name),
                "SCB" => Scb::new(name),
                "SCB_Cache" => Scb::new(name),
                "MPU" => Mpu::new(name),
                "FPU" => Fpu::new(name),
                _ => None,
            };
            if let Some(p) = peri {
                self.peripherals.push(PeripheralSlot {
                    start,
                    end,
                    peripheral: RefCell::new(p),
                });
            }
        }
    }

    fn finish_registration(&mut self) {
        self.peripherals.sort_by_key(|p| p.start);
        let a = self.peripherals.iter();
        let mut b = self.peripherals.iter();
        b.next();
        for (p1, p2) in a.zip(b) {
            assert!(p1.end <= p2.start, "Overlap: 0x{:08x}-0x{:08x} vs 0x{:08x}-0x{:08x}",
                p1.start, p1.end, p2.start, p2.end);
        }
    }

    fn get_peripheral<T>(slots: &[PeripheralSlot<T>], addr: u32) -> Option<&PeripheralSlot<T>> {
        let index = slots.binary_search_by_key(&addr, |p| p.start)
            .map_or_else(|e| e.checked_sub(1), |v| Some(v));
        index.map(|i| slots.get(i).filter(|p| addr <= p.end)).flatten()
    }

    fn bitbanding(addr: u32) -> Option<(u32, u8)> {
        if (0x4200_0000..0x4400_0000).contains(&addr) {
            let bit_number = (addr % 32) / 4;
            let mapped = 0x4000_0000 + (addr - 0x4200_0000) / 32;
            Some((mapped, bit_number as u8))
        } else { None }
    }

    pub(crate) fn is_register(addr: u32) -> bool { !(0x6000_0000..0xA000_0000).contains(&addr) }

    fn align_addr_4(addr: u32) -> (u32, u8) {
        let byte_offset = (addr % 4) as u8;
        (addr - byte_offset as u32, byte_offset)
    }

    pub fn read(&self, sys: &System, addr: u32, size: u8) -> u32 {
        // Secure-window mirror (TrustZone maps, see sec_window): a
        // slot-miss in [0x50000000,0x60000000) retries at
        // addr-0x10000000 — SEC_RCC/SEC_PWR/SEC_USART1 are the same
        // registers as their NS blocks on U5/H5/L5 silicon, and
        // secure firmware (TF-M) polls them through the SEC window.
        if self.sec_window && (0x5000_0000..0x6000_0000).contains(&addr)
            && Self::get_peripheral(&self.peripherals, addr).is_none() {
            return self.read(sys, addr - 0x1000_0000, size);
        }
        // S5c Non-secure SCS alias (rsemu `read_ns_alias`, MIT):
        // 0xE002E000..0xE002EFFF mirrors the System Control Space at
        // address-0x20000. From Non-secure state it is RAZ; from
        // Secure state it swaps every banked register set, performs
        // the access as the Non-secure view (CURRENT_SECURE=false so
        // the per-register NS views apply), and swaps back.
        if crate::system::tz_active() && (0xE002_E000..0xE002_F000).contains(&addr) {
            if !crate::system::current_secure() {
                return 0;
            }
            self.tz_swap_banks(sys);
            crate::system::set_current_secure(false);
            let v = self.read(sys, addr - 0x2_0000, size);
            crate::system::set_current_secure(true);
            self.tz_swap_banks(sys);
            return v;
        }
        if self.bitband {
            if let Some((addr, bit_number)) = Self::bitbanding(addr) {
                return (self.read(sys, addr, 1) >> bit_number) & 1;
            }
        }
        crate::system::set_access_width(size as u32);
        let is_reg = Self::is_register(addr);
        let (addr, byte_offset) = if is_reg {
            Self::align_addr_4(addr)
        } else { (addr, 0) };
        let value = if Self::NVIC_REGS_BASE <= addr && addr < Self::NVIC_REGS_END {
            if crate::system::current_core() == 1 {
                let v = self.nvic2.borrow_mut().read(sys, addr - Self::NVIC_REGS_BASE);
                crate::system::set_any_pending(
                    self.nvic.borrow().any_pending() || self.nvic2.borrow().any_pending());
                v
            } else {
                self.nvic.borrow_mut().read(sys, addr - Self::NVIC_REGS_BASE)
            }
        } else if Self::SCB_REGS_BASE <= addr && addr < Self::SCB_REGS_END {
            // Phase 2: per-core SCB (VTOR/CCR/SHPR/CPACR...). The core2
            // arm re-publishes ANY_PENDING OR-ed: its ICSR reads don't
            // pend, but the borrow pattern mirrors the NVIC2 arm and
            // keeps the mirror honest if a future arm does.
            if crate::system::current_core() == 1 {
                self.scb2.borrow_mut().read(sys, addr - Self::SCB_REGS_BASE)
            } else {
                self.scb.borrow_mut().read(sys, addr - Self::SCB_REGS_BASE)
            }
        } else if Self::SYSTICK_REGS_BASE <= addr && addr < Self::SYSTICK_REGS_END {
            if crate::system::current_core() == 1 {
                self.systick2.borrow_mut().read(sys, addr - Self::SYSTICK_REGS_BASE)
            } else {
                self.systick.borrow_mut().read(sys, addr - Self::SYSTICK_REGS_BASE)
            }
        } else if self.syscfg_base != u32::MAX && self.syscfg_base <= addr && addr < self.syscfg_base + (SYSCFG_END - SYSCFG_BASE) {
            self.syscfg.borrow_mut().read(sys, addr - self.syscfg_base)
        } else if let Some(p) = Self::get_peripheral(&self.peripherals, addr) {
            p.peripheral.borrow_mut().read(sys, addr - p.start)
        } else { 0 };
        if is_reg { value << (8 * byte_offset) } else { value }
    }

    pub fn write(&self, sys: &System, addr: u32, size: u8, mut value: u32) {
        // Secure-window mirror (see read()): slot-miss retry at
        // addr-0x10000000 shares the one NS-block instance.
        if self.sec_window && (0x5000_0000..0x6000_0000).contains(&addr)
            && Self::get_peripheral(&self.peripherals, addr).is_none() {
            self.write(sys, addr - 0x1000_0000, size, value);
            return;
        }
        // S5c Non-secure SCS alias write (rsemu `write_ppb_tz`, MIT):
        // WI from Non-secure state; from Secure state, swap banks,
        // write as the Non-secure view, swap back.
        if crate::system::tz_active() && (0xE002_E000..0xE002_F000).contains(&addr) {
            if !crate::system::current_secure() {
                return;
            }
            self.tz_swap_banks(sys);
            crate::system::set_current_secure(false);
            self.write(sys, addr - 0x2_0000, size, value);
            crate::system::set_current_secure(true);
            self.tz_swap_banks(sys);
            return;
        }
        if self.bitband {
            if let Some((addr, bit_number)) = Self::bitbanding(addr) {
                let mut v = self.read(sys, addr, 1);
                v &= !(1 << bit_number);
                v |= (value & 1) << bit_number;
                return self.write(sys, addr, 1, v);
            }
        }
        let (addr, byte_offset) = if Self::is_register(addr) {
            Self::align_addr_4(addr)
        } else { (addr, 0) };
        if byte_offset != 0 && Self::is_register(addr) {
            let v = self.read(sys, addr, 4);
            value = (value << 8 * byte_offset) | (v & (0xFFFF_FFFF >> (32 - 8 * byte_offset)));
        }
        if Self::NVIC_REGS_BASE <= addr && addr < Self::NVIC_REGS_END {
            if crate::system::current_core() == 1 {
                self.nvic2.borrow_mut().write(sys, addr - Self::NVIC_REGS_BASE, value);
                crate::system::set_any_pending(
                    self.nvic.borrow().any_pending() || self.nvic2.borrow().any_pending());
            } else {
                self.nvic.borrow_mut().write(sys, addr - Self::NVIC_REGS_BASE, value);
            }
        } else if Self::SCB_REGS_BASE <= addr && addr < Self::SCB_REGS_END {
            // Phase 2: per-core SCB. A core2 ICSR write may pend on
            // nvic2 (whose publish would clobber the ANY_PENDING mirror
            // with nvic2-only state) — re-publish OR-ed like NVIC2.
            if crate::system::current_core() == 1 {
                self.scb2.borrow_mut().write(sys, addr - Self::SCB_REGS_BASE, value);
                crate::system::set_any_pending(
                    self.nvic.borrow().any_pending() || self.nvic2.borrow().any_pending());
            } else {
                self.scb.borrow_mut().write(sys, addr - Self::SCB_REGS_BASE, value);
            }
        } else if Self::SYSTICK_REGS_BASE <= addr && addr < Self::SYSTICK_REGS_END {
            if crate::system::current_core() == 1 {
                self.systick2.borrow_mut().write(sys, addr - Self::SYSTICK_REGS_BASE, value);
            } else {
                self.systick.borrow_mut().write(sys, addr - Self::SYSTICK_REGS_BASE, value);
            }
        } else if self.syscfg_base != u32::MAX && self.syscfg_base <= addr && addr < self.syscfg_base + (SYSCFG_END - SYSCFG_BASE) {
            self.syscfg.borrow_mut().write(sys, addr - self.syscfg_base, value);
        } else if let Some(p) = Self::get_peripheral(&self.peripherals, addr) {
            let off = addr - p.start;
            p.peripheral.borrow_mut().write(sys, off, value);
            // MCO mux publication: GPIOA/GPIOC MODER (0x00) / AFRH
            // (0x24) writes feed the atomics the MCO IDR callbacks gate
            // on (PA8/PC9 AF0 check). Config lives in the GPIO slot
            // structs above — borrowed during IDR reads, so callbacks
            // cannot read it back; publish the stored word here, after
            // the write borrow drops (readback is a pure stored read).
            // NB the SVD bases: GPIOA 0x40020000, GPIOB 0x40020400,
            // GPIOC 0x40020800 — MCO1 gates on A, MCO2 on C.
            if (p.start == 0x4002_0000 || p.start == 0x4002_0800) && (off == 0 || off == 0x24) {
                let v = p.peripheral.borrow_mut().read(sys, off);
                crate::system::mco_mux_store(p.start == 0x4002_0800, off == 0x24, v);
            }
            // TIM pin-mux publication: GPIO MODER/AFRL/AFRH stored words
            // feed the atomics the TIM IDR resolution gates on (F4 bases
            // 0x40020000+n*0x400 only; F1 CRL/CRH words publish from the
            // F1 GPIO write arm + set_f1_layout seed instead — see
            // system::f1_tim_pad_level).
            if (0x4002_0000..0x4002_2C00).contains(&p.start)
                && (p.start - 0x4002_0000) % 0x400 == 0
                && (off == 0 || off == 0x20 || off == 0x24)
            {
                let port = ((p.start - 0x4002_0000) / 0x400) as usize;
                let v = p.peripheral.borrow_mut().read(sys, off);
                crate::system::tim_gpio_mux_store(port, off, v);
            }
        }
    }

    pub fn rx_byte(&self, sys: &System, addr: u32, byte: u8) -> bool {
        if let Some(p) = Self::get_peripheral(&self.peripherals, addr) {
            p.peripheral.borrow_mut().rx_byte(sys, byte);
            true
        } else { false }
    }

    pub fn addr_desc(&self, addr: u32) -> String {
        format!("addr=0x{:08x}", addr)
    }
}

use spi::Spi;
use usart::Usart;
use systick::SysTick;
use gpio::Gpio;
use dma::Dma;
use i2c::I2c;
use scb::Scb;
use tim::Timer;
use adc::Adc;
use flash::Flash;
use pwr::Pwr;
use wwdg::Wwdg;
use iwdg::Iwdg;
use rtc::Rtc;
use crc::Crc;
use rng::Rng;
use dac::Dac;
use rcc::Rcc;
use can::Can;
use sdio::Sdio;
use dcmi::Dcmi;

#[cfg(test)]
mod f1_tests {
    use super::*;

    fn g474_peripherals() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32g474.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }


    #[test]
    fn g4_seat_census_and_new_claims() {
        let sys = crate::system::test_dummy_system();
        let g4 = g474_peripherals();
        assert_eq!(g4.read(&sys, 0x4002_2014, 4), 0xC000_0000, "G4 FLASH CR@0x14 reset");
        assert_eq!(g4.read(&sys, 0x4000_7000, 4), 0x200, "G4 PWR CR1 reset");
        assert_eq!(g4.read(&sys, 0x5000_0008, 4), 0x2000_0000, "G4 ADC1 CR reset");
        // USB_FS_device slot + EP0R reset (NAK|control|VALID = 0x3220).
        assert!(g4.peripherals.iter().any(|s| s.start == 0x4000_5C00), "USB_FS_device claimed");
        assert_eq!(g4.read(&sys, 0x4000_5C00, 4) & 0xFFFF, 0x3220, "EP0R reset readback");
        for base in [0x4002_0800u32, 0x4002_0C00, 0x4002_1400, 0x4001_0300, 0x4001_0030, 0x4000_A000, 0x4000_2400] {
            assert!(g4.peripherals.iter().any(|s| s.start == base), "new-model slot at {base:#x}");
        }
        // DAC1-4 claims at their G4 bases.
        for base in [0x5000_0800u32, 0x5000_0C00, 0x5000_1000, 0x5000_1400] {
            assert!(g4.peripherals.iter().any(|s| s.start == base), "DAC slot at {base:#x}");
        }
        // F4 map unchanged: FLASH CR seat is 0x40023C10 with LOCK set,
        // and no DMAMUX instance claims anywhere on it (0x40020800 is
        // GPIOC's base there — type check, not address check).
        let f4 = f407_peripherals();
        assert_ne!(f4.read(&sys, 0x4002_3C10, 4) & (1 << 31), 0, "F4 FLASH CR LOCK at F4 seat");
        for slot in &f4.peripherals {
            let Ok(mut b) = slot.peripheral.try_borrow_mut() else { continue };
            assert!(b.as_any_mut().downcast_mut::<dmamux::Dmamux>().is_none(),
                "no DMAMUX instance on F4 map");
        }
    }

    fn f103_peripherals() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f103cb.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn f407_peripherals() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f407.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn h743_peripherals() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h743.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    // sdio_bind_card must reach EVERY SDIO/SDMMC slot: PX4 FMUv6x
    // drives SDMMC2 (0x48022400) while the H743 map also claims
    // SDMMC1 (0x52007000); first-slot-only binding left the used
    // controller slot-empty (PX4 spin in stm32_waitresponse).
    #[test]
    fn sdio_bind_card_reaches_sdmmc1_and_sdmmc2() {
        let p = h743_peripherals();
        p.sdio_bind_card(4);
        assert_eq!(p.sdio_card_blocks(), 4, "probe reports bound card");
        let mut seen: Vec<u32> = Vec::new();
        for slot in &p.peripherals {
            if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
                if let Some(u) = b.as_any_mut().downcast_mut::<sdio::Sdio>() {
                    seen.push(slot.start);
                    assert_eq!(u.card_blocks(), 4,
                        "slot {:#x} bound", slot.start);
                }
            }
        }
        assert!(seen.contains(&0x5200_7000), "SDMMC1 slot present: {:?}", seen);
        assert!(seen.contains(&0x4802_2400), "SDMMC2 slot present: {:?}", seen);
    }

    // F1 superset artifacts (round-9 item 2): the F103 family SVD
    // derives CAN2 from CAN1 and lists an MPU block, but F103 parts
    // carry a single bxCAN node and no MPU — neither may claim a
    // slot (a claimed MPU slot would let guest CTRL writes enable
    // enforcement silicon cannot perform). F407 keeps both.
    #[test]
    fn f1_suppresses_can2_and_mpu() {
        let sys = crate::system::test_dummy_system();
        let p = f103_peripherals();
        assert!(p.f1_family, "F103 SVD must trip the F1 pre-scan");
        assert!(p.peripherals.iter().all(|s| s.start != 0x4000_6800),
            "CAN2 slot must not claim on the F103 map");
        assert!(p.peripherals.iter().all(|s| s.start != 0xE000_ED90),
            "MPU slot must not claim on the F103 map");
        assert!(p.peripherals.iter().any(|s| s.start == 0x4000_6400),
            "CAN1 still claims");
        assert_eq!(p.read(&sys, 0x4000_6400, 4), 0x0001_0002, "CAN1 MCR reset reads back");
        assert_eq!(p.read(&sys, 0x4000_6800, 4), 0, "CAN2 window is a benign-0 hole");
        assert_eq!(p.read(&sys, 0xE000_ED90, 4), 0, "MPU TYPER hole reads 0");

        let p4 = f407_peripherals();
        assert!(!p4.f1_family);
        assert!(p4.peripherals.iter().any(|s| s.start == 0x4000_6800), "F407 CAN2 claims");
        assert!(p4.peripherals.iter().any(|s| s.start == 0xE000_ED90), "F407 MPU claims");
    }

    // Derived-family slot floors (round-9 item 3): on the F103 SVD
    // TIM3/USART2/SPI2/I2C2 are empty derived blocks. The resolver
    // must size their slots from the source block's register map so
    // model dispatch reaches the mid-map registers (boot readback
    // proof — no floor sprinkling needed if this passes as-is).
    #[test]
    fn f1_derived_family_readbacks() {
        let sys = crate::system::test_dummy_system();
        let p = f103_peripherals();
        for (base, what) in [
            (0x4000_0400u32, "TIM3 (derived TIM2)"),
            (0x4000_4400, "USART2 (derived USART1)"),
            (0x4000_3800, "SPI2 (derived SPI1)"),
            (0x4000_5800, "I2C2 (derived I2C1)"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x}");
        }
        p.write(&sys, 0x4000_0400 + 0x2C, 4, 0x1234); // TIM3 ARR
        assert_eq!(p.read(&sys, 0x4000_0400 + 0x2C, 4), 0x1234, "TIM3 ARR readback");
        p.write(&sys, 0x4000_4400 + 0x0C, 4, 0x2008); // USART2 CR1 = UE|TE
        assert_eq!(p.read(&sys, 0x4000_4400 + 0x0C, 4) & 0x2008, 0x2008, "USART2 CR1 readback");
        p.write(&sys, 0x4000_3800 + 0x00, 4, 0x44); // SPI2 CR1 = SPE|MSTR
        assert_eq!(p.read(&sys, 0x4000_3800 + 0x00, 4) & 0x44, 0x44, "SPI2 CR1 readback");
        p.write(&sys, 0x4000_5800 + 0x00, 4, 0x0001); // I2C2 CR1 = PE
        assert_eq!(p.read(&sys, 0x4000_5800 + 0x00, 4) & 0x1, 0x1, "I2C2 CR1 readback");
    }

    // DMA1 F1-layout detection (round-9 item 4): the F103 DMA1
    // block defines CCR1/CNDTR1, so its slot flips to the channel
    // map; the F407 DMA1 block defines neither and stays F4.
    #[test]
    fn f1_dma1_layout_detected() {
        fn dma_f1_at(p: &Peripherals, base: u32) -> bool {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no DMA slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let d = b.as_any_mut().downcast_mut::<dma::Dma>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a Dma"));
            d.f1_layout()
        }
        assert!(dma_f1_at(&f103_peripherals(), 0x4002_0000), "F103 DMA1 flips to F1 layout");
        assert!(!dma_f1_at(&f407_peripherals(), 0x4002_6000), "F407 DMA1 stays F4 layout");
    }

    // DMA2-on-F1 (variant decision): the F103 superset SVD lists DMA2
    // at 0x40020400 (empty register block, F1 channel interrupts
    // 56..59); high-density F103 silicon has a real 5-channel DMA2
    // with the F1 channel map (F1 repo dma.rs), so the slot flips to
    // F1 layout on f1_family maps instead of claiming the F4 stream
    // map. F407 DMA2 stays F4.
    #[test]
    fn f1_dma2_layout_detected() {
        fn dma_f1_at(p: &Peripherals, base: u32) -> bool {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no DMA slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let d = b.as_any_mut().downcast_mut::<dma::Dma>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a Dma"));
            d.f1_layout()
        }
        assert!(dma_f1_at(&f103_peripherals(), 0x4002_0400), "F103 DMA2 flips to F1 layout");
        assert!(!dma_f1_at(&f407_peripherals(), 0x4002_6400), "F407 DMA2 stays F4 layout");
    }

    // FLASH F1-layout detection: the F103 FLASH block defines
    // AR+WRPR and no OPTCR, so its slot flips to the page-erase map;
    // the F407 block (OPTCR/OPTCR1) stays sector layout.
    #[test]
    fn f1_flash_layout_detected() {
        fn flash_f1_at(p: &Peripherals, base: u32) -> bool {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no FLASH slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let f = b.as_any_mut().downcast_mut::<flash::Flash>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a Flash"));
            f.f1_layout()
        }
        assert!(flash_f1_at(&f103_peripherals(), 0x4002_2000), "F103 FLASH flips to F1 page map");
        assert!(!flash_f1_at(&f407_peripherals(), 0x4002_3C00), "F407 FLASH stays sector map");
    }

    // BKP claim + slot floor: F103 claims Bkp at 0x40006C00 with the
    // silicon 0xC0 span (the SVD max offset 0xBC would cut DR42);
    // F4 maps have no BKP model (0x40006C00 is CEC silicon there).
    #[test]
    fn f1_bkp_claimed_with_silicon_span() {
        let p = f103_peripherals();
        let slot = p.peripherals.iter().find(|s| s.start == 0x4000_6C00)
            .expect("F103 BKP slot claims");
        assert!(slot.end - slot.start >= 0xC0, "BKP span covers DR42 silicon seat");
        {
            let mut b = slot.peripheral.borrow_mut();
            assert!(b.as_any_mut().downcast_ref::<bkp::Bkp>().is_some(), "slot is a Bkp");
        }
        let p4 = f407_peripherals();
        assert!(p4.peripherals.iter().all(|s| {
            let mut b = s.peripheral.borrow_mut();
            b.as_any_mut().downcast_ref::<bkp::Bkp>().is_none()
        }), "F407 map carries no Bkp model");
    }

    // F1 RTC claim: the F103 RTC block (CRL+CNTH, no TR) claims the
    // counter model; the F407 block (TR/DR BCD calendar) keeps rtc.rs.
    #[test]
    fn f1_rtc_claims_counter_model() {
        fn rtc_kind(p: &Peripherals) -> &'static str {
            let slot = p.peripherals.iter().find(|s| s.start == 0x4000_2800)
                .expect("RTC slot claims");
            let mut b = slot.peripheral.borrow_mut();
            let any = b.as_any_mut();
            if any.downcast_ref::<rtc_f1::RtcF1>().is_some() { "f1" }
            else if any.downcast_ref::<rtc::Rtc>().is_some() { "f4" }
            else { "other" }
        }
        assert_eq!(rtc_kind(&f103_peripherals()), "f1", "F103 RTC is the F1 counter");
        assert_eq!(rtc_kind(&f407_peripherals()), "f4", "F407 RTC stays BCD calendar");
    }

    // AFIO claim: the F103 map's AFIO block (0x40010000) flips the
    // named-field Syscfg to the EVCR/MAPR map and repoints the
    // dispatch window; F407 SYSCFG keeps the F4 layout at its base.
    #[test]
    fn f1_afio_syscfg_flip_and_base() {
        let p = f103_peripherals();
        assert!(p.syscfg.borrow().f1_layout(), "F103 Syscfg is AFIO layout");
        assert_eq!(p.syscfg_base, 0x4001_0000, "dispatch window follows AFIO base");
        let p4 = f407_peripherals();
        assert!(!p4.syscfg.borrow().f1_layout(), "F407 Syscfg stays F4");
        assert_eq!(p4.syscfg_base, SYSCFG_BASE, "F407 window at SYSCFG base");
    }

    fn f103_system() -> &'static crate::system::WasmSystem {
        let s = crate::system::WasmSystem::new_svd(
            include_str!("../../../site/vendor/stm32f103cb.svd"));
        crate::init_for_test(s);
        crate::sys()
    }

    // BDRST end-to-end (through the installed F103 system, so the
    // RCC BDCR cross-slot scan is live): DR + RTC counter presets,
    // one BDCR.BDRST write clears both backup-domain blocks.
    #[test]
    fn f1_bdrst_resets_bkp_and_rtc() {
        let sys = f103_system();
        let bkp = 0x4000_6C00u32;
        sys.p.write(sys, bkp + 0x04, 4, 0xABCD); // DR1
        sys.p.write(sys, bkp + 0xBC, 4, 0x1234); // DR42
        assert_eq!(sys.p.read(sys, bkp + 0x04, 4), 0xABCD, "DR1 preset");
        let rtc = 0x4000_2800u32;
        sys.p.write(sys, rtc + 0x1C, 4, 0x4321); // CNTL
        assert_eq!(sys.p.read(sys, rtc + 0x1C, 4), 0x4321, "CNTL preset");
        // RCC BDCR (F1 seat +0x20) with BDRST (bit 16).
        sys.p.write(sys, 0x4002_1000 + 0x20, 4, 1 << 16);
        assert_eq!(sys.p.read(sys, bkp + 0x04, 4), 0, "DR1 cleared by BDRST");
        assert_eq!(sys.p.read(sys, bkp + 0xBC, 4), 0, "DR42 cleared by BDRST");
        assert_eq!(sys.p.read(sys, rtc + 0x1C, 4), 0, "CNTL cleared by BDRST");
        assert_eq!(sys.p.read(sys, rtc + 0x04, 4), 0x20, "CRL back at reset (RTOFF)");
    }

    // SWJ_CFG end-to-end: at reset (000 full SWJ) PA15/PB4 GPIO config
    // is reserved (nibbles frozen); 001 frees PB4 only; 010 frees
    // PA15/PB4 while PA13/14 stay SWD-reserved (F1 repo gpio.rs
    // dbg_reserved semantics, through the AFIO dispatch window).
    #[test]
    fn f1_swj_cfg_gates_gpio_pins() {
        let sys = f103_system();
        let afio = 0x4001_0000u32;
        let gpioa = 0x4001_0800u32;
        let gpiob = 0x4001_0C00u32;
        // EVCR + MAPR storage through the window.
        sys.p.write(sys, afio + 0x00, 4, 0x5A);
        assert_eq!(sys.p.read(sys, afio + 0x00, 4), 0x5A, "EVCR roundtrip");
        let crh_pa15 = |v: u32| (v >> 28) & 0xF;
        let crh_pa13 = |v: u32| (v >> 20) & 0xF;
        let crl_pb4 = |v: u32| (v >> 16) & 0xF;
        let crh_reset = sys.p.read(sys, gpioa + 0x04, 4);
        assert_eq!(crh_reset, 0x4444_4444, "CRH reset (floating inputs)");
        // SWJ=000: PA15 write ignored.
        let want15 = (crh_reset & !(0xFu32 << 28)) | (0x3 << 28);
        sys.p.write(sys, gpioa + 0x04, 4, want15);
        assert_eq!(crh_pa15(sys.p.read(sys, gpioa + 0x04, 4)), 0x4, "PA15 reserved at SWJ=000");
        let crl_reset = sys.p.read(sys, gpiob + 0x00, 4);
        let want_pb4 = (crl_reset & !(0xFu32 << 16)) | (0x3 << 16);
        sys.p.write(sys, gpiob + 0x00, 4, want_pb4);
        assert_eq!(crl_pb4(sys.p.read(sys, gpiob + 0x00, 4)), 0x4, "PB4 reserved at SWJ=000");
        // SWJ=001 (no NJTRST): PB4 frees, PA15 stays reserved.
        sys.p.write(sys, afio + 0x04, 4, 0b001 << 24);
        assert_eq!(sys.p.syscfg.borrow().swj_cfg(), 0b001, "SWJ_CFG=001 stored");
        sys.p.write(sys, gpiob + 0x00, 4, want_pb4);
        assert_eq!(crl_pb4(sys.p.read(sys, gpiob + 0x00, 4)), 0x3, "PB4 free at SWJ=001");
        sys.p.write(sys, gpioa + 0x04, 4, want15);
        assert_eq!(crh_pa15(sys.p.read(sys, gpioa + 0x04, 4)), 0x4, "PA15 still reserved at 001");
        // SWJ=010 (JTAG off): PA15 frees, PA13/14 stay reserved.
        sys.p.write(sys, afio + 0x04, 4, 0b010 << 24);
        sys.p.write(sys, gpioa + 0x04, 4, want15);
        assert_eq!(crh_pa15(sys.p.read(sys, gpioa + 0x04, 4)), 0x3, "PA15 free at SWJ=010");
        let cur = sys.p.read(sys, gpioa + 0x04, 4);
        let want13 = (cur & !(0xFu32 << 20)) | (0x3 << 20);
        sys.p.write(sys, gpioa + 0x04, 4, want13);
        assert_eq!(crh_pa13(sys.p.read(sys, gpioa + 0x04, 4)), 0x4, "PA13 stays SWD at 010");
    }
}
#[cfg(test)]
mod f2_tests {
    use super::*;

    fn f207_peripherals() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f207.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    // STM32F207 (agent/f2): the ST 1.20.0 SVD claims through the F4
    // name chains with NO layout flips — USART1 derivedFrom USART6
    // defines SR/DR (no ISR/TDR, so no WB USART flip), RCC defines
    // APB1ENR (no APB1ENR1; CIR without AHBENR, so no WB/F1 RCC flip),
    // I2C1 derivedFrom I2C3 defines CR1/SR1 (no TIMINGR/ISR, so no WB
    // I2C flip), GPIO defines MODER (no F1 flip), DMA1 derivedFrom
    // DMA2 defines S0CR (no CCR1/CNDTR1, so no F1 DMA flip). The
    // "DBG" SVD name aliases Dbgmcu; the eight OTG_* sub-blocks are
    // covered by the explicit USB_OTG_FS/HS slots; CRYP/HASH are
    // silicon-absent on F207 (CMSIS stm32f207xx.h has no CRYP_BASE/
    // HASH_BASE — F215/F217 headers do) and stay benign-0 holes.
    #[test]
    fn f207_map_claims_no_flips() {
        let sys = crate::system::test_dummy_system();
        let p = f207_peripherals();
        assert!(!p.f1_family, "F207 must not trip the F1 pre-scan");
        for (base, what) in [
            (0x4001_1000u32, "USART1 (derived USART6)"),
            (0x4000_3800, "RCC"),
            (0x4002_0C00, "GPIOD"),
            (0x4002_8000, "Ethernet_MAC"),
            (0x4002_9000, "Ethernet_DMA"),
            (0x4000_6400, "CAN1 (derived CAN2)"),
            (0x4000_6800, "CAN2"),
            (0xE004_2000, "DBG (DBGMCU alias)"),
            (0x5000_0000, "USB_OTG_FS explicit slot"),
            (0x4004_0000, "USB_OTG_HS explicit slot"),
            (0x6000_0000, "FSMC window"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x}");
        }
        // Old-map readbacks prove no WB/F1 flip fired.
        p.write(&sys, 0x4001_1000 + 0x0C, 4, 0x2008); // USART1 CR1 = UE|TE
        assert_eq!(p.read(&sys, 0x4001_1000 + 0x0C, 4) & 0x2008, 0x2008,
            "USART1 CR1 at +0x0C (old SR/DR map)");
        p.write(&sys, 0x4002_3800 + 0x30, 4, 0x8); // RCC AHB1ENR GPIOD
        assert_eq!(p.read(&sys, 0x4002_3800 + 0x30, 4) & 0x8, 0x8,
            "RCC AHB1ENR at +0x30");
        p.write(&sys, 0x4002_0C00 + 0x00, 4, 0x0100_0000); // GPIOD MODER PD12 out
        assert_eq!(p.read(&sys, 0x4002_0C00 + 0x00, 4) & 0x0100_0000, 0x0100_0000,
            "GPIOD MODER at +0x00");
        p.write(&sys, 0x4002_0C00 + 0x14, 4, 1 << 12); // GPIOD ODR PD12
        assert_eq!(p.read(&sys, 0x4002_0C00 + 0x14, 4) & (1 << 12), 1 << 12,
            "GPIOD ODR PD12");
        // DBG alias serves IDCODE at +0x00 (F407 default until the
        // chip-named init pins 0x411 — see lib.rs init_svd_chip).
        assert_eq!(p.read(&sys, 0xE004_2000, 4), 0x1001_6413, "DBG IDCODE default");
        // CRYP/HASH: no silicon on F207, no slot, benign-0 hole.
        assert!(p.peripherals.iter().all(|s| s.start != 0x5006_0000),
            "no CRYP slot on the F207 map");
        assert!(p.peripherals.iter().all(|s| s.start != 0x5006_0400),
            "no HASH slot on the F207 map");
        assert_eq!(p.read(&sys, 0x5006_0000, 4), 0, "CRYP window benign-0");
    }
}

#[cfg(test)]
mod f3_tests {
    use super::*;

    fn f303_peripherals() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f303.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    // F303 ADC seat vs the supplemental USB-OTG push: ADC1 sits at
    // 0x50000000 on this map, inside the OTG span. The guarded push
    // must yield (an unconditional push panics in finish_registration
    // and the whole F3 map never builds), and ADC1..4 claim by name.
    #[test]
    fn f3_adc_seat_wins_over_usb_otg_supplement() {
        let p = f303_peripherals();
        for base in [0x5000_0000u32, 0x5000_0100, 0x5000_0400, 0x5000_0500] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "ADC slot must claim at {base:#x}");
        }
        let slot = p.peripherals.iter().find(|s| s.start == 0x5000_0000).unwrap();
        assert!(slot.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<adc::Adc>().is_some(), "0x50000000 is ADC1, not USB OTG");
        // ADC pair commons claim under their F3 names.
        for base in [0x5000_0300u32, 0x5000_0700] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "ADC common slot must claim at {base:#x}");
        }
    }

    // F303 name claims added this round: "Flash" @0x40022000 (F4 offset
    // map), single "CAN" @0x40006400 (CAN1 seat), TIM15/TIM20.
    #[test]
    fn f3_flash_can_tim15_claimed() {
        let sys = crate::system::test_dummy_system();
        let p = f303_peripherals();
        let flash = p.peripherals.iter().find(|s| s.start == 0x4002_2000)
            .expect("Flash slot at the F3 seat");
        assert!(flash.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<crate::peripherals::flash::Flash>().is_some(),
            "F3 Flash claims the Flash model");
        assert_eq!(p.read(&sys, 0x4000_6400, 4), 0x0001_0002,
            "CAN MCR reset reads back (single-node seat)");
        for (base, what) in [(0x4001_4000u32, "TIM15"), (0x4001_5000, "TIM20")] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x}");
        }
        p.write(&sys, 0x4001_4000 + 0x2C, 4, 0x1234); // TIM15 ARR
        assert_eq!(p.read(&sys, 0x4001_4000 + 0x2C, 4), 0x1234, "TIM15 ARR readback");
    }

    // F303 DMA2 derives from DMA1 (CCR1 map) and must flip with it;
    // F407 DMA2 (stream map) must not.
    #[test]
    fn f3_dma2_flips_to_f1_layout() {
        fn dma_f1_at(p: &Peripherals, base: u32) -> bool {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no DMA slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            b.as_any_mut().downcast_mut::<dma::Dma>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a Dma")).f1_layout()
        }
        assert!(dma_f1_at(&f303_peripherals(), 0x4002_0400), "F303 DMA2 flips to F1 layout");
        assert!(dma_f1_at(&f303_peripherals(), 0x4002_0000), "F303 DMA1 flips to F1 layout");
    }

    // F303 RCC reseat: CFGR3 present -> f3_layout (never f1_layout);
    // F3 ENR seats round-trip (IOPAEN in AHBENR, USART2EN in APB1ENR,
    // PREDIV verbatim in CFGR2).
    #[test]
    fn f3_rcc_reseat_and_enr_seats() {
        let sys = crate::system::test_dummy_system();
        let p = f303_peripherals();
        let slot = p.peripherals.iter().find(|s| s.start == 0x4002_1000)
            .expect("RCC slot at the F3 seat");
        {
            let mut b = slot.peripheral.borrow_mut();
            let r = b.as_any_mut().downcast_mut::<rcc::Rcc>().unwrap();
            assert!(r.f3_layout(), "F303 RCC must take the F3 reseat");
            assert!(!r.f1_layout(), "F303 RCC must not also take the F1 reseat");
        }
        p.write(&sys, 0x4002_1000 + 0x14, 4, (1 << 17) | 1); // AHBENR: IOPAEN|DMA1EN
        assert_eq!(p.read(&sys, 0x4002_1000 + 0x14, 4) & ((1 << 17) | 1), (1 << 17) | 1,
            "AHBENR F3 seats round-trip");
        p.write(&sys, 0x4002_1000 + 0x1C, 4, 1 << 17); // APB1ENR: USART2EN
        assert_eq!(p.read(&sys, 0x4002_1000 + 0x1C, 4) & (1 << 17), 1 << 17,
            "APB1ENR USART2EN round-trips");
        p.write(&sys, 0x4002_1000 + 0x2C, 4, 0x5); // CFGR2 PREDIV
        assert_eq!(p.read(&sys, 0x4002_1000 + 0x2C, 4), 0x5, "CFGR2 verbatim readback");
    }

    // F303 USART2/USART3/UART4/5 derive from USART1 (new-style map):
    // the WB-layout flip must reach the derived blocks too.
    #[test]
    fn f3_usart2_wb_layout() {
        let p = f303_peripherals();
        for base in [0x4000_4400u32, 0x4000_4800, 0x4000_4C00, 0x4000_5000] {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no USART slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let u = b.as_any_mut().downcast_mut::<usart::Usart>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not an Usart"));
            assert!(u.wb_layout(), "USART slot {base:#x} must flip to the new-style map");
        }
    }

    // F303 EXTI *2 group on the canonical path: IMR2 stores lines
    // 32-35, SWIER2 latches PR2 gated by IMR2, PR2 w1c clears.
    #[test]
    fn f3_exti_imr2_group() {
        let sys = crate::system::test_dummy_system();
        let p = f303_peripherals();
        p.write(&sys, 0x4001_0400 + 0x18, 4, 0x5); // IMR2: lines 32+34
        assert_eq!(p.read(&sys, 0x4001_0400 + 0x18, 4), 0x5, "IMR2 readback");
        p.write(&sys, 0x4001_0400 + 0x28, 4, 0x3); // SWIER2: bits 0,1 (1 masked out)
        assert_eq!(p.read(&sys, 0x4001_0400 + 0x2C, 4) & 0x3, 0x1, "PR2 latched gated bit");
        p.write(&sys, 0x4001_0400 + 0x2C, 4, 0x1); // PR2 w1c
        assert_eq!(p.read(&sys, 0x4001_0400 + 0x2C, 4) & 0x1, 0, "PR2 cleared");
        p.write(&sys, 0x4001_0400 + 0x20, 4, 0x3); // RTSR2
        assert_eq!(p.read(&sys, 0x4001_0400 + 0x20, 4), 0x3, "RTSR2 readback");
    }
}

#[cfg(test)]
mod m0_tests {
    use super::*;

    fn f0x0_peripherals() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f0x0.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn f0x2_peripherals() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f0x2.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn g071_peripherals() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32g071.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn wb09_peripherals() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32wb09.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn wb05_peripherals() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32wb05.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn slot<'a>(p: &'a Peripherals, base: u32, what: &str) -> &'a PeripheralSlot<std::cell::RefCell<Box<dyn Peripheral>>> {
        p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"))
    }

    // STM32F030 (stm32f0x0.svd, ST tool 1.20.0): GPIO at 0x48000000,
    // DBGMCU at 0x40015800, RCC fires the F3 flip (AHBENR+CFGR3 —
    // F0/F3 share the small-RCC seat map), DMA1 fires the F1 channel
    // flip (CCR1/CNDTR1), ADC claims by the plain "ADC" name with
    // the ISR-seat new layout, USART1 flips to the new-style layout
    // and its IRQ overrides to the F0 seat (27, not the F4 default
    // 37), Flash claims at 0x40022000, USB claims the ST packet-RAM
    // block at 0x40005C00.
    #[test]
    fn f0_map_claims_and_flips() {
        let sys = crate::system::test_dummy_system();
        let p = f0x0_peripherals();
        assert!(!p.f1_family, "F0 must not trip the F1 pre-scan");
        slot(&p, 0x4800_0000, "GPIOA");
        slot(&p, 0x4001_5800, "DBGMCU");
        slot(&p, 0x4002_2000, "Flash");
        slot(&p, 0x4000_5C00, "USB");
        assert_eq!(p.syscfg_base, 0x4001_0000, "SYSCFG dispatch window");
        { // RCC: F3 flip; AHBENR DMA1EN + APB1ENR verbatim seats
            let s = slot(&p, 0x4002_1000, "RCC");
            let mut b = s.peripheral.borrow_mut();
            let r = b.as_any_mut().downcast_mut::<rcc::Rcc>().expect("RCC type");
            assert!(r.f3_layout(), "F0 RCC takes the F3 seat flip");
            assert!(!r.g0_layout(), "F0 RCC is not G0 layout");
        }
        p.write(&sys, 0x4002_1000 + 0x14, 4, 0x1); // AHBENR DMA1EN
        assert_eq!(p.read(&sys, 0x4002_1000 + 0x14, 4) & 0x1, 0x1, "AHBENR DMA1EN seat");
        p.write(&sys, 0x4002_1000 + 0x1C, 4, 1 << 25); // APB1ENR store
        assert_eq!(p.read(&sys, 0x4002_1000 + 0x1C, 4) & (1 << 25), 1 << 25, "APB1ENR seat");
        // CR2 HSI48RDY@17 composes live from HSI48ON@16 (CANtact's
        // generic clock config runs SYSCLK from HSI48 and polls RDY;
        // verbatim storage timed HAL_RCC_OscConfig out to Error_Handler).
        p.write(&sys, 0x4002_1000 + 0x34, 4, 1 << 16); // CR2 HSI48ON
        assert_ne!(p.read(&sys, 0x4002_1000 + 0x34, 4) & (1 << 17), 0, "HSI48RDY composes from ON");
        p.write(&sys, 0x4002_1000 + 0x34, 4, 0);
        assert_eq!(p.read(&sys, 0x4002_1000 + 0x34, 4) & (1 << 17), 0, "HSI48RDY drops with ON");
        { // DMA1: F1 channel flip + SVD grouped seats (9/10/10/11…)
            let s = slot(&p, 0x4002_0000, "DMA1");
            let mut b = s.peripheral.borrow_mut();
            let d = b.as_any_mut().downcast_mut::<dma::Dma>().expect("DMA type");
            assert!(d.f1_layout(), "F0 DMA1 takes the F1 channel flip");
            assert_eq!(d.f1_seats(), Some([9, 10, 10, 11, 11, 11, 11, 11]),
                "F030 DMA seats are the SVD grouped vectors, not F4 stream seats");
        }
        { // Behavioral: CH1 MEM2MEM TC pends IRQ9 (never F4-seat 11).
            sys.p.nvic.borrow_mut().clear_pending(9);
            sys.p.nvic.borrow_mut().clear_pending(11);
            let base = 0x4002_0000u32;
            p.write(&sys, base + 0x10, 4, 0x2000_0100); // CPAR1
            p.write(&sys, base + 0x14, 4, 0x2000_0200); // CMAR1
            p.write(&sys, base + 0x0C, 4, 16);          // CNDTR1
            let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | (1 << 1) | 1;
            p.write(&sys, base + 0x08, 4, ccr);         // CCR1 EN|TCIE|MEM2MEM
            let _t = sys.take_pending_dma_transfer(0).expect("CH1 staged at EN");
            sys.mark_dma_completed(0, true);
            assert!(sys.p.nvic.borrow().irq_pending(9), "F030 CH1 TC pends IRQ9");
            assert!(!sys.p.nvic.borrow().irq_pending(11), "F030 CH1 never pends F4-seat IRQ11");
            sys.p.nvic.borrow_mut().clear_pending(9);
        }
        { // ADC: plain-name claim + new layout
            let s = slot(&p, 0x4001_2400, "ADC");
            let mut b = s.peripheral.borrow_mut();
            let a = b.as_any_mut().downcast_mut::<adc::Adc>().expect("ADC type");
            assert!(a.new_layout(), "F0 ADC takes the ISR-seat new layout");
        }
        { // USART1: wb layout + F0 IRQ seat 27 via the SVD override
            let s = slot(&p, 0x4001_3800, "USART1");
            let mut b = s.peripheral.borrow_mut();
            let u = b.as_any_mut().downcast_mut::<usart::Usart>().expect("USART type");
            assert!(u.wb_layout(), "F0 USART1 takes the new-style layout");
            assert_eq!(u.irq(), 27, "F0 USART1 IRQ seat (SVD override)");
        }
    }

    // STM32F042/F072 (stm32f0x2.svd): bxCAN claims by the plain
    // "CAN" name at the CAN1 seat, DAC/CEC/TSC/CRS claim, USART4
    // claims by exact name (shared USART3_4 IRQ29).
    #[test]
    fn f0x2_map_claims() {
        let p = f0x2_peripherals();
        slot(&p, 0x4800_0000, "GPIOA");
        slot(&p, 0x4000_6400, "CAN");
        slot(&p, 0x4000_7400, "DAC");
        slot(&p, 0x4000_7800, "CEC");
        slot(&p, 0x4002_4000, "TSC");
        slot(&p, 0x4000_6C00, "CRS");
        slot(&p, 0x4000_4C00, "USART4");
        slot(&p, 0x4001_5800, "DBGMCU");
        let s = slot(&p, 0x4000_4C00, "USART4");
        let mut b = s.peripheral.borrow_mut();
        let u = b.as_any_mut().downcast_mut::<usart::Usart>().expect("USART type");
        assert_eq!(u.irq(), 29, "F0 USART4 shares USART3_4 IRQ29");
        { // DMA1: F1 flip; the F0x2 SVD states only CH1=9 — the
          // grouped fill (CH2_3=10, CH4+=11) keys off that seat.
            let s = slot(&p, 0x4002_0000, "DMA1");
            let mut b = s.peripheral.borrow_mut();
            let d = b.as_any_mut().downcast_mut::<dma::Dma>().expect("DMA type");
            assert!(d.f1_layout(), "F042 DMA1 takes the F1 channel flip");
            assert_eq!(d.f1_seats(), Some([9, 10, 10, 11, 11, 11, 11, 11]),
                "F042 DMA seats grouped from the stated CH1=9");
        }
        { // CAN: plain block states no interrupts; the sibling CEC
          // block's CEC_CAN=30 seats every event (shared vector).
            let s = slot(&p, 0x4000_6400, "CAN");
            let mut b = s.peripheral.borrow_mut();
            let c = b.as_any_mut().downcast_mut::<can::Can>().expect("CAN type");
            assert_eq!(c.irq_seats(), [30, 30, 30, 30],
                "F042 CAN events all pend CEC_CAN 30");
        }
        { // USB (F1-style packet-RAM device @0x40005C00): silicon PMA
          // window is the SEPARATE 0x40006000 block (512 B), NOT the
          // WB55 +0x100 in-slot window; single USB IRQ31 (not HP/LP).
          let sys = crate::system::test_dummy_system();
          { let s = slot(&p, 0x4000_5C00, "USB");
            assert_eq!(s.end, 0x4000_6200, "F0 USB slot spans the 0x40006000 PMA window");
            let mut b = s.peripheral.borrow_mut();
            let u = b.as_any_mut().downcast_mut::<usb_wb::UsbWb>().expect("UsbWb type");
            assert_eq!(u.irqs(), (31, 31), "F0 USB single IRQ31 seat (SVD override)"); }
          p.write(&sys, 0x4000_6000, 2, 0x1234);
          assert_eq!(p.read(&sys, 0x4000_6000, 2) & 0xFFFF, 0x1234,
              "PMA descriptor word round-trips at 0x40006000");
          // (Harness routing usbwb_* -> this block proven live by the
          // JS probe: usbwb_reset latches ISTR.RESET on the F0 map.)
        }
    }

    // Regression pin for the f0x2 double-borrow: a caller-held probe
    // borrow on an unrelated slot (USART4, visited before USB in
    // base order) must not panic the harness slot scan — phase 1
    // skips borrowed slots (try_borrow_mut), phase 2 borrows only
    // the found USB slot.
    #[test]
    fn usbwb_scan_skips_borrowed_slots() {
        let p = f0x2_peripherals();
        let sys = crate::system::test_dummy_system();
        let s = slot(&p, 0x4000_4C00, "USART4");
        let _held = s.peripheral.borrow_mut();
        p.usbwb_reset(&sys); // must not panic on the held USART4 borrow
        drop(_held);
        assert_ne!(p.read(&sys, 0x4000_5C44, 2) & (1 << 10), 0,
            "usbwb_reset reaches the F0 USB block under a held probe borrow");
    }

    // STM32G071 (stm32g071.svd): GPIO at 0x50000000 (the OTG-FS
    // supplement must yield — build proves no overlap panic), DBG
    // alias at 0x40015800, RCC fires the G0 flip (RCC_CRRCR) with
    // CFGR@0x08 SWS compose + CSR reset-flag remap, DMA1/DMA2 fire
    // the F1 channel flip via DMA_CCR1 names, ADC claims new
    // layout, LPUART claims (plain name, IRQ29, wb layout),
    // DMAMUX/UCPD1/VREFBUF/COMP claim, EXTI claims at 0x40021800
    // (seat map differs — documented gap, slot only).
    #[test]
    fn g071_map_claims_and_g0_rcc_flip() {
        let sys = crate::system::test_dummy_system();
        let p = g071_peripherals();
        slot(&p, 0x5000_0000, "GPIOA");
        slot(&p, 0x4001_5800, "DBG");
        slot(&p, 0x4002_0800, "DMAMUX");
        slot(&p, 0x4000_A000, "UCPD1");
        slot(&p, 0x4001_0030, "VREFBUF");
        slot(&p, 0x4001_0200, "COMP");
        slot(&p, 0x4002_1800, "EXTI");
        slot(&p, 0x4000_8000, "LPUART");
        assert_eq!(p.syscfg_base, 0x4001_0000, "SYSCFG dispatch window");
        { // RCC: G0 flip + seats
            let s = slot(&p, 0x4002_1000, "RCC");
            let mut b = s.peripheral.borrow_mut();
            let r = b.as_any_mut().downcast_mut::<rcc::Rcc>().expect("RCC type");
            assert!(r.g0_layout(), "G071 RCC takes the G0 flip");
            assert!(!r.f3_layout() && !r.wb_layout(), "G071 RCC takes no other flip");
        }
        // CFGR@0x08: SW=011 (PLL) -> SWS mirrors at [5:3].
        p.write(&sys, 0x4002_1000 + 0x08, 4, 0x3);
        let cfgr = p.read(&sys, 0x4002_1000 + 0x08, 4);
        assert_eq!(cfgr & 0x7, 0x3, "G0 CFGR SW readback");
        assert_eq!((cfgr >> 3) & 0x7, 0x3, "G0 CFGR SWS mirrors SW");
        // APBENR1@0x3C verbatim store.
        p.write(&sys, 0x4002_1000 + 0x3C, 4, 0x5);
        assert_eq!(p.read(&sys, 0x4002_1000 + 0x3C, 4), 0x5, "G0 APBENR1 seat");
        // CSR@0x60: power-on PINRSTF@25 + PWRONRSTF@26 (canonical 26/27 remapped).
        let csr = p.read(&sys, 0x4002_1000 + 0x60, 4);
        assert_ne!(csr & (1 << 25), 0, "G0 CSR PINRSTF remap");
        assert_ne!(csr & (1 << 26), 0, "G0 CSR PWRONRSTF remap");
        { // DMA1/DMA2: F1 flip via DMA_CCR1 names
            for base in [0x4002_0000u32, 0x4002_0400] {
                let s = slot(&p, base, "DMA");
                let mut b = s.peripheral.borrow_mut();
                let d = b.as_any_mut().downcast_mut::<dma::Dma>().expect("DMA type");
                assert!(d.f1_layout(), "G071 DMA at {base:#x} takes the F1 channel flip");
            }
        }
        { // DMA seats: DMA1 grouped 9/10/10/11 (SVD); DMA2 channels
          // 1-5 ride the shared vector-11 name segment on DMA1's block.
            let s = slot(&p, 0x4002_0000, "DMA1");
            let mut b = s.peripheral.borrow_mut();
            let d = b.as_any_mut().downcast_mut::<dma::Dma>().expect("DMA type");
            assert_eq!(d.f1_seats(), Some([9, 10, 10, 11, 11, 11, 11, 11]),
                "G071 DMA1 SVD grouped seats");
            let s = slot(&p, 0x4002_0400, "DMA2");
            let mut b = s.peripheral.borrow_mut();
            let d = b.as_any_mut().downcast_mut::<dma::Dma>().expect("DMA type");
            let seats = d.f1_seats().expect("G071 DMA2 seats from the shared segment");
            assert_eq!(&seats[..5], &[11, 11, 11, 11, 11],
                "G071 DMA2 CH1-5 share vector 11 (SVD name segment)");
        }
        { // ADC: claim + new layout (ADC_ISR spelling)
            let s = slot(&p, 0x4001_2400, "ADC");
            let mut b = s.peripheral.borrow_mut();
            let a = b.as_any_mut().downcast_mut::<adc::Adc>().expect("ADC type");
            assert!(a.new_layout(), "G071 ADC takes the ISR-seat new layout");
        }
        { // LPUART: claim + wb layout + shared IRQ29 arm
            let s = slot(&p, 0x4000_8000, "LPUART");
            let mut b = s.peripheral.borrow_mut();
            let u = b.as_any_mut().downcast_mut::<usart::Usart>().expect("USART type");
            assert!(u.wb_layout(), "G071 LPUART takes the new-style layout");
            assert_eq!(u.irq(), 29, "G071 LPUART shares USART3_USART4_LPUART1 IRQ29");
        }
    }

    // STM32WB09/WB05 census (ST 1.20.0 SVDs, Cortex-M0+): the WB0
    // spellings differ from every claim name the models knew —
    // PWRC (not PWR), plain "USART"/"LPUART", plain "DMA", "TRNG"
    // (WB09) vs "RNG" (WB05), SYSTEM_CTRL identity at 0x40000000.
    // Boot-critical pins: PWRC takes the wb0 flip (SR2 SMPSRDY —
    // SystemInit polls it; a hole hangs NUCLEO_WB09KE boot), USART
    // claims at IRQ8 with the new-style layout, DMA takes the F1
    // channel flip, GPIO BRR@0x28 present. RCC takes the WB flip via
    // the RFSWHSECR discriminator (CR/CFGR compose matches WB0;
    // ENR seats differ in storage only — documented residual).
    #[test]
    fn wb0_map_claims_and_pwrc_flip() {
        let sys = crate::system::test_dummy_system();
        for (p, rng_name) in [(wb09_peripherals(), "TRNG"), (wb05_peripherals(), "RNG")] {
            slot(&p, 0x4800_0000, "GPIOA");
            slot(&p, 0x4810_0000, "GPIOB");
            slot(&p, 0x4840_0000, "RCC");
            slot(&p, 0x4100_4000, "USART");
            slot(&p, 0x4100_5000, "LPUART");
            slot(&p, 0x4870_0000, "DMA");
            slot(&p, 0x4880_0000, "DMAMUX");
            slot(&p, 0x4860_0000, rng_name);
            slot(&p, 0x4830_0000, "PKA");
            slot(&p, 0x4100_6000, "ADC");
            slot(&p, 0x4100_0000, "I2C1");
            slot(&p, 0x4100_7000, "SPI3");
            slot(&p, 0x4820_0000, "CRC");
            slot(&p, 0x4000_4000, "RTC");
            slot(&p, 0x4000_3000, "IWDG");
            slot(&p, 0x4000_2000, "TIM2");
            slot(&p, 0x4000_1000, "FLASH_CTRL");
            // RCC: RFSWHSECR discriminator takes the WB flip (CR
            // HSIRDY@10 compose — ClockConfig's HSI-ready poll) plus
            // the wb0 refinement (HSIPLLON@13 -> HSIPLLRDY@14).
            {
                let s = slot(&p, 0x4840_0000, "RCC");
                let mut b = s.peripheral.borrow_mut();
                let r = b.as_any_mut().downcast_mut::<rcc::Rcc>().expect("RCC type");
                assert!(r.wb_layout(), "WB0 RCC takes the WB flip via RFSWHSECR");
                assert!(r.wb0_layout(), "WB0 RCC takes the wb0 refinement");
            }
            assert_ne!(p.read(&sys, 0x4840_0000, 4) & (1 << 10), 0,
                "WB RCC CR HSIRDY@10 composed");
            p.write(&sys, 0x4840_0000, 4, (1 << 13) | (1 << 8)); // HSIPLLON|HSION
            let cr = p.read(&sys, 0x4840_0000, 4);
            assert_ne!(cr & (1 << 14), 0, "HSIPLLRDY@14 composes from HSIPLLON@13");
            assert_ne!(cr & (1 << 10), 0, "HSIRDY@10 stays composed");
            // FLASH_CTRL CONFIG wait-state RMW round-trips
            // (HAL_RCC_ClockConfig confirm read at 0x40001004).
            p.write(&sys, 0x4000_1004, 4, (p.read(&sys, 0x4000_1004, 4) & !0x30) | 0x10);
            assert_eq!(p.read(&sys, 0x4000_1004, 4) & 0x30, 0x10,
                "FLASH_CTRL CONFIG wait-state bits round-trip");
            // PWRC: claim + wb0 flip + SMPSRDY composed.
            {
                let s = slot(&p, 0x4850_0000, "PWRC");
                let mut b = s.peripheral.borrow_mut();
                let pw = b.as_any_mut().downcast_mut::<pwr::Pwr>().expect("PWR type");
                assert!(pw.wb0_layout(), "WB0 PWRC takes the wb0 flip");
            }
            assert_eq!(p.read(&sys, 0x4850_0014, 4) & (1 << 2), 1 << 2,
                "PWRC SR2 SMPSRDY reads 1 at reset");
            assert_eq!(p.read(&sys, 0x4850_0010, 4), 0, "PWRC SR1 reset 0");
            // USART: plain-name claim, IRQ8 (stm32wb09.h), wb layout.
            {
                let s = slot(&p, 0x4100_4000, "USART");
                let mut b = s.peripheral.borrow_mut();
                let u = b.as_any_mut().downcast_mut::<usart::Usart>().expect("USART type");
                assert!(u.wb_layout(), "WB0 USART takes the new-style layout");
                assert_eq!(u.irq(), 8, "WB0 USART1_IRQn = 8");
            }
            // DMA: plain-name claim + F1 channel flip (DMA_CCR1 names).
            {
                let s = slot(&p, 0x4870_0000, "DMA");
                let mut b = s.peripheral.borrow_mut();
                let d = b.as_any_mut().downcast_mut::<dma::Dma>().expect("DMA type");
                assert!(d.f1_layout(), "WB0 DMA takes the F1 channel flip");
            }
            // SYSTEM_CTRL identity (SVD reset values, all WB0 parts).
            assert_eq!(p.read(&sys, 0x4000_0000, 4), 0x0000_0120,
                "SYSTEM_CTRL DIE_ID SVD reset");
            assert_eq!(p.read(&sys, 0x4000_0004, 4), 0x0202_8041,
                "SYSTEM_CTRL JTAG_ID WB05/WB09 reset");
            // GPIO BRR store (digitalWrite LOW path on WB0 silicon).
            p.write(&sys, 0x4800_0014, 4, 0x2); // GPIOA ODR PA1
            p.write(&sys, 0x4800_0028, 4, 0x2); // GPIOA BRR PA1
            assert_eq!(p.read(&sys, 0x4800_0014, 4) & 0x2, 0, "GPIO BRR clears ODR");
            // I2C: I2C_-prefixed TIMINGR/ISR flip lands (WB0 SVD has
            // no interrupt entries — seats fall back to name defaults).
            {
                let s = slot(&p, 0x4100_0000, "I2C1");
                let mut b = s.peripheral.borrow_mut();
                let i = b.as_any_mut().downcast_mut::<i2c::I2c>().expect("I2C type");
                assert!(i.wb_layout(), "WB0 I2C takes the new-style layout");
            }
        }
    }
}

#[cfg(test)]
mod h7_tests {
    use super::*;

    fn h743_peripherals() -> Peripherals {
        Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h743.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    // STM32H743ZI bring-up census pin: the H7 map must build without
    // the finish_registration overlap panic (the unconditional USB
    // FS push at 0x50000000 used to collide with the SVD-claimed
    // LTDC @0x50001000 / WWDG @0x50003000), key H7-seated blocks must
    // claim at their 0x5802/0x4802/0x5200 bases, the known missing
    // models must stay benign holes, and the new-style USART layout
    // flip must fire (ISR+TDR) while RCC stays unflipped (H7 RCC has
    // no APB1ENR1 — its reseat is future work, pinned here so the
    // flip detection cannot silently change meaning).
    #[test]
    fn h743_map_claims_and_holes() {
        let p = h743_peripherals();
        for (base, what) in [
            (0x5802_4400u32, "RCC (H7 AHB4 seat)"),
            (0x5802_4800, "PWR"),
            (0x4000_4800, "USART3 (VCP)"),
            (0x4001_1000, "USART1"),
            (0x5802_0000, "GPIOA"),
            (0x5802_0400, "GPIOB (LED PB0)"),
            (0x5802_0C00, "GPIOD (USART3 PD8/PD9)"),
            (0x5000_1000, "LTDC (inside the old USB-FS push range)"),
            (0x5000_0000, "USB_OTG_FS regs page (fragmented seat)"),
            (0x5000_2000, "USB_OTG_FS EP1 DFIFO page (fragmented seat)"),
            (0x5000_4000, "USB_OTG_FS EP3 DFIFO page (fragmented seat)"),
            (0x4008_0000, "OTG2_HS (H7 FS core, IRQ101, SVD-presence gated)"),
            (0x5200_5000, "QUADSPI (SVD claim, not the 0xA0001000 fallback)"),
            (0x5802_6400, "HSEM"),
            (0x4002_8000, "Ethernet_MAC"),
            (0x5200_7000, "SDMMC1 (SDIO alias)"),
            (0x5200_3000, "JPEG (H7 codec, full 0x800 window)"),
            (0x5200_0000, "MDMA (16ch, +0x440 special-case size)"),
            (0x5802_5400, "BDMA"),
            (0x4002_0800, "DMAMUX1"),
            (0x5802_5800, "DMAMUX2"),
            (0x4802_2400, "SDMMC2 (SDIO alias)"),
            (0x4000_9000, "OPAMP (H7)"),
            (0x5800_3800, "COMP1 (H7 dedicated comp_h7 model)"),
            (0x5800_3C00, "VREFBUF"),
            (0x5200_2000, "Flash (H7 CR1/SR1 seats, reseated)"),
            (0x5800_0000, "EXTI (CPUIMR1 reseat)"),
            (0x4002_2000, "ADC1 (new-family ISR seats)"),
            (0x4000_A000, "FDCAN1 (fdcan model)"),
            (0x4000_AC00, "FDCAN1 message RAM window"),
            (0x4000_A400, "FDCAN2 (fdcan model)"),
            (0x4002_0000, "DMA1"),
            (0x4000_4000, "SPDIFRX (H7 name alias)"),
            (0x4001_4000, "TIM15"),
            (0x5800_2800, "LPTIM3"),
            (0x5800_2C00, "LPTIM4"),
            (0x5800_3000, "LPTIM5"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x}");
        }
        // (COMP1 @0x58003800 moved to the claimed list above: the
        // H7 dedicated comp_h7 model claims it by exact SVD name.)
        // Exactly one slot covers the LTDC base (no USB-FS shadow).
        let covering: Vec<u32> = p.peripherals.iter()
            .filter(|s| s.start <= 0x5000_1000 && 0x5000_1000 < s.end)
            .map(|s| s.start).collect();
        assert_eq!(covering, vec![0x5000_1000], "LTDC window has exactly its own slot");
        // New-style USART flip fires on H7 (USART1 carries ISR+TDR;
        // USART3/UART blocks derive from it), RCC does not flip.
        let usart3 = p.peripherals.iter().find(|s| s.start == 0x4000_4800).unwrap();
        assert!(usart3.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<usart::Usart>().unwrap().wb_layout(),
            "USART3 must flip to the new layout on H7");
        let rcc = p.peripherals.iter().find(|s| s.start == 0x5802_4400).unwrap();
        assert!(!rcc.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<rcc::Rcc>().unwrap().wb_layout(),
            "H7 RCC has no APB1ENR1: WB flip must not fire");
        // Readback proof at H7 seats: USART3 CR1 (new layout, +0x00)
        // and GPIOB MODER/ODR (PB0 output high).
        let sys = crate::system::test_dummy_system();
        p.write(&sys, 0x4000_4800, 4, 0x2008); // CR1 = UE|TE
        assert_eq!(p.read(&sys, 0x4000_4800, 4) & 0x2008, 0x2008, "USART3 CR1 readback");
        p.write(&sys, 0x5802_0400, 4, 1); // GPIOB MODER: PB0 output
        assert_eq!(p.read(&sys, 0x5802_0400, 4) & 3, 1, "GPIOB MODER readback");
        p.write(&sys, 0x5802_0414, 4, 1); // GPIOB ODR: PB0 high
        assert_eq!(p.read(&sys, 0x5802_0414, 4) & 1, 1, "GPIOB ODR readback");
        // H7 reseat readbacks at the real bases: RCC AHB4ENR@+0xE0
        // (the probe_h743 case that read 0 pre-flip), PWR CR1 SVOS,
        // EXTI CPUIMR1, FLASH KEYR1 unlock at CR1 LOCK1.
        p.write(&sys, 0x5802_44E0, 4, 1 << 3); // RCC AHB4ENR GPIODEN
        assert_eq!(p.read(&sys, 0x5802_44E0, 4) & (1 << 3), 1 << 3, "RCC AHB4ENR readback");
        p.write(&sys, 0x5802_4800, 4, (1 << 4) | (1 << 14)); // PWR CR1 PVDE+SVOS=01
        assert_eq!(p.read(&sys, 0x5802_4800, 4) & ((1 << 4) | (0x3 << 14)),
            (1 << 4) | (1 << 14), "PWR CR1 readback");
        p.write(&sys, 0x5800_0080, 4, 1 << 5); // EXTI CPUIMR1 line5
        assert_eq!(p.read(&sys, 0x5800_0080, 4) & (1 << 5), 1 << 5, "EXTI CPUIMR1 readback");
        assert_eq!(p.read(&sys, 0x5200_200C, 4) & 1, 1, "FLASH CR1 LOCK1 at reset");
        p.write(&sys, 0x5200_2004, 4, 0x45670123); // FLASH KEYR1 key1
        p.write(&sys, 0x5200_2004, 4, 0xCDEF89AB); // FLASH KEYR1 key2
        assert_eq!(p.read(&sys, 0x5200_200C, 4) & 1, 0, "FLASH KEYR1 unlock clears LOCK1");
    }

    // H7 FMC register seat (regs live AT the SVD slot base 0x52004000)
    // + H745 claims: Ethernet_DMA fallback (MAC claimed, DMA block
    // absent in H745 SVDs) and IWDG1/2 + WWDG1/2 watchdog aliases.
    #[test]
    fn h7_fmc_eth_dma_watchdog_claims() {
        let sys = crate::system::test_dummy_system();
        let p = h743_peripherals();
        p.write(&sys, 0x5200_4000, 4, 0x1234_5678); // FMC BCR1
        assert_eq!(p.read(&sys, 0x5200_4000, 4), 0x1234_5678, "H743 FMC BCR1 at SVD base");
        p.write(&sys, 0x5200_4004, 4, 0xFFFF_FFFF); // FMC BTR1 (30-bit mask)
        assert_eq!(p.read(&sys, 0x5200_4004, 4), 0x3FFF_FFFF, "H743 FMC BTR1 masked");
        let p = Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h745.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        p.write(&sys, 0x4002_9000, 4, 1); // ETH DMA DMABMR
        assert_eq!(p.read(&sys, 0x4002_9000, 4) & 1, 1, "H745 ETH DMA fallback claimed");
        p.write(&sys, 0x5800_4800, 4, 0x5555); // IWDG1 KR unlock (PR/RLR are KR-gated)
        p.write(&sys, 0x5800_4804, 4, 2); // IWDG1 PR
        assert_eq!(p.read(&sys, 0x5800_4804, 4) & 7, 2, "H745 IWDG1 alias claimed");
        p.write(&sys, 0x5800_4C00, 4, 0x5555); // IWDG2 KR unlock
        p.write(&sys, 0x5800_4C08, 4, 0x123); // IWDG2 RLR
        assert_eq!(p.read(&sys, 0x5800_4C08, 4) & 0xFFF, 0x123, "H745 IWDG2 alias claimed");
        p.write(&sys, 0x5000_3000, 4, 0xFF); // WWDG1 CR (WDGA + counter)
        assert_eq!(p.read(&sys, 0x5000_3000, 4) & 0xFF, 0xFF, "H745 WWDG1 alias claimed");
        p.write(&sys, 0x4000_2C00, 4, 0xC0); // WWDG2 CR
        assert_eq!(p.read(&sys, 0x4000_2C00, 4) & 0xFF, 0xC0, "H745 WWDG2 alias claimed");
    }

    // H743 fragmented USB FS seat, end-to-end through the real SVD map:
    // harness enumeration + SETUP status pop on the regs page, an EP1
    // IN roundtrip whose data word enters via the translated EP1 DFIFO
    // page (0x50002000 -> model offset 0x2000), and LTDC/WWDG neighbor
    // readbacks proving the SVD owners kept their pages. The EP0 DFIFO
    // page (0x50001000) is LTDC's — F4-compiled firmware cannot drive
    // EP0 data over this seat (documented blocker; H7 silicon's FS
    // core is OTG2 at 0x40080000).
    #[test]
    fn h743_usb_fs_fragmented_smoke() {
        let p = h743_peripherals();
        let sys = crate::system::test_dummy_system();
        assert_ne!(p.read(&sys, 0x5000_0900, 4) & (1 << 15), 0,
            "DIEPCTL0 USBACTEP at reset");
        assert_eq!(p.read(&sys, 0x5000_0014, 4), 0, "GINTSTS at reset: CMOD=device(0), nothing latched");
        // Harness calls address the fragmented core EXPLICITLY: the FS
        // harness (usb_*) now prefers the real OTG2 core on H7 maps
        // (see with_usb_hs demotion + h743_otg2_hs_fs_seat_smoke).
        p.with_usb_at(0x5000_0000, |u| u.host_reset(&sys));
        p.with_usb_at(0x5000_0000, |u| u.host_enumerated(&sys));
        p.with_usb_at(0x5000_0000, |u| u.inject_setup(&sys,
            &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x12, 0x00]));
        assert_eq!(p.read(&sys, 0x5000_0020, 4), (6 << 17) | (8 << 4),
            "GRXSTSP SETUP word (ep0, len 8, pktsts SETUP)");
        // EP1 IN: DIEPTSIZ1 XFRSIZ=64, DFIFO word "ABCD" via the
        // fragmented page, then DIEPCTL1 EPENA|MPSIZ64 completes it.
        p.write(&sys, 0x5000_0930, 4, 4); // DIEPTSIZ1 XFRSIZ=4 (only "ABCD" pushed)
        p.write(&sys, 0x5000_2000, 4, 0x4443_4241);
        p.write(&sys, 0x5000_0920, 4, (1 << 31) | 64);
        assert_eq!(p.with_usb_at(0x5000_0000, |u| u.take_in(1)).unwrap_or_default(),
            b"ABCD".to_vec(), "EP1 IN blob via translated DFIFO page");
        // SVD neighbors keep their pages after USB activity.
        p.write(&sys, 0x5000_1008, 4, 0x0007_0007); // LTDC SSCR
        assert_eq!(p.read(&sys, 0x5000_1008, 4), 0x0007_0007, "LTDC SSCR readback");
        p.write(&sys, 0x5000_3000, 4, 0x40); // WWDG CR: WDGA + counter 0x40
        assert_eq!(p.read(&sys, 0x5000_3000, 4) & 0xFF, 0x40, "WWDG CR readback");
    }

    // H7 OTG2 FS seat (the real FS core on H743/H745, SVD OTG2_HS_*
    // @0x40080000, IRQ 101), end-to-end through the real SVD map:
    // DIEPCTL0 USBACTEP at +0x900 via absolute 0x40080900, harness
    // enumeration + SETUP GRXSTSP pop through the FS harness (usb_*,
    // which demotes the fragmented phantom below OTG2), SETUP bytes
    // read back through the EP0 DFIFO page @0x40081000 (LTDC's twin
    // page at 0x50001000 is exactly what this seat fixes), an EP1 IN
    // roundtrip via the EP1 DFIFO page @0x40082000, and LTDC/WWDG
    // neighbors intact. Mirrors h743_usb_fs_fragmented_smoke at the
    // OTG2 offsets; the H745 map claims the same seat.
    #[test]
    fn h743_otg2_hs_fs_seat_smoke() {
        let p = h743_peripherals();
        let sys = crate::system::test_dummy_system();
        assert!(p.peripherals.iter().any(|s| s.start == 0x4008_0000),
            "OTG2 slot must claim at 0x40080000 on H743");
        assert_ne!(p.read(&sys, 0x4008_0900, 4) & (1 << 15), 0,
            "OTG2 DIEPCTL0 USBACTEP at reset (absolute 0x40080900)");
        assert_eq!(p.read(&sys, 0x4008_0014, 4), 0, "OTG2 GINTSTS at reset: CMOD=device(0), nothing latched");
        // FS harness (usb_*) must resolve to OTG2 here, not the
        // fragmented phantom — that resolution is what the H7-native
        // firmware proof drives.
        p.usb_reset(&sys);
        p.usb_enumerated(&sys);
        p.usb_inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x12, 0x00]);
        assert_eq!(p.read(&sys, 0x4008_0020, 4), (6 << 17) | (8 << 4),
            "OTG2 GRXSTSP SETUP word (ep0, len 8, pktsts SETUP)");
        // SETUP bytes through the EP0 DFIFO page (guest FIFO0 reads).
        assert_eq!(p.read(&sys, 0x4008_1000, 4), 0x0100_0680, "OTG2 FIFO0 SETUP word0");
        assert_eq!(p.read(&sys, 0x4008_1000, 4), 0x0012_0000, "OTG2 FIFO0 SETUP word1");
        // EP1 IN: DIEPTSIZ1 XFRSIZ=4 (only "ABCD" pushed), DFIFO word
        // via the EP1 DFIFO page, then DIEPCTL1 EPENA|MPSIZ64 completes it.
        p.write(&sys, 0x4008_0930, 4, 4);
        p.write(&sys, 0x4008_2000, 4, 0x4443_4241);
        p.write(&sys, 0x4008_0920, 4, (1 << 31) | 64);
        assert_eq!(p.usb_take_in(1), b"ABCD".to_vec(),
            "OTG2 EP1 IN blob via DFIFO1 page (FS harness -> OTG2)");
        // SVD neighbors keep their pages after USB activity.
        p.write(&sys, 0x5000_1008, 4, 0x0007_0007); // LTDC SSCR
        assert_eq!(p.read(&sys, 0x5000_1008, 4), 0x0007_0007, "LTDC SSCR readback");
        p.write(&sys, 0x5000_3000, 4, 0x40); // WWDG CR
        assert_eq!(p.read(&sys, 0x5000_3000, 4) & 0xFF, 0x40, "WWDG CR readback");
        // H745 claims the same OTG2 seat (same SVD-presence detection).
        let p745 = Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32h745.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        assert!(p745.peripherals.iter().any(|s| s.start == 0x4008_0000),
            "OTG2 slot must claim at 0x40080000 on H745");
        assert_ne!(p745.read(&sys, 0x4008_0900, 4) & (1 << 15), 0,
            "H745 OTG2 DIEPCTL0 USBACTEP at reset");
    }
}

#[cfg(test)]
mod variants2_tests {
    use super::*;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    // Variants-round-2 census pins: the ST-tool SVDs spell four blocks
    // differently from the names the models claim (F767 "Flash"/"LTCD",
    // L432 "SDMMC"/"DFSDM"/"ADC123_Common", F413 "DFSDM2"). Each accept
    // is pinned by a slot claim + readback at the SVD base; the F767
    // Flash accept is the load-bearing one (Arduino SystemInit polls
    // FLASH_ACR LATENCY — a benign-0 hole hangs every F767 boot).
    #[test]
    fn f767_map_claims_flash_ltdc_dfsdm() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f767.svd"));
        for (base, what) in [
            (0x4002_3C00u32, "Flash (ST SVD spelling)"),
            (0x4001_6800, "LTCD (ST SVD spelling of LTDC)"),
            (0x4001_7400, "DFSDM (ST generic spelling)"),
            (0x4001_2C00, "SDMMC1"),
            (0x4002_8000, "Ethernet_MAC"),
            (0x5005_1000, "JPEG"),
            (0x4000_4000, "SPDIFRX"),
            (0xA000_1000, "QUADSPI"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the F767 map");
        }
        // FLASH ACR write/readback through the claimed block.
        p.write(&sys, 0x4002_3C00, 4, 0x705);
        assert_eq!(p.read(&sys, 0x4002_3C00, 4) & 0x705, 0x705, "F767 FLASH ACR readback");
        // LTDC SSCR readback through the LTCD claim.
        p.write(&sys, 0x4001_6808, 4, 0x0007_0007);
        assert_eq!(p.read(&sys, 0x4001_6808, 4), 0x0007_0007, "F767 LTCD SSCR readback");
        // DFSDM vectors come from the SVD (DFSDM1_FLT0..3 = 99..102),
        // not the model's L476 defaults.
        let d = p.peripherals.iter().find(|s| s.start == 0x4001_7400).unwrap();
        let mut b = d.peripheral.borrow_mut();
        let d = b.as_any_mut()
            .downcast_mut::<dfsdm::Dfsdm>().expect("F767 DFSDM slot is a Dfsdm");
        assert_eq!(d.flt_irq(), [99, 100, 101, 102], "F767 DFSDM vectors from SVD");
    }

    #[test]
    fn f413_map_claims_dfsdm2_and_aes() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f413.svd"));
        for (base, what) in [
            (0x4001_6000u32, "DFSDM1"),
            (0x4001_6400, "DFSDM2"),
            (0x5006_0000, "AES (Cryp alias)"),
            (0x4001_2C00, "SDIO"),
            (0x4001_5800, "SAI (generic name)"),
            (0x6000_0000, "FSMC full-span slot"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the F413 map");
        }
        let d = p.peripherals.iter().find(|s| s.start == 0x4001_6400).unwrap();
        let mut b = d.peripheral.borrow_mut();
        let d = b.as_any_mut()
            .downcast_mut::<dfsdm::Dfsdm>().expect("F413 DFSDM2 slot is a Dfsdm");
        assert_eq!(d.flt_irq(), [98, 99, 100, 101], "F413 DFSDM2 vectors from SVD");
        // No Ethernet/LTDC silicon on F413: those bases stay holes
        // (no slot claims them; reads are benign-0 by the bus layer).
        assert!(!p.peripherals.iter().any(|s| s.start == 0x4002_8000),
            "no Ethernet_MAC slot on F413");
        // FSMC register window: the ST SVD seats the block at the banks
        // base (0x60000000); BCR1 must still land at 0xA0000000.
        p.write(&sys, 0xA000_0000, 4, 0x1011);
        assert_eq!(p.read(&sys, 0xA000_0000, 4) & 0x1011, 0x1011,
            "F413 FSMC BCR1 readback at the 0xA0000000 window");
    }

    #[test]
    fn l432_map_claims_sdmmc_dfsdm_adc_common_usb() {
        let p = from_svd_file(include_str!("../../../site/vendor/stm32l432.svd"));
        for (base, what) in [
            (0x4001_2800u32, "SDMMC (ST generic spelling)"),
            (0x4001_6000, "DFSDM (ST generic spelling)"),
            (0x5004_0300, "ADC123_Common (ST spelling)"),
            (0x4000_6800, "USB_FS (derived from USB_SRAM)"),
            (0x5006_0000, "AES (Cryp alias)"),
            (0x4000_7400, "DAC1"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the L432 map");
        }
        let usb = p.peripherals.iter().find(|s| s.start == 0x4000_6800).unwrap();
        assert!(usb.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<usb_wb::UsbWb>().is_some(),
            "L432 USB_FS slot is the UsbWb model");
        // L432 DFSDM1 vectors are the L476 quad by coincidence of the
        // SVD (DFSDM1_FLT0..3 = 61,62,63,42) — the hook must keep them.
        let d = p.peripherals.iter().find(|s| s.start == 0x4001_6000).unwrap();
        let mut b = d.peripheral.borrow_mut();
        let d = b.as_any_mut()
            .downcast_mut::<dfsdm::Dfsdm>().expect("L432 DFSDM slot is a Dfsdm");
        assert_eq!(d.flt_irq(), [61, 62, 63, 42], "L432 DFSDM vectors from SVD");
        // GPIO BRR@0x28 active on L432 (ST SVD omits the register;
        // WB-flip maps set has_brr family-wide — Arduino digitalWrite
        // LOW stores to BRR, LED-off hung before this).
        {
            let p2 = from_svd_file(include_str!("../../../site/vendor/stm32l432.svd"));
            let sys2 = crate::system::test_dummy_system();
            p2.write(&sys2, 0x4800_0400, 4, 1 << 6); // GPIOB MODER PB3 output
            p2.write(&sys2, 0x4800_0414, 4, 1 << 3); // ODR PB3 high
            assert_eq!(p2.read(&sys2, 0x4800_0414, 4) & (1 << 3), 1 << 3, "L432 PB3 ODR high");
            p2.write(&sys2, 0x4800_0428, 4, 1 << 3); // BRR PB3 reset
            assert_eq!(p2.read(&sys2, 0x4800_0414, 4) & (1 << 3), 0, "L432 PB3 ODR cleared via BRR");
        }
        // RCC L4 reseat must fire on L432 (PLLSAI1CFGR-only small-L4
        // discriminator; Arduino SystemInit hung in OscConfig before).
        let rcc_slot = p.peripherals.iter().find(|s| s.start == 0x4002_1000).unwrap();
        assert!(rcc_slot.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<rcc::Rcc>().unwrap().l4_layout(),
            "L432 RCC must flip to l4_layout");
    }

    #[test]
    fn wb55_rcc_not_l4_flipped() {
        // SMPSCR exclusion guard: WB55 carries PLLSAI1CFGR too, but it
        // takes the WB flip only — the widened L4 discriminator must
        // not also fire here.
        let p = from_svd_file(include_str!("../../../site/vendor/stm32wb55xx.svd"));
        let rcc_slot = p.peripherals.iter()
            .find(|s| s.start == 0x5800_0000).expect("WB RCC slot");
        let (l4, wb) = {
            let mut b = rcc_slot.peripheral.borrow_mut();
            let r = b.as_any_mut().downcast_mut::<rcc::Rcc>().unwrap();
            (r.l4_layout(), r.wb_layout())
        };
        assert!(!l4, "WB55 RCC must NOT flip to l4_layout");
        assert!(wb, "WB55 RCC must flip to wb_layout");
    }

    #[test]
    fn g431_map_claims_aes_sai_dac() {
        let p = from_svd_file(include_str!("../../../site/vendor/stm32g431.svd"));
        for (base, what) in [
            (0x5006_0000u32, "AES (Cryp alias)"),
            (0x4001_5400, "SAI (generic name)"),
            (0x5000_0800, "DAC1"),
            (0x5000_0300, "ADC12_Common"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the G431 map");
        }
        // No QUADSPI silicon on G431 (unlike G474), but from_svd's
        // guarded explicit fallback claims 0xA0001000 on every map
        // (the f417 "harmless superset" precedent) — inert until a
        // driver registers a flash image. Pin the behavior honestly.
        assert!(p.peripherals.iter().any(|s| s.start == 0xA000_1000),
            "QUADSPI fallback slot present (inert superset) on G431");
        // RCC WB reseat must fire on G431 (RCC_-prefixed SVD register
        // names; Arduino HAL_RCC_OscConfig timed out before the fix),
        // and the G0 flip must NOT also fire (G4 carries RCC_CRRCR too;
        // g0 wins read dispatch over wb — the exclusion pins that).
        let (wb, g0) = {
            let rcc_slot = p.peripherals.iter().find(|s| s.start == 0x4002_1000).unwrap();
            let mut b = rcc_slot.peripheral.borrow_mut();
            let r = b.as_any_mut().downcast_mut::<rcc::Rcc>().unwrap();
            (r.wb_layout(), r.g0_layout())
        };
        assert!(wb, "G431 RCC must flip to wb_layout (RCC_ prefix tolerance)");
        assert!(!g0, "G431 RCC must NOT flip to g0_layout (CRRCR exclusion)");
    }

    #[test]
    fn f405_map_claims_eth_and_c_adc() {
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f405.svd"));
        for (base, what) in [
            (0x4002_8000u32, "Ethernet_MAC"),
            (0x4002_3C00, "FLASH"),
            (0x4001_2300, "C_ADC (ADC common alias)"),
            (0xE004_2000, "DBG (DBGMCU alias)"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the F405 map");
        }
        // F405 has no LTDC/SAI silicon (unlike F407): no slots there.
        assert!(!p.peripherals.iter().any(|s| s.start == 0x4001_6800),
            "no LTDC slot on F405");
        // F4 GPIO has no BRR: the +0x28 seat stays inert (ODR unchanged).
        {
            let sys2 = crate::system::test_dummy_system();
            p.write(&sys2, 0x4002_0400, 4, 1 << 6);
            p.write(&sys2, 0x4002_0414, 4, 1 << 3);
            p.write(&sys2, 0x4002_0428, 4, 1 << 3);
            assert_eq!(p.read(&sys2, 0x4002_0414, 4) & (1 << 3), 1 << 3,
                "F405 BRR seat inert (F4 silicon has no BRR)");
        }
    }
}

#[cfg(test)]
mod f446_i2s_ext_tests {
    use super::*;

    // The ST STM32F446 SVD omits I2S2ext, but the silicon has it
    // (RM0390: 0x40003400, shared block with SPI2). from_svd registers it
    // explicitly when the window is unclaimed (guarded QSPI-style push);
    // the F446 board-matrix i2s_sai_test run caught the benign-0 hole
    // (the I2S2ext section read 0 while the SAI section passed).
    // I2S3ext is NOT on this silicon: SPDIF_RX owns 0x40004000 instead
    // (SVD-claimed), so the explicit push must yield there.
    #[test]
    fn f446_map_claims_i2s_ext_slots() {
        let sys = crate::system::test_dummy_system();
        let p = Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f446.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let slot2 = p.peripherals.iter().find(|s| s.start == 0x4000_3400)
            .expect("I2S2ext slot must claim at 0x40003400 on the F446 map");
        assert!(slot2.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<I2s>().is_some(), "0x40003400 is an I2s instance");
        p.write(&sys, 0x4000_3400, 4, 0x5678);
        assert_eq!(p.read(&sys, 0x4000_3400, 4), 0x5678, "I2S2ext CR1 write/read");
        // 0x40004000 stays SPDIF_RX (SVD-claimed), not I2s/Spi.
        let slot3 = p.peripherals.iter().find(|s| s.start == 0x4000_4000)
            .expect("SPDIF_RX slot must claim at 0x40004000 on the F446 map");
        assert!(slot3.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<I2s>().is_none(), "0x40004000 must not be I2s on F446");
    }
}

#[cfg(test)]
mod variants3_tests {
    use super::*;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    // Variants round-3 census pins (2026-12-14). Sources: ST
    // STM32_SVD 1.20.0 (same tool as the round-2 SVDs).
    // H750's SVD merges Ethernet into one "ETH" block @0x40028000
    // (size 0x11F0) where H743/H745 carry split Ethernet_MAC/MMC/
    // PTP/DMA entries. EthernetMac::new now aliases "ETH" to the
    // Mac block and the from_svd size arm clamps the slot to the
    // MAC window (0xC00) so the Ethernet_DMA fallback claims
    // +0x1000 (the H745 pattern). Pre-fix the whole ETH window was
    // a benign-0 hole (no name matched).
    #[test]
    fn h750_eth_merged_block_claims_mac_and_dma() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32h750.svd"));
        let mac = p.peripherals.iter().find(|s| s.start == 0x4002_8000)
            .expect("ETH slot must claim at 0x40028000 on the H750 map");
        assert!(mac.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<EthernetMac>().is_some(),
            "0x40028000 is an EthernetMac (Mac) on H750");
        assert_eq!(mac.end, 0x4002_8000 + 0xC00,
            "ETH slot clamps to the MAC window");
        let dma = p.peripherals.iter().find(|s| s.start == 0x4002_9000)
            .expect("Ethernet_DMA fallback must claim at 0x40029000 on H750");
        assert!(dma.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<EthernetMac>().is_some(),
            "0x40029000 is an EthernetMac (Dma) on H750");
        // MACCR write/readback through the alias (BlockType::Mac):
        // RE/TE are bits 2/3 (the F4 MACCR mask 0x32CF7EFC drops
        // bits 0/1), so assert those stored bits rather than the word.
        p.write(&sys, 0x4002_8000, 4, 0xC);
        assert_eq!(p.read(&sys, 0x4002_8000, 4) & 0xC, 0xC,
            "H750 ETH MACCR RE|TE write/read");
        // CRYP/HASH silicon exists on H750 (absent on H743).
        for (base, what) in [(0x4802_1000u32, "CRYP"), (0x4802_1400, "HASH")] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the H750 map");
        }
    }

    // H750's ST SVD prefixes PWR registers (PWR_CPUCR) where
    // H742/H743 spell them bare (CPUCR): the H7 PWR reseat must fire
    // on the prefixed spelling too. Pre-fix the slot ran the F4
    // layout — CR3 writes vanished and CSR1.ACTvOSRDY (bit13) never
    // composed, so WeAct H750VB Arduino spun forever in
    // ExitRun0Mode's LDOEN->ACTVOSRDY poll (Reset_Handler path;
    // H742II's empty ExitRun0Mode never polls it).
    #[test]
    fn h750_pwr_h7_layout_flips_on_prefixed_svd() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32h750.svd"));
        let slot = p.peripherals.iter().find(|s| s.start == 0x5802_4800)
            .expect("PWR slot must claim at 0x58024800 on the H750 map");
        assert!(slot.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<Pwr>().map(|w| w.h7_layout()).unwrap_or(false),
            "PWR h7_layout flipped on prefixed PWR_CPUCR");
        // H7 CSR1 compose: ACTVOSRDY@13 ready at reset, PVDO@4=1
        // (PVDE clear). The F4 layout read bit13=0/bit2=1 instead.
        let csr1 = p.read(&sys, 0x5802_4804, 4);
        assert_ne!(csr1 & (1 << 13), 0, "ACTVOSRDY ready on H750 PWR");
        // CR3 LDOEN@1 stores at the H7 seat (F4 layout dropped it).
        p.write(&sys, 0x5802_480C, 4, 1 << 1);
        assert_ne!(p.read(&sys, 0x5802_480C, 4) & (1 << 1), 0,
            "CR3 LDOEN stored on H750 PWR");
    }

    #[test]
    fn f469_map_claims_qspi_from_svd() {
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f469.svd"));
        for (base, what) in [
            (0xA000_1000u32, "QUADSPI (SVD claim; F429 has no QSPI entry)"),
            (0x4001_6800, "LTDC"),
            (0x4002_8000, "Ethernet_MAC"),
            (0x4002_9000, "Ethernet_DMA"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the F469 map");
        }
    }

    #[test]
    fn f769_map_claims_ltdc_spelling() {
        // The ST F769 SVD spells the block "LTDC" where the vendor
        // F767 SVD spells it "LTCD" (both accepted in Ltdc::new);
        // pin the F769 map claims it at the same base.
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f769.svd"));
        for (base, what) in [
            (0x4001_6800u32, "LTDC"),
            (0x4002_8000, "Ethernet_MAC"),
            (0xA000_1000, "QUADSPI"),
            (0x5005_1000, "JPEG"),
            (0xE004_2000, "DBG (DBGMCU alias)"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the F769 map");
        }
    }

    #[test]
    fn f765_map_claims_flash_ltdc_dbg_sdmmc() {
        // F765 census (2026-12-14): the F765 SVD (ST tool 1.20.0,
        // Arduino core cache) is the F767 sibling minus JPEG/DSI,
        // spelled "FLASH"/"LTDC"/"DBG"/"SPDIF_RX" (the F767 vendor
        // SVD spells "Flash"/"LTCD"/"DBGMCU"/"SPDIFRX"). Each accept
        // is pinned by a slot claim + readback/downcast at the SVD
        // base; the FLASH ACR readback is load-bearing (HAL
        // SystemInit polls FLASH_ACR LATENCY — a benign-0 hole hangs
        // every F7 boot). SDMMC2 must claim the Sdio model (PX4
        // FMU-v5's SD card sits on SDMMC1; both slots bind the card).
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f765.svd"));
        for (base, what) in [
            (0x4002_3C00u32, "FLASH"),
            (0x4001_6800, "LTDC"),
            (0xE004_2000, "DBG (DBGMCU alias)"),
            (0x4001_7400, "DFSDM"),
            (0x4001_2C00, "SDMMC1"),
            (0x4001_1C00, "SDMMC2"),
            (0x4002_8000, "Ethernet_MAC"),
            (0x4000_4000, "SPDIF_RX"),
            (0x4001_5C00, "SAI2"),
            (0xA000_1000, "QUADSPI"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the F765 map");
        }
        // F765 has no JPEG/DSI silicon (F767/F769 only): no JPEG slot.
        assert!(!p.peripherals.iter().any(|s| s.start == 0x5005_1000),
            "no JPEG slot on the F765 map");
        // FLASH ACR write/readback through the claimed block.
        p.write(&sys, 0x4002_3C00, 4, 0x705);
        assert_eq!(p.read(&sys, 0x4002_3C00, 4) & 0x705, 0x705, "F765 FLASH ACR readback");
        // LTDC SSCR readback through the LTDC claim.
        p.write(&sys, 0x4001_6808, 4, 0x0007_0007);
        assert_eq!(p.read(&sys, 0x4001_6808, 4), 0x0007_0007, "F765 LTDC SSCR readback");
        // SDMMC2 slot is the Sdio model, not a placeholder.
        let d = p.peripherals.iter().find(|s| s.start == 0x4001_1C00).unwrap();
        let mut b = d.peripheral.borrow_mut();
        assert!(b.as_any_mut().downcast_mut::<sdio::Sdio>().is_some(),
            "F765 SDMMC2 slot is an Sdio");
        // DFSDM vectors come from the SVD (DFSDM1_FLT0..3 = 99..102).
        let d = p.peripherals.iter().find(|s| s.start == 0x4001_7400).unwrap();
        let mut b = d.peripheral.borrow_mut();
        let d = b.as_any_mut()
            .downcast_mut::<dfsdm::Dfsdm>().expect("F765 DFSDM slot is a Dfsdm");
        assert_eq!(d.flt_irq(), [99, 100, 101, 102], "F765 DFSDM vectors from SVD");
    }

    #[test]
    fn h742_map_matches_h743_slots() {
        // Census verdict: the H742 ST SVD is peripheral-for-
        // peripheral identical to H743 (122 entries, same bases,
        // JPEG included) — the differences are flash size and
        // silicon options the SVD does not express.
        let p = from_svd_file(include_str!("../../../site/vendor/stm32h742.svd"));
        for (base, what) in [
            (0x4002_8000u32, "Ethernet_MAC"),
            (0x4002_9000, "Ethernet_DMA"),
            (0x5000_1000, "LTDC"),
            (0x5200_3000, "JPEG"),
            (0x5200_5000, "QUADSPI"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the H742 map");
        }
    }

    #[test]
    fn g491_map_claims_reduced_set() {
        let p = from_svd_file(include_str!("../../../site/vendor/stm32g491.svd"));
        for (base, what) in [
            (0x5000_0000u32, "ADC1"),
            (0x4000_6400, "FDCAN1"),
            (0x4000_4400, "USART2"),
            (0x4002_1000, "RCC (G4 seat)"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the G491 map");
        }
        // Silicon-absent blocks vs G474 must not claim slots:
        // no FMC window owner, no HRTIM window, no TIM5.
        assert!(!p.peripherals.iter().any(|s| s.start == 0x5200_4000),
            "no FMC slot on G491");
        assert!(!p.peripherals.iter().any(|s| s.start == 0x4000_0C00),
            "no TIM5 slot on G491");
    }
}
