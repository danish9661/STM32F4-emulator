use std::sync::atomic::{AtomicU64, AtomicBool, AtomicI32, AtomicU8, AtomicU32, Ordering};
use std::cell::{Cell, RefCell};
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

/// GPDMA linked-list fetch queued (peripherals/gpdma.rs latch): same
/// contract as MDMA_LINK_PENDING — the CPU run loop peeks once per
/// instruction and drains via `service_sync_dma`. The queue itself
/// is per-system (WasmSystem.gpdma_link_fetches).
static GPDMA_LINK_PENDING: AtomicBool = AtomicBool::new(false);
pub fn gpdma_link_pending() -> bool { GPDMA_LINK_PENDING.load(Ordering::Relaxed) }
pub(crate) fn set_gpdma_link_pending(v: bool) { GPDMA_LINK_PENDING.store(v, Ordering::Relaxed); }

/// AE3 mailbox-USB staged guest-RAM job queued (peripherals/alif_usb.rs
/// latch): the CPU run loop peeks this once per instruction (same class
/// as MDMA_LINK_PENDING) and drains via cpu/mem.rs `service_sync_dma`,
/// which owns guest RAM. The queue itself is per-system
/// (WasmSystem.alif_usb_jobs).
static ALIF_USB_JOB_PENDING: AtomicBool = AtomicBool::new(false);
pub fn alif_usb_job_pending() -> bool { ALIF_USB_JOB_PENDING.load(Ordering::Relaxed) }
pub(crate) fn set_alif_usb_job_pending(v: bool) { ALIF_USB_JOB_PENDING.store(v, Ordering::Relaxed); }

/// STM32 DWC2 host-DMA guest-RAM job queued (peripherals/usb.rs latch):
/// same contract as ALIF_USB_JOB_PENDING — the CPU run loop peeks once
/// per instruction and drains via `service_sync_dma`, which owns guest
/// RAM. The queue itself is per-system (WasmSystem.usb_host_dma_jobs).
static USB_HOST_DMA_PENDING: AtomicBool = AtomicBool::new(false);
pub fn usb_host_dma_pending() -> bool { USB_HOST_DMA_PENDING.load(Ordering::Relaxed) }
pub(crate) fn set_usb_host_dma_pending(v: bool) { USB_HOST_DMA_PENDING.store(v, Ordering::Relaxed); }

static WATCHDOG_RESET_EVENT: AtomicBool = AtomicBool::new(false);
// MPU master-enable latch (MPU_CTRL.ENABLE write). Level semantics follow
// the register: clearing ENABLE clears this. The driver halts while set —
// protection is not enforced, so running on would be silently wrong.
static MPU_ENABLED: AtomicBool = AtomicBool::new(false);
/// True while the guest holds MPU_CTRL.ENABLE (protection unmodeled).
pub fn is_mpu_enabled() -> bool { MPU_ENABLED.load(Ordering::Relaxed) }
pub fn set_mpu_enabled(v: bool) { MPU_ENABLED.store(v, Ordering::Release); }
// ARMv8-M mode latch (Cpu.v8m mirror): the SCB CCR read composes the
// v8-M RES1 bits (NONBASETHRDENA|STKALIGN) from it. Set by the
// set_v8m wasm export; cleared by Cpu::new and reset_globals.
static V8M_ACTIVE: AtomicBool = AtomicBool::new(false);
pub fn v8m_active() -> bool { V8M_ACTIVE.load(Ordering::Relaxed) }
pub fn set_v8m_active(v: bool) { V8M_ACTIVE.store(v, Ordering::Release); }
// SecureOnly tier latch (Cpu.secure_only mirror, S3): the PE resets
// Secure and never leaves it — no Non-secure state exists, so the SAU
// storage in the MPU model is live and `TT` reports the security half,
// but NOTHING is enforced (rsemu SecureOnly semantics; SecureFault
// belongs to the full-TrustZone tier, S4). Set by the set_secure_only
// wasm export; cleared by Cpu::new and reset_globals.
static SECURE_ONLY_ACTIVE: AtomicBool = AtomicBool::new(false);
pub fn secure_only_active() -> bool { SECURE_ONLY_ACTIVE.load(Ordering::Relaxed) }
pub fn set_secure_only_active(v: bool) { SECURE_ONLY_ACTIVE.store(v, Ordering::Release); }
// TrustZone tier latch (Cpu.tz mirror, S4): both security states obey the
// SAU/IDAU attribution. Set by the set_tz wasm export (with set_v8m);
// cleared by Cpu::new and reset_globals. Distinct from SECURE_ONLY_ACTIVE
// (the S3 tier selector — never leaves Secure, nothing enforced).
static TZ_ACTIVE: AtomicBool = AtomicBool::new(false);
pub fn tz_active() -> bool { TZ_ACTIVE.load(Ordering::Relaxed) }
pub fn set_tz_active(v: bool) { TZ_ACTIVE.store(v, Ordering::Release); }
// GTZC enforcement mirrors (RM0456 §5.4.2 lane): GTZC_PRESENT is the
// hot-path gate for mem.rs (set by Peripherals::from_svd when the SVD
// carries GTZC slots, cleared by reset_globals / the hardcoded map);
// GTZC_TZEN is the option-bit state (default true = the TF-M target
// reset fill 0xFFFFFFFF; set_tzen reseeds MPCBB). Enforcement itself
// runs only in the full-TZ tier (tz_active) — see gtzc.rs.
static GTZC_PRESENT: AtomicBool = AtomicBool::new(false);
pub fn gtzc_present() -> bool { GTZC_PRESENT.load(Ordering::Relaxed) }
pub(crate) fn set_gtzc_present(v: bool) { GTZC_PRESENT.store(v, Ordering::Relaxed); }
static GTZC_TZEN: AtomicBool = AtomicBool::new(true);
pub fn gtzc_tzen() -> bool { GTZC_TZEN.load(Ordering::Relaxed) }
pub fn set_gtzc_tzen(v: bool) { GTZC_TZEN.store(v, Ordering::Relaxed); }
#[inline]
pub fn gtzc_enforcement() -> bool { TZ_ACTIVE.load(Ordering::Relaxed) && GTZC_PRESENT.load(Ordering::Relaxed) }
// Current security state for the memory hot path (FlatMemory has no CPU
// handle, like CURRENT_PRIV): true = Secure. Updated at every security
// transition (switch_security) and reset (PE resets Secure).
static CURRENT_SECURE: AtomicBool = AtomicBool::new(true);
pub fn current_secure() -> bool { CURRENT_SECURE.load(Ordering::Relaxed) }
pub fn set_current_secure(v: bool) { CURRENT_SECURE.store(v, Ordering::Relaxed); }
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
// fetch. The run loop restores the pre-instruction snapshot first
// (cpu/mod.rs `apply_pend_precise`, S6 class 2), so the stacked frame is
// precise for single-access instructions. Multi-loads keep the
// sequential partial state (rsemu binds as it loads).
static ALIGN_FAULT_VALID: AtomicBool = AtomicBool::new(false);
static ALIGN_FAULT_ADDR: AtomicU32 = AtomicU32::new(0);
/// Monotonic latch counter for the deferred fault channels: bumped on
/// every SUCCESSFUL pend (first-wins guard passed). Multi-access decoder
/// arms (LDM/POP/LDRD/VLDM…) snapshot it before their element loop and
/// abort at the first element that changes it — partial-bind semantics
/// (DDI 0403E.b B1.5.10: loaded-before stays bound, faulting/later
/// untouched, base restored). Never reset (wrapping compare only).
static FAULT_SEQ: AtomicU32 = AtomicU32::new(0);
pub fn fault_seq() -> u32 { FAULT_SEQ.load(Ordering::Relaxed) }
fn bump_fault_seq() { FAULT_SEQ.fetch_add(1, Ordering::Relaxed); }
pub fn pend_align_fault(addr: u32) {
    if ALIGN_FAULT_VALID.load(Ordering::Relaxed) {
        return;
    }
    ALIGN_FAULT_ADDR.store(addr, Ordering::Relaxed);
    ALIGN_FAULT_VALID.store(true, Ordering::Release);
    bump_fault_seq();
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
// dummy, flags exact; the run loop's precise-restore rewinds the frame
// to the faulting instruction — see `apply_pend_precise`). Peripheral-space holes are NOT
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
    bump_fault_seq();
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
// before the next fetch, restoring the pre-instruction snapshot first
// (`apply_pend_precise`) so the stacked PC/Rd are the faulting
// instruction's, not the dummy-completed successor's. Fault
// vector/flags/address were always exact; multi-load partials remain
// sequential (documented in cpu/mod.rs PreciseSnap).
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
    bump_fault_seq();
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
// Deferred SecureFault channel (S4): same one-instruction-deferred shape
// as the MPU channel — a Non-secure data access to Secure memory completes
// dummy/dropped and the SecureFault raises before the next fetch. `bits`
// carries the SFSR pattern (rsemu-cpu-arm `tz::sfsr`, MIT); addr is Some
// (SFARVALID) for data faults, None for fetch/transition faults.
static SECURE_FAULT_VALID: AtomicBool = AtomicBool::new(false);
static SECURE_FAULT_BITS: AtomicU32 = AtomicU32::new(0);
static SECURE_FAULT_ADDR: AtomicU32 = AtomicU32::new(0);
static SECURE_FAULT_HAS_ADDR: AtomicBool = AtomicBool::new(false);
pub fn pend_secure_fault(bits: u32, addr: Option<u32>) {
    if SECURE_FAULT_VALID.load(Ordering::Relaxed) {
        return;
    }
    SECURE_FAULT_BITS.store(bits, Ordering::Relaxed);
    SECURE_FAULT_ADDR.store(addr.unwrap_or(0), Ordering::Relaxed);
    SECURE_FAULT_HAS_ADDR.store(addr.is_some(), Ordering::Relaxed);
    SECURE_FAULT_VALID.store(true, Ordering::Release);
    bump_fault_seq();
}
pub fn take_secure_fault() -> Option<(u32, Option<u32>)> {
    if SECURE_FAULT_VALID.swap(false, Ordering::Acquire) {
        let a = SECURE_FAULT_ADDR.load(Ordering::Relaxed);
        Some((
            SECURE_FAULT_BITS.load(Ordering::Relaxed),
            SECURE_FAULT_HAS_ADDR.load(Ordering::Relaxed).then_some(a),
        ))
    } else {
        None
    }
}
/// Non-consuming probe for the hot path (see `align_fault_pending`).
pub fn secure_fault_pending() -> bool {
    SECURE_FAULT_VALID.load(Ordering::Relaxed)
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

/// SDIO data-phase-active mirror (DPSM running): published by the SDIO
/// model on CMD arm / DTEN pause-restart / completion. The DMA queue
/// gate (`queue_dma_transfer`, called under the DMA slot borrow) reads
/// ONLY this atomic — same reentrancy rule as the ETH mirrors above.
/// Silicon moves SDIO DMA data only while the DPSM runs (after a data
/// CMD17/18/24/25 or ACMD51 arms it); staging the transfer for the JS
/// driver before that lets it complete (TCIF + IRQ) before the guest
/// has even sent the command, and NuttX's DMA-done flag is then zeroed
/// by the following waitenable — a lost wakeup that hangs PX4's
/// mkfatfs at "formatting /dev/mmcsd0" forever.
static SDIO_DATA_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn sdio_data_active() -> bool { SDIO_DATA_ACTIVE.load(Ordering::Acquire) }
pub(crate) fn set_sdio_data_active(v: bool) { SDIO_DATA_ACTIVE.store(v, Ordering::Release); }

/// Earliest instruction count at which an armed SDIO TX data window
/// elapses (wire time): the in-step drain hint for `service_sync_dma`
/// (cpu/mem.rs SDIO arm) and the Cpu::run loop-top/cross-boundary peeks.
/// Armed by Sdio at CMD/DTEN-restart (`sdio_dma_hint_at`, fetch_min) and
/// woken immediately when an SDIO-FIFO DMA transfer queues; recomputed
/// (store) at the end of every SDIO drain pass. u64::MAX = nothing due.
/// Before this hint the TX DMA completion only happened in the JS
/// step-end drain, quantizing TC/DATAEND pend phase to the host chunk
/// boundary instead of wire time (§285 residuals: FMUv3 INVSTATE
/// @46.4M, FMUv6C INVPC @353.2M — both chunk-phase pend landings in the
/// SysTick restore window).
static SDIO_DMA_NEXT_DUE: AtomicU64 = AtomicU64::new(u64::MAX);

pub fn sdio_dma_next_due() -> u64 { SDIO_DMA_NEXT_DUE.load(Ordering::Acquire) }
pub(crate) fn sdio_dma_hint_at(v: u64) { SDIO_DMA_NEXT_DUE.fetch_min(v, Ordering::AcqRel); }
pub(crate) fn set_sdio_dma_next_due(v: u64) { SDIO_DMA_NEXT_DUE.store(v, Ordering::Release); }

/// TIM next-IRQ-event instruction stamp (§328): the CPU loop advances
/// timers at cycle points when this hint is reached instead of only
/// at step-end sweeps. Advisory only — a stale-low hint costs one
/// spurious advance_all; config writes pull it to `now` (fetch_min),
/// advance_timers_due recomputes the exact min and stores it.
static TIM_NEXT_DUE: AtomicU64 = AtomicU64::new(u64::MAX);

pub fn tim_next_due() -> u64 { TIM_NEXT_DUE.load(Ordering::Acquire) }

/// True when `addr` is a Timer CNT/SR register (§333 flush narrowing:
/// the TB publish-before-access flush applies to time-composing
/// registers only — universal flush changed boot MMIO read timing
/// enough to hang Flipper boot when combined with decline-hunting).
impl WasmSystem {
    pub fn addr_is_timer_time_reg(&self, addr: u32) -> bool {
        for slot in &self.p.peripherals {
            if addr >= slot.start && addr < slot.end {
                let off = addr - slot.start;
                if off != 0x24 && off != 0x10 { return false; }
                let mut b = slot.peripheral.borrow_mut();
                return b.as_any_mut().downcast_mut::<crate::peripherals::tim::Timer>().is_some();
            }
        }
        false
    }
}

/// Generalized TB latch due (§332): instructions until the next
/// periodic-source pend (SysTick wrap / TIM IRQ event), plus a mask of
/// the source class(es) attaining that minimum (1=SysTick, 2=TIM).
/// -1 when nothing is armed. SDIO/I2C completions are
/// device-access-driven (they exit blocks via device paths) and are
/// deliberately not latch sources.
impl WasmSystem {
    pub fn next_due_delta(&self) -> (i64, u32) {
        let now = instruction_count();
        let mut best: i64 = -1;
        let mut mask: u32 = 0;
        let mut consider = |d: i64, bit: u32, best: &mut i64, mask: &mut u32| {
            if *best < 0 || d < *best {
                *best = d;
                *mask = bit;
            } else if d == *best {
                *mask |= bit;
            }
        };
        if let Some(d) = self.p.nvic.borrow().systick_next_delta() {
            consider(d.min(i64::MAX as u64) as i64, 1, &mut best, &mut mask);
        }
        let tim = tim_next_due();
        if tim != u64::MAX {
            consider(tim.saturating_sub(now).min(i64::MAX as u64) as i64, 2, &mut best, &mut mask);
        }
        (best, mask)
    }
}
pub(crate) fn tim_hint_at(v: u64) { TIM_NEXT_DUE.fetch_min(v, Ordering::AcqRel); }
pub(crate) fn set_tim_next_due(v: u64) { TIM_NEXT_DUE.store(v, Ordering::Release); }

/// SDIO DAT0 busy-line mirror (card programming state): the card holds
/// DAT0 low while a write block programs, then releases it (board
/// pull-up reads high). NuttX's WRCOMPLETE wait polls/EXIs this line —
/// without it PX4's mkfatfs blocks in the write-complete wait until
/// the wdog (observed: forever in practice). Published by the SDIO
/// model at write-command arm (busy until data window + settle);
/// read by the GPIO PC8 IDR mirror (gpio.rs) — atomic only, same
/// reentrancy rule. SDIO_D0_POWERED gates the mirror so PC8 reads
/// normally on firmware that never powers the SDIO block.
static SDIO_D0_BUSY_UNTIL: AtomicU64 = AtomicU64::new(0);
static SDIO_D0_POWERED: AtomicBool = AtomicBool::new(false);

pub fn sdio_d0_busy() -> bool {
    SDIO_D0_POWERED.load(Ordering::Acquire)
        && instruction_count() < SDIO_D0_BUSY_UNTIL.load(Ordering::Acquire)
}
/// DAT0 line ready (high): slot powered and no write window open.
/// The GPIO DAT0 mirrors must OR only this — `!sdio_d0_busy()` alone
/// is also true unpowered, which would pin DAT0 high on systems that
/// never power the SDMMC slot.
pub fn sdio_d0_ready() -> bool {
    SDIO_D0_POWERED.load(Ordering::Acquire)
        && instruction_count() >= SDIO_D0_BUSY_UNTIL.load(Ordering::Acquire)
}
pub(crate) fn set_sdio_d0_busy_until(v: u64) { SDIO_D0_BUSY_UNTIL.store(v, Ordering::Release); }
pub(crate) fn set_sdio_d0_powered(v: bool) { SDIO_D0_POWERED.store(v, Ordering::Release); }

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

/// Live SYSCLK in Hz (RCC-published on CFGR/PLLCFGR writes). Before any
/// clock-tree write the chip runs on HSI, so the reset value is 16 MHz.
pub fn sysclk_hz() -> u64 {
    let h = MCO2_SYSCLK_HZ.load(Ordering::Acquire);
    if h == 0 { 16_000_000 } else { h }
}

// PCLK1 in Hz (RCC-published with SYSCLK on CFGR/PLLCFGR writes —
// PPRE1 decode). 0 = never published: silicon reset state is
// PPRE1=/1 with SYSCLK=HSI, so the fallback is SYSCLK itself.
static PCLK1_HZ: AtomicU64 = AtomicU64::new(0);

pub(crate) fn pclk1_publish(hz: u64) { PCLK1_HZ.store(hz, Ordering::Release); }

pub fn pclk1_hz() -> u64 {
    let h = PCLK1_HZ.load(Ordering::Acquire);
    if h == 0 { sysclk_hz() } else { h }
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

// ── TIM OCx/OCxN pin-level mirrors ──────────────────────────────────────
// The Timer model publishes, on every tick/advance/register write, one
// packed word per timer number (slot = N in "TIMn", 0..=20):
//   bits 0..3   OC1..OC4 pad levels (post dead-time, post polarity)
//   bits 4..7   OC1N..OC4N pad levels
//   bits 8..11  OC1..OC4 driven flags (AF-muxed output actually driven)
//   bits 12..15 OC1N..OC4N driven flags
// "Driven" is false for input-capture channels (CCxS != 0), for OCx with
// CCxE clear, and for OCxN with CCxNE clear / off advanced timers. With
// MOE clear on an advanced timer the outputs ARE driven — to the
// OSSI/OSSR idle levels (pre-polarity) — like silicon.
// GPIO mux state is published per port by the Peripherals write
// dispatcher (MODER/AFRL/AFRH, F4 bases only — the F1 CRL/CRH layout has
// a different remap mechanism and is not mirrored). The GPIO IDR read
// path resolves TIM pins from these atomics ONLY (same reentrancy rule
// as the ETH/MCO mirrors: callbacks run under the GPIO slot borrow, so
// slot-scanning helpers would panic "already borrowed").
// AF table: STM32F4 RM0090 Table 9 alternate functions, common pins
// only — TIM1 AF1, TIM2 AF1, TIM3/TIM4/TIM5 AF2, TIM8 AF3. Entry:
// (port 0=A, pin, AF number, timer number, channel 0..3, complementary).
pub const TIM_AF_PINS: &[(u8, u8, u8, u32, u8, bool)] = &[
    // TIM1 (AF1): PA8/9/10/11 CH1-4; PB13/14/15 CH1N-3N.
    (0, 8, 1, 1, 0, false), (0, 9, 1, 1, 1, false), (0, 10, 1, 1, 2, false), (0, 11, 1, 1, 3, false),
    (1, 13, 1, 1, 0, true), (1, 14, 1, 1, 1, true), (1, 15, 1, 1, 2, true),
    // TIM2 (AF1): PA0/PA15 CH1, PA1/PB3 CH2, PA2/PB10 CH3, PA3/PB11 CH4.
    (0, 0, 1, 2, 0, false), (0, 15, 1, 2, 0, false),
    (0, 1, 1, 2, 1, false), (1, 3, 1, 2, 1, false),
    (0, 2, 1, 2, 2, false), (1, 10, 1, 2, 2, false),
    (0, 3, 1, 2, 3, false), (1, 11, 1, 2, 3, false),
    // TIM3 (AF2): PA6/PB4/PC6 CH1, PA7/PB5/PC7 CH2, PB0/PC8 CH3, PB1/PC9 CH4.
    (0, 6, 2, 3, 0, false), (1, 4, 2, 3, 0, false), (2, 6, 2, 3, 0, false),
    (0, 7, 2, 3, 1, false), (1, 5, 2, 3, 1, false), (2, 7, 2, 3, 1, false),
    (1, 0, 2, 3, 2, false), (2, 8, 2, 3, 2, false),
    (1, 1, 2, 3, 3, false), (2, 9, 2, 3, 3, false),
    // TIM4 (AF2): PB6/PD12 CH1, PB7/PD13 CH2, PB8/PD14 CH3, PB9/PD15 CH4.
    (1, 6, 2, 4, 0, false), (3, 12, 2, 4, 0, false),
    (1, 7, 2, 4, 1, false), (3, 13, 2, 4, 1, false),
    (1, 8, 2, 4, 2, false), (3, 14, 2, 4, 2, false),
    (1, 9, 2, 4, 3, false), (3, 15, 2, 4, 3, false),
    // TIM5 (AF2): PA0-3 CH1-4 (+ PI0-3 on 176-pin packages).
    (0, 0, 2, 5, 0, false), (0, 1, 2, 5, 1, false), (0, 2, 2, 5, 2, false), (0, 3, 2, 5, 3, false),
    (8, 0, 2, 5, 0, false), (8, 1, 2, 5, 1, false), (8, 2, 2, 5, 2, false), (8, 3, 2, 5, 3, false),
    // TIM8 (AF3): PC6-9 CH1-4; PA7 CH1N, PB0 CH2N, PB1 CH3N.
    (2, 6, 3, 8, 0, false), (2, 7, 3, 8, 1, false), (2, 8, 3, 8, 2, false), (2, 9, 3, 8, 3, false),
    (0, 7, 3, 8, 0, true), (1, 0, 3, 8, 1, true), (1, 1, 3, 8, 2, true),
];

pub const TIM_PIN_SLOTS: usize = 21;
static TIM_PIN_WORDS: [AtomicU32; TIM_PIN_SLOTS] = [const { AtomicU32::new(0) }; TIM_PIN_SLOTS];

/// Alif AE3 GPIO pad output words (atomics mirror, TIM_PIN_WORDS
/// pattern): index 0..15 = pad pages at 0x49000000+n*0x1000 (the
/// guest's omv_gpio_write formula (port+0x49000)<<12), index 16 = the
/// 0x42002000 page (port 15's special base). AlifSpi samples its CS
/// pad bit from here — atomics only, because slot-held contexts must
/// never borrow another slot (the §68 reentrancy rule). The companion
/// STAMPS counters bump on every publish so a consumer can detect
/// "the word changed since I last synced" even when the CS level
/// itself is unchanged (a full assert/deassert pulse between two
/// consumer accesses).
static ALIF_PAD_WORDS: [AtomicU32; 17] = [const { AtomicU32::new(0) }; 17];
static ALIF_PAD_STAMPS: [AtomicU32; 17] = [const { AtomicU32::new(0) }; 17];

/// Map an Alif pad word address to its mirror index.
pub fn alif_pad_idx(addr: u32) -> usize {
    if (0x4900_0000..0x4901_0000).contains(&addr) {
        ((addr >> 12) & 0xF) as usize
    } else {
        16
    }
}

/// Publish one Alif pad word (called from the pad peripheral's write
/// arm; also the native-test entry point).
pub(crate) fn alif_pad_publish(addr: u32, value: u32) {
    let idx = alif_pad_idx(addr);
    ALIF_PAD_WORDS[idx].store(value, Ordering::Release);
    ALIF_PAD_STAMPS[idx].fetch_add(1, Ordering::AcqRel);
}

/// Current Alif pad word for `addr` (0 when never written).
pub fn alif_pad_word(addr: u32) -> u32 {
    ALIF_PAD_WORDS[alif_pad_idx(addr)].load(Ordering::Acquire)
}

/// Publish stamp for `addr`'s pad word (monotonic per publish).
pub fn alif_pad_stamp(addr: u32) -> u32 {
    ALIF_PAD_STAMPS[alif_pad_idx(addr)].load(Ordering::Acquire)
}
static TIM_GPIO_MODER: [AtomicU32; 17] = [const { AtomicU32::new(0) }; 17];
static TIM_GPIO_AFRL: [AtomicU32; 17] = [const { AtomicU32::new(0) }; 17];
static TIM_GPIO_AFRH: [AtomicU32; 17] = [const { AtomicU32::new(0) }; 17];

pub(crate) fn tim_pin_publish(timer_num: u32, word: u32) {
    if (timer_num as usize) < TIM_PIN_SLOTS {
        TIM_PIN_WORDS[timer_num as usize].store(word, Ordering::Release);
    }
}

pub fn tim_pin_word(timer_num: u32) -> u32 {
    if (timer_num as usize) < TIM_PIN_SLOTS {
        TIM_PIN_WORDS[timer_num as usize].load(Ordering::Acquire)
    } else { 0 }
}

/// GPIO mux publication for the TIM pin mirrors: MODER (off 0x00),
/// AFRL (0x20) and AFRH (0x24) stored words per port index (0=A..16=Q;
/// 17 since the STM32N657 census — banks N..Q are real there).
pub(crate) fn tim_gpio_mux_store(port: usize, off: u32, v: u32) {
    if port >= 17 { return; }
    match off {
        0x00 => TIM_GPIO_MODER[port].store(v, Ordering::Release),
        0x20 => TIM_GPIO_AFRL[port].store(v, Ordering::Release),
        0x24 => TIM_GPIO_AFRH[port].store(v, Ordering::Release),
        _ => {}
    }
}

/// Pad level of a TIM output on (port, pin): Some(level) when the pin is
/// muxed to alternate-function mode with the AF number that routes this
/// TIM channel AND the timer drives the output; None otherwise (the pin
/// then reads its normal input/pull/ODR path). Atomics only — safe
/// inside the GPIO read path.
pub fn tim_pin_pad_level(port: u8, pin: u8) -> Option<bool> {
    let p = port as usize;
    if p >= 17 || pin >= 16 { return None; }
    if (TIM_GPIO_MODER[p].load(Ordering::Acquire) >> (pin * 2)) & 3 != 2 {
        return None; // not AF mode
    }
    let af = if pin < 8 {
        (TIM_GPIO_AFRL[p].load(Ordering::Acquire) >> (pin * 4)) & 0xF
    } else {
        (TIM_GPIO_AFRH[p].load(Ordering::Acquire) >> ((pin - 8) * 4)) & 0xF
    };
    for &(tport, tpin, taf, timer, ch, n) in TIM_AF_PINS {
        if tport == port && tpin == pin && taf as u32 == af {
            let w = TIM_PIN_WORDS[timer as usize].load(Ordering::Acquire);
            let base = if n { 12 } else { 8 };
            if (w >> (base + ch)) & 1 == 0 { return None; } // not driven
            let lbase = if n { 4 } else { 0 };
            return Some((w >> (lbase + ch)) & 1 != 0);
        }
    }
    None
}

// F1 AFIO remap mirrors (STM32F103): the Syscfg MAPR store publishes
// the remap word here so the GPIO IDR read path can resolve TIM
// OCx/OCxN pads under AFIO remapping — atomics ONLY, same reentrancy
// rule as the TIM mirrors above (the IDR path runs under the GPIO
// slot borrow). F1 has no AFR registers: a pin carries a timer output
// when its CRL/CRH nibble is alternate-function (CNF[3:2] >= 2, mode
// nonzero) AND the MAPR remap field routes that channel to the pin
// (RM0008 §9.4.4-9.4.8 pin tables). Other MAPR remaps (SPI1/I2C1/
// USART1-3/CAN1) have no pin consumer in this tree — those peripheral
// models are byte/register devices with no pin-level routing (only
// TIM OC pads, ETH/MCO/SDIO mirrors exist pin-side) — so their bits
// are stored + readable (RM0008 readback) but move no pad.
// `AFIO_F1_PRESENT` gates the resolver (F4 maps never publish; the
// F1 flip in syscfg.rs sets it). Published CRL/CRH words come from the
// F1 GPIO write arm in gpio.rs (post-lock composed words).
static AFIO_F1_PRESENT: AtomicBool = AtomicBool::new(false);
static AFIO_F1_MAPR: AtomicU32 = AtomicU32::new(0);
static F1_GPIO_CRL: [AtomicU32; 17] = [const { AtomicU32::new(0) }; 17];
static F1_GPIO_CRH: [AtomicU32; 17] = [const { AtomicU32::new(0) }; 17];

pub(crate) fn afio_f1_set_present(v: bool) {
    AFIO_F1_PRESENT.store(v, Ordering::Release);
}

pub(crate) fn afio_f1_publish(mapr: u32) {
    AFIO_F1_MAPR.store(mapr, Ordering::Release);
}

pub(crate) fn f1_gpio_store(port: usize, hi: bool, v: u32) {
    if port >= 17 { return; }
    if hi {
        F1_GPIO_CRH[port].store(v, Ordering::Release);
    } else {
        F1_GPIO_CRL[port].store(v, Ordering::Release);
    }
}

/// F1 pad level of a TIM output on (port, pin): Some(level) when the
/// AFIO MAPR remap field routes the channel to this pin, the pin's
/// CRL/CRH nibble is alternate-function output, and the timer drives
/// the output (TIM_PIN_WORDS, same driven semantics as F4). Atomics
/// only — safe inside the GPIO read path.
pub fn f1_tim_pad_level(port: u8, pin: u8) -> Option<bool> {
    if !AFIO_F1_PRESENT.load(Ordering::Acquire) || port >= 17 || pin >= 16 {
        return None;
    }
    let mapr = AFIO_F1_MAPR.load(Ordering::Acquire);
    let p = port as usize;
    let nib = if pin < 8 {
        (F1_GPIO_CRL[p].load(Ordering::Acquire) >> (pin * 4)) & 0xF
    } else {
        (F1_GPIO_CRH[p].load(Ordering::Acquire) >> ((pin - 8) * 4)) & 0xF
    };
    // AF output: CNF[3:2] >= 2 (10 = AF push-pull, 11 = AF open-drain)
    // with a nonzero MODE (output speed) — RM0008 GPIO_CRH/CRL tables.
    if nib & 0x8 == 0 || nib & 0x3 == 0 {
        return None;
    }
    // (timer, channel, complementary) routed to (port, pin) under the
    // current MAPR fields. TIM1_REMAP[7:6]: 00 full, 01 CH1-4+CH1N,
    // 10 CH1N-3N only, 11 unrouted. TIM2_REMAP[9:8] / TIM3_REMAP
    // [11:10] full 2-bit tables; TIM4_REMAP[12] 1-bit PB/PD.
    #[rustfmt::skip]
    let (timer, ch, n): (u32, u8, bool) = match (port, pin) {
        (0, 8) if (mapr >> 6) & 3 <= 1 => (1, 0, false),
        (0, 9) if (mapr >> 6) & 3 <= 1 => (1, 1, false),
        (0, 10) if (mapr >> 6) & 3 <= 1 => (1, 2, false),
        (0, 11) if (mapr >> 6) & 3 <= 1 => (1, 3, false),
        (1, 13) if (mapr >> 6) & 3 != 3 => (1, 0, true),
        (1, 14) if (mapr >> 6) & 3 == 0 || (mapr >> 6) & 3 == 2 => (1, 1, true),
        (1, 15) if (mapr >> 6) & 3 == 0 || (mapr >> 6) & 3 == 2 => (1, 2, true),
        (0, 0) => match (mapr >> 8) & 3 { 0 | 1 => (2, 0, false), _ => return None },
        (0, 1) => match (mapr >> 8) & 3 { 0 | 1 => (2, 1, false), _ => return None },
        (0, 2) => match (mapr >> 8) & 3 { 0 | 3 => (2, 2, false), _ => return None },
        (0, 3) => match (mapr >> 8) & 3 { 0 | 3 => (2, 3, false), _ => return None },
        (0, 15) => match (mapr >> 8) & 3 { 2 | 3 => (2, 0, false), _ => return None },
        (1, 3) => match (mapr >> 8) & 3 { 2 | 3 => (2, 1, false), _ => return None },
        (1, 10) => match (mapr >> 8) & 3 { 1 | 2 => (2, 2, false), _ => return None },
        (1, 11) => match (mapr >> 8) & 3 { 1 | 2 => (2, 3, false), _ => return None },
        (0, 6) => match (mapr >> 10) & 3 { 0 => (3, 0, false), _ => return None },
        (0, 7) => match (mapr >> 10) & 3 { 0 => (3, 1, false), _ => return None },
        (1, 0) => match (mapr >> 10) & 3 { 0 | 1 | 2 => (3, 2, false), _ => return None },
        (1, 1) => match (mapr >> 10) & 3 { 0 | 1 | 2 => (3, 3, false), _ => return None },
        (1, 4) => match (mapr >> 10) & 3 { 1 => (3, 0, false), _ => return None },
        (1, 5) => match (mapr >> 10) & 3 { 1 => (3, 1, false), _ => return None },
        (2, 6) => match (mapr >> 10) & 3 { 2 | 3 => (3, 0, false), _ => return None },
        (2, 7) => match (mapr >> 10) & 3 { 2 | 3 => (3, 1, false), _ => return None },
        (2, 8) => match (mapr >> 10) & 3 { 3 => (3, 2, false), _ => return None },
        (2, 9) => match (mapr >> 10) & 3 { 3 => (3, 3, false), _ => return None },
        (1, 6) => match (mapr >> 12) & 1 { 0 => (4, 0, false), _ => return None },
        (1, 7) => match (mapr >> 12) & 1 { 0 => (4, 1, false), _ => return None },
        (1, 8) => match (mapr >> 12) & 1 { 0 => (4, 2, false), _ => return None },
        (1, 9) => match (mapr >> 12) & 1 { 0 => (4, 3, false), _ => return None },
        (3, 12) => match (mapr >> 12) & 1 { 1 => (4, 0, false), _ => return None },
        (3, 13) => match (mapr >> 12) & 1 { 1 => (4, 1, false), _ => return None },
        (3, 14) => match (mapr >> 12) & 1 { 1 => (4, 2, false), _ => return None },
        (3, 15) => match (mapr >> 12) & 1 { 1 => (4, 3, false), _ => return None },
        _ => return None,
    };
    let w = TIM_PIN_WORDS[timer as usize].load(Ordering::Acquire);
    let base = if n { 12 } else { 8 };
    if (w >> (base + ch)) & 1 == 0 { return None; } // not driven
    let lbase = if n { 4 } else { 0 };
    Some((w >> (lbase + ch)) & 1 != 0)
}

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

// WB0 FLASH_CTRL program queue (WRITE/BURSTWRITE/OTPWRITE): the model
// cannot touch guest memory, so it queues (addr, words[4], count) for
// the JS driver, which applies NOR semantics via `flash_program_word`
// and completes the op with `flash_erase_applied` (same confirm channel
// as the erase queue above).
static FLASH_PROG: Mutex<Option<(u32, [u32; 4], u8)>> = Mutex::new(None);
pub fn queue_flash_program(addr: u32, words: [u32; 4], n: u8) {
    *FLASH_PROG.lock().unwrap() = Some((addr, words, n));
}
pub fn take_flash_program() -> Option<(u32, [u32; 4], u8)> {
    FLASH_PROG.lock().unwrap().take()
}

impl WasmSystem {
    pub fn flash_erase_applied(&self) {
        self.p.flash_erase_applied();
    }
    pub fn flash_program_applied(&self) {
        self.p.flash_program_applied();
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
    // MDMA packet packing (mdma.rs stage()): destination element width
    // in bytes and the pack mode (0 = raw byte copy with `size` bytes on
    // both sides; 1 = PKE pack/unpack right-aligned; 2 = PKE=0 PAM=00
    // right-align zero-pad; 3 = PAM=01 right-align sign-extend; 4 =
    // PAM=10 left-align zero-pad — HAL MDMA_DATAALIGN_* semantics).
    // `size` stays the SOURCE byte count; the destination byte count is
    // derived by the drain's transform. F4 DMA/BDMA stage these 0.
    pub d_size: usize,
    pub pack_mode: u8,
    // GPDMA-class byte exchange (RM0456 §17.4.10 data handling order:
    // SBX pre-PAM, DBX/DHX/DWX post-PAM). Bit0 SBX (swap middle bytes
    // of each 4-byte source element), bit1 DBX (swap bytes in each
    // dest half-word), bit2 DHX (swap half-words in each dest word),
    // bit3 DWX (swap words in each dest double-word; HPDMA only).
    // Width-gated at the drains exactly like the RM ignored cases
    // (SBX iff src element is a word, DBX iff dst element > byte,
    // DHX iff dst element >= word, DWX iff dst element is a double).
    // 0 = no exchange. Serialized at index 15 (append-only, after
    // the MDMA stride/endian words at 12..14).
    pub exch_mode: u8,
    // GPDMA-class burst/block addressing descriptor (RM0456
    // §17.8.14-17; active iff src_burst > 0 — every other engine
    // stages 0 and the drains keep the legacy contiguous walk).
    // size = total SOURCE bytes (all blocks); block_src = source
    // bytes per block (BNDT, repeated nblocks = BRC+1 times);
    // src_burst/dst_burst = programmed burst sizes in SOURCE /
    // DESTINATION (post-pack) stream bytes; sao/dao = signed
    // per-burst jumps added after each completed burst (sign from
    // SDEC/DDEC, not applied after a shortened final burst of a
    // block); brsao/brdao = signed per-block jumps (BRSDEC/BRDDEC).
    // sinc/dinc = per-beat contiguous advance inside a burst; a
    // fixed side keeps its address constant inside the burst.
    // Serialized at indices 16..24 (append-only): src_burst,
    // dst_burst, sao, dao, brsao, brdao, block_src, nblocks,
    // flags (bit0 sinc, bit1 dinc).
    pub src_burst: u32,
    pub dst_burst: u32,
    pub sao: i32,
    pub dao: i32,
    pub brsao: i32,
    pub brdao: i32,
    pub block_src: u32,
    pub nblocks: u32,
    pub sinc: bool,
    pub dinc: bool,
    // MDMA increment-offset + endianness-exchange modes (mdma.rs
    // stage(); RM0433 §14.3.6/§14.5.5/§14.5.6): per-element signed
    // pointer strides for explicitly programmed SINC/DINC+SINCOS/DINCOS
    // configs (0 = legacy flat stream — the stride only takes effect
    // when the matching `strided_flags` bit is set), an endianness
    // exchange mask (bit0 BEX, bit1 HEX, bit2 WEX) applied per
    // `endian_width`-byte destination element, and the width itself
    // (DSIZE). All other engines stage these 0. Serialized append-only
    // at to_u32_vec indices 12 (src_stride), 13 (dst_stride),
    // 14 (flags: bit0 src_strided | bit1 dst_strided |
    // mask<<2 | width<<5).
    pub src_stride: i32,
    pub dst_stride: i32,
    pub strided_flags: u8,
    pub endian_mask: u8,
    pub endian_width: u32,
    // DMA-master security snapshot, taken at stage time (the transfer
    // is judged with these attrs, never the drain-time CPU ctx):
    // - L5 classic DMA (dma.rs, geom 3): decoded from CCRx SECM/SSEC/
    //   DSEC/PRIV per RM0438 Table 12/13 — src_secure = SECM&&SSEC,
    //   dst_secure = SECM&&DSEC, privileged = PRIV (rsemu GPDMA plan()
    //   formula; the two engines share the law shape).
    // - Seatless engines (F4 DMA, MDMA, BDMA — no SEC/PRIV registers
    //   in silicon): inherit the staging CPU context (see
    //   `inherit_dma_attrs`); on their geom-0 maps the GTZC judge is
    //   inert, so behavior is byte-identical to the pre-snapshot model.
    // - GPDMA/LPDMA/HPDMA (gpdma.rs): channel_master_attrs() there
    //   (SECCFGR/PRIVCFGR) split by TR1 SSEC/DSEC at stage.
    pub src_secure: bool,
    pub dst_secure: bool,
    pub privileged: bool,
}

/// Stage-time master attrs for seatless DMA engines: the CPU context
/// of the write that staged the transfer (same atomics the CPU-path
/// judge reads, so an unstaged-context transfer judges exactly like
/// the CPU access that programmed it).
pub fn inherit_dma_attrs() -> (bool, bool, bool) {
    let secure = current_secure();
    let priv_ = current_privileged() && !mpu_force_unpriv();
    (secure, secure, priv_)
}

/// SDIO FIFO-port addresses covered by the queue gate: F4/F7 SDIO
/// (0x40012C00 + 0x80) and H7 SDMMC2 (0x48022400 + 0x80).
pub fn is_sdio_fifo_dma(t: &DmaTransfer) -> bool {
    t.peripheral && matches!(t.peri_addr, 0x4001_2C80 | 0x4802_2480)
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
            self.d_size as u32,
            self.pack_mode as u32,
            // Index 11: packed master attrs — src_secure | dst_secure<<1
            // | privileged<<2 | gtzc_enforcement()<<3 (evaluated at
            // serialize/drain time). Append-only per the §83 pack-field
            // pattern; JS drivers ignore the word when bit3 is clear.
            (self.src_secure as u32)
                | ((self.dst_secure as u32) << 1)
                | ((self.privileged as u32) << 2)
                | ((gtzc_enforcement() as u32) << 3),
            // Indices 12..14: MDMA stride/endian fields (above).
            // Append-only per the §83 pattern; JS drivers ignore the
            // words when flag bits 0..1 (strided) and the mask are 0.
            self.src_stride as u32,
            self.dst_stride as u32,
            (self.strided_flags as u32)
                | ((self.endian_mask as u32) << 2)
                | (self.endian_width << 5),
            // Index 15: GPDMA exchange flags (append-only).
            self.exch_mode as u32,
            // Indices 16..24: GPDMA burst/block addressing
            // descriptor, active iff src_burst (16) != 0.
            self.src_burst,
            self.dst_burst,
            self.sao as u32,
            self.dao as u32,
            self.brsao as u32,
            self.brdao as u32,
            self.block_src,
            self.nblocks,
            (self.sinc as u32) | ((self.dinc as u32) << 1),
        ]
    }
}

/// DMA completion slots (GLOBAL numbering, one slot per physical
/// stream/channel — never shared): 0..8 = DMA1 streams 0..7,
/// 8..16 = DMA2 streams 0..7 (both F4-stream and F1-channel layouts;
/// dma.rs `dma_global_slot`), 16..32 = MDMA channels 0..15
/// (peripherals/mdma.rs SLOT=16), 32..40 = BDMA channels 0..7
/// (peripherals/bdma.rs SLOT=32), 40..104 = GPDMA-class instances
/// (peripherals/gpdma.rs slot bases: GPDMA/GPDMA1 40..56, GPDMA2
/// 56..72, LPDMA1 72..88, HPDMA 88..104 — each instance reserves a
/// full 16-channel window). One shared contract (JS/core drain
/// -> mark_dma_completed -> ISR-read latch) for all engines.
/// The pre-global numbering aliased DMA1/DMA2 stream N onto slot N,
/// so either controller's LISR/ISR read could consume the other's
/// completion and the TC fan-out flipped BOTH controllers.
pub const DMA_SLOTS: usize = 104;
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

/// Per-stream stage-time peripheral address + element count, for the
/// ADC-DMA pacing gate in mark_dma_completed (see there).
static DMA_STREAM_PERI: [AtomicU32; DMA_SLOTS] = [const { AtomicU32::new(0) }; DMA_SLOTS];
static DMA_STREAM_ELEMS: [AtomicU32; DMA_SLOTS] = [const { AtomicU32::new(0) }; DMA_SLOTS];
static DMA_LAST_XFER: OnceLock<Mutex<Vec<Option<DmaTransfer>>>> = OnceLock::new();

pub fn set_dma_peri_info(stream_idx: usize, peri: u32, elems: u32, t: DmaTransfer) {
    if stream_idx < DMA_SLOTS {
        DMA_STREAM_PERI[stream_idx].store(peri, Ordering::Release);
        DMA_STREAM_ELEMS[stream_idx].store(elems, Ordering::Release);
        let m = DMA_LAST_XFER.get_or_init(|| Mutex::new(vec![None; DMA_SLOTS]));
        m.lock().unwrap()[stream_idx] = Some(t);
    }
}

pub fn dma_last_xfer(stream_idx: usize) -> Option<DmaTransfer> {
    if stream_idx >= DMA_SLOTS { return None; }
    let m = DMA_LAST_XFER.get_or_init(|| Mutex::new(vec![None; DMA_SLOTS]));
    m.lock().unwrap()[stream_idx].clone()
}

/// ADC DR seats whose DMA completions pace on staged conversions.
/// Census of the 41 vendor SVDs (base + DR offset, derivedFrom resolved):
/// classic DR@+0x4C (F1/F2/F4/F7) and new-layout DR@+0x40 (F0/F3/G0/G4/
/// H5/H7/L4/L5/N6/U5/WB families). Previously only the three F4 seats
/// were paced; H7 ArduPilot ADC DMA flooded TC at every JS chunk.
pub fn is_adc_dr(addr: u32) -> bool {
    matches!(
        addr,
        0x4001_204C | 0x4001_214C | 0x4001_224C // F2/F4/F7 ADC1/2/3
        | 0x4001_244C | 0x4001_284C | 0x4001_3C4C // F1 ADC1/2/3
        | 0x4001_2440 // F0/F0x2/G0 ADC
        | 0x4002_2040 | 0x4002_2140 | 0x5802_6040 // H7 ADC1/2/3 (N6 ADC1/2 share 0x40022040/0x40022140)
        | 0x4202_8040 | 0x4202_8140 // U5/H5/L5 ADC1/2
        | 0x4602_1040 // U5 ADC4
        | 0x5000_0040 | 0x5000_0140 | 0x5000_0440 | 0x5000_0540 | 0x5000_0640 // F3/G4 ADC1..5
        | 0x5004_0040 | 0x5004_0140 | 0x5004_0240 // L4 ADC1/2/3, WB55 ADC
    )
}

pub fn adc_dma_queue_len() -> usize {
    adc_dma_queue().lock().unwrap().len()
}

pub fn adc_take_dma_n(n: usize) -> Vec<u16> {
    let mut q = adc_dma_queue().lock().unwrap();
    let k = n.min(q.len());
    q.drain(..k).collect()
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

// --- WB-layout I2C IRQ bus-time deferral ----------------------------------
// Silicon I2C transfers take real bus time (~22.5us/byte at 400kHz); the
// model completes bytes synchronously. Interrupt drivers that sleep on a
// semaphore posted by the ISR (NuttX stm32h7: intstate=WAITING then
// sem_tickwait) race the instant completion — the ISR finishes before
// the waiting thread registers, the post is missed, and every transfer
// times out (PX4 FMUv6x at24c validation, traced end-to-end). Deferring
// WB EV/ER pends by a small instruction came gives the thread its
// wait window while flags (TXIS/RXNE/TC/...) remain instantly visible
// to polling drivers. Drained from I2c::tick (per-step).
pub const I2C_IRQ_DELAY: u64 = 2048;

static I2C_IRQ_DUE: OnceLock<Mutex<Vec<(u64, i32)>>> = OnceLock::new();
fn i2c_irq_due() -> &'static Mutex<Vec<(u64, i32)>> {
    I2C_IRQ_DUE.get_or_init(|| Mutex::new(Vec::new()))
}

pub static I2C_IRQ_DUE_NONEMPTY: AtomicBool = AtomicBool::new(false);

pub fn i2c_defer_irq(irq: i32) {
    let due = instruction_count().wrapping_add(I2C_IRQ_DELAY);
    i2c_irq_due().lock().unwrap().push((due, irq));
    I2C_IRQ_DUE_NONEMPTY.store(true, Ordering::Relaxed);
}

pub fn i2c_drain_due_irqs(sys: &System) {
    if !I2C_IRQ_DUE_NONEMPTY.swap(false, Ordering::Relaxed) {
        return;
    }
    let now = instruction_count();
    let due: Vec<i32> = {
        let mut q = i2c_irq_due().lock().unwrap();
        let mut out = Vec::new();
        let mut i = 0;
        while i < q.len() {
            if q[i].0 <= now {
                out.push(q.swap_remove(i).1);
            } else {
                i += 1;
            }
        }
        if !q.is_empty() {
            I2C_IRQ_DUE_NONEMPTY.store(true, Ordering::Relaxed);
        }
        out
    };
    if !due.is_empty() {
        let mut nvic = sys.p.nvic.borrow_mut();
        for irq in due {
            nvic.set_intr_pending(irq);
        }
    }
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

// ── "this register write is coming from the DMA engine" ────────────────────
// Mirror of the read flag for the write side. SPI uses it to queue RX
// bytes for the companion RX DMA stream: the JS driver services whole
// streams atomically (TX clocks every byte, then RX drains), so DMA-
// clocked bytes queue in the SPI RX FIFO while polled DR writes keep
// the single-slot rx_buffer semantics silicon guests rely on (write-
// only transactions like WREN must not leave readable residue).
static DMA_WRITE_ACTIVE: AtomicBool = AtomicBool::new(false);
pub fn set_dma_write_active(v: bool) { DMA_WRITE_ACTIVE.store(v, Ordering::Relaxed); }
pub(crate) fn dma_write_active() -> bool { DMA_WRITE_ACTIVE.load(Ordering::Relaxed) }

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
// ── Alif CSI frame source + fill jobs (peripherals/alif_csi.rs) ──────────
// Host-fed frame bytes (dcmi_feed_frame pattern; tiled to the programmed
// frame size at capture start) and the staged guest-RAM fill jobs the
// CSI model queues at its CR start write. Jobs drain through the memory
// owner in cpu/mem.rs `service_sync_dma` (a peripheral cannot write RAM).
static CSI_FRAME: OnceLock<Mutex<Option<Vec<u8>>>> = OnceLock::new();
static CSI_JOBS: OnceLock<Mutex<Vec<crate::peripherals::alif_csi::CsiFrameJob>>> = OnceLock::new();
static CSI_JOB_PENDING: AtomicBool = AtomicBool::new(false);
pub fn csi_feed_frame(pixels: &[u8]) {
    *CSI_FRAME.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(pixels.to_vec());
}
pub fn csi_clear() {
    if let Some(m) = CSI_FRAME.get() {
        *m.lock().unwrap() = None;
    }
    if let Some(m) = CSI_JOBS.get() {
        m.lock().unwrap().clear();
    }
    CSI_JOB_PENDING.store(false, Ordering::Relaxed);
}
pub(crate) fn csi_frame() -> Option<Vec<u8>> {
    CSI_FRAME.get()?.lock().unwrap().clone()
}
pub(crate) fn queue_csi_frame_job(job: crate::peripherals::alif_csi::CsiFrameJob) {
    CSI_JOBS.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap().push(job);
    CSI_JOB_PENDING.store(true, Ordering::Relaxed);
}
pub fn csi_job_pending() -> bool {
    CSI_JOB_PENDING.load(Ordering::Relaxed)
}
/// Take every queued CSI fill job without applying it (native pins).
pub(crate) fn take_csi_frame_jobs_all() -> Vec<crate::peripherals::alif_csi::CsiFrameJob> {
    let mut q = CSI_JOBS.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap();
    let jobs: Vec<_> = q.drain(..).collect();
    let empty = q.is_empty();
    drop(q);
    if empty {
        CSI_JOB_PENDING.store(false, Ordering::Relaxed);
    }
    jobs
}
/// Drain queued CSI fill jobs through the memory owner's view.
pub fn drain_csi_frame_jobs(mem: &mut dyn crate::peripherals::alif_csi::CsiMem) -> usize {
    let jobs = take_csi_frame_jobs_all();
    let n = jobs.len();
    for job in &jobs {
        mem.write(job.dest, &job.data);
    }
    n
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
    /// GPDMA linked-list descriptor fetches queued by the GPDMA
    /// SR-read latch (peripherals/gpdma.rs): same contract as
    /// mdma_link_fetches. Entries: (instance slot base, channel,
    /// descriptor address) — the slot base identifies the instance
    /// (several GPDMA-class blocks share a map).
    gpdma_link_fetches: RefCell<Vec<(usize, usize, u32)>>,
    /// AE3 mailbox-USB staged guest-RAM jobs queued by the AlifUsb
    /// model (GO-bit cmd6 descriptor reads/copies, harness
    /// SETUP/OUT DMA): a peripheral cannot read guest RAM, so jobs
    /// stage here and drain through the memory owner (`AlifUsbMem`:
    /// core FlatMemory in runs, a host buffer in tests) into the
    /// model's completion callbacks.
    alif_usb_jobs: RefCell<Vec<crate::peripherals::alif_usb::AlifUsbJob>>,
    /// STM32 DWC2 host-DMA staged guest-RAM jobs queued by the UsbFs
    /// host model (GAHBCFG DMAEN: IN writes at HDMA, OUT arm reads):
    /// same staged-job contract as alif_usb_jobs, drained through the
    /// memory owner (`UsbHostMem`) into `UsbFs::apply_host_dma_job`.
    usb_host_dma_jobs: RefCell<Vec<crate::peripherals::usb::UsbHostDmaJob>>,
    /// Deferred master->slave timer trigger pulses (master names). TIM
    /// advance() runs with its slot borrow held, so TRGO routing cannot
    /// touch other slots inline — pulses queue here and drain at the end
    /// of the system tick, after all slot borrows are released.
    pending_triggers: RefCell<Vec<(String, u32)>>,
    /// SDIO-FIFO DMA transfers staged before the SDIO data phase armed
    /// (see SDIO_DATA_ACTIVE): held here — invisible to the JS driver's
    /// pending count — and released into `pending_dma` by the system
    /// tick once the DPSM is running.
    deferred_sdio_dma: RefCell<Vec<DmaTransfer>>,
    /// Timer-slot cache + instruction-count stamp for the GPIO IDR
    /// live-advance (`advance_timers_for_idr`): slot indices of Timer
    /// instances, built on first use (indices are stable — the slot
    /// vec is fixed after Peripherals construction).
    tim_idr_slots: RefCell<Option<Vec<usize>>>,
    tim_idr_at: Cell<u64>,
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
    ::std::rc::Rc::new(WasmSystem { p, pending_dma: RefCell::new(Vec::new()), mdma_link_fetches: RefCell::new(Vec::new()), gpdma_link_fetches: RefCell::new(Vec::new()), alif_usb_jobs: RefCell::new(Vec::new()), usb_host_dma_jobs: RefCell::new(Vec::new()), pending_triggers: RefCell::new(Vec::new()), deferred_sdio_dma: RefCell::new(Vec::new()), tim_idr_slots: RefCell::new(None), tim_idr_at: Cell::new(u64::MAX) })
}

/// Like `test_dummy_system` but with a caller-supplied device list, for
/// tests that need a peripheral actually bound to an ext device (the
/// binding happens once, at construction).
#[cfg(test)]
pub fn test_system_with(ext: &crate::ext_devices::ExtDevices) -> ::std::rc::Rc<crate::system::System> {
    use crate::peripherals::Peripherals;
    let p = Rc::new(Peripherals::new_wasm(GpioPorts::default(), ext));
    ::std::rc::Rc::new(WasmSystem { p, pending_dma: RefCell::new(Vec::new()), mdma_link_fetches: RefCell::new(Vec::new()), gpdma_link_fetches: RefCell::new(Vec::new()), alif_usb_jobs: RefCell::new(Vec::new()), usb_host_dma_jobs: RefCell::new(Vec::new()), pending_triggers: RefCell::new(Vec::new()), deferred_sdio_dma: RefCell::new(Vec::new()), tim_idr_slots: RefCell::new(None), tim_idr_at: Cell::new(u64::MAX) })
}

pub fn test_system_with_peripherals(p: crate::peripherals::Peripherals) -> ::std::rc::Rc<crate::system::System> {
    ::std::rc::Rc::new(WasmSystem {
        p: Rc::new(p),
        pending_dma: RefCell::new(Vec::new()),
        mdma_link_fetches: RefCell::new(Vec::new()), gpdma_link_fetches: RefCell::new(Vec::new()),
        alif_usb_jobs: RefCell::new(Vec::new()), usb_host_dma_jobs: RefCell::new(Vec::new()),
        pending_triggers: RefCell::new(Vec::new()),
        deferred_sdio_dma: RefCell::new(Vec::new()), tim_idr_slots: RefCell::new(None), tim_idr_at: Cell::new(u64::MAX),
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
        WasmSystem { p, pending_dma: RefCell::new(Vec::new()), mdma_link_fetches: RefCell::new(Vec::new()), gpdma_link_fetches: RefCell::new(Vec::new()), alif_usb_jobs: RefCell::new(Vec::new()), usb_host_dma_jobs: RefCell::new(Vec::new()), pending_triggers: RefCell::new(Vec::new()), deferred_sdio_dma: RefCell::new(Vec::new()), tim_idr_slots: RefCell::new(None), tim_idr_at: Cell::new(u64::MAX) }
    }

    pub fn new_svd(svd_xml: &str) -> Self {
        let gpio = GpioPorts::default();
        let ext = get_ext_devices().lock().unwrap();
        let p = Rc::new(Peripherals::from_svd(svd_xml, gpio, &*ext));
        drop(ext);
        Self::register_software_spis(&p);
        WasmSystem { p, pending_dma: RefCell::new(Vec::new()), mdma_link_fetches: RefCell::new(Vec::new()), gpdma_link_fetches: RefCell::new(Vec::new()), alif_usb_jobs: RefCell::new(Vec::new()), usb_host_dma_jobs: RefCell::new(Vec::new()), pending_triggers: RefCell::new(Vec::new()), deferred_sdio_dma: RefCell::new(Vec::new()), tim_idr_slots: RefCell::new(None), tim_idr_at: Cell::new(u64::MAX) }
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
        // SDIO-FIFO gate (see SDIO_DATA_ACTIVE): a transfer aimed at the
        // SDIO FIFO port while the DPSM is not running waits in the
        // deferred queue — the JS driver must not complete it before
        // the guest's data command. Reads only the mirror atomic (this
        // runs under the DMA slot borrow).
        if is_sdio_fifo_dma(&t) && !sdio_data_active() {
            self.deferred_sdio_dma.borrow_mut().push(t);
            return;
        }
        if is_sdio_fifo_dma(&t) {
            // Wake the in-step drain at the next run-loop boundary: the
            // SDIO arm inside service_sync_dma checks the wire window
            // itself (early wake = one scan + hint recompute).
            sdio_dma_hint_at(instruction_count());
        }
        self.pending_dma.borrow_mut().push(t);
    }

    /// Release deferred SDIO-FIFO transfers into the pending queue once
    /// the SDIO data phase is armed. Called from `tick()` after every
    /// peripheral slot borrow is released.
    pub fn release_deferred_sdio_dma(&self) {
        if !sdio_data_active() {
            return;
        }
        let mut deferred = self.deferred_sdio_dma.borrow_mut();
        if deferred.is_empty() {
            return;
        }
        let mut pending = self.pending_dma.borrow_mut();
        pending.append(&mut deferred);
    }

    /// Queue one master timer's TRGO pulse for end-of-tick routing.
    pub fn queue_trigger(&self, master: String) {
        self.pending_triggers.borrow_mut().push((master, 1));
    }

    /// Queue a bulk count of one master's TRGO pulses (partition-
    /// invariant TIM advance emits closed-form fire counts, §328).
    pub fn queue_trigger_bulk(&self, master: String, count: u32) {
        if count > 0 {
            self.pending_triggers.borrow_mut().push((master, count));
        }
    }

    /// Drain queued TRGO pulses, routing each to slaved timers. Runs at the
    /// end of the system tick with no slot borrows held.
    pub fn drain_triggers(&self) {
        let masters: Vec<(String, u32)> = self.pending_triggers.borrow_mut().drain(..).collect();
        for (m, c) in masters {
            crate::peripherals::tim::route_trgo(self, &m, c);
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

    /// Clone the pending transfer at `index` without removing it (the
    /// JS driver peeks to gate completions on peripheral readiness —
    /// e.g. UART RX DMA must not phantom-complete on an empty queue).
    pub fn peek_pending_dma_transfer(&self, index: usize) -> Option<DmaTransfer> {
        self.pending_dma.borrow().get(index).cloned()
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

    /// Queue one GPDMA linked-list descriptor fetch (instance slot
    /// base, channel, LBAR+LA address). Called by the GPDMA SR-read
    /// latch at block completion with LLR != 0; drained by the
    /// memory owner (core service_sync_dma / tests).
    pub fn queue_gpdma_link_fetch(&self, slot_base: usize, channel: usize, addr: u32) {
        self.gpdma_link_fetches.borrow_mut().push((slot_base, channel, addr));
        set_gpdma_link_pending(true);
    }

    /// Drain queued GPDMA descriptor fetches, reading each 32-byte
    /// descriptor window (up to 8 words; the apply consumes only the
    /// UT1..ULL-selected prefix) through `read_mem` — same bus-master
    /// contract as the MDMA drain. A failed read latches ULEF
    /// instead of staging garbage. Returns the number handled.
    pub fn drain_gpdma_link_fetches_with<F: FnMut(u32, &mut [u8]) -> bool>(&self, mut read_mem: F) -> usize {
        let fetches: Vec<(usize, usize, u32)> = self.gpdma_link_fetches.borrow_mut().drain(..).collect();
        let n = fetches.len();
        for (slot_base, c, addr) in fetches {
            let mut buf = [0u8; 32];
            if read_mem(addr, &mut buf) {
                let mut w = [0u32; 8];
                for i in 0..8 {
                    w[i] = u32::from_le_bytes([buf[i * 4], buf[i * 4 + 1], buf[i * 4 + 2], buf[i * 4 + 3]]);
                }
                crate::peripherals::gpdma::gpdma_apply_link_desc(self, slot_base, c, &w);
            } else {
                crate::peripherals::gpdma::gpdma_link_fetch_failed(self, slot_base, c);
            }
        }
        if self.gpdma_link_fetches.borrow().is_empty() {
            set_gpdma_link_pending(false);
        }
        n
    }

    /// Queue one AE3 mailbox-USB guest-RAM job (peripherals/alif_usb.rs).
    /// Called under the AlifUsb slot borrow (GO write / harness inject);
    /// only touches this system's queue + the pending atomic.
    pub fn queue_alif_usb_job(&self, job: crate::peripherals::alif_usb::AlifUsbJob) {
        self.alif_usb_jobs.borrow_mut().push(job);
        set_alif_usb_job_pending(true);
    }

    pub fn alif_usb_job_count(&self) -> usize {
        self.alif_usb_jobs.borrow().len()
    }

    /// Take every queued AE3 job without applying it (model-only
    /// tests drive `AlifUsb::apply_job` on a held instance directly).
    pub fn take_alif_usb_jobs_all(&self) -> Vec<crate::peripherals::alif_usb::AlifUsbJob> {
        let jobs: Vec<_> = self.alif_usb_jobs.borrow_mut().drain(..).collect();
        if self.alif_usb_jobs.borrow().is_empty() {
            set_alif_usb_job_pending(false);
        }
        jobs
    }

    /// Drain queued AE3 jobs through the memory owner's view
    /// (`AlifUsbMem`): each job applies desc reads/copies, ring
    /// appends and completion state on the AlifUsb slot. Jobs whose
    /// slot is absent (map without the AE3 claim) drop silently.
    /// Returns the number of jobs handled.
    pub fn drain_alif_usb_jobs(&self, mem: &mut dyn crate::peripherals::alif_usb::AlifUsbMem) -> usize {
        let jobs: Vec<_> = self.alif_usb_jobs.borrow_mut().drain(..).collect();
        let n = jobs.len();
        for job in jobs {
            for slot in &self.p.peripherals {
                let mut b = slot.peripheral.borrow_mut();
                if let Some(u) = b.as_any_mut().downcast_mut::<crate::peripherals::alif_usb::AlifUsb>() {
                    u.apply_job(job, self, mem);
                    break;
                }
            }
        }
        if self.alif_usb_jobs.borrow().is_empty() {
            set_alif_usb_job_pending(false);
        }
        n
    }

    /// Queue one STM32 DWC2 host-DMA guest-RAM job (peripherals/usb.rs).
    /// Called under the UsbFs slot borrow (HCCHAR arm / IN completion);
    /// only touches this system's queue + the pending atomic.
    pub fn queue_usb_host_dma_job(&self, job: crate::peripherals::usb::UsbHostDmaJob) {
        self.usb_host_dma_jobs.borrow_mut().push(job);
        set_usb_host_dma_pending(true);
    }

    pub fn usb_host_dma_job_count(&self) -> usize {
        self.usb_host_dma_jobs.borrow().len()
    }

    /// Take every queued host-DMA job without applying it (model-only
    /// tests drive `UsbFs::apply_host_dma_job` on a held instance).
    pub fn take_usb_host_dma_jobs_all(&self) -> Vec<crate::peripherals::usb::UsbHostDmaJob> {
        let jobs: Vec<_> = self.usb_host_dma_jobs.borrow_mut().drain(..).collect();
        if self.usb_host_dma_jobs.borrow().is_empty() {
            set_usb_host_dma_pending(false);
        }
        jobs
    }

    /// Drain queued host-DMA jobs through the memory owner's view
    /// (`UsbHostMem`): each job applies its RAM move on the UsbFs slot
    /// whose IRQ line matches the job's originating instance (FS/HS/
    /// OTG2 cores share the model; fragmented FS seats forward through
    /// `core_rc`). Jobs with no matching slot drop silently. Returns
    /// the number of jobs handled.
    pub fn drain_usb_host_dma_jobs(&self, mem: &mut dyn crate::peripherals::usb::UsbHostMem) -> usize {
        let jobs: Vec<_> = self.usb_host_dma_jobs.borrow_mut().drain(..).collect();
        let n = jobs.len();
        let mut handled = 0usize;
        for (idx, job) in jobs.iter().enumerate() {
            // try_borrow guard: a drain attempted while a UsbFs slot is
            // borrowed (model-only contexts) requeues instead of
            // panicking; the pending flag stays set for the next drain.
            let mut busy = false;
            let mut applied = false;
            for slot in &self.p.peripherals {
                let Ok(mut b) = slot.peripheral.try_borrow_mut() else {
                    busy = true;
                    break;
                };
                if let Some(u) = b.as_any_mut().downcast_mut::<crate::peripherals::usb::UsbFs>() {
                    if u.irq() == job.irq {
                        u.apply_host_dma_job(job, mem);
                        applied = true;
                    }
                } else if let Some(f) = b.as_any_mut().downcast_mut::<crate::peripherals::usb::UsbFsFrag>() {
                    let rc = f.core_rc();
                    let Ok(mut c) = rc.try_borrow_mut() else {
                        busy = true;
                        break;
                    };
                    if c.irq() == job.irq {
                        c.apply_host_dma_job(job, mem);
                        applied = true;
                    }
                }
                if applied {
                    break;
                }
            }
            if busy {
                let mut q = self.usb_host_dma_jobs.borrow_mut();
                q.extend(jobs[idx..].iter().map(|j| crate::peripherals::usb::UsbHostDmaJob {
                    irq: j.irq,
                    kind: match &j.kind {
                        crate::peripherals::usb::UsbHostDmaKind::Write { addr, data } =>
                            crate::peripherals::usb::UsbHostDmaKind::Write { addr: *addr, data: data.clone() },
                        crate::peripherals::usb::UsbHostDmaKind::ReadStage { ch, addr, len } =>
                            crate::peripherals::usb::UsbHostDmaKind::ReadStage { ch: *ch, addr: *addr, len: *len },
                    },
                }));
                drop(q);
                set_usb_host_dma_pending(true);
                return handled;
            }
            handled += 1;
        }
        if self.usb_host_dma_jobs.borrow().is_empty() {
            set_usb_host_dma_pending(false);
        }
        let _ = n;
        handled
    }

    pub fn mark_dma_completed(&self, slot: usize, _success: bool) {
        // ADC-DR pacing gate: the JS driver completes a staged ADC DMA
        // buffer in one step (repeated DR copies), which would latch
        // TCIF + pend the DMA IRQ every step (~98% duty, priority-
        // starving USB on ArduPilot). Silicon completes one element
        // per conversion: hold the completion (requeue the transfer,
        // no TCIF/IRQ) until the staged-conversion queue can fill the
        // buffer, then consume those samples and complete for real.
        if slot < DMA_SLOTS && is_adc_dr(DMA_STREAM_PERI[slot].load(Ordering::Acquire)) {
            let need = DMA_STREAM_ELEMS[slot].load(Ordering::Acquire) as usize;
            if need > 0 && adc_dma_queue_len() < need {
                if let Some(t) = dma_last_xfer(slot) {
                    self.queue_dma_transfer(t);
                }
                return;
            }
            let _ = adc_take_dma_n(need);
        }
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
        // SDIO/SDMMC TX ordering: a completed DMA stream whose port is
        // an SDIO FIFO releases that instance's DATAEND gate (silicon
        // pend order DMA-TC before DATAEND; sdio.rs poll_data_done).
        if slot < DMA_SLOTS {
            let peri = DMA_STREAM_PERI[slot].load(Ordering::Acquire);
            if peri != 0 {
                for pslot in &self.p.peripherals {
                    let mut b = pslot.peripheral.borrow_mut();
                    if let Some(sd) = b.as_any_mut().downcast_mut::<crate::peripherals::sdio::Sdio>() {
                        if sd.fifo_port() == peri {
                            sd.note_dma_tc();
                        }
                    }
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

    /// Advance every timer once at the current instruction count
    /// (GPIO IDR live evaluation, called from the GPIO read arm):
    /// advance() republishes the OCx/OCxN pin words, so a guest (or
    /// host) IDR read inside one step slice sees counter-accurate
    /// pin levels instead of the last step-end tick's. No-op when
    /// called again at the same instruction count. Timer slots only
    /// (cached indices, built on first use); try_borrow_mut skips a
    /// slot held by an outer borrow — this runs under the GPIO
    /// peripheral's slot borrow, never a timer's.
    pub fn advance_timers_for_idr(&self) {
        let now = instruction_count();
        if self.tim_idr_at.get() == now { return; }
        self.tim_idr_at.set(now);
        let slots = {
            let mut cache = self.tim_idr_slots.borrow_mut();
            if cache.is_none() {
                let mut v = Vec::new();
                for (i, slot) in self.p.peripherals.iter().enumerate() {
                    if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
                        if b.as_any_mut().downcast_mut::<crate::peripherals::tim::Timer>().is_some() {
                            v.push(i);
                        }
                    }
                }
                *cache = Some(v);
            }
            cache.as_ref().unwrap().clone()
        };
        for i in slots {
            if let Ok(mut b) = self.p.peripherals[i].peripheral.try_borrow_mut() {
                b.tick(self);
            }
        }
    }

    pub fn tick(&self) {
        let p = self.p.clone();
        for slot in &p.peripherals {
            slot.peripheral.borrow_mut().tick(self);
        }
        self.drain_triggers();
        self.release_deferred_sdio_dma();
        // (timers advance here via their tick() slots; cycle-point
        // advances happen in Cpu::run via advance_timers_due, §328.)
        crate::peripherals::can::arbitrate_bus(self);
        // FDCAN shared-bus arbitration (fdcan.rs header contract:
        // "called from WasmSystem::tick"). Was never wired: staged
        // FDCAN frames only completed when native tests called
        // arbitrate_in by hand, so no FDCAN guest could finish a
        // transmission in wasm. Early-outs on an empty staged queue.
        crate::peripherals::fdcan::arbitrate_bus(self);
        p.nvic.borrow_mut().maybe_set_systick_intr_pending();
        // Phase 2: CPU2's SysTick fire state lives in nvic2 — tick it
        // too (a no-op while unarmed: one Option check).
        p.nvic2.borrow_mut().maybe_set_systick_intr_pending();
    }

    /// Advance every TIM peripheral to the live instruction count and
    /// recompute the next-due hint (§328 cycle-point sweeps: called
    /// from Cpu::run when TIM_NEXT_DUE is reached, so update/compare
    /// IRQs pend within ≤16 insts of their true cycle instead of at
    /// step-end sweeps). Partition-invariant by construction.
    pub fn advance_timers_due(&self) {
        let mut best = u64::MAX;
        for slot in &self.p.peripherals {
            let mut b = slot.peripheral.borrow_mut();
            if let Some(t) = b.as_any_mut().downcast_mut::<crate::peripherals::tim::Timer>() {
                t.advance(self);
                best = best.min(t.next_due_stamp(self));
            }
        }
        set_tim_next_due(best);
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
    SECURE_FAULT_VALID.store(false, Relaxed);
    SECURE_FAULT_BITS.store(0, Relaxed);
    SECURE_FAULT_ADDR.store(0, Relaxed);
    SECURE_FAULT_HAS_ADDR.store(false, Relaxed);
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
/// Guest-reset hygiene: clear every RUNTIME queue/mirror the previous
/// guest left in process globals (staged CAN/FDCAN frames, ETH polls,
/// audio capture, tap residues, pin/clock/DMA mirrors, fault channels).
/// Called by lib.rs init/init_svd/init_svd_chip right after installing
/// the fresh system, so the JS fullReset/watchdogReboot path (model
/// reinit WITHOUT reset_state — that export wipes the device
/// registrations the fresh system just snapshotted) still drops them
/// instead of delivering stale state into the rebooted guest.
/// Deliberately PRESERVED here (turnover clears them in
/// `reset_globals`): EXT_DEVICES + SOFTWARE_SPI_CONFIGS registrations,
/// ADC overrides, registered device images (QSPI flash), the RNG
/// entropy pool, the host WAV source (media, not guest state), the
/// reset-CAUSE flags (RCC_CSR readout after a watchdog reboot), the
/// v8-M/TZ latches (paired with the persistent CPU object; per-instance
/// JS setters re-assert them after init), CLOCK_PPM + the cache master
/// (host knobs), DCMI sync levels (external pins), trace + debug halt
/// (host session). INSTRUCTION_COUNT stays monotonic by design.
/// UART_OUTPUT is likewise host-observed state, turnover-only: the JS
/// driver drains it AFTER `step()` returns, while `watchdogReboot`
/// (inside the step) reinits the model — clearing it here would
/// destroy the triggering step's undrained text (proven:
/// wwdg_window_demo lost "alive 4"/"trigger..." at its deliberate
/// violation reset). Every other queue above is drained by the driver
/// inside the step, before the watchdog check.
pub fn reset_runtime_state() {
    use std::sync::atomic::Ordering::Relaxed;
    if let Some(m) = SPI_TAP_EVENTS.get() { m.lock().unwrap().clear(); }
    if let Some(m) = SPI_TAP_MISO.get() { m.lock().unwrap().clear(); }
    if let Some(m) = FSMC_TAP_EVENTS.get() { m.lock().unwrap().clear(); }
    if let Some(m) = FSMC_TAP_DATA.get() { m.lock().unwrap().clear(); }
    if let Some(m) = I2C_TAP_TX.get() { m.lock().unwrap().clear(); }
    if let Some(m) = I2C_TAP_RX.get() { m.lock().unwrap().clear(); }
    if let Some(m) = I2C_TAP_RX_STALE.get() { m.lock().unwrap().clear(); }
    if let Some(m) = ADC_DMA_QUEUE.get() { m.lock().unwrap().clear(); }
    if let Some(m) = CAN_STAGED.get() { m.lock().unwrap().clear(); }
    crate::peripherals::fdcan::fdcan_clear_staged();
    crate::peripherals::dma2d::clear_job();
    if let Some(m) = I2C_IRQ_DUE.get() { m.lock().unwrap().clear(); }
    I2C_IRQ_DUE_NONEMPTY.store(false, Relaxed);
    crate::peripherals::rtc::cal_accum_clear();
    if let Some(m) = AUDIO_CAPTURE.get() { m.lock().unwrap().clear(); }
    if let Some(m) = DCMI_FRAME.get() { *m.lock().unwrap() = None; }
    crate::system::csi_clear();
    *FLASH_ERASE.lock().unwrap() = None;
    DMA_READ_ACTIVE.store(false, Relaxed);
    DMA_WRITE_ACTIVE.store(false, Relaxed);
    FLASH_PROGRAMMING.store(false, Relaxed);
    FLASH_ACR.store(0, Relaxed);
    WATCHDOG_RESET_EVENT.store(false, Relaxed);
    MPU_ENABLED.store(false, Relaxed);
    ANY_PENDING.store(false, Relaxed);
    CURRENT_SECURE.store(true, Relaxed);
    SECURE_FAULT_VALID.store(false, Relaxed);
    SECURE_FAULT_BITS.store(0, Relaxed);
    SECURE_FAULT_ADDR.store(0, Relaxed);
    SECURE_FAULT_HAS_ADDR.store(false, Relaxed);
    MPU_FAULT_VALID.store(false, Relaxed);
    ALIGN_FAULT_VALID.store(false, Relaxed);
    BUS_FAULT_VALID.store(false, Relaxed);
    MDMA_LINK_PENDING.store(false, Relaxed);
    GPDMA_LINK_PENDING.store(false, Relaxed);
    ALIF_USB_JOB_PENDING.store(false, Relaxed);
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
    SDIO_DATA_ACTIVE.store(false, Relaxed);
    SDIO_DMA_NEXT_DUE.store(u64::MAX, Relaxed);
    TIM_NEXT_DUE.store(u64::MAX, Relaxed);
    SDIO_D0_BUSY_UNTIL.store(0, Relaxed);
    SDIO_D0_POWERED.store(false, Relaxed);
    ETH_DMASR_MIRROR.store(0, Relaxed);
    MCO1_SRC_HZ.store(0, Relaxed);
    MCO1_SYSCLK_HZ.store(0, Relaxed);
    MCO1_DIV.store(1, Relaxed);
    MCO2_SRC_HZ.store(0, Relaxed);
    MCO2_SYSCLK_HZ.store(0, Relaxed);
    MCO2_DIV.store(1, Relaxed);
    PCLK1_HZ.store(0, Relaxed);
    MCO_GPIOA_MODER.store(0, Relaxed);
    MCO_GPIOA_AFRH.store(0, Relaxed);
    MCO_GPIOC_MODER.store(0, Relaxed);
    MCO_GPIOC_AFRH.store(0, Relaxed);
    for i in 0..TIM_PIN_SLOTS { TIM_PIN_WORDS[i].store(0, Relaxed); }
    for i in 0..17 { ALIF_PAD_WORDS[i].store(0, Relaxed); ALIF_PAD_STAMPS[i].store(0, Relaxed); }
    AFIO_F1_PRESENT.store(false, Relaxed);
    AFIO_F1_MAPR.store(0, Relaxed);
    for i in 0..17 {
        F1_GPIO_CRL[i].store(0, Relaxed);
        F1_GPIO_CRH[i].store(0, Relaxed);
        TIM_GPIO_MODER[i].store(0, Relaxed);
        TIM_GPIO_AFRL[i].store(0, Relaxed);
        TIM_GPIO_AFRH[i].store(0, Relaxed);
    }
    ETH_TSTS.store(false, Relaxed);
    ETH_TX_PAUSE_UNTIL.store(0, Relaxed);
    ETH_DONE.store(0, Relaxed);
    ETH_TX_DESC_ADDR.store(0, Relaxed);
    ETH_RX_DESC_ADDR.store(0, Relaxed);
    crate::peripherals::dac::DAC_OUT1_LEVEL.store(0, Relaxed);
    crate::peripherals::dac::DAC_OUT2_LEVEL.store(0, Relaxed);
    crate::cpu::mem::reset_cache_mirrors();
    for i in 0..DMA_SLOTS {
        DMA_COMPLETED[i].store(false, Relaxed);
        DMA_STREAM_IRQ[i].store(-1, Relaxed);
        DMA_STREAM_FLAGS[i].store(0, Relaxed);
        DMA_STREAM_PERI[i].store(0, Relaxed);
        DMA_STREAM_ELEMS[i].store(0, Relaxed);
    }
    if let Some(m) = DMA_LAST_XFER.get() {
        for s in m.lock().unwrap().iter_mut() { *s = None; }
    }
    // NOTE: deliberately NOT resetting INSTRUCTION_COUNT here — peripherals
    // capture last_tick at construction; zeroing the global afterwards makes
    // elapsed = now.wrapping_sub(last_tick) enormous and breaks tick logic.
    // INSTRUCTION_COUNT.store(0, Relaxed);
}

pub fn reset_globals() {
    use std::sync::atomic::Ordering::Relaxed;
    if let Some(m) = EXT_DEVICES.get() { *m.lock().unwrap() = ExtDevices::default(); }
    if let Some(m) = SOFTWARE_SPI_CONFIGS.get() { m.lock().unwrap().clear(); }
    if let Some(m) = UART_OUTPUT.get() { m.lock().unwrap().clear(); }
    if let Some(m) = ADC_OVERRIDES.get() { m.lock().unwrap().clear(); }
    crate::peripherals::rng::rng_clear_entropy();
    crate::peripherals::qspi::qspi_clear_flash();
    crate::peripherals::octospi::octospi_clear_flash();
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
    CLOCK_PPM.store(0, Relaxed);
    V8M_ACTIVE.store(false, Relaxed);
    SECURE_ONLY_ACTIVE.store(false, Relaxed);
    TZ_ACTIVE.store(false, Relaxed);
    GTZC_PRESENT.store(false, Relaxed);
    GTZC_TZEN.store(true, Relaxed);
    crate::cpu::mem::set_cache_enabled(false);
    // Debug-halt is emulator session state, not peripheral state: a fresh
    // instance must not inherit a frozen clock from a previous test.
    crate::peripherals::dbgmcu::dbgmcu_set_halt(false);
    // Debug fabric is session state too: breakpoints/watchpoints, the
    // halt, trips, and DP/AP storage never leak into a fresh instance.
    crate::debug_fabric::reset_all();
    reset_runtime_state();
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

#[cfg(test)]
mod reinit_hygiene_tests {
    use super::*;
    use std::sync::atomic::Ordering;

    // These pins mutate process globals through the same entry point the
    // JS guest-reset path uses (reinitModel -> init_svd_chip/init), so
    // they assume the single-threaded battery (`--test-threads=1`, the
    // repo convention for global-state pins). The lock only serializes
    // the pins against each other.
    static RESET_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn drain_can() { let _ = can_take_staged(); }

    #[test]
    fn reinit_clears_staged_can_eth_audio_and_mirrors() {
        let _g = RESET_TEST_LOCK.lock().unwrap();
        drain_can();
        can_stage_tx(CanFrame {
            node: 1, mailbox: 0, id: 0x123, ext: false, rtr: false, dlc: 8,
            data: *b"RESETME!", loopback: false, fd: false, fd_len: 0,
            fd_data: [0u8; 64],
        });
        eth_signal_tx_poll(0xAAAA_0000);
        eth_signal_rx_poll(0xBBBB_0000);
        eth_set_done(3);
        audio_capture_push(0x4242);
        tim_pin_publish(2, 0x0000_FFFF);
        i2c_defer_irq(49);
        pend_secure_fault(0x10, Some(0x2000_0000));
        request_watchdog_reset(1);
        assert!(secure_fault_pending());
        // The guest-reset path: JS fullReset/watchdogReboot reinit the
        // model via init_svd_chip/init WITHOUT reset_state (that export
        // is turnover-only: it wipes the registered device list).
        crate::init();
        assert!(can_take_staged().is_empty(), "staged CAN frame survived reinit");
        assert!(!eth_is_tx_poll() && !eth_is_rx_poll(), "ETH polls survived reinit");
        assert_eq!(eth_take_done(), 0, "ETH done bits survived reinit");
        assert_eq!(eth_get_tx_desc_addr(), 0);
        assert_eq!(eth_get_rx_desc_addr(), 0);
        assert!(audio_take_capture().is_empty(), "audio capture survived reinit");
        assert_eq!(tim_pin_word(2), 0, "TIM pin mirror survived reinit");
        assert!(!I2C_IRQ_DUE_NONEMPTY.load(Ordering::Relaxed), "deferred I2C IRQ flag survived reinit");
        assert!(i2c_irq_due().lock().unwrap().is_empty(), "deferred I2C IRQ queue survived reinit");
        assert!(!secure_fault_pending(), "latched SecureFault survived reinit");
        // Silicon carve-out: the reset-CAUSE flags survive a guest reset
        // (firmware reads them via RCC_CSR after rebooting); the consumable
        // watchdog EVENT does not.
        assert!(iwdg_reset_flag(), "IWDG cause flag must survive reinit");
        assert!(!is_watchdog_reset_requested(), "watchdog EVENT must not survive reinit");
        clear_watchdog_reset_flags();
    }

    #[test]
    fn runtime_preserves_host_config_turnover_clears_it() {
        let _g = RESET_TEST_LOCK.lock().unwrap();
        drain_can();
        audio_clear();
        let wav = super::audio_tests::make_pcm16_wav(&[11, 22, 33], 1);
        assert!(audio_load_wav(&wav).is_ok());
        get_uart_output().lock().unwrap().push_str("keepme");
        request_watchdog_reset(2);
        crate::init();
        assert_eq!(audio_source_remaining(), 3, "host WAV must survive guest reinit");
        assert!(wwdg_reset_flag(), "cause flag must survive guest reinit");
        // UART_OUTPUT is drained by the JS driver after step() returns;
        // a guest reset inside the step must not destroy undrained text.
        assert!(get_uart_output().lock().unwrap().contains("keepme"),
            "undrained UART must survive guest reinit");
        reset_globals();
        assert_eq!(audio_source_remaining(), 0, "turnover must drop host WAV");
        assert!(!wwdg_reset_flag(), "turnover must drop cause flags");
        assert!(get_uart_output().lock().unwrap().is_empty(),
            "turnover must drop undrained UART");
    }

    #[test]
    fn reset_clears_tap_stale_and_dma_irq_sentinel() {
        let _g = RESET_TEST_LOCK.lock().unwrap();
        drain_can();
        i2c_tap_rx_push_addr("RESETTEST", 0x42, &[1, 2, 3]);
        i2c_tap_rx_mark_stale("RESETTEST", 0x42);
        set_dma_intr_info(3, 61, 7);
        reset_runtime_state();
        assert_eq!(DMA_STREAM_IRQ[3].load(Ordering::Relaxed), -1,
            "DMA IRQ slot must reset to the -1 sentinel");
        // The pre-reset stale segment must not survive: a post-reset
        // prefill is fresh and clear_stale must not drain it.
        i2c_tap_rx_push_addr("RESETTEST", 0x42, &[9]);
        i2c_tap_rx_clear_stale("RESETTEST", 0x42);
        assert_eq!(i2c_tap_rx_pop("RESETTEST", 0x42), 9,
            "pre-reset stale count drained the fresh byte");
    }
}
