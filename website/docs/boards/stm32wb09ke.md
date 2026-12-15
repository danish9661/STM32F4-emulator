---
title: Board STM32WB09KE
---

# STM32WB09KE — support notes

Nucleo-64 WB09KE: Cortex-M0+ BLE part @64 MHz, 512K flash /
64K SRAM. The app flash window starts at **0x10040000** (the
0x10000000..0x10040000 span below it is the boot ROM with the
SMPS/HSI trimming table — modeled as an erased-read window gated
on `flash_base`, see below). Sizes from boards.txt
NUCLEO_WB09KE (524288/65536); `_estack` 0x20010000 on the built
Arduino ELFs agrees.

The sibling **STM32WB05KZ** record (`stm32wb05kz`, generic
192K/24K module, GenWB0 GENERIC_WB05KZVX) shares this map family
and boots the same Arduino sketch (no LED_BUILTIN in the generic
variant). There is no NUCLEO_WB05/WB06 FQBN in core 2.12.0
boards.txt — WB09KE is the Nucleo WB0 board; WB06/WB07 SVDs ship
in the ST 1.20.0 cache but have no boards.txt entry and no record
yet (same map family, SPI1/2 + I2C2 + TIM1 instead of TIM2/16/17).

## Silicon peripherals

GPIOA/B @0x48000000/0x48100000 · RCC @0x48400000 · PWRC
@0x48500000 · FLASH_CTRL @0x40001000 · SYSTEM_CTRL @0x40000000 ·
TIM2, TIM16, TIM17 · USART (plain name) @0x41004000 · LPUART
@0x41005000 · I2C1 · SPI3 · ADC · DMA @0x48700000 · DMAMUX ·
PKA · RNG (TRNG spelling on WB09) · CRC · RTC · IWDG ·
radio-register windows @0x60000000 (BLUE/RADIO/RRM/WAKEUP) —
modeled where noted below. No CAN/Ethernet/USB/LTDC/FSMC silicon.
The BLE radio core itself has no peer model (no radio stack is
initialized by the Arduino proof; the register windows sit inside
the inert FSMC-window fallback and read 0).

**Absent in silicon**: CAN/FDCAN, Ethernet, USB device, LTDC,
DMA2D, DCMI, SDIO, CRYP/HASH (PKA is present instead), DAC, SAI,
FPU (M0+), MPU is present (SVD `mpuPresent=true`).

## CPU mode (strict)

ARMv6-M strict (`strict_cm0`) — identical gate set to the Tier-3
F0/G0 boards (BL + DSB/DMB/ISB carve-outs; the 32-bit space is
otherwise undefined, TB declines).

## Board wiring (emulator rig)

- Nucleo-64 WB09KE — LED **PB1** (LED_BLUE), `Serial` = **USART**
  (SERIAL_UART_INSTANCE 1) @0x41004000.
- Generic WB05KZVx — no LED_BUILTIN; `Serial` = USART @0x41004000.

Flash plumbing: both records carry `flash_base: 0x10040000`;
app.js/emu-worker/stm32f4.js pass `flash_base` + `vector_table`
through to `createEmulator` (loader `set_flash_base`, S7a).

SVD-content flips that engage on this map (census-pinned in
`wb0_map_claims_and_pwrc_flip`):

- **PWRC wb0 flip** (PWRC + CR1/SR1): CR1–CR5/PUCR stores, SR2
  SMPSRDY@2 composed = 1 — SystemInit polls it before the CR5
  SMPS config and spins forever against a benign hole
  (probe-proven boot blocker).
- **RCC WB flip + wb0 refinement** (RFSWHSECR discriminator):
  CR compose at WB positions (HSIRDY@10 — `LL_RCC_HSI_IsReady`
  reads bit 10), CFGR SW[1:0]/SWS[3:2], plus wb0-only
  HSIPLLON@13 → HSIPLLRDY@14 (the RC64MPLL ready poll in
  HAL_RCC_ClockConfig; without it ClockConfig times out).
- **FLASH_CTRL claimed** (verbatim stores): CONFIG wait-state
  bits [5:4] round-trip (`__HAL_FLASH_SET_WAIT_STATES` in
  ClockConfig reads them back to confirm).
- **DMA F1-channel flip** (plain "DMA" name, DMA_CCR1 regs,
  8 channels).
- **USART/LPUART wb layout** (ISR+TDR), plain "USART" claims at
  IRQ8 (USART1_IRQn in stm32wb09.h; WB0 SVDs carry no interrupt
  entries, so name defaults carry the seats).
- **I2C wb layout** (I2C_TIMINGR/I2C_ISR prefixed spellings
  tolerated by the detector).
- **GPIO BRR** @0x28, **SYSTEM_CTRL** identity block
  (DIE_ID/JTAG_ID SVD reset values; JTAG reseats to WB06/07
  value when SPI1 is present).

## Demos on this chip

- `arduino_nucleo_wb09ke` (NUCLEO_WB09KE Arduino build) —
  `site/test_arduino_boards.mjs` row (banner, ticks 0–2, PB1
  toggles, done).
- `arduino_generic_wb05kz` (GENERIC_WB05KZVX Arduino build) —
  same harness row (no LED_BUILTIN: markers only).
- Browser case `arduino_wb09ke` in `site/test_browser.mjs`.

No bare-metal matrix family: the portable demos are F4-seat
(USART1 @0x40011000 etc.) and do not apply to WB0 bases — the
Arduino proofs above are the verification for this chip, same
honest scope as G071/L432.

## Verification

- `node site/test_arduino_boards.mjs` — nucleo_wb09ke +
  generic_wb05kz PASS (SystemInit SMPS poll → RCC OscConfig/
  ClockConfig RC64MPLL ready → Serial banner/ticks → Arduino
  done; PB1 toggles on WB09KE).
- Census pins (cargo, single-threaded): `wb0_map_claims_and_pwrc_flip`
  (both SVD maps: PWRC flip + SMPSRDY, RCC wb+wb0 flips + HSIRDY/
  HSIPLLRDY compose, FLASH_CTRL CONFIG round-trip, USART claim
  IRQ8 + wb layout, DMA flip, TRNG/RNG claim, SYSTEM_CTRL
  DIE_ID/JTAG_ID, GPIO BRR, I2C wb flip), `wb0_pwrc_seats_and_smpsrdy`,
  `flash_ctrl_config_roundtrip`, `system_ctrl_die_and_jtag_id`,
  `wb0_rom_window_erased_reads_gated_on_flash_base`.

## Known gaps (honest)

- **RCC ENR/RSTR seats are storage-level**: the WB flip's seat
  map (AHBENR@0x48-class offsets) does not match WB0's
  AHBENR@0x50/APB0ENR@0x54/APB1ENR@0x58/APB2ENR@0x60 — writes
  store verbatim at WB0 offsets and read back; the model does
  not gate peripheral clocks on ENR, so nothing observable hangs.
  CSR@0x94 likewise verbatim (reads 0 at reset, which is also
  silicon's power-on value for the SystemInit wakeup gate).
- **FLASH_CTRL programming executed** (2026-12-15): COMMAND macro
  engine (ERASE/MASSERASE/WRITE/BURSTWRITE/OTPWRITE + SLEEP/WAKEUP/
  MASSREAD/KEYWRITE) with IRQRAW/IRQSTAT status, tick-busy + JS
  apply-confirm completion, PAGEPROT segment gating; guest proof
  `site/test_wb0flash.mjs` (WB0 FLASH PASS).
- **ADC register map differs**: claimed by name with the F4-map
  model (storage at F4 offsets); WB0 ADC is
  VERSION_ID/CONF/CTRL/SEQ_* — reads/writes do not match
  silicon semantics. Unused by the Arduino proof.
- **IRQ seats are family defaults**: WB0 SVDs declare no
  interrupts, so TIM2 (silicon 10, model 28), TIM16/17 (26/27
  vs 25/26), I2C1 (3 vs 31/32), DMA (17 vs F1 grouped),
  RNG/TRNG (28 vs 80), PKA (13 vs 29) pend on F4-family
  vectors. Polling paths (the Arduino proof) are unaffected;
  IRQ-driven WB0 firmware for those blocks will not fire.
- **ROM window reads erased 0xFF**: the trimming-table contents
  (validity tag, UID64, package) are not modeled per-part;
  SystemInit takes the no-tag defaults branch, which is the
  silicon path for a part without engineering trim data.
- **BLE radio**: register windows @0x60000000 unmodeled (inert
  reads); no radio peer exists in the harness.
- DEV_ID: DIE_ID reset **0x120** (SVD-sourced, identical on
  WB05/06/07/09 — PRODUCT=1/VERSION=2/REV=0; no numeric DEV_ID
  exists in any local header, and WB0 has no DBGMCU block to
  pin). The `idcode` record fields carry 0x120.
