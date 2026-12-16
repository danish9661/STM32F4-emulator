use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub trait Memory {
    fn read8(&self, addr: u32) -> u8;
    fn read16(&self, addr: u32) -> u16;
    fn read32(&self, addr: u32) -> u32;
    /// Instruction fetch (exactly like read16, except an unmapped fetch
    /// pends an execute-class bus fault instead of a data-class one, and
    /// no MPU data check runs — the loop-top XN check owns execute
    /// permission, which is also the more correct fault class there).
    fn fetch16(&self, addr: u32) -> u16;
    /// Mapped for any access (peripheral space, flash, RAM, extras).
    /// The run loop pre-checks fetches with this so a wild PC faults
    /// precisely instead of executing a dummy NOP (which would advance PC
    /// and let the re-fault clobber BFAR).
    fn is_mapped(&self, addr: u32) -> bool;
    fn write8(&mut self, addr: u32, v: u8);
    fn write16(&mut self, addr: u32, v: u16);
    fn write32(&mut self, addr: u32, v: u32);
}

#[derive(Clone)]
pub struct MemRegion {
    pub base: u32,
    pub data: Vec<u8>,
}

pub(crate) const PLAIN_FLASH: u8 = 0;
pub(crate) const PLAIN_RAM: u8 = 1;
pub(crate) const PLAIN_EXTRA: u8 = 2;

/// A pre-resolved plain-memory location (see `FlatMemory::plain_loc`):
/// which region, and the byte offset of the validated range start inside
/// that region's buffer.
#[derive(Clone, Copy)]
pub struct PlainLoc {
    kind: u8,
    idx: u16,
    off: u32,
}

/// QUADSPI memory-mapped window (AHB 0x90000000, DCR FSIZE-sized,
/// typically 16MB): when the QSPI model reports the window live (last
/// mode switch was memory-mapped), guest reads come straight from the
/// bound flash image; otherwise the window reads erased (0xFFFFFFFF).
pub(crate) fn is_qspi_mmap(addr: u32) -> bool {
    (addr >= 0x90000000 && addr < 0xA0000000)
        && crate::sys().p.qspi_mmap_live()
}

/// Byte read through the QSPI memory-mapped window (LE assembly handled
/// by the callers; this serves one byte at the flash image offset).
fn qspi_mmap_byte(addr: u32) -> u8 {
    let w = crate::sys().p.qspi_mmap_read(addr.wrapping_sub(0x90000000) & !3);
    ((w >> ((addr & 3) * 8)) & 0xFF) as u8
}

/// OCTOSPI memory-mapped windows (OCTOSPI1 @0x70000000, OCTOSPI2
/// @0x90000000): live while the owning instance's CR.FMODE==3.
/// Range-gated like QSPI (one compare for normal firmware fetches).
pub(crate) fn is_octospi_mmap(addr: u32) -> bool {
    ((addr >= 0x70000000 && addr < 0x80000000)
        || (addr >= 0x90000000 && addr < 0xA0000000))
        && crate::sys().p.octospi_mmap_offset(addr).is_some()
}

fn octospi_mmap_byte(addr: u32) -> u8 {
    let base = if addr < 0x80000000 { 0x70000000 } else { 0x90000000 };
    let off = (addr.wrapping_sub(base) & !3) as u32;
    let w = crate::sys().p.octospi_mmap_read(addr, off);
    ((w >> ((addr & 3) * 8)) & 0xFF) as u8
}

// ================= Functional I/D caches (Cortex-M7 class, opt-in) =================
//
// Geometry — STM32F746 (RM0385, Cortex-M7 cache section: 32 KiB I-cache +
// 32 KiB D-cache) with the PM0253 CCSIDR field layout (Tables 80/81):
//   256 sets x 4 ways x 32-byte lines = 32 KiB per cache.
// CCSIDR fields: [31:28] policy WT,WB,RA,WA; [27:13] NumSets-1;
// [12:3] Associativity-1; [2:0] LineSize = log2(line bytes) - 4 = 1.
// D-cache is write-back, read/write-allocate (policy 0b0111); the I-cache
// is read-allocate only (0b0101). Named constants: a second chip geometry
// is a one-place change later (chip-selectable geometry is future work).
pub const CACHE_SETS: usize = 256;
pub const CACHE_WAYS: usize = 4;
pub const CACHE_LINE: usize = 32;
const CACHE_LINE_SHIFT: u32 = 5; // log2(32)
const CACHE_SET_MASK: u32 = (CACHE_SETS as u32) - 1;
const CACHE_TAG_SHIFT: u32 = CACHE_LINE_SHIFT + 8; // 5 + log2(256 sets)

/// CCSIDR value for the selected cache (PM0253 Tables 80/81 layout).
pub const fn cache_ccsidr(instr: bool) -> u32 {
    let policy: u32 = if instr { 0b0101 } else { 0b0111 };
    (policy << 28)
        | (((CACHE_SETS as u32) - 1) << 13)
        | (((CACHE_WAYS as u32) - 1) << 3)
        | 1 // LineSize: log2(32 bytes) - 4
}

// Enable state. CACHE_MASTER is the host opt-in (`set_cache_enabled`, the
// future `set_caches_enabled` wasm export); the two mirrors track CCR.DC
// (bit 16) / CCR.IC (bit 17) writes in the SCB model (scb.rs). The ACTIVE
// flags are what the hot paths test: one Relaxed load each, exactly the
// MPU_ON precedent — with caches off the only cost is that load plus a
// predicted-not-taken branch.
static CACHE_MASTER: AtomicBool = AtomicBool::new(false);
static CACHE_DC_MIRROR: AtomicBool = AtomicBool::new(false);
static CACHE_IC_MIRROR: AtomicBool = AtomicBool::new(false);
static CACHE_DC_ACTIVE: AtomicBool = AtomicBool::new(false);
static CACHE_IC_ACTIVE: AtomicBool = AtomicBool::new(false);
/// Bumped on every host enable so lines filled under an older enable
/// session can never be hit again (dirty lines left behind by a disable
/// are lost, like silicon software that disables DC without cleaning).
static CACHE_GEN: AtomicU64 = AtomicU64::new(0);

fn cache_refresh_active() {
    CACHE_DC_ACTIVE.store(
        CACHE_MASTER.load(Ordering::Relaxed) && CACHE_DC_MIRROR.load(Ordering::Relaxed),
        Ordering::Relaxed,
    );
    CACHE_IC_ACTIVE.store(
        CACHE_MASTER.load(Ordering::Relaxed) && CACHE_IC_MIRROR.load(Ordering::Relaxed),
        Ordering::Relaxed,
    );
}

/// Host opt-in for the functional cache model (default off).
pub fn set_cache_enabled(v: bool) {
    CACHE_MASTER.store(v, Ordering::Relaxed);
    if v {
        CACHE_GEN.fetch_add(1, Ordering::Relaxed);
    }
    cache_refresh_active();
}

/// CCR.DC mirror (called from the SCB model on CCR writes).
pub fn set_dc_cache_on(v: bool) {
    CACHE_DC_MIRROR.store(v, Ordering::Relaxed);
    cache_refresh_active();
}

/// CCR.IC mirror (called from the SCB model on CCR writes).
pub fn set_ic_cache_on(v: bool) {
    CACHE_IC_MIRROR.store(v, Ordering::Relaxed);
    cache_refresh_active();
}

/// Drop the guest-derived cache mirrors + queued maintenance ops (fresh
/// guest = CCR reset state). CACHE_MASTER (host opt-in) and CACHE_GEN
/// (monotonic generation) deliberately survive a guest reset; instance
/// turnover clears the master via `set_cache_enabled(false)`.
pub(crate) fn reset_cache_mirrors() {
    CACHE_DC_MIRROR.store(false, Ordering::Relaxed);
    CACHE_IC_MIRROR.store(false, Ordering::Relaxed);
    CACHE_MAINT_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).clear();
    CACHE_Q_PENDING.store(false, Ordering::Relaxed);
    cache_refresh_active();
}

/// True while the host enabled the cache model at all (CCSIDR/CLIDR/CTR
/// read RAZ with it off, like an M4 without caches — PM0253 §4.5.3).
pub fn caches_master_on() -> bool {
    CACHE_MASTER.load(Ordering::Relaxed)
}

#[inline]
pub(crate) fn dc_active() -> bool {
    CACHE_DC_ACTIVE.load(Ordering::Relaxed)
}

#[inline]
pub(crate) fn ic_active() -> bool {
    CACHE_IC_ACTIVE.load(Ordering::Relaxed)
}

/// Either cache consulting (fused executors that bulk-copy through
/// read_range/write_range must decline while this holds — those paths are
/// the DMA/debug bypass, not CPU-coherent).
pub fn caches_active() -> bool {
    dc_active() || ic_active()
}

// MMIO cache maintenance (SCB registers at 0xE000EF50+, core_cm7.h
// SCB_Type offsets 0x250..0x278) reaches us through the SCB model's write
// arm, which cannot touch FlatMemory. Ops therefore queue here (only
// while the master is on — with nothing resident they are no-ops) and
// drain at the next cache access, before that access observes state:
// single-threaded, so no guest-observable difference vs immediate apply.
static CACHE_MAINT_QUEUE: std::sync::Mutex<Vec<(u32, u32, u32)>> =
    std::sync::Mutex::new(Vec::new());

/// Fast-path mirror of "queue non-empty" (drain runs per cached byte;
/// the Mutex is only taken when maintenance is actually pending).
static CACHE_Q_PENDING: AtomicBool = AtomicBool::new(false);

/// Queue one maintenance op (CRm, op2, value) from the SCB MMIO path.
pub fn queue_cache_maint(crm: u32, op2: u32, val: u32) {
    CACHE_MAINT_QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((crm, op2, val));
    CACHE_Q_PENDING.store(true, Ordering::Relaxed);
}

/// Queued-op count (test/diagnostic visibility).
pub(crate) fn cache_maint_queue_len() -> usize {
    CACHE_MAINT_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).len()
}

fn take_cache_maint_queue() -> Vec<(u32, u32, u32)> {
    let q = std::mem::take(&mut *CACHE_MAINT_QUEUE.lock().unwrap_or_else(|e| e.into_inner()));
    CACHE_Q_PENDING.store(false, Ordering::Relaxed);
    q
}

/// SCB-relative MMIO offset (0x250-based, CMSIS SCB_Type) -> the cp15
/// (CRm, op2) pair with the same semantics. None = accept-and-ignore
/// (BPIALL 0x278: no branch predictor is modeled; reserved holes).
///   0x250 ICIALLU  -> (5,0)    0x258 ICIMVAU  -> (5,1)
///   0x25C DCIMVAC  -> (6,1)    0x260 DCISW    -> (6,2)
///   0x264 DCCMVAU  -> (11,1)   0x268 DCCMVAC  -> (10,1)
///   0x26C DCCSW    -> (10,2)   0x270 DCCIMVAC -> (14,1)
///   0x274 DCCISW   -> (14,2)   0x278 BPIALL   -> (none)
pub fn cache_mmio_op(scb_offset: u32) -> Option<(u32, u32)> {
    match scb_offset {
        0x250 => Some((5, 0)),
        0x258 => Some((5, 1)),
        0x25C => Some((6, 1)),
        0x260 => Some((6, 2)),
        0x264 => Some((11, 1)),
        0x268 => Some((10, 1)),
        0x26C => Some((10, 2)),
        0x270 => Some((14, 1)),
        0x274 => Some((14, 2)),
        _ => None,
    }
}

#[derive(Clone)]
struct CacheLine {
    tag: u32,
    valid: bool,
    dirty: bool,
    data: [u8; CACHE_LINE],
}

impl CacheLine {
    fn invalid() -> Self {
        Self { tag: 0, valid: false, dirty: false, data: [0; CACHE_LINE] }
    }
}

struct CacheState {
    ic: Vec<CacheLine>,
    dc: Vec<CacheLine>,
    ic_rr: [u16; CACHE_SETS],
    dc_rr: [u16; CACHE_SETS],
    /// Dirty D-cache lines evicted by a fill that ran under `&self`
    /// (read8/fetch16 cannot write the backing Vec). They hold the newest
    /// bytes for their line until the next `&mut` entry flushes them;
    /// fills and DMA-bypass reads overlay them (memory truth = Vec +
    /// spill, exactly what an eager writeback would have produced).
    spill: Vec<(u32, [u8; CACHE_LINE])>,
    gen: u64,
}

impl CacheState {
    fn new() -> Self {
        Self {
            ic: vec![CacheLine::invalid(); CACHE_SETS * CACHE_WAYS],
            dc: vec![CacheLine::invalid(); CACHE_SETS * CACHE_WAYS],
            ic_rr: [0; CACHE_SETS],
            dc_rr: [0; CACHE_SETS],
            spill: Vec::new(),
            gen: 0,
        }
    }
    fn reset_to(&mut self, gen: u64) {
        for l in self.ic.iter_mut().chain(self.dc.iter_mut()) {
            l.valid = false;
            l.dirty = false;
        }
        self.spill.clear();
        self.gen = gen;
    }
}

#[inline]
fn cache_line_split(addr: u32) -> (usize, u32, usize) {
    (
        ((addr >> CACHE_LINE_SHIFT) & CACHE_SET_MASK) as usize,
        addr >> CACHE_TAG_SHIFT,
        (addr & (CACHE_LINE as u32 - 1)) as usize,
    )
}

#[inline]
fn cache_line_base(set: usize, tag: u32) -> u32 {
    (tag << CACHE_TAG_SHIFT) | ((set as u32) << CACHE_LINE_SHIFT)
}

/// Record a pending writeback, replacing any older entry for the same
/// line (a line can be cleaned, rewritten and evicted again while one
/// spill entry is live; memory truth must be the NEWEST bytes).
fn spill_push(spill: &mut Vec<(u32, [u8; CACHE_LINE])>, base: u32, data: [u8; CACHE_LINE]) {
    spill.retain(|(b, _)| *b != base);
    spill.push((base, data));
}

pub(crate) fn is_periph(addr: u32) -> bool {
    // Covers the F4 AHB/APB space, USB OTG (0x50000000), and the WB55
    // AHB4 block @0x58000000.. (RCC/PWR/IPCC/HSEM/RNG/AES2/PKA) — holes
    // read benign-0 per the documented policy; the FSMC window starts
    // at 0x60000000 so the ranges stay disjoint.
    (addr >= 0x40000000 && addr < 0x60000000)
        // Full FSMC window (banks 1-4 every 0x10000000 up to 0xA0000000):
        // untapped banks must reach the model (inert 0), not the bus-fault
        // arms — the fsmc_test BANK4 probe depends on it.
        // (The QSPI mmap window 0x90000000 sits INSIDE the FSMC window:
        // it is checked FIRST by the read arms below, so a live mmap
        // mapping wins over the FSMC inert-0 while unmapped reads stay 0.)
        || (addr >= 0x60000000 && addr < 0xA0000000)
        || (addr >= 0xA0000000 && addr < 0xA2000000)
        || (addr >= 0xE0000000 && addr < 0xE1000000)
}

/// Factory OTP / system-memory window: ST devices carry one-time-
/// programmable data (device UID, version fields) at 0x1FFF7000..
/// 0x1FFF8000 (F4 UID at 0x1FFF7A10; WB55 OTP read by Flipper's
/// furi_hal_version_get_otp_version at 0x1FFF7000). Silicon reads it
/// as mapped memory; our model returns 0 (no per-device OTP contents
/// are modeled — firmware branches on version/UID fields must tolerate
/// the all-zero device, exactly as on a blank-OTP part). Writes are
/// ignored (factory-programmed, read-only here). Reads stay precise-
/// BusFault-free; wild memory elsewhere keeps the §25 fault arms.
pub(crate) const OTP_BASE: u32 = 0x1FFF_7000;
pub(crate) const OTP_END: u32 = 0x1FFF_8000;
/// H7 factory OTP/silicon IDs (UID at 0x1FF1E800..0x1FF1E80C; PX4 FMUv6x
/// reads it during early board init — found by loopd H743 boot probe,
/// BFAR 0x1FF1E800 PRECISERR when unmapped).
pub(crate) const OTP_H7_BASE: u32 = 0x1FF1_E800;
pub(crate) const OTP_H7_END: u32 = 0x1FF2_0000;
/// F7 factory OTP/silicon IDs (RM0385/Cube stm32f746xx.h: FLASH_OTP
/// 0x1FF0F000..0x1FF0F41F, UID_BASE 0x1FF0F420, FLASHSIZE 0x1FF0F442,
/// VREFINT/TEMP cal 0x1FF0F44A..E, PACKAGE 0x1FF0F7E0). Zephyr's
/// hwinfo_stm32 reads the UID words here for the USB serial string —
/// BFAR 0x1FF0F428 PRECISERR when unmapped.
pub(crate) const OTP_F7_BASE: u32 = 0x1FF0_F000;
pub(crate) const OTP_F7_END: u32 = 0x1FF0_F800;
/// Small-F7 factory OTP/silicon IDs (stm32f722xx.h CMSIS: FLASH_OTP
/// 0x1FF07800..0x1FF07A0F, UID_BASE 0x1FF07A10, FLASHSIZE 0x1FF07A22,
/// VREFINT_CAL 0x1FF07A2A, TS_CAL1/2 0x1FF07A2C/E). Betaflight F722
/// unified precise-BusFaulted at TS_CAL1 (BFAR 0x1FF07A2C) before.
pub(crate) const OTP_F7S_BASE: u32 = 0x1FF0_7800;
pub(crate) const OTP_F7S_END: u32 = 0x1FF0_7C00;
/// H7 backup SRAM (RM0433: 4 KB at 0x38800000, battery-backed domain).
/// Real writable RAM — PX4 FMUv6x NuttX allocates a heap region here
/// (ldrh [r4,#6] with r4=0x38800000 PRECISERRed when unmapped). Mapped
/// intrinsically like the OTP windows (silicon-fixed on every H7);
/// storage lives in the region table from construction.
pub(crate) const BKPSRAM_H7_BASE: u32 = 0x3880_0000;
pub(crate) const BKPSRAM_H7_END: u32 = 0x3880_1000;
#[inline]
pub(crate) fn is_otp(addr: u32) -> bool {
    (addr >= OTP_BASE && addr < OTP_END)
        || (addr >= OTP_H7_BASE && addr < OTP_H7_END)
        || (addr >= OTP_F7_BASE && addr < OTP_F7_END)
        || (addr >= OTP_F7S_BASE && addr < OTP_F7S_END)
}
/// WB0 OTP window [0x10001800, 0x10001C00): exactly 1 KB (RM0505
/// Table 20 User OTP 0x10001800-0x10001BFF; DS14210 §3.4.4 last word
/// 0x10001BFC; SEGGER ST_STM32WB0 OTP bank 0x10001800/1 KB) inside the
/// WB0 ROM window below the app-flash base (the FLASH_CTRL OTPWRITE
/// target; see the `wb0_otp` store field).
pub(crate) const WB0_OTP_BASE: u32 = 0x1000_1800;
pub(crate) const WB0_OTP_SIZE: usize = 0x400;
#[inline]
pub(crate) fn otp_range_lo(addr: u32) -> Option<u32> {
    if addr >= OTP_BASE && addr < OTP_END { Some(OTP_END) }
    else if addr >= OTP_H7_BASE && addr < OTP_H7_END { Some(OTP_H7_END) }
    else if addr >= OTP_F7_BASE && addr < OTP_F7_END { Some(OTP_F7_END) }
    else if addr >= OTP_F7S_BASE && addr < OTP_F7S_END { Some(OTP_F7S_END) }
    else { None }
}

/// Flat guest memory for the WASM-native CPU: flash + main SRAM + any number
/// of extra RAM/ROM regions (doom's EXTRAM at 0xC0000000, the WAD image at
/// 0xB8000000, ...). Peripheral addresses route into the Rust model via the
/// process-wide `SYS` instance (which `init`/`init_svd` installs before any
/// `WasmCpu` is created).
///
/// Flash is execute/read-only for the guest: normal `write8` stores to flash
/// are ignored, except while the flash is unlocked with PG set (program
/// stores apply with NOR 1->0 semantics) — real flash needs an erase/program
/// sequence, serviced by the JS flash driver (`fill_flash_erase` +
/// `flash_erase_applied`). `load()` bypasses the protection
/// and is the only way to get firmware into flash.
pub struct FlatMemory {
    pub flash: Vec<u8>,
    pub ram: Vec<u8>,
    pub extra: Vec<MemRegion>,
    /// WB0 OTP backing store: the 1 KB OTP area at 0x10001800
    /// (datasheet/SEGGER KB geometry; erased 0xFF at reset). Only the
    /// FLASH_CTRL OTPWRITE apply (`flash_program_word`) programs it,
    /// with NOR semantics and no erase path; guest stores to the
    /// window drop like the rest of the WB0 ROM window. Consulted by
    /// reads only under the same app-flash-base gate as
    /// `is_wb0_rom`, so other maps are untouched.
    wb0_otp: Vec<u8>,
    pub flash_base: u32,
    pub ram_base: u32,
    /// Boot-alias DATA window below 0x10000: true on F4/WB (no ITCM —
    /// data alias applies at every low address, so a NULL-port GPIO
    /// store at 0x1A lands in flash-ignore exactly like silicon);
    /// false on H7 (ITCM RAM owns [0, 0x10000) for data; alias fetches
    /// still apply). Set by the JS driver from the chip hint.
    pub alias_data_low: bool,
    /// Exclusion bound for the boot-alias DATA window when
    /// `alias_data_low` is false: data alias applies only at addresses
    /// >= this bound (default 0x10000 = H7 ITCM extent). Parts with
    /// larger ITCM (STM32N6: 256KB @0, SP=0x40000) raise it via
    /// `set_alias_data_top` so the alias cannot shadow the stack.
    /// Fetch alias is unaffected (any low address).
    pub alias_data_top: u32,
    /// STM32F7 ITCM flash alias: main flash is ALSO mapped at
    /// [0x0020_0000, +flash.len()) for execution/data via the ITCM bus
    /// (RM0431 memory map; Betaflight F74x/F765 linker scripts link
    /// .text there — ITCM_FLASH — while the image loads at AXIM flash
    /// 0x0800_0000, and set VTOR to the alias base). Set by the JS
    /// driver from the stm32f7 chip hint; off on every other family
    /// (F4 has no such window — the S6 differential maps stay exact).
    pub itcm_flash_alias: bool,
    /// Last unmapped access (read or write), for diagnostics. Reads of
    /// unmapped memory return 0; writes are dropped.
    pub bad: Cell<Option<u32>>,
    /// Count of guest-visible RAM/extra-region stores (fast + slow paths,
    /// DMA memmove, image loads). The translated-block driver samples it
    /// around native chunks: an unchanged value proves no native store
    /// touched guest RAM, so the mirror stays valid and the per-chunk
    /// tbGen invalidation can be skipped (VDP-class shapes alternate
    /// translated runs and writeless native fragments every column).
    /// Flash/periph/model writes never bump it (they cannot desync a RAM
    /// mirror page). Wrapping is fine (equality comparison only).
    pub write_seq: u64,
    /// Layout version: bumped whenever a region buffer can move (new extra
    /// region, backward/forward growth inside load(), map_extra()). Plain
    /// stores never move buffers (runtime writes never grow — unmapped
    /// writes BusFault instead), so a stable version across a run PROVES
    /// baked region addresses stay valid. Shared-memory translation (the
    /// mirror's replacement) keys its cache on this: any bump drops all
    /// translations. Setup-time only in practice (load/map_extra).
    pub layout_version: u64,
    /// Functional I/D cache arrays (opt-in, see the cache section above).
    /// Interior mutability because read8/fetch16 take `&self`; the borrow
    /// is only taken when a cache is active (the OFF path never touches it).
    cache: std::cell::RefCell<CacheState>,
}

impl FlatMemory {
    pub fn new(flash_size: usize, ram_size: usize) -> Self {
        Self {
            flash: vec![0; flash_size],
            ram: vec![0; ram_size],
            // H7 BKPSRAM is silicon-fixed; map it from construction so
            // translated-block region tables (snapshotted per run) see a
            // stable buffer without a layout bump. A JS extra_ram at the
            // same base would sit behind this one (first match wins).
            extra: vec![MemRegion {
                base: BKPSRAM_H7_BASE,
                data: vec![0; (BKPSRAM_H7_END - BKPSRAM_H7_BASE) as usize],
            }],
            wb0_otp: vec![0xFF; WB0_OTP_SIZE],
            flash_base: 0x08000000,
            ram_base: 0x20000000,
            alias_data_low: true,
            alias_data_top: 0x10000,
            itcm_flash_alias: false,
            bad: Cell::new(None),
            write_seq: 0,
            layout_version: 0,
            cache: std::cell::RefCell::new(CacheState::new()),
        }
    }

    /// Deep copy for CPU2 private-memory mode (STM32N6 HP/HE: both
    /// cores' ITCM/DTCM sit at the SAME guest addresses on silicon as
    /// private per-core TCMs — one shared FlatMemory would alias the
    /// two cores' RAM onto each other). Cache lines are dropped (the
    /// clone starts cold); every other field copies verbatim.
    pub fn clone_memory(&self) -> Self {
        Self {
            flash: self.flash.clone(),
            ram: self.ram.clone(),
            extra: self.extra.clone(),
            wb0_otp: self.wb0_otp.clone(),
            flash_base: self.flash_base,
            ram_base: self.ram_base,
            alias_data_low: self.alias_data_low,
            alias_data_top: self.alias_data_top,
            itcm_flash_alias: self.itcm_flash_alias,
            bad: std::cell::Cell::new(self.bad.get()),
            write_seq: self.write_seq,
            layout_version: self.layout_version,
            cache: std::cell::RefCell::new(CacheState::new()),
        }
    }

    /// Move the flash window (default 0x08000000). Setup-time only:
    /// call before `load()` (the JS driver does, from
    /// `opts.flash_base`). Parts whose flash lives inside a
    /// peripheral-numbered window (STM32N6 XSPI @0x80000000, inside
    /// the FSMC range) need this or every load byte drops into the
    /// MMIO hole. Bumps `layout_version` (`region_offsets()` carries
    /// the base, so cached translations must drop). The boot alias
    /// at [0, flash.len()) follows the same backing array at any base.
    pub fn set_flash_base(&mut self, base: u32) {
        self.flash_base = base;
        self.layout_version = self.layout_version.wrapping_add(1);
    }

    /// Set the boot-alias DATA exclusion bound (see the field doc).
    /// Setup-time only, like `set_flash_base`.
    pub fn set_alias_data_top(&mut self, top: u32) {
        self.alias_data_top = top;
    }

    /// Enable the STM32F7 ITCM flash alias window [0x0020_0000,
    /// +flash.len()) (see the field doc). Setup-time only, like
    /// `set_alias_data_top`. Bumps `layout_version` so any cached
    /// translated-block region tables drop.
    pub fn set_itcm_flash_alias(&mut self, on: bool) {
        self.itcm_flash_alias = on;
        self.layout_version = self.layout_version.wrapping_add(1);
    }

    /// Byte offset inside flash for the F7 ITCM alias window, or None.
    #[inline]
    fn itcm_alias_range(&self, addr: u32, size: u32) -> Option<usize> {
        if !self.itcm_flash_alias {
            return None;
        }
        let off = (addr as u64).wrapping_sub(0x0020_0000u64);
        let end = off.checked_add(size as u64)?;
        if end <= self.flash.len() as u64 {
            Some(off as usize)
        } else {
            None
        }
    }

    /// STM32WB0 boot-ROM window [0x10000000, 0x10040000): silicon ROM
    /// holding the SMPS/HSI trimming table (VALIDITY_LOCATION
    /// 0x10001EF8, PACKAGE_BASE 0x10001EEC, UID64_BASE 0x10001EF0 in
    /// stm32wb09.h) below the app-flash base 0x10040000. SystemInit
    /// reads the validity tag here at every boot; against a hole the
    /// read BusFaults before main. Same contract as the OTP windows
    /// (erased 0xFF reads — the tag check fails and the ROM-trim
    /// defaults load, exactly the no-trimming-table silicon path;
    /// writes drop after the MPU gate; fetch faults loudly, like
    /// OTP). Gated on the WB0 app-flash base so the F407/F429 CCM
    /// window at the same address (extra_ram regions) is untouched
    /// on every other map.
    #[inline]
    fn is_wb0_rom(&self, addr: u32) -> bool {
        self.flash_base == 0x1004_0000
            && (0x1000_0000..0x1004_0000).contains(&addr)
    }

    /// Offset into the WB0 OTP store, under the same app-flash-base
    /// gate as `is_wb0_rom` (the OTP window only exists on WB0 maps).
    #[inline]
    fn wb0_otp_off(&self, addr: u32) -> Option<usize> {
        if self.flash_base != 0x1004_0000 {
            return None;
        }
        let o = addr.wrapping_sub(WB0_OTP_BASE);
        if (o as usize) < WB0_OTP_SIZE { Some(o as usize) } else { None }
    }

    fn in_flash(&self, addr: u32) -> bool {
        // Main window OR the boot alias at [0, flash.len()) — one
        // backing array; index via flash_off, never `addr - flash_base`
        // (that underflows for alias addresses).
        self.flash_range(addr, 1).is_some()
    }
    fn in_ram(&self, addr: u32) -> bool {
        addr >= self.ram_base && (addr - self.ram_base) < self.ram.len() as u32
    }

    /// Peripheral routing with the configured-flash carve-out: an
    /// address inside the flash window routes to flash even when the
    /// window sits inside a peripheral-numbered range (N6 XSPI in
    /// the FSMC window). Only the configured window is carved out —
    /// untapped FSMC banks keep the inert-0 model route. Disjoint
    /// from `is_periph` at the default base, so the default path is
    /// byte-identical.
    ///
    /// Driver-mapped extra RAM also wins over MMIO routing: an
    /// `extra_ram` region the JS driver deliberately placed inside a
    /// peripheral-numbered range (STM32N6 AXI SRAM / GC heap at
    /// 0x62000000-0x63400000, inside the FSMC window) is real guest
    /// RAM — routing it to the FSMC model made every store vanish
    /// and every read return inert-0 (HE MicroPython: GC heap writes
    /// lost, `alloc` read back 0, memset marched to a BusFault).
    /// Untapped addresses keep the model route byte-identically.
    #[inline]
    fn periph_routed(&self, addr: u32) -> bool {
        is_periph(addr) && !self.in_flash(addr) && self.extra_idx(addr).is_none()
    }
    #[inline]
    fn periph_routed_fetch(&self, addr: u32) -> bool {
        is_periph(addr)
            && self.flash_range_fetch(addr, 1).is_none()
            && self.extra_idx(addr).is_none()
    }

    /// Region table for shared-memory translation: flat triples
    /// [guest_base, buffer_ptr_offset, len]. A wasm32 pointer IS an
    /// offset into the module's linear memory, so the translated block
    /// can address a guest byte at `addr` as `ptr_offset + (addr - base)`
    /// directly — no mirror, no copy, no sync. Flash comes first and is
    /// marked read-only by the caller (bit31 of the offset): guest stores
    /// to flash must keep the model's semantics (ignored, or programmed
    /// only while unlocked), so translated stores miss-exit instead.
    /// Buffers never move while `layout_version` is unchanged (plain
    /// stores never grow them); the driver keys its cache on that.
    pub fn region_offsets(&self) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::with_capacity(3 * (2 + self.extra.len()));
        let mut push = |base: u32, p: *const u8, len: usize| {
            out.push(base);
            out.push(p as usize as u32);
            out.push(len as u32);
        };
        push(self.flash_base, self.flash.as_ptr(), self.flash.len());
        push(self.ram_base, self.ram.as_ptr(), self.ram.len());
        for r in self.extra.iter() {
            push(r.base, r.data.as_ptr(), r.data.len());
        }
        out
    }
    #[inline]
    fn note_write(&mut self) {
        self.write_seq = self.write_seq.wrapping_add(1);
    }
    fn extra_idx(&self, addr: u32) -> Option<usize> {
        self.extra
            .iter()
            .position(|r| addr >= r.base && (addr - r.base) < r.data.len() as u32)
    }

    // ---- Functional cache internals (consulted only when active) ----
    //
    // Cacheable space is main flash + main SRAM only (the ranges the fast
    // paths serve). Extra regions, peripheral space, the FSMC window and
    // the QSPI mmap window bypass entirely — device memory is never
    // cached, like silicon. DMA and debugger bulk paths
    // (read_range/write_range, service_sync_dma) also bypass to the true
    // memory (Vec + spill overlay) with NO snooping: that non-coherence
    // is the silicon failure mode this model exists to reproduce.

    /// True when `[addr, addr+size)` is cacheable (main flash or SRAM).
    #[inline]
    fn cacheable(&self, addr: u32, size: u32) -> bool {
        self.flash_range(addr, size).is_some() || self.ram_range(addr, size).is_some()
    }

    /// True-memory byte for a cacheable address: backing Vec overlaid
    /// with pending writebacks (spill). Caller guarantees cacheable.
    fn raw_read8(&self, addr: u32) -> u8 {
        if dc_active() {
            let c = self.cache.borrow();
            for (base, data) in &c.spill {
                if addr.wrapping_sub(*base) < CACHE_LINE as u32 {
                    return data[(addr - *base) as usize];
                }
            }
        }
        if let Some(o) = self.flash_range(addr, 1) {
            self.flash[o]
        } else if let Some(o) = self.ram_range(addr, 1) {
            self.ram[o]
        } else {
            0
        }
    }

    /// Writeback target byte for a cacheable address (clean/flush paths).
    fn raw_write8(&mut self, addr: u32, v: u8) {
        if let Some(o) = self.flash_range(addr, 1) {
            self.flash[o] = v;
        } else if let Some(o) = self.ram_range(addr, 1) {
            self.ram[o] = v;
        }
        self.note_write();
    }

    /// Flush every pending writeback (spill) to the backing Vec. Called
    /// at `&mut` entries that write the Vec directly (DMA flush below,
    /// write_range, flash-program fallthrough) so a late writeback can
    /// never clobber newer memory contents.
    fn flush_spill(&mut self) {
        if self.cache.borrow().spill.is_empty() {
            return;
        }
        let spill = std::mem::take(&mut self.cache.borrow_mut().spill);
        for (base, data) in &spill {
            for i in 0..CACHE_LINE {
                self.raw_write8(base.wrapping_add(i as u32), data[i]);
            }
        }
    }

    /// Flat index of the line for `addr` in `dc`, filling on a miss
    /// (write-allocate: a dirty victim spills its bytes, never lost).
    fn dc_ensure_line(&self, addr: u32) -> usize {
        let (set, tag, _) = cache_line_split(addr);
        let gen = CACHE_GEN.load(Ordering::Relaxed);
        {
            let c = self.cache.borrow();
            if c.gen == gen {
                for w in 0..CACHE_WAYS {
                    let idx = set * CACHE_WAYS + w;
                    if c.dc[idx].valid && c.dc[idx].tag == tag {
                        return idx;
                    }
                }
            }
        }
        // Miss: gather fill bytes from memory truth BEFORE taking the
        // mutable borrow (raw_read8 borrows the cache immutably).
        let base = addr & !(CACHE_LINE as u32 - 1);
        let mut buf = [0u8; CACHE_LINE];
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.raw_read8(base.wrapping_add(i as u32));
        }
        let mut c = self.cache.borrow_mut();
        if c.gen != gen {
            c.reset_to(gen);
        }
        for w in 0..CACHE_WAYS {
            let idx = set * CACHE_WAYS + w;
            if c.dc[idx].valid && c.dc[idx].tag == tag {
                return idx; // unreachable single-threaded; kept honest
            }
        }
        let way = (c.dc_rr[set] as usize) % CACHE_WAYS;
        c.dc_rr[set] = c.dc_rr[set].wrapping_add(1);
        let idx = set * CACHE_WAYS + way;
        if c.dc[idx].valid && c.dc[idx].dirty {
            let vb = cache_line_base(set, c.dc[idx].tag);
            let data = c.dc[idx].data;
            spill_push(&mut c.spill, vb, data);
        }
        c.dc[idx] = CacheLine { tag, valid: true, dirty: false, data: buf };
        idx
    }

    /// I-cache twin of dc_ensure_line (read-allocate, no dirty/spill).
    fn ic_ensure_line(&self, addr: u32) -> usize {
        let (set, tag, _) = cache_line_split(addr);
        let gen = CACHE_GEN.load(Ordering::Relaxed);
        {
            let c = self.cache.borrow();
            if c.gen == gen {
                for w in 0..CACHE_WAYS {
                    let idx = set * CACHE_WAYS + w;
                    if c.ic[idx].valid && c.ic[idx].tag == tag {
                        return idx;
                    }
                }
            }
        }
        let base = addr & !(CACHE_LINE as u32 - 1);
        let mut buf = [0u8; CACHE_LINE];
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.raw_read8(base.wrapping_add(i as u32));
        }
        let mut c = self.cache.borrow_mut();
        if c.gen != gen {
            c.reset_to(gen);
        }
        for w in 0..CACHE_WAYS {
            let idx = set * CACHE_WAYS + w;
            if c.ic[idx].valid && c.ic[idx].tag == tag {
                return idx;
            }
        }
        let way = (c.ic_rr[set] as usize) % CACHE_WAYS;
        c.ic_rr[set] = c.ic_rr[set].wrapping_add(1);
        let idx = set * CACHE_WAYS + way;
        c.ic[idx] = CacheLine { tag, valid: true, dirty: false, data: buf };
        idx
    }

    /// Apply queued MMIO maintenance ops in order (see the queue notes).
    fn drain_cache_maint(&self) {
        if !CACHE_Q_PENDING.load(Ordering::Relaxed) {
            return;
        }
        for (crm, op2, val) in take_cache_maint_queue() {
            self.cache_cp15_maint(crm, op2, val);
        }
    }

    fn dc_read_byte(&self, addr: u32) -> u8 {
        self.drain_cache_maint();
        let (_, _, off) = cache_line_split(addr);
        let idx = self.dc_ensure_line(addr);
        self.cache.borrow().dc[idx].data[off]
    }

    fn dc_write_byte(&self, addr: u32, v: u8) {
        self.drain_cache_maint();
        let (_, _, off) = cache_line_split(addr);
        let idx = self.dc_ensure_line(addr);
        let mut c = self.cache.borrow_mut();
        c.dc[idx].data[off] = v;
        c.dc[idx].dirty = true;
    }

    fn ic_read_byte(&self, addr: u32) -> u8 {
        self.drain_cache_maint();
        let (_, _, off) = cache_line_split(addr);
        let idx = self.ic_ensure_line(addr);
        self.cache.borrow().ic[idx].data[off]
    }

    /// Clean (write back, keep valid) the D-line holding `addr`.
    /// Spill-based (`&self`-safe): the dirty bytes move to the spill
    /// (memory truth for every reader) and land in the Vec at the next
    /// `&mut` flush point — indistinguishable from an eager writeback.
    fn dc_clean_addr(&self, addr: u32) {
        let (set, tag, _) = cache_line_split(addr);
        let base = addr & !(CACHE_LINE as u32 - 1);
        let mut c = self.cache.borrow_mut();
        for w in 0..CACHE_WAYS {
            let idx = set * CACHE_WAYS + w;
            if c.dc[idx].valid && c.dc[idx].tag == tag && c.dc[idx].dirty {
                c.dc[idx].dirty = false;
                let data = c.dc[idx].data;
                spill_push(&mut c.spill, base, data);
                return;
            }
        }
        // No resident dirty line: clean is a no-op (an older spill entry
        // for this base, if any, already is the memory truth).
    }

    /// Invalidate the D-line holding `addr`, dropping dirty data (the
    /// silicon-true loss on invalidate-without-clean).
    /// Invalidate the resident D-line holding `addr` (dirty data lost).
    /// Spill entries are NOT touched: they are writebacks that already
    /// committed (an eviction cannot be un-written by a later
    /// invalidate, on silicon or here).
    fn dc_invalidate_addr(&self, addr: u32) {
        let (set, tag, _) = cache_line_split(addr);
        let mut c = self.cache.borrow_mut();
        for w in 0..CACHE_WAYS {
            let idx = set * CACHE_WAYS + w;
            if c.dc[idx].valid && c.dc[idx].tag == tag {
                c.dc[idx].valid = false;
                c.dc[idx].dirty = false;
            }
        }
    }

    fn dc_setway(&self, val: u32, clean: bool) {
        // CMSIS setway word: way in [31:30], set in [12:5] (core_cm7.h
        // SCB_DCISW_SET_Msk = 0x1FF<<5; our 256 sets use bits [12:5]).
        let way = ((val >> 30) & 0x3) as usize;
        let set = ((val >> 5) & (CACHE_SET_MASK)) as usize;
        let idx = set * CACHE_WAYS + way.min(CACHE_WAYS - 1);
        let base = cache_line_base(set, self.cache.borrow().dc[idx].tag);
        if clean {
            self.dc_clean_addr(base);
        }
        let mut c = self.cache.borrow_mut();
        c.dc[idx].valid = false;
        c.dc[idx].dirty = false;
    }

    /// Clean-only set-way (DCCSW): write back, keep the line valid.
    fn dc_setway_clean(&self, val: u32) {
        let way = ((val >> 30) & 0x3) as usize;
        let set = ((val >> 5) & (CACHE_SET_MASK)) as usize;
        let idx = set * CACHE_WAYS + way.min(CACHE_WAYS - 1);
        let base = cache_line_base(set, self.cache.borrow().dc[idx].tag);
        self.dc_clean_addr(base);
    }

    /// Cache maintenance by (CRm, op2) — the shared core of the cp15
    /// MCR path (thumb.rs patch) and the SCB MMIO path (scb.rs queue).
    /// Returns false for an unimplemented pair so the decoder raises
    /// UNDEFINED like silicon. Encodings GAS-probed with
    /// -mcpu=cortex-m7 (`mcr p15,0,r0,c7,cX,n`):
    ///   ICIALLU (5,0)  ICIVAC (5,1)   DCIVAC (6,1)  DCCVAC (10,1)
    ///   DCCVAU (11,1)  DCCIVAC (14,1) DCISW (6,2)   DCCISW (14,2)
    ///   DCZVA (14,3)   DCCSW (10,2)
    /// `&self` by spill design (see dc_clean_addr). Works whether or not
    /// the caches are currently active (firmware cleans before enabling);
    /// a no-op line-wise when nothing is resident.
    pub fn cache_cp15_maint(&self, crm: u32, op2: u32, val: u32) -> bool {
        match (crm, op2) {
            (5, 0) => {
                // ICIALLU: invalidate all I-cache lines
                let mut c = self.cache.borrow_mut();
                for l in c.ic.iter_mut() {
                    l.valid = false;
                }
                true
            }
            (5, 1) => {
                // ICIVAC: invalidate I-line by address
                let (set, tag, _) = cache_line_split(val);
                let mut c = self.cache.borrow_mut();
                for w in 0..CACHE_WAYS {
                    let idx = set * CACHE_WAYS + w;
                    if c.ic[idx].valid && c.ic[idx].tag == tag {
                        c.ic[idx].valid = false;
                    }
                }
                true
            }
            (6, 1) => {
                self.dc_invalidate_addr(val); // DCIVAC
                true
            }
            (10, 1) | (11, 1) => {
                // DCCVAC / DCCVAU (PoU == PoC on this single-core model)
                self.dc_clean_addr(val);
                true
            }
            (14, 1) => {
                // DCCIVAC: clean + invalidate by address
                self.dc_clean_addr(val);
                self.dc_invalidate_addr(val);
                true
            }
            (6, 2) => {
                self.dc_setway(val, false); // DCISW
                true
            }
            (10, 2) => {
                self.dc_setway_clean(val); // DCCSW
                true
            }
            (14, 2) => {
                self.dc_setway(val, true); // DCCISW
                true
            }
            (14, 3) => {
                // DCZVA: zero the D-line at val (allocated dirty)
                let idx = self.dc_ensure_line(val);
                let mut c = self.cache.borrow_mut();
                c.dc[idx].data = [0; CACHE_LINE];
                c.dc[idx].dirty = true;
                true
            }
            _ => false,
        }
    }

    /// Fast-path gate: plain flash/RAM access with the MPU off and no
    /// unaligned trap. Two relaxed atomic loads, zero global-SYS touches
    /// (no peripheral-slot borrow, no QSPI liveness probe). Everything
    /// else — periph, QSPI window, extra regions, MPU-on, UNALIGN_TRP —
    /// takes the slow path unchanged. Ranges are disjoint by construction
    /// (flash 0x08.., RAM 0x20.. vs QSPI 0x90.. / periph windows), so
    /// checking flash/RAM first cannot steal a device access.
    /// SAFETY: caller guarantees `o + size <= buf.len()` (via *_range).
    #[inline]
    unsafe fn get_le_unchecked<const N: usize>(buf: &[u8], o: usize) -> [u8; N] {
        std::array::from_fn(|i| unsafe { *buf.get_unchecked(o + i) })
    }

    #[inline]
    fn fast_plain(&self) -> bool {
        // S4: the fast path skips mpu_deny entirely, so it must also
        // stand down while a Non-secure context could trip attribution
        // (Secure context or TZ off pays one predictable branch).
        !crate::system::is_mpu_enabled()
            && !crate::system::unalign_trp()
            && !(crate::system::tz_active() && !crate::system::current_secure())
            // GTZC enforcement (gtzc.rs §5.4.2): the plain fast path
            // skips mpu_deny, so it must stand down on GTZC maps in
            // the TZ tier (Secure->NS-block and unpriv->priv rows
            // deny in Secure state too, unlike the SAU row above).
            && !crate::system::gtzc_enforcement()
    }

    /// CPU-path twin of `fast_plain`: debug watchpoints hook the CPU
    /// data paths (read8/16/32, write8/16/32, plain_loc fusions), so
    /// while any watchpoint is armed those paths must take the slow
    /// arms where the hook lives. The DMA/host bulk paths
    /// (read_range/write_range) keep plain `fast_plain`: DMA never
    /// trips core watchpoints (like silicon DWT), and host crossings
    /// suppress explicitly. One extra relaxed load, only on the
    /// already-gated fast paths.
    #[inline]
    fn fast_plain_cpu(&self) -> bool {
        self.fast_plain() && !crate::debug_fabric::watch_armed()
    }

    /// Byte offset of `[addr, addr+size)` inside flash, or None.
    /// Below-base addresses wrap huge via wrapping_sub; the checked_add
    /// then fails instead of panicking (debug) or wrapping into a bogus
    /// Some (release) — a latent bug this exact shape once had, caught by
    /// the bulk_range_parity test probing just below the base.
    #[inline]
    fn flash_range(&self, addr: u32, size: u32) -> Option<usize> {
        let off = (addr as u64).wrapping_sub(self.flash_base as u64);
        let end = off.checked_add(size as u64)?;
        if end <= self.flash.len() as u64 {
            return Some(off as usize);
        }
        // STM32F7 ITCM flash alias (see itcm_flash_alias): the same
        // backing array at [0x0020_0000, +len). Checked ahead of the
        // boot alias below (the windows cannot overlap: the boot alias
        // bound is flash.len() <= 2MB < 0x20_0000 on every F7 part).
        if let Some(o) = self.itcm_alias_range(addr, size) {
            return Some(o);
        }
        // Boot-from-user-flash alias: main flash is ALSO mapped at
        // [0, flash.len()) (SYSCFG MEM_MODE reset state on every STM32
        // family here). Firmware that writes VTOR=0 in SystemInit
        // (Flipper WB55 does, deliberately) vectors through this
        // window; without it the first exception fetch and any
        // [VTOR] load chain BusFault at address 0. Same backing array,
        // so the offset arithmetic is identical — every consumer must
        // index via flash_off/flash_range, never `addr - flash_base`.
        // Bounds are the flash array size, NOT the gap to flash_base:
        // addresses in (flash.len(), flash_base) stay unmapped.
        // TB note: region_offsets() deliberately does NOT list the
        // alias segment, so translated blocks miss-exit alias accesses
        // to the interpreter (correct, just not fast).
        // DATA accesses alias only at >= 0x10000 when alias_data_low is
        // false (H7: ITCM owns [0, 0x10000) for data — OpenMV stacks
        // live there, and aliasing data there routed the stack into
        // the flash array and zeroed return slots). On F4/WB (no ITCM)
        // data alias applies at every low address. Instruction FETCHES
        // alias at any low address (flash_range_fetch) — VTOR=0 vector
        // fetches on WB55/Flipper land at 0x38/0x3C and need the alias.
        if addr < self.alias_data_top && !self.alias_data_low {
            return None;
        }
        let end = (addr as u64).checked_add(size as u64)?;
        if end <= self.flash.len() as u64 {
            Some(addr as usize)
        } else {
            None
        }
    }

    /// Fetch-class flash range: boot alias applies at ANY low address
    /// (vector fetches at VTOR=0). See flash_range for the data rule.
    #[inline]
    fn flash_range_fetch(&self, addr: u32, size: u32) -> Option<usize> {
        let off = (addr as u64).wrapping_sub(self.flash_base as u64);
        let end = off.checked_add(size as u64)?;
        if end <= self.flash.len() as u64 {
            return Some(off as usize);
        }
        // STM32F7 ITCM flash alias execution window (see flash_range).
        if let Some(o) = self.itcm_alias_range(addr, size) {
            return Some(o);
        }
        // ITCM-mode maps (alias_data_low=false: H7, F7): RAM mapped at
        // low addresses (extra_ram ITCM) owns fetch there — the guest
        // copies fast code to ITCM and veneer-jumps to it (Betaflight
        // F722: ldr.w pc,[pc] -> 0x00000A34). Alias fetch would read
        // flash zeros instead. F4/WB (alias_data_low=true) unchanged.
        if !self.alias_data_low && addr < self.alias_data_top && self.extra_idx(addr).is_some() {
            return None;
        }
        let end = (addr as u64).checked_add(size as u64)?;
        if end <= self.flash.len() as u64 {
            Some(addr as usize)
        } else {
            None
        }
    }

    #[inline]
    fn flash_off_fetch(&self, addr: u32) -> Option<usize> {
        self.flash_range_fetch(addr, 1)
    }

    /// Offset inside the flash array for a guest address in either the
    /// main window or the boot alias (see `flash_range`).
    #[inline]
    fn flash_off(&self, addr: u32) -> Option<usize> {
        self.flash_range(addr, 1)
    }

    /// Canonical (main-window) flash address for a guest address in
    /// either window — the form the FLASH model's sector/program
    /// checks are written against.
    #[inline]
    fn flash_addr(&self, addr: u32) -> u32 {
        self.flash_base
            .wrapping_add(self.flash_off(addr).unwrap_or(0) as u32)
    }

    /// Same for main SRAM.
    #[inline]
    fn ram_range(&self, addr: u32, size: u32) -> Option<usize> {
        let off = (addr as u64).wrapping_sub(self.ram_base as u64);
        let end = off.checked_add(size as u64)?;
        if end <= self.ram.len() as u64 {
            Some(off as usize)
        } else {
            None
        }
    }

    /// True when `[addr, addr+len)` lies entirely inside ONE plain memory
    /// region (flash, main SRAM, or one extra region) and the MPU /
    /// UNALIGN_TRP gates are off — exactly the condition under which
    /// `read_range` takes its direct slice copy. Fused executors use this
    /// once per run to prove that every access in the run is side-effect
    /// free and cannot fault; they then use `read8` per element, which is
    /// the same plain path and therefore still exact (a read cannot have
    /// effects, and no access can leave the validated region).
    pub fn plain_readable(&self, addr: u32, len: u32) -> bool {
        if !self.fast_plain_cpu() || dc_active() {
            // Fused executors read raw memory through plain locations;
            // with the D-cache active that would bypass dirty lines.
            return false;
        }
        if len == 0 {
            return true;
        }
        if self.flash_range(addr, len).is_some() {
            return true;
        }
        if self.ram_range(addr, len).is_some() {
            return true;
        }
        for r in self.extra.iter() {
            let o = (addr as u64).wrapping_sub(r.base as u64);
            if o + len as u64 <= r.data.len() as u64 {
                return true;
            }
        }
        false
    }

    /// True when `[addr, addr+len)` lies in executable plain memory (flash
    /// or main SRAM). Fused executors match their shape by reading the
    /// following halfwords with `fetch16`, which touches the model for
    /// peripheral addresses (side effects!) — this one check proves the
    /// whole shape is in plain code space first, so a shape probe can
    /// never reach a device register even at a region boundary.
    #[inline]
    pub fn plain_code(&self, addr: u32, len: u32) -> bool {
        self.flash_range_fetch(addr, len).is_some() || self.ram_range(addr, len).is_some()
    }

    /// Resolve `[addr, addr+len)` to a directly indexable plain location,
    /// once per fused run. Per-element access then costs an add + a Vec
    /// index inside `loc_read8`/`loc_write8` — no region search, no
    /// peripheral/QSPI tests, no MPU check, no global borrow. That is the
    /// difference between a fused inner loop that beats the interpreter
    /// and one that only saves dispatch (DOOM's tables and framebuffer all
    /// live in extra regions, i.e. on the slow path).
    ///
    /// The returned location is only valid for `len` bytes from the range
    /// start: `fast_plain()` must hold and nothing may grow the region
    /// list in between (fused runs allocate nothing).
    #[inline]
    pub fn plain_loc(&self, addr: u32, len: u32) -> Option<PlainLoc> {
        if !self.fast_plain_cpu() || dc_active() {
            return None;
        }
        if let Some(o) = self.flash_range(addr, len) {
            return Some(PlainLoc { kind: PLAIN_FLASH, idx: 0, off: o as u32 });
        }
        if let Some(o) = self.ram_range(addr, len) {
            return Some(PlainLoc { kind: PLAIN_RAM, idx: 0, off: o as u32 });
        }
        for (i, r) in self.extra.iter().enumerate() {
            let o = (addr as u64).wrapping_sub(r.base as u64);
            if o + len as u64 <= r.data.len() as u64 {
                return Some(PlainLoc { kind: PLAIN_EXTRA, idx: i as u16, off: o as u32 });
            }
        }
        None
    }

    /// Store-capable twin: flash is excluded (guest stores there are
    /// erase/program events with their own error arms, never plain).
    #[inline]
    pub fn plain_loc_writable(&self, addr: u32, len: u32) -> Option<PlainLoc> {
        if !self.fast_plain_cpu() || dc_active() {
            return None;
        }
        if let Some(o) = self.ram_range(addr, len) {
            return Some(PlainLoc { kind: PLAIN_RAM, idx: 0, off: o as u32 });
        }
        for (i, r) in self.extra.iter().enumerate() {
            let o = (addr as u64).wrapping_sub(r.base as u64);
            if o + len as u64 <= r.data.len() as u64 {
                return Some(PlainLoc { kind: PLAIN_EXTRA, idx: i as u16, off: o as u32 });
            }
        }
        None
    }

    /// Side-effect-free halfword peek for the TB leaf-inline peek (the
    /// translator's callee fetch): plain flash/RAM/extra ranges only,
    /// no fault latching, no MPU check (a miss just yields None and the
    /// leaf declines). Never touches the model — producers use this at
    /// submit time, where a latched fault would corrupt the run.
    /// Fetch-class 32-bit read (vector-table reads): the boot flash
    /// alias applies at any low address, unlike the data read32 rule
    /// (>= 0x10000 only, so ITCM data space stays RAM).
    pub fn fetch32(&self, addr: u32) -> u32 {
        use Memory as _;
        self.fetch16(addr) as u32 | ((self.fetch16(addr.wrapping_add(2)) as u32) << 16)
    }

    pub fn peek16(&self, addr: u32) -> Option<u16> {
        if ic_active() {
            // TB leaf peeking must see what fetch sees (possibly stale
            // I-cache bytes); decline so the translator stands down.
            return None;
        }
        if let Some(o) = self.flash_range_fetch(addr, 2) {
            let o = o as usize;
            return Some(u16::from_le_bytes([self.flash[o], self.flash[o + 1]]));
        }
        if let Some(o) = self.ram_range(addr, 2) {
            let o = o as usize;
            return Some(u16::from_le_bytes([self.ram[o], self.ram[o + 1]]));
        }
        for r in self.extra.iter() {
            let o = (addr as u64).wrapping_sub(r.base as u64);
            if o + 2 <= r.data.len() as u64 {
                let o = o as usize;
                return Some(u16::from_le_bytes([r.data[o], r.data[o + 1]]));
            }
        }
        None
    }

    /// Read one byte at `loc.off + delta`. `delta` must stay below the
    /// `len` the location was resolved with (the callers clamp by their
    /// own iteration count, which the validation is sized for).
    #[inline]
    pub fn loc_read8(&self, loc: PlainLoc, delta: u32) -> u8 {
        let o = (loc.off + delta) as usize;
        match loc.kind {
            PLAIN_FLASH => self.flash[o],
            PLAIN_RAM => self.ram[o],
            _ => self.extra[loc.idx as usize].data[o],
        }
    }

    /// Store one byte at `loc.off + delta` (same bounds contract). Mirrors
    /// `write8`'s plain path exactly, including the write-sequence bump
    /// the (now removed) mirror driver used to consume.
    #[inline]
    pub fn loc_write8(&mut self, loc: PlainLoc, delta: u32, v: u8) {
        let o = (loc.off + delta) as usize;
        match loc.kind {
            PLAIN_RAM => {
                self.ram[o] = v;
                self.note_write();
            }
            PLAIN_EXTRA => {
                self.extra[loc.idx as usize].data[o] = v;
                self.note_write();
            }
            // PLAIN_FLASH is never produced by plain_loc_writable.
            _ => {}
        }
    }

    /// Map a zeroed extra region in bulk. `load()` builds regions byte by
    /// byte (quadratic for megabyte images); pre-mapping makes WAD/EXTRAM
    /// setup O(size) with a fast fill. Matches the JS driver, which zeroes
    /// every extra_ram region at map time.
    pub fn map_extra(&mut self, base: u32, size: usize) {
        self.extra.push(MemRegion { base, data: vec![0; size] });
        // New region: the region table changed (data buffers of existing
        // regions don't move on an outer-Vec push, but translators key on
        // the table too — bump unconditionally, setup-time only).
        self.layout_version = self.layout_version.wrapping_add(1);
    }

    /// Bulk read fast path for driver crossings (mem_read): single bounds
    /// check + slice copy when `fast_plain()` holds and the whole range
    /// sits in one plain region (flash / SRAM / one extra region).
    /// Returns false otherwise — the caller then takes the exact per-byte
    /// slow path, which owns all model side effects, MPU faults, QSPI
    /// routing, and bad-address latches. No observable difference: the
    /// plain paths have no side effects, and anything else never reaches
    /// here (ranges are disjoint by construction; MPU-on and UNALIGN_TRP
    /// are gated out by fast_plain).
    /// DMA/debug bulk read: true memory truth (backing Vec overlaid with
    /// pending D-cache writebacks), NEVER D-cache contents — DMA does not
    /// snoop, which is exactly the coherency failure this model exposes.
    /// (CPU-side fused executors must not use this when caches are active;
    /// plain_loc/plain_readable decline instead. The fused memcpy bulk
    /// arm checks caches_active() via the thumb.rs patch hunk.)
    pub fn read_range(&self, addr: u32, out: &mut [u8]) -> bool {
        if dc_active() {
            // Guest maintenance issued since the last access must land
            // (as spill/writebacks) before DMA observes memory truth.
            self.drain_cache_maint();
        }
        if !self.read_range_inner(addr, out) {
            return false;
        }
        if dc_active() {
            let c = self.cache.borrow();
            if !c.spill.is_empty() {
                for (base, data) in &c.spill {
                    let lo = addr.max(*base);
                    let hi = addr
                        .wrapping_add(out.len() as u32)
                        .min(base.wrapping_add(CACHE_LINE as u32));
                    if lo < hi {
                        let n = (hi - lo) as usize;
                        out[(lo - addr) as usize..(lo - addr) as usize + n]
                            .copy_from_slice(&data[(lo - base) as usize..(lo - base) as usize + n]);
                    }
                }
            }
        }
        true
    }

    fn read_range_inner(&self, addr: u32, out: &mut [u8]) -> bool {
        if out.is_empty() {
            return true;
        }
        if !self.fast_plain() {
            return false;
        }
        let len = out.len();
        if let Some(o) = self.flash_range(addr, len as u32) {
            out.copy_from_slice(&self.flash[o..o + len]);
            return true;
        }
        if let Some(o) = self.ram_range(addr, len as u32) {
            out.copy_from_slice(&self.ram[o..o + len]);
            return true;
        }
        // Extra regions: the whole range must sit in ONE region.
        for r in self.extra.iter() {
            let o = (addr as u64).wrapping_sub(r.base as u64);
            if o + len as u64 <= r.data.len() as u64 {
                out.copy_from_slice(&r.data[o as usize..o as usize + len]);
                return true;
            }
        }
        // OTP window: a whole-range read inside it is erased-0xFF (same
        // contents contract as the per-byte read8 arm).
        if let Some(end) = otp_range_lo(addr) {
            if (addr as u64) + len as u64 <= end as u64 {
                out.fill(0xFF);
                return true;
            }
        }
        // WB0 ROM window: same erased-fill contract, whole-range only —
        // with the programmed OTP bytes overlaid where the range
        // overlaps the OTP store (is_wb0_rom carries the WB0-base gate).
        if self.is_wb0_rom(addr) && (addr as u64) + len as u64 <= 0x1004_0000 {
            out.fill(0xFF);
            let lo = addr.max(WB0_OTP_BASE);
            let hi = (addr as u64 + len as u64).min((WB0_OTP_BASE as u64) + WB0_OTP_SIZE as u64);
            if (lo as u64) < hi {
                let n = (hi - lo as u64) as usize;
                let o = (lo - WB0_OTP_BASE) as usize;
                out[(lo - addr) as usize..(lo - addr) as usize + n]
                    .copy_from_slice(&self.wb0_otp[o..o + n]);
            }
            return true;
        }
        false
    }

    /// Bulk write fast path for driver crossings (mem_write): RAM and extra
    /// regions only. Flash keeps its protection + program-error arms (slow
    /// path: flash writes are erase/program events, never hot), and
    /// periph/QSPI/MPU/unmapped keep the exact per-byte path. Same
    /// no-observable-difference contract as read_range.
    pub fn write_range(&mut self, addr: u32, data: &[u8]) -> bool {
        if dc_active() {
            // DMA/debug write to true memory: pending D writebacks land
            // first (they are older), then the bulk copy. D-cache lines
            // are NOT touched (no snoop): a CPU-resident line keeps its
            // (possibly stale) bytes until guest maintenance runs.
            self.drain_cache_maint();
            self.flush_spill();
        }
        if data.is_empty() {
            return true;
        }
        if !self.fast_plain() {
            return false;
        }
        let len = data.len();
        if let Some(o) = self.ram_range(addr, len as u32) {
            self.ram[o..o + len].copy_from_slice(data);
            self.note_write();
            return true;
        }
        for r in self.extra.iter_mut() {
            let o = (addr as u64).wrapping_sub(r.base as u64);
            if o + len as u64 <= r.data.len() as u64 {
                r.data[o as usize..o as usize + len].copy_from_slice(data);
                self.note_write();
                return true;
            }
        }
        false
    }

    /// Apply a sector/mass erase fill (all bytes 0xFF), clamped to mapped
    /// flash. Called by the JS flash driver after `take_flash_erase`, then
    /// completed with `flash_erase_applied` — the only runtime path that
    /// sets flash bits besides programming (see `write8`).
    pub fn fill_flash_erase(&mut self, start: u32, len: u32) {
        self.note_write();
        let end = start.saturating_add(len);
        let mut a = start;
        while a < end {
            if let Some(o) = self.flash_off(a) {
                self.flash[o] = 0xFF;
            }
            a = a.wrapping_add(1);
        }
    }

    /// Apply one programmed word with NOR semantics (bits only 1->0),
    /// clamped to mapped flash. Called by the JS flash driver after
    /// `take_flash_program` (WB0 FLASH_CTRL WRITE/BURSTWRITE/OTPWRITE),
    /// then completed with `flash_erase_applied`. Addresses outside the
    /// mapped flash array drop silently — except the WB0 OTP window,
    /// which applies to the `wb0_otp` backing store (whole words
    /// only; a straddling word drops like the flash arm, and there is
    /// no erase path for OTP).
    pub fn flash_program_word(&mut self, addr: u32, word: u32) {
        self.note_write();
        if let Some(o) = self.flash_off(addr) {
            if o + 4 <= self.flash.len() {
                let cur = u32::from_le_bytes([
                    self.flash[o], self.flash[o + 1], self.flash[o + 2], self.flash[o + 3],
                ]);
                self.flash[o..o + 4].copy_from_slice(&(cur & word).to_le_bytes());
            }
        } else if let Some(o) = self.wb0_otp_off(addr) {
            if o + 4 <= self.wb0_otp.len() {
                let cur = u32::from_le_bytes([
                    self.wb0_otp[o], self.wb0_otp[o + 1], self.wb0_otp[o + 2], self.wb0_otp[o + 3],
                ]);
                self.wb0_otp[o..o + 4].copy_from_slice(&(cur & word).to_le_bytes());
            }
        }
    }

    /// Load `data` at `base`, writing through flash protection. Bytes landing
    /// in flash or RAM go there; bytes landing anywhere else create (or
    /// extend) an extra region, so ELF segments / WAD images just work.
    pub fn load(&mut self, data: &[u8], base: u32) {
        if dc_active() || ic_active() {
            // A fresh image invalidates everything (setup-time operation;
            // pending writebacks are dropped with the old image).
            let gen = CACHE_GEN.load(Ordering::Relaxed);
            self.cache.borrow_mut().reset_to(gen);
            let _ = take_cache_maint_queue();
        }
        for (i, &b) in data.iter().enumerate() {
            let a = base.wrapping_add(i as u32);
            if let Some(o) = self.flash_off(a) {
                self.flash[o] = b;
            } else if self.in_ram(a) {
                self.ram[(a - self.ram_base) as usize] = b;
            } else if let Some(idx) = self.extra_idx(a) {
                // Driver-mapped RAM wins even inside a peripheral-
                // numbered range (N6 AXI SRAM in the FSMC window);
                // uncovered MMIO below still drops the byte.
                let r = &mut self.extra[idx];
                r.data[(a - r.base) as usize] = b;
            } else if is_periph(a) {
                // never load firmware into MMIO
            } else {
                // extend backwards into a touching region, else create one
                let mut done = false;
                for r in self.extra.iter_mut() {
                    if a.wrapping_add(1) == r.base {
                        r.base = a;
                        r.data.insert(0, b);
                        // Buffer moved (insert reallocates): bump layout.
                        self.layout_version = self.layout_version.wrapping_add(1);
                        done = true;
                        break;
                    }
                    if a == r.base.wrapping_add(r.data.len() as u32) {
                        r.data.push(b);
                        // Buffer may have moved (push reallocates): bump.
                        self.layout_version = self.layout_version.wrapping_add(1);
                        done = true;
                        break;
                    }
                }
                if !done {
                    self.extra.push(MemRegion { base: a, data: vec![b] });
                    self.layout_version = self.layout_version.wrapping_add(1);
                }
            }
        }
        // Image loads rewrite guest memory wholesale (boot/setup time):
        // one bump covers the whole call.
        self.note_write();
    }

    fn read_ram_byte(&self, addr: u32) -> u8 {
        if dc_active() && self.in_ram(addr) {
            // DMA source read: memory truth incl. pending writebacks.
            return self.raw_read8(addr);
        }
        if self.in_ram(addr) {
            self.ram[(addr - self.ram_base) as usize]
        } else if let Some(idx) = self.extra_idx(addr) {
            self.extra[idx].data[(addr - self.extra[idx].base) as usize]
        } else if let Some(o) = self.wb0_otp_off(addr) {
            // WB0 OTP backing store (the DMA bus-master view mirrors the
            // CPU read8/read_range overlay, same flash-base gate via
            // wb0_otp_off): a DMA source in the OTP window reads the
            // programmed bytes, erased 0xFF — not the RAM-view 0 below.
            self.wb0_otp[o]
        } else if let Some(o) = self.flash_range(addr, 1) {
            // Internal-flash DMA sources (Cube DMA_FLASHToRAM shape):
            // the bus-master view mirrors CPU data reads — flash_range
            // carries the boot alias + F7 ITCM alias. Pre-fix these
            // read 0 through the RAM-only view while TC still fired.
            self.flash[o]
        } else {
            0
        }
    }

    fn write_ram_byte(&mut self, addr: u32, v: u8) {
        if self.in_ram(addr) {
            self.ram[(addr - self.ram_base) as usize] = v;
            self.note_write();
        } else if let Some(idx) = self.extra_idx(addr) {
            let r = &mut self.extra[idx];
            r.data[(addr - r.base) as usize] = v;
            self.note_write();
        }
        // Flash/unmapped destinations are skipped (matches the JS driver,
        // whose mem_write there throws and is ignored before completion).
    }

    /// Synchronously complete staged memory-to-memory DMA transfers.
    /// Real mem-to-mem DMA runs at bus rate while the guest continues, but
    /// polling firmware (edge_test, periph_test) checks NDTR/dst/flags on
    /// the very next instructions — only an inline move satisfies that, the
    /// way the pre-latch model behaved. Peripheral transfers stay staged:
    /// their data path lives in the JS driver.
    pub(super) fn service_sync_dma(&mut self) {
        if dc_active() {
            // Land pending writebacks before raw DMA moves so a deferred
            // flush can never clobber DMA-written bytes afterwards.
            self.flush_spill();
        }
        // MDMA linked-list descriptor fetches queued by the MDMA
        // ISR-read latch (a peripheral cannot read guest RAM): read the
        // 36-byte descriptor through the DMA bulk view (bus-master
        // truth, spill-overlayed like every DMA read) and let the model
        // load channel registers + stage the next block — the loop
        // below copies it when it is a MemCopy; peripheral blocks stay
        // queued for the JS driver. A declined read latches TEIF/TELD.
        if crate::system::mdma_link_pending() {
            crate::sys().drain_mdma_link_fetches_with(|addr, buf| self.read_range(addr, buf));
        }
        // GPDMA linked-list descriptor fetches (peripherals/gpdma.rs):
        // same bus-master read_range contract as the MDMA fetch above;
        // the apply loads channel registers and stages the next block
        // (included in the budget snapshot below when it is a MemCopy).
        if crate::system::gpdma_link_pending() {
            crate::sys().drain_gpdma_link_fetches_with(|addr, buf| self.read_range(addr, buf));
        }
        // AE3 mailbox-USB staged jobs (peripherals/alif_usb.rs): the
        // drain reads/writes guest RAM through the per-byte RAM view
        // (read_ram_byte/write_ram_byte, no fast_plain gate — the AE3
        // guest runs with its MPU enabled for cache regions, under
        // which read_range declines). Descriptors/ring/buffers live
        // in the 0x08000000 SRAM window the probes map as extra RAM.
        // CPU1 ONLY: on dual-core AE3 maps CPU2 (HE) runs on a
        // private-memory clone — draining there would consume the
        // job into the clone's RAM (proven live: count reg advanced
        // but ring/setup writes landed in the HE clone while HP
        // popped zeros). The job stays queued until HP steps.
        if crate::system::alif_usb_job_pending() && crate::system::current_core() == 0 {
            crate::sys().drain_alif_usb_jobs(self);
        }
        // STM32 DWC2 host-DMA staged jobs (peripherals/usb.rs): IN
        // completions write harness bytes to guest RAM at HDMA; OUT
        // arms pre-stage HDMA bytes. Same CPU1-only rule as the AE3
        // drain above (a CPU2 private-memory clone would swallow the
        // move); the job stays queued until CPU1 steps.
        if crate::system::usb_host_dma_pending() && crate::system::current_core() == 0 {
            crate::sys().drain_usb_host_dma_jobs(self);
        }
        // Alif CSI frame fills (peripherals/alif_csi.rs): CR start writes
        // stage one fill job each; drain before the pended IRQ345 is
        // taken so CAM_IRQHandler releases a buffer whose bytes are
        // already in guest RAM (silicon order). CPU1 only, like the
        // mailbox-USB drain above (HE runs on a private-memory clone).
        if crate::system::csi_job_pending() && crate::system::current_core() == 0 {
            crate::system::drain_csi_frame_jobs(self);
        }
        // Snapshot budget: only transfers queued at entry drain here.
        // A CIRC completion re-stages its next copy inside
        // mark_dma_completed (dma.rs flip) — draining that inline
        // would loop forever inside one guest store (silicon loops
        // at bus rate, but the guest must run to observe TCIF / clear
        // EN). The requeued copy waits for the next peripheral store
        // (this drain) or the JS driver's next wProcessDma pass,
        // matching the MDMA block-repeat cadence.
        let budget = crate::sys().pending_dma_count();
        for _ in 0..budget {
            let t = match crate::sys().take_memcopy_dma_transfer() {
                Some(t) => t,
                None => break,
            };
            // DMA-master GTZC judge (§dmaattr): with enforcement on,
            // both sides are judged with the stage-time snapshot attrs
            // (never the drain-time CPU ctx). Denied/silent read ->
            // zeros; denied/silent write -> dropped; the transfer
            // still completes (RM0438 Table 12 fn1). Gate is
            // `gtzc_enforcement()` — zero cost when TZ/GTZC is off.
            let (rd_ok, wr_ok) = if crate::system::gtzc_enforcement() && t.size > 0 {
                let rd = crate::sys().p.gtzc_judge_dma_side(
                    t.src, t.size as u32, false, t.src_secure, t.privileged);
                let wr = crate::sys().p.gtzc_judge_dma_side(
                    t.dst, t.size as u32, true, t.dst_secure, t.privileged);
                (rd == 0, wr == 0)
            } else {
                (true, true)
            };
            // memmove semantics via a temp buffer (src/dst may overlap).
            // MDMA increment offsets (mdma2): an explicitly programmed
            // SINC+SINCOS config gathers per-element at the signed
            // stride instead of the flat stream (truncated to `size`
            // bytes); the GTZC judge above keeps its contiguous-range
            // approximation (inert on MDMA's geom-0 maps).
            let mut buf = Vec::with_capacity(t.size);
            if t.src_burst > 0 {
                // GPDMA burst/block addressing (fixed-side and/or
                // 2D): gather per programmed-burst segment, judged
                // per segment (the legacy range judge above stays
                // for the contiguous/stride paths).
                for (addr, len) in crate::peripherals::gpdma::Gpdma::desc_segments(
                        t.src, t.size as u32, t.src_burst, t.block_src,
                        t.nblocks, t.sinc, t.sao, t.brsao) {
                    let ok = !crate::system::gtzc_enforcement()
                        || crate::sys().p.gtzc_judge_dma_side(
                            addr, len, false, t.src_secure, t.privileged) == 0;
                    for i in 0..len {
                        buf.push(if ok {
                            self.read_ram_byte(addr.wrapping_add(i))
                        } else { 0 });
                    }
                }
            } else if t.strided_flags & 1 != 0 {
                let ew = t.p_size.max(1);
                let n_elems = t.size.div_ceil(ew);
                for e in 0..n_elems {
                    let base = t.src.wrapping_add((t.src_stride * e as i32) as u32);
                    for i in 0..ew {
                        buf.push(if rd_ok {
                            self.read_ram_byte(base.wrapping_add(i as u32))
                        } else {
                            0
                        });
                    }
                }
                buf.truncate(t.size);
            } else {
                for i in 0..t.size {
                    buf.push(if rd_ok {
                        self.read_ram_byte(t.src.wrapping_add(i as u32))
                    } else {
                        0
                    });
                }
            }
            if t.exch_mode & 1 != 0 {
                // GPDMA SBX (pre-PAM, mdma.rs sbx_block): swap the
                // middle bytes of each 4-byte source element.
                buf = crate::peripherals::mdma::sbx_block(&buf, t.p_size.max(1));
            }
            if t.pack_mode > 0 {
                // MDMA packet packing (mdma.rs pack_block): p_size is
                // SSIZE here, d_size the destination element width.
                buf = crate::peripherals::mdma::pack_block(
                    &buf, t.p_size.max(1), t.d_size.max(1), t.pack_mode,
                );
            }
            if t.endian_mask != 0 {
                // MDMA endianness exchange per destination element.
                buf = crate::peripherals::mdma::endian_block(
                    &buf, t.endian_width.max(1) as usize, t.endian_mask,
                );
            }
            if t.exch_mode & 0xE != 0 {
                // GPDMA DBX/DHX/DWX (post-PAM): the same byte-position
                // XOR permute as the MDMA endian exchange, per
                // destination element (width gates fall out of the
                // permute guards: DBX needs dst > byte, DHX dst >=
                // word, DWX dst = double).
                let dst_elem = if t.pack_mode > 0 { t.d_size.max(1) } else { t.p_size.max(1) };
                let mask = ((t.exch_mode >> 1) & 1)
                    | (((t.exch_mode >> 2) & 1) << 1)
                    | (((t.exch_mode >> 3) & 1) << 2);
                buf = crate::peripherals::mdma::endian_block(&buf, dst_elem, mask);
            }
            if t.src_burst > 0 {
                // GPDMA descriptor scatter: per-burst segments over
                // the packed stream, judged per segment.
                let dst_elem = if t.pack_mode > 0 { t.d_size.max(1) } else { t.p_size.max(1) };
                let block_dst = crate::peripherals::mdma::pack_dst_len(
                    t.block_src as usize, t.p_size.max(1), dst_elem, t.pack_mode) as u32;
                let mut cur = 0usize;
                for (addr, len) in crate::peripherals::gpdma::Gpdma::desc_segments(
                        t.dst, buf.len() as u32, t.dst_burst, block_dst,
                        t.nblocks, t.dinc, t.dao, t.brdao) {
                    let ok = !crate::system::gtzc_enforcement()
                        || crate::sys().p.gtzc_judge_dma_side(
                            addr, len, true, t.dst_secure, t.privileged) == 0;
                    if ok {
                        for i in 0..len as usize {
                            if cur + i < buf.len() {
                                self.write_ram_byte(addr.wrapping_add(i as u32), buf[cur + i]);
                            }
                        }
                    }
                    cur += len as usize;
                }
            } else if wr_ok {
                if t.strided_flags & 2 != 0 {
                    let dw = if t.pack_mode > 0 { t.d_size.max(1) } else { t.p_size.max(1) };
                    for (j, chunk) in buf.chunks(dw).enumerate() {
                        let base = t.dst.wrapping_add((t.dst_stride * j as i32) as u32);
                        for (i, b) in chunk.iter().enumerate() {
                            self.write_ram_byte(base.wrapping_add(i as u32), *b);
                        }
                    }
                } else {
                    for (i, b) in buf.iter().enumerate() {
                        self.write_ram_byte(t.dst.wrapping_add(i as u32), *b);
                    }
                }
            }
            crate::sys().mark_dma_completed(t.stream_idx, true);
        }
        // Classic-DMA peripheral reads from I2C DR (Crazyflie cf2 RX
        // ownership): with CR2.DMAEN live the DMA engine consumes each
        // RXNE beat in hardware before the CPU EV ISR can steal it via
        // ReceiveData. The JS step-end drain is far too late for that
        // arbitration (guest ISR runs first; DR shifts/freezes; the
        // late scatter lands in a reused stack frame), so the memory
        // owner drains READY I2C reads here, at the peripheral-store
        // boundary that raised DMAEN — request-time bytes, scattered
        // before the guest can complete/reuse the buffer. Readiness
        // is slot-typed (`i2c_rx_dma_ready`): tap-stretched I2C and
        // every other peripheral read (SPI/UART/ADC/DCMI/SDIO) stay
        // with the JS driver untouched. Entry-budget bound so a CIRC
        // re-stage inside mark_dma_completed cannot spin here.
        let i2c_budget = crate::sys().pending_dma_count();
        for _ in 0..i2c_budget {
            let mut found = None;
            for idx in 0..crate::sys().pending_dma_count() {
                if let Some(t) = crate::sys().peek_pending_dma_transfer(idx) {
                    if t.direction == crate::system::DmaDir::Read
                        && t.peripheral
                        && (t.dma_name == "DMA1" || t.dma_name == "DMA2")
                        && t.pack_mode == 0 && t.src_burst == 0
                        && t.src_stride == 0 && t.dst_stride == 0
                        && crate::sys().p.i2c_rx_dma_ready(t.peri_addr)
                    {
                        found = Some(idx);
                        break;
                    }
                }
            }
            let Some(idx) = found else { break };
            let t = match crate::sys().take_pending_dma_transfer(idx) {
                Some(t) => t,
                None => break,
            };
            // GTZC master judge, same snapshot contract as the JS
            // drain / MemCopy arm above (inert when enforcement off).
            let (rd_ok, wr_ok) = if crate::system::gtzc_enforcement() && t.size > 0 {
                let rd = crate::sys().p.gtzc_judge_dma_side(
                    t.src, t.size as u32, false, t.src_secure, t.privileged);
                let wr = crate::sys().p.gtzc_judge_dma_side(
                    t.dst, t.size as u32, true, t.dst_secure, t.privileged);
                (rd == 0, wr == 0)
            } else {
                (true, true)
            };
            // Beats at request time: PSIZE chunks at the DR seat
            // (PINC walk else repeat), exactly dma_periph_read_inner's
            // walk (lib.rs). Denied read side lands zeros without
            // consuming the peripheral (JS mirror law).
            let mut buf = vec![0u8; t.size];
            if rd_ok {
                let psize = t.p_size.max(1);
                let mut off = 0usize;
                crate::system::set_dma_read_active(true);
                while off < t.size {
                    let chunk = psize.min(t.size - off);
                    let ra = if t.pinc { t.peri_addr.wrapping_add(off as u32) } else { t.peri_addr };
                    let val = crate::sys().p.read(&*crate::sys(), ra, chunk as u8);
                    for k in 0..chunk {
                        buf[off + k] = (val >> (k * 8)) as u8;
                    }
                    off += chunk;
                }
                crate::system::set_dma_read_active(false);
            }
            if wr_ok {
                for (i, b) in buf.iter().enumerate() {
                    self.write_ram_byte(t.dst.wrapping_add(i as u32), *b);
                }
            }
            crate::sys().mark_dma_completed(t.stream_idx, true);
        }
        // SDIO TX FIFO writes (PX4 mkfatfs wire phase, §285 residuals):
        // a plain Write-direction transfer to an SDIO FIFO port drains
        // HERE when its wire window elapses — bytes RAM->FIFO beats at
        // request-address time, TC pends in mark_dma_completed, and
        // the instance's DATAEND poll latches at the same instruction
        // boundary (silicon order TC -> DATAEND). Before this arm the
        // JS step-end drain delivered both pends at the host chunk
        // boundary, landing them in the guest's SysTick restore window
        // (FMUv3 INVSTATE @46.4M / FMUv6C INVPC @353.2M). Readiness is
        // slot-typed (`sdio_tx_dma_due`: FIFO seat + active write +
        // window elapsed + not timed out); RX transfers and
        // descriptor/packed shapes stay with the JS drain (JS gate
        // holds state-0 windows so it cannot TC early; state>=1 is
        // its fallback for TB / deliver-off slices). Entry-budget
        // bound like the I2C arm (CIRC re-stage cannot spin here).
        if crate::system::instruction_count() >= crate::system::sdio_dma_next_due() {
            crate::sys().release_deferred_sdio_dma();
            let sdio_budget = crate::sys().pending_dma_count();
            for _ in 0..sdio_budget {
                let mut found = None;
                for idx in 0..crate::sys().pending_dma_count() {
                    if let Some(t) = crate::sys().peek_pending_dma_transfer(idx) {
                        if t.direction == crate::system::DmaDir::Write
                            && t.peripheral
                            && t.pack_mode == 0 && t.src_burst == 0
                            && t.src_stride == 0 && t.dst_stride == 0
                            && t.strided_flags == 0 && t.endian_mask == 0
                            && t.exch_mode == 0
                            && crate::sys().p.sdio_tx_dma_due(t.peri_addr)
                        {
                            found = Some(idx);
                            break;
                        }
                    }
                }
                let Some(idx) = found else { break };
                let t = match crate::sys().take_pending_dma_transfer(idx) {
                    Some(t) => t,
                    None => break,
                };
                // GTZC master judge, same snapshot contract as the JS
                // drain (inert when enforcement off).
                let (rd_ok, wr_ok) = if crate::system::gtzc_enforcement() && t.size > 0 {
                    let rd = crate::sys().p.gtzc_judge_dma_side(
                        t.src, t.size as u32, false, t.src_secure, t.privileged);
                    let wr = crate::sys().p.gtzc_judge_dma_side(
                        t.dst, t.size as u32, true, t.dst_secure, t.privileged);
                    (rd == 0, wr == 0)
                } else {
                    (true, true)
                };
                // Gather source RAM (denied read side lands zeros
                // without consuming the FIFO, JS mirror law).
                let mut buf = vec![0u8; t.size];
                if rd_ok {
                    for i in 0..t.size {
                        buf[i] = self.read_ram_byte(t.src.wrapping_add(i as u32));
                    }
                }
                // FIFO beats at PSIZE (PINC=0 repeats the FIFO port —
                // the dma_periph_write walk; silicon pushes one word
                // per SD clock beat into the TX FIFO staging).
                if wr_ok {
                    let beat = t.p_size.max(1);
                    crate::system::set_dma_write_active(true);
                    let mut off = 0usize;
                    while off < buf.len() {
                        let chunk = beat.min(buf.len() - off);
                        let mut val = 0u32;
                        for k in 0..chunk {
                            val |= (buf[off + k] as u32) << (k * 8);
                        }
                        let ra = if t.pinc {
                            t.peri_addr.wrapping_add(off as u32)
                        } else {
                            t.peri_addr
                        };
                        crate::sys().p.write(&*crate::sys(), ra, chunk as u8, val);
                        off += chunk;
                    }
                    crate::system::set_dma_write_active(false);
                }
                // TC first (pend + SDIO gate note), then DATAEND at
                // the same boundary via the instance poll.
                crate::sys().mark_dma_completed(t.stream_idx, true);
                crate::sys().p.sdio_poll_data_done_at(t.peri_addr);
            }
            // A transfer JS/TB already drained may have released the
            // gate (dma_tc_done) with DATAEND still owed: poll any due
            // instance so the latch lands in-step too. poll_data_done
            // itself re-checks window/gate/timeout, so this is a no-op
            // for instances still waiting on a restricted shape.
            {
                let sys = crate::sys();
                let mut ports: Vec<u32> = Vec::new();
                for slot in &sys.p.peripherals {
                    if let Ok(mut b) = slot.peripheral.try_borrow_mut() {
                        if let Some(u) = b.as_any_mut().downcast_mut::<crate::peripherals::sdio::Sdio>() {
                            if u.tx_dma_ready_state() == 1 {
                                ports.push(u.fifo_port());
                            }
                        }
                    }
                }
                for port in ports {
                    sys.p.sdio_poll_data_done_at(port);
                }
            }
            crate::system::set_sdio_dma_next_due(crate::sys().p.sdio_next_tx_due_at());
        }
    }
}

/// `AlifUsbMem` over the core's FlatMemory (staged AE3 USB jobs,
/// peripherals/alif_usb.rs): desc reads/copies and ring appends ride
/// the per-byte RAM view (main RAM + extra regions; flash/unmapped
/// reads 0 / drops the write, matching the memcopy drain's
/// bus-master semantics). No fast_plain gate — the AE3 guest runs
/// with its MPU enabled, under which read_range declines.
impl crate::peripherals::alif_csi::CsiMem for FlatMemory {
    fn write(&mut self, addr: u32, data: &[u8]) -> bool {
        for (i, b) in data.iter().enumerate() {
            self.write_ram_byte(addr.wrapping_add(i as u32), *b);
        }
        true
    }
}

/// `UsbHostMem` over the core's FlatMemory (staged STM32 DWC2 host-DMA
/// jobs, peripherals/usb.rs): same per-byte RAM view as the AE3 drain
/// below (main RAM + extra regions; flash/unmapped reads 0 / drops).
impl crate::peripherals::usb::UsbHostMem for FlatMemory {
    fn read(&mut self, addr: u32, buf: &mut [u8]) -> bool {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.read_ram_byte(addr.wrapping_add(i as u32));
        }
        true
    }
    fn write(&mut self, addr: u32, data: &[u8]) -> bool {
        for (i, b) in data.iter().enumerate() {
            self.write_ram_byte(addr.wrapping_add(i as u32), *b);
        }
        true
    }
}

impl crate::peripherals::alif_usb::AlifUsbMem for FlatMemory {
    fn read(&mut self, addr: u32, buf: &mut [u8]) -> bool {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.read_ram_byte(addr.wrapping_add(i as u32));
        }
        true
    }
    fn write(&mut self, addr: u32, data: &[u8]) -> bool {
        for (i, b) in data.iter().enumerate() {
            self.write_ram_byte(addr.wrapping_add(i as u32), *b);
        }
        true
    }
}

impl FlatMemory {
    /// Fetch one byte without any MPU check (execute permission belongs to
    /// the loop-top XN check). Unmapped bytes pend an execute-class bus
    /// fault (first-wins keeps the lowest faulting address).
    fn fetch_byte(&self, addr: u32) -> Option<u8> {        if let Some(o) = self.flash_off_fetch(addr) {
            Some(self.flash[o])
        } else if self.in_ram(addr) {
            Some(self.ram[(addr - self.ram_base) as usize])
        } else if let Some(idx) = self.extra_idx(addr) {
            let r = &self.extra[idx];
            Some(r.data[(addr - r.base) as usize])
        } else {
            self.bad.set(Some(addr));
            crate::system::pend_bus_fault(addr, true);
            None
        }
    }

    /// True for mapped normal memory (flash/RAM/extra). Periph accesses
    /// return earlier; anything else falls to the bus-fault bad-arms.
    #[inline]
    fn mapped(&self, addr: u32) -> bool {
        is_qspi_mmap(addr) || is_octospi_mmap(addr) || is_periph(addr) || is_otp(addr) || self.is_wb0_rom(addr) || self.in_flash(addr) || self.in_ram(addr) || self.extra_idx(addr).is_some()
    }

    /// CCR.UNALIGN_TRP gate for multi-byte normal-memory accesses. Skipped
    /// when unmapped (the bus-fault arms own those) and on the periph path
    /// (Device-memory unaligned stays lenient). Unaligned *Device* access
    /// faults regardless of the trap (the one observable MPU type rule).
    /// Like the MPU data path the faulting access completes dropped and
    /// raises before the next fetch (flags exact, PC deferred by one).
    #[inline]
    fn unaligned_deny(&self, addr: u32, size: u32) -> bool {
        if !self.mapped(addr) {
            return false;
        }
        if size <= 1 || (addr & (size - 1)) == 0 {
            return false;
        }
        if crate::system::unalign_trp() || crate::sys().p.mpu_is_device(addr) {
            crate::system::pend_align_fault(addr);
            true
        } else {
            false
        }
    }

    /// MPU gate for one CPU access (size bytes at addr). Returns true when
    /// denied (violation latched for the run loop; caller returns dummy /
    /// drops the access). Fast path is a single predictable-false branch
    /// when the MPU is off; unmapped addresses never reach here (callers
    /// check mapped-ness first and keep the legacy bad-address behavior).
    #[inline]
    fn mpu_deny(&self, addr: u32, size: u32, write: bool) -> bool {
        // S4 attribution (rsemu sec_data, MIT): a Non-secure DATA access
        // to Secure memory is an AUVIOL SecureFault, whatever the MPU
        // says. Checked per byte (cross-granule accesses need both ends
        // NS). Secure-presented accesses never fault here.
        // S5c fixes (S6 oracle candidates A+B):
        //  - arch-exempt addresses (SCS E000E000.., its NS alias, the
        //    debug blocks — DDI0553 SecurityCheck exemptions) decode to
        //    BANKED registers whose NS views are legitimate: never
        //    AUVIOL. `security_attribution` reports them ns=false,
        //    which is exactly the false positive that denied NS guest
        //    writes to its banked MPU registers (ED94/ED98/...).
        //  - NSC counts as Secure for DATA (rsemu sec_data faults):
        //    callable only for fetch, which never reaches this gate
        //    (fetch16/loop-top own execution attribution).
        if crate::system::tz_active() && !crate::system::current_secure() {
            for i in 0..size {
                let a = addr.wrapping_add(i);
                if crate::peripherals::mpu::arch_exempt(a) {
                    continue;
                }
                if let Some(attr) = crate::sys().p.tz_attribution(a) {
                    if !attr.ns {
                        crate::system::pend_secure_fault((1 << 3) | (1 << 6), Some(addr));
                        return true;
                    }
                }
            }
        }
        if crate::system::is_mpu_enabled() {
            if crate::sys().p.mpu_check(addr, size, write, false).is_some() {
                crate::system::pend_mpu_fault(addr, false);
                return true;
            }
        }
        // GTZC fabric gate (RM0456 §5.4.2, gtzc.rs): SAU passed above
        // and the MPU passed — the transaction reaches the fabric,
        // where MPCBB/TZSC decide. Illegal (security mismatch, data):
        // swallow with TZIC flag, no fault. Silent (unprivileged ->
        // privileged data): swallow silently. Fetch verdicts never
        // reach this data gate (loop-top owns fetch); a Fault here
        // would be a register-window fetch shape — treat as bus
        // error on the data channel for completeness.
        if crate::system::gtzc_enforcement() {
            use crate::peripherals::gtzc::GtzcVerdict;
            match crate::sys().p.gtzc_judge(addr, size, write, false) {
                GtzcVerdict::Pass => {}
                GtzcVerdict::Silent => return true,
                GtzcVerdict::Illegal(inst, reg, bit) => {
                    crate::sys().p.gtzc_raise(inst, reg, bit);
                    return true;
                }
                GtzcVerdict::Fault { flag } => {
                    if let Some((inst, reg, bit)) = flag {
                        crate::sys().p.gtzc_raise(inst, reg, bit);
                    }
                    crate::system::pend_bus_fault(addr, false);
                    return true;
                }
            }
        }
        false
    }

    /// S5c candidate B (S6 oracle): attribution precedes address
    /// decode (DDI0553 SecurityCheck) — an NS data access to an
    /// unmapped but Secure-attributed address is AUVIOL, not a
    /// BusFault. Returns true when the SecureFault was latched (the
    /// caller must not also pend the bus fault). Arch-exempt and
    /// NS-attributed unmapped accesses keep the BusFault arm.
    #[inline]
    fn tz_unmapped_secure_deny(&self, addr: u32) -> bool {
        if !crate::system::tz_active() || crate::system::current_secure() {
            return false;
        }
        if crate::peripherals::mpu::arch_exempt(addr) {
            return false;
        }
        match crate::sys().p.tz_attribution(addr) {
            Some(attr) if !attr.ns => {
                crate::system::pend_secure_fault((1 << 3) | (1 << 6), Some(addr));
                true
            }
            _ => false,
        }
    }
}

impl Memory for FlatMemory {
    fn read8(&self, addr: u32) -> u8 {
        crate::debug_fabric::watch_check(addr, 1, false);
        if dc_active() && self.cacheable(addr, 1) {
            if self.mpu_deny(addr, 1, false) {
                return 0;
            }
            return self.dc_read_byte(addr);
        }
        // Fast path first (flash/RAM only — disjoint from every device
        // window, so no device access can be stolen here).
        if self.fast_plain_cpu() {
            if let Some(o) = self.flash_range(addr, 1) {
                // SAFETY: flash_range validated [o, o+1).
                return unsafe { *self.flash.get_unchecked(o) };
            }
            if let Some(o) = self.ram_range(addr, 1) {
                // SAFETY: ram_range validated [o, o+1).
                return unsafe { *self.ram.get_unchecked(o) };
            }
        }
        // QSPI memory-mapped window wins over the FSMC inert-0 inside
        // 0x90000000..0xA0000000 while the mmap mode is live.
        if is_qspi_mmap(addr) {
            if self.mpu_deny(addr, 1, false) {
                return 0;
            }
            return qspi_mmap_byte(addr);
        }
        if is_octospi_mmap(addr) {
            if self.mpu_deny(addr, 1, false) {
                return 0;
            }
            return octospi_mmap_byte(addr);
        }
        if self.periph_routed(addr) {
            // MPU first: a faulting access must not reach model side
            // effects (UART TX, RXNE clears, ...).
            if self.mpu_deny(addr, 1, false) {
                return 0;
            }
            // Single width-1 model read (mirrors the JS memReadHook, which
            // takes the low byte). Register ranges: ask for the ALIGNED
            // word and extract the lane here — the model's own
            // `word << lane` encoding truncates the high bytes in a u32
            // (WB-USB COUNT-regs bug: read16 at +2 returned the low half).
            // One model read either way, so side effects are identical.
            let reg = crate::peripherals::Peripherals::is_register(addr);
            let v = crate::sys().p.read(crate::sys(), if reg { addr & !3 } else { addr }, 1);
            let off = if reg { addr & 3 } else { 0 };
            return (v >> (8 * off)) as u8;
        }
        // Unmapped addresses keep the legacy behavior (bad-address latch
        // + 0) and never raise MPU faults; only mapped memory is checked.
        if let Some(o) = self.flash_off(addr) {
            if self.mpu_deny(addr, 1, false) {
                return 0;
            }
            self.flash[o]
        } else if self.in_ram(addr) {
            if self.mpu_deny(addr, 1, false) {
                return 0;
            }
            self.ram[(addr - self.ram_base) as usize]
        } else if let Some(idx) = self.extra_idx(addr) {
            if self.mpu_deny(addr, 1, false) {
                return 0;
            }
            let r = &self.extra[idx];
            r.data[(addr - r.base) as usize]
        } else if let Some(o) = self.wb0_otp_off(addr) {
            // WB0 OTP store (programmed only via flash_program_word):
            // reads return the programmed bytes, erased as 0xFF.
            if self.mpu_deny(addr, 1, false) {
                return 0;
            }
            self.wb0_otp[o]
        } else if is_otp(addr) || self.is_wb0_rom(addr) {
            if self.mpu_deny(addr, 1, false) {
                return 0;
            }
            0xFF // factory OTP window: erased state reads 0xFF like silicon flash (ODrive system_init branches pristine-0xFF to its fake-otp; a 0 read spun it forever). WB0 ROM window shares the erased-read contract (see is_wb0_rom).
        } else {
            // Unmapped memory: legacy bad-address latch plus a precise
            // BusFault (silicon faults wild accesses; the 0-return alone
            // used to hide null derefs and overruns). Peripheral-space
            // holes never reach here (the model returns 0 for those).
            // S5c: attribution first for NS (Secure-attributed unmapped
            // is AUVIOL, never BusFault — S6 candidate B).
            self.bad.set(Some(addr));
            if !self.tz_unmapped_secure_deny(addr) {
                crate::system::pend_bus_fault(addr, false);
            }
            0
        }
    }
    fn fetch16(&self, addr: u32) -> u16 {
        if ic_active() && self.cacheable(addr, 2) {
            let lo = self.ic_read_byte(addr) as u16;
            let hi = self.ic_read_byte(addr.wrapping_add(1)) as u16;
            return lo | (hi << 8);
        }
        // Fast path needs NO gate: the slow path performs no MPU or
        // unaligned checks either (execute permission belongs to the
        // loop-top XN check). Pure range math, zero global touches.
        if let Some(o) = self.flash_range_fetch(addr, 2) {
            // SAFETY: fetch16 range-validated [o, o+2).
            return u16::from_le_bytes(unsafe { Self::get_le_unchecked::<2>(&self.flash, o) });
        }
        if let Some(o) = self.ram_range(addr, 2) {
            // SAFETY: fetch16 range-validated [o, o+2).
            return u16::from_le_bytes(unsafe { Self::get_le_unchecked::<2>(&self.ram, o) });
        }
        if self.periph_routed_fetch(addr) {
            // No MPU data check: the loop-top XN check owns execute
            // permission (and reports the correct IACCVIOL-class fault).
            let reg = crate::peripherals::Peripherals::is_register(addr);
            let v = crate::sys().p.read(crate::sys(), if reg { addr & !3 } else { addr }, 2);
            let off = if reg { addr & 3 } else { 0 };
            return (v >> (8 * off)) as u16;
        }
        // Bounds-checked per byte (a fetch straddling a region end faults
        // on the first unmapped byte instead of panicking the host).
        match (self.fetch_byte(addr), self.fetch_byte(addr.wrapping_add(1))) {
            (Some(lo), Some(hi)) => (lo as u16) | ((hi as u16) << 8),
            _ => 0,
        }
    }
    fn is_mapped(&self, addr: u32) -> bool {
        // Fetch-side probe (every caller guards instruction fetch):
        // boot alias applies at any low address here.
        // Fast path skips the QSPI liveness probe (global SYS borrow) for
        // the two ranges that cover ~every fetch and data access.
        if self.flash_range_fetch(addr, 1).is_some() || self.ram_range(addr, 1).is_some() {
            return true;
        }
        self.mapped(addr)
    }
    fn read16(&self, addr: u32) -> u16 {
        crate::debug_fabric::watch_check(addr, 2, false);
        if dc_active() && self.cacheable(addr, 2) {
            if self.mpu_deny(addr, 2, false) {
                return 0;
            }
            if (crate::system::unalign_trp() || crate::system::is_mpu_enabled())
                && self.unaligned_deny(addr, 2)
            {
                return 0;
            }
            let lo = self.dc_read_byte(addr) as u16;
            let hi = self.dc_read_byte(addr.wrapping_add(1)) as u16;
            return lo | (hi << 8);
        }
        if self.fast_plain_cpu() {
            if let Some(o) = self.flash_range(addr, 2) {
                // SAFETY: read16 range-validated [o, o+2).
                return u16::from_le_bytes(unsafe { Self::get_le_unchecked::<2>(&self.flash, o) });
            }
            if let Some(o) = self.ram_range(addr, 2) {
                return u16::from_le_bytes(unsafe { Self::get_le_unchecked::<2>(&self.ram, o) });
            }
        }
        if is_qspi_mmap(addr) {
            if self.mpu_deny(addr, 2, false) {
                return 0;
            }
            // Unaligned-safe: assemble from window bytes (no Device-fault
            // games — the window is Normal-mapped flash image memory).
            let lo = qspi_mmap_byte(addr) as u16;
            let hi = qspi_mmap_byte(addr.wrapping_add(1)) as u16;
            return lo | (hi << 8);
        }
        if is_octospi_mmap(addr) {
            if self.mpu_deny(addr, 2, false) {
                return 0;
            }
            let lo = octospi_mmap_byte(addr) as u16;
            let hi = octospi_mmap_byte(addr.wrapping_add(1)) as u16;
            return lo | (hi << 8);
        }
        if self.periph_routed(addr) {
            if self.mpu_deny(addr, 2, false) {
                return 0;
            }
            let reg = crate::peripherals::Peripherals::is_register(addr);
            let v = crate::sys().p.read(crate::sys(), if reg { addr & !3 } else { addr }, 2);
            let off = if reg { addr & 3 } else { 0 };
            return (v >> (8 * off)) as u16;
        }
        // MPU denial outranks the alignment trap (S6 class 2): a denied
        // unaligned access takes the MemManage fault only — latching
        // UNALIGNED too would raise the wrong vector after it. The
        // per-byte path below re-checks (first-wins latch, same address).
        if self.mpu_deny(addr, 2, false) {
            return 0;
        }
        if self.unaligned_deny(addr, 2) {
            return 0;
        }
        let lo = self.read8(addr) as u16;
        let hi = self.read8(addr + 1) as u16;
        lo | (hi << 8)
    }
    fn read32(&self, addr: u32) -> u32 {
        crate::debug_fabric::watch_check(addr, 4, false);
        if dc_active() && self.cacheable(addr, 4) {
            if self.mpu_deny(addr, 4, false) {
                return 0;
            }
            if (crate::system::unalign_trp() || crate::system::is_mpu_enabled())
                && self.unaligned_deny(addr, 4)
            {
                return 0;
            }
            let mut v = 0u32;
            for i in 0..4 {
                v |= (self.dc_read_byte(addr.wrapping_add(i)) as u32) << (8 * i);
            }
            return v;
        }
        // Single range check + one LE load replaces four read8 calls
        // (each with its own region walk + MPU probe).
        if self.fast_plain_cpu() {
            if let Some(o) = self.flash_range(addr, 4) {
                // SAFETY: read32 range-validated [o, o+4).
                return u32::from_le_bytes(unsafe { Self::get_le_unchecked::<4>(&self.flash, o) });
            }
            if let Some(o) = self.ram_range(addr, 4) {
                return u32::from_le_bytes(unsafe { Self::get_le_unchecked::<4>(&self.ram, o) });
            }
        }
        if self.periph_routed(addr) {
            if self.mpu_deny(addr, 4, false) {
                return 0;
            }
            let reg = crate::peripherals::Peripherals::is_register(addr);
            let v = crate::sys().p.read(crate::sys(), if reg { addr & !3 } else { addr }, 4);
            let off = if reg { addr & 3 } else { 0 };
            return v >> (8 * off);
        }
        // MPU denial outranks the alignment trap (see read16).
        if self.mpu_deny(addr, 4, false) {
            return 0;
        }
        if self.unaligned_deny(addr, 4) {
            return 0;
        }
        let b0 = self.read8(addr) as u32;
        let b1 = self.read8(addr + 1) as u32;
        let b2 = self.read8(addr + 2) as u32;
        let b3 = self.read8(addr + 3) as u32;
        b0 | (b1 << 8) | (b2 << 16) | (b3 << 24)
    }
    fn write8(&mut self, addr: u32, v: u8) {
        crate::debug_fabric::watch_check(addr, 1, true);
        if dc_active() {
            if self.ram_range(addr, 1).is_some() {
                if self.mpu_deny(addr, 1, true) {
                    return;
                }
                self.dc_write_byte(addr, v);
                self.note_write();
                return;
            }
            // Flash program stores and every other direct-Vec arm below
            // must not be clobbered by a deferred writeback afterwards.
            self.flush_spill();
        }
        // Fast path is RAM-only: flash stores need the protection +
        // program-error arms below, so they stay on the slow path (flash
        // writes are erase/program events, never hot).
        if self.fast_plain_cpu() {
            if let Some(o) = self.ram_range(addr, 1) {
                // SAFETY: write8 range-validated [o, o+1).
                unsafe { *self.ram.get_unchecked_mut(o) = v };
                self.note_write();
                return;
            }
        }
        if self.periph_routed(addr) {
            if self.mpu_deny(addr, 1, true) {
                return;
            }
            // Single width-1 model write. Never split a wider guest store
            // into byte RMWs here: each model write can have side effects
            // (a USART DR write emits a UART char), so one guest store must
            // equal exactly one model call, like the JS memWriteHook.
            crate::sys().p.write(crate::sys(), addr, 1, v as u32);
            self.service_sync_dma();
            return;
        }
        if self.in_flash(addr) {
            // MPU first (an RX-mapped flash write faults on silicon),
            // then flash protection: an unlocked flash with PG set accepts
            // program stores with NOR semantics (bits only transition 1->0;
            // erase restores 0xFF via fill_flash_erase). Anything else is
            // ignored (see struct docs).
            if self.mpu_deny(addr, 1, true) {
                return;
            }
            // Program-sequence check (wrong width for PSIZE, or address
            // outside the array): latches PGSERR, write dropped. The
            // FLASH model checks canonical main-window addresses, so
            // an alias store is normalized first (same array either
            // way — silicon programs through both windows).
            if crate::sys().p.flash_program_error(self.flash_addr(addr), 1) {
                return;
            }
            if crate::system::flash_is_programming() {
                let i = self.flash_off(addr).unwrap_or(usize::MAX);
                if let Some(cell) = self.flash.get_mut(i) {
                    *cell &= v;
                    self.note_write();
                }
            }
        } else if self.in_ram(addr) {
            if self.mpu_deny(addr, 1, true) {
                return;
            }
            self.ram[(addr - self.ram_base) as usize] = v;
            self.note_write();
        } else if let Some(idx) = self.extra_idx(addr) {
            if self.mpu_deny(addr, 1, true) {
                return;
            }
            let r = &mut self.extra[idx];
            r.data[(addr - r.base) as usize] = v;
            self.note_write();
        } else if is_otp(addr) || self.is_wb0_rom(addr) {
            // Factory OTP window is read-only here: stores drop (after
            // the MPU gate, so RX-mapped OTP still faults like silicon).
            // The WB0 ROM window shares the read-only contract — incl.
            // the WB0 OTP store, which only the FLASH_CTRL OTPWRITE
            // apply (`flash_program_word`) programs, never a guest store.
            let _ = self.mpu_deny(addr, 1, true);
        } else {
            // Unmapped store: bad-address latch plus a precise BusFault
            // (read arm documents the split with peripheral holes).
            // S5c: NS attribution precedes decode (AUVIOL wins).
            self.bad.set(Some(addr));
            if !self.tz_unmapped_secure_deny(addr) {
                crate::system::pend_bus_fault(addr, false);
            }
        }
    }
    fn write16(&mut self, addr: u32, v: u16) {
        crate::debug_fabric::watch_check(addr, 2, true);
        if dc_active() && self.ram_range(addr, 2).is_some() {
            if self.mpu_deny(addr, 2, true) {
                return;
            }
            if (crate::system::unalign_trp() || crate::system::is_mpu_enabled())
                && self.unaligned_deny(addr, 2)
            {
                return;
            }
            self.dc_write_byte(addr, (v & 0xFF) as u8);
            self.dc_write_byte(addr.wrapping_add(1), (v >> 8) as u8);
            self.note_write();
            return;
        }
        if self.fast_plain_cpu() {
            if let Some(o) = self.ram_range(addr, 2) {
                let b = v.to_le_bytes();
                // SAFETY: write16 range-validated [o, o+2).
                unsafe {
                    *self.ram.get_unchecked_mut(o) = b[0];
                    *self.ram.get_unchecked_mut(o + 1) = b[1];
                }
                self.note_write();
                return;
            }
        }
        if self.periph_routed(addr) {
            if self.mpu_deny(addr, 2, true) {
                return;
            }
            crate::sys().p.write(crate::sys(), addr, 2, v as u32);
            self.service_sync_dma();
            return;
        }
        // MPU denial outranks the alignment trap (see read16).
        if self.mpu_deny(addr, 2, true) {
            return;
        }
        if self.unaligned_deny(addr, 2) {
            return;
        }
        if self.in_flash(addr) && crate::sys().p.flash_program_error(self.flash_addr(addr), 2) {
            return;
        }
        self.write8(addr, (v & 0xFF) as u8);
        self.write8(addr + 1, (v >> 8) as u8);
    }
    fn write32(&mut self, addr: u32, v: u32) {
        crate::debug_fabric::watch_check(addr, 4, true);
        if dc_active() && self.ram_range(addr, 4).is_some() {
            if self.mpu_deny(addr, 4, true) {
                return;
            }
            if (crate::system::unalign_trp() || crate::system::is_mpu_enabled())
                && self.unaligned_deny(addr, 4)
            {
                return;
            }
            for i in 0..4 {
                self.dc_write_byte(addr.wrapping_add(i as u32), ((v >> (8 * i)) & 0xFF) as u8);
            }
            self.note_write();
            return;
        }
        if self.fast_plain_cpu() {
            if let Some(o) = self.ram_range(addr, 4) {
                let b = v.to_le_bytes();
                // SAFETY: write32 range-validated [o, o+4).
                unsafe {
                    *self.ram.get_unchecked_mut(o) = b[0];
                    *self.ram.get_unchecked_mut(o + 1) = b[1];
                    *self.ram.get_unchecked_mut(o + 2) = b[2];
                    *self.ram.get_unchecked_mut(o + 3) = b[3];
                }
                self.note_write();
                return;
            }
        }
        if self.periph_routed(addr) {
            if self.mpu_deny(addr, 4, true) {
                return;
            }
            crate::sys().p.write(crate::sys(), addr, 4, v);
            self.service_sync_dma();
            return;
        }
        // MPU denial outranks the alignment trap (see read16).
        if self.mpu_deny(addr, 4, true) {
            return;
        }
        if self.unaligned_deny(addr, 4) {
            return;
        }
        if self.in_flash(addr) && crate::sys().p.flash_program_error(self.flash_addr(addr), 4) {
            return;
        }
        self.write8(addr, (v & 0xFF) as u8);
        self.write8(addr + 1, ((v >> 8) & 0xFF) as u8);
        self.write8(addr + 2, ((v >> 16) & 0xFF) as u8);
        self.write8(addr + 3, ((v >> 24) & 0xFF) as u8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WB0 ROM window (SystemInit reads the validity tag at
    /// 0x10001EF8): mapped erased-0xFF reads + ignored writes ONLY
    /// when flash_base is the WB0 app base 0x10040000 — at the
    /// default base the same addresses stay unmapped (F407/F429 CCM
    /// lives at 0x10000000 via extra_ram regions instead).
    #[test]
    fn wb0_rom_window_erased_reads_gated_on_flash_base() {
        let mut m = FlatMemory::new(1024, 0x20000);
        assert!(!m.is_wb0_rom(0x1000_1EF8), "default base: no ROM window");
        assert!(!m.mapped(0x1000_1EF8), "default base: 0x10001EF8 unmapped");
        m.set_flash_base(0x1004_0000);
        assert!(m.is_wb0_rom(0x1000_0000) && m.is_wb0_rom(0x1000_1EF8));
        assert!(!m.is_wb0_rom(0x1004_0000), "window ends at the app flash base");
        assert!(m.mapped(0x1000_1EF8));
        assert_eq!(m.read32(0x1000_1EF8), 0xFFFF_FFFF, "trim validity reads erased");
        m.write8(0x1000_1EF8, 0xA5);
        assert_eq!(m.read8(0x1000_1EF8), 0xFF, "ROM stores are ignored");
        let mut buf = [0u8; 8];
        assert!(m.read_range(0x1000_1EF0, &mut buf), "whole-range ROM read");
        assert_eq!(buf, [0xFFu8; 8]);
    }

    /// WB0 program apply (JS driver side of FLASH_CTRL WRITE): word
    /// applies land with NOR 1->0 semantics at the WB0 base, a second
    /// apply can only clear more bits, the erase fill restores 0xFF,
    /// and words past the mapped array are clamped away.
    #[test]
    fn wb0_flash_program_word_is_nor_and_clamped() {
        let mut m = FlatMemory::new(0x800, 0x10000);
        m.set_flash_base(0x1004_0000);
        m.load(&[0xFFu8; 16], 0x1004_0000);
        m.flash_program_word(0x1004_0000, 0x0F0F_0F0F);
        assert_eq!(m.read32(0x1004_0000), 0x0F0F_0F0F, "first program lands");
        m.flash_program_word(0x1004_0000, 0xF0F0_F0F0);
        assert_eq!(m.read32(0x1004_0000), 0x0000_0000, "NOR: bits only clear");
        m.flash_program_word(0x1004_0000, 0xFFFF_FFFF);
        assert_eq!(m.read32(0x1004_0000), 0x0000_0000, "NOR: no 0->1 without erase");
        m.fill_flash_erase(0x1004_0000, 4);
        assert_eq!(m.read32(0x1004_0000), 0xFFFF_FFFF, "erase fill restores");
        // At the array tail: the in-range word lands, a straddling one drops.
        m.load(&[0xFFu8; 4], 0x1004_0000 + 0x800 - 4);
        m.flash_program_word(0x1004_0000 + 0x800 - 4, 0x1234_5678);
        assert_eq!(m.read32(0x1004_0000 + 0x800 - 4), 0x1234_5678, "tail word lands");
        m.flash_program_word(0x1004_0000 + 0x800 - 2, 0xFFFF_FFFF);
        assert_eq!(m.read32(0x1004_0000 + 0x800 - 4), 0x1234_5678, "straddling word dropped whole");
    }

    /// WB0 OTP store: the FLASH_CTRL OTPWRITE apply
    /// (`flash_program_word` at 0x10001800 + offset) lands NOR in the
    /// 1 KB backing store and reads back at every width + bulk range;
    /// guest stores still drop (only the macro programs OTP); words
    /// straddling/past the store drop whole; the store is gated on
    /// the WB0 app-flash base like the ROM window; clone_memory
    /// carries the programmed bytes.
    #[test]
    fn wb0_otp_program_applies_nor_and_reads_back() {
        let mut m = FlatMemory::new(0x800, 0x10000);
        // Gated off at the default base: a program attempt drops, and
        // the bytes still read erased once the WB0 base is set.
        m.flash_program_word(WB0_OTP_BASE, 0xDEAD_BEEF);
        m.set_flash_base(0x1004_0000);
        assert_eq!(m.read32(WB0_OTP_BASE), 0xFFFF_FFFF, "OTP gated on WB0 flash base");
        // Erased at reset; first program lands, second only clears.
        m.flash_program_word(WB0_OTP_BASE, 0x0F0F_0F0F);
        assert_eq!(m.read32(WB0_OTP_BASE), 0x0F0F_0F0F, "OTP program lands");
        m.flash_program_word(WB0_OTP_BASE, 0xF0F0_F0F0);
        assert_eq!(m.read32(WB0_OTP_BASE), 0, "OTP NOR: bits only clear");
        m.flash_program_word(WB0_OTP_BASE + 4, 0xCAFE_1234);
        assert_eq!(m.read8(WB0_OTP_BASE + 4), 0x34, "OTP byte lane");
        assert_eq!(m.read16(WB0_OTP_BASE + 6), 0xCAFE, "OTP halfword lane");
        assert_eq!(m.read32(WB0_OTP_BASE + 4), 0xCAFE_1234, "OTP second word");
        // Guest stores never program OTP (macro-only, like silicon).
        m.write32(WB0_OTP_BASE + 4, 0xFFFF_FFFF);
        assert_eq!(m.read32(WB0_OTP_BASE + 4), 0xCAFE_1234, "guest store dropped");
        // Bulk range: erased fill with the OTP bytes overlaid, incl.
        // a range straddling the store start.
        let mut buf = [0u8; 8];
        assert!(m.read_range(WB0_OTP_BASE - 4, &mut buf), "range straddling OTP start");
        assert_eq!(&buf[0..4], &[0xFFu8; 4], "pre-OTP bytes erased");
        assert_eq!(u32::from_le_bytes(buf[4..8].try_into().unwrap()), 0, "OTP word in range");
        // Tail: last in-store word lands; straddling and past-store
        // programs drop whole, reads past the store stay erased ROM.
        let tail = WB0_OTP_BASE + WB0_OTP_SIZE as u32 - 4;
        m.flash_program_word(tail, 0x1234_5678);
        assert_eq!(m.read32(tail), 0x1234_5678, "last OTP word lands");
        m.flash_program_word(tail + 2, 0);
        assert_eq!(m.read32(tail), 0x1234_5678, "straddling OTP program dropped whole");
        m.flash_program_word(WB0_OTP_BASE + WB0_OTP_SIZE as u32, 0);
        assert_eq!(m.read32(WB0_OTP_BASE + WB0_OTP_SIZE as u32), 0xFFFF_FFFF,
            "past-store program dropped, ROM past OTP reads erased");
        // The dual-core clone carries the programmed OTP bytes.
        let m2 = m.clone_memory();
        assert_eq!(m2.read32(WB0_OTP_BASE + 4), 0xCAFE_1234, "clone carries OTP store");
    }

    /// OTP window (Flipper WB55 `furi_hal_version_get_otp_version`
    /// reads 0x1FFF7000; F4 UID lives at 0x1FFF7A10; ODrive
    /// `system_init` branches on pristine-0xFF at FLASH_OTP_BASE):
    /// mapped, reads erased 0xFF at every width, writes ignored,
    /// bulk reads fill 0xFF — and the window edges are exact (just
    /// outside stays unmapped).
    #[test]
    fn otp_window_erased_reads_ff_and_ignored_writes() {
        let mut m = FlatMemory::new(1024, 0x20000);
        assert!(is_otp(OTP_BASE) && is_otp(OTP_END - 1));
        assert!(!is_otp(OTP_BASE - 1) && !is_otp(OTP_END));
        assert!(m.is_mapped(0x1FFF7000) && m.is_mapped(0x1FFF7FFC));
        assert!(!m.is_mapped(0x1FFF6FFF) && !m.is_mapped(0x1FFF8000));
        assert_eq!(m.read8(0x1FFF7000), 0xFF);
        assert_eq!(m.read16(0x1FFF7002), 0xFFFF);
        assert_eq!(m.read32(0x1FFF7A10), 0xFFFF_FFFF); // F4 UID seat (erased model)
        assert_eq!(m.read32(0x1FFF7FFC), 0xFFFF_FFFF); // last word in window
        m.write8(0x1FFF7000, 0xA5);
        m.write32(0x1FFF7A10, 0xDEAD_BEEF);
        assert_eq!(m.read8(0x1FFF7000), 0xFF, "OTP stores are ignored");
        assert_eq!(m.read32(0x1FFF7A10), 0xFFFF_FFFF, "OTP stores are ignored");
        let mut buf = [0u8; 16];
        assert!(m.read_range(0x1FFF7A10, &mut buf), "whole-range OTP read");
        assert_eq!(buf, [0xFFu8; 16]);
        // H7 window (PX4 FMUv6x UID read at 0x1FF1E800 PRECISERRed before):
        assert!(is_otp(OTP_H7_BASE) && is_otp(0x1FF1E80C) && is_otp(OTP_H7_END - 1));
        assert!(!is_otp(OTP_H7_BASE - 1) && !is_otp(OTP_H7_END));
        assert!(m.is_mapped(0x1FF1E800) && m.is_mapped(0x1FF1E80C));
        assert_eq!(m.read32(0x1FF1E800), 0xFFFF_FFFF);
        assert_eq!(m.read32(0x1FF1E80C), 0xFFFF_FFFF);
        m.write32(0x1FF1E800, 0xDEAD_BEEF);
        assert_eq!(m.read32(0x1FF1E800), 0xFFFF_FFFF, "H7 OTP stores are ignored");
        let mut buf2 = [0u8; 12];
        assert!(m.read_range(0x1FF1E800, &mut buf2), "whole-range H7 OTP read (UID)");
        assert_eq!(buf2, [0xFFu8; 12]);
        // F7 window (Zephyr hwinfo_stm32 UID read at 0x1FF0F420..428
        // PRECISERRed before: BFAR 0x1FF0F428 on nucleo_f746zg cdc_acm):
        assert!(is_otp(OTP_F7_BASE) && is_otp(0x1FF0F420) && is_otp(OTP_F7_END - 1));
        assert!(!is_otp(OTP_F7_BASE - 1) && !is_otp(OTP_F7_END));
        assert!(m.is_mapped(0x1FF0F000) && m.is_mapped(0x1FF0F420) && m.is_mapped(0x1FF0F7FC));
        assert!(!m.is_mapped(0x1FF0EFFC) && !m.is_mapped(OTP_F7_END));
        assert_eq!(m.read32(0x1FF0F420), 0xFFFF_FFFF); // F7 UID word0
        assert_eq!(m.read32(0x1FF0F428), 0xFFFF_FFFF); // F7 UID word2 (the Zephyr faulting read)
        m.write32(0x1FF0F420, 0xDEAD_BEEF);
        assert_eq!(m.read32(0x1FF0F420), 0xFFFF_FFFF, "F7 OTP stores are ignored");
        // Small-F7 window (F722/F723/F730/F732/F733 CMSIS: FLASH_OTP
        // 0x1FF07800..0x1FF07A0F, UID 0x1FF07A10, VREFINT_CAL 0x1FF07A2A,
        // TS_CAL1/2 0x1FF07A2C/E — Betaflight F722 unified precise-
        // BusFaulted at TS_CAL1 0x1FF07A2C (BFAR) before):
        assert!(is_otp(0x1FF07800) && is_otp(0x1FF07A10) && is_otp(0x1FF07A2C) && is_otp(0x1FF07BFF));
        assert!(!is_otp(0x1FF077FF) && !is_otp(0x1FF07C00));
        assert!(m.is_mapped(0x1FF07A10) && m.is_mapped(0x1FF07A2C));
        assert_eq!(m.read16(0x1FF07A2C), 0xFFFF, "small-F7 TS_CAL1 erased");
        m.write32(0x1FF07A10, 0xDEAD_BEEF);
        assert_eq!(m.read32(0x1FF07A10), 0xFFFF_FFFF, "small-F7 OTP stores are ignored");
    }

    /// H7 BKPSRAM window (PX4 FMUv6x: NuttX heap chunk header `ldrh
    /// [r4,#6]` with r4=0x38800000 PRECISERRed, CFSR=0x8200, before):
    /// mapped from construction, real storage (write/read round-trip at
    /// every width), exact edges.
    #[test]
    fn bkpsram_h7_window_stores_and_reads_back() {
        let mut m = FlatMemory::new(1024, 0x20000);
        assert!(m.is_mapped(BKPSRAM_H7_BASE) && m.is_mapped(BKPSRAM_H7_END - 1));
        assert!(!m.is_mapped(BKPSRAM_H7_BASE - 4) && !m.is_mapped(BKPSRAM_H7_END));
        // The exact PX4 access shape: halfword at base+6.
        m.write16(BKPSRAM_H7_BASE + 6, 0xBEEF);
        assert_eq!(m.read16(BKPSRAM_H7_BASE + 6), 0xBEEF);
        m.write32(BKPSRAM_H7_BASE, 0xDEAD_BEEF);
        assert_eq!(m.read32(BKPSRAM_H7_BASE), 0xDEAD_BEEF);
        m.write8(BKPSRAM_H7_END - 1, 0xA5);
        assert_eq!(m.read8(BKPSRAM_H7_END - 1), 0xA5);
        // Bulk paths agree (DMA/TB crossings see the same storage).
        let mut buf = [0u8; 8];
        assert!(m.read_range(BKPSRAM_H7_BASE, &mut buf), "whole-range BKPSRAM read");
        assert_eq!(u32::from_le_bytes(buf[0..4].try_into().unwrap()), 0xDEAD_BEEF);
        // Fresh instance starts zeroed (per-instance memory).
        let m2 = FlatMemory::new(16, 16);
        assert_eq!(m2.read32(BKPSRAM_H7_BASE), 0);
    }

    /// S7a loader: flash window moved to the STM32N6 XSPI base
    /// (0x80000000, inside the FSMC/periph range). Load + read +
    /// fetch agree byte-exactly inside the configured window;
    /// peripheral routing is carved out ONLY there (untapped FSMC
    /// addresses still route to the model); loads beyond the window
    /// still drop; guest stores to flash stay ignored.
    #[test]
    fn flash_base_xspi_window_loads_reads_and_fetches() {
        // The flash-write arm consults the FLASH model (program-error
        // gate): install a system like the pill test at the file tail.
        let sys = crate::system::WasmSystem::new_svd(include_str!(
            "../../../site/vendor/stm32f407.svd"
        ));
        crate::init_svd_for_test(sys);
        let mut m = FlatMemory::new(0x30000, 0x20000);
        assert_eq!(m.flash_base, 0x08000000, "default base changed");
        m.set_flash_base(0x8000_0000);
        assert_eq!(m.flash_base, 0x8000_0000);
        assert_eq!(m.layout_version, 1, "base move must drop TB caches");
        assert_eq!(m.region_offsets()[0], 0x8000_0000, "TB table must follow the base");
        let mut img = vec![0xA5u8; 0x200];
        img[0..4].copy_from_slice(&0x2000_2000u32.to_le_bytes());
        img[4..8].copy_from_slice(&0x8002_0091u32.to_le_bytes());
        m.load(&img, 0x8002_0000);
        assert_eq!(m.read32(0x8002_0000), 0x2000_2000);
        assert_eq!(m.read32(0x8002_0004), 0x8002_0091);
        assert_eq!(m.fetch16(0x8002_0000), 0x2000);
        assert_eq!(m.fetch16(0x8002_0004), 0x0091);
        assert_eq!(m.read8(0x8002_0100), 0xA5);
        assert_eq!(m.read16(0x8002_0100), 0xA5A5);
        assert!(!m.periph_routed(0x8002_0000), "flash window must not route to MMIO");
        assert!(!m.periph_routed_fetch(0x8002_0000));
        assert!(m.periph_routed(0x8003_0000), "past the window FSMC stays MMIO");
        assert!(m.periph_routed(0x9000_0000), "untapped FSMC bank stays MMIO");
        let n_extra = m.extra.len();
        m.load(&[1, 2, 3, 4], 0x8003_0000);
        assert_eq!(m.extra.len(), n_extra, "post-window load created a region");
        m.write32(0x8002_0000, 0xDEAD_BEEF);
        assert_eq!(m.read32(0x8002_0000), 0x2000_2000, "flash store landed");
    }

    /// Default-base regression for the carve-out: at 0x08000000 the
    /// flash window is disjoint from every peripheral range, so
    /// routing stays identical to the pre-parameterization model.
    #[test]
    fn flash_base_default_routing_unchanged() {
        let mut m = FlatMemory::new(0x1000, 0x2000);
        m.load(&[0x78, 0x56, 0x34, 0x12], 0x0800_0000);
        assert_eq!(m.read32(0x0800_0000), 0x1234_5678);
        assert_eq!(m.fetch16(0x0800_0000), 0x5678);
        assert!(!m.periph_routed(0x0800_0000));
        assert!(m.periph_routed(0x4001_1000), "USART1 window must stay MMIO");
        assert!(!m.periph_routed(0x2000_0000), "SRAM never routes");
    }

    /// Driver-mapped extra RAM inside the FSMC window (STM32N6 AXI
    /// SRAM / MicroPython GC heap at 0x63200000) must behave as RAM:
    /// stores land, reads return them, fetch works, and image loads
    /// write through — while untapped FSMC banks keep the inert-0
    /// MMIO route. Pre-fix, periph_routed() shadowed the region:
    /// HE's GC heap stores vanished, `alloc` read back 0, and
    /// mp_obj_list_append's grow memset marched dst=4 to a BusFault.
    #[test]
    fn extra_ram_in_fsmc_window_wins_over_mmio_routing() {
        let sys = crate::system::WasmSystem::new_svd(include_str!(
            "../../../site/vendor/stm32f407.svd"
        ));
        crate::init_svd_for_test(sys);
        let mut m = FlatMemory::new(0x1000, 0x2000);
        m.map_extra(0x6320_0000, 0x20_0000); // HE .gc.block0 shape
        m.write32(0x6320_0100, 0xDEAD_BEEF);
        assert_eq!(m.read32(0x6320_0100), 0xDEAD_BEEF, "store vanished into FSMC route");
        assert_eq!(m.read8(0x6320_0100), 0xEF);
        assert_eq!(m.read16(0x6320_0102), 0xDEAD);
        m.write16(0x6320_0200, 0x1234);
        assert_eq!(m.read16(0x6320_0200), 0x1234);
        m.load(&[0x78, 0x56, 0x34, 0x12], 0x6320_0300);
        assert_eq!(m.read32(0x6320_0300), 0x1234_5678, "load dropped into MMIO");
        assert_eq!(m.fetch16(0x6320_0300), 0x5678, "fetch routed to model");
        assert!(!m.periph_routed(0x6320_0100), "extra RAM must not route to MMIO");
        assert!(!m.periph_routed_fetch(0x6320_0300));
        assert!(m.periph_routed(0x9000_0000), "untapped FSMC bank stays MMIO");
        assert!(m.periph_routed(0x6000_0000), "untapped openamp window stays MMIO");
    }

    /// Boot-alias DATA exclusion bound: with alias_data_low=false
    /// the bound (default 0x10000, H7 ITCM) keeps low data accesses
    /// out of the flash array; raising it (STM32N6 ITCM 256KB)
    /// covers the whole ITCM stack window. Fetch alias (VTOR=0
    /// vector fetches) is unaffected.
    #[test]
    fn flash_alias_data_top_excludes_itcm_stack_window() {
        let mut m = FlatMemory::new(0x80000, 0x20000);
        m.set_flash_base(0x8000_0000);
        m.load(&[0xEE; 16], 0x8000_0000);
        m.alias_data_low = false;
        m.set_alias_data_top(0x40000);
        m.map_extra(0x0, 0x40000); // ITCM @0
        m.write32(0x3_FFF0, 0xDEAD_BEEF);
        assert_eq!(m.read32(0x3_FFF0), 0xDEAD_BEEF, "ITCM stack store hit the flash alias");
        assert!(m.flash_range(0x3_FFF0, 4).is_none());
        assert_eq!(m.flash_range_fetch(0x10, 2), None, "mapped ITCM shadows the boot alias for fetch");
        m.write16(0x0C, 0xBEEF);
        assert_eq!(m.fetch16(0x0C), 0xBEEF, "ITCM copy fetches from RAM, not the flash alias (BF F722 veneers)");
    }

    /// Boot alias (Flipper WB55): main flash is mapped a second time at
    /// [0, flash.len()) — the SYSCFG MEM_MODE reset state. Firmware
    /// that zeroes VTOR in early init (Flipper's SystemInit does,
    /// deliberately) vectors and runs its [VTOR] load chain through
    /// here; before the alias both BusFaulted at address 0
    /// (probe_flipper_vtor: prvPortStartFirstTask ldr chain,
    /// PRECISERR/BFAR=0 ~700k instructions in).
    #[test]
    fn boot_alias_mirrors_main_flash() {
        // write8-to-flash touches the global SYS (flash_program_error);
        // install a test system like cpu/tests.rs boot() does.
        crate::init_svd_for_test(crate::system::WasmSystem::new_svd(
            include_str!("../../../site/vendor/stm32f407.svd"),
        ));
        let mut m = FlatMemory::new(1024, 0x20000);
        for i in 0..1024 {
            m.flash[i] = (i & 0xFF) as u8 ^ 0x5A;
        }
        // Range classification (fetch/data split, OpenMV ITCM fix):
        // fetches alias at any low address; DATA aliases only at
        // >= 0x10000, because [0, 0x10000) is ITCM on H7 parts.
        assert_eq!(m.flash_range_fetch(0, 4), Some(0));
        assert_eq!(m.flash_range_fetch(1020, 4), Some(1020));
        assert_eq!(m.flash_range_fetch(1021, 4), None, "straddles alias end");
        assert_eq!(m.flash_range(0, 4), Some(0), "F4 data alias applies at low addr (no ITCM)");
        m.alias_data_low = false;
        assert_eq!(m.flash_range(0, 4), None, "H7 ITCM: data alias below ITCM top excluded");
        m.alias_data_low = true;
        assert_eq!(m.flash_range(0x08000000, 4), Some(0));
        assert_eq!(m.flash_range(0x080003F0, 64), None);
        assert!(m.is_mapped(0) && m.is_mapped(1023));
        assert!(!m.is_mapped(1024), "alias end is exclusive");
        assert!(!m.is_mapped(0x07FFFFFF));
        // Fetches agree between the windows at every offset.
        for off in [0u32, 4, 0x40, 0x3FC] {
            assert_eq!(m.fetch16(off), m.fetch16(0x08000000 + off), "fetch alias @{off}");
        }
        // Data alias at >= 0x10000 (needs a >64K flash to have bytes
        // there): reads agree with the main window.
        let mut big = FlatMemory::new(0x20000, 0x20000);
        for i in 0..0x20000 {
            big.flash[i] = (i & 0xFF) as u8 ^ 0xA5;
        }
        assert_eq!(big.flash_range(0x10000, 4), Some(0x10000));
        for off in [0x10000u32, 0x10004, 0x1FFFC] {
            assert_eq!(big.read8(off), big.read8(0x08000000 + off), "read8 alias @{off:#x}");
            assert_eq!(big.read32(off), big.read32(0x08000000 + off), "read32 alias @{off:#x}");
        }
        let mut via_alias = [0u8; 32];
        let mut via_main = [0u8; 32];
        assert!(big.read_range(0x10020, &mut via_alias));
        assert!(big.read_range(0x08010020, &mut via_main));
        assert_eq!(via_alias, via_main);
        // Stores through the main window hit the flash-protection arms,
        // not RAM: while locked/not programming the array is untouched
        // (single-threaded runs: no other test holds PG open).
        m.write8(0x08000040, 0x00);
        assert_eq!(m.read8(0x08000040), m.flash[0x40]);
    }

    /// STM32F7 ITCM flash alias: with `itcm_flash_alias` raised (the
    /// JS driver sets it from the stm32f7 hint), main flash is also
    /// mapped at [0x0020_0000, +len) for fetch and data — Betaflight
    /// F74x/F765 images link .text at the alias base and vector there
    /// straight out of reset (their first fetch at 0x0029_27e1 must
    /// land in flash, not in a hole). Off by default: F4/H7/WB maps
    /// keep the exact pre-existing windows.
    #[test]
    fn itcm_flash_alias_mirrors_main_flash_on_f7() {
        let mut m = FlatMemory::new(0x100000, 0x20000);
        for i in 0..0x100000 {
            m.flash[i] = (i & 0xFF) as u8 ^ 0x3C;
        }
        // Off (default): the alias window is unmapped for both classes.
        assert_eq!(m.flash_range(0x0020_0000, 4), None);
        assert_eq!(m.flash_range_fetch(0x0020_0000, 4), None);
        assert_eq!(m.read32(0x0020_0040), 0, "alias off: hole read");
        assert!(!m.is_mapped(0x0020_0040));
        // On: fetch + data agree with the main window at every offset.
        m.set_itcm_flash_alias(true);
        assert_eq!(m.flash_range(0x0020_0000, 4), Some(0));
        assert_eq!(m.flash_range_fetch(0x0020_0040, 2), Some(0x40));
        assert_eq!(m.flash_range(0x002F_FFF0, 16), Some(0xF_FFF0));
        assert_eq!(m.flash_range(0x0030_0000, 4), None, "alias end is flash.len()");
        assert!(m.is_mapped(0x0029_27e0), "BF F745 reset-handler fetch lands in flash");
        for off in [0u32, 4, 0x40, 0x9_27E0, 0xF_FFFC] {
            assert_eq!(m.fetch16(0x0020_0000 + off), m.fetch16(0x0800_0000 + off), "fetch alias @{off:#x}");
            assert_eq!(m.read32(0x0020_0000 + off), m.read32(0x0800_0000 + off), "read32 alias @{off:#x}");
        }
        // Canonicalization: alias offsets report main-window addresses
        // (the FLASH model's sector/program logic keys on those).
        assert_eq!(m.flash_addr(0x0020_0040), 0x0800_0040);
        // Toggling back off restores the hole.
        m.set_itcm_flash_alias(false);
        assert_eq!(m.flash_range_fetch(0x0020_0040, 2), None);
    }

    /// Bulk range fast path must be bit-identical to the per-byte path
    /// (content assertions only — never the taken/not-taken bool, so a
    /// concurrent MPU firmware test flipping `fast_plain` can't flake it).
    #[test]
    fn bulk_range_parity() {
        let mut m = FlatMemory::new(1024, 0x20000);
        m.map_extra(0xC0000000, 0x10000);
        // Pure range helpers are globals-free and deterministic.
        assert_eq!(m.flash_range(0x08000000, 1024), Some(0));
        assert_eq!(m.flash_range(0x080003F0, 64), None); // straddles end
        assert_eq!(m.flash_range(0x07FFFFFF, 4), None); // below base wraps
        assert_eq!(m.ram_range(0x20000000, 0x20000), Some(0));
        assert_eq!(m.ram_range(0x2001FFF0, 32), None); // straddles end
        for i in 0..1024 {
            m.flash[i] = (i & 0xFF) as u8;
        }
        for i in 0..0x20000 {
            m.ram[i] = ((i * 7 + 3) & 0xFF) as u8;
        }
        // Locate by base: FlatMemory::new now seeds the intrinsic H7
        // BKPSRAM region at extra[0]; the parity target is the mapped one.
        let ex = m.extra.iter_mut().find(|r| r.base == 0xC0000000).expect("mapped test region");
        for i in 0..0x10000 {
            ex.data[i] = ((i * 13 + 5) & 0xFF) as u8;
        }
        // Reads: bulk vs per-byte across regions and sizes.
        for (base, len) in [
            (0x08000000u32, 1usize),
            (0x08000000, 1024),
            (0x080003F0, 64),
            (0x20000000, 4096),
            (0x2001F000, 8192),
            (0xC0000000, 16384),
            (0xC000FFF0, 32),
        ] {
            let mut bulk = vec![0u8; len];
            let took_fast = m.read_range(base, &mut bulk);
            let slow: Vec<u8> = (0..len).map(|i| m.read8(base.wrapping_add(i as u32))).collect();
            if took_fast {
                assert_eq!(bulk, slow, "read parity @{:08x}+{}", base, len);
            }
            // Cross-region (RAM end + past end) must decline to slow path.
            let _ = took_fast;
        }
        // Cross-region span declines (straddles RAM end).
        let mut cross = vec![0u8; 32];
        assert!(!m.read_range(0x2001FFF0, &mut cross));
        // Writes: RAM + extra round-trip through the bulk path or slow
        // path identically; flash direct-apply stays refused.
        let waddr = 0x20005000;
        let wdata: Vec<u8> = (0..256).map(|i| (i ^ 0xA5) as u8).collect();
        if !m.write_range(waddr, &wdata) {
            for (i, &b) in wdata.iter().enumerate() {
                m.write8(waddr.wrapping_add(i as u32), b);
            }
        }
        let back: Vec<u8> = (0..256).map(|i| m.read8(waddr.wrapping_add(i as u32))).collect();
        assert_eq!(back, wdata, "ram write round-trip");
        let xaddr = 0xC0002000;
        if !m.write_range(xaddr, &wdata) {
            for (i, &b) in wdata.iter().enumerate() {
                m.write8(xaddr.wrapping_add(i as u32), b);
            }
        }
        let xback: Vec<u8> = (0..256).map(|i| m.read8(xaddr.wrapping_add(i as u32))).collect();
        assert_eq!(xback, wdata, "extra write round-trip");
        // Flash bulk write must NOT apply directly (protection arms own it).
        assert!(!m.write_range(0x08000100, &wdata));
        assert_eq!(m.flash[0x100], 0x00);
        // write_seq: reads never bump; RAM/extra stores bump exactly once
        // per call (batching granularity is calls, not bytes — the driver
        // only needs changed-vs-unchanged).
        let s0 = m.write_seq;
        let _ = m.read8(waddr);
        let mut tmp = [0u8; 4];
        assert!(m.read_range(waddr, &mut tmp));
        assert_eq!(m.write_seq, s0, "reads must not bump");
        m.write8(waddr, 0x11);
        assert_eq!(m.write_seq, s0 + 1);
        assert!(m.write_range(waddr, &[1, 2, 3, 4]));
        assert_eq!(m.write_seq, s0 + 2);
        assert!(m.write_range(xaddr, &[9, 9]));
        assert_eq!(m.write_seq, s0 + 3);
    }

    // ---- Functional cache pins (opt-in; every pin restores OFF) ----
    //
    // Run single-threaded (`--test-threads=1`): the enable flags are
    // process globals, like MPU_ENABLED.

    struct CacheGuard;
    impl CacheGuard {
        fn on(dc: bool, ic: bool) -> Self {
            set_ic_cache_on(ic);
            set_dc_cache_on(dc);
            set_cache_enabled(true);
            Self
        }
    }
    impl Drop for CacheGuard {
        fn drop(&mut self) {
            set_dc_cache_on(false);
            set_ic_cache_on(false);
            set_cache_enabled(false);
        }
    }

    fn dma_read32(m: &FlatMemory, addr: u32) -> u32 {
        // The DMA/debug bypass view of memory (read_range truth).
        let mut buf = [0u8; 4];
        assert!(m.read_range(addr, &mut buf), "dma read_range declined");
        u32::from_le_bytes(buf)
    }

    #[test]
    fn cache_disabled_is_coherent() {
        set_dc_cache_on(false);
        set_ic_cache_on(false);
        set_cache_enabled(false);
        let mut m = FlatMemory::new(0x10000, 0x20000);
        m.write32(0x20001000, 0xDEAD_BEEF);
        assert_eq!(m.read32(0x20001000), 0xDEAD_BEEF);
        assert_eq!(dma_read32(&m, 0x20001000), 0xDEAD_BEEF);
        m.write16(0x20002000, 0x2001);
        assert_eq!(m.fetch16(0x20002000), 0x2001);
        m.write16(0x20002000, 0x2002);
        assert_eq!(m.fetch16(0x20002000), 0x2002, "no caches: fetch sees stores");
    }

    #[test]
    fn icache_stale_exec_then_invalidate() {
        let _g = CacheGuard::on(false, true);
        let mut m = FlatMemory::new(0x10000, 0x20000);
        let x = 0x20002000u32; // executable RAM
        m.write16(x, 0x2001); // movs r0, #1
        m.write16(x + 2, 0x4770); // bx lr
        assert_eq!(m.fetch16(x), 0x2001, "first fetch fills the I-cache line");
        // Store NEW code over X through the data path (D-cache off here,
        // so the store lands in memory; the I-cache line is untouched —
        // M7 has no I/D coherence).
        m.write16(x, 0x2002);
        assert_eq!(m.fetch16(x), 0x2001, "STALE: old code still fetched");
        // ICCIVAC (c7, c5, 1) by address -> new code runs.
        assert!(m.cache_cp15_maint(5, 1, x));
        assert_eq!(m.fetch16(x), 0x2002, "after ICIVAC the new code is fetched");
        // ICIALLU (c7, c5, 0) invalidates the whole I-cache.
        m.write16(x, 0x2003);
        assert_eq!(m.fetch16(x), 0x2002, "stale again before ICIALLU");
        assert!(m.cache_cp15_maint(5, 0, 0));
        assert_eq!(m.fetch16(x), 0x2003);
        // Unknown maintenance opcodes decline (decoder faults them).
        assert!(!m.cache_cp15_maint(7, 7, x));
    }

    #[test]
    fn dcache_dma_stale_clean_and_loss() {
        let _g = CacheGuard::on(true, false);
        let mut m = FlatMemory::new(0x10000, 0x20000);
        let w = 0x20003000u32;
        // Memory truth starts at OLD (direct Vec poke = firmware load).
        m.ram[(w - 0x20000000) as usize..(w - 0x20000000) as usize + 4]
            .copy_from_slice(&0xAAAA_AAAAu32.to_le_bytes());
        m.write32(w, 0xBBBB_BBBB); // dirty in D-cache, memory stale
        assert_eq!(dma_read32(&m, w), 0xAAAA_AAAA, "DMA sees OLD (no snoop)");
        assert_eq!(m.read32(w), 0xBBBB_BBBB, "CPU sees its dirty line");
        // DCCIVAC (c7, c14, 1): clean + invalidate -> DMA sees NEW.
        assert!(m.cache_cp15_maint(14, 1, w));
        assert_eq!(dma_read32(&m, w), 0xBBBB_BBBB);
        assert_eq!(m.read32(w), 0xBBBB_BBBB);
        // Invalidate-without-clean (DCIVAC c7,c6,1) LOSES the write.
        m.write32(w, 0xCCCC_CCCC);
        assert!(m.cache_cp15_maint(6, 1, w));
        assert_eq!(dma_read32(&m, w), 0xBBBB_BBBB, "write lost on invalidate");
        assert_eq!(m.read32(w), 0xBBBB_BBBB);
        // DCCVAC (c7,c10,1) cleans but KEEPS the line: a later DMA write
        // to memory is invisible to the CPU (clean-stale, no snoop).
        m.write32(w, 0xDDDD_DDDD);
        assert!(m.cache_cp15_maint(10, 1, w));
        assert_eq!(dma_read32(&m, w), 0xDDDD_DDDD);
        assert!(m.write_range(w, &0x1111_1111u32.to_le_bytes()));
        assert_eq!(m.read32(w), 0xDDDD_DDDD, "kept line stays CPU-visible, DMA invisible");
        // DCCVAU (c7,c11,1) = clean here too (PoU == PoC single core).
        m.write32(w, 0xEEEE_EEEE);
        assert!(m.cache_cp15_maint(11, 1, w));
        assert_eq!(dma_read32(&m, w), 0xEEEE_EEEE);
    }

    #[test]
    fn cache_ccsidr_geometry_and_setway_evicts_one_line() {
        for instr in [false, true] {
            let v = cache_ccsidr(instr);
            let sets = ((v >> 13) & 0x7FFF) + 1;
            let ways = ((v >> 3) & 0x3FF) + 1;
            let line = 1u32 << ((v & 7) + 4);
            assert_eq!((sets, ways, line), (256, 4, 32), "CCSIDR fields (instr={})", instr);
            assert_eq!(sets * ways * line, 32 * 1024);
        }
        let _g = CacheGuard::on(true, false);
        let mut m = FlatMemory::new(0x10000, 0x20000);
        // A and B share set 0 (addr bits [12:5] == 0), distinct tags.
        let a = 0x20004000u32;
        let b = 0x20006000u32;
        m.write32(a, 0x1111_1111); // first fill of set 0 -> way 0
        m.write32(b, 0x2222_2222); // second fill -> way 1
        // DCISW (c7,c6,2) on (way=0, set=0): evicts ONLY A's line.
        assert!(m.cache_cp15_maint(6, 2, 0));
        assert_eq!(dma_read32(&m, a), 0, "A's dirty write was dropped");
        assert_eq!(m.read32(a), 0, "A refills from (old) memory");
        assert_eq!(dma_read32(&m, b), 0, "B still dirty-in-cache (DMA stale)");
        assert_eq!(m.read32(b), 0x2222_2222, "sibling line untouched by DCISW");
        assert!(m.cache_cp15_maint(14, 1, b)); // DCCIVAC B
        assert_eq!(dma_read32(&m, b), 0x2222_2222);
        // DCCISW (c7,c14,2) cleans the addressed set/way before dropping.
        m.write32(a, 0x3333_3333); // refills some way of set 0 (rr continues)
        assert_eq!(dma_read32(&m, a), 0, "dirty again");
        // Find A's current way by trying the clean+invalidate per way is
        // overkill; instead clean by address then DCISW that way.
        assert!(m.cache_cp15_maint(14, 1, a));
        assert_eq!(dma_read32(&m, a), 0x3333_3333);
    }

    #[test]
    fn cache_bypass_ranges_never_cached() {
        let _g = CacheGuard::on(true, true);
        let mut m = FlatMemory::new(0x10000, 0x20000);
        m.map_extra(0xC0000000, 0x10000);
        // Only main flash + main SRAM are cacheable.
        assert!(m.cacheable(0x08000000, 4));
        assert!(m.cacheable(0x20000000, 4));
        assert!(!m.cacheable(0x40020014, 4), "peripheral space (GPIOA ODR)");
        assert!(!m.cacheable(0x90000000, 4), "QSPI mmap window");
        assert!(!m.cacheable(0x60000000, 4), "FSMC window");
        assert!(!m.cacheable(0xC0000000, 4), "extra regions bypass");
        // Bulk paths decline device ranges without touching the model
        // (globals-free classification — the live GPIO coherence follows
        // from the branch structure: the cache arms only fire on
        // cacheable() ranges).
        let mut buf = [0u8; 4];
        assert!(!m.read_range(0x40020014, &mut buf));
        assert!(!m.write_range(0x40020014, &[1, 2, 3, 4]));
        // Extra-region accesses stay coherent through the bypass.
        m.write32(0xC0001000, 0xCAFE_F00D);
        assert_eq!(m.read32(0xC0001000), 0xCAFE_F00D);
        // Flash LOADS consult the D-cache too (flash stores keep their
        // program/protection arms — bypassed, never write-allocated).
        m.flash[0x1000] = 0x34;
        m.flash[0x1001] = 0x12;
        assert_eq!(m.read16(0x08001000), 0x1234);
        m.flash[0x1000] = 0x99; // host-side poke (DMA-class writer)
        assert_eq!(m.read16(0x08001000), 0x1234, "flash line now clean-stale in D-cache");
    }

    #[test]
    fn cache_eviction_spill_reaches_memory() {
        let _g = CacheGuard::on(true, false);
        let mut m = FlatMemory::new(0x10000, 0x20000);
        // Five dirty lines in set 0 (tags stride 0x2000): the 5th fill
        // evicts way 0 (round-robin) into the spill.
        let base = 0x20004000u32;
        for i in 0..5u32 {
            m.write32(base + i * 0x2000, 0xA000_0000 + i);
        }
        // A &mut bulk write flushes the spill before its own copy.
        assert!(m.write_range(0x20008000, &[0x5A]));
        assert_eq!(dma_read32(&m, base), 0xA000_0000, "evicted line writeback landed");
        assert_eq!(m.read32(base + 4 * 0x2000), 0xA000_0004);
    }

    #[test]
    fn cache_mmio_decode_map() {
        // CMSIS core_cm7.h SCB_Type offsets -> cp15 (CRm, op2) pairs.
        assert_eq!(cache_mmio_op(0x250), Some((5, 0))); // ICIALLU
        assert_eq!(cache_mmio_op(0x258), Some((5, 1))); // ICIMVAU
        assert_eq!(cache_mmio_op(0x25C), Some((6, 1))); // DCIMVAC
        assert_eq!(cache_mmio_op(0x260), Some((6, 2))); // DCISW
        assert_eq!(cache_mmio_op(0x264), Some((11, 1))); // DCCMVAU
        assert_eq!(cache_mmio_op(0x268), Some((10, 1))); // DCCMVAC
        assert_eq!(cache_mmio_op(0x26C), Some((10, 2))); // DCCSW
        assert_eq!(cache_mmio_op(0x270), Some((14, 1))); // DCCIMVAC
        assert_eq!(cache_mmio_op(0x274), Some((14, 2))); // DCCISW
        assert_eq!(cache_mmio_op(0x278), None); // BPIALL: not modeled
        assert_eq!(cache_mmio_op(0x254), None); // reserved hole
        assert_eq!(cache_mmio_op(0x290), None); // ITCMCR etc: not cache maint
    }

    #[test]
    fn cache_mmio_queue_applies_before_access() {
        let _g = CacheGuard::on(true, false);
        let mut m = FlatMemory::new(0x10000, 0x20000);
        let w = 0x20004000u32; // set 0
        // Drain any leftovers from other pins first (shared process queue).
        let _ = m.read32(w);
        assert_eq!(cache_maint_queue_len(), 0);
        m.write32(w, 0x1357_9BDF);
        assert_eq!(dma_read32(&m, w), 0, "dirty: DMA stale before maint");
        // Queue a DCCIMVAC (the SCB MMIO 0x270 op) — applies at next access.
        queue_cache_maint(14, 1, w);
        assert_eq!(cache_maint_queue_len(), 1);
        assert_eq!(dma_read32(&m, w), 0x1357_9BDF, "drained clean landed for DMA");
        assert_eq!(cache_maint_queue_len(), 0);
        // Queued DCIVAC loses the next dirty write, observed via CPU read.
        m.write32(w, 0x2468_ACE0);
        queue_cache_maint(6, 1, w);
        assert_eq!(m.read32(w), 0x1357_9BDF, "queued invalidate dropped the write");
    }

    #[test]
    fn dcache_clean_setway_keeps_line() {
        let _g = CacheGuard::on(true, false);
        let mut m = FlatMemory::new(0x10000, 0x20000);
        let w = 0x20004000u32; // set 0, first fill -> way 0
        m.write32(w, 0x0BAD_F00D);
        assert_eq!(dma_read32(&m, w), 0);
        // DCCSW (c7,c10,2) on (way=0,set=0): cleans, keeps valid.
        assert!(m.cache_cp15_maint(10, 2, 0));
        assert_eq!(dma_read32(&m, w), 0x0BAD_F00D, "cleaned bytes reach memory truth");
        assert!(m.write_range(w, &0xFEED_FACEu32.to_le_bytes()));
        assert_eq!(m.read32(w), 0x0BAD_F00D, "line kept: CPU still reads it, DMA write invisible");
    }

    /// Perf pill (ignored by default): blinky boot + 20M-instruction runs
    /// OFF vs ON, printed for the report. Run:
    ///   cargo test --release cache_perf_pill -- --ignored --nocapture --test-threads=1
    #[test]
    #[ignore = "perf pill"]
    fn cache_perf_pill() {
        use crate::cpu::Cpu;
        use std::time::Instant;
        let bin = include_bytes!("../../../firmware/blinky/blinky.bin");
        let sp = u32::from_le_bytes([bin[0], bin[1], bin[2], bin[3]]);
        let pc = u32::from_le_bytes([bin[4], bin[5], bin[6], bin[7]]);
        let sys = crate::system::WasmSystem::new_svd(include_str!(
            "../../../site/vendor/stm32f407.svd"
        ));
        crate::init_svd_for_test(sys);
        let sys = crate::sys();
        let mut cpu = Cpu::new(sp, pc | 1);
        let mut mem = FlatMemory::new(0x100000, 0x20000);
        mem.load(bin, 0x08000000);
        // Warm boot to the delay loop.
        let _ = cpu.run(sys, &mut mem, 2_000_000);
        let run20 = |cpu: &mut Cpu, mem: &mut FlatMemory| -> f64 {
            let t = Instant::now();
            let _ = cpu.run(sys, mem, 20_000_000);
            20_000_000f64 / t.elapsed().as_secs_f64() / 1e6
        };
        set_dc_cache_on(false);
        set_ic_cache_on(false);
        set_cache_enabled(false);
        let off: Vec<f64> = (0..3).map(|_| run20(&mut cpu, &mut mem)).collect();
        set_ic_cache_on(true);
        set_dc_cache_on(true);
        set_cache_enabled(true);
        let on: Vec<f64> = (0..3).map(|_| run20(&mut cpu, &mut mem)).collect();
        set_dc_cache_on(false);
        set_ic_cache_on(false);
        set_cache_enabled(false);
        let med = |v: &Vec<f64>| {
            let mut s = v.clone();
            s.sort_by(|a, b| a.partial_cmp(b).unwrap());
            s[1]
        };
        println!(
            "cache pill: OFF {:.2} MIPS {:?} | ON {:.2} MIPS {:?} | ratio {:.3}",
            med(&off),
            off,
            med(&on),
            on,
            med(&on) / med(&off)
        );
    }
}
