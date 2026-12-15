// Base STM32F4 facade tests: firmware loading (bin/hex/elf), GPIO/USART
// event wiring, and pass-through accessors. Run: `node site/test_stm32f4_api.mjs`
import { readFileSync, existsSync } from 'node:fs';
import { STM32F4, decodeFirmware } from '../index.mjs';

let failures = 0;
function check(cond, msg) {
    if (!cond) { failures++; console.error('FAIL:', msg); }
    else console.log('ok  :', msg);
}

// Minimal correct Intel HEX converter (extended-linear base + data + EOF).
function byteSum(arr) { let s = 0; for (const b of arr) s = (s + b) & 0xFF; return s; }
function rec(count, addr, type, data) {
    const body = [count, (addr >> 8) & 0xFF, addr & 0xFF, type, ...data];
    const cs = (0x100 - byteSum(body)) & 0xFF;
    return ':' + body.map((b) => b.toString(16).padStart(2, '0')).join('') + cs.toString(16).padStart(2, '0');
}
function binToHex(bytes, base = 0x08000000) {
    const out = [];
    const upper = Math.floor(base / 0x10000);
    out.push(rec(2, 0, 4, [(upper >> 8) & 0xFF, upper & 0xFF]));
    for (let i = 0; i < bytes.length; i += 16) {
        const chunk = bytes.slice(i, i + 16);
        out.push(rec(chunk.length, (base + i) & 0xFFFF, 0, [...chunk]));
    }
    out.push(rec(0, 0, 1, []));
    return out.join('\n') + '\n';
}

const blinky = decodeFirmware('blinky');

// ── Test 1: loadBin + GPIO/USART events ──
const mcu = await STM32F4.create();
const ledStates = [];
mcu.gpio.pin('A', 5).on('change', (v) => ledStates.push(v));
let uart = '';
mcu.usart.onData = (b) => { uart += String.fromCharCode(b); };
mcu.loadBin(blinky);
check(mcu.read32(0x08000000) !== 0, 'loadBin: vector SP nonzero');

for (let i = 0; i < 400 && !(uart.includes('LED=ON') && uart.includes('LED=OFF')); i++) mcu.execute(50000);
check(uart.includes('LED=ON'), 'loadBin: UART prints LED=ON');
check(uart.includes('LED=OFF'), 'loadBin: UART prints LED=OFF');
check(ledStates.includes(true) && ledStates.includes(false), 'loadBin: PA5 toggled (gpio change events)');

// ── Test 2: loadHex path ──
let uart2 = '';
mcu.usart.onData = (b) => { uart2 += String.fromCharCode(b); };
mcu.loadHex(binToHex(blinky));
for (let i = 0; i < 400 && !uart2.includes('LED=ON'); i++) mcu.execute(50000);
check(uart2.includes('LED=ON'), 'loadHex: boots blinky (LED=ON)');

// ── Test 3: loadELF path (if a built .elf is present) ──
const elfPath = existsSync('firmware/qspi_test/qspi_test.elf') ? 'firmware/qspi_test/qspi_test.elf'
    : (existsSync('firmware/blinky/blinky.elf') ? 'firmware/blinky/blinky.elf' : null);
if (elfPath) {
    mcu.loadELF(readFileSync(elfPath));
    check(mcu.read32(0x08000000) !== 0, `loadELF: SP set from vector (${elfPath})`);
} else {
    console.log('skip: no .elf available for loadELF test');
}
mcu.close();

// ── Test 4: create with firmware option + DMAStream ──
const mcu2 = await STM32F4.create({ firmware: blinky });
check(mcu2.read32(0x08000000) !== 0, 'create({firmware}): vector SP nonzero');
check(typeof mcu2.dma.stream(0).pendingCount() === 'number', 'dma.stream(0).pendingCount() returns a number');
check(typeof mcu2.getRegisters().PC === 'number', 'getRegisters() returns PC');
// F1-parity: execute/step result shapes, index-port gpio, unsub, uartRx/output
const r = mcu2.execute(50000);
check(typeof r.instCount === 'number' && typeof r.stopped === 'boolean', 'execute() returns {instCount, stopped}');
const s = mcu2.step(1000);
check(typeof s.pc === 'number' && typeof s.instCount === 'number', 'step() returns {pc, instCount, stopped}');
let fired = 0;
const unsub = mcu2.gpio.pin(0, 5).on('change', () => fired++);
check(typeof unsub === 'function', "gpio.pin(0,5): index port + on() returns unsub");
unsub();
check(typeof mcu2.uartRx(0x41) === 'boolean', 'uartRx(byte) callable');
check(typeof mcu2.uartOutput === 'string', 'uartOutput is a string');
check(mcu2.usart1 && mcu2.usart6 && mcu2.usarts[6] === mcu2.usart6, 'usart1..6 + usarts map present');
check(mcu2.spi1 && mcu2.spiBus[2] === mcu2.spi2, 'spi1..3 + spiBus present');
check(mcu2.i2c1 && mcu2.i2cBus[3] === mcu2.i2c3, 'i2c1..3 + i2cBus present');
mcu2.spi2.injectMiso([0xAA]);
mcu2.i2c1.injectRx([0x55]);
check(true, 'spi2.injectMiso / i2c1.injectRx callable');
check(mcu2.memRead32(0x08000000) !== 0, 'memRead32() reads flash');
check(mcu2.periphRead(0x40011000) !== undefined, 'periphRead() callable');
mcu2.periphWrite(0x40011000, 4, 0);
check(mcu2.getPc() === mcu2.getRegisters().PC, 'getPc() matches getRegisters().PC');
check(mcu2.getSp() === mcu2.getRegisters().SP, 'getSp() matches getRegisters().SP');
check(mcu2.takeFault() === null, 'takeFault() null on clean run');
mcu2.close();

// ── Test 5: fromBin/fromHex factories + setSymbols/resolveSymbol ──
const mcu3 = await STM32F4.fromBin(blinky);
check(mcu3.read32(0x08000000) !== 0, 'fromBin: vector SP nonzero');
mcu3.close();
const mcu4 = await STM32F4.fromHex(binToHex(blinky));
check(mcu4.read32(0x08000000) !== 0, 'fromHex: vector SP nonzero');
const nSym = mcu4.setSymbols('0x08000185                _start\n0x08000200                main\n');
check(nSym === 2, 'setSymbols() parses 2 symbols');
check(mcu4.resolveSymbol(0x08000185) === '_start', 'resolveSymbol() exact hit');
check(mcu4.resolveSymbol(0x08000190) === '_start+0xb', 'resolveSymbol() nearest+offset');
check(mcu4.resolveSymbol(0x08000000) === null, 'resolveSymbol() null below range');
mcu4.close();

// ── Test 6: platform integration surface (Wokwi/OpenHW/Velxio) ──
const mcu5 = await STM32F4.create({ firmware: blinky });
check(mcu5.chip.key === 'stm32f407', 'default chip is stm32f407');
check(mcu5.usart3 !== null && mcu5.usarts[3] === mcu5.usart3, 'f407: usart3 live');
check(mcu5.usart7 !== null && mcu5.usart8 !== null && mcu5.usarts[8] === mcu5.usart8, 'f407: usart7/8 live');
// callbacks exist, default null
check(mcu5.onExtiEdge === null && mcu5.onCanTx === null && mcu5.onCanRx === null, 'callbacks default null (exti/can)');
check(mcu5.onTimUpdate === null && mcu5.onTimCapture === null && mcu5.onDmaTc === null, 'callbacks default null (tim/dma)');
check(mcu5.onWdogReset === null && mcu5.onUsbIn === null && mcu5.onItmByte === null && mcu5.onFsmcAccess === null, 'callbacks default null (wdog/usb/itm/fsmc)');
// debug-port shim
check(mcu5.swdHalted() === false, 'swdHalted() false before any halt');
check(mcu5.swdTakeTrip().length === 0, 'swdTakeTrip() empty');
check(mcu5.swdRegRead(15) === mcu5.getPc(), 'swdRegRead(15) == PC');
check(typeof mcu5.jtagIdcode() === 'number', 'jtagIdcode() returns a number');
check(mcu5.addJsPeripheral(0x50000000, 0x100, () => 0, () => {}) === true, 'addJsPeripheral() records region');
check(mcu5.pwrMode() === 0, 'pwrMode() RUN on blinky');
check(mcu5.pwrEstimate() > 0, 'pwrEstimate() positive');
// DMA controller view
const d1 = mcu5.dmaController(1);
check(d1.base === 0x40026000, 'dmaController(1) base DMA1');
const d2 = mcu5.dma.controller(2);
check(d2.base === 0x40026400, 'dma.controller(2) base DMA2');
check(d1.tcif(0) === false && d1.ndtr(0) === 0, 'dma idle: tcif false, ndtr 0');
check(typeof d1.stream(0).cr() === 'number', 'dma stream cr() readable');
// Display surface (no devices enabled: nulls, not throws)
check(mcu5.display.oled === null && mcu5.display.tft === null, 'display oled/tft null when not enabled');
check(mcu5.display.ltdc() === null, 'display ltdc() null when layer off');
// memWriteBytes probe path
mcu5.memWriteBytes(0x20000000, [0x11, 0x22, 0x33, 0x44]);
check((mcu5.memRead32(0x20000000) >>> 0) === 0x44332211, 'memWriteBytes() probe write round-trips');
mcu5.close();

// ── Test 6b: CAN3 facade poll (§165 residual) ──
// F413 carries a third bxCAN (CAN3 @0x40006C00, SVD seat): the event poll
// must read its RF0R FMP + mailbox and fire onCanRx(3, ...) like CAN1/CAN2
// (pre-fix chip.can=[1,2] and CAN_BASE had no node-3 base, so the poll
// never looked at CAN3).
{
    const mcu3 = await STM32F4.create({ chip: 'stm32f413zh', firmware: blinky });
    check(mcu3.chip.can.includes(3), 'f413: chip.can lists CAN3 (SVD census)');
    const CAN3 = 0x40006C00;
    // Pass-all filter bank 0 on CAN3's own aperture (32-bit mask mode).
    mcu3.write32(CAN3 + 0x200, 1);            // FMR FINIT
    mcu3.write32(CAN3 + 0x204, 0);            // FM1R mask mode
    mcu3.write32(CAN3 + 0x20C, 0xFFFFFFFF);   // FS1R 32-bit scale
    mcu3.write32(CAN3 + 0x214, 0);            // FFA1R FIFO0
    mcu3.write32(CAN3 + 0x240, 0);            // FR1 id=0
    mcu3.write32(CAN3 + 0x244, 0);            // FR2 mask=0 (pass all)
    mcu3.write32(CAN3 + 0x21C, 1);            // FA1R bank0 active
    mcu3.write32(CAN3 + 0x200, 0);            // leave FINIT
    const rx = [];
    mcu3.onCanRx = (can, id, len, data) => rx.push([can, id, len, data]);
    mcu3.canInject(0x123, 3, new Uint8Array([0xAA, 0xBB, 0xCC]));
    mcu3.execute(1000);
    check(rx.length === 1 && rx[0][0] === 3 && rx[0][1] === 0x123 && rx[0][2] === 3
        && rx[0][3].length === 3 && rx[0][3][0] === 0xAA && rx[0][3][2] === 0xCC,
        `f413: onCanRx fires for CAN3 frame (got ${JSON.stringify(rx)})`);
    mcu3.close();
}

// ── Test 7: chip option — all four F4 chips boot their blinky ──
// Each case: chip-resolved SVD + sizes, per-chip LED, per-chip IDCODE,
// gated USARTs (F401/F411: usart3 null), empty CAN list, clock-scaled power.
const CHIP_CASES = [
    // [chip, fwKey, ledLabel, devId, pwr, ledOn]
    // NOTE: the stock `blinky` firmware drives PA5, not the Discovery PD12 —
    // so on stm32f407 the test asserts PA5's live state via moder/odr, while
    // the per-chip blinkies (PC13/PG13) assert through ledStatus().
    ['stm32f401', 'blinky_f401', 'PC13', 0x423, 15000, true],
    ['stm32f411', 'blinky_f411', 'PC13', 0x431, 17857, true],
    ['stm32f407', 'blinky', 'PD12', 0x413, 30000, false],
    ['stm32f429', 'blinky_f429', 'PG13', 0x419, 32143, true],
];
for (const [chip, fwKey, ledLabel, devId, pwr, ledOn] of CHIP_CASES) {
    const m = await STM32F4.create({ chip, firmware: decodeFirmware(fwKey) });
    check(m.chip.key === chip, `${chip}: chip.key resolves`);
    let u = '';
    m.usart1.onData = (b) => { u += String.fromCharCode(b); };
    for (let i = 0; i < 200 && !u.includes('LED=ON'); i++) m.execute(50000);
    check(u.includes('LED=ON'), `${chip}: boots ${fwKey} (LED=ON)`);
    if (ledOn) {
        const led = m.ledStatus();
        check(led.label === ledLabel && led.on === true && led.output === true, `${chip}: LED ${ledLabel} on+output`);
    } else {
        // stock blinky drives PA5: assert the live pin state directly.
        const pa5 = m.gpio.pin('A', 5);
        check(pa5.read() === true, `${chip}: stock blinky drives PA5 high`);
        check(m.ledStatus().label === 'PD12', `${chip}: ledStatus defaults to PD12 board LED`);
    }
    check((m.jtagIdcode() & 0xFFF) === devId, `${chip}: IDCODE DEV_ID 0x${devId.toString(16)}`);
    check((m.swdDpRead(0) & 0xFFF) === devId, `${chip}: DPIDR DEV_ID 0x${devId.toString(16)}`);
    check(m.debug.idcode() === m.jtagIdcode(), `${chip}: debug.idcode() == jtagIdcode()`);
    check((m.usart3 === null) === (chip === 'stm32f401' || chip === 'stm32f411'), `${chip}: usart3 ${m.usart3 === null ? 'null (absent silicon)' : 'live'}`);
    check((m.usart7 === null && m.usart8 === null) === (chip === 'stm32f401' || chip === 'stm32f411'), `${chip}: usart7/8 ${m.usart7 === null ? 'null (absent silicon)' : 'live'}`);
    check(JSON.stringify(m.chip.can) === JSON.stringify((chip === 'stm32f407' || chip === 'stm32f429') ? [1, 2] : []), `${chip}: CAN list matches silicon`);
    check(m.pwrEstimate() === pwr, `${chip}: pwrEstimate ${pwr} uA (clock-scaled)`);
    check(m.display.ltdc() === null, `${chip}: ltdc() null (layer off${m.chip.ltdc ? '' : ' + no silicon'})`);
    m.close();
}

// ── Test 8: live injection + device views (platform driving) ──
{
    const m = await STM32F4.create({ firmware: decodeFirmware('blinky') });
    // ADC override table (anytime, no init constraint)
    m.setAdcChannel('ADC1', 3, 2048);
    m.clearAdcChannel('ADC1', 3);
    check(Array.isArray(m.takeAdcDma()), 'takeAdcDma() returns array');
    // TIM edge inject + PWM probes (F407 has all timers)
    m.timInjectCapture(3, 1);
    check(typeof m.timPwmPulseUs(2, 1, 84e6) === 'number', 'timPwmPulseUs() returns number');
    check(typeof m.timOcMode(2, 1) === 'number', 'timOcMode() returns number');
    // CAN inject (F407 has CAN silicon)
    m.canInject(0x123, 2, [1, 2]);
    check(true, 'canInject() accepted on F407');
    // DAC trigger + underrun (F407 has DAC silicon)
    m.dacTrigger(1, 0, false);
    check(m.dacUnderrun(1) === false, 'dacUnderrun() false when idle');
    // USB FS host calls (harness-driven; empty drains, no throw)
    check(m.usbTakeIn(1).length === 0, 'usbTakeIn() empty when idle');
    m.usbReset(); m.usbEnumerated();
    check(true, 'usbReset()/usbEnumerated() no throw');
    // ITM drain (empty when idle)
    check(m.takeItm(0).length === 0 && m.itmPending(0) === 0, 'takeItm()/itmPending() empty when idle');
    // FSMC taps not registered: empty drains, silent push
    check(m.takeFsmc(0).length === 0, 'takeFsmc() empty when untapped');
    m.pushFsmc(0, [0x9341]);
    check(true, 'pushFsmc() silent when untapped');
    // Device views null unless enabled at create (not throws)
    check(m.oled === null && m.tft === null && m.rtc === null && m.buzzer === null, 'oled/tft/rtc/buzzer null when not enabled');
    check(typeof m.camera === 'object', 'camera object present');
    check(m.takeSpeakerSamples().length === 0, 'takeSpeakerSamples() empty when idle');
    // DAC-less chip gates throw useful errors (not silent holes)
    m.close();
    const f401 = await STM32F4.create({ chip: 'stm32f401', firmware: decodeFirmware('blinky_f401') });
    let threw = 0;
    try { f401.canInject(0x123, 2, [1, 2]); } catch { threw++; }
    try { f401.dacTrigger(1, 0); } catch { threw++; }
    try { f401.timInjectCapture(6, 0); } catch { threw++; }
    try { f401.gpio.pin('K', 0); } catch { threw++; }
    check(threw === 4, 'F401 gates throw (can/dac/tim6/gpioK)');
    f401.close();
}

// ── Test 9: new event callbacks + HS-USB + image binding ──
{
    const m = await STM32F4.create({ firmware: decodeFirmware('blinky') });
    // new callbacks exist, default null
    check(m.onAdcDone === null && m.onDacWrite === null && m.onCrcResult === null, 'callbacks default null (adc/dac/crc)');
    check(m.onRtcAlarm === null && m.onI2cAlert === null && m.onUsbHsIn === null, 'callbacks default null (rtc/alert/hs)');
    check(m.onHostTx === null && m.onHostRx === null, 'onHostTx/onHostRx present-but-null (device-only USB)');
    // HS-USB twins callable (empty drains, no throw)
    check(m.usbHsTakeIn(1).length === 0, 'usbHsTakeIn() empty when idle');
    m.usbHsReset(); m.usbHsEnumerated();
    check(true, 'usbHsReset()/usbHsEnumerated() no throw');
    // ETH inject path: callable, queued for next poll (no throw)
    m.ethInject(new Uint8Array(64));
    check(true, 'ethInject() queues frame');
    // callbacks fire-or-silent without breaking stepping: set all, step, no crash
    m.onAdcDone = () => {};
    m.onDacWrite = () => {};
    m.onCrcResult = () => {};
    m.onRtcAlarm = () => {};
    m.onI2cAlert = () => {};
    m.onUsbHsIn = () => {};
    for (let i = 0; i < 5; i++) m.execute(50000);
    check(true, 'all new callbacks set: 5 executes, no crash');
    m.close();
    // image binding sugar lands in ext_devices (create-time rule honored)
    const q = await STM32F4.create({
        firmware: decodeFirmware('blinky'),
        qspiImage: new Uint8Array(256).fill(0xFF),
        sdioBlocks: 4,
        cameraFrame: { width: 2, height: 2, pixels: new Uint8Array([1, 2, 3, 4]) },
    });
    check(typeof q.camera === 'object', 'cameraFrame sugar binds camera device');
    q.close();
}

if (failures) { console.error(`\n${failures} FAILED`); process.exit(1); }
console.log('\nALL PASS');

// ── Test 10: extended slots + harness + probes ──
{
    const m = await STM32F4.create({ firmware: decodeFirmware('blinky') });
    // SPI4-6 slots live on F407 (chip-gated)
    check(m.spi4 !== null && m.spi5 !== null && m.spi6 !== null, 'f407: spi4/5/6 live');
    check(m.spiBus[6] === m.spi6, 'f407: spiBus[6] present');
    // TIM harness gates
    m.timEncoderStep(2, 0, true);
    m.timBreakInput(1, true); m.timBreakInput(1, false);
    check(m.timMoe(1) === false, 'timMoe() false when idle');
    check(true, 'timEncoderStep/timBreakInput no throw');
    // fault harness: no-throw across the board
    m.uartSetCts(0x40011000, true);
    m.uartFaultRx(0x40011000, false, false);
    m.uartIdle(0x40011000); m.uartLinBreak(0x40011000);
    check(m.uartBreakPending(0x40011000) === false, 'uartBreakPending() false when idle');
    check(typeof m.uartTxLen(0x40011000) === 'number', 'uartTxLen() returns number');
    m.spiFaultCrc(0x40013000); m.spiFaultModf(0x40013000);
    m.spiSlaveSelect(0x40013000, true);
    check(typeof m.spiSlaveGate(0x40013000) === 'boolean', 'spiSlaveGate() returns bool');
    m.i2cArmArbLoss(0x40005400);
    m.i2cArmSmbusAlert(0x40005400, 0x2A);
    m.i2cSlaveStop(0x40005400);
    check(typeof m.i2cSlaveStatus(0x40005400) === 'number', 'i2cSlaveStatus() returns number');
    m.sdioFaultDataCrc();
    m.rccInjectFailure(0, false);
    check(typeof m.flashRdpLevel() === 'number', 'flashRdpLevel() returns number');
    m.flashSetRdp(0xAA);
    m.rngSeedEntropy([1, 2, 3, 4]);
    check(typeof m.rngEntropyAvail() === 'number', 'rngEntropyAvail() returns number');
    m.rtcTamperPin(false); m.rtcTimestamp();
    m.setIntrPending(6);
    check(typeof m.hasPendingInterrupt() === 'boolean', 'hasPendingInterrupt() returns bool');
    check(true, 'fault harness: all no-throw');
    // scope probes
    check(m.adcDualLatched() === false, 'adcDualLatched() false when idle');
    check(typeof m.ethPpsCount() === 'number', 'ethPpsCount() returns number');
    check(typeof m.ethPpsLevel() === 'boolean', 'ethPpsLevel() returns bool');
    check(typeof m.ethLinkUp() === 'boolean', 'ethLinkUp() returns bool');
    m.ethSetLink(true);
    check(m.ltdcScanline() === 0xFFFF && m.ltdcFrameCount() === 0, 'ltdc probes idle (0xFFFF scanline, 0 frames)');
    check(typeof m.audioRemaining() === 'number', 'audioRemaining() returns number');
    m.audioClear();
    m.dcmiSync(true, true, 1);
    check(m.qspiMmapLive() === false, 'qspiMmapLive() false with no image');
    check(m.qspiMmapRead(0) === 0xFFFFFFFF, 'qspiMmapRead() erased (0xFFFFFFFF) with no image');
    check(typeof m.sdioBusWidth() === 'number', 'sdioBusWidth() returns number');
    check(typeof m.sdioCardBlocks() === 'number', 'sdioCardBlocks() returns number');
    check(Array.isArray(m.sdioReadBlock(0)), 'sdioReadBlock() returns array');
    check(true, 'scope probes: all callable');
    m.close();
    // F401: spi4 live, spi5/6 null
    const f = await STM32F4.create({ chip: 'stm32f401', firmware: decodeFirmware('blinky_f401') });
    check(f.spi4 !== null && f.spi5 === null && f.spi6 === null, 'f401: spi4 live, spi5/6 null');
    f.close();
}

// ── Test 11: peripheral-domain + protocol helpers ──
{
    const m = await STM32F4.create({ firmware: decodeFirmware('blinky') });
    // ETH status
    check(typeof m.ethMacAddr() === 'bigint', 'ethMacAddr() bigint');
    check(m.ethTxDeferred() === false, 'ethTxDeferred() false idle');
    m.ethArmCollision();
    check(typeof m.ethBackoffSlots(1, 0) === 'number', 'ethBackoffSlots() number');
    check(m.ethPauseTx() === 0, 'ethPauseTx() 0 idle');
    // DMA2D (non-F429: empty job, no throw)
    check(Array.isArray(m.dma2dTakeJob()), 'dma2dTakeJob() array');
    m.dma2dJobDone();
    check(m.dmaStreamCt(1, 0) === false, 'dmaStreamCt() false idle');
    check(m.dmaStreamFeif(1, 0) === false, 'dmaStreamFeif() false idle');
    // NAND backend binds (no throw)
    m.fsmcBindNand(0, 64); m.fsmcNandErase(0, 0, 64);
    check(true, 'fsmcBindNand/NandErase no throw');
    // trace + FPU
    m.traceStart(); m.traceStop();
    check(Array.isArray(m.takeTrace()), 'takeTrace() array');
    check(m.getFpuState() !== undefined, 'getFpuState() callable');
    m.setSreg(0, 0); m.setFpscr(0);
    check(true, 'setSreg/setFpscr no throw');
    // watchdog + flash state
    check(m.wdogRequested() === false, 'wdogRequested() false idle');
    m.wdogClearFlags();
    check(m.wdogIwdgFlag() === false && m.wdogWwdgFlag() === false, 'wdog flags false idle');
    check(m.flashProgramming() === false, 'flashProgramming() false idle');
    // USB status + VBUS + frames + DMA progress
    check(m.usbInStatus(1) === 0 && m.usbOutStatus(1) === 0, 'usbIn/OutStatus() 0 idle');
    check(m.usbHsInStatus(1) === 0 && m.usbHsOutStatus(1) === 0, 'usbHsIn/OutStatus() 0 idle');
    m.usbSetVbus(true); m.usbHsSetVbus(true);
    check(typeof m.usbFrame() === 'number' && typeof m.usbHsFrame() === 'number', 'usbFrame()/usbHsFrame() numbers');
    check(typeof m.usbUlpiRate() === 'number' && typeof m.usbHsUlpiRate() === 'number', 'usbUlpiRate() numbers');
    check(m.usbDmaProgress(1) !== undefined, 'usbDmaProgress() callable');
    // UART protocol helpers
    m.uartBreakTx(0x40011000);
    m.uartIrdaRx(0x40011000, 0x55);
    check(typeof m.uartIrdaTxClass(0x40011000) === 'number', 'uartIrdaTxClass() number');
    m.uartSmartcardNack(0x40011000);
    check(typeof m.uartSmartcardRetries(0x40011000) === 'number', 'uartSmartcardRetries() number');
    // CAN error + FD window (F407: live silicon)
    m.canNoteError(0x40006400, 0, false);
    check(m.canFdLen(0x40006400, 0, 0) === 0, 'canFdLen() 0 idle');
    check(m.canFdByte(0x40006400, 0, 0, 0) === 0, 'canFdByte() 0 idle');
    check(typeof m.canFdCost(0x40006400, false, false, 8) === 'bigint', 'canFdCost() bigint');
    // misc protocol probes
    check(m.i2cPec(0x40005400) === 0, 'i2cPec() 0 idle');
    check(Array.isArray(m.spiFlashDebug('SPI1')), 'spiFlashDebug() array');
    m.sdioCardIrq(false);
    m.rtcTamper();
    m.audioLoadWav(new Uint8Array(44));
    check(m.ltdcClutEntry(0, 0) === 0, 'ltdcClutEntry() 0 idle');
    check(m.ltdcLutPixel(0, 0, 0) === 0xFF000000, 'ltdcLutPixel() opaque-black default');
    m.close();
}

// ── Test 12: debug fabric (halt/step/breakpoint/DP/FPB) ──
{
    const m = await STM32F4.create({ firmware: decodeFirmware('blinky') });
    for (let i = 0; i < 50; i++) m.execute(20000);
    check(typeof m.debug === 'object' && m.debug !== null, 'debug object present');
    // Halt mid-run: PC/regs freeze across execute; step advances one.
    m.debug.halt();
    const pcHalt = m.getPc() & ~1;
    const r0Halt = m.swdRegRead(0);
    const execRet = m.execute(100000);
    check(m.debug.halted() === true && execRet.halted === true, 'debug.halt(): halted latched');
    check((m.getPc() & ~1) === pcHalt, 'halted: PC frozen across execute()');
    check(m.swdRegRead(0) === r0Halt, 'halted: regs readable/frozen');
    check(m.swdRegRead(15) === m.getPc(), 'swdRegRead(15) == PC while halted');
    const nStep = m.debug.step();
    check(nStep === 1 && (m.getPc() & ~1) !== pcHalt, 'debug.step(): exactly one instruction');
    // Breakpoint at the current PC: resume steps over it, next arrival trips.
    const bpAddr = m.getPc() & ~1;
    const bpSlot = m.debug.setBreakpoint(bpAddr);
    check(typeof bpSlot === 'number' && bpSlot >= 0, 'setBreakpoint returns slot');
    m.debug.run();
    for (let i = 0; i < 400 && !m.debug.halted(); i++) m.execute(20000);
    check(m.debug.halted() === true, 'breakpoint trips on arrival');
    check((m.getPc() & ~1) === bpAddr, 'breakpoint: PC == BP address (halt before exec)');
    const trips = m.debug.takeTrip();
    check(trips.length >= 1 && trips[trips.length - 1].kind === 'breakpoint' && trips[trips.length - 1].addr === bpAddr, 'takeTrip: breakpoint triple drained');
    const nOver = m.debug.step();
    check(nOver === 1, 'step-over executes the BP instruction');
    m.debug.clearBreakpoint(bpSlot);
    m.debug.run();
    m.execute(20000);
    check(m.debug.halted() === false, 'resumed free after BP clear');
    // SWD DP register file + AP0 DRW mirror.
    check((m.swdDpRead(0) & 0xFFF) === 0x413, 'DPIDR == F407 IDCODE');
    m.swdDpWrite(0x08, 0xC0000000);
    check((m.swdDpRead(0x08) & 0x30000000) === 0x30000000, 'CTRL/STAT ACKs follow REQs');
    m.memWriteBytes(0x20000040, [0xEF, 0xBE, 0xAD, 0xDE]);
    m.swdDpWrite(0x0C, 0x00000000);
    m.swdApWrite(0, 0x04, 0x20000040); // TAR
    m.swdApWrite(0, 0x00, 0x10); // CSW AddrInc=single
    check(m.swdApRead(0, 0x08) === 0xDEADBEEF, 'AP DRW reads guest memory');
    check(m.swdDpRead(0x0C) === 0xDEADBEEF, 'RDBUFF mirrors AP read');
    check(m.swdApRead(0, 0x04) === 0x20000044, 'TAR post-incremented');
    // FPB guest programming readback (keyed enable + COMP storage).
    m.write32(0xE0002000, 0xA501);
    m.write32(0xE0002008, 0x08000101);
    check(m.read32(0xE0002000) === 0x661, 'FP_CTRL keyed enable readback (0x661)');
    check(m.read32(0xE0002008) === 0x08000101, 'FP_COMP0 storage');
    m.write32(0xE0002000, 0xA500); // keyed disable
    m.close();
}

if (failures) { console.error(`\n${failures} FAILED (test 12)`); process.exit(1); }
