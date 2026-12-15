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
pub mod dsi;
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
pub mod fpb;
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
pub mod ramcfg;
pub mod rif;
pub mod mhu;
pub mod utimer;
pub mod alif_spi;
pub mod alif_pad;
pub mod alif_i2c;
pub mod alif_usb;
pub mod alif_csi;
pub mod system_ctrl;
pub mod flash_ctrl;
pub mod gpdma;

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
use fpb::Fpb;
use itm::Itm;
use stir::Stir;
use usb::{UsbFs, UsbFsFrag};
use alif_usb::AlifUsb;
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
    /// JS driver called this after applying the queued FLASH program to
    /// guest memory; default no-op, overridden by WB0 FLASH_CTRL.
    fn flash_program_applied(&mut self) {}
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
    /// GTZC enforcement slot indices (gtzc.rs judge): MPCBB slot by
    /// MPCBB number-1, TZSC/TZIC slot by instance-1. Recorded by
    /// `gtzc_scan` at the end of finish_registration (post-sort, so
    /// indices stay valid); all-None on non-GTZC maps.
    pub(crate) gtzc_mpcbb: [Option<usize>; 4],
    pub(crate) gtzc_tzsc: [Option<usize>; 2],
    pub(crate) gtzc_tzic: [Option<usize>; 2],
    /// GTZC family geometry: 0 none, 1 U5 (GTZC1+GTZC2), 2 H5
    /// (GTZC1 only, MPCBB1-3), 3 L5 (single GTZC, MPCBB1/2).
    pub(crate) gtzc_geom: u8,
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
                return;
            }
        }
        // WB0 FLASH_CTRL queues its erases on the same channel.
        for slot in &self.peripherals {
            if slot.peripheral.borrow_mut().as_any_mut()
                .downcast_mut::<crate::peripherals::flash_ctrl::FlashCtrl>().is_some()
            {
                slot.peripheral.borrow_mut().flash_erase_applied();
                return;
            }
        }
    }

    /// The JS driver applied the queued FLASH program words to guest
    /// memory; tell the WB0 FLASH_CTRL model so it can drop busy and
    /// latch CMDDONE for the polling firmware.
    pub fn flash_program_applied(&self) {
        for slot in &self.peripherals {
            if slot.peripheral.borrow_mut().as_any_mut()
                .downcast_mut::<crate::peripherals::flash_ctrl::FlashCtrl>().is_some()
            {
                slot.peripheral.borrow_mut().flash_program_applied();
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

    /// Driver DMA gate by peripheral address: Some(queued RX count) iff
    /// `addr` is exactly a USART instance's RX data seat (DR at +0x04 on
    /// F4-layout instances, RDR at +0x24 on wb-layout ones), else None.
    /// The JS drain (site/emulator.js wProcessDma) gates peri->mem DMA
    /// completions on this count so a USART RX stream cannot complete
    /// before its NDTR bytes arrived. The old JS-side seat set listed
    /// only F4 DR seats, so every wb-layout RX DMA (H7/F7/WB/G4/L4/U5/
    /// H5/N6 consoles) completed instantly on every drain — a CIRC
    /// console RX stream re-pended its IRQ forever and starved the
    /// thread at fine step cadences (PX4 FMUv6C mkfatfs stall; the
    /// pend itself was never lost — NVIC/BASEPRI logic is correct).
    pub fn uart_rx_available_at(&self, addr: u32) -> Option<u32> {
        for slot in &self.peripherals {
            if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
                if let Some(u) = b.as_any_mut().downcast_mut::<usart::Usart>() {
                    let seat = slot.start + if u.wb_layout() { 0x24 } else { 4 };
                    if addr == seat {
                        return Some(u.rx_available());
                    }
                }
            }
        }
        None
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

    /// Run a closure on the FSMC controller (single instance per map;
    /// regs_at_zero maps serve it through FsmcWin slots sharing one
    /// core — first match wins, all aliases are the same instance).
    fn with_fsmc<R>(&self, f: impl FnOnce(&mut crate::peripherals::fsmc::Fsmc) -> R) -> Option<R> {
        for slot in &self.peripherals {
            let mut binding = slot.peripheral.borrow_mut();
            let a = binding.as_any_mut();
            if let Some(u) = a.downcast_mut::<crate::peripherals::fsmc::Fsmc>() {
                return Some(f(u));
            }
            if let Some(w) = a.downcast_mut::<crate::peripherals::fsmc::FsmcWin>() {
                let mut core = w.core().borrow_mut();
                return Some(f(&mut core));
            }
        }
        None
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
        use crate::peripherals::usb::{USB_AE3_BASE, USB_HS_BASE, USB_OTG2_BASE};
        const FS_BASE: u32 = 0x5000_0000;
        let otg2_present = self.peripherals.iter().any(|s| s.start == USB_OTG2_BASE);
        // AE3 first when present (its span-free claim exists only on
        // N6-stand-in maps; STM32 maps never contain the base, so the
        // chains below are byte-identical there).
        let chain: &[u32] = if hs {
            &[USB_AE3_BASE, USB_HS_BASE, USB_OTG2_BASE, FS_BASE]
        } else if otg2_present && self.usb_slot_is_fragmented(FS_BASE) {
            &[USB_AE3_BASE, USB_OTG2_BASE, FS_BASE, USB_HS_BASE]
        } else {
            &[USB_AE3_BASE, FS_BASE, USB_OTG2_BASE, USB_HS_BASE]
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

    /// Run a closure on the AE3 mailbox-USB model when its MHU-gated
    /// slot is claimed (AE3 maps only — STM32 maps never contain the
    /// base, §134). The harness `usb_*` exports try this FIRST: the
    /// with_usb_hs chain also lists the AE3 base first, but its
    /// downcast only knows UsbFs shapes, so an AlifUsb slot would
    /// resolve to None there instead of falling through — the AE3
    /// guest must be served by its own model, never the DWC2 core.
    fn with_alif_usb<R>(&self, f: impl FnOnce(&mut AlifUsb) -> R) -> Option<R> {
        let idx = self.peripherals.iter()
            .position(|s| s.start == crate::peripherals::usb::USB_AE3_BASE)?;
        let mut b = self.peripherals[idx].peripheral.borrow_mut();
        b.as_any_mut().downcast_mut::<AlifUsb>().map(f)
    }

    pub fn usb_reset(&self, sys: &System) {
        if self.with_alif_usb(|u| u.host_reset(sys)).is_some() {
            return;
        }
        if self.with_usb(|u| u.host_reset(sys)).is_some() {
            sys.p.nvic.borrow_mut().clear_pending(crate::peripherals::usb::USB_IRQ);
        }
    }

    pub fn usb_enumerated(&self, sys: &System) {
        if self.with_alif_usb(|u| u.host_enumerated(sys)).is_some() {
            return;
        }
        self.with_usb(|u| u.host_enumerated(sys));
    }

    pub fn usb_inject_setup(&self, sys: &System, data: &[u8]) {
        if self.with_alif_usb(|u| u.inject_setup(sys, data)).is_some() {
            return;
        }
        self.with_usb(|u| u.inject_setup(sys, data));
    }

    pub fn usb_inject_out(&self, sys: &System, ep: u32, data: &[u8]) {
        if self.with_alif_usb(|u| u.inject_out(sys, ep as usize, data)).is_some() {
            return;
        }
        self.with_usb(|u| u.inject_out(sys, ep as usize, data));
    }

    pub fn usb_take_in(&self, ep: u32) -> Vec<u8> {
        if let Some(r) = self.with_alif_usb(|u| u.take_in(ep as usize)) {
            return r;
        }
        self.with_usb(|u| u.take_in(ep as usize)).unwrap_or_default()
    }

    pub fn usb_in_status(&self, ep: u32) -> u32 {
        if let Some(r) = self.with_alif_usb(|u| u.in_status(ep as usize)) {
            return r;
        }
        self.with_usb(|u| u.in_status(ep as usize)).unwrap_or(0)
    }

    pub fn usb_out_status(&self, ep: u32) -> u32 {
        if let Some(r) = self.with_alif_usb(|u| u.out_status(ep as usize)) {
            return r;
        }
        self.with_usb(|u| u.out_status(ep as usize)).unwrap_or(0)
    }

    /// Harness = the cable: plug/unplug VBUS on the FS block (default
    /// present). Unplug suspends the device, stops SOF, latches SEDET.
    pub fn usb_set_vbus(&self, sys: &System, present: bool) {
        if self.with_alif_usb(|u| u.set_vbus(sys, present)).is_some() {
            return;
        }
        self.with_usb(|u| u.set_vbus(sys, present));
    }

    /// Internal-DMA progress (bytes moved while DMAEN set): (in, out).
    pub fn usb_dma_progress(&self, ep: u32) -> (u64, u64) {
        if let Some(r) = self.with_alif_usb(|u| u.dma_progress(ep as usize)) {
            return r;
        }
        self.with_usb(|u| u.dma_progress(ep as usize)).unwrap_or((0, 0))
    }

    /// HS microframe index (DSTS FNSOF low 3 bits) for the FS block —
    /// harness scope probe for the microframe schedule (FS stays 0:
    /// 1 ms frames have no microframes; HS counts 0..7).
    pub fn usb_uframe(&self) -> u32 {
        if let Some(r) = self.with_alif_usb(|u| u.uframe()) {
            return r;
        }
        self.with_usb(|u| u.uframe()).unwrap_or(0)
    }

    /// ULPI PHY packet wire rate in Mbit/s (480 HS / 12 FS) for the FS
    /// block — mirrors the GUSBCFG rate report for harness checks.
    pub fn usb_ulpi_rate(&self) -> u32 {
        if let Some(r) = self.with_alif_usb(|u| u.ulpi_rate_mbps()) {
            return r;
        }
        self.with_usb(|u| u.ulpi_rate_mbps()).unwrap_or(0)
    }

    /// HS variants of the host-side test API (same semantics, HS block).
    /// Each falls back to the FS block when no HS slot exists. The AE3
    /// mailbox core (HS-capable) answers first when claimed, exactly
    /// like the FS exports.
    pub fn usb_hs_reset(&self, sys: &System) {
        use crate::peripherals::usb::USB_HS_IRQ;
        if self.with_alif_usb(|u| u.host_reset(sys)).is_some() {
            return;
        }
        if self.with_usb_hs(true, |u| u.host_reset(sys)).is_some() {
            sys.p.nvic.borrow_mut().clear_pending(USB_HS_IRQ);
        }
    }

    pub fn usb_hs_enumerated(&self, sys: &System) {
        if self.with_alif_usb(|u| u.host_enumerated(sys)).is_some() {
            return;
        }
        self.with_usb_hs(true, |u| u.host_enumerated(sys));
    }

    pub fn usb_hs_inject_setup(&self, sys: &System, data: &[u8]) {
        if self.with_alif_usb(|u| u.inject_setup(sys, data)).is_some() {
            return;
        }
        self.with_usb_hs(true, |u| u.inject_setup(sys, data));
    }

    pub fn usb_hs_inject_out(&self, sys: &System, ep: u32, data: &[u8]) {
        if self.with_alif_usb(|u| u.inject_out(sys, ep as usize, data)).is_some() {
            return;
        }
        self.with_usb_hs(true, |u| u.inject_out(sys, ep as usize, data));
    }

    pub fn usb_hs_take_in(&self, ep: u32) -> Vec<u8> {
        if let Some(r) = self.with_alif_usb(|u| u.take_in(ep as usize)) {
            return r;
        }
        self.with_usb_hs(true, |u| u.take_in(ep as usize)).unwrap_or_default()
    }

    pub fn usb_hs_in_status(&self, ep: u32) -> u32 {
        if let Some(r) = self.with_alif_usb(|u| u.in_status(ep as usize)) {
            return r;
        }
        self.with_usb_hs(true, |u| u.in_status(ep as usize)).unwrap_or(0)
    }

    pub fn usb_hs_out_status(&self, ep: u32) -> u32 {
        if let Some(r) = self.with_alif_usb(|u| u.out_status(ep as usize)) {
            return r;
        }
        self.with_usb_hs(true, |u| u.out_status(ep as usize)).unwrap_or(0)
    }

    /// Harness = the cable on the HS block.
    pub fn usb_hs_set_vbus(&self, sys: &System, present: bool) {
        if self.with_alif_usb(|u| u.set_vbus(sys, present)).is_some() {
            return;
        }
        self.with_usb_hs(true, |u| u.set_vbus(sys, present));
    }

    /// HS internal-DMA progress (bytes moved while DMAEN set).
    pub fn usb_hs_dma_progress(&self, ep: u32) -> (u64, u64) {
        if let Some(r) = self.with_alif_usb(|u| u.dma_progress(ep as usize)) {
            return r;
        }
        self.with_usb_hs(true, |u| u.dma_progress(ep as usize)).unwrap_or((0, 0))
    }

    /// HS microframe index (DSTS FNSOF low 3 bits) for the HS block.
    pub fn usb_hs_uframe(&self) -> u32 {
        if let Some(r) = self.with_alif_usb(|u| u.uframe()) {
            return r;
        }
        self.with_usb_hs(true, |u| u.uframe()).unwrap_or(0)
    }

    /// ULPI rate for the HS block.
    pub fn usb_hs_ulpi_rate(&self) -> u32 {
        if let Some(r) = self.with_alif_usb(|u| u.ulpi_rate_mbps()) {
            return r;
        }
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
    /// moved the pixels): TCIF + the instance's IRQ seat when TCIE is set.
    /// Slot lookup is by type, not base: the DMA2D seat varies per
    /// family (F4/F7/U5 0x4002B000, H7 0x52001000, N6 0x48021000 — SVD
    /// census), and the old hardcoded 0x4002B000 match never completed
    /// H7/N6 jobs through this host fn (§209 defect, seatfix2 pin).
    pub fn dma2d_job_done(&self, sys: &System) {
        use crate::peripherals::dma2d::Dma2d;
        for slot in &self.peripherals {
            if let Some(d) = slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<Dma2d>() {
                d.job_done(sys);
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
                        scb.tz_swap_cfsr();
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
            self.scb2.borrow_mut().tz_swap_cfsr();
        } else {
            self.systick.borrow_mut().tz_swap_regs();
            self.nvic.borrow_mut().tz_swap_systick();
            self.scb.borrow_mut().tz_swap_vtor();
            self.scb.borrow_mut().tz_swap_cpacr();
            self.scb.borrow_mut().tz_swap_cfsr();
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

    /// S6 CFSR banking: latch fault bits into the target state's CFSR
    /// bank on the executing core's SCB (rsemu `set_cfsr_of`). For
    /// latches that run after a security switch (entry-STKOF).
    pub fn tz_latch_cfsr(&self, sys: &System, bits: u32, target_ns: bool) {
        let _ = sys;
        if crate::system::current_core() == 1 {
            self.scb2.borrow_mut().latch_cfsr_of(target_ns, bits);
        } else {
            self.scb.borrow_mut().latch_cfsr_of(target_ns, bits);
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
    pub const NVIC_REGS_END: u32 = 0xE000_E600; // IPR now spans 512 bytes (0x300..0x500)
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
            gtzc_mpcbb: [None; 4],
            gtzc_tzsc: [None; 2],
            gtzc_tzic: [None; 2],
            gtzc_geom: 0,
        };

        let svd_map: HashMap<&str, &PeripheralInfo> = device.peripherals.iter()
            .filter_map(|p| match p {
                MaybeArray::Single(p) => Some((p.name.as_str(), p)),
                MaybeArray::Array(_, _) => None,
            })
            .collect();

        // Per-map implemented-IRQ count (NVIC silicon law): SVD
        // census max(interrupt)+1 (F407 -> 90, H7 -> 150, N657 -> 195),
        // resolved through derivedFrom parents (derived blocks may
        // carry no interrupt list of their own). Exceptions keep the
        // full 512 capacity:
        //  - svd_has_mhu maps (AE3 stand-in SVDs carrying an injected
        //    MHU block): UTIMER CMP0/1/OVF pend IRQ467/469/472, which
        //    no SVD interrupt list describes — gating there hung AE3
        //    boot's delay WFE (the original §147 widening).
        //  - SVDs listing no interrupts at all (cannot derive).
        // Without this, the 512 capacity let F4 firmware pend/enable
        // nonexistent IRQs via STIR/ISER/ISPR (stir_pends_and_gates).
        {
            let svd_has_mhu_pre = device.peripherals.iter().any(|p| match p {
                MaybeArray::Single(p) => p.name.starts_with("MHU"),
                MaybeArray::Array(_, _) => false,
            });
            let svd_max_irq: Option<usize> = device.peripherals.iter()
                .filter_map(|p| match p {
                    MaybeArray::Single(p) => Some(p),
                    MaybeArray::Array(_, _) => None,
                })
                .flat_map(|p| {
                    let resolved = p.derived_from.as_ref()
                        .and_then(|d| svd_map.get(d.as_str()).copied())
                        .unwrap_or(p);
                    p.interrupt.iter().chain(resolved.interrupt.iter())
                })
                .map(|i| i.value as usize)
                .max();
            let nvic_irq_count = if svd_has_mhu_pre {
                nvic::NVIC_IRQ_COUNT
            } else {
                match svd_max_irq {
                    Some(m) => (m + 1).min(nvic::NVIC_IRQ_COUNT),
                    None => nvic::NVIC_IRQ_COUNT,
                }
            };
            // F405/F415 explicit-slot floor: the ST SVDs omit
            // UART7/8 (82/83) and SPI4/5/6 (84/85/86), so the census
            // tops at FPU=81 (count 82) and the per-map gate would
            // drop every explicit-slot pend (USART §176 slots were
            // silently gated the same way — PX4 polls TC so it never
            // showed). Silicon implements through IRQ86: floor 87.
            let nvic_irq_count = if device.name.starts_with("STM32F405")
                || device.name.starts_with("STM32F415")
            {
                nvic_irq_count.max(87)
            } else { nvic_irq_count };
            peripherals.nvic.borrow_mut().set_irq_count(nvic_irq_count);
            peripherals.nvic2.borrow_mut().set_irq_count(nvic_irq_count);
        }

        // Secure-window mirror (see the sec_window field doc): any
        // SEC_* block in the SVD marks a TrustZone-window map. The
        // STM32N657 SVD spells the secure aliases with an "_S" suffix
        // at NS+0x10000000 (e.g. TIM2_S @0x50000000) instead of the
        // SEC_ prefix — same mirror law (slot-miss at the _S seat
        // retries at -0x10000000), so suffix blocks at >=0x50000000
        // also mark the window.
        peripherals.sec_window = device.peripherals.iter().any(|p| match p {
            MaybeArray::Single(p) => p.name.starts_with("SEC_")
                || (p.name.ends_with("_S") && (p.base_address as u32) >= 0x5000_0000),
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
        // FDCAN family facts (SVD-content based, §159 lawloop): a
        // FDCAN3 entry distinguishes the N6 programmable map (SRAMCAN
        // @0x4000C000) from H7 (SRAMCAN @0x4000AC00 stride 0x1400);
        // FDCAN1 @0x40006400 marks the G4 compact seat (SRAMCAN
        // @0x4000A400) vs the U5/H5/L5 compact seat (@0x4000AC00).
        let fdcan_has_fdc3 = device.peripherals.iter().any(|p| match p {
            MaybeArray::Single(p) => p.name == "FDCAN3",
            MaybeArray::Array(_, _) => false,
        });
        let fdcan_g4_style = device.peripherals.iter().any(|p| match p {
            MaybeArray::Single(p) => p.name == "FDCAN1" && p.base_address as u32 == 0x4000_6400,
            MaybeArray::Array(_, _) => false,
        });
        // One shared SRAMCAN word array for every FDCAN node on this
        // chip (fdcan.rs header law): guest-programmed area fields are
        // absolute SRAMCAN word offsets, so nodes must alias one RAM.
        let fdcan_shared_ram: std::rc::Rc<std::cell::RefCell<Vec<u32>>> =
            std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        // FMC regs_at_zero shared core (this lane): set by the SVD loop when
        // an FMC/FSMC/FMC1 block seats its register window below
        // 0x60000000; the post-loop data-window slot routes to it.
        let mut fmc_data_core: Option<std::rc::Rc<std::cell::RefCell<fsmc::Fsmc>>> = None;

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
            } else if name.as_str() == "RIFSC" {
                // PPSR0..5 live at +0xFB0..0xFC4 (RM0486 §6.4.13 map),
                // past the generic 0x400 cap (RISAF/IAC fit inside it).
                size.max(0xFC8)
            } else if name.as_str() == "RAMCFG" {
                // N6 blocks run to FLEXRAMERKEYR @+0x528 (RM0486 §10.6.22),
                // past the 0x400 cap; U5/H5 blocks end at +0x168.
                (extract_svd_max_offset(resolved) + 4).max(size)
            } else { size };
            let (start, end) = if (name.as_str() == "FSMC" || name.as_str() == "FMC")
                && (p.base_address as u32) >= 0x6000_0000 {
                // F4-style seat: one full-span slot (regs at +0x4000_0000).
                // H7 FMC's SVD base is the register window itself
                // (0x52004000 < 0x60000000) — the else arm claims it there
                // and the reg_off flip marks it regs_at_zero; its
                // 0x60000000 data-window slot over the same shared core
                // is pushed post-loop (span law, this lane).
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
                // L432: USB_FS @0x40006800 derivedFrom USB_SRAM
                // @0x40006C00 (stm32l432.svd) — PMA is that separate
                // block at +0x400, same span law. WB55 shares the
                // 0x40006800 base but has no USB_SRAM parent (PMA inside
                // the block at +0x100), so the derivedFrom name, not the
                // base, discriminates.
                let span = if (p.base_address as u32) == 0x4000_5C00
                    || p.derived_from.as_deref() == Some("USB_SRAM") { 0x600 } else { 0x400 };
                (p.base_address as u32, p.base_address as u32 + span)
            } else if name.as_str() == "DSI" || name.as_str() == "DSIHOST" {
                // DSIHOST window: SVD addressBlock is 0x800 and the
                // register list runs to WRPCR@+0x430 — past the generic
                // 0x400 cap. Claim the full SVD window (JPEG law).
                // LTCD/LTDC @0x40016800 +0x400 ends exactly here.
                (p.base_address as u32, p.base_address as u32 + 0x800)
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
            } else if matches!(name.as_str(), "GPDMA" | "GPDMA1" | "GPDMA2" | "HPDMA" | "LPDMA1") {
                // GPDMA-class spans run to +0x850 (16ch) — past the
                // generic 0x400 cap (same class as MDMA below).
                (p.base_address as u32, p.base_address as u32 + extract_svd_max_offset(resolved) + 4)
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
            // Exact name only: STM32N657's SVD also carries the
            // secure alias SYSCFG_S @0x56008000 (derivedFrom SYSCFG)
            // AFTER the real block — starts_with let it overwrite
            // the window with the secure seat (census 2026-12-15).
            // SYSCFG_COMP (F0) / SYSCFG_COMP_OPAMP (F3/H7) are the same
            // window block under their COMP-carrying names: without
            // them the window stayed disabled on F0x2/F303 maps and
            // EXTICR + COMP CSRs read 0 over the bus (wave-3 probe).
            if name.as_str() == "SYSCFG" || name.as_str() == "AFIO"
                || name.as_str() == "SYSCFG_COMP"
                || name.as_str() == "SYSCFG_COMP_OPAMP" {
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
            // Suffix match (wave-3 §m33prove3): U5/H5/N6 SVDs prefix
            // register names (SPI_CFG1/SPI_TXDR) where H7 SVDs spell
            // them bare (CFG1/TXDR) — exact-name matching seated the
            // F4 layout on U5/H5/N6 SPI blocks. Census: only H7/H5/
            // U5/N6 SVDs define CFG1/TXDR registers at all.
            let spi_is_h7 = name.starts_with("SPI") && {
                let has = |want: &str| resolved.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name.ends_with(want),
                    MaybeArray::Array(r, _) => r.name.ends_with(want),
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
                .or_else(|| Fpb::new(name))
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
                .or_else(|| gpdma::Gpdma::new(name))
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
                .or_else(|| dsi::DsiHost::new(name))
                .or_else(|| dsi::Mdios::new(name))
                .or_else(|| gtzc::Gtzc::new(name))
                .or_else(|| ramcfg::Ramcfg::new(name))
                .or_else(|| rif::Rifsc::new(name))
                .or_else(|| rif::Risaf::new(name))
                .or_else(|| rif::Iac::new(name))
                .or_else(|| system_ctrl::SystemCtrl::new(name))
                .or_else(|| flash_ctrl::FlashCtrl::new(name))
            ;

            if let Some(peri) = peri {
                let mut peri = peri;
                // FMC/FSMC regs_at_zero seats (SVD base < 0x60000000:
                // H7/U5/H5/L5/N6 register windows): wrap the instance
                // in a shared core so the data-window slot pushed after
                // the loop routes to the SAME controller (this lane). F4-style
                // full-span claims (base >= 0x60000000, incl. F413's
                // 0x60000000 banks seat) keep the single Box<Fsmc> slot.
                if matches!(name.as_str(), "FMC" | "FSMC" | "FMC1")
                    && (p.base_address as u32) < 0x6000_0000
                {
                    // Fresh shared core (the chain-built Box above is
                    // dropped — same constructor, no guest state yet);
                    // Box<dyn Peripheral> has no consuming downcast.
                    if let Some(core) = fsmc::Fsmc::new_rc(name, ext_devices) {
                        fmc_data_core = Some(core.clone());
                        peri = fsmc::FsmcWin::new(core, 0);
                    }
                }
                if name.starts_with("HRTIM") {
                    if let Some(h) = peri.as_any_mut().downcast_mut::<Hrtim>() {
                        h.set_variant(start);
                    }
                }
                if name.starts_with("FDCAN") {
                    if let Some(f) = peri.as_any_mut().downcast_mut::<Fdcan>() {
                        // Variant by SVD content: SIDFC present = the
                        // programmable H7/N6 map (TXFQS@0xC4 layout etc.);
                        // absent = compact G4/U5/H5/L5 fixed-RAM map.
                        let programmable = resolved.registers().any(|r| match r {
                            MaybeArray::Single(reg) => reg.name.ends_with("SIDFC"),
                            MaybeArray::Array(reg, _) => reg.name.ends_with("SIDFC"),
                        });
                        // IT0/IT1 IRQ numbers from the SVD interrupt
                        // entries (own list first, then the derived
                        // target's — U575's FDCAN1 entry lists a bogus
                        // TIM17 vector while its FDCAN1_RAM definition
                        // carries the real 39/40).
                        let find_irq = |suffix: &str| -> i32 {
                            p.interrupt.iter().chain(resolved.interrupt.iter())
                                .find(|i| i.name.starts_with("FDCAN") && i.name.ends_with(suffix))
                                .map(|i| i.value as i32)
                                .unwrap_or(-1)
                        };
                        let (irq0, irq1) = (find_irq("_IT0"), find_irq("_IT1"));
                        let node = f.node_index() as u32;
                        // SRAMCAN geometry per family (law table in
                        // fdcan.rs header): N6 (programmable+FDCAN3)
                        // base 0x4000C000, Zephyr stm32n6.dtsi byte
                        // partitions 0/0xD54/0x1AA8 in the shared 2560-
                        // word RAM (RM0486 §71.4.3); H7 base 0x4000AC00
                        // stride 0x1400; G4 base 0x4000A400 stride 0x350;
                        // U5/H5/L5 base 0x4000AC00 stride 0x350.
                        let (ram_abs_base, ram_abs_size, ram_base_words) =
                            if programmable && fdcan_has_fdc3 {
                                let off = [0u32, 0xD54, 0x1AA8][(node - 1) as usize];
                                let size = if node >= 3 { 0x2800 - off } else { 0xD54 };
                                (0x4000_C000 + off, size, (off / 4) as usize)
                            } else if programmable {
                                let off = (node - 1) * 0x1400;
                                (0x4000_AC00 + off, 0x1400, (off / 4) as usize)
                            } else if fdcan_g4_style {
                                let off = (node - 1) * 0x350;
                                (0x4000_A400 + off, 0x350, (off / 4) as usize)
                            } else {
                                let off = (node - 1) * 0x350;
                                (0x4000_AC00 + off, 0x350, (off / 4) as usize)
                            };
                        f.configure(programmable, ram_abs_base, ram_abs_size,
                                    ram_base_words, irq0, irq1,
                                    std::rc::Rc::clone(&fdcan_shared_ram));
                    }
                }
                // RAMCFG N6 variant (SVD-content based): an AXISRAM1CR
                // register marks the N6 block (SRAMSD resets per
                // RM0486 §10.6.4, write-only ICR) vs U5/H5 M1CR blocks.
                if name.as_str() == "RAMCFG" {
                    let has_axisram1cr = resolved.registers().any(|r| match r {
                        MaybeArray::Single(reg) => reg.name.ends_with("AXISRAM1CR"),
                        MaybeArray::Array(reg, _) => reg.name.ends_with("AXISRAM1CR"),
                    });
                    if has_axisram1cr {
                        if let Some(r) = peri.as_any_mut().downcast_mut::<ramcfg::Ramcfg>() {
                            r.set_n6();
                        }
                    }
                }
                // WB0 ADC discriminator (SVD-content based): a block
                // defining VERSION_ID + DS_DATAOUT is the WB0 ADC
                // (wholly different register map — see adc.rs
                // wb0_layout); the generic ISR-flip below cannot fire
                // on it (no ISR/CFGR registers).
                if name.starts_with("ADC") {
                    let has = |want: &str| resolved.registers().any(|r| match r {
                        MaybeArray::Single(reg) => reg.name == want,
                        MaybeArray::Array(reg, _) => reg.name == want,
                    });
                    if has("VERSION_ID") && has("DS_DATAOUT") {
                        if let Some(a) = peri.as_any_mut().downcast_mut::<adc::Adc>() {
                            a.set_wb0_layout(true);
                        }
                    }
                }
                if name == "OPAMP" {
                    if let Some(o) = peri.as_any_mut().downcast_mut::<Opamp>() {
                        // G4 silicon names the timer-controlled-mode
                        // registers OPAMP1_TCMR..OPAMP6_TCMR (no SVD has
                        // a bare "TCMR1" — the old exact-name key never
                        // fired, §193). Any *_TCMR register = G4 variant.
                        let has_tcmr = resolved.registers().any(|r| match r {
                            MaybeArray::Single(reg) => reg.name.ends_with("_TCMR"),
                            MaybeArray::Array(reg, _) => reg.name.ends_with("_TCMR"),
                        });
                        o.set_variant(start, has_tcmr);
                    }
                }
                // RTC BKPR census (SVD content): BKPnR registers in the
                // RTC block (32 on L432/L476/F303/F746-class, 20 on
                // F4/WB, 5 on F0; F407 spells one BKP%sR dim-20 array).
                // Registers past the census read 0 / drop writes (rtc.rs).
                if name == "RTC" {
                    if let Some(r) = peri.as_any_mut().downcast_mut::<rtc::Rtc>() {
                        use svd_parser::svd::array::names as arr_names;
                        let mut n_bkp = 0usize;
                        let mut scan = |nm: &str| {
                            // H7 SVDs spell the registers RTC_BKPnR (the
                            // bare BKP prefix missed them -> default 20).
                            let stripped = nm.strip_prefix("BKP").or_else(|| nm.strip_prefix("RTC_BKP"));
                            if let Some(rest) = stripped.and_then(|s| s.strip_suffix("R")) {
                                if let Ok(idx) = rest.parse::<usize>() {
                                    n_bkp = n_bkp.max(idx + 1);
                                }
                            }
                        };
                        for reg in resolved.registers() {
                            match reg {
                                MaybeArray::Single(rg) => scan(&rg.name),
                                MaybeArray::Array(rg, dim) => {
                                    for nm in arr_names(rg, dim) { scan(&nm); }
                                }
                            }
                        }
                        if n_bkp > 0 {
                            r.set_bkp_count(n_bkp);
                        }
                    }
                }
                // GPDMA-class census (SVD content): per-channel IRQ
                // seats from the block's own interrupt list (own list
                // first, then the derived target's — H5 GPDMA2 is
                // derivedFrom GPDMA1 but carries its own 90..97 seats)
                // and the channel count from the register census
                // (max Cx page; H5 GPDMA1 = 8ch, U5 GPDMA1 = 16ch,
                // LPDMA1 = 4ch). Name defaults in gpdma.rs cover
                // maps whose SVD stated no interrupts.
                if matches!(name.as_str(), "GPDMA" | "GPDMA1" | "GPDMA2" | "HPDMA" | "LPDMA1") {
                    if let Some(g) = peri.as_any_mut().downcast_mut::<gpdma::Gpdma>() {
                        let mut seats = [-1i32; 16];
                        for irq in p.interrupt.iter().chain(resolved.interrupt.iter()) {
                            if let Some(pos) = irq.name.rfind("_CH") {
                                if let Ok(idx) = irq.name[pos + 3..].parse::<usize>() {
                                    if idx < 16 && seats[idx] < 0 {
                                        seats[idx] = irq.value as i32;
                                    }
                                }
                            }
                        }
                        let mut nch: usize = 0;
                        let mut scan = |nm: &str| {
                            if let Some(p) = nm.find("_C") {
                                let digits: String = nm[p + 2..].chars()
                                    .take_while(|c| c.is_ascii_digit()).collect();
                                if let Ok(v) = digits.parse::<usize>() {
                                    nch = nch.max(v + 1);
                                }
                            }
                        };
                        for reg in resolved.registers() {
                            match reg {
                                MaybeArray::Single(r) => scan(&r.name),
                                MaybeArray::Array(r, _) => scan(&r.name),
                            }
                        }
                        g.configure(seats, nch);
                    }
                }
                if (name == "USB" || name == "USB_FS" || name == "USB_FS_device")
                    && (start == 0x4000_5C00
                        || p.derived_from.as_deref() == Some("USB_SRAM")) {
                    // F0/F1/F3 silicon (base 0x40005C00) and L432 silicon
                    // (USB_FS derivedFrom USB_SRAM @+0x400): PMA at the
                    // separate +0x400 block. WB55/G474 keep +0x100.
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
        // UART7/UART8 on F405/F415: silicon blocks at 0x40007800/
        // 0x40007C00 (seats 82/83) that the ST F405/F415 SVDs omit
        // (F407's SVD carries them, with the derivedFrom IRQ trap
        // handled by the override below). PX4 FMUv2 (F405) consoles
        // on UART7 and polls its SR.TC at boot — benign-0 there hung
        // the boot print path forever. Same guarded explicit push,
        // gated to the two omitting devices (F401 silicon has no
        // UART7: no claim there).
        if device.name.starts_with("STM32F405") || device.name.starts_with("STM32F415") {
            for (base, nm) in [(0x4000_7800u32, "UART7"), (0x4000_7C00u32, "UART8")] {
                let end = base + 0x400;
                if !peripherals.peripherals.iter().any(|p| p.start < end && base < p.end) {
                    if let Some(p) = Usart::new(nm, ext_devices) {
                        peripherals.peripherals.push(PeripheralSlot {
                            start: base,
                            end,
                            peripheral: RefCell::new(p),
                        });
                    }
                }
            }
        }
        // SPI4/SPI5/SPI6 on F405/F415: silicon blocks at 0x40013400/
        // 0x40015000/0x40015400 (seats 84/85/86, RM0090 Table 1 +
        // vector table; F429 CMSIS/SVD agree) that the ST F405/F415
        // SVDs omit (same reduced generation as UART7/8 above — the
        // F405 CMSIS header omits them too, and omits UART7/8 which
        // are silicon-present). Same guarded explicit push, same
        // two-device gate (F401 has SPI4 in silicon but its SVD
        // claims it; SPI5/6 do not exist there). The Spi instances
        // carry the seat override: the F4-layout name map inherits
        // the Keil derivedFrom trap (35/36/51).
        if device.name.starts_with("STM32F405") || device.name.starts_with("STM32F415") {
            for (base, nm, irq) in [
                (0x4001_3400u32, "SPI4", 84i32),
                (0x4001_5000u32, "SPI5", 85i32),
                (0x4001_5400u32, "SPI6", 86i32),
            ] {
                let end = base + 0x400;
                if !peripherals.peripherals.iter().any(|p| p.start < end && base < p.end) {
                    if let Some(mut p) = Spi::new(nm, ext_devices) {
                        if let Some(s) = p.as_any_mut().downcast_mut::<Spi>() {
                            s.set_irq(irq);
                        }
                        peripherals.peripherals.push(PeripheralSlot {
                            start: base,
                            end,
                            peripheral: RefCell::new(p),
                        });
                    }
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
        // FPB flash patch/breakpoint unit (absent from every in-tree
        // SVD — census 2026-12-15: no vendor SVD claims 0xE0002000):
        // explicit slot when the window is free (an SVD-claimed FPB
        // above wins instead). Enabled comparators feed the shared
        // debug-fabric breakpoint list (peripherals/fpb.rs).
        if !peripherals.peripherals.iter().any(|p| p.start < 0xE000_2048 && 0xE000_2000 < p.end) {
            if let Some(p) = Fpb::new("FPB") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: 0xE000_2000,
                    end: 0xE000_2048,
                    peripheral: RefCell::new(p),
                });
            }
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
        // Alif AE3 set (STM32N6 stand-in maps; no in-tree N6 SVD):
        // DWC2 OTG @0x4820C100 (IRQ101, guest vector 117), DW-SSP
        // SPI0 @0x48103000 (display bus), LPSPI @0x43000000 (IMU bus),
        // GPIO pads @0x49000000..0x49010000 + the 0x42002000 page.
        // GATED on svd_has_mhu (the N6 marker the stand-in probes
        // inject, same as the MHU claim above): an ungated span-free
        // claim fires on EVERY STM32 map and the AE3-first with_usb
        // chain then hijacks the harness exports from the real FS/
        // OTG2 cores (proven: all USB firmwares hung at USBRST).
        // Per-range usb_range_free keeps SVD owners winning; census
        // (38 SVDs) verified no baseAddress inside these ranges.
        if svd_has_mhu {
            // LPSPI @0x43000000 + PAD15 @0x42002000 sit inside the F4
            // bitband alias window [0x42000000,0x44000000), which the
            // read/write paths check BEFORE slot lookup — without this
            // the claims are unreachable (proven live: SR reads 0).
            // N6 silicon has no F4 bitband there (same law as the §112
            // SVD-base clearing rule); the M55 guest never aliases.
            peripherals.bitband = false;
            if usb_range_free(&peripherals, crate::peripherals::usb::USB_AE3_BASE,
                              crate::peripherals::usb::USB_AE3_BASE + 0x5000) {
                // Mailbox model (alif_usb.rs), NOT the DWC2 UsbFs core:
                // the AE3 TinyUSB port drives a RAM-ring + GO-mailbox
                // variant the standard register map cannot serve.
                if let Some(p) = AlifUsb::new("USB_AE3") {
                    peripherals.peripherals.push(PeripheralSlot {
                        start: crate::peripherals::usb::USB_AE3_BASE,
                        end: crate::peripherals::usb::USB_AE3_BASE + 0x5000,
                        peripheral: RefCell::new(p),
                    });
                }
            }
            for (name, start, end) in [
                ("LPSPI", alif_spi::ALIF_LPSPI_BASE, alif_spi::ALIF_LPSPI_BASE + 0x1000),
                ("ALIF_SPI0", alif_spi::ALIF_SPI0_BASE, alif_spi::ALIF_SPI0_BASE + 0x1000),
                ("OSPI", alif_spi::ALIF_OSPI_BASE, alif_spi::ALIF_OSPI_BASE + 0x1000),
                ("ALIF_PAD", alif_pad::ALIF_PAD_BASE, alif_pad::ALIF_PAD_END),
                ("ALIF_PAD15", alif_pad::ALIF_PAD15_BASE, alif_pad::ALIF_PAD15_END),
                ("I2C0", alif_i2c::ALIF_I2C0_BASE, alif_i2c::ALIF_I2C0_BASE + 0x1000),
                ("I2C1", alif_i2c::ALIF_I2C1_BASE, alif_i2c::ALIF_I2C1_BASE + 0x1000),
                ("I2C3", alif_i2c::ALIF_I2C3_BASE, alif_i2c::ALIF_I2C3_BASE + 0x1000),
                ("I3C", alif_i2c::ALIF_I3C_BASE, alif_i2c::ALIF_I3C_BASE + 0x1000),
                ("ALIF_CSI", alif_csi::ALIF_CSI_BASE, alif_csi::ALIF_CSI_BASE + 0x1000),
            ] {
                if !usb_range_free(&peripherals, start, end) {
                    continue;
                }
                let p = match name {
                    "LPSPI" | "ALIF_SPI0" | "OSPI" => alif_spi::AlifSpi::new(name, ext_devices),
                    "I2C0" | "I2C1" | "I2C3" | "I3C" => alif_i2c::AlifI2c::new(name, ext_devices),
                    "ALIF_CSI" => alif_csi::AlifCsi::new(name),
                    _ => alif_pad::AlifPad::new(name),
                };
                if let Some(p) = p {
                    peripherals.peripherals.push(PeripheralSlot {
                        start,
                        end,
                        peripheral: RefCell::new(p),
                    });
                }
            }
        }
        // Secure-window maps (sec_window: the SVD carries SEC_* blocks
        // at NS+0x10000000, incl. SEC_TIM2 @0x50000000): the §125
        // dispatch mirror owns [0x50000000,0x60000000). SEC_* blocks
        // claim no slots by design, so the span-free guard below
        // cannot see them — an ungated FS fallback squatted on
        // SEC_TIM2..7/SPI2/USART2 (stores census 2026-12-15, pin
        // gtzc::sec_window_not_shadowed_by_usb_fallback). Suppress
        // both FS fallbacks there; U5/H5/L5 USB lives at its SVD
        // OTG seat and mirrors via SEC_OTG_FS.
        if !peripherals.sec_window && usb_range_free(&peripherals, 0x5000_0000, 0x5000_5000) {
            if let Some(p) = UsbFs::new("USB_OTG_FS") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: 0x5000_0000,
                    end: 0x5000_5000,
                    peripheral: RefCell::new(p),
                });
            }
        } else if !peripherals.sec_window && usb_range_free(&peripherals, 0x5000_0000, 0x5000_1000) {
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
        // Suppressed when the SVD describes its own USB core at a
        // different seat (STM32N657 "OTG1" @0x48040000 — census
        // 2026-12-15: the span-free HS fallback otherwise squats on
        // 0x40040000, which is MHU_BASE on Alif-gated maps and a
        // benign hole on real N6 silicon).
        let otg1_present_pre = device.peripherals.iter().any(|p| match p {
            MaybeArray::Single(p) => p.name == "OTG1",
            MaybeArray::Array(_, _) => false,
        });
        if !otg1_present_pre
            && usb_range_free(&peripherals, crate::peripherals::usb::USB_HS_BASE,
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
        // STM32N657 OTG1 (SVD peripheral "OTG1" @0x48040000, IRQ 177):
        // same explicit-fallback shape as OTG2 above — the generic
        // SVD loop has no OTG1 dispatch arm (USB_OTG_FS/HS are
        // fallback-claimed everywhere). SVD-presence gated on the
        // exact name; range collision keeps the SVD owner's slot.
        let otg1_present = device.peripherals.iter().any(|p| match p {
            MaybeArray::Single(p) => p.name == "OTG1",
            MaybeArray::Array(_, _) => false,
        });
        if otg1_present
            && usb_range_free(&peripherals, crate::peripherals::usb::USB_OTG1_BASE,
                              crate::peripherals::usb::USB_OTG1_BASE + 0x5000)
        {
            if let Some(p) = UsbFs::new("OTG1") {
                peripherals.peripherals.push(PeripheralSlot {
                    start: crate::peripherals::usb::USB_OTG1_BASE,
                    end: crate::peripherals::usb::USB_OTG1_BASE + 0x5000,
                    peripheral: RefCell::new(p),
                });
            }
        }
        // STM32U575/U585 OTG_FS (SVD peripheral "OTG_FS" @0x42040000,
        // SEC_OTG_FS @0x52040000): the generic SVD loop has no arm
        // for the bare name (UsbFs::new matches "USB_OTG_FS"), and
        // the span-free FS fallback sits at the F4 seat (suppressed
        // on sec_window maps above) — without this claim the U5 USB
        // window was a benign-0 hole on both aliases. SVD-presence
        // + exact-base gated, OTG1 pattern; range collision keeps
        // the SVD owner's slot.
        {
            let otg_fs_base = device.peripherals.iter().find_map(|p| match p {
                MaybeArray::Single(p) if p.name == "OTG_FS" =>
                    Some(p.base_address as u32),
                _ => None,
            });
            if let Some(base) = otg_fs_base {
                if usb_range_free(&peripherals, base, base + 0x5000) {
                    if let Some(p) = UsbFs::new("OTG_FS") {
                        peripherals.peripherals.push(PeripheralSlot {
                            start: base,
                            end: base + 0x5000,
                            peripheral: RefCell::new(p),
                        });
                    }
                }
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

        // FMC data-window routing (span law, this lane):
        // - regs_at_zero maps (H7/U5/H5/L5/N6): the SVD slot spans only
        //   the register page, so push data-window slots over the SAME
        //   shared core (FsmcWin bias cancels the regs_at_zero
        //   +0x40000000 translation in Fsmc::access: bias =
        //   seg_start - 0xA0000000). Two segments: NOR banks 1-4
        //   (0x60000000..0xA0000000 — ends before the 0xA0001000 QSPI
        //   fallback slot and the F4 register-alias zone) and SDRAM
        //   banks 1/2 (0xC0000000..0xE0000000). Each segment is
        //   range-guarded (an occupied segment stays a benign hole).
        //   The legacy second-instance fallback split NAND/tap/ECC
        //   state from the register window (fail-pre census, this lane:
        //   data writes landed on an instance whose NAND was never
        //   bound). OCTOSPI/QSPI mmap windows inside these spans
        //   (@0x70000000/0x90000000) are mem.rs-intercepted
        //   live-gated before peripheral dispatch, so they keep
        //   winning when mapped (F4 precedent).
        // - maps with no SVD FMC claimant: legacy full-span fallback
        //   (new_wasm registers it unconditionally; the SVD loop only
        //   covers maps with an "FMC"/"FSMC" entry — Keil calls it
        //   "FMC" (F429) or omits it (F401/F411), though the F429
        //   silicon has the controller. Without this, BCR1 reads 0.)
        // Skipped on AE3-gated maps: the OSPI claim @0x83000000 sits
        // inside this span (finish_registration would panic), and AE3
        // window RAM routes via extra_ram with untapped banks inert-0.
        if !svd_has_mhu {
            if let Some(core) = &fmc_data_core {
                for (seg_start, seg_end) in [
                    (0x6000_0000u32, 0xA000_0000u32),
                    (0xC000_0000, 0xE000_0000),
                ] {
                    if usb_range_free(&peripherals, seg_start, seg_end) {
                        let bias = seg_start.wrapping_sub(0xA000_0000);
                        peripherals.peripherals.push(PeripheralSlot {
                            start: seg_start,
                            end: seg_end,
                            peripheral: RefCell::new(fsmc::FsmcWin::new(core.clone(), bias)),
                        });
                    }
                }
            } else if !peripherals.peripherals.iter().any(|p| p.start == 0x6000_0000) {
                if let Some(p) = Fsmc::new("FSMC", ext_devices) {
                    peripherals.peripherals.push(PeripheralSlot {
                        start: 0x6000_0000,
                        end: 0xA000_1000,
                        peripheral: RefCell::new(p),
                    });
                }
            }
        }

        // FDCAN message-RAM windows (SRAMCAN seats): each claimed
        // FDCAN node's RAM is a second MMIO slot sharing the node core
        // at the per-family geometry computed in `configure` above
        // (law table in fdcan.rs header). Pushed only when the range
        // is free (SVD seats win — e.g. U575's explicit FDCAN1_RAM
        // entry is unclaimed by design, so the AC00 window lands).
        {
            let mut ram_pushes: Vec<(u32, u32, std::rc::Rc<std::cell::RefCell<fdcan::Core>>)> = Vec::new();
            for slot in &peripherals.peripherals {
                let mut b = slot.peripheral.borrow_mut();
                if let Some(f) = b.as_any_mut().downcast_mut::<Fdcan>() {
                    let (rb, re) = f.ram_window();
                    ram_pushes.push((rb, re, f.core_rc()));
                }
            }
            for (rb, re, core) in ram_pushes {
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
            let mut rcc_h5_bases: Vec<u32> = Vec::new();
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
                } else if p.name == "RCC" && svd_has_reg(resolved, "CSICFGR") {
                    // STM32H5: RCC_CSICFGR present (H5-unique across
                    // the 41-SVD census — only h563/h573 carry it; H7
                    // spells registers unprefixed and has no CSICFGR,
                    // N657 carries RCC_HSICFGR/RCC_CFGR1 but no
                    // CSICFGR). Seats coincide with U5 offsets but
                    // CR/CFGR1 bits are H5's own — see
                    // Rcc::set_h5_layout. (svd_has_reg tolerates the
                    // RCC_ prefix, so "CSICFGR" matches RCC_CSICFGR.)
                    rcc_h5_bases.push(p.base_address as u32);
                }
                if (p.name.starts_with("I2C") || p.name == "FMPI2C")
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
            if !rcc_bases.is_empty() || !rcc_u5_bases.is_empty() || !rcc_h5_bases.is_empty()
                || !i2c_flips.is_empty()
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
                    if rcc_h5_bases.contains(&slot.start) {
                        if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<rcc::Rcc>()
                        {
                            r.set_h5_layout(true);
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
                // EXCLUSION 2: H5 also carries RCC_CRRCR (and no
                // RCC_APB1ENR1 — it spells APB1LENR), so the bare
                // predicate mis-seated H5 RCC as G0 (found by the H5
                // reseat pin, 2026-12-15: g0_read swallowed CR/CFGR1).
                // RCC_CSICFGR is H5-unique (h563/h573 only) and H5
                // takes h5_layout in the WB block above.
                if p.name == "RCC"
                    && svd_has_reg_f1(resolved, "RCC_CRRCR")
                    && !svd_has_reg_f1(resolved, "RCC_APB1ENR1")
                    && !svd_has_reg_f1(resolved, "RCC_CSICFGR")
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
                // Digitless "LPTIM" (F413) is excluded: its SVD block
                // misfiles I2C3_EV/ER interrupts (CMSIS seat 97 kept).
                if p.name != "LPTIM1" && p.name != "LPTIM2" && p.name != "LPTIM3"
                    && p.name != "LPTIM4" && p.name != "LPTIM5" && p.name != "LPTIM6" {
                    continue;
                }
                if let Some(intr) = p.interrupt.first() {
                    lptim_irqs.push((p.base_address as u32, intr.value as i32));
                }
            }
            // G0 fallback: the G071 SVD declares no LPTIM interrupts,
            // so the WB55-seat default (47) stood. CMSIS
            // stm32g071xx.h seats LPTIM1 on the shared
            // TIM6_DAC_LPTIM1 vector (17) and LPTIM2 on
            // TIM7_LPTIM2 (18). G0 signal = the RCC g0 predicate
            // (RCC_CRRCR without RCC_APB1ENR1/RCC_CSICFGR).
            {
                let has_reg = |p: &PeripheralInfo, want: &str| {
                    p.registers().any(|r| match r {
                        MaybeArray::Single(r) => r.name == want,
                        MaybeArray::Array(r, _) => r.name == want,
                    })
                };
                let mut is_g0 = false;
                for p in &device.peripherals {
                    let p = match p {
                        MaybeArray::Single(p) => p,
                        MaybeArray::Array(_, _) => continue,
                    };
                    if p.name == "RCC"
                        && has_reg(p, "RCC_CRRCR")
                        && !has_reg(p, "RCC_APB1ENR1")
                        && !has_reg(p, "RCC_CSICFGR")
                    {
                        is_g0 = true;
                    }
                }
                if is_g0 {
                    for p in &device.peripherals {
                        let p = match p {
                            MaybeArray::Single(p) => p,
                            MaybeArray::Array(_, _) => continue,
                        };
                        let base = p.base_address as u32;
                        if lptim_irqs.iter().any(|&(b, _)| b == base) {
                            continue;
                        }
                        match p.name.as_str() {
                            "LPTIM1" => lptim_irqs.push((base, 17)),
                            "LPTIM2" => lptim_irqs.push((base, 18)),
                            _ => {}
                        }
                    }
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

        // CEC IRQ override (LPTIM pattern): the vector differs per
        // family (F746 CEC=94, F446 HDMI_CEC=93, F0 CEC=30 per their
        // SVDs; G071's SVD declares none — CMSIS default 30 kept).
        {
            let mut cec_irqs: Vec<(u32, i32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name != "CEC" && p.name != "HDMI_CEC" {
                    continue;
                }
                if let Some(intr) = p.interrupt.first() {
                    cec_irqs.push((p.base_address as u32, intr.value as i32));
                }
            }
            if !cec_irqs.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if let Some(&(_, irq)) = cec_irqs.iter().find(|&&(b, _)| b == slot.start) {
                        if let Some(c) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<cec::Cec>()
                        {
                            c.set_irq(irq);
                        }
                    }
                }
            }
        }

        // SAI IRQ override (CEC pattern): the name-keyed defaults
        // (SAI1=87/SAI2=91, the F4 seats) are re-seated from each
        // SVD's own SAI interrupt (G4 SAI=76, L4 SAI1=74).
        {
            let mut sai_irqs: Vec<(u32, i32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name != "SAI" && p.name != "SAI1" && p.name != "SAI2"
                    && p.name != "SAI3" && p.name != "SAI4" {
                    continue;
                }
                if let Some(intr) = p.interrupt.first() {
                    sai_irqs.push((p.base_address as u32, intr.value as i32));
                }
            }
            if !sai_irqs.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if let Some(&(_, irq)) = sai_irqs.iter().find(|&&(b, _)| b == slot.start) {
                        if let Some(s) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<sai::Sai>()
                        {
                            s.set_irq(irq);
                        }
                    }
                }
            }
        }

        // TSC IRQ override (CEC pattern): the model default 39 is
        // the WB55 seat; F0 TSC=8, L4 TSC=77 per their SVDs.
        {
            let mut tsc_irqs: Vec<(u32, i32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name != "TSC" {
                    continue;
                }
                if let Some(intr) = p.interrupt.first() {
                    tsc_irqs.push((p.base_address as u32, intr.value as i32));
                }
            }
            if !tsc_irqs.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if let Some(&(_, irq)) = tsc_irqs.iter().find(|&&(b, _)| b == slot.start) {
                        if let Some(t) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<tsc::Tsc>()
                        {
                            t.set_irq(irq);
                        }
                    }
                }
            }
        }

        // PKA IRQ override (CEC pattern): the model default 29 is
        // the WB55 seat; WB0 PKA=13 per the WB09/WB05 SVDs.
        {
            let mut pka_irqs: Vec<(u32, i32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name != "PKA" {
                    continue;
                }
                if let Some(intr) = p.interrupt.first() {
                    pka_irqs.push((p.base_address as u32, intr.value as i32));
                }
            }
            if !pka_irqs.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if let Some(&(_, irq)) = pka_irqs.iter().find(|&&(b, _)| b == slot.start) {
                        if let Some(k) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<pka::Pka>()
                        {
                            k.set_irq(irq);
                        }
                    }
                }
            }
        }

        // SPDIFRX IRQ override (CEC pattern): the vector differs per
        // family (F446 SPDIF_Rx=94, F746/F7 SPDIFRX=97, H7 SPDIF=97,
        // N657 SPDIFRX=152 per their SVDs), so the 97 default in
        // SpdifRx::new is overridden from the SVD's own interrupt
        // value for that peripheral's base. The N657 SPDIFRX_S secure
        // alias (derivedFrom SPDIFRX) carries no interrupt entry and
        // claims no SpdifRx slot, so the exact-name match skips it.
        {
            let mut spdif_irqs: Vec<(u32, i32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name != "SPDIF_RX" && p.name != "SPDIFRX" {
                    continue;
                }
                if let Some(intr) = p.interrupt.first() {
                    spdif_irqs.push((p.base_address as u32, intr.value as i32));
                }
            }
            if !spdif_irqs.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if let Some(&(_, irq)) = spdif_irqs.iter().find(|&&(b, _)| b == slot.start) {
                        if let Some(s) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<spdifrx::SpdifRx>()
                        {
                            s.set_irq(irq);
                        }
                    }
                }
            }
        }

        // DMA2D IRQ override (SPDIFRX pattern, SDMMC1-class gated):
        // the vector differs per family — F429/F469 guests vector
        // DMA2D at CMSIS 56 (their ST SVDs list 90, so the SVD value
        // must NOT be applied there), while SDMMC1-class maps
        // (F746/F7/H7 SVD=90, N6=60, U5=118) match their SVDs. Maps
        // claiming SDMMC1 take the SVD value; F4 SDIO maps keep 56.
        {
            let has_sdmmc1 = device.peripherals.iter().any(|p| matches!(p,
                MaybeArray::Single(p) if p.name == "SDMMC1"));
            if has_sdmmc1 {
                let mut dma2d_irqs: Vec<(u32, i32)> = Vec::new();
                for p in &device.peripherals {
                    let p = match p {
                        MaybeArray::Single(p) => p,
                        MaybeArray::Array(_, _) => continue,
                    };
                    if p.name != "DMA2D" {
                        continue;
                    }
                    if let Some(intr) = p.interrupt.first() {
                        dma2d_irqs.push((p.base_address as u32, intr.value as i32));
                    }
                }
                if !dma2d_irqs.is_empty() {
                    for slot in &mut peripherals.peripherals {
                        if let Some(&(_, irq)) = dma2d_irqs.iter().find(|&&(b, _)| b == slot.start) {
                            if let Some(d) = slot.peripheral.borrow_mut().as_any_mut()
                                .downcast_mut::<dma2d::Dma2d>()
                            {
                                d.set_irq(irq);
                            }
                        }
                    }
                }
            }
        }

        // CRS IRQ override (CEC/SPDIFRX pattern): the vector differs
        // per family (WB55 CRS_IT=42, G4 CRS=75, L4 CRS=82, H5=75,
        // H7=144, U5/L5=74 per their SVDs — census
        // .pw-scratch/g4seats/CENSUS.md), so the WB-seat default 42 in
        // Crs is overridden from the SVD's own interrupt value for that
        // peripheral's base. F0 SVDs list no CRS interrupt (default
        // kept); SEC_CRS secure aliases carry no entry and claim no
        // Crs slot (exact-name match skips them).
        {
            let mut crs_irqs: Vec<(u32, i32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name != "CRS" {
                    continue;
                }
                if let Some(intr) = p.interrupt.first() {
                    crs_irqs.push((p.base_address as u32, intr.value as i32));
                }
            }
            if !crs_irqs.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if let Some(&(_, irq)) = crs_irqs.iter().find(|&&(b, _)| b == slot.start) {
                        if let Some(c) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<crs::Crs>()
                        {
                            c.set_irq(irq);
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
        // - G4 COMP flips: a COMP block carrying COMP_C1CSR (G4 names
        //   its CSRs COMP_C1CSR..; G474 has C1..C7, G491/G431 only
        //   C1..C4 — keying on C7CSR missed those two SVDs, §193)
        //   -> Comp G4 layout (census-count CSRs, G4 masks/pins); EXTI with an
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
            fn svd_field_named(p: &PeripheralInfo, reg: &str, field: &str) -> bool {
                p.registers().any(|r| {
                    let r = match r {
                        MaybeArray::Single(r) => r,
                        MaybeArray::Array(r, _) => r,
                    };
                    r.name == reg
                        && r.fields.as_ref()
                            .map(|fs| fs.iter().any(|f| f.name == field))
                            .unwrap_or(false)
                })
            }
            let mut f3_syscfg = false;
            let mut f0_syscfg = false;
            let mut comp_g0_bases: Vec<u32> = Vec::new();
            let mut comp_g4_bases: Vec<(u32, usize)> = Vec::new(); // (base, CSR census)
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
                if p.name == "SYSCFG_COMP" {
                    // STM32F0 SYSCFG_COMP: packed COMP_CSR word @+0x1C
                    // (COMP1 low half, COMP2 high half) — syscfg.rs
                    // f0_layout decode. Distinct from the F3
                    // SYSCFG_COMP_OPAMP name above.
                    f0_syscfg = true;
                }
                if p.name == "COMP"
                    && svd_field_named(resolved, "COMP1_CSR", "BLANKSEL")
                {
                    // G0 COMP law (INPSEL@8, 4-bit INMSEL): the G0
                    // COMP1_CSR field is exactly named BLANKSEL (G4
                    // blocks carry COMP_C1CSR and are claimed by the
                    // arm below; WB/L4 say BLANKING + INMESEL).
                    comp_g0_bases.push(base);
                }
                if p.name == "COMP" && svd_reg_named(resolved, "COMP_C1CSR") {
                    // CSR census: max COMP_CnCSR index + 1 (G474=7,
                    // G491/G431=4). COMP_C1CSR is the register present
                    // in every G4 SVD; C7CSR exists only on G474.
                    let mut ncsr = 0usize;
                    for reg in resolved.registers() {
                        let nm = match reg {
                            MaybeArray::Single(r) => &r.name,
                            MaybeArray::Array(r, _) => &r.name,
                        };
                        if let Some(rest) = nm.strip_prefix("COMP_C").and_then(|s| s.strip_suffix("CSR")) {
                            if let Ok(idx) = rest.parse::<usize>() {
                                ncsr = ncsr.max(idx);
                            }
                        }
                    }
                    comp_g4_bases.push((base, ncsr));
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
                if p.name == "FMC" || p.name == "FSMC" || p.name == "FMC1" {
                    // FMC1 = N657 SVD spelling (wave-3 seat fix: the
                    // census missed it, leaving regs_at_zero off and
                    // the register window decoding as bank-0 data).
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
            if f0_syscfg {
                peripherals.syscfg.borrow_mut().set_f0_layout(true);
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
                if let Some(&(_, ncsr)) = comp_g4_bases.iter().find(|&&(b, _)| b == slot.start) {
                    if let Some(c) = slot.peripheral.borrow_mut().as_any_mut()
                        .downcast_mut::<comp::Comp>() {
                        c.set_g4_layout(true);
                        c.set_g4_count(ncsr);
                    }
                }
                if comp_g0_bases.contains(&slot.start) {
                    if let Some(c) = slot.peripheral.borrow_mut().as_any_mut()
                        .downcast_mut::<comp::Comp>() {
                        c.set_g0_layout(true);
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
                    // translate into the register table). On regs_at_zero
                    // maps both slots are FsmcWin over one core: the
                    // reg-seat arm applies the flip once (off wrapped,
                    // so the data slot's start==0x60000000 arm is
                    // excluded) and the core carries it for both.
                    if slot.start == fbase || (slot.start == 0x6000_0000 && off < 0x8000_0000) {
                        let mut b = slot.peripheral.borrow_mut();
                        if let Some(f) = b.as_any_mut().downcast_mut::<fsmc::Fsmc>() {
                            f.set_reg_off(off);
                        } else if let Some(w) = b.as_any_mut().downcast_mut::<fsmc::FsmcWin>() {
                            w.core().borrow_mut().set_reg_off(off);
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
                    // Controller-wide vector: an interrupt named exactly
                    // after the controller carries no channel tokens and
                    // seats EVERY channel — STM32WB0's single "DMA"
                    // controller (stm32wb09.svd + stm32wb05.svd: DMA
                    // @0x48700000, one interrupt DMA=17, DMA_CCR1..8).
                    // No DMA1/DMA2 block in the 41-SVD census uses the
                    // exact-name spelling, so this arm is WB0-only in
                    // practice and inert everywhere else.
                    if intr.name == ctrl {
                        for s in seats.iter_mut() {
                            *s = intr.value as i32;
                        }
                        any = true;
                        continue;
                    }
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
                if p.name != "CAN" && p.name != "CAN1" && p.name != "CAN2" && p.name != "CAN3" {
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

        // CAN instances learn their claimed MMIO base (CAN3's DBGMCU
        // freeze bit is seat-positioned: F413 @0x40006C00 -> APB1_FZ
        // bit27, F765/767/769 @0x40003400 -> bit13; see dbgmcu.rs).
        // Unconditional — the interrupt-seat loop above only runs when
        // the SVD stated CAN interrupts.
        for slot in &mut peripherals.peripherals {
            let b = slot.start;
            if let Some(c) = slot.peripheral.borrow_mut().as_any_mut()
                .downcast_mut::<can::Can>()
            {
                c.set_mmio_base(b);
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

        // STM32G071 EXTI + new-family (ICSR) RTC reseating flips
        // (SVD-content based):
        // - EXTI: bare RPR1 + IMR1 registers AND a grouped EXTI0_1
        //   interrupt (the stm32g071.svd signature). L552/L562 share
        //   the bare register seats but route per-line EXTI0..15
        //   IRQs, so the grouped-IRQ G0 flip must not fire there;
        //   U5/H5/N6 spell the registers EXTI_-prefixed and miss
        //   both names. -> Exti::set_g0_layout (split RPR1/FPR1,
        //   EXTICR in-block, IMR1@0x80, grouped IRQs 5/6/7). The
        //   v8m flip block below takes the U5/H5/L5/N6 maps with
        //   per-line IRQs (they carry SECCFGR1, G071 does not).
        // - RTC: ICSR + CR present (G0/G4/L5/U5 seat map; canonical
        //   maps name ISR, WB0/H5/N6 spell registers prefixed and
        //   miss). Alarm/wakeup IRQs from the SVD interrupt census:
        //   ALARM-named wins for alarm, WKUP-named for wakeup, else
        //   the RTC_STAMP/RTC vector serves both (G071/U5/L5),
        //   else the canonical defaults 41/2. -> Rtc::set_g0_layout.
        {
            fn g0_has_reg(p: &PeripheralInfo, want: &str) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => r.name == want,
                    MaybeArray::Array(r, _) => r.name == want,
                })
            }
            let mut exti_g0_bases: Vec<u32> = Vec::new();
            let mut rtc_g0_flips: Vec<(u32, u32, u32)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                match p.name.as_str() {
                    "EXTI" if g0_has_reg(resolved, "RPR1")
                        && g0_has_reg(resolved, "IMR1")
                        && p.interrupt.iter().chain(resolved.interrupt.iter())
                            .any(|i| i.name == "EXTI0_1") => {
                        exti_g0_bases.push(p.base_address as u32);
                    }
                    "RTC" if g0_has_reg(resolved, "ICSR")
                        && g0_has_reg(resolved, "CR") => {
                        let ints: &Vec<svd_parser::svd::Interrupt> =
                            if p.interrupt.is_empty() { &resolved.interrupt } else { &p.interrupt };
                        let mut alarm: Option<u32> = None;
                        let mut wakeup: Option<u32> = None;
                        let mut shared: Option<u32> = None;
                        for int in ints.iter() {
                            let v = int.value as u32;
                            if int.name.contains("ALARM") || int.name.contains("Alarm") {
                                alarm = Some(v);
                            } else if int.name.contains("WKUP") {
                                wakeup = Some(v);
                            } else if int.name == "RTC_STAMP" || int.name == "RTC" {
                                shared = Some(v);
                            }
                        }
                        rtc_g0_flips.push((
                            p.base_address as u32,
                            alarm.or(shared).unwrap_or(41),
                            wakeup.or(shared).unwrap_or(2),
                        ));
                    }
                    _ => {}
                }
            }
            if !exti_g0_bases.is_empty() || !rtc_g0_flips.is_empty() {
                for slot in &mut peripherals.peripherals {
                    if exti_g0_bases.contains(&slot.start) {
                        if let Some(e) = slot.peripheral.borrow_mut().as_any_mut()
                            .downcast_mut::<exti::Exti>()
                        {
                            e.set_g0_layout(true);
                        }
                    }
                    for (base, alarm, wakeup) in &rtc_g0_flips {
                        if slot.start == *base {
                            if let Some(r) = slot.peripheral.borrow_mut().as_any_mut()
                                .downcast_mut::<rtc::Rtc>()
                            {
                                r.set_g0_layout(true, *alarm, *wakeup);
                            }
                        }
                    }
                }
            }
        }

        // ARMv8-M EXTI split-register flip (SVD-content based):
        // IMR1-like register AT OFFSET 0x80 + RPR1-like +
        // SECCFGR1-like (bare on L5, EXTI_-prefixed on U5/H5/N6).
        // The 0x80 offset check is load-bearing: canonical maps
        // (F4/G4/L4/F3) also spell a register IMR1 but @0x00, and
        // IMR1-name presence alone would mis-seat them. SECCFGR1
        // excludes G071 (RPR1+IMR1@0x80 but no SECCFGR, grouped
        // IRQs — the G0 flip above owns it), WB (C1IMR1) and H7
        // (CPUIMR1). Per-line EXTI0 vector from the SVD census
        // (11 on U5/H5/L5, 20 on N6); bank2 = IMR2-like@0x90
        // present (H5/L5/N6, not U5), bank3 = IMR3-like@0xA0
        // present (N6 only). -> Exti::set_v8m_layout. The SEC_*
        // secure aliases (SEC_EXTI / EXTI_S, derivedFrom EXTI)
        // claim no slot; sec_window mirrors them onto this
        // instance, so they need no handling here.
        {
            fn v8m_reg_at(p: &PeripheralInfo, names: &[&str], off: u32) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => names.contains(&r.name.as_str()) && r.address_offset == off,
                    MaybeArray::Array(r, _) => names.contains(&r.name.as_str()) && r.address_offset == off,
                })
            }
            fn v8m_has_reg(p: &PeripheralInfo, names: &[&str]) -> bool {
                p.registers().any(|reg| match reg {
                    MaybeArray::Single(r) => names.contains(&r.name.as_str()),
                    MaybeArray::Array(r, _) => names.contains(&r.name.as_str()),
                })
            }
            let mut exti_v8m_flips: Vec<(u32, i32, bool, bool)> = Vec::new();
            for p in &device.peripherals {
                let p = match p {
                    MaybeArray::Single(p) => p,
                    MaybeArray::Array(_, _) => continue,
                };
                if p.name != "EXTI" {
                    continue;
                }
                let resolved = p.derived_from.as_ref()
                    .and_then(|d| svd_map.get(d.as_str()).copied())
                    .unwrap_or(p);
                if v8m_reg_at(resolved, &["IMR1", "EXTI_IMR1"], 0x80)
                    && v8m_has_reg(resolved, &["RPR1", "EXTI_RPR1"])
                    && v8m_has_reg(resolved, &["SECCFGR1", "EXTI_SECCFGR1"])
                {
                    let irq0 = p.interrupt.iter().chain(resolved.interrupt.iter())
                        .find(|i| i.name == "EXTI0")
                        .map(|i| i.value as i32)
                        .unwrap_or(11);
                    let bank2 = v8m_reg_at(resolved, &["IMR2", "EXTI_IMR2"], 0x90);
                    let bank3 = v8m_reg_at(resolved, &["IMR3", "EXTI_IMR3"], 0xA0);
                    exti_v8m_flips.push((p.base_address as u32, irq0, bank2, bank3));
                }
            }
            if !exti_v8m_flips.is_empty() {
                for slot in &mut peripherals.peripherals {
                    for (base, irq0, bank2, bank3) in &exti_v8m_flips {
                        if slot.start == *base {
                            if let Some(e) = slot.peripheral.borrow_mut().as_any_mut()
                                .downcast_mut::<exti::Exti>()
                            {
                                e.set_v8m_layout(true, *irq0, *bank2, *bank3);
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
            gtzc_mpcbb: [None; 4],
            gtzc_tzsc: [None; 2],
            gtzc_tzic: [None; 2],
            gtzc_geom: 0,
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
            (0xE000_2000, "FPB"),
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
                .or_else(|| Fpb::new(name))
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
        // GTZC enforcement indices + presence mirror (post-sort).
        self.gtzc_scan();
    }

    fn get_peripheral<T>(slots: &[PeripheralSlot<T>], addr: u32) -> Option<&PeripheralSlot<T>> {
        let index = slots.binary_search_by_key(&addr, |p| p.start)
            .map_or_else(|e| e.checked_sub(1), |v| Some(v));
        index.map(|i| slots.get(i).filter(|p| addr <= p.end)).flatten()
    }

    /// True when `addr` is covered by a separate VREFBUF slot (maps
    /// whose SVD lists VREFBUF as its own peripheral inside the
    /// SYSCFG window — G0/G4/L4/L5 @syscfg_base+0x30). Bus accesses
    /// there route to the Vrefbuf slot model ahead of the SYSCFG
    /// named-field window (§209 defect): the window otherwise
    /// shadows the slot with Syscfg's masked internal VREFBUF regs.
    /// Maps with no such slot are unaffected (F303's
    /// SYSCFG_COMP_OPAMP, where +0x30 is COMP6_CSR; WB55's combined
    /// SYSCFG_VREFBUF block — no separate slot either way).
    fn vrefbuf_slot_covers(&self, addr: u32) -> bool {
        match Self::get_peripheral(&self.peripherals, addr) {
            Some(p) => p.peripheral.borrow_mut().as_any_mut()
                .downcast_mut::<crate::peripherals::vrefbuf::Vrefbuf>().is_some(),
            None => false,
        }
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
        } else if self.syscfg_base != u32::MAX && self.syscfg_base <= addr && addr < self.syscfg_base + (SYSCFG_END - SYSCFG_BASE) && !self.vrefbuf_slot_covers(addr) {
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
        } else if self.syscfg_base != u32::MAX && self.syscfg_base <= addr && addr < self.syscfg_base + (SYSCFG_END - SYSCFG_BASE) && !self.vrefbuf_slot_covers(addr) {
            self.syscfg.borrow_mut().write(sys, addr - self.syscfg_base, value);
        } else if let Some(p) = Self::get_peripheral(&self.peripherals, addr) {
            let off = addr - p.start;
            p.peripheral.borrow_mut().write(sys, off, value);
            // GTZC TZIC level refresh: IER/FCR writes move the
            // (SR&IER) level that pends/clears IRQ8 (gtzc.rs).
            if self.gtzc_geom != 0
                && p.peripheral.borrow_mut().as_any_mut()
                    .downcast_ref::<gtzc::Gtzc>().is_some_and(|g| g.kind() == 3)
            {
                self.gtzc_refresh_irq();
            }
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
    fn ae3_map_claims_usb_spi_pads() {
        // AE3 claims are gated on the SVD describing MHU (the N6
        // stand-in marker): plain H743 must NOT claim them (an
        // ungated claim hijacked with_usb on STM32 maps — all USB
        // firmwares hung at USBRST), the MHU-injected H743 must.
        let plain = from_svd_file(include_str!("../../../site/vendor/stm32h743.svd"));
        assert!(!plain.peripherals.iter().any(|s| s.start == 0x4820_c100),
            "plain H743 (no MHU) claims no AE3 USB");
        assert!(plain.with_usb_at(0x4820_c100, |_| ()).is_none());
        let inj = "<peripheral><name>MHU</name><baseAddress>0x40040000</baseAddress><addressBlock><offset>0</offset><size>98304</size><usage>registers</usage></addressBlock></peripheral>";
        let svd = include_str!("../../../site/vendor/stm32h743.svd")
            .replace("</peripherals>", &format!("{inj}</peripherals>"));
        let p = Peripherals::from_svd(&svd, crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default());
        for (base, what) in [
            (0x4820_c100u32, "USB_AE3"),
            (0x4810_3000, "ALIF_SPI0"),
            (0x8300_0000, "OSPI"),
            (0x4300_0000, "LPSPI"),
            (0x4900_0000, "ALIF_PAD"),
            (0x4200_2000, "ALIF_PAD15"),
            (0x4901_0000, "I2C0"),
            (0x4901_1000, "I2C1"),
            (0x4901_3000, "I2C3"),
            (0x4903_4000, "I3C"),
            (0x4903_0000, "ALIF_CSI"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base), "{what} claimed at 0x{base:x}");
        }
        assert!(p.with_alif_usb(|_| ()).is_some(), "AE3 mailbox USB core targeted");
        assert!(p.with_usb_at(0x4820_c100, |_| ()).is_none(),
            "AE3 slot is the mailbox model, not a DWC2 UsbFs core");
        // LPSPI/PAD15 live in the F4 bitband window: the AE3 gate must
        // clear bitband or the slot claims are unreachable (read path
        // checks bitbanding before slot lookup).
        assert!(!p.bitband, "AE3 gate clears F4 bitband aliasing");
        assert!(plain.bitband, "plain H743 keeps bitband");
    }

    // v202 regression pin (test_usb map): the F407 SVD map must claim
    // NO AE3 slot, and the harness usb_reset must latch USBRST on the
    // real FS core at 0x50000000 — the AE3-first chain resolving there
    // left every USB firmware dead at the USBRST wait.
    #[test]
    fn f407_map_has_no_ae3_and_usb_reset_hits_fs() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f407.svd"));
        assert!(!p.peripherals.iter().any(|s| s.start == 0x4820_c100),
            "F407 map claims no AE3 USB slot");
        assert!(p.with_usb_at(0x5000_0000, |_| ()).is_some(), "FS seat at 0x50000000");
        p.usb_reset(&sys);
        assert_ne!(p.read(&sys, 0x5000_0014, 4) & (1 << 12), 0,
            "usb_reset latches USBRST on FS GINTSTS");
    }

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
mod f405_uart78_tests {
    use super::*;

    // The ST STM32F405/F415 SVDs omit UART7/UART8, but the silicon has
    // them (RM0090 memory map; PX4 FMUv2's console is UART7 on F405 —
    // CONFIG_UART7_SERIAL_CONSOLE — and polls SR.TC at 0x40007800 at
    // boot). from_svd registers both explicitly (guarded QSPI-style
    // push, F405/F415 device gate) with the silicon seats 82/83.
    // F401 silicon has no UART7/8: the gate must not claim there.
    #[test]
    fn f405_map_claims_uart7_uart8_slots() {
        let sys = crate::system::test_dummy_system();
        let p = Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f405.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        for (base, nm) in [(0x4000_7800u32, "UART7"), (0x4000_7C00u32, "UART8")] {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("{nm} slot must claim at {base:#x} on the F405 map"));
            assert!(slot.peripheral.borrow_mut().as_any_mut()
                .downcast_mut::<crate::peripherals::usart::Usart>().is_some(),
                "{base:#x} must be a Usart instance");
        }
        // Functional: CR1 UE|TE -> SR TXE reads 1 (the boot poll PX4 spins on).
        p.write(&sys, 0x4000_7800, 4, (1 << 13) | (1 << 3));
        assert_ne!(p.read(&sys, 0x4000_7800, 4) & (1 << 7), 0, "UART7 SR.TXE after UE|TE");
    }

    #[test]
    fn f401_map_does_not_claim_uart7() {
        let p = Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f401.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        assert!(!p.peripherals.iter().any(|s| s.start == 0x4000_7800),
            "F401 silicon has no UART7: no explicit slot");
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

    // Chip-specific functional proofs for the H742II/H750VB columns
    // (2026-12-15): H7-seat assertions mirroring h743_map_claims_and_holes
    // but driven through EACH chip's own SVD map, plus functional CRC/RNG
    // datapaths and the OTG2 FS smoke. FLASH ACR+KEYR1 and LTDC SSCR
    // readbacks follow the F756/F765 census-pin precedent
    // (`f756_map_claims_flash_ltdc_eth_qspi`).
    #[test]
    fn h742_h750_functional_readbacks() {
        let sys = crate::system::test_dummy_system();
        let maps: [(&str, &'static str); 2] = [
            (include_str!("../../../site/vendor/stm32h742.svd"), "H742"),
            (include_str!("../../../site/vendor/stm32h750.svd"), "H750"),
        ];
        for &(svd, what) in &maps {
            let p = from_svd_file(svd);
            // FLASH @0x52002000: ACR write/readback (H7 mask 0x3F),
            // then the KEYR1 unlock sequence clears CR1 LOCK1.
            p.write(&sys, 0x5200_2000, 4, 0x15);
            assert_eq!(p.read(&sys, 0x5200_2000, 4) & 0x3F, 0x15,
                "{what} FLASH ACR readback");
            assert_ne!(p.read(&sys, 0x5200_200C, 4) & 1, 0,
                "{what} FLASH CR1 LOCK1 set at reset");
            p.write(&sys, 0x5200_2004, 4, 0x4567_0123); // KEYR1 key1
            p.write(&sys, 0x5200_2004, 4, 0xCDEF_89AB); // KEYR1 key2
            assert_eq!(p.read(&sys, 0x5200_200C, 4) & 1, 0,
                "{what} FLASH KEYR1 unlock clears LOCK1");
            // LTDC SSCR readback at the H7 seat.
            p.write(&sys, 0x5000_1008, 4, 0x0007_0007);
            assert_eq!(p.read(&sys, 0x5000_1008, 4), 0x0007_0007,
                "{what} LTDC SSCR readback");
            // GPIOB MODER/ODR (PB0) readbacks.
            p.write(&sys, 0x5802_0400, 4, 1);
            assert_eq!(p.read(&sys, 0x5802_0400, 4) & 3, 1,
                "{what} GPIOB MODER readback");
            p.write(&sys, 0x5802_0414, 4, 1);
            assert_eq!(p.read(&sys, 0x5802_0414, 4) & 1, 1,
                "{what} GPIOB ODR readback");
            // EXTI CPUIMR1 (H7 reseat) readback.
            p.write(&sys, 0x5800_0080, 4, 1 << 5);
            assert_eq!(p.read(&sys, 0x5800_0080, 4) & (1 << 5), 1 << 5,
                "{what} EXTI CPUIMR1 readback");
            // WWDG CR readback.
            p.write(&sys, 0x5000_3000, 4, 0xFF);
            assert_eq!(p.read(&sys, 0x5000_3000, 4) & 0xFF, 0xFF,
                "{what} WWDG CR readback");
            // CRC functional vector through the map (canonical crc.rs pin).
            p.write(&sys, 0x5802_4C00, 4, 0x3132_3334);
            assert_eq!(p.read(&sys, 0x5802_4C00, 4), 0xA695_C4AA,
                "{what} CRC32 of 0x31323334 through map");
        }
    }

    // RNG entropy datapath through EACH chip's own map: seeded pool word
    // drains into DR on tick with SECS clear (rng.rs pin pattern,
    // single-threaded suite convention — pool is process-global).
    #[test]
    fn h742_h750_rng_entropy_through_map() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        let maps: [(&str, &'static str); 2] = [
            (include_str!("../../../site/vendor/stm32h742.svd"), "H742"),
            (include_str!("../../../site/vendor/stm32h750.svd"), "H750"),
        ];
        for &(svd, what) in &maps {
            let p = from_svd_file(svd);
            rng::rng_clear_entropy();
            rng::rng_seed_entropy(&[0xCAFE_F00D]);
            p.write(&sys, 0x4802_1800, 4, 1 << 2); // RNG CR: RNGEN
            crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
            {
                let slot = p.peripherals.iter().find(|s| s.start == 0x4802_1800)
                    .unwrap_or_else(|| panic!("{what} RNG slot must claim at 0x48021800"));
                let mut b = slot.peripheral.borrow_mut();
                let r = b.as_any_mut().downcast_mut::<rng::Rng>()
                    .unwrap_or_else(|| panic!("{what} RNG slot is an Rng"));
                r.tick(&sys);
            }
            assert_eq!(p.read(&sys, 0x4802_1800 + 8, 4), 0xCAFE_F00D,
                "{what} RNG DR drains seeded entropy through map");
            assert_eq!(p.read(&sys, 0x4802_1800 + 4, 4) & (1 << 2), 0,
                "{what} RNG SECS clear on entropy");
            rng::rng_clear_entropy();
        }
    }

    // OTG2 FS seat functional smoke through EACH chip's own map
    // (mirrors h743_otg2_hs_fs_seat_smoke): harness enumeration, SETUP
    // GRXSTSP + FIFO0 pops, EP1 IN roundtrip via the DFIFO1 page.
    #[test]
    fn h742_h750_otg2_fs_seat_smoke() {
        let sys = crate::system::test_dummy_system();
        let maps: [(&str, &'static str); 2] = [
            (include_str!("../../../site/vendor/stm32h742.svd"), "H742"),
            (include_str!("../../../site/vendor/stm32h750.svd"), "H750"),
        ];
        for &(svd, what) in &maps {
            let p = from_svd_file(svd);
            assert!(p.peripherals.iter().any(|s| s.start == 0x4008_0000),
                "{what} OTG2 slot must claim at 0x40080000");
            assert_ne!(p.read(&sys, 0x4008_0900, 4) & (1 << 15), 0,
                "{what} OTG2 DIEPCTL0 USBACTEP at reset");
            p.usb_reset(&sys);
            p.usb_enumerated(&sys);
            p.usb_inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x12, 0x00]);
            assert_eq!(p.read(&sys, 0x4008_0020, 4), (6 << 17) | (8 << 4),
                "{what} OTG2 GRXSTSP SETUP word");
            assert_eq!(p.read(&sys, 0x4008_1000, 4), 0x0100_0680,
                "{what} OTG2 FIFO0 SETUP word0");
            assert_eq!(p.read(&sys, 0x4008_1000, 4), 0x0012_0000,
                "{what} OTG2 FIFO0 SETUP word1");
            p.write(&sys, 0x4008_0930, 4, 4); // DIEPTSIZ1 XFRSIZ=4
            p.write(&sys, 0x4008_2000, 4, 0x4443_4241); // DFIFO1 "ABCD"
            p.write(&sys, 0x4008_0920, 4, (1 << 31) | 64); // DIEPCTL1 EPENA|MPSIZ64
            assert_eq!(p.usb_take_in(1), b"ABCD".to_vec(),
                "{what} OTG2 EP1 IN blob via DFIFO1 page");
        }
    }

    // H750-only CRYP/HASH silicon (absent on H743): AES-128 ECB vector
    // (openssl-verified; canonical arm of cryp.rs
    // wb_aes128_ecb_vector_and_ccf) and SHA-256("abcd") HR0 (hash.rs
    // pin vector), both driven through the H750 SVD map at SVD bases.
    #[test]
    fn h750_cryp_hash_vectors_through_map() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32h750.svd"));
        let key = [0x2b7e1516u32, 0x28aed2a6, 0xabf71588, 0x09cf4f3c];
        let pt = [0x6bc1bee2u32, 0x2e409f96, 0xe93d7e11, 0x739172a4];
        let ct = [0x6ce7e133u32, 0xbe1a23da, 0xff495b40, 0x88ecd4d0];
        for (i, &k) in key.iter().enumerate() {
            p.write(&sys, 0x4802_1000 + 0x20 + 4 * i as u32, 4, k); // KEYR0..3 canonical
        }
        p.write(&sys, 0x4802_1000, 4, 0x8000); // CR: CRYPEN, AES ECB encrypt
        for &w in &pt {
            p.write(&sys, 0x4802_1000 + 0x08, 4, w); // DIN
        }
        for (i, &want) in ct.iter().enumerate() {
            assert_eq!(p.read(&sys, 0x4802_1000 + 0x0C, 4), want,
                "H750 CRYP DOUT{i} ECB vector through map");
        }
        // HASH: INIT, ALGO=SHA-256 (bits 19:18 = 10), DIN "abcd" BE, DCAL.
        p.write(&sys, 0x4802_1400, 4, 1);
        p.write(&sys, 0x4802_1400, 4, 1 << 18);
        p.write(&sys, 0x4802_1400 + 4, 4, 0x6162_6364); // DIN
        p.write(&sys, 0x4802_1400 + 8, 4, 0x100); // DCAL
        assert_eq!(p.read(&sys, 0x4802_1400 + 0x310, 4), 0x88D4_266F,
            "H750 HASH SHA-256(abcd) HR0 through map");
    }
}

#[cfg(test)]
mod variants5_tests {
    use super::*;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    // Variants round-5 census pins (2026-12-14). Sources: ST
    // STM32_SVD 1.20.0 (Arduino core cache) — F756 census-identical
    // to F746 (88 peripherals, same names+bases; NO JPEG block —
    // the F756 brief's JPEG claim is corrected by this census),
    // F415 census-identical to F405/F417 (76 each).
    #[test]
    fn f756_map_claims_flash_ltdc_eth_qspi() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f756.svd"));
        for (base, what) in [
            (0x4002_3C00u32, "FLASH"),
            (0x4001_6800, "LTDC"),
            (0x4002_8000, "Ethernet_MAC"),
            (0x4002_9000, "Ethernet_DMA"),
            (0xA000_1000, "QUADSPI"),
            (0xE004_2000, "DBG (DBGMCU alias)"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the F756 map");
        }
        // F756 has no JPEG silicon (F746-class map; JPEG is F767+).
        assert!(!p.peripherals.iter().any(|s| s.start == 0x5005_1000),
            "no JPEG slot on the F756 map");
        // FLASH ACR write/readback through the claimed block.
        p.write(&sys, 0x4002_3C00, 4, 0x705);
        assert_eq!(p.read(&sys, 0x4002_3C00, 4) & 0x705, 0x705, "F756 FLASH ACR readback");
        // LTDC SSCR readback through the claim.
        p.write(&sys, 0x4001_6808, 4, 0x0007_0007);
        assert_eq!(p.read(&sys, 0x4001_6808, 4), 0x0007_0007, "F756 LTDC SSCR readback");
    }

    #[test]
    fn f415_map_claims_eth_flash_c_adc() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f415.svd"));
        for (base, what) in [
            (0x4002_8000u32, "Ethernet_MAC"),
            (0x4002_3C00, "FLASH"),
            (0x4001_2300, "C_ADC (ADC common alias)"),
            (0xE004_2000, "DBG (DBGMCU alias)"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the F415 map");
        }
        // F415 OG package = F405 silicon map: no LTDC/SAI slots.
        assert!(!p.peripherals.iter().any(|s| s.start == 0x4001_6800),
            "no LTDC slot on F415");
        p.write(&sys, 0x4002_3C00, 4, 0x705);
        assert_eq!(p.read(&sys, 0x4002_3C00, 4) & 0x705, 0x705, "F415 FLASH ACR readback");
    }

    // F405VG record shares the stm32f405.svd file with F405RG
    // (package-only difference: LQFP100 vs LQFP64; sizes identical
    // 1M/128K per variant boards_entry GENERIC_F405VGTX). Pin the
    // shared-map facts the VG record relies on: ETH/FLASH claimed,
    // LTDC absent, and the SPI4 seat (0x40013400) has NO slot — the
    // ST SVD omits SPI4/5/6 entries on this silicon (benign-0).
    #[test]
    fn f405vg_shares_f405_map() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f405.svd"));
        for (base, what) in [
            (0x4002_8000u32, "Ethernet_MAC"),
            (0x4002_3C00, "FLASH"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the shared F405 map");
        }
        assert!(!p.peripherals.iter().any(|s| s.start == 0x4001_6800),
            "no LTDC slot on the shared F405 map");
        // SPI4 seat: RM0090 silicon-present (SVD-omitted) — claimed
        // via the guarded explicit slot since the spi456 lane (this
        // pin previously asserted its absence under the benign-0
        // reading; the census in .pw-scratch/spi456dsi supersedes).
        let spi4 = p.peripherals.iter().find(|s| s.start == 0x4001_3400)
            .expect("SPI4 explicit slot on the shared F405 map");
        assert!(spi4.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<Spi>().is_some(), "0x40013400 is a Spi instance");
        p.write(&sys, 0x4002_3C00, 4, 0x705);
        assert_eq!(p.read(&sys, 0x4002_3C00, 4) & 0x705, 0x705, "shared-F405 FLASH ACR readback");
    }

    // STM32N657X0 census (2026-12-15): official ST SVD
    // (Keil.STM32N6xx_DFP 1.2.2, Open-CMSIS-Pack mirror
    // CMSIS/SVD/STM32N657.svd, 94 peripherals). The N6 map seats
    // differ wholesale from F4/H7 (RCC @0x46028000, GPIOA
    // @0x46020000, USART1 @0x42001000 new-layout, DBGMCU
    // @0x44001000 APB seat, merged "ETH" block @0x48036000).
    // Load-bearing negatives: the real N6 SVD describes NO MHU
    // and NO UTIMER (those models serve the ALIF AE3 firmware —
    // OpenMV AE3 is Alif Ensemble, not STM32N6; the svd_has_mhu
    // gate must keep them OFF this map, and the span-free UTIMER
    // claim must lose to the SVD's 0x4800xxxx owners:
    // GFXTIM @0x48004000, CSI @0x48006000).
    #[test]
    fn n657_map_claims_svd_seats() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32n657.svd"));
        for (base, what) in [
            (0x4602_8000u32, "RCC"),
            (0x4602_0000, "GPIOA"),
            (0x4200_1000, "USART1 (new layout)"),
            (0x4400_1000, "DBGMCU"),
            (0x4000_0000, "TIM2"),
            (0x4803_6000, "ETH (merged MAC)"),
            (0x4800_1000, "LTDC"),
            (0x4802_1000, "DMA2D"),
            (0x4802_3000, "JPEG"),
            (0x4802_7000, "SDMMC1"),
            (0x4802_5000, "XSPI1"),
            (0x4802_B400, "XSPIM"),
            (0x4000_A000, "FDCAN1"),
            (0x4000_5400, "I2C1"),
            (0x4200_3000, "SPI1"),
            (0x4600_4000, "RTC"),
            (0x4402_0800, "CRYP"),
            (0x4402_0400, "HASH"),
            (0x4402_0000, "RNG"),
            (0x4602_4C00, "CRC"),
            (0x4600_4800, "IWDG"),
            (0x4000_2C00, "WWDG"),
            // SYSCFG claims no slot (named-field-only window —
            // syscfg_base assert below pins the seat instead).
            (0x4602_4800, "PWR"),
            (0x4602_5000, "EXTI"),
            (0x4002_2000, "ADC1"),
            (0x4200_5800, "SAI1"),
            (0x4802_8400, "DCMI"),
            (0x4804_0000, "OTG1"),
            (0x4802_4000, "FMC1"),
        ] {
            assert!(p.peripherals.iter().any(|s| s.start == base),
                "{what} slot must claim at {base:#x} on the N657 map");
        }
        // No MHU/Alif seats and no UTIMER span claim on the real
        // N6 map (SVD-content law: MHU gate is svd_has_mhu).
        assert!(!p.peripherals.iter().any(|s| s.start == mhu::MHU_BASE),
            "no MHU slot on the real N657 map");
        assert!(!p.peripherals.iter().any(|s| s.start == utimer::UTIMER_BASE),
            "no UTIMER slot on the real N657 map (SVD owners win)");
        // SYSCFG window must point at the N6 seat, not the F4 default
        // (and not the SYSCFG_S secure alias @0x56008000 — census).
        assert_eq!(p.syscfg_base, 0x4600_8000, "SYSCFG window at the N6 seat");
        // Bitband alias must be OFF: N6 bases live inside the F4
        // alias window (0x42xxxxxx) by SVD content (§112 law).
        assert!(!p.bitband, "F4 bitband cleared on the N657 map");
    }

    // Per-map NVIC implemented-IRQ census (from_svd): the count is
    // max(SVD interrupt)+1, resolved through derivedFrom parents.
    // MHU-carrying stand-in maps (AE3) keep full capacity because
    // UTIMER's IRQ467/469/472 appear in no SVD interrupt list.
    #[test]
    fn nvic_irq_count_from_svd_census_and_mhu_exception() {
        let p407 = from_svd_file(include_str!("../../../site/vendor/stm32f407.svd"));
        assert_eq!(p407.nvic.borrow().irq_count, 90, "F407: max IRQ89 + 1");
        assert_eq!(p407.nvic2.borrow().irq_count, 90, "core2 view follows");
        let pn6 = from_svd_file(include_str!("../../../site/vendor/stm32n657.svd"));
        assert_eq!(pn6.nvic.borrow().irq_count, 195, "N657: max IRQ194 + 1");
        // H743 stand-in + injected MHU (the AE3 probe shape): capacity.
        let h743 = include_str!("../../../site/vendor/stm32h743.svd");
        let inj = "<peripheral><name>MHU</name><baseAddress>0x40040000</baseAddress><addressBlock><offset>0</offset><size>98304</size><usage>registers</usage></addressBlock></peripheral>";
        assert!(h743.contains("</peripherals>"), "inject anchor");
        let owned = h743.replace("</peripherals>", &format!("{inj}</peripherals>"));
        let pae3 = Peripherals::from_svd(
            &owned,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        assert_eq!(pae3.nvic.borrow().irq_count, nvic::NVIC_IRQ_COUNT,
            "MHU stand-in maps keep 512 (UTIMER 467)");
        // Without the injection the same H743 SVD derives 150.
        let ph7 = from_svd_file(h743);
        assert_eq!(ph7.nvic.borrow().irq_count, 150, "H743: max IRQ149 + 1");
    }
}


#[cfg(test)]
mod siliconloop_tests {
    use super::*;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }
    fn slot<'a>(p: &'a Peripherals, base: u32, what: &str) -> std::cell::RefMut<'a, Box<dyn Peripheral>> {
        let s = p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"));
        s.peripheral.borrow_mut()
    }

    // Already-claimed ✗ cells (probe-verified claimed; pin = regression lock):
    // G431 FDCAN1/CORDIC/FMAC/UCPD1 claimed since the G474 completion but
    // the FEATURES cells stayed ✗ from the stale board doc.
    #[test]
    fn g431_fdcan_cordic_fmac_ucpd_claimed() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32g431.svd"));
        {
            let mut b = slot(&p, 0x4000_6400, "FDCAN1");
            assert!(b.as_any_mut().downcast_mut::<fdcan::Fdcan>().is_some(), "G431 FDCAN1 is Fdcan");
        }
        assert_eq!(p.read(&sys, 0x4000_6400, 4), 0x3321_0001, "G431 FDCAN1 CREL");
        {
            let mut b = slot(&p, 0x4002_0C00, "CORDIC");
            assert!(b.as_any_mut().downcast_mut::<cordic::Cordic>().is_some(), "G431 CORDIC is Cordic");
        }
        {
            let mut b = slot(&p, 0x4002_1400, "FMAC");
            assert!(b.as_any_mut().downcast_mut::<fmac::Fmac>().is_some(), "G431 FMAC is Fmac");
        }
        {
            let mut b = slot(&p, 0x4000_A000, "UCPD1");
            assert!(b.as_any_mut().downcast_mut::<ucpd::Ucpd>().is_some(), "G431 UCPD1 is Ucpd");
        }
        p.write(&sys, 0x4000_A000, 4, 0x8000_0001);
        assert_eq!(p.read(&sys, 0x4000_A000, 4), 0x8000_0001, "G431 UCPD1 CFG1 store");
    }

    #[test]
    fn f769_cec_lptim_claimed() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f769.svd"));
        {
            let mut b = slot(&p, 0x4000_6C00, "CEC");
            assert!(b.as_any_mut().downcast_mut::<cec::Cec>().is_some(), "F769 CEC is Cec");
        }
        {
            let mut b = slot(&p, 0x4000_2400, "LPTIM1");
            assert!(b.as_any_mut().downcast_mut::<lptim::Lptim>().is_some(), "F769 LPTIM1 is Lptim");
        }
        assert_eq!(p.read(&sys, 0x4000_2418, 4), 1, "F769 LPTIM1 ARR reset = 1 (SVD)");
    }

    #[test]
    fn f412_dfsdm_i2c4_claimed() {
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f412.svd"));
        {
            let mut b = slot(&p, 0x4001_6000, "DFSDM");
            assert!(b.as_any_mut().downcast_mut::<dfsdm::Dfsdm>().is_some(), "F412 DFSDM is Dfsdm");
        }
        {
            let mut b = slot(&p, 0x4000_6000, "I2C4");
            assert!(b.as_any_mut().downcast_mut::<i2c::I2c>().is_some(), "F412 I2C4 is I2c");
        }
    }

    // Name-arm gaps (fail-pre): HDMI_CEC / FMPI2C / digitless LPTIM /
    // UCPD2 / SWPMI / SAI3-4 / UART9-12 / TIM18 / ADC12 / ADCC / OCTOSPI.
    #[test]
    fn f446_hdmi_cec_fmpi2c_claimed() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f446.svd"));
        {
            let mut b = slot(&p, 0x4000_6C00, "HDMI_CEC");
            assert!(b.as_any_mut().downcast_mut::<cec::Cec>().is_some(), "F446 HDMI_CEC is Cec");
        }
        p.write(&sys, 0x4000_6C00, 4, 1); // CEC_CR CECEN
        assert_eq!(p.read(&sys, 0x4000_6C00, 4), 1, "F446 HDMI_CEC CR store");
        {
            let mut b = slot(&p, 0x4000_6000, "FMPI2C");
            let i = b.as_any_mut().downcast_mut::<i2c::I2c>().expect("F446 FMPI2C is I2c");
            assert!(i.wb_layout(), "FMPI2C takes the new-layout (TIMINGR/ISR) map");
        }
    }

    #[test]
    fn f413_lptim_fmpi2c_uart9_claimed() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f413.svd"));
        {
            let mut b = slot(&p, 0x4000_2400, "LPTIM");
            assert!(b.as_any_mut().downcast_mut::<lptim::Lptim>().is_some(), "F413 LPTIM is Lptim");
        }
        assert_eq!(p.read(&sys, 0x4000_2418, 4), 1, "F413 LPTIM ARR reset = 1 (SVD)");
        {
            let mut b = slot(&p, 0x4000_6000, "FMPI2C");
            assert!(b.as_any_mut().downcast_mut::<i2c::I2c>().is_some(), "F413 FMPI2C is I2c");
        }
        {
            let mut b = slot(&p, 0x4001_1800, "UART9");
            assert!(b.as_any_mut().downcast_mut::<usart::Usart>().is_some(), "F413 UART9 is Usart");
        }
        {
            let mut b = slot(&p, 0x4001_1C00, "UART10");
            assert!(b.as_any_mut().downcast_mut::<usart::Usart>().is_some(), "F413 UART10 is Usart");
        }
    }

    #[test]
    fn g071_hdmi_cec_ucpd2_claimed() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32g071.svd"));
        {
            let mut b = slot(&p, 0x4000_7800, "HDMI_CEC");
            assert!(b.as_any_mut().downcast_mut::<cec::Cec>().is_some(), "G071 HDMI_CEC is Cec");
        }
        {
            let mut b = slot(&p, 0x4000_A400, "UCPD2");
            assert!(b.as_any_mut().downcast_mut::<ucpd::Ucpd>().is_some(), "G071 UCPD2 is Ucpd");
        }
        p.write(&sys, 0x4000_A400, 4, 0x8000_0001);
        assert_eq!(p.read(&sys, 0x4000_A400, 4), 0x8000_0001, "G071 UCPD2 CFG1 store");
    }

    #[test]
    fn h7_swpm_sai34_claimed() {
        let p = from_svd_file(include_str!("../../../site/vendor/stm32h743.svd"));
        {
            let mut b = slot(&p, 0x4000_8800, "SWPMI");
            assert!(b.as_any_mut().downcast_mut::<swpmi::Swpmi>().is_some(), "H743 SWPMI is Swpmi");
        }
        {
            let mut b = slot(&p, 0x4001_6000, "SAI3");
            assert!(b.as_any_mut().downcast_mut::<sai::Sai>().is_some(), "H743 SAI3 is Sai");
        }
        {
            let mut b = slot(&p, 0x5800_5400, "SAI4");
            assert!(b.as_any_mut().downcast_mut::<sai::Sai>().is_some(), "H743 SAI4 is Sai");
        }
    }

    #[test]
    fn h563_gpdma_lptim6_uart_claimed() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32h563.svd"));
        {
            let mut b = slot(&p, 0x4002_0000, "GPDMA1");
            assert!(b.as_any_mut().downcast_mut::<gpdma::Gpdma>().is_some(), "H563 GPDMA1 is Gpdma");
        }
        assert_eq!(p.read(&sys, 0x4002_0060, 4), 1, "H563 GPDMA1 C0SR reset = 1 (SVD)");
        {
            let mut b = slot(&p, 0x4002_1000, "GPDMA2");
            assert!(b.as_any_mut().downcast_mut::<gpdma::Gpdma>().is_some(), "H563 GPDMA2 is Gpdma");
        }
        {
            let mut b = slot(&p, 0x4400_5400, "LPTIM6");
            assert!(b.as_any_mut().downcast_mut::<lptim::Lptim>().is_some(), "H563 LPTIM6 is Lptim");
        }
        for (base, what) in [(0x4000_8000u32, "UART9"), (0x4000_6800, "USART10"),
                             (0x4000_6C00, "USART11"), (0x4000_8400, "UART12")] {
            let mut b = slot(&p, base, what);
            assert!(b.as_any_mut().downcast_mut::<usart::Usart>().is_some(), "{what} is Usart");
        }
        {
            let mut b = slot(&p, 0x4202_8300, "ADCC");
            assert!(b.as_any_mut().downcast_mut::<adc::AdcCommon>().is_some(), "H563 ADCC is AdcCommon");
        }
        {
            let mut b = slot(&p, 0x4700_1400, "OCTOSPI");
            assert!(b.as_any_mut().downcast_mut::<octospi::Octospi>().is_some(), "H563 OCTOSPI is Octospi");
        }
        {
            let mut b = slot(&p, 0x4600_8400, "DLYBSD1");
            assert!(b.as_any_mut().downcast_mut::<octospi::OctospiMgr>().is_some(), "H563 DLYBSD1 is OctospiMgr");
        }
    }

    #[test]
    fn n657_gpdma_ucpd_tim18_claimed() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32n657.svd"));
        {
            let mut b = slot(&p, 0x4002_1000, "GPDMA");
            assert!(b.as_any_mut().downcast_mut::<gpdma::Gpdma>().is_some(), "N657 GPDMA is Gpdma");
        }
        assert_eq!(p.read(&sys, 0x4002_1060, 4), 1, "N657 GPDMA C0SR reset = 1 (SVD)");
        assert_eq!(p.read(&sys, 0x4002_1000 + 0x7E0, 4), 1, "N657 GPDMA C15SR reset = 1 (SVD, span > 0x400)");
        {
            let mut b = slot(&p, 0x4802_0000, "HPDMA");
            assert!(b.as_any_mut().downcast_mut::<gpdma::Gpdma>().is_some(), "N657 HPDMA is Gpdma");
        }
        {
            let mut b = slot(&p, 0x4000_2400, "LPTIM1");
            assert!(b.as_any_mut().downcast_mut::<lptim::Lptim>().is_some(), "N657 LPTIM1 is Lptim");
        }
        {
            let mut b = slot(&p, 0x4000_4000, "SPDIFRX");
            assert!(b.as_any_mut().downcast_mut::<spdifrx::SpdifRx>().is_some(), "N657 SPDIFRX is SpdifRx");
        }
        {
            let mut b = slot(&p, 0x4000_FC00, "UCPD");
            assert!(b.as_any_mut().downcast_mut::<ucpd::Ucpd>().is_some(), "N657 UCPD is Ucpd");
        }
        p.write(&sys, 0x4000_FC00, 4, 0x8000_0001);
        assert_eq!(p.read(&sys, 0x4000_FC00, 4), 0x8000_0001, "N657 UCPD CFG1 store");
        {
            let mut b = slot(&p, 0x4200_3C00, "TIM18");
            assert!(b.as_any_mut().downcast_mut::<tim::Timer>().is_some(), "N657 TIM18 is Timer");
        }
        {
            let mut b = slot(&p, 0x4002_2300, "ADC12");
            assert!(b.as_any_mut().downcast_mut::<adc::AdcCommon>().is_some(), "N657 ADC12 is AdcCommon");
        }
        // Secure _S aliases mirror onto the NS instance (slot-miss retry).
        p.write(&sys, 0x4000_0024, 4, 0x1234); // TIM2 CNT
        assert_eq!(p.read(&sys, 0x5000_0024, 4), 0x1234, "N657 TIM2_S CNT mirrors TIM2");
    }

    #[test]
    fn u585_gpdma_lpdc_claimed() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32u585.svd"));
        {
            let mut b = slot(&p, 0x4002_0000, "GPDMA1");
            assert!(b.as_any_mut().downcast_mut::<gpdma::Gpdma>().is_some(), "U585 GPDMA1 is Gpdma");
        }
        assert_eq!(p.read(&sys, 0x4002_0060, 4), 1, "U585 GPDMA1 C0SR reset = 1 (SVD)");
        {
            let mut b = slot(&p, 0x4602_5000, "LPDMA1");
            assert!(b.as_any_mut().downcast_mut::<gpdma::Gpdma>().is_some(), "U585 LPDMA1 is Gpdma");
        }
        {
            let mut b = slot(&p, 0x4202_8300, "ADC12");
            assert!(b.as_any_mut().downcast_mut::<adc::AdcCommon>().is_some(), "U585 ADC12 is AdcCommon");
        }
    }

    // WB0: ADC takes the WB0 register map (VERSION_ID/CONF/CTRL/SEQ/
    // DS_DATAOUT), not the F4 map; FLASH_CTRL reads SVD resets; RCC
    // ENR seats store verbatim.
    #[test]
    fn wb0_adc_wb0_layout_and_conversion() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32wb09.svd"));
        {
            let mut b = slot(&p, 0x4100_6000, "ADC");
            let a = b.as_any_mut().downcast_mut::<adc::Adc>().expect("WB0 ADC is Adc");
            assert!(a.wb0_layout(), "WB0 ADC takes wb0_layout (VERSION_ID discriminator)");
        }
        assert_eq!(p.read(&sys, 0x4100_6000, 4), 0x30, "WB0 ADC VERSION_ID reset (SVD)");
        assert_eq!(p.read(&sys, 0x4100_6004, 4), 0x20002, "WB0 ADC CONF reset (SVD)");
        assert_eq!(p.read(&sys, 0x4100_6028, 4), 0x555, "WB0 ADC COMP_1 reset (SVD)");
        assert_eq!(p.read(&sys, 0x4100_603C, 4), 0x0FFF_0000, "WB0 ADC WD_TH reset (SVD)");
        // ADC_ON_OFF | START_CONV (CTRL bits 0/1, stm32wb09.h).
        p.write(&sys, 0x4100_6008, 4, 0x3);
        // Advance the instruction clock well past the conversion delay
        // and tick the model until EOC (IRQ_STATUS bit0) latches.
        // The global counter is restored afterwards (single-threaded
        // suite: later count-sensitive pins must not see the bump).
        let count_base = crate::system::INSTRUCTION_COUNT.load(std::sync::atomic::Ordering::Relaxed);
        crate::system::INSTRUCTION_COUNT.fetch_add(1_000_000, std::sync::atomic::Ordering::Relaxed);
        for _ in 0..4 {
            let mut b = slot(&p, 0x4100_6000, "ADC");
            b.as_any_mut().downcast_mut::<adc::Adc>().unwrap().tick(&sys);
        }
        let eoc = p.read(&sys, 0x4100_604C, 4) & 1;
        crate::system::INSTRUCTION_COUNT.store(count_base, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(eoc, 1, "WB0 ADC EOC after conversion");
    }

    #[test]
    fn wb0_flash_ctrl_svd_resets() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32wb09.svd"));
        assert_eq!(p.read(&sys, 0x4000_1004, 4), 0x10, "FLASH_CTRL CONFIG reset (SVD)");
        assert_eq!(p.read(&sys, 0x4000_100C, 4), 0x3F, "FLASH_CTRL IRQMASK reset (SVD)");
        assert_eq!(p.read(&sys, 0x4000_1014, 4), 0x6BFFF, "FLASH_CTRL SIZE reset (SVD)");
        assert_eq!(p.read(&sys, 0x4000_1024, 4), 0xFFFF_FFFF, "FLASH_CTRL LFSRVAL reset (SVD)");
        assert_eq!(p.read(&sys, 0x4000_1040, 4), 0xFFFF_FFFF, "FLASH_CTRL DATA0 reset (SVD)");
    }

    #[test]
    fn wb0_rcc_enr_verbatim_store() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32wb09.svd"));
        // RCC @0x48400000 (WB09 SVD): AHBENR@0x50 reset 0xC; APB1ENR@0x58.
        assert_eq!(p.read(&sys, 0x4840_0050, 4), 0xC, "WB0 RCC AHBENR reset (SVD)");
        p.write(&sys, 0x4840_0058, 4, 0xFFFF_FFFF);
        assert_eq!(p.read(&sys, 0x4840_0058, 4), 0xFFFF_FFFF, "WB0 RCC APB1ENR verbatim store");
        p.write(&sys, 0x4840_0054, 4, 0xDEAD_BEEF);
        assert_eq!(p.read(&sys, 0x4840_0054, 4), 0xDEAD_BEEF, "WB0 RCC APB0ENR verbatim store");
    }

    // ── §159 lawloop pins (fail-pre: FDCAN3 hole, wrong RAM windows,
    // RAMCFG/RIFSC/RISAF/IAC benign-0 holes) ──────────────────────────

    #[test]
    fn lawloop_g474_fdcan3_claimed() {
        let sys = crate::system::test_dummy_system();
        let mut p = from_svd_file(include_str!("../../../site/vendor/stm32g474.svd"));
        // DS12229 (G474 datasheet): "The three CAN modules (FDCAN1, FDCAN2
        // and FDCAN3)" — FDCAN3 is real G474 silicon, not a superset artifact.
        assert!(p.peripherals.iter().any(|s| s.start == 0x4000_6C00), "G474 FDCAN3 regs claim");
        assert_eq!(p.read(&sys, 0x4000_6C00, 4), 0x3321_0001, "FDCAN3 CREL (M_CAN constant)");
        // Compact RAM: SRAMCAN @0x4000A400, stride 0x350 (RM0440 §44.3.6-class;
        // Zephyr stm32g473.dtsi fdcan3 mram offset 0x6a0).
        assert!(p.peripherals.iter().any(|s| s.start == 0x4000_A400 + 2 * 0x350), "FDCAN3 RAM window");
        p.write(&sys, 0x4000_A400 + 2 * 0x350 + 0x10, 4, 0xCAFE_BABE);
        assert_eq!(p.read(&sys, 0x4000_A400 + 2 * 0x350 + 0x10, 4), 0xCAFE_BABE, "FDCAN3 RAM round-trip");
    }

    #[test]
    fn lawloop_n657_fdcan123_claimed() {
        let sys = crate::system::test_dummy_system();
        let mut p = from_svd_file(include_str!("../../../site/vendor/stm32n657.svd"));
        // RM0486 §71.1: three CAN modules + shared 10-Kbyte message RAM;
        // CMSIS SRAMCAN_BASE = APB1+0xC000; Zephyr stm32n6.dtsi partitions
        // offsets 0 / 0xD54 / 0x1AA8 bytes.
        for b in [0x4000_A000u32, 0x4000_A400, 0x4000_E800] {
            assert!(p.peripherals.iter().any(|s| s.start == b), "N657 FDCAN regs @{b:#x} claim");
        }
        assert_eq!(p.read(&sys, 0x4000_E800, 4), 0x3321_0001, "N657 FDCAN3 CREL");
        for b in [0x4000_C000u32, 0x4000_C000 + 0xD54, 0x4000_C000 + 0x1AA8] {
            assert!(p.peripherals.iter().any(|s| s.start == b), "N657 SRAMCAN window @{b:#x}");
        }
        // FDCAN2 must take the programmable (SIDFC/XIDFC) map, not G4 compact:
        // XIDFC @0x88 is a plain store there, HPMS (read-only) on compact.
        p.write(&sys, 0x4000_A400 + 0x88, 4, 0x1234_5678);
        assert_eq!(p.read(&sys, 0x4000_A400 + 0x88, 4), 0x1234_5678, "N657 FDCAN2 XIDFC store (programmable variant)");
        p.write(&sys, 0x4000_C000 + 0x1AA8 + 0x10, 4, 0xDEAD_BEEF);
        assert_eq!(p.read(&sys, 0x4000_C000 + 0x1AA8 + 0x10, 4), 0xDEAD_BEEF, "N657 FDCAN3 RAM round-trip");
    }

    #[test]
    fn lawloop_h7_fdcan2_programmable() {
        let sys = crate::system::test_dummy_system();
        let mut p = from_svd_file(include_str!("../../../site/vendor/stm32h743.svd"));
        // H7 SRAMCAN @0x4000AC00 stride 0x1400 (CMSIS stm32h743xx.h); FDCAN2
        // takes the programmable map like FDCAN1.
        assert!(p.peripherals.iter().any(|s| s.start == 0x4000_AC00 + 0x1400), "H7 FDCAN2 RAM window");
        p.write(&sys, 0x4000_A400 + 0x88, 4, 0x1234_5678);
        assert_eq!(p.read(&sys, 0x4000_A400 + 0x88, 4), 0x1234_5678, "H7 FDCAN2 XIDFC store");
    }

    #[test]
    fn lawloop_u575_fdcan1_ram_window() {
        let sys = crate::system::test_dummy_system();
        let mut p = from_svd_file(include_str!("../../../site/vendor/stm32u575.svd"));
        // U5 SVD FDCAN1_RAM @0x4000AC00 (CMSIS SRAMCAN_BASE); compact node.
        p.write(&sys, 0x4000_AC00 + 0x10, 4, 0xDEAD_BEEF);
        assert_eq!(p.read(&sys, 0x4000_AC00 + 0x10, 4), 0xDEAD_BEEF, "U575 FDCAN1 RAM round-trip");
    }

    #[test]
    fn lawloop_ramcfg_u5_keys_sticky_erase() {
        use std::sync::atomic::Ordering;
        crate::system::set_cpu_context(true, false);
        crate::system::set_current_secure(true);
        let sys = crate::system::test_dummy_system();
        let mut p = from_svd_file(include_str!("../../../site/vendor/stm32u575.svd"));
        let b = 0x4002_6000u32; // RAMCFG (U575 SVD, IRQ5)
        // M2CR storage incl. WSC[18:16] + ECCE set (free per SVD field text).
        p.write(&sys, b + 0x40, 4, 0x0001_0001);
        assert_eq!(p.read(&sys, b + 0x40, 4), 0x0001_0001, "M2CR store");
        // ECCE clear without ECC key sequence is ignored (SVD MxCR ECCE text).
        p.write(&sys, b + 0x40, 4, 0x0001_0000);
        assert_eq!(p.read(&sys, b + 0x40, 4), 0x0001_0001, "ECCE clear gated by ECCKEYR AE/75");
        p.write(&sys, b + 0x64, 4, 0xAE); // M2ECCKEYR key1
        p.write(&sys, b + 0x64, 4, 0x75); // key2
        assert_eq!(p.read(&sys, b + 0x64, 4), 0, "ECCKEYR write-only");
        p.write(&sys, b + 0x40, 4, 0x0001_0000);
        assert_eq!(p.read(&sys, b + 0x40, 4) & 1, 0, "ECCE clears after key sequence");
        // SRAMER set without erase keys ignored; CA/53 unlocks; busy window.
        p.write(&sys, b + 0x40, 4, 0x0001_0100);
        assert_eq!(p.read(&sys, b + 0x40, 4) & 0x100, 0, "SRAMER gated by ERKEYR CA/53");
        p.write(&sys, b + 0x68, 4, 0xCA); // M2ERKEYR
        p.write(&sys, b + 0x68, 4, 0x53);
        p.write(&sys, b + 0x40, 4, 0x0001_0100);
        assert_eq!(p.read(&sys, b + 0x48, 4) & 0x100, 0x100, "M2ISR.SRAMBUSY during erase");
        crate::system::INSTRUCTION_COUNT.fetch_add(2_000, Ordering::Relaxed);
        assert_eq!(p.read(&sys, b + 0x48, 4) & 0x100, 0, "SRAMBUSY clears after erase");
        assert_eq!(p.read(&sys, b + 0x40, 4) & 0x100, 0, "SRAMER self-clears (SVD MxCR text)");
        // M2WPR1 sticky-OR (cleared only by global RAMCFG reset, SVD text).
        p.write(&sys, b + 0x58, 4, 0xF0F0_F0F0);
        p.write(&sys, b + 0x58, 4, 0x0F0F_0F0F);
        assert_eq!(p.read(&sys, b + 0x58, 4), 0xFFFF_FFFF, "M2WPR1 sticky set");
    }

    #[test]
    fn lawloop_ramcfg_n6_resets_and_erase() {
        crate::system::set_cpu_context(true, false);
        crate::system::set_current_secure(true);
        let sys = crate::system::test_dummy_system();
        let mut p = from_svd_file(include_str!("../../../site/vendor/stm32n657.svd"));
        let b = 0x4202_3000u32; // RAMCFG (N657 SVD)
        // RM0486 §10.6.4: AXISRAM2CR reset 0, AXISRAM3-6CR reset 0x00100000
        // (SRAMSD=1 shutdown) — SVD resetValue 0 for all is superseded by RM.
        assert_eq!(p.read(&sys, b + 0x80, 4), 0, "AXISRAM2CR reset (RM0486 §10.6.4)");
        assert_eq!(p.read(&sys, b + 0x100, 4), 0x0010_0000, "AXISRAM3CR reset SRAMSD=1 (RM0486 §10.6.4)");
        assert_eq!(p.read(&sys, b + 0x280, 4), 0x0010_0000, "AXISRAM6CR reset SRAMSD=1");
        // AXISRAM1 erase gate (§10.6.1/§10.6.3): CA/53 then SRAMER.
        p.write(&sys, b + 0x00, 4, 0x100);
        assert_eq!(p.read(&sys, b + 0x00, 4) & 0x100, 0, "AXISRAM1 SRAMER gated");
        p.write(&sys, b + 0x28, 4, 0xCA);
        p.write(&sys, b + 0x28, 4, 0x53);
        p.write(&sys, b + 0x00, 4, 0x100);
        assert_eq!(p.read(&sys, b + 0x08, 4) & 0x100, 0x100, "AXISRAM1ISR.SRAMBUSY during erase");
    }

    #[test]
    fn lawloop_rifsc_risaf_iac_n6() {
        crate::system::set_cpu_context(true, false);
        crate::system::set_current_secure(true);
        let sys = crate::system::test_dummy_system();
        let mut p = from_svd_file(include_str!("../../../site/vendor/stm32n657.svd"));
        // RIFSC @0x44024000 (RM0486 §6.4): PPSR/RIMC_CR resets, RLOCK, GLOCK.
        assert_eq!(p.read(&sys, 0x4402_4FB0, 4), 0xFFFF_FF7F, "RIFSC PPSR0 reset (SVD/RM §6.4.7)");
        assert_eq!(p.read(&sys, 0x4402_4C00, 4), 0x710, "RIFSC RIMC_CR reset (RM §6.4.5)");
        p.write(&sys, 0x4402_4FB0, 4, 0);
        assert_eq!(p.read(&sys, 0x4402_4FB0, 4), 0xFFFF_FF7F, "PPSR read-only");
        p.write(&sys, 0x4402_4010, 4, 0x5); // SECCFGR0
        assert_eq!(p.read(&sys, 0x4402_4010, 4), 0x5, "SECCFGR0 store");
        p.write(&sys, 0x4402_4050, 4, 0x1); // RCFGLOCKR0.RLOCK0
        p.write(&sys, 0x4402_4050, 4, 0);
        assert_eq!(p.read(&sys, 0x4402_4050, 4), 0x1, "RLOCK sticky until reset (RM §6.4.4)");
        p.write(&sys, 0x4402_4010, 4, 0xA);
        assert_eq!(p.read(&sys, 0x4402_4010, 4), 0xB, "RLOCK0 freezes SEC0 per-bit (RM §6.4.4)");
        p.write(&sys, 0x4402_4000, 4, 0x1); // RISC_CR.GLOCK
        p.write(&sys, 0x4402_4010, 4, 0);
        assert_eq!(p.read(&sys, 0x4402_4010, 4), 0xB, "GLOCK freezes RISC regs (RM §6.4.1)");
        // RIMC_ATTR0: MCID=7 write ignored (RM §6.4.6).
        p.write(&sys, 0x4402_4C10, 4, (7 << 4) | 0x100);
        assert_eq!(p.read(&sys, 0x4402_4C10, 4), 0x100, "MCID=7 ignored, MSEC stored");
        // RISAF @0x44026000 (RM0486 §7): ENDR reset 0xFFF, CR.GLOCK freeze.
        assert_eq!(p.read(&sys, 0x4402_6048, 4), 0xFFF, "RISAF REG1_ENDR reset (SVD)");
        p.write(&sys, 0x4402_6040, 4, 0x1); // REG1_CFGR.BREN
        assert_eq!(p.read(&sys, 0x4402_6040, 4), 0x1, "RISAF CFGR store");
        p.write(&sys, 0x4402_6000, 4, 0x1); // CR.GLOCK
        p.write(&sys, 0x4402_6040, 4, 0);
        assert_eq!(p.read(&sys, 0x4402_6040, 4), 0x1, "RISAF GLOCK freezes config");
        p.write(&sys, 0x4402_6000, 4, 0);
        assert_eq!(p.read(&sys, 0x4402_6000, 4), 0x1, "RISAF GLOCK sticky until reset");
        // IAC @0x44025000 (RM0486 §8.6): IISR resets read-only, IER store.
        assert_eq!(p.read(&sys, 0x4402_536C, 4), 0xFFFF_FF7F, "IAC IISR0 reset (RM §8.6.4)");
        p.write(&sys, 0x4402_5000, 4, 0xDEAD_BEEF); // IER0
        assert_eq!(p.read(&sys, 0x4402_5000, 4), 0xDEAD_BEEF, "IAC IER0 store");
        p.write(&sys, 0x4402_5080, 4, 0xFFFF_FFFF); // ISR0 write attempt
        assert_eq!(p.read(&sys, 0x4402_5080, 4), 0, "IAC ISR read-only status");
    }
}

#[cfg(test)]
mod f0prove2_tests {
    use super::*;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    const F0X0: &str = include_str!("../../../site/vendor/stm32f0x0.svd");
    const F0X2: &str = include_str!("../../../site/vendor/stm32f0x2.svd");
    const G071: &str = include_str!("../../../site/vendor/stm32g071.svd");
    const WB09: &str = include_str!("../../../site/vendor/stm32wb09.svd");
    const WB05: &str = include_str!("../../../site/vendor/stm32wb05.svd");

    // Wave-2 functional proofs (2026-12-15, .pw-scratch/f0prove2/):
    // chip-specific datapaths driven through EACH chip's own SVD map
    // (F042/F072 share the f0x2 map). Test-only, no runtime change.

    // CRC32 vector through each map ("1234" word -> 0xA695C4AA,
    // canonical crc.rs pin; F0/G071 CRC @0x40023000, WB0 @0x48200000).
    #[test]
    fn f0_wb0_crc_vector_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, base, what) in [
            (F0X0, 0x4002_3000u32, "F030"),
            (F0X2, 0x4002_3000, "F042/F072"),
            (G071, 0x4002_3000, "G071"),
            (WB09, 0x4820_0000, "WB09"),
            (WB05, 0x4820_0000, "WB05"),
        ] {
            let p = from_svd_file(svd);
            p.write(&sys, base, 4, 0x3132_3334);
            assert_eq!(p.read(&sys, base, 4), 0xA695_C4AA,
                "{what} CRC32 vector through map");
        }
    }

    // FLASH ACR write/readback at the F0/G0 seat (0x40022000,
    // LATENCY=5 + PRFTEN|ICEN|DCEN = 0x705; F756 ACR precedent).
    #[test]
    fn f0_g071_flash_acr_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [(F0X0, "F030"), (F0X2, "F042/F072"), (G071, "G071")] {
            let p = from_svd_file(svd);
            p.write(&sys, 0x4002_2000, 4, 0x705);
            assert_eq!(p.read(&sys, 0x4002_2000, 4) & 0x705, 0x705,
                "{what} FLASH ACR readback through map");
        }
    }

    // WB05 FLASH_CTRL functional WRITE through the WB05 map (the
    // WB09 guest proof does not transfer): ADDRESS/DATA0/COMMAND
    // queues the program word at the WB05 NVM base, CMDSTART shows
    // busy, the JS-confirm channel completes with CMDDONE.
    #[test]
    fn wb05_flash_ctrl_write_through_map() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(WB05);
        let base = 0x4000_1000u32; // FLASH_CTRL (stm32wb05.svd)
        p.write(&sys, base + 0x10, 4, 0xF); // IRQRAW w1c clear flags
        p.write(&sys, base + 0x18, 4, 0x40 >> 2); // ADDRESS: byte +0x40
        p.write(&sys, base + 0x40, 4, 0x0BAD_F00D); // DATA0
        p.write(&sys, base, 4, 0x33); // COMMAND WRITE
        assert_eq!(
            crate::system::take_flash_program(),
            Some((0x1004_0040, [0x0BAD_F00D, 0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF], 1)),
            "WB05 FLASH_CTRL WRITE queues through map");
        assert_ne!(p.read(&sys, base + 0x10, 4) & (1 << 1), 0,
            "WB05 FLASH_CTRL CMDSTART set while busy");
        p.flash_program_applied();
        assert_ne!(p.read(&sys, base + 0x10, 4) & 1, 0,
            "WB05 FLASH_CTRL CMDDONE after confirm");
    }

    // GPIO MODER/BSRR/BRR/ODR + watchdog CR/PR/RLR readbacks through
    // each map (H742/H750 functional-readbacks precedent).
    #[test]
    fn f0_g071_wb0_gpio_watchdog_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, gpio, wwdg, what) in [
            (F0X0, 0x4800_0000u32, Some(0x4000_2C00u32), "F030"),
            (F0X2, 0x4800_0000, Some(0x4000_2C00), "F042/F072"),
            (G071, 0x5000_0000, Some(0x4000_2C00), "G071"),
            (WB09, 0x4800_0000, None, "WB09"),
            (WB05, 0x4800_0000, None, "WB05"),
        ] {
            let p = from_svd_file(svd);
            p.write(&sys, gpio, 4, 0x4); // MODER: PA1 = output (01)
            assert_eq!(p.read(&sys, gpio, 4) & 0xC, 0x4,
                "{what} GPIOA MODER PA1 output readback");
            p.write(&sys, gpio + 0x18, 4, 0x2); // BSRR: PA1 set
            assert_eq!(p.read(&sys, gpio + 0x14, 4) & 0x2, 0x2,
                "{what} GPIOA ODR PA1 set via BSRR");
            p.write(&sys, gpio + 0x28, 4, 0x2); // BRR: PA1 clear
            assert_eq!(p.read(&sys, gpio + 0x14, 4) & 0x2, 0,
                "{what} GPIOA BRR clears ODR PA1");
            // IWDG: PR/RLR stores (all six maps carry IWDG @0x40003000;
            // KR=0x5555 unlock gates both, silicon law).
            p.write(&sys, 0x4000_3000, 4, 0x5555); // KR unlock
            p.write(&sys, 0x4000_3004, 4, 5); // PR
            assert_eq!(p.read(&sys, 0x4000_3004, 4) & 0x7, 5,
                "{what} IWDG PR readback");
            p.write(&sys, 0x4000_3008, 4, 0x2AB); // RLR
            assert_eq!(p.read(&sys, 0x4000_3008, 4) & 0xFFF, 0x2AB,
                "{what} IWDG RLR readback");
            if let Some(w) = wwdg {
                p.write(&sys, w, 4, 0xFF); // CR
                assert_eq!(p.read(&sys, w, 4) & 0xFF, 0xFF,
                    "{what} WWDG CR readback");
            }
        }
    }

    // EXTI IMR/RTSR readbacks on the F0 canonical seats
    // (EXTI @0x40010400: IMR@0x00, RTSR@0x08).
    #[test]
    fn f0_exti_imr_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [(F0X0, "F030"), (F0X2, "F042/F072")] {
            let p = from_svd_file(svd);
            p.write(&sys, 0x4001_0400, 4, 1 << 5); // IMR line5
            assert_eq!(p.read(&sys, 0x4001_0400, 4) & (1 << 5), 1 << 5,
                "{what} EXTI IMR readback");
            p.write(&sys, 0x4001_0408, 4, 1 << 5); // RTSR line5
            assert_eq!(p.read(&sys, 0x4001_0408, 4) & (1 << 5), 1 << 5,
                "{what} EXTI RTSR readback");
        }
    }

    // TIM PSC/ARR/CNT + counter advance under CEN through each map.
    #[test]
    fn f0_g071_wb0_tim_counter_through_maps() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        for (svd, tim, what) in [
            (F0X0, 0x4000_0400u32, "F030 TIM3"),
            (F0X2, 0x4000_0000, "F042/F072 TIM2"),
            (G071, 0x4000_0400, "G071 TIM3"),
            (WB09, 0x4000_2000, "WB09 TIM2"),
            (WB05, 0x4000_2000, "WB05 TIM2"),
        ] {
            let p = from_svd_file(svd);
            p.write(&sys, tim + 0x28, 4, 7); // PSC
            assert_eq!(p.read(&sys, tim + 0x28, 4) & 0xFFFF, 7,
                "{what} PSC readback");
            p.write(&sys, tim + 0x2C, 4, 0xFFFF); // ARR
            assert_eq!(p.read(&sys, tim + 0x2C, 4), 0xFFFF,
                "{what} ARR readback");
            p.write(&sys, tim + 0x24, 4, 0); // CNT = 0
            p.write(&sys, tim + 0x28, 4, 0); // PSC = 0
            p.write(&sys, tim, 4, 1); // CR1 CEN
            let count_base = crate::system::INSTRUCTION_COUNT
                .load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(10_000, Ordering::Relaxed);
            {
                let slot = p.peripherals.iter().find(|s| s.start == tim)
                    .unwrap_or_else(|| panic!("{what} TIM slot must claim at {tim:#x}"));
                let mut b = slot.peripheral.borrow_mut();
                b.tick(&sys);
            }
            let cnt = p.read(&sys, tim + 0x24, 4);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            assert!(cnt > 0, "{what} CNT advances under CEN (got {cnt})");
        }
    }

    // RTC backup-register storage through the F0/WB0 maps
    // (BKP0R@0x50, BKP1R@0x54 — canonical rtc.rs seats, SVD-accurate
    // on stm32f0x0/f0x2/wb05/wb09).
    #[test]
    fn f0_wb0_rtc_bkpr_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, base, what) in [
            (F0X0, 0x4000_2800u32, "F030"),
            (F0X2, 0x4000_2800, "F042/F072"),
            (WB09, 0x4000_4000, "WB09"),
            (WB05, 0x4000_4000, "WB05"),
        ] {
            let p = from_svd_file(svd);
            p.write(&sys, base + 0x50, 4, 0xDEAD_BEEF); // BKP0R
            assert_eq!(p.read(&sys, base + 0x50, 4), 0xDEAD_BEEF,
                "{what} RTC BKP0R storage through map");
            p.write(&sys, base + 0x54, 4, 0x1234_5678); // BKP1R
            assert_eq!(p.read(&sys, base + 0x54, 4), 0x1234_5678,
                "{what} RTC BKP1R storage through map");
        }
    }

    // DMA1 CH1 MEM2MEM staging + TC pend on the G071 map (IRQ9):
    // F1 channel seats CCR1@0x08 CNDTR1@0x0C CPAR1@0x10 CMAR1@0x14
    // (F030-pin pattern on the f0x0 map). WB09/WB05 ride the same
    // shape on their shared IRQ17 — see wb0_dma_mem2mem_through_maps
    // below (the seat-parse gap that panicked at EN is fixed).
    #[test]
    fn g071_dma_mem2mem_through_map() {
        let sys = crate::system::test_dummy_system();
        for (svd, base, tc_irq, what) in [(G071, 0x4002_0000u32, 9, "G071 DMA1")] {
            let p = from_svd_file(svd);
            sys.p.nvic.borrow_mut().clear_pending(tc_irq);
            p.write(&sys, base + 0x10, 4, 0x2000_0100); // CPAR1
            p.write(&sys, base + 0x14, 4, 0x2000_0200); // CMAR1
            p.write(&sys, base + 0x0C, 4, 16); // CNDTR1
            let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | (1 << 1) | 1;
            p.write(&sys, base + 0x08, 4, ccr); // CCR1 EN|TCIE|MEM2MEM
            let _t = sys.take_pending_dma_transfer(0)
                .unwrap_or_else(|| panic!("{what} CH1 staged at EN"));
            sys.mark_dma_completed(0, true);
            assert!(sys.p.nvic.borrow().irq_pending(tc_irq),
                "{what} CH1 TC pends IRQ{tc_irq}");
            sys.p.nvic.borrow_mut().clear_pending(tc_irq);
        }
    }

    // ADC conversion through the F0/G071 new-layout maps: CHSELR
    // select, CR ADEN+ADSTART, EOC in ISR, DR reads the driven
    // sample (adc.rs new_family_seats pattern through the SVD map).
    #[test]
    fn f0_g071_adc_conversion_through_maps() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [(F0X0, "F030"), (F0X2, "F042/F072"), (G071, "G071")] {
            let p = from_svd_file(svd);
            let base = 0x4001_2400u32; // ADC (new layout)
            crate::system::adc_set_override("ADC", 0, 0x5A5);
            p.write(&sys, base + 0x28, 4, 1 << 5); // CHSELR CH5
            p.write(&sys, base + 0x08, 4, 1 | (1 << 2)); // CR ADEN|ADSTART
            let count_base = crate::system::INSTRUCTION_COUNT
                .load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(1_000, Ordering::Relaxed);
            let _ = p.read(&sys, base + 0x08, 4); // CR read drives conversion
            let eoc = p.read(&sys, base, 4) & (1 << 2);
            let dr = p.read(&sys, base + 0x40, 4); // DR
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            crate::system::adc_clear_override("ADC", 0);
            assert_ne!(eoc, 0, "{what} ADC EOC after ADSTART");
            assert_eq!(dr, 0x5A5, "{what} ADC DR driven sample");
        }
    }

    // WB0 ADC wb0-layout conversion on BOTH WB0 maps (wb09 pin
    // exists; wb05 replicates here): CTRL ON+START_CONV, EOC in
    // IRQ_STATUS, DS_DATAOUT drains.
    #[test]
    fn wb0_adc_conversion_both_maps() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [(WB09, "WB09"), (WB05, "WB05")] {
            let p = from_svd_file(svd);
            let base = 0x4100_6000u32; // ADC (wb0 layout)
            p.write(&sys, base + 0x08, 4, 0x3); // CTRL ADC_ON_OFF|START_CONV
            let count_base = crate::system::INSTRUCTION_COUNT
                .load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(1_000_000, Ordering::Relaxed);
            for _ in 0..4 {
                let slot = p.peripherals.iter().find(|s| s.start == base)
                    .unwrap_or_else(|| panic!("{what} ADC slot must claim"));
                let mut b = slot.peripheral.borrow_mut();
                b.tick(&sys);
            }
            let eoc = p.read(&sys, base + 0x4C, 4) & 1; // IRQ_STATUS EOC
            let _dout = p.read(&sys, base + 0x44, 4); // DS_DATAOUT drain
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            assert_eq!(eoc, 1, "{what} WB0 ADC EOC after conversion");
        }
    }

    // I2C1 CR1 (PE) + SPI CR1 (MSTR|SPE)/CR2 (SSOE) readbacks
    // through each map (F756 ACR / G431 CFG1 readback precedent).
    #[test]
    fn f0_g071_wb0_i2c_spi_cr_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, i2c, spi, what) in [
            (F0X0, 0x4000_5400u32, 0x4001_3000u32, "F030"),
            (F0X2, 0x4000_5400, 0x4001_3000, "F042/F072"),
            (G071, 0x4000_5400, 0x4001_3000, "G071"),
            (WB09, 0x4100_0000, 0x4100_7000, "WB09"),
            (WB05, 0x4100_0000, 0x4100_7000, "WB05"),
        ] {
            let p = from_svd_file(svd);
            p.write(&sys, i2c, 4, 1); // I2C CR1 PE
            assert_eq!(p.read(&sys, i2c, 4) & 1, 1,
                "{what} I2C1 CR1 PE readback");
            p.write(&sys, spi, 4, 0x44); // SPI CR1 MSTR|SPE
            assert_eq!(p.read(&sys, spi, 4) & 0x44, 0x44,
                "{what} SPI CR1 readback");
            p.write(&sys, spi + 4, 4, 1 << 2); // SPI CR2 SSOE
            assert_eq!(p.read(&sys, spi + 4, 4) & (1 << 2), 1 << 2,
                "{what} SPI CR2 readback");
        }
    }

    // WB0 RNG/TRNG entropy datapath on both maps: seeded host word
    // drains to VAL with SECS clear (h742_h750_rng pattern).
    #[test]
    fn wb0_rng_entropy_through_maps() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [(WB09, "WB09 TRNG"), (WB05, "WB05 RNG")] {
            let p = from_svd_file(svd);
            rng::rng_clear_entropy();
            rng::rng_seed_entropy(&[0xCAFE_F00D]);
            p.write(&sys, 0x4860_0000, 4, 1 << 2); // CR RNGEN
            crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
            {
                let slot = p.peripherals.iter().find(|s| s.start == 0x4860_0000)
                    .unwrap_or_else(|| panic!("{what} slot must claim at 0x48600000"));
                let mut b = slot.peripheral.borrow_mut();
                let r = b.as_any_mut().downcast_mut::<rng::Rng>()
                    .unwrap_or_else(|| panic!("{what} slot is an Rng"));
                r.tick(&sys);
            }
            assert_eq!(p.read(&sys, 0x4860_0008, 4), 0xCAFE_F00D,
                "{what} VAL drains seeded entropy through map");
            assert_eq!(p.read(&sys, 0x4860_0004, 4) & (1 << 2), 0,
                "{what} SR SECS clear on entropy");
            rng::rng_clear_entropy();
        }
    }

    // WB0 DMA MEM2MEM through both WB0 maps: the single SVD vector
    // DMA=17 (one interrupt entry, 8 channels — stm32wb09.svd /
    // stm32wb05.svd DMA @0x48700000) seats EVERY channel; CH1 EN
    // stages a MemCopy descriptor (the exact src/dst/size the core
    // drain copies) and TC pends IRQ17, never an F4-formula seat.
    // Fail-pre: no seat table parsed -> stream_irq panicked at EN.
    #[test]
    fn wb0_dma_mem2mem_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [(WB09, "WB09"), (WB05, "WB05")] {
            let p = from_svd_file(svd);
            let base = 0x4870_0000u32; // DMA (wb09/wb05.svd)
            {
                let s = p.peripherals.iter().find(|s| s.start == base)
                    .unwrap_or_else(|| panic!("{what} DMA slot must claim at {base:#x}"));
                let mut b = s.peripheral.borrow_mut();
                let d = b.as_any_mut().downcast_mut::<dma::Dma>()
                    .unwrap_or_else(|| panic!("{what} DMA slot is a Dma"));
                assert!(d.f1_layout(), "{what} DMA takes the F1 channel flip");
                assert_eq!(d.f1_seats(), Some([17; 8]),
                    "{what} single DMA=17 vector seats all 8 channels");
            }
            sys.p.nvic.borrow_mut().clear_pending(17);
            sys.p.nvic.borrow_mut().clear_pending(11);
            p.write(&sys, base + 0x10, 4, 0x2000_0100); // CPAR1
            p.write(&sys, base + 0x14, 4, 0x2000_0200); // CMAR1
            p.write(&sys, base + 0x0C, 4, 16); // CNDTR1
            let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | (1 << 1) | 1;
            p.write(&sys, base + 0x08, 4, ccr); // CCR1 EN|TCIE|MEM2MEM|MINC|32b
            let t = sys.take_pending_dma_transfer(0)
                .unwrap_or_else(|| panic!("{what} CH1 staged at EN"));
            assert_eq!(t.direction, crate::system::DmaDir::MemCopy,
                "{what} CH1 MEM2MEM staged");
            assert_eq!((t.dma_name.as_str(), t.stream_idx), ("DMA", 0),
                "{what} CH1 global slot 0");
            assert_eq!((t.src, t.dst, t.size, t.p_size), (0x2000_0100, 0x2000_0200, 64, 4),
                "{what} CH1 descriptor staged (16x32-bit src->dst)");
            sys.mark_dma_completed(0, true);
            assert!(sys.p.nvic.borrow().irq_pending(17),
                "{what} CH1 TC pends shared IRQ17");
            assert!(!sys.p.nvic.borrow().irq_pending(11),
                "{what} CH1 never pends F4-formula IRQ11");
            assert_eq!(p.read(&sys, base, 4) & 0xF, 0x7,
                "{what} ISR ch1 = GIF|TCIF|HTIF at TC");
            sys.p.nvic.borrow_mut().clear_pending(17);
        }
    }
}

// Wave-2 yellow-proof pins (2026-12-15): chip-specific functional
// proofs for the F767ZI/F756ZG/F765II/F769II columns, driven through
// EACH chip's own SVD map (H7-lane pattern,
// `h742_h750_functional_readbacks`). All four maps share the F746-class
// bases; the discriminators are silicon presence (CAN3 on
// F767/F765/F769, absent on F756) — JPEG/DFSDM/SDMMC2 rows are NOT
// claimed from these pins (their datapaths need guest-memory services
// unreachable from a Peripherals-level pin; slot claims stay as the
// census pins recorded them).
#[cfg(test)]
mod f7prove2_tests {
    use super::*;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    // (svd, label, has_can3_silicon)
    const MAPS: [(&str, &str, bool); 4] = [
        (include_str!("../../../site/vendor/stm32f767.svd"), "F767", true),
        (include_str!("../../../site/vendor/stm32f756.svd"), "F756", false),
        (include_str!("../../../site/vendor/stm32f765.svd"), "F765", true),
        (include_str!("../../../site/vendor/stm32f769.svd"), "F769", true),
    ];

    fn tick_slot(p: &Peripherals, sys: &crate::system::System, base: u32, what: &str) {
        let slot = p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"));
        let mut b = slot.peripheral.borrow_mut();
        b.tick(sys);
    }

    // Register-level functional readbacks through each map: FLASH
    // ACR + KEYR unlock (LOCK clears), LTDC SSCR, GPIO MODER/ODR,
    // EXTI IMR, WWDG CR, and the CRC32 vector. The I2C1/SPI1 CR
    // stores at the end are storage-only seat evidence and are NOT
    // grounds for upgrading the I2C/SPI rows (no transfer exercised).
    #[test]
    fn f7_functional_readbacks() {
        let sys = crate::system::test_dummy_system();
        for (svd, what, _) in &MAPS {
            let p = from_svd_file(svd);
            // FLASH @0x40023C00: ACR write/readback, KEYR unlock clears CR LOCK.
            p.write(&sys, 0x4002_3C00, 4, 0x705);
            assert_eq!(p.read(&sys, 0x4002_3C00, 4) & 0x705, 0x705,
                "{what} FLASH ACR readback");
            assert_ne!(p.read(&sys, 0x4002_3C10, 4) & (1 << 31), 0,
                "{what} FLASH CR LOCK (bit31) set at reset");
            p.write(&sys, 0x4002_3C04, 4, 0x4567_0123); // KEYR key1
            p.write(&sys, 0x4002_3C04, 4, 0xCDEF_89AB); // KEYR key2
            assert_eq!(p.read(&sys, 0x4002_3C10, 4) & (1 << 31), 0,
                "{what} FLASH KEYR unlock clears LOCK");
            // LTDC SSCR readback.
            p.write(&sys, 0x4001_6808, 4, 0x0007_0007);
            assert_eq!(p.read(&sys, 0x4001_6808, 4), 0x0007_0007,
                "{what} LTDC SSCR readback");
            // GPIOB MODER/ODR (PB0) readbacks.
            p.write(&sys, 0x4002_0400, 4, 1);
            assert_eq!(p.read(&sys, 0x4002_0400, 4) & 3, 1,
                "{what} GPIOB MODER readback");
            p.write(&sys, 0x4002_0414, 4, 1);
            assert_eq!(p.read(&sys, 0x4002_0414, 4) & 1, 1,
                "{what} GPIOB ODR readback");
            // EXTI IMR (F4/F7 layout) readback.
            p.write(&sys, 0x4001_3C00, 4, 1 << 5);
            assert_eq!(p.read(&sys, 0x4001_3C00, 4) & (1 << 5), 1 << 5,
                "{what} EXTI IMR readback");
            // WWDG CR readback.
            p.write(&sys, 0x4000_2C00, 4, 0xFF);
            assert_eq!(p.read(&sys, 0x4000_2C00, 4) & 0xFF, 0xFF,
                "{what} WWDG CR readback");
            // CRC functional vector through the map (canonical crc.rs pin).
            p.write(&sys, 0x4002_3000, 4, 0x3132_3334);
            assert_eq!(p.read(&sys, 0x4002_3000, 4), 0xA695_C4AA,
                "{what} CRC32 of 0x31323334 through map");
            // Storage-only seat evidence (rows held — see header).
            p.write(&sys, 0x4000_5400, 4, 1); // I2C1 CR1 PE
            assert_eq!(p.read(&sys, 0x4000_5400, 4) & 1, 1,
                "{what} I2C1 CR1 PE storage");
            p.write(&sys, 0x4001_3000, 4, 0x44); // SPI1 CR1 MSTR|SPE
            assert_eq!(p.read(&sys, 0x4001_3000, 4) & 0x44, 0x44,
                "{what} SPI1 CR1 storage");
        }
    }

    // RNG entropy datapath through each map: seeded pool word drains
    // into DR on tick with SECS clear (rng.rs pin pattern mirrored by
    // `h742_h750_rng_entropy_through_map`; single-threaded suite
    // convention — the entropy pool is process-global).
    #[test]
    fn f7_rng_entropy_through_map() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        for (svd, what, _) in &MAPS {
            let p = from_svd_file(svd);
            rng::rng_clear_entropy();
            rng::rng_seed_entropy(&[0xCAFE_F00D]);
            p.write(&sys, 0x5006_0800, 4, 1 << 2); // RNG CR: RNGEN
            crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
            {
                let slot = p.peripherals.iter().find(|s| s.start == 0x5006_0800)
                    .unwrap_or_else(|| panic!("{what} RNG slot must claim at 0x50060800"));
                let mut b = slot.peripheral.borrow_mut();
                let r = b.as_any_mut().downcast_mut::<rng::Rng>()
                    .unwrap_or_else(|| panic!("{what} RNG slot is an Rng"));
                r.tick(&sys);
            }
            assert_eq!(p.read(&sys, 0x5006_0800 + 8, 4), 0xCAFE_F00D,
                "{what} RNG DR drains seeded entropy through map");
            assert_eq!(p.read(&sys, 0x5006_0800 + 4, 4) & (1 << 2), 0,
                "{what} RNG SECS clear on entropy");
            rng::rng_clear_entropy();
        }
    }

    // CRYP AES-128 ECB vector (openssl-verified; canonical arm of
    // cryp.rs) and HASH SHA-256("abcd") HR0, both driven through each
    // map at the F7 SVD bases @0x50060000/0x50060400 (the
    // `h750_cryp_hash_vectors_through_map` pattern).
    #[test]
    fn f7_cryp_hash_vectors_through_map() {
        let sys = crate::system::test_dummy_system();
        let key = [0x2b7e1516u32, 0x28aed2a6, 0xabf71588, 0x09cf4f3c];
        let pt = [0x6bc1bee2u32, 0x2e409f96, 0xe93d7e11, 0x739172a4];
        let ct = [0x6ce7e133u32, 0xbe1a23da, 0xff495b40, 0x88ecd4d0];
        for (svd, what, _) in &MAPS {
            let p = from_svd_file(svd);
            for (i, &k) in key.iter().enumerate() {
                p.write(&sys, 0x5006_0000 + 0x20 + 4 * i as u32, 4, k); // KEYR0..3 canonical
            }
            p.write(&sys, 0x5006_0000, 4, 0x8000); // CR: CRYPEN, AES ECB encrypt
            for &w in &pt {
                p.write(&sys, 0x5006_0000 + 0x08, 4, w); // DIN
            }
            for (i, &want) in ct.iter().enumerate() {
                assert_eq!(p.read(&sys, 0x5006_0000 + 0x0C, 4), want,
                    "{what} CRYP DOUT{i} ECB vector through map");
            }
            // HASH: INIT, ALGO=SHA-256 (bits 19:18 = 10), DIN "abcd" BE, DCAL.
            p.write(&sys, 0x5006_0400, 4, 1);
            p.write(&sys, 0x5006_0400, 4, 1 << 18);
            p.write(&sys, 0x5006_0400 + 4, 4, 0x6162_6364); // DIN
            p.write(&sys, 0x5006_0400 + 8, 4, 0x100); // DCAL
            assert_eq!(p.read(&sys, 0x5006_0400 + 0x310, 4), 0x88D4_266F,
                "{what} HASH SHA-256(abcd) HR0 through map");
        }
    }

    // USB OTG FS seat functional smoke through each map (mirrors
    // `h742_h750_otg2_fs_seat_smoke` at the F7 FS core @0x50000000):
    // harness enumeration, SETUP GRXSTSP + FIFO0 pops, EP1 IN
    // roundtrip via the DFIFO1 page.
    #[test]
    fn f7_usb_otg_fs_through_map() {
        let sys = crate::system::test_dummy_system();
        for (svd, what, _) in &MAPS {
            let p = from_svd_file(svd);
            assert!(p.peripherals.iter().any(|s| s.start == 0x5000_0000),
                "{what} OTG_FS slot must claim at 0x50000000");
            assert_ne!(p.read(&sys, 0x5000_0900, 4) & (1 << 15), 0,
                "{what} OTG_FS DIEPCTL0 USBACTEP at reset");
            p.usb_reset(&sys);
            p.usb_enumerated(&sys);
            p.usb_inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x12, 0x00]);
            assert_eq!(p.read(&sys, 0x5000_0020, 4), (6 << 17) | (8 << 4),
                "{what} OTG_FS GRXSTSP SETUP word");
            assert_eq!(p.read(&sys, 0x5000_1000, 4), 0x0100_0680,
                "{what} OTG_FS FIFO0 SETUP word0");
            assert_eq!(p.read(&sys, 0x5000_1000, 4), 0x0012_0000,
                "{what} OTG_FS FIFO0 SETUP word1");
            p.write(&sys, 0x5000_0930, 4, 4); // DIEPTSIZ1 XFRSIZ=4
            p.write(&sys, 0x5000_2000, 4, 0x4443_4241); // DFIFO1 "ABCD"
            p.write(&sys, 0x5000_0920, 4, (1 << 31) | 64); // DIEPCTL1 EPENA|MPSIZ64
            assert_eq!(p.usb_take_in(1), b"ABCD".to_vec(),
                "{what} OTG_FS EP1 IN blob via DFIFO1 page");
        }
    }

    // DAC conversion datapath through each map (dac.rs TEN law): with
    // TEN1 set a DHR12R1 write only stages (DOR1 holds/drains 0);
    // SWTRIG1 then converts the staged sample into DOR1.
    #[test]
    fn f7_dac_swtrig_through_map() {
        let sys = crate::system::test_dummy_system();
        for (svd, what, _) in &MAPS {
            let p = from_svd_file(svd);
            let b = 0x4000_7400u32; // DAC
            p.write(&sys, b, 4, 1 | (1 << 2)); // CR: EN1 | TEN1 (dac.rs seat law)
            p.write(&sys, b + 0x08, 4, 0x222); // DHR12R1 stages under TEN
            assert_eq!(p.read(&sys, b + 0x2C, 4) & 0xFFF, 0,
                "{what} DAC DOR1 holds while TEN stages");
            p.write(&sys, b + 0x04, 4, 1); // SWTRIGR SWTRIG1
            assert_eq!(p.read(&sys, b + 0x2C, 4) & 0xFFF, 0x222,
                "{what} DAC SWTRIG converts staged DHR into DOR1");
        }
    }

    // Timer datapath through each map (tim.rs prescaler law): PSC=9
    // divides by 10, so 1000 instruction cycles advance CNT by 100
    // and the counter crossing CCR1=50 latches CC1IF.
    #[test]
    fn f7_tim_prescaled_count_compare_through_map() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        for (svd, what, _) in &MAPS {
            let p = from_svd_file(svd);
            let b = 0x4000_0400u32; // TIM3
            p.write(&sys, b + 0x28, 4, 9); // PSC (/10)
            p.write(&sys, b + 0x2C, 4, 0xFFFF); // ARR max: no wrap interference
            p.write(&sys, b + 0x34, 4, 50); // CCR1
            p.write(&sys, b, 4, 1); // CR1 CEN
            tick_slot(&p, &sys, b, what); // anchor under the new PSC
            p.write(&sys, b + 0x24, 4, 0); // CNT = 0
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(1000, Ordering::Relaxed);
            tick_slot(&p, &sys, b, what);
            let cnt = p.read(&sys, b + 0x24, 4);
            let sr = p.read(&sys, b + 0x10, 4);
            let psc = p.read(&sys, b + 0x28, 4);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            assert_eq!(psc & 0xFFFF, 9, "{what} TIM3 PSC readback");
            assert_eq!(cnt, 100, "{what} TIM3 CNT prescaled advance 1000/10");
            assert_ne!(sr & (1 << 1), 0, "{what} TIM3 CC1IF latched at CNT==CCR1");
        }
    }

    // ADC conversion through each map: channel-5 override sample
    // (the adc.rs pin voltage-injection mechanism) converts after
    // SWSTART, EOC latches in SR, DR carries the sample.
    #[test]
    fn f7_adc_conversion_through_map() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        for (svd, what, _) in &MAPS {
            let p = from_svd_file(svd);
            let b = 0x4001_2000u32; // ADC1
            crate::system::adc_set_override("ADC1", 5, 0x0ABC);
            p.write(&sys, b + 0x34, 4, 5); // SQR3: channel 5
            p.write(&sys, b + 0x08, 4, (1 << 30) | 1); // CR2 SWSTART|ADON
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(100_000, Ordering::Relaxed);
            for _ in 0..4 {
                tick_slot(&p, &sys, b, what);
            }
            let sr = p.read(&sys, b, 4);
            let dr = p.read(&sys, b + 0x4C, 4);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            crate::system::adc_clear_override("ADC1", 5);
            assert_ne!(sr & (1 << 1), 0, "{what} ADC1 EOC after SWSTART conversion");
            assert_eq!(dr, 0x0ABC, "{what} ADC1 DR carries channel-5 sample");
        }
    }

    // RTC calendar through each map: INIT-mode TR/DR programming with
    // DR readback, then 10 virtual seconds advance TR 12:30:50 ->
    // 12:31:00 at PRER=999.
    #[test]
    fn f7_rtc_calendar_through_map() {
        use std::sync::atomic::Ordering;
        let sys = crate::system::test_dummy_system();
        for (svd, what, _) in &MAPS {
            let p = from_svd_file(svd);
            let b = 0x4000_2800u32; // RTC
            p.write(&sys, b + 0x10, 4, 999); // PRER: 1000 ticks/sec
            p.write(&sys, b + 0x0C, 4, 1 << 7); // ISR INIT enter
            p.write(&sys, b, 4, 0x0012_3050); // TR 12:30:50
            p.write(&sys, b + 0x04, 4, 0x2601_8100); // DR (model-encoded date)
            p.write(&sys, b + 0x0C, 4, 0); // INIT exit
            assert_eq!(p.read(&sys, b + 0x04, 4), 0x2601_8100,
                "{what} RTC DR readback after INIT programming");
            assert_eq!(p.read(&sys, b, 4), 0x0012_3050,
                "{what} RTC TR holds programmed time at sync read");
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(10_000, Ordering::Relaxed);
            let tr = p.read(&sys, b, 4);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            assert_eq!(tr, 0x0012_3100,
                "{what} RTC TR advances 10s to 12:31:00");
        }
    }

    // bxCAN datapath through each map: pass-all filter accepts an
    // injected frame into CAN1 FIFO0 (id + data readback), internal
    // loopback TX completes (TME0) and self-delivers; CAN3 maps
    // additionally accept on CAN3's own 14-bank aperture. Mirrors the
    // can.rs loopback/filter pins at the F7 bases; the staged-TX
    // queue is process-global (single-threaded suite convention).
    #[test]
    fn f7_bxcan_rx_tx_through_map() {
        fn enable_rx(p: &Peripherals, sys: &crate::system::System, base: u32) {
            p.write(sys, base + 0x200, 4, (14 << 8) | 1); // FMR FINIT, CAN2SB=14
            p.write(sys, base + 0x204, 4, 0); // FM1R mask mode
            p.write(sys, base + 0x20C, 4, 0xFFFF_FFFF); // FS1R all 32-bit
            p.write(sys, base + 0x214, 4, 0); // FFA1R FIFO0
            p.write(sys, base + 0x240, 4, 0); // filter0 id = 0
            p.write(sys, base + 0x244, 4, 0); // filter0 mask = 0 (pass all)
            p.write(sys, base + 0x21C, 4, 1); // FA1R bank 0 active
            p.write(sys, base + 0x200, 4, 14 << 8); // leave FINIT
            p.write(sys, base + 0x014, 4, 0x7F); // IER
        }
        for (svd, what, has_can3) in &MAPS {
            let p = from_svd_file(svd);
            let sys = crate::system::test_system_with_peripherals(p);
            let can1 = 0x4000_6400u32;
            enable_rx(&sys.p, &sys, can1);
            can::can_inject(&sys, 0x2A5, 4, b"WAVE", false, false);
            assert_eq!(sys.p.read(&sys, can1 + 0x00C, 4) & 0x3, 1,
                "{what} CAN1 FMP0 after filter accept");
            assert_eq!((sys.p.read(&sys, can1 + 0x1B0, 4) >> 21) & 0x7FF, 0x2A5,
                "{what} CAN1 RX id readback");
            assert_eq!(sys.p.read(&sys, can1 + 0x1B8, 4), 0x4556_4157,
                "{what} CAN1 RX data 'WAVE' readback");
            sys.p.write(&sys, can1 + 0x00C, 4, 1 << 5); // RFOM0 release
            // Internal-loopback TX: stage in mailbox 0, arbitrate, complete.
            sys.p.write(&sys, can1 + 0x01C, 4, 1 << 30); // BTR LBKM
            sys.p.write(&sys, can1 + 0x184, 4, 8); // TDTR0 DLC=8
            sys.p.write(&sys, can1 + 0x188, 4, 0x4F4C_3746); // TDLR0 "F7OL"
            sys.p.write(&sys, can1 + 0x18C, 4, 0x2121_504F); // TDHR0 "OP!!"
            sys.p.write(&sys, can1 + 0x180, 4, (0x123 << 21) | 1); // TIR0 TXRQ
            can::arbitrate_bus(&sys);
            let tsr = sys.p.read(&sys, can1 + 0x008, 4);
            assert_ne!(tsr & (1 << 16), 0, "{what} CAN1 loopback TX completes (TME0)");
            assert_ne!(tsr & (1 << 8), 0, "{what} CAN1 TXOK0 set");
            assert_eq!(sys.p.read(&sys, can1 + 0x00C, 4) & 0x3, 1,
                "{what} CAN1 loopback self-delivery");
            assert_eq!((sys.p.read(&sys, can1 + 0x1B0, 4) >> 21) & 0x7FF, 0x123,
                "{what} CAN1 loopback RX id");
            if *has_can3 {
                let can3 = 0x4000_3400u32;
                enable_rx(&sys.p, &sys, can3);
                can::can_inject(&sys, 0x321, 2, b"C3", false, false);
                assert_eq!(sys.p.read(&sys, can3 + 0x00C, 4) & 0x3, 1,
                    "{what} CAN3 FMP0 after accept on own banks");
                assert_eq!((sys.p.read(&sys, can3 + 0x1B0, 4) >> 21) & 0x7FF, 0x321,
                    "{what} CAN3 RX id readback");
            }
        }
    }
}

#[cfg(test)]
mod m33prove2_tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }
    fn slot<'a>(p: &'a Peripherals, base: u32) -> Option<std::cell::RefMut<'a, Box<dyn Peripheral>>> {
        p.peripherals.iter().find(|s| s.start == base).map(|s| s.peripheral.borrow_mut())
    }

    // Wave-2 functional proofs for the U585AI/U575ZI/H563ZI/H573/L552ZE/
    // L562/N657X0 columns (2026-12-15): host-MMIO datapath exercises
    // through EACH chip's own SVD map (H7-lane pattern,
    // h742_h750_functional_readbacks). Pins run in Secure+Privileged
    // context (GTZC enforcement defaults: Peripherals::read/write are
    // the model dispatch path; the FlatMemory judge is exercised only
    // by the L562 DMA pin, which sets its context explicitly).
    // INSTRUCTION_COUNT bumps are restored at fn end (WB0-pin shape).

    #[test]
    fn m33_gpio_crc_tim_rtc_adc_dac_rng_lptim_ucpd_through_maps() {
        use std::sync::atomic::Ordering as Ord;
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        let sys = crate::system::test_dummy_system();
        let count_base = crate::system::INSTRUCTION_COUNT.load(Ord::Relaxed);
        // what, svd, gpioa, exti, crc, rtc, adc1, dac, rng, lptim1, ucpd, ltdc, i2c1, spi1
        #[allow(clippy::type_complexity)]
        let chips: [(&str, &'static str, u32, u32, u32, u32, u32, u32, u32, u32, u32, u32, u32, u32); 7] = [
            ("U575", include_str!("../../../site/vendor/stm32u575.svd"), 0x4202_0000, 0x4602_2000, 0x4002_3000, 0x4600_7800, 0x4202_8000, 0x4602_1800, 0x420C_0800, 0x4600_4400, 0x4000_DC00, 0, 0x4000_5400, 0x4001_3000),
            ("U585", include_str!("../../../site/vendor/stm32u585.svd"), 0x4202_0000, 0x4602_2000, 0x4002_3000, 0x4600_7800, 0x4202_8000, 0x4602_1800, 0x420C_0800, 0x4600_4400, 0x4000_DC00, 0, 0x4000_5400, 0x4001_3000),
            ("H563", include_str!("../../../site/vendor/stm32h563.svd"), 0x4202_0000, 0x4402_2000, 0x4002_3000, 0x4400_7800, 0x4202_8000, 0x4202_8400, 0x420C_0800, 0x4400_4400, 0x4000_DC00, 0, 0x4000_5400, 0x4001_3000),
            ("H573", include_str!("../../../site/vendor/stm32h573.svd"), 0x4202_0000, 0x4402_2000, 0x4002_3000, 0x4400_7800, 0x4202_8000, 0x4202_8400, 0x420C_0800, 0x4400_4400, 0x4000_DC00, 0, 0x4000_5400, 0x4001_3000),
            ("L552", include_str!("../../../site/vendor/stm32l552.svd"), 0x4202_0000, 0x4002_F400, 0x4002_3000, 0x4000_2800, 0x4202_8000, 0x4000_7400, 0x420C_0800, 0x4000_7C00, 0x4000_DC00, 0, 0x4000_5400, 0x4001_3000),
            ("L562", include_str!("../../../site/vendor/stm32l562.svd"), 0x4202_0000, 0x4002_F400, 0x4002_3000, 0x4000_2800, 0x4202_8000, 0x4000_7400, 0x420C_0800, 0x4000_7C00, 0x4000_DC00, 0, 0x4000_5400, 0x4001_3000),
            ("N657", include_str!("../../../site/vendor/stm32n657.svd"), 0x4602_0000, 0x4602_5000, 0x4602_4C00, 0x4600_4000, 0x4002_2000, 0, 0x4402_0000, 0x4000_2400, 0x4000_FC00, 0x4800_1000, 0x4000_5400, 0x4200_3000),
        ];
        for &(what, svd, gpioa, exti, crc, rtc, adc1, dac, rngb, lptim1, ucpd, ltdc, i2c1, spi1) in &chips {
            let p = from_svd_file(svd);
            let rd = |a: u32| p.read(&sys, a, 4);
            let wr = |a: u32, v: u32| p.write(&sys, a, 4, v);
            // GPIOA: PA5 output via MODER field + ODR bit (SVD seats
            // MODER@0x00 / ODR@0x14 on every map here).
            wr(gpioa, 1 << 10);
            assert_eq!((rd(gpioa) >> 10) & 3, 1, "{what} GPIOA MODER PA5 output");
            wr(gpioa + 0x14, 1 << 5);
            assert_eq!(rd(gpioa + 0x14) & (1 << 5), 1 << 5, "{what} GPIOA ODR PA5");
            // EXTI at the v8m silicon seats (IMR1@0x80, RTSR1@0x00):
            // the v8m split-register flip reseats these maps (the
            // §195 wrong-seat gap is closed; full bank coverage in
            // v8m_exti_split_seats_through_maps).
            wr(exti + 0x80, 1 << 5);
            assert_eq!(rd(exti + 0x80) & (1 << 5), 1 << 5, "{what} EXTI IMR1@0x80 line5 store");
            wr(exti + 0x00, 1 << 5);
            assert_eq!(rd(exti + 0x00) & (1 << 5), 1 << 5, "{what} EXTI RTSR1@0x00 line5 store");
            // WWDG CR readback (watchdog row element, H7-lane pattern).
            wr(0x4000_2C00, 0xFF);
            assert_eq!(rd(0x4000_2C00) & 0xFF, 0xFF, "{what} WWDG CR readback");
            // CRC functional vector (crc.rs canonical pin value).
            wr(crc, 0x3132_3334);
            assert_eq!(rd(crc), 0xA695_C4AA, "{what} CRC32 vector through map");
            // TIM2 counter+prescaler: PSC=0 passes +50, PSC=1 halves +100.
            {
                let t = 0x4000_0000u32;
                wr(t + 0x28, 0);
                wr(t + 0x2C, 0xFFFF_FFFF);
                wr(t + 0x24, 0);
                wr(t + 0x00, 1);
                crate::system::INSTRUCTION_COUNT.fetch_add(50, Ord::Relaxed);
                assert_eq!(rd(t + 0x24), 50, "{what} TIM2 PSC=0 counts 50");
                wr(t + 0x28, 1);
                let _ = rd(t + 0x24); // drain under old PSC
                wr(t + 0x24, 0);
                crate::system::INSTRUCTION_COUNT.fetch_add(100, Ord::Relaxed);
                assert_eq!(rd(t + 0x24), 50, "{what} TIM2 PSC=1 halves rate");
            }
            // RTC calendar tick: PRER=999 reloads SSR; +250 ticks SSR
            // 999->749 with TR held; +1000 more rolls TR +1 s (rtc.rs
            // ssr_counts_down_within_second pattern, through map).
            // U5/L5 maps carry the ICSR seat layout (SSR@0x08, SR@0x50
            // status, no BKP) since the G0-seat flip; H5/N6 keep the
            // canonical seats (prefixed SVD registers miss the flip).
            {
                let g0_rtc = matches!(what, "U575" | "U585" | "L552" | "L562");
                let ssr_off = if g0_rtc { 0x08 } else { 0x28 };
                wr(rtc + 0x0C, 0);
                wr(rtc + 0x10, 999);
                wr(rtc + 0x00, 0x0012_3050);
                wr(rtc + 0x04, 0x0024_0215);
                assert_eq!(rd(rtc + 0x04), 0x0024_0215, "{what} RTC DR readback");
                crate::system::INSTRUCTION_COUNT.fetch_add(250, Ord::Relaxed);
                assert_eq!(rd(rtc + ssr_off), 749, "{what} RTC SSR counts down");
                assert_eq!(rd(rtc + 0x00), 0x0012_3050, "{what} RTC TR holds in-second");
                crate::system::INSTRUCTION_COUNT.fetch_add(1000, Ord::Relaxed);
                assert_eq!(rd(rtc + 0x00), 0x0012_3051, "{what} RTC TR +1s at boundary");
                wr(rtc + 0x50, 0xDEAD_BEEF);
                if g0_rtc {
                    assert_eq!(rd(rtc + 0x50), 0, "{what} RTC SR@0x50 is status, not BKP0");
                } else {
                    assert_eq!(rd(rtc + 0x50), 0xDEAD_BEEF, "{what} RTC BKPR0 storage");
                }
            }
            // ADC1 new-family conversion: SQR3 ch5, override sample,
            // EOC at ISR bit2, DR@0x40 (adc.rs new_family_seats pattern).
            {
                let nl = slot(&p, adc1).map(|mut b| {
                    b.as_any_mut().downcast_mut::<adc::Adc>().map(|a| a.new_layout()).unwrap_or(false)
                });
                assert_eq!(nl, Some(true), "{what} ADC1 new-family flip");
                crate::system::adc_set_override("ADC1", 5, 0xABC);
                wr(adc1 + 0x38, 5);
                wr(adc1 + 0x04, 1 << 2);
                wr(adc1 + 0x08, 1 | (1 << 2));
                crate::system::INSTRUCTION_COUNT.fetch_add(100, Ord::Relaxed);
                let _ = rd(adc1 + 0x08);
                assert_ne!(rd(adc1) & (1 << 2), 0, "{what} ADC1 ISR EOC set");
                assert_eq!(rd(adc1 + 0x40), 0xABC, "{what} ADC1 DR override sample");
                crate::system::adc_clear_override("ADC1", 5);
            }
            // DAC: EN1 + DHR12R1 (TEN=0) loads DOR1@0x2C (dac.rs law).
            if dac != 0 {
                wr(dac, 1);
                wr(dac + 0x08, 0xABC);
                assert_eq!(rd(dac + 0x2C), 0xABC, "{what} DAC DOR1 loads DHR12R1");
            }
            // RNG: seeded entropy drains to DR, SECS clear (H7 pattern).
            {
                rng::rng_clear_entropy();
                rng::rng_seed_entropy(&[0xCAFE_F00D]);
                wr(rngb, 1 << 2);
                crate::system::INSTRUCTION_COUNT.fetch_add(100, Ord::Relaxed);
                if let Some(mut b) = slot(&p, rngb) {
                    if let Some(r) = b.as_any_mut().downcast_mut::<rng::Rng>() { r.tick(&sys); }
                }
                assert_eq!(rd(rngb + 8), 0xCAFE_F00D, "{what} RNG DR drains seeded entropy");
                assert_eq!(rd(rngb + 4) & (1 << 2), 0, "{what} RNG SECS clear");
                rng::rng_clear_entropy();
            }
            // LPTIM1 counter: ARR=9 CMP=5, CNTSTRT, +7 ticks -> CNT 7,
            // CMPM latched (lptim.rs counter_advances pattern).
            {
                wr(lptim1 + 0x18, 9);
                wr(lptim1 + 0x14, 5);
                wr(lptim1 + 0x10, 1 | (1 << 2));
                crate::system::INSTRUCTION_COUNT.fetch_add(7, Ord::Relaxed);
                assert_eq!(rd(lptim1 + 0x1C), 7, "{what} LPTIM1 CNT advances 7");
                assert_ne!(rd(lptim1) & 1, 0, "{what} LPTIM1 CMPM at CMP");
            }
            // I2C1/SPI1 CR1 config readbacks (wave-2 F0-lane precedent,
            // AGENTS §188): I2C1 takes the wb (new-layout) flip on
            // these maps, CR1@0x00 PE stores; SPI1 CR1 SPE|MSTR stores.
            wr(i2c1, 1);
            assert_eq!(rd(i2c1) & 1, 1, "{what} I2C1 CR1 PE readback");
            wr(spi1, (1 << 6) | (1 << 2));
            assert_eq!(rd(spi1) & 0x44, 0x44, "{what} SPI1 CR1 SPE|MSTR readback");
            // UCPD CFG1 store (the modeled core function; G431KB
            // wave-1 precedent: CFG1 write/readback upgrades UCPD).
            wr(ucpd, 0x8000_0001);
            assert_eq!(rd(ucpd), 0x8000_0001, "{what} UCPD CFG1 store");
            // LTDC SSCR readback (N657 only; F756/H7 census precedent).
            if ltdc != 0 {
                wr(ltdc + 8, 0x0007_0007);
                assert_eq!(rd(ltdc + 8), 0x0007_0007, "{what} LTDC SSCR readback");
            }
        }
        crate::system::INSTRUCTION_COUNT.store(count_base, Ord::Relaxed);
    }

    // FLASH seats per family through each own map. U5 takes the
    // u5_layout flip (SVD FLASH_OPTR+SECWM1R1): ACR verbatim + NSKEYR
    // unlock clears NSCR LOCK (flash.rs u5_seats pin). H5 takes the
    // canonical model layout (the u5 flip misses H5's prefixed
    // FLASH_OPTR-less block): ACR@0x00 coincides with the SVD seat and
    // the KEYR pair at +0x04 (SVD FLASH_NSKEYR seat) clears the model
    // CR LOCK — the CR seat itself (+0x10) is the model's canonical
    // seat, not H5 NSCR@0x28 (disclosed seat gap). L5 takes the L4
    // flip (PDKEYR present): ACR@0x00 + NSKEYR@0x08 are SVD seats;
    // the lock readback is the model's L4 CR seat +0x14 (SVD lock
    // lives in NSCR@0x28 — disclosed). ACR readback follows the
    // F756/F765 FLASH precedent.
    #[test]
    fn m33_flash_seats_through_maps() {
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        let sys = crate::system::test_dummy_system();
        let base = 0x4002_2000u32;
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32u575.svd"), "U575"),
            (include_str!("../../../site/vendor/stm32u585.svd"), "U585"),
        ] {
            let p = from_svd_file(svd);
            assert_eq!(p.read(&sys, base + 0x28, 4), 0xC000_0000, "{what} FLASH NSCR LOCK reset");
            p.write(&sys, base, 4, 0x15);
            assert_eq!(p.read(&sys, base, 4), 0x15, "{what} FLASH ACR readback");
            p.write(&sys, base + 0x08, 4, 0x4567_0123); // NSKEYR key1
            assert_eq!(p.read(&sys, base + 0x28, 4), 0, "{what} FLASH NSKEYR clears NSCR LOCK");
            p.write(&sys, base + 0x40, 4, 0x8060_0000); // OPTR TZEN|DUALBANK|SWAP
            assert_eq!(p.read(&sys, base + 0x40, 4), 0x8060_0000, "{what} FLASH OPTR round-trip");
        }
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32h563.svd"), "H563"),
            (include_str!("../../../site/vendor/stm32h573.svd"), "H573"),
        ] {
            let p = from_svd_file(svd);
            p.write(&sys, base, 4, 0x15);
            assert_eq!(p.read(&sys, base, 4) & 0xF, 0x5, "{what} FLASH ACR LATENCY readback");
            assert_ne!(p.read(&sys, base + 0x10, 4) & (1 << 31), 0, "{what} FLASH CR LOCK set at reset");
            p.write(&sys, base + 0x04, 4, 0x4567_0123);
            p.write(&sys, base + 0x04, 4, 0xCDEF_89AB);
            assert_eq!(p.read(&sys, base + 0x10, 4) & (1 << 31), 0, "{what} FLASH KEYR pair clears LOCK");
        }
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32l552.svd"), "L552"),
            (include_str!("../../../site/vendor/stm32l562.svd"), "L562"),
        ] {
            let p = from_svd_file(svd);
            p.write(&sys, base, 4, 0x15);
            assert_eq!(p.read(&sys, base, 4) & 0x70F, 0x5, "{what} FLASH ACR readback (L4 mask)");
            assert_ne!(p.read(&sys, base + 0x14, 4) & (1 << 31), 0, "{what} FLASH CR LOCK set at reset");
            p.write(&sys, base + 0x08, 4, 0x4567_0123);
            p.write(&sys, base + 0x08, 4, 0xCDEF_89AB);
            assert_eq!(p.read(&sys, base + 0x14, 4) & (1 << 31), 0, "{what} FLASH NSKEYR pair clears LOCK");
        }
    }

    // Crypto/accel vectors through each own map: HASH SHA-256 (all),
    // AES-128 ECB SP800-38A (WB seats on AES-named blocks; canonical
    // seats on N657 CRYP), PKA MODEXP 5^117 mod 23, CORDIC sin,
    // FMAC FIR — each mirroring its model-level pin vector.
    #[test]
    fn m33_crypto_vectors_through_maps() {
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        let sys = crate::system::test_dummy_system();
        let key = [0x2b7e1516u32, 0x28aed2a6, 0xabf71588, 0x09cf4f3c];
        let pt = [0x6bc1bee2u32, 0x2e409f96, 0xe93d7e11, 0x739172a4];
        let ct = [0x6ce7e133u32, 0xbe1a23da, 0xff495b40, 0x88ecd4d0];
        // what, svd, hash, aeswb, cryp, pka, cordic, fmac
        #[allow(clippy::type_complexity)]
        let chips: [(&str, &'static str, u32, u32, u32, u32, u32, u32); 7] = [
            ("U575", include_str!("../../../site/vendor/stm32u575.svd"), 0x420C_0400, 0, 0, 0x420C_2000, 0x4002_1000, 0x4002_1400),
            ("U585", include_str!("../../../site/vendor/stm32u585.svd"), 0x420C_0400, 0x420C_0000, 0, 0x420C_2000, 0x4002_1000, 0x4002_1400),
            ("H563", include_str!("../../../site/vendor/stm32h563.svd"), 0x420C_0400, 0, 0, 0, 0x4002_3800, 0x4002_3C00),
            ("H573", include_str!("../../../site/vendor/stm32h573.svd"), 0x420C_0400, 0x420C_0000, 0, 0x420C_2000, 0x4002_3800, 0x4002_3C00),
            ("L552", include_str!("../../../site/vendor/stm32l552.svd"), 0x420C_0400, 0, 0, 0, 0, 0),
            ("L562", include_str!("../../../site/vendor/stm32l562.svd"), 0x420C_0400, 0x420C_0000, 0, 0x420C_2000, 0, 0),
            ("N657", include_str!("../../../site/vendor/stm32n657.svd"), 0x4402_0400, 0, 0x4402_0800, 0x4402_2000, 0, 0),
        ];
        for &(what, svd, hash, aeswb, cryp, pka, cordic, fmac) in &chips {
            let p = from_svd_file(svd);
            let rd = |a: u32| p.read(&sys, a, 4);
            let wr = |a: u32, v: u32| p.write(&sys, a, 4, v);
            // HASH: INIT, ALGO=SHA-256, DIN "abcd", DCAL -> HR0.
            wr(hash, 1);
            wr(hash, 1 << 18);
            wr(hash + 4, 0x6162_6364);
            wr(hash + 8, 0x100);
            assert_eq!(rd(hash + 0x310), 0x88D4_266F, "{what} HASH SHA-256(abcd) HR0");
            // AES WB seats (cryp.rs wb_aes128_ecb_vector_and_ccf).
            if aeswb != 0 {
                for (i, &k) in key.iter().rev().enumerate() { wr(aeswb + 0x10 + 4 * i as u32, k); }
                wr(aeswb, 1);
                for &w in &pt { wr(aeswb + 0x08, w); }
                assert_eq!(rd(aeswb + 0x04) & 1, 1, "{what} AES SR.CCF set");
                for (i, &want) in ct.iter().enumerate() {
                    assert_eq!(rd(aeswb + 0x0C), want, "{what} AES DOUT{i} ECB vector");
                }
            }
            // CRYP canonical seats (N657; H750 pin pattern).
            if cryp != 0 {
                for (i, &k) in key.iter().enumerate() { wr(cryp + 0x20 + 4 * i as u32, k); }
                wr(cryp, 0x8000);
                for &w in &pt { wr(cryp + 0x08, w); }
                for (i, &want) in ct.iter().enumerate() {
                    assert_eq!(rd(cryp + 0x0C), want, "{what} CRYP DOUT{i} ECB vector");
                }
            }
            // PKA MODEXP small vector (pka.rs modexp_small_known_vector):
            // RAM words EXP_BITS=0 OP_BITS=1 BASE@401 EXP@500 MOD@599,
            // CR EN|START, result @201, SR PROCENDF bit17.
            if pka != 0 {
                let rw = |w: usize, v: u32| wr(pka + 0x400 + 4 * w as u32, v);
                rw(0, 32); rw(1, 32); rw(401, 5); rw(500, 117); rw(599, 23);
                wr(pka, 1 | 2);
                assert_ne!(rd(pka + 4) & (1 << 17), 0, "{what} PKA PROCENDF");
                assert_eq!(rd(pka + 0x400 + 4 * 201), 17, "{what} PKA 5^117 mod 23 = 17");
            }
            // CORDIC sin(0.5) (cordic.rs sin_cos_match_libm pattern).
            if cordic != 0 {
                wr(cordic, 1);
                wr(cordic + 4, 0x4000_0000);
                assert_ne!(rd(cordic) & (1 << 31), 0, "{what} CORDIC RRDY");
                let got = rd(cordic + 8) as i32 as f64 / 2147483648.0;
                assert!((got - 0.5f64.sin()).abs() < 1e-6, "{what} CORDIC sin(0.5)={got}");
            }
            // FMAC FIR (fmac.rs fir_convolution_exact pattern) via
            // 16-bit MMIO at word-aligned seats.
            if fmac != 0 {
                let w16 = |a: u32, v: u32| p.write(&sys, a, 2, v);
                let r16 = |a: u32| p.read(&sys, a, 2);
                w16(fmac + 0x0C, 2 | (3 << 8));
                for v in [1u32, 1, 1, 2, 3] { w16(fmac + 0x18, v); }
                w16(fmac + 0x0C, (1 << 31) | 2 | (3 << 8));
                let mut got = [0u32; 4];
                for y in got.iter_mut() { *y = r16(fmac + 0x1C); }
                assert_eq!(got, [1, 3, 5, 3], "{what} FMAC FIR output");
            }
        }
    }

    // OCTOSPI/XSPI indirect FAST READ through each own map: flash
    // image registered pre-construction under the normalized
    // "OCTOSPI1" key (octospi.rs indirect_read_stages pattern).
    // The image registry is process-global (single-threaded suite).
    #[test]
    fn m33_octospi_indirect_read_through_maps() {
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        let sys = crate::system::test_dummy_system();
        for (svd, what, octo) in [
            (include_str!("../../../site/vendor/stm32u575.svd"), "U575", 0x420D_1400u32),
            (include_str!("../../../site/vendor/stm32u585.svd"), "U585", 0x420D_1400),
            (include_str!("../../../site/vendor/stm32h563.svd"), "H563", 0x4700_1400),
            (include_str!("../../../site/vendor/stm32h573.svd"), "H573", 0x4700_1400),
            (include_str!("../../../site/vendor/stm32l552.svd"), "L552", 0x4402_1000),
            (include_str!("../../../site/vendor/stm32l562.svd"), "L562", 0x4402_1000),
            (include_str!("../../../site/vendor/stm32n657.svd"), "N657", 0x4802_5000),
        ] {
            let mut img = vec![0u8; 64];
            img[0x10..0x14].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
            octospi::octospi_register_flash("OCTOSPI1", &img);
            let p = from_svd_file(svd);
            let wr = |a: u32, v: u32| p.write(&sys, a, 4, v);
            wr(octo, 1);
            wr(octo + 0x48, 0x10); // AR
            wr(octo + 0x40, 3); // DLR len-1
            wr(octo + 0x100, (1 << 24) | (3 << 12) | (1 << 8)); // CCR DMODE/ADSIZE/ADMODE
            wr(octo + 0x110, 0x0B); // IR FAST READ
            wr(octo, 1 | (1 << 28)); // CR EN + FMODE read
            let sr = p.read(&sys, octo + 0x20, 4);
            assert_ne!(sr & 2, 0, "{what} OCTOSPI TCF after indirect read");
            assert_ne!(sr & 4, 0, "{what} OCTOSPI FTF staged");
            assert_eq!(p.read(&sys, octo + 0x50, 4), 0xEFBE_ADDE, "{what} OCTOSPI DR image word");
            octospi::octospi_clear_flash();
        }
    }

    // USB FS device smokes through each own map. DWC2 cores (U5 OTG_FS,
    // N6 OTG1): H7 OTG2-seat pattern via slot downcast (the facade
    // with_usb base list does not carry these seats) — harness
    // enumeration, SETUP GRXSTSP + FIFO0 pops, EP1 IN roundtrip.
    // F1-style cores (H5/L5 USB, CNTR/ISTR/PMA per SVD): UsbWb EP0
    // SETUP decode smoke (usb_wb.rs setup_sets_ctr_rx pattern):
    // CTR_RX+SETUP latch, ISTR.CTR/DIR, SETUP bytes in PMA.
    #[test]
    fn m33_usb_fs_smoke_through_maps() {
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        let sys = crate::system::test_dummy_system();
        for (svd, what, usbb) in [
            (include_str!("../../../site/vendor/stm32u575.svd"), "U575", 0x4204_0000u32),
            (include_str!("../../../site/vendor/stm32u585.svd"), "U585", 0x4204_0000),
            (include_str!("../../../site/vendor/stm32n657.svd"), "N657", 0x4804_0000),
        ] {
            let p = from_svd_file(svd);
            assert!(p.peripherals.iter().any(|s| s.start == usbb),
                "{what} USB slot must claim at {usbb:#x}");
            assert_ne!(p.read(&sys, usbb + 0x900, 4) & (1 << 15), 0,
                "{what} USB DIEPCTL0 USBACTEP at reset");
            {
                let mut b = slot(&p, usbb).unwrap();
                let u = b.as_any_mut().downcast_mut::<usb::UsbFs>()
                    .unwrap_or_else(|| panic!("{what} USB slot is a UsbFs"));
                u.host_reset(&sys);
                u.host_enumerated(&sys);
                u.inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x12, 0x00]);
            }
            assert_eq!(p.read(&sys, usbb + 0x20, 4), (6 << 17) | (8 << 4),
                "{what} USB GRXSTSP SETUP word");
            assert_eq!(p.read(&sys, usbb + 0x1000, 4), 0x0100_0680, "{what} USB FIFO0 SETUP word0");
            assert_eq!(p.read(&sys, usbb + 0x1000, 4), 0x0012_0000, "{what} USB FIFO0 SETUP word1");
            p.write(&sys, usbb + 0x930, 4, 4);
            p.write(&sys, usbb + 0x2000, 4, 0x4443_4241);
            p.write(&sys, usbb + 0x920, 4, (1 << 31) | 64);
            let mut b = slot(&p, usbb).unwrap();
            let u = b.as_any_mut().downcast_mut::<usb::UsbFs>().unwrap();
            assert_eq!(u.take_in(1), b"ABCD".to_vec(), "{what} USB EP1 IN blob");
        }
        for (svd, what, usbb) in [
            (include_str!("../../../site/vendor/stm32h563.svd"), "H563", 0x4001_6000u32),
            (include_str!("../../../site/vendor/stm32h573.svd"), "H573", 0x4001_6000u32),
            (include_str!("../../../site/vendor/stm32l552.svd"), "L552", 0x4000_D400),
            (include_str!("../../../site/vendor/stm32l562.svd"), "L562", 0x4000_D400),
        ] {
            let p = from_svd_file(svd);
            let poff = slot(&p, usbb).map(|mut b| {
                b.as_any_mut().downcast_mut::<usb_wb::UsbWb>().map(|u| u.pma_off())
            }).flatten().unwrap_or_else(|| panic!("{what} USB slot is a UsbWb"));
            assert_eq!(poff, 0x100, "{what} USB PMA window at +0x100");
            let w16 = |a: u32, v: u32| p.write(&sys, a, 2, v);
            let r16 = |a: u32| p.read(&sys, a, 2);
            // init_ep0 (usb_wb.rs pin pattern) via MMIO.
            w16(usbb + 0x50, 0); // BTABLE=0
            w16(usbb + poff, (0x80 >> 1) << 1); // ADDR0_TX
            w16(usbb + poff + 4, (0x40 >> 1) << 1); // ADDR0_RX
            w16(usbb + poff + 6, 0);
            let cur = r16(usbb);
            w16(usbb, (cur & !(3 << 9) & !(3 << 4) & !(3 << 12)) | (1 << 9));
            w16(usbb + 0x40, 1 << 15); // CNTR CTRM
            {
                let mut b = slot(&p, usbb).unwrap();
                let u = b.as_any_mut().downcast_mut::<usb_wb::UsbWb>().unwrap();
                u.inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00]);
            }
            let e0 = r16(usbb);
            assert_ne!(e0 & (1 << 15), 0, "{what} USB EP0 CTR_RX set");
            assert_ne!(e0 & (1 << 11), 0, "{what} USB EP0 SETUP set");
            let istr = r16(usbb + 0x44);
            assert_ne!(istr & (1 << 15), 0, "{what} USB ISTR.CTR set");
            assert_eq!(istr & 0xF, 0, "{what} USB ISTR.EP_ID=0");
            assert_eq!(r16(usbb + poff + 0x40) & 0xFFFF, 0x0680, "{what} USB SETUP bytes in PMA");
        }
    }

    // COMP1 real DAC-vs-pin compare through each own map (same-map
    // sys: DAC1_OUT1 feeds the minus side via the DAC pin atomics;
    // comp.rs dac_out1_vs_pin_compare_is_real pattern). INMESEL/INPSEL
    // seats take the U5/L5 COMP layout the model serves at +0x00.
    #[test]
    fn m33_comp_dac_compare_through_maps() {
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        for (svd, what, dac, comp) in [
            (include_str!("../../../site/vendor/stm32u575.svd"), "U575", 0x4602_1800u32, 0x4600_5400u32),
            (include_str!("../../../site/vendor/stm32u585.svd"), "U585", 0x4602_1800, 0x4600_5400),
            (include_str!("../../../site/vendor/stm32l552.svd"), "L552", 0x4000_7400, 0x4001_0200),
            (include_str!("../../../site/vendor/stm32l562.svd"), "L562", 0x4000_7400, 0x4001_0200),
        ] {
            let sys = crate::system::test_system_with_peripherals(from_svd_file(svd));
            sys.p.write(&sys, dac, 4, 1); // DAC CR EN1
            sys.p.write(&sys, dac + 0x08, 4, 0x800); // DHR12R1
            // COMP1: EN | INMSEL=7<<4 | INPSEL=2<<7 (PA1) | INMESEL=2<<25
            sys.p.write(&sys, comp, 4, 1 | (7 << 4) | (2 << 7) | (2 << 25));
            assert_eq!(sys.p.read(&sys, comp, 4) >> 30, 0, "{what} COMP PA1 low vs DAC 0x800: 0");
            sys.p.gpio.borrow_mut().set_input_pin(0, 1, true);
            assert_eq!(sys.p.read(&sys, comp, 4) >> 30, 1, "{what} COMP PA1 high vs DAC 0x800: 1");
        }
    }

    // DFSDM sinc3 decimator through own map (L5): ones stream settles
    // at +FS by the 3rd conversion (dfsdm.rs constant_streams pattern;
    // feed_bits is the model input hook, like the RNG tick).
    #[test]
    fn m33_dfsdm_through_maps() {
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32l552.svd"), "L552"),
            (include_str!("../../../site/vendor/stm32l562.svd"), "L562"),
        ] {
            let p = from_svd_file(svd);
            let base = 0x4001_6000u32;
            let wr = |a: u32, v: u32| p.write(&sys, a, 4, v);
            let rd = |a: u32| p.read(&sys, a, 4);
            wr(base, (1 << 31) | (1 << 7)); // DFSDMEN + CH0EN
            wr(base + 0x114, (2 << 29) | (15 << 16)); // FLT0 FCR sinc3 FOSR15
            wr(base + 0x110, 1); // JCHGR channel 0
            let mut jd = 0u32;
            for _ in 0..3 {
                wr(base + 0x100, 1);
                wr(base + 0x100, 1 | (1 << 1)); // DFEN + JSWSTART
                if let Some(mut b) = slot(&p, base) {
                    if let Some(d) = b.as_any_mut().downcast_mut::<dfsdm::Dfsdm>() {
                        d.feed_bits(&sys, 0, u64::MAX, 16);
                    }
                }
                jd = rd(base + 0x118);
            }
            let x = jd >> 8;
            let v = if x & 0x8000_00 != 0 { (x | 0xFF00_0000) as i32 } else { x as i32 };
            assert!((8388607 - v).abs() <= 2, "{what} DFSDM ones settle +FS (got {v})");
            assert_eq!(jd & 0x7, 0, "{what} DFSDM JDATACH=0");
        }
    }

    // SPDIFRX BMC subframe decode through the N657 map (spdifrx.rs
    // decode_exact_subframe pattern; feed_bits is the model input hook).
    #[test]
    fn m33_spdifrx_through_map() {
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32n657.svd"));
        let base = 0x4000_4000u32;
        p.write(&sys, base, 4, 3); // CR SPDIFEN=3
        let audio = 0xABC123u32;
        let mut data: Vec<bool> = Vec::new();
        for i in (0..4).rev() { data.push((0b1110u32 >> i) & 1 != 0); } // X preamble
        for i in 0..24 { data.push((audio >> i) & 1 != 0); }
        data.push(true); data.push(false); data.push(true); // V=1 U=0 C=1
        let ones: u32 = data.iter().map(|&b| b as u32).sum();
        data.push(ones % 2 == 1); // parity
        let mut level: u8 = 0;
        let mut samples: Vec<u8> = Vec::new();
        for &d in &data {
            level ^= 1;
            samples.push(level);
            if d { level ^= 1; }
            samples.push(level);
        }
        let mut i = 0;
        while i < samples.len() {
            let n = (samples.len() - i).min(64);
            let mut bits: u64 = 0;
            for k in 0..n { bits |= (samples[i + k] as u64) << k; }
            if let Some(mut b) = slot(&p, base) {
                if let Some(s) = b.as_any_mut().downcast_mut::<spdifrx::SpdifRx>() {
                    s.feed_bits(&sys, bits, n as u32);
                }
            }
            i += n;
        }
        assert_ne!(p.read(&sys, base + 8, 4) & 1, 0, "N657 SPDIFRX SR.RXNE after subframe");
        let dr = p.read(&sys, base + 0x10, 4);
        assert_eq!(dr & 0xFF_FFFF, audio, "N657 SPDIFRX DR audio exact");
        assert_eq!((dr >> 25) & 1, 1, "N657 SPDIFRX V bit");
        assert_eq!((dr >> 27) & 1, 1, "N657 SPDIFRX C bit");
        assert_eq!((dr >> 28) & 3, 0, "N657 SPDIFRX PT=X (encoding 0)");
    }

}

// Smallprove pins (2026-12-15): chip-specific functional proofs for
// the last single-digit ⚠️ columns, driven through each chip's own
// SVD map (H7-lane pattern). Test-only; no runtime change.
#[cfg(test)]
mod smallprove_tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn sys_of(svd: &'static str) -> std::rc::Rc<crate::system::System> {
        let p = Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        crate::system::test_system_with_peripherals(p)
    }

    fn tick_slot(sys: &crate::system::System, base: u32, what: &str) {
        let slot = sys.p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"));
        slot.peripheral.borrow_mut().tick(sys);
    }

    // F413ZH LPTIM (digitless SVD name @0x40002400, CMSIS IRQ97):
    // ARR=9/CMP=5 counter advances, CMPM+ARRM latch, IRQ97 pends.
    // Mirrors lptim.rs counter_advances_cmp_and_arr_match_pend_irq.
    #[test]
    fn f413_lptim_counter_through_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32f413.svd"));
        let b = 0x4000_2400u32;
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        wr(b + 0x18, 9); // ARR
        wr(b + 0x14, 5); // CMP
        wr(b + 0x08, 0x3); // IER CMPM|ARRM
        wr(b + 0x04, 0x18); // ICR drop CMPOK|ARROK
        wr(b + 0x10, 0x5); // CR ENABLE|CNTSTRT
        let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
        crate::system::INSTRUCTION_COUNT.fetch_add(7, Ordering::Relaxed);
        tick_slot(&sys, b, "F413 LPTIM");
        let cnt1 = rd(b + 0x1C);
        let isr1 = rd(b + 0x00);
        let pend1 = sys.p.nvic.borrow().irq_pending(97);
        sys.p.nvic.borrow_mut().clear_pending(97);
        crate::system::INSTRUCTION_COUNT.fetch_add(3, Ordering::Relaxed);
        tick_slot(&sys, b, "F413 LPTIM");
        let cnt2 = rd(b + 0x1C);
        let isr2 = rd(b + 0x00);
        let pend2 = sys.p.nvic.borrow().irq_pending(97);
        crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
        sys.p.nvic.borrow_mut().clear_pending(97);
        assert_eq!(cnt1, 7, "F413 LPTIM CNT advanced 7");
        assert_ne!(isr1 & 1, 0, "F413 LPTIM CMPM at CNT==CMP");
        assert_eq!(isr1 & 2, 0, "F413 LPTIM ARRM clear before wrap");
        assert!(pend1, "F413 LPTIM CMPM pends IRQ97");
        assert_eq!(cnt2, 0, "F413 LPTIM CNT wrapped to 0");
        assert_ne!(isr2 & 2, 0, "F413 LPTIM ARRM at wrap");
        assert!(pend2, "F413 LPTIM ARRM pends IRQ97");
    }

    // F412CE DFSDM (@0x40016000): CH0 injected sinc3/FOSR16 ones
    // stream settles at +full-scale in JDATAR, JEOCIE pends the
    // SVD FLT0 vector 61. Mirrors dfsdm.rs constant_streams_settle.
    #[test]
    fn f412_dfsdm_injected_settle_through_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32f412.svd"));
        let b = 0x4001_6000u32;
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        wr(b + 0x00, (1 << 31) | (1 << 7)); // CH0 DFSDMEN|CHEN
        wr(b + 0x114, (2 << 29) | (15 << 16)); // FLT0 FCR sinc3 FOSR15
        wr(b + 0x110, 1); // FLT0 JCHGR ch0
        wr(b + 0x104, 1); // FLT0 CR2 JEOCIE
        wr(b + 0x100, 1 | (1 << 1)); // FLT0 CR1 DFEN|JSWSTART
        let mut last = 0u32;
        for conv in 0..3 {
            {
                let slot = sys.p.peripherals.iter().find(|s| s.start == b).unwrap();
                let mut bd = slot.peripheral.borrow_mut();
                bd.as_any_mut().downcast_mut::<dfsdm::Dfsdm>().unwrap()
                    .feed_bits(&sys, 0, u64::MAX, 16);
            }
            last = rd(b + 0x118); // JDATAR (also drains JEOCF)
            if conv < 2 {
                wr(b + 0x100, 1);
                wr(b + 0x100, 1 | (1 << 1)); // rearm JSWSTART
            }
        }
        let pend = sys.p.nvic.borrow().irq_pending(61);
        sys.p.nvic.borrow_mut().clear_pending(61);
        let raw = (last >> 8) & 0xFF_FFFF;
        let v = ((raw << 8) as i32) >> 8;
        assert!((8388607 - v).abs() <= 2,
            "F412 DFSDM ones settle at +FS in JDATAR (got {v})");
        assert_eq!(last & 0x7, 0, "F412 DFSDM JDATACH=0");
        assert!(pend, "F412 DFSDM JEOCIE pends FLT0 IRQ61 (SVD)");
    }

    // F446RE HDMI_CEC (@0x40006C00, SVD IRQ93 via the mod.rs CEC
    // override): TX byte completes TXEND at the exact bit ticks
    // (never early), RX feed delivers 0xAB/0xCD with RXEND + IRQ93.
    // Mirrors cec.rs tx/rx pins through the F446 map.
    #[test]
    fn f446_cec_tx_rx_through_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32f446.svd"));
        let b = 0x4000_6C00u32;
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        tick_slot(&sys, b, "F446 CEC"); // tick baseline
        wr(b + 0x14, (1 << 9) | (1 << 1)); // IER TXENDIE|RXENDIE
        wr(b + 0x08, 0xFF); // TXDR all-ones byte
        wr(b + 0x00, 0x7); // CR CECEN|TXSOM|TXEOM
        let total = cec::CEC_START_TICKS + 9 * cec::CEC_BIT1_TICKS + cec::CEC_BIT0_TICKS;
        let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
        crate::system::INSTRUCTION_COUNT.fetch_add(total - 1, Ordering::Relaxed);
        tick_slot(&sys, b, "F446 CEC");
        let isr_early = rd(b + 0x10);
        crate::system::INSTRUCTION_COUNT.fetch_add(1, Ordering::Relaxed);
        tick_slot(&sys, b, "F446 CEC");
        let isr_txend = rd(b + 0x10);
        let pend_tx = sys.p.nvic.borrow().irq_pending(93);
        let cr_after = rd(b + 0x00);
        sys.p.nvic.borrow_mut().clear_pending(93);
        // RX phase on the same instance (CECEN still set).
        let fed = {
            let slot = sys.p.peripherals.iter().find(|s| s.start == b).unwrap();
            let mut bd = slot.peripheral.borrow_mut();
            bd.as_any_mut().downcast_mut::<cec::Cec>().unwrap()
                .feed_frame(&sys, &[0xAB, 0xCD])
        };
        crate::system::INSTRUCTION_COUNT.fetch_add(cec::CEC_BIT0_TICKS, Ordering::Relaxed);
        tick_slot(&sys, b, "F446 CEC");
        let isr_rx1 = rd(b + 0x10);
        let rx1 = rd(b + 0x0C);
        crate::system::INSTRUCTION_COUNT.fetch_add(cec::CEC_BIT0_TICKS, Ordering::Relaxed);
        tick_slot(&sys, b, "F446 CEC");
        let isr_rx2 = rd(b + 0x10);
        let rx2 = rd(b + 0x0C);
        let pend_rx = sys.p.nvic.borrow().irq_pending(93);
        crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
        sys.p.nvic.borrow_mut().clear_pending(93);
        assert_eq!(isr_early & (1 << 9), 0, "F446 CEC TXEND must not set early");
        assert_ne!(isr_txend & (1 << 9), 0, "F446 CEC TXEND at exact tick");
        assert!(pend_tx, "F446 CEC TXEND pends IRQ93 (SVD)");
        assert_eq!(cr_after & 0x2, 0, "F446 CEC HW clears TXSOM at completion");
        assert_eq!(fed, 2, "F446 CEC RX frame queued");
        assert_ne!(isr_rx1 & 1, 0, "F446 CEC RXP with first byte");
        assert_eq!(rx1, 0xAB, "F446 CEC first RX byte in RXDR");
        assert_ne!(isr_rx2 & (1 << 1), 0, "F446 CEC RXEND with last byte");
        assert_eq!(rx2, 0xCD, "F446 CEC second RX byte in RXDR");
        assert!(pend_rx, "F446 CEC RX pends IRQ93 (SVD)");
    }

    // F446RE SPDIF_RX (@0x40004000): one BMC X-subframe (audio
    // 0xABC123, V=1, C=1, even parity) decodes into DR with
    // RXNE+SBD. Mirrors spdifrx.rs decode_exact_subframe.
    // Interrupt seat (closed by the spdifseat lane): the model now
    // takes its IRQ from the SVD census (CEC-pattern override in
    // from_svd) — F446 pends SPDIF_Rx=94, proven by
    // f446_spdifrx_irq_seat94_through_map below.
    #[test]
    fn f446_spdifrx_bmc_decode_through_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32f446.svd"));
        let b = 0x4000_4000u32;
        sys.p.write(&sys, b, 4, 3); // CR SPDIFEN=3
        // Data bits: X preamble 1110, audio LSB-first, V=1,U=0,C=1,P.
        let audio: u32 = 0x00AB_C123;
        let mut data: Vec<bool> = vec![true, true, true, false];
        for i in 0..24 { data.push((audio >> i) & 1 != 0); }
        data.push(true); // V
        data.push(false); // U
        data.push(true); // C
        let ones: u32 = data.iter().map(|&x| x as u32).sum();
        data.push(ones % 2 == 1); // P: even total parity
        // Biphase-mark encode (2 samples per cell).
        let mut samples: Vec<u8> = Vec::new();
        let mut level: u8 = 0;
        for &bit in &data {
            level ^= 1;
            samples.push(level);
            if bit { level ^= 1; }
            samples.push(level);
        }
        assert_eq!(samples.len(), 64, "one subframe = 32 cells = 64 samples");
        {
            let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                .expect("F446 SPDIF_RX slot must claim at 0x40004000");
            let mut bd = slot.peripheral.borrow_mut();
            let s = bd.as_any_mut().downcast_mut::<spdifrx::SpdifRx>().unwrap();
            let mut bits: u64 = 0;
            for (k, &v) in samples.iter().enumerate() { bits |= (v as u64) << k; }
            s.feed_bits(&sys, bits, 64);
        }
        let sr = sys.p.read(&sys, b + 0x08, 4);
        let dr = sys.p.read(&sys, b + 0x10, 4);
        assert_ne!(sr & 1, 0, "F446 SPDIFRX RXNE after subframe");
        assert_ne!(sr & (1 << 4), 0, "F446 SPDIFRX SBD on preamble");
        assert_eq!(dr & 0xFF_FFFF, audio, "F446 SPDIFRX DR audio exact");
        assert_eq!((dr >> 24) & 1, 0, "F446 SPDIFRX PE=0 parity ok");
        assert_eq!((dr >> 25) & 1, 1, "F446 SPDIFRX V bit");
        assert_eq!((dr >> 27) & 1, 1, "F446 SPDIFRX C bit");
        assert_eq!((dr >> 28) & 0x3, 0, "F446 SPDIFRX PT=X");
    }

    // SPDIFRX IRQ seat (per-map SVD override, CEC/LPTIM pattern):
    // a decoded subframe with RXNEIE set must pend the map's own
    // SPDIFRX vector — F446 SPDIF_Rx=94 (not the F746/H7 seat 97);
    // F746 keeps 97. Fail-pre: F446 pended hardcoded 97.
    fn spdif_feed_x_subframe(sys: &crate::system::System, b: u32) {
        let audio: u32 = 0x00AB_C123;
        let mut data: Vec<bool> = vec![true, true, true, false];
        for i in 0..24 { data.push((audio >> i) & 1 != 0); }
        data.push(true); // V
        data.push(false); // U
        data.push(true); // C
        let ones: u32 = data.iter().map(|&x| x as u32).sum();
        data.push(ones % 2 == 1); // P: even total parity
        let mut samples: Vec<u8> = Vec::new();
        let mut level: u8 = 0;
        for &bit in &data {
            level ^= 1;
            samples.push(level);
            if bit { level ^= 1; }
            samples.push(level);
        }
        let slot = sys.p.peripherals.iter().find(|s| s.start == b)
            .expect("SPDIFRX slot must claim at 0x40004000");
        let mut bd = slot.peripheral.borrow_mut();
        let s = bd.as_any_mut().downcast_mut::<spdifrx::SpdifRx>().unwrap();
        let mut bits: u64 = 0;
        for (k, &v) in samples.iter().enumerate() { bits |= (v as u64) << k; }
        s.feed_bits(sys, bits, 64);
    }

    #[test]
    fn f446_spdifrx_irq_seat94_through_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32f446.svd"));
        let b = 0x4000_4000u32;
        sys.p.write(&sys, b, 4, 3); // CR SPDIFEN=3
        sys.p.write(&sys, b + 0x04, 4, 1); // IMR RXNEIE
        sys.p.nvic.borrow_mut().clear_pending(94);
        sys.p.nvic.borrow_mut().clear_pending(97);
        spdif_feed_x_subframe(&sys, b);
        assert_ne!(sys.p.read(&sys, b + 0x08, 4) & 1, 0, "F446 SPDIFRX RXNE after subframe");
        assert!(sys.p.nvic.borrow().irq_pending(94),
            "F446 SPDIFRX decoded frame pends SVD SPDIF_Rx IRQ94");
        assert!(!sys.p.nvic.borrow().irq_pending(97),
            "F446 SPDIFRX must not pend the F746/H7 IRQ97 seat");
    }

    #[test]
    fn f746_spdifrx_irq_seat97_through_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32f746.svd"));
        let b = 0x4000_4000u32;
        sys.p.write(&sys, b, 4, 3); // CR SPDIFEN=3
        sys.p.write(&sys, b + 0x04, 4, 1); // IMR RXNEIE
        sys.p.nvic.borrow_mut().clear_pending(94);
        sys.p.nvic.borrow_mut().clear_pending(97);
        spdif_feed_x_subframe(&sys, b);
        assert_ne!(sys.p.read(&sys, b + 0x08, 4) & 1, 0, "F746 SPDIFRX RXNE after subframe");
        assert!(sys.p.nvic.borrow().irq_pending(97),
            "F746 SPDIFRX decoded frame pends SVD SPDIFRX IRQ97");
        assert!(!sys.p.nvic.borrow().irq_pending(94),
            "F746 SPDIFRX must not pend the F446 IRQ94 seat");
    }

    // F446RE I2S/SAI audio (conjunction in one pin): I2S2ext
    // (@0x40003400 explicit slot) DR write lands in the host audio
    // capture with TXEIE pending IRQ36, and SAI1 (@0x40015800) +
    // SAI2 (@0x40015C00) DR writes land with SR=0x13 and IRQs
    // 87/91. I2S3ext is absent in F446 silicon (SPDIF_RX owns its
    // seat) — the board-matrix i2s_sai_test expectFail there is a
    // firmware-seat assumption, not a model gap on this chip.
    #[test]
    fn f446_i2s_sai_audio_capture_through_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32f446.svd"));
        let _ = crate::system::audio_take_capture(); // drain global queue
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        // I2S2ext: CR2 TXEIE, then DR.
        wr(0x4000_3400 + 0x04, 2);
        wr(0x4000_3400 + 0x0C, 0x1234);
        let i2s_sr = rd(0x4000_3400 + 0x08);
        let pend36 = sys.p.nvic.borrow().irq_pending(36);
        // SAI1 block A: IM=OVRUDRIE, DR write.
        wr(0x4001_5800 + 0x14, 1);
        wr(0x4001_5800 + 0x20, 0xBEEF);
        let sai1_sr = rd(0x4001_5800 + 0x18);
        let pend87 = sys.p.nvic.borrow().irq_pending(87);
        // SAI2 block A: IM + DR write.
        wr(0x4001_5C00 + 0x14, 1);
        wr(0x4001_5C00 + 0x20, 0xCAFE);
        let pend91 = sys.p.nvic.borrow().irq_pending(91);
        let captured = crate::system::audio_take_capture();
        sys.p.nvic.borrow_mut().clear_pending(36);
        sys.p.nvic.borrow_mut().clear_pending(87);
        sys.p.nvic.borrow_mut().clear_pending(91);
        assert_ne!(i2s_sr & 2, 0, "F446 I2S2ext SR TXE after DR write");
        assert!(pend36, "F446 I2S2ext TXEIE pends IRQ36");
        assert_eq!(sai1_sr, 0x13, "F446 SAI1 SR=0x13 after DR write");
        assert!(pend87, "F446 SAI1 DR write pends IRQ87");
        assert!(pend91, "F446 SAI2 DR write pends IRQ91");
        assert_eq!(captured, vec![0x1234u16, 0xBEEF, 0xCAFE],
            "F446 I2S2ext+SAI1+SAI2 samples reach host audio capture");
    }

    // F469II LTDC touch path (board-level FT5336 over I2C): the
    // engine regfile mirror surface (slave 0x38 — the surface the
    // F429ZI frontend component mirrors into, FEATURES LTDC-touch
    // note) is bound to I2C3 @0x40005C00 on the F469 map; F4-layout
    // master pointer-write + repeated reads return the FT5336
    // touch image (TD_STAT=1, X=0x123, Y=0x2AB) and LTDC SSCR
    // stores on the same map. The frontend press/release component
    // itself is chip-independent and already proven via F429ZI.
    #[test]
    fn f469_ft5336_touch_image_through_map() {
        use crate::ext_devices::i2c_regfile::{I2cRegFile, I2cRegFileConfig};
        let mut ext = crate::ext_devices::ExtDevices::default();
        let mut init = vec![0u8; 16];
        init[0x02] = 1; // TD_STAT: one touch
        init[0x03] = 0x01; // TOUCH1_XH: X[11:8] = 1
        init[0x04] = 0x23; // TOUCH1_XL
        init[0x05] = 0x02; // TOUCH1_YH: Y[11:8] = 2
        init[0x06] = 0xAB; // TOUCH1_YL
        ext.i2c_regfiles.push(std::rc::Rc::new(std::cell::RefCell::new(
            I2cRegFile::new(I2cRegFileConfig {
                peripheral: "I2C3".into(),
                address: 0x38,
                size: 16,
                init,
                clear_on_read: vec![],
                ptr_bytes: 1,
            }),
        )));
        let p = Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f469.svd"),
            crate::system::dummy_gpio(),
            &ext,
        );
        let sys = crate::system::test_system_with_peripherals(p);
        let i2c = 0x4000_5C00u32;
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        wr(i2c, 1); // CR1 PE
        let mut touch = [0u8; 5];
        for (idx, reg) in [0x02u32, 0x03, 0x04, 0x05, 0x06].into_iter().enumerate() {
            // Pointer write txn: START, addr W, reg byte, STOP.
            wr(i2c, 1 | (1 << 8));
            wr(i2c + 0x10, 0x38 << 1);
            assert_ne!(rd(i2c + 0x14) & (1 << 1), 0, "F469 I2C3 ADDR (ptr write)");
            let _ = rd(i2c + 0x14);
            let _ = rd(i2c + 0x18);
            wr(i2c + 0x10, reg);
            wr(i2c, 1 | (1 << 9)); // STOP
            // Read txn: START, addr R, one byte, STOP.
            wr(i2c, 1 | (1 << 8));
            wr(i2c + 0x10, (0x38 << 1) | 1);
            assert_ne!(rd(i2c + 0x14) & (1 << 1), 0, "F469 I2C3 ADDR (read)");
            let _ = rd(i2c + 0x14);
            let _ = rd(i2c + 0x18);
            assert_ne!(rd(i2c + 0x14) & (1 << 6), 0, "F469 I2C3 RXNE on read");
            touch[idx] = rd(i2c + 0x10) as u8;
            wr(i2c, 1 | (1 << 9)); // STOP
        }
        // LTDC SSCR store on the same map (display controller seat).
        wr(0x4001_6808, 0x0007_0007);
        let sscr = rd(0x4001_6808);
        assert_eq!(touch[0] & 0xF, 1, "F469 FT5336 TD_STAT = 1 touch");
        let x = (((touch[1] & 0xF) as u32) << 8) | touch[2] as u32;
        let y = (((touch[3] & 0xF) as u32) << 8) | touch[4] as u32;
        assert_eq!(x, 0x123, "F469 FT5336 TOUCH1 X decode");
        assert_eq!(y, 0x2AB, "F469 FT5336 TOUCH1 Y decode");
        assert_eq!(sscr, 0x0007_0007, "F469 LTDC SSCR readback");
    }

    // H743ZI/H745ZI SWPMI (digitless SVD name @0x40008800, IRQ115):
    // LPBK turnaround echo lands in RDR, harness peer byte injects
    // and pends IRQ115, TX byte reaches the wire log. Mirrors
    // swpmi.rs reset_echo_and_flag_flow through each H7 map.
    #[test]
    fn h743_h745_swpmi_loopback_through_maps() {
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32h743.svd"), "H743"),
            (include_str!("../../../site/vendor/stm32h745.svd"), "H745"),
        ] {
            let sys = sys_of(svd);
            let b = 0x4000_8800u32;
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            assert_eq!(rd(b + 0x0C), 0x2C2, "{what} SWPMI ISR reset");
            assert_eq!(rd(b + 0x04), 1, "{what} SWPMI BRR reset");
            wr(b + 0x00, (1 << 5) | (1 << 3) | (1 << 4)); // SWPACT|TXMODE|LPBK
            wr(b + 0x1C, 0xA5); // TDR
            assert_eq!(rd(b + 0x18), 1, "{what} SWPMI RFL=1 after echo");
            assert_eq!(rd(b + 0x20), 0xA5, "{what} SWPMI RDR pops echo byte");
            let tx = swpmi::swpmi_take_tx(&sys, "SWPMI");
            assert_eq!(tx, vec![0xA5u8], "{what} SWPMI TX byte on wire log");
            wr(b + 0x14, 1 << 5); // IER RXNEIE
            swpmi::swpmi_inject_byte(&sys, "SWPMI", 0x3C);
            let pend = sys.p.nvic.borrow().irq_pending(115);
            let peer = rd(b + 0x20);
            sys.p.nvic.borrow_mut().clear_pending(115);
            assert!(pend, "{what} SWPMI RXNEIE pends IRQ115 (SVD)");
            assert_eq!(peer, 0x3C, "{what} SWPMI peer byte via RDR");
        }
    }
}

// Wave-2 functional proofs for the G491RE / G431KB / L432KC FEATURES
// columns (2026-12-15): chip-specific datapath pins driven through
// EACH chip's own SVD map (H7-lane pattern). Test-only; each sequence
// mirrors the model pin on the sibling map (G474/L476/WB55) but runs
// against the target chip's SVD slots/seats. Global-state pins (RNG
// pool, FDCAN/CAN staged queues, QSPI image registry, ADC override,
// INSTRUCTION_COUNT bumps) follow the single-threaded convention.
#[cfg(test)]
mod g4l4_wave2_prove_tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn slot<'a>(p: &'a Peripherals, base: u32, what: &str) -> std::cell::RefMut<'a, Box<dyn Peripheral>> {
        let s = p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"));
        s.peripheral.borrow_mut()
    }

    fn bump(n: u64) {
        crate::system::INSTRUCTION_COUNT.fetch_add(n, Ordering::Relaxed);
    }

    // CRC32 vector, FLASH ACR+KEYR, GPIO MODER/ODR+clear, EXTI bank-1
    // IMR/RTSR/SWIER/PR, WWDG CR, VREFBUF store — through the map.
    // GPIO clear path differs by family (G4 BSRR@0x18, L4 BRR@0x28).
    fn core_readbacks(
        p: &Peripherals, sys: &crate::system::System, what: &str,
        moder_val: u32, odr_bit: u32, clear_off: u32, clear_val: u32,
    ) {
        // CRC @0x40023000: "1234" -> 0xA695C4AA (crc.rs canonical pin).
        p.write(sys, 0x4002_3000, 4, 0x3132_3334);
        assert_eq!(p.read(sys, 0x4002_3000, 4), 0xA695_C4AA,
            "{what} CRC32 vector through map");
        // FLASH @0x40022000 (G4/L4 seats): ACR mask 0x70F write/readback;
        // CR@0x14 LOCK31+OPTLOCK30 at reset; KEYR@0x08 two-key unlock
        // clears LOCK (flash.rs read_l4/g4 layer).
        p.write(sys, 0x4002_2000, 4, 0x705);
        assert_eq!(p.read(sys, 0x4002_2000, 4) & 0x70F, 0x705,
            "{what} FLASH ACR readback");
        assert_eq!(p.read(sys, 0x4002_2014, 4) & 0xC000_0000, 0xC000_0000,
            "{what} FLASH CR LOCK+OPTLOCK at reset");
        p.write(sys, 0x4002_2008, 4, 0x4567_0123); // KEYR key1
        p.write(sys, 0x4002_2008, 4, 0xCDEF_89AB); // KEYR key2
        assert_eq!(p.read(sys, 0x4002_2014, 4) & (1 << 31), 0,
            "{what} FLASH KEYR unlock clears LOCK");
        // GPIOB MODER/ODR readbacks + bit clear through the bus.
        p.write(sys, 0x4800_0400, 4, moder_val);
        assert_eq!(p.read(sys, 0x4800_0400, 4) & moder_val, moder_val,
            "{what} GPIOB MODER readback");
        p.write(sys, 0x4800_0414, 4, odr_bit);
        assert_eq!(p.read(sys, 0x4800_0414, 4) & odr_bit, odr_bit,
            "{what} GPIOB ODR readback");
        p.write(sys, 0x4800_0400 + clear_off, 4, clear_val);
        assert_eq!(p.read(sys, 0x4800_0414, 4) & odr_bit, 0,
            "{what} GPIOB ODR cleared via +{clear_off:#x}");
        // EXTI bank 1 (IMR1@0x00/RTSR1@0x08/SWIER1@0x10/PR1@0x14 — the
        // SVD seats on all three maps): mask+edge config readbacks,
        // SWIER latches PR1 gated by IMR1, PR1 w1c clears.
        p.write(sys, 0x4001_0400, 4, 1 << 5);
        assert_eq!(p.read(sys, 0x4001_0400, 4) & (1 << 5), 1 << 5,
            "{what} EXTI IMR1 readback");
        p.write(sys, 0x4001_0408, 4, 1 << 5);
        assert_eq!(p.read(sys, 0x4001_0408, 4) & (1 << 5), 1 << 5,
            "{what} EXTI RTSR1 readback");
        p.write(sys, 0x4001_0410, 4, 1 << 5); // SWIER1
        assert_ne!(p.read(sys, 0x4001_0414, 4) & (1 << 5), 0,
            "{what} EXTI PR1 latched by SWIER1");
        p.write(sys, 0x4001_0414, 4, 1 << 5); // PR1 w1c
        assert_eq!(p.read(sys, 0x4001_0414, 4) & (1 << 5), 0,
            "{what} EXTI PR1 w1c clears");
        // WWDG CR store (h742_h750_functional_readbacks precedent).
        p.write(sys, 0x4000_2C00, 4, 0xFF);
        assert_eq!(p.read(sys, 0x4000_2C00, 4) & 0xFF, 0xFF,
            "{what} WWDG CR readback");
        // VREFBUF @0x40010030 slot instance (SVD-claimed on all three
        // maps): CSR reset HIZ=0x2, ENVR|VRS store, CCR TRIM mask.
        {
            let mut b = slot(p, 0x4001_0030, "VREFBUF");
            let v = b.as_any_mut().downcast_mut::<vrefbuf::Vrefbuf>()
                .unwrap_or_else(|| panic!("{what} VREFBUF slot is a Vrefbuf"));
            assert_eq!(v.read(sys, 0x00), 0x2, "{what} VREFBUF CSR reset HIZ");
            v.write(sys, 0x00, 1 | (2 << 4)); // ENVR + VRS=2
            v.write(sys, 0x04, 0x2A); // CCR TRIM
            assert_eq!(v.read(sys, 0x00), 1 | (2 << 4), "{what} VREFBUF CSR store");
            assert_eq!(v.read(sys, 0x04), 0x2A, "{what} VREFBUF CCR TRIM store");
        }
    }

    // RNG entropy datapath through the map (h742_h750_rng pattern):
    // seeded pool word drains to DR on tick with SECS clear.
    fn rng_drain(p: &Peripherals, sys: &crate::system::System, what: &str) {
        rng::rng_clear_entropy();
        rng::rng_seed_entropy(&[0xCAFE_F00D]);
        p.write(sys, 0x5006_0800, 4, 1 << 2); // CR: RNGEN
        bump(100);
        {
            let mut b = slot(p, 0x5006_0800, "RNG");
            let r = b.as_any_mut().downcast_mut::<rng::Rng>()
                .unwrap_or_else(|| panic!("{what} RNG slot is an Rng"));
            r.tick(sys);
        }
        assert_eq!(p.read(sys, 0x5006_0808, 4), 0xCAFE_F00D,
            "{what} RNG DR drains seeded entropy through map");
        assert_eq!(p.read(sys, 0x5006_0804, 4) & (1 << 2), 0,
            "{what} RNG SECS clear on entropy");
        rng::rng_clear_entropy();
    }

    #[test]
    fn g491_g431_core_functional_readbacks() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491"),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431"),
        ] {
            let p = from_svd_file(svd);
            // GPIOB PB0: MODER=1, ODR bit0, BSRR@0x18 BR0 clear.
            core_readbacks(&p, &sys, what, 1, 1, 0x18, 1 << 16);
            rng_drain(&p, &sys, what);
            // UCPD1 CFG1 store (g431_fdcan_cordic_fmac_ucpd_claimed
            // precedent — the evidence that already upgraded G431).
            p.write(&sys, 0x4000_A000, 4, 0x8000_0001);
            assert_eq!(p.read(&sys, 0x4000_A000, 4), 0x8000_0001,
                "{what} UCPD1 CFG1 store through map");
        }
    }

    #[test]
    fn l432_core_functional_readbacks() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32l432.svd"));
        // GPIOB PB3 (Nucleo-32 LED pin of the existing L432 pin):
        // MODER=1<<6, ODR bit3, BRR@0x28 clear.
        core_readbacks(&p, &sys, "L432", 1 << 6, 1 << 3, 0x28, 1 << 3);
        rng_drain(&p, &sys, "L432");
        // FIREWALL @0x40011C00: documented register-store model —
        // reset 0 + SVD field masks (firewall.rs pin law).
        for off in [0x00u32, 0x04, 0x08, 0x0C, 0x10, 0x14, 0x20] {
            assert_eq!(p.read(&sys, 0x4001_1C00 + off, 4), 0,
                "L432 FIREWALL reset 0 at +{off:#x}");
            p.write(&sys, 0x4001_1C00 + off, 4, 0xFFFF_FFFF);
        }
        assert_eq!(p.read(&sys, 0x4001_1C00, 4), 0x00FF_FF00, "L432 FIREWALL CSSA ADD[23:8]");
        assert_eq!(p.read(&sys, 0x4001_1C04, 4), 0x003F_FF00, "L432 FIREWALL CSL LENG[21:8]");
        assert_eq!(p.read(&sys, 0x4001_1C10, 4), 0x0000_FFC0, "L432 FIREWALL VDSSA ADD[15:6]");
        assert_eq!(p.read(&sys, 0x4001_1C20, 4), 0x7, "L432 FIREWALL CR FPA|VDS|VDE");
    }

    // TIM3 counter/IRQ, ADC1 new-layout conversion (override sample),
    // DAC1 TEN-gated DOR, I2C1 new-layout NACK flow, SPI1 master
    // transfer — per chip through its own map.
    #[test]
    fn g4l4_tim_adc_dac_i2c_spi_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what, adc, dac) in [
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491", 0x5000_0000u32, 0x5000_0800u32),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431", 0x5000_0000u32, 0x5000_0800u32),
            (include_str!("../../../site/vendor/stm32l432.svd"), "L432", 0x5004_0000u32, 0x4000_7400u32),
        ] {
            let p = from_svd_file(svd);
            // TIM3 @0x40000400 (IRQ29 on all three SVDs): PSC/ARR/CCR1
            // readbacks, CEN + tick -> UIF + IRQ29 pend (tim.rs
            // g474_tim15 pattern through the slot).
            p.write(&sys, 0x4000_0400 + 0x28, 4, 0); // PSC
            p.write(&sys, 0x4000_0400 + 0x2C, 4, 3); // ARR
            p.write(&sys, 0x4000_0400 + 0x34, 4, 2); // CCR1
            assert_eq!(p.read(&sys, 0x4000_0400 + 0x2C, 4), 3, "{what} TIM3 ARR readback");
            assert_eq!(p.read(&sys, 0x4000_0400 + 0x34, 4), 2, "{what} TIM3 CCR1 readback");
            p.write(&sys, 0x4000_0400 + 0x0C, 4, 1); // DIER UIE
            p.write(&sys, 0x4000_0400, 4, 1); // CR1 CEN
            bump(100);
            {
                let mut b = slot(&p, 0x4000_0400, "TIM3");
                let t = b.as_any_mut().downcast_mut::<tim::Timer>()
                    .unwrap_or_else(|| panic!("{what} TIM3 slot is a Timer"));
                t.tick(&sys);
            }
            assert_ne!(p.read(&sys, 0x4000_0400 + 0x10, 4) & 1, 0, "{what} TIM3 UIF after tick");
            assert!(sys.p.nvic.borrow().irq_pending(29), "{what} TIM3 update pends IRQ29");
            // ADC1 new layout (ISR@0x00/CR@0x08/SQR3@0x38/DR@0x40):
            // CR reset 0x20000000 (SVD all three), override sample
            // converts into DR with EOC (adc.rs pin pattern).
            assert_eq!(p.read(&sys, adc + 0x08, 4), 0x2000_0000, "{what} ADC1 CR reset (SVD)");
            crate::system::adc_set_override("ADC1", 5, 0xABC);
            p.write(&sys, adc + 0x38, 4, 5); // SQR3: channel 5
            p.write(&sys, adc + 0x08, 4, 1 | (1 << 2)); // CR: ADEN|ADSTART
            bump(100);
            let _ = p.read(&sys, adc + 0x08, 4); // CR read drives conversion
            assert_ne!(p.read(&sys, adc + 0x00, 4) & (1 << 2), 0, "{what} ADC1 ISR EOC set");
            assert_eq!(p.read(&sys, adc + 0x40, 4), 0xABC, "{what} ADC1 DR sample through map");
            crate::system::adc_clear_override("ADC1", 5);
            // DAC1: TEN=0 DHR write loads DOR; TEN=1 stages until SWTRIG
            // (dac.rs ten_gates_dhr_write_update through the slot).
            p.write(&sys, dac, 4, 1); // CR EN1, TEN clear
            p.write(&sys, dac + 0x08, 4, 0xABC); // DHR12R1
            assert_eq!(p.read(&sys, dac + 0x2C, 4), 0xABC, "{what} DAC1 DOR1 loaded (TEN=0)");
            p.write(&sys, dac, 4, 1 | (1 << 2)); // TEN1 set
            p.write(&sys, dac + 0x08, 4, 0x123);
            assert_eq!(p.read(&sys, dac + 0x2C, 4), 0xABC, "{what} DAC1 DOR1 held (TEN=1)");
            p.write(&sys, dac + 0x04, 4, 1); // SWTRIG1
            assert_eq!(p.read(&sys, dac + 0x2C, 4), 0x123, "{what} DAC1 DOR1 converted on SWTRIG");
            // I2C1 new layout (CR1@0x00/TIMINGR@0x10/ISR@0x18/RXDR@0x24):
            // TIMINGR store, START to an unanswered address with
            // AUTOEND latches NACKF+STOPF and drops BUSY (i2c.rs
            // wb_write law through the slot).
            {
                let mut b = slot(&p, 0x4000_5400, "I2C1");
                assert!(b.as_any_mut().downcast_mut::<i2c::I2c>()
                    .unwrap_or_else(|| panic!("{what} I2C1 slot is an I2c")).wb_layout(),
                    "{what} I2C1 takes the TIMINGR/ISR layout");
            }
            p.write(&sys, 0x4000_5400, 4, 1); // CR1 PE
            assert_eq!(p.read(&sys, 0x4000_5400, 4) & 1, 1, "{what} I2C1 CR1 PE readback");
            p.write(&sys, 0x4000_5400 + 0x10, 4, 0x1234_5678); // TIMINGR
            assert_eq!(p.read(&sys, 0x4000_5400 + 0x10, 4), 0x1234_5678,
                "{what} I2C1 TIMINGR readback");
            // CR2: SADD=0x51<<1, NBYTES=1, AUTOEND, START.
            p.write(&sys, 0x4000_5400 + 0x04, 4, 0xA2 | (1 << 16) | (1 << 25) | (1 << 13));
            let isr = p.read(&sys, 0x4000_5400 + 0x18, 4);
            assert_ne!(isr & (1 << 4), 0, "{what} I2C1 ISR NACKF on unanswered address");
            assert_ne!(isr & (1 << 5), 0, "{what} I2C1 ISR STOPF after AUTOEND stop");
            assert_eq!(isr & (1 << 15), 0, "{what} I2C1 ISR BUSY dropped");
            assert_eq!(p.read(&sys, 0x4000_5400 + 0x04, 4) & (1 << 13), 0,
                "{what} I2C1 CR2 START self-cleared");
            // SPI1 F4-layout seats (CR1@0x00/CR2@0x04/SR@0x08/DR@0x0C):
            // CR stores, master DR write arms BSY for one byte-time,
            // no-device MISO reads 0xFF (spi.rs master path).
            p.write(&sys, 0x4001_3000, 4, (1 << 9) | (1 << 8) | (1 << 6) | (1 << 2));
            assert_eq!(p.read(&sys, 0x4001_3000, 4) & 0x344, 0x344,
                "{what} SPI1 CR1 SSM|SSI|SPE|MSTR readback");
            p.write(&sys, 0x4001_3000 + 4, 4, 1 << 2); // CR2 SSOE
            assert_eq!(p.read(&sys, 0x4001_3000 + 4, 4) & (1 << 2), 1 << 2,
                "{what} SPI1 CR2 readback");
            p.write(&sys, 0x4001_3000 + 0x0C, 4, 0xA5); // DR master write
            assert_ne!(p.read(&sys, 0x4001_3000 + 0x08, 4) & (1 << 7), 0,
                "{what} SPI1 SR BSY during byte time");
            bump(1000);
            assert_eq!(p.read(&sys, 0x4001_3000 + 0x08, 4) & (1 << 7), 0,
                "{what} SPI1 SR BSY clear after byte time");
            assert_eq!(p.read(&sys, 0x4001_3000 + 0x0C, 4) & 0xFF, 0xFF,
                "{what} SPI1 DR no-device MISO=0xFF");
        }
    }

    // RTC init handshake + calendar/BKP storage through the map
    // (rtc.rs pin patterns at the 0x40002800 seat on all three SVDs).
    #[test]
    fn g4l4_rtc_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491"),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431"),
            (include_str!("../../../site/vendor/stm32l432.svd"), "L432"),
        ] {
            let p = from_svd_file(svd);
            let rtc = 0x4000_2800u32;
            // Enter init mode (ISR INIT bit7): INITF mirrors it.
            p.write(&sys, rtc + 0x0C, 4, 1 << 7);
            let isr = p.read(&sys, rtc + 0x0C, 4);
            assert_ne!(isr & (1 << 7), 0, "{what} RTC INIT set");
            assert_ne!(isr & (1 << 6), 0, "{what} RTC INITF mirrors INIT");
            // Calendar writes in init mode + readback (BCD 12:30:50,
            // date 24-01-01: DT@0x04 = weekday/bitfields per model
            // verbatim store — readback is the rtc.rs TR/DR law).
            p.write(&sys, rtc, 4, 0x0012_3050); // TR
            p.write(&sys, rtc + 4, 4, 0x0001_2401); // DR
            assert_eq!(p.read(&sys, rtc, 4), 0x0012_3050, "{what} RTC TR readback in init");
            assert_eq!(p.read(&sys, rtc + 4, 4), 0x0001_2401, "{what} RTC DR readback in init");
            // Exit init: RSF re-latches on synchro (HAL wait shape).
            p.write(&sys, rtc + 0x0C, 4, p.read(&sys, rtc + 0x0C, 4) & !0xA0);
            let isr = p.read(&sys, rtc + 0x0C, 4);
            assert_eq!(isr & (1 << 7), 0, "{what} RTC INIT cleared");
            assert_ne!(isr & (1 << 5), 0, "{what} RTC RSF re-latched after exit");
            // Backup registers: storage round-trip at the silicon
            // seats — G4 maps keep BKP0R.. in the TAMP block
            // (@0x40002400+0x100; RTC+0x50 is RTC_SR there and the
            // RTC slot span ends at SCR@0x5C), L432 keeps them in
            // the RTC block (@+0x50). Both assert BKP0 + BKP19.
            let bkp = if what == "L432" { rtc + 0x50 } else { 0x4000_2500 };
            p.write(&sys, bkp, 4, 0xDEAD_BEEF);
            p.write(&sys, bkp + 76, 4, 0x1234_5678);
            assert_eq!(p.read(&sys, bkp, 4), 0xDEAD_BEEF, "{what} BKP0 storage at silicon seat");
            assert_eq!(p.read(&sys, bkp + 76, 4), 0x1234_5678, "{what} BKP19 storage at silicon seat");
        }
    }

    // OPAMP stores on the G4 maps (COMP G4 compare is NOT asserted
    // here: the g4_layout flip detector keys on COMP_C7CSR, which
    // the 4-comparator G491/G431 SVDs lack — the model seats WB
    // fields on the G4-field block; see the lane report).
    #[test]
    fn g4_opamp_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491"),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431"),
        ] {
            let p = from_svd_file(svd);
            {
                let mut b = slot(&p, 0x4001_0200, "COMP");
                assert!(b.as_any_mut().downcast_mut::<comp::Comp>().is_some(),
                    "{what} COMP slot claims (layout flip absent — held, see report)");
            }
            // OPAMP @0x40010300: OPAMP1_CSR EN|PGA_GAIN=2 store (both
            // fields silicon-defined per the G491/G431 SVDs and kept
            // by the model's CSR mask) + OPAMP1_TCMR@0x18 store.
            p.write(&sys, 0x4001_0300, 4, 1 | (2 << 14));
            assert_eq!(p.read(&sys, 0x4001_0300, 4), 1 | (2 << 14),
                "{what} OPAMP1 CSR EN|PGA_GAIN store through map");
            p.write(&sys, 0x4001_0318, 4, 0x1F); // OPAMP1_TCMR seat
            assert_eq!(p.read(&sys, 0x4001_0318, 4), 0x1F,
                "{what} OPAMP1 TCMR store through map");
        }
    }

    #[test]
    fn l432_comp_opamp_through_map() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32l432.svd"));
        {
            let mut b = slot(&p, 0x4001_0200, "COMP");
            assert!(!b.as_any_mut().downcast_mut::<comp::Comp>()
                .unwrap_or_else(|| panic!("L432 COMP slot is a Comp")).g4_layout(),
                "L432 COMP keeps the WB/L4 layout (no G4 flip)");
        }
        // DAC1_OUT1 (L4 DAC @0x40007400) 0x800 on the minus side;
        // COMP1 INPSEL=2 (PA1): low -> 0, high -> 1
        // (comp.rs dac_out1_vs_pin_compare_is_real through the map).
        p.write(&sys, 0x4000_7400, 4, 1);
        p.write(&sys, 0x4000_7408, 4, 0x800);
        let csr = 1 | (7 << 4) | (2 << 7) | (2 << 25); // EN, INM=(2,7), INPSEL=2
        p.write(&sys, 0x4001_0200, 4, csr);
        assert_eq!(p.read(&sys, 0x4001_0200, 4) >> 30, 0,
            "L432 COMP1 PA1 low vs DAC_OUT1 0x800: VALUE=0");
        sys.p.gpio.borrow_mut().set_input_pin(0, 1, true);
        assert_eq!(p.read(&sys, 0x4001_0200, 4) >> 30, 1,
            "L432 COMP1 PA1 high vs DAC_OUT1 0x800: VALUE=1");
        sys.p.gpio.borrow_mut().set_input_pin(0, 1, false);
        p.write(&sys, 0x4000_7400, 4, 0);
        // OPAMP @0x40007800 L4 masked mode: OPAMP1 keeps OPA_RANGE
        // (bit31) + 0x77FF defined bits (opamp.rs l4_mask_mode).
        p.write(&sys, 0x4000_7800, 4, 0xFFFF_FFFF);
        assert_eq!(p.read(&sys, 0x4000_7800, 4), 0x8000_77FF,
            "L432 OPAMP1 CSR stores L4 mask incl. OPA_RANGE");
    }

    // FDCAN1 loopback round-trip on the G4 maps (fdcan.rs
    // fd_dlc_mapping_loopback_roundtrip shape at the SVD seats:
    // node @0x40006400, message RAM @0x4000A400 on both SVDs).
    #[test]
    fn g4_fdcan_loopback_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491"),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431"),
        ] {
            fdcan::fdcan_clear_staged();
            let p = from_svd_file(svd);
            let (f1, ram) = (0x4000_6400u32, 0x4000_A400u32);
            {
                let mut b = slot(&p, f1, "FDCAN1");
                assert!(b.as_any_mut().downcast_mut::<fdcan::Fdcan>()
                    .is_some(), "{what} FDCAN1 slot is an Fdcan");
            }
            assert_eq!(p.read(&sys, f1, 4), 0x3321_0001, "{what} FDCAN1 CREL");
            assert_eq!(p.read(&sys, f1 + 4, 4), 0x8765_4321, "{what} FDCAN1 ENDN");
            assert_eq!(p.read(&sys, f1 + 0x18, 4) & 1, 1, "{what} FDCAN1 CCCR.INIT at reset");
            // NBTP/DBTP stores in INIT (fdcan.rs write_reg seats).
            p.write(&sys, f1 + 0x1C, 4, 0x0007_0C06); // NBTP
            assert_eq!(p.read(&sys, f1 + 0x1C, 4), 0x0007_0C06, "{what} FDCAN1 NBTP readback");
            p.write(&sys, f1 + 0x0C, 4, 0x0000_1342); // DBTP
            assert_eq!(p.read(&sys, f1 + 0x0C, 4), 0x0000_1342, "{what} FDCAN1 DBTP readback");
            // Loopback: leave INIT, TEST.LBCK, standard list filter
            // id 0x123 -> FIFO0, TX buffer 0 "PING", TXBAR, arbitrate.
            p.write(&sys, f1 + 0x18, 4, 0); // CCCR: leave INIT
            p.write(&sys, f1 + 0x10, 4, 1 << 4); // TEST.LBCK
            p.write(&sys, ram, 4, (1 << 30) | (1 << 27) | (0x123 << 16) | 0x123);
            let at = ram + 158 * 4;
            p.write(&sys, at, 4, 0x123 << 18);
            p.write(&sys, at + 4, 4, 4 << 16); // DLC=4
            p.write(&sys, at + 8, 4, 0x474E_4950); // "PING" LE
            p.write(&sys, f1 + 0xCC, 4, 1); // TXBAR buf0
            assert_eq!(p.read(&sys, f1 + 0xC8, 4) & 1, 1, "{what} FDCAN1 TXBRP pending");
            bump(200_000);
            fdcan::arbitrate_in(&sys, &p);
            assert_eq!(p.read(&sys, f1 + 0xC8, 4) & 1, 0, "{what} FDCAN1 TX completes");
            assert_ne!(p.read(&sys, f1 + 0x50, 4) & (1 << 7), 0, "{what} FDCAN1 IR.TC set");
            assert_eq!(p.read(&sys, f1 + 0x90, 4) & 0xF, 1, "{what} FDCAN1 RXF0S F0FL=1 (loopback)");
            let rx0 = ram + 44 * 4;
            assert_eq!(p.read(&sys, rx0, 4) >> 18, 0x123, "{what} FDCAN1 RX element ID");
            assert_eq!((p.read(&sys, rx0 + 4, 4) >> 16) & 0xF, 4, "{what} FDCAN1 RX DLC=4");
            assert_eq!(p.read(&sys, rx0 + 8, 4), 0x474E_4950, "{what} FDCAN1 RX data PING");
            p.write(&sys, f1 + 0x94, 4, 0); // RXF0A ack element 0
            assert_eq!(p.read(&sys, f1 + 0x90, 4) & 0xF, 0, "{what} FDCAN1 FIFO0 drained on ack");
            fdcan::fdcan_clear_staged();
        }
    }

    // L432 bxCAN (CAN1 @0x40006400, no FDCAN silicon): internal
    // loopback self-delivery through the map (can.rs
    // loopback_delivers_only_to_sender shape, single node).
    #[test]
    fn l432_bxcan_loopback_through_map() {
        let sys = crate::system::WasmSystem::new_svd(
            include_str!("../../../site/vendor/stm32l432.svd"));
        let p = &sys.p;
        let base = 0x4000_6400u32;
        {
            let mut b = slot(p, base, "CAN1");
            assert!(b.as_any_mut().downcast_mut::<can::Can>().is_some(),
                "L432 CAN1 slot is a bxCAN Can");
        }
        // Pass-all filter bank 0 (mask mode, FIFO0), CAN2SB=14 kept.
        p.write(&sys, base + 0x200, 4, (14 << 8) | 1); // FMR FINIT
        p.write(&sys, base + 0x204, 4, 0); // FM1R mask mode
        p.write(&sys, base + 0x20C, 4, 0xFFFF_FFFF); // FS1R 32-bit
        p.write(&sys, base + 0x214, 4, 0); // FFA1R FIFO0
        p.write(&sys, base + 0x240, 4, 0); // filter0 id
        p.write(&sys, base + 0x244, 4, 0); // filter0 mask = pass all
        p.write(&sys, base + 0x21C, 4, 1); // FA1R bank0 active
        p.write(&sys, base + 0x200, 4, 14 << 8); // leave FINIT
        p.write(&sys, base + 0x014, 4, 0x7F); // IER all
        assert_eq!(p.read(&sys, base + 0x240, 4), 0, "L432 CAN1 filter0 ID readback");
        // BTR write (LBKM requested). NOTE: the model's BTR write
        // mask (can.rs 0x3FFF_FFFF) drops LBKM/SILBK on store — a
        // pre-existing model defect vs silicon; not asserted here.
        // On this single-node map the delivery asserts below prove
        // the filter/TX/RX datapath either way.
        p.write(&sys, base + 0x01C, 4, 1 << 30); // BTR LBKM loopback request
        // TX mailbox 0: id 0x123, "CANLOOP!".
        p.write(&sys, base + 0x184, 4, 8); // TDTR0 DLC=8
        p.write(&sys, base + 0x188, 4, 0x4C4E_4143); // TDLR0 "CANL" LE
        p.write(&sys, base + 0x18C, 4, 0x2150_4F4F); // TDHR0 "OOP!" LE
        assert_eq!(p.read(&sys, base + 0x184, 4), 8, "L432 CAN1 TDTR0 DLC readback");
        assert_eq!(p.read(&sys, base + 0x188, 4), 0x4C4E_4143, "L432 CAN1 TDLR0 readback");
        p.write(&sys, base + 0x180, 4, (0x123 << 21) | 1); // TIR0 TXRQ
        can::arbitrate_bus(&sys);
        assert_eq!(p.read(&sys, base + 0x00C, 4) & 0x3, 1, "L432 CAN1 loopback self-delivery");
        assert_eq!((p.read(&sys, base + 0x1B0, 4) >> 21) & 0x7FF, 0x123,
            "L432 CAN1 RX id 0x123");
        assert_ne!(p.read(&sys, base + 0x008, 4) & (1 << 16), 0,
            "L432 CAN1 loopback TX completes (TSR TME0)");
    }

    // CORDIC sin + FMAC FIR datapaths (G4 maps), by their model pin
    // sequences at the SVD seats.
    #[test]
    fn g4_cordic_fmac_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491"),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431"),
        ] {
            let p = from_svd_file(svd);
            // CORDIC @0x40020C00: FUNC=sin (CSR@0x00=1), WDATA q31(0.5)
            // -> RDATA ~= sin(0.5) (cordic.rs sin_cos_match_libm).
            let q31 = |v: f64| (v * 2147483648.0) as i32 as u32;
            p.write(&sys, 0x4002_0C00, 4, 1);
            p.write(&sys, 0x4002_0C04, 4, q31(0.5));
            assert_ne!(p.read(&sys, 0x4002_0C00, 4) & (1 << 31), 0,
                "{what} CORDIC RRDY after arg");
            let got = p.read(&sys, 0x4002_0C08, 4) as i32 as f64 / 2147483648.0;
            assert!((got - 0.5f64.sin()).abs() < 1e-6,
                "{what} CORDIC sin(0.5)={got} vs {}", 0.5f64.sin());
            // FMAC @0x40021400: FIR coeffs [1,1] (P=2) x samples
            // [1,2,3] (Q=3) -> [1,3,5,3] (fmac.rs fir_convolution_exact).
            p.write(&sys, 0x4002_140C, 4, 2 | (3 << 8)); // PARAM P=2 Q=3
            for v in [1u32, 1, 1, 2, 3] {
                p.write(&sys, 0x4002_1418, 4, v); // WINPUT
            }
            assert_ne!(p.read(&sys, 0x4002_1414, 4) & (1 << 1), 0,
                "{what} FMAC X1FULL after P words");
            p.write(&sys, 0x4002_140C, 4, (1 << 31) | 2 | (3 << 8)); // START
            let mut out = Vec::new();
            for _ in 0..4 {
                out.push((p.read(&sys, 0x4002_141C, 4) as u16 as i16) as i32);
            }
            assert_eq!(out, vec![1, 3, 5, 3], "{what} FMAC FIR convolution through map");
            assert_ne!(p.read(&sys, 0x4002_1414, 4) & 1, 0,
                "{what} FMAC YEMPTY after drain");
        }
    }

    // LPTIM1 counter advance/CMP+ARR matches (lptim.rs pin shape) and
    // DMA1 MEM2MEM channel staging (dma.rs f1_channel pin shape; the
    // G4/L4 DMA1 F1-layout flip) — plus the DMAMUX C1CR store on G4.
    #[test]
    fn g4l4_lptim_dma_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what, dmamux) in [
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491", true),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431", true),
            (include_str!("../../../site/vendor/stm32l432.svd"), "L432", false),
        ] {
            let p = from_svd_file(svd);
            // LPTIM1 @0x40007C00: ARR=9 CMP=5, CMPM at CNT==CMP,
            // ARR wrap to 0, ICR clears (CMPM=1<<0 ARRM=1<<1).
            assert_eq!(p.read(&sys, 0x4000_7C18, 4), 1, "{what} LPTIM1 ARR reset = 1 (SVD)");
            p.write(&sys, 0x4000_7C18, 4, 9);
            p.write(&sys, 0x4000_7C14, 4, 5);
            p.write(&sys, 0x4000_7C08, 4, 0x3); // IER CMPM|ARRM
            p.write(&sys, 0x4000_7C04, 4, (1 << 3) | (1 << 4)); // ICR CMPOK|ARROK
            p.write(&sys, 0x4000_7C10, 4, 1 | (1 << 2)); // CR ENABLE|CNTSTRT
            bump(7);
            {
                let mut b = slot(&p, 0x4000_7C00, "LPTIM1");
                b.tick(&sys);
            }
            assert_eq!(p.read(&sys, 0x4000_7C1C, 4), 7, "{what} LPTIM1 CNT advanced 7");
            let isr = p.read(&sys, 0x4000_7C00, 4);
            assert_ne!(isr & (1 << 0), 0, "{what} LPTIM1 CMPM set at CNT==CMP");
            assert_eq!(isr & (1 << 1), 0, "{what} LPTIM1 ARRM clear before wrap");
            bump(3);
            {
                let mut b = slot(&p, 0x4000_7C00, "LPTIM1");
                b.tick(&sys);
            }
            assert_eq!(p.read(&sys, 0x4000_7C1C, 4), 0, "{what} LPTIM1 CNT wrapped to 0");
            assert_ne!(p.read(&sys, 0x4000_7C00, 4) & (1 << 1), 0,
                "{what} LPTIM1 ARRM set at wrap");
            p.write(&sys, 0x4000_7C04, 4, 0x3); // ICR clears CMPM|ARRM
            assert_eq!(p.read(&sys, 0x4000_7C00, 4) & 0x3, 0, "{what} LPTIM1 ICR clears flags");
            // DMA1 ch1 MEM2MEM staging (F1 channel seats): CPAR/CMAR/
            // CNDTR/CCR writes stage one MemCopy transfer with live
            // CCR/CNDTR readback pre-TC.
            {
                let mut b = slot(&p, 0x4002_0000, "DMA1");
                assert!(b.as_any_mut().downcast_mut::<dma::Dma>()
                    .unwrap_or_else(|| panic!("{what} DMA1 slot is a Dma")).f1_layout(),
                    "{what} DMA1 takes the F1 channel layout");
            }
            p.write(&sys, 0x4002_0010, 4, 0x2000_0100); // CPAR
            p.write(&sys, 0x4002_0014, 4, 0x2000_0200); // CMAR
            p.write(&sys, 0x4002_000C, 4, 16); // CNDTR
            let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | (1 << 1) | 1;
            p.write(&sys, 0x4002_0008, 4, ccr); // MEM2MEM|32b|MINC|TCIE|EN
            let t = sys.take_pending_dma_transfer(0)
                .unwrap_or_else(|| panic!("{what} DMA1 EN must stage one transfer"));
            assert_eq!(t.direction, crate::system::DmaDir::MemCopy, "{what} DMA1 MEM2MEM staged");
            assert_eq!(t.stream_idx, 0, "{what} DMA1 ch1 staged");
            assert_eq!((t.src, t.dst), (0x2000_0100, 0x2000_0200), "{what} DMA1 src/dst staged");
            assert_eq!((t.size, t.p_size), (64, 4), "{what} DMA1 16x32-bit staged");
            assert!(!t.pinc && !t.peripheral, "{what} DMA1 mem2mem flags staged");
            assert_eq!(p.read(&sys, 0x4002_0008, 4), ccr, "{what} DMA1 CCR readback pre-TC");
            assert_eq!(p.read(&sys, 0x4002_000C, 4), 16, "{what} DMA1 CNDTR readback pre-TC");
            if dmamux {
                // DMAMUX @0x40020800 C1CR store masks (dmamux.rs pin):
                // DMAREQ_ID[6:0] stores, reserved bits drop.
                assert_eq!(p.read(&sys, 0x4002_0800, 4), 0, "{what} DMAMUX C0CR reset 0");
                p.write(&sys, 0x4002_0804, 4, 0xFFFF_FFFF);
                let r = p.read(&sys, 0x4002_0804, 4);
                assert_eq!(r & 0x7F, 0x7F, "{what} DMAMUX C1CR DMAREQ_ID stores");
                assert_eq!(r & (1 << 7), 0, "{what} DMAMUX C1CR reserved bit7 dropped");
                assert_eq!(r >> 27, 0, "{what} DMAMUX C1CR SYNC_ID is 3 bits");
            }
        }
    }

    // AES-128 ECB openssl vector through the WB-seat Cryp on the
    // G431/L432 AES slots (cryp.rs wb_aes128_ecb_vector law:
    // KEYR LSB-first @0x10, CR EN @0x00, DINR@0x08, DOUTR@0x0C).
    #[test]
    fn g431_l432_cryp_aes_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431"),
            (include_str!("../../../site/vendor/stm32l432.svd"), "L432"),
        ] {
            let p = from_svd_file(svd);
            {
                let mut b = slot(&p, 0x5006_0000, "AES");
                let c = b.as_any_mut().downcast_mut::<cryp::Cryp>()
                    .unwrap_or_else(|| panic!("{what} AES slot is a Cryp"));
                assert!(c.wb_layout(), "{what} AES slot flips to the WB layout");
            }
            let key = [0x2b7e1516u32, 0x28aed2a6, 0xabf71588, 0x09cf4f3c];
            let pt = [0x6bc1bee2u32, 0x2e409f96, 0xe93d7e11, 0x739172a4];
            let ct = [0x6ce7e133u32, 0xbe1a23da, 0xff495b40, 0x88ecd4d0];
            for (i, &k) in key.iter().rev().enumerate() { // LSB-first KEYR0..
                p.write(&sys, 0x5006_0000 + 0x10 + 4 * i as u32, 4, k);
            }
            p.write(&sys, 0x5006_0000, 4, 1); // CR EN, AES ECB
            for &w in &pt {
                p.write(&sys, 0x5006_0000 + 0x08, 4, w); // DINR
            }
            assert_eq!(p.read(&sys, 0x5006_0000 + 0x04, 4) & 1, 1,
                "{what} AES SR CCF set at completion");
            let mut got = [0u32; 4];
            for g in got.iter_mut() {
                *g = p.read(&sys, 0x5006_0000 + 0x0C, 4); // DOUTR
            }
            assert_eq!(got, ct, "{what} AES-128 ECB vector through map (openssl)");
        }
    }

    // USB_FS_device (F1-style CNTR/ISTR/PMA model) smoke on the G4
    // maps: EP0R reset readback via the bus, EP0 init + SETUP
    // injection on the slot instance (PMA window @+0x400 per
    // RM0440 — the slot span excludes PMA, so PMA cells are driven
    // offset-based on the object, registers via the bus), then
    // EPR0/ISTR readback via the bus (usb_wb.rs setup pin shape).
    #[test]
    fn g4_usb_wb_smoke_through_maps() {
        fn r16(u: &mut usb_wb::UsbWb, sys: &crate::system::System, off: u32) -> u16 {
            let w = u.read(sys, off & !3);
            ((w >> ((off & 2) * 8)) & 0xFFFF) as u16
        }
        fn w16(u: &mut usb_wb::UsbWb, sys: &crate::system::System, off: u32, v: u16) {
            let shift = (off & 2) * 8;
            let word = u.read(sys, off & !3);
            u.write(sys, off & !3, (word & !(0xFFFFu32 << shift)) | ((v as u32) << shift));
        }
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491"),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431"),
        ] {
            let p = from_svd_file(svd);
            let usb = 0x4000_5C00u32;
            assert_eq!(p.read(&sys, usb, 4) & 0xFFFF, 0x3220,
                "{what} USB EP0R reset readback via bus");
            let (epr0, istr) = {
                let mut b = slot(&p, usb, "USB_FS_device");
                let u = b.as_any_mut().downcast_mut::<usb_wb::UsbWb>()
                    .unwrap_or_else(|| panic!("{what} USB slot is a UsbWb"));
                assert_eq!(u.pma_off(), 0x400, "{what} USB PMA window at +0x400 (RM0440)");
                let pma = u.pma_off();
                // init_ep0 shape: BTABLE=0, EP0 TX@PMA 0x80 RX@PMA 0x40.
                w16(u, &sys, 0x50, 0);
                w16(u, &sys, pma + 0x00, (0x80 >> 1) << 1);
                w16(u, &sys, pma + 0x04, (0x40 >> 1) << 1);
                w16(u, &sys, pma + 0x06, 0);
                let cur = r16(u, &sys, 0x00);
                w16(u, &sys, 0x00, (cur & !(3 << 9) & !(3 << 4) & !(3 << 12)) | (1 << 9));
                w16(u, &sys, 0x40, 1 << 15); // CNTR CTRM
                u.inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00]);
                let e0 = r16(u, &sys, 0x00);
                assert_ne!(e0 & (1 << 15), 0, "{what} USB EPR0 CTR_RX after SETUP");
                assert_ne!(e0 & (1 << 11), 0, "{what} USB EPR0 SETUP after SETUP");
                assert_eq!(r16(u, &sys, pma + 0x40), 0x0680,
                    "{what} USB SETUP bytes land in PMA");
                (e0, r16(u, &sys, 0x44))
            };
            assert_eq!(p.read(&sys, usb, 4) & 0xFFFF, epr0 as u32,
                "{what} USB EPR0 readback via bus after SETUP");
            assert_eq!(p.read(&sys, usb + 0x44, 4) & 0xFFFF, istr as u32,
                "{what} USB ISTR readback via bus after SETUP");
            assert_ne!(istr & (1 << 15), 0, "{what} USB ISTR CTR set");
            assert_eq!(istr & 0xF, 0, "{what} USB ISTR EP_ID=0");
        }
    }

    // CRS register datapath on all three maps (CEN@5/SWSYNC@7 per
    // all three SVDs; CFGR reset 0x2022BB7F everywhere): CFGR mask
    // store, SWSYNC'd sync_event latches SYNCOKF/ESYNCF + FECAP,
    // ICR clears. (CR reset TRIM bits and the IRQ number are model
    // WB-seat residuals — not asserted here.)
    #[test]
    fn g4l4_crs_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what, base) in [
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491", 0x4000_2000u32),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431", 0x4000_2000u32),
            (include_str!("../../../site/vendor/stm32l432.svd"), "L432", 0x4000_6000u32),
        ] {
            let p = from_svd_file(svd);
            assert_eq!(p.read(&sys, base + 0x04, 4), 0x2022_BB7F,
                "{what} CRS CFGR reset (SVD)");
            p.write(&sys, base + 0x04, 4, 0xFFFF_FFFF);
            assert_eq!(p.read(&sys, base + 0x04, 4), 0xB7FF_FFFF,
                "{what} CRS CFGR stores defined bits only");
            p.write(&sys, base + 0x04, 4, 0x2022_BB7F); // restore RELOAD
            p.write(&sys, base, 4, (1 << 5) | (1 << 0) | (1 << 3)); // CEN|SYNCOKIE|ESYNCIE
            {
                let mut b = slot(&p, base, "CRS");
                let c = b.as_any_mut().downcast_mut::<crs::Crs>()
                    .unwrap_or_else(|| panic!("{what} CRS slot is a Crs"));
                c.sync_event(&sys);
            }
            let isr = p.read(&sys, base + 0x08, 4);
            assert_ne!(isr & (1 << 0), 0, "{what} CRS SYNCOKF latched");
            assert_ne!(isr & (1 << 3), 0, "{what} CRS ESYNCF latched");
            assert_eq!(isr >> 16, 0xBB7F, "{what} CRS FECAP = RELOAD (perfect lock)");
            p.write(&sys, base + 0x0C, 4, (1 << 0) | (1 << 3)); // ICR SYNCOKC|ESYNCC
            assert_eq!(p.read(&sys, base + 0x08, 4) & 0x9, 0,
                "{what} CRS ICR clears SYNCOKF/ESYNCF");
        }
    }

    // L432-only peripherals: SWPMI1 loopback echo flow, LCD
    // ENS/RDY + UDR update flow, TSC injected-count acquisition.
    #[test]
    fn l432_swpmi_lcd_tsc_through_map() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32l432.svd"));
        // SWPMI1 @0x40008800 (swpmi.rs reset_echo_and_flag_flow).
        let sw = 0x4000_8800u32;
        assert_eq!(p.read(&sys, sw + 0x0C, 4), 0x2C2, "L432 SWPMI ISR reset");
        assert_eq!(p.read(&sys, sw + 0x04, 4), 1, "L432 SWPMI BRR reset 1");
        p.write(&sys, sw + 0x1C, 4, 0xA5); // TDR while suspended
        assert_ne!(p.read(&sys, sw + 0x0C, 4) & (1 << 4), 0, "L432 SWPMI TXUNRF latched");
        p.write(&sys, sw + 0x10, 4, 1 << 4); // ICR clear TXUNRF
        assert_eq!(p.read(&sys, sw + 0x0C, 4) & (1 << 4), 0, "L432 SWPMI TXUNRF cleared");
        p.write(&sys, sw, 4, (1 << 5) | (1 << 3) | (1 << 4)); // SWPACT|TXMODE|LPBK
        let isr = p.read(&sys, sw + 0x0C, 4);
        assert_eq!(isr & (1 << 9), 0, "L432 SWPMI SUSP clears on SWPACT");
        assert_ne!(isr & (1 << 8), 0, "L432 SWPMI SRF latched on activation");
        p.write(&sys, sw + 0x1C, 4, 0xA5); // TDR -> LPBK echo
        assert_eq!(p.read(&sys, sw + 0x18, 4), 1, "L432 SWPMI RFL=1 after echo");
        assert_ne!(p.read(&sys, sw + 0x0C, 4) & (1 << 5), 0, "L432 SWPMI RXNE set");
        assert_eq!(p.read(&sys, sw + 0x20, 4), 0xA5, "L432 SWPMI RDR pops echo byte");
        {
            let mut b = slot(&p, sw, "SWPMI1");
            let s = b.as_any_mut().downcast_mut::<swpmi::Swpmi>()
                .unwrap_or_else(|| panic!("L432 SWPMI1 slot is a Swpmi"));
            s.inject_byte(&sys, 0x3C); // harness peer byte
        }
        assert_eq!(p.read(&sys, sw + 0x20, 4), 0x3C, "L432 SWPMI RDR pops peer byte");
        // LCD @0x40002400 (lcd.rs pin shapes): CR mask + ENS/RDY
        // follow LCDEN, RAM round-trip, UDR-protected RAM, tick
        // completes the update (UDD+SOF), CLR drops flags.
        let lcd = 0x4000_2400u32;
        let cr_mask = 1 | (1 << 1) | (0x7 << 2) | (0x3 << 5) | (1 << 7) | (1 << 8);
        p.write(&sys, lcd, 4, 0xFFFF_FFFF);
        assert_eq!(p.read(&sys, lcd, 4), cr_mask, "L432 LCD CR stores defined bits only");
        let sr = p.read(&sys, lcd + 0x08, 4);
        assert_ne!(sr & (1 << 0), 0, "L432 LCD SR ENS mirrors LCDEN");
        assert_ne!(sr & (1 << 4), 0, "L432 LCD SR RDY mirrors LCDEN");
        p.write(&sys, lcd + 0x04, 4, (1 << 1) | (1 << 3)); // FCR SOFIE|UDDIE
        p.write(&sys, lcd + 0x14, 4, 0xDEAD_BEEF); // RAM0
        assert_eq!(p.read(&sys, lcd + 0x14, 4), 0xDEAD_BEEF, "L432 LCD RAM0 round-trip");
        p.write(&sys, lcd + 0x08, 4, 1 << 2); // SR: request UDR update
        assert_ne!(p.read(&sys, lcd + 0x08, 4) & (1 << 2), 0, "L432 LCD UDR pending");
        p.write(&sys, lcd + 0x14, 4, 0xFFFF_FFFF); // protected while UDR=1
        assert_eq!(p.read(&sys, lcd + 0x14, 4), 0xDEAD_BEEF,
            "L432 LCD RAM write protected while UDR=1");
        {
            let mut b = slot(&p, lcd, "LCD");
            b.tick(&sys); // hardware completes the update
        }
        let sr = p.read(&sys, lcd + 0x08, 4);
        assert_eq!(sr & (1 << 2), 0, "L432 LCD UDR cleared at completion");
        assert_ne!(sr & (1 << 3), 0, "L432 LCD UDD set at completion");
        assert_ne!(sr & (1 << 1), 0, "L432 LCD SOF set at frame boundary");
        p.write(&sys, lcd + 0x0C, 4, (1 << 3) | (1 << 1)); // CLR UDDC|SOFC
        assert_eq!(p.read(&sys, lcd + 0x08, 4) & 0xA, 0, "L432 LCD CLR drops UDD/SOF");
        // TSC @0x40024000 (tsc.rs acquisition pin): enable groups
        // 1+3, inject counts, START latches counters + EOAF.
        let tsc = 0x4002_4000u32;
        p.write(&sys, tsc, 4, 1 << 0); // CR TSCE
        {
            let mut b = slot(&p, tsc, "TSC");
            let t = b.as_any_mut().downcast_mut::<tsc::Tsc>()
                .unwrap_or_else(|| panic!("L432 TSC slot is a Tsc"));
            t.set_group_count(1, 100);
            t.set_group_count(3, 200);
        }
        p.write(&sys, tsc + 0x30, 4, 0x5); // IOGCSR groups 1+3 enable
        p.write(&sys, tsc + 0x04, 4, 1 << 0); // IER EOAFIE
        p.write(&sys, tsc + 0x08, 4, 1 << 0); // ICR drop stale EOAF
        p.write(&sys, tsc, 4, (1 << 0) | (1 << 1)); // CR TSCE|START
        assert_ne!(p.read(&sys, tsc + 0x0C, 4) & (1 << 0), 0, "L432 TSC EOAF set at completion");
        assert_eq!(p.read(&sys, tsc, 4) & (1 << 1), 0, "L432 TSC START self-clears");
        assert_eq!(p.read(&sys, tsc + 0x34, 4), 100, "L432 TSC IOG1CR = injected count");
        assert_eq!(p.read(&sys, tsc + 0x3C, 4), 200, "L432 TSC IOG3CR = injected count");
        assert_eq!(p.read(&sys, tsc + 0x38, 4), 0, "L432 TSC disabled group untouched");
    }

    // L432 DFSDM sinc settling (constant ones -> +full-scale) and
    // QUADSPI indirect read from a registered flash image.
    #[test]
    fn l432_dfsdm_qspi_through_map() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32l432.svd"));
        // DFSDM @0x40016000 (dfsdm.rs constant_streams shape):
        // CH0 enable, FLT0 sinc3 FOSR=15, JCHGR ch0, JSWSTART.
        let d = 0x4001_6000u32;
        let sign24 = |v: u32| -> i32 { ((v & 0xFF_FFFF) << 8) as i32 >> 8 };
        p.write(&sys, d, 4, (1 << 31) | (1 << 7));
        p.write(&sys, d + 0x114, 4, (2 << 29) | (15 << 16)); // FLT0 FCR
        p.write(&sys, d + 0x110, 4, 1); // JCHGR channel 0
        p.write(&sys, d + 0x100, 4, 1 | (1 << 1)); // FLT0 CR1 DFEN|JSWSTART
        let feed = |p: &Peripherals, sys: &crate::system::System| {
            let mut b = slot(p, d, "DFSDM");
            let m = b.as_any_mut().downcast_mut::<dfsdm::Dfsdm>()
                .unwrap_or_else(|| panic!("L432 DFSDM slot is a Dfsdm"));
            m.feed_bits(sys, 0, u64::MAX, 16); // 16 ones bits = 1 conversion
        };
        feed(&p, &sys);
        assert_ne!(p.read(&sys, d + 0x108, 4) & 1, 0, "L432 DFSDM JEOCF set");
        let _ = p.read(&sys, d + 0x118, 4); // drain JEOCF
        for _ in 0..2 {
            p.write(&sys, d + 0x100, 4, 1);
            p.write(&sys, d + 0x100, 4, 1 | (1 << 1));
            feed(&p, &sys);
            let _ = p.read(&sys, d + 0x118, 4);
        }
        p.write(&sys, d + 0x100, 4, 1);
        p.write(&sys, d + 0x100, 4, 1 | (1 << 1));
        feed(&p, &sys);
        let jd = p.read(&sys, d + 0x118, 4); // JDATAR0
        let v = sign24(jd >> 8);
        assert!((8388607 - v).abs() <= 2, "L432 DFSDM ones settle at +FS (got {v})");
        assert_eq!(p.read(&sys, d + 0x108, 4) & 1, 0, "L432 DFSDM JEOCF clears on JDATAR read");
        // QUADSPI @0xA0001000 indirect read (qspi.rs pin shape):
        // image registered under the SVD name BEFORE map build.
        qspi::qspi_register_flash("QUADSPI", &[
            0x11u8, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC,
        ]);
        let p2 = from_svd_file(include_str!("../../../site/vendor/stm32l432.svd"));
        {
            let mut b = slot(&p2, 0xA000_1000, "QUADSPI");
            assert!(b.as_any_mut().downcast_mut::<qspi::Qspi>().is_some(),
                "L432 QUADSPI slot is a Qspi");
        }
        p2.write(&sys, 0xA000_1000, 4, 1); // CR EN
        p2.write(&sys, 0xA000_1000 + 0x18, 4, 0); // AR=0
        p2.write(&sys, 0xA000_1000 + 0x10, 4, 3); // DLR=3 (4 bytes)
        p2.write(&sys, 0xA000_1000 + 0x14, 4, (1 << 26) | (1 << 24) | 0xEB); // CCR read
        let sr = p2.read(&sys, 0xA000_1000 + 0x08, 4);
        assert_ne!(sr & (1 << 1), 0, "L432 QUADSPI TC set before DR drain");
        assert_eq!(sr & (1 << 5), 0, "L432 QUADSPI BUSY clear at completion");
        assert_eq!(p2.read(&sys, 0xA000_1000 + 0x20, 4), 0x4433_2211,
            "L432 QUADSPI indirect read word from flash image");
        qspi::qspi_clear_flash();
    }
}

#[cfg(test)]
mod g071seats_tests {
    use super::*;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    const G071: &str = include_str!("../../../site/vendor/stm32g071.svd");

    // G071 EXTI split-register seats through the G071 map
    // (stm32g071.svd EXTI @0x40021800: RTSR1@0x00, FTSR1@0x04,
    // SWIER1@0x08, RPR1@0x0C, FPR1@0x10, EXTICR1-4@0x60-0x6C,
    // IMR1@0x80, EMR1@0x84, IMR2@0x90, EMR2@0x94). Pre-fix the
    // canonical F4 seats served this block, so IMR1@0x80 read 0
    // (wave-2 probe-verified defect).
    #[test]
    fn g071_exti_g0_seats_through_map() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(G071);
        let b = 0x4002_1800u32; // EXTI (stm32g071.svd)
        p.write(&sys, b + 0x80, 4, 1 << 5); // IMR1 line5
        assert_eq!(p.read(&sys, b + 0x80, 4) & (1 << 5), 1 << 5,
            "G071 EXTI IMR1@0x80 readback");
        p.write(&sys, b + 0x00, 4, 1 << 5); // RTSR1 line5
        assert_eq!(p.read(&sys, b + 0x00, 4) & (1 << 5), 1 << 5,
            "G071 EXTI RTSR1@0x00 readback");
        p.write(&sys, b + 0x08, 4, 1 << 5); // SWIER1 line5
        assert_ne!(p.read(&sys, b + 0x0C, 4) & (1 << 5), 0,
            "G071 EXTI RPR1@0x0C latched by SWIER1");
        assert_ne!(p.read(&sys, b + 0x10, 4) & (1 << 5), 0,
            "G071 EXTI FPR1@0x10 latched by SWIER1");
        p.write(&sys, b + 0x0C, 4, 1 << 5); // RPR1 w1c
        assert_eq!(p.read(&sys, b + 0x0C, 4) & (1 << 5), 0,
            "G071 EXTI RPR1 w1c clears");
        p.write(&sys, b + 0x10, 4, 1 << 5); // FPR1 w1c
        assert_eq!(p.read(&sys, b + 0x10, 4) & (1 << 5), 0,
            "G071 EXTI FPR1 w1c clears");
        // F4 canonical seats are inert on this block: PR@0x14 absent.
        assert_eq!(p.read(&sys, b + 0x14, 4), 0,
            "G071 EXTI F4 PR seat@0x14 inert");
        // EXTICR1@0x60 storage (line1 port code B, 3-bit field @8).
        p.write(&sys, b + 0x60, 4, 1 << 8);
        assert_eq!(p.read(&sys, b + 0x60, 4) & (3 << 8), 1 << 8,
            "G071 EXTI EXTICR1@0x60 storage");
        // IMR2@0x90 storage (internal lines 32/33 at bits 0/1).
        p.write(&sys, b + 0x90, 4, 0x2);
        assert_eq!(p.read(&sys, b + 0x90, 4) & 0x2, 0x2,
            "G071 EXTI IMR2@0x90 storage");
    }

    // v8m EXTI split-register seats through all 7 v8m maps (SVD
    // census .pw-scratch/v8mexti/census.txt): RTSR1/FTSR1/SWIER1
    // @0x00-0x08, split RPR1/FPR1@0x0C/0x10 (w1c), SECCFGR1/
    // PRIVCFGR1@0x14/0x18, bank2 group@0x20-0x38 + IMR2@0x90 (H5/L5/N6
    // only; U5 has no bank2), bank3 group@0x40-0x58 + IMR3@0xA0 (N6
    // only), EXTICR1-4@0x60-0x6C (8-bit port code per line), IMR1
    // @0x80. Per-line IRQs: EXTI0 = 11 (U5/H5/L5) / 20 (N6). The
    // SEC_* secure alias (base+0x10000000) mirrors the NS instance
    // via sec_window. Pre-fix no flip fires on these maps (bare
    // IMR1/RPR1 names miss the EXTI_-prefixed U5/H5/N6 spellings,
    // and L5 must not take the grouped-IRQ G0 flip), so the
    // canonical F4 seats serve IMR@0x00/PR@0x14 and IMR1@0x80 reads 0.
    #[test]
    fn v8m_exti_split_seats_through_maps() {
        // (what, svd, exti base, EXTI0 irq, bank2 defined bit, bank2, bank3)
        let chips: [(&str, &'static str, u32, i32, u32, bool, bool); 7] = [
            ("U575", include_str!("../../../site/vendor/stm32u575.svd"), 0x4602_2000, 11, 0, false, false),
            ("U585", include_str!("../../../site/vendor/stm32u585.svd"), 0x4602_2000, 11, 0, false, false),
            ("H563", include_str!("../../../site/vendor/stm32h563.svd"), 0x4402_2000, 11, 14, true, false),
            ("H573", include_str!("../../../site/vendor/stm32h573.svd"), 0x4402_2000, 11, 14, true, false),
            ("L552", include_str!("../../../site/vendor/stm32l552.svd"), 0x4002_F400, 11, 3, true, false),
            ("L562", include_str!("../../../site/vendor/stm32l562.svd"), 0x4002_F400, 11, 3, true, false),
            ("N657", include_str!("../../../site/vendor/stm32n657.svd"), 0x4602_5000, 20, 7, true, true),
        ];
        for &(what, svd, b, irq0, b2bit, bank2, bank3) in &chips {
            let sys = crate::system::test_dummy_system();
            let p = from_svd_file(svd);
            let rd = |a: u32| p.read(&sys, a, 4);
            let wr = |a: u32, v: u32| p.write(&sys, a, 4, v);
            // IMR1@0x80 (not the F4 IMR seat @0x00, which is RTSR1 here).
            wr(b + 0x80, (1 << 5) | (1 << 6));
            assert_eq!(rd(b + 0x80) & ((1 << 5) | (1 << 6)), (1 << 5) | (1 << 6),
                "{what} EXTI IMR1@0x80 readback");
            wr(b + 0x00, 1 << 5); // RTSR1 line5
            assert_eq!(rd(b + 0x00) & (1 << 6), 0, "{what} RTSR1@0x00 has no IMR bit6");
            assert_eq!(rd(b + 0x00) & (1 << 5), 1 << 5, "{what} EXTI RTSR1@0x00 readback");
            wr(b + 0x04, 1 << 5); // FTSR1
            assert_eq!(rd(b + 0x04) & (1 << 5), 1 << 5, "{what} EXTI FTSR1@0x04 readback");
            // EMR1@0x84 storage.
            wr(b + 0x84, 1 << 5);
            assert_eq!(rd(b + 0x84) & (1 << 5), 1 << 5, "{what} EXTI EMR1@0x84 readback");
            // SWIER1@0x08 gated by IMR1 latches BOTH split pendings
            // and pends the per-line vector (irq0+5), never the F4
            // grouped vectors (23 for line5) or the G0 groups (7).
            wr(b + 0x08, 1 << 5);
            assert_ne!(rd(b + 0x0C) & (1 << 5), 0, "{what} EXTI RPR1@0x0C latched by SWIER1");
            assert_ne!(rd(b + 0x10) & (1 << 5), 0, "{what} EXTI FPR1@0x10 latched by SWIER1");
            assert!(sys.p.nvic.borrow().irq_pending(irq0 + 5),
                "{what} EXTI line5 pends per-line IRQ{}", irq0 + 5);
            assert!(!sys.p.nvic.borrow().irq_pending(23), "{what} no F4 EXTI9_5 IRQ23");
            assert!(!sys.p.nvic.borrow().irq_pending(7), "{what} no G0 EXTI4_15 IRQ7");
            // Split pendings clear independently (w1c).
            wr(b + 0x0C, 1 << 5); // RPR1 w1c
            assert_eq!(rd(b + 0x0C) & (1 << 5), 0, "{what} RPR1 w1c clears");
            assert_ne!(rd(b + 0x10) & (1 << 5), 0, "{what} FPR1 survives RPR1 w1c");
            wr(b + 0x10, 1 << 5); // FPR1 w1c
            assert_eq!(rd(b + 0x10) & (1 << 5), 0, "{what} FPR1 w1c clears");
            // SECCFGR1@0x14 is storage here — the F4 PR seat write
            // must NOT clear pendings. Re-pend, write 0x14, RPR stays.
            wr(b + 0x08, 1 << 5);
            wr(b + 0x14, 1 << 5); // SECCFGR1
            assert_eq!(rd(b + 0x14) & (1 << 5), 1 << 5, "{what} SECCFGR1@0x14 storage");
            assert_ne!(rd(b + 0x0C) & (1 << 5), 0, "{what} F4 PR-seat write does not clear RPR1");
            wr(b + 0x0C, 1 << 5);
            wr(b + 0x10, 1 << 5);
            // EXTICR2@0x64: line5 is byte lane 1, port code PB=1.
            wr(b + 0x64, 1 << 8);
            assert_eq!(rd(b + 0x64) & (0xFF << 8), 1 << 8, "{what} EXTICR2@0x64 line5<PB");
            // Bank 2 (lines 32-57): trigger/pending group @0x20-0x30,
            // IMR2@0x90. Absent on U5 (reserved reads 0).
            if bank2 {
                wr(b + 0x90, 1 | (1 << b2bit)); // IMR2: IM32 + defined line
                assert_eq!(rd(b + 0x90) & (1 | (1 << b2bit)), 1 | (1 << b2bit),
                    "{what} EXTI IMR2@0x90 readback");
                wr(b + 0x20, 1 << b2bit); // RTSR2
                assert_eq!(rd(b + 0x20) & (1 << b2bit), 1 << b2bit,
                    "{what} EXTI RTSR2@0x20 readback");
                wr(b + 0x28, 1 << b2bit); // SWIER2 gated by IMR2
                assert_ne!(rd(b + 0x2C) & (1 << b2bit), 0, "{what} RPR2 latched by SWIER2");
                assert_ne!(rd(b + 0x30) & (1 << b2bit), 0, "{what} FPR2 latched by SWIER2");
                wr(b + 0x2C, 1 << b2bit); // RPR2 w1c
                assert_eq!(rd(b + 0x2C) & (1 << b2bit), 0, "{what} RPR2 w1c clears");
                wr(b + 0x30, 1 << b2bit); // FPR2 w1c
                assert_eq!(rd(b + 0x30) & (1 << b2bit), 0, "{what} FPR2 w1c clears");
            } else {
                wr(b + 0x90, 1);
                assert_eq!(rd(b + 0x90), 0, "{what} no IMR2 silicon (U5 bank1 only)");
            }
            // Bank 3 (lines 64-77): N6 only.
            if bank3 {
                wr(b + 0xA0, 1 << 2); // IMR3 IM66
                assert_eq!(rd(b + 0xA0) & (1 << 2), 1 << 2, "{what} EXTI IMR3@0xA0 readback");
                wr(b + 0x40, 1 << 2); // RTSR3
                assert_eq!(rd(b + 0x40) & (1 << 2), 1 << 2, "{what} EXTI RTSR3@0x40 readback");
                wr(b + 0x48, 1 << 2); // SWIER3 gated by IMR3
                assert_ne!(rd(b + 0x4C) & (1 << 2), 0, "{what} RPR3 latched by SWIER3");
                assert_ne!(rd(b + 0x50) & (1 << 2), 0, "{what} FPR3 latched by SWIER3");
                wr(b + 0x4C, 1 << 2); // RPR3 w1c
                assert_eq!(rd(b + 0x4C) & (1 << 2), 0, "{what} RPR3 w1c clears");
            } else {
                wr(b + 0xA0, 1);
                assert_eq!(rd(b + 0xA0), 0, "{what} no IMR3 silicon");
            }
            // SEC_* secure alias mirrors the NS instance (sec_window:
            // slot-miss at +0x10000000 retries at the NS base).
            wr(b + 0x1000_0000 + 0x80, 1 << 7);
            assert_eq!(rd(b + 0x80) & (1 << 7), 1 << 7,
                "{what} SEC_EXTI alias IMR1 write lands on NS instance");
        }
    }

    // The v8m EXTI flip engages on all 7 v8m maps (and NOT the G0
    // grouped flip), stays OFF on F407 (canonical) and G071 (G0
    // grouped owns it — no SECCFGR1 there).
    #[test]
    fn v8m_exti_flip_engages_and_canonical_maps_stay() {
        let chips: [(&str, &'static str, u32); 7] = [
            ("U575", include_str!("../../../site/vendor/stm32u575.svd"), 0x4602_2000),
            ("U585", include_str!("../../../site/vendor/stm32u585.svd"), 0x4602_2000),
            ("H563", include_str!("../../../site/vendor/stm32h563.svd"), 0x4402_2000),
            ("H573", include_str!("../../../site/vendor/stm32h573.svd"), 0x4402_2000),
            ("L552", include_str!("../../../site/vendor/stm32l552.svd"), 0x4002_F400),
            ("L562", include_str!("../../../site/vendor/stm32l562.svd"), 0x4002_F400),
            ("N657", include_str!("../../../site/vendor/stm32n657.svd"), 0x4602_5000),
        ];
        for &(what, svd, base) in &chips {
            let p = from_svd_file(svd);
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("{what} EXTI slot"));
            let mut b = slot.peripheral.borrow_mut();
            let e = b.as_any_mut().downcast_mut::<exti::Exti>().expect("EXTI slot type");
            assert!(e.v8m_layout(), "{what} EXTI v8m_layout engaged");
            assert!(!e.g0_layout(), "{what} EXTI must not take the G0 grouped flip");
        }
        // F407 canonical IMR1-less map: no flip, F4 seats serve.
        let f = from_svd_file(include_str!("../../../site/vendor/stm32f407.svd"));
        {
            let slot = f.peripherals.iter().find(|s| s.start == 0x4001_3C00)
                .expect("F407 EXTI slot");
            let mut b = slot.peripheral.borrow_mut();
            let e = b.as_any_mut().downcast_mut::<exti::Exti>().expect("EXTI slot type");
            assert!(!e.v8m_layout(), "F407 EXTI stays canonical");
        }
        // G071: IMR1@0x80 + RPR1 but no SECCFGR1 -> G0 flip, not v8m.
        let g = from_svd_file(G071);
        {
            let slot = g.peripherals.iter().find(|s| s.start == 0x4002_1800)
                .expect("G071 EXTI slot");
            let mut b = slot.peripheral.borrow_mut();
            let e = b.as_any_mut().downcast_mut::<exti::Exti>().expect("EXTI slot type");
            assert!(e.g0_layout(), "G071 EXTI g0_layout engaged");
            assert!(!e.v8m_layout(), "G071 EXTI must not take the v8m flip");
        }
        // G474: IMR1@0x00 canonical spelling -> no v8m flip.
        let g4 = from_svd_file(include_str!("../../../site/vendor/stm32g474.svd"));
        {
            let slot = g4.peripherals.iter().find(|s| s.start == 0x4001_0400)
                .expect("G474 EXTI slot");
            let mut b = slot.peripheral.borrow_mut();
            let e = b.as_any_mut().downcast_mut::<exti::Exti>().expect("EXTI slot type");
            assert!(!e.v8m_layout(), "G474 EXTI (IMR1@0x00) must not take the v8m flip");
        }
    }

    // G071 RTC G0 seats through the G071 map (stm32g071.svd RTC
    // @0x40002800: TR@0x00, DR@0x04, SSR@0x08, ICSR@0x0C, PRER@0x10,
    // WUTR@0x14, CR@0x18, WPR@0x24, CALR@0x28, SHIFTR@0x2C,
    // ALRMAR@0x40, ALRMASSR@0x44, ALRMBR@0x48, ALRMBSSR@0x4C,
    // SR@0x50, MISR@0x54, SCR@0x5C; NO BKP registers). Pre-fix the
    // canonical F4 seat map served this block (CR@0x08, BKP@0x50).
    #[test]
    fn g071_rtc_g0_seats_through_map() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(G071);
        let b = 0x4000_2800u32; // RTC (stm32g071.svd)
        // Enter init mode via ICSR (seat shared with canonical ISR);
        // the calendar freezes so TR/DR/SSR readbacks are exact.
        p.write(&sys, b + 0x0C, 4, 1 << 7); // ICSR INIT
        assert_ne!(p.read(&sys, b + 0x0C, 4) & (1 << 6), 0,
            "G071 RTC ICSR INITF mirrors INIT");
        p.write(&sys, b + 0x00, 4, 0x0012_3050); // TR
        assert_eq!(p.read(&sys, b + 0x00, 4), 0x0012_3050,
            "G071 RTC TR@0x00 readback");
        p.write(&sys, b + 0x04, 4, 0x0021_0903); // DR
        assert_eq!(p.read(&sys, b + 0x04, 4), 0x0021_0903,
            "G071 RTC DR@0x04 readback");
        p.write(&sys, b + 0x08, 4, 0x123); // SSR (G0 seat, not CR)
        assert_eq!(p.read(&sys, b + 0x08, 4), 0x123,
            "G071 RTC SSR@0x08 readback");
        p.write(&sys, b + 0x18, 4, 0x1F3); // CR (G0 seat)
        assert_eq!(p.read(&sys, b + 0x18, 4), 0x1F3,
            "G071 RTC CR@0x18 readback");
        p.write(&sys, b + 0x40, 4, 0x0012_3050); // ALRMAR
        assert_eq!(p.read(&sys, b + 0x40, 4), 0x0012_3050,
            "G071 RTC ALRMAR@0x40 readback");
        p.write(&sys, b + 0x28, 4, 0x8005); // CALR
        assert_eq!(p.read(&sys, b + 0x28, 4), 0x8005,
            "G071 RTC CALR@0x28 readback");
        // SR@0x50 is the translated status register — NOT BKP0
        // storage (canonical-seat discriminator): a BKP-shaped
        // write must not read back; SCR@0x5C clears flags.
        p.write(&sys, b + 0x50, 4, 0xDEAD_BEEF);
        assert_eq!(p.read(&sys, b + 0x50, 4), 0,
            "G071 RTC SR@0x50 is status, not BKP0 storage");
    }

    // The flips engage on the G071 map and stay OFF on the F407
    // map (canonical F4 seats byte-identical).
    #[test]
    fn g071_g0_flips_engage_and_f407_stays_canonical() {
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(G071);
        {
            let slot = p.peripherals.iter().find(|s| s.start == 0x4002_1800)
                .expect("G071 EXTI slot");
            let mut b = slot.peripheral.borrow_mut();
            let e = b.as_any_mut().downcast_mut::<exti::Exti>().expect("EXTI slot type");
            assert!(e.g0_layout(), "G071 EXTI g0_layout engaged");
        }
        {
            let slot = p.peripherals.iter().find(|s| s.start == 0x4000_2800)
                .expect("G071 RTC slot");
            let mut b = slot.peripheral.borrow_mut();
            let r = b.as_any_mut().downcast_mut::<rtc::Rtc>().expect("RTC slot type");
            assert!(r.g0_layout(), "G071 RTC g0_layout engaged");
        }
        // F407: canonical seats — EXTI IMR@0x00, RTC CR@0x08.
        let f = from_svd_file(include_str!("../../../site/vendor/stm32f407.svd"));
        {
            let slot = f.peripherals.iter().find(|s| s.start == 0x4001_3C00)
                .expect("F407 EXTI slot");
            let mut b = slot.peripheral.borrow_mut();
            let e = b.as_any_mut().downcast_mut::<exti::Exti>().expect("EXTI slot type");
            assert!(!e.g0_layout(), "F407 EXTI stays canonical");
        }
        {
            let slot = f.peripherals.iter().find(|s| s.start == 0x4000_2800)
                .expect("F407 RTC slot");
            let mut b = slot.peripheral.borrow_mut();
            let r = b.as_any_mut().downcast_mut::<rtc::Rtc>().expect("RTC slot type");
            assert!(!r.g0_layout(), "F407 RTC stays canonical");
        }
        f.write(&sys, 0x4001_3C00, 4, 1 << 5); // F4 IMR
        assert_eq!(f.read(&sys, 0x4001_3C00, 4) & (1 << 5), 1 << 5,
            "F407 EXTI canonical IMR@0x00 readback");
        f.write(&sys, 0x4000_2800 + 0x08, 4, 0x1F3); // F4 CR
        assert_eq!(f.read(&sys, 0x4000_2800 + 0x08, 4), 0x1F3,
            "F407 RTC canonical CR@0x08 readback");
    }
}

// G4/L4 seat-defect pins (fix lane for the §193 wave-2 residuals;
// census in .pw-scratch/g4seats/CENSUS.md). Each pin fails pre-fix:
// COMP detector (COMP_C7CSR key misses 4-CSR G491/G431 SVDs), L432 USB
// PMA offset (silicon +0x400 via USB_SRAM block, model +0x100), OPAMP
// G4 TCMR detector (SVD names OPAMPn_TCMR, detector wanted "TCMR1"),
// CRS IRQ seat (75 G4 / 82 L4 vs hardcoded WB 42), bxCAN BTR mask
// (can.rs pin), RTC BKPR count (32 on L432/L476/F303/F7 vs model 20).
#[cfg(test)]
mod g4seats_tests {
    use super::*;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn slot<'a>(p: &'a Peripherals, base: u32, what: &str) -> std::cell::RefMut<'a, Box<dyn Peripheral>> {
        let s = p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"));
        s.peripheral.borrow_mut()
    }

    // (1) COMP: G491/G431 SVDs carry COMP_C1CSR..C4CSR only (no C7CSR),
    // so the detector keyed on COMP_C7CSR never flipped them to the G4
    // field layout (INPSEL@8 1-bit, HYST[18:16], BLANKSEL[21:19], no
    // PWRMODE/INMESEL — stm32g491/g431 SVD COMP_C1CSR fields). Discriminator
    // write: WB-only bits PWRMODE[3:2]=3 and INMESEL bit25 set, G4-only
    // BLANKSEL bit21 set; G4 readback keeps bit21+INPSEL8, drops 2/3/25.
    #[test]
    fn comp_g4_fields_seat_on_g491_g431_g474() {
        let sys = crate::system::test_dummy_system();
        for (svd, what, ncsr) in [
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491", 4usize),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431", 4usize),
            (include_str!("../../../site/vendor/stm32g474.svd"), "G474", 7usize),
        ] {
            let p = from_svd_file(svd);
            let b = 0x4001_0200u32; // COMP
            {
                let mut s = slot(&p, b, "COMP");
                let c = s.as_any_mut().downcast_mut::<comp::Comp>()
                    .unwrap_or_else(|| panic!("{what} COMP slot is a Comp"));
                assert!(c.g4_layout(), "{what} COMP G4 flip engaged (COMP_C1CSR census)");
                assert_eq!(c.g4_count(), ncsr, "{what} COMP CSR count from SVD census");
            }
            let v = 1 | (3 << 2) | (5 << 4) | (1 << 8) | (7 << 16) | (1 << 21) | (1 << 25);
            p.write(&sys, b, 4, v);
            let r = p.read(&sys, b, 4);
            assert_eq!(r & (1 << 8), 1 << 8, "{what} INPSEL stores at silicon bit8");
            assert_eq!(r & (0x3 << 2), 0, "{what} WB PWRMODE bits dropped (no such field on G4)");
            assert_eq!(r & (1 << 25), 0, "{what} WB INMESEL bit25 dropped (no such field on G4)");
            assert_eq!(r & (1 << 21), 1 << 21, "{what} BLANKSEL bit21 stores (G4 3-bit field)");
            assert_eq!(r & (7 << 16), 7 << 16, "{what} HYST 3-bit field stores");
            assert_eq!(r & (7 << 4), 5 << 4, "{what} INMSEL stores");
            // CSR beyond the SVD census does not exist: G491/G431 have no
            // COMP_C5CSR @+0x10 (write dropped, reads 0); G474 COMP_C7CSR
            // @+0x18 stores.
            if ncsr == 4 {
                p.write(&sys, b + 0x10, 4, 0xFFFF_FFFF);
                assert_eq!(p.read(&sys, b + 0x10, 4), 0,
                    "{what} COMP_C5CSR absent in SVD — reads 0");
            } else {
                p.write(&sys, b + 0x18, 4, 1 | (1 << 8));
                assert_eq!(p.read(&sys, b + 0x18, 4) & ((1 << 8) | 1), (1 << 8) | 1,
                    "{what} COMP_C7CSR stores EN|INPSEL");
            }
        }
        // Control: WB55 COMP stays WB layout (COMP1_CSR naming, no flip).
        let p = from_svd_file(include_str!("../../../site/vendor/stm32wb55xx.svd"));
        let mut s = slot(&p, 0x4001_0200, "COMP");
        let c = s.as_any_mut().downcast_mut::<comp::Comp>().unwrap();
        assert!(!c.g4_layout(), "WB55 COMP stays WB layout");
    }

    // (2) L432 USB: silicon PMA is the USB_SRAM block at USB_FS+0x400
    // (stm32l432.svd: USB_FS @0x40006800 derivedFrom USB_SRAM @0x40006C00).
    // Mirror of g4l4_wave2_prove_tests::g4_usb_wb_smoke_through_maps at the
    // L432 seats: pma_off==0x400, EP0 init, SETUP lands in PMA, EPR0/ISTR
    // read back via the bus, and the PMA window itself is bus-reachable
    // (slot span covers +0x400..+0x600 like the F0/F1/G4 seats).
    #[test]
    fn l432_usb_pma_at_plus_400_setup_smoke() {
        fn r16(u: &mut usb_wb::UsbWb, sys: &crate::system::System, off: u32) -> u16 {
            let w = u.read(sys, off & !3);
            ((w >> ((off & 2) * 8)) & 0xFFFF) as u16
        }
        fn w16(u: &mut usb_wb::UsbWb, sys: &crate::system::System, off: u32, v: u16) {
            let shift = (off & 2) * 8;
            let word = u.read(sys, off & !3);
            u.write(sys, off & !3, (word & !(0xFFFFu32 << shift)) | ((v as u32) << shift));
        }
        let sys = crate::system::test_dummy_system();
        let p = from_svd_file(include_str!("../../../site/vendor/stm32l432.svd"));
        let usb = 0x4000_6800u32;
        let (epr0, istr) = {
            let mut b = slot(&p, usb, "USB_FS");
            let u = b.as_any_mut().downcast_mut::<usb_wb::UsbWb>()
                .unwrap_or_else(|| panic!("L432 USB_FS slot is a UsbWb"));
            assert_eq!(u.pma_off(), 0x400,
                "L432 USB PMA window at +0x400 (USB_SRAM @0x40006C00)");
            let pma = u.pma_off();
            w16(u, &sys, 0x50, 0); // BTABLE=0
            w16(u, &sys, pma + 0x00, (0x80 >> 1) << 1);
            w16(u, &sys, pma + 0x04, (0x40 >> 1) << 1);
            w16(u, &sys, pma + 0x06, 0);
            let cur = r16(u, &sys, 0x00);
            w16(u, &sys, 0x00, (cur & !(3 << 9) & !(3 << 4) & !(3 << 12)) | (1 << 9));
            w16(u, &sys, 0x40, 1 << 15); // CNTR CTRM
            u.inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00]);
            let e0 = r16(u, &sys, 0x00);
            assert_ne!(e0 & (1 << 15), 0, "L432 USB EPR0 CTR_RX after SETUP");
            assert_ne!(e0 & (1 << 11), 0, "L432 USB EPR0 SETUP after SETUP");
            assert_eq!(r16(u, &sys, pma + 0x40), 0x0680,
                "L432 USB SETUP bytes land in PMA at +0x400");
            (e0, r16(u, &sys, 0x44))
        };
        assert_eq!(p.read(&sys, usb, 4) & 0xFFFF, epr0 as u32,
            "L432 USB EPR0 readback via bus after SETUP");
        assert_eq!(p.read(&sys, usb + 0x44, 4) & 0xFFFF, istr as u32,
            "L432 USB ISTR readback via bus after SETUP");
        assert_ne!(istr & (1 << 15), 0, "L432 USB ISTR CTR set");
        // PMA is bus-reachable at the silicon seat (slot span +0x600):
        // SETUP packet bytes 0x80,0x06 -> halfword 0x0680 at 0x40006C40.
        assert_eq!(p.read(&sys, usb + 0x440, 4) & 0xFFFF, 0x0680,
            "L432 USB PMA SETUP bytes readable via bus at +0x440");
        // Control: WB55 (same base 0x40006800, no USB_SRAM block) keeps
        // its +0x100 PMA window.
        let pw = from_svd_file(include_str!("../../../site/vendor/stm32wb55xx.svd"));
        let mut b = slot(&pw, usb, "USB");
        let u = b.as_any_mut().downcast_mut::<usb_wb::UsbWb>().unwrap();
        assert_eq!(u.pma_off(), 0x100, "WB55 USB PMA stays at +0x100 (no USB_SRAM block)");
    }

    // (3) OPAMP G4: SVD registers are OPAMPn_CSR + OPAMPn_TCMR (stride-4
    // CSR bank @0x00..0x14, TCMR bank @0x18..0x2C). Pre-fix the detector
    // wanted a register literally named "TCMR1" (no SVD has one), so G4
    // OPAMPs ran the H7 mask/stride mode and USERTRIM/TRIMOFFSETP/N and
    // the CSR2+ seats were dropped or mis-seated.
    #[test]
    fn opamp_g4_tcmr_and_csr_seats_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32g474.svd"), "G474"),
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491"),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431"),
        ] {
            let p = from_svd_file(svd);
            let b = 0x4001_0300u32; // OPAMP
            // OPAMP1_CSR: EN | USERTRIM(4) | PGA_GAIN=3<<14 |
            // TRIMOFFSETP=0x15<<19 | TRIMOFFSETN=0x0A<<24 (G4 SVD fields).
            let csr1 = 1 | (1 << 4) | (3 << 14) | (0x15 << 19) | (0x0A << 24);
            p.write(&sys, b, 4, csr1);
            assert_eq!(p.read(&sys, b, 4), csr1,
                "{what} OPAMP1_CSR G4 fields store (USERTRIM/TRIMOFFSETP/N)");
            // OPAMP2_CSR @+0x04 (stride-4 bank, not the H7 OTR seat):
            p.write(&sys, b + 0x04, 4, csr1);
            assert_eq!(p.read(&sys, b + 0x04, 4), csr1,
                "{what} OPAMP2_CSR stores at +0x04");
            // OPAMP4_CSR @+0x0C (dropped entirely under the H7 stride decode):
            p.write(&sys, b + 0x0C, 4, 1);
            assert_eq!(p.read(&sys, b + 0x0C, 4) & 1, 1,
                "{what} OPAMP4_CSR stores at +0x0C");
            // OPAMP1_TCMR @+0x18: VMS_SEL0 | VPS_SEL=2<<1 | T1CM_EN3 |
            // T8CM_EN4 | T20CM_EN5 (G4 SVD fields).
            let tcmr = (2 << 1) | (1 << 3) | (1 << 4) | (1 << 5);
            p.write(&sys, b + 0x18, 4, tcmr);
            assert_eq!(p.read(&sys, b + 0x18, 4), tcmr,
                "{what} OPAMP1_TCMR readback at +0x18");
            // OPAMP6_TCMR @+0x2C:
            p.write(&sys, b + 0x2C, 4, 1 << 3);
            assert_eq!(p.read(&sys, b + 0x2C, 4) & (1 << 3), 1 << 3,
                "{what} OPAMP6_TCMR stores at +0x2C");
        }
    }

    // (4) CRS IRQ seat per map from the SVD interrupt census: G4=75,
    // L4=82, WB55=42 (control). Pre-fix every map pended hardcoded 42.
    #[test]
    fn crs_irq_seat_per_map() {
        let sys = crate::system::test_dummy_system();
        for (svd, what, base, want) in [
            (include_str!("../../../site/vendor/stm32g474.svd"), "G474", 0x4000_2000u32, 75i32),
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491", 0x4000_2000u32, 75i32),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431", 0x4000_2000u32, 75i32),
            (include_str!("../../../site/vendor/stm32l476.svd"), "L476", 0x4000_6000u32, 82i32),
            (include_str!("../../../site/vendor/stm32l432.svd"), "L432", 0x4000_6000u32, 82i32),
            (include_str!("../../../site/vendor/stm32wb55xx.svd"), "WB55", 0x4000_6000u32, 42i32),
        ] {
            let p = from_svd_file(svd);
            p.write(&sys, base, 4, (1 << 5) | (1 << 0)); // CEN | SYNCOKIE
            {
                let mut b = slot(&p, base, "CRS");
                let c = b.as_any_mut().downcast_mut::<crs::Crs>()
                    .unwrap_or_else(|| panic!("{what} CRS slot is a Crs"));
                assert_eq!(c.irq(), want, "{what} CRS IRQ seat from SVD census");
                c.sync_event(&sys);
            }
            assert!(sys.p.nvic.borrow().irq_pending(want),
                "{what} CRS sync pends IRQ{want}");
            if want != 42 {
                assert!(!sys.p.nvic.borrow().irq_pending(42),
                    "{what} CRS does not pend the WB seat 42");
            }
            // Clear the level so maps don't leak into each other (the ICR
            // write evaluates against sys.p.nvic and de-pends).
            p.write(&sys, base + 0x0C, 4, 1 << 0); // ICR SYNCOKC
            assert!(!sys.p.nvic.borrow().irq_pending(want),
                "{what} CRS ICR de-pends IRQ{want}");
        }
    }

    // (6) RTC BKPR count per SVD census: 32 on L432/L476/F746 (BKP31R
    // @+0xCC), 20 on F407 (BKP19R @+0x9C last), 5 on F0x2 (BKP4R @+0x60).
    #[test]
    fn rtc_bkp_count_per_map() {
        let sys = crate::system::test_dummy_system();
        let rtc = 0x4000_2800u32;
        for (svd, what, last_off, beyond_off) in [
            (include_str!("../../../site/vendor/stm32l432.svd"), "L432", 0xCCu32, None::<u32>),
            (include_str!("../../../site/vendor/stm32l476.svd"), "L476", 0xCC, None),
            (include_str!("../../../site/vendor/stm32f746.svd"), "F746", 0xCC, None),
            (include_str!("../../../site/vendor/stm32f407.svd"), "F407", 0x9C, Some(0xA0)),
            (include_str!("../../../site/vendor/stm32f0x2.svd"), "F0x2", 0x60, Some(0x64)),
        ] {
            let p = from_svd_file(svd);
            p.write(&sys, rtc + last_off, 4, 0xDEAD_BEEF);
            assert_eq!(p.read(&sys, rtc + last_off, 4), 0xDEAD_BEEF,
                "{what} last BKPR @+{last_off:#x} stores (SVD census count)");
            if let Some(beyond) = beyond_off {
                p.write(&sys, rtc + beyond, 4, 0x1234_5678);
                assert_eq!(p.read(&sys, rtc + beyond, 4), 0,
                    "{what} BKPR @+{beyond:#x} beyond SVD census reads 0");
            }
        }
    }
}

// Wave-3 functional proofs for the U585AI/U575ZI/H563ZI/H573/L552ZE/
// L562/N657X0 columns (2026-12-15): the ⚠️ rows held by wave 2
// (m33prove2 §194/§195) — CAN/FDCAN, Ethernet, SD-over-SPI, SDMMC,
// DCMI, FMC, I2S/SAI, VREFBUF, OPAMP, TSC, CRS, DMA2D, JPEG, DMAMUX —
// proven with datapath pins through EACH chip's own SVD map (H7/G4
// wave-2 pattern), plus the §195-downgraded I2C/SPI CR-tier cells
// re-earned with real transfers (engine regfile peers). FPU is
// proven by guest firmware (firmware/m33_fpu_probe +
// site/test_m33fpu.mjs), not here. Test-only module; no runtime
// change. Global-state pins (FDCAN staged queues, audio capture,
// INSTRUCTION_COUNT) follow the single-threaded convention.
#[cfg(test)]
mod m33prove3_tests {
    use super::*;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn from_svd_ext(svd: &'static str, ext: &crate::ext_devices::ExtDevices) -> Peripherals {
        Peripherals::from_svd(svd, crate::system::dummy_gpio(), ext)
    }

    fn slot<'a>(p: &'a Peripherals, base: u32, what: &str) -> std::cell::RefMut<'a, Box<dyn Peripheral>> {
        p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"))
            .peripheral.borrow_mut()
    }

    fn bump(n: u64) {
        use std::sync::atomic::Ordering;
        crate::system::INSTRUCTION_COUNT.fetch_add(n, Ordering::Relaxed);
    }

    fn count_now() -> u64 {
        use std::sync::atomic::Ordering;
        crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed)
    }

    fn count_restore(v: u64) {
        use std::sync::atomic::Ordering;
        crate::system::INSTRUCTION_COUNT.store(v, Ordering::Relaxed);
    }

    fn tick_slot(sys: &crate::system::System, base: u32, what: &str) {
        let s = sys.p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"));
        s.peripheral.borrow_mut().tick(sys);
    }

    // Chip tables (SVD census — bases/IRQ seats from each chip's own
    // SVD peripheral entries).
    const U575: &str = include_str!("../../../site/vendor/stm32u575.svd");
    const U585: &str = include_str!("../../../site/vendor/stm32u585.svd");
    const H563: &str = include_str!("../../../site/vendor/stm32h563.svd");
    const H573: &str = include_str!("../../../site/vendor/stm32h573.svd");
    const L552: &str = include_str!("../../../site/vendor/stm32l552.svd");
    const L562: &str = include_str!("../../../site/vendor/stm32l562.svd");
    const N657: &str = include_str!("../../../site/vendor/stm32n657.svd");

    // ── CAN/FDCAN ──────────────────────────────────────────────────
    // Compact-variant loopback (U5/H5/L5): mirror of the G4 pin
    // (g4l4_wave2 fdcan shape) at the compact SRAMCAN geometry
    // (RAM @0x4000AC00, stride 0x350 — fdcan.rs header law).
    #[test]
    fn m33_fdcan_loopback_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [
            (U575, "U575"), (U585, "U585"), (H563, "H563"), (H573, "H573"),
            (L552, "L552"), (L562, "L562"),
        ] {
            fdcan::fdcan_clear_staged();
            let p = from_svd_file(svd);
            let (f1, ram) = (0x4000_A400u32, 0x4000_AC00u32);
            {
                let mut b = slot(&p, f1, "FDCAN1");
                assert!(b.as_any_mut().downcast_mut::<fdcan::Fdcan>().is_some(),
                    "{what} FDCAN1 slot is an Fdcan");
            }
            assert_eq!(p.read(&sys, f1, 4), 0x3321_0001, "{what} FDCAN1 CREL");
            assert_eq!(p.read(&sys, f1 + 4, 4), 0x8765_4321, "{what} FDCAN1 ENDN");
            assert_eq!(p.read(&sys, f1 + 0x18, 4) & 1, 1, "{what} FDCAN1 CCCR.INIT at reset");
            p.write(&sys, f1 + 0x1C, 4, 0x0007_0C06); // NBTP
            assert_eq!(p.read(&sys, f1 + 0x1C, 4), 0x0007_0C06, "{what} FDCAN1 NBTP readback");
            p.write(&sys, f1 + 0x0C, 4, 0x0000_1342); // DBTP
            assert_eq!(p.read(&sys, f1 + 0x0C, 4), 0x0000_1342, "{what} FDCAN1 DBTP readback");
            // Loopback: leave INIT, TEST.LBCK, std list filter 0x123 -> FIFO0.
            p.write(&sys, f1 + 0x18, 4, 0);
            p.write(&sys, f1 + 0x10, 4, 1 << 4); // TEST.LBCK
            p.write(&sys, ram, 4, (1 << 30) | (1 << 27) | (0x123 << 16) | 0x123);
            let at = ram + 158 * 4;
            p.write(&sys, at, 4, 0x123 << 18);
            p.write(&sys, at + 4, 4, 4 << 16); // DLC=4
            p.write(&sys, at + 8, 4, 0x474E_4950); // "PING" LE
            p.write(&sys, f1 + 0xCC, 4, 1); // TXBAR buf0
            assert_eq!(p.read(&sys, f1 + 0xC8, 4) & 1, 1, "{what} FDCAN1 TXBRP pending");
            bump(200_000);
            fdcan::arbitrate_in(&sys, &p);
            assert_eq!(p.read(&sys, f1 + 0xC8, 4) & 1, 0, "{what} FDCAN1 TX completes");
            assert_ne!(p.read(&sys, f1 + 0x50, 4) & (1 << 7), 0, "{what} FDCAN1 IR.TC set");
            assert_eq!(p.read(&sys, f1 + 0x90, 4) & 0xF, 1, "{what} FDCAN1 RXF0S F0FL=1 (loopback)");
            let rx0 = ram + 44 * 4;
            assert_eq!(p.read(&sys, rx0, 4) >> 18, 0x123, "{what} FDCAN1 RX element ID");
            assert_eq!((p.read(&sys, rx0 + 4, 4) >> 16) & 0xF, 4, "{what} FDCAN1 RX DLC=4");
            assert_eq!(p.read(&sys, rx0 + 8, 4), 0x474E_4950, "{what} FDCAN1 RX data PING");
            p.write(&sys, f1 + 0x94, 4, 0); // RXF0A ack element 0
            assert_eq!(p.read(&sys, f1 + 0x90, 4) & 0xF, 0, "{what} FDCAN1 FIFO0 drained on ack");
            fdcan::fdcan_clear_staged();
        }
        // H5 sibling node (FDCAN2 @0x4000A800, RAM2 @+0x350): CREL claim.
        let p = from_svd_file(H563);
        assert_eq!(p.read(&sys, 0x4000_A800, 4), 0x3321_0001, "H563 FDCAN2 CREL");
        assert_eq!(p.read(&sys, 0x4000_AC00 + 0x350, 4), 0, "H563 FDCAN2 RAM2 window claimed (zero word)");
    }

    // N657 FDCAN1 (programmable variant, zero-config compact fallback
    // per fdcan.rs header law): SIDFC store + loopback at the shared
    // SRAMCAN partition @0x4000C000.
    #[test]
    fn n657_fdcan_loopback_through_map() {
        let sys = crate::system::test_dummy_system();
        fdcan::fdcan_clear_staged();
        let p = from_svd_file(N657);
        let (f1, ram) = (0x4000_A000u32, 0x4000_C000u32);
        assert_eq!(p.read(&sys, f1, 4), 0x3321_0001, "N657 FDCAN1 CREL");
        assert_eq!(p.read(&sys, f1 + 0x18, 4) & 1, 1, "N657 FDCAN1 CCCR.INIT at reset");
        p.write(&sys, f1 + 0x1C, 4, 0x0007_0C06); // NBTP
        p.write(&sys, f1 + 0x18, 4, 0); // leave INIT
        p.write(&sys, f1 + 0x10, 4, 1 << 4); // TEST.LBCK
        p.write(&sys, ram, 4, (1 << 30) | (1 << 27) | (0x123 << 16) | 0x123);
        let at = ram + 158 * 4;
        p.write(&sys, at, 4, 0x123 << 18);
        p.write(&sys, at + 4, 4, 4 << 16);
        p.write(&sys, at + 8, 4, 0x474E_4950);
        // Programmable-variant seats (fdcan.rs H7 arms): TXBAR@0xD0,
        // TXBRP@0xCC, RXF0S@0xA4, RXF0A@0xA8 (compact is CC/C8/90/94).
        p.write(&sys, f1 + 0xD0, 4, 1); // TXBAR
        assert_eq!(p.read(&sys, f1 + 0xCC, 4) & 1, 1, "N657 FDCAN1 TXBRP pending");
        bump(200_000);
        fdcan::arbitrate_in(&sys, &p);
        assert_eq!(p.read(&sys, f1 + 0xCC, 4) & 1, 0, "N657 FDCAN1 TX completes");
        assert_ne!(p.read(&sys, f1 + 0x50, 4) & (1 << 7), 0, "N657 FDCAN1 IR.TC set");
        assert_eq!(p.read(&sys, f1 + 0xA4, 4) & 0xF, 1, "N657 FDCAN1 RXF0S F0FL=1 (loopback)");
        let rx0 = ram + 44 * 4;
        assert_eq!(p.read(&sys, rx0, 4) >> 18, 0x123, "N657 FDCAN1 RX element ID");
        assert_eq!(p.read(&sys, rx0 + 8, 4), 0x474E_4950, "N657 FDCAN1 RX data PING");
        p.write(&sys, f1 + 0xA8, 4, 0); // RXF0A ack element 0
        assert_eq!(p.read(&sys, f1 + 0xA4, 4) & 0xF, 0, "N657 FDCAN1 FIFO0 drained on ack");
        // Programmable-variant seats store (asserted AFTER the
        // zero-config-fallback loopback above — programming SIDFC
        // first switches the model to the programmed-area decode;
        // the H7 wave-3 lane disclosed the same fallback tier, §207).
        p.write(&sys, f1 + 0x84, 4, 0x0005_0004); // SIDFC
        assert_eq!(p.read(&sys, f1 + 0x84, 4), 0x0005_0004, "N657 FDCAN1 SIDFC store (programmable seat)");
        // FDCAN3 claim (own seat @0x4000E800).
        assert_eq!(p.read(&sys, 0x4000_E800, 4), 0x3321_0001, "N657 FDCAN3 CREL");
        fdcan::fdcan_clear_staged();
    }

    // ── I2C (new layout + regfile peer transfer, all 7) ────────────
    // Mirrors i2c.rs wb_master_tx_nbytes_autoend through each map's
    // I2C1 slot (wb_layout flip by TIMINGR+ISR SVD content).
    #[test]
    fn m33_i2c_regfile_transfer_through_maps() {
        use crate::ext_devices::i2c_regfile::{I2cRegFile, I2cRegFileConfig};
        let chips: [(&str, &'static str); 7] = [
            ("U575", U575), ("U585", U585), ("H563", H563), ("H573", H573),
            ("L552", L552), ("L562", L562), ("N657", N657),
        ];
        for (what, svd) in chips {
            let mut ext = crate::ext_devices::ExtDevices::default();
            ext.i2c_regfiles.push(std::rc::Rc::new(std::cell::RefCell::new(
                I2cRegFile::new(I2cRegFileConfig {
                    peripheral: "I2C1".into(), address: 0x50, size: 256,
                    init: vec![0; 256], clear_on_read: vec![], ptr_bytes: 1,
                }),
            )));
            let p = from_svd_ext(svd, &ext);
            let sys = crate::system::test_system_with_peripherals(p);
            let i2c = 0x4000_5400u32;
            {
                let mut b = slot(&sys.p, i2c, "I2C1");
                assert!(b.as_any_mut().downcast_mut::<i2c::I2c>()
                    .unwrap_or_else(|| panic!("{what} I2C1 slot is an I2c")).wb_layout(),
                    "{what} I2C1 takes the TIMINGR/ISR layout");
            }
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            let (cr1, cr2, isr, icr, rxdr, txdr) =
                (i2c, i2c + 4, i2c + 0x18, i2c + 0x1C, i2c + 0x24, i2c + 0x28);
            wr(cr1, 1); // PE
            // Pointer write (ptr=0x10), manual STOP.
            wr(cr2, 0xA0 | (1 << 13) | (1 << 16));
            assert_ne!(rd(isr) & (1 << 3), 0, "{what} I2C1 ADDR after START");
            wr(icr, 1 << 3); // ADDRCF
            wr(txdr, 0x10); // regfile pointer
            assert_ne!(rd(isr) & (1 << 6), 0, "{what} I2C1 TC after ptr byte");
            wr(cr2, 1 << 14); // STOP
            assert_ne!(rd(isr) & (1 << 5), 0, "{what} I2C1 STOPF after STOP");
            // Data write AUTOEND: AB CD at 0x10/0x11.
            wr(cr2, 0xA0 | (1 << 13) | (3 << 16) | (1 << 25));
            wr(icr, 1 << 3);
            wr(txdr, 0x10);
            wr(txdr, 0xAB);
            wr(txdr, 0xCD);
            let isr_now = rd(isr);
            assert_eq!(isr_now & (1 << 6), 0, "{what} I2C1 no TC in AUTOEND mode");
            assert_ne!(isr_now & (1 << 5), 0, "{what} I2C1 AUTOEND STOPF");
            assert_eq!(isr_now & (1 << 15), 0, "{what} I2C1 BUSY clear after AUTOEND");
            // Read back: ptr=0x10, read 2.
            wr(cr2, 0xA0 | (1 << 13) | (1 << 16));
            wr(icr, 1 << 3);
            wr(txdr, 0x10);
            wr(cr2, 0xA1 | (1 << 10) | (1 << 13) | (2 << 16)); // RD=1, read 2
            wr(icr, 1 << 3);
            assert_ne!(rd(isr) & (1 << 2), 0, "{what} I2C1 RXNE on read");
            assert_eq!(rd(rxdr) & 0xFF, 0xAB, "{what} I2C1 regfile[0x10] landed");
            assert_eq!(rd(rxdr) & 0xFF, 0xCD, "{what} I2C1 regfile[0x11] landed");
            assert_ne!(rd(isr) & (1 << 6), 0, "{what} I2C1 RX TC after NBYTES reads");
        }
    }

    // ── SPI (regfile peer transfer, all 7) ─────────────────────────
    // L5 SPI1 is F4-layout (SR@0x08/DR@0x0C); U5/H5/N6 SPI1 is the
    // H7-style layout (CFG1@0x08/CFG2@0x0C/SR@0x14/TXDR@0x20/RXDR@0x30)
    // — both flip by SVD content (CFG1+TXDR presence).
    #[test]
    fn m33_spi_regfile_transfer_through_maps() {
        use crate::ext_devices::spi_regfile::{SpiRegFile, SpiRegFileConfig, FRAMING_MFRC};
        fn mk_ext() -> crate::ext_devices::ExtDevices {
            let mut init = vec![0u8; 128];
            init[0x10] = 0xA1; init[0x11] = 0xB2; init[0x12] = 0xC3;
            let dev = SpiRegFile::new(SpiRegFileConfig {
                peripheral: "SPI1".into(), cs: None, size: 128,
                init, status: 0x00, framing: FRAMING_MFRC, ro_mask: vec![],
            });
            let mut ext = crate::ext_devices::ExtDevices::default();
            ext.spi_regfiles.push(std::rc::Rc::new(std::cell::RefCell::new(dev)));
            ext
        }
        // F4-layout chips (L552/L562 SPI1 @0x40013000): polled
        // write-then-read (spi.rs f4_rx_fifo pin shape).
        for (svd, what) in [(L552, "L552"), (L562, "L562")] {
            let ext = mk_ext();
            let p = from_svd_ext(svd, &ext);
            let sys = crate::system::test_system_with_peripherals(p);
            let b = 0x4001_3000u32;
            sys.p.write(&sys, b, 4, (1 << 9) | (1 << 8) | (1 << 6) | (1 << 2)); // SSM|SSI|SPE|MSTR
            assert_eq!(sys.p.read(&sys, b, 4) & 0x344, 0x344, "{what} SPI1 CR1 readback");
            let wr = |v: u32| sys.p.write(&sys, b + 0x0C, 4, v); // DR
            let rd = |sys: &crate::system::System| sys.p.read(&sys, b + 0x0C, 4) & 0xFF;
            wr(0x80 | 0x10); // read-addr byte
            assert_eq!(rd(&sys), 0x00, "{what} SPI1 addr-phase status");
            wr(0x00);
            assert_eq!(rd(&sys), 0xA1, "{what} SPI1 reg[0x10] via polled transfer");
            wr(0x00);
            assert_eq!(rd(&sys), 0xB2, "{what} SPI1 reg[0x11] via polled transfer");
        }
        // H7-layout chips (U5/H5 SPI1 @0x40013000, N6 SPI1 @0x42003000):
        // CFG2.MASTER + CFG1.DSIZE=7 + SPE, TXDR/RXDR pipeline
        // (spi.rs h7_layout pin shape with a regfile peer).
        for (svd, what, b) in [
            (U575, "U575", 0x4001_3000u32), (U585, "U585", 0x4001_3000),
            (H563, "H563", 0x4001_3000), (H573, "H573", 0x4001_3000),
            (N657, "N657", 0x4200_3000),
        ] {
            let ext = mk_ext();
            let p = from_svd_ext(svd, &ext);
            let sys = crate::system::test_system_with_peripherals(p);
            sys.p.write(&sys, b + 0x0C, 4, 1 << 22); // CFG2.MASTER
            sys.p.write(&sys, b + 0x08, 4, 7); // CFG1.DSIZE=7 (8-bit)
            sys.p.write(&sys, b, 4, 1); // CR1.SPE
            let sr = sys.p.read(&sys, b + 0x14, 4);
            assert_ne!(sr & (1 << 1), 0, "{what} SPI1 SR TXP set (h7 layout)");
            let txdr = |v: u32| sys.p.write(&sys, b + 0x20, 4, v);
            let rxdr = |sys: &crate::system::System| sys.p.read(&sys, b + 0x30, 4) & 0xFF;
            txdr(0x80 | 0x10); // read-addr
            let _status = rxdr(&sys); // response to addr byte
            txdr(0x00);
            assert_eq!(rxdr(&sys), 0xA1, "{what} SPI1 reg[0x10] via h7 transfer");
            txdr(0x00);
            assert_eq!(rxdr(&sys), 0xB2, "{what} SPI1 reg[0x11] via h7 transfer");
        }
    }

    // ── SD card over SPI (engine SdCard peer, all 7) ───────────────
    // Full CMD0/CMD8/ACMD41/CMD58 init + CMD24 write + CMD17 read
    // round-trip clocked through each map's SPI1 (F4 DR path on L5,
    // H7 TXDR/RXDR pipeline elsewhere; the h7 clock lags one byte —
    // poll-based phases absorb the shift, documented in sd_card.rs).
    #[test]
    fn m33_sd_over_spi_through_maps() {
        use crate::ext_devices::sd_card::{SdCard, SdCardConfig};
        fn mk_ext() -> crate::ext_devices::ExtDevices {
            let mut ext = crate::ext_devices::ExtDevices::default();
            ext.spi_sds.push(std::rc::Rc::new(std::cell::RefCell::new(
                SdCard::new(SdCardConfig { peripheral: "SPI1".into(), blocks: 8, cs: None }),
            )));
            ext
        }
        struct Spi1<'a> {
            sys: &'a crate::system::System,
            base: u32,
            h7: bool,
            prev: u8,
        }
        impl Spi1<'_> {
            fn clock(&mut self, v: u8) -> u8 {
                if self.h7 {
                    self.sys.p.write(self.sys, self.base + 0x20, 4, v as u32); // TXDR
                    let r = (self.sys.p.read(self.sys, self.base + 0x30, 4) & 0xFF) as u8; // RXDR
                    let ret = self.prev;
                    self.prev = r;
                    ret
                } else {
                    self.sys.p.write(self.sys, self.base + 0x0C, 4, v as u32); // DR
                    (self.sys.p.read(self.sys, self.base + 0x0C, 4) & 0xFF) as u8
                }
            }
            fn poll_r1(&mut self) -> u8 {
                for _ in 0..64 {
                    let r = self.clock(0xFF);
                    if r != 0xFF { return r; }
                }
                panic!("SD R1 timeout");
            }
            fn cmd(&mut self, idx: u8, arg: u32) -> u8 {
                let frame = [0x40 | idx, (arg >> 24) as u8, (arg >> 16) as u8, (arg >> 8) as u8, arg as u8, 0x95];
                for &bb in &frame { self.clock(bb); }
                self.poll_r1()
            }
        }
        for (svd, what, base, h7) in [
            (U575, "U575", 0x4001_3000u32, true), (U585, "U585", 0x4001_3000, true),
            (H563, "H563", 0x4001_3000, true), (H573, "H573", 0x4001_3000, true),
            (L552, "L552", 0x4001_3000, false), (L562, "L562", 0x4001_3000, false),
            (N657, "N657", 0x4200_3000, true),
        ] {
            let ext = mk_ext();
            let p = from_svd_ext(svd, &ext);
            let sys = crate::system::test_system_with_peripherals(p);
            if h7 {
                sys.p.write(&sys, base + 0x0C, 4, 1 << 22); // CFG2.MASTER
                sys.p.write(&sys, base + 0x08, 4, 7); // CFG1.DSIZE=7
                sys.p.write(&sys, base, 4, 1); // CR1.SPE
            } else {
                sys.p.write(&sys, base, 4, (1 << 9) | (1 << 8) | (1 << 6) | (1 << 2)); // SSM|SSI|SPE|MSTR
            }
            let mut spi = Spi1 { sys: &sys, base, h7, prev: 0xFF };
            // Init: CMD0 -> idle, CMD8 (SDv2 check), CMD55+ACMD41 loop,
            // CMD58 OCR with CCS.
            assert_eq!(spi.cmd(0, 0), 0x01, "{what} SD CMD0 R1 idle");
            assert_eq!(spi.cmd(8, 0x1AA), 0x01, "{what} SD CMD8 R1 idle");
            let _echo = [spi.clock(0xFF), spi.clock(0xFF), spi.clock(0xFF), spi.clock(0xFF)];
            let mut ready = false;
            for _ in 0..16 {
                assert_eq!(spi.cmd(55, 0), 0x01, "{what} SD CMD55 R1 idle");
                if spi.cmd(41, 0x4000_0000) == 0x00 { ready = true; break; }
            }
            assert!(ready, "{what} SD ACMD41 ready");
            assert_eq!(spi.cmd(58, 0), 0x00, "{what} SD CMD58 R1");
            let ocr = [spi.clock(0xFF), spi.clock(0xFF), spi.clock(0xFF), spi.clock(0xFF)];
            assert_ne!(ocr[0] & 0x40, 0, "{what} SD OCR CCS=1 (SDHC): {ocr:02x?}");
            // CMD24 write block 1: pattern, token 0xFE, 512 data + CRC.
            assert_eq!(spi.cmd(24, 1), 0x00, "{what} SD CMD24 R1");
            spi.clock(0xFE);
            for i in 0..512u32 { spi.clock(((i ^ 0x3C) & 0xFF) as u8); }
            spi.clock(0xFF); spi.clock(0xFF); // CRC placeholders
            let resp = spi.poll_r1();
            assert_eq!(resp & 0x1F, 0x05, "{what} SD CMD24 data accepted (resp {resp:#x})");
            // CMD17 read block 1 back.
            assert_eq!(spi.cmd(17, 1), 0x00, "{what} SD CMD17 R1");
            let mut tok = 0xFFu8;
            for _ in 0..64 { tok = spi.clock(0xFF); if tok != 0xFF { break; } }
            assert_eq!(tok, 0xFE, "{what} SD CMD17 data token");
            let mut got = Vec::with_capacity(512);
            for _ in 0..512 { got.push(spi.clock(0xFF)); }
            for i in 0..512u32 {
                assert_eq!(got[i as usize], ((i ^ 0x3C) & 0xFF) as u8,
                    "{what} SD block1 byte {i} round-trip");
            }
        }
    }

    // ── SDMMC host (CMD24/CMD17 through the SDIO model, all 7) ─────
    // Mirror sdio.rs cmd24_write_round_trips_through_cmd17 at each
    // map's SDMMC1 base (slot found by SVD base, card bound).
    #[test]
    fn m33_sdmmc_cmd24_cmd17_through_maps() {
        let count_base = count_now();
        for (svd, what, b) in [
            (U575, "U575", 0x420C_8000u32), (U585, "U585", 0x420C_8000),
            (H563, "H563", 0x4600_8000), (H573, "H573", 0x4600_8000),
            (L552, "L552", 0x420C_8000), (L562, "L562", 0x420C_8000),
            (N657, "N657", 0x4802_7000),
        ] {
            let p = from_svd_file(svd);
            let sys = crate::system::test_system_with_peripherals(p);
            {
                let mut bd = slot(&sys.p, b, "SDMMC1");
                let d = bd.as_any_mut().downcast_mut::<sdio::Sdio>()
                    .unwrap_or_else(|| panic!("{what} SDMMC1 slot is an Sdio"));
                d.bind_card(4);
            }
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            let mut cmd = |idx: u32, arg: u32| {
                wr(b + 0x08, arg);
                wr(b + 0x0C, 0x40 | idx);
            };
            cmd(0, 0); cmd(2, 0); cmd(3, 0);
            wr(b + 0x08, 0x01D0_0000); // RCA
            cmd(7, 0x01D0_0000); // Tran
            // CMD24 block 2: stage 4 words via FIFO, generous DTIMER.
            wr(b + 0x24, 0xFFFFF);
            wr(b + 0x28, 512);
            wr(b + 0x2C, 0);
            cmd(24, 2);
            for w in [0x1111_1111u32, 0x2222_2222, 0x3333_3333, 0x4444_4444] {
                wr(b + 0x80, w);
            }
            bump(20000);
            let sta = rd(b + 0x34);
            assert_ne!(sta & (1 << 8), 0, "{what} SDMMC DATAEND after CMD24, sta={sta:#x}");
            // CMD17 the same block back.
            wr(b + 0x28, 512);
            cmd(17, 2);
            bump(20000);
            let _ = rd(b + 0x34);
            assert_eq!(rd(b + 0x80), 0x1111_1111, "{what} SDMMC round-trip word 0");
            assert_eq!(rd(b + 0x80), 0x2222_2222, "{what} SDMMC round-trip word 1");
            assert_eq!(rd(b + 0x80), 0x3333_3333, "{what} SDMMC round-trip word 2");
            assert_eq!(rd(b + 0x80), 0x4444_4444, "{what} SDMMC round-trip word 3");
        }
        count_restore(count_base);
    }

    // ── DCMI capture (U5/H5/N6; L5 has no DCMI silicon) ────────────
    // Mirror dcmi.rs dma_reads_take_the_whole_frame_in_order: frame
    // fed by the harness, CAPTURE via the map, DR drains the whole
    // frame in order under DMA-read servicing, FRAME flag sets.
    #[test]
    fn m33_dcmi_capture_through_maps() {
        for (svd, what, b) in [
            (U575, "U575", 0x4202_C000u32), (U585, "U585", 0x4202_C000),
            (H563, "H563", 0x4202_C000), (H573, "H573", 0x4202_C000),
            (N657, "N657", 0x4802_8400),
        ] {
            crate::system::dcmi_feed_frame(8, 4, &(1u8..=32).collect::<Vec<u8>>());
            let p = from_svd_file(svd);
            let sys = crate::system::test_system_with_peripherals(p);
            sys.p.write(&sys, b, 4, 1); // CR CAPTURE rising: load the frame
            crate::system::set_dma_read_active(true);
            let mut got = Vec::new();
            for _ in 0..32 { got.push((sys.p.read(&sys, b + 0x28, 4) & 0xFF) as u8); } // DR
            crate::system::set_dma_read_active(false);
            assert_eq!(got, (1u8..=32).collect::<Vec<u8>>(),
                "{what} DCMI whole frame in order via DR");
            let ris = sys.p.read(&sys, b + 0x08, 4);
            assert_ne!(ris & (1 << 2), 0, "{what} DCMI FRAME flag set in RIS");
            assert_eq!(ris & (1 << 3), 0, "{what} DCMI no OVR under DMA drain");
            assert_eq!(sys.p.read(&sys, b, 4) & 1, 0, "{what} DCMI CAPTURE auto-clears at frame end");
            crate::system::dcmi_clear();
        }
    }

    // ── FMC (NAND bank + ECC datapath through the Fsmc slot) ───────
    // Register window at each map's FMC base (regs_at_zero seats);
    // data space via the slot's data-window entry. On regs_at_zero
    // maps the slot offset space is guest_addr-0x60000000-0x40000000
    // (access() adds reg_off back) — bank1 @ guest 0x70000000 enters
    // at 0xD000_0000. Mirrors fsmc.rs NAND/ECC pins.
    // Span law (this lane): on regs_at_zero maps the register slot and the
    // 0x60000000 data-window slot are FsmcWin aliases over ONE shared
    // Fsmc core, so this slot-direct evidence plus the bus-level
    // fmcspan_tests pins cover guest data-window routing.
    #[test]
    fn m33_fmc_nand_ecc_through_maps() {
        for (svd, what, b) in [
            (U575, "U575", 0x420D_0400u32), (U585, "U585", 0x420D_0400),
            (H563, "H563", 0x4700_0400), (H573, "H573", 0x4700_0400),
            (L552, "L552", 0x4402_0000), (L562, "L562", 0x4402_0000),
            (N657, "N657", 0x4802_4000),
        ] {
            let p = from_svd_file(svd);
            let sys = crate::system::test_system_with_peripherals(p);
            {
                let mut bd = slot(&sys.p, b, "FMC");
                let regs_at_zero = if let Some(f) = bd.as_any_mut().downcast_mut::<fsmc::Fsmc>() {
                    f.regs_at_zero()
                } else if let Some(w) = bd.as_any_mut().downcast_mut::<fsmc::FsmcWin>() {
                    w.core().borrow().regs_at_zero()
                } else {
                    panic!("{what} FMC slot is an Fsmc");
                };
                assert!(regs_at_zero, "{what} FMC regs seat at slot base (SVD base < 0x6000_0000)");
            }
            // BCR1/BTR1 stores through the bus at the SVD base.
            sys.p.write(&sys, b, 4, 0x1011); // BCR1
            assert_eq!(sys.p.read(&sys, b, 4), 0x1011, "{what} FMC BCR1 readback");
            sys.p.write(&sys, b + 4, 4, 0xFFFF_FFFF); // BTR1 (30-bit mask)
            assert_eq!(sys.p.read(&sys, b + 4, 4), 0x3FFF_FFFF, "{what} FMC BTR1 mask readback");
            // NAND backing on bank 1: NOR program semantics.
            sys.p.fsmc_bind_nand(1, 1024);
            {
                let mut bd = slot(&sys.p, b, "FMC");
                bd.write(&sys, 0xD000_0000, 0x00FF_00FF);
                assert_eq!(bd.read(&sys, 0xD000_0000), 0x00FF_00FF, "{what} FMC NAND program+read");
                bd.write(&sys, 0xD000_0000, 0xFFFF_FFFF);
                assert_eq!(bd.read(&sys, 0xD000_0000), 0x00FF_00FF, "{what} FMC NAND clears bits only");
            }
            sys.p.fsmc_nand_erase(1, 0, 4);
            {
                let mut bd = slot(&sys.p, b, "FMC");
                assert_eq!(bd.read(&sys, 0xD000_0000), 0xFFFF_FFFF, "{what} FMC NAND erase restores");
            }
            // ECC: PCR2 ECCEN rising clears ECCR2; page writes fold a
            // deterministic parity; identical page reproduces it, a
            // flipped bit changes it (fsmc.rs contract).
            sys.p.write(&sys, b + 0x60, 4, 1 << 6); // PCR2 ECCEN
            assert_eq!(sys.p.read(&sys, b + 0x74, 4), 0, "{what} FMC ECCR2 reset on ECCEN rise");
            let page = {
                let mut bd = slot(&sys.p, b, "FMC");
                for w in [0x1111u32, 0x2222, 0x3333, 0x4444] {
                    bd.write(&sys, 0xD000_0000, w);
                }
                bd.read(&sys, 0x74)
            };
            assert_ne!(page & 0xFF_FFFF, 0, "{what} FMC ECCR2 nonzero after page writes");
            sys.p.write(&sys, b + 0x60, 4, 0);
            sys.p.write(&sys, b + 0x60, 4, 1 << 6);
            assert_eq!(sys.p.read(&sys, b + 0x74, 4), 0, "{what} FMC ECCR2 cleared on re-rise");
            {
                let mut bd = slot(&sys.p, b, "FMC");
                for w in [0x1111u32, 0x2222, 0x3333, 0x4444] {
                    bd.write(&sys, 0xD000_0000, w);
                }
            }
            assert_eq!(sys.p.read(&sys, b + 0x74, 4), page, "{what} FMC identical page -> identical ECC");
            sys.p.write(&sys, b + 0x60, 4, 0);
            sys.p.write(&sys, b + 0x60, 4, 1 << 6);
            {
                let mut bd = slot(&sys.p, b, "FMC");
                for w in [0x1111u32, 0x2222, 0x3333, 0x4445] {
                    bd.write(&sys, 0xD000_0000, w);
                }
            }
            assert_ne!(sys.p.read(&sys, b + 0x74, 4), page, "{what} FMC bit flip changes ECC");
        }
    }

    // ── I2S/SAI audio capture (all 7) ──────────────────────────────
    // Mirror smallprove f446_i2s_sai pin: SAI1+SAI2 DR writes land in
    // host audio capture with SR=0x13 and SVD-seat pends.
    #[test]
    fn m33_sai_audio_through_maps() {
        for (svd, what, s1, s2, irq1, irq2) in [
            (U575, "U575", 0x4001_5400u32, 0x4001_5800u32, 90, 91),
            (U585, "U585", 0x4001_5400, 0x4001_5800, 90, 91),
            (H563, "H563", 0x4001_5400, 0x4001_5800, 88, 89),
            (H573, "H573", 0x4001_5400, 0x4001_5800, 88, 89),
            (L552, "L552", 0x4001_5400, 0x4001_5800, 90, 91),
            (L562, "L562", 0x4001_5400, 0x4001_5800, 90, 91),
            (N657, "N657", 0x4200_5800, 0x4200_5C00, 148, 150),
        ] {
            let _ = crate::system::audio_take_capture(); // drain global queue
            let p = from_svd_file(svd);
            let sys = crate::system::test_system_with_peripherals(p);
            sys.p.nvic.borrow_mut().clear_pending(irq1);
            sys.p.nvic.borrow_mut().clear_pending(irq2);
            sys.p.write(&sys, s1 + 0x14, 4, 1); // IM OVRUDRIE
            sys.p.write(&sys, s1 + 0x20, 4, 0xBEEF); // DR block A
            let sr1 = sys.p.read(&sys, s1 + 0x18, 4);
            let pend1 = sys.p.nvic.borrow().irq_pending(irq1);
            sys.p.write(&sys, s2 + 0x14, 4, 1);
            sys.p.write(&sys, s2 + 0x20, 4, 0xCAFE);
            let pend2 = sys.p.nvic.borrow().irq_pending(irq2);
            let captured = crate::system::audio_take_capture();
            sys.p.nvic.borrow_mut().clear_pending(irq1);
            sys.p.nvic.borrow_mut().clear_pending(irq2);
            assert_eq!(sr1, 0x13, "{what} SAI1 SR=0x13 after DR write");
            assert!(pend1, "{what} SAI1 DR write pends IRQ{irq1} (SVD)");
            assert!(pend2, "{what} SAI2 DR write pends IRQ{irq2} (SVD)");
            assert_eq!(captured, vec![0xBEEFu16, 0xCAFE],
                "{what} SAI1+SAI2 samples reach host audio capture");
        }
    }

    // ── VREFBUF + OPAMP register datapaths ─────────────────────────
    // Both models are documented register-stores (no analog load in
    // the model — vrefbuf.rs/opamp.rs headers); the pin proves the
    // SVD-seated reset values + field masks through each own map,
    // the tier accepted for these rows on G4/L4 (wave-2 §193).
    #[test]
    fn m33_vrefbuf_opamp_through_maps() {
        for (svd, what, vb) in [
            (U575, "U575", 0x4600_7400u32), (U585, "U585", 0x4600_7400),
            (H563, "H563", 0x4400_7400), (H573, "H573", 0x4400_7400),
            (L552, "L552", 0x4001_0030), (L562, "L562", 0x4001_0030),
            (N657, "N657", 0x4600_3C00),
        ] {
            let sys = crate::system::test_dummy_system();
            let p = from_svd_file(svd);
            // Slot-direct reads (G4 wave-2 precedent; the bus now
            // routes +0x30 to this slot ahead of the SYSCFG window —
            // bus-tier pin is seatfix2_vrefbuf_through_bus_...).
            let mut bd = slot(&p, vb, "VREFBUF");
            let v = bd.as_any_mut().downcast_mut::<vrefbuf::Vrefbuf>()
                .unwrap_or_else(|| panic!("{what} VREFBUF slot is a Vrefbuf"));
            assert_eq!(v.read(&sys, 0x00), 0x2, "{what} VREFBUF CSR reset HIZ");
            v.write(&sys, 0x00, 1 | (2 << 4)); // ENVR + VRS=2
            assert_eq!(v.read(&sys, 0x00), 1 | (2 << 4), "{what} VREFBUF CSR store");
            v.write(&sys, 0x04, 0x2A); // CCR TRIM
            assert_eq!(v.read(&sys, 0x04), 0x2A, "{what} VREFBUF CCR TRIM store");
        }
        // OPAMP U5 (mode 0 H7 masks @0x46005000): CSR1 keeps SVD fields.
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [(U575, "U575"), (U585, "U585")] {
            let p = from_svd_file(svd);
            let b = 0x4600_5000u32;
            p.write(&sys, b, 4, 0xFFFF_FFFF);
            let mask1: u32 = (1 << 0) | (1 << 1) | (3 << 2) | (3 << 5) | (1 << 8)
                | (1 << 11) | (3 << 12) | (0xF << 14) | (1 << 18) | (1 << 29);
            assert_eq!(p.read(&sys, b, 4), mask1, "{what} OPAMP1 CSR SVD-field mask");
            assert_eq!(p.read(&sys, b, 4) & (1 << 30), 0, "{what} OPAMP1 CALOUT reads 0 (no analog source)");
            p.write(&sys, b + 4, 4, 0xFFFF_FFFF); // OTR1
            assert_eq!(p.read(&sys, b + 4, 4), 0x1F1F, "{what} OPAMP1 OTR trim mask");
        }
        // OPAMP L5 (mode 1 L4 masks @0x40007800).
        for (svd, what) in [(L552, "L552"), (L562, "L562")] {
            let p = from_svd_file(svd);
            let b = 0x4000_7800u32;
            p.write(&sys, b, 4, 0xFFFF_FFFF);
            assert_eq!(p.read(&sys, b, 4), 0x77FF | (1 << 31),
                "{what} OPAMP1 CSR L4 mask incl. OPA_RANGE");
            p.write(&sys, b + 0x10, 4, 0xFFFF_FFFF); // OPAMP2 CSR
            assert_eq!(p.read(&sys, b + 0x10, 4), 0x77FF,
                "{what} OPAMP2 CSR drops OPA_RANGE (L4 law)");
        }
    }

    // ── TSC acquisition (U5/L5) ────────────────────────────────────
    // Mirror g4l4 L432 TSC pin: injected counts latch into IOGxCR on
    // START with EOAF. (IRQ seat: model pends the WB55 vector 39 —
    // U5/L5 SVD seat is 92; reported defect, not asserted here,
    // L432-pin precedent.)
    #[test]
    fn m33_tsc_acquisition_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [(U575, "U575"), (U585, "U585"), (L552, "L552"), (L562, "L562")] {
            let p = from_svd_file(svd);
            let tsc = 0x4002_4000u32;
            p.write(&sys, tsc, 4, 1 << 0); // CR TSCE
            {
                let mut bd = slot(&p, tsc, "TSC");
                let t = bd.as_any_mut().downcast_mut::<tsc::Tsc>()
                    .unwrap_or_else(|| panic!("{what} TSC slot is a Tsc"));
                t.set_group_count(1, 100);
                t.set_group_count(3, 200);
            }
            p.write(&sys, tsc + 0x30, 4, 0x5); // IOGCSR groups 1+3 enable
            p.write(&sys, tsc + 0x04, 4, 1 << 0); // IER EOAFIE
            p.write(&sys, tsc + 0x08, 4, 1 << 0); // ICR drop stale EOAF
            p.write(&sys, tsc, 4, (1 << 0) | (1 << 1)); // CR TSCE|START
            assert_ne!(p.read(&sys, tsc + 0x0C, 4) & (1 << 0), 0, "{what} TSC EOAF set at completion");
            assert_eq!(p.read(&sys, tsc, 4) & (1 << 1), 0, "{what} TSC START self-clears");
            assert_eq!(p.read(&sys, tsc + 0x34, 4), 100, "{what} TSC IOG1CR = injected count");
            assert_eq!(p.read(&sys, tsc + 0x3C, 4), 200, "{what} TSC IOG3CR = injected count");
            assert_eq!(p.read(&sys, tsc + 0x38, 4), 0, "{what} TSC disabled group untouched");
        }
    }

    // ── CRS sync datapath (U5/H5/L5; N6 has no CRS silicon) ────────
    // Mirror g4l4 CRS pin + per-map IRQ seat (injected from SVD:
    // U5/L5=74, H5=75 — crs.rs §205 fix).
    #[test]
    fn m33_crs_sync_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what, irq) in [
            (U575, "U575", 74), (U585, "U585", 74),
            (H563, "H563", 75), (H573, "H573", 75),
            (L552, "L552", 74), (L562, "L562", 74),
        ] {
            let p = from_svd_file(svd);
            let base = 0x4000_6000u32;
            assert_eq!(p.read(&sys, base + 0x04, 4), 0x2022_BB7F, "{what} CRS CFGR reset (SVD)");
            p.write(&sys, base + 0x04, 4, 0xFFFF_FFFF);
            assert_eq!(p.read(&sys, base + 0x04, 4), 0xB7FF_FFFF,
                "{what} CRS CFGR stores defined bits only");
            p.write(&sys, base + 0x04, 4, 0x2022_BB7F); // restore RELOAD
            p.write(&sys, base, 4, (1 << 5) | (1 << 0) | (1 << 3)); // CEN|SYNCOKIE|ESYNCIE
            {
                let mut bd = slot(&p, base, "CRS");
                let c = bd.as_any_mut().downcast_mut::<crs::Crs>()
                    .unwrap_or_else(|| panic!("{what} CRS slot is a Crs"));
                assert_eq!(c.irq(), irq, "{what} CRS IRQ seat from SVD census");
                c.sync_event(&sys);
            }
            let isr = p.read(&sys, base + 0x08, 4);
            assert_ne!(isr & (1 << 0), 0, "{what} CRS SYNCOKF latched");
            assert_ne!(isr & (1 << 3), 0, "{what} CRS ESYNCF latched");
            assert_eq!(isr >> 16, 0xBB7F, "{what} CRS FECAP = RELOAD (perfect lock)");
            assert!(sys.p.nvic.borrow().irq_pending(irq), "{what} CRS SYNCOKIE pends IRQ{irq} (SVD)");
            sys.p.nvic.borrow_mut().clear_pending(irq);
            p.write(&sys, base + 0x0C, 4, (1 << 0) | (1 << 3)); // ICR SYNCOKC|ESYNCC
            assert_eq!(p.read(&sys, base + 0x08, 4) & 0x9, 0, "{what} CRS ICR clears SYNCOKF/ESYNCF");
        }
    }

    // ── DMA2D job staging + completion (U5/N6) ─────────────────────
    // Execution contract (dma2d.rs): CR START validates + stages the
    // job for the JS driver; job_done sets TCIF + clears START.
    // Bad geometry raises CEIF with nothing staged. IRQ seat comes
    // from the SVD census (§208 lane's irq_num injection: U5=118,
    // N6=60). (This pin completes via the slot; the dma2d_job_done()
    // host-fn path on every base is seatfix2_dma2d_job_done_... .)
    #[test]
    fn m33_dma2d_job_through_maps() {
        for (svd, what, b, irq) in [
            (U575, "U575", 0x4002_B000u32, 118), (U585, "U585", 0x4002_B000, 118),
            (N657, "N657", 0x4802_1000, 60),
        ] {
            let p = from_svd_file(svd);
            let sys = crate::system::test_system_with_peripherals(p);
            let _ = dma2d::take_job(); // drain any stale global job
            // CEIF: START with NLR=0 stages nothing.
            sys.p.write(&sys, b, 4, (3 << 16) | 1); // R2M + START, NLR=0
            assert_ne!(sys.p.read(&sys, b + 0x04, 4) & (1 << 5), 0,
                "{what} DMA2D CEIF on zero-size START");
            assert!(dma2d::take_job().is_none(), "{what} DMA2D nothing staged on CEIF");
            sys.p.write(&sys, b + 0x08, 4, 1 << 5); // IFCR clear CEIF
            // R2M job: 32x16 ARGB8888 fill red into OMAR.
            sys.p.write(&sys, b + 0x3C, 4, 0x2000_1000); // OMAR
            sys.p.write(&sys, b + 0x44, 4, (32 << 16) | 16); // NLR 32x16
            sys.p.write(&sys, b + 0x34, 4, 0); // OPFCCR ARGB8888 out
            sys.p.write(&sys, b + 0x38, 4, 0xFFFF_0000); // OCOLR red
            sys.p.write(&sys, b, 4, (3 << 16) | (1 << 9) | 1); // R2M + TCIE + START
            let job = dma2d::take_job().unwrap_or_else(|| panic!("{what} DMA2D job staged"));
            assert_eq!(&job[0..3], &[3, 32, 16], "{what} DMA2D job mode/geometry");
            assert_eq!(job[9], 0x2000_1000, "{what} DMA2D job OMAR");
            assert_eq!(job[12], 0xFFFF_0000, "{what} DMA2D job OCOLR");
            {
                let mut bd = slot(&sys.p, b, "DMA2D");
                let d = bd.as_any_mut().downcast_mut::<dma2d::Dma2d>()
                    .unwrap_or_else(|| panic!("{what} DMA2D slot is a Dma2d"));
                d.job_done(&sys);
            }
            assert_ne!(sys.p.read(&sys, b + 0x04, 4) & (1 << 1), 0,
                "{what} DMA2D TCIF after job_done");
            assert!(sys.p.nvic.borrow().irq_pending(irq),
                "{what} DMA2D TCIE pends IRQ{irq} (SVD seat)");
            sys.p.nvic.borrow_mut().clear_pending(irq);
            assert_eq!(sys.p.read(&sys, b, 4) & 1, 0, "{what} DMA2D START cleared at completion");
        }
    }

    // ── JPEG decode (N657; U575/U585 have no JPEG block) ───────────
    // PIL 4:4:4 stream (16x16 solid grey, quality 90) decoded through
    // the N657 map's JPEG slot with header parsing; mirrors
    // jpeg.rs pil_vector_decodes_444 (EOCF/no-error/output length).
const PIL16_GREY_JPG: &[u8] = &[
    0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x02, 0x01, 0x01, 0x01, 0x01, 0x01, 0x02,
    0x01, 0x01, 0x01, 0x02, 0x02, 0x02, 0x02, 0x02, 0x04, 0x03, 0x02, 0x02, 0x02, 0x02, 0x05, 0x04,
    0x04, 0x03, 0x04, 0x06, 0x05, 0x06, 0x06, 0x06, 0x05, 0x06, 0x06, 0x06, 0x07, 0x09, 0x08, 0x06,
    0x07, 0x09, 0x07, 0x06, 0x06, 0x08, 0x0b, 0x08, 0x09, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x06, 0x08,
    0x0b, 0x0c, 0x0b, 0x0a, 0x0c, 0x09, 0x0a, 0x0a, 0x0a, 0xff, 0xdb, 0x00, 0x43, 0x01, 0x02, 0x02,
    0x02, 0x02, 0x02, 0x02, 0x05, 0x03, 0x03, 0x05, 0x0a, 0x07, 0x06, 0x07, 0x0a, 0x0a, 0x0a, 0x0a,
    0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a,
    0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a,
    0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0xff, 0xc0,
    0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x10, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11,
    0x01, 0xff, 0xc4, 0x00, 0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09,
    0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05,
    0x05, 0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
    0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23,
    0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17,
    0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a,
    0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a,
    0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a,
    0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99,
    0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7,
    0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5,
    0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1,
    0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xff, 0xc4, 0x00, 0x1f, 0x01, 0x00, 0x03,
    0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x11, 0x00,
    0x02, 0x01, 0x02, 0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77, 0x00,
    0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13,
    0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15,
    0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27,
    0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88,
    0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6,
    0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4,
    0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2,
    0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9,
    0xfa, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0x28,
    0x03, 0x73, 0xe2, 0xc7, 0x59, 0x7e, 0x86, 0xbc, 0xff, 0x00, 0x0f, 0x7e, 0xc9, 0xf9, 0x0f, 0xd1,
    0x77, 0x7a, 0x1f, 0x23, 0x0e, 0xbd, 0x03, 0xf5, 0xe3, 0x73, 0xe2, 0xc7, 0x59, 0x7e, 0x86, 0xbc,
    0xff, 0x00, 0x0f, 0x7e, 0xc9, 0xf9, 0x0f, 0xd1, 0x77, 0x7a, 0x1f, 0x23, 0xff, 0xd9,
    ];

    #[test]
    fn n657_jpeg_decode_through_map() {
        let p = from_svd_file(N657);
        let sys = crate::system::test_system_with_peripherals(p);
        let b = 0x4802_3000u32;
        {
            let mut bd = slot(&sys.p, b, "JPEG");
            assert!(bd.as_any_mut().downcast_mut::<jpeg::Jpeg>().is_some(),
                "N657 JPEG slot is a Jpeg");
        }
        assert_eq!(sys.p.read(&sys, b + 0x34, 4), 0x06, "N657 JPEG SR reset IFTF|IFNFF");
        sys.p.write(&sys, b + 0x30, 4, 1 << 0); // CR JCEN
        sys.p.write(&sys, b + 0x04, 4, (1 << 8) | (1 << 3)); // CONFR1 HDR|DE
        sys.p.write(&sys, b, 4, 1); // START
        let mut i = 0;
        while i < PIL16_GREY_JPG.len() {
            let mut w = 0u32;
            for k in 0..4 {
                if i + k < PIL16_GREY_JPG.len() {
                    w |= (PIL16_GREY_JPG[i + k] as u32) << (8 * k);
                }
            }
            sys.p.write(&sys, b + 0x40, 4, w); // DIR input FIFO
            i += 4;
        }
        let sr = sys.p.read(&sys, b + 0x34, 4);
        let err = {
            let mut bd = slot(&sys.p, b, "JPEG");
            let j = bd.as_any_mut().downcast_mut::<jpeg::Jpeg>().unwrap();
            (j.error(), j.last_error())
        };
        assert_ne!(sr & (1 << 5), 0, "N657 JPEG SR EOCF at decode completion (SR={sr:#x} err={err:?})");
        assert_eq!(sr & 1, 0, "N657 JPEG SR ERROR clear (SR={sr:#x} err={err:?})");
        assert_ne!(sr & (1 << 6), 0, "N657 JPEG SR HPDF (header parsed)");
        let c1 = sys.p.read(&sys, b + 0x04, 4);
        assert_eq!((c1 >> 16) & 0xFFFF, 16, "N657 JPEG YSIZE from SOF");
        assert_eq!(c1 & 0x3, 2, "N657 JPEG NF=3 components from SOF");
        assert_eq!((sys.p.read(&sys, b + 0x0C, 4) >> 16) & 0xFFFF, 16, "N657 JPEG XSIZE from SOF");
        assert_eq!(sys.p.read(&sys, b + 0x08, 4) & 0x03FF_FFFF, 3, "N657 JPEG NMCU=4-1");
        // Drain DOR@0x44 while OFNEF (SR bit4): 4 MCUs x 192 bytes.
        let mut out = Vec::new();
        loop {
            if sys.p.read(&sys, b + 0x34, 4) & (1 << 4) == 0 { break; }
            let w = sys.p.read(&sys, b + 0x44, 4);
            for k in 0..4 {
                if out.len() < 768 { out.push(((w >> (8 * k)) & 0xFF) as u8); }
            }
        }
        assert_eq!(out.len(), 768, "N657 JPEG decoded 4 MCUs x 3 comps x 64B");
        // First MCU Y block: solid grey 128 ±4 (PIL decode tolerance).
        assert!(out[..64].iter().all(|&v| (120..=136).contains(&v)),
            "N657 JPEG Y block near grey 128 (first bytes {:?})", &out[..8]);
    }

    // ── Ethernet MAC + MDIO (H5/N6; U5/L5 have no ETH silicon) ────
    // MACCR RE|TE config readback + MDIO PHY write/read round-trip
    // (MACMIIAR MB completes on tick; BMSR link bit live).
    #[test]
    fn m33_eth_maccr_mdio_through_maps() {
        let count_base = count_now();
        for (svd, what, b) in [
            (H563, "H563", 0x4002_8000u32), (H573, "H573", 0x4002_8000),
            (N657, "N657", 0x4803_6000),
        ] {
            let p = from_svd_file(svd);
            let sys = crate::system::test_system_with_peripherals(p);
            {
                let mut bd = slot(&sys.p, b, "ETH");
                assert!(bd.as_any_mut().downcast_mut::<eth::EthernetMac>().is_some(),
                    "{what} ETH slot is an EthernetMac");
            }
            eth::eth_set_link(&sys, true);
            // MACCR: RE(bit2)|TE(bit3) store + readback.
            sys.p.write(&sys, b, 4, (1 << 2) | (1 << 3));
            assert_eq!(sys.p.read(&sys, b, 4) & 0xC, 0xC, "{what} ETH MACCR RE|TE readback");
            // MDIO read BMSR (PA0 RA1): MB completes on tick.
            let miiar = |ra: u32, mw: u32| (0u32 << 11) | (ra << 6) | (2 << 2) | (mw << 1) | 1;
            sys.p.write(&sys, b + 0x10, 4, miiar(1, 0));
            bump(1000);
            tick_slot(&sys, b, "ETH");
            assert_eq!(sys.p.read(&sys, b + 0x10, 4) & 1, 0, "{what} ETH MII MB cleared after tick");
            let bmsr = sys.p.read(&sys, b + 0x14, 4);
            assert_ne!(bmsr & (1 << 2), 0, "{what} ETH BMSR link bit (RA1 read {bmsr:#x})");
            assert_ne!(bmsr & (1 << 5), 0, "{what} ETH BMSR AN-done bit");
            // MDIO write reg0 = 0x1200 (100M full-duplex forced), read back.
            sys.p.write(&sys, b + 0x14, 4, 0x1200); // MACMIIDR wdata
            sys.p.write(&sys, b + 0x10, 4, miiar(0, 1));
            bump(1000);
            tick_slot(&sys, b, "ETH");
            sys.p.write(&sys, b + 0x10, 4, miiar(0, 0));
            bump(1000);
            tick_slot(&sys, b, "ETH");
            assert_eq!(sys.p.read(&sys, b + 0x14, 4) & 0xFFFF, 0x1200,
                "{what} ETH PHY reg0 MDIO write+read round-trip");
            // MAC address registers store (MACA0HR/LR @0x40/0x44;
            // HR write keeps [15:0], readback ORs the AE bit31).
            sys.p.write(&sys, b + 0x40, 4, 0xA1B2_C3D4);
            sys.p.write(&sys, b + 0x44, 4, 0xE5F6_0718);
            assert_eq!(sys.p.read(&sys, b + 0x40, 4), 0x8000_C3D4, "{what} ETH MACA0HR store+AE");
            assert_eq!(sys.p.read(&sys, b + 0x44, 4), 0xE5F6_0718, "{what} ETH MACA0LR store");
        }
        count_restore(count_base);
    }

    // ── DMAMUX (L5 pair) ───────────────────────────────────────────
    // Mirror g4l4 DMAMUX pin: C0CR reset, C1CR DMAREQ_ID store masks.
    // (CSELR routing is store-only by design in the DMA model —
    // dma.rs header; same tier as the G4 ✅.)
    #[test]
    fn m33_dmamux_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [(L552, "L552"), (L562, "L562")] {
            let p = from_svd_file(svd);
            let b = 0x4002_0800u32;
            {
                let mut bd = slot(&p, b, "DMAMUX1");
                assert!(bd.as_any_mut().downcast_mut::<dmamux::Dmamux>().is_some(),
                    "{what} DMAMUX1 slot is a Dmamux");
            }
            assert_eq!(p.read(&sys, b, 4), 0, "{what} DMAMUX C0CR reset 0");
            p.write(&sys, b + 4, 4, 0xFFFF_FFFF); // C1CR
            let r = p.read(&sys, b + 4, 4);
            assert_eq!(r & 0x7F, 0x7F, "{what} DMAMUX C1CR DMAREQ_ID stores");
            assert_eq!(r & (1 << 7), 0, "{what} DMAMUX C1CR reserved bit7 dropped");
            assert_eq!(r >> 27, 0, "{what} DMAMUX C1CR SYNC_ID is 3 bits");
        }
    }

    // ── Census absences behind the N/A corrections (U5 JPEG,
    // N657 DMAMUX/MDMA/BDMA: no such peripheral block in the SVD —
    // presence judged by SVD census, F756 JPEG precedent) ─────────
    #[test]
    fn m33_census_absences() {
        fn has_slot_of<T: 'static>(p: &Peripherals) -> bool {
            p.peripherals.iter().any(|s| {
                s.peripheral.borrow_mut().as_any_mut().downcast_mut::<T>().is_some()
            })
        }
        for (svd, what) in [(U575, "U575"), (U585, "U585")] {
            let p = from_svd_file(svd);
            assert!(!has_slot_of::<jpeg::Jpeg>(&p),
                "{what} has no JPEG slot (SVD census: no JPEG peripheral block)");
        }
        let p = from_svd_file(N657);
        assert!(!has_slot_of::<dmamux::Dmamux>(&p), "N657 has no DMAMUX slot (GPDMA-internal routing)");
        assert!(!has_slot_of::<mdma::Mdma>(&p), "N657 has no MDMA slot (SVD census)");
        assert!(!has_slot_of::<bdma::Bdma>(&p), "N657 has no BDMA slot (SVD census)");
    }
}

// Wave-3 functional proofs for the STM32F767ZI/F756ZG/F765II/F769II
// columns (2026-12-15): the ⚠️ datapath rows held by wave 2
// (f7prove2 §190) — I2C/SPI transfers, SD-over-SPI, SDMMC, DCMI,
// QUADSPI, DMA, DMA2D, JPEG, DFSDM, CEC, SPDIFRX, LPTIM, I2S/SAI,
// F769 LTDC touch — exercised through EACH chip's own SVD map
// (smallprove/f446 + model-pin patterns). Test-only module; the one
// runtime change in this lane is the flagged DMA2D IRQ seat
// override in from_svd (SDMMC1-class maps take the SVD vector;
// F429/F469 keep CMSIS 56). Global-state pins (audio capture, QSPI
// registry, DCMI frame queue, DMA2D job, INSTRUCTION_COUNT bumps)
// follow the single-threaded convention.
#[cfg(test)]
mod f7prove3_tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn sys_of(svd: &'static str) -> std::rc::Rc<crate::system::System> {
        let p = Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        crate::system::test_system_with_peripherals(p)
    }

    fn sys_of_ext(
        svd: &'static str,
        ext: &crate::ext_devices::ExtDevices,
    ) -> std::rc::Rc<crate::system::System> {
        let p = Peripherals::from_svd(svd, crate::system::dummy_gpio(), ext);
        crate::system::test_system_with_peripherals(p)
    }

    fn tick_slot(sys: &crate::system::System, base: u32, what: &str) {
        let slot = sys.p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"));
        slot.peripheral.borrow_mut().tick(sys);
    }

    // (svd, label, has_dfsdm, has_jpeg)
    const MAPS: [(&str, &str, bool, bool); 4] = [
        (include_str!("../../../site/vendor/stm32f767.svd"), "F767", true, true),
        (include_str!("../../../site/vendor/stm32f756.svd"), "F756", false, false),
        (include_str!("../../../site/vendor/stm32f765.svd"), "F765", true, false),
        (include_str!("../../../site/vendor/stm32f769.svd"), "F769", true, true),
    ];

    // I2C1 master transfer through each map (wb layout: the F7 SVDs
    // carry TIMINGR+ISR so the wb flip engages — CR2@0x04 START@13 /
    // NBYTES@16, ISR@0x18 RXNE@2/TC@6, RXDR@0x24, TXDR@0x28):
    // eeprom write [01 02 11 22 33] -> TC, pointer write, readback
    // [11 22 33] exact (mirrors i2c.rs wb_eeprom_write_read_roundtrip).
    #[test]
    fn f7_i2c_wb_master_eeprom_through_maps() {
        use crate::ext_devices::i2c_eeprom::{I2cEeprom, I2cEepromConfig};
        for (svd, what, _, _) in &MAPS {
            let mut ext = crate::ext_devices::ExtDevices::default();
            ext.i2c_eeproms.push(std::rc::Rc::new(std::cell::RefCell::new(
                I2cEeprom::new(I2cEepromConfig {
                    peripheral: "I2C1".into(), address: 0x51, size: 8192,
                    content: vec![0xFF; 8192],
                }),
            )));
            let sys = sys_of_ext(svd, &ext);
            let b = 0x4000_5400u32; // I2C1
            {
                let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                    .unwrap_or_else(|| panic!("{what} I2C1 slot must claim at {b:#x}"));
                let mut bd = slot.peripheral.borrow_mut();
                let i = bd.as_any_mut().downcast_mut::<i2c::I2c>()
                    .unwrap_or_else(|| panic!("{what} I2C1 slot is an I2c"));
                assert!(i.wb_layout(), "{what} I2C1 wb_layout engaged (TIMINGR+ISR SVD)");
            }
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(b, 0xD7); // CR1 PE + all ints
            wr(b + 0x04, 0xA2 | (1 << 13) | (5 << 16)); // CR2 SADD|START|NBYTES=5
            for x in [0x01u32, 0x02, 0x11, 0x22, 0x33] {
                wr(b + 0x28, x); // TXDR
            }
            assert_ne!(rd(b + 0x18) & (1 << 6), 0, "{what} I2C1 TC after 5/5 write bytes");
            wr(b + 0x04, 1 << 14); // STOP
            assert_ne!(rd(b + 0x18) & (1 << 5), 0, "{what} I2C1 STOPF after STOP");
            wr(b + 0x1C, 1 << 5); // ICR STOPCF
            wr(b + 0x04, 0xA2 | (1 << 13) | (2 << 16)); // pointer write
            wr(b + 0x28, 0x01);
            wr(b + 0x28, 0x02);
            assert_ne!(rd(b + 0x18) & (1 << 6), 0, "{what} I2C1 TC after pointer write");
            wr(b + 0x04, 1 << 14); // STOP
            wr(b + 0x1C, 1 << 5);
            wr(b + 0x04, 0xA3 | (1 << 10) | (1 << 13) | (3 << 16)); // read 3
            assert_ne!(rd(b + 0x18) & (1 << 2), 0, "{what} I2C1 RXNE on read");
            assert_eq!(rd(b + 0x24) & 0xFF, 0x11, "{what} I2C1 read byte0 exact");
            assert_eq!(rd(b + 0x24) & 0xFF, 0x22, "{what} I2C1 read byte1 exact");
            assert_eq!(rd(b + 0x24) & 0xFF, 0x33, "{what} I2C1 read byte2 exact");
            let isr = rd(b + 0x18);
            assert_ne!(isr & (1 << 6), 0, "{what} I2C1 RX TC after 3/3");
            assert_eq!(isr & (1 << 2), 0, "{what} I2C1 RXNE clear at TC");
        }
    }

    // SPI1 master transfer through each map: MFRC-framing regfile peer
    // (init[0x10..]=A1 B2 C3), DMA-backlog pattern clocks addr+dummies
    // then drains status+regs in order (mirrors spi.rs
    // f4_rx_fifo_drains_dma_backlog_in_order at the F7 SPI1 base).
    #[test]
    fn f7_spi_master_regfile_through_maps() {
        use crate::ext_devices::spi_regfile::{SpiRegFile, SpiRegFileConfig, FRAMING_MFRC};
        for (svd, what, _, _) in &MAPS {
            let mut init = vec![0u8; 128];
            init[0x10] = 0xA1; init[0x11] = 0xB2; init[0x12] = 0xC3;
            let mut ext = crate::ext_devices::ExtDevices::default();
            ext.spi_regfiles.push(std::rc::Rc::new(std::cell::RefCell::new(
                SpiRegFile::new(SpiRegFileConfig {
                    peripheral: "SPI1".into(), cs: None, size: 128,
                    init, status: 0x00, framing: FRAMING_MFRC, ro_mask: vec![],
                }),
            )));
            let sys = sys_of_ext(svd, &ext);
            let b = 0x4001_3000u32; // SPI1
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(b, (1 << 6) | (1 << 2)); // CR1 SPE|MSTR
            crate::system::set_dma_write_active(true);
            wr(b + 0x0C, 0x80 | 0x10); // DR read-addr byte
            wr(b + 0x0C, 0x00);
            wr(b + 0x0C, 0x00);
            wr(b + 0x0C, 0x00);
            crate::system::set_dma_write_active(false);
            assert_eq!(rd(b + 0x0C) & 0xFF, 0x00, "{what} SPI1 addr-phase status");
            assert_eq!(rd(b + 0x0C) & 0xFF, 0xA1, "{what} SPI1 reg[0x10] exact");
            assert_eq!(rd(b + 0x0C) & 0xFF, 0xB2, "{what} SPI1 reg[0x11] exact");
            assert_eq!(rd(b + 0x0C) & 0xFF, 0xC3, "{what} SPI1 reg[0x12] exact");
        }
    }

    // SD card over SPI through each map: engine SdCard device on SPI1
    // (CS PB12 via GPIOB ODR), CMD0/55/ACMD41 init handshake then
    // CMD17 block-3 read of 512 seeded bytes in-transfer (mirrors
    // sd_card.rs cmd17_through_spi_registers at the F7 SPI1 base).
    #[test]
    fn f7_sd_over_spi_through_maps() {
        use crate::ext_devices::sd_card::{SdCard, SdCardConfig};
        for (svd, what, _, _) in &MAPS {
            let dev = std::rc::Rc::new(std::cell::RefCell::new(SdCard::new(SdCardConfig {
                peripheral: "SPI1".into(),
                blocks: 4,
                cs: Some("PB12".into()),
            })));
            {
                let mut img = vec![0xFFu8; 4 * 512];
                for i in 0..512 {
                    img[3 * 512 + i] = (i ^ 0x3C) as u8;
                }
                dev.borrow_mut().load_image(&img);
            }
            let mut ext = crate::ext_devices::ExtDevices::default();
            ext.spi_sds.push(dev);
            let sys = sys_of_ext(svd, &ext);
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            // GPIOB: PB12 output CS idle high (SPI1 AF bits stored too).
            wr(0x4002_0400, (1u32 << 24) | (2 << 26) | (2 << 28) | (2 << 30));
            wr(0x4002_0414, 1 << 12);
            let spi = 0x4001_3000u32; // SPI1
            wr(spi, 0x364); // CR1 master (sd_card.rs pin value)
            wr(spi, 0x364 | 0x40); // + SPE
            let mut tr = |byte: u8| -> u8 {
                wr(spi + 0x0C, byte as u32);
                rd(spi + 0x0C) as u8
            };
            wr(0x4002_0414, 1 << (12 + 16)); // CS low
            let mut cmdr = |idx: u8, arg: u32| -> u8 {
                for x in [0x40 | idx, (arg >> 24) as u8, (arg >> 16) as u8,
                          (arg >> 8) as u8, arg as u8, 0xFF] {
                    tr(x);
                }
                tr(0xFF); // discard first fill (SdFat drops one byte)
                for _ in 0..10 {
                    let v = tr(0xFF);
                    if v != 0xFF {
                        return v;
                    }
                }
                0xFF
            };
            assert_eq!(cmdr(0, 0), 0x01, "{what} SD CMD0 R1 idle");
            assert_eq!(cmdr(55, 0), 0x01, "{what} SD CMD55 R1");
            assert_eq!(cmdr(41, 0), 0x01, "{what} SD ACMD41 busy");
            assert_eq!(cmdr(55, 0), 0x01, "{what} SD CMD55 R1 (2nd)");
            assert_eq!(cmdr(41, 0), 0x00, "{what} SD ACMD41 ready");
            assert_eq!(cmdr(17, 3), 0x00, "{what} SD CMD17 R1");
            assert_eq!(tr(0xFF), 0xFE, "{what} SD CMD17 data token");
            for i in 0..512 {
                assert_eq!(tr(0xFF), (i ^ 0x3C) as u8, "{what} SD block byte {i} exact");
            }
            wr(0x4002_0414, 1 << 12); // CS high
        }
    }

    // SDMMC1 host through each map: bind_card(4), CMD0/2/3 + CMD7 to
    // Tran, CMD24 writes 4 FIFO words (DATAEND), CMD17 reads them
    // back exact (mirrors sdio.rs cmd24_write_round_trips_through_cmd17
    // at the F7 SDMMC1 base @0x40012C00).
    #[test]
    fn f7_sdmmc_cmd24_cmd17_through_maps() {
        for (svd, what, _, _) in &MAPS {
            let sys = sys_of(svd);
            let b = 0x4001_2C00u32; // SDMMC1
            {
                let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                    .unwrap_or_else(|| panic!("{what} SDMMC1 slot must claim at {b:#x}"));
                let mut bd = slot.peripheral.borrow_mut();
                bd.as_any_mut().downcast_mut::<sdio::Sdio>()
                    .unwrap_or_else(|| panic!("{what} SDMMC1 slot is an Sdio"))
                    .bind_card(4);
            }
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            let mut cmd = |idx: u32, arg: u32| {
                wr(b + 0x08, arg);
                wr(b + 0x0C, 0x40 | idx);
            };
            cmd(0, 0);
            cmd(2, 0);
            cmd(3, 0);
            wr(b + 0x08, 0x01D0_0000); // RCA
            cmd(7, 0x01D0_0000); // Tran
            // CMD24 block 2: stage 4 words via FIFO.
            wr(b + 0x24, 0xFFFFF); // DTIMER
            wr(b + 0x28, 512); // DLEN
            wr(b + 0x2C, 0); // DCTRL
            cmd(24, 2);
            for w in [0x1111_1111u32, 0x2222_2222, 0x3333_3333, 0x4444_4444] {
                wr(b + 0x80, w);
            }
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(20000, Ordering::Relaxed);
            tick_slot(&sys, b, what);
            let sta = rd(b + 0x34);
            // CMD17 the same block back.
            wr(b + 0x28, 512);
            cmd(17, 2);
            crate::system::INSTRUCTION_COUNT.fetch_add(20000, Ordering::Relaxed);
            tick_slot(&sys, b, what);
            let _ = rd(b + 0x34);
            let w0 = rd(b + 0x80);
            let w1 = rd(b + 0x80);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            assert_ne!(sta & (1 << 8), 0, "{what} SDMMC1 DATAEND after CMD24, sta={sta:#x}");
            assert_eq!(w0, 0x1111_1111, "{what} SDMMC1 CMD17 round-trip word 0");
            assert_eq!(w1, 0x2222_2222, "{what} SDMMC1 CMD17 round-trip word 1");
        }
    }

    // DCMI through each map: JS-fed 8x4 frame, CAPTURE, DMA-path DR
    // reads deliver all 32 pixels in order; FRAME ris + IRQ78 pend
    // (mirrors dcmi.rs dma_reads_take_the_whole_frame_in_order).
    #[test]
    fn f7_dcmi_frame_through_maps() {
        for (svd, what, _, _) in &MAPS {
            crate::system::dcmi_feed_frame(8, 4, &(1u8..=32).collect::<Vec<u8>>());
            let sys = sys_of(svd);
            let b = 0x5005_0000u32; // DCMI
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            sys.p.nvic.borrow_mut().clear_pending(78);
            wr(b + 0x0C, 1 << 2); // IER FRAMEIE
            wr(b, 1); // CR CAPTURE rising: load the frame
            crate::system::set_dma_read_active(true);
            let got: Vec<u8> = (0..32).map(|_| rd(b + 0x28) as u8).collect();
            crate::system::set_dma_read_active(false);
            tick_slot(&sys, b, what);
            let ris = rd(b + 0x08);
            let pend = sys.p.nvic.borrow().irq_pending(78);
            sys.p.nvic.borrow_mut().clear_pending(78);
            crate::system::dcmi_clear();
            assert_eq!(got, (1u8..=32).collect::<Vec<u8>>(),
                "{what} DCMI DMA-path pixels in order");
            assert_ne!(ris & (1 << 2), 0, "{what} DCMI FRAME flag set");
            assert!(pend, "{what} DCMI FRAMEIE pends IRQ78 (SVD)");
        }
    }

    // QUADSPI indirect read through each map: registered flash image
    // services CCR read @0xA0001000 — TC latches before DR drain,
    // first word exact little-endian (mirrors qspi.rs
    // indirect_read_returns_flash_bytes at the F7 base).
    #[test]
    fn f7_qspi_indirect_read_through_maps() {
        for (svd, what, _, _) in &MAPS {
            qspi::qspi_register_flash("QUADSPI",
                &[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC]);
            let sys = sys_of(svd);
            let b = 0xA000_1000u32; // QUADSPI
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(b, 1); // CR EN
            wr(b + 0x18, 0); // AR = 0
            wr(b + 0x10, 3); // DLR = 3 -> 4 bytes
            wr(b + 0x14, (1 << 26) | (1 << 24) | 0xEB); // CCR indirect read
            let sr = rd(b + 0x08);
            let w0 = rd(b + 0x20);
            qspi::qspi_clear_flash();
            assert_ne!(sr & (1 << 1), 0, "{what} QSPI TC latched before DR drain");
            assert_eq!(sr & (1 << 5), 0, "{what} QSPI BUSY clear at completion");
            assert_eq!(w0, 0x4433_2211, "{what} QSPI indirect-read word exact");
        }
    }

    // DMA1 stream0 mem2mem through each map (F4 stream seats
    // CR@0x10 NDTR@0x14 PAR@0x18 M0AR@0x1C): EN stages a MemCopy
    // transfer (slot 0, src/dst/size exact), mark_dma_completed
    // latches TCIF0 in LISR and pends DMA1_Stream0 IRQ11 (SVD).
    // Mirrors dma.rs f4_circ_requeue_reloads_and_restages staging.
    #[test]
    fn f7_dma1_mem2mem_through_maps() {
        for (svd, what, _, _) in &MAPS {
            let sys = sys_of(svd);
            let b = 0x4002_6000u32; // DMA1
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            sys.p.nvic.borrow_mut().clear_pending(11);
            wr(b + 0x18, 0x2000_0100); // S0PAR
            wr(b + 0x1C, 0x2000_0200); // S0M0AR
            wr(b + 0x14, 16); // S0NDTR
            let cr = (1 << 0) | (1 << 4) | (2 << 6) | (1 << 9) | (1 << 10);
            wr(b + 0x10, cr); // S0CR EN|TCIE|DIR=M2M|PINC|MINC
            let t = sys.take_pending_dma_transfer(0)
                .unwrap_or_else(|| panic!("{what} DMA1 S0 staged at EN"));
            assert_eq!(t.direction, crate::system::DmaDir::MemCopy,
                "{what} DMA1 S0 direction MemCopy");
            assert_eq!((t.stream_idx, t.src, t.dst, t.size),
                (0, 0x2000_0100, 0x2000_0200, 16),
                "{what} DMA1 S0 staged src/dst/size exact");
            sys.mark_dma_completed(0, true);
            {
                // F4-stream TC latch lands in flip_stream_target (the
                // cpu drain's completion call, dma.rs pin pattern).
                let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                    .unwrap_or_else(|| panic!("{what} DMA1 slot must claim at {b:#x}"));
                let mut bd = slot.peripheral.borrow_mut();
                bd.as_any_mut().downcast_mut::<dma::Dma>()
                    .unwrap_or_else(|| panic!("{what} DMA1 slot is a Dma"))
                    .flip_stream_target(&sys, 0);
            }
            let lisr = rd(b);
            let pend = sys.p.nvic.borrow().irq_pending(11);
            sys.p.nvic.borrow_mut().clear_pending(11);
            // Model LISR layout (dma.rs DMA_LISR_BASES[0]=0, DMA_TCIF=1<<5):
            // completion latches TCIF|HTIF into stream0 status on read.
            assert_ne!(lisr & (1 << 5), 0, "{what} DMA1 LISR TCIF0 after completion");
            assert!(pend, "{what} DMA1 S0 TC pends IRQ11 (SVD DMA1_Stream0)");
        }
    }

    // DMA2D job through each map: M2M+PFC program (RGB565 -> ARGB8888)
    // stages the exact job words, convert_px converts known pixels
    // exactly, job_done latches TCIF and pends the map's SVD seat
    // (90 on SDMMC1-class F7 maps — pre-fix the model pended the
    // hardcoded F429 seat 56; F429 guard keeps 56). Mirrors
    // dma2d.rs convert/job pins at the F7 base @0x4002B000.
    #[test]
    fn f7_dma2d_job_through_maps() {
        for (svd, what, _, _) in &MAPS {
            dma2d::clear_job();
            let sys = sys_of(svd);
            let b = 0x4002_B000u32; // DMA2D
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            sys.p.nvic.borrow_mut().clear_pending(56);
            sys.p.nvic.borrow_mut().clear_pending(90);
            wr(b + 0x1C, 2); // FGPFCCR: RGB565
            wr(b + 0x34, 0); // OPFCCR: ARGB8888
            wr(b + 0x0C, 0x2000_0000); // FGMAR
            wr(b + 0x14, 0); // BGmar
            wr(b + 0x3C, 0x2000_8000); // OMAR
            wr(b + 0x44, (4 << 16) | 2); // NLR: 4 px x 2 lines
            wr(b, (1 << 16) | (1 << 9) | 1); // CR MODE=M2M+PFC|TCIE|START
            let job = dma2d::take_job()
                .unwrap_or_else(|| panic!("{what} DMA2D job staged at START"));
            assert_eq!(job[0], 1, "{what} DMA2D job mode M2M+PFC");
            assert_eq!((job[1], job[2]), (4, 2), "{what} DMA2D job w/h exact");
            assert_eq!(job[3], 0x2000_0000, "{what} DMA2D job fg_addr exact");
            assert_eq!(job[4], 2, "{what} DMA2D job fg_cm RGB565");
            assert_eq!(job[9], 0x2000_8000, "{what} DMA2D job out_addr exact");
            assert_eq!(job[10], 0, "{what} DMA2D job out_cm ARGB8888");
            // Pixel datapath (the pure converter the JS driver runs):
            // RGB565 red 0xF800, green 0x07E0 -> ARGB8888 LE words.
            let px = [0x00u8, 0xF8, 0xE0, 0x07];
            let conv = dma2d::convert_px(2, 0, &px);
            assert_eq!(conv, vec![0x00u8, 0x00, 0xFF, 0xFF, 0x00, 0xFF, 0x00, 0xFF],
                "{what} DMA2D RGB565->ARGB8888 conversion exact");
            {
                let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                    .unwrap_or_else(|| panic!("{what} DMA2D slot must claim at {b:#x}"));
                let mut bd = slot.peripheral.borrow_mut();
                bd.as_any_mut().downcast_mut::<dma2d::Dma2d>()
                    .unwrap_or_else(|| panic!("{what} DMA2D slot is a Dma2d"))
                    .job_done(&sys);
            }
            let isr = rd(b + 0x04);
            let pend90 = sys.p.nvic.borrow().irq_pending(90);
            let pend56 = sys.p.nvic.borrow().irq_pending(56);
            sys.p.nvic.borrow_mut().clear_pending(90);
            sys.p.nvic.borrow_mut().clear_pending(56);
            assert_ne!(isr & (1 << 1), 0, "{what} DMA2D TCIF after job_done");
            assert!(pend90, "{what} DMA2D TC pends SVD seat 90 (SDMMC1-class override)");
            assert!(!pend56, "{what} DMA2D must not pend the F429 seat 56 on F7 maps");
        }
        // F429 guard: the F4 SDIO map keeps the CMSIS 56 seat its
        // guest vector tables use (SVD lists 90 — not applied there).
        let sys = sys_of(include_str!("../../../site/vendor/stm32f429.svd"));
        let b = 0x4002_B000u32;
        dma2d::clear_job();
        sys.p.nvic.borrow_mut().clear_pending(56);
        sys.p.nvic.borrow_mut().clear_pending(90);
        sys.p.write(&sys, b + 0x1C, 4, 2);
        sys.p.write(&sys, b + 0x44, 4, (4 << 16) | 2);
        sys.p.write(&sys, b, 4, (1 << 16) | (1 << 9) | 1);
        let _ = dma2d::take_job();
        {
            let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                .expect("F429 DMA2D slot must claim at 0x4002B000");
            let mut bd = slot.peripheral.borrow_mut();
            bd.as_any_mut().downcast_mut::<dma2d::Dma2d>().unwrap().job_done(&sys);
        }
        assert!(sys.p.nvic.borrow().irq_pending(56),
            "F429 DMA2D TC keeps CMSIS seat 56");
        assert!(!sys.p.nvic.borrow().irq_pending(90),
            "F429 DMA2D must not pend the SVD-listed 90 seat");
        sys.p.nvic.borrow_mut().clear_pending(56);
    }

    // JPEG encode through the F767/F769 maps: STD tables programmed
    // (QMEM/DHTMEM/HUFFENC canonical packing), 16x16 4:4:4 image fed
    // via DIR, SR EOCF latches, DOR drain yields SOI..EOI stream
    // (mirrors jpeg.rs encode_444_roundtrip_and_header register flow
    // at the F7 base @0x50051000).
    #[test]
    fn f7_jpeg_encode_through_maps() {
        fn scaled(base: &[u8; 64], quality: u32, mul: u32) -> [u8; 64] {
            let scale = if quality < 50 { 5000 / quality } else { 200 - 2 * quality };
            let mut out = [0u8; 64];
            for i in 0..64 {
                let v = (base[i] as u32 * scale * mul + 50) / 100;
                out[i] = v.clamp(1, 255) as u8;
            }
            out
        }
        fn canon(bits: &[u8; 16], vals: &[u8]) -> ([u32; 256], [u8; 256]) {
            let mut code = [0u32; 256];
            let mut len = [0u8; 256];
            let mut c: u32 = 0;
            let mut k = 0usize;
            for l in 1..=16u8 {
                for _ in 0..bits[(l - 1) as usize] {
                    let sym = vals[k];
                    code[sym as usize] = c;
                    len[sym as usize] = l;
                    k += 1;
                    c += 1;
                }
                c <<= 1;
            }
            (code, len)
        }
        for (svd, what, _, has_jpeg) in &MAPS {
            if !has_jpeg {
                continue;
            }
            let sys = sys_of(svd);
            let b = 0x5005_1000u32; // JPEG
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            // QMEM (quant tables, quality 92 x1).
            for (tid, tab) in [(0usize, scaled(&jpeg::STD_QUANT_LUM, 92, 1)),
                               (1usize, scaled(&jpeg::STD_QUANT_CHROM, 92, 1))] {
                for w in 0..16 {
                    let mut word = 0u32;
                    for i in 0..4 {
                        word |= (tab[w * 4 + i] as u32) << (8 * i);
                    }
                    wr(b + 0x50 + 0x40 * tid as u32 + 4 * w as u32, word);
                }
            }
            // DHTMEM (header tables block).
            {
                let mut buf = [0u8; 412];
                let put = |buf: &mut [u8; 412], off: usize, bits: &[u8], vals: &[u8]| {
                    buf[off..off + 16].copy_from_slice(bits);
                    buf[off + 16..off + 16 + vals.len()].copy_from_slice(vals);
                };
                put(&mut buf, 0, &jpeg::STD_DC_LUM_BITS, &jpeg::STD_DC_LUM_VALS);
                put(&mut buf, 28, &jpeg::STD_AC_LUM_BITS, &jpeg::STD_AC_LUM_VALS);
                put(&mut buf, 206, &jpeg::STD_DC_CHROM_BITS, &jpeg::STD_DC_CHROM_VALS);
                put(&mut buf, 234, &jpeg::STD_AC_CHROM_BITS, &jpeg::STD_AC_CHROM_VALS);
                for w in 0..103 {
                    let word = u32::from_le_bytes(
                        [buf[w * 4], buf[w * 4 + 1], buf[w * 4 + 2], buf[w * 4 + 3]]);
                    wr(b + 0x360 + 4 * w as u32, word);
                }
            }
            // HUFFENC encode tables (canonical packing, HAL layout).
            {
                let pack_dc = |idx: usize, bits: &[u8; 16], vals: &[u8]| {
                    let (code, len) = canon(bits, vals);
                    let base = 0x7C0 + 0x20 * idx;
                    let mut entries = [0x0FFFu32; 16];
                    for s in 0..12 {
                        entries[s] = (((len[s] as u32 - 1) & 0xF) << 8) | (code[s] & 0xFF);
                    }
                    for w in 0..8 {
                        wr(b + base as u32 + 4 * w as u32,
                            entries[w * 2] | (entries[w * 2 + 1] << 16));
                    }
                };
                let pack_ac = |idx: usize, bits: &[u8; 16], vals: &[u8]| {
                    let (code, len) = canon(bits, vals);
                    let base = 0x500 + 0x160 * idx;
                    let mut entries = [0x0FFFu32; 176];
                    for e in 168..176 {
                        entries[e] = 0x0FD0 + (e - 168) as u32;
                    }
                    for sym in 0..256usize {
                        if len[sym] == 0 {
                            continue;
                        }
                        let e: usize = if sym == 0x00 {
                            160
                        } else if sym == 0xF0 {
                            161
                        } else {
                            ((sym >> 4) * 10) + ((sym & 0xF) as usize) - 1
                        };
                        entries[e] = (((len[sym] as u32 - 1) & 0xF) << 8) | (code[sym] & 0xFF);
                    }
                    for w in 0..88 {
                        wr(b + base as u32 + 4 * w as u32,
                            entries[w * 2] | (entries[w * 2 + 1] << 16));
                    }
                };
                pack_dc(0, &jpeg::STD_DC_LUM_BITS, &jpeg::STD_DC_LUM_VALS);
                pack_dc(1, &jpeg::STD_DC_CHROM_BITS, &jpeg::STD_DC_CHROM_VALS);
                pack_ac(0, &jpeg::STD_AC_LUM_BITS, &jpeg::STD_AC_LUM_VALS);
                pack_ac(1, &jpeg::STD_AC_CHROM_BITS, &jpeg::STD_AC_CHROM_VALS);
            }
            // CONFR: 16x16, NF=2 bits field + HSF4/VSF6 packing per
            // jpeg.rs config_encode444, HDR on.
            let comp = |hsf: u32, vsf: u32, nb: u32, qt: u32, ha: u32, hd: u32| {
                (hsf << 12) | (vsf << 8) | (nb << 4) | (qt << 2) | (ha << 1) | hd
            };
            wr(b + 0x30, 1); // CR JCEN
            wr(b + 0x04, (16 << 16) | (1 << 8) | (2 << 6) | (1 << 4) | 2);
            wr(b + 0x08, 3); // CONFR2 NMCU-1 = 3 (4 MCUs)
            wr(b + 0x0C, 16 << 16); // CONFR3 XSIZE
            wr(b + 0x10, comp(1, 1, 0, 0, 0, 0));
            wr(b + 0x14, comp(1, 1, 0, 1, 1, 1));
            wr(b + 0x18, comp(1, 1, 0, 1, 1, 1));
            wr(b + 0x1C, 0);
            wr(b, 1); // START
            // Feed MCU444 input: per MCU, Y/Cb/Cr 8x8 blocks; gradient
            // pattern (jpeg.rs test_image law) in raster->MCU order.
            let mut input: Vec<u8> = Vec::new();
            for by in 0..2u32 {
                for bx in 0..2u32 {
                    for c in 0..3u32 {
                        for y in 0..8u32 {
                            for x in 0..8u32 {
                                let gx = bx * 8 + x;
                                let gy = by * 8 + y;
                                input.push(if c == 0 {
                                    if gx < 8 { 128 } else { (32 + (gx - 8) * 20) as u8 }
                                } else if c == 1 {
                                    (90 + gx * 3) as u8
                                } else {
                                    (168i32 - (gy as i32) * 4) as u8
                                });
                            }
                        }
                    }
                }
            }
            let mut i = 0;
            while i < input.len() {
                let mut w = 0u32;
                for k in 0..4 {
                    if i + k < input.len() {
                        w |= (input[i + k] as u32) << (8 * k);
                    }
                }
                wr(b + 0x40, w);
                i += 4;
            }
            let sr = rd(b + 0x34);
            assert_ne!(sr & (1 << 5), 0, "{what} JPEG SR EOCF at completion (SR={sr:#x})");
            assert_eq!(sr & (1 << 7), 0, "{what} JPEG SR COF clears at completion");
            let mut stream: Vec<u8> = Vec::new();
            loop {
                if rd(b + 0x34) & (1 << 4) == 0 {
                    break;
                }
                let w = rd(b + 0x44);
                stream.extend_from_slice(&w.to_le_bytes());
            }
            assert!(stream.len() > 100, "{what} JPEG stream too small: {}", stream.len());
            assert_eq!(&stream[0..2], &[0xFF, 0xD8], "{what} JPEG SOI magic");
            assert!(stream.windows(2).any(|w| w == [0xFF, 0xD9]),
                "{what} JPEG EOI marker present");
        }
    }

    // DFSDM injected sinc settle through the DFSDM maps (F767/F765/
    // F769 @0x40017400): CH0 ones stream settles at +FS in JDATAR,
    // JEOCIE pends FLT0 IRQ99 (mirrors f412_dfsdm pin).
    #[test]
    fn f7_dfsdm_injected_through_maps() {
        for (svd, what, has_dfsdm, _) in &MAPS {
            if !has_dfsdm {
                continue;
            }
            let sys = sys_of(svd);
            let b = 0x4001_7400u32; // DFSDM
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            sys.p.nvic.borrow_mut().clear_pending(99);
            wr(b + 0x00, (1 << 31) | (1 << 7)); // CH0 DFSDMEN|CHEN
            wr(b + 0x114, (2 << 29) | (15 << 16)); // FLT0 FCR sinc3 FOSR15
            wr(b + 0x110, 1); // FLT0 JCHGR ch0
            wr(b + 0x104, 1); // FLT0 CR2 JEOCIE
            wr(b + 0x100, 1 | (1 << 1)); // FLT0 CR1 DFEN|JSWSTART
            let mut last = 0u32;
            for conv in 0..3 {
                {
                    let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                        .unwrap_or_else(|| panic!("{what} DFSDM slot must claim at {b:#x}"));
                    let mut bd = slot.peripheral.borrow_mut();
                    bd.as_any_mut().downcast_mut::<dfsdm::Dfsdm>()
                        .unwrap_or_else(|| panic!("{what} DFSDM slot is a Dfsdm"))
                        .feed_bits(&sys, 0, u64::MAX, 16);
                }
                last = rd(b + 0x118); // JDATAR (also drains JEOCF)
                if conv < 2 {
                    wr(b + 0x100, 1);
                    wr(b + 0x100, 1 | (1 << 1));
                }
            }
            let pend = sys.p.nvic.borrow().irq_pending(99);
            sys.p.nvic.borrow_mut().clear_pending(99);
            let raw = (last >> 8) & 0xFF_FFFF;
            let v = ((raw << 8) as i32) >> 8;
            assert!((8388607 - v).abs() <= 2,
                "{what} DFSDM ones settle at +FS in JDATAR (got {v})");
            assert_eq!(last & 0x7, 0, "{what} DFSDM JDATACH=0");
            assert!(pend, "{what} DFSDM JEOCIE pends FLT0 IRQ99 (SVD)");
        }
    }

    // CEC TX/RX through each map (@0x40006C00, SVD HDMI_CEC IRQ94):
    // TX byte completes TXEND at the exact bit ticks (never early),
    // RX feed delivers 0xAB/0xCD with RXEND + IRQ94 (mirrors f446 pin).
    #[test]
    fn f7_cec_tx_rx_through_maps() {
        for (svd, what, _, _) in &MAPS {
            let sys = sys_of(svd);
            let b = 0x4000_6C00u32; // CEC
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            tick_slot(&sys, b, what);
            sys.p.nvic.borrow_mut().clear_pending(94);
            wr(b + 0x14, (1 << 9) | (1 << 1)); // IER TXENDIE|RXENDIE
            wr(b + 0x08, 0xFF); // TXDR all-ones byte
            wr(b, 0x7); // CR CECEN|TXSOM|TXEOM
            let total = cec::CEC_START_TICKS + 9 * cec::CEC_BIT1_TICKS + cec::CEC_BIT0_TICKS;
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(total - 1, Ordering::Relaxed);
            tick_slot(&sys, b, what);
            let isr_early = rd(b + 0x10);
            crate::system::INSTRUCTION_COUNT.fetch_add(1, Ordering::Relaxed);
            tick_slot(&sys, b, what);
            let isr_txend = rd(b + 0x10);
            let pend_tx = sys.p.nvic.borrow().irq_pending(94);
            sys.p.nvic.borrow_mut().clear_pending(94);
            let fed = {
                let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                    .unwrap_or_else(|| panic!("{what} CEC slot must claim at {b:#x}"));
                let mut bd = slot.peripheral.borrow_mut();
                bd.as_any_mut().downcast_mut::<cec::Cec>()
                    .unwrap_or_else(|| panic!("{what} CEC slot is a Cec"))
                    .feed_frame(&sys, &[0xAB, 0xCD])
            };
            crate::system::INSTRUCTION_COUNT.fetch_add(cec::CEC_BIT0_TICKS, Ordering::Relaxed);
            tick_slot(&sys, b, what);
            let isr_rx1 = rd(b + 0x10);
            let rx1 = rd(b + 0x0C);
            crate::system::INSTRUCTION_COUNT.fetch_add(cec::CEC_BIT0_TICKS, Ordering::Relaxed);
            tick_slot(&sys, b, what);
            let isr_rx2 = rd(b + 0x10);
            let rx2 = rd(b + 0x0C);
            let pend_rx = sys.p.nvic.borrow().irq_pending(94);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            sys.p.nvic.borrow_mut().clear_pending(94);
            assert_eq!(isr_early & (1 << 9), 0, "{what} CEC TXEND must not set early");
            assert_ne!(isr_txend & (1 << 9), 0, "{what} CEC TXEND at exact tick");
            assert!(pend_tx, "{what} CEC TXEND pends IRQ94 (SVD)");
            assert_eq!(fed, 2, "{what} CEC RX frame queued");
            assert_ne!(isr_rx1 & 1, 0, "{what} CEC RXP with first byte");
            assert_eq!(rx1, 0xAB, "{what} CEC first RX byte in RXDR");
            assert_ne!(isr_rx2 & (1 << 1), 0, "{what} CEC RXEND with last byte");
            assert_eq!(rx2, 0xCD, "{what} CEC second RX byte in RXDR");
            assert!(pend_rx, "{what} CEC RX pends IRQ94 (SVD)");
        }
    }

    // SPDIFRX BMC decode through each map (@0x40004000, SVD IRQ97
    // both spellings): one X subframe (audio 0xABC123, V=1, C=1)
    // decodes into DR with RXNE+SBD; RXNEIE pends 97, not 94
    // (mirrors f446_spdifrx_bmc_decode_through_map + seat pin).
    #[test]
    fn f7_spdifrx_bmc_through_maps() {
        for (svd, what, _, _) in &MAPS {
            let sys = sys_of(svd);
            let b = 0x4000_4000u32; // SPDIFRX
            sys.p.write(&sys, b, 4, 3); // CR SPDIFEN=3
            sys.p.write(&sys, b + 0x04, 4, 1); // IMR RXNEIE
            sys.p.nvic.borrow_mut().clear_pending(97);
            sys.p.nvic.borrow_mut().clear_pending(94);
            let audio: u32 = 0x00AB_C123;
            let mut data: Vec<bool> = vec![true, true, true, false];
            for i in 0..24 { data.push((audio >> i) & 1 != 0); }
            data.push(true); // V
            data.push(false); // U
            data.push(true); // C
            let ones: u32 = data.iter().map(|&x| x as u32).sum();
            data.push(ones % 2 == 1); // P: even parity
            let mut samples: Vec<u8> = Vec::new();
            let mut level: u8 = 0;
            for &bit in &data {
                level ^= 1;
                samples.push(level);
                if bit { level ^= 1; }
                samples.push(level);
            }
            assert_eq!(samples.len(), 64, "{what} one subframe = 64 samples");
            {
                let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                    .unwrap_or_else(|| panic!("{what} SPDIFRX slot must claim at {b:#x}"));
                let mut bd = slot.peripheral.borrow_mut();
                let s = bd.as_any_mut().downcast_mut::<spdifrx::SpdifRx>()
                    .unwrap_or_else(|| panic!("{what} SPDIFRX slot is a SpdifRx"));
                let mut bits: u64 = 0;
                for (k, &v) in samples.iter().enumerate() { bits |= (v as u64) << k; }
                s.feed_bits(&sys, bits, 64);
            }
            let sr = sys.p.read(&sys, b + 0x08, 4);
            let dr = sys.p.read(&sys, b + 0x10, 4);
            let pend97 = sys.p.nvic.borrow().irq_pending(97);
            let pend94 = sys.p.nvic.borrow().irq_pending(94);
            sys.p.nvic.borrow_mut().clear_pending(97);
            assert_ne!(sr & 1, 0, "{what} SPDIFRX RXNE after subframe");
            assert_ne!(sr & (1 << 4), 0, "{what} SPDIFRX SBD on preamble");
            assert_eq!(dr & 0xFF_FFFF, audio, "{what} SPDIFRX DR audio exact");
            assert_eq!((dr >> 25) & 1, 1, "{what} SPDIFRX V bit");
            assert_eq!((dr >> 27) & 1, 1, "{what} SPDIFRX C bit");
            assert!(pend97, "{what} SPDIFRX pends SVD seat 97");
            assert!(!pend94, "{what} SPDIFRX must not pend the F446 seat 94");
        }
    }

    // LPTIM1 counter through each map (@0x40002400, SVD LP_Timer1
    // IRQ93): ARR=9/CMP=5 advance, CMPM+ARRM latch + pend 93
    // (mirrors f413_lptim_counter_through_map).
    #[test]
    fn f7_lptim_counter_through_maps() {
        for (svd, what, _, _) in &MAPS {
            let sys = sys_of(svd);
            let b = 0x4000_2400u32; // LPTIM1
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            sys.p.nvic.borrow_mut().clear_pending(93);
            wr(b + 0x18, 9); // ARR
            wr(b + 0x14, 5); // CMP
            wr(b + 0x08, 0x3); // IER CMPM|ARRM
            wr(b + 0x04, 0x18); // ICR drop CMPOK|ARROK
            wr(b + 0x10, 0x5); // CR ENABLE|CNTSTRT
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(7, Ordering::Relaxed);
            tick_slot(&sys, b, what);
            let cnt1 = rd(b + 0x1C);
            let isr1 = rd(b);
            let pend1 = sys.p.nvic.borrow().irq_pending(93);
            sys.p.nvic.borrow_mut().clear_pending(93);
            crate::system::INSTRUCTION_COUNT.fetch_add(3, Ordering::Relaxed);
            tick_slot(&sys, b, what);
            let cnt2 = rd(b + 0x1C);
            let isr2 = rd(b);
            let pend2 = sys.p.nvic.borrow().irq_pending(93);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            sys.p.nvic.borrow_mut().clear_pending(93);
            assert_eq!(cnt1, 7, "{what} LPTIM1 CNT advanced 7");
            assert_ne!(isr1 & 1, 0, "{what} LPTIM1 CMPM at CNT==CMP");
            assert_eq!(isr1 & 2, 0, "{what} LPTIM1 ARRM clear before wrap");
            assert!(pend1, "{what} LPTIM1 CMPM pends IRQ93 (SVD)");
            assert_eq!(cnt2, 0, "{what} LPTIM1 CNT wrapped to 0");
            assert_ne!(isr2 & 2, 0, "{what} LPTIM1 ARRM at wrap");
            assert!(pend2, "{what} LPTIM1 ARRM pends IRQ93 (SVD)");
        }
    }

    // SAI audio capture through each map: SAI1 (@0x40015800) DR write
    // reaches host audio capture with SR TXE-ish flags + IRQ87 pend;
    // SAI2 (@0x40015C00, claimed where the SVD carries it) likewise
    // IRQ91 (mirrors f446_i2s_sai pin's SAI arms).
    #[test]
    fn f7_sai_audio_capture_through_maps() {
        for (svd, what, _, _) in &MAPS {
            let sys = sys_of(svd);
            let _ = crate::system::audio_take_capture(); // drain global queue
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            sys.p.nvic.borrow_mut().clear_pending(87);
            sys.p.nvic.borrow_mut().clear_pending(91);
            wr(0x4001_5800 + 0x14, 1); // SAI1 IM OVRUDRIE
            wr(0x4001_5800 + 0x20, 0xBEEF); // SAI1 block A DR
            let sai1_sr = rd(0x4001_5800 + 0x18);
            let pend87 = sys.p.nvic.borrow().irq_pending(87);
            let has_sai2 = sys.p.peripherals.iter().any(|s| s.start == 0x4001_5C00);
            let mut want = vec![0xBEEFu16];
            let mut pend91 = false;
            if has_sai2 {
                wr(0x4001_5C00 + 0x14, 1);
                wr(0x4001_5C00 + 0x20, 0xCAFE);
                pend91 = sys.p.nvic.borrow().irq_pending(91);
                want.push(0xCAFE);
            }
            let captured = crate::system::audio_take_capture();
            sys.p.nvic.borrow_mut().clear_pending(87);
            sys.p.nvic.borrow_mut().clear_pending(91);
            assert_eq!(sai1_sr, 0x13, "{what} SAI1 SR=0x13 after DR write");
            assert!(pend87, "{what} SAI1 DR write pends IRQ87 (SVD)");
            if has_sai2 {
                assert!(pend91, "{what} SAI2 DR write pends IRQ91 (SVD)");
            }
            assert_eq!(captured, want,
                "{what} SAI samples reach host audio capture");
        }
    }

    // F769 LTDC touch path (board-level FT5336 over I2C3, wb layout):
    // regfile image @0x38 bound to I2C3 @0x40005C00 on the F769 map;
    // pointer-write + repeated reads return TD_STAT=1, X=0x123,
    // Y=0x2AB (mirrors f469_ft5336 pin at the wb seats).
    #[test]
    fn f7_f769_ft5336_touch_through_map() {
        use crate::ext_devices::i2c_regfile::{I2cRegFile, I2cRegFileConfig};
        let mut ext = crate::ext_devices::ExtDevices::default();
        let mut init = vec![0u8; 16];
        init[0x02] = 1; // TD_STAT
        init[0x03] = 0x01; // TOUCH1_XH
        init[0x04] = 0x23; // TOUCH1_XL
        init[0x05] = 0x02; // TOUCH1_YH
        init[0x06] = 0xAB; // TOUCH1_YL
        ext.i2c_regfiles.push(std::rc::Rc::new(std::cell::RefCell::new(
            I2cRegFile::new(I2cRegFileConfig {
                peripheral: "I2C3".into(),
                address: 0x38,
                size: 16,
                init,
                clear_on_read: vec![],
                ptr_bytes: 1,
            }),
        )));
        let sys = sys_of_ext(
            include_str!("../../../site/vendor/stm32f769.svd"), &ext);
        let b = 0x4000_5C00u32; // I2C3
        {
            let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                .expect("F769 I2C3 slot must claim at 0x40005C00");
            let mut bd = slot.peripheral.borrow_mut();
            let i = bd.as_any_mut().downcast_mut::<i2c::I2c>()
                .expect("F769 I2C3 slot is an I2c");
            assert!(i.wb_layout(), "F769 I2C3 wb_layout engaged");
        }
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        wr(b, 0xD7); // CR1 PE + ints
        let mut touch = [0u8; 5];
        for (idx, reg) in [0x02u32, 0x03, 0x04, 0x05, 0x06].into_iter().enumerate() {
            // Pointer write: START, SADD 0x38 W, NBYTES=1, TXDR reg, STOP.
            wr(b + 0x04, (0x38 << 1) | (1 << 13) | (1 << 16));
            wr(b + 0x28, reg);
            assert_ne!(rd(b + 0x18) & (1 << 6), 0, "F769 I2C3 TC (ptr write)");
            wr(b + 0x04, 1 << 14); // STOP
            wr(b + 0x1C, 1 << 5); // STOPCF
            // Read one byte: START, RD_WRN, NBYTES=1.
            wr(b + 0x04, (0x38 << 1) | 1 | (1 << 10) | (1 << 13) | (1 << 16));
            assert_ne!(rd(b + 0x18) & (1 << 2), 0, "F769 I2C3 RXNE on read");
            touch[idx] = rd(b + 0x24) as u8;
            wr(b + 0x04, 1 << 14);
            wr(b + 0x1C, 1 << 5);
        }
        assert_eq!(touch[0] & 0xF, 1, "F769 FT5336 TD_STAT = 1 touch");
        let x = (((touch[1] & 0xF) as u32) << 8) | touch[2] as u32;
        let y = (((touch[3] & 0xF) as u32) << 8) | touch[4] as u32;
        assert_eq!(x, 0x123, "F769 FT5336 TOUCH1 X decode");
        assert_eq!(y, 0x2AB, "F769 FT5336 TOUCH1 Y decode");
        // LTDC SSCR store on the same map (display controller seat).
        wr(0x4001_6808, 0x0007_0007);
        assert_eq!(rd(0x4001_6808), 0x0007_0007, "F769 LTDC SSCR readback");
    }
}

// Wave-3 yellow-proof pins (2026-12-15, .pw-scratch/h7prove3/):
// chip-specific functional datapaths for the STM32H742II /
// STM32H750VB columns, driven through EACH chip's own SVD map
// (Peripherals::from_svd on stm32h742/stm32h750). Test-only; each
// sequence mirrors the model pin on the sibling map (H743/F7/G4/L4/
// F4) but runs against the target chip's SVD slots/seats. Global-
// state pins (QSPI image registry, DMA2D job, audio capture, FMC
// tap events, FDCAN staged queue, DCMI frame queue, ADC override,
// INSTRUCTION_COUNT bumps) follow the single-threaded convention.
#[cfg(test)]
mod h7prove3_tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn sys_of(svd: &'static str) -> std::rc::Rc<crate::system::System> {
        let p = Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        crate::system::test_system_with_peripherals(p)
    }

    fn sys_of_ext(
        svd: &'static str,
        ext: &crate::ext_devices::ExtDevices,
    ) -> std::rc::Rc<crate::system::System> {
        let p = Peripherals::from_svd(svd, crate::system::dummy_gpio(), ext);
        crate::system::test_system_with_peripherals(p)
    }

    fn tick_slot(sys: &crate::system::System, base: u32, what: &str) {
        let slot = sys.p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"));
        slot.peripheral.borrow_mut().tick(sys);
    }

    fn slot_is<T: 'static>(sys: &crate::system::System, base: u32, what: &str) -> bool {
        let slot = sys.p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"));
        slot.peripheral.borrow_mut().as_any_mut().downcast_mut::<T>().is_some()
    }

    const MAPS: [(&str, &'static str); 2] = [
        ("H742", include_str!("../../../site/vendor/stm32h742.svd")),
        ("H750", include_str!("../../../site/vendor/stm32h750.svd")),
    ];

    // TIM3 prescaled compare (f7prove2 pin shape), ADC1 new-layout
    // conversion (g4l4 pin shape), DAC TEN/SWTRIG (f7prove2 pin
    // shape), RTC calendar + BKP storage (f7prove2/g4seats shapes).
    #[test]
    fn h742_h750_tim_adc_dac_rtc_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            // TIM3 @0x40000400: PSC=9 (/10), CNT 0->100 in 1000 cycles, CC1IF.
            let t = 0x4000_0400u32;
            wr(t + 0x28, 9);
            wr(t + 0x2C, 0xFFFF);
            wr(t + 0x34, 50); // CCR1
            wr(t, 1); // CR1 CEN
            tick_slot(&sys, t, "TIM3");
            wr(t + 0x24, 0); // CNT = 0
            crate::system::INSTRUCTION_COUNT.fetch_add(1000, Ordering::Relaxed);
            tick_slot(&sys, t, "TIM3");
            let tim_cnt = rd(t + 0x24);
            let tim_sr = rd(t + 0x10);
            let tim_psc = rd(t + 0x28);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            assert_eq!(tim_psc & 0xFFFF, 9, "{what} TIM3 PSC readback");
            assert_eq!(tim_cnt, 100, "{what} TIM3 CNT prescaled advance 1000/10");
            assert_ne!(tim_sr & (1 << 1), 0, "{what} TIM3 CC1IF latched at CNT==CCR1");
            // ADC1 @0x40022000 new layout: SQR3 ch5, override sample, EOC/DR.
            let a = 0x4002_2000u32;
            crate::system::adc_set_override("ADC1", 5, 0x0ABC);
            wr(a + 0x38, 5); // SQR3
            wr(a + 0x08, 1 | (1 << 2)); // CR ADEN|ADSTART
            crate::system::INSTRUCTION_COUNT.fetch_add(100, Ordering::Relaxed);
            let _ = rd(a + 0x08); // CR read drives conversion
            let adc_isr = rd(a);
            let adc_dr = rd(a + 0x40);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            crate::system::adc_clear_override("ADC1", 5);
            assert_ne!(adc_isr & (1 << 2), 0, "{what} ADC1 ISR EOC after ADSTART");
            assert_eq!(adc_dr, 0x0ABC, "{what} ADC1 DR carries channel-5 sample");
            // DAC @0x40007400: TEN stages, SWTRIG converts into DOR1.
            let d = 0x4000_7400u32;
            wr(d, 1 | (1 << 2)); // CR EN1|TEN1
            wr(d + 0x08, 0x222); // DHR12R1
            let dor_held = rd(d + 0x2C) & 0xFFF;
            wr(d + 0x04, 1); // SWTRIGR SWTRIG1
            let dor_conv = rd(d + 0x2C) & 0xFFF;
            assert_eq!(dor_held, 0, "{what} DAC DOR1 holds while TEN stages");
            assert_eq!(dor_conv, 0x222, "{what} DAC SWTRIG converts staged DHR into DOR1");
            // RTC @0x58004000 canonical seats (CR@0x08/ISR@0x0C/PRER@0x10/
            // SSR@0x28/BKP@0x50): INIT programming, +10s advance, BKP0/31.
            let r = 0x5800_4000u32;
            wr(r + 0x10, 999); // PRER
            wr(r + 0x0C, 1 << 7); // ISR INIT
            wr(r, 0x0012_3050); // TR 12:30:50
            wr(r + 0x04, 0x2601_8100); // DR
            wr(r + 0x0C, 0); // INIT exit
            let dr_rb = rd(r + 0x04);
            let tr0 = rd(r);
            crate::system::INSTRUCTION_COUNT.fetch_add(10_000, Ordering::Relaxed);
            let tr10 = rd(r);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            assert_eq!(dr_rb, 0x2601_8100, "{what} RTC DR readback after INIT programming");
            assert_eq!(tr0, 0x0012_3050, "{what} RTC TR holds programmed time");
            assert_eq!(tr10, 0x0012_3100, "{what} RTC TR advances 10s to 12:31:00");
            wr(r + 0x50, 0xDEAD_BEEF); // BKP0R
            wr(r + 0xCC, 0x1234_5678); // BKP31R (H7 32-register census)
            assert_eq!(rd(r + 0x50), 0xDEAD_BEEF, "{what} RTC BKP0R storage");
            assert_eq!(rd(r + 0xCC), 0x1234_5678, "{what} RTC BKP31R storage");
        }
    }

    // I2C1 master EEPROM write/read round-trip through each map
    // (i2c.rs wb_eeprom_write_read_roundtrip shape at the H7
    // TIMINGR/ISR seats: CR1@0/CR2@4/ISR@0x18/ICR@0x1C/RXDR@0x24/TXDR@0x28).
    #[test]
    fn h742_h750_i2c_eeprom_roundtrip_through_maps() {
        use crate::ext_devices::i2c_eeprom::{I2cEeprom, I2cEepromConfig};
        for (what, svd) in MAPS {
            let mut ext = crate::ext_devices::ExtDevices::default();
            ext.i2c_eeproms.push(std::rc::Rc::new(std::cell::RefCell::new(
                I2cEeprom::new(I2cEepromConfig {
                    peripheral: "I2C1".into(), address: 0x51, size: 8192,
                    content: vec![0xFF; 8192],
                }),
            )));
            let sys = sys_of_ext(svd, &ext);
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            {
                let slot = sys.p.peripherals.iter().find(|s| s.start == 0x4000_5400)
                    .unwrap_or_else(|| panic!("{what} I2C1 slot must claim"));
                let mut b = slot.peripheral.borrow_mut();
                assert!(b.as_any_mut().downcast_mut::<i2c::I2c>()
                    .unwrap_or_else(|| panic!("{what} I2C1 slot is an I2c")).wb_layout(),
                    "{what} I2C1 takes the TIMINGR/ISR layout");
            }
            let (cr1, cr2, isr, icr, rxdr, txdr) = (0x4000_5400u32, 0x4000_5404u32, 0x4000_5418u32, 0x4000_541Cu32, 0x4000_5424u32, 0x4000_5428u32);
            wr(cr1, 1); // PE
            wr(cr2, 0xA2 | (1 << 13) | (5 << 16)); // SADD 0x51<<1, START, NBYTES=5
            for b in [0x01u32, 0x02, 0x11, 0x22, 0x33] { wr(txdr, b); }
            let isr_tc = rd(isr);
            wr(cr2, 1 << 14); // STOP
            let isr_stop = rd(isr);
            wr(icr, 1 << 5); // STOPCF
            wr(cr2, 0xA2 | (1 << 13) | (2 << 16)); // pointer write [0x01,0x02]
            wr(txdr, 0x01);
            wr(txdr, 0x02);
            let isr_ptr = rd(isr);
            wr(cr2, 1 << 14); // STOP
            wr(icr, 1 << 5);
            wr(cr2, 0xA3 | (1 << 10) | (1 << 13) | (3 << 16)); // read 3, RELOAD
            let isr_rxne = rd(isr);
            let b0 = rd(rxdr) & 0xFF;
            let b1 = rd(rxdr) & 0xFF;
            let b2 = rd(rxdr) & 0xFF;
            let isr_rtc_ = rd(isr);
            assert_ne!(isr_tc & (1 << 6), 0, "{what} I2C1 TC after 5/5 write bytes");
            assert_ne!(isr_stop & (1 << 5), 0, "{what} I2C1 STOPF after STOP");
            assert_ne!(isr_ptr & (1 << 6), 0, "{what} I2C1 TC after pointer write");
            assert_ne!(isr_rxne & (1 << 2), 0, "{what} I2C1 RXNE on read");
            assert_eq!((b0, b1, b2), (0x11, 0x22, 0x33),
                "{what} I2C1 EEPROM bytes round-trip through map");
            assert_ne!(isr_rtc_ & (1 << 6), 0, "{what} I2C1 RX TC after 3/3");
        }
    }

    // SPI3 (H7 layout) JEDEC flash read through each map
    // (spi.rs h7_layout_tx_poll_and_jedec shape at the H7 CFGR seats).
    #[test]
    fn h742_h750_spi_flash_jedec_through_maps() {
        for (what, svd) in MAPS {
            let mut ext = crate::ext_devices::ExtDevices::default();
            let flash = crate::ext_devices::spi_flash::SpiFlash::new(
                crate::ext_devices::spi_flash::SpiFlashConfig {
                    peripheral: "SPI3".into(), jedec_id: 0xEF4015,
                    content: vec![0xFF; 0x1000], size: 0x1000, cs: Some("PB12".into()),
                });
            ext.spi_flashes.push(std::rc::Rc::new(std::cell::RefCell::new(flash)));
            let sys = sys_of_ext(svd, &ext);
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            assert!(slot_is::<spi::Spi>(&sys, 0x4000_3C00, "SPI3"), "{what} SPI3 slot is a Spi");
            let (gpiob, spi) = (0x5802_0400u32, 0x4000_3C00u32);
            wr(gpiob, (1u32 << 24) | (2 << 26) | (2 << 28) | (2 << 30)); // PB12 out, PB13-15 AF
            wr(gpiob + 0x18, 1 << 12); // BSRR PB12 set (CS idle high)
            wr(spi + 0x0C, 1 << 22); // CFG2 MASTER
            wr(spi + 0x08, 7); // CFG1 DSIZE=7 (8-bit)
            wr(spi, 1); // CR1 SPE
            let txp = rd(spi + 0x14) & 0b10;
            wr(gpiob + 0x18, 1 << (12 + 16)); // BSRR PB12 clear (CS low, active)
            let mut tr = |b: u32| -> u32 { wr(spi + 0x20, b); rd(spi + 0x30) };
            let _ = tr(0x9F);
            let j0 = tr(0) & 0xFF;
            let j1 = tr(0) & 0xFF;
            let j2 = tr(0) & 0xFF;
            let sr = rd(spi + 0x14);
            wr(gpiob + 0x18, 1 << 12); // BSRR PB12 set (CS release)
            assert_ne!(txp, 0, "{what} SPI3 H7 SR TXP set");
            assert_eq!((j0, j1, j2), (0xEF, 0x40, 0x15), "{what} SPI3 JEDEC id through map");
            assert_ne!(sr & (1 << 12), 0, "{what} SPI3 SR TXC set");
            assert_ne!(sr & (1 << 3), 0, "{what} SPI3 SR EOT set");
        }
    }

    // SD card over SPI3 through each map (ext_devices/sd_card.rs
    // cmd17_through_spi_registers shape at the H7 SPI seats):
    // CMD0/55/ACMD41 init to ready, CMD17 reads seeded block 3.
    #[test]
    fn h742_h750_sd_over_spi_through_maps() {
        for (what, svd) in MAPS {
            let dev = std::rc::Rc::new(std::cell::RefCell::new(
                crate::ext_devices::sd_card::SdCard::new(
                    crate::ext_devices::sd_card::SdCardConfig {
                        peripheral: "SPI3".into(), blocks: 4, cs: Some("PB12".into()),
                    })));
            let mut img = vec![0xFFu8; 4 * 512];
            for i in 0..512 {
                img[3 * 512 + i] = (i ^ 0x3C) as u8;
            }
            dev.borrow_mut().load_image(&img);
            let mut ext = crate::ext_devices::ExtDevices::default();
            ext.spi_sds.push(dev);
            let sys = sys_of_ext(svd, &ext);
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            let (gpiob, spi) = (0x5802_0400u32, 0x4000_3C00u32);
            wr(gpiob, (1u32 << 24) | (2 << 26) | (2 << 28) | (2 << 30));
            wr(gpiob + 0x18, 1 << 12); // BSRR PB12 set (CS idle high)
            wr(spi + 0x0C, 1 << 22); // CFG2 MASTER
            wr(spi + 0x08, 7); // CFG1 DSIZE=7
            wr(spi, 1); // CR1 SPE
            let mut tr = |b: u8| -> u8 { wr(spi + 0x20, b as u32); rd(spi + 0x30) as u8 };
            wr(gpiob + 0x18, 1 << (12 + 16)); // BSRR PB12 clear (CS low)
            let mut cmdr = |idx: u8, arg: u32, tr: &mut dyn FnMut(u8) -> u8| -> u8 {
                for b in [0x40 | idx,
                    (arg >> 24) as u8, (arg >> 16) as u8, (arg >> 8) as u8, arg as u8, 0xFF] {
                    tr(b);
                }
                tr(0xFF); // discard first fill (SdFat drops one byte)
                for _ in 0..10 {
                    let v = tr(0xFF);
                    if v != 0xFF { return v; }
                }
                0xFF
            };
            let r0 = cmdr(0, 0, &mut tr);
            let r55a = cmdr(55, 0, &mut tr);
            let r41a = cmdr(41, 0, &mut tr);
            let r55b = cmdr(55, 0, &mut tr);
            let r41b = cmdr(41, 0, &mut tr);
            let r17 = cmdr(17, 3, &mut tr);
            let token = tr(0xFF);
            let mut bytes_ok = true;
            for i in 0..512 {
                if tr(0xFF) != (i ^ 0x3C) as u8 { bytes_ok = false; }
            }
            wr(gpiob + 0x18, 1 << 12); // CS high
            assert_eq!((r0, r55a, r41a, r55b, r41b), (0x01, 0x01, 0x01, 0x01, 0x00),
                "{what} SD-over-SPI init sequence through map");
            assert_eq!(r17, 0x00, "{what} SD CMD17 R1");
            assert_eq!(token, 0xFE, "{what} SD CMD17 data token");
            assert!(bytes_ok, "{what} SD CMD17 block 3 exact 512 bytes through SPI3");
        }
    }

    // SDMMC1 CMD24 write -> CMD17 read round-trip through each map
    // (sdio.rs cmd24_write_round_trips_through_cmd17 shape; card
    // bound on the slot instance like the model pin).
    #[test]
    fn h742_h750_sdmmc_cmd24_cmd17_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let b = 0x5200_7000u32; // SDMMC1
            {
                let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                    .unwrap_or_else(|| panic!("{what} SDMMC1 slot must claim"));
                let mut bd = slot.peripheral.borrow_mut();
                bd.as_any_mut().downcast_mut::<sdio::Sdio>()
                    .unwrap_or_else(|| panic!("{what} SDMMC1 slot is an Sdio")).bind_card(4);
            }
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            let mut cmd = |idx: u32, arg: u32| { wr(b + 0x08, arg); wr(b + 0x0C, 0x40 | idx); };
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            cmd(0, 0);
            cmd(2, 0);
            cmd(3, 0);
            wr(b + 0x08, 0x01D0_0000);
            cmd(7, 0x01D0_0000);
            // CMD24 block 2: DTIMER, DLEN=512, stage 4 FIFO words.
            wr(b + 0x24, 0xFFFFF);
            wr(b + 0x28, 512);
            wr(b + 0x2C, 0);
            cmd(24, 2);
            for w in [0x1111_1111u32, 0x2222_2222, 0x3333_3333, 0x4444_4444] {
                wr(b + 0x80, w);
            }
            crate::system::INSTRUCTION_COUNT.fetch_add(20_000, Ordering::Relaxed);
            let sta_wr = rd(b + 0x34);
            // CMD17 the same block back.
            wr(b + 0x28, 512);
            cmd(17, 2);
            crate::system::INSTRUCTION_COUNT.fetch_add(20_000, Ordering::Relaxed);
            let _ = rd(b + 0x34);
            let w0 = rd(b + 0x80);
            let w1 = rd(b + 0x80);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            assert_ne!(sta_wr & (1 << 8), 0, "{what} SDMMC DATAEND after CMD24, sta={sta_wr:#x}");
            assert_eq!((w0, w1), (0x1111_1111, 0x2222_2222),
                "{what} SDMMC CMD17 round-trips CMD24 words through map");
        }
    }

    // FDCAN1 loopback round-trip through each map (g4l4 FDCAN pin
    // shape at the H7 seats: regs @0x4000A000, RAM @0x4000AC00).
    #[test]
    fn h742_h750_fdcan_loopback_through_maps() {
        for (what, svd) in MAPS {
            fdcan::fdcan_clear_staged();
            let sys = sys_of(svd);
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            let (f1, ram) = (0x4000_A000u32, 0x4000_AC00u32);
            assert!(slot_is::<fdcan::Fdcan>(&sys, f1, "FDCAN1"), "{what} FDCAN1 slot is an Fdcan");
            assert!(sys.p.peripherals.iter().any(|s| s.start == ram),
                "{what} FDCAN1 RAM window claims");
            let init0 = rd(f1 + 0x18) & 1;
            // SIDFC store at the H7 offset (fdcan.rs h7 pin), then back
            // to 0: the loopback below runs the documented unprogrammed
            // fixed layout (fdcan.rs header fallback). The programmed
            // layout decode (word-address fields) is a disclosed model
            // gap — see the lane report; not exercised here.
            wr(f1 + 0x84, 0x0005_0004); // SIDFC
            let sidfc = rd(f1 + 0x84);
            wr(f1 + 0x84, 0); // unprogrammed fixed layout
            wr(f1 + 0x1C, 0x0007_0C06); // NBTP
            let nbtp = rd(f1 + 0x1C);
            wr(f1 + 0x18, 0); // CCCR leave INIT
            wr(f1 + 0x10, 1 << 4); // TEST LBCK
            wr(ram, (1 << 30) | (1 << 27) | (0x123 << 16) | 0x123); // std filter id 0x123
            let at = ram + 158 * 4;
            wr(at, 0x123 << 18);
            wr(at + 4, 4 << 16); // DLC=4
            wr(at + 8, 0x474E_4950); // "PING" LE
            wr(f1 + 0xD0, 1); // TXBAR buf0 (H7 seat; G4 is +0xCC)
            let txbrp = rd(f1 + 0xCC) & 1; // TXBRP (H7 seat; G4 is +0xC8)
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(200_000, Ordering::Relaxed);
            fdcan::arbitrate_in(&sys, &sys.p);
            let rxfs = rd(f1 + 0xA4) & 0xF; // RXF0S (H7 seat)
            let rx0 = ram + 44 * 4;
            let rx_id = rd(rx0) >> 18;
            let rx_dlc = (rd(rx0 + 4) >> 16) & 0xF;
            let rx_data = rd(rx0 + 8);
            let ir_tc = rd(f1 + 0x50) & (1 << 7);
            wr(f1 + 0xA8, 0); // RXF0A ack element 0 (H7 seat)
            let rxfs_drained = rd(f1 + 0xA4) & 0xF;
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            fdcan::fdcan_clear_staged();
            assert_eq!(init0, 1, "{what} FDCAN1 CCCR.INIT at reset");
            assert_eq!(sidfc, 0x0005_0004, "{what} FDCAN1 SIDFC readback (H7 offset)");
            assert_eq!(nbtp, 0x0007_0C06, "{what} FDCAN1 NBTP readback");
            assert_eq!(txbrp, 1, "{what} FDCAN1 TXBRP pending");
            assert_eq!(rxfs, 1, "{what} FDCAN1 RXF0S F0FL=1 (loopback)");
            assert_eq!(rx_id, 0x123, "{what} FDCAN1 RX element ID");
            assert_eq!(rx_dlc, 4, "{what} FDCAN1 RX DLC=4");
            assert_eq!(rx_data, 0x474E_4950, "{what} FDCAN1 RX data PING");
            assert_ne!(ir_tc, 0, "{what} FDCAN1 IR.TC set");
            assert_eq!(rxfs_drained, 0, "{what} FDCAN1 FIFO0 drained on ack");
        }
    }

    // DCMI frame capture through each map (dcmi.rs pin shape:
    // JS-fed frame consumed under CAPTURE, FRAME+LINE flags, FIFO tail).
    #[test]
    fn h742_h750_dcmi_frame_through_maps() {
        for (what, svd) in MAPS {
            crate::system::dcmi_clear();
            crate::system::dcmi_feed_frame(8, 4, &(0u8..32).collect::<Vec<u8>>());
            let sys = sys_of(svd);
            let b = 0x4802_0000u32;
            assert!(slot_is::<dcmi::Dcmi>(&sys, b, "DCMI"), "{what} DCMI slot is a Dcmi");
            sys.p.write(&sys, b, 4, 1); // CR CAPTURE
            for _ in 0..40 { tick_slot(&sys, b, "DCMI"); }
            let ris1 = sys.p.read(&sys, b + 0x08, 4);
            let cr1 = sys.p.read(&sys, b, 4);
            crate::system::dcmi_feed_frame(8, 4, &(0xAAu8..0xAA + 32).collect::<Vec<u8>>());
            sys.p.write(&sys, b, 4, 1);
            for _ in 0..40 { tick_slot(&sys, b, "DCMI"); }
            let dr_tail = sys.p.read(&sys, b + 0x28, 4);
            crate::system::dcmi_clear();
            assert_ne!(ris1 & (1 << 2), 0, "{what} DCMI FRAME flag set");
            assert_ne!(ris1 & (1 << 1), 0, "{what} DCMI LINE flag set");
            assert_eq!(cr1 & 1, 0, "{what} DCMI CAPTURE auto-clears at frame end");
            assert_eq!(dr_tail & 0xFF, 0xAA + 28, "{what} DCMI FIFO tail pixel in DR");
        }
    }

    // FMC register seat + tapped-bank write events through each map
    // (mod.rs H7 FMC seat pin + fsmc.rs tapped-bank pin shapes).
    #[test]
    fn h742_h750_fmc_tap_regs_through_maps() {
        for (what, svd) in MAPS {
            let mut ext = crate::ext_devices::ExtDevices::default();
            ext.fsmc_taps.push(std::rc::Rc::new(std::cell::RefCell::new(
                crate::ext_devices::fsmc_tap::FsmcTap::new(
                    crate::ext_devices::fsmc_tap::FsmcTapConfig { bank: 0 }))));
            let _ = crate::system::fsmc_tap_take_events(0);
            let sys = sys_of_ext(svd, &ext);
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(0x5200_4000, 0x1234_5678); // FMC BCR1 at SVD base
            let bcr1 = rd(0x5200_4000);
            wr(0x5200_4004, 0xFFFF_FFFF); // FMC BTR1 (30-bit mask)
            let btr1 = rd(0x5200_4004);
            // 8080 tap: command at bank offset 0, data at RS offset 0x20000.
            wr(0x6000_0000, 0x2C);
            wr(0x6002_0000, 0xF800);
            let ev = crate::system::fsmc_tap_take_events(0);
            assert_eq!(bcr1, 0x1234_5678, "{what} FMC BCR1 at SVD base 0x52004000");
            assert_eq!(btr1, 0x3FFF_FFFF, "{what} FMC BTR1 masked store");
            assert_eq!(ev, vec![0x8000_0000, 0x2C, 0x8000_0000 | 0x2_0000, 0xF800],
                "{what} FMC bank0 tapped writes carry offsets");
        }
    }

    // SAI1/SAI2/SAI3 audio capture through each map (smallprove
    // f446_i2s_sai pin shape at the H7 seats/IRQs 87/91/114).
    #[test]
    fn h742_h750_sai_audio_capture_through_maps() {
        for (what, svd) in MAPS {
            let _ = crate::system::audio_take_capture();
            let sys = sys_of(svd);
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(0x4001_5800 + 0x14, 1); // SAI1 IM OVRUDRIE
            wr(0x4001_5800 + 0x20, 0xBEEF); // SAI1 DR
            let sai1_sr = rd(0x4001_5800 + 0x18);
            let pend87 = sys.p.nvic.borrow().irq_pending(87);
            wr(0x4001_5C00 + 0x14, 1); // SAI2 IM
            wr(0x4001_5C00 + 0x20, 0xCAFE); // SAI2 DR
            let pend91 = sys.p.nvic.borrow().irq_pending(91);
            wr(0x4001_6000 + 0x14, 1); // SAI3 IM
            wr(0x4001_6000 + 0x20, 0x1234); // SAI3 DR
            let pend114 = sys.p.nvic.borrow().irq_pending(114);
            let captured = crate::system::audio_take_capture();
            for irq in [87, 91, 114] { sys.p.nvic.borrow_mut().clear_pending(irq); }
            assert_eq!(sai1_sr, 0x13, "{what} SAI1 SR=0x13 after DR write");
            assert!(pend87, "{what} SAI1 DR write pends IRQ87");
            assert!(pend91, "{what} SAI2 DR write pends IRQ91");
            assert!(pend114, "{what} SAI3 DR write pends IRQ114");
            assert_eq!(captured, vec![0xBEEFu16, 0xCAFE, 0x1234],
                "{what} SAI1+SAI2+SAI3 samples reach host audio capture");
        }
    }

    // QUADSPI indirect read through each map (qspi.rs
    // h7_ccr_layout_openmv_guest_ccr shape at the SVD slot
    // @0x52005000; image registered pre-construction).
    #[test]
    fn h742_h750_qspi_indirect_through_maps() {
        for (what, svd) in MAPS {
            qspi::qspi_register_flash("QUADSPI", &[0xEF, 0x40, 0x15, 0x00, 0xAA, 0xBB, 0xCC, 0xDD]);
            let sys = sys_of(svd);
            let b = 0x5200_5000u32;
            assert!(slot_is::<qspi::Qspi>(&sys, b, "QUADSPI"), "{what} QUADSPI slot is a Qspi");
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(b, 0x311); // CR as guest (EN + DMAEN/TCIE bits)
            wr(b + 0x04, 0x180100); // DCR as guest
            wr(b + 0x0C, 2); // FCR CTCF clear TC
            wr(b + 0x10, 0); // DLR = 0 (1 data byte)
            wr(b + 0x14, 0x0500_0105); // CCR exactly as OpenMV guest
            let sr = rd(b + 0x08);
            let dr = rd(b + 0x20);
            qspi::qspi_clear_flash();
            assert_ne!(sr & (1 << 1), 0, "{what} QUADSPI TCF latched: SR={sr:#x}");
            assert_eq!(sr & (1 << 5), 0, "{what} QUADSPI BUSY clear at completion");
            assert_eq!(dr & 0xFF, 0xEF, "{what} QUADSPI DR first byte from flash image");
        }
    }

    // Classic DMA1 stream0 MEM2MEM staging + TC pend through each map
    // (dma.rs en-edge staging law at the F4/H7 stream seats).
    #[test]
    fn h742_h750_dma_mem2mem_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let b = 0x4002_0000u32; // DMA1
            sys.p.nvic.borrow_mut().clear_pending(11);
            sys.p.write(&sys, b + 0x18, 4, 0x2000_0100); // S0PAR
            sys.p.write(&sys, b + 0x1C, 4, 0x2000_0200); // S0M0AR
            sys.p.write(&sys, b + 0x14, 4, 16); // S0NDTR
            // CR: EN|TCIE|DIR=mem2mem(2<<6)|MINC(10)|PSIZE32[12:11]|MSIZE32[14:13]
            let cr = 1 | (1 << 4) | (2 << 6) | (1 << 10) | (2 << 11) | (2 << 13);
            sys.p.write(&sys, b + 0x10, 4, cr);
            let t = sys.take_pending_dma_transfer(0)
                .unwrap_or_else(|| panic!("{what} DMA1 S0 staged at EN"));
            let staged = (t.direction, t.dma_name.clone(), t.stream_idx, t.src, t.dst, t.size, t.p_size, t.peripheral);
            let pend_at_en = sys.p.nvic.borrow().irq_pending(11);
            sys.mark_dma_completed(0, true);
            let pend_tc = sys.p.nvic.borrow().irq_pending(11);
            let lisr = sys.p.read(&sys, b, 4);
            let _ = sys.dma_check_completion(0);
            sys.p.nvic.borrow_mut().clear_pending(11);
            assert_eq!(staged.0, crate::system::DmaDir::MemCopy, "{what} DMA1 S0 MEM2MEM staged");
            assert_eq!((staged.1.as_str(), staged.2), ("DMA1", 0), "{what} DMA1 S0 global slot 0");
            assert_eq!((staged.3, staged.4, staged.5, staged.6), (0x2000_0100, 0x2000_0200, 64, 4),
                "{what} DMA1 S0 descriptor staged (16x32-bit)");
            assert!(!staged.7, "{what} DMA1 S0 mem2mem is not peripheral");
            assert!(!pend_at_en, "{what} DMA1 TCIE must not pend at EN");
            assert!(pend_tc, "{what} DMA1 S0 TC pends IRQ11");
            assert_ne!(lisr & (1 << 5), 0, "{what} DMA1 LISR TCIF0 latched at TC");
        }
    }

    // DMAMUX1 request-id store/mask law through each map
    // (dmamux.rs reset_store_and_masks pin shape; G4 wave-2 precedent).
    #[test]
    fn h742_h750_dmamux_store_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let b = 0x4002_0800u32; // DMAMUX1
            assert_eq!(sys.p.read(&sys, b, 4), 0, "{what} DMAMUX1 C0CR reset 0");
            sys.p.write(&sys, b + 0x04, 4, 0xFFFF_FFFF); // C1CR
            let r = sys.p.read(&sys, b + 0x04, 4);
            assert_eq!(r & 0x7F, 0x7F, "{what} DMAMUX1 C1CR DMAREQ_ID stores");
            assert_eq!(r & (1 << 7), 0, "{what} DMAMUX1 C1CR reserved bit7 dropped");
            assert_eq!(r >> 27, 0, "{what} DMAMUX1 C1CR SYNC_ID is 3 bits");
        }
    }

    // CEC TXEND-exact-tick + RX delivery through each map
    // (smallprove f446_cec pin shape; H7 SVD CEC IRQ94).
    #[test]
    fn h742_h750_cec_tx_rx_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let b = 0x4000_6C00u32;
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            tick_slot(&sys, b, "CEC");
            wr(b + 0x14, (1 << 9) | (1 << 1)); // IER TXENDIE|RXENDIE
            wr(b + 0x08, 0xFF); // TXDR all-ones byte
            wr(b, 0x7); // CR CECEN|TXSOM|TXEOM
            let total = cec::CEC_START_TICKS + 9 * cec::CEC_BIT1_TICKS + cec::CEC_BIT0_TICKS;
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(total - 1, Ordering::Relaxed);
            tick_slot(&sys, b, "CEC");
            let isr_early = rd(b + 0x10);
            crate::system::INSTRUCTION_COUNT.fetch_add(1, Ordering::Relaxed);
            tick_slot(&sys, b, "CEC");
            let isr_txend = rd(b + 0x10);
            let pend_tx = sys.p.nvic.borrow().irq_pending(94);
            let cr_after = rd(b);
            sys.p.nvic.borrow_mut().clear_pending(94);
            let fed = {
                let slot = sys.p.peripherals.iter().find(|s| s.start == b).unwrap();
                let mut bd = slot.peripheral.borrow_mut();
                bd.as_any_mut().downcast_mut::<cec::Cec>().unwrap()
                    .feed_frame(&sys, &[0xAB, 0xCD])
            };
            crate::system::INSTRUCTION_COUNT.fetch_add(cec::CEC_BIT0_TICKS, Ordering::Relaxed);
            tick_slot(&sys, b, "CEC");
            let isr_rx1 = rd(b + 0x10);
            let rx1 = rd(b + 0x0C);
            crate::system::INSTRUCTION_COUNT.fetch_add(cec::CEC_BIT0_TICKS, Ordering::Relaxed);
            tick_slot(&sys, b, "CEC");
            let isr_rx2 = rd(b + 0x10);
            let rx2 = rd(b + 0x0C);
            let pend_rx = sys.p.nvic.borrow().irq_pending(94);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            sys.p.nvic.borrow_mut().clear_pending(94);
            assert_eq!(isr_early & (1 << 9), 0, "{what} CEC TXEND must not set early");
            assert_ne!(isr_txend & (1 << 9), 0, "{what} CEC TXEND at exact tick");
            assert!(pend_tx, "{what} CEC TXEND pends IRQ94 (SVD)");
            assert_eq!(cr_after & 0x2, 0, "{what} CEC HW clears TXSOM at completion");
            assert_eq!(fed, 2, "{what} CEC RX frame queued");
            assert_ne!(isr_rx1 & 1, 0, "{what} CEC RXP with first byte");
            assert_eq!(rx1, 0xAB, "{what} CEC first RX byte in RXDR");
            assert_ne!(isr_rx2 & (1 << 1), 0, "{what} CEC RXEND with last byte");
            assert_eq!(rx2, 0xCD, "{what} CEC second RX byte in RXDR");
            assert!(pend_rx, "{what} CEC RX pends IRQ94 (SVD)");
        }
    }

    // SPDIFRX BMC subframe decode through each map (smallprove
    // spdif_feed_x_subframe shape; H7 SVD SPDIF IRQ97).
    #[test]
    fn h742_h750_spdifrx_decode_through_maps() {
        fn feed_x(sys: &crate::system::System, b: u32) {
            let audio: u32 = 0x00AB_C123;
            let mut data: Vec<bool> = vec![true, true, true, false];
            for i in 0..24 { data.push((audio >> i) & 1 != 0); }
            data.push(true); // V
            data.push(false); // U
            data.push(true); // C
            let ones: u32 = data.iter().map(|&x| x as u32).sum();
            data.push(ones % 2 == 1); // P even parity
            let mut samples: Vec<u8> = Vec::new();
            let mut level: u8 = 0;
            for &bit in &data {
                level ^= 1;
                samples.push(level);
                if bit { level ^= 1; }
                samples.push(level);
            }
            let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                .expect("SPDIFRX slot must claim at 0x40004000");
            let mut bd = slot.peripheral.borrow_mut();
            let s = bd.as_any_mut().downcast_mut::<spdifrx::SpdifRx>().unwrap();
            let mut bits: u64 = 0;
            for (k, &v) in samples.iter().enumerate() { bits |= (v as u64) << k; }
            s.feed_bits(sys, bits, 64);
        }
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let b = 0x4000_4000u32;
            sys.p.write(&sys, b, 4, 3); // CR SPDIFEN=3
            sys.p.write(&sys, b + 0x04, 4, 1); // IMR RXNEIE
            sys.p.nvic.borrow_mut().clear_pending(97);
            feed_x(&sys, b);
            let sr = sys.p.read(&sys, b + 0x08, 4);
            let dr = sys.p.read(&sys, b + 0x10, 4);
            let pend = sys.p.nvic.borrow().irq_pending(97);
            sys.p.nvic.borrow_mut().clear_pending(97);
            assert_ne!(sr & 1, 0, "{what} SPDIFRX RXNE after subframe");
            assert_ne!(sr & (1 << 4), 0, "{what} SPDIFRX SBD on preamble");
            assert_eq!(dr & 0xFF_FFFF, 0x00AB_C123, "{what} SPDIFRX DR audio exact");
            assert_eq!((dr >> 25) & 1, 1, "{what} SPDIFRX V bit");
            assert_eq!((dr >> 27) & 1, 1, "{what} SPDIFRX C bit");
            assert!(pend, "{what} SPDIFRX decoded frame pends IRQ97 (SVD)");
        }
    }

    // LPTIM1 counter/CMP/ARR through each map (smallprove f413
    // pin shape; H7 SVD LPTIM1 IRQ93).
    #[test]
    fn h742_h750_lptim_counter_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let b = 0x4000_2400u32;
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(b + 0x18, 9); // ARR
            wr(b + 0x14, 5); // CMP
            wr(b + 0x08, 0x3); // IER CMPM|ARRM
            wr(b + 0x04, 0x18); // ICR drop CMPOK|ARROK
            wr(b + 0x10, 0x5); // CR ENABLE|CNTSTRT
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(7, Ordering::Relaxed);
            tick_slot(&sys, b, "LPTIM1");
            let cnt1 = rd(b + 0x1C);
            let isr1 = rd(b);
            let pend1 = sys.p.nvic.borrow().irq_pending(93);
            sys.p.nvic.borrow_mut().clear_pending(93);
            crate::system::INSTRUCTION_COUNT.fetch_add(3, Ordering::Relaxed);
            tick_slot(&sys, b, "LPTIM1");
            let cnt2 = rd(b + 0x1C);
            let isr2 = rd(b);
            let pend2 = sys.p.nvic.borrow().irq_pending(93);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            sys.p.nvic.borrow_mut().clear_pending(93);
            assert_eq!(cnt1, 7, "{what} LPTIM1 CNT advanced 7");
            assert_ne!(isr1 & 1, 0, "{what} LPTIM1 CMPM at CNT==CMP");
            assert_eq!(isr1 & 2, 0, "{what} LPTIM1 ARRM clear before wrap");
            assert!(pend1, "{what} LPTIM1 CMPM pends IRQ93 (SVD)");
            assert_eq!(cnt2, 0, "{what} LPTIM1 CNT wrapped to 0");
            assert_ne!(isr2 & 2, 0, "{what} LPTIM1 ARRM at wrap");
            assert!(pend2, "{what} LPTIM1 ARRM pends IRQ93");
        }
    }

    // COMP1 (comp_h7) DAC-vs-pin compare + EXTI20/IRQ137 through
    // each map (comp_h7.rs real_h743_system pin shape, bus-driven).
    #[test]
    fn h742_h750_coph7_compare_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let (comp, exti, dac) = (0x5800_3800u32, 0x5800_0000u32, 0x4000_7400u32);
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(exti + 0x80, 1 << 20); // CPUIMR1 line20 (COMP1 wkup)
            wr(exti, 1 << 20); // RTSR1 line20
            wr(dac, 1); // DAC CR EN1
            wr(dac + 0x08, 0x800); // DHR12R1
            sys.p.gpio.borrow_mut().set_input_pin(1, 0, true); // PB0 high
            assert!(slot_is::<comp_h7::CompH7>(&sys, comp, "COMP1"), "{what} COMP1 slot is a CompH7");
            wr(comp + 0x0C, 1 | (4 << 16)); // CFGR1 EN, INMSEL=DAC1, no ITEN
            tick_slot(&sys, comp, "COMP1");
            let pr = rd(exti + 0x88); // CPUPR1
            let pend137_early = sys.p.nvic.borrow().irq_pending(137);
            let pend22 = sys.p.nvic.borrow().irq_pending(22);
            wr(comp + 0x0C, 1 | (1 << 6) | (4 << 16)); // + ITEN
            let sr = rd(comp);
            let pend137 = sys.p.nvic.borrow().irq_pending(137);
            sys.p.nvic.borrow_mut().clear_pending(137);
            sys.p.gpio.borrow_mut().set_input_pin(1, 0, false);
            assert_eq!(pr & (1 << 20), 1 << 20, "{what} CPUPR1 line20 latched (COMP1 wkup)");
            assert!(!pend137_early, "{what} no IRQ137 without ITEN");
            assert!(!pend22, "{what} no WB IRQ22 on H7");
            assert_eq!(sr & (1 << 16), 1 << 16, "{what} C1IF set via direct path");
            assert!(pend137, "{what} COMP1 pends IRQ137 (SVD)");
        }
    }

    // OPAMP1/2 CSR+OTR store masks and VREFBUF CSR/CCR stores
    // through each map (opamp.rs/vrefbuf.rs pin shapes).
    #[test]
    fn h742_h750_opamp_vrefbuf_through_maps() {
        const OPAMP1_CSR_MASK: u32 = (1 << 0) | (1 << 1) | (3 << 2) | (3 << 5)
            | (1 << 8) | (1 << 11) | (3 << 12) | (0xF << 14) | (1 << 18) | (1 << 29);
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            let o = 0x4000_9000u32; // OPAMP
            assert_eq!(rd(o), 0, "{what} OPAMP1_CSR reset 0");
            assert_eq!(rd(o + 0x10), 0, "{what} OPAMP2_CSR reset 0");
            wr(o, 0xFFFF_FFFF);
            let csr1 = rd(o);
            wr(o + 0x10, 0xFFFF_FFFF);
            let csr2 = rd(o + 0x10);
            wr(o + 0x04, 0xFFFF_FFFF); // OPAMP1_OTR
            let otr = rd(o + 0x04);
            wr(o + 0x18, 0x1F1F); // OPAMP2_HSOTR
            let hsotr = rd(o + 0x18);
            assert_eq!(csr1, OPAMP1_CSR_MASK, "{what} OPAMP1 CSR keeps only SVD fields");
            assert_eq!(csr1 & (1 << 30), 0, "{what} OPAMP1 CALOUT reads 0");
            assert_eq!(csr2, OPAMP1_CSR_MASK & !(3 << 2), "{what} OPAMP2 CSR drops VP_SEL");
            assert_eq!(otr, 0x1F | (0x1F << 8), "{what} OPAMP1 OTR trim fields store");
            assert_eq!(hsotr, 0x1F1F, "{what} OPAMP2 HSOTR store");
            // VREFBUF @0x58003C00: CSR reset HIZ=2, ENVR|VRS + CCR TRIM stores.
            assert!(slot_is::<vrefbuf::Vrefbuf>(&sys, 0x5800_3C00, "VREFBUF"),
                "{what} VREFBUF slot is a Vrefbuf");
            let v = 0x5800_3C00u32;
            assert_eq!(rd(v), 0x2, "{what} VREFBUF CSR reset HIZ");
            wr(v, 1 | (2 << 4)); // ENVR + VRS=2
            wr(v + 0x04, 0x2A); // CCR TRIM
            assert_eq!(rd(v), 1 | (2 << 4), "{what} VREFBUF CSR store");
            assert_eq!(rd(v + 0x04), 0x2A, "{what} VREFBUF CCR TRIM store");
        }
    }

    // HSEM lock/second-attempt/release-key flow through each map
    // (hsem.rs lock_second_attempt_fails_release_needs_key shape).
    #[test]
    fn h742_h750_hsem_lock_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let b = 0x5802_6400u32; // HSEM
            assert!(slot_is::<hsem::Hsem>(&sys, b, "HSEM"), "{what} HSEM slot is an Hsem");
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(b, 0x42); // core0 proc 0x42 takes sem0
            let locked = rd(b);
            wr(b, (1 << 8) | 0x99); // core1 attempt: must fail
            let still = rd(b);
            wr(b + 0x140, (0x1234 << 16) | 0); // CR wrong key
            let wrong_key = rd(b);
            wr(b + 0x140, (hsem::HSEM_CLEAR_KEY << 16) | (1 << 8)); // right key, wrong core
            let wrong_core = rd(b);
            wr(b + 0x140, (hsem::HSEM_CLEAR_KEY << 16) | 0); // right key + owner core
            let freed = rd(b);
            assert_eq!(locked, 0x8000_0042, "{what} HSEM0 locked, owner 0/0x42");
            assert_eq!(still, 0x8000_0042, "{what} HSEM second lock attempt fails");
            assert_eq!(wrong_key, 0x8000_0042, "{what} HSEM wrong clear key frees nothing");
            assert_eq!(wrong_core, 0x8000_0042, "{what} HSEM other core's CR frees nothing");
            assert_eq!(freed, 0, "{what} HSEM correct key+core releases sem0");
        }
    }

    // HRTIM master counter advance/repeat through each map
    // (hrtim.rs master_counter_advances_and_repeats shape).
    #[test]
    fn h742_h750_hrtim_master_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let m = 0x4001_7400u32; // HRTIM_Master
            assert!(slot_is::<hrtim::Hrtim>(&sys, m, "HRTIM"), "{what} HRTIM slot is an Hrtim");
            sys.p.write(&sys, m + 0x14, 4, 99); // MPER
            sys.p.write(&sys, m, 4, (1 << 3) | (1 << 16)); // MCR CONT|MCEN
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(150, Ordering::Relaxed);
            tick_slot(&sys, m, "HRTIM");
            let mcnt = sys.p.read(&sys, m + 0x10, 4);
            let misr = sys.p.read(&sys, m + 0x04, 4);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            assert_eq!(mcnt, 50, "{what} HRTIM MCNT = 150 mod 100");
            assert_ne!(misr & (1 << 4), 0, "{what} HRTIM MREP fired at wrap");
        }
    }

    // MDMA ch0 SWRQ staging + BDMA ch0 MEM2MEM staging through each
    // map (mdma.rs swrq_stages_memcopy_fields / bdma.rs
    // mem2mem_stages_fields shapes at the SVD slots).
    #[test]
    fn h742_h750_mdma_bdma_stage_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            // MDMA channel 0 base = slot + 0x40 (mdma.rs ch_base).
            let m = 0x5200_0000u32 + 0x40;
            assert!(slot_is::<mdma::Mdma>(&sys, 0x5200_0000, "MDMA"), "{what} MDMA slot is an Mdma");
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(m + 0x18, 0x2000_0100); // SAR
            wr(m + 0x1C, 0x2000_0200); // DAR
            wr(m + 0x14, 15); // BNDT 16 bytes
            wr(m + 0x0C, 1 | (1 << 5) | (1 << 16)); // CR EN|TCIE|SWRQ
            let t = sys.take_pending_dma_transfer(0)
                .unwrap_or_else(|| panic!("{what} MDMA SWRQ staged one block"));
            let staged_m = (t.direction, t.dma_name.clone(), t.stream_idx, t.src, t.dst, t.size, t.peripheral);
            let isr_flight = rd(m);
            sys.p.nvic.borrow_mut().clear_pending(122);
            sys.mark_dma_completed(16, true);
            let mdma_pend = sys.p.nvic.borrow().irq_pending(122);
            let isr_done = rd(m);
            let en_after = rd(m + 0x0C) & 1;
            let _ = sys.dma_check_completion(16);
            assert_eq!(staged_m.0, crate::system::DmaDir::MemCopy, "{what} MDMA SWRQ MemCopy");
            assert_eq!((staged_m.1.as_str(), staged_m.2), ("MDMA", 16), "{what} MDMA slot 16");
            assert_eq!((staged_m.3, staged_m.4, staged_m.5), (0x2000_0100, 0x2000_0200, 16),
                "{what} MDMA staged fields");
            assert!(!staged_m.6, "{what} MDMA mem2mem not peripheral");
            assert_ne!(isr_flight & (1 << 16), 0, "{what} MDMA CRQA active in flight");
            assert_eq!(isr_flight & (1 << 4), 0, "{what} MDMA no TCIF before completion");
            assert!(mdma_pend, "{what} MDMA TCIE pends IRQ122 at completion");
            assert_ne!(isr_done & (1 << 4), 0, "{what} MDMA TCIF latched");
            assert_eq!(en_after, 0, "{what} MDMA EN auto-cleared at TC");
            // BDMA channel 0 base = slot + 0x08 (bdma.rs ch_base).
            let bd = 0x5802_5400u32 + 0x08;
            assert!(slot_is::<bdma::Bdma>(&sys, 0x5802_5400, "BDMA"), "{what} BDMA slot is a Bdma");
            wr(bd + 0x08, 0x2000_0100); // CPAR
            wr(bd + 0x0C, 0x2000_0200); // CM0AR
            wr(bd + 0x04, 16); // CNDTR
            let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | (1 << 1) | 1;
            wr(bd, ccr); // MEM2MEM|MSIZE32|PSIZE32|MINC|TCIE|EN
            let t2 = sys.take_pending_dma_transfer(0)
                .unwrap_or_else(|| panic!("{what} BDMA staged at EN"));
            let staged_b = (t2.direction, t2.dma_name.clone(), t2.stream_idx, t2.src, t2.dst, t2.size, t2.p_size, t2.peripheral, t2.pinc);
            let ccr_live = rd(bd);
            sys.p.nvic.borrow_mut().clear_pending(129);
            sys.mark_dma_completed(32, true);
            let bdma_pend = sys.p.nvic.borrow().irq_pending(129);
            let isr_b = rd(0x5802_5400);
            let cndtr_b = rd(bd + 0x04);
            let en_b = rd(bd) & 1;
            let _ = sys.dma_check_completion(32);
            assert_eq!(staged_b.0, crate::system::DmaDir::MemCopy, "{what} BDMA MemCopy");
            assert_eq!((staged_b.1.as_str(), staged_b.2), ("BDMA", 32), "{what} BDMA slot 32");
            assert_eq!((staged_b.3, staged_b.4), (0x2000_0100, 0x2000_0200), "{what} BDMA src/dst");
            assert_eq!((staged_b.5, staged_b.6), (64, 4), "{what} BDMA 16x32-bit staged");
            assert!(!staged_b.7 && !staged_b.8, "{what} BDMA mem2mem flags");
            assert_eq!(ccr_live, ccr, "{what} BDMA CCR live until completion latch");
            assert!(bdma_pend, "{what} BDMA_CH0 TC pends IRQ129");
            assert_eq!(isr_b & 0xF, 0x7, "{what} BDMA ISR ch0 = GIF|TCIF|HTIF");
            assert_eq!(cndtr_b, 0, "{what} BDMA non-CIRC CNDTR=0 at TC");
            assert_eq!(en_b, 0, "{what} BDMA EN cleared at TC");
        }
    }

    // DMA2D R2M job staging through each map (dma2d.rs
    // start_stages_r2m_job shape at the SVD slot @0x52001000).
    #[test]
    fn h742_h750_dma2d_stage_through_maps() {
        for (what, svd) in MAPS {
            dma2d::clear_job();
            let sys = sys_of(svd);
            let b = 0x5200_1000u32;
            assert!(slot_is::<dma2d::Dma2d>(&sys, b, "DMA2D"), "{what} DMA2D slot is a Dma2d");
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            wr(b + 0x3C, 0x2000_1000); // OMAR
            wr(b + 0x44, (32 << 16) | 16); // NLR 32x16
            wr(b + 0x34, 0); // OPFCCR ARGB8888 out
            wr(b + 0x38, 0xFFFF_0000); // OCOLR red
            wr(b, (3 << 16) | 1); // CR R2M + START
            let job = dma2d::take_job().unwrap_or_else(|| panic!("{what} DMA2D job staged"));
            assert_eq!(&job[0..3], &[3, 32, 16], "{what} DMA2D R2M job mode/size");
            assert_eq!(job[9], 0x2000_1000, "{what} DMA2D job OMAR");
            assert_eq!(job[12], 0xFFFF_0000, "{what} DMA2D job output colour");
        }
    }

    // JPEG PIL-vector decode through each map slot (jpeg.rs
    // pil_vector_decodes_444 shape driven over the bus: JCEN,
    // HDR|DE config, DIR feed, SR EOCF/HPDF, DOR drain 768 bytes).
    #[test]
    fn h742_h750_jpeg_decode_through_maps() {
        const PIL16_JPG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x02, 0x01, 0x01, 0x01, 0x01, 0x01, 0x02,
    0x01, 0x01, 0x01, 0x02, 0x02, 0x02, 0x02, 0x02, 0x04, 0x03, 0x02, 0x02, 0x02, 0x02, 0x05, 0x04,
    0x04, 0x03, 0x04, 0x06, 0x05, 0x06, 0x06, 0x06, 0x05, 0x06, 0x06, 0x06, 0x07, 0x09, 0x08, 0x06,
    0x07, 0x09, 0x07, 0x06, 0x06, 0x08, 0x0b, 0x08, 0x09, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x06, 0x08,
    0x0b, 0x0c, 0x0b, 0x0a, 0x0c, 0x09, 0x0a, 0x0a, 0x0a, 0xff, 0xdb, 0x00, 0x43, 0x01, 0x02, 0x02,
    0x02, 0x02, 0x02, 0x02, 0x05, 0x03, 0x03, 0x05, 0x0a, 0x07, 0x06, 0x07, 0x0a, 0x0a, 0x0a, 0x0a,
    0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a,
    0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a,
    0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0xff, 0xc0,
    0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x10, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11,
    0x01, 0xff, 0xc4, 0x00, 0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09,
    0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05,
    0x05, 0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
    0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23,
    0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17,
    0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a,
    0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a,
    0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a,
    0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99,
    0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7,
    0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5,
    0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1,
    0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xff, 0xc4, 0x00, 0x1f, 0x01, 0x00, 0x03,
    0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x11, 0x00,
    0x02, 0x01, 0x02, 0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77, 0x00,
    0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13,
    0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15,
    0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27,
    0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88,
    0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6,
    0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4,
    0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2,
    0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9,
    0xfa, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0x28,
    0x03, 0x73, 0xe2, 0xc7, 0x59, 0x7e, 0x86, 0xbc, 0xff, 0x00, 0x0f, 0x7e, 0xc9, 0xf9, 0x0f, 0xd1,
    0x77, 0x7a, 0x1f, 0x23, 0x0e, 0xbd, 0x03, 0xf5, 0xe3, 0x73, 0xe2, 0xc7, 0x59, 0x7e, 0x86, 0xbc,
    0xff, 0x00, 0x0f, 0x7e, 0xc9, 0xf9, 0x0f, 0xd1, 0x77, 0x7a, 0x1f, 0x23, 0xff, 0xd9,];
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let b = 0x5200_3000u32;
            assert!(slot_is::<jpeg::Jpeg>(&sys, b, "JPEG"), "{what} JPEG slot is a Jpeg");
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            let sr_reset = rd(b + 0x34);
            wr(b + 0x30, 1); // CR JCEN
            wr(b + 0x04, (1 << 8) | (1 << 3)); // CONFR1 HDR|DE
            wr(b, 1); // CONFR0 START
            let mut i = 0;
            while i < PIL16_JPG.len() {
                let mut w = 0u32;
                for k in 0..4 {
                    if i + k < PIL16_JPG.len() {
                        w |= (PIL16_JPG[i + k] as u32) << (8 * k);
                    }
                }
                wr(b + 0x40, w); // DIR
                i += 4;
            }
            let sr = rd(b + 0x34);
            let c1 = rd(b + 0x04);
            let err = {
                let slot = sys.p.peripherals.iter().find(|s| s.start == b).unwrap();
                let mut bd = slot.peripheral.borrow_mut();
                bd.as_any_mut().downcast_mut::<jpeg::Jpeg>().unwrap().error()
            };
            let mut out: Vec<u8> = Vec::new();
            for _ in 0..1000 {
                if rd(b + 0x34) & (1 << 4) == 0 { break; } // SR OFNEF
                let w = rd(b + 0x44); // DOR
                for k in 0..4 { out.push(((w >> (8 * k)) & 0xFF) as u8); }
            }
            assert_eq!(sr_reset, 0x06, "{what} JPEG SR reset IFTF|IFNFF");
            assert_ne!(sr & (1 << 5), 0, "{what} JPEG decode EOCF (SR={sr:#x})");
            assert_ne!(sr & (1 << 6), 0, "{what} JPEG HPDF after header parse");
            assert!(!err, "{what} JPEG decode error latch clear");
            assert_eq!((c1 >> 16) & 0xFFFF, 16, "{what} JPEG YSIZE from SOF");
            assert_eq!(c1 & 0x3, 2, "{what} JPEG NF=3 components from SOF");
            assert_eq!(out.len(), 4 * 192, "{what} JPEG decode output 4 MCUs x 192 bytes");
            assert!(out[..64].iter().all(|&v| (126..=130).contains(&v)),
                "{what} JPEG first MCU grey block decodes near 128");
        }
    }

    // CRS sync_event lock + IRQ seat (g4seats crs_irq_seat_per_map
    // shape; H7 SVD CRS IRQ144 @0x40008400).
    #[test]
    fn h742_h750_crs_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let b = 0x4000_8400u32;
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            assert_eq!(rd(b + 0x04), 0x2022_BB7F, "{what} CRS CFGR reset (SVD)");
            wr(b + 0x04, 0xFFFF_FFFF);
            assert_eq!(rd(b + 0x04), 0xB7FF_FFFF, "{what} CRS CFGR stores defined bits only");
            wr(b + 0x04, 0x2022_BB7F);
            wr(b, (1 << 5) | (1 << 0) | (1 << 3)); // CR CEN|SYNCOKIE|ESYNCIE
            let irq_seat = {
                let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                    .unwrap_or_else(|| panic!("{what} CRS slot must claim"));
                let mut bd = slot.peripheral.borrow_mut();
                let c = bd.as_any_mut().downcast_mut::<crs::Crs>()
                    .unwrap_or_else(|| panic!("{what} CRS slot is a Crs"));
                let q = c.irq();
                c.sync_event(&sys);
                q
            };
            let isr = rd(b + 0x08);
            let pend = sys.p.nvic.borrow().irq_pending(144);
            let pend42 = sys.p.nvic.borrow().irq_pending(42);
            wr(b + 0x0C, (1 << 0) | (1 << 3)); // ICR SYNCOKC|ESYNCC
            let isr_clr = rd(b + 0x08);
            let pend_after = sys.p.nvic.borrow().irq_pending(144);
            assert_eq!(irq_seat, 144, "{what} CRS IRQ seat from SVD census");
            assert_ne!(isr & (1 << 0), 0, "{what} CRS SYNCOKF latched");
            assert_ne!(isr & (1 << 3), 0, "{what} CRS ESYNCF latched");
            assert_eq!(isr >> 16, 0xBB7F, "{what} CRS FECAP = RELOAD (perfect lock)");
            assert!(pend, "{what} CRS sync pends IRQ144");
            assert!(!pend42, "{what} CRS does not pend the WB seat 42");
            assert_eq!(isr_clr & 0x9, 0, "{what} CRS ICR clears SYNCOKF/ESYNCF");
            assert!(!pend_after, "{what} CRS ICR de-pends IRQ144");
        }
    }

    // DFSDM sinc3 injected settle through each map (smallprove
    // f412_dfsdm shape; H7 DFSDM1_FLT0 IRQ110 @0x40017000).
    #[test]
    fn h742_h750_dfsdm_settle_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let b = 0x4001_7000u32;
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            assert!(slot_is::<dfsdm::Dfsdm>(&sys, b, "DFSDM"), "{what} DFSDM slot is a Dfsdm");
            wr(b, (1 << 31) | (1 << 7)); // CH0 DFSDMEN|CHEN
            wr(b + 0x114, (2 << 29) | (15 << 16)); // FLT0 FCR sinc3 FOSR15
            wr(b + 0x110, 1); // FLT0 JCHGR ch0
            wr(b + 0x104, 1); // FLT0 CR2 JEOCIE
            wr(b + 0x100, 1 | (1 << 1)); // FLT0 CR1 DFEN|JSWSTART
            let mut last = 0u32;
            for conv in 0..3 {
                {
                    let slot = sys.p.peripherals.iter().find(|s| s.start == b).unwrap();
                    let mut bd = slot.peripheral.borrow_mut();
                    bd.as_any_mut().downcast_mut::<dfsdm::Dfsdm>().unwrap()
                        .feed_bits(&sys, 0, u64::MAX, 16);
                }
                last = rd(b + 0x118); // JDATAR (drains JEOCF)
                if conv < 2 {
                    wr(b + 0x100, 1);
                    wr(b + 0x100, 1 | (1 << 1));
                }
            }
            let pend = sys.p.nvic.borrow().irq_pending(110);
            sys.p.nvic.borrow_mut().clear_pending(110);
            let raw = (last >> 8) & 0xFF_FFFF;
            let v = ((raw << 8) as i32) >> 8;
            assert!((8388607 - v).abs() <= 2, "{what} DFSDM ones settle at +FS in JDATAR (got {v})");
            assert_eq!(last & 0x7, 0, "{what} DFSDM JDATACH=0");
            assert!(pend, "{what} DFSDM JEOCIE pends FLT0 IRQ110 (SVD)");
        }
    }

    // SWPMI LPBK echo + peer inject through each map (smallprove
    // h743_h745_swpmi shape; same seat/IRQ115 on H742/H750).
    #[test]
    fn h742_h750_swpmi_loopback_through_maps() {
        for (what, svd) in MAPS {
            let sys = sys_of(svd);
            let b = 0x4000_8800u32;
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            assert_eq!(rd(b + 0x0C), 0x2C2, "{what} SWPMI ISR reset");
            assert_eq!(rd(b + 0x04), 1, "{what} SWPMI BRR reset");
            wr(b, (1 << 5) | (1 << 3) | (1 << 4)); // SWPACT|TXMODE|LPBK
            wr(b + 0x1C, 0xA5); // TDR
            let rfl = rd(b + 0x18);
            let echo = rd(b + 0x20); // RDR pops echo byte
            let tx = swpmi::swpmi_take_tx(&sys, "SWPMI");
            wr(b + 0x14, 1 << 5); // IER RXNEIE
            swpmi::swpmi_inject_byte(&sys, "SWPMI", 0x3C);
            let pend = sys.p.nvic.borrow().irq_pending(115);
            let peer = rd(b + 0x20);
            sys.p.nvic.borrow_mut().clear_pending(115);
            assert_eq!(rfl, 1, "{what} SWPMI RFL=1 after echo");
            assert_eq!(echo, 0xA5, "{what} SWPMI RDR pops echo byte");
            assert_eq!(tx, vec![0xA5u8], "{what} SWPMI TX byte on wire log");
            assert!(pend, "{what} SWPMI RXNEIE pends IRQ115 (SVD)");
            assert_eq!(peer, 0x3C, "{what} SWPMI peer byte via RDR");
        }
    }
}

// Wave-3 proof pins for the small columns (F042F6/F072RB/F030R8/G071RB/
// WB09KE/WB05KZ/G491RE/G431KB/L432KC): functional transfers through each
// chip's OWN SVD map. I2C/SPI rows earn against engine regfile peers,
// SD-over-SPI against the engine SdCard model, COMP against DAC-vs-pin
// compares at silicon field offsets. Test-only module (append-only).
#[cfg(test)]
mod f0prove3_tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn sys_of(svd: &'static str) -> std::rc::Rc<crate::system::System> {
        let p = Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        crate::system::test_system_with_peripherals(p)
    }

    fn sys_ext(
        svd: &'static str,
        ext: &crate::ext_devices::ExtDevices,
    ) -> std::rc::Rc<crate::system::System> {
        let p = Peripherals::from_svd(svd, crate::system::dummy_gpio(), ext);
        crate::system::test_system_with_peripherals(p)
    }

    fn tick_slot(sys: &crate::system::System, base: u32, what: &str) {
        let slot = sys.p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"));
        slot.peripheral.borrow_mut().tick(sys);
    }

    // (1) I2C master transfers against an engine regfile peer through
    // each map's own I2C1 (TIMINGR/ISR layout at the SVD seats):
    // pointer-write txn (ADDR/TC/STOPF), data-write txn (AUTOEND STOPF,
    // BUSY drops), read txn (RXNE + byte-exact RXDR).
    #[test]
    fn f0prove3_i2c_regfile_transfers_through_maps() {
        use crate::ext_devices::i2c_regfile::{I2cRegFile, I2cRegFileConfig};
        for (svd, what, i2c) in [
            (include_str!("../../../site/vendor/stm32f0x2.svd"), "F042/F072", 0x4000_5400u32),
            (include_str!("../../../site/vendor/stm32f0x0.svd"), "F030", 0x4000_5400),
            (include_str!("../../../site/vendor/stm32g071.svd"), "G071", 0x4000_5400),
            (include_str!("../../../site/vendor/stm32wb09.svd"), "WB09", 0x4100_0000),
            (include_str!("../../../site/vendor/stm32wb05.svd"), "WB05", 0x4100_0000),
        ] {
            let mut ext = crate::ext_devices::ExtDevices::default();
            ext.i2c_regfiles.push(std::rc::Rc::new(std::cell::RefCell::new(
                I2cRegFile::new(I2cRegFileConfig {
                    peripheral: "I2C1".into(),
                    address: 0x50,
                    size: 16,
                    init: vec![0; 16],
                    clear_on_read: vec![],
                    ptr_bytes: 1,
                }),
            )));
            let sys = sys_ext(svd, &ext);
            let (cr1, cr2, isr, icr, rxdr, txdr) = (i2c, i2c + 4, i2c + 0x18, i2c + 0x1C, i2c + 0x24, i2c + 0x28);
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(cr1, 1); // PE
            // Pointer-write txn: START, SADD W, NBYTES=1, TXDR=0x10.
            wr(cr2, 0xA0 | (1 << 13) | (1 << 16));
            assert_ne!(rd(isr) & (1 << 3), 0, "{what} I2C ADDR after START");
            wr(icr, 1 << 3); // ADDRCF
            assert_ne!(rd(isr) & 1, 0, "{what} I2C TXE after ADDRCF");
            wr(txdr, 0x10); // regfile pointer
            assert_ne!(rd(isr) & (1 << 6), 0, "{what} I2C TC after pointer byte");
            wr(cr2, 1 << 14); // STOP
            assert_ne!(rd(isr) & (1 << 5), 0, "{what} I2C STOPF after STOP");
            wr(icr, 1 << 5); // STOPCF
            // Data-write txn: NBYTES=3 (ptr re-arm) + AUTOEND.
            wr(cr2, 0xA0 | (1 << 13) | (3 << 16) | (1 << 25));
            assert_ne!(rd(isr) & (1 << 3), 0, "{what} I2C ADDR (data write)");
            wr(icr, 1 << 3);
            wr(txdr, 0x10); // pointer byte
            wr(txdr, 0xAB);
            assert_eq!(rd(isr) & (1 << 6), 0, "{what} I2C no TC before last byte");
            wr(txdr, 0xCD);
            let isr_now = rd(isr);
            assert_ne!(isr_now & (1 << 5), 0, "{what} I2C AUTOEND STOPF");
            assert_eq!(isr_now & (1 << 15), 0, "{what} I2C BUSY clear after AUTOEND");
            // Read txn: pointer 0x10, read 2 bytes back.
            wr(cr2, 0xA0 | (1 << 13) | (1 << 16));
            wr(icr, 1 << 3);
            wr(txdr, 0x10);
            wr(cr2, 0xA1 | (1 << 10) | (1 << 13) | (2 << 16)); // RD, START, NBYTES=2
            wr(icr, 1 << 3);
            assert_ne!(rd(isr) & (1 << 2), 0, "{what} I2C RXNE on read");
            assert_eq!(rd(rxdr) & 0xFF, 0xAB, "{what} I2C regfile[0x10] readback");
            assert_eq!(rd(rxdr) & 0xFF, 0xCD, "{what} I2C regfile[0x11] readback");
            assert_ne!(rd(isr) & (1 << 6), 0, "{what} I2C RX TC after NBYTES reads");
        }
    }

    // (2) SPI master transfers against an engine MFRC regfile peer:
    // CR1 SPE|MSTR, address-phase byte returns status, data-phase
    // bytes read back seeded registers in order (MOSI+MISO both ways).
    #[test]
    fn f0prove3_spi_regfile_transfers_through_maps() {
        use crate::ext_devices::spi_regfile::{SpiRegFile, SpiRegFileConfig, FRAMING_MFRC};
        for (svd, what, spi_name, spi) in [
            (include_str!("../../../site/vendor/stm32f0x2.svd"), "F042/F072", "SPI1", 0x4001_3000u32),
            (include_str!("../../../site/vendor/stm32f0x0.svd"), "F030", "SPI1", 0x4001_3000),
            (include_str!("../../../site/vendor/stm32g071.svd"), "G071", "SPI1", 0x4001_3000),
            (include_str!("../../../site/vendor/stm32wb09.svd"), "WB09", "SPI3", 0x4100_7000),
            (include_str!("../../../site/vendor/stm32wb05.svd"), "WB05", "SPI3", 0x4100_7000),
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491", "SPI1", 0x4001_3000),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431", "SPI1", 0x4001_3000),
            (include_str!("../../../site/vendor/stm32l432.svd"), "L432", "SPI1", 0x4001_3000),
        ] {
            let mut init = vec![0u8; 128];
            init[0x10] = 0xA1; init[0x11] = 0xB2; init[0x12] = 0xC3;
            let mut ext = crate::ext_devices::ExtDevices::default();
            ext.spi_regfiles.push(std::rc::Rc::new(std::cell::RefCell::new(
                SpiRegFile::new(SpiRegFileConfig {
                    peripheral: spi_name.into(), cs: None, size: 128,
                    init, status: 0x00, framing: FRAMING_MFRC, ro_mask: vec![],
                }),
            )));
            let sys = sys_ext(svd, &ext);
            let dr = spi + 0x0C;
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(spi, (1 << 6) | (1 << 2)); // CR1 SPE|MSTR
            wr(dr, 0x80 | 0x10); // read-addr byte (MFRC: bit7|addr)
            assert_eq!(rd(dr) & 0xFF, 0x00, "{what} SPI addr-phase status byte");
            wr(dr, 0x00);
            assert_eq!(rd(dr) & 0xFF, 0xA1, "{what} SPI reg[0x10] over MISO");
            wr(dr, 0x00);
            assert_eq!(rd(dr) & 0xFF, 0xB2, "{what} SPI reg[0x11] over MISO");
            wr(dr, 0x00);
            assert_eq!(rd(dr) & 0xFF, 0xC3, "{what} SPI reg[0x12] over MISO");
        }
    }

    // (3) SD card over SPI against the engine SdCard model: CMD0 ->
    // CMD55/ACMD41 (busy then ready) -> CMD17 block read returns the
    // loaded image byte-exact through each map's SPI master.
    #[test]
    fn f0prove3_sd_over_spi_through_maps() {
        use crate::ext_devices::sd_card::{SdCard, SdCardConfig};
        for (svd, what, spi_name, spi) in [
            (include_str!("../../../site/vendor/stm32f0x2.svd"), "F042/F072", "SPI1", 0x4001_3000u32),
            (include_str!("../../../site/vendor/stm32f0x0.svd"), "F030", "SPI1", 0x4001_3000),
            (include_str!("../../../site/vendor/stm32g071.svd"), "G071", "SPI1", 0x4001_3000),
            (include_str!("../../../site/vendor/stm32wb09.svd"), "WB09", "SPI3", 0x4100_7000),
            (include_str!("../../../site/vendor/stm32wb05.svd"), "WB05", "SPI3", 0x4100_7000),
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491", "SPI1", 0x4001_3000),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431", "SPI1", 0x4001_3000),
            (include_str!("../../../site/vendor/stm32l432.svd"), "L432", "SPI1", 0x4001_3000),
        ] {
            let card = std::rc::Rc::new(std::cell::RefCell::new(SdCard::new(SdCardConfig {
                peripheral: spi_name.into(), blocks: 4, cs: None,
            })));
            let mut img = vec![0xFFu8; 4 * 512];
            for i in 0..512 { img[i] = (i ^ 0x5A) as u8; }
            card.borrow_mut().load_image(&img);
            let mut ext = crate::ext_devices::ExtDevices::default();
            ext.spi_sds.push(card);
            let sys = sys_ext(svd, &ext);
            let dr = spi + 0x0C;
            sys.p.write(&sys, spi, 4, (1 << 6) | (1 << 2)); // CR1 SPE|MSTR
            let xfer = |sys: &crate::system::System, b: u8| -> u8 {
                sys.p.write(&sys, dr, 4, b as u32);
                (sys.p.read(&sys, dr, 4) & 0xFF) as u8
            };
            let cmd = |sys: &crate::system::System, idx: u8, arg: u32| -> u8 {
                xfer(sys, 0x40 | idx);
                xfer(sys, (arg >> 24) as u8);
                xfer(sys, (arg >> 16) as u8);
                xfer(sys, (arg >> 8) as u8);
                xfer(sys, arg as u8);
                xfer(sys, 0x95);
                for _ in 0..16 {
                    let r1 = xfer(sys, 0xFF);
                    if r1 != 0xFF { return r1; }
                }
                0xFF
            };
            assert_eq!(cmd(&sys, 0, 0), 0x01, "{what} SD CMD0 idle R1");
            assert_eq!(cmd(&sys, 55, 0), 0x01, "{what} SD CMD55 R1");
            assert_eq!(cmd(&sys, 41, 0), 0x01, "{what} SD ACMD41 busy");
            assert_eq!(cmd(&sys, 55, 0), 0x01, "{what} SD CMD55 R1 (2)");
            assert_eq!(cmd(&sys, 41, 0), 0x00, "{what} SD ACMD41 ready");
            assert_eq!(cmd(&sys, 17, 0), 0x00, "{what} SD CMD17 R1");
            let mut tok = 0u8;
            for _ in 0..16 {
                tok = xfer(&sys, 0xFF);
                if tok == 0xFE { break; }
            }
            assert_eq!(tok, 0xFE, "{what} SD CMD17 data token");
            for i in 0..512 {
                assert_eq!(xfer(&sys, 0xFF), (i ^ 0x5A) as u8,
                    "{what} SD block0 byte {i} byte-exact over SPI");
            }
        }
    }

    // DAC TEN-law through the F0/G0 DAC seats (CR@+0x00 EN/TEN,
    // DHR12R1@+0x08, DOR1@+0x2C; CH2 at +0x14/+0x30).
    #[test]
    fn f0prove3_dac_through_f0_g071_maps() {
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32f0x2.svd"), "F042/F072"),
            (include_str!("../../../site/vendor/stm32g071.svd"), "G071"),
        ] {
            let sys = sys_of(svd);
            let d = 0x4000_7400u32;
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(d, 1); // CR EN1, TEN1 clear
            wr(d + 0x08, 0xABC); // DHR12R1
            assert_eq!(rd(d + 0x2C) & 0xFFF, 0xABC, "{what} DAC DOR1 loads (TEN=0)");
            wr(d, 1 | (1 << 2)); // TEN1 set
            wr(d + 0x08, 0x123);
            assert_eq!(rd(d + 0x2C) & 0xFFF, 0xABC, "{what} DAC DOR1 holds (TEN stages)");
            wr(d + 0x04, 1); // SWTRIGR SWTRIG1
            assert_eq!(rd(d + 0x2C) & 0xFFF, 0x123, "{what} DAC DOR1 converted on SWTRIG");
            wr(d, 1 | (1 << 2) | (1 << 16) | (1 << 18)); // EN2|TEN2 too
            wr(d + 0x14, 0x555); // DHR12R2 staged
            wr(d + 0x04, 1 << 1); // SWTRIG2
            assert_eq!(rd(d + 0x30) & 0xFFF, 0x555, "{what} DAC DOR2 converted on SWTRIG2");
        }
    }

    // CEC TX (exact-tick TXEND, never early) + RX (feed_frame decode)
    // through the F0 CEC and G071 HDMI_CEC seats.
    #[test]
    fn f0prove3_cec_tx_rx_through_f0_g071_maps() {
        for (svd, what, irq) in [
            (include_str!("../../../site/vendor/stm32f0x2.svd"), "F042/F072", 30i32),
            (include_str!("../../../site/vendor/stm32g071.svd"), "G071", 30),
        ] {
            let sys = sys_of(svd);
            let b = 0x4000_7800u32;
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            tick_slot(&sys, b, "CEC");
            wr(b + 0x14, (1 << 9) | (1 << 1)); // IER TXENDIE|RXENDIE
            wr(b + 0x08, 0xFF); // TXDR all-ones byte
            wr(b + 0x00, 0x7); // CR CECEN|TXSOM|TXEOM
            let total = cec::CEC_START_TICKS + 9 * cec::CEC_BIT1_TICKS + cec::CEC_BIT0_TICKS;
            let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
            crate::system::INSTRUCTION_COUNT.fetch_add(total - 1, Ordering::Relaxed);
            tick_slot(&sys, b, "CEC");
            let isr_early = rd(b + 0x10);
            crate::system::INSTRUCTION_COUNT.fetch_add(1, Ordering::Relaxed);
            tick_slot(&sys, b, "CEC");
            let isr_txend = rd(b + 0x10);
            let pend_tx = sys.p.nvic.borrow().irq_pending(irq);
            let cr_after = rd(b + 0x00);
            sys.p.nvic.borrow_mut().clear_pending(irq);
            let fed = {
                let slot = sys.p.peripherals.iter().find(|s| s.start == b).unwrap();
                let mut bd = slot.peripheral.borrow_mut();
                bd.as_any_mut().downcast_mut::<cec::Cec>().unwrap()
                    .feed_frame(&sys, &[0xAB, 0xCD])
            };
            crate::system::INSTRUCTION_COUNT.fetch_add(cec::CEC_BIT0_TICKS, Ordering::Relaxed);
            tick_slot(&sys, b, "CEC");
            let isr_rx1 = rd(b + 0x10);
            let rx1 = rd(b + 0x0C);
            crate::system::INSTRUCTION_COUNT.fetch_add(cec::CEC_BIT0_TICKS, Ordering::Relaxed);
            tick_slot(&sys, b, "CEC");
            let isr_rx2 = rd(b + 0x10);
            let rx2 = rd(b + 0x0C);
            let pend_rx = sys.p.nvic.borrow().irq_pending(irq);
            crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
            sys.p.nvic.borrow_mut().clear_pending(irq);
            assert_eq!(isr_early & (1 << 9), 0, "{what} CEC TXEND must not set early");
            assert_ne!(isr_txend & (1 << 9), 0, "{what} CEC TXEND at exact tick");
            assert!(pend_tx, "{what} CEC TXEND pends IRQ{irq} (SVD/model seat)");
            assert_eq!(cr_after & 0x2, 0, "{what} CEC HW clears TXSOM at completion");
            assert_eq!(fed, 2, "{what} CEC RX frame queued");
            assert_ne!(isr_rx1 & 1, 0, "{what} CEC RXP with first byte");
            assert_eq!(rx1, 0xAB, "{what} CEC first RX byte in RXDR");
            assert_ne!(isr_rx2 & (1 << 1), 0, "{what} CEC RXEND with last byte");
            assert_eq!(rx2, 0xCD, "{what} CEC second RX byte in RXDR");
            assert!(pend_rx, "{what} CEC RX pends IRQ{irq}");
        }
    }

    // TSC acquisition through the F0 map: injected group counts latch
    // into IOG1CR/IOG3CR at START, EOAF sets, START self-clears.
    #[test]
    fn f0prove3_tsc_through_f0x2_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32f0x2.svd"));
        let b = 0x4002_4000u32;
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        {
            let slot = sys.p.peripherals.iter().find(|s| s.start == b).unwrap();
            let mut bd = slot.peripheral.borrow_mut();
            let t = bd.as_any_mut().downcast_mut::<tsc::Tsc>().unwrap();
            t.set_group_count(1, 100);
            t.set_group_count(3, 200);
        }
        wr(b + 0x04, 1); // IER EOAIE
        wr(b + 0x08, 1); // ICR: drop stale EOAF
        wr(b + 0x30, 0x5); // IOGCSR: enable groups 1 and 3 (silicon law)
        wr(b + 0x00, 0x3); // CR TSCE|START
        assert_ne!(rd(b + 0x0C) & 1, 0, "F0 TSC EOAF set at completion");
        assert_eq!(rd(b + 0x34), 100, "F0 TSC IOG1CR = injected count 100");
        assert_eq!(rd(b + 0x3C), 200, "F0 TSC IOG3CR = injected count 200");
        assert_eq!(rd(b + 0x00) & (1 << 1), 0, "F0 TSC START self-cleared");
        assert!(sys.p.nvic.borrow().irq_pending(8),
            "F0 TSC EOAIE pends IRQ8 (SVD TSC vector)");
        sys.p.nvic.borrow_mut().clear_pending(8);
        wr(b + 0x08, 1); // ICR clears EOAF
        assert_eq!(rd(b + 0x0C) & 1, 0, "F0 TSC EOAF cleared by ICR");
    }

    // CRS sync datapath through the F0 map: CEN + sync_event locks
    // SYNCOKF/ESYNCF + FECAP=CFGR reload, ICR clears.
    #[test]
    fn f0prove3_crs_through_f0x2_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32f0x2.svd"));
        let b = 0x4000_6C00u32;
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        assert_eq!(rd(b + 0x04), 0x2022_BB7F, "F0 CRS CFGR reset (SVD)");
        wr(b + 0x04, 0x2022_BB7F); // CFGR (reload 0xBB7F)
        wr(b + 0x00, (1 << 5) | (1 << 0)); // CR CEN|SYNCOKIE
        {
            let slot = sys.p.peripherals.iter().find(|s| s.start == b).unwrap();
            let mut bd = slot.peripheral.borrow_mut();
            bd.as_any_mut().downcast_mut::<crs::Crs>().unwrap().sync_event(&sys);
        }
        let isr = rd(b + 0x08);
        assert_ne!(isr & 1, 0, "F0 CRS SYNCOKF latched on sync");
        assert_ne!(isr & (1 << 3), 0, "F0 CRS ESYNCF latched on sync");
        assert_eq!((isr >> 16) & 0xFFFF, 0xBB7F, "F0 CRS FECAP = CFGR reload");
        wr(b + 0x0C, 1); // ICR SYNCOKC
        assert_eq!(rd(b + 0x08) & 1, 0, "F0 CRS SYNCOKF cleared by ICR");
    }

    // G071 peripherals through its own map: LPTIM1 counter (CMPM/ARRM
    // + IRQ), UCPD1 CFG1/CR/TX stores + SR/ICR, VREFBUF CSR/CCR,
    // DMAMUX1 C1CR/RG1CR request-select stores.
    #[test]
    fn f0prove3_g071_lptim_ucpd_vrefbuf_dmamux_through_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32g071.svd"));
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        // LPTIM1 @0x40007C00: ARR=9/CMP=5 advance, CMPM+ARRM, IRQ13.
        let lt = 0x4000_7C00u32;
        wr(lt + 0x18, 9); // ARR
        wr(lt + 0x14, 5); // CMP
        wr(lt + 0x08, 0x3); // IER CMPM|ARRM
        wr(lt + 0x04, 0x18); // ICR drop CMPOK|ARROK
        wr(lt + 0x10, 0x5); // CR ENABLE|CNTSTRT
        let count_base = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
        crate::system::INSTRUCTION_COUNT.fetch_add(7, Ordering::Relaxed);
        tick_slot(&sys, lt, "G071 LPTIM1");
        let cnt1 = rd(lt + 0x1C);
        let isr1 = rd(lt + 0x00);
        let pend1 = sys.p.nvic.borrow().irq_pending(17);
        sys.p.nvic.borrow_mut().clear_pending(17);
        crate::system::INSTRUCTION_COUNT.fetch_add(3, Ordering::Relaxed);
        tick_slot(&sys, lt, "G071 LPTIM1");
        let cnt2 = rd(lt + 0x1C);
        let isr2 = rd(lt + 0x00);
        let pend2 = sys.p.nvic.borrow().irq_pending(17);
        crate::system::INSTRUCTION_COUNT.store(count_base, Ordering::Relaxed);
        sys.p.nvic.borrow_mut().clear_pending(17);
        assert_eq!(cnt1, 7, "G071 LPTIM1 CNT advanced 7");
        assert_ne!(isr1 & 1, 0, "G071 LPTIM1 CMPM at CNT==CMP");
        assert_eq!(isr1 & 2, 0, "G071 LPTIM1 ARRM clear before wrap");
        assert!(pend1, "G071 LPTIM1 CMPM pends IRQ17 (CMSIS TIM6_DAC_LPTIM1)");
        assert_eq!(cnt2, 0, "G071 LPTIM1 CNT wrapped to 0");
        assert_ne!(isr2 & 2, 0, "G071 LPTIM1 ARRM at wrap");
        assert!(pend2, "G071 LPTIM1 ARRM pends IRQ17");
        // UCPD1 @0x4000A000: CFG1/CR/TX_PAYSZ/TXDR stores, SR note+ICR.
        let uc = 0x4000_A000u32;
        assert_eq!(rd(uc), 0, "G071 UCPD1 CFG1 reset 0");
        wr(uc, 0x8000_0001); // CFG1 UCPDEN|HBITCLKDIV=1
        assert_eq!(rd(uc), 0x8000_0001, "G071 UCPD1 CFG1 store");
        wr(uc + 0x0C, (3 << 10) | (1 << 5)); // CR CCENABLE=3|PHYRXEN
        assert_eq!(rd(uc + 0x0C), (3 << 10) | (1 << 5), "G071 UCPD1 CR store");
        wr(uc + 0x20, 4); // TX_PAYSZ
        wr(uc + 0x24, 0xA5); // TXDR
        assert_eq!(rd(uc + 0x20), 4, "G071 UCPD1 TX_PAYSZ store");
        assert_eq!(rd(uc + 0x24), 0xA5, "G071 UCPD1 TXDR store");
        {
            let slot = sys.p.peripherals.iter().find(|s| s.start == uc).unwrap();
            let mut bd = slot.peripheral.borrow_mut();
            bd.as_any_mut().downcast_mut::<ucpd::Ucpd>().unwrap().note_sr(1 << 2);
        }
        assert_ne!(rd(uc + 0x14) & (1 << 2), 0, "G071 UCPD1 SR flag latched");
        wr(uc + 0x18, 1 << 2); // ICR w1c
        assert_eq!(rd(uc + 0x14) & (1 << 2), 0, "G071 UCPD1 SR cleared by ICR");
        // VREFBUF @0x40010030 slot instance (SVD-claimed; slot-direct
        // precedent from the G4 proof pin — the bus now routes +0x30
        // to this slot ahead of the SYSCFG window, seatfix2 pin):
        // CSR reset HIZ=0x2, ENVR|VRS store, CCR TRIM mask.
        {
            let vb_slot = sys.p.peripherals.iter().find(|s| s.start == 0x4001_0030)
                .expect("G071 VREFBUF slot must claim at 0x40010030");
            let mut b = vb_slot.peripheral.borrow_mut();
            let v = b.as_any_mut().downcast_mut::<vrefbuf::Vrefbuf>()
                .unwrap_or_else(|| panic!("G071 VREFBUF slot is a Vrefbuf"));
            assert_eq!(v.read(&sys, 0x00), 0x2, "G071 VREFBUF CSR reset HIZ=1 (0x2)");
            v.write(&sys, 0x00, 1 | (2 << 4)); // ENVR + VRS=2
            v.write(&sys, 0x04, 0x2A); // CCR TRIM
            assert_eq!(v.read(&sys, 0x00), 1 | (2 << 4), "G071 VREFBUF CSR store");
            assert_eq!(v.read(&sys, 0x04), 0x2A, "G071 VREFBUF CCR TRIM store");
        }
        // DMAMUX @0x40020800: C1CR request select + RG1CR generator.
        let dm = 0x4002_0800u32;
        let c1cr = 42 | (1 << 16) | (7 << 19) | (2 << 24);
        wr(dm + 0x04, c1cr);
        assert_eq!(rd(dm + 0x04), c1cr, "G071 DMAMUX C1CR request-select store");
        let rg1cr = 3 | (1 << 16); // SIG_ID=3 | SE (both within the model mask)
        wr(dm + 0x100, rg1cr);
        assert_eq!(rd(dm + 0x100), rg1cr, "G071 DMAMUX RG1CR store");
    }

    // WB0 PKA (MODEXP 5^117 mod 23 = 17 through the RAM window at the
    // WB09/WB05 seats) + DMAMUX request-select stores.
    #[test]
    fn f0prove3_wb0_pka_dmamux_through_maps() {
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32wb09.svd"), "WB09"),
            (include_str!("../../../site/vendor/stm32wb05.svd"), "WB05"),
        ] {
            let sys = sys_of(svd);
            let pk = 0x4830_0000u32;
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            let ram = |w: u32| pk + 0x400 + 4 * w;
            wr(ram(0), 32); // W_EXP_BITS
            wr(ram(1), 32); // W_OP_BITS
            wr(ram(401), 5); // base A
            wr(ram(500), 117); // exponent
            wr(ram(599), 23); // modulus
            wr(pk, 1 | (1 << 1)); // CR EN|START, MODE=0 (MODULAR_EXP)
            assert_ne!(rd(pk + 0x04) & (1 << 17), 0, "{what} PKA PROCENDF after MODEXP");
            assert_eq!(rd(pk + 0x04) & (1 << 16), 0, "{what} PKA BUSY clear (synchronous)");
            assert_eq!(rd(ram(201)), 17, "{what} PKA 5^117 mod 23 = 17");
            wr(pk + 0x08, 1 << 17); // CLRFR PROCENDFC
            assert_eq!(rd(pk + 0x04) & (1 << 17), 0, "{what} PKA CLRFR clears PROCENDF");
            // PROCENDIE phase: completion pends the WB0 SVD vector 13
            // (not the WB55-seat default 29).
            sys.p.nvic.borrow_mut().clear_pending(13);
            sys.p.nvic.borrow_mut().clear_pending(29);
            wr(pk, 1 | (1 << 1) | (1 << 17)); // CR EN|START|PROCENDIE
            assert!(sys.p.nvic.borrow().irq_pending(13),
                "{what} PKA PROCENDIE pends IRQ13 (WB0 SVD vector)");
            assert!(!sys.p.nvic.borrow().irq_pending(29),
                "{what} PKA must not pend the WB55 seat 29 on WB0 maps");
            sys.p.nvic.borrow_mut().clear_pending(13);
            // DMAMUX @0x48800000: C0CR/C1CR DMAREQ_ID stores (5-bit field).
            let dm = 0x4880_0000u32;
            wr(dm, 5);
            assert_eq!(rd(dm) & 0x1F, 5, "{what} DMAMUX C0CR request id store");
            wr(dm + 0x04, 17);
            assert_eq!(rd(dm + 0x04) & 0x1F, 17, "{what} DMAMUX C1CR request id store");
        }
    }

    // SAI audio capture through the G4/L4 seats: DR write lands in
    // the host audio capture with SR latch + SVD IRQ pend.
    #[test]
    fn f0prove3_sai_capture_through_g4_l4_maps() {
        for (svd, what, irq) in [
            (include_str!("../../../site/vendor/stm32g491.svd"), "G491", 76i32),
            (include_str!("../../../site/vendor/stm32g431.svd"), "G431", 76),
            (include_str!("../../../site/vendor/stm32l432.svd"), "L432", 74),
        ] {
            let sys = sys_of(svd);
            let _ = crate::system::audio_take_capture(); // drain global queue
            let b = 0x4001_5400u32; // SAI/SAI1
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            wr(b + 0x14, 1); // IM OVRUDRIE
            wr(b + 0x20, 0xBEEF); // DR block A
            let sr = rd(b + 0x18);
            let pend = sys.p.nvic.borrow().irq_pending(irq);
            let captured = crate::system::audio_take_capture();
            sys.p.nvic.borrow_mut().clear_pending(irq);
            assert_eq!(sr, 0x13, "{what} SAI SR=0x13 after DR write");
            assert!(pend, "{what} SAI DR write pends IRQ{irq} (SVD vector)");
            assert_eq!(captured, vec![0xBEEFu16], "{what} SAI sample reaches host audio capture");
        }
    }

    // SDIO/SDMMC on L432: bound card, CMD24 write stages FIFO words
    // into the image, CMD17 read returns them (DATAEND window).
    #[test]
    fn f0prove3_sdio_roundtrip_through_l432_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32l432.svd"));
        let b = 0x4001_2800u32; // SDMMC
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        {
            let slot = sys.p.peripherals.iter().find(|s| s.start == b)
                .expect("L432 SDMMC slot must claim at 0x40012800");
            let mut bd = slot.peripheral.borrow_mut();
            bd.as_any_mut().downcast_mut::<sdio::Sdio>().unwrap().bind_card(4);
        }
        let cmd = |sys: &crate::system::System, idx: u32, arg: u32| {
            wr(b + 0x08, arg);
            wr(b + 0x0C, 0x40 | idx);
        };
        cmd(&sys, 0, 0);
        cmd(&sys, 2, 0);
        cmd(&sys, 3, 0);
        cmd(&sys, 7, 0x01D0_0000);
        wr(b + 0x24, 0xFFFFF); // DTIMER
        wr(b + 0x28, 512); // DLEN
        wr(b + 0x2C, 0); // DCTRL
        cmd(&sys, 24, 2);
        for w in [0x1111_1111u32, 0x2222_2222, 0x3333_3333, 0x4444_4444] {
            wr(b + 0x80, w); // FIFO
        }
        crate::system::INSTRUCTION_COUNT.fetch_add(20000, Ordering::Relaxed);
        tick_slot(&sys, b, "L432 SDMMC");
        assert_ne!(rd(b + 0x34) & (1 << 8), 0, "L432 SDMMC DATAEND after CMD24 write");
        cmd(&sys, 17, 2);
        crate::system::INSTRUCTION_COUNT.fetch_add(20000, Ordering::Relaxed);
        tick_slot(&sys, b, "L432 SDMMC");
        assert_ne!(rd(b + 0x34) & (1 << 8), 0, "L432 SDMMC DATAEND after CMD17 read");
        assert_eq!(rd(b + 0x80), 0x1111_1111, "L432 SDMMC FIFO word0 round-trip");
        assert_eq!(rd(b + 0x80), 0x2222_2222, "L432 SDMMC FIFO word1 round-trip");
        assert_eq!(rd(b + 0x80), 0x3333_3333, "L432 SDMMC FIFO word2 round-trip");
        assert_eq!(rd(b + 0x80), 0x4444_4444, "L432 SDMMC FIFO word3 round-trip");
    }

    // USB F1-style device (UsbWb) on the F0 maps: EP0 SETUP lands at
    // the silicon PMA window (+0x400), then a guest-shaped IN stage
    // stages descriptor bytes and take_in delivers them with CTR_TX.
    #[test]
    fn f0prove3_usb_setup_in_through_f0_maps() {
        fn r16(u: &mut usb_wb::UsbWb, sys: &crate::system::System, off: u32) -> u16 {
            let w = u.read(sys, off & !3);
            ((w >> ((off & 2) * 8)) & 0xFFFF) as u16
        }
        fn w16(u: &mut usb_wb::UsbWb, sys: &crate::system::System, off: u32, v: u16) {
            let shift = (off & 2) * 8;
            let word = u.read(sys, off & !3);
            u.write(sys, off & !3, (word & !(0xFFFFu32 << shift)) | ((v as u32) << shift));
        }
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32f0x2.svd"), "F042/F072"),
            (include_str!("../../../site/vendor/stm32f0x0.svd"), "F030"),
        ] {
            let sys = sys_of(svd);
            let usb = 0x4000_5C00u32;
            let slot = sys.p.peripherals.iter().find(|s| s.start == usb)
                .unwrap_or_else(|| panic!("{what} USB slot must claim at {usb:#x}"));
            let mut bd = slot.peripheral.borrow_mut();
            let u = bd.as_any_mut().downcast_mut::<usb_wb::UsbWb>()
                .unwrap_or_else(|| panic!("{what} USB slot is a UsbWb"));
            assert_eq!(u.pma_off(), 0x400,
                "{what} USB PMA window at +0x400 (separate 0x40006000 block)");
            let pma = u.pma_off();
            w16(u, &sys, 0x50, 0); // BTABLE=0
            w16(u, &sys, pma + 0x00, (0x80 >> 1) << 1); // EP0 TX addr 0x80
            w16(u, &sys, pma + 0x04, (0x40 >> 1) << 1); // EP0 RX addr 0x40
            w16(u, &sys, pma + 0x06, 0); // COUNT0_TX=0
            let cur = r16(u, &sys, 0x00);
            w16(u, &sys, 0x00, (cur & !(3 << 9) & !(3 << 4) & !(3 << 12)) | (1 << 9));
            w16(u, &sys, 0x40, 1 << 15); // CNTR CTRM
            u.inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00]);
            let e0 = r16(u, &sys, 0x00);
            assert_ne!(e0 & (1 << 15), 0, "{what} USB EPR0 CTR_RX after SETUP");
            assert_ne!(e0 & (1 << 11), 0, "{what} USB EPR0 SETUP after SETUP");
            assert_eq!(r16(u, &sys, pma + 0x40), 0x0680,
                "{what} USB SETUP bytes land in PMA at +0x400");
            assert_ne!(r16(u, &sys, 0x44) & (1 << 15), 0, "{what} USB ISTR CTR set");
            // IN stage: descriptor bytes [0x12,0x01,0x00,0x02] at PMA+0x80.
            w16(u, &sys, pma + 0x80, 0x0112);
            w16(u, &sys, pma + 0x82, 0x0200);
            w16(u, &sys, pma + 0x02, 4); // COUNT0_TX=4
            let cur = r16(u, &sys, 0x00);
            w16(u, &sys, 0x00, (cur & !(3 << 4)) | (1 << 4)); // STAT_TX -> VALID
            assert_eq!(u.in_status(0), 1, "{what} USB EP0 IN ready at VALID");
            let blob = u.take_in(&sys, 0);
            assert_eq!(blob, vec![0x12u8, 0x01, 0x00, 0x02],
                "{what} USB EP0 IN delivers staged descriptor bytes");
            assert_ne!(r16(u, &sys, 0x00) & (1 << 7), 0, "{what} USB EPR0 CTR_TX on take");
        }
    }

    // COMP F0 (SYSCFG_COMP packed COMP_CSR @+0x1C): DAC-vs-pin real
    // compares at silicon offsets — COMP1 plus=PA1 vs minus=DAC_OUT1,
    // COMP1 plus=DAC_OUT1 (SW1) vs minus=PA0, COMP2 plus=PA3 vs
    // minus=PA2. OUT bits @14 (COMP1) / @30 (COMP2).
    #[test]
    fn f0prove3_comp_through_f0x2_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32f0x2.svd"));
        let dac = 0x4000_7400u32;
        let csr_word = 0x4001_0000u32 + 0x1C; // SYSCFG_COMP COMP_CSR
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        wr(dac, 1); // DAC CR EN1, TEN=0
        wr(dac + 0x08, 0x800); // DHR12R1 -> DOR1 = 0x800
        // COMP1: EN, SW1=0 (plus PA1), INSEL=4 (minus DAC_OUT1).
        wr(csr_word, 1 | (4 << 4));
        assert_eq!(rd(csr_word) & (1 << 14), 0, "F0 COMP1 PA1 low vs DAC 0x800: OUT=0");
        sys.p.gpio.borrow_mut().set_input_pin(0, 1, true); // PA1 high
        assert_ne!(rd(csr_word) & (1 << 14), 0, "F0 COMP1 PA1 high vs DAC 0x800: OUT=1");
        // COMP1: SW1=1 (plus DAC_OUT1), INSEL=6 (minus PA0).
        wr(csr_word, 1 | (1 << 1) | (6 << 4));
        assert_ne!(rd(csr_word) & (1 << 14), 0, "F0 COMP1 DAC 0x800 > PA0 low: OUT=1");
        sys.p.gpio.borrow_mut().set_input_pin(0, 0, true); // PA0 high
        assert_eq!(rd(csr_word) & (1 << 14), 0, "F0 COMP1 DAC 0x800 < PA0 high: OUT=0");
        sys.p.gpio.borrow_mut().set_input_pin(0, 0, false);
        // COMP2: EN2, INSEL2=6 (minus PA2); plus fixed PA3.
        wr(csr_word, (1 << 16) | (6 << 20));
        assert_eq!(rd(csr_word) & (1 << 30), 0, "F0 COMP2 PA3 low vs PA2 low: OUT=0");
        sys.p.gpio.borrow_mut().set_input_pin(0, 3, true); // PA3 high
        assert_ne!(rd(csr_word) & (1 << 30), 0, "F0 COMP2 PA3 high vs PA2 low: OUT=1");
    }

    // COMP G0 (COMP1_CSR/COMP2_CSR @0x40010200): DAC-vs-pin compares
    // at G0 field offsets (INMSEL@4 w4, INPSEL@8 w2): COMP1
    // PA1 vs DAC_OUT1, COMP2 PA3 vs DAC_OUT1.
    #[test]
    fn f0prove3_comp_through_g071_map() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32g071.svd"));
        let dac = 0x4000_7400u32;
        let comp = 0x4001_0200u32;
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        wr(dac, 1); // DAC CR EN1, TEN=0
        wr(dac + 0x08, 0x800); // DOR1 = 0x800
        // COMP1: EN | INMSEL=4 (DAC_OUT1) | INPSEL=2 (PA1).
        wr(comp, 1 | (4 << 4) | (2 << 8));
        assert_eq!(rd(comp) >> 30, 0, "G071 COMP1 PA1 low vs DAC 0x800: VALUE=0");
        sys.p.gpio.borrow_mut().set_input_pin(0, 1, true); // PA1 high
        assert_eq!(rd(comp) >> 30, 1, "G071 COMP1 PA1 high vs DAC 0x800: VALUE=1");
        sys.p.gpio.borrow_mut().set_input_pin(0, 1, false);
        // COMP2_CSR @+0x04: EN | INMSEL=4 (DAC_OUT1) | INPSEL=2 (PA3).
        wr(comp + 0x04, 1 | (4 << 4) | (2 << 8));
        assert_eq!(rd(comp + 0x04) >> 30, 0, "G071 COMP2 PA3 low vs DAC 0x800: VALUE=0");
        sys.p.gpio.borrow_mut().set_input_pin(0, 3, true); // PA3 high
        assert_eq!(rd(comp + 0x04) >> 30, 1, "G071 COMP2 PA3 high vs DAC 0x800: VALUE=1");
    }

    // ── seatfix2: §209 reported defects (2)+(3) ────────────────────
    fn seatfix2_sys_of(svd: &'static str) -> std::rc::Rc<crate::system::System> {
        let p = Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        crate::system::test_system_with_peripherals(p)
    }

    // (2) dma2d_job_done() host fn: stage an R2M job through each
    // map's own DMA2D base, then complete it via the HOST fn (not the
    // slot). Pre-fix the host fn matched only slot.start ==
    // 0x4002B000, so N657 (0x48021000) and H743 (0x52001000) never
    // latched TCIF; F429 (0x4002B000, CMSIS IRQ56) is the regression arm.
    #[test]
    fn seatfix2_dma2d_job_done_host_fn_through_maps() {
        for (svd, what, b, irq) in [
            (include_str!("../../../site/vendor/stm32n657.svd"), "N657", 0x4802_1000u32, 60),
            (include_str!("../../../site/vendor/stm32f429.svd"), "F429", 0x4002_B000, 56),
            (include_str!("../../../site/vendor/stm32h743.svd"), "H743", 0x5200_1000, 90),
        ] {
            let sys = seatfix2_sys_of(svd);
            let _ = dma2d::take_job(); // drain any stale global job
            sys.p.write(&sys, b + 0x3C, 4, 0x2000_1000); // OMAR
            sys.p.write(&sys, b + 0x44, 4, (32 << 16) | 16); // NLR 32x16
            sys.p.write(&sys, b + 0x34, 4, 0); // OPFCCR ARGB8888 out
            sys.p.write(&sys, b + 0x38, 4, 0xFFFF_0000); // OCOLR red
            sys.p.write(&sys, b, 4, (3 << 16) | (1 << 9) | 1); // R2M + TCIE + START
            let job = dma2d::take_job()
                .unwrap_or_else(|| panic!("{what} DMA2D job staged"));
            assert_eq!(&job[0..3], &[3, 32, 16], "{what} DMA2D job mode/geometry");
            sys.p.dma2d_job_done(&sys); // host fn under test (JS driver path)
            assert_ne!(sys.p.read(&sys, b + 0x04, 4) & (1 << 1), 0,
                "{what} DMA2D TCIF latched via dma2d_job_done host fn");
            assert_eq!(sys.p.read(&sys, b, 4) & 1, 0,
                "{what} DMA2D START cleared at completion");
            assert!(sys.p.nvic.borrow().irq_pending(irq),
                "{what} DMA2D TCIE pends IRQ{irq} via host fn");
            sys.p.nvic.borrow_mut().clear_pending(irq);
        }
    }

    // (3) VREFBUF@0x40010030 through the full Peripherals bus on
    // L552/G474/G071 (SYSCFG @0x40010000, window +0x100): pre-fix the
    // SYSCFG dispatch window shadowed the separate VREFBUF slot and
    // served its masked internal regs (CSR store read 0x9, not the
    // slot's verbatim 0x21). Post-fix the slot model serves the bus;
    // SYSCFG's own regs (+0x08 EXTICR1) stay window-served, and F303's
    // SYSCFG_COMP_OPAMP window (+0x30 = COMP6_CSR, no VREFBUF slot)
    // is unchanged.
    #[test]
    fn seatfix2_vrefbuf_through_bus_not_syscfg_window() {
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32l552.svd"), "L552"),
            (include_str!("../../../site/vendor/stm32g474.svd"), "G474"),
            (include_str!("../../../site/vendor/stm32g071.svd"), "G071"),
        ] {
            let sys = seatfix2_sys_of(svd);
            let vb = 0x4001_0030u32;
            assert_eq!(sys.p.syscfg_base, 0x4001_0000,
                "{what} SYSCFG dispatch window at the SVD base");
            assert!(sys.p.peripherals.iter().any(|s| s.start == vb),
                "{what} VREFBUF slot claimed at +0x30");
            assert_eq!(sys.p.read(&sys, vb, 4), 0x2,
                "{what} VREFBUF CSR reset HIZ via bus");
            sys.p.write(&sys, vb, 4, 1 | (2 << 4)); // ENVR + VRS=2 (slot store law)
            sys.p.write(&sys, vb + 0x04, 4, 0x2A); // CCR TRIM
            assert_eq!(sys.p.read(&sys, vb, 4), 1 | (2 << 4),
                "{what} VREFBUF CSR store via bus (slot model, not SYSCFG shadow)");
            assert_eq!(sys.p.read(&sys, vb + 0x04, 4), 0x2A,
                "{what} VREFBUF CCR TRIM via bus");
            sys.p.write(&sys, 0x4001_0008, 4, 0x3210); // SYSCFG EXTICR1
            assert_eq!(sys.p.read(&sys, 0x4001_0008, 4), 0x3210,
                "{what} SYSCFG EXTICR1 still window-served");
        }
        // F303 non-regression: no VREFBUF slot at +0x30; COMP6_CSR
        // there is SYSCFG_COMP_OPAMP window territory (f3_layout).
        let sys = seatfix2_sys_of(include_str!("../../../site/vendor/stm32f303.svd"));
        assert!(!sys.p.peripherals.iter().any(|s| s.start == 0x4001_0030),
            "F303 has no VREFBUF slot at +0x30");
        sys.p.write(&sys, 0x4001_0030, 4, 1 | (2 << 16)); // COMP6 EN|HYST=2
        assert_eq!(sys.p.read(&sys, 0x4001_0030, 4), 1 | (2 << 16),
            "F303 COMP6_CSR still SYSCFG-window-served at +0x30");
    }
}

// ── FMC/FSMC full-span data-window routing (this lane) ───────────
// Span law: F4/F7/G4/L4/F3 claim ONE full-span slot
// (0x60000000..0xA0001000, regs at +0x40000000) from the SVD-loop arm
// (base >= 0x60000000). H7/U5/H5/L5/N6 seat the FMC register window
// BELOW 0x60000000 (regs_at_zero): the SVD slot covers only the
// register page, so data-window segment slots (NOR banks 1-4
// @0x60000000..0x9FFFFFFF, SDRAM1/2 @0xC0000000/0xD0000000) must route
// to the SAME controller instance (shared core) — NAND binding, taps
// and ECC state are per-instance, a second Fsmc would split-brain
// them (the pre-fix fallback did exactly that).
#[cfg(test)]
mod fmcspan_tests {
    use super::*;

    fn sys_of(svd: &'static str) -> std::rc::Rc<crate::system::System> {
        let p = Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        crate::system::test_system_with_peripherals(p)
    }

    #[test]
    fn fmcspan_data_window_through_regs_at_zero_maps() {
        for (svd, what, regs) in [
            (include_str!("../../../site/vendor/stm32h743.svd"), "H743", 0x5200_4000u32),
            (include_str!("../../../site/vendor/stm32u585.svd"), "U585", 0x420D_0400),
            (include_str!("../../../site/vendor/stm32u575.svd"), "U575", 0x420D_0400),
            (include_str!("../../../site/vendor/stm32h563.svd"), "H563", 0x4700_0400),
            (include_str!("../../../site/vendor/stm32h573.svd"), "H573", 0x4700_0400),
            (include_str!("../../../site/vendor/stm32l552.svd"), "L552", 0x4402_0000),
            (include_str!("../../../site/vendor/stm32l562.svd"), "L562", 0x4402_0000),
            (include_str!("../../../site/vendor/stm32n657.svd"), "N657", 0x4802_4000),
        ] {
            let sys = sys_of(svd);
            // Register window at the SVD seat (unchanged law).
            sys.p.write(&sys, regs, 4, 0x1011); // BCR1
            assert_eq!(sys.p.read(&sys, regs, 4), 0x1011, "{what} BCR1 readback");
            // NAND bank 0 (silicon bank1 @0x60000000) through the bus.
            sys.p.fsmc_bind_nand(0, 4096);
            sys.p.write(&sys, 0x6000_0000, 4, 0x00FF_00FF);
            assert_eq!(sys.p.read(&sys, 0x6000_0000, 4), 0x00FF_00FF,
                "{what} NAND bank0 program via data window");
            sys.p.write(&sys, 0x6000_0000, 4, 0xFFFF_FFFF);
            assert_eq!(sys.p.read(&sys, 0x6000_0000, 4), 0x00FF_00FF,
                "{what} NAND program clears bits only");
            // ECC shared-instance proof: PCR2 via the register window,
            // page writes via the data window (bank index 1 @0x70000000),
            // ECCR2 read back via the register window.
            sys.p.write(&sys, regs + 0x60, 4, 1 << 6); // PCR2 ECCEN
            for w in [0x1111u32, 0x2222] {
                sys.p.write(&sys, 0x7000_0000, 4, w);
            }
            assert_ne!(sys.p.read(&sys, regs + 0x74, 4) & 0xFF_FFFF, 0,
                "{what} ECCR2 folds data-window writes");
        }
    }

    #[test]
    fn fmcspan_f7_full_span_regression() {
        // F7 FMC @0xA0000000 takes the legacy full-span slot
        // (base >= 0x60000000): the data window already routes —
        // this pin guards that law against the regs_at_zero change
        // and earns each F7 chip's own cell (siblings don't transfer).
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32f767.svd"), "F767"),
            (include_str!("../../../site/vendor/stm32f756.svd"), "F756"),
            (include_str!("../../../site/vendor/stm32f765.svd"), "F765"),
            (include_str!("../../../site/vendor/stm32f769.svd"), "F769"),
        ] {
            let sys = sys_of(svd);
            sys.p.write(&sys, 0xA000_0000, 4, 0x1011); // BCR1
            assert_eq!(sys.p.read(&sys, 0xA000_0000, 4), 0x1011, "{what} BCR1 readback");
            sys.p.fsmc_bind_nand(0, 4096);
            sys.p.write(&sys, 0x6000_0000, 4, 0x0BAD_F00D);
            assert_eq!(sys.p.read(&sys, 0x6000_0000, 4), 0x0BAD_F00D,
                "{what} NAND via data window");
        }
    }

    #[test]
    fn fmcspan_h563_sdram_window() {
        // H5 SDRAM bank1 @0xC0000000 (bank index 4): plain-RAM
        // backing, full-overwrite semantics (not NOR clear-only).
        // Bank index 5 @0xD0000000 unbound stays inert-0.
        let sys = sys_of(include_str!("../../../site/vendor/stm32h563.svd"));
        sys.p.fsmc_bind_nand(4, 4096);
        sys.p.write(&sys, 0xC000_0000, 4, 0xDEAD_BEEF);
        assert_eq!(sys.p.read(&sys, 0xC000_0000, 4), 0xDEAD_BEEF, "H563 SDRAM1 store");
        sys.p.write(&sys, 0xC000_0000, 4, 0xFFFF_FFFF);
        assert_eq!(sys.p.read(&sys, 0xC000_0000, 4), 0xFFFF_FFFF,
            "H563 SDRAM1 plain overwrite");
        sys.p.write(&sys, 0xD000_0000, 4, 0x1234_5678);
        assert_eq!(sys.p.read(&sys, 0xD000_0000, 4), 0, "H563 SDRAM2 unbound inert-0");
    }
}

#[cfg(test)]
mod wb0prove_tests {
    use super::*;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    const WB09: &str = include_str!("../../../site/vendor/stm32wb09.svd");
    const WB05: &str = include_str!("../../../site/vendor/stm32wb05.svd");

    // WB0 GPIO functional proof through each chip's own SVD map
    // (2026-12-15, .pw-scratch/wb0prove/): SVD seats GPIOA
    // @0x48000000 / GPIOB @0x48100000 (MODER@0x00 OTYPER@0x04
    // OSPEEDR@0x08 PUPDR@0x0C IDR@0x10 ODR@0x14 BSRR@0x18 AFRL@0x20
    // AFRH@0x24 BRR@0x28, both SVDs). Extends the wave-2 readback pin
    // (f0_g071_wb0_gpio_watchdog_through_maps) with config-register
    // readbacks, ODR-direct writes, both BSRR halves, and IDR
    // output/pull resolution on WB0-only maps. GPIOA/B port-IRQ
    // pend (IRQ15/16) is not exercised — disclosed residual.
    #[test]
    fn wb0_gpio_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [(WB09, "WB09"), (WB05, "WB05")] {
            let p = from_svd_file(svd);
            let a = 0x4800_0000u32; // GPIOA
            let b = 0x4810_0000u32; // GPIOB
            p.write(&sys, a, 4, 0x4); // MODER PA1 = output
            assert_eq!(p.read(&sys, a, 4) & 0xC, 0x4,
                "{what} GPIOA MODER PA1 output");
            p.write(&sys, a + 0x04, 4, 1 << 1); // OTYPER PA1 open-drain
            assert_eq!(p.read(&sys, a + 0x04, 4) & 0x2, 0x2,
                "{what} GPIOA OTYPER PA1");
            p.write(&sys, a + 0x08, 4, 0b11 << 2); // OSPEEDR PA1 high
            assert_eq!(p.read(&sys, a + 0x08, 4) & 0xC, 0xC,
                "{what} GPIOA OSPEEDR PA1");
            p.write(&sys, a + 0x0C, 4, (0b10 << 2) | (0b01 << 4)); // PUPDR PA1 pull-down, PA2 pull-up
            assert_eq!(p.read(&sys, a + 0x0C, 4) & 0x3C, 0x18,
                "{what} GPIOA PUPDR PA1/PA2");
            p.write(&sys, a + 0x20, 4, 0xA0); // AFRL PA1 = AF10
            assert_eq!(p.read(&sys, a + 0x20, 4) & 0xF0, 0xA0,
                "{what} GPIOA AFRL PA1");
            p.write(&sys, a + 0x14, 4, 0x2); // ODR direct: PA1 set
            assert_eq!(p.read(&sys, a + 0x14, 4) & 0x2, 0x2,
                "{what} GPIOA ODR direct write");
            p.write(&sys, a + 0x18, 4, 1 << 2); // BSRR set PA2
            assert_eq!(p.read(&sys, a + 0x14, 4) & 0x6, 0x6,
                "{what} GPIOA BSRR set half");
            p.write(&sys, a + 0x18, 4, 1 << (16 + 2)); // BSRR reset half PA2
            assert_eq!(p.read(&sys, a + 0x14, 4) & 0x4, 0,
                "{what} GPIOA BSRR reset half");
            // IDR: output PA1 reads its driven level; undriven
            // input PA2 resolves its pull-up (silicon laws).
            assert_eq!(p.read(&sys, a + 0x10, 4) & 0x2, 0x2,
                "{what} GPIOA IDR output pin level");
            assert_eq!(p.read(&sys, a + 0x10, 4) & 0x4, 0x4,
                "{what} GPIOA IDR pull-up input level");
            p.write(&sys, a + 0x28, 4, 1 << 1); // BRR PA1 clear
            assert_eq!(p.read(&sys, a + 0x14, 4) & 0x2, 0,
                "{what} GPIOA BRR clears ODR PA1");
            assert_eq!(p.read(&sys, a + 0x10, 4) & 0x2, 0,
                "{what} GPIOA IDR follows BRR clear");
            // GPIOB: second port claims + BSRR/BRR settle.
            p.write(&sys, b, 4, 0b01 << 10); // MODER PB5 = output
            assert_eq!(p.read(&sys, b, 4) & 0xC00, 0x400,
                "{what} GPIOB MODER PB5 output");
            p.write(&sys, b + 0x18, 4, 1 << 5); // BSRR set PB5
            assert_eq!(p.read(&sys, b + 0x14, 4) & 0x20, 0x20,
                "{what} GPIOB BSRR set PB5");
            p.write(&sys, b + 0x28, 4, 1 << 5); // BRR clear PB5
            assert_eq!(p.read(&sys, b + 0x14, 4) & 0x20, 0,
                "{what} GPIOB BRR clears PB5");
            p.write(&sys, b + 0x24, 4, 0x7 << 20); // AFRH PB13 = AF7
            assert_eq!(p.read(&sys, b + 0x24, 4) & (0xF << 20), 0x7 << 20,
                "{what} GPIOB AFRH PB13");
        }
    }

    // WB0 IWDG functional proof through each map: KR=0x5555 unlock
    // gating (silicon law in iwdg.rs), PR/RLR readbacks at the SVD
    // seats (KR@0x00 PR@0x04 RLR@0x08 SR@0x0C @0x40003000), and the
    // SR PVU|RVU update flags. WINR@0x10 has no model arm (documented
    // store in iwdg.rs, as on every chip whose watchdog subpart
    // stands proven) and is not asserted. WWDG has no block in either
    // WB0 SVD (see census pin) — IWDG is the only watchdog silicon.
    #[test]
    fn wb0_iwdg_kr_gating_sr_through_maps() {
        let sys = crate::system::test_dummy_system();
        for (svd, what) in [(WB09, "WB09"), (WB05, "WB05")] {
            let p = from_svd_file(svd);
            let base = 0x4000_3000u32; // IWDG
            assert_eq!(p.read(&sys, base + 0x0C, 4) & 0x3, 0,
                "{what} IWDG SR reset");
            p.write(&sys, base + 0x04, 4, 5); // PR while locked
            assert_eq!(p.read(&sys, base + 0x04, 4) & 0x7, 0,
                "{what} IWDG PR write locked out before unlock");
            p.write(&sys, base + 0x08, 4, 0x2AB); // RLR while locked
            assert_eq!(p.read(&sys, base + 0x08, 4) & 0xFFF, 0xFFF,
                "{what} IWDG RLR write locked out before unlock");
            p.write(&sys, base, 4, 0x5555); // KR unlock
            p.write(&sys, base + 0x04, 4, 5); // PR
            assert_eq!(p.read(&sys, base + 0x04, 4) & 0x7, 5,
                "{what} IWDG PR readback after unlock");
            p.write(&sys, base + 0x08, 4, 0x2AB); // RLR
            assert_eq!(p.read(&sys, base + 0x08, 4) & 0xFFF, 0x2AB,
                "{what} IWDG RLR readback after unlock");
            assert_eq!(p.read(&sys, base + 0x0C, 4) & 0x3, 0x3,
                "{what} IWDG SR PVU|RVU after PR+RLR updates");
        }
    }

    // Census pin for the bundled-row judgment: the WB0 SVDs (27
    // peripherals each) carry GPIOA/GPIOB/IWDG but no EXTI, WWDG,
    // DFSDM or CRYP block and no COMP peripheral (ADC COMP_1..4 are
    // calibration registers; AES fields live inside TRNG/BLUE).
    // Textual zero-hits are exact for the zero-substring blocks;
    // the AES/EXTI slot-base asserts cover blocks whose names also
    // appear as field names elsewhere (TRNG AES fields).
    #[test]
    fn wb0_absent_subblocks_census() {
        for (svd, what) in [(WB09, "WB09"), (WB05, "WB05")] {
            for present in ["<name>GPIOA</name>", "<name>GPIOB</name>", "<name>IWDG</name>"] {
                assert!(svd.contains(present),
                    "{what} SVD census carries {present}");
            }
            for absent in ["EXTI", "DFSDM", "WWDG", "CRYP", "<name>COMP</name>"] {
                assert!(!svd.contains(absent),
                    "{what} SVD census has no {absent} block");
            }
            let p = from_svd_file(svd);
            for base in [0x5006_0000u32, 0x5800_1800, 0x5800_0800] {
                assert!(!p.peripherals.iter().any(|s| s.start == base),
                    "{what} no slot claimed at absent-block base {base:#x}");
            }
            assert!(p.peripherals.iter().any(|s| s.start == 0x4800_0000),
                "{what} GPIOA slot claimed");
            assert!(p.peripherals.iter().any(|s| s.start == 0x4810_0000),
                "{what} GPIOB slot claimed");
            assert!(p.peripherals.iter().any(|s| s.start == 0x4000_3000),
                "{what} IWDG slot claimed");
        }
    }
}

#[cfg(test)]
mod spi456dsi_wb0gpio_tests {
    use super::*;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn sys_of(svd: &'static str) -> std::rc::Rc<crate::system::System> {
        let p = from_svd_file(svd);
        crate::system::test_system_with_peripherals(p)
    }

    fn tick_slot(sys: &crate::system::System, base: u32, what: &str) {
        let slot = sys.p.peripherals.iter().find(|s| s.start == base)
            .unwrap_or_else(|| panic!("{what} slot must claim at {base:#x}"));
        slot.peripheral.borrow_mut().tick(sys);
    }

    // F405/F415 SPI4/5/6 (RM0090 Table 1: SPI4 0x40013400 IRQ84,
    // SPI5 0x40015000 IRQ85, SPI6 0x40015400 IRQ86) — ST SVDs omit
    // them; guarded explicit slots mirror the UART7/8 precedent.
    #[test]
    fn f405_f415_map_claims_spi456_slots() {
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32f405.svd"), "F405"),
            (include_str!("../../../site/vendor/stm32f415.svd"), "F415"),
        ] {
            let sys = sys_of(svd);
            for (base, nm, irq) in [
                (0x4001_3400u32, "SPI4", 84i32),
                (0x4001_5000u32, "SPI5", 85i32),
                (0x4001_5400u32, "SPI6", 86i32),
            ] {
                let slot = sys.p.peripherals.iter().find(|s| s.start == base)
                    .unwrap_or_else(|| panic!("{what} {nm} slot must claim at {base:#x}"));
                assert!(slot.peripheral.borrow_mut().as_any_mut()
                    .downcast_mut::<Spi>().is_some(),
                    "{what} {base:#x} must be a Spi instance");
                // CR1 store/readback through the explicit slot.
                sys.p.write(&sys, base, 4, (1 << 6) | (1 << 2) | (3 << 3)); // SPE|MSTR|BR=3
                assert_eq!(sys.p.read(&sys, base, 4), (1 << 6) | (1 << 2) | (3 << 3),
                    "{what} {nm} CR1 readback");
                // TXEIE + SR reads pend the silicon seat, not the
                // Keil-derived inherited 35/36/51.
                sys.p.write(&sys, base + 4, 4, 1 << 1); // CR2 TXEIE
                for _ in 0..3 { let _ = sys.p.read(&sys, base + 8, 4); } // SR
                assert!(sys.p.nvic.borrow().irq_pending(irq),
                    "{what} {nm} TXE pends IRQ{irq}");
                let trap = match nm { "SPI4" => 35, "SPI5" => 36, _ => 51 };
                assert!(!sys.p.nvic.borrow().irq_pending(trap),
                    "{what} {nm} must not pend inherited IRQ{trap}");
            }
        }
    }

    #[test]
    fn f405_spi5_regfile_transfer_through_explicit_slot() {
        use crate::ext_devices::spi_regfile::{SpiRegFile, SpiRegFileConfig, FRAMING_MFRC};
        let mut init = vec![0u8; 128];
        init[0x10] = 0xA1; init[0x11] = 0xB2;
        let mut ext = crate::ext_devices::ExtDevices::default();
        ext.spi_regfiles.push(std::rc::Rc::new(std::cell::RefCell::new(
            SpiRegFile::new(SpiRegFileConfig {
                peripheral: "SPI5".into(), cs: None, size: 128,
                init, status: 0x00, framing: FRAMING_MFRC, ro_mask: vec![],
            }),
        )));
        let p = Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32f405.svd"),
            crate::system::dummy_gpio(), &ext);
        let sys = crate::system::test_system_with_peripherals(p);
        let b = 0x4001_5000u32; // SPI5 explicit slot
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        wr(b, (1 << 6) | (1 << 2)); // CR1 SPE|MSTR
        crate::system::set_dma_write_active(true);
        wr(b + 0x0C, 0x80 | 0x10); // DR read-addr byte
        wr(b + 0x0C, 0x00);
        wr(b + 0x0C, 0x00);
        wr(b + 0x0C, 0x00);
        crate::system::set_dma_write_active(false);
        assert_eq!(rd(b + 0x0C) & 0xFF, 0x00, "SPI5 addr-phase status");
        assert_eq!(rd(b + 0x0C) & 0xFF, 0xA1, "SPI5 reg[0x10] exact");
        assert_eq!(rd(b + 0x0C) & 0xFF, 0xB2, "SPI5 reg[0x11] exact");
    }

    #[test]
    fn f401_map_does_not_claim_spi5_spi6() {
        let p = from_svd_file(include_str!("../../../site/vendor/stm32f401.svd"));
        for base in [0x4001_5000u32, 0x4001_5400] {
            assert!(!p.peripherals.iter().any(|s| s.start == base),
                "F401 silicon has no SPI5/6: no explicit slot at {base:#x}");
        }
    }

    // F767 DSIHOST + MDIOS claim-store skeletons (SVD resets):
    // DSI @0x40016C00 (DSI_VR reset 0x3133302A, DSI_WPCR4@+0x424 same),
    // MDIOS @0x40017800 (all resets 0). LTDC (LTCD spelling) seat at
    // 0x40016800 must stay claimed alongside.
    #[test]
    fn f767_map_claims_dsi_mdios_skeletons() {
        let sys = sys_of(include_str!("../../../site/vendor/stm32f767.svd"));
        let rd = |a: u32| sys.p.read(&sys, a, 4);
        let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        for base in [0x4001_6C00u32, 0x4001_7800] {
            assert!(sys.p.peripherals.iter().any(|s| s.start == base),
                "F767 slot must claim at {base:#x}");
        }
        assert_eq!(rd(0x4001_6C00), 0x3133_302A, "DSI_VR SVD reset");
        assert_eq!(rd(0x4001_6C00 + 0x424), 0x3133_302A, "DSI_WPCR4 SVD reset");
        assert_eq!(rd(0x4001_6C00 + 0x04), 0, "DSI_CR reset 0");
        assert_eq!(rd(0x4001_7800), 0, "MDIOS_CR reset 0");
        wr(0x4001_6C00 + 0x04, 0x1234); // DSI_CR store roundtrip
        assert_eq!(rd(0x4001_6C00 + 0x04), 0x1234, "DSI_CR store roundtrip");
        wr(0x4001_7800, 0xABCD); // MDIOS_CR store roundtrip
        assert_eq!(rd(0x4001_7800), 0xABCD, "MDIOS_CR store roundtrip");
        // DSI_VR is the read-only version register: writes ignored.
        wr(0x4001_6C00, 0xFFFF_FFFF);
        assert_eq!(rd(0x4001_6C00), 0x3133_302A, "DSI_VR write ignored");
        // LTCD (F767 spelling) LTDC seat untouched by the DSI claim.
        let ltdc = sys.p.peripherals.iter().find(|s| s.start == 0x4001_6800)
            .expect("LTCD slot must still claim at 0x40016800");
        assert!(ltdc.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<crate::peripherals::ltdc::Ltdc>().is_some(),
            "0x40016800 stays Ltdc");
        wr(0x4001_6800 + 0x08, 1 << 16); // SSCR store through LTDC
        assert_ne!(rd(0x4001_6800 + 0x08) & (1 << 16), 0, "LTDC SSCR store");
    }

    // WB0 GPIO port interrupts (RM0505 §8: SYSTEM_CTRL IO_* regs):
    // PA rising edge -> ISCR bit + IRQ15 pend; PB falling -> IRQ16;
    // ISCR rc_w1 clear; level mode via IO_DTR.
    #[test]
    fn wb0_gpio_port_irq_pends_through_system_ctrl() {
        for (svd, what) in [
            (include_str!("../../../site/vendor/stm32wb09.svd"), "WB09"),
            (include_str!("../../../site/vendor/stm32wb05.svd"), "WB05"),
        ] {
            let sys = sys_of(svd);
            let sc = 0x4000_0000u32; // SYSTEM_CTRL
            let rd = |a: u32| sys.p.read(&sys, a, 4);
            let wr = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
            // PA0: rising-edge (IEV=1, IBE=0, DTR=0), enabled.
            wr(sc + 0x14, 1 << 0); // IO_IEVR PA0 rising
            wr(sc + 0x18, 1 << 0); // IO_IER PA0
            sys.p.gpio.borrow_mut().set_input_pin(0, 0, true); // PA0 high
            tick_slot(&sys, sc, "SYSTEM_CTRL");
            assert_ne!(rd(sc + 0x1C) & 1, 0, "{what} IO_ISCR PA0 latched on rising");
            assert!(sys.p.nvic.borrow().irq_pending(15),
                "{what} PA0 rising pends IRQ15");
            // rc_w1 clear.
            wr(sc + 0x1C, 1 << 0);
            assert_eq!(rd(sc + 0x1C) & 1, 0, "{what} IO_ISCR PA0 rc_w1 clear");
            // Falling with IEV=1 (rising config): no latch.
            sys.p.gpio.borrow_mut().set_input_pin(0, 0, false);
            tick_slot(&sys, sc, "SYSTEM_CTRL");
            assert_eq!(rd(sc + 0x1C) & 1, 0, "{what} falling ignored for rising config");
            // PB1 falling (IEV bit17=0), enabled: IRQ16.
            wr(sc + 0x18, (1 << 0) | (1 << 17)); // IER PA0|PB1
            sys.p.gpio.borrow_mut().set_input_pin(1, 1, true);
            tick_slot(&sys, sc, "SYSTEM_CTRL"); // baseline high (rising cfg for PB1? IEV=0)
            wr(sc + 0x1C, 1 << 17); // clear any latch from baseline
            sys.p.gpio.borrow_mut().set_input_pin(1, 1, false); // PB1 low
            tick_slot(&sys, sc, "SYSTEM_CTRL");
            assert_ne!(rd(sc + 0x1C) & (1 << 17), 0, "{what} IO_ISCR PB1 latched on falling");
            assert!(sys.p.nvic.borrow().irq_pending(16),
                "{what} PB1 falling pends IRQ16");
            // Level mode: PA2 DTR=1, IEV=1 (high level), pin held high.
            wr(sc + 0x1C, 1 << 17);
            wr(sc + 0x0C, 1 << 2); // IO_DTR PA2 level
            wr(sc + 0x14, (1 << 0) | (1 << 2)); // IEVR PA0|PA2 rising/high
            wr(sc + 0x18, (1 << 0) | (1 << 2) | (1 << 17)); // IER PA0|PA2|PB1
            sys.p.gpio.borrow_mut().set_input_pin(0, 2, true);
            tick_slot(&sys, sc, "SYSTEM_CTRL");
            assert_ne!(rd(sc + 0x1C) & (1 << 2), 0, "{what} IO_ISCR PA2 level-high latched");
        }
    }
}

#[cfg(test)]
mod uart_rx_gate_tests {
    use super::*;

    fn from_svd_file(svd: &'static str) -> Peripherals {
        Peripherals::from_svd(
            svd,
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        )
    }

    fn slot_usart_wb(p: &Peripherals, base: u32) -> bool {
        for slot in &p.peripherals {
            if slot.start == base {
                let mut b = slot.peripheral.borrow_mut();
                if let Some(u) = b.as_any_mut().downcast_mut::<usart::Usart>() {
                    return u.wb_layout();
                }
            }
        }
        panic!("no Usart slot at {base:#x}");
    }

    // §70 pend-quantization discrimination lane (PX4 FMUv6C): the JS
    // UART-RX DMA gate keyed only F4 DR seats (base+4), so wb-layout
    // RX DMA (RDR at base+0x24) completed instantly every drain and a
    // CIRC console stream stormed its IRQ (DMA2S1/IRQ57) forever,
    // starving thread mode at fine cadences. The gate now asks the
    // model which seat `addr` is. Pins: seat mapping per layout +
    // queued counts + non-seat negatives.
    #[test]
    fn uart_rx_available_at_seats_by_layout() {
        let sys = crate::system::test_dummy_system();
        // H7 wb-layout: USART3 @0x40004800, RDR seat +0x24.
        let p = from_svd_file(include_str!("../../../site/vendor/stm32h743.svd"));
        assert!(slot_usart_wb(&p, 0x4000_4800), "H743 USART3 is wb-layout");
        assert_eq!(p.uart_rx_available_at(0x4000_4824), Some(0), "H7 RDR seat, empty");
        for b in [b'a', b'b', b'c'] {
            assert!(p.rx_byte(&sys, 0x4000_4800, b));
        }
        assert_eq!(p.uart_rx_available_at(0x4000_4824), Some(3), "H7 RDR seat counts queue");
        assert_eq!(p.uart_rx_available_at(0x4000_4804), None, "H7 +0x04 is not the RX seat");
        assert_eq!(p.uart_rx_available_at(0x4000_4828), None, "H7 TDR is not the RX seat");
        assert_eq!(p.uart_rx_available_at(0x4001_2C80), None, "SDMMC1 FIFO is not a USART seat");
        assert_eq!(p.uart_rx_available_at(0), None, "addr 0 is not a seat");
        // F407 F4-layout: USART2 @0x40004400, DR seat +0x04.
        let p4 = from_svd_file(include_str!("../../../site/vendor/stm32f407.svd"));
        assert!(!slot_usart_wb(&p4, 0x4000_4400), "F407 USART2 is F4-layout");
        for b in [b'x', b'y'] {
            assert!(p4.rx_byte(&sys, 0x4000_4400, b));
        }
        assert_eq!(p4.uart_rx_available_at(0x4000_4404), Some(2), "F4 DR seat counts queue");
        assert_eq!(p4.uart_rx_available_at(0x4000_4424), None, "F4 +0x24 is not the RX seat");
        // WB55 wb-layout: USART1 @0x40013800, RDR seat +0x24.
        let pw = from_svd_file(include_str!("../../../site/vendor/stm32wb55xx.svd"));
        assert!(slot_usart_wb(&pw, 0x4001_3800), "WB55 USART1 is wb-layout");
        assert!(pw.rx_byte(&sys, 0x4001_3800, b'z'));
        assert_eq!(pw.uart_rx_available_at(0x4001_3824), Some(1), "WB RDR seat counts queue");
        assert_eq!(pw.uart_rx_available_at(0x4001_3804), None, "WB +0x04 is not the RX seat");
    }
}
