// NRF24 air-pair e2e (FEATURES limitation #8 residual): ONE system
// (single createEmulator — wasm globals are per-process, §9) carries
// TWO nRF24 register-file peers: node A on SPI1/CS=PA4, node B on
// SPI2/CS=PB12. Real guest firmware (firmware/nrf_air_test) drives
// both radios over real SPI and asserts the air semantics on the
// STATUS/FIFO_STATUS surface: payload-exact delivery on matched
// RF_CH+addr, TX_DS/RX_DR, wrong-channel MAX_RT with retained head,
// NOACK fire-and-forget. The Rust-side radio environment
// (spi_regfile.rs) links the peers at registration — no JS pumping.
import { readFileSync } from 'fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';

const svdXml = readFileSync(new URL('./vendor/stm32f407.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
const fw = new Uint8Array(readFileSync(new URL('../firmware/nrf_air_test/nrf_air_test.bin', import.meta.url)));

const rfInit = [0x08, 0x3F, 0x03, 0x03, 0x03, 0x02, 0x0E, 0x0E]; // FE §62 seed
const emu = await createEmulator({
    firmware: fw, bindings, svdXml, wasmInit: wasmBytes,
    ext_devices: {
        spiRegfiles: [
            { peripheral: 'SPI1', cs: 'PA4', size: 32, init: rfInit, status: 0, framing: 'nrf24' },
            { peripheral: 'SPI2', cs: 'PB12', size: 32, init: rfInit, status: 0, framing: 'nrf24' },
        ],
    },
});

let uart = '', done = false;
for (let i = 0; i < 4000 && !done; i++) {
    emu.step(50000);
    uart += emu.drainUart();
    if (uart.includes('NRF AIR DONE')) done = true;
}
console.log(uart);

const need = [
    'A TX_DS set', 'A TX_DS via R_REGISTER STATUS', 'A TX FIFO empty (FIFO_STATUS)',
    'B RX_DR set', 'B RX_P_PIPE == 0', 'B R_RX_PL_WID == 5', 'B payload exact PING!',
    'B drained status 0x0E', 'B RX_EMPTY after pop', 'A TX_DS W1C cleared',
    'A MAX_RT set', 'A TX_DS clear', 'A head retained (TX not empty)',
    'B nothing delivered', 'A recovered after FLUSH+W1C',
    'A TX_DS set (noack)', 'A MAX_RT clear (noack)', 'A TX FIFO empty (noack)', 'B still nothing',
];
let fail = 0;
const check = (name, cond, extra = '') => { console.log(`${cond ? 'PASS' : 'FAIL'} ${name} ${extra}`); if (!cond) fail++; };
check('guest reached NRF AIR DONE', done);
for (const n of need) check(`marker: ${n}`, uart.includes(`PASS ${n}`));
check('no guest FAIL lines', !uart.includes('FAIL '), uart.includes('fail=00') ? '' : '(fail count nonzero)');
// Host-side register probes: both radios still answer on their own bus.
check('SPI1 RF_CH==0x28 (restored/written)', bindings.spi_regfile_get('SPI1', 0x05) === 0x28,
    `got 0x${bindings.spi_regfile_get('SPI1', 0x05).toString(16)}`);
check('SPI2 RF_CH==0x28', bindings.spi_regfile_get('SPI2', 0x05) === 0x28,
    `got 0x${bindings.spi_regfile_get('SPI2', 0x05).toString(16)}`);
check('SPI2 CONFIG==0x0B (PRX seed landed)', bindings.spi_regfile_get('SPI2', 0x00) === 0x0B);

console.log(fail ? `NRF24 AIR FAIL (${fail})` : 'NRF24 AIR PASS');
emu.close();
process.exit(fail ? 1 : 0);
