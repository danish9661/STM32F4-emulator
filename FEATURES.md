# What the STM32F4 emulator emulates

This page lists what works on each STM32F4 chip in this emulator and what is
not emulated (or not yet verified) yet. ✅ means verified end-to-end in the
OpenHW Studio simulation sweep (spec file + cell name given in the subsystem
sections below); ⏳ means the peripheral is on the chip but is not
emulated yet, or is emulated without a passing end-to-end proof yet — in
particular ⏳ also covers **implemented and engine-proven but with the
OpenHW sweep cell still pending** (engine evidence is cited per subsystem;
do not read ⏳ alone as "missing from the engine"); — means
the peripheral is not present in that chip's silicon.

Chips covered: STM32F407VG (DISCO_F407VG, the primary test host), STM32F401CE
(BLACKPILL_F401CE), STM32F411CE (BLACKPILL_F411CE), STM32F407VE
(BLACK_F407VE), STM32F429ZI (DISCO_F429ZI).

## Support matrix

<!-- chip-matrix:begin -->
✅ works &nbsp;·&nbsp; ⏳ on the chip, not emulated/verified yet &nbsp;·&nbsp; — not on this chip

| | F407VG | F401CE | F411CE | F407VE | F429ZI |
|---|:---:|:---:|:---:|:---:|:---:|
| CPU | Cortex-M4 @168 MHz | Cortex-M4 @84 MHz | Cortex-M4 @100 MHz | Cortex-M4 @168 MHz | Cortex-M4 @180 MHz |
| **Buses and networking** | | | | | |
| GPIO · EXTI timers · watchdogs | ✅ | ✅ | ✅ | ✅ | ✅ |
| I2C master | ✅ | ✅ | ✅ | ✅ | ✅ |
| SPI master | ✅ | ✅ | ✅ | ✅ | ✅ |
| USART/UART | ✅ | ✅ | ✅ | ✅ | ✅ |
| CAN (bxCAN) | ✅ | — | — | ✅ | ✅ |
| Ethernet MAC | ✅ | — | — | ✅ | ✅ |
| USB OTG FS (device) | ⏳ | ⏳ | ⏳ | ⏳ | ⏳ |
| SD card over SPI | ✅ | ✅ | ✅ | ✅ | ✅ |
| SDIO/SDMMC host | ⏳ | ⏳ | ⏳ | ⏳ | ⏳ |
| FSMC/FMC bus + framebuffer tap | ✅ | — | — | ✅ | ✅ |
| LTDC display (silicon) | — | — | — | — | ✅ |
| LTDC touch (FT5336 over I2C, board-level) | — | — | — | — | ⏳ |
| **Timing and analog** | | | | | |
| Timers / PWM (capture+compare) | ✅ | ✅ | ✅ | ✅ | ✅ |
| ADC (12-bit, DMA) | ✅ | ✅ | ✅ | ✅ | ✅ |
| DAC | ⏳ | — | — | ⏳ | ⏳ |
| **Compute, graphics and RTC** | | | | | |
| FPU (single-precision VFPv4-SP) | ⏳ | ⏳ | ⏳ | ⏳ | ⏳ |
| DMA2D / Chrom-ART | — | — | — | — | ⏳ |
| JPEG codec | — | — | — | — | — |
| RTC + backup domain (20× BKPR) | ⏳ | ⏳ | ⏳ | ⏳ | ⏳ |
| **Security and integrity** | | | | | |
| CRC | ⏳ | ⏳ | ⏳ | ⏳ | ⏳ |
| RNG | ⏳ | ⏳ | ⏳ | ⏳ | ⏳ |
| DMA (ADC/SPI/USART streams) | ✅ | ✅ | ✅ | ✅ | ✅ |
<!-- chip-matrix:end -->

- The F401/F411 have no CAN, no Ethernet MAC and no LTDC in silicon; cells
  that need them are N/A-BY-SILICON on those variants, not failures.
- The F407/F407VE have no LTDC in silicon (the F429 does); the FSMC
  framebuffer tap used by display components in the simulator is a
  simulator-side model and works regardless of host chip.
- ⏳ on the FPU, DMA2D, DAC, CRC, RNG, RTC and SDIO rows means
  *implemented and engine-proven, OpenHW sweep cell pending* — the precise
  engine status and evidence pointers are given in the subsystem sections
  below. USB stays ⏳ for a different reason (in-app enumeration, see
  Known limitations), and the FT5336 touch row is frontend component work.

## Chips

| Chip | CPU | Memory | Notes |
|------|-----|--------|-------|
| STM32F407VG | Cortex-M4F @168 MHz | 1 MB flash, 128 KB + 64 KB SRAM | Ethernet MAC, CAN ×2, USB OTG FS+HS, SDIO, DAC, RNG, CRC. DISCO_F407VG board (primary sweep host): Serial = USART2 (PA2/PA3), I2C1 = PB6/PB7, SPI1 = PA5/PA6/PA7. |
| STM32F401CE | Cortex-M4F @84 MHz | 512 KB flash, 96 KB SRAM | No CAN, no Ethernet, no DAC, no LTDC. BLACKPILL_F401CE. |
| STM32F411CE | Cortex-M4F @100 MHz | 512 KB flash, 128 KB SRAM | No CAN, no Ethernet, no LTDC. BLACKPILL_F411CE. |
| STM32F407VE | Cortex-M4F @168 MHz | 512 KB flash, 128 KB + 64 KB SRAM | Ethernet MAC, CAN ×2, USB OTG, SDIO — same peripheral set as F407VG at smaller flash/SRAM. BLACK_F407VE. |
| STM32F429ZI | Cortex-M4F @180 MHz | 2 MB flash, 192 KB + 4 KB SRAM | Ethernet MAC, CAN ×2, USB OTG, SDIO, **LTDC** + Chrom-ART, RNG, CRC. DISCO_F429ZI. |

Every chip boots firmware from its vector table like real silicon (VTOR,
initial SP/PC from the image), runs the full instruction stream including
single-precision FPU (see FPU below), and models the NVIC priorities and
pendings the firmware programs.

## FPU (single-precision)

All five chips are Cortex-M4F: the VFPv4-SP single-precision unit is fully
implemented in the Rust core (`stm32-periph-wasm/src/cpu/`, decoder in
`thumb.rs`, system side in `peripherals/fpu.rs`/`scb.rs`; AGENTS.md §25) —
arithmetic with exact IEEE rounding modes, fused multiply-add with single
rounding, conversions, lazy FPU stacking on exception entry, CPACR gating.
Engine proof: `firmware/fpu_test` (`FPU all PASS`) and
`firmware/fpu_irq_test` (SysTick + FPU, S0–S3/FPSCR verified intact across
18 IRQs; `site/test_fpu_irq.mjs`, native `fpu_irq_firmware` test), both in
the board matrix for f401/f411/f429 and the browser suite. The OpenHW
sweep has no dedicated FPU cell yet, so the matrix stays ⏳
(engine-proven, sweep pending) — implemented, not missing.

## Timers and PWM

Advanced/general-purpose/basic timers tick at the programmed rates with
capture/compare, one-pulse, combined PWM and encoder modes modelled at
register level; outputs are tapped so timer-driven waveforms (buzzers,
servo pulses, PWM LED/motor drive) reach the connected components. Evidence:
`stm32f4-components.spec.js` cells `gpio-out1`/`gpio-out2` (TIM3 1000 Hz
buzzer tap, servo bitbang angle ≈90°), `motor-drivers` (5/5).

Basic timers TIM6/TIM7 and watchdogs (IWDG/WWDG) are modelled; end-to-end
counter-timing proofs are in the sweep's clock cells
(`stm32f4-components.spec.js` logic/clock cells).

## ADC and DAC

ADC1–3 (12-bit, all channels on the package pins) convert the voltage the
simulator applies to each pin; continuous/DMA conversions read back through
the same path real firmware uses. Evidence: `analog1` (ldr, soil, NTC×2,
slide-pot, joystick, photoresistor), `analog2` (incl. MQ2 gasLevel), solo
`stm32f4-adc` — all PASS on DISCO_F407VG.

Engine-side depth beyond the sweep cells (matrix therefore stays ✅ for the
regular/DMA path, with these sub-features sweep-pending): injected groups
are modelled (`adc.rs`: JSQR sequence, JDR1–4 with JOFR offsets,
JSTRT/JEOC clear discipline; native pins
`injected_group_runs_jsqr_sequence`/`injected_flags_clear_on_jdr_drain`),
and the analog watchdog is modelled with silicon gating — regular-group
watch needs AWDEN (CR1 bit 23), injected-group watch needs JAWDEN
(`adc.rs::awd_watches`; AWDEN-only runs demonstrably ignore injected
results). Dedicated injected/watchdog sweep cells are still pending.

The DAC is present on F407/F429 silicon (absent on F401/F411) and is modelled
(`dac.rs`: TSEL trigger mux gated by TEN, SW trigger always fires, DMAEN
underrun latches DMAUDR and holds DOR — native pins in `dac.rs`; firmware
`firmware/dac_demo` + `firmware/gap10_dac`, `DAC GAP10 OK` in the board
matrix). Engine cells pass; the OpenHW DAC output sweep cell is pending, so
the matrix stays ⏳.

## I2C, SPI, USART

- **I2C master** with hardware clock stretching on master-receive: the
  peripheral defers RXNE until the host-side device model fills the byte,
  exactly as silicon stretches SCL (engine `514b5f9`). Proof: BMP180 reads
  its real ID `0x55` and UT `36760` after the fix (before: shifted
  `0xFF`/`22015`). Evidence: `i2c1` (OLED + BMP180), `i2c2`
  (LCD1602/DS1307/PCA9685), `i2c3` (INA219/PCA9685), `i2c4`
  (MCP23017/PCF8574) in `stm32f4-components.spec.js`. Multi-device read
  demux on a shared bus (ADXL345, MPU-6050 register reads) is implemented
  at the tap layer and under re-verification — see Known limitations.
- **SPI master** with per-tap index demultiplexing: each registered device
  tap carries an index in the tap event stream so simultaneous devices on
  one bus each receive only their own bytes (engine branch, wasm
  `b6273489…`). Evidence: `spi1` (Nokia 5110 framebuffer fill),
  `spi3-readback` (SD raw commands, MCP3008 value present),
  SD-over-SPI in `stm32f4-sd.spec.js`.
- **USART** ×6 (host-dependent subset exposed per chip) feed the board
  Serial port and TX/RX taps at the programmed baud divider. Serial output
  is the primary verdict channel of every sweep cell.

## CAN

bxCAN loopback (internal loopback mode, no external transceiver needed)
works on CAN-equipped silicon: `stm32f4-variant.spec.js` CAN cells PASS on
F407VE and F429ZI. F401/F411 have no CAN in silicon (N/A-BY-SILICON).

Classic CAN only: every F4 bxCAN is CAN 2.0B — **CAN FD is N/A-by-silicon
on the whole F4 family** (there is no FDCAN hardware to emulate). The
engine keeps FDCAN-style NBTP/DBTP timing registers as a model extension
for frame-cost accounting (`can.rs::fd_frame_cost`, AGENTS.md §31); guest
firmware on F4 silicon cannot program FD operation because the silicon
does not exist.

## Ethernet

The Ethernet MAC + DMA descriptors are modelled and talk to the unified
gateway. LwIP obtains a lease end-to-end on **all three MAC variants**
(`=== DHCP SUCCESS ===`, `DHCP Offer: IP=192.168.004.003`):
`stm32f4-eth-gateway.spec.js` (DISCO_F407VG),
`stm32f4-eth-gateway-429.spec.js` (F429ZI) and
`stm32f4-eth-gateway-ve.spec.js` (F407VE) — in-app DHCP SUCCESS verified on
F407VG/F429ZI/F407VE after the frontend gateway default-port fix
(`5099 → 5030`, frontend `9f250f81`; evidence chain recorded in
`OPENHW-INTEGRATION-STATUS.md`). The earlier F429ZI/F407VE DHCP-Discover
stall was that dead default port, not an engine variant defect — the
identical RX path always worked on F407VG, and the engine-side proof
(`firmware/eth_http`/`eth_dhcp`/`eth_test` over netsim and the real
gateway, both maps) predates the fix. F401/F411 have no MAC
(N/A-BY-SILICON).

## SD card

- **SPI mode**: raw command/response (`SD_R0:1/R41:0/R17:0/TOK:FE`) and the
  block-device path work (`spi3`, `stm32f4-sd.spec.js`). The Arduino
  SD-FS path (`SD.begin` + file read, `hello sd world`) works after the
  runner stopped attaching a phantom CS tap (`cs: null` for the
  engine-side SD model): `stm32f4-sd-fs.spec.js` PASS. (Before that fix the
  guest hung forever after `FS_READY` — reproduced at 60 s and 240 s
  windows; it was a runner wiring bug, not a guest or silicon issue.)
- **SDIO mode**: the host model itself is deep — width-scaled data timing
  (`data_cost`: 4-bit beats 1-bit, DTIMER/overrun/CRC faults latched at
  completion), ACMD sequencing, and a full CMD17/CMD18 read + CMD24 write
  round-trip through a driver-bound card image (`sdio.rs`, native pins;
  firmware `firmware/gap10_sdio`, `SDIO GAP10 OK` in the board matrix,
  AGENTS.md §§35–38). The in-app sweep still exercises SD cards over SPI
  mode, so the end-to-end SDIO sweep proof is pending and the matrix stays
  ⏳ — engine-implemented, sweep-pending, not "not emulated"; use SPI mode
  for SD cards in the simulator today.

## USB

USB OTG FS device mode is modelled (reset/enumeration/EP0 control transfers
at register level; engine self-test `firmware/usb_cdc_test` enumerates and
echoes cleanly in the node rig, `site/test_usb.mjs`). In the browser
runner, guest enumeration currently stalls (`USB FAIL enumdne`): this
reproduces on the pre-sweep base tree as well and is **not** a sweep
regression. In-app CDC enumeration is ⏳ on all variants — see Known
limitations (root cause identified; fix in flight, not yet merged).

Descriptors beyond CDC (HID, MSC and other class branches in the runner
host) are frontend `usbhost` component work, not engine model work — the
engine EP0/control path already answers arbitrary setup transfers; host
enumeration branches for those classes are being audited by the USB lane
(sub-agent B). No sweep cell covers them yet.

## LTDC, DMA2D and F429 LCD

The F429's LTDC + FMC display path drives the simulator's LCD component:
`stm32f4-variant.spec.js` LTDC cells PASS on F429ZI (framebuffer 64×32,
lit pixels 2047); the FSMC framebuffer tap likewise PASSes on
F429/F407/F407VE in-app (simulator-side model, works on F407 silicon
without an LTDC block). The F429-only DMA2D/Chrom-ART accelerator is
modelled engine-side (`dma2d.rs`: R2M/M2M/PFC/blend with pure
`convert_px`/`blend_px`, 6 native tests; firmware `firmware/dma2d_test`,
`=== DMA2D Test: done ===` in the board matrix) — sweep depth cell pending,
hence ⏳.

Touch verdict: **there is no touch block in LTDC silicon** — the LTDC
peripheral has no touch controller. The DISCO_F429ZI panel's touch is an
external FT5336 capacitive controller on I2C, so touch support is
board-level frontend component work over the I2C taps (as with the other
I2C devices), not an LTDC engine feature. It is not yet wired end-to-end
(⏳).

JPEG: **no F4 chip has JPEG silicon** (the JPEG codec is an STM32H7-class
peripheral) — the matrix row is — on all five variants, N/A-by-silicon.
(The DCMI camera pipeline's JPEG word-packing is a data-format option for
camera bytes, not a codec.)

## RTC and backup domain

The on-chip RTC is modelled (`rtc.rs`: time/date, alarms, wakeup timer,
timestamp capture, tamper with backup-register erase, smooth calibration)
including the VBAT backup domain: all 20 backup registers BKPR0–19 store
and read back (`rtc.rs` `bkp` array; tamper firing erases them like
silicon). Engine proof: `firmware/rtc_test` (`RTC test done`, register-file
device harness) and the low-power demos below. Dedicated OpenHW RTC/backup
sweep cells (alarm wake, BKPR persistence across STOP) are pending, so the
matrix stays ⏳ (engine-proven, sweep pending). This is distinct from the
external DS3231-over-I2C device tap, which has its own sweep cells via the
I2C component bridge.

## RNG and CRC

Both peripherals exist in silicon on the covered chips and are modelled
engine-side; neither has an OpenHW sweep cell yet (⏳ = engine-proven,
sweep pending):

- **RNG** (`rng.rs`): host-entropy pool (`rng_seed_entropy` FIFO, one word
  per regeneration; SECS reports LCG-fallback when the pool drains,
  AGENTS.md §31), pinned by native tests and mock-consumer checks
  (`t_rng` in `site/test_periph_mock_consumer.mjs`).
- **CRC** (`crc.rs`): register-level CRC unit with the standard polynomial
  data path; pinned engine-side, sweep cell pending.

## Clocks and power

HSE/HSI/PLL clock-tree programming is honoured by the timers/UART baud
dividers. Low-power modes **are modelled**: WFI/WFE sleep, STOP and STANDBY
entry/wake (`pwr.rs` WUF/SBF semantics, RTC-alarm wake on IRQ 41;
AGENTS.md §18), including the WOL-from-STOP path in the Ethernet feature
firmware. Engine proof: `firmware/deep_sleep_demo` (`WOKE FROM STOP`) and
`firmware/standby_demo` (`WOKE FROM STANDBY`) in the board matrix with
`lowpower: true`, harnesses `site/test_lowpower.mjs`/`site/test_standby.mjs`.
An OpenHW sweep cell for stop/standby wake is still pending.

## Speed, pacing and performance

**Pace control.** The console paces emulation against the wall clock with
`?pace=N` (or the topbar Pace select: Max / 4x / 2x / 1x / 0.5x / 0.25x).
The default is **1x realtime** (user choice, 2026-12-10; `site/app.js`).
The multiplier keys off the board's silicon clock (`maxClockMHz` in
`site/boards.js` — F401 84 MHz, F411 100 MHz, F407 168 MHz, F429 180 MHz),
so 1x is true realtime on every variant; `?pace=max` (or `0`) opts back
into unpaced as-fast-as-possible. The gate lives in the worker burst
(`site/emu-worker.js`, legacy loop mirrored): virtual-instruction target =
boot + wall × clock × pace, with backlog beyond ~2 frames of pace budget
dropped (slow-motion under load, never a catch-up sprint). Measured on the
page (F407, `arduino_disco_f407vg`, AGENTS.md §52 / HANDOVER §14):
pace=1 → **0.98–0.99x** (within the 0.98–1.02x band), pace=2 → 1.74x cold /
**1.94x warm**, unpaced ≈4x on delay-heavy sketches; `eth_http` at pace=1
ran 117 rounds/s live in headless (built-in backlog-drop at ~28 fps rAF).
**F401/F411 quiet-window pace verification is still PENDING** (Phase B in
`OPENHW-INTEGRATION-STATUS.md` owns the per-variant 1x/2x windows) — the
84M/100M rows above are the programmed clocks, not yet measured ratios.

**Engine speed (page-side, the acceptance metric).** The shipped loop
translated-block path with inline MMIO device service measures ~95 page
MIPS on `eth_http` (AGENTS.md §46); the run-length gate reduction
(5000 → 600) lifted the page probe to ~170–179 MIPS and live throughput to
~87 MIPS / ~72 HTTP rounds/s (AGENTS.md §48), with further interpreter
fusions for blinky-class delay loops (~287–301 page MIPS, §49) and
Arduino delay paths (~12x, §51). Node numbers are diagnostic only and are
not quoted here as results.

**RAM.** Engine budgets under verification (Phase B): idle engine
≤512 MB, full page + F4 ≤2 GB peak, with a 1024 MB per-cell renderer
watchdog whose baseline sits at 1,050–1,160 MB during compile headless
(`OPENHW-INTEGRATION-STATUS.md`, Blockers). The known quadratic-retention
items have landed (VecDeque tap queues + audio FIFO cap, engine `fad6581`,
built into `b6273489`); tap-retention/framebuffer-copy profiling remains
open.

## Known limitations and remaining work

1. **USB CDC enumeration in the browser runner** stalls at ENUMDNE
   (`stm32f4-usb.spec.js`); pre-existing on the base tree. Root cause is
   now identified: the guest's ENUMDNE poll budget (~14M instructions)
   expires against the runner's burst framing delay before the host
   enumeration lands. A fix is **in flight on branch `fix/f4-usb-b`**
   (USB lane, sub-agent B) and is **not yet merged** — this item stays open
   until main integrates it and the in-app cell re-verifies. (HID/MSC host
   descriptor branches are frontend `usbhost` work, same audit.)
2. **Ethernet RX on F429ZI / F407VE — RESOLVED.** Was: TX and link-up
   worked, DHCP Discover repeated, gateway replies never reached the guest
   (`stm32f4-eth-gateway-429.spec.js`, `stm32f4-eth-gateway-ve.spec.js`).
   Root cause was the frontend gateway dead default port (`5099 → 5030`,
   `9f250f81`), not the engine: DHCP SUCCESS now verifies in-app on
   F407VG/F429ZI/F407VE (chain10, `OPENHW-INTEGRATION-STATUS.md`). See the
   Ethernet section.
3. **DHT22 on F429ZI reads NaN** (`timing-dht` in
   `stm32f4-variant.spec.js`); F401/F411/F407VE read 24.00 °C / 50.01 %
   correctly. Suspected F429 timer-block granularity interaction with the
   fine-slicing path.
4. **Multi-device I2C reads**: ADXL345/MPU-6050 register reads on shared
   buses return empty in some orderings (`i2c1`/`i2c3` cells); single-device
   and polling reads are exact. Tap-layer demux (address claim + stale
   segment tracking) is in; per-device read-path alignment continues.
   (BMP180 UT is exact in most runs but intermittent −1 in ~1 of 3;
   the MPU-6050 wake-gate fix `9627ea0` awaits integration + re-verify.)
5. **F401/F411 combined bus sketch** (Wire+SPI+SD+HX711+DS1307 in one
   sketch) dies before first serial output in `stm32f4-variant.spec.js`;
   Wire-only and SPI-only stage sketches pass (`stm32f4-bus-bisect.spec.js`).
   Root cause split: sketch `PC6` undeclared on BLACKPILL (compile fix
   `cf765de3`, needs re-verify) and an F429 runtime Wire hang after
   `VB_RDY` still under investigation.
6. **SD-FS history**: fixed (see SD card). SPI-mode SD is the supported
   path today; SDIO host emulation is engine-complete with its end-to-end
   sweep proof pending (see SD card).
7. **RAM behaviour**: tap queues are drained per execute chunk. The
   quadratic `Vec::remove(0)` pops and unbounded audio capture are
   **landed** (VecDeque tap queues + audio FIFO cap, `fad6581` in build
   `b6273489`); what remains is tap-retention / framebuffer-copy profiling
   and the constrained-heap verification in Phase B (see Speed above).

## Build and mirror

- Engine source: this repository (`stm32-periph-wasm`, Rust → wasm32).
  Iteration builds: `CARGO_PROFILE_RELEASE_LTO=off wasm-pack build
  --target web` (fat-LTO linking OOMs small hosts). Full-fat builds are
  memory-gated.
- The browser build is mirrored byte-identically into the frontend at
  `src/engines/stm32f4-emu/vendor/`,
  `public/vendor/board-engines/stm32f4-emu/site/vendor/` and `public/wasm/`
  (glue + wasm + `emulator.js` + `stm32f4.js` always as one matched set).
- Current engine build (merged 2026-12-12, all four lanes):
  wasm sha256
  `8237be6b667a3dcf79237630b126a692a6190ffef92ba6bef6bad1c8f087dd8a`,
  facade `stm32f4.js` sha256
  `098de0a0c46898e9c31705b448547c7c95157a970f1ad4dc8f80d4ecba9ca1fe`
  (I2C clock-stretch `514b5f9`, START address encoding `c2a5f15`, SPI
  tap-index demux, per-address I2C RX queues + demux, SpiRegFile,
  bus-reset config preservation). **Pending re-mirror:** copy this
  build byte-identically into the three frontend locations above and
  verify hashes there (frontend-lane work; the usbhost.js cadence fix
  `707bdc8` likewise needs porting to any forked copy).
- Engine self-tests: `cargo test` in `stm32-periph-wasm` (310 passed
  single-threaded at the merge) plus the owner node tests
  (wire/regfile/spi_sd_arduino).
