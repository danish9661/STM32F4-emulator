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

Chips covered (54 board records, one column each): STM32F407VG (DISCO_F407VG, the primary test host), STM32F401CE
(BLACKPILL_F401CE), STM32F411CE (BLACKPILL_F411CE), STM32F407VE
(BLACK_F407VE), STM32F413ZH (Nucleo-144), STM32F405RG, STM32F405VG, STM32F415OG, STM32F412CE (BlackPill), STM32F417IG, STM32F446RE (Nucleo-64), STM32F429ZI (DISCO_F429ZI), STM32F469II (Discovery), STM32F746ZI (Nucleo-144,
Cortex-M7), STM32F767ZI (Nucleo-144), STM32F756ZG (Nucleo-144), STM32F765II, STM32F769II (Discovery), STM32WB55RG (Cortex-M4F + Cortex-M0+ dual-core), STM32WB09KE (Nucleo-64 WB0), STM32WB05KZ, STM32G474RE
(Nucleo-64), STM32G491RE (Nucleo-64), STM32G431KB (Nucleo-32), STM32F207VE, STM32L476RG (Nucleo-64) and STM32L432KC (Nucleo-32) and STM32F303RE
(Nucleo-64) and STM32H743ZI (Nucleo-144) and STM32H742II and STM32H750VB and STM32F103CB (Blue Pill pilot) and STM32F042F6 (CANtact), STM32F072RB (Nucleo-64), STM32F030R8 (Nucleo-64), STM32G071RB (Nucleo-64) and STM32H745ZI (Nucleo-144, dual-core) and STM32U585AI (Cortex-M33) and STM32U575ZI (Nucleo-144), STM32H563ZI (Nucleo-144), STM32H573, STM32L552ZE (Nucleo-144), STM32L562 (all Cortex-M33) and STM32N657X0 (Nucleo-144, Cortex-M55), STM32F427ZG, STM32F439ZI, STM32F410RB, STM32G030C8, STM32G070RB, STM32L052, STM32U031, STM32C031, STM32F103C8 and STM32L496 (final-boards waves §§281/283/302). The newer columns carry the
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

- Speed rows: `Speed @1×/@2× throttle (realtime achieved)` = achieved MIPS at that pace, plus ratio in parentheses (achieved ÷ pace×clock: 1.00× = hitting that pace target exactly; pace-2 ratio divides by 2×clock). `Speed uncapped (flat-out capability)` = flat-out MIPS at pace=max (ratio = achieved ÷ clock, the realtime multiple the engine sustains unthrottled); `…` = measuring (filled incrementally from the sweep results file). `Busy MIPS @1× (delivered, busy workload)` = achieved MIPS at pace 1× under the chip's busiest page-bootable workload (ratio = achieved ÷ clock); `Busy MIPS uncapped (host peak)` = same workload flat-out at pace=max (ratio = achieved ÷ clock) (median of 2×5 s page windows, system Chrome, 2026-12-16 on vendor v317 bytes; loaded-box readings under varying host load — per-chip guest + loadavg in the AGENTS pacematrix record). Heavy guest per chip on its own map: eth_http where the bundle carries it (F407VG/F405RG/F405VG/F415OG/F417IG/F429ZI/F469II/F746ZI/F756ZG/F769II), comprehensive_test (F407VE/F413ZH), audio_play_test (F401CE/F411CE/F412CE/F446RE); blinky-class fallback (blinky/m33_blinky/n657_blinky/Arduino boot guests) where no heavier bundle guest boots on that map; `n` = node-derived unpaced MIPS (no pace gate node-side, both rows the same throughput; chips with no page-bundle guest or failed page boot). Dual-core chips use the primary-core clock. Eth-class windows are page-thread-bound/noisier under load.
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
- New columns (F767ZI / F413ZH / F469II / WB09KE / U585AI): F767ZI was
  SVD-census-present and claimed via the shared models (census pin
  `f767_map_claims_flash_ltdc_dfsdm`); its bare demos remain honest
  expectFails (F4-layout USART poll vs the new-layout ISR@0x1C — a faithful
  hang); the Arduino NUCLEO_F767ZI build boots the full stack, hence the
  USART ✅, and the wave-2/3 through-map pins below now prove the column
  (0 ⚠️). F413ZH LPTIM (digitless SVD name) is ✅ via pin
  `f413_lptim_counter_through_map` (counter/CMP/ARR + IRQ97 through
  its own map). F469II LTDC touch is ✅ via pin
  `f469_ft5336_touch_image_through_map` (FT5336 regfile image at 0x38
  read over I2C3 on the F469 map, X/Y decode + LTDC SSCR; the
  chip-independent frontend component remains the F429ZI ✅ proof). WB09KE: FLASH_CTRL programming executes
  (COMMAND macro engine + JS-confirm channel, guest proof
  `site/test_wb0flash.mjs`; FLASH ✅), RCC ENR seats are
  storage-only, and its ADC is
  claimed on the WB0 map (§159 wb0_layout ADC). U585AI:
  GTZC access enforcement is implemented (MPCBB/TZSC/MPCWM judge +
  TZIC IRQ8, RM0456 §5.4.2; AGENTS §171/§178/§180/§181/§182/§223), and
  its security rows are ✅ via the wave-2/3 through-map pins (AES/HASH
  vectors in `m33prove2_tests`/`m33prove3_tests`, not TF-M attribution
  alone); its QUADSPI cell
  is the SVD's OCTOSPI block — ✅ via the TF-M e2e (`site/test_tfm_e2e.mjs`
  Arm A: BL2 OCTOSPI2 indirect reads + auto-polling on the U585 map),
  and Internal FLASH ✅ via TF-M guest OPTR/SECWM reads on the U5
  seats (`u5_seats_optr_secwm_and_unlock`, the F756 ACR precedent
  class). Presence in all five new columns is judged
  by SVD census (e.g. U585AI FDCAN1 and WB09KE COMP/AES blocks are present
  per census even where board notes predate them).
- Yellow-proof wave 2 (2026-12-15): F767ZI/F756ZG/F765II/F769II upgrades
  rest on chip-specific native pins through each chip's own SVD map
  (`f7prove2_tests`: CRC vector, RNG seeded drain, CRYP AES-128 ECB +
  HASH SHA-256 vectors, USB OTG FS enumeration/SETUP/EP1 roundtrip,
  DAC SWTRIG conversion, TIM prescaled count + CC1IF, ADC
  conversion EOC/DR, RTC INIT-programmed calendar advance, bxCAN
  filter-accept + loopback TX — plus the F767 Ethernet trio guest
  passes on new-layout-USART bins). I2C/SPI CR readbacks in the same
  pin are storage-only and did not upgrade those rows.
- Yellow-proof wave 3 (2026-12-15): the remaining F767ZI/F756ZG/
  F765II/F769II datapath cells are upgraded on chip-specific proof
  through each chip's own SVD map (`f7prove3_tests`: wb-layout I2C1
  eeprom write/read round-trip, SPI1 MFRC-regfile transfer, SD-over-
  SPI CMD17 512-byte read, SDMMC1 CMD24->CMD17 round-trip, DCMI
  DMA-path frame drain, QUADSPI indirect read, DMA1 stream0
  mem2mem stage+TC, DMA2D job stage + RGB565->ARGB8888 convert +
  TCIF/SVD-seat pend, JPEG 4:4:4 encode EOCF/SOI/EOI on F767/F769,
  DFSDM ones-settle + FLT0 pend on F767/F765/F769, CEC TX/RX exact
  ticks, SPDIFRX BMC subframe decode, LPTIM1 CMPM/ARRM, SAI1/SAI2
  DR->audio-capture, F769 FT5336 touch image over I2C3 wb seats) —
  plus guest proof: `firmware/fpu_f7` exact-bit VFPv4-SP checks PASS
  on all four maps (board-matrix `fpu_f7test`) and the F765 Ethernet
  trio guest passes (new `f765` fam mirroring f767). FSMC/FMC earned
  ✅ on all four by the FMC-span lane below (own-map engine
  data-window pins, `fmcspan_tests`). Counts now: F767ZI 31 OK /
  0 WARN, F756ZG 29/0, F765II 30/0, F769II 32/0.
- Yellow-proof wave 2, M33/N657 columns (2026-12-15): U585AI/U575ZI/
  H563ZI/H573/L552ZE/L562/N657X0 upgrades rest on chip-specific native
  pins through each chip's own SVD map (`m33prove2_tests` in
  peripherals/mod.rs + `m33_l562_dma_mem2mem_judged` in cpu/tests.rs:
  CRC vector, TIM prescaled counting, RTC SSR/TR calendar tick, ADC
  EOC+DR, DAC DHR->DOR, RNG seeded drain, LPTIM counter/CMPM, HASH
  SHA-256 + AES-128 ECB (WB seats on AES blocks, canonical on N657
  CRYP) + PKA MODEXP + CORDIC sin + FMAC FIR vectors, OCTOSPI/XSPI
  indirect read, USB FS smokes (DWC2 SETUP/EP1 on U5/N6 OTG1,
  F1-style EP0 SETUP decode on H5/L5), COMP DAC-vs-pin compare,
  DFSDM ones-settle (L5), SPDIFRX BMC decode (N657), FLASH
  ACR/KEYR-unlock seats, L562 judged DMA mem2mem; I2C/SPI CR1
  readbacks follow the F0 wave-2 precedent). Disclosed seat gaps
  (wave-2 audit): EXTI IMR asserts the model-canonical seat (SVD
  IMR1@0x80 misses every flip on these maps) — since fixed by the v8m
  split-register flip (AGENTS §204; IMR1@0x80/RPR1/FPR1 through-map pins
  on all seven maps); H5/L5 FLASH lock readbacks use the model's
  canonical/L4 CR seats (SVD lock regs differ).
- Yellow-proof wave 3, M33/N657 columns (2026-12-15): the last
  wave-2 held rows earned on chip-specific proofs through each
  chip's own SVD map (`m33prove3_tests`, 17 pins: compact FDCAN +
  N657 programmable-fallback loopbacks, I2C/SPI engine-regfile
  transfers (re-earning the §195 CR-tier downgrades), SD-over-SPI
  CMD0/8/55/41/58 init + CMD24->CMD17 round-trip, SDMMC CMD24->17
  round-trip, DCMI fed-frame capture, FMC register window +
  NAND/ECC slot datapath (cells held — see below), SAI1/2 audio
  capture at SVD seats, VREFBUF/OPAMP store datapaths, TSC
  injected-count acquisition, CRS SWSYNC lock + FECAP, DMA2D job
  staging/TCIF, JPEG PIL-vector decode (N657), ETH MACCR + MDIO
  PHY round-trip (H5/N6), DMAMUX C1CR masks (L5)) plus guest FPU
  evidence (`firmware/m33_fpu_probe` + `site/test_m33fpu.mjs`:
  exact VFP bit patterns vadd/vmul/vmla/vcvt/vdiv, PASS x7).
  Two flagged one-line seat fixes landed with fail-pre pins:
  SPI h7-layout detector suffix-matches SPI_CFG1/SPI_TXDR (U5/H5/N6
  SVDs prefix register names; exact-name seating ran the F4 layout
  on those blocks) and the FMC reg_off census accepts the N657
  `FMC1` spelling. Census corrections (no such SVD block): U585AI
  JPEG, N657X0 DMAMUX and MDMA/BDMA read N/A, not ⚠️. Held at the
  time: FMC stayed ⚠️ on all seven — on from_svd maps the FMC slot
  spans only the register window, so guest data-window accesses did
  not route to the model (F7 wave-3 precedent, §208); earned by the
  FMC-span lane below (own-map bus pins, `fmcspan_tests`). Counts
  now: zero WARN per column.
- FMC span lane (2026-12-15): the last ⚠️ on the F767ZI/F756ZG/
  F765II/F769II + U585AI/U575ZI/H563ZI/H573/L552ZE/L562/N657X0
  columns earned (11 cells). Law: F4/F7/G4/L4/F3 keep the single
  full-span slot (SVD base ≥ 0x60000000); H7/U5/H5/L5/N6
  (register window below 0x60000000, regs_at_zero) now claim
  segmented data-window slots — NOR banks 1-4
  (0x60000000..0xA0000000) + SDRAM1/2 (0xC0000000..0xE0000000) —
  as `FsmcWin` aliases over the SAME shared Fsmc core as the
  register slot (the legacy second-instance fallback split
  NAND/tap/ECC state: data writes landed on an instance whose
  NAND was never bound). Pins `fmcspan_tests` (fail-pre verified):
  NAND program/clear-only + ECC fold through the bus at
  0x60000000/0x70000000 on H743/U585/U575/H563/H573/L552/L562/N657
  own maps, F7 full-span regression x4, H563 SDRAM plain-RAM.
  OCTOSPI/QSPI mmap windows inside the spans stay mem.rs-first
  (live-gated), QSPI fallback slot @0xA0001000 untouched.
- Remaining 25 columns (F405RG/F405VG/F415OG/F412CE/F417IG/F446RE/F756ZG/
  F765II/F769II/WB05KZ/G491RE/G431KB/L432KC/H742II/H750VB/F042F6/F072RB/
  F030R8/G071RB/U575ZI/H563ZI/H573/L552ZE/L562/N657X0): wave-1/wave-2
  audit state — since superseded by the wave-2/3, smallprove,
  G4/L4-seat, F0/WB0, M33/N657 and FMC-span proofs recorded above and
  below (all 44 columns now 0 ✗ / 0 ⚠️ in the matrix above). The F4 six
  (F405RG/F405VG/F415OG/F412CE/F417IG/F446RE) carry the full bare-family
  board-matrix entries (`site/test_board_matrix.mjs` ALLN set: adc/pwm/
  oled/tft/buzzer/audio/watchdog/tim_capture/spi_flash/flash/exti/
  comprehensive/can/dac/fsmc/dcmi/qspi/gap10_*/rtc/fpu/mpu/freertos/
  usb_cdc+hid+msc + eth trio where the MAC exists), hence their broad ✅ —
  with the same honest expectFail exceptions as the twins (F446RE I2S/SAI
  ✅ via pin `f446_i2s_sai_audio_capture_through_map` (I2S2ext + SAI1/SAI2
  capture through its map; the `i2s_sai_test` expectFail there is the
  firmware's I2S3ext-seat assumption — F446 silicon has no I2S3ext,
  SPDIF_RX owns 0x40004000); F412CE DFSDM ✅ via pin
  `f412_dfsdm_injected_settle_through_map`; the F405-family QUADSPI ✅ rides the explicit 0xA0001000
  fallback slot — the ST SVD omits the block — proven by qspi_test/
  gap10_qspi on those maps; F417IG has no QUADSPI silicon, N/A). The other
  19 follow the F767ZI/WB09KE/U585AI bar: USART ✅ from the chip's own
  Arduino/blinky/browser Serial proof, plus only chip-specific e2e beyond
  it (F042F6 CAN ✅ via the `site/test_m0_can.mjs` bxCAN loopback; F756ZG/
  F769II Ethernet ✅ via their eth trios; F756ZG/F765II FLASH+LTDC ✅ via
  census-pin ACR/SSCR readbacks `f756_map_claims_flash_ltdc_eth_qspi` /
  `f765_map_claims_flash_ltdc_dbg_sdmmc`, the F767ZI precedent; U585AI
  QUADSPI ✅ via TF-M e2e OCTOSPI2 + Internal FLASH ✅ via TF-M guest
  OPTR/SECWM reads; L552ZE DMA ✅ via `dmaattr_l5_snapshot_judge`
  memcopy exercised on its own map);
  H742II/H750VB gained chip-specific proofs (2026-12-15): Ethernet ✅ via
  their eth trios (`eth_http_h742`/`eth_dhcp_h742`/`eth_test_h742` +
  `_h750` twins, `site/test_board_matrix.mjs` + build_family fams
  h742/h750); FPU ✅ via `fpdp_h742`/`fpdp_h750` matrix entries;
  GPIO/FLASH/LTDC/CRC ✅ via pin `h742_h750_functional_readbacks`;
  RNG ✅ via `h742_h750_rng_entropy_through_map`; USB OTG FS ✅ via
  `h742_h750_otg2_fs_seat_smoke`; H750VB-only CRYP/HASH ✅ via
  `h750_cryp_hash_vectors_through_map`; all other present-and-claimed
  rows stay ⚠️. F767ZI CAN ✅ via the CAN3 native pin on its own map
  (`can3_claimed_f767_tx_and_cansb28_all_to_can1`: CAN3 at 0x40003400 TX
  completes TME0/TXOK0 + CANSB=28 bank27 accepts for CAN1, seats 104–107;
  DBGMCU CAN3 freeze bit13 pinned on the F767 map). The F7 census pins
  assert slot claims only for Ethernet_MAC/QUADSPI/JPEG/SDMMC — no MACCR
  or QSPI register readback — so those rows stay ⚠️ on F767ZI/F765II
  (F756ZG/F769II Ethernet ✅ rides the trios, not the pins). F765II
  SDIO/SPI stay ⚠️: the PX4 FMU-v5 probe (`.pw-scratch/f765/`, SDMMC1 +
  SPI2/PF5 FRAM peers) bound both cards and reached mount-fail →
  `formatting /dev/mmcsd0`, then HardFault panic-loops in mkfs at every
  cadence tried (identify/init exercised, no clean block round-trip;
  probe-only, no preset). Arduino boots on F767ZI/F756ZG/F765II
  (`test_arduino_boards`: banner/ticks/`Arduino done`; PB0 toggles
  host-asserted on F767/F756, mask 0 on F765) exercise RCC/FLASH/
  GPIO/SysTick/USART only — SystemInit never enables or pets IWDG
  (verified in core 2.12.0 `system_stm32f7xx.c`: zero IWDG references),
  and the bundled GPIO·EXTI·watchdog row needs EXTI/watchdog evidence
  beyond a toggle, so it stays ⚠️ (the tier-2 precedent). F769II has
  no Arduino FQBN; `blinky_f769` (USART+GPIO only, no DMA/interrupts)
  + eth trio are its proofs, and its census pin asserts no FLASH/LTDC
  register readback, so FLASH/LTDC stay ⚠️ there. Everything
  else present-and-claimed is ⚠️ — including on the census-identical
  siblings (H742II vs H743ZI, F756ZG vs F746ZI, the M33 quintet vs U585AI),
  whose twin ✅s do not transfer without a chip-specific proof. ✗ cells in
  this tranche: F769II CEC/LPTIM (claimed since the §159 name-arm sweep — pin
  `f769_cec_lptim_claimed` downcasts both + LPTIM ARR reset read, no
  functional exercise, so ⚠️ stands; CAN3 likewise claimed (§165,
  0x40003400, pin-proven on F767/F413 maps only — F769 ⚠️; I2C4/SAI2
  remain sub-instance holes under their ⚠️ rows), G431KB CAN/CORDIC/FMAC/UCPD
  (claimed since the G474 completion — pin
  `g431_fdcan_cordic_fmac_ucpd_claimed` downcasts all four on the G431 SVD
  plus a UCPD1 CFG1 write→readback: UCPD ✅, CAN/CORDIC/FMAC ⚠️), WB05KZ ADC (wb0_layout
  since §159; conversion pinned on the WB05 map in the wave-2 audit below →
  ✅), N657X0 DMA/LPTIM/SPDIFRX/UCPD
  (GPDMA/HPDMA claimed and executing (AGENTS §199/§222; own-map DMA ✅
  §202), LPTIM1–3/SPDIFRX/UCPD claimed and pin-proven (§196/§194/§209);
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
- Smallprove lane (2026-12-15): the last single-digit ⚠️ columns closed
  via native pins through each chip's own SVD map (`smallprove_tests` in
  `peripherals/mod.rs`): F413ZH LPTIM ✅ (`f413_lptim_counter_through_map`),
  F412CE DFSDM ✅ (`f412_dfsdm_injected_settle_through_map`), F446RE I2S/SAI ✅
  (`f446_i2s_sai_audio_capture_through_map`), CEC ✅
  (`f446_cec_tx_rx_through_map`), SPDIFRX ✅
  (`f446_spdifrx_bmc_decode_through_map`; per-map IRQ seat since landed
  — AGENTS §196: F446 pends 94, F746/F7/H7 97, N657 152; polled BMC
  decode proven here, interrupt seat pinned there), F469II LTDC touch ✅
  (`f469_ft5336_touch_image_through_map`), H743ZI/H745ZI SWPMI ✅
  (`h743_h745_swpmi_loopback_through_maps`). All six columns: 0 ⚠️.
- G491RE/G431KB/L432KC proof audit (2026-12-15): Arduino boots
  re-verified PASS on all three maps (`test_arduino_boards`:
  generic_g491re ok (mask 0), nucleo_g431kb/nucleo_l432kc ok with
  toggles=5 host-asserted) and `blinky_g491` PASSes its board-matrix
  entry. Boot exercises RCC/FLASH/GPIO/SysTick/USART only, so per
  the tier-2 precedent above the bundled GPIO·EXTI·watchdog row and
  the FLASH row stay ⚠️ on all three (no EXTI/watchdog/TIM-matrix
  entries for these boards, no per-map FLASH ACR readback pin);
  USART ✅ already rides the boot. Per-map census pins run:
  `g491_map_claims_reduced_set` (slot-claims only — ADC1/FDCAN1/
  USART2/RCC, no register readback, so CAN/ADC stay ⚠️),
  `g431_map_claims_aes_sai_dac` (slot-claims) +
  `g431_fdcan_cordic_fmac_ucpd_claimed` (Fdcan/Cordic/Fmac/Ucpd
  downcasts + FDCAN CREL reset read + UCPD1 CFG1 write→readback:
  UCPD ✅ on the F767 readback precedent, CAN/CORDIC/FMAC ⚠️),
  `l432_map_claims_sdmmc_dfsdm_adc_common_usb` (slot/downcast/vector
  claims + PB3 ODR/BRR GPIO readback — GPIO subpart only, so the
  bundled row stays ⚠️; SDMMC/DFSDM/USB/DAC/AES/ADC stay ⚠️).
  G474-map pins (`g474()` helpers in fdcan/hrtim/comp/tim/usart) and
  mock `t_rcc` (stm32f407 map) are not parameterized by these SVDs
  and do not transfer. All other present-and-claimed rows stay ⚠️.
- F042F6/F072RB/F030R8/G071RB/WB09KE/WB05KZ wave-2 proof audit
  (2026-12-15, `.pw-scratch/f0prove2/`): test-only native pins drive
  each chip's own SVD map (F042/F072 share the f0x2 map): CRC32
  vector (`f0_wb0_crc_vector_through_maps`), FLASH ACR 0x705 readback
  on F0/G071 (`f0_g071_flash_acr_through_maps`) + WB05 FLASH_CTRL
  WRITE queue/CMDDONE through the WB05 map
  (`wb05_flash_ctrl_write_through_map` — WB05-specific functional
  pin, superseding the WB09-sized guest-proof hold), GPIO
  MODER/BSRR/BRR + IWDG KR-unlock PR/RLR + WWDG readbacks
  (`f0_g071_wb0_gpio_watchdog_through_maps`), F0 EXTI IMR/RTSR
  (`f0_exti_imr_through_maps`), TIM PSC/ARR + CNT advance under CEN
  (`f0_g071_wb0_tim_counter_through_maps`), RTC BKP0R/BKP1R storage
  on F0/WB0 (`f0_wb0_rtc_bkpr_through_maps`), G071 DMA1 CH1 MEM2MEM
  TC→IRQ9 (`g071_dma_mem2mem_through_map`), ADC conversions (EOC+DR
  on the F0/G071 new-layout maps; CTRL→IRQ_STATUS EOC on both WB0
  maps), I2C1 CR1 / SPI CR1+CR2 readbacks (F756-ACR/G431-CFG1
  readback precedent; no bus transfer claimed), WB0 RNG/TRNG
  seeded-entropy drain (`wb0_rng_entropy_through_maps`). Upgrades:
  CRC/Timers/I2C/SPI/ADC on all six; FLASH on
  F042/F072/F030/G071/WB05; RTC on F042/F072/F030/WB09/WB05; RNG on
  WB09/WB05; DMA on G071; GPIO·EXTI·watchdog on F042/F072/F030.
  WB0 DMA follow-up (2026-12-15, `.pw-scratch/wb0dma/`): the single
  "DMA" IRQ17 panic is FIXED — `dma_f1_seats` now seats every
  channel from the exact-name SVD vector ([17;8] on both WB0 maps),
  `stream_irq` degrades to no-IRQ (-1) unseated instead of panicking
  on any map, and "DMA" is a slot-0 owner in `flip_stream_target`
  (EN/CNDTR settle + CIRC requeue). WB09/WB05 DMA ✅ via
  `wb0_dma_mem2mem_through_maps` (CH1 MEM2MEM staged + TC→IRQ17 +
  ISR through each map) + dma.rs pins (seated settle/CIRC, unseated
  degrade). Held: G071 GPIO-row (EXTI IMR1@0x80 reads 0 — G0 seat unserved,
  probe-verified) and RTC (G0 CR@0x18 / backup seats differ from the
  canonical model, so no silicon-offset pin is honest); WB09/WB05
  GPIO-row (WB0 SVDs carry no EXTI block or slot); F072 CAN (no F072-sizes
  loopback), F042/F030 USB (no enumeration proof at those sizes),
  SD-over-SPI/DAC/CEC/COMP/TSC/CRS/DFSDM/WB09-CRYP/DMAMUX/PKA/
  UCPD/VREFBUF/LPTIM (claimed, no per-map functional proof).
  Checker 50×44 0 bad.
- G071RB seat-fix audit (2026-12-15, `.pw-scratch/g071seats/`): the
  two held wave-2 defects are FIXED — EXTI G0 split-register seats
  (IMR1@0x80, RTSR1@0x00, RPR1/FPR1@0x0C/0x10 split pendings,
  in-block EXTICR1-4@0x60 with 3-bit port fields, IMR2@0x90;
  grouped IRQs EXTI0_1=5/EXTI2_3=6/EXTI4_15=7) and RTC ICSR seats
  (SSR@0x08, CR@0x18, CALR@0x28, ALRMAR@0x40, SR@0x50/MISR@0x54
  translated flags, SCR@0x5C clear; no BKP/CALIBR/TAFCR in G071
  silicon — alarm IRQ2 = the RTC_STAMP census vector) flip by SVD
  content (`Exti::set_g0_layout` keyed on bare RPR1+IMR1+EXTI0_1,
  `Rtc::set_g0_layout` keyed on bare ICSR+CR, which also reseats
  the G4/L5/U5 maps sharing the ICSR seat law). Pins fail-pre
  (through-map IMR1@0x80 + SR-not-BKP discriminators +
  flip-off-on-F407 pin; unit pins cover EXTICR port routing,
  SR/SCR/MISR translation and alarm→IRQ2). Upgrades: G071RB
  GPIO·EXTI·watchdogs ✅ (wave-2 GPIO/IWDG/WWDG pin + this lane's
  EXTI pin) and RTC ✅. F4-family paths byte-identical.
- G491RE/G431KB/L432KC chip-specific proofs (2026-12-15, wave-2,
  `g4l4_wave2_prove_tests` in peripherals/mod.rs, 15 pins):
  G491RE ⚠️ 25→4, G431KB 25→4, L432KC 29→5. Upgraded on through-map
  functional pins (CRC vector, RNG drain, FLASH ACR+KEYR, GPIO/EXTI/
  WWDG, TIM3 tick+IRQ29, ADC conversion, DAC TEN/DOR, I2C NACK flow,
  SPI transfer, RTC init+BKP at silicon seats — G4 backup registers
  via the TAMP block at +0x100, L432 via RTC+0x50 — CAN (FDCAN
  loopback on G4, bxCAN delivery on L432), USB_WB SETUP smoke (G4,
  EP0R reset + EPR0/ISTR via bus), AES-128 ECB vector (G431/L432),
  CORDIC sin + FMAC FIR + LPTIM counter + DMA MEM2MEM staging +
  DMAMUX store (G4), COMP DAC-vs-pin compare (L432), OPAMP/CRS/
  VREFBUF/UCPD stores, SWPMI LPBK echo + LCD UDR flow + TSC
  acquisition + DFSDM sinc settle + QUADSPI indirect read +
  FIREWALL masks (L432)). Held: COMP on G491/G431 (the g4_layout
  flip detector keys on COMP_C7CSR; their 4-comparator SVDs
  C1..C4 don't flip, so WB fields seat a G4-field block — INPSEL
  @7-WB vs @8-silicon), USB on L432 (model PMA at +0x100 vs silicon
  USB_SRAM at +0x400), FPU (needs a guest cell), SD-over-SPI/SDIO/
  I2S-SAI (peer/guest proof not replicated this lane; COMP/USB seats
  since fixed — AGENTS §205; FPU/SD-over-SPI/SDIO/I2S-SAI since earned
  — §210 wave-3 bullet below). Flagged
  residuals: OPAMP on G4 maps runs the model's H7-mask mode (the
  TCMR1-name detector misses OPAMPn_TCMR on every G4 SVD; the
  asserted EN/PGA_GAIN/TCMR fields are silicon-defined under both
  masks — same behavior the G474RE ✅ already stands on); CRS IRQ
  pends the model's WB-seat 42 (silicon 75 G4 / 82 L4 — register
  datapath proven, IRQ number not); bxCAN BTR write mask drops
  LBKM (delivery proven, loopback-bit readback not asserted);
  L432 BKPR20-31 sit beyond the model's 20-entry array; EXTI
  *2-group seats are F303-style in the model (IMR2@0x18 vs SVD
  0x20 on G4/L4 — bank-1 proven only; the OPAMP-detector/CRS-seat/
  BTR-mask/BKPR-count items above since fixed (AGENTS §205)). Checker
  50×44 0 bad.
- F042F6/F072RB/F030R8/G071RB/WB09KE/WB05KZ/G491RE/G431KB/L432KC
  wave-3 proof audit (2026-12-15, `.pw-scratch/f0prove3/`): 52 cells
  earned — I2C/SPI regfile-peer transfers + SD-over-SPI CMD17
  byte-exact through each map (`f0prove3_tests`: i2c/spi/sd pins),
  F072 CAN guest loopback at F072 sizes (`site/test_f072_can.mjs`),
  F0 USB UsbWb SETUP+IN at the +0x400 PMA window, DAC TEN-law, CEC
  TX/RX exact-tick, TSC acquisition, CRS sync/FECAP, G071 UCPD/
  VREFBUF/DMAMUX/LPTIM, WB0 PKA MODEXP + DMAMUX, G4/L4 SAI capture,
  L432 SDMMC CMD24->17 round-trip, FPU via portable hard-float
  guest `firmware/fpu_g4` (`site/test_fpu_g4l4.mjs`, PASS x3).
  Model fixes landed with fail-pre pins: VRINT gate missing the
  bit23 term claimed VSUB Vn=7 forms as VRINTX (`fpu_vsub_vn7_not_
  vrintx`, thumb.rs); SYSCFG dispatch window now enabled for the
  SYSCFG_COMP (F0) / SYSCFG_COMP_OPAMP (F3/H7) names (EXTICR+COMP
  read 0 over the bus on F0x2 before); F0 packed COMP_CSR decode
  (syscfg.rs f0_layout) + G0 COMP layout (comp.rs g0_layout,
  INPSEL@8/INMSEL@4/EXTI17-18); SAI/TSC/PKA IRQ seats from the SVD
  census (set_irq overrides); G071 LPTIM1/2 CMSIS fallback seats
  17/18 (its SVD declares none). Held: WB09KE/WB05KZ GPIO row (WB0
  SVDs carry no EXTI block — bundled row cannot conjunctively
  prove), WB09/WB05 DFSDM + WB09 CRYP/COMP (no such blocks in the
  WB0 SVDs — census absence, cells stay ⚠️). Checker 50×44 0 bad.
- WB0 census-absence resolution (2026-12-15, `.pw-scratch/wb0census/`):
  full SVD XML census of `stm32wb09.svd`/`stm32wb05.svd` (27 peripheral
  entries each, zero `derivedFrom` aliases anywhere) resolves the held
  cells: DFSDM (both chips), WB09 CRYP and WB09 COMP are absent as
  peripheral entries (0 name matches; DFSDM/sigma-delta/MDF/ADF and
  AESEN/CRYPEN/DFSDMEN clock-bit strings all count 0) → ⚠️→N/A.
  The look-alike mentions are intra-block, not CRYP/COMP silicon:
  WB09 AES appears only as TRNG post-processing fields inside TRNG
  @0x48600000 (AES_RESET/NB_LOOP_AES/AES_INIT/… — entropy
  post-processing, no DIN/DOUT cipher datapath) and as BLE-radio
  manual-AES registers inside BLUE @0x60000000 (MANAESKEY*/MANAESCMDREG/
  AESLEPRIV* — identical register set on WB05, whose CRYP cell was
  already N/A); COMP_1..4/COMP_SEL are ADC offset/gain-compensation
  registers inside ADC @0x41006000 (identical on WB05, COMP already
  N/A there). The GPIO·EXTI·watchdogs row on both chips stays ⚠️:
  mixed census — GPIOA @0x48000000 (IRQ15) / GPIOB @0x48100000 (IRQ16),
  TIM2/16/17 and IWDG @0x40003000 are present and claimed, but there is
  no EXTI or WWDG block anywhere in either SVD (0 substring hits; the
  only SYSCFG strings are RCC APB0ENR/APB0RSTR fields SYSCFGEN/
  SYSCFGRST), so the bundled row cannot conjunctively earn ✅ and a
  whole-row N/A would falsely deny the present GPIO/timer/watchdog
  silicon. Checker 50×44 0 bad.
- WB09KE/WB05KZ GPIO row earned (2026-12-15, `.pw-scratch/wb0prove/`):
  test-only `wb0prove_tests` pins drive each chip's own SVD map —
  `wb0_gpio_through_maps` (GPIOA/GPIOB MODER/OTYPER/OSPEEDR/PUPDR/
  AFR readbacks, ODR direct write, BSRR set+reset halves, BRR
  clears, IDR output-level + pull-up resolution),
  `wb0_iwdg_kr_gating_sr_through_maps` (KR=0x5555 gating: locked
  PR/RLR writes ignored, unlocked PR=5 / RLR=0x2AB read back, SR
  PVU|RVU flags), `wb0_absent_subblocks_census` (census carries
  GPIOA/GPIOB/IWDG; EXTI/DFSDM/WWDG/CRYP zero hits, no COMP
  peripheral, no AES/EXTI slot bases claimed). Row judgment: the
  bundled row is judged on its present subparts — the EXTI subpart
  is N/A-by-silicon on WB0 (no EXTI block in the SVD census) and
  WWDG is likewise absent (IWDG is the only watchdog silicon);
  GPIO+watchdogs proven through-map, hence ✅ (cf. the I2S/SAI row
  ✅ on F401/F411 with SAI absent). GPIOA/GPIOB port-IRQ pend
  (IRQ15/16) landed since: WB0 has no EXTI block — the interrupt
  config lives in SYSTEM_CTRL IO_DTR/IBER/IEVR/IER/ISCR (RM0505
  §8), now live with edge/level detection on tick (pin
  `wb0_gpio_port_irq_pends_through_system_ctrl`, §244; MODER
  input-mode gate documented not enforced). DFSDM/CRYP/COMP cells are already
  N/A via the census lane. Checker 50×44 0 bad; WB09KE/WB05KZ
  WARN 0.

## Chips

| Chip | CPU | Memory | Notes |
|------|-----|--------|-------|
| STM32F407VG | Cortex-M4F @168 MHz | 1 MB flash, 128 KB + 64 KB SRAM | Ethernet MAC, CAN ×2, USB OTG FS+HS, SDIO, DAC, RNG, CRC. DISCO_F407VG board (primary sweep host): Serial = USART2 (PA2/PA3), I2C1 = PB6/PB7, SPI1 = PA5/PA6/PA7. |
| STM32F401CE | Cortex-M4F @84 MHz | 512 KB flash, 96 KB SRAM | No CAN, no Ethernet, no DAC, no LTDC. BLACKPILL_F401CE. |
| STM32F411CE | Cortex-M4F @100 MHz | 512 KB flash, 128 KB SRAM | No CAN, no Ethernet, no LTDC. BLACKPILL_F411CE. |
| STM32F446RE | Cortex-M4F @180 MHz | 512 KB flash, 128 KB SRAM | CAN ×2, DAC, DCMI, FMC, QUADSPI, SAI ×2, USB OTG FS+HS; no Ethernet/LTDC/RNG/CRYP/HASH. FMPI2C/SPDIF_RX/HDMI_CEC claimed (§159 name arms; CEC/SPDIFRX ✅ via smallprove pins). Nucleo-64 (PA5 LED, USART2 VCP). DEV_ID 0x423 assumed (RM0390). |
| STM32F412CE | Cortex-M4F @100 MHz | 512 KB flash, 256 KB SRAM | CAN ×2, RNG, QUADSPI, DFSDM, SPI5, SDIO; no DAC/DCMI/Ethernet/LTDC/CRYP/HASH. I2C4 claimed (pin `f412_dfsdm_i2c4_claimed`). BlackPill (PC13 LED, USART1). DEV_ID 0x422 assumed (RM0409). |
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
| STM32N657X0 | Cortex-M55 @800 MHz (ARMv8.1-M + Helium + TrustZone) | 2 MB XSPI window @0x70000000, 2 MB AXISRAM @0x34000000 | Nucleo-144 N657X0 record (`v8m`+`tz`): official ST SVD (Keil.STM32N6xx_DFP 1.2.2 — absent from the Arduino-core 2.12.0 SVD cache; no GenN6 FQBN there, bare proof only). Census pin `n657_map_claims_svd_seats` (28 claimed seats at census; GPDMA/HPDMA since claimed and executing, incl. fixed-side/exchange/2D modes — AGENTS §199/§222, trigger-conditioned moves parked; RAMCFG/RISAF-class blocks since implemented as storage+locks — §170; LPTIM1–3 claimed). Synthetic `n657_blinky` boots on the real map (`site/test_n657_blinky.mjs`); DEV_ID 0x486 from the SVD's own DBGMCU_IDCODE enum. NOT the OpenMV AE3 chip — AE3 is Alif Ensemble (its MHU/UTIMER seats stay SVD-gated off this map; AE3 images fault into BusFault_Handler ≤500k inst here, stand-in remains the AE3 vehicle). |
| STM32F427ZG | Cortex-M4F @180 MHz | 1 MB flash, 192 KB + 64 KB CCM SRAM | F427-class: Ethernet, CAN ×2, DAC, DCMI, CRYP/HASH/RNG, SAI1/DMA2D, QUADSPI (explicit slot); no LTDC silicon. Generic (PA6 LED convention). DEV_ID 0x419 (ll_system.h). Matrix OK25/WARN0 after §282 transfer pins. |
| STM32F439ZI | Cortex-M4F @180 MHz | 2 MB flash, 192 KB + 64 KB CCM SRAM | F429-class + LTDC (SSCR pin-proven; touch ⚠️). Nucleo-144 (PB0 LED, USART3 PD8/9). DEV_ID 0x419. Matrix OK27/WARN0 after §282. |
| STM32F410RB | Cortex-M4F @100 MHz | 128 KB flash, 32 KB SRAM | Minimal F4 die: ADC1, USART1/2/6, DAC, RNG, LPTIM1; no CAN/Ethernet/USB. Nucleo-64 (PA5 LED, USART2). DEV_ID 0x458. Matrix OK15/WARN0 after §282. |
| STM32G030C8 | Cortex-M0+ @64 MHz | 64 KB flash, 8 KB SRAM | Entry G0: no DAC/COMP/LPTIM/USART3. Generic (PA5 proof pin). DEV_ID 0x456 ASSUMPTION (G0 family). G0 RCC bare-name key (§281). |
| STM32G070RB | Cortex-M0+ @64 MHz | 128 KB flash, 36 KB SRAM | G0 + DAC/COMP/LPTIM/CEC (COMP DAC-vs-pin + CEC TXEND proven §281). Nucleo-64 (PA5 LED, USART2). DEV_ID 0x460 assumed. |
| STM32L052 | Cortex-M0+ @32 MHz | 64 KB flash, 8 KB SRAM | L0 family opener (§283): own RCC layout (l0_layout: CFGR@0xC, CSR@0x50), COMP inside SYSCFG_COMP. DEV_ID 0x417 (RM0376 Cat-3). CRYP N/A by SVD census (RCC CRYPEN bit is residue). |
| STM32U031 | Cortex-M0+ @56 MHz | 64 KB flash, 12 KB SRAM | U0 entry (§283): Cortex-M0+ NOT M33 (no GTZC/SEC blocks — census correction); WB-offset RCC seats (u0_layout via RCC_DBGCFGR). DEV_ID 0x459 (SVD enum). |
| STM32C031 | Cortex-M0+ @48 MHz | 32 KB flash, 12 KB SRAM | C0 entry (§283): G0 RCC seats via RCC_CSR1 key; no DAC/RNG/TSC/CRS/LPTIM/COMP. DEV_ID 0x453 (ll_system.h). |
| STM32F103C8 | Cortex-M3 @72 MHz | 64 KB flash, 20 KB SRAM | Blue Pill clone of the F103CB record (same SVD file, 64K flash extent); blinky_f103 boots on the clone record — CB twin proofs NOT transferred (⚠️ honest per §152 bar, §283). |
| STM32F103CB | Cortex-M3 @72 MHz | 128 KB flash, 20 KB SRAM | F1 pilot (phase 1): shared decoder + M3 strict profile (`strict_cm3`), F1 GPIO/RCC layout variants, BKP + F1 RTC counter + AFIO models with live TIM remapping (see F103 pilot section). Blue Pill (PC13 LED). |
| STM32F469II | Cortex-M4F @180 MHz | 2 MB flash, 320 KB SRAM + 64 KB CCM | F429 silicon + QUADSPI + DSIHOST (SVD census: F429 + those two blocks, same bases). Ethernet, LTDC, DMA2D, CAN ×2, DAC, DCMI, CRYP/HASH/RNG. Discovery F469I (PG6 LED1). DEV_ID 0x434 (ST ll_system.h). No Arduino FQBN in core 2.12.0 (boards_entry.txt template only). |
| STM32F769II | Cortex-M7 @216 MHz | 2 MB flash, 384 KB SRAM | F746-class M7 with LTDC + QUADSPI + JPEG + Ethernet; CAN3 claimed (AGENTS §165); I2C4/SAI2 claimed via the I2C/SAI name arms (SAI2 capture-pinned in `f7prove3_tests` where the SVD carries it). Discovery F769I (PJ13 LED1). DEV_ID 0x451 (ST ll_system.h). No Arduino FQBN in core 2.12.0. |
| STM32H742II | Cortex-M7 @480 MHz | 2 MB flash, 128 KB DTCM + 512 KB AXI SRAM | SVD peripheral-identical to H743 (122 entries incl. JPEG — census pin); DP-FPU on (fp_dp). Generic (PB0 blinky convention). DEV_ID 0x450 (STM32H7_DEV_ID). Arduino GENERIC_H742IITX boots (UART4 Serial). |
| STM32H750VB | Cortex-M7 @480 MHz | 128 KB flash, 128 KB DTCM + 512 KB AXI SRAM | Small internal flash (external QSPI is the app image on real boards; QUADSPI mmap window models it). SVD merges Ethernet into one ETH block (Mac + DMA fallback claimed — census pin); CRYP/HASH silicon H743 lacks. WeAct Mini (PB0 convention). DEV_ID 0x450. |
| STM32G491RE | Cortex-M4F @170 MHz | 512 KB flash, 112 KB SRAM (usable) | G474-reduced die: no FMC/HRTIM/QUADSPI/I2C4/TIM5/ADC4-5/FDCAN2-3 silicon (66-entry SVD vs G474's 83). G4 seats by SVD content. Nucleo-64 G491RE (PA5 LED). DEV_ID 0x479 assumed (no local header pins it). |
| STM32F042F6 | Cortex-M0 @48 MHz | 32 KB flash, 6 KB SRAM | CANtact: ARMv6-M strict (`strict_cm0` — BL + DSB/DMB/ISB NOP carve-outs, restricted MRS/MSR). F0x2 SVD: bxCAN (plain "CAN" claim), USB FS device, DAC/CEC/TSC/CRS. RCC takes the F3 seat flip, DMA1 the F1 channel flip, GPIO BRR modeled, HSI48RDY composes in CR2. Arduino GENERIC_F042F6PX + bare-metal `m0_can` bxCAN loopback PASS (`test_m0_can.mjs`). DEV_ID 0x448. No LED_BUILTIN in variant. |
| STM32F072RB | Cortex-M0 @48 MHz | 128 KB flash, 16 KB SRAM | Nucleo-64 F072RB: same F0x2 map as F042 at Nucleo sizes. Arduino NUCLEO_F072RB boots full stack (test_arduino_boards). DEV_ID 0x448. |
| STM32G071RB | Cortex-M0+ @64 MHz | 128 KB flash, 32 KB SRAM (Arduino cap; 36 KB silicon) | Nucleo-64 G071RB: G0 RCC flip (RCC_CRRCR), DMA1/2 F1-channel flip (DMA_CCR1 names), LPUART1 claimed (Nucleo Serial), GPIO @0x50000000 (no GPIOE), DMAMUX/UCPD1/VREFBUF/COMP claimed, DMA2 present. EXTI G0 seats (split RPR1/FPR1, IMR1@0x80, in-block EXTICR) + RTC ICSR seats (CR@0x18, SR/SCR, no BKP in silicon) flip by SVD content. Arduino NUCLEO_G071RB boots full stack. DEV_ID 0x460 ASSUMPTION. |
| STM32F030R8 | Cortex-M0 @48 MHz | 64 KB flash, 8 KB SRAM | Nucleo-64 F030R8: F0x0 map (no CAN/DAC/TIM2 silicon). Arduino NUCLEO_F030R8 boots full stack. DEV_ID 0x440. |
| STM32WB09KE | Cortex-M0+ @64 MHz | 512 KB flash @0x10040000, 64 KB SRAM | Nucleo-64 WB09KE (BLE): ARMv6-M strict (`strict_cm0`). App flash at 0x10040000 with erased-read ROM window below (trim table); PWRC wb0 flip (SR2 SMPSRDY), RCC WB flip via RFSWHSECR + wb0 HSIPLL compose, FLASH_CTRL COMMAND macro engine (programming executes, guest-proven), plain "USART" IRQ8, DMA F1-channel flip, TRNG claimed, SYSTEM_CTRL DIE_ID. Arduino NUCLEO_WB09KE + GENERIC_WB05KZVX boot full stack (`test_arduino_boards`); no bare-metal matrix family (F4-seat demos). DIE_ID 0x120 (SVD reset, all WB0 parts). |
| STM32WB05KZ | Cortex-M0+ @64 MHz | 192 KB flash @0x10040000, 24 KB SRAM | Generic WB05 module: WB09 sibling (TIM2/16/17, SPI3, RNG spelling). Arduino GENERIC_WB05KZVX boots full stack (no LED_BUILTIN). DIE_ID 0x120 (SVD). |
| STM32F767ZI | Cortex-M7 @216 MHz | 2 MB flash, 512 KB SRAM | Nucleo-144 F767ZI: F746-class M7 + Ethernet/LTDC/DMA2D/JPEG/QUADSPI. ST SVD spells LTDC "LTCD" + Flash "Flash" (both claimed); DFSDM vectors SVD-driven. DSI/MDIOS claimed (§244 skeletons upgraded §274: DSI init-completion layer — regulator/PLL settle lock bits, GPSR FIFO-empty, PSR stop/ULPS states, FIR→ISR errors + IRQ98; panel datapath remains a documented store, no DSI panel peer modelled). Bare F4-layout demos hang on the new-layout USART (ISR@0x1C) — faithful; Arduino NUCLEO_F767ZI boots full stack. DEV_ID 0x451 (ST ll_system.h). |
| STM32F765II | Cortex-M7 @216 MHz | 2 MB flash, 512 KB SRAM | Generic F765II (PX4 FMU-v5 target): F767 sibling minus JPEG/DSI silicon. ST SVD spells FLASH/LTDC/DBG/SPDIF_RX (all claimed, census pin `f765_map_claims_flash_ltdc_dbg_sdmmc`); RAM 512K flat silicon (DTCM+SRAM1+SRAM2; Arduino generic _estack caps at 384K, inside the record). Arduino GENERIC_F765IITX boots full stack (UART4 Serial, no LED_BUILTIN). PX4 FMU-v5 v1.18 boots on the F765 map with FRAM (SPI2/PF5) + SD peers to mkfs formatting, then HardFault panic-loops (§70 cadence family, all cadences tried) — nsh not reached, probe-only (no preset). DEV_ID 0x451 (ST ll_system.h F76x). |
| STM32F413ZH | Cortex-M4F @100 MHz | 1.5 MB flash, 320 KB SRAM | Nucleo-144 F413ZH / SPIKE Prime: CAN ×2, DAC ×2, DFSDM1/2 (SVD-driven vectors), SAI, QUADSPI, FSMC, SDIO, SPI5, AES+RNG; no Ethernet/LTDC/DCMI/HASH. FMPI2C/LPTIM claimed (§159 digitless/name arms; LPTIM ✅ via smallprove pin). PB0 LED, USART3 VCP. DEV_ID 0x463 (ST ll_system.h). |
| STM32L432KC | Cortex-M4F @80 MHz | 256 KB flash, 64 KB SRAM | Nucleo-32 L432KC: L4 small die — MSI range in CR[7:4] + CSR MSISRANGE mirror, SDMMC + DFSDM claimed under generic SVD spellings, USB FS device, CAN1, DAC1, QUADSPI; no Ethernet/LTDC/DCMI/FSMC. PB3 LED, USART2 VCP. DEV_ID 0x435 assumed (RM0394, OpenOCD table). Arduino preset pins TB off (translated tick-poll hang in SystemClock_Config; interpreter proven). |
| STM32G431KB | Cortex-M4F @170 MHz | 128 KB flash, 32 KB SRAM | Nucleo-32 G431KB: G4 small die — FDCAN/CORDIC/FMAC/UCPD1 claimed (pin `g431_fdcan_cordic_fmac_ucpd_claimed`; UCPD1 CFG1 write→readback → UCPD ✅, FDCAN/CORDIC/FMAC ✅ via the G4/L4 wave-2/3 through-map pins); DAC1, SAI, USB FS device, AES+RNG; no Ethernet/LTDC/DCMI/FSMC/QUADSPI/HRTIM. PB8 LED, USART1 VCP. DEV_ID 0x468 assumed (RM0440, OpenOCD + ST Community). |
| STM32F405RG | Cortex-M4F @168 MHz | 1 MB flash, 128 KB SRAM + 64 KB CCM | Generic F405RG (Betaflight ecosystem): F407 platform minus LTDC/SAI/UART7-8/UART9-10 — Ethernet, CAN ×2, DAC, DCMI, CRYP/HASH/RNG, QUADSPI. SPI4/5/6 silicon present; the ST SVD omits their entries — claimed via guarded explicit slots (RM0090 seats 84/85/86, §244). UART4 Serial, no LED_BUILTIN in variant. DEV_ID 0x413 (shared with F405/F407, RM0090). |
| STM32F405VG | Cortex-M4F @168 MHz | 1 MB flash, 128 KB SRAM + 64 KB CCM | LQFP100 package sibling of F405RG (Betaflight SpeedyBee/Kakute class): same `stm32f405.svd` file and sizes — identical map (census pin `f405vg_shares_f405_map`). No `GENERIC_F405VGTX` FQBN in core 2.12.0 boards.txt (verified); Arduino proof runs the sibling RGTX bin. Full bare family matrix-verified (unbundled) + ETH trio bundled. DEV_ID 0x413 (shared, RM0090). |
| STM32F415OG | Cortex-M4F @168 MHz | 1 MB flash, 128 KB SRAM + 64 KB CCM | Generic F415OG: ST SVD census-identical to F405/F417 (76 peripherals, same bases; census pin `f415_map_claims_eth_flash_c_adc`) — Ethernet, CAN ×2, DAC, DCMI, CRYP/HASH/RNG; no LTDC/SAI. No `GENERIC_F415OGYX` FQBN in core 2.12.0 (verified); Arduino proof via sibling RGTX build. DEV_ID 0x413 (shared F405/F415/F407/F417, RM0090). |
| STM32F756ZG | Cortex-M7 @216 MHz | 1 MB flash, 320 KB SRAM | Nucleo-144 F756ZG: SVD census-identical to F746 (88 peripherals, same names+bases — no JPEG/DSI silicon; census pin `f756_map_claims_flash_ltdc_eth_qspi`). Ethernet, LTDC, DMA2D, QUADSPI, CAN ×2. PB0 LED, USART3 VCP. Arduino NUCLEO_F756ZG boots full stack (`_estack` 0x20050000); ETH trio matrix-verified. DEV_ID 0x449 (shared with F746). |
| STM32U575ZI | Cortex-M33 @160 MHz (ARMv8-M + TrustZone) | 2 MB flash, 768 KB SRAM | Nucleo board record (`v8m`+`tz` tiers S0–S4): NS `m33_blinky` boots (banner/tick/PA5 toggles, `site/test_m33.mjs`); GTZC implements full access enforcement (`gtzc.rs` + mem.rs judge: MPCBB/TZSC/MPCWM grant + RM0456 §5.4.2 outcomes + TZIC IRQ8; attribution is SAU/IDAU in the core, GTZC gates behind it); hand-built S+NS SG-veneer fixture boots end-to-end (`site/test_m33_tz.mjs`: SAU config → BXNS entry → BLXNS/SG call → BXNS return). SEC_* SVD aliases mirror the NS windows (sec_window). DEV_ID 0x483 assumed. |
| STM32U585AI | Cortex-M33 @160 MHz (ARMv8-M + TrustZone) | 2 MB flash, 768 KB SRAM | U575 sibling sizes/map — NS `m33_blinky` boots (`site/test_m33.mjs`). DEV_ID 0x483 assumed. |
| STM32H563ZI | Cortex-M33 @250 MHz (ARMv8-M + TrustZone) | 2 MB flash, 640 KB SRAM | Nucleo board record (`v8m`+`tz`): NS `m33_blinky` boots (`site/test_m33.mjs`); GTZC full enforcement (MPCBB/TZSC/MPCWM+TZIC) / ICACHE/DCACHE claim as storage. DEV_ID 0x485 assumed. |
| STM32H573 | Cortex-M33 @250 MHz (ARMv8-M + TrustZone) | 2 MB flash, 640 KB SRAM | H563 sibling sizes/map — NS `m33_blinky` boots (`site/test_m33.mjs`). DEV_ID 0x485 assumed. |
| STM32L552ZE | Cortex-M33 @110 MHz (ARMv8-M + TrustZone) | 512 KB flash, 192 KB SRAM | Nucleo board record (`v8m`+`tz`): NS `m33_blinky` boots (`site/test_m33.mjs`); single-GTZC spellings claim with full enforcement (L5 NSWMR scheme + no-PRIV judge). DEV_ID 0x4B2 assumed. |
| STM32L562 | Cortex-M33 @110 MHz (ARMv8-M + TrustZone) | 512 KB flash, 192 KB SRAM | L552 sibling sizes/map — NS `m33_blinky` boots (`site/test_m33.mjs`). DEV_ID 0x4B2 assumed. |
| STM32WB0x | Cortex-M0+ (not M33 — ARMv6-M) | varies (WB05–WB09) | **Wired via the WB09KE/WB05KZ records above** (strict_cm0 lane, not S5a): Arduino NUCLEO_WB09KE + GENERIC_WB05KZVX boot the full stack (`test_arduino_boards`); no separate WB0x record. |
| STM32L496ZG | Cortex-M4F @80 MHz | 1 MB flash, 320 KB SRAM | Nucleo-144 L496ZG: L4 family on its own STM32L496.svd map (77 peripherals = L476 census + CAN2/DMA2D/GPIOI/HASH/I2C4; sizes from Arduino boards.txt NUCLEO_L496ZG 1048576/327680). RCC_CRRCR HSI48 census seats by device name (§298). DEV_ID 0x462 ASSUMPTION (L4 sequence after L476 0x461; no local header pins the numeric). PC7 LED (variant_NUCLEO_L496ZG.h); bare-metal `blinky_l496` boots on the own map (`site/test_l496_blinky.mjs`); datapath pins `l496record_tests`. Matrix OK=33/WARN=1 (FPU ⚠️ held: no chip-specific FPU guest this lane). |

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
  from narrow documented HRTIM sub-stores (BMCLK=9 Reserved — RM0440
  Table 225 has no source for it; ADCUR gating needs the model-wide
  preload/update engine; ADROM needs the UDM up-down mode — AGENTS
  §224/§266; BMCLK on-chip clocks 6-8 + the OCHPEV trigger landed live
  in §266 via GP-timer sampling, and the capture/chopper/burst-mode/
  ADC-trigger/cross-capture datapaths themselves landed live in §224; the BDMA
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
  CSELR pins incl. the real L476 map flip + staging pin). CSELR
  routing is a sharpened documented store (AGENTS §253): RM0351
  §11.6.7/Tables 46–47 (fetched) seat CSELR @0xA8 with each CxS
  nibble selecting that channel's peripheral request (0–7;
  MEM2MEM is the separate SW trigger, so MEM2MEM staging after a
  CSELR write is silicon-true and pinned) — L4 silicon has no
  DMAMUX. Census: zero CSELR/DMA_REQUEST/SetPeriphRequest writes
  in in-tree firmware or Arduino core 2.12.0 cores/variants/
  libraries; HAL/Zephyr write CSELR always paired correctly with
  channel+CPAR+DIR, so CPAR-table gating is unobservable for
  compliant guests (only a misprogrammed-CxS guest could observe
  it — none in census) and is not implemented (no request-line
  model; shared RX/TX CPAR addresses; L432 table is RM0394).
  Reopen on a mismatched-CxS guest.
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
  HRTIM chopper/burst-mode/ADC-trigger routing + cross-timer capture
  landed as live datapaths (AGENTS §224; capture also live via
  `hrtim_inject_event` — §83); BMCLK on-chip clocks 6-8 + OCHPEV
  landed live in §266 (GP-timer sampling; BMCLK=9 Reserved, ADCUR/
  ADROM remain sharpened stores there).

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
  PASSes (`test_arduino_boards` generic_g491re ok — the earlier
  clock-wait FAIL is superseded by the HSI48RDY compose in `rcc.rs`)
  and the bare `blinky_g491` board-matrix entry PASSes. DEV_ID
  0x479 assumed.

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
L4 CSELR request-source selection (RM0351 Tables 46–47) is a
sharpened documented store — staging at EN does not gate on CxS;
see the STM32L476RG bullet (AGENTS §253).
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
latched conversion set; AGENTS.md §34) — engine-proven; the injected/
watchdog sub-features below are guest-cell proven (`adc_injected_test`).

Engine-side depth beyond the sweep cells (matrix therefore stays ✅ for the
regular/DMA path): injected groups are modelled (`adc.rs`: JSQR sequence
with the RM0090 §13.13.12 JL field selection — JL=0 converts only JSQ4 —
JDR1–4 with JOFR offsets SUBTRACTED and sign-extended per §13.4/§13.13.6,
JSTRT/JEOC clear discipline on JDR drains; native pins
`injected_group_runs_jsqr_sequence`/`injected_flags_clear_on_jdr_drain`/
`injected_jsqr_jl_selects_fields_from_jsq4`/
`injected_jofr_subtracts_and_sign_extends`), and the analog watchdog is
modelled with silicon gating — regular-group watch needs AWDEN (CR1
bit 23), injected-group watch needs JAWDEN (`adc.rs::awd_watches`;
AWDEN-only runs demonstrably ignore injected results). Guest proof:
`firmware/adc_injected_test` + `site/test_adc_injected.mjs` PASS on
F407VG and F429ZI (JSQR JL=0/1/2 field order, JOFR subtract/SEXT in both
alignments, JEOC/JSTRT drain discipline, JAUTO, JEOC IRQ18, regular/
injected AWD gating incl. AWDSGL — AGENTS.md §243).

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
  at the tap layer and in-app re-verified (limitation #4, RESOLVED).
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
native pins, device mode byte-identical when FHMOD=0). **Host DMA
engine landed** (GAHBCFG DMAEN bit 5): with DMAEN set, IN completions
write the delivered bytes directly to guest RAM at the channel HDMA
address and OUT arms pre-stage XFRSIZ bytes from guest RAM at HDMA —
HDMA is hardware-updated (advances by the bytes moved) and the DFIFO
staging path is bypassed, moving as staged jobs drained by the memory
owner (`service_sync_dma`, the AE3-USB/CSI pattern; 2 native pins
`host_dma_in_writes_guest_ram_and_advances_hdma` /
`host_dma_out_reads_guest_ram_and_advances_hdma`, DMAEN=0 FIFO path
byte-identical). Still absent by design: HNP/SRP session negotiation,
periodic/isochronous scheduling, split transfers, GTZC judging of
host-DMA moves (documented store — HDMA carries no secure
attribution fields), and HS-instance host mode (FS block only).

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
I2S TX capture out (speaker sink with a bounded FIFO; Philips/MSB/LSBJ
frame formats and 16/24/32-bit data lengths are applied on the sample
path per RM0090 §28.4.3 — two-access 24/32-bit DR splitting, 16-in-32
placement, SAI DS scaling with right-aligned DR — while MCKDIV/I2SDIV
remain register-stored, rate-only in this sample-count model; the
H7-layout CGFR transform is live per RM0433 Fig.641: DATLEN/DATFMT +
APB-access-size packing on the 32-bit TXDR/RXDR words (16-bit
halfword access = one sample, 32-bit access at DATLEN=16 = packed
stereo L-low/R-high, 24-bit right/left-aligned per DATFMT, 32-bit
word — I2SSTD is wire timing only and CHLEN does not enter the
packing; MCKOE/ODD/I2SDIV remain register-stored)), and the SAI register path (`i2s_sai_test`, board matrix f429; F401/F411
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
rounds), JS heap ~8.5 MB, all tap queues drain to 0 (audio FIFO cap +
VecDeque tap queues `fad6581`, page speaker queue capped, UART append
de-quadraticed to a rope). One retention path the Dec-12 audit missed
was censused by the §261 long soak and fixed (§263): the per-USART
`tx_data` Vec retained every emitted byte for the life of a boot
(+311,807 B/min on eth_http); TX emission is now a counter — bytes were
never read back except via the take()-drained UART_OUTPUT sink — so no
unbounded retention path remains engine-side.
Engine-process totals ~100 MB sit far under the ≤512 MB engine-idle
budget; the in-app ≤2 GB page budget and the 1024 MB per-cell
renderer watchdog (baseline 1,050–1,160 MB renderer-only during
compile, tree peaks measured 1.3–1.7 GB in the first resumed cells)
are now FE-verified in-app (limitation #7: budgets/top-of-RAM/120 s
heap session PASS); pace quiet-window cells remain open (limitation
#13) — see `OPENHW-INTEGRATION-STATUS.md` Blockers.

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
   queues drain to 0, engine idle Δ ≈ +38 MB; the one retention leak
   found since (§261 soak: per-USART TX byte Vec) is fixed (§263,
   counter now). In-app verification PASSES (FE re-verify §72: RAM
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
   over the air at W_TX_PAYLOAD commit when RF_CH, CRC mode
   (EN_CRC/CRCO), RF_SETUP data rate and PRIM_RX roles all match and
   TX_ADDR matches an enabled RX pipe address (EN_RXADDR-gated;
   pipe 0 vs RX_ADDR_P0, pipe 1 full compare vs RX_ADDR_P1,
   pipes 2–5 LSB+P1-prefix, non-zero RX_PW_Pn width-checked,
   RX_P_NO from the delivering pipe), with EN_AA ACK semantics
   (TX_DS on delivery/no-ACK transmission, MAX_RT with retained head
   when an expected ACK never arrives), live TX_DS/MAX_RT W1C via
   STATUS, and live FIFO_STATUS/STATUS reads. Proven by 12 native
   pins and guest firmware `firmware/nrf_air_test`
   (`site/test_nrf24_air.mjs` PASS).
   FE wiring DONE (AGENTS §186): two NRF24 modules on one FE board
   pair over the engine radio env end-to-end in the runner
   (`nrfCePoll` CE-edge → `spi.nrfAirFlush`); unit test
   `stm32f4-nrf24-air.test.mjs` 2/2 PASS and the `nrf_air_test` guest
   passes all 19 markers on FE-vendored bytes. Remaining documented
   simplifications: CE timing, CONFIG PWR_UP gating, wire-CRC byte
   computation (mode-equality drop only) and RX_PW=0 variable-length
   payloads; both modules must share the default SPI bus.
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
    those models). Combined/asymmetric PWM OCREF combining census
    (2026-12-15, AGENTS.md §243): not F4 silicon — RM0090 OCxM is 3-bit
    (§17.4.7, values 000–111) with no Combined/Asymmetric section, and
    AN4013 §2.7/§2.8 marks both modes "not available in the original
    series". The 4-bit OCxM[3:0] forms (split bit3 at CCMR bit16/24:
    1100 Combined-PWM1 = OR of the channel pair's OCxREFs, 1101
    Combined-PWM2 = AND, 1110/1111 Asymmetric mux on count direction,
    1000/1001 retriggerable OPM) exist on newer families whose SVDs
    carry OCxM_3 (F3/G0/G4/H5/L4/L5/N6/U5/WB0-class in-tree census;
    RM0410 §26.3.10/11 F7, RM0432 §37.3.13/14 L4). Model state:
    `tim.rs` `oc_mode()` reads the 3-bit field only (CCMR writes
    store bit16/24 verbatim, ignored), so on 4-bit maps 1100/1101
    decode as ForceInactive/ForceActive and 1110/1111 as PWM1/PWM2 at
    the pads; pair-combining, the direction mux, and retriggerable
    gating are unmodelled. Dead-time shaping keys off `oc_ref_level`
    edges, so it would compose unchanged if combining landed.
    Closed as a documented store: zero demand found (no in-tree
    firmware use of OCxM[3]/combined/asymmetric modes, and the
    Arduino-core 2.12.0 HardwareTimer API exposes none; only the
    H7 HAL header defines the constants), and the law varies by
    family (pairing rules, OC5/6 forms, true center-aligned DIR for
    asymmetric — `advance()` simplifies center-aligned to upcount).
    Reopen on a guest that programs OCxM[3]=1.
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
   `66c405f`). Final-tree re-measure (2026-12-15, post-§228 battery;
   load 25–42 rising, powersave, sibling-agent contention throughout):
   TB census replicated again to the digit (19,957,567/20,000,000 =
   99.79%, 1189 hits, 9 ticks both arms, identical on F401/F411/F407/
   F429 maps) and the §52 pace=1 contract is now **confirmed** in a
   fast window (F407 blinky pace1 = 1.002× of the 168M target in an
   877-MIPS-ceiling visit, inside the 0.98–1.02 band; best observed
   page ceiling updated to 877 MIPS, F429-eth 450 MIPS), while the
   sustained storm crawl stays pace-invariant at ~22–42 MIPS on
   F401/F411/F429 blinky (pace1 ≈0.48–0.50 / 0.22–0.40 / 0.18–0.23×;
   pace2 ≈0.09–0.24×) — verdict unchanged: sustained 2x still needs a
   quiet performance-governor host (AGENTS §234). Loaded-host
   pace=2 re-measure (2026-12-16, load1 8.4–14.7, powersave, v311;
   AGENTS §294): F407 ceiling 685–694 MIPS yet pace2 only 0.61–0.73×
   of the 336M target (pace1 re-confirmed 1.005×); F401/F411/F429
   ceilings collapse to 22–35 MIPS (pace2 0.05–0.19×). Instrumented
   A/B decomposes the F407 shortfall: the worker gate's
   2×frameBudget backlog-drop (emu-worker.js) discards allowance
   after >33 ms tick stalls (paceCap pinned at cap; raising it
   2×→8× recovers pace2 to 0.83), but with gate/wall/steps unleashed
   pace2 still caps at 0.84 — sustained in-burst rate under
   contention (~278 MIPS, worker duty ~100%) is below target, so the
   remainder is host-bound and the cap raise is documented but not
   landed (≥98% criterion unmet under load; quiet-host retest owed).
   Update (2026-12-16, AGENTS §297): the 8× backlog cap is now landed
   in both gates (worker `PACE_BACKLOG_FRAMES=8` + legacy mirror);
   instrumented A/B confirms the discard mechanism is gone (cap2
   paceCap pinned at 11.20M/burst every burst; cap8 allowance
   37–38M/burst unconsumed, wall-bound) and pace1 holds the 0.98–1.02
   contract (1.001/0.985 loaded), but loaded pace2 slopes stay
   host-bound (0.51–0.58 at load1 8–26, ceilings 365–538 MIPS) — the
   primary binder §294 identified, unchanged.
   Update (2026-12-16, AGENTS §306): page-side discrimination of the
   heavy-guest caps found a driver defect distinct from the pace
   gate: the worker burst handler painted the full UART buffer
   (≤200k-char textContent rewrite + layout) on every burst,
   starving worker ticks on UART-heavy guests (eth pace1 worker
   idle 70%, rAF ~9fps). Deferring that paint to the loop's existing
   500 ms ceiling restores eth pace1 (F407 adjacent A/B medians
   60.6→118.9 MIPS live, one pair at 0.981×; F429 35.4→101.9 MIPS).
   §304's H7 nested-loop gain is confirmed page-side at +21–37%
   pace1 (one pair at 0.979×) rather than the node ~1.9× — page
   sustained is burst-wall/roundtrip-bound once the engine passes
   ~500 MIPS. Audio/comprehensive/Arduino/M33 caps census as
   engine shapes (exec ≥97% of step wall page-side), not driver.
   Update (2026-12-16, AGENTS §308): sustained-rate collapse
   root-caused to a JS i32 wrap in the TB driver's per-entry runInst
   accumulator (`|0` at emulator.js:3221/3728): at 2^31 cumulative
   instructions per hot block the average went negative, tbShort
   short-gated then permanently declined the block — any guest
   running >~10–20 s fell to interpreter rates (N657 pace1-third
   158 MIPS vs 800 gate-exact post-fix; §307's N657 pace2 slope 158
   was this collapse in the third window, not recorder artifact
   alone). Plain-number accumulation landed (emulator.js v74; pin
   `site/test_tb_runinst.mjs`: pre-fix 91 MIPS vs post-fix 959 MIPS
   final-3s at 16B inst). Post-fix page ceilings (Chrome, triple
   counters agree): N657 pace2 1139 MIPS = 0.71× of 1600 (exec-only
   rate 1201 MIPS — target unreachable on this host without
   exec-rate gains); H743 pace2 0.956× quiet / 0.72–0.76× at
   load ~7 (exec-bound); eth pace2 ≈95% of same-visit max
   capacity. Burst/pipeline levers (steps/wall/depth) no-land:
   diag busy fractions cap recoverable idle at ≤4% (eth) / 0.1%
   (N657), below the ≥10% bar.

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
  `src/engines/stm32f4-emu/vendor/`,
  `public/vendor/board-engines/stm32f4-emu/site/vendor/` and `public/wasm/`
  (glue + wasm + `emulator.js` + `stm32f4.js` always as one matched set).
- Current engine build (vendor v270, 2026-12-15 re-measure):
  wasm sha256 (web target, `site/vendor/`)
  `4a51c4a652add808304baf1d9c77f05c38d70526f27cf846e6cf89908fa531d3`
  (bundler target `stm32-periph-wasm/pkg/` converged to the same
  bytes),
  facade `site/stm32f4.js` sha256
  `22251e99d52d2d4d3a90d14af71c6340752448888793cad0af3ba3f18f99dc97`
  (carries the §53–§225 waves: real-firmware defect fixes, all-family
  boards, M33/TrustZone + GTZC enforcement, Helium phases 1–3 + tail,
  debug fabric, GPDMA/FDCAN/FMC executions; full battery §228 PASS).
  The frontend mirror is sha-verified against this build at each FE sync
  (AGENTS.md §62/§73); re-measure these hashes after any vendor
  rebuild before quoting them.
- Engine self-tests: `cargo test` in `stm32-periph-wasm` (~999
  `#[test]` attributes in-tree; single-threaded batteries AGENTS.md
  §§65/120/128) plus the owner node tests (wire/regfile/spi_sd_arduino)
  and the `npm test` chain.
- Real-firmware boot tests (externally produced firmware actually
  booted: PX4, Betaflight, iNav, Zephyr, Micro-/CircuitPython,
  OpenMV incl. AE3, Pybricks, TF-M, Flipper, ArduPilot, Crazyflie):
  maintained master list at `docs/real-firmware-list.md`.
