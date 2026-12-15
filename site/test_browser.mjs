// Combined headless-Chrome CDP smoke for the in-page demo.
// Boots each preset in a real browser and asserts the expected UART marker,
// giving true in-browser regression coverage (not just the node path).
// Run: node site/test_browser.mjs   (needs google-chrome + python3)
import { runCdpSmoke } from './cdp_smoke.mjs';

const CASES = [
    { label: 'blinky',  fw: 'blinky',    markers: ['LED=ON'],                         timeoutMs: 60000 },
    // UART echo demo: boot banner, then the harness types into the console
    // Send box and waits for the firmware's own echo ('\nhello' — the page
    // also prints its '> hello' input-echo line, which is '\n> hello' and
    // cannot match; same convention as site/test_uart_echo.mjs).
    { label: 'echo',    fw: 'echo_test', markers: ['Echo ready'], sendText: 'hello', sendExpect: '\nhello', timeoutMs: 60000 },
    { label: 'eth_http flow', fw: 'eth_http', markers: ['TCP connected'],            timeoutMs: 120000 },
    { label: 'oled',    fw: 'oled_test', markers: ['OLED draw done'],                timeoutMs: 60000 },
    { label: 'tft',     fw: 'tft_test',  markers: ['TFT fill done'],                 timeoutMs: 60000 },
    { label: 'ltdc',    fw: 'ltdc_test', markers: ['LTDC pixels OK'],                timeoutMs: 60000 },
    // Peripheral-function smokes: the marker proves the peripheral itself ran,
    // not just that the firmware booted.
    { label: 'can_test',        fw: 'can_test',        markers: ['CAN loopback OK'],              failMarkers: ['CAN Test: FAIL'], timeoutMs: 60000 },
    { label: 'watchdog_demo',   fw: 'watchdog_demo',   markers: ['IWDG reset detected'],           timeoutMs: 60000 },
    { label: 'rtc_test',        fw: 'rtc_test',        markers: ['RTC verify OK'],                failMarkers: ['RTC verify FAIL'], timeoutMs: 60000 },
    { label: 'audio_play_test', fw: 'audio_play_test', markers: ['I2S1 TX sine 256 samples'],     timeoutMs: 60000 },
    { label: 'deep_sleep_demo', fw: 'deep_sleep_demo', markers: ['WOKE FROM STOP'],               timeoutMs: 60000 },
    { label: 'standby_demo',    fw: 'standby_demo',    markers: ['WOKE FROM STANDBY'],            timeoutMs: 60000 },
    { label: 'fpu_test',        fw: 'fpu_test',        markers: ['FPU all PASS'],                 failMarkers: ['FAIL'], timeoutMs: 60000 },
    { label: 'fpu_irq_test',    fw: 'fpu_irq_test',    markers: ['FPU IRQ all PASS'],             failMarkers: ['FAIL'], timeoutMs: 90000 },
    { label: 'mpu_test',        fw: 'mpu_test',        markers: ['MPU all PASS', 'MPU done'],   failMarkers: ['FAIL'], timeoutMs: 60000 },
    { label: 'usb_cdc_test',    fw: 'usb_cdc_test',    markers: ['USB echo OK', 'USB done'],     failMarkers: ['USB FAIL'], timeoutMs: 120000 },
    { label: 'blinky_f401',     fw: 'blinky_f401',     markers: ['Blinky F401 done'],             timeoutMs: 60000 },
    { label: 'blinky_f411',     fw: 'blinky_f411',     markers: ['Blinky F411 done'],             timeoutMs: 60000 },
    { label: 'blinky_f407g',    fw: 'blinky_f407g',    markers: ['Blinky F407G done'],            timeoutMs: 60000 },
    { label: 'blinky_f429',     fw: 'blinky_f429',     markers: ['Blinky F429 done'],             timeoutMs: 60000 },
    { label: 'blinky_nucleo_f401', fw: 'blinky_nucleo_f401', markers: ['Blinky Nucleo-F401 done'], timeoutMs: 60000 },
    { label: 'blinky_nucleo_f411', fw: 'blinky_nucleo_f411', markers: ['Blinky Nucleo-F411 done'], timeoutMs: 60000 },
    // Board-filter + new-preset coverage: Arduino on real variant maps.
    { label: 'arduino_f407vg', fw: 'arduino_disco_f407vg', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_f401re', fw: 'arduino_nucleo_f401re', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_f446re', fw: 'arduino_nucleo_f446re', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_f412ce', fw: 'arduino_bp_f412ce', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_f417ig', fw: 'arduino_generic_f417ig', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_f767zi', fw: 'arduino_nucleo_f767zi', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_f413zh', fw: 'arduino_nucleo_f413zh', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_l432kc', fw: 'arduino_nucleo_l432kc', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_g431kb', fw: 'arduino_nucleo_g431kb', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_f405rg', fw: 'arduino_generic_f405rg', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_f765ii', fw: 'arduino_generic_f765ii', markers: ['Arduino done'], timeoutMs: 120000 },
    // H745 dual-core: CM7 (bank1) releases CM4 (bank2, core2Firmware),
    // HSEM mailbox round-trip; the guest prints TIMEOUT on failure.
    { label: 'h745_dual', fw: 'h745_dual_test', markers: ['H745 HANDSHAKE OK'], failMarkers: ['TIMEOUT'], timeoutMs: 90000 },
    // Tier-3 M0/M0+ (strict_cm0 boards; CANtact has no LED_BUILTIN —
    // marker-only case like bp_f412ce/generic_f417ig above).
    { label: 'arduino_f072rb', fw: 'arduino_nucleo_f072rb', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_g071rb', fw: 'arduino_nucleo_g071rb', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_f030r8', fw: 'arduino_nucleo_f030r8', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'arduino_cantact_f042f6', fw: 'arduino_cantact_f042f6', markers: ['Arduino done'], timeoutMs: 120000 },
    // STM32WB0 (M0+ BLE, flash @0x10040000): Nucleo WB09KE boots the
    // full Arduino stack in-page through the worker path.
    { label: 'arduino_wb09ke', fw: 'arduino_nucleo_wb09ke', markers: ['Arduino done'], timeoutMs: 120000 },
    { label: 'adc_f413', fw: 'adc_demo_f413', markers: ['=== ADC Demo: done ==='], timeoutMs: 60000 },
    { label: 'eth_f405', fw: 'eth_http_f405', markers: ['TCP connected'], timeoutMs: 120000 },
    { label: 'flash_test',     fw: 'flash_test',     markers: ['FLASH TEST DONE'],              timeoutMs: 60000 },
    // NOTE: no 'FAIL' failMarker here — both firmwares print a zero-count
    // "FAIL: 00000000" summary line on success (same convention as
    // comprehensive_test); DONE is the pass signal, hangs time out.
    { label: 'spi_flash_test', fw: 'spi_flash_test', markers: ['SPI FLASH TEST DONE'],     timeoutMs: 60000 },
    { label: 'fsmc_test',      fw: 'fsmc_test',      markers: ['=== FSMC Test: done ==='],      failMarkers: ['FAIL'], timeoutMs: 60000 },
    { label: 'dcmi_test',      fw: 'dcmi_test',      markers: ['=== DCMI Test: done ==='],      failMarkers: ['FAIL'], timeoutMs: 120000 },
    { label: 'freertos_test',  fw: 'freertos_test',  markers: ['TIM TEST PASS'],                failMarkers: ['FAIL'], timeoutMs: 120000 },
    { label: 'oled_f401', fw: 'oled_test_f401', markers: ['OLED draw done'], timeoutMs: 60000 },
    { label: 'audio_f411', fw: 'audio_test_f411', markers: ['=== Audio Test: done'], timeoutMs: 60000 },
    { label: 'freertos_f429', fw: 'freertos_test_f429', markers: ['TIM TEST PASS'], timeoutMs: 120000 },
    { label: 'usb_f429', fw: 'usb_cdc_test_f429', markers: ['USB echo OK', 'USB done'], timeoutMs: 120000 },
    { label: 'blinky_f446', fw: 'blinky_f446', markers: ['tick 0 LED=ON', 'tick 1 LED=ON'], timeoutMs: 60000 },
    { label: 'freertos_f401', fw: 'freertos_test_f401', markers: ['TIM TEST PASS'], failMarkers: ['FAIL'], timeoutMs: 120000 },
    { label: 'fsmc_f429', fw: 'fsmc_test_f429', markers: ['=== FSMC Test: done ==='], timeoutMs: 60000 },
    { label: 'dcmi_f429', fw: 'dcmi_test_f429', markers: ['=== DCMI Test: done ==='], timeoutMs: 120000 },
    { label: 'adc_f429', fw: 'adc_demo_f429', markers: ['=== ADC Demo: done ==='], timeoutMs: 60000 },
    { label: 'adc_f446', fw: 'adc_demo_f446', markers: ['=== ADC Demo: done ==='], timeoutMs: 60000 },
    { label: 'adc_f412', fw: 'adc_demo_f412', markers: ['=== ADC Demo: done ==='], timeoutMs: 60000 },
    { label: 'adc_f417', fw: 'adc_demo_f417', markers: ['=== ADC Demo: done ==='], timeoutMs: 60000 },
    { label: 'mpu_f401', fw: 'mpu_test_f401', markers: ['MPU all PASS', 'MPU done'], timeoutMs: 60000 },
    { label: 'dma2d', fw: 'dma2d_test', markers: ['=== DMA2D Test: done ==='], timeoutMs: 60000 },
    { label: 'comprehensive_f429', fw: 'comprehensive_test_f429', markers: ['=== DONE ===', 'FAIL: 00000000'], timeoutMs: 120000 },
    { label: 'eth_http_f429', fw: 'eth_http_f429', markers: ['TCP connected'], timeoutMs: 120000 },
    { label: 'eth_irq_f429', fw: 'eth_irq_test_f429', markers: ['ETH IRQ Test: done'], failMarkers: ['TIMEOUT'], timeoutMs: 120000 },
    // Full feature run incl. STOP/WOL wake; the PPS panel (scope view of
    // the PPS pin) must show accumulated edges by the end.
    { label: 'eth_feat_pps', fw: 'eth_feat_test', markers: ['WOKE BY WOL', 'FEAT Test: done'], failMarkers: ['FAIL', 'TIMEOUT'], domChecks: [{ sel: 'ppsInfo', contains: 'edges' }], timeoutMs: 180000 },
    { label: 'eth_adv', fw: 'eth_adv', markers: ['ADV Test: done'], failMarkers: ['FAIL', 'TIMEOUT'], timeoutMs: 180000 },
    // Reset/Boot + LED + pcap + net-speed panels on the blinky preset:
    // after boot the LED panel names the board LED, the net stat shows the
    // wall-clock up/down readout, and the pcap panel buffers frames.
    { label: 'reset_led_pcap', fw: 'blinky', markers: ['LED=ON'], domChecks: [{ sel: 'ledInfo', contains: 'PD12' }, { sel: 'stNet', contains: '/' }, { sel: 'pcapInfo', contains: 'frames' }], timeoutMs: 60000 },
];

let failed = 0;
let skipped = 0;
for (const c of CASES) {
    const { ok, reason, pageErrors } = await runCdpSmoke(c);
    if (reason.includes('skipped')) {
        console.log(`[SKIP] ${c.label} — ${reason}`);
        skipped++;
        continue;
    }
    console.log(`[${ok ? 'PASS' : 'FAIL'}] ${c.label} — ${reason}`);
    if (!ok) {
        failed++;
        if (pageErrors.length) console.log('   page errors:', pageErrors.slice(0, 5).join(' | '));
    }
}
if (skipped && !failed) console.log(`\n${skipped} browser tests skipped (chrome/python not available)`);
process.exitCode = failed ? 1 : 0;
