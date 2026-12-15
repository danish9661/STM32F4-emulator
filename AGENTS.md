# What the STM32F4 emulator emulates

This page lists what works on each STM32F4 chip in this emulator and what is
not emulated (or not yet verified) yet. ✅ means proven end-to-end —
verified in the OpenHW Studio simulation sweep and/or by an engine firmware
cell, board-matrix entry, native pin or mock-consumer check (spec/cell/test
cited per subsystem below); a red ✗ means the peripheral **is** in that
chip's silicon but is not emulated (or has no passing end-to-end proof)
yet; N/A means the peripheral is not present in that chip's silicon at
all. ⚠️ means the peripheral **is** in that chip's silicon (SVD census)
and claimed via the shared models, but has no passing end-to-end proof on
that chip's map yet (or a documented partial gap — see notes below).

Chips covered (44 board records, one column each): STM32F407VG (DISCO_F407VG, the primary test host), STM32F401CE
(BLACKPILL_F401CE), STM32F411CE (BLACKPILL_F411CE), STM32F407VE
(BLACK_F407VE), STM32F413ZH (Nucleo-144), STM32F405RG, STM32F405VG, STM32F415OG, STM32F412CE (BlackPill), STM32F417IG, STM32F446RE (Nucleo-64), STM32F429ZI (DISCO_F429ZI), STM32F469II (Discovery), STM32F746ZI (Nucleo-144,
Cortex-M7), STM32F767ZI (Nucleo-144), STM32F756ZG (Nucleo-144), STM32F765II, STM32F769II (Discovery), STM32WB55RG (Cortex-M4F + Cortex-M0+ dual-core), STM32WB09KE (Nucleo-64 WB0), STM32WB05KZ, STM32G474RE
(Nucleo-64), STM32G491RE (Nucleo-64), STM32G431KB (Nucleo-32), STM32F207VE, STM32L476RG (Nucleo-64) and STM32L432KC (Nucleo-32) and STM32F303RE
(Nucleo-64) and STM32H743ZI (Nucleo-144) and STM32H742II and STM32H750VB and STM32F103CB (Blue Pill pilot) and STM32F042F6 (CANtact), STM32F072RB (Nucleo-64), STM32F030R8 (Nucleo-64), STM32G071RB (Nucleo-64) and STM32H745ZI (Nucleo-144, dual-core) and STM32U585AI (Cortex-M33) and STM32U575ZI (Nucleo-144), STM32H563ZI (Nucleo-144), STM32H573, STM32L552ZE (Nucleo-144), STM32L562 (all Cortex-M33) and STM32N657X0 (Nucleo-144, Cortex-M55). The newer columns carry the
same ✅ bar as the F4 columns (firmware cell, matrix entry, native pin
or mock check, cited in their sections below); red ✗ marks silicon that
is present but whose seat/model is not yet correct (wrong-seat claims
and missing models are itemised per chip below).

## Support matrix

<!-- chip-matrix:begin -->
|  | F407VG | F401CE | F411CE | F407VE | F413ZH | F405RG | F405VG | F415OG | F412CE | F417IG | F446RE | F429ZI | F469II | F746ZI | F767ZI | F756ZG | F765II | F769II | WB55RG | WB09KE | WB05KZ | G474RE | G491RE | G431KB | F207VE | L476RG | L432KC | F303RE | H743ZI | H742II | H750VB | F103CB | F042F6 | F072RB | F030R8 | G071RB | H745ZI | U585AI | U575ZI | H563ZI | H573 | L552ZE | L562 | N657X0 |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| CPU | Cortex-M4 @168 MHz | Cortex-M4 @84 MHz | Cortex-M4 @100 MHz | Cortex-M4 @168 MHz | Cortex-M4F @100 MHz | Cortex-M4F @168 MHz | Cortex-M4F @168 MHz | Cortex-M4F @168 MHz | Cortex-M4F @100 MHz | Cortex-M4F @168 MHz | Cortex-M4F @180 MHz | Cortex-M4 @180 MHz | Cortex-M4F @180 MHz | Cortex-M7 @216 MHz | Cortex-M7 @216 MHz | Cortex-M7 @216 MHz | Cortex-M7 @216 MHz | Cortex-M7 @216 MHz | Cortex-M4F @64 MHz + Cortex-M0+ @32 MHz | Cortex-M0+ @64 MHz | Cortex-M0+ @64 MHz | Cortex-M4F @170 MHz | Cortex-M4F @170 MHz | Cortex-M4F @170 MHz | Cortex-M3 @120 MHz | Cortex-M4F @80 MHz | Cortex-M4F @80 MHz | Cortex-M4F @72 MHz | Cortex-M7 @480 MHz | Cortex-M7 @480 MHz | Cortex-M7 @480 MHz | Cortex-M3 @72 MHz | Cortex-M0 @48 MHz | Cortex-M0 @48 MHz | Cortex-M0 @48 MHz | Cortex-M0+ @64 MHz | Cortex-M7 @480 MHz + Cortex-M4 @240 MHz | Cortex-M33 @160 MHz (ARMv8-M + TrustZone) | Cortex-M33 @160 MHz (ARMv8-M + TrustZone) | Cortex-M33 @250 MHz (ARMv8-M + TrustZone) | Cortex-M33 @250 MHz (ARMv8-M + TrustZone) | Cortex-M33 @110 MHz (ARMv8-M + TrustZone) | Cortex-M33 @110 MHz (ARMv8-M + TrustZone) | Cortex-M55 @800 MHz (ARMv8.1-M + Helium + TrustZone) |
| **Buses and networking** |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |
| GPIO · EXTI timers · watchdogs | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| I2C master | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅| ✅| ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅| ✅| ✅| ✅| ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| SPI master | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅| ✅| ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅| ✅| ✅| ✅| ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| SWPMI (single-wire protocol master) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A |
| USART/UART | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| CAN (bxCAN/FDCAN) | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅| N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Ethernet MAC | ✅ | N/A | N/A | ✅ | N/A | ✅ | ✅ | ✅ | N/A | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | N/A | N/A | ✅ |
| USB OTG FS (device) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅| ✅ | ✅| N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| UCPD (USB-C PD controller) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅| N/A | ✅| ✅| ✅| ✅| ✅| ✅| ✅|
| USB device, F1-style (CNTR/ISTR/PMA; WB55 + F103) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A |
| SD card over SPI | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅| ✅| ✅ | ✅| ✅| ✅ | ✅ | ✅| ✅ | ✅ | ✅ | ✅ | ✅ | ✅| ✅| ✅| ✅| ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| SDIO/SDMMC host | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅| N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| DCMI camera interface | ✅ | N/A | N/A | ✅ | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ |
| FSMC/FMC bus + framebuffer tap | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| LTDC display (silicon) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅|
| LTDC touch (FT5336 over I2C, board-level) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A |
| I2S/SAI audio | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅| ✅| ✅ | ✅ | ✅| ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Timing and analog** |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |
| Timers / PWM (capture+compare) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| ADC (12-bit, DMA) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| DFSDM (sigma-delta ADC interface) | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A |
| DAC | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅| ✅| N/A | ✅| ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A |
| VREFBUF (voltage reference buffer) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅| ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Compute, graphics and RTC** |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |
| FPU (single-precision VFPv4-SP) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅| ✅| N/A | ✅ | ✅| ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| DMA2D / Chrom-ART | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ |
| JPEG codec | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ |
| QUADSPI | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| RTC + backup domain (20× BKPR) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Security and integrity** |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |
| CRYP (AES/DES/TDES; WB55 = AES only) | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | N/A | ✅ | ✅ | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅| N/A | N/A | ✅| N/A | ✅| ✅|
| HASH (MD5/SHA1 + HMAC) | ✅ | N/A | N/A | ✅ | N/A | ✅ | ✅ | ✅ | N/A | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅| ✅| ✅| ✅| ✅| ✅| ✅|
| FIREWALL (partition/proxy) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A |
| CRC | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅| ✅| ✅| ✅| ✅| ✅| ✅|
| RNG | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅| ✅| ✅| ✅| ✅| ✅| ✅|
| DMA (ADC/SPI/USART streams) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| DMAMUX (DMA request multiplexer) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅| ✅| ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅| ✅ | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A |
| Internal FLASH (program/erase, RDP/OPT) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅| ✅| ✅| ✅| ✅| N/A |
| CEC | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅| ✅| N/A | ✅| ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A |
| SPDIFRX | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ |
| LPTIM (low-power timer) | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅| ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| COMP (analog comparator) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅| ✅| N/A | ✅| ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | N/A |
| OPAMP (operational amplifiers) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | N/A |
| IPCC (inter-processor comms, WB55 dual-core) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A |
| HSEM (hardware semaphore, WB55 dual-core) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A |
| PKA (public-key accelerator, WB55) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅| ✅| N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅| ✅| N/A | ✅| N/A | ✅| ✅|
| CORDIC (trigonometric accelerator) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅| ✅| ✅| ✅| N/A | N/A | N/A |
| FMAC (filter accelerator) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅| ✅| ✅| ✅| N/A | N/A | N/A |
| HRTIM (high-resolution timer) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A |
| MDMA/BDMA (H7 DMA engines) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A |
| LCD glass controller (WB55) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A |
| TSC touch-sense controller (WB55) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅| ✅| N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | ✅ | ✅ | N/A |
| CRS clock-recovery (WB55) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | ✅| ✅| N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A |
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
- New columns (F767ZI / F413ZH / F469II / WB09KE / U585AI): F767ZI ⚠️ cells
  are SVD-census-present and claimed via the shared models (census pin
  `f767_map_claims_flash_ltdc_dfsdm`) but its bare demos are honest
  expectFails (F4-layout USART poll vs the new-layout ISR@0x1C — a faithful
  hang); the Arduino NUCLEO_F767ZI build boots the full stack, hence the
  USART ✅. F413ZH LPTIM is present-but-unclaimed (✗; ST SVD names it
  without a digit). F469II LTDC touch is ⚠️ (no FT5336 proof on that
  board; the F429ZI ✅ stands). WB09KE: FLASH_CTRL programming executes
  (COMMAND macro engine + JS-confirm channel, guest proof
  `site/test_wb0flash.mjs`; FLASH ✅), RCC ENR seats are
  storage-only, and its ADC is
  claimed on the F4 map while WB0 register semantics differ (ADC ✗). U585AI:
  GTZC access enforcement is a documented store (attribution is SAU/IDAU
  in the core; AGENTS §129), so its security rows are ⚠️; its QUADSPI cell
  is the SVD's OCTOSPI block. Presence in all five new columns is judged
  by SVD census (e.g. U585AI FDCAN1 and WB09KE COMP/AES blocks are present
  per census even where board notes predate them).
- Remaining 25 columns (F405RG/F405VG/F415OG/F412CE/F417IG/F446RE/F756ZG/
  F765II/F769II/WB05KZ/G491RE/G431KB/L432KC/H742II/H750VB/F042F6/F072RB/
  F030R8/G071RB/U575ZI/H563ZI/H573/L552ZE/L562/N657X0): the F4 six
  (F405RG/F405VG/F415OG/F412CE/F417IG/F446RE) carry the full bare-family
  board-matrix entries (`site/test_board_matrix.mjs` ALLN set: adc/pwm/
  oled/tft/buzzer/audio/watchdog/tim_capture/spi_flash/flash/exti/
  comprehensive/can/dac/fsmc/dcmi/qspi/gap10_*/rtc/fpu/mpu/freertos/
  usb_cdc+hid+msc + eth trio where the MAC exists), hence their broad ✅ —
  with the same honest expectFail exceptions as the twins (F446RE I2S/SAI
  ⚠️: i2s_sai_test expectFail, no I2S3ext silicon; F412CE DFSDM ⚠️: claimed,
  no chip preset; the F405-family QUADSPI ✅ rides the explicit 0xA0001000
  fallback slot — the ST SVD omits the block — proven by qspi_test/
  gap10_qspi on those maps; F417IG has no QUADSPI silicon, N/A). The other
  19 follow the F767ZI/WB09KE/U585AI bar: USART ✅ from the chip's own
  Arduino/blinky/browser Serial proof, plus only chip-specific e2e beyond
  it (F042F6 CAN ✅ via the `site/test_m0_can.mjs` bxCAN loopback; F756ZG/
  F769II Ethernet ✅ via their eth trios; F756ZG/F765II FLASH+LTDC ✅ via
  census-pin ACR/SSCR readbacks `f756_map_claims_flash_ltdc_eth_qspi` /
  `f765_map_claims_flash_ltdc_dbg_sdmmc`, the F767ZI precedent). Everything
  else present-and-claimed is ⚠️ — including on the census-identical
  siblings (H742II vs H743ZI, F756ZG vs F746ZI, the M33 quintet vs U585AI),
  whose twin ✅s do not transfer without a chip-specific proof. ✗ cells in
  this tranche: F446RE CEC/SPDIFRX (HDMI_CEC/SPDIF_RX/FMPI2C present but
  unclaimed), F769II CEC/LPTIM (present but unmodeled; CAN3/I2C4/SAI2 are
  sub-instance holes under their ⚠️ rows), G431KB CAN/CORDIC/FMAC/UCPD
  (present but unmodeled per its board doc), WB05KZ ADC (F4-map claim, WB0
  semantics differ — the WB09KE gap), N657X0 DMA/LPTIM/SPDIFRX/UCPD
  (GPDMA/HPDMA/LPTIM1–3/SPDIFRX/UCPD unclaimed benign-0 per its census;
  N657X0 has no internal FLASH block — N/A, the XSPI window is the app
  image). Census corrections vs stale board-doc prose: U575ZI/H563ZI/
  L552ZE have no AES/CRYP block in their ST SVDs (CRYP N/A; HASH present);
  F756ZG's board-doc benign-0 list for CEC/SPDIFRX/LPTIM is superseded by
  the F746-identical census (⚠️); G491RE's "FDCAN/DAC unclaimed" line
  predates the G474 completion — its census pin asserts the FDCAN1 slot
  (`g491_map_claims_reduced_set`), so CAN/DAC are ⚠️. MDF/ADF blocks (U5/H5/
  N6) do not count as DFSDM silicon for the DFSDM row (N/A, mirroring
  U585AI). Presence is judged by SVD census throughout; board docs that
  target-agnostically template "Full" rows (e.g. G491RE SDIO) were not
  trusted over the census.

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
| STM32N657X0 | Cortex-M55 @800 MHz (ARMv8.1-M + Helium + TrustZone) | 2 MB XSPI window @0x70000000, 2 MB AXISRAM @0x34000000 | Nucleo-144 N657X0 record (`v8m`+`tz`): official ST SVD (Keil.STM32N6xx_DFP 1.2.2 — absent from the Arduino-core 2.12.0 SVD cache; no GenN6 FQBN there, bare proof only). Census pin `n657_map_claims_svd_seats` (28 claimed seats; GPDMA/HPDMA/LPTIM/RAMCFG/RISAF-class blocks benign-0). Synthetic `n657_blinky` boots on the real map (`site/test_n657_blinky.mjs`); DEV_ID 0x486 from the SVD's own DBGMCU_IDCODE enum. NOT the OpenMV AE3 chip — AE3 is Alif Ensemble (its MHU/UTIMER seats stay SVD-gated off this map; AE3 images fault into BusFault_Handler ≤500k inst here, stand-in remains the AE3 vehicle). |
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
| STM32F405VG | Cortex-M4F @168 MHz | 1 MB flash, 128 KB SRAM + 64 KB CCM | LQFP100 package sibling of F405RG (Betaflight SpeedyBee/Kakute class): same `stm32f405.svd` file and sizes — identical map (census pin `f405vg_shares_f405_map`). No `GENERIC_F405VGTX` FQBN in core 2.12.0 boards.txt (verified); Arduino proof runs the sibling RGTX bin. Full bare family matrix-verified (unbundled) + ETH trio bundled. DEV_ID 0x413 (shared, RM0090). |
| STM32F415OG | Cortex-M4F @168 MHz | 1 MB flash, 128 KB SRAM + 64 KB CCM | Generic F415OG: ST SVD census-identical to F405/F417 (76 peripherals, same bases; census pin `f415_map_claims_eth_flash_c_adc`) — Ethernet, CAN ×2, DAC, DCMI, CRYP/HASH/RNG; no LTDC/SAI. No `GENERIC_F415OGYX` FQBN in core 2.12.0 (verified); Arduino proof via sibling RGTX build. DEV_ID 0x413 (shared F405/F415/F407/F417, RM0090). |
| STM32F756ZG | Cortex-M7 @216 MHz | 1 MB flash, 320 KB SRAM | Nucleo-144 F756ZG: SVD census-identical to F746 (88 peripherals, same names+bases — no JPEG/DSI silicon; census pin `f756_map_claims_flash_ltdc_eth_qspi`). Ethernet, LTDC, DMA2D, QUADSPI, CAN ×2. PB0 LED, USART3 VCP. Arduino NUCLEO_F756ZG boots full stack (`_estack` 0x20050000); ETH trio matrix-verified. DEV_ID 0x449 (shared with F746). |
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
  MDMA endian exchange (BEX/HEX/WEX) + SINCOS/DINCOS strides landed
  live (AGENTS §225; bursts stay stored — bus grouping only, no
  datapath effect);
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
   and guest-output pins. RX air/pair two-node behavior is now modeled
   engine-side (Rust radio environment in `spi_regfile.rs`): two NRF24
   regfiles on one system link at registration and exchange payloads
   over the air on RF_CH + TX_ADDR/RX_ADDR_P0 (pipe 0) match at
   W_TX_PAYLOAD commit, with EN_AA ACK semantics (TX_DS on
   delivery/no-ACK transmission, MAX_RT with retained head when an
   expected ACK never arrives), live TX_DS/MAX_RT W1C via STATUS, and
   live FIFO_STATUS/STATUS reads. Proven by 5 native pins and guest
   firmware `firmware/nrf_air_test` (`site/test_nrf24_air.mjs` PASS).
   Residual: FE wiring (both peers in one engine instance, or a
   JS-level cross-instance bus); CE timing, role/CRC/data-rate gating,
   and pipes 1–5 addressing are documented simplifications.
   `spi_regfile_air_flush`/`spi.nrfAirFlush` is the host CE-pulse hook.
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
    off; the HSI fallback behaviour is unchanged (4 CSS test functions in `rcc.rs` +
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
    DT/MOE/polarity/mode shaping. Residuals: none for dead-time
    insertion itself — shaping is exact at counter-tick resolution in
    every OC mode (PWM1/PWM2 analytic CNT-distance, incl. DT≥segment
    swallow and saturated CCR=0/CCR>ARR (up) / CCR≥ARR (down) duties;
    frozen/active/inactive/toggle/force via §81 edge stamps), native
    pins `tim1_pwm_dt_saturated_duty_pin_levels` +
    `tim1_toggle_force_dt_pin_levels`. IDR reads advance the timers
    first, so guest-observed pad levels are counter-accurate at the
    read point inside a step slice (host sampling between slices sees
    the last step-end publish); F1 TIM1–TIM4 OCx/OCxN pads follow
    AFIO MAPR remapping live (§84), while SPI1/I2C1/USART1–3/CAN1
    remap fields are store+readback only (no pin-level consumer in
    those models). Combined-channel OCREF combining remains unmodeled
    (pre-existing, DT-independent).
12. **MCO clock outputs — RESOLVED.** MCO1 (PA8) / MCO2 (PC9) pin
    levels follow the RM0090 select/prescaler law from the shared
    instruction clock, observable in GPIO IDR when the pin is AF0-muxed
    (mux-gated mirrors; `mco_level(n)` scope probe). Nominal source
    rates are approximations documented in code; USB host mode is
    covered by the minimal slice in the USB section.
13. **Pace@2x on F401/F411/F429 (blinky-class) — re-measured 2026-12-15:
   still environment-bound, NOT TB-bound (census replicated to the digit).**
   Node TB_DIAG census on current tree: 19,957,567/20,000,000 insts translated
   = **99.79%** (1189 hits, 9 UART ticks both arms; identical translated count
   on F401/F411/F407 maps) — the stack-counter loop is fully TB-covered and
   the interpreter's fused path is comparably fast (page TB-off ceiling ≥
   TB-on, same-window), so the gap is raw sustained live throughput, not
   coverage. Page-side re-measure (loop-stopped best-of-5 + live pace windows,
   interleaved rounds, flagged storm conditions — load 17–31, powersave
   governor, no quiet window obtainable): best observed page ceilings reached
   602 MIPS (F407 blinky) / 633 MIPS (F429 eth_http) in fast windows, above
   the 360 MIPS F429@2x bar, but sustained storm windows collapse to ~20–35
   MIPS ceilings with pace-invariant live crawl (F429 pace1 ≈0.08× of target),
   so the Dec-12 ratios stand as environment readings, not gate verdicts; the
   §52 pace=1 contract (0.98–1.0× on a quiet box) is neither confirmed nor
   refuted by this run. Duty audit: unpaced bursts are BURST_STEPS-bound
   (12.8M inst/burst, ~37 ms cycles ≈ wall budget) in fast windows and
   wall-bound under storm — no burst underfill to tune (128→160 already swept
   in §49; bigger batches proven harmful, §41). Sustained 2x on
   F401/F411/F429 needs a quiet performance-governor host; F407 pace ratios
   remain proven (Speed). Timers' prescaler carries no perf caveat (PSC+1,
   `66c405f`).

## Debug, loaders and host API

**Debug (live fabric, host-facing DP).** A software debugger interface
backs the facade's `debug` object (`site/stm32f4.js`, AGENTS.md §19;
flat `swd*`/`jtag*` methods delegate to it). The SWD DP register file
is a host-facing register set (`swd_dp_read`/`swd_dp_write` wasm
exports — on silicon the DP has no memory address, so there is no
MMIO window): DPIDR mirrors the per-chip DBGMCU IDCODE word pinned by
`init_svd_chip` (the same source as `jtagIdcode`), CTRL/STAT
CSYSPWRUPACK/CDBGPWRUPACK follow the REQ bits live, SELECT stores
APSEL+bank, RDBUFF mirrors the last AP read. AP fabric is AP0-only
(documented subset): CSW/TAR/DRW (32-bit, AddrInc-single
post-increment, DRW through live guest memory) plus BASE/IDR
constants; AP1+ reads 0 — there is no AP fabric beyond AP0. Halt/step
act on the live core at instruction boundaries: `debug.halt()`
freezes PC/regs readable (and drives the DBGMCU halt flag, so freeze
bits engage), `debug.step()` executes exactly one instruction
(interpreter fusions and translated blocks stand down while halted
or armed), `debug.run()` resumes stepping over a breakpoint at the
resume PC. Host breakpoints halt BEFORE the instruction at the
address (PC reads the breakpoint address, resume steps over it);
guest-programmed FPB comparators (0xE0002000 — FP_CTRL keyed enable,
FP_COMPn storage, 6 slots, word-granular match) feed the same list
and halt identically. Data watchpoints (address+length+read/write
kind) halt after the accessing instruction; trips drain via
`debug.takeTrip()` as `{code, kind, source, addr, pc}`. ETM/TPIU
stay unmapped-benign (no trace fabric exists to program); ITM port-0
stimulus to the UART console and the `faultInfo`/`takeFault` plus
PC-trace surfaces are unchanged. Faults remain loud.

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
- Current engine build (vendor v220, 2026-12-15 re-measure):
  wasm sha256 (web target)
  `e23693ad45c2973b18e1680b501bbefc729fde551d32e3b6473ca696c0820294`,
  facade `site/stm32f4.js` sha256
  `2aef6c80f7eb2aa23cf06fd897e12da75027dc7d4f9062e410da0b00ade0ccc1`
  (carries the §53–§149 waves: real-firmware defect fixes, all-family
  boards, M33/TrustZone port, Helium phases 1–3, debug fabric).
  The frontend mirror is sha-verified against this build at each FE sync
  (AGENTS.md §62/§73); re-measure these hashes after any vendor
  rebuild before quoting them.
- Engine self-tests: `cargo test` in `stm32-periph-wasm` (~999
  `#[test]` attributes in-tree; single-threaded batteries AGENTS.md
  §§65/120/128) plus the owner node tests (wire/regfile/spi_sd_arduino)
  and the `npm test` chain.

## 159. Silicon-completeness sweep: most ✗ cells closed (2026-12-14)

Programmatic census (3,403 claimed slots across 41 SVDs vs SVD
peripheral names): 1,054 unclaimed entries classified —
mechanism-covered (SEC mirror, _S aliases, OTG sub-entries,
HRTIM sub-blocks, SYSCFG window, FSMC span) vs 209 raw
residuals. Verdicts: 11 of 15 ✗ cells were already-claimed
(wrong symbol → ⚠️ with census pins); 4 name-arm gaps
implemented (HDMI_CEC, digitless LPTIM, digitless UCPD +UCPD2
for G071, CEC IRQ defaults); GPDMA/HPDMA/LPDMA new gpdma.rs
register-store skeleton (transfers documented unexecuted);
WB0 ADC proper wb0_layout (SVD resets + tick conversion +
IRQ12); WB0 FLASH_CTRL SVD-seeded resets; WB0 RCC ENR/RSTR
verbatim store. Hidden gaps under ⚠️/✅ also closed: SWPMI
was unclaimed on H7 despite ✅ cells (name arm + IRQ115/76 —
cells corrected ✅→⚠️ here), FMPI2C, UART9-12, SAI3/4, TIM18,
ADC commons, OCTOSPI/DLYBsd claims, N657 _S-alias mirroring.
FEATURES cell changes applied centrally: 17 cells ✗/✅→⚠️
(verified: ADC row WB09KE/WB05KZ ⚠️ live; checker 50×44 0 bad).
Genuinely blocked stands: GTZC access enforcement (§140),
WB0 FLASH_CTRL programming execution (needs JS-confirm channel),
CAN3 filter-bank partition law, FDCAN3 variant selection,
RAMCFG/RISAF/RIFSC/IAC missing law. 13 new census pins
(verified locally 14/14 with gpdma). Nothing committed (ban).

## 160. AE3 REPL: enumeration byte-complete; first-eval kind=83 wall (2026-12-14)

Alif mailbox USB enumeration PASS byte-exact (VID 37C5/PID 16E3,
98B cfg, strings, SET_ADDRESS/CONFIG/LINE_CODING all complete;
OSPI boot passes wait_sr → mkfs → USB init → REPL prompt path
@~107M inst fault-free). REPL is plain MicroPython friendly
(no COBS): submit echo works, first eval UsageFaults in
compile_node — CFSR INVSTATE, bx r3 with r3=compile_function[83]
(table has 60 entries; tab[83]=0x176 in the ELF itself), node
kind should be 4 (PN_simple_stmt_2) but is 83; final reduction
(state 83, NEWLINE terminator 0x1005) reduces generically
instead of pushing state 4. Suspects discriminated next:
LDRH.W post-index aliasing in scan loop @0x8012db04 + NEWLINE
tok_kind byte. Static audit clean (TBH/BFI/BIC/LDRH classes).
No model change this lane. Nothing committed (ban).

## 161. v8m latch lifetime defect fixed; AE3 eval fault reclassified INVSTATE (2026-12-14)

Two conflated defects separated by fault-time capture:
- (A) REAL latch defect: CPU2 creation (cpu2_set_pc_sp →
  Cpu::new) cleared CPU1's V8M/TZ/SECURE_ONLY globals — CPU1's
  field stayed true (decoder correct) while all model paths
  read global=false (v7 semantics). On AE3 the latch was false
  for the entire boot (CCR bit0 NONBASETHRDENA RES1 absent
  pre-fix, present post-fix). Fix: re-latch CPU1's triple from
  its fields after CPU2 construction (order-independent, no JS
  change). Pins cpu2_creation_preserves_cpu1_v8m_latch +
  v8m_unaligned_in_pmsav8_region_no_fault_after_cpu2_creation
  (verified locally 2/2). The §157 fullReset re-apply was a
  no-op for the real path (init_svd_chip doesn't clear latches).
- (B) AE3 eval fault is NOT the latch: CFSR 0x20000 = bit17
  INVSTATE (tree law: UNALIGNED=bit24 cannot produce it) —
  the §160 kind=83 wall (bx to even tab[83]), discrimination
  already spawned. Mpu::is_device already returns false under
  v8m; rsemu check_alignment has no Device arm (verified).
Full suite 1017/1 (stir nvic-lane red, pre-existing).
Nothing committed (ban).

## 162. AE3 kind=83 root-caused: missing ARMv8.1-M CSEL decode; eval prints 42 (2026-12-15)

Discrimination (.pw-scratch/ae3kind83/REPORT.md): all §160 suspects
innocent — db04 LDRH.W post-index traced correct (0xf90→0xf92→0xf94),
NEWLINE tok=5 matched, STRD packing verbatim. Real defect: the
ARMv8.1-M conditional-select family (CSEL/CSINC/CSINV/CSNEG) had no
decoder arm; `cinc r11,r11,ne` (EA5B 9B0B) in mp_parse's AND finisher
(num_not_nil++) decoded as ORR.W r11,r11,r11,lsl#4 = 0, so
simple_stmt (and_ident) emitted node kind 83 instead of unwrapping
to PN_simple_stmt_2=4. Fix: v8m-gated CSEL arm ahead of EA/EB in
thumb.rs exec32 (reg15=zero, flags untouched, Rd=13/15/Rn=13/
fcond≥14 fault, Rm=13 left to legacy arm; TB already declines the
shape). Pin v8m_csel_family_and_ae3_cinc_shape (fail-pre r11=0 →
pass). Full suite 1018/2 (stir + fpu_rejects pre-existing reds).
AE3 probe post-fix: dcac r11 0→1, ALLOW_IDENT unwrap taken, EP2
ends `42\r\n` — first eval complete. Vendor v229. Nothing committed (ban).

## 162. FE mirror refreshed to vendor v229 (45/45 parity) (2026-12-15)

FEMIRROR lane: 31/45 FE copies matched → **45/45 after** (14 files
changed: wasm+glue+d.ts ×3 copies, emulator.js/stm32f4.js ×2).
FE layout note: actual dirs are `stm32f4-emu` (FEATURES prose says
stm32-emu — follow-up). `npm run check:engine-bytes`: stm32f4-emu
all 5 rows SAME (overall exit 1 from pre-existing pico-emu drift,
unrelated). FE-bytes smoke PASS (FE-mirrored glue+wasm boots
usb_cdc_test to "USB init done"). No ?v= literals exist in FE.
28 engine SVDs not yet mirrored (FE carries 13/41) — expansion
agent spawned. FE README md5 provenance tables stale (new md5s in
report). Full record .pw-scratch/femirror/REPORT.md. Nothing
committed (ban; neither tree).

## 163. Test wiring completed (90-token chain); 2 test-expectation bugs fixed (2026-12-15)

Wiring lane: test_nrf24_air + test_n657_blinky were already wired
(uncommitted prior-lane work) — verified, not duplicated. Nine
more wired after md5-verified reads: oled/tft/ltdc (JS framebuffer
parsing), can (raw arbitration complement), rtc (host decode),
buzzer/audio/audio_play (JS-observed semantics), reset_led_pcap.
Unwired inventory (105 test files): 6 EXCLUDED with reasons
(duplicates/matrix-covered/documented-standalone), 2 EXCLUDED-
FAILING test-side bugs — both fixed by parent: test_crc_rng_e2e
expected SECS at bit5 (RM0090: bit2; engine+pins use 1<<2) and
test_sdio_cmd25 expected R1 0x1D00000 (engine+native pins: 0x900
Tran|ready for CMD25/CMD12 alike). Both PASS locally now, wired
into the chain (90 tokens). FE mirror SVDs expanded 13→41/set
(sha parity, bonus f446 boot smoke PASS; FE runner board opt-in
+ md5 provenance remain FE-lane follow-ups). Nothing committed (ban).

## 164. Helium phase 3 record restored (was §144, lost in the AGENTS restructure) (2026-12-15)

Resume-check re-verified on the current tree (flocked):
`mve_phase3_*` 10/10 + full `mve_` family 30/30 PASS; no
half-applied edits in the thumb.rs MVE section (22 phase-3
markers intact; a transient lib.rs compile error during the
check was a concurrent FDCAN lane mid-edit, cleared on retry).
test_versions PASS (vendor v231 at check time — later lanes'
rebuilds supersede the phase-3 v213 bump; their wasm includes
this code).

Phase 3 (landed pre-restructure, §127/§136 deferred surface):
reductions (VADDVA/VADDV/VMLAVA/VMLAV/VMAXV/VMINV), deinterleave
(VLD2/VST2/VLD4/VST4 beat slices), indexed gather/scatter
(VLDRB/H/W.U, VLDRD.U64, VSTRB/H/W/D), complex FP
(VCADD/VCMUL/VCMLA, unfused rounding), FP vector arith
(VADD/VSUB/VMUL/VFMS.F32), narrowing moves (VMOVNB/T.I16/I32,
VQMOVNB/T/U saturating), VIDUP, VSHLC, plus ext tranche
(immediate shifts VSHLI/VSHRI/VRSHRI, VMAXNM/VMINNM.F32,
VNEG.F32). 10 pins `mve_phase3_*` (clang grids p1-p6 in
`.pw-scratch/helium3/`, AE3-verbatim encodings, fail-pre
verified 9/9 by decode-arm neutralization). Collisions caught:
phase-2 VcvtVec opc=7 gate stole VNEG.F32 (exact-shape arm
moved ahead of VfmaVec); Misc1 sz1==3 hard-None required the
imm-shift arm ahead of it.

Remaining AE3 loud surface: VIWDUP.U8/U16 (6 sites),
VRINT* vector forms (tiny), ED-space VLDRB/H .s32/.u32 single
loads (~15 sites). True vgather/vscatter + saturating imm
shifts: 0 AE3 sites. AE3 marker at landing: HP friendly REPL
by ~100M inst, HE frozen imports to 200M, zero faults; camera
path needs a REPL-driving harness, not more MVE. Nothing
committed (ban).

## 165. bxCAN CAN3 claim + CAN2SB shared filter-bank partition (2026-12-15)

Law (RM0430 §32.9.4/32.9.5 + Table 219, RM0090 §32.9.4, ST HAL
HAL_CAN_ConfigFilter, SVD census f407/f413/f746/f765/f767/f769):
CAN1+CAN2 share ONE 28-bank pool programmed only via the CAN1
(master) aperture (CAN2 slave has no registers at +0x200..0x31C);
CAN1 FMR CAN2SB[13:8] (reset 14, FMR reset 0x2A1C0E01) splits
ownership live at RX: CAN1 banks [0,CANSB), CAN2 [CANSB,28);
CANSB=28 -> all CAN1. There is NO CAN3SB field in any SVD/RM:
in triple-bxCAN config CAN3 is an independent master with its
own 14 dedicated banks (F413 @0x40006C00 IRQ 74-77; F765/F767/
F769 @0x40003400 IRQ 104-107; HAL IS_CAN_FILTER_BANK_SINGLE).
Pre-fix model: private per-node pools + fixed 14/14 (filter_off),
FMR write dropped CANSB (`value & 0x3F`), CAN3 unclaimed.

Implemented (can.rs, pool lives on the CAN1 master's fields;
CAN2 compat-window alias at current CANSB via try_borrow master
scan — silicon CAN2 aperture does not exist, documented compat
for in-tree bare-metal guests; CANSB=0-write keeps previous
split, documented compat for FMR=1/0 full-write guests, so
deliberate CANSB=0 (all-to-CAN2) is the one unrepresentable
split). FINIT entry no longer clears filter registers (silicon;
the pre-fix clear-all wiped banks on re-init and failed the
split pin). CAN3 claimed by SVD name arm (f413/f765/f767/f769
maps) with own 14-bank window; mod.rs seat map includes CAN3.
Pins (fail-pre verified): fmr_cansb_field_stored_and_reset_is_14,
cansb_split_boundary_gates_acceptance_per_owner (live repartition
at sb=20), can2_window_aperture_shares_pool_at_cansb,
can3_claimed_on_f413_with_own_14_banks (seats 74-77, bank14
nonexistent), can3_claimed_f767_tx_and_cansb28_all_to_can1
(seats 104-107, TX completes, sb=28 extreme). CAN-area cargo
20/20; full suite 1035 pass / 22 fail all in other lanes' files
(cpu-mem cache, gtzc, siliconloop FDCAN/RAMCFG, wb0-flash,
octospi, rcc-wb — none in can.rs). Node: m0_can PASS; board
matrix can_demo/can_test/can_host_rx 27/27 on the v232 build
(no guest firmware change needed). Both wasm targets rebuilt
(LTO=off, wasm-opt -O4), vendor v231->v232, 41 SVDs byte-identical
before/after. Residuals: FINIT reception gate not implemented
(pre-existing leniency); filter priority/FMI pre-existing;
JS facade onCanRx tap for node 3 needs per-chip CAN3 base
(F413 0x40006C00 vs F7 0x40003400) — follow-up; DBGMCU CAN3
freeze bit differs F4 (APB1FZ2.27) vs F7 (APB1_FZ.13), unwired.
Nothing committed (ban).

## 166. stir_pends_and_gates fixed: per-map NVIC implemented-IRQ count (2026-12-15)

Root cause (widening side-effect, not gate semantics — the
USERSETMPEND asserts all passed): the §147 widening to 512 lines
(`IRQ_COUNT` capacity in nvic.rs) was global for every map, so
STIR's range check `irq >= NVIC_IRQ_COUNT` let STIR 500 pend on
F407 maps (pin: pending_words [131072,0,0,0,16] vs expected
unchanged). Same class in the register arms: ISER/ISPR/ICPR/
IABR/ITNS words up to 16 and IPR bytes to IRQ511 stored/read back
on 90-line silicon.

Fix: `Nvic::irq_count` per instance (default 512 capacity =
minimal/dummy + AE3 maps). `from_svd` derives it from the SVD
interrupt census max+1, resolved through derivedFrom parents
(F407 90, H7 150, N657 195); MHU-carrying stand-in SVDs keep 512
(AE3 UTIMER 467/469/472 appear in no SVD list — the widening's
original purpose). Gates: STIR pends iff `irq_implemented`;
ISER/ICER/ISPR/ICPR/IABR/ITNS mask by `word_mask` (RAZ/WI beyond,
partial word keeps implemented bits); IPR/ext_priority/
is_enabled/targets_ns bounded by the count; set_intr_pending/
pend_inst/clear_pending drop external pends at/above it.
Pins: existing stir_pends_and_gates (F407 boot, STIR500) +
new per_map_irq_count_gates_registers_and_stir (ISER2 partial
0x03FFFFFF, ISER14/IPR500 RAZ, STIR89-ok/90/500-denied at 90,
STIR467-ok at capacity) + nvic_irq_count_from_svd_census_and_
mhu_exception (90/195/150/MHU-512). Gates: stir+wide467+tz_
38/38 green simultaneously; full release suite single-threaded
first clean-tree run 1021 pass / 1 fail (otp_window mem churn,
passes standalone) / 1 ignored; later runs under concurrent
lane churn 1057 pass / 17 fail, all in other lanes' files
(cpu partial-bind, gtzc, octospi, ramcfg/rif, siliconloop) —
zero in nvic/stir. Both wasm targets built (LTO=off); 41 SVDs
byte-identical (aggregate sha 355e0f13…); vendor bumped
230->231 by this lane (CAN lane §165 then built v232 over the
same tree — FE mirror re-sync to v232 is the mirror lane's).
Node smokes: VERSIONS PASS (v232), test_m33_tz PASS, blinky
F407G PASS. Nothing committed (ban).

## 165. bxCAN CAN3 claim + CAN2SB shared filter-bank partition (2026-12-15)

Law (RM0430 §32.9.4/§32.9.5 + Table 219, RM0090 §32.9.4, ST HAL
HAL_CAN_ConfigFilter, SVD census f407/f413/f746/f765/f767/f769):
CAN1+CAN2 share ONE 28-bank pool programmed only via the CAN1
(master) aperture (CAN2 slave has no registers at +0x200..0x31C);
CAN1 FMR CAN2SB[13:8] (reset 14, FMR reset 0x2A1C0E01) splits
ownership live at RX: CAN1 banks [0,CAN2SB), CAN2 [CAN2SB,28);
CAN2SB=28 -> all CAN1. There is NO CAN3SB field in any SVD/RM:
in triple-bxCAN config CAN3 is an independent master with its
own 14 dedicated banks (F413 @0x40006C00 IRQ 74-77; F765/F767/
F769 @0x40003400 IRQ 104-107; HAL IS_CAN_FILTER_BANK_SINGLE).
Pre-fix model: private per-node pools + fixed 14/14 (filter_off),
FMR write dropped CAN2SB (`value & 0x3F`), CAN3 unclaimed.

Implemented (can.rs, pool lives on the CAN1 master's fields;
CAN2 compat-window alias at current CAN2SB via try_borrow master
scan — silicon CAN2 aperture does not exist, documented compat
for in-tree bare-metal guests; CAN2SB=0-write keeps previous
split, documented compat for FMR=1/0 full-write guests, so
deliberate CAN2SB=0 (all-to-CAN2) is the one unrepresentable
split). FINIT entry no longer clears filter registers (silicon;
the pre-fix clear-all wiped banks on re-init and failed the
split pin). CAN3 claimed by SVD name arm (f413/f765/f767/f769
maps) with own 14-bank window; mod.rs seat map includes CAN3.
Pins (fail-pre verified): fmr_cansb_field_stored_and_reset_is_14,
cansb_split_boundary_gates_acceptance_per_owner (live repartition
at sb=20), can2_window_aperture_shares_pool_at_cansb,
can3_claimed_on_f413_with_own_14_banks (seats 74-77, bank14
nonexistent), can3_claimed_f767_tx_and_cansb28_all_to_can1
(seats 104-107, TX completes, sb=28 extreme). CAN-area cargo
20/20; full suite 1035 pass / 22 fail all in other lanes' files
(cpu-mem cache, gtzc, siliconloop FDCAN/RAMCFG, wb0-flash,
octospi, rcc-wb — none in can.rs). Node: m0_can PASS; board
matrix can_demo/can_test/can_host_rx 27/27 on the v232 build
(no guest firmware change needed). Both wasm targets rebuilt
(LTO=off, wasm-opt -O4), vendor v231->v232, 41 SVDs byte-identical
before/after. Residuals: FINIT reception gate not implemented
(pre-existing leniency); filter priority/FMI pre-existing;
JS facade onCanRx tap for node 3 needs per-chip CAN3 base
(F413 0x40006C00 vs F7 0x40003400) — follow-up; DBGMCU CAN3
freeze bit differs F4 (APB1FZ2.27) vs F7 (APB1_FZ.13), unwired.
Nothing committed (ban).

## 165b. CAN3 verification note (duplicate section number, append-order artifact)

The CAN3 lane's §165 record above and the stir lane's §166 share
the 165 slot by completion order (both appended as ## 165-class
records in sequence; numbering collision is clerical only).
CAN3 pins re-verified by parent post-quota:
cansb/can3_claimed/fmr_cansb + siliconloop fdcan claims 6/6 PASS
(the duplicate-lane snapshot reds were transient mid-edit
states). stir_pends_and_gates + wide-467 + tz_ 38/38 green at
lane close (§166). Nothing committed (ban).

## 167. WB0 FLASH_CTRL programming execution: COMMAND macro engine (model B) (2026-12-15)

Determined model B (not F4 CR/KEYR): SVD COMMAND enum + HAL
stm32wb0x_hal_flash{,_ex}.c — ADDRESS=((addr-NVM_BASE)>>2),
DATA0..3, COMMAND opcode (ERASE 0x11/MASSERASE 0x22/WRITE 0x33/
MASSREAD 0x55/SLEEP 0xAA/WAKEUP 0xBB/BURSTWRITE 0xCC/OTPWRITE
0xEE/KEYWRITE 0xFF), poll IRQRAW CMDDONE. Implemented in
flash_ctrl.rs: erase queue (2K page at ADDRESS<<2 page-aligned,
mass = family window, JS-clamped), program queue
queue_flash_program(addr,[u32;4],n:u8) -> flash_take_program ->
cpu.flash_program_word (NOR, mem.rs) -> flash_program_applied
(Peripherals dispatch; FlashCtrl completes on either confirm);
tick busy windows (W16/B32/OTP16/E128/M640/quick4) complete
in-model absent JS confirm (flash.rs MER contract); CMDSTART
at issue/clears at completion; busy-issued COMMAND -> CMDERR
dropped; idle-illegal/forbidden-burst (CONFIG DIS_GROUP_WRITE)
-> error|CMDDONE; SLEEP gates all but WAKEUP (bit5); IRQSTAT =
masked IRQRAW view, both w1c; unmasked flags pend FLASH_IRQn 0;
PAGEPROT segments (RM0505 SIZE/OFFSET) block WRITE/BURST/ERASE
(complete, queue nothing; MASSERASE not gated). Pins:
wb0_write_word/burst_write(+dis_group)/page_erase/mass_erase/
illegal_command/command_while_busy/busy_window_ticks/sleep_gates/
irqstat_masked_w1c/keywrite_massread/burst_erase_alignment/
pageprot_blocks + mem wb0_flash_program_word_is_nor_and_clamped
(wb0/flash_ctrl filter 21/21 PASS post-merge; two WB0-FLASH lanes
ran concurrently and merged — queue/mem/JS pieces deduplicated
to one set). Guest proof: firmware/wb0_flash_test (cortex-m0plus
bare metal, HAL-shaped sequence, marker WB0 FLASH PASS) via
site/test_wb0flash.mjs PASS on vendor v233 build (both wasm
targets rebuilt LTO=off + wasm-opt -O4, 41 SVDs byte-identical,
emulator v63). Matrix: WB09KE Internal FLASH ⚠️->✅ (own-map
guest proof); WB05KZ stays ⚠️ (shared model, no chip-specific
proof). Residuals: OTPWRITE queues at OTP base but the apply
drops (ROM window has no backing store — documented in code);
MASSREAD LFSRVAL value is a store (READOK+CMDDONE modeled);
KEYWRITE keys are the DATA0..3 stores HAL reads back.
Nothing committed (ban).

## 168. WB0 FLASH_CTRL execution: COMMAND macro engine (model B) (2026-12-15)

Determined Model B (not F4 CR/KEYR): SVD COMMAND enum +
HAL stm32wb0x_hal_flash{,_ex}.c — ADDRESS=((addr-NVM_BASE)>>2),
DATA0..3, COMMAND opcode (ERASE 0x11/MASSERASE 0x22/WRITE 0x33/
MASSREAD 0x55/SLEEP 0xAA/WAKEUP 0xBB/BURSTWRITE 0xCC/OTPWRITE
0xEE/KEYWRITE 0xFF), poll IRQRAW CMDDONE. Implemented in
flash_ctrl.rs: erase queue (2K page at ADDRESS<<2 page-aligned,
mass = family window, JS-clamped), program queue
queue_flash_program(addr,[u32;4],n:u8) -> flash_take_program ->
cpu.flash_program_word (NOR, mem.rs) -> flash_program_applied
(Peripherals dispatch; FlashCtrl completes on either confirm);
tick busy windows (W16/B32/OTP16/E128/M640/quick4) complete
in-model absent JS confirm (flash.rs MER contract); CMDSTART
at issue/clears at completion; busy-issued COMMAND -> CMDERR
dropped; idle-illegal/forbidden-burst (CONFIG DIS_GROUP_WRITE)
-> error|CMDDONE; SLEEP gates all but WAKEUP (bit 5); IRQSTAT =
masked IRQRAW view, both w1c; unmasked flags pend FLASH_IRQn 0;
PAGEPROT segments (RM0505 SIZE/OFFSET) block WRITE/BURST/ERASE
COMPLETE, queue nothing). Pins:
wb0_write_word/burst_write(+dis_group)/page_erase/mass_erase/
illegal_command/command_while_busy/busy_window_ticks/sleep_gates/
irqstat_masked_w1c/keywrite_massread/burst_erase_alignment/
pageprot_blocks + mem wb0_flash_program_word_is_nor_and_clamped
(wb0/flash_ctrl filter 21/21 PASS post-merge; two WB0-FLASH lanes
ran concurrently and merged — queue/mem/JS pieces deduplicated
to one set). Guest proof: firmware/wb0_flash_test (cortex-m0plus
bare metal, HAL-shaped sequence, marker WB0 FLASH PASS) via
site/test_wb0flash.mjs PASS on vendor v233 build (both wasm
targets rebuilt LTO=off + wasm-opt -O4, 41 SVDs byte-identical,
emulator v63). Matrix: WB09KE Internal FLASH ⚠️->✅ (own-map
guest proof); WB05KZ stays ⚠️ (shared model, no chip-specific
proof). Residuals: OTPWRITE queues correctly but the apply
drops (WB0 ROM window has no backing store — documented);
MASSREAD READOK latches unconditional; LFSRVAL store. Completion
timing modeled. Nothing committed (ban).

## 169. Multi-load partial-bind abort + class-2 residue classified (2026-12-15)

Follow-up to §148 (snapshot-restore). The deferred channels complete a
faulting multi-access instruction with dummy data past the faulting
element; rsemu binds per element (DDI 0403E.b B1.5.10: loaded-before
stays bound, faulting/later registers unchanged, base restored).
Now exact in the decoder: `system::FAULT_SEQ` bumps on every successful
pend_* latch; thumb.rs multi-access arms (PUSH16/POP16/STMIA16/
LDMIA16, wide LDM/STM incl. POP.W/PUSH.W, LDRD/STRD, VLDM/VSTM/VPUSH/
VPOP both forms) snapshot it and abort at the first element that
changes it — faulting destination unwritten, no writeback, SP/base
restored (unless Rn itself already loaded), r15 left at the insn for
the loop-top precise raise. Fused paths unchanged (documented
residual). Pins (fail-pre verified: faulting Rd was 0 in all):
`ldmia_partial_bind_on_busfault`, `pop16_partial_bind_on_busfault`,
`ldrd_second_word_fault_binds_first_only`,
`pushw_partial_store_aborts_and_restores_sp` (MPU subregion-isolated
deny on exactly the deepest store word), `vldmia_partial_bind_on_busfault`.

S6 recount on this tree (200/800 random + curated): 205/240 PASS,
891/1040 PASS. Class-2 sub-shapes: stacked-PC diffs remain 0;
reg-zeroed lines 26 → 19 vectors, ALL classified non-multi-load
(corpus generates no LDM/POP/LDRD insns): rand016 = class-10
FSMC-window benign-0 (documented policy, untouched); rand137 =
MRS-sysm decode split; rand451/rand489/rand588 = branch-even/
INVSTATE routing (class 12); rand324/rand730 = fetch-attribution
BX-to-0 family; rand381/rand599/rand981 = addr-0 alias (class 6);
remainder = USG-vs-BF handler-routing splits downstream of
alignment/bus precedence. Ram-only residue (4) = return/fetch frame
words (class 9/11 residue). UNALIGNED CFSR-only (22): reclassified
with code evidence — rsemu banks MMFSR/UFSR by target state
(`set_cfsr_of`, swap_masked 0xFFFF00FF, BFSR shared) while ours is
one shared Scb.cfsr word, so the sticky is cross-state visible;
harness reads differ by bank. Identified-ours, scoped out of this
lane (SCB banking surgery, class-9 follow-up).

Gates: cargo 1076/1076 single-threaded (first fully-green run in
several lanes); precise_* + partial pins green; test_mpu PASS,
test_fpu_irq PASS, probe_freertos PASS. Both wasm targets rebuilt
(flock, LTO=off, wasm-opt -O4 via build:wasm), 41 SVDs restored
cmp-clean; vendor v234/__doomVer 242, app 156, emu-worker 92,
doom 168/worker 185. Nothing committed (ban).

## 170. FDCAN3/RAMCFG/RISAF law hunt: all three closed (2026-12-15)

Full record `.pw-scratch/lawloop/LAW.md`. (1) FDCAN3 variant:
G474 FDCAN3 is REAL (DS12229 + RM0440 §44 + SVD @0x40006C00 —
the §159 "superset artifact" note was wrong); N6 three modules
+ shared 2560-word RAM (Zephyr dtsi offsets); H7/U5/H5 SRAMCAN
strides from SVD/CMSIS. Name-claim follows SVD presence,
variant by FDCAN_SIDFC, IRQs+RAM geometry from census facts.
(2) RAMCFG implemented (ramcfg.rs): ECCE/SRAMER gates, SRAMBUSY
self-clear window, WPR/ECCNMI sticky; RM0486 resets override
all-zero SVD resetValues (conflict documented). (3) RISAF/RIFSC/IAC
implemented storage+locks (rif.rs) per RM0486 §6.4/§8.6;
enforcement predicates pinned but denied-outcome is the §140
GTZC-class blocker (needs mem hooks over 192 RISUP indexes +
DMA CID attribution) — documented store. The 4 red lawloop pins
were model defects (register-name exactness + 0x400 slot cap
cutting PPSR@0xFB0/RAMCFG@0x480+), fixed model-side, pins
untouched. Verified locally 19/19 (lawloop+ramcfg+rif filtered);
full suite 1076/0 at lane close. Versions v235. Adjacent finding:
G491 FDCAN2 SVD omission (LAW.md). Nothing committed (ban).

## 171. MPCBB/TZIC access enforcement implemented (RM0456 §5.4.2, rsemu-transcribed) (2026-12-15)

Closes §140 blockers (i)(ii)(iv) (+(v)): gtzc_judge in
Peripherals consulted in mem.rs after SAU+MPU, loop-top fetch
gate in cpu/mod.rs, fast_plain stands down under enforcement.
Outcome table per RM0456: NS data→Secure RAZ/WI+flag; NS
fetch→Secure bus error+flag; S data→NS block RAZ/WI+flag
unless SRWILADIS; S fetch→NS bus error+flag; S data→NS
peripheral passes; S fetch→peripheral bus error; unpriv data→
priv silent RAZ/WI (no flag/error); unpriv fetch→priv bus
error no flag; NS SECCFGR/PRIVCFGR reads authorized; NS→TZIC
RAZ/WI+flag (Secure-only §5.5); fetch from GTZC regs bus error.
TZIC functional: SR latch, FCR W1C, IER mask, level IRQ8 =
OR(SR&IER) re-evaluated on set/write/clear (discriminator
pinned). Storage gates completed (TZSC per-bit §5.6.2/5.6.5,
SP gates, L5 no-PRIV judge). 18 gtzc pins green (verified
locally); TF-M compat: NS entered @1,620,000 identical to
§137 baseline with enforcement live. Remaining stores:
MPCWM watermark gating (rsemu parity), non-TZSC TZIC sources,
DMA master attrs, INVSECSTATE RCC consumer, deep-offset judge
coverage. Versions v236. Nothing committed (ban).

## 172. Boot2 HCI deafness RESOLVED (works now); pbdrv drain residual remains (2026-12-15)

Two-boot probe (genuine IWDG expiry via RLR=0): boot2 HCI
transport works end-to-end — Reset CC accepted @750 steps,
epoch-2 ops byte-identical to healthy boot1 (0xc03, 0x1001,
patch×26 … 0x2017×2), deaf=false. Mechanism code-verified:
watchdogReboot→fullReset→reinitModel installs fresh Usart
(empty rx_buf by construction) + reset_runtime_state clears
DMA mirrors/queues; UART_OUTPUT preservation is TX-only,
irrelevant to RX. No BKPR involvement (driver sources clean,
BKPR0-3 zero both sides). §102 loose end CLOSED.
Residual (spawned): boot2 REPL still doesn't drain — USB
re-enumerates, HCI init completes, identical poke fires, guest
stays in pbdrv_init (SS 2/48, no adv-enable cmds, no
START_REPL) — pbdrv busy-drain class, not reset residue.
Nothing committed (ban).

## 173. INVSECSTATE RCC consumer: documented-store close (census verdict) (2026-12-15)

Full record .pw-scratch/invsec/REPORT.md. Demand census (~/fwzeph):
INVSECSTATE=1 setters ZERO (all 89 InvertSecureState hits are HAL
defs; TF-M target_cfg round-trips reset 0 via Get/ConfigMem,
mutating only Sec/Priv arrays); Zephyr boards/soc/drivers ZERO;
SRAMxEN writers ZERO (Zephyr clock drivers, TF-M Src, HAL RCC Src,
emulator firmware/); TF-M RCC_SECCFGR writes also ZERO. Law sharpened:
selection predicate verbatim (RM0456 §5.8.1/§5.11.1 + H563 SVD enums:
clock-secure = any-secure-in-MPCBB XOR INVSECSTATE, per-instance);
RM0456 Ch.11 fetched — §11.5.1 pins the SECCFGR-class observable (NS
read 0 / write ignored / no event) but Table 117 has no SRAM row and
Ch.11 never mentions INVSECSTATE/MPCBB (0 hits): MPCBB-clock
observable + scope (ENR vs SMEN — L5 has SMEN-only bits — vs H5 LPEN)
unpinned. rsemu-dev-stm32 explicitly storage-only ("RCC and the ports
do not listen") — §171 judge parity. Reset SRAMxEN=1 makes the gate
unobservable for compliant guests. Verdict per task rule (zero demand
AND rsemu store): documented-store close; gtzc.rs header already
states it; CR bit30 store pin stands (gtzc 18/18 single-threaded
under flock). Unblock: RM text naming the MPCBB-clock observable/
scope, or a silicon-proven INVSECSTATE=1 guest. No Rust touched,
versions v236 unchanged. Nothing committed (ban).

## 174. SCB CFSR banking: MMFSR/UFSR per-state, BFSR shared (2026-12-15)

Banked law verified in rsemu (set_cfsr_of pre-escalation target,
swap_masked 0xFFFF00FF, BFSR shared). Implemented: cfsr_ns/mmfar_ns
banks in Scb, tz_swap_cfsr in tz_swap_banks, latch_cfsr_of helper;
pend_stkof converted from post-switch live-RMW to explicit
target-bank latch. Pins tz_cfsr_mmfsr_ufsr_banked_per_state +
tz_cfsr_bfsr_bfar_shared_both_states (fail-pre: Secure 0x82
leaked into NS). S6 recount: 891→973 PASS (diffs 149→67), all
83 baseline CFSR-only diffs closed except rand168 (BFARVALID
over-latch, separate). Deliberate divergence kept: rsemu's
BFHFNMINS-hidden BFSR/HFSR/BFAR NS masking NOT implemented
(pin spec requires BFSR visible both states — documented).
Guest CFSR write stays store-semantics (pre-existing).
Full suite 1080/0 at lane close. Nothing committed (ban).

## 175. Boot2 pbdrv drain: CPACR poke must re-apply after watchdog reboot (2026-12-15)

Two-boot discrimination complete: boot1-vs-boot2 snapshots
identical at poke (busy, processes, BKPR, OTG regs). Root cause
is harness artifact: create-time CPACR poke stands in for the
bootloader's FPU enable; watchdogReboot→fullReset clears CPACR
(silicon-faithful), boot2's first VFP compute then NOCPs into
the fault handler (SS frozen 2/48). Guest never enables FPU
itself (no CPACR literal in binary). Re-applying the poke at
boot2 reset-send → boot2 REPL PASS (print(40+2)=3 over the
full two-boot cycle). On silicon the bootloader re-enables FPU
on every reset including IWDG — harness must re-apply, same
class as GPIO/RTC carve-outs. No model defect. Nothing
committed (ban).

## 176. Firmware hunt loop: F722 CLI PASS (6 defects), L496 shell PASS, FMUv2 §70, H743 guest wall (2026-12-15)

Queue exhausted 4/4. (1) PX4 FMUv2: banner + Pixhack-detect then
loud halt @8.8M (BFAR heap_end → poisoned stack → 0xf0f0f0f0);
bit-identical F407 map, cadence-sensitive = §70 family; Fault
Log Armed not reached (fault precedes peer attach). (2) Betaflight
F722 unified 2026.12.2: CLI banner PASS after 6 defects fixed+
pinned (scalar VMAXNM/VMINNM + VSEL + VRINTA/N/P/M/R/Z/X arms,
small-F7 OTP window 0x1FF07800, ITCM fetch prefers mapped RAM
when alias_data_low=false, UART7/8 guarded slots on F405/F415
seats 82/83). (3) Betaflight H743 unified: no banner in 1B inst
fault-free watch (USB never enables, micros/delay loops) —
faithful-guest/harness wall, needs preset/IMU-peer lane.
(4) Zephyr nucleo_l496zg shell PASS (uart:~$ + help + version;
harness map fixes only). Full record .pw-scratch/fwhunt3/REPORT.md.
Nothing committed (ban).

## 177. WB0 FLASH residuals closed: CMDSTART stay, DIS_GROUP single-write, OTP store (2026-12-15)

(1) CMDSTART: already silicon-correct in tree (complete() never
clears it; only w1c does — pins cover JS-confirm + tick paths).
(2) DIS_GROUP_WRITE=1: already fixed in tree (BURSTWRITE queues
DATA0 as single word per RM0505 §9.3.2, PAGEPROT first; pin
wb0_dis_group_write_burst_lands_single_word). (3) OTPWRITE apply
drop FIXED: FlatMemory gains wb0_otp backing store (1KB @
0x10001800); flash_program_word NOR-applies into it (whole-word
drops at straddle/past-end mirroring flash arm); reads consult
it under the WB0 flash-base gate (read8/read_range overlay);
guest stores still drop (macro-only programming); clone_memory
copies it. Pins wb0_otp_program_applies_nor_and_reads_back +
wb0_otpwrite_queues_at_otp_base (verified locally in filter).
E2E probe PASS (0x0BADF00D readback @0x10001810). Residuals
documented: past-store OTP offsets drop; DMA read_ram_byte
doesn't consult OTP store (pre-existing ROM-window class).
Full suite 1095/0 at lane close. Nothing committed (ban).

## 178. TZIC aware sources + deep-offset judge coverage landed (2026-12-15)

Closes the §171 residuals "non-TZSC TZIC sources" and "deep-offset
judge coverage"; DMA master attrs verdict = documented store.
Record .pw-scratch/tzicsrc/REPORT.md (source map with per-bit SVD
citations for U5/H5/L5; RM0456 ch.3/5/7/10/11/15/17/18/23/52/63/64
fetched to the scratch).

Deep offset: gtzc_judge_port windows follow claimed slot spans
(slot-exact containment first: PKA +0x2000, OTG_FS +0x5000), fallback
= nearest preceding port with window max(0x400, slot span, silicon
override: DMA2D 0xC00 CLUTs, H5 ETH 0x1170). Pins
gtzc_enf_deep_offset_port_windows (PKA+0x800 mem-level, OTG+0x900,
DMA2D+0x800, TIM2/TIM4 non-swallow).

Aware sources (gtzc_judge_aware + gpdma.rs internal gates): FLASH_REG
(all geoms, §7.5.1 offset sets) and FLASH pages (geom1 only —
SECWM/SECBB predicate from the u5_store; H5/L5 Flash models carry no
SECWM seats = store); GPDMA1/2+LPDMA1 channels (§17.4.14/§18.4.14,
judge raises GPDMA1F/GPDMA2F/LPDMA1F + gpdma.rs may_touch/SECCFGR
write gates rsemu-faithful); SECCFGR-write-only event class for
RCC (§11.5.1 — secured bits explicitly NO event, Table 117 masking
is a model-internal store), PWR (§10.8.1), EXTI (§23.6.6), SYSCFG
geom1 (§15.2.2 + CSLCKR any-access). Stores with reasons pinned in
REPORT: RTC/TAMP (no faithful SECCFGR seats in-model), OTFDEC
(event law unpinned in ch.52), H5 SBS (RM0481 unfetched), L5
SYSCFG/DMA1/DMA2/DMAMUX1 (RM0351 unfetched / no seats), FLASH INV
+ HDP, per-bit secured-function masking in RCC/PWR/EXTI/SYSCFG.
DMA attrs: GPDMA/LPDMA execute no transfers here, L5 DMA has no
SEC/PRIV seats, DMA2D runs in JS — missing pieces itemised
(DmaTransfer fields + service_sync_dma/JS-drain judge calls).

Pins (fail-pre 6/6 verified): gtzc_enf_deep_offset_port_windows,
gtzc_enf_flash_reg_and_memory, gtzc_enf_gpdma_channel_and_deep,
gtzc_enf_aware_config_write_flags, gtzc_enf_h5_l5_aware_spots,
gpdma_seccfgr_gates_and_channel_may_touch. Gates: gtzc+gpdma+flash
77/77 PASS single-threaded under flock; dma/mpu/tz_/rcc filter
145 pass / 1 fail (rcc wb_layout shift-overflow = concurrent
lane's rcc.rs WIP, untouched here). Both wasm targets rebuilt
(flock, LTO=off, wasm-opt -O4), 41 SVDs cmp-identical after
restore, vendor v239->v240, test_versions PASS. Node: test_m33,
test_m33_tz, test_dma2d, test_dma, test_flash all PASS.
Nothing committed (ban).

## 179. §165 CAN3 residuals closed: facade node-3 poll + DBGMCU freeze (2026-12-15)

(1) JS facade onCanRx/onCanTx for node 3: stm32f4.js CHIPS gain
CAN3 for the four SVD-CAN3 maps (f413zh/f765ii/f767zi/f769i — census
of all 41 SVDs; F746/F756 have NO CAN3 seat) with per-chip
`can3Base` (F413 0x40006C00, F7 trio 0x40003400 — the seat differs,
CAN_BASE global {1,2} can't carry it). _pollEvents resolves base
per node (undefined seat = skip), _evLast seeds node 3. Proof:
test_stm32f4_api Test 6b (fail-pre: can list + no fire; post:
onCanRx(3,0x123,3,[AA BB CC])) ALL PASS.
(2) DBGMCU CAN3 freeze: law corrected vs §165 shorthand — ST CMSIS
headers (Arduino 2.12.0 cache) show a SINGLE APB1FZ @0x08 on F413
with DBG_CAN3_STOP at bit27 (no separate APB1FZ2 register in the
struct); F765/F767/F769 bit13 (f769 SVD DBG_CAN3_STOP@13 concurs).
Wired: dbgmcu_frozen_can3(sys, base) + Can.mmio base set by mod.rs
at construction (seat-presence detection is ambiguous — F7 CEC
squats 0x40006C00, F413 I2S2ext squats 0x40003400). Consumer (CAN
has no TIM-style counter tick; staging/reception are synchronous):
receive_frame gated while frozen; stage_mailbox latches TXRQ +
holds (tx_held), tick() re-stages on resume. CAN1/CAN2 freeze bits
(25/26, previously stored-only) gain the same consumer. Pins
fail-pre verified: can3_freeze_bit_position_is_family_law (dbgmcu),
can3_freeze_gates_rx_and_holds_tx_until_resume (can). Gates:
can::tests 12/12 + dbgmcu 3/3 single-threaded under flock; full
suite 1094/1 (rcc wb_layout = concurrent lane WIP, untouched).
Both wasm targets rebuilt (flock, LTO=off), 41 SVDs byte-identical
(aggregate sha 355e0f13…), vendor ->v242 (re-checked at bump;
concurrent lanes had moved it 237->241 during this lane).
Node: can/can_inject/candemo/m0_can + api ALL PASS.
Nothing committed (ban).

## 180. MPCWM watermark gating implemented (closes the §171 residual) (2026-12-15)

Law (record .pw-scratch/mpcwm/LAW.md): RM0456 §5.4.2/§5.4.3/§5.6.8-10
+ HAL MPCWM switch + CMSIS bases; RM0438 §5.3.2/§5.5.6-7 for L5.
Grant: SREN && LENGTH!=0 subregions, START/LENGTH x granularity
(128K external, 32B BKPSRAM), saturation clamp at window size,
A∩B overlap = SEC/PRIV AND (Tables 36/37), default SEC+PRIV at
TZEN=1 (NS+NPRIV pass at TZEN=0). Denied outcomes = the §171 MPCBB
table minus SRWILADIS (MPCBB-only per §5.4.2): NS->SEC data
RAZ/WI+flag, fetch bus error+flag; S->NS watermark RAZ/WI+flag
(data) / bus error+flag (fetch); unpriv->PRIV silent data RAZ/WI,
fetch bus error no flag. rsemu-dev-stm32 itself is storage-only
for MPCWM (no outcome to transcribe there). Windows: U5 MPCWM1
OCTOSPI1 0x90000000, 2 FMC_BANK1 0x60000000, 3 FMC_BANK3 0x80000000,
4 BKPSRAM 0x40036400/0x50036400 2K (NOT 0x38800000 — that is H7),
5 OCTOSPI2 0x70000000 (all 256MB, flags SR4.16/17/17/18/19); H5
same + MPCWM3B->FMC_SDRAM_BANK_1 0xC0000000, MPCWM4B->
FMC_SDRAM_BANK_2 0xD0000000, BKPSRAM 4K (flags 18/19/19/19/20/19);
L5 NSWMR scheme (NS areas, flags SR3.2/3/3). TF-M never programs
MPCWM (platform grep + tfm_s.elf literal scan) — defaults stand.

Implemented: `gtzc_judge_mpcwm` (+L5 NSWMR arm) behind the
existing gtzc_judge hook (mem.rs data + loop-top fetch);
write_tzsc SRLOCK arm gated off for geom3 (L5 0x40 = MPCWM3
ANSR, no CFGR/SRLOCK). Pins fail-pre 5/5 -> pass:
gtzc_enf_mpcwm_octospi1_default_and_subregion (default SEC,
subregion open, S->NS no-escape, straddle, fetch rows, PRIV
silent/fetch), _bkpsram_32b_subregion, _overlap_and_saturation,
_h5_sdrambank_and_bkpsram_judge, _l5_nswmr_judge. Gates
(single-threaded, flock): gtzc 28/28, tz_ 36/36, mpu 13/13,
mem 41/41, full suite 1095/0 at lane build; gtzc filter
re-verified 28/28 on the merged tree after the §178/§179 lanes.
Builds: both targets (flock, LTO=off, wasm-opt -O4), 41 SVDs
byte-identical after restore (aggregate 355e0f13...); this lane
bumped vendor v239->v241, the §179 lane then rebuilt the merged
tree ->v242 (shipped bytes include MPCWM; test_versions PASS
@v242). TF-M compat on the v242 bytes: probe_ns2 30M, NS ENTERED
@1,620,000 (= §137/§171 baseline), faulted=false, TF-M/Zephyr
markers present; test_m33 + test_m33_tz PASS.
Residuals: L5 MPCWM3 flag = shared MPCWM2F bit3 inference (no
MPCWM3F in L552 SVD/CMSIS); L5 NSWMR saturation-on-write
readback truncation not stored (judge clamps; HAL writes
in-bounds); CFGR/R reserved-bit masking not stored (verbatim
storage, judge extracts defined bits; rsemu masks); DMA-master
MPCWM attribution (DMA unjudged, §171 store stands); FEATURES/
docs GTZC-row sync left to parent. Nothing committed (ban).

## 181. INVSECSTATE RCC-clock consumer implemented (geom1+3; geom2 pinned) (2026-12-15)

Revisit of the §173 documented-store close with fetched-current RM
text (full record .pw-scratch/invsec2/REPORT.md). Law now pinnable:
predicate RM0456 §5.8.1/§5.11.1 + RM0481 §5.8.1 (clock_is_secure =
any-secure-in-MPCBBz XOR INVSECSTATEz, per instance); observable =
RM0456/RM0481 §11.5.1 secured-bits class ("Nonsecure read returns 0
and write accesses are ignored. No illegal access event is
generated" + "clock enable during low-power modes control bits...
are also secure in RCC_AHBxENR...RCC_AHBxSMEN..."); scope per Ch.11
tables/SVD census (U5 SRAM1-4 EN+SMEN, H5 EN+LPEN, L5 SMEN only;
AN5371 Table 39 corroborates L5 SMEN). Implemented:
gtzc_rcc_sram_clock_mask in gtzc.rs (0 when enforcement off/TZEN=0),
applied in rcc.rs u5 default arms (U5) + wb AHBxSMENR arms (L5);
NS read0/write-preserve per bit, no TZIC event, Secure unaffected,
reset defaults unchanged. H5 (geom2) table+predicate pinned in
gtzc.rs but unapplied: H5 RCC takes no u5/wb flip (APB1ENR1+ICSCR1
discriminator absent on stm32h563 SVD) — waits for H5 RCC reseat.
SRAM4AMEN/SRAM5-6/BKPSRAMEN excluded (documented). Demand census
unchanged (HAL plain macros, TF-M zero setters — law-only landing,
§173's unblock condition met by RM text, not by a guest). Pin
gtzc_enf_rcc_sram_clock_bits_follow_mpcbb_invsecstate (fail-pre
mask-neutralization verified). Gates single-threaded under flock:
gtzc 30/30, rcc 19/19, tz_ 36/36; both wasm targets rebuilt
(LTO=off, wasm-opt -O4), 41 SVDs byte-identical (355e0f13…),
vendor v242->v243, test_versions + test_m33 + test_m33_tz PASS.
Nothing committed (ban).

## 182. GTZC-class residuals: L5 MPCWM flags corrected + DMA-master attribution (2026-12-15)

L5 (RM0438 §5.3.3/§5.7.6 + CMSIS, full record .pw-scratch/l5flag/LAW.md):
MPCWM3 is real (FMC_NAND), sharing FMC_MEMF bit2 with MPCWM2 (NOR);
OCTOSPI1_MEMF is bit3 — §180 had the bits swapped (L552 SVD names
MPCWM1F@2/MPCWM2F@3 misled; RM/CMSIS win). Fixed in gtzc.rs L5_MPCWM
((1,2,3) OCTOSPI, (1,2,2) FMC both), pin updated fail-pre + BKPSRAM row
(no L5 MPCWM BKPSRAM window exists — TZSC port, not watermark).
DMA attribution (.pw-scratch/dmaattr/): L5 classic DMA1/2 CCR
SECM/SSEC/DSEC/PRIV snapshot at stage (F1 mask widened geom3);
DMA2D TZSC bits → job words 14/15, JS judge per line (geom1);
F4/MDMA/BDMA inherit-snapshot (judge inert, no SEC seats);
GPDMA/LPDMA channel_master_attrs ready (skeleton, no transfers).
DmaTransfer{src_secure,dst_secure,privileged} + gtzc_judge_ctx +
gtzc_judge_dma_side; all gated on gtzc_enforcement(). Pins
dmaattr_l5_snapshot_judge/gtzc_enf_dma2d_job_attrs fail-pre→pass;
TF-M probe nsAt=1620000 identical baseline. Nothing committed (ban).

## 183. Yellow-proof wave 1: H7/F7/G4/F0 columns (2026-12-15)

Honest-bar proof upgrades (chip-specific e2e/pin only; checker 50x44 0 bad):
H742II 1->9 OK, H750VB 1->11 OK (eth trios h742/h750 + fpdp twins +
blinky + functional-readback pin: GPIO/EXTI/WWDG, FLASH ACR, LTDC SSCR,
CRC vector, RNG drain, OTG2 seat; H750-only CRYP AES + HASH SHA256
vectors). F767ZI CAN ->OK (can3 pin on own map + freeze bit13).
G431KB UCPD ->OK (CFG1 write/readback on own map).
F042F6/F072RB/F030R8 DMA ->OK (per-map MEM2MEM behavioral pins);
F072RB USB ->OK (Zephyr cdc_acm enumeration+echo at F072 sizes).
Everything else deliberately held: slot/census-only evidence does not
upgrade datapath rows (boot proves only RCC/FLASH/GPIO/SysTick/USART).
M33 quintet + N657X0 lane still running at record time.
Nothing committed (ban).

## 184. Yellow-proof wave 1 (cont.): M33 quintet + N657X0 (2026-12-15)

3 upgrades (checker 50x44 0 bad; .pw-scratch/m33prove/REPORT.md):
U585AI QUADSPI ->OK (TF-M e2e Arm A BL2 OCTOSPI2 indirect path on
stm32u585.svd + octospi datapath pins); U585AI Internal FLASH ->OK
(guest OPTR/BOOTADD0/SECWM reads through U5 seats — flagged: program
apply not guest-proven on-map); L552ZE DMA ->OK (dmaattr L5 snapshot
pin on stm32l552.svd — flagged: mem2mem only, DMAMUX unexercised).
Held: GPIO/EXTI/watchdog composite (blinky = PA5 toggle only),
CRYP/HASH/RNG/PKA (TF-M attribution unprovable), U585/H563 DMA
(GPDMA skeleton), H573/L562/N657 (blinky/census tier only).
Wave-2 M33/N657 functional-pin lane spawned. Nothing committed (ban).

## 185. AE3 imlib: sensor detected, kernels end-to-end (2026-12-15)

Furthest marker: REPL 42 -> image.Image/get_pixel -> get_statistics()
-> median(3) returns {64x48 rgb565} -> debayer to_grayscale completes
(vdebayer_load_rows_inner); PAG7936 sensor detected (Chip ID 0x7936,
@0x40) + csi.CSI()/reset()/pixformat() pass. 5 defects fixed+pinned:
VCVTR EE-space arm (fpu_vcvtr_ties_away); MLAVA misclaim gate
(bits11:9=111 — vmov.f32 s15 decoded as VMLAVA, corrupted pointers);
VIWDUP/VDWDUP wrap semantics (QEMU oracle, VDDUP bit12 split);
VMOV lane<->GP unified decode; AlifI2c NACK law (TX_ABRT latch, no
phantom RX queue). Snapshot walls: framesize(QQVGA) register prog vs
zero regfile; no Alif CSI/DCMIPP capture model (no frame source).
Verified locally: mve_+vcvtr+viwdup 33/33, versions v244 PASS.
Full record .pw-scratch/ae3imlib/REPORT.md. Nothing committed (ban).

## 186. FE NRF24 dual-peer wiring landed (FEATURES #8 residual closed) (2026-12-15)

FE tree (wt-stm32f4) only; engine untouched, nothing committed either tree.
Census: runner buildBusSpecs already registered one spiRegfiles entry
per NRF24 module and add_spi_regfile links pairs at registration — the
one gap was the CE-flush hook never being called (MAX_RT retained head
could never retry). Fix: runner records per-peer {peri,cs,cePin},
nrfCePoll samples CE from GPIO ODR and calls spi.nrfAirFlush on rising
edges (feature-detected, deduped). FE vendored bytes lag engine by hash
but already carry the full air API (proven by execution, not a blocker).
Proof: nrf_air_test guest all 19 markers PASS on FE bytes; runner-shape
probe phases 1-3 PASS, phase-4 retained head delivered ONLY after host
flush (NOFLUSH=1 control fails phase 4); unit test 2/2 PASS. Residuals:
JS RadioEnvironment is telemetry shadow (engine regfile is wire truth);
CE sampled per slice; both radios share default bus. Full record
.pw-scratch/fe_nrf24/REPORT.md. Nothing committed (ban).

## 187. Smallprove: last single-digit ⚠️ columns closed (2026-12-15)

All 8 remaining ⚠️ cells on F413ZH/F412CE/F446RE/F469II/H743ZI/H745ZI
upgraded to ✅ (checker 50×44 0 bad; all six columns 0 ⚠️) via
test-only native pins through each chip's own SVD map
(`smallprove_tests` in peripherals/mod.rs, 7 pins PASS): F413ZH LPTIM
`f413_lptim_counter_through_map` (ARR/CMP counter, CMPM/ARRM, IRQ97);
F412CE DFSDM `f412_dfsdm_injected_settle_through_map` (injected sinc3
ones settle +FS in JDATAR, JEOCIE IRQ61); F446RE CEC
`f446_cec_tx_rx_through_map` (TXEND exact-tick, RX 0xAB/0xCD, IRQ93),
SPDIFRX `f446_spdifrx_bmc_decode_through_map` (BMC X-subframe decode
to DR audio/V/C/PT), I2S/SAI
`f446_i2s_sai_audio_capture_through_map` (I2S2ext IRQ36 + SAI1 IRQ87 +
SAI2 IRQ91 DR writes reach host audio capture — conjunction covered;
i2s_sai_test expectFail on F446 is the firmware's I2S3ext-seat
assumption, SPDIF_RX owns that seat in silicon); F469II LTDC touch
`f469_ft5336_touch_image_through_map` (FT5336 regfile image @0x38 read
over I2C3 on the F469 map, TD_STAT/X/Y decode + LTDC SSCR; the
frontend touch component itself is chip-independent, F429ZI ✅
stands); H743ZI/H745ZI SWPMI
`h743_h745_swpmi_loopback_through_maps` (LPBK echo, peer inject,
IRQ115, wire-log TX). Residuals: SPDIFRX interrupt seat — model pends
hardcoded 97 vs F446 SVD SPDIF_Rx=94 (no per-map hook; polled decode
proven, interrupt path not — runtime follow-up, out of this lane's
no-runtime-change scope); F469 touch pin simulates the FT5336 image
in the engine regfile (the documented mirror surface), it does not
re-prove the frontend component. FEATURES matrix + prose updated for
these six columns only; AGENTS matrix block re-synced.
Record .pw-scratch/smallprove/REPORT.md. Nothing committed (ban).

## 188. Yellow-proof wave 2: F0/WB0 columns (+46 cells) (2026-12-15)

F042F6 3->11, F072RB 3->11, F030R8 2->10, G071RB 1->8, WB09KE 2->9,
WB05KZ 1->9 OK (checker 50x44 0 bad; test-only f0prove2_tests 12 pins:
CRC vector through map, TIM PSC/CNT advance, I2C/SPI CR readbacks,
ADC EOC+DR (WB0 CTRL->EOC both maps), FLASH ACR F0/G071 + WB05-map
FLASH_CTRL WRITE queue/CMDSTART/CMDDONE, RTC BKP storage, WB0 RNG
drain, G071 DMA MEM2MEM->IRQ9, GPIO/EXTI/WWDG-IWDG on F042/F072/F030).
Load-bearing findings (fix lanes spawned): (1) WB09/WB05 DMA EN
PANICS — single "DMA" IRQ17 not parsed into channel seats
(dma.rs stream_irq) — runtime defect; (2) G071 EXTI IMR1@0x80 reads 0
and G071 RTC seats differ (CR@0x18, no BKP in SVD) vs canonical model;
(3) WB0 SVDs have no EXTI block (GPIO row held, correct).
Full record .pw-scratch/f0prove2/REPORT.md. Nothing committed (ban).

## 190. Yellow-proof wave 2: F7 columns (+45 cells) (2026-12-15)

F767ZI 5->15, F756ZG 4->15, F765II 3->14, F769II 2->15 OK (checker
50x44 0 bad; f7prove2_tests 9 pins verified locally 9/9 on merged
tree: FLASH ACR+KEYR, LTDC SSCR, GPIO/EXTI/WWDG readbacks, CRC
vector, RNG drain, CRYP AES-128 + HASH SHA256 vectors, USB OTG FS
enumeration/EP1 roundtrip, DAC SWTRIG, TIM prescaled compare, ADC
EOC+DR, RTC calendar advance, bxCAN1 RX/TX + CAN3 own-bank).
F767 Ethernet ->OK (f767 fam joins USART_NEW_LAYOUT; eth trio pass;
bare demos stay honest expectFails). Held: I2C/SPI (storage-tier
pin), SD/SDIO/DCMI/QSPI/DMA2D/JPEG/DFSDM (need guest-memory/host
services), FPU/FSMC/I2S/CEC/SPDIFRX/LPTIM (no chip-specific e2e),
F765 Ethernet (no fam built), F769 LTDC touch. GPIO-row caveat:
readback-tier evidence (H7 precedent), edge/expiry not guest-proven.
Full record .pw-scratch/f7prove2/REPORT.md. Nothing committed (ban).

## 191. WB0 DMA EN panic fixed: single-vector seats + unseated degrade (2026-12-15)

Closes the §188 load-bearing finding (1). Census: stm32wb09.svd +
stm32wb05.svd DMA @0x48700000 carry ONE interrupt (DMA=17) for 8
F1 channels (DMA_CCR1..8) — the only exact-name DMA vector in the
41-SVD census. Fixes: (1) mod.rs dma_f1_seats seats EVERY channel
from an exact-name controller vector ([17;8] on both WB0 maps;
inert on DMA1/DMA2 maps, which use channel-token names); (2)
dma.rs stream_irq no longer panics on unknown/unseated controllers
— returns -1 (the DMA_STREAM_IRQ none-sentinel mark_dma_completed
guards), so EN on any map degrades fault-free (transfer stages,
ISR flags latch, only the pend is absent); the two direct pend
sites (FIFO-error, DBM-direct error) gained irq>=0 guards so -1
can never reach set_intr_pending; (3) flip_stream_target accepts
"DMA" as the slot-0 owner (dma_global_slot already bases it at 0)
— WB0 now settles EN/CNDTR at TC and CIRC-requeues like DMA1.
Panic audit: stream_irq:112 was the only runtime panic!/unwrap on
a seat lookup in dma.rs (all other unwraps are test-only; stream/
channel index sites are bounds-guarded). Pins (fail-pre verified:
panic at EN / CNDTR stuck 16 / seats None): wb0_dma_seated_irq17_
tc_settle_and_circ + wb0_dma_unseated_en_degrades_without_panic
(dma.rs) and wb0_dma_mem2mem_through_maps (WB09+WB05: seats [17;8],
CH1 MEM2MEM descriptor staged, TC->IRQ17, ISR GIF|TCIF|HTIF).
Gates (flock, single-threaded): dma filter 91 pass (3 gpdma reds =
concurrent GPDMA-exec lane WIP in gpdma.rs:712/:949, untouched);
f0prove2 13/13, wb0 33/33; full lib 1166 pass / 15 fail, all 15 in
other lanes' subjects (gpdma x3, g071seats EXTI/RTC, g4l4 wave2,
m33prove2, rcc h5/wb, gtzc h5, smallprove spdifrx94, mve_misc1) —
zero in dma.rs. Both wasm targets rebuilt (flock, LTO=off,
wasm-opt -O4), 41 SVDs byte-identical after restore (aggregate
355e0f13...), vendor v244->v245, test_versions PASS; node
test_dma + test_wb0flash + test_blinky_f407g PASS. Matrix:
WB09KE/WB05KZ DMA ⚠️->✅ (checker 50x44 0 bad; WB09 9->10,
WB05 9->10 OK). Record .pw-scratch/wb0dma/. Nothing committed (ban).

## 192. Helium tail: VRINT vector + imm-shift/VCMP/VMINNM gates (§164 loud surface) (2026-12-15)

AE3 census by execution ground truth (llvm-objdump HP+HE, 2410 unique
q-vector encodings / 7629 sites through real mve_decode): 96 loud
unique pre-fix. Landed (pins fail-pre `mve_tail_*` cpu/tests.rs):
(1) VRINTA/N/P/M/Z/X.F32 vector (FFBA space, GAS vr.s; AE3 vrintm
FFBA26C6) — new VrintVec kind before VNEG/Misc1, bits19:17=101
template gate (without it VMVN-reg FFB0 05C4 misdecodes as VRINTZ —
caught by Misc1 pin, fixed); lane law mirrors scalar: A/N/P/M/Z no
IXC, X FPSCR-mode+IXC, SNaN quiets+IOC. (2) Imm-shift even imm6:
phase-3-ext gate required b16=1 (amount parity) so every even-amount
VSHRI/VSHLI/VRSHRI was loud (FF9E0050 et al., 35 unique) — dropped.
(3) VMINNM vector: FpMaxNm b21==0 gate contradicted sz=2 (b21 is
sz[1]) — dropped. (4) VCMP cond bit7: decode folded cond[1] into Qn
and rejected Qn>=8; bit7 is cond in both forms, Qn=bits19:17 only
(AE3 FE23 0FC3 ne / FE17 1F80 lt / FE2D 0F8B hi). Verified
already-implemented: ED widening VLDRB/H .s32/.u32 (§164 ~15 sites
were mnemonic-census false positives — phase-1 widening arm claims
ED95/FD99/ECB9 correctly; new verification pin
mve_tail_ed_widening_loads_verify passes pre-change) and VIWDUP
(§185 stands, zero loud viwdup/vidup in census). Post-fix census
36 loud unique: FD vector-base gather 20 (vldrw.u32/vstrw.32 [qN,imm],
arm_cfft), EE3x scalar-by-GP FP 15 (vmul.f32/vfma.f32/vshl.s32-gp/
vcmp.f32-zr, py_ml_*), signed gather EC90 1 — next-lane surface.
Gates (flock): mve_ 37/37; full lib 1179/7/1 (7 = concurrent
peripheral lanes, zero cpu/); both wasm targets rebuilt (LTO=off,
wasm-opt -O4), 41 SVDs restored, vendor v245->v246 test_versions
PASS. AE3 re-probe unchanged: median completes {64x48 rgb565}
identical batches/samples to §185 (framesize/CSI walls untouched).
Full record .pw-scratch/mvetail/REPORT.md. Nothing committed (ban).

## 193. Yellow-proof wave 2: G4/L4 columns (+66 cells) (2026-12-15)

G491RE 1->22, G431KB 2->23, L432KC 1->25 OK (checker 50x44 0 bad;
g4l4_wave2_prove_tests 15 pins lane-verified 15/15: CRC/RNG/FLASH
ACR+KEYR/GPIO+EXTI/WWDG/TIM3 IRQ29/ADC EOC+DR/DAC/I2C flow/SPI
transfer/RTC via TAMP (G4) + BKP (L432 at silicon seats)/FDCAN
loopback/bxCAN delivery/USB_WB SETUP pma_off=0x400/AES vector/
CORDIC sin/FMAC FIR/LPTIM/DMA+DMAMUX/COMP (L432)/SWPMI/LCD/TSC/
DFSDM/QUADSPI/FIREWALL functional through own maps). Held 13 cells:
FPU/SD-over-SPI/SDIO/I2S-SAI peer proofs. Seat defects found (fix
lane spawned): COMP g4_layout detector keys COMP_C7CSR so 4-comp
G491/G431 SVDs mis-seat INPSEL; L432 USB PMA +0x100 vs silicon
USB_SRAM +0x400; OPAMP TCMR-name detector miss; CRS IRQ WB-seat 42
vs silicon 75/82; bxCAN BTR mask drops LBKM; L432 BKPR20-31 beyond
model's 20. Parent pin re-verify hit concurrent-lane compile churn
(E0433 mid-edit snapshot); lane's own 15/15 stands at its close.
Full record .pw-scratch/g4prove2/REPORT.md. Nothing committed (ban).

## 194. Yellow-proof wave 2: M33/N657 columns (+127 cells) (2026-12-15)

U585AI 3->21, U575ZI 1->20, H563ZI 1->18, H573 1->20, L552ZE 2->19,
L562 1->21, N657X0 1->18 OK (checker 50x44 0 bad; test-only
m33prove2_tests 8 pins in peripherals/mod.rs + m33_l562_dma_mem2mem_
judged in cpu/tests.rs, m33 filter 10/10: CRC vector, TIM prescaled
count, RTC SSR/TR tick (g0-seat aware), ADC EOC+DR, DAC DOR, RNG
drain, LPTIM CMPM, HASH SHA-256 + AES ECB (WB seats U585/H573/L562,
canonical N657 CRYP) + PKA MODEXP 5^117 mod 23 + CORDIC sin + FMAC
FIR, OCTOSPI/XSPI indirect read, USB FS smokes (DWC2 SETUP/EP1
U5/N6, F1-style EP0 SETUP H5/L5), COMP DAC-vs-pin, DFSDM settle,
SPDIFRX BMC decode, FLASH ACR/KEYR seats, judged L562 DMA mem2mem,
I2C/SPI CR1 + UCPD CFG1 readbacks). Disclosed gaps: EXTI IMR at
model-canonical seat (SVD IMR1@0x80 misses every flip on v8m maps);
H5/L5 FLASH lock readbacks at model CR seats; I2C/SPI at CR1-store
tier (F0-lane precedent vs F7-lane hold — parent call). Held: CAN/
ETH/SD/SDIO/DCMI/FMC/I2S/VREFBUF/FPU/DMA2D/JPEG/DMAMUX/OPAMP/TSC/CRS
+ GPDMA-skeleton DMA (U5/H5/N6). Incidental: 1-token size-arg fix in
g4l4 lane's RTC pin (blocked shared build). Full record
.pw-scratch/m33prove2/REPORT.md. Nothing committed (ban).

## 195. Parent bar corrections to wave-2 F0/M33 cells (2026-12-15)

Consistency with the F7/H7 bar (storage-only evidence does not prove
datapath rows; wrong-seat asserts do not count — G071 precedent §188):
downgraded 33 cells FEATURES->AGENTS synced, checker 0 bad.
(1) I2C master + SPI master ->WARN on the 13 chips whose only proof
was CR1-store tier (F042/F072/F030/G071/WB09/WB05 + U585/U575/H563/
H573/L552/L562/N657); G4/L4 keep theirs (flow/transfer pins).
(2) GPIO.EXTI.watchdogs ->WARN on the 7 v8m chips: lane asserted EXTI
IMR at model-canonical 0x00; SVD census (parent-verified) puts IMR1
@0x80 on every v8m SVD — reseat lane spawned, restore on fix.
Footnote bullets for f0prove2/m33prove2 predate this correction.
Nothing committed (ban).

## 196. SPDIFRX per-map IRQ seat (closes the §187 residual) (2026-12-15)

Census (all vendor SVDs claiming SPDIFRX, interrupt entries):
F446 SPDIF_Rx=94; F746/F756/F765/F767/F769 SPDIFRX=97; H742/H743/
H745/H750 SPDIF=97 (peripheral SPDIFRX); N657 SPDIFRX=152
(SPDIFRX_S secure alias derivedFrom, no entry/slot). U5/H5/L5 have
no SPDIFRX block (SAI SPDIF protocol mode only). All @0x40004000.
Pre-fix the model pended hardcoded 97 everywhere (spdifrx.rs fire),
so F446 guests got a spurious IRQ97 entry / missed their IRQ94
handler, and N657 likewise (152).
Fix (CEC/LPTIM pattern): SpdifRx gains `irq_num` (default
SPDIFRX_IRQ=97 in new()), `set_irq`/`irq_num` pub(crate), fire()
pends the instance seat; mod.rs from_svd gains a SPDIFRX override
block after CEC — exact-name SPDIF_RX/SPDIFRX, first SVD interrupt
value by base. No-SVD/minimal maps keep 97.
Pins (fail-pre verified: F446 seat pin FAILED pre-fix pending 97,
F746 pin passed): f446_spdifrx_irq_seat94_through_map (decoded
frame + RXNEIE pends 94, not 97), f746_spdifrx_irq_seat97_
through_map (97, not 94) in smallprove_tests; unit
irq_seat_override_pends_map_line_not_default +
irq_seats_from_svd_maps (F446 94 / F746 97 / H743 97 / N657 152)
in spdifrx.rs. Gates (flock, single-threaded): spdifrx filter
11/11 (incl. m33_spdifrx_through_map + the §187 polled pin
f446_spdifrx_bmc_decode_through_map), smallprove 9/9. Both wasm
targets rebuilt (flock, LTO=off, wasm-opt -O4; second build from
the merged tree after the §191 lane landed mid-lane), 41 SVDs
byte-identical after restore, vendor v248->v249 (re-checked at
bump — concurrent lanes moved 244->248 during this lane),
test_versions PASS, node test_blinky_f407g PASS on built bytes
(wasm sha256 8b29324d...). Record .pw-scratch/spdifseat/REPORT.md.
Nothing committed (ban).

## 197. G071 EXTI/RTC G0 seat flips (closes §188 defects 2+3) (2026-12-15)

Census law (stm32g071.svd): EXTI @0x40021800 — RTSR1/FTSR1/SWIER1
@0x00-0x08, split RPR1/FPR1@0x0C/0x10, EXTICR1-4@0x60-0x6C IN-BLOCK
(3-bit port fields, 4 lines/reg, CMSIS EXTI_EXTICR1_*_Msk 0x7<<8*i —
SYSCFG has no EXTICR on G071), IMR1/EMR1@0x80/0x84, IMR2/EMR2
@0x90/0x94; grouped IRQs EXTI0_1=5/EXTI2_3=6/EXTI4_15=7. RTC
@0x40002800 — TR/DR@0x00/0x04, SSR@0x08, ICSR@0x0C (INIT/INITF/RSF
bits identical to canonical ISR), PRER/WUTR@0x10/0x14, CR@0x18,
WPR@0x24, CALR@0x28, SHIFTR@0x2C, TS*@0x30-0x38, ALRMAR/ASSR/BR/BSSR
@0x40-0x4C, SR@0x50 flags at NEW bits 0-5, MISR@0x54, SCR@0x5C
w1c-clear; NO BKP/CALIBR/TAFCR registers; sole IRQ RTC_STAMP=2.
Implemented: Exti::set_g0_layout (SVD key: bare RPR1+IMR1 AND
EXTI0_1 interrupt — L552/L562 share bare seats but per-line IRQs,
U5/H5/N6 EXTI_-prefixed; all excluded) with rpr1/fpr1 split
pendings (scan_lines/fire_line dual-latch, SWIER1 sets both,
w1c per-field + combined pr), in-block EXTICR storage consulted
by line_level, grouped-IRQ fire arm (5/6/7, lines>=16 wakeup-only).
Rtc::set_g0_layout (SVD key: bare ICSR+CR — also reseats
G431/G474/G491/L552/L562/U575/U585 sharing the seat law; alarm/
wakeup IRQs from the SVD census: ALARM/WKUP-named else
RTC_STAMP/RTC shared vector else 41/2) with SSR@0x08/CR@0x18/
CALR@0x28/ALRM*@0x40 seats, SR<->ISR flag translation (new bits
0-5), MISR masked by CR IEs, SCR clears; canonical ISR/PRER/SSR/
WUTR arms factored to shared helpers (byte-identical behavior).
Pins (fail-pre verified: IMR1@0x80 read 0, SR@0x50 served BKP
0xDEADBEEF): g071_exti_g0_seats_through_map +
g071_rtc_g0_seats_through_map + g071_g0_flips_engage_and_f407_
stays_canonical (flip OFF on F407 map) in g071seats_tests;
unit g0_seats_are_reseated in exti.rs (SWIER->RPR/FPR, w1c split,
EXTICR2 PB5 rising->RPR1-only + IRQ7-not-23, falling->FPR1) and
rtc.rs (ICSR INITF, SR/MISR/SCR translation, alarm tick->IRQ2
not 41). m33prove2 RTC pin reseated to G0 seats on U5/L5 maps
(it asserted canonical SSR@0x28/BKP@0x50 — wrong-seat asserts
per §195 bar). Gates (flock, single-threaded): exti 12/12,
rtc 20/20, m33prove2 8/8; full lib 1184 pass / 3 fail / 1 ign
(gtzc-h5, rcc-h5, ae3-claims — concurrent lanes, zero in
exti/rtc). Both wasm targets rebuilt (flock, LTO=off, wasm-opt
-O4; rebuilt from merged tree after the v249 concurrent bump),
41 SVDs byte-identical after restore, vendor ->v250,
test_versions PASS; node test_m33 + test_m33_tz +
test_arduino_boards (nucleo_g071rb ok) PASS. Matrix: G071RB
GPIO·EXTI·watchdogs + RTC ⚠️->✅ (wave-2 pin already proved
G071 GPIO/IWDG/WWDG — the §188 composite lacked only EXTI;
checker matrices FEATURES==AGENTS after flip). Residuals:
L5/U5/H5/N6 EXTI seats still canonical-served (prefixed names /
per-line IRQ routing needs its own flip; §195 downgrade stands
there); COMP EXTI lines on G071 are 17/18 (CMSIS ADC1_COMP=12
combined note) while comp.rs fires 20/21 — COMP row stays ⚠️,
pre-existing; PRIVCR/SECCFGR/SMCR/SMISR seats on U5/L5 RTC read
0 (documented stores). Record .pw-scratch/g071seats/REPORT.md.
Nothing committed (ban).

## 198. H5 RCC reseat + INVSECSTATE geom2 application (2026-12-15)

Closes the §181 deferral. Census (stm32h563.svd @0x44020C00; H573
identical): H5 seats coincide with U5 offsets (CFGR1@0x1C, ENRs@0x88,
LPENRs@0xB0, BDCR@0xF0, RSR@0xF4) but CR/CFGR1 bits are H5-own
(HSIRDY@1, CSION@8, PLL2ON@26; SW[2:0]/SWS[5:3], RTCPRE[13:8]).
m33_blinky passed pre-reseat because it never touches RCC (zero RCC
accesses in main/startup.c) — the H5 RCC had in fact taken the G0
flip (RCC_CRRCR + no RCC_APB1ENR1): verbatim g0_store made plain
store/readback work while every H5 bit semantic was wrong.
Landed: h5_layout in rcc.rs (CR/CFGR1 H5 compose, CFGR2 canonical
mirrors, BDCR live LSERDY/LSIRDY, RSR flags, reset-seeded verbatim
store; h5 dispatch ahead of g0) keyed on RCC_CSICFGR in mod.rs
(H5-unique across the 41-SVD census — only h563/h573; H7/N657
excluded) + RCC_CSICFGR exclusion added to the G0 discriminator
(the g0 mis-seat above; G071 unaffected). Geom2 mask applied in the
h5 ENR/LPENR arms; gtzc table refactored to explicit (offset, MPCBB,
bit) triples and the §181 LPENR pair corrected: ENR @0x8C swaps
(SRAM2@31/SRAM3@30), LPENR @0xB4 does not (SRAM2@30/SRAM3@31 per
H563 SVD fields). Pins: h5_layout_cr_cfgr_bdcr_seats (fail-pre:
no-flip red, then g0-conflict red CR=3) +
gtzc_enf_rcc_sram_clock_h5_geom2 (fail-pre by mask neutralization:
left=1<<31 stored visible vs RAZ 0; reset seeds, per-instance
MPCBB2 free, INVSECSTATE inversion, no-RCCF). Gates (flock,
single-threaded): rcc 19 pass / 1 pre-existing wb_layout
shift-overflow red (baseline-identical, untouched); gtzc 31/31;
tz_ 36/36. Both wasm targets rebuilt (LTO=off, wasm-opt -O4),
41 SVDs backup/restore byte-identical, vendor v250->v251,
test_versions PASS; node test_m33 (h563/h573 PASS, baseline on
v250 bytes identical) + test_m33_tz PASS on v251. No H5 TF-M probe
exists; U5 geom1 outcomes unchanged. Record .pw-scratch/h5rcc/.
Nothing committed (ban).

## 199. GPDMA/LPDMA/HPDMA transfer execution landed (closes §159 skeleton) (2026-12-15)

RM0456 ch.17 + SVD census (U575 GPDMA1 16ch IRQ29-36/80-87, LPDMA1
4ch 114-117; H563 GPDMA1 8ch 27-34/GPDMA2 90-97; N657 GPDMA 84-99,
HPDMA 68-83). CR EN 0->1 edge validates (§17.4.16 USEF subset:
SDW/DDW=3, BNDT=0 without UB1, BNDT/SAR/DAR alignment, packing
multiple-of-DDW) and stages one DmaTransfer (BDMA/MDMA contract):
SWREQ=1 contiguous mem2mem -> MemCopy (core service_sync_dma);
SWREQ=0 -> peripheral Read/Write via JS wProcessDma (DREQ picks
side; stages at EN like BDMA — census: no request routing reaches
GPDMA channels, REQSEL is internal-only). PAM packing maps to MDMA
pack modes (Table 141). SR-read latch: TCF|HTF, BNDT=0, SAR/DAR
advance by staged/packed bytes, EN clears; FCR w1c; MISR/SMISR live
compose. Config regs read-only while EN=1; RESET aborts.
Linked-list (LLR!=0) via MDMA-pattern fetch queue
(queue_gpdma_link_fetch, drained in service_sync_dma read_range
view): dynamic UT1..ULL word order, BNDT restore when UB1=0,
LSM=1 parks loaded LLI until re-enable, null-LLI0 skips to fetch,
fetch failure latches ULEF. Slots 40..104 (DMA_SLOTS 40->104;
instance bases GPDMA1/GPDMA 40, GPDMA2 56, LPDMA1 72, HPDMA 88);
mod.rs configure() parses SVD IRQ seats + channel census.
Snapshot = §182 plan law (chan_sec&&SSEC/DSEC, PRIVCFGR) judged by
both drains; may_touch gates EN staging on secure channels
(NS write ignored, pinned). Parked+documented: fixed-side mem2mem,
SBX/DBX/DHX/DWX exchange, 2D/BRC ch12-15, trigger-conditioned
(TRIGPOL active) — EN stays, nothing stages. TCEM granularity
simplified (TCF|HTF per block). Fetch read declines under
MPU-on/UNALIGN_TRP guests (read_range/fast_plain, MDMA-identical)
-> ULEF; lands proof at core level with MPU off.
Pins (7 new, fail-pre verified): mem2mem stages+completion latch,
USEF rejects, peripheral R/W stage, config-readonly-while-EN,
GTZC secure snapshot + NS stage gate, linked chain, link-step
park + cpu gpdma_linked_list_core_drain (LLI0+LLI1 bytes land
through FlatMemory). Gates (flock, single-threaded): gpdma 15/15,
dma 95/95, mdma 18/18, bdma 7/7; full lib 1207 pass / 1 fail
(cpu census_tmp scratch-file test, other lane) / 1 ign. Node
probe .pw-scratch/gpdmaexec/probe.mjs PASS on U575 (direct mem2mem
lands+TCF/EN/BNDT/SAR; linked LLI0 lands, fetch ULEF under MPU-on
guest as documented; TZEN=1 NS->secure-SRAM denial also observed
by-law during bring-up). Both wasm targets rebuilt (LTO=off,
wasm-opt -O4), 41 SVDs cmp-identical after restore, vendor
v253->v254 (re-checked at bump; concurrent lanes 251->253 during
this lane), test_versions PASS. Node test_m33_tz + test_m33 +
test_dma PASS (dmaattr 2 pre-existing comprehensive FAILs
unchanged; TF-M stages no GPDMA transfers per §184 so the judge
never engages on its boot path). Matrix DMA cells for U5/H5/N6
left to the matrix lane (U575 probe is chip-specific e2e
candidate). Full record .pw-scratch/gpdmaexec/REPORT.md.
Nothing committed (ban).

## 200. U585AI DMA cell restored on GPDMA execution proof (2026-12-15)

Parent cell flip after §199: U585AI DMA WARN->OK (full-system linked-
list pin gpdma_linked_list_chain_stages_next_block instantiates
stm32u585.svd Peripherals; parent re-verified gpdma filter 15/15).
U575ZI/H563ZI/H573/N657X0 DMA stay WARN (probe scratch-only /
census-tier) — durable-probe + own-map pin lane spawned. Checker
50x44 0 bad. Nothing committed (ban).

## 201. BF H743 unified wall closed: ADC ADCAL auto-clear (CLI banner) (2026-12-15)

Discrimination (spin-site census + disassembly + live descriptor):
post-enumeration guest spins in a two-site poll (0x080bf460 counter
vs limit 633,600,000; 0x080bef9c polls `[r3+8]` bit31, timeout ->
hang 0x80bf236). Entry writes CR=(CR&0x3ffeffc0)|0x80000000 and the
descriptor base is 0x58026000 = ADC3 — Betaflight adcInit waiting
for ADC calibration (CR bit31 = ADCAL). Model defect: new-layout
CR stored ADCAL verbatim in new_cr_extra and tick() never cleared
it; silicon auto-clears after ~82 ADC cycles (RM0435). Fix in
adc.rs: adcal_deadline armed at now+82*clk_div on first bit31
observation (tick after clk_div refresh + CR-read compose), bit
cleared when due; pin h7_adc3_adcal_auto_clears_after_calibration
through the H743 map (fail-pre verified; adc filter 28/28 PASS).
Rebuilt both targets (flock, LTO=off, wasm-opt -O4), 41 SVDs
byte-identical after restore, ?v=251->v252 (concurrent lanes later
rebuilt v254/v255 from the merged tree), test_versions PASS.
Guest now enumerates and enters CLI; single-packet `version\r\n`
(probe_cli3) returns the full banner "# Betaflight / STM32H743
(H743) 2026.12.2 ... MSP API: 1.49 / config reset: EMPTY" —
closes the §176 H743 faithful-guest-wall item (no IMU peer needed;
byte-by-byte cli2 pacing was probe-side). Breakpoint at devfn entry
perturbs this guest (observer race) — census used sampling +
disassembly. Full record .pw-scratch/bfh743/REPORT.md.
Nothing committed (ban).

## 202. DMA cells earned: U575ZI/H563ZI/H573/N657X0 WARN->OK (2026-12-15)

Closes the §200 residual (durable-probe + own-map pin lane). Test-only —
no model change (§199's GPDMA execution already landed; pins pass
against it unchanged, seat-exact with neighbour-negative asserts).
Pins (gpdma.rs tests, 4 new; gpdma filter 19/19 PASS single-threaded
under flock): `u575_gpdma1_mem2mem_through_own_map` (stm32u575.svd,
GPDMA1 @0x40020000 CH0 seat 29), `h563_gpdma12_mem2mem_through_own_map`
(stm32h563.svd, GPDMA1 seat 27 + GPDMA2 @0x40021000 seat 90),
`h573_gpdma12_mem2mem_through_own_map` (stm32h573.svd itself — sibling
pins do not transfer), `n657_gpdma_hpdma_mem2mem_through_own_map`
(stm32n657.svd, GPDMA @0x40021000 seat 84 + HPDMA @0x48020000 seat 68).
Shape per pin: full Peripherals::from_svd system, direct mem2mem
EN|TCIE,SWREQ -> stage asserts (MemCopy, dma_name, slot, src/dst/size)
-> mark_dma_completed -> TC pend at the SVD seat only -> SR-read latch
(TCF|HTF, IDLEF, EN clear, BNDT=0, SAR/DAR advanced).
Durable U575 e2e: .pw-scratch/gpdmaexec/probe.mjs converted to
site/test_gpdma.mjs (bytes-land mem2mem + linked-list ULEF-under-MPU-on
phases, 12 markers) and wired append-only into the package.json `test`
chain after test_mdma_pack.mjs (test_dma.mjs sits in no chain — verified;
the main chain is the pattern). `node site/test_gpdma.mjs` PASS on
current vendor bytes (GPDMAEXEC TEST PASS).
Matrix: DMA row U575ZI/H563ZI/H573/N657X0 ⚠️->✅ (own-map proof each;
checker 50x44 0 bad; AGENTS chip-matrix block re-synced from FEATURES —
only the DMA row differed). L552ZE/L562 DMA stay as-is (already ✅ via
§184 judge pin). Scratch .pw-scratch/gpdmacells/. Nothing committed (ban).

## 203. Helium remainder: FD sg_imm + EE FP-scalar/cmp/shift + signed gather (§192 surface closed) (2026-12-15)

AE3 census recount (2410 unique q encodings through real mve_decode,
temporary harness removed after): **36 loud → 0 loud**. QEMU
mve.decode/translate-mve.c/mve_helper.c + GAS grids
(.pw-scratch/mvetail2/gas/grid.s) as encoding/semantics truth.
Landed (pins fail-pre `mve_tail2_*` cpu/tests.rs, 6/6): (1)
`SgImm` vector-base immediate scatter/gather (FD90 5E04-class,
20 unique): addr[e]=Qm[e]±imm7<<log2(esize), per-lane WB into Qm,
.64 pairs on even .32 words; placed before the widening gate whose
size==0 arm hard-None'd it. (2) `FpScalar` .F32 scalar-by-GP
(VMUL/VFMA/VFMAS/VADD/VSUB; GAS b16 law — b16=1/F is VCMPGE, first
cut collided, pin caught). (3) `FpCmpScalar` (EE3B 1FCF lt vs zr;
exact dp compare, unordered⇒NE only, mask field applied).
(4) `ShlScalar` in-place shift-by-GP (VSHL/VRSHL/VQSHL/VQRSHL
scalar, sign-extended amount). (5) Signed gather EC90 6F02 +
Gather msize semantics (transfers msize bytes, extend to esize,
os scales by msize — the old arm transferred/scaled esize bytes,
wrong for AE3 widening gathers it already claimed; phase-3
VSTRB.32 pin expectations corrected 4B→1B/lane). TB declines
coprocessor space by construction (>=0xE800), interpreter-only.
Gates (flock, single-threaded): mve_ 43/43; full lib 1206 pass /
1 fail (rcc wb_layout = §198 concurrent-lane baseline) / 1 ign —
zero cpu/ reds. Both wasm targets rebuilt (LTO=off, wasm-opt -O4),
41 SVDs byte-identical (355e0f13…), vendor bumped v252->v253 at
build with concurrent lanes (§199/§201) landing the merged tree at
v255 — test_versions PASS at v255. AE3 re-probe unchanged: median
completes {64x48 rgb565}, 583 batches / 359 samples byte-identical
to §185/§192. Deliberate remainders (no AE3 sites): FE vector-FP
compare, FP16 scalar forms, VBRSR scalar. Full record
.pw-scratch/mvetail2/REPORT.md. Nothing committed (ban).

## 204. v8m split-register EXTI seat flip (closes §195 GPIO downgrade) (2026-12-15)

Census (all 7 v8m SVDs, .pw-scratch/v8mexti/census.txt): shared
split IP — RTSR1/FTSR1/SWIER1@0x00-0x08, split RPR1/FPR1@0x0C/0x10,
SECCFGR1/PRIVCFGR1@0x14/0x18, EXTICR1-4@0x60 in-block, IMR1/EMR1
@0x80/0x84; bank2 (lines 32-57, group@0x20-0x30 + IMR2@0x90) on
H5/L5/N6 only (absent U5), bank3 (lines 64-77, @0x40-0x58 +
IMR3@0xA0) N6 only. Bank1 = lines 0-31 (field-name law IM32@0/
IM64@0 in IMR2/IMR3 — not 0-15/16-31). L5 swaps SEC/PRIVCFGR2
(PRIV@0x34/SEC@0x38 vs H5/N6 @0x34/0x38). Per-line IRQs EXTI0=11
(U5/H5/L5) / 20 (N6); lines >=16 wakeup-only. EXTICR port codes
are full bytes (N6 PN=8..PQ=11 — G0's 3-bit mask would misroute).
SEC_EXTI/EXTI_S derived aliases claim no slot; sec_window mirror
serves them from the NS instance (pinned).
Flip (exti.rs v8m_layout + mod.rs SVD-content block): IMR1-like
AT OFFSET 0x80 (bare L5, EXTI_-prefixed U5/H5/N6) + RPR1-like +
SECCFGR1-like — the offset check excludes canonical IMR1@0x00
maps (name alone would mis-seat G4/F3/L4), SECCFGR1 excludes
G071 (G0 grouped flip, §197), WB C1IMR1, H7 CPUIMR1. EXTI0
vector + bank2/3 presence from the SVD census. SWIERn gated on
IMRn sets both split pendings; RPRn/FPRn w1c independent; bank2/
3 fire_line routes; SECCFGR/PRIVCFGR/LOCKR verbatim offset-keyed
store (gtzc judge untouched). Canonical byte-identical off.
Pins (fail-pre by flip neutralization: IMR1@0x80 left=0):
v8m_exti_split_seats_through_maps (all 7 maps: seats, SWIER->
RPR/FPR + per-line IRQ not 23/7, w1c splits, SECCFGR1 storage,
EXTICR, banks, SEC mirror), v8m_exti_flip_engages_... (on x7,
off F407/G071/G474), unit v8m_seats_are_reseated + absent-banks
+ PB5 EXTICR edge; m33prove2 EXTI asserts reseated to 0x80/0x00.
Gates (flock single-threaded): exti 16/16, m33prove2 8/8,
g071seats 5/5, full lib 1207/0/1. Both wasm targets rebuilt
(LTO=off, wasm-opt -O4), 41 SVDs byte-identical (3fb821b2…),
vendor v254->v255 + __doomVer 251->252 (re-checked at bump;
concurrent lanes §198-§203 landed the merged tree at v255),
test_versions PASS; node test_m33 + test_m33_tz PASS.
Matrix: GPIO·EXTI·watchdogs ⚠️->✅ U585AI/U575ZI/H563ZI/H573/
L552ZE/L562/N657X0 (FEATURES+AGENTS synced, checker 50x44 0 bad;
+1 OK each). I2C/SPI ⚠️ stand (different tier). Record
.pw-scratch/v8mexti/REPORT.md. Nothing committed (ban).

## 205. Six G4/L4 seat defects fixed (§193 residuals) (2026-12-15)

Census: .pw-scratch/g4seats/CENSUS.md (SVD-parsed). (1) COMP: G491/G431
SVDs carry COMP_C1..C4CSR only — detector keyed on COMP_C7CSR never
flipped them (WB INPSEL[8:7]/PWRMODE/INMESEL seated on G4 fields).
Now keyed on COMP_C1CSR + CSR census (G474=7, G491/G431=4); Comp
clamps seats/evaluate to the census. (2) L432 USB: USB_FS @0x40006800
derivedFrom USB_SRAM @0x40006C00 — PMA flip keyed on that derivedFrom
(WB55 shares the base, no USB_SRAM parent, stays +0x100): pma_off
0x400 + slot span 0x600. Residual: single IRQ67 unseated (HP/LP
defaults) — disclosed, out of scope. (3) OPAMP: no SVD names a
register "TCMR1" (G4 = OPAMPn_TCMR) — detector now any *_TCMR; G4
mode becomes the silicon 12-word store (6 CSR + 6 TCMR @0x00..0x2C).
(4) CRS: per-instance irq + CEC-pattern SVD injection (G4=75, L4=82,
WB=42, H5=75, H7=144, U5/L5=74; F0 lists none, default kept).
(5) bxCAN BTR mask 0x3FFF_FFFF dropped LBKM[30]/SILM[31] — now
0xC3FF_FFFF (SVD field law). (6) RTC BKPR: [u32;32] + per-instance
count from the RTC SVD census at claim (32: L432/L476/F303/F7×5;
20: F4/WB incl. F407 dim-20 array; 5: F0).
Pins (fail-pre 5/5 runtime reds: flip assert, pma 256≠1024, OPAMP
mask, CRS 42≠75, BKPR31=0): g4seats_tests 5 pins (comp fields/count
per map, L432 USB SETUP smoke mirroring the G4 pin, OPAMP CSR/TCMR
seats ×3 maps, CRS pend vectors ×6 maps, BKPR census L432/L476/
F746/F407/F0x2) + can btr_lbkm_silm_and_timing_bits_persist (fail-pre
run blocked by a concurrent MVE lane's thumb.rs mid-edit break;
asserts the exact mask the old store provably dropped).
Gates (flock, single-threaded): g4seats 5/5, can 22/22, comp 9/9,
crs/opamp/rtc/usb_wb/tamp/exti clean, g4l4_wave2 15/15; full lib
1212 pass / 0 fail / 1 ign. Both wasm targets rebuilt (LTO=off,
wasm-opt -O4), 41 SVDs backup/restore byte-identical (aggregate
4773ed74…), vendor v255->v256 (re-checked at bump), test_versions
PASS; node test_m0_can + test_blinky_f407g PASS on v256 bytes.
Matrix: COMP G491RE/G431KB + USB OTG FS L432KC ⚠️->✅ (checker
50x44 0 bad; FEATURES/AGENTS blocks synced). Record
.pw-scratch/g4seats/REPORT.md. Nothing committed (ban).

## 206. AE3 camera walls: framesize census + Alif CSI model (2026-12-15)

Full record .pw-scratch/ae3cam/REPORT.md (probe1-20 logs, ELF disasm).
(1) framesize(QQVGA) wall RECLASSIFIED: PAGFS trace idx=10, zero I2C
traffic — the PAG7936 driver gate (0x8003b9dc) accepts only idx
{11,12,34}, returns -1 before any bus activity (identical on
silicon; §185's zero-regfile guess was never traced). framesize
(QVGA) completes on the existing zero regfile peer: 28 tbl_b writes
+ 0x4e/0x4d/0x4c + exposure reads + ae_apply writes, all ACK,
`fs-ok 320 200`. No peer change needed.
(2) Alif CSI model landed (peripherals/alif_csi.rs, MHU-gated claim
0x49030000+0x1000): census law from HP ELF — CR start bit0
(0x1011 sequences), W1C status bit0 frame-done, EN 0x110071 gating
the IRQ345 pend, +0x28 bytes/line|lines-1, +0x30 guest dest
encoding (0x508xxxxx/0x5xxxxxxx reverse map), host-fed frame via
new csi_feed_frame export (dcmi pattern, gradient default),
completion paced 10 peripheral ticks (instant completion mutated
guest queues via the handler's re-arm — probe9/10), abort cancel.
Pins: claim fail-pre red -> green, csi_guest_addr, start/stage/pend
+ W1C, EN-gate + abort-cancel (3/3).
(3) snapshot() completes end-to-end (`snap-ok 320 200`,
CAM_IRQHandler runs, preview free-run rotates fills; pattern
0x07e0f800 verified in guest RAM at both DMA dests) BUT returned
image wraps never-filled slot A -> get_pixel (0,0,0): handler
releases free-head A (queue dump: free=[A,E,F], cold-filled B in
neither queue), framebuffer_to_image peeks ready head A, then
imlib_debayer_image_awb (gains 1,1,1) zeroes B in place. Precise
missing law: status bits 4-6 line interrupts during fill (handler
ca68 path marks the filling buffer [fb+4]|=8 on silicon; model
never sets them) — next-lane experiment: tick-paced line IRQs,
plus second-snapshot-after-preview check. Gates (flock, LTO=off):
both wasm targets + wasm-opt, 41 SVDs byte-identical (3fb821b2…),
vendor v256->v257 + __doomVer 252->253 + emulator.js v64->v65,
test_versions PASS, test_blinky_f407g PASS. Crash-resume verified
(diff intact, SVD sha matched backup pre-build). Nothing committed (ban).

## 207. Yellow-proof wave 3: H742II/H750VB columns closed (2026-12-15)

All 29 remaining WARN cells per chip earned (58 flips, FEATURES
assert-guarded, AGENTS block re-synced identical; checker 50x44
0 bad): H742II OK 9->38 WARN 0, H750VB OK 11->40 WARN 0. Test-only
module h7prove3_tests (25 pins, peripherals/mod.rs append) drives
each datapath through the chip's OWN SVD map: I2C1 EEPROM
write/read round-trip (wb layout), SPI3 JEDEC flash read (H7
CFGR seats, CS via GPIOB BSRR), SD-over-SPI init+CMD17 512B exact,
SDMMC1 CMD24->CMD17 round-trip, FDCAN1 loopback (unprogrammed
fixed layout, TXBAR@0xD0/RXF0S@0xA4 H7 seats), DCMI fed-frame
capture (FRAME/LINE/FIFO tail), FMC BCR1/BTR1 + bank0 tap events,
SAI1/2/3 audio capture (IRQs 87/91/114), TIM3 prescaled compare,
ADC1 new-layout EOC/DR, DFSDM sinc3 settle (IRQ110), DAC
TEN/SWTRIG, VREFBUF CSR/CCR stores, DMA2D R2M job staging, JPEG
PIL-vector decode (EOCF/HPDF, 768B drain), QUADSPI indirect read
(OpenMV CCR at SVD slot 0x52005000), RTC calendar + BKP0/BKP31,
DMA1 stream0 MEM2MEM stage->TC IRQ11, DMAMUX1 C1CR masks, CEC
TXEND/RX @94, SPDIFRX BMC decode @97, LPTIM1 counter @93,
COMP1 DAC-vs-pin + EXTI20/IRQ137, OPAMP1/2 CSR/OTR masks, HSEM
lock/key/core flow, HRTIM master counter, MDMA ch0 SWRQ + BDMA
ch0 MEM2MEM staging/completion, CRS sync/FECAP @144, SWPMI LPBK
echo @115. Guest route (a) investigated: no h743 bare-demo matrix
entries exist to mirror beyond blinky/fpdp (already OK rows);
bare demos are F4-seat hardcoded (f767 precedent) — existing
h742/h750 entries re-run PASS (MATRIX pass=5 fail=0 each on
v258). MODEL DEFECT FIXED (one-line census, fail-pre pin
BKP31R=0): RTC BKPR census stripped only bare "BKP" prefix, so
H7 SVD names RTC_BKP0R..31R counted 0 -> default 20; now also
strips "RTC_BKP" (mod.rs from_svd census). Shipped via the §206
lane's merged-tree v257 rebuild (my fix predates it); verified in
shipped bytes by node probe (BKP0R/BKP31R storage on both chips,
v257 and v258) — no rebuild by this lane. DISCLOSED GAP (not
fixed, out of one-line scope): FDCAN programmed-layout decode
(addr2word/field shifts vs silicon word addresses) — pin uses
the documented unprogrammed fixed-layout fallback; HAL-programmed
H7 FDCAN guests need a dedicated decode lane. Gates (flock,
single-threaded): h7prove3 25/25; regression filters (g4seats/
rtc_bkp/variants3/h7_tests/fdcan) clean except concurrent
m33prove3 n657_fdcan pin; full lib 1275 pass / 9 fail all in
sibling wave-3 lanes' modules (f0prove3 x2, m33prove3 x7), zero
in h7prove3/RTC. Node: test_board_matrix h742+h750 pass=5+5,
test_blinky_f407g PASS, test_versions PASS (v258). Record
.pw-scratch/h7prove3/REPORT.md. Nothing committed (ban).

## 208. Yellow-proof wave 3: F767ZI/F756ZG/F765II/F769II columns (2026-12-15)

59 cells flipped (assert-guarded ⚠️->✅, FEATURES+AGENTS blocks
identical, checker 50x44 0 bad): F767ZI 15->30 OK (1 WARN left),
F756ZG 15->28, F765II 14->29, F769II 15->31. Test-only module
f7prove3_tests (15 pins, mod.rs EOF append) drives each datapath
through the chip's OWN SVD map: I2C1 wb-layout eeprom round-trip,
SPI1 MFRC regfile transfer, SD-over-SPI CMD17 512B exact, SDMMC1
CMD24->CMD17 round-trip, DCMI DMA-path 32px drain + FRAME/IRQ78,
QUADSPI indirect read (TC-before-drain, exact word), DMA1 S0
mem2mem stage->TCIF/IRQ11, DMA2D M2M+PFC job words + RGB565->
ARGB8888 convert + TCIF, JPEG 4:4:4 encode (EOCF/SOI/EOI,
F767/F769), DFSDM sinc settle + FLT0/99 (F767/F765/F769), CEC
TXEND-exact/RX @94, SPDIFRX BMC @97 (not 94), LPTIM1 CMPM/ARRM
@93, SAI1(+SAI2 where claimed) DR->capture @87/91, F769 FT5336
touch image over I2C3 wb seats. Guest route: new hand-copy
firmware/fpu_f7 (exact-bit VFP add/sub/mul/div/sqrt/FMA/cvt)
PASS x4 maps (board-matrix fpu_f7test); F765 Ethernet earned via
new f765 fam (mirrors f767: 2M/512K/SP 0x20080000, USART_NEW_
LAYOUT) + eth trio entries, PASS on v258 bytes. MODEL DEFECT
FIXED (flagged, fail-pre pin): DMA2D IRQ hardcoded 56 (F429
CMSIS) pended on F7 maps whose SVD seat is 90 — Dma2d gains
irq_num (default 56) + from_svd override gated on SDMMC1-claiming
maps (F7/H7=90, N6=60, U5=118 SVD-true; F429/F469 keep CMSIS 56
despite SVD listing 90, pinned both ways). Gates (flock,
single-threaded): f7prove3 15/15; dma2d 10/10, f7prove2+spdifrx+
smallprove 28/28; f7prove+dma filter 130 pass / 1 fail
(f0prove3 sibling-lane pin, untouched). Both wasm targets rebuilt
here = web (flock, LTO=off, wasm-opt -O4), 41 SVDs byte-identical
after restore (355e0f13...), vendor v257->v258 (+emulator v66,
__doomVer 254; re-checked at bump vs the concurrent §206/§207
bumps), test_versions PASS; node board-matrix dma2d_test/f429 +
fpu_f7test x4 + eth_http_f765 PASS (6/6) on v258 bytes. Held:
FSMC/FMC x4 (JS tap path, no engine proof on these maps). Record
.pw-scratch/f7prove3/REPORT.md. Nothing committed (ban).

## 209. Yellow-proof wave 3: M33/N657 columns closed (except FMC) (2026-12-15)

All wave-2 held ⚠️ rows for U585AI/U575ZI/H563ZI/H573/L552ZE/L562/
N657X0 earned or census-corrected (87 cells: 84 ⚠️->✅ + 3 ⚠️->N/A;
checker 50x44 0 bad; FEATURES+AGENTS synced): CAN/FDCAN, Ethernet
(H5/N6), SD-over-SPI, SDIO/SDMMC, DCMI, I2S/SAI, VREFBUF, FPU,
DMA2D (U5/N6), JPEG (N657), DMAMUX (L5), OPAMP, TSC, CRS, plus
I2C/SPI re-earned at transfer tier (the §195 CR-tier downgrades).
Proofs: test-only m33prove3_tests (17 pins, peripherals/mod.rs
append) — compact FDCAN loopback x6 + N657 programmable-fallback
loopback (H7 seats TXBAR@0xD0/RXF0S@0xA4; SIDFC store asserted
after; §207 fallback disclosure stands), I2C wb regfile write/read
round-trip, SPI regfile transfer both layouts, SD-over-SPI
CMD0/8/55/41/58 + CMD24->CMD17 512B exact, SDMMC CMD24->17 FIFO
round-trip, DCMI fed-frame DMA drain, SAI1/2 capture at SVD seats,
VREFBUF/OPAMP store masks, TSC injected-count acquisition, CRS
SWSYNC/FECAP at SVD seats (74/75), DMA2D R2M staging+TCIF at SVD
seats (118/60, §208 irq_num), JPEG PIL decode EOCF/HPDF 768B,
ETH MACCR + MDIO PHY write/read round-trip, DMAMUX C1CR masks,
census-absence asserts. FPU: guest firmware/m33_fpu_probe +
site/test_m33fpu.mjs (exact bits 40800000/40700000/40800000/
40600000, PASS x7 on shipped bytes; wired in test chain).
TWO flagged one-line seat fixes (fail-pre pins in run logs):
(1) SPI h7-layout detector suffix-matches SPI_CFG1/SPI_TXDR —
U5/H5/N6 SVDs prefix register names, exact-name seating ran the
F4 layout on those blocks (census: only H7/H5/U5/N6 define them);
(2) FMC reg_off census accepts the N657 `FMC1` spelling (regs_at_zero
was off, register window decoded as bank-0 data). Both fixes are
in the shipped v259 bytes (node probe: U585 SPI1 SR TXP=1; no
rebuild by this lane, §207 precedent). Census corrections
⚠️->N/A: U585AI JPEG (no JPEG block in 202-entry SVD; RCC JPEGRST
bit is template residue — F756 precedent), N657X0 DMAMUX (GPDMA-
internal routing), N657X0 MDMA/BDMA (no such blocks). HELD: FMC
x7 stays ⚠️ — from_svd FMC slots span only the register window
(mod.rs full-span law keys on SVD base >= 0x60000000), so guest
data-window accesses do not bus-route on H7/v8m maps (F7 §208
precedent); register window + NAND/ECC slot datapaths pinned
(m33_fmc_nand_ecc_through_maps), span fix needs its own lane.
Reported defects (not fixed): TSC IRQ model seat 39 vs SVD 92
(U5/L5; pin asserts EOAF/counters, L432 precedent); SYSCFG bus
window shadows VREFBUF@0x40010030 on L5/G4 maps (pin reads slot-
direct, G4 precedent); dma2d_job_done() host fn hardcodes slot
base 0x4002B000 (N6 miss). Gates (flock, single-threaded):
m33prove3 17/17; related filters 200/200; full lib 1286 pass /
2 fail (rcc wb_layout = documented baseline; fdcan exploratory
solo-green = full-suite order flake) / 1 ign. Node: test_m33 +
test_m33fpu + test_versions PASS on v259 bytes. Record
.pw-scratch/m33prove3/REPORT.md. Nothing committed (ban).

## 210. Yellow-proof wave 3: small columns (F0/G0/WB0/G4/L4) (2026-12-15)

52 cells earned (assert-guarded ⚠️->✅, FEATURES+AGENTS blocks
identical, checker 50x44 0 bad): F042F6/F072RB/F030R8/G071RB/
WB09KE/WB05KZ I2C+SPI (regfile-peer transfers, §195 CR-tier
upgraded honestly), SD-over-SPI x9 (CMD0/55/41/17 byte-exact vs
engine SdCard), F072 CAN (guest at 128K/16K, test_f072_can),
F042/F030 USB (UsbWb SETUP+IN at +0x400 PMA), DAC/CEC/TSC/CRS
(F0x2), G071 UCPD/VREFBUF/DMAMUX/LPTIM/COMP, WB09/WB05 DMAMUX+PKA
(MODEXP 5^117 mod 23), G491/G431/L432 SAI capture + FPU (portable
hard-float guest firmware/fpu_g4, PASS x3 maps), L432 SDMMC
CMD24->17 round-trip. Test-only module f0prove3_tests (14 pins).
MODEL DEFECTS FIXED (fail-pre pins): (1) thumb.rs plain-VRINT arm
gate lacked the bit23=1 term — VSUB forms with Vn=7 (EE77) executed
as VRINTX (Vm copy; fpu_g4 guest found it: 2.25-1.5 -> 2.0);
pin fpu_vsub_vn7_not_vrintx. (2) SYSCFG dispatch window never
enabled for SYSCFG_COMP (F0) / SYSCFG_COMP_OPAMP (F3/H7) names —
EXTICR+COMP read 0 over the bus on F0x2 (probe-verified);
window now keyed on those names too. (3) F0 packed COMP_CSR
decode landed (syscfg.rs f0_layout: halves @0x1C, DAC-vs-pin
compares; EXTI delivery documented store — line mapping not in
cited headers). (4) G0 COMP layout (comp.rs g0_layout: INPSEL@8,
4-bit INMSEL DAC@4/5, EXTI17/18 per CMSIS ITLINE12). (5) IRQ seat
overrides from SVD census: SAI (76/74), TSC (8/77; also fixes the
§209-reported U5/L5 39-vs-92 seat), PKA (13 WB0); G071 LPTIM1/2
CMSIS fallback 17/18 (SVD declares none). Gates (flock,
single-threaded): f0prove3 14/14; comp/syscfg/sai/tsc/pka/lptim/
cec/crs/dac + f0prove2/g4l4/g4seats/smallprove/g071seats +
map_claims/variants3 clean; full lib 1288 pass / 0 fail / 1 ign.
Both wasm targets rebuilt (flock, LTO=off, wasm-opt -O4), 41 SVDs
byte-identical after restore (355e0f13...), vendor v258->v259,
test_versions PASS. Node: test_fpu_g4l4 (x3) + test_f072_can +
test_m0_can PASS on v259 bytes (both new tests wired in the
package.json test chain). Held (census absence, stay ⚠️): WB09/
WB05 GPIO row (WB0 SVDs carry no EXTI block — bundled row cannot
conjunctively prove), WB09/WB05 DFSDM, WB09 CRYP (AES only in
TRNG post-processing/radio, no CPU slot), WB09 COMP (no COMP
block in the WB09 SVD). Record .pw-scratch/f0prove3/REPORT.md.
Nothing committed (ban).

## 211. FDCAN programmed-layout decode fixed (closes §207 gap) (2026-12-15)

Census (SVD fields + HAL FDCAN_CalcultateRamBlockAddresses + Zephyr
can_mcan_configure_mram): area starts FLSSA/FLESA/F0SA/F1SA/RBSA/
EFSA/TBSA are absolute SRAMCAN word offsets at [15:2]; counts LSS/
LSE/F0S[23:16], F1S[23:16]7b, NDTB/EFS[21:16], TFQS[29:24]; sizes
RXESC F0DS[2:0]/F1DS[6:4], TXESC TBDS[2:0] (0=8B..7=64B, elem =
2+bytes/4 words). Old addr2word/count extraction was already
silicon-correct (node1-offset0 + node2-equal-split configs passed
pre-fix). Two real defects reproduced: (1) per-node RAM arrays +
partition subtraction only worked for the exact static partition —
Zephyr fdcan2 @SRAMCAN+0x350B (word 0xD4) stored RX elements in the
wrong window (fail-pre pin read ID 0 at programmed word); fix: one
shared absolute-indexed SRAMCAN array per system, FdcanRam slots
translate window->absolute, compact/unprogrammed fallback keeps
partition+fixed-rel indexing byte-identical. (2)
fdcan::arbitrate_bus was never called from WasmSystem::tick (only
native tests arbitrated by hand) — no FDCAN guest could complete TX
in wasm (fail-pre guest tc=0); wired beside bxCAN arbitrate.
Pins: h7_programmed_layout_node1_hal_partition /
_node2_hal_equal_split / _node2_zephyr_partition (fail-pre
verified); fdcan filter 12/12, lawloop 7/7. Guest proof
firmware/fdcan_h7_test + site/test_fdcan_h7.mjs (chain-wired):
FDCAN2 Zephyr partition loopback prints tc=1 fl=1 id=0x321
dlc=4 data=PING tev=0x321, FDCAN PROG PASS on v261 bytes. Full lib
1290/3/1 — all 3 fails concurrent FMC-span lane, zero fdcan.
Both wasm targets rebuilt (flock, LTO=off, wasm-opt -O4), 41 SVDs
byte-identical (355e0f13...), vendor v259->v261 (re-checked at
bumps), test_versions PASS; node test_fdcan_h7/blinky_f407g/
m0_can PASS. Residuals: dedicated RxBuffer datapath (SFEC=7)
still unmodelled; MRAM overflow reads 0/drops. Record
.pw-scratch/fdcanlayout/REPORT.md. Nothing committed (ban).

## 212. §209 seat defects (2)+(3) closed: DMA2D host-fn base + SYSCFG/VREFBUF shadow (2026-12-15)

Scope narrowed by parent update: (1) TSC IRQ was already fixed by
§210 (SVD-census overrides incl. U5/L5=92; grep-verified, tsc
filter green) — not redone. (2) dma2d_job_done(): census bases
0x4002B000 (F4/F7/U5), 0x52001000 (H7), 0x48021000 (N6); host fn
matched only slot.start == 0x4002_B000 so H7/N6 jobs never
completed through the JS-driver path. Fix: downcast slot lookup
in Peripherals::dma2d_job_done (one instance per map; §208
irq_num seats untouched). (3) SYSCFG dispatch window
[syscfg_base,+0x100) precedes slots in read/write and shadowed
the separate VREFBUF slot @+0x30 on G0/G4/L4/L5 maps (Syscfg
internal regs mask CSR to 0x7, dropping G4 VRS[5:4]; slot stores
verbatim). Fix: vrefbuf_slot_covers() downcast gate on the
SYSCFG arms — bus routes to the Vrefbuf slot when one covers the
address; no-slot maps unchanged (F303 SYSCFG_COMP_OPAMP +0x30 =
COMP6_CSR, pinned bus-served; WB55 combined SYSCFG_VREFBUF).
Pins seatfix2_* (fail-pre verified: N657 TCIF=0 via host fn;
L552 CSR via bus 0x9 vs 0x21): N657/F429/H743 host-fn completion
(IRQ60/56/90) + L552/G474/G071 VREFBUF through-bus (CSR/CCR
stores, EXTICR1 window arm, F303 COMP6 non-regression). Gates
(flock, single-threaded): seatfix2 2/2; area filter (dma2d/
syscfg/vrefbuf/m33prove3/f0prove3/g4l4_wave2/tsc) 70/70;
post-merge re-run 15/15 on the tree incl. concurrent FMC-span
edits. Both wasm targets rebuilt (flock, LTO=off, wasm-opt -O4;
first attempt caught the FMC lane's mid-edit E0599, retry after
their edit settled), 41 SVDs backup/restore byte-identical
(355e0f13...), vendor v261->v262 (re-checked at bump),
test_versions PASS; node test_dma2d + test_blinky_f407g PASS.
Record .pw-scratch/seatfix2/REPORT.md. Nothing committed (ban).

## 213. AE3-CSI §206 residual closed: line-bit law falsified; gamma LUT was the zero-pixel cause (2026-12-15)

Census (CAM_IRQHandler @0x8009ca34 + framebuffer_acquire/
queue_pop disasm, .pw-scratch/ae3cam2/): acquire(fb,flags) queue
= flags&2?ready([fb+0x48]):free([fb+0x4c]), peek=flags>>3&1.
Bits 4–6 (0x70) take ca68: peek-free acquire, mark filling slot
[slot+4]|=8. Frame-done: bit3 CLEAR → cb00 release (pop free →
push ready, program next, callback — the only path snapshot's
ready-peek wait completes on); bit3 SET → clear mark, refill
SAME slot, no release/callback (discard path). Experiment
(probe1, bits 4/5/6 at 3/6/9 of the 10-tick fill): stat
0x10/0x20/0x41, fh+4 0→8, A refilled forever, ready empty,
snapshot WALLCAP — §206's line-IRQ hypothesis FALSIFIED;
healthy capture must not raise bits 4–6 (error/watermark class).
Real zero-pixel cause (probe2/3 DEBAFTER + LUT dumps): debayer
kernel gathers through gamma_table @0x200265b0, all zero —
imlib_update_gamma_table runs only via alif_csi_isp_reset ←
omv_csi_reset ([csi+9] bit5 gate) ← cam.reset(), which the
§206 probe script never called (pixformat→framesize→snapshot).
Canonical order CSI()→reset()→pixformat→framesize→snapshot
(probe8/9): LUT built ([0,0x58575655,0x89898887,0xcccccbcb]),
snap1/snap2 both 320x200 (206,134,0)(132,85,206)(0,125,189)
pattern-derived — BAR MET, second snapshot after preview
returns the new frame. No model defect (guest law, identical
on silicon); alif_csi.rs functional code unchanged — census
doc + pin csi_healthy_fill_sets_only_frame_done_bit0 (4/4;
line-firing variant failed it pre-revert). Both wasm targets
rebuilt (flock, LTO=off, wasm-opt -O4; first web attempt hit a
concurrent FDCAN mid-edit break, retry clean), 41 SVDs
byte-identical (3fb821b2…), vendor v262->v263 (re-checked at
bump), __doomVer 254->255, emulator.js v66->v67, test_versions
PASS; node probe9 + test_blinky_f407g PASS on shipped bytes.
Parked precisely: bits 4–6 silicon trigger law (TRM-only, not
in firmware — model never raises them); CR bit2 busy never
reads set; 0x4903f000 clock-gate benign hole; QQVGA driver-
unsupported. Record .pw-scratch/ae3cam2/REPORT.md (probes1–9).
Nothing committed (ban).

## 214. FMC/FSMC span law: segmented data-window slots over one shared core (2026-12-15)

Closes the §208/§209 held FMC cells (11 ⚠️, the last WARN on those
columns). Census: F4/F7/G4/L4/F3 seat FMC/FSMC at SVD base
≥0x60000000 (0xA0000000; F413 0x60000000, F303 0xA0000400) → the one
full-span slot (0x60000000..0xA0001000) already routes banks+regs
(the F429 tap path). H7/U5/H5/L5/N6 seat the register window below
0x60000000 (H7 0x52004000, U5 0x420D0400, H5 0x47000400, L5
0x44020000, N6 FMC1 0x48024000; regs_at_zero) → the SVD slot spans
only the register page, and the legacy fallback pushed a SECOND
Fsmc instance over (0x60000000..0xA0001000): fail-pre census showed
two Fsmc slots on H743 with NAND-bound data reads returning 0
(bind/tap/ECC split-brain across instances).
Fix (mod.rs + fsmc.rs): regs_at_zero claimants wrap the instance in
a shared core (`Fsmc::new_rc`, Fdcan pattern); two `FsmcWin`
segment slots alias it — NOR banks 1-4 (0x60000000..0xA0000000) +
SDRAM1/2 (0xC0000000..0xE0000000), bias = seg_start−0xA0000000 —
each usb_range_free-guarded (the H7/U5/N6 QSPI fallback slot
@0xA0001000 stays untouched between segments; OCTOSPI/QSPI mmap
@0x70000000/0x90000000 stays mem.rs-first live-gated, F4 precedent).
Banks array 4→6: indices 4/5 = SDRAM plain-RAM backing (full
overwrite; inert-0 unbound). with_fsmc, the reg_off flip and the
m33 FMC pin unwrap FsmcWin aliases; F4/F7 full-span slots unchanged.
Pins fmcspan_tests (fail-pre verified: H743 NAND read 0, H563 SDRAM
read 0): bus-level NAND program/clear-only @0x60000000 + ECC fold
(PCR2@regs+0x60 → ECCR2@regs+0x74 via 0x70000000 writes) on
H743/U585/U575/H563/H573/L552/L562/N657 own maps; F767/F756/F765/
F769 full-span regression x4; H563 SDRAM1 plain store @0xC0000000.
Gates (flock, single-threaded): fmcspan 3/3; fsmc 11/11, octospi
10/10, qspi 17/17, m33_fmc/f7prove3/h7prove3/variants3/dma2d clean;
full lib 1292 pass / 1 fail (rcc wb_layout shift-overflow =
documented concurrent-lane baseline §198, untouched) / 1 ign. Both
wasm targets rebuilt (flock, LTO=off, wasm-opt -O4), 41 SVDs
byte-identical after restore (3fb821b2…), vendor v263->v264
(re-checked at bump), test_versions PASS; node test_m33/
test_m33_tz/test_tfm_e2e/test_fsmc/test_fsmc_dcmi/test_qspi/
test_gpdma/test_blinky_f407g PASS on v264 bytes. Matrix:
FSMC/FMC row F767ZI/F756ZG/F765II/F769II +
U585AI/U575ZI/H563ZI/H573/L552ZE/L562/N657X0 ⚠️->✅ (FEATURES+
AGENTS synced identical, self-check 0 diffs; all 11 columns now
0 WARN). Residuals: SDRAM backing binds via the NAND harness API
(plain semantics, no JS facade change); SDCR/SDTR register timing
unmodelled (reads 0 — no decode arms); a segment occupied by a
future SVD block stays a benign hole by the range guard. Record
.pw-scratch/fmcspan/REPORT.md. Nothing committed (ban).

## 215. Full acceptance battery: all gates PASS (2026-12-15)

Verification-only lane (no code changes, no rebuild needed; logs in
`.pw-scratch/battery/1_versions.log`, `2_cargo.log`, `3_mock.log`,
`4_npm.log`, `5_matrix.log`), run sequentially on the quiet §214 tree:

| Gate | Verdict | Evidence |
|---|---|---|
| 1. `test_versions` | PASS | `VERSIONS PASS (22 references, 11 groups, vendor v264, __doomVer 255)` |
| 2. Cargo full lib, single-threaded (`flock`, LTO=off `--release --lib --test-threads=1`) | PASS | `1293 passed; 0 failed; 1 ignored` in 41.31s |
| 3. Mock consumer | PASS | `MOCK-PERIPH PASS (394 checks)` |
| 4. `npm test` full chain | PASS | `NPM_EXIT:0`; all 99 tokens `test_stm32f4_api` … `test_fdcan_h7` completed; board matrix inside the chain `MATRIX pass=639 fail=0` |
| 5. Matrix census (`matrixall/verify.py`) | PASS | `data rows: 50 \| bad rows: 0`; only WB09KE (4 ⚠️) and WB05KZ (2 ⚠️) carry WARN (census-absence holds); FEATURES chip-matrix block byte-identical to AGENTS block (58 lines, parent-extracted compare) |

Baseline classification (gate 2): the §198-documented
`rcc::wb_layout_enr_cr_cfgr_csr` shift-overflow did **not** reproduce —
it ran green in this battery (`... wb_layout_enr_cr_cfgr_csr ... ok`),
so the §214 baseline line (1292 pass / 1 fail) is superseded by
1293/0/1 on the current tree. Zero other failures; no new findings.
Gate 4 key tails: `M33 PASS`, `TZ-VENEER PASS`, `WB0 FLASH PASS`,
`IMU PEER PASS`, `INAV-CLI PASS`, `GPDMAEXEC TEST PASS`,
`M33FPU PASS` (40800000/40700000/40800000/40600000 x7),
`F072CAN PASS`, `FPUG4L4 PASS` (x3), final token
`FDCAN-H7-GUEST PASS` (`tc=1 id=0x321 data=PING`). The only `FAIL`
strings in the npm log are guest counters reading `FAIL: 00000000`
(flash/SPI-flash summaries, i.e. zero failures) and negated ok-lines
(`DCRCFAIL`/`DTIMEOUT` not pre-set) — no real FAIL token.
Nothing committed (ban).

## 216. FE mirror refreshed to vendor v264 (2026-12-15)

FE tree (wt-stm32f4) only; engine untouched except this record + scratch
`.pw-scratch/femirror2/`; nothing committed either tree. Census before:
4/18 matched-set copies equal (loaders ×2, vendor/package.json ×2 — the
v229 sync state); 14 DIFFERENT. Synced byte-identically (sha-verified,
engine guarded by test_versions PASS v264 at stage + copy): wasm
4970baca5928… (×3), glue de3dca5d… (×3), d.ts 583c24d7… / bg.d.ts
0b90a76d… (×2 each), emulator.js 990457b6… (×2), stm32f4.js 22251e99… (×2)
— all three FE locations (src/engines/stm32f4-emu/vendor,
public/vendor/board-engines/stm32f4-emu/site/vendor, public/wasm).
After: 18/18 MATCH. SVD sets: 41/41 in both FE vendor dirs, 0 mismatched
(sha-verified per file; no SVD copy needed — §163 expansion stands);
loose public/vendor/stm32f407.svd also matches. SOURCE FLAG: the brief's
"pkg web wasm 43373286…" is the BUNDLER target (CJS glue, 270 exports.*);
FE consumes the site/vendor WEB set (ESM glue, check:engine-bytes
ownerBuild=site, §162 precedent) — synced site wasm 4970baca…, pkg bytes
deliberately not taken (would break the ONE-build pair + SAME verdict);
facade 22251e99… matches either way. Verification: FE
check:engine-bytes stm32f4-emu all SAME (wasm-pair + facades), overall
exit 1 solely from pre-existing pico-emu MIRROR DRIFT (§162 class,
unchanged); FE-bytes smoke PASS (usb_cdc_test.bin → "USB init done" on
FE L1 glue+wasm+emulator+SVD). README md5 provenance tables updated in
both mirror READMEs (glue b2181408…, wasm a3a32c2e…, emulator 5bf4f091…,
stm32f4 caaf405b…, loaders abd3334f… unchanged); docs/engine-bytes.md:133
+ matrix.md:135,219 still carry 2026-11-28 hashes (FE-lane follow-up,
noted in femirror2/REPORT.md). Backup of the 14 overwritten FE files in
.pw-scratch/femirror2/backup-v264-before/. Nothing committed (ban).

## 217. WB0 census-absence resolved: DFSDM/CRYP/COMP ⚠️→N/A, GPIO row stays (2026-12-15)

Full XML census of `site/vendor/stm32wb09.svd` + `stm32wb05.svd`
(27 entries each, `derivedFrom` count 0 both; record
`.pw-scratch/wb0census/REPORT.md`). Flipped assert-guarded (pre-state
per cell verified): WB09KE DFSDM/CRYP/COMP and WB05KZ DFSDM
⚠️→N/A — zero peripheral entries and zero DFSDM/sigma-delta/MDF/ADF/
AESEN/CRYPEN/DFSDMEN substring hits. WB09 CRYP resolved definitively
(the §210-vs-§152 conflict): no CPU-addressable AES/CRYP entry, no
AES interrupt, no AESEN bit — AES exists only as TRNG entropy
post-processing fields inside TRNG @0x48600000 (19 regs) and as
BLE-radio manual-AES registers inside BLUE @0x60000000 (MANAES*/
AESLEPRIV*, identical on WB05 whose CRYP was already N/A); COMP_1..4/
COMP_SEL are ADC compensation registers inside ADC @0x41006000
(identical on WB05, COMP already N/A there). GPIO·EXTI·watchdogs
stays ⚠️ on both chips (mixed census, no flip): GPIOA @0x48000000
IRQ15 / GPIOB @0x48100000 IRQ16, TIM2/16/17 and IWDG @0x40003000 are
present + claimed, but EXTI and WWDG have zero hits anywhere in
either SVD (only SYSCFG strings = RCC SYSCFGEN/SYSCFGRST fields, no
SYSCFG block/base) — whole-row N/A would deny present silicon,
whole-row ✅ needs an EXTI substitute (GPIOA/B port IRQs 15/16 are
the proof lane's candidate). No present-unclaimed gaps (nothing
exists to claim). FEATURES+AGENTS blocks byte-identical after sync;
checker 50×44 0 bad (WB09KE/WB05KZ WARN 4→1 / 2→1, the GPIO row).
Census + matrix only, no model/code changes. Nothing committed (ban).

## 218. FE stale-hash docs refreshed to v264 (2026-12-15)

FE tree only (docs/engine-bytes.md:133, matrix.md:135+219, plus a
fourth stale copy found by grep in docs/speed-loop.md:132-138);
stm32f4-emu md5/sha rows recomputed from the §216-mirrored files
(glue b2181408, wasm a3a32c2e/4970baca, emulator 5bf4f091,
stm32f4 caaf405b; loaders unchanged). Owner-build wording now
explicit: site/ web-ESM set, not pkg/ bundler (§216 flag). Verified:
check:engine-bytes stm32f4-emu SAME x5 (exit-1 = pre-existing
pico-emu drift, untouched); old-hash grep CLEAN over living docs.
Disclosed survivor: HANDOVER-LANE-matrix.md:47 dated 2026-10-20
snapshot left as historical record. Record .pw-scratch/fedocs/.
Nothing committed (ban, both trees).

## 219. WB0 GPIO row earned: present-subparts judgment, WARN→0 (2026-12-15)

Test-only `wb0prove_tests` (3 pins, peripherals/mod.rs append) drive
each WB0 chip's own SVD map (stm32wb09/stm32wb05, 27 peripherals
each): `wb0_gpio_through_maps` (GPIOA @0x48000000 + GPIOB
@0x48100000: MODER/OTYPER/OSPEEDR/PUPDR/AFR readbacks, ODR direct
write, BSRR set+reset halves, BRR clears, IDR output-level +
pull-up resolution), `wb0_iwdg_kr_gating_sr_through_maps` (IWDG
@0x40003000: KR=0x5555 gating — locked PR/RLR writes ignored,
unlocked PR=5/RLR=0x2AB read back, SR PVU|RVU=3; WINR is the
iwdg.rs documented store, unasserted), `wb0_absent_subblocks_census`
(GPIOA/GPIOB/IWDG carried; EXTI/DFSDM/WWDG/CRYP zero substring hits,
no COMP peripheral, no slot at 0x50060000/0x58001800/0x58000800).
Row judgment (FLIP): the bundled GPIO·EXTI·watchdogs row is judged
on its present subparts — EXTI is N/A-by-silicon on WB0 (no EXTI
block/SYSCFG in either SVD) and WWDG likewise absent (IWDG is the
only watchdog silicon), so under the FEATURES header definition
they cannot be ⚠️ blockers; GPIO+watchdogs are now functionally
proven through-map (cf. I2S/SAI ✅ on F401/F411 with SAI absent;
the L432 GPIO-only hold at FEATURES:316 is distinguished — EXTI
silicon is present-but-unproven there, absent here). Disclosed
residual: GPIOA/GPIOB port-IRQ pend (IRQ15/16 vectors in census)
is not exercised — no EXTI-block interrupt datapath exists on WB0
to substitute; same disclosed-residual class as the CRS/SPI seat
rows. DFSDM (×2)/CRYP/COMP cells were already ⚠️→N/A by the
concurrent census lane (§217, assert-verified pre-state N/A, not
touched). Flips: GPIO row WB09KE/WB05KZ ⚠️→✅ (assert-guarded;
FEATURES+AGENTS blocks byte-identical re-synced after flip);
checker 50×44 0 bad (WB09KE/WB05KZ OK=14 WARN=0 NA=36 — the last
WARN cells in the matrix). Gates (flock-style single-threaded):
wb0prove 3/3, f0prove2 13/13, wb0 filter 39/39 PASS (one transient
red during the run was a concurrent hrtim.rs mid-edit compile
break, cleared on retry; zero failures in wb0prove/mod.rs).
Record .pw-scratch/wb0prove/REPORT.md. Nothing committed (ban).

## 220. FDCAN dedicated RxBuffer datapath (SFEC/EFEC=7) landed (2026-12-15)

Closes the §211 residual ("dedicated RxBuffer datapath (SFEC=7)
still unmodelled"). Census (H7 HAL ConfigFilter +
IsRxBufferMessageAvailable + stm32h743xx.h + SVDs h743/n657 vs
g474/h563/u585): std TO_RXBUFFER matches SFID1 only and takes the
buffer index from filter word bits[5:0] (NOT the filter slot);
ext TO_RXBUFFER matches EFID1 only, index = word2 bits[5:0];
element at RBSA + idx*elem_words(RXESC RBDS) in the shared
SRAMCAN array (§211 law), NDAT1/2 New-Data bit set (w1c clear),
IR.DRX bit19. Programmable variant only — compact SVDs carry no
NDAT/RXBC seats and compact HAL defines configs 0..6, so
Variant::G4 keeps SFEC=7 disabled. Implemented in fdcan.rs:
RxDest::{Fifo,RxBuf} from eval_filter, write_rx_element extracted
verbatim from the FIFO store (FIFO path byte-identical), HPMS
BIDX|MSI=2|FIDX|FLST, pend() routes DRX by ILS bit19 (H7 ils
store widened; all other IR bits keep the compact group mapping
— pre-existing, fdcan_h7_test polls compact TC bit7). Also fixed:
H7 NDAT1/2 reads returned tx_pending (TXBRP duplicate) — now the
Rx New-Data registers. TX dedicated buffers unchanged (TXBAR
staging already covered). Pins (fail-pre RxBuf5 ID left=0):
h7_rxbuffer_dedicated_std_ext_ndta_drx (std->buf5, overwrite,
NDTA w1c, ext->buf40/NDAT2, ANFS reject, FIFO0 regression, ILS19
->IT1, LBCK dedicated-TX->RxBuf5) + g4_sfec7_stays_disabled_
no_rxbuffer. Guest: fdcan_h7_test phase-2 SFEC=7 loopback +
test_fdcan_h7 requires both markers (fail-pre on v264 bytes:
PROG PASS, RXBUF FAIL fl=2). Gates (flock, single-threaded,
LTO=off): fdcan 23/23; full lib 1310 pass / 7 fail / 1 ign —
all 7 concurrent-lane/baseline (gpdma x3, hrtim x3, rand168
§174), zero fdcan. Both wasm targets rebuilt (LTO=off,
wasm-opt -O4; first attempt collided with a concurrent lane's
unflocked build in the wasm-bindgen install step, retry clean),
41 SVDs byte-identical after restore (355e0f13...), vendor
v264->v265 by this lane (concurrent lane ->v266), test_versions
PASS @v266; node test_fdcan_h7 PASS (PROG+RXBUF markers).
Record .pw-scratch/fdcanrxbuf/REPORT.md. Nothing committed (ban).

## 220. §177 WB0 FLASH residuals closed: DMA-from-OTP + OTP census (2026-12-15)

(1) DMA read_ram_byte now consults wb0_otp after the RAM/extra
arms (CPU read8 precedence, same WB0 flash-base gate via
wb0_otp_off): service_sync_dma MemCopy sourced from the OTP
window lands programmed bytes instead of the RAM-view 0.
Pin wb0_dma_mem2mem_from_otp_lands_programmed_word (fail-pre
dst=0; WB09 map, 0x0BADF00D at OTP+0x10 per the §177 probe,
CH1 MEM2MEM 1x32b OTP->RAM; CPU readback asserted first).
(2) Census (.pw-scratch/wb0otp2/CENSUS.md): window is exactly
1 KB @0x10001800-0x10001BFF (RM0505 map + Table 20 User OTP,
DS14210 §3.4.4 last word 0x10001BFC, SEGGER ST_STM32WB0 OTP
bank) — store size/base unchanged. Boundary semantics split by
layer: absolute flash_program_word applies outside/straddling
the window drop whole (silicon-true, already pinned by the
§177 tail asserts), while FLASH_CTRL OTPWRITE ignores ADDRESS
page bits (RM0505 §9.4.6 frozen page; HAL masks the byte offset
&0x300|&0xFF) — arm now queues byte_off & 0x3FF, pin
wb0_otpwrite_address_high_bits_are_dont_care (fail-pre queued
OTP+0x810; ADDRESS=0x204 -> OTP+0x10). Disclosed stores
unchanged: last-word+reset OTP lock freeze unmodelled; NOR-only
stands for "no second programming". Gates (flock, LTO=off,
single-threaded): otp 5/5, wb0 39/39, flash_ctrl 18/18,
dma 119/119, full lib 1317/0/1 (transient reds = concurrent
lanes' mid-edit breaks, cleared on retry; zero in these files).
Both wasm targets rebuilt (wasm-opt -O4), 41 SVDs byte-identical
after restore (355e0f13…), vendor v265->v266 re-checked at bump,
test_versions PASS; node test_wb0flash + test_blinky_f407g PASS
on shipped bytes. Record .pw-scratch/wb0otp2/REPORT.md.
Nothing committed (ban).

## 220b. Duplicate §220 numbering note (append-order artifact)

The FDCAN RxBuffer record above and the WB0-OTP record share the
220 slot by completion order (both re-read a §219 tail and
appended as §220 in sequence; clerical only, §165b precedent).
Nothing committed (ban).

## 220b. Duplicate §220 numbering (append-order artifact)

FDCAN RxBuffer and WB0 OTP lanes both appended as §220 in sequence
(completion order); numbering collision is clerical only, both
records stand. Nothing committed (ban).

## 221. rand168 BFARVALID over-latch fixed: fetch faults set IBUSERR only (2026-12-15)

Closes the §169/§174 last CFSR-only S6 residue (ours=0x8100 vs
rsemu=0x0100, sole diff). Discrimination (s6oracle seed 0x5eed1234,
S6_ONLY=rand168 reproduced pre-fix): Absent tier, BUSFAULTENA set,
stream `bgt +0; bl 0x07b808e6` — BL to an unmapped target, fetch
faults at the loop-top unmapped-pc check, spinning BusFault handler
(one fault; second-fault-overwrite and clear-on-entry hypotheses
excluded by trace). Law: rsemu `bus_fault` Fetch => status
BF_IBUSERR only, far=None (no BFAR write); data =>
BF_PRECISERR|BF_BFARVALID + far. Silicon corroboration (Cortex-M3/M4
manual BFSR table): IBUSERR "does not write a fault address to the
BFAR", PRECISERR writes it, BFARVALID set only where the address is
known. Ours latched (1<<8)|(1<<15) + BFAR=addr for both classes in
the single latch site `raise_bus`.
Fix (cpu/mod.rs): exec => 1<<8 only, BFAR written only on data
faults; data path byte-identical. Covers all exec call sites
(deferred fetch_byte pend, loop-top unmapped-pc, GTZC fetch gate).
Pins: new `precise_fetch_busfault_ibuserr_no_bfarvalid_rand168`
(fail-pre left=0x8100 vs right=0x0100; spinning handler = exactly
one fault, BFAR sentinel 0x0BADF00D seeded and asserted untouched —
a bit-mask-only fix would still fail it) + `busfault_unmapped_fetch`
expectations updated (IBUSERR only, BFAR=0). Gates (flock, LTO=off,
single-threaded): new pin 1/1, busfault_unmapped 2/2, precise_ 3/3,
tz_cfsr 2/2, full lib 1317/0/1. S6 post-fix: rand168 PASS; 240
window 226 pass / 14 diff, zero new diffs vs the §174 baseline
(rand019/rand062 BFSR part aligned to 0x0100; their remaining diff
is the pre-existing MemManage-vs-BusFault routing class). Both wasm
targets rebuilt (flock, LTO=off, wasm-opt -O4), 41 SVDs
byte-identical after restore (355e0f13…), vendor v267->v268
(re-checked at bump), test_versions PASS; node test_blinky_f407g +
test_mpu + test_fpu_irq PASS on shipped bytes. Residual (unchanged,
rsemu parity): BFARVALID stickiness across later faults is OR-latch
on both sides.
Record .pw-scratch/rand168/REPORT.md. Nothing committed (ban).

## 222. GPDMA parked modes landed: fixed-side, exchange, 2D/BRC (2026-12-15)

Closes the §199 parked shapes except trigger-conditioned (stays
parked-forever: no trigger fabric — TRIGSEL/TRIGM have no
in-model producer; documented in gpdma.rs header). Law: RM0456
ch.17 fetched online (§17.4.10 Table 140/141 data-handling order
SBX pre-PAM → PAM → DBX/DHX post-PAM; §17.8.12-17 BRC/SDEC/
DDEC/BRSDEC/BRDDEC, TR3 SAO/DAO, BR2 BRSAO/BRDAO) + SVD census
(U575 GPDMA1; N657 HPDMA DWX bit28, SDW/DDW=3 double-word iff
SAP/DAP=0). Design: ONE descriptor job on the shared
DmaTransfer (append-only serialized idx15 exch_mode, idx16..24
src/dst burst + signed sao/dao/brsao/brdao + block_src/nblocks/
sinc/dinc; active iff src_burst!=0 — concurrent MDMA lane's
idx12..14 stride/endian untouched, all other engines stage
zeros, legacy walk byte-identical). Stage: fixed-side mem2mem +
memory-side-fixed peripheral + 2D (ch12-15, BRC>0 or any offset
nonzero) stage size=BNDT*(BRC+1) with SBL_1/DBL_1 bursts; new
USEF arms for offset alignment + HPDMA double-width gating;
latch settles SAR/DAR at staged finals and consumes BRC.
Drains mirror (MDMA pack seam): Rust service_sync_dma walks
`Gpdma::desc_segments` per-burst (judged per segment), SBX via
mdma::sbx_block (middle-byte swap, word sources), DBX/DHX/DWX
via the existing endian_block permute per dst element; JS
wProcessDma mirrors (wSbxBlock/wDescSegments in
gatherMem/scatterMem/xform). Peripheral-side burst/block jumps
park (JS periph walk is pinc-only) — documented, no silent
mis-copy. Pins (fail-pre 5/5): gpdma_fixed_side_*/exchange_and_2d_*
stage+settle, hpdma_doubleword_dwx_stages, cpu
gpdma_fixed_exchange_2d_core_drain + hpdma_dwx_core_drain
(bytes-land exact incl. 2D DAO/BRDAO image + SAO law), node
test_gpdma phases C/D/E PASS. Gates (flock, single-threaded):
pins 5/5, dma-substring 119/119; both wasm targets (LTO=off,
wasm-opt -O4), 41 SVDs per-file cmp-identical after restore;
vendor bumped v266->v267 (+emulator v68) at build, concurrent
rand168 lane rebuilt merged tree ->v268, test_versions PASS;
one descriptor job = one TCF (house TCEM simplification stands).
Record .pw-scratch/gpdmaexec2/REPORT.md. Nothing committed (ban).

## 223. CAN FINIT gate + GTZC storage residuals closed (§165/§180 leftovers) (2026-12-15)

(1) CAN FINIT (RM0090 §32.4.1 Note: "When FINIT=1, CAN reception is
deactivated" — fetched): receive_frame is the sole reception choke
point (arbitrate loopback/broadcast, can_inject, can_inject_fd all
funnel through it) and now returns lost/no-flags under FINIT=1
(no FIFO store, no FOVR). Dual-CAN gates on the CAN1 master's FMR
(CAN2 compat window mirrors there); CAN3/single on own FMR bit0.
FINIT entry still does NOT clear filter registers (§165 law kept,
FA1R assert in pin). TX ungated (loopback TX completes under FINIT,
self-RX gated). Pins finit_gates_reception_until_cleared +
finit_gates_can2_via_master_fmr (fail-pre verified); in-tree guests
(can_demo/can_test/can_host_rx/m0_can) all clear FINIT in init :=
node test_can/test_can_inject/test_candemo/test_m0_can/test_f072_can
+ board-matrix can 27/0 PASS on built bytes.
(2a) L5 NSWMR saturation-store (RM0438 §5.5.6/7 fetched): START+
LENGTH over 2048 truncates the STORED LENGTH to (0x800-START),
reads return it — implemented in write_tzsc (geom3 arm, 0x30..0x44)
keyed on the instance's GTZC_TZSC spelling (l5_tzsc claim flag;
sys-geometry keying broke the foreign-System unit shape, instance
key is exact). Judge end-clamp unchanged.
(2b) Reserved-bit masking where RM text is explicit ("must be kept
at reset value"): MPCWM CFGR 0x303 (RM0456 §5.6.8), MPCWM R
0x0FFF_07FF (§5.6.9/10), MPCBB CR 0xC000_0001 (§5.8.1/RM0438 §5.6.1 —
exactly the judge-read bits), TZSC CR 0x1 (§5.6.1). Geom1/2 R
length keeps verbatim store (RM0456 saturation is effective-only,
no stored-truncation sentence — judge clamps; L5 is the stored law).
SECCFGR/PRIVCFGR stay verbatim (per-die defined-bit maps differ).
Pins gtzc_l5_nswmr_saturation_stores_truncated_length +
gtzc_reserved_bits_masked_on_cfgr_r_and_cr (fail-pre verified);
four pre-existing verbatim smoke asserts updated to masked readbacks
(R 0x1234→0x0234 ×2, SEC FFFFFFFF→0x0FFF07FF, MPCBB3_CR 0x3→0x1,
L552 TZSC_CR 0x5→0x1). Gates (flock, single-threaded): can::+gtzc::
62/62; fdcan-solo/prove/tz_/m33 169/169 (one combined-run fdcan red
= §209 order-flake class, solo-green). Both wasm targets rebuilt
(flock, LTO=off, wasm-opt -O4; node retry after §220-class install
collision), 41 SVDs byte-identical after restore, vendor raced
264→268 by concurrent lanes (§220/§221/§222; final 267→268 converged
by both this lane and §221), test_versions PASS; shipped bytes =
§221 lane's merged-tree rebuild incl. this change (sha b034dc70…),
test_m33 + test_m33_tz PASS on them. Record .pw-scratch/finitgtzc/.
Nothing committed (ban).

## 224. HRTIM documented stores closed: chopper/burst/ADC-trigger/cross-capture live (2026-12-15)

Law hunt (RM0440 Rev 9 fetched to .pw-scratch/hrtim2/ + in-repo SVD +
Arduino-cache HAL/LL/CMSIS). Demand census: ZERO for all four items
(no in-tree HRTIM guests, no Arduino examples, no Zephyr hrtim
burst/chopper driver) — law-only landing per §173 precedent; every
item had complete pinnable law + observable datapath, so all four
implemented, none closed as store:
(1) Chopper (OUTR CHPx): §28.3.16 start pulse (STRPW+1)*16 ticks +
carrier 16*(CARFRQ+1) at CARDTY/8 duty (0 = start only), AND before
polarity, phase at the physical rising edge (rise_at stamped on
immediate + deadtime-flush rises). The old "RM-only table" claim was
stale — tables are in stm32g4xx_hal_hrtim.h. Also landed the missing
SRT software-reset edge (RSTxR bit0, mirror of SST).
(2) Burst mode: SW + BMTRG timer/master triggers (CMSIS bit map —
SVD BMTRG names diverge at bit23, RM+CMSIS agree TFCMP1, used),
BMCLK roll-over (0..5/11) + prescaled fHRTIM (10), idle BMCMPR+1
anchored at trigger, TxBM/MTBM hold+reset, IDLEM->IDLES forcing
with DIDL deadtime-delayed entry, BMPER flag/IRQ (ISR.17), BMSTAT
rc_w0 termination, BMPREN preload + BMPER-write-blocks quirk;
EEV7/8 + TAEEV7/TDEEV8 pendings ride hrtim_inject_event. Stores:
BMCLK 6..9 on-chip clocks + OCHPEV (pin layer), continuous phase
rotation vs Fig 263 (lengths exact).
(3) ADC triggers: ADC1R..4R ORed bits + ADCER single-source codes
(trig 5..10, odd/even tables), ADCPSx postscaler, broadcast to Adc
instances via new `Adc::hrtim_adc_trigger` (RM Table 67 EXTSEL map,
ADC1/2 vs ADC3/4/5 groups, regular+injected; falling-edge EXTEN
documented no-fire). Adjacent fix: CFGR EXTSEL bit9 was dropped by
the canonical CR2 translation and JEXTSEL/JEXTEN had no home —
full-width fields + readback now. Stores: ADCUR update selection
(immediate = PREEN-off behavior), ADROM center-aligned gating.
(4) Cross-timer capture: CPTxCR[31:12] per SVD rotation (CPT_SRC,
5 groups [SET,RST,CMP1,CMP2]); compares from tick batch, output-1
edges from the apply_latch choke point.
Pins (4 new, fail-pre verified through intermediate reds):
chopper_carrier_modulates_output, burst_single_shot_sw_trigger_
idles_outputs, capture_cross_timer_cmp_and_output_set,
adc_trigger_from_master_cmp_converts (real-map system: master CMP1
-> ADC1 EOC/DR override, deselect stops). Gates (flock, LTO=off,
single-threaded): hrtim 19/19, adc 30/30, full lib 1317/0/1. Both
wasm targets rebuilt (flock, LTO=off, wasm-opt -O4), 41 SVDs
byte-identical after restore (3fb821b2…), shipped wasm b034dc70…
(merged tree), vendor v268->v269 re-checked at bump, test_versions
PASS; node test_hrtim_capture + test_blinky_f407g PASS on shipped
bytes. FEATURES store prose updated. Record
.pw-scratch/hrtim2/REPORT.md. Nothing committed (ban).

## 225. MDMA stored modes landed: endian exchange + SINCOS/DINCOS strides (§83 residuals)

Closes the §83 header residuals (endian/burst modes and
SINCOS/DINCOS≠0 stored raw). Law: RM0433 §14.3.6/§14.5.5/§14.5.6 +
stm32h743.svd MDMA_C0CR/C0TCR census + ST HAL increment/endian macro
encodings (record .pw-scratch/mdma2/LAW.md).
(1) Endianness exchange (CR BEX[12]/HEX[13]/WEX[14], already stored
via CR_MASK): per DSIZE element, BEX swaps bytes in each halfword,
HEX halfwords in each word, WEX words in a doubleword (byte-position
XOR permute; the three compose — all-bits on a dword = full reversal).
Stage gates by RM applicability (BEX DSIZE>byte, HEX DSIZE>=word,
WEX DSIZE=dword). Applied post-pack in both drains
(`endian_block` in mdma.rs; `wEndianBlock` JS mirror).
(2) Increment offsets: SINC/DINC 00 fixed / 10 inc / 11 dec (01
reserved → fixed, documented), step = SINCOS/DINCOS size (1/2/4/8)
independent of SSIZE/DSIZE; pointer advance at block end =
stride × elems (per-channel `src_adv`/`dst_adv`). Plumbing:
DmaTransfer append-only vec idx12..14 (src_stride, dst_stride,
flags|mask<<2|width<<5); Rust MemCopy drain + JS wProcessDma gather/
scatter per element (pack now composes with strides — the old
decline-while-offset pin superseded). DELIBERATE COMPAT SHIM: the
bare reset config (mode=00+offset=00, every legacy guest/pin) keeps
its pre-existing "increment by element" meaning instead of silicon
fixed; any explicit mode/offset programming follows silicon exactly
(mode=00 behavior otherwise unchanged, existing pins green).
(3) Bursts (SBURST/DBURST): bus-arbitration grouping only (2^N
beats) — no effect on landing addresses/order/final SAR/DAR in this
atomic-stage model; stored in TCR, pinned no-op.
Pins (fail-pre verified on v264 bytes: MDMA-MODES FAIL 24 checks —
raw/contiguous landings; pins fail-pre per mode): native
stride_decode_table, endian_transform_exact (BEX/HEX/WEX/composed,
tail guard), stride_and_endian_stage_and_latch_advance (dec SAR
−16, DSIZE=byte mask-out, legacy SAR+=bytes); node
site/test_mdma_modes.mjs (33 checks: BEX/HEX/WEX/reversal exact
bytes, src-stride gather + SAR+=32, dst-stride scatter + gap
sentinel, dec-source landing/SAR, fixed-source repeat, pack+stride
compose, pack+BEX, burst no-op, legacy identity) wired into the
package.json test chain after test_mdma_pack.mjs. Gates (flock,
single-threaded): mdma 22/22, dma 119/119; node test_mdma_modes +
test_mdma_pack + test_gpdma PASS, board matrix 639/0 on this lane's
build. Both wasm targets rebuilt by this lane (flock, LTO=off,
wasm-opt -O4; first web attempt hit the §220-class wasm-bindgen
install collision, outputs verified by execution), 41 SVDs
byte-identical after restore (355e0f13…), vendor bumped v266->v267
by this lane (concurrent §221/§222/§223/§224 lanes rebuilt the
merged tree ->v269; test_versions PASS @v269, mdma_modes/pack/
gpdma PASS on shipped v269 bytes). Concurrent-lane note: the
GPDMA lane (§222) appended DmaTransfer fields at vec idx15..24
after this lane's idx12..14 cleanly; its in-flight test_gpdma
C/D reds during this lane were theirs (settled PASS @v269).
FEATURES + §83-era prose updated. Nothing committed (ban).

## 226. FEATURES prose audit: stale residual/store claims refreshed (2026-12-15)

Docs-only lane (`.pw-scratch/docsaudit/`; FEATURES.md prose outside the
chip-matrix block only — matrix cells untouched, block sha256
63159648… identical FEATURES==AGENTS before/after; checker
50×44 0 bad, output byte-identical before/after). Grep census
(documented store/remain/residual/unmodelled/unexecuted/held/
skeleton/store-only/not yet/pending) cross-checked per hit against
the § records. Changes (before→after):
(1) HRTIM (§224): G474 bullet "fully claimed apart from documented
stores (…stores landed … AGENTS §220" → "apart from narrow documented
HRTIM sub-stores (BMCLK on-chip clocks/OCHPEV, ADCUR/ADROM gating —
§224; capture/chopper/burst/ADC-trigger/cross-capture landed live)".
The §220 cite was wrong (§220 = FDCAN RxBuffer / WB0-OTP duplicates);
H743 bullet §220→§224 likewise. MDMA (§225) verified already landed
in both FEATURES spots (H743 bullet endian/SINCOS live, bursts
store-only-by-design pinned no-op; chip-table "MDMA modeled") — no
edit.
(2) GTZC (§171/§178/§180/§181/§182/§223): U585AI intro clause "its
security rows are ⚠️ (claimed; TF-M crypto not attributable)" →
"rows are ✅ via wave-2/3 through-map pins (AES/HASH vectors, not
TF-M attribution alone)"; cite list extended §181/§182/§223. Chip-table
GTZC "full enforcement" notes (U575/H563/L552) verified current.
(3) GPDMA (§199/§222) + RAMCFG/RISAF/LPTIM (§170/§209): N657X0 chip
note "GPDMA/HPDMA/LPTIM/RAMCFG/RISAF-class blocks benign-0" → claimed/
executing (fixed-side/exchange/2D live, trigger-conditioned parked),
RAMCFG/RISAF storage+locks (§170), LPTIM claimed; remaining-25 bullet
N657 parenthetical "unclaimed benign-0" → claimed and executing /
pin-proven (§196/§199/§202/§209/§222), and the bullet head now
qualified "wave-1/wave-2 audit state — since superseded … (all 44
columns now 0 ✗ / 0 ⚠️)" covering its other dated ⚠️ clauses (F769
CEC/LPTIM/CAN3, G431 CAN/CORDIC/FMAC, H742/H750/F7/F765 holds).
(4) SPDIFRX (§196): smallprove residual "IRQ pend hardcoded 97 vs
F446 94, no per-map hook" → per-map seats landed (94/97/152).
(5) G4/L4 seat defects (§205) + wave-3 (§210): wave-2 bullet Held
sentence annotated (COMP/USB seats fixed §205; FPU/SD/SAI earned
§210) and residuals clause annotated (OPAMP-detector/CRS/BTR/BKPR
fixed §205; EXTI bank-2 seat remains as stated — no §205 arm).
(6) v8m EXTI (§204): M33 wave-2 disclosed gap annotated (IMR1@0x80
split flip landed, pins x7); H5/L5 FLASH-lock clause left as
disclosed. F767 intro ⚠️-cells clause past-tensed (column 0 ⚠️ via
wave-2/3 pins; bare-demo expectFail rationale retained).
(7) Chip-table notes: F412 I2C4 "unclaimed benign-0" → claimed (pin
`f412_dfsdm_i2c4_claimed`); F769 "CAN3/I2C4/SAI2 unmodelled" → claimed
(§165 CAN3; I2C/SAI name arms, SAI2 capture pin); G431 "the rest ⚠️"
→ FDCAN/CORDIC/FMAC ✅ (wave-2/3 pins); WB0x pseudo-row "Not wired
(documented blocker) … no board record" → wired via WB09KE/WB05KZ
records (SVD count 28 also stale vs §217 census 27).
(8) I2C §: "under re-verification" → "in-app re-verified (limitation
#4, RESOLVED)". Speed/RAM §: "remain frontend-lane verification" →
FE-verified (limitation #7 PASS), pace cells remain (limitation #13,
text untouched per instruction).
Checked and left untouched (still true): WB0 FLASH (§177/second-§220
— FEATURES claims only "programming executes", no residual sentence
exists to close); CAN FINIT (§223) and FDCAN RxBuffer (§220) — zero
hits in FEATURES (no leniency/unmodelled claim present); FMC span
(§214 — already earned in the FMC-span bullet; wave-3 "cells held —
see below" resolves in the next bullet); AE3 (§206/§213 — the only
FEATURES AE3 clause is the N657-map note, still true: AE3 images
fault on the N657 map, stand-in map carries the camera proofs);
SpiRegFile LOC — no figure quoted in FEATURES (recomputed anyway:
`stm32-periph-wasm/src/ext_devices/spi_regfile.rs` = 1056 lines);
CSELR store-only by design; ADC injected/watchdog + stop/standby
sweep cells still pending; OCREF combining still unmodeled (#11);
NRF24 simplifications (#8 dangling clause verified true — CE timing,
role/CRC/data-rate gating, pipes 1–5, shared default bus, §186
residuals); WB0 GPIO port-IRQ disclosed residual (§219); Limitations
#1–#12 residual clauses all verified (resolved/done as headed; #7
remaining = #13 pace only); F767 DSI/MDIOS unclaimed; F405 SPI4-6
SVD-omission. Note: AGENTS.md head is a diverged older FEATURES copy
— not synced by this lane (matrix block remains the synced surface);
its pre-§171 GTZC/store sentences are superseded by §171+ records.
Scratch `.pw-scratch/docsaudit/` (before-copies, checker before/after,
diff). Nothing committed (ban).

## 227. Final S6 rsemu-differential recount: 974/1040, zero new diffs (2026-12-15)

Verification-only lane (no model changes, no rebuild; scratch
`.pw-scratch/s6final/REPORT.md` + logs/traces). Vendor re-check first:
`test_versions` PASS (vendor v269, 22 refs/11 groups). Harness
`.pw-scratch/s6oracle` rebuilt on the current tree (flock, LTO=off);
seed 0x5eed1234 default corpus (40 curated + N random).
Counts: full 1040 (`S6_N=1000`) **974 PASS / 66 DIFF** = §174 baseline
973/67 + rand168 fixed by §221 (single-vector `S6_ONLY=rand168` PASS
confirmed); window 240 **226 PASS / 14 DIFF** — identical count,
diff-name set, and diff lines to §221. Curated 40/40 PASS both runs.
Per-vector comparison vs §174/§221 baselines: zero new diffs, zero
regressions; only changed lines anywhere are rand019/rand062 CFSR BFSR
byte 0x8100→0x0100 (the §221 IBUSERR fix itself; their remaining split
is §221's documented MM-vs-BF routing). Per-class census of the 66
(trace-verified per signature group; §169/§221 named assignments kept):
class-10 benign-0 hole policy 26 (incl. downstream USG-spin finals +
reconverged), addr-0 alias 16 (incl. rand272 vector-through-alias +
§169-named rand381/599/981), fetch-attribution 6 (rand324/730 §169,
rand145 BX→0 proven, rand277/488/504 wild-fetch), ram/frame residue
9/11 5 (ram-only rand047/152/306/559 + rand327), cross-state
SVC/attribution destination split 5 (REPORT2 class-9 family:
rand111/531/649 HF-vs-SF, rand398/853 SVC entry), MM/USG-vs-BF routing
4 (rand019/062 §221, rand378/692 UNALIGNED-vs-PRECISERR), INVSTATE
branch-even routing 3 (§169 rand451/489/588; rand451 BX-even proven),
MRS-sysm split 1 (rand137 §169). Window-14 subset: A4 B1 C9 1 D1 E3
F2 G2. No new diff classes. Nothing committed (ban).

## 228. Full acceptance battery (post-§220–§225 tree): all gates PASS (2026-12-15)

Verification-only lane (no code changes; logs in
`.pw-scratch/battery2/1_versions.log`, `2_cargo.log`, `3_mock.log`,
`4_npm.log` + `4_npm.exit`, `5_matrix.log`/`5b_block_identity.log`/
`5c_matrix_recheck.log`, matrix extracts `matrix_FEATURES.md.txt`/
`matrix_AGENTS.md.txt`), run on the v269 tree (§220 FDCAN RxBuffer,
second-§220 WB0-OTP DMA, §221 rand168, §222 GPDMA parked modes,
§223 CAN FINIT+GTZC masks, §224 HRTIM stores, §225 MDMA modes):

| Gate | Verdict | Evidence |
|---|---|---|
| 1. `test_versions` | PASS | `VERSIONS PASS (22 references, 11 groups, vendor v269, __doomVer 255)` |
| 2. Cargo full lib, single-threaded (`flock`, LTO=off `--release --lib --test-threads=1`) | PASS | `1317 passed; 0 failed; 1 ignored` in 38.00s; `rcc::wb_layout_enr_cr_cfgr_csr ... ok` (documented §198 baseline not reproducing, as §215) |
| 3. Mock consumer | PASS | `MOCK-PERIPH PASS (394 checks)` (same count as §215) |
| 4. `npm test` full chain | PASS | exit 0 (`4_npm.exit`=0); all 100 `&&`-chained `node site/…` invocations `test_stm32f4_api` … `test_fdcan_h7` completed (exit 0 on an `&&` chain proves every token); board matrix inside the chain `MATRIX pass=639 fail=0` |
| 5. Matrix census (`matrixall/verify.py`) + block identity | PASS | `data rows: 50 \| bad rows: 0`; **zero WARN and zero ✗ on all 44 chips** (WB09KE/WB05KZ WARN 4/2 at §215 → 0/0 per §217/§219, OK=14 NA=36 each); FEATURES chip-matrix block byte-identical to AGENTS block (57 extracted lines, `cmp` clean, sha256 981c33e8… both) |

Gate-4 key tails: `MDMA-MODES PASS (33 checks)`, `MDMA-PACK PASS
(12 checks)`, `GPDMAEXEC TEST PASS` (phases A–E: mem2mem, linked
ULEF, fixed-src, SBX+DBX+DHX exchange, 2D DAO/BRDAO), `M33FPU PASS`
(exact bits 40800000/40700000/40800000/40600000 ×7),
`F072CAN PASS`, `FPUG4L4 PASS` (×3), final token
`FDCAN-H7-GUEST PASS` with both markers (`FDCAN PROG PASS` tc=1
id=0x321 data=PING + `FDCAN RXBUF PASS` ndata=0x20 drx=1). Earlier
tails also present: `WB0 FLASH PASS`, `IMU PEER PASS`,
`INAV-CLI PASS`. FAIL-token census of the npm log: the only `FAIL`
strings are the two benign guest-counter lines `FAIL: 00000000`
(flash_test SUMMARY PASS:0000000B, spi_flash PASS:00000009 — zero
failures counted), negated ok-lines (`DCRCFAIL`/`DTIMEOUT` not
pre-set), and `PASS no guest FAIL lines` — no real FAIL token.
Baseline comparison vs §215: vendor v264→v269, cargo 1293→1317
(= the §224/§225 lane-close counts, zero failures by name — none),
mock 394 unchanged, board matrix 639/0 unchanged, matrix WARN
cells 6→0 (§217/§219). Mid-battery note: §226 (FEATURES prose
audit, matrix block untouched) and §227 (S6 recount,
verification-only) appended to this file while gates ran; Gate 5
was re-run after both (`5c_matrix_recheck.log`: 50 rows/0 bad,
identity still true), so the verdicts cover the current tail.
Nothing committed (ban).

## 229. Fresh-seed S6 sweep (0xC0FFEE01): 982/1040, one new-class candidate (2026-12-15)

Verification-only (no model changes, no fix; scratch
`.pw-scratch/s6seed2/REPORT.md` + logs/traces). Vendor v269 PASS first;
harness rebuilt (flock, LTO=off). Seed passed decimal
`S6_SEED=3237998081` (harness parses u64 decimal; binary echoes
`seed=0xc0ffee01`). Counts vs §227 (seed 0x5eed1234): full **982 PASS /
58 DIFF** (was 974/66), window **230/240** (was 226/240), curated **40/40**
both runs. rand168-class does not recur: no CFSR-only diff, no
(0x8100,0x0100) pair among the 22 CFSR pairs; positional rand168 PASS on
the new seed and the original vector PASSes single (`S6_ONLY=rand168`,
old seed). Census of the 58 (trace-verified, §227 discriminators):
class-10 benign-0 22, addr-0 alias 18 (incl. first-data-divergence roots
rand222/248/410), fetch-attribution 7, ram/frame 9/11 7, cross-state SVC
split 2 (rand260/792 ip3/7), INVSTATE routing 1 (rand927 INVPC-vs-INVSTATE
variant, BX→wild-even), MM-vs-BF 0, MRS-sysm 0, **NEW 1: rand071** —
rsemu APSR.Q (bit27) + r6=0x007fffff appear in the traced step retiring
TTA r7,[r2=0x5c7d] + MOVS r6,#0x17 (ours Q=0, r6=0x17, r7=TT-resp preserved
vs rsemu r7=0 fault-dest-zeroing on the following STLEX), both sides then
USG ip6 with no CFSR diff; rsemu's only exec.rs Q setters are DSP
saturating ops and its TT arms set no Q, so ours-missing-TT-law vs rsemu
pipeline artefact is undecided from the trace (both insns retire in one
rsemu step) — fix-lane minimal probe needed, not attempted. Window-10:
A2 D4 E1 G2 NEW1. Nothing committed (ban).

## 230. Flat whole-program matrix subset: 5/8 PASS, CBZ always-taken proven (2026-12-15)

Verification-only (no code changes; scratch `.pw-scratch/flatmatrix/REPORT.md`
+ per-entry logs/probes). Gate = harness's own `createEmulator({tb:true,
flat:true})` (`site/test_tb_fetch.mjs:68`; `flatOn` emulator.js:3311 needs
tbDirect⇒tb). test_board_matrix.mjs has no FLAT env (TB only, line 381), so
subset ran via verbatim scratch copy `matrix_flat.mjs` (diff: path rebase,
`flat: FLAT==='1'`, `[FLATINFO]` engagement log; site untouched). Each entry
ran TB=1 vs TB=1+FLAT=1 on vendor v269 bytes (test_versions + test_tb_fetch
PASS re-run in-lane). TB 8/8 PASS; FLAT **5/8**:

| entry | TB | FLAT | flat engagement |
|---|---|---|---|
| blinky/f401 | PASS | **FAIL wrong-result** | 19 blocks, hits 3539, transl 59,880,910 |
| blinky/f429 | PASS | PASS | 19, hits 302, transl 4,886,286 (≈TB) |
| adc_demo/f429 | PASS | PASS | 19, hits 13, transl 32 (weak) |
| pwm_demo/f429 | PASS | PASS | 19, hits 7, transl 18 (weak) |
| fpu_test/f429 | PASS | PASS | 16, hits 1, transl 2 (barely entered) |
| usb_cdc_test/f401 | PASS | **FAIL hang** | 19, hits 326, transl 15,341,778, devCalls 3,009,168 |
| eth_http_f429/f429 | PASS | PASS | 75, hits 8262, transl 774,958 (strong) |
| comprehensive_test/f429 | PASS | **FAIL wrong-result→hang** | 24, hits 123, transl 2,998,075 |

F1 (proven/minimized): flat CBZ/CBNZ **always taken**. blinky/f401 flat
uart drops all 4 banner lines (first missing marker `=== Blinky ===`),
tick loop (outside flat module, blocks ≤0x11a) correct. PC trace: flat
`ldrb r1,[r0]` at uart_puts 0x800005c loads 0x3d correctly (regs at puts
entry identical to TB, r0=0x800022c), then `cbz r1,0x72` taken → bx lr,
block 0x60 never runs (r2 stale 0x8a). Synthetic 4-case matrix
(`probe_cbz2.mjs`, CBZ/CBNZ × r0{0,1}, SRAM-slot markers): interp 4/4,
flat takes branch in **all 4** (2 vacuously-correct). Source audit
inconclusive: flat_decode (tb_xlate.rs:5275), emit_cond RTEST (634),
BrCond emission (5917), global layout (5997) all read correct and
tb_xlate.rs is HEAD-clean vs today's v269 build ⇒ emitted bytes diverge
from intent in the RTEST chain (candidate tb_emit.rs Code encoding);
only classify-level CBZ tests exist (4705) — fix lane: dump emitted
module for synthetic CBZ image + add flat execution pin. Loop-TB RTEST
not proven either way (synthetic declined under loop-TB, hits=0).
F2 usb_cdc_test/f401: flat uart stops after `USB init done` (first
missing `ENUMDNE`), no fault, guest polling (devCalls 3.0M) — hang,
root unisolated (CBZ hypothesis unproven; its puts path printed fine).
F3 comprehensive_test/f429: correct through SAI PASS, at DCMI prints
garbage `0000002B00000000` then silence, DONE never reached, no fault —
wrong-result→hang, root unisolated. Secondary S1 (source-proven): flat
run() sets tb_exit from local 0 (pc) not local 1 (budget)
(tb_xlate.rs:6043) ⇒ budget check never fires, `emu.step(1)`
over-executes under flat (probe_pc: pc 0x51→0xeb in one step) — debug
single-step broken under flat. S2 observed: 1-inst-step flat emits NUL
uart_u32 digits (100k steps correct), unisolated. Flat stays
opt-in-diagnostic — findings, not blockers. Nothing committed (ban).

## 231. Firmware hunt 4: PX4 FMUv6X banner, BF F405 + iNav F722 CLI, Zephyr H743 shell (2026-12-15)

Real downloaded firmware on vendor v269 (`test_versions` PASS at start
and close; no Rust touched, no rebuild/?v= bump, no model defects
found). Assets in `~/fwhunt4_assets/`; full record
`.pw-scratch/fwhunt4/REPORT.md` (+ probes/results).
(1) PX4 FMUv6X v1.18.0 (px4_fmu-v6x_default.px4, board_id 53, app
@0x08020000) on the stm32h743 own map (DTCM/AXI/SRAM1-3 windows per
PX4 script.ld, SDIO bound, FM25V02A FRAM peer SPI5/PG7, console
USART3): banner + board detect PASS — `[boot] Rev 0x0 : Ver 0x0
V6X000`, `Fault Log is Armed` @59M inst, `HW arch: PX4_FMU_V6X`,
Release 1.18.0 — then `mount failed` + `formatting /dev/mmcsd0`
@180M and a fault-free silent stall through 500M inst: nsh is a §70
cadence faithful-wall (2000-inst cadence never reaches banner; 200k
reaches formatting, same family as FMUv2 §176/FMUv5 F765). Pre-banner
discrimination: SRAM1-3 window must cover the full 288K (128K envelope
BusFaulted BFAR=0x30047ff8 in heap-init → panic on the USART2 debug
tap); without the FRAM peer the guest blocks silently pre-banner
(idle+SysTick alive, USART3 enabled, no TDR writes).
(2) Betaflight 2026.12.2 unified STM32F405 (own stm32f405 map, flash
1M/RAM 128K+CCM): PASS — enumeration (0483:5740, "Betaflight
(STM32F405)") @28M, CLI banner `# Betaflight / STM32F405 (F405)
2026.12.2 Dec 10 2026 / 19:57:35 (f2dcc029b) MSP API: 1.49` +
`config reset: EMPTY`, fault-free. First BF unified proof on its own
map (§176/§201 fixes carry).
(3) iNav 9.1.0 MATEKF722: PASS with harness peers — enumeration
("iNav"/Virtual ComPort) @22M, CLI `# INAV/MATEKF722 9.1.0 Jul 8
2026 / 02:14:12 (15317503)`. Bare/mpu6500-only runs never answer `#`
through 1.6B inst: late stack histogram isolated a bounded autodetect
retry (`delay(10ms)` ×200 expecting ID byte 0x48='H', HMC5883L at
0x800c06a/0x803b0bc; `USE_MAG_ALL` + BMP280 baro on I2C1 per target.h).
Fitted peers: MPU6500 SPI1/PC2 (detect lands PWR_MGMT_1 0→1), MAX7456
SPI2/PB10 (no diag effect), generic I2C regfiles HMC5883L@0x1E
('H','4','3') + BMP280@0x77 (ID 0x58) — CLI then answers (~650M inst
to first answer at STEP=400 polling). CYCCNT/SysTick/micros verified
advancing throughout — no model defect.
(4) Zephyr 4.3.0 nucleo_h743zi shell_module (prebuilt west build
reused from ~/fwzeph/build_shell_h743zi; 4.3.0 board name has no
/stable/ qualifier) on the stm32h743 own map, USART3 console: PASS —
`uart:~$` + help + `Zephyr version 4.3.0`, fault-free, 4/4 checks.
Nothing committed (ban).

## 232. Full board matrix TB=0 vs TB=1: both 639/0, zero divergences (2026-12-15)

Verification-only (no code changes, no rebuild; scratch
`.pw-scratch/tb0matrix/REPORT.md` + logs/probe). Vendor v269 PASS.
Gate found harness-side: `site/test_board_matrix.mjs:381`
`tb: process.env.TB === '1'` (emulator.js default `tb=false`), so the
npm-chain (§228) 639/0 run with no TB env is by code the **TB=0** arm —
both arms were run full here to remove the premise ambiguity, same
entry set/step budgets as `npm test`:

| Arm | Command | Verdict |
|---|---|---|
| TB=0 interpreter | `env -u TB node site/test_board_matrix.mjs` | pass=639 fail=0 (4:49.18) |
| TB=1 translated | `env TB=1 node site/test_board_matrix.mjs` | pass=639 fail=0 (3:00.11) |

Pass-TB1/fail-TB0: none. Pass-TB0/fail-TB1: none. Fail-both: none.
Log diff identical apart from the `/usr/bin/time` block; zero
FAIL/MISSING/UNEXPECTED lines either arm. Translator divergence list
for a follow-up lane: **empty on the matrix entry set** (flat
whole-program mode is §230's separate path, out of scope here).
Engagement probe (`probe_engagement.mjs`, full-budget no-break runs):
UART char counts identical TB0/TB1 on all 5 cases; TB hits blinky
3529, eth_http 21316, freertos 62, fpu_test 0 (shape declined to
interpreter by TB_MIN_RUN design — coverage limit disclosed: a TB=1
pass proves the translated shapes exercised, not every instruction).
TB=0 fast smokes all exit 0: test_versions, test_blinky_f407g,
test_tb_xlate (240 checks), test_tb_fetch (17), test_fpu, test_mpu,
test_blinky. Nothing committed (ban).

## 233. rand071 NEW-class candidate resolved: harness self-mod artefact, no TT→Q law (2026-12-15)

Full record `.pw-scratch/rand071/REPORT.md` (+ rsprobe logs,
probe071.rs). ARM ARM DDI 0553 C2.4.211 TT Operation is only
`R[d] = TTResp(...)` — no flag update; APSR.Q is set solely by
saturating arithmetic/certain multiplies (sticky). rsemu census:
`test_target` (exec/tz.rs:760) + non-TZ TT arm (exec.rs:5946) set
no flags; lift.rs has no TT arm (interpreter-only); rsemu's only
Q setters are DSP saturating ops (exec.rs:5109/5123/5139/5155).
Our TT arm (thumb.rs:7899) likewise writes only Rd — already
silicon-true, no model change. Minimal rsemu probes (Interp,
s6oracle-faithful setup): TTA alone (unmatched 0x5c7d / RAM /
flash), TT unmatched, TTA+MOVS, MOVS+TTA, TTA+NOP+MOVS,
TTA+MOVS×2 all → resp correct, r6=0x17, Q=0. Root cause of the
§229 signature: harness seeds r1=0x08000100, so the stream's
`STR r2,[r1]` self-modifies rsemu's RAM-backed flash alias
(TTA hw1 at 0x102 → 0x0000); execution then decodes at 0x104
`F780 2617` = USAT r6,#23,r0,LSL#8 (dp-plain-imm sat arm) →
saturation 0x007fffff + Q, and r7 stays initial 0 because the
TTA never retires. Exact-shape probe reproduces the harness
rsemu final state step-for-step (pc102/cyc4 → pc104/cyc5 →
pc108 xpsr 0x09000000 → handler 0x09000006); raw-F7802617 probe
confirms the USAT decode in one step; no-STLEX variant keeps
all three sub-diffs (STLEX innocent — and with r1=0 the TTA
response survives the faulting STLEX, disproving the §229
fault-dest-zeroing guess). Ours drops the STR (mem.rs:393 NOR
law: guest flash stores ignored absent FLASH_CR programming) —
silicon-correct; matching rsemu here would require silicon-false
writable flash. Pins (test-only, cpu/tests.rs):
tz_tta_movs_leave_apsr_q_unchanged_rand071 (Q seeded 0/1 ×
unmatched TTA+MOVS + exact selfmod shape: flash word unchanged,
resp written, r6=0x17, Q untouched) +
tz_tta_match_leaves_apsr_q_unchanged_rand071 (MPU-matched
alt-domain TTA: resp + Q untouched both seeds); fail-pre by
TT-sets-Q mutation (both red, reverted grep-clean). Gates
(flock, LTO=off, single-threaded): rand071 2/2, tz_ 38/38,
precise_ 3/3. S6: old-seed (0x5eed1234) positional rand071 PASS;
new-seed (0xC0FFEE01) rand071 DIFF byte-identical to §229 —
classified self-modifying-store-to-flash-alias policy
(harness memory-model class; fix belongs in s6oracle's flash
mapping, not the emulator). Rust touched (test-only) →
discipline applied: test_versions PASS @v269 first; both wasm
targets rebuilt (flock, LTO=off, wasm-opt -O4; manual 41-SVD
backup/restore, sha-identical; bytes 4a51c4a6… both);
?v=269→270 + emulator ?v=68→69 + __doomVer 255→256 (re-checked
at bump); test_versions PASS @v270/256; test_blinky_f407g PASS.
Nothing committed (ban).

## 234. FEATURES #13 final pace re-measure: §52 contract confirmed, verdict stands (2026-12-15)

Measurement + docs only (scratch `.pw-scratch/pacefinal/REPORT.md`
+ raw JSONL `page_full2.log`/`census.log`). Precondition honoured:
battery2 was still in its npm chain at lane start (15:36); waited
(poll log) until npm exit 0 at 15:43:54 (all gates PASS: cargo
1317/0/1, mock 394, versions v269, matrix 639/0 — §228) before
measuring on v269 bytes (`b034dc70…`). Conditions FLAGGED storm
throughout: powersave governor, loadavg 25.6→42.5 rising across the
page run (runnable 2–19; cgroup cpu.max ≈8 cores shared with all
sibling agents: esp32sim rustc, picoemu, FE vite/vitest/playwright
lanes, sibling board-matrix, in-repo rustc test build; a sibling
rebuild swapped wasm at 16:09:34 / emu-worker+app 16:10:43, after
all F407/F401/eth/NOTB visits). Harness note: Playwright's bundled
headless_shell renderer froze on console.html (2× goto timeout,
diag: commit <0.5s then evaluate blocked ~143s → target closed;
system Chrome 154 loads the same page in <0.5s, cf. test_browser's
CDP path) — scratch probe copy switched to system Chrome +
180s timeouts (product code untouched; pace2x original untouched).

TB census (node, diagnostic): replicated to the digit a third
time — 19,957,567/20,000,000 = **99.79%** translated, 1189 hits,
23 entries, 9 UART ticks TB on/off, identical on F401/F411/F407/
F429 maps. NOT TB-bound stands.

Page-side (loop-stopped best-of-5 ceilings; live pace ratios =
achieved ÷ pace×clock, 5s windows, 2 interleaved rounds):

| Chip | Ceiling r0/r1 (MIPS) | pace=1 r0/r1 | pace=2 r0/r1 |
|---|---|---|---|
| F407 blinky 168M | 877.2/862.1, 431.0/387.6 | **1.002** (168.3 MIPS), 1.707† | slope-invalid‡, 0.847 (284.7) |
| F401 blinky 84M | 41.8/41.2, 43.3/40.8 | 0.501 (42.1), 0.477 (40.1) | 0.241 (40.5), 0.132 (22.1) |
| F411 blinky 100M | 41.7/41.2, 24.0/23.5 | 0.402 (40.2), 0.219 (21.9) | 0.203 (40.5), 0.119 (23.8) |
| F429 blinky 180M | 41.8/41.4, 40.7/36.4 | 0.225 (40.5), 0.184 (33.2) | 0.091 (32.7), 0.112 (40.4) |
| F407 eth_http (r0) | 757.6/500.0 | 0.414 (69.6, rAF 13.5) | 0.235 (78.8) |
| F429 eth_http (r0) | 450.5/409.8 | 0.573 (103.2, rAF 16.6) | 0.347 (124.8) |

† F407 r1 pace1 = transition-overshoot artifact class (pace2x saw
1.41× the same way; jump-median burst = 22.4M = 4×5.6M pace-1
allowance exactly). ‡ F407 r0 max/pace2 slopes negative = u32
inst-counter wrap inside the window at ~800 MIPS rates (positive-
diff jump analysis unaffected: unpaced 12.8M inst/burst
BURST_STEPS-bound signature intact, cycles 16.3ms r0 / 38.5ms r1;
small-chip crawl windows exec-bound ~41ms cycles, duty 94–101%).

Verdict: the §52 pace=1 contract is now **confirmed** (F407 pace1
1.002× in the 877-MIPS-ceiling fast window, band 0.98–1.02) where
pace2x could neither confirm nor refute it; best observed page
ceiling updated 602→877 MIPS (F429-eth 450). Sustained verdict
**unchanged**: F401/F411/F429 blinky live crawl stays pace-
invariant ~22–42 MIPS under contention (F429 pace1 0.18–0.23× vs
pace2x 0.08× — level moved, conclusion didn't); sustained 2x still
needs a quiet performance-governor host. FEATURES #13 got a
minimal dated addition (contract confirmation + updated peaks/
crawl, structure and verdict preserved); Speed-section Dec-12
ratios untouched (consistent). NOTB ceilings this run (F407 200,
load rising) do not support the older TB-off≥TB-on same-window
clause either way — census counts are the load-independent part.
Nothing committed (ban).

## 234. Flat-module F1+S1 fixed: forward BrCond unconditional-call arm (§230 closure) (2026-12-15)

Root cause (dump-proven, `.pw-scratch/flatfix/`): `emit_flat_block`'s
forward-edge match arm read `FlatTerm::Br(t) | FlatTerm::BrCond {
target: t, .. } if in-module && t > b.pc` and emitted a bare
`call $target` — pre-empting the BrCond arm below it (`emit_cond` +
if/else edges), so EVERY forward conditional branch in a flat module
(CBZ/CBNZ and B.cond alike) was unconditional. Backward edges were
unaffected (kind-3 resume), which is why eth_http passed pre-fix.
Dump via `bindings.tb_flat_build` + wasm-tools disasm of the synthetic
CBZ image: pre-fix func[4] (block 0x08001000) ended `call 6` with no
`global.get`/`i32.eqz`/`if`; post-fix it reads `global.get 0;
i32.eqz; if; call 6; return; end; call 5` (fall). `tb_emit.rs` Code
encoding was innocent (§230's candidate cleared). Fix: BrCond removed
from the unconditional arm (Br only), with the reason commented.
S1: flat `run(pc,budget)` stored local 0 (pc) into tb_exit — now
local 1 (budget), one token; dump func[1] pre-fix stored local.get 0
twice, post-fix local.get 1 then local.get 0. Loop-TB audit: the
translator's Skip/Exit/Call body ops all emit `emit_cond`+`if`
(tb_xlate.rs ~3069-3101) — no same-root bug there.
Pins (fail-pre verified): native `flat_cbz_cbnz_emit_rtest_before_
forward_edge` + `flat_run_stores_budget_local_into_tb_exit`
(flat_tests; byte subsequences [23 rn 45 (45) 04 40] and the run-body
[42 00 24 16 20 01 24 09 20 00 10] absent pre-fix, both red pre-fix);
node `site/test_tb_flat.mjs` (28 checks, wired into package.json
test+test:unit after test_tb_fetch): CBZ/CBNZ x r0{0,1} + BEQ/BNE x
Z{0,1} (interp reference + flat + engagement each) and the step(1)
budget pin (pc resumes at the CBZ terminator 0x08001002, only the
movs retired, slot untouched, then completes via FALL). Pre-fix node:
8/28 FAIL (the 4 forward-not-taken cases + all 4 step checks).
Gates (flock, LTO=off, single-threaded): flat_ 9/9, tb_+flat_ 30/30,
tb_emit 2/2, full lib 1321 pass / 0 fail / 1 ign; test_tb_fetch PASS
17 (flat arm cycles exact incl. its ART stalls), test_tb_xlate PASS
240. Flat subset (TB=1 FLAT=1, §230 matrix_flat.mjs recipe): 8/8 PASS
(was 5/8) — blinky/f401 banner restored (translated 4,886,273 ≈ its
TB count; was 59.9M budget-exhaust with the banner dropped),
usb_cdc_test/f401 completes enumeration+echo (F2 = same root),
comprehensive_test/f429 reaches DONE with no DCMI garbage (F3 = same
root); no separate F2/F3 isolation needed. Builds: both wasm targets
(flock, LTO=off, wasm-opt -O4), 41 SVDs backup/restore byte-identical
(aggregate 355e0f13…), vendor ?v=269->270 by this lane; the concurrent
§233 lane then rebuilt the merged tree (its cpu pins are test-only) —
shipped bytes 4a51c4a6… both targets, vendor v270/__doomVer 256,
test_versions PASS re-verified post-merge in-lane (dump of shipped
bytes shows local.get 1 + eqz/if; TB-FLAT 28/28 and the flat subset
re-run 8/8 on the merged bytes). Residuals: §230 S2 (NUL digits at
1-inst steps) not re-probed — the budget mechanism it was attributed
to is now pinned; budget enforcement is per-block by design (resume
at the terminator, whose tick re-executes next submit — pc-exact,
instCount may include that terminator tick). Flat stays
opt-in-diagnostic. Nothing committed (ban).

## 234b. Duplicate §234 numbering note (append-order artifact)

The FEATURES #13 pace re-measure record above and the flat-module
fix record share the 234 slot by concurrent completion (both
re-read a §233 tail and appended in sequence; clerical only,
§165b/§220b precedent). Both records stand. Nothing committed (ban).

## 235. FE mirror refreshed to vendor v270 (2026-12-15)

FE tree (wt-stm32f4) only; engine untouched except this record + scratch
`.pw-scratch/femirror3/`; nothing committed either tree. test_versions
PASS guard at stage/copy/close (vendor v270 throughout, no concurrent
bump). Site-vs-pkg at v270: wasm + bg.d.ts identical (`4a51c4a6…` /
`0b90a76d…`), glue + main d.ts still differ by target (site web
`de3dca5d…`/`583c24d7…` vs pkg bundler `76039bb3…`/`7ddbf83a…`) —
site set copied per §216 ownerBuild law. Census before 13/18 MATCH ->
after **18/18 MATCH**: 5 FE files changed (wasm ×3 `4970baca…` ->
`4a51c4a652add808304baf1d9c77f05c38d70526f27cf846e6cf89908fa531d3`
incl. public/wasm; emulator.js ×2 `990457b6…` ->
`0c4ff6aaa3e809465f2d4d5f9df10d634b43eeed74bf5dead3c23255fe6de92e`);
glue/d.ts/bg.d.ts/package.json/stm32f4.js/loaders already matched.
SVDs 41/41 per FE vendor dir, 0 mismatched/extra/missing (no copy);
loose stm32f407.svd matches. Backup of the 5 overwritten FE files in
`.pw-scratch/femirror3/backup-before/` (manifest inside). Verification:
FE check:engine-bytes stm32f4-emu all 5 rows SAME (wasm-pair=SAME,
facades=SAME), overall exit 1 solely from pre-existing pico-emu
MIRROR DRIFT (c7a1d866 vs 7a439cfc, unchanged since §216); FE-bytes
smoke PASS (usb_cdc_test -> "USB init done" through FE L1
glue+wasm+emulator+SVD). Both mirror README md5 tables refreshed to
v270 (wasm `a148ef47af25f92a2d58d1208b966cac`, emulator
`0a342bc4015acdc834b117bb6c268cec`; glue/stm32f4/loaders unchanged).
Stale beyond lane scope (READMEs only per brief): FE docs/engine-bytes.md,
matrix.md, docs/speed-loop.md still carry v264 wasm/emulator md5s —
FE-lane follow-up. Full record .pw-scratch/femirror3/REPORT.md.
Nothing committed (ban).

## 236. FE stm32f4 test suite: surface clean, e2e env-blocked (2026-12-15)

FE-tree verification lane (no code changes/commits either tree; logs
.pw-scratch/fetests/REPORT.md). Unit: stm32f4 board-optin 4/4,
nrf24-air 2/2, runner-chip 2/2, registry-coverage 3/3 PASS; adjacent
protocol-compliance/autowiring/multi-board PASS. Full worker suite
136/145 (9 fails all pre-existing non-stm32f4 classes: pico drift,
esp32 conformance/hal-river, OneWire DHT22, GP15 injection, engine-
bytes pico-caused). check:engine-bytes post-§235: stm32f4-emu 5/5
SAME (exit 1 solely pico-emu drift, unchanged). E2E (nrf24 x2 + usb
control): all die at generic page-boot under storm load via bundled
headless_shell (same freeze class as engine §234; system-Chrome
workaround noted) — zero stm32f4 logic reached; backend :5001 +
gateway :5030 services down for backend-class specs. Prior in-app
PASSes (§186 nrf24, §216/§228 usb/eth) not re-proven here (env).
Nothing committed (ban).

## 237. Full acceptance battery (post-§233/§234 tree, v270): all gates PASS (2026-12-15)

Verification-only lane (no code changes, no rebuild; logs in
`.pw-scratch/battery3/1_versions.log`, `2_cargo.log`, `3_mock.log`,
`4_npm.log` + `4_npm.exit`, `5_matrix.log`/`5b_block_identity.log`/
`5c_matrix_recheck.log`/`5c_versions_recheck.log`, matrix extracts
`matrix_inner_*.txt`/`matrix_recheck_*.txt`), run on the v270 tree
(§234 flat CBZ/tb_exit fix + §233 rand071 test-only pins; cargo via
`--manifest-path stm32-periph-wasm/Cargo.toml` under flock
`.build.lock` — a first root-manifest attempt failed to parse and is
kept as `2_cargo_wrongdir_root.log`):

| Gate | Verdict | Evidence |
|---|---|---|
| 1. `test_versions` | PASS | `VERSIONS PASS (22 references, 11 groups, vendor v270, __doomVer 256)` (emulator.js v69) |
| 2. Cargo full lib, single-threaded (`flock`, LTO=off `--release --lib --test-threads=1`) | PASS | `1321 passed; 0 failed; 1 ignored` in 41.14s; `rcc::wb_layout_enr_cr_cfgr_csr ... ok` |
| 3. Mock consumer (standalone) | PASS | `MOCK-PERIPH PASS (394 checks)`, exit 0 |
| 4. `npm test` full chain (background shell) | PASS | exit 0 (`4_npm.exit`=0); all 101 `node site/` invocations completed (exit 0 on an `&&` chain proves every token; package.json count 101, +`test_tb_flat` vs §228's 100); `TB-FLAT PASS 28 checks` (log line 228); board matrix inside the chain `MATRIX pass=639 fail=0` |
| 5. Matrix census (`matrixall/verify.py`) + block identity | PASS | `data rows: 50 \| bad rows: 0`; **zero WARN and zero ✗ on all 44 chips** (44× WARN=0/X=0 lines); FEATURES chip-matrix inner block (57 lines) byte-identical to AGENTS block, sha256 `981c33e8…` both — identical to the §228 extract |

Gate-4 key tails: `TB-FLAT PASS 28 checks`, `WB0 FLASH PASS`,
`MDMA-MODES PASS (33 checks)`, `GPDMAEXEC TEST PASS`,
`M33FPU PASS`, `FPUG4L4 PASS`, final token
`FDCAN-H7-GUEST PASS` with both markers (`FDCAN PROG PASS` tc=1
id=0x321 data=PING + `FDCAN RXBUF PASS` ndata=0x20 drx=1).
FAIL-token census of the npm log: 7 `FAIL` lines, the identical
benign set to §228 — two guest counters `FAIL: 00000000`
(flash_test `PASS: 0000000B`, spi_flash `PASS: 00000009` — zero
failures counted), negated ok-lines (`DCRCFAIL`/`DTIMEOUT` not
pre-set), and `PASS no guest FAIL lines` — no real FAIL token.
Delta vs §228 (v269): vendor v269->v270, __doomVer 255->256,
emulator v68->v69; cargo 1317->1321 (+4, consistent with the §234
flat pins x2 + §233 rand071 pins x2 landed since; rcc wb_layout
green both batteries); mock 394 unchanged; board matrix 639/0
unchanged; npm tokens 100->101 (+`test_tb_flat`, no other token
change); matrix 50 rows/0 bad, zero WARN, block sha `981c33e8…`
unchanged. Run conditions: loadavg ~26 at start (storm class);
concurrent §235/§236 appends landed in AGENTS.md mid-battery, so
versions + matrix were re-run after the npm chain
(`5c_*_recheck.log`: still v270 PASS, 50/0, block identical) —
verdicts cover the current tail; FEATURES.md sha256 unchanged
throughout, `git status --porcelain` count 626 at start and end.
Nothing committed (ban).

## 238. Real-firmware master list created (docs/real-firmware-list.md) (2026-12-15)

List-custodian lane (docs-only, no model/code change, no rebuild;
scratch `.pw-scratch/fwhunt5list/`). Created `docs/real-firmware-list.md`
at vendor v270: **26 main rows** (one per project x board externally
produced firmware actually booted — PX4 FMUv2/FMUv5/FMUv6X, Betaflight
F722/H743/F405 unified, iNav MATEKF722/MATEKF405, Zephyr L496ZG/H743ZI
shells + F746ZG/F072RB cdc_acm, MicroPython PYBV11/PYBV10/NUCLEO_F746ZG,
CircuitPython 9.2.9/11.0.0, OpenMV4/4P/PT, OpenMV AE3 on its Alif
stand-in, Pybricks Prime Hub v4.1.3, TF-M+Zephyr NS on U585AI, Flipper
1.5.1 core1, ArduPilot fmuv3, Crazyflie 2.x cf2) + Appendix B (3
in-tree real-stack guests: FreeRTOS test app, LwIP 2.2.1 demo, DOOM
F407 port — explicitly not counted in the 26). Accepted-wall family
rows marked faithful-wall: PX4 x3 + ArduPilot (§70 cadence) and
Crazyflie (DMA/scheduler race, logs-only — no REPORT verdict survives,
flagged in-list). Every harness/asset path ls-verified at compile
time; ambiguous cells marked "see REPORT/test header" (Crazyflie
release, ArduPilot/OpenMV/TF-M exact versions, F746ZG SVD quirk).
Not-yet-tried section lists Klipper, Marlin, ODrive, RotorHazard,
PX4 FMUv6C and BF board presets with NO rows invented — hunt-5
sibling lanes hold assets (`~/fwhunt5_assets/{a,c,d,laneB}/`,
`.pw-scratch/fwhunt5d/*.json`); parent merges their slices. One
pointer bullet added to FEATURES.md Build and mirror section (matrix
block untouched). Nothing committed (ban).

## 239. Firmware hunt 5 lane A: PX4 FMUv6C banner, ArduPilot Pixhawk6X banner (H7 SPI IFCR defect fixed) (2026-12-15)

Slice `.pw-scratch/fwhunt5/a.md`; probes `.pw-scratch/fwhunt5a/`;
assets `~/fwhunt5_assets/a/`. Vendor v270 at start, v272 at close
(concurrent lane 270->271 mid-hunt; re-checked at bump).

(1) PX4 FMUv6C v1.18.0 (board_id 56, `px4_fmu-v6c_default.px4` ->
raw 1,920,208 B @0x08020000; FRAM FM25V02A SPI2/PD4, console
USART3, H743 own map + script.ld RAM law): banner + HW detect PASS
-- `[boot] Rev 0x0 : Ver 0x0 V6C000000`, Fault Log Armed @55M,
`HW arch: PX4_FMU_V6C`, Release 1.18.0 / NuttX 12.12.0 -- then
mount-failed + `formatting /dev/mmcsd0` @73M (812 B total). nsh NOT
reached: cad1M fault-free silent stall to 500M; cad50k/200k
deterministic loud halt @83M/99.4M at PC 0x24001204 (deadbeef
stack-fill; 1-inst trace shows normal SysTick/context-switch
execution, cadence change avoids it in-window); cad20k stalls
pre-banner. §70 cadence faithful-wall, same family as FMUv6X
(§231) -- documented verdict, no model defect proven.
(2) ArduPilot Copter V4.7.3 Pixhawk6X (official stable, commit
d9c5097c; apj board_id 53 @0x08020000, H743 own map, FRAM SPI5/PG7,
USB OTG2 console): pre-fix every cadence died at
`Unable to init RAMTRON storage / Unknown RAMTRON device` (AP_HAL
panic). Discrimination (JS DMA-hook wrap): DMA2S2/S5 staged and
drained correctly ([9f 00...] TX to SPI5 TXDR) but RX returned all
zeros and zero SPI tap events fired; CFG2 sampled at drain was
0x23000000 (MASTER=0), CR1 0x100. Root cause is a MODEL DEFECT:
`write_h7` IFCR arm cleared CFG2.MASTER + CR1.SPE on bit11 (SUSPC)
writes. ChibiOS spi_lld_start sequence is CFG2=(cfg2|MASTER|SSOE)
-> IFCR=0xFFFFFFFF -> CR1|=SPE: SPE survives via RMW, MASTER never
restored, so all H7 master TXDR writes took the slave-preload
branch. RM0433/SVD law: MODFC=bit9 (flag clear only), SUSPC=bit11
(SUSP clear only). Fix: bit9 clears modf_latched only, bit11
h7_susp only, MASTER/SPE clearing removed. Pin
`h7_ifcr_all_ones_after_cfg2_keeps_master_and_clocks` (fail-pre:
CFG2 readback 0x23000000 -> PASS post-fix incl. JEDEC clocking +
MODFC-only-clears-MODF). Post-fix guest: USB enum 1209:5740
Pixhawk6X + `Initialised Storage type=1` + `Init ArduCopter
V4.7.3` + Free RAM 900288 + EEPROM erase done (cad2000 @210M /
cad20000 @260M), then CrashCatcher lockup: CFSR 0x8200
PRECISERR|BFARVALID, BFAR=SP=0x23ffffa8 (below AXI base) --
thread-stack/context corruption escalating through dead-stack
HardFault entry. Cadence map: 200k/1M idle wedge pre-console,
500 blocked pre-FRAM, 1-inst steps avoid the fault in-window:
§121 ready-list race family (ardauhunt2 Verdict-2 precedent) --
documented, not speculatively fixed. fmuv3 stable asset downloaded
concurrently is byte-identical (apj + bin sha256) to the existing
~/arduhunt asset (pins its exact version V4.7.3 for the master
list); Pixhawk6X is the new row.
Gates: pin PASS; spi filter 74/74; full lib 1323/0/1
single-threaded under flock; node test_versions (v272) +
test_spi_flash + test_sdio_guest_roundtrip + test_usb +
test_blinky_f407g + test_qspi PASS; PX4 v6c re-run on v272
byte-identical markers/fault-PC to v270. Both wasm targets rebuilt
(flock, LTO=off, wasm-opt -O4), 41 SVDs byte-identical after
restore (355e0f13...), vendor v271->v272 re-checked at bump,
test_versions PASS @v272. Nothing committed (ban).

## 240. Firmware hunt 5 lane B: BF F411 CLI PASS, iNav MATEKF405 CLI PASS (classic I2C ACK buf-flag defect fixed), RotorHazard node serial PASS (2026-12-15)

Slice `.pw-scratch/fwhunt5/b.md`; probes `.pw-scratch/fwhunt5b/`
(probe_bf_f411_cli / probe_inav_f405_cli{,_peers,_peers2} /
probe_rotor + diag_* spin/breakpoint censuses); assets
`~/fwhunt5_assets/laneB/`. Vendor v270 at start; this lane
270->271 (re-checked at bump), concurrent lane A (§239) then
rebuilt the merged tree ->v272 — this fix is in the v272 bytes
(iNav banner reproduced on them; BF re-run on v272 identical).

(1) Betaflight 2026.12.2 unified STM32F411 (own stm32f411.svd
map, 512K/128K, no peers): enumeration (0483:5740) @20M inst ->
`# Betaflight / STM32F411 (F411) 2026.12.2 Dec 10 2026 /
19:57:40 (f2dcc029b) MSP API: 1.49` + `config reset: EMPTY`
@81M, fault-free. First BF CLI proof on the F411's own map.
(2) iNav 9.1.0 MATEKF405 (own stm32f405.svd map): bare run
enumerates but `#` never answers through 1.6B inst. MODEL
DEFECT FIXED: classic I2C posted TxE/RxNE only at the SR2-read
`activate_addr()` — the read that clears ADDR — while silicon
sets the buf flag with ADDR at ACK (shift register empty).
iNav's SPL-style combined `(SR1|SR2<<16)` event check (mask
0x70082, state5 at 0x8003c5a) was therefore unsatisfiable:
every transaction stalled at TxE-only, hit the 10000us timeout,
and mag/baro autodetect retried forever (single-step trace at
the HMC5883L read 0x8048c62: SB->ADDR->TxE, never BTF/RxNE).
The WB arm already posted at ACK (why the F746-stand-in F722
run passed). Fix posts TxE/RxNE (read: unless rx_pending
stretch) with ADDR in the classic ACK arm. Pin
`addr_and_buf_flags_coexist_at_ack_for_combined_event_check`
(fail-pre TxE=0 at ACK verified; i2c filter 41/41; node
test_component_i2cregfile + test_arduino_wire PASS; full lib
1323/0/1 merged at §239 close). Peer-fitting by census only:
MPU6500 SPI1/PC2 (150-try WHO loop 0x8045206) -> HMC5883L
regfile @0x1E + BMP280 @0x77 (200-try reg0x0A='H' loop
0x8048c30; flash descriptor id0x15 addr0x1E) -> MAX7456
SPI2/PB10 (dev858/descriptor id0x2b chain under the 0x804ee24
check) -> `# INAV/MATEKF405 9.1.0 Jul 8 2026 / 02:12:07
(15317503...` @770M inst, fault-free.
(3) RotorHazard v4.5.2 node fw 1.2.0 (in-tag
RH_S32_BPill_node_STM32F4.bin; releases carry no assets) on
the stm32f411 own map: fault-free boot (Arduino SysTick
millis loop; micros/delayMicroseconds RX5808 bit-bang;
analogRead RSSI PB1/PA0-6 — harness ADC peers at 4000),
binary Serial (USART1, 921600) answers READ_FW_VERSION
`1.2.0` + READ_FW_PROCTYPE `STM32F4` @43M inst.
Both wasm targets rebuilt by this lane (flock, LTO=off,
wasm-opt -O4), 41 SVDs byte-identical after restore
(355e0f13...), test_versions PASS @v271/@v272.
Nothing committed (ban).

## 241. FE canvas shells for 37 new boards (2026-12-15)

FE tree only (record .pw-scratch/feshells/REPORT.md); nothing committed
either tree. Census: existing boards' canvas shells (manifest/svg/ui)
live in the sibling @openhw/emulator package, so new shells register
FE-locally via the create-starter pattern (real manifests + generic
labelled UI; package types always win). Shells added for 37 boards
(f446re..f756zg list in report) with pins derived per board from
Arduino core 2.12.0 variant files (cited per board in shells.json);
n657x0 registry-only (no Arduino variant exists — no invented pins);
f469i/f769i shells without FQBN (no pnum); f405vg/f415og flagged
sibling FQBNs. Files: board-profiles.ts shell table, new
stm32BoardShells.jsx, emulatorLoader.js, component-registry pins,
hardwareUtils cascade, simulatorConstants FQBN/display, telemetry,
new durable test stm32f4-shells.test.mjs. Verified: vitest
shells+optin+runner-chip+registry+protocol 17/17 PASS (33 FQBN pnums
checked vs local boards.txt), representative f446re boot through FE
facade to "Arduino done", tsc clean, npm build exit 0. Discrepancies
flagged not changed: F746ZG/F756ZG Serial PD8/PD9 vs registry USART1;
U575ZI/L552ZE LED PC7 vs engine PA5. Limit: no browser e2e of placed
shell (headless-shell freeze class).

## 242. Klipper STEP=2000 identify wedge: SysTick LOAD=0 period-kill fixed (2026-12-15)

Lane-D flag resolved (scratch `.pw-scratch/klippace/REPORT.md` + probes
probe.mjs..probe4.mjs, trace*.log, raw_post.bin). Vendor v272 at start,
v273 at close (test_versions PASS @v273).
Discrimination: STEP=2000 wedges at chunk 3 (seq-reuse host law;
first off=80 response only after the 6M-inst resend) while STEP=100
completes. BP at the console_sendf drop site (0x08008360) + entry:
**zero drops in 30M inst** — task hypothesis (a) refuted: model TXE is
instantaneous (write_dr sets TXE|TC + repends per DR write; no byte-time
tick exists), TX drains ~1 B/IRQ-entry (~3.1k inst/chunk cycle) vs wire
law 250000 baud 8N1 = 40 us/B = 6720 cycles @168 MHz (brief's 4 us was
one bit time). RX bytes all land (rpos=10, handler sets
tasks_status=TS_REQUESTED=0 sampled) but guest never dispatches: PC
frozen at run_tasks' WFI site 0x08009712, sleep branch
fast-forwarding 120000 inst/slice. Root cause is a MODEL DEFECT in
SysTick, not USART: Klipper timer_set_diff programs
`LOAD=diff; VAL=0; LOAD=0`; silicon treats LOAD as reload-only (counter
continues from VAL to 0, fires, reloads 0 -> fires every cycle), but
the RVR-write arm set systick_period=None on LOAD=0 (CSR-enable arm
likewise left LOAD=0 unarmed), so SysTick could never fire again. The
guest WFI lost-wake window (RX IRQ between cpsie and wfi sets REQUESTED,
then WFI sleeps with nothing pending) is silicon-bounded by the next
SysTick fire (<=100 ms periodic); with SysTick dead it became permanent
and host resends desynced seq -> nak loop. STEP=100 delivery phase
never hits the window (104/104); STEP=2000 hits it at chunk 3-4.
Fix (systick.rs): RVR=0 while enabled arms period=Some(0) with the
stamp pushed val_live into the future (first fire at preserved-countdown
expiry, then every cycle; systick_next_delta follows for the JS WFI
fast-forward); CSR enable with LOAD=0 arms period 0. Pins fail-pre
verified (both red `period=None`): load_zero_continues_countdown_then_
fires_every_cycle + enable_with_load_zero_fires_every_cycle. Gates
(flock, LTO=off, single-threaded): systick 12/12; full lib 1325/0/1.
Both wasm targets rebuilt (wasm-opt -O4), 41 SVDs byte-identical after
restore, vendor 272->273, test_versions PASS; node test_blinky_f407g +
test_m33 PASS. Post-fix STEP=2000 completes end-to-end (104/104 chunks,
4127 B dict inflates, no fault) in reuse mode (24.4M inst) and incr
mode (357k inst, resend 30M).
Secondary wedge (probe-side, not model): with the lane-D parser the
exchange still wedges ~chunk 51. Guest dispatched off=2120, TX drained
(tpos 47->5), response byte-exact in the raw dump (raw_post.bin offset
2880) — the lane-D parser consumes a packet's trailer sync then
sync-hunts for a next sync Klipper packets don't have (trailer IS the
next sync); normally the ack absorbs the error, but a periodic 16 B
guest output packet intervening makes the parser eat the following
identify response -> seq desync. probe4.mjs (advance TO trailer sync,
parse len-5 acks, klippy ack-seq resync) completes at both STEPs; use
it for future Klipper probes. Residuals: VAL reads 0 during the LOAD=0
transient (pre-existing; Klipper uses CYCCNT); lost-wake delay remains
silicon-faithful (<=1 timer period); USART TX stays instantaneous by
design (never the constraint: 0 drops, host ack flow-control absorbs
the ~100x wire speed). Nothing committed (ban).

## 243. ADC injected/watchdog guest cell landed (2 model defects fixed); TIM combined-PWM census closed as store (2026-12-15)

Record .pw-scratch/adccell/REPORT.md (+ cargo_failpre/post{,2,3}.log,
build.log, probe_irq.mjs/probe_trace.mjs, rm0090_adc.html).

(1) ADC guest cell CLOSED. Guest-design census against RM0090 found
two model defects in the injected path (adc.rs):
- D1 JSQR field selection: conversions start at JSQ4-JL (JL=0 -> only
  JSQ4, JL=1 -> JSQ3/JSQ4, JL=2 -> JSQ2..4, JL=3 -> JSQ1..4 into
  JDR1..; §13.13.12 note) — the model always started at JSQ1, so
  HAL-style JL=0 guests (JSQ4-programmed) converted the wrong channel.
- D2 JOFR arithmetic: the offset is SUBTRACTED (§13.4/§13.13.6) and
  the result stored as signed-12 sign-extended (SEXT[15:12]
  right-aligned; bit15+[14:3] left-aligned) — the model added and
  clamped to 0..0xFFF. F4 has no saturation bit; 12-bit truncation
  per the D11..D0 figure law. New-layout OFR width/channel-select
  (OFFSET_CH/POS) stays the pre-existing 12-bit store (documented in
  code); AWD comparison still keys the raw sample (guest phases use
  JOFR=0 there, so gate proofs are offset-independent).
Pins: new injected_jsqr_jl_selects_fields_from_jsq4 +
injected_jofr_subtracts_and_sign_extends (fail-pre verified: JL=0
left=291 poison-CH8 vs want 500; JOFR left=3515 vs want 984);
legacy pins updated to silicon law (injected_group_runs_jsqr_
sequence now JSQ3/JSQ4 expect 0xFAAC; flags/watchdog pins JSQ4-
programmed) and mock t_gap9 in test_periph_mock_consumer.mjs
(same programming + 0xFAAC expectation). Gates (flock, LTO=off,
single-threaded): injected_ 8/8, full lib 1334/0/1.
Guest proof: firmware/adc_injected_test (adc_demo corpus pattern,
USART1, IRQ18 vector) + site/test_adc_injected.mjs PASS on
disco_f407vg and f429zi — REG500/EOC-clear, JL1 (JSQ3/JSQ4,
JOFR1=16 -> 984), JEOC/JSTRT drain discipline, JL0 JSQ4-only,
JL2 order (291/0xFBB8/1000), JOFR-neg SEXT (0xFE0C) + ALIGN
(0x3E80/0xE0C0), AWD regular/in-window/AWDSGL skip+hit, JAWDEN-only
hits injected, AWDEN-only ignores injected, JAWDEN-only ignores
regular, JAUTO, JEOC IRQ18. Harness law found: overrides must be
set after createEmulator (reset_globals clears them) and the IRQ
phase needs enable_irqs:true (emulator.js deliverIrqs gate; probe
showed ISER18=ISPR18=1 pending-but-undelivered without it — not a
model defect). Bundled via tools/make_firmware.mjs
(adc_injected_test + _f429; firmware.js regenerated, 589 entries);
npm test chain token appended (test_adc_injected after
test_fdcan_h7). FEATURES ADC text updated (sweep-pending ->
guest cell landed). Builds: both wasm targets (flock, LTO=off,
wasm-opt -O4 web), 41 SVDs cmp-identical after restore, vendor
v273->v274 re-checked at bump (9 refs), test_versions PASS @v274;
mock consumer 394 PASS, test_component_adc PASS on v274 bytes.

(2) TIM combined/asymmetric OCREF (#11 residual) CLOSED as a
documented store. Census: RM0090 OCxM is 3-bit (no Combined/
Asymmetric section; AN4013 §2.7/§2.8 "not available in the original
series") — the residual never applied to F4 silicon. The 4-bit
OCxM[3:0] forms (1100 Combined1=OR(pair OCxREFs), 1101 Combined2=
AND, 1110/1111 Asymmetric direction-mux, 1000/1001 retriggerable;
RM0432 §37.3.13/14, RM0410 §26.3.10/11) exist on newer families
whose SVDs carry OCxM_3 (in-tree census: f303/g071/g431/g474/g491/
h563/h573/h742/h743/h745/h750/l432/l476/l552/l562/n657/u575/u585/
wb05/wb09/wb55). Model: tim.rs oc_mode() reads 3 bits, CCMR stores
bit16/24 verbatim but ignored (1100/1101 decode force-inactive/
active at pads on 4-bit maps); DT shaping keys off oc_ref_level
edges and composes unchanged if combining lands. Zero demand:
no in-tree firmware use (grep .c/.cpp/.ino), Arduino-core 2.12.0
HardwareTimer exposes no combined/asymmetric mode; only the H7
HAL header defines the constants. Family-variant law (pairings,
OC5/6 forms, true center-aligned DIR vs advance()'s upcount
simplification for asymmetric) + zero demand = store close;
FEATURES #11 + docs/peripherals.md TIM row rewritten with
citations, reopen trigger recorded (guest programming OCxM[3]=1).
tim.rs comment left byte-identical (still accurate; no extra
rebuild churn).

Discrepancy (parent battery): board matrix on v274 bytes =
617 pass / 22 fail, failures confined to i2s_sai_test (f429/f469/
f413), spi_tft_test (11 boards), edge_test (8 boards) — no ADC
entry affected, standalone test_audio_play + test_spi_sd PASS.
Shared-tree hazard at build time: a concurrent SPI/DSI lane edited
spi.rs (17:19) + mod.rs (17:27) and an s6fix lane was editing
cpu/mod.rs+thumb.rs (17:46) during/after the v274 build window, so
v274 is a shared-tree snapshot; full-lib cargo on the settled tree
is 1334/0/1. Rebuild-from-settled-tree + matrix re-run belongs to
the parent battery (precedent passim). Nothing committed (ban).

## 244. SPI4/5/6 explicit slots (F405/F415) + F767 DSI/MDIOS skeletons + WB0 GPIO port-IRQ pend (2026-12-15)

Census .pw-scratch/spi456dsi/CENSUS.md. Three FEATURES gaps closed:

(1) F405/F415 SPI4/5/6: ST SVDs AND CMSIS F405/F415 headers omit
them (same reduced generation as UART7/8, §176). RM0090 Table 1 +
vector table: SPI4 0x40013400/84, SPI5 0x40015000/85, SPI6
0x40015400/86 (F429 CMSIS/SVD agree; F401 has SPI4-only silicon).
Guarded explicit slots mirror UART7/8 (F405/F415 device gate,
overlap-guarded), Spi instances carry set_irq(84/85/86) overriding
the F4 name map's Keil-derived trap seats (35/36/51). Load-bearing
find: F405/F415 SVD census tops at IRQ81 (FPU) so the §166
per-map NVIC count gated out 82-86 — UART7/8 pends were silently
gated too (PX4 polls TC, never showed). Census floor 87 for
STM32F405*/STM32F415* device names. Pins (fail-pre 4 reds):
f405_f415_map_claims_spi456_slots (slot+CR1+TXE pend at 84/85/86,
not trap seats), f405_spi5_regfile_transfer (MFRC peer exact
bytes), f401_map_does_not_claim_spi5_spi6 (negative).
variants5 f405vg pin updated: its "no SPI4 slot" expectation is
superseded by the RM0090 claim (documented in-pin).

(2) F767 DSIHOST+MDIOS: new dsi.rs claim-store skeletons
(DSI/DSIHOST @0x40016C00 IRQ98, MDIOS @0x40017800 IRQ109; F469
DSIHOST spelling + F769 same bases claim identically). Verbatim
word store, SVD resets seeded (DSI_VR@0x00 + DSI_WPCR4@0x424 =
0x3133302A, VR write-ignored; all else 0), NO datapath. Span arm
0x800 (SVD addressBlock; generic 0x400 cap would cut WPCR4) —
LTCD @0x40016800 ends exactly at the DSI base, pin asserts Ltdc
seat + SSCR store untouched. Pins f767_map_claims_dsi_mdios_
skeletons + dsi unit.

(3) WB0 GPIO port-IRQ (§219 residual): NO EXTI block and no
interrupt regs inside GPIO — RM0505 §8 puts the config in
SYSTEM_CTRL (SYSCFG) @0x40000000: IO_DTR@0x0C (edge/level),
IO_IBER@0x10 (single/both), IO_IEVR@0x14 (falling/rising),
IO_IER@0x18, IO_ISCR@0x1C (before-mask, rc_w1); PA=[15:0],
PB=[31:16], defined pins 0-3/8-11. system_ctrl.rs now live:
tick()+access scan (EXTI precedent) latches ISCR, pends
IRQ15/16 on (ISCR&IER) per half, defined-pin masked stores.
Documented simplification: MODER input-mode gate (§7.3.8) not
enforced. Pin wb0_gpio_port_irq_pends_through_system_ctrl
(PA rising->15 + rc_w1, PB falling->16, level mode; WB09+WB05).

Gates (flock, LTO=off, single-threaded): pins 5/5 + dsi unit;
area filters 156/156; full lib 1334/0/1. Both wasm targets
rebuilt (wasm-opt -O4), 41 SVDs backup/restore cmp-clean,
vendor bumped 275->276 RE-CHECKED at bump (concurrent lanes had
moved 272->275 during this lane; bytes 9eb4a45b… both targets =
merged tree at build), test_versions PASS @v276. Node:
test_blinky_f407g + test_spi_flash + test_wb0flash +
test_stm32f4_api + test_m33 PASS; standalone test_tft +
test_edge_cases PASS. Board matrix on v276 = 617/22, failure
set identical to §243's v274 parent battery (i2s_sai x3,
spi_tft x11, edge x8) — shared-tree/storm class owned by §243's
parent-battery rebuild lane; no failure touches this lane's
paths (spi_tft fails equally on untouched F401/F429 maps).
FEATURES prose updated (F405RG/F767ZI notes, WB0 residual);
matrix block untouched. Nothing committed (ban).

## 245. Classic SPI SR TXE/RXNE independence fixed (Flipper lane-D CC1101 stall root cause) (2026-12-15)

Slice `.pw-scratch/fwhunt5/d2.md`; probes `.pw-scratch/fwhunt5d2/`
(probe_cc1101 / probe_cc1101_fine / probe_cc1101_task / probe_dual);
assets `~/fwhunt5_assets/d/update151/` (official update bundle).
Vendor v272 at fix start; this lane rebuilt both targets (flock,
LTO=off, wasm-opt -O4, 41 SVDs backup/restore cmp-clean), vendor
v274->v275 re-checked at bump (bytes `9eb4a45b…` both targets =
merged tree; §244 lane then shipped the same bytes at v276).

Root cause (fine-census proven): the classic-layout SR read composed
TXE|RXNE from a per-read `ready_toggle` (both flags alternate
together). Flipper's `furi_hal_spi_bus_trx` reads SR exactly twice
per iteration (TXE test, then RXNE test) and writes DR only when the
TXE read passes — the paired reads phase-lock against the toggle,
so after the first byte the DR-write path is never taken again and
the guest spins at 0x800e9a8..0xe9ca forever (40k single-step census,
LR in cc1101_spi_trx, no fault; the lane-D "absent CC1101 peer"
stall was this, not the peer). The H7 arm already carried the fix
for the identical shape with the law spelled out ("the H7 HAL reads
SR twice per loop iteration… an alternating TXP is sampled clear
forever"); classic layout (F4/WB55) was left behind. Mini-guest
polls passed because inner poll loops re-read SR until parity hit.

Fix (spi.rs classic): SR composes TXE=1 always (TX buffer empty in
the instant-completion model; SR reset value included) and
RXNE=rx_pending (set on master DR-write completion, CRCNEXT word,
and slave preload; cleared on DR read when the unread backlog
drains, queue-aware). fire_interrupts classic gate now levels on
TXE / (RXNEIE && rx_pending) instead of ready_toggle. I2S SR arm
untouched (toggle value kept, audio path proven). Pin
`classic_sr_txe_rxne_independent_paired_reads` (fail-pre: idle SR
read 0x3 — RXNE spuriously set with no transfer; post-fix idle
0b10 stable + Flipper loop shape completes). Gates (flock,
single-threaded): pin PASS; spi:: 30/30; full lib 1332 pass /
2 fail — both concurrent-lane census subjects
(`f405_f415_map_claims_spi456_slots` solo-green flake class,
`f405vg_shares_f405_map` superseded by the §244 SPI4 explicit-slot
claim, pin updated there), zero in spi.rs. Node on v275 bytes:
Flipper boot to `Startup complete` (below).

Flipper CM4 with harness peers (BQ27220@0x55 stateful + BQ25896@0x6A
reused from flipperloop, WB RNG entropy, CC1101 SpiRegFile SPI1
size64 CS=PD0 status=0 — the %64 mapping lands CC1101's BURST-bit
status reads on regs 0x30+, GDO0=PA1 driven low then high on the
IOCFG0=0x6F write pair via gpio_set_input): `FuriHalSubGhz Init OK`
+ `Startup complete`, GuiSrv alive (canvas_clear redraw loop
census), exactly 1 ST756x frame flushed in 1.6B inst — present-path
stall census recorded in the slice (not CC1101, not scheduler
death; old flipperloop core1 run reached 18 frames pre-fix where
the HAL thread never finished, full-bin/different-cadence class).
Both-core: full bin is CM4-only (ELF flash ends 0xBC4D4, .free_flash
reserved); the CM0+ radio stack is the separate encrypted
`radio.bin` in the official update bundle (Radio address
0x080D7000 from update.fuf; entropy 8.0, zero vector-like words —
ST FUS-encrypted format, as are ALL CubeWB copro binaries incl.
FUS itself). Dual run (dualCore + radio.bin @0x080D7000): engine
creates CPU2, steps it, and it faults precisely into the shared
VTOR HardFault (parked at CM4 handler 0x08007e6d, EXC_RETURN
stacked); CM4 unaffected to Startup complete; no IPCC/HSEM traffic
(registers zero). Precise both-core blocker: no plain CPU2 image
exists to host-load and no WB55 boot-ROM FUS/decrypt model — image
format wall, not a CM4 model defect. Nothing committed (ban).

## 246. Firmware hunt 6 lane C2: Zephyr U585 shell PASS, iNav MATEKH743 CLI PASS, ODrive v3.6 PASS (parseElf LMA defect fixed) (2026-12-15)

Slice `.pw-scratch/fwhunt6/c.md`; probes `.pw-scratch/fwhunt6c/`
(probe_zephyr_u585 / probe_inav_h743_cli{,_peers} + spin/i2c diags /
probe_odrive + diag_odrive_spin); assets `~/fwhunt6_assets/c/`.
Vendor v272 at start, v279 at close (concurrent lanes; re-verified
PASS at close on current bytes). JS-only fix — no Rust touched, no
rebuild/?v= bump.

(1) Zephyr nucleo_u585ai shell PASS on own stm32u585 map. No
`nucleo_u585ai` board exists in Zephyr 4.3.0; used `nucleo_u575zi_q`
(same 2M/768K U5 silicon), plain NS build (no TF-M sysbuild — the
board DTS's own TZEN=0 partition law, linked at 0x08000000).
`uart:~$` + help + `Zephyr version 4.3.0` on USART1 @0x40013800,
fault-free, deterministic.
(2) iNav 9.1.0 MATEKH743 PASS on own stm32h743 map: enumeration
(0483:5740, OTG2) + `# INAV/MATEKH743 9.1.0 Jul 8 2026 / 02:10:56
(15317503)` CLI banner at ~1.83B inst, fault-free. Peer-fitting by
census (target.h): MPU6000 SPI1/PC15, ICM42688 SPI4/PC13 + MPU6500
SPI4/PE11 (dual gyro), MAX7456 SPI2/PB12, HMC5883L I2C1@0x1E,
BMP280 I2C2@0x77. Two long poles discriminated: (a) probe-side bug —
peerCfg returned `regfile` top-level instead of `ext_devices.regfile`,
so I2C peers silently never registered (all-STOP tap events, mag
200-try 'H' loop at 1.6B); fixed probe-side. (b) iNav's bounded
autodetect retries at the modelled 480 MHz clock (~1B inst/phase;
F405's 770M @168 MHz scales here). No model defect.
(3) ODrive fw-v0.5.6 (latest release; ELF-only v3.5/v3.6 F405 assets
— no S1/Pro H723 assets exist in that repo) `ODriveFirmware_v3.6-56V.elf`
PASS on own stm32f405 map: enumeration (1209:1232 "ODrive Robotics")
+ ASCII `i` → `Hardware version: 3.6-56V` / `Firmware version: 0.5.6`.
DEFECT FIXED (`site/loaders.js` parseElf): guest hung in
`system_init()` OTP hw-version gate — crt0 copies .data from flash
LMA 0x0804e188, but parseElf placed the RAM segment only at its VMA,
leaving LMA zeros (fake_otp zeroed post-boot, verified PRE/POST
readback). Fix: PT_LOAD segments also land at paddr in the flash
image when paddr is in flash (ELF load semantics). Pin
`site/test_elf_lma.mjs` (fail-pre LMA assert FAIL → PASS; wired into
package.json test + test:unit). Regression: test_edge_cases PASS,
test_stm32f4_api PASS, test_versions PASS @v279; Zephyr + ODrive
probes re-PASS on v279 bytes. Nothing committed (ban).

## 247. Flipper present-path census: healthy path, §70 kernel race (2026-12-15)

Probe-only lane (no fix, no Rust/JS touched; slice
.pw-scratch/fwhunt5/d3.md, scratch .pw-scratch/flipperpresent/).
Present path source-censused (flipper-src): GuiSrv thread flags ->
canvas_commit -> u8g2_SendBuffer -> furi_hal_spi_bus_tx (SPI2):
TXE-only poll + end_txrx drain, no DMA/IRQ/readback (ST756x
write-only) — §245 TXE=1-always immaterial, NOT a regression (old
18-frame run flushed via the same single-flag poll).
Actual stall: FreeRTOS event-list corruption under coarse cadence
(vListInsert scan frozen, PRIMASK=1, item pxNext self-loop =
double-insert) — §70 cadence family. Discrimination: step>=100
from boot corrupts 3/3; step(1) through the post-boot window
(400k inst) → clean, then any cadence flows (18 frames @step1000,
12 @200k, L1_Tv_128x47 animation = run28 marker). Master list
Flipper peer-fitted row updated. Nothing committed (ban).

## 248. S6 residue classes F/C/B/C9 discriminated: 2 ours defects fixed (default-map fetch MemManage + IACCVIOL latch; thread-mode EXC_RETURN), rest re-rooted (2026-12-15)

Full record `.pw-scratch/s6fix/REPORT.md` (+ fresh traces/, run240/
run1000 logs, diffs_after.txt). Scope: §227/§229 target classes only;
documented policy classes (A benign-0, E addr-0, D fetch-attribution,
G ram/frame) untouched.

(1) CLASS F FIXED (rand019/062 PASS): BX to wild odd targets in
default-XN space (0xEDF9808C/0xE8D76808) with MPU off took BusFault
IBUSERR (ours) vs MemManage IACCVIOL (rsemu). Law: default map is XN
for Peripheral 0x40000000-0x5FFFFFFF + >=0xA0000000 even MPU-off, and
the refusal is MemManage (DDI0553 MPUCheck/DefaultPermissions;
PM0214 Table 19 + §4.4.13; rsemu fetch/default_xn). Region-with-XN=0
permits (bus owns refusal); System space >=0xE0000000 never permitted.
Also: fetch IACCVIOL never writes MMFAR / sets MMARVALID (PM0214
§4.4.13 "has not written a fault address to the MMAR"; rsemu
far=None) — ours latched 0x81+MMFAR via raise_memmanage(exec).
Fix (cpu/mod.rs): exec latch = IACCVIOL only; new
fetch_denied_memmanage consulted at the loop-top unmapped-pc site
(TZ attribution INVEP/INVTRAN first, fetch_tz order) and the deferred
exec bus-fault channel. In-tree mpu_test XNEXEC expectation corrected
0x81+MMFAR=PC -> 0x01 + MMFAR=0x20002000 (fault #1's, untouched);
guest rebuilt via tools/build_family.mjs mpu_test (per-family
STACK_TOP/EXPECT_SP — a hand build without them puts SP 0x20020000
over the f401's 64K RAM and faults the matrix entry; caught + fixed
in-lane) + make_firmware rebundle (589 entries, shared-tree sweep
per §243 precedent). Pins fail-pre (ipsr 5 vs 4; latch 129 vs 1):
fetch_default_xn_space_memmanage_not_busfault_s6f1,
fetch_xn_region_iaccviol_leaves_mmfar_untouched_s6f1,
fetch_default_executable_wild_stays_busfault_s6f1 (control).

(2) CLASS C FIXED (seed2 rand927 routing): thread-mode BX to
0xFFFFFFxx routed to exception_return regardless of mode (INVPC /
frame-pop) vs rsemu Handler-mode-only recognition (bx_write_pc
in_handler gate; DDI0403 B1.5.8). Fix (thumb.rs branch_k): route
requires ipsr!=0; FNC_RETURN (thread-legitimate) unchanged first.
Pin thread_bx_to_exc_return_value_branches_not_returns_s6f1
(fail-pre ipsr 6 vs 4): thread BX odd 0xFFFFFFFD -> fetch fault at
target (MM per fix 1), thread BX even -> INVSTATE, no INVPC latch.
rand927 post-fix: routing split closed, residual r4-only diff =
documented E/class-9 addr-0 residue.

(3) RE-ROOTED, NO TOUCH: rand378/692 (STLB wild hole-store = class A
root, downstream UNALIGNED never reached by rsemu — UNALIGNED shape
itself pinned by curated a08); rand137 "MRS-sysm" dissolved (root =
STLB@0x110 hole store class A; MRS primask/MSR MSPLIM execute
identically, curated a09/a10 PASS); rand489 (LDR hole-load class A
root, BX-even downstream law-correct); rand451/111/531/649/588/853
(STR-to-flash-alias self-mod on rsemu's writable RamStore flash —
§233 rand071 harness mechanism; ours NOR-drop is silicon-true;
align-before-attribution order verified identical both sides);
rand398 (same self-mod root; SVC-return routing IDENTICAL both
sides HF, residue = class-9/11 dest-zero/frame).

Gates (flock, LTO=off, single-threaded): s6f1 4/4; precise_+tz_
41/41; mpu 13/13; full lib 1338/0/1 at lane measurement. S6 recount
(oracle rebuilt): window 226->228/240, full 974->976/1040, fixed set
exactly {rand019,rand062}, zero new diffs. Both wasm targets rebuilt
here (flock, wasm-opt -O4; this lane bumped vendor v276->v277
re-checked at bump; concurrent lanes' merged-tree rebuilds carried
the fixes to v280 by close — test_versions PASS @v280, matrix below
on those bytes), 41 SVDs backup/restore sha-identical. Node:
test_mpu PASS (XNEXEC PASS new guest+bytes), test_blinky_f407g PASS.
Board matrix (shared tree, storm): 617 pass / 22 fail = the §243/
§244 pre-existing set verbatim (i2s_sai x3, spi_tft x11, edge x8),
zero mpu_test failures, zero failures in this lane's paths.
Nothing committed (ban).

## 249. FE mirror refreshed to vendor v280 (2026-12-15)

FE tree (wt-stm32f4) only; engine untouched except this record + scratch
`.pw-scratch/femirror4/`; nothing committed either tree (parent squash
pending separately). Engine moved mid-lane: a concurrent lane rebuilt
`site/vendor` at 19:05 (site wasm `bca643ab…` -> `038374b1b4c7…`, glue
-> `bb30e30beff0…`; vendor literal stayed v280, pkg untouched at the
18:27 bytes — site set synced per §216 ownerBuild law). The app crashed
while this lane waited for build quiescence; on resume FE census showed
no torn copy (lane had copied nothing), builds were gone, and the 19:05
bytes validated coherent (`test_blinky_f407g` PASS engine-side) before
staging. Census before **4/18 MATCH** (pkgjson×2, stm32f4.js×2) ->
after **18/18 MATCH**: 14 FE files changed (wasm ×3 `4a51c4a6…` ->
`038374b1…`, glue ×3 `de3dca5d…` -> `bb30e30b…`, `.d.ts` ×2 -> `336e64e4…`,
bg `.d.ts` ×2 -> `d96c8134…`, emulator.js ×2 `0c4ff6aa…` -> `ada90cea…`,
loaders.js ×2 `2c4b7559…` -> `e32d4274…` — the §246 parseElf LMA fix,
first loaders change since the pin). Guards: test_versions PASS at
stage/copy/close (v280, __doomVer 256 throughout; copy assert
engine sha == staged sha). SVDs 41/41 per FE vendor dir, 0 mismatched/
extra/missing (no copy); loose stm32f407.svd matches. Backup of the 14
overwritten FE files in `.pw-scratch/femirror4/backup-before/`.
Verification: FE check:engine-bytes stm32f4-emu all 5 rows SAME
(glue `1c7eb799`, wasm `ad3aa715`, emulator `d295dc75`, stm32f4
`caaf405b`, loaders `06f67370`; wasm-pair=SAME; facades=SAME), overall
exit 1 solely from pre-existing pico-emu MIRROR DRIFT (`c7a1d866` vs
`7a439cfc`, unchanged since §216); FE-bytes smoke PASS (usb_cdc_test ->
"USB init done" through FE L1 glue+wasm+emulator+SVD). Both mirror
README md5 tables refreshed to v280 (glue `1c7eb799…`, wasm
`ad3aa715…`, emulator `d295dc75…`, loaders `06f67370…`; stm32f4
unchanged) + the three living-docs spots (docs/engine-bytes.md:133,
matrix.md:135+219, docs/speed-loop.md:136-137; old-hash grep CLEAN).
Disclosure: synced wasm mtime is the 19:05 wasm-pack write (the
concurrent wasm-opt lane died in the app crash before writing) — bytes
are coherent (blinky + FE smoke PASS) but unoptimized; a later
optimized rebuild needs a resync. Full record
.pw-scratch/femirror4/REPORT.md. Nothing committed (ban).
