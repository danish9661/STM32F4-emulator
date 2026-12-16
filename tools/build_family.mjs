// Build bare-metal demos for the F401/F411/F429 board families (+ F746,
// F446RE, F412CE, F417IG).
// Same sources, family link script (flash/RAM LENGTH) + -DSTACK_TOP.
// Usage: node tools/build_family.mjs [demo...] [--fams=f401,f429]
//   (default: all portable demos, all fams; --fams restricts the fam list
//   so existing fam bins are not rebuilt when adding a new family)
// Requires TOOLCHAIN env (xpack arm-none-eabi) like the Makefiles.
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
// EXPECT_SP values are the Arduino _estack tops (nm-verified on the built
// arduino_board ELFs): f446 0x20020000, f412 0x20040000, f417 0x20020000.
const EXPECT_SP = { f401: '0x20010000', f411: '0x20020000', f429: '0x20040000', f746: '0x20050000', f446: '0x20020000', f412: '0x20040000', f417: '0x20020000', f469: '0x20050000', f769: '0x20060000', h742: '0x24080000', h750: '0x24080000', g491: '0x2001c000', f767: '0x20080000', f413: '0x20050000', f405: '0x20020000', f756: '0x20050000', f405vg: '0x20020000', f415: '0x20020000', f765: '0x20080000', f427: '0x20030000', f439: '0x20030000', f410: '0x20008000' };
const TC = process.env.TOOLCHAIN || (process.env.HOME + '/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-');

const FAMS = {
    f401: { flash: '256K', ram: '64K', sp: '0x20010000' },
    f411: { flash: '512K', ram: '128K', sp: '0x20020000' },
    f429: { flash: '2M', ram: '256K', sp: '0x20040000' },
    // STM32F746ZG (Cortex-M7): 1M flash / 320K RAM @0x20000000, SP top
    // 0x20050000. No DEMOS entry uses it yet — blinky_f746 (firmware/
    // blinky_f746/) is a hand-copy like blinky_f401/f429 and builds via
    // its own Makefile (-mcpu=cortex-m7), not this loop.
    f746: { flash: '1M', ram: '320K', sp: '0x20050000' },
    // STM32F446RE (Nucleo-64): 512K flash / 128K SRAM, SP 0x20020000.
    f446: { flash: '512K', ram: '128K', sp: '0x20020000' },
    // STM32F412CE (BlackPill): 512K flash / 256K SRAM, SP 0x20040000.
    f412: { flash: '512K', ram: '256K', sp: '0x20040000' },
    // STM32F417IG (generic): 1M flash / 128K SRAM (+64K CCM, unused by
    // these link scripts), SP 0x20020000.
    f417: { flash: '1M', ram: '128K', sp: '0x20020000' },
    // STM32F469II (Discovery F469I): F429 silicon + QUADSPI, 2M
    // flash / 320K SRAM (+64K CCM, unused by these link scripts),
    // SP 0x20050000 (ST ldscript _estack). DEMOS below mirror f429.
    f469: { flash: '2M', ram: '320K', sp: '0x20050000' },
    // Round-3 fams: f769 is used by the eth trio (F746-seat demos);
    // h742/h750/g491 are record-only (no DEMOS entry uses them —
    // M7/G4 peripheral seats differ from the F4-seat demos; blinky
    // hand-copies + Arduino builds are their proof). Link RAM is
    // the DTCM/main region; H7 stack tops sit in AXI SRAM.
    f769: { flash: '2M', ram: '384K', sp: '0x20060000' },
    h742: { flash: '2M', ram: '128K', sp: '0x24080000' },
    h750: { flash: '128K', ram: '128K', sp: '0x24080000' },
    g491: { flash: '512K', ram: '112K', sp: '0x2001c000' },
    // Tier-1 round 2: f767 (M7, F746-class + ETH, 2M/512K), f413
    // (M4F, 1.5M/320K, no ETH/LTDC/DCMI), f405 (M4F, 1M/128K, F407
    // minus LTDC/SAI). SP tops nm-verified on the Arduino ELFs.
    f767: { flash: '2M', ram: '512K', sp: '0x20080000' },
    f413: { flash: '1536K', ram: '320K', sp: '0x20050000' },
    f405: { flash: '1M', ram: '128K', sp: '0x20020000' },
    // Round-5 (2026-12-14): f756 = F746-class M7 (eth trio only,
    // like f746 — bare F4-layout demos hang on the new-layout
    // USART); f405vg/f415 = F405-seat M4F (full portable set).
    f756: { flash: '1M', ram: '320K', sp: '0x20050000' },
    f405vg: { flash: '1M', ram: '128K', sp: '0x20020000' },
    f415: { flash: '1M', ram: '128K', sp: '0x20020000' },
    // STM32F765II (PX4 FMU-v5): F767 sibling minus JPEG/DSI, 2M/512K,
    // SP at silicon top 0x20080000 (boards.js record).
    f765: { flash: '2M', ram: '512K', sp: '0x20080000' },
    // Final-boards wave 1 (2026-12-15): F427ZG (1M/192K), F439ZI
    // (2M/192K) F4-classic seats; F410RB minimal die (128K/32K) —
    // only demos whose seat assumptions hold on the minimal map
    // (blinky/fpu_test via explicit DEMOS fams below).
    f427: { flash: '1M', ram: '192K', sp: '0x20030000' },
    f439: { flash: '2M', ram: '192K', sp: '0x20030000' },
    f410: { flash: '128K', ram: '32K', sp: '0x20008000' },
};
// demo -> { fams, flags }  (flags: soft | hard | O0 | freertos)
const DEMOS = {
    adc_demo: {}, pwm_demo: {}, oled_test: {}, tft_test: {}, buzzer_test: {},
    rtc_test: {}, audio_test: {}, audio_play_test: {}, watchdog_demo: {},
    wwdg_demo: {}, wwdg_window_demo: {}, tim_capture_demo: {}, tim_deadtime_test: {},
    spi_flash_test: {}, flash_test: {}, exti_test: {}, rx_interrupt_test: {}, blinky: { fams: ['f401', 'f411', 'f429', 'f446', 'f412', 'f417', 'f469', 'f767', 'f413', 'f405', 'f405vg', 'f415', 'f427', 'f439', 'f410'] },
    freertos_test: { flags: 'freertos', fams: ['f401', 'f411', 'f429', 'f469', 'f446', 'f412', 'f417', 'f413', 'f405', 'f405vg', 'f415'] }, // .testvars now at RAM top-8K (link.ld), so F401's 64K link RAM works
    comprehensive_test: {}, crypto_deep_test: {}, rx_crypto_test: {},
    fpu_test: { flags: 'hard', fams: ['f401', 'f411', 'f429', 'f446', 'f412', 'f417', 'f469', 'f767', 'f413', 'f405', 'f405vg', 'f415', 'f427', 'f439', 'f410'] }, fpu_irq_test: { flags: 'hard' }, mpu_test: {},
    test_firmware: {}, i2s_sai_test: { flags: 'O0' }, spi_tft_test: { flags: 'O0' },
    can_demo: { fams: ['f429', 'f469', 'f446', 'f412', 'f417', 'f767', 'f413', 'f405', 'f405vg', 'f415'] }, can_test: { fams: ['f429', 'f469', 'f446', 'f412', 'f417', 'f767', 'f413', 'f405', 'f405vg', 'f415'] }, can_host_rx: { fams: ['f429', 'f469', 'f446', 'f412', 'f417', 'f767', 'f413', 'f405', 'f405vg', 'f415'] },
    dac_demo: { fams: ['f429', 'f469', 'f446', 'f417', 'f767', 'f413', 'f405', 'f405vg', 'f415'] }, usb_cdc_test: { fams: ['f401', 'f411', 'f429', 'f469', 'f446', 'f412', 'f417', 'f767', 'f413', 'f405', 'f405vg', 'f415'] },
    usb_hid_test: { fams: ['f401', 'f411', 'f429', 'f469', 'f446', 'f412', 'f417', 'f767', 'f413', 'f405', 'f405vg', 'f415'] },
    usb_msc_test: { fams: ['f401', 'f411', 'f429', 'f469', 'f446', 'f412', 'f417', 'f767', 'f413', 'f405', 'f405vg', 'f415'] },
    dma2d_test: { fams: ['f429', 'f469', 'f767'] },
    gpio_k_test: { fams: ['f429', 'f469', 'f417', 'f767'] },
    eth_pins_test: { fams: ['f429', 'f469', 'f417', 'f767', 'f405'] },
    fsmc_test: { fams: ['f429', 'f469', 'f446', 'f412', 'f417', 'f767', 'f413', 'f405', 'f405vg', 'f415'] }, dcmi_test: { fams: ['f429', 'f469', 'f446', 'f417', 'f767', 'f405', 'f405vg', 'f415'] },
    qspi_test: { fams: ['f429', 'f469', 'f446', 'f412', 'f767', 'f413', 'f405', 'f405vg', 'f415'] }, deep_sleep_demo: {}, standby_demo: {}, ltdc_test: { fams: ['f429', 'f469', 'f767'] },
    gap10_sdio: {}, gap10_qspi: {}, gap10_ltdc: {}, gap10_i2c: {}, gap10_dma: {}, gap10_dac: {},
    eth_http: { fams: ['f429', 'f469', 'f746', 'f769', 'f756', 'f417', 'f767', 'f405', 'f405vg', 'f415', 'h742', 'h750', 'f765'], srcs: ['startup.c', 'eth_http.ino'] },
    eth_dhcp: { fams: ['f429', 'f469', 'f746', 'f769', 'f756', 'f417', 'f767', 'f405', 'f405vg', 'f415', 'h742', 'h750', 'f765'], srcs: ['startup.c', 'eth_dhcp.ino'] },
    eth_test: { fams: ['f429', 'f469', 'f746', 'f769', 'f756', 'f417', 'f767', 'f405', 'f405vg', 'f415', 'h742', 'h750', 'f765'] },
    eth_adv: { fams: ['f429', 'f469', 'f417', 'f767', 'f405'] },
    eth_feat_test: { fams: ['f429', 'f469', 'f417', 'f767', 'f405'] },
    lwip_demo: { fams: ['f429', 'f469', 'f417', 'f767', 'f405'], srcs: ['startup.c', 'main.c', 'netif_f4.c', 'lwip_sock.c', 'arch/sys_arch.c',
        'lwip/core/init.c', 'lwip/core/mem.c', 'lwip/core/memp.c', 'lwip/core/netif.c',
        'lwip/core/pbuf.c', 'lwip/core/raw.c', 'lwip/core/stats.c', 'lwip/core/sys.c',
        'lwip/core/tcp.c', 'lwip/core/tcp_in.c', 'lwip/core/tcp_out.c', 'lwip/core/udp.c',
        'lwip/core/timeouts.c', 'lwip/core/def.c', 'lwip/core/inet_chksum.c',
        'lwip/core/dns.c', 'lwip/core/ip.c', 'lwip/core/ipv4/dhcp.c',
        'lwip/core/ipv4/etharp.c', 'lwip/core/ipv4/icmp.c', 'lwip/core/ipv4/ip4.c',
        'lwip/core/ipv4/ip4_addr.c', 'lwip/core/ipv4/ip4_frag.c',
        'lwip/netif/ethernet.c'],
        incs: ['-Ilwip/include', '-fno-builtin'] },    eth_irq_test: { fams: ['f429', 'f469', 'f417', 'f767', 'f405'] },
};
const FREERTOS_SRCS = ['startup.c', 'main.c', 'string.c', 'FreeRTOS/tasks.c', 'FreeRTOS/list.c',
    'FreeRTOS/queue.c', 'FreeRTOS/portable/GCC/ARM_CM3/port.c', 'FreeRTOS/portable/MemMang/heap_4.c'];
const FREERTOS_INC = '-I. -IFreeRTOS/include -IFreeRTOS/portable/GCC/ARM_CM3';
const FREERTOS_LD = '-specs=nosys.specs -specs=nano.specs';

const BASEFLAGS = {
    soft: '-mcpu=cortex-m4 -mthumb -mfloat-abi=soft -O2 -g -ffreestanding -nostdlib -I.',
    hard: '-mcpu=cortex-m4 -mthumb -mfpu=fpv4-sp-d16 -mfloat-abi=hard -O2 -g -ffreestanding -nostdlib -fsingle-precision-constant -Wdouble-promotion -Werror -I.',
    O0: '-mcpu=cortex-m4 -mthumb -mfloat-abi=soft -O0 -g -ffreestanding -nostdlib -I.',
    freertos: `-mcpu=cortex-m4 -mthumb -mfloat-abi=soft -O2 -g -ffreestanding -nostdlib ${FREERTOS_INC}`,
};
const BASELD = {
    soft: '-mcpu=cortex-m4 -mthumb -mfloat-abi=soft -nostdlib -Wl,-gc-sections',
    hard: '-mcpu=cortex-m4 -mthumb -mfpu=fpv4-sp-d16 -mfloat-abi=hard -nostdlib -Wl,-gc-sections',
    O0: '-mcpu=cortex-m4 -mthumb -mfloat-abi=soft -nostdlib -Wl,-gc-sections',
    freertos: `-mcpu=cortex-m4 -mthumb -mfloat-abi=soft -nostdlib -Wl,-gc-sections ${FREERTOS_LD}`,
};

const argv = process.argv.slice(2);
const famArg = argv.find((a) => a.startsWith('--fams='));
const famOnly = famArg ? new Set(famArg.slice('--fams='.length).split(',').filter(Boolean)) : null;
const only = new Set(argv.filter((a) => !a.startsWith('--')));
let fail = 0;
for (const [demo, cfg] of Object.entries(DEMOS)) {
    if (only.size && !only.has(demo)) continue;
    const flags = cfg.flags || 'soft';
    const fams = (cfg.fams || ['f401', 'f411', 'f429', 'f446', 'f412', 'f417', 'f469', 'f767', 'f413', 'f405', 'f405vg', 'f415']).filter((f) => !famOnly || famOnly.has(f));
    // Demos live under firmware/ since the repo restructure; fall back
    // to the historical root-level layout when present.
    const dir = existsSync(`${root}/${demo}/link.ld`) ? `${root}/${demo}` : `${root}/firmware/${demo}`;
    const linkSrc = readFileSync(`${dir}/link.ld`, 'utf8');
    if (!linkSrc.includes('LENGTH')) { console.log(`${demo}: no LENGTH link script, SKIP`); fail++; continue; }
    const srcs = flags === 'freertos' ? FREERTOS_SRCS : (cfg.srcs || ['startup.c', 'main.c']);
    for (const s of srcs) {
        if (!existsSync(`${dir}/${s}`)) { console.log(`${demo}: missing ${s}, SKIP fam loop`); fail++; continue; }
    }
    for (const fam of fams) {
        const F = FAMS[fam];
        const link = linkSrc
            .replace(/(FLASH[^:]*:\s*ORIGIN\s*=\s*0x08000000\s*,\s*LENGTH\s*=\s*)\S+/, `$1${F.flash}`)
            .replace(/(RAM[^:]*:\s*ORIGIN\s*=\s*0x20000000\s*,\s*LENGTH\s*=\s*)\S+/, `$1${F.ram}`);
        writeFileSync(`${dir}/link_${fam}.ld`, link);
        const out = `${demo}_${fam}`;
        try {
            execFileSync(`${TC}gcc`, [...BASEFLAGS[flags].split(' '), ...(cfg.incs || []), `-DSTACK_TOP=${F.sp}`, `-DEXPECT_SP=${EXPECT_SP[fam]}`, ...(fam === 'f746' || fam === 'f769' || fam === 'f756' || fam === 'f767' || fam === 'h742' || fam === 'h750' || fam === 'f765' ? ['-DUSART_NEW_LAYOUT'] : []),
                '-x', 'c', ...srcs, '-x', 'none', ...BASELD[flags].split(' '), '-T', `link_${fam}.ld`, '-o', `${out}.elf`],
                { cwd: dir, stdio: 'pipe' });
            execFileSync(`${TC}objcopy`, ['-O', 'binary', `${out}.elf`, `${out}.bin`], { cwd: dir });
            console.log(`${out}: ok`);
        } catch (e) {
            console.log(`${out}: BUILD FAIL\n${(e.stderr || '').toString().slice(0, 800)}`);
            fail++;
        }
    }
}
process.exit(fail ? 1 : 0);
