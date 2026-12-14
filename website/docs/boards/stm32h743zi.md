---
title: Board STM32H743ZI
---

# STM32H743ZI — support notes (stub)

Nucleo-144 H743ZI (2 MB flash, 128 KB DTCM + 512 KB AXI SRAM
via `extra_ram`, Cortex-M7 @480 MHz, SVD `stm32h743.svd`,
DP-FPU on via `fp_dp`, caches opt-in). JPEG/MDMA/BDMA/FDCAN/
HRTIM modeled (see matrix). See FEATURES.md (H743 section)
for the claim census and residuals.

## Board wiring (emulator rig)

- Nucleo-144 — LED **PB0**, `Serial` = **USART3** (ST-LINK VCP).

## Demos on this chip

- Board-matrix entries under key `h743` (2 entries:
  `blinky_h743`, `fpdp_h743`) in `site/test_board_matrix.mjs`;
  preset wiring per `BOARDS_OF_FIRMWARE` in `site/boards.js`.

## Verification

- `node site/test_board_matrix.mjs h743`
- Shared-model pins: `node site/test_periph_mock_consumer.mjs`.

## Feature matrix (stub)

Per-peripheral detail lives in [FEATURES](../../FEATURES.md)
and [PERIPHERALS](../peripherals.md); this stub records only
the chip identity. DBGMCU: DEV_ID 0x450 via `init_svd_chip` —
IDCODE word `0x10006450`.
