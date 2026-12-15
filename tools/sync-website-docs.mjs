// tools/sync-website-docs.mjs — regenerate website/docs/ from docs/ (single source).
// The Docusaurus site needs front-matter the raw docs don't carry, so this
// script prepends it (titles/descriptions kept here, next to the manifest).
// Run after editing any source doc, together with sync-docs.mjs:
//   node tools/sync-docs.mjs && node tools/sync-website-docs.mjs
import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'fs';
import { dirname, join } from 'path';
import { fileURLToPath } from 'url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const outDir = join(root, 'website', 'docs');

// [source path (repo root), website file, front-matter lines]
const DOCS = [
    ['docs/intro.md', 'intro.md',
        ['slug: /', 'sidebar_position: 1', 'title: Introduction']],
    ['docs/usage.md', 'usage.md',
        ['sidebar_position: 2', 'title: Usage',
         'description: How to run the emulator from the CLI (Node.js) and the browser console.']],
    ['NETWORKING.md', 'networking.md',
        ['sidebar_position: 3', 'title: Networking',
         'description: Ethernet on the emulated F407/F429 — MAC/PHY, filters, PTP, WOL, LwIP sockets, netsim and gateway.']],
    ['docs/boards.md', 'boards.md',
        ['sidebar_position: 3', 'title: Boards',
         'description: Supported STM32F4 boards and chips — what is implemented, what was verified, and what is left.']],
    ['docs/boards/stm32f401.md', 'boards/stm32f401.md', ['title: Board STM32F401']],
    ['docs/boards/stm32f411.md', 'boards/stm32f411.md', ['title: Board STM32F411']],
    ['docs/boards/stm32f407.md', 'boards/stm32f407.md', ['title: Board STM32F407']],
    ['docs/boards/stm32f407ve.md', 'boards/stm32f407ve.md', ['title: Board STM32F407VE/ZE']],
    ['docs/boards/stm32f429.md', 'boards/stm32f429.md', ['title: Board STM32F429']],
    ['docs/boards/stm32f446re.md', 'boards/stm32f446re.md', ['title: Board STM32F446RE']],
    ['docs/boards/stm32f412ce.md', 'boards/stm32f412ce.md', ['title: Board STM32F412CE']],
    ['docs/boards/stm32f417ig.md', 'boards/stm32f417ig.md', ['title: Board STM32F417IG']],
    ['docs/boards/stm32f469i.md', 'boards/stm32f469i.md', ['title: Board STM32F469II']],
    ['docs/boards/stm32f769i.md', 'boards/stm32f769i.md', ['title: Board STM32F769II']],
    ['docs/boards/stm32h742ii.md', 'boards/stm32h742ii.md', ['title: Board STM32H742II']],
    ['docs/boards/stm32h750vb.md', 'boards/stm32h750vb.md', ['title: Board STM32H750VB']],
    ['docs/boards/stm32g491re.md', 'boards/stm32g491re.md', ['title: Board STM32G491RE']],
    ['docs/boards/stm32f042.md', 'boards/stm32f042.md', ['title: Board STM32F042 (CANtact)']],
    ['docs/boards/stm32f072.md', 'boards/stm32f072.md', ['title: Board STM32F072RB']],
    ['docs/boards/stm32g071.md', 'boards/stm32g071.md', ['title: Board STM32G071RB']],
    ['docs/boards/stm32wb09ke.md', 'boards/stm32wb09ke.md', ['title: Board STM32WB09KE']],
    ['docs/boards/stm32f030.md', 'boards/stm32f030.md', ['title: Board STM32F030R8']],
    ['docs/boards/stm32f405rg.md', 'boards/stm32f405rg.md', ['title: Board STM32F405RG']],
    ['docs/boards/stm32f405vg.md', 'boards/stm32f405vg.md', ['title: Board STM32F405VG']],
    ['docs/boards/stm32f415og.md', 'boards/stm32f415og.md', ['title: Board STM32F415OG']],
    ['docs/boards/stm32f756zg.md', 'boards/stm32f756zg.md', ['title: Board STM32F756ZG']],
    ['docs/boards/stm32f413zh.md', 'boards/stm32f413zh.md', ['title: Board STM32F413ZH']],
    ['docs/boards/stm32f767zi.md', 'boards/stm32f767zi.md', ['title: Board STM32F767ZI']],
    ['docs/boards/stm32f765ii.md', 'boards/stm32f765ii.md', ['title: Board STM32F765II']],
    ['docs/boards/stm32g431kb.md', 'boards/stm32g431kb.md', ['title: Board STM32G431KB']],
    ['docs/boards/stm32l432kc.md', 'boards/stm32l432kc.md', ['title: Board STM32L432KC']],
    ['docs/boards/stm32f103cb.md', 'boards/stm32f103cb.md', ['title: Board STM32F103CB']],
    ['docs/boards/stm32f207.md', 'boards/stm32f207.md', ['title: Board STM32F207VE']],
    ['docs/boards/stm32f303.md', 'boards/stm32f303.md', ['title: Board STM32F303RE']],
    ['docs/boards/stm32f746.md', 'boards/stm32f746.md', ['title: Board STM32F746ZI']],
    ['docs/boards/stm32g474re.md', 'boards/stm32g474re.md', ['title: Board STM32G474RE']],
    ['docs/boards/stm32h743zi.md', 'boards/stm32h743zi.md', ['title: Board STM32H743ZI']],
    ['docs/boards/stm32l476.md', 'boards/stm32l476.md', ['title: Board STM32L476RG']],
    ['docs/boards/stm32wb55.md', 'boards/stm32wb55.md', ['title: Board STM32WB55RG']],
    ['docs/boards/stm32u575zi.md', 'boards/stm32u575zi.md', ['title: Board STM32U575ZI']],
    ['docs/boards/stm32u585ai.md', 'boards/stm32u585ai.md', ['title: Board STM32U585AI']],
    ['docs/boards/stm32h563zi.md', 'boards/stm32h563zi.md', ['title: Board STM32H563ZI']],
    ['docs/boards/stm32h573.md', 'boards/stm32h573.md', ['title: Board STM32H573']],
    ['docs/boards/stm32l552ze.md', 'boards/stm32l552ze.md', ['title: Board STM32L552ZE']],
    ['docs/boards/stm32l562.md', 'boards/stm32l562.md', ['title: Board STM32L562']],
    ['docs/boards/stm32n657x0.md', 'boards/stm32n657x0.md', ['title: Board STM32N657X0']],
    ['docs/components.md', 'components.md',
        ['sidebar_position: 3', 'title: Components',
         'description: Public JS API for wiring virtual hardware — LEDs, buttons, displays, ADC channels, SPI/I2C devices.']],
    ['docs/facade.md', 'facade.md',
        ['sidebar_position: 3', 'title: Facade platform API',
         'description: STM32F4 integration surface — event callbacks, DMA controller, display framebuffers, SWD/JTAG shim, power, probe memory.']],
    ['docs/architecture.md', 'architecture.md',
        ['sidebar_position: 4', 'title: Architecture',
         'description: How the STM32F407 emulator is structured — CPU core, Rust peripheral model, JS drivers, and how they communicate.']],
    ['docs/peripherals.md', 'peripherals.md',
        ['sidebar_position: 5', 'title: Peripherals',
         'description: Full implementation matrix of all modeled peripherals (80 rows, 86 model files) — register coverage, behavior level, and firmware coverage.']],
    ['docs/benchmarks.md', 'benchmarks.md',
        ['sidebar_position: 6', 'title: Benchmarks',
         'description: Performance measurements — throughput, soak results, tuning history, and environment reproducibility.']],
    ['docs/mcp.md', 'mcp.md',
        ['sidebar_position: 7', 'title: MCP Server',
         'description: Expose the emulator as Model Context Protocol tools — firmware debugging driven by an AI agent.']],
    ['docs/progress-and-future.md', 'progress-and-future.md',
        ['sidebar_position: 8', 'title: Progress & Future',
         'description: What works today, known limitations, and the implementation roadmap.']],
];

for (const [src, file, fm] of DOCS) {
    const text = readFileSync(join(root, src), 'utf8');
    const dest = join(outDir, file);
    mkdirSync(dirname(dest), { recursive: true });
    writeFileSync(dest, '---\n' + fm.join('\n') + '\n---\n\n' + text);
}
console.log(`synced ${DOCS.length} docs -> website/docs/`);
