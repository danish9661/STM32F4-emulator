---
title: Board STM32G474RE
---

# STM32G474RE — support notes (stub)

Nucleo-64 G474RE (512K flash, 128K RAM, Cortex-M4F @170 MHz,
SVD `stm32g474.svd`). HRTIM/CORDIC/FMAC/UCPD/OPAMP/VREFBUF/
DMAMUX modeled (native pins); FDCAN + DAC1-4 claimed per
matrix. See FEATURES.md (G474 section) for the claim census
and documented stores.

## Board wiring (emulator rig)

- Nucleo-64 — LED **PA5**, `Serial` = **USART2** (ST-LINK VCP).

## Demos on this chip

- Board-matrix entries under key `g474` (1 entry:
  `blinky_g474`) in `site/test_board_matrix.mjs`; preset
  wiring per `BOARDS_OF_FIRMWARE` in `site/boards.js`.

## Verification

- `node site/test_board_matrix.mjs g474`
- Shared-model pins: `node site/test_periph_mock_consumer.mjs`.

## Feature matrix (stub)

Per-peripheral detail lives in [FEATURES](../../FEATURES.md)
and [PERIPHERALS](../peripherals.md); this stub records only
the chip identity. DBGMCU: DEV_ID 0x466 via `init_svd_chip`
(ASSUMPTION — no local header pins the numeric value; see the
arm comment in `lib.rs`); pinned in mock `t_dbgmcu_idcode`.
