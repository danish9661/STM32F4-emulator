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
|  | F407VG | F401CE | F411CE | F407VE | F413ZH | F405RG | F405VG | F415OG | F412CE | F417IG | F446RE | F429ZI | F469II | F746ZI | F767ZI | F756ZG | F765II | F769II | WB55RG | WB09KE | WB05KZ | G474RE | G491RE | G431KB | F207VE | L476RG | L432KC | F303RE | H743ZI | H742II | H750VB | F103CB | F042F6 | F072RB | F030R8 | G071RB | H745ZI | U585AI | U575ZI | H563ZI | H573 | L552ZE | L562 | N657X0 | F427ZG | F439ZI | F410RB | G030C8 | G070RB | L052 | U031 | C031 | F103C8 | L496|
| --- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---:| :---:| :---:| :---:| :---:|
| CPU | Cortex-M4 @168 MHz | Cortex-M4 @84 MHz | Cortex-M4 @100 MHz | Cortex-M4 @168 MHz | Cortex-M4F @100 MHz | Cortex-M4F @168 MHz | Cortex-M4F @168 MHz | Cortex-M4F @168 MHz | Cortex-M4F @100 MHz | Cortex-M4F @168 MHz | Cortex-M4F @180 MHz | Cortex-M4 @180 MHz | Cortex-M4F @180 MHz | Cortex-M7 @216 MHz | Cortex-M7 @216 MHz | Cortex-M7 @216 MHz | Cortex-M7 @216 MHz | Cortex-M7 @216 MHz | Cortex-M4F @64 MHz + Cortex-M0+ @32 MHz | Cortex-M0+ @64 MHz | Cortex-M0+ @64 MHz | Cortex-M4F @170 MHz | Cortex-M4F @170 MHz | Cortex-M4F @170 MHz | Cortex-M3 @120 MHz | Cortex-M4F @80 MHz | Cortex-M4F @80 MHz | Cortex-M4F @72 MHz | Cortex-M7 @480 MHz | Cortex-M7 @480 MHz | Cortex-M7 @480 MHz | Cortex-M3 @72 MHz | Cortex-M0 @48 MHz | Cortex-M0 @48 MHz | Cortex-M0 @48 MHz | Cortex-M0+ @64 MHz | Cortex-M7 @480 MHz + Cortex-M4 @240 MHz | Cortex-M33 @160 MHz (ARMv8-M + TrustZone) | Cortex-M33 @160 MHz (ARMv8-M + TrustZone) | Cortex-M33 @250 MHz (ARMv8-M + TrustZone) | Cortex-M33 @250 MHz (ARMv8-M + TrustZone) | Cortex-M33 @110 MHz (ARMv8-M + TrustZone) | Cortex-M33 @110 MHz (ARMv8-M + TrustZone) | Cortex-M55 @800 MHz (ARMv8.1-M + Helium + TrustZone) | Cortex-M4F @180 MHz | Cortex-M4F @180 MHz | Cortex-M4F @100 MHz | Cortex-M0+ @64 MHz | Cortex-M0+ @64 MHz | Cortex-M0+ @32 MHz | Cortex-M0+ @56 MHz | Cortex-M0+ @48 MHz | Cortex-M3 @72 MHz | Cortex-M4F @80 MHz|
| **Buses and networking** |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  | | | | | |
| GPIO · EXTI timers · watchdogs | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|
| I2C master | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|
| SPI master | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|
| SWPMI (single-wire protocol master) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅|
| USART/UART | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|
| CAN (bxCAN/FDCAN) | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅|
| Ethernet MAC | ✅ | N/A | N/A | ✅ | N/A | ✅ | ✅ | ✅ | N/A | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| USB OTG FS (device) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅|
| UCPD (USB-C PD controller) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| USB device, F1-style (CNTR/ISTR/PMA; WB55 + F103) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | N/A|
| SD card over SPI | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|
| SDIO/SDMMC host | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅|
| DCMI camera interface | ✅ | N/A | N/A | ✅ | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅|
| FSMC/FMC bus + framebuffer tap | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅|
| LTDC display (silicon) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| LTDC touch (FT5336 over I2C, board-level) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| I2S/SAI audio | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | ✅ | N/A | ✅ | N/A | ✅|
| **Timing and analog** |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  | | | | | |
| Timers / PWM (capture+compare) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|
| ADC (12-bit, DMA) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|
| DFSDM (sigma-delta ADC interface) | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅|
| DAC | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | ✅|
| VREFBUF (voltage reference buffer) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | N/A | N/A | ✅|
| **Compute, graphics and RTC** |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  | | | | | |
| FPU (single-precision VFPv4-SP) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ⚠️|
| DMA2D / Chrom-ART | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅|
| JPEG codec | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| QUADSPI | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅|
| RTC + backup domain (20× BKPR) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|
| **Security and integrity** |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  |  | | | | | |
| CRYP (AES/DES/TDES; WB55 = AES only) | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | N/A | ✅ | ✅ | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅|
| HASH (MD5/SHA1 + HMAC) | ✅ | N/A | N/A | ✅ | N/A | ✅ | ✅ | ✅ | N/A | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅|
| FIREWALL (partition/proxy) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | ✅|
| CRC | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|
| RNG | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | N/A | N/A | ✅|
| DMA (ADC/SPI/USART streams) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|
| DMAMUX (DMA request multiplexer) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | ✅ | N/A | N/A|
| Internal FLASH (program/erase, RDP/OPT) | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅|
| CEC | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A|
| SPDIFRX | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| LPTIM (low-power timer) | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | N/A | ✅ | ✅ | ✅ | N/A | N/A | ✅|
| COMP (analog comparator) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | ✅|
| OPAMP (operational amplifiers) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅|
| IPCC (inter-processor comms, WB55 dual-core) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| HSEM (hardware semaphore, WB55 dual-core) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| PKA (public-key accelerator, WB55) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | ✅ | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| CORDIC (trigonometric accelerator) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| FMAC (filter accelerator) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| HRTIM (high-resolution timer) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| MDMA/BDMA (H7 DMA engines) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A|
| LCD glass controller (WB55) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅|
| TSC touch-sense controller (WB55) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | ✅ | N/A | N/A | ✅|
| CRS clock-recovery (WB55) | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | N/A | ✅ | ✅ | ✅ | N/A | ✅ | ✅ | N/A | N/A | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | N/A | N/A | N/A | N/A | N/A | N/A | ✅ | N/A | N/A | N/A | ✅|
| Speed @1× throttle (realtime achieved) | 136.6 (0.81×) | 33.9 (0.40×) | 33.6 (0.34×) | 168.0 (1.00×) | 100.0 (1.00×) | 168.8 (1.00×) | 168.0 (1.00×) | 168.2 (1.00×) | 31.1 (0.31×) | 168.6 (1.00×) | 30.7 (0.17×) | 201.9 (1.12×) | 180.7 (1.00×) | 217.1 (1.01×) | 216.0 (1.00×) | 218.2 (1.01×) | 216.0 (1.00×) | 232.0 (1.07×) | 64.0 (1.00×) | 614.6 (9.60×) | 709.0 (11.08×) | 170.1 (1.00×) | 170.0 (1.00×) | 169.9 (1.00×) | 120.0 (1.00×) | 80.0 (1.00×) | 80.0 (1.00×) | 72.0 (1.00×) | 479.5 (1.00×) | 480.0 (1.00×) | 612.4 (1.28×) | 72.0 (1.00×) | 48.0 (1.00×) | 48.0 (1.00×) | 277.6 (5.78×) | 708.9 (11.08×) | 19.6 (0.04×) | 160.1 (1.00×) | 160.0 (1.00×) | 348.8 (1.40×) | 250.0 (1.00×) | 109.9 (1.00×) | 110.0 (1.00×) | 794.9 (0.99×) | 180.0 (1.00×) | 180.1 (1.00×) | 100.0 (1.00×) | 64.0 (1.00×) | 64.0 (1.00×) | 32.1 (1.00×) | 37.7 (0.67×) | 32.5 (0.68×) | 72.0 (1.00×) | 80.0 (1.00×) |
| Speed @2× throttle (realtime achieved) | 150.8 (0.45×) | 34.1 (0.20×) | 35.4 (0.18×) | 336.0 (1.00×) | 200.0 (1.00×) | 269.1 (0.80×) | 285.4 (0.85×) | 282.3 (0.84×) | 30.6 (0.15×) | 302.4 (0.90×) | 28.5 (0.08×) | 238.7 (0.66×) | 344.0 (0.96×) | 323.6 (0.75×) | 432.0 (1.00×) | 326.6 (0.76×) | 432.0 (1.00×) | 240.9 (0.56×) | 128.0 (1.00×) | 128.0 (1.00×) | 128.0 (1.00×) | 340.1 (1.00×) | 340.0 (1.00×) | 340.0 (1.00×) | 240.0 (1.00×) | 160.2 (1.00×) | 160.0 (1.00×) | 144.0 (1.00×) | 883.3 (0.92×) | 914.2 (0.95×) | 749.7 (0.78×) | 144.0 (1.00×) | 96.0 (1.00×) | 96.0 (1.00×) | 96.0 (1.00×) | 128.0 (1.00×) | 21.3 (0.02×) | 313.6 (0.98×) | 317.7 (0.99×) | 309.8 (0.62×) | 330.8 (0.66×) | 220.0 (1.00×) | 219.9 (1.00×) | 1066.0 (0.67×) | 360.1 (1.00×) | 360.1 (1.00×) | 199.9 (1.00×) | 128.1 (1.00×) | 128.1 (1.00×) | 42.1 (0.66×) | 22.6 (0.20×) | 28.5 (0.30×) | 144.0 (1.00×) | 160.1 (1.00×) |
| Speed uncapped (flat-out capability) | 235.6 (1.40×) | 26.9 (0.32×) | 29.8 (0.30×) | 2256.6 (13.43×) | 2683.4 (26.83×) | 224.3 (1.34×) | 212.2 (1.26×) | 256.6 (1.53×) | 24.7 (0.25×) | 219.1 (1.30×) | 33.9 (0.19×) | 311.5 (1.73×) | 292.3 (1.62×) | 244.1 (1.13×) | 2774.9 (12.85×) | 296.8 (1.37×) | 2462.5 (11.40×) | 287.4 (1.33×) | 921.0 (14.39×) | 603.7 (9.43×) | 751.0 (11.73×) | 939.6 (5.53×) | 810.6 (4.77×) | 2965.9 (17.45×) | 938.7 (7.82×) | 877.7 (10.97×) | 19620.8 (245.26×) | 1000.8 (13.90×) | 950.8 (1.98×) | 908.2 (1.89×) | 903.2 (1.88×) | 306.1 (4.25×) | 714.4 (14.88×) | 720.5 (15.01×) | 653.0 (13.60×) | 701.3 (10.96×) | 35.8 (0.07×) | 621.8 (3.89×) | 518.2 (3.24×) | 768.5 (3.07×) | 878.2 (3.51×) | 944.8 (8.59×) | 405.6 (3.69×) | 548.4 (0.69×) | 914.3 (5.08×) | 934.2 (5.19×) | 951.4 (9.51×) | 2773.3 (43.33×) | 3003.2 (46.92×) | 41.8 (1.31×) | 26.1 (0.47×) | 36.6 (0.76×) | 158.5 (2.20×) | 628.0 (7.85×) |
| Busy MIPS @1× (delivered, busy workload) | 165.2 (0.98×) | 56.2 (0.67×) | 72.7 (0.73×) | 64.7 (0.39×) | 59.5 (0.59×) | 165.3 (0.98×) | 159.0 (0.95×) | 137.9 (0.82×) | 74.0 (0.74×) | 167.9 (1.00×) | 73.3 (0.41×) | 180.8 (1.00×) | 180.6 (1.00×) | 212.2 (0.98×) | 216.1 (1.00×) | 207.8 (0.96×) | 216.0 (1.00×) | 214.4 (0.99×) | 64.0 (1.00×) | 60.3 (0.94×) | 61.2 (0.96×) | 170.0 (1.00×) | 170.1 (1.00×) | 170.0 (1.00×) | 120.0 (1.00×) | 80.0 (1.00×) | 80.0 (1.00×) | 72.0 (1.00×) | 480.0 (1.00×) | 481.4 (1.00×) | 479.0 (1.00×) | 72.0 (1.00×) | 48.0 (1.00×) | 48.0 (1.00×) | 48.0 (1.00×) | 64.0 (1.00×) | 45.3 (0.09×) | 160.1 (1.00×) | 160.0 (1.00×) | 250.0 (1.00×) | 250.1 (1.00×) | 110.0 (1.00×) | 110.0 (1.00×) | 802.5 (1.00×) | 180.0 (1.00×) | … | … | … | … | … | … | … | … | … |
| Busy MIPS uncapped (host peak) | 296.5 (1.76×) | 44.9 (0.53×) | 74.8 (0.75×) | 65.6 (0.39×) | 69.6 (0.70×) | 242.4 (1.44×) | 189.4 (1.13×) | 172.8 (1.03×) | 77.3 (0.77×) | 314.6 (1.87×) | 72.8 (0.40×) | 322.2 (1.79×) | 321.6 (1.79×) | 314.4 (1.46×) | 2762.8 (12.79×) | 317.4 (1.47×) | 2671.3 (12.37×) | 230.1 (1.07×) | 436.8 (6.83×) | 9622.6 (150.35×) | 2093.2 (32.71×) | 633.3 (3.73×) | 824.0 (4.85×) | 2744.8 (16.15×) | 957.5 (7.98×) | 920.0 (11.50×) | 21631.5 (270.39×) | 1012.4 (14.06×) | 933.2 (1.94×) | 829.4 (1.73×) | 817.2 (1.70×) | 310.8 (4.32×) | 2611.5 (54.41×) | 3039.1 (63.31×) | 3079.9 (64.16×) | 3055.6 (47.74×) | 46.0 (0.10×) | 1012.4 (6.33×) | 1000.8 (6.25×) | 897.0 (3.59×) | 884.8 (3.54×) | 964.2 (8.77×) | 964.7 (8.77×) | 1165.6 (1.46×) | 3004.2 (16.69×) | … | … | … | … | … | … | … | … | … |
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

## 250. Board-matrix 617/22 regression root-caused: §245 toggle removal vs toggle-written guests; guests fixed to silicon law, matrix 639/0 (2026-12-15)

Bisect lane (scratch `.pw-scratch/bisect617/`; tree committed by parent
mid-lane at a3c1e71, incl. the guest fixes below; this lane's remaining
uncommitted deltas: firmware.js rebundle + this record.
No Rust touched, no wasm rebuild).

Discrimination (entry-level, matrix harness filtered runs vs sources):
all 22 failures were exactly ONE check per guest, all SPI SR:
i2s_sai_test (f429/f469/f413) `FAIL SPI2_SR default (00000002 vs
00000003)`; spi_tft_test (ALLN x11) same; edge_test (AKEYS x8)
`FAIL SPI SR toggles`. Root cause: the §245 classic-SPI SR fix removed
the per-read `ready_toggle` compose (TXE|RXNE alternating together)
because it phase-locked Flipper's paired SR reads (TXE test then RXNE
test) forever. The three guests were written against the toggle hack —
their sources literally encode it (`SR toggles on each read; 2nd read
gives TXE`, edge_test `CHECK((SPI_SR&3)==0,"SPI SR toggles")` after a
!=0 read, SR-default expectations 0x3). Silicon law: STM32F429 SVD
SPI SR resetValue = 0x0002 (TXE=1, RXNE=0; TXE/RXNE independent flags,
RM0090) — the §245 model is silicon-true (pin
classic_sr_txe_rxne_independent_paired_reads green on current tree)
and the guest expectations were wrong. Standalone equivalents passed
because they never assert SR-default/toggle (test_tft /
test_audio_play / test_edge_cases shapes). A wasm hunk-revert
experiment on the classic SR compose was attempted twice; both died
in app/OOM crashes before writing bytes (tree verified byte-identical
after each: spi.rs/wasm/SVD hashes vs backup-start, VERSIONS PASS
v280) — causation stands on the exact guest expectation strings +
SVD reset + §245 pin; reverting would re-break Flipper/silicon.

Fix (guests only, engines untouched): spi_tft_test + i2s_sai_test SR
default 0x3->0x2 with SVD citations + toggle comments replaced by the
independence law; edge_test toggles pair replaced by
`(SR&2)!=0 "SPI SR TXE set"` + `(SR&1)==0 "SPI SR RXNE clear after DR
read"` (same check count). Rebuilt: family bins via
tools/build_family.mjs (spi_tft/i2s_sai all fams), edge_test Arduino
bins x8 (arduino-cli, core 2.12.0 FQBNs per boards.txt: Disco
DISCO_F407VG/F429ZI, GenF4 BLACKPILL_F401CC/F411CE + BLACK_F407VE/ZE,
Nucleo_64 F401RE/F411RE) + top-level edge_test.ino.* synced from the
f407vg build; site/firmware.js rebundled (589 entries, diff confined
to the 22 fixed guest entries). I2S-mode SR checks (I2S2ext/I2S3ext
0x3) untouched — separate model path, still passing.

Verdict: single entries i2s_sai_test/f429, spi_tft_test/f429,
edge_test/disco_f407vg each PASS under the matrix harness; full
matrix `MATRIX pass=639 fail=0` (exit 0, TB=0 harness default) —
the §228 bar restored. Regression class closed: any future guest
written against a model convenience hack must cite SVD/RM law.
Nothing committed by this lane (parent squash/commit handles).

## 251. Crazyflie cf2: classic-I2C TX BTF-lag + BUF-disable pend-drop fixed (hunt-6 E3) (2026-12-15)

Slice `.pw-scratch/fwhunt6/e3.md`; probes `.pw-scratch/cffit/`
(probe_cf2 fitted dynamic MPU peer + regtest/ident/rtcwrite
discriminators, run_* logs). Vendor v280 at resume → v281 at close.

Census (cf2.elf mpu6500SelfTest disasm): 200× ST-off/ST-on accel+gyro
averages either side of GYRO_CONFIG/ACCEL_CONFIG=0xE0 writes;
measured% = 100·(on−off−FT)/FT vs FT from ST codes via
mpu6500StTb[code−1] @0x0804625c; pass band −14..+14 (gyro X first).
Old static peer (ST codes 0 → FT 0) gave ±2147483647. Fitted probe
peer (regfile get/set per step; codes accel 16/17/18, gyro 5/6/7;
still-air off data 0,0,16384/0,0,0; swap to off+FT on ST bits) proved
peer regs correct at every read call (READHITS 800 ON reads
gx=0x0AA6/ax=0x0BE1) — yet no config write ever landed in the regfile
(20M-inst sampling, all-zero) while 9,204 DR stores tripped a watchpoint
and the SendData stream showed pointer bytes only, zero payload, zero
0xE0. Two model defects (i2c.rs):
- D1: dr_write posted TXE|BTF atomically; CF i2cdrv EV ISR tests BTF
  before TXE → completed transfers after the pointer byte, payload
  never sent (MPU config + EEPROM format writes all lost). Fix: TXE
  immediate, BTF lags one peripheral tick (tick() TX arm mirroring RX
  lag-BTF; SR1-read-edge variant tried first, livelocked guest —
  re-post/clear cycle kept BTF branch unreachable). Pins:
  tx_btf_lags_txe_so_btf_first_isr_sends_payload (fail-pre verified by
  both neutralizations), silicon_flag_seats updated to lag law.
- D2: payload DR write pend latched before handler's BUF-disable →
  spurious TXE re-entry sent buf[size] garbage into next reg
  (0xAC@0x1B, 0xE3@0x1C signatures; false peer swaps). Fix: CR2 BUF
  fall (bit10 1→0) with no EVT/ERR flag live clears EV pend (level-line
  semantics; silicon TXE re-asserts a byte-time later, post-disable).
  Pin buf_disable_drops_txe_only_ev_pend (fail-pre verified).
Gates (flock, single-threaded): i2c:: 29/29; full lib 1342/0/1. Both
wasm targets rebuilt (LTO=off, wasm-opt -O4), 41 SVDs byte-identical
(355e0f13…), vendor bumped v280->v281 re-checked at bump,
test_versions PASS; node blinky_f407g/rtc/component_i2cregfile/
arduino_wire/imu_peer PASS (imu_peer proves guest writes landing).
Post-fix measured: ±2147483647 → ≈−90% (delta ≈0.1·FT) — remaining
RX-side corruption censused, not peer fidelity: guest buf at
accumulation = [byte0 correct, other-txn byte ×5] (bp @0x801185a/
0x8011892); dma_periph_read wrap shows shifted-by-one and stuck-byte
deliveries — JS drain at step-end runs after guest EV-ISR CPU-path
completion/STOP, reads frozen/shifted DR, scatters into reused stack
buf (RX DMA-vs-CPU ownership = next lane). EP1 console dead post-fix
(USB link blocked, uDelay-flush census) — verdicts via
EvaluateSelfTest-entry breakpoints; entry hits prove systemTest→
storageTest→stabilizerTest→mpu6500SelfTest reached.
EEPROM: guest caps addr+len < 0x2000, 32B pages, 2-byte addressing —
8K peer correct; pre-fix FAIL = D1 on I2C1 (format writes lost);
post-fix writes land (same path), storageTest entered @26.9M, print
verdict pending console revival. Nothing committed (ban).

## 252. ArduPilot fine-cadence hunt: ADC-DR pacing gate extended to all families (fixed); MSP −8B/SysTick leak censused, model-suspect (2026-12-15)

Slice `.pw-scratch/fwhunt6/e.md`; probes `.pw-scratch/ardufine/`
(probe.mjs scaled-wait enum probe, probe_bp.mjs, probe_trace.mjs,
results/*). Vendor v276 at start → v280 (this lane) → v281 close;
tree committed by parent at a3c1e71 mid-lane incl. this fix (no
commit by this lane). Scaled-wait probe validated bit-exact at
cad20000 (fault @260,681,588 identical pre/post fix).

(1) FIXED: `system.rs::is_adc_dr` matched only F4 classic DR seats
(0x4001204C/214C/224C). On H7 the JS driver drains the staged ADC
DMA buffer every chunk un-paced → TCIF+IRQ per chunk → AnalogIn
ADC-callback starvation at fine cadence (Pixhawk6X cad100/cad10:
enum OK, 400M fault-free, 0 B EP1, callback-dominated PC census;
cad1: enum never progresses). Census of all 41 SVDs (base+DR,
derivedFrom resolved) → explicit seat list (classic +0x4C incl.
F1; new-layout +0x40: H7/N6/U5/H5/L5/F3/G4/L4/WB55/F0/G0). Pin
`adc_dr_pacing_gate_covers_all_family_dr_seats` fail-pre verified
(H7 0x40022040 latched TC immediately); `adc_dr_` 2/2 under flock.
Both targets rebuilt (LTO=off, wasm-opt -O4; web bca643ab…),
41 SVDs byte-identical (355e0f13…), vendor v279->v280,
test_versions PASS. Post-fix: cad100 starvation lifted (idle
census) reaching the lockup @29,772,807; cad10 400M fault-free,
no console; cad20000 fault inst-identical (gate not its mechanism).

(2) OPEN, model-suspect: MSP-underflow lockup (§239 signature:
SP≈0x23ffffa8, CFSR 0x8200, PC HardFault). SysTick-entry breakpoint
census: MSP = init top 0x24000600 for 122 hits, then −8 B EVERY
SysTick (monotonic to exhaustion). Guest epilogue/SVC stack ops are
balanced by disasm (push/pop {r4,lr} on MSP; crafted frame on PSP;
SVC psp+=0x68) — steady per-SysTick MSP loss is model
exception-return accounting, not a guest race (supersedes the §121
cadence-race framing for this half: onset is phase-dependent,
mechanism constant). fmuv3 shares it (cad20000 fault @228,981,081
on current build — §121 clean result gone; cad100 @18,790,073
host-phase-dependent, no-host clean 100M). No speculative cpu/
fix; pin lane sketched in slice §4 (epilogue sequence ×N + MSP
balance, incl. FPU-lazy leg). Console reached at NO cadence
(1/10/100/20000, either board). Nothing committed (ban).

## 253. CSELR documented store sharpened: RM0351 census closes the §83-era store (2026-12-15)

Docs-only close (no Rust touched, no rebuild/?v= bump; scratch
`.pw-scratch/cselr/`: rm0351.pdf/txt fetched, census_final.txt,
REPORT.md). Law fetched (RM0351 Rev 11 §11.3.2 + Tables 46/47,
§11.6.7): CSELR @0xA8 (not +0x40x), reset 0, C1S..C7S nibbles —
each CxS selects THAT channel's peripheral request source
(0..7; "-" = not routable to that channel at that selection);
MEM2MEM is the separate SW trigger and bypasses CxS (Figs 29/30);
same request on two channels simultaneously is RM-undefined
("unpredictable DMA hardware behavior"). L4 silicon has NO
DMAMUX block (41-SVD census: CSELR register only stm32l476/
l432 DMA1+derived DMA2, WB55 DMA2, L552/L562 DMA1 — the DMAMUX
C1CR fallback in the brief does not apply on L4). Model staging
(dma.rs f1_layout EN edge → do_xfer) has no per-peripheral
request lines — the same honest-scope contract as dmamux.rs
C1CR store-only routing.
Demand census: CSELR/DMA_REQUEST_/SetPeriphRequest hits = 0 in
in-tree firmware sources and Arduino core 2.12.0 cores/,
variants/STM32L4xx/, libraries/. The only writers are ST HAL
stm32l4xx_hal_dma.c (!DMAMUX1 branch: Init.Request → channel
nibble), LL_DMA_SetPeriphRequest, and Zephyr dma_stm32.c
(PeriphRequest = DTS dma_slot) — all write CxS paired correctly
with channel+CPAR+DIR by construction, so CPAR-table gating is
unobservable for every compliant guest; only a misprogrammed-
CxS guest (none in census) could observe it. True table gating
also violates the reset-byte-identical bar (reset CxS=0 selects
only the sel-0 peripheral per channel, e.g. DMA1 ch2 = ADC2, so
a bare-metal guest enabling a non-sel0 channel without a CSELR
write transfers today and would hang under gating) and needs
CPAR identification across shared RX/TX DR addresses (SPI DR,
USART RDR/TDR) plus TIM/QSPI CPAR forms and the separate L432
RM0394 table — partial gating would silently mis-gate compliant
guests. Verdict: sharpened documented store, not invented
semantics (the brief's request→channel reading is inverted vs
RM law). MEM2MEM-after-CSELR staging is silicon-true (SW-trigger
bypass) and pinned. Reopen trigger: a guest programming
mismatched CxS expecting no transfer, or a per-peripheral DMA
request-line model. Gates (flock, JOBS=1, RAM-gated):
`cselr` filter 3/3 PASS (f1_cselr_reset_store_readback_and_
staging, f1_dma2_cselr_store_readback,
l476_dma_slots_flip_and_cselr_roundtrip; first attempt hit a
concurrent lane's mid-edit compile break, clean on retry).
FEATURES L476 bullet + DMA section sharpened, matrix block
untouched. Nothing committed (ban).

## 254. §70 pend-quantization falsified; UART-RX DMA gate seat defect fixed (PX4 FMUv6C storm) (2026-12-15)

Slice `.pw-scratch/fwhunt6/e2fix.md`; probes `.pw-scratch/px4pend/`
(census3/4, discriminate{,2}, hybrid_gate{1,_coarse}). Tree committed
by parent at a3c1e71 incl. this fix; concurrent lane rebuilt+opt'd
+v281 bump on top. No commit by this lane; no sub-step-publication
change landed (hypothesis discriminated first, per brief).

Verdict: pend-quantization FALSIFIED. Pends survive BASEPRI masking
(selection returns None without clearing; census4: IRQ124 taken once
storm poked off — MASK 0x11a→0, CMD START clear). Mid-step SysTick
pend already at ≤16-inst boundaries in Cpu::run; step(1) hybrid
(per-instruction publication) stalls identically pre-fix. Preblank
early-tick flip = phantom-TC handler history from boot, not phase.

Real defect: JS wProcessDma UART-RX gate keyed only F4 DR seats
(base+4). Wb-layout RDR seats (base+0x24: H7/F7/WB/G4/L4/U5/H5/N6)
were ungated → CIRC RX DMA instant-completed every JS drain, CIRC
requeue re-staged, IRQ re-pended forever. FMUv6C instance DMA2S1
(USART3 RX CIRC, IPR57=0): census3 pre-fix IRQ57 take/return every
~134 insts (150/20k, IPSR=73 in 20000/20000 step1 samples), thread
starved at fine cadence; ICER57 poke → thread restored + IRQ124
taken; ISER57 → storm resumes (EN=0 poke contaminated, discarded).
Fix: Rust `uart_rx_available_at` (slot-typed seat: DR+4 F4 / RDR+0x24
wb) + wasm export + JS gate uses it (old-set fallback on old wasm);
threshold unchanged. Pin uart_rx_available_at_seats_by_layout
fail-pre verified. Both targets carry it (web + pkg 19:27; v281 opt
rebuild concurrent), 41 SVDs byte-identical (3fb821b2…), test_versions
PASS @v281.

A/B hybrid (200k→formatting→fine): pre-fix handler-loop stall @812B;
post-fix idle-loop park @812B (IPSR=0 ×20k, LISR=0, NDTR intact) —
storm eliminated, nsh still NOT reached. Coarse post-fix: fault=null
@300M (pre-fix loud halt @99.4M deadbeef §239), same park. Residual
second-layer wait: mkfatfs task never resumes after first SDMMC2
completion (STA DATAEND|DBCKEND, MASK=0 handled) — sem/post path
unidentified; PSP=0-under-SPSEL anomaly flagged (§252 family?).
Cadence-independent post-fix → not §70.

Gates (flock, JOBS=1, RAM-gated): cargo full 1342/0/1; npm chain
tokens 1-70 + 72-103 PASS (board matrix 639/0), token 71
test_pybricks_repl FAIL pre-existing at HEAD (bisected: identical
with gate hunk reverted; passed v269 §228 — another lane's
v270..v280 regression, F407/F4-seat shape where gate is unchanged);
S6 window 228/240 + full 976/1040, diff set byte-identical to §248;
pace spot: blinky PASS 1.92s @loadavg9.5, hybrid phase1 11.7s→8.3s.
FE resync to v281 = FE lane. Nothing committed (ban).

## 255. NRF24 air pipes 1-5 + CRC/rate/role gating landed (FEATURES #8 simplifications closed) (2026-12-15)

Census (spi_regfile.rs nrf_air_attempt pre-fix): pipe-0-only match
(RF_CH + RX_ADDR_P0 vs TX_ADDR at SETUP_AW), no EN_RXADDR, CRC-mode,
data-rate or PRIM_RX gates (CONFIG ignored on the air path); the
in-tree guest already programs proper roles (A CONFIG 0x0A PTX /
B 0x0B PRX, both EN_CRC 1-byte) and both native/FE seeds carry
matching RF_SETUP (0x0E), so silicon gates are compatible — native
helper `nrf_air_cfg` now writes those CONFIG roles explicitly.
Implemented in nrf_air_attempt:
- Pipes: EN_RXADDR-bit-gated match per pipe — P0 vs RX_ADDR_P0,
  P1 full compare vs RX_ADDR_P1, P2-5 = RX_ADDR_Pn LSB + P1
  prefix bytes 1.. (SETUP_AW width); RX_PW_Pn non-zero must equal
  payload length (0 = pre-existing variable-length compat);
  RX_P_NO derives from the delivering pipe (push_rx_payload arg).
- Address storage: new per-register arrays (P0/P1/TX 5B, P2-5
  LSBs) captured on SPI writes and seeded from the flat init
  image — the flat register file aliases P1 bytes over P0's tail,
  P2-5 LSBs over P1 byte1.., and TX_ADDR over RX_PW_P0.., so
  silicon-distinct registers cannot coexist in `regs` alone
  (found by the pipe2 pin: P2 LSB write clobbered the flat P1
  prefix). R_REGISTER reads starting at P0/P1/P2-5/TX_ADDR serve
  the arrays; host `spi_regfile_get` still reads the flat file.
- CRC: effective mode (EN_CRC off=0, CRCO=0 → 1-byte, CRCO=1 →
  2-byte) must match between peers; wire CRC bytes not computed.
- Rate: RF_SETUP DR_LOW/DR_HIGH pair must match (00=1M, 10=250k,
  01=2M).
- Roles: PRX-configured sender never attempts (no TX_DS/MAX_RT,
  head kept); PTX-configured peer yields no RX_DR. PWR_UP
  deliberately ungated (FE §62 seed 0x08 leaves it clear).
- ACK: EN_AA pipe0 (pre-existing) or the delivering pipe's bit.
Pins (fail-pre 7/7 verified, `.pw-scratch/nrfpipes/failpre.log`):
nrf24_air_pipe1_full_address_delivery_and_rx_p_no (incl. P0/P1
coexistence phase), _pipes2_to5_lsb_match_on_pipe1_prefix (+LSB
mismatch silence), _en_rxaddr_disabled_pipe_silence,
_crc_mode_mismatch_silence (CRCO + EN_CRC, both recover on align),
_data_rate_mismatch_silence (+1M matched), _role_gating_prx_no_tx_
and_ptx_no_rx, _rx_pw_mismatch_silence. Gates (flock
.pw-scratch/build.lock, JOBS=1, RAM-gated): nrf24_air_ 12/12,
spi_regfile filter 27/27; full lib 1350 pass / 1 fail / 1 ign —
the one fail is the concurrent USB host-DMA lane's
host_dma_out_reads_guest_ram_and_advances_hdma (usb.rs/system.rs
WIP at measurement, untouched here). Both wasm targets rebuilt
(LTO=off, wasm-opt -O4), 41 SVDs backup/restore cmp-identical,
vendor v281->v282 re-checked at bump (test_versions PASS @v282,
wasm 573d4bb5…); node test_nrf24_air PASS (19 guest markers,
roles already proper), test_blinky_f407g + test_spi_flash PASS.
FEATURES #8 residual rewritten (CE timing/PWR_UP/wire-CRC-bytes/
RX_PW=0 remain). Scratch .pw-scratch/nrfpipes/. Nothing committed (ban).

## 256. FE e2e bring-up: stm32f4 specs all PASS with services up (2026-12-15)

FE-infra lane (record .pw-scratch/fee2e/REPORT.md; no commits either
tree). Census correction: backend compile service is :5000 (.env
PORT=5000; 5001 is only the code default), gateway :5030 prebuilt
binary, host HTTP :8092 recreated in scratch, Mongo via podman.
Services do not survive reboot/OOM crashes despite setsid (died
twice this lane) — restart table in REPORT. Page-boot freeze (§236)
bypassed via system Chrome 154 scratch config (channel:chrome,
workers=1): console-error-check 12/12 under load ~32. Verdicts with
services up: stm32f4-nrf24 PASS; usb/usb-hid/usb-msc PASS x3;
eth-gateway F407+VE test PASS (DHCP SUCCESS x2; exit-1 = teardown
force-kill @load ~50), eth-gateway-429 PASS clean exit 0;
http-gateway PASS clean (NAT HTTP 200). Zero stm32f4-logic failures;
residual env classes: Vite HMR reloads from concurrent rebuilds
(scratch watch.ignored fix), cold-cache boot-wait flakes,
teardown hangs @load 50. Nothing committed (ban).

## 257. USB host guest-RAM DMA engine landed (GAHBCFG DMAEN; HDMA moves live) (2026-12-15)

Closes the FEATURES USB-section absent item "a guest-RAM DMA engine
(HDMA register stores only)". Census (usb.rs host slice pre-fix: FHMOD
window HCSIZ/HPRT0/HAINT + 12 channels HCCHAR/HCINTMSK/HCINT/HCTSIZ/
HDMA stores, harness whole-blob completions `usb_host_attach`/
`in_data`/`take_out`/`stall`, IN bytes via DFIFO window reads, OUT via
DFIFO-write staging; device internal-DMA accounting `usb_dma_progress`
is register-only by design and untouched) + SVD law (stm32f407.svd:
GAHBCFG DMAEN bit5, HBSTLEN[4:1]; DWC2 host DMA = GAHBCFG.DMAEN +
per-channel HDMA buffer pointer hardware-updated as transfers
progress — no HCCHAR DMAEN bit, no generic-DMA-peripheral requests).

Implemented (usb.rs + system.rs + cpu/mem.rs + cpu/mod.rs loop-top):
with GAHBCFG DMAEN set, host IN completions write the delivered bytes
directly to guest RAM at HDMA and OUT arms pre-stage XFRSIZ bytes from
guest RAM at HDMA; HDMA advances by moved bytes at completion/send
(silicon-updated register), XFRSIZ residue/PID toggle/XFRC+CHHLT and
CHENA drop identical to the FIFO path, DFIFO staging bypassed in DMA
mode. Moves ride staged `UsbHostDmaJob`s (system queue + pending
atomic, AE3-USB/CSI pattern) drained by the memory owner in
`service_sync_dma` (peripherals cannot read guest RAM; CPU1-only like
AE3; loop-top peek added). Drain matches the originating UsbFs by IRQ
line and forwards through UsbFsFrag cores; try_borrow guard requeues
instead of panicking under a held slot borrow. DMAEN=0 path
byte-identical (existing host pins green in the usb filter).
Documented stores: GTZC judging of host-DMA moves (HDMA has no
secure-attribution fields; AE3/CSI class), OUT staging is an
arm-time whole-blob snapshot, HNP/SRP + split/periodic scheduling
stay absent per scope.

Pins (fail-pre E0599 drain-API red, then red→green): 
`host_dma_in_writes_guest_ram_and_advances_hdma` (RAM sentinel →
delivered bytes land at HDMA, HDMA+4, residue 60, XFRC/CHHLT, DFIFO
empty) + `host_dma_out_reads_guest_ram_and_advances_hdma` (RAM bytes
drain to the harness, HDMA+8, residue 0). Gates (flock, LTO=off,
JOBS=1, single-threaded): usb filter 63/63; full lib 1352 pass /
1 fail — the one fail (`i2c_rx_dma_drains_in_step_at_request_time_
cfrxown`) is the concurrent Crazyflie I2C lane's mid-edit WIP
(i2c.rs/cpu/tests.rs changed during the run; solo re-run PASS,
untouched here). Both wasm targets rebuilt (flock, wasm-opt -O4),
41 SVDs backup/restore byte-identical (355e0f13…), vendor
v282->v283 re-checked at bump, test_versions PASS @v283; node
test_usb + test_blinky_f407g PASS on v283 bytes (eb17b9c9… both
targets). FEATURES USB-section residual rewritten. Scratch
.pw-scratch/usbhdma/. Nothing committed (ban).

## 258. peripherals.md docs-sync audit: stale claims fixed, 9 missing rows, mirrors synced (2026-12-15)

Docs-only lane (no Rust/builds; scratch `.pw-scratch/periphdocs/` incl.
REPORT.md + fix.py + before-copy; first wave carried by the a3c1e71
parent commit, §§251-257 wave is lane delta). Source
`docs/peripherals.md`; mirrors found by glob: `site/docs-src/peripherals.md`
(byte-identical copy per tools/sync-docs.mjs) and
`website/docs/peripherals.md` (frontmatter + body per
tools/sync-website-docs.mjs) — both re-synced after edits (site
sha-identical c03b6f62…; website regenerated by the script's own logic;
the script's stale "all 41 emulated peripherals" frontmatter description
fixed to 80 rows/86 files).
Summary was 71/71 Detailed → **80 rows / 86 model files, 78 Detailed,
2 Partial** (DSI claim-store skeleton §244, RIF enforcement store §170);
all Loc numbers recomputed to exact `wc -l`. Rows added: Alif AE3
stand-in group (7 files, MHU-gated), DSI, FLASH_CTRL (§167), FPB,
GPDMA (§§199/222), OCTOSPI, RAMCFG (§170), RIF (§170), SYSTEM_CTRL
(WB0 port-IRQ §244). Stale-claim fixes: ADC §§243/252 (JL/JOFR law,
DR pacing), CAN §§165/179/223 (CAN2SB/CAN3, freeze, FINIT), COMP
§§205/210, CRS §205 per-map IRQ, DMA §253 CSELR store, DMA2D §§208/212
per-map IRQ, EXTI §§197/204 + WB0 absence, FDCAN §§211/220 (programmed
MRAM + RxBuffer), FLASH→FLASH_CTRL cross-ref, FSMC §214 span law, GTZC
enforcement LIVE (§§171/178/180/181/182/198/223 — was "documented
store"), HRTIM §224 stores closed live (narrow BMCLK/OCHPEV/ADCUR
stores remain), I2C §251 BTF lag, MDMA §225 endian/strides live
(bursts pinned no-op), RTC §§197/205/207, SPDIFRX §196 per-map IRQ,
SPI §§239/244/245, SYSTICK §242 LOAD=0, USB §257 host DMA LIVE (was
listed absent), SpiRegFile §255 pipes/gating. Store census after fix:
14 hits, all true-still (BDMA routing, CAN FD timing, CSELR, DSI,
FLASH_CTRL LFSR, FIREWALL, LCD, RIF, TSC, TIM OCREF §243, UCPD, USB
GTZC-judging, VREFBUF + summary note) — enumerated in REPORT.md.
Gates: verify.py 50 rows / 0 bad unchanged; FEATURES==AGENTS matrix
block identical (FEATURES untouched by this lane); row recount
80 = 78+2 verified programmatically. Nothing committed by this lane
(ban stands; parent commit a3c1e71 already carried wave 1).

## 259. Third-seed S6 sweep (0x5EED0003): 961/1040, zero new classes, fixed classes hold (2026-12-15)

Verification-only lane (no model changes, no fix; scratch
`.pw-scratch/s6seed3/REPORT.md` + logs/traces for all 79 diffs).
Vendor v280 at first run → v285 at resume (test_versions PASS both);
harness rebuilt under flock JOBS=1/LTO=off both times. Seed passed
decimal `S6_SEED=1592590339` (main.rs:1088 parse::<u64>, echoes
seed=0x5eed0003). The v285-tree rerun is **byte-identical** to the
pre-crash v280-era logs (both corpora, diff empty) — §251–§257 lanes
touch no S6 path.

| corpus | seed1 §227→§248 | seed2 §229 | seed3 (0x5EED0003) |
|---|---|---|---|
| window 240 | 226→228 PASS | 230 | **231 PASS / 9 DIFF** |
| full 1040 | 974→976 PASS | 982 | **961 PASS / 79 DIFF** |
| curated | 40/40 | 40/40 | **40/40 both runs** |

Window-9: rand016/023/034/079/104/131/140/149/155. The 79-vs-58/64
spread is stream sampling (same-seed reruns deterministic), not a
regression.

Fixed-class recurrence (brief item b): old-seed rand019/062 single
repros **PASS** (§248 F-shape closed, no (0x100,0x1) CFSR pair this
seed); old-seed rand168 PASS, no (0x8100,0x0100) pair (§221 holds);
seed2 rand071 still DIFFs byte-identical (§233 self-mod harness
class, expected); seed3 positional rand019/062/071 PASS.

Census (trace-verified, §227 boundary rules): **A39** (benign-0 hole
vs BF 0x8200, incl. reconverged reg-carrying + rand923), **E19**
(addr-0/flash-alias + STR self-mod rand323/431/528/829/325/625/522),
**G12** (ram-only/frame + sfsr-only rand079), **C9 5** (rand155/376/
593/712/748), **D4** (rand251/347 BX-into-target, rand487/571
wild-slide), **F0 C0 B0, NEW 0** = 79. Window subset A4 E1 G3 C9 1.
Vs §229: A 22→39 (29 carry (…,0x8200) pairs vs seed2's 17 — stream
hits more wide hole loads), E 18→19, G 7→12, C9 2→5, D 7→4.

Closest-to-new, both re-rooted (traces in scratch): rand923 —
ours UNALIGNED-traps a wild-hole LDRD (CFSR 0x01000000, USG at the
insn) that rsemu retires benignly; A-family alignment-precedence
variant (§248 rand378/692 pattern, polarity inverted), flagged for
a future lane. rand571 — BX to 0x4a668246 in a [T] script-programmed
vector: ours benign-slides fetching zeros, rsemu MM IACCVIOL; an
F-lookalike but D-mechanism (script SAU state ≠ rand019/062's
MPU-off shape, which PASSes) — not an F recurrence. rand487 same
D slide with BF leg. No model changes attempted. Nothing committed.

## 260. test_pybricks_repl regression root-caused: classic SPI CR2 IE bit seats (§254 follow-up) (2026-12-15)

Bisect lane (scratch `.pw-scratch/pybisect/`; probes + census logs).
Failure shape pre-fix: `REPL FAIL phase=enum`, harness enum stuck at
cfgFull (devdesc/cfg9 TIMEOUT, cfgTotal never set), HCI ops frozen at
0xc03x1 (Reset only), SS stuck 1/1, fault=null. Instrumented probe
census (step-boundary PC histogram + regs): guest permanently inside
exception 51 (IPSR=51, LR=0xFFFFFFF9 at every census), PC spinning in
the SPI1 HAL handler (descriptor 0x200016f0 → handler 0x8048ea4,
R3=0x40013000=SPI1), SPI1 CR1=0x34c CR2=0x22
SR=0x3 frozen, NVIC ISPR1 bit3 (IRQ35) + ISPR2 bit3 (IRQ67) pending
behind it. Root cause is a MODEL DEFECT in `spi.rs` classic
`fire_interrupts`: TXEIE/RXNEIE were extracted from CR2 bits 1/0 —
the TXDMAEN/RXDMAEN DMA-request bits — instead of bits 7/6 (RM0090
SPI_CR2: bit0 RXDMAEN, bit1 TXDMAEN, bit5 ERRIE, bit6 RXNEIE, bit7
TXEIE). The Pybricks guest runs SPI1 with CR2=0x22 (TXDMAEN|ERRIE,
both IE bits clear) and SR TXE|RXNE level-set: silicon pends
nothing, the model pended IRQ35 permanently (TXE level), the HAL
handler (which itself gates on the true CR2 bits) returned without
draining, and the level re-pend starved the thread before USB
enumeration could progress — USB/HCI freezes were downstream of the
SPI1 livelock, not their own defects. Masking history: pre-§245 the
alternating ready_toggle gate let the thread progress between
spurious entries; §245's (correct) level gate made the wrong-bit
pend permanent. Ruled out by census (no revert builds spent):
§254 UART-RX gate (F4 DR seat; guest stalled in IRQ35, USART ISR=0),
§251 I2C BTF (I2C2 frozen downstream: thread never ran), §248
fetch-MM/EXC_RETURN (fault=null; IPSR=51 is valid guest handler
code, just re-entered forever),
§234 flat (test runs tb:false), §243 ADC JSQR (regular ladder path
unaffected; stall precedes board init completion in SPI1), §244
SPI456/DSI slots (F407 map sits 0x40013000 SPI1, seats correct —
ISPR shows 35, the classic seat), USB host-DMA lane (device path
untouched; enumerate resumes the moment IRQ35 stops pending).

Fix (`spi.rs` classic gate only): txeie=(cr2>>7)&1, rxneie=(cr2>>6)&1
with seat comment; ERRIE bit5 arm unchanged; H7 IER arm untouched
(its bits are correct). Pin
`classic_cr2_ie_bits_gate_irq_pend_not_dmaen_bits` (fail-pre verified:
panics on the CR2=0x22 no-pend assert; post-fix: 0x22/0x03 DMAEN-only
no pend, TXEIE pends at TXE level, RXNEIE gates on rx_pending,
ERRIE|OVR pends). Blast radius: the §244 pin
`f405_f415_map_claims_spi456_slots` programmed CR2 `1<<1` labeled
TXEIE — corrected to `1<<7` (silicon seat; same wrong-seat class
§243/§195). Gates (flock, LTO=off, JOBS=1, single-threaded):
spi filter 31/31; spi456 filter 5/5; full lib 1353 passed / 2 failed —
`mspleak_epilogue_svc_iterated_msp_psp_balance` solo-green after
(concurrent CPU lane full-order flake class) + the spi456 pin above
(fixed); zero spi-attributable reds remain. Node on v285 bytes:
`test_pybricks_repl` PASS exit 0 (USB enum done @1435 iters, HCI
full op set incl. 0x2017x2 encrypt, POKE, START_REPL status=0,
STDOUT `print(1+2)\r\n3\r\n>>> `), board matrix
`MATRIX pass=639 fail=0` exit 0, test_versions PASS @v285 (a
concurrent merged-tree rebuild has since moved both targets to
v286 `735f8d4f…`, tree incl. this fix; pybricks re-verified PASS
on those bytes in-lane). Both wasm
targets rebuilt (web via build:wasm incl. wasm-opt -O4, pkg via
build:wasm:node + wasm-opt -O4) — byte-identical
0b14ae01937959fa5179ef66c5679756215c64d9d954509238810455f4531957;
41 SVDs backup/restore cmp-identical (aggregate 355e0f13…);
vendor ?v=284->285 re-checked at bump (concurrent lane had moved
283->284 mid-lane). mod.rs pin-expectation edit is test-only (no
runtime byte change; ships in the next merged rebuild per §207
precedent). S6 not re-run: cpu/ untouched (spi.rs + test pin only);
§259's v285 rerun byte-identical stands. Tree ends with only this
fix (+ concurrent lanes' own deltas) applied; probe file removed.
Nothing committed (ban).

## 260. rand923 discriminated: flash-alias self-mod, not alignment precedence (2026-12-15)

Closes the §259 closest-to-new candidate. Verdict (c) harness/policy,
no model change. Scratch `.pw-scratch/rand923/REPORT.md`.
Two corrections to §259's framing: (1) `e8d0 6fef` at 0x102 is LDAEX
r6,[r0] (P0/W0 space, op3=1110, hw2 low=F; rsemu
`decode_32_dual_exclusive` AcqRel arm + ours thumb.rs:7923 arm agree),
not LDRD — addr is Rn=0x28b9c582 exactly (2 mod 4), no immediate.
(2) Rsemu never executes it: the preceding `600e` STR r6(=0),[r1=
0x08000100] zeroes flash bytes 0x100-103 in rsemu's writable RamStore
flash alias (s6oracle main.rs:279-285), replacing hw@0x102 e8d0 with
0000. Trace proof: rs steps 102->104 (+1cyc, MOVS) ->106 (+2cyc, STR
6fef) instead of one 32-bit step 102->106 (cf. its own e8d5 1faf step
108->10c in the same trace); probe A shows flash[102] e8d0->0000 after
the STR. Ours NOR-drops the flash store (mem.rs:2269-2292,
flash_is_programming gate; §233 law), fetches the intact LDAEX, and
traps UNALIGNED precisely (CFSR 0x01000000, USG) — which is rsemu's
own law for the shape: AcqRel exec check_alignment(addr,4,true)
before read_mem (rsemu exec.rs:5970, fn :2322, no mappedness
condition) = ours acqrel_align_fault before mem (thumb.rs:7936-37);
probe B (LDAEX alone at the wild Rn) traps identically in rsemu
(CFSR 0x01000000, USG at 0x2c0, first step); control
a08_acqrel_unaligned PASSes both-sides-trap. CCR.UNALIGN_TRP
(script Ors SHCSR only) is irrelevant — mandatory for AcqRel.
Reclassify seed3 rand923 A -> E (self-mod, §233 rand071 / §248
rand451 family); not §248 rand378/692 (their first divergence is the
hole store itself; here it is one insn earlier, at the flash store).
Old-seed positional rand923 PASS. Adjacent code-census residual
flagged, not exercised/fixed: genuine LoadStoreDual/LDREX-word arms
(thumb.rs:8054/7970) rely on mem unaligned_deny (mapped-only,
TRP/Device-gated, mem.rs:1869) where rsemu checks always=true before
read_mem (exec.rs:4328/4358) — future alignment lane with its own
fail-pre pin. No Rust touched (scratch probe only, removed from
s6oracle bin). Nothing committed (ban).

## 260b. Duplicate §260 numbering note (append-order artifact)

The pybricks CR2-IE record above and the rand923 record share the
260 slot by concurrent completion (both re-read a §259 tail and
appended in sequence; clerical only, §165b precedent). Both stand.
Nothing committed (ban).

## 261. Long-soak stability + memory audit (v285): §215 verdicts hold except one retention suspect (2026-12-15)

Verification-only lane (no model/JS changes; harnesses + logs in
`.pw-scratch/soak/`: soak_{eth,usb,audio,idle}.mjs, common.mjs,
probe_usbreset.mjs, {eth_5min,usb_3min,audio_3min,idle_2min}.log,
analysis.txt). test_versions PASS at start (vendor v285) and close
(v286 — concurrent rebuild landed mid-lane; every soak process loaded
wasmBytes into memory at start, so no mid-run byte swap). RAM
discipline: sequential only, free-available ≥4 GiB gate before each
soak (4244/5632/6769/6597 MB, zero waits), children verified gone
after each. Per-soak fresh node process; RSS = /proc VmRSS +
memoryUsage().rss, heap = heapUsed, logical wasm size = external.

| Soak | Duration | Work completed | RSS (VmRSS) trend | heapUsed / external slope (t≥30s) |
|---|---|---|---|---|
| eth_http f407vg (netsim) | 300 s | 5044 HTTP rounds, 5045 DHCP/TCP, 0 TCP-fail, 6.05B inst | plateau 206.5 MB t10–60, then host-pressure eviction collapse to 35–44 MB band t100–300 (gate avail lowest this run; heap/external flat throughout → eviction, not growth) | heap +0.04 MB/min, external +0.004 (flat 26.5) |
| usb_cdc echo (fresh emu/cycle*) | 180 s | 97 cycles, 194/194 echoes byte-exact (8/32/64B rotating), 0 fails | plateau 196.4 MB t10–160, one +5.9 MB step at t170 (external 26.5→38.1 in one sample, flat after — not per-cycle) | heap −0.25 (noise, 9.8–12.6), external step only |
| audio_play (speaker) | 180 s | 333,879,534 samples, 99.22% nonzero, 5149 TICKs | 221.4→222.8 MB over t≥10 (1.4 MB range), slope +0.05 MB/min | heap flat (8.0–8.9); external/arrayBuffers oscillate 31–60/7–36 MB (GC churn of takes, no trend) |
| idle blinky f407 | 120 s | 10,643 tick lines, 10,642 LED toggles, 25.6B inst | plateau 205.5–205.6 MB t≥10, slope +0.04 MB/min | heap flat; external flat 26.5 |

*USB discrimination first (probe_usbreset.mjs): the guest echoes
exactly twice per boot then spins, and `emu.resetCpu()` does NOT
re-run crt0 RAM init — `echo_round`/`configured` (.bss) survive
(cycle 1 prints "USB echo 3", cycle 2 "USB echo 4"; second-echo
timeouts pre-fix were this, not a stall). The soak therefore
recreates the emulator per cycle (repeated-boot pattern) with a
wait for the guest's post-rearm `USB echo N` marker between echoes.

Throughput: zero 10 s stall intervals in all four soaks; rates flat
within host noise (eth rounds/10s halves 146→179; usb cycles/10s
5.1→4.6; audio samples/10s −9% halves; idle ticks up).

Idle delta re-validation (§215 "+38 MB"): our baseline (imports +
assets loaded, pre-create) RSS 60.3–60.7 MB → after-create
+72.5…+80.4 MB RSS (external +20.3, heapUsed +2.8) — larger than
§215's plainer-node baseline by method, same order. The §215
running-flat verdict is CONFIRMED in stronger form: after a ≤10 s
arena warmup (+55–75 MB RSS high-water, heapUsed +1–2 MB), every
logical size is flat for the remaining minutes in all four soaks.

Queue verdicts (reachable counters): eth `emu.rxQueue` max 2
(cap 32, trimRxQueue) + `dmaPendingCount` 0 throughout; USB
`usb_in_status` idles 0 between cycles; audio speaker ring bounded
empirically — 300-step no-drain takes 491,322 samples @31 s vs
491,325 @146 s (64-chunk shift cap, emulator.js; wasm
AUDIO_CAPTURE_MAX 1<<20 u16, system.rs) while normal takes ≈7.7k.
Proxy limits (honest): no JS depth export exists for the wasm tap
VecDeques (I2C TX/RX, SPI events/MISO — only `drain_tap_queues()`
flush); those paths carry code caps (TAP_RX_QUEUE_CAP 64 KiB/queue)
but were empty-by-construction here (no I2C/SPI taps registered);
the speaker ring length itself is inferred from take lengths.

LEAK SUSPECT (named, NO fix in this lane): per-USART `tx_data:
Vec<u8>` (usart.rs field :57, push on every DR write :370,
`tx_len()` :386) is never drained except instance reinit — the
global UART_OUTPUT String IS take()-drained, but the per-instance
Vec retains every byte emitted that boot. Measured monotonic via
`uart_tx_len`: eth USART1 65,439 @10 s → 1,553,844 @300 s
(+311,807 B/min ≈ 308 B/round); idle +100,262 B/min unpaced
(194,747 B/2 min; at realtime pacing ≈85 B/s ≈ 5 KB/min ≈
7 MB/day/boot). This refines the §215 "no unbounded retention path
found" — all other queues drain/cap as claimed; this one grows
linearly in emitted bytes for the life of a boot. Nothing committed (ban).

## 262. Crazyflie RX DMA-vs-CPU ownership fixed: in-step I2C RX drain + JS gate + DMAEN arbitration (§251 follow-up) (2026-12-15)

Slice `.pw-scratch/fwhunt6/e3.md` + census `.pw-scratch/cfrxown/`
(probe_cf2 dmawrap/bpbuf/bpeval/bpentry runs, results/run1-5.log).
Vendor v282 at start → v287 at close (concurrent lanes 283-286
merged; test_versions PASS @v287, __doomVer 256, emulator.js v70).

Census (cf2.elf i2cdrv disasm + dmawrap logs): type-1 messages are
DMA reads — DMA_Init+DMA_Cmd(EN) stage the transfer pre-START
(i2cdrvMessageTransfer), EV-ISR ADDR arm then sets I2C_DMACmd +
DMA_Cmd-rewrite with BUF-IT left on (0x600). Silicon DMA consumes
each RXNE beat in hardware before the CPU ISR re-enters; the model
deferred the drain to the JS step-end (wProcessDma), so (a) JS
phantom-drained pre-START at the first step boundary, and (b) the
EV ISR's ReceiveData branches stole beats first — deliveries were
shifted-by-one / stuck-byte / cross-transaction (§251), scattered
into the reused stack buffer after STOP. Three model defects:
(1) classic CR2 store mask 0x07FF dropped DMAEN@11+LAST@12 (SVD
law stm32f407.svd; SPL I2C_DMACmd sets 0x800) — DMA ownership was
invisible to the model; (2) dr_read only pulled the next byte in
Active state, so beats read pre-SR2-activation (AddrSent — the
DMAEN-write moment in the EV ISR) re-served prefetched byte0
forever; (3) no readiness gate/arbitration for I2C RX DMA (UART
had one, §254).

Fix (i2c.rs + mod.rs + cpu/mem.rs + lib.rs + emulator.js):
CR2 mask 0x1FFF; dr_read pull/stretch extended to AddrSent-read;
RXNE/BTF CPU posting suppressed while DMAEN live (classic bit11 /
WB CR1 bit15; silicon arbitration — DMA beat clears RXNE before
ISR entry; clearing DMAEN restores posting, pinned); the memory
owner (`service_sync_dma`) now drains READY classic-DMA I2C RX
transfers in-step at the peripheral-store boundary that raises
the wire phase (slot-typed `i2c_rx_dma_ready_at`: DMAEN + master-
read AddrSent/Active + synchronous slave, tap-stretched excluded),
scattering request-time bytes before the guest can complete or
reuse the buffer; JS wProcessDma gains the mirror gate
(`i2c_rx_dma_ready_at` export: -1 not a DR seat / 0 hold staged /
1 ready) so pre-START transfers cannot phantom-drain, with the
JS drain kept as fallback for ready-but-undrained transfers.
SPI/UART/ADC/DCMI/SDIO peripheral reads untouched (JS-owned).

Pins (fail-pre verified twice: original red, then bit11-corrected
mask-neutralization 0/2 red → restored 2/2 green):
`rx_dmaen_stores_and_suppresses_cpu_rxne_posting` (i2c gap10) +
`i2c_rx_dma_drains_in_step_at_request_time_cfrxown` (cpu: F407
SVD map, DMA1S0 I2C1-DR read staged pre-DMAEN, lands A0..A5 at the
DMAEN write, immune to later DR reads/STOP). Gates (flock,
JOBS=1, single-threaded): rx_dma 2/2; i2c 45/45; dma 125/125;
full lib 1359 pass / 6 fail / 1 ign — all 6 concurrent-lane WIP
(aligndual_* x5 rand923 follow-up + mspleak3/4), zero in this
lane's paths. Both wasm targets rebuilt (flock, LTO=off,
wasm-opt -O4), 41 SVDs backup/restore cmp-identical, identical
sha 6f0b3e64... both targets, vendor ->v287 (re-checked at bump ×3
through concurrent 283-286 bumps), test_versions PASS; emulator
?v=69->v70. Node: test_blinky_f407g/test_dma/
test_component_i2cregfile/test_imu_peer PASS on v287 bytes.

Guest bar MET (probe_cf2 step100, fitted MPU peer): buffers
byte-exact ON (accel [0B E1 00 0C], gyro [0A A6 0A C1] = off+FT
per axis), READHITS 200/200 per phase no variance, all 6
EvaluateSelfTest measured = 0 (band ±14; was ≈-90%); storage
reformat now reaches [OK]. Remaining stabilizer [FAIL] precisely
censused, NOT model RX: stabilizerTest ANDs six sub-tests;
sensorsTest (driver vtable `sensorsMpu9250Lps25hTest`) returns 0
after the MPU self-test passes — it gates on AK8963
magnetometer presence (`isMagnetometerPresent`/`isInit`) then
`ak8963SelfTest` + `lps25hSelfTest`, both peers absent in the
probe (console AK8963/LPS25H [FAIL] at init). Other five
sub-tests return 1 (STABRET census). Next layer = probe-side
AK8963+LPS25H fitted peers. Nothing committed (ban).

## 263. §261 TX retention leak fixed: per-USART tx_data Vec -> counter (2026-12-15)

Census (grep Rust+JS+tests+mock): byte-content readers of the USART
tx_data Vec were ONLY two test asserts in usart.rs
(wb_tdr_write_sinks_byte, f4_layout_unchanged_when_flag_off); every
external consumer reads length only — uart_tx_len (mod.rs:581 ->
lib.rs wasm export) -> stm32f4.js uartTxLen facade -> components.js
Serial.txLen ("bytes the guest emitted") + mock t_usart_flow_err
CTSE delta checks (n0/n0+1) + api type check. The real byte sink is
the global UART_OUTPUT String (system.rs; pushed in write_dr,
take()-drained via lib.rs get_uart_output) — untouched. Reinit =
fresh Usart instance (from_svd) resets either shape; clone_memory is
FlatMemory-only and WB55 CPU1/CPU2 share the one Peripherals, so
dual-core semantics are identical under a counter. No Clone on Usart.

Fix (usart.rs): `tx_data: Vec<u8>` -> `tx_count: u64` (field :64,
saturating_add at write_dr :377 — placement after both the CTS-hold
and smartcard-NACK gates, so held/dropped bytes never count, parity
with the old push); tx_len() = try_from count (saturating at
usize::MAX). The two byte asserts now prove content via UART_OUTPUT
(ends_with) + count. Pin tx_count_exact_cts_hold_and_sc_drop_do_not_
count (:753; fail-pre E0609 red verified — field absent): SC NACK
loop 9 writes count 0, bulk 1000 exact, CTS-held uncounted then
counts once, UART_OUTPUT grew by exactly the counted 1001 bytes.
Scratch probes (.pw-scratch/txdrain/): probe_bulk.mjs — 4M direct DR
writes (periodic take-drain): tx_len delta == 4,000,000 exact, sink
drained == emitted, external delta −2.27 MB (one-sided <+2MiB assert;
pre-fix Vec alone would add >=4MiB); probe_guest.mjs — blinky guest,
sum(tx_len over 8 F407 USART bases) == total drained UART_OUTPUT at
every drain point (10,488 checks on v288 bytes, 0 mismatches; the
v287-bytes pre-rebuild run also PASSed at 12,051) — serial output
byte-identical. Gates (flock, LTO=off, JOBS=1): usart filter 17/17;
full lib 1359 pass / 1 fail / 1 ign — the 1 fail (mspleak3_tailchain
_and_mspleak4, cpu/tests.rs) proven pre-existing by attribution
(identical red with HEAD usart.rs restored; concurrent §252-lane
WIP, cpu/mod.rs+tests.rs uncommitted deltas). Both wasm targets
rebuilt (flock, wasm-opt -O4; web ca835b0a..., pkg 54b9755b...,
16B name-section delta), 41 SVDs backup/restore cmp-identical,
vendor v287->v288 (re-checked at bump, 9 refs in 4 files),
test_versions PASS @v288. Node on v288 bytes: probes A/B PASS,
test_blinky_f407g PASS, test_periph_mock_consumer PASS (394),
test_stm32f4_api PASS (190 ok, exit 0), test_n657_blinky PASS (pkg
target). FEATURES RAM prose updated in both spots (Speed/RAM +
limitation #7): the §261-censused path named, "no retention leak"
clauses replaced. Residual: none for TX retention — counter is
u64-saturating and monotonic per boot by design (the observable the
soak measured). Scratch .pw-scratch/txdrain/. Nothing committed (ban).

## 264. Dual/exclusive mandatory alignment landed (§260 rand923 residual) (2026-12-15)

Discrimination (rsemu probe 27 cells + ours diag 60 cells,
`.pw-scratch/aligndual/`): rsemu checks alignment always=true before
read_mem/write_mem for LoadStoreDual (exec.rs:4328, DDI 0403 A7.7.49)
and LoadStoreExclusive (:4358) — USG/UNALIGNED in every space
(mapped/hole/Device) at TRP 0/1, regs/Rd/store untouched; halfword
exclusives trap only when odd. Ours pre-fix relied on mem
unaligned_deny (mapped-only, TRP/Device-gated): TRP=0 RAM
split-completed, hole took BusFault, peripheral aperture completed
shifted, halfword exclusives split-completed at both TRPs.
Fix (thumb.rs +36 lines, mem.rs untouched): decoder checks reusing
acqrel_align_fault ahead of every access — LDRD/STRD addr%4 (after
the P=0,W=0 UNDEFINED guard), LDREX/STREX word addr%4 (STREX after
the TT dispatch, which accesses no memory), LDREXH/STREXH addr%2 on
the non-v8m path (v8m arms already checked). TB declines these
shapes (classify Stop), so the interpreter check is the whole path.
Pins aligndual_* x6 (cell tables: 4 insns x ram2/odd/hole/periph x
TRP0/1 + half odd + aligned controls incl. LDREXH@2mod4 completes):
fail-pre 5/6 red at first cell each (aligned control green), post-fix
6/6. Gates (flock, single-threaded): aligndual+precise_+acqrel+
ldrd_second+tt_ 15/15; full lib 1365/0/1; S6 a08 PASS, full 976/1040
diff set byte-identical to §248 (zero new diffs — no corpus vector
exercises the shape, §260). Both wasm targets rebuilt (LTO=off,
wasm-opt -O4), 41 SVDs backup/restore identical (4773ed74...),
vendor v288->v289 (re-checked at bump), test_versions PASS;
test_blinky_f407g PASS. Record .pw-scratch/aligndual/REPORT.md.
Nothing committed (ban).

## 265. MSP −8B/SysTick leak fixed: nested-return MSP bank publish (§252 closure) (2026-12-15)

Discrimination by iterated native repros (`.pw-scratch/mspleak/`,
clang-assembled guest clones in cpu/tests.rs): no-switch
epilogue→svc (basic/extended-lazy/extended-eager), context-switch
leg (basic + FPU vpush/vpop s16-s31), and tail-chain at the
crafted return (IRQ1 counter-proven engaged) are all MSP+PSP
balanced ×40–50. The **nested leg** leaks exactly −8/cycle:
IRQ1 preempts IRQ0's handler (frame on MSP, msp bank = inner
frame base) → F1 return writebacks msp past the inner frame
(top−8) → outer handler's pop{r4,pc} restores live r13 to top
(handler-mode SP moves never sync the bank — skipped by design
in the run loop) → FD return to the PSP thread never touches
the MSP bank → next PSP-thread entry reloads r13 from the stale
bank. Silicon's MSP register IS handler-mode SP, so it ends at
top. Census onset (SysTick hit 123) = first nested-preemption
interval; mechanism constant thereafter.
Fix (cpu/mod.rs exception_return): capture handler_sp = r13 at
the unstack base; PSP thread returns publish regs.msp =
handler_sp alongside regs.psp = sp (+9 lines; F9/F1 writebacks
unchanged; tail-chain entry untouched — the chained handler's
own thread return publishes).
Pins (fail-pre verified — nested-basic red pre-fix "MSP drift
iter 1 (delta 0xfffffff8)", all green post-fix):
mspleak_epilogue_svc_iterated_msp_psp_balance,
mspleak2_switch_leg_msp_psp_balance,
mspleak2f_switch_fpu_leg_msp_psp_balance,
mspleak3_tailchain_and_mspleak4_nested_balance (tail-basic/
extlazy + nested-basic/extlazy; PSP=0-under-SPSEL asserted
alongside MSP every iteration — PSP exact in all legs).
Gates (flock, JOBS=1, single-threaded): mspleak 4/4; precise_
3/3; tz_ 38/38; fpu_irq 1/1; svc_exit/tail_chain/crafted/
stkalign regression sets green; full lib 1365/0/1. S6 spot
(oracle rebuilt): rand019/062 PASS, a08/a15 PASS, rand111/398/
531 DIFF = §248 documented baselines, zero new diffs. Both
wasm targets rebuilt (LTO=off, wasm-opt -O4), 41 SVDs
backup/restore cmp-identical, vendor v289->v290 (re-checked at
bump), test_versions PASS; node test_mpu/test_fpu_irq/
test_blinky_f407g PASS on v290 bytes (web d944737a…, pkg
1a7a2953…).
Guest bars: Pixhawk6X cad100 fault=null @400M (was lockup
@29.77M; EP1 console still 0B — separate starvation census),
cad20000 fault=null @300M with binary telemetry (was Crash-
Catcher @260.68M). FMUv3 (hunt-7 probe): the 11.17M INVSTATE
latch is GONE (600M fault=null, cad2k+200k identical) but
banner is blocked by a next-layer early
irq_unexpectedisr.c:54 assert loop — bisect with the publish
disabled reproduces it byte-identically (2348 uart bytes, same
regs), so it is a post-v285 concurrent delta (§260/§262/§264
candidates), NOT this fix; PSP=0 at the PX4 latch is the
reset PSP bank under SPSEL=0 (CONTROL=4), no PSP-side loss in
any repro leg. Full record .pw-scratch/mspleak/REPORT.md.
Nothing committed (ban).

## 266. HRTIM §224 narrow stores closed: BMCLK 6-8 + OCHPEV live; ADCUR/ADROM sharpened stores (2026-12-15)

Law census (RM0440 Rev 9, .pw-scratch/hrtim2/; demand ZERO in-tree/
Arduino/Zephyr — HAL defines only; law-only per §173):
(1) BMCLK 6/7/8 + OCHPEV IMPLEMENTED. Table 225: 0110 tim16_oc1,
0111 tim17_oc1, 1000 tim17_trgo, 1001 Reserved; Table 226: OCHPEV
(BMTRGR.31) = tim7_trgo rising edge. tim.rs pub(crate) seams:
oc_ref_level_pub (OC1REF), trgo_signal_level (MMS 1/4-7 levels),
trgo_pulses counter (MMS 0/2, incremented in pulse_trgo; MMS=3
compare-pulse stays the pre-existing TRGO limit). Hrtim::gp_sample
per tick2 (try_borrow over TIM16/17/7 slots, adc_postscale pattern;
tick-batch granularity = cross-timer-capture class): burst_clock per
sampled edge on arms 6/7/8; OCHPEV joins the tick trigger set.
BMCLK=9 stays a store — Table 225 reserves it (no source exists).
Pins bmclk6_tim16_oc1_edges_clock_burst /
bmclk7_tim17_oc1_and_bmclk8_tim17_trgo_clock_burst (OC phase then
TRGO-pulse phase) / ochpev_tim7_trgo_rising_triggers_burst
(fail-pre by arm neutralization 3/3 red -> green).
(2) ADCUR documented-store-sharpened: §28.3.11 preload transfer needs
the model-wide preload/update engine (PER/CMP/DT/SET/RST/ADCxR
shadows + REPU/RSTU/MSTU/TxU/UPDGAT/BRSTDMA/RSYNCU/MUDIS conditions);
model has no preload anywhere (writes immediate = PREEN-off/reset
law), and an ADC-only shadow would mis-transfer UPDGAT≠0/cross-timer
guests. CR1/ADCUR bits store verbatim.
(3) ADROM documented-store-sharpened: inert unless UDM=1 (§28.3.6
up-down mode — direction, crest/valley roll-over, phase-inverted
crossbar — absent model-wide); CR2 stores verbatim.
Gates (flock, LTO=off, JOBS=1, single-threaded): hrtim+adc+tim
71/71 (hrtim 22 incl. 3 new). Both wasm targets rebuilt (wasm-opt
-O4; web 1a7a2953…, pkg 828a17c5…), 41 SVDs backup/restore
cmp-identical (355e0f13…), vendor ?v=290->291 (9 refs/4 files,
re-checked at bump — the concurrent §265 mspleak lane took §265/v290
mid-lane; this lane's §265 cites renumbered to §266), test_versions
PASS @v291; node test_blinky_f407g + test_hrtim_capture (13) PASS.
Docs: peripherals.md HRTIM (+TIM Loc) rows and both mirrors synced,
FEATURES G474/H743 prose updated; matrix untouched. Record
.pw-scratch/hrtim3/REPORT.md. Nothing committed (ban).

## 267. FMUv3 unexpectedisr bisect closed: SP[1:0] RAZ/WI missing (alignruling fix used) (2026-12-15)

Census (pre-fix bytes; scratch `.pw-scratch/fmuv3bisect/`, probes
census/census2/sptrace/spalign): first exception of the boot is
IPSR=3 HardFault at inst≈28.2k, stacked PC=0x08006eaa
(`ldrd r0,r1,[sp]`, nx_start registerdump return path), thread
SP=0x2000855a ≡2 (mod 4) — SP≡2 at every _start call boundary
(vector SP 0x20008572 verbatim; guest _start never aligns: f5256=
SCB/VTOR setup, f420c=clock init). UsageFault UNALIGNED escalates
(USGFAULTENA=0) to HardFault → common dispatch → no handler for
exc3 at that stage → irq_unexpectedisr.c:54 assert loop (Idle).
Verdict: §264's mandatory LDRD check is silicon-true (DDI0403E
A3.2.1 always-fault list) and stays; the defect it exposed is
missing SP[1:0] RAZ/WI — DDI0403E B1.5.5 reset pseudocode masks
SP &0xFFFFFFFC and B1.4.1 treats [1:0] RAZ/WI, so silicon boot
(bootloader MSR MSP verbatim) runs word-aligned stack traffic.
Fix used (parallel alignruling lane, not fought per brief):
regs.rs reset mask + mod.rs write_msp/write_psp masks, pin
`sp_low_bits_raz_wi_reset_msr_and_ldrd_stack` (exact FMUv3 shape);
alignruling postfix log: sp pin 1/1 + aligndual 6/6 + precise_ 3/3.
Candidates §260/§262/§263/§255/§257 exonerated by the frame (no
SPI/I2C/USART/USB path executes before 28k insts; first exception
in boot) — mechanism isolated by harness SP-align poke on §264
bytes reproducing the fixed boot exactly; no revert rebuilds spent.
Guest bar on fixed bytes (v292): hunt-7A probe cad200k 600M inst,
unexpectedisr count 0 (was wedge from byte 0), Pixhack/FMUv2
@11.2M, fault=null; test_versions PASS @v292, test_blinky_f407g
PASS. Corrects §265's "INVSTATE latch GONE": that measurement
wedged at 28k and never reached 11.2M — INVSTATE at pop{pc} after
svc (nsh_main, CFSR 0x20000, cadence-independent) persists behind
the assert loop (§252/§254 family, §265 residual census item);
banner still blocked on that next layer. master-list FMUv3 row
updated. Record .pw-scratch/fmuv3bisect/REPORT.md.
Nothing committed (ban).

## 268. H5 PWR reseat landed: Zephyr nucleo_h563zi shell PASS (hunt-8 A4) (2026-12-15)

Discrimination (probe spin census + disasm): Zephyr 4.3.0
nucleo_h563zi shell_module (west build `~/fwzeph/build_shell_h563zi`,
board identifier `nucleo_h563zi` — no `/stable/` qualifier; own
stm32h563 map, v8m+tz TZEN=0, USART3 console) spun permanently in
`stm32_clock_control_init` @0x0800634a polling PWR VOSSR bit3:
VOSCR@0x44020810 `|=0x30`, then `[0x44020814]<<28` sign poll — uart=0
through 150M inst (300 s timeout kill). Root cause is a MODEL
DEFECT: H563/H573 PWR @0x44020800 (PMCR@0x00 reset 0xC, PMSR@0x04,
VOSCR@0x10 VOS[5:4], VOSSR@0x14 reset 0x8 VOSRDY@3/ACTVOSRDY@13/
ACTVOS[15:14], BDCR/BDSR/DBPCR/UCPDR/SCCR/VMCR/USBSCR/VMSR/WUSCR/
WUSR/WUCR/IORETR/SECCFGR/PRIVCFGR) matched no layout flip (U5 keys
PWR_VOSR@0x0C, H7 keys CPUCR) — +0x10/+0x14 served the F4 canonical
hole (0) forever. §198 reseated H5 RCC but missed its PWR sibling.
Fix (`pwr.rs` h5_layout + `mod.rs` detector keyed PWR_VOSCR+PWR_VOSSR
— N6's packed VOSCR@0x20 has no VOSSR, excluded): PMCR masked store
seeded 0xC, PMSR STOPF@5/SBF@6 from the csr latch, VOSCR store with
settle re-arm, VOSSR composed (reset leaf 0x8 exact; post-write +
settle VOSRDY|ACTVOSRDY|ACTVOS=requested), BDCR BREN→BDSR BRRDY@16
settle compose, verbatim DBPCR/UCPDR/SCCR/VMCR/USBSCR/WUCR/IORETR/
SECCFGR/PRIVCFGR stores, VMSR composed (PVDO@22 F4 law, AVDO@19,
USB33RDY@24, VDDIO2RDY@20=1), WUSCR CWUF1 w1c, WUSR WUF1@0.
Pin (fail-pre verified, PMCR left=0 vs want 12):
`h5_pwr_voscr_vossr_through_map` (mod.rs h5pwr_tests; H563+H573 own
maps incl. BREN/BRRDY + F407 neighbour-negative). Gates (flock,
LTO=off, JOBS=1, single-threaded): pin PASS; pwr filter 16/16;
full lib 1370 pass / 1 fail / 1 ign — the fail
(itcm_flash_alias_mirrors_main_flash_on_f7, cpu/mem) is solo-green
(full-order flake class), zero in pwr paths. Both wasm targets
rebuilt (wasm-opt -O4; identical sha 9540da1f… both), 41 SVDs
backup/restore cmp-identical (0 mismatches), vendor ?v=291->292
re-checked at bump (concurrent §266 lane took 290->291;
§267 verified on these v292 bytes), test_versions PASS @v292;
node test_blinky_f407g PASS.
Guest bars on v292 bytes: Zephyr H563 shell PASS (uart:~$ + help +
Zephyr version 4.3.0, fault-free @201 steps); MicroPython
NUCLEO_F767ZI v1.29.0 PASS on own stm32f767 map (banner
NUCLEO-F767ZI with STM32F767, print(40+2)=42 over USART3, USB core
never enabled); PX4 FMUv6C v1.18.0 (newest stable — no v1.19 tag
exists) banner PASS, then fault-free mkfatfs stall at every
cadence (200k/50k/1M), nsh not reached (§70 family; §239's cadence
halts gone on this tree). Slice .pw-scratch/fwhunt8/a.md.
Nothing committed (ban).

## 269. §264-vs-cf2 ruling: mandatory dual alignment stands; reset SP[1:0] mask was the defect (2026-12-15)

Ruling lane for the E4 cf2 blocker (scratch
`.pw-scratch/alignruling/`, DDI0403Ee.pdf fetched). Law: DDI 0403E.e
A3.2.1 always-fault list includes "Non word-aligned LDRD ... STRD"
(+ LDREX/STREX word, LDREXH/STREXH halfword); B2.3.4 MemA_with_priv
faults UNALIGNED with no UNALIGN_TRP consultation; A7.7.50/166 use
MemA[*,4]. Only LDR/STR/LDRH/STRH/TBH are TRP-gated. §264 is
silicon-true, unchanged.
Asset: cf2 vector SP=_estack=0x2001ffff is production law, not a
hunt quirk — official Bitcraze DEF_CLOAD.ld sets
`_estack = 0x2001FFFF` verbatim, and the official STM bootloader
`__set_MSP(firmware word0)` verbatim into app Reset_Handler (no
align anywhere in cf2 Reset/SystemInit beyond `sub sp,#8`).
Paradox resolution: B1.5.5 reset pseudocode masks
`SP_main = MemA[vectortable,4] AND 0xFFFFFFFC`, and B1.4.1/A5.1.3
make SP[1:0] RAZ/WI on ARMv7-M implementations — silicon (F405,
both boot paths) runs cf2 at SP=0x2001fffc, so the mandatory STRD
trap never fires. Ours stored the vector SP verbatim (≡3 mod 4
for the whole boot), manufacturing the fault.
Fix (converges with the concurrent PX4 lane's pin of the same
shape, FMUv3 SP≡2 census): regs.rs Regs::new masks `sp & !3`
(covers Cpu::new/reset/cpu2 + JS ctor/fullReset); mod.rs
write_msp/write_psp mask (MSR sysm 8/9 choke; _NS aliases already
did; rsemu exec.rs:5261-62 + reset_sequence parity). Pin
`sp_low_bits_raz_wi_reset_msr_and_ldrd_stack` fail-pre verified
(left 0x20001002 vs want 0x20001000), post-fix green; aligndual
6/6 + precise_ 3/3 unchanged (they seed base regs, not SP).
Gates (flock, JOBS=1, single-threaded): full lib 1370/1/1 — sole
fail itcm_flash_alias (cpu/mem, untouched path) solo-green =
full-order flake class. S6 spot (oracle rebuilt): a08 PASS,
window240 228/240 diff-set byte-identical to §248. Both wasm
targets rebuilt (LTO=off, wasm-opt -O4; identical sha db1883e2…),
41 SVDs backup/restore identical (355e0f13…), vendor v293
(concurrent §267/§268 bump from this tree; VERSIONS PASS
re-checked), test_blinky_f407g PASS.
cf2 verdict (fitted probe, v293): past strcmp — MPU9250/AK8963/
LPS25H connection [OK], AK8963 self-test [OK], "SYS: Self test
passed!", faulted=false @200M inst (STAB calibration wait).
Residuals: MOV/ADD-to-SP odd sources unmasked (rsemu-identical,
ARM-unpredictable software side); LDM/STM decoder has no MemA
check (unreachable while the SP[1:0]=0 invariant holds — future
lane if a guest ever seeds odd SP). Full record
`.pw-scratch/alignruling/REPORT.md`. Nothing committed (ban).

## 270. FE placed-shell browser e2e PASS x3 + low-power cells PASS; backend registry gap flagged (2026-12-15)

FE lane (report .pw-scratch/feshellrun/REPORT.md; no commits either
tree; services :5000/:5030/:8092/:5199 already up, left running; one
Chrome at a time, RAM gate held). New spec
tests/e2e/stm32f4-shells-placed.spec.js (system-Chrome scratch
config): F767ZI shell renders (DOM STM32F767ZI/LED PB0/Serial
PD8/PD9) + FIXEDBIN Arduino boot to banner/LEDx3/`Arduino done`;
F411CE package shell renders + backend-compiled blinky (46 ON/45 OFF,
pinToggles 88); U585AI shell renders + FIXEDBIN m33_blinky boot (57
ticks). Pageerrors [] everywhere. Low-power bonus: deep_sleep_demo
-> WOKE FROM STOP and standby_demo -> WOKE FROM STANDBY through the
FE runner (first-run assert miss = tick-flood window artifact,
fixed in-spec by poll-sighting stash). ONE integration defect:
backend compile rejects NUCLEO_F767ZI + GENERIC_U585AIIXQ (400
Unsupported board FQBN; BLACKPILL_F411CE compiles) — backend
boardRegistry.js stm32f4 matchers lack nucleo_144/f767/genu5/u585
entries (outside lane edit boundary; shells+runner boot fine via
FIXEDBIN). Fix lane spawned. Nothing committed (ban).

## 271. BF STM32F745 CLI PASS + Zephyr WB55 shell PASS: F7 ITCM-flash alias + WB55 CRRCR census (hunt-8 B4) (2026-12-15)

Slice `.pw-scratch/fwhunt8/b.md`; probes `.pw-scratch/fwhunt8b/`
(probe_bf_f745_cli + spin/systick diags, probe_zephyr_wb55); assets
`~/fwhunt8_assets/b/`. Census first: BF 2026.12.2 (45 assets) DOES
carry STM32F745 unified (no F746, no F7ALL asset — 404 verified);
F745 picked as the most valuable unproven F7 target (F722/H743/F405/
F411 unified already proven).

(1) BF F745: two walls discriminated. (a) MODEL DEFECT: BF F74x/F765
linker scripts link .text at the ITCM flash alias ORIGIN 0x00200000
("Alternate access to the same flash storage as AXIM flash";
vector reset 0x002927e1, VTOR=0x00200000) — the model mapped flash
only at 0x08000000 (+boot alias at 0) so the alias fetch landed in a
hole. Fix (mem.rs/lib.rs/emulator.js): `itcm_flash_alias` window
[0x00200000, +len) over the flash backing array in flash_range +
flash_range_fetch, JS-gated on the stm32f7 hint (off elsewhere;
TB miss-exits alias accesses to the interpreter by design). Pin
`itcm_flash_alias_mirrors_main_flash_on_f7` (fail-pre by gate
neutralization). Harness discrimination pre-fix: RAM-mirror preload
at 0x00200000 reproduced the trajectory exactly. (b) HARNESS LAW:
with the alias in place the guest still sat >2.5B inst in
config-load delay loops (caller 0x220684 + SysTick delay cluster,
timers advancing, fault=null, USB never on): parseIntelHex
zero-fills flash gaps but silicon erased flash reads 0xFF — BF
F74x config load writes defaults + signature byte 0xB2 to sector 1
@0x08008000 only from the erased state and loops on 0x00 (F722 was
insensitive to the fill). Probe FF-fills the 0x1c8–0x10000 gap.
Guest: USB core on @57M, enumeration (0483:5740), CLI `# Betaflight /
STM32F745 (F745) 2026.12.2 Dec 10 2026 / 19:58:19 (f2dcc029b) MSP
API: 1.49` + `config reset: EMPTY`, fault-free @327M (identical
re-run on v294 bytes). Map is the stm32f746 stand-in (no F745 SVD
in tree; F722 precedent).

(2) Zephyr nucleo_wb55rg shell (west build shell_module, CM4 core,
CPU2 untouched): permanent spin in stm32_clock_control_init
@0x0800627e polling RCC+0x98 bit1 (uart=0 through 2B inst).
MODEL DEFECT: WB55 silicon has RCC_CRRCR@0x98 (HSI48ON@0/RDY@1;
CMSIS stm32wb55xx.h struct; Zephyr LL_RCC_HSI48_Enable/IsReady in
config_enable_default_clocks) but the in-tree SVD omits it (gap
CSR@0x94 -> HSECR@0x9C) and the has_hsi48 census keyed on SVD
presence (G4/L432 only), leaving verbatim store (RDY=0 forever).
§244-class SVD-omission seat: census now also seats wb_family
(IPCC-keyed — WB55-unique among wb-layout maps) bases; L476 keeps
verbatim law (no HSI48 silicon there). Pin
`wb55_rcc_crrcr_hsi48_rdy_through_map` incl. L476 neighbour-negative
(fail-pre left=0 verified). Guest: `uart:~$` in the first 100k-inst
chunk, help + `Zephyr version 4.3.0`, fault-free @~20M inst, console
USART1 @0x40013800 (board DTS shell-uart=&usart1).

Gates (flock, LTO=off, JOBS=1, single-threaded): pins 2/2 (both
fail-pre verified); mem 21/21, rcc 20/20; full lib 1378 pass / 1
fail / 1 ign — sole fail invstate_nuttx_combo (concurrent cpu-lane
WIP, solo-red, zero in mem/rcc paths). Both wasm targets rebuilt
twice (wasm-opt -O4; final identical sha cdb07397… both), 41 SVDs
backup/restore byte-identical (355e0f13…), vendor ?v=292->293->294
re-checked at each bump (9 refs/4 files; emulator.js v70->v71 with
the hint change), test_versions PASS @v294; node test_blinky_f407g
+ test_zephyr_cdc + test_m33 PASS; both guest bars PASS on v294
bytes. Residual: F765 unified (same alias linker family) unproven,
now bootable — follow-up. Nothing committed (ban).

## 272. FMUv6C mkfatfs stall closed: SDMMC2 DAT0 (PB14) mirror + AF pulls (2026-12-15)

Slice `.pw-scratch/fwhunt6/e5.md`; probes `.pw-scratch/px4mkfs/`
(mkfs0–10, fault/park/idr). Census: SDMMC2 IRQ124 handler verified
end-to-end (STA&MASK=DATAEND → wakeup(4) → endwait posts both sems,
wkupevent=4 at priv+0x88; mkfatfs task resumes on SRAM4 stack,
eventwait returns 4) — then mmcsd loop re-enters eventwait with
waitevents=0x28 (WRCOMPLETE|TIMEOUT) for sector 2's waitstatus and
blocks forever: stm32_gpioread(d0_gpio) on pinset [priv+0x74]=
0x8981E decodes via guest GPIO table to PB14 (H7 SDMMC2 DAT0),
which read 0 (guest enables NO internal pull — PUPDR pin14=00;
hardware idle-high is the board pull-up). No second CMD ever
issued (per-step CMD/ARG/DCTRL sampling: zero writes); watchdog
started by waitenable never fired in 2B insts. PSP=0 flags in all
dumps are SPSEL=0 reset bank (CONTROL=4=FPCA) — no anomaly (§265
linkage re-verified on v292+ bytes). Discriminator: driving PB14=1
at task resume ⇒ waitstatus passes, CMD13/CMD24 sectors 0,1,2,…
write indefinitely.
Fixes (gpio.rs/system.rs): (1) register PB14 in
register_sdio_d0_mirror (same contract as the F4 PC8 mirror;
busy_until/POWERED already published by all SD instances);
(2) new system::sdio_d0_ready() (POWERED && !busy) gates both
mirrors — `!busy` alone is true unpowered and would pin DAT0
high; (3) IDR pulls resolve in AF mode too (RM0433 §11.3.12;
analog §11.3.13 disables — kept silicon-law, not the FMUv6C
blocker). Pins (fail-pre verified): sdmmc2_d0_pb14_mirror_
ready_high_busy_low, idr_pull_resolves_in_af_mode (+ the parallel
lanes' sp_low_bits pin for the §264 boot fault this census
reproduced at 54k insts: LDRD [sp] UNALIGNED with SP≡2 (mod 4)
from vector 0x24010B52 — §267/§269 fix). Gates (flock, JOBS=1,
single-threaded): gpio 16/16, sdio 16/16, full lib 1380/0/1.
Both wasm targets rebuilt (flock, LTO=off, wasm-opt -O4; identical
sha 991b6b62… at build; concurrent lanes rebuilt site after),
41 SVDs backup/restore cmp-identical, vendor v295 (concurrent
bump re-checked), test_versions PASS; node blinky/sdio-roundtrip
PASS. Guest bar (canonical 200k recipe, no pin drive): UART
812→6408 B — mkfatfs writes ~465 sectors, then HardFault
CFSR=0x00040000 (INVPC) at common-handler `bx lr` exit 0x80202F6
(task nsh_main @353.2M insts, deterministic) — the §267 INVSTATE
next layer (invstate lane); watchdog reboots into re-format.
Nothing committed (ban).

## 273. FMUv3 INVSTATE lane: tail-chain LR magic-passthrough fixed (combo pin); guest resume bypass censused (§267 layer)

Discrimination (scratch `.pw-scratch/invstate/`, REPORT.md there):
trampoline at 0x0800e11a is svc#2 (`push{lr}; movs r0,#2; mov r1,r3;
svc #0; pop{pc}`), caller return 0x080072e1; svc#2 handler is
0x08007048 (blocks). Five native NuttX-shape repros (handler asm
cloned byte-shape, clang-assembled): switch-to-self, two-task
ping-pong, nested SysTick, mixed F9/FD flavors, tail-chain — all
pass pre-fix. The combo leg (SVC switch A->B + BASEPRI-masked
SysTick pend -> bx tail-chains tick which switches back) FAILED
pre-fix under ASPEN: B PSP drifted +0x48 (72 B = extended-minus-
basic) at iter 1. Root cause is a MODEL DEFECT in `enter_chained`:
it RE-DERIVED EXC_RETURN from the reused frame's recorded size
(ED over an extended SVC frame) instead of passing through the
returning handler's magic (FD, the crafted next-task basic return);
the chained handler's ctx then carried ED and its bx popped 104 B
over the basic frame. rsemu `exception_taken_on_frame` sets
`r[14] = magic` verbatim. Fix (mod.rs): v7 chained LR = exc_magic;
plus the two other ExceptionTaken divergences found en route —
CONTROL.SPSEL is now cleared on entry and on chained entry
(rsemu/DDI0403 B1.5.6), and MSR CONTROL SPSEL writes are ignored
in handler mode (thumb.rs; rsemu sysm-20 arm). Pin
`invstate_nuttx_combo_tailchain_switch_balance` (fail-pre verified:
B PSP 0x20004048 vs want 0x20004000) + 4 sibling shape pins.
FPCA law (rsemu enter-clears/restores-by-FType, claim gated on
ASPEN, frame-wanted = FPCA && CPACR-en) is a SEPARATE remaining
divergence — inert for this guest (FPCCR=0 measured: ASPEN=0, all
entries basic on both models) and NOT landed here.

Guest bar NOT met: FMUv3 on fixed bytes still takes the identical
INVSTATE @11.2M (CFSR 0x20000, PC 0x0800e122, SP 0x10002360,
cadence-independent, 600M run fault-null from the handler loop).
Precise census of the remaining layer (temp return-ring
instrumentation, reverted before ship): the svc entry frame at
0x100022f8 is intact at fault (basic+pad, LR slot odd, PC slot
e122); the last logged return event before the fault is a chained
F1 entry (seq120/121) — after it, NO unstack and NO chain event
occurs, yet the thread executes pop{pc} at e122 with
SP = framebase+104. The fatal resume therefore does not pass
through `exception_return` unstack or `enter_chained` at all
(suspected guest direct context-restore via the doirq/sched path;
the common handler at 0x8005280 is the image's only MSR-PSP site
by census, and its bx at 0x80052d6 never trips for the fatal
return). Banner still blocked behind this layer; next lane owns
the doirq switch-in restore discrimination.
Gates (flock, LTO=off, JOBS=1, single-threaded): invstate_nuttx
6/6; mspleak/precise_/tz_/fpu_irq/svc_exit/tail_chain 55/55;
full lib 1380/0/1. S6 spot: rand111 DIFF byte-identical to §248,
rand398/531 same class-9 signatures (no worsening). Both wasm
targets rebuilt (identical sha 354066f4…), 41 SVDs backup/restore
byte-identical (355e0f13…), vendor ?v=295->296 re-checked at bump
(concurrent §272 lane had taken 295 mid-lane), test_versions PASS;
node test_blinky_f407g/test_mpu/test_fpu_irq PASS. Nothing
committed (ban).

## 274. F767 DSIHOST completion layer landed: HAL-init polls complete (§244 skeleton upgrade) (2026-12-15)

Census (.pw-scratch/dsi2/CENSUS.md): skeleton read GPSR=0/WISR=0
forever, so every ST-HAL DSI guest hung in HAL_DSI_Init timeouts.
Demand: ZERO in-tree firmware DSI users (grep firmware/ = 0),
ZERO Arduino-core examples/variants (HAL driver present, no
library/variant DSI pins); law source is the STM32F7 HAL
(stm32f7xx_hal_dsi.c — F4 HAL identical shape), whose polls are
exactly: GPSR.CMDFE before every generic/DCS write (ShortWrite/
LongWrite), WISR.RRS after WRPCR.REGEN, WISR.PLLLS after
NDIV/IDF/ODF+PLLEN (+1 ms HAL delay), PSR PSS0|PSSC (1 lane) /
PSS0|PSS1|PSSC (NL) after PCTLR DEN|CKE+PCONFR.NL, ULPS PSR UAN
polls in Enter/ExitULPM*, and IRQ-handler WISR TEIF/ERIF +
ISR&IER errors. SVD census: DSI @0x40016C00 IRQ98 on F767/F769
(DSI) + F469 (DSIHOST, WPCR names shifted by one, offsets equal);
F469 SVD carries the GPSR=0x15/PSR stop-state resets the F7 SVD
omits. CMSIS stm32f767xx.h in the Arduino cache has no DSI block
at all (F769 does) — engine follows the in-tree SVDs.

Implemented (dsi.rs, skeleton store kept for all config regs):
WISR composed on read/tick — RRS after REGEN settle (2k inst
cycles), PLLLS after PLLEN settle (20k, regulator-first), BUSY
while settling, RRIF/PLLLIF latch, PLLUIF on lock loss, WIFCR
w1c clears at WISR positions (status bits survive), WISR/GPSR/
PSR writes ignored; GPSR idle 0x15 instant-completion (GHCR/
GPDR writes accepted, FIFOs never fill); PSR stop states from
PCTLR+NL and UAN from PUCR ULPS requests (HW-cleared trigger
bits, read 0); FIR0/1->ISR0/1 latch, ISR w1c, IRQ98 pends on
(WISR&WIER)|(ISR&IER). Remaining store, precise: panel datapath
— generic/DCS read payload (PRDFE never asserts without a panel,
HAL_DSI_Read times out as on panel-less silicon), TEIF/ERIF
generation, video-mode pixel output; MDIOS mailbox semantics.
Pins (fail-pre 4/4 red verified): dsi_regulator_ready_and_pll_
lock_after_settle, dsi_gpsr_empty_and_psr_stop_and_ulps_states,
dsi_fir_latches_isr_w1c_and_wifcr_clears_flags (dsi.rs) +
f767_dsi_hal_init_sequence_through_map (mod.rs, HAL order on
the F767 map); existing skeleton pins green (VR ignore kept).
Gates (flock, LTO=off, JOBS=1, single-threaded): dsi 10/10;
full lib 1384/0/1. Both wasm targets rebuilt (flock, wasm-opt
-O4; web 354066f4… = deterministic merged-tree bytes incl. the
§273 lane's cpu fix, pkg 91384202…), 41 SVDs backup/restore
byte-identical (355e0f13…), vendor ?v=296->297 re-checked at
bump (9 refs; §273 lane had taken 296 mid-lane), test_versions
PASS @v297; node test_blinky_f407g + test_n657_blinky (pkg)
PASS on shipped bytes. FEATURES F767ZI note + peripherals.md
DSI row (Partial stays: panel store) updated, mirrors synced.
Nothing committed (ban).

## 275. I2S frame-format transforms landed: RM0090 §28.4.3 splitting + SAI DS scaling (2026-12-15)

Census (`.pw-scratch/i2sframe/`, RM0090 Rev 19 fetched + read):
pre-fix the sample path was format-blind in all three models —
classic SPI-I2S (`spi.rs`), ext blocks (`i2s.rs`) and SAI
(`sai.rs`) pushed `value as u16` to the capture FIFO per DR write
and returned source&0xFFFF per DR read; I2SCFGR/I2SPR stored
only. Law pinned from RM0090 §28.4.3/§28.5.2 (Fig.266-278) +
§29.6/§29.8/§29.10:
- SPI-I2S classic DR is 16-bit. 16-bit data (DATLEN=00, either
  CHLEN): ONE access = the sample (Philips/MSB: slot MSB half,
  sample<<16; LSB: slot LSB half, 0x0000||sample — DR value
  identical). 24-bit in 32: TWO accesses — Philips/MSB
  [data23:8, data7:0<<8] (Fig.266 ex. 0x8EAA33), LSB [0xXX||data23:16,
  data15:0] (Fig.275 ex. 0x3478AE; high byte forced 0 on the wire).
  32-bit: [31:16],[15:0], standards identical. DATLEN=11
  (not allowed) falls back to the 16-bit path. PCM follows the
  non-LSB splitting arm.
- SAI: DR data is RIGHT-aligned in the DS field for every
  protocol (§29.10); MSB-vs-LSB wire justification is FBOFF only
  (§29.8), never a DR shift. DS (CR1[7:5]): 8/10/16/20/24/32.
- Host16 placement (model law): MSB-aligned into the data width
  (sample<<(DS-16) / <<(DATLEN-16)), sign-preserving; TX capture
  reassembles accesses and pushes ONE PCM16 per sample
  (data>>(width-16)) — Philips24 first access, 32-bit top half.
  MCKDIV/MCKOE/I2SDIV stay register-stored legitimately: they set
  the bit clock only and this path is sample-count based (DR
  accesses instantaneous), so no observable depends on them.

Implemented (i2s.rs helpers `I2sFrame`/`I2sTxHalf` shared by
spi.rs classic + i2s.rs ext; sai.rs `ds_bits`/`data_from_pcm`/
`pcm_from_data`): RX two-access pending-halfword state (second
read consumes no new source sample), TX reassembly latch, both
reset on I2SCFGR/CR1-config writes. Two documented compat shims
(§225 precedent): (1) classic `is_i2s` accepts I2SCFGR bit11
(I2SMOD, silicon) OR bit0 — in-tree guests audio_test/
i2s_sai_test write I2SCFGR=1 against the old bit0 seat (decodes
as CHLEN=1 extended Philips, identity; bundled binaries keep
streaming, checksum-proven by test_audio). (2) SAI unwritten CR1
keeps the 16-bit stream (reset DS field reads 010=8-bit, but all
pre-existing pins/guest stream 16-bit at reset config); any CR1
write arms the DS decode.
Demand census: ZERO in-tree firmware streams non-Philips or
24/32-bit (audio_play/doom: Philips ext16 bits 11|10|9|0;
audio_test/i2s_sai_test: =1; deep_periph config-word readbacks
only) — law-only landing per §173.
Pins (fail-pre 4/4 red verified, `.pw-scratch/i2sframe/failpre.log`):
`i2sframe_pure_transform_examples`, `_tx_capture_per_format_ext_block`,
`_rx_accesses_per_format_ext_block` (i2s.rs),
`i2sframe_classic_spi_tx_rx_formats` (spi.rs, incl. I2SMOD-bit11
seat red pre-fix: capture [] vs [0x4321]),
`sai_frame_ds_transforms_block_a` (sai.rs DS24/32/8 + FBOFF
right-aligned law + reset-config guard).
Gates (flock, LTO=off, JOBS=1, single-threaded): pins 5/5;
spi 90/90, sai:: 3/3, audio 9/9, sai_audio/i2s_sai/f446_i2s
capture pins green; full lib 1389/0/1. Both wasm targets rebuilt
(flock, wasm-opt -O4; identical sha 6ad19696…), 41 SVDs
backup/restore cmp-identical (355e0f13…), vendor ?v=297->298
re-checked at bump (9 refs/4 files), test_versions PASS @v298;
node test_audio (sum 0x93C40 exact) + test_audio_play +
test_blinky_f407g PASS, board matrix filtered
i2s_sai_test+audio_test+audio_play_test 33/0, mock consumer
394 PASS. Residuals: H7-layout CGFR DATLEN/CHLEN transform is a
store (H7 TXDR/RXDR are 32-bit words; classic halfword splitting
does not apply — identity stream kept, comment in spi.rs);
FEATURES I2S sentence updated. Scratch .pw-scratch/i2sframe/.
Nothing committed (ban).

## 276. Fourth-seed S6 sweep (0x5EED0004): 971/1040, one NEW candidate (rand931 F6/F7 saturate zone) (2026-12-15)

Verification-only lane (no model changes, no fix; scratch
`.pw-scratch/s6seed4/REPORT.md` + logs/traces for all 69 diffs).
Vendor v298 PASS first (`test_versions`); harness rebuilt under flock
`.pw-scratch/build.lock`, `CARGO_BUILD_JOBS=1`, LTO=off (MemAvailable
8.2 GiB gate held). Seed passed decimal `S6_SEED=1592590340` (harness
parses u64 decimal; binary echoes seed=0x5eed0004). Tree incl.
§264 alignment + §265 MSP publish + §273 tail-chain since seed3.

| corpus | seed1 §248 | seed3 §259 | seed4 (now) |
|---|---|---|---|
| window 240 | 228 PASS / 12 DIFF | 231 / 9 | **224 PASS / 16 DIFF** |
| full 1040 | 976 / 64 | 961 / 79 | **971 PASS / 69 DIFF** |
| curated | 40/40 | 40/40 | **40/40 both runs** |

Window-16: rand034/040/041/053/057/066/069/076/084/092/098/139/146/
148/177/194. Census (trace-verified, first-divergence root wins with
§248/§260 self-mod re-root): **E31** (addr-0 same-flow loads 14,
STR-to-flash-alias first-insn rand053/092/275/338/672/817/867,
NS-stub STR self-mod at 0x140 rand034/057/319/337/424/470/535/589/
622/811), **A28** (benign-0 hole BF ×17 standard + 10 reconverged
reg-carrying + rand287 SVC-stacking STKERR variant), **D7** (BX→
0/RAM rand177/243/415/498, wild slides rand098/146/456), **G1**
(rand699 sfsr-only), **C9 1** (rand917 SF↔HF stub split), **F0 C0 B0,
NEW 1** = 69. Window subset E8 A5 D3.

Fixed-class recurrence: old-seed rand019/062 PASS (single repros),
seed4 positional rand019/062/071/168/923 PASS, old-seed rand168/
071/923 PASS; no (0x100,0x1) or (0x8100,0x0100) CFSR pair in the 69.
Seed2 rand071 still DIFFs byte-identical (§229 signature r6
0x17/0x007fffff, Q bit) — expected harness flash-alias class.
Rand456 (0,1) wild slide is D (seed3-rand571 shape, [S] script-2
SAU state), not an F recurrence.

NEW candidate rand931: insn `f780 4788` at 0x08000110 — ours
UsageFaults (CFSR 0x10000, final IPSR6) via the F6/F7 zone fault
(thumb.rs:6412 "SSAT/USAT/coprocessor zone (no samples) -> fault");
rsemu retires it in 1 cycle setting APSR.Q (aprofile thumb2.rs
Saturate arm groups field(a,8,4)=0b11000 → USAT/SSAT16). LLVM/
Capstone report the encoding <unknown>; rsemu-lax vs ours-missing
SSAT/USAT-immediate undecided — fix-lane GAS-grid probe needed,
not attempted. Single-vector repro in traces/rand931.log.
Nothing committed (ban).

## 277. FMUv3 fatal-resume (§273 layer) discriminated: instant classic I2C ER pend nested into the chained EV handler — bus-time deferral landed (2026-12-15)

Census (scratch `.pw-scratch/doirq/`, REPORT.md there; temp ret-ring
instrumentation reverted before ship). §273's "bypass" framing
corrected: the excLog/ret-ring shows F1 handler returns DO occur.
Exact fatal sequence: nsh_main svc#2 (basic F9, frame
0x100022f8) -> common-handler switch to idle (bx F9, MSP
0x20008538) -> tail-chain I2C1_EV (irq31) -> nested I2C1_ER
(irq32, guest priority 0) take during the EV handler at
sp 0x200023a0 (frame 0x20002380; stacked-PC word written
correctly 0x0816715e at take) -> ER handler stack descent from
the interrupt-stack top 0x200023d0 overwrites the nested frame's
pc slot [0x20002398]=0x00070400 (read back at chained entry) ->
F1 unstack to the corrupted PC -> INVSTATE escalates. §273's
"SP=frame+104 at pop" was the guest dump's ctx[0] print, not
live SP. CPU take/return/tail-chain are silicon-shaped
(ring-verified end to end); the corruption is guest handler
stack overlap, reachable only because the classic I2C ER pend
lands same-cycle with the AF latch (i2c.rs AF at address write +
fire_interrupts) while silicon latches AF at the 9th SCL — the
EV handler cannot be nested by its own transaction's ER on
silicon. The WB layout already defers pends for this exact
NuttX race class (wb_irq_pend_deferred_by_bus_time).

Fix (`i2c.rs`): classic ER pend via `i2c_defer_irq` (2048-inst
bus-time delay; SR1 flags stay instant for polling guests) plus
a tick() level recheck (AF cleared inside the window -> pend
dropped, silicon level semantics). Pins fail-pre 2/2 ->
green: `classic_er_deferred_pend_dropped_when_af_cleared_in_
window` (new) + `gencall_addr0_no_engc_latches_af_only_and_
pends_er` updated to the deferred shape. Gates (flock,
LTO=off, JOBS=1, single-threaded): i2c 46/46;
invstate/mspleak/precise_/tz_ 61/61; full lib 1390 pass / 1
fail / 1 ign — the fail (`host_attach_cable_state_survives_
csrst`, concurrent USB lane WIP) solo-green, zero in i2c/cpu
paths. S6 spot: rand111/398/531 DIFF signatures byte-identical
to §248 baselines. Both wasm targets rebuilt (flock, LTO=off,
wasm-opt -O4; web 3541e8ee…, pkg e16b1230…), 41 SVDs
cmp-identical after restore, vendor v298->v299 (concurrent
lane bumped the literals mid-lane; bytes coherent),
test_versions PASS @v299; node component_i2cregfile/
arduino_wire/imu_peer/blinky PASS, board matrix i2c-filtered
33/0. Guest bar MET for the §273 layer: FMUv3 passes the
11.2M pop{pc} — full banner (Fault Log Armed, HW arch
PX4_FMU_V3, git-hash, PX4GUID) to `nsh: mount failed` +
`formatting /dev/mmcsd0`; the next fault (<24M) is
CFSR 0x40000 INVPC in the §272 mkfatfs family (FMUv6C reached
353M before it) — separate layer. Residual: an SDIO-nested
variant of the same stack overlap censused in the temp ring
(~30M, IRQ49 during SysTick) = chunk-phase delivery family
(§70), no cpu defect proven; rsemu-shaped cpu repros
(invstate_nuttx_* suite) all green throughout.
Nothing committed (ban).

## 278. USB host DMA end-to-end guest proof landed; attach cable state survives CSRST (§257 guest half closed) (2026-12-15)

New bare-metal polling guest `firmware/usb_host_dma_test` (corpus
pattern from usb_cdc_test; USART2 console): CSRST -> GUSBCFG.FHMOD
-> GAHBCFG GEA|DMAEN -> HPRT PRTRST poll to PRTEN -> bulk IN ch0/
EP1-IN (MPSIZ 64, XFRSIZ 64, HDMA=&in_buf[64] 0xEE-sentinel) ->
bulk OUT ch2/EP1 (XFRSIZ 8, HDMA=&out_buf) — ch1 avoided (HAINT
alias). Harness `site/test_usb_host_dma.mjs` (wired into the npm
chain after test_usb + make_firmware entry, 590 firmwares) plays
the device via usb_host_attach/in_data/take_out: IN payload
16B `BulkInData-12345` lands in guest RAM (guest memcmp + HDMA
+16 + XFRSIZ residue 48 + PID DATA1 flip; harness peek via
read32 + guard byte), OUT payload 8B `DMA-OUT!` sourced from
guest RAM (take_out exact), markers HOST PORT EN/IN PASS/OUT
PASS/DMA PASS. One harness bug found+fixed en route (string-char
Uint8Array coercion — all-letter bytes 0, digits 1..5; model
innocent, §257 drain exact).

Model defect fixed (fail-pre pin `host_attach_cable_state_
survives_csrst`): guest boot CSRST wiped harness attach
(hprt_conn/speed in reset_core fresh) so PRTEN never set
(census: HPRT 0x20000 PRTSPD-only, PRTRST self-cleared by tick,
PC parked in the porten poll). PRTCONN is PHY connect-detect
cable state, not core-register state — reset_core now preserves
(hprt_conn, hprt_speed) beside vbus_present (reset_session
inherits via reset_core). Gates (flock, LTO=off, JOBS=1,
single-threaded): pin fail-pre red (PRTCONN left=0) -> green;
usb:: filter 44/44 at fix time; §277 lane's merged-tree full run
1390 pass incl. this pin solo-green (this lane's own full-lib
re-run at close blocked by a concurrent adc.rs lane's mid-edit
E0599/E0596 compile break — untouched). Both wasm targets
rebuilt (flock, wasm-opt -O4; web 3541e8ee…, pkg rebuilt by the
merged §277 tree e16b1230… incl. this fix), 41 SVDs
backup/restore cmp-identical, vendor ?v=298->v299 re-checked at
bump (9 refs/4 files), test_versions PASS @v299; node
test_usb_host_dma + test_usb + test_blinky_f407g PASS on
shipped bytes. Scratch .pw-scratch/usbhostguest/ (probe1/2
census). Nothing committed (ban).

## 279. §273 lane restart-close: tree verified clean, guest bar met via §277 fix (2026-12-16)

Resume after system restart of the §273 invstate lane. Tree
integrity first: vendor v299 PASS (`test_versions`), RAM gate
held (8.9 GiB available), zero TEMP-DIAG residue in cpu/
(`dbg_svc_tramp` back at [u32;10], ring instrumentation reverted
pre-restart — the §273 fixes themselves intact: enter_chained
`exc_magic` passthrough, SPSEL clears, MSR handler-ignore; §277's
classic-ER `i2c_defer_irq` also present). Re-verified:
invstate_nuttx 6/6 + classic_er pins green (flock, JOBS=1).
Guest bar on v299 bytes (hunt-7A recipe, cad200k): Pixhack
detected @11.2M (INVSTATE layer passed), Fault Log Armed @11.4M,
HW arch PX4_FMU_V3 + Release 1.18.0 banner @14.6M, mount failed +
formatting /dev/mmcsd0 @19M, panic @24M = the §272-family INVPC
next layer (§277 census) — the §273 pop{pc} wall is closed by
the §277 deferral fix, with the §273 tail-chain/SPSEL fixes
remaining correct-by-rsemu-law underneath. Master-list FMUv3
row already carries the §277 closure. No code changes this
close-out; nothing committed (ban).

## 280. MMIO panic/hang fuzz: 289 guest-reachable panics found + fixed (WB0-DMA-class sweep)

Deterministic harness `stm32-periph-wasm/tests/mmio_fuzz.rs`
(xorshift64*, per-map fixed seeds; env overrides
MMIO_FUZZ_MAP/ROUNDS/SEED for rotation+minimization): from_svd
systems for stm32f407/h743/u585/wb09, claimed slots via new
`Peripherals::slot_ranges()` (+ NVIC/SCB/SysTick dispatch windows
as bonus ranges), seeded-random word-aligned u32 writes (uniform/
small/mask/single-bit mix) interleaved with random reads (4/4/4/1/2
sizes) and `tick()` every 8 ranges; panics collected per op via
catch_unwind (dev profile). Additive pub surface for the
out-of-crate harness: `slot_ranges()` + `System`/
`test_system_with_peripherals` re-exports in lib.rs. Runtime
~1.2–3 s (bar <60 s). Coverage per corpus: 367 ranges (f407 92,
h743 123, u585 113, wb09 39 incl. core windows) × 48 rounds =
17,616 writes + 17,616 reads + 2,202 ticks; no hangs observed
(finite ops by construction).

Pre-fix corpus: **289 panics** (f407 21, h743 12, u585 253, wb09 3)
at 4 sites, all guest-reachable register values:
- D1 `gpio.rs:214` ×215 "index out of bounds len 17 index 128":
  EXTI v8m EXTICR full-byte port codes (§204) flow into
  `read_port_inner` unchecked. Fixed: port/pin guards in
  `read_port_inner`/`read_port` path, `write_port`,
  `set_output_pin`, `set_input_pin`, `read_input_pin`,
  `read_output_pin`, `pin_level_raw` — nonexistent port/pin reads
  0 / no-ops (silicon: no such port).
- D2 `gpio.rs:279/:281` ×51 "shift left overflow": ODR bit16
  change reached `set_output_pin(pin=16)` via
  `iter_port_reg_changes` (`pin <= 16` bound). Fixed: `pin < 16`.
- D3 `adc.rs:52` ×22 "RefCell already borrowed": `adc_snapshot`
  slot scan `borrow_mut`ed the slot its caller was dispatched
  under (ADC12 reads/CDR latch paths on U585). Fixed:
  `try_borrow_mut` skip (callers map None to no-data defaults).
- D4 `rtc.rs:277` ×1 "subtract overflow": SHIFTR borrow
  `pred + ssr - subfs` underflows for guest PREDIV_S=0/SSR=0/
  SUBFS=0x7FFF. Fixed: wrapping add/sub (mod-0x8000 law identical).
Fail-pre: pre-fix corpus log + 3 unit pins red at exact sites
(`odr_bit16_and_oob_port_pin_never_panic`,
`adc_snapshot_skips_borrowed_slot`,
`shiftr_borrow_wraps_without_overflow` — neutralization-verified),
all green post-fix. Post-fix: 0 panics on default corpus + seed
rotations 1/2 (52,848 writes total) + post-restart re-run.
Gates (flock, JOBS=1, single-threaded): full lib release
1403 pass / 5 fail / 1 ign — attribution: cpu `m3_strict_tbb_tbh`
(solo PASS) + finalboards census pins (finalboards1_f4 solo PASS;
g070/g0 full-run-only; finalboards2 `new_family` solo-red =
that lane's mid-edit mod.rs census pin mod.rs:15814 "no Rcc
slot at 0x40021000", their in-flight diff) — zero failures in
gpio/adc/rtc paths, my 3 pins ok in the same run. Disclosure:
my fail-pre neutralization briefly left adc.rs mid-edit
(§278 lane hit it); restored + diff-verified clean.
Both wasm targets rebuilt (flock, LTO=off, wasm-opt -O4;
identical sha 4d061fbc…), 49 SVDs backup/restore cmp-identical,
vendor v299->v300 re-checked at bump (9 refs/4 files),
test_versions PASS @v300; node test_blinky_f407g PASS on
rebuilt bytes. Scratch .pw-scratch/mmiofuzz/. Nothing committed (ban).

## 281. Final-boards wave 1: F427ZG/F439ZI/F410RB/G030C8/G070RB records landed (2026-12-16)

Five board records added (SVDs ST STM32_SVD 1.20.0 from
~/.arduino15/packages/STMicroelectronics/tools/STM32_SVD/1.20.0/svd/:
STM32F427.svd sha256 78e9aea8…, STM32F439.svd e08befc3…,
STM32F410.svd 881d703a…, STM32G030.svd 7cefaa6f…, STM32G070.svd
cf4a4dbb… — copied to site/vendor/stm32f{427,439,410}.svd +
stm32g{030,070}.svd; census in .pw-scratch/finalboards1/census.txt:
F427 83 peripherals (F407-class + SAI1/DMA2D, no LTDC), F439 84
(+LTDC), F410 36 (minimal: ADC1/USART1-2-6/DAC/RNG@0x40080000/
LPTIM1, no CAN/ETH/USB), G030 33, G070 43). Records in
site/boards.js BOARDS + BOARD_LED + BOARD_OF_FIRMWARE/
BOARDS_OF_FIRMWARE (blinky_f427/f439/f410/g030/g070) and
site/stm32f4.js CHIPS (presence off each SVD census; F427/F439
qspi:true rides the explicit slot like F407, SVD omits the block).
Sizes from Arduino core 2.12.0 boards.txt: GENERIC_F427ZGTX
1M/192K, NUCLEO_F439ZI 2M/192K, NUCLEO_F410RB 128K/32K,
GENERIC_G030C8TX 64K/8K, NUCLEO_G070RB 128K/36K. DEV_IDs:
F427/F439 0x419 + F410 0x458 sourced (stm32f4xx_ll_system.h notes;
SVD reset 0x411 is templated wrong — lib.rs arms added), G070
0x460 / G030 0x456 ASSUMPTION (G0 family values, same caveat class
as the G071 arm). LED/Serial from variants: F439ZI PB0/USART3
PD8-9, F410RB PA5/USART2, G070RB PA5/USART2, F427ZG PA6-convention
(generic, no LED_BUILTIN), G030C8 PA5 proof pin (generic).

Pins (test-only `finalboards1_tests`, 6 pins PASS single-threaded
under flock; fail-pre verified for the flip pins): from_svd slot
claims at census bases + negatives (F410 no CAN/ETH slot, G030 no
DAC/COMP/LPTIM/USART3 slot, F427 no LTDC slot); CRC32 vector,
FLASH KEYR+ACR, GPIO MODER/ODR/BSRR, EXTI IMR (canonical F4 /
IMR1@0x80 G0), DAC TEN/SWTRIG, ADC EOC+DR (classic + new-layout),
TIM6/TIM14 advance, DMA MEM2MEM stage->TC (IRQ11 F4 / IRQ9 G0),
RTC INIT calendar advance + BKP0R (G0: TAMP BKP0R; SR@0x50 is
status not BKP), IWDG KR gating + WWDG CR, RNG seeded drain
(F410 at its 0x40080000 seat); bxCAN1 loopback + CRYP AES-128 ECB
+ HASH SHA-256 + USB OTG FS enum smoke (F427/F439); LTDC SSCR
(F439, F756 census-pin precedent); SPI MFRC regfile + SD-over-SPI
byte-exact (all five); I2C1 regfile transfers (G0 pair); G070 DAC/
COMP DAC-vs-PA1 compare/LPTIM1 CMPM->IRQ17/CEC TXEND exact-tick;
F410 LPTIM1 CMPM->IRQ97; DMAMUX C1CR + VREFBUF CSR/CCR (G030 only
— G070 SVD carries no VREFBUF block, N/A by census).
Runtime fixes (flip-pattern-obvious, fail-pre pins):
(1) RCC G0 detector gained the bare-name key (IOPENR+PLLSYSCFGR+
APBENR2, no RCC_CRRCR — G030/G070 silicon has no HSI48; key unique
in census, L052 excluded) composed into the concurrent lane's
C0-extended predicate; (2) LPTIM G0 fallback predicate gained the
same key (G070 LPTIM1 pends CMSIS IRQ17, was WB default 47);
RTC G0 flip for the RTC_-prefixed spelling was already landed by
the concurrent lane (grouped-EXTI-gated) and pins pass on it.
Residual: G0 FLASH ACR SVD reset 0x600 not seeded (canonical acr
inits 0; G071-precedent gap — FLASH cells rest on KEYR/ACR
write/readback + guest boot).

Blinky proofs (own maps, fault-free, banner + tick LED=ON/OFF +
ODR toggles): F4 trio via tools/build_family.mjs new fams
f427/f439/f410 (blinky + hard-float fpu_test guests PASS x3);
G0 pair hand-copies firmware/blinky_g030/g070 (cortex-m0plus,
new-layout USART1, PA5). Durable harness
site/test_finalboards1.mjs (wired into the package.json test
chain; make_firmware entries x5, 595 firmwares). Matrix surgery
(this lane): 5 columns appended to FEATURES+AGENTS blocks
(byte-identical after; checker .pw-scratch/matrixall/verify.py
made dynamic — it hardcodes nothing now, was 44/45): F427ZG
OK17/WARN8, F439ZI OK18/WARN9 (LTDC ✅ SSCR-pin precedent, touch
⚠️), F410RB OK14/WARN1 (I2C), G030C8 OK13/WARN0, G070RB
OK16/WARN0 — 49 cols, 50 data rows, 0 bad. Held ⚠️: F427/F439
I2C/SDIO/DCMI/FSMC/I2S-SAI/DMA2D (CMSIS IRQ90 vs model 56-default
seat unresolved on SDIO maps)/QUADSPI (SVD-omitted)/Ethernet
(MACCR store only). Both wasm targets rebuilt (flock, LTO=off,
wasm-opt -O4; web+pkg identical sha 4d061fbc…, deterministic with
the §280 merged-tree bytes), 49 SVDs backup/restore cmp-identical
(per-file), vendor v299->v300 (concurrent §280 lane bumped refs
first; re-checked), test_versions PASS @v300; node
test_finalboards1 (8/8) + test_blinky_f407g + test_stm32f4_api
PASS on v300 bytes. Scratch .pw-scratch/finalboards1/. Nothing
committed (ban).

## 282. Final-boards wave-1 residuals closed: DMA2D seat corrected to 90, FLASH ACR resets seeded, F427/F439/F410 transfer pins (§281 held cells) (2026-12-16)

Scratch `.pw-scratch/finalboards1b/` (census + fail-pre/post logs +
surgery/sha records). All 18 held ⚠️ cells earned: F427ZG
OK17/WARN8 -> OK25/WARN0, F439ZI OK18/WARN9 -> OK27/WARN0,
F410RB OK14/WARN1 -> OK15/WARN0 (checker 49 cols/50 rows 0 bad;
FEATURES+AGENTS blocks byte-identical after assert-guarded flips).
Test-only module `finalboards1b_tests` (10 pins) drives each
datapath through the chip's OWN SVD map; fail-pre 7 pass / 3 red
(DMA2D seat, ACR reset, SAI pend), post-fix 10/10.

(1) DMA2D IRQ seat (§208 premise CORRECTED): §208 kept the model
default 56 on F4 SDIO maps believing "F429 CMSIS 56". Census
disproves it: every in-tree SVD listing DMA2D (f429/f439/f469/
f746/f756/f765/f767/f769 = 90, h742-750 = 90, n657 = 60,
u575/u585 = 118) and EVERY CMSIS header on disk (Arduino
stm32f427/429/437/439/469/479xx.h, f746/f767, h743, plus the
rp2040 btstack copy) define DMA2D_IRQn = 90 on F4 silicon — 56
is DMA2_Stream0. Fix (mod.rs): SDMMC1 gate dropped, SVD interrupt
applies whenever listed; F427 fallback (its SVD names DMA2D but
omits the interrupt — unique in the 49-SVD census): SDIO-class
map -> CMSIS 90. Pin updates: seatfix2 F429 arm 56->90, f7prove3
F429 guard inverted (pends 90, not 56). Guest fix: dma2d_test
vectored DMA2D at IRQ56 (startup slot 72, ISER1 bit24) — the same
error; now slot 106 (IRQ90) + ISER2 bit26, bins rebuilt
(build_family f429/f469/f767 + default), firmware.js spliced for
exactly the 3 bundle entries (dma2d_test/_f429/_f469; f767 bin
rides disk-only, its matrix entry stays the documented
expectFail). Board matrix dma2d_test filtered: pass=3 fail=0 on
v301 bytes (f429/f469 IRQ path live at the corrected seat).

(2) NVIC census floor for STM32F427 (found via the SAI pin):
F427's SVD omits SAI1/DMA2D interrupt entries, so the §166
census tops at SPI6=86 (count 87) and gates out IRQ87/90 pends
entirely. Floor 91 by device name (STM32F427), the §244 F405
pattern. F439/F429 census already reaches 91 via listed entries.

(3) FLASH ACR reset seeding (generic, SVD-driven): canonical
acr inits 0; census of all 49 SVDs shows nonzero ACR resets at
G0/L4/WB55 0x600, G4 0x40601, H7 0x37 (H745 0x600 — sibling
divergence a per-family constant would miss), H5 0x13, F0/F3/
F1 0x30, C0/U0 0x40600; F2/F4/F7/U5/L5/L0 reset 0. New
`Flash::seed_acr_reset` (u5_store[0] under u5_layout, else acr;
no-op at 0 / when already seeded) + mod.rs census block after
all layout flips seeding from the SVD ACR/FLASH_ACR@0
resetValue. Closes the §281 G0 residual (also deterministic
now: the §281 G0 pin's reset assert no longer depends on
full-run order). Pin reads reset back through 24 maps incl.
SVD-zero controls (F407/F746/U585/L552 = 0); bank-2/dual-core
ACR mirrors (H7 ACR_@0x100, WB55 C2ACR) stay unseeded.

(4) Transfer pins (wave-2/3 shapes at F4 seats): classic-I2C
regfile write+read round-trip (F427/F439/F410 I2C1), SDIO
CMD24->CMD17 round-trip with DATAEND (F427/F439, bind_card),
DCMI fed-frame 32px drain + FRAME/IRQ78, FMC BCR1/BTR1 + bank0
tap events at 0xA0000000, SAI1 capture SR=0x13 + IRQ87 (needs
fix (2) on F427), Ethernet MACCR + MDIO BMSR/reg0 round-trip
(m33prove3 shape — store-tier no longer the ceiling), QUADSPI
indirect read via the explicit 0xA0001000 slot (F407 precedent;
F427/F439 SVDs omit the block), F439 FT5336 touch image over
I2C3 classic + LTDC SSCR (f469 shape).

Gates (flock, LTO=off, JOBS=1, single-threaded): finalboards1b
10/10 (fail-pre 3 red verified: DMA2D pend-at-56, ACR left=0,
SAI no pend at 87); area (seatfix2/f7prove3/flash/dma2d/
finalboards1/nvic/stir) 64/64; full lib 1418 pass / 1 fail /
1 ign — the fail is the concurrent finalboards2 lane's
`new_family_maps_claim_slots_and_flips` RCC-CR assert
(solo PASS; §280 documented the same full-run-only class —
zero failures in flash/dma2d/nvic/mod.rs-flip paths). Both
wasm targets rebuilt (flock, LTO=off, wasm-opt -O4; web
c278bfee..., pkg bf3d6142...), 49 SVDs backup/restore
byte-identical (aggregate f97f58bd...), vendor v300->v301
re-checked at bump (9 refs/4 files), test_versions PASS;
node test_dma2d/test_finalboards1/test_blinky_f407g/
test_periph_mock_consumer (394)/test_qspi/
test_sdio_guest_roundtrip/test_flash/test_stm32f4_api PASS.
Docs: peripherals.md DMA2D row (F4 56 -> 90 + correction note)
+ FLASH row (Loc 1440->1455, ACR reset census clause), mirrors
re-synced via tools/sync-docs.mjs + sync-website-docs.mjs.
Residuals: H7 bank-2 ACR_ + WB55 C2ACR resets unseeded (dual-
core mirrors, no guest reads them through the claimed slot);
U5-layout ACR volumes read 0 by SVD census (reset 0 — nothing
seeded, correct); G4 ACR bit18 (0x40000 in the 0x40601 seed)
drops on first guest write under the pre-existing 0x70F write
mask (write law unchanged). Note: a concurrent lane has since
rebuilt the merged tree and bumped vendor v301->v302;
test_versions PASS @v302 re-verified at this lane's close.
Nothing committed (ban).

## 283. Final-boards wave 2: L052/U031/C031 records + F103C8 clone landed (2026-12-16)

Lane-2 bring-up (slice .pw-scratch/finalboards2/cells.md carries the
proposed matrix columns for parent merge; matrix blocks untouched
here). SVDs ST STM32_SVD 1.20.0 from ~/.arduino15 cache copied to
site/vendor/stm32l052.svd (sha256 a0d3e9df…, 42 peripherals),
stm32u031.svd (e70495b9…, 47), stm32c031.svd (1a61b003…, 27).
Records appended at table ends in site/boards.js BOARDS+BOARD_LED
and site/stm32f4.js CHIPS+_ledFor (lane-1 appends chained cleanly
after; verified intact): L052 64K/8K @32 MHz DEV_ID 0x417 (ST
community RM0376 Cat-3; stlink chipid), U031 64K/12K @56 MHz
DEV_ID 0x459 (SVD IDCODE enum "STM32U031xx"), C031 32K/12K @48 MHz
DEV_ID 0x453 (stm32c0xx_ll_system.h DEV_ID==0x453 =
C031), F103C8 = stm32f103cb clone at 64K flash (same SVD file +
0x410 arm). U031 is Cortex-M0+ (boards.txt cortex-m0plus; SVD has
no GTZC/SEC blocks — strict_cm0, NOT v8m/TZ, correcting the brief's
M33 guess by census).

Family layout census executed first (RCC seats per SVD):
- L052 RCC own layout (CR@0 ICSCR@4 CRRCR@8 CFGR@0xC CIER@0x10
  CIFR@0x14 CICR@0x18 IOPRSTR@0x1C AHBRSTR@0x20 APB2RSTR@0x24
  APB1RSTR@0x28 IOPENR@0x2C AHBENR@0x30 APB2ENR@0x34 APB1ENR@0x38
  SMENs@0x3C+ CCIPR@0x4C CSR@0x50; CR HSI16ON@0/MSION@8): new
  rcc.rs l0_layout (CR RDY composes @2/@9, CFGR@0xC SW mirror,
  CRRCR HSI48RDY compose, CSR@0x50 verbatim+LSI/LSE stamps,
  CICR w1c), keyed bare CICR+CRRCR+ICSCR minus APB1ENR1/PLL1DIVR
  exclusions (H7/L4/L5/WB55/G030 all excluded — behavioural
  neighbour pins at each map's own CFGR seat).
- U031 RCC seats are the WB offset map (CR@0 CFGR@8 … BDCR@0x90
  CSR@0x94 CRRCR@0x98; CR bits MSION@0/HSION@8 coincide with WB):
  rcc_u0_layout (implies wb_layout; verbatim ENR/RSTR store arms
  for 0x28/2C/38/40/48/4C/58/60 where WB compose masks U0-only
  bits), keyed RCC_DBGCFGR (U0-unique in census); G0 predicate
  gained the RCC_DBGCFGR exclusion (U031 also carries RCC_CRRCR —
  the g0 dispatch would hijack APBENR2@0x60 as CSR).
- C031 RCC seats are the G0 map verbatim (CFGR@8, ENRs@0x34+,
  CSR1@0x5C=BDCR fields, CSR2@0x60=CSR fields; no CRRCR/PLLCFGR):
  G0 detector gained the RCC_CSR1 key (C0-unique).
- EXTI/RTC G0 flips gained EXTI_/RTC_ prefix tolerance (U0/C0
  spell EXTI_RPR1/RTC_ICSR), RTC acceptance gated on the grouped
  EXTI0_1 signature so H5/U5/N6 keep existing treatment (also
  lands lane-1's G030/G070 RTC flip); GPIO BRR detector accepts
  the _BRR suffix (GPIOA_BRR spellings). lib.rs DEV_ID arms
  l052=0x417/u031=0x459/c031=0x453 added.

Pins (test-only finalboards2_tests, 5/5 PASS; fail-pre E0599 +
seat reds pre-flip): slot claims + exact flip sets per map
(L052 l0, U031 wb+u0, C031 g0) with behavioural neighbour
negatives (F407 canonical @0x40023800 — note F4 RCC base is
0x40023800, GPIOE owns 0x40021000 there; G071/G030 g0, H743 h7,
WB55 wb); RCC seat readbacks per family; GPIO/EXTI/IWDG/WWDG
readback tier through each map (GPIOA@0x50000000 MODER/ODR/BSRR/
BRR, EXTI SWIER->PR/RPR1 at family seats, IWDG KR gating, WWDG
CR). Blinky proofs: firmware/blinky_finalboards2 (m0plus,
wb-layout USART1, PA5; 845 B bins) boot own maps banner+tick
LED toggles fault-free; F103C8 clone record boots existing
blinky_f103.bin (643 B fits 64K) banner + PC13 toggles
(.pw-scratch/finalboards2/probe_boots.mjs 4/4 PASS on v302).
Matrix proposal (slice, parent merges): USART ✅ ×4 (blinky
tier), GPIO row ✅ L052/U031/C031 (readback tier) / ⚠️ F103C8
(toggle only on-clone; CB column transfer is parent's call),
everything else present-and-claimed ⚠️, absent-by-census N/A
(L052 CRYP N/A-by-SVD despite RCC CRYPEN residue; U031 I2S N/A
— no I2SCFGR; C031 DAC/RNG/TSC/CRS/LPTIM absent).
Gates (flock, LTO=off, JOBS=1, single-threaded): finalboards2
5/5; area rcc30/exti17/rtc23/g071seats5/gpio19/finalboards1 16/
m33prove2 8 PASS; full lib 1419 pass / 0 fail / 1 ign. Both
wasm targets rebuilt (flock, wasm-opt -O4; web c278bfee…, pkg
bf3d6142…), 49 SVDs backup/restore byte-identical, vendor
v301->v302 re-checked at bump (9 refs/4 files), test_versions
PASS @v302; node probe_boots/blinky_f407g/m33/wb0flash/
stm32f4_api PASS. Residuals: DMA rows ⚠️ (F1 flip engagement
pinned, no MEM2MEM transfer pin this lane); L052 COMP in
SYSCFG_COMP and U031 COMP1 claim shapes census-only; C031 RTC
carries no BKP registers in SVD. Nothing committed (ban).

## 284. Final-boards matrix merge (parent): 49->53 columns, CRS row restored (2026-12-16)

Parent merge of lane-2 proposed columns (cells.md) into both matrix
blocks: L052/U031/C031/F103C8 appended (53 cols, checker 50 rows/0
bad, blocks byte-identical). F103C8 kept conservative per §152 twin
rule (USART ✅ on-clone blinky only; CB cells not transferred).
Merge incident repaired same-turn: the CRS row had been glued to
the end marker (parser-invisible) and dropped in the column merge;
restored from HEAD base cells (44) + judged tails (F427/F439/G030/
G070/L052 ⚠️ present-unproven — CRS SVD-omitted on
F427/F439/G030 per census but silicon-present; F410/U031/C031/
F103C8 N/A) and section-row padding rebuilt with space cells.
FEATURES prose: 44->53 board-record count + 9 Chips-table rows
(F427ZG/F439ZI/F410RB/G030C8/G070RB/L052/U031/C031/F103C8).
AGENTS head prose remains the diverged older copy (§226 note;
matrix block is the synced surface). Nothing committed (ban).

## 285. PX4 INVPC layer discriminated: SDIO TX DATAEND-before-DMA-TC pend order fixed (FMUv3 24M INVPC gone); restore-window residuals are chunk-phase (§272/§277 families) (2026-12-16)

Temp-ring census (scratch `.pw-scratch/px4invpc/`, ring reverted
before ship; FMUv3 @cad200k, invpcDiag path=2 depth=1 outer=SysTick):
the deterministic 24M INVPC is a pend-order defect, not stack
geometry. Exact sequence: SysTick handler in its restore epilogue
(PC 0x080052c2, doirq already returned, g_current_regs cleared) →
SDIO IRQ49 + DMA2S6 TC pend at the same tick boundary → SDIO nests
→ SDIO bx F1 tail-chains DMA69 → DMA doirq (global==0 path) swaps
ctx → crafted F9 thread-return with NestedActivation=2,
NONBASETHRDENA=0 → path-2 INVPC (DDI0403E B1.5.8; rsemu law
identical). Silicon TX (CMD24+DMA) wire order is DMA-TC (last FIFO
push) strictly before DATAEND (card accepted last bits+CRC); the
model latched DATAEND first because poll_data_done (tick/STA-read)
races the JS-boundary DMA drain. Cadence census: INVPC @22M
(cad20k) / @24M (cad200k) / clean to 60M (cad2M) pre-fix — chunk
phase decides order.

Fix (`sdio.rs` poll_data_done + `system.rs` mark_dma_completed +
`dma.rs` peri recording + `mod.rs` base registration): a DMA-armed
TX write latches DATAEND only after DMA evidence — live DCTRL DMAEN
(F4 bit3 / H7-class bit14, widened store mask 0x5F3F) or a staged
FIFO-port DMA transfer in the pending queue (`dma_pending_for_range`,
engine-agnostic) — released by the TC note (mark loop matches the
FIFO port; classic-DMA Write-stream peri recording added — it was
Read-only) or queue drain. DTIMEOUT stays ungated ahead of the
gate; RX untouched (silicon DATAEND may precede RX FIFO-backlog
TC). DMAEN must be read LIVE (PX4 toggles it clear in the DTEN
start write, re-sets mid-window; ring-proven — an arm-time latch
never engages). Pins `tx_dma_gate_defers_dataend_until_dma_tc` +
`tx_gate_scope_pio_and_timeout_ungated` (fail-pre verified by
construction: pre-fix DATAEND at window with no TC). Instance base
registered from_svd (slot.start); unregistered unit instances stay
ungated (base=0 legacy path).

Guest bars on shipped bytes: FMUv3 cad200k — 24M INVPC GONE (clean
past 40M; first fault now INVSTATE @46.4M: DMA nests in SysTick
restore window and its handler-stack descent from the IRQ-stack
top overwrites the outer frame's stacked-PC slot 0x200023c8 →
retpc 0x200024a0 — the §277 overlap shape with roles swapped).
FMUv6C unchanged @353.2M INVPC: re-censused shape differs — SDMMC2
(prio 0, BASEPRI-unmasked) nests in SysTick's restore epilogue
(PC 0x080202e2), its own doirq direct-switches with
NestedActivation=2 (no DMA chain needed); pend order is irrelevant
there (H7 guest DCTRL DMAEN never live at poll, gate inert), and
silicon has the identical latent window — avoided only by
wire-phase lock. Both residuals = chunk-quantized pend phase vs
wire time (the §277 "SDIO-nested variant" verdict stands for this
sub-shape); the owed fix is in-step wire-timed SDIO DMA/DATAEND
pend fidelity, not CPU entry accounting (take/return/chain all
ring-verified silicon-shaped).

Gates (flock, LTO=off, JOBS=1, single-threaded): sdio 19/19 (2 new
pins); invstate_nuttx 6/6, mspleak 4/4, precise_ 3/3, tz_ 38/38;
full lib 1421 pass / 0 fail / 1 ign. Both wasm targets rebuilt
(flock, wasm-opt -O4; web+pkg identical sha 91b592f0…), 49 SVDs
backup/restore byte-identical (aggregate f97f58bd…), vendor
v302->v303 re-checked at bump (9 refs), test_versions PASS;
node test_sdio_guest_roundtrip/test_blinky_f407g/test_m33/
test_n657_blinky PASS. S6 spot (oracle rebuilt): rand019/062 PASS
(fixed classes hold), rand111 DIFF = §248 baseline, zero new.
Master-list PX4 FMUv3/FMUv6C rows updated. Nothing committed (ban).

## 286. WB55 dual-core durable coverage landed (+ H745 node twin) (2026-12-16)

Census: WB55 dual-core had NO durable chain test — only a native
pin (`dualcore_ipcc_sharedmem_roundtrip`, cpu/tests.rs) and scratch
probes (fwhunt5d2 probe_dual, Flipper-shaped); the board matrix
covers CM4-only blinky_wb55. H745 dual was covered only via the
browser preset (test_browser.mjs h745_dual). New polling guest pair
modeled on firmware/h745_cm7|cm4: `firmware/wb55_dual_cm4`
(CPU1 @0x08000000, blinky_wb55 USART1 shape) takes HSEM sem0 as
COREID 0 (0x58001400 R0/CR key 0xA5C3), releases, IPCC-CH1 pings
CM0+ (0x58000C00 C1SCR 1<<16); `firmware/wb55_dual_cm0p`
(CPU2 @0x08080000, cortex-m0plus strict — `ldr sp` needed the
lo-reg mov sequence) increments shared word 41->42, takes HSEM
sem0 as COREID 1, clears CH1 + replies, releases, DONE=1. CM4
verifies SHARED/C2_SEEN/HS_RES_C2/DONE and prints WB55 DUAL PASS.
Harness `site/test_wb55_dual.mjs` (dualCore + m0Firmware @0x08080000
+ flash 0x100000, IRQ delivery off — guests poll; IRQ lines stay
the native pin's coverage): 10 checks PASS (dualCore effective,
marker, fault-free, shared words, both HSEM takes, cpu2Pc in
image). H745 twin `site/test_h745_dual.mjs` (existing h745_cm7/cm4
bins, core2Kind m4f @0x08100000, extra_ram SRAM1-3/AXI): HANDSHAKE
OK node-side, 5 checks PASS — browser preset retained. Both wired
append-only into the package.json `test` chain; make_firmware
entries x2 (597 firmwares). No Rust/model change, no rebuild;
vendor v303 (test_versions PASS), test_stm32f4_api +
test_blinky_f407g PASS. Scratch .pw-scratch/wbdual/. Nothing
committed (ban).

## 287. watchdogReboot GPIO snapshot poison fixed: driven-only restore (WB55 MicroPython census) (2026-12-16)

Lane fwhunt11b (MicroPython v1.29.0 NUCLEO_WB55 on own stm32wb55xx
map; slice `.pw-scratch/fwhunt11/b.md`, probes
`.pw-scratch/fwhunt11b/`). Discrimination: guest spun fault-free in
the LED-blink wait (poll fn 0x804bac8 = pin descriptor @0x0806224c →
GPIOC PC4 USRSW, mask 0x10) with live IDR bit4=0 despite guest-written
PUPDR pull-up (0x100). Native from-SVD pin
`wb55_gpioc_pullup_idr_discrimination` PASSes (IDR=0x12) and live
pre-boot periph_write also resolves (0x12) — but after ~23.6k inst
ALL ports' PUPDRs read 0 (full reset: guest SYSRESETREQ via
NVIC_SystemReset @0x080478e0, CSR SFTRSTF=1), and post-reset PC4
pull-up stayed dead. Root cause is a JS harness defect:
`watchdogReboot` (emulator.js) snapshot `gpio_read_input` (levels
only) for all 176 pins and restored EVERY pin via `gpio_set_input`,
marking undriven pins harness-driven at level 0 — PUPDR resolution
permanently skipped for them (input_driven mask; read_port_inner
pull loop). Fix: new packed export `gpio_input_snapshot(port)`
(low16 levels | high16 driven mask, `GpioPorts::input_snapshot` +
lib.rs) and emulator.js restore replays ONLY driven pins (old-wasm
fallback restores level-1 pins only). Pin
`input_snapshot_roundtrip_restores_only_driven_pins` (fail-pre by
construction: pre-fix restore word would carry spurious driven bits;
native pin + wb55 census pin green; gpio:: 9/9 under flock JOBS=1).
Both wasm targets rebuilt (flock, LTO=off, wasm-opt -O4; web
07e44939…, pkg 9a8b314c…), 49 SVDs backup/restore byte-identical,
vendor v303->v304 + emulator.js v71->v72 re-checked at bump (9+3
refs), test_versions PASS; test_blinky_f407g PASS. Guest progress on
v304: pull fix verified live (guest passes switch wait, boots to
`tl_sys_wait_ack: timeout` loop with 1M flash — the CPU2/FUS wall,
see slice; 512K harness flash also faults its bank2 memcpy @0x08080000
→ fault-dump SYSRESETREQ loop, harness-sizing note). Nothing
committed (ban).

## 288. F103C8 clone-transfer pins + CRS earn-out: L052 CRS ✅, F427/F439/G030/G070 CRS ⚠️→N/A (§284 cells closed) (2026-12-16)

Scratch `.pw-scratch/crsclone/` (module.rs source + svdbak/). Test-only
module `crsclone_tests` (5 pins PASS single-threaded under flock) +
one runtime seat fix.

(1) F103C8: the C8 record reuses stm32f103cb.svd verbatim
(site/boards.js stm32f103c8.svd = 'stm32f103cb.svd'; flash_size 64K
is the only record-level difference), so Peripherals::from_svd on
that file IS the clone record's exact map construction — pins driven
through it are chip-specific to the C8 map (not a CB-column transfer;
the superset-SVD silicon the C8 lacks — DAC/ETH/ADC3 — stays N/A as
already judged). Pins: `f103c8_clone_map_datapaths` (GPIOA F1 CRL PA5
+ CRH PA8 nibbles/ODR/BSRR/BRR, EXTI IMR/RTSR/SWIER→PR+w1c, IWDG KR
gating+SR, WWDG CR, TIM3 prescaled compare CC1IF, ADC1 classic
EOC+DR, RTC F1 PRL=10000→CNTL=2, DMA1 CH1 MEM2MEM→TCIF1+IRQ11, CRC32
vector), `f103c8_clone_map_transfers` (SPI1 MFRC regfile, SD-over-SPI
CMD0/55/41/17 byte-exact 512B, I2C1 classic regfile write+read exact,
USB F1 SETUP smoke at PMA+0x400 with bus readback at +0x440, CAN1
bxCAN filter-accept + LBKM loopback TXOK/self-delivery),
`f103c8_clone_flash_f1_page_erase` (KEYR unlock, PER queues the 1KB
page containing AR, confirm drops BSY/sets EOP, out-of-range AR
PGERR+no-queue). All 12 ⚠️ rows flipped ✅ (checker 53 cols/50 rows
0 bad; F103C8 OK=13 WARN=0; FEATURES+AGENTS blocks byte-identical).

(2) CRS census (brief's "F4 CRS @0x40024000" premise disproven):
F427/F439 have NO CRS silicon — STM32F439 datasheet Table 13 maps
0x40024000 to BKPSRAM; CMSIS stm32f427xx/f439xx.h define no
CRS_TypeDef/CRS_BASE (AHB1 bit12 = CRCEN, CRCRST = CRC reset;
RM0090 has no CRS chapter — F4 has no HSI48). G030/G070 likewise:
no HSI48/CRRCR/USB in CMSIS (contrast G0B1: CRS_BASE @APB+0x6C00 +
RCC_HSI48_SUPPORT), §281 already pinned no-HSI48. No explicit slots
added (SPI456 precedent requires RM-listed silicon; here the
address is other silicon's). Cells ⚠️→N/A for F427ZG/F439ZI/G030C8/
G070RB, backed by census pin `crs_absent_on_f427_f439_g030_g070_maps`
(no Crs instance on any of the four from_svd maps).
L052 CRS is real (SVD block @0x40006C00, CR/CFGR/ISR/ICR standard
seats) but the SVD lists no interrupt → model defaulted to WB55
seat 42. Fix: device-gated (STM32L052) CMSIS seat RCC_CRS_IRQn=4
override in the CRS from_svd block (fail-pre verified: pin red at
irq_pending(4) pre-fix). Pin `l052_crs_swsync_fecap_through_map`:
CFGR reset/mask, SWSYNC→SYNCOKF/ESYNCF/FECAP=RELOAD, pends 4 not
42, ICR clears. L052 CRS ⚠️→✅.

Gates (flock, LTO=off, JOBS=1, single-threaded): crsclone 5/5;
crs 15/15, finalboards 28/28, f1_ 42/42, g4seats 5/5; full lib
1437 pass / 1 fail (adc h7_clk_div, solo-green = concurrent adc
lane's uncommitted delta, zero in crs/mod.rs paths) / 1 ign. Both
wasm targets rebuilt (flock, wasm-opt -O4; web 1c75093c…, pkg
185ee9c7…), 49 SVDs backup/restore byte-identical, vendor v304->v305
re-checked at bump (9 refs/4 files), test_versions PASS @v305; node
test_blinky_f407g/test_finalboards1/test_m33/test_stm32f4_api
(exit 0)/test_wb0flash PASS on v305 bytes. Matrix: checker 50 rows
/ 0 bad, FEATURES==AGENTS blocks identical (a concurrent lane's
L052/U031/C031 flips landed mid-lane in other rows — identity
re-verified at close). Nothing committed (ban).

## 289. Yellow-proof wave 3: L052/U031/C031 columns closed (2026-12-16)

All remaining ⚠️ cells earned or census-corrected (L052 19: 18 flips
here + CRS ✅ by §288; U031 17; C031 11; checker 53 cols/50 rows
0 bad, remainder WARN=0 for all three; FEATURES+AGENTS blocks
byte-identical after assert-guarded flips). Test-only module
`finalboards2b_tests` (7 pins, peripherals/mod.rs EOF append):
I2C wb-layout regfile write/read round-trip + SPI1 MFRC transfer +
SD-over-SPI CMD0/55/41/17 byte-exact (all 3, own seats); TIM
PSC+1 prescaler exact + wrap UIF pend (L052/U031 TIM2 IRQ15, C031
TIM3 IRQ16); ADC new-layout EOC+DR override (all); DAC1 TEN/SWTRIG
(L052/U031); CRC32 vector (all); FLASH (U031/C031 G4 seats KEYR@8/
CR@0x14 lock sequencing + ACR reset 0x40600 seeded; L052 L0 seats);
RTC calendar tick + BKP (L052 canonical INIT/TR advance + BKP0R/
BKP4R; U031/C031 G0 ICSR/SSR/CR seats + SSR/TR tick, U031 TAMP
BKP0R/BKP8R, C031 no-BKP census asserted); RNG seeded drain
(L052/U031); DMA1 CH1 MEM2MEM stage→TC IRQ9 (all — §283 deferral
closed) + DMAMUX C1CR/RG1CR stores (U031/C031); L052 USB F1-style
SETUP/IN at PMA+0x400, SPI1 classic I2S capture (§275 shape),
FIREWALL masks, COMP L0 compares, digitless LPTIM IRQ13, TSC IRQ8;
U031 VREFBUF through bus, OPAMP CSR/OTR masks, COMP U0 compares,
LPTIM1 IRQ17, TSC IRQ21; C031 SPI1 I2S capture. L052 USB OTG FS
⚠️→N/A census correction (no DWC2 block in stm32l052.svd; USB_FS
is CNTR/ISTR/PMA silicon — WB55/F103CB row judgment).

Eight model defects fixed (fail-pre verified: 5/7 pins red pre-fix
at exactly these seats, 2 green):
(1) firewall.rs claim missed the L052 SVD's mixed-case "Firewall"
spelling (sole in census) — masked stores read 0 pre-fix.
(2) i2c.rs `i2c_irqs` had no "I2C" arm: C031's bare-named sole I2C
never claimed as I2c (ADDR dead). Added ("I2C" → (23,23) combined
vector per its SVD/CMSIS).
(3) mod.rs DMA seat parse keyed ctrl token on the block name:
C031's block is "DMA" but its interrupts carry DMA1 tokens —
TC never pended. Added DMA→DMA1 token fallback (WB0 exact-name
arm unchanged).
(4) mod.rs G4 FLASH detector keyed FLASH_PDKEYR only: U0/C0 FLASH
(KEYR@8, no PDKEYR) ran canonical seats (CR read 0). Extended
with FLASH_KEYR+FLASH_CR arm (F4 bare names + "Flash"-named H7/WB
blocks excluded by construction).
(5) mod.rs LPTIM override excluded digitless blocks outright:
L052's digitless LPTIM pended the F413 CMSIS default 97, not its
SVD LPTIM1=13. Admitted when the interrupt name itself says
LPTIM (F413's misfiled I2C3_* entries stay excluded).
(6) comp.rs/mod.rs: U031's block is named "COMP1" — never claimed
as Comp (Comp::new "COMP" only; "COMP1" fell to CompH7's name arm
but its SR/CFGR register shapes don't match either). Claimed as
Comp at the 0x40010200 base (H7 COMP1 @0x58003800 untouched) +
new u0_layout flip (BLANKSEL-keyed detector) with U0 pin tables
from stm32u0xx_ll_comp.h (COMP1 plus PC5/PB2/PA1/PA9/PC6, COMP2
PB4/PB6/PA3/PD10; minus DAC1@4, IO@5..9; EXTI 17/18).
(7) syscfg.rs/mod.rs: SYSCFG_COMP name alone fired the F0 packed-
word flip on L052, whose COMP1_CSR@0x18/COMP2_CSR@0x1C are
full-word L0 registers. F0 detector now keys on the COMP_CSR
register; new l0_layout decode (COMP1 plus fixed PA1, minus
INNSEL 0=VREFINT/1=PA0/2=DAC1/3=DAC2; COMP2 INPSEL/INNSEL tables
per stm32l0xx_ll_comp.h; VALUE@30, POL@15, LOCK@31).
(8) flash.rs/mod.rs: L052 "Flash" ran the F4 seat map (KEYR@4 =
PECR on silicon). New l0_layout keyed on PEKEYR (L052-unique in
census): ACR@0 mask 0x7F, PECR@4 locks compose (reset 0x7),
PDKEYR/PEKEYR/PRGKEYR/OPTKEYR key sequences (stm32l0xx_hal_flash.h
values) clear pd/flash/prg/opt locks, SR@0x18 translated
(READY@3 idle), OPTR@0x1C SVD-reset-seeded + OPTLOCK-gated.

Residuals (documented stores): L0 FLASH PECR.ERASE/PROG page
programming (mode bits store; CR-driven erase queues are F4/L4
law); L0 COMP window-mode + EXTI delivery (F0 evaluate precedent);
U0 COMP2 EXTI line 18 by ITLINE12 pair law (COMP1→17 is
CMSIS-verified in stm32u031xx.h); DMAMUX shared-model masks are
narrower than U0/C0 SVD fields at SYNC_ID[4:3] (and C031
DMAREQ_ID[6]) — pins assert the silicon-defined intersection;
OPAMP L4-mode CSR mask wider than the U031 SVD field set at
reserved bits 6/7/11 (defined-field asserts only).

Gates (flock, LTO=off, JOBS=1, single-threaded): finalboards2b
7/7 (fail-pre 5 red → green; re-verified 7/7 on the closing tree);
area filters (comp/syscfg/flash/firewall/i2c/lptim/dma 138/138;
finalboards/crsclone/seatfix2/g4seats/h7prove3/crc/rng/rtc 78/78);
full lib 1436 pass / 2 fail / 1 ign — both fails concurrent-lane
transients solo-green (sdio_tx_dma §285 pin full-order flake,
adc h7_clk_div under the adc lane's uncommitted WIP), zero in
this lane's paths. Both wasm targets rebuilt (flock, wasm-opt -O4;
web 1c75093c…, pkg f8c6804f… at this lane's build; concurrent
lanes subsequently bumped vendor literals to v306 on the same
shared tree — fixes included either way), 49 SVDs backup/restore
byte-identical, test_versions PASS @v306; node test_blinky_f407g/
test_component_i2cregfile/test_periph_mock_consumer (394) PASS on
v306 bytes. Matrix: L052 OK=20/WARN=0, U031 OK=19/WARN=0, C031
OK=13/WARN=0 (checker 50 rows/0 bad; FEATURES+AGENTS blocks
identical). Scratch .pw-scratch/finalboards2b/. Nothing committed (ban).

## 290. Pixhawk6X EP1-console residual closed: EP2 probe artifact + H7 ADC clk_div seat defect (fwhunt11 lane C) (2026-12-16)

Slice `.pw-scratch/fwhunt11/c.md`; probes `.pw-scratch/ardep1/`
(corrected ardufine probe: EP2 saved, PC histogram, OTG2 census,
MAVLink2 heartbeat injection). Vendor v303 start -> v308 close.

(1) PROBE ARTIFACT: the guest CDC bulk-IN endpoint is EP2 (0x82);
EP1 (0x81) is interrupt-IN. The ardufine probe discarded EP2 bytes,
so every §252/§265 "EP1 0B" record is really "EP2 discarded" — the
§239 fwhunt5a probe appended EP2 into its EP1 file, hence the banner
there. Enumeration byte-identical everywhere; OTG2 EP2 IN path
(FIFO->staged->take_in) completes at all cadences. No USB model
defect (hypotheses a/d dead).
(2) Post-banner EP2 = MAVLink2 (hypothesis c dead): with GCS
heartbeats injected from 270M inst, EP2 grows 128->199 B: the
expected absent-IOMCU CRC diag text + one MAVLink2 HEARTBEAT frame
(fd 09 .. sys1/comp1 msgid0, seq0 — SERIAL0_PROTOCOL default
MAVLink2 on the CDC data endpoint; banner precedes any injection).
(3) MODEL DEFECT FIXED (hypothesis b): cad100/cad1000 starved in
AnalogIn::adccallback (~85% PC samples, DIEPTSIZ2 never armed).
`refresh_clk_div` read PRESC/PPRE2 from F4-absolute seats
(0x40012304/0x40023808) — bare 0 on H7 — pinning clk_div=2 while
silicon runs PRESCxAPB2div; conversions ~8x too fast, ADC DMA TC
re-pended every JS drain at fine cadence (cad20000 masked it by
quantization). Fix: new-layout branch reads PRESC from the paired
AdcCommon CCR (RM0433 [21:18] table, [17:16] fallback) and the APB2
divider via new `Rcc::apb2_pre_div` (H7: D1CFGR D1CPRE x D2CFGR
D2PPRE2 SVD seats — CFGR1 is verbatim-stored, never canonicalized,
so apb2_freq reads reset bits on H7; guest stall dump: CCR=0
PRESC=/1, D1CFGR=0x48 D1CPRE=/1, D2CFGR=0x440 D2PPRE2=/4).
Pin `h7_clk_div_scales_with_presc_and_ppre2` (fail-pre verified
twice: pre-fix EOC at +100cy; neutralization red) + adc:: 19/19,
rcc:: 20/20 (flock, LTO=off, JOBS=1). Both targets rebuilt
(identical sha e647df1e...), 49 SVDs backup/restore byte-identical,
vendor 307->308 re-checked, test_versions PASS; node
blinky_f407g/component_adc/adc_injected/m33 PASS.
Guest bars on v308: cad20000 banner EP2 @246M + MAVLink heartbeat;
cad1000 banner @273M (pre-fix: never in 400M); cad100 banner @279M
full 128B, idle-dominated census (pre-fix: 0B, callback-flooded).
Residuals: classic-layout SMP/channel decode in start_conversion
(not load-bearing for this guest — SQ1 lands code0 either way);
cad10/cad1 share the mechanism, not re-run. Nothing committed (ban).

## 291. DMA MemCopy flash-source zero-fill fixed; CubeF4 HAL examples x3 PASS (fwhunt11 lane B7) (2026-12-16)

Slice `.pw-scratch/fwhunt11/b.md`; probes/builds
`.pw-scratch/fwhunt11b/` (probe_cube.mjs, build_cube.sh, build/).
CubeF4 cloned shallow to ~/fwhunt11_assets/b/cubef4 (+ submodules
CMSIS-Device-F4, HAL driver, BSP Discovery/EVAL, stmpe811/Common
Components). Three Discovery/EVAL examples built with xPack gcc
14.2.1 from their STM32CubeIDE GCC projects (startup + .ld +
sysmem/syscalls; no example source patches — submodule init only,
plus explicit stm32f4xx_hal.c in the HAL glob):
- DMA_FLASHToRAM (STM32F4-Discovery): FAIL pre-fix — TC callback
  fired (LED4 PD12 on) but aDST_Buffer stayed zero.
- GPIO_EXTI (Discovery): PASS (PA0 falling edge toggles PD12-15
  0x0->0xF->0x0; rising edge inert, falling-only config).
- UART_Printf (STM324xG_EVAL, USART3 PC10/11): PASS (full printf
  banner over USART3).
All on own stm32f407 map (1M/128K+CCM64K harness sizing per the
VG/IG linker scripts).

MODEL DEFECT FIXED: classic DMA2 mem2mem with a FLASH source
(Cube's canonical DMA_FLASHToRAM shape) completed with TC but
zero-filled the destination — the MemCopy drain in
`service_sync_dma` reads sources via `read_ram_byte` (RAM-only
view: flash addresses returned 0). Fix (cpu/mem.rs): flash arm in
`read_ram_byte` via `flash_range` (boot alias + F7 ITCM alias ride
along; wb0_otp precedence kept; GTZC judge upstream unchanged;
QSPI/FMC-window DMA sources remain the RAM-view 0 residual — JS
mirror gatherMem via wuc.mem_read already reads them, noted
divergence). Pin `dma2_mem2mem_flash_source_lands_bytes`
(cpu/tests.rs; fail-pre verified dst=0x0 with NDTR consumed —
note F4 stream regs sit at +0x10 past the global header) PASS
post-fix; dma filter 128 pass / 2 solo-green order flakes
(sdio_tx_dma, adc_dr_pacing — both solo PASS); full lib 1438
pass / 1 fail (same adc_dr full-order flake, solo PASS) / 1 ign.
Both wasm targets rebuilt (flock, LTO=off, wasm-opt -O4), 49 SVDs
backup/restore byte-identical, vendor v308->v309 re-checked at
bump (9 refs), test_versions PASS; node CUBE-DMA PASS (LED4 +
32/32 words byte-exact vs flash source), CUBE-EXTI/UART PASS,
test_blinky_f407g PASS on v309 bytes.
WB55 MicroPython half of this lane: see §287 (watchdog snapshot
fix, landed); remaining wall = CPU2 FUS (tl_sys_wait_ack loop,
1M-flash harness) — faithful guest law in slice.
Nothing committed (ban).

## 292. SDIO TX in-step wire-timed pend fidelity landed (§285 owed fix); H7 CLKDIV law (2026-12-16)

Census (`.pw-scratch/sdiophase/CENSUS.md`): SDIO TX DMA completions
drained only in JS `wProcessDma` at step end (after `cpu.step(n)` +
tick), so DMA TC and DATAEND pends quantized to the host chunk
boundary instead of wire time — the §285 residuals (FMUv3 INVSTATE
@46.4M, FMUv6C INVPC @353.2M, both restore-window nestings under
chunk-quantized phase; CPU take/return/chain ring-verified
silicon-shaped). The Rust memory-owner drain (`service_sync_dma`,
already in-step for MemCopy + I2C RX §262) never touched SDIO.

Fix: slot-typed wire-window state on the Sdio instance
(`tx_dma_ready_state`: 0 hold / 1 window-elapsed / 2 legacy
not-armed-or-timed-out, DTIMEOUT arm mirrored exactly) +
`Peripherals::sdio_fifo_tx_state_at` / `sdio_tx_dma_due` /
`sdio_poll_data_done_at` / `sdio_next_tx_due_at`; a plain
Write-direction FIFO transfer drains in `service_sync_dma` when due
(GTZC-judged gather, PSIZE FIFO beats, `mark_dma_completed` TC pend,
then the instance DATAEND poll — silicon order TC -> DATAEND at the
same instruction boundary), triggered from the Cpu::run loop-top and
the every-16-insns cross-boundary via the `SDIO_DMA_NEXT_DUE` hint
atomic (fetch_min at CMD arm / DTEN restart / FIFO queue, recomputed
after each drain pass; reset in `reset_runtime_state`). JS mirror:
`sdio_tx_dma_ready_at` gate in wProcessDma holds state-0 TX transfers
(it cannot TC early again) and drains state>=1 as fallback for TB /
deliver-off slices. RX untouched (JS drain; §285 RX order law);
descriptor/packed shapes stay JS-drained via state 1.
Second defect on the same path: H7 wire windows used the F4 divider
law — new `clk_div()` (H7-class: SDMMC_CK = SDMMCCLK/(2*CLKDIV),
CLKDIV=0 -> 1, SVD [9:0] census; F4 unchanged) at data_cost /
poll_data_done / slot-empty timeout / ready-state.
Pins (fail-pre verified by neutralization, logs in scratch):
`sdio_tx_dma_drains_in_step_at_wire_window` (cpu/tests: deferred
DMA2S6-shaped TX staged pre-CMD24, a plain Cpu::run spin crossing
the window pends IRQ69 ISPR + latches DATAEND field + commits the
card block with no JS/tick/STA-read; neutralized predicate leaves
ISPR clear) + `h7_clkdiv_window_uses_twice_field_law` (sdio.rs:
CLKDIV=4 holds at +25000, releases by +34000; F4-law neutralization
releases early). §285 pins (`tx_dma_gate_*`) green unchanged.

Guest bars on shipped bytes (vendor v310): FMUv3 cad200k — 46.4M
INVSTATE GONE (clean to 600M fault-null, no panic mark; pre-fix
panic dump @46.4M). mkfs still silent: fine-cadence (2000) census
shows an `irq_unexpectedisr.c:54` assert @~108M (zero frame) and
only 730 sampled CMD changes/~89M inst post-formatting (silent
sector wait) — next layer, not this mechanism. FMUv6C cad200k —
in-step drain ENGAGES for SDMMC2 (census: zero JS-drained FIFO
transfers on the armed build; neutralized-arm build still faults
in the same 197.2M chunk — the mark is step-granular) but the
INVSTATE-family panic persists in that chunk (was 353.2M):
residual = model wire-duration phase (kernel-clock/SDMMC_CK ratio
is an estimate; CLKDIV law now exact) vs silicon lock over ~10^2
sectors. Gates (flock, LTO=off, JOBS=1, single-threaded): sdio
20/20 + new pins; dma 129/129; full lib 1441 pass / 1 fail
(`adc_dr_completion_paces_on_staged_samples`, solo PASS =
documented §291 full-order flake class) / 1 ign. Both wasm targets
rebuilt (flock, wasm-opt -O4; identical sha 76575662…), 49 SVDs
backup/restore byte-identical, vendor ?v=309->310 re-checked at
bump (9 refs), test_versions PASS; node test_sdio_guest_roundtrip +
board-matrix filtered (gap10_sdio + comprehensive/f429) 12/0 +
test_blinky_f407g PASS. S6 spot (oracle rebuilt): rand019/rand062
PASS (fixed classes hold). Master-list PX4 FMUv3/FMUv6C rows
updated. Nothing committed (ban).

## 293. BF G474 enumeration + Zephyr H745 shell PASS: USB CTR LP routing + HSEM RLR CM7 stamp (fwhunt11 lane A7) (2026-12-16)

Slice `.pw-scratch/fwhunt11/a.md`; probes `.pw-scratch/fwhunt11a/`
(diag_g474_usb{,2}/cli3/delay/buses/wp/struct census + logs,
probe_bf_g474_cli, probe_zephyr_h745 + diag_zephyr_h745).
Vendor v303 at start → v311 at close (concurrent §288–§292 bumps;
re-checked at bump).

(1) BF 2026.12.2 STM32G474 unified (asset exists; own
stm32g474 map, F1-style USB @0x40005C00): enumeration completes
after fix (2) — cfg9/cfgFull/getLineCoding byte-sane, EP1 armed,
USB_LP handler (IPSR=36) proven consuming CDC OUT '#'. CLI banner
NOT reached in 2B inst fault-free: guest loops in an init
delay(25) retry (callers 0x8059d8c/0x8059e00 alternating, RAM
config word [0x20005ed8+636] bits16/17 stuck 0, device list NULL)
with zero SPI-DR/I2C-TXDR writes in a 200M-inst watchpoint
census — faithful-wall candidate, no peer fitted (no bus traffic
to fit against); flag identity (failureMode vs device-wait) is
the next lane's symbol build.

(2) MODEL DEFECT FIXED — F1 USB CTR routing (usb_wb.rs): all CTR
events routed HP-only (CTRM-gated), LP carried no CTR term.
BF-on-G474 enabled only USB_LP: ISPR19 pended with ISER19=0,
handler dead, SETUP never answered (PMA/ISTR themselves correct).
Law (RM0440 §45 endpoint-dedicated condition + rsemu usbfs):
generic CTR rides LP for every endpoint (CTRM-gated); HP is
iso/double-buffered-bulk CTR only, CTRM-independent. Fix +
mod.rs `USB_FS_device` census name widening (seats 19/20 explicit).
Pin `ctr_routing_ep0_to_lp_priority_eps_also_hp` (fail-pre red at
LP assert; era pin asserting HP-for-EP0 corrected to LP).

(3) Zephyr 4.3.0 nucleo_h745zi_q/stm32h745xx/m7 shell PASS on own
stm32h745 map (CM7 only, USART3): uart:~$ + help + version 4.3.0.
Pre-fix halt @7.47M: `z_stm32_hsem_lock` (RCC semid 3) exhausted
0x100000 retries → k_panic (stacked PC 0x80064a8). Root cause:
HSEM RLR read-lock stamped hardcoded WB55 CM4 (4,0)=0x80000400;
LL_HSEM_1StepLock on CM7 polls RLRn==0x80000300. Fix: per-instance
`Hsem.rlr_coreid` (default 4 WB55; mod.rs flips H7 base
0x58026400 to CM7=3). Pins `rlr_stamp_coreid_is_per_instance` +
`h745_hsem_rlr_stamps_cm7_through_map` (fail-pre E0599 + map red).
Residual: single stamp per instance (no executing-core tag —
H745 CM4-core2 RLR reads would stamp CM7; WB55 CM0+ note class).

Gates (flock, LTO=off, JOBS=1): usb_wb 10/10, hsem 8/8; full lib
1441/1/1 (adc_dr pacing solo-green §291 flake class, zero in
this lane's paths). Both wasm targets rebuilt (identical sha
76575662…, §292 merged rebuild same bytes), 49 SVDs
backup/restore byte-identical (f97f58bd…), vendor v310->v311
re-checked (9 refs), test_versions PASS; node blinky PASS.
Nothing committed (ban).

## 294. pace=2 verification under loaded host: gate-drop secondary, host-bound primary; no fix landed (2026-12-16)

Measurement-only lane (scratch `.pw-scratch/pace2x/REPORT.md` + logs +
A/B diffs; no product code touched — verified no pace2x markers in
site/emu-worker.js/app.js; no rebuild, no commit). Quiet-host wait
abandoned by user directive mid-lane: measured under load1 8.4–14.7,
powersave, vendor v311, system Chrome 154 (§234 probe recipe).

Per-chip (loop-stopped ceiling best-of-5×3 / pace1 / pace2 ratios,
2 rounds): F407 ceil 684.9/694.4 MIPS (204% of 336M pace2 target),
pace1 1.005/1.342†, pace2 0.729/0.607; F401 ceil 34.1/34.5 (20% of
168M), pace2 0.112/0.188; F411 ceil 22.1/34.3, pace2 0.100/0.142;
F429 ceil 34.2/32.6, pace2 0.082/0.051 († transition-overshoot class
§234). F401/F411/F429 ceilings ≪ pace2 targets → host-bound (loaded);
their pace2 % are the low-end-device 2× numbers per directive.

F407 gate discrimination (instrumented scratch workers, per-burst
paceCap/exec/exit-reason diag): CTL product gate — paceCap pinned
exactly at the 2×frameBudget cap (11.20M) every burst, wallExit
92/113, inst/burst 7.24M, pace2 0.40–0.73. Cap 8× — pace2 0.73–0.83
(11.28M/burst). Cap32×+WALL120ms+STEPS512 — paceExit 0/42 (gate never
binds) yet pace2 0.838: bursts wall-die at sustained ~278 MIPS
in-burst rate with worker duty ~100% (start-gap≈exec) — sustained
capacity under contention < 336M target; loop-stopped best-of
ceiling (685–806M) overstates sustained live capacity. Mechanism:
emu-worker.js:312 backlog-drop discards allowance after >33ms tick
stalls (page depth-2 pipeline jitter under load) = proven secondary
loss (0.40→0.83 diag runs); host contention is the primary binder.
Pace1 intact in all arms (0.989–1.008 diag; 1.005 main run).
Verdict: pace2 not achieved under load on any chip; gate fix
candidate (backlog cap 2×→8×frameBudget, latency still bounded by
steps/wall) documented but NOT landed — brief's ≥98% A/B criterion
unmet in every arm (best 0.84); quiet-host retest is the settling
measurement (product gate measured pace2 ≈0.97 quiet-side, Dec-12
Speed). FEATURES #13 got a minimal dated addition. Nothing committed (ban).

## 295. CPU+RAM profile under representative workloads (65 s soaks, node harness) (2026-12-16)

Measurement-only lane (scratch `.pw-scratch/profile1/REPORT.md` + logs +
`profile.mjs`/`analyze.py`; no code changes, no rebuild, no commit).
Vendor v311 PASS at start/close, wasm sha 76575662… throughout. RAM gate
≥4 GiB MemAvailable polled before every run, one heavy process at a time.
Conditions FLAGGED: loadavg 6–11 (concurrent lanes), powersave, 16 cores;
CPU% = one core. `perf` NOT available — entry-point timing only:
`performance.now()` around `emu.step()`, `process.cpuUsage()` vs
`/proc/self/stat` ticks (agree), facade instCount deltas, `TB_DIAG=1`
`emu.tbDiag()` split (overlapping categories), burst sweep, BARE arm,
TB on/off arms. No finer interp hotspot split exists (inside wasm step).

| Workload (65 s) | Inst/s avg (range) | CPU% | VmRSS post-warmup | Binding constraint |
|---|---|---|---|---|
| idle blinky F407 interp | 189 M (133–258 M) | 98–100 | 169.8 plateau, slope ≈0 | wasm interpreter (stepFrac 0.993) |
| eth_http F407 interp | 22.6 M (17–27 M), 1225 rounds 0 fail | 98–101 | 198.8→144.0 step at t≈32, then flat | wasm interp poll loops (stepFrac 0.996) |
| usb_cdc echo (20k, recreate/cycle) | 17.0 M incl create/close, 43 cycles byte-exact | 99–100 | 173.3→169.5 step at t≈37, flat | wasm exec + per-cycle create/close |
| audio_play F407 interp | 18.2 M (14–25 M), 87.2 M samples nz 99.2% | 99–100 | 250.1 plateau from t36 | wasm exec (stepFrac 0.989) |
| matrix comprehensive/f429 (single) | 3.1 M inst, 31 iters, 165 ms stepping | n/a | 147.6→212.4 warmup | create ~0.1 s dominates |

Discriminators: idle STEP 2k/100k-BARE/1M = 144/198/230 MIPS (per-step JS
entry+device-service ~5% at 2k, negligible outside-step glue at ≥100k);
idle TB = 421 MIPS avg (98.8% translated); eth TB 20 s = 221 MIPS, 3686
rounds vs 1225/65 s interp (10× at identical JS glue → interpreter-bound,
not glue-bound). TB_DIAG top (eth 20 s, overlapping): probeNs 9.71 s ⊃
execNs 8.77 s (712k exec calls) + interpNs 7.94 s; deviceCalls 182,749
(1/24k inst); build/meta/read ≤83 ms. Idle TB: exec 68% + interp 22% of
step time. USB burst sensitivity observed: 100k steps fail 24/24 cycles
(EP0 timeout), soak-faithful 20k passes — chunk-phase, mechanism open.

Create-only idle (12 s hold, CPU 0.1–0.5%, baseline VmRSS 59.2 MB):
F407 VmRSS 145.5 MB / external 26.50 MB; H743 202.1 / 41.74; U585AI 205.2 /
80.30 — external scales with SVD census (≈0.35–0.4 MB/entry), released on
close (43 recreates flat, no per-create leak).

RAM suspects: none new. `uart_tx_len` control (eth 0→377,486 B, idle
→92,424 B, audio →17,627 B) with post-warmup RSS slopes ≈0 — §263 counter
fix holds under soak. Step-downs are arena release (eth −54.9 MB at t≈32);
audio external/arrayBuffers oscillate 31–59/7–35 MB on take churn with
cap probes bounded at 491,335/491,322 (§261). Warmup arena +60–90 MB in
first ~5 s of stepping, then flat in every workload. Nothing committed (ban).

## 296. Heavy real-firmware boot-to-marker speeds, loaded box (low-end proxy): ArduPilot/PYB11/OpenMV4/Klipper/eth (2026-12-16)

Measurement-only lane (scratch `.pw-scratch/speedbenchB/`: instrumented
copies of the hunt probes with wall stamps at markers — ArduPilot EP2
console scan patched in-wrapper only; no product code touched, no
rebuild, no commit). Vendor v311 PASS (`test_versions`) at start.
Per user directive the quiet-host gate was dropped mid-lane: all
numbers are **loaded-box (low-end-device proxy) figures, not quiet
ceilings** — load1 7.1–13.6 during runs (per-run below), powersave,
concurrent lanes on the box. Only the MemAvailable ≥4 GiB gate was
kept (polled before every run; starts 4.2–5.2 GiB) and one heavy
node process at a time. tb:false everywhere (hunt recipes verbatim).
Marker walls are probe-internal (t0 after createEmulator; external
wall incl. creation in summary.log is +0.21–0.47 s). Inst counts are
bit-identical across the two repeats of every firmware (deterministic
recipes); only wall/MIPS move with load. One aborted first attempt
(wrapper relative-path error, 8× instant rc=1, no firmware executed)
was fixed and re-run in full; nothing below comes from it.

| Firmware (recipe) | Marker inst | Wall r1 | Wall r2 | MIPS r1/r2 | load1 during (mean, 5 s samples) |
|---|---|---|---|---|---|
| ArduPilot Copter Pixhawk6X, cad20000 scaled-wait, STEP=20000 | enum done 1.70M | 0.203 s | 0.109 s | 8.4 / 15.6 | r1 11.17, r2 8.11 |
| ArduPilot | `Init ArduCopter V4.7.3` 245.94M | 12.792 s | 8.372 s | 19.23 / 29.38 | " |
| ArduPilot | EEPROM `done.` (erasing EEPROM…) 246.82M | 12.895 s | 8.434 s | 19.14 / 29.26 | " (400M-cap totals 24.6/16.8 s, 16.3/23.8 MIPS) |
| MicroPython PYBV11 v1.29.0, F405 own map, STEP=200 | USB enum done 8.528M | 1.105 s | 0.974 s | 7.72 / 8.76 | r1 7.96, r2 7.25 |
| PYBV11 | REPL banner + `>>>` 8.530M | 1.107 s | 0.976 s | 7.72 / 8.75 | " |
| PYBV11 | `print(40+2)` → `42` 8.590M | 1.114 s | 0.982 s | 7.71 / 8.75 | " (enum→42 = 62,000 inst, 9/8 ms; print sent at REPL entry, banner flushes on it) |
| OpenMV4, H743 own map, STEP=2000 | USB enum done 4.299M | 2.246 s | 1.842 s | 1.91 / 2.33 | r1 7.55, r2 7.55 |
| OpenMV4 | banner `OPENMV4 with STM32H743` + `>>>` 4.458M | 2.308 s | 1.897 s | 1.93 / 2.35 | " |
| OpenMV4 | `print(40+2)` → `42` 9.375M | 6.893 s | 4.723 s | 1.36 / 1.98 | " (first-print→42 = 2.838M inst, 2.371/1.620 s incl. the probe's mandated 4000-step CR/print/resend spacing) |
| Klipper STM32F407 identify, STEP=2000 reuse seq | first identify resp @6,003 inst · complete dict 24.385M | 4.709 s | 4.176 s | 5.18 / 5.84 | r1 7.87, r2 7.87 |
| eth_http F407 netsim, unpaced default step (control) | 30 s sustained window after 2-round warmup (2.70M inst) | 380 rounds, 12.67 r/s, 15.22 MIPS | 435 rounds, 14.50 r/s, 17.43 MIPS | — | r1 start 7.96 → end 13.21; r2 12.94 → 13.64 |

Klipper detail: probe RESULT complete=true dictOk=true (inflated dict
contains `Klipper`/`commands`), idresp=104, ack=112, resyncs=108,
dictBytes=4127 (the compressed store the probe counts; the inflated
identify text length is not logged by probe4 — §242's identical
24.4M-inst reuse completion cross-checks the shape). All four guests
PASS their own checks fault-free in both repeats (ArduPilot reaches
400M cap fault=null past its markers; PYBV11/OpenMV4/Klipper complete).

Reading the MIPS column: these are recipe-shaped boot-to-marker wall
rates, not interpreter ceilings — STEP chunk size and mandated host
waits dominate several (PYBV11 200-inst steps; OpenMV4's thousands of
paced steps before print; ArduPilot cad20000 host-gap scaling; Klipper
128,624 slices for 24.4M counted inst). Quiet-host ceilings live in
§295 (idle interp 189 MIPS, TB 421 MIPS; eth_http interp 22.6 MIPS /
18.8 r/s there vs 15.2–17.4 MIPS / 12.7–14.5 r/s here — same bracket
under higher load) and §234 (page eth ~72 rounds/s). Nothing committed (ban).

## 297. Pace backlog-cap fix landed: 2x->8x frameBudget in worker + legacy gates (2026-12-16)

Lands the §294 gate-fix candidate (scratch `.pw-scratch/pacecap/`:
pre-edit backups, slope logs cap8.log/cap2.log, instrumented
diag_cap8.log/diag_cap2.log). Census: exactly two mirrored gates —
`site/emu-worker.js` burst() and the legacy main-thread loop in
`site/app.js` ("Legacy pace gate (mirrors the worker burst gate)");
doom-worker's backlog drop is the DOOM game's own stepper, not the
STM32 pace gate, untouched.

Change (JS only, no rebuild): `PACE_BACKLOG_FRAMES = 8` const in
emu-worker.js (was `frameBudget * 2` literal at :312, now :321) +
legacy mirror `fb * 8` (app.js:1094), both with the §294 rationale
comment. Version stamps per pattern: emu-worker.js ?v=92->93
(app.js Worker URL), app.js ?v=156->157 (console.html script);
test_versions PASS (22 refs/11 groups; vendor v312 by a concurrent
lane mid-lane, __doomVer 256 — JS-only change rides no vendor bump).

Cap choice (8x, smallest tested that recovers the loss): §294 diag
cap2 pace2 0.40-0.73, cap8 0.73-0.83, gate-fully-unleashed (cap32 +
WALL120 + STEPS512) 0.838 — 8x recovers ~all recoverable loss; no
4x arm was measured and a smaller cap reintroduces discard after
~66 ms stalls, so 8x stands on the measured curve.

Latency bound (analytic, verified against the burst loop): retained
backlog is VIRTUAL time only (allowance never ahead of
paceI0 + elapsed*clock*pace). Any single burst still stops at
BURST_STEPS=128 (12.8M inst at 100k/step) and WALL_BUDGET_MS=40
(checked per step; overshoot <= one 100k step, ~0.5 ms at the
~190-280 MIPS in-burst rates measured, ~5 ms at a 20 MIPS storm
crawl). Worst-case wall latency for a message/input queued behind
a burst is therefore unchanged (~40-45 ms class, the pre-existing
bound): added surcharge from the cap raise = 0 ms wall. The
virtual backlog ceiling rises from 2 frames (33 ms virtual at any
pace) to 8 frames (133 ms virtual — frameBudget scales with
paceMult, so 8/60 s at every pace); catch-up spreads over
subsequent bursts (at pace1 F407 the 22.4M allowance exceeds one
burst's 12.8M step cap, so >=2 bursts) and never executes ahead
of virtual target. Interactive latency bound intact by
construction, not by measurement luck.

Verification (page-side, system Chrome 154, §234/§294 probe_ab
recipe, F407 blinky, powersave, RAM >=4 GiB gate before each run;
conditions harsher than §294: load1 8->15 during slope runs and
13.6->26.5 during the cap2 diag run — sibling soak lanes §295/§296
concurrent; ceilings 365-538 MIPS vs §294's 685-694):

| Arm (instrumented diag) | pace1 ratio | pace2 ratio | pace2 paceCap/burst | pace2 inst/burst |
|---|---|---|---|---|
| cap8 (landed) | 1.001 / 0.985 | 0.577 / 0.511 | 38.2M / 37.4M (cap 44.8M, unconsumed) | 7.9M / 7.3M |
| cap2 (product pre-fix) | 0.893 / 1.391 (wrap/overshoot artifacts at load 21-26) | wrap-invalid / 0.582 | 11.20M / 11.20M (pinned exactly at cap) | 7.4M / 8.2M |

Readings: (1) pace1 contract intact under the new cap — 1.001/0.985
in band, diag accrual-limited (paceExit 295/301 + 212/224,
paceCap ~= consumed), matching §294's all-arms pace1 clause.
(2) The discard mechanism is gone: cap2 pins paceCap at exactly
11,200,000 every burst (the §294 CTL signature); cap8 allowance
accumulates unconsumed (wallExit-dominated) — allowance is no
longer thrown away. (3) Loaded pace2 SLOPES do not materially
improve this run (0.51-0.58 both arms, ceilings collapsed to
365-538 MIPS under load 8-26): the primary binder is host
sustained capacity, exactly §294's decomposition — the cap fix
removes the secondary software loss, it does not manufacture host
throughput. The >=0.80 loaded-slope expectation is therefore NOT
claimed; §294's own cap8 arm (0.73-0.83 at load 9-15, ceiling
685+) remains the recovery evidence, and a quiet-host slope
retest is still owed for the end-to-end number. Slope-only
(uninstrumented) A/B runs the same day (cap8 pace2 0.358/0.576,
cap2 0.574/0.788 at load 13-15) are not discriminating under storm
variance and are kept in scratch as the negative control for
that method; the diag paceCap pinning is the reliable signal.

Regressions: node test_blinky_f407g PASS (guest + slope runs on
both caps), test_tb_fetch PASS (17), test_stm32f4_api PASS
(exit 0), test_versions PASS @v312 after final restore. Process
note: the scratch A/B site copy was first made with hardlinks
(cp -al) and the diag patch briefly reached the product files
via the shared inodes; detected by grep, product restored from
pre-edit backups, links broken (separate inodes verified),
cap fix re-applied, diag count in product = 0 re-verified.
FEATURES #13 got a minimal dated clause (mechanism gone, slopes
still host-bound). Nothing committed (ban).

## 298. MP NUCLEO_F411RE + Espruino F411RE/L496G PASS: L496 CRRCR HSI48 census defect fixed (fwhunt12 lane B8) (2026-12-16)

Slice `.pw-scratch/fwhunt12/b.md`; probes `.pw-scratch/fwhunt12b/`
(probe_mp_f411re, probe_espruino_uart2 copy, diag_l496 + logs);
assets `~/fwhunt12_assets/b/`. Vendor v311 at start → v312 at close
(test_versions PASS both).

(1) MicroPython NUCLEO_F411RE v1.29.0 PASS on own stm32f411 map:
micropython.org census confirms `NUCLEO_F411RE-20260824-v1.29.0.dfu`
exists (299,949 B; 2 DFU elements 0x08000000+1080 / 0x08020000+298552).
REPL = USART2 ST-LINK VCP (USB core never enabled); banner +
`print(40+2)=42` fault-free @8.04M inst.
(2) Espruino 2v29 census (zip tree in hunt10 assets): STM32 .bins are
Pico (+cc3000/wiznet variants), Espruino-1r3 (+at/wiznet), WiFi board,
NUCLEO-F401RE/F411RE, F4Discovery, L496GDiscovery, VLDiscovery — no
F3/F7 builds. Done before: Pico, VLDiscovery, F401RE, F4Discovery.
NEW: NUCLEOF411RE PASS (own f411 map, USART2, print(2+2)=4 @1.08M);
L496GDiscovery PASS (below). Remaining variants are same-silicon
F401 networking builds (cc3000/wiznet/at) + the WiFi board (F411+USB
shape) — not booted this lane.
(3) MODEL DEFECT FIXED — STM32L496 CRRCR census (mod.rs L4 block):
L496 silicon has RCC_CRRCR@0x98 (HSI48ON/RDY; CMSIS stm32l496xx.h
CRRCR@0x98 + RCC_HSI48_SUPPORT) but the ST SVD omits the register
(WB55 §271 omission class), so has_hsi48 never seated and Espruino's
clock init spun forever polling HSI48RDY (alias 0x3d820 loop,
zero UART on both L476 stand-in and vendored L496 maps pre-fix).
L476 silicon genuinely lacks CRRCR (stm32l476xx.h: no HSI48,
RCC_TypeDef ends at CSR@0x94) — spin there was faithful; PLLSAI2/
CRS content keys ruled out (both present in L476 SVD too), so the
census seats by device name (`STM32L496`), L476 verbatim law intact.
Pin `l496_rcc_crrcr_hsi48_rdy_through_map` (RDY composes/drops,
L476 neighbour-negative; fail-pre = guest-level spin, native pin
compile was blocked transiently by a concurrent i2c lane).
Vendored cache SVD `site/vendor/stm32l496.svd` (ST 1.20.0, sha256
452aec74…; 77 peripherals) — no board record/matrix column yet
(record lane owns those; guest vector sizes 1M/320K).
Guest transport census (diag): console is USART2 PA2/PA3 (CR1=0x2d,
BRR set; USART1 stayed disabled) — banner+eval PASS @84.7M inst
(EV_LIMBO 1 s window), fault-free.
Gates (flock, JOBS=1, single-threaded): pin PASS dev+release;
release rcc filter 31/31 (wb_layout dev-profile shift-overflow =
§198 documented baseline, release-green); wb55 CRRCR pin PASS.
Both wasm targets rebuilt (LTO=off, wasm-opt -O4; identical sha
0c6262a6…), 50 SVDs backup/restore cmp-identical, vendor ?v=311->312
(9 refs, re-checked), test_versions PASS; node MP-F411RE +
Espruino-F411RE + Espruino-L496G + blinky_f407g PASS on v312 bytes.
Full-lib release run left to parent battery (RAM-gated storm;
area filters cover the touched path). Nothing committed (ban).

## 299. H7-layout I2S CGFR transform landed: RM0433 Fig.641 DATLEN/DATFMT packing (§275 residual closed) (2026-12-16)

Census (RM0433 Rev 9 fetched to `.pw-scratch/i2sh7/`, §50.9.5/
§50.9.10/§50.11.8-9/§50.11.14 + Fig.641 rendered; CGFR seat census
over all SVDs; STM32H7 HAL i2s handled shapes): CGFR@+0x50 seats
are uniform on every CFG1/TXDR-layout map that lists the register
(H7 CGFR, H5/N6 SPI_I2SCFGR; U5 SVD omits it): I2SSTD bits5:4,
DATLEN bits9:8 (00=16/01=24/10=32), CHLEN bit10, DATFMT bit14.
PREMISE CORRECTION vs the lane brief: register packing is NOT
keyed by I2SSTD justification — Fig.641 packing is governed by
DATLEN + DATFMT + APB access size; I2SSTD is wire timing vs WS
only, and CHLEN (wire channel length, DATLEN<=CHLEN) likewise
does not enter the packing. TXDR/RXDR are FIFOs ("data always
right-aligned" per §50.11.8-9 is the SPI-mode note; I2S packing
is Fig.641): 16-bit access at DATLEN=16 = one sample [15:0];
32-bit access at DATLEN=16 = packed stereo (N/left low, N+1/right
high, either DATFMT); 32-bit at DATLEN=24 = DATFMT=0 [23:0] /
DATFMT=1 [31:8]; DATLEN=32 = [31:0]. HAL shape confirmed in
stm32h7xx_hal_i2s.c: 16-bit formats use halfword TXDR/RXDR
accesses, 24/32-bit formats use word accesses.
Implemented (`I2sH7Frame` in i2s.rs — classic `I2sFrame` halfword
splitting does not fit the word FIFO, own word path; spi.rs H7
TXDR/RXDR arms): TX capture per Fig.641 (house PCM16 sink law:
sample >> (width-16), packed stereo pushes L then R), RX placement
per Fig.641 (host PCM16 MSB-placed into the data width; packed
16-bit word reads consume two host samples), CGFR writes clear
the classic partial-access fields (H7 packing is stateless).
Access size reaches the arms via a new `set_access_width(size)`
publish in `Peripherals::write` at the slot dispatch point (read()
already published it; write() never did — TXDR halfword vs word
was otherwise indistinguishable). Compat: DATLEN=16 halfword
accesses (the only guest shape) stay byte-identical — identity
stream; classic F4 path untouched (`test_audio` checksum 0x93C40
exact). RM-forbidden narrower-than-data accesses and DATLEN=11
keep the identity fallback (documented). MCKOE/ODD/I2SDIV remain
register-stored (rate-only, §275 precedent).
Pins (fail-pre verified 3/3 red at the identity stream: packed TX
left=[4660] want [4660,48879]; packed RX left=4369 want
0x22221111; map 24-right TX left=[0xAA33] want [0x8EAA]):
`i2s_h7_tx_capture_per_format` + `i2s_h7_rx_placement_per_format`
(spi.rs; Philips/MSB/LSB × 16/24/32 matrix incl. both DATFMT
alignments, std-invariance asserted per std) +
`h743_spi1_i2s_h7_cgfr_transforms_through_map` (mod.rs i2sh7_tests;
H743 own map, sizes 2/4 through Peripherals). Gates (flock, LTO=off,
JOBS=1, single-threaded): i2s_h7 3/3; i2sframe 4/4; spi-substring
97/97; audio+i2s 20/20; full lib 1447 pass / 2 fail — adc_dr solo
PASS (documented §291 flake class) and nestchain_* solo-red =
concurrent CPU lane's uncommitted pin (cpu/tests.rs delta vs HEAD,
zero in spi/i2s/mod paths). Builds: both wasm targets (flock,
LTO=off, wasm-opt -O4; identical sha 0c6262a6… both — the §298
lane's merged-tree v312 rebuild already carried these edits, this
lane's wasm-pack runs were cargo-fresh producing the identical
sha; verified by sha identity + opt parity), 50 SVDs (brief said
52; actual tree census 50 incl. §298's l496) backup/restore
byte-identical (aggregate 0877f26d…), vendor ?v=312->313 re-checked
at bump (9 refs/4 files), test_versions PASS @v313; node
test_audio (0x93C40) + test_audio_play + test_blinky_f407g PASS.
FEATURES I2S sentence updated (store clause replaced by the live
Fig.641 law). Scratch `.pw-scratch/i2sh7/`. Nothing committed (ban).

## 300. USB chunk-phase sensitivity discriminated: harness fixed-burn vs guest 15M-inst WAIT budget; no model defect (§295 residual closed) (2026-12-16)

Scratch `.pw-scratch/usbchunk/` (probe.mjs = profile1 usb-arm cycle
verbatim + census; probe2.mjs budget measurement; run20k/run100k/
failpre100k logs). Vendor v311 at first run → v312 at close
(test_versions PASS both; concurrent lanes §297–§299 interleaved).

Reproduction (profile usb arm, recreate/cycle): STEP_N=20000 PASS
(25.76M inst/cycle, 1/1); STEP_N=100000 FAIL at the cfgdesc SETUP:
harness `timeout IN EP0`, UART tail `REQ 0680` then `USB FAIL rx`.
Census at failure: PC 0x0800008f (guest fail() spin), GINTSTS
0x80038 (RXFLVL set), GRXSTSR peek 0xc0080 (PKTSTS=6 SETUP, BCNT=8 —
the cfgdesc SETUP correctly queued), DIEPINT0 0, DOEPINT0 0x8
(STUP), in/out status 0. The guest died in main's
`WAIT(GINTSTS & G_RXFLVL, "rx")` (main.c:371) BEFORE the harness
injected the cfgdesc SETUP; the model had queued it correctly the
moment the harness sent it.

Guest budget measured (probe2, 2000-inst slices, nothing injected
after the devdesc status stage): guest enters WAIT(rx) at inst
382,000 (status ZLP injected at 380,000), `USB FAIL rx` at
15,382,000 → budget **15,000,000 inst = 3,000,000 iterations ×
5 inst** (the WAIT macro's t=3000000; ≈89 ms at the 168 MHz guest
clock). Delivery latency at the two cadences (harness burns are
fixed step COUNTS, so inst latency scales with STEP_N):
- statusOut() = fixed 200 steps: 4.0M inst @20k (≪15M ✓) vs
  **20.0M inst @100k (>15M ✗ — guest FAILs ~5M inst before the
  harness finishes the burn and injects the next SETUP)**;
- post-stall idle = fixed 400 steps: 8.0M @20k ✓ vs 40.0M @100k ✗
  (would fail second even if the first passed);
- takeIn/waitFor are status/marker-driven (return on first chunk
  after the event) — cadence-independent, not the mechanism.

Verdict: hypothesis (c) guest-faithful + (a) harness-responsiveness
in its node-harness form (this pattern plays host manually between
steps; there is no usbhost.js script drain in it — the browser
path drains per burst and was not implicated). Hypothesis (b)
model defect FALSIFIED: DWC2 IN completion is synchronous at the
EPENA MMIO write inside the chunk (in_send latches in_ready+XFRC
in-step; the guest processed devdesc and reached its status wait
within the same chunks at both cadences), OUT ZLP XFRC latches at
inject — no step-boundary pend quantization on this path, and the
census model state is silicon-shaped. On silicon a host silent
>89 ms mid-enumeration trips the identical guest timeout.

Fix (JS harness only, `site/test_usb.mjs`): statusOut() steps only
until the guest pops the status word (GINTSTS RXFLVL drains,
budget-capped) instead of a fixed 200-step burn; post-stall fixed
400-step idle replaced by 2 steps (guest clears STALL before
printing "USB stall clear", so the marker already proves the
clear); step() chunk now env-tunable (`STEP_N`, default 20000 —
npm chain unchanged). Fail-pre verified: STEP_N=100000 on the
env-only tree fails with the exact signature (`timeout IN EP0` +
`USB FAIL rx`); post-fix `STEP_N=100000 node site/test_usb.mjs`
PASS and default 20000 PASS. No Rust touched (no rebuild/?v=
bump; test_versions PASS @v312, versioned refs untouched).
Gates: node test_usb_host_dma PASS; cargo usb filter 67/67
(release, flock, JOBS=1, single-threaded). Latent twin disclosed,
not fixed: `site/test_zephyr_cdc.mjs` carries the same fixed-200
statusOut shape at 20k steps (Zephyr guest, different timeout
semantics — unproven there, left for a Zephyr-specific lane);
`.pw-scratch/profile1/profile.mjs` usb arm is the §295 evidence
record and was left byte-identical. Nothing committed (ban).

## 301. Zephyr CDC fixed-burn twin (§300 residual) discriminated: guest tolerates STEP_N=100000, env knob only (2026-12-16)

Scratch `.pw-scratch/zephchunk/` (probe.mjs = instrumented copy of
the harness with `emu.step()` return instCount stamps; pre/post logs
run_default/run_100k/probe_20k/probe_100k). Vendor v313 PASS
(`test_versions`) at start and close; JS harness only, no Rust, no
rebuild/?v= bump, no commit.

Reproduction with knob only (statusOut still the fixed-200 burn):
default PASS and `STEP_N=100000` PASS pre-fix — the §300 mechanism
does not transfer. Discrimination (probe inst stamps, identical at
both chunks): each enumeration `statusOut()` executes delta=46,926
inst over its 200 steps regardless of nominal burn (4M @20k vs 20M
@100k; last statusOut 73,968/74,056); the 1000-step pre-SET_LINE_
CODING burn executes 240,032 inst at both chunks (nominal 20M vs
100M); total inst at `configured` is 569,397 at both chunks. The
Zephyr guest blocks on kernel semaphores (WFI asleep) through these
waits, so emulator `step()` takes the sleep fast-forward path and
chunk size does not convert into executed poll iterations — the
opposite shape from usb_cdc_test's awake 3M-iteration WAIT poll.
Virtual-clock evidence agrees there is no finite budget on these
waits: guest timestamps are chunk-identical through line coding
(bus reset 9.817 s -> new configuration 149.990 s -> line coding
254.673 s, i.e. ~140 s of host silence tolerated mid-enumeration;
only the awake DTR phase shifts, 4:31.979 @20k vs 4:32.067 @100k,
226 inst total).

Fix per the conditional brief: `STEP_N` env knob only in
`site/test_zephyr_cdc.mjs` (`Number(process.env.STEP_N || 20000)`,
mirroring test_usb.mjs; npm-chain default unchanged) — the proven
fixed-burn statusOut shape is left byte-identical, because the
event-driven RXFLVL-drain variant is unnecessary here and could
inject the next SETUP before dwc2 finishes the status stage (cf.
the harness's existing no-statusOut-after-multi-packet-config
note). Verify on final bytes: default PASS, STEP_N=100000 PASS,
`test_usb_host_dma` PASS (unaffected; own step definition).
Nothing committed (ban).

## 302. STM32L496 board record + matrix column landed (final-boards wave 3) (2026-12-16)

Record lane for the §298-vendored STM32L496 (§298 only fixed its
CRRCR census seat; no board record existed). Census
(`.pw-scratch/l496record/`, full XML parse of
site/vendor/stm32l496.svd, ST STM32_SVD 1.20.0 sha256 452aec74…):
77 peripherals = the L476 census plus CAN2/DMA2D/GPIOI/HASH/I2C4,
shared blocks at identical bases. Sizes from Arduino core 2.12.0
boards.txt NUCLEO_L496ZG (1048576/327680): 1M flash / 320K SRAM
@80 MHz. DEV_ID 0x462 ASSUMPTION (next in the L4 sequence after
L476 0x461; stm32l4xx_ll_system.h defines only the DEV_ID mask —
lib.rs arm added with the same caveat class as l476). LED =
PC7 (variant_NUCLEO_L496ZG.h LED_BUILTIN/LED_GREEN).

Records: boards.js BOARDS+BOARD_LED+BOARD_OF_FIRMWARE/
BOARDS_OF_FIRMWARE (blinky_l496) and stm32f4.js CHIPS+_ledFor,
all appended at table ends (stm32l496 key, svd stm32l496.svd).
Test-only `l496record_tests` (7 pins, peripherals/mod.rs EOF): census slot claims + negatives (no ETH/LTDC),
CRC32 vector, FLASH ACR reset 0x600 seeded (§282) + KEYR unlock,
GPIOA PA5/GPIOI, EXTI bank-1 SWIER/PR, IWDG/WWDG, VREFBUF, FMC
BCR/BTR + bank0 tap events; TIM3 IRQ29, ADC1 new-layout EOC/DR,
DAC TEN law; I2C1 wb regfile transfer, SPI1 MFRC transfer,
SD-over-SPI CMD17 byte-exact; RTC calendar + BKP0R/BKP31R
(32-count census), DMA1 CH1 MEM2MEM->TC IRQ11, RNG drain,
LPTIM1 CMPM/ARRM IRQ65; bxCAN1 loopback, AES-128 ECB WB vector,
HASH SHA-256 vector, USB OTG enum smoke; SDMMC1 CMD24->CMD17,
DCMI fed-frame, DFSDM1 sinc settle, QUADSPI indirect (SVD-claimed
slot); SAI1/2 capture IRQ74/75, DMA2D R2M job IRQ90, COMP
DAC-vs-PA1, OPAMP L4 masks, TSC counts IRQ77, CRS sync IRQ82,
LCD CR/RAM/UDR, SWPMI LPBK IRQ76, FIREWALL masks. SYSCFG claim
asserted via syscfg_base (dispatch window, not a slot — first-run
pin correction, then 7/7 PASS).

Blinky proof: firmware/blinky_l496 (blinky_l476 hand-copy at
1M/320K, PC7 LED, USART2 PA2/PA3 — the §298 Espruino console
shape) boots own map banner + PC7 toggles; durable
site/test_l496_blinky.mjs wired append-only into the npm chain +
make_firmware entry (598 firmwares). Matrix: 54th column L496
inserted into FEATURES+AGENTS blocks (assert-guarded surgery,
checker 50 rows/0 bad, blocks byte-identical after; L496
OK=33/WARN=1/N/A=16 — FPU ⚠️ held, no chip-specific FPU guest
this lane; DMAMUX N/A by census like L476). FEATURES chips-table
row appended at table end + covered count 53->54.
Both wasm targets rebuilt (flock, LTO=off, wasm-opt -O4;
identical sha 6699d7e3…), 50 SVDs backup/restore cmp-identical,
vendor v313->v314 re-checked at bump (9 refs/4 files),
test_versions PASS; node test_l496_blinky + test_blinky_f407g +
mock consumer (394) + test_stm32f4_api PASS. Nothing committed (ban).

## 303. H7 sustained TB rates + TB_MIN_RUN/shape census: no land (exec-only ~497 MIPS; fallback wall is the gap) (2026-12-16)

Measurement-only lane (scratch `.pw-scratch/tbperf/`: bench.mjs
node TB_DIAG harness, page_bench.mjs system-Chrome probe, REPORT.md
with per-run logs; ZERO product edits, no rustc, no rebuild; vendor
v312→v314 across the lane by concurrent lanes §297–§302, per-run sha
verified 0c6262a6…/6699d7e3…; tb_xlate.rs clean vs HEAD throughout;
two app-crash interruptions, restarted clean). Conditions flagged
per run: powersave, load1 3.4–19.6, RAM gate ≥4 GiB polled before
most runs (two flagged violations recorded in logs).

Baseline sustained (node, STEP 100k, direct TB, minRun 600):
idle_h743 TB 227.3/216.9 MIPS per 30 s (first-10 s intervals
372–420 before storm collapse), translated share 98.3%;
eth_h743 (h742 guest, netsim) TB 181.7/259.7 MIPS per 30 s, share
95.9%; interp controls: eth 23.6, idle_h743 27.8 MIPS (TB/interp
7.7–11× eth, ~8× idle). Idle exec-only rate ≈497 MIPS (7.32 B
translated inst / 14.735 s execMs) — translated code is at the 480
bar; interp fallback wall (interpMs 14.3 s ≈ execMs per 30 s window,
on 1.7% of instructions) halves sustained rate. The H743 idle
interp 27.8 vs F407 control 189.6 MIPS is firmware shape, not a map
penalty: blinky_h743's up-counter delay loop matches no fusion
(cpu/mod.rs:2956 gates are m0_strict/v8m/fusions_off only; spin
fusion needs SUBS-imm8, poll needs 16-bit LDR, memcntdn is TB-gated).
Page (Chrome 154, pace=max, 20 s): idle_h743 273.7/223.5 MIPS;
page-eth not measured (gateway :5030 down — node netsim stands,
§295 precedent). F407 pace1 slope spot 1.412× = §234† overshoot
artifact class; §297 diag pace1 contract untouched (no pace code
changed).

TB_MIN_RUN trials (20 s windows): idle min60/600/5000 =
302.0/300.7/285.8 MIPS (neutral; share 98.5–98.7% all arms). Eth
min60 vs min600 pairs A/B/C = 1.20×/1.62×/1.05× (median ~1.2×
node-side) but translated-share gain is only +0.2–0.6 pt and
shortDecl is IDENTICAL across 60/600/5000 (eth 1402, idle 1041 per
window — the gated shapes average <60 inst/hit), so the gate is not
the binder at 600; min5000 eth collapses (48.7 MIPS, share 55.5% —
RX arms 1.8–3.1k inst/hit short-gate en masse). Page A/B gate=60
216.9 vs default 273.7/223.5 MIPS — no page win (Nov-26 page
precedent at emulator.js:2436 stands) → default stays 600.

Decline census (TB_DIAG): idle/eth declines are cached latch-exit
submits (idle delay outer latches 0x8000220/28e ~153k/30 s each;
eth RX exit 0x8000902 232k) + resync single-steps/interp chunks —
metaDecl attempts total only 12 (idle) / 25 (eth) per run. Shape
work list for a translator lane: (1) idle inlined uart_puts nested
loops (tops 0x80001c4/232: outer bne latch + inner timeout loop with
forward beq inner-exit → translate_at returns non-loop meta
exit_off=7hw; region-tree/plan_span v1 brk decline, cached);
(2) eth RX mid-body entry 0x8000902 (bmi true-exit crosses span →
plan_span v1 decline); (3) fpu guests hits=0 on both maps
(metaDecl at first submits 0x800055a/0x80001e8; MOV.W/LSR.W-reg/
AND.W/SUB.W/CMN.W/IT-predicated/PUSH.W/DSP/STRD/VFP all
classify-Stop — wide-ALU+VFP project). Hotspot trim: probe/meta/
build costs negligible (idle fastMs 0.6 s, metaMs 0.03 s per 30 s;
eth probe-exclusive ~1.4 s) — no cheap non-exec win remains.

Verdict: NO LAND. Idle ≥480 sustained not met in any arm (node
30 s 217–227, page 20 s 217–274 MIPS); eth TB ≥2× interp already
met at baseline but the only trial (min60) fails the page-side
improvement bar. Shape admission is the lever (exec-only ~497
MIPS) — dedicated translator lane with fail-pre pins + rebuild.
Sanity on current bytes: test_tb_fetch PASS (17), test_versions
PASS @v314. Nothing committed (ban).

## 304. Nested-loop TB admission: mid-nest entry + whole-nest skip landed (§303 shape 1) (2026-12-16)

Scratch `.pw-scratch/tbshape/` (probe_meta/probe_exec{,2}, base/post
bench logs, tbxlate.patch, svdbak). Vendor v314 at start (`test_versions`
PASS) -> v315 at close (9 refs/4 files, re-checked at bump).

Discrimination (exact guest bytes, `tb_translate_meta_at_direct`):
base-window declines were NOT TB_MIN_RUN and NOT plan_span's brk arm
per se. uart_puts tops 0x80001c4/232 (and uart_puts 0x8000066) returned
meta is_loop=0 exit_off=7hw: the outer unconditional `b` (hw1) targets
the inner BODY hw4 (mid-nest entry, skipping inner subs/beq on first
entry per outer iteration) — plan_span declined unconditional forward
edges and skip-spans-over-nests, and the flat classify_body never
marked the unconditional internal target (or the inner-latch target)
reachable. Delay tops 0x8000208/276 already formed flat loops
(exit14) but exited kind-3 at the inner latch every iteration
(short-gated outer submits; latch-exit declines at 0x8000220/28e);
their conditional BGE hops over the WHOLE nest to the outer
continuation — a span-over-nest skip plan_span declined.

Landed (tb_xlate.rs, tree path only; flat byte-identical):
(1) Mid-nest entry: TLoop.entry_mid/entry_edge from build_tree —
at most one forward edge per inline nest, immediately before the nest
top (hw+size == top), target an item boundary strictly inside
(top, li), no other outside edge targeting strictly inside the span.
plan_span emits BodyOp::NestEntry (tick + flag := taken?); emit_nest
splits its ops at mid and wraps the top part in a $midskip block:
local l11 (NESTMID_LOCAL, declared in both tree funcs; no helper
touches l11) set by the entry edge, consulted+cleared on the nest
loop's first iteration — latch re-entries run the full top part. A
skip spanning mid declines inside walk (sound to flat).
(2) Conditional skip over a WHOLE nest (target >= nest end): the
nest construct is emitted inside the existing skip block (taken =
past it unexecuted, native-exact); partial overlaps still decline.
Pins (fail-pre: node meta decline above + Rust E0609 field-absent;
synthetic halfword shapes in tb_xlate tests + node exec):
nest_mid_entry_shape / nest_skip_over_whole_shape (tree forms,
entry_mid asserted, translate is_loop consumed 11/9);
site/test_tb_xlate.mjs section 6 (+5 checks = 245): uart shape
executes kind-3 at the BEQ exit with 17 insts/r3=0/r4=13/tb_addr
exact (hand-traced native), countdown variant completes 11 insts
kind0, delay shape 73 insts kind0 regs exact (skip taken 3x, nest
run 4x). Gates (flock, LTO=off, JOBS=1): tb_ filter 32/32;
test_tb_xlate PASS 245, test_tb_fetch PASS 17, test_tb_flat PASS 28;
board matrix filtered blinky/eth_http/fpu_test 49/0; full lib
1457 pass / 1 fail / 1 ign single-threaded — sole fail adc_dr_completion_paces_on_staged_samples solo-green on re-run (§291 documented full-order flake class; zero failures in tb paths, both nest pins ok in the same run). Both wasm targets rebuilt (flock, wasm-opt -O4;
identical sha 1e9a35be...), 50 SVDs backup/restore byte-identical
(aggregate 33d130c3...), vendor v314->v315, test_versions PASS;
test_blinky_f407g PASS.

A/B sustained (node TB_DIAG bench, idle_h743, 12 s windows, load
13.9-17.5, powersave; revert-rebuild interleaved pair — patch
saved/restored, final bytes sha-identical to the first build):
base (pre-fix bytes) 317/339 MIPS (adjacent pair @load~16; third
run 409 @load13.9) with decline tops 0x8000220/28e ~87-111k and
0x80001c4/232 ~4.4k per window; post-fix adjacent pair 629/663
MIPS @load 15.9-17.5 (~1.9x), earlier post runs 328/520 under the
same storm variance. Mechanism counters: uart tops 1c4/232 absent
from post decline tops in every run; guest-window meta probe flips
all five windows (1c4/208/232/276/66) to is_loop=1 exit14; entry
220/28e into the delay tree also meta-forms (residual 220 declines
in some runs are driver short-gate/cache phase, not translator).
Verdict: LAND — measured gain + equivalence pins + matrix spot.
Stretch shapes NOT attempted (separate risk, per brief): (2) eth
RX mid-body entry 0x8000902 and (3) fpu wide-ALU/VFP classify-Stop
project. Nothing committed (ban).

## 305. Interp FPU-gate fast path landed: per-FP-insn MMIO reads + slot scan removed (page-verdict +65% fpu shape) (2026-12-16)

Measure-first lane (scratch `.pw-scratch/interpperf/`: bench.mjs node
micro-guests + page_bench.mjs Chrome probe, guests/*.s clang-assembled:
alu/ramldr/periphldr/wideldr/fpu loops). Node baselines (TB off,
STEP=100k, load1 ~8-10 storm): alu 34, ramldr 24.4, periphldr 17.2,
wideldr 18.6, fpu 8.8, idle blinky 206, eth_http 20.4 MIPS. Census
(per-iteration deltas vs the 3-insn ALU loop): RAM load +35 ns/iter,
peripheral read +52 ns/iter over RAM, FP insn +126 ns/insn over ALU.
`tick_peripherals()` measured 2.71 us/call (~0.5% at STEP=100k) —
not a target. Two candidates trialled: (a) PreciseSnap GP-only split
for non-FP loads (ramldr sandwich medians P 15.0 vs B 15.5 MIPS —
no gain, REVERTED clean, zero residue); (b) FPU gate fast path —
LANDED (below).

Defect: every FP/MVE instruction issued two full MMIO reads
(`sys.p.read` CPACR 0xE000ED88 + FPCCR 0xE000EF34: sec-window/tz/band
dispatch + thread-local width + borrow_mut + Scb/Fpu read compose)
plus `fpu_fpexc_en()`'s linear scan of all ~92 peripheral slots.
Fix (`Peripherals::fpu_gate_fast`, mod.rs; thumb.rs both gate sites
mve_gate + exec32 FP arm): CPACR-full from the executing core's
`Scb::cpacr_view()` (now pub(crate)), FPCCR.USER + FPEXC.EN from
the Fpu slot found by binary search (get_peripheral) with new
`Fpu::fpccr()` getter. Observably identical: same fields the MMIO
reads compose (USER bit 1 is outside the NS SECURE_ONLY mask),
slot-miss defaults match unmapped reads (EN=true, USER=false),
per-core SCB selection mirrors the read dispatch.

Verdict evidence is PAGE-side (system Chrome 154, real emu.step()
path, tb:false, load1 7.3-8.3 recorded): fpu sustained P 10.3/12.5
vs B 7.0/6.8 MIPS (median +65%, all P > all B, fault-null). Node
interleaved sandwiches (diagnostics): +53% median (9.5 vs 6.2) on
the rebuilt tree, +82% on the first pair. Gates (flock, LTO=off,
JOBS=1, single-threaded): full lib 1457 pass / 1 fail / 1 ign —
sole fail adc_dr_completion solo-green (§291 flake class, zero in
fp paths); S6 window 228/240 = §248 baseline exactly (oracle
rebuilt); board matrix filtered eth_http/comprehensive/fpu 36/0;
test_fpu PASS. Shipped bytes: merged-tree rebuild by the §304 lane
already carries this fix (both targets sha 1e9a35be…, vendor v315,
test_versions PASS re-checked — no separate bump by this lane);
50 SVDs cmp-identical. Residual census (not landed, no measured
>=10% case): run-loop fetch range-check duplication
(is_mapped+fetch16), fast_plain gate loads per access, periph
dispatch thread-local width — micro-shape deltas recorded above
for a follow-up lane. Nothing committed (ban).

## 306. UART paint deferral landed: eth pace starvation fixed; §304 H7 page confirm (2026-12-16)

Scratch `.pw-scratch/pacefix/` (page_probe.mjs system-Chrome recipe,
diag site copy with step/burst timers, frozen site-clean/site-base/
site-paintfix copies on wasm 1e9a35be… = §304+§305 shipped bytes;
product vendor wasm was being swapped baseline↔1e9a by sibling A/B
lanes, so verdicts ran on frozen copies with sha recorded). JS-only
fix, no Rust touched, no rebuild; vendor v315 at start → v316 at
close (sibling bump; app.js ?v=157→158 re-checked, test_versions
PASS @v316).

Shortfall table (pacematrix 90 visits, wasm 2ab7750c…, load1 6.9–27.3
storm; sweep tail F439/F410/G030/G070/L496 unmeasured — terminated
at F427ZG boot-timeout wedge @load 23, probe resumes from log):
gate-exact PASS (pace1≈1.00× ∧ pace2≈1.00×) WB55RG/G474RE/G491RE/
F207VE/L476RG/F303RE/F103CB; H7 blinky engine-ceiling (pace1
0.56–0.78×, pace2 0.22–0.35× pre-§304); heavy guests throughput-
capped at both paces (eth 27–200 MIPS, audio 11–23, comprehensive
9–16, Arduino 9–32); NEW systematic class m33_blinky×6 + n657_blinky
at 2.5–7 MIPS both paces (busy-delay shape, no sleep — diag below
puts 99.8% of step wall in exec at 3.2 MIPS: v8m interp fetch path,
interpperf territory, not driver).

§304 PAGE CONFIRM (clean=1e9a vs base=pre-§304 6699d7e3, adjacent
pairs, load1 10.5–17.3): pace1 clean 470.1 (0.979×)/318.4 (0.663×)
vs base 344.1 (0.717×)/263.3 (0.549×) = +37%/+21%; max window
+28%/+19%; pace2 usable pair +46% (314 vs 215; r1 base pace2 window
97.5 MIPS is an outlier vs its own 548 max window). H742II clean
pace1 372.8 (0.777×, 1 round @load 17.9) vs pre-§304 0.689/0.678×;
H750VB clean 0.565× @load ~20 ≈ pre 0.56/0.592×. The node ~1.9×
does not transfer 1:1 page-side under storm: diag (load ~21) shows
worker step-loop 98.7% busy at max (exec 93% of wall, device
service 5.6%, gather/post ~2%, startGap ≤2% at pace1/max, 15% at
pace2), and r2 sustains a ~315 MIPS plateau at every pace — page
sustained is burst-wall + tick-roundtrip bound once the engine
passes ~500 MIPS, so translator gains surface mainly as pace1
ratio recovery (0.979× in the fast pair), not pace2. BURST_STEPS
128→256 interleaved A/B @load 23–27: medians within noise (max
258 vs 255, pace1 253 vs 290) — no ≥10% gain, NOT landed; the
128-step cap only binds in fast windows (wall budget breaks first
under storm, 93–111 steps/burst).

Driver defect fixed (the one ≥10% page win): `onWorkerMessage`
painted the full UART buffer (`paintUart`: textContent rewrite of
≤200k chars + scrollHeight layout) on EVERY burst, while the loop
already had a 500 ms paint ceiling. Diag mechanism (eth_http F407):
pace1 worker startGap 3515 ms/5 s (70% idle waiting ticks; rAF
8.2fps) → 936 ms (19%; rAF 47.4fps) post-fix, liveMips 26.2→119 in
the same diag recipe. Fix: burst-branch `appendUart(m.uart, false)`
only (boot banner paint unchanged; DOM still paints via the loop
ceiling — uartLen reaches the 200k cap in fix arms). Interleaved
page A/Bs (load1 recorded per window): F407 eth 2 pairs — pace1
medians 118.9 vs 60.6 MIPS (+96%), pace2 163.6 vs 73.6 (+122%),
r2 pace1 164.8 (0.981×) vs 54.2 (0.323×); F429 eth pair pace1
101.9 (0.566×) vs 35.4 (0.197×), pace2 181.6 vs 29.9, rAF 45.8 vs
8.8. Other heavy guests are NOT driver-bound page-side (diag exec
fractions: audio_play 97.8% [speaker/dev 1.2%], comprehensive_test
99.3%, arduino_f767zi ~99%, m33 99.8%) — their pacematrix caps are
engine shapes, no driver change claimed for them. eth in-step
device service residual ~6–8% of step wall (wProcessEth polls).

Gates: test_versions PASS @v316 (app v158); node test_blinky_f407g
PASS; test_stm32f4_api PASS; board matrix eth_http filtered 13/0.
Residuals: pace2 tick starvation under storm remains (diag gaps
741 ms/5 s H7, 692 ms eth post-fix — main-thread work beyond
depth-2 absorption; depth-3 candidate unmeasured, not landed);
paintUart full-rewrite on its 500 ms cadence is still the largest
periodic main-thread cost; H7 480 sustained bar remains translator
territory (§304 residual 220/28e declines = driver short-gate/
cache phase; page TB counters need the tbdiag flag, not censused
here beyond exec fraction). Nothing committed (ban).

## 307. TB enabled on v8m/TZ behind per-submit memory-clean gate: M33/N6 page pace1 gate-exact (§§303-305 execution-strategy lane) (2026-12-16)

Scratch `.pw-scratch/jitspeed/` (bench_m33.mjs, emu_forced.js,
page_probe.mjs, research.md, forced_*.log, page_*.log, cargo_full.log,
build logs, svdbak). Execute-first census per brief (method a/b/c),
research mapping in research.md.

CENSUS (node diagnostics, labeled — verdicts are page-side below):
interp m33_blinky sustained 2.82 MIPS (U585/H563) / 4.27 (N657) vs
F407 interp ~190 (§303): the v8m interp tax is per-insn attribution/
judging, not flags (identical eager-APSR path runs 190 MIPS on F4).
Forced-TB (blanket gate relaxed in scratch copy): U585 363.4 MIPS
(execMs 7136/interpMs 1092 per 8 s window, 15 entries, direct mode),
H563 300.1, N657 646.1 — all banner/tick exact, fault-null;
test_m33_tz veneer + test_m33fpu exact-bits PASS under forced TB.
(b) pre-decode cache: unnecessary — (a) suffices by ~100x; interp
fallback share collapses to ~1-15% once TB engages. (c) fetch15/32
duplication (§305 residual): not >=10% anywhere measured once TB is
the path (translated bodies never fetch); declined shapes stay
interp-by-design. Research mapping (QEMU-wasm hot-TB JIT / v86 page
hotness+lazy-flags / Flycast inline-fast-path+page-generations /
qemujs knobs): (a) land = ours already compiles only classify-proven
shapes, decline-cache + run-length admission is the hotness analog
(§303 page A/B: min60 page-negative, stays); (b) page-granular compile
rejected (sub-page STM32 loops, admission not the binder, no
page-invalidation machinery); (c) inline memory fast path already
exists both paths (fast_plain + TB direct import; JS crossings are
per-step servicing = pacefix lane, deviceCalls ~1/24k inst §303);
(d) lazy flags rejected (shared eager path is 190-MIPS-fast on F4 —
cannot explain the 68x v8m delta); (e) async compile rejected
(buildMs ~0.001 s/30 s §303); (f) generation invalidation already
equivalent (tbFast 160B byte-identity compare per submit + layout
clear). Stretch shapes (eth RX 0x8000902 mid-entry, fpu wide-ALU/VFP
classify) not attempted — separate verdicts per brief.

LANDED:
(1) `tb_mem_clean()` export (lib.rs): clean = MPU off (either state)
AND NOT (GTZC enforcement AND TZEN). First form (enforcement alone)
measured hits=0 node (TZ_ACTIVE×GTZC_PRESENT true under TZEN=0 where
judge arms are pass-through, RM0456 §5.4.6) — corrected before ship;
both forms' rebuilds recorded in scratch logs.
(2) emulator.js: blanket `!v8m && !tz` deleted; per-submit gate at
tbTryLoop + tbTryEntry entries (covers fast/cache paths — a guest
enabling MPU/TZEN mid-run stops translating immediately; this
closes the pre-existing v7 fast-path no-recheck hole too). Older
wasm without the export keeps the blanket v8m/TZ block. secureOnly
stays excluded (no proven shape); flat keeps its v8m/TZ exclusion.
v8m-specific encodings (TT/BXNS/SG/MVE/FP/sysm) remain classify-Stop.
(3) PAGE DEFECT FIXED en route: app.js/emu-worker never forwarded
board `tzen` (records declare tzen:false for all six v8m boards) —
page booted GTZC_TZEN at engine-default true, which also made the
new gate decline everything page-side (first page probe: 5.6 MIPS
tb-on = notb). Forwarding added (app cfg `tzen: board.tzen`, worker
`tzen: c.tzen`; undefined elsewhere = engine default untouched).
(4) Durable pin: test_m33.mjs TB arm (hits>0 fail-pre verified on
pre-land bytes: hits=0 all 6 chips, output still correct via interp).
Parent squash 6054562 swept the mid-lane edits; predicate correction
+ rebuilt bytes are the remaining tree delta.

PAGE VERDICT (system Chrome 154, real pace gate, product site v317,
interleaved tb-on vs ?notb pairs on identical bytes; pacematrix
pre-fix baseline class 2.5-7 MIPS corroborates the notb arm):
U585AI (160 MHz): tb max 822.8/730.7 MIPS, pace1 159.9 (0.999x) /
159.5 (0.997x), pace2 320.0 (1.000x) / 319.7 (0.999x) vs notb
5.5-5.7 MIPS at every pace (0.036x/0.018x); uart ticks sequential
exact (…1289/1290/1291/1292 alternating). H563ZI (250 MHz): tb pace1
250.0 (1.000x), pace2 499.6 (0.999x), max 725.4 vs notb 3.6 MIPS
(0.014x). N657X0 (800 MHz): tb pace1 799.8 (1.000x), max 902.1 vs
notb 4.9-7.0 MIPS; pace2 slope 158.3 (0.099x) is capacity+artifact:
1600 MIPS target exceeds the ~900 MIPS page max window, and uart
growth implies ~400 MIPS in-window — reported as measured, pace2
not claimed at 800 MHz. H743 regression spot on v317 bytes: pace1
484.1 (1.009x @load 10.2), pace2 670.5 (0.698x) — §306 class, no
per-submit-gate overhead regression. Loads 7.8-10.5 during pairs.

Gates: cargo full lib single-threaded flock JOBS=1 1457 pass / 1 fail
(adc_dr_completion solo-green = §291 documented flake class, zero in
lib.rs path); both wasm targets rebuilt (flock, LTO=off, wasm-opt
-O4, identical sha 48d17f8b…), 50 SVDs backup/restore cmp-identical,
vendor ?v=316->317 re-checked at bump (9 refs; concurrent §306 lane
had taken 315->316 + app 158 mid-lane; this lane app 158->159,
emu-worker 93->94), test_versions PASS @v317. Node: test_m33 PASS
(interp + TB arms x6), test_tb_xlate 245 / test_tb_fetch 17 /
test_tb_flat 28 PASS, test_mpu / test_m33_tz / test_blinky_f407g
PASS, board matrix filtered (blinky/eth/fpu/mpu) TB=1 and TB=0
60/0 each, mock consumer 394 PASS, test_stm32f4_api PASS,
test_tfm_e2e PASS (ARM A/S markers — TZEN=1 gate declines TB,
TF-M boot unchanged). No cpu/ paths touched (S6 not re-run).
Residuals: secureOnly + flat-on-v8m stay excluded (no proven shape);
is_mpu_enabled atomic is global (one-state MPU disable clears it
while the other state may still enforce — pre-existing semantics,
gate inherits it); AE3 stand-in clean-config loops would now
translate (MPU-off phases) — unmeasured there, declines stay loud
in TB_DIAG; N6 pace2 needs >1600 MIPS page capacity (translator
exec-rate territory, §303 shape list). Nothing committed by this
lane beyond the parent squash noted above (ban stands for the rest).

## 308. TB runInst 2^31 wrap fixed: sustained-collapse root cause; N657 pace2 ceiling proven; burst levers no-land (2026-12-16)

Scratch `.pw-scratch/pace2cap/` (probe2.mjs triple-counter page probe:
in-page recorder + host-polled stInst + worker diag stepDiag.inst +
uart tick counts; site-diag/ = frozen v317 copy + pacefix diag patch,
wasm sha 48d17f8b… = product; bench_n657_long.mjs node intervals).
Resume audit after the app OOM crash: no baselines had completed, no
product edits from this lane, test_versions PASS @v317 on return.

Diagnosis (page, system Chrome 154, real pace gate; load 2.6–2.8 in
the grabbed quiet window, 5–7.7 storm-labeled after): the N657
"pace2" shortfall is a sustained-rate COLLAPSE that follows elapsed
execution, not pace. Order permutations prove it: forward
(max/pace1/pace2) diag rates 847→660→461; reversed (pace2/max/pace1)
937→965→189 reproduced x2 (pace1-third 158–161, tick-confirmed);
1,2,max order: pace1-first 799.7 gate-exact, pace2-second 906,
third-window 167. Node bench (TB_DIAG, labeled diagnostic only)
reproduces identically: intervals 864–925 MIPS to ~12 s/10.07B inst,
then 692/324/133…110 MIPS. §307's N657 pace2 slope 158 was this
collapse landing in its third window (uart ~400 avg incl. the
pre-collapse settle portion). Root cause: `site/emulator.js:3221`
and `:3728` accumulated per-entry executed instructions as
`e.runInst = ((e.runInst | 0) + insts) | 0` — i32 wrap at 2^31
cumulative inst per block makes `runInst/run` negative, tbShort
short-gates the block, and after 256 probes `e.declined = true`
permanently. Diag corroboration: hitInstTop stalls at
≈2,147,xxx,xxx (≈2^31) on exactly the declinePcTop blocks
(0x7000013e/12e/124…); eth's top block crosses the same point
mid-run on any >30 s run (post-fix 40 s node run: 3.18B hitInst
still hitting, 175–206 MIPS sustained intervals, no collapse).

Fix (JS-only, landed): plain-number accumulation at both sites
with wrap comments; emulator.js ?v=73→74 (app.js, emu-worker.js,
doom-worker.js). Durable pin `site/test_tb_runinst.mjs` (wired into
test + test:unit after test_tb_flat): N657 own-map TB run to 16B
inst, final-3s rate >300 MIPS required — fail-pre (lines reverted)
91.2 MIPS/51.3 s FAIL, post-fix 958.7 MIPS/16.8 s PASS. (A 12B
target was tried first and passes mid-collapse at 640 MIPS — the
decline is progressive per block; pin comment records this.)

Page verdicts post-fix (all counters agree ≤2%): N657 diag-site
reversed — pace2 1139 (0.711×1600), max 1126, pace1-third 799.2
gate-exact (pre-fix 158); product-bytes spot pace1-third 819/794.
H743 quiet r1 (pre-fix bytes, sub-threshold blocks) pace2 918
(0.956×960); long fixed run at load ~7.3: pace2 678→pace1-w3 480.2
exact→pace2-w4 717 (no collapse; storm exec-bound). Eth: pace1
gate-exact in both orders; reversed pace2-first 263 diag vs
max-next 277 (pace2 ≈95% of same-visit capacity).
Honest ceiling (N657 pace2): exec-only rate 1201 MIPS (5.696B inst
/ 4743 ms diag exec) is <1600 by 25% before any service/gap —
1600 MIPS page pace2 is unreachable on this host/shape without
exec-rate gains; achievable ≈0.71× quiet (1139 sustained), less
under storm. Not weakened to claim 2×.

Brief B (burst/pipeline levers) NO-LAND: depth-3 eth adjacent pair
260 vs base 294 diag (base re-run 224 — host noise ±25% at load
~6.5 swamps ≤10%); decisive arithmetic from diag busy fractions —
eth worker busy 96.6% of wall (startGap 4.2% = max recoverable),
N657 busy ~99% (startGap 0.1%), H743 quiet startGap 2.7% — no
steps/wall/depth lever can reach the ≥10% bar, and wall-raising
would double the latency class. Product constants unchanged
(128 steps / 40 ms / depth 2). Brief C deferred with fresh census:
eth RX mid-body decline remains the dominant TB surface node-side
post-fix (40 s TB_DIAG: execMs 18459 vs interpMs 16836,
cacheDecl 534803, declinePc 0x8000902 ×383996 — admission is a
tb_xlate plan_span lane with own pins + both-target rebuild, not
rushed under storm per §303/§304 precedent); fpu wide-ALU/VFP
classify (§303 shape 3) unchanged-open. Brief D no-land: binder
is TB exec rate itself (exec-only counters above); fetch15/32
duplication already measured <10% (§307).

Gates: test_versions PASS (emulator v74, vendor v317);
test_tb_runinst fail-pre/post above; test_tb_xlate PASS 245 /
test_tb_fetch 17 / test_tb_flat 28; test_m33 PASS (TB arm ×6);
board matrix TB=1 filtered (blinky/eth_http/fpu_test) pass=49
fail=0; test_blinky_f407g PASS. No Rust touched (no cargo run, no
wasm rebuild — vendor sha 48d17f8b… unchanged). Disclosure: one
sibling FE-lane Chrome tree (02pLeo) was killed by a mistaken
orphan-cleanup at lane close (its renderer was misread as this
probe's orphan; probe chromes had exited cleanly) — their harness
relaunches; esp lanes unaffected. Scratch site-diag/ copy (172 MB)
left in .pw-scratch/pace2cap/ for parent cleanup. Nothing
committed (ban).

## 309. Speed rows landed: achieved MIPS at 1x/2x pace, all 54 chips, heavy guests (2026-12-16)

Scratch `.pw-scratch/pacematrix/` (page_probe.mjs + node_probe.mjs,
page_results.jsonl / node_results.jsonl, aggregate.py + surgery.py
idempotent re-derivation, rows.txt; blinky-era sweeps segregated as
`*_blinky_superseded.*`, pre-v317 heavy era as `*_pre317.*`). Matrix
surgery: `Speed at 1× pace` + `Speed at 2× pace` rows appended after
CRS in BOTH blocks (assert-guarded, incremental fills landed
37->44->54 during the storm; final state: no pending markers, checker
52 rows/0 bad, FEATURES==AGENTS blocks byte-identical, sha256
22cb755e...; test_versions PASS @v317). Footnote in FEATURES after the
block defines MIPS, guest groups, `n`, dual-core primary clock.

Method (steering-amended): page-side system Chrome 154 (pacefinal
recipe + `?board=` own-map pin + u32-unwrap analyze), 2 adjacent
rounds x 5 s windows at pace 1/2, median (=mean of 2), ONE heavy
process sequential, >=4 GiB MemAvailable gate per chip (in-driver
poll), loadavg recorded per visit, children killed per run.
Bytes: wasm 48d17f8b... (v317, §307) + app 3ecd88b5... /
emu-worker 6e52ee64... for the whole final sweep — the first heavy
era (sha 2ab7750c, pre-§304/306/307, archived `*_pre317`) was
DISCARDED for the rows per the current-bytes rule (§306 cites it as
pre-fix evidence). Guests: eth_http x10 / comprehensive x2 /
audio_play x4 (bundle-heavy tier-A); blinky-class fallback x34
(blinky/m33_blinky/n657_blinky/Arduino/h745_dual where no heavier
bundle guest boots on the own map — board-matrix fam bins exist
on disk for several (eth_http_f767/h742/h750...) but the page
deep-link compat-gates non-preset firmware to stm32f407
(boardForSelection), so they are not page-bootable; disclosed).
Node tier `n` x10 (unpaced inst/s, both rows identical, no pace
gate node-side): L052/U031/C031/F103C8 (no bundle guest at all;
own-record blinkies) + F427ZG/F439ZI/F410RB/G030C8/G070RB/L496
(page boot impossible: deterministic waitForFunction timeouts,
>=2 rounds each across eras even at load 1.3-3.6 — finalboards
presets never boot via ?fw=; node fpu_test fam bins for the F4
trio (heavier than blinky, §281 node-proven), own blinkies for
G030/G070/L496). Conditions: powersave governor throughout;
load1 1.66-22.96 across visits (storm mid-sweep, quiet tail
1.7-3.3 for the node tier); two app OOM crashes + repeated
Chrome deaths under external pressure (relaunch-loop resume from
page_results.jsonl; crash-resilience: incremental surgery kept
the matrix filled from 37 chips onward).

Reading the rows (achieved MIPS, round medians in the table):
gate-exact blinky class pace1≈pace2≈clock (G474/G491 170,
F207 120, L476 80, F303/F103CB 72, WB55 64/128, M33 quintet +
L562 110-250 post-§307 TB, N657 pace1 794.9); H7 blinky pace1
479.5/480.0 at clock (H750VB 612.4 = slope-overshoot artifact
class §234t, pace2 749.7 < 960 target); heavy guests are
throughput-capped at both paces (eth 136.6-232.0 pace1 post-§306
paint fix, comprehensive 26.6-27.1, audio 30.7-33.9, Arduino
9.3-39.5 class); N657 pace2 1066.0 (0.67x1600, §308 ceiling —
exec-only ~1201 < 1600, not claimed at 2x). H745 dual-test is a
two-core handshake shape (19.6/21.3). Per-chip (guest [class]
pace1/pace2 MIPS medians; rounds pace1/pace2; visit loads):

F407VG eth_http [eth] 136.6/150.8 MIPS (r 158.9,114.2 / 189.6,112.0; load 5.23,19.81)
F401CE audio_play_test_f401 [audio] 33.9/34.1 MIPS (r 32.0,35.7 / 32.9,35.3; load 16.41,14.25)
F411CE audio_play_test_f411 [audio] 33.6/35.4 MIPS (r 34.2,33.0 / 35.8,35.0; load 5.23,5.36)
F407VE comprehensive_test [comprehensive] 26.6/23.3 MIPS (r 27.2,26.0 / 25.8,20.8; load 4.78,4.74)
F413ZH comprehensive_test_f413 [comprehensive] 27.1/26.4 MIPS (r 27.0,27.1 / 27.2,25.6; load 5.2,5.25)
F405RG eth_http_f405 [eth] 168.8/269.1 MIPS (r 169.6,168.0 / 277.2,261.0; load 4.9,5.07)
F405VG eth_http_f405vg [eth] 168.0/285.4 MIPS (r 168.0,168.0 / 245.8,324.9; load 5.61,6.23)
F415OG eth_http_f415og [eth] 168.2/282.3 MIPS (r 168.4,168.0 / 284.5,280.1; load 5.73,5.43)
F412CE audio_play_test_f412 [audio] 31.1/30.6 MIPS (r 32.6,29.6 / 31.2,30.0; load 5.33,5.12)
F417IG eth_http_f417 [eth] 168.6/302.4 MIPS (r 168.0,169.1 / 297.7,307.0; load 5.24,5.45)
F446RE audio_play_test_f446 [audio] 30.7/28.5 MIPS (r 31.1,30.3 / 31.3,25.7; load 5.82,5.64)
F429ZI eth_http_f429 [eth] 201.9/238.7 MIPS (r 181.3,222.6 / 224.3,253.1; load 5.96,6.11)
F469II eth_http_f469 [eth] 180.7/344.0 MIPS (r 179.9,181.4 / 346.4,341.6; load 6.09,5.56)
F746ZI eth_http_f746 [eth] 217.1/323.6 MIPS (r 216.0,218.1 / 319.5,327.8; load 5.32,5.03)
F767ZI arduino_nucleo_f767zi [arduino] 39.2/39.5 MIPS (r 38.7,39.6 / 39.6,39.5; load 4.87,4.85)
F756ZG eth_http_f756 [eth] 218.2/326.6 MIPS (r 218.5,218.0 / 326.3,327.0; load 5.1,4.92)
F765II arduino_generic_f765ii [arduino] 32.2/33.5 MIPS (r 35.0,29.5 / 34.8,32.2; load 5.69,5.88)
F769II eth_http_f769 [eth] 232.0/240.9 MIPS (r 252.6,211.4 / 244.8,236.9; load 6.33,6.39)
WB55RG blinky_wb55 [blinky] 64.0/128.0 MIPS (r 64.0,64.0 / 128.0,128.0; load 6.38,6.45)
WB09KE arduino_nucleo_wb09ke [arduino] 35.2/35.2 MIPS (r 35.6,34.9 / 34.6,35.7; load 6.19,6.09)
WB05KZ arduino_generic_wb05kz [arduino] 36.0/36.0 MIPS (r 34.7,37.3 / 34.9,37.2; load 5.92,6.09)
G474RE blinky_g474 [blinky] 170.1/340.1 MIPS (r 170.1,170.0 / 340.0,340.2; load 5.85,5.96)
G491RE blinky_g491 [blinky] 170.0/340.0 MIPS (r 170.0,170.0 / 340.0,340.0; load 6.04,6.19)
G431KB arduino_nucleo_g431kb [arduino] 35.0/37.3 MIPS (r 34.5,35.6 / 35.2,39.4; load 6.16,6.1)
F207VE blinky_f207 [blinky] 120.0/240.0 MIPS (r 120.0,120.0 / 240.0,240.0; load 5.78,5.54)
L476RG blinky_l476 [blinky] 80.0/160.2 MIPS (r 80.0,80.0 / 160.3,160.0; load 5.5,6.06)
L432KC arduino_nucleo_l432kc [arduino] 25.9/32.8 MIPS (r 21.7,30.1 / 30.4,35.2; load 6.35,6.6)
F303RE blinky_f303 [blinky] 72.0/144.0 MIPS (r 72.0,72.0 / 144.0,144.0; load 7.5,7.99)
H743ZI blinky_h743 [blinky] 479.5/883.3 MIPS (r 479.1,479.9 / 876.7,889.9; load 7.65,7.22)
H742II blinky_h742 [blinky] 480.0/914.2 MIPS (r 480.0,480.0 / 900.9,927.6; load 7.02,7.41)
H750VB blinky_h750 [blinky] 612.4/749.7 MIPS (r 744.5,480.2 / 719.2,780.2; load 7.49,7.16)
F103CB blinky_f103 [blinky] 72.0/144.0 MIPS (r 72.0,72.0 / 144.0,144.0; load 6.98,6.99)
F042F6 arduino_cantact_f042f6 [arduino] 37.5/36.6 MIPS (r 35.3,39.7 / 33.8,39.5; load 6.72,6.68)
F072RB arduino_nucleo_f072rb [arduino] 35.4/26.0 MIPS (r 36.4,34.4 / 33.8,18.3; load 6.43,6.13)
F030R8 arduino_nucleo_f030r8 [arduino] 32.2/35.0 MIPS (r 32.7,31.7 / 37.1,33.0; load 6.62,6.33)
G071RB arduino_nucleo_g071rb [arduino] 37.4/24.9 MIPS (r 37.4,37.4 / 37.3,12.6; load 5.94,5.8)
H745ZI h745_dual_test [dual] 19.6/21.3 MIPS (r 15.1,24.1 / 22.1,20.5; load 7.54,9.92)
U585AI m33_blinky_u585ai [m33-blinky] 160.1/313.6 MIPS (r 160.1,160.2 / 312.2,315.1; load 11.8,13.31)
U575ZI m33_blinky_u575zi [m33-blinky] 160.0/317.7 MIPS (r 160.0,160.0 / 316.0,319.4; load 14.49,16.4)
H563ZI m33_blinky_h563zi [m33-blinky] 348.8/309.8 MIPS (r 326.1,371.4 / 388.5,231.0; load 17.01,20.25)
H573 m33_blinky_h573 [m33-blinky] 250.0/330.8 MIPS (r 249.8,250.2 / 296.5,365.0; load 22.96,21.36)
L552ZE m33_blinky_l552ze [m33-blinky] 109.9/220.0 MIPS (r 109.8,110.1 / 220.0,220.0; load 20.54,19.75)
L562 m33_blinky_l562 [m33-blinky] 110.0/219.9 MIPS (r 110.0,110.0 / 219.9,220.0; load 17.21,15.33)
N657X0 n657_blinky [n657-blinky] 794.9/1066.0 MIPS (r 800.2,789.5 / 1047.1,1085.0; load 13.64,11.93)
F427ZG fpu_test_f427.bin [node-fpu] 41.1n/41.1n MIPS node-unpaced ×2 (r 41.6,40.6; load 2.77,2.63)
F439ZI fpu_test_f439.bin [node-fpu] 40.4n/40.4n MIPS node-unpaced ×2 (r 41.0,39.7; load 2.5,2.38)
F410RB fpu_test_f410.bin [node-fpu] 40.2n/40.2n MIPS node-unpaced ×2 (r 41.1,39.4; load 2.75,2.69)
G030C8 blinky_g030.bin [node-blinky] 40.5n/40.5n MIPS node-unpaced ×2 (r 41.6,39.4; load 2.79,2.73)
G070RB blinky_g070.bin [node-blinky] 39.4n/39.4n MIPS node-unpaced ×2 (r 38.5,40.2; load 2.59,2.62)
L052 blinky_l052.bin [node-blinky] 37.5n/37.5n MIPS node-unpaced ×2 (r 37.3,37.7; load 1.78,1.72)
U031 blinky_u031.bin [node-blinky] 37.8n/37.8n MIPS node-unpaced ×2 (r 37.8,37.8; load 1.66,1.69)
C031 blinky_c031.bin [node-blinky] 36.8n/36.8n MIPS node-unpaced ×2 (r 37.9,35.8; load 2.03,1.95)
F103C8 blinky_f103.bin [node-blinky] 290.1n/290.1n MIPS node-unpaced ×2 (r 288.5,291.7; load 2.91,2.84)
L496 blinky_l496.bin [node-blinky] 281.4n/281.4n MIPS node-unpaced ×2 (r 285.4,277.4; load 3.06,2.97)
Nothing committed (ban).

## 310. Page-boot lane: §309 node-tier 10 chips now boot page-side; pace cells measured (2026-12-16)

Scratch `.pw-scratch/pageboot/` (census.txt, probe_boot.mjs,
prefix_g070.log, pace_probe.mjs + pace_results.jsonl/pace_run.log,
boot_banner.mjs + banner_results.jsonl/banner_run.log, binder.mjs +
binder_run.log). Vendor v317 (test_versions PASS at start/close;
wasm 48d17f8b… unchanged — no Rust touched, no rebuild).

Root cause (one chip end-to-end, G070RB, reproduced pre-fix on system
Chrome: status `unknown preset ?fw=blinky_g070 (not in dropdown)`,
stFw `—`, inst 0, boardSelect correctly stm32g070rb): census over all
10 chips showed board records + BOARD_OF_FIRMWARE/BOARDS_OF_FIRMWARE +
clock fields were already correct for F427ZG/F439ZI/F410RB/G030C8/
G070RB/L496, and firmware.js already carried their blinkies — the
hole was `site/console.html`'s static fwSelect `<option>` list (and
custom-dropdown entries), which predates the finalboards presets:
app.js's deep-link path sets `$('fwSelect').value = preset`, fails,
and never boots (the §309 waitForFunction timeouts). L052/U031/C031
additionally had no bundle key, no make_firmware entry, and no
BOARD_OF/BOARDS_OF mapping (bins existed in
firmware/blinky_finalboards2/); F103C8 had a board record but no own
preset (blinky_f103 maps to stm32f103cb only).

Fix (minimal, defaults for existing presets unchanged):
- tools/make_firmware.mjs +7 entries (blinky_l052/u031/c031 from
  blinky_finalboards2, blinky_f103c8 = blinky_f103.bin clone,
  fpu_test_f427/f439/f410 fam bins); regenerated site/firmware.js
  598->605 keys, diff = exactly the 7 inserted lines (verified vs
  pre-edit copy; firmware-doom.js unchanged).
- site/boards.js: BOARD_OF_FIRMWARE + BOARDS_OF_FIRMWARE entries for
  the 7 new keys (blinky_f103c8->stm32f103c8 etc).
- site/console.html: hidden fwSelect options + custom-dropdown
  entries for the 10 blinkies + 3 fpu presets.
- site/app.js: ?v= bumps boards 22->23, firmware 54->55 (re-checked;
  test_versions PASS @v317, 22 refs/11 groups).

Proof (system Chrome 154, ?fw=&board=&pace=max, RAM >=4GiB gate per
chip, load recorded): banner sweep 13/13 (all 10 blinkies reach guest
UART banner/tick lines — === Blinky G070/L052/U031/C031/G030 ===
tails captured verbatim; F427/F439/F410/L496/F103C8 tick lines at
capture; fpu trio prints FPU all PASS). Pace sweep (pacematrix recipe,
2 rounds x pace1/pace2 5s windows), medians for parent merge into the
Speed @1x/@2x rows (cells NOT edited here):

| Chip | Guest | pace1 MIPS (×) | pace2 MIPS (×) | rounds pace1/pace2 | loads |
|---|---|---|---|---|---|
| F427ZG | blinky_f427 | 180.0 (1.00x) | 360.1 (1.00x) | 180.0,180.0 / 360.1,360.0 | 4.1,4.5 |
| F439ZI | blinky_f439 | 180.1 (1.00x) | 360.1 (1.00x) | 180.0,180.1 / 360.0,360.2 | 4.7,5.0 |
| F410RB | blinky_f410 | 100.0 (1.00x) | 199.9 (1.00x) | 100,100 / 199.9,200 | 4.8,5.4 |
| L496 | blinky_l496 | 80.0 (1.00x) | 160.1 (1.00x) | 80,80 / 160.1,160 | 7.1,7.1 |
| F103C8 | blinky_f103c8 | 72.0 (1.00x) | 144.0 (1.00x) | 72,72 / 144,144 | 5.2,5.8 |
| L052 | blinky_l052 | 30.6 (0.96x) | 33.8 (0.53x) | 29.2,32.0 / 30.6,36.9 | 7.0,7.0 |
| C031 | blinky_c031 | 40.0 (0.83x) | 40.1 (0.42x) | 39.6,40.3 / 39.9,40.3 | 6.8,6.1 |
| U031 | blinky_u031 | 33.8 (0.60x) | 34.2 (0.31x) | 31.2,36.3 / 29.1,39.3 | 10.1,10.6 |
| G070RB | blinky_g070 | 36.2 (0.57x) | 34.3 (0.27x) | 34.0,38.5 / 34.8,33.8 | 5.7,6.4 |
| G030C8 | blinky_g030 | 35.3 (0.55x) | 33.4 (0.26x) | 36.8,33.9 / 35.9,30.8 | 5.5,5.4 |

Gate-exact 1.00x at both paces on F427/F439/F410/L496/F103C8 (TB
exec >> clock). The M0+ five are pace-invariant ~33-40 MIPS =
exec-bound (binder census below); their uncapped cells remain with
the pacematrix uncapped lane (this probe windowed pace1/2 only).

Binder census (node TB_DIAG diagnostic, binder.mjs): G070RB and L052
tb=true vs tb=false sustained identical (39.8 vs 40.5 / 35.6 vs 35.2
MIPS) with tbDiag attempts=0 — TB never engages: emulator.js:2346
`tbEnabled = ... && !strictCm3 && !strictCm0 && ...` excludes the
whole strict_cm0 class (G030/G070/L052/U031/C031 boards all carry
strict_cm0:true; F103C8 strict_cm3 is likewise excluded but its
interp shape fusions sustain 290 MIPS node-tier, hence gate-exact).
Shape for the translator lane: either admit proven-16-bit shapes
under strict_cm0 per-submit (classify already declines wide forms)
or accept interp ~35-40 MIPS as the M0+ ceiling (pace1 <1.0x at
56-64 MHz clocks is then structural). NOT fixed here per brief.
Regression spot F407VG-reg (blinky_f407g, 1 round): pace1 29.3 /
pace2 32.8 MIPS at load 6.2 — TB engages (attempts 36 warmup) but
execFail=134 + cacheDecl dominate, interpNs >> execNs, sustained
31-33 MIPS both arms (node diag): the blinky_f407g uart_puts/delay
nested-loop shape (§303/§304 decline family, topDecl PCs in the
0x08000180 uart_puts area) — distinct from the pacematrix F407VG
eth_http cell (136.6/150.8), which is unaffected. Routed to the TB
shape lane with the strict_cm0 gate question.

Gates: test_versions PASS @v317 (boards v23, firmware v55);
board-matrix filtered `blinky` pass=25 fail=0; test_finalboards1
PASS; test_blinky_f407g PASS; test_stm32f4_api PASS (exit 0). No
matrix cells edited (§310 proposes the 10x2 cells above for parent
surgery). Orphan chromes from probes killed (sibling-lane chromes
untouched). Nothing committed (ban).

## 311. Heavy-guest exec census + interp self-branch fusion landed: comprehensive/Arduino spin guests gate-exact at both paces (2026-12-16)

Scratch `.pw-scratch/heavyexec/` (census_node.mjs, page_probe.mjs diag
site copy with pacefix patch + forced TB_DIAG, node_*/page_* logs,
cargo_full_r*.log). Vendor v317 start -> v318 close (test_versions
PASS at both; wasm web 9fe97ddb..., pkg 968ef247...; 50 SVDs
backup/restore cmp-identical).

Census (page diag site, frozen 48d17f8b... bytes; node TB_DIAG
diagnostic arms; load1 3.3-7.4, powersave):

| guest | pace max | pace1 | pace2 | step wall split | binder |
|---|---|---|---|---|---|
| comprehensive_test_f413 | 20.7 MIPS | 0.197x | 0.102x | exec 99.5%, tb interpNs=all, execCalls=0 | 100% PC at `b .` 0x800122c (main end spin) |
| arduino_nucleo_f767zi | 33.2 MIPS | 0.151x | 0.071x | exec ~99.5% | 100% PC at `b .` 0x800030e (loop() tail) |
| audio_play_test_f401 | 22.9-29.2 | 0.348x | 0.167x | exec 97-98%, dev ~0.9%, TB execCalls~0 | interp sample loop 0x8000136-14a (TB cacheDecl/shortDecl decline; fused_poll covers poll triple only) — sibling TB lane owns admission |
| eth_http F407 | 224.4 | 1.005x | 0.657x | exec 88% (TB execNs~interpNs), eth svc 7.1% | TB decline 0x8000902 RX poll (cacheDecl 61,711/5s) — sibling-owned; interp fallback half of exec |

Landed (interp scope only; tb_xlate.rs untouched — sibling lane's
entry-top self-branch TB admission in the same tree is complementary):
`fused_selfbranch` (thumb.rs) + gate arms (mod.rs): taken B.n/B.cond/
B.W to own address bulk-charges min(budget,32768) with pc/flags/regs/
cycles exact, ART via art_fetch_seq (memcntdn class). Two defects
found by the existing suite and fixed in-lane: (1) delivery starvation
— 12 cpu pins red (basepri/faultmask/fp/irq handlers never entered
within budget because the spin charge ate the budget before delivery);
fix: bail when `pending_ready` (deliverable IRQ now), bulk only while
nothing can deliver. (2) UDF alias — 0xDEFE (udf #254) decodes as
B.cond-AL self-target; fix: cc>=14 never fuses (m3_strict_
undef_usagefault pin). Pins (5, `fused_selfbranch_*`): b-spin bulk
exact (pc/flags/cycles + fire counter), B.cond taken/fallthrough,
B.W spin (F7FF BFFE — BFFF targets pc+2, caught by pin), delivery
yield (bulk while BASEPRI-masked, handler within budget after
unmask), ART stalls exact (n+5 through art_run).
Gates (flock, LTO=off, JOBS=1, single-threaded): fused_selfbranch
5/5; basepri 6/6; full lib 1463 pass / 1 fail (adc_dr_completion
solo-green = §291 documented flake) / 1 ign. Both wasm targets
rebuilt (wasm-opt -O4), vendor ?v=317->318 (9 refs/4 files,
re-checked), test_versions PASS; board matrix filtered
(comprehensive_test+blinky) 37/0 on v318 bytes.

Post-fix verdicts (page diag, v318 bytes copied into scratch site;
node TB-off arms isolate the interp fusion): comprehensive_f413
interp 24.4 -> 5847.5 MIPS node, page pace1 100.0 (1.000x) / pace2
200.0 (1.000x), max window 2684.6 (TB path engaged via sibling
admission; interpNs=0 in pace windows); arduino_f767zi interp
37.9 -> 6750.5 MIPS node, page pace1 216.0 (1.000x) / pace2 432.1
(1.000x). Audio spot unchanged (0.332x/0.192x, load noise); eth spot
single-window (pace1 0.985x, pace2 0.303x vs 0.657x base — pace2
window variance class, no claim; sibling AB logs in tbstretch/).
Matrix values for parent surgery (cells NOT edited here): F413ZH
comprehensive pace1 100.0 (1.00x), pace2 200.0 (1.00x); F767ZI
arduino pace1 216.0 (1.00x), pace2 432.1 (1.00x) — other
comprehensive/arduino boards share the `b .` tail shape and likely
flip identically, but only these two were page-measured; pacematrix
re-run owns the rest. Residuals: audio sample-loop + eth RX-poll
interp/TB admission = sibling TB-stretch lane (their tb_xlate diff
in tree at close); generic straight-line backedge interp fusion
considered and NOT landed (delivery semantics + sibling overlap).
Nothing committed (ban).

## 312. Speed uncapped row filled 54/54: uniform pace=max sweep (2026-12-16)

Scratch `.pw-scratch/pacematrix/` (uncapped_probe.mjs, uncapped_results.jsonl
110 lines, run_uncapped{,2,3}.sh + uncapped_run.log, aggregate.py/surgery.py
updated in-lane, bak-uncapped/ pre-edit copies). Fill path: §309's pending
`Speed uncapped (flat-out capability)` row (`…` x54) -> measured -> 54/54
filled page cells in BOTH FEATURES+AGENTS blocks (byte-identical), checker
55 rows/0 bad at close. No product code touched; no Rust, no rebuild by
this lane (sibling lanes swapped site wasm mid-sweep, see eras below).

Method (mirrors §309 page recipe via page_probe shapes): system Chrome 154,
`?fw=<same guest per chip as §309>&board=<own map>&pace=max`, #stInst
recorder, setPace(max) settle 1.6 s, one 5 s window discarding 0.8 s,
u32-unwrap slope analysis, 2 adjacent rounds, median (= mean of 2 rounds).
Sequential single heavy process (probe browser+server killed per chip in
its finally), MemAvailable >=4 GiB gate sleep-polled per chip, loadavg
recorded per visit. Cell format `MIPS (multiple×)`, multiple = displayed
(1dp) MIPS / clock; throttle ratios likewise from displayed MIPS — fixing
aggregate.py to that law first reproduced the then-current throttle rows
byte-identically (raw-median ratios differed at F746ZI/WB09KE/F030R8/G070RB
half-way cases; verified 0 diffs before any measurement). Surgery after
EACH chip (aggregate -> surgery -> verify.py 0 bad + block cmp), crash-safe
from uncapped_results.jsonl (resume-aware: skip chips with both pacemax
rounds). Steering mid-sweep (§310): the 10 ex-node-tier chips boot
page-side after the pageboot lane, and parent had imported their §310 pace
visits into page_results.jsonl; re-derivation then yields PAGE throttle
cells for them (180.0/360.1 etc, no `n` — confirmed in matrix) and their
uncapped cells were page-measured here (blinky_f427/f439/f410/g030/g070/
l052/u031/c031/f103c8/l496), replacing the initial node-copy fills. A
sibling lane also appended the two Busy MIPS rows mid-sweep (loop1
SURGFAIL at WB05KZ on the end-marker assertion); surgery.py fixed to
replace only the 3 Speed rows and preserve Busy rows verbatim. Loop2/
loop3 resumed cleanly; app-crash resume audited the live loop (PID
1190168) and let it continue. Two error rounds re-measured: F756ZG
browser-closed (loop2 retry) and H745ZI boot waitForFunction timeout
(loop3 retry of round 0 only; its median therefore spans two wasm eras,
flagged below).

Wasm eras (per-visit sha256-12 recorded in every visit; sibling rebuilds
swapped site bytes mid-sweep — noted, not chased, per brief): v317
48d17f8b9324 x75 visits (F407VG..G071RB + H745ZI round1), intermediate
79fbcf57186b x7 (U585AI/U575ZI/H563ZI + H573 round0), v318-era 9fe97ddb
x16 (H745ZI round0, H573 round1, L552ZE/L562/N657X0/F427ZG/F439ZI/
F410RB/G030C8), intermediate 1425e65e x4 (G070RB/L052), 968ef247af65 x8
(U031/C031/F103C8/L496; also the site/vendor sha at close, vendor v318,
test_versions PASS). ERA CONSEQUENCE (disclosed, parent owns refresh):
the §311 fused_selfbranch landing falls mid-sweep, so spin-tail guests
measured pre-fusion keep pre-fusion uncapped values (comprehensive
F407VE 22.1 / F413ZH 20.1, arduino F767ZI 30.8 / F765II 35.3, WB09KE
38.9 / WB05KZ 41.7, G431KB 36.0, L432KC 36.3, F042F6/F072RB/F030R8/
G071RB 34.8-39.5 class) while post-fusion spin-tail blinkies read
thousands (G030C8 3110.4, G070RB 2062.2). Blinky delay loops already
read ~900-1000 MIPS on v317 bytes (TB path). No old-era numbers were
mixed into cells; every cell is this sweep's measurement on the bytes
noted per chip below. PARENT WARNING: do not re-run pacematrix
aggregate/surgery until the §311 throttle merges are reconciled into
page_results.jsonl — aggregate takes the first-2 pace visits per chip
(only §309 visits present for F413ZH/F767ZI), so a re-run would revert
parent's merged §311 throttle cells (F413ZH 100.0/200.0, F767ZI
216.0/432.1); the uncapped row itself is complete and needs no re-run.
FEATURES footnote `n`/`…` clauses are superseded for the Speed rows
(no `n` cells remain; uncapped complete) — footnote left to parent/
busy-lane sync per brief (format unchanged).

Per-chip uncapped (guest [class] cell; rounds MIPS; loads; wasm era):

F407VG eth_http [eth] 235.6 (1.40×) (255.6,215.7; 4.86,4.95; 48d17f8b)
F401CE audio_play_test_f401 [audio] 26.9 (0.32×) (26.6,27.2; 4.75,5.03; 48d17f8b)
F411CE audio_play_test_f411 [audio] 29.8 (0.30×) (29.9,29.6; 5.63,5.50; 48d17f8b)
F407VE comprehensive_test [comprehensive] 22.1 (0.13×) (22.6,21.6; 5.50,5.54; 48d17f8b)
F413ZH comprehensive_test_f413 [comprehensive] 20.1 (0.20×) (21.0,19.3; 5.46,5.70; 48d17f8b)
F405RG eth_http_f405 [eth] 224.3 (1.34×) (212.8,235.8; 6.04,6.49; 48d17f8b)
F405VG eth_http_f405vg [eth] 212.2 (1.26×) (214.1,210.3; 6.45,7.13; 48d17f8b)
F415OG eth_http_f415og [eth] 256.6 (1.53×) (271.0,242.3; 7.12,7.03; 48d17f8b)
F412CE audio_play_test_f412 [audio] 24.7 (0.25×) (24.5,24.9; 7.02,6.87; 48d17f8b)
F417IG eth_http_f417 [eth] 219.1 (1.30×) (234.7,203.5; 10.73,9.86; 48d17f8b)
F446RE audio_play_test_f446 [audio] 33.9 (0.19×) (33.3,34.5; 7.60,7.23; 48d17f8b)
F429ZI eth_http_f429 [eth] 311.5 (1.73×) (314.0,309.0; 6.43,6.31; 48d17f8b)
F469II eth_http_f469 [eth] 292.3 (1.62×) (298.7,285.9; 5.16,4.99; 48d17f8b)
F746ZI eth_http_f746 [eth] 244.1 (1.13×) (276.0,212.2; 5.80,5.92; 48d17f8b)
F767ZI arduino_nucleo_f767zi [arduino] 30.8 (0.14×) (30.1,31.5; 6.22,6.71; 48d17f8b)
F756ZG eth_http_f756 [eth] 296.8 (1.37×) (310.3,283.3; 6.43,4.63; 48d17f8b)
F765II arduino_generic_f765ii [arduino] 35.3 (0.16×) (39.1,31.5; 6.47,6.35; 48d17f8b)
F769II eth_http_f769 [eth] 287.4 (1.33×) (294.7,280.1; 4.98,4.82; 48d17f8b)
WB55RG blinky_wb55 [blinky] 921.0 (14.39×) (939.8,902.1; 4.78,4.43; 48d17f8b)
WB09KE arduino_nucleo_wb09ke [arduino] 38.9 (0.61×) (39.0,38.8; 5.04,6.90; 48d17f8b)
WB05KZ arduino_generic_wb05kz [arduino] 41.7 (0.65×) (41.7,41.6; 4.39,4.44; 48d17f8b)
G474RE blinky_g474 [blinky] 939.6 (5.53×) (988.3,891.0; 4.13,4.35; 48d17f8b)
G491RE blinky_g491 [blinky] 810.6 (4.77×) (755.8,865.5; 5.15,5.62; 48d17f8b)
G431KB arduino_nucleo_g431kb [arduino] 36.0 (0.21×) (35.4,36.5; 5.24,5.14; 48d17f8b)
F207VE blinky_f207 [blinky] 938.7 (7.82×) (938.7,938.6; 4.89,4.82; 48d17f8b)
L476RG blinky_l476 [blinky] 877.7 (10.97×) (853.3,902.1; 4.68,5.36; 48d17f8b)
L432KC arduino_nucleo_l432kc [arduino] 36.3 (0.45×) (37.6,35.0; 5.41,4.97; 48d17f8b)
F303RE blinky_f303 [blinky] 1000.8 (13.90×) (975.2,1026.4; 4.75,4.93; 48d17f8b)
H743ZI blinky_h743 [blinky] 950.8 (1.98×) (987.4,914.3; 5.22,4.96; 48d17f8b)
H742II blinky_h742 [blinky] 908.2 (1.89×) (926.5,889.9; 4.88,4.89; 48d17f8b)
H750VB blinky_h750 [blinky] 903.2 (1.88×) (891.0,915.5; 5.20,5.75; 48d17f8b)
F103CB blinky_f103 [blinky] 306.1 (4.25×) (307.6,304.7; 5.78,5.79; 48d17f8b)
F042F6 arduino_cantact_f042f6 [arduino] 39.5 (0.82×) (38.9,40.1; 4.38,4.94; 48d17f8b)
F072RB arduino_nucleo_f072rb [arduino] 36.3 (0.76×) (34.1,38.5; 4.41,4.54; 48d17f8b)
F030R8 arduino_nucleo_f030r8 [arduino] 34.8 (0.72×) (35.5,34.0; 4.54,4.90; 48d17f8b)
G071RB arduino_nucleo_g071rb [arduino] 38.0 (0.59×) (40.0,35.9; 5.57,5.48; 48d17f8b)
H745ZI h745_dual_test [dual] 35.8 (0.07×) (42.8,28.9; 10.30,4.17; 9fe97ddb/48d17f8b split-era)
U585AI m33_blinky_u585ai [m33-blinky] 621.8 (3.89×) (463.7,779.9; 4.71,7.96; 79fbcf57)
U575ZI m33_blinky_u575zi [m33-blinky] 518.2 (3.24×) (463.2,573.2; 8.61,9.36; 79fbcf57)
H563ZI m33_blinky_h563zi [m33-blinky] 768.5 (3.07×) (707.1,829.9; 10.69,12.42; 79fbcf57)
H573 m33_blinky_h573 [m33-blinky] 878.2 (3.51×) (889.9,866.6; 11.34,10.68; 79fbcf57/9fe97ddb split-era)
L552ZE m33_blinky_l552ze [m33-blinky] 944.8 (8.59×) (938.7,950.9; 8.97,8.58; 9fe97ddb)
L562 m33_blinky_l562 [m33-blinky] 405.6 (3.69×) (373.4,437.8; 7.96,10.47; 9fe97ddb)
N657X0 n657_blinky [n657-blinky] 548.4 (0.69×) (536.9,559.9; 14.26,14.72; 9fe97ddb)
F427ZG blinky_f427 [blinky] 914.3 (5.08×) (914.3,914.3; 10.36,9.45; 9fe97ddb)
F439ZI blinky_f439 [blinky] 934.2 (5.19×) (939.8,928.7; 5.58,5.38; 9fe97ddb)
F410RB blinky_f410 [blinky] 951.4 (9.51×) (963.0,939.8; 5.01,4.85; 9fe97ddb)
G030C8 blinky_g030 [blinky] 3110.4 (48.60×) (3096.3,3124.5; 4.87,5.04; 9fe97ddb)
G070RB blinky_g070 [blinky] 2062.2 (32.22×) (1733.1,2391.4; 5.64,7.98; 1425e65e)
L052 blinky_l052 [blinky] 22.0 (0.69×) (21.2,22.8; 8.95,9.75; 1425e65e)
U031 blinky_u031 [blinky] 35.9 (0.64×) (36.3,35.5; 12.20,10.94; 968ef247)
C031 blinky_c031 [blinky] 19.6 (0.41×) (19.5,19.8; 10.95,12.50; 968ef247)
F103C8 blinky_f103c8 [blinky] 158.5 (2.20×) (184.0,133.0; 13.66,13.29; 968ef247)
L496 blinky_l496 [blinky] 628.0 (7.85×) (597.3,658.6; 14.45,15.06; 968ef247)

Gates at close: verify.py data rows 55 / bad rows 0 (Busy rows still
`…` pending in the sibling lane); FEATURES==AGENTS chip-matrix blocks
byte-identical; uncapped row 54/54 filled (0 `…`), no `n` cells remain
in any Speed row; test_versions PASS (vendor v318, __doomVer 256).
Spot re-derivation check (pre-steering results): throttle rows matched
the then-current matrix byte-identically with zero diffs except
uncapped fills. Loads ranged 4.1-15.1 (loaded box throughout; sibling
sweeps concurrent — RAM gate held >=4 GiB per chip start, gate waits
logged in uncapped_run.log). Nothing committed (ban).

## 313. TB stretch (§§303/308 shapes 2+3): eth enclosing assist reverted on page evidence; self-branch + strict16 admitted

Scratch `.pw-scratch/tbstretch/` (probe_rx/probe_eth/probe_blinky/
probe_strict{,2}, census/ab_eth_*/page_eth_*/page_g070_*/page_l052_*/
page_fpu_fix logs, cargo_full{,2}.log, emulator_fix*.js backups,
svdbak/). Vendor v317 at resume -> v319 at close (sibling §311 lane
took v318 mid-lane; this lane bumped 318->319 re-checked, 9 refs;
emulator.js v74->75 for the strict gate; test_versions PASS @v319,
wasm sha256 968ef247... both targets). Loads 4.4-7.1 during benches
(storm-class, recorded per run); RAM >=4 GiB gate sleep-polled.

Shape 1 (eth RX 0x8000902) — REVERTED CLEAN, census only. The §303
"plan_span declines" framing does not survive probing: the translator
already admits BOTH shapes (meta_at_direct at top 0x8f8 exit65, at
0x902 exit13, node-verified on v317 bytes). The decline is driver-side
precedence: tbTryLoop at 0x902 takes the short inner loop (beq@0x91a
latch, ~4-10 insts/hit via bmi/cbnz true exits), tbShort declines it
permanently (cacheDecl 267,884/20s census), and the enclosing outer
shape (top 0x8f8, entry 0x902, ~8000 insts/hit via the 0x972 entry
already hitting 2.2B insts) is never tried — tbMidLatch returns the
first latch candidate and its 64B forward window cannot even see the
outer latch at +118B. An enclosing-candidate assist (skip tried tops,
widen TB_FWD to a full body) measured NODE +15% interleaved (fix
280.2/266.6 vs base 235.5/238.9 MIPS, cacheDecl 230k->69k, hitInst@902
515M) but PAGE NEGATIVE in three interleaved pairs (pace2 medians
fix 245.0 vs base 290.6; uncapped fix 278.1/251.1 vs base 313.1 MIPS —
the wider discovery reads tax every declined submit on the page
worker path). Brief bar is >=10% page gains: NOT met -> assist +
TB_FWD widening reverted byte-clean (emulator.js back to lane-start
form, ?v= restored then re-bumped only for shape 3). Reopen with a
cheaper discovery (memoized enclosing top per pc, no wider reads).

Shape 2 (fpu sustained) — LANDED. Census correction: fpu_test's
sustained window is not wide-ALU/VFP loop work (the guest runs once,
~100k insts) but the done-spin `b .` at 0x800055a (and _start
0x800004c, Default_Handler 0x8000040). The flat scan now latches an
entry-top (hw==0) unconditional self-branch as an empty-body loop —
sound only there (fuel-out resume at the top re-executes nothing);
deeper/conditional self-branches still decline. Pins: Rust
self_branch_top_is_empty_loop (mirror+direct, deep/cond guards) +
loop_shapes updated to the new law; node section 7 (meta, run(100000)
kind-2 exact count, regs/flags untouched). Fail-pre: node 2 FAIL +
Rust assert red pre-fix. Post: node fpu_f401 sustained 28.6 ->
2295 MIPS (272,947 TB hits at 0x800055a, interpMs 7ms); page
fpu_test_f410 gate-exact pace1 100.0/100.1, pace2 200.0 (confounded
honestly: §311's interp fused_selfbranch lands the same shape — the
node TB_DIAG hit census is the isolating evidence for TB admission).

Shape 3 (strict_cm0 admission, §310 binder steering) — LANDED.
classify gains strict16: every >=0xE800 prefix and CBZ/CBNZ Stops
(interpreter faults them under m0_strict per thumb.rs exec32/CBZ
gates; MRS/MSR/BL/barrier carve-outs are never translator-emitted).
Threaded explicit through layout_scan/build_tree/try_expand_leaf/
translate_at_impl; WasmCpu leaf methods pass self.cpu.m0_strict
(instance-correct). JS gate: blanket !strictCm0 lifted ONLY when the
leaf methods exist (free-fn fallback keeps the block); flat stays
excluded. Pins: Rust strict16_classify_and_leaf_shapes (wide Stop,
CBZ Stop, 16-bit loop forms, wide-first declines, hole-pass-through
shape); node section 8 emulator-level on stm32g070 strict board
(16-bit countdown translates hits>0 + exact RAM=10; wide ADD.W in a
loop faults in-interpreter: stopped, R0=4/R1=0/RAM untouched).
Fail-pre: E0061 (new API) + node strict16-loop-translates red
pre-rebuild. Page: G070RB fix pace1 64.0 (1.000x) / pace2 128.0
(1.000x) x2 rounds vs base-gate 38.9-42.3 (0.61-0.66x) / 41.6-42.8
(0.33x) same bytes — gate-exact both paces. L052 neutral (fix
0.984/0.963 + 0.517/0.469 vs base 0.959/0.938 + 0.533/0.486: guest
shape-bound elsewhere, no regression). Matrix cells NOT edited
(parent merges): G070RB proposed pace1 64.0 (1.00x), pace2 128.0
(1.00x); G030C8/U031/C031 share the gate/record shape (not
page-measured here); L052 unchanged.

§310 blinky_f407g spot censused on the reverted tree: guest completes
("Blinky F407G done"), hits=544, execFail=134 persists pre-existing
(zero-prefix hole exits in the uart_puts family; firstErr empty) —
not caused by this lane's deltas, no action.

Gates (flock, LTO=off, JOBS=1, single-threaded): tb_ filter green
(33+strict pin); full lib 1464 pass / 1 fail / 1 ign — sole fail
adc_dr_completion_paces_on_staged_samples solo-green (§291 flake
class; the 13 cpu::tests reds seen mid-lane were the sibling §311
lane's in-flight cpu edits, settled by close). Node on v319 bytes:
test_tb_xlate PASS 252, test_tb_fetch PASS 17, test_tb_flat PASS 28,
test_tb_runinst PASS, test_finalboards1 PASS; board matrix filtered
fpu_test TB=1 pass=11, eth_http TB=1 pass=13. Both wasm targets
rebuilt (flock, wasm-opt -O4), 50 SVDs backup/restore byte-identical
(aggregate 33d130c3...), test_versions PASS @v319. Nothing committed
(ban).

## 314. Audio sample-loop fusion landed: poll+body bulk in one dispatch, ~3x interp (2026-12-16)

Scratch `.pw-scratch/audioloop/` (census_prefix/postfix_node.log,
page_f401_{prefix,postfix}_r{1,2}.log, page_f446_*.log, svdbak/,
site-prefix/ pre-fix site copy). Vendor v319 at start -> v320 by
this lane (concurrent lane then bumped literals to v321 on the
merged tree; test_versions PASS @v321 at close, wasm sha still
228669a0... both targets). Conditions flagged storm throughout
(load1 4.3-19.3, powersave; RAM >=4GiB gate polled — early polls
2.0-3.5GiB under sibling FE lanes, proceeded flagged per §303
precedent with one heavy process at a time; cargo flock JOBS=1).

Census (guest bytes objdump F401 @0x08000136): per sample =
poll triple (LDR r3,[r4,#8] / LSLS#30 / BPL, ~1.5 attempts/sample
from the classic I2S SR ready_toggle) + CMP r0,r2 / UXTB r3,r2 /
STR r1,[r4,#12] / BEQ exit / LDRH.W r1,[r12,r3,lsl#1] / ADDS r2,#1 /
B poll-top = ~11.5 insns. fused_poll covered only the triple; the
other ~7 insns paid full run-loop dispatch each (node interp
29.7 MIPS, TB identical 29.4 — declined, exec ~97-98% per §311).

Landed (`fused_audioloop`, thumb.rs + mod.rs 0x6800 gate arm ahead
of fused_poll; tb_xlate.rs untouched): up to 256 samples per
dispatch executed arm-for-arm via mem.read32/write32/read16 with
shift_op/sub_flags/add_flags/cond_ok identical to the decoder arms
(SR toggle/DR capture-push/table-load side effects exact). Yields:
entry bail when an IRQ is deliverable + re-check every 32 samples
(§311 selfbranch law), deferred-fault stop after the faulting
access, self-modify guards (data addr in body range stops at the
exact insn boundary), ART charged per executed fetch (wide LDRH.W
at first halfword). Pins (3, fail-pre: E0382/E0308 compiles + the
budget assertions red on the first run via a pin-side SR-cell
offset bug, then green): fused_audioloop_bulk_exit_poll_exact
(regs/xpsr/cycles/DR-cell vs STEP_ONE-unfused oracle in bulk,
exit-beq and poll-never phases), fused_audioloop_yields_to_ready_irq,
art_fused_audioloop_matches_unfused (flash LATENCY=5 + 0 deltas equal).

Gates (flock, LTO=off, JOBS=1, single-threaded): audioloop 3/3;
full lib 1470 pass / 3 fail — fused_backedge_deferred_fault_*
+ fused_backedge_yields_* (sibling backedge lane pins, solo-green
5/5 = full-order flake class) + adc_dr_completion (solo PASS,
§291 documented flake); zero failures in audioloop paths. Both
wasm targets rebuilt (wasm-opt -O4; identical sha 228669a0...),
50 SVDs backup/restore byte-identical (33d130c3...), vendor
?v=319->320 re-checked (9 refs/4 files), test_versions PASS;
node test_audio_play PASS (69064 samples, sine shape exact) +
test_audio PASS (0x93C40) + test_blinky_f407g PASS; board matrix
filtered `audio` pass=22 fail=0 on shipped bytes.

Verdicts (node TB_DIAG diagnostic + page system Chrome 154,
interleaved pre-fix site-prefix vs product bytes, loads recorded):
node interp 29.7 -> 89.8 MIPS (3.0x, at heavier load 11-14).
F401CE (84 MHz) page medians of 2 rounds under storm (load
12-19): prefix pace1 22.5 MIPS (0.27x) / pace2 22.9 (0.14x) ->
postfix pace1 60.3 (0.72x) / pace2 68.7 (0.41x); node ceiling
89.8 > the 84 pace1 target, so quiet-host pace1 gate-exact is
expected (not claimed from storm windows). F446RE (180 MHz) spot
pair: prefix 25.4 (0.141x) / 25.0 (0.069x) -> postfix 59.7
(0.332x) / 66.1 (0.184x) at load ~10 — same ~2.5x shape, still
exec-bound below the 180/360 targets (honest ceiling, not pace2
at 2x). Matrix cells NOT edited (busyrows lane owns surgery):
proposed F401CE pace1 ~84-class quiet / storm 60.3 measured,
pace2 storm 68.7; F446RE pace1 59.7 / pace2 66.1 storm-measured.
Nothing committed (ban).

## 315. Flipper Zero demo page landed: full 1.5.1 CM4 boot + live LCD on WB55 map; WB55 SYSCFG_VREFBUF window defect blocks key EXTI (2026-12-16)

New files only (`site/flipper.html` + `site/flipper.js` +
`firmware/flipper_zero.bin`, official 1.5.1 full bin sha256
5fcf348c…; no console/index/make_firmware edits, no shared-file
?v= touches — imports emulator.js?v=75 + vendor ?v=322 as-is;
test_versions PASS 26 refs/12 groups @v322). Device-shaped page
(mirror of doom.html topbar/status/UART): live ST756x canvas from
emu.st756x.fb, D-pad/OK/Back buttons, TIM16 speaker tap -> WebAudio,
vibro PA8 poll, battery/charge from peers. Peers ported verbatim
from `.pw-scratch/fwhunt5d2/probe_cc1101.mjs`: BQ27220 stateful
gauge (26 DF commits, sealed, SOC75/3.84V/25C/1300mAh), BQ25896
charger (87 writes), CC1101 SpiRegFile size64 SPI1/PD0 + GDO0 PA1
02 6F drive, WB RNG 200k seed. Boot recipe (§247): step(200000)
to Startup complete, step(1)x400000, then step(1000) bursts —
with a new cadence refinement proven A/B in Chrome: boot slices
must be ONE 200k step per UART check; batching 8 overshoots the
Startup-complete point by up to 1.6M inst and re-enters the
corrupted state (frames=1 blank through 1.2B inst) while 1-step
slices boot clean (frames=4, Loader hooks + L1_Tv animation UART,
shot_run/shot_ok PASS, zero pageerrors, system Chrome 154
headless RAM-gated). Key GPIOs censused from ELF gpio_button_*
structs {port,mask}: up PB10, down PC6, left PB11, right PB12,
ok PH3, back PC13 (undriven IDR pullup bits match PB=0x5cc3/
PC=0x3c42; PH3 reads 0 undriven); page drives idle-high/press-low
(proven at IDR: PH=0x8 after drive). Speaker: TIM16_CH1/PB8
(0x40014400) polled per slice — 1276 polls in diag2, AudioContext
"running" after first press, zero guest beeps in boot/menu flows
(CR1=0 idle throughout; counter proof per fallback).
MODEL DEFECT (probe-verified, fix lane for parent): buttons do
not reach the guest. Node discrimination (inputtest x4: both
polarities, 12M-60M inst holds, early pulse in settle, fine
re-window — fb hash frozen, InputSrv 0/1000 task samples) +
minimal model test (exticrtest on blinky_wb55): WB55 SYSCFG is
named SYSCFG_VREFBUF in the SVD and mod.rs:2210 enables the
syscfg_base dispatch window only for SYSCFG/AFIO/SYSCFG_COMP/
SYSCFG_COMP_OPAMP, so the window never points at 0x40010000 —
guest CFGR1/EXTICR1-4 writes vanish (write 0x401 -> read 0),
EXTI port routing stays port-A, key lines never fire, InputSrv
blocks forever. C1IMR1/RTSR1/PR1 seats themselves work. Fix
prescription: add "SYSCFG_VREFBUF" to the mod.rs:2210 window-name
list (§210 precedent) + EXTICR-through-WB55-map pin; not landed
here (brief bounded this lane to the 3 new files). Full record
`.pw-scratch/flipperdemo/REPORT.md`. Nothing committed (ban).

## 316. WB55 SYSCFG_VREFBUF dispatch window fixed (§315 defect): EXTICR routing live (2026-12-16)

Parent fix lane for the §315 Flipper-demo defect. mod.rs window-name
list gained "SYSCFG_VREFBUF" (WB55 combined SYSCFG+VREFBUF block):
pre-fix the dispatch window never pointed at 0x40010000 on WB55 maps,
EXTICR1-4 writes vanished (probe-verified 0x401 -> read 0) and key
EXTI lines never routed off port A. Pin
wb55_syscfg_vrefbuf_window_exticr_through_map (seat + EXTICR1/4 bus
store through the stm32wb55xx map). Both wasm targets rebuilt
(flock, LTO=off, wasm-opt -O4), 50 SVDs backup/restore cmp-identical,
vendor v322->v323 (9 refs), test_versions PASS; test_blinky_f407g
PASS. Flipper demo buttons need a Chrome re-verify on v323 bytes
(guest IDR/drive proven §315; EXTI route now live in-model).
Flight-lane partial files (boards.js/console.html/firmware.js/
usbhost.js/make_firmware.mjs/betaflight bin) deliberately NOT in
this commit — audit on resume. Nothing else committed here.

## 317. TB-under-MPU admission landed: deny-segment subtraction + tbtime fast path; Flipper page stays interp (fine-window fault) (2026-12-17)

Scratch .pw-scratch/tbmpu/ + .pw-scratch/eth62/. Vendor v323 at start
-> v324 (9+2 refs incl flipper.js; re-checked at bump); emulator.js
v75->v76, flipper.js v6->v7; test_versions PASS (26 refs/12 groups).
Committed+pushed 8da79de per owner emergency instruction (parent
squash supersedes lane-local (ban) for this slice).

Design (chosen (c)+(b) hybrid, smallest sound): Rust computes the
exact data-deny set for the current privilege by sweeping elementary
intervals (region edges + SRD edges) probed with the interpreter's
own `Mpu::check_range` (`deny_ranges`, mpu.rs) — semantics identical
by construction incl. background/PRIVDEFENA/subregion holes. JS
subtracts those intervals from the TB direct segments
(tbSegsDirect): accesses into holes take the EXISTING device
miss-exit path, so the interpreter re-executes the faulting insn and
raises precisely (stacked PC/Rd/S6 class-2 law untouched). Fetch
denial is a per-submit gate (`tb_fetch_denied`); GTZC-enforcing and
v8m+MPU-on stay blocked (mode 2, §307 surface unchanged); mirror
mode keeps the clean-only gate. Cache invalidation folds an FNV
hash of region state + privilege into tb_mode (packed with mode) —
any reprogramming/privilege flip drops cached entries; segment
cache follows the same key. tb_xlate emit unchanged for this layer.

Fast paths (the admission alone was a REGRESSION on Flipper: TB on
4.3 vs interp 8.2 MIPS steady — the hot block is a CYCCNT busy-wait
and every poll iteration paid a full tick sweep):
(1) tb_publish export: publish-only clock advance for the A-narrow
flush (CYCCNT/VAL compose from INSTRUCTION_COUNT; peripherals
partition count deltas exactly, sweep catches up at run exit).
(2) env.tbtime fast import (tree/legacy direct modules; flat keeps
the device path — its func indices are literal): CYCCNT/SysTick
window reads (size==4) route to a thin JS wrapper -> Rust
tb_time_read (publish + compose, no BigInt status packing). Status
clean by construction; any latch the publish crosses surfaces at
the run-exit sweep (existing TB delivery quantization, documented
in emit_mmio_fallback).
Measured (node, STEP=200k, Flipper WB55, steady = 20M warmup + 40M
window): interp 8.2-8.8 MIPS; admission-only TB 4.3 (sweep-bound);
+publish-only flush 25.4; +tbDevice time-read fast path 30.5;
+env.tbtime import 34.8-35.9 MIPS (translShare 97.94%, execCalls
200, fallbacks 214). Page boot phase (interp recipe, tb:false
default now): 13-20 MIPS vs 7 baseline... see below.

Pins: Rust deny_ranges x3 (background law incl HFNMI bypass,
AP/overlap exact pairs, SRD hole) + state_hash sensitivity;
node site/test_tb_mpu.mjs (MPU-on guest: region0 RW + region1 AP=0
window; TB hits=21 with gateDecl=0, allowed stores land mem0=3,
denied ldr.w -> MemManage handler once, Rd sentinel preserved and
+1 after pc-skip return; fail-pre on v323 bytes: hits=0/gateDecl=200
with identical guest semantics). Full lib flock single-threaded:
1472 pass / 2 fail / 1 ign — adc_dr_completion solo PASS (§291
flake class) and dualcore_cpu2_delivery_systick_pendsv_svc_via_vtor2
solo-RED also at ae2f49d in a clean worktree (pre-existing
solo-red/full-order-green pin, NOT this lane — bisected). Board
matrix filtered (mpu_test/blinky/eth_http/fpu_test) pass=60 fail=0.
Both wasm targets rebuilt (flock, LTO=off, wasm-opt -O4; identical
sha acdacf66...), 50 SVDs backup/restore byte-identical.

PAGE VERDICT (superseded by the addendum below — the fault was
cured in-lane): with admission ON, the Flipper page boot phase ran
11-20 MIPS (base interp 7) and reached the fine window, then
faulted DETERMINISTICALLY at fine step 172000, PC 0x806d4a6
(stm r7!,{r0,r1}) — reproduced 2/2. Discrimination then: publish
flush restored -> identical fault (not the flush); deny subtraction
disabled -> identical fault (not segment holes); mode-1 submits
force-declined -> clean; tb:false -> clean. (Addendum: phase-bisect
proved boot-phase TB innocent and fine-phase TB necessary; the
cure is the budget<64 submit decline below, flipper.js tb:true
restored. Per-access MPU semantics were exact throughout — pin
above + 600M-inst node boots fault-free both arms.)

ADDENDUM (2026-12-17, same lane): (1) Small-budget submit decline:
tbTryLoop/tbTryEntry return 0 when budget < 64, so step(1) fine
windows step exactly in the interpreter (mid-body entry blocks can
overshoot tiny budgets via unfueled straight prefixes, silently
breaking the §247 1-inst cadence law). With it, the page fine
window completes 400000/400000 clean and the run phase goes live
(frames accumulating, real LCD content). A tick-boundary fuel cap
was tried first and REMOVED (did not cure; churned submits 40x).
(2) CYCCNT in-block delta reads (tb_xlate emit): after the first
tbtime read in a block, later CYCCNT reads compute
base + (execNow - execBase) + (stallNow - stallBase) in-module
(stall-inclusive — Flipper runs FLASH_ACR LATENCY=3, ACR=0x703;
an initial LATENCY==0-gated version never engaged and measured
SLOWER, 20.2 vs 35.9). Node steady: 35.9 -> 213 MIPS (3.3x real
64MHz clock; translShare 97.94%). test_tb_xlate section 5 rewritten
for the delta law (one tbtime crossing, exact counts) — suite PASS
252. (3) Page slice overhead (the remaining page-side wall):
appendUart DOM paint throttled to 250ms (buffer unchanged), boot
stats DOM write every 10th slice, yieldNow every 4th slice (UART
check still per step — the §315 overshoot law is about step
batching, preserved). Page boot phase: 68-70 MIPS = 1.07-1.09x
realtime (was 13-20 with TB-on pre-throttle, 7 interp); run phase
delivered rate is guest-idle-bound (~6 MIPS at UI idle, frames
advancing) — busy-phase delivery exceeds realtime, idle delivery
is the guest waiting, as on silicon. flipper.js ships tb:true.
Final gates: full lib 1472 pass / 2 documented flakes (above);
matrix filtered pass=60 fail=0; TB-MPU/TB-XLATE/mpu-guest/blinky
PASS on v325 bytes; both targets rebuilt (identical site sha
5285a68a..., pkg resynced), 50 SVDs byte-identical, vendor
v324->v325 + emulator v76->v77 + flipper v7->v8, test_versions
PASS (26 refs/12 groups). Matrix cells untouched (busyrows lane).

## 318. eth62 census close: generic backedge fusion evaluated + REVERTED (~0% A/B); post-§§304/308/311/313 guest census; community Flipper firmwares in dropdown (2026-12-17)

Scratch .pw-scratch/eth62/ + .pw-scratch/tbmpu/. Census first (node
TB_DIAG, STEP=100k, v319-era bytes, load ~5):
- eth_http_f407: sustained 293.0 MIPS, translated share 95.87%,
  execOnly 650 MIPS, interpOnly 28.2 MIPS; wall split execMs 5186 /
  interpMs 5157 per 12s window (interp fallback ~43% of wall for
  4.13% of insts). cacheDeclD 196,198/12s, decline@0x8000902
  140,652 (72% — the §313 driver-precedence short-inner-loop shape,
  sibling-owned; translator admits both shapes, enclosing assist
  was page-negative and stands reverted). Interp-only arm 28.9 MIPS.
  PC hist (interp, STEP=1000): outer eth loop ~15%, counted polls
  0x1214/0x1378 ~19%, checksum loop 0x494 ~15% — no single poll PC.
- blinky_h743: 845.1 MIPS sustained, transl 99.83%, execOnly 1005
  MIPS, interpMs 1229 vs execMs 10071 (~11% wall; declines tiny:
  uart_puts family 0x1b2/292/224 x2112). Page pace2 shortfall is
  burst-wall/service, not interp.
- n657_blinky: 1037.6 MIPS, transl 99.92%, execOnly 1254 MIPS
  (re-verified post-§311 on shipped bytes: 1062 MIPS under load
  10.6 same-window class — ceiling ~1201-1254 stands; §308's 1201
  confirmed, pace2 1600 unreachable: binder is TB exec rate itself;
  v8m fusions are off by gate so interp-side fixes cannot apply).

Generic straight-line backedge fusion (the §311-not-landed shape)
was prototyped properly: body scan + direct-mapped cache, execution
through ordinary exec16/exec32 arms per insn, ART fetched per insn,
per-iteration pending_ready yield, per-insn PreciseSnap + FAULT_SEQ
deferred-fault stop with pend-preserve records (mod.rs), SP bank
sync on r13 change, !ok restore-and-reexecute-unfused. Six pins
(counted loop, wide MMIO body, delivery yield, deferred-fault Rd/pc
restore, ART exactness, engagement on the real eth guest) all green;
full lib then 1472/1 (adc_dr flake). Flag-off interleaved node A/B
 eth TB arm x2 pairs: fixed-vs-base interp wall IDENTICAL (interpMs
~5300 both arms, interpOnly 23.7-24.4 vs 24.1-25.3 MIPS, sustained
within noise) — direct exec-arm calls cost what the run loop costs;
the per-insn snapshot/checks cancel the dispatch savings. Below
the >=10% page bar by measurement -> REVERTED ENTIRELY (thumb.rs/
mod.rs/tests.rs backedge refs = 0 verified; §314's bespoke
arm-for-arm audioloop precedent (3x interp) is the viable fusion
class, generic exec-arm looping is not). Census-only record for
the shape; eth pace2 binder remaining = §313 driver precedence
(memoized enclosing-top discovery is the tbstretch reopen path) +
interp rate itself.

Community Flipper firmwares (user steering): dropdown + upload on
site/flipper.html/js. Bundles fetched from official GitHub releases
(Momentum mntm-012 Next-Flip, Unleashed unlshd-097 DarkFlippers,
RogueMaster RM1128-1643-8b29aaa1; Xtreme is ARCHIVED 2024-11-19,
Momentum is its continuation — not shipped). firmware.dfu in each
update bundle converted to raw bins (parser validated byte-identical
against the official 1.5.1 DFU->bin extraction);
firmware/flipper_{momentum,unleashed,rogue}.bin committed.
Dropdown switching reboots via token-guarded phase loops
(bootToken; stale runs bail at slice tops); Upload accepts raw
.bin (<=1MB) or .dfu (parsed in-page by parseDfuToBin, same
offsets). Page verdicts (headless Chrome, interp/default):
Official 1.5.1 boots (124M inst at watch cut). Unleashed unlshd-097
COMPLETE: boot -> fine (392k) -> run phase clean (frames>=1).
Momentum mntm-012 COMPLETE via both dropdown and .dfu upload path
(boot ~460M insts — longer init than OFW — fine -> run, frames=7,
fb 62/1024 nz real UI content, 5.4 MIPS interp).
RogueMaster RM1128: HAL init banner proven (RTC/Interrupt/
Resources/SPI/iButton/Speaker/Crypto/I2C OK), executes fault-free
past 1.5B insts on page without reaching Startup-complete (gauge
peer data mismatches in bare node; on page it sits in boot phase —
SD/apps-scan or radio-stack wait class, no fault; recorded as
harness-peer gap, not a crash). All switching/upload transitions
fault-free (zero pageerrors).
Nothing committed by this record itself (8da79de carried the code;
this lane's remaining deltas are package.json test wiring +
pkg-target resync, committed with the record).

## 319. Flipper sustain regression: TB run-phase corruption is delivery quantization, not tap bypass; page ships interp (2026-12-17)

Parent sustain acceptance (headed probe, v325 bytes): boot 69-90
MIPS (1.08-1.41x) + fine completes, then run pinned 6.2-6.5 MIPS,
frames=1, fb 0/1024, presses inert. Discriminated in-lane:
- Page A/B same bytes: tb:true frames frozen at 1 (bytes stuck
  1024) vs tb:false frames 4->16 advancing, fb 231->863 nz
  (dolphin animation), delivered 5.0 MIPS (interp busy rate).
- Tap path innocent: SPI DR writes under TB reach tap_observe
  via env.device->periph_write identically (boot frame flushes
  1024 bytes under TB; node pin byte-stream guest passes);
  deviceCalls=58 total at stuck state because the guest never
  reaches flush code — it is not that flush bytes are lost.
- Translator innocent on the corruption site: vListInsert
  (0x8017586) meta-declines from entry (walk loop is read-only;
  splice executes interpreted) — differential module test passes
  hand-computed list surgery.
- Stuck state (uncapped TB): PC hist = vListInsert walk cycle
  (0x80175a8 loop, 20% per PC x5), LR in caller — FreeRTOS delayed
  list corrupted into a cycle (§247 class): tick/insert
  interleaving shifted by block-boundary delivery.
- Fuel-cap experiments (all guard-mode, page full-profile):
  tick-boundary cap -> frames reach 7 with content, then GUI
  stalls (presses inert, 4.6 MIPS); flat 4096 cap -> wild-PC
  fault at run entry (0x1810f27c); cap 64 -> too slow to verdict
  (~6 MIPS boot). Uncapped -> list cycle. Every cap either
  corrupts or kills the gain: delivery must land within the
  guest's ~10s-of-instructions critical sections, which no
  block-granular submit cadence at usable speed achieves.
- Node busy ceiling stands: uncapped TB steady 213 MIPS
  (translShare 97.94%), tickcap 62.5, flat4096 57.1 — exec
  machinery is not the wall; guest phase tolerance is.

Landing posture: flipper.js tb:false (interp: frames advance,
fb nz>0, delivered ~5 MIPS busy / idle-bound in run phase — the
§315 stable behavior at 0.08-0.11x). TB-under-MPU admission +
budget<64 decline + CYCCNT delta reads REMAIN landed for
node/other guests (213 MIPS busy where delivery quantization is
tolerable; boot phases of this very guest run 1.07x under TB).
The >=64 MIPS sustained run-phase bar for THIS guest needs a
delivery-exact TB lane (per-insn-boundary delivery inside blocks
or translator coverage for run-phase shapes at interp cadence) —
recorded as the reopen trigger, not weakened. Gates: tb suites
252 PASS, TB-MPU pin PASS, mpu guest PASS, matrix filtered
(mpu/blinky/eth/fpu) pass=60 fail=0, full lib 1472/2 documented
flakes (§318 bisect stands). emulator v77->v78, flipper v8->v9
(JS-only since v325 wasm); test_versions PASS. NOT committed
(parent holds commit this round per instruction). Scratch
.pw-scratch/tbmpu/ (ab/stuck/sustain logs + probes).

## 321. Delivery-exact TB lane (Wall 1 latch checks): implemented, measured, REVERTED — acceptance still not met; Wall 2 census next (2026-12-17)

## 320. Delivery-exact TB lane: census complete, acceptance NOT met — run-phase corruption is delivery-phase class at every cap; translator coverage is the wall (2026-12-17)

Scratch .pw-scratch/tbdeliver/ + .pw-scratch/tbmpu/. User-ordered
"proper speed so it is usable" lane on top of 491dc96 (tree clean,
vendor v325, emulator v78, flipper v9). Acceptance bar was:
sustained >=64 MIPS every run-phase sample (sustain_probe shape,
presses included) + frames advancing + fb nz>0. NOT met by any
configuration; shipped posture unchanged (flipper tb:false).
No commit (parent holds).

Mechanism census (page + node, same bytes):
- Delivery latency synthetic (SysTick stamp guest, F407): model
  SysTick coalesces per tick() sweep (interp count 69 vs TB 240
  handler entries per 2M insts at RVR=99) — synthetic stamps are
  not a usable latency ruler on this model (CYCCNT scaling +
  sweep coalescing dominate); abandoned as discriminator.
- Page A/B (Official 1.5.1, 80s windows): tb:true uncapped ->
  frames frozen at 1 (1024 bytes), 6.4 MIPS steady; tb:false ->
  frames 4->16 advancing, fb 231->863 nz, 5.0 MIPS. Tap path
  innocent (boot frame flushes 1024B under TB; deviceCalls=58
  total at stuck state — guest never reaches flush code).
- Stuck state (uncapped): PC hist = vListInsert walk cycle
  (0x80175a8 loop, LR pinned) = delayed-list corruption (§247
  class). Translator innocent on that function (meta-declines
  from entry; walk loop read-only; differential module test vs
  hand-computed surgery passes).
- Fuel-cap experiments (guard mode, page full-profile each):
  tick-boundary cap -> frames reach 7 with content, then GUI
  stalls (presses inert, 4.6 MIPS); flat 4096 cap -> wild-PC
  fault at run entry (0x1810f27c); cap 64 -> clean so far but
  ~6 MIPS (submit churn eats the gain). Uncapped -> list cycle.
  Node busy ceilings: uncapped 213 MIPS, tickcap 62.5, cap4096
  57.1 — caps cost most of the gain AND still corrupt/stall.
- Leaf-expansion off (tbLeaf=false): frames advance like interp
  (4->9, fb 863) — but delivered stays ~5 MIPS: run-phase GUI
  code declines TB almost entirely either way (emit_tree v1 caps:
  <=2 sibling nests depth-1, <=1 call; GUI trees exceed both).
  Leaf-off ≈ interp trajectory, so corruption-trigger attribution
  to leaf expansion specifically is NOT proven (only that TB
  block execution in run bursts is necessary for the fault).

Root cause statement: FreeRTOS-MPU guest tolerates no measurable
delivery-phase shift — block-boundary delivery at any cap that
preserves speed lands interrupts inside guest critical windows
often enough to corrupt list state deterministically. This is
the §247 cadence family, now proven across four independent
block-cadence regimes (uncapped/tickbound/4096/64) plus phase
bisection (boot-phase TB innocent; fine CPU-phase TB innocent
under budget<64 gate; run-phase TB necessary+sufficient).

Reopen path (design recorded, not landed): in-module latch
delivery checks — seeded tick-delta + PRIMASK/BASEPRI-aware
continue-vs-exit at backedges (zero host crossings when masked or
not due; exit kind-4 only when deliverable), PLUS translator
coverage for call-heavy shapes (raise emit_tree nest/call caps
with fail-pre pins per shape). Either alone is insufficient:
coverage without exact delivery corrupts; exact delivery without
coverage leaves run phase at interp 5 MIPS. Until both land,
flipper.js tb:false stands (frames advancing, fb nz>0, ~5 MIPS
busy / idle-bound delivered — honest ceiling, gate not weakened).
Gates re-run this lane: tb suites 252 PASS (section 5 rewritten
for tbtime delta law in §317 lane), matrix filtered pass=60
fail=0 on final JS, test_versions PASS. No Rust changed this
lane (JS experiments only, all reverted except the §319 posture
already committed at 491dc96); tree clean at 491dc96 except
this record.

## 322. Wall-1 latch condition fixed + latent i64_const encoder bug; Wall-2 census: driver chunking into call-heavy code is the coverage limiter (2026-12-17)

Scratch .pw-scratch/tbdeliver/. Continuation of §321 on 491dc96
(tree clean at lane start; vendor v326, emulator v78, flipper v9).

Wall 1 v2 (seeded latch checks re-added for census, then corrected):
- Boot census with counters proved the §321 boot regression
  (69->9.6 MIPS) was NOT tick-exit churn: kind4 exits = 0,
  submits = 221 per 136M insts. Direct module execution showed
  the latch condition was OPERAND-INVERTED (due >= execNow fired
  at the first latch of every block; page kind4 counter missed
  it because kind decoded as -4 — see encoder bug below). Fixed
  operand order: exit when execNow >= due. Node module check:
  due=10 -> exit at 12 insts, kind 4, tb_pc = loop top ✓.
- LATENT ENCODER BUG FOUND + FIXED (tb_emit.rs i64_const):
  unsigned LEB128 for signed i64.const — values whose final group
  has bit6 set sign-extend wrong (4<<32 decoded as -4<<32), so
  ALL kind>=4 return codes (device IRQ-stop exits included,
  pre-existing) read back negative in the driver and never took
  the kind-4 branch. Signed LEB128 now. tb suites still 252 PASS
  (kind2/1/3 encodings unchanged by luck of bit patterns).
  Kind-4 branch now genuinely exercises on device-IRQ exits —
  matrix spot re-run pass=60 fail=0 confirms no regression.
- Page with corrected latch + tb:true: corruption GONE in the
  §319 sense (no list cycle; frames advance 1->8, fb content
  present) but run phase still stalls at frames=7-8 with presses
  inert at ~5-6.5 MIPS — delivery at tick boundaries is exact,
  yet guest GUI event path still diverges (other-IRQ delivery
  quantization at submits + trajectory sensitivity remain).
  Latch emit KEPT (correct semantics, boot cost now negligible:
  exits only at due+latch) — it is not the page default (tb:false
  stands, below).

Wall 2 census (run state, tb:true+latch, ?tbdiag=1 opt-in added
to emulator.js — Node process.env gate extended to URL param):
attempts 7052, metaDecl 446, cacheDecl 22142, execCalls 7018,
interpCalls 410951 (~400k = fine-window step(1)s), entries=11
blocks EVER. Decline tops are FUNCTION ENTRIES (push prologues
0x8007ee4/0x8009b0a/0x801894c — the GUI call graph), not loop
tops: submits land at fn entries, meta declines (no loop), driver
interp-chunks 4096 insts through the fn+callees, overshooting
loop tops inside callees. Emit_tree nest/call caps are NOT the
binding constraint for these PCs; driver chunking into
call-heavy code is. Raising caps alone would not move run-phase
delivered rate (~5 MIPS interp-bound) — coverage needs
mid-call loop discovery (submit at callee loop tops reached by
interp landing, then mid-entry resume — tbMidLatch assist exists
but chunk overshoot starves it).

Acceptance: NOT met (run-phase sustained >=64 MIPS + frames
advancing under TB both fail: TB+latch stalls at frames 7-8
presses-inert ~5 MIPS; interp advances frames at ~5 MIPS).
Ship posture: flipper.js tb:false (committed posture stands),
latch machinery retained inert-but-correct for node/other
guests (boot-phase TB on this guest is clean + fast under latch:
boot completes fine window, no corruption in boot/fine phases).
Gates: tb suites 252/fetch/flat/runinst PASS, TB-MPU PASS,
matrix filtered pass=60 fail=0, versions PASS (vendor v327,
emulator v79, flipper v10; both targets rebuilt identical sha
0be1b396..., 50 SVDs byte-identical). NOT committed (parent
holds). Reopen: (a) driver chunking redesign for call-heavy
code (smaller interp chunks near loop tops / mid-entry assist
priority), (b) emit_tree depth/call raises behind per-shape
exec-equivalence pins, (c) remaining delivery quantization for
non-SysTick IRQs at block exits.

Scratch .pw-scratch/tbdeliver/. User-ordered both-walls lane on
491dc96. Wall 1 implemented as designed: seeded tick-due threshold
(tbTickDueAt i64 global, JS-seeded from systick_next_delta at run
entry) + entry deliverability snapshot (tbDeliverOk, Rust
Cpu::systick_deliverable_now: armed+TICKINT+exception_masked+
priority-beats-current via exc_group_inst/execution_priority —
exact model gates, no JS replication) checked at nest-top fuel
points in tb_xlate NestEmit::fuel: LTOT >= due && deliverOk ->
kind-4 exit at latch pc (driver delivers handler there, stacked
frame = interp entry by construction). Zero host crossings while
not due/masked; masks change only at block exits (MSR/CPS stop
blocks in classify). Globals 30/31 added to tree+legacy
assemblies (flat untouched, its indices are literal).

Measured: page boot REGRESSED 69 -> 9.6 MIPS (latch exits at tick
boundaries churn submits during boot bursts — every tick exit
pays tbRun resubmit + register seed/takeback, and due==0 seeds
fire at the first latch of nearly every block while SysTick is
armed+due-pending at submit cadence); run phase still stalls
(frames 7, presses inert, 4.7 MIPS — same stall shape as the
tick-boundary cap). Node synthetic latency ruler abandoned:
model SysTick coalesces per tick() sweep in BOTH paths (handler
counts 69 interp vs 240 TB per 2M insts at RVR=99 — sweep
granularity, not delivery latency, dominates; CYCCNT stamps
unusable as shipped). Verdict: latch checks as built do not
achieve acceptance and regress boot — emit + JS seed REVERTED
(globals/Rust helper remain inert: tbDeliverOk defaults 0,
unseeded modules never fire). flipper.js tb:false stands.

Wall 2 (translator coverage) NOT started: run-phase GUI code
declines emit_tree caps (<=2 sibling nests depth-1, <=1 call) —
page census at stuck state: entries=9 blocks total, translated
share in run phase is boot-poll residue; delivered interp-rate
~5 MIPS regardless of leaf on/off (leaf-off experiment §320).
Raising caps without Wall-1 delivery exactness would only
execute more code at wrong delivery phase (corruption risk
up, speed up) — order matters and Wall 1 needs a churn-free
design (e.g. in-module masked-continue refill instead of
exit-per-tick, or delivery only checked when the latch's loop
is a known tick-wait shape). Recorded as reopen trigger with
measurements; nothing half-fixed shipped. Gates on final tree:
tb suites (xlate 252 / fetch 17 / flat 28 / runinst) PASS,
TB-MPU PASS, matrix filtered pass=60 fail=0, versions PASS
(vendor v327, emulator v79, flipper v10; both targets rebuilt
identical sha 0be1b396...). NOT committed (parent holds).

## 323. Driver-chunking lane: adaptive slicing neutral; run-phase stall is phase-class, acceptance not met (2026-12-17)

Scratch .pw-scratch/tbdeliver/. Continuation on 491dc96 (parent
swept the §322 latch/encoder fixes). Census first: run-state
tbDiag (page, ?tbdiag=1 opt-in added to emulator.js TB_DIAG gate):
attempts 8629, metaDecl 675, cacheDecl 27272, execCalls 8538,
interpCalls 413793 (~400k = fine-window step(1)s), assistTop 7687,
assistMid 233, entries 127 blocks ever. Decline tops unchanged:
fn entries 0x8007ee4/0x8009b0a/0x801894c (~6-7k cached declines
each) — submits land at fn entries, meta-decline (no loop),
4096-chunk interp overshoots callee loops. PC hist at run state
(step(1) sampling): boot poll block still dominates samples when
busy; at stall, broad distribution (no tight spin this time —
guest alive, GUI event path inert).

Decline-adaptive slicing landed in tbRun (chunk 128/256/512 by
consecutive declines since last hit, then 4096; >=200 backoff to
65536 unchanged; resets on any hit): page sustain profile
UNCHANGED (frames freeze at 8, presses inert, 4.7 MIPS flat) —
overshoot was not the binding cost; guest state divergence from
TB execution itself is. Latch checks (correct condition since
§322) prevent the list-cycle corruption but the GUI still stalls
within seconds of run-phase TB execution at every cadence tried
(uncapped/tickbound/4096/64/sliced). Translator coverage census
for completeness: emit_tree caps (<=2 sibling nests depth-1,
<=1 call) are NOT what declines at the trio PCs (fn entries, no
loop) — raising them would not move run-phase delivered rate;
the limiter is driver landing + guest phase tolerance.

Acceptance (>=64 MIPS every run sample, frames advancing,
presses responsive, 2-min navigation): NOT met in any
configuration (interp: frames advance at ~5 MIPS; TB+latch:
frames freeze ~7-8 presses inert ~5 MIPS; TB uncapped: list
corruption). flipper.js tb:false stands (only configuration
with advancing frames). Slicing retained (bounded overhead,
helps overshoot class generally; matrix spot pass=60 fail=0,
tb suites 252 PASS incl. strict16 — the §322 census-counter
window bug in the seed block was caught by strict16 hits=0 and
stripped). No commit (parent holds); dirty: emulator.js
(slicing + tbdiag URL opt-in), flipper.js (posture comment),
this record. Reopen: delivery-exact needs per-insn-boundary
delivery for ALL irq sources inside blocks (not just SysTick
latch) plus coverage — a translator/driver co-design lane, not
a cap tweak.

## 324. Co-design lane census: leaf x mid-entry interaction implicated; acceptance not met, no half-fix shipped (2026-12-17)

Scratch .pw-scratch/tbdeliver/. On 99292dc (tree clean at start,
vendor v327). Discriminator experiments (page sustain profile,
tb:true temp, Official 1.5.1, latch checks live from §322):
- E1 leaf-expansion OFF: frames advance clean (4->9, fb 863 nz)
  at ~5 MIPS interp-identical rate.
- E2 mid-entry assist OFF (leaf ON): frames advance clean
  (4->9, fb 863 nz) at ~5 MIPS.
- Baseline (both ON): corruption/stall (frames frozen 1-8,
  presses inert) at every delivery regime (§§319-323).
Either disabling ONE of {leaf expansion, mid-entry assist}
avoids corruption — implicating their interaction (mid-entry
entry into leaf-expanded blocks: partial-walk entry assumes
top-entry state for inlined call slots) OR trajectory luck
(each run's phase differs; n=1 per arm — not proven defect).
Translator differential on vListInsert (§320) stays innocent.
Synthetic SysTick latency ruler abandoned: model SysTick
coalesces per tick() sweep in both paths (69 interp vs 240 TB
entries per 2M insts at RVR=99), stamps dominated by sweep
granularity + CYCCNT bank-on-access — not a delivery ruler.

Acceptance (>=64 MIPS every run sample incl. presses, frames
advancing): NOT met in any arm — clean arms run interp-identical
(~5 MIPS, run-phase code declines TB: 127 blocks ever formed,
decline tops are fn entries not loops). flipper.js tb:false
stands (parent-swept posture at 99292dc verified intact).
Next lane needs: (1) differential pins for mid-entry x leaf
blocks (exec equivalence from mid-entry with inlined calls:
regs/mem/flags/cycles vs interp oracle) to prove/refute the
interaction defect, (2) driver landing redesign for call-heavy
code (chunk overshoot §323), (3) only then coverage raises.
Gates on final tree: tb suites 252 PASS, TB-MPU PASS, versions
PASS (v327). No commit (parent holds); dirty: this record only.

## 325. Mid-entry x leaf defect PROVEN + fixed + pinned; page trajectory unchanged, acceptance not met vs 64 (bar now 80) MIPS (2026-12-17)

Scratch .pw-scratch/tbexact2/. On 54eddee §324. User bar update
mid-lane: stable >=80 MIPS (1.25x) every run-phase 2s sample over
2-min navigation; NO COMMIT by lane or parent until bar passes.

PROOF (deterministic direct-module differential, fail-pre):
guest loop [adds r6,#1 (top) ; bl leaf ; subs r4,#1 ; bne top],
leaf = adds r5,r7,#0 ; bx lr (and a store-leaf variant), oracle =
native semantics per entry point. Controls green pre-fix (top
entry insts12 exact; entry-at-BL insts11 exact). Reds pre-fix at
the exact divergence: mid-entry AFTER the BL (entry at subs):
insts 10 vs 8; immediate-exit variant r5=55 vs 100 (leaf body
re-executed in the partial pass), insts 4 vs 2; store-leaf
variant stored 100 into RAM the native partial never touches.

ROOT CAUSE (flat EntryMode::Mid, tb_xlate.rs): leaf followers
(size 0, callee pcs) share the caller start of the insn after
their BL in item_starts_of. entry_idx used starts.position(
== e_hw) — first match — landing on a follower, so the partial
walk [entry..latch) re-executed the leaf body (SetConst/LR-set
skipped: top-entry state assumed) and p_cost counted the
followers. Driver reachability: tbMidLatch (pc mid-body) ->
tbTryEntry(top, pc) -> translate_leaf(entry=pc) (§324 E1/E2
interaction shape exactly). Tree path audited safe: build_tree
declines entry inside callee spans; plan_span/split starts at
the entry op, excluding a preceding call op.

FIX (smallest sound, tb_xlate.rs only): mid entry_idx = first
entry at e_hw with size>0 AND pc == base+2*e_hw (the BL SetConst
qualifies at its own hw; followers never do); no such entry
=> Mid declines (interp covers); p_cost counts entries from
entry_idx. Pins landed in site/test_tb_xlate.mjs section 6
(midleaf x5: top / after-BL / at-BL / after-BL-exit / store-leaf
no-store) — suite now 257 PASS.

PAGE (tb:true temp, fix live): boot 67-70 MIPS (>=1.00x
retained), run phase frames 4->8 then frozen at 8, fb 791 nz,
4.7 MIPS — trajectory UNCHANGED from §323 both-on. The defect
was real but is NOT (sufficiently) the page divergence driver;
§324's either-off-clean result now reads as trajectory luck /
TB-engagement avoidance, not this interaction. Step-3 landing
redesign NOT attempted: with divergence root-cause open,
landing more TB execution into run phase cannot reach the bar
and would repeat §323's neutral-churn mistake. Acceptance
(>=64, now >=80 MIPS sustained + frames + presses): NOT met —
achieved stable tb-on rate 4.7 MIPS (stalled); shipped interp
~5 MIPS frames-advancing. flipper.js tb:false restored exact
(git checkout, zero diff). NO tb:true flip, NO commit.

Gates on final tree: tb_xlate 257 PASS, fetch 17, flat 28,
runinst PASS, TB-MPU PASS, mpu PASS, TZ-VENEER (m33_tz) PASS,
matrix spot pass=60 fail=0, versions PASS (vendor v327); both
wasm targets rebuilt identical sha d81abd03..., 50 SVDs intact.
Full lib (debug, --test-threads=1, flock): 1471 passed / 3
failed, all discriminated pre-existing: adc_dr_completion
solo-GREEN (§291 class); dualcore_cpu2_delivery solo-RED also
at ae2f49d clean worktree (known); wb_layout_enr_cr_cfgr_csr
solo-RED debug shift-overflow panic at rcc.rs:753 in untouched
test code (rcc.rs last touched 6054562; release profile wraps).
Dirty: tb_xlate.rs (fix), site/test_tb_xlate.mjs (pins),
site/vendor wasm, this record. Reopen: first-divergence
census (TB vs interp state/PC-ring at divergence under identical
scripted presses) to root-cause the remaining stall@8 class;
only then landing redesign + coverage raises toward >=80.

## 326. First-divergence census: phase-sensitive guest queue double-place race (vListInsert self-loop), winner flips with engine/cadence phase; acceptance not met (2026-12-17)

Scratch .pw-scratch/tbdiverge/ (ab.mjs deterministic node harness
replicating the page recipe: extracted peers, seedRng, boot
step200k->UART, fine step(1)x400k, run step100k bursts, scripted
pin presses at inst thresholds, per-burst snapshots: PC, regs,
xTickCount @0x20000980, pxCurrentTCB, delayed-list hash, frames,
fb hash; compare.mjs tick-quantized). Determinism proven
(ref==ref byte-identical). Census toggles added to emulator.js
(kept, guarded): setTb runtime flip (+set_tb_active), TB_LEAF=0 /
TB_MID=0 env gates (node-only, no default-path change).

FINDINGS (30M run insts/arm):
- Interp+presses DEADLOCKS at run burst 163 (inst 264140828):
  PC spinning in vListInsert walk 0x080175aa/ac, tick frozen
  7067, frames frozen 5. TB+presses, idle interp, bootonly-TB
  (interp run), runonly-TB all ≡ idle-interp quantized trajectory
  (tick ±1 throughout, same end fb/frames) — ONLY pure interp +
  presses hits it. TB boot alone (+5 inst offset at run-start,
  mid-entry partial overshoot accounting) perturbs phase enough
  to avoid. 1k-burst cadence also avoids (sweep-boundary phase).
- Formation captured instruction-exact (write watchpoints on
  item pxNext/pxPrev + listEnd.pxNext + ux, 100k cadence kept):
  vTaskPlaceOnEventList inserts item 0x200039b8 (TCB
  0x200039a0 xEventListItem) into event list @0x20003368
  (clean, ux=1, tick 7067, BASEPRI=0x50, thread mode); ~300
  insts later, SAME tick, NO intervening removal write (no
  vListRemove trips), place recurs: walk sees existing item
  val 0x82000000 <= new val 0x82000000 (bls) → predecessor =
  item itself → insert tail sets item.pxPrev=item then
  item.pxNext=item: SELF-LOOP (ux=2 claimed, 1 visible node).
  Delayed/ready lists verified intact at deadlock.
- GPIO electrical identical both engines (micro.mjs IDR check:
  PC6 clears/restores identically, same tick/frames/PC) —
  presses reach the guest; outcome is guest-side phase.
- Model phase facts: SysTick pends on INSTRUCTION_COUNT within
  <=16 insts (cpu/mod.rs 16-boundary publish, deliver_irqs) —
  already fine; corrupting window contains NO tick boundary.
  Remaining phase knobs: burst-boundary peripheral sweeps +
  host peer/pin drains per step() call, RNG reseed timing
  (maybeTopUpRng per burst), TB block-exit delivery + partial
  overshoot (+5 insts). HW-exact delivery needs all of: exact
  cycle SysTick pend, cycle-timed peripheral sweeps, flat-path
  SysTick latch exits in TB (§322 latch is tree-path only),
  host events timestamped in cycles. That is the co-design
  lane; finer SysTick alone would NOT fix this formation
  (no tick in window).

CLASSIFICATION: guest queue-timeout double-place race (place
twice without removal) losing under specific delivery phase;
page TB stall@8 (frames frozen, fb content present) is the
same symptom class with TB phase losing instead — §319/§324
page A/B (n=1/arm, wall-timed bursts/presses) read as phase
lotteries, consistent with §324's either-off-clean result.
§325's mid×leaf defect stands fixed but was not this race.

Acceptance (>=80 MIPS every run sample, frames advancing,
presses responsive, 2-min nav): NOT met — no config close
(run-phase TB coverage ~0: 4 blocks ever, delivered ~5 MIPS
interp-bound; page TB still stalls). No engine fix landed
this lane (census only + toggles); flipper.js tb:false stands;
NO COMMIT (user bar). Gates: tb_xlate 257 PASS, TB-MPU PASS,
versions PASS (v327). Dirty: AGENTS (§326), site/emulator.js
(toggles, +16/-2); §325 files still held uncommitted.
Reopen: HW-exact delivery co-design (cycle-timed sweeps +
flat SysTick latch + cycle-stamped host events) THEN landing/
coverage toward >=80 — in that order, since coverage without
phase exactness just loses the race faster.

## 327. Co-design lane: flat SysTick latch landed+pinned; both-survive oracle NOT met (interp deadlocks identically); TIM bulk-advance blocks sweep increments (2026-12-17)

Scratch .pw-scratch/tbexact3/ + tbdiverge/. On §326 tree (dirty
held: §325 fix/pins, emulator toggles). Census of drain/sweep
points (bounds): pin drives land between step() calls = stamped
cycle = next insn boundary (exact; JS cannot inject mid-step —
cycle-stamping between-step host events is a no-op vs current);
I2C/SPI/UART tap handlers drain at step end (processDevices:
peer RX/GDO effects land ≤1 burst late; I2C IRQ already
cycle-deferred at 16-boundaries in-loop); System::tick full
sweep per step() end; in-loop at 16-insn publish: SysTick pend
(<=16 inst lag), i2c_drain_due_irqs, sdio due; TIM advance()
stamp-partitioned BUT capped at 100 ticks/call with last_tick
re-anchor — NOT partition-invariant, so cycle-point TIM
due-pend needs a bulk-count advance fix first (own lane;
matrix risk) — NOT attempted. RNG: pool FIFO, SECS flips to LCG
fallback only if pool empties (200k-word seed ≫ observed reads;
topup bound = SECS flip delayed ≤1 burst) — inert here.

LANDED: flat-path SysTick latch in tb_xlate.rs (translate_at_impl
full-loop top, after fuel subtract, before body walk): execNow =
n + completed_iters*cycle - skipAdj; if execNow >= seeded due &&
deliverOk: tb_exit=4, tb_pc=loop top, return execNow|(4<<32) —
mirrors tree fuel() (§322) exactly; inert for unstamped runs
(due seeds MAX/ok=0). Driver seeding already live (§322).
Pins: test_tb_xlate section 7 flatlatch x4 (due-exact kind4@10,
masked, never-due, due0@iter0) — suite 261 PASS. Suites: fetch
17, flat 28, runinst PASS, TB-MPU PASS, mpu PASS, matrix 60/0,
versions PASS; both targets rebuilt identical sha f3a67109...,
50 SVDs intact.

ORACLE (tbdiverge A/B, RUN_MI=35 ≥2x the 16.4M-run deadlock
horizon): TB+press SURVIVES (fb/frames identical-class to idle
interp for all 350 bursts; tick drift +20 by 30M from latch
delivery rerouting — phase-lottery grade, no formation).
Interp+press DEADLOCKS IDENTICALLY (tick frozen 7067 at burst
163, same double-place site) — latch is TB-only and the interp
formation window contains no tick boundary, so no sound
interp-side increment exists short of HW-exact sweep timing
(TIM bulk fix + cycle-stamped sweeps). Both-survive gate: NOT
met. Acceptance (>=80 MIPS sustained, frames+presses, boot
>=1.00x): NOT met (run-phase TB still ~0 coverage, 5 entries).
flipper.js tb:false stands; NO COMMIT (user bar). Dirty: §325
set + emulator.js toggles (§326) + tb_xlate flat latch +
test_tb_xlate flatlatch pins + vendor wasm (§327) + records.
Reopen order unchanged: TIM bulk-advance + cycle sweeps first
(interp exactness), then landing/coverage; latch (tree+flat)
already removes block-exit quantization for SysTick.

## 328. TIM bulk-advance partition invariance + cycle-point TIM sweeps landed; interp deadlock persists (TIM exonerated), both-survive gate still not met (2026-12-17)

Scratch .pw-scratch/tbexact3/. On §327 tree. TIM advance()
rewritten closed-form (tim.rs): prescaler remainder preserved in
last_tick (advance by whole quanta only); wraps/newcnt/rep-counter
fires/compare-match counts+stamps computed arithmetically over
≤2 segments (guest CNT>ARR transient + periodic orbit, up and
down; center-aligned keeps up simplification; OPM CEN-clear quirk
preserved — counting continues within the call). TRGO queue now
(name,count): slave routing once per batch (final-state
equivalent), DAC pulses looped per count; trgo_pulses += fires.
Pins: advance_partition_invariance (8-case grid: prescaler phase,
cap boundary 99/100/101, coincident UIF/CCIF, down, rep counter
TIM1 RCR=2 fires@3/6/9, CNT>ARR transients up+down) PASS;
tim:: 27/27 Rust tests PASS; JS timid section 8 (CNT/SR
interp-vs-TB identity, direct regs — F407 dcache hides RAM stores
from host reads) PASS — suite 263.

Cycle-point sweeps: TIM_NEXT_DUE hint (system.rs, SDIO pattern) +
System::advance_timers_due + Cpu::run 16-boundary due check
(deliver_irqs gate) + Timer::write pull-to-now hook +
next_due_stamp mirroring bulk segments. TIM IRQs now pend ≤16
insts after true cycle in interp (was step-end). Remaining
bounds (honest): peer tap drains step-end (JS necessity);
TIM advance inside TB blocks still at device-access exits;
SysTick TB latch (§327) covers SysTick only.

ORACLE (tbdiverge, RUN_MI=35 ≥2x horizon): interp+press STILL
deadlocks byte-identically (tick frozen 7067 burst163, inst
282806515 — trajectory bit-identical to §326: TIM sweeps do not
bind this race; press-phase + queue processing phase do, no
tick in formation window). TB+press survives (fb-identical
class, tick 7414). Both-survive gate: NOT met. Acceptance
(>=80 MIPS sustained): NOT met (run-phase TB ~0 coverage).
No flip (flipper.js tb:false verified), NO COMMIT. Gates:
tb suites 263/fetch/flat/runinst PASS, TB-MPU PASS, mpu PASS,
matrix incl tim_deadtime+tim_capture pass=82 fail=0, full lib
single-threaded 1472 pass / 3 pre-existing discriminated fails
(dualcore solo-RED ae2f49d, adc solo-green class, wb_layout
debug-overflow rcc.rs untouched), both targets identical sha
c5c566ca..., 50 SVDs intact, versions PASS. Dirty: tim.rs,
system.rs, cpu/mod.rs, tb_xlate.rs (§325+327), emulator.js
(§326 toggles), test_tb_xlate.mjs (pins), vendor wasm, records
§325-328. Reopen: the race winner is set by host-event phase
(pin drives at inst thresholds in-harness; wall-time on page) —
HW-exactness for the race needs cycle-stamped host-event
injection points inside Cpu::run (Rust-side pin queue applied
at stamped cycle; JS stamps at facade with cycle count sampled
at arrival — bound: events arriving between steps apply at
their stamp = next insn, already exact; events generated by
guest writes during a step apply ≤1 slice late) — expected
value is phase-lottery reduction, not a guaranteed flip.

## 329. Host-event stamp lane census: binding knob is press phase at >=500k scale (already cycle-exact); stamp queue would be a no-op — not landed (2026-12-17)

Scratch .pw-scratch/tbexact4/ + tbdiverge/. On §328 tree.
Ablation first (deterministic harness, interp+press, RUN_MI=35):
PRESS_SHIFT=+50k insts → deadlock IDENTICAL (tick frozen 7067,
formation burst 163 unchanged). PRESS_SHIFT=+500k → SURVIVES
(tick 7481, frames 6, healthy fb). The race winner is decided
by coarse press-processing alignment (~0.5M insts = which
tick/task slice the input event lands in), NOT fine delivery
phase (≤100k) and NOT tap-drain phase.

Census (emulator.js drain points + bounds):
- Pin drives (buttons): JS pin().write() between steps → model
  level changes before next insn. ALREADY cycle-exact (stamp =
  current cycle, applied at first insn of next run = today).
  This is the binding path (ablation above) and it is exact.
- SPI taps (st756x display, CC1101 spi1Tap GDO drive): guest
  writes buffered in Rust; JS handler at step-end drain
  (processSpiBus); GDO0 gpio_set_input lands ≤1 burst (≤100k
  insts harness / ≤32ms wall page) after the guest write.
  Display tap has no guest effect. GDO phase does not bind
  the GUI race (boot completes either way; race is input-queue).
- I2C peers (gauge/charger): JS handler at step-end drain
  (processI2cBus); pushRx bytes enter model RX at drain.
  IRQ pend already cycle-deferred in-loop (i2c_drain_due_irqs
  at 16-boundaries); RX data availability ≤1 burst late.
- SPI regfile (CC1101): Rust-side device; JS init/status only.
- UART TX drain: output only. ETH RX inject: step-end (n/a here).
- RNG topup: host between steps; pool-empty SECS flip bound
  ≤1 burst, inert at 200k-word seed (§327).

Stamp-queue assessment (why not landed): stamps sampled at
drain time are ≤ current cycle by construction (drain happens
after the guest write) → first loop-top ≥ stamp in the next run
is its first instruction = today's behavior (provable no-op for
I2C/SPI/GDO paths). Only FUTURE stamps (modeled bus latency)
change phase; I2C data-availability latency modeling touches
IRQ/data timing semantics guests depend on (in-tree PX4
dyntimeo sensitivity) for a ≤1-burst correction that the
ablation shows cannot reach the binding ≥500k-scale knob.
Landing it would be lottery-grade churn with matrix risk.

Remaining fine-phase suspect inside the 300-inst window:
PendSV/context-switch delivery point (model: loop-top when
pended; HW: exact insn after unmask) — per-insn delivery audit
is its own lane. Acceptance (>=80 MIPS): NOT met (both-survive
gate still open via interp arm; run-phase TB coverage ~0).
No code landed this lane (harness PRESS_SHIFT env only, scratch);
flipper.js tb:false stands; NO COMMIT. Gates: versions PASS
(v327); tree unchanged from §328 (dirty held: §§325-328 set).
Reopen: (a) per-insn PendSV/IRQ delivery audit vs HW points in
the double-place window (watchpoint site §326), (b) landing/
coverage raises once both-survive holds under press-phase
sweeps (shift grid, not a single schedule).

## 330. Press-phase grid mapped (interp dead [-100k,+100k], TB dead at ±100k); delivery audit exonerates per-dispatch points at grid resolution (2026-12-17)

Scratch .pw-scratch/tbexact5/ + tbdiverge/. On §329 tree.
Grid (PRESS_SHIFT, RUN_MI=20 ≥ formation horizon 16.4M; classifier
tick-frozen==7067):
  shift:    -100k    0     +50k   +100k  +150k  +200k..+500k
  interp:    D       D      D      D       A        A
  TB:        D       A      ?      D       A        A
Interp boundary in (100k,150k]; TB has a narrow alive window
containing 0 (dead at ±100k), alive ≥150k. Boundaries do NOT
coincide at 0 (TB alive / interp dead) but coincide at +100k
(both dead) and ≥150k (both alive): engine phase offset is
sub-window (<100k insts), consistent with accumulated
cycle-phase divergence (ART stalls, publish points, block
exits), not a single delivery-point delta. Healthy arms
converge to identical quantized trajectories (tick 7149 interp
/ 7148 TB at 20M).

Delivery audit (cpu/mod.rs + thumb.rs): selection is
priority-ordered (group,sub,irq) with enabled/masked/preempt
gates (select_pending_inst); tail-chain on exception_return
without unstack exists. Delivery checked after EVERY dispatch:
unfused = per-insn exact; fused groups (≤4 insns) lag ≤3;
fused_memcpy bulk ≤512 insts/call; fused_memcntdn/selfbranch/
delay yield at ENTRY if deliverable (pending_ready) else bulk
to dispatch end (SysTick pend during a long spin lands at spin
end — bounded by budget_left; spins in the formation window:
none observed). SysTick pend ≤16-inst lag (16-boundary publish,
§326); PendSV set by guest stores lands after current dispatch
(≤3/≤512 lag cases above). TB: block exits + flat/tree SysTick
latch (§327). All documented bounds ≪ the ~100k grid offsets —
no proven delta at grid resolution; spin-entry yield extension
(due-within-spin bail) noted as candidate, NOT landed (unproven
binding; §321 churn lesson). No stamp queues (§329).

Oracle: both-survive over full grid NOT met (dead zones exist
for both engines; TB dead at ±100k, interp dead [-100k,+100k]).
Acceptance (>=80 MIPS): NOT met (run-phase TB coverage ~0).
No code landed this lane (harness grid only, scratch); gates:
versions PASS (v327). Dirty held: §§325-328 set + §330 record;
flipper.js tb:false stands; NO COMMIT. Reopen: (a) spin-yield
due-check + bulk-cap tightening behind existing irq pins IF a
future census binds them; (b) the standing co-design endgame —
cycle-exact delivery everywhere (per-insn SysTick pend in TB
blocks via latch generalization, cycle-stamped sweeps) — then
landing/coverage. Until both-survive holds over the full grid,
coverage work only loses the race faster (§326 order stands).

## 331. Coverage census + decline-hunt measured, guardrail FAILED (dead zones expanded), reverted (2026-12-17)

Scratch .pw-scratch/tbexact6/. On §330 tree. Census (node,
per-phase TB_DIAG deltas, tb:true): BOOT translated share 93.1%
(230.4M/247.4M), FINE 0% (step(1) law), RUN (10M insts) attempts
6, execCalls 0, translated 0 — driver sits in decline backoff
(probe every 32nd chunk); cumulative decline tops are fn-entry
push prologues (0x8007ee4/0x801894c/0x8009b0a ~5.7-6k each, from
boot), metaDecl-dominated; short/gate declines minor. Binding
classes: (1) fn-entry meta-declines (submits land at call-graph
entries, no loop there); (2) backoff suppression (≥200 streak →
65536 chunks, ~6 probes/10M insts); (3) tbMidLatch window
(±64B) misses bodies whose latch sits >64B ahead. emit_tree
nest/call caps NOT binding (declines are meta, §322 stands);
spin-yield candidate not bound by census (declines are
fn-entry class, not spin class) — not landed.

Decline-hunt implemented (emulator.js tbRun): on push-entry
decline with streak>=8, probe 16-inst slices ≤512 insts with
backoff bypass. Measured: RUN translated 0 -> 25854 insts
(0.26%), attempts 6->632, new run-phase blocks formed
(0x800e83e etc.); BOOT share 93.11->92.79% (negligible).
GUARDRAIL (§330 grid spot TB 0/±100k/+150k): FAILED — TB
deadlocked at ALL FOUR points (tick frozen ~7068, frames 5),
including previously-alive 0 and +150k. Any run-phase
execution-pattern change re-rolls the phase lottery; hunt
reverted in full (verified: grep tbHunt=0, TB shift0 alive
again frames 6 tick advancing). Coverage without HW-exact
delivery only loses the race faster — §330 order stands.

Acceptance (>=80 MIPS x3 page runs): NOT met (run-phase
translated share ~0% baseline; hunt ceiling measured 0.26%).
No code landed this lane; flipper.js tb:false stands; NO
COMMIT. Gates: versions PASS; tree = §330 state (dirty held:
§§325-328 set + records §325-331). Reopen: HW-exact delivery
first (per-insn pend/delivery everywhere incl. TB latch
generalization + cycle-stamped sweeps), THEN landing/coverage
(tree-path multi-call regions for call-heavy GUI code — the
only coverage class that can plausibly reach ≥80).

## 332. Generalized latch delivery (SysTick+TIM argmin, tree call-sites) + universal publish flush; grid unchanged (no shrink/expand) (2026-12-17)

Scratch .pw-scratch/tbexact7/. On §331 tree. LANDED:
(1) Generalized seeded due: tb_next_due_delta = argmin(SysTick
delta, TIM hint delta) with source mask (system.rs
next_due_delta); tb_due_deliverable = argmin source would
deliver now (systick_deliverable_now / TIM any_irq_armed +
enabled/unmasked/group<exec). Driver seeds from the pair
(fallback to systick-only on old bundles; dok strictly
argmin-scoped — mixed-source dok could churn submits).
SDIO/I2C excluded as latch sources (device-access-driven,
exit via device paths — documented bound). (2) Tree call-site
delivery checks (delivery_check helper extracted from fuel();
call arm exits kind-4 at call pc when due, before emit_tick).
Flat leaf call sites intentionally unchecked (backedge latch
covers loops; leaves are short). (3) Universal publish flush
(emulator.js tbDevice): flush before EVERY device access, not
only time-reg addresses — found via cycleid G3: TIM CNT reads
inside TB blocks returned entry-time values all block long
(interp 800 vs TB 0). Flush-corrected: TB CNT advances
in-block (798 vs interp 800; residual ≤16 = interp publish
batch lag at the CEN write — TB is the HW-exact side now;
timid pin relaxed to ≤16 bound and PASS).

Cycle identity (cycleid.mjs scratch): INSTRUCTION_COUNT delta
identical interp vs TB over ALU/flash-LDR/MMIO streams (100000
each). Boot unchanged (census boot identical counters, 93.11%).

GRID (§330 spot, TB 0/±100k/+150k, RUN_MI=20): UNCHANGED —
alive 0/+150k, dead ±100k, identical to §330 baseline (no
shrink, no expansion). Run-phase TB engagement ~0 means latch
generalization rarely fires there; dead zones are accumulated
phase, not delivery-point quantization. Both-survive gate:
NOT met. Acceptance (>=80 MIPS): NOT met. Gates: tb suites
263/fetch/flat/runinst PASS, TB-MPU PASS, mpu PASS, matrix
incl tim_deadtime+tim_capture 82/0, cargo tb_ 34 PASS, tim
pins (§328) unaffected, both targets identical sha 778d92ac...,
50 SVDs intact, versions PASS. Dirty held: §§325-328 set +
tb_xlate call-site latch + cpu/system/tim/lib generalization +
emulator.js seeding/flush + timid bound + records §325-332.
No flip, NO COMMIT. Reopen stands: cycle-exact delivery is
now bounded everywhere it was proven loose (≤16 interp publish
lag excepted); remaining phase divergence is accumulated
(host-event phase + engine execution-path phase) — coverage
raises remain gated on a both-survive shift-grid result that
delivery work alone has not produced in §§327-332.

## 333. Decline-hunt retry behind generalized delivery: FAILS EARLIER (boot breaks), reverted; widening not attempted (2026-12-17)

Scratch .pw-scratch/tbexact8/. On §332 tree. §331 hunt
re-applied verbatim (push-entry decline, streak>=8, 16-inst
slices ≤512, backoff bypass). §331 it was boot-safe (share
93.11->92.79%); behind §332 it BREAKS BOOT: census boot never
reaches Startup-complete (600M inst guard exhausted, frames 1,
wall 72s vs 7s; interpCalls/attempts inflated). Interaction
candidates: generalized call-site latch exits + hunt mid-body
probes engage shapes in boot decline streaks that §331 (tree
latch only at nest tops, time-reg-only flush) never executed
translated; exact sub-mechanism not isolated (guardrail =
revert-first). Hunt reverted in full (tbHunt grep=0; census
boot verified byte-identical to §331 baseline: 247.4M insts,
93.11%, 6.8s).

tbMidLatch window widening (§331 census class (3)) NOT
attempted: same engagement-changing class as hunt — expected
to re-roll/boot-break identically; per-order discipline says
boot+grid guardrails gate every increment and this lane's
first increment already failed at boot. Acceptance (>=80
MIPS x3): NOT met (run-phase translated share remains 0%
baseline). No code landed this lane; flipper.js tb:false
stands; NO COMMIT. Gates: versions PASS (v327); tree = §332
state (dirty held §§325-332 set) + this record.
Reopen: isolate the hunt x call-site-latch boot interaction
(watchpoint census in boot decline streaks) before any further
engagement increment; HW-exactness of mid-entry+call-site
latch interplay is the named suspect.
UPDATE (delivery-at-exit lane completed the bisect): stall
state on page = prvIdleTask spinning, all workers blocked,
delayed list intact (wakes imminent), tick advancing — GUI
event path dead, scheduler healthy. Arm matrix (page, 3 runs
each): A baseline tb:true 0/3; B fusion-off+translations 0/3;
C tbnever+fuseON 0/3 (frozen@6); D tbnever+fuseOFF (tbRun
chunking only) 0/3; E tbRun dispatch-bypass (plain cpu.step,
tb:true construct) 3/3 SURVIVES; F single-step chunks 3/3;
G adaptive chunks + precheck OFF (tbnever) 3/3; H precheck
step(16) (tbnever) 3/3; I translations + precheck16 0/3;
J translations + precheck OFF: boot never completes (kind4
churn); K translations + until-stacking precheck 0/3;
L boot-interp/run-TB (setTb flip) 0/3; M chunk-delivery
precheck 0/3 (page) though node idle survives it.
Node discriminators: flat-latch OFF survives idle (tbidleB);
stall-inclusive flat latch (execNow + ART_STALL_G vs cycle-
domain due) survives node idle (tbidleD) BUT page boot drops
to ~41 MIPS avg (<1.00x gate) and page still dies — reverted.
Tree stall-inclusive variant re-rolls node idle to deadlock
— reverted. Arm-M chunk precheck degraded boot census
(93.11->83.51%) — reverted. Held tree restored byte-identical
to §338 census (attempts 7611, 93.11%, suites 270 PASS).
Page-vs-node delta unresolved after exonerating presses
(20k-inst node death is interp-shared; page 300ms holds die
too), flush, latch-off, TIM16 host polls (run+fine), UART
drain cadence, RNG (9 words), burst size. Two killers stand:
tbRun precheck step(1) granularity (D vs F/G/H) and
translated-boot phase (I/L), with page death deterministic
under every translations-on variant tried. NO COMMIT;
acceptance not met on any axis. Next: page-vs-node delta
isolation via matched-cadence replay (page boot/fine poll
cadence replicated instruction-exactly in node) before any
further delivery/coverage increment.
AMENDMENT (peer-latency ablation lane): burst-size ablation
(interp+press, RUN_MI=20): 200k bursts deadlock byte-identical
(tick 7067); 20k bursts diverge at the SAME inst neighborhood
(idx162, formation burst 163) but as watchdog-class reboot
(tick->0, boot poll PCs) — cadence changes failure MODE, no
survival. RNG: pool consumption 9 words total (avail 199991/
200000) — reseed knob inert. I2C gauge/charger delay ablation
(handler wrap verified engaging, 2 events/2M insts): delays of
1/5/50 bursts (100k/500k/5M insts) all byte-identical deadlock
— class too rare to bind. SPI tap delay: 0 handler invocations
in run phase (CC1101 idle post-boot) — inert. NO peer-effect
class binds at ≤5M-inst scale; hardware-latency modeling for
peers (task step 2) has no binding target — NOT implemented
(would be lottery-grade churn per §329 proof shape). Binding
knob remains host pin timing at ≥500k scale (§329, already
cycle-exact). Both-survive gate still open; acceptance not
met; NO COMMIT. Harness knobs (BURST/DELAY_I2C/DELAY_SPI/
SEED_WORDS/NO_TOPUP) live in scratch ab.mjs only.
AMENDMENT (same lane, isolation completed): bisecting with env
gates isolated the boot-break to the §332 UNIVERSAL publish
flush (not latch): flush-off (time-reg only) boots identical
to §331; writes-only-off still breaks (read flush binds);
latch-off boots but run diverges (tick 173 — separate hunt
engagement effect). Fix landed: flush narrowed to time-regs +
Timer CNT/SR (Rust tb_is_timer_time_reg, system.rs) — hunt
retry then boots clean (247.4M, 92.79%) BUT grid guardrail
still FAILS (TB dead at 0/±100k/+150k, tick ~7068 — identical
to §331 hunt signature): generalized delivery does not save
hunt engagement. Hunt reverted again (tbHunt=0 verified).
KEPT: narrowed flush (G3 TIM CNT in-block reads correct again:
TB 801 vs interp 800, within ±16 publish bound; boot census
identical; grid baseline preserved alive@0/+150k verified
post-revert; tb_xlate 263 PASS). Both wasm targets identical
sha dd51e746... Acceptance still not met; NO COMMIT. Lanes
§§327-333 collectively establish: delivery/flush exactness
is now bounded ≤ consumer-visible quantization everywhere
measured, and the remaining race winner is accumulated
execution-path phase that ANY engagement change re-rolls.

## 335. Trajectory-identity census: first divergence = class (b) ART stall delta (0.1%), no late-due or mistranslation evidence (2026-12-17)

Scratch .pw-scratch/tbexact9/ (traj.mjs single-arm tick-boundary
snapshots from boot: full regs, VAL/ICSR/ISPR, TCB/list hashes,
fb hash; compare2.mjs raw+quantized first-diff). First RAW diff
idx0 (200k insts): PC/xpsr/loop-counter phase jitter inside the
boot poll loop (slice-boundary phase, both arms same loop).
First QUANTIZED diff idx2 (600k insts): ONLY tick differs
(interp=2, TB=1); TCB/delayed/ready/fb/uart all identical.
Clock-delta probe (clockdelta.mjs): over 2M insts interp clock
+2,848,250 (stall part +848,250) vs TB +2,846,240 (+846,237):
TB undercharges ART stalls by 2013 cycles/2M insts (0.1%) at
block seams (seed/take fetch-charge parity). Tick lag at 600k
is that drift crossing a tick boundary late — class (b), not
(a) late due (latch delivery is exact vs TB's own clock; no
pending-vector anomaly at diff) and not (c) mistranslation
(lists/TCB identical; trajectories reconverge: tick equal
6705 at run start per §326, quantized state equal until the
§326 race window). Drift is self-limiting at guest sync
points (still ~0.1% at 2M; tick-equal at 247M).

Not fixed this lane: seam-exact ART charging (entry/exit fetch
parity in emit_art_maybe + seed/take) is its own increment
with fetch-guard pins; expected race impact low (drift
<< 500k binding scale, reconverges at sync points). No code
landed; harness scratch only. Gates: versions PASS (v327);
flipper.js tb:false stands; NO COMMIT. Reopen order stands:
(1) ART seam parity if a future census binds it, (2) coverage
only behind both-survive grid — delivery/phase work has now
bounded every measured contributor (≤16-inst publish lag,
≤512 bulk lag, 0.1% stall drift) without flipping the race,
which remains a host-timing-scale lottery on guest-internal
scheduling alignment.

## 336. ART seam localization: synthetic grid all-zero diffs — Flipper delta is path divergence, not charging (2026-12-17)

Scratch .pw-scratch/tbexact10/ (artprobe.mjs synthetic streams,
clockchunks3.mjs Flipper bisection). Interp art_fetch vs TB
emit_art_fetch(_maybe) mirror arm-for-arm (line/next/prefetch/
miss+LATENCY). Probes (G070 guest, ACR written by guest,
LATENCY 0/1/3/5 x PRFTEN 0/1, instruction_count delta interp
vs TB over 200k insts): S1 sequential line crossings, S2
same-line loop, S3 branch ping-pong (64B apart), S4 mid-line
loop entry, S5 wide-insn straddle (pc%16=14), S6 memset-loop
shape (cmp/bne/bx/strb.w/b at offset 8, the 0x806d698 shape):
ALL diffs exactly 0. TB charges both halfwords of straddling
wide insns and every seam class probed identically.
Flipper-boot bisection (200k prefix + 20k steps): stall delta
concentrates in step7 (460-480k insts, -2421) where arms are
synced at step6 end (both at memset loop 0x806d6a3) then take
DIFFERENT paths (interp ends in _vsnprintf region, TB in
xTaskResumeAll) — the delta is path-divergence artifact
(timing-sensitive branch inside the window), not a charging
seam. Steady chunks show ±3..12 sign-reversing diffs with
diverged PCs. Verdict: NO seam undercharge proven on matched
paths; §335's 2013/2M is path-divergence accounting, not an
engine charging delta. No code change (probe-only lane);
seam-exact charging fix has no proven target. Gates: versions
PASS; suites untouched (263 green at §332). NO COMMIT.
Remaining phase divergence is trajectory-level (timing-
sensitive guest branches taken differently under accumulated
sub-tick phase), consistent with §§330-335 convergence: every
measurable engine-side contributor is now bounded/exact, and
the race outcome is decided by guest scheduling alignment
that HW-exact delivery at our granularity does not determine.

## 337. Budget-exactness: flat mid-entry deduct landed (boot-safe); tree deduct breaks boot (reverted); residual tree-mid overshoot documented (2026-12-17)

Scratch .pw-scratch/tbexact11/. On §336 tree. Census
(budget.mjs, boot 200k steps): interp exact 200000/step; TB
overshoots +3 (step1) and +2 (step39) per 8M insts — localized
by tbRun instrumentation to single submits at 0x80040ec/ee
(mid-entry partials riding free: partial executes unfueled,
loop fuel-out formulas then count n=p_cost on top of full
budget). FIXES (tb_xlate.rs): (a) flat prefix + mid-entry +
tree partial entry checks: insufficient budget (prefix+cycle /
p_cost+cycle / part_ops+1+top_cyc) exits kind-2 at entry pc
with 0 insts (driver interps tail exact); (b) flat mid-entry
DEDUCTS p_cost from fuel after check (boot-safe: census boot
byte-identical counters, 93.11%); (c) tree partial deduct
REVERTED — it breaks Flipper boot (gauge phase stall at
"Updating data memory", 600M guard) like §333 hunt; residual:
tree-mid submits may overshoot ≤ part_ops.len()+1 (measured
+5/8M insts boot window, both events tree shapes). Prefix
deduct also reverted (threshold-only; prefix overshoot would
need budget in [prefix, prefix+cycle) at tail — unobserved in
census window). Pins: budget section 9 x7 (prefix short/iter,
mid short/short2/plus-iter/exact10-tree-semantics) — suite
270 PASS. Grid spot (TB 0/+150k): alive both, baseline
preserved. Boot census identical (247.4M, 93.11%, ~7s).
Gates: tb suites 270/fetch/flat/runinst PASS, TB-MPU PASS,
versions PASS; both targets identical sha 315179b3...; mpu/
matrix/full-lib not re-run (tb_xlate emission-only change +
pins; matrix spot at landing). NO COMMIT (bar). Dirty held:
§§325-336 set + §337 tb_xlate/emulator instrumentation-free
final state. Trajectory identity through boot now holds at
inst-count granularity for flat submits; remaining drift =
tree-mid partials (bounded, rare) + §335 path-divergence
accounting. Coverage still gated on both-survive grid.

## 338. Tree-mid mod-check reverted (grid expansion at +150k); wall-clock survival 0/10 — page TB stall is robust, not lottery (2026-12-17)

Scratch .pw-scratch/tbexact12/. On §337 tree. Tree-mid
exactness without deduct attempted: pre-loop mod check
(pool % top_cyc < LTOT(partial) → kind-2 returning exact
partial count) made budget census EXACT (8000000 both arms,
all steps 200000) with boot census intact — but §330 grid
spot showed +150k flipped alive→DEAD (dead-zone expansion):
reverted per guardrail (verified alive again post-revert).
Residual tree-mid overshoot (≤part_ops+1/submit, +5/8M boot
insts) stands as §337 documented. i32_rem_u emitter added
(tb_emit.rs) and retained (unused now, harmless).
Wall-clock survival (new pragmatic measure): flipper.html
tb:true temp, 10 runs × ~40s run phase, randomized 1-3s
presses: SURVIVAL 0/10 — every run frames 6→8 then frozen,
presses unresponsive at end probe, delivered 4.6-6.6 MIPS
(interp-rate, coverage ~0). Page TB stall is DETERMINISTIC
at wall-clock scale (not a press-phase lottery): the guest
reaches the same GUI-dead state every run. flipper.js
restored tb:false byte-exact (git checkout). Acceptance
(>=80 MIPS x3): NOT met on every axis (grid dead zones,
0/10 survival, ~5 MIPS delivered). Gates: tb suites 270/
fetch/flat/runinst PASS, TB-MPU PASS, versions PASS; both
targets identical sha 2928a4f9...; mpu/matrix/full-lib not
re-run (emission-only changes since §337 spot checks;
landing gates apply at landing). Dirty held: §§325-337 set
+ tb_emit i32_rem_u + §338 record. NO COMMIT. The remaining
blocker is now precisely characterized: TB execution in run
phase (any engagement beyond baseline) deterministically
kills the GUI event path on page within seconds, while node
grid shows the same race as phase-lottery dead zones —
coverage raises cannot proceed until that kill mechanism is
identified inside the run-phase TB blocks that DO form
(boot-shaped blocks executing GUI-adjacent code paths).
UPDATE (freeze-capture bisect completed): stall state =
prvIdleTask spinning (all workers blocked; delayed list intact,
6 tasks with sensible wake times, tick advancing normally) —
GUI event path dead, not a tight spin. Bisect arms (page,
tb:true temp unless noted, 3 runs each, survival=frames
advancing + responsive): A baseline 0/3; B fuse-gate OFF +
translations 0/3; C tbnever (zero translations, fuse ON)
0/3 (frozen@6); D tbnever+fuseOFF (tbRun chunking only) 0/3;
E tbRun dispatch-bypass (plain cpu.step, fuse ON) 3/3 SURVIVES;
F single-step chunks (precheck on) 3/3 SURVIVES; G adaptive
chunks + precheck OFF (tbnever) 3/3 SURVIVES; H precheck
step(16) (tbnever) 3/3 SURVIVES; I translations ON +
precheck step(16) 0/3; J translations ON + precheck OFF:
boot never completes (precheck is load-bearing with
translations — kind4 churn starves progress). Conclusion:
TWO interacting killers — (1) tbRun delivery-precheck
step(1) granularity alone kills (D vs F/G/H: 1-insn stepping
at pending boundaries breaks fused-dispatch delivery points,
≤3-insn phase shifts at every chunk-boundary IRQ); (2)
translated boot trajectory phase kills run phase even with
precheck16 (I). No single-gate fix survives with translations
on; all temp gates reverted (baseline census byte-identical
verified). §340 next: delivery-at-block-exit exactness
(interp-step only until stacking completes, then resubmit —
minimize fused-boundary disturbance) + grid guardrail.

