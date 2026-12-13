use std::sync::atomic::{AtomicU64, AtomicBool, AtomicI32, AtomicU8, AtomicU32, Ordering};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Mutex;
use crate::peripherals::{Peripherals, gpio::GpioPorts};
use crate::ext_devices::ExtDevices;

// UART output buffer: USART write_dr pushes chars here, JS reads via get_uart_output()
use std::sync::OnceLock;
static UART_OUTPUT: OnceLock<Mutex<String>> = OnceLock::new();
pub fn get_uart_output() -> &'static Mutex<String> {
    UART_OUTPUT.get_or_init(|| Mutex::new(String::new()))
}

// Global ExtDevices: populated by JS add_* calls before init
static EXT_DEVICES: OnceLock<Mutex<ExtDevices>> = OnceLock::new();
pub fn get_ext_devices() -> &'static Mutex<ExtDevices> {
    EXT_DEVICES.get_or_init(|| Mutex::new(ExtDevices::default()))
}

pub static INSTRUCTION_COUNT: AtomicU64 = AtomicU64::new(0);
pub fn instruction_count() -> u64 { INSTRUCTION_COUNT.load(Ordering::Relaxed) }

// Hot-path mirror of "the NVIC has any pending bit (system or external,
// enabled or not)". Written on every NVIC pending mutation (all writes to
// `Nvic.pending` go through a publish), read by the CPU run loop per
// instruction so polling firmware skips the RefCell borrow and IRQ-driven
// firmware skips the priority walk. Producer is always under &mut the NVIC
// inside the model; the read happens after any model call on the same
// single-threaded pass, so there is no staleness window worth modelling.
static ANY_PENDING: AtomicBool = AtomicBool::new(false);
/// True when any NVIC pending bit is set (same predicate as Nvic::any_pending).
#[inline]
pub fn any_pending() -> bool { ANY_PENDING.load(Ordering::Relaxed) }
pub(crate) fn set_any_pending(v: bool) { ANY_PENDING.store(v, Ordering::Relaxed); }

/// MDMA linked-list fetch queued (peripherals/mdma.rs latch): the CPU
/// run loop peeks this once per instruction (same class as TRACE_ON)
/// and drains via cpu/mem.rs `service_sync_dma`, which owns guest RAM.
/// The queue itself is per-system (WasmSystem.mdma_link_fetches).
static MDMA_LINK_PENDING: AtomicBool = AtomicBool::new(false);
pub fn mdma_link_pending() -> bool { MDMA_LINK_PENDING.load(Ordering::Relaxed) }
pub(crate) fn set_mdma_link_pending(v: bool) { MDMA_LINK_PENDING.store(v, Ordering::Relaxed); }

static WATCHDOG_RESET_EVENT: AtomicBool = AtomicBool::new(false);
// MPU master-enable latch (MPU_CTRL.ENABLE write). Level semantics follow
// the register: clearing ENABLE clears this. The driver halts while set —
// protection is not enforced, so running on would be silently wrong.
static MPU_ENABLED: AtomicBool = AtomicBool::new(false);
/// True while the guest holds MPU_CTRL.ENABLE (protection unmodeled).
pub fn is_mpu_enabled() -> bool { MPU_ENABLED.load(Ordering::Relaxed) }
pub fn set_mpu_enabled(v: bool) { MPU_ENABLED.store(v, Ordering::Release); }
// Current CPU context for the MPU check (FlatMemory has no CPU handle).
// Updated at Cpu::new/reset, exception entry/return, and MSR CONTROL —
// the only points where (ipsr, CONTROL) change, so there is zero
// per-instruction cost. Relaxed: single-threaded producer/consumer.
static CURRENT_PRIV: AtomicBool = AtomicBool::new(true);
static CURRENT_HFNMI: AtomicBool = AtomicBool::new(false);
pub fn current_privileged() -> bool { CURRENT_PRIV.load(Ordering::Relaxed) }
pub fn current_hfnmi() -> bool { CURRENT_HFNMI.load(Ordering::Relaxed) }
pub fn set_cpu_context(priv_: bool, hfnmi: bool) {
    CURRENT_PRIV.store(priv_, Ordering::Relaxed);
    CURRENT_HFNMI.store(hfnmi, Ordering::Relaxed);
}
// Live exception number for ICSR.VECTACTIVE (SCB reads have no CPU
// handle, like the privilege cache above). Updated at every take/chain/
// return alongside ipsr; 0 in thread mode.
static CURRENT_IPSR: AtomicU32 = AtomicU32::new(0);
pub fn current_ipsr() -> u32 { CURRENT_IPSR.load(Ordering::Relaxed) }
pub fn set_current_ipsr(v: u32) { CURRENT_IPSR.store(v, Ordering::Relaxed); }
// Which core is executing right now (dual-core phase 1, WB55 CM4+CM0+):
// 0 = CPU1 (CM4), 1 = CPU2 (CM0+). Set by the lib.rs dual wrapper around
// each core's run() slice and read by the Peripherals NVIC-window dispatch
// (mod.rs) so each core sees its own NVIC register view. A plain relaxed
// load in dispatch is the AGENTS §29 reentrancy-safe shape (atomics only
// in callbacks); the only writers are the wrapper's slice brackets.
static CURRENT_CORE: AtomicU8 = AtomicU8::new(0);
pub fn current_core() -> u8 { CURRENT_CORE.load(Ordering::Relaxed) }
pub fn set_current_core(v: u8) { CURRENT_CORE.store(v, Ordering::Relaxed); }
// Force the next MPU check(s) to unprivileged, for LDRT/STRT (which probe
// memory as-unprivileged even in handler mode). Set/cleared around the
// single access by a Drop guard in the decoder, so no path leaks it.
static MPU_FORCE_UNPRIV: AtomicBool = AtomicBool::new(false);
pub fn set_mpu_force_unpriv(v: bool) { MPU_FORCE_UNPRIV.store(v, Ordering::Relaxed); }
pub(crate) fn mpu_force_unpriv() -> bool { MPU_FORCE_UNPRIV.load(Ordering::Relaxed) }
// CCR.UNALIGN_TRP cache for the access hot path (mem.rs must not do a
// model read per access): refreshed on every SCB CCR write. Reset state
// is clear, matching CCR reset.
static UNALIGN_TRP: AtomicBool = AtomicBool::new(false);
pub fn set_unalign_trp(v: bool) { UNALIGN_TRP.store(v, Ordering::Relaxed); }
// Last peripheral access width (1/2/4) seen by Peripherals::read/write.
// The bus layer widens sub-word guest accesses to full-word model calls,
// so width-sensitive peripherals (USB RXFIFO pop: consume exactly the
// bytes the guest asked for) need the original width. Thread-local: the
// model runs single-threaded per instance.
thread_local! {
    static ACCESS_WIDTH: std::cell::Cell<u32> = const { std::cell::Cell::new(4) };
}
pub(crate) fn set_access_width(w: u32) { ACCESS_WIDTH.with(|c| c.set(w)); }
pub fn periph_access_width() -> Option<usize> {
    Some(ACCESS_WIDTH.with(|c| c.get()) as usize)
}
pub(crate) fn unalign_trp() -> bool { UNALIGN_TRP.load(Ordering::Relaxed) }
// Deferred alignment-fault channel: like the MPU data path, the faulting
// access completes dropped and the UsageFault raises before the next
// fetch (one-instruction imprecision, documented; flags exact).
static ALIGN_FAULT_VALID: AtomicBool = AtomicBool::new(false);
static ALIGN_FAULT_ADDR: AtomicU32 = AtomicU32::new(0);
pub fn pend_align_fault(addr: u32) {
    if ALIGN_FAULT_VALID.load(Ordering::Relaxed) {
        return;
    }
    ALIGN_FAULT_ADDR.store(addr, Ordering::Relaxed);
    ALIGN_FAULT_VALID.store(true, Ordering::Release);
}
pub fn take_align_fault() -> Option<u32> {
    if ALIGN_FAULT_VALID.swap(false, Ordering::Acquire) {
        Some(ALIGN_FAULT_ADDR.load(Ordering::Relaxed))
    } else {
        None
    }
}
/// Non-consuming probe for the hot path: a plain load lets the run loop
/// skip the swap below when no fault is latched (the overwhelmingly common
/// case). Semantics unchanged — the take still test-and-consumes.
pub fn align_fault_pending() -> bool {
    ALIGN_FAULT_VALID.load(Ordering::Relaxed)
}
// Deferred bus-fault channel (unmapped access = precise BusFault on
// silicon): same deferred shape as the MPU/align paths (access completes
// dummy, flags exact, PC one behind). Peripheral-space holes are NOT
// routed here — unlisted SVD devices read-as-0 by design (many are
// documented-reserved; HALs probe them), so only the mem.rs bad-arms
// (wild memory: null derefs, overruns, gaps) pend.
static BUS_FAULT_VALID: AtomicBool = AtomicBool::new(false);
static BUS_FAULT_ADDR: AtomicU32 = AtomicU32::new(0);
static BUS_FAULT_EXEC: AtomicBool = AtomicBool::new(false);
pub fn pend_bus_fault(addr: u32, exec: bool) {
    if BUS_FAULT_VALID.load(Ordering::Relaxed) {
        return;
    }
    BUS_FAULT_ADDR.store(addr, Ordering::Relaxed);
    BUS_FAULT_EXEC.store(exec, Ordering::Relaxed);
    BUS_FAULT_VALID.store(true, Ordering::Release);
}
pub fn take_bus_fault() -> Option<(u32, bool)> {
    if BUS_FAULT_VALID.swap(false, Ordering::Acquire) {
        Some((BUS_FAULT_ADDR.load(Ordering::Relaxed), BUS_FAULT_EXEC.load(Ordering::Relaxed)))
    } else {
        None
    }
}
/// Non-consuming probe for the hot path (see `align_fault_pending`).
pub fn bus_fault_pending() -> bool {
    BUS_FAULT_VALID.load(Ordering::Relaxed)
}
// Deferred MPU data-fault channel (see cpu/mod.rs): FlatMemory latches a
// violation (returning dummy/dropping the access); the run loop raises it
// before the next fetch. One instruction may complete with dummy data —
// documented imprecision; fault vector/flags/address are exact.
static MPU_FAULT_VALID: AtomicBool = AtomicBool::new(false);
static MPU_FAULT_ADDR: AtomicU32 = AtomicU32::new(0);
static MPU_FAULT_EXEC: AtomicBool = AtomicBool::new(false);
pub fn pend_mpu_fault(addr: u32, exec: bool) {
    // First fault wins: a split access (RAM write32 = 4x write8) pends once
    // per byte; the last byte must not overwrite the faulting address
    // (silicon reports the access; the PPB probe needs the base address).
    if MPU_FAULT_VALID.load(Ordering::Relaxed) {
        return;
    }
    MPU_FAULT_ADDR.store(addr, Ordering::Relaxed);
    MPU_FAULT_EXEC.store(exec, Ordering::Relaxed);
    MPU_FAULT_VALID.store(true, Ordering::Release);
}
pub fn take_mpu_fault() -> Option<(u32, bool)> {
    if MPU_FAULT_VALID.swap(false, Ordering::Acquire) {
        Some((MPU_FAULT_ADDR.load(Ordering::Relaxed), MPU_FAULT_EXEC.load(Ordering::Relaxed)))
    } else {
        None
    }
}
/// Non-consuming probe for the hot path (see `align_fault_pending`).
pub fn mpu_fault_pending() -> bool {
    MPU_FAULT_VALID.load(Ordering::Relaxed)
}
/// Latch MemManage fault state (CFSR MMFSR bits + MMFAR) via read-modify-
/// write, preserving any BusFault/UsageFault bits already latched.
pub fn latch_memmanage_fault(sys: &WasmSystem, mmfsr_bits: u32, mmfar: Option<u32>) {
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    sys.p.write(sys, 0xE000ED28, 4, cfsr | (mmfsr_bits & 0xFF));
    if let Some(a) = mmfar {
        sys.p.write(sys, 0xE000ED34, 4, a);
    }
}
// Persistent reset-cause bits, latched on watchdog expiry until the firmware
// clears them via RCC->CSR RMVF. Bit 29 (IWDGRSTF) / bit 30 (WWDGRSTF).
static IWDG_RESET_FLAG: AtomicBool = AtomicBool::new(false);
static WWDG_RESET_FLAG: AtomicBool = AtomicBool::new(false);
// RCC_CSR SFTRSTF (bit 28): latched by an AIRCR SYSRESETREQ software reset.
// Firmware (e.g. Betaflight persistentObjectInit) uses it to distinguish a
// software reset — where RTC backup registers SURVIVE — from power-on,
// where they must be re-initialised. Never setting it made every SYSRESETREQ
// look like a power-on, so BKPDR consumers (HSE_VALUE) could never persist
// across the reset they themselves requested (infinite reset loop).
static SFTRST_FLAG: AtomicBool = AtomicBool::new(false);

// Software SPI configs queued before init, registered after GPIO exists
static SOFTWARE_SPI_CONFIGS: OnceLock<Mutex<Vec<(String, Option<String>, String, String, String)>>> = OnceLock::new();
pub fn get_software_spi_configs() -> &'static Mutex<Vec<(String, Option<String>, String, String, String)>> {
    SOFTWARE_SPI_CONFIGS.get_or_init(|| Mutex::new(Vec::new()))
}
pub fn get_sys_for_cpu() -> &'static WasmSystem { crate::sys() }
pub fn is_watchdog_reset_requested() -> bool { WATCHDOG_RESET_EVENT.swap(false, Ordering::Acquire) }
/// Latch a watchdog reset event. cause: bit0 = IWDG, bit1 = WWDG, bit2 =
/// software reset (AIRCR SYSRESETREQ -> RCC_CSR SFTRSTF). The event flag is
/// consumed by the JS driver (is_watchdog_reset_requested); the per-source
/// flags persist for RCC->CSR.
pub fn request_watchdog_reset(cause: u8) {
    WATCHDOG_RESET_EVENT.store(true, Ordering::Release);
    if cause & 1 != 0 { IWDG_RESET_FLAG.store(true, Ordering::Release); }
    if cause & 2 != 0 { WWDG_RESET_FLAG.store(true, Ordering::Release); }
    if cause & 4 != 0 { SFTRST_FLAG.store(true, Ordering::Release); }
}
pub fn iwdg_reset_flag() -> bool { IWDG_RESET_FLAG.load(Ordering::Acquire) }
pub fn wwdg_reset_flag() -> bool { WWDG_RESET_FLAG.load(Ordering::Acquire) }
pub fn sftrst_flag() -> bool { SFTRST_FLAG.load(Ordering::Acquire) }
/// Clear the latched reset-cause bits (RCC->CSR RMVF write clears ALL reset
/// flags on silicon, SFTRSTF included — RM0090 §5.4.2).
pub fn clear_watchdog_reset_flags() {
    IWDG_RESET_FLAG.store(false, Ordering::Release);
    WWDG_RESET_FLAG.store(false, Ordering::Release);
    SFTRST_FLAG.store(false, Ordering::Release);
}

// Ethernet MAC event flags
static ETH_TX_POLL: AtomicBool = AtomicBool::new(false);
static ETH_RX_POLL: AtomicBool = AtomicBool::new(false);
// 0=none, 1=TX done, 2=RX done, 3=both. Set by JS after descriptor processing.
static ETH_DONE: AtomicU8 = AtomicU8::new(0);
// TX/RX descriptor addresses captured when poll demand is written
static ETH_TX_DESC_ADDR: AtomicU32 = AtomicU32::new(0);
static ETH_RX_DESC_ADDR: AtomicU32 = AtomicU32::new(0);

pub fn eth_signal_tx_poll(desc_addr: u32) { ETH_TX_POLL.store(true, Ordering::Release); ETH_TX_DESC_ADDR.store(desc_addr, Ordering::Release); }
pub fn eth_signal_rx_poll(desc_addr: u32) { ETH_RX_POLL.store(true, Ordering::Release); ETH_RX_DESC_ADDR.store(desc_addr, Ordering::Release); }
pub fn eth_is_tx_poll() -> bool { ETH_TX_POLL.load(Ordering::Acquire) }
pub fn eth_clear_tx_poll() { ETH_TX_POLL.store(false, Ordering::Release); }
pub fn eth_is_rx_poll() -> bool { ETH_RX_POLL.load(Ordering::Acquire) }
pub fn eth_clear_rx_poll() { ETH_RX_POLL.store(false, Ordering::Release); }
pub fn eth_get_tx_desc_addr() -> u32 { ETH_TX_DESC_ADDR.load(Ordering::Acquire) }
pub fn eth_get_rx_desc_addr() -> u32 { ETH_RX_DESC_ADDR.load(Ordering::Acquire) }
pub fn eth_set_done(flags: u8) { ETH_DONE.fetch_or(flags, Ordering::Release); }
pub fn eth_take_done() -> u8 { ETH_DONE.swap(0, Ordering::Acquire) }

// Wire-busy mirrors for the GPIO pin-level callbacks (MII/RMII TX_EN,
// CRS_DV, COL). Written alongside the Dma instance fields by the same
// setters; read with plain atomic loads because the callbacks run
// INSIDE a peripheral slot borrow (Gpio::read) where the slot-scanning
// with_* helpers would re-borrow the held slot and panic. RULE: never
// call a with_* slot scanner while any peripheral borrow is held —
// inside Peripheral::read/write/tick, or any callback they invoke.
static ETH_TX_BUSY_UNTIL: AtomicU64 = AtomicU64::new(0);
static ETH_RX_BUSY_UNTIL: AtomicU64 = AtomicU64::new(0);
static ETH_COL_UNTIL: AtomicU64 = AtomicU64::new(0);

pub fn eth_wire_tx_busy_until() -> u64 { ETH_TX_BUSY_UNTIL.load(Ordering::Acquire) }
pub fn eth_wire_rx_busy_until() -> u64 { ETH_RX_BUSY_UNTIL.load(Ordering::Acquire) }
pub fn eth_wire_col_until() -> u64 { ETH_COL_UNTIL.load(Ordering::Acquire) }
pub(crate) fn eth_set_wire_tx_busy_until(v: u64) { ETH_TX_BUSY_UNTIL.store(v, Ordering::Release); }
pub(crate) fn eth_set_wire_rx_busy_until(v: u64) { ETH_RX_BUSY_UNTIL.store(v, Ordering::Release); }
pub(crate) fn eth_set_wire_col_until(v: u64) { ETH_COL_UNTIL.store(v, Ordering::Release); }

// DMASR MMCS/PMTS/TSTS mirrors (bits 27/28/29): the DMA read arm cannot
// borrow the MAC/PTP slots (its own slot is already held — the with_*
// scanners would re-borrow it and panic, same rule as above), so event
// sites maintain these bits here and the read ORs them in.
static ETH_DMASR_MIRROR: AtomicU32 = AtomicU32::new(0);

pub fn eth_dmasr_mirror() -> u32 { ETH_DMASR_MIRROR.load(Ordering::Acquire) }
pub(crate) fn eth_mirror_or(bits: u32) { ETH_DMASR_MIRROR.fetch_or(bits, Ordering::Release); }
pub(crate) fn eth_mirror_clear(bits: u32) { ETH_DMASR_MIRROR.fetch_and(!bits, Ordering::Release); }

// MCO1/MCO2 observable-output mirrors (RCC CSS/MCO round). rcc.rs
// publishes {source Hz, SYSCLK Hz, decoded divider} on CFGR/PLLCFGR
// writes; the GPIO IDR callbacks (registered in mod.rs) are the only
// readers and run under the GPIO borrow — atomics only, same rule as
// the ETH mirrors above. Phase is derived from INSTRUCTION_COUNT at
// read time, so the wave is phase-continuous with the virtual clock
// (no tick updates needed). Frequencies are NOMINAL (programmed
// dividers × nominal HSI/HSE/LSE/PLL rates; silicon tolerances and
// exact RC/crystal rates are approximations by construction).
static MCO1_SRC_HZ: AtomicU64 = AtomicU64::new(0);
static MCO1_SYSCLK_HZ: AtomicU64 = AtomicU64::new(0);
static MCO1_DIV: AtomicU32 = AtomicU32::new(1);
static MCO2_SRC_HZ: AtomicU64 = AtomicU64::new(0);
static MCO2_SYSCLK_HZ: AtomicU64 = AtomicU64::new(0);
static MCO2_DIV: AtomicU32 = AtomicU32::new(1);
// GPIO pin-mux mirrors for the MCO AF0 gate (PA8 = MCO1, PC9 = MCO2):
// published by the Peripherals write dispatcher on GPIOA/GPIOC
// MODER/AFRH writes (config lives in the GPIO slot structs, which are
// borrowed during IDR reads — callbacks cannot read them back).
static MCO_GPIOA_MODER: AtomicU32 = AtomicU32::new(0);
static MCO_GPIOA_AFRH: AtomicU32 = AtomicU32::new(0);
static MCO_GPIOC_MODER: AtomicU32 = AtomicU32::new(0);
static MCO_GPIOC_AFRH: AtomicU32 = AtomicU32::new(0);

pub(crate) fn mco_publish(mco1_src_hz: u64, mco1_div: u32, mco2_src_hz: u64, mco2_div: u32, sysclk_hz: u64) {
    MCO1_SRC_HZ.store(mco1_src_hz, Ordering::Release);
    MCO1_SYSCLK_HZ.store(sysclk_hz, Ordering::Release);
    MCO1_DIV.store(mco1_div.max(1), Ordering::Release);
    MCO2_SRC_HZ.store(mco2_src_hz, Ordering::Release);
    MCO2_SYSCLK_HZ.store(sysclk_hz, Ordering::Release);
    MCO2_DIV.store(mco2_div.max(1), Ordering::Release);
}

pub(crate) fn mco_mux_store(port_c: bool, afrh: bool, v: u32) {
    match (port_c, afrh) {
        (false, false) => MCO_GPIOA_MODER.store(v, Ordering::Release),
        (false, true) => MCO_GPIOA_AFRH.store(v, Ordering::Release),
        (true, false) => MCO_GPIOC_MODER.store(v, Ordering::Release),
        (true, true) => MCO_GPIOC_AFRH.store(v, Ordering::Release),
    }
}

/// MCO square-wave level at instruction-count phase: source cycles
/// elapsed = count × src_hz/sysclk_hz; the output toggles every `div`
/// source cycles (50% duty). Integer math (u128) — phase-continuous
/// with the virtual clock by construction.
pub fn mco_phase_level(count: u64, src_hz: u64, sysclk_hz: u64, div: u32) -> bool {
    if src_hz == 0 { return false; }
    let phase = (count as u128 * src_hz as u128) / sysclk_hz.max(1) as u128;
    ((phase / div.max(1) as u128) & 1) == 1
}

pub fn mco1_level() -> bool {
    mco_phase_level(instruction_count(), MCO1_SRC_HZ.load(Ordering::Acquire), MCO1_SYSCLK_HZ.load(Ordering::Acquire), MCO1_DIV.load(Ordering::Acquire))
}
pub fn mco2_level() -> bool {
    mco_phase_level(instruction_count(), MCO2_SRC_HZ.load(Ordering::Acquire), MCO2_SYSCLK_HZ.load(Ordering::Acquire), MCO2_DIV.load(Ordering::Acquire))
}

/// PA8 muxed to MCO1 (AF0): MODER[17:16] == 0b10 (AF) and AFRH pin8
/// nibble (bits 3:0) == 0.
fn mco1_af0() -> bool {
    (MCO_GPIOA_MODER.load(Ordering::Acquire) >> 16) & 3 == 2
        && (MCO_GPIOA_AFRH.load(Ordering::Acquire) & 0xF) == 0
}
/// PC9 muxed to MCO2 (AF0): MODER[19:18] == 0b10 (AF) and AFRH pin9
/// nibble (bits 7:4) == 0.
fn mco2_af0() -> bool {
    (MCO_GPIOC_MODER.load(Ordering::Acquire) >> 18) & 3 == 2
        && ((MCO_GPIOC_AFRH.load(Ordering::Acquire) >> 4) & 0xF) == 0
}

/// Guest-visible MCO1 pin level (PA8 IDR mirror source): the wave only
/// when the pin is muxed AF0 to MCO1, like silicon.
pub fn mco1_pin_level() -> bool { mco1_af0() && mco1_level() }
/// Guest-visible MCO2 pin level (PC9 IDR mirror source).
pub fn mco2_pin_level() -> bool { mco2_af0() && mco2_level() }

// Cross-block ETH state (the MAC/MMC/PTP/DMA blocks are separate
// peripheral instances sharing one struct type — fields set in one
// block are invisible to the others, so genuinely shared state lives
// here next to the wire mirrors, with the same reset coverage).
static ETH_TSTS: AtomicBool = AtomicBool::new(false);
static ETH_TX_PAUSE_UNTIL: AtomicU64 = AtomicU64::new(0);

pub(crate) fn eth_tsts() -> bool { ETH_TSTS.load(Ordering::Acquire) }
pub(crate) fn eth_set_tsts() { ETH_TSTS.store(true, Ordering::Release); }
pub(crate) fn eth_clear_tsts() { ETH_TSTS.store(false, Ordering::Release); }
pub(crate) fn eth_tx_pause_until() -> u64 { ETH_TX_PAUSE_UNTIL.load(Ordering::Acquire) }
pub(crate) fn eth_set_tx_pause_until(v: u64) { ETH_TX_PAUSE_UNTIL.store(v, Ordering::Release); }

// FLASH programming/erase state shared with the JS driver (which applies the
// actual memory mutations to guest memory).
static FLASH_PROGRAMMING: AtomicBool = AtomicBool::new(false);
static FLASH_ERASE: Mutex<Option<(u32, u32)>> = Mutex::new(None);

pub fn set_flash_programming(v: bool) { FLASH_PROGRAMMING.store(v, Ordering::Release); }
pub fn flash_is_programming() -> bool { FLASH_PROGRAMMING.load(Ordering::Acquire) }

// Oscillator tolerance (ppm) applied ONLY to the cycle publication in
// Cpu::run (the INSTRUCTION_COUNT feed): published += raw*(1+ppm/1e6)
// with fractional carry in the publisher. 0 (default and per-instance
// reset) is bit-identical to the unscaled clock. It scales every
// cycle-derived model (timers, SysTick, RTC advance, DWT CYCCNT) as a
// group — virtual wall-clock drifts vs instruction pace; executed
// instruction counts (step budgets, TB accounting) are unaffected.
static CLOCK_PPM: AtomicI32 = AtomicI32::new(0);
pub fn clock_ppm() -> i32 { CLOCK_PPM.load(Ordering::Relaxed) }
pub fn set_clock_ppm(v: i32) { CLOCK_PPM.store(v, Ordering::Relaxed); }

// FLASH ACR mirror for the run loop's ART-lite fetch accounting. The
// Flash peripheral's `acr` field is reachable only under its slot borrow,
// and the interpreter fetch path must never borrow slots (reentrancy
// rule), so flash.rs publishes the stored ACR here on every ACR write.
// Value is the stored register: LATENCY[3:0] | PRFTEN<<8 | ICEN<<9 |
// DCEN<<10. Reset state 0 = LATENCY 0 = no stalls (bit-identical).
static FLASH_ACR: AtomicU32 = AtomicU32::new(0);
pub fn flash_acr() -> u32 { FLASH_ACR.load(Ordering::Relaxed) }
pub fn publish_flash_acr(v: u32) { FLASH_ACR.store(v, Ordering::Relaxed); }
pub fn queue_flash_erase(start: u32, len: u32) {
    *FLASH_ERASE.lock().unwrap() = Some((start, len));
}
pub fn take_flash_erase() -> Option<(u32, u32)> {
    FLASH_ERASE.lock().unwrap().take()
}

impl WasmSystem {
    pub fn flash_erase_applied(&self) {
        self.p.flash_erase_applied();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DmaDir { Read, Write, MemCopy }

#[derive(Debug, Clone)]
pub struct DmaTransfer {
    pub direction: DmaDir,
    pub stream_idx: usize,
    pub dma_name: String,
    pub src: u32,
    pub dst: u32,
    pub size: usize,
    pub peri_addr: u32,
    pub peripheral: bool,
    pub pinc: bool, // PINC: increment the peripheral address per transfer
    pub p_size: usize, // peripheral data width in bytes (PSIZE)
}

impl DmaTransfer {
    pub fn to_u32_vec(&self) -> Vec<u32> {
        vec![
            self.direction as u32,
            self.stream_idx as u32,
            self.src,
            self.dst,
            self.size as u32,
            self.peri_addr,
            self.peripheral as u32,
            self.pinc as u32,
            self.p_size as u32,
        ]
    }
}

/// DMA completion slots (GLOBAL numbering, one slot per physical
/// stream/channel — never shared): 0..8 = DMA1 streams 0..7,
/// 8..16 = DMA2 streams 0..7 (both F4-stream and F1-channel layouts;
/// dma.rs `dma_global_slot`), 16..32 = MDMA channels 0..15
/// (peripherals/mdma.rs SLOT=16), 32..40 = BDMA channels 0..7
/// (peripherals/bdma.rs SLOT=32). One shared contract (JS/core drain
/// -> mark_dma_completed -> ISR-read latch) for all three engines.
/// The pre-global numbering aliased DMA1/DMA2 stream N onto slot N,
/// so either controller's LISR/ISR read could consume the other's
/// completion and the TC fan-out flipped BOTH controllers.
pub const DMA_SLOTS: usize = 40;
static DMA_COMPLETED: [AtomicBool; DMA_SLOTS] = [const { AtomicBool::new(false) }; DMA_SLOTS];

// Per-stream DMA interrupt info: IRQ number (-1 = none) and flags (bit 0=TCIE, 1=HTIE, 2=TEIE)
static DMA_STREAM_IRQ: [AtomicI32; DMA_SLOTS] = [const { AtomicI32::new(-1) }; DMA_SLOTS];
static DMA_STREAM_FLAGS: [AtomicU8; DMA_SLOTS] = [const { AtomicU8::new(0) }; DMA_SLOTS];

pub fn set_dma_intr_info(stream_idx: usize, irq: i32, flags: u8) {
    if stream_idx < DMA_SLOTS {
        DMA_STREAM_IRQ[stream_idx].store(irq, Ordering::Release);
        DMA_STREAM_FLAGS[stream_idx].store(flags, Ordering::Release);
    }
}

// --- CAN bus: staged transmit requests arbitrate globally across CAN1/CAN2.
// A TXRQ mailbox write stages a frame; the next system tick runs arbitration
// (lowest arbitration ID wins; ties broken by node, then mailbox index). The
// winner's mailbox completes (TSR TXOK|TME|RQCP) and the frame is delivered
// to every node's RX FIFO that passes its filter banks (the transmitter also
// receives its own frame, matching real CAN self-ACK traffic). Losers stay
// staged and complete on the next free round.
#[derive(Debug, Clone, Copy)]
pub struct CanFrame {
    pub node: u8,        // 1 = CAN1, 2 = CAN2
    pub mailbox: usize,  // 0..=2
    pub id: u32,         // 11-bit STID, or 29-bit value for extended frames
    pub ext: bool,
    pub rtr: bool,
    pub dlc: u8,
    pub data: [u8; 8],
    pub loopback: bool,  // BTR LBKM: deliver only to the transmitting node
    /// CAN FD frame (FDF set): up to 64 data bytes in `fd_data` with
    /// `fd_len` valid. Classic frames leave both zeroed.
    pub fd: bool,
    pub fd_len: u8,
    pub fd_data: [u8; 64],
}

static CAN_STAGED: OnceLock<Mutex<Vec<CanFrame>>> = OnceLock::new();
fn can_staged() -> &'static Mutex<Vec<CanFrame>> {
    CAN_STAGED.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn can_stage_tx(f: CanFrame) {
    can_staged().lock().unwrap().push(f);
}

pub(crate) fn can_take_staged() -> Vec<CanFrame> {
    std::mem::take(&mut *can_staged().lock().unwrap())
}

pub(crate) fn can_restage(frames: Vec<CanFrame>) {
    can_staged().lock().unwrap().extend(frames);
}

// --- Audio: WAV-backed sample source + TX capture FIFO --------------------
// JS loads a real WAV file (audio_load_wav) into the PCM source. I2S/SAI DR
// reads (RX/DMA PERIPH->MEM) consume the next source sample; DR writes (TX/
// DMA MEM->PERIPH) append to the capture FIFO, which JS drains with
// audio_take_capture (playback in the browser via WebAudio, or comparison
// against the firmware's intended stream in tests).
pub struct PcmSource {
    pub data: Vec<i16>,
    pub cursor: usize,
}

pub fn audio_clear() {
    if let Some(m) = AUDIO_SOURCE.get() {
        *m.lock().unwrap() = None;
    }
    if let Some(m) = AUDIO_CAPTURE.get() {
        m.lock().unwrap().clear();
    }
}

/// Parse a standard RIFF WAV (PCM 16-bit, mono or stereo — stereo sources
/// are downmixed by taking the left channel), returning an error string on
/// malformed input or unsupported formats.
pub fn audio_load_wav(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".to_string());
    }
    let mut pos = 12usize;
    let mut fmt: Option<(u16, u16, u16)> = None; // (format, channels, bits)
    let mut data: Option<(usize, usize)> = None; // (offset, len)
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        let body = pos + 8;
        if &id[..] == b"fmt " && body + 16 <= bytes.len() {
            fmt = Some((
                u16::from_le_bytes([bytes[body], bytes[body + 1]]),
                u16::from_le_bytes([bytes[body + 2], bytes[body + 3]]),
                u16::from_le_bytes([bytes[body + 14], bytes[body + 15]]),
            ));
        } else if &id[..] == b"data" {
            data = Some((body, size.min(bytes.len() - body)));
            break;
        }
        pos = body + size + (size & 1); // chunks are word-aligned
    }
    let (format, channels, bits) = fmt.ok_or("missing fmt chunk")?;
    let (off, len) = data.ok_or("missing data chunk")?;
    if format != 1 {
        return Err(format!("unsupported audio format {format} (only PCM)"));
    }
    if channels == 0 || channels > 2 {
        return Err("channels must be 1 or 2".to_string());
    }
    if bits != 16 {
        return Err(format!("unsupported bit depth {bits} (only 16-bit)"));
    }
    let mut samples = Vec::with_capacity(len / 2);
    let mut i = off;
    // stereo: take the left channel; mono: every sample
    let stride = if channels == 2 { 4 } else { 2 };
    while i + 1 < off + len {
        let s = i16::from_le_bytes([bytes[i], bytes[i + 1]]);
        samples.push(s);
        i += stride;
    }
    if samples.is_empty() {
        return Err("empty data chunk".to_string());
    }
    *AUDIO_SOURCE.get_or_init(|| Mutex::new(None)).lock().unwrap() =
        Some(PcmSource { data: samples, cursor: 0 });
    Ok(())
}

pub fn audio_source_remaining() -> u32 {
    let Some(m) = AUDIO_SOURCE.get() else { return 0 };
    let g = m.lock().unwrap();
    g.as_ref().map_or(0, |s| (s.data.len() - s.cursor) as u32)
}

/// Consume the next source sample (None when no WAV is loaded or it is
/// exhausted — callers fall back to their synthetic generator).
pub fn audio_source_next() -> Option<i16> {
    let mut g = AUDIO_SOURCE.get()?.lock().unwrap();
    let src = g.as_mut()?;
    if src.cursor >= src.data.len() { return None; }
    let s = src.data[src.cursor];
    src.cursor += 1;
    Some(s)
}

/// Hard cap on the TX capture FIFO: a guest streaming I2S TX with no JS
/// consumer draining must not grow this without bound (2 MiB of u16).
/// Newest samples drop past the cap (head preserved for comparison).
const AUDIO_CAPTURE_MAX: usize = 1 << 20;

pub fn audio_capture_push(v: u16) {
    let q = AUDIO_CAPTURE.get_or_init(|| Mutex::new(Vec::new()));
    let mut g = q.lock().unwrap();
    if g.len() < AUDIO_CAPTURE_MAX {
        g.push(v);
    }
}

pub fn audio_take_capture() -> Vec<u16> {
    AUDIO_CAPTURE.get().map_or(Vec::new(), |m| std::mem::take(&mut *m.lock().unwrap()))
}

static AUDIO_SOURCE: OnceLock<Mutex<Option<PcmSource>>> = OnceLock::new();
static AUDIO_CAPTURE: OnceLock<Mutex<Vec<u16>>> = OnceLock::new();
pub(crate) fn audio_buses_ready() -> bool {
    AUDIO_SOURCE.get().is_some() && AUDIO_CAPTURE.get().is_some()
}

// ── ADC channel-value injection (JS hardware layer plumbing) ───────────────
// A global override table, not per-Adc-instance state: JS can set/clear a
// channel value at any time (unlike spi_tap/i2c_register_slave, which must
// run before init() because Spi/I2c snapshot their device list once at
// construction — see docs/components.md). Adc::start_conversion checks this
// before falling back to its synthetic temp/vref/vbat/random logic.
static ADC_OVERRIDES: OnceLock<Mutex<std::collections::HashMap<(String, u32), u32>>> = OnceLock::new();

fn adc_overrides() -> &'static Mutex<std::collections::HashMap<(String, u32), u32>> {
    ADC_OVERRIDES.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}
pub fn adc_set_override(peripheral: &str, channel: u32, value: u32) {
    adc_overrides().lock().unwrap().insert((peripheral.to_string(), channel), value & 0xFFF);
}
pub fn adc_clear_override(peripheral: &str, channel: u32) {
    adc_overrides().lock().unwrap().remove(&(peripheral.to_string(), channel));
}
pub fn adc_get_override(peripheral: &str, channel: u32) -> Option<u32> {
    adc_overrides().lock().unwrap().get(&(peripheral.to_string(), channel)).copied()
}

// ── ADC DMA staging (EOC-triggered half-words) ───────────────────────────
// When an ADC's CR2 DMA bit is set, each completed conversion stages one
// 12-bit sample here for the DMA driver (emulator.js wProcessDma drains it
// into the guest buffer the armed DMA stream points at; native tests drain
// it directly). Bounded like a real DMA FIFO: past 64 samples the oldest
// is dropped and counted as overrun-adjacent (no fake IRQ — OVR semantics
// stay on the ADC's own SR bit 5 path).
static ADC_DMA_QUEUE: OnceLock<Mutex<std::collections::VecDeque<u16>>> = OnceLock::new();

fn adc_dma_queue() -> &'static Mutex<std::collections::VecDeque<u16>> {
    ADC_DMA_QUEUE.get_or_init(|| Mutex::new(std::collections::VecDeque::new()))
}
pub fn adc_stage_dma(sample: u32) {
    let mut q = adc_dma_queue().lock().unwrap();
    if q.len() >= 64 {
        q.pop_front();
    }
    q.push_back((sample & 0xFFF) as u16);
}
pub fn adc_take_dma() -> Vec<u16> {
    adc_dma_queue().lock().unwrap().drain(..).collect()
}

// ── SPI bus taps (JS hardware layer plumbing) ──────────────────────────────
// Event word layout: bit 31 = CS edge event, bit 30 = asserted (1) when CS
// is a CS event, bit 29 = DC level (1 = data) when the tap has a DC pin,
// bits 7..0 = the shifted byte. Byte and CS events interleave in the order
// the controller produced them.
static SPI_TAP_EVENTS: OnceLock<Mutex<std::collections::HashMap<String, Vec<u32>>>> = OnceLock::new();
static SPI_TAP_MISO: OnceLock<Mutex<std::collections::HashMap<String, std::collections::VecDeque<u8>>>> = OnceLock::new();

fn spi_tap_events() -> &'static Mutex<std::collections::HashMap<String, Vec<u32>>> {
    SPI_TAP_EVENTS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}
fn spi_tap_miso() -> &'static Mutex<std::collections::HashMap<String, std::collections::VecDeque<u8>>> {
    SPI_TAP_MISO.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

pub fn spi_tap_push_byte(peri: &str, v: u32) {
    // Preserve DC (bit 29), tap index (bits 28:24), legacy facade DC
    // (bit 9) and the data byte (bits 7:0).
    spi_tap_events().lock().unwrap().entry(peri.to_string()).or_default().push(v & 0x3FFF_02FF);
}
pub fn spi_tap_push_cs(peri: &str, asserted: bool, tap_idx: u32) {
    let e = 0x8000_0000u32 | (if asserted { 1 << 30 } else { 0 }) | ((tap_idx & 0x1F) << 24);
    spi_tap_events().lock().unwrap().entry(peri.to_string()).or_default().push(e);
}
pub fn spi_tap_take_events(peri: &str) -> Vec<u32> {
    spi_tap_events().lock().unwrap().get_mut(peri).map(std::mem::take).unwrap_or_default()
}
/// Retention bound for every host-pushed tap RX queue below (SPI MISO,
/// per-address I2C RX, FSMC tap data): 64KiB per queue, drop-newest past
/// the cap (the fad6581 audio-FIFO precedent). Host pushes are driven by
/// JS hardware layers that drain as the guest reads; a queue that grows
/// past this is a host/guest wiring bug, and bounding it keeps a runaway
/// host loop from ballooning the wasm heap for the life of the page.
pub(crate) const TAP_RX_QUEUE_CAP: usize = 1 << 16;

pub fn spi_tap_miso_push(peri: &str, bytes: &[u8]) {
    let mut m = spi_tap_miso().lock().unwrap();
    let q = m.entry(peri.to_string()).or_default();
    let room = TAP_RX_QUEUE_CAP.saturating_sub(q.len());
    q.extend(bytes.iter().copied().take(room));
}
/// Drop stale queued MISO bytes for one peripheral without touching
/// registrations (F1 `clearRx` parity). Pair with `spi_push_miso`: clear
/// at transfer start, then prefill the computed response. NOTE the
/// structural limit this does NOT lift: the engine pops MISO
/// synchronously per DR write DURING `cpu.step`, while JS tap handlers
/// only run after the step — a prefill always lands one transfer late
/// for single-step transactions. Protocol work (SD block reads) belongs
/// in a model-side device (see `ext_devices/sd_card.rs`), which answers
/// in the same transfer like SpiFlash.
pub fn spi_tap_miso_clear(peri: &str) {
    spi_tap_miso().lock().unwrap().remove(peri);
}
pub(crate) fn spi_tap_miso_pop(peri: &str) -> u8 {
    spi_tap_miso().lock().unwrap().get_mut(peri).and_then(|q| q.pop_front()).unwrap_or(0xFF)
}

// ── I2C bus taps (JS hardware layer plumbing) ─────────────────────────────
// The TX queue carries u32 events: bit31 = boundary event (bit30 = 1 START /
// 0 STOP), otherwise the low byte is one master-write byte. START/STOP let
// the JS device parser find transaction group boundaries (SSD1306 needs
// them: a data group's length is only terminated by STOP).
static I2C_TAP_TX: OnceLock<Mutex<std::collections::HashMap<String, Vec<u32>>>> = OnceLock::new();
/// RX queues keyed by (peripheral, slave address); address 0xFF is the
/// legacy per-bus queue (`i2c_push_rx` without an address). Per-address
/// queues keep one slave's chunk fill from being served to another slave
/// on the same bus (observed: slave B's read returned slave A's leftover
/// bytes). A tap read pops its own address queue first, then legacy.
static I2C_TAP_RX: OnceLock<Mutex<std::collections::HashMap<(String, u8), std::collections::VecDeque<u8>>>> = OnceLock::new();
pub(crate) const I2C_TAP_LEGACY_ADDR: u8 = 0xFF;
/// Per-(peripheral,address) count of front RX-queue bytes that are stale
/// leftovers of a finished transaction (facade chunk fills the guest
/// never read). Marked at STOP (everything queued by then belongs to the
/// finished transaction), decremented as pops consume them, and
/// discarded at the next read address phase — host prefills pushed AFTER
/// the STOP sit behind the stale segment and survive (prefill contract).
static I2C_TAP_RX_STALE: OnceLock<Mutex<std::collections::HashMap<(String, u8), usize>>> = OnceLock::new();

fn i2c_tap_tx() -> &'static Mutex<std::collections::HashMap<String, Vec<u32>>> {
    I2C_TAP_TX.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}
fn i2c_tap_rx() -> &'static Mutex<std::collections::HashMap<(String, u8), std::collections::VecDeque<u8>>> {
    I2C_TAP_RX.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}
fn i2c_tap_rx_stale() -> &'static Mutex<std::collections::HashMap<(String, u8), usize>> {
    I2C_TAP_RX_STALE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}
fn i2c_rx_key(peri: &str, addr: u8) -> (String, u8) {
    (peri.to_string(), addr)
}

pub fn i2c_tap_push_tx(peri: &str, v: u8) {
    i2c_tap_tx().lock().unwrap().entry(peri.to_string()).or_default().push(v as u32);
}
pub fn i2c_tap_push_event(peri: &str, ev: u32) {
    i2c_tap_tx().lock().unwrap().entry(peri.to_string()).or_default().push(ev);
}
pub fn i2c_tap_take_tx(peri: &str) -> Vec<u32> {
    i2c_tap_tx().lock().unwrap().get_mut(peri).map(std::mem::take).unwrap_or_default()
}

/// Drain every protocol-tap queue (I2C TX/RX, SPI events/MISO) plus the
/// deferred fault channels, WITHOUT touching device registrations.
/// Reset hygiene for `emu.reset()`: stale bus events observed before a
/// reset must not leak into the fresh run (a leftover START edge would
/// otherwise open a phantom transaction), and a latched fault flag must
/// not survive it. Unlike `reset_globals` this keeps the registered
/// devices — the instance keeps running with the same wiring.
pub fn drain_tap_queues() {
    i2c_tap_tx().lock().unwrap().clear();
    i2c_tap_rx().lock().unwrap().clear();
    i2c_tap_rx_stale().lock().unwrap().clear();
    spi_tap_events().lock().unwrap().clear();
    spi_tap_miso().lock().unwrap().clear();
    clear_fault_channels();
}
pub fn i2c_tap_rx_push(peri: &str, bytes: &[u8]) {
    i2c_tap_rx_push_addr(peri, I2C_TAP_LEGACY_ADDR, bytes);
}
pub fn i2c_tap_rx_push_addr(peri: &str, addr: u8, bytes: &[u8]) {
    let mut m = i2c_tap_rx().lock().unwrap();
    let q = m.entry(i2c_rx_key(peri, addr)).or_default();
    let room = TAP_RX_QUEUE_CAP.saturating_sub(q.len());
    q.extend(bytes.iter().copied().take(room));
}
/// Pop one byte for the slave at `addr`: its own queue first, then the
/// legacy per-bus queue (single-device callers that push without an
/// address keep working unchanged).
pub(crate) fn i2c_tap_rx_pop(peri: &str, addr: u8) -> u8 {
    let (b, src) = {
        let mut m = i2c_tap_rx().lock().unwrap();
        let own = m.get_mut(&i2c_rx_key(peri, addr)).and_then(|q| q.pop_front());
        match own {
            Some(v) => (Some(v), addr),
            None => (m.get_mut(&i2c_rx_key(peri, I2C_TAP_LEGACY_ADDR)).and_then(|q| q.pop_front()),
                       I2C_TAP_LEGACY_ADDR),
        }
    };
    if b.is_some() {
        // Decrement the stale segment of the queue the byte came from.
        if let Some(s) = i2c_tap_rx_stale().lock().unwrap().get_mut(&i2c_rx_key(peri, src)) {
            if *s > 0 { *s -= 1; }
        }
    }
    b.unwrap_or(0xFF)
}
/// Mark every currently queued byte for `addr` (and the legacy queue —
/// legacy bytes carry no address, so a STOP anywhere retires them) as
/// stale (called at STOP): facade chunk fills the guest never read
/// belong to the finished transaction. Host prefills pushed AFTER the
/// STOP append behind the stale segment and are preserved by
/// `i2c_tap_rx_clear_stale`.
pub(crate) fn i2c_tap_rx_mark_stale(peri: &str, addr: u8) {
    for a in [addr, I2C_TAP_LEGACY_ADDR] {
        let len = i2c_tap_rx().lock().unwrap().get(&i2c_rx_key(peri, a)).map(|q| q.len()).unwrap_or(0);
        i2c_tap_rx_stale().lock().unwrap().insert(i2c_rx_key(peri, a), len);
        if a == I2C_TAP_LEGACY_ADDR { break; }
    }
}
/// Discard the stale front segments (see `i2c_tap_rx_mark_stale`).
/// Called at each read address phase before the request marker fires.
pub(crate) fn i2c_tap_rx_clear_stale(peri: &str, addr: u8) {
    for a in [addr, I2C_TAP_LEGACY_ADDR] {
        let key = i2c_rx_key(peri, a);
        let stale = i2c_tap_rx_stale().lock().unwrap().get(&key).copied().unwrap_or(0);
        if stale > 0 {
            if let Some(q) = i2c_tap_rx().lock().unwrap().get_mut(&key) {
                let n = stale.min(q.len());
                q.drain(..n);
            }
            i2c_tap_rx_stale().lock().unwrap().insert(key, 0);
        }
        if a == I2C_TAP_LEGACY_ADDR { break; }
    }
}
/// True when the JS tap queues for `peri`/`addr` hold no bytes (absent
/// == empty; both the address queue and the legacy queue are consulted).
/// Master-receiver clock-stretch decisions query this BEFORE pulling: an
/// empty queue at pull time means the JS fill has not landed yet (facade
/// drains taps between execute() calls), so the peripheral defers RXNE
/// (silicon stretches SCL) instead of serving a phantom 0xFF as byte 0.
pub(crate) fn i2c_tap_rx_is_empty(peri: &str, addr: u8) -> bool {
    let m = i2c_tap_rx().lock().unwrap();
    let own_empty = m.get(&i2c_rx_key(peri, addr)).map(|q| q.is_empty()).unwrap_or(true);
    let legacy_empty = m.get(&i2c_rx_key(peri, I2C_TAP_LEGACY_ADDR)).map(|q| q.is_empty()).unwrap_or(true);
    own_empty && legacy_empty
}
/// Drop queued-but-unconsumed tap bytes for `peri`/`addr` (and legacy).
pub(crate) fn i2c_tap_rx_clear(peri: &str, addr: u8) {
    let mut m = i2c_tap_rx().lock().unwrap();
    if let Some(q) = m.get_mut(&i2c_rx_key(peri, addr)) {
        q.clear();
    }
    if addr != I2C_TAP_LEGACY_ADDR {
        if let Some(q) = m.get_mut(&i2c_rx_key(peri, I2C_TAP_LEGACY_ADDR)) {
            q.clear();
        }
    }
}

// ── FSMC bank taps (JS memory-mapped device plumbing) ─────────────────────
// Each access is TWO event words, so the JS device sees the address as well
// as the value (an 8080-mode display decodes one address line as RS/DC —
// command vs pixel data — so the offset is what distinguishes them):
//   word0: bit31 = 1 write / 0 read, bits 30..0 = byte offset in the bank
//   word1: value written, or value returned on a read
// Reads are answered from FSMC_TAP_DATA, a JS-pushed queue (`fsmc_push_data`)
// analogous to the SPI tap's MISO queue; an empty queue reads back 0.
static FSMC_TAP_EVENTS: OnceLock<Mutex<std::collections::HashMap<usize, Vec<u32>>>> = OnceLock::new();
static FSMC_TAP_DATA: OnceLock<Mutex<std::collections::HashMap<usize, std::collections::VecDeque<u32>>>> = OnceLock::new();

fn fsmc_tap_events() -> &'static Mutex<std::collections::HashMap<usize, Vec<u32>>> {
    FSMC_TAP_EVENTS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}
fn fsmc_tap_data() -> &'static Mutex<std::collections::HashMap<usize, std::collections::VecDeque<u32>>> {
    FSMC_TAP_DATA.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

pub(crate) fn fsmc_tap_push(bank: usize, write: bool, offset: u32, value: u32) {
    let hdr = (offset & 0x7FFF_FFFF) | if write { 1 << 31 } else { 0 };
    let mut m = fsmc_tap_events().lock().unwrap();
    let q = m.entry(bank).or_default();
    q.push(hdr);
    q.push(value);
}
pub fn fsmc_tap_take_events(bank: usize) -> Vec<u32> {
    fsmc_tap_events().lock().unwrap().get_mut(&bank).map(std::mem::take).unwrap_or_default()
}
pub fn fsmc_tap_data_push(bank: usize, values: &[u32]) {
    let mut m = fsmc_tap_data().lock().unwrap();
    let q = m.entry(bank).or_default();
    let room = TAP_RX_QUEUE_CAP.saturating_sub(q.len());
    q.extend(values.iter().copied().take(room));
}
pub(crate) fn fsmc_tap_data_pop(bank: usize) -> u32 {
    fsmc_tap_data().lock().unwrap().get_mut(&bank)
        .and_then(|q| q.pop_front())
        .unwrap_or(0)
}

// ── "this register read is coming from the DMA engine" ────────────────────
// Set around the peripheral-side reads the DMA driver issues. A peripheral
// register read is otherwise indistinguishable from a CPU load, but for a
// STREAMING peripheral the difference is the whole point: the DMA drains at
// bus rate and cannot overrun, while a CPU polling loop is far too slow and
// does. DCMI reads it in its DR handler.
static DMA_READ_ACTIVE: AtomicBool = AtomicBool::new(false);
pub fn set_dma_read_active(v: bool) { DMA_READ_ACTIVE.store(v, Ordering::Relaxed); }
pub(crate) fn dma_read_active() -> bool { DMA_READ_ACTIVE.load(Ordering::Relaxed) }

// ── DCMI frame source (JS camera sensor plumbing) ─────────────────────────
static DCMI_FRAME: OnceLock<Mutex<Option<(u32, u32, Vec<u8>)>>> = OnceLock::new();
pub fn dcmi_feed_frame(w: u32, h: u32, pixels: &[u8]) {
    *DCMI_FRAME.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some((w, h, pixels.to_vec()));
}
pub(crate) fn dcmi_frame() -> Option<(u32, u32, Vec<u8>)> {
    DCMI_FRAME.get()?.lock().unwrap().clone()
}
pub fn dcmi_clear() {
    if let Some(m) = DCMI_FRAME.get() {
        *m.lock().unwrap() = None;
    }
}
// ── DCMI pin-sync harness levels (VSYNC/HSYNC/PCLK) ──────────────────────
// The camera's sync lines, driven by the JS hardware layer (or tests):
// VSYNC high = sensor in-frame (CAPTURE-rising with VSYNC high loads
// immediately = free-run default); HSYNC high = line-valid (low holds
// pixels = horizontal blanking); PCLK divider scales pixels-per-tick.
// Defaults (true, true, 1) reproduce the old free-run behavior exactly.
static DCMI_SYNC_VSYNC: AtomicBool = AtomicBool::new(true);
static DCMI_SYNC_HSYNC: AtomicBool = AtomicBool::new(true);
static DCMI_PCLK_DIV: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
pub(crate) fn dcmi_sync_vsync() -> bool { DCMI_SYNC_VSYNC.load(Ordering::Relaxed) }
fn dcmi_sync_hsync() -> bool { DCMI_SYNC_HSYNC.load(Ordering::Relaxed) }
fn dcmi_pclk_div() -> u32 { DCMI_PCLK_DIV.load(Ordering::Relaxed).max(1) }
/// Harness = the camera: drive VSYNC/HSYNC levels (rising VSYNC edge loads
/// an armed capture) and the PCLK divider. Returns nothing; the DCMI slot
/// picks the levels up on its next tick/write.
pub fn dcmi_set_sync(vsync: bool, hsync: bool, pclk_div: u32) {
    let prev_vsync = DCMI_SYNC_VSYNC.swap(vsync, Ordering::Relaxed);
    DCMI_SYNC_HSYNC.store(hsync, Ordering::Relaxed);
    DCMI_PCLK_DIV.store(pclk_div.max(1), Ordering::Relaxed);
    // Rising VSYNC edge: deliver to the armed capture (if any).
    if vsync && !prev_vsync {
        let sys = crate::sys();
        for slot in &sys.p.peripherals {
            let mut b = slot.peripheral.borrow_mut();
            if let Some(d) = b.as_any_mut().downcast_mut::<crate::peripherals::dcmi::Dcmi>() {
                d.vsync_edge();
                // Mirror the levels into the slot too (writes/ticks read
                // the slot copy; the globals are the handoff).
                d.set_sync_levels(hsync, pclk_div.max(1));
            }
        }
    } else {
        // Level-only change: still mirror into the slot.
        let sys = crate::sys();
        for slot in &sys.p.peripherals {
            let mut b = slot.peripheral.borrow_mut();
            if let Some(d) = b.as_any_mut().downcast_mut::<crate::peripherals::dcmi::Dcmi>() {
                d.set_sync_levels(hsync, pclk_div.max(1));
            }
        }
    }
}

pub struct WasmSystem {
    pub p: Rc<Peripherals>,
    pending_dma: RefCell<Vec<DmaTransfer>>,
    /// MDMA linked-list descriptor fetches queued by the MDMA ISR-read
    /// latch (peripherals/mdma.rs): a peripheral cannot read guest RAM,
    /// so the fetch is staged here and drained by whoever owns memory —
    /// the CPU core's `service_sync_dma` (read_range) in cpu runs, or a
    /// test closure in model-only tests. Entries: (channel, LAR).
    mdma_link_fetches: RefCell<Vec<(usize, u32)>>,
    /// Deferred master->slave timer trigger pulses (master names). TIM
    /// advance() runs with its slot borrow held, so TRGO routing cannot
    /// touch other slots inline — pulses queue here and drain at the end
    /// of the system tick, after all slot borrows are released.
    pending_triggers: RefCell<Vec<String>>,
}

#[cfg(test)]
pub fn test_dummy_system() -> ::std::rc::Rc<crate::system::System> {
    use crate::ext_devices::ExtDevices;
    use crate::peripherals::Peripherals;
    let gpio = GpioPorts::default();
    // Empty ext devices: keeps tests independent of the global (shared,
    // Rc<RefCell>-based) device list, whose cross-thread borrows race when
    // tests run in parallel (see bug fix 2026-08-10).
    let empty = ExtDevices::default();
    let p = Rc::new(Peripherals::new_wasm(gpio, &empty));
    ::std::rc::Rc::new(WasmSystem { p, pending_dma: RefCell::new(Vec::new()), mdma_link_fetches: RefCell::new(Vec::new()), pending_triggers: RefCell::new(Vec::new()) })
}

/// Like `test_dummy_system` but with a caller-supplied device list, for
/// tests that need a peripheral actually bound to an ext device (the
/// binding happens once, at construction).
#[cfg(test)]
pub fn test_system_with(ext: &crate::ext_devices::ExtDevices) -> ::std::rc::Rc<crate::system::System> {
    use crate::peripherals::Peripherals;
    let p = Rc::new(Peripherals::new_wasm(GpioPorts::default(), ext));
    ::std::rc::Rc::new(WasmSystem { p, pending_dma: RefCell::new(Vec::new()), mdma_link_fetches: RefCell::new(Vec::new()), pending_triggers: RefCell::new(Vec::new()) })
}

pub fn test_system_with_peripherals(p: crate::peripherals::Peripherals) -> ::std::rc::Rc<crate::system::System> {
    ::std::rc::Rc::new(WasmSystem {
        p: Rc::new(p),
        pending_dma: RefCell::new(Vec::new()),
        mdma_link_fetches: RefCell::new(Vec::new()),
        pending_triggers: RefCell::new(Vec::new()),
    })
}

#[cfg(test)]
pub fn dummy_gpio() -> crate::peripherals::gpio::GpioPorts {
    crate::peripherals::gpio::GpioPorts::default()
}

impl WasmSystem {
    pub fn new() -> Self {
        let gpio = GpioPorts::default();
        let ext = get_ext_devices().lock().unwrap();
        let p = Rc::new(Peripherals::new_wasm(gpio, &*ext));
        drop(ext);
        Self::register_software_spis(&p);
        WasmSystem { p, pending_dma: RefCell::new(Vec::new()), mdma_link_fetches: RefCell::new(Vec::new()), pending_triggers: RefCell::new(Vec::new()) }
    }

    pub fn new_svd(svd_xml: &str) -> Self {
        let gpio = GpioPorts::default();
        let ext = get_ext_devices().lock().unwrap();
        let p = Rc::new(Peripherals::from_svd(svd_xml, gpio, &*ext));
        drop(ext);
        Self::register_software_spis(&p);
        WasmSystem { p, pending_dma: RefCell::new(Vec::new()), mdma_link_fetches: RefCell::new(Vec::new()), pending_triggers: RefCell::new(Vec::new()) }
    }

    fn register_software_spis(p: &Peripherals) {
        use crate::peripherals::sw_spi::{SoftwareSpi, SoftwareSpiConfig};
        let configs = get_software_spi_configs().lock().unwrap();
        let ext_devices = get_ext_devices().lock().unwrap();
        for (name, cs, clk, miso, mosi) in configs.iter() {
            let config = SoftwareSpiConfig {
                name: name.clone(),
                cs: cs.clone(),
                clk: clk.clone(),
                miso: miso.clone(),
                mosi: mosi.clone(),
            };
            SoftwareSpi::register(config, &mut p.gpio.borrow_mut(), &ext_devices);
        }
    }

    pub fn queue_dma_transfer(&self, t: DmaTransfer) {
        self.pending_dma.borrow_mut().push(t);
    }

    /// Queue one master timer's TRGO pulse for end-of-tick routing.
    pub fn queue_trigger(&self, master: String) {
        self.pending_triggers.borrow_mut().push(master);
    }

    /// Drain queued TRGO pulses, routing each to slaved timers. Runs at the
    /// end of the system tick with no slot borrows held.
    pub fn drain_triggers(&self) {
        let masters: Vec<String> = self.pending_triggers.borrow_mut().drain(..).collect();
        for m in masters {
            crate::peripherals::tim::route_trgo(self, &m);
        }
    }

    pub fn pending_dma_count(&self) -> usize {
        self.pending_dma.borrow().len()
    }

    /// Is a queued DMA transfer aimed at a peripheral register inside
    /// `[start, end)`? A streaming peripheral uses this to tell "the DMA is
    /// my consumer" from "the CPU is polling me", which are very different
    /// flow-control situations — see the DCMI tick.
    pub fn dma_pending_for_range(&self, start: u32, end: u32) -> bool {
        self.pending_dma.borrow().iter()
            .any(|t| t.peripheral && t.peri_addr >= start && t.peri_addr < end)
    }

    pub fn take_pending_dma_transfer(&self, index: usize) -> Option<DmaTransfer> {
        let mut pending = self.pending_dma.borrow_mut();
        if index < pending.len() {
            Some(pending.remove(index))
        } else {
            None
        }
    }

    /// Atomically remove and return the oldest queued DMA transfer iff it is
    /// a pure memory-to-memory move (MemCopy direction, no peripheral side).
    /// The CPU core drains these synchronously right after the guest's EN
    /// store, so polling firmware observes completion (data + TCIF/HTIF)
    /// without waiting for the JS driver round-trip. Peripheral-involving
    /// transfers always stay staged for the driver (it owns the data path).
    pub fn take_memcopy_dma_transfer(&self) -> Option<DmaTransfer> {
        let mut pending = self.pending_dma.borrow_mut();
        match pending.first() {
            Some(t) if t.direction == DmaDir::MemCopy && !t.peripheral => Some(pending.remove(0)),
            _ => None,
        }
    }

    /// `slot` is the GLOBAL completion slot (DMA1 0..8, DMA2 8..16,
    /// MDMA 16..32, BDMA 32..40 — see DMA_SLOTS), as carried by
    /// `DmaTransfer.stream_idx` and echoed back by the JS/core driver
    /// via `dma_set_completed`.
    /// Queue one MDMA linked-list descriptor fetch (channel, LAR).
    /// Called by the MDMA latch at block end (BRC exhausted, LAR != 0);
    /// drained by the memory owner (core service_sync_dma / tests).
    pub fn queue_mdma_link_fetch(&self, channel: usize, lar: u32) {
        self.mdma_link_fetches.borrow_mut().push((channel, lar));
        set_mdma_link_pending(true);
    }

    pub fn mdma_link_fetch_count(&self) -> usize {
        self.mdma_link_fetches.borrow().len()
    }

    /// Drain queued MDMA descriptor fetches, reading each 36-byte
    /// descriptor (RM0435: TCR, BNDTR, SAR, DAR, BRUR, LAR, TBR, MAR,
    /// MDR at LAR+0x00..0x20) through `read_mem` — the caller owns
    /// guest RAM (the core passes FlatMemory::read_range; model-only
    /// tests pass a closure over a host buffer). A failed read latches
    /// the MDMA link-data error (TEIF/TELD) instead of staging
    /// garbage. Returns the number of fetches handled.
    pub fn drain_mdma_link_fetches_with<F: FnMut(u32, &mut [u8]) -> bool>(&self, mut read_mem: F) -> usize {
        let fetches: Vec<(usize, u32)> = self.mdma_link_fetches.borrow_mut().drain(..).collect();
        let n = fetches.len();
        for (c, lar) in fetches {
            let mut buf = [0u8; 36];
            if read_mem(lar, &mut buf) {
                let mut w = [0u32; 9];
                for i in 0..9 {
                    w[i] = u32::from_le_bytes([buf[i * 4], buf[i * 4 + 1], buf[i * 4 + 2], buf[i * 4 + 3]]);
                }
                crate::peripherals::mdma::mdma_apply_link_desc(self, c, &w);
            } else {
                crate::peripherals::mdma::mdma_link_fetch_failed(self, c);
            }
        }
        if self.mdma_link_fetches.borrow().is_empty() {
            set_mdma_link_pending(false);
        }
        n
    }

    pub fn mark_dma_completed(&self, slot: usize, _success: bool) {
        if slot < DMA_SLOTS {
            DMA_COMPLETED[slot].store(true, Ordering::Release);
        }
        // Fire NVIC interrupt FIRST (consumes the finished transfer's
        // stage-time info). The TC fan-out below may CIRC-requeue,
        // which re-arms fresh intr info for the NEXT completion —
        // consuming after the flip would eat that re-arm and the
        // second TC would never pend.
        if slot < DMA_SLOTS {
            let irq = DMA_STREAM_IRQ[slot].swap(-1, Ordering::Acquire);
            if irq >= 0 {
                let flags = DMA_STREAM_FLAGS[slot].swap(0, Ordering::Acquire);
                if flags & 0x7 != 0 {
                    self.p.nvic.borrow_mut().set_intr_pending(irq);
                }
            }
        }
        // Double-buffer target flip (DBM): silicon swaps M0/M1 at terminal
        // count, so the CT bit the guest reads after TC points at the NEXT
        // buffer. Non-DBM streams ignore the flip (CT reads M0). The
        // same fan-out settles F1/F4 CIRC (reload + re-stage); each
        // Dma self-guards on slot ownership (dma.rs), MDMA/BDMA
        // slots (>=16) match no F1/F4 controller and return.
        for pslot in &self.p.peripherals {
            let mut b = pslot.peripheral.borrow_mut();
            if let Some(d) = b.as_any_mut().downcast_mut::<crate::peripherals::dma::Dma>() {
                d.flip_stream_target(self, slot);
            }
        }
    }

    pub fn dma_check_completion(&self, stream_idx: usize) -> bool {
        if stream_idx < DMA_SLOTS {
            DMA_COMPLETED[stream_idx].swap(false, Ordering::Acquire)
        } else {
            false
        }
    }

    pub fn tick(&self) {
        let p = self.p.clone();
        for slot in &p.peripherals {
            slot.peripheral.borrow_mut().tick(self);
        }
        self.drain_triggers();
        crate::peripherals::can::arbitrate_bus(self);
        p.nvic.borrow_mut().maybe_set_systick_intr_pending();
        // Phase 2: CPU2's SysTick fire state lives in nvic2 — tick it
        // too (a no-op while unarmed: one Option check).
        p.nvic2.borrow_mut().maybe_set_systick_intr_pending();
    }

    pub fn addr_desc(&self, addr: u32) -> String {
        self.p.addr_desc(addr)
    }
}

pub type System = WasmSystem;

// SAFETY: WasmSystem contains Rc<RefCell> peripherals and is single-system
// (SYS AtomicPtr). On wasm32-unknown-unknown the module is single-threaded
// — Send/Sync are never exercised. wasm-bindgen requires them for exported
// types, so we assert unsafely. Native `cargo test` (multi-threaded) is
// guarded by per-suite Mutex locks (CAN_TEST_LOCK, AUDIO_TEST_LOCK, etc.)
// to avoid `already borrowed` panics. Do not share WasmSystem across OS
// threads in a native build; use the WASM artifact for multi-instance.
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for WasmSystem {}
#[cfg(target_arch = "wasm32")]
unsafe impl Send for WasmSystem {}
#[cfg(not(target_arch = "wasm32"))]
unsafe impl Sync for WasmSystem {}
#[cfg(not(target_arch = "wasm32"))]
unsafe impl Send for WasmSystem {}

#[cfg(test)]
mod audio_tests {
    use super::*;

    // AUDIO_SOURCE / AUDIO_CAPTURE are process-global (the model is
    // single-system), so audio tests must run serially.
    static AUDIO_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    pub fn make_pcm16_wav(samples: &[i16], channels: u16) -> Vec<u8> {
        let data_len = samples.len() * 2 * channels as usize;
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
        w.extend_from_slice(b"WAVE");
        w.extend_from_slice(b"fmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes()); // PCM
        w.extend_from_slice(&channels.to_le_bytes());
        w.extend_from_slice(&44100u32.to_le_bytes());
        w.extend_from_slice(&(44100 * 2 * channels as u32).to_le_bytes());
        w.extend_from_slice(&(2 * channels as u16).to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&(data_len as u32).to_le_bytes());
        for s in samples {
            for _ in 0..channels {
                w.extend_from_slice(&s.to_le_bytes());
            }
        }
        w
    }

    #[test]
    fn wav_parse_mono_pcm16() {
        let _g = AUDIO_TEST_LOCK.lock().unwrap();
        audio_clear();
        let src: Vec<i16> = (0..8).map(|i| i * 100 + 1).collect();
        let wav = make_pcm16_wav(&src, 1);
        assert!(audio_load_wav(&wav).is_ok());
        assert_eq!(audio_source_remaining(), 8);
        for (i, s) in src.iter().enumerate() {
            assert_eq!(audio_source_next(), Some(*s), "sample {i}");
        }
        assert_eq!(audio_source_next(), None);
        assert_eq!(audio_source_remaining(), 0);
    }

    #[test]
    fn wav_stereo_downmix_takes_left() {
        let _g = AUDIO_TEST_LOCK.lock().unwrap();
        audio_clear();
        let wav = make_pcm16_wav(&[7, 99], 2);
        assert!(audio_load_wav(&wav).is_ok());
        assert_eq!(audio_source_next(), Some(7));
        assert_eq!(audio_source_next(), Some(99));
    }

    #[test]
    fn wav_rejects_garbage_and_bad_format() {
        let _g = AUDIO_TEST_LOCK.lock().unwrap();
        audio_clear();
        assert!(audio_load_wav(b"nope").is_err());
        let mut wav = make_pcm16_wav(&[1, 2, 3], 1);
        wav[20] = 3; // corrupt audio format -> not PCM
        assert!(audio_load_wav(&wav).is_err());
    }

    #[test]
    fn capture_fifo_roundtrip() {
        let _g = AUDIO_TEST_LOCK.lock().unwrap();
        audio_clear();
        assert_eq!(audio_take_capture(), Vec::<u16>::new());
        audio_capture_push(0x1234);
        audio_capture_push(0x5678);
        assert_eq!(audio_take_capture(), vec![0x1234, 0x5678]);
        assert_eq!(audio_take_capture(), Vec::<u16>::new());
    }
}

/// Clear the deferred fault channels without touching anything else.
/// The run loop consumes these, so a pended-but-unconsumed fault (a test
/// that faults deliberately, or a test killed mid-run) leaks into the next
/// test/instance and halts it at entry with op=0xDEAD. init_svd_for_test /
/// init_for_test call this; reset_globals covers the rest.
pub fn clear_fault_channels() {
    use std::sync::atomic::Ordering::Relaxed;
    MPU_FAULT_VALID.store(false, Relaxed);
    ALIGN_FAULT_VALID.store(false, Relaxed);
    BUS_FAULT_VALID.store(false, Relaxed);
}

// ── process-wide state reset ────────────────────────────────────────────────
/// Clear every process-lifetime global so a fresh emulator instance starts
/// clean.  Without this, creating a second instance in the same process is
/// broken in a subtle way: `ExtDevices` ACCUMULATES, and the peripheral
/// constructors use `find_*_device(name)`, which returns the FIRST match —
/// so instance 2 silently binds to instance 1's devices (measured: a regfile
/// seeded 0x22 read back 0x11 from the previous instance, and rtc_test hung
/// right after its first UART line when run after another firmware).
///
/// Call this BEFORE registering devices for a new instance (emulator.js does
/// it immediately after the wasm module is ready).  It is safe to call when
/// no instance exists — every table is lazily created.
pub fn reset_globals() {
    use std::sync::atomic::Ordering::Relaxed;
    if let Some(m) = EXT_DEVICES.get() { *m.lock().unwrap() = ExtDevices::default(); }
    if let Some(m) = SOFTWARE_SPI_CONFIGS.get() { m.lock().unwrap().clear(); }
    if let Some(m) = UART_OUTPUT.get() { m.lock().unwrap().clear(); }
    if let Some(m) = SPI_TAP_EVENTS.get() { m.lock().unwrap().clear(); }
    if let Some(m) = SPI_TAP_MISO.get() { m.lock().unwrap().clear(); }
    if let Some(m) = FSMC_TAP_EVENTS.get() { m.lock().unwrap().clear(); }
    if let Some(m) = FSMC_TAP_DATA.get() { m.lock().unwrap().clear(); }
    if let Some(m) = I2C_TAP_TX.get() { m.lock().unwrap().clear(); }
    if let Some(m) = I2C_TAP_RX.get() { m.lock().unwrap().clear(); }
    if let Some(m) = ADC_OVERRIDES.get() { m.lock().unwrap().clear(); }
    if let Some(m) = ADC_DMA_QUEUE.get() { m.lock().unwrap().clear(); }
    if let Some(m) = CAN_STAGED.get() { m.lock().unwrap().clear(); }
    crate::peripherals::rng::rng_clear_entropy();
    crate::peripherals::qspi::qspi_clear_flash();
    crate::peripherals::rtc::cal_accum_clear();
    // Trace harness: stop tracing AND drain the buffer. A test that
    // enables tracing must not leak PCs (or a live TRACE_ON) into the
    // next instance — an always-on trace grows TRACE_BUF unboundedly
    // and pays a lock+push per instruction forever.
    crate::cpu::trace_stop();
    crate::cpu::clear_trace();
    // DCMI camera sync levels back to free-run defaults (true, true, 1):
    // a harness-driven level (blanking/single-shot test) must not leak
    // into the next instance's capture. Direct stores (not dcmi_set_sync,
    // which would edge-deliver into the STALE system still installed).
    DCMI_SYNC_VSYNC.store(true, Relaxed);
    DCMI_SYNC_HSYNC.store(true, Relaxed);
    DCMI_PCLK_DIV.store(1, Relaxed);
    // Watchdog reset-cause bits are per-boot state: a fresh instance is a
    // fresh power-on, so stale IWDGRSTF/WWDGRSTF must not survive into it.
    // (Within one instance they persist until the firmware's RMVF write —
    // that path is untouched; this only covers instance turnover.)
    IWDG_RESET_FLAG.store(false, Relaxed);
    WWDG_RESET_FLAG.store(false, Relaxed);
    SFTRST_FLAG.store(false, Relaxed);
    if let Some(m) = AUDIO_SOURCE.get() { *m.lock().unwrap() = None; }
    if let Some(m) = AUDIO_CAPTURE.get() { m.lock().unwrap().clear(); }
    if let Some(m) = DCMI_FRAME.get() { *m.lock().unwrap() = None; }
    *FLASH_ERASE.lock().unwrap() = None;
    DMA_READ_ACTIVE.store(false, Relaxed);
    FLASH_PROGRAMMING.store(false, Relaxed);
    CLOCK_PPM.store(0, Relaxed);
    FLASH_ACR.store(0, Relaxed);
    WATCHDOG_RESET_EVENT.store(false, Relaxed);
    MPU_ENABLED.store(false, Relaxed);
    MPU_FAULT_VALID.store(false, Relaxed);
    ALIGN_FAULT_VALID.store(false, Relaxed);
    BUS_FAULT_VALID.store(false, Relaxed);
    MDMA_LINK_PENDING.store(false, Relaxed);
    UNALIGN_TRP.store(false, Relaxed);
    set_mpu_force_unpriv(false);
    CURRENT_PRIV.store(true, Relaxed);
    CURRENT_HFNMI.store(false, Relaxed);
    CURRENT_IPSR.store(0, Relaxed);
    CURRENT_CORE.store(0, Relaxed);
    ETH_TX_POLL.store(false, Relaxed);
    ETH_RX_POLL.store(false, Relaxed);
    ETH_TX_BUSY_UNTIL.store(0, Relaxed);
    ETH_RX_BUSY_UNTIL.store(0, Relaxed);
    ETH_COL_UNTIL.store(0, Relaxed);
    ETH_DMASR_MIRROR.store(0, Relaxed);
    MCO1_SRC_HZ.store(0, Relaxed);
    MCO1_SYSCLK_HZ.store(0, Relaxed);
    MCO1_DIV.store(1, Relaxed);
    MCO2_SRC_HZ.store(0, Relaxed);
    MCO2_SYSCLK_HZ.store(0, Relaxed);
    MCO2_DIV.store(1, Relaxed);
    MCO_GPIOA_MODER.store(0, Relaxed);
    MCO_GPIOA_AFRH.store(0, Relaxed);
    MCO_GPIOC_MODER.store(0, Relaxed);
    MCO_GPIOC_AFRH.store(0, Relaxed);
    ETH_TSTS.store(false, Relaxed);
    ETH_TX_PAUSE_UNTIL.store(0, Relaxed);
    ETH_DONE.store(0, Relaxed);
    ETH_TX_DESC_ADDR.store(0, Relaxed);
    ETH_RX_DESC_ADDR.store(0, Relaxed);
    for i in 0..DMA_SLOTS {
        DMA_COMPLETED[i].store(false, Relaxed);
        DMA_STREAM_IRQ[i].store(0, Relaxed);
        DMA_STREAM_FLAGS[i].store(0, Relaxed);
    }
    // NOTE: deliberately NOT resetting INSTRUCTION_COUNT here — peripherals
    // capture last_tick at construction; zeroing the global afterwards makes
    // elapsed = now.wrapping_sub(last_tick) enormous and breaks tick logic.
    // INSTRUCTION_COUNT.store(0, Relaxed);
    // Debug-halt is emulator session state, not peripheral state: a fresh
    // instance must not inherit a frozen clock from a previous test.
    crate::peripherals::dbgmcu::dbgmcu_set_halt(false);
}

#[cfg(test)]
mod tap_cap_tests {
    use super::*;

    // Retention caps (round-6 audit): every host-pushed tap RX queue
    // stops at TAP_RX_QUEUE_CAP (drop-newest). Unique peripheral/bank
    // keys isolate this test from parallel tests sharing the globals.
    #[test]
    fn tap_rx_queues_capped() {
        let over = TAP_RX_QUEUE_CAP + 100;
        // SPI MISO.
        spi_tap_miso_push("CAPTEST_SPI", &vec![0xABu8; over]);
        let mut n = 0;
        while spi_tap_miso_pop("CAPTEST_SPI") == 0xAB { n += 1; }
        assert_eq!(n, TAP_RX_QUEUE_CAP, "spi miso capped");
        // I2C per-address RX.
        i2c_tap_rx_push_addr("CAPTEST_I2C", 0x42, &vec![0xCDu8; over]);
        let mut n = 0;
        while i2c_tap_rx_pop("CAPTEST_I2C", 0x42) == 0xCD { n += 1; }
        assert_eq!(n, TAP_RX_QUEUE_CAP, "i2c rx capped");
        // FSMC tap data.
        fsmc_tap_data_push(77, &vec![0x1234_5678u32; over]);
        let mut n = 0;
        while fsmc_tap_data_pop(77) == 0x1234_5678 { n += 1; }
        assert_eq!(n, TAP_RX_QUEUE_CAP, "fsmc tap data capped");
    }
}
