use std::sync::atomic::{AtomicPtr, Ordering};
use wasm_bindgen::prelude::*;

mod system;
/// [`System`] handle + the peripheral-owning constructor, re-exported
/// for the out-of-crate MMIO fuzz harness (`tests/mmio_fuzz.rs`).
pub use system::System;
#[doc(hidden)]
pub use system::test_system_with_peripherals;
pub mod debug_fabric;
pub mod peripherals;
pub mod ext_devices;
pub mod cpu;
mod tb_emit;
mod tb_xlate;

use system::WasmSystem;

// The process-wide system instance. This used to be a `OnceLock`, which
// accepts only the FIRST value: every later `init()` was silently discarded
// and a second emulator instance in the same process kept running on the
// FIRST instance's entire peripheral tree. That was the root cause of the
// old "one firmware per process" rule.
//
// It is now an AtomicPtr to a leaked Box, so `init()`/`init_svd()` can
// replace it while `sys()` still hands out a `&'static`. The previous
// WasmSystem is deliberately LEAKED rather than dropped: `sys()` has already
// handed out `&'static` references that may still be live on the stack (an
// in-flight MMIO callback re-entering from the CPU core), so freeing the old
// one would dangle. A system is a few hundred KB and instances are created
// once per firmware, so the leak is bounded by firmware count.
//
// An earlier attempt at this same change appeared to regress test_exti and
// test_audio. The real cause was on the JS side: site/emulator.js called
// `init_svd(svd)` and then `init()`, which is a no-op under OnceLock but
// clobbers the SVD-built system with the hardcoded map once SYS is
// replaceable. That call is now conditional; those two tests are the
// canaries for this code.
static SYS: AtomicPtr<WasmSystem> = AtomicPtr::new(std::ptr::null_mut());

pub(crate) fn sys() -> &'static WasmSystem {
    let p = SYS.load(Ordering::Acquire);
    assert!(!p.is_null(), "WasmSystem not initialized");
    // SAFETY: p came from Box::into_raw in set_sys and is never freed.
    unsafe { &*p }
}

/// Install a fresh system, leaking the previous one (see SYS above).
fn set_sys(s: WasmSystem) {
    SYS.store(Box::into_raw(Box::new(s)), Ordering::Release);
}

#[cfg(test)]
pub(crate) fn init_svd_for_test(s: WasmSystem) {
    // Fresh fault channels per instance: a pended-but-unconsumed fault
    // (e.g. a test that faults deliberately) must not leak into the next
    // test's run loop and halt it at pc=entry with op=0xDEAD (observed:
    // every test after a faulting one died at its first instruction).
    crate::system::clear_fault_channels();
    crate::peripherals::dbgmcu::dbgmcu_set_halt(false);
    set_sys(s);
}

/// Install a system built any other way (e.g. the hardcoded map, for
/// model-level tests that must not depend on test-data files). Test-only.
#[cfg(test)]
pub(crate) fn init_for_test(s: WasmSystem) {
    crate::system::clear_fault_channels();
    crate::peripherals::dbgmcu::dbgmcu_set_halt(false);
    set_sys(s);
}

/// Initialize the emulator with hardcoded peripheral map.
/// Must be called after adding all ext devices (add_spi_flash, add_i2c_eeprom).
#[wasm_bindgen]
pub fn init() {
    console_error_panic_hook::set_once();
    set_sys(WasmSystem::new());
    // Guest-reset path (JS fullReset/watchdogReboot reinit without
    // reset_state): drop the previous guest's runtime queues/mirrors.
    system::reset_runtime_state();
}

/// Initialize the emulator from an SVD XML string (e.g., STM32F407.svd).
/// Must be called after adding all ext devices (add_spi_flash, add_i2c_eeprom).
#[wasm_bindgen]
pub fn init_svd(svd_xml: &str) {
    console_error_panic_hook::set_once();
    set_sys(WasmSystem::new_svd(svd_xml));
    system::reset_runtime_state();
}

/// Initialize from SVD + chip name for per-chip identity (DBGMCU IDCODE
/// DEV_ID: pass 'stm32f401' | 'stm32f411' | 'stm32f407' | 'stm32f429' |
/// 'stm32f746'; unknown names keep the F407 default). Must be called after
/// adding all ext devices, like init_svd.
#[wasm_bindgen]
pub fn init_svd_chip(svd_xml: &str, chip: &str) {
    console_error_panic_hook::set_once();
    let sys = WasmSystem::new_svd(svd_xml);
    let dev: Option<u16> = match chip.to_ascii_lowercase().as_str() {
        c if c.contains("f401") => Some(0x423),
        c if c.contains("f411") => Some(0x431),
        c if c.contains("f303") => Some(0x446), // F303xE (Nucleo-F303RE); xC = 0x422
        c if c.contains("h743") => Some(0x450),
        c if c.contains("h745") => Some(0x450),
        // STM32F42xxx/F43xxx DEV_ID 0x419 (stm32f4xx_ll_system.h
        // note; F427/F437/F429/F439 share it — the F427/F439 SVD
        // reset word 0x10006411 is a template error).
        c if c.contains("f429") || c.contains("f427")
            || c.contains("f437") || c.contains("f439") => Some(0x419),
        // STM32F410xx DEV_ID 0x458 (stm32f4xx_ll_system.h note).
        c if c.contains("f410") => Some(0x458),
        // F746/F756 share DEV_ID 0x449 (ST-LINK chipid table +
        // CubeProgrammer logs, boards.js f746 note; the F756 SVD is
        // census-identical to F746 — 88 peripherals, same bases).
        c if c.contains("f746") || c.contains("f756") => Some(0x449),
        c if c.contains("wb55") => Some(0x495),
        // STM32F2 family (F205/F207/F215/F217): DEV_ID 0x411 (RM0090
        // DBGMCU IDCODE table; ASSUMPTION — the CMSIS header defines
        // only the IDCODE masks, no value, and no local source pins
        // REV_ID, so Dbgmcu::set_idcode reconstructs 0x1001_6411).
        c if c.contains("f205") || c.contains("f207")
            || c.contains("f215") || c.contains("f217") => Some(0x411),
        c if c.contains("f407") => Some(0x413),
        // F417 shares the F405/F407 DEV_ID 0x413 (RM0090 table; in-tree
        // dbgmu.rs note, OpenOCD-sourced).
        c if c.contains("f417") => Some(0x413),
        // STM32F446xC/E DEV_ID 0x423 (RM0390) and F412xC/E 0x422
        // (RM0409) — ASSUMPTION: no local source pins these values
        // (CMSIS headers define only the field masks), same caveat
        // class as the F207 arm above. No in-tree firmware branches
        // on DEV_ID, so a wrong guess degrades to a mislabelled
        // DBGMCU read only.
        c if c.contains("f446") => Some(0x423),
        c if c.contains("f412") => Some(0x422),
        // Variants round-3 (2026-12-14): F469/F479 DEV_ID 0x434 and
        // F765/F767/F769/F777/F779 0x451 are sourced from ST
        // stm32f4xx_ll_system.h / stm32f7xx_ll_system.h device-ID
        // notes (core 2.12.0; F765II record 2026-12-14 — the
        // ll_system.h note covers STM32F76xxx, DEV_ID 0x451).
        // H742/H750 share the H7 DEV_ID 0x450
        // (STM32H7_DEV_ID in stm32h742xx.h / stm32h750xx.h).
        // G491 0x479 is an ASSUMPTION: no local header pins it
        // (CubeProgrammer/edbg tables report 0x479; unverified
        // against a local source), same caveat class as F446 above.
        c if c.contains("f469") || c.contains("f479") => Some(0x434),
        c if c.contains("f765") || c.contains("f769")
            || c.contains("f777") || c.contains("f779") => Some(0x451),
        c if c.contains("h742") || c.contains("h750") => Some(0x450),
        c if c.contains("g491") => Some(0x479),
        // Cortex-M33 variants (S5a, 2026-12-14): U575/U585 0x483,
        // H563/H573 0x485, L552/L562 0x4B2 — ASSUMPTION: no in-tree
        // source pins the numeric values (CMSIS headers define only
        // the IDCODE field masks; OpenOCD stm32x5x scripts carry no
        // expected_ids). Same caveat class as the F446/G491 arms.
        c if c.contains("u575") || c.contains("u585") => Some(0x483),
        c if c.contains("h563") || c.contains("h573") => Some(0x485),
        c if c.contains("l552") || c.contains("l562") => Some(0x4B2),
        // STM32F405RG/VG and F415OG share the F405/F407 DEV_ID 0x413
        // (RM0090 table; in-tree dbgmcu.rs note lists F405/F415/F407/
        // F417 = 0x413, silicon-verified via OpenOCD).
        c if c.contains("f405") || c.contains("f415") => Some(0x413),
        // STM32F767ZI DEV_ID 0x451 sourced (stm32f7xx_ll_system.h:
        // "For STM32F77xxx and STM32F76xxx devices, the device ID is
        // 0x451"); STM32F413ZH DEV_ID 0x463 sourced
        // (stm32f4xx_ll_system.h: "For STM32F413xx and STM32F423xx
        // devices, the device ID is 0x463").
        c if c.contains("f767") => Some(0x451),
        c if c.contains("f413") => Some(0x463),
        // STM32L432KC DEV_ID 0x435 (RM0394 L43x/L44x; OpenOCD
        // DEVID_STM32L43_L44XX) and STM32G431KB DEV_ID 0x468 (RM0440
        // G43x/G44x; OpenOCD DEVID_STM32G43_G44XX + ST Community
        // G431RB readback) — ASSUMPTION, same caveat class as above.
        c if c.contains("l432") => Some(0x435),
        c if c.contains("g431") => Some(0x468),
        // STM32G474RE DEV_ID 0x466 and STM32L476RG DEV_ID 0x461 —
        // ASSUMPTION: values carried by the boards.js/CHIPS records
        // (and the docs-audit cross-check); no local header pins the
        // numerics (stm32g4xx_ll_system.h / stm32l4xx_ll_system.h
        // define only the DEV_ID field masks). Same caveat class
        // as the G491/F446 arms above. Pinned in
        // site/test_periph_mock_consumer.mjs t_dbgmcu_idcode.
        c if c.contains("g474") => Some(0x466),
        c if c.contains("l476") => Some(0x461),
        // STM32L496 DEV_ID 0x462 — ASSUMPTION: next in the L4
        // sequence after L476 0x461 (RM0432 device-ID table class;
        // stm32l4xx_ll_system.h defines only the DEV_ID field mask,
        // no local source pins the L496 numeric — same caveat class
        // as the l476 arm above).
        c if c.contains("l496") => Some(0x462),
        // STM32F103CB DEV_ID 0x410 sourced (stm32f1xx_ll_system.h:
        // "For Medium Density devices, the device ID is 0x410" —
        // the xB medium-density line; Low=0x412, High=0x414).
        c if c.contains("f103") => Some(0x410),
        // STM32F0 (RM0091 DBGMCU IDCODE table): F030x8 = 0x440,
        // F030xC = 0x442, F030x4/x6 small = 0x444, F07x = 0x445,
        // bxCAN parts (F042/F048/F072) = 0x448. Our boards: F030R8
        // (x8) 0x440; F042 + F072 (CAN) 0x448. Values per the
        // ST-community RM0091 table; REV_ID half stays the generic
        // reconstruction (set_idcode fallback).
        c if c.contains("f030") => Some(0x440),
        c if c.contains("f042") || c.contains("f072") => Some(0x448),
        // STM32G071 DEV_ID 0x460 — ASSUMPTION: the G0 family chip IDs
        // are 0x456/0x460/0x466/0x467 (OpenOCD stm32g0x-derived
        // lists); RM0444's per-part table was not locally available
        // to pin G071/G081 vs G030/G050. No in-tree firmware branches
        // on DEV_ID, so a wrong guess degrades to a mislabelled
        // DBGMCU read only (same caveat class as F446/F412 above).
        c if c.contains("g071") => Some(0x460),
        // STM32G070 DEV_ID 0x460 — same family value class as
        // G071/G081 (stm32g0xx_ll_system.h pins G081xx = 0x460);
        // no local source pins G070 specifically (ASSUMPTION, same
        // caveat class as the G071 arm above). STM32G030 = 0x456
        // (first value of the OpenOCD G0 family ID list
        // 0x456/0x460/0x466/0x467; ASSUMPTION, unverified locally).
        c if c.contains("g070") => Some(0x460),
        c if c.contains("g030") => Some(0x456),
        // STM32N647/N657 DEV_ID 0x486 — sourced from the official
        // SVD itself: DBGMCU_IDCODE.DEV_ID enumerated value
        // "B_0x486" (Keil.STM32N6xx_DFP 1.2.2 STM32N657.svd,
        // census 2026-12-15). The DBGMCU seat on this map is the
        // APB block @0x44001000 (pin loop below).
        c if c.contains("n657") || c.contains("n647") => Some(0x486),
        // Final-boards wave 2 (2026-12-15): L052 DEV_ID 0x417 (ST
        // community RM0376 Cat-3 table: L052/L053 = 417; stlink
        // chipid.h STLINK_CHIPID_STM32_L0 = 0x417); U031 0x459
        // sourced from the SVD's own DBGMCU_IDCODE.DEV_ID enum
        // ("STM32U031xx" = B_0x459); C031 0x453 sourced from
        // stm32c0xx_ll_system.h (DEV_ID==0x453 branch documents
        // STM32C031 packages). F103C8 rides the f103 arm above
        // (0x410 medium-density, shared with F103CB).
        c if c.contains("l052") => Some(0x417),
        c if c.contains("u031") => Some(0x459),
        c if c.contains("c031") => Some(0x453),
        _ => None,
    };
    if let Some(dev) = dev {
        for slot in &sys.p.peripherals {
            // F4/F7 DBGMCU sits at 0xE0042000; F0/G0 DBGMCU is an
            // APB peripheral at 0x40015800 (RM0091/RM0444);
            // STM32N6 DBGMCU is the APB block at 0x44001000 (SVD).
            // BREAK ONLY ON A SUCCESSFUL PIN: 0x40015800 is also SAI1's
            // slot start on F4/F7 maps, and the sorted slot vec visits
            // it before 0xE0042000 — breaking on the failed downcast
            // there silently dropped the DEV_ID pin on every SAI1 map
            // (F746/F767/F413 read the F407 default word). Caught by
            // the variants2 census probe; pinned in
            // test_periph_mock_consumer.mjs t_dbgmcu_idcode.
            if slot.start == 0xE004_2000 || slot.start == 0x4001_5800 || slot.start == 0x4400_1000 {
                if let Some(d) = slot.peripheral.borrow_mut().as_any_mut()
                    .downcast_mut::<crate::peripherals::dbgmcu::Dbgmcu>() {
                    d.set_idcode(dev);
                    break;
                }
            }
        }
    }
    // Per-chip MVFR constants (same hint thread as DEV_ID above):
    // Cortex-M7 DP cores (H743, F746) serve the FPv5-DP MVFR set;
    // everything else keeps the M4F defaults in the Fpu slot.
    if chip.to_ascii_lowercase().contains("h743") || chip.to_ascii_lowercase().contains("f746") || chip.to_ascii_lowercase().contains("f756") || chip.to_ascii_lowercase().contains("f765") || chip.to_ascii_lowercase().contains("f767") || chip.to_ascii_lowercase().contains("h742") || chip.to_ascii_lowercase().contains("h750") || chip.to_ascii_lowercase().contains("f769") {
        for slot in &sys.p.peripherals {
            if slot.start == 0xE000_EF34 {
                if let Some(f) = slot.peripheral.borrow_mut().as_any_mut()
                    .downcast_mut::<crate::peripherals::fpu::Fpu>() {
                    f.set_m7_mvfr(true);
                }
                break;
            }
        }
    }
    set_sys(sys);
    system::reset_runtime_state();
}

#[wasm_bindgen]
pub fn periph_read(addr: u32, width: u32) -> u32 {
    sys().p.read(&*sys(), addr, width as u8)
}

#[wasm_bindgen]
pub fn periph_write(addr: u32, width: u32, value: u32) {
    sys().p.write(&*sys(), addr, width as u8, value);
}

#[wasm_bindgen]
pub fn tick() {
    use std::sync::atomic::Ordering;
    system::INSTRUCTION_COUNT.fetch_add(1, Ordering::Relaxed);
    sys().tick();
}

/// Same as tick() but accounts for `delta` instructions at once. Timer
/// peripherals are instruction-count driven, so batching ticks with a
/// delta is semantically identical to one tick per instruction.
#[wasm_bindgen]
pub fn tick_n(delta: u32) {
    use std::sync::atomic::Ordering;
    system::INSTRUCTION_COUNT.fetch_add(delta as u64, Ordering::Relaxed);
    sys().tick();
}

/// Publish-only clock advance for the TB time-register flush: advances
/// INSTRUCTION_COUNT by `delta` WITHOUT the peripheral tick sweep.
/// The flush exists so a DWT CYCCNT / SysTick VAL access inside a
/// translated block observes mid-run virtual time — both values
/// compose from INSTRUCTION_COUNT, so publishing alone is exact; the
/// deferred sweep catches up at the next tick_n with the identical
/// total delta (peripherals partition INSTRUCTION_COUNT deltas
/// exactly). A full sweep per poll iteration cost ~1us/access on
/// Flipper's CYCCNT busy-wait (3.6M flushes in 20M insts).
#[wasm_bindgen]
pub fn tb_publish(delta: u32) {
    use std::sync::atomic::Ordering;
    system::INSTRUCTION_COUNT.fetch_add(delta as u64, Ordering::Relaxed);
}

/// Fast time-register read for translated blocks (`env.tbtime`):
/// publish `delta` executed instructions (the driver-side flush
/// quantum), then compose the register read. CYCCNT/SysTick VAL
/// derive from INSTRUCTION_COUNT, so the published value is exact;
/// no status packing crosses the boundary (the block continues;
/// any latch the publish crossed surfaces at the run-exit sweep).
#[wasm_bindgen]
pub fn tb_time_read(addr: u32, delta: u32) -> i32 {
    if delta != 0 {
        use std::sync::atomic::Ordering;
        system::INSTRUCTION_COUNT.fetch_add(delta as u64, Ordering::Relaxed);
    }
    sys().p.read(sys(), addr, 4) as i32
}

/// Oscillator tolerance in ppm, applied only to the cycle publication
/// in the CPU run loop (INSTRUCTION_COUNT): +100000 = virtual clock
/// runs 10% fast vs instruction pace, -100000 = 10% slow. 0 (default,
/// and per-instance reset) is the exact nominal clock. Scales every
/// cycle-derived model as a group; executed-instruction budgets and
/// the JS pace gate (instruction-based) are unaffected.
#[wasm_bindgen]
pub fn set_clock_ppm(ppm: i32) {
    system::set_clock_ppm(ppm);
}

#[wasm_bindgen]
pub fn clock_ppm() -> i32 {
    system::clock_ppm()
}

/// Stored FLASH_ACR mirror (LATENCY[3:0] | PRFTEN<<8 | ICEN<<9 |
/// DCEN<<10), published by the flash peripheral on every ACR write.
/// The TB driver seeds each translated module's ART globals from this
/// plus the CPU's buffered/prefetched line state, so translated runs
/// charge the same fetch stalls as interpreted ones. 0 = reset state.
#[wasm_bindgen]
pub fn flash_acr() -> u32 {
    system::flash_acr()
}

/// Published virtual-cycle clock (INSTRUCTION_COUNT): executed
/// instructions + ART stalls, ppm-scaled. The TB/fetch pin reads it
/// to compare TB-on vs TB-off cycle deltas at LATENCY>0.
#[wasm_bindgen]
pub fn instruction_count() -> u64 {
    system::instruction_count()
}
/// MPU enable state for drivers (translated-block submission rule: only
/// MPU-clean stretches run translated; guarded RAM stays interpreted).
#[wasm_bindgen]
pub fn is_mpu_enabled() -> bool {
    crate::system::is_mpu_enabled()
}

/// Translated-block memory-clean predicate for drivers: no enforced
/// memory layer — MPU off (either security state) AND no GTZC denials
/// possible (enforcement off, or TZEN=0 whose judge arms are all
/// pass-through per RM0456 §5.4.6). Translated bodies bypass per-access
/// MPU/SAU/GTZC judging (they address guest memory / the device service
/// directly), so the driver declines every submit while this is false.
/// This is the v8m/TrustZone TB gate (§306): with TZEN=0 direct-NS
/// configs no layer can deny and v8m-specific encodings still decline
/// in the translator's classify(), while TF-M (TZEN=1) or MPU-on
/// guests stay interpreted. (Enforcement alone is NOT the dirty term:
/// TZ_ACTIVE×GTZC_PRESENT is true in TZEN=0 demos where the judge
/// passes everything — measured hits=0 with the stricter form.)
#[wasm_bindgen]
pub fn tb_mem_clean() -> bool {
    !crate::system::is_mpu_enabled()
        && !(crate::system::gtzc_enforcement() && crate::system::gtzc_tzen())
}

/// TB submission mode for drivers (packed: mode in bits[1:0], an FNV
/// hash of the MPU region state + privilege context in bits[31:2] —
/// any change invalidates cached translated entries):
/// 0 = memory-clean direct (identical to `tb_mem_clean`),
/// 1 = MPU-on deny-guarded (direct translation over segments with the
///     `tb_mpu_deny_ranges` intervals subtracted; accesses into denied
///     ranges miss-exit to the interpreter, which raises precisely),
/// 2 = blocked (GTZC enforcement live, or PMSAv8 with the MPU enabled
///     — the §306/§307 surface, unchanged).
/// Privilege/HFNMI are folded into the hash (they change the deny set).
#[wasm_bindgen]
pub fn tb_mode() -> i32 {
    let mpu_on = crate::system::is_mpu_enabled();
    let gtzc_block = crate::system::gtzc_enforcement() && crate::system::gtzc_tzen();
    let mode: u32 = if gtzc_block || (mpu_on && crate::system::v8m_active()) {
        2
    } else if mpu_on {
        1
    } else {
        0
    };
    let mut h = sys().p.mpu_state_hash();
    h ^= (crate::system::current_privileged() as u32) * 0x9E37_79B9;
    h ^= (crate::system::current_hfnmi() as u32) * 0x85EB_CA6B;
    h = h.wrapping_mul(0x0100_0193);
    (((h & 0x3FFF_FFFF) << 2) | mode) as i32
}

/// Merged data-deny ranges [start, end) flat pairs for the CURRENT
/// privilege (end == 2^32 wraps to 0). Empty when MPU off/absent.
#[wasm_bindgen]
pub fn tb_mpu_deny_ranges() -> Vec<u32> {
    sys().p.mpu_deny_ranges(
        crate::system::current_privileged(),
        crate::system::current_hfnmi(),
    )
}

/// Would fetching at `pc` be MPU-denied right now (execute check with
/// the current privilege)? Drivers decline the submit so the
/// interpreter raises the precise fetch fault itself.
#[wasm_bindgen]
pub fn tb_fetch_denied(pc: u32) -> bool {
    sys().p.mpu_check_priv(
        pc,
        2,
        false,
        true,
        crate::system::current_privileged(),
        crate::system::current_hfnmi(),
    )
    .is_some()
}

/// Run one peripheral-model tick WITHOUT advancing the instruction clock.
/// The CPU core publishes its executed count itself while stepping, so the
/// post-step driver tick must not add the budget a second time.
#[wasm_bindgen]
pub fn tick_peripherals() {
    sys().tick();
}

/// Check if any interrupt is pending (non-consuming).
#[wasm_bindgen]
pub fn has_pending_interrupt() -> bool {
    sys().p.nvic.borrow().has_pending()
}

#[wasm_bindgen]
pub fn get_next_pending_interrupt() -> i32 {
    sys().p.nvic.borrow_mut().get_and_clear_next_intr_pending()
        .unwrap_or(-255)
}

/// Mark the PWR peripheral as having woken from a low-power (WFI/WFE) state.
/// The emulator calls this when the core resumes after a sleep halt so firmware
/// can read PWR->CSR WUF to confirm the wakeup source.
#[wasm_bindgen]
pub fn pwr_wakeup() {
    sys().p.pwr_wakeup();
}

/// Record STANDBY entry (PDDS=1 + SLEEPDEEP WFI): sets SBF (CSR bit 1).
/// The driver calls this when it observes the guest enter WFI sleep with
/// PDDS set, before advancing virtual time.
#[wasm_bindgen]
pub fn pwr_enter_standby() {
    sys().p.pwr_enter_standby();
}

/// Wakeup from STANDBY: set WUF (CSR bit 0), keep SBF until the guest
/// clears it via CR CSBF.
#[wasm_bindgen]
pub fn pwr_wakeup_standby() {
    sys().p.pwr_wakeup_standby();
}

/// Take the staged DMA2D transfer for the JS driver: 16 words
/// [mode, w, h, fg_addr, fg_cm, fg_off, bg_addr, bg_cm, bg_off,
///  out_addr, out_cm, out_off, ocolr, 0, 0, 0], or empty when idle.
/// The driver gathers source lines, converts/blends them, scatters the
/// output lines (honoring the OR line offsets), then calls dma2d_job_done.
#[wasm_bindgen]
pub fn dma2d_take_job() -> Vec<u32> {
    match crate::peripherals::dma2d::take_job() {
        Some(j) => j.to_vec(),
        None => Vec::new(),
    }
}

/// Complete the staged DMA2D transfer (TCIF + IRQ56 when TCIE is set).
#[wasm_bindgen]
pub fn dma2d_job_done() {
    let s = sys();
    s.p.dma2d_job_done(s);
}

/// Convert a line-packed pixel buffer between color modes
/// (0 ARGB8888, 1 RGB888, 2 RGB565). Pure function of its inputs.
#[wasm_bindgen]
pub fn dma2d_convert(fg_cm: u32, out_cm: u32, _w: u32, _h: u32, px: &[u8]) -> Vec<u8> {
    crate::peripherals::dma2d::convert_px(fg_cm, out_cm, px)
}

/// Blend FG over BG ("over" operator) into the output mode. `fg_alpha`
/// supplies the alpha for formats without one (FGPFCCR.ALPHA).
#[wasm_bindgen]
pub fn dma2d_blend(fg_cm: u32, bg_cm: u32, out_cm: u32, _w: u32, _h: u32, fg_alpha: u8, fg: &[u8], bg: &[u8]) -> Vec<u8> {
    crate::peripherals::dma2d::blend_px(fg_cm, bg_cm, out_cm, fg_alpha, fg, bg)
}

/// Inject a CAN frame from an external transmitter onto the shared bus. The
/// frame is delivered to every CAN node (CAN1/CAN2) whose accept filters pass
/// it, so the guest sees it exactly as if another node sent it. `data` is up
/// to 8 bytes; `dlc` caps the length. Standard 11-bit frames.
#[wasm_bindgen]
pub fn can_inject(id: u32, dlc: u32, data: &[u8]) {
    crate::peripherals::can::can_inject(sys(), id, dlc, data, false, false);
}

/// Inject a CAN FD frame (FDF set, up to 64 bytes) from an external
/// transmitter. Same filter + FIFO path as classic (arbitration on the ID
/// is identical); the payload lands in the FD window (`can_fd_read`),
/// TDTR reports DLC + FDF. `brs` marks bit-rate-switch (flag only).
#[wasm_bindgen]
pub fn can_inject_fd(id: u32, data: &[u8], brs: bool) {
    crate::peripherals::can::can_inject_fd(sys(), id, data, false, brs);
}

/// Inject an FDCAN frame from an external transmitter into one node
/// (`node` 1/2; 0 = all FDCAN nodes), through the real filter+FIFO
/// path (can_inject analogue). Classic frames carry up to 8 bytes;
/// `fd=true` frames up to 64 with `brs` marking the data rate.
#[wasm_bindgen]
pub fn fdcan_inject(node: u32, id: u32, data: &[u8], ext: bool, rtr: bool, fd: bool, brs: bool) {
    sys().p.fdcan_inject(sys(), node, id, data, ext, rtr, fd, brs);
}

/// Harness error event on FDCAN node `node` (1/2): TEC+8, LEC latched
/// (DLEC when `data_phase`); `recover=true` models bus-off recovery.
#[wasm_bindgen]
pub fn fdcan_note_error(node: u32, lec: u8, data_phase: bool, recover: bool) {
    sys().p.fdcan_note_error(sys(), node, lec, data_phase, recover);
}

/// Physical HRTIM output level (timer 0=A..5=F, out 0/1) after
/// enable/deadtime/fault/polarity — the scope probe (no MMIO exists).
#[wasm_bindgen]
pub fn hrtim_output(timer: u32, out: u32) -> u32 {
    sys().p.hrtim_output(timer, out)
}

/// Harness HRTIM fault input pin (flt 0..5 = FLT1..6 level).
#[wasm_bindgen]
pub fn hrtim_fault_input(flt: u32, level: bool) {
    sys().p.hrtim_fault_input(sys(), flt, level);
}

/// Harness = the HDMI-CEC peer: feed one received frame (header +
/// data bytes) into the CEC RX queue. Bytes land in RXDR one per
/// CEC bit period with RXP/RXEND flags (see cec.rs). Returns the
/// number of bytes accepted (0 while CECEN=0 or no CEC present).
#[wasm_bindgen]
pub fn cec_feed_frame(bytes: &[u8]) -> u32 {
    crate::peripherals::cec::cec_feed_frame(sys(), bytes) as u32
}

/// Harness = a bus collision on CEC: abort any in-flight
/// transmission (ARBLOST + TXERR latch, TXSOM cleared).
#[wasm_bindgen]
pub fn cec_abort_tx() {
    crate::peripherals::cec::cec_abort_tx(sys());
}

/// Harness = the S/PDIF source: feed up to 64 biphase-mark line
/// samples (bit 0 first, 2 per bit cell) into the SPDIFRX decoder.
/// Longer streams are fed in successive calls.
#[wasm_bindgen]
pub fn spdifrx_feed_bits(bits: u64, n: u32) {
    crate::peripherals::spdifrx::spdifrx_feed_bits(sys(), bits, n);
}

/// Read one CAN FD payload byte for (`base`, `fifo`, `slot`, `idx`) —
/// the harness path into the FD window (firmware uses the MMIO window).
#[wasm_bindgen]
pub fn can_fd_byte(base: u32, fifo: usize, slot: usize, idx: usize) -> u8 {
    let sys = crate::sys();
    sys.p.can_fd_byte(base, fifo, slot, idx)
}

/// Valid CAN FD payload length for (`base`, `fifo`, `slot`).
#[wasm_bindgen]
pub fn can_fd_len(base: u32, fifo: usize, slot: usize) -> u8 {
    let sys = crate::sys();
    sys.p.can_fd_len(base, fifo, slot)
}

/// FDCAN wire-time cost (virtual instructions) for a frame: arbitration
/// at the nominal rate, FD payload at the data rate iff BRS. Firmware
/// pacing TX-to-TX gaps observes exactly this contract.
#[wasm_bindgen]
pub fn can_fd_cost(base: u32, fd: bool, brs: bool, payload_bytes: usize) -> u64 {
    let sys = crate::sys();
    sys.p.can_fd_cost(base, fd, brs, payload_bytes)
}

/// Harness = the wire fault: one error event on the CAN node at `base`
/// (TEC +8, LEC latched 0-7; BOFF at TEC > 255). `recover=true` models
/// 128x11 recessive bits (counters + LEC cleared, bus recovered).
#[wasm_bindgen]
pub fn can_note_error(base: u32, lec: u8, recover: bool) {
    let sys = crate::sys();
    sys.p.can_note_error(sys, base, lec, recover);
}

/// Host/JS-driven TIM input-capture edge. Simulate a TIx edge on timer `name`
/// channel `ch` and latch the live counter into its capture register (only if
/// the channel is configured for input capture via CCxS). Mirrors
/// `can_inject`: tests have no external signal source, so the edge is injected
/// from the driver. `name` is e.g. "TIM3"; `ch` is 0..3.
#[wasm_bindgen]
pub fn tim_inject_capture(name: String, ch: u32) {
    crate::peripherals::tim::tim_inject_capture(sys(), &name, ch);
}

/// Harness = the requesting peripheral: assert an MDMA hardware
/// request on `channel` (the TSEL-selected source fired; the harness
/// IS the request mux — no fabric exists between peripherals).
/// Returns true iff a block was staged. No-op when the channel is
/// disabled, in SWRM=1 software mode, busy, or awaiting a linked-list
/// descriptor fetch. See peripherals/mdma.rs.
#[wasm_bindgen]
pub fn mdma_trigger(channel: u32) -> bool {
    crate::peripherals::mdma::mdma_trigger(sys(), channel as usize)
}

/// As `mdma_trigger`, but only fires when `tsel` equals the channel's
/// programmed TBR.TSEL (the mux decode pin).
#[wasm_bindgen]
pub fn mdma_trigger_source(channel: u32, tsel: u32) -> bool {
    crate::peripherals::mdma::mdma_trigger_source(sys(), channel as usize, tsel)
}

/// Harness = the EEFx pin: fire HRTIM external event `ev` (1..=10) on
/// `timer` (0=A..5=F) so capture units with EXEVnCPT enabled latch CNT
/// (tim_inject_capture analogue — the model has no EEFx pin layer).
/// Returns true iff a capture fired. See peripherals/hrtim.rs.
#[wasm_bindgen]
pub fn hrtim_inject_event(timer: u32, ev: u32) -> bool {
    crate::peripherals::hrtim::hrtim_inject_event(sys(), timer, ev)
}

/// Harness = the failing oscillator: mark RCC HSE (bit 0) / PLL (bit 1)
/// dead or alive. Dead sources read RDY 0 and SWS falls back to HSI.
#[wasm_bindgen]
pub fn rcc_inject_failure(src_mask: u32, dead: bool) {
    let sys = crate::sys();
    sys.p.rcc_inject_failure(src_mask, dead);
}

/// Host/JS-driven quadrature step on an encoder-mode timer: one TI edge
/// (`ti` 0 = TI1, 1 = TI2; `rising` = edge polarity). Counts per the
/// SMS/polarity rules; no-op outside encoder modes 1-3.
#[wasm_bindgen]
pub fn tim_encoder_step(name: String, ti: u32, rising: bool) {
    crate::peripherals::tim::tim_encoder_step(sys(), &name, ti, rising);
}

/// Host/JS-driven LPTIM external pulse: one CK1 (counter mode,
/// CKSEL=1) or encoder (ENC=1) step on LPTIM `name` ("LPTIM1"/
/// "LPTIM2"). `dir` >= 0 counts up, < 0 down (encoder mode;
/// counter mode counts up regardless). PRESC divides the train.
/// Mirrors `tim_encoder_step`.
#[wasm_bindgen]
pub fn lptim_ext_pulse(name: String, dir: i32) {
    crate::peripherals::lptim::lptim_ext_pulse(sys(), &name, dir);
}

/// Host/JS-driven SWPMI wire peer: deliver one received byte to
/// SWPMI `name` ("SWPMI1") — the peer byte lands in the RX FIFO
/// (RFL/RDR), mirroring `lptim_ext_pulse`. Transmitted bytes are
/// drained with `swpmi_take_tx`.
#[wasm_bindgen]
pub fn swpmi_inject_byte(name: String, byte: u32) {
    crate::peripherals::swpmi::swpmi_inject_byte(sys(), &name, byte as u8);
}

/// Drain transmitted bytes queued by SWPMI `name` (the wire log).
#[wasm_bindgen]
pub fn swpmi_take_tx(name: String) -> Vec<u8> {
    crate::peripherals::swpmi::swpmi_take_tx(sys(), &name)
}

/// Host/JS-driven DFSDM modulator feed: push up to 64 serialized
/// bits (LSB first) onto DFSDM channel `channel` (0..8),
/// mirroring `spdifrx_feed_bits`. Filters decimate per FCR.
#[wasm_bindgen]
pub fn dfsdm_feed_bits(channel: u32, bits: u64, n: u32) {
    crate::peripherals::dfsdm::dfsdm_feed_bits(sys(), channel, bits, n);
}

/// Harness = the break input: drive the break line of timer `name`
/// (`asserted` = active break). With BKE set an active break clears MOE
/// at once and latches BIF (+ IRQ when BIE is set); with AOE, MOE re-arms
/// on the next update event. No-op on non-advanced timers / BKE clear.
#[wasm_bindgen]
pub fn tim_break_input(name: String, asserted: bool) {
    let sys = crate::sys();
    sys.p.tim_break_input(sys, &name, asserted);
}

/// MOE (BDTR bit 15) of timer `name` (scope probe for the break path).
#[wasm_bindgen]
pub fn tim_moe(name: String) -> bool {
    let sys = crate::sys();
    sys.p.tim_moe(&name)
}

/// Output-compare mode of channel `ch` (0-3) on timer `name` (6/7 = PWM).
#[wasm_bindgen]
pub fn tim_oc_mode(name: String, ch: u32) -> u32 {
    let sys = crate::sys();
    sys.p.tim_oc_mode(&name, ch)
}

/// Live PWM pulse width in microseconds for channel `ch` on timer `name`.
#[wasm_bindgen]
pub fn tim_pwm_pulse_us(name: String, ch: u32, clock_hz: f64) -> f64 {
    let sys = crate::sys();
    sys.p.tim_pwm_pulse_us(&name, ch, clock_hz)
}

/// Live complementary (OCxN) PWM pulse width in microseconds for
/// channel `ch` on timer `name` (dead-time-shaped; 0 unless the
/// complementary output is enabled and MOE is set).
#[wasm_bindgen]
pub fn tim_pwm_pulse_us_n(name: String, ch: u32, clock_hz: f64) -> f64 {
    let sys = crate::sys();
    sys.p.tim_pwm_pulse_us_n(&name, ch, clock_hz)
}

/// Whether the USART receiver at `base` is muted (RWU set — scope probe
/// for the mute-mode path).
#[wasm_bindgen]
pub fn uart_muted(base: u32) -> bool {
    let sys = crate::sys();
    sys.p.uart_muted(base)
}

/// Bind an SD-card image of `blocks` 512-byte blocks (erased 0xFF) for
/// CMD17/18 reads and CMD24 writes. Call AFTER init on the live model
/// (emulator.js binds after init_svd and re-binds after every model
/// reset): the card lives in the SDIO peripheral, so a bind before init
/// is lost when init installs the fresh tree. The model boots slot-empty
/// (card_blocks() == 0, reads erased) like silicon with no card.
#[wasm_bindgen]
pub fn sdio_bind_card(blocks: u32) {
    let sys = crate::sys();
    sys.p.sdio_bind_card(blocks);
}

/// Read one 512-byte card block (scope probe for the CMD24 round-trip).
#[wasm_bindgen]
pub fn sdio_read_block(block: u32) -> Vec<u8> {
    let sys = crate::sys();
    sys.p.sdio_read_block(block)
}

/// Bound card block count, 0 = unbound (scope probe).
#[wasm_bindgen]
pub fn sdio_card_blocks() -> u32 {
    let sys = crate::sys();
    sys.p.sdio_card_blocks()
}

/// CLUT entry (scope probe for the LTDC LUT-indexed render path).
#[wasm_bindgen]
pub fn ltdc_clut_entry(layer: u32, idx: u8) -> u32 {
    let sys = crate::sys();
    sys.p.ltdc_clut_entry(layer, idx)
}

/// Indexed framebuffer byte → ARGB8888 through the layer CLUT.
#[wasm_bindgen]
pub fn ltdc_lut_pixel(layer: u32, pf: u32, byte: u8) -> u32 {
    let sys = crate::sys();
    sys.p.ltdc_lut_pixel(layer, pf, byte)
}

/// FEIF (FIFO error) on DMA stream `stream` of controller `dma`.
#[wasm_bindgen]
pub fn dma_stream_feif(dma: String, stream: u32) -> bool {
    let sys = crate::sys();
    sys.p.dma_stream_feif(&dma, stream)
}

/// CT (current double-buffer target) on DMA stream `stream` of
/// controller `dma` (scope probe for the DBM flip contract).
#[wasm_bindgen]
pub fn dma_stream_ct(dma: String, stream: u32) -> bool {
    let sys = crate::sys();
    sys.p.dma_stream_ct(&dma, stream)
}

/// FCR FIFO threshold in words on DMA stream `stream` of controller
/// `dma` (1/2/3/4-word contract probe).
#[wasm_bindgen]
pub fn dma_stream_fifo_threshold(dma: String, stream: u32) -> u32 {
    let sys = crate::sys();
    sys.p.dma_stream_fifo_threshold(&dma, stream)
}

/// Harness = a trigger arrival on DAC channel `ch` from source `src`
/// (0..7 = TIM6/TIM8/TIM7/TIM5/TIM2/TIM4/EXTI9/SW). With DMAEN set and
/// no fresh sample staged, latches DMAUDR; otherwise loads DOR.
#[wasm_bindgen]
pub fn dac_hw_trigger(ch: u8, src: u8, dma_staged: bool) {
    let sys = crate::sys();
    sys.p.dac_hw_trigger(ch, src, dma_staged);
}

/// DMAUDR underrun latched for DAC channel `ch` (scope probe).
#[wasm_bindgen]
pub fn dac_underrun(ch: u8) -> bool {
    let sys = crate::sys();
    sys.p.dac_underrun(ch)
}

/// QSPI memory-mapped window live (scope probe: FMODE=11 switch settled).
/// Flat whole-program translation (pilot): build the module for `image`
/// against the driver's direct segment table. Returns None when the image
/// yields no blocks or exceeds the pilot bound.
#[wasm_bindgen]
pub fn tb_flat_build(image: &[u8], segs: &[u32]) -> Option<TbFlatOut> {
    tb_xlate::translate_flat(image, segs).map(|o| TbFlatOut { bytes: o.bytes, blocks: o.blocks })
}

/// Flat module + block table (driver diagnostics: the driver stashes the
/// block list on the emulator object for coverage probes).
#[wasm_bindgen(getter_with_clone)]
pub struct TbFlatOut {
    pub bytes: Vec<u8>,
    pub blocks: Vec<u32>,
}

/// Classify an access for the translated-block device fallback.
/// 0 = not a peripheral/QSPI window (fall back to the interpreter, which
///     either serves the mapped memory or raises the precise bus-fault),
/// 1 = peripheral-space access, served by the Rust model.
/// 2 = live QSPI memory-mapped flash image (reads have no model side
///     effects; the caller deliberately falls back to the interpreter).
#[wasm_bindgen]
pub fn tb_mem_kind(addr: u32) -> u32 {
    if crate::cpu::mem::is_periph(addr) {
        1
    } else if crate::cpu::mem::is_qspi_mmap(addr) {
        2
    } else {
        0
    }
}

#[wasm_bindgen]
/// MHU diagnostic counters ([sent HP->SE, HP->HE, HE->SE, HE->HP,
/// se_replies HP, se_replies HE]); zeros when unclaimed.
pub fn mhu_stats() -> Vec<u32> { sys().p.mhu_stats().to_vec() }

/// QSPI memory-mapped window live (scope probe: FMODE=11 switch settled).
#[wasm_bindgen]
pub fn qspi_mmap_live() -> bool {
    let sys = crate::sys();
    sys.p.qspi_mmap_live()
}

/// QSPI memory-mapped window word read (AHB byte offset into the image).
#[wasm_bindgen]
pub fn qspi_mmap_read(offset: u32) -> u32 {
    let sys = crate::sys();
    sys.p.qspi_mmap_read(offset)
}

/// Harness = the external master putting OUR address on the wire of the
/// I2C block at `base` (slave-mode entry). Returns true on a match.
#[wasm_bindgen]
pub fn i2c_slave_address(base: u32, addr: u8, is_read: bool) -> bool {
    let sys = crate::sys();
    let sys2 = crate::sys();
    sys.p.i2c_slave_address(sys2, base, addr, is_read)
}

/// Harness = the external master writing a byte TO us (slave-receiver).
#[wasm_bindgen]
pub fn i2c_slave_write(base: u32, byte: u8) {
    let sys = crate::sys();
    let sys2 = crate::sys();
    sys.p.i2c_slave_write(sys2, base, byte);
}

/// Harness = the external master reading a byte FROM us
/// (slave-transmitter): the guest-staged byte (0xFF when empty).
#[wasm_bindgen]
pub fn i2c_slave_read(base: u32) -> u8 {
    let sys = crate::sys();
    let sys2 = crate::sys();
    sys.p.i2c_slave_read(sys2, base)
}

/// Harness = the external master's STOP (releases slave state).
#[wasm_bindgen]
pub fn i2c_slave_stop(base: u32) {
    let sys = crate::sys();
    sys.p.i2c_slave_stop(base);
}

/// Slave status probe (0 idle / 1 rx-addressed / 2 tx-addressed /
/// 3 RX pending) for the I2C block at `base`.
#[wasm_bindgen]
pub fn i2c_slave_status(base: u32) -> u8 {
    let sys = crate::sys();
    sys.p.i2c_slave_status(base)
}

/// Set a pending interrupt in the NVIC. Negative `irq` values select system
/// exceptions (SVC = -5, PENDSV = -2, SYSTICK = -1) and are always deliverable.
/// Used by the FreeRTOS path: the Rust core synthesizes these exceptions
/// with exact inline entry/return.
#[wasm_bindgen]
pub fn set_intr_pending(irq: i32) {
    sys().p.nvic.borrow_mut().set_intr_pending(irq);
}

#[wasm_bindgen]
pub fn dma_get_pending_count() -> u32 {
    sys().pending_dma_count() as u32
}

#[wasm_bindgen]
pub fn dma_get_pending(index: u32) -> Vec<u32> {
    sys().take_pending_dma_transfer(index as usize)
        .map(|t| t.to_u32_vec())
        .unwrap_or_default()
}

/// Like `dma_get_pending` but leaves the entry staged (driver peek for
/// readiness-gated completions, e.g. UART RX DMA).
#[wasm_bindgen]
pub fn dma_peek_pending(index: u32) -> Vec<u32> {
    sys().peek_pending_dma_transfer(index as usize)
        .map(|t| t.to_u32_vec())
        .unwrap_or_default()
}

/// Queued RX bytes on the USART at `base` (0 when absent).
#[wasm_bindgen]
pub fn uart_rx_available(base: u32) -> u32 {
    sys().p.uart_rx_available(base)
}

/// Queued RX bytes iff `addr` is a USART RX data seat on this map
/// (DR+0x04 F4-layout, RDR+0x24 wb-layout), else -1. The JS DMA
/// drain's UART RX gate keys on this so wb-layout RX DMA cannot
/// phantom-complete (see Peripherals::uart_rx_available_at).
#[wasm_bindgen]
pub fn uart_rx_available_at(addr: u32) -> i32 {
    sys().p.uart_rx_available_at(addr).map(|n| n as i32).unwrap_or(-1)
}

/// I2C RX-DMA readiness iff `addr` is an I2C RX data seat on this map
/// (classic DR@+0x10, WB RXDR@+0x24), else -1. The JS DMA drain's
/// I2C gate keys on this so a transfer staged at DMA_Cmd (before
/// START/DMAEN) cannot phantom-drain stale DR at the first step
/// boundary — the Rust memory owner drains ready transfers in-step
/// (see Peripherals::i2c_dr_seat_ready).
#[wasm_bindgen]
pub fn i2c_rx_dma_ready_at(addr: u32) -> i32 {
    sys().p.i2c_dr_seat_ready(addr).map(|b| b as i32).unwrap_or(-1)
}

/// SDIO TX-FIFO DMA readiness iff `addr` is an SDIO/SDMMC FIFO port on
/// this map, else -1: 0 = wire window open (hold staged), 1 = window
/// elapsed (drain fallback), 2 = legacy not-armed/timed-out (drain).
/// The JS DMA drain's SDIO gate keys on this so it cannot complete a
/// TX transfer before wire time — the Rust memory owner drains at the
/// window in-step (see Peripherals::sdio_fifo_tx_state_at).
#[wasm_bindgen]
pub fn sdio_tx_dma_ready_at(addr: u32) -> i32 {
    sys().p.sdio_fifo_tx_state_at(addr).unwrap_or(-1)
}

#[wasm_bindgen]
pub fn dma_set_completed(stream_idx: u32, success: bool) {
    sys().mark_dma_completed(stream_idx as usize, success);
}

/// DMA-master GTZC judge for one transfer side (JS drain mirror of
/// the Rust sync drain in cpu/mem.rs `service_sync_dma`): judges with
/// the stage-time snapshot attrs and raises the TZIC flag on denial.
/// Returns 0 = pass, 1 = silent (RAZ/WI), 2 = denied (flag raised).
/// Fast-paths to 0 when enforcement is off.
#[wasm_bindgen]
pub fn gtzc_judge_dma(addr: u32, len: u32, write: bool, secure: bool, privileged: bool) -> u32 {
    if !crate::system::gtzc_enforcement() {
        return 0;
    }
    sys().p.gtzc_judge_dma_side(addr, len, write, secure, privileged)
}

/// DMA peripheral-side chunked read: read `size` bytes from peripheral
/// `addr` (4-byte-aligned, tail chunk partial). Replaces the JS per-chunk
/// periph_read loop (one WASM call instead of size/4).
#[wasm_bindgen]
pub fn dma_periph_read(addr: u32, size: u32, pinc: bool, psize: u32) -> Vec<u8> {
    // Tell streaming peripherals these reads are the DMA engine, not a CPU
    // polling loop — DCMI serves them from the sensor rather than the 4-deep
    // FIFO, which is what stops a DMA capture from overrunning.
    system::set_dma_read_active(true);
    let out = dma_periph_read_inner(addr, size, pinc, psize);
    system::set_dma_read_active(false);
    out
}

fn dma_periph_read_inner(addr: u32, size: u32, pinc: bool, psize: u32) -> Vec<u8> {
    let psize = psize.max(1);
    let mut out = Vec::with_capacity(size as usize);
    let mut off = 0u32;
    while off < size {
        let chunk = std::cmp::min(psize, size - off);
        // PINC (peripheral increment) walks addresses; otherwise the same
        // register (e.g. an I2S/SAI data register FIFO) is read repeatedly.
        // Chunks follow PSIZE so 16-bit data registers yield contiguous
        // sample streams instead of zero-padded 4-byte groups.
        let ra = if pinc { addr + off } else { addr };
        let val = sys().p.read(&*sys(), ra, chunk as u8);
        for k in 0..chunk {
            out.push((val >> (k * 8)) as u8);
        }
        off += chunk;
    }
    out
}

/// DMA peripheral-side chunked write: write `bytes` to peripheral `addr` in
/// PSIZE beats (tail beat partial). Replaces the JS per-chunk periph_write
/// loop (one WASM call instead of size/4). Beats follow the guest's DMA
/// PSIZE, like the read path: an 8-bit beat clocks ONE byte at SPI/USART
/// DR (the old fixed 4-byte chunking clocked only the low byte per chunk,
/// silently dropping 3/4 of DMA-driven SPI — ArduPilot's ChibiOS DMA SPI
/// RDID never reached the peer), while 32-bit beats keep SDIO FIFO word
/// writes intact.
#[wasm_bindgen]
pub fn dma_periph_write(addr: u32, bytes: Vec<u8>, pinc: bool, psize: u32) {
    // Tell streaming peripherals these writes are the DMA engine (SPI
    // queues its RX bytes for the companion RX stream; see
    // Spi::rx_fifo).
    system::set_dma_write_active(true);
    let beat = (psize.max(1)) as usize;
    let mut j = 0usize;
    while j < bytes.len() {
        let chunk = std::cmp::min(beat, bytes.len() - j);
        let mut val = 0u32;
        for k in 0..chunk {
            val |= (bytes[j + k] as u32) << (k * 8);
        }
        // PINC=0 targets a FIFO register (SDIO FIFO port, SPI/USART DR):
        // every chunk goes to the SAME address. Walking addr+j wrote
        // past the FIFO into dead offsets, so e.g. PX4's CMD24 write
        // stream never reached the SDIO FIFO (DCNT frozen at 512).
        let ra = if pinc { addr + j as u32 } else { addr };
        sys().p.write(&*sys(), ra, chunk as u8, val);
        j += chunk;
    }
    system::set_dma_write_active(false);
}

/// Chunk addresses for a DMA peripheral write of `len` bytes in PSIZE
/// beats (pure helper so the PINC contract is unit-testable): PINC=1
/// walks addr, addr+beat, ...; PINC=0 repeats addr.
pub(crate) fn dma_write_addrs(addr: u32, len: usize, pinc: bool, psize: u32) -> Vec<u32> {
    let beat = (psize.max(1)) as usize;
    let mut out = Vec::new();
    let mut j = 0usize;
    while j < len {
        out.push(if pinc { addr + j as u32 } else { addr });
        j += beat;
    }
    out
}

#[cfg(test)]
mod dma_write_tests {
    use super::dma_write_addrs;
    #[test]
    fn dma_write_fifo_same_addr_when_pinc_clear() {
        assert_eq!(
            dma_write_addrs(0x4001_2C80, 16, false, 4),
            vec![0x4001_2C80, 0x4001_2C80, 0x4001_2C80, 0x4001_2C80],
            "PINC=0 (SDIO FIFO) repeats the FIFO address"
        );
        assert_eq!(
            dma_write_addrs(0x4001_2C80, 16, true, 4),
            vec![0x4001_2C80, 0x4001_2C84, 0x4001_2C88, 0x4001_2C8C],
            "PINC=1 walks by beat"
        );
        assert_eq!(dma_write_addrs(0x4001_2C80, 0, false, 4), Vec::<u32>::new());
        assert_eq!(dma_write_addrs(0x4001_2C80, 5, false, 4).len(), 2, "tail beat counts");
        // 8-bit beats (SPI/USART DR): one write per byte.
        assert_eq!(dma_write_addrs(0x4001_300C, 3, false, 1).len(), 3, "byte beats per byte");
        assert_eq!(
            dma_write_addrs(0x4001_300C, 3, true, 1),
            vec![0x4001_300C, 0x4001_300D, 0x4001_300E],
            "PINC=1 walks by byte beat"
        );
    }
}

/// Clear all process-lifetime globals so a NEW emulator instance starts
/// clean.  Must be called before registering that instance's devices.
/// Without it, `ExtDevices` accumulates and a second instance silently binds
/// to the FIRST instance's devices (see system::reset_globals).
#[wasm_bindgen]
pub fn reset_state() {
    system::reset_globals();
}

#[wasm_bindgen]
pub fn gpio_read_output(port: u32, pin: u32) -> bool {
    sys().p.gpio.borrow().read_output_pin(port as u8, pin as u8)
}

#[wasm_bindgen]
pub fn gpio_set_input(port: u32, pin: u32, value: bool) {
    sys().p.gpio.borrow_mut().set_input_pin(port as u8, pin as u8, value);
}

#[wasm_bindgen]
pub fn gpio_read_input(port: u32, pin: u32) -> bool {
    sys().p.gpio.borrow().read_input_pin(port as u8, pin as u8)
}

/// Packed GPIO input snapshot for reset carve-outs (see
/// `GpioPorts::input_snapshot`): low16 = driven levels, high16 =
/// driven mask. The JS watchdog-reboot restore replays only driven
/// pins so undriven pull-up/down pins keep their PUPDR resolution.
#[wasm_bindgen]
pub fn gpio_input_snapshot(port: u32) -> u32 {
    sys().p.gpio.borrow().input_snapshot(port as u8)
}

/// Force an ADC channel's next conversion(s) to return `value` (clamped to
/// 12-bit) instead of the synthetic temp/vref/vbat/random default. Unlike
/// spi_tap/i2c_register_slave this can be called any time, including after
/// init() — it's a global override table, not per-instance device wiring
/// (see docs/components.md).
#[wasm_bindgen]
pub fn adc_set_channel_value(peripheral: &str, channel: u32, value: u32) {
    system::adc_set_override(peripheral, channel, value);
}

/// Remove a channel override, reverting it to the synthetic default.
#[wasm_bindgen]
pub fn adc_clear_channel_value(peripheral: &str, channel: u32) {
    system::adc_clear_override(peripheral, channel);
}

/// Drain ADC samples staged by EOC-triggered DMA requests (CR2 DMA bit).
/// Each entry is one 12-bit conversion result, oldest first; empty when no
/// conversion with DMA enabled has completed since the last drain. The JS
/// DMA driver calls this after servicing a DMA stream aimed at an ADC DR.
#[wasm_bindgen]
pub fn adc_take_dma() -> Vec<u16> {
    system::adc_take_dma()
}

/// Whether the last ADC CDR read returned a latched simultaneous pair
/// (dual regular-simultaneous mode with both sides conversion-ready).
/// Harness scope probe for dual-mode simultaneity.
#[wasm_bindgen]
pub fn adc_dual_latched() -> bool {
    let sys = crate::sys();
    sys.p.adc_dual_latched()
}

#[wasm_bindgen]
pub fn is_watchdog_reset_requested() -> bool {
    system::is_watchdog_reset_requested()
}

#[wasm_bindgen]
pub fn iwdg_reset_flag() -> bool {
    system::iwdg_reset_flag()
}

#[wasm_bindgen]
pub fn wwdg_reset_flag() -> bool {
    system::wwdg_reset_flag()
}

#[wasm_bindgen]
pub fn clear_watchdog_reset_flags() {
    system::clear_watchdog_reset_flags()
}

/// Inject a received byte into the UART at the given peripheral base address.
/// Returns true if a peripheral was found at that address.
#[wasm_bindgen]
pub fn uart_rx_byte(addr: u32, byte: u8) -> bool {
    sys().p.rx_byte(&*sys(), addr, byte)
}

/// Harness = the CTS peer: drive the CTS input of the USART at `base`.
/// With CTSE set, deasserted CTS holds TX (TXE/TC clear, byte dropped).
#[wasm_bindgen]
pub fn uart_set_cts(base: u32, asserted: bool) {
    let sys = crate::sys();
    sys.p.uart_set_cts(base, asserted);
}

/// Harness = the noisy wire: arm framing (FE) / parity (PE) faults on the
/// next received byte of the USART at `base`. PE needs PCE enabled.
#[wasm_bindgen]
pub fn uart_fault_rx(base: u32, fe: bool, pe: bool) {
    let sys = crate::sys();
    sys.p.uart_fault_rx(base, fe, pe);
}

/// Cumulative emitted TX count of the USART at `base` (scope probe for
/// CTSE-hold deltas; bytes are not retained — see usart.rs).
#[wasm_bindgen]
pub fn uart_tx_len(base: u32) -> usize {
    let sys = crate::sys();
    sys.p.uart_tx_len(base)
}

/// Harness = the idle line: latch IDLE on the USART at `base`.
#[wasm_bindgen]
pub fn uart_idle(base: u32) {
    let sys = crate::sys();
    let sys2 = crate::sys();
    sys.p.uart_idle(sys2, base);
}

/// Harness = queue a TX break on the USART at `base` (SBK semantics).
#[wasm_bindgen]
pub fn uart_break_tx(base: u32) {
    let sys = crate::sys();
    sys.p.uart_break_tx(base);
}

/// Whether a TX break is queued on the USART at `base` (scope probe).
#[wasm_bindgen]
pub fn uart_break_pending(base: u32) -> bool {
    let sys = crate::sys();
    sys.p.uart_break_pending(base)
}

/// Harness = the LIN master: deliver a break frame to the USART at `base`.
#[wasm_bindgen]
pub fn uart_lin_break(base: u32) {
    let sys = crate::sys();
    let sys2 = crate::sys();
    sys.p.uart_lin_break(sys2, base);
}

/// Harness = the smartcard: NACK the next transmitted byte.
#[wasm_bindgen]
pub fn uart_sc_nack(base: u32) {
    let sys = crate::sys();
    sys.p.uart_sc_nack(base);
}

/// Smartcard retry counter of the USART at `base` (scope probe).
#[wasm_bindgen]
pub fn uart_sc_retries(base: u32) -> u8 {
    let sys = crate::sys();
    sys.p.uart_sc_retries(base)
}

/// Harness = the IR transmitter: inject a byte with a pulse class
/// (low_power selects the 1.6µs class, else the 3/16 class).
#[wasm_bindgen]
pub fn uart_irda_rx(base: u32, byte: u8, low_power: bool) {
    let sys = crate::sys();
    let sys2 = crate::sys();
    sys.p.uart_irda_rx(sys2, base, byte, low_power);
}

/// Pulse class of the last TX byte (scope probe for IrDA mode).
#[wasm_bindgen]
pub fn uart_irda_tx_class(base: u32) -> u8 {
    let sys = crate::sys();
    sys.p.uart_irda_tx_class(base)
}

/// Harness = the NSS pin fault: latch MODF on the SPI block at `base`.
#[wasm_bindgen]
pub fn spi_fault_modf(base: u32) {
    let sys = crate::sys();
    sys.p.spi_fault_modf(base);
}

/// Harness = the faulty peer: corrupt the RX CRC so the next CRCNEXT
/// compare on the SPI block at `base` mismatches (latches CRCERR).
#[wasm_bindgen]
pub fn spi_fault_crc(base: u32) {
    let sys = crate::sys();
    sys.p.spi_fault_crc(base);
}

/// Harness = the SPI master: drive the slave's NSS level (true = asserted).
#[wasm_bindgen]
pub fn spi_slave_select(base: u32, asserted: bool) {
    let sys = crate::sys();
    sys.p.spi_slave_select(base, asserted);
}

/// Harness = the SPI master clock: shift one frame through the slave at
/// `base` (returns the MISO word). No-op when the gate is closed.
#[wasm_bindgen]
pub fn spi_slave_clock(base: u32, mosi: u32) -> u32 {
    let sys = crate::sys();
    let sys2 = crate::sys();
    sys.p.spi_slave_clock(sys2, base, mosi)
}

/// Slave gate state of the SPI block at `base` (scope probe).
#[wasm_bindgen]
pub fn spi_slave_gate(base: u32) -> bool {
    let sys = crate::sys();
    sys.p.spi_slave_gate(base)
}

/// Current SDIO bus-width select (0 = 1-bit, 1 = 4-bit, 2 = 8-bit).
#[wasm_bindgen]
pub fn sdio_bus_width() -> u8 {
    let sys = crate::sys();
    sys.p.sdio_bus_width()
}

/// Harness = the card's DAT1 interrupt line: latch/clear SDIOIT.
#[wasm_bindgen]
pub fn sdio_card_irq(set: bool) {
    let sys = crate::sys();
    let sys2 = crate::sys();
    sys.p.sdio_card_irq(sys2, set);
}

/// Harness = the bad card: next CMD17/18 completion latches DCRCFAIL.
#[wasm_bindgen]
pub fn sdio_fault_data_crc() {
    let sys = crate::sys();
    sys.p.sdio_fault_data_crc();
}

/// Harness = the tamper pin: latch RTC TAMP1F (IRQ 2 when TAMPIE).
#[wasm_bindgen]
pub fn rtc_tamper() {
    let sys = crate::sys();
    let sys2 = crate::sys();
    sys.p.rtc_tamper(sys2);
}

/// Harness = the tamper pin with physics (TAMP1E/TRG/FLT-gated, erases
/// backup registers, optional timestamp via TAMPTS).
#[wasm_bindgen]
pub fn rtc_tamper_pin(level: bool) {
    let sys = crate::sys();
    let sys2 = crate::sys();
    sys.p.rtc_tamper_pin(sys2, level);
}

/// FLASH readout-protection level from OPTCR RDP (0/1/2).
#[wasm_bindgen]
pub fn flash_rdp_level() -> u8 {
    let sys = crate::sys();
    sys.p.flash_rdp_level()
}

/// Harness = the option-byte programmer: set the RDP byte (respects
/// OPTLOCK like the register path).
#[wasm_bindgen]
pub fn flash_set_rdp(level_byte: u8) {
    let sys = crate::sys();
    sys.p.flash_set_rdp(level_byte);
}

/// Harness = the timestamp pin event: capture TR/DR/SSR, latch TSF.
#[wasm_bindgen]
pub fn rtc_timestamp() {
    let sys = crate::sys();
    let sys2 = crate::sys();
    sys.p.rtc_timestamp(sys2);
}

/// Load a WAV file (PCM 16-bit) as the I2S/SAI sample source. DR reads then
/// consume samples from it. Returns an error string on malformed input.
#[wasm_bindgen]
pub fn audio_load_wav(bytes: Vec<u8>) -> Result<(), String> {
    system::audio_load_wav(&bytes)
}

/// Drain the I2S/SAI TX capture FIFO (all DR writes since the last call).
#[wasm_bindgen]
pub fn audio_take_capture() -> Vec<u16> {
    system::audio_take_capture()
}

/// Remaining source samples (0 when no WAV is loaded or it is exhausted).
#[wasm_bindgen]
pub fn audio_source_remaining() -> u32 {
    system::audio_source_remaining()
}

/// Reset the audio source and capture FIFO.
#[wasm_bindgen]
pub fn audio_clear() {
    system::audio_clear();
}

/// Current LTDC scanline (0xFFFF when the controller is disabled).
#[wasm_bindgen]
pub fn ltdc_get_scanline() -> u32 {
    let p = sys().p.clone();
    for slot in &p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(l) = b.as_any_mut().downcast_mut::<peripherals::ltdc::Ltdc>() {
            return l.scanline();
        }
    }
    0xFFFF
}

/// Frames completed by the LTDC scanout since enable.
#[wasm_bindgen]
pub fn ltdc_get_frame_count() -> u32 {
    let p = sys().p.clone();
    for slot in &p.peripherals {
        let mut b = slot.peripheral.borrow_mut();
        if let Some(l) = b.as_any_mut().downcast_mut::<peripherals::ltdc::Ltdc>() {
            return l.frame_count();
        }
    }
    0
}

/// Check if an Ethernet TX poll is pending (firmware wants to send a packet).
#[wasm_bindgen]
pub fn eth_is_tx_poll() -> bool { system::eth_is_tx_poll() }

/// Get the TX descriptor list address for the current poll.
#[wasm_bindgen]
pub fn eth_get_tx_desc_addr() -> u32 { system::eth_get_tx_desc_addr() }

/// Clear the TX poll flag (call after processing descriptors).
#[wasm_bindgen]
pub fn eth_clear_tx_poll() { system::eth_clear_tx_poll(); }

/// Check if an Ethernet RX poll is pending (firmware wants to receive a packet).
#[wasm_bindgen]
pub fn eth_is_rx_poll() -> bool { system::eth_is_rx_poll() }

/// Get the RX descriptor list address for the current poll.
#[wasm_bindgen]
pub fn eth_get_rx_desc_addr() -> u32 { system::eth_get_rx_desc_addr() }

/// Clear the RX poll flag (call after processing descriptors).
#[wasm_bindgen]
pub fn eth_clear_rx_poll() { system::eth_clear_rx_poll(); }

/// Signal to the peripheral that TX descriptor processing is complete.
/// Call this after walking TX descriptors and sending the packet.
#[wasm_bindgen]
pub fn eth_tx_done() { system::eth_set_done(1); }

/// Immediate error completion (dead-wire NC / jabber JT): TS raises on
/// the next tick with no wire wait (the driver already wrote the error
/// status into the descriptor).
#[wasm_bindgen]
pub fn eth_tx_done_now() { system::eth_set_done(4); }

/// Signal to the peripheral that RX descriptor processing is complete.
/// Call this after writing received data into RX buffers.
#[wasm_bindgen]
pub fn eth_rx_done() { system::eth_set_done(2); }

/// Re-arm the RX poll flag from JS (used when more packets are pending in gwRxQueue).
#[wasm_bindgen]
pub fn eth_signal_rx_poll(desc_addr: u32) { system::eth_signal_rx_poll(desc_addr); }

/// Re-arm the TX poll flag from JS (used when more TX descriptors are pending).
#[wasm_bindgen]
pub fn eth_signal_tx_poll(desc_addr: u32) { system::eth_signal_tx_poll(desc_addr); }

/// MAC accept filtering for a received frame (perfect slots + hash table +
/// broadcast/multicast/promiscuous + VLAN tag). The driver drops rejected
/// frames before writing any descriptor.
#[wasm_bindgen]
pub fn eth_mac_accept(frame: &[u8]) -> bool {
    crate::peripherals::eth::eth_mac_accept(sys(), frame)
}

/// RX checksum status for descriptor bits: bit 0 = has IPv4, bit 1 = IP
/// header OK, bit 2 = has TCP/UDP/ICMP, bit 3 = L4 OK. Maps to RDES0
/// IPHCE (bit 7) / PCE (bit 0).
#[wasm_bindgen]
pub fn eth_rx_csum_status(frame: &[u8]) -> u32 {
    crate::peripherals::eth::eth_rx_csum_status(frame)
}

/// Wake-on-LAN inspection of a received frame. Returns bit 0 on a magic
/// packet (latches MPR when MPE is set, pends IRQ 62 when PMTIM is set).
/// Wakeup-frame CRC matching is not modeled (RWKPR never sets).
#[wasm_bindgen]
pub fn eth_check_wol(frame: &[u8]) -> u32 {
    crate::peripherals::eth::eth_check_wol(sys(), frame)
}

/// Arm TX wire pacing for a `len`-byte frame: TS completion waits until the
/// frame has left the wire at the MACCR FES speed (168 MHz virtual clock).
#[wasm_bindgen]
pub fn eth_tx_wire_busy(len: u32) {
    crate::peripherals::eth::eth_tx_wire_busy(sys(), len)
}

/// Current MACCR (FES/DM/LM/ROD checks for pacing + loopback).
#[wasm_bindgen]
pub fn eth_get_maccr() -> u32 { crate::peripherals::eth::eth_get_maccr(sys()) }

/// Loopback active (MACCR LM). The driver re-injects TX into RX.
#[wasm_bindgen]
pub fn eth_loopback_tx() -> bool { crate::peripherals::eth::eth_loopback_tx(sys()) }

/// PTP timestamping enabled (PTPTSCR TSE). Gates RX/TX snapshots.
#[wasm_bindgen]
pub fn eth_ptp_tse() -> bool { crate::peripherals::eth::eth_ptp_tse(sys()) }

/// PTP current seconds / subseconds for TDES6/7 + RDES6/7 snapshots.
#[wasm_bindgen]
pub fn eth_ptp_sec() -> u32 { crate::peripherals::eth::eth_ptp_sec(sys()) }
#[wasm_bindgen]
pub fn eth_ptp_sub() -> u32 { crate::peripherals::eth::eth_ptp_sub(sys()) }

/// PPS edge count: the observable sink for the PPS output pin (frequency
/// 2^n Hz from PTPPPSCR, gated by TSE). Test harnesses read this like a
/// scope probe; the guest itself cannot see it, like silicon.
#[wasm_bindgen]
pub fn eth_pps_count() -> u32 { crate::peripherals::eth::eth_pps_count(sys()) }

/// PPS pin level (square wave at the PTPPPSCR rate, 50% duty). The
/// readable model of the PPS output — sample it like a logic analyzer.
#[wasm_bindgen]
pub fn eth_pps_level() -> bool { crate::peripherals::eth::eth_pps_level(sys()) }

/// MCO output level (n=1: MCO1/PA8, n=2: MCO2/PC9): the square wave
/// the RCC CFGR MCO select + prescaler produces from the
/// instruction-count clock (nominal source rates — silicon tolerances
/// approximated). Scope probe like eth_pps_level: ungated by pin mux
/// (the GPIO IDR mirror is the gated, guest-visible path).
#[wasm_bindgen]
pub fn mco_level(n: u32) -> bool {
    if n == 1 { crate::system::mco1_level() } else { crate::system::mco2_level() }
}

/// Instructions until the next SysTick fire, or -1 when SysTick is not
/// armed. 0 = due at the current count. The driver's WFI fast-forward
/// jumps the virtual clock straight to the tick instead of creeping
/// in fixed slices.
#[wasm_bindgen]
pub fn systick_next_delta() -> i64 {
    match sys().p.nvic.borrow().systick_next_delta() {
        Some(d) => d.min(i64::MAX as u64) as i64,
        None => -1,
    }
}

/// Generalized latch threshold (§332): instructions until the next
/// periodic-source pend (SysTick/TIM argmin), -1 when none armed.
#[wasm_bindgen]
pub fn tb_next_due_delta() -> i64 {
    sys().next_due_delta().0
}

/// TB publish-flush classification (§333): Timer CNT/SR registers
/// compose from INSTRUCTION_COUNT and need the pre-access flush.
#[wasm_bindgen]
pub fn tb_is_timer_time_reg(addr: u32) -> bool {
    sys().addr_is_timer_time_reg(addr)
}

/// Static-translation entry (test/driver helper, binary-translation
/// project): translate a halfword run into an executable module
/// (v1 ABI: r0-r7 + xpsr globals, 1-page memory, run()->consumed).
#[wasm_bindgen]
pub fn tb_translate(ops: &[u16], segs: &[u32], base_pc: u32) -> Vec<u8> {
    tb_xlate::translate(ops, segs, base_pc).bytes
}
/// Halfwords consumed by translating the same run (call alongside
/// tb_translate; translation is deterministic and cheap for blocks).
#[wasm_bindgen]
pub fn tb_translate_consumed(ops: &[u16], segs: &[u32], base_pc: u32) -> usize {
    tb_xlate::translate(ops, segs, base_pc).consumed
}
/// Packed region shape for the driver: bit0 = is_loop, exit_off << 1
/// (resume pc = base + 2*exit_off; loop resume on fuel-out = base).
#[wasm_bindgen]
pub fn tb_translate_meta(ops: &[u16], segs: &[u32], base_pc: u32) -> u32 {
    tb_xlate::region_meta(ops, segs, base_pc)
}
/// Static load slots for the driver mirror page-sync (see
/// tb_xlate::load_slots): base | off<<4 per LDR in the region.
#[wasm_bindgen]
pub fn tb_translate_loads(ops: &[u16], segs: &[u32], base_pc: u32) -> Vec<u32> {
    tb_xlate::load_slots(ops, segs, base_pc)
}
/// Static store slots for the driver mirror page-sync (same flat
/// [pack, off] layout as loads).
#[wasm_bindgen]
pub fn tb_translate_stores(ops: &[u16], segs: &[u32], base_pc: u32) -> Vec<u32> {
    tb_xlate::store_slots(ops, segs, base_pc)
}
/// Mirror scratch reserve in bytes (dirty trailer + validity bitmap
/// live below it; segments start here). Exported so drivers and tests
/// share the exact layout instead of hardcoding it (a stale constant
/// silently desyncs every load — caught twice).
#[wasm_bindgen]
pub fn tb_scratch_bytes() -> u32 {
    tb_xlate::SCRATCH
}
/// Mirror validity-bitmap base (see tb_xlate BITBASE). Exported for the
/// same reason as tb_scratch_bytes (stale layout constants corrupt silently).
#[wasm_bindgen]
pub fn tb_valid_base() -> u32 {
    tb_xlate::BITBASE
}
/// Mid-body entry variants (entry_pc inside the submitted window):
/// the region is translated with a partial first pass from the entry.
/// entry == base behaves exactly like the plain forms.
#[wasm_bindgen]
pub fn tb_translate_at(ops: &[u16], segs: &[u32], base_pc: u32, entry_pc: u32) -> Vec<u8> {
    tb_xlate::translate_at(ops, segs, base_pc, entry_pc).bytes
}
#[wasm_bindgen]
pub fn tb_translate_meta_at(ops: &[u16], segs: &[u32], base_pc: u32, entry_pc: u32) -> u32 {
    let b = tb_xlate::translate_at(ops, segs, base_pc, entry_pc);
    (b.is_loop as u32) | ((b.exit_off as u32) << 1)
}
#[wasm_bindgen]
pub fn tb_translate_loads_at(ops: &[u16], segs: &[u32], base_pc: u32, entry_pc: u32) -> Vec<u32> {
    tb_xlate::load_slots_at(ops, segs, base_pc, entry_pc)
}
#[wasm_bindgen]
pub fn tb_translate_stores_at(ops: &[u16], segs: &[u32], base_pc: u32, entry_pc: u32) -> Vec<u32> {
    tb_xlate::store_slots_at(ops, segs, base_pc, entry_pc)
}

// ---- Shared-memory (direct) translation -------------------------------
// Same shapes, emitted against the host linear memory imported as
// env.memory: `segs` is a flat [base, size, mem_off] triple table from
// WasmCpu::region_offsets (flash offset has bit31 set = store-read-only).
// The driver instantiates these modules with `{ env: { memory } }`.
#[wasm_bindgen]
pub fn tb_translate_direct(ops: &[u16], segs: &[u32], base_pc: u32) -> Vec<u8> {
    tb_xlate::translate_direct(ops, segs, base_pc).bytes
}
#[wasm_bindgen]
pub fn tb_translate_meta_direct(ops: &[u16], segs: &[u32], base_pc: u32) -> u32 {
    tb_xlate::region_meta_direct(ops, segs, base_pc)
}
#[wasm_bindgen]
pub fn tb_translate_at_direct(ops: &[u16], segs: &[u32], base_pc: u32, entry_pc: u32) -> Vec<u8> {
    tb_xlate::translate_at_direct(ops, segs, base_pc, entry_pc).bytes
}
#[wasm_bindgen]
pub fn tb_translate_meta_at_direct(ops: &[u16], segs: &[u32], base_pc: u32, entry_pc: u32) -> u32 {
    let b = tb_xlate::translate_at_direct(ops, segs, base_pc, entry_pc);
    (b.is_loop as u32) | ((b.exit_off as u32) << 1)
}

/// Arm RX wire pacing for a delivered frame (RS waits the wire time).
#[wasm_bindgen]
pub fn eth_rx_wire_busy(len: u32) {
    crate::peripherals::eth::eth_rx_wire_busy(sys(), len)
}

/// Arm a single-node collision for the next TX completion (consumed once;
/// the driver reports EC + CC=15 when the MAC is half-duplex).
#[wasm_bindgen]
pub fn eth_arm_collision() {
    crate::peripherals::eth::eth_arm_collision(sys())
}

/// Take a pending armed collision (one-shot, false when none armed).
#[wasm_bindgen]
pub fn eth_take_collision() -> bool {
    crate::peripherals::eth::eth_take_collision(sys())
}

/// Set the wire link state (test-harness peer control).
#[wasm_bindgen]
pub fn eth_set_link(up: bool) {
    crate::peripherals::eth::eth_set_link(sys(), up)
}

/// Wire link currently up.
#[wasm_bindgen]
pub fn eth_link_up() -> bool { crate::peripherals::eth::eth_link_up(sys()) }

/// True when a TX completing now must report deferral (half-duplex while
/// a receive still occupies the wire).
#[wasm_bindgen]
pub fn eth_tx_deferred() -> bool {
    crate::peripherals::eth::eth_tx_deferred(sys())
}

/// Station address (MACA0) packed as u64 (48 bits used) for SARC insert.
#[wasm_bindgen]
pub fn eth_station_addr() -> u64 {
    crate::peripherals::eth::eth_station_addr(sys())
}

/// SARC mode (MACCR[29:28]): 0/1 off, 2 insert-if-present, 3 replace.
#[wasm_bindgen]
pub fn eth_tx_sarc() -> u32 {
    crate::peripherals::eth::eth_tx_sarc(sys())
}

/// IPCO (MACCR[10]) gates the RX checksum status.
#[wasm_bindgen]
pub fn eth_ipco_on() -> bool {
    crate::peripherals::eth::eth_ipco_on(sys())
}

/// Forward checksum-bad frames (FEF) or drop-disable (DTCEFD); else drop.
#[wasm_bindgen]
pub fn eth_fwd_csum_bad() -> bool {
    crate::peripherals::eth::eth_fwd_csum_bad(sys())
}

/// TX jabber limit from MACCR WD (2048, or 16383 with WD set).
#[wasm_bindgen]
pub fn eth_tx_jabber_limit() -> u32 {
    crate::peripherals::eth::eth_tx_jabber_limit(sys())
}

/// Enhanced-descriptor format enabled (DMABMR EDFE, SVD bit 7)?
#[wasm_bindgen]
pub fn eth_enhanced_desc() -> bool {
    crate::peripherals::eth::eth_enhanced_desc(sys())
}

/// Descriptor-chain step: next address after `desc` (TCH/TER or RCH/RER
/// in `ctrl`, else desc+stride; ring wraps to `base`).
#[wasm_bindgen]
pub fn eth_desc_next(is_tx: bool, ctrl: u32, desc: u32, next_ptr: u32, base: u32, stride: u32) -> u32 {
    crate::peripherals::eth::eth_desc_next(is_tx, ctrl, desc, next_ptr, base, stride)
}

/// RDES4 extended status word for a delivered frame (HAL ETH_DMAPTPRXDESC_*
// : IPV4PR/IPHE/IPPE/IPPT/PTPMT). Valid in the enhanced layout (EDFE).
#[wasm_bindgen]
pub fn eth_rx_ext_status(frame: &[u8]) -> u32 {
    crate::peripherals::eth::eth_rx_ext_status(frame)
}

/// Single-node CSMA/CD backoff probe: deterministic slot count for
/// attempt `n` (1..16) under harness `seed` (truncated binary exponential).
#[wasm_bindgen]
pub fn eth_backoff_slots(attempt: u32, seed: u32) -> u32 {
    crate::peripherals::eth::eth_backoff_slots(attempt, seed)
}

/// RX flow-control step: true when the frame is a pause frame for us
/// (arms the stall, terminates the frame — never delivered/counted).
#[wasm_bindgen]
pub fn eth_pause_rx(frame: &[u8]) -> bool {
    crate::peripherals::eth::eth_pause_rx(sys(), frame)
}

/// Take a pending pause-frame emission ((1<<31)|quanta, 0 when none).
#[wasm_bindgen]
pub fn eth_take_pause_tx() -> u32 {
    crate::peripherals::eth::eth_take_pause_tx(sys())
}

/// MMC counting hooks for TX completions / accepted RX / queue-full
/// drops, plus RX-stall (RBUS) and jabber (TJTS) status.
#[wasm_bindgen]
pub fn eth_note_tx(collided: bool) {
    crate::peripherals::eth::eth_note_tx(sys(), collided)
}

/// Accepted-RX delivery for the MMC good-unicast counter.
#[wasm_bindgen]
pub fn eth_note_rx(frame: &[u8]) {
    crate::peripherals::eth::eth_note_rx(sys(), frame)
}

/// RX queue-full drop: missed-frame counter + ROS.
#[wasm_bindgen]
pub fn eth_note_missed() {
    crate::peripherals::eth::eth_note_missed(sys())
}

/// Delivery deferred on a CPU-owned head (silicon RBUS).
#[wasm_bindgen]
pub fn eth_note_rx_stall() {
    crate::peripherals::eth::eth_note_rx_stall(sys())
}

/// Clear a latched RX stall (delivery succeeded).
#[wasm_bindgen]
pub fn eth_rx_stall_clear() {
    crate::peripherals::eth::eth_rx_stall_clear(sys())
}

/// TX jabber completion (over the WD limit): TJTS.
#[wasm_bindgen]
pub fn eth_note_jabber() {
    crate::peripherals::eth::eth_note_jabber(sys())
}

/// USB OTG FS host-side test API (the harness plays USB host; see
/// peripherals/usb.rs). Drive reset -> enum-done -> SETUP/OUT inject,
/// and drain device-to-host IN blobs with usb_take_in.

/// Simulate a USB bus reset: fresh device session, USBRST latched.
#[wasm_bindgen]
pub fn usb_reset() {
    let sys = crate::sys();
    sys.p.usb_reset(sys);
}

/// Simulate enumeration-done at full speed (ENUMDNE + FS speed in DSTS).
#[wasm_bindgen]
pub fn usb_enumerated() {
    let sys = crate::sys();
    sys.p.usb_enumerated(sys);
}

/// Inject an 8-byte SETUP packet to EP0.
#[wasm_bindgen]
pub fn usb_inject_setup(data: &[u8]) {
    let sys = crate::sys();
    sys.p.usb_inject_setup(sys, data);
}

/// Inject an OUT data packet to an endpoint.
#[wasm_bindgen]
pub fn usb_inject_out(ep: u32, data: &[u8]) {
    let sys = crate::sys();
    sys.p.usb_inject_out(sys, ep, data);
}

/// Drain a completed device-to-host IN blob (empty = none pending;
/// check usb_in_status first to tell ZLP apart).
#[wasm_bindgen]
pub fn usb_take_in(ep: u32) -> Vec<u8> {
    let sys = crate::sys();
    sys.p.usb_take_in(ep)
}

/// IN transfer status: 0 none, 1 data ready, 2 STALL handshake.
#[wasm_bindgen]
pub fn usb_in_status(ep: u32) -> u32 {
    let sys = crate::sys();
    sys.p.usb_in_status(ep)
}

/// OUT transfer status: 0 none, 2 STALL handshake (OUT has no data-ready
/// slot — reception completes via the endpoint interrupt).
#[wasm_bindgen]
pub fn usb_out_status(ep: u32) -> u32 {
    let sys = crate::sys();
    sys.p.usb_out_status(ep)
}

/// USB OTG HS (FS-mode personality) host-side test API: same semantics as
/// the FS exports above, driven against the HS block (0x40040000, IRQ 77).
/// Each falls back to the FS block when no HS slot exists.

/// Simulate a USB bus reset on the HS block.
#[wasm_bindgen]
pub fn usb_hs_reset() {
    let sys = crate::sys();
    sys.p.usb_hs_reset(sys);
}

/// Simulate enumeration-done on the HS block (ENUMDNE + HS speed in DSTS).
#[wasm_bindgen]
pub fn usb_hs_enumerated() {
    let sys = crate::sys();
    sys.p.usb_hs_enumerated(sys);
}

/// Inject an 8-byte SETUP packet to HS EP0.
#[wasm_bindgen]
pub fn usb_hs_inject_setup(data: &[u8]) {
    let sys = crate::sys();
    sys.p.usb_hs_inject_setup(sys, data);
}

/// Inject an OUT data packet to an HS endpoint.
#[wasm_bindgen]
pub fn usb_hs_inject_out(ep: u32, data: &[u8]) {
    let sys = crate::sys();
    sys.p.usb_hs_inject_out(sys, ep, data);
}

/// Drain a completed HS device-to-host IN blob.
#[wasm_bindgen]
pub fn usb_hs_take_in(ep: u32) -> Vec<u8> {
    let sys = crate::sys();
    sys.p.usb_hs_take_in(ep)
}

/// HS IN transfer status: 0 none, 1 data ready, 2 STALL handshake.
#[wasm_bindgen]
pub fn usb_hs_in_status(ep: u32) -> u32 {
    let sys = crate::sys();
    sys.p.usb_hs_in_status(ep)
}

/// HS OUT transfer status: 0 none, 2 STALL handshake.
#[wasm_bindgen]
pub fn usb_hs_out_status(ep: u32) -> u32 {
    let sys = crate::sys();
    sys.p.usb_hs_out_status(ep)
}

/// Harness = the cable: plug/unplug VBUS on the FS block (default present).
/// Unplug suspends the device, stops SOF, latches SEDET + BSVLD clear.
#[wasm_bindgen]
pub fn usb_set_vbus(present: bool) {
    let sys = crate::sys();
    sys.p.usb_set_vbus(sys, present);
}

/// Harness = the cable on the HS block.
#[wasm_bindgen]
pub fn usb_hs_set_vbus(present: bool) {
    let sys = crate::sys();
    sys.p.usb_hs_set_vbus(sys, present);
}

/// Internal-DMA progress on the FS block: [in_bytes, out_bytes] moved
/// while GAHBCFG DMAEN was set (firmware polls the EP DMA registers;
/// the harness reads these counters directly).
#[wasm_bindgen]
pub fn usb_dma_progress(ep: u32) -> Vec<u64> {
    let sys = crate::sys();
    let (i, o) = sys.p.usb_dma_progress(ep);
    vec![i, o]
}

/// Internal-DMA progress on the HS block.
#[wasm_bindgen]
pub fn usb_hs_dma_progress(ep: u32) -> Vec<u64> {
    let sys = crate::sys();
    let (i, o) = sys.p.usb_hs_dma_progress(ep);
    vec![i, o]
}

/// Minimal USB host mode (FS block only; see peripherals/usb.rs): the
/// harness plays the attached device while guest firmware acts as host
/// (GUSBCFG FHMOD=1). These exports drive the slot directly (no
/// Peripherals wrapper) so the host slice stays inside usb.rs + here.

fn with_usb_fs_host<R>(
    f: impl FnOnce(&mut crate::peripherals::usb::UsbFs, &'static crate::system::WasmSystem) -> R,
) -> Option<R> {
    let sys = crate::sys();
    // Preference: monolithic FS @0x50000000 (F4/F7, unchanged); on H7
    // maps the 0x50000000 seat is only the fragmented phantom around
    // LTDC, so the real FS core (OTG2 @0x40080000) wins; the fragmented
    // seat stays reachable when no OTG2 slot is registered. Maps
    // without an OTG2 slot see exactly the old single-candidate scan.
    let has_otg2 = sys.p.peripherals.iter()
        .any(|s| s.start == crate::peripherals::usb::USB_OTG2_BASE);
    // Demote the FS seat only when it is the fragmented phantom (same
    // rule as Peripherals::with_usb_hs); a monolithic FS core keeps
    // exact-base priority over OTG2.
    let fs_is_frag = sys.p.peripherals.iter()
        .find(|s| s.start == 0x5000_0000)
        .map(|s| s.peripheral.borrow_mut().as_any_mut()
            .downcast_mut::<crate::peripherals::usb::UsbFsFrag>().is_some())
        .unwrap_or(false);
    let bases: Vec<u32> = if has_otg2 && fs_is_frag {
        vec![crate::peripherals::usb::USB_OTG2_BASE, 0x5000_0000]
    } else if has_otg2 {
        vec![0x5000_0000, crate::peripherals::usb::USB_OTG2_BASE]
    } else {
        vec![0x5000_0000]
    };
    for base in bases {
        for slot in &sys.p.peripherals {
            if slot.start == base {
                let mut u = slot.peripheral.borrow_mut();
                let any = u.as_any_mut();
                if let Some(usb) = any.downcast_mut::<crate::peripherals::usb::UsbFs>() {
                    return Some(f(usb, sys));
                }
                // Fragmented seat (H743): the regs page is a UsbFsFrag
                // over the shared FS core. (When OTG2 is registered
                // this base is only reached after OTG2 missed, so the
                // demotion above still falls back to the frag core.)
                if let Some(fr) = any.downcast_mut::<crate::peripherals::usb::UsbFsFrag>() {
                    let rc = fr.core_rc();
                    let mut c = rc.borrow_mut();
                    return Some(f(&mut c, sys));
                }
                if base == 0x5000_0000 && !has_otg2 {
                    return None;
                }
                break;
            }
        }
    }
    None
}

/// Harness: attach a device to the host port at `speed` (HPRT PRTSPD
/// encoding: 0=HS, 1=FS, 2=LS; other values clamp to FS). Sets PRTCONN;
/// the port enables after guest firmware drives HPRT PRTRST.
#[wasm_bindgen]
pub fn usb_host_attach(speed: u32) {
    let _ = with_usb_fs_host(|usb, sys| usb.host_attach(sys, speed));
}

/// Harness: the attached device answers IN on `ep_addr` (USB endpoint
/// address: bit 7 = IN, bits 3:0 = EPNUM) with `data`. Completes the
/// armed matching channel (XFRSIZ residue, PID toggle, XFRC/CHHLT) or
/// queues until firmware arms it.
#[wasm_bindgen]
pub fn usb_host_in_data(ep_addr: u32, data: &[u8]) {
    let _ = with_usb_fs_host(|usb, sys| usb.host_in_data(sys, ep_addr, data));
}

/// Harness: drain guest-staged OUT bytes for `ep_addr` (bit 7 = 0) from
/// the armed OUT channel. Completes the channel (residue, PID toggle,
/// XFRC/CHHLT). Empty when nothing is armed.
#[wasm_bindgen]
pub fn usb_host_take_out(ep_addr: u32) -> Vec<u8> {
    with_usb_fs_host(|usb, sys| usb.host_take_out(sys, ep_addr)).unwrap_or_default()
}

/// Harness: arm/clear a STALL answer on `ep_addr`. The next completion
/// attempt in that direction reports HCINT STALL and moves nothing.
#[wasm_bindgen]
pub fn usb_host_stall(ep_addr: u32, stall: bool) {
    let _ = with_usb_fs_host(|usb, _sys| usb.host_stall(ep_addr, stall));
}

/// HS microframe index (DSTS FNSOF low 3 bits, 0..7) for the FS block
/// (always 0 — FS has 1 ms frames, no microframes).
#[wasm_bindgen]
pub fn usb_uframe() -> u32 {
    let sys = crate::sys();
    sys.p.usb_uframe()
}

/// HS microframe index for the HS block.
#[wasm_bindgen]
pub fn usb_hs_uframe() -> u32 {
    let sys = crate::sys();
    sys.p.usb_hs_uframe()
}

/// ULPI PHY packet wire rate in Mbit/s (480 HS / 12 FS) for the FS block.
#[wasm_bindgen]
pub fn usb_ulpi_rate() -> u32 {
    let sys = crate::sys();
    sys.p.usb_ulpi_rate()
}

/// ULPI rate for the HS block.
#[wasm_bindgen]
pub fn usb_hs_ulpi_rate() -> u32 {
    let sys = crate::sys();
    sys.p.usb_hs_ulpi_rate()
}

/// WB55 USB device (F1-style @0x40006800; see peripherals/usb_wb.rs)
/// host-side test API: the harness plays USB host exactly like `usb_*`
/// above, against the WB block instead of the DWC2 OTG block.

/// Simulate a USB bus reset on the WB block (ISTR.RESET latched).
#[wasm_bindgen]
pub fn usbwb_reset() {
    let sys = crate::sys();
    sys.p.usbwb_reset(sys);
}

/// Mark enumeration done on the WB block (FNR frame counter starts).
#[wasm_bindgen]
pub fn usbwb_enumerated() {
    let sys = crate::sys();
    sys.p.usbwb_enumerated(sys);
}

/// Inject an 8-byte SETUP packet to WB EP0.
#[wasm_bindgen]
pub fn usbwb_inject_setup(data: &[u8]) {
    let sys = crate::sys();
    sys.p.usbwb_inject_setup(sys, data);
}

/// Inject an OUT data packet to a WB endpoint.
#[wasm_bindgen]
pub fn usbwb_inject_out(ep: u32, data: &[u8]) {
    let sys = crate::sys();
    sys.p.usbwb_inject_out(sys, ep, data);
}

/// Drain a completed WB device-to-host IN blob (empty = none pending;
/// check usbwb_in_status first to tell a ZLP apart).
#[wasm_bindgen]
pub fn usbwb_take_in(ep: u32) -> Vec<u8> {
    let sys = crate::sys();
    sys.p.usbwb_take_in(sys, ep)
}

/// WB IN transfer status: 0 none, 1 data ready, 2 STALL handshake.
#[wasm_bindgen]
pub fn usbwb_in_status(ep: u32) -> u32 {
    let sys = crate::sys();
    sys.p.usbwb_in_status(ep)
}

/// WB OUT transfer status: 0 none, 2 STALL handshake.
#[wasm_bindgen]
pub fn usbwb_out_status(ep: u32) -> u32 {
    let sys = crate::sys();
    sys.p.usbwb_out_status(ep)
}

/// Drain one ITM stimulus port's queued trace bytes (oldest first).
/// Port 0 sinks into the UART console instead and always drains empty here;
/// ports 1-31 queue per-port streams for the JS driver.
#[wasm_bindgen]
pub fn itm_take_port(port: u32) -> Vec<u8> {
    let sys = crate::sys();
    sys.p.itm_take_port(port)
}

/// Queued backlog (bytes) for one ITM stimulus port.
#[wasm_bindgen]
pub fn itm_port_pending(port: u32) -> usize {
    let sys = crate::sys();
    sys.p.itm_port_pending(port)
}

/// True when the FLASH peripheral is unlocked with PG set and !BSY — the
/// JS driver applies program writes to guest memory when this is true.
#[wasm_bindgen]
pub fn flash_is_programming() -> bool { system::flash_is_programming() }

/// Consume a completed erase request (start, len) the JS driver must apply
/// to guest memory (all bytes 0xFF). Empty vec = nothing pending.
#[wasm_bindgen]
pub fn flash_take_erase() -> Vec<u32> {
    match system::take_flash_erase() {
        Some((start, len)) => vec![start, len],
        None => Vec::new(),
    }
}

/// Called by the JS driver after it applied the queued erase to guest memory;
/// clears BSY/EOP so the firmware's busy-wait can proceed.
#[wasm_bindgen]
pub fn flash_erase_applied() {
    sys().flash_erase_applied();
}

/// Consume a queued WB0 FLASH_CTRL program request the JS driver must apply
/// to guest memory with NOR semantics: [addr, count, w0, w1, w2, w3].
/// Empty vec = nothing pending.
#[wasm_bindgen]
pub fn flash_take_program() -> Vec<u32> {
    match system::take_flash_program() {
        Some((addr, words, n)) => vec![addr, n as u32, words[0], words[1], words[2], words[3]],
        None => Vec::new(),
    }
}

/// Called by the JS driver after it applied the queued program words to
/// guest memory; completes the WB0 command (CMDDONE) for the poller.
#[wasm_bindgen]
pub fn flash_program_applied() {
    sys().flash_program_applied();
}

/// Collect UART output since last call.
#[wasm_bindgen]
pub fn get_uart_output() -> String {
    use std::mem::take;
    take(&mut *system::get_uart_output().lock().unwrap())
}

/// Add an SPI flash device. Must be called before init().
#[wasm_bindgen]
pub fn add_spi_flash(peripheral: &str, jedec_id: u32, data: &[u8], cs: Option<String>) {
    use crate::ext_devices::spi_flash::{SpiFlash, SpiFlashConfig};
    let config = SpiFlashConfig {
        peripheral: peripheral.to_string(),
        jedec_id,
        content: data.to_vec(),
        size: data.len(),
        cs,
    };
    let flash = SpiFlash::new(config);
    system::get_ext_devices().lock().unwrap().spi_flashes
        .push(std::rc::Rc::new(std::cell::RefCell::new(flash)));
}

/// Debug: flash state summary [wel, status1, cs_state, dummy_pending, pending_program_len]
#[wasm_bindgen]
pub fn spi_flash_debug(peripheral: &str) -> Vec<u32> {
    use crate::ext_devices::SpiFlash;
    let mut out = vec![];
    for f in system::get_ext_devices().lock().unwrap().spi_flashes.iter() {
        let f = f.borrow();
        if f.config.peripheral == peripheral {
            out.push(if f.wel { 1 } else { 0 });
            out.push(f.status1 as u32);
            out.push(if f.cs_state { 1 } else { 0 });
            out.push(f.dummy_pending as u32);
            out.push(f.pending_program.as_ref().map(|p| p.data.len() as u32).unwrap_or(0));
            out.push(f.reply.as_ref().map(|_| 1u32).unwrap_or(0));
        }
    }
    out
}
#[wasm_bindgen]
pub fn add_i2c_eeprom(peripheral: &str, address: u8, data: &[u8]) {
    use crate::ext_devices::i2c_eeprom::{I2cEeprom, I2cEepromConfig};
    let config = I2cEepromConfig {
        peripheral: peripheral.to_string(),
        address,
        content: data.to_vec(),
        size: data.len(),
    };
    let eeprom = I2cEeprom::new(config);
    system::get_ext_devices().lock().unwrap().i2c_eeproms
        .push(std::rc::Rc::new(std::cell::RefCell::new(eeprom)));
}

/// Register a software SPI device. Must be called before init().
#[wasm_bindgen]
pub fn add_software_spi(name: &str, cs: Option<String>, clk: &str, miso: &str, mosi: &str) {
    system::get_software_spi_configs().lock().unwrap()
        .push((name.to_string(), cs, clk.to_string(), miso.to_string(), mosi.to_string()));
}

// ── SPI bus taps (JS hardware layer) ───────────────────────────────────────
// The wasm models the chip only: the SPI controller shifts bytes on the
// bus, and a tap makes every byte/CS event visible to the JS hardware
// layer, which implements the actual device protocol (TFT, sensor, ...).
// Byte/CS event word: bit31 = CS edge, bit30 = asserted, bits7..0 = byte.

/// Register a protocol-agnostic tap on an SPI peripheral. Must be called
/// before init(). `cs` optionally names the GPIO pin used as chip select
/// ("PA4"); when given, CS edges are reported in the event stream. `dc`
/// optionally names a data/command pin; its level is reported in bit 29 of
/// each byte event (1 = data) so the JS device can parse TFT-style traffic.
#[wasm_bindgen]
pub fn spi_tap(peripheral: &str, cs: Option<String>, dc: Option<String>) {
    use crate::ext_devices::spi_tap::{SpiTap, SpiTapConfig};
    let config = SpiTapConfig {
        peripheral: peripheral.to_string(),
        cs,
        dc,
    };
    let mut ext = system::get_ext_devices().lock().unwrap();
    // Tap index = registration order among taps on this peripheral; the
    // facade assigns spec._tapIdx in the same order from opts.spi.
    let tap_idx = ext.spi_taps.iter()
        .filter(|t| t.borrow().config.peripheral == peripheral)
        .count() as u32;
    ext.spi_taps
        .push(std::rc::Rc::new(std::cell::RefCell::new(SpiTap::with_idx(config, tap_idx))));
}

/// Drain all SPI tap events for a peripheral since the last call.
#[wasm_bindgen]
pub fn spi_take_events(peripheral: &str) -> Vec<u32> {
    system::spi_tap_take_events(peripheral)
}

/// Push bytes the JS device answers on the MISO line (read transactions).
#[wasm_bindgen]
pub fn spi_push_miso(peripheral: &str, bytes: &[u8]) {
    system::spi_tap_miso_push(peripheral, bytes);
}

/// Drop stale queued MISO bytes for one peripheral (F1 `clearRx` parity).
/// Pair with `spi_push_miso`: clear at transfer start, then prefill the
/// computed response. See `system::spi_tap_miso_clear` for the structural
/// limit (single-step transactions need a model-side device instead).
#[wasm_bindgen]
pub fn spi_clear_miso(peripheral: &str) {
    system::spi_tap_miso_clear(peripheral);
}

/// Add an SD card in SPI mode (synchronous model-side protocol engine).
/// Must be called before init(). `blocks` = 512-byte blocks (erased 0xFF);
/// the card answers CMD0/8/55/41/58/16/13/9/10/17/18/24 synchronously per
/// byte, so CMD17 block reads land in the same transfer (the JS tap
/// round-trip is structurally one transfer late — see sd_card.rs).
/// `cs` optionally names the GPIO chip-select ("PA4").
#[wasm_bindgen]
pub fn add_spi_sd_card(peripheral: &str, blocks: u32, cs: Option<String>) {
    use crate::ext_devices::sd_card::{SdCard, SdCardConfig};
    let config = SdCardConfig {
        peripheral: peripheral.to_string(),
        blocks: (blocks.max(1)) as usize,
        cs,
    };
    let card = SdCard::new(config);
    system::get_ext_devices().lock().unwrap().spi_sds
        .push(std::rc::Rc::new(std::cell::RefCell::new(card)));
}

/// Add a synchronous SPI register file. `framing`: 0 = MFRC522/CC1101
/// (address byte bit7=read, bits6:0=addr, auto-inc data phase; the
/// address-phase transfer returns `status`), 1 = nRF24L01+ (command
/// byte, STATUS-first wire byte, R/W_REGISTER, payload FIFOs — queue
/// RX payloads with `spi_regfile_push_payload`), 2 = FM25V RAMTRON
/// (cmd byte + 24-bit address), 3 = Bosch BMI270 (MFRC shape plus one
/// dummy turnaround byte before read data; writes have no dummy).
/// Must be called before
/// init(). `size` is the register count (<=128); `init` seeds the
/// registers. Answers per byte in the same transfer, unlike the JS tap
/// (see spi_regfile.rs).
#[wasm_bindgen]
pub fn add_spi_regfile(peripheral: &str, cs: Option<String>, size: u32, init: &[u8], status: u8, framing: u8) {
    use crate::ext_devices::spi_regfile::{SpiRegFile, SpiRegFileConfig};
    let config = SpiRegFileConfig {
        peripheral: peripheral.to_string(),
        cs,
        size: size as usize,
        init: init.to_vec(),
        status,
        framing,
        ro_mask: Vec::new(),
    };
    let dev = std::rc::Rc::new(std::cell::RefCell::new(SpiRegFile::new(config)));
    link_spi_regfile_air_peers(&dev);
    system::get_ext_devices().lock().unwrap().spi_regfiles.push(dev);
}

/// Link a freshly registered regfile with every already-registered
/// NRF24 regfile (bidirectional air peers — see spi_regfile.rs
/// `nrf_air_attempt`). Non-NRF framings pair with nothing. Called
/// before the push so the lock is never held across the borrow of
/// the newcomer while the list lock is taken again inside.
fn link_spi_regfile_air_peers(dev: &std::rc::Rc<std::cell::RefCell<crate::ext_devices::spi_regfile::SpiRegFile>>) {
    use crate::ext_devices::spi_regfile::FRAMING_NRF24;
    if !dev.borrow().is_nrf24() { return; }
    let ext = system::get_ext_devices();
    let g = ext.lock().unwrap();
    for existing in g.spi_regfiles.iter() {
        if existing.borrow().config.framing == FRAMING_NRF24 {
            existing.borrow_mut().link_air_peer(dev);
            dev.borrow_mut().link_air_peer(existing);
        }
    }
}

/// Like `add_spi_regfile`, plus a per-register read-only mask
/// (`ro_mask[i] != 0` = writes to register i are ignored). Parts
/// whose status bits share an address the guest writes (MAX7456
/// VM0/VP) need seeded RO bits to survive the guest's own writes.
#[wasm_bindgen]
pub fn add_spi_regfile_masked(peripheral: &str, cs: Option<String>, size: u32, init: &[u8], status: u8, framing: u8, ro_mask: &[u8]) {
    use crate::ext_devices::spi_regfile::{SpiRegFile, SpiRegFileConfig};
    let config = SpiRegFileConfig {
        peripheral: peripheral.to_string(),
        cs,
        size: size as usize,
        init: init.to_vec(),
        status,
        framing,
        ro_mask: ro_mask.to_vec(),
    };
    let dev = std::rc::Rc::new(std::cell::RefCell::new(SpiRegFile::new(config)));
    link_spi_regfile_air_peers(&dev);
    system::get_ext_devices().lock().unwrap().spi_regfiles.push(dev);
}

/// Add an FM25V RAMTRON FRAM peer with an explicit part profile:
/// `addr_len` address bytes per READ/WRITE (2 for FM25V02-class, 3 for
/// FM25V10-class) and the 9 RDID data bytes clocked after cmd 0x9F
/// (bytes [7..8] are the capacity/part match key table drivers check —
/// FM25V02A: [.., 0xC2, 0x22, 0x08]). `init` seeds the flat image
/// (pass 0xFF-filled for erased FRAM). Must be called before init().
#[wasm_bindgen]
pub fn add_spi_ramtron(peripheral: &str, cs: Option<String>, size: u32, init: &[u8], addr_len: u8, rdid: &[u8]) {
    use crate::ext_devices::spi_regfile::{SpiRegFile, SpiRegFileConfig, FRAMING_RAMTRON};
    let config = SpiRegFileConfig {
        peripheral: peripheral.to_string(),
        cs,
        size: size as usize,
        init: init.to_vec(),
        status: 0,
        framing: FRAMING_RAMTRON,
        ro_mask: Vec::new(),
    };
    let mut dev = SpiRegFile::new(config);
    dev.set_ramtron_profile(addr_len, rdid);
    system::get_ext_devices().lock().unwrap().spi_regfiles
        .push(std::rc::Rc::new(std::cell::RefCell::new(dev)));
}

/// Read one register of an SPI regfile on `peripheral` (harness probe;
/// 0xFF when no regfile is registered there).
#[wasm_bindgen]
pub fn spi_regfile_get(peripheral: &str, reg: u8) -> u8 {
    let ext = system::get_ext_devices();
    let g = ext.lock().unwrap();
    for d in g.spi_regfiles.iter() {
        let d = d.borrow();
        if d.config.peripheral == peripheral {
            let regs = d.regs();
            return regs.get(reg as usize).copied().unwrap_or(0xFF);
        }
    }
    0xFF
}

/// Queue an RX payload on an NRF24-framed regfile (host = the air
/// interface; STATUS RX_DR/RX_P_PIPE derive from the queue front).
/// Works before or after init() — mutates the registered device.
#[wasm_bindgen]
pub fn spi_regfile_push_payload(peripheral: &str, pipe: u8, data: &[u8]) {
    let ext = system::get_ext_devices();
    let mut g = ext.lock().unwrap();
    for d in g.spi_regfiles.iter() {
        let mut d = d.borrow_mut();
        if d.config.peripheral == peripheral {
            d.push_rx_payload(pipe, data);
            return;
        }
    }
}

/// Attempt over-air transmission of queued NRF24 TX payloads on the
/// regfile registered on `peripheral` (optionally narrowed by `cs`,
/// for two NRF24s sharing one SPI bus): the modeled CE pulse. The
/// commit-time attempt already runs at W_TX_PAYLOAD CS-deassert;
/// this re-attempts a MAX_RT-retained head after the peer joined
/// the channel. Returns true if any payload left the TX FIFO.
/// Works before or after init() — mutates the registered device.
#[wasm_bindgen]
pub fn spi_regfile_air_flush(peripheral: &str, cs: Option<String>) -> bool {
    let ext = system::get_ext_devices();
    let mut g = ext.lock().unwrap();
    for d in g.spi_regfiles.iter() {
        let is_match = {
            let b = d.borrow();
            b.is_nrf24() && b.config.peripheral == peripheral
                && (cs.is_none() || b.config.cs == cs)
        };
        if is_match {
            return d.borrow_mut().nrf_air_flush();
        }
    }
    false
}

/// Overwrite the SPI SD card image on `peripheral` with raw bytes
/// (filesystem seeding for FS-level tests). Truncates to the card size;
/// call after `add_spi_sd_card`, before or after init().
#[wasm_bindgen]
pub fn spi_sd_load_image(peripheral: &str, data: &[u8]) {
    let ext = system::get_ext_devices();
    let mut g = ext.lock().unwrap();
    for card in g.spi_sds.iter() {
        let mut c = card.borrow_mut();
        if c.config.peripheral == peripheral {
            c.load_image(data);
            return;
        }
    }
}

// ── I2C bus taps (JS hardware layer) ───────────────────────────────────────

/// Register a protocol-agnostic I2C slave on a peripheral. Must be called
/// before init(). The address is ACKed like any other registered slave;
/// master writes queue for JS (`i2c_take_tx`) and JS-pushed bytes are
/// returned on master reads (`i2c_push_rx`).
#[wasm_bindgen]
pub fn i2c_register_slave(peripheral: &str, address: u8) {
    use crate::ext_devices::i2c_tap::{I2cTap, I2cTapConfig};
    let config = I2cTapConfig {
        peripheral: peripheral.to_string(),
        address,
    };
    system::get_ext_devices().lock().unwrap().i2c_taps
        .push(std::rc::Rc::new(std::cell::RefCell::new(I2cTap::new(config))));
}

/// Drain all events for a tapped I2C slave since the last call. Each entry
/// is a u32: bit31 = START/STOP boundary event (bit30 = 1 START / 0 STOP);
/// bit30 WITHOUT bit31 = master-read request `(1<<30)|addr7`, pushed at the
/// address phase of a read from a tapped slave (parseI2c dispatches onRead
/// on it); otherwise the low byte is one byte the master wrote.
#[wasm_bindgen]
pub fn i2c_take_events(peripheral: &str) -> Vec<u32> {
    system::i2c_tap_take_tx(peripheral)
}

/// Drain every protocol-tap queue (I2C TX/RX, SPI events/MISO) plus the
/// deferred fault channels, keeping device registrations. Reset hygiene
/// for `emu.reset()`: no stale bus event or latched fault may survive it.
#[wasm_bindgen]
pub fn drain_tap_queues() {
    system::drain_tap_queues();
}

/// Queue bytes the tapped I2C slave answers on master reads.
#[wasm_bindgen]
pub fn i2c_push_rx(peripheral: &str, bytes: &[u8]) {
    system::i2c_tap_rx_push(peripheral, bytes);
}

/// Queue bytes for ONE tapped slave address on a shared bus (the slave at
/// `address` pops these first; the legacy `i2c_push_rx` queue is the
/// fallback). Multi-slave buses must use this (or the facade's demuxed
/// push) or one slave's chunk fill is served to another.
#[wasm_bindgen]
pub fn i2c_push_rx_addr(peripheral: &str, address: u8, bytes: &[u8]) {
    system::i2c_tap_rx_push_addr(peripheral, address & 0x7F, bytes);
}

// ── I2C register-file devices (DS3231 RTC) ─────────────────────────────────

/// Register a pointer-addressed register file (DS3231 RTC style) on an I2C
/// peripheral. Must be called before init(). The first write byte of each
/// transaction is the register pointer, subsequent bytes land at `ptr++`;
/// reads return `regs[ptr++]` (pointer persists across address matches).
#[wasm_bindgen]
pub fn i2c_register_regfile(peripheral: &str, address: u8, size: usize, init: &[u8]) {
    i2c_register_regfile_ex(peripheral, address, size, init, &[], 1);
}

/// Like `i2c_register_regfile`, plus per-register clear-on-read masks
/// (self-clearing bits, e.g. LSM6DS3TR-C CTRL3 SW_RESET at 0x12 mask 0x01)
/// and the register-pointer width (`ptr_bytes`: 1 = DS3231 style,
/// 2 = SCCB camera sensors with 16-bit BE register addresses).
#[wasm_bindgen]
pub fn i2c_register_regfile_ex(peripheral: &str, address: u8, size: usize, init: &[u8], clear_on_read: &[u8], ptr_bytes: u8) {
    use crate::ext_devices::i2c_regfile::{I2cRegFile, I2cRegFileConfig};
    let config = I2cRegFileConfig {
        peripheral: peripheral.to_string(),
        address,
        size,
        init: init.to_vec(),
        clear_on_read: clear_on_read.to_vec(),
        ptr_bytes,
    };
    system::get_ext_devices().lock().unwrap().i2c_regfiles
        .push(std::rc::Rc::new(std::cell::RefCell::new(I2cRegFile::new(config))));
}

/// Read one register of the first matching regfile on a peripheral.
#[wasm_bindgen]
pub fn i2c_regfile_get(peripheral: &str, offset: usize) -> u8 {
    system::get_ext_devices().lock().unwrap().i2c_regfiles.iter()
        .find(|d| d.borrow().config.peripheral == peripheral)
        .map(|d| d.borrow().get(offset))
        .unwrap_or(0)
}

/// Write one register of the first matching regfile on a peripheral
/// (JS-side poke, e.g. temperature coming from outside the guest).
#[wasm_bindgen]
pub fn i2c_regfile_set(peripheral: &str, offset: usize, value: u8) {
    if let Some(d) = system::get_ext_devices().lock().unwrap().i2c_regfiles.iter()
        .find(|d| d.borrow().config.peripheral == peripheral)
    {
        d.borrow_mut().set(offset, value);
    }
}

// ── I2C multi-master + SMBus/PEC harness ─────────────────────────────────

/// Harness = the other master: arm arbitration loss on the next address
/// phase of the I2C block at `base` (one-shot; ARLO latches, bus lost).
#[wasm_bindgen]
pub fn i2c_arm_arb_loss(base: u32) {
    let sys = crate::sys();
    sys.p.i2c_arm_arb_loss(base);
}

/// Harness = the SMBus alerting device (host-notify source): arm the
/// address returned in DR on the next Alert-Response-Address read.
#[wasm_bindgen]
pub fn i2c_arm_smbus_alert(base: u32, addr: u8) {
    let sys = crate::sys();
    sys.p.i2c_arm_smbus_alert(base, addr);
}

/// Current PEC accumulator of the I2C block at `base` (scope probe).
#[wasm_bindgen]
pub fn i2c_pec(base: u32) -> u8 {
    let sys = crate::sys();
    sys.p.i2c_pec(base)
}

/// Push host entropy words into the RNG pool (true-noise samples from JS
/// `crypto.getRandomValues` or equivalent). Consumed FIFO, one word per
/// regen; when the pool drains the model falls back to the deterministic
/// LCG (SR SECS reports fallback-active).
#[wasm_bindgen]
pub fn rng_seed_entropy(words: &[u32]) {
    crate::peripherals::rng::rng_seed_entropy(words);
}

/// Host entropy words currently pooled (0 = LCG fallback active).
#[wasm_bindgen]
pub fn rng_entropy_avail() -> usize {
    crate::peripherals::rng::rng_entropy_avail()
}

// ── QSPI external flash (JS-provided image) ───────────────────────────────

/// Register an external QSPI flash image for the named QUADSPI peripheral.
/// Must be called before init(): the model binds its flash backend once at
/// construction and never rescans. `data` is the raw flash contents (e.g. a
/// W25Q-style image); indirect read/write transfers are serviced from it.
#[wasm_bindgen]
pub fn qspi_register_flash(name: &str, data: &[u8]) {
    crate::peripherals::qspi::qspi_register_flash(name, data);
}

/// Register an external OCTOSPI flash image for the named OCTOSPI1/
/// OCTOSPI2 peripheral. Must be called before init() (same binding
/// rule as QSPI above); indirect read/write/erase and the
/// memory-mapped window are serviced from `data`.
#[wasm_bindgen]
pub fn octospi_register_flash(name: &str, data: &[u8]) {
    crate::peripherals::octospi::octospi_register_flash(name, data);
}

// ── FSMC bank taps (JS memory-mapped device) ───────────────────────────────

/// Register a protocol-agnostic tap on an FSMC memory bank (0 = BANK1, the
/// 0x6000_0000 window). Must be called before init(): the Fsmc peripheral
/// binds its banks' devices once at construction and never rescans.
///
/// Every data-space access to the bank is queued for JS as TWO words —
/// header then value — where the header is `1<<31 | offset` for a write and
/// `offset` for a read. The offset matters: memory-mapped displays in
/// 8080 mode decode an address line as RS/DC, so the address is the only
/// thing separating a command write from a pixel write.
#[wasm_bindgen]
pub fn fsmc_tap(bank: u32) {
    use crate::ext_devices::fsmc_tap::{FsmcTap, FsmcTapConfig};
    let config = FsmcTapConfig { bank: bank as usize };
    system::get_ext_devices().lock().unwrap().fsmc_taps
        .push(std::rc::Rc::new(std::cell::RefCell::new(FsmcTap::new(config))));
}

/// Drain all FSMC tap events for a bank since the last call (2 words per
/// access, see `fsmc_tap`).
#[wasm_bindgen]
pub fn fsmc_take_events(bank: u32) -> Vec<u32> {
    system::fsmc_tap_take_events(bank as usize)
}

/// Queue values the JS device answers on subsequent bank reads, oldest
/// first. An exhausted queue reads back 0.
#[wasm_bindgen]
pub fn fsmc_push_data(bank: u32, values: &[u32]) {
    system::fsmc_tap_data_push(bank as usize, values);
}

/// Harness = the NAND flash array: bind an erased (0xFF) backing array of
/// `size` bytes to FSMC bank `bank` (0-3). Untapped data accesses go to
/// this array (program clears bits, reads return stored bytes).
#[wasm_bindgen]
pub fn fsmc_bind_nand(bank: usize, size: usize) {
    let sys = crate::sys();
    sys.p.fsmc_bind_nand(bank, size);
}

/// Erase `len` bytes at `offset` in FSMC bank `bank` (restore 0xFF) —
/// the silicon block-erase firmware runs before reprogram.
#[wasm_bindgen]
pub fn fsmc_nand_erase(bank: usize, offset: usize, len: usize) {
    let sys = crate::sys();
    sys.p.fsmc_nand_erase(bank, offset, len);
}

// ── DCMI frame source (JS camera sensor) ───────────────────────────────────
// The camera sensor is external hardware (JS). This feeds one captured
// frame (8-bit pixels, row-major) into the on-chip DCMI controller, which
// consumes it with real LINE/FRAME/OVR semantics.

/// Provide the next camera frame to the DCMI controller (8-bit pixels,
/// row-major, width x height). The next CAPTURE start consumes it.
#[wasm_bindgen]
pub fn dcmi_feed_frame(w: u32, h: u32, pixels: &[u8]) {
    system::dcmi_feed_frame(w, h, pixels);
}

/// Forget any fed frame (stop the camera).
#[wasm_bindgen]
pub fn dcmi_clear() {
    system::dcmi_clear();
}

/// Provide frame bytes to the Alif CSI capture model (raw pixel bytes,
/// tiled/truncated to the programmed frame size at each CR start).
/// AE3 stand-in maps only (peripherals/alif_csi.rs).
#[wasm_bindgen]
pub fn csi_feed_frame(pixels: &[u8]) {
    system::csi_feed_frame(pixels);
}

/// Forget any fed CSI frame (model falls back to its gradient).
#[wasm_bindgen]
pub fn csi_clear() {
    system::csi_clear();
}

/// Harness = the camera sync lines: drive VSYNC/HSYNC levels and the PCLK
/// divider. A rising VSYNC edge loads an armed capture (CAPTURE set, frame
/// fed); HSYNC low holds pixels (horizontal blanking); PCLK div scales
/// pixels-per-tick (16/div, min 1). Defaults (true, true, 1) = free-run.
#[wasm_bindgen]
pub fn dcmi_set_sync(vsync: bool, hsync: bool, pclk_div: u32) {
    system::dcmi_set_sync(vsync, hsync, pclk_div);
}

use cpu::{Cpu, mem::{FlatMemory, Memory}};

/// Collect callee peeks for leaf-inline translation: every BL target
/// in the submitted window (decoded with tb_xlate's own math), plus
/// the tail-branch target of each peeked callee (one level — the
/// `getCurrentMillis -> b.w HAL_GetTick` shape). peek16 is
/// side-effect-free (plain ranges only; unmapped targets simply
/// yield short/absent slices and the leaf declines). Bounded: 24
/// halfwords per target (leaves are <= 8 insns by validation).
fn build_callees(mem: &FlatMemory, ops: &[u16], base_pc: u32) -> Vec<(u32, Vec<u16>)> {
    let mut queue: Vec<u32> = Vec::new();
    let mut i = 0usize;
    while i < ops.len() {
        let op = ops[i];
        if (op & 0xF800) == 0xF000 && i + 1 < ops.len() {
            let o2 = ops[i + 1];
            if o2 & 0xC000 == 0xC000 && o2 & 0x1000 != 0 {
                let pc = base_pc.wrapping_add((i as u32) * 2);
                queue.push(tb_xlate::branch25_target(pc, op, o2) & !1);
            }
        }
        i += (crate::cpu::thumb::len(op) / 2) as usize;
    }
    let mut seen: Vec<u32> = Vec::new();
    let mut out: Vec<(u32, Vec<u16>)> = Vec::new();
    while let Some(t) = queue.pop() {
        let t = t & !1;
        if seen.contains(&t) {
            continue;
        }
        seen.push(t);
        let mut v: Vec<u16> = Vec::new();
        let mut a = t;
        for _ in 0..24 {
            match mem.peek16(a) {
                Some(h) => {
                    v.push(h);
                    a = a.wrapping_add(2);
                }
                None => break,
            }
        }
        if let Some(tt) = tb_xlate::tail_branch_target(&v, 0, t) {
            let tt = tt & !1;
            if !seen.contains(&tt) {
                queue.push(tt);
            }
        }
        out.push((t, v));
    }
    out
}
#[wasm_bindgen]
pub struct WasmCpu {
    cpu: Cpu,
    /// CPU2 (CM0+) for dual-core phase 1 (WB55). Lazily created by
    /// `cpu2_set_pc_sp`; `None` until then, so single-core behavior is
    /// untouched. Both cores run against the ONE `mem` field in slices
    /// (never concurrently), which is the shared-memory semantics the
    /// design calls for without an Rc<RefCell<>> refactor of every
    /// existing accessor (deviation from the brief's suggested shape,
    /// same observable behavior: see the lane report).
    cpu2: Option<Box<Cpu>>,
    /// Pending M0-strict mode for CPU2 (default true — WB CPU2 is a
    /// Cortex-M0+ by silicon). Applied at creation and by
    /// `set_m0_strict2`; survives CPU2 resets like the Cpu field itself.
    cpu2_m0_strict: bool,
    /// Pending DP-FPU mode for CPU2 (default false). H745 CPU2 is a
    /// Cortex-M4F (fpv4-sp, single precision — DP encodings must fault
    /// exactly like CPU1's M4F profile), but the flag exists so a
    /// future M7-class CPU2 can opt in symmetrically to `set_fp_dp`.
    /// Applied at creation and by `set_fp_dp2`; survives CPU2 resets.
    cpu2_fp_dp: bool,
    /// Pending ARMv8-M mode for CPU2 (default false). STM32N6 HE is a
    /// Cortex-M55 (v8.1-M): DLS/LE scalar loops are v8m-gated in the
    /// decoder, so CPU2 needs its own flag beside CPU1's `set_v8m`.
    /// Applied at creation and by `set_v8m2`; survives CPU2 resets.
    cpu2_v8m: bool,
    /// CPU2 private memory (STM32N6): when true, CPU2 runs against a
    /// deep copy of `mem` (`mem2`, cloned at first use) instead of the
    /// shared FlatMemory — HP/HE TCMs alias the same guest addresses
    /// on silicon as private per-core banks. MMIO still routes to the
    /// one shared peripheral model. Default false (WB55/H745 shared).
    cpu2_private_mem: bool,
    mem2: Option<Box<FlatMemory>>,
    mem: FlatMemory,
}
#[wasm_bindgen]
impl WasmCpu {
    #[wasm_bindgen(constructor)]
    pub fn new(sp: u32, pc: u32, flash_size: u32, ram_size: u32) -> Self { Self { cpu: Cpu::new(sp, pc), cpu2: None, cpu2_m0_strict: true, cpu2_fp_dp: false, cpu2_v8m: false, cpu2_private_mem: false, mem2: None, mem: FlatMemory::new(flash_size as usize, ram_size as usize) } }
    /// Load firmware bytes (writes through flash protection).
    pub fn load_firmware(&mut self, data: &[u8], base: u32) { self.mem.load(data, base); }

    /// Explicitly map a zero-filled RAM region (the JS driver's
    /// `extra_ram`): unlike load(), this creates the region even
    /// inside a peripheral-numbered range (STM32N6 AXI SRAM at
    /// 0x62000000..0x63400000 sits in the FSMC window, where load()'s
    /// new-region creation is blocked by the never-load-into-MMIO
    /// guard). Driver intent is explicit here, so mapped RAM wins
    /// over MMIO routing for exactly this span (periph_routed).
    pub fn map_extra_ram(&mut self, base: u32, size: u32) { self.mem.map_extra(base, size as usize); }

    /// Boot-alias DATA window below 0x10000 (see FlatMemory::alias_data_low):
    /// true (default) on F4/WB, false on H7 (ITCM). The JS driver sets it
    /// from the SVD/chip hint at emulator creation.
    pub fn set_alias_data_low(&mut self, v: bool) { self.mem.alias_data_low = v; }
    /// Move the flash window before `load_firmware` (default
    /// 0x08000000): STM32N6 XSPI flash @0x80000000 sits inside the
    /// FSMC/peripheral range, so without this every loaded byte
    /// drops. See FlatMemory::set_flash_base.
    pub fn set_flash_base(&mut self, base: u32) { self.mem.set_flash_base(base); }
    /// Boot-alias DATA exclusion bound (default 0x10000; STM32N6
    /// ITCM needs 0x40000). See FlatMemory::alias_data_top.
    pub fn set_alias_data_top(&mut self, top: u32) { self.mem.set_alias_data_top(top); }
    /// STM32F7 ITCM flash alias at [0x0020_0000, +flash.len()) (see
    /// FlatMemory::itcm_flash_alias): the JS driver sets it from the
    /// stm32f7 chip hint at emulator creation.
    pub fn set_itcm_flash_alias(&mut self, v: bool) { self.mem.set_itcm_flash_alias(v); }
    pub fn read8(&self, addr: u32) -> u8 { self.mem.read8(addr) }
    pub fn write8(&mut self, addr: u32, v: u8) { self.mem.write8(addr, v) }
    pub fn read32(&self, addr: u32) -> u32 { self.mem.read32(addr) }
    pub fn write32(&mut self, addr: u32, v: u32) { self.mem.write32(addr, v) }
    /// Region table for shared-memory translation: flat [guest_base,
    /// buffer_ptr_offset, len] triples (flash first). See
    /// FlatMemory::region_offsets.
    pub fn region_offsets(&self) -> Vec<u32> { self.mem.region_offsets() }
    /// Buffer-stability key for translated-block caches (bumped only when
    /// a region buffer can move, i.e. load()/map_extra() growth).
    pub fn layout_version(&self) -> u32 { self.mem.layout_version as u32 }
    pub fn mem_read(&self, addr: u32, len: u32) -> Vec<u8> {
        // Host probe crossing: never trip a debug watchpoint.
        let prev = debug_fabric::watch_suppress_set(true);
        let mut out = vec![0; len as usize];
        if !self.mem.read_range(addr, &mut out) {
            let bytewise: Vec<u8> = (0..len).map(|i| self.mem.read8(addr.wrapping_add(i))).collect();
            debug_fabric::watch_suppress_set(prev);
            return bytewise;
        }
        debug_fabric::watch_suppress_set(prev);
        out
    }
    /// Store sequence counter (see FlatMemory::write_seq): sampled around
    /// native chunks so writeless fragments skip mirror invalidation.
    pub fn mem_write_seq(&self) -> u64 {
        self.mem.write_seq
    }
    pub fn mem_write(&mut self, addr: u32, data: &[u8]) {
        // Host probe crossing: never trip a debug watchpoint.
        let prev = debug_fabric::watch_suppress_set(true);
        if self.mem.write_range(addr, data) {
            debug_fabric::watch_suppress_set(prev);
            return;
        }
        for (i, &b) in data.iter().enumerate() { self.mem.write8(addr.wrapping_add(i as u32), b); }
        debug_fabric::watch_suppress_set(prev);
    }
    /// Batched scatter-write: flat [addr, len] pairs applied in order from
    /// one concatenated blob. IDENTICAL semantics to N mem_write calls
    /// (fast RAM path per range, per-byte slow path otherwise, same order)
    /// with one wasm-bindgen crossing instead of N. The translated-
    /// block writeback drains hundreds of tiny dirty ranges per run
    /// (a strided framebuffer column = 200 x 1-4B ranges); unbatched that
    /// is ~200 crossings per hit and dominates hit cost (caught by the
    /// DOOM A/B: 365K ranges, ~250ms overhead). Malformed tails
    /// (odd pairs, short blob) are ignored, never partially misapplied:
    /// a pair is applied only when its full slice is present.
    pub fn mem_write_multi(&mut self, pairs: &[u32], data: &[u8]) {
        let mut off = 0usize;
        let mut i = 0usize;
        while i + 1 < pairs.len() {
            let (addr, len) = (pairs[i], pairs[i + 1] as usize);
            let end = match off.checked_add(len) {
                Some(e) => e,
                None => break,
            };
            if end > data.len() {
                break;
            }
            let buf = &data[off..end];
            if !self.mem.write_range(addr, buf) {
                for (j, &b) in buf.iter().enumerate() {
                    self.mem.write8(addr.wrapping_add(j as u32), b);
                }
            }
            off = end;
            i += 2;
        }
    }
    /// Fill a flash range with 0xFF (erase applied by the JS flash driver
    /// after `flash_take_erase`; clamped to mapped flash, then completed
    /// with `flash_erase_applied`). Debugger/firmware images use `load_firmware`.
    pub fn flash_fill_erase(&mut self, start: u32, len: u32) { self.mem.fill_flash_erase(start, len); }
    /// Program one word into mapped flash with NOR semantics (applied by
    /// the JS flash driver after `flash_take_program`; clamped).
    pub fn flash_program_word(&mut self, addr: u32, word: u32) { self.mem.flash_program_word(addr, word); }
    pub fn reset_cpu(&mut self, sp: u32, pc: u32) { self.cpu.reset(sp, pc); }
    /// Enable/disable inline guest exception delivery (NVIC SysTick, ETH,
    /// USART RX, SVC, PendSV...). Off by default (polling-only: pending
    /// model IRQs never stop execution).
    pub fn set_deliver_irqs(&mut self, v: bool) {
        self.cpu.deliver_irqs = v;
        // Phase 2: mirror to CPU2 when it exists (created later picks
        // CPU1's flag up in cpu2_set_pc_sp).
        if let Some(c2) = self.cpu2.as_mut() { c2.deliver_irqs = v; }
    }
    pub fn set_m0_strict(&mut self, v: bool) { self.cpu.m0_strict = v; }
    /// Cortex-M3 strict mode (ARMv7-M base profile: no VFP, no
    /// TBB/TBH, no DSP-extension multiplies; decoder faults take the
    /// UsageFault ladder). Default false (M4F profile). Survives
    /// `reset` like `m0_strict`; CPU1 only, mirroring `set_m0_strict`.
    pub fn set_m3_strict(&mut self, v: bool) { self.cpu.m3_strict = v; }
    /// Cortex-M33 (ARMv8-M Mainline, NS subset) mode: SG/TT/TTT,
    /// LDAx/STLx (+exclusive forms), MSPLIM/PSPLIM + STKOF, v8-M
    /// EXC_RETURN format. Default false (ARMv7-M profile). Survives
    /// `reset` like `m3_strict`; CPU1 only, mirroring `set_m3_strict`.
    /// Also latches the SCB CCR RES1 composition (system atomic).
    pub fn set_v8m(&mut self, v: bool) {
        self.cpu.v8m = v;
        crate::system::set_v8m_active(v);
    }
    /// TrustZone present (S4): full dual-state Security Extension —
    /// banked registers, SAU/IDAU attribution enforcement, SecureFault,
    /// SG/BXNS/BLXNS/FNC_RETURN, callee-saved frames, ITNS/PRIS/
    /// BFHFNMINS. Implies ARMv8-M (pair with `set_v8m(true)`). CPU1 only.
    /// Also latches the model-side tz gate (system atomic).
    pub fn set_tz(&mut self, v: bool) {
        self.cpu.tz = v;
        crate::system::set_tz_active(v);
    }
    /// GTZC TZEN option-bit state (RM0456 §5.4.6): true (default) is
    /// the TF-M target — MPCBB SEC/PRIV reset to all-set and the
    /// security half of the §5.4.2 judge live; false clears the
    /// MPCBB reset fill (direct-NS demo lane: privilege half only).
    /// Re-seeds the MPCBB fills when called after init_svd.
    pub fn set_tzen(&mut self, v: bool) {
        crate::system::set_gtzc_tzen(v);
        crate::sys().p.gtzc_reseed_mpcbb();
    }
    /// TB latch delivery snapshot: would SysTick deliver if due right
    /// now (armed + TICKINT + unmasked + priority beats current)?
    /// The driver seeds this + systick_next_delta() into TB module
    /// globals at run entry; in-module latch checks exit kind-4
    /// exactly at the tick boundary when set (Wall 1, §320).
    pub fn tb_systick_deliverable(&self) -> bool {
        self.cpu.systick_deliverable_now(crate::sys())
    }
    /// Generalized latch snapshot (§332): earliest-due periodic source
    /// (SysTick/TIM) would deliver if it pended now.
    pub fn tb_due_deliverable(&self) -> bool {
        self.cpu.due_deliverable_now(crate::sys())
    }
    /// SecureOnly tier (S3): the Security Extension is present and the
    /// PE stays Secure — SAU storage feeds `TT`'s security half and
    /// EXC_RETURN carries S/ES; nothing is enforced (no SecureFault,
    /// which is the S4 full-TrustZone tier). Implies being an ARMv8-M
    /// part (pair with `set_v8m(true)`); only consulted inside the v8m
    /// paths. Also latches the model-side SAU gate (system atomic).
    /// CPU1 only, mirroring `set_v8m`.
    pub fn set_secure_only(&mut self, v: bool) {
        self.cpu.secure_only = v;
        crate::system::set_secure_only_active(v);
    }
    /// Enable the double-precision FPU profile (Cortex-M7 class: DP
    /// arithmetic + D16-D31 file, fpv5-d16). Off by default (M4F
    /// single-precision profile — DP instructions fault loudly);
    /// the H7 board wiring turns it on per chip. Survives `reset`
    /// like `m0_strict`.
    pub fn set_fp_dp(&mut self, v: bool) { self.cpu.fp_dp = v; }
    /// Current DP profile state (driver/board wiring readback).
    pub fn get_fp_dp(&self) -> bool { self.cpu.fp_dp }
    /// Opt-in functional I/D cache model (Cortex-M7 class): when on, the
    /// memory path consults line-buffered I/D caches and SCB maintenance
    /// (MMIO + cp15) actually cleans/invalidates; DMA paths bypass (no
    /// snoop), so missing maintenance reproduces the silicon stale-data
    /// failure. Off by default (byte-identical coherent path).
    pub fn set_caches_enabled(&mut self, v: bool) { crate::cpu::mem::set_cache_enabled(v); }
    /// TB-active fusion gate: while translated blocks are enabled, the
    /// interpreter's stack-counter fusion stands down so chunk-end PCs
    /// land on loop boundaries where TB submits engage (see cpu::TB_ACTIVE).
    pub fn set_tb_active(&mut self, v: bool) { crate::cpu::set_tb_active(v); }
    /// True while halted in WFI/WFE (low-power). The driver advances virtual
    /// time and calls `wake()` once an interrupt is pending.
    pub fn sleeping(&self) -> bool { self.cpu.sleeping }
    pub fn wake(&mut self) { self.cpu.sleeping = false; }
    pub fn get_ipsr(&self) -> u32 { self.cpu.ipsr }
    /// Active IT-block length (0 = no predicated instructions pending).
    /// The TB driver only submits it_n==0 stretches (predicated flag
    /// semantics live in the interpreter).
    pub fn get_it_n(&self) -> u32 { self.cpu.it_n as u32 }
    pub fn get_pc(&self) -> u32 { self.cpu.regs.r[15] }
    /// ART-lite buffered/prefetched flash line ids (pc>>4;
    /// 0xFFFF_FFFF = none). The TB driver seeds translated modules
    /// with these and writes the post-run state back, so TB and
    /// interpreter fetches share one ART state machine.
    pub fn get_art_state(&self) -> Vec<u32> {
        vec![self.cpu.art_line, self.cpu.art_next]
    }
    /// Restore ART-lite line state after a translated run.
    pub fn set_art_state(&mut self, line: u32, next: u32) {
        self.cpu.art_line = line;
        self.cpu.art_next = next;
    }
    pub fn get_sp(&self) -> u32 { self.cpu.regs.r[13] }
    /// Write the live SP (r13). Needed by the flat translator, whose
    /// PUSH/POP decomposition moves SP inside a translated run; the
    /// interpreter re-syncs the MSP/PSP bank on its next dispatch.
    pub fn set_sp(&mut self, v: u32) { self.cpu.regs.r[13] = v; }
    pub fn get_regs(&self) -> Vec<u32> { self.cpu.regs.r.to_vec() }
    pub fn get_xpsr(&self) -> u32 { self.cpu.regs.xpsr }
    /// Write one low register (r0-r12 only; r13-r15 via reset_cpu).
    /// TB-driver sync-back for translated blocks (their subset provably
    /// touches nothing else — see tb_xlate). Covers r0-r12 + lr; SP/PC
    /// go through reset_cpu/set_pc (the translator never writes them).
    pub fn set_reg(&mut self, i: u32, v: u32) {
        if (i as usize) < 13 || i == 14 {
            self.cpu.regs.r[i as usize] = v;
        }
    }
    /// Bulk TB-driver sync-back: r0-r12 + lr + xpsr in ONE call (15
    /// per-reg crossings dominate the translated-run fixed cost).
    /// Layout: [r0..r12, lr, xpsr] (15 entries; short slices set what
    /// fits, SP/PC untouched — the translator never writes them).
    pub fn set_regs_bulk(&mut self, v: &[u32]) {
        let n = v.len().min(13);
        self.cpu.regs.r[..n].copy_from_slice(&v[..n]);
        if v.len() > 13 {
            self.cpu.regs.r[14] = v[13];
        }
        if v.len() > 14 {
            self.cpu.regs.xpsr = v[14];
        }
    }
    /// Bulk snapshot for the miss path (mirrors set_regs_bulk layout).
    pub fn get_regs_bulk(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(15);
        out.extend_from_slice(&self.cpu.regs.r[..13]);
        out.push(self.cpu.regs.r[14]);
        out.push(self.cpu.regs.xpsr);
        out
    }
    /// Write xPSR (TB-driver sync-back; translated flag writes are exact).
    pub fn set_xpsr(&mut self, v: u32) { self.cpu.regs.xpsr = v; }
    /// Write PC (TB-driver fallthrough advance; Thumb bit preserved).
    pub fn set_pc(&mut self, v: u32) { self.cpu.regs.r[15] = v | 1; }
    /// Raw S0-S31 file (f32 bits; Dd aliases S(2d)/S(2d+1)). Debugger and
    /// driver visibility for the VFPv4-SP unit (nothing else reads these).
    pub fn get_sregs(&self) -> Vec<u32> { self.cpu.regs.s.to_vec() }
    /// FPSCR (cumulative flags, RMode, FZ/DN).
    pub fn get_fpscr(&self) -> u32 { self.cpu.regs.fpscr }
    /// Debugger poke for one S register (out of range is ignored).
    pub fn set_sreg(&mut self, i: u32, v: u32) {
        if (i as usize) < 32 {
            self.cpu.regs.s[i as usize] = v;
        }
    }
    /// Debugger poke for FPSCR, under the same write mask the guest VMSR
    /// uses (NZCVQC + AHP/DN/FZ/RMode + enables/flags; STRIDE/LEN/reserved
    /// stay zero).
    pub fn set_fpscr(&mut self, v: u32) {
        self.cpu.regs.fpscr = (self.cpu.regs.fpscr & !0xFFC0_01FF) | (v & 0xFFC0_01FF);
    }
    pub fn get_primask(&self) -> u32 { self.cpu.regs.primask }
    pub fn get_basepri(&self) -> u32 { self.cpu.regs.basepri as u32 }
    pub fn get_faultmask(&self) -> u32 { self.cpu.regs.faultmask as u32 }
    pub fn get_exc_depth(&self) -> u32 { self.cpu.exc_depth() as u32 }
    pub fn get_ipsr_val(&self) -> u32 { self.cpu.ipsr_val() as u32 }
    /// Diagnostic: packed last-INVPC record (see `Cpu::invpc_diag`).
    pub fn get_invpc_diag(&self) -> u32 { self.cpu.invpc_diag() }

    /// Diagnostic: live IT-block state packed [n:(idx<<8)|(cond<<12)|(mask<<16)]
    /// (arduhunt2 svc-in-IT wedge discrimination; permanent diag export).
    pub fn get_it_state(&self) -> u32 {
        (self.cpu.it_n() as u32)
            | ((self.cpu.it_idx() as u32) << 8)
            | ((self.cpu.it_cond() as u32) << 12)
            | ((self.cpu.it_mask() as u32) << 16)
    }

    /// Diagnostic: last fmuv3 trampoline-svc gate snapshot (see
    /// `Cpu::dbg_svc_tramp`): [it_n, it_idx, it_cond, it_mask, basepri,
    /// svc_group, masked, taken, faulted, svc_prio_byte].
    pub fn get_svc_tramp_diag(&self) -> Vec<u32> { self.cpu.dbg_svc_tramp.to_vec() }
    /// Diagnostic: tail-chain frame mismatches (see `Cpu::tail_diag`).
    pub fn get_tail_diag(&self) -> u32 { self.cpu.tail_diag() }
    /// Diagnostic: recent take/chain/return event ring (see `Cpu::dbg_exc_log`).
    pub fn get_exc_log(&self) -> Vec<u32> { self.cpu.dbg_exc_log.clone() }
    pub fn get_psp(&self) -> u32 { self.cpu.read_psp() }
    pub fn get_msp(&self) -> u32 { self.cpu.read_msp() }
    pub fn get_control(&self) -> u32 { self.cpu.regs.control }
    /// Fault program counter, or 0xFFFF_FFFF when running clean.
    pub fn fault_pc(&self) -> u32 { self.cpu.fault.map(|f| f.pc).unwrap_or(0xFFFF_FFFF) }
    /// Packed fault detail: op1 | op2<<16 | len<<... (see fault_op2/fault_len).
    pub fn fault_op1(&self) -> u32 { self.cpu.fault.map(|f| f.op1 as u32).unwrap_or(0) }
    pub fn fault_op2(&self) -> u32 { self.cpu.fault.map(|f| f.op2 as u32).unwrap_or(0) }
    pub fn fault_len(&self) -> u32 { self.cpu.fault.map(|f| f.len as u32).unwrap_or(0) }
    /// Last unmapped-memory access address, or 0xFFFF_FFFF when none.
    pub fn mem_fault(&self) -> u32 { self.mem.bad.get().unwrap_or(0xFFFF_FFFF) }
    pub fn step(&mut self, budget: u32) -> u32 {
        // CPU1 slice (dual-core phase 1): bracket with core 0 so the
        // NVIC-window dispatch serves CPU1's view. Behaviorally a no-op
        // when CPU2 was never created (current_core defaults to 0 and
        // reset_globals clears it).
        crate::system::set_current_core(0);
        let n = self.cpu.run(sys(), &mut self.mem, budget);
        crate::system::set_current_core(0);
        n
    }
    /// Create/reset CPU2 at (pc, sp) — the M0+ reset vector, read by the
    /// driver from its image's vector table. Argument order is (pc, sp)
    /// to mirror `cpu2_step` naming; the Thumb bit on pc is OR'd in.
    /// CPU2 starts M0-strict (see `cpu2_m0_strict`) with exception
    /// delivery mirroring CPU1's mode, selecting nvic2/SCB2/SysTick2
    /// via its `core_id` (phase 2). Idempotent: a second call resets
    /// the existing CPU2.
    pub fn cpu2_set_pc_sp(&mut self, pc: u32, sp: u32) {
        match self.cpu2.as_mut() {
            Some(c2) => {
                c2.reset(sp, pc | 1);
                // Phase 2: identity + delivery mode survive resets
                // (reset() does not touch either field).
                c2.core_id = 1;
                c2.deliver_irqs = self.cpu.deliver_irqs;
                c2.v8m = self.cpu2_v8m;
            }
            None => {
                let mut c2 = Box::new(Cpu::new(sp, pc | 1));
                // Cpu::new clears the process-global mode latches as
                // fresh-instance hygiene — but creating CPU2 is not a
                // fresh instance: CPU1's live profile (its set_v8m /
                // set_tz / set_secure_only globals, which every model
                // path reads) must survive. Re-latch CPU1's triple
                // (§157: the AE3 dual-M55 boot lost v8m here and decoded
                // the guest's PMSAv8 program as v7 Device, faulting
                // legal unaligned accesses in REPL eval).
                crate::system::set_v8m_active(self.cpu.v8m);
                crate::system::set_tz_active(self.cpu.tz);
                crate::system::set_secure_only_active(self.cpu.secure_only);
                c2.m0_strict = self.cpu2_m0_strict;
                c2.fp_dp = self.cpu2_fp_dp;
                c2.v8m = self.cpu2_v8m;
                c2.core_id = 1;
                // Phase 2: CPU2 delivery mirrors CPU1's mode at
                // creation (the JS driver sets CPU1's deliver flag
                // before cpu2_set_pc_sp; set_deliver_irqs mirrors live).
                c2.deliver_irqs = self.cpu.deliver_irqs;
                self.cpu2 = Some(c2);
            }
        }
        // STM32N6 private-TCM mode: clone the (fully loaded) shared
        // memory once; CPU2 runs on the copy from here on. Callers load
        // both images into `mem` before cpu2_set_pc_sp (the JS driver
        // order), so the clone carries both flash banks.
        if self.cpu2_private_mem {
            self.ensure_mem2();
        }
    }

    /// Create CPU2's private memory (deep copy of `mem`) if enabled
    /// and absent. Setup-time only.
    fn ensure_mem2(&mut self) {
        if self.cpu2_private_mem && self.mem2.is_none() {
            self.mem2 = Some(Box::new(self.mem.clone_memory()));
        }
    }

    /// Set CPU2's ARMv8-M mode (mirror of `set_v8m` / `set_fp_dp2`).
    /// May be called before `cpu2_set_pc_sp` (applied at creation) or
    /// after (applies live). Default false.
    pub fn set_v8m2(&mut self, v: bool) {
        self.cpu2_v8m = v;
        if let Some(c2) = self.cpu2.as_mut() {
            c2.v8m = v;
        }
    }

    /// Current CPU2 v8M state (pending flag before creation, live
    /// instance value afterwards — mirrors `get_fp_dp2`).
    pub fn get_v8m2(&self) -> bool {
        match self.cpu2.as_ref() {
            Some(c2) => c2.v8m,
            None => self.cpu2_v8m,
        }
    }

    /// Enable CPU2 private memory (see the `cpu2_private_mem` field).
    /// Call before `cpu2_set_pc_sp`; the clone happens there (images
    /// must already be loaded into the shared memory). Disabling after
    /// creation keeps the existing copy (cpu2_step keeps using it).
    pub fn set_cpu2_private_mem(&mut self, v: bool) {
        self.cpu2_private_mem = v;
        if v {
            self.ensure_mem2();
        }
    }

    /// Load firmware into CPU2's private memory (creating the clone
    /// first when private mode is on; the shared memory otherwise).
    pub fn load_firmware2(&mut self, data: &[u8], base: u32) {
        self.ensure_mem2();
        match self.mem2.as_mut() {
            Some(m) => m.load(data, base),
            None => self.mem.load(data, base),
        }
    }

    /// CPU2-memory read (private copy when enabled, shared otherwise).
    pub fn cpu2_read32(&self, addr: u32) -> u32 {
        match self.mem2.as_ref() {
            Some(m) => m.read32(addr),
            None => self.mem.read32(addr),
        }
    }

    /// CPU2-memory write (see `cpu2_read32`).
    pub fn cpu2_write32(&mut self, addr: u32, v: u32) {
        self.ensure_mem2();
        match self.mem2.as_mut() {
            Some(m) => m.write32(addr, v),
            None => self.mem.write32(addr, v),
        }
    }
    /// Set CPU2's M0-strict mode (independent of CPU1's `set_m0_strict`).
    /// May be called before `cpu2_set_pc_sp` (the value is applied at
    /// creation) or after (applies live). Default true.
    pub fn set_m0_strict2(&mut self, v: bool) {
        self.cpu2_m0_strict = v;
        if let Some(c2) = self.cpu2.as_mut() {
            c2.m0_strict = v;
        }
    }
    /// Set CPU2's double-precision FPU profile (mirror of
    /// `set_m0_strict2` / CPU1's `set_fp_dp`). May be called before
    /// `cpu2_set_pc_sp` (applied at creation) or after (applies live).
    /// Default false (M4F single-precision profile).
    pub fn set_fp_dp2(&mut self, v: bool) {
        self.cpu2_fp_dp = v;
        if let Some(c2) = self.cpu2.as_mut() {
            c2.fp_dp = v;
        }
    }
    /// Current CPU2 DP profile state (driver/board wiring readback).
    /// Mirrors `get_fp_dp` for CPU1; reports the pending flag before
    /// CPU2 creation, the live instance value afterwards.
    pub fn get_fp_dp2(&self) -> bool {
        match self.cpu2.as_ref() {
            Some(c2) => c2.fp_dp,
            None => self.cpu2_fp_dp,
        }
    }
    /// CPU2's live program counter (Thumb bit set), or 0xFFFF_FFFF
    /// when CPU2 was never created. Probes assert each core executes
    /// inside its own flash bank (CM7 bank1 / CM4 bank2 on H745).
    pub fn get_pc2(&self) -> u32 {
        match self.cpu2.as_ref() {
            Some(c2) => c2.regs.r[15],
            None => 0xFFFF_FFFF,
        }
    }
    /// CPU2's live register file (r0-r15; empty when never created) —
    /// dual-core fault-frame evidence (mirrors `get_regs` for CPU1).
    pub fn get_regs2(&self) -> Vec<u32> {
        match self.cpu2.as_ref() {
            Some(c2) => c2.regs.r.to_vec(),
            None => Vec::new(),
        }
    }
    /// Run CPU2 for up to `budget` instructions against the shared
    /// memory; returns executed instructions (0 when CPU2 was never
    /// created). Sets `current_core()==1` around the slice so NVIC
    /// MMIO dispatches to CPU2's view, then restores 0. The run
    /// publishes to the shared INSTRUCTION_COUNT itself (Cpu::run), so
    /// callers must NOT tick_n the returned count (same rule as step()).
    pub fn cpu2_step(&mut self, budget: u32) -> u32 {
        crate::system::set_current_core(1);
        self.ensure_mem2();
        let n = match self.cpu2.as_mut() {
            Some(c2) => match self.mem2.as_mut() {
                Some(m2) => c2.run(sys(), m2, budget),
                None => c2.run(sys(), &mut self.mem, budget),
            },
            None => 0,
        };
        crate::system::set_current_core(0);
        n
    }
    /// Non-consuming: the core would take an exception at the next
    /// instruction boundary (enabled + unmasked + preempting). Translated
    /// blocks never touch the NVIC, so the TB driver checks this between
    /// runs and lets the interpreter deliver. See Cpu::pending_ready.
    pub fn pending_exception_ready(&self) -> bool { self.cpu.pending_ready(sys()) }
    /// Leaf-inline translation (driver methods): peek every BL target
    /// in the submitted window (plus its tail target, one level) from
    /// live memory via peek16 (side-effect-free) and translate with
    /// validated leaves expanded inline — the Arduino delay() shape
    /// (BL yield / BL getCurrentMillis inside a counted loop). The
    /// pure free-fn forms (bindings.tb_translate_*) stay leaf-blind
    /// for the synthetic test harnesses.
    pub fn tb_translate_leaf(
        &self,
        ops: &[u16],
        segs: &[u32],
        base_pc: u32,
        entry_pc: u32,
        direct: bool,
    ) -> Vec<u8> {
        let callees = build_callees(&self.mem, ops, base_pc);
        let refs: Vec<(u32, &[u16])> = callees.iter().map(|(t, v)| (*t, &v[..])).collect();
        // strict16 follows the executing core's own m0_strict state
        // (instance-correct: WB55 CPU1 is M4F, its CPU2 never submits).
        tb_xlate::translate_leaf(ops, segs, base_pc, entry_pc, direct, &refs, self.cpu.m0_strict).bytes
    }
    /// Packed region shape for tb_translate_leaf (bit0 = is_loop,
    /// exit_off << 1). Must agree with tb_translate_leaf (same peek).
    pub fn tb_translate_leaf_meta(
        &self,
        ops: &[u16],
        segs: &[u32],
        base_pc: u32,
        entry_pc: u32,
        direct: bool,
    ) -> u32 {
        let callees = build_callees(&self.mem, ops, base_pc);
        let refs: Vec<(u32, &[u16])> = callees.iter().map(|(t, v)| (*t, &v[..])).collect();
        tb_xlate::region_meta_leaf(ops, segs, base_pc, entry_pc, direct, &refs, self.cpu.m0_strict)
    }
    /// PC-trace control for differential debugging (see cpu::trace_*).
    pub fn trace_start(&mut self) { cpu::trace_start(); }
    pub fn trace_stop(&mut self) { cpu::trace_stop(); }
    pub fn take_trace(&mut self) -> Vec<u32> { cpu::take_trace() }

    // ── Debug fabric (host-facing SWD DP + halt/step/breakpoints) ──
    // See src/debug_fabric.rs for the full contract. The DP is not
    // memory-mapped anywhere; these exports are the probe-facing
    // register set the facade's `debug` object and `swd*` methods wrap.

    /// Halt the core at the next instruction boundary (the run loop
    /// stops before executing the instruction at the live PC; guest
    /// registers stay readable). Also drives the DBGMCU halt flag, so
    /// freeze-bit clocks actually hold while halted.
    pub fn debug_halt(&mut self) { debug_fabric::set_halted(true); }
    /// Resume execution, stepping over a breakpoint at the resume PC.
    pub fn debug_run(&mut self) {
        let pc = self.cpu.regs.r[15];
        debug_fabric::resume_at(pc);
    }
    /// Execute exactly one instruction (fusions stand down), stepping
    /// over a breakpoint at the current PC. Returns instructions run.
    pub fn debug_step(&mut self) -> u32 {
        let pc = self.cpu.regs.r[15];
        debug_fabric::resume_at(pc);
        debug_fabric::set_step_one(true);
        let n = self.step(1);
        debug_fabric::set_step_one(false);
        n
    }
    pub fn debug_halted(&self) -> bool { debug_fabric::halted() }
    /// Breakpoints or watchpoints armed (translated-block stand-down
    /// predicate for the JS driver; halted is checked separately).
    pub fn debug_armed(&self) -> bool { debug_fabric::armed() }
    /// Host breakpoint at `addr` (halfword-exact). Returns the slot id.
    pub fn debug_set_breakpoint(&mut self, addr: u32) -> u32 {
        debug_fabric::add_breakpoint(addr)
    }
    pub fn debug_clear_breakpoint(&mut self, slot: u32) -> bool {
        debug_fabric::remove_breakpoint(slot)
    }
    /// Watchpoint over `[addr, addr+len)`; kind mask 1=read, 2=write,
    /// 3=both (0 maps to both). Returns the slot id.
    pub fn debug_set_watchpoint(&mut self, kind: u32, addr: u32, len: u32) -> u32 {
        debug_fabric::add_watchpoint(kind, addr, len)
    }
    pub fn debug_clear_watchpoint(&mut self, slot: u32) -> bool {
        debug_fabric::remove_watchpoint(slot)
    }
    /// Drain the trip log: flat `[code, addr, pc]` triples (codes in
    /// debug_fabric.rs: 1 host-BP, 2 FPB-BP, 3 watch-R, 4 watch-W).
    pub fn debug_take_trips(&mut self) -> Vec<u32> { debug_fabric::take_trips() }

    /// DP register read (byte offset: 0x00 DPIDR (= live DBGMCU
    /// IDCODE), 0x04 ABORT, 0x08 CTRL/STAT, 0x0C RDBUFF, 0x10 SELECT
    /// readback — see debug_fabric::dp_read).
    pub fn swd_dp_read(&self, addr: u32) -> u32 {
        debug_fabric::dp_read(addr, crate::peripherals::dbgmcu::live_idcode(sys()))
    }
    pub fn swd_dp_write(&mut self, addr: u32, v: u32) {
        debug_fabric::dp_write(addr, v);
    }
    /// Stored DP SELECT word (host convenience; silicon reads RDBUFF
    /// at the SELECT address instead).
    pub fn swd_select(&self) -> u32 { debug_fabric::dp_select() }
    /// AP read for the selected AP (DP SELECT APSEL). Only AP0 exists:
    /// bank 0 CSW(0x00)/TAR(0x04)/DRW(0x08)/BASE(0xF8)/IDR(0xFC); DRW
    /// reads guest memory at TAR (32-bit, CSW AddrInc single steps
    /// TAR by 4) and mirrors into DP RDBUFF like every AP read. Other
    /// APs/banks read 0 (no AP fabric — documented subset).
    pub fn swd_ap_read(&mut self, bank: u32, reg: u32) -> u32 {
        let v = if debug_fabric::ap_sel() != 0 || bank != 0 {
            0
        } else {
            match reg & !3 {
                0x00 => debug_fabric::ap_csw(),
                0x04 => debug_fabric::ap_tar(),
                0x08 => {
                    let prev = debug_fabric::watch_suppress_set(true);
                    let v = self.mem.read32(debug_fabric::ap_tar());
                    debug_fabric::watch_suppress_set(prev);
                    if (debug_fabric::ap_csw() >> 4) & 3 == 1 {
                        let t = debug_fabric::ap_tar();
                        debug_fabric::ap_tar_set(t.wrapping_add(4));
                    }
                    v
                }
                // STM32F4-class AHB-AP constants (BASE observed on
                // silicon parts; IDR 0x04770001 per OpenOCD stm32f4
                // target scripts — ASSUMPTION class, same caveat as
                // the DEV_ID pins in init_svd_chip).
                0xF8 => 0xE00E_1000,
                0xFC => 0x0477_0001,
                _ => 0,
            }
        };
        debug_fabric::rdbuff_set(v);
        v
    }
    /// AP write (subset mirror of `swd_ap_read`; DRW writes guest
    /// memory at TAR with the same AddrInc rule).
    pub fn swd_ap_write(&mut self, bank: u32, reg: u32, v: u32) {
        if debug_fabric::ap_sel() != 0 || bank != 0 {
            return;
        }
        match reg & !3 {
            0x00 => debug_fabric::ap_csw_set(v),
            0x04 => debug_fabric::ap_tar_set(v),
            0x08 => {
                let prev = debug_fabric::watch_suppress_set(true);
                self.mem.write32(debug_fabric::ap_tar(), v);
                debug_fabric::watch_suppress_set(prev);
                if (debug_fabric::ap_csw() >> 4) & 3 == 1 {
                    let t = debug_fabric::ap_tar();
                    debug_fabric::ap_tar_set(t.wrapping_add(4));
                }
            }
            _ => {}
        }
    }
    /// DCRSR-style core register write (0-12, 13 SP, 14 LR, 15 PC,
    /// 16 xPSR). Like silicon, writes land only while the core is
    /// halted; returns true when applied.
    pub fn swd_reg_write(&mut self, idx: u32, v: u32) -> bool {
        if !debug_fabric::halted() {
            return false;
        }
        match idx {
            0..=12 => self.set_reg(idx, v),
            13 => self.set_sp(v),
            14 => self.set_reg(14, v),
            15 => self.set_pc(v),
            16 => self.set_xpsr(v),
            _ => return false,
        }
        true
    }
}
