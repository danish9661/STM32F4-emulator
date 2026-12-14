---
title: Board STM32F417IG
---

# STM32F417IG — support notes

Generic F417IG (1M flash, 128K SRAM + 64K CCM, 168 MHz). F407
silicon plus GPIOI/J/K — and nothing else new: no LTDC, no DMA2D,
no SAI, no QUADSPI on this chip (those live on F429/F446/F412).

## Silicon peripherals

GPIOA–K · TIM1–14 · USART1–3,6 + UART4/5 · SPI1–3 · I2C1–3 · SDIO ·
USB OTG FS + HS · CAN1/2 · DAC · ADC1–3 · DCMI · FSMC · Ethernet MAC ·
RNG · CRYP/HASH · RTC · CRC · IWDG/WWDG · EXTI · FLASH · PWR · SYSCFG ·
DBGMCU · NVIC/SysTick/SCB/MPU/FPU — all modeled (identical shared
models to [STM32F407](stm32f407.md); the matrix below is the F407
matrix with the GPIOI/J/K rows flipped to present).

**Absent in silicon**: DMA2D, LTDC, SAI, QUADSPI, SPI4/5/6,
UART7/8.

## Board wiring (emulator rig)

- Generic F417IG — no canonical board LED (generic variant;
  `LED_BUILTIN` undefined in the Arduino variant, harness skips the
  toggle assert), `Serial` = **USART1**

## Demos on this chip (1 preset)

`arduino_generic_f417ig` — the Arduino sketch (banner + LED ticks +
SysTick `delay()`), built for `GenF4:pnum=GENERIC_F417IGTX`.

## Verification

- `node site/test_arduino_boards.mjs` — Generic F417IG build PASS
  (banner, tick 0/2, `Arduino done`, no fault; LED toggle skipped —
  no `LED_BUILTIN` in the generic variant)
- Shared-model pins: `node site/test_periph_mock_consumer.mjs`
  (chip-agnostic model pins)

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
| GPIOA–K | Yes | Full | MODER/ODR/IDR/BSRR/AFR, EXTI edge path, LCKR key-sequence + config freeze (mock `t_honor_pass`), ETH pin mirrors | — |
| EXTI | Yes | Full | IMR/RTSR/FTSR/PR, lines → IRQ 6–10/23/40 | — |
| SYSCFG | Yes | Full | MEMRMP/PMC/EXTICR/CMPCR storage; PMC RMII/MII select honored by ETH pin mirrors; EXTICR drives the EXTI line→port map; CMPCR COMP-ready handshake | reserved-bit behavior only (masks documented) |
| PWR | Yes | Full | CR/CSR storage, WUF/SBF on wake (STOP/STANDBY via emulator sleep path), PVD live (PVDO vs PVDE), VOS settle window, F429 overdrive/under-drive handshake (ODEN→ODRDY/ODSWRDY/UDRDY), STOP regulator state live (LPDS/FPDS hold VOSRDY 0 until wake+settle — mock `t_pwr`) | analog rail pinned healthy (PVDO=0 whenever PVDE set) |
| RCC | Yes | Full | HSE/PLL ready delays, real SYS/AHB/APB freq math, CSR reset-cause bits | fail-inject via `rcc_inject_failure` with HSI fallback (mock `t_rcc`); sources lock by default |
| FLASH | Yes | Full | unlock sequence, program + sector erase via the driver | WRP/RDP option bits stored; error flags WRPERR/PGSERR/PGAERR + OPTLOCK/OPTSTRT (mock `t_flash_err`); RDP levels L0/L1/L2 (mock `t_flash_rdp`) |
| DMA1, DMA2 | Yes | Full | 8 streams each, FIFO, double-buffer, mem-to-mem inline | peripheral side staged through the JS driver |
| USART1, USART2, USART3, USART6 | Yes | Full | async TX/RX, 64 B RX FIFO, RXNE/ORE/IDLE, TXE/TC, SBK break, RWU mute (WAKE idle/mark exits — mock `t_gap9`), IRQs (IDLEIE/PEIE/LBDIE; PE is PEIE-gated — mock `t_honor_pass`) | LIN/SC/IrDA enable bits stored + probed, async path unchanged (mock `t_usart_modes`); HW flow control + FE/PE live (mock `t_usart_flow_err`); LIN break + Smartcard NACK + IrDA pulses live (mock `t_usart_protocols`) |
| UART4, UART5 | Yes | Full | same USART model | LIN/SC/IrDA stored-only (mock `t_usart_modes`); FE/PE + CTSE live (mock `t_usart_flow_err`); LIN/SC/IrDA protocols live (mock `t_usart_protocols`) |
| SPI1, SPI2, SPI3 + I2S1–3 | Yes | Full | master 8/16-bit, CS callbacks, flash/tap slaves, WAV-backed audio + TX capture | slave-select stored + probed, master path runs (mock `t_spi_slave`); HW CRC live + OVR/MODF/FRE/BSY (mock `t_spi_crc_err`); slave gating live via harness SCK (mock `t_spi_slave_gate`) |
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
| ETH MAC/MMC/PTP/DMA + PHY | Yes | Full | PHY/MDIO, TX csum insert, RX csum status, hash + perfect filters, VLAN, PTP timebase/drift/target/snapshots, WOL magic + 4 filters, wire pacing, deferral/collision reports, real LwIP sockets | PPS pin live on PB5 IDR mirror (level = counter path, mock `t_pps`); nibble data + 25/50 MHz clocks electrical-only, level mirrors are the contract (mock `t_nibble`); ULPI rate report 480/12 in GUSBCFG + scope probes (mock `t_ulpi_rate`); addend is rate-only |
| MII/RMII pin mirrors | Pins | Full | TX_EN / CRS_DV / RXD / COL levels readable in IDR | nibble data + 25/50 MHz clocks stay electrical-only |
| USB OTG FS (device) | Yes | Full | EP0–3 control + bulk, byte-exact echo, IN+OUT STALL handshake (CTL bit 21, `usb_out_status`), IRQ67 | no isochronous/host (HPTXFSIZ=0); SOF 1 kHz + HS 8x microframes/EOPF, ULPI rate 480/12, VBUS sense, internal-DMA accounting |
| USB OTG HS (FS mode) | Yes | Full | same device core as FS at 0x40040000, IRQ 77, HS ENUMSPD on ENUMDNE, own `usb_hs_*` host API; e2e = full CDC enum + 2x echo + STALL on the HS block | ULPI rate report 480 (mock `t_ulpi_rate`); microframes + EOPF (mock `t_hs_uframe`); host mode |
| CAN1, CAN2 | Yes | Full | two-node arbitration (lowest ID wins), filters, host injection, IRQs | TEC/REC live + bus-off/EPVF/EWGF/LEC via `can_note_error` (mock `t_can_err`); CAN FD + FDCAN timing NBTP/DBTP (mock `t_canfd`/`t_fdcan_timing`) |
| RTC + backup registers | Yes | Full | BCD time, alarms A/B, wakeup exits STOP, temperature pair | WUT + timestamp + smooth cal live (mock `t_rtc_wut_ts`); tamper physics + RDP-adjacent BKPR erase (mock `t_rtc_tamper_phys`), SHIFTR shift + ALRMASSR SS gate (mock `t_gap9`); tamper-pin physics N/A |
| CRC | Yes | Full | real CRC-32 | — |
| RNG | Yes | Full | DRDY + IRQ, regen-on-tick (RNGEN-gated) | host entropy pool + SECS fallback (mock `t_entropy`); unseeded LCG deterministic by design |
| CRYP | Yes | Full | AES-128/192/256 ECB/CBC/CTR, DES/3DES, GCM, CCM via real crates | — |
| HASH | Yes | Full | SHA-1 / MD5 / SHA-256 via real crates | HMAC live (MODE/LKEY, RFC 4231 mock `t_hmac_sha1`) |
| IWDG, WWDG | Yes | Full | prescalers, window semantics, early-wakeup IRQ, expiry reboots the guest, DBGMCU freeze stops countdown | — |
| DBGMCU | Yes | Full | IDCODE 0x10016413 (DEV_ID 0x413, shared with F405/F407 per RM0090) via `init_svd_chip`; APBx freeze honored — halted+frozen TIM2-14/WWDG/IWDG neither count nor fire, I2C START/STOP sequencing holds (SMBUS bits 21-23); `dbgmcu_set_halt`, no catch-up burst | no debugger attached, so halt is a test/driver state |
| DMA2D | No | Absent | model exists — run these demos on F429 | — |
| LTDC | No | Absent | model exists — run on F429 | — |
| SAI1 | No | Absent | model exists — run on F429 | — |
| QSPI | No | Absent | model exists — run on F429 | — |
| SPI4, SPI5, SPI6 | No | Absent | shared SPI model unclaimed on this map | — |
| UART7, UART8 | No | Absent | shared USART model unclaimed on this map | — |
