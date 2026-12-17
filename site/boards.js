// Board/chip variants for the multi-board emulator. Every F4 in this list
// is a Cortex-M4F — the CPU core is shared byte-identical; a board differs
// only in SVD (register map), flash/RAM sizes, and clock. Firmware presets
// map to boards via BOARD_OF_FIRMWARE (default: stm32f407).
// Exception: stm32f746 below is a Cortex-M7 — the M4F decoder runs its
// compiler-emitted subset (no cache maintenance modelled; see the entry).
//
// OWNERSHIP: this file owns board-UI wiring (preset compat lists, LED map,
// per-board sizes for the browser boot path). The SILICON truth (SVD
// presence lists, IDCODE, clocks) lives in site/stm32f4.js CHIPS, which is
// the owner for programmatic use (STM32F4.create({chip}), CLI --chip,
// MCP chip, createSTM32F407({chip})). The size/clock/label values here
// duplicate CHIPS by design (UI bundle without the facade); if they ever
// disagree, CHIPS wins — keep both in sync when adding a chip.
//
// SVD files live in site/vendor/ next to stm32f407.svd (wasm-pack deletes
// that dir on rebuild — restore them alongside the SVD, see AGENTS.md).

export const BOARDS = {
    // STM32F401 family (BlackPill CC / Nucleo RE): superset sizes cover the
    // biggest die (RE: 512K flash, 96K RAM) — smaller-die firmware (CC blinkies)
    // runs unchanged, SP comes from its own vector table.
    stm32f401: {
        svd: 'stm32f401.svd',
        flash_size: 0x80000,
        ram_size: 0x18000,
        maxClockMHz: 84,
        label: 'STM32F401 (512K/96K)',
    },
    // BlackPill F411CE / Nucleo-F411RE (STM32F411CE/Rx: 512K flash, 128K RAM)
    stm32f411: {
        svd: 'stm32f411.svd',
        flash_size: 0x80000,
        ram_size: 0x20000,
        maxClockMHz: 100,
        label: 'STM32F411 (512K/128K)',
    },
    // F407VG/VG (Discovery, 1M flash, 192K RAM — 128K SRAM + 64K CCM,
    // mapped flat; Arduino _estack is 0x20030000 and needs the full 192K)
    stm32f407: {
        svd: 'stm32f407.svd',
        flash_size: 0x100000,
        ram_size: 0x30000,
        maxClockMHz: 168,
        label: 'STM32F407 (1M/192K)',
        // Silicon CCM @0x10000000 (64K): ChibiOS/Betaflight/iNav/NuttX
        // place stacks/heaps there (SP=0x10010000). Kept alongside the
        // flat 192K tail the Arduino linker expects (0x20020000).
        extra_ram: [{ addr: 0x10000000, size: 0x10000 }],
    },
    // F407VE/ZE black boards (512K flash, 192K RAM — same die, new package)
    stm32f407ve: {
        svd: 'stm32f407.svd',
        flash_size: 0x80000,
        ram_size: 0x30000,
        maxClockMHz: 168,
        label: 'STM32F407VE/ZE (512K/192K)',
        extra_ram: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM (see stm32f407)
    },
    // STM32F429ZI (Discovery: 2M flash, 256K RAM + 64K CCM)
    stm32f429: {
        svd: 'stm32f429.svd',
        flash_size: 0x200000,
        ram_size: 0x40000,
        maxClockMHz: 180,
        label: 'STM32F429 (2M/256K)',
        extra_ram: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM (see stm32f407)
    },
    // STM32F446RE (Nucleo-64): 512K flash / 128K SRAM, 180 MHz.
    // Sizes from Arduino core 2.12.0 boards.txt NUCLEO_F446RE
    // (upload.maximum_size=524288 / maximum_data_size=131072) +
    // _estack 0x20020000 on the built arduino_board image. SVD
    // STM32F446.svd (ST STM32_SVD tool 1.20.0, same source as the
    // Arduino core's debug.svd_file). DEV_ID 0x423 is an ASSUMPTION
    // (RM0390; unverified locally — see lib.rs init_svd_chip).
    // FMPI2C/SPDIF_RX/HDMI_CEC are unclaimed (benign-0 holes).
    stm32f446re: {
        svd: 'stm32f446.svd',
        flash_size: 0x80000,
        ram_size: 0x20000,
        maxClockMHz: 180,
        label: 'STM32F446RE (512K/128K)',
        idcode: 0x423,
    },
    // STM32F412CE (BlackPill F412CE): 512K flash / 256K SRAM, 100 MHz.
    // Sizes from boards.txt GENERIC_F412CEUX (524288/262144) +
    // _estack 0x20040000. SVD STM32F412.svd (ST tool 1.20.0).
    // DEV_ID 0x422 ASSUMPTION (RM0409; see lib.rs). No DAC/DCMI/ETH
    // silicon; I2C4 unclaimed (benign-0).
    stm32f412ce: {
        svd: 'stm32f412.svd',
        flash_size: 0x80000,
        ram_size: 0x40000,
        maxClockMHz: 100,
        label: 'STM32F412CE (512K/256K)',
        idcode: 0x422,
    },
    // STM32F417IG (generic F417IGTx): 1M flash / 128K SRAM + 64K CCM,
    // 168 MHz. Sizes from boards.txt GENERIC_F417IGTX (1048576/131072)
    // + _estack 0x20020000. SVD STM32F417.svd (ST tool 1.20.0).
    // F417 = F407 silicon + GPIOI/J/K (no LTDC/DMA2D/SAI on this SVD);
    // DEV_ID 0x413 shared with F405/F407 (RM0090).
    stm32f417ig: {
        svd: 'stm32f417.svd',
        flash_size: 0x100000,
        ram_size: 0x20000,
        maxClockMHz: 168,
        label: 'STM32F417IG (1M/128K)',
        idcode: 0x413,
        extra_ram: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM (see stm32f407)
    },
    // STM32F746ZG (Nucleo-F746ZG class; Cortex-M7 @ 216 MHz). Sizes are
    // exact: 1M flash / 320K RAM @ 0x20000000 (Arduino core 2.12.0
    // boards.txt NUCLEO_F746ZG upload.maximum_size=1048576 /
    // maximum_data_size=327680; variant ldscript LENGTH=LD_MAX_DATA_SIZE,
    // _estack = ORIGIN+LENGTH = 0x20050000). SVD STM32F746.svd v1.7
    // (88 peripherals; no JPEG/DSI — 82/88 modelled: SDMMC1 via the SDIO
    // alias; gaps SAI2/CEC/SPDIF_RX/LPTIM1/I2C4, benign-0 holes).
    // idcode 0x449 = DBGMCU IDCODE DEV_ID for STM32F74x/F75x (ST-LINK
    // chipid table + CubeProgrammer logs); synced in CHIPS (stm32f4.js)
    // and the init_svd_chip f746 arm (lib.rs). Cache ops (M7 SCB
    // DCISW/ICISW...) are unmodelled, benign for compiler-emitted code.
    stm32f746: {
        svd: 'stm32f746.svd',
        flash_size: 0x100000,
        ram_size: 0x50000,
        maxClockMHz: 216,
        label: 'STM32F746 (1M/320K)',
        idcode: 0x449,
    },
    // STM32WB55RG CM4 side (Cortex-M4F @64MHz; the M0+ radio core is a
    // later dual-core slice — M0+ strict mode exists in the core).
    // CM4 flash user region 512K of 1M total; SRAM 256K contiguous
    // 0x20000000..0x20040000 (SRAM1 192K + SRAM2A/B; _estack 0x20030000).
    // IDCODE DEV_ID 0x495 (stm32wbxx_ll_system.h). USART1/I2C/RCC models
    // carry F4 register layouts on this map — WB layout variants are a
    // follow-up slice (LED/IPCC paths are WB-correct today).
    stm32wb55: {
        svd: 'stm32wb55xx.svd',
        flash_size: 0x80000,
        ram_size: 0x40000,
        maxClockMHz: 64,
        label: 'STM32WB55RG CM4 (512K/256K)',
        idcode: 0x495,
    },
    // STM32F103CB (F1 pilot): Cortex-M3 on the shared core with the
    // M3 strict profile on (strict_cm3: VFP/TBB-TBH/DSP-mul undefined,
    // UsageFault ladder). F1 GPIO/RCC layout variants engage by SVD
    // content (CRL+CRH / CIR+AHBENR).
    stm32f103cb: {
        svd: 'stm32f103cb.svd',
        flash_size: 0x20000,
        ram_size: 0x5000,
        maxClockMHz: 72,
        label: 'STM32F103CB (128K/20K)',
        idcode: 0x410,
        strict_cm3: true,
    },
    // STM32F042F6 (CANtact): Cortex-M0 (ARMv6-M) on the shared core
    // with ARMv6-M strict mode on (strict_cm0: the 32-bit space is
    // undefined except the MRS/MSR carve-out; TB/flat decline).
    // Sizes from Arduino boards.txt NUCLEO_F042K6 / GENERIC_F042F6PX
    // (32768/6144). SVD STM32F0x2.svd (ST STM32_SVD 1.20.0, same file
    // as F072RB). DEV_ID 0x448 = the F0 bxCAN-part value (RM0091
    // table). bxCAN claims via the plain "CAN" name; RCC takes the
    // F3 seat flip; DMA1 the F1 channel flip (census pins in
    // mod.rs m0_tests). Arduino variant defines no LED_BUILTIN.
    stm32f042: {
        svd: 'stm32f0x2.svd',
        flash_size: 0x8000,
        ram_size: 0x1800,
        maxClockMHz: 48,
        label: 'STM32F042F6 CANtact (32K/6K)',
        idcode: 0x448,
        strict_cm0: true,
    },
    // STM32F072RB (Nucleo-64): Cortex-M0, 128K flash / 16K SRAM,
    // 48 MHz. Sizes from boards.txt NUCLEO_F072RB (131072/16384).
    // Same F0x2 SVD + bxCAN claim as F042; USB FS device block
    // claims via the ST "USB" name (UsbWb packet-RAM model).
    stm32f072: {
        svd: 'stm32f0x2.svd',
        flash_size: 0x20000,
        ram_size: 0x4000,
        maxClockMHz: 48,
        label: 'STM32F072RB (128K/16K)',
        idcode: 0x448,
        strict_cm0: true,
    },
    // STM32G071RB (Nucleo-64): Cortex-M0+, 128K flash / 36K SRAM
    // silicon (DS12232) — boards.txt NUCLEO_G071RB caps data at
    // 32768 and the Arduino _estack follows that macro, so the
    // record carries 32K (the built image's authority per §28;
    // a bare-metal 36K image needs ram_size override). 64 MHz.
    // SVD STM32G071.svd (ST 1.20.0): GPIO @0x50000000, DBG @0x40015800,
    // RCC takes the G0 flip (RCC_CRRCR discriminator), DMA1/2 the
    // F1 channel flip (DMA_CCR1 names), LPUART claims by plain name.
    // DEV_ID 0x460 ASSUMPTION (see lib.rs init_svd_chip).
    stm32g071: {
        svd: 'stm32g071.svd',
        flash_size: 0x20000,
        ram_size: 0x8000,
        maxClockMHz: 64,
        label: 'STM32G071RB (128K/32K)',
        idcode: 0x460,
        strict_cm0: true,
    },
    // STM32WB09KE (Nucleo-64): Cortex-M0+ BLE part, 512K flash /
    // 64K SRAM @64 MHz. Sizes from boards.txt NUCLEO_WB09KE
    // (524288/65536; _estack 0x20010000 on the built ELF agree).
    // Flash app window at 0x10040000 (ROM trim window below it at
    // 0x10000000 — flash_base plumbing, model ROM window gated on
    // the same base). SVD STM32WB09.svd (ST 1.20.0): GPIO @0x48000000
    // (A/B only), PWRC @0x48500000 (wb0 flip), plain "USART" IRQ8,
    // DMA F1-channel flip, RCC WB flip via RFSWHSECR. No NUCLEO_WB05/
    // WB06 FQBN exists in core 2.12.0 boards.txt — WB09KE is the
    // Nucleo WB0 board. DEV_ID = SVD DIE_ID reset 0x120 (all four
    // WB0 SVDs; PRODUCT=1/VERSION=2/REV=0, sourced, no numeric
    // DEV_ID in any local header — see system_ctrl.rs).
    stm32wb09ke: {
        svd: 'stm32wb09.svd',
        flash_size: 0x80000,
        ram_size: 0x10000,
        maxClockMHz: 64,
        label: 'STM32WB09KE Nucleo (512K/64K)',
        idcode: 0x120,
        strict_cm0: true,
        flash_base: 0x10040000,
    },
    // STM32WB05KZVx (generic module): Cortex-M0+, 192K flash / 24K
    // SRAM. Sizes from boards.txt GenWB0 GENERIC_WB05KZVX
    // (196608/24576; _estack 0x20006000 on the built ELF agrees).
    // Same WB0 map family as WB09 (TIM2/16/17, SPI3 only, RNG
    // spelling); generic variant defines no LED_BUILTIN.
    stm32wb05kz: {
        svd: 'stm32wb05.svd',
        flash_size: 0x30000,
        ram_size: 0x6000,
        maxClockMHz: 64,
        label: 'STM32WB05KZ (192K/24K)',
        idcode: 0x120,
        strict_cm0: true,
        flash_base: 0x10040000,
    },
    // STM32F030R8 (Nucleo-64): Cortex-M0, 64K flash / 8K SRAM,
    // 48 MHz. Sizes from boards.txt NUCLEO_F030R8 (65536/8192).
    // SVD STM32F0x0.svd (no CAN/DAC/CEC silicon on F030). The
    // generic F030F4P boards (16K/4K) share this SVD + record
    // shape with smaller sizes when built bare-metal.
    stm32f030: {
        svd: 'stm32f0x0.svd',
        flash_size: 0x10000,
        ram_size: 0x2000,
        maxClockMHz: 48,
        label: 'STM32F030R8 (64K/8K)',
        idcode: 0x440,
        strict_cm0: true,
    },
    // STM32G474RE (Nucleo-64): G4 bases (GPIO @0x48000000), wb_layout
    // USART/RCC seats engage by SVD content. from_svd-only map.
    stm32g474re: {
        svd: 'stm32g474.svd',
        flash_size: 0x80000,
        ram_size: 0x20000,
        maxClockMHz: 170,
        label: 'STM32G474RE (512K/128K)',
        idcode: 0x466,
    },
    // STM32H743ZI (Nucleo-144): Cortex-M7 @480 MHz. Main RAM = DTCMRAM
    // (128K @0x20000000); AXI SRAM (512K @0x24000000, ST _estack home)
    // rides extra_ram. DP-FPU on (fp_dp). Caches opt-in (?caches=1).
    stm32h743zi: {
        svd: 'stm32h743.svd',
        flash_size: 0x200000,
        ram_size: 0x20000,
        maxClockMHz: 480,
        label: 'STM32H743ZI (2M/512K AXI)',
        idcode: 0x450,
        extra_ram: [{ addr: 0x24000000, size: 0x80000 }],
        fp_dp: true,
    },
    // STM32H745ZI (dual-core CM7+CM4): same record as H743ZI plus CM4
    // bank-2 image handled via core2Firmware opts. Console preset
    // h745_dual_test boots firmware/h745_cm7 (bank1 @0x08000000) as
    // CPU1 and the h745_cm4 bundle entry (bank2 @0x08100000) as CPU2
    // (core2Kind 'm4f'); marker "H745 HANDSHAKE OK" (HSEM mailbox
    // round-trip). SRAM1+SRAM2 @0x20020000 (256K contiguous) ride
    // extra_ram: the CM4 image's stack (0x20030000) lives there —
    // without it CPU2 loud-halts at its first `bl main` push.
    stm32h745zi: {
        svd: 'stm32h745.svd',
        flash_size: 0x200000,
        ram_size: 0x20000,
        maxClockMHz: 480,
        label: 'STM32H745ZI (2M/Dual M7+M4)',
        idcode: 0x450,
        extra_ram: [{ addr: 0x20020000, size: 0x40000 }, { addr: 0x24000000, size: 0x80000 }],
        fp_dp: true,
    },
    // STM32F207VE: Cortex-M3 @120 MHz, F4-identical peripheral seats
    // (no layout flips fire). DEV_ID 0x411 is datasheet-sourced.
    stm32f207: {
        svd: 'stm32f207.svd',
        flash_size: 0x80000,
        ram_size: 0x20000,
        maxClockMHz: 120,
        label: 'STM32F207VE (512K/128K)',
        idcode: 0x411,
    },
    // Cortex-M33 (ARMv8-M + TrustZone, S5a): v8m:true + tz:true wire
    // the S0–S4 core tiers (PMSAv8, SAU/IDAU attribution, banking,
    // SecureFault, SG/BXNS). SVDs are ST STM32_SVD 1.20.0 (Arduino
    // core 2.12.0 cache). Sizes from boards.txt NUCLEO_* entries
    // (U575ZI-Q 2097152/786432, H563ZI 2097152/655360, L552ZE-Q
    // 524288/196608); U585/H573/L562 share their sibling's sizes
    // (same variant dirs — U575Z_U585ZI, L552Z_L562ZE). DEV_IDs are
    // ASSUMPTION (see lib.rs init_svd_chip). SEC_* SVD aliases stay
    // unclaimed benign-0 holes; GTZC blocks claim as gtzc.rs storage.
    stm32u575zi: {
        svd: 'stm32u575.svd',
        flash_size: 0x200000,
        ram_size: 0xC0000,
        maxClockMHz: 160,
        label: 'STM32U575ZI (2M/768K, CM33 TZ)',
        idcode: 0x483,
        v8m: true, tz: true, tzen: false, // direct-NS demo lane (no secure boot): MPCBB reset clear; TF-M lane passes tzen:true explicitly
    },
    stm32u585ai: {
        svd: 'stm32u585.svd',
        flash_size: 0x200000,
        ram_size: 0xC0000,
        maxClockMHz: 160,
        label: 'STM32U585AI (2M/768K, CM33 TZ)',
        idcode: 0x483,
        v8m: true, tz: true, tzen: false, // direct-NS demo lane (no secure boot): MPCBB reset clear; TF-M lane passes tzen:true explicitly
    },
    stm32h563zi: {
        svd: 'stm32h563.svd',
        flash_size: 0x200000,
        ram_size: 0xA0000,
        maxClockMHz: 250,
        label: 'STM32H563ZI (2M/640K, CM33 TZ)',
        idcode: 0x485,
        v8m: true, tz: true, tzen: false, // direct-NS demo lane (no secure boot): MPCBB reset clear; TF-M lane passes tzen:true explicitly
    },
    stm32h573: {
        svd: 'stm32h573.svd',
        flash_size: 0x200000,
        ram_size: 0xA0000,
        maxClockMHz: 250,
        label: 'STM32H573 (2M/640K, CM33 TZ)',
        idcode: 0x485,
        v8m: true, tz: true, tzen: false, // direct-NS demo lane (no secure boot): MPCBB reset clear; TF-M lane passes tzen:true explicitly
    },
    stm32l552ze: {
        svd: 'stm32l552.svd',
        flash_size: 0x80000,
        ram_size: 0x30000,
        maxClockMHz: 110,
        label: 'STM32L552ZE (512K/192K, CM33 TZ)',
        idcode: 0x4B2,
        v8m: true, tz: true, tzen: false, // direct-NS demo lane (no secure boot): MPCBB reset clear; TF-M lane passes tzen:true explicitly
    },
    stm32l562: {
        svd: 'stm32l562.svd',
        flash_size: 0x80000,
        ram_size: 0x30000,
        maxClockMHz: 110,
        label: 'STM32L562 (512K/192K, CM33 TZ)',
        idcode: 0x4B2,
        v8m: true, tz: true, tzen: false, // direct-NS demo lane (no secure boot): MPCBB reset clear; TF-M lane passes tzen:true explicitly
    },
    // STM32L476RG (Nucleo-64): L4 seats (RCC/PWR l4_layout flips by
    // SVD content). FLASH/ADC seats are census-only known gaps.
    stm32l476: {
        svd: 'stm32l476.svd',
        flash_size: 0x100000,
        ram_size: 0x20000,
        maxClockMHz: 80,
        label: 'STM32L476RG (1M/128K)',
        idcode: 0x461,
    },
    // STM32F303RE (Nucleo-64): F3 seats (RCC f3 reseat by CFGR3
    // discriminator; ADC map census-only known gap).
    stm32f303: {
        svd: 'stm32f303.svd',
        flash_size: 0x80000,
        ram_size: 0x10000,
        maxClockMHz: 72,
        label: 'STM32F303RE (512K/64K+16K CCM)',
        idcode: 0x446,
    },
    // STM32F469II (Discovery F469I): F429 silicon + QUADSPI + DSIHOST,
    // 2M flash / 320K SRAM + 64K CCM, 180 MHz. Sizes from the Arduino
    // variant boards_entry.txt GENERIC_F469IITX (2097152/327680) +
    // ST ldscript STM32F469IITX_FLASH.ld (RAM 320K, CCMRAM 64K,
    // _estack 0x20050000). SVD STM32F469.svd (ST STM32_SVD 1.20.0).
    // DEV_ID 0x434 sourced (stm32f4xx_ll_system.h device-ID note).
    stm32f469i: {
        svd: 'stm32f469.svd',
        flash_size: 0x200000,
        ram_size: 0x50000,
        maxClockMHz: 180,
        label: 'STM32F469I (2M/320K+64K CCM)',
        idcode: 0x434,
        extra_ram: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM (see stm32f407)
    },
    // STM32F769II (Discovery F769I): Cortex-M7 @216 MHz, 2M flash /
    // 384K RAM, LTDC + QUADSPI + JPEG. Sizes from the Arduino variant
    // boards_entry.txt GENERIC_F769IITX (2097152/393216). SVD
    // STM32F769.svd (ST STM32_SVD 1.20.0; spells the block "LTDC"
    // where the F767 SVD says "LTCD"). DEV_ID 0x451 sourced
    // (stm32f7xx_ll_system.h: F76x/F77x). No pnum in core 2.12.0
    // boards.txt — Arduino FQBN does not exist (documented blocker);
    // the bare blinky + eth family builds are the proof.
    // M7 cache ops unmodelled, benign for compiler-emitted code.
    stm32f769i: {
        svd: 'stm32f769.svd',
        flash_size: 0x200000,
        ram_size: 0x60000,
        maxClockMHz: 216,
        label: 'STM32F769I (2M/384K)',
        idcode: 0x451,
    },
    // STM32H742II (generic): CM7 @480 MHz. SVD STM32H742.svd is
    // peripheral-for-peripheral identical to H743 (122 entries,
    // JPEG included — census pin h742_map_matches_h743_slots);
    // the II die is 2M flash like H743ZI. Main RAM DTCMRAM 128K,
    // AXI SRAM 512K @0x24000000 via extra_ram (_estack 0x24080000
    // nm-verified on the GENERIC_H742IITX Arduino build).
    // DEV_ID 0x450 sourced (STM32H7_DEV_ID, stm32h742xx.h).
    stm32h742ii: {
        svd: 'stm32h742.svd',
        flash_size: 0x200000,
        ram_size: 0x20000,
        maxClockMHz: 480,
        label: 'STM32H742II (2M/512K AXI)',
        idcode: 0x450,
        extra_ram: [{ addr: 0x24000000, size: 0x80000 }],
        fp_dp: true,
    },
    // STM32H750VB (WeAct Mini): CM7 @480 MHz with only 128K internal
    // flash (boards.txt WeActMiniH750VBTX 131072; the 27.5K Arduino
    // sketch fits) + 512K AXI SRAM (_estack 0x24080000 nm-verified).
    // Real apps boot from external QSPI — the QUADSPI mmap window
    // models that image. SVD STM32H750.svd merges Ethernet into one
    // "ETH" block (claimed as Mac + DMA fallback — census pin
    // h750_eth_merged_block_claims_mac_and_dma) and adds CRYP/HASH
    // silicon H743 lacks. DEV_ID 0x450 sourced (stm32h750xx.h).
    stm32h750vb: {
        svd: 'stm32h750.svd',
        flash_size: 0x20000,
        ram_size: 0x20000,
        maxClockMHz: 480,
        label: 'STM32H750VB (128K/512K AXI)',
        idcode: 0x450,
        extra_ram: [{ addr: 0x24000000, size: 0x80000 }],
        fp_dp: true,
    },
    // STM32G491RE (Nucleo-64 G491RE): G474-reduced die (no FMC/
    // HRTIM/QUADSPI/I2C4/TIM5/ADC4-5/FDCAN2-3), 512K flash, 112K
    // usable SRAM (boards.txt GENERIC_G491RETX maximum_data_size
    // 114688; _estack 0x2001c000 nm-verified on the Arduino build),
    // 170 MHz. G4 seats engage by SVD content (wb_layout RCC/USART).
    // DEV_ID 0x479 ASSUMPTION (see lib.rs init_svd_chip).
    stm32g491re: {
        svd: 'stm32g491.svd',
        flash_size: 0x80000,
        ram_size: 0x1c000,
        maxClockMHz: 170,
        label: 'STM32G491RE (512K/112K)',
        idcode: 0x479,
    },
    // STM32F767ZI (Nucleo-144): Cortex-M7 @216 MHz, F746-class + ETH.
    // Sizes from boards.txt NUCLEO_F767ZI (2097152/524288) + _estack
    // 0x20080000 on the built arduino_board image. SVD STM32F767.svd
    // (ST tool 1.20.0; "LTCD"/"Flash" spellings claimed by the model).
    // DEV_ID 0x451 sourced (stm32f7xx_ll_system.h: F76x/F77x).
    // DSI/MDIOS unclaimed (benign-0); DFSDM IRQ vectors SVD-driven.
    stm32f767zi: {
        svd: 'stm32f767.svd',
        flash_size: 0x200000,
        ram_size: 0x80000,
        maxClockMHz: 216,
        label: 'STM32F767ZI (2M/512K)',
        idcode: 0x451,
    },
    // STM32F765II (PX4 FMU-v5 target): Cortex-M7 @216 MHz, F767
    // sibling minus JPEG/DSI silicon. Sizes: II die = 2M flash
    // (boards.txt GENERIC_F765IITX upload.maximum_size=2097152;
    // PX4 image_maxsize 0x1F8000 linked @0x08008000). RAM silicon
    // 512K flat: CMSIS stm32f765xx.h RAMDTCM 128K @0x20000000 +
    // SRAM1 368K @0x20020000 + SRAM2 16K @0x2007C000; the Arduino
    // generic build caps _estack at 384K (maximum_data_size
    // 393216) — inside this record (superset, F401 precedent).
    // SVD STM32F765.svd (ST tool 1.9, 92 peripherals; spellings
    // FLASH/LTDC/DBG/SPDIF_RX claimed — census pin
    // f765_map_claims_flash_ltdc_dbg_sdmmc). DEV_ID 0x451 sourced
    // (stm32f7xx_ll_system.h STM32F76xxx note). Arduino proof:
    // GENERIC_F765IITX (GenF7 pnum in core 2.12.0 boards.txt;
    // Serial = UART4, no LED_BUILTIN).
    stm32f765ii: {
        svd: 'stm32f765.svd',
        flash_size: 0x200000,
        ram_size: 0x80000,
        maxClockMHz: 216,
        label: 'STM32F765II (2M/512K)',
        idcode: 0x451,
    },
    // STM32F413ZH (Nucleo-144 / SPIKE Prime): Cortex-M4F @100 MHz.
    // Sizes from boards.txt NUCLEO_F413ZH (1572864/327680) + _estack
    // 0x20050000. SVD STM32F413.svd (ST tool 1.20.0). DEV_ID 0x463
    // sourced (stm32f4xx_ll_system.h note). No ETH/LTDC/DCMI silicon;
    // DFSDM1+DFSDM2 claimed (SVD-driven vectors); FMPI2C/LPTIM
    // unclaimed (benign-0).
    stm32f413zh: {
        svd: 'stm32f413.svd',
        flash_size: 0x180000,
        ram_size: 0x50000,
        maxClockMHz: 100,
        label: 'STM32F413ZH (1.5M/320K)',
        idcode: 0x463,
    },
    // STM32L432KC (Nucleo-32): Cortex-M4F @80 MHz. Sizes from
    // boards.txt NUCLEO_L432KC (262144/65536) + _estack 0x20010000.
    // SVD STM32L432.svd (ST tool 1.20.0; "SDMMC"/"DFSDM" generic
    // spellings claimed, USB_FS derived from USB_SRAM). DEV_ID 0x435
    // ASSUMPTION (RM0394 L43x/L44x, OpenOCD DEVID table; see lib.rs).
    stm32l432kc: {
        svd: 'stm32l432.svd',
        flash_size: 0x40000,
        ram_size: 0x10000,
        maxClockMHz: 80,
        label: 'STM32L432KC (256K/64K)',
        idcode: 0x435,
    },
    // STM32G431KB (Nucleo-32): Cortex-M4F @170 MHz. Sizes from
    // boards.txt NUCLEO_G431KB (131072/32768) + _estack 0x20008000.
    // SVD STM32G431.svd (ST tool 1.20.0). DEV_ID 0x468 ASSUMPTION
    // (RM0440 G43x/G44x, OpenOCD + ST Community readback; see lib.rs).
    // FDCAN/CORDIC/FMAC/UCPD1 unclaimed (benign-0, G474 precedent);
    // no HRTIM/QUADSPI silicon.
    stm32g431kb: {
        svd: 'stm32g431.svd',
        flash_size: 0x20000,
        ram_size: 0x8000,
        maxClockMHz: 170,
        label: 'STM32G431KB (128K/32K)',
        idcode: 0x468,
    },
    // STM32F405RG (Betaflight ecosystem; Generic F405RG Arduino):
    // F407 platform minus LTDC/SAI/UART7-8. Sizes from boards.txt
    // GENERIC_F405RGTX (1048576/131072) + _estack 0x20020000. SVD
    // STM32F405.svd (ST tool 1.20.0) — omits SPI4/5/6 entries
    // (silicon has them; benign-0 holes here). DEV_ID 0x413 shared
    // with F407/F417 (RM0090, sourced — see lib.rs).
    stm32f405rg: {
        svd: 'stm32f405.svd',
        flash_size: 0x100000,
        ram_size: 0x20000,
        maxClockMHz: 168,
        label: 'STM32F405RG (1M/128K)',
        idcode: 0x413,
        extra_ram: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM (see stm32f407)
    },
    // STM32F405VG (Betaflight ecosystem, LQFP100 package sibling of
    // F405RG): same stm32f405.svd file and sizes (variant
    // boards_entry.txt GENERIC_F405VGTX 1048576/131072; _estack
    // 0x20020000 on the sibling RGTX Arduino build). No
    // GENERIC_F405VGTX FQBN exists in core 2.12.0 boards.txt
    // (verified: invalid-value error) — Arduino proof runs the
    // sibling GENERIC_F405RGTX bin on this identical map.
    // DEV_ID 0x413 shared (RM0090; f405 arm in lib.rs).
    stm32f405vg: {
        svd: 'stm32f405.svd',
        flash_size: 0x100000,
        ram_size: 0x20000,
        maxClockMHz: 168,
        label: 'STM32F405VG (1M/128K)',
        idcode: 0x413,
        extra_ram: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM (see stm32f407)
    },
    // STM32F415OG (generic, F405/F417-class): census-identical SVD
    // to F405/F417 (76 peripherals, same names+bases; no LTDC/SAI/
    // QUADSPI). Sizes from variant boards_entry.txt
    // GENERIC_F415OGYX (1048576/131072) + _estack 0x20020000 on the
    // sibling GENERIC_F415RGTX Arduino build (the OGYX FQBN itself
    // is absent from core 2.12.0 boards.txt — verified).
    // DEV_ID 0x413 shared (RM0090; dbgmcu.rs F405/F415/F407/F417 note).
    stm32f415og: {
        svd: 'stm32f415.svd',
        flash_size: 0x100000,
        ram_size: 0x20000,
        maxClockMHz: 168,
        label: 'STM32F415OG (1M/128K)',
        idcode: 0x413,
        extra_ram: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM (see stm32f407)
    },
    // STM32F756ZG (Nucleo-144): Cortex-M7 @216 MHz. SVD census-
    // identical to F746 (88 peripherals, same names+bases — no
    // JPEG/DSI; the round-5 brief's JPEG claim corrected by census).
    // Sizes from boards.txt NUCLEO_F756ZG (1048576/327680) +
    // _estack 0x20050000 on the built Arduino image. DEV_ID 0x449
    // shared with F746 (ST-LINK chipid table class; lib.rs arm).
    // LED PB0, Serial = USART3 (variant_NUCLEO_F7x6ZG.h).
    stm32f756zg: {
        svd: 'stm32f756.svd',
        flash_size: 0x100000,
        ram_size: 0x50000,
        maxClockMHz: 216,
        label: 'STM32F756ZG (1M/320K)',
        idcode: 0x449,
    },
    // STM32N657X0 (Nucleo-144 N657X0 class): Cortex-M55 @800 MHz
    // (ARMv8.1-M + Helium + TrustZone; v8m+tz tiers on). SVD
    // STM32N657.svd — official ST file (Keil.STM32N6xx_DFP 1.2.2,
    // Open-CMSIS-Pack mirror; NOT in the Arduino-core 2.12.0
    // STM32_SVD 1.20.0 cache, which predates the N6 family, and no
    // GenN6/NUCLEO_N657X0 pnum exists in core 2.12.0 boards.txt —
    // bare proof only). Census pin n657_map_claims_svd_seats.
    // App flash is external XSPI, memory-mapped @0x70000000
    // (flash_base plumbing; 2M window — board XSPI parts vary).
    // Main RAM (AXISRAM/FLEXRAM) sits @0x34000000 (2M per the
    // Zephyr stm32n657X0.dtsi chainloaded window) via extra_ram;
    // ram_size is the model's 0x20000000 region floor, unused by
    // N6 images. DEV_ID 0x486 sourced from the SVD's own
    // DBGMCU_IDCODE.DEV_ID enum (B_0x486); DBGMCU seat @0x44001000.
    // NOT the OpenMV AE3 chip: AE3 is Alif Ensemble (AE302F80F55D5AE)
    // — its MHU/UTIMER seats are Alif silicon, gated OFF this map
    // by SVD content (the SVD describes no MHU/UTIMER).
    stm32n657x0: {
        svd: 'stm32n657.svd',
        flash_size: 0x200000,
        ram_size: 0x20000,
        maxClockMHz: 800,
        label: 'STM32N657X0 (2M XSPI/2M AXISRAM, CM55)',
        idcode: 0x486,
        v8m: true, tz: true,
        flash_base: 0x70000000,
        extra_ram: [{ addr: 0x34000000, size: 0x200000 }],
    },
    // STM32L052 (generic L052C8Tx class): Cortex-M0+ @32 MHz, 64K
    // flash / 8K SRAM. Sizes from Arduino core 2.12.0 boards.txt
    // GenL0 GENERIC_L052C8TX (65536/8192). SVD STM32L052.svd (ST
    // STM32_SVD 1.20.0, ~/.arduino15/.../svd/STM32L0xx/; sha256
    // a0d3e9df… — census in .pw-scratch/finalboards2/). L0 RCC own
    // layout (CR/ICSCR/CRRCR/CFGR@0x0C seats — l0_layout flip).
    // DEV_ID 0x417 (ST community RM0376 table: L052/L053 Cat-3;
    // stlink chipid.h STLINK_CHIPID_STM32_L0=0x417).
    stm32l052: {
        svd: 'stm32l052.svd',
        flash_size: 0x10000,
        ram_size: 0x2000,
        maxClockMHz: 32,
        label: 'STM32L052 (64K/8K)',
        idcode: 0x417,
        strict_cm0: true,
    },
    // STM32U031 (generic U031C8Tx class): Cortex-M0+ @56 MHz, 64K
    // flash / 12K SRAM. Sizes from the variant boards_entry.txt
    // GENERIC_U031C8TX (65536/12288; no GenU0 U031 FQBN in core
    // 2.12.0 boards.txt — template only). SVD STM32U031.svd (ST
    // 1.20.0, sha256 e70495b9…). U0 is M0+ (NOT M33: no GTZC/SEC
    // blocks in the SVD census); RCC seats ride the WB offset map
    // (u0 verbatim ENR arm). DEV_ID 0x459 sourced from the SVD's
    // own DBGMCU_IDCODE.DEV_ID enum ("STM32U031xx" = B_0x459).
    stm32u031: {
        svd: 'stm32u031.svd',
        flash_size: 0x10000,
        ram_size: 0x3000,
        maxClockMHz: 56,
        label: 'STM32U031 (64K/12K)',
        idcode: 0x459,
        strict_cm0: true,
    },
    // STM32C031 (Nucleo-64 C031C6): Cortex-M0+ @48 MHz, 32K flash /
    // 12K SRAM. Sizes from boards.txt NUCLEO_C031C6 (32768/12288).
    // SVD STM32C031.svd (ST 1.20.0, sha256 1a61b003…). RCC seats are
    // the G0 map verbatim (CFGR@0x08, ENRs@0x34+, CSR1@0x5C=BDCR
    // fields, CSR2@0x60=CSR fields — g0_layout via RCC_CSR1 key).
    // DEV_ID 0x453 sourced (stm32c0xx_ll_system.h DEV_ID==0x453
    // branch documents STM32C031 packages).
    stm32c031: {
        svd: 'stm32c031.svd',
        flash_size: 0x8000,
        ram_size: 0x3000,
        maxClockMHz: 48,
        label: 'STM32C031 (32K/12K)',
        idcode: 0x453,
        strict_cm0: true,
    },
    // STM32F103C8 (Blue Pill class): clone of the stm32f103cb
    // record with 64K flash (C8 = medium-density 64K/20K die; same
    // stm32f103cb.svd superset map, DEV_ID 0x410 medium-density).
    // blinky_f103 (643 B) fits the 64K window and boots on this
    // record unchanged (scratch-proven .pw-scratch/finalboards2/).
    stm32f103c8: {
        svd: 'stm32f103cb.svd',
        flash_size: 0x10000,
        ram_size: 0x5000,
        maxClockMHz: 72,
        label: 'STM32F103C8 (64K/20K)',
        idcode: 0x410,
        strict_cm3: true,
    },
    // STM32F427ZG (generic ZGTx class): Cortex-M4F @180 MHz, 1M
    // flash / 192K SRAM + 64K CCM. Sizes from Arduino core 2.12.0
    // boards.txt GENERIC_F427ZGTX (1048576/196608). SVD
    // STM32F427.svd (ST STM32_SVD 1.20.0, ~/.arduino15/.../STM32F4xx/;
    // sha256 78e9aea8…). 83 peripherals: F407-class + SAI1/DMA2D, no
    // LTDC block. DEV_ID 0x419 sourced (stm32f4xx_ll_system.h:
    // F42xxx/F43xxx = 0x419; the SVD reset word 0x10006411 is a
    // template error — lib.rs/init_svd_chip pins 0x419). Serial =
    // USART3 PD8/PD9 on the Nucleo-F4x9 variant sharing this die
    // family (variant_NUCLEO_F4x9ZI.h); generic variant has no
    // LED_BUILTIN (BOARD_LED PA6 convention, F405 precedent).
    stm32f427zg: {
        svd: 'stm32f427.svd',
        flash_size: 0x100000,
        ram_size: 0x30000,
        maxClockMHz: 180,
        label: 'STM32F427ZG (1M/192K)',
        idcode: 0x419,
        extra_ram: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM (see stm32f407)
    },
    // STM32F439ZI (Nucleo-144): Cortex-M4F @180 MHz, 2M flash /
    // 192K SRAM + 64K CCM. Sizes from boards.txt NUCLEO_F439ZI
    // (2097152/196608). SVD STM32F439.svd (ST 1.20.0; sha256
    // e08befc3…). 84 peripherals: F427 + LTDC. DEV_ID 0x419 sourced
    // (ll_system.h F43xxx note; SVD reset templated 0x411 as above).
    // LED_GREEN = PB0, Serial = USART3 PD8/PD9
    // (variant_NUCLEO_F4x9ZI.h/.cpp PeripheralPins_NUCLEO_F4x9ZI.c).
    stm32f439zi: {
        svd: 'stm32f439.svd',
        flash_size: 0x200000,
        ram_size: 0x30000,
        maxClockMHz: 180,
        label: 'STM32F439ZI (2M/192K)',
        idcode: 0x419,
        extra_ram: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM (see stm32f407)
    },
    // STM32F410RB (Nucleo-64): Cortex-M4F @100 MHz, 128K flash /
    // 32K SRAM (minimal F4 die). Sizes from boards.txt
    // NUCLEO_F410RB (131072/32768). SVD STM32F410.svd (ST 1.20.0;
    // sha256 881d703a…). 36 peripherals: single ADC, USART1/2/6,
    // DAC, RNG @0x40080000, LPTIM1; no CAN/ETH/USB/LTDC/CRYP/HASH.
    // DEV_ID 0x458 sourced (stm32f4xx_ll_system.h F410xx note).
    // LED_BUILTIN = PA5 (variant_NUCLEO_F410RB.h); Serial = USART2
    // PA2/PA3 (Nucleo-64 VCP).
    stm32f410rb: {
        svd: 'stm32f410.svd',
        flash_size: 0x20000,
        ram_size: 0x8000,
        maxClockMHz: 100,
        label: 'STM32F410RB (128K/32K)',
        idcode: 0x458,
    },
    // STM32G030C8 (generic C8Tx class): Cortex-M0+ @64 MHz, 64K
    // flash / 8K SRAM (smallest G0 die). Sizes from boards.txt
    // GENERIC_G030C8TX (65536/8192). SVD STM32G030.svd (ST 1.20.0;
    // sha256 7cefaa6f…). 33 peripherals: bare-name RCC registers
    // (no RCC_CRRCR — G0 flip via the bare IOPENR/PLLSYSCFGR key),
    // GPIO @0x50000000 A/B/C/D/F, USART1/2, no DAC/COMP/LPTIM.
    // DEV_ID 0x456 ASSUMPTION (G0 family ID list 0x456/0x460/…; no
    // local header pins G030 specifically — same caveat class as
    // the G071 0x460 arm). Generic variant defines no LED_BUILTIN;
    // Serial = USART1 PA9/PA10 (variant_generic PeripheralPins).
    stm32g030c8: {
        svd: 'stm32g030.svd',
        flash_size: 0x10000,
        ram_size: 0x2000,
        maxClockMHz: 64,
        label: 'STM32G030C8 (64K/8K)',
        idcode: 0x456,
        strict_cm0: true,
    },
    // STM32G070RB (Nucleo-64): Cortex-M0+ @64 MHz, 128K flash /
    // 36K SRAM. Sizes from boards.txt NUCLEO_G070RB (131072/36864).
    // SVD STM32G070.svd (ST 1.20.0; sha256 cf4a4dbb…). 43
    // peripherals: G030 + DAC/COMP/LPTIM1-2/LPUART/USART3-4/HDMI_CEC/
    // TIM6/7/15. DEV_ID 0x460 ASSUMPTION (stm32g0xx_ll_system.h pins
    // G081xx = 0x460; G070 shares the family value class — no local
    // source pins G070 specifically). LED_BUILTIN = PA5, Serial =
    // USART2 PA2/PA3 (variant_NUCLEO_G070RB.h, SERIAL_PORT_HARDWARE
    // Serial2).
    stm32g070rb: {
        svd: 'stm32g070.svd',
        flash_size: 0x20000,
        ram_size: 0x9000,
        maxClockMHz: 64,
        label: 'STM32G070RB (128K/36K)',
        idcode: 0x460,
        strict_cm0: true,
    },
    // STM32L496ZG (Nucleo-144): Cortex-M4F @80 MHz, 1M flash /
    // 320K SRAM. Sizes from Arduino core 2.12.0 boards.txt
    // NUCLEO_L496ZG (1048576/327680). SVD STM32L496.svd (ST
    // STM32_SVD 1.20.0, ~/.arduino15/.../STM32L4xx/; sha256
    // 452aec74…, vendored in §298). 77 peripherals: the L476
    // census plus CAN2/DMA2D/GPIOI/HASH/I2C4 (same bases for the
    // shared blocks). DEV_ID 0x462 ASSUMPTION (next in the L4
    // sequence after L476 0x461; stm32l4xx_ll_system.h defines
    // only the DEV_ID field mask — no local source pins the L496
    // numeric; lib.rs arm carries the same caveat).
    // LED_BUILTIN = PC7 (variant_NUCLEO_L496ZG.h); the bare-metal
    // proof blinky drives PC7 over USART2 PA2/PA3 (the §298
    // Espruino L496GDiscovery console shape).
    stm32l496: {
        svd: 'stm32l496.svd',
        flash_size: 0x100000,
        ram_size: 0x50000,
        maxClockMHz: 80,
        label: 'STM32L496ZG (1M/320K)',
        idcode: 0x462,
    },
};

// Firmware preset -> board. Anything absent here runs as stm32f407
// (all existing presets predate boards.js).
export const BOARD_OF_FIRMWARE = {
    blinky_f469: 'stm32f469i',
    blinky_f769: 'stm32f769i',
    blinky_h742: 'stm32h742ii',
    blinky_h750: 'stm32h750vb',
    blinky_g491: 'stm32g491re',
    arduino_generic_h742ii: 'stm32h742ii',
    arduino_weact_h750vb: 'stm32h750vb',
    arduino_generic_g491re: 'stm32g491re',
    blinky_f401: 'stm32f401',
    blinky_f411: 'stm32f411',
    blinky_nucleo_f401: 'stm32f401',
    blinky_nucleo_f411: 'stm32f411',
    blinky_f429: 'stm32f429',
    blinky_f427: 'stm32f427zg',
    blinky_f439: 'stm32f439zi',
    blinky_f410: 'stm32f410rb',
    blinky_g030: 'stm32g030c8',
    blinky_g070: 'stm32g070rb',
    blinky_f746: 'stm32f746',
    blinky_wb55: 'stm32wb55',
    blinky_f103: 'stm32f103cb',
    blinky_f103c8: 'stm32f103c8',
    blinky_l052: 'stm32l052',
    blinky_u031: 'stm32u031',
    blinky_c031: 'stm32c031',
    fpu_test_f427: 'stm32f427zg',
    fpu_test_f439: 'stm32f439zi',
    fpu_test_f410: 'stm32f410rb',
    m33_blinky_u575zi: 'stm32u575zi',
    m33_blinky_u585ai: 'stm32u585ai',
    m33_blinky_h563zi: 'stm32h563zi',
    m33_blinky_h573: 'stm32h573',
    m33_blinky_l552ze: 'stm32l552ze',
    m33_blinky_l562: 'stm32l562',
    m33_tz_fixture: 'stm32u575zi',
    arduino_nucleo_f072rb: 'stm32f072',
    arduino_nucleo_g071rb: 'stm32g071',
    arduino_nucleo_f030r8: 'stm32f030',
    arduino_cantact_f042f6: 'stm32f042',
    arduino_nucleo_wb09ke: 'stm32wb09ke',
    arduino_generic_wb05kz: 'stm32wb05kz',
    blinky_g474: 'stm32g474re',
    blinky_h743: 'stm32h743zi',
    h745_dual_test: 'stm32h745zi',
    h745_cm4: 'stm32h745zi',
    fpdp_h743: 'stm32h743zi',
    blinky_f207: 'stm32f207',
    blinky_l476: 'stm32l476',
    blinky_l496: 'stm32l496',
    blinky_f303: 'stm32f303',
    blinky_f407ve: 'stm32f407ve',
    blinky_f407ze: 'stm32f407ve',
    arduino_nucleo_f446re: 'stm32f446re',
    arduino_bp_f412ce: 'stm32f412ce',
    arduino_generic_f417ig: 'stm32f417ig',
    arduino_nucleo_f767zi: 'stm32f767zi',
    arduino_generic_f765ii: 'stm32f765ii',
    arduino_nucleo_f413zh: 'stm32f413zh',
    arduino_nucleo_l432kc: 'stm32l432kc',
    arduino_nucleo_g431kb: 'stm32g431kb',
    arduino_generic_f405rg: 'stm32f405rg',
    // Flight Controller demo (Betaflight unified F405, USB-CDC CLI).
    betaflight_f405: 'stm32f405rg',
    arduino_generic_f405vg: 'stm32f405vg',
    arduino_generic_f415og: 'stm32f415og',
    arduino_nucleo_f756zg: 'stm32f756zg',
    eth_http_f756: 'stm32f756zg',
    eth_dhcp_f756: 'stm32f756zg',
    eth_test_f756: 'stm32f756zg',
    eth_http_f405vg: 'stm32f405vg',
    eth_dhcp_f405vg: 'stm32f405vg',
    eth_test_f405vg: 'stm32f405vg',
    eth_http_f415og: 'stm32f415og',
    eth_dhcp_f415og: 'stm32f415og',
    eth_test_f415og: 'stm32f415og',
    n657_blinky: 'stm32n657x0',
};

export function boardFor(fwName) {
    return BOARDS[BOARD_OF_FIRMWARE[fwName] || 'stm32f407'];
}

// Board LED map: the on-board LED each board drives, as [BANK, PIN] with the
// bank as a 0-based index (A=0) matching gpio_read_output(port, pin) and the
// emulator pin() API. Sourced from the board docs (docs/boards/*.md) and the
// blinky firmware sources (blinky*/main.c LED_PIN + GPIO base):
//   stm32f401 BlackPill PC13 / Nucleo PA5 (both on this map — the map lists
//     the primary board LED; Nucleo variants share the map, PA5 is an alias),
//   stm32f407 Discovery PD12, stm32f407ve Black PA6 (ZE PF10 is package-only),
//   stm32f429 Discovery PG13, stm32f746 Nucleo-F746ZG PB0 (Arduino variant
//   LED_BUILTIN = PB0; red LED PB14).
export const BOARD_LED = {
    // Discovery F469I LED1 = PG6, Discovery F769I LED1 = PJ13
    // (MicroPython board pins.csv for both Discovery boards).
    stm32f469i: { bank: 6, pin: 6, label: 'PG6' },
    stm32f769i: { bank: 9, pin: 13, label: 'PJ13' },
    // No canonical H742II/H750VB board LED sourced; PB0 follows the
    // Nucleo-144 H743ZI blinky convention (blinky_h742/h750 twins).
    stm32h742ii: { bank: 1, pin: 0, label: 'PB0' },
    stm32h750vb: { bank: 1, pin: 0, label: 'PB0' },
    // Nucleo-64 G491RE LED_GREEN = PA5 (same rig as G474RE).
    stm32g491re: { bank: 0, pin: 5, label: 'PA5' },
    stm32f401: { bank: 2, pin: 13, label: 'PC13' },
    stm32f411: { bank: 2, pin: 13, label: 'PC13' },
    stm32f407: { bank: 3, pin: 12, label: 'PD12' },
    stm32f407ve: { bank: 0, pin: 6, label: 'PA6' },
    stm32f429: { bank: 6, pin: 13, label: 'PG13' },
    stm32f746: { bank: 1, pin: 0, label: 'PB0' },
    stm32wb55: { bank: 1, pin: 5, label: 'PB5' },
    stm32f103cb: { bank: 2, pin: 13, label: 'PC13' },
    stm32f072: { bank: 0, pin: 5, label: 'PA5' },
    stm32g071: { bank: 0, pin: 5, label: 'PA5' },
    // Nucleo WB09KE LED_BLUE = PB1 (variant_NUCLEO_WB09KE.h).
    stm32wb09ke: { bank: 1, pin: 1, label: 'PB1' },
    stm32u575zi: { bank: 0, pin: 5, label: 'PA5' },
    stm32u585ai: { bank: 0, pin: 5, label: 'PA5' },
    stm32h563zi: { bank: 0, pin: 5, label: 'PA5' },
    stm32h573: { bank: 0, pin: 5, label: 'PA5' },
    stm32l552ze: { bank: 0, pin: 5, label: 'PA5' },
    stm32l562: { bank: 0, pin: 5, label: 'PA5' },
    stm32f030: { bank: 0, pin: 5, label: 'PA5' },
    // CANtact status LED (unverified against the Arduino variant,
    // which defines no LED_BUILTIN — panel highlight only).
    stm32f042: { bank: 1, pin: 1, label: 'PB1' },
    stm32g474re: { bank: 0, pin: 5, label: 'PA5' },
    stm32h743zi: { bank: 1, pin: 0, label: 'PB0' },
    stm32h745zi: { bank: 1, pin: 0, label: 'PB0' },
    stm32f207: { bank: 3, pin: 12, label: 'PD12' },
    stm32l476: { bank: 0, pin: 5, label: 'PA5' },
    stm32f303: { bank: 0, pin: 5, label: 'PA5' },
    stm32f446re: { bank: 0, pin: 5, label: 'PA5' },
    stm32f412ce: { bank: 2, pin: 13, label: 'PC13' },
    // No canonical F417IG board LED (generic variant); PA6 follows the
    // Black F407VE/ZE convention in the same Arduino variant dir.
    stm32f417ig: { bank: 0, pin: 6, label: 'PA6' },
    stm32f767zi: { bank: 1, pin: 0, label: 'PB0' },
    // No canonical F765II board LED (generic variant defines no
    // LED_BUILTIN); PB0 follows the F767 Nucleo convention.
    stm32f765ii: { bank: 1, pin: 0, label: 'PB0' },
    stm32f413zh: { bank: 1, pin: 0, label: 'PB0' },
    stm32l432kc: { bank: 1, pin: 3, label: 'PB3' },
    stm32g431kb: { bank: 1, pin: 8, label: 'PB8' },
    // No canonical F405RG board LED (generic variant); PA6 follows the
    // F417IG convention above.
    stm32f405rg: { bank: 0, pin: 6, label: 'PA6' },
    // Generic variants with no LED_BUILTIN: same PA6 convention.
    stm32f405vg: { bank: 0, pin: 6, label: 'PA6' },
    stm32f415og: { bank: 0, pin: 6, label: 'PA6' },
    // Nucleo-F756ZG LED_GREEN = PB0 (variant_NUCLEO_F7x6ZG.h).
    stm32f756zg: { bank: 1, pin: 0, label: 'PB0' },
    // Nucleo-144 N657X0 LED_GREEN = PG0 (MicroPython NUCLEO_N657X0
    // pins.csv: LED_GREEN,PG0; LED_RED PG10, LED_BLUE PG8).
    stm32n657x0: { bank: 6, pin: 0, label: 'PG0' },
    // Nucleo-class L052R8T LED_GREEN = PA5 (variant_NUCLEO_L053R8.h,
    // same L052R(6-8)T variant dir).
    stm32l052: { bank: 0, pin: 5, label: 'PA5' },
    // No canonical U031 board LED (generic variant defines no
    // LED_BUILTIN); PA5 follows the blinky shape used for proofs.
    stm32u031: { bank: 0, pin: 5, label: 'PA5' },
    // Nucleo C031C6 LED_GREEN = PA5 (variant_NUCLEO_C031C6.h).
    stm32c031: { bank: 0, pin: 5, label: 'PA5' },
    // Blue Pill C8 clone: PC13 as on stm32f103cb above.
    stm32f103c8: { bank: 2, pin: 13, label: 'PC13' },
    // Generic F427ZG has no LED_BUILTIN; PA6 follows the F405RG
    // convention (the fam blinky proof toggles PA5).
    stm32f427zg: { bank: 0, pin: 6, label: 'PA6' },
    // Nucleo-F439ZI LED_GREEN = PB0 (variant_NUCLEO_F4x9ZI.h).
    stm32f439zi: { bank: 1, pin: 0, label: 'PB0' },
    // Nucleo-F410RB LED_BUILTIN = PA5 (variant_NUCLEO_F410RB.h).
    stm32f410rb: { bank: 0, pin: 5, label: 'PA5' },
    // Generic G030C8 defines no LED_BUILTIN; PA5 follows the
    // blinky_g030 proof pin.
    stm32g030c8: { bank: 0, pin: 5, label: 'PA5' },
    // Nucleo-G070RB LED_BUILTIN = PA5 (variant_NUCLEO_G070RB.h).
    stm32g070rb: { bank: 0, pin: 5, label: 'PA5' },
    // Nucleo-L496ZG LED_BUILTIN = PC7 (variant_NUCLEO_L496ZG.h:
    // "LED_GREEN = PC7"; the blinky_l496 proof toggles PC7).
    stm32l496: { bank: 2, pin: 7, label: 'PC7' },
};

// Nucleo-64 variants on the F401/F411 maps drive Arduino D13 = PA5, not the
// BlackPill PC13 above. Firmware-name-routed alias (the preset name carries
// the board variant; the map key does not).
export const BOARD_LED_ALIASES = {
    blinky_nucleo_f401: { bank: 0, pin: 5, label: 'PA5' },
    blinky_nucleo_f411: { bank: 0, pin: 5, label: 'PA5' },
};

export function boardLed(fwName, boardKey) {
    if (fwName && BOARD_LED_ALIASES[fwName]) return BOARD_LED_ALIASES[fwName];
    return BOARD_LED[boardKey] || BOARD_LED.stm32f407;
}

// Firmware preset -> ALL compatible boards (first entry = primary, the board
// the firmware was built and verified for). Anything absent here runs on
// stm32f407 only — every pre-boards preset was built for the F407 (ETH, DAC,
// FSMC, CAN… are F407-only peripherals or F407 link scripts). The web UI
// board selector filters the preset list by this map.
export const BOARDS_OF_FIRMWARE = {
    blinky_f469: ['stm32f469i'],
    blinky_f769: ['stm32f769i'],
    blinky_h742: ['stm32h742ii'],
    blinky_h750: ['stm32h750vb'],
    blinky_g491: ['stm32g491re'],
    arduino_generic_h742ii: ['stm32h742ii'],
    arduino_weact_h750vb: ['stm32h750vb'],
    arduino_generic_g491re: ['stm32g491re'],
    blinky_f401: ['stm32f401'],
    blinky_nucleo_f401: ['stm32f401'],
    blinky_f411: ['stm32f411'],
    blinky_nucleo_f411: ['stm32f411'],
    blinky_f429: ['stm32f429'],
    blinky_f427: ['stm32f427zg'],
    blinky_f439: ['stm32f439zi'],
    blinky_f410: ['stm32f410rb'],
    blinky_g030: ['stm32g030c8'],
    blinky_g070: ['stm32g070rb'],
    blinky_f446: ['stm32f446re'],
    blinky_f412: ['stm32f412ce'],
    blinky_f417: ['stm32f417ig'],
    blinky_f413: ['stm32f413zh'],
    blinky_f405: ['stm32f405rg'],
    blinky_f746: ['stm32f746'],
    blinky_wb55: ['stm32wb55'],
    blinky_f103: ['stm32f103cb'],
    blinky_f103c8: ['stm32f103c8'],
    blinky_l052: ['stm32l052'],
    blinky_u031: ['stm32u031'],
    blinky_c031: ['stm32c031'],
    fpu_test_f427: ['stm32f427zg'],
    fpu_test_f439: ['stm32f439zi'],
    fpu_test_f410: ['stm32f410rb'],
    m33_blinky_u575zi: ['stm32u575zi'],
    m33_blinky_u585ai: ['stm32u585ai'],
    m33_blinky_h563zi: ['stm32h563zi'],
    m33_blinky_h573: ['stm32h573'],
    m33_blinky_l552ze: ['stm32l552ze'],
    m33_blinky_l562: ['stm32l562'],
    m33_tz_fixture: ['stm32u575zi'],
    n657_blinky: ['stm32n657x0'],
    blinky_g474: ['stm32g474re'],
    blinky_h743: ['stm32h743zi'],
    h745_dual_test: ['stm32h745zi'],
    h745_cm4: ['stm32h745zi'],
    fpdp_h743: ['stm32h743zi'],
    blinky_f207: ['stm32f207'],
    blinky_l476: ['stm32l476'],
    blinky_l496: ['stm32l496'],
    blinky_f303: ['stm32f303'],
    blinky_f407g: ['stm32f407'],
    blinky_f407ve: ['stm32f407ve', 'stm32f407'],
    blinky_f407ze: ['stm32f407ve', 'stm32f407'],
    arduino_bp_f401cc: ['stm32f401'],
    arduino_nucleo_f401re: ['stm32f401'],
    arduino_bp_f411ce: ['stm32f411'],
    arduino_nucleo_f411re: ['stm32f411'],
    arduino_nucleo_f446re: ['stm32f446re'],
    arduino_nucleo_f072rb: ['stm32f072'],
    arduino_nucleo_g071rb: ['stm32g071'],
    arduino_nucleo_f030r8: ['stm32f030'],
    arduino_cantact_f042f6: ['stm32f042'],
    arduino_nucleo_wb09ke: ['stm32wb09ke'],
    arduino_generic_wb05kz: ['stm32wb05kz'],
    arduino_bp_f412ce: ['stm32f412ce'],
    arduino_generic_f417ig: ['stm32f417ig'],
    arduino_nucleo_f767zi: ['stm32f767zi'],
    arduino_generic_f765ii: ['stm32f765ii'],
    arduino_nucleo_f413zh: ['stm32f413zh'],
    arduino_nucleo_l432kc: ['stm32l432kc'],
    arduino_nucleo_g431kb: ['stm32g431kb'],
    arduino_generic_f405rg: ['stm32f405rg'],
    arduino_generic_f405vg: ['stm32f405vg'],
    arduino_generic_f415og: ['stm32f415og'],
    arduino_nucleo_f756zg: ['stm32f756zg'],
    eth_http_f756: ['stm32f756zg'],
    eth_dhcp_f756: ['stm32f756zg'],
    eth_test_f756: ['stm32f756zg'],
    eth_http_f405vg: ['stm32f405vg'],
    eth_dhcp_f405vg: ['stm32f405vg'],
    eth_test_f405vg: ['stm32f405vg'],
    eth_http_f415og: ['stm32f415og'],
    eth_dhcp_f415og: ['stm32f415og'],
    eth_test_f415og: ['stm32f415og'],
    arduino_disco_f407vg: ['stm32f407'],
    arduino_black_f407ve: ['stm32f407ve', 'stm32f407'],
    arduino_black_f407ze: ['stm32f407ve', 'stm32f407'],
    arduino_disco_f429zi: ['stm32f429'],
    adc_demo_f401: ['stm32f401'],
    adc_demo_f411: ['stm32f411'],
    adc_demo_f429: ['stm32f429'],
    adc_demo_f469: ['stm32f469i'],
    adc_demo_f413: ['stm32f413zh'],
    adc_demo_f405: ['stm32f405rg'],
    adc_demo_f446: ['stm32f446re'],
    adc_demo_f412: ['stm32f412ce'],
    adc_demo_f417: ['stm32f417ig'],
    pwm_demo_f401: ['stm32f401'],
    pwm_demo_f411: ['stm32f411'],
    pwm_demo_f429: ['stm32f429'],
    pwm_demo_f469: ['stm32f469i'],
    pwm_demo_f413: ['stm32f413zh'],
    pwm_demo_f405: ['stm32f405rg'],
    pwm_demo_f446: ['stm32f446re'],
    pwm_demo_f412: ['stm32f412ce'],
    pwm_demo_f417: ['stm32f417ig'],
    oled_test_f401: ['stm32f401'],
    oled_test_f411: ['stm32f411'],
    oled_test_f429: ['stm32f429'],
    oled_test_f469: ['stm32f469i'],
    oled_test_f413: ['stm32f413zh'],
    oled_test_f405: ['stm32f405rg'],
    oled_test_f446: ['stm32f446re'],
    oled_test_f412: ['stm32f412ce'],
    oled_test_f417: ['stm32f417ig'],
    tft_test_f401: ['stm32f401'],
    tft_test_f411: ['stm32f411'],
    tft_test_f429: ['stm32f429'],
    tft_test_f469: ['stm32f469i'],
    tft_test_f413: ['stm32f413zh'],
    tft_test_f405: ['stm32f405rg'],
    tft_test_f446: ['stm32f446re'],
    tft_test_f412: ['stm32f412ce'],
    tft_test_f417: ['stm32f417ig'],
    buzzer_test_f401: ['stm32f401'],
    buzzer_test_f411: ['stm32f411'],
    buzzer_test_f429: ['stm32f429'],
    buzzer_test_f469: ['stm32f469i'],
    buzzer_test_f413: ['stm32f413zh'],
    buzzer_test_f405: ['stm32f405rg'],
    buzzer_test_f446: ['stm32f446re'],
    buzzer_test_f412: ['stm32f412ce'],
    buzzer_test_f417: ['stm32f417ig'],
    audio_play_test_f401: ['stm32f401'],
    audio_play_test_f411: ['stm32f411'],
    audio_play_test_f429: ['stm32f429'],
    audio_play_test_f469: ['stm32f469i'],
    audio_play_test_f413: ['stm32f413zh'],
    audio_play_test_f405: ['stm32f405rg'],
    audio_play_test_f446: ['stm32f446re'],
    audio_play_test_f412: ['stm32f412ce'],
    audio_play_test_f417: ['stm32f417ig'],
    watchdog_demo_f401: ['stm32f401'],
    watchdog_demo_f411: ['stm32f411'],
    watchdog_demo_f429: ['stm32f429'],
    watchdog_demo_f469: ['stm32f469i'],
    watchdog_demo_f413: ['stm32f413zh'],
    watchdog_demo_f405: ['stm32f405rg'],
    watchdog_demo_f446: ['stm32f446re'],
    watchdog_demo_f412: ['stm32f412ce'],
    watchdog_demo_f417: ['stm32f417ig'],
    wwdg_demo_f401: ['stm32f401'],
    wwdg_demo_f411: ['stm32f411'],
    wwdg_demo_f429: ['stm32f429'],
    wwdg_demo_f469: ['stm32f469i'],
    wwdg_demo_f413: ['stm32f413zh'],
    wwdg_demo_f405: ['stm32f405rg'],
    wwdg_demo_f446: ['stm32f446re'],
    wwdg_demo_f412: ['stm32f412ce'],
    wwdg_demo_f417: ['stm32f417ig'],
    wwdg_window_demo_f401: ['stm32f401'],
    wwdg_window_demo_f411: ['stm32f411'],
    wwdg_window_demo_f429: ['stm32f429'],
    wwdg_window_demo_f469: ['stm32f469i'],
    wwdg_window_demo_f413: ['stm32f413zh'],
    wwdg_window_demo_f405: ['stm32f405rg'],
    wwdg_window_demo_f446: ['stm32f446re'],
    wwdg_window_demo_f412: ['stm32f412ce'],
    wwdg_window_demo_f417: ['stm32f417ig'],
    tim_capture_demo_f401: ['stm32f401'],
    tim_capture_demo_f411: ['stm32f411'],
    tim_capture_demo_f429: ['stm32f429'],
    tim_capture_demo_f469: ['stm32f469i'],
    tim_capture_demo_f413: ['stm32f413zh'],
    tim_capture_demo_f405: ['stm32f405rg'],
    tim_capture_demo_f446: ['stm32f446re'],
    tim_capture_demo_f412: ['stm32f412ce'],
    tim_capture_demo_f417: ['stm32f417ig'],
    spi_flash_test_f401: ['stm32f401'],
    spi_flash_test_f411: ['stm32f411'],
    spi_flash_test_f429: ['stm32f429'],
    spi_flash_test_f469: ['stm32f469i'],
    spi_flash_test_f413: ['stm32f413zh'],
    spi_flash_test_f405: ['stm32f405rg'],
    spi_flash_test_f446: ['stm32f446re'],
    spi_flash_test_f412: ['stm32f412ce'],
    spi_flash_test_f417: ['stm32f417ig'],
    flash_test_f401: ['stm32f401'],
    flash_test_f411: ['stm32f411'],
    flash_test_f429: ['stm32f429'],
    flash_test_f469: ['stm32f469i'],
    flash_test_f413: ['stm32f413zh'],
    flash_test_f405: ['stm32f405rg'],
    flash_test_f446: ['stm32f446re'],
    flash_test_f412: ['stm32f412ce'],
    flash_test_f417: ['stm32f417ig'],
    exti_test_f401: ['stm32f401'],
    exti_test_f411: ['stm32f411'],
    exti_test_f429: ['stm32f429'],
    exti_test_f469: ['stm32f469i'],
    exti_test_f413: ['stm32f413zh'],
    exti_test_f405: ['stm32f405rg'],
    exti_test_f446: ['stm32f446re'],
    exti_test_f412: ['stm32f412ce'],
    exti_test_f417: ['stm32f417ig'],
    rx_crypto_test_f401: ['stm32f401'],
    rx_crypto_test_f411: ['stm32f411'],
    rx_crypto_test_f429: ['stm32f429'],
    rx_crypto_test_f469: ['stm32f469i'],
    rx_crypto_test_f413: ['stm32f413zh'],
    rx_crypto_test_f405: ['stm32f405rg'],
    rx_crypto_test_f446: ['stm32f446re'],
    rx_crypto_test_f412: ['stm32f412ce'],
    rx_crypto_test_f417: ['stm32f417ig'],
    test_firmware_f401: ['stm32f401'],
    test_firmware_f411: ['stm32f411'],
    test_firmware_f429: ['stm32f429'],
    test_firmware_f469: ['stm32f469i'],
    test_firmware_f413: ['stm32f413zh'],
    test_firmware_f405: ['stm32f405rg'],
    test_firmware_f446: ['stm32f446re'],
    test_firmware_f412: ['stm32f412ce'],
    test_firmware_f417: ['stm32f417ig'],
    spi_tft_test_f401: ['stm32f401'],
    spi_tft_test_f411: ['stm32f411'],
    spi_tft_test_f429: ['stm32f429'],
    spi_tft_test_f469: ['stm32f469i'],
    spi_tft_test_f413: ['stm32f413zh'],
    spi_tft_test_f405: ['stm32f405rg'],
    spi_tft_test_f446: ['stm32f446re'],
    spi_tft_test_f412: ['stm32f412ce'],
    spi_tft_test_f417: ['stm32f417ig'],
    deep_sleep_demo_f401: ['stm32f401'],
    deep_sleep_demo_f411: ['stm32f411'],
    deep_sleep_demo_f429: ['stm32f429'],
    deep_sleep_demo_f469: ['stm32f469i'],
    deep_sleep_demo_f413: ['stm32f413zh'],
    deep_sleep_demo_f405: ['stm32f405rg'],
    deep_sleep_demo_f446: ['stm32f446re'],
    deep_sleep_demo_f412: ['stm32f412ce'],
    deep_sleep_demo_f417: ['stm32f417ig'],
    standby_demo_f401: ['stm32f401'],
    standby_demo_f411: ['stm32f411'],
    standby_demo_f429: ['stm32f429'],
    standby_demo_f469: ['stm32f469i'],
    standby_demo_f413: ['stm32f413zh'],
    standby_demo_f405: ['stm32f405rg'],
    standby_demo_f446: ['stm32f446re'],
    standby_demo_f412: ['stm32f412ce'],
    standby_demo_f417: ['stm32f417ig'],
    rtc_test_f401: ['stm32f401'],
    rtc_test_f411: ['stm32f411'],
    rtc_test_f429: ['stm32f429'],
    rtc_test_f469: ['stm32f469i'],
    rtc_test_f413: ['stm32f413zh'],
    rtc_test_f405: ['stm32f405rg'],
    rtc_test_f446: ['stm32f446re'],
    rtc_test_f412: ['stm32f412ce'],
    rtc_test_f417: ['stm32f417ig'],
    audio_test_f401: ['stm32f401'],
    audio_test_f411: ['stm32f411'],
    audio_test_f429: ['stm32f429'],
    audio_test_f469: ['stm32f469i'],
    audio_test_f413: ['stm32f413zh'],
    audio_test_f405: ['stm32f405rg'],
    audio_test_f446: ['stm32f446re'],
    audio_test_f412: ['stm32f412ce'],
    audio_test_f417: ['stm32f417ig'],
    fpu_test_f401: ['stm32f401'],
    fpu_test_f411: ['stm32f411'],
    fpu_test_f429: ['stm32f429'],
    fpu_test_f469: ['stm32f469i'],
    fpu_test_f413: ['stm32f413zh'],
    fpu_test_f405: ['stm32f405rg'],
    fpu_test_f446: ['stm32f446re'],
    fpu_test_f412: ['stm32f412ce'],
    fpu_test_f417: ['stm32f417ig'],
    fpu_irq_test_f401: ['stm32f401'],
    fpu_irq_test_f411: ['stm32f411'],
    fpu_irq_test_f429: ['stm32f429'],
    fpu_irq_test_f469: ['stm32f469i'],
    fpu_irq_test_f413: ['stm32f413zh'],
    fpu_irq_test_f405: ['stm32f405rg'],
    fpu_irq_test_f446: ['stm32f446re'],
    fpu_irq_test_f412: ['stm32f412ce'],
    fpu_irq_test_f417: ['stm32f417ig'],
    mpu_test_f401: ['stm32f401'],
    mpu_test_f411: ['stm32f411'],
    mpu_test_f429: ['stm32f429'],
    mpu_test_f469: ['stm32f469i'],
    mpu_test_f413: ['stm32f413zh'],
    mpu_test_f405: ['stm32f405rg'],
    mpu_test_f446: ['stm32f446re'],
    mpu_test_f412: ['stm32f412ce'],
    mpu_test_f417: ['stm32f417ig'],
    freertos_test_f401: ['stm32f401'],
    freertos_test_f411: ['stm32f411'],
    freertos_test_f429: ['stm32f429'],
    freertos_test_f469: ['stm32f469i'],
    freertos_test_f413: ['stm32f413zh'],
    freertos_test_f405: ['stm32f405rg'],
    freertos_test_f446: ['stm32f446re'],
    freertos_test_f412: ['stm32f412ce'],
    freertos_test_f417: ['stm32f417ig'],
    can_demo_f429: ['stm32f429'],
    can_demo_f469: ['stm32f469i'],
    can_demo_f413: ['stm32f413zh'],
    can_demo_f405: ['stm32f405rg'],
    can_demo_f446: ['stm32f446re'],
    can_demo_f412: ['stm32f412ce'],
    can_demo_f417: ['stm32f417ig'],
    can_test_f429: ['stm32f429'],
    can_test_f469: ['stm32f469i'],
    can_test_f413: ['stm32f413zh'],
    can_test_f405: ['stm32f405rg'],
    can_test_f446: ['stm32f446re'],
    can_test_f412: ['stm32f412ce'],
    can_test_f417: ['stm32f417ig'],
    can_host_rx_f429: ['stm32f429'],
    can_host_rx_f469: ['stm32f469i'],
    can_host_rx_f413: ['stm32f413zh'],
    can_host_rx_f405: ['stm32f405rg'],
    can_host_rx_f446: ['stm32f446re'],
    can_host_rx_f412: ['stm32f412ce'],
    can_host_rx_f417: ['stm32f417ig'],
    dac_demo_f429: ['stm32f429'],
    dac_demo_f469: ['stm32f469i'],
    dac_demo_f413: ['stm32f413zh'],
    dac_demo_f405: ['stm32f405rg'],
    dac_demo_f446: ['stm32f446re'],
    dac_demo_f417: ['stm32f417ig'],
    fsmc_test_f429: ['stm32f429'],
    fsmc_test_f469: ['stm32f469i'],
    fsmc_test_f413: ['stm32f413zh'],
    fsmc_test_f405: ['stm32f405rg'],
    fsmc_test_f446: ['stm32f446re'],
    fsmc_test_f412: ['stm32f412ce'],
    fsmc_test_f417: ['stm32f417ig'],
    dcmi_test_f429: ['stm32f429'],
    dcmi_test_f469: ['stm32f469i'],
    dcmi_test_f405: ['stm32f405rg'],
    dcmi_test_f446: ['stm32f446re'],
    dcmi_test_f417: ['stm32f417ig'],
    qspi_test_f429: ['stm32f429'],
    qspi_test_f469: ['stm32f469i'],
    qspi_test_f413: ['stm32f413zh'],
    qspi_test_f405: ['stm32f405rg'],
    qspi_test_f446: ['stm32f446re'],
    qspi_test_f412: ['stm32f412ce'],
    ltdc_test_f429: ['stm32f429'],
    ltdc_test_f469: ['stm32f469i'],
    crypto_deep_test_f429: ['stm32f429'],
    crypto_deep_test_f469: ['stm32f469i'],
    crypto_deep_test_f413: ['stm32f413zh'],
    crypto_deep_test_f405: ['stm32f405rg'],
    crypto_deep_test_f417: ['stm32f417ig'],
    i2s_sai_test_f429: ['stm32f429'],
    i2s_sai_test_f469: ['stm32f469i'],
    i2s_sai_test_f413: ['stm32f413zh'],
    i2s_sai_test_f405: ['stm32f405rg'],
    usb_cdc_test_f401: ['stm32f401'],
    usb_cdc_test_f411: ['stm32f411'],
    usb_cdc_test_f429: ['stm32f429'],
    usb_cdc_test_f469: ['stm32f469i'],
    usb_cdc_test_f413: ['stm32f413zh'],
    usb_cdc_test_f405: ['stm32f405rg'],
    usb_cdc_test_f446: ['stm32f446re'],
    usb_cdc_test_f412: ['stm32f412ce'],
    usb_cdc_test_f417: ['stm32f417ig'],
    usb_hid_test_f401: ['stm32f401'],
    usb_hid_test_f411: ['stm32f411'],
    usb_hid_test_f429: ['stm32f429'],
    usb_hid_test_f446: ['stm32f446re'],
    usb_hid_test_f412: ['stm32f412ce'],
    usb_hid_test_f417: ['stm32f417ig'],
    usb_hid_test_f469: ['stm32f469i'],
    usb_hid_test_f413: ['stm32f413zh'],
    usb_hid_test_f405: ['stm32f405rg'],
    usb_msc_test_f401: ['stm32f401'],
    usb_msc_test_f411: ['stm32f411'],
    usb_msc_test_f429: ['stm32f429'],
    usb_msc_test_f446: ['stm32f446re'],
    usb_msc_test_f412: ['stm32f412ce'],
    usb_msc_test_f417: ['stm32f417ig'],
    usb_msc_test_f469: ['stm32f469i'],
    usb_msc_test_f413: ['stm32f413zh'],
    usb_msc_test_f405: ['stm32f405rg'],
    hal_test_bp_f401cc: ['stm32f401'],
    hal_test_bp_f411ce: ['stm32f411'],
    hal_test_nucleo_f401re: ['stm32f401'],
    hal_test_nucleo_f411re: ['stm32f411'],
    hal_test_disco_f407vg: ['stm32f407'],
    hal_test_disco_f429zi: ['stm32f429'],
    hal_test_black_f407ve: ['stm32f407ve'],
    hal_test_black_f407ze: ['stm32f407ve'],
    arduino_test_bp_f401cc: ['stm32f401'],
    arduino_test_bp_f411ce: ['stm32f411'],
    arduino_test_nucleo_f401re: ['stm32f401'],
    arduino_test_nucleo_f411re: ['stm32f411'],
    arduino_test_disco_f407vg: ['stm32f407'],
    arduino_test_disco_f429zi: ['stm32f429'],
    arduino_test_black_f407ve: ['stm32f407ve'],
    arduino_test_black_f407ze: ['stm32f407ve'],
    edge_test_bp_f401cc: ['stm32f401'],
    edge_test_bp_f411ce: ['stm32f411'],
    edge_test_nucleo_f401re: ['stm32f401'],
    edge_test_nucleo_f411re: ['stm32f411'],
    edge_test_disco_f407vg: ['stm32f407'],
    edge_test_disco_f429zi: ['stm32f429'],
    edge_test_black_f407ve: ['stm32f407ve'],
    edge_test_black_f407ze: ['stm32f407ve'],
    periph_test_bp_f401cc: ['stm32f401'],
    periph_test_bp_f411ce: ['stm32f411'],
    periph_test_nucleo_f401re: ['stm32f401'],
    periph_test_nucleo_f411re: ['stm32f411'],
    periph_test_disco_f407vg: ['stm32f407'],
    periph_test_disco_f429zi: ['stm32f429'],
    periph_test_black_f407ve: ['stm32f407ve'],
    periph_test_black_f407ze: ['stm32f407ve'],
    timer_test_disco_f407vg: ['stm32f407'],
    timer_test_disco_f429zi: ['stm32f429'],
    timer_test_black_f407ve: ['stm32f407ve'],
    timer_test_black_f407ze: ['stm32f407ve'],
    echo_test_disco_f407vg: ['stm32f407'],
    echo_test_disco_f429zi: ['stm32f429'],
    echo_test_black_f407ve: ['stm32f407ve'],
    echo_test_black_f407ze: ['stm32f407ve'],
    crypto_test_disco_f407vg: ['stm32f407'],
    crypto_test_disco_f429zi: ['stm32f429'],
    crypto_test_black_f407ve: ['stm32f407ve'],
    crypto_test_black_f407ze: ['stm32f407ve'],
    blink_serial_disco_f429zi: ['stm32f429'],
    adc_demo: ['stm32f407', 'stm32f407ve'],
    arduino_test: ['stm32f407', 'stm32f407ve'],
    audio_play_test: ['stm32f407', 'stm32f407ve'],
    audio_test: ['stm32f407', 'stm32f407ve'],
    blink_serial: ['stm32f407', 'stm32f407ve'],
    blinky: ['stm32f407', 'stm32f407ve'],
    buzzer_test: ['stm32f407', 'stm32f407ve'],
    can_demo: ['stm32f407', 'stm32f407ve'],
    can_host_rx: ['stm32f407', 'stm32f407ve'],
    can_test: ['stm32f407', 'stm32f407ve'],
    comprehensive_test: ['stm32f407', 'stm32f407ve'],
    crypto_deep_test: ['stm32f407', 'stm32f407ve'],
    crypto_test: ['stm32f407', 'stm32f407ve'],
    dac_demo: ['stm32f407', 'stm32f407ve'],
    dcmi_test: ['stm32f407', 'stm32f407ve'],
    deep_periph_test: ['stm32f407', 'stm32f407ve'],
    deep_sleep_demo: ['stm32f407', 'stm32f407ve'],
    standby_demo: ['stm32f407', 'stm32f407ve'],
    echo_test: ['stm32f407', 'stm32f407ve'],
    edge_test: ['stm32f407', 'stm32f407ve'],
    eth_irq_test: ['stm32f407', 'stm32f407ve'],
    exti_test: ['stm32f407', 'stm32f407ve'],
    flash_test: ['stm32f407', 'stm32f407ve'],
    fpu_irq_test: ['stm32f407', 'stm32f407ve'],
    fpu_test: ['stm32f407', 'stm32f407ve'],
    freertos_test: ['stm32f407', 'stm32f407ve'],
    fsmc_test: ['stm32f407', 'stm32f407ve'],
    hal_test: ['stm32f407', 'stm32f407ve'],
    i2s_sai_test: ['stm32f407', 'stm32f407ve'],
    ltdc_test: ['stm32f407', 'stm32f407ve'],
    mpu_test: ['stm32f407', 'stm32f407ve'],
    new_periph_test: ['stm32f407', 'stm32f407ve'],
    oled_test: ['stm32f407', 'stm32f407ve'],
    periph_test: ['stm32f407', 'stm32f407ve'],
    pwm_demo: ['stm32f407', 'stm32f407ve'],
    qspi_test: ['stm32f407', 'stm32f407ve'],
    gap10_sdio: ['stm32f407', 'stm32f407ve'],
    gap10_qspi: ['stm32f407', 'stm32f407ve'],
    gap10_ltdc: ['stm32f407', 'stm32f407ve'],
    gap10_i2c: ['stm32f407', 'stm32f407ve'],
    gap10_dma: ['stm32f407', 'stm32f407ve'],
    gap10_dac: ['stm32f407', 'stm32f407ve'],
    gap10_sdio_f401: ['stm32f401'],
    gap10_sdio_f411: ['stm32f411'],
    gap10_sdio_f429: ['stm32f429'],
    gap10_sdio_f446: ['stm32f446re'],
    gap10_sdio_f412: ['stm32f412ce'],
    gap10_sdio_f417: ['stm32f417ig'],
    gap10_sdio_f469: ['stm32f469i'],
    gap10_sdio_f413: ['stm32f413zh'],
    gap10_sdio_f405: ['stm32f405rg'],
    gap10_qspi_f401: ['stm32f401'],
    gap10_qspi_f411: ['stm32f411'],
    gap10_qspi_f429: ['stm32f429'],
    gap10_qspi_f446: ['stm32f446re'],
    gap10_qspi_f412: ['stm32f412ce'],
    gap10_qspi_f417: ['stm32f417ig'],
    gap10_qspi_f469: ['stm32f469i'],
    gap10_qspi_f413: ['stm32f413zh'],
    gap10_qspi_f405: ['stm32f405rg'],
    gap10_ltdc_f429: ['stm32f429'],
    gap10_ltdc_f469: ['stm32f469i'],
    gap10_i2c_f401: ['stm32f401'],
    gap10_i2c_f411: ['stm32f411'],
    gap10_i2c_f429: ['stm32f429'],
    gap10_i2c_f446: ['stm32f446re'],
    gap10_i2c_f412: ['stm32f412ce'],
    gap10_i2c_f417: ['stm32f417ig'],
    gap10_i2c_f469: ['stm32f469i'],
    gap10_i2c_f413: ['stm32f413zh'],
    gap10_i2c_f405: ['stm32f405rg'],
    gap10_dma_f401: ['stm32f401'],
    gap10_dma_f411: ['stm32f411'],
    gap10_dma_f429: ['stm32f429'],
    gap10_dma_f446: ['stm32f446re'],
    gap10_dma_f412: ['stm32f412ce'],
    gap10_dma_f417: ['stm32f417ig'],
    gap10_dma_f469: ['stm32f469i'],
    gap10_dma_f413: ['stm32f413zh'],
    gap10_dma_f405: ['stm32f405rg'],
    gap10_dac_f429: ['stm32f429'],
    gap10_dac_f469: ['stm32f469i'],
    gap10_dac_f446: ['stm32f446re'],
    gap10_dac_f417: ['stm32f417ig'],
    gap10_dac_f413: ['stm32f413zh'],
    gap10_dac_f405: ['stm32f405rg'],
    rtc_test: ['stm32f407', 'stm32f407ve'],
    rx_crypto_test: ['stm32f407', 'stm32f407ve'],
    rx_interrupt_test: ['stm32f407', 'stm32f407ve'],
    spi_flash_test: ['stm32f407', 'stm32f407ve'],
    spi_tft_test: ['stm32f407', 'stm32f407ve'],
    test_firmware: ['stm32f407', 'stm32f407ve'],
    tft_test: ['stm32f407', 'stm32f407ve'],
    tim_capture_demo: ['stm32f407', 'stm32f407ve'],
    timer_test: ['stm32f407', 'stm32f407ve'],
    usb_cdc_test: ['stm32f407', 'stm32f407ve'],
    usb_cdc_live: ['stm32f407', 'stm32f407ve'],
    // Flight Controller demo: Betaflight 2026.12.2 unified STM32F405 on its
    // own stm32f405rg map (1M/128K+CCM; CLI over USB-CDC, AGENTS §231 shape).
    betaflight_f405: ['stm32f405rg'],
    watchdog_demo: ['stm32f407', 'stm32f407ve'],
    wwdg_demo: ['stm32f407', 'stm32f407ve'],
    wwdg_window_demo: ['stm32f407', 'stm32f407ve'],
    rx_interrupt_test_f401: ['stm32f401'],
    rx_interrupt_test_f411: ['stm32f411'],
    rx_interrupt_test_f429: ['stm32f429'],
    rx_interrupt_test_f469: ['stm32f469i'],
    rx_interrupt_test_f413: ['stm32f413zh'],
    rx_interrupt_test_f405: ['stm32f405rg'],
    rx_interrupt_test_f446: ['stm32f446re'],
    rx_interrupt_test_f412: ['stm32f412ce'],
    rx_interrupt_test_f417: ['stm32f417ig'],
    comprehensive_test_f429: ['stm32f429'],
    comprehensive_test_f469: ['stm32f469i'],
    comprehensive_test_f413: ['stm32f413zh'],
    comprehensive_test_f405: ['stm32f405rg'],
    dma2d_test: ['stm32f429'],
    dma2d_test_f429: ['stm32f429'],
    dma2d_test_f469: ['stm32f469i'],
    eth_http_f429: ['stm32f429'],
    eth_http_f469: ['stm32f469i'],
    eth_http_f405: ['stm32f405rg'],
    eth_http_f417: ['stm32f417ig'],
    eth_dhcp_f429: ['stm32f429'],
    eth_dhcp_f469: ['stm32f469i'],
    eth_dhcp_f405: ['stm32f405rg'],
    eth_dhcp_f417: ['stm32f417ig'],
    eth_test_f429: ['stm32f429'],
    eth_test_f469: ['stm32f469i'],
    eth_test_f405: ['stm32f405rg'],
    eth_test_f417: ['stm32f417ig'],
    eth_http_f746: ['stm32f746'],
    eth_http_f769: ['stm32f769i'],
    eth_dhcp_f746: ['stm32f746'],
    eth_dhcp_f769: ['stm32f769i'],
    eth_test_f746: ['stm32f746'],
    eth_test_f769: ['stm32f769i'],
    eth_irq_test_f429: ['stm32f429'],
    eth_irq_test_f469: ['stm32f469i'],
    eth_irq_test_f405: ['stm32f405rg'],
    eth_irq_test_f417: ['stm32f417ig'],
    gpio_k_test: ['stm32f429'],
    gpio_k_test_f429: ['stm32f429'],
    gpio_k_test_f469: ['stm32f469i'],
    gpio_k_test_f417: ['stm32f417ig'],
    eth_feat_test: ['stm32f407'],
    eth_feat_test_f429: ['stm32f429'],
    eth_feat_test_f469: ['stm32f469i'],
    eth_feat_test_f405: ['stm32f405rg'],
    eth_feat_test_f417: ['stm32f417ig'],
    eth_adv: ['stm32f407'],
    eth_adv_f429: ['stm32f429'],
    eth_adv_f469: ['stm32f469i'],
    eth_adv_f405: ['stm32f405rg'],
    eth_adv_f417: ['stm32f417ig'],
    lwip_demo: ['stm32f407'],
    lwip_demo_f429: ['stm32f429'],
    lwip_demo_f469: ['stm32f469i'],
    lwip_demo_f405: ['stm32f405rg'],
    lwip_demo_f417: ['stm32f417ig'],
    eth_pins_test: ['stm32f407'],
    eth_pins_test_f429: ['stm32f429'],
    eth_pins_test_f469: ['stm32f469i'],
    eth_pins_test_f405: ['stm32f405rg'],
    eth_pins_test_f417: ['stm32f417ig'],
};

export function boardsOf(fwName) {
    return BOARDS_OF_FIRMWARE[fwName] || [BOARD_OF_FIRMWARE[fwName] || 'stm32f407'];
}

// Board key actually booted for a preset given the UI's board selection:
// the selection wins when the preset supports it, else the primary board.
export function boardForSelection(fwName, sel) {
    const compat = boardsOf(fwName);
    const key = (sel && sel !== 'all' && compat.includes(sel)) ? sel : compat[0];
    return { key, board: BOARDS[key] };
}
