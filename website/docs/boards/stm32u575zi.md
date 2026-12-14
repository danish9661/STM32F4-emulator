---
title: Board STM32U575ZI
---

# STM32U575ZI — support notes

Cortex-M33 (ARMv8-M + TrustZone) @ 160 MHz: 2M flash, 768K SRAM. Nucleo-144 U575ZI-Q.

## Silicon peripherals

Modeled via the shared exact-name claims in `from_svd` (GPIOA–I/H seats,
TIM, USART/LPUART, SPI, I2C, SAI, ADC/DAC, CAN-less, FMC, SDMMC, OCTOSPI,
HASH/RNG/CRYP-class crypto, PKA, RTC, EXTI, RCC/PWR, FLASH — see
`docs/peripherals.md`). M33-specific surface:

- **GTZC** (GTZC1 (TZSC/TZIC/MPCBB1-3) + GTZC2 (TZSC/TZIC/MPCBB4)): register storage in `peripherals/gtzc.rs` — verbatim
  readback plus the MPCBB `CR.GLOCK` freeze (SECCFGR/PRIVCFGR writes
  ignored once locked, until reset). Watermark/privilege ENFORCEMENT is
  a documented store: attribution is already modeled at the core
  (SAU/IDAU, S3/S4), and no in-tree RM text pins GTZC's gate law.
- **Caches**: DCACHE claims as storage (no ICACHE block in this SVD) — control registers store verbatim; no cache
  behavior (the interpreter has no caches to model).
- **SEC_* aliases**: every peripheral also appears in the SVD under a
  `SEC_` spelling at +0x10000000 (the secure window). Deliberately
  unclaimed — benign-0 holes (noted store; NS spellings claim normally).
- **USART**: USART1-3 + LPUART1, F4 SR/DR map (no wb flip). USART1 sits at `0x40013800` on this family.
- **GPIO** seats start at `0x42020000` (inside the F4 bitband-alias
  window — `from_svd` suppresses bitbanding on maps whose SVD bases
  land there; M33 has no bitbanding).

## CPU tiers

Board record carries `v8m: true, tz: true` (S0–S4): PMSAv8, SAU/IDAU
attribution, banked core/SCB/MPU/SysTick state, SecureFault, SG/BXNS,
ITNS. TB/fused paths decline under v8m (interpreter only).

Sizes sourced from Arduino boards.txt NUCLEO_* entries (core 2.12.0);
sibling-die records share their sibling's sizes. DEV_ID 0x483 is an
ASSUMPTION (CMSIS headers define only the IDCODE masks in-tree).

## Verification

- `node site/test_m33.mjs` — NS-only `m33_blinky` per chip: boot banner,
  tick prints, PA5 ODR toggles on this SVD map.
- `site/test_m33_tz.mjs` — hand-built S+NS fixture (U575 map): SAU
  config, BXNS entry, SG-veneer call, BXNS return (all markers).
- Census pins: `peripherals/gtzc.rs` tests (GTZC claims, GLOCK freeze,
  SEC_* holes, GPIO bitband suppression, H5 USART wb flip + ISR TXE).
