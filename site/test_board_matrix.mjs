// Cross-board matrix: every portable demo build on every compatible map.
// Results define BOARDS_OF_FIRMWARE for the web UI (site/boards.js) — only
// pairs listed here (and passing here) get presets. Entry shape:
//   [demo, boards, binRel, markers, anti, opts, script, iters, step]
// scripts: exti | timcap | canhost | echo | wav | dcmi | null (usb uses
// test_usb.mjs with a bin argv, run separately — see below).
// Usage: node site/test_board_matrix.mjs [substr-filter...]  (exit 0 = all pass)
import { readFileSync } from 'node:fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';
import { createNetSim } from './netsim.js';

const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const svdCache = {};
const svdFor = (f) => svdCache[f] || (svdCache[f] = readFileSync(new URL('./vendor/' + f + '.svd', import.meta.url), 'utf8'));

const BOARDS = {
    f401: { svd: 'stm32f401', flash: 0x80000, ram: 0x18000 },
    f411: { svd: 'stm32f411', flash: 0x80000, ram: 0x20000 },
    f429: { svd: 'stm32f429', flash: 0x200000, ram: 0x40000 },
    f746: { svd: 'stm32f746', flash: 0x100000, ram: 0x50000 },
    f103: { svd: 'stm32f103cb', flash: 0x20000, ram: 0x5000 },
    wb55: { svd: 'stm32wb55xx', flash: 0x80000, ram: 0x40000 },
    g474: { svd: 'stm32g474', flash: 0x80000, ram: 0x20000 },
    f207: { svd: 'stm32f207', flash: 0x80000, ram: 0x20000 },
    l476: { svd: 'stm32l476', flash: 0x100000, ram: 0x20000 },
    f303: { svd: 'stm32f303', flash: 0x80000, ram: 0x10000 },
    h743: { svd: 'stm32h743', flash: 0x200000, ram: 0x20000 },
    // Newest variants lane boards (SVDs ST STM32_SVD 1.20.0; sizes from
    // boards.js BOARDS + Arduino _estack nm proof).
    f446: { svd: 'stm32f446', flash: 0x80000, ram: 0x20000 },
    f412: { svd: 'stm32f412', flash: 0x80000, ram: 0x40000 },
    f417: { svd: 'stm32f417', flash: 0x100000, ram: 0x20000, extraRam: [{ addr: 0x10000000, size: 0x10000 }] },
    // Variants round-3 boards (ST STM32_SVD 1.20.0; sizes per
    // boards.js BOARDS + Arduino _estack nm proof where built).
    f469: { svd: 'stm32f469', flash: 0x200000, ram: 0x50000, extraRam: [{ addr: 0x10000000, size: 0x10000 }] },
    f769: { svd: 'stm32f769', flash: 0x200000, ram: 0x60000 },
    h742: { svd: 'stm32h742', flash: 0x200000, ram: 0x20000, extraRam: [{ addr: 0x24000000, size: 0x80000 }] },
    h750: { svd: 'stm32h750', flash: 0x20000, ram: 0x20000, extraRam: [{ addr: 0x24000000, size: 0x80000 }] },
    g491: { svd: 'stm32g491', flash: 0x80000, ram: 0x1c000 },
    // Tier-1 round-2 boards (ST STM32_SVD 1.20.0; sizes per boards.js
    // BOARDS + Arduino _estack nm proof on the built ELFs).
    f767: { svd: 'stm32f767', flash: 0x200000, ram: 0x80000 },
    f413: { svd: 'stm32f413', flash: 0x180000, ram: 0x50000 },
    f405: { svd: 'stm32f405', flash: 0x100000, ram: 0x20000, extraRam: [{ addr: 0x10000000, size: 0x10000 }] },
    // Variants round-5 boards (2026-12-14): f756 = F746 census-twin
    // (eth trio only); f405vg shares the stm32f405 map file; f415
    // census-identical to F405. Sizes per boards.js + _estack-verified
    // Arduino builds (f756 0x20050000; f415 via sibling RGTX build).
    f756: { svd: 'stm32f756', flash: 0x100000, ram: 0x50000 },
    // STM32F765II (PX4 FMU-v5): F767 sibling minus JPEG/DSI (2M/512K
    // per boards.js stm32f765ii record).
    f765: { svd: 'stm32f765', flash: 0x200000, ram: 0x80000 },
    f405vg: { svd: 'stm32f405', flash: 0x100000, ram: 0x20000, extraRam: [{ addr: 0x10000000, size: 0x10000 }] },
    f415: { svd: 'stm32f415', flash: 0x100000, ram: 0x20000, extraRam: [{ addr: 0x10000000, size: 0x10000 }] },
};
// Arduino per-board builds (8 FQBN keys -> map + sizes).
const ABOARDS = {
    bp_f401cc: { ...BOARDS.f401 }, bp_f411ce: { ...BOARDS.f411 },
    nucleo_f401re: { ...BOARDS.f401 }, nucleo_f411re: { ...BOARDS.f411 },
    disco_f407vg: { svd: 'stm32f407', flash: 0x100000, ram: 0x30000 },
    disco_f429zi: { ...BOARDS.f429 },
    black_f407ve: { svd: 'stm32f407', flash: 0x80000, ram: 0x30000 },
    black_f407ze: { svd: 'stm32f407', flash: 0x100000, ram: 0x30000 },
};
const AKEYS = Object.keys(ABOARDS);

// Shared device configs (mirror app.js DEVICE_FIRMWARES shapes).
const RTC_INIT = (() => {
    const b = new Uint8Array(20);
    b.set([0x30, 0x45, 0x10, 0x03, 0x15, 0x07, 0x26]);
    b[0x11] = 0x1B; b[0x12] = 0x80;
    return b;
})();
const DEV = {
    rtc: { rtc: { i2c: 'I2C1', addr: 0x68, init: RTC_INIT } },
    oled: { oled: { i2c: 'I2C1', addr: 0x3C } },
    tft: { tft: { spi: 'SPI2', cs: 'PB12', dc: 'PB11' } },
    buzzer: { buzzer: { tim: 'TIM2' } },
    spiflash: { spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4015, size: 0x200000, cs: 'PB12', data: new Uint8Array(0x200000).fill(0xFF) }] },
    qspi: { qspi: [{ peripheral: 'QUADSPI', size: 256 }] },
    camera64: { camera: { width: 64, height: 48, pixels: Uint8Array.from({ length: 64 * 48 }, (_, i) => i & 0xFF) } },
    eeprom: { i2c_eeprom: [{ peripheral: 'I2C1', address: 0x50, data: new Uint8Array(256).fill(0xFF) }] },
    edge: {
        i2c_eeprom: [{ peripheral: 'I2C1', address: 0x50, data: new Uint8Array(256).fill(0xFF) }],
        spi_flash: [{ peripheral: 'SPI3', jedec_id: 0xEF4016, size: 0x200000, cs: null, data: new Uint8Array(0x200000).fill(0xFF) }],
    },
    fsmc: {
        fsmcDevices: [{
            bank: 0,
            handler: (events, pushData) => {
                for (let i = 0; i + 1 < events.length; i += 2) {
                    if ((events[i] >>> 0) & 0x80000000) {
                        if ((events[i + 1] & 0xFF) === 0x04) pushData([0x9341]);
                    }
                }
            },
        }],
    },
};
const DCMI_SMALL = new Uint8Array([0x11, 0x22, 0x33, 0x44]);
const DCMI_BIG = Uint8Array.from({ length: 32 }, (_, i) => i + 1);
// audio_test WAV: 64 PCM16 samples (i*300+7), same shape as test_audio.mjs.
const makeWav = () => {
    const N = 64, w = new Uint8Array(44 + N * 2), dv = new DataView(w.buffer);
    const ws = (o, s) => { for (let i = 0; i < s.length; i++) w[o + i] = s.charCodeAt(i); };
    ws(0, 'RIFF'); dv.setUint32(4, 36 + N * 2, true); ws(8, 'WAVE');
    ws(12, 'fmt '); dv.setUint32(16, 16, true); dv.setUint16(20, 1, true);
    dv.setUint16(22, 1, true); dv.setUint32(24, 44100, true); dv.setUint32(28, 88200, true);
    dv.setUint16(32, 2, true); dv.setUint16(34, 16, true); ws(36, 'data'); dv.setUint32(40, N * 2, true);
    for (let i = 0; i < N; i++) dv.setInt16(44 + i * 2, (i * 300 + 7) & 0xFFFF, true);
    return w;
};

// [demo, boards, bin, markers, anti, opts, script, iters, step]
const FAM = ['f401', 'f411', 'f429'];
const NEW3 = ['f446', 'f412', 'f417'];
const E = [];
const famBin = (d, f) => `firmware/${d}/${d}_${f}.bin`;
const inoBin = (d, k) => `firmware/${d}/build-${k}/${d}.ino.bin`;
const bare = (demo, boards, m, anti = null, opts = {}, script = null, iters = 600, step = 100000) => {
    for (const b of boards) E.push([demo, b, famBin(demo, b), m, anti, opts, script, iters, step]);
};
const ino = (demo, keys, m, anti = null, opts = {}, script = null, iters = 1200, step = 200000) => {
    for (const k of keys) E.push([demo, k, inoBin(demo, k), m, anti, opts, script, iters, step]);
};
const IRQ = { enable_irqs: true };
const ALL3 = FAM;
// Portable set extended to the newest boards (446/412/417). Silicon-absent
// deviations from the ALL-set are the per-demo lines below (comprehensive /
// crypto_deep / i2s_sai / gap10_*), mirroring the f401/f411 precedent.
const ALLN = [...ALL3, ...NEW3, 'f469', 'f413', 'f405', 'f405vg', 'f415']; // round-3: F469 = F429 silicon + QSPI; tier-1 r2: F413/F405 (F767 excluded: see expectFail below)
bare('adc_demo', ALLN, ['=== ADC Demo: done ===']);
bare('pwm_demo', ALLN, ['=== PWM Demo: done ===']);
bare('oled_test', ALLN, ['OLED draw done'], null, { ext_devices: DEV.oled }, null, 2000, 100000);
bare('tft_test', ALLN, ['TFT fill done'], null, { ext_devices: DEV.tft });
bare('buzzer_test', ALLN, ['Buzzer done'], null, { ext_devices: DEV.buzzer }, null, 2000, 100000);
bare('audio_play_test', ALLN, ['I2S1 TX sine 256 samples']);
bare('watchdog_demo', ALLN, ['IWDG reset detected'], null, {}, null, 1500, 200000);
bare('wwdg_demo', ALLN, ['WWDG reset detected'], null, {}, null, 1500, 200000);
bare('wwdg_window_demo', ALLN, ['WWDG reset detected'], null, {}, null, 1500, 200000);
bare('tim_capture_demo', ALLN, ['cap=', 'done'], null, {}, 'timcap');
bare('tim_deadtime_test', ALLN, ['TIM DT all PASS'], ['FAIL']);
bare('spi_flash_test', ALLN, ['SPI FLASH TEST DONE'], ['FAIL '], { ext_devices: DEV.spiflash });
bare('flash_test', ALLN, ['FLASH TEST DONE']);
bare('exti_test', ALLN, ['EXTI TEST DONE'], null, IRQ, 'exti');
bare('comprehensive_test', ['f429'], ['=== DONE ===', 'FAIL: 00000000'], ['FAILED', 'FAIL '], { ...IRQ, ext_devices: { sdio: { blocks: 4 } } });
bare('comprehensive_test', ['f469'], ['=== DONE ==='], ['FAILED', 'FAIL '], { ...IRQ, expectFail: 'firmware DEV_ID allowlist {0x413,0x423,0x431,0x419} predates F469 (0x434, model-correct)', ext_devices: { sdio: { blocks: 4 } } });
bare('comprehensive_test', ['f401', 'f411'], ['=== DONE ==='], ['FAILED', 'FAIL '], { ...IRQ, expectFail: 'absent-CRYP/HASH/CAN/DAC/SAI', ext_devices: { sdio: { blocks: 4 } } });
// F417 = F407 silicon minus SAI/LTDC/QUADSPI-in-SVD: only the SAI section
// can fail (CRYP/HASH/CAN/DAC/DCMI all present). F446 lacks CRYP/HASH/RNG;
// F412 lacks CRYP/HASH/DAC/DCMI/SAI.
bare('comprehensive_test', ['f417'], ['=== DONE ==='], ['FAILED', 'FAIL '], { ...IRQ, expectFail: 'no-SAI-silicon', ext_devices: { sdio: { blocks: 4 } } });
bare('comprehensive_test', ['f446'], ['=== DONE ==='], ['FAILED', 'FAIL '], { ...IRQ, expectFail: 'absent-CRYP/HASH/RNG', ext_devices: { sdio: { blocks: 4 } } });
bare('comprehensive_test', ['f412'], ['=== DONE ==='], ['FAILED', 'FAIL '], { ...IRQ, expectFail: 'absent-CRYP/HASH/DAC/DCMI/SAI', ext_devices: { sdio: { blocks: 4 } } });
// Tier-1 r2: F405 = F407 minus SAI (mirror f417); F767/F413 DEV_IDs
// (0x451/0x463, model-correct) predate the firmware allowlist.
bare('comprehensive_test', ['f405', 'f405vg', 'f415'], ['=== DONE ==='], ['FAILED', 'FAIL '], { ...IRQ, expectFail: 'no-SAI-silicon', ext_devices: { sdio: { blocks: 4 } } });
bare('comprehensive_test', ['f767'], ['=== DONE ==='], ['FAILED', 'FAIL '], { ...IRQ, expectFail: 'firmware DEV_ID allowlist {0x413,0x423,0x431,0x419} predates F767 (0x451, model-correct)', ext_devices: { sdio: { blocks: 4 } } });
// F767 bare-family class note (updated 2026-12-15, f7prove2 lane):
// the portable demos poll USART SR at +0x00 (F4 layout) by default;
// the F767 ST SVD carries the new layout (ISR@0x1C) so the model
// flips wb_layout and F4-layout polls hang (faithful). The eth trio
// sources honor -DUSART_NEW_LAYOUT (now passed for f767 in
// tools/build_family.mjs, like f746/f769/f756) and pass for real;
// the bare demos' own sources do not honor the define and stay
// expectFail. comprehensive_test_f767 stays expectFail on the
// firmware DEV_ID allowlist only.
bare('adc_demo', ['f767'], ['=== ADC Demo: done ==='], null, { expectFail: 'F4-layout SR poll in demo source vs F767 new-layout USART (ISR@0x1C) — faithful hang (eth trio sources honor USART_NEW_LAYOUT, bare demos do not)' });
E.push(['eth_http_f767', 'f767', 'firmware/eth_http/eth_http_f767.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
// eth_dhcp_f767/eth_test_f767 entries sit with the f769 trio below (IRQETH is defined there).
bare('comprehensive_test', ['f413'], ['=== DONE ==='], ['FAILED', 'FAIL '], { ...IRQ, expectFail: 'firmware DEV_ID allowlist {0x413,0x423,0x431,0x419} predates F413 (0x463, model-correct)', ext_devices: { sdio: { blocks: 4 } } });
bare('crypto_deep_test', ['f401', 'f411'], ['=== DONE ==='], ['FAIL '], { expectFail: 'no-CRYP-silicon' });
bare('crypto_deep_test', ['f446', 'f412'], ['=== DONE ==='], ['FAIL '], { expectFail: 'no-CRYP-silicon' });
bare('crypto_deep_test', ['f413'], ['=== DONE ==='], ['FAIL '], { expectFail: 'no-HASH-silicon (AES claimed via CRYP alias)' });
bare('i2s_sai_test', ['f401', 'f411'], ['DONE', 'FAIL: 00000000'], null, { expectFail: 'no-SAI-silicon' });
bare('i2s_sai_test', ['f412', 'f417', 'f405', 'f405vg', 'f415'], ['DONE', 'FAIL: 00000000'], null, { expectFail: 'no-SAI-silicon' });
ino('timer_test', ['bp_f401cc', 'bp_f411ce', 'nucleo_f401re', 'nucleo_f411re'], ['Timer start'], null, { expectFail: 'no-UART4-silicon' });
ino('echo_test', ['bp_f401cc', 'bp_f411ce', 'nucleo_f401re', 'nucleo_f411re'], ['Echo ready'], null, { expectFail: 'no-UART4-silicon' });
bare('crypto_deep_test', ['f429', 'f469'], ['=== DONE ===', 'PASS DT8 w3'], ['FAIL ']);
bare('crypto_deep_test', ['f417'], ['=== DONE ===', 'PASS DT8 w3'], ['FAIL ']);
bare('crypto_deep_test', ['f405', 'f405vg', 'f415'], ['=== DONE ===', 'PASS DT8 w3'], ['FAIL ']);
bare('rx_crypto_test', ALLN, ['PASS: INT CRC matches polling'], ['FAIL: CRC mismatch'], IRQ, 'rxhost');
bare('rx_interrupt_test', ALLN, ['CRC=EFE8B569'], null, IRQ, 'rxhost');
bare('test_firmware', ALLN, ['DONE'], ['FAIL']);
bare('i2s_sai_test', ['f429', 'f469', 'f413'], ['DONE', 'FAIL: 00000000'], ['FAIL ']);
// F446: SAI1/2 + I2S2ext present (ext2 claimed explicitly — see the
// f446_map_claims_i2s_ext_slots pin), but I2S3ext is not on this silicon
// (SPDIF_RX owns 0x40004000), so the ext3 section cannot pass.
bare('i2s_sai_test', ['f446'], ['DONE', 'FAIL: 00000000'], ['FAIL '], { expectFail: 'no-I2S3ext-silicon (SPDIF_RX @0x40004000)' });
bare('spi_tft_test', ALLN, ['DONE', 'FAIL: 00000000'], ['FAIL '], { ext_devices: DEV.spiflash });
bare('deep_sleep_demo', ALLN, ['WOKE FROM STOP'], null, { lowpower: true });
bare('standby_demo', ALLN, ['WOKE FROM STANDBY'], null, { lowpower: true });
bare('rtc_test', ALLN, ['RTC test done'], ['FAIL'], { ext_devices: DEV.rtc });
bare('audio_test', ALLN, ['=== Audio Test: done'], null, {}, 'wav');
bare('fpu_test', ALLN, ['FPU all PASS'], ['FAIL']);
bare('fpu_irq_test', ALLN, ['FPU IRQ all PASS'], ['FAIL'], IRQ);
bare('mpu_test', ALLN, ['MPU all PASS', 'MPU done'], ['FAIL'], IRQ);
bare('freertos_test', ['f401', 'f411', 'f429', 'f469', 'f446', 'f412', 'f417', 'f413', 'f405', 'f405vg', 'f415'], ['TIM TEST PASS'], ['FAIL'], { ...IRQ, freertos: true }, null, 3000, 100000);
// Generic blinky family builds (firmware/blinky, STACK_TOP-parameterized;
// hand-copy blinkies cover f401/f411/f429/f746/f469/f769 boards).
bare('blinky', ALLN, ['=== Blinky ===', 'tick 0 LED=ON', 'tick 1 LED=ON'], ['FAIL']);
bare('blinky', ['f767'], ['=== Blinky ==='], null, { expectFail: 'F4-layout SR poll in demo source vs F767 new-layout USART — faithful hang' });
bare('can_demo', ['f429', 'f469', 'f446', 'f412', 'f417', 'f413', 'f405', 'f405vg', 'f415'], ['=== CAN Demo: done ===']);
bare('can_test', ['f429', 'f469', 'f446', 'f412', 'f417', 'f413', 'f405', 'f405vg', 'f415'], ['CAN loopback OK'], ['CAN Test: FAIL']);
bare('can_host_rx', ['f429', 'f469', 'f446', 'f412', 'f417', 'f413', 'f405', 'f405vg', 'f415'], ['data=HELLO!!!'], null, {}, 'canhost');
bare('dac_demo', ['f429', 'f469'], ['=== DAC Demo: done ===']);
bare('dac_demo', ['f446', 'f417', 'f413', 'f405', 'f405vg', 'f415'], ['=== DAC Demo: done ===']);
bare('fsmc_test', ['f429', 'f469', 'f446', 'f412', 'f417', 'f413', 'f405', 'f405vg', 'f415'], ['=== FSMC Test: done ==='], ['FAIL'], { ext_devices: DEV.fsmc });
bare('dcmi_test', ['f429', 'f469', 'f446', 'f417', 'f405', 'f405vg', 'f415'], ['=== DCMI Test: done ==='], ['FAIL'], {}, 'dcmi');
bare('qspi_test', ['f429', 'f469', 'f446', 'f412', 'f413', 'f405', 'f405vg', 'f415'], ['QSPI Test done'], ['QSPI FAIL'], { ext_devices: DEV.qspi });
bare('gap10_sdio', ALLN, ['SDIO GAP10 OK'], ['FAIL'], { ext_devices: { sdio: { blocks: 4 } } });
bare('gap10_qspi', ALLN, ['QSPI GAP10 OK'], ['FAIL'], { ext_devices: DEV.qspi });
bare('gap10_ltdc', ['f429', 'f469'], ['LTDC GAP10 OK'], ['FAIL']);
bare('gap10_ltdc', ['f401', 'f411', 'f446', 'f412', 'f417', 'f413', 'f405', 'f405vg', 'f415'], ['LTDC GAP10 OK'], ['FAIL'], { expectFail: 'no-LTDC-silicon' });
bare('gap10_i2c', ALLN, ['I2C GAP10 ARMED'], ['FAIL']);
bare('gap10_dma', ALLN, ['DMA GAP10 OK'], ['FAIL']);
bare('gap10_dac', ['f429', 'f469', 'f446', 'f417', 'f413', 'f405', 'f405vg', 'f415'], ['DAC GAP10 OK'], ['FAIL']);
bare('gap10_dac', ['f401', 'f411', 'f412'], ['DAC GAP10 OK'], ['FAIL'], { expectFail: 'no-DAC-silicon' });
bare('ltdc_test', ['f429', 'f469'], ['LTDC pixels OK']);
E.push(['dma2d_test', 'f429', 'firmware/dma2d_test/dma2d_test_f429.bin', ['=== DMA2D Test: done ==='], ['TIMEOUT', 'FAIL '], IRQ, null, 600, 100000]);
E.push(['dma2d_test', 'f469', 'firmware/dma2d_test/dma2d_test_f469.bin', ['=== DMA2D Test: done ==='], ['TIMEOUT', 'FAIL '], IRQ, null, 600, 100000]);
E.push(['dma2d_test', 'f767', 'firmware/dma2d_test/dma2d_test_f767.bin', ['=== DMA2D Test: done ==='], ['TIMEOUT', 'FAIL '], { ...IRQ, expectFail: 'F4-layout SR poll in demo source vs F767 new-layout USART — faithful hang' }, null, 600, 100000]);
bare('ltdc_test', ['f767'], ['LTDC pixels OK'], null, { expectFail: 'F4-layout SR poll in demo source vs F767 new-layout USART — faithful hang' });
E.push(['dac_demo', 'disco_f407vg', 'firmware/dac_demo/dac_demo.bin', ['=== DAC Demo: done ==='], ['FAIL'], {}, null, 600, 100000]);
E.push(['dac_demo', 'black_f407ve', 'firmware/dac_demo/dac_demo.bin', ['=== DAC Demo: done ==='], ['FAIL'], {}, null, 600, 100000]);
E.push(['gap10_dac', 'disco_f407vg', 'firmware/gap10_dac/gap10_dac.bin', ['DAC GAP10 OK'], ['FAIL'], {}, null, 600, 100000]);
E.push(['gpio_k_test', 'f429', 'firmware/gpio_k_test/gpio_k_test_f429.bin', ['PK3=ON odr=1', 'PK3=OFF odr=0', 'GPIOK OK'], ['FAIL'], {}, null, 600, 100000]);
E.push(['gpio_k_test', 'f469', 'firmware/gpio_k_test/gpio_k_test_f469.bin', ['PK3=ON odr=1', 'PK3=OFF odr=0', 'GPIOK OK'], ['FAIL'], {}, null, 600, 100000]);
// STM32F746 (Cortex-M7 on the M4F decoder subset): bare-metal blinky on
// the Keil/ST F746 SVD map. ODR-toggle proof is in the standalone probe
// (.pw-scratch/f7_probe.mjs in the F7 worktree) — runOne cannot sample
// intermediate ODR states, only end markers via post.
E.push(['blinky_f746', 'f746', 'firmware/blinky_f746/blinky_f746.bin', ['=== Blinky F746 ===', 'tick 0 LED=ON', 'tick 0 LED=OFF', 'tick 3 LED=OFF', 'Blinky F746 done'], ['FAIL'], {}, null, 600, 100000]);

E.push(['blinky_f103', 'f103', 'firmware/blinky_f103/blinky_f103.bin', ['=== Blinky F103 ===', 'tick 0 LED=ON', 'tick 2 LED=OFF'], ['FAIL'], {}, null, 600, 100000]);
E.push(['blinky_wb55', 'wb55', 'firmware/blinky_wb55/blinky_wb55.bin', ['=== Blinky WB55 ===', 'tick 0 LED=ON', 'tick 2 LED=OFF'], ['FAIL'], {}, null, 600, 100000]);
E.push(['blinky_g474', 'g474', 'firmware/blinky_g474/blinky_g474.bin', ['=== Blinky G474 ===', 'tick 0 LED=ON', 'tick 2 LED=OFF'], ['FAIL'], {}, null, 600, 100000]);
E.push(['blinky_f207', 'f207', 'firmware/blinky_f207/blinky_f207.bin', ['=== Blinky F207 ===', 'tick 0 LED=ON', 'tick 2 LED=OFF'], ['FAIL'], {}, null, 600, 100000]);
E.push(['blinky_l476', 'l476', 'firmware/blinky_l476/blinky_l476.bin', ['=== Blinky L476 ===', 'tick 0 LED=ON', 'tick 2 LED=OFF'], ['FAIL'], {}, null, 600, 100000]);
E.push(['blinky_f303', 'f303', 'firmware/blinky_f303/blinky_f303.bin', ['=== Blinky F303 ===', 'tick 0 LED=ON', 'tick 2 LED=OFF'], ['FAIL'], {}, null, 600, 100000]);
E.push(['blinky_h743', 'h743', 'firmware/blinky_h743/blinky_h743.bin', ['=== Blinky H743 ===', 'tick 0 LED=ON', 'tick 0 LED=OFF'], ['FAIL'], { extra_ram: [{ addr: 0x24000000, size: 0x80000 }] }, null, 600, 100000]);
// Variants round-3 blinkies (hand-copies; banners/LEDs per board docs).
E.push(['blinky_f469', 'f469', 'firmware/blinky_f469/blinky_f469.bin', ['=== Blinky F469 ===', 'tick 0 LED=ON', 'tick 0 LED=OFF', 'tick 3 LED=OFF', 'Blinky F469 done'], ['FAIL'], {}, null, 600, 100000]);
E.push(['blinky_f769', 'f769', 'firmware/blinky_f769/blinky_f769.bin', ['=== Blinky F769 ===', 'tick 0 LED=ON', 'tick 0 LED=OFF', 'tick 3 LED=OFF', 'Blinky F769 done'], ['FAIL'], {}, null, 600, 100000]);
// FPU guest proof (wave-3, f7prove3): one hand-copy bin (USART1
// new-layout, F756 sizes) on all four F7 maps — exact-bit VFPv4-SP
// add/sub/mul/div/sqrt/FMA/cvt checks.
for (const fb of ['f767', 'f756', 'f765', 'f769']) {
    E.push(['fpu_f7test', fb, 'firmware/fpu_f7/fpu_f7.bin', ['FADD OK', 'FSUB OK', 'FMUL OK', 'FDIV OK', 'FSQRT OK', 'FFMA OK', 'FCVT OK', 'FPU F7 PASS'], ['FAIL', ' BAD'], {}, null, 600, 100000]);
}
E.push(['blinky_h742', 'h742', 'firmware/blinky_h742/blinky_h742.bin', ['=== Blinky H742 ===', 'tick 0 LED=ON', 'tick 0 LED=OFF'], ['FAIL'], { extra_ram: [{ addr: 0x24000000, size: 0x80000 }] }, null, 600, 100000]);
E.push(['blinky_h750', 'h750', 'firmware/blinky_h750/blinky_h750.bin', ['=== Blinky H750 ===', 'tick 0 LED=ON', 'tick 0 LED=OFF'], ['FAIL'], { extra_ram: [{ addr: 0x24000000, size: 0x80000 }] }, null, 600, 100000]);
E.push(['blinky_g491', 'g491', 'firmware/blinky_g491/blinky_g491.bin', ['=== Blinky G491 ===', 'tick 0 LED=ON', 'tick 2 LED=OFF'], ['FAIL'], {}, null, 600, 100000]);
E.push(['fpdp_h743', 'h743', 'firmware/fpdp_h743/fpdp_h743.bin', ['DPOK'], null, { extra_ram: [{ addr: 0x24000000, size: 0x80000 }], fpDp: true }, null, 600, 100000]);
// H742/H750 DP twins (same USART3/GPIO seats as blinky_h743; H750 link
// FLASH 128K). Entry names fpdp_h742/fpdp_h750.
E.push(['fpdp_h742', 'h742', 'firmware/fpdp_h742/fpdp_h742.bin', ['DPOK'], null, { extra_ram: [{ addr: 0x24000000, size: 0x80000 }], fpDp: true }, null, 600, 100000]);
E.push(['fpdp_h750', 'h750', 'firmware/fpdp_h750/fpdp_h750.bin', ['DPOK'], null, { extra_ram: [{ addr: 0x24000000, size: 0x80000 }], fpDp: true }, null, 600, 100000]);
bare('usb_cdc_test', ['f401', 'f411', 'f429', 'f469', 'f446', 'f412', 'f417', 'f413', 'f405', 'f405vg', 'f415'], ['USB enum done', 'USB echo OK', 'USB done'], ['USB FAIL', 'USBHOST FAIL'], {}, 'usb', 1500, 50000);
// USB HID/MSC family builds (usbhid/usbmsc host scripts above). F767 is
// the faithful-hang class (F4-layout USART poll vs new-layout ISR@0x1C).
bare('usb_hid_test', ALLN, ['USB enum done', 'USB hid done'], ['USB FAIL', 'USBHOST FAIL'], {}, 'usbhid', 3000, 100000); // reports pace at 2M guest idle polls (~60M inst) each
bare('usb_hid_test', ['f767'], ['USB enum done'], null, { expectFail: 'F4-layout SR poll in demo source vs F767 new-layout USART — faithful hang' }, 'usbhid', 1500, 50000);
bare('usb_msc_test', ALLN, ['USB enum done', 'USB msc done'], ['USB FAIL', 'USBHOST FAIL'], {}, 'usbmsc', 1500, 50000);
bare('usb_msc_test', ['f767'], ['USB enum done'], null, { expectFail: 'F4-layout SR poll in demo source vs F767 new-layout USART — faithful hang' }, 'usbmsc', 1500, 50000);
// F429 Ethernet (netsim backend; same ARP/DHCP/TCP/HTTP coverage as the
// gateway runs). eth_http runs polling (no IRQs); the rest use irq_eth.
E.push(['eth_http_f429', 'f429', 'firmware/eth_http/eth_http_f429.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
E.push(['eth_http_f469', 'f469', 'firmware/eth_http/eth_http_f469.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
const IRQETH = { enable_irqs: true, irq_eth: true };
const IRQETHLP = { enable_irqs: true, irq_eth: true, lowpower: true };
E.push(['eth_dhcp_f429', 'f429', 'firmware/eth_dhcp/eth_dhcp_f429.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_dhcp_f469', 'f469', 'firmware/eth_dhcp/eth_dhcp_f469.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_test_f429', 'f429', 'firmware/eth_test/eth_test_f429.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
E.push(['eth_test_f469', 'f469', 'firmware/eth_test/eth_test_f469.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
// F746 Ethernet (same MAC/DMA bases + offsets as F407/F429 in the SVD;
// eth_http runs polling via the emulator's name heuristic, the rest IRQ).
E.push(['eth_http_f746', 'f746', 'firmware/eth_http/eth_http_f746.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
E.push(['eth_http_f769', 'f769', 'firmware/eth_http/eth_http_f769.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
E.push(['eth_dhcp_f746', 'f746', 'firmware/eth_dhcp/eth_dhcp_f746.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_dhcp_f769', 'f769', 'firmware/eth_dhcp/eth_dhcp_f769.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_test_f746', 'f746', 'firmware/eth_test/eth_test_f746.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
E.push(['eth_test_f769', 'f769', 'firmware/eth_test/eth_test_f769.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
E.push(['eth_dhcp_f767', 'f767', 'firmware/eth_dhcp/eth_dhcp_f767.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_test_f767', 'f767', 'firmware/eth_test/eth_test_f767.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
const FEAT_MARKERS = ['PHY link OK', 'PHY AN restart OK', 'PHY force OK', 'PHY media RMII OK', 'PHY media MII OK', 'CSUM TX insert OK', 'CSUM RX IPHCE OK', 'CSUM RX PCE OK', 'MCAST PM OK', 'MCAST BFD OK', 'MCAST OK', 'VLAN OK', 'VLAN INV OK', 'PTP target OK', 'PTP drift OK', 'PTP snap gate OK', 'PTP TX snap OK', 'PTP RX snap OK', 'WOL OK', 'WOL filter OK', 'WIRE RATE OK', 'COLLIDE OK', 'COLLIDE DROP OK', 'RX RATE OK', 'DEFER OK', 'DEFER DROP OK', 'LINK DOWN OK', 'LINK UP OK', 'PPS window done', 'WOKE BY WOL', 'SARC OK', 'SARC OFF OK', 'FEF DROP OK', 'IPCO OFF OK', 'PAUSE TERM OK', 'PAUSE PWTS OK', 'PAUSE STALL OK', 'PAUSE UPFD OK', 'PAUSE PCF00 OK', 'PAUSE PCF11 OK', 'PAUSE PCF11 PAM OK', 'PAUSE PCF10 OK', 'PAUSE FCB OK', 'PAUSE TX OK', 'PAUSE ZQPD OK', 'MMC COUNT OK', 'MMC CR OK', 'MMC ROR OK', 'MACSR TSTS OK', 'DMASR TSTS OK', 'RBUS OK', 'RBUS CLEAR OK', 'MFC OK', 'ROS OK', 'ROS CLEAR OK', 'MFC DRAIN OK', 'JABBER OK', 'JABBER WD OK', 'HPF STRICT OK', 'HPF OR OK', 'SAF SELF OK', 'SAF DROP OK', 'SAIF INV OK', 'RA OFF OK', 'RA OK', 'FEAT Test: done'];
// PPS scope probe: 200k inst at 32768 Hz (edge per ~5041 inst) ~= 39.
const FEAT_PPS_POST = (b) => { const n = b.eth_pps_count(); return (n >= 20 && n <= 60) ? null : ('pps_count=' + n); };
const IRQETH_LAYOUT = { rxDesc: 0x20000050, rxBuf: 0x2000005c, rxStride: 1536, rxDescs: 1 };
const IRQETHADV = { enable_irqs: true, irq_eth: true, lowpower: true, eth: { rxDesc: 0x20000c40, rxBuf: 0x2000060c, rxStride: 1536, rxDescs: 1 } };
const ADV_MARKERS = ['RST OK', 'RTO OK', 'MSS OK', 'WINDOW OK', 'FRAG OK', 'ICMPERR OK', 'DHCPNAK OK', 'DHCPRENEW OK', 'IGMP OK', 'ND OK', 'LLDP OK', 'STP OK', 'ADV Test: done'];
E.push(['eth_adv', 'disco_f407vg', 'firmware/eth_adv/eth_adv.bin', ADV_MARKERS, ['FAIL', 'TIMEOUT'], IRQETHADV, 'netsim', 6000, 20000]);
E.push(['eth_adv_f429', 'f429', 'firmware/eth_adv/eth_adv_f429.bin', ADV_MARKERS, ['FAIL', 'TIMEOUT'], IRQETHADV, 'netsim', 6000, 20000]);
E.push(['eth_adv_f469', 'f469', 'firmware/eth_adv/eth_adv_f469.bin', ADV_MARKERS, ['FAIL', 'TIMEOUT'], IRQETHADV, 'netsim', 6000, 20000]);
const IRQETHFEAT = { enable_irqs: true, irq_eth: true, lowpower: true, eth: { rxDesc: 0x20000630, rxBuf: 0x20000668, rxStride: 1536, rxDescs: 1 } };
E.push(['eth_feat_test', 'disco_f407vg', 'firmware/eth_feat_test/eth_feat_test.bin', FEAT_MARKERS, ['FAIL', 'TIMEOUT'], IRQETHFEAT, 'netsim', 6000, 20000, FEAT_PPS_POST]);
E.push(['eth_feat_test_f429', 'f429', 'firmware/eth_feat_test/eth_feat_test_f429.bin', FEAT_MARKERS, ['FAIL', 'TIMEOUT'], IRQETHFEAT, 'netsim', 6000, 20000, FEAT_PPS_POST]);
E.push(['eth_feat_test_f469', 'f469', 'firmware/eth_feat_test/eth_feat_test_f469.bin', FEAT_MARKERS, ['FAIL', 'TIMEOUT'], IRQETHFEAT, 'netsim', 6000, 20000, FEAT_PPS_POST]);
E.push(['eth_pins_test', 'f429', 'firmware/eth_pins_test/eth_pins_test_f429.bin', ['PINS AF OK', 'PINS TX OK', 'PINS RX OK', 'PINS COL OK', 'PINS COL DROP OK', 'PINS IDLE OK', 'PINS ALL PASS'], ['FAIL'], IRQETH, 'netsim', 1200, 100000]);
E.push(['eth_pins_test', 'f469', 'firmware/eth_pins_test/eth_pins_test_f469.bin', ['PINS AF OK', 'PINS TX OK', 'PINS RX OK', 'PINS COL OK', 'PINS COL DROP OK', 'PINS IDLE OK', 'PINS ALL PASS'], ['FAIL'], IRQETH, 'netsim', 1200, 100000]);
E.push(['lwip_demo_f429', 'f429', 'firmware/lwip_demo/lwip_demo_f429.bin', ['LWIP init OK', 'LWIP DNS 093.184.216.034', 'LWIP TCP echo OK', 'LWIP TCP server OK', 'LWIP SELECT OK', 'LWIP UDP echo OK', 'LWIP ERR OK', 'LWIP DEMO DONE'], ['FAIL'], IRQETH, 'netsim', 1200, 200000]);
E.push(['lwip_demo_f469', 'f469', 'firmware/lwip_demo/lwip_demo_f469.bin', ['LWIP init OK', 'LWIP DNS 093.184.216.034', 'LWIP TCP echo OK', 'LWIP TCP server OK', 'LWIP SELECT OK', 'LWIP UDP echo OK', 'LWIP ERR OK', 'LWIP DEMO DONE'], ['FAIL'], IRQETH, 'netsim', 1200, 200000]);
E.push(['eth_irq_test_f429', 'f429', 'firmware/eth_irq_test/eth_irq_test_f429.bin', ['ETH IRQ Test: done'], ['TIMEOUT'], { ...IRQETH, eth: IRQETH_LAYOUT }, 'netsim', 600, 100000]);
E.push(['eth_irq_test_f469', 'f469', 'firmware/eth_irq_test/eth_irq_test_f469.bin', ['ETH IRQ Test: done'], ['TIMEOUT'], { ...IRQETH, eth: IRQETH_LAYOUT }, 'netsim', 600, 100000]);
// F417 ETH: family builds; SRAM layouts nm-verified identical to the F429
// builds (rx_desc/tx_desc/eth_irq_flag all match), so the same driver
// opts apply unchanged.
E.push(['eth_http_f417', 'f417', 'firmware/eth_http/eth_http_f417.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
E.push(['eth_dhcp_f417', 'f417', 'firmware/eth_dhcp/eth_dhcp_f417.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_test_f417', 'f417', 'firmware/eth_test/eth_test_f417.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
E.push(['eth_irq_test_f417', 'f417', 'firmware/eth_irq_test/eth_irq_test_f417.bin', ['ETH IRQ Test: done'], ['TIMEOUT'], { ...IRQETH, eth: IRQETH_LAYOUT }, 'netsim', 600, 100000]);
E.push(['eth_adv_f417', 'f417', 'firmware/eth_adv/eth_adv_f417.bin', ADV_MARKERS, ['FAIL', 'TIMEOUT'], IRQETHADV, 'netsim', 6000, 20000]);
E.push(['eth_feat_test_f417', 'f417', 'firmware/eth_feat_test/eth_feat_test_f417.bin', FEAT_MARKERS, ['FAIL', 'TIMEOUT'], IRQETHFEAT, 'netsim', 6000, 20000, FEAT_PPS_POST]);
E.push(['lwip_demo_f417', 'f417', 'firmware/lwip_demo/lwip_demo_f417.bin', ['LWIP init OK', 'LWIP DNS 093.184.216.034', 'LWIP TCP echo OK', 'LWIP TCP server OK', 'LWIP SELECT OK', 'LWIP UDP echo OK', 'LWIP ERR OK', 'LWIP DEMO DONE'], ['FAIL'], IRQETH, 'netsim', 1200, 200000]);
E.push(['eth_pins_test_f417', 'f417', 'firmware/eth_pins_test/eth_pins_test_f417.bin', ['PINS AF OK', 'PINS TX OK', 'PINS RX OK', 'PINS COL OK', 'PINS COL DROP OK', 'PINS IDLE OK', 'PINS ALL PASS'], ['FAIL'], IRQETH, 'netsim', 1200, 100000]);
E.push(['gpio_k_test_f417', 'f417', 'firmware/gpio_k_test/gpio_k_test_f417.bin', ['PK3=ON odr=1', 'PK3=OFF odr=0', 'GPIOK OK'], ['FAIL'], {}, null, 600, 100000]);
// Tier-1 r2 ETH: F767 (F746-class seats) + F405 (F407 seats); family
// builds share the F429/F417 SRAM layouts (nm-verified identical
// rx_desc/tx_desc/eth_irq_flag), so the same driver opts apply.
E.push(['eth_http_f405', 'f405', 'firmware/eth_http/eth_http_f405.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
E.push(['eth_dhcp_f405', 'f405', 'firmware/eth_dhcp/eth_dhcp_f405.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_test_f405', 'f405', 'firmware/eth_test/eth_test_f405.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
E.push(['eth_irq_test_f405', 'f405', 'firmware/eth_irq_test/eth_irq_test_f405.bin', ['ETH IRQ Test: done'], ['TIMEOUT'], { ...IRQETH, eth: IRQETH_LAYOUT }, 'netsim', 600, 100000]);
E.push(['eth_adv_f405', 'f405', 'firmware/eth_adv/eth_adv_f405.bin', ADV_MARKERS, ['FAIL', 'TIMEOUT'], IRQETHADV, 'netsim', 6000, 20000]);
E.push(['eth_feat_test_f405', 'f405', 'firmware/eth_feat_test/eth_feat_test_f405.bin', FEAT_MARKERS, ['FAIL', 'TIMEOUT'], IRQETHFEAT, 'netsim', 6000, 20000, FEAT_PPS_POST]);
// Variants round-5 Ethernet trios (2026-12-14): f756 mirrors the
// f746 trio (polling http + irq dhcp/test, USART_NEW_LAYOUT builds);
// f405vg/f415 mirror the f405 trio. adv/feat/lwip/irq_test stay
// f405-only for the new boards (layout-dependent presets unwired).
E.push(['eth_http_f756', 'f756', 'firmware/eth_http/eth_http_f756.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
E.push(['eth_dhcp_f756', 'f756', 'firmware/eth_dhcp/eth_dhcp_f756.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_test_f756', 'f756', 'firmware/eth_test/eth_test_f756.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
// F765 Ethernet trio (wave-3, f7prove3): f767-seat family builds
// (USART_NEW_LAYOUT via build_family f765 fam).
E.push(['eth_http_f765', 'f765', 'firmware/eth_http/eth_http_f765.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
E.push(['eth_dhcp_f765', 'f765', 'firmware/eth_dhcp/eth_dhcp_f765.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_test_f765', 'f765', 'firmware/eth_test/eth_test_f765.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
// H742/H750 Ethernet trios (2026-12-15): f746-seat builds (USART_NEW_LAYOUT;
// build_family fams h742/h750). H750 ETH is the merged SVD block (Mac+DMA
// fallback claim, pin h750_eth_merged_block_claims_mac_and_dma); same opts.
E.push(['eth_http_h742', 'h742', 'firmware/eth_http/eth_http_h742.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
E.push(['eth_dhcp_h742', 'h742', 'firmware/eth_dhcp/eth_dhcp_h742.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_test_h742', 'h742', 'firmware/eth_test/eth_test_h742.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
E.push(['eth_http_h750', 'h750', 'firmware/eth_http/eth_http_h750.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
E.push(['eth_dhcp_h750', 'h750', 'firmware/eth_dhcp/eth_dhcp_h750.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_test_h750', 'h750', 'firmware/eth_test/eth_test_h750.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
E.push(['eth_http_f405vg', 'f405vg', 'firmware/eth_http/eth_http_f405vg.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
E.push(['eth_dhcp_f405vg', 'f405vg', 'firmware/eth_dhcp/eth_dhcp_f405vg.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_test_f405vg', 'f405vg', 'firmware/eth_test/eth_test_f405vg.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
E.push(['eth_http_f415og', 'f415', 'firmware/eth_http/eth_http_f415.bin', ['TCP connected'], ['TCP fail'], {}, 'netsim', 600, 100000]);
E.push(['eth_dhcp_f415og', 'f415', 'firmware/eth_dhcp/eth_dhcp_f415.bin', ['=== DHCP SUCCESS ==='], null, IRQETH, 'netsim', 600, 100000]);
E.push(['eth_test_f415og', 'f415', 'firmware/eth_test/eth_test_f415.bin', ['ETH Test: done', 'ICMP reply OK', 'ICMP RX reply sent', 'DNS IP=093.184.216.034', 'UDP echo OK'], ['TIMEOUT!'], IRQETH, 'netsim', 900, 200000]);
E.push(['lwip_demo_f405', 'f405', 'firmware/lwip_demo/lwip_demo_f405.bin', ['LWIP init OK', 'LWIP DNS 093.184.216.034', 'LWIP TCP echo OK', 'LWIP TCP server OK', 'LWIP SELECT OK', 'LWIP UDP echo OK', 'LWIP ERR OK', 'LWIP DEMO DONE'], ['FAIL'], IRQETH, 'netsim', 1200, 200000]);
E.push(['eth_pins_test_f405', 'f405', 'firmware/eth_pins_test/eth_pins_test_f405.bin', ['PINS AF OK', 'PINS TX OK', 'PINS RX OK', 'PINS COL OK', 'PINS COL DROP OK', 'PINS IDLE OK', 'PINS ALL PASS'], ['FAIL'], IRQETH, 'netsim', 1200, 100000]);
ino('blink_serial', ['disco_f429zi'], ['Hello from UART4!']);
const UART4KEYS = ['disco_f407vg', 'disco_f429zi', 'black_f407ve', 'black_f407ze'];
const HASHKEYS = ['disco_f407vg', 'disco_f429zi', 'black_f407ve', 'black_f407ze'];
ino('timer_test', UART4KEYS, ['Timer start']);
ino('echo_test', UART4KEYS, ['Echo ready', 'hello'], null, { ...IRQ, uart_addr: 0x40004C00 }, 'echo');
ino('hal_test', AKEYS, ['HAL INIT OK', 'SYSTICK OK']);
ino('edge_test', AKEYS, ['=== DONE ===', 'FAIL: 00000000'], null, { ...IRQ, ext_devices: DEV.edge });
ino('periph_test', AKEYS, ['=== DONE ===', 'FAIL: 0'], null, { ...IRQ, ext_devices: DEV.eeprom });
ino('crypto_test', HASHKEYS, ['=== DONE ===', 'FAIL: 00000000']);
ino('arduino_test', AKEYS, ['ARDUINO OK']);

const filters = process.argv.slice(2);
let pass = 0, fail = 0;
const failed = [];
const runOne = async (demo, boardKey, bin, markers, anti, opts, script, iters, step, post) => {
    const label = `${demo}/${boardKey}`;
    if (filters.length && !filters.some((f) => label.includes(f))) return 'skip';
    let fw;
    try { fw = new Uint8Array(readFileSync(new URL('../' + bin, import.meta.url))); }
    catch { console.log(`[${label}] MISSING ${bin}`); fail++; failed.push(label + ' missing'); return 'fail'; }
    const B = BOARDS[boardKey] || ABOARDS[boardKey];
    const netsim = script === 'netsim' ? createNetSim({}) : null;
    const emu = await createEmulator({
        firmware: fw, bindings, svdXml: svdFor(B.svd), svdFile: B.svd + '.svd', wasmInit: wasmBytes,
        flash_size: B.flash, ram_size: B.ram, ...(B.extraRam ? { extra_ram: B.extraRam } : {}), ...opts,
        tb: process.env.TB === '1',
        ...(netsim ? { onTx: (frame) => { for (const r of netsim.onTx(frame)) emu.injectFrame(r); } } : {}),
    });
    if (script === 'wav') bindings.audio_load_wav(makeWav());
    if (script === 'dcmi') bindings.dcmi_feed_frame(2, 2, DCMI_SMALL);
    let uart = '', fed2 = false, fed3 = false, raised = 0, raising = false, echoed = false, collideDone = 0, linkDown = false, linkUp = false, usb = null;
    let ok = false;
    for (let i = 0; i < iters; i++) {
        emu.step(Number(process.env.STEP) || step);
        uart += emu.drainUart();
        if (script === 'exti') {
            if (!raising && uart.includes('waiting for PA0 rising edge')) {
                raising = true; bindings.gpio_set_input(0, 0, true); raised++;
            } else if (raising && raised === 1 && uart.includes('waiting for PA0 2nd edge')) {
                bindings.gpio_set_input(0, 0, false); emu.step(1000);
                bindings.gpio_set_input(0, 0, true); raised++;
            }
        } else if (script === 'timcap') {
            if (i % 2 === 0) emu.timInjectCapture('TIM3', 0);
        } else if (script === 'canhost') {
            if (uart.includes('CAN RX ready')) emu.canInject(0x123, 8, new Uint8Array([72, 69, 76, 76, 79, 33, 33, 33]));
        } else if (script === 'echo') {
            if (!echoed && uart.includes('Echo ready')) { echoed = true; emu.sendUart('hello'); }
        } else if (script === 'rxhost') {
            if (!echoed && (uart.includes('Sending') || uart.includes('RX-INT-TEST'))) { echoed = true; emu.sendUart('Hello\n'); }
        } else if (script === 'dcmi') {
            if (uart.includes('PHASE2') && !fed2) { fed2 = true; bindings.dcmi_feed_frame(8, 4, DCMI_BIG); }
            if (uart.includes('DCMI ovr OK') && !fed3) { fed3 = true; bindings.dcmi_feed_frame(8, 4, DCMI_BIG); }
        } else if (script === 'usb' || script === 'usbhid' || script === 'usbmsc') {
            // USB host play (mirrors site/test_usb.mjs): reset -> enum ->
            // setup exchanges -> line coding -> 2x bulk echo. Mismatches
            // append USBHOST FAIL (an anti-marker), since runOne can only
            // fail entries via markers. usbhid/usbmsc replay the FE-spec
            // sequences (enum -> HID protocol/idle + STALL round-trip +
            // 3 reports; enum -> GET_MAX_LUN -> BOT TUR/INQUIRY/SENSE/
            // CAPACITY/READ(10)) against the guest's own handlers.
            if (!usb) {
                const cbw = (tag, len, flags, cdb) => {
                    const b = [0x55,0x53,0x42,0x43, tag&255,(tag>>8)&255,(tag>>16)&255,(tag>>24)&255,
                               len&255,(len>>8)&255,(len>>16)&255,(len>>24)&255, flags, 0, cdb.length, ...cdb];
                    while (b.length < 31) b.push(0);
                    return b;
                };
                const enumOps = (devC, cfgC, extra) => [
                    { t: 'setup', d: [0x80,0x06,0x00,0x01,0x00,0x00,0x40,0x00], c: devC },
                    { t: 'status' },
                    { t: 'setup', d: [0x80,0x06,0x00,0x02,0x00,0x00,0xFF,0x00], c: cfgC },
                    { t: 'status' },
                    { t: 'setup', d: [0x80,0x06,0x00,0x03,0x00,0x00,0xFF,0x00], c: 'lang' },
                    { t: 'status' },
                    { t: 'setup', d: [0x00,0x05,0x05,0x00,0x00,0x00,0x00,0x00], c: 'zlp' },
                    { t: 'setup', d: [0x00,0x09,0x01,0x00,0x00,0x00,0x00,0x00], c: 'zlp' },
                    ...extra,
                ];
                const ops = script === 'usbhid' ? enumOps('devhid', 'hidcfg', [
                    { t: 'setup', d: [0x21,0x03,0x01,0x00,0x01,0x00,0x00,0x00], c: 'zlp' },
                    { t: 'setup', d: [0xA1,0x03,0x00,0x00,0x01,0x00,0x01,0x00], c: 'byte1' },
                    { t: 'status' },
                    { t: 'setup', d: [0x21,0x0A,0x00,0x00,0x01,0x00,0x00,0x00], c: 'zlp' },
                    { t: 'setup', d: [0xA1,0x0A,0x00,0x00,0x01,0x00,0x01,0x00], c: 'byte0' },
                    { t: 'status' },
                    { t: 'stall', d: [0x80,0x06,0x09,0x03,0x00,0x00,0x40,0x00] }, // GET_DESCRIPTOR str9 (wValue=0x0309)
                    { t: 'take', ep: 1, c: 'rep' },
                    { t: 'take', ep: 1, c: 'rep' },
                    { t: 'take', ep: 1, c: 'rep' },
                ]) : script === 'usbmsc' ? enumOps('devmsc', 'msccfg', [
                    { t: 'setup', d: [0xA1,0xFE,0x00,0x00,0x00,0x00,0x01,0x00], c: 'byte0' },
                    { t: 'status' },
                    { t: 'out', ep: 1, d: cbw(1, 0, 0, [0x00]) },
                    { t: 'take', ep: 1, c: 'csw', tag: 1 },
                    { t: 'out', ep: 1, d: cbw(2, 36, 0x80, [0x12,0,0,0,36,0]) },
                    { t: 'take', ep: 1, c: 'inq' },
                    { t: 'take', ep: 1, c: 'csw', tag: 2 },
                    { t: 'out', ep: 1, d: cbw(3, 18, 0x80, [0x03,0,0,0,18,0]) },
                    { t: 'take', ep: 1, c: 'sense' },
                    { t: 'take', ep: 1, c: 'csw', tag: 3 },
                    { t: 'out', ep: 1, d: cbw(4, 8, 0x80, [0x25,0,0,0,0,0,0,0,8,0]) },
                    { t: 'take', ep: 1, c: 'cap' },
                    { t: 'take', ep: 1, c: 'csw', tag: 4 },
                    { t: 'out', ep: 1, d: cbw(5, 1024, 0x80, [0x28,0,0,0,0,0,0,0,2,0]) },
                    { t: 'take', ep: 1, c: 'rddat' },
                    { t: 'take', ep: 1, c: 'csw', tag: 5 },
                ]) : [
                    { t: 'setup', d: [0x80,0x06,0x00,0x01,0x00,0x00,0x40,0x00], c: 'dev' },
                    { t: 'status' },
                    { t: 'setup', d: [0x80,0x06,0x00,0x02,0x00,0x00,0xFF,0x00], c: 'cfg' },
                    { t: 'status' },
                    { t: 'setup', d: [0x80,0x06,0x00,0x03,0x00,0x00,0xFF,0x00], c: 'lang' },
                    { t: 'status' },
                    { t: 'setup', d: [0x00,0x05,0x05,0x00,0x00,0x00,0x00,0x00], c: 'zlp' },
                    { t: 'setup', d: [0x00,0x09,0x01,0x00,0x00,0x00,0x00,0x00], c: 'zlp' },
                    { t: 'setup', d: [0x21,0x22,0x03,0x00,0x00,0x00,0x00,0x00], c: 'zlp' },
                    { t: 'setup', d: [0x21,0x20,0,0,7,0,0,0] },
                    { t: 'out', ep: 0, d: [0x00,0xC2,0x01,0x00,0x00,0x00,0x08] },
                    { t: 'take', ep: 0, c: 'zlp' },
                    { t: 'out', ep: 1, d: [72,101,108,108,111,85,83,66] },
                    { t: 'take', ep: 1, c: 'echo1' },
                    { t: 'out', ep: 1, d: [87,111,114,108,100,33,33,33] },
                    { t: 'take', ep: 1, c: 'echo2' },
                ];
                usb = { phase: -2, op: 0, wait: 0, ops };
            }
            const ufail = (m) => { uart += '\n[USBHOST FAIL ' + m + ']'; usb.phase = 99; };
            const ueq = (a, b) => a.length === b.length && a.every((v, i) => v === b[i]);
            if (usb.phase === -2) {
                if (uart.includes('USB init done')) { bindings.usb_reset(); usb.phase = -1; }
            } else if (usb.phase === -1) {
                if (uart.includes('USBRST')) { bindings.usb_enumerated(); usb.phase = 0; }
            } else if (usb.phase === 0 && usb.op < usb.ops.length) {
                // The first SETUP must wait until the firmware has
                // processed enum-done (test_usb.mjs waitFor('ENUMDNE'));
                // firing early desyncs its EP0 state machine.
                if (usb.op === 0 && !uart.includes('ENUMDNE')) {
                    /* wait */
                } else {
                const op = usb.ops[usb.op];
                if (op.t === 'setup') {
                    bindings.usb_inject_setup(Uint8Array.from(op.d));
                    // The line-coding setup has no IN stage (OUT follows).
                    if (op.c) { usb.phase = 1; usb.wait = 0; }
                    else { usb.op++; usb.phase = 0; }
                } else if (op.t === 'stall') {
                    bindings.usb_inject_setup(Uint8Array.from(op.d));
                    usb.phase = 3; usb.wait = 0; usb.stalled = false;
                } else if (op.t === 'out') {
                    bindings.usb_inject_out(op.ep, Uint8Array.from(op.d));
                    usb.op++;
                } else if (op.t === 'status') {
                    bindings.usb_inject_out(0, new Uint8Array(0));
                    usb.phase = 2; usb.wait = 0;
                } else if (op.t === 'take') {
                    usb.phase = 1; usb.wait = 0;
                }
                }
            } else if (usb.phase === 1 || usb.phase === 2) {
                // Take-wait (1, after setup) or status drain (2, N steps).
                const op = usb.ops[usb.op];
                if (usb.phase === 2) {
                    if (++usb.wait > 200) { usb.op++; usb.phase = 0; }
                } else {
                    const ep = op.t === 'take' ? op.ep : 0;
                    const st = bindings.usb_in_status(ep);
                    if (st === 2) ufail('STALL ep' + ep);
                    else if (st === 1) {
                        const blob = Array.from(bindings.usb_take_in(ep));
                        const c = op.c;
                        if (c === 'dev' && !ueq(blob.slice(0, 18), [18,1,0,2,2,0,0,64,0x83,4,0x40,0x57,0,2,1,2,3,1])) ufail('device desc');
                        else if (c === 'devhid' && !ueq(blob.slice(0, 18), [18,1,0,2,0,0,0,64,0x83,4,0x10,0x57,0,2,1,2,3,1])) ufail('hid device desc');
                        else if (c === 'devmsc' && !ueq(blob.slice(0, 18), [18,1,0,2,0,0,0,64,0x83,4,0x20,0x57,0,2,1,2,3,1])) ufail('msc device desc');
                        else if (c === 'cfg' && !(blob[1] === 2 && (blob[2] | (blob[3] << 8)) === 67 && blob.length === 67 && blob[4] === 2)) ufail('config desc');
                        else if (c === 'hidcfg' && !(blob[1] === 2 && (blob[2] | (blob[3] << 8)) === 34 && blob.length === 34 && blob[4] === 1)) ufail('hid config desc');
                        else if (c === 'msccfg' && !(blob[1] === 2 && (blob[2] | (blob[3] << 8)) === 32 && blob.length === 32 && blob[4] === 1)) ufail('msc config desc');
                        else if (c === 'lang' && !ueq(blob.slice(0, 4), [4,3,9,4])) ufail('lang');
                        else if (c === 'zlp' && blob.length !== 0) ufail('expected ZLP got ' + blob.length);
                        else if (c === 'echo1' && !ueq(blob, [72,101,108,108,111,85,83,66])) ufail('echo1');
                        else if (c === 'echo2' && !ueq(blob, [87,111,114,108,100,33,33,33])) ufail('echo2');
                        else if (c === 'byte0' && !(blob.length === 1 && blob[0] === 0)) ufail('expected [0] got ' + JSON.stringify(blob));
                        else if (c === 'byte1' && !(blob.length === 1 && blob[0] === 1)) ufail('expected [1] got ' + JSON.stringify(blob));
                        else if (c === 'rep' && blob.length !== 8) ufail('hid report len ' + blob.length);
                        else if (c === 'inq' && !(blob.length === 36 && blob[0] === 0)) ufail('inq len/first ' + blob.length + '/' + blob[0]);
                        else if (c === 'sense' && !(blob.length === 18 && blob[0] === 0x70)) ufail('sense len/first ' + blob.length + '/' + blob[0]);
                        else if (c === 'cap' && blob.length !== 8) ufail('cap len ' + blob.length);
                        else if (c === 'rddat' && !(blob.length === 1024 && blob[0] === 0 && blob[1] === 1 && blob[512] === 1 && blob[513] === 2)) ufail('read data len/pattern ' + blob.length);
                        else if (c === 'csw' && !(blob.length === 13 && blob[0] === 0x55 && blob[1] === 0x53 && blob[2] === 0x42 && blob[3] === 0x53 &&
                            (blob[4] | (blob[5] << 8) | (blob[6] << 16) | (blob[7] << 24)) === op.tag && blob[12] === 0)) ufail('csw tag' + op.tag);
                        usb.op++; usb.phase = 0;
                    } else if (++usb.wait > 400) ufail('take timeout ep' + ep);
                }
            } else if (usb.phase === 3) {
                // STALL round-trip (str9): sample status 2 while the guest
                // holds the stall, then status 0 after it clears.
                if (!usb.stalled && uart.includes('USB stall set')) {
                    usb.stalled = true;
                    if (bindings.usb_in_status(0) !== 2) ufail('stall not sampled ep0');
                } else if (usb.stalled && uart.includes('USB stall clear')) {
                    if (bindings.usb_in_status(0) !== 0) ufail('stall not cleared ep0');
                    else { usb.op++; usb.phase = 0; usb.stalled = false; }
                } else if (++usb.wait > 600) ufail('stall timeout');
            }
        }
        // Collision arming (any firmware): arm once per COLLIDE ARM print.
        // The guest spins before sending so the arm lands first (the
        // driver decides EC at poll-processing time, not at TS).
        const arms = uart.split('COLLIDE ARM').length - 1;
        while (collideDone < arms) {
            collideDone++;
            try { bindings.eth_arm_collision(); } catch {}
        }
        // Wire link control (harness is the peer): drop/restore on markers.
        if (!linkDown && uart.includes('LINK DOWN ARM')) {
            linkDown = true;
            try { bindings.eth_set_link(false); } catch {}
        }
        if (!linkUp && uart.includes('LINK UP ARM')) {
            linkUp = true;
            try { bindings.eth_set_link(true); } catch {}
        }
        const fault = emu.faultInfo();
        if (fault) { uart += `\n[FAULT ${JSON.stringify(fault)}]`; break; }
        if (markers.every((mk) => uart.includes(mk))) { ok = true; break; }
    }
    if (ok && anti && anti.some((a) => uart.includes(a))) ok = false;
    if (ok && script === 'exti' && raised !== 2) ok = false;
    // Optional post hook: observe model-side state the guest cannot see
    // (e.g. a pin counter), like a scope probe. Runs before close().
    // Returns an error string, or null when satisfied.
    if (ok && typeof post === 'function') {
        const err = post(bindings, uart);
        if (err) { ok = false; uart += '\n[POST] ' + err; }
    }
    if (opts.expectFail) {
        if (!ok) { pass++; return 'pass'; }
        fail++; failed.push(label + ' UNEXPECTEDLY-PASSED');
        console.log(`[${label}] UNEXPECTEDLY PASSED (expected-fail, update compat!)`);
        emu.close();
        return 'fail';
    }
    emu.close();
    if (ok) { pass++; }
    else {
        fail++; failed.push(label);
        console.log(`[${label}] FAIL`);
        if (process.env.DBG_UART) console.log('--- full uart ---\n' + uart.replace(/\r/g, ''));
        console.log('--- tail ---\n' + uart.replace(/\r/g, '').split('\n').filter(Boolean).slice(-6).join('\n'));
    }
    return ok ? 'pass' : 'fail';
};

for (const [demo, boardKey, bin, markers, anti, opts, script, iters, step, post] of E) {
    await runOne(demo, boardKey, bin, markers, anti, opts, script, iters, step);
}
console.log(`\nMATRIX pass=${pass} fail=${fail}`);
if (failed.length) console.log('failed: ' + failed.join(' '));
process.exit(fail ? 1 : 0);
