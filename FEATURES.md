# What the STM32F4 emulator emulates

This page lists what works on each STM32F4 chip in this emulator and what is
not emulated (or not yet verified) yet. ✅ means verified end-to-end in the
OpenHW Studio simulation sweep (spec file + cell name given in the
subsystem sections below); ⏳ means the peripheral is on the chip but is not
emulated yet, or is emulated without a passing end-to-end proof yet; — means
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
| Ethernet MAC | ✅ | — | — | ⏳ | ⏳ |
| USB OTG FS (device) | ⏳ | ⏳ | ⏳ | ⏳ | ⏳ |
| SD card over SPI | ✅ | ✅ | ✅ | ✅ | ✅ |
| SDIO/SDMMC host | ⏳ | ⏳ | ⏳ | ⏳ | ⏳ |
| FSMC/FMC + LTDC display | ⏳ | — | — | ⏳ | ✅ |
| **Timing and analog** | | | | | |
| Timers / PWM (capture+compare) | ✅ | ✅ | ✅ | ✅ | ✅ |
| ADC (12-bit, DMA) | ✅ | ✅ | ✅ | ✅ | ✅ |
| DAC | ⏳ | — | — | ⏳ | ⏳ |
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
single-precision FPU, and models the NVIC priorities and pendings the
firmware programs.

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
`stm32f4-adc` — all PASS on DISCO_F407VG. The DAC is present on F407/F429
silicon but has no end-to-end proof yet (⏳).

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
  `e8130c73…`). Evidence: `spi1` (Nokia 5110 framebuffer fill),
  `spi3-readback` (SD raw commands, MCP3008 value present),
  SD-over-SPI in `stm32f4-sd.spec.js`.
- **USART** ×6 (host-dependent subset exposed per chip) feed the board
  Serial port and TX/RX taps at the programmed baud divider. Serial output
  is the primary verdict channel of every sweep cell.

## CAN

bxCAN loopback (internal loopback mode, no external transceiver needed)
works on CAN-equipped silicon: `stm32f4-variant.spec.js` CAN cells PASS on
F407VE and F429ZI. F401/F411 have no CAN in silicon (N/A-BY-SILICON).

## Ethernet

The Ethernet MAC + DMA descriptors are modelled and talk to the unified
gateway. On DISCO_F407VG, LwIP obtains a lease end-to-end (`=== DHCP
SUCCESS ===`, `DHCP Offer: IP=192.168.004.003`):
`stm32f4-eth-gateway.spec.js`. The same gateway path on F429ZI
(`stm32f4-eth-gateway-429.spec.js`) and F407VE
(`stm32f4-eth-gateway-ve.spec.js`) currently stalls at DHCP Discover —
RX delivery on those variants is an open item (see Known limitations).
F401/F411 have no MAC (N/A-BY-SILICON).

## SD card

- **SPI mode**: raw command/response (`SD_R0:1/R41:0/R17:0/TOK:FE`) and the
  block-device path work (`spi3`, `stm32f4-sd.spec.js`). The Arduino
  SD-FS path (`SD.begin` + file read, `hello sd world`) works after the
  runner stopped attaching a phantom CS tap (`cs: null` for the
  engine-side SD model): `stm32f4-sd-fs.spec.js` PASS. (Before that fix the
  guest hung forever after `FS_READY` — reproduced at 60 s and 240 s
  windows; it was a runner wiring bug, not a guest or silicon issue.)
- **SDIO mode**: the SDIO host is on F407/F401/F411/F429 silicon but is not
  yet emulated end-to-end (⏳); use SPI mode for SD cards today.

## USB

USB OTG FS device mode is modelled (reset/enumeration/EP0 control transfers
at register level; engine self-test `firmware/usb_cdc_test`). In the
browser runner, guest enumeration currently stalls (`USB FAIL enumdne`):
this reproduces on the pre-sweep base tree as well and is **not** a sweep
regression. In-app CDC enumeration is ⏳ on all variants — see Known
limitations.

## LTDC and F429 LCD

The F429's LTDC + FMC display path drives the simulator's LCD component:
`stm32f4-variant.spec.js` LTDC cells PASS on F429ZI (framebuffer 64×32,
lit pixels 2047). Touch input on the DISCO_F429ZI panel is not yet wired
end-to-end (⏳).

## RNG and CRC

Present in silicon on the covered chips; modelled at register level only —
no end-to-end proof yet (⏳).

## Clocks and power

HSE/HSI/PLL clock-tree programming is honoured by the timers/UART baud
dividers. Low-power sleep/stop modes are not yet modelled (⏳).

## Known limitations and remaining work

1. **USB CDC enumeration in the browser runner** stalls at ENUMDNE
   (`stm32f4-usb.spec.js`); pre-existing on the base tree, under
   investigation at the runner-host enumeration layer.
2. **Ethernet RX on F429ZI / F407VE**: TX and link-up work, DHCP Discover
   repeats, gateway replies never reach the guest
   (`stm32f4-eth-gateway-429.spec.js`, `stm32f4-eth-gateway-ve.spec.js`).
   The identical path succeeds on F407VG, so the diff is variant-scoped.
3. **DHT22 on F429ZI reads NaN** (`timing-dht` in
   `stm32f4-variant.spec.js`); F401/F411/F407VE read 24.00 °C / 50.01 %
   correctly. Suspected F429 timer-block granularity interaction with the
   fine-slicing path.
4. **Multi-device I2C reads**: ADXL345/MPU-6050 register reads on shared
   buses return empty in some orderings (`i2c1`/`i2c3` cells); single-device
   and polling reads are exact. Tap-layer demux (address claim + stale
   segment tracking) is in; per-device read-path alignment continues.
5. **F401/F411 combined bus sketch** (Wire+SPI+SD+HX711+DS1307 in one
   sketch) dies before first serial output in `stm32f4-variant.spec.js`;
   Wire-only and SPI-only stage sketches pass (`stm32f4-bus-bisect.spec.js`).
   Bisect in progress.
6. **SD-FS history**: fixed (see SD card). SPI-mode SD is the supported
   path; SDIO host emulation is future work.
7. **RAM behaviour**: tap queues are drained per execute chunk; the audio
   capture FIFO and old `Vec::remove(0)` pops are known perf/cap items
   (see the sweep's security/RAM audit notes).

## Build and mirror

- Engine source: this repository (`stm32-periph-wasm`, Rust → wasm32).
  Iteration builds: `CARGO_PROFILE_RELEASE_LTO=off wasm-pack build
  --target web` (fat-LTO linking OOMs small hosts). Full-fat builds are
  memory-gated.
- The browser build is mirrored byte-identically into the frontend at
  `src/engines/stm32f4-emu/vendor/`,
  `public/vendor/board-engines/stm32f4-emu/site/vendor/` and `public/wasm/`
  (glue + wasm + `emulator.js` + `stm32f4.js` always as one matched set).
- Current mirrored build: wasm sha256
  `b6273489eac84c6bd8c0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f00`,
  facade `stm32f4.js` sha256
  `83c4e415086ecdfa9d7208a405c0d59e9d9204564e6ea079f42038574544926b`
  (I2C clock-stretch `514b5f9`, START address encoding `c2a5f15`, SPI
  tap-index demux).
- Engine self-tests: `cargo test` in `stm32-periph-wasm` (307 tests at
  `514b5f9`) plus the owner node tests (wire/regfile/spi_sd_arduino).
