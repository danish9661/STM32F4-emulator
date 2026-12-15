// tools/sync-docs.mjs — copy user-facing markdown into site/docs-src/ so the
// static site (GitHub Pages serves ONLY site/) renders docs live.
// Run after editing any source doc, then commit the result together:
//   node tools/sync-docs.mjs
import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'fs';
import { dirname, join } from 'path';
import { fileURLToPath } from 'url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const outDir = join(root, 'site', 'docs-src');
if (!existsSync(outDir)) mkdirSync(outDir, { recursive: true });

// [source path (repo root), site file, title, blurb]
const DOCS = [
    ['docs/intro.md', 'intro.md', 'Introduction', 'What this is, try-it links, boards overview'],
    ['docs/usage.md', 'usage.md', 'Usage guide', 'Console, CLI, firmware loading, options'],
    ['docs/boards.md', 'boards.md', 'Boards & chips', 'Variant table, verification matrix, preset wiring'],
    ['docs/boards/stm32f401.md', 'boards/stm32f401.md', 'Board: STM32F401', '37 presets, no CAN/ETH, BlackPill + Nucleo'],
    ['docs/boards/stm32f411.md', 'boards/stm32f411.md', 'Board: STM32F411', '37 presets, F401 + SPI5'],
    ['docs/boards/stm32f407.md', 'boards/stm32f407.md', 'Board: STM32F407', 'Reference target, 72 presets, feature matrix'],
    ['docs/boards/stm32f407ve.md', 'boards/stm32f407ve.md', 'Board: F407VE/ZE', '512K package, 73 presets'],
    ['docs/boards/stm32f429.md', 'boards/stm32f429.md', 'Board: STM32F429', 'DMA2D/LTDC/Ethernet proofs, 59 presets'],
    ['docs/boards/stm32f446re.md', 'boards/stm32f446re.md', 'Board: STM32F446RE', 'Nucleo-64, FMC/QUADSPI/SAI, no ETH'],
    ['docs/boards/stm32f412ce.md', 'boards/stm32f412ce.md', 'Board: STM32F412CE', 'BlackPill 256K RAM, CAN/RNG/DFSDM'],
    ['docs/boards/stm32f417ig.md', 'boards/stm32f417ig.md', 'Board: STM32F417IG', 'F407 + GPIOI/J/K, Ethernet'],
    ['docs/boards/stm32f469i.md', 'boards/stm32f469i.md', 'Board: STM32F469II', 'Discovery, F429 + QUADSPI, full family'],
    ['docs/boards/stm32f769i.md', 'boards/stm32f769i.md', 'Board: STM32F769II', 'Discovery M7, LTDC/JPEG/Ethernet trio'],
    ['docs/boards/stm32h742ii.md', 'boards/stm32h742ii.md', 'Board: STM32H742II', 'H743-identical SVD, Arduino proof'],
    ['docs/boards/stm32h750vb.md', 'boards/stm32h750vb.md', 'Board: STM32H750VB', 'WeAct 128K flash, merged ETH block'],
    ['docs/boards/stm32g491re.md', 'boards/stm32g491re.md', 'Board: STM32G491RE', 'G474-reduced Nucleo-64, 112K SRAM'],
    ['docs/boards/stm32f042.md', 'boards/stm32f042.md', 'Board: STM32F042 (CANtact)', 'Cortex-M0 strict, bxCAN loopback proof'],
    ['docs/boards/stm32f072.md', 'boards/stm32f072.md', 'Board: STM32F072RB', 'Nucleo-64 Cortex-M0, F0x2 map'],
    ['docs/boards/stm32g071.md', 'boards/stm32g071.md', 'Board: STM32G071RB', 'Nucleo-64 Cortex-M0+, G0 RCC/DMA flips'],
    ['docs/boards/stm32wb09ke.md', 'boards/stm32wb09ke.md', 'Board: STM32WB09KE', 'Nucleo-64 Cortex-M0+ BLE, PWRC/RCC flips, flash @0x10040000'],
    ['docs/boards/stm32f030.md', 'boards/stm32f030.md', 'Board: STM32F030R8', 'Nucleo-64 Cortex-M0, F0x0 map'],
    ['docs/boards/stm32f405rg.md', 'boards/stm32f405rg.md', 'Board: STM32F405RG', 'Generic Betaflight chip, F407 minus LTDC/SAI'],
    ['docs/boards/stm32f405vg.md', 'boards/stm32f405vg.md', 'Board: STM32F405VG', 'Betaflight LQFP100 sibling, shared F405 map'],
    ['docs/boards/stm32f415og.md', 'boards/stm32f415og.md', 'Board: STM32F415OG', 'F405-census-identical generic, Ethernet'],
    ['docs/boards/stm32f756zg.md', 'boards/stm32f756zg.md', 'Board: STM32F756ZG', 'Nucleo-144 M7, F746 census-twin, Ethernet/LTDC'],
    ['docs/boards/stm32f413zh.md', 'boards/stm32f413zh.md', 'Board: STM32F413ZH', 'Nucleo-144, DFSDM1/2, no Ethernet'],
    ['docs/boards/stm32f767zi.md', 'boards/stm32f767zi.md', 'Board: STM32F767ZI', 'Nucleo-144 M7, Ethernet/LTDC/JPEG'],
    ['docs/boards/stm32f765ii.md', 'boards/stm32f765ii.md', 'Board: STM32F765II', 'Generic M7, PX4 FMU-v5 target, Ethernet/LTDC'],
    ['docs/boards/stm32g431kb.md', 'boards/stm32g431kb.md', 'Board: STM32G431KB', 'Nucleo-32 G4 small die'],
    ['docs/boards/stm32l432kc.md', 'boards/stm32l432kc.md', 'Board: STM32L432KC', 'Nucleo-32 L4 small die, TB-off preset'],
    ['docs/boards/stm32f103cb.md', 'boards/stm32f103cb.md', 'Board: STM32F103CB', 'Blue Pill F1 pilot, strict_cm3 (stub)'],
    ['docs/boards/stm32f207.md', 'boards/stm32f207.md', 'Board: STM32F207VE', 'Cortex-M3, F4 library carry-over (stub)'],
    ['docs/boards/stm32f303.md', 'boards/stm32f303.md', 'Board: STM32F303RE', 'Mixed-signal Nucleo-64 (stub)'],
    ['docs/boards/stm32f746.md', 'boards/stm32f746.md', 'Board: STM32F746ZI', 'Nucleo-144 M7, LTDC/Ethernet (stub)'],
    ['docs/boards/stm32g474re.md', 'boards/stm32g474re.md', 'Board: STM32G474RE', 'Nucleo-64, HRTIM/CORDIC/FMAC (stub)'],
    ['docs/boards/stm32h743zi.md', 'boards/stm32h743zi.md', 'Board: STM32H743ZI', 'Nucleo-144 M7, DP-FPU (stub)'],
    ['docs/boards/stm32l476.md', 'boards/stm32l476.md', 'Board: STM32L476RG', 'Nucleo-64 L4 (stub)'],
    ['docs/boards/stm32wb55.md', 'boards/stm32wb55.md', 'Board: STM32WB55RG', 'Dual-core CM4+CM0+ (stub)'],
    ['docs/boards/stm32u575zi.md', 'boards/stm32u575zi.md', 'Board: STM32U575ZI', 'Cortex-M33 TZ, GTZC storage'],
    ['docs/boards/stm32u585ai.md', 'boards/stm32u585ai.md', 'Board: STM32U585AI', 'U575 sibling, CM33 TZ'],
    ['docs/boards/stm32h563zi.md', 'boards/stm32h563zi.md', 'Board: STM32H563ZI', 'Cortex-M33 TZ, ICACHE/DCACHE storage'],
    ['docs/boards/stm32h573.md', 'boards/stm32h573.md', 'Board: STM32H573', 'H563 sibling, CM33 TZ'],
    ['docs/boards/stm32l552ze.md', 'boards/stm32l552ze.md', 'Board: STM32L552ZE', 'Cortex-M33 TZ, single GTZC'],
    ['docs/boards/stm32l562.md', 'boards/stm32l562.md', 'Board: STM32L562', 'L552 sibling, CM33 TZ'],
    ['docs/boards/stm32n657x0.md', 'boards/stm32n657x0.md', 'Board: STM32N657X0', 'Cortex-M55, XSPI/AXISRAM, census pin'],
    ['NETWORKING.md', 'networking.md', 'Networking / Ethernet', 'Per-board support matrix, bridge + gateway'],
    ['docs/peripherals.md', 'peripherals.md', 'Peripheral coverage', 'Model depth per peripheral, IRQs, gaps'],
    ['docs/architecture.md', 'architecture.md', 'Architecture', 'CPU core, driver, stepping, performance'],
    ['docs/components.md', 'components.md', 'Components / devices', 'OLED, TFT, buzzer, RTC panels'],
    ['docs/facade.md', 'facade.md', 'Facade platform API', 'STM32F4 callbacks, DMA, display, debug, power'],
    ['docs/benchmarks.md', 'benchmarks.md', 'Benchmarks', 'MIPS, soak results, gateway throughput'],
    ['docs/mcp.md', 'mcp.md', 'MCP / AI usage', 'Driving the emulator from AI agents'],
    ['docs/progress-and-future.md', 'progress-and-future.md', 'Progress & future', 'Changelog direction, open items'],
];

const manifest = [];
for (const [src, file, title, blurb] of DOCS) {
    const text = readFileSync(join(root, src), 'utf8');
    const dest = join(outDir, file);
    mkdirSync(dirname(dest), { recursive: true });
    writeFileSync(dest, text);
    manifest.push({ file, title, blurb });
}
writeFileSync(join(root, 'site', 'docs.json'), JSON.stringify(manifest, null, 1) + '\n');
console.log(`synced ${manifest.length} docs -> site/docs-src/ + site/docs.json`);
