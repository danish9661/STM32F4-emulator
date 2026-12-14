---
title: Board STM32WB55RG
---

# STM32WB55RG — support notes (stub)

Nucleo-64 WB55RG (512K flash CM4, 256K SRAM shared,
Cortex-M4F @64 MHz + Cortex-M0+ @32 MHz, SVD
`stm32wb55xx.svd`). Dual-core (CM0+ strict mode, second
interpreter on shared memory). IPCC, HSEM, PKA, COMP,
LPTIM ×2, LPUART1, QUADSPI, F1-style USB device, AES ×2
(no CAN/Ethernet/LTDC/DAC silicon). See FEATURES.md
(WB55 section) for the dual-core model.

## Board wiring (emulator rig)

- Nucleo-64 — LED **PB5**.

## Demos on this chip

- Board-matrix entries under key `wb55` (1 entry) in
  `site/test_board_matrix.mjs`; preset wiring per
  `BOARDS_OF_FIRMWARE` in `site/boards.js`.

## Verification

- `node site/test_board_matrix.mjs wb55`
- Shared-model pins: `node site/test_periph_mock_consumer.mjs`.

## Feature matrix (stub)

Per-peripheral detail lives in [FEATURES](../../FEATURES.md)
and [PERIPHERALS](../peripherals.md); this stub records only
the chip identity. DBGMCU: DEV_ID 0x495 via `init_svd_chip` —
IDCODE word `0x10016495`.
