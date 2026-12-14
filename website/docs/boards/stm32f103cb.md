---
title: Board STM32F103CB
---

# STM32F103CB — support notes (stub)

Blue Pill F103CB (128K flash, 20K RAM, Cortex-M3 @72 MHz, SVD
`stm32f103cb.svd`, board record `strict_cm3: true`). F1 pilot
(phase 1): shared decoder under the M3 strict profile
(`strict_cm3`), F1 GPIO/RCC layout variants, BKP + F1 RTC
counter + AFIO models with live TIM remapping (see the F103
pilot section in FEATURES.md).

## Board wiring (emulator rig)

- Blue Pill — LED **PC13**.

## Demos on this chip

- Board-matrix entries under key `f103` (1 entry) in
  `site/test_board_matrix.mjs`; preset wiring per `BOARDS_OF_FIRMWARE`
  in `site/boards.js`.

## Verification

- `node site/test_board_matrix.mjs f103` — F1 pilot + strict
  probes PASS (see FEATURES.md F103 section: AFIO `remap_status`
  live, 7× `m3_strict_*` pins).
- Shared-model pins: `node site/test_periph_mock_consumer.mjs`.

## Feature matrix (stub)

Per-peripheral detail lives in [FEATURES](../../FEATURES.md)
(matrix + F103 pilot section) and
[PERIPHERALS](../peripherals.md); this stub records only the
chip identity. DBGMCU: DEV_ID 0x410 via `init_svd_chip`
(sourced: `stm32f1xx_ll_system.h` medium-density value);
pinned in mock `t_dbgmcu_idcode`.
