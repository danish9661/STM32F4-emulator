// Universal STM32F407 emulator factory — runs in Node and the browser.
// No imports: the caller supplies the bindings (wasm-bindgen module),
// the SVD XML, and the firmware bytes. The CPU core is the WASM-native
// Thumb-2 interpreter (WasmCpu); there is no Unicorn dependency.
//
// Default eth_* constants match eth_http/eth_http.elf (nm-verified):
//   irq_flag 0x20000620, rx_frame_idx 0x20000628, rx_frame_len 0x2000062c,
//   tx_desc 0x20000610, rx_desc 0x20000630, tx_pkt 0x20000008, rx_buf 0x20000660

// ── IMU register-peer images (ext_devices.imu) ─────────────────────────
// Static register files for flight-controller gyro/accel autodetect
// (Betaflight/iNav). Served by the synchronous model-side regfiles
// (SpiRegFile MFRC framing / I2cRegFile) — NOT the JS tap, which drains
// between steps and answers one transfer late for readbacks inside one
// coarse step (the §40 SD-card lesson). SPI framing matches the parts:
// byte 0 = addr|0x80 for reads, data follows with auto-increment, CS
// deassert re-arms the address phase — so `cs` MUST be the guest's real
// CS pin for multi-transfer protocols (cs:null desyncs after transfer 1).
// BMI270 over SPI uses FRAMING_BMI270 (Rust framing 3): MFRC shape
// plus one dummy turnaround byte before read data (writes have no
// dummy) — without it every BF read lands one byte early and the
// 0x24 CHIP_ID probe never matches. BMI270 over I2C is exact as-is.
function imuImage(kind) {
    const r = new Uint8Array(128);
    switch (kind) {
        case 'icm42688': case 'icm42688p': case 'icm': {
            r[0x00] = 0x01; // DEVICE_CONFIG (reset value; also keeps BMI270's 0x24 chip-id probe from matching)
            r[0x23] = 0x40; // ACCEL_DATA_Z1: Z = 0x4000 = 1g at rest (X/Y = 0)
            r[0x2D] = 0x07; // INT_STATUS1 data-ready bits
            r[0x75] = 0x47; // WHO_AM_I
            break;
        }
        case 'lsm6ds3tr_c': case 'lsm6ds3': case 'lsm6ds3tr': {
            // LSM6DS3TR-C (Pybricks prime/essential hubs, I2C): WHO_AM_I
            // (0x0F) must read LSM6DS3TR_C_ID (0x6A per the ST driver
            // header) or pbdrv_imu init fails and pbsys busy-waits
            // forever (no IWDG pets -> reboot loop). CTRL3 (0x12)
            // SW_RESET self-clears — see imuClearOnRead.
            r[0x0F] = 0x6A; // WHO_AM_I
            r[0x2C] = 0x00; // OUTZ_L_ACC
            r[0x2D] = 0x40; // OUTZ_H_ACC: Z = 0x4000 = 1g at rest
            break;
        }
        case 'mpu6000': case 'mpu6050': case 'mpu6500': case 'mpu': {
            // iNav's MPU detect compares WHO_AM_I (0x75) == 0x68, then
            // reads reg 0x0C and requires 20..24 — proven on
            // iNav 9.1.0 MATEKF405 (SPI1, CS=PC2): WHO alone loops
            // forever, 0x0C=0x15 lets detect+init writes land.
            r[0x0C] = 0x15;
            r[0x3F] = 0x40; // ACCEL_ZOUT_H: Z = 0x4000 = 1g at rest
            r[0x75] = kind === 'mpu6500' ? 0x70 : 0x68; // WHO_AM_I
            break;
        }
        case 'max7456': {
            // MAX7456 OSD encoder (SPI, MFRC framing: addr byte bit7 =
            // read). iNav MATEKF405 init (SPI2, CS=PB10): writes VM0
            // (0x00) = 0x02, polls VM0 readback, fills the 480-cell
            // display buffer, then reads VM0 bit6 to pick 16 (NTSC) vs
            // 13 (PAL) rows and stores 30 cols x rows next to the
            // "MAX7456" name string (init @0x08026446). STATUS (0x0A)
            // = 0: NTSC, no loss-of-sync, no fatal error — the state a
            // synced camera presents. VM0 must stay writable (guest
            // writes 0x02 and reads it back).
            // VM0 readback: iNav writes 0x02 then polls VP (bit4,
            // video-present, read-only on silicon); BF writes reset
            // 0x02 then polls bit1==0. Seed VP only (0x10) RO: bit4
            // survives iNav's write, bit1 reads clear for BF's poll
            // (0x12 hung BF in the reset poll — proven live).
            // Regs 0x08..0x1F (display timing / STATUS / DMA window)
            // are seeded and RO as a block: proven on iNav 9.1.0
            // MATEKF405 (SPI2/PB10) — writable values there are
            // corrupted by the init sequence's own burst writes and
            // the guest loops forever in the busRead delay at
            // 0x08008e44; with the block RO it completes init and
            // reaches the scheduler (~1.2B inst). STATUS (0x0A) sits
            // inside the block at the seeded 0x73 replaced below by
            // the NTSC/no-fatal value (both proven to proceed).
            r[0x00] = 0x10; // VM0: VP present (bit4), reset bit clear (see above)
            r.set([0x70,0x6B,0x73,0x64,0x18,0xFC,0x7D,0x8E,0x43,0xD6,0xD0,0x0B,
                   0x27,0x0B,0x8C,0x00,0xF9,0xFF,0x9C,0x3C,0xF8,0xC6,0x70,0x17], 0x08);
            r[0x0A] = 0x00; // STATUS: NTSC, sync present, no fatal
            r[0x0C] = 0x1B; // OSDM: BF device-detect key (must read 0x1B;
                            // the seeded block's 0x18 made BF return
                            // NOT_FOUND — proven live on KakuteF4V2)
            break;
        }
        case 'bmp280': {
            // BMP280 pressure sensor (SPI). Image is indexed by
            // (reg & 0x7F): calibration regs 0x88..9F land at 0x08..1F,
            // chip-id reg 0xD0 at 0x50, status 0xF3 at 0x73, data
            // 0xF7..FC at 0x77..7C.
            r[0x50] = 0x58; // CHIP_ID (0xD0)
            r[0x73] = 0x00; // STATUS (0xF3): not measuring
            r.set([0x70,0x6B, 0x73,0x64, 0x18,0xFC, 0x7D,0x8E, 0x43,0xD6, 0xD0,0x0B,
                   0x27,0x0B, 0x8C,0x00, 0xF9,0xFF, 0x9C,0x3C, 0xF8,0xC6, 0x70,0x17], 0x08);
            r[0x77] = 0x80; r[0x7A] = 0x80; // press/temp raw MSB (1g-equiv)
            break;
        }
        case 'bmi270': case 'bmi': {
            r[0x00] = 0x24; // CHIP_ID
            r[0x03] = 0x01; // STATUS: init_ok (config-file load poll)
            r[0x11] = 0x40; // ACC_Z_MSB: Z = 0x4000 (LE pair at 0x10/0x11)
            r[0x1D] = 0xC0; // INT_STATUS data-ready
            break;
        }
        default:
            return null;
    }
    return r;
}

// Read-only register mask (128B, 1 = writes ignored) per imu kind.
// MAX7456: VM0 (VP status bit must survive the guest's 0x02 write)
// and STATUS. BMP280: chip-id/status/data/calibration are RO on
// silicon. Other kinds: fully writable (guest config writes must
// stick — those drivers write-then-readback their config regs).
function imuRoMask(kind) {
    const ro = new Uint8Array(128);
    switch (kind) {
        case 'max7456':
            ro[0x00] = 1; ro[0x04] = 1; ro[0x0A] = 1;
            for (let i = 0x08; i <= 0x1F; i++) ro[i] = 1;
            break;
        case 'bmp280':
            ro[0x50] = 1; ro[0x73] = 1;
            for (let i = 0x08; i <= 0x1F; i++) ro[i] = 1;
            for (let i = 0x77; i <= 0x7C; i++) ro[i] = 1;
            break;
        default:
            return null;
    }
    return ro;
}

// Per-register clear-on-read masks for imu regfile kinds (self-clearing
// bits): LSM6DS3TR-C CTRL3 (0x12) SW_RESET bit0 clears after the poll
// read that observes it (silicon behavior; plain storage loops forever).
function imuClearOnRead(kind) {
    const m = new Uint8Array(128);
    switch (kind) {
        case 'lsm6ds3tr_c': case 'lsm6ds3': case 'lsm6ds3tr': m[0x12] = 0x01; break;
        default: break;
    }
    return m;
}

// `ext_devices.imu: {kind, peripheral?, cs?, address?} | [{...}, ...]`
// Sugar over spiRegfiles/regfile: transport 'spi' (default) registers a
// SpiRegFile on `peripheral` (default SPI1) gated by `cs`; transport
// 'i2c' registers an I2cRegFile at `address` (default 0x68) on
// `peripheral` (default I2C1). Runs before both registration loops.
function expandImuDevices(ext_devices) {
    const list = !ext_devices.imu ? [] : (Array.isArray(ext_devices.imu) ? ext_devices.imu : [ext_devices.imu]);
    for (const cfg of list) {
        const init = imuImage(cfg.kind || 'icm42688');
        if (!init) continue;
        if (cfg.transport === 'i2c') {
            ext_devices.regfile = [...(ext_devices.regfile || []), {
                peripheral: cfg.peripheral || 'I2C1',
                address: cfg.address ?? 0x68,
                size: 128,
                init,
                clearOnRead: cfg.clearOnRead || imuClearOnRead(cfg.kind || 'icm42688'),
            }];
        } else {
            ext_devices.spiRegfiles = [...(ext_devices.spiRegfiles || []), {
                peripheral: cfg.peripheral || 'SPI1',
                cs: cfg.cs ?? null,
                size: 128,
                init,
                status: cfg.status ?? 0,
                framing: cfg.framing ?? ((cfg.kind === 'bmi270' || cfg.kind === 'bmi') ? 3 : 0),
                ro: imuRoMask(cfg.kind || 'icm42688'),
            }];
        }
    }
}

export async function createEmulator(opts) {
    const {
        firmware,
        bindings,             // wasm-bindgen module (web or nodejs build)
        svdXml,               // SVD XML string for init_svd
        wasmInit,             // optional: wasm bytes for bindings.default() (Node)
        wasmUrl,              // optional: versioned wasm URL for bindings.default() (browser cache-busting; see VENDOR_V)
        flash_size = 0x100000,
        ram_size = 0x20000,
        vector_table = 0x08000000,
        flash_base = null,       // guest base of the flash window (default 0x08000000); STM32N6 XSPI = 0x80000000 (loader S7a)
        alias_data_top = null,   // boot-alias DATA exclusion bound (default 0x10000); N6 ITCM = 0x40000
        onTx = null,          // (frame: Uint8Array, meta) called per TX capture
        eth = {},             // firmware-specific SRAM addresses (defaults above)
        ext_devices = {},
        extra_ram = [],       // [{addr, size}] plain RAM regions mapped before
                              // extra_mem preload (e.g. FSMC SDRAM, WAD ROM at
                              // 0xB8000000 for the doom firmware)
        extra_mem = [],       // [{addr, data}] preloaded into mapped memory (ELF RAM segments)
        uart_addr = 0x40011000, // USART base for uart_rx_byte injection (UART4 = 0x40004C00)
        // Run guest IRQ handlers (USART RXNE etc.) between batches. OFF by
        // default: the ETH firmware is driven by writing irq_flag in SRAM and
        // is corrupted if the guest ETH_IRQHandler also runs (it re-reads
        // DMASR and re-scans rx_desc, stomping rx_frame_idx/len). Enable only
        // for interrupt-driven firmware (rx_interrupt_test, rx_crypto_test).
        enable_irqs = false,
        // Interrupt-driven ETH firmware: the guest ETH_IRQHandler (run by the
        // pump) reads DMASR and scans rx_desc itself, so the driver must NOT
        // write the SRAM irq_flag / rx_frame_idx / rx_frame_len globals that
        // the polling ETH firmware (eth_http) expects. Requires enable_irqs.
        irq_eth = false,
        // FreeRTOS port: deliver the `svc` instruction (used by
        // xPortStartScheduler to start the first task) via exact inline
        // exception entry/return in the Rust core, with EXC_RETURN-based
        // context restore so FreeRTOS task switches take effect.
        // GATED: off by default, so existing firmwares are untouched.
        freertos = false,
        // Translated-block execution (static binary translation project):
        // loop regions (translator v1: register-only + B.cond latch) run
        // as compiled WASM instead of interpreted. Opt-in; everything
        // else takes the identical native path. See tbRun below.
        tb = false,
        caches = false,
        fpDp = false,        // enable VFP double-precision (H7-class cores)
        strictCm3 = false,   // Cortex-M3 strict profile (F103: no VFP/TBB-TBH/DSP-mul; TB off)
        v8m = false,         // Cortex-M33 ARMv8-M NS subset (SG/TT/LDA*/MSPLIM/v8 EXC_RETURN; TB+fusions off)
        tz = false,          // TrustZone (S4: dual-state banking + attribution + SecureFault + SG/BXNS/ITNS; pair with v8m)
        tzen = null,         // GTZC TZEN option bit (§5.4.6): null=engine default true (TF-M reset fill); false = direct-NS demo lane (MPCBB reset clear, privilege half only)
        secureOnly = false,  // SecureOnly tier (S3: SAU storage + TT security half + EXC_RETURN S/ES; nothing enforced; pair with v8m)
        strictCm0 = false,   // Cortex-M0/M0+ strict profile (F0/G0: 32-bit space undefined except MRS/MSR carve-out; TB/flat off)
        // TB run-length gate: a cached shape must average at least this many
        // executed instructions per hit to keep translating (see TB_MIN_RUN).
        // Exposed so the gate can be A/B'd on the page without editing code.
        // Page sweep 2026-11-26 (quiet box, interleaved): 5000 -> ~95 page
        // MIPS / 58 rounds/s; 600 -> ~170 page MIPS / 72 rounds/s live.
        // The old 5000 decision was measured on a loaded box (§ history).
        tbMinRun = 600,
        // Shared-memory translation override. Default: on whenever the
        // wasm glue exposes the memory handle (web build). `false` pins
        // the mirror path (used by the direct-vs-mirror differential).
        tb_direct = null,
        // Low-power: trap WFI/WFE and halt the core until a wakeup source
        // (e.g. RTC alarm) fires. Opt-in so default runs keep their speed.
        lowpower = false,
        flat = false,
        // Dual-core phase 1 (WB55): run a second Cpu (Cortex-M0+, strict)
        // alongside CPU1 over the SAME FlatMemory. Opt-in; default off
        // (zero behavior change). `m0Firmware: {bytes, base}` loads at
        // `base` (default 0x08080000, the WB coprocessor flash region);
        // CPU2 SP/PC come from its vector table. Requires flash_size to
        // cover the M0+ image. CPU2 runs interpreted only (TB stays
        // CPU1-only) with exception delivery off (phase 2); the SCB
        // (VTOR/control) is shared. See lib.rs cpu2_step.
        dualCore = false,
        m0Firmware = null,
        // Dual-core phase 2 (H745: CM7 + CM4): `core2Firmware: {bytes,
        // base}` is the M4F-shaped alias of m0Firmware (same load/cReset
        // mechanics; explicit base expected — H745 bank2 0x08100000),
        // and `core2Kind: 'm4f'` selects the M4F profile for CPU2:
        // set_m0_strict2(false) + set_fp_dp2(true) when the bundle
        // exports them. Default 'm0plus' reproduces the WB55 path
        // byte-identically (set_m0_strict2(true), no fp_dp2 call).
        // Delivery for CPU2 mirrors CPU1's enable_irqs at creation
        // (lib.rs cpu2_set_pc_sp), so an IRQ-capable CM4 firmware
        // passes enable_irqs:true as usual. TB remains CPU1-only.
        core2Firmware = null,
        core2Kind = 'm0plus',
        // STM32N6 HE (Cortex-M55): core2Kind 'm55' selects the v8-M
        // profile for CPU2 (set_m0_strict2(false) + set_v8m2(true);
        // DLS/LE loops are v8m-gated). cpu2PrivateMem gives CPU2 its
        // own FlatMemory copy (HP/HE TCMs alias the same addresses as
        // private per-core banks on silicon); MMIO stays shared.
        cpu2PrivateMem = false,
    } = opts;

    // Browser-safe env (Node `process` does not exist in the page; the
    // WASM-step debug flags below would otherwise throw on every step).
    const ENV = (typeof process !== 'undefined' && process.env) || {};

    // ── firmware image validation (actionable errors on load failure) ──
    if (!firmware || !(firmware instanceof Uint8Array) || firmware.length < 8) {
        const len = firmware && firmware.length !== undefined ? firmware.length : typeof firmware;
        throw new Error(
            `firmware image is invalid (length=${len}): expected a Uint8Array of at least ` +
            `8 bytes containing the Cortex-M vector table (initial SP + reset PC). ` +
            `Load a compiled STM32F4 firmware image (.bin / .elf / .hex).`
        );
    }

    const {
        periph_read, periph_write, tick, tick_n, tick_peripherals, get_uart_output,
        dma_get_pending_count, dma_get_pending, dma_set_completed, dma_peek_pending, uart_rx_available, uart_rx_available_at, i2c_rx_dma_ready_at, sdio_tx_dma_ready_at,
        dma_periph_read, dma_periph_write,
        is_watchdog_reset_requested, add_spi_flash, add_i2c_eeprom, qspi_register_flash, octospi_register_flash, sdio_bind_card, init_svd, init_svd_chip,
        eth_is_tx_poll, eth_get_tx_desc_addr, eth_clear_tx_poll,
        eth_is_rx_poll, eth_get_rx_desc_addr, eth_clear_rx_poll, eth_tx_done, eth_rx_done,
        eth_mac_accept, eth_rx_csum_status, eth_check_wol, eth_tx_wire_busy,
        eth_rx_wire_busy, eth_arm_collision, eth_take_collision,
        eth_set_link, eth_link_up, eth_tx_deferred,
        eth_tx_done_now,
        eth_get_maccr, eth_loopback_tx, eth_ptp_tse, eth_ptp_sec, eth_ptp_sub,
        eth_station_addr, eth_tx_sarc, eth_ipco_on, eth_fwd_csum_bad,
        eth_tx_jabber_limit, eth_pause_rx, eth_take_pause_tx,
        eth_enhanced_desc, eth_desc_next, eth_rx_ext_status, eth_backoff_slots,
        eth_note_tx,         eth_note_rx, eth_note_missed,
        eth_note_rx_stall, eth_rx_stall_clear, eth_note_jabber,
        eth_signal_rx_poll, eth_signal_tx_poll,
        get_next_pending_interrupt, set_intr_pending, has_pending_interrupt, pwr_wakeup, pwr_enter_standby, pwr_wakeup_standby, uart_rx_byte, systick_next_delta,
        flash_is_programming, flash_take_erase, flash_erase_applied,
        flash_take_program, flash_program_applied,
        dma2d_take_job, dma2d_job_done, dma2d_convert, dma2d_blend, gtzc_judge_dma,
        spi_tap, spi_take_events, spi_push_miso, add_spi_sd_card, spi_sd_load_image, add_spi_regfile, add_spi_regfile_masked, add_spi_ramtron, spi_regfile_push_payload, spi_regfile_air_flush,
        fsmc_tap, fsmc_take_events, fsmc_push_data,
        dcmi_feed_frame, dcmi_clear, csi_feed_frame, csi_clear,
        i2c_register_slave, i2c_take_events, i2c_push_rx, i2c_push_rx_addr, drain_tap_queues,
        i2c_register_regfile, i2c_register_regfile_ex, i2c_regfile_get, i2c_regfile_set,
         audio_take_capture, can_inject, tim_inject_capture, hrtim_inject_event,
        gpio_read_output, gpio_read_input, gpio_set_input, gpio_input_snapshot,
        adc_set_channel_value, adc_clear_channel_value,
    } = bindings;

    const E = {
        txDesc: 0x20000610, rxDesc: 0x20000630, txPkt: 0x20000008,
        rxBuf: 0x20000660, rxStride: 1536, irqFlag: 0x20000620,
        rxFrameIdx: 0x20000628, rxFrameLen: 0x2000062c, // SRAM addrs of globals
        rxInjectIdx: 0,                                  // desc index to inject at
        rxDescs: 4,                                      // number of RX descriptors
        ...eth,
    };

    // IRQ-mode RX delivery: the guest owns its descriptor layout. The DMA
    // takes the frame ONLY if the polled head descriptor (DMARDLAR base)
    // is DMA-owned; otherwise (RBUS, like silicon) the frame stays queued
    // for the next poll. NEVER scan forward: past a single-entry ring
    // lies ordinary guest RAM, and an OWN-looking garbage word would
    // divert the frame into the wild (observed: DHCP Offer-shaped bytes
    // misdelivered, ping lost).
    // NO static-layout fallback: when no poll was ever armed
    // (listBase==0) there is nowhere silicon could deliver either —
    // hold the frame AND the (absent) poll for the next poll. (An older
    // revision delivered to a hardcoded eth_http SRAM layout here; that
    // wrote frames into unrelated guest RAM for every other firmware —
    // observed as a netsim-shaped "SARC" frame with len 0x74.)
    // Returns true on delivery.
    // rdesExtra carries RDES0 status bits (IPHCE/PCE); with PTP TSE the
    // snapshot goes to RDES6/7 (guest needs 32-byte descriptors). The
    // driver additionally writes RDES4 extended status (HAL
    // ETH_DMAPTPRXDESC_*: IPV4PR/IPHE/IPPE/IPPT/PTPMT) whenever the
    // descriptor is wide enough (stride >= 20) — RDES4 exists in BOTH
    // layouts on silicon (normal Des2/Des3 are buffer-2 words; enhanced
    // adds RDES4-7 at +16..+28). The snapshot words RDES6/7 need a real
    // 32-byte descriptor (stride >= 32): all in-tree firmware runs
    // stride-1536 single descs, so the snapshot lands safely (an earlier
    // revision gated it on EDFE-set and lost PTP RX snap on every
    // in-tree run — the gate confused the LAYOUT bit with the STRIDE
    // requirement).
    // Descriptor mode is per-service-step (not per-boot): EDFE is a live
    // model bit the guest can flip mid-run, and the chain walk is per
    // descriptor (TCH/TER or RCH/RER in the control word, else the same
    // head — single-descriptor guests stay put). All of it resolves
    // through the eth_enhanced_desc/eth_desc_next/eth_rx_ext_status
    // model entries so the bit positions stay single-sourced in Rust
    // (CMSIS values).
    // NOTE on `wuc`: the optimistic RDES1/RDES3 chain-walk read uses
    // the caller-supplied memRead32 (NOT the function-scope wuc shim —
    // that belongs to the wasm branch below and cross-scope use
    // correctly trips no-undef).
    const injectRxIrq = (memWrite, memRead32, frame, len, rdesExtra) => {
        let listBase = 0;
        try { listBase = eth_get_rx_desc_addr() >>> 0; } catch {}
        if (listBase === 0) {
            // No poll ever armed: hold (do NOT latch RBUS — nothing is
            // "busy", the guest simply hasn't armed yet).
            return false;
        }
        {
            let rdes0 = 0, rdes1 = 0, rdes1ctrl = 0, rdes3 = 0;
            try {
                rdes0 = memRead32(listBase) >>> 0;
                rdes1 = memRead32(listBase + 4) >>> 0;
                // RDES1 control word (RCH/RER) + RDES3 link: read
                // optimistically — a short (8-byte) layout may not map
                // them, in which case the walk stays put. Uses the
                // caller-supplied memRead32 (NOT the function-scope wuc
                // shim — that belongs to the wasm branch below and the
                // linter correctly flags cross-scope use).
                try {
                    rdes1ctrl = memRead32(listBase + 4) >>> 0;
                    try { rdes3 = memRead32(listBase + 12) >>> 0; } catch {}
                } catch {}
            } catch { return false; }
            if (!((rdes0 & 0x80000000) && rdes1 !== 0)) {
                // Head still CPU-owned: hold the frame AND the poll
                // (silicon RBUS) for the next poll, like the driver loop.
                try { eth_note_rx_stall(); } catch {}
                return false;
            }
                // Chain step: where does the DMA go AFTER this descriptor?
                // (TCH/RCH = Desc3 link, TER/RER = ring wrap to list base,
                // else linear advance by stride.) Resolved per descriptor so
                // ring + chained layouts traverse exactly like silicon.
                // NOTE: single-descriptor guests (all in-tree firmware:
                // one rx_desc, one tx_desc, no TCH/TER/RCH/RER programmed)
                // MUST stay put — advancing the poll past the only
                // descriptor diverts the NEXT service step to a wild
                // address (observed: COLLIDE/LINK-DOWN TX polls serviced
                // at desc+stride with len 0x3C garbage, PTP-RX snapshot
                // lost). Only walk when the control word actually
                // requests it (TCH/TER or RCH/RER set); otherwise the
                // next poll re-targets the same head.
                let nextDesc = listBase;
                try {
                    if (typeof eth_desc_next === 'function') {
                        if ((rdes1ctrl & 0xC000) !== 0) {
                            nextDesc = eth_desc_next(false, rdes1ctrl, listBase, rdes3, listBase, (E.rxStride || 8)) >>> 0;
                        }
                    } else if (rdes1ctrl & 0x4000) nextDesc = rdes3;
                    else if (rdes1ctrl & 0x8000) nextDesc = listBase;
                } catch {}
            // (Single call above is the walk; no stray second call —
            // eth_desc_next is one-shot-documented, and even a pure
            // re-call would waste a wasm crossing per RX frame.)
            try {
                // LEN RULE (silicon): RDES0[29:16] is the FRAME length
                // but the DMA never reports a runt — frames shorter than
                // 64 B (60 B payload + 4 B FCS the MAC strips) pad to 60.
                // A 50 B loopback frame therefore reports 60 (0x3C).
                // (Enhanced-desc layouts only: the PTP snapshot at +24
                // needs a 32-byte descriptor. On a short layout (fewer
                // than 32 bytes before the next descriptor/buffer) the
                // +24 write would clobber the NEXT descriptor or the RX
                // buffer — observed as RBUS CLEAR FAIL with rx0 stuck at
                // 0x003C0000 on the single-desc feat layout. Gate on the
                // configured stride.)
                // RDES0 status (HAL stm32f4xx_hal_eth.h ETH_DMARXDESC_*):
                // FS=bit9 + LS=bit8 ALWAYS set on a delivered frame (the
                // DMA owns single-buffer delivery end-to-end here; ES=bit15
                // rides along inside rdesExtra when the csum gate raised
                // it). Previously neither was set — firmware reading
                // FS/LS (any HAL-based RX path) saw a "middle fragment"
                // forever and never consumed the frame.
                const RDESC_FS = 0x200, RDESC_LS = 0x100;
                const wire = len < 60 ? 60 : len;
                const out = new Uint8Array(wire);
                out.set(frame.subarray(0, len));
                memWrite(BigInt(rdes1), out);
                const wb = new Uint8Array(4);
                new DataView(wb.buffer).setUint32(0, (wire << 16) | rdesExtra | RDESC_FS | RDESC_LS, true);
                memWrite(BigInt(listBase), wb);
                // RDES4 extended status + RDES6/7 PTP snapshot. RDES4
                // exists in both layouts (normal Des2/Des3 are buffer-2
                // words; enhanced adds RDES4-7) — write it whenever the
                // descriptor is wide enough (stride >= 20). RDES6/7 need
                // a real 32-byte descriptor (stride >= 32): all in-tree
                // firmware runs stride-1536 single descs (EDFE-clear
                // normal layout with room), so the snapshot lands safely.
                // (An earlier revision gated the snapshot on EDFE-set and
                // lost PTP RX snap on every in-tree run — the gate
                // confused the LAYOUT bit with the STRIDE requirement.
                // EDFE only matters for what +16..+28 MEAN, not whether
                // they fit: RDES4 goes whenever it fits, the snapshot
                // whenever the full 32 bytes fit.)
                try { void (typeof eth_enhanced_desc === 'function' ? !!eth_enhanced_desc() : (E.rxStride || 0) >= 32); } catch {}
                if ((E.rxStride || 0) >= 20) {
                    try {
                        const xst = (typeof eth_rx_ext_status === 'function' ? eth_rx_ext_status(frame) : 0) >>> 0;
                        const xb = new Uint8Array(4);
                        new DataView(xb.buffer).setUint32(0, xst, true);
                        memWrite(BigInt(listBase + 16), xb);
                    } catch {}
                }
                if (eth_ptp_tse() && (E.rxStride || 0) >= 32) {
                    const sb = new Uint8Array(8);
                    const sdv = new DataView(sb.buffer);
                    sdv.setUint32(0, eth_ptp_sec(), true);
                    sdv.setUint32(4, eth_ptp_sub(), true);
                    memWrite(BigInt(listBase + 24), sb);
                }
                // Advance the DMA poll to the next descriptor in the
                // chain (silicon consumes the poll per descriptor) — but
                // ONLY when the descriptor requests it (RCH/RER above).
                // Single-descriptor guests stay put (see the chain-step
                // note): the model poll addr tracks DMARDLAR, so re-signal
                // it at the walked address — the next service step
                // delivers there. (Flat `if` + return: the OWN/diversion
                // guards above already returned, so no else chain.)
                try { if (nextDesc !== listBase) eth_signal_rx_poll(nextDesc); } catch {}
                return true;
            } catch { return false; }
        } // end IRQ-path block (polling path below is a separate block)
        // Polling-path delivery (non-IRQ firmware): static E layout.
        const idx = E.rxInjectIdx;
        E.rxInjectIdx = (E.rxInjectIdx + 1) % E.rxDescs;
        // Same runt-pad LEN rule as the IRQ path above, same FS+LS status
        // (single-buffer delivery: first AND last segment always).
        const RDESC_FS_LS = 0x300;
        const wire = len < 60 ? 60 : len;
        const out = new Uint8Array(wire);
        out.set(frame.subarray(0, len));
        memWrite(BigInt(E.rxBuf + idx * E.rxStride), out);
        const wb = new Uint8Array(4);
        new DataView(wb.buffer).setUint32(0, (wire << 16) | rdesExtra | RDESC_FS_LS, true);
        memWrite(BigInt(E.rxDesc + idx * 8), wb);
        return true;
    };

    // Internet checksum over pkt[off..off+len].
    const ethCksum = (pkt, off, len) => {
        let s = 0;
        for (let i = 0; i + 1 < len; i += 2) s += (pkt[off + i] << 8) | pkt[off + i + 1];
        if (len & 1) s += pkt[off + len - 1] << 8;
        while (s >>> 16) s = (s & 0xFFFF) + (s >>> 16);
        return (~s) & 0xFFFF;
    };

    // PTP event-message test (silicon snapshots ONLY these): ethertype
    // 0x88F7 (any payload), or IPv4/IPv6 UDP to port 319/320. VLAN-tagged
    // forms count (one 802.1Q tag skipped). Everything else — the feat
    // UDP probe, TCP, ICMP, ARP — is NOT an event message.
    const ptpIsEvent = (pkt) => {
        if (!pkt || pkt.length < 14) return false;
        let off = 12;
        let et = (pkt[off] << 8) | pkt[off + 1];
        if (et === 0x8100) {
            if (pkt.length < 18) return false;
            et = (pkt[16] << 8) | pkt[17];
            off = 16;
        }
        if (et === 0x88F7) return true;
        if (et !== 0x0800 && et !== 0x86DD) return false;
        const ihl = et === 0x0800 ? (pkt[off + 2] & 0x0F) * 4 : 40;
        const l4 = off + 2 + ihl;
        if (pkt.length < l4 + 4) return false;
        const proto = et === 0x0800 ? pkt[off + 2 + 9] : pkt[off + 2 + 6];
        if (proto !== 17) return false;
        const dport = (pkt[l4 + 2] << 8) | pkt[l4 + 3];
        return dport === 319 || dport === 320;
    };

    // TX checksum offload (TDES0 CIC): insert IP header + TCP/UDP/ICMP
    // checksums into the captured copy AND guest buffer (via wr16, like
    // silicon). Defined here (wuc is in TDZ above); called from wProcessEth.
    const txInsertCsum = (pkt, wr16, cic) => {
        if (pkt.length < 14 || cic === 0) return;
        // Untagged frames: ethertype at 12, L3 at 14 (NOT 12 — that
        // misaligns IHL/proto and writes checksums into TTL/proto).
        let off = 14, et = (pkt[12] << 8) | pkt[13];
        if (et === 0x8100) {
            if (pkt.length < 18) return;
            off = 18; et = (pkt[16] << 8) | pkt[17];
        }
        if (et !== 0x0800 || pkt.length < off + 20) return;
        const ihl = (pkt[off] & 0xF) * 4;
        if (ihl < 20 || pkt.length < off + ihl) return;
        const set16 = (at, v) => {
            pkt[at] = (v >> 8) & 0xFF; pkt[at + 1] = v & 0xFF;
            wr16(at, v);
        };
        pkt[off + 10] = 0; pkt[off + 11] = 0;
        set16(off + 10, ethCksum(pkt, off, ihl));
        if (cic < 2) return; // IP header only
        const proto = pkt[off + 9], l4 = off + ihl;
        const pseudo = (pl, p) => {
            let s = 0;
            for (let i = 0; i < 4; i += 2) s += (pkt[off + 12 + i] << 8) | pkt[off + 13 + i];
            for (let i = 0; i < 4; i += 2) s += (pkt[off + 16 + i] << 8) | pkt[off + 17 + i];
            s += p + pl;
            for (let i = 0; i + 1 < pl; i += 2) s += (pkt[l4 + i] << 8) | pkt[l4 + i + 1];
            if (pl & 1) s += pkt[l4 + pl - 1] << 8;
            while (s >>> 16) s = (s & 0xFFFF) + (s >>> 16);
            return (~s) & 0xFFFF;
        };
        if (proto === 6 && pkt.length >= l4 + 20) {
            pkt[l4 + 16] = 0; pkt[l4 + 17] = 0;
            set16(l4 + 16, pseudo(pkt.length - l4, 6));
        } else if (proto === 17 && pkt.length >= l4 + 8) {
            pkt[l4 + 6] = 0; pkt[l4 + 7] = 0;
            set16(l4 + 6, pseudo(Math.max(8, Math.min(pkt.length - l4, ((pkt[l4 + 4] << 8) | pkt[l4 + 5]) || 8)), 17));
        } else if (proto === 1 && pkt.length >= l4 + 4) {
            pkt[l4 + 2] = 0; pkt[l4 + 3] = 0;
            set16(l4 + 2, ethCksum(pkt, l4, pkt.length - l4));
        }
    };

    // Web glue returns the wasm exports object (with `memory`); the nodejs
    // glue is synchronous and exposes none of it. Shared-memory translation
    // needs that memory handle, so keep it when the glue hands it over.
    let wasmExports = null;
    if (typeof bindings.default === 'function') {
        if (wasmInit) wasmExports = await bindings.default({ module_or_path: wasmInit });
        else if (wasmUrl) wasmExports = await bindings.default({ module_or_path: wasmUrl });
        else wasmExports = await bindings.default();
    }
    // Clear process-lifetime wasm globals before registering THIS instance's
    // devices.  ExtDevices is a module-level list and the peripheral
    // constructors bind by first-match, so without this a second
    // createEmulator() in the same process silently attaches to the FIRST
    // instance's devices (measured: a regfile seeded 0x22 read back 0x11).
    // Older wasm bundles may not export it, hence the guard.
    if (typeof bindings.reset_state === 'function') bindings.reset_state();
    for (const cfg of (ext_devices.spi_flash || [])) {
        add_spi_flash(cfg.peripheral, cfg.jedec_id, cfg.data, cfg.cs ?? null);
    }
    // SD card in SPI mode (synchronous model-side protocol engine — the
    // JS tap round-trip is structurally one transfer late for block reads,
    // see ext_devices/sd_card.rs). Same before-init() rule as spi_flash:
    // Spi::new snapshots the device list once at construction.
    // `ext_devices.spi_sd: [{peripheral, blocks, cs, data?}]` (default 4×512B).
    // `data` (Uint8Array) seeds the card with a filesystem image after
    // registration (see tools/make_sd_image.mjs) — block-RW tests use the
    // default erased image; FS-level tests pass a FAT image here.
    // Guarded for older wasm bundles without the export.
    for (const cfg of (ext_devices.spi_sd || [])) {
        try {
            if (typeof add_spi_sd_card === 'function') {
                add_spi_sd_card(cfg.peripheral, cfg.blocks || 4, cfg.cs ?? null);
                if (cfg.data && typeof spi_sd_load_image === 'function') {
                    spi_sd_load_image(cfg.peripheral, new Uint8Array(cfg.data));
                }
            }
        } catch {}
    }
    for (const cfg of (ext_devices.i2c_eeprom || [])) {
        add_i2c_eeprom(cfg.peripheral, cfg.address, cfg.data);
    }
    // Synchronous SPI register files (MFRC522/CC1101 framing, or NRF24
    // with framing:'nrf24', or RAMTRON FM25V FRAM with framing:'ramtron',
    // or BMI270 with framing:'bmi270' / 3 — dummy turnaround byte)
    // — the readback path the JS tap cannot serve at coarse steps, same
    // structural reason as spi_sd above). Same before-init() rule.
    // `ext_devices.spiRegfiles: [{peripheral, cs, size, init, status,
    // framing, rxPayloads}]` where rxPayloads is
    // `[[pipe, bytes], ...]` seeding the NRF24 RX FIFO. Two or more
    // nrf24 regfiles on one system pair over the air automatically
    // (Rust-side: RF_CH + TX_ADDR/RX_ADDR_P0 match at W_TX_PAYLOAD
    // commit, EN_AA ACK -> TX_DS/MAX_RT; see spi_regfile.rs); for ramtron,
    // `size` is the flat FRAM image size (131072 = FM25V10 default
    // profile; pass `addrLen` + `rdid` (9 bytes) for another part,
    // e.g. FM25V02A: addrLen 2, rdid [.., 0xC2, 0x22, 0x08]).
    // Guarded for older wasm bundles without the exports.
    expandImuDevices(ext_devices);
    for (const cfg of (ext_devices.spiRegfiles || [])) {
        try {
            if (typeof add_spi_regfile === 'function') {
                const framing = cfg.framing === 'nrf24' || cfg.framing === 1 ? 1
                    : (cfg.framing === 'ramtron' || cfg.framing === 2 ? 2
                    : (cfg.framing === 'bmi270' || cfg.framing === 3 ? 3
                    : (cfg.framing === 'lsm6dsm' || cfg.framing === 4 ? 4 : 0)));
                const roMask = cfg.ro ? new Uint8Array(cfg.ro) : null;
                if ((cfg.addrLen || cfg.rdid) && typeof add_spi_ramtron === 'function') {
                    // Explicit FM25V part profile (addrLen + 9 RDID bytes,
                    // e.g. PX4 FMUv6x FM25V02A: 2-byte addr, ID ..22/08).
                    add_spi_ramtron(cfg.peripheral, cfg.cs ?? null, cfg.size || 128,
                        new Uint8Array(cfg.init || []), cfg.addrLen || 3,
                        new Uint8Array(cfg.rdid || []));
                } else if (roMask && typeof add_spi_regfile_masked === 'function') {
                    add_spi_regfile_masked(cfg.peripheral, cfg.cs ?? null, cfg.size || 128,
                        new Uint8Array(cfg.init || []), cfg.status ?? 0, framing, roMask);
                } else {
                    add_spi_regfile(cfg.peripheral, cfg.cs ?? null, cfg.size || 128,
                        new Uint8Array(cfg.init || []), cfg.status ?? 0, framing);
                }
                if (typeof spi_regfile_push_payload === 'function') {
                    for (const p of (cfg.rxPayloads || [])) {
                        spi_regfile_push_payload(cfg.peripheral, p[0] ?? 0, new Uint8Array(p[1] || []));
                    }
                }
            }
        } catch {}
    }
    // QSPI flash backend. MUST run before init_svd(): the QUADSPI peripheral
    // binds its flash image at construction time (Qspi::new clones the global
    // QSPI_FLASH), so the backend must be registered first.
    for (const cfg of (ext_devices.qspi || [])) {
        qspi_register_flash(cfg.peripheral || 'QUADSPI', new Uint8Array(cfg.data || new Uint8Array(cfg.size || 256)));
    }
    // OCTOSPI external flash (same pre-init binding rule as QSPI).
    for (const cfg of (ext_devices.octospi || [])) {
        if (typeof octospi_register_flash === 'function')
            octospi_register_flash(cfg.peripheral || 'OCTOSPI2', new Uint8Array(cfg.data || new Uint8Array(cfg.size || 0x1000000)));
    }
    // SD card image backend. Unbound, the SDIO model is silicon
    // SLOT-EMPTY (card_blocks()==0): commands get no response (CTIMEOUT
    // / CMDSENT only, never CMDREND/DATAEND), so firmware sees a disk
    // error like hardware with no card. Drivers that want a card bind
    // the image explicitly pre-boot (same pattern as qspi above).
    // `ext_devices.sdio: {blocks: N}` (default 4×512B).
    // NOTE: sdio_bind_card lands on the live model (not a pre-init
    // global like qspi_register_flash), so it runs AFTER init_svd below
    // (see the second sdio block after init); this pre-init loop only
    // records the request.
    let sdioBlocks = 0;
    if (ext_devices.sdio) {
        sdioBlocks = (ext_devices.sdio.blocks || 4) >>> 0 || 4;
    }
    // Register-file I2C devices (DS3231 RTC). init is a &[u8] snapshot of the
    // register file: BCD time regs 0x00-0x06, temp MSB/LSB 0x11/0x12. The
    // `rtc` device config is shorthand for a regfile at 0x68 that also
    // enables the emu.rtc time/temp decoder.
    const regfileCfg = [
        ...(ext_devices.regfile || []),
        ...(ext_devices.rtc ? [{
            peripheral: ext_devices.rtc.i2c || 'I2C1',
            address: ext_devices.rtc.addr || 0x68,
            size: ext_devices.rtc.size || 20,
            init: ext_devices.rtc.init || [],
        }] : []),
    ];
    for (const cfg of regfileCfg) {
        if ((cfg.clearOnRead || cfg.ptrBytes) && typeof i2c_register_regfile_ex === 'function') {
            i2c_register_regfile_ex(
                cfg.peripheral || 'I2C1', cfg.address || 0x68, cfg.size || 20,
                new Uint8Array(cfg.init || []), new Uint8Array(cfg.clearOnRead || []), cfg.ptrBytes || 1);
        } else {
            i2c_register_regfile(
                cfg.peripheral || 'I2C1', cfg.address || 0x68, cfg.size || 20,
                new Uint8Array(cfg.init || []));
        }
    }
    // Virtual peripheral devices (JS hardware layer). Each is a real device
    // protocol implemented in JS on top of the bus taps, driven by the
    // firmware through the modeled I2C/SPI/TIM/I2S registers.
    if (ext_devices.oled) {
        i2c_register_slave(ext_devices.oled.i2c || 'I2C1', ext_devices.oled.addr || 0x3C);
    }
    if (ext_devices.tft) {
        spi_tap(ext_devices.tft.spi || 'SPI2', ext_devices.tft.cs || null, ext_devices.tft.dc || null);
    }
    if (ext_devices.st756x) {
        spi_tap(ext_devices.st756x.spi || 'SPI2', ext_devices.st756x.cs || null, ext_devices.st756x.dc || null);
    }
    // Custom SPI/I2C devices (site/components.js-style embedder devices):
    // { peripheral, cs?, dc?, handler(events, push) } / { peripheral, address, handler }.
    // spi_tap/i2c_register_slave must run before init() below — the Spi/I2c
    // peripheral objects snapshot their attached-device list once at
    // construction and never rescan it (see spi.rs Spi::new).
    const spiDevices = [];
    for (const cfg of (ext_devices.spiDevices || [])) {
        spi_tap(cfg.peripheral, cfg.cs ?? null, cfg.dc ?? null);
        spiDevices.push({ peripheral: cfg.peripheral, handler: cfg.handler });
    }
    const i2cDevices = [];
    for (const cfg of (ext_devices.i2cDevices || [])) {
        i2c_register_slave(cfg.peripheral, cfg.address);
        i2cDevices.push({ peripheral: cfg.peripheral, handler: cfg.handler });
    }
    // Memory-mapped FSMC devices: { bank, handler(events, push) }. `bank` is
    // 0-based (0 = BANK1 @ 0x60000000). Events arrive as PAIRS of words —
    // header then value — because an FSMC access carries an address as well
    // as a value; see the fsmc_tap doc comment in lib.rs. Same before-init()
    // rule as spi_tap: Fsmc binds its banks' devices once at construction.
    const fsmcDevices = [];
    for (const cfg of (ext_devices.fsmcDevices || [])) {
        const bank = cfg.bank ?? 0;
        fsmc_tap(bank);
        fsmcDevices.push({ bank, handler: cfg.handler });
    }
    // Exactly ONE of these. They both install a fresh WasmSystem and the last
    // one wins, so calling init() after init_svd() would replace the
    // SVD-derived peripheral map with the hardcoded one. (It used to be a
    // harmless no-op only because SYS was a OnceLock that ignored the second
    // call — see the SYS comment in stm32-periph-wasm/src/lib.rs.)
    // Per-chip identity (DBGMCU IDCODE DEV_ID): pass the board's SVD
    // filename as the chip hint when the bundle exports init_svd_chip
    // (older bundles only have init_svd — same map, F407 IDCODE).
    // `chipHint` (opts) overrides; default derives from `svdFile` (opts)
    // which app.js sets to the board's SVD filename (boards.js).
    if (svdXml) {
        if (typeof init_svd_chip === 'function') {
            let hint = '';
            try {
                hint = String(opts.chipHint || opts.svdFile || '');
                hint = hint.split('/').pop().split('.').slice(0, -1).join('.') || hint;
            } catch {}
            // compat[0] may carry no SVD filename (older callers pass none):
            // default to the F407 identity rather than an empty hint that
            // leaves IDCODE at its reset value (comprehensive_test pins 0x413).
            if (!hint) hint = 'stm32f407';
            init_svd_chip(svdXml, hint);
        } else init_svd(svdXml);
    }
    else bindings.init();

    // SD card image: bind AFTER init (live-model call, not a pre-init
    // global). Guarded for older wasm bundles without the export.
    if (sdioBlocks > 0 && typeof sdio_bind_card === 'function') {
        try { sdio_bind_card(sdioBlocks); } catch {}
    }

    // ── shared virtual-peripheral devices (moved above the wasm branch
    // so BOTH backends use them; the wasm step() calls processDevices()
    // too). Register reads go through devRead32 (wread32/read32 per backend).
    let devRead32 = null;
    // ── virtual peripheral devices (JS hardware layer) ────────────────────
    // Device protocols implemented in JS on top of the bus taps:
    //  - oled:   SSD1306 128x64 over I2C (page-addressed framebuffer)
    //  - tft:    ILI9341 240x320 RGB565 over SPI with a DC line
    //  - st756x: ST756x page-addressed 128x64 over SPI with a DC line
    //            (Flipper Zero's u8x8_d_st756x_flipper wire protocol:
    //            B0+page / column cmds, then 128 data bytes per page)
    //  - buzzer: TIM PWM frequency/duty read from the modeled timer regs
    //  - speaker:I2S TX samples drained from the model's capture FIFO
    // Enabled per-firmware via ext_devices.{oled,tft,st756x,buzzer,speaker}.

    const oled = ext_devices.oled ? {
        w: 128, h: 64, col: 0, page: 0, cmdArg: 0, cmdLeft: 0,
        inData: false, needControl: false,
        fb: new Uint8Array(128 * 64), frame: 0,
    } : null;
    const oledI2C = ext_devices.oled ? (ext_devices.oled.i2c || 'I2C1') : null;
    const OLED_ARG_CMDS = { 0x20: 1, 0x21: 1, 0x22: 1, 0x81: 1, 0x8D: 1, 0xA8: 1, 0xD3: 1, 0xD5: 1, 0xD9: 1, 0xDA: 1, 0xDB: 1 };
    // Takes its event array as an argument: processI2cBus() takes each bus
    // queue ONCE per pass and fans the same array out to every consumer on
    // that peripheral (OLED parser + observer handlers). Separate take()
    // calls per consumer starve each other (first drain wins).
    const processOled = (events) => {
        if (!oled) return;
        for (const ev of events) {
            // Read-request marker ((1<<30)|addr, no bit31): observer path,
            // not display data — a data byte here would corrupt the frame.
            if ((ev & 0x40000000) && !(ev & 0x80000000)) continue;
            if (ev & 0x80000000) {
                // START: the next byte is a control byte (0x00 = command
                // group, 0x40 = data group). STOP: group ends here.
                oled.inData = false;
                if (ev & 0x40000000) oled.needControl = true;
                continue;
            }
            const b = ev & 0xFF;
            if (oled.needControl) {
                oled.needControl = false;
                if (b === 0x40) oled.inData = true;
                continue;
            }
            if (oled.inData) {
                for (let bit = 0; bit < 8; bit++) {
                    oled.fb[(oled.page * 8 + bit) * oled.w + oled.col] = (b >> bit) & 1;
                }
                oled.col = (oled.col + 1) % oled.w;
                continue;
            }
            if (oled.cmdLeft > 0) { oled.cmdLeft--; continue; }
            if (b >= 0xB0 && b <= 0xB7) { oled.page = b & 0x07; continue; }
            if (b >= 0x00 && b <= 0x0F) { oled.col = (oled.col & 0xF0) | b; continue; }
            if (b >= 0x10 && b <= 0x1F) { oled.col = ((b & 0x0F) << 4) | (oled.col & 0x0F); continue; }
            const n = OLED_ARG_CMDS[b];
            if (n !== undefined) { oled.cmdLeft = n; continue; }
            // single-byte commands (0xAE/0xAF/0x40/0xA4/0xA6/...) — no action
        }
        if (events.length) oled.frame++;
    };

    const tft = ext_devices.tft ? {
        w: 240, h: 320, x0: 0, y0: 0, x1: 239, y1: 319, x: 0, y: 0,
        mode: 'idle', cmdArg: 0, cmdLeft: 0, argBuf: [],
        fb: new Uint8Array(240 * 320 * 2), frame: 0, pixels: 0,
    } : null;
    const tftSpi = ext_devices.tft ? (ext_devices.tft.spi || 'SPI2') : null;
    const TFT_ARG_CMDS = { 0x2A: 4, 0x2B: 4, 0x36: 1, 0x3A: 1, 0xC0: 2, 0xC1: 1, 0xC5: 2, 0xC7: 1, 0xE0: 15, 0xE1: 15, 0xF6: 3, 0x35: 1, 0x53: 1 };
    // Same fan-out contract as processOled (see above): events in, no take.
    const processTft = (events) => {
        if (!tft) return;
        for (const ev of events) {
            if (ev & 0x80000000) {
                if (ev & 0x40000000) {          // CS asserted: fresh transaction
                    tft.mode = 'idle';
                    tft.cmdLeft = 0;
                }
                continue;
            }
            const dc = (ev >> 29) & 1;
            const b = ev & 0xFF;
            if (tft.mode === 'write') {
                tft.argBuf.push(b);
                if (tft.argBuf.length === 2) {
                    const px = (tft.argBuf[0] << 8) | tft.argBuf[1];
                    const off = (tft.y * tft.w + tft.x) * 2;
                    tft.fb[off] = tft.argBuf[0];
                    tft.fb[off + 1] = tft.argBuf[1];
                    tft.x++;
                    tft.pixels++;
                    if (tft.x > tft.x1) {
                        tft.x = tft.x0;
                        tft.y++;
                        tft.frame++;
                    }
                    if (tft.y > tft.y1) { tft.y = tft.y0; tft.mode = 'idle'; }
                    tft.argBuf.length = 0;
                }
                continue;
            }
            if (!dc) {                          // command byte
                if (b === 0x2C) {
                    tft.mode = 'write';
                    tft.x = tft.x0;
                    tft.y = tft.y0;
                    tft.argBuf.length = 0;
                    continue;
                }
                const n = TFT_ARG_CMDS[b];
                if (n !== undefined) { tft.mode = 'args'; tft.cmdArg = b; tft.cmdLeft = n; tft.argBuf.length = 0; }
                continue;
            }
            // data byte in args mode
            if (tft.mode === 'args') {
                tft.argBuf.push(b);
                tft.cmdLeft--;
                if (tft.cmdLeft === 0) {
                    if (tft.cmdArg === 0x2A && tft.argBuf.length === 4) {
                        tft.x0 = (tft.argBuf[0] << 8) | tft.argBuf[1];
                        tft.x1 = (tft.argBuf[2] << 8) | tft.argBuf[3];
                    } else if (tft.cmdArg === 0x2B && tft.argBuf.length === 4) {
                        tft.y0 = (tft.argBuf[0] << 8) | tft.argBuf[1];
                        tft.y1 = (tft.argBuf[2] << 8) | tft.argBuf[3];
                    }
                    tft.mode = 'idle';
                }
            }
        }
    };

    const st756x = ext_devices.st756x ? {
        w: 128, h: 64, col: 0, page: 0,
        fb: new Uint8Array(128 * 8), frame: 0, bytes: 0,
    } : null;
    const st756xSpi = ext_devices.st756x ? (ext_devices.st756x.spi || 'SPI2') : null;
    // ST756x page-addressed framebuffer (Flipper Zero wire protocol, decoded
    // from the guest's SPI2 traffic): DC=0 command bytes (0xB0+page sets the
    // page, 0x10/0x00 set column hi/lo nibbles), DC=1 data bytes land at
    // fb[page*128+col] (one vertical 8-pixel column per byte, bit0 = top).
    // No CS framing needed: every DC=0 byte starts a fresh command, which
    // also survives guests that leave the CS pin in AF (hardware NSS) mode.
    const processSt756x = (events) => {
        if (!st756x) return;
        for (const ev of events) {
            if (ev & 0x80000000) continue;              // CS edges: framing-free protocol
            const dc = (ev >> 29) & 1;
            const b = ev & 0xFF;
            if (!dc) {                                  // command byte
                if (b >= 0xB0 && b <= 0xB7) st756x.page = b & 0x07;
                else if (b >= 0x10 && b <= 0x1F) st756x.col = (st756x.col & 0x0F) | ((b & 0x0F) << 4);
                else if (b <= 0x0F) st756x.col = (st756x.col & 0xF0) | b;
                continue;
            }
            if (st756x.col < st756x.w) {
                st756x.fb[st756x.page * st756x.w + st756x.col] = b;
                st756x.bytes++;
            }
            st756x.col++;
            if (st756x.col >= st756x.w) {
                st756x.col = 0;
                st756x.page++;
                if (st756x.page > 7) { st756x.page = 0; st756x.frame++; }
            }
        }
    };

    const buzzer = ext_devices.buzzer ? {
        base: ext_devices.buzzer.tim === 'TIM3' ? 0x40000400
            : ext_devices.buzzer.tim === 'TIM4' ? 0x40000800
            : ext_devices.buzzer.tim === 'TIM5' ? 0x40000C00
            : 0x40000000,                        // TIM2 default
        fclk: 84e6, freq: 0, duty: 0, change: 0,
    } : null;
    const processBuzzer = () => {
        if (!buzzer || !devRead32) return;
        const cr1 = devRead32(buzzer.base + 0x00);
        const ccer = devRead32(buzzer.base + 0x20);
        const psc = devRead32(buzzer.base + 0x28);
        const arr = devRead32(buzzer.base + 0x2C);
        const ccr = devRead32(buzzer.base + 0x34);
        let freq = 0, duty = 0;
        if ((cr1 & 1) && (ccer & 1) && ccr > 0 && arr > 0 && arr < 0xFFFFFF) {
            const div = (psc + 1) * (arr + 1);
            if (div > 0) { freq = buzzer.fclk / div; duty = ccr / (arr + 1); }
        }
        if (freq !== buzzer.freq || duty !== buzzer.duty) {
            buzzer.freq = freq; buzzer.duty = duty; buzzer.change++;
        }
    };

    const speaker = ext_devices.speaker ? { ring: [], total: 0, samples: 0 } : null;
    const processSpeaker = () => {
        if (!speaker) return;
        const s = audio_take_capture();
        if (!s || s.length === 0) return;
        const f = new Float32Array(s.length);
        for (let i = 0; i < s.length; i++) f[i] = (s[i] > 0x7FFF ? s[i] - 0x10000 : s[i]) / 32768;
        speaker.ring.push(f);
        speaker.total += f.length;
        if (speaker.ring.length > 64) speaker.ring.shift();
    };
    const takeSpeakerSamples = () => {
        if (!speaker) return new Float32Array(0);
        let n = 0;
        for (const f of speaker.ring) n += f.length;
        const out = new Float32Array(n);
        let off = 0;
        for (const f of speaker.ring) { out.set(f, off); off += f.length; }
        speaker.ring.length = 0;
        return out;
    };

    // DS3231 RTC: register file behind the tap (BCD time regs 0x00-0x06,
    // temp MSB/LSB 0x11/0x12). Read live from the modeled registers; the
    // JS driver seeds the register file (init) and the guest writes it.
    const rtc = ext_devices.rtc ? {
        peri: ext_devices.rtc.i2c || 'I2C1', change: 0, time: null, temp: null,
        lastKey: '',
    } : null;
    const bcd2n = (v) => ((v >> 4) * 10) + (v & 0x0F);
    const processRtc = () => {
        if (!rtc) return;
        const r = (o) => i2c_regfile_get(rtc.peri, o);
        const time = {
            sec: bcd2n(r(0x00)), min: bcd2n(r(0x01)), hour: bcd2n(r(0x02)),
            dow: bcd2n(r(0x03)), day: bcd2n(r(0x04)), mon: bcd2n(r(0x05)),
            year: bcd2n(r(0x06)),
        };
        const tmsb = r(0x11), tlsb = r(0x12);
        const temp = (tmsb & 0x80 ? tmsb - 0x100 : tmsb) + (tlsb >> 6) * 0.25;
        rtc.time = time;
        rtc.temp = temp;
        const key = `${time.sec}:${time.min}:${time.hour}:${time.day}:${time.mon}:${time.year}:${temp}`;
        if (key !== rtc.lastKey) { rtc.lastKey = key; rtc.change++; }
    };

    // ── Public component-attachment API (LED/Button/custom SPI/I2C
    // devices) — built on the same GPIO shims and bus taps the oled/tft
    // blocks above use internally, but reusable by embedder code without
    // editing this file. See site/components.js and docs/components.md.
    const portIndex = (port) => typeof port === 'string' ? port.toUpperCase().charCodeAt(0) - 65 : port;

    // Unified pin handle: pin(port, num) (components.js / facade form) or
    // pin('PA5') (ws-bridge form). Method set is the union both callers need.
    const pin = (portOrName, num) => {
        let p = portIndex(portOrName);
        let n = num;
        if (n === undefined && typeof portOrName === 'string') {
            const m = /^P([A-E])([0-9]|1[0-5])$/i.exec(portOrName || '');
            if (!m) return null;
            p = m[1].toUpperCase().charCodeAt(0) - 65;
            n = parseInt(m[2], 10);
        }
        if (p === null || p === undefined || n === undefined) return null;
        return {
            read: () => gpio_read_output(p, n),
            readInput: () => gpio_read_input(p, n),
            write: (level) => gpio_set_input(p, n, !!level),
            setInputValue: (v) => gpio_set_input(p, n, !!v),
            getOutputValue: () => gpio_read_output(p, n),
            getInputValue: () => gpio_read_input(p, n),
        };
    };

    const i2cRegfile = (peripheral) => ({
        get: (offset) => i2c_regfile_get(peripheral, offset),
        set: (offset, value) => i2c_regfile_set(peripheral, offset, value & 0xFF),
    });

    const setAdcChannel = (peripheral, channel, value) => adc_set_channel_value(peripheral, channel, value);
    const clearAdcChannel = (peripheral, channel) => adc_clear_channel_value(peripheral, channel);

    const gpioWatchers = [];
    const watchPin = (port, num, callback) => {
        const p = portIndex(port);
        const w = { p, num, last: gpio_read_output(p, num), callback };
        gpioWatchers.push(w);
        return () => {
            const i = gpioWatchers.indexOf(w);
            if (i >= 0) gpioWatchers.splice(i, 1);
        };
    };
    const processGpioWatchers = () => {
        for (const w of gpioWatchers) {
            const v = gpio_read_output(w.p, w.num);
            if (v !== w.last) { w.last = v; w.callback(v); }
        }
    };

    // Bus fan-out tables, built once (consumers are fixed at creation:
    // the model binds devices at init and never rescans). Each pass takes
    // a bus queue ONCE and delivers the same array to every consumer on
    // that peripheral, so an OLED parser and an observer on I2C1 (or two
    // observers on one bus) never starve each other. One bad consumer
    // can't break the rest: each delivery is guarded.
    const spiGroups = new Map();
    if (tft) spiGroups.set(tftSpi, [(events) => processTft(events)]);
    if (st756x) {
        if (!spiGroups.has(st756xSpi)) spiGroups.set(st756xSpi, []);
        spiGroups.get(st756xSpi).push((events) => processSt756x(events));
    }
    for (const d of spiDevices) {
        if (!spiGroups.has(d.peripheral)) spiGroups.set(d.peripheral, []);
        spiGroups.get(d.peripheral).push(
            (events) => d.handler(events, (bytes) => spi_push_miso(d.peripheral, bytes)));
    }
    const processSpiBus = () => {
        for (const [peri, fns] of spiGroups) {
            const events = spi_take_events(peri);
            if (!events.length) continue;
            for (const fn of fns) { try { fn(events); } catch {} }
        }
    };

    const i2cGroups = new Map();
    if (oled) i2cGroups.set(oledI2C, [(events) => processOled(events)]);
    for (const d of i2cDevices) {
        if (!i2cGroups.has(d.peripheral)) i2cGroups.set(d.peripheral, []);
        i2cGroups.get(d.peripheral).push(
            (events) => d.handler(events, (bytes, addr) => {
                // Address-aware push (facade demux passes spec.address):
                // one slave's fill must never enter another slave's queue
                // on a shared bus. Older bundles lack the export — legacy.
                if (addr !== undefined && addr !== null && typeof i2c_push_rx_addr === 'function') {
                    i2c_push_rx_addr(d.peripheral, addr & 0x7F, bytes);
                } else {
                    i2c_push_rx(d.peripheral, bytes);
                }
            }));
    }
    const processI2cBus = () => {
        for (const [peri, fns] of i2cGroups) {
            const events = i2c_take_events(peri);
            if (!events.length) continue;
            for (const fn of fns) { try { fn(events); } catch {} }
        }
    };

    // ── DCMI camera sensor (JS pixel source) ──
    // The DCMI model consumes one fed frame with real VSYNC/LINE/FRAME/OVR
    // semantics and drops it when fully read, so a live camera just has to
    // keep supplying frames. Unlike the bus taps this needs no registration
    // before init() — the frame slot is a global the model polls.
    const camera = ext_devices.camera || null;
    let cameraFrames = 0;
    let cameraRunning = true;
    const processCamera = () => {
        if (!camera || !cameraRunning) return;
        // `frame(n)` returns the next frame's pixels, or null/undefined to
        // leave the current one in place (a sensor running slower than the
        // step loop, which is the normal case).
        const px = camera.frame ? camera.frame(cameraFrames) : camera.pixels;
        if (!px) return;
        dcmi_feed_frame(camera.width, camera.height,
            px instanceof Uint8Array ? px : Uint8Array.from(px));
        cameraFrames++;
    };

    const processFsmcDevices = () => {
        for (const d of fsmcDevices) {
            const events = fsmc_take_events(d.bank);
            if (events.length) d.handler(events, (values) => fsmc_push_data(d.bank, Uint32Array.from(values)));
        }
    };

    // Reset hygiene for the observation plumbing (called by reset() and
    // resetCpu()): drain stale bus events + latched fault flags so nothing
    // observed pre-reset leaks into the fresh run, and re-arm the JS bus
    // parsers (a reset mid-transaction must not leave a phantom group
    // open). Display RAM (fb) and model registers persist — like silicon,
    // where the panel keeps its pixels across an MCU reset. The frame
    // counters DO reset (they are our instrumentation: a post-reset
    // `frame > 0` must mean post-reset traffic). Facade spec._st lives in
    // stm32f4.js caller specs; runners recreate specs per cell.
    const resetBusState = () => {
        try { if (typeof drain_tap_queues === 'function') drain_tap_queues(); } catch {}
        if (oled) {
            oled.inData = false; oled.needControl = false;
            oled.col = 0; oled.page = 0; oled.cmdLeft = 0; oled.frame = 0;
        }
        if (tft) {
            tft.mode = 'idle'; tft.cmdLeft = 0; tft.argBuf.length = 0; tft.frame = 0;
        }
    };

    // Full peripheral-model reset (cross-cutting sync contract: reset
    // clears everything, synchronously). Re-installs a fresh WasmSystem
    // from the same SVD + chip hint used at creation (~30-60 ms), so all
    // peripheral registers, NVIC (pending/enable/priority/SysTick period)
    // and model latches return to reset values. Deliberately NOT cleared
    // (silicon-faithful or host-owned): flash/RAM (reloaded only by
    // loadImage/bootPreset), non-volatile device content (EEPROM/flash/
    // regfile objects are re-attached, not re-seeded), the monotonic
    // instruction clock (DWT/SysTick math is delta-based), watchdog
    // reset-cause flags (silicon preserves them for RCC_CSR readout),
    // ADC overrides + GPIO input levels (host-driven config, re-applied
    // by the platform), link state (physical). JS-side queues (ETH RX,
    // inject index) are cleared by fullReset below, not here.
    const reinitModel = () => {
        try {
            if (svdXml) {
                if (typeof init_svd_chip === 'function') {
                    let hint = '';
                    try {
                        hint = String(opts.chipHint || opts.svdFile || '');
                        hint = hint.split('/').pop().split('.').slice(0, -1).join('.') || hint;
                    } catch {}
                    if (!hint) hint = 'stm32f407';
                    init_svd_chip(svdXml, hint);
                } else init_svd(svdXml);
            }
            else bindings.init();
            if (sdioBlocks > 0 && typeof sdio_bind_card === 'function') {
                try { sdio_bind_card(sdioBlocks); } catch {}
            }
        } catch {}
    };

    const processDevices = () => {
        processSpiBus();
        processI2cBus();
        if (buzzer) processBuzzer();
        // Speaker drain is the only device DOOM enables: keep its per-step
        // cost as one guarded wasm call (the FIFO is usually empty; the
        // take path copies only when samples exist). Everything else above
        // is a null check when the firmware didn't request the device.
        if (speaker) processSpeaker();
        if (rtc) processRtc();
        if (gpioWatchers.length) processGpioWatchers();
        if (fsmcDevices.length) processFsmcDevices();
        if (camera) processCamera();
    };
    // Sole CPU backend: the WASM-native Thumb-2 interpreter.
    if (typeof bindings.WasmCpu !== 'function') {
        throw new Error('emulator.js requires the WasmCpu backend (Unicorn support was removed)');
    }
    // Exception delivery (SysTick/ETH/USART IRQs, SVC/PendSV, WFI sleep)
    // happens inline in the Rust core's run loop. Translated blocks execute
    // guest code in a separate module and never touch the NVIC, so a pending
    // exception cannot be taken while one runs. The TB driver therefore hands
    // control back to the interpreter while an exception is deliverable (see
    // tbIrqGate/tbRun); delivery stays exact and translated firmware keeps
    // its speed.
    const deliverIrqs = !!(enable_irqs || irq_eth || freertos || lowpower);
    {
        // Guest exception delivery runs inline in the Rust core — no ISR
        // pump needed: stacking is exact, so no mid-instruction hazard can
        // occur.
        const wantIrqs = deliverIrqs;
        const sp0 = (firmware[0] | (firmware[1] << 8) | (firmware[2] << 16) | (firmware[3] << 24)) >>> 0;
        const pc0 = (firmware[4] | (firmware[5] << 8) | (firmware[6] << 16) | (firmware[7] << 24)) >>> 0;
        // A zeroed vector (erased/zero-filled flash) is ACCEPTED, not
        // rejected: silicon fetches the reset handler at PC=0 and takes
        // a precise BusFault into lockup, so the core does the same
        // (loud faultInfo halt on the first step) instead of the host
        // refusing to load the image.
        let dualOn = false;
        let cpu2Priv = false;
        let m0sp0 = 0, m0pc0 = 0;
        // Phase 2: the M0+ image as loaded at create, kept so
        // loadImage/bootPreset/fullReset can reapply it (phase 1 only
        // reset CPU2's pc/sp — a loadImage whose flash span covered
        // the image window would silently run stale bytes).
        let m0Image = null;
        const cpu = new bindings.WasmCpu(sp0, pc0 | 1, flash_size, ram_size);
        // H7 parts own [0, 0x10000) as ITCM RAM for data: the boot-alias
        // data window below 0x10000 must stay off there (OpenMV stacks).
        // F4/WB keep the default (alias data everywhere, flash-ignore).
        try {
            let hint = String(opts.chipHint || opts.svdFile || '').toLowerCase();
            if (!hint && svdXml) {
                // No explicit hint (direct createEmulator callers): derive
                // from the SVD device name so H7 ITCM parts still turn the
                // data alias off (OpenMV regression: default-on aliased
                // the ITCM stack into flash and zeroed return slots).
                const dev = String(svdXml).match(/<name>\s*(STM32[^\s<]*)\s*<\/name>/i);
                if (dev) hint = dev[1].toLowerCase();
            }
            if (typeof cpu.set_alias_data_low === 'function' && (hint.includes('h743') || hint.includes('h745') || hint.includes('stm32f7'))) cpu.set_alias_data_low(false);
            // STM32F7 ITCM flash alias at 0x00200000 (BF F74x/F765 link
            // .text there); typeof-guarded for older bundles.
            if (typeof cpu.set_itcm_flash_alias === 'function' && hint.includes('stm32f7')) cpu.set_itcm_flash_alias(true);
        } catch {}
        // S7a loader parameterization: move the flash window / raise the
        // boot-alias data bound BEFORE load_firmware (setup-time only in
        // the model). typeof-guarded so older wasm bundles keep the
        // historical defaults bit-identically.
        if (typeof flash_base === 'number' && typeof cpu.set_flash_base === 'function') cpu.set_flash_base(flash_base >>> 0);
        if (typeof alias_data_top === 'number' && typeof cpu.set_alias_data_top === 'function') cpu.set_alias_data_top(alias_data_top >>> 0);
        if (wantIrqs && typeof cpu.set_deliver_irqs === 'function') cpu.set_deliver_irqs(true);
        if (fpDp && typeof cpu.set_fp_dp === 'function') cpu.set_fp_dp(true);
        if (strictCm3 && typeof cpu.set_m3_strict === 'function') cpu.set_m3_strict(true);
        if (v8m && typeof cpu.set_v8m === 'function') cpu.set_v8m(true);
        if (tz && typeof cpu.set_tz === 'function') cpu.set_tz(true);
        if (typeof tzen === 'boolean' && typeof cpu.set_tzen === 'function') cpu.set_tzen(tzen);
        if (secureOnly && typeof cpu.set_secure_only === 'function') cpu.set_secure_only(true);
        if (strictCm0 && typeof cpu.set_m0_strict === 'function') cpu.set_m0_strict(true);
        // DFU-style images (vector_table != flash base, e.g. OpenMV at
        // 0x08040000): the bootloader programs SCB VTOR before jumping;
        // direct boot must do the same or exception delivery fetches
        // vectors from 0x08000000 (zeros) and IRQs vanish into ITCM.
        const pokeVtor = () => { try { if (vector_table !== 0x08000000) periph_write(0xE000ED08, 4, vector_table >>> 0); } catch {} };
        cpu.load_firmware(firmware, vector_table);
        pokeVtor();
        for (const r of extra_ram) {
            // Explicit RAM mapping (creates the region even inside a
            // peripheral-numbered range like the FSMC window, where
            // load()'s region creation is blocked); older bundles fall
            // back to the zero-fill load.
            if (typeof cpu.map_extra_ram === 'function') cpu.map_extra_ram(r.addr >>> 0, r.size >>> 0);
            else cpu.load_firmware(new Uint8Array(r.size), r.addr);
        }
        for (const seg of extra_mem) cpu.load_firmware(seg.data, seg.addr);
        // Dual-core phase 1: M0+ image + CPU2 reset vector (see opts doc).
        // Older wasm bundles without cpu2_step stay silently single-core
        // (the `dualCore` handle field reports the effective state).
        const core2Image = core2Firmware || m0Firmware;
        const core2IsM4f = core2Kind === 'm4f';
        dualOn = !!dualCore && !!(core2Image && core2Image.bytes && core2Image.bytes.length >= 8)
            && typeof cpu.cpu2_set_pc_sp === 'function' && typeof cpu.cpu2_step === 'function';
        if (dualOn) {
            const m0Bytes = core2Image.bytes instanceof Uint8Array ? core2Image.bytes : new Uint8Array(core2Image.bytes);
            // Default base stays the WB coprocessor region; H745
            // callers pass the bank2 base (0x08100000) explicitly.
            const m0Base = (core2Image.base ?? (core2IsM4f ? 0x08100000 : 0x08080000)) >>> 0;
            if (m0Base < vector_table || m0Base + m0Bytes.length > vector_table + flash_size) {
                throw new Error(`createEmulator dualCore: ${core2IsM4f ? 'CM4' : 'M0+'} image at 0x${m0Base.toString(16)} (${m0Bytes.length} B) outside flash window [0x${vector_table.toString(16)}, +${flash_size}) — raise flash_size`);
            }
            m0sp0 = (m0Bytes[0] | (m0Bytes[1] << 8) | (m0Bytes[2] << 16) | (m0Bytes[3] << 24)) >>> 0;
            m0pc0 = (m0Bytes[4] | (m0Bytes[5] << 8) | (m0Bytes[6] << 16) | (m0Bytes[7] << 24)) >>> 0;
            // Zero M0+ vector accepted like CPU1's (core faults precisely).
            cpu.load_firmware(m0Bytes, m0Base);
            m0Image = { bytes: m0Bytes, base: m0Base };
            const core2IsM55 = core2Kind === 'm55';
            if (core2IsM55) {
                // M55 profile (STM32N6 HE): wide Thumb-2 + ARMv8-M
                // (DLS/LE scalar loops). Older bundles without the
                // exports keep M0-strict defaults (dualOn still boots).
                try { if (typeof cpu.set_m0_strict2 === 'function') cpu.set_m0_strict2(false); } catch {}
                try { if (typeof cpu.set_v8m2 === 'function') cpu.set_v8m2(true); } catch {}
                try { if (typeof cpu.set_fp_dp2 === 'function') cpu.set_fp_dp2(false); } catch {}
            } else if (core2IsM4f) {
                // M4F profile: wide Thumb-2 + DP-capable FPU flag.
                // Older bundles without the exports keep M0-strict
                // defaults (the dualOn gate above still boots CPU2).
                try { if (typeof cpu.set_m0_strict2 === 'function') cpu.set_m0_strict2(false); } catch {}
                try { if (typeof cpu.set_fp_dp2 === 'function') cpu.set_fp_dp2(true); } catch {}
            } else {
                try { if (typeof cpu.set_m0_strict2 === 'function') cpu.set_m0_strict2(true); } catch {}
            }
            // Private-memory CPU2 (N6 HE): arm BEFORE cpu2_set_pc_sp so
            // the clone snapshots both images + extra_ram regions.
            if (cpu2PrivateMem && typeof cpu.set_cpu2_private_mem === 'function') {
                try { cpu.set_cpu2_private_mem(true); cpu2Priv = typeof cpu.cpu2_read32 === 'function'; } catch {}
            }
            cpu.cpu2_set_pc_sp(m0pc0, m0sp0);
        }
    // Byte-correct uc shim over the wasm memory, used by the
    // processEth/processDma mirrors below. Assigned in the wasm branch
    // below before any delivery runs (hence `let`, not `const`).
    // eslint-disable-next-line prefer-const
    let wuc = null;
        wuc = {
            mem_read: (a, s) => { const aa = Number(a), ss = Number(s); wCheckMapped(aa, ss, 'read'); return new Uint8Array(cpu.mem_read(aa, ss)); },
            mem_write: (a, d) => { const aa = Number(a), dd = new Uint8Array(d); wCheckMapped(aa, dd.length, 'write'); return cpu.mem_write(aa, dd); },
            reg_read_i32: (r) => r === 15 ? cpu.get_pc() : r === 13 ? cpu.get_sp() : cpu.get_regs()[r],
        };
        const wread32 = (a) => cpu.read32(Number(a)) >>> 0;
        const wwrite32 = (a, v) => cpu.write32(Number(a), v >>> 0);
        devRead32 = wread32;
        // Reject out-of-range MMIO (the edge-case test requires
        // mem_read/mem_write to throw, not silently drop).
        const flashBase = (typeof flash_base === 'number' ? flash_base >>> 0 : 0x08000000);
        const wMapped = (addr, len) => {
            if (addr >= flashBase && addr + len <= flashBase + flash_size) return true;
            if (addr >= 0x20000000 && addr + len <= 0x20000000 + ram_size) return true;
            if ((addr >= 0x40000000 && addr + len <= 0xB0000000) ||
                (addr >= 0xE0000000 && addr + len <= 0xE1000000)) return true;
            for (const r of extra_ram) {
                if (addr >= r.addr && addr + len <= r.addr + r.size) return true;
            }
            return false;
        };
        const wCheckMapped = (addr, len, what) => {
            if (!wMapped(addr, len)) {
                throw new Error(`WasmCpu: ${what} of unmapped address 0x${addr.toString(16)} (len ${len})`);
            }
        };
        const rxQueue = [];
        let instCount = 0;
        let lastTxLen = 0; // bytes of the last TX frame (wire pacing)
        // ── reset / boot control (host-driven, like real hardware) ──
        // resetCpu(): fullReset — fresh peripheral model + CPU back to
        //   the vector-table SP/PC (handle below). The watchdog/SYSRESET
        //   path in step() goes through watchdogReboot(): the same
        //   fullReset minus firmware reload, plus GPIO-input/RTC-backup
        //   snapshot-restore (silicon carve-outs) — peripherals do NOT
        //   keep state across a watchdog reset.
        // nrstAsserted: while true, step() is a no-op that only advances
        //   the model clock (peripherals held in reset, CPU not executing)
        //   — the NRST pin-hold half of a real reset button. Release with
        //   setNrst(false), then resetCpu() (or bootPreset()) for the edge.
        // bootPreset(image): full reboot path — reload flash + extra_mem,
        //   then reset to the (possibly new) vector table. Used by the UI
        //   Boot button and the bridge LOAD_IMAGE path. Defined here (before
        //   the wasm branch) so it closes over cpu/sp0/pc0/vector_table/
        //   extra_mem/wread32/instCount declared below — called only after
        //   construction completes.
        let nrstAsserted = false;
        // NOTE: resetCpu/bootPreset bodies live on the returned handle
        // (they need cpu/sp0/pc0/wread32 from the wasm branch below); the
        // setNrst flag itself is safe here because step() reads it late.
        const setNrst = (asserted) => { nrstAsserted = !!asserted; return nrstAsserted; };
        const isNrstAsserted = () => nrstAsserted;
        // Bound the queue against a hung guest (real NICs tail-drop
        // too): newest frames past 32 are dropped, each counted as a
        // missed frame (MFC + ROS in the model).
        const trimRxQueue = () => {
            try {
                while (rxQueue.length > 32) { rxQueue.pop(); eth_note_missed(); }
            } catch {}
        };
        // Compact mirrors of processEth/processDma for the wasm memory.
        // Shared RX delivery: WOL inspect, accept gate, checksum
        // status, snapshot, descriptor write. `force` bypasses the
        // RX-poll requirement (sleep drain: the wire delivers even
        // when the guest can't re-arm). Returns true when a frame
        // was consumed from the queue.
            const wDeliverRx = (force) => {
            if (rxQueue.length === 0) return false;
            if (!force && !eth_is_rx_poll()) return false;
            // Peek first: a busy head (or filter drop) must not consume.
            const frame = rxQueue[0];
            const len = Math.min(frame.length, E.rxStride);
            // Wake-on-LAN inspection runs before filtering (it works
            // in powerdown too); then the MAC accept filter drops
            // rejected frames with no RS/flag (like silicon).
            try { eth_check_wol(frame); } catch {}
            // Dead receiver (RE clear) drops everything past WOL
            // inspection (powerdown WOL still sees); no RS, no count.
            // TE check included: silicon needs RE for receive and TE
            // for transmit, but a TE-clear MAC never completes TX so no
            // frame can be in flight anyway — RE alone decides RX.
            try {
                if ((eth_get_maccr() & 0x4) === 0) {
                    rxQueue.shift();
                    eth_clear_rx_poll();
                    return true;
                }
            } catch {}
            // Flow-control pause: terminates here (never delivered or
            // counted) after arming the TX stall in the model.
            try {
                if (eth_pause_rx(frame)) {
                    rxQueue.shift();
                    eth_clear_rx_poll();
                    return true;
                }
            } catch {}
            let accepted = true;
            try { accepted = eth_mac_accept(frame); } catch {}
            if (!accepted) {
                rxQueue.shift();
                eth_clear_rx_poll();
                if (ENV.WASM_DBG) console.log('[wasm-rx] dropped by accept filter');
                return true;
            }
            // RX checksum status -> RDES0 IPHCE(7)/PCE(0)/ES(15), gated
            // by IPCO (engine off reports nothing, like silicon).
            // LEN RULE (silicon): RDES0[29:16] is the FRAME length but
            // the DMA never reports a runt — frames shorter than 64 B
            // (60 B payload + 4 B FCS the MAC strips) are padded to 60.
            // A 50 B loopback frame therefore reports 60 (0x3C), and
            // firmware must accept len >= its payload, not len ==.
            // FEF GATE (silicon): the checksum engine must actually RUN
            // for a frame to be "checksum-bad". With IPCO off the engine
            // is off, st==0, nothing is bad, and FEF is irrelevant — the
            // frame always delivers. Computing status unconditionally
            // and dropping on it starved every IPCO-off phase (RBUS f2
            // held forever behind a CPU-owned head: RBUS CLEAR FAIL,
            // then JABBER WD + all downstream filters).
            let rdesExtra = 0, csumBad = false;
            try {
                if (eth_ipco_on()) {
                    const st = (eth_rx_csum_status(frame) >>> 0);
                    if ((st & 1) && !(st & 2)) { rdesExtra |= 0x80; csumBad = true; }
                    if ((st & 4) && !(st & 8)) { rdesExtra |= 0x01; csumBad = true; }
                    if (csumBad) rdesExtra |= 0x8000; // ES error summary
                }
            } catch {}
            // Forward-error-frames gate: checksum-bad frames are dropped
            // unless FEF forwards them or DTCEFD disables the drop.
            if (csumBad) {
                try {
                    if (!eth_fwd_csum_bad()) {
                        rxQueue.shift();
                        eth_clear_rx_poll();
                        return true;
                    }
                } catch {}
            }
            let delivered = false;
            if (!irq_eth) {
                const idx = E.rxInjectIdx;
                E.rxInjectIdx = (E.rxInjectIdx + 1) % E.rxDescs;
                const descAddr = E.rxDesc + idx * 8;
                const bufAddr = E.rxBuf + idx * E.rxStride;
                try {
                    // Same runt-pad LEN rule as injectRxIrq above, same
                    // FS+LS status (single-buffer delivery).
                    const RDESC_FS_LS_POLL = 0x300;
                    const wire = len < 60 ? 60 : len;
                    const out = new Uint8Array(wire);
                    out.set(frame.subarray(0, len));
                    wuc.mem_write(BigInt(bufAddr), out);
                    const wb = new Uint8Array(4);
                    new DataView(wb.buffer).setUint32(0, (wire << 16) | rdesExtra | RDESC_FS_LS_POLL, true);
                    wuc.mem_write(BigInt(descAddr), wb);
                    wwrite32(E.rxFrameIdx, idx);
                    wwrite32(E.rxFrameLen, len);
                    wwrite32(E.irqFlag, wread32(E.irqFlag) | 2);
                    delivered = true;
                } catch {}
            } else {
                // IRQ-driven firmware owns its descriptor layout: deliver
                // at the polled head or hold for the next poll (RBUS).
                try {
                    delivered = injectRxIrq((a, d) => wuc.mem_write(a, d), wread32, frame, len, rdesExtra);
                } catch { delivered = false; }
            }
            if (!delivered) return false; // hold frame AND poll for retry
            rxQueue.shift();
            trimRxQueue();
            eth_clear_rx_poll();
            try { eth_rx_stall_clear(); } catch {}
            try { eth_note_rx(frame); } catch {}
            // Delivered frames pace RS by their wire time.
            try { eth_rx_wire_busy(len); } catch {}
            eth_rx_done();
            return true;
        };

        const wProcessEth = () => {
            // Emitted pause frame (MACFCR FCB/BPA with TFCE): a 64 B
            // pause frame (multicast pause DA, station SA, 0x8808/0001,
            // PT quanta) goes on the wire — or loopback, like any TX.
            // Dead wire drops it silently (no carrier, like silicon).
            try {
                const pq = eth_take_pause_tx() >>> 0;
                if (pq & 0x80000000) {
                    let linkUp = true;
                    try { linkUp = eth_link_up(); } catch {}
                    if (linkUp) {
                        const quanta = pq & 0xFFFF;
                        const sa = eth_station_addr();
                        const pf = new Uint8Array(64);
                        pf.set([0x01, 0x80, 0xC2, 0x00, 0x00, 0x01], 0);
                        for (let i = 0; i < 6; i++) pf[6 + i] = Number((sa >> BigInt(8 * (5 - i))) & 0xFFn);
                        pf[12] = 0x88; pf[13] = 0x08;
                        pf[14] = 0x00; pf[15] = 0x01;
                        pf[16] = (quanta >> 8) & 0xFF; pf[17] = quanta & 0xFF;
                        if (eth_loopback_tx()) {
                            rxQueue.push(pf);
                            trimRxQueue();
                        } else if (onTx) {
                            onTx(pf, { bufAddr: 0, len: 64 });
                        }
                    }
                }
            } catch {}
            if (eth_is_tx_poll()) {
                const descAddr = eth_get_tx_desc_addr();
                if (ENV.WASM_DBG) console.log(`[wasm-tx] poll desc=0x${descAddr.toString(16)}`);
                if (descAddr !== 0) {
                    // Descriptor-chain walk inputs: TDES1-word control
                    // (TCH/TER) + TDES3 link. Read optimistically — a
                    // short layout may not map +8/+12, in which case the
                    // walk degrades to linear (stride-sized) advance.
                    let tdes1ctrl = 0, tdes3link = 0;
                    try {
                        const dw = wuc.mem_read(BigInt(descAddr), 16);
                        const dd = new DataView(dw.buffer, dw.byteOffset, dw.byteLength);
                        tdes1ctrl = dd.getUint32(4, true) >>> 0;
                        tdes3link = dd.getUint32(12, true) >>> 0;
                    } catch {}
                    const desc = wuc.mem_read(BigInt(descAddr), 8);
                    const dv = new DataView(desc.buffer, desc.byteOffset, desc.byteLength);
                    const tdes0 = dv.getUint32(0, true);
                    const tdes1 = dv.getUint32(4, true);
                    // EMPTY-POLL GUARD: OWN set but len 0 (or null buffer)
                    // is not a frame — the guest hasn't programmed this
                    // descriptor yet. Service it as an empty completion
                    // (OWN-clear + TS, no wire, no note): silicon
                    // completes zero-length descriptors the same way,
                    // and dropping the poll WITHOUT completing would
                    // wedge the guest's TX wait (its OWN bit never
                    // clears — observed: 46 back-to-back re-polls of
                    // len-0x2E while the guest spun).
                    if ((tdes0 & 0x80000000) && ((tdes0 & 0x3FFF) === 0 || (tdes1 & 0xFFFFFFFC) === 0)) {
                        const wb = new Uint8Array(4);
                        new DataView(wb.buffer).setUint32(0, tdes0 & ~0x80000000, true);
                        wuc.mem_write(BigInt(descAddr), wb);
                        eth_clear_tx_poll();
                        eth_tx_done();
                        if (!irq_eth) wwrite32(E.irqFlag, wread32(E.irqFlag) | 1);
                    } else if (tdes0 & 0x80000000) {
                        const bufAddr = tdes1 & 0xFFFFFFFC;
                        const bufSize = tdes0 & 0x3FFF;
                        if (ENV.WASM_DBG) console.log(`[wasm-tx] tdes0=0x${tdes0.toString(16)} buf=0x${bufAddr.toString(16)} len=${bufSize}`);
                        let linkUp = true, captured = false, txJabber = false, txDeadWire = false, txEc = 0;
                        try { linkUp = eth_link_up(); } catch {}
                        if (!linkUp) {
                            txDeadWire = true;
                            // Dead wire: NC status, nothing on the wire.
                            // Completion still raises TS (error completion,
                            // like silicon) — the driver learns it from NC.
                            const wb = new Uint8Array(4);
                            new DataView(wb.buffer).setUint32(0, (tdes0 & ~0x80000000) | 0x400, true);
                            wuc.mem_write(BigInt(descAddr), wb);
                        } else {
                        let ttss = 0;
                        let jlim = 2048;
                        try { jlim = eth_tx_jabber_limit() >>> 0; } catch {}
                        if (bufAddr !== 0 && bufSize > jlim) {
                            txJabber = true;
                            // Jabber (over the WD limit): JT status, TS
                            // error completion, nothing on the wire.
                            const wb = new Uint8Array(4);
                            new DataView(wb.buffer).setUint32(0, (tdes0 & ~0x80000000) | 0x4000, true);
                            wuc.mem_write(BigInt(descAddr), wb);
                            try { eth_note_jabber(); } catch {}
                        } else if (bufAddr !== 0 && bufSize > 0 && bufSize <= jlim) {
                            captured = true;
                            lastTxLen = bufSize;
                            const pkt = new Uint8Array(wuc.mem_read(BigInt(bufAddr), bufSize));
                            // Checksum offload: TDES0 CIC[23:22] inserts IP
                            // (+TCP/UDP/ICMP) checksums before capture.
                            txInsertCsum(pkt, (at, v) => {
                                wuc.mem_write(BigInt(bufAddr + at), new Uint8Array([(v >> 8) & 0xFF, v & 0xFF]));
                            }, (tdes0 >>> 22) & 3);
                            // TX timestamp snapshot (TTSE + PTP TSE + event
                            // message filter): silicon snapshots only PTP
                            // event messages (Sync/Delay_Req/Pdelay_Req/
                            // Pdelay_Resp — ethertype 0x88F7, or UDP dport
                            // 319/320). A TTSE data frame (like the feat
                            // UDP probe) gets TTSS=0 and no TDES6/7 write —
                            // the old code stamped every TTSE frame.
                            if ((tdes0 & 0x02000000) && eth_ptp_tse() && ptpIsEvent(pkt)) {
                                const sb = new Uint8Array(8);
                                const sdv = new DataView(sb.buffer);
                                sdv.setUint32(0, eth_ptp_sec(), true);
                                sdv.setUint32(4, eth_ptp_sub(), true);
                                wuc.mem_write(BigInt(descAddr + 24), sb);
                                ttss = 0x20000; // TTSS status
                            }
                            // SARC (MACCR[29:28] insert/replace): the MAC stamps
                            // the station address into the on-wire frame
                            // (guest buffer keeps the original bytes).
                            try {
                                const sarc = eth_tx_sarc() >>> 0;
                                if ((sarc === 2 || sarc === 3) && pkt.length >= 12) {
                                    const sa = eth_station_addr();
                                    for (let i = 0; i < 6; i++) {
                                        pkt[6 + i] = Number((sa >> BigInt(8 * (5 - i))) & 0xFFn);
                                    }
                                }
                            } catch {}
                            // MAC loopback (LM): internal only, never on
                            // the wire; ROD filtering happens at accept().
                            if (eth_loopback_tx()) {
                                rxQueue.push(pkt.slice());
                                trimRxQueue();
                            } else if (onTx) {
                                onTx(pkt, { bufAddr, len: bufSize });
                            }
                        }
                        // Shared normal-completion writeback (NOT for jabber:
                        // the JT word above is final — falling through here
                        // would overwrite JT with a normal completion).
                        if (!txJabber) {
                        const wb = new Uint8Array(4);
                        // Single-node collision report: an armed collision
                        // ORs EC + CC=15 into the writeback, but only in
                        // half-duplex (silicon never collides full-duplex).
                        // NOTE: `txEc` is function-scope (declared with
                        // linkUp/captured above) — the MMC note below the
                        // block reads it. Do NOT re-scope it here (a
                        // block-local `let ec` throws ReferenceError at the
                        // note call, swallowed by its catch — that silenced
                        // ALL TX counting once before).
                        txEc = 0;
                        try {
                            // NOTE: (x & MASK) === 0 needs the inner parens —
                            // & binds looser than === in JS.
                            // Single take() call: it is one-shot, and even
                            // logging it would consume the arm.
                            const tk = eth_take_collision();
                            if (tk && ((eth_get_maccr() & 0x800) === 0)) txEc = 0x100 | (0xF << 3);
                        } catch {}
                        // CSMA/CD deferral: half-duplex TX while a receive
                        // still occupies the wire reports DB (TS normal).
                        try {
                            const df = eth_tx_deferred();
                            if (df) txEc |= 0x1;
                        } catch {}
                        new DataView(wb.buffer).setUint32(0, (tdes0 & ~0x80000000) | 0x20000000 | ttss | txEc, true);
                        wuc.mem_write(BigInt(descAddr), wb);
                        } // end if (!txJabber) normal writeback
                        } // end link-up else (normal + jabber writeback)
                        if (captured) {
                            try { eth_note_tx((txEc & 0x100) !== 0); } catch {}
                        }
                        // Chain step: where does the DMA go AFTER this
                        // descriptor? (TCH = TDES3 link, TER = ring wrap
                        // to the TX list base, else the SAME descriptor —
                        // single-descriptor guests must stay put, see the
                        // RX chain-step note.) The walk is per descriptor
                        // so ring + chained layouts traverse like silicon;
                        // a stale (OWN-clear) re-poll still drops below.
                        let nextTx = descAddr;
                        try {
                            if (typeof eth_desc_next === 'function') {
                                if ((tdes1ctrl & 0x300000) !== 0) {
                                    nextTx = eth_desc_next(true, tdes1ctrl, descAddr, tdes3link, descAddr, 16) >>> 0;
                                }
                            } else if (tdes1ctrl & 0x100000) nextTx = tdes3link >>> 0;
                            else if (tdes1ctrl & 0x200000) nextTx = descAddr;
                        } catch {}
                        eth_clear_tx_poll();
                        // Re-signal at the walked address when the chain
                        // continues past this descriptor (TCH/TER set):
                        // silicon consumes one poll per descriptor, so the
                        // next service step must start at nextTx, not at a
                        // stale re-poll of the just-completed word.
                        // Single-descriptor guests (no TCH/TER) stay put:
                        // no re-signal, the guest re-polls the same head.
                        try {
                            if (nextTx !== descAddr) eth_signal_tx_poll(nextTx);
                        } catch {}
                        // Wire pacing: TS completion waits for the frame's
                        // wire time (normal path only — jabber/dead-wire
                        // use done_now below, empty never reaches here).
                        try { if (captured) eth_tx_wire_busy(lastTxLen); } catch {}
                        try {
                            if (txDeadWire || txJabber) eth_tx_done_now();
                            else eth_tx_done();
                        } catch { try { eth_tx_done(); } catch {} }
                        if (!irq_eth) wwrite32(E.irqFlag, wread32(E.irqFlag) | 1);
                    } // end OWN-bit branch (descAddr serviced)
                    // OWN set but empty (len 0 / null buffer): the
                    // guard above already completed it (OWN-clear +
                    // TS). Nothing more to do. (else-if form would trip
                    // no-dupe-else-if against the guard's OWN test above
                    // — the guard returns, so a flat second test is
                    // correct and lint-clean.)
                    if (tdes0 & 0x80000000) {
                        eth_clear_tx_poll();
                        return;
                    }
                    // OWN clear: stale re-poll of an already-completed
                    // descriptor. Drop the poll, complete nothing (the
                    // frame's TS already fired when OWN cleared).
                    eth_clear_tx_poll();
                    return;
                } // end descAddr !== 0
                // descAddr === 0 (poll armed before DMATDLAR programmed):
                // nothing to service; drop the poll.
                eth_clear_tx_poll();
                return;
            } // end if (eth_is_tx_poll())
            if (eth_is_rx_poll() && rxQueue.length > 0) wDeliverRx(false);
            // Stale polls (armed, queue empty) are dropped: delivery then
            // requires a poll armed after the frame queued. All firmware
            // re-arms periodically while waiting, so nothing is lost — and
            // a synchronously-queued reply (e.g. a WOL trigger's magic)
            // can no longer be delivered before the guest sleeps on it
            // (pre-sleep delivery lets the guest consume the IRQ62 wake
            // before WFI, then it sleeps forever — observed STOP hang).
            else if (eth_is_rx_poll()) { try { eth_clear_rx_poll(); } catch {} }
        };
        const wIsPeriph = (a) => (a >= 0x40000000 && a < 0xB0000000) || (a >= 0xE0000000 && a < 0xE1000000);
        // MDMA packet transform mirror (mdma.rs pack_block): mode 1 =
        // PKE pack/unpack right-aligned; 2 = PAM00 right zero-pad;
        // 3 = PAM01 right sign-extend; 4 = PAM10 left-align. Input is
        // the SOURCE byte stream (`size` bytes); output length differs
        // whenever SSIZE != DSIZE (the model's DAR advance already
        // accounts for the packed length).
        const wPackBlock = (data, ssize, dsize, mode) => {
            const src = data instanceof Uint8Array ? data : new Uint8Array(data);
            if (!mode || !ssize || !dsize) return src;
            const out = [];
            if (mode === 1 && ssize < dsize) {
                for (let i = 0; i < src.length; i += dsize) {
                    for (let j = 0; j < dsize; j++) out.push(j < src.length - i ? src[i + j] : 0);
                }
                return Uint8Array.from(out);
            }
            const n = Math.floor(src.length / ssize);
            for (let e = 0; e < n; e++) {
                let v = 0;
                for (let i = 0; i < ssize; i++) v |= src[e * ssize + i] << (8 * i);
                v >>>= 0;
                if (mode === 3) {
                    const bits = ssize * 8;
                    if (v & (1 << (bits - 1))) v |= (~0 << bits) >>> 0;
                } else if (mode === 4) {
                    if (dsize >= ssize) v = (v << (8 * (dsize - ssize))) >>> 0;
                    else {
                        for (let i = 0; i < dsize; i++) out.push(src[e * ssize + (ssize - dsize) + i]);
                        continue;
                    }
                }
                for (let i = 0; i < dsize; i++) out.push((v >>> (8 * i)) & 0xFF);
            }
            return Uint8Array.from(out);
        };
        // MDMA endianness-exchange mirror (mdma.rs endian_block):
        // per destination element, BEX swaps bytes in each halfword,
        // HEX halfwords in each word, WEX words in a doubleword.
        const wEndianBlock = (data, width, mask) => {
            const src = data instanceof Uint8Array ? data : new Uint8Array(data);
            if (!mask || !width) return src;
            const out = new Uint8Array(src);
            for (let base = 0; base < src.length; base += width) {
                const n = Math.min(width, src.length - base);
                for (let p = 0; p < n; p++) {
                    let q = p;
                    if ((mask & 1) && (p ^ 1) < n) q ^= 1;
                    if ((mask & 2) && (p ^ 2) < n) q ^= 2;
                    if ((mask & 4) && (p ^ 4) < n) q ^= 4;
                    out[base + p] = src[base + q];
                }
            }
            return out;
        };
        // GPDMA SBX mirror (mdma.rs sbx_block): swap the middle
        // bytes of each 4-byte source element (pre-PAM); ignored
        // for narrower source widths.
        const wSbxBlock = (data, ssize) => {
            const src = data instanceof Uint8Array ? data : new Uint8Array(data);
            if (ssize !== 4) return src;
            const out = new Uint8Array(src);
            for (let i = 0; i + 2 < out.length; i += 4) {
                const t = out[i + 1]; out[i + 1] = out[i + 2]; out[i + 2] = t;
            }
            return out;
        };
        // GPDMA burst/block segment walk mirror (gpdma.rs
        // desc_segments): [addr,len] per programmed burst in stream
        // order — contiguous advance inside a burst iff inc, signed
        // burst jump after each completed (non-shortened) burst,
        // signed block jump after each block.
        const wDescSegments = (base, total, burst, block, nb, inc, burstOff, blockOff) => {
            const segs = [];
            if (!burst || !block || !nb || !total) return segs;
            let addr = base | 0, remaining = total;
            for (let b = 0; b < nb && remaining > 0; b++) {
                let inBlock = Math.min(block, remaining);
                while (inBlock > 0) {
                    const len = Math.min(burst, inBlock);
                    segs.push([addr >>> 0, len]);
                    addr = (addr + (inc ? len : 0)) | 0;
                    if (len === burst) addr = (addr + burstOff) | 0;
                    inBlock -= len; remaining -= len;
                }
                addr = (addr + blockOff) | 0;
            }
            return segs;
        };
        // USART DR addresses (base+4): peri->mem DMA completions are
        // gated on actually-queued RX bytes. Silicon DMA advances one
        // beat per received byte; phantom-completing with zeros on an
        // empty queue desyncs byte-stream parsers (Pybricks prime BT
        // HCI: btstack H4 transport consumed phantom zero bytes as
        // packet types and never accepted the real HCI_Reset reply).
        const USART_DR = new Set([0x40011004, 0x40004404, 0x40004804, 0x40004c04, 0x40005004, 0x40008004]);
        const wProcessDma = () => {
            const count = dma_get_pending_count();
            // Peek without consuming so gated transfers stay staged.
            const peeked = [];
            const canPeek = typeof dma_peek_pending === 'function';
            for (let i = 0; i < count; i++) {
                const pending = canPeek ? dma_peek_pending(i) : null;
                if (pending && pending.length >= 5) peeked.push({ idx: i, pending });
            }
            if (!canPeek) {
                for (let i = 0; i < count; i++) {
                    const pending = dma_get_pending(0);
                    if (pending.length >= 5) peeked.push({ idx: i, pending, taken: true });
                }
            }
            // Service memory->peripheral streams BEFORE peripheral->
            // memory ones: a full-duplex DMA exchange (SPI TX+RX pair)
            // clocks its TX bytes first, and the RX stream then drains
            // the model's RX FIFO in order. Servicing in stage order
            // (guest enables RX first) read an empty FIFO into zeros.
            const ordered = [
                ...peeked.filter((e) => e.pending[0] !== 0),
                ...peeked.filter((e) => e.pending[0] === 0),
            ];
            const takenIdx = new Set();
            for (const entry of ordered) {
                const pending = entry.pending;
                // UART RX gate: leave the transfer staged until at
                // least `size` bytes are actually queued (silicon
                // completes the DMA only after NDTR beats). Seat
                // resolution is the model's (uart_rx_available_at:
                // DR+4 F4-layout, RDR+0x24 wb-layout); the old JS-side
                // F4-only seat set missed every wb-layout console
                // (H7/F7/WB/G4/L4/U5/H5/N6), whose CIRC RX DMA then
                // completed instantly every drain and stormed its
                // IRQ forever (PX4 FMUv6C §70 lane: DMA2S1/IRQ57
                // re-taken every ~134 insts, thread starved at fine
                // cadences; the pend itself was never lost).
                if (!entry.taken && pending[0] === 0 && pending[5]) {
                    let rxAv = -1;
                    if (typeof uart_rx_available_at === 'function') {
                        rxAv = uart_rx_available_at(pending[5] || 0);
                    } else if (USART_DR.has(pending[5] || 0) && typeof uart_rx_available === 'function') {
                        rxAv = uart_rx_available((pending[5] || 0) - 4);
                    }
                    if (rxAv >= 0 && rxAv < Math.min(pending[4] || 0, 64)) continue;
                }
                // I2C RX gate (Crazyflie cf2 RX ownership): a transfer
                // staged at DMA_Cmd — before START, before CR2.DMAEN —
                // must not drain stale DR at this step boundary. The
                // Rust memory owner drains READY I2C reads in-step at
                // the DMAEN write (service_sync_dma); this gate holds
                // the queue until the wire phase (DMAEN + master-read
                // ADDR, slot-typed i2c_rx_dma_ready_at: -1 = not an
                // I2C DR seat, 0 = seat not ready, 1 = ready). Ready
                // transfers the Rust drain missed (no store boundary
                // after the phase began) still drain here as fallback.
                if (!entry.taken && pending[0] === 0 && pending[5] && typeof i2c_rx_dma_ready_at === 'function') {
                    if (i2c_rx_dma_ready_at(pending[5] || 0) === 0) continue;
                }
                // SDIO TX wire-phase gate (PX4 mkfatfs §285 residuals):
                // a Write-direction transfer to an SDIO FIFO port must
                // not TC before its wire window elapses. The Rust
                // memory owner drains ready transfers in-step at the
                // window (service_sync_dma); this gate holds state-0
                // transfers staged (slot-typed sdio_tx_dma_ready_at:
                // -1 = not an SDIO FIFO seat, 0 = window open,
                // 1/2 = elapsed/legacy drain as fallback for TB and
                // deliver-off slices that never see the boundary).
                if (!entry.taken && pending[0] === 1 && pending[5] && typeof sdio_tx_dma_ready_at === 'function') {
                    if (sdio_tx_dma_ready_at(pending[5] || 0) === 0) continue;
                }
                if (!entry.taken) {
                    let curIdx = entry.idx;
                    for (const t of takenIdx) if (t < entry.idx) curIdx--;
                    const taken = dma_get_pending(curIdx);
                    takenIdx.add(entry.idx);
                    if (!taken || taken.length < 5) continue;
                }
                const dir = pending[0], stream = pending[1], src = pending[2], dst = pending[3], size = pending[4];
                const peri_addr = pending[5] || 0;
                const peripheral = pending[6] || 0;
                if (globalThis.__PX4_DMA_LOG__ && peri_addr === 0x40012c80) console.log(`[SDIO-DMA] dir=${dir} stream=${stream} src=0x${src.toString(16)} dst=0x${dst.toString(16)} size=${size} pc=0x${(cpu.get_pc() >>> 0).toString(16)}`);
                try {
                    // MDMA packet packing (pending[9]=DSIZE, [10]=mode;
                    // mdma.rs pack_block is the authority — this is its
                    // JS mirror for the peripheral/fallback drains).
                    const dSize = pending[9] || 0, packMode = pending[10] || 0;
                    const pSize = pending[8] || 4;
                    const pack = (bytes) => packMode > 0 && dSize > 0
                        ? wPackBlock(bytes, pSize, dSize, packMode) : bytes;
                    // MDMA increment offsets + endianness exchange
                    // (pending[12]=src_stride, [13]=dst_stride,
                    // [14]=flags|mask<<2|width<<5; mdma.rs stage() is
                    // the authority — this mirrors the Rust drain).
                    const exMode = pending.length > 14 ? (pending[14] || 0) : 0;
                    const srcStrided = (exMode & 1) !== 0, dstStrided = (exMode & 2) !== 0;
                    const endianMask = (exMode >> 2) & 7, endianWidth = (exMode >> 5) & 7;
                    const sStride = pending.length > 12 ? (pending[12] | 0) : 0;
                    const dStride = pending.length > 13 ? (pending[13] | 0) : 0;
                    // GPDMA exchange + burst/block descriptor
                    // (pending[15]=exch, [16]=src_burst, [17]=dst_burst,
                    // [18]=sao, [19]=dao, [20]=brsao, [21]=brdao,
                    // [22]=block_src, [23]=nblocks, [24]=sinc|dinc<<1;
                    // gpdma.rs stage() — descriptor active iff [16] != 0).
                    const gExch = pending.length > 15 ? (pending[15] || 0) : 0;
                    const descActive = pending.length > 16 && (pending[16] || 0) !== 0;
                    const srcBurst = descActive ? (pending[16] || 0) : 0;
                    const dstBurst = descActive ? (pending[17] || 0) : 0;
                    const sao = descActive ? (pending[18] | 0) : 0;
                    const dao = descActive ? (pending[19] | 0) : 0;
                    const brsao = descActive ? (pending[20] | 0) : 0;
                    const brdao = descActive ? (pending[21] | 0) : 0;
                    const blockSrc = descActive ? (pending[22] || 0) : 0;
                    const nblocks = descActive ? (pending[23] || 0) : 0;
                    const gFlags = descActive ? (pending[24] || 0) : 0;
                    const gSinc = (gFlags & 1) !== 0, gDinc = (gFlags & 2) !== 0;
                    const xform = (bytes) => {
                        let p = (gExch & 1) ? wSbxBlock(bytes, pSize) : bytes;
                        p = pack(p);
                        if (endianMask && endianWidth) p = wEndianBlock(p, endianWidth, endianMask);
                        // GPDMA DBX/DHX/DWX post-PAM (same permute as
                        // the MDMA endian mirror per dst element).
                        const gMask = ((gExch >> 1) & 1) | (((gExch >> 2) & 1) << 1) | (((gExch >> 3) & 1) << 2);
                        if (gMask) {
                            const dstElem = packMode > 0 && dSize > 0 ? dSize : pSize;
                            p = wEndianBlock(p, dstElem, gMask);
                        }
                        return p;
                    };
                    const gatherMem = (addr, ok) => {
                        if (descActive) {
                            // Per-segment GTZC judge (attr is in scope
                            // by call time); denied segment reads 0.
                            const out = new Uint8Array(size);
                            let cur = 0;
                            for (const [a, len] of wDescSegments(addr, size, srcBurst, blockSrc, nblocks, gSinc, sao, brsao)) {
                                let segOk = ok;
                                if (segOk && (attr & 8) !== 0 && typeof gtzc_judge_dma === 'function') {
                                    segOk = gtzc_judge_dma(a, len, false, (attr & 1) !== 0, (attr & 4) !== 0) === 0;
                                }
                                if (segOk) out.set(wuc.mem_read(BigInt(a), len), cur);
                                cur += len;
                            }
                            return out;
                        }
                        if (!srcStrided) return ok ? wuc.mem_read(BigInt(src), size) : new Uint8Array(size);
                        if (!ok) return new Uint8Array(size);
                        const ew = Math.max(1, pSize), n = Math.ceil(size / ew), parts = [];
                        for (let i = 0; i < n; i++) parts.push(wuc.mem_read(BigInt(((addr + i * sStride) >>> 0)), ew));
                        const all = new Uint8Array(n * ew);
                        parts.forEach((p, i) => all.set(p, i * ew));
                        return all.slice(0, size);
                    };
                    const scatterMem = (addr, bytes) => {
                        if (descActive) {
                            // Packed per-block length (mirrors the
                            // Rust judge dstLen law per block).
                            let blockDst = blockSrc;
                            if (packMode > 0 && dSize > 0 && pSize > 0) {
                                blockDst = (packMode === 1 && pSize < dSize)
                                    ? Math.ceil(blockSrc / dSize) * dSize
                                    : Math.floor(blockSrc / pSize) * dSize;
                            }
                            let cur = 0;
                            for (const [a, len] of wDescSegments(addr, bytes.length, dstBurst, blockDst, nblocks, gDinc, dao, brdao)) {
                                let segOk = true;
                                if ((attr & 8) !== 0 && typeof gtzc_judge_dma === 'function') {
                                    segOk = gtzc_judge_dma(a, len, true, (attr & 2) !== 0, (attr & 4) !== 0) === 0;
                                }
                                if (segOk) wuc.mem_write(BigInt(a), bytes.slice(cur, cur + len));
                                cur += len;
                            }
                            return;
                        }
                        if (!dstStrided) { wuc.mem_write(BigInt(addr), bytes); return; }
                        const dw = Math.max(1, packMode > 0 && dSize > 0 ? dSize : pSize);
                        for (let j = 0, off = 0; off < bytes.length; j++, off += dw) {
                            wuc.mem_write(BigInt(((addr + j * dStride) >>> 0)), bytes.slice(off, off + dw));
                        }
                    };
                    // DMA-master GTZC judge (§dmaattr): pending[11] packs
                    // src_secure | dst_secure<<1 | privileged<<2 |
                    // enforcement<<3 (stage-time snapshot, Rust side).
                    // Denied read -> zeros (peripheral FIFO not consumed);
                    // denied write -> dropped. Inert when bit3 is clear.
                    const attr = pending[11] || 0;
                    let rdOk = true, wrOk = true;
                    if ((attr & 8) !== 0 && typeof gtzc_judge_dma === 'function') {
                        let dstLen = size;
                        if (packMode > 0 && dSize > 0 && pSize > 0) {
                            dstLen = (packMode === 1 && pSize < dSize)
                                ? Math.ceil(size / dSize) * dSize
                                : Math.floor(size / pSize) * dSize;
                        }
                        rdOk = gtzc_judge_dma(src, size, false, (attr & 1) !== 0, (attr & 4) !== 0) === 0;
                        wrOk = gtzc_judge_dma(dst, dstLen, true, (attr & 2) !== 0, (attr & 4) !== 0) === 0;
                    }
                    if (dir === 2 || !peripheral || !wIsPeriph(peri_addr)) {
                        const data = gatherMem(src, rdOk);
                        // Descriptor jobs judge per segment inside
                        // the walk; the global range gate is legacy.
                        if (wrOk || descActive) scatterMem(dst, xform(data));
                    } else if (dir === 0) {
                        let data;
                        if (srcStrided) {
                            if (rdOk) {
                                const ew = Math.max(1, pSize), n = Math.ceil(size / ew), parts = [];
                                for (let i = 0; i < n; i++) {
                                    parts.push(dma_periph_read(((peri_addr + i * sStride) >>> 0), ew, false, ew));
                                }
                                const all = new Uint8Array(n * ew);
                                parts.forEach((p, i) => all.set(p instanceof Uint8Array ? p : new Uint8Array(p), i * ew));
                                data = all.slice(0, size);
                            } else {
                                data = new Uint8Array(size);
                            }
                        } else {
                            data = rdOk
                                ? dma_periph_read(peri_addr, size, (pending[7] || 0) === 1, pSize)
                                : new Uint8Array(size);
                        }
                        if (wrOk || descActive) scatterMem(dst, xform(data));
                    } else {
                        const chunk = packMode > 0 && dSize > 0 ? dSize : pSize;
                        const data = xform(gatherMem(src, rdOk));
                        if (wrOk) {
                            if (dstStrided) {
                                const dw = Math.max(1, chunk);
                                for (let j = 0, off = 0; off < data.length; j++, off += dw) {
                                    const piece = data.slice(off, off + dw);
                                    dma_periph_write(((peri_addr + j * dStride) >>> 0), piece, false, piece.length);
                                }
                            } else {
                                dma_periph_write(peri_addr, data, (pending[7] || 0) === 1, chunk);
                            }
                        }
                    }
                } catch (e) { /* ignore */ }
                dma_set_completed(stream, true);
            }
        };
        // Flash erase completion (restored post-§23: the imports survived the
        // rewrite but the drain didn't, stalling flash_test at BSY forever).
        // The model holds BSY until the driver applies the queued fill.
        const wProcessFlash = () => {
            try {
                const q = flash_take_erase();
                if (q && q.length >= 2) {
                    try { cpu.flash_fill_erase(q[0] >>> 0, q[1] >>> 0); } catch {}
                    try { flash_erase_applied(); } catch {}
                }
            } catch {}
            // WB0 FLASH_CTRL program queue: [addr, count, w0..w3] with
            // NOR semantics via flash_program_word, then confirm.
            try {
                const p = flash_take_program();
                if (p && p.length >= 2) {
                    const addr = p[0] >>> 0, n = p[1] >>> 0;
                    for (let i = 0; i < n && i < 4; i++) {
                        try { cpu.flash_program_word((addr + i * 4) >>> 0, p[2 + i] >>> 0); } catch {}
                    }
                    try { flash_program_applied(); } catch {}
                }
            } catch {}
        };
        // DMA2D Chrom-ART job: gather source lines from guest RAM, convert/
        // blend them through the model helpers, scatter output lines honoring
        // the OR line offsets, then complete (TCIF + IRQ56 when TCIE is set).
        const dma2dBpp = (cm) => cm === 0 ? 4 : cm === 1 ? 3 : 2;
        const wProcessDma2d = () => {
            let job;
            try { job = dma2d_take_job(); } catch { return; }
            if (!job || job.length < 16) return;
            const j = Array.from(job, (v) => v >>> 0);
            const [mode, w, h, fgA, fgCM, fgOff, bgA, bgCM, bgOff, outA, outCM, outOff, ocolr, fgAlpha] = j;
            // DMA-master attrs (§dmaattr): word14 = secure | enforce<<1,
            // word15 = privileged (TZSC DMA2DSEC/DMA2DPRIV snapshot at
            // START). Per-line judge when the enforce bit is set:
            // denied read -> zero line, denied write -> line dropped.
            const dSec = (j[14] & 1) !== 0, dEnf = (j[14] & 2) !== 0, dPriv = (j[15] & 1) !== 0;
            const dJudge = (addr, len, wr) => !dEnf || typeof gtzc_judge_dma !== 'function'
                || gtzc_judge_dma(addr, len, wr, dSec, dPriv) === 0;
            const dRead = (addr, len) => dJudge(addr, len, false)
                ? wuc.mem_read(BigInt(addr >>> 0), len) : new Uint8Array(len);
            const dWrite = (addr, bytes) => {
                if (dJudge(addr, bytes.length, true)) wuc.mem_write(BigInt(addr >>> 0), bytes);
            };
            try {
                const ob = dma2dBpp(outCM);
                if (mode === 0) {
                    // M2M: raw 32-bit word copy with line offsets.
                    for (let y = 0; y < h; y++) {
                        const src = dRead(fgA + y * (w + fgOff) * 4, w * 4);
                        dWrite(outA + y * (w + outOff) * 4,
                            new Uint8Array(src.buffer, src.byteOffset, w * 4));
                    }
                } else if (mode === 3) {
                    // R2M: OCOLR is an ARGB8888 constant; convert it once to
                    // the output format, then fill every line.
                    const src = new Uint8Array([(ocolr & 255), ((ocolr >> 8) & 255), ((ocolr >> 16) & 255), ((ocolr >>> 24) & 255)]);
                    const px = dma2d_convert(0, outCM, 1, 1, src);
                    const line = new Uint8Array(w * ob);
                    for (let x = 0; x < w; x++) line.set(px, x * ob);
                    for (let y = 0; y < h; y++) {
                        dWrite(outA + y * (w + outOff) * ob, line);
                    }
                } else if (mode === 1) {
                    // M2M+PFC: convert FG lines.
                    const fb = dma2dBpp(fgCM);
                    for (let y = 0; y < h; y++) {
                        const src = dRead(fgA + y * (w + fgOff) * fb, w * fb);
                        const out = dma2d_convert(fgCM, outCM, w, 1,
                            new Uint8Array(src.buffer, src.byteOffset, w * fb));
                        dWrite(outA + y * (w + outOff) * ob, out);
                    }
                } else {
                    // M2M+blend: FG over BG, one line per convert call.
                    const fb = dma2dBpp(fgCM), bb = dma2dBpp(bgCM);
                    for (let y = 0; y < h; y++) {
                        const fgs = dRead(fgA + y * (w + fgOff) * fb, w * fb);
                        const bgs = dRead(bgA + y * (w + bgOff) * bb, w * bb);
                        const out = dma2d_blend(fgCM, bgCM, outCM, w, 1, fgAlpha,
                            new Uint8Array(fgs.buffer, fgs.byteOffset, w * fb),
                            new Uint8Array(bgs.buffer, bgs.byteOffset, w * bb));
                        dWrite(outA + y * (w + outOff) * ob, out);
                    }
                }
            } catch {}
            try { dma2d_job_done(); } catch {}
        };
        // Full reboot path shared by reset/resetCpu/loadImage/bootPreset:
        // fresh peripheral model + drained JS queues + CPU back to the
        // vector-table SP/PC (fault flags cleared by reset_cpu, tap/fault
        // channels by resetBusState, instCount re-zeroed). Also fixes a
        // latent bug where reset() never zeroed instCount.
        const fullReset = (sp, pc) => {
            try { reinitModel(); } catch {}
            // reinitModel's reset_globals clears the v8-M/TZ profile
            // latches (system atomics paired with this persistent CPU
            // object): re-apply the creation profile or MPU attribution
            // decodes v8 regions as v7 (Device) and faults unaligned
            // accesses the guest legitimately makes (AE3 REPL eval:
            // CFSR UNALIGNED with CCR.UNALIGN_TRP=0, proven in
            // .pw-scratch/ae3usb/probe12.log).
            try {
                if (v8m && typeof cpu.set_v8m === 'function') cpu.set_v8m(true);
                if (tz && typeof cpu.set_tz === 'function') cpu.set_tz(true);
                if (typeof tzen === 'boolean' && typeof cpu.set_tzen === 'function') cpu.set_tzen(tzen);
                if (secureOnly && typeof cpu.set_secure_only === 'function') cpu.set_secure_only(true);
            } catch {}
            try { rxQueue.length = 0; } catch {}
            try { E.rxInjectIdx = 0; } catch {}
            lastTxLen = 0;
            try { cpu.wake(); } catch {}
            try { cpu.reset_cpu(sp, pc | 1); } catch {}
            // Phase 2: CPU2 back to its reset vector AND its image
            // bytes reapplied (loadImage/bootPreset reload CPU1 flash;
            // without this a wide CPU1 image could clobber the M0+
            // window and CPU2 would run the clobbered bytes).
            try {
                if (dualOn && m0pc0) {
                    if (m0Image) cpu.load_firmware(m0Image.bytes, m0Image.base);
                    // Private-mem CPU2 runs on its clone: reapply there too.
                    if (cpu2Priv && m0Image && typeof cpu.load_firmware2 === 'function') {
                        try { cpu.load_firmware2(m0Image.bytes, m0Image.base); } catch {}
                    }
                    cpu.cpu2_set_pc_sp(m0pc0, m0sp0);
                }
            } catch {}
            instCount = 0;
            resetBusState();
        };
        // Watchdog / SYSRESETREQ reboot: silicon performs a full chip
        // reset (peripherals to reset values, queues empty) — the old
        // cpu.reset_cpu-only path leaked UART RX bytes, NVIC pending
        // bits, SysTick LOAD and staged DMA transfers into the rebooted
        // guest (probe-proven, .pw-scratch/iwdghunt/probe3.mjs). Route
        // through fullReset (model reinit, no firmware reload) with two
        // silicon carve-outs snapshot/restored around the reinit:
        // host-driven GPIO input levels (external pins are not reset by
        // an MCU reset) and the RTC backup domain (TR/DR/BKPR survive
        // IWDG-class resets on silicon; F2/F4 layout only). Reset-cause
        // bits need no carve-out: they live in process-global atomics
        // init_svd never clears (the firmware's RMVF write clears them).
        // instCount stays cumulative across the reboot (facade deltas);
        // the model clock is monotonic by design. §104 follow-up.
        const watchdogReboot = () => {
            tbWatchdogPending = false;
            // Snapshot harness-driven inputs as packed words (low16 =
            // levels, high16 = driven mask via gpio_input_snapshot).
            // Only DRIVEN pins are restored after the reinit below:
            // replaying every pin through gpio_set_input would mark
            // undriven pins driven-low and permanently break PUPDR
            // pull resolution (MicroPython WB55 USRSW census).
            // Old-wasm fallback (no snapshot export): level bits only,
            // restored at level 1 — driven-low pins become undriven
            // (lesser evil vs poisoning every pull-up).
            let gpioSnap = null;
            try {
                if (typeof gpio_input_snapshot === 'function' && typeof gpio_set_input === 'function') {
                    gpioSnap = [];
                    for (let p = 0; p < 11; p++) {
                        let w = 0;
                        try { w = gpio_input_snapshot(p) >>> 0; } catch {}
                        gpioSnap.push(w);
                    }
                } else if (typeof gpio_read_input === 'function' && typeof gpio_set_input === 'function') {
                    gpioSnap = [];
                    for (let p = 0; p < 11; p++) {
                        let w = 0;
                        for (let n = 0; n < 16; n++) {
                            try { if (gpio_read_input(p, n)) w |= (1 << n); } catch {}
                        }
                        gpioSnap.push((w | (w << 16)) >>> 0);
                    }
                }
            } catch { gpioSnap = null; }
            let rtcSnap = null;
            try {
                const hint = String(opts.chipHint || opts.svdFile || '').toLowerCase().split('/').pop();
                if (!hint || /f[24]\d/.test(hint)) {
                    rtcSnap = { tr: periph_read(0x40002800, 4) >>> 0, dr: periph_read(0x40002804, 4) >>> 0, bkp: [] };
                    for (let i = 0; i < 20; i++) rtcSnap.bkp.push(periph_read(0x40002850 + i * 4, 4) >>> 0);
                }
            } catch { rtcSnap = null; }
            const keepInst = instCount;
            fullReset(sp0, pc0 | 1);
            instCount = keepInst;
            pokeVtor(); // reinit cleared VTOR; direct-boot images need the boot-time poke
            if (gpioSnap) {
                gpioSnap.forEach((w, p) => {
                    const driven = (w >>> 16) & 0xffff;
                    for (let n = 0; n < 16; n++) {
                        if ((driven >> n) & 1) {
                            try { gpio_set_input(p, n, ((w >> n) & 1) !== 0); } catch {}
                        }
                    }
                });
            }
            if (rtcSnap) {
                try {
                    const isr = periph_read(0x4000280C, 4) >>> 0;
                    periph_write(0x4000280C, 4, (isr | (1 << 7)) >>> 0);
                    periph_write(0x40002800, 4, rtcSnap.tr);
                    periph_write(0x40002804, 4, rtcSnap.dr);
                    periph_write(0x4000280C, 4, (isr & ~(1 << 7)) >>> 0);
                    rtcSnap.bkp.forEach((v, i) => periph_write(0x40002850 + i * 4, 4, v));
                } catch {}
            }
        };
        // ── translated-block execution (static binary translation) ─────
        // Loops only (translator v1 loop regions: register-only bodies +
        // B.cond latch). Straight code stays interpreted: per-block sync
        // only pays for run-to-completion loops (fuel-bounded, one sync
        // per thousands of iterations). Everything is opt-in via `tb`.
        // Interrupt-driven firmware: translated blocks never touch the
        // NVIC, so the driver hands control back to the interpreter while
        // an exception is ready (see tbRun). That needs the core's
        // delivery predicate; an older wasm bundle without it keeps the
        // interpreter-only path those presets were validated on.
        const tbIrqGate = !deliverIrqs || typeof cpu.pending_exception_ready === 'function';
        // TB declines under strictCm3: the translator's shape subset is
        // M4-shaped and could emit M3-undefined forms (VFP/DSP-mul) the
        // strict gate must fault; F103-class firmware has ~0 TB hits.
        // strictCm0 (§310 binder): admitted ONLY through the leaf driver
        // methods, which pass the executing core's own m0_strict into
        // the translator (strict16 classify Stops every 32-bit/CBZ form,
        // so a wide insn resumes in the interpreter and faults exactly
        // as silicon does). The pure free-fn path has no strict notion,
        // so bundles without the leaf methods keep the blanket block.
        // v8m/TZ (§306): no blanket exclusion anymore — per-submit memory
        // gate instead (tbMemDirty below). Translated bodies bypass
        // per-access MPU/SAU/GTZC judging, so submits decline while any
        // layer is enforced (MPU on in either state, or GTZC enforcement
        // under TZEN=1); with no layer enforced (TZEN=0 direct-NS) the
        // bypass is semantically inert and every v8m-specific encoding
        // (TT/BXNS/SG/MVE/FP/sysm) still declines in classify(). Older
        // wasm bundles without tb_mem_clean keep the blanket v8m/TZ block.
        // secureOnly stays excluded (no proven guest shape); flat mode
        // keeps its v8m/TZ exclusion below (whole-program surface).
        const tbMemCleanFn = typeof bindings.tb_mem_clean === 'function' ? bindings.tb_mem_clean : null;
        // TB-under-MPU admission (eth62, Flipper WB55): tb_mode packs
        // (mode, MPU-state hash). Mode 2 (GTZC enforcing / v8m+MPU on)
        // declines exactly like the old tb_mem_clean gate; mode 1
        // (MPU on, GTZC clean, PMSAv7) translates over segments with
        // the current privilege's data-deny ranges subtracted
        // (tbSegsDirect) — denied accesses miss-exit to the
        // interpreter, which raises the precise fault. The hash folds
        // region programming + privilege, so any change drops cached
        // entries (tbSegsDirect key). Older bundles without tb_mode
        // keep the tb_mem_clean gate byte-identical.
        let tbModeFn = typeof bindings.tb_mode === 'function' ? bindings.tb_mode : null;
        let tbModeVal = 0;
        const tbMemDirty = () => {
            if (tbModeFn) {
                try {
                    tbModeVal = tbModeFn() | 0;
                } catch {
                    // Glue/binary mismatch (new glue over an older
                    // binary): latch off and keep the legacy gate.
                    tbModeFn = null;
                    return tbMemCleanFn !== null && !tbMemCleanFn();
                }
                // Guard mode needs the direct segment translation;
                // mirror mode keeps the old clean-only gate.
                if ((tbModeVal & 3) === 1 && !tbDirectAuto) return true;
                return (tbModeVal & 3) === 2;
            }
            return tbMemCleanFn !== null && !tbMemCleanFn();
        };
        const tbV8mLegacyBlock = !tbMemCleanFn && (v8m || tz);
        const tbEligible = !!tb && !caches && !strictCm3 && !secureOnly && !tbV8mLegacyBlock && tbIrqGate && typeof bindings.tb_translate === 'function'
            && (!strictCm0 || (typeof cpu.tb_translate_leaf === 'function' && typeof cpu.tb_translate_leaf_meta === 'function'));
        // Mutable for host census scopes (boot-only/run-only TB A/B,
        // §325 reopen): setTb flips admission + the interp fusion gate
        // together; eligibility stays the construction-time verdict.
        let tbEnabled = tbEligible;
        // TB-active fusion gate: with translation on, the interpreter's
        // stack-counter fusion stands down (see cpu TB_ACTIVE) so
        // submits land on loop boundaries. Old bundles lack the export.
        if (typeof cpu.set_tb_active === 'function') cpu.set_tb_active(!!tbEnabled);
        // Functional caches (opt-in): translated blocks bypass them
        // (host-memory direct), so TB stays off while caches are on.
        if (caches && typeof cpu.set_caches_enabled === 'function') cpu.set_caches_enabled(true);
        const tbCache = new Map(); // pc -> { bytes, meta, module, instance }
        let tbHits = 0, tbFallbacks = 0;
        let tbTranslated = 0, tbKind3 = 0, tbMissRetry = 0;
        // Direct-mode miss resume pc: the translated run stopped ON an
        // item it cannot emit (an MMIO access, a flash store, a hole) and
        // left pc there. tbRun executes exactly that ONE item natively —
        // falling through to the 4096-instruction interpret chunk would
        // run a whole step's worth of loop iterations untranslated.
        let tbMissPc = 0;
        // Miss-exit split: device-space misses are the ones an MMIO import
        // path could absorb; memory misses (flash stores, wild addresses)
        // must stay interpreted for model/flash/fault semantics.
        let tbMissDev = 0, tbMissMem = 0;
        const tbDevSpace = (a) => (a >= 0x40000000 && a < 0x51000000)
            || (a >= 0x60000000 && a < 0xA2000000) || (a >= 0xE0000000 && a < 0xE1000000);
        // Mirror-validity generation: bits are per-module-instance, but
        // guest writes (inter-step servicing, native fallback chunks)
        // invalidate them all. Bumping tbGen lazily invalidates; each
        // instance re-clears on next use. Translated-to-translated
        // transitions (fuel-out resubmits, consecutive loop hits) keep
        // bits — clearing per tbExec caused full re-fault storms
        // (1400+ retries on one copy: every resubmit re-faulted every
        // page with full re-runs).
        let tbGen = 0;
        const noBulk = typeof process !== 'undefined' && process.env && process.env.TB_NOBULK;
        const noMetaCache = typeof process !== 'undefined' && process.env && process.env.TB_NOMETACACHE;
        let tbFirstErr = '';
        let tbDeviceCalls = 0, tbDeviceNotDevice = 0, tbDeviceErr = 0, tbDeviceIrq = 0, tbDeviceReset = 0;
        // tbDevice consumes the watchdog event (swap) and reports it via
        // the RESET status bit; kind-4 exits only set pc, so the latch is
        // re-asserted here for the step-end watchdogReboot check —
        // without it a translated run that latches expiry mid-run loses
        // the reset entirely (probe_tb.mjs: deviceReset=1, never fired).
        let tbWatchdogPending = false;
        // TB frozen-clock flush accounting (A-narrow): executed_before
        // values handed to tbDevice during the CURRENT translated run,
        // and how much of the run's instruction count has already been
        // ticked into the shared clock by an in-run flush. Reset at
        // every tbExecDirect/flatTry entry; the run-exit tick_n adds
        // only the remainder, so total added == insts exactly once.
        let tbClockTicked = 0, tbClockFlushes = 0, tbClockFlushed = 0;
        // ART fetch-stall accounting for translated runs: tbActiveEx is
        // the module instance currently executing (direct runs only —
        // tbDevice reads its stall global for mid-run flushes);
        // tbStallTicked is how much of its stall total has already been
        // ticked. Seeded per run from the CPU ART state + FLASH_ACR
        // mirror; read back and written back at run exit. LATENCY=0
        // charges zero (the emitted checks still advance the line
        // state, exactly like the interpreter loop-top hook).
        let tbActiveEx = null, tbStallTicked = 0, tbArtStalls = 0;


        let tbPagesIn = 0, tbPagesOut = 0;
        // Opt-in diagnostics (TB_DIAG=1, Node only — `process` is undefined
        // in the page, so the whole block compiles away at runtime): per-pc
        // hit/decline attribution + the cost split read by tb_diag.mjs.
        // and decline reasons. Zero effect when unset; remove before ship.
        const TB_DIAG = (typeof process !== 'undefined' && process.env && process.env.TB_DIAG)
            || (typeof location !== 'undefined' && /[?&]tbdiag=1/.test(location.search));
        const tbD = TB_DIAG ? {
            attempts: 0, metaDecl: 0, cacheDecl: 0, shortDecl: 0, gateDecl: 0,
            // Cost split (TB_DIAG only): where the wall time goes. Ratios are
            // load-robust even when absolute MIPS are not.
            probeNs: 0, probeCalls: 0, execNs: 0, execCalls: 0, interpNs: 0, interpCalls: 0,
            readNs: 0, readCalls: 0, metaNs: 0, metaCalls: 0, buildNs: 0, buildCalls: 0,
            cacheHit: 0, fastHit: 0, fastNs: 0,
            execFail: 0, execThrow: 0, assistTop: 0, assistMid: 0, newMod: 0,
            declinePc: new Map(), hitPc: new Map(), hitInst: new Map(),
            midTop: new Map(), topDecl: new Map(),
            eMpu: 0, eIt: 0, eNoFn: 0, eBuild: 0, eInst: 0, eBuildMsg: '', eInstMsg: '', topDeclInfo: [], buildInfo: [],
        } : null;
        const tbInc = (m, k, n = 1) => { if (m) m.set(k, (m.get(k) || 0) + n); };
        // 80-halfword window: call/nested shapes span further than one
        // loop (VDP L1 submit at 0xbd8 needs through the PIX latch at
        // 0xc16 plus dup source = ~31 halfwords; 48 covers it with margin)
        // and the traffic-firmware wait loops carry a long cold arm
        // (eth_http's RX loop is 130 bytes: poll + handler + tx-done, the
        // enclosing latch sits 64 halfwords past the top). mem_read is
        // bulk-fast so the wider read is ~free; the decline cache bounds
        // repeat cost.
        const TB_LOOKAHEAD = 80;   // halfwords read per translate attempt
        // Discovery windows behind/ahead of a mid-body pc. TB_BACK covers
        // the widest body we translate (the lookahead minus the pair at
        // pc) so a latch-less mid-body submit can still find its top.
        const TB_BACK = TB_LOOKAHEAD * 2 - 2;  // 158 bytes behind pc
        const TB_FWD = 64;                     // bytes ahead of pc
        // Minimum average run length (insts) for a cached shape to keep
        // translating. A translated run pays a fixed floor (~40-60us:
        // sync + reg bulks + writeback) regardless of length; shapes
        // averaging below this (VDP column: ~1200/run with a kind-3 exit
        // per column) lose to interpretation. Declining them is always
        // sound; a periodic re-probe (every 32nd submit) catches phase
        // changes. Self-tuning per shape — no shape knowledge needed.
        // Run-length gate: shapes averaging below this per hit stay native
        // (short runs cost more in sync/writeback than they save — measured:
        // a 1000 gate ran DOOM gameplay slower than 5000 at 3x the hits).
        // 5000 is the PAGE-measured value: 600 raises Node throughput
        // (+5.5%, 8/8 interleaved reps, share 44.5% -> 52.4%) by
        // keeping eth_http's RX-loop arms translated, but on the page
        // the same change measured ~9% SLOWER (best 87.4/88.0 ->
        // 78.0/79.6, medians 84.3/82.8 -> 73.9/78.7, interleaved
        // 5000/600/5000/600). Those arms average 1.8-3.1k inst per
        // hit, under this floor, and each hit pays the fixed
        // sync/writeback cost — on the page that floor loses. Page is
        // the metric; do not "fix" this back to 600.
        const TB_MIN_RUN = tbMinRun | 0;
        const tbShort = (e) => {
            if (!e || !e.module) return false; // declined handled by callers
            // Two free runs judge a shape (run lengths are consistent
            // per shape in practice: countdowns, memcpys, columns);
            // the 128th-submit re-probe + 256-decline backstop atypical
            // warmups instead of a third and fourth free run.
            if ((e.run | 0) <= 1) return false;
            if ((e.runInst / e.run) >= TB_MIN_RUN) return false;
            e.probe = ((e.probe | 0) + 1) | 0;
            // Two failed re-probe cycles (256 gated submits) with no
            // long run: decline permanently for this instance. Phase
            // changes bring new shapes (new entries) far more often
            // than they rehabilitate old ones; re-probing forever costs
            // ~3% per shape (compile + free runs).
            if (e.probe > 256) { e.declined = true; return true; }
            return (e.probe % 128) !== 0;
        };
        // Mirror window = chip SRAM (module memory sized by the
        // translator from the sram_bytes passed per translate).
        // Mirror-validity gatekeeper: tbGen invalidates (lazy clear on
        // next use) only when guest RAM actually changed since the last
        // check (BigInt-exact store sequence; missing export = legacy
        // always-bump). Called at tbRun start (inter-step servicing) and
        // every tbExec entry (native chunks, model ticks, DMA) — the ONLY
        // places RAM can change under a warm mirror.
        let tbSeq = null;
        const syncGen = () => {
            let q = null;
            try { q = (typeof cpu.mem_write_seq === 'function') ? cpu.mem_write_seq() : null; } catch {}
            if (q === null || tbSeq === null || q !== tbSeq) { tbGen++; tbSeq = q; }
        };
        const tbStats = () => ({ hits: tbHits, fallbacks: tbFallbacks, entries: tbCache.size,
            translated: tbTranslated, kind3: tbKind3, missRetry: tbMissRetry, firstErr: tbFirstErr,
            missDev: tbMissDev, missMem: tbMissMem,
            deviceCalls: tbDeviceCalls, deviceNotDevice: tbDeviceNotDevice, deviceErr: tbDeviceErr,
            deviceIrq: tbDeviceIrq, deviceReset: tbDeviceReset,
            clockFlushes: tbClockFlushes, clockFlushed: tbClockFlushed,
            artStalls: tbArtStalls,
            direct: tbDirect,



            pagesIn: tbPagesIn, pagesOut: tbPagesOut });
        // Mirror segment table (per-emulator constants — hoisted out of
        // the per-submit path; must match tb_xlate layout EXACTLY:
        // SCRATCH=262144 reserve at mirror 0 (dirty trailer at [8..)),
        // then each segment at a 64KB-aligned offset. A stale offset
        // here silently desyncs every load (caught live: flag reads).
        // Segments: SRAM + flash (read-mostly; model drops stray writes)
        // + extra_ram (EXTRAM/WAD for doom-class firmware).
        let tbSegsCached = null;
        const tbSegs = () => {
            if (tbSegsCached) return tbSegsCached;
            const list = [
                { base: 0x20000000, size: ram_size >>> 0 },
                { base: flashBase, size: flash_size >>> 0 },
            ];
            for (const r of extra_ram) list.push({ base: r.addr >>> 0, size: r.size >>> 0 });
            const flat = [];
            // Scratch reserve from the model (never hardcoded: a stale
            // constant silently desyncs every load — caught twice).
            const TB_SCRATCH = (typeof bindings.tb_scratch_bytes === 'function'
                ? bindings.tb_scratch_bytes()
                : 263168) >>> 0;
            let mo = TB_SCRATCH;
            for (const g of list) {
                if (!(g.size >= 4)) continue;
                flat.push(g.base >>> 0, g.size >>> 0);
                g.off = mo;
                mo += Math.ceil(g.size / 65536) * 65536;
            }
            tbSegsCached = { flat, list };
            return tbSegsCached;
        };
        // ── shared-memory (direct) translation ─────────────────────────
        // The translated module imports the model's linear memory and
        // addresses live guest bytes: no mirror, no pre-sync, no validity
        // bitmap, no dirty trailer, no writeback. Needs the web glue's
        // exports handle (the nodejs glue exposes no memory object, so it
        // keeps the mirror path). Region buffers never move while
        // layout_version is unchanged (plain guest stores cannot grow
        // them), so baked offsets stay valid; a bump clears every entry.
        const tbMem = (wasmExports && wasmExports.memory) || null;
        const tbDirectAuto = !!(tbMem && tbEnabled
            && typeof bindings.tb_translate_direct === 'function'
            && typeof bindings.tb_translate_meta_direct === 'function'
            && typeof cpu.region_offsets === 'function'
            && typeof cpu.layout_version === 'function');
        const tbDirect = (tb_direct !== false) && tbDirectAuto;
        let tbLayout = -1;
        let tbSegsModeKey = 0;
        let tbSegsDirectCache = null;
        const tbSegsDirect = () => {
            let v;
            try { v = cpu.layout_version() >>> 0; } catch { return null; }
            // Mode-1 (guard) segment sets depend on the MPU deny hash:
            // any change (reprogramming, privilege flip) rebuilds the
            // segments and drops every cached entry built under the
            // old deny set. Mode 0 keys on layout alone (unchanged).
            const mk = (tbModeVal & 3) === 1 ? tbModeVal : 0;
            if (tbSegsDirectCache && tbLayout === v && tbSegsModeKey === mk) return tbSegsDirectCache;
            if (tbLayout !== -1 || tbSegsModeKey !== mk) { tbCache.clear(); tbFast.clear(); } // baked offsets just died
            tbLayout = v;
            tbSegsModeKey = mk;
            let t;
            try { t = Array.from(cpu.region_offsets()); } catch { return null; }
            const list = [];
            let k = 0;
            for (let i = 0; i + 2 < t.length; i += 3) {
                const base = t[i] >>> 0, off = t[i + 1] >>> 0, size = t[i + 2] >>> 0;
                if (!(size >= 4)) continue;
                // The model emits flash FIRST: guest stores there must keep
                // the model's semantics (ignored, or programmed only while
                // unlocked), so mark it read-only (bit31) — translated
                // stores miss-exit and the interpreter handles them.
                list.push({ base, size, off, ro: k === 0 });
                k++;
            }
            // Guard mode: subtract the current privilege's MPU data-deny
            // ranges. Accesses into the holes miss-exit through the
            // existing device path and the interpreter raises the
            // precise fault there — the translated body never touches
            // denied addresses directly. Pieces inherit the source
            // segment's read-only mark and wasm offset.
            let segsList = list;
            if (mk !== 0 && typeof bindings.tb_mpu_deny_ranges === 'function') {
                try {
                    const raw = bindings.tb_mpu_deny_ranges();
                    const deny = [];
                    for (let i = 0; i + 1 < raw.length; i += 2) {
                        deny.push([raw[i] >>> 0, raw[i + 1] === 0 ? 0x100000000 : raw[i + 1]]);
                    }
                    if (deny.length) {
                        const cut = [];
                        for (const sg of list) {
                            let pieces = [[sg.base, sg.base + sg.size, sg.off]];
                            for (const [ds, de] of deny) {
                                const next = [];
                                for (const [ps, pe, po] of pieces) {
                                    if (de <= ps || ds >= pe) { next.push([ps, pe, po]); continue; }
                                    if (ps < ds) next.push([ps, ds, po]);
                                    if (de < pe) next.push([de, pe, po + (de - ps)]);
                                }
                                pieces = next;
                                if (!pieces.length) break;
                            }
                            for (const [ps, pe, po] of pieces) {
                                if (pe > ps) cut.push({ base: ps, size: pe - ps, off: po, ro: sg.ro });
                            }
                        }
                        segsList = cut;
                    }
                } catch { segsList = list; }
            }
            const flat = [];
            for (const sg of segsList) {
                flat.push(sg.base, sg.size, ((sg.ro ? (sg.off | 0x80000000) : sg.off) >>> 0));
            }
            tbSegsDirectCache = { flat, list: segsList };
            return tbSegsDirectCache;
        };
        const tbSegsFor = () => (tbDirect ? tbSegsDirect() : tbSegs());
        // ── submit fast path ───────────────────────────────────────────
        // Every tbRun submit used to pay a 160-byte guest read plus a meta
        // probe (and, for a mid-body entry, a back-scan plus a SECOND read)
        // before it could reuse a cached entry. The TB_DIAG cost split put
        // that probe at ~27% of wall on eth_http — ~3.5x the translated run
        // it was looking up. Direct mode already imports the model's
        // Memory, so the same code bytes are readable here with no wasm
        // round trip: this map keys a submit pc to the entry it resolved to
        // plus a copy of the window that entry was built from, so a repeat
        // submit is a Map hit + a 160-byte compare. Soundness is unchanged
        // — the compare is still the code-identity check (a changed byte
        // drops the fast entry and the slow path rebuilds), and the
        // decline gates (declined / tbShort) still run per submit.
        const tbFast = new Map(); // pc -> { e, base, meta, bytes, off }
        let tbView = null;
        const tbMemView = () => {
            if (!tbMem) return null;
            const buf = tbMem.buffer;
            if (!buf || buf.byteLength === 0) return null;
            if (!tbView || tbView.buffer !== buf) tbView = new Uint8Array(buf);
            return tbView;
        };
        const tbEqAt = (bytes, v, off) => {
            for (let i = 0; i < bytes.length; i++) if (bytes[i] !== v[off + i]) return false;
            return true;
        };
        // wasm-memory offset of a guest window, or -1 when it is not wholly
        // inside one region (holes, straddles, disk-backed extras).
        const tbGuestOff = (addr, len) => {
            if (!tbDirect) return -1; // mirror regions are not the model's memory
            const segs = tbSegsFor();
            if (!segs) return -1;
            for (const sg of segs.list) {
                if (addr >= sg.base && addr + len <= sg.base + sg.size) return sg.off + (addr - sg.base);
            }
            return -1;
        };
        const tbFastSet = (pc, e, base, meta) => {
            if (noMetaCache) return;
            const off = tbGuestOff(base >>> 0, TB_LOOKAHEAD * 2);
            if (off < 0) { tbFast.delete(pc >>> 0); return; }
            tbFast.set(pc >>> 0, { e, base: base >>> 0, meta: meta | 0, bytes: e.bytes, off });
        };
        // One selector per translate entry point (direct ships as a set; a
        // mixed/older bundle simply keeps mirror mode via tbDirect).
        // Leaf-inline methods (WasmCpu): peek callee bytes from live
        // memory and expand validated leaf calls (Arduino delay()'s
        // BL yield / BL getCurrentMillis) inline. Preferred when the
        // bundle has them; older bundles fall back to the pure forms.
        // TB_LEAF=0 (Node census env, §325): force the pure translate
        // forms so leaf-expansion shapes stay interpreted-class.
        const tbLeaf = typeof cpu.tb_translate_leaf === 'function'
            && typeof cpu.tb_translate_leaf_meta === 'function'
            && !(typeof process !== 'undefined' && process.env && process.env.TB_LEAF === '0');
        const tbTrMeta = tbLeaf
            ? (ops, segs, pc) => cpu.tb_translate_leaf_meta(ops, segs, pc >>> 0, pc >>> 0, tbDirect)
            : (tbDirect ? bindings.tb_translate_meta_direct : bindings.tb_translate_meta);
        const tbTrBytes = tbLeaf
            ? (ops, segs, pc) => cpu.tb_translate_leaf(ops, segs, pc >>> 0, pc >>> 0, tbDirect)
            : (tbDirect ? bindings.tb_translate_direct : bindings.tb_translate);
        const tbTrMetaAt = tbLeaf
            ? (ops, segs, top, pc) => cpu.tb_translate_leaf_meta(ops, segs, top >>> 0, pc >>> 0, tbDirect)
            : (tbDirect
                ? (bindings.tb_translate_meta_at_direct || bindings.tb_translate_meta_at)
                : bindings.tb_translate_meta_at);
        const tbTrBytesAt = tbLeaf
            ? (ops, segs, top, pc) => cpu.tb_translate_leaf(ops, segs, top >>> 0, pc >>> 0, tbDirect)
            : (tbDirect
                ? (bindings.tb_translate_at_direct || bindings.tb_translate_at)
                : bindings.tb_translate_at);
        // Host-side model service for peripheral-space accesses made by
        // translated blocks. Returns a packed i64: high 32 bits are
        // status flags (0x1 IRQ pending, 0x2 watchdog reset requested,
        // 0x4 service error, 0x8 NOT_DEVICE), low 32 bits the read value
        // (0 for writes). Reads/writes to wild or unmapped space are
        // reported as NOT_DEVICE with ZERO side effects; the translated
        // block then bails to the interpreter, which raises the precise
        // bus-fault there. Any model access that latches an interrupt or
        // a watchdog reset returns with the status bits so the translated
        // block stops after the instruction — same boundary the
        // interpreter would have taken the exception at.
        // Time registers whose model reads derive from the shared
        // instruction clock: DWT CYCCNT and the SysTick CSR/RVR/VAL/CALIB
        // window. Only these flush (A-narrow): every other device access
        // keeps the run-boundary clock, so ETH/USART poll loops pay no
        // extra tick sweep, while micros()/delayMicroseconds and DHT
        // WAKE/bit waits — which poll CYCCNT or SysTick VAL inside the
        // translated loop — observe progressing time.
        const tbIsTimeReg = (a) => (a >= 0xE0001004 && a <= 0xE0001007)
            || (a >= 0xE000E010 && a <= 0xE000E01F);
        const tbDevice = (addr, width, mode, value, executedBefore) => {
            const NOT_DEVICE = 0x8, IRQ = 0x1, RESET = 0x2, ERROR = 0x4;
            const pack = (v, st) => (BigInt(st >>> 0) << 32n) | BigInt(v >>> 0);
            tbDeviceCalls++;
            // A-narrow flush: advance the shared clock to the exact
            // executed prefix BEFORE the model access, so the read (or
            // write stamp) sees mid-run time. executedBefore counts
            // instructions completed before this item; the item itself
            // is accounted by the run-exit remainder (or the native
            // step(1) after a NOT_DEVICE/ERROR exit), never here — so
            // the total ticked per run is exactly `insts`.
            // Narrowed (§333): flush for time-regs + Timer CNT/SR only
            // (Rust-classified). Universal flush (§332) hung Flipper
            // boot when combined with decline-hunting: hunt-found boot
            // blocks' MMIO reads changed timing enough to stall boot.
            // TIM CNT reads need the flush (cycleid G3: CNT frozen at
            // entry time under TB without it).
            if (executedBefore !== undefined && (tbIsTimeReg(addr >>> 0) || (typeof bindings.tb_is_timer_time_reg === 'function' && bindings.tb_is_timer_time_reg(addr >>> 0)))) {
                try {
                    const target = Number(executedBefore);
                    // Stall-aware flush: include ART stalls accrued up
                    // to this item (the active module's stall global)
                    // so mid-run CYCCNT/SysTick reads see the same
                    // virtual time the interpreter would publish.
                    let stallNow = tbStallTicked;
                    try {
                        if (tbActiveEx && tbActiveEx.tbArtStall) stallNow = Number(tbActiveEx.tbArtStall.value);
                    } catch {}
                    const delta = (target - tbClockTicked) + (stallNow - tbStallTicked);
                    if (delta > 0) {
                        // Publish-only flush (tb_publish): CYCCNT/VAL
                        // compose from INSTRUCTION_COUNT, so advancing
                        // the count is exact without the peripheral
                        // sweep (which catches up at the next tick_n
                        // with the identical partitioned delta). A full
                        // sweep per poll access dominated Flipper's
                        // CYCCNT busy-wait (~1us/iter). Old bundles fall
                        // back to tick_n.
                        if (typeof bindings.tb_publish === 'function') bindings.tb_publish(delta >>> 0);
                        else tick_n(delta >>> 0);
                        tbClockFlushed += (target - tbClockTicked);
                        tbClockTicked = target;
                        tbStallTicked = stallNow;
                        tbClockFlushes++;
                    }
                } catch {}
            }
            // Time-register READ fast path: the value composes from
            // INSTRUCTION_COUNT (just published above), the address is
            // a known device window (kind 1 by construction), and no
            // IRQ/reset can latch from the read itself — skip the kind
            // probe and the two status wasm calls. Status 0 keeps the
            // block running; any SysTick pending the publish crossed
            // latches at the run-exit sweep and delivers between
            // blocks (the existing TB delivery quantization). Flipper's
            // CYCCNT busy-wait polls this path per iteration.
            if (!mode && tbIsTimeReg(addr >>> 0)) {
                try { return pack(periph_read(addr >>> 0, width >>> 0) >>> 0, 0); }
                catch (e) { tbDeviceErr++; return pack(0, ERROR); }
            }
            try {
                const kind = (typeof bindings.tb_mem_kind === 'function')
                    ? bindings.tb_mem_kind(addr >>> 0) : 0;
                if (kind !== 1) { tbDeviceNotDevice++; return pack(0, NOT_DEVICE); }
                let v = 0;
                if (mode) {
                    periph_write(addr >>> 0, width >>> 0, value >>> 0);
                    // ART ACR refresh: the active translated run sampled
                    // FLASH_ACR at seed time; a guest ACR write through
                    // this service must apply to the REST of the run
                    // (the interpreter reads the mirror per fetch).
                    // Map-independent: only the mirror compare gates it.
                    try {
                        if (tbActiveEx && tbActiveEx.tbArtAcr && typeof bindings.flash_acr === 'function') {
                            const a = bindings.flash_acr() | 0;
                            if (a !== tbActiveEx.tbArtAcr.value) tbActiveEx.tbArtAcr.value = a;
                        }
                    } catch {}
                } else {
                    v = (periph_read(addr >>> 0, width >>> 0) >>> 0);
                }
                let st = 0;
                try { if (deliverIrqs && has_pending_interrupt()) st |= IRQ; } catch {}
                try { if (is_watchdog_reset_requested()) st |= RESET; } catch {}
                if (st & IRQ) tbDeviceIrq++;
                if (st & RESET) { tbDeviceReset++; tbWatchdogPending = true; }
                return pack(v, st);
            } catch (e) {
                tbDeviceErr++;
                try { if (!tbFirstErr) tbFirstErr = 'device: ' + String((e && e.message) || e).slice(0, 160); } catch {}
                return pack(0, ERROR);
            }
        };
        // env.tbtime fast import (CYCCNT/SysTick reads in translated
        // blocks): publish the executed-prefix delta and return the
        // composed value — no status packing, no kind probe, no tick
        // sweep (tb_time_read publishes + reads in Rust). Flush
        // accounting mirrors tbDevice's A-narrow flush exactly.
        const tbTimeReadFn = typeof bindings.tb_time_read === 'function' ? bindings.tb_time_read : null;
        let tbTimeCacheEx = null;
        let tbTimeStallObj = null;
        const tbTime = (addr, execBefore) => {
            if (tbActiveEx !== tbTimeCacheEx) {
                tbTimeCacheEx = tbActiveEx;
                tbTimeStallObj = (tbActiveEx && tbActiveEx.tbArtStall) || null;
            }
            const stallNow = tbTimeStallObj ? Number(tbTimeStallObj.value) : tbStallTicked;
            const target = Number(execBefore);
            const delta = (target - tbClockTicked) + (stallNow - tbStallTicked);
            if (tbTimeReadFn) {
                if (delta > 0) {
                    tbClockFlushed += (target - tbClockTicked);
                    tbClockTicked = target;
                    tbStallTicked = stallNow;
                    tbClockFlushes++;
                }
                return tbTimeReadFn(addr >>> 0, delta > 0 ? delta >>> 0 : 0) >>> 0;
            }
            if (delta > 0) {
                if (typeof bindings.tb_publish === 'function') bindings.tb_publish(delta >>> 0);
                else tick_n(delta >>> 0);
                tbClockFlushed += (target - tbClockTicked);
                tbClockTicked = target;
                tbStallTicked = stallNow;
                tbClockFlushes++;
            }
            return periph_read(addr >>> 0, 4) >>> 0;
        };
        const tbImports = tbDirect ? { env: { memory: tbMem, device: tbDevice, tbtime: tbTime } } : {};
        // (No per-submit tracing: tbTryLoop runs hot; stats stay counters.)
        // Try one translated loop at pc. Returns insts executed, else 0
        // (caller falls back to a native chunk). Never throws.
        // Latch-entry resubmit (SOUNDNESS RULE): the ONLY sound follow
        // is when pc IS the loop's back-edge latch (chunk boundary landed
        // on the branch after a wrap). Resubmitting a latch found BEHIND
        // pc re-enters an already-exited loop with post-loop registers
        // (observed: spin re-entered with r3=0, wrapping to 4G iters and
        // stalling boot), and resubmitting an older loop teleports pc.
        // Mid-body boundaries decline to interpreted chunks (the next
        // boundary may land on top or latch). The translator re-validates
        // the candidate body anyway; a false positive costs one cached
        // translate.
        // Classify halfword/pair at w[k] (loose discovery shapes; the
        // translator re-validates, so false positives cost one cached
        // translate while false negatives cost perf).
        // 'alu' = imm8 ALU/NOP/LSLS-T1 + T1 ADD/SUB-reg/imm3 + 0x4000-group
        // + ADD(2) + ADD.W pairs; 'ldr' = 16-bit LDR/LDRB; 'st' = 16-bit
        // STR(B); 'ldst' = any F8 pair (word/byte, translator sorts
        // PUW/signed/halfword); 'b16'/'bw' = Bcc cc<14; 'bun' = B.N.
        const tbClass = (w, k) => {
            const op = w[k];
            if (op === undefined) return { k: 'stop', n: 1 };
            const cls = op & 0xF800;
            if (cls === 0x2000 || cls === 0x2800 || cls === 0x3000 || cls === 0x3800
                || op === 0xBF00 || cls === 0x0000
                || (op & 0xFE00) === 0x1800 || (op & 0xFE00) === 0x1A00
                || (op & 0xFE00) === 0x1C00 || (op & 0xFE00) === 0x1E00
                || (op & 0xFC00) === 0x4000 || (op & 0xFC00) === 0x4400) return { k: 'alu', n: 1 };
            if (cls === 0x6800 || cls === 0x9800 || cls === 0x7800) return { k: 'ldr', n: 1 };
            if (cls === 0x7000 || cls === 0x6000 || cls === 0x9000) return { k: 'st', n: 1 };
            // CBZ/CBNZ: forward-only register-test branch (imm5*2 +
            // bit9*64, no sign bit). Distinct kind because it shares
            // nothing with B.cond's immediate layout, and it can never
            // be a backward latch.
            if ((op & 0xF500) === 0xB100) return { k: 'cbz', n: 1 };
            if ((op & 0xF000) === 0xD000) {
                const cc = (op >> 8) & 0xF;
                return cc < 14 ? { k: 'b16', n: 1, cc } : { k: 'stop', n: 1 };
            }
            if ((op & 0xF800) === 0xE000) return { k: 'bun', n: 1 };
            if ((op & 0xFF00) === 0xF800 && op < 0xFA00) {
                if (w[k + 1] === undefined) return { k: 'stop', n: 2 };
                return { k: 'ldst', n: 2 };
            }
            if (((op & 0xFF00) === 0xEA00 || (op & 0xFF00) === 0xEB00
                || ((op & 0xF800) === 0xF000 && op < 0xF600 && w[k + 1] !== undefined && (w[k + 1] & 0x8000) === 0))
                && w[k + 1] !== undefined) {
                return { k: 'alu', n: 2 };
            }
            if ((op & 0xF800) === 0xF000) {
                const o2 = w[k + 1];
                if (o2 === undefined || (o2 & 0xC000) !== 0x8000 || (o2 & 0x1000) !== 0)
                    return { k: 'stop', n: 2 };
                const cc = (op >> 6) & 0xF;
                return cc < 14 ? { k: 'bw', n: 2, cc } : { k: 'stop', n: 2 };
            }
            // Unknown encoding: still walkable when holes are allowed,
            // but the WIDTH must be right or every later boundary
            // desyncs. (op & 0xF800) >= 0xE800 is exactly the 32-bit
            // prefix set {11101, 11110, 11111}, so 16-bit encodings keep
            // n = 1 and F0xx/F8xx/E8xx-EFFF pairs advance by 2.
            return { k: 'stop', n: (op & 0xF800) >= 0xE800 ? 2 : 1 };
        };
        const tbBodyOk = (c) => c.k === 'alu' || c.k === 'ldr' || c.k === 'st' || c.k === 'ldst';
        // Body-walk predicate for the two discovery validators. Internal
        // conditional branches are legal now (the translator fuses them as
        // internal skips or true exits, and declines unsupported shapes
        // itself), so the walk only needs item BOUNDARIES to line up — a
        // false positive costs one cached translate, a false negative
        // costs the whole loop.
        // Holes ('stop') are legal too: the translator turns an
        // unemittable item into a resume exit and keeps scanning, which is
        // what lets the traffic-firmware wait loops (poll + cold handler
        // arm + tx-done check) shape as one enclosing loop.
        const tbFlowOk = (c) => tbBodyOk(c) || c.k === 'b16' || c.k === 'bw'
            || c.k === 'bun' || c.k === 'cbz' || c.k === 'stop';
        const tbFindTop = (pc) => {
            const LATCH = TB_BACK / 2; // halfword index of pc itself
            let raw;
            try {
                raw = wuc.mem_read(BigInt((pc - TB_BACK) >>> 0), TB_BACK + TB_FWD);
            } catch { return 0; }
            const b = new Uint8Array(raw.buffer, raw.byteOffset, TB_BACK + TB_FWD);
            const w = new Uint16Array(b.slice().buffer);
            const base = (pc - TB_BACK) >>> 0;
            // Halfword AT pc must be a back-edge latch (Bcc, Bcc.W, or
            // B.N starting at pc).
            const lc = tbClass(w, LATCH);
            if (lc.k !== 'b16' && lc.k !== 'bw' && lc.k !== 'bun') return 0;
            let target;
            if (lc.k === 'b16') {
                const op = w[LATCH];
                let imm = ((op & 0xFF) << 1);
                if (imm & 0x100) imm -= 0x200;
                target = (pc + 4 + imm) >>> 0;
            } else if (lc.k === 'bun') {
                const op = w[LATCH];
                let imm = (op & 0x7FF) << 1;
                const off = (imm & 0x800) ? (imm | 0xFFFFF000) : imm;
                target = (pc + 4 + off) >>> 0;
            } else {
                const o1 = w[LATCH], o2 = w[LATCH + 1];
                const sg = (v) => (v & 0x100000) ? (v | 0xFFE00000) : v;
                const off = sg((((o1 >> 10) & 1) << 20) | (((o2 >> 13) & 1) << 19)
                    | (((o2 >> 11) & 1) << 18) | ((o1 & 0x3F) << 12) | ((o2 & 0x7FF) << 1));
                target = (pc + 4 + off) >>> 0;
            }
            if (target >= pc) return 0;
            if ((pc - target) > TB_BACK) return 0; // body must fit the window
            // Body [target, pc): walkable items only (pair-stepped).
            const t = (target - base) / 2;
            let k = t;
            while (k < LATCH) {
                const c = tbClass(w, k);
                if (!tbFlowOk(c)) return 0;
                k += c.n;
            }
            if (k !== LATCH) return 0; // straddled pair: unsafe
            return target;
        };
        // Mid-body discovery: pc strictly inside a loop body (top behind,
        // latch ahead) in a combined [pc-62, pc+64) window. Returns the
        // loop TOP, else 0. No prefix restriction: entry-offset execution
        // starts AT pc and never re-executes the prefix (exact even with
        // stores). The translator re-validates everything (item
        // boundaries, latch in window); a false positive costs one cached
        // translate.
        const tbMidLatch = (pc) => {
            if (typeof process !== 'undefined' && process.env && process.env.TB_MID === '0') return 0; // census env (§325)
            const N = (TB_BACK + TB_FWD) / 2; // halfwords read
            const HERE = TB_BACK / 2;         // halfword index of pc
            let raw;
            try {
                raw = wuc.mem_read(BigInt((pc - TB_BACK) >>> 0), TB_BACK + TB_FWD);
            } catch { return 0; }
            const b = new Uint8Array(raw.buffer, raw.byteOffset, TB_BACK + TB_FWD);
            const w = new Uint16Array(b.slice().buffer);
            const base = (pc - TB_BACK) >>> 0;
            for (let i = HERE + 1; i < N; i++) { // halfwords strictly after pc
                // (i==HERE is the latch-entry case, handled by tbFindTop)
                const lc = tbClass(w, i);
                if (lc.k !== 'b16' && lc.k !== 'bw' && lc.k !== 'bun') continue;
                if (i + lc.n > N) continue; // pair overhangs the window
                const opc = base + i * 2;
                let target;
                if (lc.k === 'b16') {
                    const op = w[i];
                    let imm = ((op & 0xFF) << 1);
                    if (imm & 0x100) imm -= 0x200;
                    target = (opc + 4 + imm) >>> 0;
                } else if (lc.k === 'bun') {
                    const op = w[i];
                    let imm = (op & 0x7FF) << 1;
                    const off = (imm & 0x800) ? (imm | 0xFFFFF000) : imm;
                    target = (opc + 4 + off) >>> 0;
                } else {
                    const o1 = w[i], o2 = w[i + 1];
                    const sg = (v) => (v & 0x100000) ? (v | 0xFFE00000) : v;
                    const off = sg((((o1 >> 10) & 1) << 20) | (((o2 >> 13) & 1) << 19)
                        | (((o2 >> 11) & 1) << 18) | ((o1 & 0x3F) << 12) | ((o2 & 0x7FF) << 1));
                    target = (opc + 4 + off) >>> 0;
                }
                if (target >= opc) continue; // must loop back
                if (target > pc || target < base) continue; // top behind/at pc
                if ((opc - target) > TB_BACK) continue;
                const t = (target - base) / 2;
                // Body [t, latch-end): emittable items only, pair-stepped.
                // (No prefix content rule: entry-offset starts at pc, so
                // the prefix never re-executes. Item-boundary alignment
                // is checked by the translator.)
                let k = t, ok = true;
                const end = i + lc.n;
                while (k < end) {
                    const c = tbClass(w, k);
                    if (!tbFlowOk(c) && !(k === i)) { ok = false; break; }
                    k += (k === i) ? lc.n : c.n;
                }
                if (!ok || k !== end) continue;
                return target; // loop top
            }
            return 0;
        };
        const tbTryLoop = (pc, budget, follow = true) => {
            // Per-submit memory gate (§306): covers the fast/cache paths
            // below too — a guest that enabled MPU (or TZEN enforcement)
            // after entries were cached must stop translating at once.
            if (tbMemDirty()) { if (tbD) tbD.gateDecl++; return 0; }
            // Small-budget submits (step(1) fine windows, §247 cadence
            // law): mid-body entry blocks can overshoot the budget via
            // unfueled straight prefixes, silently breaking the 1-inst
            // step contract cadence-sensitive guests rely on. Decline
            // so the interpreter steps exactly; large-budget phases
            // (boot/run bursts) are unaffected.
            if (budget < 64) return 0;
            const pcU = pc >>> 0;
            // Guard mode fetch law: a fetch-denied pc must fault in the
            // interpreter (the submit read itself bypasses the MPU).
            if ((tbModeVal & 3) === 1 && typeof bindings.tb_fetch_denied === 'function'
                && bindings.tb_fetch_denied(pcU)) { if (tbD) tbD.gateDecl++; return 0; }
            if (tbFast.size !== 0) {
                const f = tbFast.get(pcU);
                if (f) {
                    const _ft0 = tbD ? performance.now() : 0;
                    // Check the layout FIRST: tbSegsFor() is what notices a
                    // layout_version bump and clears both caches, so reading
                    // the map after it can never hand us an entry whose baked
                    // region offsets just died.
                    const segsF = tbSegsFor();
                    const v = tbMemView();
                    if (segsF && tbFast.get(pcU) === f && v && f.off >= 0
                        && f.off + f.bytes.length <= v.length && tbEqAt(f.bytes, v, f.off)) {
                        if (tbD) { tbD.fastHit = (tbD.fastHit | 0) + 1; tbD.fastNs += performance.now() - _ft0; }
                        const fe = f.e;
                        if (fe.declined) { if (tbD) { tbD.cacheDecl++; tbInc(tbD.declinePc, pcU); } return 0; }
                        if (tbShort(fe)) { if (tbD) { tbD.shortDecl++; tbInc(tbD.declinePc, pcU); } return 0; }
                        const _rf = tbExec(fe, f.base, budget, f.meta, segsF);
                        if (tbD) {
                            if (_rf > 0) { tbInc(tbD.hitPc, pcU); tbInc(tbD.hitInst, pcU, _rf); }
                            else tbD.execFail++;
                        }
                        return _rf;
                    }
                    tbFast.delete(pcU); // code bytes changed (or no view)
                }
            }
            let raw;
            try {
                if (tbD) {
                    const _r0 = performance.now();
                    raw = wuc.mem_read(BigInt(pc >>> 0), TB_LOOKAHEAD * 2);
                    tbD.readNs += performance.now() - _r0;
                    tbD.readCalls++;
                } else {
                    raw = wuc.mem_read(BigInt(pc >>> 0), TB_LOOKAHEAD * 2);
                }
            } catch { return 0; }
            const bytes = new Uint8Array(raw.buffer, raw.byteOffset, TB_LOOKAHEAD * 2);
            // Aligned copy for the u16 view (mem_read's offset is arbitrary).
            const words = new Uint16Array(bytes.slice().buffer);
            const ops = words.subarray(0, TB_LOOKAHEAD);
            const segs = tbSegsFor();
            if (!segs) return 0;
            // Cache-first: same pc + same code bytes => same shape
            // (segments are per-emulator constants). Skips a full
            // re-translate on every submit.
            let e = tbCache.get(pc >>> 0);
            let meta = 0;
            if (tbD) tbD.attempts++;
            if (!noMetaCache && e && e.top === undefined && e.bytes.length === TB_LOOKAHEAD * 2 && bytesEqual(e.bytes, bytes)) {
                if (tbD) tbD.cacheHit++;
                if (e.declined) { if (tbD) { tbD.cacheDecl++; tbInc(tbD.declinePc, pc >>> 0); } return 0; }
                if (tbShort(e)) { if (tbD) { tbD.shortDecl++; tbInc(tbD.declinePc, pc >>> 0); } return 0; }
                meta = e.meta;
                tbFastSet(pcU, e, pcU, meta);
            } else {
                    try {
                    // (MPU-on submits reach here only in guard mode: the
                    // per-submit gate above already declined mode 2 /
                    // legacy-dirty, and segments carry the deny holes.)
                    // Predicated stretches stay interpreted (flag semantics
                    // for in-IT-block ALU live in the interpreter).
                    if (typeof cpu.get_it_n === 'function' && cpu.get_it_n() !== 0) { if (tbD) tbD.gateDecl++; return 0; }
                    if (tbD) {
                        const _m0 = performance.now();
                        meta = tbTrMeta(ops, segs.flat, pc >>> 0);
                        tbD.metaNs += performance.now() - _m0;
                        tbD.metaCalls++;
                    } else {
                        meta = tbTrMeta(ops, segs.flat, pc >>> 0);
                    }
                } catch { if (tbD) tbD.execThrow++; return 0; }
                if (!(meta & 1)) {
                    // Not a loop at pc. Two sound assists (depth-capped, no
                    // recursion past one level):
                    if (follow) {
                        // (a) pc IS the back-edge latch (boundary landed on
                        // the branch after a wrap): resubmit at the top.
                        const top = tbFindTop(pc >>> 0);
                        if (top) { if (tbD) tbD.assistTop++; return tbTryLoop(top, budget, false); }
                        // (b) pc is MID-BODY (top behind, latch ahead):
                        // translate at the top with entry=pc (partial first
                        // pass, exact — no re-execution, no native stepping).
                        const top2 = tbMidLatch(pc >>> 0);
                        if (top2) {
                            if (tbD) { tbD.assistMid++; tbD.midTop.set(pc >>> 0, top2 >>> 0); }
                            return tbTryEntry(top2, pc >>> 0, budget);
                        }
                    }
                    // Cache the decline (shape-declines are deterministic
                    // per code bytes; transient gates return earlier and
                    // are never cached). Repeat declines skip assists.
                    if (tbD) { tbD.metaDecl++; tbInc(tbD.declinePc, pc >>> 0); }
                    const dTop = { bytes: bytes.slice(), declined: true };
                    tbCache.set(pcU, dTop);
                    tbFastSet(pcU, dTop, pcU, 0);
                    return 0; // not a loop region: interpret
                }
                let modBytes, mod;
                try {
                    if (tbD) {
                        const _b0 = performance.now();
                        modBytes = tbTrBytes(ops, segs.flat, pc >>> 0);
                        mod = new WebAssembly.Module(modBytes);
                        tbD.buildNs += performance.now() - _b0;
                        tbD.buildCalls++;
                    } else {
                        modBytes = tbTrBytes(ops, segs.flat, pc >>> 0);
                        mod = new WebAssembly.Module(modBytes);
                    }
                } catch { return 0; }
                let inst;
                try {
                    inst = new WebAssembly.Instance(mod, tbImports);
                } catch { return 0; }
                let loads = [], stores = [];
                if (!tbDirect) {
                    try {
                        if (typeof bindings.tb_translate_loads === 'function') {
                            loads = Array.from(bindings.tb_translate_loads(ops, segs.flat, pc >>> 0));
                        }
                        if (typeof bindings.tb_translate_stores === 'function') {
                            stores = Array.from(bindings.tb_translate_stores(ops, segs.flat, pc >>> 0));
                        }
                    } catch { loads = []; stores = []; }
                }
                e = { bytes: bytes.slice(), module: mod, instance: inst, loads, stores, meta };
                tbCache.set(pcU, e);
                tbFastSet(pcU, e, pcU, meta);
            }
            const _r = tbExec(e, pc >>> 0, budget, meta, segs);
            if (tbD) {
                if (_r > 0) { tbInc(tbD.hitPc, pc >>> 0); tbInc(tbD.hitInst, pc >>> 0, _r); }
                else tbD.execFail++;
            }
            return _r;
        };
        // Mid-body entry: 16-halfword window at the loop top, translated
        // with entry=pc. Keyed by entry pc with a 'top:' prefix (a pc can
        // be both a loop top and another loop's mid-body — string keys
        // never collide with the numeric top-path keys).
        const tbTryEntry = (top, pc, budget) => {
            if (tbMemDirty()) { if (tbD) tbD.eMpu++; return 0; }
            if ((tbModeVal & 3) === 1 && typeof bindings.tb_fetch_denied === 'function'
                && bindings.tb_fetch_denied(top >>> 0)) { if (tbD) tbD.eMpu++; return 0; }
            if (budget < 64) return 0; // small-budget law (see tbTryLoop)
            // Wide enough for call/nested discovery from the top (VDP L1
            // needs ~31 halfwords) and for the traffic wait loops (the
            // eth_http RX latch sits 64 halfwords past the top): matches
            // TB_LOOKAHEAD.
            const W = TB_LOOKAHEAD;
            let raw;
            try {
                raw = wuc.mem_read(BigInt(top >>> 0), W * 2);
            } catch { return 0; }
            const bytes = new Uint8Array(raw.buffer, raw.byteOffset, W * 2);
            const words = new Uint16Array(bytes.slice().buffer);
            const ops = words.subarray(0, W);
            const segs = tbSegsFor();
            if (!segs) return 0;
            const key = 'top:' + (pc >>> 0).toString(16);
            let e = tbCache.get(key);
            let meta = 0;
            if (e && e.top === (top >>> 0) && e.bytes.length === W * 2 && bytesEqual(e.bytes, bytes)) {
                if (e.declined) { if (tbD) { tbD.cacheDecl++; tbInc(tbD.declinePc, pc >>> 0); } return 0; }
                if (tbShort(e)) { if (tbD) { tbD.shortDecl++; tbInc(tbD.declinePc, pc >>> 0); } return 0; }
                meta = e.meta;
                tbFastSet(pc, e, top >>> 0, meta);
            } else {
                try {
                    // MPU-on reaches here only via the guard-mode gate
                    // at tbTryEntry's top (see tbTryLoop note).
                    if (typeof cpu.get_it_n === 'function' && cpu.get_it_n() !== 0) { if (tbD) tbD.eIt++; return 0; }
                    if (typeof bindings.tb_translate_meta_at !== 'function') { if (tbD) tbD.eNoFn++; return 0; }
                    meta = tbTrMetaAt(ops, segs.flat, top >>> 0, pc >>> 0);
                } catch { if (tbD) tbD.execThrow++; return 0; }
                if (!(meta & 1)) {
                    if (tbD) { tbD.metaDecl++; tbInc(tbD.declinePc, pc >>> 0); tbInc(tbD.topDecl, top >>> 0);
                        if (tbD.topDeclInfo.length < 12) tbD.topDeclInfo.push([pc >>> 0, top >>> 0, meta | 0, segs.flat.length, ops.length]); }
                    const dMid = { top: top >>> 0, bytes: bytes.slice(), declined: true };
                    tbCache.set(key, dMid);
                    tbFastSet(pc, dMid, top >>> 0, 0);
                    return 0;
                }
                let modBytes, mod;
                try {
                    modBytes = tbTrBytesAt(ops, segs.flat, top >>> 0, pc >>> 0);
                    mod = new WebAssembly.Module(modBytes);
                } catch (err) { if (tbD) { tbD.eBuild++; tbD.eBuildMsg = String(err && err.message);
                    if (tbD.buildInfo.length < 8) tbD.buildInfo.push([top >>> 0, pc >>> 0, ops[0], ops[1]]);
                    if (!tbD.badBytes && modBytes) { tbD.badBytes = modBytes.slice(); tbD.badTop = top >>> 0; tbD.badEntry = pc >>> 0; } } return 0; }
                let inst;
                try {
                    inst = new WebAssembly.Instance(mod, tbImports);
                } catch (err) { if (tbD) { tbD.eInst++; tbD.eInstMsg = String(err && err.message); } return 0; }
                let loads = [], stores = [];
                if (!tbDirect) {
                    try {
                        loads = Array.from(bindings.tb_translate_loads_at(ops, segs.flat, top >>> 0, pc >>> 0));
                        stores = Array.from(bindings.tb_translate_stores_at(ops, segs.flat, top >>> 0, pc >>> 0));
                    } catch { loads = []; stores = []; }
                }
                e = { top: top >>> 0, bytes: bytes.slice(), module: mod, instance: inst, loads, stores, meta };
                tbCache.set(key, e);
                tbFastSet(pc, e, top >>> 0, meta);
            }
            const _r2 = tbExec(e, top >>> 0, budget, meta, segs);
            if (tbD) {
                if (_r2 > 0) { tbInc(tbD.hitPc, pc >>> 0); tbInc(tbD.hitInst, pc >>> 0, _r2); }
                else tbD.execFail++;
            }
            return _r2;
        };
        // ART seed/take for translated runs. Seed: module stall=0,
        // buffered/prefetched lines from the CPU, ACR mirror from the
        // model (sampled per run AND refreshed mid-run by tbDevice
        // after any write that changes the mirror — a guest ACR
        // write inside a run applies immediately, like the
        // interpreter's per-fetch read). Take:
        // stall total out + line state written back to the CPU so the
        // next interpreter fetch (or TB run) continues the same ART
        // machine. Older modules without the globals skip both (zero
        // charge, pre-ART behavior). Returns true when seeded.
        const tbArtSeed = (ex) => {
            try {
                if (!ex || !ex.tbArtStall) return false;
                if (typeof cpu.get_art_state !== 'function' || typeof bindings.flash_acr !== 'function') return false;
                const st = cpu.get_art_state();
                ex.tbArtStall.value = 0n;
                ex.tbArtLine.value = st[0] | 0;
                ex.tbArtNext.value = st[1] | 0;
                ex.tbArtAcr.value = bindings.flash_acr() | 0;
                return true;
            } catch { return false; }
        };
        const tbArtTake = (ex) => {
            try {
                if (!ex || !ex.tbArtStall || typeof cpu.set_art_state !== 'function') return 0;
                const stall = Number(ex.tbArtStall.value);
                cpu.set_art_state(ex.tbArtLine.value >>> 0, ex.tbArtNext.value >>> 0);
                return stall;
            } catch { return 0; }
        };
        // Direct (shared-memory) executor: guest stores are already
        // committed to live memory, so a run is just regs-in, run,
        // regs-out, resume pc. A miss (kind 1) sets tb_pc to the faulting
        // ITEM and the driver resumes interpretation there — no retry,
        // since a retry would re-execute stores this run already applied.
        const tbExecDirect = (e, base, budget, meta) => {
            const _t0 = tbD ? performance.now() : 0;
            try {
                return tbExecDirectInner(e, base, budget, meta);
            } finally {
                if (tbD) {
                    tbD.execNs += performance.now() - _t0;
                    tbD.execCalls++;
                }
            }
        };
        const tbExecDirectInner = (e, base, budget, meta) => {
            const ex = e.instance.exports;
            const HI = [[8, 'r8'], [9, 'r9'], [10, 'r10'], [11, 'r11'], [12, 'r12'], [14, 'lr']];
            try {
                const regs = cpu.get_regs();
                const sp = cpu.get_sp();
                const xpsr = cpu.get_xpsr();
                for (let i = 0; i < 8; i++) ex['r' + i].value = regs[i];
                for (const [r, nm] of HI) ex[nm].value = regs[r];
                ex.xpsr.value = xpsr;
                ex.sp.value = sp;
                tbClockTicked = 0; // fresh run: no in-run flush yet
                tbStallTicked = 0;
                const artSeeded = tbArtSeed(ex);
                tbActiveEx = artSeeded ? ex : null;
                // Latch delivery seeds (generalized §332): threshold =
                // insts to next periodic-source pend (SysTick/TIM
                // argmin); snapshot = that source would deliver now.
                try {
                    if (ex.tbTickDueAt) {
                        let due = 0x3FFFFFFFFFFFFFFFn;
                        if (typeof bindings.tb_next_due_delta === 'function') {
                            const nd = Number(bindings.tb_next_due_delta());
                            if (nd >= 0) due = BigInt(nd);
                        } else if (typeof systick_next_delta === 'function') {
                            const sd = Number(systick_next_delta());
                            if (sd >= 0) due = BigInt(sd);
                        }
                        ex.tbTickDueAt.value = due;
                        // dok must describe the argmin source specifically:
                        // mixing sources here can latch-exit with nothing
                        // deliverable and churn submits at the same pc.
                        let dok = 0;
                        if (typeof bindings.tb_next_due_delta === 'function' && typeof cpu.tb_due_deliverable === 'function') {
                            dok = cpu.tb_due_deliverable() ? 1 : 0;
                        } else if (typeof cpu.tb_systick_deliverable === 'function') {
                            dok = cpu.tb_systick_deliverable() ? 1 : 0;
                        }
                        ex.tbDeliverOk.value = dok;
                    }
                } catch {}
                // Fuel caps in guard mode were tried here (tick-boundary,
                // 4096, 64) for the Flipper run-phase corruption: every
                // cap either still corrupted FreeRTOS list state or
                // killed the speed gain (submit churn). The corruption
                // is delivery-quantization-class (§247 family), not
                // per-access semantics — see AGENTS §319. Runs uncapped.
                const capBudget = budget | 0;
                const ret = ex.run(capBudget);
                const insts = Number(ret & 0xFFFFFFFFn);
                const kind = Number(ret >> 32n);
                // ART readback (executed prefix on miss paths too):
                // stall total + line state back to the CPU.
                let stallTotal = 0;
                if (artSeeded) { stallTotal = tbArtTake(ex); tbArtStalls += stallTotal; }
                tbActiveEx = null;
                // Registers always describe the executed prefix: a miss
                // does not execute the faulting item.
                for (let i = 0; i < 8; i++) regs[i] = ex['r' + i].value;
                for (const [r, nm] of HI) regs[r] = ex[nm].value;
                if (!noBulk && typeof cpu.set_regs_bulk === 'function') {
                    const bulk = Array.from(regs.slice(0, 13));
                    bulk.push(regs[14], ex.xpsr.value);
                    cpu.set_regs_bulk(bulk);
                } else {
                    for (let i = 0; i < 8; i++) cpu.set_reg(i, regs[i]);
                    for (const [r] of HI) cpu.set_reg(r, regs[r]);
                    cpu.set_xpsr(ex.xpsr.value);
                }
                if (insts > 0 || stallTotal > tbStallTicked) {
                    // Remainder only: in-run time-register flushes already
                    // ticked tbClockTicked insts + tbStallTicked stalls
                    // (see tbDevice). Total ticked per run is exactly
                    // insts + stallTotal — the same cycle-clock delta
                    // the interpreter publishes for the same fetches.
                    const rem = (insts - tbClockTicked) + (stallTotal - tbStallTicked);
                    if (rem > 0) { try { tick_n(rem); } catch {} }
                    tbTranslated += insts;
                    // Run-length accounting (tbShort gate) counts only
                    // non-miss runs: a kind-1/5 miss records a tiny prefix
                    // that would poison the entry's average and permanently
                    // decline a shape that actually translates (Round 5).
                    if (kind !== 1 && kind !== 5) {
                        e.run = ((e.run | 0) + 1) | 0;
                        e.runInst = (e.runInst || 0) + insts; // plain number: |0 wraps at 2^31 cumulative inst -> hot blocks short-gate/decline
                    }
                }
                if (kind === 1 || kind === 5) {
                    // Miss (or a device-service error): continue in the
                    // interpreter at the faulting item. insts counts the
                    // exact prefix already executed. kind-5 means the
                    // host model service threw — report it, then retry
                    // natively (the interpreted MMIO path is native WASM,
                    // not the JS service, so it cannot rethrow).
                    if (kind === 5) {
                        try { if (!tbFirstErr) tbFirstErr = 'device-service-error'; } catch {}
                    } else {
                        tbMissRetry++;
                    }
                    try {
                        if (tbDevSpace(ex.tb_addr.value >>> 0)) tbMissDev++; else tbMissMem++;
                    } catch {}
                    try {
                        tbMissPc = ex.tb_pc.value >>> 0;
                        cpu.set_pc(tbMissPc);
                    } catch {}
                    return insts;
                }
                tbHits++;
                if (kind === 3) tbKind3++;
                if (kind === 0) {
                    cpu.set_pc((base + (meta >> 1) * 2) >>> 0);
                } else if (kind === 4) {
                    // A translated run stopped after an MMIO instruction
                    // whose model access latched an interrupt (or the
                    // watchdog): resume at the next instruction; the
                    // outer loop delivers the exception before the next
                    // translated run.
                    cpu.set_pc(ex.tb_pc.value >>> 0);
                } else if (kind === 3) {
                    cpu.set_pc(ex.tb_addr.value >>> 0);
                }
                // kind 2 (fuel out): the module reports the innermost loop
                // top in tb_addr, so a flat run resumes there and a nested
                // fuelled-out inner top resubmits as a standalone shape.
                if (kind === 2) {
                    try { cpu.set_pc(ex.tb_addr.value >>> 0); } catch {}
                }
                return insts;
            } catch (err) {
                tbActiveEx = null;
                try { if (!tbFirstErr) tbFirstErr = String((err && err.message) || err).slice(0, 200); } catch {}
                return 0;
            }
        };
        // ── flat whole-program module (pilot) ───────────────────────────
        // One module holding every reachable block of the image; the
        // driver only feeds it the pc and reads back (kind, insts).
        // Opt-in via createEmulator({ flat: true }); requires direct mode
        // (shared memory) and the tb_flat_translate export.
        const HI_REGS = [[8, 'r8'], [9, 'r9'], [10, 'r10'], [11, 'r11'], [12, 'r12'], [14, 'lr']];
        let flatInst = null, flatTried = false;
        let flatBlocksOut = null, flatInstOut = null;
        const flatTry = (pc, budget) => {
            if (!flatTried) {
                flatTried = true;
                try {
                    if (typeof bindings.tb_flat_build === 'function') {
                        const out = bindings.tb_flat_build(firmware, tbSegsFor().flat);
                        if (out && out.bytes && out.bytes.length) {
                            flatInst = new WebAssembly.Instance(
                                new WebAssembly.Module(out.bytes), tbImports);
                            flatBlocksOut = Array.from(out.blocks);
                            flatInstOut = flatInst;
                        }
                    }
                } catch (e) {
                    try { if (!tbFirstErr) tbFirstErr = 'flat: ' + String((e && e.message) || e).slice(0, 160); } catch {}
                }
            }
            if (!flatInst) return 0;
            const ex = flatInst.exports;
            try { if (!ex.covers(pc >>> 0)) return 0; } catch { return 0; }
            try {
                const regs = cpu.get_regs();
                const sp = cpu.get_sp();
                const xpsr = cpu.get_xpsr();
                for (let i = 0; i < 8; i++) ex['r' + i].value = regs[i];
                for (const [r, nm] of HI_REGS) ex[nm].value = regs[r];
                ex.xpsr.value = xpsr;
                ex.sp.value = sp;
                ex.tbFuel.value = 4096; // wasm call-stack bound (blocks/run)
                tbClockTicked = 0; // fresh run: no in-run flush yet
                tbStallTicked = 0;
                // Flat modules charge the same ART stalls as loop TB
                // (tbArt* globals at 23-26, same seed/take contract):
                // seed from the CPU ART state + ACR mirror, take the
                // stall total back below. In-run device flushes stay
                // stall-aware via tbActiveEx.
                const artSeeded = tbArtSeed(ex);
                tbActiveEx = artSeeded ? ex : null;
                const ret = ex.run(pc >>> 0, budget | 0);
                const insts = Number(ret & 0xFFFFFFFFn);
                const kind = Number(ret >> 32n);
                let stallTotal = 0;
                if (artSeeded) { stallTotal = tbArtTake(ex); tbArtStalls += stallTotal; }
                tbActiveEx = null;
                for (let i = 0; i < 8; i++) regs[i] = ex['r' + i].value;
                for (const [r, nm] of HI_REGS) regs[r] = ex[nm].value;
                if (!noBulk && typeof cpu.set_regs_bulk === 'function') {
                    const bulk = Array.from(regs.slice(0, 13));
                    bulk.push(regs[14], ex.xpsr.value);
                    cpu.set_regs_bulk(bulk);
                } else {
                    for (let i = 0; i < 8; i++) cpu.set_reg(i, regs[i]);
                    for (const [r] of HI_REGS) cpu.set_reg(r, regs[r]);
                    cpu.set_xpsr(ex.xpsr.value);
                }
                // Flat blocks move r13 (push/pop). set_regs_bulk has no sp
                // slot; set_reg(13) writes the live r13 and the next
                // interpreter instruction re-syncs the MSP/PSP bank (same
                // rule as the run-loop bank sync).
                // set_reg intentionally ignores r13 (loop TB never moves
                // SP). Flat PUSH/POP does — use the dedicated export.
                if (typeof cpu.set_sp === 'function') {
                    try { cpu.set_sp(ex.sp.value >>> 0); } catch {}
                }
                if (insts > 0 || stallTotal > tbStallTicked) {
                    // Remainder only (see tbExecDirectInner): in-run
                    // time-register flushes already ticked tbClockTicked
                    // insts + tbStallTicked stalls. The miss path's
                    // native step(1) below publishes its own instruction
                    // (+ its fetch stall — a hit, since the flat fetch
                    // charge above already buffered the line), keeping
                    // the total exact.
                    const rem = (insts - tbClockTicked) + (stallTotal - tbStallTicked);
                    if (rem > 0) { try { tick_n(rem); } catch {} }
                    tbTranslated += insts;
                    tbHits++;
                }
                if (kind === 1 || kind === 5) {
                    // Miss: interpreter executes the unsupported item.
                    if (kind === 5) {
                        try { if (!tbFirstErr) tbFirstErr = 'device-service-error'; } catch {}
                    } else {
                        tbMissRetry++;
                    }
                    try { cpu.set_pc(ex.tb_pc.value >>> 0); } catch {}
                    // A flat miss returns >0, so the step loop `continue`s
                    // without ever running the interpreter — unlike
                    // tbExecDirect, which leaves tbMissPc for the loop.
                    // Execute the missed instruction HERE or pc never
                    // advances (2026-11-25: 20M miss-retries, zero UART).
                    let c1 = 0;
                    try { c1 = cpu.step(1); } catch {}
                    return insts + c1;
                }
                // kind 2 (budget/fuel out), 3 (out-of-module branch),
                // 4 (IRQ/reset latch): resume at tb_addr / tb_pc.
                if (kind === 4) {
                    try { cpu.set_pc(ex.tb_pc.value >>> 0); } catch {}
                } else {
                    try { cpu.set_pc(ex.tb_addr.value >>> 0); } catch {}
                }
                return insts;
            } catch (e) {
                try { if (!tbFirstErr) tbFirstErr = 'flat-run: ' + String((e && e.message) || e).slice(0, 160); } catch {}
                flatInst = null; // poisoned instance (stack overflow etc.): rebuild next submit
                return 0;
            }
        };
        const flatOn = flat && !strictCm0 && !strictCm3 && !v8m && !tz && !secureOnly && tbDirect && typeof bindings.tb_flat_build === 'function';
        const tbExec = (e, base, budget, meta, segs) => (tbDirect
            ? tbExecDirect(e, base, budget, meta)
            : tbExecMirror(e, base, budget, meta, segs));
        // Shared translated-run executor: sync mirror + regs, run to
        // fuel-out/completion/exit/miss, sync back. `base` is the translate
        // base (loop top); pc advances from it on kind-0 completion.
        const tbExecMirror = (e, base, budget, meta, segs) => {
            const ex = e.instance.exports;
            // Segmented mirror sync (4KB pages). Pre-run: sync pages for
            // Exact-range mirror sync (no page rounding): sync-in covers
            // static slot addrs per run; the dirty trailer records exact
            // (addr, size) store ranges for writeback. Mirror-is-GO within
            // the run: loads see own stores. Post-run (kind 0/2/3): write
            // back coalesced trailer spans, then regs, then pc. Miss path
            // NEVER writes back (mirror stores are discarded by
            // re-syncing) — otherwise a retried/give-up run would apply
            // stores twice.
            // Guest address + clamp length for a mirror offset (inverse
            // of mirrorOff; null when outside every segment).
            const moToGuest = (mo) => {
                for (const g of segs.list) {
                    if (g.off === undefined) continue;
                    if (mo >= g.off && mo < g.off + g.size) {
                        return [(g.base + (mo - g.off)) >>> 0, g.off + g.size - mo];
                    }
                }
                return null;
            };
            const mirrorOff = (addr) => {
                for (const g of segs.list) {
                    if (addr >= g.base && addr < g.base + g.size) return g.off + (addr - g.base);
                }
                return -1;
            };
            // Validity bitmap base from the model (never hardcoded).
            // 1 bit per 4KB mirror page; set on every successful sync,
            // cleared per run start.
            const BITBASE = (typeof bindings.tb_valid_base === 'function'
                ? bindings.tb_valid_base()
                : 262144) >>> 0;
            const setValid = (mo, len) => {
                try {
                    const mem = new Uint8Array(ex.mem.buffer);
                    const first = mo >>> 12, last = (mo + len - 1) >>> 12;
                    for (let p = first; p <= last; p++) mem[BITBASE + (p >>> 3)] |= (1 << (p & 7));
                } catch {}
            };
            const syncRange = (addr, len) => {
                const mo = mirrorOff(addr);
                if (mo < 0) return false;
                let gb;
                try {
                    gb = wuc.mem_read(BigInt(addr >>> 0), len);
                } catch { return false; }
                try {
                    new Uint8Array(ex.mem.buffer).set(
                        new Uint8Array(gb.buffer, gb.byteOffset, len), mo);
                } catch { return false; }
                setValid(mo, len);
                return true;
            };
            const slotAddrs = (pairs, regs, sp) => {
                const out = [];
                for (let i = 0; i + 1 < pairs.length; i += 2) {
                    const pack = pairs[i] >>> 0;
                    const word = (pack >> 5) & 1; // pack bit5: 1 = word, 0 = byte
                    let off = pairs[i + 1] | 0;
                    const base = pack & 0x1F;
                    const bv = base === 15 ? sp : regs[base];
                    if (bv === undefined) continue;
                    out.push([(bv + off) >>> 0, word ? 4 : 1]);
                }
                return out;
            };
            // Pre-sync is EXACT slot ranges (no neighborhood expansion):
            // an earlier [-4KB,+32KB) hood window showed zero benefit in
            // isolation (identical retry counts and MIPS on eth_heavy,
            // 3x3 back-to-back) while tripling cold-submit sync volume,
            // so it was removed. Striding loops page in via demand misses
            // (fault-page sync + re-run, exec is ~500 MIPS so re-runs are
            // cheap); warm pages are skipped by validity gating anyway.
            // Merge slot ranges into spans (gap <= 4KB merges stack-local
            // clusters into one mem_read; span cap 64KB). Mirror bytes
            // from gaps are never written back (only trailer ranges are),
            // so merging is always safe.
            const slotSpans = (pairs, regs, sp, budget) => {
                const _ = budget;
                const rs = slotAddrs(pairs, regs, sp).sort((a, b) => a[0] - b[0]);
                const out = [];
                let cur = null;
                for (const [a, n] of rs) {
                    if (!cur) { cur = [a, n]; continue; }
                    const end = cur[0] + cur[1];
                    if (a <= end + 4096 && a + n - cur[0] <= 65536) {
                        cur[1] = Math.max(end, a + n) - cur[0];
                    } else { out.push(cur); cur = [a, n]; }
                }
                if (cur) out.push(cur);
                return out;
            };
            // Dirty-trailer ranges [(addr,size)] for writeback or re-sync.
            // Cleared at every run start.
            const trailerRanges = () => {
                const out = [];
                try {
                    const cnt = ex.dirtyCount.value | 0;
                    if (cnt <= 0) return out;
                    const dv = new DataView(ex.mem.buffer);
                    for (let i = 0; i < cnt; i++) {
                        out.push([dv.getUint32(8 + i * 8, true) >>> 0, dv.getUint32(12 + i * 8, true) >>> 0]);
                    }
                } catch {}
                return out;
            };
            const writeback = () => {
                // Coalesce OVERLAPPING/ADJACENT ranges only (gap 0).
                // Merging across gaps is UNSOUND with exact-range
                // pre-sync: gap bytes in the mirror were never synced
                // (zeros) and would be written over real guest data
                // (caught live: a strided framebuffer column zeroed guest
                // RAM and broke DOOM WAD lookup). Span cap 256KB bounds
                // waste. Loop-emitted
                // ranges arrive nearly sorted (ascending addresses), so
                // skip the sort when a linear check passes — V8's sort
                // on hundreds of tiny arrays costs more than the writes.
                let rs = trailerRanges();
                let sorted = true;
                for (let i = 1; i < rs.length; i++) {
                    if (rs[i][0] < rs[i - 1][0]) { sorted = false; break; }
                }
                if (!sorted) rs = rs.slice().sort((a, b) => a[0] - b[0]);
                tbPagesOut += rs.length;
                // Gap-0 coalesced spans (order preserved).
                const spans = [];
                let cur = null;
                for (const [a, n] of rs) {
                    if (!cur) { cur = [a, n]; continue; }
                    const end = cur[0] + cur[1];
                    if (a <= end && a + n - cur[0] <= 262144) {
                        cur[1] = Math.max(end, a + n) - cur[0];
                    } else { spans.push(cur); cur = [a, n]; }
                }
                if (cur) spans.push(cur);
                // One batched scatter-write per run instead of one
                // crossing per span: strided stores (framebuffer column
                // = ~200 x 1-4B spans) paid a full bindgen crossing each
                // and dominated hit cost (DOOM A/B). mem_write_multi
                // (WasmCpu method, like mem_write) has identical
                // semantics (ordered, same bytes); falls back to
                // per-span writes when absent (older vendor).
                if (spans.length > 0 && typeof cpu.mem_write_multi === 'function') {
                    try {
                        const mem = new Uint8Array(ex.mem.buffer);
                        let total = 0;
                        const items = [];
                        for (const [a, n] of spans) {
                            const mo = mirrorOff(a);
                            if (mo < 0 || n <= 0) continue;
                            items.push([a >>> 0, mo, n]);
                            total += n;
                        }
                        if (items.length > 0) {
                            const pairs = new Uint32Array(items.length * 2);
                            const blob = new Uint8Array(total);
                            let bo = 0, pi = 0;
                            for (const [a, mo, n] of items) {
                                pairs[pi++] = a; pairs[pi++] = n;
                                blob.set(mem.subarray(mo, mo + n), bo);
                                bo += n;
                            }
                            cpu.mem_write_multi(pairs, blob);
                        }
                    } catch {}
                } else {
                    for (const [a, n] of spans) {
                        try {
                            const mo = mirrorOff(a);
                            if (mo >= 0) {
                                const bytes = new Uint8Array(ex.mem.buffer).slice(mo, mo + n);
                                wuc.mem_write(BigInt(a >>> 0), bytes);
                            }
                        } catch {}
                    }
                }
            };
            const clearValid = () => {
                try {
                    new Uint8Array(ex.mem.buffer).fill(0, BITBASE, BITBASE + 1024);
                } catch {}
            };
            const ensureValid = () => {
                // Lazy per-instance clear on generation change.
                try {
                    if (e.clearGen !== tbGen) {
                        clearValid();
                        e.clearGen = tbGen;
                    }
                } catch {}
            };
            // Sync the 4KB page containing a fault address (validity is
            // page-granular), clamped to the segment end.
            const syncFaultPage = (faddr) => {
                const page = (faddr & ~0xFFF) >>> 0;
                for (const g of segs.list) {
                    if (page >= g.base && page < g.base + g.size) {
                        return syncRange(page, Math.min(4096, g.base + g.size - page));
                    }
                }
                return syncRange(faddr, 4);
            };
            // High registers by EXPORT name ('lr', not 'r14').
            const HI = [[8, 'r8'], [9, 'r9'], [10, 'r10'], [11, 'r11'], [12, 'r12'], [14, 'lr']];
            const syncRegsTo = (dst, regs, xpsr, sp) => {
                for (let i = 0; i < 8; i++) dst['r' + i].value = regs[i];
                for (const [r, nm] of HI) dst[nm].value = regs[r];
                dst.xpsr.value = xpsr;
                dst.sp.value = sp;
            };
            // Bulk reg sync-back to the CPU: [r0..r12, lr, xpsr] in ONE
            // crossing (was: 15 set_reg calls per run).
            const cpuBulk = (regs, xpsr) => {
                if (!noBulk && typeof cpu.set_regs_bulk === 'function') {
                    // get_regs() returns a Uint32Array (no push/concat):
                    // build a real Array for the bulk layout.
                    const bulk = Array.from(regs.slice(0, 13));
                    bulk.push(regs[14], xpsr);
                    cpu.set_regs_bulk(bulk);
                } else {
                    for (let i = 0; i < 8; i++) cpu.set_reg(i, regs[i]);
                    for (const [r] of HI) cpu.set_reg(r, regs[r]);
                    cpu.set_xpsr(xpsr);
                }
            };
            const readRegsBack = (src, regs) => {
                for (let i = 0; i < 8; i++) regs[i] = src['r' + i].value;
                for (const [r, nm] of HI) regs[r] = src[nm].value;
            };
            syncGen(); // single gatekeeper: RAM changed => tbGen++ (lazy clear)
            try {
                let regs = cpu.get_regs();
                let sp = cpu.get_sp();
                const addrs = slotSpans(e.loads, regs, sp, budget).concat(slotSpans(e.stores, regs, sp, budget));
                // Validity-gated sync: skip 4KB pages whose bit is set
                // (synced since the last real RAM change — mirror holds
                // the latest bytes, including prior translated stores).
                // Without this the pre-run loop re-reads ~100KB of hood
                // windows per hit (~50us) even when nothing changed.
                const syncNeeded = (mo, len) => {
                    let mem;
                    try { mem = new Uint8Array(ex.mem.buffer); } catch { return null; }
                    const first = mo >>> 12, last = (mo + len - 1) >>> 12;
                    const out = [];
                    let cs = -1, ce = -1;
                    for (let pg = first; pg <= last; pg++) {
                        let has = false;
                        try { has = ((mem[BITBASE + (pg >>> 3)] >>> (pg & 7)) & 1) !== 0; } catch {}
                        if (!has) {
                            const ps = Math.max(mo, pg * 4096), pe = Math.min(mo + len, (pg + 1) * 4096);
                            if (cs < 0) { cs = ps; ce = pe; }
                            else if (ps <= ce) { ce = Math.max(ce, pe); }
                            else { out.push([cs, ce - cs]); cs = ps; ce = pe; }
                        }
                    }
                    if (cs >= 0) out.push([cs, ce - cs]);
                    return out;
                };
                for (const [a, n] of addrs) {
                    const mo = mirrorOff(a);
                    if (mo < 0) { if (syncRange(a, n)) tbPagesIn++; continue; }
                    const gaps = syncNeeded(mo, n);
                    if (gaps === null) { if (syncRange(a, n)) tbPagesIn++; continue; }
                    for (const [smo, slen] of gaps) {
                        const g = moToGuest(smo);
                        if (!g) continue;
                        if (syncRange(g[0], Math.min(slen, g[1]))) tbPagesIn++;
                    }
                }
                // Entry snapshot for miss-retry restore (mirror stores are
                // discarded by re-sync, so restoring regs un-runs it).
                const snapR = regs.slice();
                const snapX = cpu.get_xpsr();
                syncRegsTo(ex, regs, snapX, sp);
                try { ex.dirtyCount.value = 0; } catch {}
                ensureValid();
                let retries = 0;
                for (;;) {
                    // ART: reseed per attempt (a retry re-runs from the
                    // entry snapshot; the CPU ART state is untouched
                    // until the success-path take below).
                    tbArtSeed(ex);
                    const ret = ex.run(budget | 0);
                    const insts = Number(ret & 0xFFFFFFFFn);
                    const kind = Number(ret >> 32n);
                    if (kind === 1 && retries < 16) {
                        tbMissRetry++;
                        // Mirror miss (unmapped addr OR unsynced page):
                        // NO writeback (see above); restore entry regs,
                        // clear the trailer (mirror stores are overwritten
                        // identically on retry), sync the faulting page
                        // (sets its valid bit), re-run. Retry preserves
                        // determinism: same entry state, mirror superset.
                        retries++;
                        const faddr = ex.tb_addr.value >>> 0;
                        syncRegsTo(ex, snapR, snapX, sp);
                        try { ex.dirtyCount.value = 0; } catch {}
                        if (!syncFaultPage(faddr)) {
                            cpuBulk(snapR, snapX);
                            return 0; // outside every segment: interpret
                        }
                        for (const [a, n] of addrs) {
                            const mo = mirrorOff(a);
                            if (mo < 0) { if (syncRange(a, n)) tbPagesIn++; continue; }
                            const gaps = syncNeeded(mo, n);
                            if (gaps === null) { if (syncRange(a, n)) tbPagesIn++; continue; }
                            for (const [smo, slen] of gaps) {
                                const g = moToGuest(smo);
                                if (!g) continue;
                                if (syncRange(g[0], Math.min(slen, g[1]))) tbPagesIn++;
                            }
                        }
                        regs = snapR.slice();
                        continue;
                    }
                    if (kind === 1) {
                        cpuBulk(snapR, snapX);
                        return 0;
                    }
                    writeback();
                    readRegsBack(ex, regs);
                    cpuBulk(regs, ex.xpsr.value);
                    // ART: success-path take (stall total + line state
                    // writeback); give-up returns above never take, so
                    // the interpreter re-charges from the entry state.
                    const stallTotalM = tbArtTake(ex);
                    tbArtStalls += stallTotalM;
                    try { tick_n(insts + stallTotalM); } catch {}
                    tbHits++;
                    tbTranslated += insts;
                    e.run = ((e.run | 0) + 1) | 0;
                    e.runInst = (e.runInst || 0) + insts; // plain number (see tbShort 2^31 wrap)
                    if (kind === 3) tbKind3++;
                    if (kind === 0) {
                        // completed: advance past the region.
                        const exitOff = meta >> 1;
                        cpu.set_pc((base + exitOff * 2) >>> 0);
                    } else if (kind === 3) {
                        // forward-branch exit: resume at the branch target.
                        cpu.set_pc(ex.tb_addr.value >>> 0);
                    }
                    // kind 2 (fuel out): resume at the emitted tb_addr
                    // (flat: the entry pc, identical to the old leave-pc
                    // behavior; nested: the fuelled-out inner top, which
                    // resubmits as a standalone shape).
                    if (kind === 2) {
                        try { cpu.set_pc(ex.tb_addr.value >>> 0); } catch {}
                    }
                    return insts;
                }
            } catch (e) { try { if (!tbFirstErr) tbFirstErr = String((e && e.message) || e).slice(0, 200); } catch {} return 0; }
        };
        const bytesEqual = (a, b) => {
            if (a.length !== b.length) return false;
            for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
            return true;
        };
        // Budget runner mixing translated loops + native chunks. Returns
        // total instructions executed (feeds instCount + servicing exactly
        // like cpu.step's count does).
        // Adaptive backoff: tbTryLoop on never-translating firmware
        // (blinky: 5000 declines, 0 hits) costs a mem_read + compare per
        // chunk for nothing. After 200 consecutive declines, probe only
        // every 32nd chunk — overhead drops ~97% while translatable
        // firmware (hits reset the count long before 200) never backs
        // off. Skipping is always sound: decline === interpret anyway.
        let tbDeclines = 0;
        const tbRun = (n) => {
            let done = 0;
            let hitThisRun = false;
            if (!tbDirect) syncGen(); // inter-step servicing may have written guest RAM
            while (done < n) {
                if (cpu.fault_pc() !== 0xFFFFFFFF) break;
                // Delivery firmware: a translated run cannot take an
                // exception (it never touches the NVIC). Deliver through
                // the interpreter while one is ready. The predicate is the
                // core's own selection (enabled + unmasked + preempting);
                // raw NVIC pending would livelock on disabled/masked IRQs.
                if (deliverIrqs && cpu.pending_exception_ready()) {
                    const c = cpu.step(1);
                    done += c;
                    if (c < 1) break;
                    continue;
                }
                const pc = cpu.get_pc() & 0xFFFFFFFE;
                let step = 0;
                if (flatOn) {
                    step = flatTry(pc, n - done);
                    if (step > 0) { done += step; tbDeclines = 0; hitThisRun = true; continue; }
                }
                if (tbDeclines < 200 || (tbDeclines % 32) === 0) {
                    if (tbD) {
                        const _p0 = performance.now();
                        step = tbTryLoop(pc, n - done);
                        tbD.probeNs += performance.now() - _p0;
                        tbD.probeCalls++;
                    } else {
                        step = tbTryLoop(pc, n - done);
                    }
                }
                // A translated run that missed leaves pc on the item it
                // cannot emit. Execute exactly that item natively, then
                // submit again: the next pc sits inside the loop body, so
                // mid-entry translation takes over. (Without this the
                // tail falls into the 4096-instruction interpret chunk and
                // runs many loop iterations untranslated.)
                if (tbMissPc !== 0) {
                    const mp = tbMissPc;
                    tbMissPc = 0;
                    if ((cpu.get_pc() & 0xFFFFFFFE) === mp) {
                        const c1 = cpu.step(1);
                        done += c1;
                        if (c1 < 1) break;
                        continue;
                    }
                }
                if (step > 0) { done += step; tbDeclines = 0; hitThisRun = true; continue; }
                tbDeclines++;
                tbFallbacks++;
                // Latch-exit resync: a translated run exits at its forward
                // branch target (e.g. an outer-loop latch block), where the
                // next submit deterministically declines (cached). The old
                // path interpret-chunked 4096 instrs from there — for a
                // counted nested loop that is ~600 iterations interpreted
                // EVERY outer iteration (~20% of all instructions), while
                // the translatable inner top sits 2-4 instructions away.
                // When this call already hit and the decline is the cached
                // deterministic kind, single-step natively (bounded) until
                // pc reaches a known translatable entry, then resubmit.
                // Never-translating firmware never hits, so it keeps the
                // chunk+backoff path untouched.
                if (hitThisRun && tbFast.size) {
                    const declinedHere = tbFast.get(pc >>> 0);
                    // wt-pace: also resync past SHORT-gated entries (not only
                    // permanently declined ones). Outer-latch mid-entries
                    // (delay_ms exits) exit after ~12 insts, get short-gated,
                    // and each decline otherwise forces a 4096-inst native
                    // chunk before the healthy inner entry resubmits. Pure
                    // predicate mirror of tbShort (no probe side effects).
                    const shortGated = (e) => !!(e && e.module && ((e.run | 0) > 1)
                        && (e.runInst / e.run) < TB_MIN_RUN);
                    if (declinedHere && declinedHere.e && (declinedHere.e.declined || shortGated(declinedHere.e))) {
                        // Known translatable loop tops (bases of hit
                        // entries; mid-body entries key by entry pc, so
                        // the top itself may have no tbFast entry yet).
                        const hitBases = new Set();
                        for (const f of tbFast.values()) {
                            if (f && f.e && !f.e.declined && !shortGated(f.e) && f.base != null) hitBases.add(f.base >>> 0);
                        }
                        let searched = 0;
                        let found = false;
                        for (let s = 0; s < 16 && done < n; s++) {
                            const prevPc = (cpu.get_pc() & 0xFFFFFFFE) >>> 0;
                            const c1 = cpu.step(1);
                            if (c1 < 1) break;
                            searched += c1;
                            done += c1;
                            if (cpu.fault_pc() !== 0xFFFFFFFF) break;
                            const npc = (cpu.get_pc() & 0xFFFFFFFE) >>> 0;
                            const f = tbFast.get(npc);
                            if (f && f.e && !f.e.declined && !shortGated(f.e)) { found = true; break; }
                            if (hitBases.has(npc)) { found = true; break; }
                            // Landed on a loop top via a taken backward
                            // branch: resubmit there even if no cache entry
                            // exists yet (the submit creates it). Skip known
                            // short-gated tops (outer-latch entries): the
                            // search continues to the healthy inner top.
                            if (npc < prevPc && !(f && f.e && shortGated(f.e))) { found = true; break; }
                        }
                        if (found) continue;
                        if (searched > 0 && done >= n) break;
                    }
                }
                // While backed off (no translation happening), step native
                // at the same 64K granularity as the tb-off path instead
                // of 4K probe chunks — the chunking itself was measurable.
                // Decline-adaptive slicing (§322 census): after a decline,
                // interp-step in SMALL slices probing for loop tops
                // (callee loops sit ~100s of insts past fn entries the
                // submits land on — a blind 4096 chunk overshoots them
                // every call). Slice grows with consecutive declines
                // (128/256/512 -> 4096, backoff >=200 unchanged) and
                // resets on any hit, so never-translating stretches pay
                // at most ~7 extra probes per hit-less burst segment.
                const chunk = Math.min(n - done, tbDeclines >= 200 ? 65536
                    : tbDeclines <= 1 ? 128 : tbDeclines <= 3 ? 256 : tbDeclines <= 7 ? 512 : 4096);
                let c;
                if (tbD) {
                    const _i0 = performance.now();
                    c = cpu.step(chunk);
                    tbD.interpNs += performance.now() - _i0;
                    tbD.interpCalls++;
                } else {
                    c = cpu.step(chunk);
                }
                done += c;
                if (c < chunk) break; // fault/sleep: outer logic resumes
                // No tbGen++ here: tbExec-entry syncGen() invalidates on
                // real RAM change (write_seq-gated), so writeless native
                // fragments keep a warm mirror across submits.
            }
            return done;
        };
        return {
            uc: wuc,
            get flatBlocks() { return flatBlocksOut || []; },
            get flatInst() { return flatInstOut; },
            read32: wread32, write32: wwrite32,
            getRegisters: () => { const r = cpu.get_regs(); return { R0: r[0], R1: r[1], R2: r[2], R3: r[3], R4: r[4], R5: r[5], R6: r[6], R7: r[7], R8: r[8], R9: r[9], R10: r[10], R11: r[11], R12: r[12], SP: r[13], LR: r[14], PC: r[15], XPSR: cpu.get_xpsr() >>> 0 }; },
            // VFPv4-SP file visibility (debugger pokes; Dd aliases S(2d)/S(2d+1)).
            getFpuState: () => ({ s: Array.from(cpu.get_sregs(), (v) => v >>> 0), fpscr: cpu.get_fpscr() >>> 0 }),
            getCoreState: () => ({ primask: cpu.get_primask ? cpu.get_primask() : -1, basepri: cpu.get_basepri ? cpu.get_basepri() : -1, faultmask: cpu.get_faultmask ? cpu.get_faultmask() : -1, excDepth: cpu.get_exc_depth ? cpu.get_exc_depth() : -1, ipsr: cpu.get_ipsr ? cpu.get_ipsr() : -1, psp: cpu.get_psp ? cpu.get_psp() : -1, msp: cpu.get_msp ? cpu.get_msp() : -1, control: cpu.get_control ? cpu.get_control() : -1, invpcDiag: cpu.get_invpc_diag ? cpu.get_invpc_diag() : -1, tailDiag: cpu.get_tail_diag ? cpu.get_tail_diag() : -1, itState: cpu.get_it_state ? cpu.get_it_state() : -1, svcTramp: cpu.get_svc_tramp_diag ? cpu.get_svc_tramp_diag() : [], excLog: cpu.get_exc_log ? cpu.get_exc_log() : [] }),
            setSreg: (i, v) => { cpu.set_sreg(i >>> 0, v >>> 0); },
            setFpscr: (v) => { cpu.set_fpscr(v >>> 0); },
            step: (n = 100000) => {
                // NRST held: peripherals in reset, CPU not executing. Still
                // advance the model clock so time-driven state settles, but
                // run no instructions and service no DMA/ETH/device paths.
                if (nrstAsserted) {
                    try { tick_peripherals(); } catch {}
                    return { instCount, stopped: false, pc: cpu.get_pc() };
                }
                // WFI/WFE sleep: advance virtual time (which fires the RTC
                // alarm etc.), drain any queued RX frames (the wire
                // delivers even though the guest can't re-arm — this is
                // what lets a WOL magic packet wake STOP), then wake
                // when an interrupt is pending.
                if (typeof cpu.sleeping === 'function' && cpu.sleeping()) {
                    // STANDBY vs STOP: sample PWR_CR PDDS (bit 1) on sleep
                    // entry. PDDS=1 -> STANDBY: latch SBF now (it must be
                    // visible even before wake), wake via pwr_wakeup_standby
                    // (WUF set, SBF kept). PDDS=0 -> STOP: legacy pwr_wakeup.
                    // Both are guarded (older wasm bundles lack the standby
                    // exports; PDDS sampling must not throw).
                    let standby = false;
                    try {
                        const cr = wread32(0x40007000) >>> 0;
                        standby = (cr & 0x2) !== 0;
                        if (standby && typeof pwr_enter_standby === 'function') pwr_enter_standby();
                    } catch {}
                    // Fast-forward: jump the virtual clock straight to
                    // the next SysTick fire (one tick_n) instead of
                    // creeping in 120000-instruction slices — each slice
                    // returned from step() and the harness paid a full
                    // step round-trip per slice. Falls back to the
                    // 120000 slice when SysTick is not armed (RTC-alarm
                    // wakes still land via the per-chunk RTC read +
                    // pending check). The FIRST chunk keeps the legacy
                    // semantics exactly (unclamped by the step budget,
                    // floored at 120000): shipped firmware proves real
                    // sleep by CYCCNT > 50k across the WFI (eth_feat WOL
                    // phase — an exact jump to a tick 20k cycles out, or
                    // a budget-clamped 20k slice, fails that proof while
                    // sleeping perfectly; the pre-existing branch ignored
                    // `n` entirely). Later chunks jump to the tick
                    // within the remaining budget.
                    let sleepAdv = 0;
                    while (true) {
                        const first = sleepAdv === 0;
                        if (!first && sleepAdv >= n) break;
                        let chunk = first ? 120000 : Math.min(120000, n - sleepAdv);
                        if (typeof systick_next_delta === 'function') {
                            try {
                                const sd = Number(systick_next_delta());
                                if (sd >= 0) {
                                    chunk = first
                                        ? Math.max(sd, 120000)
                                        : Math.min(Math.max(sd, 1), n - sleepAdv);
                                }
                            } catch {}
                        }
                        try { tick_n(chunk); } catch {}
                        sleepAdv += chunk;
                        try { periph_read(0x40002800, 4); } catch {}
                        // Sleep drain: force-deliver (no poll needed — the
                        // guest can't re-arm while asleep). The stale-poll
                        // drop above guarantees nothing was delivered early,
                        // so the queued magic is still here for IRQ62.
                        try { wDeliverRx(true); } catch {}
                        // Watchdog expiry while asleep: silicon resets
                        // even from STOP/WFI. Without this check a WFI
                        // guest with no pending IRQ sleeps forever — the
                        // step-end check is unreachable on the early
                        // return below and the latched event is never
                        // consumed there. Reset wins over wake.
                        let wdFired = false;
                        try { wdFired = is_watchdog_reset_requested(); } catch {}
                        if (wdFired) {
                            instCount += sleepAdv;
                            watchdogReboot();
                            return { instCount, stopped: false, pc: cpu.get_pc() };
                        }
                        if (has_pending_interrupt()) break;
                    }
                    if (has_pending_interrupt()) {
                        try {
                            if (((wread32(0xE000ED10) >>> 0) >> 2) & 1) {
                                if (standby && typeof pwr_wakeup_standby === 'function') pwr_wakeup_standby();
                                else pwr_wakeup();
                            }
                        } catch {}
                        try { cpu.wake(); } catch {}
                    } else {
                        instCount += sleepAdv;
                        // Phase 2 sleep interleave: a sleeping CPU1 must
                        // not starve CPU2 slices (phase-1 limit). Run
                        // CPU2's half-rate slice, then the per-step
                        // model tick the early return would skip.
                        if (dualOn) {
                            try { instCount += cpu.cpu2_step(Math.max(1, n >> 1)); } catch {}
                            try { tick_peripherals(); } catch {}
                        }
                        return { instCount, stopped: false, pc: cpu.get_pc() };
                    }
                }
                // Debug stand-down (debug fabric): translated blocks
                // would skip breakpoint PCs / watched accesses and run
                // straight through a halt, so while the core is halted
                // or breakpoints/watchpoints are armed this step is
                // interpreter-only. cpu.step() returns 0 while halted
                // (the Rust run loop checks at slice entry).
                let dbgHaltedNow = false;
                let dbgActive = false;
                try {
                    dbgHaltedNow = typeof cpu.debug_halted === 'function' && cpu.debug_halted();
                    dbgActive = dbgHaltedNow || (typeof cpu.debug_armed === 'function' && cpu.debug_armed());
                } catch {}
                const c = (tbEnabled && !dbgActive) ? tbRun(n) : cpu.step(n);
                instCount += c;
                if (dualOn) {
                    // CPU2 slice at half rate (WB CM0+ 32 MHz vs CM4
                    // 64 MHz): n/2 interpreted instructions. cpu2_step
                    // publishes to the shared virtual clock itself (like
                    // step), so NO tick_n for its count — tick_peripherals
                    // below stays the single per-step model tick. TB above
                    // remains CPU1-only. (A sleeping CPU1 runs its CPU2
                    // slice in the sleep branch above — phase-2
                    // interleave — instead of returning early.)
                    try { instCount += cpu.cpu2_step(Math.max(1, n >> 1)); } catch {}
                }
                // The core published its executed count itself mid-step, so
                // tick WITHOUT adding here (tick_n(c) would double-count).
                try { tick_peripherals(); } catch {}
                wProcessDma();
                wProcessFlash();
                wProcessDma2d();
                wProcessEth();
                try { processDevices(); } catch {}
                if (ENV.WASM_DBG && rxQueue.length > 0) console.log(`[wasm-step] pc=0x${(cpu.get_pc() >>> 0).toString(16)} rxpoll=${eth_is_rx_poll() ? 1 : 0} q=${rxQueue.length}`);
                if (tbWatchdogPending || is_watchdog_reset_requested()) watchdogReboot();
                const faulted = cpu.fault_pc() !== 0xFFFFFFFF;
                return { instCount, stopped: faulted, halted: dbgHaltedNow || (typeof cpu.debug_halted === 'function' && cpu.debug_halted()), pc: cpu.get_pc() };
            },
            drainUart: () => { try { return get_uart_output(); } catch { return ''; } },
            dualCore: dualOn,
            // CPU2's live PC (0xFFFFFFFF until created / on old bundles).
            // Probes assert each core executes in its own flash bank.
            cpu2Pc: () => { try { return typeof cpu.get_pc2 === 'function' ? cpu.get_pc2() >>> 0 : 0xFFFFFFFF; } catch { return 0xFFFFFFFF; } },
            // CPU2-memory read (private copy when cpu2PrivateMem, else
            // the shared memory) — HE RAM evidence for dual-core probes.
            cpu2Read32: (a) => { try { return typeof cpu.cpu2_read32 === 'function' ? cpu.cpu2_read32(a >>> 0) >>> 0 : cpu.read32(a) >>> 0; } catch { return 0; } },
            cpu2Regs: () => { try { return typeof cpu.get_regs2 === 'function' ? cpu.get_regs2() : []; } catch { return []; } },
            // MHU diagnostic counters [HP->SE, HP->HE, HE->SE, HE->HP,
            // se_replies HP, se_replies HE] (zeros on old bundles).
            mhuStats: () => { try { return typeof bindings.mhu_stats === 'function' ? Array.from(bindings.mhu_stats()) : [0, 0, 0, 0, 0, 0]; } catch { return [0, 0, 0, 0, 0, 0]; } },
            // Phase 2: the M0+ image CPU2 boots from (null single-core),
            // kept on the handle so hosts/tests can verify what
            // loadImage/bootPreset reapplies.
            m0Firmware: m0Image,
            tbStats: () => (tbEnabled ? tbStats() : { hits: 0, fallbacks: 0, entries: 0 }),
            // Census scope flip (see tbEligible): on = admitted (if the
            // construction-time verdict allowed it), off = pure interp.
            setTb: (v) => {
                tbEnabled = v ? tbEligible : false;
                try { if (typeof cpu.set_tb_active === 'function') cpu.set_tb_active(!!tbEnabled); } catch {}
            },
            tbDiag: () => (tbD ? {
                probeNs: tbD.probeNs, probeCalls: tbD.probeCalls,
                readNs: tbD.readNs, readCalls: tbD.readCalls,
                metaNs: tbD.metaNs, metaCalls: tbD.metaCalls,
                buildNs: tbD.buildNs, buildCalls: tbD.buildCalls, cacheHit: tbD.cacheHit,
                fastHit: tbD.fastHit, fastSize: tbFast.size, fastNs: tbD.fastNs,
                execNs: tbD.execNs, execCalls: tbD.execCalls,
                interpNs: tbD.interpNs, interpCalls: tbD.interpCalls,
                attempts: tbD.attempts, metaDecl: tbD.metaDecl, cacheDecl: tbD.cacheDecl,
                shortDecl: tbD.shortDecl, gateDecl: tbD.gateDecl,
                execFail: tbD.execFail, execThrow: tbD.execThrow,
                assistTop: tbD.assistTop, assistMid: tbD.assistMid,
                declinePc: tbD.declinePc, hitPc: tbD.hitPc, hitInst: tbD.hitInst,
                midTop: tbD.midTop, topDecl: tbD.topDecl,
                eMpu: tbD.eMpu, eIt: tbD.eIt, eNoFn: tbD.eNoFn,
                eBuild: tbD.eBuild, eInst: tbD.eInst,
                eBuildMsg: tbD.eBuildMsg, eInstMsg: tbD.eInstMsg, topDeclInfo: tbD.topDeclInfo,
                buildInfo: tbD.buildInfo, badBytes: tbD.badBytes || null, badTop: tbD.badTop || 0, badEntry: tbD.badEntry || 0,
            } : null),
            injectFrame: (frame) => { rxQueue.push(frame instanceof Uint8Array ? frame : new Uint8Array(frame)); trimRxQueue(); },
            // Inject a CAN frame from an external transmitter onto the shared bus.
            canInject: (id, dlc, data) => { can_inject(id & 0x7FF, dlc & 0xF, new Uint8Array(data)); },
            timInjectCapture: (name, ch) => { tim_inject_capture(name, ch & 0x3); },
            // HRTIM external event (1..10) on timer 0=A..5=F — captures
            // CNT into units with EXEVnCPT set (no EEFx pin layer).
            hrtimInjectEvent: (timer, ev) => {
                try { return typeof hrtim_inject_event === 'function' ? !!hrtim_inject_event(timer & 7, ev & 15) : false; }
                catch { return false; }
            },
            sendUart: (bytes) => {
                const arr = typeof bytes === 'string' ? [...bytes].map((c) => c.charCodeAt(0)) : [...bytes];
                for (const b of arr) { try { uart_rx_byte(uart_addr, b & 0xFF); } catch {} }
            },
            // Explicit-port variant for the console's serial-input target
            // dropdown: same path, but the caller picks the USART base
            // (the default stays the firmware's own uart_addr).
            sendUartTo: (addr, bytes) => {
                const a = addr >>> 0;
                const arr = typeof bytes === 'string' ? [...bytes].map((c) => c.charCodeAt(0)) : [...bytes];
                for (const b of arr) { try { uart_rx_byte(a, b & 0xFF); } catch {} }
            },
            sendUartByte(b) { try { uart_rx_byte(uart_addr, b & 0xFF); } catch {} },
            rxQueue,
            pin, watchPin, i2cRegfile, setAdcChannel, clearAdcChannel,
            takeSpeakerSamples,
            traceStart: () => { try { cpu.trace_start(); } catch {} },
            traceStop: () => { try { cpu.trace_stop(); } catch {} },
            takeTrace: () => { try { return cpu.take_trace(); } catch { return []; } },
            oled: oled ? { fb: oled.fb, frame: () => oled.frame } : null,
            tft: tft ? { fb: tft.fb, w: tft.w, h: tft.h, frame: () => tft.frame } : null,
            st756x: st756x ? { fb: st756x.fb, w: st756x.w, h: st756x.h, frame: () => st756x.frame, bytes: () => st756x.bytes } : null,
            buzzer: buzzer ? { get freq() { return buzzer.freq; }, get duty() { return buzzer.duty; }, get change() { return buzzer.change; } } : null,
            rtc: rtc ? { get time() { return rtc.time; }, get temp() { return rtc.temp; }, get change() { return rtc.change; } } : null,
            camera: {
                feed(w, h, pixels) {
                    dcmi_feed_frame(w, h, pixels instanceof Uint8Array ? pixels : Uint8Array.from(pixels));
                },
                stop() { cameraRunning = false; dcmi_clear(); },
                start() { cameraRunning = true; },
                get frames() { return cameraFrames; },
            },
            pushFsmcData(bank, values) { fsmc_push_data(bank, Uint32Array.from(values)); },
            takeFsmcEvents(bank) { return fsmc_take_events(bank); },
            dmaPendingCount() { return dma_get_pending_count(); },
            dmaSetCompleted(streamIdx, success) { dma_set_completed(streamIdx, !!success); },
            stop() { /* steps are bounded round-trips; nothing to interrupt */ },
            loadImage(opts = {}) {
                const flash = opts.flash || new Uint8Array(0);
                if (flash.length) cpu.load_firmware(flash, vector_table);
                for (const seg of opts.extraMem || []) cpu.load_firmware(seg.data, seg.addr);
                const sp = wread32(vector_table);
                const pc = wread32(vector_table + 4);
                fullReset(sp, pc | 1);
                pokeVtor(); // fullReset reinits the model (VTOR back to reset)
                nrstAsserted = false;
            },
            close: () => { try { cpu.free(); } catch {} },
            reset: () => { fullReset(sp0, pc0 | 1); },
            // Host reset/boot control (real-device Reset button semantics).
            resetCpu: () => { fullReset(sp0, pc0 | 1); },
            setNrst, isNrstAsserted,
            bootPreset: (image) => {
                const flash = (image && image.flash) || new Uint8Array(0);
                if (flash.length) cpu.load_firmware(flash, vector_table);
                for (const seg of (image && image.extraMem) || []) cpu.load_firmware(seg.data, seg.addr);
                const sp = wread32(vector_table);
                const pc = wread32(vector_table + 4);
                fullReset(sp, pc | 1);
                pokeVtor(); // fullReset reinits the model (VTOR back to reset)
                nrstAsserted = false;
            },
            faultInfo: () => {
                const fpc = cpu.fault_pc() >>> 0;
                if (fpc === 0xFFFFFFFF) return null;
                return { pc: fpc, op1: cpu.fault_op1(), op2: cpu.fault_op2(), len: cpu.fault_len() };
            },
            // Debug fabric passthroughs (host SWD DP + halt/step/
            // breakpoints/watchpoints — see debug_fabric.rs). Guarded:
            // older wasm bundles without the exports degrade to the
            // old honest-shim answers (never halted, empty trips).
            debugHalt: () => { try { if (typeof cpu.debug_halt === 'function') cpu.debug_halt(); } catch {} },
            debugRun: () => { try { if (typeof cpu.debug_run === 'function') cpu.debug_run(); } catch {} },
            debugStep: () => { try { return typeof cpu.debug_step === 'function' ? cpu.debug_step() : 0; } catch { return 0; } },
            debugHalted: () => { try { return typeof cpu.debug_halted === 'function' ? !!cpu.debug_halted() : false; } catch { return false; } },
            debugArmed: () => { try { return typeof cpu.debug_armed === 'function' ? !!cpu.debug_armed() : false; } catch { return false; } },
            debugSetBreakpoint: (addr) => { try { return typeof cpu.debug_set_breakpoint === 'function' ? cpu.debug_set_breakpoint(addr >>> 0) : -1; } catch { return -1; } },
            debugClearBreakpoint: (slot) => { try { return typeof cpu.debug_clear_breakpoint === 'function' ? !!cpu.debug_clear_breakpoint(slot >>> 0) : false; } catch { return false; } },
            debugSetWatchpoint: (kind, addr, len) => { try { return typeof cpu.debug_set_watchpoint === 'function' ? cpu.debug_set_watchpoint(kind >>> 0, addr >>> 0, len >>> 0) : -1; } catch { return -1; } },
            debugClearWatchpoint: (slot) => { try { return typeof cpu.debug_clear_watchpoint === 'function' ? !!cpu.debug_clear_watchpoint(slot >>> 0) : false; } catch { return false; } },
            debugTakeTrips: () => { try { return typeof cpu.debug_take_trips === 'function' ? Array.from(cpu.debug_take_trips(), (v) => v >>> 0) : []; } catch { return []; } },
            swdDpRead: (addr) => { try { return typeof cpu.swd_dp_read === 'function' ? cpu.swd_dp_read(addr >>> 0) >>> 0 : 0; } catch { return 0; } },
            swdDpWrite: (addr, v) => { try { if (typeof cpu.swd_dp_write === 'function') cpu.swd_dp_write(addr >>> 0, v >>> 0); } catch {} },
            swdSelect: () => { try { return typeof cpu.swd_select === 'function' ? cpu.swd_select() >>> 0 : 0; } catch { return 0; } },
            swdApRead: (bank, reg) => { try { return typeof cpu.swd_ap_read === 'function' ? cpu.swd_ap_read(bank >>> 0, reg >>> 0) >>> 0 : 0; } catch { return 0; } },
            swdApWrite: (bank, reg, v) => { try { if (typeof cpu.swd_ap_write === 'function') cpu.swd_ap_write(bank >>> 0, reg >>> 0, v >>> 0); } catch {} },
            swdRegWrite: (idx, v) => { try { return typeof cpu.swd_reg_write === 'function' ? !!cpu.swd_reg_write(idx >>> 0, v >>> 0) : false; } catch { return false; } },
        };
    }
}
