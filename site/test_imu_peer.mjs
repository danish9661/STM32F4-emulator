// IMU peer wiring + guest-driven autodetect assertion.
// 1) createEmulator ext_devices.imu registers SPI + I2C regfiles (WHO probes).
// 2) iNav 9.1.0 MATEKF405 (if the hex is present) detects the MPU6000 peer
//    on SPI1/CS=PC2 and lands init writes (PWR_MGMT_1=0x03) — guest-driven
//    proof that WHO_AM_I + the post-WHO reg-0x0C check pass over real SPI.
import { readFileSync, existsSync } from 'fs';
import * as bindings from './vendor/stm32_periph_wasm.js';
import { createEmulator } from './emulator.js';
import { parseIntelHex } from './loaders.js';

const svdXml = readFileSync(new URL('./vendor/stm32f407.svd', import.meta.url), 'utf8');
const wasmBytes = new Uint8Array(readFileSync(new URL('./vendor/stm32_periph_wasm_bg.wasm', import.meta.url)));
let fail = 0;
const check = (name, cond, extra = '') => { console.log(`${cond ? 'PASS' : 'FAIL'} ${name} ${extra}`); if (!cond) fail++; };

// ── 1) wiring probes on blinky ──────────────────────────────────────────
const blinky = new Uint8Array(readFileSync(new URL('../firmware/blinky/blinky.bin', import.meta.url)));
const emu = await createEmulator({
    firmware: blinky, bindings, svdXml, wasmInit: wasmBytes,
    ext_devices: {
        imu: [
            { kind: 'mpu6000', peripheral: 'SPI1', cs: 'PC2' },
            { kind: 'icm42688', transport: 'i2c', peripheral: 'I2C1', address: 0x68 },
        ],
    },
});
check('spi WHO 0x75==0x68', bindings.spi_regfile_get('SPI1', 0x75) === 0x68,
    `got 0x${bindings.spi_regfile_get('SPI1', 0x75).toString(16)}`);
check('spi post-WHO reg 0x0C==0x15', bindings.spi_regfile_get('SPI1', 0x0C) === 0x15);
check('spi accel Z MSB 0x3F==0x40', bindings.spi_regfile_get('SPI1', 0x3F) === 0x40);
check('i2c WHO 0x75==0x47', bindings.i2c_regfile_get('I2C1', 0x75) === 0x47,
    `got 0x${bindings.i2c_regfile_get('I2C1', 0x75).toString(16)}`);
let uart = '';
for (let i = 0; i < 100; i++) { emu.step(100000); uart += emu.drainUart(); if (uart.includes('tick 0')) break; }
check('blinky still boots with imu devices', uart.includes('tick 0'));
emu.close();

// ── 2) guest-driven iNav autodetect ─────────────────────────────────────
const hexCandidates = [
    new URL('../firmware/inav_matekf405/inav_9.1.0_MATEKF405.hex', import.meta.url), // durable copy
    new URL('../../inav_9.1.0_MATEKF405.hex', import.meta.url), // wt layout: main .pw-scratch
    new URL('../.pw-scratch/inav_9.1.0_MATEKF405.hex', import.meta.url), // integrator tree
];
const hexUrl = hexCandidates.find(u => existsSync(u));
if (!hexUrl) {
    console.log('SKIP inav guest autodetect (hex not found)');
} else {
    const img = parseIntelHex(readFileSync(hexUrl, 'utf8'), 0x100000, 0x30000);
    const imu = await createEmulator({
        firmware: img.flash, bindings, svdXml, wasmInit: wasmBytes,
        flash_size: 0x100000, ram_size: 0x30000, enable_irqs: true,
        extra_ram: [{ addr: 0x10000000, size: 0x10000 }],
        ext_devices: { imu: { kind: 'mpu6000', peripheral: 'SPI1', cs: 'PC2' } },
    });
    let inst = 0;
    while (inst < 220e6) { const r = imu.step(100000); inst = r.instCount ?? inst + 100000; imu.drainUart(); }
    const pwr = bindings.spi_regfile_get('SPI1', 0x6B);
    const cfg1b = bindings.spi_regfile_get('SPI1', 0x1B);
    check('inav WHO intact 0x68', bindings.spi_regfile_get('SPI1', 0x75) === 0x68);
    check('inav init landed (PWR_MGMT_1==0x03)', pwr === 0x03, `got 0x${pwr.toString(16)}`);
    check('inav gyro config written (0x1B!=0)', cfg1b !== 0, `got 0x${cfg1b.toString(16)}`);
    imu.close();
}

console.log(fail ? `IMU PEER FAIL (${fail})` : 'IMU PEER PASS');
process.exit(fail ? 1 : 0);
