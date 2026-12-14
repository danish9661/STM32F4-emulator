---
title: Board STM32G431KB
---

# STM32G431KB — support notes

Nucleo-32 G431KB (128K flash, 32K RAM, 170 MHz). The compact G4 Nucleo: HRTIM-less G43x die with FDCAN, DAC1, CORDIC/FMAC silicon (unmodeled), USB FS device — no Ethernet/LTDC/DCMI/FSMC/QUADSPI silicon.

## Silicon peripherals

GPIOA–G · TIM1–4/6/7/8/15/16/17/20 + LPTIM1 · USART1–3 + UART4 + LPUART1 · SPI1–3 · I2C1–3 · USB FS device · FDCAN1 · DAC1 · ADC1 · SAI · RNG · AES · RTC · CRC · CRS · IWDG/WWDG · EXTI · FLASH · PWR · SYSCFG · DBGMCU · NVIC/SysTick/SCB/MPU/FPU — modeled (G4 seats engage by SVD content; RCC_-prefixed registers tolerated).

**Absent in silicon**: Ethernet MAC, LTDC, DMA2D, DCMI, FSMC, QUADSPI, HASH, USB OTG HS, HRTIM (G47x only), GPIOI–K. **Present but unmodeled** (benign-0 holes): FDCAN (message-RAM seat claimed, node unmodeled), CORDIC, FMAC, UCPD1.

## Board wiring (emulator rig)

- Nucleo-G431KB — LED **PB8**, `Serial` = **USART1** (`0x40013800`, ST-LINK VCP; variant `SERIAL_UART_INSTANCE 101`)

## Demos on this chip

`arduino_nucleo_g431kb` — the Arduino sketch, built for `Nucleo_32:pnum=NUCLEO_G431KB`. (G4 GPIO/RCC seats differ from the F4-seat bare demos; the Arduino preset + census pins are the G431 proof.)

## Verification

- `node site/test_arduino_boards.mjs` — Nucleo-G431KB build PASS
- Census pins: `variants2_tests::g431_map_claims_aes_sai_dac` (incl. RCC wb flip + G0 exclusion), `wb_hsi48_rdy_composes_on_crrcr`, `g4_vosf_settles_to_zero` (cargo), `t_dbgmcu_idcode` (mock)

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
| UART4 | Yes | Full | same USART model | LIN/SC/IrDA stored-only (mock `t_usart_modes`); FE/PE + CTSE live (mock `t_usart_flow_err`); LIN/SC/IrDA protocols live (mock `t_usart_protocols`) |
| SPI1–SPI3 | Yes | Full | master 8/16-bit, CS callbacks, flash/tap slaves, WAV-backed audio + TX capture | slave-select stored + probed, master path runs (mock `t_spi_slave`); HW CRC live + OVR/MODF/FRE/BSY (mock `t_spi_crc_err`); slave gating live via harness SCK (mock `t_spi_slave_gate`) |
| I2C1, I2C2, I2C3 | Yes | Full | master state machine, EEPROM/regfile/tap slaves, IRQs | GCALL/ALERT/ARP answers + host-notify (mock `t_smbus_addr`), PEC + ARLO + TIMEOUT (mock `t_i2c_smbus`); single-master otherwise (mock `t_i2c_multi`) |
| SDIO | Yes | Full | card state machine, CMD0/2/3/5/7/8/9/10/13/16/17/18/41/55, block reads, IRQ49 | ACMD prefix + wide-bus + DAT1 IRQ live (mock `t_sdio_acmd`); width-scaled timing + DTIMEOUT/DCRCFAIL (mock `t_sdio_timing`) |
| TIM1, TIM8 (advanced) | Yes | Full | up/down/center, OC/PWM, input capture + host injection, OPM one-pulse (mock `t_honor_pass`), BDTR/MOE/break + RCR + EGR events (mock `t_gap9`), DBGMCU freeze, TRGO trigger routing (MMS reset/update → ITR slaves), UIF/CC IRQs | encoder counting live via `tim_encoder_step` (SMS/polarity/wrap — mock `t_tim_enc`) |
| TIM2–TIM5 (general-purpose) | Yes | Full | same model (32-bit TIM2/5) + TRGO routing | encoder live (mock `t_tim_enc`); else same gaps minus trigger routing |
| TIM6, TIM7 (basic) | Yes | Full | time-base + UIF IRQ, DBGMCU freeze, TRGO routing | — |
| TIM15, TIM16, TIM17, TIM20 | Yes | Full | time-base + capture/compare + IRQs, DBGMCU freeze, TRGO route targets | no TIM9–TIM14 silicon on G431 (this row is the G4-basic-timer set) |
| ADC1 | Yes | Full | SWSTART conversion, SMPR timing, EOC/OVR/AWD IRQs (overrun latches OVR, DR read clears the pair — mock `t_honor_pass`), ADC_Common CSR/CDR mirror, EOC-triggered DMA staging (`adc_take_dma`), injected group + ALIGN/CONT + JAWDEN gate (mock `t_gap9`), temp/Vref/Vbat canned | LCG samples (deterministic); dual-simultaneous latch via CDR + `adc_dual_latched` probe (mock `t_adc_dual`) |
| DAC | Yes | Full | triggers, LFSR noise + triangle waveforms, DOR readback, sink-sample probe `sink_sample` (mock `t_dac_sink`) | DOR readback IS the sink value (no analog pin layer) |
| DCMI | No | Absent | model exists — see F407 | — |
| FSMC | No | Absent | model exists — see F407 | — |
| ETH MAC/MMC/PTP/DMA + PHY | No | Absent | model exists — see F407 | — |
| MII/RMII pin mirrors | No | Absent | model exists — see F407 | — |
| USB OTG FS (device) | Yes | Full | EP0–3 control + bulk, byte-exact echo, IN+OUT STALL handshake (CTL bit 21, `usb_out_status`), IRQ67 | no isochronous/host (HPTXFSIZ=0); SOF 1 kHz + HS 8x microframes/EOPF, ULPI rate 480/12, VBUS sense, internal-DMA accounting |
| USB OTG HS (FS mode) | No | Absent | model exists — see F407 | — |
| FDCAN1 | Yes | Missing | — | FDCAN node unmodeled (message-RAM window claimed only; G474 precedent) — reads benign-0 |
| RTC + backup registers | Yes | Full | BCD time, alarms A/B, wakeup exits STOP, temperature pair | WUT + timestamp + smooth cal live (mock `t_rtc_wut_ts`); tamper physics + RDP-adjacent BKPR erase (mock `t_rtc_tamper_phys`), SHIFTR shift + ALRMASSR SS gate (mock `t_gap9`); tamper-pin physics N/A |
| CRC | Yes | Full | real CRC-32 | — |
| RNG | Yes | Full | real entropy pool + LCG fallback, SECS flag (mock `t_rng*`) | — |
| CRYP | Yes | Full | AES/TDES modes incl. WB-style key seats where mapped (mock `t_cryp*`) | — |
| HASH | No | Absent | model exists — see F407 | — |
| IWDG, WWDG | Yes | Full | prescalers, window semantics, early-wakeup IRQ, expiry reboots the guest, DBGMCU freeze stops countdown | — |
| DBGMCU | Yes | Full | IDCODE 0x10016468 (DEV_ID 0x468, ASSUMPTION vs RM0440 — OpenOCD DEVID_STM32G43_G44XX + ST Community readback; see `init_svd_chip`) via `init_svd_chip`; APBx freeze honored; `dbgmcu_set_halt`, no catch-up burst | no debugger attached, so halt is a test/driver state |
| DMA2D | No | Absent | model exists — see F407 | — |
| LTDC | No | Absent | model exists — see F407 | — |
| SAI1, SAI2 | Yes | Partial | SAI model claimed via the SVD (`SAI`); I2S2/3 ext sections share the SPI2/3 blocks | SAI2 silicon present but unmodelled (benign-0); proven via i2s_sai_test on F429/F469 maps |
| GPIOK | No | Absent | model exists — see F407 | — |
| GPIOJ | No | Absent | model exists — see F407 | — |
| QUADSPI | No | Absent | model exists — see F407 | — |
| SPI5, SPI6 | No | Absent | model exists — see F407 | — |
| UART7, UART8 | No | Absent | model exists — see F407 | — |
| CORDIC | Yes | Missing | — | SVD block present but unclaimed — reads benign-0 (documented gap) |
| FMAC | Yes | Missing | — | SVD block present but unclaimed — reads benign-0 (documented gap) |
| UCPD1 | Yes | Missing | — | SVD block present but unclaimed — reads benign-0 (documented gap) |
