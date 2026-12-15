---
sidebar_position: 3
title: Boards
description: Supported STM32F4 boards and chips — what is implemented, what was verified, and what is left.
---

# Supported Boards & Chips

One shared Cortex-M4F CPU core runs every board byte-identically — a board
differs only in SVD (register map), flash/RAM sizes, and clock
(`site/boards.js` — no decoder work per board, see `docs/architecture.md`).
Timing stays instruction-budget based on every chip.

| Board / chip | `board` name | Flash/RAM | Clock | Notes |
|---|---|---|---|---|
| BlackPill STM32F401CC | `stm32f401` | 512K/96K | 84 MHz | superset sizes cover the biggest die (RE); smaller-die firmware runs unchanged, SP comes from its own vector table |
| Nucleo-F401RE | `stm32f401` | 512K/96K | 84 MHz | Arduino headers; `Serial` = USART2 |
| BlackPill STM32F411CE | `stm32f411` | 512K/128K | 100 MHz | +SPI5 over F401 |
| Nucleo-F411RE | `stm32f411` | 512K/128K | 100 MHz | Arduino headers; `Serial` = USART2 |
| Discovery STM32F407VG (default) | `stm32f407` | 1M/192K | 168 MHz | reference target; 128K SRAM + 64K CCM mapped flat |
| Black STM32F407VE | `stm32f407ve` | 512K/192K | 168 MHz | same die, new package; LED PA6, `Serial` = USART1 |
| Black STM32F407ZE | `stm32f407ve` | 512K/192K | 168 MHz | LED PF10, `Serial` = USART1 |
| Discovery STM32F429ZI | `stm32f429` | 2M/256K | 180 MHz | +DMA2D/LTDC/SAI/GPIOK/QSPI; FMC instead of FSMC |
| Nucleo-F446RE | `stm32f446re` | 512K/128K | 180 MHz | CAN ×2, DAC, DCMI, FMC, QUADSPI, SAI ×2; no ETH/LTDC/RNG; LED PA5, `Serial` = USART2 |
| BlackPill STM32F412CE | `stm32f412ce` | 512K/256K | 100 MHz | 256K RAM BlackPill; CAN ×2, RNG, QUADSPI, DFSDM; no DAC/DCMI/ETH; LED PC13, `Serial` = USART1 |
| Generic STM32F417IG | `stm32f417ig` | 1M/128K (+64K CCM) | 168 MHz | F407 silicon + GPIOI/J/K; ETH/CAN/DAC; no LTDC/DMA2D/SAI/QSPI; `Serial` = USART1 |
| Discovery STM32F469II | `stm32f469i` | 2M/320K (+64K CCM) | 180 MHz | F429 + QUADSPI; ETH/LTDC/DMA2D/CAN; LED1 PG6; DEV_ID 0x434 |
| Discovery STM32F769II | `stm32f769i` | 2M/384K | 216 MHz (M7) | LTDC/QUADSPI/JPEG/ETH; LED1 PJ13; DEV_ID 0x451; no Arduino FQBN |
| Generic STM32H742II | `stm32h742ii` | 2M/128K DTCM + 512K AXI | 480 MHz (M7) | SVD identical to H743; Arduino generic build PASS (UART4 Serial); DEV_ID 0x450 |
| WeAct STM32H750VB | `stm32h750vb` | 128K/128K DTCM + 512K AXI | 480 MHz (M7) | small internal flash + QSPI boot; merged ETH block claimed; Arduino build FAILs in ExitRun0Mode (known) |
| Nucleo STM32G491RE | `stm32g491re` | 512K/112K | 170 MHz | G474-reduced die; LED PA5; Arduino generic build FAILs pre-Serial (known); DEV_ID 0x479 assumed |
| Nucleo-144 STM32F767ZI | `stm32f767zi` | 2M/512K | 216 MHz (M7) | F746-class + ETH/LTDC/DMA2D/JPEG; LED PB0, `Serial` = USART3; DEV_ID 0x451 (ll_system.h) |
| Generic STM32F765II | `stm32f765ii` | 2M/512K | 216 MHz (M7) | PX4 FMU-v5 target: F767 minus JPEG/DSI; `Serial` = UART4 (Arduino generic), PX4 console USART2; DEV_ID 0x451 (ll_system.h) |
| Nucleo-144 STM32F413ZH | `stm32f413zh` | 1.5M/320K | 100 MHz | SPIKE Prime chip; DFSDM1/2, CAN ×2, DAC, SAI, QUADSPI; no ETH/LTDC/DCMI; LED PB0, `Serial` = USART3; DEV_ID 0x463 (ll_system.h) |
| Nucleo-32 STM32L432KC | `stm32l432kc` | 256K/64K | 80 MHz | low-power Nucleo; SDMMC/DFSDM/USB FS/CAN1; LED PB3, `Serial` = USART2; DEV_ID 0x435 assumed |
| Nucleo-32 STM32G431KB | `stm32g431kb` | 128K/32K | 170 MHz | G4 small die; FDCAN/CORDIC/FMAC/UCPD1 unmodelled; LED PB8, `Serial` = USART1; DEV_ID 0x468 assumed |
| Generic STM32F405RG | `stm32f405rg` | 1M/128K (+64K CCM) | 168 MHz | Betaflight chip; F407 minus LTDC/SAI/UART7-8; ETH/CAN/DAC/DCMI; `Serial` = UART4; DEV_ID 0x413 (RM0090) |
| Generic STM32F405VG | `stm32f405vg` | 1M/128K (+64K CCM) | 168 MHz | LQFP100 package sibling of F405RG (same SVD/sizes); Betaflight boards (SpeedyBee/Kakute class); `Serial` = UART4; DEV_ID 0x413; no VGTX FQBN in core 2.12.0 (sibling RGTX proof) |
| Generic STM32F415OG | `stm32f415og` | 1M/128K (+64K CCM) | 168 MHz | F405-census-identical SVD (76 peripherals); `Serial` = UART4; DEV_ID 0x413; no OGYX FQBN (sibling RGTX proof) |
| Nucleo-144 STM32F756ZG | `stm32f756zg` | 1M/320K | 216 MHz (M7) | F746 census-twin (88 peripherals, no JPEG/DSI); ETH/LTDC/DMA2D/QSPI; LED PB0, `Serial` = USART3; DEV_ID 0x449 |
| Blue Pill STM32F103CB | `stm32f103cb` | 128K/20K | 72 MHz (M3) | F1 pilot: Cortex-M3 under `strict_cm3`; LED PC13; DEV_ID 0x410 (`stm32f1xx_ll_system.h` medium-density) |
| STM32F207VE | `stm32f207` | 512K/128K | 120 MHz (M3) | Cortex-M3, F4-identical peripheral seats; LED PD12; DEV_ID 0x411 (datasheet) |
| Nucleo STM32F303RE | `stm32f303` | 512K/64K+16K CCM | 72 MHz | mixed-signal: COMP/OPAMP modeled; LED PA5; DEV_ID 0x446 (xE; xC = 0x422) |
| Nucleo-144 STM32F746ZI | `stm32f746` | 1M/320K | 216 MHz (M7) | shared decoder (no cache ops modeled); ETH/CAN/USB FS+HS/QSPI/LTDC+DMA2D; LED PB0; DEV_ID 0x449 |
| Nucleo STM32WB55RG (CM4) | `stm32wb55` | 512K/256K | 64 MHz | dual-core: CM4F + M0+ radio core (second interpreter); LED PB5; DEV_ID 0x495 |
| Nucleo STM32WB09KE | `stm32wb09ke` | 512K/64K | 64 MHz (M0+) | BLE part: app flash @0x10040000; PWRC wb0 flip, plain USART IRQ8, DMA F1 flip; LED PB1, `Serial` = USART @0x41004000; DIE_ID 0x120 (SVD) |
| Generic STM32WB05KZ | `stm32wb05kz` | 192K/24K | 64 MHz (M0+) | WB09 sibling die (TIM2/16/17, SPI3, RNG); no LED_BUILTIN; DIE_ID 0x120 (SVD) |
| Nucleo-64 STM32G474RE | `stm32g474re` | 512K/128K | 170 MHz | HRTIM/CORDIC/FMAC/UCPD modeled; LED PA5, `Serial` = USART2; DEV_ID 0x466 assumed |
| Nucleo-64 STM32L476RG | `stm32l476` | 1M/128K | 80 MHz | L4 seats by SVD content; LED PA5; DEV_ID 0x461 assumed |
| Nucleo-144 STM32H743ZI | `stm32h743zi` | 2M/128K DTCM + 512K AXI | 480 MHz (M7) | DP-FPU on (`fp_dp`); LED PB0, `Serial` = USART3; DEV_ID 0x450 |
| Nucleo-144 STM32H745ZI | `stm32h745zi` | 2M/128K DTCM + 256K SRAM1/2 + 512K AXI | 480 MHz (M7) | dual-core CM7+CM4: preset `h745_dual_test` (CM7 bank1 + `h745_cm4` bank2 as CPU2 via `core2Firmware`/`m4f`, marker `H745 HANDSHAKE OK`); DEV_ID 0x450 |
| Nucleo-144 STM32N657X0 | `stm32n657x0` | 2M XSPI @0x70000000 / 2M AXISRAM @0x34000000 | 800 MHz (M55) | Cortex-M55 + Helium + TrustZone (`v8m`+`tz`); official Keil DFP SVD (not in Arduino-core 2.12.0 cache — no GenN6 pnum); preset `n657_blinky`; LED PG0, `Serial` = USART1 (new layout); DEV_ID 0x486 (SVD enum) |
| Nucleo STM32U575ZI | `stm32u575zi` | 2M/768K | 160 MHz (M33) | Cortex-M33 + TrustZone (`v8m`+`tz`, S0–S4 + S5a wiring); NS blinky proof (`site/test_m33.mjs`); DEV_ID 0x483 assumed |
| Nucleo STM32U585AI | `stm32u585ai` | 2M/768K | 160 MHz (M33) | Cortex-M33 + TrustZone; shares U575ZI sizes; DEV_ID 0x483 assumed |
| Nucleo STM32H563ZI | `stm32h563zi` | 2M/640K | 250 MHz (M33) | Cortex-M33 + TrustZone; DEV_ID 0x485 assumed |
| STM32H573 | `stm32h573` | 2M/640K | 250 MHz (M33) | Cortex-M33 + TrustZone; shares H563ZI sizes; DEV_ID 0x485 assumed |
| Nucleo STM32L552ZE | `stm32l552ze` | 512K/192K | 110 MHz (M33) | Cortex-M33 + TrustZone; DEV_ID 0x4B2 assumed |
| STM32L562 | `stm32l562` | 512K/192K | 110 MHz (M33) | Cortex-M33 + TrustZone; shares L552ZE sizes; DEV_ID 0x4B2 assumed |

DBGMCU IDCODE varies per chip via `init_svd_chip` (DEV_ID pinned per
map: F401 0x423, F411 0x431, F405/407/417 0x413, F429 0x419, F413ZH
0x463 + F767ZI 0x451 sourced from ST ll_system.h notes, F446RE 0x423,
F412CE 0x422, F103CB 0x410 sourced (`stm32f1xx_ll_system.h`
medium-density), L432KC 0x435, G431KB 0x468, G474RE 0x466 and
L476RG 0x461 assumed — see `lib.rs`). WB0 has no DBGMCU block:
its identity is SYSTEM_CTRL DIE_ID (0x120 on all four WB0 SVDs,
SVD-sourced).

## Per-chip notes (audited)

Silicon peripheral set vs emulator coverage, wiring, demos and quirks —
one page per chip:

- [STM32F401](boards/stm32f401.md) — 37 presets, no CAN/ETH/DAC/DCMI/FSMC
- [STM32F411](boards/stm32f411.md) — 37 presets, F401 + SPI5
- [STM32F407](boards/stm32f407.md) — 72 presets, reference target
- [STM32F407VE/ZE](boards/stm32f407ve.md) — 73 presets, 512K flash package
- [STM32F429](boards/stm32f429.md) — 59 presets, DMA2D/LTDC/Ethernet proofs
- [STM32F446RE](boards/stm32f446re.md) — 1 preset, Nucleo-64 Arduino proof; FMPI2C/SPDIF/CEC unclaimed
- [STM32F412CE](boards/stm32f412ce.md) — 1 preset, BlackPill Arduino proof; I2C4 unclaimed
- [STM32F417IG](boards/stm32f417ig.md) — 1 preset, generic Arduino proof; F407 + GPIOI/J/K
- [STM32F469II](boards/stm32f469i.md) — full bare family + Ethernet set; F429 + QUADSPI
- [STM32F769II](boards/stm32f769i.md) — blinky + Ethernet trio; M7/LTDC/JPEG
- [STM32H742II](boards/stm32h742ii.md) — blinky + Arduino generic proof; H743-identical SVD
- [STM32H750VB](boards/stm32h750vb.md) — blinky proof; Arduino FAIL known (ExitRun0Mode)
- [STM32G491RE](boards/stm32g491re.md) — blinky proof; Arduino FAIL known (pre-Serial clock wait)
- [STM32F767ZI](boards/stm32f767zi.md) — Arduino Nucleo proof; bare F4-layout demos hang on new-layout USART (faithful)
- [STM32F765II](boards/stm32f765ii.md) — Arduino generic proof; PX4 FMU-v5 probe (FRAM+SD peers, mkfs cadence wall, nsh open)
- [STM32F413ZH](boards/stm32f413zh.md) — Arduino + full bare family; DFSDM1/2, no ETH/LTDC/DCMI
- [STM32L432KC](boards/stm32l432kc.md) — Arduino Nucleo proof; L4 seats by SVD content
- [STM32G431KB](boards/stm32g431kb.md) — Arduino Nucleo proof; FDCAN/CORDIC/FMAC unmodelled
- [STM32F405RG](boards/stm32f405rg.md) — Arduino generic + full bare family + ETH set; Betaflight chip
- [STM32F405VG](boards/stm32f405vg.md) — 4 presets bundled (Arduino sibling-bin + ETH trio); full bare family matrix-verified; LQFP100 sibling of F405RG
- [STM32F415OG](boards/stm32f415og.md) — 4 presets bundled (Arduino sibling-bin + ETH trio); F405-identical census
- [STM32F756ZG](boards/stm32f756zg.md) — Arduino Nucleo + ETH trio; F746 census-twin, no JPEG/DSI
- [STM32F103CB](boards/stm32f103cb.md) — Blue Pill F1 pilot, `strict_cm3`
- [STM32F207](boards/stm32f207.md) — F4 seats on Cortex-M3
- [STM32F303](boards/stm32f303.md) — Nucleo mixed-signal; COMP/OPAMP modeled
- [STM32F746](boards/stm32f746.md) — Nucleo-144 M7; ETH/LTDC/QSPI matrix entries
- [STM32WB55](boards/stm32wb55.md) — dual-core CM4+M0+ (stub)
- [STM32WB09KE](boards/stm32wb09ke.md) — Nucleo M0+ BLE; PWRC wb0 flip, flash @0x10040000; WB05KZ sibling noted inside
- [STM32G474RE](boards/stm32g474re.md) — Nucleo-64; HRTIM/CORDIC/FMAC (stub)
- [STM32L476](boards/stm32l476.md) — Nucleo-64 L4 (stub)
- [STM32H743ZI](boards/stm32h743zi.md) — Nucleo-144 M7, DP-FPU (stub)
- [STM32N657X0](boards/stm32n657x0.md) — Nucleo-144 M55, XSPI/AXISRAM, census pin (stub)

Counts above are the per-board demo lists (recounted 2026-09-19 against the
`## Demos on this chip` sections: 37/37/72/73/59; the three 2026-12-14
additions carry 1 preset each). `BOARDS_OF_FIRMWARE` in
`site/boards.js` inverts to exactly these tallies (every
preset is listed under its primary board; cross-compatible presets appear
under each board they run on). `firmware.js` holds 240 builds
(recounted 2026-12-14, +3 for the F446RE/F412CE/F417IG Arduino builds);
the non-preset entries (`eth_http`, `eth_dhcp`, `eth_test`, `doom`) boot
via explicit paths, not the preset map.

Preset counts come from inverting `BOARDS_OF_FIRMWARE` in
`site/boards.js`. The console filters the preset menu to the selected
board (board-only demos hide on other chips; picking one auto-switches
the   chip), and deep links work as `?board=stm32f401` /
`?fw=arduino_disco_f407vg`. The UART input box follows the
board's native Serial port (`uartAddr`: USART2 `0x40004400` on
Nucleo/Disc-F407).

## Verification matrix

- Arduino-cli firmware per target boots + ticks + LED toggles:
  `node site/test_arduino_boards.mjs` **8/8** (BlackPill/Nucleo F401/F411,
  Discovery F407VG/F429ZI, Black F407VE/ZE — USART1 or USART2 per board).
- Portable demos on every compatible map: `node
  site/test_board_matrix.mjs` (in `npm test`) — only passing
  board+firmware pairs become presets.
- Ethernet (F407/F429): gateway trio + netsim flows, `scripts/verify_ethernet.sh`.
