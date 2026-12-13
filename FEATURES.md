# What the STM32F4 emulator emulates

This page lists what works on each STM32F4 chip in this emulator and what is
not emulated (or not yet verified) yet. ✅ means proven end-to-end —
verified in the OpenHW Studio simulation sweep and/or by an engine firmware
cell, board-matrix entry, native pin or mock-consumer check (spec/cell/test
cited per subsystem below); a red ✗ means the peripheral **is** in that
chip's silicon but is not emulated (or has no passing end-to-end proof)
yet; N/A means the peripheral is not present in that chip's silicon at
all.

Chips covered: STM32F407VG (DISCO_F407VG, the primary test host), STM32F401CE
(BLACKPILL_F401CE), STM32F411CE (BLACKPILL_F411CE), STM32F407VE
(BLACK_F407VE), STM32F429ZI (DISCO_F429ZI), STM32F746ZI (Nucleo-144,
Cortex-M7), STM32WB55RG (Cortex-M4F + Cortex-M0+ dual-core), STM32G474RE
(Nucleo-64), STM32F207VE, STM32L476RG (Nucleo-64) and STM32F303RE
(Nucleo-64) and STM32H743ZI (Nucleo-144) and STM32F103CB (Blue Pill pilot). The newer columns carry the
same ✅ bar as the F4 columns (firmware cell, matrix entry, native pin
or mock check, cited in their sections below); red ✗ marks silicon that
is present but whose seat/model is not yet correct (wrong-seat claims
and missing models are itemised per chip below).

## Support matrix

<!-- chip-matrix:begin -->
| | F407VG | F401CE | F411CE | F407VE | F429ZI | F746ZI | WB55RG | G474RE | F207VE | L476RG | F303RE | H743ZI | F103CB | H745ZI |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| CPU | Cortex-M4 @168 MHz | Cortex-M4 @84 MHz | Cortex-M4 @100 MHz | Cortex-M4 @168 MHz | Cortex-M4 @180 MHz | Cortex-M7 @216 MHz | Cortex-M4F @64 MHz + Cortex-M0+ @32 MHz | Cortex-M4F @170 MHz | Cortex-M3 @120 MHz | Cortex-M4F @80 MHz | Cortex-M4F @72 MHz | Cortex-M7 @480 MHz|Cortex-M3 @72 MHz| Cortex-M7 @480 MHz + Cortex-M4 @240 MHz |
| **Buses and networking** | | | | | |  | | | | | || ||
| GPIO · EXTI timers · watchdogs | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| I2C master | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| SPI master | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| USART/UART | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| CAN (bxCAN/FDCAN) | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| Ethernet MAC | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | ✅ | N/A | N/A | ✅| N/A| ✅ |
| USB OTG FS (device) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A| ✅ |
| USB device, F1-style (CNTR/ISTR/PMA; WB55 + F103) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A|✅| N/A |
| SD card over SPI | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| SDIO/SDMMC host | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | N/A | ✅| N/A| ✅ |
| DCMI camera interface | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | N/A | ✅| N/A| ✅ |
| FSMC/FMC bus + framebuffer tap | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A| ✅ |
| LTDC display (silicon) | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| LTDC touch (FT5336 over I2C, board-level) | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A| N/A |
| I2S/SAI audio | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅| N/A| ✅ |
| **Timing and analog** | | | | | |  | | | | | || ||
| Timers / PWM (capture+compare) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| ADC (12-bit, DMA) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| DAC | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅| N/A| ✅ |
| **Compute, graphics and RTC** | | | | | |  | | | | | || ||
| FPU (single-precision VFPv4-SP) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅| N/A| ✅ |
| DMA2D / Chrom-ART | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| JPEG codec | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| QUADSPI | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | N/A | ✅| N/A| ✅ |
| RTC + backup domain (20× BKPR) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| **Security and integrity** | | | | | |  | | | | | || ||
| CRYP (AES/DES/TDES; WB55 = AES only) | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | N/A | N/A| N/A| N/A |
| HASH (MD5/SHA1 + HMAC) | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A| N/A| N/A |
| CRC | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| RNG | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅| N/A| ✅ |
| DMA (ADC/SPI/USART streams) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| Internal FLASH (program/erase, RDP/OPT) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| CEC | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| SPDIFRX | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| LPTIM (low-power timer) | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | N/A | ✅| N/A| ✅ |
| COMP (analog comparator) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A| ✅ |
| IPCC (inter-processor comms, WB55 dual-core) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A| N/A| N/A |
| HSEM (hardware semaphore, WB55 dual-core) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| PKA (public-key accelerator, WB55) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A| N/A| N/A |
| HRTIM (high-resolution timer) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | ✅| N/A| ✅ |
| MDMA/BDMA (H7 DMA engines) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| LCD glass controller (WB55) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | N/A | N/A| N/A| N/A |
| TSC touch-sense controller (WB55) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | N/A| N/A| N/A |
| CRS clock-recovery (WB55) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | N/A | ✅| N/A| ✅ |
 ✅ | N/A | ✅ |
 ✅ | N/A | ✅ |
<!-- chip-matrix:end -->

- The F401/F411 have no CAN, no Ethernet MAC, no LTDC and no RNG in
  silicon; cells that need them are N/A-BY-SILICON on those variants,
  not failures.
- The F407/F407VE have no LTDC in silicon (the F429 does); the FSMC
  framebuffer tap used by display components in the simulator is a
  simulator-side model and works regardless of host chip.
- Red ✗ cells are per-chip gaps itemised in each chip's section below
  (wrong-seat claims and unmodelled silicon). LTDC touch on F429ZI is
  wired end-to-end (FT5336 component + runner regfile mirror, verified
  by the FE spec on engine v102).
  JPEG codec is modelled on H743ZI (baseline encode+decode, PIL
  cross-validated) and N/A elsewhere
  (N/A-by-silicon; verified against the F746 and WB55 SVDs — neither chip
  has a JPEG codec).

## Chips

| Chip | CPU | Memory | Notes |
|------|-----|--------|-------|
| STM32F407VG | Cortex-M4F @168 MHz | 1 MB flash, 128 KB + 64 KB SRAM | Ethernet MAC, CAN ×2, USB OTG FS+HS, SDIO, DAC, RNG, CRC. DISCO_F407VG board (primary sweep host): Serial = USART2 (PA2/PA3), I2C1 = PB6/PB7, SPI1 = PA5/PA6/PA7. |
| STM32F401CE | Cortex-M4F @84 MHz | 512 KB flash, 96 KB SRAM | No CAN, no Ethernet, no DAC, no LTDC. BLACKPILL_F401CE. |
| STM32F411CE | Cortex-M4F @100 MHz | 512 KB flash, 128 KB SRAM | No CAN, no Ethernet, no LTDC. BLACKPILL_F411CE. |
| STM32F407VE | Cortex-M4F @168 MHz | 512 KB flash, 128 KB + 64 KB SRAM | Ethernet MAC, CAN ×2, USB OTG, SDIO — same peripheral set as F407VG at smaller flash/SRAM. BLACK_F407VE. |
| STM32F429ZI | Cortex-M4F @180 MHz | 2 MB flash, 192 KB + 4 KB SRAM | Ethernet MAC, CAN ×2, USB OTG, SDIO, **LTDC** + Chrom-ART, RNG, CRC. DISCO_F429ZI. |
| STM32F746ZI | Cortex-M7 @216 MHz | 1 MB flash, 320 KB SRAM | Ethernet MAC, CAN ×2, USB OTG FS+HS, SDMMC, QUADSPI, **LTDC** + DMA2D, CEC, SPDIFRX, LPTIM, RNG, CRC, CRYP, HASH. Nucleo-144 (PB0 LED). Runs on the shared M4F decoder (full ARMv7E-M subset the compiler emits; no cache maintenance modelled — see Cache section). |
| STM32WB55RG | Cortex-M4F @64 MHz + Cortex-M0+ @32 MHz | 512 KB flash (CM4), 256 KB SRAM shared | Dual-core (CM0+ strict mode, second interpreter on shared memory). IPCC, HSEM, PKA, COMP, LPTIM ×2, LPUART1, QUADSPI, F1-style USB device, AES ×2 (no CAN/Ethernet/LTDC/DAC silicon). Nucleo-64 (PB5 LED). |
| STM32G474RE | Cortex-M4F @170 MHz | 512 KB flash, 128 KB SRAM | HRTIM/CORDIC/FMAC/UCPD silicon (unmodelled ✗), FDCAN (✗), DAC1-4 (✗), FLASH/PWR/ADC/DMA2 seats wrong-seat (✗). Nucleo-64 (PA5 LED, USART2 VCP). |
| STM32F207VE | Cortex-M3 @120 MHz | 512 KB flash, 128 KB SRAM | ~95% F4 library carries over unchanged (71/71 SVD entries covered; no CRYP/HASH on F207). No FPU/MPU silicon (core slots inert). DEV_ID 0x411 datasheet-sourced. PD12 LED (F207-EVAL). |
| STM32L476RG | Cortex-M4F @80 MHz | 1 MB flash, 128 KB SRAM | LPTIM×2, LCD/TSC/CRS/COMP carried over; SWPMI/OPAMP/DFSDM/VREFBUF/FIREWALL/AES unmodelled; FLASH/ADC seats wrong-seat (✗). Nucleo-64 (PA5). |
| STM32F303RE | Cortex-M4F @72 MHz | 512 KB flash, 64 KB + 16 KB CCM | Mixed-signal: COMP×7/OPAMP×4 in SYSCFG_COMP_OPAMP unmodelled (✗), ADC map wrong-seat (✗), USB_FS unclaimed (✗), FMC mis-seated (✗). Nucleo-64 (PA5). |
| STM32H743ZI | Cortex-M7 @480 MHz | 2 MB flash, 128 KB DTCM + 512 KB AXI SRAM | DP-FPU on (fp_dp), caches opt-in. JPEG/MDMA/BDMA/FDCAN/HRTIM silicon ✗ unmodelled; RCC/PWR/EXTI/FLASH/ADC seats pending reseats (✗). Nucleo-144 (PB0, USART3 VCP). |

Every chip boots firmware from its vector table like real silicon (VTOR,
initial SP/PC from the image), runs the full instruction stream including
single-precision FPU (see FPU below), and models the NVIC priorities and
pendings the firmware programs.

## CPU, NVIC, MPU and system

One shared Cortex-M4F core (`stm32-periph-wasm/src/cpu/`) runs every
chip: the full Thumb-2 instruction set including DSP/parallel forms
and the bit-exact FPU (next section), with inline exception
entry/return — exact stacking (incl. lazy FPU frames), priority-ordered
preemption, tail-chaining, nested handlers, and the NVIC
priority-group split (PRIGROUP preempt/subpriority, BASEPRI/
FAULTMASK masking). The MPU is enforced (regions, AP/XN, subregions,
background-map rules) with precise/deferred BusFault (BFAR/BFSR),
MemManage and UsageFault routing to HardFault when escalated;
unaligned *Device*-space access faults follow the MPU memory-type
rule, and CCR.UNALIGN_TRP / DIV_0_TRP traps are opt-in model state.
SysTick is a true VAL down-counter (CALIB reads 0 by design — no
calibration data, so firmware correctly takes the LOAD path); the
DWT counts CYCCNT (instruction clock), exception entries and folded
IT slots exactly; STIR software-triggered interrupts work behind
USERSETMPEND. Deliberate simplifications, all documented in
AGENTS.md §21: exclusive monitors always succeed (single core — no
observable difference), endianness is little-endian only (the F4 has
no big-endian mode). An opt-in functional I/D cache model exists for the
Cortex-M7 (F746) — see the Cache section; it is off by default and the
byte-identical off-path is the shipped configuration. The same core also
runs the WB55's Cortex-M0+: a strict mode (wide instructions and
M4-only system registers fault to HardFault, fusions stand down; 7 native
pins) plus a second interpreter instance sharing guest memory for the
dual-core board, with per-core NVIC/SCB/SysTick and IPCC cross-core
pinning. Evidence: 300+ native tests (`cpu/tests.rs`),
`mpu_test` (exact MMFSR/MMFAR per probe), `fpu_irq_test`,
`probe_freertos_wasm`.

## FPU (single-precision)

All five chips are Cortex-M4F: the VFPv4-SP single-precision unit is fully
implemented in the Rust core (`stm32-periph-wasm/src/cpu/`, decoder in
`thumb.rs`, system side in `peripherals/fpu.rs`/`scb.rs`; AGENTS.md §25) —
arithmetic with exact IEEE rounding modes, fused multiply-add with single
rounding, conversions, lazy FPU stacking on exception entry, CPACR gating.
Engine proof: `firmware/fpu_test` (`FPU all PASS`, board matrix ALL3) and
`firmware/fpu_irq_test` (SysTick + FPU, S0–S3/FPSCR verified intact across
18 IRQs; `site/test_fpu.mjs`/`site/test_fpu_irq.mjs`, native
`fpu_irq_firmware` test), both in the board matrix and the browser suite.
Matrix ✅ on the strength of those engine firmware cells.

Double-precision (VFPv5-DP, sz=1 encodings, D0–D31) is implemented behind
the `Cpu.fp_dp` flag — default **off**, so every DP encoding takes the loud
fault path and the SP decoder above is bit-identical. When on, all DP ops
(vadd/vsub/vmul/vdiv/vsqrt, unfused and fused MLA/FMA, int/fixed/f32↔f64
converts, compares, mov-imm, D-list memory ops) run on exact u128 integer
cores with single rounding in every RMode — no f64 shortcuts (6 native
`fpdp_*` pins incl. the fused-vs-unfused money test; GAS probes in
`docs/encodings/fpdp*.s`). No covered chip ships a DP FPU (F746/WB55 are
SP-only silicon), so the flag is unwired by default and exists for
ARMv7-M completeness.

## Cache model (Cortex-M7, opt-in)

The F746 (Cortex-M7) has real I/D caches; the emulator offers an opt-in
functional model (`set_caches_enabled`, `?caches=1`): SCB cache-maintenance
registers (ICIALLU/DCISW/DCCISW/IC/DC invalidate & clean windows, CSSELR
selection) drive a line-granular backing store in `cpu/mem.rs`, DMA bypasses
the caches and there is no snooping (silicon behaviour), and translated
blocks decline while caches are on (they address memory directly). Off by
default the fetch/data paths are byte-identical to the uncached engine
(12 native pins; interpreter fast path measured at parity). Cache
maintenance in real F7 firmware is SCB MMIO writes (no `mcr p15` anywhere
in the census) — those stores land in the model and take effect.

## STM32F746 (Cortex-M7)

`site/vendor/stm32f746.svd` (ST v1.7, 88 peripherals; 82 claimed by models)
drives the same shared core: the M4F decoder runs the compiler-emitted
ARMv7E-M subset (DSP, VFP-SP, TBB/TBH, LDREX/STREX — a 7-ELF census incl.
Arduino `NUCLEO_F746ZG` builds shows zero DP instructions and zero missing
opcode classes; double-precision sketches run soft-float). New-layout
USARTs (ISR/TDR/BRR) derive from USART6 and run through the `wb_layout`
variant shared with the WB55; Ethernet runs the F4 MAC/DMA model (eth trio
`_f746` matrix entries pass on netsim). CEC, SPDIFRX (full BMC decoder),
LPTIM, QUADSPI-mmap and SDMMC1 aliasing are modelled with native pins;
DEV_ID reads `0x449`. Proof: `firmware/blinky_f746` (PB0 toggles, banner),
the four f746 board-matrix entries, `.pw-scratch/probe_f746.mjs`.

## STM32WB55 (Cortex-M4F + Cortex-M0+ dual-core)

The WB55RG map (`stm32wb55xx.svd`, 45 peripherals, DEV_ID `0x495`) runs two
interpreter instances on shared guest memory: CPU1 (CM4F, full decoder) and
CPU2 (CM0+ strict mode — wide instructions and M4-only system registers
fault to HardFault, fusions stand down) with per-core NVIC/SCB/SysTick,
per-core IPCC delivery (C1_RX 44 / C1_TX 45 / C2_RX 19) and HSEM hardware
semaphores. WB layout variants cover USART (new layout), I2C
(TIMINGR+ISR), RCC (APB1ENR1 discriminator), RNG (IPCC-presence signal)
and EXTI. Unique silicon modelled: PKA (all 17 HAL opcodes on a hand-rolled
bignum, 16 native pins incl. MODEXP/MONTGOMERY/inverse/ECC/ECDSA/RSA-CRT
vectors and an openssl-checked AES seat), COMP (DAC-reference compare →
EXTI20/21), LPTIM (preload/encoder complete), the F1-style USB device
(CNTR/ISTR/EPR/PMA, CDC probe: enumeration/config/echo/stall), and the
LCD glass controller / TSC touch-sense / CRS register models (13 native
pins). Proof: `firmware/blinky_wb55` (PB5), `.pw-scratch/probe_wb55.mjs`,
`probe_dual2.mjs` (both cores boot and interact), `probe_usb_wb.mjs`.

## STM32F103 pilot (F1 migration, phase 1)

The F1 family enters through the same core: an F103CB map (superset SVD
from the F1 repo, `site/vendor/stm32f103cb.svd`) boots `blinky_f103`
(M3 compiler output on the shared decoder — strict M3 mode is the
phase-last slice) with USART1 banner and PC13 toggling via the F1 GPIO
seats. Two layout variants engage by SVD content: GPIO CRL/CRH nibble
map (canonical MODER/OTYPER/PUPDR kept as internal truth, LCKR lock
shared with the F4 arm) and RCC F1 seats (identical CR positions,
CIR at F1 bit positions, ENR/RSTR bit translation). Two integration
bugs the pilot surfaced are fixed in the model: the WB-USB slot now
follows the SVD base (it collided with CAN2 on the F103 map), and an
AFIO-named block repoints the SYSCFG window (it swallowed USART1).
Proof: `firmware/blinky_f103`, `.pw-scratch/test_f103pilot.mjs` PASS,
3 native pins. Landed since the pilot: TIM1 IRQ override on F1 maps (25, not the F4
BRK seat), CAN2/MPU claim suppression on F1 maps, DMA1 + DMA2 channel
variants inside `dma.rs` (ISR/IFCR groups, CCR translation, CIRC reload;
derived-family slot sizing needed no floor code), the **BKP model**
(DR1-42 + tamper + BDRST cross-reset), the **F1 RTC counter model**
(CNT/PRL/ALR claimed only on CRL-shaped SVD blocks; pend IRQ 3 per
silicon, not the F4 seat 41), **AFIO EVCR/MAPR** with live SWJ_CFG
pin reservation, **FLASH 1 KB page-erase** seats, and RCC HSI = 8 MHz
on F1 maps (22 further native pins; MMIO probe 8/8 incl. BDRST).
Residuals: CIRC auto-requeue (needs global stream numbering first),
AFIO `remap_status` probe-only, M3 strict mode (phase-last). The F1
repo freezes only at parity.

## G474 / F207 / L476 / F303 / H743 (2026-12 bring-ups)

Five maps landed this round, each from an ST 1.20.0 SVD with a bare-metal
blinky boot proof plus a permanent board-matrix entry (and native census
pins where seats moved):

- **STM32G474RE** — 53/83 claimed at bring-up (wb_layout USART/RCC/I2C
  flips fire correctly), since completed: FLASH/PWR/ADC reseats +
  DMA2 channel flip landed, DAC1-4 claimed, USB_FS_device claimed,
  and HRTIM (counter/compare/deadtime/fault datapath) + FDCAN
  (message-RAM windows, arbitration, FD) + DMAMUX/CORDIC/FMAC/UCPD/
  TAMP/OPAMP/VREFBUF models added — G474 is now fully claimed apart
  from documented stores (HRTIM capture/chopper/BDMA-class extras).
- **STM32F207VE** — 71/71 covered, zero genuinely missing, **no layout
  flips needed** (F4-identical seats; census pin proves no F1/WB flip
  fires). F207 has no CRYP/HASH (F215/F217 do; they claim via SVD).
  DEV_ID `0x411` is datasheet-sourced, REV_ID provisional.
- **STM32L476RG** — 66/72 covered at bring-up, since completed:
  FLASH page-erase seat + ADC new-family seat landed, AES claimed
  (WB map verbatim, ECB vector pinned), SWPMI/OPAMP/DFSDM (sinc
  decimator)/VREFBUF/FIREWALL modelled. STOP2 wake proven by firmware
  (SBF readback is a known driver-sampling artifact). DMA CSELR +
  full L4 DMA channel reseat remains open.
- **STM32F303RE** — 53/56 claimed after fixes (F3 RCC reseat via the
  CFGR3 discriminator; DMA2 channel flip; FLASH gated claim at its
  F3 base; EXTI IMR2 group), since completed: dedicated COMP×7+OPAMP×4
  model inside SYSCFG_COMP_OPAMP (DAC/pin compare datapath, EXTI
  group IRQs 64/65/66), ADC4 IRQ seat, USB_FS claimed (74/75),
  FMC register-base field, TIM8 SVD IRQ override (43 on F3/F4).
- **STM32H743ZI** — 78/122 claimed after alias fixes (census pinned in
  `h7_tests`), JPEG codec since modelled (79/122; baseline
  encode+decode datapath, 14 pins incl. PIL/libjpeg cross-vectors both
  directions). Boot + DP proof PASS through real compiled firmware
  (`vadd.f64` faults loudly with DP off, exact bit patterns with
  `set_fp_dp` on). USB-FS overlap panic on LTDC's seat fixed by the
  range guard. Since landed: RCC/PWR/EXTI/FLASH/ADC reseats (H7 flips
  + generalized TIM SVD IRQ overrides — TIM15 resolves 116 on H7 vs
  24 on G4/F3 per-map), MDMA/BDMA/DMAMUX1/2 + SDMMC2 + OPAMP/VREFBUF
  models, and the NVIC widening to 160 vectors (BDMA/DMAMUX2/COMP1
  pends now land). Open: H745 dual-core as phase 2 (HSEM sync,
  `set_fp_dp2` analogue owed), H7 COMP1's own model (seats differ
  from WB COMP), MDMA linked-list/HW-request modes.

## Timers and PWM

Advanced/general-purpose/basic timers tick at the programmed rates with
capture/compare, one-pulse, combined PWM and encoder modes modelled at
register level; outputs are tapped so timer-driven waveforms (buzzers,
servo pulses, PWM LED/motor drive) reach the connected components. Evidence:
`stm32f4-components.spec.js` cells `gpio-out1`/`gpio-out2` (TIM3 1000 Hz
buzzer tap, servo bitbang angle ≈90°), `motor-drivers` (5/5).

BDTR is stored on TIM1/TIM8 and its MOE/AOE/BRK output gating is
honoured; dead-time *insertion* into complementary tapped waveforms
is not applied (the tapped duty law is the programmed compare law).

Basic timers TIM6/TIM7 and watchdogs (IWDG/WWDG) are modelled; end-to-end
counter-timing proofs are in the sweep's clock cells
(`stm32f4-components.spec.js` logic/clock cells). The prescaler divides by
PSC+1 (silicon law, engine `66c405f`) — no prescaler perf caveat remains.

## GPIO, EXTI and pin-level observables

GPIO banks A–K (F429) with MODER/OTYPER/OSPEEDR/PUPDR storage, LCKR
pin-configuration lock sequence with per-pin config freeze (AGENTS.md
§37), EXTI edge/level lines (wired to the NVIC; facade `onExtiEdge`
probe), and host-driven input injection for interrupt sketches
(`gpio_set_input`, the clickable input pins in the console). The
Ethernet MII/RMII pin voltages are observable in the model: TX_EN,
CRS_DV, RXD0/RXD1, COL (stretched across a collided TX) and MDIO/MDC
idle levels follow the paced TX/RX windows (`eth_pins_test`,
AGENTS.md §29 round 7). Evidence: `exti_test` matrix entries,
`eth_pins_test` (f429), mock-consumer GPIO pins.

## DMA

Both DMA controllers (16 streams total across the family) model
channel/stream request mapping, circular and double-buffer modes
(CT tracking), FIFO thresholds with FEIF/TEIF error semantics, and
the completion-latching contract firmware polls (TCIF/HTIF latched
on guest LISR/HISR reads; AGENTS.md §§12/38). Sync mem-to-mem drains
inline in the core; peripheral streams stage through the driver.
Evidence: `comprehensive_test` DMA sections, `gap10_dma` firmware
(matrix ALL3), `site/test_dma.mjs`, mock-consumer DMA pins.

## ADC and DAC

ADC1 only on F401/F411 (their single ADC), ADC1–3 on F407/F429 (12-bit,
all channels on the package pins) convert the voltage the
simulator applies to each pin; continuous/DMA conversions read back through
the same path real firmware uses. Evidence: `analog1` (ldr, soil, NTC×2,
slide-pot, joystick, photoresistor), `analog2` (incl. MQ2 gasLevel), solo
`stm32f4-adc` — all PASS on DISCO_F407VG. Dual/interleaved ADC modes
are modelled with the silicon dual-latch hold (CDR pair reads one
latched conversion set; AGENTS.md §34) — engine-proven, sweep cell
pending alongside the injected/watchdog note below. Solo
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
underrun latches DMAUDR and holds DOR — native pins in `dac.rs`). Proof:
engine firmware cells — `firmware/dac_demo` + `firmware/gap10_dac` in the
board matrix (f429 + F407VG/F407VE board-matrix entries, all passing) plus the standalone A3 cell `site/test_dac_e2e.mjs`
(wt-fix-a). Matrix ✅ on those cells.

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
  SMBus support includes General Call (ENGC), ALERT response address
  (harness-armed) and ARP allocation answers at the model level with
  no registered device needed, and the I2C slave role (OAR1/OAR2
  own-address match, RXNE/TXE staging, STOP) is modelled (§38).
- **SPI master and slave** with per-tap index demultiplexing: each registered device
  tap carries an index in the tap event stream so simultaneous devices on
  one bus each receive only their own bytes (see Build and mirror for
  the current merged build). Evidence: `spi1` (Nokia 5110 framebuffer fill),
  `spi3-readback` (SD raw commands, MCP3008 value present),
  SD-over-SPI in `stm32f4-sd.spec.js`. Slave mode is NSS-gated with
  DR-preload/MISO shifting (`spi_slave_clock`), the hardware CRC
  engine (CRCPR/CRCERR, mock-pinned) is modelled, and the TI frame
  format is register-stored with its FRE error flag (SS-pulse framing
  itself is not simulated). Engine-side synchronous device models
  (SD card, SPI NOR/QSPI flash, `SpiRegFile` for MFRC522/CC1101/NRF24)
  answer in-transfer, so single-step register readbacks are exact at
  any step cadence.
- **USART/UART** feed the board Serial port and TX/RX taps at the
  programmed baud divider; Serial output is the primary verdict channel
  of every sweep cell. Instances per chip: USART1/2/6 on F401/F411,
  USART1/2/3 + UART4/5 + USART6 on F407/F429 (SVD-verified). Beyond the
  plain async path the model covers modem flow control (CTS gating),
  LIN break detection, Smartcard T=0 NACK retry, IrDA pulse envelope,
  single-break send (SBK), IDLE-line latch and parity/framing-error
  injection (mock-consumer USART groups, AGENTS.md §§35–37).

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

Beyond DHCP/TCP/HTTP the MAC model covers the full F4 Ethernet spec
(engine `eth_feat_test` 9-phase suite + `eth_pins_test`, AGENTS.md
§29): a DP83848-style PHY/MDIO peer (autonegotiation restart, forced
modes, live link/MDIOBUSY semantics), TX checksum-offload insertion
and RX checksum status in descriptors, accept filtering (perfect-match
slots with byte masks, CRC32 hash, broadcast/multicast/promiscuous,
VLAN tag gate with invert, IEEE-1588 PTP with addend drift correction,
target-match IRQ and TX/RX timestamp snapshots, PPS counter + PB5 pin
level), wake-on-LAN (magic packet and CRC wakeup-frame filters, PWRDWN
receiver gating), TX/RX wire pacing, collision/deferral/carrier-loss
reporting (EC/CC/DB/NC descriptor bits), SYSCFG MII/RMII media select,
and MAC loopback. `firmware/lwip_demo` additionally proves a real
LwIP (NO_SYS raw API + BSD-socket shim) DHCP/DNS/TCP-echo/
TCP-server/UDP-echo stack end-to-end through netsim.

## SD card

- **SPI mode**: raw command/response (`SD_R0:1/R41:0/R17:0/TOK:FE`) and the
  block-device path work (`spi3`, `stm32f4-sd.spec.js`). The Arduino
  SD-FS path (`SD.begin` + file read, `hello sd world`) works after the
  runner stopped attaching a phantom CS tap (`cs: null` for the
  engine-side SD model): `stm32f4-sd-fs.spec.js` PASS. (Before that fix the
  guest hung forever after `FS_READY` — reproduced at 60 s and 240 s
  windows; it was a runner wiring bug, not a guest or silicon issue.)
- **SDIO mode**: the host model is deep and guest-proven — width-scaled
  data timing (`data_cost`: 4-bit beats 1-bit, DTIMER/overrun/CRC faults
  latched at completion), ACMD sequencing, and a full CMD17/CMD18 read +
  CMD24 write round-trip through a driver-bound card image (`sdio.rs`,
  native pins; firmware `firmware/gap10_sdio`, `SDIO GAP10 OK` in the
  board matrix ALL3, `site/test_sdio_guest_roundtrip.mjs`, AGENTS.md
  §§35–38). Matrix ✅ on those engine cells. (The in-app sweep still
  exercises SD cards over SPI mode; that is a coverage-route choice, not
  an SDIO capability gap.)

## USB

USB OTG FS device mode is modelled and proven: reset/enumeration/EP0
control transfers at register level; engine self-test
`firmware/usb_cdc_test` enumerates and echoes cleanly (`site/test_usb.mjs`
on F407, board-matrix usb entries on f401/f429, HS mock `t_usbhs`).
The former in-app ENUMDNE stall is fixed engine+runner-side: the drain fix
`707bdc8` (usbhost script drained per frame call) plus the frontend runner
port; ENUMSPD handling is verified-correct. In-app sweep re-verification
via the frontend mirror commit `12bca45a` is the remaining frontend-lane
confirmation (engine+runner fix landed — see Known limitations #1).

HID and MSC class branches are now covered engine-side:
`firmware/usb_hid_test` (boot keyboard: report descriptor,
SET/GET_PROTOCOL + SET/GET_IDLE, interrupt-IN reports, STALL round-trip)
and `firmware/usb_msc_test` (BOT: INQUIRY / REQUEST SENSE / READ
CAPACITY(10) / READ(10) with CSW tag+residue checks) both PASS their node
probes (`.pw-scratch/probe_usb_hid.mjs`, `probe_usb_msc.mjs` — byte-exact
descriptor and data checks), and the in-browser host script
(`site/usbhost.js` kind branches) mirrors both sequences for the
`usb_hid_test`/`usb_msc_test` console presets. The frontend runner ports
(FE-C Patch C) apply the same phases once the B7 lane lands them.

The model also covers the OTG_HS instance in FS mode (IRQ 77, own
window, HS ENUMSPD `00` — verified against RM0090 Rev 23, AGENTS.md
§§31/52-round-2), ULPI PHY rate reporting (480 Mb/s HS / 12 Mb/s FS
in GUSBCFG + scope probes), SOF generation (1 kHz FS, 8×125 µs
microframes + EOPF on HS), VBUS sensing (`usb_set_vbus`:
BSVLD/SEDET/SUSPSTS), and internal-DMA byte accounting
(`usb_dma_progress`). Bus reset preserves firmware-programmed core
config (masks/FIFO sizes/EP MPSIZ); only CSRST full-wipes. **USB host
mode (minimal slice)**: FHMOD exposes the host register window
(HPRT0 port reset/enable/connect sequence, HAINT + per-channel
HCCHAR/HCINT/HCTSIZ/HDMA for 12 channels) with harness-driven
completions (`usb_host_attach`/`usb_host_in_data`/`usb_host_take_out`/
`usb_host_stall`, whole-blob semantics mirroring device mode; 6
native pins, device mode byte-identical when FHMOD=0). Still absent
by design: HNP/SRP session negotiation, periodic/isochronous
scheduling, split transfers, a guest-RAM DMA engine (HDMA register
stores only), and HS-instance host mode (FS block only).

## LTDC, DMA2D and F429 LCD

The F429's LTDC + FMC display path drives the simulator's LCD component:
`stm32f4-variant.spec.js` LTDC cells PASS on F429ZI (framebuffer 64×32,
lit pixels 2047); the FSMC framebuffer tap likewise PASSes on
F429/F407/F407VE in-app (simulator-side model, works on F407 silicon
without an LTDC block). The F429-only DMA2D/Chrom-ART accelerator is
proven engine-side (`dma2d.rs`: R2M/M2M/PFC/blend with pure
`convert_px`/`blend_px`, 6 native tests; firmware `firmware/dma2d_test`,
`=== DMA2D Test: done ===` board-matrix entry on f429,
`site/test_dma2d.mjs`). Matrix ✅ on those cells.

Touch verdict: **there is no touch block in LTDC silicon** — the LTDC
peripheral has no touch controller. The DISCO_F429ZI panel's touch is an
external FT5336 capacitive controller on I2C, so touch support is
board-level frontend component work over the I2C taps (as with the other
I2C devices), not an LTDC engine feature. It is wired end-to-end on
F429ZI: the frontend FT5336 component image mirrors into the engine
I2C regfile at 0x38 (runner tap-exclusion + drain mirror), verified by
`stm32f4-ft5336.spec.js` (press/release decode X/Y on engine v102).

JPEG: **no covered chip has JPEG silicon** (the JPEG codec is an
STM32H7-class peripheral) — the matrix row is N/A on every variant.
(The DCMI camera pipeline's JPEG word-packing is a data-format option for
camera bytes, not a codec.)

## DCMI camera interface and I2S/SAI audio

**DCMI** (F407/F429 silicon; absent on F401/F411): the full camera
pipeline is modelled — VSYNC/LINE/FRAME/ERR capture events, crop
window, JPEG word-packing, FIFO with overrun semantics, IRQ 78
(AGENTS.md §30). The host feeds complete frames via
`dcmi_feed_frame`; proof: `firmware/dcmi_test` (board matrix f429)
and `site/test_dcmi.mjs`.

**I2S/SAI audio**: SPI1/2/3 in I2S mode on every chip plus the SAI1
block on F407/F429. WAV-backed DMA audio in (checksum-exact),
I2S TX capture out (speaker sink with a bounded FIFO; frame formats
Philips/MSB/LSBJ, slot widths and MCK are register-stored — the audio
datapath streams 16-bit samples, the format the proven firmware
uses), and the SAI register path (`i2s_sai_test`, board matrix f429; F401/F411
expect-fail — no SAI silicon there). Evidence: `site/test_audio.mjs`,
`site/test_audio_play.mjs`, `audio_test`/`audio_play_test` matrix
entries (AGENTS.md §12).

**QUADSPI**: modelled at `0xA0001000` (indirect + AHB memory-mapped
reads from a driver-registered flash image, AGENTS.md §38) for
F412-class firmware completeness — **no covered chip (F401/F411/
F407/F429) has QSPI silicon**, hence the all-`—` matrix row.

## RTC and backup domain

The on-chip RTC is modelled (`rtc.rs`: time/date, alarms, wakeup timer,
timestamp capture, tamper with backup-register erase, smooth calibration)
including the VBAT backup domain: all 20 backup registers BKPR0–19 store
and read back (`rtc.rs` `bkp` array; tamper firing erases them like
silicon). Engine proof: `firmware/rtc_test` (`RTC test done`, board matrix
ALL3, `site/test_rtc.mjs`); alarms proven via the `deep_sleep_demo`/
`standby_demo` low-power firmwares (RTC-alarm wake, matrix with
`lowpower: true`); BKP storage + tamper-erase native pin `bkpr_storage_and_tamper_erase`
in `rtc.rs` tests (cargo-verified). Matrix ✅ on those cells. This is
distinct from the external DS3231-over-I2C device tap, which has its own
sweep cells via the I2C component bridge.

## RNG and CRC

CRC exists in silicon on all five chips; RNG only on F407VG/F407VE/F429ZI
(the F401/F411 Keil SVDs carry no RNG block — reads are benign-0 there,
pinned as the absent-silicon signature by `test_crc_rng_e2e.mjs`).
Both are proven engine-side (matrix ✅ on the cells above):

- **RNG** (`rng.rs`, F407/F429 silicon): host-entropy pool
  (`rng_seed_entropy` FIFO, one word per regeneration; SECS reports
  LCG-fallback when the pool drains, AGENTS.md §31). Proof:
  `comprehensive_test` RNG section (board matrix), native tests,
  mock-consumer `t_rng`, and `site/test_crc_rng_e2e.mjs` (per-chip
  seeded FIFO order + SECS transitions; F401/F411 assert absent).
- **CRYP** (F407/F429 silicon): the AES/DES/TDES crypto processor is
  register-modelled (key/IV/DIN/DOUT, ECB/CBC, 128/192/256-bit AES,
  DES/3DES). Proof: `comprehensive_test` CRYP section with exact
  ciphertext vectors (AES-128 ECB/CBC), `crypto_test`/`crypto_deep_test`
  matrix entries, mock-consumer pins. Absent on F401/F411 (matrix
  expect-fail entries encode exactly that).
- **HASH** (F407/F429 silicon): MD5/SHA1 hardware hash with HMAC
  (FIPS-198) support. Proof: `comprehensive_test` HASH section
  (exact MD5 HR vectors), `crypto_test` matrix entries on
  F407VG/F407VE/F429ZI, mock-consumer `t_hash` pins.
- **CRC** (`crc.rs`): register-level CRC unit with the standard polynomial
  data path. Proof: `comprehensive_test` CRC section with the exact
  vector `0xA695C4AA` for `"1234"` (`firmware/comprehensive_test/main.c`),
  mock-consumer CRC pins, and the native pin `crc32_word_reset_and_idr`
  in `crc.rs` tests (cargo-verified).

## Internal FLASH

Program/erase with NOR 1→0 semantics while unlocked, sector protection
(WRPERR/PGSERR/PGAERR), option-byte lock state machine (OPTLOCK),
read-protection levels (RDP L0/L1/L2), and mass-erase busy windows
(AGENTS.md §§35–36). Proof: `flash_test` (sector program/erase
round-trip, native + node), mock-consumer FLASH pins.

## Clocks and power

HSE/HSI/PLL clock-tree programming is honoured by the timers/UART baud
dividers, including RCC clock-failure injection (harness-forced HSI
failure paths, AGENTS.md §34) and the PWR regulator-voltage scaling
settle windows with the F429 overdrive/under-drive handshake
(ODEN→ODRDY/ODSWRDY, §30). Per-chip DBGMCU IDCODEs are served from
the SVD map (DEV_ID F401 0x413 / F411 0x423 / F407 0x413-class /
F429 0x431 — see `init_svd_chip`, §38). Low-power modes **are modelled**: WFI/WFE sleep, STOP and STANDBY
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
**Per-variant pace verdicts (measured 2026-12-12, this host):** the
pace gate itself is proven exact where the engine has headroom (F407
above). For the blinky-class stack-counter shape the live loop is
pace-invariant at the environment ceiling (~73 MIPS live; loop-stopped
steady ~69–71 MIPS with sporadic governor-boosted runs to ~276 MIPS on
this powersave-governor box): F401 (84M) therefore sustains ~0.87x of
any pace setting live here, F411 (100M) ~0.72x, F429 (180M) ~0.40x —
even boosted, the F429 2x target (360 MIPS) exceeds the observed
engine ceiling for this shape (~276 MIPS). Delay/TB-leaf shapes are
unaffected (F407 1.94x warm measured). Sustained 2x on F401/F411
needs a performance-governor host; F429 needs higher TB share.

**Engine speed (page-side, the acceptance metric).** The shipped loop
translated-block path with inline MMIO device service measures ~95 page
MIPS on `eth_http` (AGENTS.md §46); the run-length gate reduction
(5000 → 600) lifted the page probe to ~170–179 MIPS and live throughput to
~87 MIPS / ~72 HTTP rounds/s (AGENTS.md §48), with further interpreter
fusions for blinky-class delay loops (~287–301 page MIPS, §49) and
Arduino delay paths (~12x, §51). Node numbers are diagnostic only and are
not quoted here as results.

**RAM.** Measured engine-side (sub-agent D audit, 2026-12-12): fresh
process per firmware — idle Δ ≈ +38 MB over the Node/V8 baseline,
running flat (+4–6 MB over 20M instructions; eth_http flat over 4
rounds), JS heap ~8.5 MB, all tap queues drain to 0, no unbounded
retention path found (audio FIFO cap + VecDeque tap queues `fad6581`,
page speaker queue capped, UART append de-quadraticed to a rope).
Engine-process totals ~100 MB sit far under the ≤512 MB engine-idle
budget; the in-app ≤2 GB page budget and the 1024 MB per-cell
renderer watchdog (baseline 1,050–1,160 MB renderer-only during
compile, tree peaks measured 1.3–1.7 GB in the first resumed cells)
remain frontend-lane verification — see
`OPENHW-INTEGRATION-STATUS.md` Blockers.

## Known limitations and remaining work

1. **USB CDC enumeration in the browser runner — RESOLVED (engine+runner),
   in-app re-verification pending (frontend lane).** Was: guest ENUMDNE
   stall (`stm32f4-usb.spec.js`), pre-existing on the base tree; root cause
   was the guest's ENUMDNE poll budget (~14M instructions) expiring against
   the runner's burst framing delay. Fixes landed: engine drain fix
   `707bdc8` + frontend runner port; ENUMSPD verified-correct. Remaining
   step is the in-app sweep re-run via frontend mirror commit `12bca45a`
   (frontend-lane confirmation, not an engine gap). (HID/MSC host
   descriptor branches remain frontend `usbhost` work.)
2. **Ethernet RX on F429ZI / F407VE — RESOLVED.** Was: TX and link-up
   worked, DHCP Discover repeated, gateway replies never reached the guest
   (`stm32f4-eth-gateway-429.spec.js`, `stm32f4-eth-gateway-ve.spec.js`).
   Root cause was the frontend gateway dead default port (`5099 → 5030`,
   `9f250f81`), not the engine: DHCP SUCCESS now verifies in-app on
   F407VG/F429ZI/F407VE (chain10, `OPENHW-INTEGRATION-STATUS.md`). See the
   Ethernet section.
3. **DHT22 on F429ZI reads NaN** (`timing-dht` in
   `stm32f4-variant.spec.js`); F401/F411/F407VE read 24.00 °C / 50.01 %
   correctly. **Engine ruled out**: TIM names/bases and CNT/SysTick
   behaviour are bit-identical on the F407 and F429 maps (parity cell,
   sub-agent A) — the delta is frontend runner slice cadence/pin/clock
   mapping, outside this tree.
4. **Multi-device I2C reads — engine FIXED, frontend re-verify
   pending.** Cross-device RX contamination (slave B receiving slave
   A's chunk leftovers) is eliminated by per-address RX queues +
   facade demux (`d0ac24a`); proof cell reproduces pre-fix and passes
   post-fix at 20k and 100k cadences (20 runs each). Remaining:
   in-app `i2c1`/`i2c3` re-verification after the frontend mirror
   update (BMP180 UT intermittence and ADXL345 empties were this
   same class); MPU-6050 wake-gate fix `9627ea0` is integrated in
   the emulator worktree.
5. **F401/F411 combined bus sketch** (Wire+SPI+SD+HX711+DS1307 in one
   sketch) dies before first serial output in `stm32f4-variant.spec.js`;
   Wire-only and SPI-only stage sketches pass (`stm32f4-bus-bisect.spec.js`).
   Engine side proven innocent (combo cell: SPI flash + extra taps +
   I2C slave coexist, JEDEC/program/erase intact — sub-agent A).
   Remaining: frontend `PC6`→`PC_6` compile-fix re-verify (`cf765de3`)
   and the F429 runtime Wire hang after `VB_RDY` (frontend runner).
6. **SD-FS history**: fixed (see SD card). Both SPI-mode and SDIO SD
   paths are guest-proven (see SD card); no SD item remains open.
7. **RAM behaviour**: profiling complete (see Speed above) — tap
   queues drain to 0, engine idle Δ ≈ +38 MB, no retention leak found
   engine-side. Remaining: the in-app constrained-heap verification
   against the frontend ≤512 MB / ≤2 GB budgets (frontend lane) and
   pace quiet-window cells (limitation #9).
8. **NRF24 frontend adoption**: engine synchronous-regfile framing for
   NRF24-class SPI devices landed (`4239d04`); adopting it in the
   frontend components is frontend-lane work.
9. **Flash ART fetch stalls + oscillator tolerance — ART-lite
   implemented.** The interpreter fetch path tracks 128-bit flash
   lines (buffered/prefetched hits free; a miss charges the FLASH_ACR
   LATENCY wait-states into the cycle clock — ICEN/DCEN/PRFTEN stored,
   ACR mirror-published with no slot borrows on the fetch path), and
   `set_clock_ppm` scales cycle publication (SysTick/timers/RTC/DWT
   uniformly; instruction accounting and pace stay exact). Defaults
   are bit-identical to before (LATENCY=0, ppm=0). The Cortex-M7 I/D
   cache model now exists opt-in (see Cache section; off by default,
   TB declines while on). Still simplified: TB-translated execution
   pays no fetch stalls, fused paths charge only their entry fetch.
10. **RCC Clock Security System — RESOLVED.** HSE alive→dead failure
    with HSEON+CSSON latches CIR.CSSF and pends the RCC interrupt
    (IRQ5) when CSSIE is set (incl. enable-after-latch); CSSF is w1c
    via CIR and survives HSE re-enable; no CSSF when CSSON/HSEON is
    off; the HSI fallback behaviour is unchanged (8 native pins +
    mock-consumer `t_rcc` extensions).
11. **TIM dead-time insertion — RESOLVED.** DTG decoding (all RM0090
    ranges) now narrows both complementary pulses by DT (clamped ≥ 0)
    in every tapped pulse/duty computation, with MOE gating on the
    probes (`tim_pwm_pulse_us`/`tim_pwm_pulse_us_n`, facade
    `timPwmPulseUs`/`timPwmPulseUsN`); native pins cover the decode
    table, both-pulse narrowing and DTG=0/CCxNE=0 invariance. Still
    simplified: no cycle-accurate OCx/OCxN pin waveform (probes report
    pulse widths), and raw-CCR JS probes (`components.js` Pwm) don't
    apply DT — complementary consumers should use the facade getters.
12. **MCO clock outputs — RESOLVED.** MCO1 (PA8) / MCO2 (PC9) pin
    levels follow the RM0090 select/prescaler law from the shared
    instruction clock, observable in GPIO IDR when the pin is AF0-muxed
    (mux-gated mirrors; `mco_level(n)` scope probe). Nominal source
    rates are approximations documented in code; USB host mode is
    covered by the minimal slice in the USB section.
13. **Pace@2x on F401/F411/F429 (blinky-class) is environment/engine-
   bound, measured**: quiet-window live ratios are pace-invariant at
   the ~73 MIPS live ceiling (F401 ~0.87x of setting, F411 ~0.72x,
   F429 ~0.40x); loop-stopped peaks ~276 MIPS when the governor boosts.
   F407 pace ratios are fully proven (see Speed). Closing F429@2x
   (360 MIPS) needs higher TB share on this shape, not gate tuning.
   Timers' prescaler carries no perf caveat — PSC+1 fixed in
   `66c405f`.

## Debug, loaders and host API

**Debug (honest shim).** There is no SWD/JTAG DP/AP and no
breakpoint/watchpoint fabric (FPB/ETM/TPIU stay unmapped-benign);
DBGMCU freeze bits are a queryable state the timers/watchdogs/I2C
consult in their advance paths (no debugger exists here to halt
against);
what exists is the live-file surface: JTAG IDCODE and SWD register
reads return the model's real values (`facade` `swdRegRead`/
`jtagIdcode`), ITM port-0 stimulus reaches the UART console when
TCR.ITMENA + TER[0] are set (a debugger-disconnected target, exactly
like silicon with no trace probe), and the driver exposes
`faultInfo`/`takeFault` plus a PC trace (`cli --verbose`). Faults are
loud (exact pc/opcode), never silent.

**Firmware loading.** `.bin` (raw flash at 0x08000000), Intel `.hex`,
`.elf` (PT_LOAD flash/RAM segments preloaded + symtab symbols) and
`.map` (symbols only) via `site/loaders.js`; SP/PC always come from
the image's own vector table on every chip.

**Host facade.** `STM32F4.create({chip, firmware, spi, i2c, …})`
(`site/stm32f4.js`, AGENTS.md §19) drives firmware like a real chip
(GPIO/USART/SPI/I2C/DMA with onByte/onTransfer and per-device tap
demux, CAN/TIM/DMA event polls, display scanout) — the same engine
path the console and Node tests use.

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
  `5c13f2fd9ee2776e40fb6490a0abe1abc52d043a652de1e4a8b3a4ad9ac17f1a`,
  facade `stm32f4.js` sha256
  `7aa559fe24cf55ae4e73f27b0dad66bfe8effc04445b997d297864f89b35f768`
  (I2C clock-stretch `514b5f9`, START address encoding `c2a5f15`, SPI
  tap-index demux, per-address I2C RX queues + demux, SpiRegFile,
  bus-reset config preservation; build now also includes TIM prescaler
  PSC+1 `66c405f`, NRF24 framing `4239d04` and the USB reset split
  `9f215b6` — sha regenerated at final merge rebuild; exact values to be
  filled by main). **Pending re-mirror:** copy this
  build byte-identically into the three frontend locations above and
  verify hashes there (frontend-lane work; the usbhost.js cadence fix
  `707bdc8` likewise needs porting to any forked copy).
- Engine self-tests: `cargo test` in `stm32-periph-wasm` (314 passed
  single-threaded at the merge) plus the owner node tests
  (wire/regfile/spi_sd_arduino).
