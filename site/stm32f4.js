// STM32F4 high-level facade (rp2040js / avr8js style) over the Rust-CPU
// emulator. Thin: zero runtime overhead — every call delegates to the
// underlying `emu` produced by createEmulator(); GPIO/USART/SPI/I2C events ride
// the bus taps. CPU execution is the WASM-native Thumb-2 interpreter; the
// on-chip peripherals are a Rust WASM model.
//
// F1-API parity notes (see stm32api.md — F1 lives in a separate repo, this
// file covers F4 only):
// - Factories: create/fromBin/fromELF/fromHex + loadBin/loadHex/loadELF.
// - execute() returns {instCount, stopped}; step() returns {pc, instCount,
//   stopped} (both drain UART into usart1, like F1's event drain).
// - gpio.pin() coerces index ports; GPIOPin.on('change') returns unsubscribe.
// - USART slots are per-chip: F401/F411 expose 1,2,6 only (SVD census),
//   F407/F429 add 3,4,5,7,8; absent slots are null. TX is a single shared
//   model buffer, so onData/output only ever fire on usart1 (usart2-8
//   send() works, their onData never fires — model limit, not a bug).
// - SPI/I2C stay create-time specs (taps snapshot at init — post-create
//   callback assignment like F1's spi[ch].onTransfer is impossible without a
//   Rust rescan; a silent no-fire shim would be worse than the explicit opt).
        // - Polled top-level callbacks (onExtiEdge/onCanTx/onAdcDone/...)
        //   dispatch from model-readable registers once per
        //   execute()/step() — the F4 model has no core event queue (no
        //   drainEvents). Polls skip absent-silicon addresses (CAN on
        //   F401/F411, missing TIMs) — reads are benign-0.
        // - Host-driven peripherals (USB device, ETH wire) are harness-style
        //   methods, not callbacks: usbInject*/usbTakeIn, ethInject + the
        //   create-time onTx tap. The model is a USB DEVICE (no host
        //   channels) and the ETH MAC emits TX polls the driver captures —
        //   onHostTx/onHostRx exist as never-firing F1-shape placeholders.
// - Symbol/SWD/JTAG/pwr/js-peripheral helpers are JS-side; the model has
//   no DP/MEM-AP/calibrated-current/hook-table, so behavior is documented
//   shims (live file/IDCODE/PWR_CR reads where a source exists).
// - `chip` (f401/f411/f407/f407ve/f429) resolves SVD + flash/RAM sizes +
//   clock + IDCODE + presence lists; unknown chip throws. Explicit
//   svdXml/flash_size/ram_size opts override the table. createEmulator()
//   callers hitting the model directly must pass the same triple
//   themselves (the facade does it for you).
// Virtual-peripheral API (Wokwi-style): SPI/I2C taps must be registered before
// the model's init_svd() (the Spi/I2c peripheral snapshots its device list once
// at construction), so they are declared at create() time via the `spi`/`i2c`
// options — exactly like rp2040js components. The model emits
// transaction-level events (spi_take_events / i2c_take_events) and accepts
// injected reply bytes (spi_push_miso / i2c_push_rx). Bus events fan out:
// every consumer on one peripheral (device parsers + observer specs) gets
// the same array each pass, so observers never starve each other. I2C
// master reads raise `onRead(address)` at the address phase; the returned
// (or self-pushed) bytes serve the following DR reads — keep step budgets
// small around read transactions, and pre-fill byte 0 with pushRx when a
// cold bus must answer exactly from the first byte.
import { createEmulator } from './emulator.js';
import { parseElf, parseIntelHex, parseMap } from './loaders.js';

const FLASH_BASE = 0x08000000;
const FLASH_SIZE = 0x00100000;
const RAM_BASE = 0x20000000;

// ── Chip table (SVD truth, site/vendor/*.svd + site/boards.js) ─────────
// Every F4 here is a Cortex-M4F — one shared CPU core, no decoder work
// per chip. A variant is SVD (register map) + flash/RAM sizes + clock.
// Presence below was read off the four SVDs (Y/x census, 2026-09-20);
// bases are identical wherever the peripheral exists. Extended rows
// (spi4-6/uart78/i2s/sai/sdio/dcmi/crc/cryp/hash/rng/fsmc) come from the
// same census — the facade gates or exposes against them the same way.
//
// OWNERSHIP: CHIPS is the silicon owner (presence lists, IDCODE, clocks)
// for programmatic use; site/boards.js BOARDS owns board-UI wiring
// (preset compat, LED map, browser boot sizes) and duplicates the
// size/clock/label values by design. Keep both in sync on new chips.
const CHIPS = {
    stm32f401: {
        svd: 'stm32f401.svd', flash_size: 0x80000, ram_size: 0x18000,
        maxClockMHz: 84, label: 'STM32F401 (512K/96K)', idcode: 0x423,
        usarts: [1, 2, 6], timers: [1, 2, 3, 4, 5, 8, 9, 10, 11],
        can: [], dac: false, ltdc: false, gpioBanks: 6, // A-F
        spi: [1, 2, 3, 4], i2c: [1, 2, 3], uart78: [], i2s: [2, 3], sai: [],
        sdio: true, dcmi: false, crc: true, cryp: false, hash: false,
        rng: false, fsmc: false, dma2d: false, qspi: false,
    },
    stm32f411: {
        svd: 'stm32f411.svd', flash_size: 0x80000, ram_size: 0x20000,
        maxClockMHz: 100, label: 'STM32F411 (512K/128K)', idcode: 0x431,
        usarts: [1, 2, 6], timers: [1, 2, 3, 4, 5, 8, 9, 10, 11],
        can: [], dac: false, ltdc: false, gpioBanks: 6, // A-F
        spi: [1, 2, 3, 4, 5], i2c: [1, 2, 3], uart78: [], i2s: [2, 3], sai: [],
        sdio: true, dcmi: false, crc: true, cryp: false, hash: false,
        rng: false, fsmc: false, dma2d: false, qspi: false,
    },
    stm32f407: {
        svd: 'stm32f407.svd', flash_size: 0x100000, ram_size: 0x30000,
        maxClockMHz: 168, label: 'STM32F407 (1M/192K)', idcode: 0x413,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3], uart78: [7, 8], i2s: [2, 3], sai: [1],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: false, qspi: true,
        extraRam: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM
    },
    stm32f407ve: {
        svd: 'stm32f407.svd', flash_size: 0x80000, ram_size: 0x30000,
        maxClockMHz: 168, label: 'STM32F407VE/ZE (512K/192K)', idcode: 0x413,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3], uart78: [7, 8], i2s: [2, 3], sai: [1],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: false, qspi: true,
        extraRam: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM
    },
    stm32f429: {
        svd: 'stm32f429.svd', flash_size: 0x200000, ram_size: 0x40000,
        maxClockMHz: 180, label: 'STM32F429 (2M/256K)', idcode: 0x419,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3], uart78: [7, 8], i2s: [2, 3], sai: [1],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: true,
        extraRam: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM
    },
    // STM32F446RE (Nucleo-64): 512K/128K @180MHz. Presence read off
    // STM32F446.svd (ST STM32_SVD 1.20.0). No ETH/LTDC/DMA2D/RNG/CRYP/
    // HASH silicon; FMPI2C/SPDIF_RX/HDMI_CEC unclaimed (benign-0).
    // DEV_ID 0x423 ASSUMPTION (RM0390 — see lib.rs init_svd_chip).
    stm32f446re: {
        svd: 'stm32f446.svd', flash_size: 0x80000, ram_size: 0x20000,
        maxClockMHz: 180, label: 'STM32F446RE (512K/128K)', idcode: 0x423,
        usarts: [1, 2, 3, 4, 5, 6], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: false, gpioBanks: 8, // A-H
        spi: [1, 2, 3, 4], i2c: [1, 2, 3], uart78: [], i2s: [2, 3], sai: [1, 2],
        sdio: true, dcmi: true, crc: true, cryp: false, hash: false,
        rng: false, fsmc: true, dma2d: false, qspi: true,
    },
    // STM32F412CE (BlackPill): 512K/256K @100MHz. Presence off
    // STM32F412.svd. No DAC/DCMI/ETH/LTDC/CRYP/HASH silicon; I2C4 in
    // the SVD is unclaimed (benign-0), so i2c lists modelled [1,2,3].
    // DEV_ID 0x422 ASSUMPTION (RM0409 — see lib.rs init_svd_chip).
    stm32f412ce: {
        svd: 'stm32f412.svd', flash_size: 0x80000, ram_size: 0x40000,
        maxClockMHz: 100, label: 'STM32F412CE (512K/256K)', idcode: 0x422,
        usarts: [1, 2, 3, 6], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: false, ltdc: false, gpioBanks: 8, // A-H
        spi: [1, 2, 3, 4, 5], i2c: [1, 2, 3], uart78: [], i2s: [2, 3], sai: [],
        sdio: true, dcmi: false, crc: true, cryp: false, hash: false,
        rng: true, fsmc: true, dma2d: false, qspi: true,
    },
    // STM32F417IG (generic): 1M/128K+64K CCM @168MHz. Presence off
    // STM32F417.svd — F407 silicon + GPIOI/J/K; NO LTDC/DMA2D/SAI on
    // this SVD (unlike the amalgam F407 record above). DEV_ID 0x413
    // shared with F405/F407 (RM0090). qspi slot registers explicitly
    // like the F407 record (harmless superset; no QSPI silicon here).
    stm32f417ig: {
        svd: 'stm32f417.svd', flash_size: 0x100000, ram_size: 0x20000,
        maxClockMHz: 168, label: 'STM32F417IG (1M/128K)', idcode: 0x413,
        usarts: [1, 2, 3, 4, 5, 6], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: false, gpioBanks: 11, // A-K
        spi: [1, 2, 3], i2c: [1, 2, 3], uart78: [], i2s: [2, 3], sai: [],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: false, qspi: true,
        extraRam: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM
    },
    // STM32F746 (Cortex-M7 @216MHz, 1M/320K). Instance lists derived from
    // the SVD itself; sai:[1]/i2c:[1,2,3] reflect MODELLED instances only
    // (SAI2/I2C4 silicon exists but is unmodelled — benign-0 holes).
    // M7 cache maintenance ops are unmodelled (benign for compiler code).
    stm32f746: {
        svd: 'stm32f746.svd', flash_size: 0x100000, ram_size: 0x50000,
        maxClockMHz: 216, label: 'STM32F746 (1M/320K)', idcode: 0x449,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3], uart78: [7, 8], i2s: [2, 3], sai: [1],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: true,
    },
    // STM32WB55RG: CM4 side + CM0+ radio core (dual-core, strict M0 mode;
    // see FEATURES.md). AES1/2 seat the CRYP model via the AES name alias.
    stm32wb55: {
        svd: 'stm32wb55xx.svd', flash_size: 0x80000, ram_size: 0x40000,
        maxClockMHz: 64, label: 'STM32WB55RG CM4 (512K/256K)', idcode: 0x495,
        usarts: [1], timers: [1, 2],
        can: [], dac: false, ltdc: false, gpioBanks: 8, // A-E,H (F/G benign)
        spi: [1, 2], i2c: [1, 3], uart78: [], i2s: [1, 2], sai: [1],
        sdio: false, dcmi: false, crc: true, cryp: true, hash: false,
        rng: true, fsmc: false, dma2d: false, qspi: true,
    },
    // STM32F103CB (F1 pilot map): Cortex-M3, F1 GPIO CRL/CRH + RCC seat
    // variants via SVD-content detection (see FEATURES.md F1 section).
    // Presence lists are F103C8-realistic; the pilot SVD is a superset
    // amalgam (extra blocks claim inert slots).
    stm32f103cb: {
        svd: 'stm32f103cb.svd', flash_size: 0x20000, ram_size: 0x5000,
        maxClockMHz: 72, label: 'STM32F103CB (128K/20K)', idcode: 0x410,
        strictCm3: true, // Cortex-M3 strict profile (no VFP/TBB-TBH/DSP-mul)
        usarts: [1, 2, 3], timers: [1, 2, 3, 4],
        can: [1], dac: false, ltdc: false, gpioBanks: 7, // A-G
        spi: [1, 2], i2c: [1, 2], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: false, fsmc: false, dma2d: false, qspi: false,
    },
    // Cortex-M33 (ARMv8-M + TrustZone, S5a): v8m+tz tiers on.
    // Presence lists read off each chip's ST 1.20.0 SVD (NS spellings;
    // SEC_* aliases unclaimed). DEV_IDs ASSUMPTION (lib.rs).
    stm32u575zi: {
        svd: 'stm32u575.svd', flash_size: 0x200000, ram_size: 0xC0000,
        maxClockMHz: 160, label: 'STM32U575ZI (2M/768K, CM33 TZ)', idcode: 0x483,
        v8m: true, tz: true,
        usarts: [1, 2, 3], timers: [1, 2, 3, 4, 5, 6, 7, 8, 15, 16, 17],
        can: [], dac: true, ltdc: false, gpioBanks: 9,
        spi: [1, 2, 3], i2c: [1, 2, 3, 4], uart78: [], i2s: [1, 2], sai: [1, 2],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: false,
    },
    stm32u585ai: {
        svd: 'stm32u585.svd', flash_size: 0x200000, ram_size: 0xC0000,
        maxClockMHz: 160, label: 'STM32U585AI (2M/768K, CM33 TZ)', idcode: 0x483,
        v8m: true, tz: true,
        usarts: [1, 2, 3], timers: [1, 2, 3, 4, 5, 6, 7, 8, 15, 16, 17],
        can: [], dac: true, ltdc: false, gpioBanks: 9,
        spi: [1, 2, 3], i2c: [1, 2, 3, 4], uart78: [], i2s: [1, 2], sai: [1, 2],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: false,
    },
    stm32h563zi: {
        svd: 'stm32h563.svd', flash_size: 0x200000, ram_size: 0xA0000,
        maxClockMHz: 250, label: 'STM32H563ZI (2M/640K, CM33 TZ)', idcode: 0x485,
        v8m: true, tz: true,
        usarts: [1, 2, 3, 6], timers: [1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14, 15, 16, 17],
        can: [], dac: true, ltdc: false, gpioBanks: 9,
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3, 4], uart78: [], i2s: [1, 2], sai: [1, 2],
        sdio: true, dcmi: true, crc: true, cryp: false, hash: true,
        rng: true, fsmc: true, dma2d: false, qspi: false,
    },
    stm32h573: {
        svd: 'stm32h573.svd', flash_size: 0x200000, ram_size: 0xA0000,
        maxClockMHz: 250, label: 'STM32H573 (2M/640K, CM33 TZ)', idcode: 0x485,
        v8m: true, tz: true,
        usarts: [1, 2, 3, 6], timers: [1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14, 15, 16, 17],
        can: [], dac: true, ltdc: false, gpioBanks: 9,
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3, 4], uart78: [], i2s: [1, 2], sai: [1, 2],
        sdio: true, dcmi: true, crc: true, cryp: false, hash: true,
        rng: true, fsmc: true, dma2d: false, qspi: false,
    },
    stm32l552ze: {
        svd: 'stm32l552.svd', flash_size: 0x80000, ram_size: 0x30000,
        maxClockMHz: 110, label: 'STM32L552ZE (512K/192K, CM33 TZ)', idcode: 0x4B2,
        v8m: true, tz: true,
        usarts: [1, 2, 3], timers: [1, 2, 3, 4, 5, 6, 7, 8, 15, 16, 17],
        can: [], dac: true, ltdc: false, gpioBanks: 8,
        spi: [1, 2, 3], i2c: [1, 2, 3, 4], uart78: [], i2s: [1, 2], sai: [1, 2],
        sdio: true, dcmi: false, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: false, qspi: false,
    },
    stm32l562: {
        svd: 'stm32l562.svd', flash_size: 0x80000, ram_size: 0x30000,
        maxClockMHz: 110, label: 'STM32L562 (512K/192K, CM33 TZ)', idcode: 0x4B2,
        v8m: true, tz: true,
        usarts: [1, 2, 3], timers: [1, 2, 3, 4, 5, 6, 7, 8, 15, 16, 17],
        can: [], dac: true, ltdc: false, gpioBanks: 8,
        spi: [1, 2, 3], i2c: [1, 2, 3, 4], uart78: [], i2s: [1, 2], sai: [1, 2],
        sdio: true, dcmi: false, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: false, qspi: false,
    },
    // STM32F042F6 (CANtact): Cortex-M0 (ARMv6-M strict), 32K/6K.
    // Presence off STM32F0x2.svd (shared with F072RB). bxCAN claims
    // as CAN1; RCC takes the F3 seat flip, DMA1 the F1 channel flip.
    stm32f042: {
        svd: 'stm32f0x2.svd', flash_size: 0x8000, ram_size: 0x1800,
        maxClockMHz: 48, label: 'STM32F042F6 CANtact (32K/6K)', idcode: 0x448,
        strictCm0: true, // Cortex-M0 strict profile (ARMv6-M; TB off)
        usarts: [1, 2, 3, 4], timers: [1, 2, 3, 6, 7, 14, 15, 16, 17],
        can: [1], dac: true, ltdc: false, gpioBanks: 6, // A-F (SVD census)
        spi: [1, 2], i2c: [1, 2], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: false, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32F072RB (Nucleo-64): Cortex-M0, 128K/16K @48MHz. Same
    // F0x2 map as F042 plus the USB FS device block.
    stm32f072: {
        svd: 'stm32f0x2.svd', flash_size: 0x20000, ram_size: 0x4000,
        maxClockMHz: 48, label: 'STM32F072RB (128K/16K)', idcode: 0x448,
        strictCm0: true,
        usarts: [1, 2, 3, 4], timers: [1, 2, 3, 6, 7, 14, 15, 16, 17],
        can: [1], dac: true, ltdc: false, gpioBanks: 6, // A-F (SVD census)
        spi: [1, 2], i2c: [1, 2], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: false, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32G071RB (Nucleo-64): Cortex-M0+, 128K/36K silicon
    // (record carries the Arduino boards.txt 32K cap — see
    // boards.js). GPIO @0x50000000 (no GPIOE in the SVD census);
    // RCC G0 flip, DMA1/2 F1-channel flip, LPUART claimed by the
    // model (facade USART slots stay 1-4; LPUART TX/RX ride the
    // uart_addr path). DEV_ID 0x460 ASSUMPTION (lib.rs).
    stm32g071: {
        svd: 'stm32g071.svd', flash_size: 0x20000, ram_size: 0x8000,
        maxClockMHz: 64, label: 'STM32G071RB (128K/32K)', idcode: 0x460,
        strictCm0: true,
        usarts: [1, 2, 3, 4], timers: [1, 2, 3, 6, 7, 14, 15, 16, 17],
        can: [], dac: true, ltdc: false, gpioBanks: 6, // A-D,F (no GPIOE)
        spi: [1, 2], i2c: [1, 2], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: false, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32WB09KE (Nucleo-64): Cortex-M0+ BLE, 512K/64K @64MHz.
    // App flash at 0x10040000 (flashBase); PWRC wb0 flip, plain
    // "USART" (IRQ8, facade slot 1), DMA F1-channel flip, RCC WB
    // flip via RFSWHSECR, TRNG claimed as rng. Presence off
    // STM32WB09.svd (GPIO A/B only; TIM2/16/17; SPI3; I2C1).
    stm32wb09ke: {
        svd: 'stm32wb09.svd', flash_size: 0x80000, ram_size: 0x10000,
        maxClockMHz: 64, label: 'STM32WB09KE Nucleo (512K/64K)', idcode: 0x120,
        strictCm0: true, flashBase: 0x10040000,
        usarts: [1], timers: [2, 16, 17],
        can: [], dac: false, ltdc: false, gpioBanks: 2, // A-B (SVD census)
        spi: [3], i2c: [1], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: true, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32WB05KZVx (generic): Cortex-M0+, 192K/24K @64MHz. Same
    // WB0 map family (RNG spelling, TIM2/16/17, SPI3, I2C1).
    stm32wb05kz: {
        svd: 'stm32wb05.svd', flash_size: 0x30000, ram_size: 0x6000,
        maxClockMHz: 64, label: 'STM32WB05KZ (192K/24K)', idcode: 0x120,
        strictCm0: true, flashBase: 0x10040000,
        usarts: [1], timers: [2, 16, 17],
        can: [], dac: false, ltdc: false, gpioBanks: 2, // A-B (SVD census)
        spi: [3], i2c: [1], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: true, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32F030R8 (Nucleo-64): Cortex-M0, 64K/8K @48MHz. Presence
    // off STM32F0x0.svd (no CAN/DAC/CEC/TIM2 silicon).
    stm32f030: {
        svd: 'stm32f0x0.svd', flash_size: 0x10000, ram_size: 0x2000,
        maxClockMHz: 48, label: 'STM32F030R8 (64K/8K)', idcode: 0x440,
        strictCm0: true,
        usarts: [1, 2, 3, 4, 5, 6], timers: [1, 3, 6, 7, 14, 15, 16, 17],
        can: [], dac: false, ltdc: false, gpioBanks: 6, // A-D,F (SVD census)
        spi: [1, 2], i2c: [1, 2], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: false, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32F207VE: Cortex-M3, F4-identical seats (no flips fire).
    // idcode 0x411 is datasheet-sourced (REV_ID unverified).
    stm32f207: {
        svd: 'stm32f207.svd', flash_size: 0x80000, ram_size: 0x20000,
        maxClockMHz: 120, label: 'STM32F207VE (512K/128K)', idcode: 0x411,
        usarts: [1, 2, 3, 4, 5, 6], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: false, gpioBanks: 9, // A-I
        spi: [1, 2, 3], i2c: [1, 2, 3], uart78: [], i2s: [], sai: [],
        sdio: true, dcmi: true, crc: true, cryp: false, hash: false,
        rng: true, fsmc: true, dma2d: false, qspi: false,
    },
    // STM32L476RG (Nucleo-64): L4 RCC/PWR reseats engage by SVD content;
    // FLASH/ADC seats and SWPMI/OPAMP/DFSDM/VREFBUF/FIREWALL/AES are
    // known gaps (AES unclaimed -> cryp false honest-to-model).
    stm32l476: {
        svd: 'stm32l476.svd', flash_size: 0x100000, ram_size: 0x20000,
        maxClockMHz: 80, label: 'STM32L476RG (1M/128K)', idcode: 0x461,
        usarts: [1, 2, 3, 4, 5], timers: [1, 2, 3, 4, 15, 16, 17],
        can: [1], dac: true, ltdc: false, gpioBanks: 8, // A-H
        spi: [1, 2, 3], i2c: [1, 2, 3], uart78: [], i2s: [2, 3], sai: [1, 2],
        sdio: true, dcmi: false, crc: true, cryp: false, hash: false,
        rng: true, fsmc: true, dma2d: false, qspi: true,
    },
    // STM32F303RE (Nucleo-64): F3 RCC reseat (CFGR3 discriminator);
    // ADC map and COMPx7/OPAMPx4 are known census gaps.
    stm32f303: {
        svd: 'stm32f303.svd', flash_size: 0x80000, ram_size: 0x10000,
        maxClockMHz: 72, label: 'STM32F303RE (512K/64K+16K CCM)', idcode: 0x446,
        usarts: [1, 2, 3, 4, 5], timers: [1, 2, 3, 4, 6, 7, 8, 15, 16, 17, 20],
        can: [1], dac: true, ltdc: false, gpioBanks: 8, // A-H
        spi: [1, 2, 3, 4], i2c: [1, 2, 3], uart78: [], i2s: [2, 3], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: false, fsmc: true, dma2d: false, qspi: false,
    },
    // STM32H743ZI (Nucleo-144): Cortex-M7, DP-FPU on (fpDp), AXI SRAM
    // via extraRam. FDCAN/JPEG/MDMA/OCTOSPI-class gaps honest: can [].
    stm32h743zi: {
        svd: 'stm32h743.svd', flash_size: 0x200000, ram_size: 0x20000,
        maxClockMHz: 480, label: 'STM32H743ZI (2M/512K AXI)', idcode: 0x450,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14, 15, 16, 17],
        can: [1, 2], dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3, 4], uart78: [7, 8], i2s: [2, 3], sai: [1, 2],
        sdio: true, dcmi: true, crc: true, cryp: false, hash: false,
        rng: true, fsmc: false, dma2d: true, qspi: true,
        fpDp: true, extraRam: [{ addr: 0x24000000, size: 0x80000 }],
    },
    // STM32H745ZI (dual-core M7+M4): CM7 side record as H743ZI; CM4 runs
    // via core2Firmware/core2Kind:'m4f' opts (probe-proven handshake).
    // Ethernet_DMA absent in H745 SVDs (MAC only) -> eth unusable.
    stm32h745zi: {
        svd: 'stm32h745.svd', flash_size: 0x200000, ram_size: 0x20000,
        maxClockMHz: 480, label: 'STM32H745ZI (2M/Dual M7+M4)', idcode: 0x450,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14, 15, 16, 17],
        can: [1, 2], dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3, 4], uart78: [7, 8], i2s: [2, 3], sai: [1, 2],
        sdio: true, dcmi: true, crc: true, cryp: false, hash: false,
        rng: true, fsmc: false, dma2d: true, qspi: true,
        // SRAM1+SRAM2 @0x20020000 (CM4 stack home) + AXI SRAM, mirroring
        // the boards.js record (keep the two in sync).
        fpDp: true, extraRam: [{ addr: 0x20020000, size: 0x40000 }, { addr: 0x24000000, size: 0x80000 }],
    },
    // STM32N657X0 (Nucleo-144 N657X0 class): Cortex-M55 @800MHz
    // (ARMv8.1-M + Helium + TrustZone; v8m+tz). SVD STM32N657.svd
    // (Keil.STM32N6xx_DFP 1.2.2 official ST file — absent from the
    // Arduino-core 2.12.0 STM32_SVD cache; no GenN6 pnum there).
    // Presence = from_svd claims (census pin n657_map_claims_svd_seats):
    // USART1 only (LPUART1 claims too but its IRQ seat is the model's
    // fixed 37 vs the SVD's — polling exact, IRQ mis-seated, so not
    // listed); FDCAN1, ETH (merged block -> MAC claim), LTDC, DMA2D,
    // JPEG, SDMMC1, XSPI1 (-> Octospi model; qspi:false because the
    // QUADSPI-named path is not the N6 XSPI seat), FMC1 (-> Fsmc),
    // DCMI (F4-era layout model — caveat), OTG1 (HS personality,
    // IRQ 177 past the 160-line NVIC: polling exact). Unclaimed
    // benign-0: ADC12 common, ADF/MDF, BSEC, CSI/DCMIPP, DTS, GFXMMU,
    // GPDMA/HPDMA-class DMA (no GPDMA slot claim — verify before use),
    // I3C1, LPTIM1-3, MCE1, PSSI, RAMCFG, RISAF/RIFSC, SAES, SPDIFRX,
    // TAMP, UCPD, VENC, CACHEAXI/ICACHE. App flash = XSPI mmap
    // @0x70000000 (flashBase; 2M window); AXISRAM @0x34000000 2M via
    // extraRam; ram_size is the 0x20000000 model floor (unused).
    // DEV_ID 0x486 sourced from the SVD DBGMCU_IDCODE DEV_ID enum.
    stm32n657x0: {
        svd: 'stm32n657.svd', flash_size: 0x200000, ram_size: 0x20000,
        maxClockMHz: 800, label: 'STM32N657X0 (2M XSPI/2M AXISRAM, CM55)', idcode: 0x486,
        usarts: [1], timers: [1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18],
        can: [1], dac: false, ltdc: true, gpioBanks: 17, // A-Q (I-M absent on silicon; sparse — pin() gates on count only)
        spi: [1], i2c: [1], uart78: [], i2s: [], sai: [1],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: false,
        v8m: true, tz: true, fpDp: true,
        flashBase: 0x70000000,
        extraRam: [{ addr: 0x34000000, size: 0x200000 }],
    },
    // STM32G474RE (Nucleo-64): from_svd-only map (G4 bases differ).
    // Presence below = modelled claims (census 2026-12-13): FDCAN/HRTIM/
    // CORDIC/FMAC/UCPD/DAC1-4 unclaimed -> can/dac false honestly.
    stm32g474re: {
        svd: 'stm32g474.svd', flash_size: 0x80000, ram_size: 0x20000,
        maxClockMHz: 170, label: 'STM32G474RE (512K/128K)', idcode: 0x466,
        usarts: [1, 2, 3, 4, 5], timers: [1, 2, 3, 4, 5, 6, 7, 8, 15, 16, 17, 20],
        can: [], dac: false, ltdc: false, gpioBanks: 7, // A-G
        spi: [1, 2, 3, 4], i2c: [1, 2, 3, 4], uart78: [], i2s: [2, 3], sai: [1],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: true, fsmc: false, dma2d: false, qspi: true,
    },
    // STM32F469II (Discovery F469I): F429 record + QUADSPI silicon
    // (SVD census: F469 = F429 + QUADSPI + DSIHOST, same bases).
    // Sizes boards.txt-variant boards_entry GENERIC_F469IITX +
    // ST ldscript (320K RAM + 64K CCM). DEV_ID 0x434 sourced
    // (stm32f4xx_ll_system.h). DSIHOST unclaimed (benign-0).
    stm32f469i: {
        svd: 'stm32f469.svd', flash_size: 0x200000, ram_size: 0x50000,
        maxClockMHz: 180, label: 'STM32F469I (2M/320K+64K CCM)', idcode: 0x434,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3], uart78: [7, 8], i2s: [2, 3], sai: [1],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: true,
        extraRam: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM
    },
    // STM32F769II (Discovery F769I): Cortex-M7, F746-class record at
    // 2M/384K (boards_entry GENERIC_F769IITX 2097152/393216).
    // DEV_ID 0x451 sourced (stm32f7xx_ll_system.h F76x/F77x).
    // CAN3 claimed (§165: SVD seat 0x40003400 — can3Base below; the
    // onCanRx/onCanTx poll resolves it per chip). I2C4/SAI2 silicon
    // present in the SVD but unmodelled — benign-0 holes; JPEG claimed.
    stm32f769i: {
        svd: 'stm32f769.svd', flash_size: 0x200000, ram_size: 0x60000,
        maxClockMHz: 216, label: 'STM32F769I (2M/384K)', idcode: 0x451,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2, 3], can3Base: 0x40003400, dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3], uart78: [7, 8], i2s: [2, 3], sai: [1],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: true,
    },
    // STM32H742II: SVD peripheral-for-peripheral identical to H743
    // (122 entries incl. JPEG — census pin), so the H743ZI record
    // applies verbatim at the same 2M flash. DEV_ID 0x450 sourced.
    stm32h742ii: {
        svd: 'stm32h742.svd', flash_size: 0x200000, ram_size: 0x20000,
        maxClockMHz: 480, label: 'STM32H742II (2M/512K AXI)', idcode: 0x450,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14, 15, 16, 17],
        can: [1, 2], dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3, 4], uart78: [7, 8], i2s: [2, 3], sai: [1, 2],
        sdio: true, dcmi: true, crc: true, cryp: false, hash: false,
        rng: true, fsmc: false, dma2d: true, qspi: true,
        fpDp: true, extraRam: [{ addr: 0x24000000, size: 0x80000 }],
    },
    // STM32H750VB (WeAct Mini): 128K internal flash only +
    // 512K AXI SRAM. SVD merges Ethernet into one "ETH" block
    // (claimed as Mac + DMA fallback — h750 census pin) and carries
    // CRYP/HASH silicon H743 lacks (both claimed by name).
    // DEV_ID 0x450 sourced (STM32H7_DEV_ID, stm32h750xx.h).
    stm32h750vb: {
        svd: 'stm32h750.svd', flash_size: 0x20000, ram_size: 0x20000,
        maxClockMHz: 480, label: 'STM32H750VB (128K/512K AXI)', idcode: 0x450,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14, 15, 16, 17],
        can: [1, 2], dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3, 4], uart78: [7, 8], i2s: [2, 3], sai: [1, 2],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: false, dma2d: true, qspi: true,
        fpDp: true, extraRam: [{ addr: 0x24000000, size: 0x80000 }],
    },
    // STM32G491RE (Nucleo-64): G474-reduced die. Presence = modelled
    // claims off STM32G491.svd (66 peripherals vs G474's 83: no
    // FMC/HRTIM/QUADSPI/I2C4/TIM5/ADC4-5/FDCAN2-3 silicon). The
    // explicit QUADSPI fallback slot registers on this map like
    // F417 (harmless superset; no QSPI silicon here).
    // DEV_ID 0x479 ASSUMPTION (see lib.rs init_svd_chip).
    stm32g491re: {
        svd: 'stm32g491.svd', flash_size: 0x80000, ram_size: 0x1c000,
        maxClockMHz: 170, label: 'STM32G491RE (512K/112K)', idcode: 0x479,
        usarts: [1, 2, 3, 4, 5], timers: [1, 2, 3, 4, 6, 7, 8, 15, 16, 17, 20],
        can: [], dac: false, ltdc: false, gpioBanks: 7, // A-G
        spi: [1, 2, 3], i2c: [1, 2, 3], uart78: [], i2s: [2, 3], sai: [1],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: true, fsmc: false, dma2d: false, qspi: true,
    },
    // STM32F767ZI (Nucleo-144): Cortex-M7 @216MHz, 2M/512K. Presence
    // off STM32F767.svd (ST tool; "LTCD"/"Flash" spellings claimed).
    // i2c lists modelled [1,2,3] (I2C4 silicon, unmodelled — F746
    // precedent). DEV_ID 0x451 sourced (stm32f7xx_ll_system.h).
    // CAN3 claimed (§165: SVD seat 0x40003400 — can3Base below).
    stm32f767zi: {
        svd: 'stm32f767.svd', flash_size: 0x200000, ram_size: 0x80000,
        maxClockMHz: 216, label: 'STM32F767ZI (2M/512K)', idcode: 0x451,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2, 3], can3Base: 0x40003400, dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3], uart78: [7, 8], i2s: [2, 3], sai: [1],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: true,
    },
    // STM32F765II (PX4 FMU-v5): Cortex-M7 @216MHz, 2M/512K. Presence
    // off STM32F765.svd (92 peripherals; F767 minus JPEG/DSI silicon;
    // FLASH/LTDC/DBG/SPDIF_RX spellings claimed — census pin
    // f765_map_claims_flash_ltdc_dbg_sdmmc). RAM silicon 512K flat
    // (DTCM 128K + SRAM1 368K + SRAM2 16K per CMSIS memory map; the
    // Arduino generic _estack caps at 384K, inside this record).
    // i2c lists modelled [1,2,3] (I2C4 unmodelled, F767 precedent);
    // sai lists [1] (SAI2 claimed by the model, F767/F429 precedent).
    // DEV_ID 0x451 sourced (stm32f7xx_ll_system.h STM32F76xxx note).
    // CAN3 claimed (§165: SVD seat 0x40003400 — can3Base below).
    stm32f765ii: {
        svd: 'stm32f765.svd', flash_size: 0x200000, ram_size: 0x80000,
        maxClockMHz: 216, label: 'STM32F765II (2M/512K)', idcode: 0x451,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2, 3], can3Base: 0x40003400, dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3], uart78: [7, 8], i2s: [2, 3], sai: [1],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: true,
    },
    // STM32F413ZH (Nucleo-144): Cortex-M4F @100MHz, 1.5M/320K.
    // Presence off STM32F413.svd. No ETH/LTDC/DCMI silicon. UART9/10
    // exist in the SVD/model map but have no facade slot (slots are
    // fixed 1-8) — usarts lists 1-8. DEV_ID 0x463 sourced
    // (stm32f4xx_ll_system.h). CAN3 claimed (§165: SVD seat
    // 0x40006C00 — can3Base below; F4-family seat, unlike the F7 one).
    stm32f413zh: {
        svd: 'stm32f413.svd', flash_size: 0x180000, ram_size: 0x50000,
        maxClockMHz: 100, label: 'STM32F413ZH (1.5M/320K)', idcode: 0x463,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2, 3], can3Base: 0x40006C00, dac: true, ltdc: false, gpioBanks: 8, // A-H
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3], uart78: [7, 8], i2s: [2, 3], sai: [1],
        sdio: true, dcmi: false, crc: true, cryp: true, hash: false,
        rng: true, fsmc: true, dma2d: false, qspi: true,
    },
    // STM32L432KC (Nucleo-32): Cortex-M4F @80MHz, 256K/64K. Presence
    // off STM32L432.svd ("SDMMC"/"DFSDM" generic spellings claimed).
    // gpioBanks 8 = A-H span (SVD banks A-E,H; F/G benign holes).
    // DEV_ID 0x435 ASSUMPTION (RM0394; OpenOCD DEVID table).
    stm32l432kc: {
        svd: 'stm32l432.svd', flash_size: 0x40000, ram_size: 0x10000,
        maxClockMHz: 80, label: 'STM32L432KC (256K/64K)', idcode: 0x435,
        usarts: [1, 2, 3, 4], timers: [1, 2, 3, 6, 7, 15, 16, 17],
        can: [1], dac: true, ltdc: false, gpioBanks: 8, // A-H (SVD: A-E,H)
        spi: [1, 2, 3], i2c: [1, 2, 3], uart78: [], i2s: [], sai: [1],
        sdio: true, dcmi: false, crc: true, cryp: true, hash: false,
        rng: true, fsmc: false, dma2d: false, qspi: true,
    },
    // STM32G431KB (Nucleo-32): Cortex-M4F @170MHz, 128K/32K. Presence
    // off STM32G431.svd (modelled claims; FDCAN/CORDIC/FMAC/UCPD1
    // unclaimed -> can false honest-to-model, G474 precedent).
    // DEV_ID 0x468 ASSUMPTION (RM0440; OpenOCD + ST Community).
    stm32g431kb: {
        svd: 'stm32g431.svd', flash_size: 0x20000, ram_size: 0x8000,
        maxClockMHz: 170, label: 'STM32G431KB (128K/32K)', idcode: 0x468,
        usarts: [1, 2, 3, 4], timers: [1, 2, 3, 4, 6, 7, 8, 15, 16, 17, 20],
        can: [], dac: true, ltdc: false, gpioBanks: 7, // A-G
        spi: [1, 2, 3], i2c: [1, 2, 3], uart78: [], i2s: [], sai: [1],
        sdio: false, dcmi: false, crc: true, cryp: true, hash: false,
        rng: true, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32F405RG: F407 platform minus LTDC/SAI/UART7-8 (presence off
    // STM32F405.svd). spi lists modelled [1,2,3] — the ST SVD omits
    // SPI4/5/6 entries (silicon has them; benign-0 holes here).
    // DEV_ID 0x413 shared with F407/F417 (RM0090, sourced).
    stm32f405rg: {
        svd: 'stm32f405.svd', flash_size: 0x100000, ram_size: 0x20000,
        maxClockMHz: 168, label: 'STM32F405RG (1M/128K)', idcode: 0x413,
        usarts: [1, 2, 3, 4, 5, 6], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: false, gpioBanks: 11, // A-K
        spi: [1, 2, 3], i2c: [1, 2, 3], uart78: [], i2s: [2, 3], sai: [],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: false, qspi: true,
        extraRam: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM
    },
    // STM32F405VG: package sibling of F405RG (same stm32f405.svd,
    // same sizes; census pin f405vg_shares_f405_map). Presence
    // mirrors F405RG verbatim. DEV_ID 0x413 shared (RM0090).
    stm32f405vg: {
        svd: 'stm32f405.svd', flash_size: 0x100000, ram_size: 0x20000,
        maxClockMHz: 168, label: 'STM32F405VG (1M/128K)', idcode: 0x413,
        usarts: [1, 2, 3, 4, 5, 6], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: false, gpioBanks: 11, // A-K
        spi: [1, 2, 3], i2c: [1, 2, 3], uart78: [], i2s: [2, 3], sai: [],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: false, qspi: true,
        extraRam: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM
    },
    // STM32F415OG: census-identical SVD to F405 (76 peripherals).
    // Presence mirrors F405RG verbatim (same map). DEV_ID 0x413
    // shared (RM0090; dbgmcu.rs F405/F415/F407/F417 note).
    stm32f415og: {
        svd: 'stm32f415.svd', flash_size: 0x100000, ram_size: 0x20000,
        maxClockMHz: 168, label: 'STM32F415OG (1M/128K)', idcode: 0x413,
        usarts: [1, 2, 3, 4, 5, 6], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: false, gpioBanks: 11, // A-K
        spi: [1, 2, 3], i2c: [1, 2, 3], uart78: [], i2s: [2, 3], sai: [],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: false, qspi: true,
        extraRam: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM
    },
    // STM32F756ZG (Nucleo-144): census-identical SVD to F746 (88
    // peripherals, no JPEG/DSI). Presence mirrors F746 verbatim.
    // DEV_ID 0x449 shared with F746 (ST-LINK chipid table class).
    stm32f756zg: {
        svd: 'stm32f756.svd', flash_size: 0x100000, ram_size: 0x50000,
        maxClockMHz: 216, label: 'STM32F756ZG (1M/320K)', idcode: 0x449,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3], uart78: [7, 8], i2s: [2, 3], sai: [1],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: true,
    },
    // STM32L052: Cortex-M0+ @32MHz, 64K/8K (boards.txt
    // GENERIC_L052C8TX). Presence off STM32L052.svd (42 blocks:
    // USART1/2/4/5+LPUART1, TIM2/3/6/7/21/22, SPI1/2 (I2S-capable),
    // I2C1/2/3, DAC, RNG, CRC, TSC, CRS, USB_FS F1-style, Firewall;
    // GPIO A-E,H span). L0 RCC own layout (l0_layout flip).
    // DEV_ID 0x417 (ST community RM0376 Cat-3 table; stlink chipid).
    stm32l052: {
        svd: 'stm32l052.svd', flash_size: 0x10000, ram_size: 0x2000,
        maxClockMHz: 32, label: 'STM32L052 (64K/8K)', idcode: 0x417,
        strictCm0: true,
        usarts: [1, 2, 4, 5], timers: [2, 3, 6, 7, 21, 22],
        can: [], dac: true, ltdc: false, gpioBanks: 8, // A-E,H (F/G benign)
        spi: [1, 2], i2c: [1, 2, 3], uart78: [], i2s: [1, 2], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: true, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32U031: Cortex-M0+ @56MHz (NOT M33 — boards.txt
    // cortex-m0plus, no GTZC/SEC blocks in SVD), 64K/12K
    // (boards_entry.txt GENERIC_U031C8TX). Presence off
    // STM32U031.svd (47 blocks: USART1-4, TIM1/2/3/6/7/15/16,
    // SPI1/2, I2C1/2/3, DAC, RNG, CRC, TSC, VREFBUF, OPAMP, COMP1,
    // DMAMUX, DMA1/2; GPIO A-F). RCC rides the WB offset map
    // (u0 verbatim arm). DEV_ID 0x459 from the SVD IDCODE enum.
    stm32u031: {
        svd: 'stm32u031.svd', flash_size: 0x10000, ram_size: 0x3000,
        maxClockMHz: 56, label: 'STM32U031 (64K/12K)', idcode: 0x459,
        strictCm0: true,
        usarts: [1, 2, 3, 4], timers: [1, 2, 3, 6, 7, 15, 16],
        can: [], dac: true, ltdc: false, gpioBanks: 6, // A-F
        spi: [1, 2], i2c: [1, 2, 3], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: true, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32C031: Cortex-M0+ @48MHz, 32K/12K (boards.txt
    // NUCLEO_C031C6). Presence off STM32C031.svd (27 blocks:
    // USART1/2, TIM1/3/14/16/17, SPI1, I2C, CRC, ADC, DMA+DMAMUX;
    // GPIO A-D,F). RCC seats are the G0 map (g0_layout via the
    // RCC_CSR1 key). DEV_ID 0x453 (stm32c0xx_ll_system.h branch).
    stm32c031: {
        svd: 'stm32c031.svd', flash_size: 0x8000, ram_size: 0x3000,
        maxClockMHz: 48, label: 'STM32C031 (32K/12K)', idcode: 0x453,
        strictCm0: true,
        usarts: [1, 2], timers: [1, 3, 14, 16, 17],
        can: [], dac: false, ltdc: false, gpioBanks: 6, // A-D,F span
        spi: [1], i2c: [1], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: false, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32F103C8: clone of stm32f103cb with 64K flash (same SVD
    // superset map + DEV_ID 0x410 medium-density; presence mirrors
    // the CB record verbatim).
    stm32f103c8: {
        svd: 'stm32f103cb.svd', flash_size: 0x10000, ram_size: 0x5000,
        maxClockMHz: 72, label: 'STM32F103C8 (64K/20K)', idcode: 0x410,
        strictCm3: true,
        usarts: [1, 2, 3], timers: [1, 2, 3, 4],
        can: [1], dac: false, ltdc: false, gpioBanks: 7, // A-G
        spi: [1, 2], i2c: [1, 2], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: false, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32F427ZG (generic): 1M/192K+64K CCM @180MHz. Presence off
    // STM32F427.svd (83 peripherals): F407-class + SAI1 + DMA2D,
    // NO LTDC block. DEV_ID 0x419 (ll_system.h F42xxx note).
    // qspi:true rides the explicit 0xA0001000 slot like the F407
    // record (the SVD omits the QUADSPI block; RM0090 silicon has it).
    stm32f427zg: {
        svd: 'stm32f427.svd', flash_size: 0x100000, ram_size: 0x30000,
        maxClockMHz: 180, label: 'STM32F427ZG (1M/192K)', idcode: 0x419,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: false, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3], uart78: [7, 8], i2s: [2, 3], sai: [1],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: true,
        extraRam: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM
    },
    // STM32F439ZI (Nucleo-144): 2M/192K+64K CCM @180MHz. Presence
    // off STM32F439.svd (84 peripherals): F427 + LTDC. DEV_ID
    // 0x419 (ll_system.h F43xxx note).
    stm32f439zi: {
        svd: 'stm32f439.svd', flash_size: 0x200000, ram_size: 0x30000,
        maxClockMHz: 180, label: 'STM32F439ZI (2M/192K)', idcode: 0x419,
        usarts: [1, 2, 3, 4, 5, 6, 7, 8], timers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
        can: [1, 2], dac: true, ltdc: true, gpioBanks: 11, // A-K
        spi: [1, 2, 3, 4, 5, 6], i2c: [1, 2, 3], uart78: [7, 8], i2s: [2, 3], sai: [1],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: true,
        extraRam: [{ addr: 0x10000000, size: 0x10000 }], // silicon CCM
    },
    // STM32F410RB (Nucleo-64): minimal F4 die, 128K/32K @100MHz.
    // Presence off STM32F410.svd (36 peripherals): ADC1 only,
    // USART1/2/6, SPI1/2/5, I2C1/2 modelled (I2C4 SVD-present),
    // DAC, RNG @0x40080000, LPTIM1; no CAN/ETH/USB/SDIO/DCMI/LTDC/
    // CRYP/HASH silicon. DEV_ID 0x458 (ll_system.h F410 note).
    stm32f410rb: {
        svd: 'stm32f410.svd', flash_size: 0x20000, ram_size: 0x8000,
        maxClockMHz: 100, label: 'STM32F410RB (128K/32K)', idcode: 0x458,
        usarts: [1, 2, 6], timers: [1, 5, 6, 8, 9, 11],
        can: [], dac: true, ltdc: false, gpioBanks: 8, // A,B,C,H in SVD
        spi: [1, 2, 5], i2c: [1, 2], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: true, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32G030C8 (generic): Cortex-M0+ strict, 64K/8K @64MHz.
    // Presence off STM32G030.svd (33 peripherals): GPIO A/B/C/D/F
    // @0x50000000, USART1/2, SPI1/2, I2C1/2, TIM1/2/3/14/16/17,
    // ADC, CRC, DMAMUX; no DAC/COMP/LPTIM/USART3-4. DEV_ID 0x456
    // ASSUMPTION (see boards.js).
    stm32g030c8: {
        svd: 'stm32g030.svd', flash_size: 0x10000, ram_size: 0x2000,
        maxClockMHz: 64, label: 'STM32G030C8 (64K/8K)', idcode: 0x456,
        strictCm0: true,
        usarts: [1, 2], timers: [1, 2, 3, 14, 16, 17],
        can: [], dac: false, ltdc: false, gpioBanks: 6, // A-D,F in SVD
        spi: [1, 2], i2c: [1, 2], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: false, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32G070RB (Nucleo-64): Cortex-M0+ strict, 128K/36K @64MHz.
    // Presence off STM32G070.svd (43 peripherals): G030 + DAC/COMP/
    // LPTIM1-2/LPUART/USART3-4/HDMI_CEC/TIM6/7/15. DEV_ID 0x460
    // ASSUMPTION (G081-pinned family value; see boards.js).
    stm32g070rb: {
        svd: 'stm32g070.svd', flash_size: 0x20000, ram_size: 0x9000,
        maxClockMHz: 64, label: 'STM32G070RB (128K/36K)', idcode: 0x460,
        strictCm0: true,
        usarts: [1, 2, 3, 4], timers: [1, 2, 3, 6, 7, 14, 15, 16, 17],
        can: [], dac: true, ltdc: false, gpioBanks: 6, // A-D,F in SVD
        spi: [1, 2], i2c: [1, 2], uart78: [], i2s: [], sai: [],
        sdio: false, dcmi: false, crc: true, cryp: false, hash: false,
        rng: false, fsmc: false, dma2d: false, qspi: false,
    },
    // STM32L496ZG (Nucleo-144): Cortex-M4F @80MHz, 1M flash /
    // 320K SRAM. Presence off STM32L496.svd (77 peripherals: L476
    // census + CAN2/DMA2D/GPIOI/HASH/I2C4). DEV_ID 0x462
    // ASSUMPTION (L4 sequence after L476 0x461; see boards.js).
    // L4 RCC/PWR reseats engage by SVD content (CRRCR HSI48 census
    // seats by device name, §298).
    stm32l496: {
        svd: 'stm32l496.svd', flash_size: 0x100000, ram_size: 0x50000,
        maxClockMHz: 80, label: 'STM32L496ZG (1M/320K)', idcode: 0x462,
        usarts: [1, 2, 3, 4, 5], timers: [1, 2, 3, 4, 5, 6, 7, 8, 15, 16, 17],
        can: [1, 2], dac: true, ltdc: false, gpioBanks: 9, // A-I
        spi: [1, 2, 3], i2c: [1, 2, 3, 4], uart78: [], i2s: [2, 3], sai: [1, 2],
        sdio: true, dcmi: true, crc: true, cryp: true, hash: true,
        rng: true, fsmc: true, dma2d: true, qspi: true,
    },
};

function resolveChip(opts = {}) {
    const key = String(opts.chip || opts.board || 'stm32f407').toLowerCase();
    const table = CHIPS[key];
    if (!table) throw new Error(`unknown chip '${opts.chip || opts.board}' (have: ${Object.keys(CHIPS).join(', ')})`);
    return { key, ...table };
}

function chipInfo(key) {
    const k = String(key || 'stm32f407').toLowerCase();
    const table = CHIPS[k];
    if (!table) throw new Error(`unknown chip '${key}' (have: ${Object.keys(CHIPS).join(', ')})`);
    return { key: k, ...table };
}

export { CHIPS, chipInfo };

// A Cortex-M vector table with a non-zero SP/PC so createEmulator's reset-vector
// check passes; the real firmware is written later via loadBin/loadHex/loadELF,
// which also resets SP/PC from the loaded image.
const PLACEHOLDER_VECTOR = new Uint8Array([0x00, 0x00, 0x20, 0x00, 0x85, 0x01, 0x00, 0x08]);

function buildFlashImage(bytes, base, flashSize = FLASH_SIZE) {
    const img = new Uint8Array(flashSize);
    const off = base - FLASH_BASE;
    if (off < 0 || off + bytes.length > flashSize) {
        throw new Error(`flash image of ${bytes.length} bytes at 0x${base.toString(16)} does not fit in FLASH 0x${FLASH_BASE.toString(16)} (chip flash 0x${flashSize.toString(16)})`);
    }
    img.set(bytes, off);
    return img;
}

// ── SPI event parsing ───────────────────────────────────────────────────────
// events: combined u32 stream. Byte events are v & 0xFF (bit31 clear); a
// DC-level bit (from an optional dc pin) sits at bit 9. CS edges have bit31 set
// and bit30 = 1 means CS asserted (LOW, transfer START), 0 means deasserted
// (HIGH, transfer END) — matching the Rust spi_tap_push_cs encoding.
//
// IMPORTANT: the model drains the event queue once per `step`, so a single
// CS-active transfer is usually split across several `parseSpi` calls. The
// transfer state (inXfer/tx/rx) therefore lives on `spec._st` and persists
// across calls — do not use local variables for it.
function parseSpi(events, push, spec) {
    const st = spec._st || (spec._st = { inXfer: false, tx: [], rx: [] });
    const ch = spec.peripheral;
    const tapIdx = spec._tapIdx || 0;
    for (const v of events) {
        // Demux: taps share one per-peripheral queue; bits 28:24 carry
        // the registering tap's index (legacy events are index 0).
        if (((v >> 24) & 0x1F) !== tapIdx) continue;
        if (v & 0x80000000) {
            if (v & 0x40000000) { // CS asserted (LOW) -> start of transfer
                st.inXfer = true;
                st.tx = [];
                st.rx = [];
            } else { // CS deasserted (HIGH) -> end of transfer
                if (st.inXfer && spec.onTransfer) spec.onTransfer(ch, st.tx, st.rx);
                st.inXfer = false;
            }
        } else {
            const byte = v & 0xFF;
            const dc = (v >> 9) & 1;
            if (!st.inXfer) continue;
            st.tx.push(byte);
            let resp = 0xFF;
            if (spec.onByte) spec.onByte(ch, byte, (b) => { resp = b & 0xFF; push([resp]); }, dc);
            else push([0xFF]);
            st.rx.push(resp);
        }
    }
}

// ── I2C event parsing ───────────────────────────────────────────────────────
// events: combined u32 stream (master-written data bytes + START/STOP edges
// + master-read request markers). START edge = (1<<31)|(1<<30); STOP edge =
// (1<<31); read-request marker = (1<<30)|addr7, pushed at the address phase
// of a master read from a tapped slave. The model does NOT push the
// address+R/W byte (only data bytes written after the address), so onStart
// is called with the device's configured `address` and every subsequent data
// byte is delivered to onWrite. Master reads are served from the push_rx
// queue: on a marker, onRead(address) is asked for bytes NOW and anything
// it returns (or pushes itself via mcu.i2c.pushRx) feeds i2c_push_rx for
// the DR reads that follow. Fills land between steps, so back-to-back
// reads inside ONE step still see the previous fill — run small step
// budgets around read transactions, and note a cold bus answers 0xFF on
// the very first byte (pre-fill with pushRx when byte 0 must be exact).
//
// Transfer state persists on `spec._st` across calls (event queue is drained
// per step, splitting a transaction over multiple calls).
function parseI2c(events, push, spec) {
    const st = spec._st || (spec._st = { started: false });
    const periph = spec.peripheral;
    // Multi-slave demux: specs on one bus share the event stream, so every
    // START re-evaluates `started` for THIS spec's address (a START to
    // another slave closes this spec too — repeated START without STOP
    // must not leak the new slave's bytes into this device's onWrite).
    // Specs without an address keep the legacy match-everything behavior.
    const mine = (addr) => spec.address === undefined || spec.address === null || addr === spec.address;
    for (const v of events) {
        if (v & 0x80000000) {
            if (v & 0x40000000) { // START (bits 14:8 = matched 7-bit addr)
                const addr = (v >> 8) & 0x7F;
                st.started = mine(addr);
                if (st.started && spec.onStart) spec.onStart(addr, false);
            } else { // STOP
                if (st.started && spec.onStop) spec.onStop(periph);
                st.started = false;
            }
        } else if (v & 0x40000000) { // read-request marker (never a data byte)
            const addr = v & 0x7F;
            if (!mine(addr)) continue;
            if (spec.onRead) {
                const bytes = spec.onRead(addr);
                if (bytes && bytes.length) push(bytes, spec.address);
            }
        } else {
            if (!st.started) continue;
            if (spec.onWrite) spec.onWrite(v & 0xFF);
        }
    }
}

// A single GPIO pin. `.on('change', cb)` fires with `true`/`false` whenever
// the MCU drives the output level, and returns an unsubscribe function
// (F1 `on()` parity — F4 previously returned `this`). Inputs can be driven
// from the host with `setInputValue`.
export class GPIOPin {
    constructor(mcu, port, pin) {
        this.mcu = mcu;
        this.port = port;
        this.pin = pin;
        this._listeners = [];
        this._unwatch = null;
        this._state = null;
    }
    on(event, cb) {
        if (event === 'change') {
            if (!this._unwatch) {
                this._unwatch = this.mcu._emu.watchPin(this.port, this.pin, (v) => {
                    this._state = v;
                    for (const l of [...this._listeners]) l(!!v);
                });
            }
            this._listeners.push(cb);
            return () => {
                const i = this._listeners.indexOf(cb);
                if (i >= 0) this._listeners.splice(i, 1);
                if (this._listeners.length === 0 && this._unwatch) {
                    this._unwatch();
                    this._unwatch = null;
                }
            };
        }
        return () => {};
    }
    addListener(cb) { return this.on('change', cb); }
    // F1 `read()` returns 0|1; F4 returns bool. Both are truthy/falsy
    // compatible; keep bool here (existing callers rely on it).
    read() { return !!this.mcu._emu.pin(this.port, this.pin).read(); }
    readInput() { return !!this.mcu._emu.pin(this.port, this.pin).readInput(); }
    // F1 `setInput(high)` parity (alias of setInputValue).
    setInput(high) { this.setInputValue(high); }
    setInputValue(high) { this.mcu._emu.pin(this.port, this.pin).write(!!high); }
    // F4-only: ADC channel injection has no F1 equivalent (F1's ADC model is
    // event-based). There is no analog-wire layer, so no setAnalog here.
    detach() {
        if (this._unwatch) { this._unwatch(); this._unwatch = null; this._listeners = []; }
    }
}

// F407 USART base addresses (SVD-verified, incl. UART7/8 on F407/F429).
// The model has one shared UART TX buffer, but RX injection
// (`uart_rx_byte`) is per-base, so each USART object targets its own
// peripheral.
const USART_BASE = {
    1: 0x40011000, 2: 0x40004400, 3: 0x40004800,
    4: 0x40004C00, 5: 0x40005000, 6: 0x40011400,
    7: 0x40007800, 8: 0x40007C00,
};

// A USART peripheral. `onData` receives each transmitted byte; `send`/
// `sendData` injects bytes into the guest's RX stream (as if received on
// the wire). `output` accumulates this USART's TX bytes (F1 parity).
// MODEL LIMIT: TX is one shared buffer, so only usart1._emit is ever fed
// (see execute()). usart2-8.send() injects RX correctly; their onData and
// output stay empty because the model cannot attribute TX bytes per USART.
export class USART {
    constructor(mcu, n) {
        this.mcu = mcu;
        this.n = n;
        this.onData = null;
        this._buf = [];
    }
    _emit(byte) {
        this._buf.push(byte & 0xFF);
        if (this.onData) this.onData(byte);
    }
    send(data) { this.sendData(data); }
    sendData(data) {
        const bytes = typeof data === 'string' ? new TextEncoder().encode(data) : data;
        const base = USART_BASE[this.n] || USART_BASE[1];
        for (const b of bytes) {
            try { this.mcu._bindings.uart_rx_byte(base, b & 0xFF); }
            catch { this.mcu._emu.sendUart([b & 0xFF]); break; }
        }
    }
    get output() { return String.fromCharCode(...this._buf); }
}

// A DMA stream. `controller` is 1|2 (DMA1/DMA2), `stream` 0-7. The global
// index follows the model's stream enumeration (controller 1: 0-7,
// controller 2: 8-15) so dmaSetCompleted lands on the right latch.
// Prefer mcu.dmaController(1|2).stream(s) over mcu.dma.stream(i): the
// latter is the legacy flat helper (controller 1 only).
export class DMAStream {
    constructor(mcu, streamIndex, controller = 1, stream = null) {
        this.mcu = mcu;
        this.index = streamIndex;
        this.controller = controller;
        this.stream = stream === null ? streamIndex : stream;
    }
    pendingCount() { return this.mcu._emu.dmaPendingCount(); }
    setCompleted(success = true) { this.mcu._emu.dmaSetCompleted(this.index, success); }
    // Live register view for this stream (TCIF/HTIF + CR/NDTR/PAR/MxAR/FCR).
    tcif() { return this.mcu.dmaController(this.controller).tcif(this.stream); }
    htif() { return this.mcu.dmaController(this.controller).htif(this.stream); }
    cr() { return this.mcu.dmaController(this.controller).cr(this.stream); }
    ndtr() { return this.mcu.dmaController(this.controller).ndtr(this.stream); }
}

// Full DMA controller view (Wokwi/OpenHW/Velxio integration): LISR/HISR +
// per-stream CR/NDTR/PAR/M0AR/M1AR/FCR + completion. Controllers 1|2
// (DMA1 @0x40026000, DMA2 @0x40026400 — SVD-verified); streams 0-7;
// LISR covers 0-3, HISR 4-7, 6-bit field per stream (bit4 = TCIF).
// Per-stream regs: CR @+0x10+s*0x18, NDTR @+0x14+s*0x18, PAR @+0x18+s*0x18,
// M0AR @+0x1C+s*0x18, M1AR @+0x20+s*0x18, FCR @+0x24+s*0x18.
export class DMAController {
    constructor(mcu, controller = 1) {
        this.mcu = mcu;
        this.controller = controller;
        this.base = DMA_BASE[controller] || DMA_BASE[1];
    }
    _field(s) {
        const isr = this.mcu._evRead(this.base + (s < 4 ? 0 : 4));
        return (isr >>> ((s % 4) * 6)) & 0x3F;
    }
    _reg(s, off) { return this.mcu._evRead(this.base + 0x10 + s * 0x18 + off); }
    lisr() { return this.mcu._evRead(this.base); }
    hisr() { return this.mcu._evRead(this.base + 4); }
    tcif(s) { return (this._field(s) & (1 << 4)) !== 0; }
    htif(s) { return (this._field(s) & (1 << 3)) !== 0; }
    cr(s) { return this._reg(s, 0); }
    ndtr(s) { return this._reg(s, 4) & 0xFFFF; }
    par(s) { return this._reg(s, 8); }
    m0ar(s) { return this._reg(s, 12); }
    m1ar(s) { return this._reg(s, 16); }
    fcr(s) { return this._reg(s, 20); }
    stream(s) { return new DMAStream(this.mcu, this.controller === 2 ? s + 8 : s, this.controller, s); }
}

// ── Model register map for the polling dispatcher ──────────────────────
// SVD-verified bases. EXTI PR @+0x14 (w1c — dispatcher clears on dispatch);
// CAN1/2 TSR @+0x08 (TXOK/RQCP in low 24 bits), RF0R/RF1R @+0x0C/0x10
// (FMP in low 2 bits); TIMx SR @+0x10 (UIF bit0, CCxIF bits1-4); DMA1/2
// LISR @+0x00, HISR @+0x04 (TCIF per-stream bit4 of each 6-bit field);
// USB OTG_FS GOTGINT @+0x04 (SEDET bit2), GINTSTS @+0x14 (USBRST bit12,
// ENUMDNE bit13, RXFLVL bit4, IEPINT bit18, OEPINT bit19); ITM STIM0-31
// @0xE0000000+n*4 ( drained, no peek needed — take is non-destructive
// when empty). ADC1/2/3 SR @base+0x00 (EOC bit1, JEOC bit2, AWD bit0,
// OVR bit5 — latched result flags, cleared by DR/JDR reads, NOT by SR
// reads, so the poll is non-destructive); DR @base+0x4C. DAC DOR1/DOR2
// @0x4000742C/0x30 (read-only sink value = what the pin carries). CRC DR
// @0x40023000 (read = live accumulated result). RTC ISR @0x4000280C
// (ALRAF bit8, ALRBF bit9, WUTF bit10, TSF bit11, TSOVF bit12, TAMP1F
// bit13 — the ISR write path stores, so the poll never clears). I2C
// SR1 @base+0x14 (SMBALERT bit15).
const EXTI_BASE = 0x40013C00, EXTI_PR = 0x14;
// CAN1/CAN2 bases are uniform across every CAN map; CAN3's is NOT —
// its SVD seat is per-chip (F413 @0x40006C00, F765/F767/F769
// @0x40003400), so node 3 resolves through the chip record's can3Base
// (see _pollEvents). Chips without CAN3 silicon never list 3 in can[].
const CAN_BASE = { 1: 0x40006400, 2: 0x40006800 };
const TIM_BASE = {
    1: 0x40010000, 2: 0x40000000, 3: 0x40000400, 4: 0x40000800,
    5: 0x40000C00, 6: 0x40001000, 7: 0x40001400, 8: 0x40010400,
    9: 0x40014000, 10: 0x40014400, 11: 0x40014800, 12: 0x40001800,
    13: 0x40001C00, 14: 0x40002000,
};
const DMA_BASE = { 1: 0x40026000, 2: 0x40026400 };
const USB_FS_BASE = 0x50000000;
const ITM_STIM0 = 0xE0000000;
const ADC_BASE = { 1: 0x40012000, 2: 0x40012100, 3: 0x40012200 };
const DAC_BASE = 0x40007400;
const CRC_BASE = 0x40023000;
const RTC_BASE = 0x40002800;
const I2C_BASE = { 1: 0x40005400, 2: 0x40005800, 3: 0x40005C00 };

// ── Platform display surface ("DRM" — dumb raster manager) ─────────────
// Wokwi/OpenHW/Velxio render virtual screens from raw framebuffers; the F4
// model already decodes all three display paths in emulator.js. This class
// is a thin read-only view over the live `emu` handle — no copies except
// the returned typed arrays, no canvas/DOM dependency (works headless).
// - oled: SSD1306 128x64 page-addressed (needs ext_devices.oled at create).
//   fb is 128*64 bytes of 0/1 pixels, row-major (fb[y*128+x]).
// - tft: ILI9341 240x320 RGB565 big-endian (needs ext_devices.tft).
//   fb is 240*320*2 bytes, pixel = (fb[p]<<8)|fb[p+1].
// - ltdc: LTDC layer0 scanout — read live from guest RAM via the layer
//   regs (no ext_devices needed; reads zero when the layer is off).
// All getters return null/0 when the device was not enabled at create.
export class Display {
    constructor(mcu) { this._mcu = mcu; }
    get oled() {
        const o = this._mcu._emu.oled;
        if (!o) return null;
        // NOTE: emu.oled.frame is a FUNCTION (() => count) on the live
        // handle (emulator.js) — call it; tolerate a raw number (mocks).
        return { w: 128, h: 64, fb: o.fb, frame: typeof o.frame === 'function' ? o.frame() : o.frame };
    }
    get tft() {
        const t = this._mcu._emu.tft;
        if (!t) return null;
        return { w: t.w, h: t.h, fb: t.fb, frame: typeof t.frame === 'function' ? t.frame() : t.frame };
    }
    // LTDC layer0: geometry from WHPCR/WVPCR + PFCR/CFBAR/CFBLR, pixels
    // from guest RAM. Supports pf 0 (ARGB8888) + 2 (RGB565). Returns null
    // when the layer is off OR the chip has no LTDC (F401/F411).
    ltdc() {
        if (!this._mcu.chip.ltdc) return null;
        const R = (a) => { try { return this._mcu._emu.read32(a) >>> 0; } catch { return 0; } };
        const LTDC = 0x40016800;
        const gcr = R(LTDC + 0x18), l1cr = R(LTDC + 0x84);
        if (!(gcr & 1) || !(l1cr & 1)) return null; // LTEN + LEN
        const pf = R(LTDC + 0x94) & 7;
        if (pf !== 0 && pf !== 2) return null;
        const wh = R(LTDC + 0x88), wv = R(LTDC + 0x8C);
        const w = (wh & 0xFFF) + 1, h = ((wh >>> 16) & 0xFFF) + 1;
        const cfbar = R(LTDC + 0xAC) >>> 0;
        const cfblr = R(LTDC + 0xB0) >>> 0;
        const pitch = (cfblr >>> 16) || (w * (pf === 0 ? 4 : 2));
        const lineBytes = (cfblr & 0x1FFF) || w * (pf === 0 ? 4 : 2);
        void wv;
        const bpp = pf === 0 ? 4 : 2;
        const fb = new Uint8Array(w * h * bpp);
        for (let y = 0; y < h; y++) {
            for (let x = 0; x < w * bpp; x++) {
                const addr = cfbar + y * pitch + x;
                if (x >= lineBytes) break;
                try { fb[y * w * bpp + x] = this._mcu._emu.read32(addr & ~3) >>> ((addr & 3) * 8) & 0xFF; }
                catch { break; }
            }
        }
        return { w, h, pf: pf === 0 ? 'ARGB8888' : 'RGB565', fb, addr: cfbar, pitch };
    }
}

// F1 `gpio` object parity: GPIO wraps the mcu so `gpio.pin()` matches the
export class GPIO {
    constructor(mcu) { this._mcu = mcu; }
    pin(port, pin) { return this._mcu.gpio.pin(port, pin); }
}

// F1 `spi[ch]` parity: per-bus handle with `onTransfer` + `injectMiso`.
// The underlying F4 tap is create-time (see header): assigning onTransfer
// post-create only observes the pre-declared spec — pass callbacks in the
// `spi: [...]` create opt for real wiring. Kept for call-shape compat.
export class SPI {
    constructor(mcu, ch) {
        this._mcu = mcu;
        this.ch = ch;
        this.onTransfer = null;
    }
    injectMiso(bytes) {
        const peri = `SPI${this.ch}`;
        this._mcu.spi.pushMiso(peri, bytes);
    }
    clearMiso() {
        const peri = `SPI${this.ch}`;
        this._mcu.spi.clearMiso(peri);
    }
    clearRx() { this.clearMiso(); }
}

// F1 `i2c[ch]` parity: per-bus handle with onStart/onWrite/onRead/onStop +
// `injectRx`. Same create-time caveat as SPI above.
export class I2C {
    constructor(mcu, ch) {
        this._mcu = mcu;
        this.ch = ch;
        this.onStart = null;
        this.onWrite = null;
        this.onRead = null;
        this.onStop = null;
    }
    injectRx(bytes) {
        const peri = `I2C${this.ch}`;
        this._mcu.i2c.pushRx(peri, bytes);
    }
}

export class STM32F4 {
    constructor(emu, bindings = null, chip = null, chipSvdXml = null) {
        this._emu = emu;
        this._bindings = bindings;
        this.chip = chip || chipInfo('stm32f407');
        // Per-chip SVD text (Node: loaded in _create; browser: caller passes
        // svdXml explicitly). Kept for chip-aware helpers (e.g. SVD-verified
        // pin maps) without re-reading files per call.
        this.chipSvdXml = chipSvdXml || null;
        this._spiSpecs = [];
        this._i2cSpecs = [];
        this._pinListeners = new Map();
        this._pinUnsub = null;
        this.gpio = new GPIO(this);
        // Back-compat: gpio.pin was a bare function before the GPIO class.
        // Bank-validated: F401/F411 expose A-F only (SVD census) — a pin on
        // G/K throws a useful error instead of driving a benign-0 hole.
        const _pinFn = (port, pin) => new GPIOPin(this, port, pin);
        const _origPin = this.gpio.pin.bind(this.gpio);
        void _origPin;
        this.gpio.pin = (port, pin) => {
            const p = typeof port === 'string' ? port.toUpperCase()
                : String.fromCharCode(65 + (port | 0));
            const bank = p.charCodeAt(0) - 65;
            const maxBank = (this.chip.gpioBanks || 11) - 1;
            if (p.length !== 1 || bank < 0 || bank > maxBank || (pin | 0) < 0 || (pin | 0) > 15) {
                throw new Error(`gpio.pin('${port}', ${pin}): ${this.chip.key} exposes banks A-${String.fromCharCode(65 + maxBank)}, pins 0-15`);
            }
            return _pinFn(p, pin | 0);
        };
        // Eight USART slots; only the chip's SVD-present USARTs are live —
        // the rest are null (F401/F411: 1,2,6 only; F407/F429 add 3,4,5,7,8).
        // TX is a single shared model buffer: only usart1._emit is fed (see
        // execute()); RX injects per-base and works on every live USART.
        const mkUsart = (n) => new USART(this, n);
        for (const n of [1, 2, 3, 4, 5, 6, 7, 8]) {
            this[`usart${n}`] = this.chip.usarts.includes(n) ? mkUsart(n) : null;
        }
        // `usart` stays the USART1 alias (existing callers); the indexed
        // map mirrors F1's `usart: {1,2,3}` shape, extended to 8 (live only).
        this.usart = this.usart1;
        this.usarts = {};
        for (const n of this.chip.usarts) this.usarts[n] = this[`usart${n}`];
        // F1 `uartRx(byte)` / `uartOutput` USART1 shortcuts.
        // ── Wokwi/OpenHW/Velxio integration callbacks (F1 parity) ──
        // Set directly, default null. Dispatched once per execute()/step()
        // from MODEL-READABLE state (no core event queue on F4 — the F1
        // drainEvents discriminants don't exist here). Each poll is a
        // bounded set of read32/take calls; with no callback set the poll
        // is skipped entirely (zero overhead when unused):
        // - onExtiEdge(line): EXTI PR w1c — read, clear, fire per set bit.
        // - onCanTx(can): CAN TSR TXOK/RQCP newly set since last poll.
        // - onCanRx(can,id,len,data): CAN RF0R/RF1R FMP newly arrived;
        //   frame read from the mailbox regs (11-bit id, 8B data; FD/extended
        //   frames report via canInject/canInjectFd paths instead).
        // - onTimUpdate(tim): TIM SR UIF newly set (cleared on dispatch).
        // - onTimCapture(tim,ch,val): TIM SR CCxIF newly set + CCR latch.
        // - onDmaTc(controller, stream): DMA LISR/HISR TCIF newly set.
        // - onWdogReset(which): IWDG(1)/WWDG(2) reset flag newly set
        //   (1=IWDG, 2=WWDG — F1 `which` parity).
        // - onUsbIn(ep,data): USB OTG_FS IN-complete (usb_take_in drains).
        // - onUsbHsIn(ep,data): USB OTG_HS IN-complete (usb_hs_take_in).
        // - onItmByte(port,byte): ITM STIM port drain (printf path).
        // - onFsmcAccess(bank,off,write,size,val): FSMC bank tap drain
        //   (requires ext_devices.fsmcDevices at create — same rule as SPI).
        // - onAdcDone(adc,chan,value): ADC SR EOC newly set (non-consuming
        //   SR read; value sampled from DR WITHOUT consuming EOC — the DR
        //   read is the guest's to make, like silicon).
        // - onDacWrite(chan,value): DAC DOR newly changed since last poll
        //   (DOR readback IS the pin value — no analog layer exists).
        // - onCrcResult(value): CRC DR newly changed since last poll.
        // - onRtcAlarm(which): RTC ISR ALRAF/ALRBF/WUTF/TSF newly set
        //   (which 0=A, 1=B, 2=wakeup, 3=timestamp; non-consuming ISR read).
        // - onI2cAlert(peripheral,asserted): I2C SR1 SMBALERT newly set.
        // Absent (no model source — device-only USB model): onHostTx/
        // onHostRx (the model is a USB DEVICE; there is no host-channel
        // layer to dispatch from — see the header note).
        this.onExtiEdge = null;
        this.onCanTx = null;
        this.onCanRx = null;
        this.onTimUpdate = null;
        this.onTimCapture = null;
        this.onDmaTc = null;
        this.onWdogReset = null;
        this.onUsbIn = null;
        this.onUsbHsIn = null;
        this.onItmByte = null;
        this.onFsmcAccess = null;
        this.onAdcDone = null;
        this.onDacWrite = null;
        this.onCrcResult = null;
        this.onRtcAlarm = null;
        this.onI2cAlert = null;
        // ETH: TX goes through onTx at createEmulator (wire tap); RX comes
        // in via ethInject (netsim/gateway/pcap path). onHostTx/onHostRx
        // are never-firing F1-shape placeholders (no host channels exist).
        this.onHostTx = null; // never fires (device-only USB — see above)
        this.onHostRx = null; // never fires (device-only USB — see above)
        this._evLast = {
            extiPr: 0, canTsr: { 1: 0, 2: 0, 3: 0 }, canFmp: { 1: [0, 0], 2: [0, 0], 3: [0, 0] },
            timSr: {}, dmaLisr: { 1: 0, 2: 0 },
            wdog: 0, usbIn: {},
            adcSr: { 1: 0, 2: 0, 3: 0 }, dacDor: [null, null], crcDr: null,
            rtcIsr: 0, i2cSr1: { 1: 0, 2: 0, 3: 0 },
        };
        this.dma = {
            stream: (index) => new DMAStream(this, index),
            controller: (ctl) => new DMAController(this, ctl),
        };
        // ── Debug fabric (live SWD DP + halt/step/breakpoints) ──
        // Delegates to the flat swd* methods below (kept for F1-shape
        // callers). Halt stops the core at an instruction boundary
        // (PC/regs frozen and readable); breakpoints halt BEFORE the
        // instruction at the address; watchpoints halt after the
        // accessing store/load; trips drain via takeTrip().
        this.debug = {
            halt: () => this.swdHalt(),
            run: () => this.swdResume(),
            step: () => this.swdStep(),
            halted: () => this.swdHalted(),
            setBreakpoint: (addr) => this.swdAddBreakpoint(addr),
            clearBreakpoint: (slot) => this.swdRemoveBreakpoint(slot),
            setWatchpoint: (kind, addr, len) => this.swdAddWatch(kind, addr, len),
            clearWatchpoint: (slot) => this.swdRemoveWatch(slot),
            takeTrip: () => this.swdTakeTrip(),
            dpRead: (addr) => this.swdDpRead(addr),
            dpWrite: (addr, v) => this.swdDpWrite(addr, v),
            apRead: (bank, reg) => this.swdApRead(bank, reg),
            apWrite: (bank, reg, v) => this.swdApWrite(bank, reg, v),
            regRead: (idx) => this.swdRegRead(idx),
            regWrite: (idx, v) => this.swdRegWrite(idx, v),
            idcode: () => this.jtagIdcode(),
        };
        // F1 `spi1..3` / `i2c1..3` (+ indexed maps) parity — call-shape
        // compat only (see SPI/I2C classes above for the create-time caveat).
        // Slots follow the chip table (F401: SPI1-4, F411: SPI1-5, F407/429:
        // SPI1-6; absent slots are null like the USARTs). I2C1-3 on all.
        for (const n of [1, 2, 3, 4, 5, 6]) {
            this[`spi${n}`] = this.chip.spi.includes(n) ? new SPI(this, n) : null;
        }
        this.spiBus = {};
        for (const n of this.chip.spi) this.spiBus[n] = this[`spi${n}`];
        this.i2c1 = new I2C(this, 1);
        this.i2c2 = new I2C(this, 2);
        this.i2c3 = new I2C(this, 3);
        this.i2cBus = { 1: this.i2c1, 2: this.i2c2, 3: this.i2c3 };
        this.spi = {
            // specs: array of { peripheral, cs?, dc?, onTransfer?, onByte? }
            specs: this._spiSpecs,
            // Inject MISO bytes the model returns on the next master reads.
            pushMiso: (peripheral, bytes) => {
                if (this._bindings && this._bindings.spi_push_miso) {
                    this._bindings.spi_push_miso(peripheral, new Uint8Array(bytes));
                }
            },
            // Queue an RX payload on an NRF24-framed regfile device
            // (host = the air interface; see spi_regfile.rs).
            pushRxPayload: (peripheral, pipe, bytes) => {
                if (this._bindings && this._bindings.spi_regfile_push_payload) {
                    this._bindings.spi_regfile_push_payload(peripheral, pipe & 7, new Uint8Array(bytes));
                }
            },
            // Attempt over-air transmission of queued NRF24 TX
            // payloads (the modeled CE pulse; W_TX_PAYLOAD commits
            // already attempt automatically when a linked peer
            // exists — this re-attempts a MAX_RT-retained head).
            nrfAirFlush: (peripheral, cs) => {
                if (this._bindings && this._bindings.spi_regfile_air_flush) {
                    return !!this._bindings.spi_regfile_air_flush(peripheral, cs ?? null);
                }
                return false;
            },
            // Drop stale queued MISO bytes for one peripheral (F1 `clearRx`
            // parity — `clearRx` is the same call). Pair with pushMiso:
            // clear at transfer start, then prefill the computed response.
            // STRUCTURAL LIMIT (not a bug): the Rust engine pops MISO
            // synchronously per DR write DURING cpu.step, while tap events
            // (and onByte) only run after the step — so a prefill always
            // lands one transfer late for single-step transactions (a whole
            // CMD17 data phase fits one coarse batch). Protocol work belongs
            // in a model-side device (`ext_devices.spi_sd`, answered
            // synchronously like SpiFlash); the tap prefill covers
            // across-step transactions only.
            clearMiso: (peripheral) => {
                if (this._bindings && this._bindings.spi_clear_miso) {
                    this._bindings.spi_clear_miso(peripheral);
                }
            },
            clearRx: function (peripheral) { return this.clearMiso(peripheral); },
        };
        // Platform display surface ("DRM"): live OLED/TFT/LTDC framebuffers
        // for Wokwi/OpenHW/Velxio screen widgets (see the Display class).
        this.display = new Display(this);
        this.i2c = {
            // specs: array of { peripheral, address, onStart?, onWrite?, onRead?, onStop? }
            specs: this._i2cSpecs,
            // Pre-supply read responses (master reads pop from this queue).
            // Optional `address` routes the bytes to that slave's own
            // queue (multi-slave buses: the shared legacy queue would
            // serve one device's chunk to another); without it (or on
            // older bundles) the legacy per-bus queue is used.
            pushRx: (peripheral, bytes, address) => {
                if (address !== undefined && address !== null && this._bindings && this._bindings.i2c_push_rx_addr) {
                    this._bindings.i2c_push_rx_addr(peripheral, address & 0x7F, new Uint8Array(bytes));
                } else if (this._bindings && this._bindings.i2c_push_rx) {
                    this._bindings.i2c_push_rx(peripheral, new Uint8Array(bytes));
                }
            },
        };
    }

    // Create an emulator with assets already resolved (Node). The `firmware`
    // option is optional here: when omitted, call `loadBin`/`loadHex`/`loadELF`
    // before `execute`. `spi`/`i2c` declare virtual peripherals (registered
    // before init_svd, like rp2040js components). Extra options pass through to
    // createEmulator().
    static async create(opts = {}) {
        return STM32F4._create(opts);
    }

    static async _create(opts = {}) {
        const chip = resolveChip(opts);
        const firmware = opts.firmware || PLACEHOLDER_VECTOR;
        const bindings = opts.bindings || null;
        const ext_devices = { ...(opts.ext_devices || {}) };
        const spiDevs = [...(ext_devices.spiDevices || [])];
        const i2cDevs = [...(ext_devices.i2cDevices || [])];
        const spiTapCounts = new Map();
        for (const s of (opts.spi || [])) {
            // Engine-side synchronous register file (MFRC522/CC1101
            // framing, or NRF24 with `framing: 'nrf24'` +
            // `rxPayloads: [[pipe, bytes], ...]`): `regfile: {size,
            // init, status, framing?, rxPayloads?}` on the spec
            // registers the model device instead of a JS tap — the tap
            // round-trip is one transfer late for readbacks inside one
            // coarse step (see ext_devices/spi_regfile.rs).
            if (s.regfile) {
                const rf = s.regfile;
                ext_devices.spiRegfiles = [...(ext_devices.spiRegfiles || []), {
                    peripheral: s.peripheral, cs: s.cs ?? null,
                    size: rf.size || 128, init: rf.init || [], status: rf.status ?? 0,
                    framing: rf.framing ?? 0, rxPayloads: rf.rxPayloads || [],
                }];
                continue;
            }
            // Registration order per peripheral must match the Rust
            // tap_idx assignment (spi_tap() calls happen in this order).
            const peri = s.peripheral;
            const tapIdx = spiTapCounts.get(peri) || 0;
            spiTapCounts.set(peri, tapIdx + 1);
            s._tapIdx = tapIdx;
            spiDevs.push({
                peripheral: s.peripheral,
                cs: s.cs ?? null,
                dc: s.dc ?? null,
                handler: (events, push) => parseSpi(events, push, s),
            });
        }
        for (const d of (opts.i2c || [])) {
            i2cDevs.push({
                peripheral: d.peripheral,
                address: d.address,
                handler: (events, push) => parseI2c(events, push, d),
            });
        }
        ext_devices.spiDevices = spiDevs;
        ext_devices.i2cDevices = i2cDevs;
        // Image-backed devices ride ext_devices straight through to
        // createEmulator (create-time binding — same rule as the SPI/I2C
        // taps: the model clones/binds at construction, never rescans):
        // - qspi: `qspi: 'name'` passthrough — emulator.js binds via
        //   qspi_register_flash BEFORE init_svd (QUADSPI clones at
        //   construction). Shorthand data/size accepted here.
        // - sdio: `sdio: {blocks}` passthrough (binds AFTER init; the
        //   model boots cardless like silicon boots slot-empty).
        // - camera: `camera: {width,height,pixels|frame}` passthrough —
        //   the DCMI sensor source (frames fed per step + feed() anytime).
        // Facade sugar (optional, all land in ext_devices):
        // - qspiImage: Uint8Array (or {data,size,peripheral}) → ext_devices.qspi
        // - sdioBlocks: N → ext_devices.sdio.blocks
        // - cameraFrame: {width,height,pixels} → ext_devices.camera
        if (opts.qspiImage !== undefined && !ext_devices.qspi) {
            const q = opts.qspiImage;
            ext_devices.qspi = Array.isArray(q) || q instanceof Uint8Array
                ? [{ peripheral: 'QUADSPI', data: new Uint8Array(q) }]
                : [{ peripheral: (q && q.peripheral) || 'QUADSPI',
                     data: (q && q.data) ? new Uint8Array(q.data) : undefined,
                     size: (q && q.size) || 256 }];
        }
        if (opts.sdioBlocks !== undefined && !ext_devices.sdio) {
            ext_devices.sdio = { blocks: opts.sdioBlocks >>> 0 || 4 };
        }
        if (opts.cameraFrame !== undefined && !ext_devices.camera) {
            ext_devices.camera = opts.cameraFrame;
        }
        // IMU peer: `imu: {kind:'icm42688'|'mpu6000'|'bmi270', peripheral?, cs?}`
        // (SPI, default) or `{transport:'i2c', address?}` — emulator.js
        // expands it into a synchronous SPI/I2C regfile with a canned
        // WHO_AM_I + at-rest accel image for flight-controller autodetect.
        if (opts.imu !== undefined && !ext_devices.imu) {
            ext_devices.imu = opts.imu;
        }
        // Chip-resolved emulator sizing + SVD + map identity. Explicit opts
        // win (a caller passing svdXml/flash_size overrides the table); the
        // default SVD text is loaded per chip here so `chip` alone is
        // enough — index.mjs passes its own svdXml (F407), which is why the
        // default only applies when the caller did NOT supply one. The chip
        // hint drives the model's DBGMCU IDCODE via init_svd_chip.
        const needSvd = !opts.svdXml;
        let chipSvdXml = null;
        if (needSvd) {
            try {
                const mod = await import('node:fs');
                chipSvdXml = mod.readFileSync(
                    new URL(`./vendor/${chip.svd}`, import.meta.url), 'utf8');
            } catch { chipSvdXml = null; } // browser: caller must pass svdXml
        }
        const emu = await createEmulator({
            flash_size: chip.flash_size, ram_size: chip.ram_size,
            chipHint: chip.svd.replace(/\.svd$/, ''),
            ...(chip.extraRam ? { extra_ram: chip.extraRam } : {}),
            ...(chip.fpDp ? { fpDp: true } : {}),
            ...(chip.strictCm3 ? { strictCm3: true } : {}),
            ...(chip.v8m ? { v8m: true } : {}),
            ...(chip.tz ? { tz: true } : {}),
            ...(typeof chip.tzen === 'boolean' ? { tzen: chip.tzen } : {}),
            ...(chip.strictCm0 ? { strictCm0: true } : {}),
            ...(chip.flashBase ? { flash_base: chip.flashBase, vector_table: chip.flashBase } : {}),
            ...(chipSvdXml ? { svdXml: chipSvdXml } : {}),
            ...opts, firmware, ext_devices,
        });
        const mcu = new STM32F4(emu, bindings, chip, chipSvdXml || opts.svdXml || null);
        mcu._spiSpecs.push(...(opts.spi || []));
        mcu._i2cSpecs.push(...(opts.i2c || []));
        return mcu;
    }

    // F1 factory parity: fromELF/fromBin/fromHex (firmware image + opts).
    static async fromELF(buf, opts = {}) { return STM32F4.create({ ...opts, firmware: buf }); }
    static async fromBin(buf, opts = {}) { return STM32F4.create({ ...opts, firmware: buf }); }
    static async fromHex(text, opts = {}) {
        const { flash } = parseIntelHex(text);
        if (!flash) throw new Error('fromHex: no flash image in HEX text');
        return STM32F4.create({ ...opts, firmware: flash });
    }

    // ── firmware loading (chip-sized flash image) ──
    // loadBin/loadELF size against the CHIP's flash (not the 1M F407
    // default): a 2M F429 image on a 512K F401 throws instead of silently
    // truncating. loadHex/loadELF pass the flash through the chip-sized
    // window too (RAM segments ride extraMem, sized by the parser).
    loadBin(bytes, base = FLASH_BASE) {
        const buf = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
        const flash = buildFlashImage(buf, base, this.chip.flash_size);
        this._emu.loadImage({ flash });
    }
    loadHex(text) {
        const { flash, ram } = parseIntelHex(text, this.chip.flash_size, this.chip.ram_size);
        const extraMem = [];
        if (ram) extraMem.push({ addr: RAM_BASE, data: ram });
        this._emu.loadImage({ flash: flash || new Uint8Array(0), extraMem });
    }
    loadELF(bytes) {
        const { flash, extraMem } = parseElf(bytes, this.chip.flash_size, this.chip.ram_size);
        this._emu.loadImage({ flash: flash || new Uint8Array(0), extraMem });
    }

    // ── execution ──
    // Both step the core, drain UART into usart1, then dispatch the
    // peripheral-event poll. Returns F1-shaped results.
    execute(cycles = 100000) {
        const r = this._emu.step(cycles);
        this._drainUartToUsart1();
        this._pollEvents();
        return { instCount: r.instCount, stopped: r.stopped, halted: !!r.halted };
    }
    step(cycles = 100000) {
        const r = this._emu.step(cycles);
        this._drainUartToUsart1();
        this._pollEvents();
        return { pc: r.pc, instCount: r.instCount, stopped: r.stopped, halted: !!r.halted };
    }
    _drainUartToUsart1() {
        const out = this._emu.drainUart();
        if (!out) return;
        if (typeof out === 'string') {
            for (let i = 0; i < out.length; i++) this.usart1._emit(out.charCodeAt(i));
        } else {
            for (let i = 0; i < out.length; i++) this.usart1._emit(out[i]);
        }
    }
    // ── peripheral-event dispatch (one bounded poll per execute/step) ──
    // Safe read: model reads never throw on mapped regs; guard anyway so a
    // callback can never break stepping.
    _evRead(addr) {
        try { return this._emu.read32(addr) >>> 0; } catch { return 0; }
    }
    _pollEvents() {
        const L = this._evLast, B = this._bindings, E = this._emu;
        // EXTI: PR is w1c — read pending, clear, fire per line.
        if (this.onExtiEdge) {
            const pr = this._evRead(EXTI_BASE + EXTI_PR) & 0x7FFFFF;
            if (pr) {
                try { E.write32(EXTI_BASE + EXTI_PR, pr); } catch {}
                for (let line = 0; line < 23; line++) {
                    if (pr & (1 << line)) {
                        try { this.onExtiEdge(line); } catch {}
                    }
                }
            }
        }
        // CAN TX: TSR TXOK/RQCP bits newly set since last poll. Skipped
        // for CAN-less chips (F401/F411 have no CAN silicon — the poll
        // would read benign-0 holes forever).
        if (this.onCanTx) {
            for (const can of this.chip.can) {
                const base = can === 3 ? this.chip.can3Base : CAN_BASE[can];
                if (base === undefined) continue; // no SVD seat for this node
                const tsr = this._evRead(base + 0x08);
                const newly = (tsr & 0x070707) & ~L.canTsr[can];
                L.canTsr[can] = tsr & 0x070707;
                if (newly) {
                    try { this.onCanTx(can); } catch {}
                }
            }
        }
        // CAN RX: FMP level (not edge) per FIFO; read id/len/data from the
        // mailbox (slot 0: RIR @+0x1B0, RDTR @+0x1B4, RDLR @+0x1B8,
        // RDHR @+0x1BC). 11-bit id = RIR>>21; len = RDTR&0xF. Fires while
        // FMP>0 and the mailbox changed since the last fire (guest may
        // hold the frame for many polls before RFOM-releasing it).
        if (this.onCanRx) {
            for (const can of this.chip.can) {
                const canBase = can === 3 ? this.chip.can3Base : CAN_BASE[can];
                if (canBase === undefined) continue; // no SVD seat for this node
                for (let fifo = 0; fifo < 2; fifo++) {
                    const fmp = this._evRead(canBase + 0x0C + fifo * 4) & 0x3;
                    if (fmp === 0) { L.canFmp[can][fifo] = null; continue; }
                    const slot = fifo === 0 ? 0 : 3;
                    const base = 0x1B0 + slot * 0x10;
                    const rir = this._evRead(canBase + base);
                    const rdtr = this._evRead(canBase + base + 4);
                    const rdlr = this._evRead(canBase + base + 8);
                    const rdhr = this._evRead(canBase + base + 12);
                    const key = `${rir.toString(16)}:${rdtr.toString(16)}:${rdlr.toString(16)}:${rdhr.toString(16)}`;
                    if (L.canFmp[can][fifo] === key) continue; // same frame: already fired
                    L.canFmp[can][fifo] = key;
                    const id = (rir >>> 21) & 0x7FF;
                    const len = rdtr & 0xF;
                    const data = [
                        rdlr & 0xFF, (rdlr >>> 8) & 0xFF, (rdlr >>> 16) & 0xFF, (rdlr >>> 24) & 0xFF,
                        rdhr & 0xFF, (rdhr >>> 8) & 0xFF, (rdhr >>> 16) & 0xFF, (rdhr >>> 24) & 0xFF,
                    ].slice(0, len);
                    try { this.onCanRx(can, id, len, data); } catch {}
                }
            }
        }
        // TIM update + capture: SR UIF/CCxIF newly set. UIF/CCxIF are w1c
        // on silicon — clear on dispatch so each edge fires once. Only
        // the chip's SVD-present timers are polled (F401/F411 lack
        // 6,7,12,13,14 — those addresses are benign-0 holes there).
        if (this.onTimUpdate || this.onTimCapture) {
            for (const tim of this.chip.timers) {
                const base = TIM_BASE[tim];
                if (base === undefined) continue;
                const sr = this._evRead(base + 0x10) & 0x1F;
                const last = L.timSr[tim] || 0;
                const newly = sr & ~last;
                L.timSr[tim] = sr;
                if (newly & 1) {
                    try { E.write32(base + 0x10, sr & ~1); L.timSr[tim] &= ~1; } catch {}
                    if (this.onTimUpdate) { try { this.onTimUpdate(tim); } catch {} }
                }
                if (this.onTimCapture) {
                    for (let ch = 0; ch < 4; ch++) {
                        if (newly & (2 << ch)) {
                            const ccr = this._evRead(base + 0x34 + ch * 4) & 0xFFFF;
                            try { E.write32(base + 0x10, (L.timSr[tim] &= ~(2 << ch))); } catch {}
                            try { this.onTimCapture(tim, ch, ccr); } catch {}
                        }
                    }
                }
            }
        }
        // DMA terminal-count: LISR/HISR TCIF per stream newly set.
        if (this.onDmaTc) {
            for (const ctl of [1, 2]) {
                const lisr = this._evRead(DMA_BASE[ctl]) >>> 0;
                const hisr = this._evRead(DMA_BASE[ctl] + 4) >>> 0;
                let cur = 0;
                for (let s = 0; s < 4; s++) {
                    if (lisr & (1 << (s * 6 + 4))) cur |= 1 << s;
                    if (hisr & (1 << (s * 6 + 4))) cur |= 1 << (s + 4);
                }
                const prev = L.dmaLisr[ctl] & 0xFF;
                const fresh = cur & ~prev;
                L.dmaLisr[ctl] = cur;
                for (let s = 0; s < 8; s++) {
                    if (fresh & (1 << s)) { try { this.onDmaTc(ctl, s); } catch {} }
                }
            }
        }
        // Watchdog reset: latch flags newly set (1=IWDG, 2=WWDG).
        if (this.onWdogReset) {
            let cur = 0;
            try {
                if (B && typeof B.iwdg_reset_flag === 'function' && B.iwdg_reset_flag()) cur |= 1;
                if (B && typeof B.wwdg_reset_flag === 'function' && B.wwdg_reset_flag()) cur |= 2;
            } catch {}
            const fresh = cur & ~L.wdog;
            L.wdog = cur;
            if (fresh & 1) { try { this.onWdogReset(1); } catch {} }
            if (fresh & 2) { try { this.onWdogReset(2); } catch {} }
        }
        // USB IN-complete: drain per-EP IN blobs (non-destructive when empty).
        // FS (all chips) + HS twins (F407/F429 only — the HS window is a
        // separate model instance; on F401/F411 the HS take drains empty).
        if (this.onUsbIn && B && typeof B.usb_take_in === 'function') {
            for (let ep = 0; ep < 4; ep++) {
                let blob = null;
                try { blob = B.usb_take_in(ep); } catch { blob = null; }
                if (blob && blob.length) {
                    try { this.onUsbIn(ep, Array.from(blob)); } catch {}
                }
            }
        }
        if (this.onUsbHsIn && B && typeof B.usb_hs_take_in === 'function') {
            for (let ep = 0; ep < 4; ep++) {
                let blob = null;
                try { blob = B.usb_hs_take_in(ep); } catch { blob = null; }
                if (blob && blob.length) {
                    try { this.onUsbHsIn(ep, Array.from(blob)); } catch {}
                }
            }
        }
        // ITM stimulus ports: drain queued printf bytes.
        if (this.onItmByte && B && typeof B.itm_take_port === 'function') {
            for (let port = 0; port < 32; port++) {
                let pending = 0;
                try {
                    pending = (typeof B.itm_port_pending === 'function')
                        ? B.itm_port_pending(port) : 1;
                } catch { pending = 0; }
                if (!pending) continue;
                let blob = null;
                try { blob = B.itm_take_port(port); } catch { blob = null; }
                if (blob && blob.length) {
                    for (const b of blob) { try { this.onItmByte(port, b & 0xFF); } catch {} }
                }
            }
        }
        // FSMC bank taps: drain access events (needs fsmcDevices at create).
        if (this.onFsmcAccess && typeof E.takeFsmcEvents === 'function') {
            for (let bank = 0; bank < 4; bank++) {
                let ev = null;
                try { ev = E.takeFsmcEvents(bank); } catch { ev = null; }
                if (!ev || !ev.length) continue;
                for (let i = 0; i + 1 < ev.length; i += 2) {
                    const hdr = ev[i] >>> 0, val = ev[i + 1] >>> 0;
                    const write = (hdr & 0x80000000) !== 0;
                    const off = hdr & 0x7FFFFFFF;
                    try { this.onFsmcAccess(bank, off, write, 4, val); } catch {}
                }
            }
        }
        // ADC conversion-done: SR EOC (bit1) / JEOC (bit2) newly set per
        // ADC. SR reads are NON-consuming for result flags (only STRT/JSTRT
        // strobes clear on SR read), so the poll never eats a sample; the
        // value is peeked from DR (a DR read WOULD consume EOC, so the poll
        // must not do it — the guest's own DR read completes the cycle).
        // ADC1/2/3 exist on all four chips (SVD census).
        // GUEST-PACED LIMIT (documented, not a bug): single-shot firmware
        // (adc_demo) consumes EOC via its own DR read between polls, so a
        // coarse execute() cadence may never observe EOC set — the callback
        // fires when the poll lands inside the EOC window (CONT mode,
        // injected group, or fine steps). Continuous/DMA firmware always
        // reports.
        if (this.onAdcDone) {
            for (const adc of [1, 2, 3]) {
                const sr = this._evRead(ADC_BASE[adc]) & 0x27;
                const last = L.adcSr[adc] || 0;
                const newly = sr & ~last;
                L.adcSr[adc] = sr;
                if (newly & (1 << 1)) {
                    const val = this._evRead(ADC_BASE[adc] + 0x4C) & 0xFFFF;
                    try { this.onAdcDone(adc, this._adcChan(adc), val); } catch {}
                }
                if (newly & (1 << 2)) {
                    const val = this._evRead(ADC_BASE[adc] + 0x4C) & 0xFFFF;
                    try { this.onAdcDone(adc, this._adcChan(adc) | 0x100, val); } catch {}
                }
            }
        }
        // DAC output write: DOR1/DOR2 newly changed (DOR readback IS the
        // pin value — no analog layer exists). Gated on DAC silicon
        // (F401/F411: DOR reads benign-0, never changes, never fires).
        if (this.onDacWrite && this.chip.dac) {
            for (let ch = 1; ch <= 2; ch++) {
                const dor = this._evRead(DAC_BASE + (ch === 1 ? 0x2C : 0x30)) & 0xFFF;
                if (L.dacDor[ch - 1] === null) { L.dacDor[ch - 1] = dor; continue; }
                if (dor !== L.dacDor[ch - 1]) {
                    L.dacDor[ch - 1] = dor;
                    try { this.onDacWrite(ch, dor); } catch {}
                }
            }
        }
        // CRC result: DR newly changed (a DR write accumulates; a CR reset
        // returns it to 0xFFFFFFFF — both are observable edges).
        if (this.onCrcResult) {
            const dr = this._evRead(CRC_BASE) >>> 0;
            if (L.crcDr !== null && dr !== L.crcDr) {
                try { this.onCrcResult(dr); } catch {}
            }
            L.crcDr = dr;
        }
        // RTC alarm: ISR ALRAF/ALRBF/WUTF/TSF newly set (which 0=A, 1=B,
        // 2=wakeup, 3=timestamp). ISR reads are non-consuming (the write
        // path stores), so the poll never clears a flag.
        if (this.onRtcAlarm) {
            const isr = this._evRead(RTC_BASE + 0x0C);
            const newly = isr & ~L.rtcIsr;
            L.rtcIsr = isr;
            if (newly & (1 << 8)) { try { this.onRtcAlarm(0); } catch {} }
            if (newly & (1 << 9)) { try { this.onRtcAlarm(1); } catch {} }
            if (newly & (1 << 10)) { try { this.onRtcAlarm(2); } catch {} }
            if (newly & (1 << 11)) { try { this.onRtcAlarm(3); } catch {} }
        }
        // I2C SMBus ALERT: SR1 SMBALERT (bit15) newly set per bus. The
        // harness arms it via i2c_arm_smbus_alert (the peer pulling SMBA).
        if (this.onI2cAlert) {
            for (const ch of [1, 2, 3]) {
                const sr1 = this._evRead(I2C_BASE[ch] + 0x14);
                const alert = (sr1 >>> 15) & 1;
                const last = (L.i2cSr1[ch] >>> 15) & 1;
                L.i2cSr1[ch] = sr1;
                if (alert && !last) { try { this.onI2cAlert(ch, true); } catch {} }
                else if (!alert && last) { try { this.onI2cAlert(ch, false); } catch {} }
            }
        }
    }
    // ADC regular-sequence channel for the onAdcDone report: SQR3 SQ1
    // (bits 4:0, the first conversion in the sequence).
    _adcChan(adc) {
        try { return (this._emu.read32(ADC_BASE[adc] + 0x34) >>> 0) & 0x1F; }
        catch { return 0; }
    }
    // F1 `uartRx(byte)` / `uartOutput` USART1 shortcuts.
    uartRx(byte) { this.usart1.sendData([byte & 0xFF]); return true; }
    get uartOutput() {
        let s = '';
        for (const b of this.usart1._buf) s += String.fromCharCode(b);
        return s;
    }
    // Pure-JS map-symbol helpers (F1 setSymbols/resolveSymbol parity for
    // the symbols parseMap already provides; no model symbol table on F4).
    setSymbols(mapText) {
        this._symbols = parseMap(mapText);
        return this._symbols.length;
    }
    resolveSymbol(pc) {
        const syms = this._symbols || [];
        let best = null;
        for (const s of syms) {
            if (s.addr <= pc && (!best || s.addr > best.addr)) best = s;
        }
        if (!best) return null;
        const off = (pc - best.addr) >>> 0;
        return off ? `${best.name}+0x${off.toString(16)}` : best.name;
    }

    // ── DMA controller (Wokwi/OpenHW/Velxio integration) ──
    // Full controller view — see the DMAController class above.
    dmaController(ctl = 1) { return new DMAController(this, ctl); }

    // ── ETH: TX tap + RX inject (netsim/gateway/pcap path) ──
    // TX leaves the guest through the DMA descriptors; the model raises a
    // TX poll and the driver (emulator.js wProcessEth) captures the frame
    // and calls the create-time onTx(frame, meta). There is no post-create
    // TX hook — register onTx in create() opts (it passes through to
    // createEmulator). RX enters via injectFrame (the wire): netsim replies,
    // gateway frames, or pcap replay all land in the driver's RX queue and
    // are delivered head-only with FS+LS status at the next poll.
    ethInject(frame) {
        this._emu.injectFrame(frame);
    }

    // ── ADC: live channel injection (anytime, no init constraint) ──
    // The model keeps a global override table (unlike the SPI/I2C taps);
    // without an override the channel reads the synthetic default
    // (16/17 = temp/Vref, 18 = Vbat, else pseudo-random). Verified by the
    // Potentiometer component + site/test_component_adc.mjs.
    setAdcChannel(peripheral, channel, value) {
        this._bindings.adc_set_channel_value(peripheral, channel, value);
    }
    clearAdcChannel(peripheral, channel) {
        this._bindings.adc_clear_channel_value(peripheral, channel);
    }
    // Drain ADC samples staged by EOC-triggered DMA requests (CR2 DMA bit).
    takeAdcDma() {
        try { return Array.from(this._bindings.adc_take_dma()); }
        catch { return []; }
    }

    // ── CAN: host-side frame injection (anytime) ──
    // Standard 11-bit frames; gated on chip CAN silicon (F401/F411 throw
    // a useful error instead of sinking into a benign-0 hole).
    canInject(id, dlc, data) {
        if (!this.chip.can.length) {
            throw new Error(`canInject: ${this.chip.key} has no CAN silicon (SVD census)`);
        }
        this._emu.canInject(id & 0x7FF, dlc & 0xF, data);
    }
    canInjectFd(id, data, brs = false) {
        if (!this.chip.can.length) {
            throw new Error(`canInjectFd: ${this.chip.key} has no CAN silicon (SVD census)`);
        }
        this._bindings.can_inject_fd(id >>> 0, new Uint8Array(data), !!brs);
    }

    // ── TIM: edge injection + PWM readback (anytime) ──
    // The emulator has no external signal source, so a TIx edge is a host
    // call (mirrors the model export; firmware polls CCR like tim_capture_demo).
    timInjectCapture(timer, ch) {
        if (!this.chip.timers.includes(timer | 0)) {
            throw new Error(`timInjectCapture: TIM${timer} absent on ${this.chip.key} (SVD census)`);
        }
        this._emu.timInjectCapture(`TIM${timer | 0}`, ch & 0x3);
    }
    // PWM pulse width in µs for timer/channel at a clock rate (model probe;
    // pass the timer clock, e.g. 84e6 for APB1 — same basis as Pwm).
    timPwmPulseUs(timer, ch, clockHz) {
        if (!this.chip.timers.includes(timer | 0)) {
            throw new Error(`timPwmPulseUs: TIM${timer} absent on ${this.chip.key} (SVD census)`);
        }
        return this._bindings.tim_pwm_pulse_us(`TIM${timer}`, ch, clockHz);
    }
    // Complementary (OCxN) pulse width in µs — dead-time-shaped by the
    // model (the same DT/MOE shaping Pwm.duty/dutyN in components.js and
    // the OCx/OCxN GPIO IDR pin levels now apply). Guarded for older
    // bundles without the export (returns 0).
    timPwmPulseUsN(timer, ch, clockHz) {
        if (!this.chip.timers.includes(timer | 0)) {
            throw new Error(`timPwmPulseUsN: TIM${timer} absent on ${this.chip.key} (SVD census)`);
        }
        return this._bindings.tim_pwm_pulse_us_n ? this._bindings.tim_pwm_pulse_us_n(`TIM${timer}`, ch, clockHz) : 0;
    }
    timOcMode(timer, ch) {
        if (!this.chip.timers.includes(timer | 0)) {
            throw new Error(`timOcMode: TIM${timer} absent on ${this.chip.key} (SVD census)`);
        }
        return this._bindings.tim_oc_mode(`TIM${timer}`, ch);
    }
    timMoe(timer) {
        if (!this.chip.timers.includes(timer | 0)) return false;
        try { return !!this._bindings.tim_moe(`TIM${timer}`); } catch { return false; }
    }
    // Quadrature-encoder step (host TI edge; no-op outside encoder modes
    // 1-3 in the model) + break-input drive + encoder/TIM presence gates.
    timEncoderStep(timer, ti, rising) {
        if (!this.chip.timers.includes(timer | 0)) {
            throw new Error(`timEncoderStep: TIM${timer} absent on ${this.chip.key} (SVD census)`);
        }
        try { this._bindings.tim_encoder_step(`TIM${timer}`, ti >>> 0, !!rising); } catch {}
    }
    timBreakInput(timer, asserted) {
        if (!this.chip.timers.includes(timer | 0)) return;
        try { this._bindings.tim_break_input(`TIM${timer}`, !!asserted); } catch {}
    }

    // ── DAC: hardware trigger + underrun (anytime) ──
    // Gated on chip DAC silicon (F401/F411 throw instead of sinking).
    dacTrigger(ch, src, dmaStaged = false) {
        if (!this.chip.dac) {
            throw new Error(`dacTrigger: ${this.chip.key} has no DAC silicon (SVD census)`);
        }
        this._bindings.dac_hw_trigger(ch, src, !!dmaStaged);
    }
    dacUnderrun(ch) {
        if (!this.chip.dac) return false;
        try { return !!this._bindings.dac_underrun(ch); } catch { return false; }
    }

    // ── Fault / model-harness methods (Wokwi fault-injection parity) ──
    // Every method below mirrors a wasm harness export 1:1 (same name,
    // same args). They drive the MODEL's fault arms directly — no guest
    // cooperation needed — so a platform can script wire faults, peer
    // faults, and clock failures exactly like the Rust unit tests do.
    // UART wire: CTS peer, framing/parity faults, idle line, LIN break,
    // TX-break state.
    uartSetCts(base, asserted) { this._bindings.uart_set_cts(base >>> 0, !!asserted); }
    uartFaultRx(base, fe, pe) { this._bindings.uart_fault_rx(base >>> 0, !!fe, !!pe); }
    uartIdle(base) { try { this._bindings.uart_idle(base >>> 0); } catch {} }
    uartLinBreak(base) { try { this._bindings.uart_lin_break(base >>> 0); } catch {} }
    uartBreakPending(base) {
        try { return !!this._bindings.uart_break_pending(base >>> 0); } catch { return false; }
    }
    uartTxLen(base) {
        try { return this._bindings.uart_tx_len(base >>> 0) >>> 0; } catch { return 0; }
    }
    uartMuted(base) {
        try { return !!this._bindings.uart_muted(base >>> 0); } catch { return false; }
    }
    // SPI peer faults: CRC corruption on next CRCNEXT, NSS-fault MODF.
    spiFaultCrc(base) { try { this._bindings.spi_fault_crc(base >>> 0); } catch {} }
    spiFaultModf(base) { try { this._bindings.spi_fault_modf(base >>> 0); } catch {} }
    // SPI slave harness (MSTR=0 firmware): NSS drive, SCK clock, gate read.
    spiSlaveSelect(base, asserted) { try { this._bindings.spi_slave_select(base >>> 0, !!asserted); } catch {} }
    spiSlaveClock(base, mosi) {
        try { return this._bindings.spi_slave_clock(base >>> 0, mosi >>> 0) >>> 0; }
        catch { return 0xFF; }
    }
    spiSlaveGate(base) {
        try { return !!this._bindings.spi_slave_gate(base >>> 0); } catch { return false; }
    }
    // I2C peer faults: arbitration loss, SMBus ALERT arm (the peer pulling
    // SMBA — pairs with the onI2cAlert poll). Slave-harness trio drives an
    // I2C SLAVE-mode guest (OAR match → ADDR → DR flow) from the host.
    i2cArmArbLoss(base) { try { this._bindings.i2c_arm_arb_loss(base >>> 0); } catch {} }
    i2cArmSmbusAlert(base, addr) { try { this._bindings.i2c_arm_smbus_alert(base >>> 0, addr & 0x7F); } catch {} }
    i2cSlaveAddress(base, addr, isRead) {
        try { return !!this._bindings.i2c_slave_address(base >>> 0, addr & 0xFF, !!isRead); }
        catch { return false; }
    }
    i2cSlaveWrite(base, byte) { try { this._bindings.i2c_slave_write(base >>> 0, byte & 0xFF); } catch {} }
    i2cSlaveRead(base) {
        try { return this._bindings.i2c_slave_read(base >>> 0) & 0xFF; } catch { return 0xFF; }
    }
    i2cSlaveStop(base) { try { this._bindings.i2c_slave_stop(base >>> 0); } catch {} }
    i2cSlaveStatus(base) {
        try { return this._bindings.i2c_slave_status(base >>> 0) >>> 0; } catch { return 0; }
    }
    // SDIO peer: data-CRC corruption on the next block transfer.
    sdioFaultDataCrc() { try { this._bindings.sdio_fault_data_crc(); } catch {} }
    // RCC clock-tree failure: kill a source mask, HSI fallback observable
    // (pairs with RCC ready-bit polling, not an event).
    rccInjectFailure(srcMask, dead) { try { this._bindings.rcc_inject_failure(srcMask >>> 0, !!dead); } catch {} }
    // FLASH readout protection level (OPTION byte, OPTLOCK-respecting).
    flashRdpLevel() {
        try { return this._bindings.flash_rdp_level() >>> 0; } catch { return 0; }
    }
    flashSetRdp(levelByte) { try { this._bindings.flash_set_rdp(levelByte & 0xFF); } catch {} }
    // RNG host entropy: seed the pool (FIFO, one word per regen), read depth.
    rngSeedEntropy(words) {
        try { this._bindings.rng_seed_entropy(new Uint32Array(words)); } catch {}
    }
    rngEntropyAvail() {
        try { return this._bindings.rng_entropy_avail() >>> 0; } catch { return 0; }
    }
    // RTC host pins: tamper level (TAFCR-gated physics) + timestamp event
    // (captures TR/DR/SSR, latches TSF — pairs with the onRtcAlarm poll).
    rtcTamperPin(level) { try { this._bindings.rtc_tamper_pin(!!level); } catch {} }
    rtcTimestamp() { try { this._bindings.rtc_timestamp(); } catch {} }
    // NVIC software trigger (STIR-gated) + pending query.
    setIntrPending(irq) { try { this._bindings.set_intr_pending(irq | 0); } catch {} }
    hasPendingInterrupt() {
        try { return !!this._bindings.has_pending_interrupt(); } catch { return false; }
    }

    // ── I2S audio capture drain (anytime) ──
    // DR writes by the guest land in the model capture FIFO; the speaker
    // device (ext_devices.speaker) drains it per step, but a platform can
    // also drain directly here (returns Float32 samples).
    takeSpeakerSamples() {
        try { return this._emu.takeSpeakerSamples(); }
        catch { return new Float32Array(0); }
    }

    // ── USB OTG_FS host calls (anytime; harness-driven like the model) ──
    // SETUP/OUT inject into EP0/endpoints; takeIn drains device-to-host IN
    // blobs; reset/enumerated drive the device state machine. HS twins
    // (F407/F429-only window) mirror the same calls on the HS instance.
    usbInjectSetup(bytes) {
        return !!this._bindings.usb_inject_setup(new Uint8Array(bytes));
    }
    usbInjectOut(ep, bytes) {
        return !!this._bindings.usb_inject_out(ep, new Uint8Array(bytes));
    }
    usbTakeIn(ep) {
        try { return Array.from(this._bindings.usb_take_in(ep)); }
        catch { return []; }
    }
    usbReset() { try { this._bindings.usb_reset(); } catch {} }
    usbEnumerated() { try { this._bindings.usb_enumerated(); } catch {} }
    usbHsInjectSetup(bytes) {
        return !!this._bindings.usb_hs_inject_setup(new Uint8Array(bytes));
    }
    usbHsInjectOut(ep, bytes) {
        return !!this._bindings.usb_hs_inject_out(ep, new Uint8Array(bytes));
    }
    usbHsTakeIn(ep) {
        try { return Array.from(this._bindings.usb_hs_take_in(ep)); }
        catch { return []; }
    }
    usbHsReset() { try { this._bindings.usb_hs_reset(); } catch {} }
    usbHsEnumerated() { try { this._bindings.usb_hs_enumerated(); } catch {} }

    // ── ITM stimulus drain (anytime) ──
    // Port 0 sinks to the UART console in the model; ports 1-31 queue
    // per-port streams. takeItm drains one port (empty when idle).
    takeItm(port) {
        try { return Array.from(this._bindings.itm_take_port(port)); }
        catch { return []; }
    }
    itmPending(port) {
        try { return this._bindings.itm_port_pending(port) >>> 0; }
        catch { return 0; }
    }

    // ── FSMC bank taps (needs ext_devices.fsmcDevices at create) ──
    // Same create-time rule as SPI/I2C (Fsmc binds banks once at
    // construction). takeFsmc drains access events; pushFsmc answers reads.
    takeFsmc(bank) {
        try { return Array.from(this._emu.takeFsmcEvents(bank)); }
        catch { return []; }
    }
    pushFsmc(bank, values) {
        try { this._emu.pushFsmcData(bank, values); } catch {}
    }

    // ── I2C register-file devices (DS3231 RTC style, anytime) ──
    // The file must be registered at create via ext_devices.regfile (or
    // the ext_devices.rtc shorthand, which also enables emu.rtc decode).
    // After that, get/set run any time (the RTC panel reads live).
    regfileGet(peripheral, offset) {
        return this._bindings.i2c_regfile_get(peripheral, offset);
    }
    regfileSet(peripheral, offset, value) {
        this._bindings.i2c_regfile_set(peripheral, offset, value & 0xFF);
    }

    // ── Live device views (same handles the browser panels read) ──
    // Null unless the matching ext_devices entry enabled the device at
    // create. oled/tft/rtc/buzzer decode in emulator.js; camera feeds the
    // DCMI sensor (feed anytime, stop/start the ext_devices.camera source).
    get oled() { return this._emu.oled; }
    get tft() { return this._emu.tft; }
    get rtc() { return this._emu.rtc; }
    get buzzer() { return this._emu.buzzer; }
    get camera() { return this._emu.camera; }

    // ── Scope probes (read-only model state for platform telemetry) ──
    // Every probe below mirrors a wasm export 1:1 (same name, same args).
    // They read MODEL state directly — no guest cooperation, no stepping
    // side effects — so a platform can sample clocks, link, FIFOs, and
    // frame counters at display refresh rate.
    adcDualLatched() {
        try { return !!this._bindings.adc_dual_latched(); } catch { return false; }
    }
    ethPpsCount() {
        try { return this._bindings.eth_pps_count() >>> 0; } catch { return 0; }
    }
    ethPpsLevel() {
        try { return !!this._bindings.eth_pps_level(); } catch { return false; }
    }
    ethLinkUp() {
        try { return !!this._bindings.eth_link_up(); } catch { return false; }
    }
    ethSetLink(up) { try { this._bindings.eth_set_link(!!up); } catch {} }
    ltdcScanline() {
        if (!this.chip.ltdc) return 0;
        try { return this._bindings.ltdc_get_scanline() >>> 0; } catch { return 0; }
    }
    ltdcFrameCount() {
        if (!this.chip.ltdc) return 0;
        try { return this._bindings.ltdc_get_frame_count() >>> 0; } catch { return 0; }
    }
    audioRemaining() {
        try { return this._bindings.audio_source_remaining() >>> 0; } catch { return 0; }
    }
    audioClear() { try { this._bindings.audio_clear(); } catch {} }
    dcmiSync(vsync, hsync, pclkDiv) {
        try { this._bindings.dcmi_set_sync(!!vsync, !!hsync, pclkDiv >>> 0); } catch {}
    }
    qspiMmapLive() {
        try { return !!this._bindings.qspi_mmap_live(); } catch { return false; }
    }
    qspiMmapRead(offset) {
        try { return this._bindings.qspi_mmap_read(offset >>> 0) >>> 0; } catch { return 0; }
    }
    sdioBusWidth() {
        try { return this._bindings.sdio_bus_width() >>> 0; } catch { return 0; }
    }
    sdioCardBlocks() {
        try { return this._bindings.sdio_card_blocks() >>> 0; } catch { return 0; }
    }
    sdioReadBlock(block) {
        try { return Array.from(this._bindings.sdio_read_block(block >>> 0)); }
        catch { return []; }
    }
    // ── Peripheral-domain helpers (model state + harness, grouped by bus) ──
    // Thin 1:1 mirrors of the wasm exports platforms actually poll in a
    // frame loop or drive from test harnesses. Gated on chip silicon where
    // the SVD census says the block is absent (reads would be benign-0).
    // ETH link + wire status (all ETH exports need a live MAC; F401/F411
    // have no ETH silicon — return inert defaults there, never throw,
    // because link polling runs unconditionally in platform loops).
    ethMacAddr() {
        try { return this._bindings.eth_station_addr(); } catch { return 0n; }
    }
    ethTxDeferred() {
        try { return !!this._bindings.eth_tx_deferred(); } catch { return false; }
    }
    ethCollisionArmed() { // one-shot: true = a collision is armed for next TX
        try { return !!this._bindings.eth_take_collision(); } catch { return false; }
    }
    ethArmCollision() { try { this._bindings.eth_arm_collision(); } catch {} }
    ethPauseTx() {
        try { return this._bindings.eth_take_pause_tx() >>> 0; } catch { return 0; }
    }
    ethBackoffSlots(attempt, seed) {
        try { return this._bindings.eth_backoff_slots(attempt >>> 0, seed >>> 0) >>> 0; }
        catch { return 0; }
    }
    // DMA2D jobs (F429 only — chip.dma2d gate): take staged job, blend/
    // convert pixels, mark done. The driver loop in emulator.js does this
    // per step; platforms driving DMA2D manually use the same three calls.
    dma2dTakeJob() {
        if (!this.chip.dma2d) return [];
        try { return Array.from(this._bindings.dma2d_take_job()); } catch { return []; }
    }
    dma2dJobDone() { try { this._bindings.dma2d_job_done(); } catch {} }
    dma2dFifoThreshold(dma, stream) { // mirror of dma_stream_fifo_threshold
        try { return this._bindings.dma_stream_fifo_threshold(dma, stream) >>> 0; }
        catch { return 0; }
    }
    dmaStreamCt(dma, stream) {
        try { return !!this._bindings.dma_stream_ct(dma, stream); } catch { return false; }
    }
    dmaStreamFeif(dma, stream) {
        try { return !!this._bindings.dma_stream_feif(dma, stream); } catch { return false; }
    }
    // FSMC NAND backend (create-time ext_devices.fsmcDevices for the tap;
    // the NAND image binds here): erase + bind.
    fsmcBindNand(bank, size) { try { this._bindings.fsmc_bind_nand(bank >>> 0, size >>> 0); } catch {} }
    fsmcNandErase(bank, offset, len) {
        try { this._bindings.fsmc_nand_erase(bank >>> 0, offset >>> 0, len >>> 0); } catch {}
    }
    // CPU trace + FPU file (debugger pokes; Dd aliases S(2d)/S(2d+1)).
    traceStart() { try { this._emu.traceStart(); } catch {} }
    traceStop() { try { this._emu.traceStop(); } catch {} }
    takeTrace() { try { return Array.from(this._emu.takeTrace()); } catch { return []; } }
    getFpuState() { try { return this._emu.getFpuState(); } catch { return null; } }
    setSreg(i, v) { try { this._emu.setSreg(i >>> 0, v >>> 0); } catch {} }
    setFpscr(v) { try { this._emu.setFpscr(v >>> 0); } catch {} }
    // Watchdog + MPU fault state (complements the onWdogReset poll).
    wdogRequested() {
        try { return !!this._bindings.is_watchdog_reset_requested(); } catch { return false; }
    }
    wdogClearFlags() { try { this._bindings.clear_watchdog_reset_flags(); } catch {} }
    wdogIwdgFlag() {
        try { return !!this._bindings.iwdg_reset_flag(); } catch { return false; }
    }
    wdogWwdgFlag() {
        try { return !!this._bindings.wwdg_reset_flag(); } catch { return false; }
    }
    flashProgramming() {
        try { return !!this._bindings.flash_is_programming(); } catch { return false; }
    }
    // ── Protocol helpers (USB status/VBUS, UART LIN/SMARTCARD/IrDA,
    // CAN error + FD window) ──
    // Status reads platforms poll around usbInject*/usbTakeIn; VBUS +
    // frame counters for link-state widgets; CAN error injection + FD
    // payload window for bus test harnesses.
    usbInStatus(ep) {
        try { return this._bindings.usb_in_status(ep) >>> 0; } catch { return 0; }
    }
    usbOutStatus(ep) {
        try { return this._bindings.usb_out_status(ep) >>> 0; } catch { return 0; }
    }
    usbHsInStatus(ep) {
        try { return this._bindings.usb_hs_in_status(ep) >>> 0; } catch { return 0; }
    }
    usbHsOutStatus(ep) {
        try { return this._bindings.usb_hs_out_status(ep) >>> 0; } catch { return 0; }
    }
    usbSetVbus(present) { try { this._bindings.usb_set_vbus(!!present); } catch {} }
    usbHsSetVbus(present) { try { this._bindings.usb_hs_set_vbus(!!present); } catch {} }
    usbFrame() {
        try { return this._bindings.usb_uframe() >>> 0; } catch { return 0; }
    }
    usbHsFrame() {
        try { return this._bindings.usb_hs_uframe() >>> 0; } catch { return 0; }
    }
    usbUlpiRate() {
        try { return this._bindings.usb_ulpi_rate() >>> 0; } catch { return 0; }
    }
    usbHsUlpiRate() {
        try { return this._bindings.usb_hs_ulpi_rate() >>> 0; } catch { return 0; }
    }
    usbDmaProgress(ep) {
        try { return this._bindings.usb_dma_progress(ep); } catch { return 0n; }
    }
    uartBreakTx(base) { try { this._bindings.uart_break_tx(base >>> 0); } catch {} }
    uartIrdaRx(base, byte, lowPower = false) {
        try { this._bindings.uart_irda_rx(base >>> 0, byte & 0xFF, !!lowPower); } catch {}
    }
    uartIrdaTxClass(base) {
        try { return this._bindings.uart_irda_tx_class(base >>> 0) >>> 0; } catch { return 0; }
    }
    uartSmartcardNack(base) { try { this._bindings.uart_sc_nack(base >>> 0); } catch {} }
    uartSmartcardRetries(base) {
        try { return this._bindings.uart_sc_retries(base >>> 0) >>> 0; } catch { return 0; }
    }
    canNoteError(base, lec, recover = false) {
        if (!this.chip.can.length) return;
        try { this._bindings.can_note_error(base >>> 0, lec & 0x7, !!recover); } catch {}
    }
    canFdLen(base, fifo, slot) {
        if (!this.chip.can.length) return 0;
        try { return this._bindings.can_fd_len(base >>> 0, fifo >>> 0, slot >>> 0) >>> 0; }
        catch { return 0; }
    }
    canFdByte(base, fifo, slot, idx) {
        if (!this.chip.can.length) return 0;
        try { return this._bindings.can_fd_byte(base >>> 0, fifo >>> 0, slot >>> 0, idx >>> 0) & 0xFF; }
        catch { return 0; }
    }
    canFdCost(base, fd, brs, payloadBytes) {
        if (!this.chip.can.length) return 0n;
        try { return BigInt(this._bindings.can_fd_cost(base >>> 0, !!fd, !!brs, payloadBytes >>> 0)); }
        catch { return 0n; }
    }
    i2cPec(base) {
        try { return this._bindings.i2c_pec(base >>> 0) & 0xFF; } catch { return 0; }
    }
    spiFlashDebug(peripheral) {
        try { return Array.from(this._bindings.spi_flash_debug(peripheral)); }
        catch { return []; }
    }
    sdioCardIrq(set) { try { this._bindings.sdio_card_irq(!!set); } catch {} }
    rtcTamper() { try { this._bindings.rtc_tamper(); } catch {} }
    audioLoadWav(bytes) { try { this._bindings.audio_load_wav(new Uint8Array(bytes)); } catch {} }
    ltdcClutEntry(layer, idx) {
        if (!this.chip.ltdc) return 0;
        try { return this._bindings.ltdc_clut_entry(layer >>> 0, idx >>> 0) >>> 0; }
        catch { return 0; }
    }
    ltdcLutPixel(layer, pf, byte) {
        // NOTE: the model resolves through the CLUT with a black default —
        // unprogrammed entries read 0xFF000000 (opaque black), NOT 0.
        if (!this.chip.ltdc) return 0;
        try { return this._bindings.ltdc_lut_pixel(layer >>> 0, pf >>> 0, byte & 0xFF) >>> 0; }
        catch { return 0; }
    }

    // ── engine access ──
    read32(addr) { return this._emu.read32(addr); }
    write32(addr, val) { return this._emu.write32(addr, val); }
    memRead32(addr) { return this._emu.read32(addr); }
    memWriteBytes(addr, bytes) {
        const arr = bytes instanceof Uint8Array ? bytes : Uint8Array.from(bytes);
        // Probe-style write (F1 memWriteBytes parity): the wuc shim owns
        // cpu.mem_write (bypasses flash protection + MPU, like a probe).
        // wuc.mem_write enforces the mapped-range check — out-of-range
        // throws, same as the edge-case contract.
        const wuc = this._emu.uc;
        if (wuc && typeof wuc.mem_write === 'function') {
            wuc.mem_write(addr >>> 0, arr);
            return;
        }
        for (let i = 0; i < arr.length; i++) {
            const w = addr & ~3, off = addr & 3;
            let word = 0;
            try { word = this._emu.read32(w) >>> 0; } catch { word = 0xFFFFFFFF; }
            const sh = off * 8;
            word = ((word & ~(0xFF << sh)) | ((arr[i] & 0xFF) << sh)) >>> 0;
            this._emu.write32(w, word);
        }
    }
    periphRead(addr, width) {
        void width;
        return this._emu.read32(addr);
    }
    periphWrite(addr, width, value) {
        void width;
        return this._emu.write32(addr, value);
    }
    getRegisters() { return this._emu.getRegisters(); }
    getPc() { return this._emu.getRegisters().PC; }
    getSp() { return this._emu.getRegisters().SP; }
    faultInfo() {
        if (typeof this._emu.faultInfo === 'function') return this._emu.faultInfo();
        return null;
    }
    takeFault() {
        const f = this.faultInfo();
        return f ? [f.pc >>> 0, 0] : null;
    }
    // ── F1 debug-port parity (live fabric — see header) ──
    // Real halt/step/breakpoint/watchpoint control against the live
    // core (model-side fabric in debug_fabric.rs; the DP itself is
    // host-facing, never MMIO — silicon SWD pins have no host here).
    // Halt freezes PC/regs at an instruction boundary; breakpoints
    // halt BEFORE the instruction at the address (resume steps over);
    // watchpoints halt after the accessing instruction; guest-
    // programmed FPB comparators (0xE0002000) feed the same list.
    // AP fabric beyond AP0 stays empty (documented subset).
    swdHalted() {
        return typeof this._emu.debugHalted === 'function' ? this._emu.debugHalted() : false;
    }
    swdHalt() {
        if (typeof this._emu.debugHalt === 'function') this._emu.debugHalt();
    }
    swdResume() {
        if (typeof this._emu.debugRun === 'function') this._emu.debugRun();
    }
    swdStep() {
        return typeof this._emu.debugStep === 'function' ? this._emu.debugStep() : 0;
    }
    swdAddBreakpoint(addr) {
        return typeof this._emu.debugSetBreakpoint === 'function' ? this._emu.debugSetBreakpoint(addr) : -1;
    }
    swdRemoveBreakpoint(slot) {
        return typeof this._emu.debugClearBreakpoint === 'function' ? this._emu.debugClearBreakpoint(slot) : false;
    }
    swdAddWatch(kind, addr, len) {
        // kind: 1/'read'/'r', 2/'write'/'w', 3/'both'/'rw' (0 = both).
        let k = 3;
        if (typeof kind === 'number') k = kind & 3;
        else if (typeof kind === 'string') {
            const s = kind.toLowerCase();
            if (s === 'read' || s === 'r') k = 1;
            else if (s === 'write' || s === 'w') k = 2;
        }
        return typeof this._emu.debugSetWatchpoint === 'function' ? this._emu.debugSetWatchpoint(k, addr, len) : -1;
    }
    swdRemoveWatch(slot) {
        if (typeof this._emu.debugClearWatchpoint === 'function') this._emu.debugClearWatchpoint(slot);
    }
    swdTakeTrip() {
        const flat = typeof this._emu.debugTakeTrips === 'function' ? this._emu.debugTakeTrips() : [];
        const out = [];
        for (let i = 0; i + 2 < flat.length; i += 3) {
            const code = flat[i] >>> 0;
            out.push({
                code,
                kind: (code === 1 || code === 2) ? 'breakpoint' : 'watchpoint',
                source: code === 2 ? 'fpb' : (code === 1 ? 'host' : 'watch'),
                addr: flat[i + 1] >>> 0,
                pc: flat[i + 2] >>> 0,
            });
        }
        return out;
    }
    swdDpRead(addr) {
        return typeof this._emu.swdDpRead === 'function' ? this._emu.swdDpRead(addr) : 0;
    }
    swdDpWrite(addr, value) {
        if (typeof this._emu.swdDpWrite === 'function') this._emu.swdDpWrite(addr, value);
    }
    swdApRead(bank, reg) {
        return typeof this._emu.swdApRead === 'function' ? this._emu.swdApRead(bank, reg) : 0;
    }
    swdApWrite(bank, reg, value) {
        if (typeof this._emu.swdApWrite === 'function') this._emu.swdApWrite(bank, reg, value);
    }
    // DCRSR-style core register access (0-12, 13 SP, 14 LR, 15 PC, 16 xPSR).
    swdRegRead(idx) {
        const r = this._emu.getRegisters();
        if (idx >= 0 && idx <= 12) return r[`R${idx}`] >>> 0;
        if (idx === 13) return r.SP >>> 0;
        if (idx === 14) return r.LR >>> 0;
        if (idx === 15) return r.PC >>> 0;
        if (idx === 16) return r.XPSR >>> 0;
        return 0;
    }
    // DCRSR-style write: lands only while halted (silicon rule),
    // returns true when applied. idx 0-12, 13 SP, 14 LR, 15 PC, 16 xPSR.
    swdRegWrite(idx, value) {
        return typeof this._emu.swdRegWrite === 'function' ? this._emu.swdRegWrite(idx, value) : false;
    }
    jtagReset() { /* no TAP state machine on the F4 model (DP is host-facing) */ }
    jtagIr(ir) { void ir; }
    jtagIdcode() { return this._evRead(0xE0042000) >>> 0; }
    // JTAG DP/AP mapped onto the same host-facing DP register set
    // (addr = DP byte offset; AP via the AP0 subset).
    jtagDp(addr, rnw, wdata) {
        if (rnw) return this.swdDpRead(addr);
        this.swdDpWrite(addr, wdata);
        return 0;
    }
    jtagAp(bank, reg, rnw, wdata) {
        if (rnw) return this.swdApRead(bank, reg);
        this.swdApWrite(bank, reg, wdata);
        return 0;
    }
    _ensureWatchpoints() {
        if (!this._watchpoints) this._watchpoints = [];
        return this._watchpoints;
    }
    // F1 `addJsPeripheral(base, size, read, write)` parity: F4 has no
    // model-side MMIO hook table, so this is a JS-side shim — reads/writes
    // go through periphRead/periphWrite only when the guest has no mapping
    // there is no mapping check available, so the shim records the region
    // and exposes jsPeripheralRead/Write helpers the platform calls
    // explicitly. Documented as a shim (not silicon).
    addJsPeripheral(base, size, read, write) {
        const list = this._ensureWatchpoints();
        const entry = { base: base >>> 0, size: size >>> 0, read, write, js: true };
        list.push(entry);
        return true;
    }
    // ── F1 power parity (estimate from PWR_CR + per-chip clock) ──
    // No calibrated current model on F4 (F1's pwrEstimate is DS5319-based).
    // Returns a documented ROUGH estimate in µA from the PWR_CR LPDS/PDDS
    // bits, scaled by the chip's max clock (RUN current ~ linear in MHz).
    pwrMode() {
        let cr = 0;
        try { cr = this._emu.read32(0x40007000) >>> 0; } catch {}
        if (cr & 0x02) return 3; // PDDS: STANDBY
        if (cr & 0x01) return 2; // LPDS: STOP (approx)
        return 0; // RUN (SLEEP-via-WFI is transient — not latched)
    }
    pwrEstimate() {
        const mode = this.pwrMode();
        if (mode === 3) return 4; // STANDBY ~4 µA class (all chips)
        if (mode === 2) return 400; // STOP ~0.4 mA class (all chips)
        // RUN scales with clock: 168 MHz F407 ~30 mA class.
        return Math.round(30000 * (this.chip.maxClockMHz / 168));
    }
    stop() { return this._emu.stop(); }
    reset() { return this._emu.reset(); }
    close() { return this._emu.close(); }
    // Host reset/boot control (real-device Reset button semantics — see
    // emulator.js): resetCpu() re-runs the vector table with peripherals
    // kept; setNrst(true/false) holds/releases the NRST line (steps become
    // clock-only no-ops while held); bootPreset({flash, extraMem}) reloads
    // the image then resets. All degrade gracefully on older handles.
    resetCpu() {
        if (typeof this._emu.resetCpu === 'function') return this._emu.resetCpu();
        return this._emu.reset();
    }
    setNrst(asserted) {
        if (typeof this._emu.setNrst === 'function') return this._emu.setNrst(asserted);
        return false;
    }
    isNrstAsserted() {
        if (typeof this._emu.isNrstAsserted === 'function') return this._emu.isNrstAsserted();
        return false;
    }
    bootPreset(image) {
        if (typeof this._emu.bootPreset === 'function') return this._emu.bootPreset(image);
        return this._emu.loadImage(image);
    }
    // Board LED readout: { bank, pin, label, on, moder } for the board's
    // on-board LED. `boardKey` defaults to this instance's chip (so a
    // `chip: 'stm32f401'` facade answers PC13 without being told twice);
    // an explicit key still wins, and Nucleo fw-name aliases route PA5.
    // `on` is the guest-driven ODR level; `output` is whether MODER has the
    // pin as output (false before the firmware configures it).
    ledStatus(fwName, boardKey) {
        const led = this._ledFor(fwName, boardKey || (this.chip && this.chip.key));
        const moder = this._emu.read32(0x40020000 + led.bank * 0x400) >>> 0;
        const odr = this._emu.read32(0x40020000 + led.bank * 0x400 + 0x14) >>> 0;
        const mode = (moder >>> (led.pin * 2)) & 3;
        return { bank: led.bank, pin: led.pin, label: led.label, on: ((odr >>> led.pin) & 1) !== 0, output: mode === 1, moder };
    }
    _ledFor(fwName, boardKey) {
        const aliases = { blinky_nucleo_f401: { bank: 0, pin: 5, label: 'PA5' }, blinky_nucleo_f411: { bank: 0, pin: 5, label: 'PA5' } };
        if (fwName && aliases[fwName]) return aliases[fwName];
        const map = {
            stm32f401: { bank: 2, pin: 13, label: 'PC13' },
            stm32f411: { bank: 2, pin: 13, label: 'PC13' },
            stm32f407: { bank: 3, pin: 12, label: 'PD12' },
            stm32f407ve: { bank: 0, pin: 6, label: 'PA6' },
            stm32f429: { bank: 6, pin: 13, label: 'PG13' },
            stm32f446re: { bank: 0, pin: 5, label: 'PA5' },
            stm32f412ce: { bank: 2, pin: 13, label: 'PC13' },
            stm32f417ig: { bank: 0, pin: 6, label: 'PA6' },
            stm32l052: { bank: 0, pin: 5, label: 'PA5' },
            stm32u031: { bank: 0, pin: 5, label: 'PA5' },
            stm32c031: { bank: 0, pin: 5, label: 'PA5' },
            stm32f103c8: { bank: 2, pin: 13, label: 'PC13' },
            stm32f427zg: { bank: 0, pin: 6, label: 'PA6' },
            stm32f439zi: { bank: 1, pin: 0, label: 'PB0' },
            stm32f410rb: { bank: 0, pin: 5, label: 'PA5' },
            stm32l496: { bank: 2, pin: 7, label: 'PC7' },
        };
        return map[boardKey] || map.stm32f407;
    }
}
