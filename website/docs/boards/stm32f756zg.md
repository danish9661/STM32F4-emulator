---
title: Board STM32F756ZG
---

# STM32F756ZG — support notes

Nucleo-144 F756ZG (1M flash, 320K RAM, 216 MHz, Cortex-M7). Census-identical SVD to F746ZI (88 peripherals, same names+bases): Ethernet, LTDC, DMA2D, QUADSPI, CAN ×2 — the M4F decoder runs its compiler-emitted subset (no cache maintenance modeled). Note: no JPEG/DSI silicon on this die (the round-5 brief's JPEG claim is corrected by the SVD census).

## Silicon peripherals

GPIOA–K · TIM1–14 · USART1–3,6 + UART4/5/7/8 · SPI1–6 · I2C1–4 · SDMMC1/2 · USB OTG FS + HS · CAN1/2 · DAC · ADC1–3 · DCMI · FMC · QUADSPI · SAI1/2 · RTC · CRC · RNG · CRYP · HASH · IWDG/WWDG · EXTI · FLASH · PWR · SYSCFG · DBGMCU · NVIC/SysTick/SCB/MPU/FPU — modeled (shared models; LTDC claimed via the "LTDC" spelling, Flash via "FLASH").

**Absent in silicon**: JPEG, DSI, MDIOS (F767/F769-only blocks). **Present but unmodeled** (benign-0 holes): I2C4 (silicon present, unclaimed), SAI2 (silicon present, unclaimed — SAI1 only modeled), CEC, SPDIFRX, LPTIM1.

## Board wiring (emulator rig)

- Nucleo-F756ZG — LED **PB0**, `Serial` = **USART3** (`0x40004800`, ST-LINK VCP; variant `SERIAL_UART_INSTANCE 3`)

## Demos on this chip

`arduino_nucleo_f756zg` — the Arduino sketch (banner + LED ticks + SysTick `delay()`), built for `Nucleo_144:pnum=NUCLEO_F756ZG` (FQBN exists in core 2.12.0; `_estack` 0x20050000). ETH trio bundled (`eth_http_f756` / `eth_dhcp_f756` / `eth_test_f756`, USART_NEW_LAYOUT builds, matrix-verified). Other bare F4-layout demos are not built for this map (F746 precedent): they poll USART SR at +0x00 while F756 silicon is new-layout (ISR@0x1C) — a faithful hang shared with real hardware.

## Verification

- `node site/test_arduino_boards.mjs` — Nucleo-F756ZG build PASS (banner, tick 0/2, ≥2 LED toggles, `Arduino done`, no fault)
- `node site/test_board_matrix.mjs f756` — ETH trio PASS (no bare-family entries, F746 precedent)
- Census pins: `variants5_tests::f756_map_claims_flash_ltdc_eth_qspi` (cargo), `t_dbgmcu_idcode` (mock)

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
| SDIO | Yes | Full | card state machine, CMD0/2/3/5/7/8/9/10/13/16/17/18/41/55, block reads, IRQ49 | ACMD prefix + wide-bus + DAT1 IRQ live (mock `t_sdio_acmd`); width-scaled timing + DTIMEOUT/DCRCFAIL (mock `t_sdio_timing`) |
| TIM1, TIM8 (advanced) | Yes | Full | up/down/center, OC/PWM, input capture + host injection, OPM one-pulse (mock `t_honor_pass`), BDTR/MOE/break + RCR + EGR events (mock `t_gap9`), DBGMCU freeze, TRGO trigger routing (MMS reset/update → ITR slaves), UIF/CC IRQs | encoder counting live via `tim_encoder_step` (SMS/polarity/wrap — mock `t_tim_enc`) |
| TIM2–TIM5 (general-purpose) | Yes | Full | same model (32-bit TIM2/5) + TRGO routing | encoder live (mock `t_tim_enc`); else same gaps minus trigger routing |
| TIM6, TIM7 (basic) | Yes | Full | time-base + UIF IRQ, DBGMCU freeze, TRGO routing | — |
| TIM9–TIM14 | Yes | Full | time-base + capture/compare + IRQs, DBGMCU freeze, TRGO route targets | — |
| ADC1, ADC2, ADC3 | Yes | Full | SWSTART conversion, SMPR timing, EOC/OVR/AWD IRQs (overrun latches OVR, DR read clears the pair — mock `t_honor_pass`), ADC_Common CSR/CDR mirror, EOC-triggered DMA staging (`adc_take_dma`), injected group + ALIGN/CONT + JAWDEN gate (mock `t_gap9`), temp/Vref/Vbat canned | LCG samples (deterministic); dual-simultaneous latch via CDR + `adc_dual_latched` probe (mock `t_adc_dual`) |
| DAC | Yes | Full | triggers, LFSR noise + triangle waveforms, DOR readback, sink-sample probe `sink_sample` (mock `t_dac_sink`) | DOR readback IS the sink value (no analog pin layer) |
| DCMI | Yes | Full | JS-fed frames, 4-deep FIFO, VSYNC/LINE/FRAME/ERR/OVR + IRQ78, MIS masked status, CROP window, JPEG word-pack mode (+ESS), pin-sync harness gating (VSYNC-arm `dcmi_set_sync`, HSYNC blanking hold, PCLK divider — mock `t_dcmi`) | sensor pixel values always come from the JS feed (no analog sensor) |
| FSMC | Yes | Full | 4 banks, BCR/BTR/BWTR + NAND PCR/SR/PMEM/PATT/ECCR with real ECC engine (order-sensitive 24-bit parity, ECCEN-rise reset), JS bank taps (address + value), wait-state timing live (DATAST+ADDSET stamp `busy_until`, SR BUSY bit 5 — mock `t_fsmc`), NAND backing array via `fsmc_bind_nand` (program 1→0, erase restores, mock `t_fsmc`) | vendor Hamming matrix proprietary (codes differ bit-for-bit — contract, not bits); unwired+unbound banks read 0 |
| ETH MAC/MMC/PTP/DMA + PHY | Yes | Full | MAC/MMC/PTP/DMA blocks, TX checksum offload, RX checksum status, accept filtering (perfect + CRC hash), VLAN gate/invert, PTP + PPS, WOL magic + wakeup-filter CRC, wire pacing, deferral/collision reports, DP83848-style PHY peer (mock `t_eth*` pins) | `eth_*_f756` presets here |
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
| DBGMCU | Yes | Full | IDCODE 0x10016449 (DEV_ID 0x449, shared with F746 — ST-LINK chipid table class) via `init_svd_chip`; APBx freeze honored; `dbgmcu_set_halt`, no catch-up burst | no debugger attached, so halt is a test/driver state |
| DMA2D | Yes | Full | R2M/M2M/PFC/blend with the real over-operator; IRQ completion (dma2d_test GE-flip proof on F429; family bin unbuilt here — F746-class scope) | — |
| LTDC | Yes | Full | layer0/1 scanout, CLUT (mock `t_ltdc*`), IRQ78-class flags; proven on F429/F469 maps | — |
| SAI1, SAI2 | Yes | Partial | SAI1 claimed via the SVD (`SAI1`); I2S2/3 ext sections share the SPI2/3 blocks | SAI2 silicon present but unmodelled (benign-0); proven via i2s_sai_test on F429/F469 maps |
| GPIOK | Yes | Full | PK3 toggle + ODR readback (`gpio_k_test_f469`) | — |
| GPIOJ | Yes | Full | MODER/ODR/IDR/BSRR/AFR, EXTI edge path (shared GPIO model) | — |
| QUADSPI | Yes | Full | indirect read/write + mmap window, TC/BUSY flags (mock `t_qspi*`); proven on F469 maps | — |
| SPI5, SPI6 | Yes | Full | master 8/16-bit + taps/flash slaves (mock `t_spi*`) | — |
| UART7, UART8 | Yes | Full | same USART model as UART4/5 | — |
| DSI | No | Absent | — | no such silicon on F756 (F767/F769 only) |
| MDIOS | No | Absent | — | no such silicon on F756 |
