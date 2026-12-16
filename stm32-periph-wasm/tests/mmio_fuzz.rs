//! Deterministic MMIO panic/hang fuzz harness (AGENTS §280 lane).
//!
//! WB0 DMA taught us (AGENTS §191) that peripheral write paths can
//! panic on guest-reachable register values. This harness sweeps the
//! claimed MMIO slots of four SVD maps (F407 / H743 / U585 / WB09)
//! with seeded-random, word-aligned u32 writes interleaved with
//! random reads and `System::tick()` calls, asserting that NO op
//! panics. Every op is a single bounded call, so the sweep is finite
//! by construction (a hang shows up as a test timeout; the per-round
//! progress line localizes it).
//!
//! Fixed seeds (per map) keep the run bit-reproducible. Overrides:
//!   MMIO_FUZZ_MAP=<substr>   sweep only maps whose name contains it
//!   MMIO_FUZZ_ROUNDS=<n>     rounds per map (default 48)
//!   MMIO_FUZZ_SEED=<u64>     XOR-rotates every map seed (new corpus)
//!
//! Panics are collected per op via `catch_unwind` (run under the dev
//! profile, which unwinds: `cargo test --test mmio_fuzz`). Under
//! `--release` (panic=abort) the first panic aborts with the panic
//! message; the last progress line still localizes the op class.
//! Any failure found here must be minimized, fixed in the model, and
//! kept as a regression pin (the failing seed/config reproduces it).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use stm32_periph_wasm::ext_devices::ExtDevices;
use stm32_periph_wasm::peripherals::gpio::GpioPorts;
use stm32_periph_wasm::peripherals::Peripherals;
use stm32_periph_wasm::{test_system_with_peripherals, System};

/// xorshift64* — tiny, dependency-free, fully deterministic.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    /// Value mix: uniform / small / mask-constants / single-bit.
    fn value(&mut self) -> u32 {
        const MASKS: [u32; 8] = [
            0,
            0xFFFF_FFFF,
            0x5555_5555,
            0xAAAA_AAAA,
            0x0F0F_0F0F,
            0xF0F0_F0F0,
            0x3333_3333,
            0xCCCC_CCCC,
        ];
        match self.below(4) {
            0 => self.next() as u32,
            1 => (self.next() & 0xFF) as u32,
            2 => MASKS[self.below(MASKS.len() as u64) as usize],
            _ => 1u32 << (self.next() % 32),
        }
    }
}

/// Dispatch windows that shadow slots (NVIC / SCB / SysTick): fuzzed
/// as bonus ranges so their write paths get the same treatment.
const CORE_WINDOWS: [(u32, u32); 3] = [
    (0xE000_E010, 0xE000_E020), // SysTick RVR/CSR/VAL/CALIB
    (0xE000_E100, 0xE000_E400), // NVIC ISER/ICER/ISPR/ICPR/IABR/IPR
    (0xE000_ED00, 0xE000_EE00), // SCB (VTOR/CCR/SHPR/CPACR/CFSR...)
];

struct Case {
    map: &'static str,
    svd: &'static str,
    seed: u64,
}

const CASES: [Case; 4] = [
    Case {
        map: "stm32f407",
        svd: include_str!("../../site/vendor/stm32f407.svd"),
        seed: 0xF407_0001_5EED_0001,
    },
    Case {
        map: "stm32h743",
        svd: include_str!("../../site/vendor/stm32h743.svd"),
        seed: 0x7430_0002_5EED_0002,
    },
    Case {
        map: "stm32u585",
        svd: include_str!("../../site/vendor/stm32u585.svd"),
        seed: 0x5850_0003_5EED_0003,
    },
    Case {
        map: "stm32wb09",
        svd: include_str!("../../site/vendor/stm32wb09.svd"),
        seed: 0xB090_0004_5EED_0004,
    },
];

fn env_u64(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|s| s.parse().ok())
}

#[test]
fn mmio_fuzz_sweep() {
    let rounds: u64 = env_u64("MMIO_FUZZ_ROUNDS").unwrap_or(48).max(1);
    let seed_rot: u64 = env_u64("MMIO_FUZZ_SEED").unwrap_or(0);
    let map_filter = std::env::var("MMIO_FUZZ_MAP").unwrap_or_default();

    let mut failures: Vec<String> = Vec::new();
    let (mut tot_slots, mut tot_writes, mut tot_reads, mut tot_ticks) =
        (0u64, 0u64, 0u64, 0u64);

    for case in CASES.iter().filter(|c| map_filter.is_empty() || c.map.contains(&map_filter)) {
        let p = Peripherals::from_svd(case.svd, GpioPorts::default(), &ExtDevices::default());
        let mut ranges = p.slot_ranges();
        ranges.extend(CORE_WINDOWS.iter().copied());
        let n_slots = ranges.len() as u64;
        let sys: Rc<System> = test_system_with_peripherals(p);
        let mut rng = Rng(case.seed ^ seed_rot ^ 0x9E37_79B9_7F4A_7C15);

        let mut writes = 0u64;
        let mut reads = 0u64;
        let mut ticks = 0u64;
        for round in 0..rounds {
            eprintln!("[mmio_fuzz] {} round {}/{}", case.map, round + 1, rounds);
            for (start, end) in &ranges {
                let words = (((end - start) / 4).max(1)) as u64;
                // write
                let waddr = start + 4 * rng.below(words) as u32;
                let wval = rng.value();
                writes += 1;
                let r = catch_unwind(AssertUnwindSafe(|| {
                    sys.p_write(waddr, wval);
                }));
                if r.is_err() {
                    failures.push(format!(
                        "{} round={} write addr=0x{:08x} val=0x{:08x}",
                        case.map, round, waddr, wval
                    ));
                }
                // read (mostly word, sometimes byte/halfword)
                let raddr = start + 4 * rng.below(words) as u32;
                let rsize: u8 = [4, 4, 4, 1, 2][rng.below(5) as usize];
                reads += 1;
                let rr = catch_unwind(AssertUnwindSafe(|| {
                    let _ = sys.p_read(raddr, rsize);
                }));
                if rr.is_err() {
                    failures.push(format!(
                        "{} round={} read addr=0x{:08x} size={}",
                        case.map, round, raddr, rsize
                    ));
                }
                // tick every 8 ranges: exercise tick() paths with the
                // accumulated random register state.
                if writes % 8 == 0 {
                    ticks += 1;
                    let tr = catch_unwind(AssertUnwindSafe(|| sys.tick()));
                    if tr.is_err() {
                        failures.push(format!(
                            "{} round={} tick after write addr=0x{:08x} val=0x{:08x}",
                            case.map, round, waddr, wval
                        ));
                    }
                }
            }
        }
        eprintln!(
            "[mmio_fuzz] {} done: slots={} writes={} reads={} ticks={} failures_so_far={}",
            case.map,
            n_slots,
            writes,
            reads,
            ticks,
            failures.len()
        );
        tot_slots += n_slots;
        tot_writes += writes;
        tot_reads += reads;
        tot_ticks += ticks;
    }

    eprintln!(
        "[mmio_fuzz] TOTAL slots={} writes={} reads={} ticks={} panics={}",
        tot_slots,
        tot_writes,
        tot_reads,
        tot_ticks,
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "MMIO fuzz found {} panic(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Thin call wrappers so the catch_unwind closures stay one-liners.
/// `Peripherals::write/read` need the `&System`; the system owns its
/// `Peripherals` behind Rc, so these live on the System side via the
/// crate's own dispatch helpers.
trait FuzzAccess {
    fn p_write(&self, addr: u32, value: u32);
    fn p_read(&self, addr: u32, size: u8) -> u32;
}

impl FuzzAccess for System {
    fn p_write(&self, addr: u32, value: u32) {
        self.p.write(self, addr, 4, value);
    }
    fn p_read(&self, addr: u32, size: u8) -> u32 {
        self.p.read(self, addr, size)
    }
}
