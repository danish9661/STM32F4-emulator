// In-browser driver for the STM32F407 single-page console.
// Preset + custom (.bin/.hex/.elf/.map) firmware loading, Run/Stop/Reset,
// an optional WebSocket gateway (real network stack) with a netsim fallback,
// live UART terminal, GPIO/peripheral register readout, and packet viewer.
import * as bindings from './vendor/stm32_periph_wasm.js?v=327';
import { createEmulator } from './emulator.js?v=79';
import { createNetSim } from './netsim.js';
import { createUsbHost } from './usbhost.js?v=2';
import { boardsOf, boardForSelection, BOARDS, boardLed } from './boards.js?v=23';
import { FIRMWARES } from './firmware.js?v=55';
import { parseIntelHex, parseElf, parseMap } from './loaders.js';
import { createRemoteEmulator } from './remote-emu.js';

const $ = (id) => document.getElementById(id);
const uartEl = $('uart'), statusEl = $('statusText'), dotEl = $('dot');
const framesEl = $('frames');

const decodeB64 = (b64) => Uint8Array.from(atob(b64), c => c.charCodeAt(0));
const HEX_TABLE = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, '0'));
const hex = (arr, n = 32) => {
    let s = '';
    const len = Math.min(arr.length, n);
    for (let i = 0; i < len; i++) s += HEX_TABLE[arr[i]] + ' ';
    if (arr.length > n) s += '…';
    return s.trim();
};
const hex32 = (v) => '0x' + (v >>> 0).toString(16).padStart(8, '0');

let session = 0;
let emu = null, netsim = null, usbhost = null, running = false, featHooks = null;
let uartBuf = '', totalInst = 0, t0 = performance.now(), lastInst = 0, lastT = t0;
let stepsDone = 0;
// Board LED state for the LED status readout (boards.js BOARD_LED +
// aliases): sampled in refreshStats, rendered into #ledInfo.
let ledCacheKey = '';
// Network counters for the up/down speed readout + pcap capture. TX bytes
// accumulate in every onTx path (gateway + netsim + loopback-blind TX);
// RX bytes accumulate for every frame delivered to the guest (gateway,
// netsim reply, or loopback). Both feed the wall-clock rate in
// refreshStats and the emulated-time rate (bytes per virtual instruction).
let netTxBytes = 0, netRxBytes = 0, netTxFrames = 0, netRxFrames = 0;
let netLastWall = 0, netLastTx = 0, netLastRx = 0, netUpBps = 0, netDownBps = 0;
// PCAP capture: every TX frame the guest emits + every RX frame delivered
// to the guest, with { dir, us, len, data }. Timestamps are wall-clock
// microseconds (Wireshark-compatible); the emulated instruction count is
// kept alongside for the emulated-time speed readout.
let pcapFrames = [], pcapCap = 0;
const PCAP_MAX_FRAMES = 20000;
let dcmiFed = { big2: false, big3: false };
let image = null;          // { flash, ram, extraMem, entry, symbols, name, uartAddr }

// H745 dual-core preset: the CM4 bank2 image rides the bundle as its own
// entry (h745_cm4) and boots as CPU2 via core2Firmware/core2Kind:'m4f'
// (firmware/h745_cm7 + h745_cm4; marker "H745 HANDSHAKE OK").
const core2For = (name) => (name === 'h745_dual_test' && FIRMWARES.h745_cm4)
    ? { bytes: decodeB64(FIRMWARES.h745_cm4.bytes), base: 0x08100000 } : null;

// Firmwares on UART4 (0x40004C00) instead of USART1 (0x40011000).
const UART4_FIRMWARES = new Set(['echo_test', 'blink_serial', 'blink_serial_disco_f429zi', 'echo_test_black_f407ve', 'echo_test_black_f407ze', 'echo_test_disco_f407vg', 'echo_test_disco_f429zi', 'timer_test_black_f407ve', 'timer_test_black_f407ze', 'timer_test_disco_f407vg', 'timer_test_disco_f429zi', 'arduino_generic_f405rg', 'arduino_generic_f765ii']);
// Arduino Nucleo/Discovery-F407 builds Serial on USART2 (0x40004400).
// (Output capture is global — this only selects the RX-inject target for
// the Send box.)
const UART2_FIRMWARES = new Set(['arduino_nucleo_f401re', 'arduino_nucleo_f411re', 'arduino_disco_f407vg', 'arduino_nucleo_f446re', 'arduino_nucleo_l432kc', 'arduino_nucleo_f072rb', 'arduino_nucleo_f030r8', 'arduino_cantact_f042f6']);
// Nucleo-144 builds Serial on USART3 (0x40004800).
const UART3_FIRMWARES = new Set(['arduino_nucleo_f767zi', 'arduino_nucleo_f413zh']);
// WB0 Arduino builds Serial on the plain "USART" block @0x41004000
// (USART1, SERIAL_UART_INSTANCE 1 in the WB0 variants).
const UARTWB0_FIRMWARES = new Set(['arduino_nucleo_wb09ke', 'arduino_generic_wb05kz']);
const uartAddrFor = (name) => UARTWB0_FIRMWARES.has(name) ? 0x41004000 : UART4_FIRMWARES.has(name) ? 0x40004C00 : UART3_FIRMWARES.has(name) ? 0x40004800 : UART2_FIRMWARES.has(name) ? 0x40004400 : 0x40011000;

// Per-firmware ETH RX descriptor/buffer SRAM addresses (driver injects frames
// directly into guest memory). Defaults match eth_http (emulator.js E).
const ETH_RX_MAP = {
    eth_irq_test: { rxDesc: 0x20000050, rxBuf: 0x2000005c },
    eth_irq_test_f429: { rxDesc: 0x20000050, rxBuf: 0x2000005c },
    eth_irq_test_f417: { rxDesc: 0x20000050, rxBuf: 0x2000005c },
    eth_adv: { rxDesc: 0x20000c40, rxBuf: 0x2000060c },
    eth_adv_f429: { rxDesc: 0x20000c40, rxBuf: 0x2000060c },
    eth_adv_f417: { rxDesc: 0x20000c40, rxBuf: 0x2000060c },
};

// Interrupt-driven firmware: the emulator pumps guest IRQ handlers (USART RXNE
// etc.). OFF for ETH firmware — the driver signals completion via SRAM
// irq_flag and the guest ETH_IRQHandler would double-process DMASR/rx_desc.
const IRQ_FIRMWARES = new Set(['rx_interrupt_test', 'rx_interrupt_test_f401', 'rx_interrupt_test_f411', 'rx_interrupt_test_f429', 'rx_crypto_test', 'comprehensive_test', 'comprehensive_test_f429', 'dma2d_test', 'dma2d_test_f429', 'eth_irq_test', 'edge_test', 'periph_test', 'fpu_irq_test', 'mpu_test', 'exti_test', 'freertos_test',
    'arduino_bp_f401cc', 'arduino_bp_f411ce', 'arduino_nucleo_f401re', 'arduino_nucleo_f411re',
    'arduino_disco_f407vg', 'arduino_disco_f429zi', 'arduino_black_f407ve', 'arduino_black_f407ze', 'arduino_nucleo_f446re', 'arduino_bp_f412ce', 'arduino_generic_f417ig', 'exti_test_f401', 'exti_test_f411', 'exti_test_f429', 'rx_crypto_test_f401', 'rx_crypto_test_f411', 'rx_crypto_test_f429', 'freertos_test_f401', 'freertos_test_f411', 'freertos_test_f429', 'arduino_test_black_f407ve', 'arduino_test_black_f407ze', 'arduino_test_bp_f401cc', 'arduino_test_bp_f411ce', 'arduino_test_disco_f407vg', 'arduino_test_disco_f429zi', 'arduino_test_nucleo_f401re', 'arduino_test_nucleo_f411re', 'blink_serial_disco_f429zi', 'crypto_test_black_f407ve', 'crypto_test_black_f407ze', 'crypto_test_disco_f407vg', 'crypto_test_disco_f429zi', 'echo_test_black_f407ve', 'echo_test_black_f407ze', 'echo_test_disco_f407vg', 'echo_test_disco_f429zi', 'edge_test_black_f407ve', 'edge_test_black_f407ze', 'edge_test_bp_f401cc', 'edge_test_bp_f411ce', 'edge_test_disco_f407vg', 'edge_test_disco_f429zi', 'edge_test_nucleo_f401re', 'edge_test_nucleo_f411re', 'hal_test_black_f407ve', 'hal_test_black_f407ze', 'hal_test_bp_f401cc', 'hal_test_bp_f411ce', 'hal_test_disco_f407vg', 'hal_test_disco_f429zi', 'hal_test_nucleo_f401re', 'hal_test_nucleo_f411re', 'periph_test_black_f407ve', 'periph_test_black_f407ze', 'periph_test_bp_f401cc', 'periph_test_bp_f411ce', 'periph_test_disco_f407vg', 'periph_test_disco_f429zi', 'periph_test_nucleo_f401re', 'periph_test_nucleo_f411re', 'timer_test_black_f407ve', 'timer_test_black_f407ze', 'timer_test_disco_f407vg', 'timer_test_disco_f429zi', 'mpu_test_f401', 'mpu_test_f411', 'mpu_test_f429', 'fpu_irq_test_f401', 'fpu_irq_test_f411', 'fpu_irq_test_f429', 'exti_test_f446', 'exti_test_f412', 'exti_test_f417', 'rx_crypto_test_f446', 'rx_crypto_test_f412', 'rx_crypto_test_f417', 'rx_interrupt_test_f446', 'rx_interrupt_test_f412', 'rx_interrupt_test_f417', 'fpu_irq_test_f446', 'fpu_irq_test_f412', 'fpu_irq_test_f417', 'mpu_test_f446', 'mpu_test_f412', 'mpu_test_f417', 'freertos_test_f446', 'freertos_test_f412', 'freertos_test_f417', 'rx_interrupt_test_f469', 'rx_interrupt_test_f405', 'rx_interrupt_test_f413', 'comprehensive_test_f469', 'comprehensive_test_f405', 'comprehensive_test_f413', 'dma2d_test_f469', 'exti_test_f469', 'exti_test_f405', 'exti_test_f413', 'rx_crypto_test_f469', 'rx_crypto_test_f405', 'rx_crypto_test_f413', 'freertos_test_f469', 'freertos_test_f405', 'freertos_test_f413', 'mpu_test_f469', 'mpu_test_f405', 'mpu_test_f413', 'fpu_irq_test_f469', 'fpu_irq_test_f405', 'fpu_irq_test_f413', 'arduino_nucleo_f767zi', 'arduino_nucleo_f413zh', 'arduino_nucleo_l432kc', 'arduino_nucleo_g431kb', 'arduino_generic_f405rg', 'arduino_generic_f765ii', 'arduino_nucleo_f072rb', 'arduino_nucleo_g071rb', 'arduino_nucleo_f030r8', 'arduino_cantact_f042f6', 'arduino_nucleo_wb09ke', 'arduino_generic_wb05kz']);

// Interrupt-driven ETH firmware: the guest ETH_IRQHandler (run by the pump)
// reads DMASR and scans rx_desc itself, so the driver must not write the
// SRAM irq_flag/rx_frame_idx globals (irq_eth mode in emulator.js).
const IRQ_ETH_FIRMWARES = new Set(['eth_irq_test', 'eth_dhcp', 'eth_test', 'eth_irq_test_f429', 'eth_dhcp_f429', 'eth_test_f429', 'eth_feat_test', 'eth_feat_test_f429', 'lwip_demo', 'lwip_demo_f429', 'eth_pins_test', 'eth_pins_test_f429', 'eth_adv', 'eth_adv_f429', 'eth_irq_test_f417', 'eth_dhcp_f417', 'eth_test_f417', 'eth_feat_test_f417', 'lwip_demo_f417', 'eth_pins_test_f417', 'eth_adv_f417', 'eth_irq_test_f469', 'eth_irq_test_f405', 'eth_dhcp_f469', 'eth_dhcp_f405', 'eth_test_f469', 'eth_test_f405', 'eth_feat_test_f469', 'eth_feat_test_f405', 'lwip_demo_f469', 'lwip_demo_f405', 'eth_pins_test_f469', 'eth_pins_test_f405', 'eth_adv_f469', 'eth_adv_f405', 'eth_dhcp_f769', 'eth_test_f769', 'eth_dhcp_f756', 'eth_test_f756', 'eth_dhcp_f405vg', 'eth_test_f405vg', 'eth_dhcp_f415og', 'eth_test_f415og']);

// FreeRTOS firmware: SVC/PendSV/SysTick delivery (inline in the Rust core).
const FREERTOS_FIRMWARES = new Set(['freertos_test', 'freertos_test_f401', 'freertos_test_f411', 'freertos_test_f429', 'freertos_test_f446', 'freertos_test_f412', 'freertos_test_f417', 'freertos_test_f469', 'freertos_test_f405', 'freertos_test_f413']);

// Firmwares that exercise the WFI/STOP low-power path: the emulator halts the
// core on WFI and advances the virtual RTC until an alarm/interrupt wakes it.
const LOWPOWER_FIRMWARES = new Set(['deep_sleep_demo', 'standby_demo']);

// Virtual hardware attached to the emulator per firmware: the JS device
// layer parses the peripheral traffic and renders it (OLED fb, TFT fb,
// buzzer freq, speaker samples). Matches emulator.js ext_devices.
// RTC register-file seed: BCD time 0x00-0x06 (10:45:30 dow3 15/07/26),
// temp MSB/LSB 0x11/0x12 = 27.50 C. The guest overwrites the time regs.
const RTC_INIT = (() => {
    const b = new Uint8Array(20);
    b.set([0x30, 0x45, 0x10, 0x03, 0x15, 0x07, 0x26]);
    b[0x11] = 0x1B; b[0x12] = 0x80;
    return b;
})();
// FSMC RDDID sink (ILI9341 ID 0x9341), shared by fsmc_test + family builds.
const fsmcRddidSink = (events, pushData) => {
    for (let i = 0; i + 1 < events.length; i += 2) {
        const hdr = events[i] >>> 0;
        if (hdr & 0x80000000) {
            if ((events[i + 1] & 0xFF) === 0x04) pushData([0x9341]);
        }
    }
};
const DEVICE_FIRMWARES = {
    oled_test: { oled: { i2c: 'I2C1', addr: 0x3C } },
    tft_test: { tft: { spi: 'SPI2', cs: 'PB12', dc: 'PB11' } },
    buzzer_test: { buzzer: { tim: 'TIM2' } },
    audio_play_test: { speaker: true },
    rtc_test: { rtc: { i2c: 'I2C1', addr: 0x68, init: RTC_INIT } },
    qspi_test: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    // new_periph_test exercises DCMI polled capture (DR increments + FNE),
    // which needs a sensor frame — same idea as the audio_test WAV seed.
    // Ramp pixels so consecutive DR reads differ.
    new_periph_test: { camera: { width: 64, height: 48, pixels: Uint8Array.from({ length: 64 * 48 }, (_, i) => i & 0xFF) }, sdio: { blocks: 4 } },
    deep_periph_test: { camera: { width: 64, height: 48, pixels: Uint8Array.from({ length: 64 * 48 }, (_, i) => i & 0xFF) }, sdio: { blocks: 4 } },
    // periph_test talks to an I2C EEPROM at 0x50 (write/readback + blank
    // check at addr 0). Blank image; the model handles the R/W protocol.
    periph_test: { i2c_eeprom: [{ peripheral: 'I2C1', address: 0x50, data: new Uint8Array(256).fill(0xFF) }] },
    edge_test: { i2c_eeprom: [{ peripheral: 'I2C1', address: 0x50, data: new Uint8Array(256).fill(0xFF) }], spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4016, size: 0x200000, cs: null, data: new Uint8Array(0x200000).fill(0xFF) }] },
    // spi_tft_test talks to an SPI NOR flash on SPI3 (software CS PB12).
    // Without it JEDEC/status reads return 0xFF and the checks FAIL.
    // Blank 2 MB image, same shape as site/test_spi_flash.mjs.
    spi_tft_test: { spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4015, size: 0x200000, cs: 'PB12', data: new Uint8Array(0x200000).fill(0xFF) }] },
    // spi_flash_test is the standalone version of the same check (own JEDEC
    // id 0xEF4015, same wiring). Blank 2 MB image.
    spi_flash_test: { spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4015, size: 0x200000, cs: 'PB12', data: new Uint8Array(0x200000).fill(0xFF) }] },
    // fsmc_test drives an ILI9341-style display on FSMC BANK1 and reads back
    // RDDID (0x04): answer the ILI9341 ID like site/test_fsmc.mjs does. The
    // BANK4 probe is answered by the model itself (inert-0, no device).
    fsmc_test: { fsmcDevices: [{ bank: 0, handler: fsmcRddidSink }] },
    fsmc_test_f429: { fsmcDevices: [{ bank: 0, handler: fsmcRddidSink }] },
    oled_test_f401: { oled: { i2c: 'I2C1', addr: 0x3C } },
    oled_test_f411: { oled: { i2c: 'I2C1', addr: 0x3C } },
    oled_test_f429: { oled: { i2c: 'I2C1', addr: 0x3C } },
    tft_test_f401: { tft: { spi: 'SPI2', cs: 'PB12', dc: 'PB11' } },
    tft_test_f411: { tft: { spi: 'SPI2', cs: 'PB12', dc: 'PB11' } },
    tft_test_f429: { tft: { spi: 'SPI2', cs: 'PB12', dc: 'PB11' } },
    buzzer_test_f401: { buzzer: { tim: 'TIM2' } },
    buzzer_test_f411: { buzzer: { tim: 'TIM2' } },
    buzzer_test_f429: { buzzer: { tim: 'TIM2' } },
    audio_play_test_f401: { speaker: true },
    audio_play_test_f411: { speaker: true },
    audio_play_test_f429: { speaker: true },
    rtc_test_f401: { rtc: { i2c: 'I2C1', addr: 0x68, init: RTC_INIT } },
    rtc_test_f411: { rtc: { i2c: 'I2C1', addr: 0x68, init: RTC_INIT } },
    rtc_test_f429: { rtc: { i2c: 'I2C1', addr: 0x68, init: RTC_INIT } },
    spi_flash_test_f401: { spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4015, size: 0x200000, cs: 'PB12', data: new Uint8Array(0x200000).fill(0xFF) }] },
    spi_flash_test_f411: { spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4015, size: 0x200000, cs: 'PB12', data: new Uint8Array(0x200000).fill(0xFF) }] },
    spi_flash_test_f429: { spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4015, size: 0x200000, cs: 'PB12', data: new Uint8Array(0x200000).fill(0xFF) }] },
    spi_tft_test_f401: { spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4015, size: 0x200000, cs: 'PB12', data: new Uint8Array(0x200000).fill(0xFF) }] },
    spi_tft_test_f411: { spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4015, size: 0x200000, cs: 'PB12', data: new Uint8Array(0x200000).fill(0xFF) }] },
    spi_tft_test_f429: { spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4015, size: 0x200000, cs: 'PB12', data: new Uint8Array(0x200000).fill(0xFF) }] },
    qspi_test_f429: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    gap10_sdio: { sdio: { blocks: 4 } },
    gap10_sdio_f401: { sdio: { blocks: 4 } },
    gap10_sdio_f411: { sdio: { blocks: 4 } },
    gap10_sdio_f429: { sdio: { blocks: 4 } },
    gap10_sdio_f446: { sdio: { blocks: 4 } },
    gap10_sdio_f412: { sdio: { blocks: 4 } },
    gap10_sdio_f417: { sdio: { blocks: 4 } },
    gap10_sdio_f469: { sdio: { blocks: 4 } },
    gap10_sdio_f413: { sdio: { blocks: 4 } },
    gap10_sdio_f405: { sdio: { blocks: 4 } },
    // comprehensive_test's SDIO section polls CMDREND on CMD0: slot-empty
    // (unbound) correctly never answers, so bind a card for the preset.
    comprehensive_test: { sdio: { blocks: 4 } },
    comprehensive_test_f401: { sdio: { blocks: 4 } },
    comprehensive_test_f411: { sdio: { blocks: 4 } },
    comprehensive_test_f429: { sdio: { blocks: 4 } },
    gap10_qspi: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    gap10_qspi_f401: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    gap10_qspi_f411: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    gap10_qspi_f429: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    gap10_qspi_f446: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    gap10_qspi_f412: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    gap10_qspi_f417: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    gap10_qspi_f469: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    gap10_qspi_f413: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    gap10_qspi_f405: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    // Arduino-family builds: same devices as the base preset, per board.
    // The page boots these through boardForSelection (own SVD/sizes), but
    // DEVICE_FIRMWARES is keyed by preset name — without an entry the
    // firmware runs with no virtual devices and stalls at its first
    // device wait (observed: edge/periph _bp_f401cc hang at "--- I2C ---",
    // rtc _f429 never reaches "RTC test done").
    // NOTE: Arduino .ino builds (edge_test/periph_test + ALL build-bp/nucleo/
    // disco/black variants) never set I2C PE (CR1 stays 0) yet their I2C
    // helpers only need SB/ADDR/TXE latching — the model answers those
    // without requiring PE (probe-verified: CR1=0 + devices reaches DONE;
    // without devices it stalls at --- I2C --- with SR1=0x400 TXE-idle).
    ...(() => {
        const D = {};
        const fam = (base, dev) => { for (const s of ['f401', 'f411', 'f429', 'f446', 'f412', 'f417']) D[`${base}_${s}`] = dev; };
        // Arduino .ino board builds (build-bp/nucleo/disco/black suffixes):
        // same devices as the base preset. Suffix list mirrors the bundle
        // keys in tools/make_firmware.mjs (bp_f401cc, bp_f411ce,
        // nucleo_f401re, nucleo_f411re, disco_f407vg, disco_f429zi,
        // black_f407ve, black_f407ze).
        const ino = (base, dev) => {
            D[base] = dev;
            for (const s of ['bp_f401cc', 'bp_f411ce', 'nucleo_f401re', 'nucleo_f411re', 'disco_f407vg', 'disco_f429zi', 'black_f407ve', 'black_f407ze']) D[`${base}_${s}`] = dev;
        };
        const eeprom = () => ({ i2c_eeprom: [{ peripheral: 'I2C1', address: 0x50, data: new Uint8Array(256).fill(0xFF) }] });
        const spiflash = () => ({ spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4015, size: 0x200000, cs: 'PB12', data: new Uint8Array(0x200000).fill(0xFF) }] });
        fam('rtc_test', { rtc: { i2c: 'I2C1', addr: 0x68, init: RTC_INIT } });
        fam('oled_test', { oled: { i2c: 'I2C1', addr: 0x3C } });
        fam('tft_test', { tft: { spi: 'SPI2', cs: 'PB12', dc: 'PB11' } });
        fam('buzzer_test', { buzzer: { tim: 'TIM2' } });
        fam('audio_play_test', { speaker: true });
        fam('spi_flash_test', spiflash());
        fam('spi_tft_test', spiflash());
        fam('periph_test', eeprom());
        ino('edge_test', { i2c_eeprom: [{ peripheral: 'I2C1', address: 0x50, data: new Uint8Array(256).fill(0xFF) }], spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4016, size: 0x200000, cs: null, data: new Uint8Array(0x200000).fill(0xFF) }] });
        ino('periph_test', eeprom());
        fam('qspi_test', { qspi: [{ peripheral: 'QUADSPI', size: 256 }] });
        fam('fsmc_test', { fsmcDevices: [{ bank: 0, handler: fsmcRddidSink }] });
        fam('edge_test', { i2c_eeprom: [{ peripheral: 'I2C1', address: 0x50, data: new Uint8Array(256).fill(0xFF) }], spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4016, size: 0x200000, cs: null, data: new Uint8Array(0x200000).fill(0xFF) }] });
        const cam = { camera: { width: 64, height: 48, pixels: Uint8Array.from({ length: 64 * 48 }, (_, i) => i & 0xFF) }, sdio: { blocks: 4 } };
        fam('new_periph_test', cam);
        fam('deep_periph_test', cam);
        return D;
    })(),
};

// audio_test needs the same 64-sample PCM16 WAV the node harness
// (site/test_audio.mjs) loads via audio_load_wav — without it the I2S DMA
// reads fall back to generated audio and the firmware's checksum FAILs.
function makeAudioTestWav() {
    const N = 64, dataLen = N * 2;
    const w = new Uint8Array(44 + dataLen);
    const dv = new DataView(w.buffer);
    const wstr = (o, s) => { for (let i = 0; i < s.length; i++) w[o + i] = s.charCodeAt(i); };
    wstr(0, 'RIFF'); dv.setUint32(4, 36 + dataLen, true); wstr(8, 'WAVE');
    wstr(12, 'fmt '); dv.setUint32(16, 16, true);
    dv.setUint16(20, 1, true); dv.setUint16(22, 1, true);
    dv.setUint32(24, 44100, true); dv.setUint32(28, 44100 * 2, true);
    dv.setUint16(32, 2, true); dv.setUint16(34, 16, true);
    wstr(36, 'data'); dv.setUint32(40, dataLen, true);
    for (let i = 0; i < N; i++) dv.setInt16(44 + i * 2, (i * 300 + 7) & 0xFFFF, true);
    return w;
}

// ── status + UART ──────────────────────────────────────────────────────────

// ── scripted DCMI feeds (dcmi_test, local mode) ────────────────────────────
const DCMI_BIG = Uint8Array.from({ length: 32 }, (_, i) => i + 1);
function driveDcmi() {
    if (uartBuf.includes('PHASE2') && !dcmiFed.big2) {
        dcmiFed.big2 = true;
        bindings.dcmi_feed_frame(8, 4, DCMI_BIG);
    }
    if (uartBuf.includes('DCMI ovr OK') && !dcmiFed.big3) {
        dcmiFed.big3 = true;
        bindings.dcmi_feed_frame(8, 4, DCMI_BIG);
    }
}
const setStatus = (text, cls) => {
    statusEl.textContent = text;
    dotEl.className = 'dot ' + cls;
};

let httpRounds = 0;
// Rope append (uartBuf += chunk): a V8 cons-string, O(1) amortized. The
// previous chunks-array + join-per-append copied the whole retained
// 200k chars (and shifted the chunk array) on EVERY chunk — measured
// 249ms per 400KB streamed at 100B chunks, 5.3s at 10B chunks, vs
// ~1-4ms / 43ms for the rope (.pw-scratch/uart_bench_d.mjs, sub-agent D).
// Trimming to the last 200k now happens in paintUart (once per paint);
// between paints the buffer can exceed the cap, bounded by the 4x hard
// trim below. Every reader sees the identical current text.
const appendUart = (chunk, paint = true) => {
    if (!chunk) return;
    // Incremental HTTP-round count (was: full-buffer regex every stats
    // refresh — a 200k scan per frame on UART-heavy firmware).
    const m = chunk.match(/=== HTTP \d+b ===/g);
    if (m) httpRounds += m.length;
    uartBuf += chunk;
    if (uartBuf.length > 800000) uartBuf = uartBuf.slice(-200000);
    uartDirty = true;
    // DOM paint is throttled by the caller (per-frame full rewrites of a
    // 200k string + autoscroll layout are the page's biggest UI cost);
    // the buffer above stays current so markers never lag semantically.
    if (!paint) return;
    paintUart();
};

// Flush the buffered UART text to the terminal DOM (orig. inline in
// appendUart; split out so the frame loop can throttle paints).
const paintUart = () => {
    if (!uartDirty) return;
    uartDirty = false;
    if (uartBuf.length > 200000) uartBuf = uartBuf.slice(-200000);
    lastUartPaint = performance.now();
    const wasAtBottom = uartEl.scrollTop + uartEl.clientHeight >= uartEl.scrollHeight - 8;
    uartEl.textContent = uartBuf;
    if (wasAtBottom && $('chkAuto').checked) uartEl.scrollTop = uartEl.scrollHeight;
};

// Adaptive UI cadence (Step-1 page-speed work): full-rate UI for ~2 s after
// any user interaction, throttled (every 4th frame + 500 ms UART ceiling)
// while running unattended. Emulation steps are NEVER throttled — only DOM
// paints and panel refreshes.
let uiTick = 0, lastInteract = 0, lastUartPaint = 0, uartDirty = false;
const uiBump = () => { lastInteract = performance.now(); };
addEventListener('pointerdown', uiBump, { passive: true });
addEventListener('keydown', uiBump);
addEventListener('wheel', uiBump, { passive: true });
const uiFullRate = () => performance.now() - lastInteract < 2000;

// ── network capture + counters (pcap download, up/down speed) ─────────────
// One funnel for every frame crossing the virtual wire, in both directions:
// TX = guest emits (all onTx paths), RX = delivered to the guest (gateway,
// netsim reply, loopback via netsim). Counters feed the speed readout;
// pcapFrames feeds the downloadable capture.
const netNowUs = () => Math.floor(performance.now() * 1000);
const netRecordTx = (pkt) => {
    const n = pkt ? pkt.length : 0;
    netTxBytes += n; netTxFrames++;
    if (pcapCap > 0 && pcapFrames.length < PCAP_MAX_FRAMES) {
        pcapFrames.push({ dir: 'tx', us: netNowUs(), inst: totalInst, data: pkt.slice() });
    }
};
const netRecordRx = (frame) => {
    const n = frame ? frame.length : 0;
    netRxBytes += n; netRxFrames++;
    if (pcapCap > 0 && pcapFrames.length < PCAP_MAX_FRAMES) {
        pcapFrames.push({ dir: 'rx', us: netNowUs(), inst: totalInst, data: frame.slice() });
    }
};
// Speed readout: wall-clock B/s (EWMA over the refreshStats interval)
// plus emulated-time B/s (bytes per virtual instruction × board clock).
// Both directions, both bases — the user asked for both.
const refreshNetSpeed = (board) => {
    const now = performance.now();
    const dt = (now - (netLastWall || now)) / 1000;
    if (dt > 0.25) {
        const up = (netTxBytes - netLastTx) / dt, down = (netRxBytes - netLastRx) / dt;
        // EWMA so the number doesn't jump per frame; init on first sample.
        netUpBps = netUpBps ? netUpBps * 0.6 + up * 0.4 : up;
        netDownBps = netDownBps ? netDownBps * 0.6 + down * 0.4 : down;
        netLastWall = now; netLastTx = netTxBytes; netLastRx = netRxBytes;
    }
    const mhz = (board && board.maxClockMHz) || 168;
    const emuUp = totalInst > 0 ? (netTxBytes / totalInst) * mhz * 1e6 : 0;
    const emuDown = totalInst > 0 ? (netRxBytes / totalInst) * mhz * 1e6 : 0;
    return { up: netUpBps, down: netDownBps, emuUp, emuDown };
};
const fmtBps = (v) => {
    if (!(v >= 0)) return '—';
    if (v < 1000) return v.toFixed(0) + ' B/s';
    if (v < 1e6) return (v / 1000).toFixed(1) + ' kB/s';
    return (v / 1e6).toFixed(2) + ' MB/s';
};
// PCAP download (Wireshark-compatible): global header (magic a1b2c3d4,
// version 2.4, Ethernet linktype 1) + per-frame headers (ts_sec/usec,
// incl_len/orig_len) + raw frame bytes. Records every TX frame the guest
// emitted and every RX frame delivered to it, in capture order, with
// wall-clock microsecond timestamps. Open in Wireshark/tcpdump directly.
const pcapGlobalHeader = () => {
    const h = new Uint8Array(24);
    const dv = new DataView(h.buffer);
    dv.setUint32(0, 0xa1b2c3d4, true); // magic (LE: bytes d4 c3 b2 a1)
    dv.setUint16(4, 2, true); dv.setUint16(6, 4, true);
    dv.setInt32(8, 0, true); dv.setUint32(12, 0, true);
    dv.setUint32(16, 65535, true); dv.setUint32(20, 1, true); // Ethernet
    return h;
};
const pcapBytes = () => {
    const parts = [pcapGlobalHeader()];
    let total = 24;
    for (const f of pcapFrames) {
        const h = new Uint8Array(16);
        const dv = new DataView(h.buffer);
        dv.setUint32(0, Math.floor(f.us / 1e6), true);
        dv.setUint32(4, f.us % 1e6, true);
        dv.setUint32(8, f.data.length, true);
        dv.setUint32(12, f.data.length, true);
        parts.push(h, f.data);
        total += 16 + f.data.length;
    }
    const out = new Uint8Array(total);
    let off = 0;
    for (const p of parts) { out.set(p, off); off += p.length; }
    return out;
};
const pcapDownload = () => {
    if (!pcapFrames.length) { setStatus('pcap: no frames captured yet', 'err'); return; }
    const blob = new Blob([pcapBytes()], { type: 'application/vnd.tcpdump.pcap' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob);
    a.download = 'net-' + (image ? image.name : 'capture') + '.pcap';
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 5000);
    setStatus(`pcap: ${pcapFrames.length} frames downloaded`, 'run');
};
// Packet viewer is DOM-churn bound (createElement+prepend+trim per frame
// stalls the main-thread event loop — measured 12 ms worker-message dispatch
// latency on eth vs 1.6 ms on blinky from this churn alone). Buffer the
// metadata; renderFrames() paints one batched list on UI cadence.
const frameBuf = [];
const addFrame = (dir, pkt) => {
    frameBuf.unshift({ dir, len: pkt.length, meta: describeFrame(dir, pkt), head: hex(pkt, 32) });
    if (frameBuf.length > 40) frameBuf.pop();
};
const renderFrames = () => {
    let html = '';
    for (const f of frameBuf) {
        html += `<div class="frame ${f.dir}"><span class="tag">${f.dir === 'tx' ? 'TX' : 'RX'}</span> ${f.len}B ${f.meta}<pre style="margin:2px 0 0;font-size:11px;color:var(--dim);white-space:pre-wrap;word-break:break-all;">${f.head}</pre></div>`;
    }
    framesEl.innerHTML = html;
};

const describeFrame = (dir, pkt) => {
    if (pkt.length < 42) return '';
    const et = (pkt[12] << 8) | pkt[13];
    if (et === 0x0806) return 'ARP';
    if (et !== 0x0800) return '';
    const proto = pkt[23];
    if (proto === 17) {
        const dp = (pkt[36] << 8) | pkt[37];
        if (dp === 67) return 'DHCP';
        if (dp === 68) return 'DHCP → server';
        return 'UDP';
    }
    if (proto === 6) {
        const sp = (pkt[34] << 8) | pkt[35], dp = (pkt[36] << 8) | pkt[37];
        const fl = pkt[47];
        const flS = ((fl & 0x2 ? 'S' : '') + (fl & 0x10 ? 'A' : '') + (fl & 0x08 ? 'P' : '') + (fl & 0x01 ? 'F' : '')).padEnd(3, '·');
        const seq = ((pkt[38] << 24) | (pkt[39] << 16) | (pkt[40] << 8) | pkt[41]) >>> 0;
        const ack = ((pkt[42] << 24) | (pkt[43] << 16) | (pkt[44] << 8) | pkt[45]) >>> 0;
        return `TCP :${sp}→:${dp} fl=0x${fl.toString(16)} ${flS} seq=${seq} ack=${ack}`;
    }
    return `IP proto ${proto}`;
};

// ── gateway (real network stack, optional) ─────────────────────────────────
const gw = { ws: null, connected: false, tx: 0, rx: 0 };
const setGwStatus = (connected, text) => {
    gw.connected = connected;
    $('gwDot').className = 'dot ' + (connected ? 'run' : 'stop');
    $('gwStatus').textContent = text;
    $('btnGw').textContent = connected ? 'Disconnect' : 'Connect';
};

const gwLabel = () => `${gw.connected ? 'connected — ' + gw.tx + ' TX / ' + gw.rx + ' RX frames to the real stack' : 'offline — using the scripted network (netsim)'}`;
const refreshGwLabel = () => { if (gw.connected) $('gwStatus').textContent = gwLabel(); };

const connectGateway = () => {
    const url = $('gwUrl').value.trim() || 'ws://127.0.0.1:5070/api/network-gateway';
    if (!/^wss?:\/\//.test(url)) return setGwStatus(false, 'bad URL — expected ws:// or wss://');
    if (gw.ws) {
        try { gw.ws.close(); } catch (e) {}
        gw.ws = null;
        setGwStatus(false, gwLabel());
        return;
    }
    let ws;
    try { ws = new WebSocket(url); } catch (e) { return setGwStatus(false, 'connect failed: ' + e.message); }
    ws.binaryType = 'arraybuffer';
    ws.onopen = () => {
        gw.ws = ws;
        setGwStatus(true, gwLabel());
        appendUart(`── gateway connected (${url}) ──\r\n`);
    };
    ws.onmessage = (ev) => {
        if (typeof ev.data === 'string') return; // control message (e.g. RESET)
        const buf = new Uint8Array(ev.data);
        gw.rx++;
        refreshGwLabel();
        addFrame('rx', buf);
        netRecordRx(buf);
        if (emu) emu.injectFrame(buf);
    };
    ws.onclose = () => {
        if (gw.ws !== ws) return;
        gw.ws = null;
        setGwStatus(false, gwLabel());
    };
    ws.onerror = () => setGwStatus(false, gwLabel().replace('connected', 'connection error'));
};

// ── firmware loading ───────────────────────────────────────────────────────
const loadFirmwareBytes = (bytes, name) => {
    image = { flash: new Uint8Array(bytes), ram: null, extraMem: [], entry: null, symbols: null, name, uartAddr: uartAddrFor(name) };
    boot();
};

const loadHex = (text, name) => {
    const img = parseIntelHex(text);
    if (!img.flash) throw new Error('no flash data found in HEX file');
    image = { flash: img.flash, ram: img.ram, extraMem: [], entry: img.entry, symbols: null, name, uartAddr: uartAddrFor(name) };
    boot();
};

const loadElf = (bytes, name) => {
    const img = parseElf(bytes);
    if (!img.flash) throw new Error('ELF has no FLASH loadable segment');
    image = { flash: img.flash, ram: img.ram, extraMem: img.extraMem, entry: img.entry, symbols: img.symbols, name, uartAddr: uartAddrFor(name) };
    renderSymbols(img.symbols);
    boot();
};

$('btnBoot').addEventListener('click', async () => {
    const fw = $('fwSelect').value;
    image = { flash: decodeB64(FIRMWARES[fw].bytes), ram: null, extraMem: [], entry: null, symbols: null, name: fw, uartAddr: uartAddrFor(fw) };
    renderSymbols(null);
    // In bridge mode with an existing connection, hot-swap firmware
    // via LOAD_IMAGE instead of tearing down the WebSocket.
    if (bridgeUrl && emu && emu.connectionState === 'connected') {
        running = false;
        setBusy(false);
        $('btnRun').textContent = 'Run';
        setStatus('loading firmware…', 'stop');
        uartEl.textContent = uartBuf = ''; httpRounds = 0;
        framesEl.textContent = ''; frameBuf.length = 0;
        totalInst = 0; stepsDone = 0;
        t0 = lastT = performance.now(); lastInst = 0;
        $('stFw').textContent = image.name;
        try {
            await emu.loadImage(image.flash);
            appendUart(`── loaded ${image.name} (bridge) ──\r\n`);
            running = true;
            setBusy(true);
            $('btnRun').textContent = 'Stop';
            setStatus('running', 'run');
            loop(session);
        } catch (e) {
            setStatus('bridge error: ' + e.message, 'err');
        }
    } else {
        boot();
    }
});

$('fwFile').addEventListener('change', async (e) => {
    const file = e.target.files[0];
    if (!file) return;
    const ext = file.name.slice(file.name.lastIndexOf('.')).toLowerCase();
    try {
        if (ext === '.bin') {
            loadFirmwareBytes(new Uint8Array(await file.arrayBuffer()), file.name);
        } else if (ext === '.hex') {
            loadHex(await file.text(), file.name);
        } else if (ext === '.elf') {
            loadElf(new Uint8Array(await file.arrayBuffer()), file.name);
        } else if (ext === '.map') {
            const symbols = parseMap(await file.text());
            if (!symbols.length) throw new Error('no symbols found in map file');
            if (image) image.symbols = symbols;
            renderSymbols(symbols);
            appendUart(`── loaded ${symbols.length} symbols from ${file.name} ──\r\n`);
        } else {
            throw new Error('unsupported file type: ' + ext);
        }
    } catch (err) {
        setStatus('load error: ' + err.message, 'err');
    }
    e.target.value = '';
});

// ── boot / run / stop / reset ──────────────────────────────────────────────
const raf = () => new Promise((r) => requestAnimationFrame(r));

const setBusy = (busy) => {
    for (const id of ['btnRun', 'btnReset']) $(id).disabled = !busy;
};

// Remote bridge mode: when ?bridge=ws://… is set, the emulator runs in Node
// and the browser is a thin UI over WebSocket.  bridgeUrl is null in local
// mode (the default).
const params = new URLSearchParams(location.search);
// Emulation pace vs real time: DEFAULT 1x realtime (user choice
// 2026-12-10). ?pace=1 realtime, 2 = 2x, ...; ?pace=max (or 0) =
// unpaced as-fast-as-possible. The multiplier keys off the BOARD's
// silicon clock (maxClockMHz), so 1x is true realtime on every
// variant (F401 84M, F411 100M, F407 168M, F429 180M). Worker-side
// gate in emu-worker.js burst(); the legacy loop mirrors it below.
let paceMult = (() => {
    const raw = params.get('pace');
    if (raw === 'max') return 0;
    if (raw === null || raw === '') return 1;
    const v = Number(raw);
    if (Number.isFinite(v) && v === 0) return 0;
    return (Number.isFinite(v) && v > 0) ? Math.min(v, 16) : 1;
})();
let paceClockHz = 168e6;
let legacyPaceT0 = 0, legacyPaceI0 = 0, legacyPaceInst = 0;
const bridgeUrl = params.get('bridge');

// ── worker thread driver (Step-2 page-speed work) ──────────────────────────
// Local mode boots the emulator inside site/emu-worker.js unless ?noworker=1
// (escape hatch: keeps the legacy main-thread loop for harnesses/debug).
// The page keeps DOM/canvas/gateway socket/file parsing; the worker owns
// stepping, netsim, usbhost, seeds and per-burst state. Renderers are
// UNCHANGED: `emu` becomes the WorkerEmu adapter below, serving the same
// sync API from burst-cached state.
const useWorker = !bridgeUrl && !params.has('noworker');
let emuWorker = null, workerActive = false, workerBooted = false, inflight = 0;
let burstResolve = null, measureSeq = 0;
const measureWaiters = new Map();
// Burst-cached state (rebuilt on every worker burst):
let wCache = new Map();       // addr -> u32 (gpio banks, probes, ltdc info)
let wRegs = null;             // {PC,SP,XPSR,R0..R12}
let wFault = null;
let wOledFb = new Uint8Array(0), wOledFrame = -1;
let wTftFb = new Uint8Array(0), wTftFrame = '', wTftW = 0, wTftH = 0;
let wLtdcInfo = null, wLtdcPx = null, wLtdcFrame = -1;
let wBuzzer = null, wRtc = null, wPps = null, wPpsLevel = null, wDma = 0;
let wSpkQueue = [];
const workerPost = (msg, transfer) => { if (emuWorker) emuWorker.postMessage(msg, transfer || []); };
// Probe addresses the worker must read per burst: watch + trace + periph
// panel united (worker returns them in state.watch; the page splits them).
const pushProbes = () => {
    if (!workerActive) return;
    const addrs = [];
    try { for (const w of WATCH) addrs.push(w.addr >>> 0); } catch {}
    try { for (const t of TRACES) addrs.push(t.addr >>> 0); } catch {}
    try { for (const [, a] of PERIPH_REGS) addrs.push(a >>> 0); } catch {}
    workerPost({ t: 'watch', addrs });
};
const onWorkerMessage = (e) => {
    const m = e.data;
    if (!m || !m.t) return;
    if (m.t === 'booted') {
        workerBooted = true;
        if (m.uart) appendUart(m.uart, true);
        if (burstResolve) { const r = burstResolve; burstResolve = null; r(m); }
    } else if (m.t === 'burst') {
        if (inflight > 0) inflight--;
        // Paint deferred: the loop's 500 ms UART ceiling (and uiDue paints)
        // flush the buffer; painting the full ≤200k text on EVERY burst
        // forced a synchronous layout per burst and starved the worker's
        // tick pipeline on UART-heavy guests (eth_http pace1: worker idle
        // 70% of wall, rAF ~9fps → ~19% idle, rAF ~47fps post-fix at the
        // same bytes; pace1 live 26→119 MIPS diag window). §306.
        if (m.uart) appendUart(m.uart, false);
        for (const pkt of (m.tx || [])) {
            const buf = pkt instanceof Uint8Array ? pkt : new Uint8Array(pkt);
            addFrame('tx', buf);
            netRecordTx(buf);
            if (gw.connected && gw.ws) {
                gw.tx++;
                refreshGwLabel();
                try { gw.ws.send(buf); } catch {}
            }
        }
        if (m.state) {
            const st = m.state;
            totalInst = st.inst >>> 0;
            if (typeof st.steps === 'number') stepsDone += st.steps;
            wRegs = st.regs ? { PC: st.pc >>> 0, SP: st.sp >>> 0, XPSR: st.xpsr >>> 0,
                R0: st.regs[0], R1: st.regs[1], R2: st.regs[2], R3: st.regs[3], R4: st.regs[4],
                R5: st.regs[5], R6: st.regs[6], R7: st.regs[7], R8: st.regs[8], R9: st.regs[9],
                R10: st.regs[10], R11: st.regs[11], R12: st.regs[12] } : wRegs;
            wFault = m.fault || null;
            wCache = new Map();
            if (st.gpio) {
                for (let b = 0; b < st.gpio.length && b < 5; b++) {
                    const base = 0x40020000 + b * 0x400;
                    wCache.set(base, st.gpio[b][0] >>> 0);
                    wCache.set(base + 0x14, st.gpio[b][1] >>> 0);
                    wCache.set(base + 0x10, st.gpio[b][2] >>> 0);
                }
            }
            if (st.watch) for (const k of Object.keys(st.watch)) wCache.set(Number(k) >>> 0, st.watch[k] >>> 0);
            if (st.ltdcInfo) {
                const offs = [0x18, 0x84, 0x94, 0xAC, 0xB0, 0xB4, 0x88, 0x8C];
                for (let i = 0; i < 8; i++) wCache.set(0x40016800 + offs[i], st.ltdcInfo[i] >>> 0);
                wLtdcInfo = st.ltdcInfo; wLtdcFrame = st.ltdcFrame;
                if (st.ltdcPx) wLtdcPx = st.ltdcPx;
            }
            if (st.oledFb) { wOledFb = st.oledFb; wOledFrame = st.oledFrame; }
            else if (typeof st.oledFrame === 'number') wOledFrame = st.oledFrame;
            if (st.tftFb) { wTftFb = st.tftFb; wTftFrame = st.tftFrame; wTftW = st.tftW; wTftH = st.tftH; }
            else if (typeof st.tftFrame === 'number') { wTftFrame = st.tftFrame; wTftW = st.tftW; wTftH = st.tftH; }
            wBuzzer = st.buzzer || null; wRtc = st.rtc || null;
            if (typeof st.pps === 'number') { wPps = st.pps; wPpsLevel = st.ppsLevel; }
            if (typeof st.dma === 'number') wDma = st.dma;
            // Cap the page-side audio FIFO (mirrors the emulator-side ring
            // cap): while the tab is hidden rAF renders stop but the worker
            // keeps posting bursts, and each burst parks another chunk here.
            if (st.spk && st.spk.length) { wSpkQueue.push(st.spk); if (wSpkQueue.length > 64) wSpkQueue.shift(); }
        }
        if (burstResolve) { const r = burstResolve; burstResolve = null; r(m); }
    } else if (m.t === 'status') {
        setStatus(m.text, m.cls);
    } else if (m.t === 'measureResult') {
        const w = measureWaiters.get(m.id);
        if (w) { measureWaiters.delete(m.id); w(m); }
    }
};
// Same sync/async surface the page renderers use against the local
// emulator; reads come from burst caches (a miss throws — every caller
// already falls back to '—').
const workerAdapter = {
    read32: (a) => {
        a >>>= 0;
        if (wCache.has(a)) return wCache.get(a);
        throw new Error('worker: uncached read32');
    },
    write32: (a, v) => workerPost({ t: 'poke', addr: a >>> 0, value: v >>> 0 }),
    getRegisters: () => wRegs || { PC: 0, SP: 0, XPSR: 0, R0: 0, R1: 0, R2: 0, R3: 0, R4: 0, R5: 0, R6: 0, R7: 0, R8: 0, R9: 0, R10: 0, R11: 0, R12: 0 },
    drainUart: () => '',
    step: () => { throw new Error('worker mode: stepping is loop-driven'); },
    injectFrame: (buf) => workerPost({ t: 'gwrx', frame: buf }),
    sendUart: (bytes) => workerPost({ t: 'uartRx', bytes }),
    sendUartTo: (addr, bytes) => workerPost({ t: 'uartRxTo', addr: addr >>> 0, bytes }),
    canInject: (id, dlc, data) => workerPost({ t: 'can', id, dlc, data }),
    takeSpeakerSamples: () => (wSpkQueue.length ? wSpkQueue.shift() : new Float32Array(0)),
    oled: null, // assigned at bootWorker (null = no device, like legacy emu)
    tft: null, // assigned at bootWorker
    buzzer: null, // assigned at bootWorker
    rtc: null, // assigned at bootWorker
    uc: { mem_read: (addrBig, len) => {
        // LTDC scanout window only (the one mem_read render path).
        // addrBig arrives as BigInt (renderLtdc passes BigInt(...)): `>>>`
        // on a BigInt throws TypeError, which silently disabled LTDC paint
        // in worker mode (renderLtdc catches and repaints forever).
        const addr = typeof addrBig === 'bigint' ? Number(BigInt.asUintN(32, addrBig)) : (addrBig >>> 0), n = Number(len);
        if (wLtdcInfo && wLtdcPx) {
            const cfbar = wLtdcInfo[3] >>> 0;
            const pitch = (wLtdcInfo[4] >>> 16) || 0;
            const lineBytes = (wLtdcInfo[4] & 0xFFFF) || 0;
            if (pitch && lineBytes && addr >= cfbar) {
                const row = Math.floor((addr - cfbar) / pitch);
                const off = (addr - cfbar) % pitch;
                if (off + n <= lineBytes) return wLtdcPx.slice(row * lineBytes + off, row * lineBytes + off + n);
            }
        }
        throw new Error('worker: uncached mem_read');
    } },
    faultInfo: () => wFault,
    reset: () => workerPost({ t: 'reset', mode: 0 }),
    resetCpu: () => workerPost({ t: 'reset', mode: 0 }),
    setNrst: (asserted) => { workerPost({ t: 'nrst', asserted: !!asserted }); return !!asserted; },
    close: () => { try { if (emuWorker) emuWorker.terminate(); } catch {} emuWorker = null; workerActive = false; },
    stop: () => workerPost({ t: 'stop', paused: true }),
};
// Async MIPS probe helper (worker-aware cdp_mips path).
window.__emuMeasure = (steps, size) => new Promise((resolve) => {
    if (!workerActive) { resolve(null); return; }
    const id = ++measureSeq;
    measureWaiters.set(id, resolve);
    workerPost({ t: 'measure', id, steps, size });
});

// Worker-thread boot: resolve board/SVD like the legacy path, then hand
// everything to emu-worker.js (firmware + image buffers transferred,
// zero-copy). Resolves true when the worker reports booted.
const bootWorker = async (id) => {
    const { key: boardKey, board } = boardForSelection(image.name, boardSelectEl ? boardSelectEl.value : 'all');
    setStatus('booting (worker)…', 'stop');
    let svdXml = '';
    try {
        svdXml = await fetch('vendor/' + board.svd + '?v=327').then((r) => r.text());
    } catch (e) { setStatus('boot: SVD fetch failed', 'err'); return false; }
    if (id !== session) return false;
    try { if (emuWorker) emuWorker.terminate(); } catch {}
    emuWorker = null; workerActive = false; workerBooted = false; inflight = 0;
    if (burstResolve) { try { burstResolve(null); } catch {} burstResolve = null; }
    wCache = new Map(); wRegs = null; wFault = null;
    wOledFb = new Uint8Array(0); wOledFrame = -1;
    wTftFb = new Uint8Array(0); wTftFrame = ''; wTftW = 0; wTftH = 0;
    wLtdcInfo = null; wLtdcPx = null; wLtdcFrame = -1;
    wBuzzer = null; wRtc = null; wPps = null; wPpsLevel = null; wDma = 0;
    wSpkQueue = [];
    const dev = Object.assign({}, DEVICE_FIRMWARES[image.name] || {});
    if (dev.fsmcDevices) { delete dev.fsmcDevices; dev.fsmc = true; }
    // Adapter device slots mirror the legacy emu handle: null when the
    // firmware has no such device (renderers early-return on null).
    workerAdapter.oled = dev.oled ? { get fb() { return wOledFb; }, frame: () => wOledFrame } : null;
    workerAdapter.tft = dev.tft ? { get fb() { return wTftFb; }, get w() { return wTftW; }, get h() { return wTftH; }, frame: () => (typeof wTftFrame === 'number' ? wTftFrame : -1) } : null;
    workerAdapter.buzzer = dev.buzzer ? { get freq() { return wBuzzer ? wBuzzer.f : 0; }, get duty() { return wBuzzer ? wBuzzer.duty : 0; }, get change() { return wBuzzer ? wBuzzer.ch : 0; } } : null;
    workerAdapter.rtc = (dev.rtc || dev.regfile) ? { get time() { return wRtc ? wRtc.t : null; }, get temp() { return wRtc ? wRtc.temp : 0; }, get change() { return wRtc ? wRtc.ch : 0; } } : null;
    const transfers = [];
    const fwBuf = image.flash;
    transfers.push(fwBuf.buffer);
    const core2 = core2For(image.name);
    if (core2) transfers.push(core2.bytes.buffer);
    const extraMem = (image.extraMem || []).map((s) => {
        transfers.push(s.data.buffer);
        return { addr: s.addr, data: s.data };
    });
    const cfg = {
        fw: fwBuf, svdXml, svdFile: board.svd,
        flash_size: board.flash_size, ram_size: board.ram_size,
        flashBase: board.flash_base || null,
        extraMem, extraRam: board.extra_ram || [], fpDp: !!board.fp_dp, strictCm3: !!board.strict_cm3, strictCm0: !!board.strict_cm0, v8m: !!board.v8m, tz: !!board.tz, tzen: board.tzen,
        uartAddr: image.uartAddr, name: image.name, core2,
        enable_irqs: IRQ_FIRMWARES.has(image.name),
        irq_eth: IRQ_ETH_FIRMWARES.has(image.name),
        freertos: FREERTOS_FIRMWARES.has(image.name),
        lowpower: LOWPOWER_FIRMWARES.has(image.name),
        // Translated blocks are ON by default (shared-memory emission on
        // the web build; ~+30% live on eth_http). ?notb=1 pins the plain
        // interpreter, ?tbmirror=1 the mirror path (A/B/diagnostics).
        // arduino_nucleo_l432kc pins TB off: its SystemClock_Config
        // tick-poll (PWR VOSF settle) hangs when the poll loop runs
        // translated (frozen tick/settle inside one direct run) —
        // interpreter boot is proven (Node harness + ?notb=1 browser).
        tb: !params.has('notb') && image.name !== 'arduino_nucleo_l432kc',
        caches: params.has('caches'),
        tb_direct: !params.has('notb') ? !params.has('tbmirror') : null,
        // ?flat=1 runs the whole-program flat translator (A/B gate).
        flat: params.has('flat'),
        // Pace multiplier vs wall clock (0 = unpaced) at this board's
        // silicon clock (see paceMult above).
        pace: paceMult, clockHz: (board.maxClockMHz || 168) * 1e6,
        // ?gate=N overrides the TB run-length gate (default 5000) for A/B.
        tbMinRun: params.has('gate') ? Number(params.get('gate')) : undefined,
        eth: ETH_RX_MAP[image.name],
        ext_devices: dev,
        gateway: !!(gw.connected && gw.ws),
        useNetsim: !(gw.connected && gw.ws),
        audioWav: image.name.startsWith('audio_test') ? makeAudioTestWav() : null,
        dcmiPhase1: image.name.startsWith('dcmi_test'),
        dcmiPhases: image.name.startsWith('dcmi_test'),
        dcmiBig: DCMI_BIG,
        camPrefeed: (image.name === 'new_periph_test' || image.name === 'deep_periph_test')
            ? DEVICE_FIRMWARES[image.name].camera : null,
        usbhost: image.name.startsWith('usb_cdc_test') || image.name.startsWith('usb_cdc_live')
            || image.name.startsWith('usb_hid_test') || image.name.startsWith('usb_msc_test'),
        usbKind: image.name.startsWith('usb_hid_test') ? 'hid'
            : image.name.startsWith('usb_msc_test') ? 'msc' : 'cdc',
        featHooks: !!(!bridgeUrl && bindings && typeof bindings.eth_arm_collision === 'function'
            && (image.name.startsWith('eth_feat_test') || image.name.startsWith('eth_pins_test'))),
        fineSteps: image.name.startsWith('eth_feat_test') || image.name.startsWith('eth_adv') || image.name.startsWith('eth_pins_test'),
        probes: [],
    };
    try { for (const w of WATCH) cfg.probes.push(w.addr >>> 0); } catch {}
    try { for (const t of TRACES) cfg.probes.push(t.addr >>> 0); } catch {}
    try { for (const [, a] of PERIPH_REGS) cfg.probes.push(a >>> 0); } catch {}
    emuWorker = new Worker('emu-worker.js?v=95', { type: 'module' });
    emuWorker.onmessage = onWorkerMessage;
    emu = workerAdapter;
    netsim = null; usbhost = null; featHooks = null;
    gw.tx = 0; gw.rx = 0;
    if (gw.connected) setGwStatus(true, gwLabel());
    const bootedP = new Promise((resolve) => { burstResolve = resolve; });
    emuWorker.postMessage({ t: 'boot', cfg }, transfers);
    await bootedP;
    if (id !== session) { try { emuWorker.terminate(); } catch {} emuWorker = null; emu = null; return false; }
    workerActive = true;
    window.__emu = emu;          // debug handle (CDP smoke tests)
    appendUart(`── booted ${image.name} ${gw.connected ? '(gateway)' : '(netsim)'} ──\r\n`, true);
    syncRxPort();
    setStatus('running', 'run');
    $('btnRun').textContent = 'Stop';
    running = true;
    loop(id);
    return true;
};

const boot = async () => {
    const id = ++session;
    running = false;
    setBusy(false);
    $('btnRun').textContent = 'Run';
    setStatus('booting…', 'stop');
    if (emu) { try { emu.close(); } catch (e) {} emu = null; }
    oledCacheKey = ''; tftCacheKey = ''; buzzerCacheKey = ''; rtcCacheKey = ''; ppsCacheKey = ''; ltdcCacheKey = ''; TRACES.length = 0; { const cv = traceCanvas(); if (cv) cv._dma = []; } renderTraces();
    if (audioCtx) { try { audioCtx.close(); } catch (e) {} audioCtx = null; audioQueued = 0; audioDropped = 0; if (window.__audioCtx) delete window.__audioCtx; }
    gpioDrivenHigh.clear();

    const fw = image.flash;
    uartEl.textContent = uartBuf = ''; httpRounds = 0;
    framesEl.textContent = ''; frameBuf.length = 0;
    totalInst = 0; stepsDone = 0;
    t0 = lastT = performance.now(); lastInst = 0;
    // Fresh network session per boot: counters restart, capture restarts
    // iff recording (pcapCap>0 keeps capturing across boots like a tap).
    netTxBytes = 0; netRxBytes = 0; netTxFrames = 0; netRxFrames = 0;
    netLastWall = 0; netLastTx = 0; netLastRx = 0; netUpBps = 0; netDownBps = 0;
    if (pcapCap > 0) pcapFrames = [];
    ledCacheKey = '';
    $('stFw').textContent = image.name;

    if (bridgeUrl) {
        // ── remote mode: Node runs the emulator, browser is a thin client ──
        netsim = null;
        usbhost = null;
        gw.tx = 0; gw.rx = 0;
        try {
            emu = await createRemoteEmulator(bridgeUrl, {
                onTx: (pkt) => {
                    addFrame('tx', pkt);
                    netRecordTx(pkt);
                    if (gw.connected && gw.ws) {
                        gw.tx++;
                        refreshGwLabel();
                        try { gw.ws.send(pkt); } catch (e) {}
                    } else if (netsim) {
                        for (const reply of netsim.onTx(pkt)) {
                            addFrame('rx', reply);
                            netRecordRx(reply);
                            emu.injectFrame(reply);
                        }
                    }
                },
                onStopped: () => {
                    running = false;
                    $('btnRun').textContent = 'Run';
                    setStatus('stopped', 'stop');
                },
                onDisconnect: () => {
                    setStatus('bridge disconnected — reconnecting…', 'err');
                },
                onReconnect: () => {
                    appendUart('── bridge reconnected ──\r\n');
                    setStatus('running', 'run');
                },
                onStateChanged: (s) => {
                    if (s === 'reconnecting') setStatus('bridge reconnecting…', 'stop');
                },
            });
            if (id !== session) { emu.close(); return; }
            // Send the firmware image to the Node bridge.
            await emu.loadImage(fw);
        } catch (e) {
            setStatus('bridge error: ' + e.message, 'err');
            return;
        }
    } else {
        // ── local mode: WASM runs in the browser (default) ──
        if (useWorker) { await bootWorker(id); return; }
        // Board variant per firmware preset (SVD + flash/RAM sizes), honoring
        // the board selector when the preset supports the selected board.
        // NOTE (VENDOR_V): vendor asset versions (?v=165) must be bumped together
        // after every wasm-pack rebuild, or browsers keep the stale model.
        const { key: boardKey, board } = boardForSelection(image.name, boardSelectEl ? boardSelectEl.value : 'all');
        const svdXml = await fetch('vendor/' + board.svd + '?v=327').then((r) => r.text());
        if (id !== session) return;

        netsim = gw.connected ? null : createNetSim();
        // Scripted USB host when the demo preset boots locally.
        usbhost = (!bridgeUrl && (image.name.startsWith('usb_cdc_test') || image.name.startsWith('usb_cdc_live') || image.name.startsWith('usb_hid_test') || image.name.startsWith('usb_msc_test')))
            ? createUsbHost(bindings, { kind: image.name.startsWith('usb_hid_test') ? 'hid' : image.name.startsWith('usb_msc_test') ? 'msc' : 'cdc' }) : null;
        // Harness arms for collision tests (local mode only): the guest
        // prints COLLIDE ARM and spins, the page arms the one-shot
        // collision + link hooks (same mechanism as the node matrix).
        // Covers eth_feat_test AND eth_pins_test (its COL phase needs the
        // same arm-before-TX timing; without it PINS COL FAILs while the
        // node harness passes).
        featHooks = (!bridgeUrl && bindings && typeof bindings.eth_arm_collision === 'function'
            && (image.name.startsWith('eth_feat_test') || image.name.startsWith('eth_pins_test'))
        )
            ? { collideDone: 0, linkDown: false, linkUp: false } : null;
        gw.tx = 0; gw.rx = 0;
        if (gw.connected) setGwStatus(true, gwLabel());
        const core2 = core2For(image.name);
        emu = await createEmulator({
            firmware: fw,
            bindings,
            svdXml,
            svdFile: board.svd,
            flash_size: board.flash_size,
            ram_size: board.ram_size,
            flash_base: board.flash_base || null,
            vector_table: board.flash_base || 0x08000000,
            wasmUrl: 'vendor/stm32_periph_wasm_bg.wasm?v=327',
            extra_mem: image.extraMem,
            extra_ram: board.extra_ram || [],
            fpDp: !!board.fp_dp, strictCm3: !!board.strict_cm3, strictCm0: !!board.strict_cm0, v8m: !!board.v8m, tz: !!board.tz,
            uart_addr: image.uartAddr,
            enable_irqs: IRQ_FIRMWARES.has(image.name),
            irq_eth: IRQ_ETH_FIRMWARES.has(image.name),
            freertos: FREERTOS_FIRMWARES.has(image.name),
            lowpower: LOWPOWER_FIRMWARES.has(image.name),
            // Translated blocks are ON by default (shared-memory emission on
            // the web build; ~+30% live on eth_http). ?notb=1 pins the plain
            // interpreter, ?tbmirror=1 the mirror path (A/B/diagnostics).
            // arduino_nucleo_l432kc pins TB off (see worker cfg above).
            tb: !params.has('notb') && image.name !== 'arduino_nucleo_l432kc',
        caches: params.has('caches'),
            tb_direct: !params.has('notb') ? !params.has('tbmirror') : null,
            flat: params.has('flat'),
            tbMinRun: params.has('gate') ? Number(params.get('gate')) : undefined,
            dualCore: !!core2, core2Firmware: core2, core2Kind: 'm4f',
            eth: ETH_RX_MAP[image.name],
            ext_devices: DEVICE_FIRMWARES[image.name],
            onTx: (pkt) => {
                addFrame('tx', pkt);
                netRecordTx(pkt);
                if (gw.connected && gw.ws) {
                    gw.tx++;
                    refreshGwLabel();
                    try { gw.ws.send(pkt); } catch (e) {}
                } else if (netsim) {
                    for (const reply of netsim.onTx(pkt)) {
                        addFrame('rx', reply);
                        netRecordRx(reply);
                        emu.injectFrame(reply);
                    }
                }
            },
        });
        if (id !== session) { emu.close(); return; }
        paceClockHz = (board.maxClockMHz || 168) * 1e6;
        legacyPaceT0 = performance.now(); legacyPaceI0 = 0; legacyPaceInst = 0;
        // Seed the model's audio source for audio_test (see makeAudioTestWav).
        if (image.name.startsWith('audio_test') && bindings.audio_load_wav) {
            try { bindings.audio_load_wav(makeAudioTestWav()); } catch (e) {}
        }
        // dcmi_test phase 1 needs its exact 2x2 frame ([11 22 33 44]) to
        // predate CAPTURE — feed it at boot like the audio WAV seed. Phases
        // 2-3 are fed by driveDcmi() in the run loop when their markers print.
        dcmiFed = { big2: false, big3: false };
        if (image.name.startsWith('dcmi_test') && bindings.dcmi_feed_frame) {
            try { bindings.dcmi_feed_frame(2, 2, new Uint8Array([0x11, 0x22, 0x33, 0x44])); } catch (e) {}
        }
        // Pre-feed one camera frame so DCMI capture has sensor data from the
        // very first step (the firmware reads DR immediately after setting
        // CAPTURE, before any per-step feed runs).
        if ((image.name === 'new_periph_test' || image.name === 'deep_periph_test') && emu.camera) {
            try {
                const cam = DEVICE_FIRMWARES[image.name].camera;
                emu.camera.feed(cam.width, cam.height, cam.pixels);
            } catch (e) {}
        }
    }

    const bootTags = bridgeUrl
        ? `(bridge ${bridgeUrl})`
        : (gw.connected ? '(gateway)' : '(netsim)');
    appendUart(`── booted ${image.name} ${bootTags} ──\r\n`);
    syncRxPort();
    window.__emu = emu;          // debug handle (CDP smoke tests)
    window.__bindings = bindings;
    running = true;
    setBusy(true);
    $('btnRun').textContent = 'Stop';
    setStatus('running', 'run');
    loop(id);
};

const loop = async (id) => {
    while (session === id) {
        if (!running) { await raf(); continue; }
        // Adaptive UI cadence: emulation always steps; DOM/panels paint at
        // full rate only shortly after user interaction, else every 4th
        // frame (see uiFullRate above).
        uiTick++;
        const uiDue = uiFullRate() || (uiTick % 4 === 0);
        let skipRaf = false;
        if (workerActive) {
            // Depth-2 pipeline: two bursts are always in flight, so worker
            // stepping overlaps page UI work (serial post-then-await left
            // worker and page idle in turns and the toll dominated
            // traffic-heavy frames). Replies arrive in tick order (single
            // worker thread, FIFO channel), so one waiter slot suffices.
            // The round trip + UI work is the TCI gap (doom-worker
            // pattern); bursts are never batched back-to-back.
            while (inflight < 2) { workerPost({ t: 'tick' }); inflight++; }
            const reply = await new Promise((resolve) => { burstResolve = resolve; });
            if (id !== session || !workerActive || !emu || !reply) { await raf(); continue; }
            skipRaf = true;
        } else {
        // Steps-per-frame (Step-1 page-speed work): the loop was capped at
        // rAF_rate x step_size (~6 MIPS at 60 Hz x 100k) — UI throttling
        // alone cannot move it. Burst several steps per frame and refresh
        // UI once: 6 x 100k ~= 13 ms emulate + ~2 ms UI, still inside a
        // 16.7 ms frame. Fine-step firmware keeps its 20k granularity
        // (burst count, not size, changed — bands unaffected).
        try {
            // eth_feat_test/eth_adv/eth_pins_test run at 20k-inst steps:
            // their wire-rate bands and race windows are calibrated for
            // fine steps (the node matrix uses 5k-20k); 100k steps would
            // overshoot every band (observed: eth_adv FRAG FAILs at 100k —
            // both fragments consumed before the reassembly loop polls —
            // while 20k passes 13/13; eth_pins_test COL needs the arm to
            // land inside the TX window; the node matrix runs all at 20k).
            const fineSteps = image && (image.name.startsWith('eth_feat_test') || image.name.startsWith('eth_adv') || image.name.startsWith('eth_pins_test'));
            // Bridge mode: each step() is a WS round trip — bursting would
            // stack latencies past the frame budget. Burst only locally.
            const burst = bridgeUrl ? 1 : 6;
            // Legacy pace gate (mirrors the worker burst gate): spend
            // at most the virtual-time allowance since the goal stamp.
            let paceCap = Infinity;
            const paceStartL = legacyPaceInst;
            if (paceMult > 0) {
                const fb = paceClockHz * paceMult / 60;
                let allowed = legacyPaceI0 + (performance.now() - legacyPaceT0) / 1000 * paceClockHz * paceMult - legacyPaceInst;
                if (allowed > fb * 8) { legacyPaceI0 -= allowed - fb * 8; allowed = fb * 8; } // mirror emu-worker.js PACE_BACKLOG_FRAMES=8 (§294/§297) + ardtail sign fix (drop excess, target := paceInst+cap)
                paceCap = Math.max(0, Math.floor(allowed));
            }
            let res = null;
            for (let s = 0; s < burst; s++) {
                if (legacyPaceInst - paceStartL >= paceCap) break;
                res = await emu.step(fineSteps ? 20000 : undefined);
                legacyPaceInst = res.instCount;
                if (res.stopped) break;
            }
            totalInst = res ? res.instCount : legacyPaceInst;
            stepsDone++;
        } catch (e) {
            setStatus('error: ' + e.message, 'err');
            running = false;
            $('btnRun').textContent = 'Run';
            return;
        }
        }
        appendUart(emu.drainUart(), uiDue);
        // UART paint ceiling: even off-cadence, never let the terminal lag
        // more than ~500 ms behind the buffer (test-marker + eyeball bound).
        if (uartDirty && performance.now() - lastUartPaint > 500) paintUart();        // Scripted USB host for the usb_cdc_test preset (local mode only —
        // USB has no gateway backend; this is the netsim equivalent).
        // NOTE: no .done gate — frame() also drains the live bulk-OUT tap
        // (serial-input box → EP1 OUT), which must stay live after the
        // scripted enum+echoes complete.
        try {
            if (!workerActive && usbhost) usbhost.frame(uartBuf);
        } catch (e) {}
        // Scripted DCMI camera for dcmi_test (local mode only): phase 1 was
        // fed at boot; feed the oversized frame when PHASE2 prints (the
        // firmware retries, so landing anywhere after the marker works) and
        // re-feed it for the phase-3 DMA capture after OVR is confirmed.
        try {
            if (!workerActive && !bridgeUrl && image && image.name.startsWith('dcmi_test') && bindings.dcmi_feed_frame) driveDcmi();
        } catch (e) {}
        // Harness arms for collision tests (local mode only; see boot).
        try {
            if (!workerActive && featHooks) {
                const arms = uartBuf.split('COLLIDE ARM').length - 1;
                while (featHooks.collideDone < arms) {
                    featHooks.collideDone++;
                    bindings.eth_arm_collision();
                }
                if (!featHooks.linkDown && uartBuf.includes('LINK DOWN ARM')) {
                    featHooks.linkDown = true;
                    bindings.eth_set_link(false);
                }
                if (!featHooks.linkUp && uartBuf.includes('LINK UP ARM')) {
                    featHooks.linkUp = true;
                    bindings.eth_set_link(true);
                }
            }
        } catch (e) {}
        if (uiDue) {
            // A throwing renderer must not kill the stepping loop (a
            // frozen loop looks exactly like a wedged emulator).
            try {
                await refreshStats();
                await renderLtdc();
                renderDevices();
                renderFrames();
            } catch (err) { setStatus('render: ' + (err && err.message || err), 'err'); }
        }
        if (!skipRaf) await raf();
    }
};

// Pace selector (?pace= also accepted): 0 = unpaced max, else the
// virtual-clock multiplier vs wall time at this board's silicon clock.
{
    const sel = $('paceSelect');
    if (sel) {
        const want = String(paceMult);
        if ([...sel.options].some((o) => o.value === want)) sel.value = want;
        sel.addEventListener('change', () => {
            paceMult = Number(sel.value) || 0;
            if (workerActive) workerPost({ t: 'setpace', pace: paceMult });
            legacyPaceT0 = performance.now(); legacyPaceI0 = legacyPaceInst;
        });
    }
}
$('btnRun').addEventListener('click', () => {
    if (!emu) return;
    if (running) {
        running = false;
        $('btnRun').textContent = 'Run';
        setStatus('stopped', 'stop');
        // Worker self-drives when ticks go stale — an explicit pause is
        // required or Stop won't stop (stale fallback keeps stepping).
        if (workerActive) workerPost({ t: 'stop', paused: true });
    } else {
        running = true;
        $('btnRun').textContent = 'Stop';
        setStatus('running', 'run');
        if (workerActive) workerPost({ t: 'stop', paused: false });
        loop(session);
    }
});
$('btnReset').addEventListener('click', async () => {
    if (gw.connected && gw.ws) {
        try { gw.ws.send('RESET'); } catch (e) {}
    }
    if (image) boot();
});
// Host reset/boot callable from automation (CDP drivers, tests) and the
// new Reset/Boot buttons below: resetEmu() = CPU back to vector table
// (peripherals kept, like a real NRST pulse); bootEmu() = full reboot.
// nrstEmu(asserted) holds/releases the NRST line (steps go clock-only
// while held). All degrade gracefully when no emulator is booted.
const resetEmu = async () => {
    if (!emu) { setStatus('reset: nothing booted', 'err'); return false; }
    try {
        const r = emu.resetCpu ? emu.resetCpu() : emu.reset();
        if (r instanceof Promise) await r;
        legacyPaceT0 = performance.now(); legacyPaceI0 = legacyPaceInst;
        // uartBuf is already the current text (rope append) — nothing to re-join.
        setStatus('reset — cpu back at vector table', 'run');
        return true;
    } catch (e) { setStatus('reset failed: ' + e.message, 'err'); return false; }
};
const bootEmu = async () => {
    if (!image) { setStatus('boot: no firmware loaded', 'err'); return false; }
    await boot();
    return true;
};
const nrstEmu = async (asserted) => {
    if (!emu) { setStatus('nrst: nothing booted', 'err'); return null; }
    try {
        if (typeof emu.setNrst !== 'function') { setStatus('nrst: not supported by this backend', 'err'); return null; }
        const r = emu.setNrst(asserted);
        const s = r instanceof Promise ? await r : r;
        setStatus(s ? 'nrst asserted — core held in reset' : 'nrst released', s ? 'stop' : 'run');
        return !!s;
    } catch (e) { setStatus('nrst failed: ' + e.message, 'err'); return null; }
};
window.__resetEmu = resetEmu;
window.__bootEmu = bootEmu;
window.__nrstEmu = nrstEmu;
window.__ledStatus = () => getLedStatus();
window.__netStats = () => {
    let board = null;
    try {
        const sel = boardSelectEl ? boardSelectEl.value : 'all';
        const compat = boardsOf(image.name);
        board = BOARDS[(sel && sel !== 'all' && compat.includes(sel)) ? sel : compat[0]];
    } catch {}
    return {
        txBytes: netTxBytes, rxBytes: netRxBytes, txFrames: netTxFrames, rxFrames: netRxFrames,
        ...refreshNetSpeed(board), pcapFrames: pcapFrames.length, pcapRecording: pcapCap > 0,
    };
};
window.__pcapStart = (cap) => { pcapFrames = []; pcapCap = cap || 0; return true; };
window.__pcapStop = () => { pcapCap = 0; return pcapFrames.length; };
window.__pcapBytes = () => pcapBytes();
const btnResetHold = $('btnResetHold'), btnBootEmu = $('btnBootEmu'), btnNrstRelease = $('btnNrstRelease');
if (btnResetHold) btnResetHold.addEventListener('click', () => resetEmu());
if (btnBootEmu) btnBootEmu.addEventListener('click', () => bootEmu());
if (btnNrstRelease) btnNrstRelease.addEventListener('click', () => nrstEmu(false));
const btnNrstHold = $('btnNrstHold');
if (btnNrstHold) btnNrstHold.addEventListener('click', () => nrstEmu(true));
const btnPcapStart = $('btnPcapStart'), btnPcapStop = $('btnPcapStop'), btnPcapDl = $('btnPcapDl');
if (btnPcapStart) btnPcapStart.addEventListener('click', () => {
    pcapFrames = []; pcapCap = 1;
    setStatus('pcap: recording…', 'run');
});
if (btnPcapStop) btnPcapStop.addEventListener('click', () => {
    pcapCap = 0;
    setStatus(`pcap: stopped — ${pcapFrames.length} frames buffered`, 'stop');
});
if (btnPcapDl) btnPcapDl.addEventListener('click', () => pcapDownload());
$('btnClear').addEventListener('click', () => { uartEl.textContent = uartBuf = ''; httpRounds = 0; });
$('btnGw').addEventListener('click', connectGateway);

const sendRx = (term) => {
    const input = $('rxInput');
    const text = input.value;
    const bytes = new Uint8Array(text.length + (term ? 1 : 0));
    for (let i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i) & 0xFF;
    if (term) bytes[text.length] = term;
    if (!bytes.length || !emu) return;
    // Serial-input target: explicit dropdown, or the firmware's own port
    // when set to auto. USB CDC goes to the scripted host's bulk OUT
    // (usb_cdc_test); anything else goes to the chosen USART base.
    const port = ($('rxPort') && $('rxPort').value) || 'auto';
    appendUart('> ' + text + (term === 0x0D ? '\r' : term === 0x0A ? '\n' : '') + '\r\n');
    if (port === 'usb') {
        if (usbhost && typeof usbhost.bulkOut === 'function') usbhost.bulkOut(bytes);
        else if (workerActive) workerPost({ t: 'usbOut', bytes });
        else appendUart('(no USB CDC firmware booted — bulk OUT dropped)\r\n');
    } else {
        const addr = port === 'auto' ? image.uartAddr : parseInt(port, 16) >>> 0;
        try {
            if (typeof emu.sendUartTo === 'function') emu.sendUartTo(addr, bytes);
            else emu.sendUart(bytes);
        } catch (e) { appendUart('(serial send failed: ' + e.message + ')\r\n'); }
    }
    input.value = '';
};
const syncRxPort = () => {
    // Keep the dropdown honest: auto shows the firmware's own port.
    const el = $('rxPort');
    if (!el) return;
    if (el.value !== 'auto') return;
    const names = { 0x40011000: 'USART1', 0x40011400: 'USART6', 0x40004400: 'USART2', 0x40004800: 'USART3', 0x40004C00: 'UART4', 0x40005000: 'UART5' };
    el.options[0].textContent = image && image.uartAddr
        ? `Port: auto (${names[image.uartAddr] || ('0x' + image.uartAddr.toString(16))})`
        : 'Port: auto (firmware)';
};
$('btnSend').addEventListener('click', () => sendRx(0x0D));
$('rxInput').addEventListener('keydown', (e) => {
    if (e.key !== 'Enter') return;
    e.preventDefault();
    sendRx(e.shiftKey ? 0x0A : 0x0D);
});

// ── CAN injection (host-injected frames via emu.canInject) ─────────────────
const setCanStatus = (msg, err) => {
    const el = $('canStatus');
    if (el) { el.textContent = msg; el.style.color = err ? 'var(--red)' : 'var(--dim)'; }
};
const injectCan = () => {
    if (!emu) { setCanStatus('boot a CAN firmware first', true); return; }
    const idStr = $('canId').value.trim().replace(/^0x/i, '');
    const id = parseInt(idStr, 16);
    if (!Number.isFinite(id) || id < 0 || id > 0x7FF) {
        setCanStatus('CAN ID must be an 11-bit hex value (0..7FF)', true); return;
    }
    const toks = $('canData').value.trim().split(/\s+/).filter(Boolean);
    if (toks.length > 8) { setCanStatus('at most 8 data bytes', true); return; }
    const data = new Uint8Array(toks.length);
    for (let i = 0; i < toks.length; i++) {
        const b = parseInt(toks[i], 16);
        if (!Number.isFinite(b) || b < 0 || b > 0xFF) {
            setCanStatus('data bytes must be hex 00..FF', true); return;
        }
        data[i] = b;
    }
    emu.canInject(id, toks.length, data);
    setCanStatus(`injected id=0x${id.toString(16)} dlc=${toks.length}`);
};
$('btnCanInject').addEventListener('click', injectCan);
$('btnCanDemo').addEventListener('click', () => {
    $('canId').value = '123';
    $('canData').value = '48 45 4C 4C 4F 21 21 21';
    injectCan();
});

// ── memory watch ────────────────────────────────────────────────────────────
const WATCH = [];
const watchListEl = $('watchList');
watchListEl.innerHTML = '<div class="empty">No watches yet — add an address above.</div>';

const parseHex = (s) => {
    const t = String(s).trim().replace(/^0x/i, '').replace(/[^0-9a-fA-F]/g, '');
    if (!t) return null;
    const v = parseInt(t, 16);
    return Number.isFinite(v) ? v >>> 0 : null;
};

const refreshWatch = async () => {
    if (!emu) return;
    for (const w of WATCH) {
        try {
            const v = await emu.read32(w.addr);
            w.valEl.textContent = hex32(v);
        } catch { w.valEl.textContent = '—'; }
    }
};

const addWatch = () => {
    const addr = parseHex($('watchAddr').value);
    if (addr === null) { setStatus('watch: invalid address', 'err'); return; }
    const label = $('watchLabel').value.trim() || ('0x' + addr.toString(16));
    const w = { addr, label, valEl: null };
    const row = document.createElement('div');
    row.className = 'row';
    const lbl = document.createElement('span');
    lbl.className = 'lbl';
    lbl.innerHTML = `<b>${label}</b> <span style="color:var(--dim)">(${hex32(addr)})</span>`;
    const val = document.createElement('span');
    val.className = 'val';
    val.textContent = '—';
    w.valEl = val;
    const poke = document.createElement('input');
    poke.type = 'text'; poke.placeholder = 'poke'; poke.spellcheck = false;
    const setBtn = document.createElement('button');
    setBtn.textContent = 'Set';
    setBtn.onclick = () => {
        const v = parseHex(poke.value);
        if (v === null) { setStatus('watch: invalid poke value', 'err'); return; }
        try { emu.write32(addr, v); } catch { setStatus('watch: write failed', 'err'); }
    };
    const rm = document.createElement('button');
    rm.className = 'rm'; rm.textContent = '×'; rm.title = 'remove';
    rm.onclick = () => {
        const i = WATCH.indexOf(w);
        if (i >= 0) WATCH.splice(i, 1);
        row.remove();
        if (!WATCH.length) watchListEl.innerHTML = '<div class="empty">No watches yet — add an address above.</div>';
    };
    row.append(lbl, val, poke, setBtn, rm);
    WATCH.push(w);
    pushProbes();
    if (watchListEl.querySelector('.empty')) watchListEl.innerHTML = '';
    watchListEl.appendChild(row);
    $('watchAddr').value = ''; $('watchLabel').value = '';
};

const clearWatch = () => {
    WATCH.length = 0;
    pushProbes();
    watchListEl.innerHTML = '<div class="empty">No watches yet — add an address above.</div>';
};

$('btnWatchAdd').addEventListener('click', addWatch);
$('watchAddr').addEventListener('keydown', (e) => { if (e.key === 'Enter') addWatch(); });
$('btnWatchClear').addEventListener('click', clearWatch);

// ── trace (waveform) ───────────────────────────────────────────────────────
// Samples up to 4 MMIO addresses once per frame into 256-point ring buffers
// and paints them on #traceCanvas: analog channels auto-scale, `:bN`
// suffix plots bit N digital. A 5th strip shows DMA pending-count per
// frame (the JS-visible half of every DMA transfer) so DMA bursts are
// visible even when the data itself moves inside the model.
const TRACE_N = 256;
const TRACES = [];
const traceCanvas = () => $('traceCanvas');
const parseTraceAddr = (s) => {
    const m = String(s).trim().match(/^(0x[0-9a-fA-F]+|\d+)\s*(?::\s*[bB]\s*(\d{1,2}))?$/);
    if (!m) return null;
    const addr = m[1].startsWith('0x') || m[1].startsWith('0X') ? parseInt(m[1], 16) >>> 0 : parseInt(m[1], 10) >>> 0;
    if (!Number.isFinite(addr)) return null;
    const bit = m[2] === undefined ? null : parseInt(m[2], 10);
    if (bit !== null && (bit < 0 || bit > 31)) return null;
    return { addr, bit };
};
const sampleTraces = async () => {
    if (!emu) return;
    let dma = 0;
    try {
        // Worker owns the model instance — take the per-burst count it
        // sampled next to the trace reads (same instant, unlike a separate
        // page-side call which would also hit a dead instance).
        if (workerActive) dma = wDma >>> 0;
        else if (bindings && typeof bindings.dma_get_pending_count === 'function') dma = bindings.dma_get_pending_count() >>> 0;
    } catch {}
    for (const t of TRACES) {
        try {
            const v = (await emu.read32(t.addr)) >>> 0;
            t.buf.push(t.bit === null ? v : ((v >>> t.bit) & 1));
            if (t.buf.length > TRACE_N) t.buf.shift();
        } catch {}
    }
    const cv = traceCanvas();
    if (cv) {
        if (!cv._dma) cv._dma = [];
        cv._dma.push(dma);
        if (cv._dma.length > TRACE_N) cv._dma.shift();
    }
};
const renderTraces = () => {
    const cv = traceCanvas();
    if (!cv) return;
    const ctx = cv.getContext('2d');
    const W = cv.width, H = cv.height;
    ctx.clearRect(0, 0, W, H);
    ctx.fillStyle = '#02060f';
    ctx.fillRect(0, 0, W, H);
    const lanes = TRACES.length;
    const dmaH = 22;
    const top = H - dmaH - 6;
    const laneH = lanes ? Math.floor(top / lanes) : top;
    const colors = ['#22d3ee', '#34d399', '#fbbf24', '#818cf8'];
    TRACES.forEach((t, li) => {
        const y0 = li * laneH + 4, y1 = (li + 1) * laneH - 4;
        ctx.strokeStyle = 'rgba(56,75,120,0.3)';
        ctx.strokeRect(0.5, y0 + 0.5, W - 1, laneH - 8);
        ctx.fillStyle = '#7b8ba5';
        ctx.font = '10px monospace';
        const lbl = t.label || ('0x' + t.addr.toString(16));
        ctx.fillText((t.bit === null ? lbl : lbl + ':b' + t.bit) + (t.buf.length ? ' = ' + (t.bit === null ? '0x' + (t.buf[t.buf.length - 1] >>> 0).toString(16) : t.buf[t.buf.length - 1]) : ''), 6, y0 + 11);
        if (t.buf.length > 1) {
            let mn = Math.min(...t.buf), mx = Math.max(...t.buf);
            if (mn === mx) { mn -= 1; mx += 1; }
            ctx.strokeStyle = colors[li % colors.length];
            ctx.lineWidth = 1.5;
            ctx.beginPath();
            t.buf.forEach((v, i) => {
                const x = (i / (TRACE_N - 1)) * (W - 8) + 4;
                const y = y1 - ((v - mn) / (mx - mn)) * (y1 - y0 - 16) - 4;
                if (i === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
            });
            ctx.stroke();
        }
    });
    // DMA strip: pending-count bars per frame.
    const dma = cv._dma || [];
    ctx.fillStyle = '#7b8ba5';
    ctx.font = '10px monospace';
    ctx.fillText('DMA pending', 6, H - 8);
    const peak = Math.max(1, ...dma);
    ctx.fillStyle = '#f472b6';
    dma.forEach((d, i) => {
        const x = (i / (TRACE_N - 1)) * (W - 8) + 4;
        const h = Math.max(d > 0 ? 2 : 0, (d / peak) * (dmaH - 8));
        ctx.fillRect(x, H - 4 - h, 2, h);
    });
};
const addTrace = () => {
    const parsed = parseTraceAddr($('traceAddr').value);
    if (!parsed) { setStatus('trace: invalid address (try 0x40020014 or 0x40020014:b5)', 'err'); return; }
    if (TRACES.length >= 4) { setStatus('trace: at most 4 channels', 'err'); return; }
    const label = $('traceLabel').value.trim() || ('0x' + parsed.addr.toString(16));
    TRACES.push({ addr: parsed.addr, bit: parsed.bit, label, buf: [] });
    pushProbes();
    $('traceAddr').value = ''; $('traceLabel').value = '';
    renderTraces();
};
const clearTraces = () => { TRACES.length = 0;
    pushProbes(); const cv = traceCanvas(); if (cv) cv._dma = []; renderTraces(); };
$('btnTraceAdd').addEventListener('click', addTrace);
$('traceAddr').addEventListener('keydown', (e) => { if (e.key === 'Enter') addTrace(); });
$('btnTraceClear').addEventListener('click', clearTraces);

$('btnSaveLog').addEventListener('click', () => {
    if (!uartBuf) return;
    const a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([uartBuf], { type: 'text/plain' }));
    a.download = 'uart-' + (image ? image.name : 'log') + '.txt';
    a.click();
    URL.revokeObjectURL(a.href);
});
window.addEventListener('error', (e) => setStatus('error: ' + e.message, 'err'));
window.addEventListener('unhandledrejection', (e) => setStatus('boot error: ' + String(e.reason?.message || e.reason).replace(/\s+/g, ' ').slice(0, 300), 'err'));

// ── stats ──────────────────────────────────────────────────────────────────
const refreshStats = async () => {
    if (!emu) return;
    let regs = null;
    try {
        const r = emu.getRegisters();
        regs = r instanceof Promise ? await r : r;
    } catch {}
    const now = performance.now();
    const dt = (now - lastT) / 1000;
    if (dt > 0.5) {
        const mips = ((totalInst - lastInst) / dt / 1e6).toFixed(2);
        lastInst = totalInst; lastT = now;
        $('stMips').textContent = mips;
    }
    $('stInst').textContent = totalInst.toLocaleString();
    $('stSteps').textContent = stepsDone.toLocaleString();
    $('stRounds').textContent = httpRounds;
    $('stPc').textContent = regs ? hex32(regs.PC) : '—';
    $('stSp').textContent = regs ? hex32(regs.SP) : '—';
    $('stXpsr').textContent = regs ? hex32(regs.XPSR) : '—';
    // Network up/down speed (wall clock + emulated time, both directions).
    try {
        let board = null;
        try {
            const sel = boardSelectEl ? boardSelectEl.value : 'all';
            const compat = boardsOf(image.name);
            board = BOARDS[(sel && sel !== 'all' && compat.includes(sel)) ? sel : compat[0]];
        } catch {}
        const sp = refreshNetSpeed(board);
        const netEl = $('stNet');
        if (netEl) {
            netEl.textContent = `▲ ${fmtBps(sp.up)} ▼ ${fmtBps(sp.down)}`;
            netEl.title = `emulated-time rate @${(board && board.maxClockMHz) || 168}MHz: ▲ ${fmtBps(sp.emuUp)} ▼ ${fmtBps(sp.emuDown)} (${netTxFrames} TX / ${netRxFrames} RX frames, ${netTxBytes} / ${netRxBytes} B)`;
        }
        const capEl = $('pcapInfo');
        if (capEl) {
            capEl.textContent = pcapCap > 0
                ? `recording — ${pcapFrames.length} frames`
                : `${pcapFrames.length} frames buffered`;
        }
    } catch {}
    await refreshGpio();
    await refreshLed();
    await refreshPeriph();
    await refreshWatch();
    await sampleTraces();
    renderTraces();
};

// ── LTDC display sink ─────────────────────────────────────────────────────
// Renders layer-0's framebuffer (ARGB8888 / RGB565) into the aside canvas
// each rAF once the guest enables the controller + layer. Cache-keyed so we
// only repaint when the framebuffer content actually changes (the model
// doesn't signal frame boundaries through a JS-readable counter change alone).
// Stale-panel fix: a canvas keeps its last pixels when the next firmware has
// no such device (tft_test, then oled_test → the TFT image stays up behind
// a "no TFT firmware" label). Clearing is keyed like everything else — once
// per absence ('none'), never every rAF — and boot() resets the keys below
// so the first frame after a switch clears.
const clearCanvas = (cv) => {
    try {
        const c = cv.getContext('2d');
        c.fillStyle = '#000';
        c.fillRect(0, 0, cv.width, cv.height);
    } catch {}
};
const LTDC = 0x40016800;
const ltdcCanvas = $('ltdcCanvas'), ltdcInfo = $('ltdcInfo');
let ltdcCtx = ltdcCanvas.getContext('2d');
let ltdcCacheKey = '';
let ltdcImg = null; // reused ImageData (recreated only on size change)
let ltdcOff = document.createElement('canvas');

const renderLtdc = async () => {
    if (!emu || !ltdcCanvas.width) return;
    try {
        const [gcr, l1cr, pfRaw, cfbarRaw, cfblrRaw, cfblnrRaw, whpcrRaw, wvpcrRaw] = await Promise.all([
            emu.read32(LTDC + 0x18), emu.read32(LTDC + 0x84), emu.read32(LTDC + 0x94),
            emu.read32(LTDC + 0xAC), emu.read32(LTDC + 0xB0), emu.read32(LTDC + 0xB4),
            emu.read32(LTDC + 0x88), emu.read32(LTDC + 0x8C),
        ]);
        const gcrV = gcr >>> 0, l1crV = l1cr >>> 0;
        if (!(gcrV & 1) || !(l1crV & 1)) {
            if (ltdcCacheKey !== 'none') { ltdcCacheKey = 'none'; clearCanvas(ltdcCanvas); ltdcInfo.textContent = 'scanout idle'; }
            return;
        }
        const pf = pfRaw & 7;
        const cfbar = cfbarRaw >>> 0;
        const cfblr = cfblrRaw >>> 0;
        const cfblnr = cfblnrRaw & 0x7FF;
        const whpcr = whpcrRaw >>> 0;
        const wvpcr = wvpcrRaw >>> 0;
        const bpp = pf === 2 ? 2 : 4;
        const lineBytes = Math.min(cfblr & 0x1FFF, 640 * bpp);
        const w = Math.min((((whpcr & 0xFFF) + 1) || (lineBytes / bpp)) | 0, 640);
        const h = Math.min((((whpcr >> 16) & 0xFFF) + 1) | 0, 640);
        const lines = Math.min(cfblnr || h, 640);
        const pitch = Math.min((cfblr >>> 16) || lineBytes, w * bpp + 8);
        if (!w || !lines || cfbar < 0x20000000 || cfbar >= 0x20040000) {
            if (ltdcCacheKey !== 'none') { ltdcCacheKey = 'none'; clearCanvas(ltdcCanvas); ltdcInfo.textContent = 'layer enabled, waiting for framebuffer…'; }
            return;
        }
        const key = pf + ':' + w + 'x' + lines + ':' + cfbar + ':' + pitch + ':' + (workerActive ? (wLtdcFrame | 0) : (bindings.ltdc_get_frame_count ? bindings.ltdc_get_frame_count() : 0));
        if (key === ltdcCacheKey) return;
        ltdcCacheKey = key;
        // Bridge mode has no direct uc.mem_read — skip framebuffer blit
        if (!emu.uc || typeof emu.uc.mem_read !== 'function') {
            ltdcInfo.textContent = `layer0 ${w}×${lines} ${pf === 2 ? 'RGB565' : 'ARGB8888'} @ ${hex32(cfbar)} (bridge — no fb read)`;
            return;
        }
        // Read (only the used width bytes per line — the model guest RAM is
        // byte-exact, so no opacity/color-key handling beyond the format)
        // and convert row-by-row straight into a reused ImageData buffer:
        // no intermediate full-frame copy. ARGB8888 uses a Uint32 R/B byte
        // swap (~1.7x the scalar loop at 480x272+; the 64x32 firmware frame
        // is 0.02ms either way). Full-buffer equivalence vs the old scalar
        // path is pinned in .pw-scratch/ltdc_equiv_d.mjs (sub-agent D).
        const rowBytes = Math.min(w * bpp, pitch || w * bpp);
        ltdcOff.width = w; ltdcOff.height = lines;
        const octx = ltdcOff.getContext('2d');
        if (!ltdcImg || ltdcImg.width !== w || ltdcImg.height !== lines) ltdcImg = octx.createImageData(w, lines);
        const d = ltdcImg.data;
        if (pf === 2) {
            for (let y = 0; y < lines; y++) {
                const r = emu.uc.mem_read(BigInt(cfbar + y * pitch), rowBytes);
                let i = y * w;
                const rowEnd = (y + 1) * w;
                for (let p = 0; p + 1 < r.length && i < rowEnd; p += 2, i++) {
                    const v = r[p] | (r[p + 1] << 8);
                    d[i * 4] = ((v >> 11) & 0x1F) << 3;
                    d[i * 4 + 1] = ((v >> 5) & 0x3F) << 2;
                    d[i * 4 + 2] = (v & 0x1F) << 3;
                    d[i * 4 + 3] = 255;
                }
                for (; i < rowEnd; i++) { d[i * 4] = 0; d[i * 4 + 1] = 0; d[i * 4 + 2] = 0; d[i * 4 + 3] = 255; } // short-row tail (misprogrammed pitch)
            }
        } else {
            const d32 = new Uint32Array(d.buffer, d.byteOffset, w * lines);
            for (let y = 0; y < lines; y++) {
                const row = emu.uc.mem_read(BigInt(cfbar + y * pitch), rowBytes);
                const rb = row instanceof Uint8Array ? row : new Uint8Array(row.buffer, row.byteOffset, rowBytes);
                const base = y * w;
                if (rb.byteOffset % 4 === 0 && rb.length >= w * 4) {
                    const r32 = new Uint32Array(rb.buffer, rb.byteOffset, w);
                    for (let x = 0; x < w; x++) {
                        const v = r32[x];
                        d32[base + x] = ((v & 0x00ff00ff) << 16) | ((v >>> 16) & 0x00ff00ff) | (v & 0xff00ff00);
                    }
                } else { // unaligned shim buffer: scalar fallback (never taken on current shims)
                    for (let x = 0; x < w; x++) {
                        const p = x * 4;
                        d[(base + x) * 4] = rb[p + 2]; d[(base + x) * 4 + 1] = rb[p + 1];
                        d[(base + x) * 4 + 2] = rb[p]; d[(base + x) * 4 + 3] = rb[p + 3];
                    }
                }
            }
        }
        octx.putImageData(ltdcImg, 0, 0);
        ltdcCtx.imageSmoothingEnabled = false;
        ltdcCtx.drawImage(ltdcOff, 0, 0, ltdcCanvas.width, ltdcCanvas.height);
        ltdcInfo.textContent = `layer0 ${w}×${lines} ${pf === 2 ? 'RGB565' : 'ARGB8888'} @ ${hex32(cfbar)}`;
    } catch (e) { /* device disabled mid-read — repaint next rAF */ }
};

// ── virtual devices (OLED / TFT / buzzer / speaker) ────────────────────────
const oledCanvas = $('oledCanvas'), oledInfo = $('oledInfo');
const oledCtx = oledCanvas.getContext('2d');
let oledCacheKey = '';
const renderOled = () => {
    if (!emu || !emu.oled) {
        if (oledCacheKey !== 'none') { oledCacheKey = 'none'; clearCanvas(oledCanvas); oledInfo.textContent = 'no OLED firmware'; }
        return;
    }
    const key = emu.oled.frame();
    if (key === oledCacheKey) return;
    oledCacheKey = key;
    const fb = emu.oled.fb, img = oledCtx.createImageData(128, 64), d = img.data;
    for (let i = 0; i < 128 * 64; i++) {
        const v = fb[i] ? 255 : 0;
        d[i * 4] = v; d[i * 4 + 1] = v; d[i * 4 + 2] = v; d[i * 4 + 3] = 255;
    }
    oledCtx.imageSmoothingEnabled = false;
    oledCtx.putImageData(img, 0, 0);
    oledInfo.textContent = `SSD1306 128×64 framebuffer — frame ${key}`;
};

const tftCanvas = $('tftCanvas'), tftInfo = $('tftInfo');
const tftCtx = tftCanvas.getContext('2d');
let tftCacheKey = '';
const renderTft = () => {
    if (!emu || !emu.tft) {
        if (tftCacheKey !== 'none') { tftCacheKey = 'none'; clearCanvas(tftCanvas); tftInfo.textContent = 'no TFT firmware'; }
        return;
    }
    const { w, h, fb } = emu.tft;
    const key = emu.tft.frame() + ':' + w + 'x' + h;
    if (key === tftCacheKey) return;
    tftCacheKey = key;
    const img = tftCtx.createImageData(w, h), d = img.data;
    for (let i = 0, p = 0; i < w * h; i++, p += 2) {
        const v = (fb[p] << 8) | fb[p + 1];   // parser stores RGB565 big-endian
        d[i * 4] = ((v >> 11) & 0x1F) << 3;
        d[i * 4 + 1] = ((v >> 5) & 0x3F) << 2;
        d[i * 4 + 2] = (v & 0x1F) << 3;
        d[i * 4 + 3] = 255;
    }
    tftCtx.imageSmoothingEnabled = false;
    tftCtx.putImageData(img, 0, 0);
    tftInfo.textContent = `ILI9341 ${w}×${h} RGB565 — frame ${emu.tft.frame()}`;
};

const buzzerInfo = $('buzzerInfo');
let buzzerCacheKey = '';
const renderBuzzer = () => {
    if (!emu || !emu.buzzer) { buzzerInfo.textContent = 'no buzzer firmware'; return; }
    const f = emu.buzzer.freq, duty = emu.buzzer.duty, ch = emu.buzzer.change;
    const key = f.toFixed(1) + '/' + duty.toFixed(3);
    if (key === buzzerCacheKey) return;
    buzzerCacheKey = key;
    buzzerInfo.textContent = f > 1
        ? `TIM2 CH1 PWM ${f.toFixed(0)} Hz, duty ${(duty * 100).toFixed(0)}% — ${ch} note changes`
        : `TIM2 idle — ${ch} note changes`;
};

const speakerInfo = $('speakerInfo');
let audioCtx = null, audioNextTime = 0, audioQueued = 0;
// Cap on scheduled-ahead audio: the guest produces faster than realtime
// (a tone loop emits unbounded samples per second of wall time), so an
// uncapped scheduler piles up hundreds of seconds of BufferSources —
// audible only after a huge delay, plus unbounded graph/memory growth.
// MAX_AHEAD keeps ~2 s scheduled; excess samples are dropped (counted).
const AUDIO_MAX_AHEAD_S = 2.0;
let audioDropped = 0;
const renderSpeaker = () => {
    if (!emu || !emu.takeSpeakerSamples) { speakerInfo.textContent = 'no audio firmware'; return; }
    const samples = emu.takeSpeakerSamples();
    if (!samples.length) return;
    if (!audioCtx) {
        try { audioCtx = new (window.AudioContext || window.webkitAudioContext)(); } catch (e) {}
        if (!audioCtx) { speakerInfo.textContent = 'WebAudio unavailable'; return; }
        audioNextTime = Math.max(audioNextTime, audioCtx.currentTime + 0.05);
        window.__audioCtx = audioCtx;
    }
    if (audioCtx.state === 'suspended') audioCtx.resume();
    // Rebase late schedulers (tab was hidden / long pause): never schedule
    // in the past, never more than MAX_AHEAD ahead of now.
    audioNextTime = Math.max(audioNextTime, audioCtx.currentTime + 0.02);
    let off = 0;
    while (off < samples.length) {
        const headroom = AUDIO_MAX_AHEAD_S - (audioNextTime - audioCtx.currentTime);
        if (headroom <= 0) { audioDropped += samples.length - off; break; }
        const maxN = Math.floor(headroom * audioCtx.sampleRate);
        const n = Math.min(4096, samples.length - off, Math.max(1, maxN));
        const buf = audioCtx.createBuffer(1, n, audioCtx.sampleRate);
        const ch = buf.getChannelData(0);
        for (let i = 0; i < n; i++) ch[i] = samples[off + i];
        const src = audioCtx.createBufferSource();
        src.buffer = buf;
        src.connect(audioCtx.destination);
        src.start(audioNextTime);
        audioNextTime += n / audioCtx.sampleRate;
        off += n;
        audioQueued += n;
    }
    window.__audioQueued = audioQueued;
    window.__audioDropped = audioDropped;
    const ahead = Math.max(0, audioNextTime - audioCtx.currentTime);
    speakerInfo.textContent = `I2S capture playing — ${(audioQueued / audioCtx.sampleRate).toFixed(1)} s queued (${ahead.toFixed(1)} s ahead${audioDropped ? `, ${audioDropped} dropped` : ''})`;
};

let rtcCacheKey = '';
const renderRtc = () => {
    if (!emu || !emu.rtc || !emu.rtc.time) {
        if (!emu || !emu.rtc) $('rtcInfo').textContent = 'no RTC firmware';
        return;
    }
    const t = emu.rtc.time, temp = emu.rtc.temp;
    const key = `${t.sec}:${t.min}:${t.hour}:${t.dow}:${t.day}:${t.mon}:${t.year}:${temp}`;
    if (key === rtcCacheKey) return;
    rtcCacheKey = key;
    const pad = (n) => String(n).padStart(2, '0');
    $('rtcInfo').textContent =
        `time ${pad(t.hour)}:${pad(t.min)}:${pad(t.sec)} DOW=${t.dow} ` +
        `${pad(t.day)}/${pad(t.mon)}/${pad(t.year)} temp=${temp.toFixed(2)} C`;
};

const renderDevices = () => { renderOled(); renderTft(); renderBuzzer(); renderSpeaker(); renderRtc(); renderPps(); };

// ETH PPS pin model: level dot + edge count (scope view of the pin).
let ppsCacheKey = '';
const renderPps = () => {
    let level = null, count = null;
    try {
        if (workerActive) {
            if (wPps === null) throw 0;
            count = wPps >>> 0; level = !!wPpsLevel;
        } else if (typeof bindings !== 'undefined' && bindings && typeof bindings.eth_pps_count === 'function') {
            count = bindings.eth_pps_count() >>> 0;
            level = !!bindings.eth_pps_level();
        }
    } catch {}
    if (level === null) {
        if (ppsCacheKey !== 'none') { ppsCacheKey = 'none'; $('ppsInfo').textContent = 'no PTP firmware'; $('ppsDot').textContent = '○'; }
        return;
    }
    const key = `${level ? 1 : 0}:${count}`;
    if (key === ppsCacheKey) return;
    ppsCacheKey = key;
    $('ppsDot').textContent = level ? '●' : '○';
    $('ppsInfo').textContent = `${count} edges`;
};

// ── board LED status (real-device LED indication) ──────────────────────────
// Reads the board's on-board LED pin (boards.js BOARD_LED + aliases) from
// the live GPIO registers: ODR level + whether MODER has it as output.
// Renders into #ledInfo/#ledDot; callable as getLedStatus() for automation
// (CDP drivers, tests). Not firmware-name magic beyond the Nucleo alias —
// the pin comes from the board table, the level from guest ODR.
const getLedStatus = async () => {
    if (!emu || !image) return null;
    let boardKey = 'stm32f407';
    try {
        const sel = boardSelectEl ? boardSelectEl.value : 'all';
        const compat = boardsOf(image.name);
        boardKey = (sel && sel !== 'all' && compat.includes(sel)) ? sel : compat[0];
    } catch {}
    const led = boardLed(image.name, boardKey);
    try {
        const base = GPIO_BASE + led.bank * GPIO_STRIDE;
        const [moder, odr] = await Promise.all([
            emu.read32(base + 0x00), emu.read32(base + 0x14),
        ]);
        const mode = ((moder >>> 0) >>> (led.pin * 2)) & 3;
        const on = (((odr >>> 0) >>> led.pin) & 1) !== 0;
        return { ...led, board: boardKey, on, output: mode === 1, moder: moder >>> 0, odr: odr >>> 0 };
    } catch { return null; }
};
const refreshLed = async () => {
    const el = $('ledInfo'), dot = $('ledDot');
    if (!el) return;
    const st = await getLedStatus();
    if (!st) {
        if (ledCacheKey !== 'none') { ledCacheKey = 'none'; el.textContent = 'no firmware'; if (dot) dot.textContent = '○'; }
        return;
    }
    const key = `${st.label}:${st.on ? 1 : 0}:${st.output ? 1 : 0}`;
    if (key === ledCacheKey) return;
    ledCacheKey = key;
    if (dot) dot.textContent = st.on ? '●' : '○';
    el.textContent = `${st.label} ${st.on ? 'ON' : 'OFF'}${st.output ? '' : ' (pin not output yet)'}`;
};
const GPIO_BASE = 0x40020000, GPIO_STRIDE = 0x400;
const BANKS = ['A', 'B', 'C', 'D', 'E'];
let gpioBuilt = false;
// Last-seen MODER mode per pin (0 = input) + host-driven input levels, so a
// click on an input pin drives it (EXTI buttons, etc.). Output pins ignore
// clicks — they are firmware-driven.
const gpioModes = {};
const gpioDrivenHigh = new Set();

const buildGpio = () => {
    if (gpioBuilt) return;
    gpioBuilt = true;
    const el = $('gpio');
    for (const b of BANKS) {
        const div = document.createElement('div');
        div.className = 'bank';
        div.innerHTML = `<span class="bname">P${b}</span><span class="pins">${Array.from({ length: 16 }, (_, i) => `<span class="pin" id="pin${b}${i}"></span>`).join('')}</span>`;
        const regs = document.createElement('div');
        regs.className = 'regs';
        regs.id = 'regs' + b;
        div.appendChild(regs);
        el.appendChild(div);
    }
    // Click an input pin to drive it high/low (host stimulus for EXTI and
    // other input-driven firmware). Delegated: pins are re-created per boot.
    el.addEventListener('click', (e) => {
        const t = e.target.closest ? e.target.closest('.pin') : null;
        if (!t || !t.id || !t.id.startsWith('pin') || !emu || !bindings.gpio_set_input) return;
        const bank = t.id.charAt(3), pin = parseInt(t.id.slice(4), 10);
        const bankIdx = BANKS.indexOf(bank);
        if (bankIdx < 0 || !(pin >= 0 && pin < 16)) return;
        if ((gpioModes[bank + pin] || 0) !== 0) return; // outputs are firmware-driven
        const key = bank + pin;
        const high = !gpioDrivenHigh.has(key);
        if (high) gpioDrivenHigh.add(key); else gpioDrivenHigh.delete(key);
        // Worker owns the model instance (page-side bindings are a dead
        // instance in worker mode) — route input drives through it.
        if (workerActive) { workerPost({ t: 'gpioIn', bank: bankIdx, pin, high }); return; }
        try { bindings.gpio_set_input(bankIdx, pin, high); } catch (err) {}
    });
};

const refreshGpio = async () => {
    if (!emu) return;
    buildGpio();
    for (const b of BANKS) {
        const idx = BANKS.indexOf(b);
        const base = GPIO_BASE + idx * GPIO_STRIDE;
        const [moder, odr, idr] = await Promise.all([
            emu.read32(base + 0x00), emu.read32(base + 0x14), emu.read32(base + 0x10),
        ]);
        for (let p = 0; p < 16; p++) {
            const mode = (moder >> (p * 2)) & 0x3;
            const out = mode === 1;
            const on = out ? ((odr >> p) & 1) !== 0 : ((idr >> p) & 1) !== 0;
            const pin = $('pin' + b + p);
            pin.className = 'pin ' + (out ? (on ? 'out-on' : 'out-off') : on ? 'in-on' : '') + (out ? '' : ' drivable');
            gpioModes[b + p] = mode;
            pin.title = out ? `P${b}${p} output` : `P${b}${p} input — click to drive ${on ? 'low' : 'high'}`;
        }
        $('regs' + b).textContent = `MODER=${hex32(moder)} ODR=${hex32(odr)} IDR=${hex32(idr)}`;
    }
};

// ── peripherals ────────────────────────────────────────────────────────────
const PERIPH_REGS = [
    ['ETH DMASR', 0x40029014], ['ETH MACCR', 0x40028000],
    ['USART1 SR', 0x40011000], ['USART1 BRR', 0x40011008],
    ['RCC AHB1ENR', 0x40023830], ['GPIOA ODR', 0x40020014],
];
const refreshPeriph = async () => {
    if (!emu) return;
    const el = $('periph');
    el.innerHTML = '';
    for (const [name, addr] of PERIPH_REGS) {
        const div = document.createElement('div');
        div.className = 'line';
        const v = await emu.read32(addr);
        div.innerHTML = `<span>${name} (${hex32(addr)})</span><b>${hex32(v)}</b>`;
        el.appendChild(div);
    }
};

// ── symbols ────────────────────────────────────────────────────────────────
const renderSymbols = (symbols) => {
    const el = $('symbols');
    el.textContent = '';
    if (!symbols || !symbols.length) {
        const p = document.createElement('p');
        p.className = 'sec';
        p.style.padding = '8px 12px';
        p.textContent = 'Load a .map file or an .elf to list symbols here.';
        el.appendChild(p);
        return;
    }
    const max = 200;
    for (const s of symbols.slice(0, max)) {
        const div = document.createElement('div');
        div.className = 'sym';
        div.innerHTML = `<span>${s.name}</span><span>${hex32(s.addr)}${s.size ? ' (' + s.size + ')' : ''}</span>`;
        el.appendChild(div);
    }
    if (symbols.length > max) {
        const p = document.createElement('p');
        p.className = 'sec';
        p.style.padding = '4px 12px';
        p.textContent = `… ${symbols.length - max} more`;
        el.appendChild(p);
    }
};

// ── idle until the user picks a firmware (auto-boot only via ?fw=) ─────────
setBusy(false);
$('btnRun').textContent = 'Run';
setStatus('idle — select a firmware and press Boot', 'stop');
// "below" was wrong — the Firmware panel is in the sidebar to the right
// (and the panel names now match what the sidebar actually says).
appendUart('STM32F407 console ready. Nothing is running yet.\r\n'
    + 'Pick a firmware under FIRMWARE (right) and press "Boot preset",\r\n'
    + 'or upload your own .bin/.hex/.elf/.map. Firmware output appears here.\r\n');

// ── board selector + per-board preset filtering ────────────────────────────
// The board selector filters the firmware dropdown to presets built for that
// board (boards.js BOARDS_OF_FIRMWARE); 'all' shows everything. The boot uses
// the selected board whenever the preset supports it (boardForSelection).
const boardSelectEl = $('boardSelect');
const applyBoardFilter = () => {
    if (!boardSelectEl) return 'all';
    const sel = boardSelectEl.value || 'all';
    const dropdown = $('fwDropdown');
    const opts = dropdown ? dropdown.querySelectorAll('.custom-select-option') : [];
    const hidden = $('fwSelect');
    let firstVisible = null;
    opts.forEach((opt) => {
        const compat = boardsOf(opt.dataset.value);
        const show = sel === 'all' || compat.includes(sel);
        // Board filtering composes with the dropdown search box: the
        // search pass reads dataset.boardHidden, style.display stays the
        // search pass's output (see applySearch in console.html).
        opt.dataset.boardHidden = show ? '0' : '1';
        if (show && !firstVisible) firstVisible = opt;
    });
    if (hidden) {
        for (const o of hidden.options) {
            const compat = boardsOf(o.value);
            o.disabled = !(sel === 'all' || compat.includes(sel));
        }
    }
    // Hide group labels with no board-visible preset underneath. The
    // search pass re-hides by its own rule on every keystroke, so this
    // only needs the board dimension.
    if (dropdown) {
        const kids = Array.from(dropdown.children);
        for (let i = 0; i < kids.length; i++) {
            if (!kids[i].classList.contains('custom-select-group-label')) continue;
            let any = false;
            for (let j = i + 1; j < kids.length && !kids[j].classList.contains('custom-select-group-label'); j++) {
                if (kids[j].classList.contains('custom-select-option') && kids[j].dataset.boardHidden !== '1') { any = true; break; }
            }
            kids[i].style.display = any ? '' : 'none';
        }
        // Re-run the search pass so style.display reflects both filters.
        const si = dropdown.querySelector('#fwSearch');
        if (si) si.dispatchEvent(new Event('input', { bubbles: true }));
    }
    // A filtered-out selection falls back to the first visible preset.
    if (hidden && hidden.selectedOptions.length && hidden.selectedOptions[0].disabled && firstVisible) {
        if (window.__setFwSelect) window.__setFwSelect(firstVisible.dataset.value);
        else hidden.value = firstVisible.dataset.value;
    }
    return sel;
};
if (boardSelectEl) {
    for (const [key, b] of Object.entries(BOARDS)) {
        const o = document.createElement('option');
        o.value = key;
        o.textContent = b.label;
        boardSelectEl.appendChild(o);
    }
    const urlBoard = params.get('board');
    boardSelectEl.value = (urlBoard && (urlBoard === 'all' || BOARDS[urlBoard])) ? urlBoard : 'all';
    applyBoardFilter();
    boardSelectEl.addEventListener('change', () => {
        const sel = applyBoardFilter();
        const u = new URL(location.href);
        if (sel === 'all') u.searchParams.delete('board');
        else u.searchParams.set('board', sel);
        history.replaceState(null, '', u);
    });
}

const preset = params.get('fw');
if (preset && FIRMWARES[preset]) {
    // Deep link onto the preset's primary board so the filtered view matches
    // what is about to boot (unless ?board= already picked a compatible one).
    if (boardSelectEl) {
        const compat = boardsOf(preset);
        if (boardSelectEl.value === 'all' || !compat.includes(boardSelectEl.value)) {
            boardSelectEl.value = compat[0];
            const u = new URL(location.href);
            u.searchParams.set('board', compat[0]);
            history.replaceState(null, '', u);
        }
        applyBoardFilter();
    }
    // Both setters, then verify: __setFwSelect silently no-ops when the
    // preset has no dropdown entry (missing option), and btnBoot boots
    // whatever fwSelect holds (default eth_http) — exactly the silent
    // wrong-firmware boot standby_demo hit (no console.html entry).
    if (window.__setFwSelect) window.__setFwSelect(preset);
    $('fwSelect').value = preset;
    if ($('fwSelect').value !== preset) {
        setStatus(`unknown preset ?fw=${preset} (not in dropdown)`, 'err');
        appendUart(`Unknown preset "${preset}" — not in the firmware dropdown. `
            + `Pick one under FIRMWARE (right) and press "Boot preset".\r\n`);
    } else {
        $('btnBoot').click();
    }
}
