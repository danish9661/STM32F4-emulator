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
(Nucleo-64) and STM32H743ZI (Nucleo-144) and STM32H745ZI (Nucleo-144, dual-core) and STM32F103CB (Blue Pill pilot). The newer columns carry the
same ✅ bar as the F4 columns (firmware cell, matrix entry, native pin
or mock check, cited in their sections below); red ✗ marks silicon that
is present but whose seat/model is not yet correct (wrong-seat claims
and missing models are itemised per chip below).

## Support matrix

<!-- chip-matrix:begin -->
| | F407VG | F401CE | F411CE | F407VE | F429ZI | F746ZI | WB55RG | G474RE | F207VE | L476RG | F303RE | H743ZI | F103CB | H745ZI |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| CPU | Cortex-M4 @168 MHz | Cortex-M4 @84 MHz | Cortex-M4 @100 MHz | Cortex-M4 @168 MHz | Cortex-M4 @180 MHz | Cortex-M7 @216 MHz | Cortex-M4F @64 MHz + Cortex-M0+ @32 MHz | Cortex-M4F @170 MHz | Cortex-M3 @120 MHz | Cortex-M4F @80 MHz | Cortex-M4F @72 MHz | Cortex-M7 @480 MHz|Cortex-M3 @72 MHz| Cortex-M7 @480 MHz + Cortex-M4 @240 MHz |
| **Buses and networking** | | | | | | | | | | | | | | |
| GPIO · EXTI timers · watchdogs | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| I2C master | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| SPI master | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| SWPMI (single-wire protocol master) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | ✅ | N/A | ✅ |
| USART/UART | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| CAN (bxCAN/FDCAN) | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| Ethernet MAC | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | ✅ | N/A | N/A | ✅| N/A| ✅ |
| USB OTG FS (device) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A| ✅ |
| UCPD (USB-C PD controller) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A |
| USB device, F1-style (CNTR/ISTR/PMA; WB55 + F103) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A|✅| N/A |
| SD card over SPI | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| SDIO/SDMMC host | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | N/A | ✅| N/A| ✅ |
| DCMI camera interface | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | N/A | ✅| N/A| ✅ |
| FSMC/FMC bus + framebuffer tap | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A| ✅ |
| LTDC display (silicon) | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| LTDC touch (FT5336 over I2C, board-level) | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A| N/A |
| I2S/SAI audio | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅| N/A| ✅ |
| **Timing and analog** | | | | | | | | | | | | | | |
| Timers / PWM (capture+compare) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| ADC (12-bit, DMA) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| DFSDM (sigma-delta ADC interface) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | ✅ | N/A | ✅ |
| DAC | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅| N/A| ✅ |
| VREFBUF (voltage reference buffer) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | N/A | ✅ | N/A | ✅ |
| **Compute, graphics and RTC** | | | | | | | | | | | | | | |
| FPU (single-precision VFPv4-SP) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅| N/A| ✅ |
| DMA2D / Chrom-ART | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| JPEG codec | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| QUADSPI | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | N/A | ✅| N/A| ✅ |
| RTC + backup domain (20× BKPR) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| **Security and integrity** | | | | | | | | | | | | | | |
| CRYP (AES/DES/TDES; WB55 = AES only) | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | N/A | N/A| N/A| N/A |
| HASH (MD5/SHA1 + HMAC) | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A| N/A| N/A |
| FIREWALL (partition/proxy) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A |
| CRC | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| RNG | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅| N/A| ✅ |
| DMA (ADC/SPI/USART streams) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| DMAMUX (DMA request multiplexer) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | ✅ | N/A | ✅ |
| Internal FLASH (program/erase, RDP/OPT) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|✅| ✅ |
| CEC | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| SPDIFRX | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| LPTIM (low-power timer) | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | N/A | ✅| N/A| ✅ |
| COMP (analog comparator) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A| ✅ |
| OPAMP (operational amplifiers) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | ✅ | ✅ | ✅ | N/A | ✅ |
| IPCC (inter-processor comms, WB55 dual-core) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A| N/A| N/A |
| HSEM (hardware semaphore, WB55 dual-core) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| PKA (public-key accelerator, WB55) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A| N/A| N/A |
| CORDIC (trigonometric accelerator) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A |
| FMAC (filter accelerator) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A |
| HRTIM (high-resolution timer) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | ✅| N/A| ✅ |
| MDMA/BDMA (H7 DMA engines) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅| N/A| ✅ |
| LCD glass controller (WB55) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | N/A | N/A| N/A| N/A |
| TSC touch-sense controller (WB55) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | N/A| N/A| N/A |
| CRS clock-recovery (WB55) | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | N/A | ✅| N/A| ✅ |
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
  JPEG codec is modelled on H743ZI/H745ZI (baseline encode+decode, PIL
  cross-validated) and N/A elsewhere
  (N/A-by-silicon; verified against the F746 and WB55 SVDs — neither chip
  has a JPEG codec).

## Chips

| Chip | CPU | Memory | Notes |
|------|-----|--------|-------|
| STM32F407VG | Cortex-M4F @168 MHz | 1 MB flash, 128 KB + 64 KB SRAM | Ethernet MAC, CAN ×2, USB OTG FS+HS, SDIO, DAC, RNG, CRC. DISCO_F407VG board (primary sweep host): Serial = USART2 (PA2/PA3), I2C1 = PB6/PB7, SPI1 = PA5/PA6/PA7. |
| STM32F401CE | Cortex-M4F @84 MHz | 512 KB flash, 96 KB SRAM | No CAN, no Ethernet, no DAC, no LTDC. BLACKPILL_F401CE. |
| STM32F411CE | Cortex-M4F @100 MHz | 512 KB flash, 128 KB SRAM | No CAN, no Ethernet, no LTDC. BLACKPILL_F411CE. |
| STM32F446RE | Cortex-M4F @180 MHz | 512 KB flash, 128 KB SRAM | CAN ×2, DAC, DCMI, FMC, QUADSPI, SAI ×2, USB OTG FS+HS; no Ethernet/LTDC/RNG/CRYP/HASH. FMPI2C/SPDIF_RX/HDMI_CEC present but unclaimed (benign-0). Nucleo-64 (PA5 LED, USART2 VCP). DEV_ID 0x423 assumed (RM0390). |
| STM32F412CE | Cortex-M4F @100 MHz | 512 KB flash, 256 KB SRAM | CAN ×2, RNG, QUADSPI, DFSDM, SPI5, SDIO; no DAC/DCMI/Ethernet/LTDC/CRYP/HASH. I2C4 present but unclaimed (benign-0). BlackPill (PC13 LED, USART1). DEV_ID 0x422 assumed (RM0409). |
| STM32F417IG | Cortex-M4F @168 MHz | 1 MB flash, 128 KB SRAM + 64 KB CCM | F407 silicon + GPIOI/J/K: Ethernet MAC, CAN ×2, DAC, DCMI, CRYP/HASH/RNG; no LTDC/DMA2D/SAI/QUADSPI. Generic (USART1). DEV_ID 0x413 (shared with F405/F407). |
| STM32F407VE | Cortex-M4F @168 MHz | 512 KB flash, 128 KB + 64 KB SRAM | Ethernet MAC, CAN ×2, USB OTG, SDIO — same peripheral set as F407VG at smaller flash/SRAM. BLACK_F407VE. |
| STM32F429ZI | Cortex-M4F @180 MHz | 2 MB flash, 256 KB SRAM (192 KB main + 64 KB CCM) | Ethernet MAC, CAN ×2, USB OTG, SDIO, **LTDC** + Chrom-ART, RNG, CRC. DISCO_F429ZI. |
| STM32F746ZI | Cortex-M7 @216 MHz | 1 MB flash, 320 KB SRAM | Ethernet MAC, CAN ×2, USB OTG FS+HS, SDMMC, QUADSPI, **LTDC** + DMA2D, CEC, SPDIFRX, LPTIM, RNG, CRC, CRYP, HASH. Nucleo-144 (PB0 LED). Runs on the shared M4F decoder (full ARMv7E-M subset the compiler emits; no cache maintenance modelled — see Cache section). |
| STM32WB55RG | Cortex-M4F @64 MHz + Cortex-M0+ @32 MHz | 512 KB flash (CM4), 256 KB SRAM shared | Dual-core (CM0+ strict mode, second interpreter on shared memory). IPCC, HSEM, PKA, COMP, LPTIM ×2, LPUART1, QUADSPI, F1-style USB device, AES ×2 (no CAN/Ethernet/LTDC/DAC silicon). Nucleo-64 (PB5 LED). |
| STM32G474RE | Cortex-M4F @170 MHz | 512 KB flash, 128 KB SRAM | HRTIM/CORDIC/FMAC/UCPD/OPAMP/VREFBUF/DMAMUX modeled (native pins); FDCAN + DAC1-4 ✅ per matrix. Nucleo-64 (PA5 LED, USART2 VCP). |
| STM32F207VE | Cortex-M3 @120 MHz | 512 KB flash, 128 KB SRAM | ~95% F4 library carries over unchanged (71/71 SVD entries covered; no CRYP/HASH on F207). No FPU/MPU silicon (core slots inert). DEV_ID 0x411 datasheet-sourced. PD12 LED (F207-EVAL). |
| STM32L476RG | Cortex-M4F @80 MHz | 1 MB flash, 128 KB SRAM | LPTIM×2, LCD/TSC/CRS/COMP carried over; SWPMI/OPAMP/DFSDM/VREFBUF/FIREWALL modeled (native pins); AES = CRYP ✅ per matrix. Nucleo-64 (PA5). |
| STM32F303RE | Cortex-M4F @72 MHz | 512 KB flash, 64 KB + 16 KB CCM | Mixed-signal: COMP/OPAMP modeled (SYSCFG_COMP_OPAMP block); ADC/USB/FMC claimed per matrix. Nucleo-64 (PA5). |
| STM32H743ZI | Cortex-M7 @480 MHz | 2 MB flash, 128 KB DTCM + 512 KB AXI SRAM | DP-FPU on (fp_dp), caches opt-in. JPEG/MDMA/BDMA/FDCAN/HRTIM modeled (see matrix). Nucleo-144 (PB0, USART3 VCP). |
| STM32H745ZI | Cortex-M7 @480 MHz + Cortex-M4 @240 MHz | 2 MB flash, 128 KB DTCM + 256 KB SRAM1/2 + 512 KB AXI SRAM | Dual-core CM7+CM4 interpreter pair (`set_fp_dp2` gate for the CM4 core; console preset `h745_dual_test` — `h745_cm7` bank1 as CPU1 + `h745_cm4` bank2 as CPU2, marker `H745 HANDSHAKE OK`). |
| STM32F103CB | Cortex-M3 @72 MHz | 128 KB flash, 20 KB SRAM | F1 pilot (phase 1): shared decoder + M3 strict profile (`strict_cm3`), F1 GPIO/RCC layout variants, BKP + F1 RTC counter + AFIO models with live TIM remapping (see F103 pilot section). Blue Pill (PC13 LED). |
| STM32F469II | Cortex-M4F @180 MHz | 2 MB flash, 320 KB SRAM + 64 KB CCM | F429 silicon + QUADSPI + DSIHOST (SVD census: F429 + those two blocks, same bases). Ethernet, LTDC, DMA2D, CAN ×2, DAC, DCMI, CRYP/HASH/RNG. Discovery F469I (PG6 LED1). DEV_ID 0x434 (ST ll_system.h). No Arduino FQBN in core 2.12.0 (boards_entry.txt template only). |
| STM32F769II | Cortex-M7 @216 MHz | 2 MB flash, 384 KB SRAM | F746-class M7 with LTDC + QUADSPI + JPEG + Ethernet; CAN3/I2C4/SAI2 present but unmodelled (benign-0). Discovery F769I (PJ13 LED1). DEV_ID 0x451 (ST ll_system.h). No Arduino FQBN in core 2.12.0. |
| STM32H742II | Cortex-M7 @480 MHz | 2 MB flash, 128 KB DTCM + 512 KB AXI SRAM | SVD peripheral-identical to H743 (122 entries incl. JPEG — census pin); DP-FPU on (fp_dp). Generic (PB0 blinky convention). DEV_ID 0x450 (STM32H7_DEV_ID). Arduino GENERIC_H742IITX boots (UART4 Serial). |
| STM32H750VB | Cortex-M7 @480 MHz | 128 KB flash, 128 KB DTCM + 512 KB AXI SRAM | Small internal flash (external QSPI is the app image on real boards; QUADSPI mmap window models it). SVD merges Ethernet into one ETH block (Mac + DMA fallback claimed — census pin); CRYP/HASH silicon H743 lacks. WeAct Mini (PB0 convention). DEV_ID 0x450. |
| STM32G491RE | Cortex-M4F @170 MHz | 512 KB flash, 112 KB SRAM (usable) | G474-reduced die: no FMC/HRTIM/QUADSPI/I2C4/TIM5/ADC4-5/FDCAN2-3 silicon (66-entry SVD vs G474's 83). G4 seats by SVD content. Nucleo-64 G491RE (PA5 LED). DEV_ID 0x479 assumed (no local header pins it). |
| STM32F042F6 | Cortex-M0 @48 MHz | 32 KB flash, 6 KB SRAM | CANtact: ARMv6-M strict (`strict_cm0` — BL + DSB/DMB/ISB NOP carve-outs, restricted MRS/MSR). F0x2 SVD: bxCAN (plain "CAN" claim), USB FS device, DAC/CEC/TSC/CRS. RCC takes the F3 seat flip, DMA1 the F1 channel flip, GPIO BRR modeled, HSI48RDY composes in CR2. Arduino GENERIC_F042F6PX + bare-metal `m0_can` bxCAN loopback PASS (`test_m0_can.mjs`). DEV_ID 0x448. No LED_BUILTIN in variant. |
| STM32F072RB | Cortex-M0 @48 MHz | 128 KB flash, 16 KB SRAM | Nucleo-64 F072RB: same F0x2 map as F042 at Nucleo sizes. Arduino NUCLEO_F072RB boots full stack (test_arduino_boards). DEV_ID 0x448. |
| STM32G071RB | Cortex-M0+ @64 MHz | 128 KB flash, 32 KB SRAM (Arduino cap; 36 KB silicon) | Nucleo-64 G071RB: G0 RCC flip (RCC_CRRCR), DMA1/2 F1-channel flip (DMA_CCR1 names), LPUART1 claimed (Nucleo Serial), GPIO @0x50000000 (no GPIOE), DMAMUX/UCPD1/VREFBUF/COMP claimed, DMA2 present. Arduino NUCLEO_G071RB boots full stack. DEV_ID 0x460 ASSUMPTION. |
| STM32F030R8 | Cortex-M0 @48 MHz | 64 KB flash, 8 KB SRAM | Nucleo-64 F030R8: F0x0 map (no CAN/DAC/TIM2 silicon). Arduino NUCLEO_F030R8 boots full stack. DEV_ID 0x440. |
| STM32WB09KE | Cortex-M0+ @64 MHz | 512 KB flash @0x10040000, 64 KB SRAM | Nucleo-64 WB09KE (BLE): ARMv6-M strict (`strict_cm0`). App flash at 0x10040000 with erased-read ROM window below (trim table); PWRC wb0 flip (SR2 SMPSRDY), RCC WB flip via RFSWHSECR + wb0 HSIPLL compose, FLASH_CTRL claimed (CONFIG stores), plain "USART" IRQ8, DMA F1-channel flip, TRNG claimed, SYSTEM_CTRL DIE_ID. Arduino NUCLEO_WB09KE + GENERIC_WB05KZVX boot full stack (`test_arduino_boards`); no bare-metal matrix family (F4-seat demos). DIE_ID 0x120 (SVD reset, all WB0 parts). |
| STM32WB05KZ | Cortex-M0+ @64 MHz | 192 KB flash @0x10040000, 24 KB SRAM | Generic WB05 module: WB09 sibling (TIM2/16/17, SPI3, RNG spelling). Arduino GENERIC_WB05KZVX boots full stack (no LED_BUILTIN). DIE_ID 0x120 (SVD). |
| STM32F767ZI | Cortex-M7 @216 MHz | 2 MB flash, 512 KB SRAM | Nucleo-144 F767ZI: F746-class M7 + Ethernet/LTDC/DMA2D/JPEG/QUADSPI. ST SVD spells LTDC "LTCD" + Flash "Flash" (both claimed); DFSDM vectors SVD-driven. DSI/MDIOS present but unclaimed (benign-0). Bare F4-layout demos hang on the new-layout USART (ISR@0x1C) — faithful; Arduino NUCLEO_F767ZI boots full stack. DEV_ID 0x451 (ST ll_system.h). |
| STM32F765II | Cortex-M7 @216 MHz | 2 MB flash, 512 KB SRAM | Generic F765II (PX4 FMU-v5 target): F767 sibling minus JPEG/DSI silicon. ST SVD spells FLASH/LTDC/DBG/SPDIF_RX (all claimed, census pin `f765_map_claims_flash_ltdc_dbg_sdmmc`); RAM 512K flat silicon (DTCM+SRAM1+SRAM2; Arduino generic _estack caps at 384K, inside the record). Arduino GENERIC_F765IITX boots full stack (UART4 Serial, no LED_BUILTIN). PX4 FMU-v5 v1.18 boots on the F765 map with FRAM (SPI2/PF5) + SD peers to mkfs formatting, then HardFault panic-loops (§70 cadence family, all cadences tried) — nsh not reached, probe-only (no preset). DEV_ID 0x451 (ST ll_system.h F76x). |
| STM32F413ZH | Cortex-M4F @100 MHz | 1.5 MB flash, 320 KB SRAM | Nucleo-144 F413ZH / SPIKE Prime: CAN ×2, DAC ×2, DFSDM1/2 (SVD-driven vectors), SAI, QUADSPI, FSMC, SDIO, SPI5, AES+RNG; no Ethernet/LTDC/DCMI/HASH. FMPI2C/LPTIM present but unclaimed (benign-0). PB0 LED, USART3 VCP. DEV_ID 0x463 (ST ll_system.h). |
| STM32L432KC | Cortex-M4F @80 MHz | 256 KB flash, 64 KB SRAM | Nucleo-32 L432KC: L4 small die — MSI range in CR[7:4] + CSR MSISRANGE mirror, SDMMC + DFSDM claimed under generic SVD spellings, USB FS device, CAN1, DAC1, QUADSPI; no Ethernet/LTDC/DCMI/FSMC. PB3 LED, USART2 VCP. DEV_ID 0x435 assumed (RM0394, OpenOCD table). Arduino preset pins TB off (translated tick-poll hang in SystemClock_Config; interpreter proven). |
| STM32G431KB | Cortex-M4F @170 MHz | 128 KB flash, 32 KB SRAM | Nucleo-32 G431KB: G4 small die — FDCAN/CORDIC/FMAC/UCPD1 present but unmodelled (benign-0, G474 precedent); DAC1, SAI, USB FS device, AES+RNG; no Ethernet/LTDC/DCMI/FSMC/QUADSPI/HRTIM. PB8 LED, USART1 VCP. DEV_ID 0x468 assumed (RM0440, OpenOCD + ST Community). |
| STM32F405RG | Cortex-M4F @168 MHz | 1 MB flash, 128 KB SRAM + 64 KB CCM | Generic F405RG (Betaflight ecosystem): F407 platform minus LTDC/SAI/UART7-8/UART9-10 — Ethernet, CAN ×2, DAC, DCMI, CRYP/HASH/RNG, QUADSPI. SPI4/5/6 silicon present but the ST SVD omits their entries (benign-0). UART4 Serial, no LED_BUILTIN in variant. DEV_ID 0x413 (shared with F405/F407, RM0090). |
| STM32U575ZI | Cortex-M33 @160 MHz (ARMv8-M + TrustZone) | 2 MB flash, 768 KB SRAM | Nucleo board record (`v8m`+`tz` tiers S0–S4): NS `m33_blinky` boots (banner/tick/PA5 toggles, `site/test_m33.mjs`); GTZC/DCACHE blocks claim as storage (`gtzc.rs`, MPCBB GLOCK freeze modeled, watermark enforcement a documented store — attribution is SAU/IDAU in the core); hand-built S+NS SG-veneer fixture boots end-to-end (`site/test_m33_tz.mjs`: SAU config → BXNS entry → BLXNS/SG call → BXNS return). SEC_* SVD aliases unclaimed (benign-0). DEV_ID 0x483 assumed. |
| STM32U585AI | Cortex-M33 @160 MHz (ARMv8-M + TrustZone) | 2 MB flash, 768 KB SRAM | U575 sibling sizes/map — NS `m33_blinky` boots (`site/test_m33.mjs`). DEV_ID 0x483 assumed. |
| STM32H563ZI | Cortex-M33 @250 MHz (ARMv8-M + TrustZone) | 2 MB flash, 640 KB SRAM | Nucleo board record (`v8m`+`tz`): NS `m33_blinky` boots (`site/test_m33.mjs`); GTZC/ICACHE/DCACHE claim as storage. DEV_ID 0x485 assumed. |
| STM32H573 | Cortex-M33 @250 MHz (ARMv8-M + TrustZone) | 2 MB flash, 640 KB SRAM | H563 sibling sizes/map — NS `m33_blinky` boots (`site/test_m33.mjs`). DEV_ID 0x485 assumed. |
| STM32L552ZE | Cortex-M33 @110 MHz (ARMv8-M + TrustZone) | 512 KB flash, 192 KB SRAM | Nucleo board record (`v8m`+`tz`): NS `m33_blinky` boots (`site/test_m33.mjs`); single-GTZC spellings claim as storage. DEV_ID 0x4B2 assumed. |
| STM32L562 | Cortex-M33 @110 MHz (ARMv8-M + TrustZone) | 512 KB flash, 192 KB SRAM | L552 sibling sizes/map — NS `m33_blinky` boots (`site/test_m33.mjs`). DEV_ID 0x4B2 assumed. |
| STM32WB0x | Cortex-M0+ (not M33 — ARMv6-M) | varies (WB05–WB09) | **Not wired (documented blocker)**: the WB0 family is Cortex-M0+, not M33, so it belongs to the strict_cm0 lane, not S5a. Its ST 1.20.0 SVDs exist (28 peripherals; RNG/PKA sit at 0x48xxxxxx outside the modeled windows) but no board record/blinky proof was built in this slice. |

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

The F4-family chips are Cortex-M4F: the VFPv4-SP single-precision unit is fully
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
(M3 compiler output on the shared decoder under the M3 strict
profile) with USART1 banner and PC13 toggling via the F1 GPIO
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
Both pilot residuals are closed: AFIO `remap_status` is live —
MAPR writes store the RM0008-masked fields (CAN_REMAP [14:13] per the
F103 SVD, correcting the probe's bit22) and publish atomics the GPIO
IDR resolver consumes, so TIM1–TIM4 OCx/OCxN pads follow the remap
fields (SPI1/I2C1/USART1–3/CAN1 fields store + read back but move no
pad — those models have no pin-level consumer); and Cortex-M3 strict
mode (`strict_cm3`, mirroring `m0_strict`) is wired on the F103CB
board/facade records: VFP space, TBB/TBH and DSP-extension multiplies
fault as undefined through the UsageFault ladder, wide ARMv7-M stays
legal. Pins: `afio_storage_and_swjc`, `f1_tim_remap_moves_oc_pad`,
7× `m3_strict_*`; F103 pilot + strict probes PASS. CIRC
auto-requeue landed in `dma.rs` (F1-layout CNDTR reload; BDMA has
its own CIRC latch). The F1 repo freezes only at parity.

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
  from documented stores (HRTIM capture/chopper/burst-mode/ADC-trigger
  routing remain read-back stores per the `hrtim.rs` header; the BDMA
  block itself landed as its own H7 model, `bdma.rs`).
- **STM32F207VE** — 71/71 covered, zero genuinely missing, **no layout
  flips needed** (F4-identical seats; census pin proves no F1/WB flip
  fires). F207 has no CRYP/HASH (F215/F217 do; they claim via SVD).
  DEV_ID `0x411` is datasheet-sourced, REV_ID provisional.
- **STM32L476RG** — 66/72 covered at bring-up, since completed:
  FLASH page-erase seat + ADC new-family seat landed, AES claimed
  (WB map verbatim, ECB vector pinned), SWPMI/OPAMP/DFSDM (sinc
  decimator)/VREFBUF/FIREWALL modelled. STOP2 wake proven by firmware
  (SBF readback is a known driver-sampling artifact). DMA CSELR
  store + the L4 DMA1 F1-layout channel reseat landed (`dma.rs`
  CSELR pins incl. the real L476 map flip + staging pin; CSELR is
  store-only by design — request routing does not gate staging).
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
  pends now land). Since landed: H745 dual-core (CM7+CM4 interpreter
  pair, `set_fp_dp2` gate pinned in `cpu/tests.rs`, `h745_cm4`/
  `h745_cm7` firmware; console preset `h745_dual_test` wired),
  H7 COMP1's own model (`comp_h7.rs` — DAC/pin compares real), and
  MDMA linked-list descriptors + HW-request mode (`mdma.rs`).
  Residuals: MDMA endian/burst modes and SINCOS/DINCOS≠0 are stored
  (raw copy; PKE pack/unpack + PAM pad modes are applied — §83);
  HRTIM chopper/burst/ADC-trigger routing remain documented stores
  (capture is live via `hrtim_inject_event` — §83).

## Variants round-3: F469I / F769I / H742II / H750VB / G491RE (2026-12-14)

Five maps from ST STM32_SVD 1.20.0 (same tool as round-2), each with a
bare-metal blinky proof + census pins (`variants3_tests`):

- **STM32F469II** — F429 census + QUADSPI + DSIHOST (86 entries, same
  bases; QSPI claims from the SVD — pin). Full bare family
  (`--fams=f469`) + Ethernet set proven in the board matrix.
  DEV_ID 0x434 (ST ll_system.h). No Arduino FQBN exists in core
  2.12.0 (boards_entry.txt template only).
- **STM32F769II** — 94 entries; the ST SVD spells LTDC correctly
  where the F767 SVD says LTCD (pin). M7 cache ops unmodelled.
  Ethernet trio proven (build_family f769 + USART_NEW_LAYOUT).
  DEV_ID 0x451 (ST ll_system.h). No Arduino FQBN (template only).
- **STM32H742II** — SVD peripheral-identical to H743 (122 entries,
  JPEG included — pin); II die = 2M flash. Arduino
  GENERIC_H742IITX boots to `Arduino done`. DEV_ID 0x450.
- **STM32H750VB** — 122 entries; the merged `ETH` block was a
  benign-0 hole (no name matched) — now claimed as Mac with the
  slot clamped to the MAC window + the DMA fallback at +0x1000
  (pin, incl. MACCR RE|TE readback). CRYP/HASH silicon claimed.
  128K internal flash: the Arduino sketch (27.5K text) fits and
  boots to SystemInit but spins in `ExitRun0Mode` (WeAct clock
  path waits an HSE-ready bit the H7 RCC model does not compose
  on that path) — documented FAIL, blinky proof PASS.
- **STM32G491RE** — 66 entries, G474-reduced (no FMC/HRTIM/
  QUADSPI/I2C4/TIM5/ADC4-5/FDCAN2-3 — pin). Usable SRAM is 112K
  per boards.txt + `_estack` 0x2001c000. Arduino generic build
  never reaches Serial (same clock-wait class as the G431KB row)
  — documented FAIL, blinky proof PASS. DEV_ID 0x479 assumed.

## Timers and PWM

Advanced/general-purpose/basic timers tick at the programmed rates with
capture/compare, one-pulse, combined PWM and encoder modes modelled at
register level; outputs are tapped so timer-driven waveforms (buzzers,
servo pulses, PWM LED/motor drive) reach the connected components. Evidence:
`stm32f4-components.spec.js` cells `gpio-out1`/`gpio-out2` (TIM3 1000 Hz
buzzer tap, servo bitbang angle ≈90°), `motor-drivers` (5/5).

BDTR is stored on TIM1/TIM8 and its MOE/AOE/BRK output gating is
honoured; dead-time *insertion* is applied — DTG decoding narrows
both complementary pulses (analytic PWM1/PWM2 law) in every tapped
pulse/duty computation, and the OCx/OCxN pad levels observable in
GPIO IDR carry the both-off dead-time gaps (limitation #11 below;
native pins + guest `tim_deadtime_test`).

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
pending alongside the injected/watchdog note below.

Engine-side depth beyond the sweep cells (matrix therefore stays ✅ for the
regular/DMA path, with these sub-features sweep-pending): injected groups
are modelled (`adc.rs`: JSQR sequence, JDR1–4 with JOFR offsets,
JSTRT/JEOC clear discipline; native pins
`injected_group_runs_jsqr_sequence`/`injected_flags_clear_on_jdr_drain`),
and the analog watchdog is modelled with silicon gating — regular-group
watch needs AWDEN (CR1 bit 23), injected-group watch needs JAWDEN
(`adc.rs::awd_watches`; AWDEN-only runs demonstrably ignore injected
results). Dedicated injected/watchdog sweep cells are still pending
(engine-side pins are the current proof; the matrix ✅ covers the
regular/DMA path).

The DAC is present on F407/F429 silicon (absent on F401/F411) and is modelled
(matrix ✅ also on F746ZI/G474RE/L476RG/F303RE/H743ZI/H745ZI/F207VE silicon)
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
  an SDIO capability gap.) Slot-empty semantics match silicon (an
  unbound card never completes commands); SDIO-FIFO DMA transfers are
  deferred until the DPSM is armed (DTEN gate), and the DAT0 busy line
  is mirrored on PC8 IDR (write window + settle, POWER-gated) — PX4's
  mkfatfs runs multi-block writes through both paths (its completion
  is step-cadence phase-locked by a guest dispatcher race — see
  AGENTS.md §70; formatting itself progresses correctly).

## USB

USB OTG FS device mode is modelled and proven: reset/enumeration/EP0
control transfers at register level; engine self-test
`firmware/usb_cdc_test` enumerates and echoes cleanly (`site/test_usb.mjs`
on F407, board-matrix usb entries on f401/f429, HS mock `t_usbhs`).
The former in-app ENUMDNE stall is fixed engine+runner-side: the drain fix
`707bdc8` (usbhost script drained per frame call) plus the frontend runner
port; ENUMSPD handling is verified-correct. In-app sweep re-verification
on the mirrored build PASSES (CDC enum + echo — limitation #1, RESOLVED).

HID and MSC class branches are now covered engine-side:
`firmware/usb_hid_test` (boot keyboard: report descriptor,
SET/GET_PROTOCOL + SET/GET_IDLE, interrupt-IN reports, STALL round-trip)
and `firmware/usb_msc_test` (BOT: INQUIRY / REQUEST SENSE / READ
CAPACITY(10) / READ(10) with CSW tag+residue checks) both PASS their node
probes (`.pw-scratch/probe_usb_hid.mjs`, `probe_usb_msc.mjs` — byte-exact
descriptor and data checks), and the in-browser host script
(`site/usbhost.js` kind branches) mirrors both sequences for the
`usb_hid_test`/`usb_msc_test` console presets. The frontend runner ports
apply the same phases and PASS in-app (`stm32f4-usb-hid.spec.js`,
`stm32f4-usb-msc.spec.js` — limitation #1) after the engine guest
firmwares' PKTSTS/BCNT decode defects were fixed and the runner's
config-descriptor validation made kind-aware.

The model also covers the OTG_HS instance in FS mode (IRQ 77, own
window, HS ENUMSPD `00` — verified against RM0090 Rev 23, AGENTS.md
§§31/52-round-2) and the H7 OTG2 core (@0x40080000, IRQ 101, FS
personality — OpenMV4/CircuitPython enumeration runs on it), ULPI PHY rate reporting (480 Mb/s HS / 12 Mb/s FS
in GUSBCFG + scope probes), SOF generation (1 kHz FS, 8×125 µs
microframes + EOPF on HS), VBUS sensing (`usb_set_vbus`:
BSVLD/SEDET/SUSPSTS), and internal-DMA byte accounting
(`usb_dma_progress`). Silicon status-word sequencing is modelled:
GHWCFG2 NUM_IN_EPS is served (dwc2 ISR endpoint-loop bound), SETUP
queues PKTSTS=6 (data) then PKTSTS=4 (complete), a completing OUT
queues PKTSTS=2 then PKTSTS=3 (complete); STUP and OUT XFRC are
deferred to the GRXSTSP pop and FIFO-mode IN completion waits for
XFRSIZ bytes (HAL/TinyUSB handler ordering — Betaflight, PYBV11,
CircuitPython and OpenMV all enumerate + transfer cleanly).
Bus reset preserves firmware-programmed core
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

JPEG: modelled on the H7 chips that have the silicon (H743ZI/H745ZI
✅ in the matrix; `jpeg.rs` — baseline sequential DCT encode+decode,
1–4 components, PIL/libjpeg cross-validated in both directions;
progressive/lossless/arithmetic-coded streams are rejected through
the error latch, never silently mis-decoded). N/A-by-silicon on the
F4 family, F746 and WB55 (no JPEG block in those SVDs — verified).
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
reads from a driver-registered flash image, AGENTS.md §38) — ✅ on
the chips with QSPI silicon (F746ZI, WB55RG, G474RE, L476RG,
H743ZI/H745ZI per the matrix; OpenMV4P boots its QSPI romfs through
it, `site/test_openmv4p_repl.mjs`). N/A-by-silicon on F401/F411/
F407/F429 (no QSPI block in those SVDs).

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
the SVD map (DEV_ID F407 0x413 / F401xB-C 0x423 / F411 0x431 /
F429 0x419, F207 0x411, F303 0x446, H743/H745 0x450 pinned as exact
silicon words in `Dbgmcu::set_idcode`; F746 0x449 / WB55 0x495 and
every other `init_svd_chip` arm ride its generic low-12-bit fallback.
G474 (0x466) / L476 (0x461) ride the same generic fallback
(ASSUMPTION values) and F103 (0x410, sourced from
`stm32f1xx_ll_system.h` medium-density) has its own arm; all
three pinned in mock `t_dbgmcu_idcode`; see `init_svd_chip`,
§38). Low-power modes **are modelled**: WFI/WFE sleep, STOP and STANDBY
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
needs a performance-governor host; F429@2x is a raw-throughput gap
(~20% past the best observed peak), not a coverage gap — TB share
on this shape censuses at 99.79% (limitation #13, 2026-12-14).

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

1. **USB CDC enumeration in the browser runner — RESOLVED
   (engine+runner, in-app verified).** Was: guest ENUMDNE stall
   (`stm32f4-usb.spec.js`), pre-existing on the base tree; root cause
   was the guest's ENUMDNE poll budget (~14M instructions) expiring
   against the runner's burst framing delay. Fixes landed: engine
   drain fix `707bdc8` + frontend runner port; ENUMSPD
   verified-correct. In-app sweep re-run PASSES (CDC enum + echo), and
   the HID/MSC host branches in the frontend `usbhost` runner pass
   their in-app specs (`stm32f4-usb-hid.spec.js`,
   `stm32f4-usb-msc.spec.js`) after the engine HID/MSC guest firmwares'
   PKTSTS/BCNT decode defects were fixed (see USB section) and the
   runner's config-descriptor validation made kind-aware.
2. **Ethernet RX on F429ZI / F407VE — RESOLVED.** Was: TX and link-up
   worked, DHCP Discover repeated, gateway replies never reached the guest
   (`stm32f4-eth-gateway-429.spec.js`, `stm32f4-eth-gateway-ve.spec.js`).
   Root cause was the frontend gateway dead default port (`5099 → 5030`,
   `9f250f81`), not the engine: DHCP SUCCESS now verifies in-app on
   F407VG/F429ZI/F407VE (chain10, `OPENHW-INTEGRATION-STATUS.md`). See the
   Ethernet section.
3. **DHT22 on F429ZI reads NaN — RESOLVED (frontend runner).** Was:
   `DHT_T:nan` on F429ZI only (`timing-dht` in
   `stm32f4-variant.spec.js`); F401/F411/F407VE read 24.00 °C / 50.01 %
   correctly. Engine ruled out (TIM names/bases and CNT/SysTick
   bit-identical on F407/F429 maps). Two runner defects fixed:
   Arduino-variant clock map now uses real core clocks (F429ZI 72 MHz,
   F411CE 96 MHz — not silicon maxima 180/100), and the DHT coarse
   poll credits the cycle-domain clock (`instruction_count()` incl.
   ART stalls) per chunk instead of instruction-only stamps. All four
   boards now read 24.00 °C / 50.01 % ×3 (single-test invocations).
4. **Multi-device I2C reads — RESOLVED (engine + frontend).**
   Cross-device RX contamination (slave B receiving slave
   A's chunk leftovers) is eliminated by per-address RX queues +
   facade demux (`d0ac24a`); proof cell reproduces pre-fix and passes
   post-fix at 20k and 100k cadences (20 runs each). In-app
   re-verification PASSES on the mirrored build (FE re-verify sweep:
   multi-I2C — OLED+LCD2004 shared bus, F429 I2C3-default seating);
   MPU-6050 wake-gate fix `9627ea0` is integrated in
   the emulator worktree.
5. **F401/F411 combined bus sketch — PASS on F401+F429 (frontend
   runner).** Was: sketch died before first serial output in
   `stm32f4-variant.spec.js`; Wire-only and SPI-only stage sketches
   passed (`stm32f4-bus-bisect.spec.js`). Engine side proven innocent
   (combo cell: SPI flash + extra taps + I2C slave coexist,
   JEDEC/program/erase intact). Frontend `PC6`→`PC_6` compile-fix
   (`cf765de3`) verified; the DS1307 RTC reading `165` per field was
   a runner tap-shadow (JS tap served 0xFF at 0x68 ahead of the
   engine regfile — gate now excludes `onI2CWriteRegister` devices
   and attaches the regfile sink): both boards now print
   `RTC:12:34:56 D1/1/2024` … `VB_DONE`, cells PASS. The F429
   residuals are closed too: the FE re-verify fixed the runner's
   F429 seating (DISCO_F429ZI default SPI = SPI5 PF7-9, Wire = I2C3
   PA8/PC9; `SD_R0:1`/RTC correct, `VB_DONE` — AGENTS.md §72).
6. **SD-FS history**: fixed (see SD card). Both SPI-mode and SDIO SD
   paths are guest-proven (see SD card); no SD item remains open.
7. **RAM behaviour**: profiling complete (see Speed above) — tap
   queues drain to 0, engine idle Δ ≈ +38 MB, no retention leak found
   engine-side. In-app verification PASSES (FE re-verify §72: RAM
   budgets — facade table = budgets, top-of-RAM probe, 120 s heap
   session < 512 MB flat). Remaining: pace quiet-window cells
   (limitation #13) — environment/duty, not retention.
8. **NRF24 frontend adoption — DONE (engine+runner).** In-app spec
   PASS (`stm32f4-nrf24.spec.js`): STATUS/CONFIG/RF_CH/TX_FULL register
   surface verified node-side and in the browser. The in-app `FF` reads
   were a runner pin-mirroring bug (NRF24 CSN net idling HIGH latched
   model `input_state=1`, hiding the guest's CSN LOW from SPI CS
   selection); runner now skips input mirroring for regfile CS pins
   and guest-output pins. Not covered: RX air/pair two-node behavior
   (runner does not pump the JS radio environment into the regfile).
9. **Flash ART fetch stalls + oscillator tolerance — ART-lite
   implemented.** The interpreter fetch path tracks 128-bit flash
   lines (buffered/prefetched hits free; a miss charges the FLASH_ACR
   LATENCY wait-states into the cycle clock — ICEN/DCEN/PRFTEN stored,
   ACR mirror-published with no slot borrows on the fetch path), and
   `set_clock_ppm` scales cycle publication (SysTick/timers/RTC/DWT
   uniformly; instruction accounting and pace stay exact). Defaults
   are bit-identical to before (LATENCY=0, ppm=0). The Cortex-M7 I/D
   cache model now exists opt-in (see Cache section; off by default,
   TB declines while on). TB-translated blocks charge the same stalls
   (translator emits fetch checks at line crossings/branch entries,
   driver ticks insts+stalls; pin `site/test_tb_fetch.mjs`), and fused
   interpreter paths charge every fetch they execute internally
   (multi-iteration fusions cycle-skip the fetch simulation exactly).
   Flat (whole-program) modules charge identically (entry fetch per
   block function + line crossings + terminator fetch; globals 23-26,
   same seed/take contract; opt-in diagnostic, still off by default
   for speed reasons, not accounting), and FLASH_ACR is refreshed
   mid-run at the device-service boundary after any mirror-changing
   write, so a guest ACR store inside a translated run applies to
   the rest of that run exactly as the interpreter's per-fetch read
   does (audit lane 2026-12-14: TB-off/flat/TB-on cycle deltas all
   identical at LATENCY=5 in `site/test_tb_fetch.mjs`). No in-repo
   firmware writes FLASH_ACR at all (flash_test only defines the
   macro); Arduino-core SystemInit writes it once in straight-line
   boot code before any translated loop, so no measured case ever
   depended on the refresh — it closes the hole by construction.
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
    table, both-pulse narrowing and DTG=0/CCxNE=0 invariance. Pin
    level closed (2026-12-14): TIM1/TIM8 complementary (and general
    TIM2/3/4/5) OCx/OCxN pad levels are published per tick/advance/
    write into atomics and resolved in GPIO IDR when the pin is
    AF-muxed to the channel (F4 AF1 TIM1/TIM2, AF2 TIM3/4/5, AF3
    TIM8), with dead-time both-off gaps, MOE gating and OSSI/OSSR
    idle levels, CCxP/CCxNP polarity — native pins + mock `t_tim_pins`
    + guest `tim_deadtime_test` (DT GAP/MAIN/NGAP/N, DT0, MOE OFF,
    IDLE HI). `components.js` Pwm.duty/dutyN now apply the same
    DT/MOE/polarity/mode shaping. Residuals: DT narrowing analytic
    for PWM1/PWM2 modes (stateful modes pass through), pin levels
    republish on advance/register writes (tick-cadence resolution
    inside one guest step), F1-layout GPIO remap not mirrored.
12. **MCO clock outputs — RESOLVED.** MCO1 (PA8) / MCO2 (PC9) pin
    levels follow the RM0090 select/prescaler law from the shared
    instruction clock, observable in GPIO IDR when the pin is AF0-muxed
    (mux-gated mirrors; `mco_level(n)` scope probe). Nominal source
    rates are approximations documented in code; USB host mode is
    covered by the minimal slice in the USB section.
13. **Pace@2x on F401/F411/F429 (blinky-class) is environment/engine-
   bound, measured — and NOT TB-share-bound (census 2026-12-14)**:
   blinky.bin on the F429 map (Node TB_DIAG census, `emu.tbStats()`:
   19,957,567 translated of 20,000,000 insts = **99.79% TB share**,
   identical tick counts in both arms) shows the stack-counter delay
   shape is already fully covered (loop TB; the interpreter's
   fused_memcntdn path is comparably fast with TB off — same work,
   247–271 vs 118–232 Node-diag MIPS on a load-16 box, direction
   consistent both reps). The Dec-12 live ratios above were measured
   under concurrent load (HANDOVER §15) and are pace-invariant
   because the live loop is duty/governor-bound there, not because
   of translation coverage. Honest residuals: F429@2x needs
   360 MIPS sustained live; the best observed loop-stopped page
   peaks for this shape are ~276–301 MIPS (§49 controlled A/B), so
   even at peak the box is ~20% short — a raw-throughput gap, not a
   coverage gap. F401@2x (168 MIPS) / F411@2x (200 MIPS) sit inside
   the engine peak and need a quiet window + performance governor
   to sustain live (powersave governor + rAF burst duty are the
   live-loop ceiling). F407 pace ratios are fully proven (see
   Speed). Do not chase bigger step batches (proven harmful:
   rounds collapse, AGENTS.md §41). Timers' prescaler carries no
   perf caveat — PSC+1 fixed in `66c405f`.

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
  `src/engines/stm32-emu/vendor/`,
  `public/vendor/board-engines/stm32-emu/site/vendor/` and `public/wasm/`
  (glue + wasm + `emulator.js` + `stm32f4.js` always as one matched set).
- Current engine build (vendor v156, 2026-12-14 re-measure):
  wasm sha256
  `2402ca18fa84907248156f31e819e400c74a43f9cdc16bd40677e92e1ba26027`,
  facade `stm32f4.js` sha256
  `5fa9e3be233e1dca383c14279a4bdbc11a45a3d4e90c23f7849cb83076e3efc9`
  (carries I2C clock-stretch `514b5f9`, START address encoding
  `c2a5f15`, SPI tap-index demux, per-address I2C RX queues + demux,
  SpiRegFile incl. NRF24 framing `4239d04`, bus-reset config
  preservation, TIM prescaler PSC+1 `66c405f`, the USB reset split
  `9f215b6`, and the §53–§76 real-firmware model wave). The frontend
  mirror is sha-verified against this build at each FE sync
  (AGENTS.md §62/§73); re-measure these hashes after any vendor
  rebuild before quoting them.
- Engine self-tests: `cargo test` in `stm32-periph-wasm` (718
  `#[test]` attributes in-tree; single-threaded green at the last
  full batteries, AGENTS.md §§65/75/76) plus the owner node tests
  (wire/regfile/spi_sd_arduino) and the `npm test` chain.
