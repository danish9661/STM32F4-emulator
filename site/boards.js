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
    // STM32F103CB (F1 pilot): Cortex-M3 on the shared core (compiler
    // output runs correctly; strict M3 mode is phase-last). F1 GPIO/RCC
    // layout variants engage by SVD content (CRL+CRH / CIR+AHBENR).
    stm32f103cb: {
        svd: 'stm32f103cb.svd',
        flash_size: 0x20000,
        ram_size: 0x5000,
        maxClockMHz: 72,
        label: 'STM32F103CB (128K/20K)',
        idcode: 0x410,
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
    // bank-2 image handled via core2Firmware opts (probe-proven;
    // console preset wiring is a follow-up slice).
    stm32h745zi: {
        svd: 'stm32h745.svd',
        flash_size: 0x200000,
        ram_size: 0x20000,
        maxClockMHz: 480,
        label: 'STM32H745ZI (2M/Dual M7+M4)',
        idcode: 0x450,
        extra_ram: [{ addr: 0x24000000, size: 0x80000 }],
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
};

// Firmware preset -> board. Anything absent here runs as stm32f407
// (all existing presets predate boards.js).
export const BOARD_OF_FIRMWARE = {
    blinky_f401: 'stm32f401',
    blinky_f411: 'stm32f411',
    blinky_nucleo_f401: 'stm32f401',
    blinky_nucleo_f411: 'stm32f411',
    blinky_f429: 'stm32f429',
    blinky_f746: 'stm32f746',
    blinky_wb55: 'stm32wb55',
    blinky_f103: 'stm32f103cb',
    blinky_g474: 'stm32g474re',
    blinky_h743: 'stm32h743zi',
    fpdp_h743: 'stm32h743zi',
    blinky_f207: 'stm32f207',
    blinky_l476: 'stm32l476',
    blinky_f303: 'stm32f303',
    blinky_f407ve: 'stm32f407ve',
    blinky_f407ze: 'stm32f407ve',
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
    stm32f401: { bank: 2, pin: 13, label: 'PC13' },
    stm32f411: { bank: 2, pin: 13, label: 'PC13' },
    stm32f407: { bank: 3, pin: 12, label: 'PD12' },
    stm32f407ve: { bank: 0, pin: 6, label: 'PA6' },
    stm32f429: { bank: 6, pin: 13, label: 'PG13' },
    stm32f746: { bank: 1, pin: 0, label: 'PB0' },
    stm32wb55: { bank: 1, pin: 5, label: 'PB5' },
    stm32f103cb: { bank: 2, pin: 13, label: 'PC13' },
    stm32g474re: { bank: 0, pin: 5, label: 'PA5' },
    stm32h743zi: { bank: 1, pin: 0, label: 'PB0' },
    stm32h745zi: { bank: 1, pin: 0, label: 'PB0' },
    stm32f207: { bank: 3, pin: 12, label: 'PD12' },
    stm32l476: { bank: 0, pin: 5, label: 'PA5' },
    stm32f303: { bank: 0, pin: 5, label: 'PA5' },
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
    blinky_f401: ['stm32f401'],
    blinky_nucleo_f401: ['stm32f401'],
    blinky_f411: ['stm32f411'],
    blinky_nucleo_f411: ['stm32f411'],
    blinky_f429: ['stm32f429'],
    blinky_f746: ['stm32f746'],
    blinky_wb55: ['stm32wb55'],
    blinky_f103: ['stm32f103cb'],
    blinky_g474: ['stm32g474re'],
    blinky_h743: ['stm32h743zi'],
    fpdp_h743: ['stm32h743zi'],
    blinky_f207: ['stm32f207'],
    blinky_l476: ['stm32l476'],
    blinky_f303: ['stm32f303'],
    blinky_f407g: ['stm32f407'],
    blinky_f407ve: ['stm32f407ve', 'stm32f407'],
    blinky_f407ze: ['stm32f407ve', 'stm32f407'],
    arduino_bp_f401cc: ['stm32f401'],
    arduino_nucleo_f401re: ['stm32f401'],
    arduino_bp_f411ce: ['stm32f411'],
    arduino_nucleo_f411re: ['stm32f411'],
    arduino_disco_f407vg: ['stm32f407'],
    arduino_black_f407ve: ['stm32f407ve', 'stm32f407'],
    arduino_black_f407ze: ['stm32f407ve', 'stm32f407'],
    arduino_disco_f429zi: ['stm32f429'],
    adc_demo_f401: ['stm32f401'],
    adc_demo_f411: ['stm32f411'],
    adc_demo_f429: ['stm32f429'],
    pwm_demo_f401: ['stm32f401'],
    pwm_demo_f411: ['stm32f411'],
    pwm_demo_f429: ['stm32f429'],
    oled_test_f401: ['stm32f401'],
    oled_test_f411: ['stm32f411'],
    oled_test_f429: ['stm32f429'],
    tft_test_f401: ['stm32f401'],
    tft_test_f411: ['stm32f411'],
    tft_test_f429: ['stm32f429'],
    buzzer_test_f401: ['stm32f401'],
    buzzer_test_f411: ['stm32f411'],
    buzzer_test_f429: ['stm32f429'],
    audio_play_test_f401: ['stm32f401'],
    audio_play_test_f411: ['stm32f411'],
    audio_play_test_f429: ['stm32f429'],
    watchdog_demo_f401: ['stm32f401'],
    watchdog_demo_f411: ['stm32f411'],
    watchdog_demo_f429: ['stm32f429'],
    wwdg_demo_f401: ['stm32f401'],
    wwdg_demo_f411: ['stm32f411'],
    wwdg_demo_f429: ['stm32f429'],
    wwdg_window_demo_f401: ['stm32f401'],
    wwdg_window_demo_f411: ['stm32f411'],
    wwdg_window_demo_f429: ['stm32f429'],
    tim_capture_demo_f401: ['stm32f401'],
    tim_capture_demo_f411: ['stm32f411'],
    tim_capture_demo_f429: ['stm32f429'],
    spi_flash_test_f401: ['stm32f401'],
    spi_flash_test_f411: ['stm32f411'],
    spi_flash_test_f429: ['stm32f429'],
    flash_test_f401: ['stm32f401'],
    flash_test_f411: ['stm32f411'],
    flash_test_f429: ['stm32f429'],
    exti_test_f401: ['stm32f401'],
    exti_test_f411: ['stm32f411'],
    exti_test_f429: ['stm32f429'],
    rx_crypto_test_f401: ['stm32f401'],
    rx_crypto_test_f411: ['stm32f411'],
    rx_crypto_test_f429: ['stm32f429'],
    test_firmware_f401: ['stm32f401'],
    test_firmware_f411: ['stm32f411'],
    test_firmware_f429: ['stm32f429'],
    spi_tft_test_f401: ['stm32f401'],
    spi_tft_test_f411: ['stm32f411'],
    spi_tft_test_f429: ['stm32f429'],
    deep_sleep_demo_f401: ['stm32f401'],
    deep_sleep_demo_f411: ['stm32f411'],
    deep_sleep_demo_f429: ['stm32f429'],
    standby_demo_f401: ['stm32f401'],
    standby_demo_f411: ['stm32f411'],
    standby_demo_f429: ['stm32f429'],
    rtc_test_f401: ['stm32f401'],
    rtc_test_f411: ['stm32f411'],
    rtc_test_f429: ['stm32f429'],
    audio_test_f401: ['stm32f401'],
    audio_test_f411: ['stm32f411'],
    audio_test_f429: ['stm32f429'],
    fpu_test_f401: ['stm32f401'],
    fpu_test_f411: ['stm32f411'],
    fpu_test_f429: ['stm32f429'],
    fpu_irq_test_f401: ['stm32f401'],
    fpu_irq_test_f411: ['stm32f411'],
    fpu_irq_test_f429: ['stm32f429'],
    mpu_test_f401: ['stm32f401'],
    mpu_test_f411: ['stm32f411'],
    mpu_test_f429: ['stm32f429'],
    freertos_test_f411: ['stm32f411'],
    freertos_test_f429: ['stm32f429'],
    can_demo_f429: ['stm32f429'],
    can_test_f429: ['stm32f429'],
    can_host_rx_f429: ['stm32f429'],
    dac_demo_f429: ['stm32f429'],
    fsmc_test_f429: ['stm32f429'],
    dcmi_test_f429: ['stm32f429'],
    qspi_test_f429: ['stm32f429'],
    ltdc_test_f429: ['stm32f429'],
    crypto_deep_test_f429: ['stm32f429'],
    i2s_sai_test_f429: ['stm32f429'],
    usb_cdc_test_f401: ['stm32f401'],
    usb_cdc_test_f429: ['stm32f429'],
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
    watchdog_demo: ['stm32f407', 'stm32f407ve'],
    wwdg_demo: ['stm32f407', 'stm32f407ve'],
    wwdg_window_demo: ['stm32f407', 'stm32f407ve'],
    rx_interrupt_test_f401: ['stm32f401'],
    rx_interrupt_test_f411: ['stm32f411'],
    rx_interrupt_test_f429: ['stm32f429'],
    comprehensive_test_f429: ['stm32f429'],
    dma2d_test: ['stm32f429'],
    dma2d_test_f429: ['stm32f429'],
    eth_http_f429: ['stm32f429'],
    eth_dhcp_f429: ['stm32f429'],
    eth_test_f429: ['stm32f429'],
    eth_http_f746: ['stm32f746'],
    eth_dhcp_f746: ['stm32f746'],
    eth_test_f746: ['stm32f746'],
    eth_irq_test_f429: ['stm32f429'],
    gpio_k_test: ['stm32f429'],
    gpio_k_test_f429: ['stm32f429'],
    eth_feat_test: ['stm32f407'],
    eth_feat_test_f429: ['stm32f429'],
    eth_adv: ['stm32f407'],
    eth_adv_f429: ['stm32f429'],
    lwip_demo: ['stm32f407'],
    lwip_demo_f429: ['stm32f429'],
    eth_pins_test: ['stm32f407'],
    eth_pins_test_f429: ['stm32f429'],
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
