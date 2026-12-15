// parseElf LMA pin: a PT_LOAD segment whose vaddr is RAM but paddr is in
// FLASH (the classic .data LMA layout ODrive's crt0 copies from) must land
// in the flash image at paddr as well as in RAM at vaddr. Pre-fix the flash
// LMA bytes were zero, so crt0 copied zeros over .data (ODrive fake_otp
// hw-version check then hung in system_init).
// Usage: node site/test_elf_lma.mjs (exit 0 = PASS)
import { parseElf } from './loaders.js';

function buildElf() {
    const buf = new Uint8Array(0x200);
    const dv = new DataView(buf.buffer);
    buf[0] = 0x7F; buf[1] = 0x45; buf[2] = 0x4C; buf[3] = 0x46;
    buf[4] = 1; buf[5] = 1; // 32-bit LE
    dv.setUint16(16, 2, true); // ET_EXEC
    dv.setUint16(18, 40, true); // EM_ARM
    dv.setUint32(20, 1, true);
    dv.setUint32(24, 0x08000001, true); // entry
    dv.setUint32(28, 52, true); // e_phoff
    dv.setUint16(40, 52, true);
    dv.setUint16(42, 32, true); // e_phentsize
    dv.setUint16(44, 2, true); // e_phnum
    // PH1: flash code at 0x08000000, 8 bytes (vector table stub)
    let o = 52;
    dv.setUint32(o + 0, 1, true); dv.setUint32(o + 4, 0x100, true);
    dv.setUint32(o + 8, 0x08000000, true); dv.setUint32(o + 12, 0x08000000, true);
    dv.setUint32(o + 16, 8, true); dv.setUint32(o + 20, 8, true);
    // PH2: .data VMA RAM 0x20000000, LMA flash 0x08000100, payload 3,6,56,0xA5
    o = 52 + 32;
    dv.setUint32(o + 0, 1, true); dv.setUint32(o + 4, 0x108, true);
    dv.setUint32(o + 8, 0x20000000, true); dv.setUint32(o + 12, 0x08000100, true);
    dv.setUint32(o + 16, 4, true); dv.setUint32(o + 20, 4, true);
    dv.setUint32(0x100, 0x20020000, true); dv.setUint32(0x104, 0x08000001, true);
    buf[0x108] = 3; buf[0x109] = 6; buf[0x10A] = 56; buf[0x10B] = 0xA5;
    return buf;
}

let fails = 0;
const check = (name, cond) => { console.log(`${cond ? 'PASS' : 'FAIL'} ${name}`); if (!cond) fails++; };

const img = parseElf(buildElf(), 0x100000, 0x20000);
check('flash image present', !!img.flash);
check('LMA bytes land in flash at paddr', img.flash && img.flash[0x100] === 3 && img.flash[0x101] === 6 && img.flash[0x102] === 56 && img.flash[0x103] === 0xA5);
check('RAM preload carries segment at vaddr', !!img.ram && img.ram[0] === 3 && img.ram[1] === 6 && img.ram[2] === 56 && img.ram[3] === 0xA5);
check('extraMem carries segment', img.extraMem.length === 1 && img.extraMem[0].addr === 0x20000000);
check('code segment intact', img.flash && img.flash[0] === 0x00 && img.flash[4] === 0x01);

console.log(fails === 0 ? 'ELF-LMA PASS' : `ELF-LMA FAIL (${fails})`);
process.exit(fails === 0 ? 0 : 1);
