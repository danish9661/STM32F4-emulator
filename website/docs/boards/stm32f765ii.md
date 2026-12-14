---
title: Board STM32F765II
---

# STM32F765II — support notes

Generic F765II (2M flash, 512K RAM, 216 MHz, Cortex-M7) — the PX4 FMU-v5 target (Pixhawk-class flight controllers). F767 sibling silicon minus JPEG/DSI; the M4F decoder runs its compiler-emitted subset (no cache maintenance modeled). RAM is 512K flat silicon (DTCM 128K @0x20000000 + SRAM1 368K + SRAM2 16K per the CMSIS memory map); the Arduino generic build caps its stack at 384K (_estack 0x20060000), inside this record.

## Silicon peripherals
GPIOA–K · TIM1–14 · USART1–3,6 + UART4/5/7/8 · SPI1–6 · I2C1–4 · SDMMC1/2 · USB OTG FS + HS · CAN1/2 (+CAN3 block) · DAC · ADC1–3 · DCMI · FMC · QUADSPI · SAI1/2 · DFSDM · DMA2D · LTDC · Ethernet MAC/DMA · RTC · CRC · RNG · CRYP · HASH · IWDG/WWDG · EXTI · FLASH · PWR · SYSCFG · DBGMCU · NVIC/SysTick/SCB/MPU/FPU — modeled (shared models; the ST SVD spells FLASH/LTDC/DBG/SPDIF_RX — all claimed, census pin below).

**Absent in silicon**: JPEG, DSI (F767/F769 only). **Present but unmodeled** (benign-0 holes): MDIOS, I2C4 (silicon present, unclaimed).

## Board wiring (emulator rig)

- Generic F765II (Arduino variant) — `Serial` = **UART4** (`0x40004C00`; variant `SERIAL_UART_INSTANCE 4`), no `LED_BUILTIN` (panel LED PB0 follows the F767 Nucleo convention)
- PX4 FMU-v5 — console **USART2** (`0x40004400`); FM25V02A FRAM on **SPI2/CS PF5**, SD card on **SDMMC1**
## Demos on this chip

`arduino_generic_f765ii` — the Arduino sketch (banner + LED ticks + SysTick `delay()`), built for `GenF7:pnum=GENERIC_F765IITX` (core 2.12.0 boards.txt). PX4 FMU-v5 v1.18.0 is **probe-only, not a console preset** (2 MB third-party image, needs FRAM+SD peers): `.pw-scratch/f765/probe_px4_fmuv5.mjs` boots banner → MTD OK (FRAM peer bound) → `nsh: mount failed` → `formatting /dev/mmcsd0`, then HardFault panic-loops in mkfs at every cadence tried (200k/20k/2k/500-inst steps; CFSR INVPC 0x00040000 / PRECISERR 0x00008200 alternating) — the §70/§71 PX4 cadence family, accepted documented limitation, nsh not reached.
## Verification
- `node site/test_arduino_boards.mjs` — Generic-F765II build PASS (banner, tick 0/2, `Arduino done`, no fault; LED mask 0 — no LED_BUILTIN in variant)
- `node site/test_browser.mjs` — `arduino_f765ii` case PASS (same image in-page)
- Census pins: `variants3_tests::f765_map_claims_flash_ltdc_dbg_sdmmc` (cargo; FLASH ACR + LTDC SSCR readbacks, SDMMC2 Sdio downcast, DFSDM vectors 99–102, no JPEG slot on this map), `t_dbgmcu_idcode` (mock)
- PX4 FMU-v5 probe: `.pw-scratch/f765/probe_px4_fmuv5.mjs` (MTD failure absent with the FRAM peer; mkfs cadence wall above)

## Feature matrix (silicon vs emulator)


One row per peripheral — no grouping. Statuses: **Full** = register-level
incl. IRQs/DMA, proven by a passing preset on this chip; **Partial** =
modeled subset (the gap is named); **Missing** = silicon has it, the model
doesn't; **Absent** = no such silicon here. Depth details:
[PERIPHERALS](../peripherals.md); Ethernet depth: [NETWORKING](../networking.md).

| Peripheral | Silicon | Status | Modeled | NOT modeled |
|---|---|---|---|---|
| CPU Cortex-M4F Thumb-2 | Yes | Full | GAS-verified decoder, exact exception entry/return, faults | M0+ is a separate project; UNDEFINSTR/BKPT halt loudly by policy |
| VFPv4-SP FPU | Yes | Full | arithmetic, conversions, single-rounding fused MLA, lazy stacking | — |
| MPU | Yes | Full | region/AP/XN/subregion enforcement, MemManage faults with MMFSR/MMFAR | — |
| NVIC + STIR | Yes | Full | priority grouping, BASEPRI/FAULTMASK, preemption, tail-chaining | — |
| SysTick | Yes | Full | LOAD/VAL/CTRL, periodic IRQ | CALIB reads 0 (no calibration data, by design) |
| SCB | Yes | Full | CPUID, VTOR, AIRCR, SHCSR, CFSR/HFSR, MMFAR/BFAR, CPACR | FPB/ETM/TPIU unmapped-benign (no debugger attached) |
| DWT | Yes | Full | CYCCNT clock, EXCCNT, FOLDCNT | CPI counter (would be fake precision in an interpreter) |
| ITM | Yes | Full | all 32 STIMn ports live (TER-gated): port 0 → UART console, ports 1-31 queue per-port streams (`itm_take_port`/`itm_port_pending`) | no SWO trace sink (bytes stay in-model for the driver) |
| GPIOA–H | Yes | Full | MODER/ODR/IDR/BSRR/AFR, EXTI edge path, LCKR key-sequence + config freeze (mock `t_honor_pass`) | — |
| EXTI | Yes | Full | IMR/RTSR/FTSR/PR, lines → IRQ 6–10/23/40 | — |
| SYSCFG | Yes | Full | MEMRMP/PMC/EXTICR/CMPCR storage; PMC RMII/MII select honored by ETH pin mirrors; EXTICR drives the EXTI line→port map; CMPCR COMP-ready handshake | reserved-bit behavior only (masks documented) |
| PWR | Yes | Full | CR/CSR storage, WUF/SBF on wake (STOP/STANDBY via emulator sleep path), PVD live (PVDO vs PVDE), VOS settle window, F429 overdrive/under-drive handshake (ODEN→ODRDY/ODSWRDY/UDRDY), STOP regulator state live (LPDS/FPDS hold VOSRDY 0 until wake+settle — mock `t_pwr`) | analog rail pinned healthy (PVDO=0 whenever PVDE set) |
| RCC | Yes | Full | HSE/PLL ready delays, real SYS/AHB/APB freq math, CSR reset-cause bits | fail-inject via `rcc_inject_failure` with HSI fallback (mock `t_rcc`); sources lock by default |
| FLASH | Yes | Full | unlock sequence, program + sector erase via the driver | WRP/RDP option bits stored; error flags WRPERR/PGSERR/PGAERR + OPTLOCK/OPTSTRT (mock `t_flash_err`); RDP levels L0/L1/L2 (mock `t_flash_rdp`) |
| DMA1, DMA2 | Yes | Full | 8 streams each, FIFO, double-buffer, mem-to-mem inline | peripheral side staged through the JS driver |
| USART1, USART2, USART3, USART6 | Yes | Full | async TX/RX, 64 B RX FIFO, RXNE/ORE/IDLE, TXE/TC, SBK break, RWU mute (WAKE idle/mark exits — mock `t_gap9`), IRQs (IDLEIE/PEIE/LBDIE; PE is PEIE-gated — mock `t_honor_pass`) | LIN/SC/IrDA enable bits stored + probed, async path unchanged (mock `t_usart_modes`); HW flow control + FE/PE live (mock `t_usart_flow_err`); LIN break + Smartcard NACK + IrDA pulses live (mock `t_usart_protocols`) |
| UART4, UART5 | Yes | Full | same USART model | LIN/SC/IrDA stored-only (mock `t_usart_modes`); FE/PE + CTSE live (mock `t_usart_flow_err`); LIN/SC/IrDA protocols live (mock `t_usart_protocols`) |
| SPI1–SPI4 + I2S2/3 | Yes | Full | master 8/16-bit, CS callbacks, flash/tap slaves, WAV-backed audio + TX capture | slave-select stored + probed, master path runs (mock `t_spi_slave`); HW CRC live + OVR/MODF/FRE/BSY (mock `t_spi_crc_err`); slave gating live via harness SCK (mock `t_spi_slave_gate`) |
| I2C1, I2C2, I2C3 | Yes | Full | master state machine, EEPROM/regfile/tap slaves, IRQs | GCALL/ALERT/ARP answers + host-notify (mock `t_smbus_addr`), PEC + ARLO + TIMEOUT (mock `t_i2c_smbus`); single-master otherwise (mock `t_i2c_multi`) |
| SDMMC1, SDMMC2 | Yes | Full | card state machine, CMD0/2/3/5/7/8/9/10/13/16/17/18/41/55, block reads, IRQ49; PX4 FMU-v5 formats SDMMC1 (mkfs cadence wall — see Verification) | ACMD prefix + wide-bus + DAT1 IRQ live (mock `t_sdio_acmd`); width-scaled timing + DTIMEOUT/DCRCFAIL (mock `t_sdio_timing`) |
| TIM1, TIM8 (advanced) | Yes | Full | up/down/center, OC/PWM, input capture + host injection, OPM one-pulse (mock `t_honor_pass`), BDTR/MOE/break + RCR + EGR events (mock `t_gap9`), DBGMCU freeze, TRGO trigger routing (MMS reset/update → ITR slaves), UIF/CC IRQs | encoder counting live via `tim_encoder_step` (SMS/polarity/wrap — mock `t_tim_enc`) |
| TIM2–TIM5 (general-purpose) | Yes | Full | same model (32-bit TIM2/5) + TRGO routing | encoder live (mock `t_tim_enc`); else same gaps minus trigger routing |
| TIM6, TIM7 (basic) | Yes | Full | time-base + UIF IRQ, DBGMCU freeze, TRGO routing | — |
| TIM9–TIM14 | Yes | Full | time-base + capture/compare + IRQs, DBGMCU freeze, TRGO route targets | — |
| ADC1, ADC2, ADC3 | Yes | Full | SWSTART conversion, SMPR timing, EOC/OVR/AWD IRQs (overrun latches OVR, DR read clears the pair — mock `t_honor_pass`), ADC_Common CSR/CDR mirror, EOC-triggered DMA staging (`adc_take_dma`), injected group + ALIGN/CONT + JAWDEN gate (mock `t_gap9`), temp/Vref/Vbat canned | LCG samples (deterministic); dual-simultaneous latch via CDR + `adc_dual_latched` probe (mock `t_adc_dual`) |
| DAC | Yes | Full | triggers, LFSR noise + triangle waveforms, DOR readback, sink-sample probe `sink_sample` (mock `t_dac_sink`) | DOR readback IS the sink value (no analog pin layer) |
| DCMI | Yes | Full | JS-fed frames, 4-deep FIFO, VSYNC/LINE/FRAME/ERR/OVR + IRQ78, MIS masked status, CROP window, JPEG word-pack mode (+ESS), pin-sync harness gating (VSYNC-arm `dcmi_set_sync`, HSYNC blanking hold, PCLK divider — mock `t_dcmi`) | sensor pixel values always come from the JS feed (no analog sensor) |
| FSMC | Yes | Full | 4 banks, BCR/BTR/BWTR + NAND PCR/SR/PMEM/PATT/ECCR with real ECC engine (order-sensitive 24-bit parity, ECCEN-rise reset), JS bank taps (address + value), wait-state timing live (DATAST+ADDSET stamp `busy_until`, SR BUSY bit 5 — mock `t_fsmc`), NAND backing array via `fsmc_bind_nand` (program 1→0, erase restores, mock `t_fsmc`) | vendor Hamming matrix proprietary (codes differ bit-for-bit — contract, not bits); unwired+unbound banks read 0 |
| ETH MAC/MMC/PTP/DMA + PHY | Yes | Full | MAC/MMC/PTP/DMA blocks, TX checksum offload, RX checksum status, accept filtering (perfect + CRC hash), VLAN gate/invert, PTP + PPS, WOL magic + wakeup-filter CRC, wire pacing, deferral/collision reports, DP83848-style PHY peer (mock `t_eth*` pins) | eth preset on this chip (see Demos) |
| MII/RMII pin mirrors | Yes | Full | TX_EN/CRS_DV/RXD timing windows + COL stretch mirrored into GPIO IDR (`eth_pins_test` on F407/F429 maps) | — |
| USB OTG FS (device) | Yes | Full | EP0–3 control + bulk, byte-exact echo, IN+OUT STALL handshake (CTL bit 21, `usb_out_status`), IRQ67 | no isochronous/host (HPTXFSIZ=0); SOF 1 kHz + HS 8x microframes/EOPF, ULPI rate 480/12, VBUS sense, internal-DMA accounting |
| USB OTG HS (FS mode) | Yes | Full | same device core as FS at 0x40040000, IRQ 77, HS ENUMSPD on ENUMDNE, own `usb_hs_*` host API; e2e = full CDC enum + 2x echo + STALL on the HS block | ULPI rate report 480 (mock `t_ulpi_rate`); microframes + EOPF (mock `t_hs_uframe`); host mode |
| CAN1, CAN2 | Yes | Full | two-node arbitration (lowest ID wins), filters, host injection, IRQs | TEC/REC live + bus-off/EPVF/EWGF/LEC via `can_note_error` (mock `t_can_err`); CAN FD + FDCAN timing NBTP/DBTP (mock `t_canfd`/`t_fdcan_timing`) |
| RTC + backup registers | Yes | Full | BCD time, alarms A/B, wakeup exits STOP, temperature pair | WUT + timestamp + smooth cal live (mock `t_rtc_wut_ts`); tamper physics + RDP-adjacent BKPR erase (mock `t_rtc_tamper_phys`), SHIFTR shift + ALRMASSR SS gate (mock `t_gap9`); tamper-pin physics N/A |
| CRC | Yes | Full | real CRC-32 | — |
| RNG | Yes | Full | real entropy pool + LCG fallback, SECS flag (mock `t_rng*`) | — |
| CRYP | Yes | Full | AES/TDES modes incl. WB-style key seats where mapped (mock `t_cryp*`) | — |
| HASH | Yes | Full | SHA-1/SHA-224/SHA-256/MD5 engine (mock `t_hash*`) | — |
| IWDG, WWDG | Yes | Full | prescalers, window semantics, early-wakeup IRQ, expiry reboots the guest, DBGMCU freeze stops countdown | — |
| DBGMCU | Yes | Full | IDCODE 0x10016451 (DEV_ID 0x451, sourced stm32f7xx_ll_system.h F76x/F77x) via `init_svd_chip`; APBx freeze honored; `dbgmcu_set_halt`, no catch-up burst | no debugger attached, so halt is a test/driver state |
| DMA2D | Yes | Full | R2M/M2M/PFC/blend with the real over-operator; IRQ completion (dma2d_test GE-flip proof on F429, `dma2d_test_f469` here) | — |
| LTDC | Yes | Full | layer0/1 scanout, CLUT (mock `t_ltdc*`), IRQ78-class flags; `ltdc_test_f469` here | — |
| SAI1, SAI2 | Yes | Partial | SAI model claimed via the SVD names (`SAI1`/`SAI2`, SAI2 IRQ 91); audio capture path shared with I2S1 | no F765-specific SAI preset yet — proven on F429/F469 maps |
| GPIOK | Yes | Full | PK3 toggle + ODR readback (`gpio_k_test_f469`) | — |
| GPIOJ | Yes | Full | MODER/ODR/IDR/BSRR/AFR, EXTI edge path (shared GPIO model) | — |
| QUADSPI | Yes | Full | indirect read/write + mmap window, TC/BUSY flags (mock `t_qspi*`); `qspi_test_f469` here | — |
| SPI5, SPI6 | Yes | Full | master 8/16-bit + taps/flash slaves (mock `t_spi*`) | — |
| UART7, UART8 | Yes | Full | same USART model as UART4/5 | — |
| DSI | No | Absent | model exists (see F767) — no such silicon here | — |
| JPEG | No | Absent | model exists (see F767) — no such silicon here | — |
| MDIOS | Yes | Missing | — | SVD block present but unclaimed — reads benign-0 (documented gap) |
