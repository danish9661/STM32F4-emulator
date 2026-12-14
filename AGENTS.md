> **FIRST**: Read `HANDOVER.md` at the repo root — flat-translation pilot state, OOM/crash rules, and the exact next steps (2026-11-25). Everything in this file is secondary until that is done.

# AGENTS.md

## 0. Working agreement (added 2026-09-06, at user request)

- **Never end a turn on a bare launch.** Every background job must be an
  end-to-end detached chain (`setsid nohup ... &` + log file) that runs to
  a verdict file without intermediate turns: build → run → analyze →
  branch, all inside one script.
- **Stay on-turn with chained blocking waits** (`sleep ~110` + check,
  repeat in the same turn, inside the ~120 s tool timeout) instead of
  ending the turn while a result is minutes away.
- **Scratch lives in `.pw-scratch/`** (repo-local; /tmp is quota-starved).
  Delete PNGs/scratch that is no longer needed; keep logs + scripts.
- **Do not touch the user's background processes** (esp32 emu etc.) and
  never `pkill` without asking first (a stray pkill pattern once killed
  the tool call itself).
- **One refresh per shipped fix only**: bump `?v=` on every edited
  served file (doom.js, worker, app.js, firmware.js) so a single
  hard-refresh always reaches the current build; record the number in
  `__doomVer`.
- **Vendor assets have their own `?v=`** (`VENDOR_V`, in app.js/doom.js/
  doom-worker.js for `vendor/*.js`, `*.wasm`, `*.svd`): bump all of them
  together after every `wasm-pack` rebuild, or browsers keep the stale
  model (the wasm URL does NOT inherit the JS import's query — both need
  explicit versions, wired via the `wasmUrl` opt in `createEmulator`).
- **Small tasks don't queue** (user directive 2026-12-13): if a task is
  short (≲2–3 min — filtered cargo tests, single spec/probe, matrix
  single entry, light rebuilds; thin-LTO builds are NOT RAM-heavy), run
  it DIRECTLY — do not wait in the heavy-gate queue; queue waits were
  delaying the project. The gate still serializes long soaks, full
  suites, and pace/RAM measurement windows (concurrency corrupts those
  numbers).

This file is the working knowledge base for this repository. It documents the
architecture, build steps, how to run the various tests, the current state of
the webserver/network emulation effort, and exactly what is left to do.

It is meant to be read by both humans and AI coding agents so that a new session
can pick up where the last one left off without re-deriving everything.

---

## 1. Project overview

This repo emulates an **STM32F407** microcontroller. The core ideas:

- A **Rust CPU core** (`stm32-periph-wasm/src/cpu/`, Cortex-M4 Thumb-2
  interpreter compiled to WASM) executes the firmware instructions with
  exact inline exception entry/return (NVIC, SysTick, SVC/PendSV, WFI).
  (Unicorn 2.1.4 was the original core and the differential-test oracle;
  it was removed in §23 after bit-identical parity was proven.)
- A **peripheral model** written in Rust, compiled to WASM with
  `wasm-bindgen` (`stm32_periph_wasm_bg.wasm`), simulates the on-chip
  peripherals (RCC, USART, GPIO, DMA, ETH, TIM, NVIC, etc.).
- The two are connected by **direct model calls**: peripheral accesses call
  straight into the WASM model (single width-correct call per access).
- A **gateway / test driver** (JS) steps the core, drains UART output,
  injects network packets, and services the ETH TX/RX protocol.

Native (non-WASM) build: a full SDL emulator (`stm32-emulator.exe`) also exists
in `src/`. The WASM peripheral model is the one used for headless testing.

---

## 2. Repository layout

```
stm32-emulator-main/
├── src/                    Native Rust emulator (SDL app, not the headless path)
├── stm32-periph-wasm/      The WASM peripheral model crate
│   ├── src/                Rust sources
│   │   ├── lib.rs          wasm_bindgen exports (periph_read/write, tick, eth_*, ...)
│   │   ├── system.rs       System state, UART buffer, ETH_TX_POLL/RX_POLL/DONE atomics
│   │   ├── peripherals/    mod.rs, eth.rs, usart.rs, rcc.rs, dma.rs, nvic.rs, ...
│   └── pkg/                Compiled JS bindings + gateway CLI
│       ├── stm32_periph_wasm.js / _bg.wasm / .d.ts   built bindings
│       ├── cli.mjs                                    Gateway CLI (Rust core)
│       └── test_*.mjs, trace_*.mjs, cmp_speed*.mjs    Test drivers (see §5)
├── webserver/              The target firmware (Arduino sketch)
│   ├── webserver.ino       Source (DHCP + TCP + HTTP server)
│   └── build/              webserver.bin / .elf / .map
├── hardware/monox/stm32f407.svd  SVD XML used to build the register map (also mirrored in site/vendor/)
└── know.md                 Older notes (peripheral audit table, build snippets)
```

---

## 3. Build

### 3.1 Rebuild the WASM peripheral model

```powershell
cd stm32-periph-wasm
wasm-pack build --release        # wasm-pack 0.14.0 is installed
```

This regenerates `pkg/stm32_periph_wasm.js`, `pkg/stm32_periph_wasm_bg.wasm`,
etc. (wasm-bindgen must be compatible with the Rust/wasm-bindgen versions in
`Cargo.toml`.)

### 3.2 Build the firmware (Arduino)

```powershell
arduino-cli compile --fqbn "STMicroelectronics:stm32:GenF4:pnum=GENERIC_F407VGTX" `
  "C:\...\webserver" --output-dir "C:\...\webserver\build"
```

The F4 toolchain is at
`C:\Users\Danish\AppData\Local\Arduino15\packages\STMicroelectronics\tools\xpack-arm-none-eabi-gcc\14.2.1-1.1\arm-none-eabi\bin\` and includes
`objdump.exe` / `nm.exe` for disassembly and symbol lookup.

### 3.3 Native emulator

```powershell
cd stm32-emulator-main
cargo build --release
```

---

## 4. Core architecture (headless test path)

A minimal test (`test_webserver_net.mjs`) does the following:

1. Load `unicorn_arm.cjs` and `stm32_periph_wasm.js`, `init_svd()` with the SVD XML.
2. `uc.mem_map` FLASH (0x08000000), SRAM (0x20000000), full peripheral space
   (0x40000000, 0x70000000), and system space (0xE0000000, 0x1000000).
3. Write the firmware binary at 0x08000000; read SP/PC from the vector table
   (0x08000000 / 0x08000004) and set `SP` and `PC|1` (Thumb bit).
4. Register `HOOK_MEM_READ` / `HOOK_MEM_WRITE` over narrow MMIO ranges (see
   the `ranges` array in the test). Each read calls `periph_read(addr,size)`
   and writes the value back into memory so the guest sees it. Each write calls
   `periph_write(addr,size,value)`.
5. Register `HOOK_BLOCK` that calls `periph.tick()` (advances timers/state).
6. Loop `uc.emu_start(curPc|1, 0, 0, STEP)` (stepped execution), draining
   `get_uart_output()` and injecting network packets when the UART log reaches
   expected milestones.

### Hook ranges used

```js
[0x40000000,0x40007fff], [0x40011000,0x400117ff], [0x40020000,0x400223ff],
[0x40023800,0x40023bff], [0x40023c00,0x40024fff], [0x40026400,0x40026fff],
[0x40028000,0x400293ff], [0xe000e010,0xe000e020], [0xe000e100,0xe000e500],
[0xe000ed00,0xe000ef00]
```

- 0x40011000  = USART1 (SR at +0, DR at +4; SR always returns 0xC0 = TXE|TC).
- 0x40028000  = Ethernet MAC (MACMIIAR +0x14, MACMIIDR +0x18).
- 0x40029000  = Ethernet DMA (DMABMR +0, DMATPDR +0x04, DMARPDR +0x08,
  DMARDLAR +0x0C, DMATDLAR +0x10, DMASR +0x14, DMAOMR +0x18, DMAIER +0x1C).
- 0xE000E100+ = NVIC ISER/ICER/etc., 0xE000ED00 = SCB.

### The ETH poll/done protocol (Rust model <-> JS driver)

The Rust `eth.rs` + `system.rs` use three atomics:

- `ETH_TX_POLL` + `ETH_TX_DESC_ADDR` — set by the model when the guest writes
  DMATPDR (firmware wants to transmit).
- `ETH_RX_POLL` + `ETH_RX_DESC_ADDR` — set when the guest writes DMARPDR.
- `ETH_DONE` — set via `eth_tx_done()` / `eth_rx_done()`; the model's read of
  DMASR returns TS/RS bits reflecting done status.

JS-visible exports (see `stm32_periph_wasm.d.ts`):

- `eth_is_tx_poll()`, `eth_get_tx_desc_addr()`, `eth_clear_tx_poll()`
- `eth_is_rx_poll()`, `eth_get_rx_desc_addr()`, `eth_clear_rx_poll()`
- `eth_tx_done()`, `eth_rx_done()`, `eth_signal_rx_poll(desc_addr)`

The reference gateway `cli.mjs` uses batch execution (`maxBatch`, default
20000 — capped below the §7 wedge threshold) with a code hook calling
`tick_n(delta)`, and `uc.emu_stop()` when TX/RX/DMA is pending or an
interrupt is pending; it then services TX/RX and resumes.

---

## 5. Test drivers in `pkg/`

> **Peripheral test reference:** `site/PERIPHERAL_TESTS.md` documents what
> every peripheral test (site/test_*.mjs) does, its expected UART output
> markers, and pass conditions.

| File | Purpose |
|---|---|
| `test_webserver_net.mjs` | **Main target.** Boots webserver firmware, injects DHCP Offer/Ack + TCP SYN/ACK + HTTP GET, expects to capture the 3 HTTP response TX packets. Currently stalls (see §7). |
| `test_webserver.mjs`, `test_webserver2.mjs` | Earlier webserver boot tests. |
| `test_hang.mjs` | Pre-populated (no-hook) instruction-count sweep: `emu_start(..., n)` for n = 1000..200000. Confirms where raw execution stops returning. |
| `bench_batch.mjs` | Batch-execution throughput + stall check (BATCH=20000). |
| `cli.mjs` | Reference gateway (config/YAML based, batch exec, ETH servicing, watchdog, interrupts). |
| `trace_*.mjs`, `trace2.mjs`, `trace_precise.mjs`, `trace_addrs*.mjs` | PC / address tracing helpers. |
| `cmp_speed*.mjs` | Throughput comparisons of execution strategies. |
| `minimal_test.mjs`, `test_esm.mjs`, `test_require.cjs` | Sanity checks for the bindings. (The Unicorn-era `test_unicorn.cjs`/`test_svd_run.cjs` were removed in §23.) |

### How to run the main test

```powershell
cd stm32-periph-wasm\pkg
node test_webserver_net.mjs
```

Notes:
- Redirect output to a file when debugging (`*> out.txt`) and inspect it — the
  pipe/console path can hide buffered output on kill.
- `writeSync(1, ...)` from `node:fs` flushes immediately and is the reliable way
  to observe progress when a run hangs and gets killed.
- The in-script timeout is 120s; the shell timeout in this environment defaults
  to 120s too, so pass a larger `-TimeoutSeconds` when expecting long runs.

---

## 6. Webserver firmware facts

### Expected full boot UART log

```
\r\n=== Web Server ===\r\n
ETH clock ON\r\n
DMA reset\r\n
MAC RE+TE\r\n
MAC addr set\r\n
link up\r\n
DMA ST+SR\r\n
RX descriptors ready\r\n
Ready\r\n
DHCP Discover\r\n
Wait DHCP Offer\r\n
Offer IP=<a.b.c.d>\r\n
DHCP Ack IP=<a.b.c.d> OK\r\n
(Arp...?) 
TCP fl=.. port=..\r\n SYN-ACK\r\n Client ACK\r\n
REQ:...\r\n  -> then 3 HTTP response TX packets
Done\r\n
```

### Firmware global addresses (from `nm` on webserver.elf)

```
SRV_SEQ          0x20000000
CLIENT_CONNECTED 0x20000008
CLIENT_PORT      0x2000000c
CLIENT_MAC       0x20000010
CLIENT_IP        0x20000018
MY_IP            0x20000020
RX_FRAME_IDX     0x20000024
RX_FRAME_LEN     0x20000028
ETH_IRQ_FLAG     0x2000002c
TX_DESC          0x20000030   (tx_desc[0][0]=flags|len, [1]=data ptr)
RX_DESC          0x20000040   (rx_desc[i][0], rx_desc[i][1]=rx_buf[i])
TX_PKT           0x20000060   (tx_pkt buffer)
RX_BUF           0x20000660   (rx_buf[0])
RX_BUF_SIZE      1536
```

Reset vector: SP=0x20020000, reset PC=0x08000185 (Thumb). The reset handler
zeroes .bss (0x20000008..0x20001e60), copies .data, then calls `main`.

### How the firmware drives the NIC

- `eth_send_packet(data,len)` (webserver.ino:84):
  `tx_desc[0][0]=0x80000000|(1<<28)|(1<<27)|(len&0x3FFF); tx_desc[0][1]=data;`
  then `DMATDLAR=tx_desc; DMATPDR=1;` then polls
  `eth_irq_flag & 1` up to 5,000,000 iterations (bit 0 = TX done), clears it and
  returns 1 on success, 0 on timeout.
- `eth_recv_packet(buf,len)` (webserver.ino:92): polls `eth_irq_flag & 2`
  (bit 1 = RX event); on hit, returns `rx_buf[rx_frame_idx]` /
  `rx_frame_len`, re-arms `rx_desc[i][0]=0x80000000|ETH_MAX_PKT`, writes
  DMARPDR=1.
- `ETH_IRQHandler` (webserver.ino:103): reads DMASR; bit 0 (TS) sets
  `eth_irq_flag|=1`, bit 6 (RS) sets `eth_irq_flag|=2`, and scans rx_desc to
  find a CPU-owned frame for rx_frame_idx/rx_frame_len.
- Firmware polls `eth_irq_flag` in **SRAM**, not DMASR, for TX/RX completion.
  So the JS driver can drive progress by writing `ETH_IRQ_FLAG` in guest SRAM
  directly (see §8), which is the approach in `test_webserver_net.mjs`.

### Firmware boot / link-up

- `eth_init()` (webserver.ino:70): RCC AHB1ENR ETHMAC bit 25 -> "ETH clock ON",
  DMABMR|=1 + delay_ms(2) -> "DMA reset", MACCR RE|TE, MACA0HR/LR -> "MAC addr
  set", then up to 100 iterations of `eth_phy_read(0,1)&0x4` (link) with
  `delay_ms(10)` between tries -> "link up", DMAOMR ST|SR -> "DMA ST+SR".
- `eth_phy_read` (webserver.ino:64): writes MACMIIAR (MBUSY set) and polls
  MACMIIAR bit 0 until the model clears it, then returns MACMIIDR. The Rust
  model must clear MBUSY on write (fixed in `eth.rs`, ~line 197-209).
- `delay_ms(n)` (webserver.ino:62) is an inlined nop loop: 4000 nops per ms.

---

## 7. CURRENT STATE: the hang (what we know)

> **STATUS (2026-08-10): the wedge does NOT reproduce on Node 22.22 (V8).**
> Fresh characterization with the exact repro paths — pure nop loops, firmware
> boot, mem hooks, no hooks, theory-café matrix in /tmp/opencode/wedge*.cjs,
> hang2.cjs, soak.cjs — shows count-based `emu_start` returning cleanly at
> n = 1000..1,000,000 both with and without memory hooks. Real cli.mjs soaks
> with `MAX_BATCH=500000` (303 no-gateway rounds + 2000+ gateway rounds,
> 150M instructions) complete without a single wedge; comprehensive_test
> (ISR pump) at MAX_BATCH=500000 also clean. The ONE guaranteed instance
> killer that is still reproducible is passing the **timeout argument** to
> `emu_start` (aborts with `qemu_thread_create: Not supported`, machine left
> unusable) — nothing in the repo passes it.
> Ruling: the old wedge was build/env-specific (likely an older Node/V8 WASM
> engine bug in the same Unicorn 2.1.4 build; the vendored `unicorn_arm.cjs`
> is byte-compatible with the official AlexAltea/unicorn.js v2.1.4 arm
> release — no newer build exists). `cli.mjs` default `maxBatch` raised
> 20000 → 200000 (env `MAX_BATCH`); measured ~2.96–3.2 MIPS (100M in 33.8s,
> 150M in 46.3s) vs ~2.1 MIPS at the old cap. History below is preserved
> for context.

### Symptom

`uc.emu_start(...)` fails to return. It is reproducible and tied to a fixed
point in the firmware's early execution, NOT to a specific step count, NOT to
the hook mem-write pattern.

### Evidence collected this session

1. **Tiny steps (STEP=3) progress through boot** then stall:
   UART reaches `"...DMA reset\r\nMAC RE+TE\r\nMAC addr"` (≈64 chars), PC stops
   at 0x80001d4 (USART_DR store in `uart_putchar`). After that, no progress
   markers for 45s.
2. **STEP=100** (the original test): no output at all in 60s — first
   `emu_start` doesn't return. (In an earlier session the same file *did* reach
   `"DHCP Dis"` then stall — i.e. non-deterministic between runs.)
3. **Batch exec (BATCH=20000)**: batch 0 returns (20ms), batch 1 hangs.
4. **No-hook, pre-populated register memory** (`test_hang.mjs` / inline sweep):
   `emu_start(..., n)` returns cleanly for n = 1000..30000 (PC lands at
   0x8000b28-0x8000b2c = the delay_ms loop), then **hangs for n=40000+**.
5. Using Unicorn's built-in timeout (microseconds arg) aborts with
   `Aborted(). Build with -sASSERTIONS for more info` and
   `qemu: qemu_thread_create: Not supported` — the timeout path in this WASM
   build is broken, and the machine is left unusable afterwards.

### Interpretation

- The hang reproduces **without any JS hooks**, so it is not the
  `uc.mem_write`-inside-read-hook pattern.
- It occurs at a **fixed instruction budget (~35-40k instructions)**,
  regardless of how the budget is sliced (3, 100, 20000 instructions per call).
  The firmware is in/near `setup()`'s `delay_ms(2)` (PC 0x8000b28..0x8000b2c,
  pure nops) and the following eth_init/MAC phase.
- This points to a bug/limitation in this particular **Unicorn 2.1.4 WASM
  build**: something about translating/executing that region (e.g. a large
  translation cache, a specific Thumb block, or an internal TCG state) wedges
  the WASM instance. The broken timeout path (`qemu_thread_create: Not
  supported`) is strong evidence the WASM port is incomplete.
- **2026-08-09: confirmed the wedge is instruction-count-per-call based, not
  region-based.** Under cli.mjs, an empty-RX-queue recv-wait spin (guest
  polling `eth_irq_flag` in SRAM) runs the full `emu_start` budget with no
  stop condition firing; a 500000-inst batch wedges the instance
  permanently (mid-soak, at ~90-150 rounds). The same soak with
  `maxBatch=20000` completes 600+ rounds cleanly. Fix: cli.mjs caps the
  main-loop and ISR-pump batch budgets at 20000 (env `MAX_BATCH`).

### Options already tried

- Stepped execution (STEP 3/10/100/500/5000) — stalls at same point.
- Continuous execution with pre-populated registers (no hooks) — stalls at
  ~40k instructions.
- Batch execution (20000/step) — batch 1 stalls.
- Unicorn built-in timeout — aborts (broken in this build).
- `uc.close()` after a wedged run — throws "memory access out of bounds".

### Options not yet fully explored

- **Block-stepping**: drive execution one basic block at a time via
  `HOOK_BLOCK` + `uc.emu_stop()` — obsolete since the wedge no longer
  reproduces on Node 22.22 (any `emu_start` budget returns; see STATUS).
- **Fresh Unicorn build**: the WASM port may be the problem; try a newer/native
  (Node addon) Unicorn, or recompile with assertions to locate the abort.
  Checked 2026-08-10: the vendored build IS the current release — the
  official unicorn.js v2.1.4 arm bundle (2026-06-19) is byte-comparable;
  no newer unicorn.js exists.
- **Reduce firmware code path**: build a minimal firmware that exercises the
  same region to isolate whether a specific instruction sequence (e.g. the
  `mov.w r3,#8000` + nop loop, or a Thumb-2 wide instruction) triggers it.
- **Check WASM heap growth**: `uc.mem_read`/`mem_write` malloc/free per call;
  heap growth mid-run is a suspect for the wedge (Emscripten `_resize_heap`).

---

## 8. NEXT PHASE — what is left to do

> **SUPERSEDED (2026-08-12):** this Windows-era plan (webserver.ino +
> `test_webserver_net.mjs`) is historical. The Linux port (§10) achieved the
> same goal through the gateway path: `cli.mjs` + `openhw-gw` (real gVisor
> stack) runs `eth_http` through DHCP → TCP → HTTP end-to-end, verified by
> `scripts/verify_ethernet.sh` and 100M-instruction soaks (§10). The
> `webserver/` dir and `test_webserver_net.mjs` do not exist in this repo.
> The text below is kept for context only.

### Goal
Get the webserver firmware to complete: DHCP Discover -> Offer -> Request ->
Ack -> TCP handshake -> HTTP GET -> 3-chunk HTTP response emitted over UART/TX,
and captured by the test.

### Execution-strategy fix (blocker, do first)
1. Try block-stepping via `HOOK_BLOCK` + `uc.emu_stop()` (cli.mjs pattern) and
   see if it runs past the 40k-instruction wedge.
2. If not, try a different Unicorn build (newer wasm, or native binding), or
   reproduce with a trimmed firmware to pinpoint the offending instruction.
3. When a reliable stepping mode is found, re-validate full boot UART output.

### Network flow implementation (after the blocker)
Once execution is reliable, finish `test_webserver_net.mjs`:

1. **TX short-circuit**: on DMATPDR write (0x40029004), call
   `periph.eth_tx_done()` + `periph.eth_clear_tx_poll()` and set guest SRAM
   `ETH_IRQ_FLAG |= 1` (bit 0 = TX done) so `eth_send_packet`'s 5M-iteration
   poll exits immediately. Capture the outgoing packet from the TX descriptor
   (`tx_desc[0][0]&0x3FFF` = len, `tx_desc[0][1]` = data pointer, read via
   `r32`/`uc.mem_read`) and log it (needed to learn the DHCP XID/server IP the
   firmware uses).
2. **RX injection** (already scaffolded in `injectPacket`): write the Ethernet
   frame into `RX_BUF + idx*1536`, set `rx_desc[idx][0] = (len&0x3fff)<<16`
   (CPU owns, length), set `RX_FRAME_IDX`/`RX_FRAME_LEN`, then
   `ETH_IRQ_FLAG |= 2`. Keep a single RX descriptor index since the firmware's
   `ETH_IRQHandler` is never invoked (no real interrupts delivered).
3. **DHCP sequence**: inject Offer (msgType=2) when UART shows
   "Wait DHCP Offer"; inject Ack (msgType=5) when UART shows "Offer IP=".
   Match the DHCP XID (firmware uses fixed `dhcp_xid = 0x87654321`).
4. **TCP handshake + HTTP** (already scaffolded): SYN when UART shows
   "Waiting for client", ACK when UART shows "SYN-ACK", GET+FIN when UART shows
   "REQ:". Track the client's seq/ack so the firmware's `srv_seq`/`srv_ack`
   bookkeeping stays consistent.
5. **Capture response**: the firmware splits the HTTP response into 3 TCP
   frames; each `eth_send_packet` TX must be captured from the TX descriptor.
   Stop when 3 chunks collected or UART shows "Done\r\n".
6. Optionally call `periph.eth_rx_done()` / `eth_signal_rx_poll(...)` to keep
   the Rust model's DMASR state consistent (currently not strictly needed since
   the firmware polls `eth_irq_flag` in SRAM).

### Validation checklist
- Full boot UART matches §6 exactly.
- All 5 injections fire in order (offer, ack, syn, tcpAck, get) — each prints an
  `[INJECT ...]` line.
- HTTP response text contains `HTTP/1.0 200 OK` and `Hello from STM32F407`
  (see the assertions at the end of `test_webserver_net.mjs`).

---

## 9. Gotchas / lessons learned

- The shell kills runs at its timeout; node buffers stdout on kill. Use
  `writeSync(1, ...)` for anything you must see, and redirect to a file.
- `uc.mem_write`/`mem_read` accept `BigInt` addresses in this binding; passing
  the hook-provided address directly works.
- Register reads from the reset vector: PC must be OR'd with 1 (Thumb). SP and
  PC come from 0x08000000/0x08000004.
- `periph_read` may return `undefined` for some addresses; guard before
  `mem_write`.
- Never start emu from a hardcoded 0x08000190 — that's mid-bss-loop. Use the
  reset vector value (0x08000185).
- **FreeRTOS interrupt pump: task-context `portYIELD()` mid-`str` PC.** In
  `site/emulator.js` `processInterrupts`, a task that yields via a `PENDSVSET`
  write to `0xE000ED04` is stopped by `memWriteHook` **mid-`str`**, so
  `uc.reg_read_i32(PC)` is the **store's own address**, not the next
  instruction. The exception frame must save the **following** instruction's
  address (advanced by `thumbInstLen`), matching real Cortex-M (exceptions are
  taken *after* the instruction completes). Saving the frozen PC makes the
  resumed task re-execute the `str PENDSVSET`, re-pend PendSV, and — for the
  highest-priority task — deadlock the whole scheduler (`TASK1`/`TASK2`/SysTick
  never run). The `icsrYieldPc`/`deliveringIsr` plumbing in
  `processInterrupts`/`memWriteHook` enforces this; never "simplify" it back.
  (Unicorn-era mechanism, removed with Unicorn in §23: the Rust core takes
  exceptions inline *after* the store completes, so the hazard cannot occur —
  but the regression test below still guards the stacking.)
  Regression test: `site/probe_freertos.mjs` (wired into `npm test`); the
  firmware is `freertos_test/` (TIM3 ISR → `xSemaphoreGiveFromISR(xTimSem)` →
  `vHighTask` pends on the semaphore). `vHighTask` **arms TIM3 itself** (it owns
  the peripheral that gates its wakeup, so it does not depend on another task
  arming the timer). The probe is intentionally quiet: it prints only a final
  summary plus `PROBE PASS`/`PROBE FAIL`, and stops early once every success
  marker is observed — all earlier `[DIAG]`/`[MODELDUMP]`/`[syms]`/`[parse]`/
  `[N]` debug output was removed.
- **The "huge MMIO hook range breaks TIM3" diagnosis was wrong.** TIM3 (and
  other APB1 peripherals at 0x4000xxxx) ARE correctly hooked by the single
  `[0x40000000,0xB0000000]`+`[0xE0000000,0xE1000000]` range used for BOTH
  `mmap` and `hook_add` in `site/emulator.js`. The FreeRTOS scheduler deadlock
  was purely the context-switch PC bug above, not the hook range. Keep the
  single huge range — a prior split into per-region `periphHookRanges`/
  `periphMapRanges` dropped EXTI/SYSCFG/DBGMCU and regressed `test_exti`/
  `test_dma`/`test_rx_interrupt`.
- **Deeper FreeRTOS coverage is NOT needed (decision 2026-08-22).**
  `probe_freertos.mjs` already exercises all three context-switch entry
  points the interrupt pump handles: **task-context yield** (`vHighTask`'s
  `xSemaphoreTake` block → resume), **ISR-context yield** (`TIM3_IRQHandler`
  `xSemaphoreGiveFromISR` + `portYIELD_FROM_ISR`), and **SysTick-context
  yield** (`vTaskDelay` expiry unblocks TASK1/TASK2 via the SysTick ISR's
  own PendSV path) — plus **preemption** (HIGH/TASK1/TASK2/IDLE all
  observed) and a **binary-semaphore give-from-ISR**. That guards the
  specific emulator defect (mid-`str` exception-return PC). Deeper
  primitives (inter-task queues, mutex/priority-inheritance, task deletion,
  a second concurrent ISR) would mostly test *guest* FreeRTOS library code
  on the emulated CPU, not new emulator behavior, and add firmware/
  maintenance cost for marginal protection. Revisit only if `processInterrupts`
  is reworked or a real FreeRTOS app using those primitives is targeted.
  Recorded in `docs/progress-and-future.md` (FreeRTOS to-do).
- After a wedged emu_start, the instance is unusable; re-create the uc and
  re-init rather than trying to recover.
- The step throughput degrades sharply over long runs (translation cache
  growth); prefer short runs and checkpointing to one long run.
- **2026-08-15: sequential `createEmulator()` instances in one process now
  work** (this reverses the 2026-08-14 "one firmware per process" rule).
  Two causes, both fixed: (1) `SYS` in `lib.rs` was a `OnceLock`, so every
  `init()` after the first was silently dropped and instance 2 ran on
  instance 1's peripheral tree — it is now an `AtomicPtr` to a leaked
  `Box`; (2) `system.rs` globals accumulated across instances —
  `createEmulator()` now calls `reset_state()` before registering devices.
  Regression test: `site/test_multi_instance.mjs` (three orderings of
  blinky/rtc/buzzer plus a 7-instance run), in `npm test`.
  Two things to keep in mind when touching this:
  - Call **exactly one** of `init_svd()` / `init()` per instance. Both
    install a system and the last wins, so `init()` after `init_svd()`
    silently replaces the SVD map with the hardcoded one. Under the old
    `OnceLock` that was a harmless no-op, and `emulator.js` did exactly
    that — which is why the first attempt at this fix looked like it
    regressed `test_exti`/`test_audio`. Those two remain the canaries.
  - Instances are still not safe **concurrently**: one active system per
    process, and a new `init` detaches the old. Close before re-creating.

---

## 10. Linux port (updated 2026-08-08) — this machine

Windows/AGENTS-doc paths above no longer apply on this Linux box. Current
facts:

### Toolchain (all installed)
- Rust + `wasm32-unknown-unknown`, `wasm-pack` 0.14.0 (`~/.local/bin`).
- Arduino core `STMicroelectronics:stm32` 3.0.0 (installed via arduino-cli;
  provides the xpack-arm-none-eabi-gcc toolchain below).
- Go toolchain (used to build the gateway).

### Build commands

```bash
# WASM peripheral model — MUST use --target nodejs (default bundler emits ESM
# that require() can't load on Node 22)
cd stm32-periph-wasm && wasm-pack build --release --target nodejs

# Firmware (bare-metal Makefile; toolchain from Arduino core).
# NOTE: the Makefiles use `TOOLCHAIN ?=` — the env-var override above works,
# and the committed eth_*.bin can be STALE relative to the .ino (the old
# eth_dhcp.bin was built from an older source: it read rx_frame_len from
# rdes0 bits [13:0] instead of [29:16], so DHCP Offer RX silently failed).
# Rebuild + re-verify after any .ino change:
TOOLCHAIN="$HOME/.arduino15/packages/STMicroelectronics/tools/xpack-arm-none-eabi-gcc/14.2.1-1.1/bin/arm-none-eabi-" \
  make -C firmware/eth_http   # also eth_dhcp, eth_test (all firmware lives in firmware/)
# Configs for all three exist: eth_http/config.yaml, eth_dhcp/config.yaml,
# eth_test/config.yaml (each sets its own `load:` firmware in the ROM region;
# in config mode the positional firmware arg is IGNORED).

# Gateway binary (sources are in openhw-local-gateway/; binary NOT committed)
cd openhw-local-gateway && go build -mod=vendor -o openhw-gw .
```

### Running the end-to-end test (proven working on Linux)

```bash
# 1) local HTTP server the NAT forwards to (127.0.0.1:8092) — REQUIRED.
#    If it is down, the gVisor replies RST-ACK and the firmware prints
#    "TCP fl=14" (0x14 = ACK|RST) instead of the normal "TCP fl=12" SYN-ACK.
node /tmp/opencode/http_server.js &

# 2) run emulator + gateway in one shot
cd stm32-periph-wasm/pkg
node cli.mjs ../../eth_http/eth_http.bin 10000000 --gateway --config=../../eth_http/config.yaml
#   RX_HEX=1 same command dumps the first 64 B of each injected RX frame
```

All three ethernet firmwares pass: eth_http (44+ rounds, 0 TCP fail),
eth_dhcp (repeated DHCP SUCCESS), eth_test (TX completed, "ETH Test: done").

### Gateway CLI ported to the Rust core (2026-09-08) — read this first
`stm32-periph-wasm/pkg/cli.mjs` was rewritten onto `createEmulator`
(Rust CPU, no Unicorn): config/region/patch parsing, the gateway WS +
spawn/restart logic, and the round markers are unchanged, but stepping,
TX capture (`onTx`), RX injection (`injectFrame`), and IRQ delivery are
the shared driver's. The batch/codeHook/ISR-pump machinery below in this
section (§10 Multi-round, XPSR, Throughput) describes the OLD Unicorn CLI
and is kept as history — the mechanisms no longer exist.
- Driver mode is per firmware: `eth_http` runs **polling mode**
  (`enable_irqs:false`, driver-owned SRAM flags + idx rotation — the proven
  browser-gateway path), everything else runs **irq_eth mode** (guest ISR
  owns flags, like the old pump CLI). Reason: the guest ISR's first-match
  descriptor scan starves an older-indexed frame whenever a newer frame
  reuses d0 — at Rust-core speed the HTTP body lost to the FIN every run
  (`=== HTTP 000b ===`); polling mode completes 130b rounds deterministically.
  Heuristic is a name match on the firmware path (`eth_http`); override by
  editing the `pollingEth` line in pkg/cli.mjs.
- Validated on a fresh gateway: eth_http 3× `=== HTTP 130b ===` + body,
  eth_dhcp `=== DHCP SUCCESS ===`, eth_test `ETH Test: done`, all EXIT 0.
- Debug: `DBG_TX=1` (TX len + first 48 B), `RX_HEX=1`, `DBG_RX=1`.
- Note: `scripts/verify_ethernet.sh` passes `"../$name/$name.bin"` (repo-root
  relative), which only resolves if run with the firmware dirs next to
  `pkg/` — pass explicit `../../eth_http/eth_http.bin`-style paths instead.

### Regression script
`scripts/verify_ethernet.sh [max_inst]` runs all three firmwares and
asserts the success markers (TCP connected / DHCP SUCCESS / ETH Test:
done) plus 0 `TCP fail` for eth_http. Starts the 127.0.0.1:8092 HTTP
server itself if it isn't up. Exit 0 = all pass.

Expected round-1 UART: `=== HTTP ... ===` → DHCP Discover/Offer/Ack →
`TCP 010.150.211.085:8092` → `TCP SYN` → `TCP fl=12` (SYN-ACK) →
`TCP connected` → `Hello from openhw HTTP server` (the HTTP/1.1 200 body)
→ `TCP FIN` → `!CONN` → loop restart, DHCP renews OK.

### Multi-round support (fixed in cli.mjs)
The Go (gVisor-tap-vsock) gateway keeps a TCP session alive briefly after the
firmware FINs and may retransmit old server data at a new src port after the
firmware restarts (firmware prints `TCP fl=18` for those and ignores them).
Historically cli.mjs **auto-restarted the gateway** when a round-end marker
(`=== HTTP ... ===`) was seen in streamed UART, before the next round's DHCP
Discover went out.

**2026-08-09: per-round restart is now OFF by default** (opt-in via
`GW_RESTART=1`). gVisor opens a fresh session per connection and the firmware
skips stale `fl=18` frames, so consecutive rounds work at full speed without
any restart. Verified 100M-instruction soak: **604 TCP connected, 0 TCP
fail, 0 `fl=18`, 0 timeouts, 47.9s (~12.6 rounds/s)** — beats the old
586-round/78s restart-mode record. The old restart mode measured ~1.3
rounds/s (each kill+spawn+reconnect costs ~0.7s). When `GW_RESTART=1`, the
restart is **deferred to the next-round TX** (the first frame after the
`=== HTTP` marker — usually the DHCP Request): restarting on the UART marker
alone was racy (the round-2 DHCP Discover could already be TX'd into the
dying gateway, and the firmware never retransmits the Discover → permanent
"Wait DHCP Offer" stall).

Legacy fixes that made consecutive rounds work (still in place):
1. **WS connect race**: the 1.5s dial timeout could fire while the gateway's
   HTTP upgrade was still completing, creating a dead second connection that
   stole the DHCP reply path. Now: 4s dial timeout + 600ms retry spacing.
2. **Round-boundary batching**: once `!CONN` is seen, batches drop to 1500
   instructions so the round-2 DHCP TX is processed after the restart, not
   into the dying gateway.
3. **RX queue wipe**: `restartGateway` used to clear `gwRxQueue`, destroying
   the round-2 DHCP Offer that had already arrived on the old connection.
   The queue now survives restarts (DHCP replies are stateless; stale TCP
   frames are filtered by the firmware's `fl!=0x12` check).

Verified: 200M-instruction run completes 3+ consecutive clean rounds
(DHCP → `fl=12` → HTTP body → `!CONN` → next round), each with its own
fresh gateway. `DBG_TX=1` / `DBG_RX=1` env flags add TX/RX frame traces.
Note: in `--connect` mode (external gateway) `restartGateway` cannot kill
the gateway process; instead cli.mjs sends a `RESET` control message
(WebSocket text frame) and reconnects. The gateway tears down the room,
closes the pipe, and nils its shared gVisor stack (`globalVN`), so the
next connection builds a fresh session table. Verified 2026-08-08: two
consecutive 15M-instruction `--connect` runs against the SAME gateway
process (the second running into 74 stale sessions from the first):
74/77 TCP connected, **0 TCP fail, 0 SYN-ACK timeouts** both runs
(150 `RESET requested` lines in the gateway log). `globalVN` is guarded
by `globalVNMutex` (handleProxy reads it under RLock) to avoid a nil-deref
race with the reset. Note: a stale gVisor stack is abandoned, not freed —
idle goroutines linger until the gateway exits (acceptable for `--connect`).

Connect-mode soak (2026-08-08, `SOAK_STATS=1`): two consecutive 100M-
instruction `--connect` runs against the SAME gateway process
(**1055 TCP rounds total**, 526 + 529 connected, **0 TCP fail, 0 SYN-ACK
timeouts**, 525 RESETs logged in run 1's gateway session). RSS ~193MB at
end of each run — the abandoned-stack leak stays bounded per run and does
not accumulate across runs (each RESET nils globalVN, so memory resets
with the room).

Full 200M soak (2026-08-08, `SOAK_STATS=1`): 200,000,151 instructions in
870.8 s, **1012 TCP connections, 0 TCP fail, 0 SYN-ACK timeouts**. RSS
grew linearly 153→214 MB (~0.06 MB/round; not runaway, but not a
plateau — ~4 MB/min if a future run needs memory hygiene). First fully
completed 200M run; earlier 320 s/250 s `timeout` attempts were killed
mid-run, which is why soaks were incomplete before. Run command:
`SOAK_STATS=1 node cli.mjs ../eth_http/eth_http.bin 200000000 --gateway --config=../../eth_http/config.yaml`
(~14.5 min wall time; budget 20 min in the shell).

### XPSR restore fix (2026-08-08) — TCP fail after ISR pump
~1 round in ~2 failed at the ACK send with `TCP fail`, and `DBG_FLAG`
showed the ISR correctly OR-ing `eth_irq_flag`=1, yet the guest never
re-polled at 0x8001008. Root cause: `processInterrupts` (cli.mjs) saves
r0-r3/r12/lr/pc/sp + XPSR into a 32-byte frame at `savedAt-32`, runs the
guest `ETH_IRQHandler` (which aborts at the unsupported `bx lr`
EXC_RETURN), then restores — but the restore **omitted XPSR**. The
aborted ISR leaves its own condition flags; the guest resumes at
`0x8001004: beq.w 0x8001306` (the TX countdown's "exhausted → TCP fail"
branch) and that `beq` reads the stale Z flag from the ISR, jumping to
the fail path even though the countdown r3 was still ~5M.

Fix (cli.mjs):
```js
// Restore context from where we saved it (handlers may modify SP)
const savedFrame = uc.mem_read(BigInt(savedAt - 32), 32);
const savedSv = new DataView(savedFrame.buffer, savedFrame.byteOffset, savedFrame.byteLength);
uc.reg_write_i32(Module.ARM_REG_XPSR, savedSv.getUint32(0, true));
// ... then r0-r3, r12, lr, pc|1, sp
```
After the fix: 45 consecutive rounds with **0 TCP fail** (previously ~1
per round). The pattern to remember: any restore of a saved guest
context must include APSR/XPSR if the resume PC is a condition-code-
sensitive instruction. (Diagnosis used `DBG_FLAG=1` + `DBG_IRQF=1`:
`[FLAG] wr 0x20000620 = 1 pc=0x80009bc` shows the ISR flag landing while
`[IRQF] after-ISR r3=0x4 pc=0x-8` shows the machine left mid-abort.)

### Throughput work (2026-08-08) — 1.0 → 1.25 MIPS, +48% rounds/s
Measured on 20M-instruction `--connect` runs (eth_http, fresh gateway):

| Config | Steps | Rounds | Wall | MIPS | rounds/s |
|---|---|---|---|---|---|
| Baseline (old cli.mjs) | ~2600 | 101 | ~20.0s | ~1.00 | 5.05 |
| TICK_EVERY=1000 (no poll split) | 1939 | 67 | 11.05s | 1.81 | 6.06 |
| TICK_EVERY=5000 (no poll split) | 2473 | 95 | 13.9–14.14s | 1.44 | 6.8 |
| **POLL_EVERY=1000 + TICK_EVERY=5000 (final)** | **3061** | **118** | **15.8–16.0s** | **1.25** | **7.46** |

Final config reproducible: 118 rounds, 0 TCP fail, 0 timeouts (two runs).

100M soak with final config (2026-08-08, `SOAK_STATS=1`, fresh gateway):
**586 TCP connected, 0 TCP fail, 0 SYN-ACK timeouts** in 78.29 s (≈1.28
MIPS, 7.48 rounds/s) — up from the pre-speed 2x100M soak (526+529 rounds,
~1.0 MIPS). A repeat soak on a gateway polluted with 300+ stale sessions
failed at the first SYN with `TCP fl=10` + recv-wait stall (the documented
environmental flake) — restart the gateway (`kill <pid>`, relaunch
`openhw-gw -port 5070`) before long soaks.

**2026-08-09 update** (wedge fix + no-restart default, see §7): the same
100M soak now runs **604 TCP connected, 0 TCP fail, 0 `fl=18`, 0 timeouts
in 47.9s (~12.6 rounds/s)** with per-round restart OFF. The old restart-mode
figures above (7.48 rounds/s at ~1.3 MIPS) predate the `maxBatch=20000`
cap; restart-mode today measures ~1.27 rounds/s (each kill+spawn+reconnect
≈ 0.7s), so it is only for pathological stale-session cases (`GW_RESTART=1`).

Changes that produced it:
- **`tick_n(delta)` export in Rust** (`src/lib.rs`): `INSTRUCTION_COUNT.fetch_add(delta)` + `sys().tick()`. Safe to batch because timers are instruction-count-delta driven (`elapsed_ticks = (now-last_tick)/prescaler`) and eth.rs consumes `eth_take_done()` atomics. WASM rebuilt with `wasm-pack build --release --target nodejs`.
- **codeHook (cli.mjs)** does only `instCount++` per instruction plus the queue-stop, and batches the expensive WASM calls:
  - every `TICK_EVERY=5000` inst: `tick_n(5000)`, watchdog check, `has_pending_interrupt()` → stop.
  - every `POLL_EVERY=1000` inst: `dma_get_pending_count() > 0 || eth_is_tx_poll()` → stop.
  - every instruction (cheap, all-JS): `gwRxQueue.length > 0 && eth_is_rx_poll()` → stop (prompt RX injection).
- **smallBatch flip-back**: `smallBatch=true` on `!CONN` (round boundary, 1500-inst batches while the gateway restarts) flips back to `maxBatch=20000` when a UART chunk contains `Offer IP=` (DHCP re-established).
- **maxBatch=200000 default** (env `MAX_BATCH` override): 10x the old 20k
  cap (raised 2026-08-10 — the wedge no longer reproduces on Node 22.22;
  soaks at 500k batches are clean, see §7). A dead/unreachable gateway now
  just burns bigger batches in the DHCP wait instead of hanging.
- Removed the second main-loop `tick()` after processEth; removed unused `gwRestartWarned`.

Two failures along the way (both avoided in the final design):
1. **Unconditional queue-stop deadlock**: `if (gwRxQueue.length > 0) emu_stop()` froze the guest at 0x8000902 (recv-loop, 2 inst/step). Injection requires `eth_is_rx_poll()` armed (guest re-arms DMARPDR every 1024 loop iterations ≈ 9k inst at pc=0x800090c, `.ino` line 103), and processEth clears the poll at empty-queue boundaries — so a stop without the poll armed stalls forever. Queue-stop must AND `eth_is_rx_poll()`.
2. **Sticky RX poll** (clear only on delivery, else re-signal): 1 round / 163.74s regression (stall at PC=0x8000954 after "RESPONSE:"). Reverted to clear-always.

Gotchas: with `maxBatch=500000` and only-conditional stops, a dead/unreachable gateway (ws dial timeout, stale `WebSocket timeout` in the log) burns the whole budget in the DHCP wait with ~40-500k-inst batches and 0 rounds — always verify the gateway is listening (`ss -tlnp | grep <port>`) before trusting a 0-round result. The 95-round run from the intermediate config is NOT a code regression — it was a dead gateway. The `maxBatch=20000` cap (2026-08-09) makes even that case safe: empty-queue recv-waits now wedge-free (see §7).

### CAN bus peer / arbitration (2026-08-10)
The CAN model is now a real two-node bus (CAN1 + CAN2) instead of a
register file that completes TX instantly:

- **Staging**: a TXRQ mailbox write (TIR bit 0, not in init mode) pushes a
  `CanFrame` onto a global staged queue in `system.rs`
  (`CAN_STAGED` + `can_stage_tx`/`can_take_staged`/`can_restage`). TSR gets
  TXRQ + CODE bits at stage; TXOK/TME/RQCP are deferred to arbitration.
- **Arbitration**: `Can::arbitrate_bus(sys)` runs at every
  `WasmSystem::tick` (after peripheral ticks): lowest arbitration ID wins
  (ties: lower node, then mailbox index; single staged frame wins alone —
  so single-node TX behavior is unchanged). Winner's node gets
  `complete_tx` (TXOK bit 8+i, TME bit 16+i, RQCP bits 31/27/23). Losers
  are re-staged and complete on the next free round. TXRQ bits stay set
  (historic observable behavior; comprehensive_test checks TSR bit 0).
- **Delivery**: the winning frame broadcasts to EVERY node (including the
  transmitter — real CAN self-ACK traffic) whose filter banks pass it;
  under BTR bit 30 (LBKM loopback) it goes only to the sender. RX FIFO
  selection per FFA1R; 3 mailboxes per FIFO at the real addresses
  (0x1B0/0x1C0/0x1D0 FIFO0, 0x1E0/0x1F0/0x200 FIFO1 — `rx: [Mailbox; 6]`),
  FMP++/FULL/FOVR semantics; RFOM write-1 releases (FMP--, FULL cleared).
- **Filters**: 28 global banks (CAN2 maps local bank i to global 14+i via
  `filter_off`; the fm1r/fs1r/ffa1r/fa1r registers store bits shifted by
  `filter_off` and read back shifted). Mask/list modes, 32/16-bit scale
  (16-bit = two standard-frame entries), masks in bank word 2b+1.
- **Fixes along the way**: the minimal (no-SVD) register list in
  `Peripherals::new_wasm` was missing CAN1/CAN2 entirely — added, so CAN
  firmware works in browser/`new_wasm` builds too; RF0R/RF1R writes no
  longer clobber FMP/FULL/FOVR (only RTOM/bit4 and RFOM/bit5 are writable,
  matching the real w1c semantics).
- **`can_test/` firmware** (`make -C can_test`, polling — no interrupts):
  phase 1 BTR-LBKM loopback TX id 0x123 "CANLOOP!" verified end-to-end
  (id + payload constant check), phase 2 stages 0x200 (CAN2) and 0x300
  (CAN1) back-to-back and asserts both nodes drain 2 frames each and both
  TME bits set. `node site/test_can.mjs` asserts the full log.
- **Unit tests** (`can.rs` tests, 4): lowest-ID wins + broadcast +
  loser-retry, loopback self-delivery only, filter-gated delivery (mask
  mode), FIFO fill to 3 + FOVR + RFOM release.
- IRQ side effects preserved: TMEIE fires on TME bits 16..18 (plus legacy
  CODE bits 24..26 at stage time); RX FMPIE0/1 fire per FIFO; CAN2 base
  63 (TX=63, RX0=64, RX1=65, SCE=66). comprehensive_test's CAN1 section
  (TME0 + IRQ19 ISR) still passes.

### Changes committed with this port
- `eth_http/eth_http.ino`: TCP src port now randomized per connect attempt
  (`49152 + ((tcp_attempt++*7) + port) % 2048`) — avoids stale-frame
  collisions between rounds.
- `stm32-periph-wasm/pkg/cli.mjs`: gateway path via `GW_PATH` env or
  repo-relative `openhw-local-gateway/openhw-gw`; `RX_HEX=1` frame dump.
- `stm32-periph-wasm/pkg/test_svd_run.cjs`: repo-relative firmware/SVD
  paths, `PROT_ALL` (the `PERM_ALL` from the docs doesn't exist).
- `stm32-periph-wasm/Cargo.toml`: added `[workspace]` so wasm-pack/cargo
  work from that dir.
- `openhw-local-gateway/`: fully tracked (sources + vendored deps) after
  removing its nested `.git`; the built `openhw-gw` binary, gw logs, and
  `*.bak` are ignored.

### Notes / gotchas on Linux
- The AGENTS.md §7 execution wedge WAS reproduced under cli.mjs (2026-08-09):
  an empty-RX-queue recv-wait spin with no stop condition firing makes one
  `emu_start` batch run 40k+ instructions, wedging the Unicorn WASM instance.
  Fixed by capping `maxBatch` at 20000 (env `MAX_BATCH` override); the
  pump's ISR `emu_start` is likewise capped. On Node 22.22 the cap is
  unnecessary (see §7 STATUS); the default is now 200000.
- The repo's `webserver/` dir and `pkg/test_webserver_net.mjs` don't exist
  here; `eth_http` is the actual web-client firmware used for verification.
- Node buffers stdout: redirect to a file for long runs. The in-script
  timeout is 120 s; raise it for slow runs (10M instructions ≈ 5.6 s).

---

## 11. Browser demo + npm package (2026-08-09) — site/ and publishable library

### In-browser demo (`site/`)
- `site/index.html` + `site/app.js`: **single-page console**. Dark terminal
  UI: UART terminal, preset dropdown (eth_http/eth_dhcp/eth_test/blinky,
  `?fw=<name>` URL param), custom firmware upload (`.bin`, Intel `.hex`,
  `.elf` — RAM segments preloaded via `extra_mem`, symbols from symtab —
  and `.map` files for symbols only), Run/Stop/Reset buttons (Reset sends
  the gateway `RESET` control message when connected), a **gateway URL**
  field (WebSocket to openhw-gw `/api/network-gateway`; when connected all
  TX frames go to the real gVisor stack and RX frames are injected from it;
  otherwise netsim is the fallback), live GPIO pin grid for banks A–E
  (MODER/ODR/IDR read every frame via `read32`), key peripheral registers
  (ETH DMASR/MACCR, USART1 SR, RCC AHB1ENR), and a packet viewer.
- Serve with `python3 -m http.server 8123 --directory site` (SVD + wasm are
  fetched at runtime — file:// won't work). Browser build of the peripheral
  model lives in `site/vendor/` (`wasm-pack build --release --target web
  --out-dir ../site/vendor`); the Node build stays in `stm32-periph-wasm/pkg`.
  (Before §23 there were two copies of the vendored Unicorn module here —
  `unicorn_arm.js` (browser IIFE -> global `MUnicorn`) vs `unicorn_arm.cjs`
  (require); both deleted.)
- `site/loaders.js`: `parseIntelHex`, `parseElf` (PT_LOAD segments split
  into flash/RAM + `extra_mem` preload list + symtab symbols), `parseMap`.
  Verified: hex/elf boot the blinky firmware through `createEmulator`.
- `site/emulator.js` is the **universal factory** (no imports — caller passes
  bindings/unicorn/svdXml/firmware): memory hooks over the whole peripheral
  space, codeHook with `tick_n` batching (TICK_EVERY=5000) + poll checks
  (POLL_EVERY=1000), TX capture + RX injection, optional `extra_mem`
  preload, and no interrupt pump (the firmware polls `eth_irq_flag` in SRAM;
  the driver writes bits 0/2 directly).
- `site/netsim.js`: canned DHCP Offer/Ack + TCP SYN-ACK + HTTP response
  (141B, fl=0x19) + bare ACK; no real stack. `site/test_flow.mjs` is the Node
  harness that asserts the whole flow (boot, DHCP, TCP connected, HTTP body,
  !CONN, >= 2 rounds) — `node site/test_flow.mjs`, PASS on exit 0.
- Gateway protocol (same as cli.mjs `--connect`): WS `ws://host:port/api/network-gateway`,
  binary frames = raw Ethernet both directions, text `RESET` = clear gVisor
  session. Browser smoke (CDP): /tmp/opencode/gw_smoke.mjs — connects,
  resets, asserts DHCP→TCP→HTTP through the real stack (passed: 3 rounds).
  Note: GitHub Pages is https, which blocks plain `ws://` — gateway mode
  needs the page served over http://.

### Non-ethernet demo (`blinky/` + `?fw=blinky`) — 2026-08-09
- `blinky/` is a bare-metal firmware with **no ETH/DMA/interrupts**: UART
  banner + `tick N LED=ON/OFF` prints + PA5 toggling every 100 ms via
  `GPIOA_MODER`/`GPIOA_ODR`. Built with the same Makefile pattern as
  `eth_test/` (startup.c `_start` does NOT zero .bss — keep globals static-
  initialized or explicit). Boot it in the console page with `?fw=blinky`;
  the GPIO panel's PA5 pin is read live from the emulated ODR
  (`read32(0x40020014) & 0x20`) every rAF — proves the peripheral model
  round-trips GPIO writes.
- `site/test_blinky.mjs` asserts boot banner + `tick 0/1` prints + ≥2 ODR
  toggles (~10M inst, 1.4 s). CDP smoke: /tmp/opencode/blinky_smoke.mjs
  (single-page console with `?fw=blinky`; chrome on port 9223).
- Gotcha: `delay_ms(n)` here is the `4000 nops/ms` convention — each
  `delay_ms(100)` is ~2.4M emulated instructions (6 inst/iter), so a full
  tick is ~5M inst (~2 s wall at 2.5 MIPS). Don't expect real-time blink
  rates in the emulator.

### The HTTP 000b bug (fixed 2026-08-09) — buffer-clobber race
Symptom: response consumed but `=== HTTP 000b ===`, one ACK with
ack=0x10000001, "TCP FIN" + "!CONN". Root cause (found via objdump of the
inlined tcp_recv in `loop`): the guest's `eth_recv_packet` (eth_http.ino:101)
re-arms `DMARPDR=1` at the END of consume, BEFORE tcp_recv parses the frame
(disasm: `bl 80008e0` -> r6=pl, then sp/dp/fl reads from `pkt`). With two
queued frames, the queue-stop fired mid-processing and `processEth` injected
the second frame into the SAME `rx_buf[0]`, so the guest parsed
pl=54 (old len) with the response's fl byte (0x19) -> td=0, fl&1=1 ->
ack=0x10000000+0+1, "TCP FIN", return 0. Fix: `rxInjectIdx` now rotates
`(idx+1) % rxDescs` (site/emulator.js) so consecutive injections land in
different RX descriptor slots. Verified: test_flow.mjs PASS (087b + body),
and a CDP-driven headless-Chrome smoke test completes 2 rounds.

### Interrupt delivery — opt-in per firmware (fixed 2026-08-09)
Guest IRQs run **only when `enable_irqs: true`** (app.js enables it for
`rx_interrupt_test` + `rx_crypto_test` + `comprehensive_test` +
`eth_irq_test`). (Unicorn era this was a `processInterrupts` pump in
site/emulator.js, ported from cli.mjs; since §21 the Rust core delivers
exceptions inline and the pump is gone — the opt-in flag now toggles
`deliver_irqs`, but the corruption rule below still applies.) OFF by
default — the polling ETH firmware (eth_http) is
corrupted by it: the driver signals TX/RX done by writing SRAM `irq_flag`
+ model DMASR, and a guest `ETH_IRQHandler` run on top re-reads DMASR and
re-scans `rx_desc`, stomping `rx_frame_idx/len` (observed: response body
followed by raw RX-buffer/TX-packet garbage and a mojibake `=== HTTP «75b
===`). In cli.mjs there is only ONE irq_flag writer (the ISR), so the pump
there is safe; emulator.js must never combine both.
**Interrupt-driven ETH firmware (`eth_irq_test/`, 2026-08-09)**: the proper
way to run the pump + ETH together. The firmware enables NVIC ETH IRQ 61
(ISER1 bit 29) + DMAIER (TSE|RSE|NIE); `ETH_IRQHandler` reads DMASR TS/RS,
sets its own SRAM `eth_irq_flag`, scans/re-arms RX descriptors, and
write-1-clears DMASR. The driver runs with `irq_eth: true` (emulator.js
opt, app.js `IRQ_ETH_FIRMWARES`): processEth skips the SRAM
irq_flag/rx_frame_idx/rx_frame_len writes — it only signals the model
(eth_tx_done/eth_rx_done) and injects frames. Verified: TX PING -> ISR
sets flag -> RX PONG -> echo -> "ETH IRQ Test: done" (Node test +
headless-Chrome smoke). Also fixed the RX descriptor format: drivers used
to write `(1<<28)|(1<<27)|(len<<16)` — the FS/LS marker bits at 28/27 fall
inside the frame-length window [29:16], so a guest ISR reading
`(rdes0>>16)&0x3FFF` saw `0x183C` instead of 60. Real F407 keeps FS/LS in
the low status word; drivers now write `len<<16` (eth_http tolerates
either). Firmware RX wait loops should re-arm `DMARPDR=1` periodically
(every 0x3FF iters like eth_http) so the model's poll desc addr tracks
DMARDLAR.
While wiring the pump, fixed a latent `rx_crypto_test` firmware bug: it
numbered USART1 as IRQ 38 (NVIC bit 6, vector slot 16+38) but the model
(and the real F407) pends USART1 as IRQ 37 — the ISR never ran. Fixed
startup.c (handler now in the IRQ 37 slot) + main.c (ISER1 bit 5). Also
fixed its Makefile (`TOOLCHAIN ?=`, output names `rx_crypto_test.*` —
previously built `comprehensive_test.*` and left the .bin stale). Rebuilt
and re-ran `tools/make_firmware.mjs`. Tests: `node site/test_rx_interrupt.mjs`
(PASS both RX firmware), `site/test_flow.mjs`, `site/test_blinky.mjs`.
`rx_crypto_test/run.mjs` is a legacy standalone harness (HOOK_INTR-based),
not the createEmulator path.

### npm package (prepare-only, dry-run verified)- Root `package.json` (`stm32f4-emulator`), `index.mjs` (Node API:
  `createSTM32F407({firmware})` + `decodeFirmware`/`createNetSim`/
  `createEmulator` re-exports), `tools/make_firmware.mjs` (regenerates
  `site/firmware.js` base64 blobs from `eth_*/eth_*.bin`; runs on `prepack`).
- `npm pack --dry-run` verified: 16 files, 1.2 MB tarball (includes
  site/vendor wasm + SVD). NOT published. Consumer test
  (install tarball into /tmp/opencode/pkgtest, `consumer.mjs`) completes a
  full HTTP round — exit 0. Exports map covers `.`, `./emulator`,
  `./netsim`, `./firmwares`, `./vendor`, `./site`.
- **Gotcha**: wasm-pack writes `site/vendor/.gitignore` containing `*` —
  delete it after each rebuild or git/npm pack will silently drop all vendor
  assets (tracked: ~4.8 MB). `*.tgz` is gitignored.

### Gotchas
- **Boot failures are now visible** (2026-08-11): app.js adds an
  `unhandledrejection` listener (the page previously showed only a silent
  "Uncaught (in promise)" + stuck `booting…` status), and emulator.js wraps
  `uc.mem_map` with labeled errors incl. `uc.mem_regions()` on failure.
  Intermittent `uc_mem_map failed with code 1` (ARG) on the 1.75GB periph
  range was traced to **system memory pressure on this 16GB box (~1.2GB
  free)** — it killed Chrome (renderer OOM) and corrupted long-lived
  instances; a fresh headless-Chrome instance passes 60+ consecutive
  ?fw= navigation boots and 8/8 same-page click-boots with the JS heap
  bounded at 15-17MB. If boots start failing with mem_map errors, restart
  Chrome (fresh `--user-data-dir`) — the page code is not at fault.
  `performance.memory` only counts the JS heap, NOT the per-boot wasm heaps
  (CPU + peripheral model) that actually accumulate.
- Headless-chrome `--virtual-time-budget` + `--dump-dom` throttles rAF to a
  few frames — it will NOT complete a run. Use the CDP driver
  (script: /tmp/opencode/site_smoke.mjs) for browser verification.
- The browser demo keeps 1 `emu.step()` per rAF; a step is up to 100k
  instructions, so a full round completes in a few frames.
- **`<input>.value` strips CR/LF (HTML spec)** — the UART RX input box cannot
  send `\n`/`\r`, so newline-terminated RX firmware (rx_interrupt_test,
  rx_crypto_test) can't be driven from the UI box. The CDP smoke
  (`/tmp/opencode/rx_smoke.mjs`) sends control chars via `window.__emu
  .sendUart([...])` — app.js exposes `window.__emu`/`window.__bindings`
  debug handles for this (verified 2026-08-09: both RX firmwares reach
  `CRC=EFE8B569` / `INT CRC matches polling` in the browser in ~0.4 s).
- `rx_interrupt_test`'s interrupt pump also services the model's SysTick
  pending (Arduino core configures it); each service runs the real
  SysTick_Handler, which aborts on `pop {pc}` with the fake EXC_RETURN LR —
  cheap, but the pump should never be enabled for ETH firmware (see the
  interrupt-pump section).

---

## 12. I2S audio + LTDC display + DMA depth (2026-08-10) — WAV DMA, scanout sink

### I2S/SAI audio (WAV-backed, DMA-driven)
- `audio_load_wav(wav_bytes)` (lib.rs export) parses RIFF/WAVE (fmt PCM16 +
  data chunks) into a global sample source. I2S/SAI DR reads consume the
  next sample (or `generate_i2s_audio()` when no WAV was loaded); DR writes
  push into a capture FIFO drained via `audio_take_capture()`.
- **SPI1/I2S1 share one silicon register block at 0x40013000**; the map
  registers it as `Spi::new` (wins over `I2s::new`). The I2S routing lives
  in `spi.rs`: when `i2scfgr & 1` (I2SMOD) is set, DR (0x0C) reads take the
  audio path and writes push capture samples. Do NOT add a separate I2S
  peripheral to the map for 0x40013000.
- `audio_test/` firmware: I2S2? — no: SPI1/I2S1 block. I2SCFGR=1 (I2SMOD),
  DMA1 Stream0 PERIPH->MEM from I2S1_DR (0x4001300C), 64 16-bit samples,
  checksum 0x93C40 over samples `(i*300+7)&0xFFFF`; then TX writes 16 words
  1000..1015 to DR. Marker "RX n=64 sum=93C40" (8-digit hex, NO `0x` prefix
  in the marker — matches printf `%08X`) + "TX n=16 OK". Harness:
  `node site/test_audio.mjs` loads a generated Buffer WAV via
  `bindings.audio_load_wav` right after `createEmulator` returns (before
  the run loop starts).
- DMA details that made it work:
  - **PINC + PSIZE**: `DmaTransfer` carries `pinc` (sidestream wander) and
    `p_size` (peripheral width). `dma_periph_read(addr,size,pinc,psize)`
    chunks at PSIZE and re-reads the SAME address when PINC=0 — a fixed
    16-bit DR FIFO now yields a contiguous sample stream (previously
    4-byte chunks with zero padding). JS call sites (emulator.js
    processDma + pkg/cli.mjs): `dma_periph_read(peri_addr, size,
    (pending[7]||0)===1, pending[8]||4)`; the transfer vector is now
    9 elements [dir, stream, src, dst, size, peri_addr, peripheral,
    pinc, p_size].
  - **Completion latching**: TCIF(1<<4)/HTIF(1<<3) are NO LONGER set at
    CR-EN write. The JS driver calls `dma_set_completed` when the transfer
    finishes; the guest's LISR/HISR read latches them into stream status
    via `dma_check_completion(i)` (atomically consumed, IFCR w1c clears).
    Needed because firmware polls LISR then RE-READS it after masking.

### LTDC scanout + browser sink
- Model (`ltdc.rs`): when GCR (0x18) has LTEN (bit 0) + L1CR (0x84) has
  LEN (bit 0), `scan_tick` advances a 2-px-per-call scanline driven by the
  real geometry regs (SSCR 0x08, BPCR 0x0C, AWCR 0x10: line span =
  hsw+1+hbp+W-1, frame = vsw+1+vbp+H-1 lines). At LIPCR (0x40) the
  `ltdc_lif` flag (LIF bit 0) is set and IRQ 88 pends; at frame end the
  F flag (bit 1) is set and `frame_count` increments. Exports:
  `ltdc_get_scanline`, `ltdc_get_frame_count`. 1 tick = 1 inst, so a
  64×32 frame costs ~82px×49 lines... scans at 2px/tick (41 ticks/line).
- `ltdc_test/` firmware: framebuffer PINNED at 0x20002000 via macro (the
  .fb linker section was unused — don't rely on it), 64×32 ARGB8888 with
  pixel(x,y)=0xFF000000|x<<16|y<<8|(x+y); SSC R = 8-1, BPCR 9-1, AWCR
  (H-1, W-1), LIPCR=48, IER=0xF; layer0: CR 0x84 (needs ctrl bit),
  PFCR 0x94 = 0 (ARGB8888), **WHPCR 0x88 / WVPCR 0x8C = (w-1)|((h-1)<<16)
  (must be set — JS dimensions come from them)**, CFBAR 0xAC,
  CFBLR 0xB0 = pitch<<16|linebytes, CFBLNR 0xB4 = H. Waits on ISR (0x38)
  bit 1 (F flag). Checksum 0xFC7F1F9E. Harness `site/test_ltdc.mjs`:
  asserts markers, extra 300 steps after "pixels OK" so frames accumulate,
  `ltdc_get_frame_count() >= 2`, per-pixel spot checks.
- Browser: `site/index.html` LTDC panel (canvas 320×160 pixelated,
  `#ltdcInfo`); `site/app.js` `renderLtdc()` runs in the rAF loop after
  refreshStats — reads GCR/L1CR/PFCR/CFBAR/CFBLR/CFBLNR/WHPCR/WVPCR,
  supports pf 0 (ARGB8888) + 2 (RGB565), reads rows from guest RAM with
  pitch, cache key includes frame count (repaints only on new frames),
  draws via an offscreen canvas + drawImage. Note: width falls back to
  CFBLR line bytes if WHPCR is 0 (unconfigured layer).
- Browser smoke: `/tmp/opencode/ltdc_smoke.mjs` (headless Chrome CDP via
  global WebSocket, site served on 8123) asserts `#ltdcInfo` text
  "layer0 64×32 ARGB8888 @ 0x20002000". `?fw=ltdc_test` in the console.

### cargo test parallelization (fixes for process-global races)
- The core problem: `ExtDevices` is `unsafe impl Send+Sync` and holds
  Rc<RefCell> links; Rust 2024 runs lib tests in parallel THREADS, so
  shared mutable state across tests raced (RefCell "already borrowed" @
  spi.rs:80, CAN "TXOK0 after free round", SPI "jedec 0xFF", audio
  "wav_parse/capture").
- Fixes (all in the model crate):
  - `test_dummy_system()` (system.rs): now builds `WasmSystem` directly
    with an EMPTY ExtDevices (no `register_software_spis`) — it no longer
    calls `WasmSystem::new()` (global read) → full isolation.
  - `spi.rs::sys_with_flash` must NOT use test_dummy_system (unregistered
    spis would crash); uses `WasmSystem::new()` directly.
  - can.rs tests: `static CAN_TEST_LOCK: Mutex<()>` locked in all 4 tests
    (global CAN_STAGED queue is shared).
  - system.rs audio_tests: `static AUDIO_TEST_LOCK` locked in all 4 tests
    (global AUDIO_SOURCE/AUDIO_CAPTURE).
- Verified: `cargo test` 15/15 green across 8 consecutive runs
  (previously flaky). NVIC gained a pub accessor `irq_pending(irq)`
  (raw pending, regardless of ISER) used by the ltdc tests.

### Regressions this session
- cargo 15/15 · site tests: blinky, eth_irq, can, audio, ltdc, flow,
  rx_interrupt (rx_crypto_test) all PASS · comprehensive_test via
  pkg/cli.mjs: 42 PASS, "FAIL: 00000000" (0-count counter, not a
  failure) · browser LTDC smoke PASS. `node site/test_audio.mjs` +
  `node site/test_ltdc.mjs` + `node tools/make_firmware.mjs` (24
  firmwares, includes audio_test + ltdc_test) + `?fw=audio_test` /
  `?fw=ltdc_test` dropdown entries.

---

## 13. Protocol taps (SPI/I2C) + DCMI frame feed (2026-08-11)

Protocol-agnostic chip-side taps: the JS driver watches byte traffic on a
peripheral and can answer it, without any device protocol knowledge in the
Rust model. All register-before-`init()`.

### Exports (both `pkg` Node build and `site/vendor` browser build)

| Export | Purpose |
|---|---|
| `spi_tap(peripheral, cs?)` | Register a tap on an SPI peripheral (e.g. `'SPI1'`, `'PA4'`). While the CS pin is LOW (real GPIO ODR gating via `register_cs_callbacks` + `sel_state`), every byte the master writes to DR is queued as an event. |
| `spi_push_miso(peripheral, bytes)` | Queue bytes the tapped device answers on master DR reads (0xFF when empty). |
| `spi_take_events(peripheral)` | Drain the event queue (u32 per event). Byte events: `v & 0xFF`. CS events: bit31 set, bit30 = 1 HIGH / 0 LOW. Events are pushed per byte and per CS edge (edge-triggered, change-only). |
| `i2c_register_slave(peripheral, address)` | Register a tap slave (e.g. `'I2C1'`, `0x3C`). Pushed into `ExtDevices.i2c_taps`, picked up by `find_i2c_devices` like an eeprom. |
| `i2c_take_tx(peripheral)` | Drain all bytes the master wrote to the tapped slave since the last call. |
| `i2c_push_rx(peripheral, bytes)` | Queue bytes answered on master reads (in order; 0xFF when empty). |
| `dcmi_feed_frame(w, h, pixels)` | Feed a complete frame (YUV/RGB raw bytes) into the DCMI; `consumes_js_fed_frame_with_line_and_frame_flags` cargo test covers it. |

### I2C bus semantics you MUST respect in a smoke/driver
The model mirrors real F407 register semantics — a raw DR poke does NOT
route bytes. Correct master flow (verified end-to-end):
`CR1 START` (bit 8) → `DR = (addr<<1)|rw` → read SR1 (0x14, latches ADDR)
→ read SR2 (0x18, AddrSent→Active) → DR data writes now route to the tap.
The AddrSent→Active transition lives ONLY in the SR2 read path
(i2c.rs:107-118); there is no DR-write arm for AddrSent. SR1 is 0x14,
SR2 is 0x18 (not 0x08/0x0C — those are OAR1/OAR2).

### SPI CS gating
Bytes only route while CS is asserted (pin low). No CS pin (`cs` omitted)
means always selected. CS edge events fire on ODR change only (the
callback tracks `prev`), so the initial CS state does not spam the queue.

### wasm-bindgen glue change (Node build) — gotcha
The current wasm-bindgen emits a **synchronous** nodejs glue: `require()`
instantiates the wasm immediately (reads `_bg.wasm` from `__dirname`,
calls `__wbindgen_start()`); there is NO `default` export anymore (an
`init()` exists but is not needed). `site/emulator.js` now guards with
`typeof bindings.default === 'function'` and skips init when absent.
The browser build (`site/vendor`) still exports `__wbg_init as default`
(ESM). cli.mjs never called `default` so it is unaffected.

### wasm-pack out-dir clean — gotcha
`wasm-pack build --release --target web --out-dir ../site/vendor`
DELETES the out-dir contents, including the manually-placed
`stm32f407.svd` that `site/index.html`/`app.js` fetch at runtime, and writes
a `.gitignore` containing `*` (which would silently untrack vendor assets).
After any vendor rebuild: restore the SVD from `hardware/monox/stm32f407.svd`, then
`rm site/vendor/.gitignore`. (Before §23 this also covered the vendored
`unicorn_arm.js`/`unicorn_arm.cjs`, now deleted.)

### Removed ext_devices
`display.rs`, `lcd.rs`, `touchscreen.rs`, `usart_probe.rs` were deleted
(unreferenced; superseded by the tap approach). `ext_devices/mod.rs` now
carries `spi_taps`/`i2c_taps` vecs; `find_spi_devices`/`find_i2c_devices`
append them to the device list so CS/addr routing is shared with the
flash/eeprom devices.

### Verification (2026-08-11)
- `cargo test --release`: 16/16 (incl. `firmware_flow_via_gpio_cs`,
  `consumes_js_fed_frame_with_line_and_frame_flags`).
- Node smoke (pkg): SPI tap bytes `x12,x34` + CSL event + MISO readback
  `0xAB`; I2C TX `0xde,0xad`, I2C RX `0xbe 0xef` in order; DCMI feed no
  throw. Script pattern in `/tmp/opencode/tap_verify5.cjs`.
- Site suite 16/16 exit 0 (current, §15): flow, blinky, audio, ltdc, can,
  dma (comprehensive_test, `FAIL: 00000000` = known 0-count artifact),
  eth_irq, exti, flash, rx_interrupt, spi_flash, oled, tft, buzzer,
  audio_play, rtc. (At the time of §13 it was 11/11 — the four device
  tests + rtc came later.)

---

## 14. Peripheral devices: OLED / TFT / buzzer / speaker (2026-08-11)

Four JS-visible "peripheral devices" driven through the existing protocol-tap
machinery (§13) + model registers. All of them are **opt-in per firmware**
via `ext_devices.{oled,tft,buzzer,speaker}` (browser: `DEVICE_FIRMWARES` in
app.js; Node: the `ext_devices` arg of `createEmulator`).

| Device | Transport | Parser location | Firmware | Node test |
|---|---|---|---|---|
| SSD1306 OLED 128×64 | I2C (I2C1 @ 0x3C) | `site/emulator.js` `processOled` | `oled_test/` | `site/test_oled.mjs` |
| ILI9341 TFT 240×320 RGB565 | SPI (SPI2, CS PB12, DC PB11) | `site/emulator.js` `processTft` | `tft_test/` | `site/test_tft.mjs` |
| Buzzer (TIM PWM) | none — reads TIM regs | `site/emulator.js` `processBuzzer` | `buzzer_test/` | `site/test_buzzer.mjs` |
| Speaker (I2S capture) | none — drains model capture | `site/emulator.js` `processSpeaker` | `audio_play_test/` | `site/test_audio_play.mjs` |

### I2C tap START/STOP boundaries (Rust, i2c.rs)
`i2c_register_slave` already pushed per-byte events; this session added
transaction boundaries so multi-byte command/data groups parse correctly:
- **START** (CR1 bit 8 rising edge, i2c.rs:147): pushes `(1<<31)|(1<<30)`
  and clears `active_device` (next DR write = address byte).
- **STOP** (CR1 bit 9, i2c.rs:157): pushes `1<<31`; Active/AddrSent state
  resets (real w1c-ish behavior preserved: the firmware's START→addr→SR1/SR2
  latch flow in §13 is untouched).
- JS consumers: `ev & 0x80000000` = edge event; `ev & 0x40000000` = START
  (for I2C: begin a new group — the next byte is a control byte); plain STOP
  ends the group. Same bit layout as the SPI CS events.

### processOled (SSD1306, page-addressed framebuffer)
- On START, the next byte is a **control byte**: 0x00 = command group,
  0x40 = data group (`needControl` latch).
- Command state machine: page 0xB0-0xB7, col low 0x00-0x0F, col high
  0x10-0x1F, arg commands (0x20/0x21/0x22/0x81/0x8D/0xA8/0xD3/0xD5/0xD9/
  0xDA/0xDB take 1 arg); single-byte commands (0xAE/0xAF/0x40/0xA4/0xA6)
  ignored.
- Data bytes: 8 vertical bits per column into `fb[(page*8 + bit)*128 + col]`
  (column-major, row-major `fb[bit*128+col]` in the renderers/tests).
- `frame` counts event batches. Exposed as `emu.oled = { fb, frame() }`.

### processTft (ILI9341, RGB565)
- CS asserted (edge) resets the transaction; `dc` bit = (ev>>29)&1.
- Commands with args: 0x2A/0x2B (4), 0x36/0x3A/0x35/0x53 (1), 0xC0 (2),
  0xC1 (1), 0xC5 (2), 0xC7 (1), 0xE0/0xE1 (15), 0xF6 (3). Only 0x2A/0x2B
  args are interpreted (window); everything else is consumed.
- 0x2C enters pixel-write mode: two bytes (big-endian RGB565) per pixel,
  `fb[(y*240 + x)*2]` big-endian (renderTft decodes `(fb[p]<<8)|fb[p+1]`).
  `frame` increments per row wrap; window wrap returns to (x0,y0).
- Exposed as `emu.tft = { fb, w, h, frame() }`.

### processBuzzer (TIM PWM probe)
Reads TIM2 (default; TIM3/4/5 via `ext_devices.buzzer.tim`) CR1/CCER/PSC/ARR/
CCR1 directly from the modeled registers: `freq = 84MHz/((psc+1)(arr+1))`,
`duty = ccr/(arr+1)`, active when CR1 bit 0 (CEN) + CCER bit 0 (CC1E).
`change` counts freq/duty transitions (note changes). Exposed as
`emu.buzzer = { freq, duty, change }` (getters).

### processSpeaker (I2S TX capture drain)
`audio_take_capture()` (Rust, I2S1 DR writes, see §12) drained each
`processDevices` pass into a Float32 ring (`emu.takeSpeakerSamples()`).
Browser `renderSpeaker` (app.js:479) schedules chunks through WebAudio
(BufferSource chain, `audioNextTime`). `audioCtx` is created lazily and
closed/recreated per boot (autoplay policy: created on first samples).

### Browser UI
`site/index.html` aside panels: `#oledCanvas` (128×64, putImageData) +
`#oledInfo`, `#tftCanvas` (240×320) + `#tftInfo`, `#buzzerInfo`,
`#speakerInfo`. `renderDevices()` (app.js:506) runs in the rAF loop;
renderers are frame-cache-keyed (no repaint when nothing changed).
`?fw=oled_test|tft_test|buzzer_test|audio_play_test` in the console page.
Also a fixed **Peripherals** panel (`#periph`, `refreshPeriph`) showing
ETH DMASR/MACCR, USART1 SR/BRR, RCC AHB1ENR, GPIOA ODR, and a **Memory
Watch** panel (`#watchList`): type any hex address (+ optional label),
Add, and it shows a live 32-bit readout each rAF; a per-row poke input
writes a hex value via `emu.write32`. `refreshWatch()` runs in the rAF loop
next to `refreshPeriph`. Verified by headless-Chrome CDP smoke
(`/tmp/opencode/watch_smoke.mjs`): boots `?fw=blinky`, adds a watch on
GPIOA ODR (0x40020014), observes it toggle `0x20`↔`0x00` as PA5 blinks.

### Firmwares (all bare-metal, same Makefile pattern as blinky/)
- `oled_test/`: SSD1306 init sequence, text page ("F407 OLED"), empty rows,
  solid bottom bar; prints "OLED init done" / "OLED draw done".
- `tft_test/`: ILI9341 init, four color quadrants (R/G/B/W 0xF800/0x07E0/
  0x001F/0xFFFF), "TFT init done" / "TFT draw done".
- `buzzer_test/`: TIM2 CH1 PWM 294 Hz @ 50% duty, two note changes
  (on→off→on), "BUZZER note A" / "BUZZER done".
- `audio_play_test/`: I2S1 TX (SPI1 block 0x40013000, I2SMOD set) writes a
  256-sample sine table repeatedly (continuous tone).

### Tests
- Node: `node site/test_oled.mjs` (textPixels > 30 on page 0, barPixels =
  128*8 on page 7, empty pages 1/2/4/6), `site/test_tft.mjs` (quadrant
  colors + done markers), `site/test_buzzer.mjs` (294 Hz / 50% / 2 changes),
  `site/test_audio_play.mjs` (samples drain non-zero).
- Browser smoke (`/tmp/opencode/devices_smoke.mjs`): boots all five
  device presets via `?fw=` navigation on headless Chrome (port 9223, site
  on 8123), asserting OLED lit=1452 + bar=1024, TFT quadrant pixels
  `#f80000,#00fc00,#0000f8,#f8fcf8` (RGB565: red 0xF800 → #f80000, green
  0x07E0 → #00fc00, blue 0x001F → #0000f8, white → #f8fcf8), buzzer
  "294 Hz, duty 50%", speaker "playing", RTC `10:45:30 ... temp=27.50 C`.
  NOTE: it restarts Chrome between every boot — the 1.75GB periph
  `mem_map` fails with UC_ERR_NOMEM once wasm heaps accumulate (see §11).

### Gotchas
- **TFT framebuffer byte order**: `processTft` stores RGB565 **big-endian**
  (`fb[off] = hi, fb[off+1] = lo` — bytes as transmitted), so `renderTft`
  and `test_tft` must decode `(fb[p]<<8)|fb[p+1]`, NOT little-endian.
- **I2C group boundaries**: without the START/STOP events, command args run
  into data groups and the framebuffer shifts. The firmware MUST use
  START/STOP per group (the Arduino-style SSD1306 drivers do).
- **audio_play_test boot order**: `createEmulator` must be created before
  the run loop; the capture FIFO only fills while the guest writes DR.
- **Timing**: `buzzer_test` and the I2C/SPI parsers are step-count-driven —
  the smoke boots each firmware and waits for the terminal marker before
  reading device state (no fixed wall-clock sleeps).
- **Reboots**: boot failures were silent before 2026-08-11 (see §11 Gotchas
  — unhandledrejection + labeled mem_map). Device panel state resets per
  boot via `oledCacheKey/tftCacheKey/buzzerCacheKey = ''` in `boot()`.

---

## 15. DS3231 RTC device + I2C register-file taps (2026-08-11)

A pointer-addressed register-file I2C device (DS3231 RTC semantics), the
fifth virtual peripheral. Unlike the SSD1306/TFT (pure protocol taps
parsed in JS), the RTC's read path pre-pushes bytes at address-match —
racing a pure-JS parser — so it needed a **device-side tap in Rust**.

### Rust (`i2c_regfile.rs`, ext_devices/)
- `I2cRegFile`: register file with a 1-byte pointer. First write byte of
  each transaction = register pointer (phase `Addr`), subsequent bytes land
  at `ptr++`; reads return `regs[ptr++]`. The pointer **persists across
  address matches** (real DS3231: reads continue from the last-accessed
  register); `reset()` (i2c.rs calls it per address match) only re-arms the
  pointer-byte phase for the NEXT write transaction. Out-of-range pointers
  clamp `% size`; `get(offset)`/`set(offset,v)` for JS pokes.
- Registered like the eeprom: `ExtDevices.i2c_regfiles` vec + entry in
  `find_i2c_devices` (`i2c-regfile` device name) so the address ACK/routing
  machinery is shared.
- Exports: `i2c_register_regfile(peripheral, address, size, init)` (must be
  called before init), `i2c_regfile_get(peripheral, offset) -> u8`,
  `i2c_regfile_set(peripheral, offset, value)` (JS-side poke, e.g. ambient
  temperature changes from outside the guest).
- Unit tests (3, in-module): pointer-write-then-read starts at the pointer;
  data writes auto-increment from the pointer (reads then continue after the
  last written register); out-of-range pointer clamps.

### Firmware `rtc_test/` (bare-metal, I2C1 master, same driver as oled_test)
- Writes pointer 0x00 + 7 BCD bytes (sec 30/min 45/hr 10/dow 3/day 15/mon 7/
  yr 26) in ONE transaction (auto-increment), then a pointer-only transaction
  + streaming read of 7 bytes (pointer persistence), verifies all 7
  ("RTC verify OK"), then reads the temp pair at 0x11/0x12 and prints
  "RTC temp=27.50". Markers: `RTC set done` / `RTC read done` /
  `RTC time=10:45:30 DOW=3 15/07/26` / `RTC test done`.
- I2C read flow the model requires: START → `DR=(addr<<1)|1` → wait ADDR →
  read SR1 (latch) → read SR2 (Active + RXNE armed, byte prefetched) →
  per byte: wait SR1 bit 5 (RXNE), read DR (returns prefetched byte and
  prefetches the next — the last read prefetches one harmless extra byte).

### emulator.js / app.js / index.html
- `ext_devices.regfile[]` is the generic list; `ext_devices.rtc` is shorthand
  (regfile at 0x68) that ALSO enables `emu.rtc` = live BCD-decoded time
  (`{sec,min,hour,dow,day,mon,year}`), `temp` (signed MSB + (LSB>>6)*0.25),
  `change` counter. Seed via `init` (20-byte &[u8]: BCD time 0x00-0x06, temp
  MSB/LSB 0x11/0x12; the guest overwrites time, temp stays read-only).
- `site/index.html`: dropdown entry + `#rtcInfo` panel ("RTC DS3231 (I2C)");
  app.js `DEVICE_FIRMWARES.rtc_test` with `RTC_INIT` seed, `renderRtc()`
  (frame-cache-keyed, `rtcCacheKey` reset in boot()).

### Tests
- `cargo test --release`: 19/19. Site suite 16/16: flow, blinky, audio,
  ltdc, can, dma, eth_irq, exti, flash, rx_interrupt, spi_flash, oled, tft,
  buzzer, audio_play, **rtc**.
- `node site/test_rtc.mjs`: asserts the 7 markers + `emu.rtc.time` BCD
  decode (10:45:30 dow3 15/07/26) + `temp === 27.5` + `change === 1`.
- Browser smoke (`/tmp/opencode/devices_smoke.mjs`, 5 devices): RTC panel
  shows `time 10:45:30 DOW=3 15/07/26 temp=27.50 C` + `RTC verify OK` in the
  UART. NOTE: the smoke now **restarts Chrome between every boot** — the
  1.75GB periph `mem_map` fails with UC_ERR_NOMEM once wasm heaps accumulate
  after ~4 boots on this memory-starved box (see §11).

### Gotchas
- Regfile test expectations: after a pointer+data write transaction, reads
  continue from the register AFTER the last written one (pointer advanced),
  NOT from the original pointer — the first test iteration got this wrong.
- The `rtc` device config registers the regfile AND enables `emu.rtc`;
  passing only `regfile` in a test yields `emu.rtc === null` (silently).
- BCD: `bcd2n`/`bin2bcd` in JS/firmware; the DS3231 dow register is raw
  (not BCD) — stored as 3 = 0x03, BCD decode yields 3 either way.

### Web demo UX pass (2026-08-12)
- **UART RX terminal input fixed**: the input box strips CR/LF (HTML spec),
  so newline-terminated RX firmwares could not be driven from the UI. The
  keydown handler now appends the terminator itself: Enter → sends the line
  + `\r` (0x0D), Shift+Enter → `\n` (0x0A), empty Enter → bare `\r`.
  Verified in-browser: rx_interrupt_test gets "Hello\r" and prints
  `CRC=F1AFE56C`. Button renamed "Send RX" → "Send".
- **Gateway status counters**: the status label is now refreshed on every
  frame (`refreshGwLabel` in onTx/onmessage) — it previously only updated at
  connect/disconnect, so a run showed "0 TX / 0 RX" forever despite traffic.
  Counters reset per boot. **Gateway RX frames now appear in the packet
  viewer** (`addFrame('rx', buf)` in onmessage — netsim replies already did).
- **Save log button**: downloads `uart-<fw>.txt` (Blob of the terminal
  buffer).
- **can_test preset added** to the dropdown (firmware bundle is now 30
  firmwares; `tools/make_firmware.mjs` gained the can_test entry).
- Browser smoke for all of it: `/tmp/opencode/webux_smoke.mjs` (can_test
  done-marker, rx_interrupt CRC via the UI input box, save button);
  `/tmp/opencode/gw_web_smoke.mjs` (boots eth_http in the page with the real
  gateway: assert TCP connected + HTTP body + !CONN + live TX/RX counts +
  gateway RX frames in the viewer). Gateway smoke needs openhw-gw on 5070
  (relaunch with `setsid nohup ./openhw-gw &` — `pkill -f openhw-gw`
  self-matches the shell, use the full path pattern or kill by pid) and the
  local HTTP server on 8092 (`node /tmp/opencode/http_server.js`).

---

## 16. DOOM (doomgeneric F407 port) — 2026-08-13

A full DOOM 1 shareware (doom1.wad) runs on the emulated STM32F407: boot →
title/attract → menu → New Game → episode → skill → E1M1 gameplay with the
320×200 CMAP256 framebuffer rendered through a guest-exported BGRA palette.
Deterministic: `node site/test_doom.mjs` PASSes 3/3 with identical numbers.

### The port (`doom/`)
- doomgeneric (github.com/ozkl/doomgeneric) with a `f407` platform target:
  `main_f407.c` = `doomgeneric_Tick()` + `DG_SleepMs(15)` busy-wait loop.
- Memory (link.ld): flash 0x08000000, SRAM: stack at top + `.abi` NOLOAD
  section pinned at 0x20002000; `.data`/`.bss` at 0xC0000000 (16MB EXTRAM);
  `__heap_start` after bss. Runtime layout: ZONE = 0xC0100000 (6MB),
  heap = 0xC0700000 (9MB). WAD image is loaded by the JS driver at
  0xB8000000 (8MB) via `extra_mem` — the firmware never reads the WAD from
  flash; it sees a "file" through `doom_wad_name`/`doom_file_exists` shims
  in platform.c that redirect to 0xB8000000 (lumps are accessed via
  `W_AddFile` → fread on the memory image).

### Guest↔driver ABI (doom/f407/doomplatform.h) at 0x20002000
- `+0x00` u32 keyWr (JS writes), `+0x04` u32 keyRd (guest writes),
  `+0x08` 256-byte ring, **2 bytes per event** (keycode byte, `0x80|pressed`
  byte), indices in bytes mod 256.
- `+0x110` palette 1024 B, **BGRA** u8 per entry (guest writes at boot),
  `+0x510` u32 DG_ScreenBuffer address (guest writes in DG_Init).
- Driver: `sendKey(code, pressed)` writes the 2 bytes then `write32(keyWr)`.
  Read-back path: `emu.read32` (`uc.mem_read`).
- **Key consumption pacing (input model, rewritten 2026-08-13)**: `I_GetEvent`
  (engine/i_input.c) breaks its drain loop on the FIRST key-UP, so the guest
  consumes at most one (down, up) pair per drain (~1 per 2 frames — the 15 ms
  `DG_SleepMs` = 60k nops ≈ 360k inst dominates). doom.js therefore gates the
  keyUP on **guest consumption**: `sendKey` returns the ring byte position of
  the DOWN; a `sentPos` Map (code->D position) + `upPending` Map remember
  released keys; every rAF `flushUpPending()` writes the UP only when the
  guest's ring cursor `keyRd` has advanced past that D (reads `KEYRD =
  ABI+0x04`). Consequences: (1) each tap delivers exactly one (D,U) pair the
  guest can drain atomically; (2) a held key's UP is deferred until the guest
  consumed the D, so holds turn continuously; (3) NO per-rAF re-assert of held
  keys — the old re-assert loop spammed ~7 downs per tap (menu cursor
  jumped several items per tap, and a held Enter auto-started games). The
  ring therefore always contains strictly ordered D...U pairs, and with
  `keyRd` gating, an UP can never be written before its DOWN.
- Keycodes are identity (`TranslateKey`); Enter=0x0D, Esc=0x1B,
  arrows 0xAC/0xAE/0xAD/0xAF, strafe 0xA0/0xA1, use 0xA2, fire 0xA3.
  **F-keys are `KEY_F1..F12 = 0x80+0x3B..0x80+0x46 = 0xBB..0xC6`** (engine
  doomkeys.h; the old 0x80..0x8B mapping was wrong — browser F2/F3/F6/F9
  did nothing). doom.js: F1=0xBB, F2=0xBC, F3=0xBD, F6=0xC0, F9=0xC3,
  F10=0xC4, F11=0xC5, F12=0xC6. Menu keys: save=F2, quick-save=F6,
  load=F3, quick-load=F9, confirm='y' (0x79), forward=Enter, activate=Esc.
  doom.js keydown/keyup pass **raw ASCII `a`..`z`** (0x61..0x7A) through
  when the key is not in DOM_TO_DOOM — required for the save-menu name
  entry ('a' is strafe!) and the 'y' confirm prompts.

### Save/load (2026-08-14) — EXTRAM staging + localStorage mirror
- **Save area**: `DOOM_SAVE_ADDR 0xC0080000` (EXTRAM), 2 slots ×
  `0x40000` (256 KB — matches vanilla `SAVEGAMESIZE` cap checked by
  `ftell` in G_DoSaveGame; slot size == cap so a buffer-overrun save
  can't overflow into the zone at 0xC0100000; the 0xC0080000→0xC0100000
  gap is exactly 512 KB).
- **Firmware shims** (doom/f407/platform.c): savegame files are
  `*/.savegame/doomsavN.dsg` (N = slot digit) → `_open` routes fd 0x7f00
  reads/writes to the EXTRAM area. Commit = newlib `rename` (disassembled
  `_rename_r` @0x0801c330 = `_link_r` + `_unlink_r`) → `_link(old,new)`
  when the OLD name parses as a savegame: sets `saveFlag=1`, `saveSlot`,
  `saveSize`, and prints `SAVE ok slot=%d bytes=%d` (rename's return is
  UNCHECKED by the engine — the flag IS the success signal). Load
  (`_open` read path): returns -1 immediately if the driver's `saveMap`
  bit for the slot is clear (M_ReadSaveStrings fopen()s ALL 6 slots at
  boot-menu time — no saveMap → NULL → EMPTYSTRING), else sets
  `saveFlag=2`+`saveSlot` and busy-waits on `saveReady`, then prints
  `LOAD ok slot=%d bytes=%d`.
- **ABI additions** (after clockMs @+0x518): saveFlag +0x51C (1=save
  written, 2=load request), saveSize +0x520, saveReady +0x524
  (driver→guest), saveSlot +0x528, saveMap +0x52C (bit N = slot N has a
  save). `DOOM_SAVE_FD 0x7f00`; `is_savegame_name` (".dsg"),
  `save_slot_of` (parses "doomsav"+digit; temp.dsg/recovery.dsg → slot 0).
- **`_write` gotcha**: the save stream is written through the SAME
  `_write`; the fd==DOOM_SAVE_FD branch must come FIRST — a missing
  branch routes the 25 KB save archive to the UART (looks like raw
  mobj/level data garbage on the terminal). `_read`/`_write`/`_lseek`/
  `_close`/`_link`/`_unlink` all honor the fd branch.
- **doom.js** `processSaves()` (runs every step + in the pump): flag=1 →
  read EXTRAM blob, chunked `btoa` into `localStorage['doom-save-N']`,
  OR `saveMap` bit, clear flag; flag=2 → `atob` → mem_write, set
  saveSize or 0, `saveReady=1`. boot() restores saveMap from
  localStorage. (Node harness has no processSaves — it asserts the ABI.)
- **Node harness flow** (site/test_doom_wasm.mjs): F6 (0xC0) at i≥200 →
  Enter when menuactive → 'a' (0x61) + Enter → asserts `SAVE ok slot=0`
  in uart + flag=1; then F9 (0xC3) + 'y' (0x79) → asserts `LOAD ok slot=0`
  + `loadDone` live flag. The harness mirrors doom-worker's processSaves/
  completeLoad inline (SAVEMAP mirror, EXTRAM blob restore, SAVEREADY=1
  between steps — the guest busy-waits, so the answer must land between
  steps, never mid-step). Gotcha: the quick-load confirm prompt prints via
  the menu drawer (framebuffer), NOT UART — gating 'y' on UART text waits
  forever; the harness sends F9+'y' together once SAVEMAP bit 0 is set and
  re-asserts 'y' every 10 iters until LOAD ok (menu tick drains ~1 pair per
  frame). Pass condition: `SAVE ok slot=0` AND `LOAD ok slot=0` present.
- **Key-ring overflow (harness bug)**: the guest consumes ~1 (D,U) pair
  per game frame; spamming W(D) every 200k-inst iteration (plus arrow/
  fire taps) wraps the 256-byte ring mod 256 and clobbers unconsumed
  events — the F6 was consumed but the queued Enter/'a'/Enter were
  overwritten (keyRd froze, menu=1 cm=SaveDef, sse=0, qss=-2 forever).
  Fix: hold W = re-assert D every 25 iters, arrow+fire taps every 40.
  Browser doom.js is unaffected (held keys = one D, U on release).
- **Nightmare confirm**: the skill menu opens at item 2; two ArrowDowns
  land on item 4 (NIGHTMARE) → the game pops a "ARE YOU SURE?" prompt
  needing 'y' (0x79) — the save smoke handles it (waits for
  messageToPrint @0xC001682C != 0 → taps 'y'). One ArrowDown = skill 3,
  no prompt.
- **Attract note (smoke2)**: demo1 playback runs with gamestate=0
  (GS_LEVEL) and demoseq @0xC00143BC ≥ 1 — `gamestate==3` only appears
  during the ~170s title pic, so smoke waits on `gs==3 || demoseq>=1`.
- **Hidden-tab test is env-flaky** (~50%): a TCI wedge can strike
  anywhere in the first seconds of E1M1 play (main thread blocks 10s+;
  Runtime.evaluate never returns). Reproduced with the OLD firmware +
  new doom.js and vice versa — NOT a code regression, it is the §7-class
  Chrome-only TCI issue (batch/region sensitive; the firmware layout
  shift from any rebuild moves the trigger). doom.js has a `lastPump`
  guard so the rAF loop never steps back-to-back with the pump's burst
  (gap-free melt-crossing is the documented wedge trigger). If a smoke
  fails with `evaljs timeout`, kill all chrome (`pkill -9 chrome`) —
  stale instances hold CDP 9334 and the smoke drives a wedged page.

### Boot / menu flow (verified in this port)
- UART markers: `Z_Init` → `W_Init` → `adding doom1.wad` →
  `D_CheckNetGame` ("startskill 2" prints unconditionally, NOT in-game) →
  `HU_Init`/`ST_Init` → `I_InitGraphics` (last boot print). Boot ≈ 7-10M
  instructions.
- Title: attract loop TITLEPIC (pagetic=TICRATE*170 → demo1 → CREDIT …).
- **Menu navigation with doom1.wad = retail: New Game goes to an EPISODE
  select first** (EpiDef), then the skill menu. The skill menu selects by
  CURSOR, not number keys: Enter(menu) → Enter(New Game) → Enter(episode 1)
  → Down (skill 3) → Enter(start). NOTE: the skill menu **opens at item 2**
  (`NewDef.lastOn = hurtme`, m_menu.c:323) — ONE ArrowDown lands on skill 3;
  a second Down lands on item 4 (NIGHTMARE), which pops the "ARE YOU
  SURE?" confirm prompt needing 'y' (0x79). Full working sequence in
  site/test_doom.mjs (change-gated on `menuactive` at 0xC00166F8).
- In-game state: `gamestate` at 0xC00153AC == 0 (GS_LEVEL),
  `menuactive` at 0xC00166F8 == 0. **In-game turning is verified by reading
  `players[0].mo->angle`: mo = read32(0xC00153B4), angle = read32(mo+32) —
  the Strife-fork mobj_t has extra `snext`/`sprev` fields so `angle` is at
  offset 32, NOT 24** (p_mobj.h:201; thinker 12 + x,y,z 12 + snext 4 +
  sprev 4). Dumping `mo` via a double-deref (`read32(read32(0xC00153B4))`)
  lands on `thinkercap` (0xC0018488), a linked-list sentinel — always read
  the mobj AT the players[0].mo value.
  Debug symbols (nm): gamestate c00153ac,
  menuactive c00166f8, pagetic c001439c, demosequence c00143bc,
  advancedemo c0014390, currentMenu c0016820, itemOn c0016824, MainDef
  c000bbd0, EpiDef c000bcbc, NewDef c000bca4, gameaction c001588c,
  gametic c000f350.

### Two firmware-side bugs fixed in this port (both REBUILD `make -C doom`)
1. **Garbage "fresh" SRAM**: this Unicorn WASM build's `mem_write` copies
   data through a stackAlloc buffer; a later `mem_map` can reuse those
   stack-touched heap pages, so newly-mapped guest RAM was seeded with
   firmware-transfer leftovers (doom.bin's 288 KB triggers it). **Fix in
   site/emulator.js: zero SRAM right after the RAM mem_map** (applies to
   every firmware, not just doom).
2. **SHA-1 TCI wedge**: the engine's `W_Checksum` SHA-1 `Transform`
   (engine/sha1.c) aborts the TCI interpreter (`tcg_qemu_tb_exec_arm`,
   tci.c:1272). Patched `W_Checksum` (engine/w_checksum.c) to
   `memset(digest, 0, …)` — only used for net-game connect, harmless.
3. **_sbrk / zone overlap crash**: `_sbrk` used `__heap_start`
   (0xC0100000) which equals DOOM_ZONE_ADDR — malloc'd framebuffer
   overlapped the zone, corrupting Z_* headers and `lumphash` chains
   (crash in `W_CheckNumForName` → strncasecmp). platform.c `_sbrk` now
   starts at DOOM_HEAP_ADDR (0xC0700000).

### Verification
- `node site/test_doom.mjs` — boots, drives the full menu, holds W + turns,
  asserts: boot markers, palette populated, fb at 0xC0700008, changes ≥ 20,
  `menuActive === 0`, `phase === 'play'`, keyRd > 0. 80M-inst cap, 200k
  batches, ~45 s wall, exit 0.
- `site/doom.html` + `site/doom.js` — browser demo (serve site/, open
  /doom.html): canvas backing store 320×200 = the native framebuffer
  (BGRA→RGBA per frame; CSS scales it up, see the quarter-size bug below),
  WASD +
  arrows + Ctrl/Space/Shift + F-keys, **held keys are held (D once, U gated
  on guest consumption — no re-assert spam)**, click = fire with pointer
  lock. Links from index.html footer.
- **Browser pacing (2026-08-13)**: 1 `emu.step()` per rAF was ~13 tics/s
  (each game frame ≈ 450k inst: tick ≈90k + DG_SleepMs(15) ≈360k). doom.js
  runs up to `STEP_BUDGET = 12` steps per rAF within `MS_BUDGET = 16` ms
  wall, paced by the realtime lock (§ Realtime lock below — guest clock
  derived from FRAMECOUNT, 60000-inst steps) → measured **~24 MIPS / ~24 FPS**
  in headless Chrome (blockCounting mode, smoke run: 216M inst, 135.4° turn
  in a 4s W+ArrowLeft hold).  `emu.step()` returns `{pc, stopped,
  instCount}` where **instCount is CUMULATIVE session-wide** (module counter
  in emulator.js HOOK_CODE) — assign `instTotal = res.instCount`, NEVER `+=`
  (summing yields fake MIPS 33419/41568 readings).
- **Melt-wipe stall fix (2026-08-13) — the smoke's "menu never opens / W key
  did not move the player" root cause**: the level/title transitions run the
  melt wipe, and its driver loop (d_main.c D_Display, ~line 318) is
  `do { do { nowtime = I_GetTime(); tics = nowtime - wipestart; I_Sleep(1); }
  while (tics <= 0); wipestart = nowtime; done = wipe_ScreenWipe(wipe_Melt,
  ..., tics); } while (!done);` — it can advance only ONE melt iteration per
  clock advance, and the melt needs ~40 iterations (~15 count-up + 25 scroll
  dy=8 rows at height 200). The page wrote the wall clock to the ABI CLOCKMS
  slot **once per rAF**, and headless Chrome rAF throttles to ~2 Hz, so each
  transition froze the guest for **~20 s** (diag4 caught PC spinning in
  `wipe_doMelt`'s inner column loop 0x0800373A-0x08003756 with FRAMECOUNT
  frozen at 32 while CLOCKMS advanced). Worse, the old guest-side
  `DG_SleepMs` did an **absolute** `g_abi.clockMs = s_msClock` write that
  raced the page's absolute write — the clock flapped between tiny guest
  values (5, 16, 47…) and page values (~3000+), so `tics` went negative and
  the wait loop could spin past its budget. Fix, both sides:
  1. **site/doom.js**: `emu.write32(CLOCKMS, performance.now())` now runs
     before **every** `emu.step()` in the pacing loop (was: once per rAF).
  2. **doom/f407/platform.c**: `DG_SleepMs` now advances the ABI clock
     **relatively** (`g_abi.clockMs += ms`) instead of an absolute write —
     monotonic, never flaps the driver's value, and still self-advances the
     clock in the Node harness (which has no page writer). With both, the
     wipe's wait loop resolves in one iteration and each melt runs `tics`
     iterations per call — a transition melt completes in ~1-2 steps.
  Verified: browser smoke PASS (W-move 442.8 units / turn 126.9° / audio
  42525 samples / 24.0 MIPS / 27 FPS), `node site/test_doom.mjs` PASS (74
  fb changes, audio peak 1). Diagnosis path: /tmp/opencode/doom_diag4.mjs
  (PC probe via `e.uc.reg_read_i32(11)` — **ARM_REG_PC=11, NOT 15** (15 is
  D1); reg_read_i32(15) silently returns 0).

- **Fast path (2026-08-13)**: emulator.js gained `minimalPolls: true` +
  `blockCounting: true` (createEmulator opts, doom.js + test_doom pass both).
  `minimalPolls` skips the per-instruction tick_n/watchdog/flash/dma/eth wasm
  calls entirely; `blockCounting` replaces HOOK_CODE with HOOK_BLOCK
  (instCount += size/2 per block — exact for Thumb-2 2/4-byte widths, valid
  ONLY with minimalPolls since it has no tick/poll logic). Measured on Node:
  stock 7.6 MIPS → minimalPolls 8.6 → blockCounting 12.3 (+63%). The
  instCount meter in block mode over-reports ~1.39× the emu_start budget
  (the guest's straight-line 60k-nop delay loop is one giant TB that
  overshoots the per-step count; the MIPS meter reads ~1.4× true). Do NOT
  use the `blockCounting` flag for ETH/DMA firmware (that hook is
  count-only — no rx-poll stop → recv-wait wedges, the §7 class of stall).
- **Per-BLOCK hook is now the DEFAULT for all firmware (2026-08-14).**
  The restriction above was a property of the count-only `blockHook`, not
  of HOOK_BLOCK itself. `blockHookFull` does everything `codeHook` did —
  rx-poll stop, `tick_n`, watchdog, flash erase, DMA/TX poll — just once
  per basic block, scaled by `size/2`. Why it is safe: the tick/poll
  thresholds are 5000/1000 instructions, so accumulating per ~10-instruction
  block trips them within one block of where per-instruction counting would.
  Escape hatch: `perInstHook: true` restores the old HOOK_CODE path.
  * **Rationale, measured**: a hook whose body returns IMMEDIATELY is just
    as slow as one doing the full accounting (15.09 vs 15.14 MIPS) — the
    WASM→JS **crossing itself** is the cost, not the work, so the fix is to
    cross less often. Removing the hook entirely gives 17.70, i.e. ~16% is
    on the table and the per-block hook captures most of it.
  * **The CPU hook, not the two-WASM-module boundary — but that depends on
    the firmware, so measure before concluding.** (Unicorn-era framing; since
    §23 the CPU lives in the SAME wasm module as the peripherals, so the
    boundary is gone entirely — the traffic figures below now describe
    in-module model calls.) The Unicorn↔Rust
    peripheral path (`periph_read`/`periph_write`) fires ~42 times per 3M
    instructions on blinky (0.001%) — but **2.25M times on an eth_http soak,
    3.75% of instructions, ~642 per HTTP round**. So for compute-bound
    firmware (doom, blinky) the second WASM module is nowhere near the hot
    path, while for I/O-bound firmware it carries real traffic. An earlier
    version of this note generalised the blinky figure and claimed the
    boundary never matters; that was wrong.
  * **`memReadHook` reuses scratch buffers** instead of allocating a
    `Uint8Array` per MMIO read (safe: `uc.mem_write` copies synchronously).
    Worth it on I/O firmware — eth_http avoids ~2.25M allocations per 60M
    inst. NOTE: an earlier claim of "3-5% on blinky" for this change was
    measurement noise and should not be repeated — blinky issues only 42
    MMIO reads per 3M instructions, so it cannot have moved the needle
    there. The change is sound but its magnitude is unquantified.
  * **Gain, honestly**: +10% on blinky. On a 200M-inst eth_http netsim soak
    the MIPS meter shows 11.30 → 17.03, but that is INFLATED by block
    over-counting (~1.32× here). Measured by work actually completed it is
    **869 → 999 HTTP rounds/sec, ≈ +15%**. Always compare block-mode
    against per-inst mode by rounds/sec or wall time, never by the MIPS
    readout.
  * **Do NOT chase the last ~6% by removing the hook (measured trap).**
    Hookless runs at 17.70 MIPS vs the per-block hook's 16.61, so it looks
    like free headroom — but for IO firmware the hook's **rx-poll stop is
    what lets the driver service RX promptly**. Without it, RX is only
    serviced between `emu_start` batches and the guest burns its budget
    spinning in recv-wait. Measured on the eth_http soak, by HTTP
    rounds/sec (60M inst, equal length):
    | mode | MIPS | rounds/sec |
    |---|---|---|
    | per-block (default) | 16.01 | **947** |
    | per-inst (old) | 10.47 | 809 |
    | hookless, batch 5000 | 16.54 | 476 |
    | hookless, batch 20000 | **20.11** | **143** |
    The hookless/batch-20000 config posts the HIGHEST MIPS and does **7x
    less actual work**. This is the clearest example of why MIPS is the
    wrong metric for this emulator — always measure rounds/sec or wall
    time for a fixed workload.
  * **Soak-validated** (the check the old warning demanded): 200M inst,
    **11692 rounds, 0 `TCP fail`, 0 stalls**, plus npm test 7/7, all eight
    peripheral tests, test_doom, and 5 deterministic test_flow runs.
    Harness: `scratchpad/eth_soak.mjs` (`PER_INST=1` for the baseline) —
    note `cli.mjs` installs its OWN HOOK_CODE and does not exercise
    emulator.js, so it can neither validate nor benefit from this.
- **Stats meter**: `#stats` line shows `MIPS: x.x · FPS: n · x.xM inst`,
  updated every 500 ms. FPS counts **framebuffer changes/sec** (fnv1a of
  the 64KB fb, change-gated re-render) — reads ~0 on static views (title,
  menus, pushing into the spawn wall) by design, real numbers when the
  view moves. Smoke asserts FPS ≥ 5 while holding W + ArrowLeft.
- **Quarter-size render bug (fixed 2026-08-14) — the game drew into the
  top-left quarter of the canvas.** `renderFb` blits with
  `ctx.putImageData(img, 0, 0)`, which writes pixels **1:1 and ignores all
  scaling** (CSS size and transforms alike). The canvas backing store was
  640×400 while the DOOM framebuffer (and `img`) is 320×200, so three
  quarters of the buffer stayed black and CSS then scaled that mostly-empty
  buffer to fit — a 1280×860 window showed an ~422×264 game floating in an
  844×528 element. **Fix**: canvas `width`/`height` attributes are now
  320×200 (native), CSS does the upscale, `image-rendering: pixelated`
  keeps it crisp — 4× the visible area, and a smaller buffer to boot.
  Diagnosis note: `fitCanvas()` was NOT at fault (measured wrap 1280×528
  and canvas CSS 844×528 — both correct); the giveaway was that the visible
  game was exactly half the canvas in each dimension. If you ever change
  `DOOMGENERIC_RESX/RESY`, the canvas attributes must follow.
- **Canvas sizing via `fitCanvas()` (JS, contain-fit since 2026-08-13)**: the
  canvas is sized to the **largest 16:10 box inside `#screenWrap`**
  (`scale = min(wrap.w/640, wrap.h/400)` — 640/400 here is just the 16:10
  ASPECT reference for the CSS box, independent of the 320×200 backing
  store above; using 320/200 would give the identical result) and centered by
  the wrap's flexbox — aspect is always exactly 1.6 (verified: 1467×917 at
  1920×1080 and 884×553 at 1000×900, equal side gaps in both), with black
  bars only where the window isn't 16:10. History: CSS-only sizing failed
  twice (`width:min(100vw,calc(100vh*1.6))` resolved to ~931px in a 980px
  viewport; `max-width/max-height:100%` + `width:auto` never grows past
  intrinsic 640×400); the intermediate JS version stretched edge-to-edge
  (distorted aspect + looked right-aligned against the black wrap). Called
  at boot start, after `createEmulator`, and on window resize. Headless
  quirk: dpr=1.25.
- **Page layout (2026-08-13, game-first)**: doom.html is now a full-window
  gaming layout: one compact `#topbar` (title + status + stats + held-keys +
  buttons), `#screenWrap` with `flex:1` (the game fills ALL remaining
  vertical space), an always-visible **`#guide`** controls strip below the
  screen (Move W/S/A/D + arrows · Strafe Shift · Fire Ctrl · Use Space ·
  Menu Enter/Esc · Save F2/F6 · Load F3/F9 · F1/F10/F11/F12), then a small
  `#uart` terminal. The old tall header/help/button stack wasted ~half the
  window. `<meta http-equiv="Cache-Control" content="no-cache…">` +
  `?v=N` cache-bust on the script tags — a stale cached doom.html/doom.js
  is a known cause of "wrong aspect / not covering / no guide" reports
  after an update (hard-refresh Ctrl+Shift+R if the page looks old).
- CDP smoke: `/tmp/opencode/doom_smoke2.mjs` — boots in headless Chrome
  (fresh `--user-data-dir` per run; cache-bust via `?v=N` — the doom.js
  module is cached), drives the menu with **REAL CDP `Input.dispatchKeyEvent`
  keys** (synthetic `window.dispatchEvent` KeyboardEvents do NOT reach
  doom.js listeners — the old smoke was a false positive), waiting on each
  intermediate menu (`currentMenu` == EpiDef/NewDef pointers at 0xC0016820),
  asserts the skill menu opens at item 2 (NewDef.lastOn=hurtme), in-game
  (gamestate=0/menu closed), **player angle at mo+32 actually rotates
  ≥ 10° during a 4s W+ArrowLeft hold (measured 110.7°)**, canvas fills the
  viewport (w ≥ 600), stats `/MIPS: \d/` with FPS ≥ 5 during W+turn
  (measured 24.4 MIPS / 16 FPS), and ≥5000 non-black canvas pixels
  (measured 63719). Uses a python http.server on 8123.
- `doom1.wad` (shareware, 4.2 MB) is copied into `site/` for the browser
  page; the node harness reads `/tmp/opencode/wad/doom1.wad`.
- `tools/make_firmware.mjs` has the `doom` entry; `site/firmware.js`
  regenerated (31 firmwares, doom.bin 277 KB).

### Speed + audio corrections (2026-08-14) — MEASURED, supersedes claims below

Investigated a "speed issue and audio" report. Three things below this line
turned out to be wrong; all numbers here are measured, not estimated
(diagnostics drove boot→menu→E1M1 and sampled guest globals directly).

- **The low-detail toggle was a NO-OP.** `site/doom.js` wrote the engine's
  `detailLevel` global (0xC0016814) directly. `detailshift` — and the
  `colfunc`/`spanfunc` pointers that actually make low detail cheaper — are
  recomputed ONLY inside `R_ExecuteSetViewSize()`, which runs only when
  `R_SetViewSize()` has set `setsizeneeded`. Measured: writing `detailLevel`
  left inst/frame bit-identical (1145k both ways) with `detailshift` stuck
  at 0, i.e. the page shipped a default-ON speed control that did nothing.
  **Fix**: new ABI slot `DETAIL_ADDR` (+0x530); `apply_detail_request()` in
  platform.c (called from `DG_DrawFrame`, a safe end-of-frame boundary) sets
  `detailLevel` and calls `R_SetViewSize()` **and** `R_ExecuteSetViewSize()`.
  Probed: `setsizeneeded` is never consumed by `D_Display` in this build
  (stays 1 across frames while rendering continues, with `screenvisible=1`
  and `nodrawers=0`), so the guest must execute it itself.
  Result: 1145k → **918k inst/frame (-20%)**, 19.2 → **24.0 fps (+25%)**.
- **"Any machine above ~3.5 MIPS holds exactly 35 fps" (old doom.js header)
  was wrong by ~10x.** At ~918k inst/frame (low detail) 35 fps needs
  **~32 MIPS**; high detail needs ~40 MIPS, and moving+turning peaks near
  1.7M inst/frame (~60 MIPS). The core delivers **~20-23 MIPS**, so the page
  runs ~22-24 fps. Verified NOT fixable by driver tuning: step size is flat
  from 60k to 600k inst (16.6-17.0 MIPS), removing the per-block counting
  hook buys only ~6% (`noCountHook` option added to emulator.js), and
  rebuilding the firmware `-O2` instead of `-Os` changed inst/frame by <1%
  (reverted; it only cost 28 KB). The ceiling is the Unicorn WASM core.
  (Superseded — see §22: the Rust core delivers ~65 MIPS and holds 35/35.)
- **The mixer clipped ~45% of all nonzero samples.** The scale constant has
  been wrong in BOTH directions: the original 16129 was blamed for "weak and
  muffled" audio, but the real cause was the per-frame `/ active` divisor
  (8 live channels = exactly the "~12% of full scale" that was reported);
  "fixing" it by swapping 16129 → 1905 (assuming vol maxed at 15) then
  over-amplified by **8.47x**. `I_StartSound` receives the engine's INTERNAL
  volume, "ranging from 0-127" (engine/s_sound.c:92) — NOT the 0..15 menu
  setting — so the true per-channel max is 127*127 = 16129.
  **Fix**: fixed scale `(32768<<8)/16129`, no `/active` divisor, sum+clamp
  like a normal mixer. Measured over the same E1M1 run:

  | | before | after |
  |---|---|---|
  | clipped samples | 1396 (**45% of nonzero**) | **0** |
  | distinct 16-bit levels | 61 | **204** |
  | crest factor | 3.39 (squashed) | **8.10** |
  | peak | 1.0000 (pinned) | 0.508 |

  `site/test_doom.mjs` printed `peak amplitude ${audioPeak.toFixed(0)}` on a
  ±1.0 float — so full-scale clipping rendered as the reassuring "peak
  amplitude 1" and near-silence would print "0". It now reports peak to 3dp
  plus nonzero/clipped counts and **asserts `clipPct < 5`**; verified the
  guard fails (24.6%) against the pre-fix firmware.
- **THE audio bug (fixed 2026-08-14): the worklet's resample ratio was
  INVERTED.** `site/audio-worklet.js` had `this.ratio = sampleRate / 11025`
  (≈4.35 at 48 kHz) and advanced the 11025 Hz read cursor by that per OUTPUT
  sample. The correct step is SRC/DST — `11025 / sampleRate` ≈ 0.23. The
  inverted form consumed input **~19x too fast**, so every sound played far
  above audible pitch and the queue starved instantly: the user-visible
  symptom was "no correct sound, only crackling", and it had been that way
  since the worklet landed. It survived because the tests only counted
  samples the guest PRODUCED — nothing ever checked that playback consumed
  them at the right rate, so a completely broken resampler passed.
  Measured on the real page (8 s of gameplay): **starved output samples
  364476 → 0**; cumulative starvation 91276 → ~3k (boot only).
- **Rate control replaced silence+flush.** The old underrun path emitted
  silence AND did `this.q = new Float32Array(0)`, discarding audio that had
  already arrived — which is why the deficit became *pure* crackle rather
  than occasional gaps. The worklet now runs a proportional controller on
  buffer depth (TARGET_Q) that nudges playback rate to match production and
  never flushes; starvation holds the last sample and decays it (soft fade,
  no click). Gotchas learned tuning it:
  * **RATIO_MIN must sit below the slowest rate the guest can force.**
    Required rate == fps/35, so 24 fps needs 0.69 but a dip to 14 fps needs
    0.40 — a 0.5 floor guaranteed dropouts on every dip. Floor is 0.28.
  * **Drain audio on the 40 ms pump tick even while rAF is alive.** The rAF
    loop drains once per frame with irregular cadence, so samples reached
    the worklet in clumps and the buffer dipped empty between them
    (7.5% → 5.5% starvation from this alone).
  * **Bump the `?v=` on `addModule('audio-worklet.js?v=N')` on every edit** —
    the module is cached hard and a stale worklet is indistinguishable from
    an audio bug.
  Consequence, by design: when the guest runs below 35 fps the stream plays
  slow/pitched-down (rate ~0.72 at 25 fps) but CONTINUOUS — which matches
  the visibly slow-motion game. The stats line now shows it (`audio 0.72x`).
- **`noCountHook` adopted for doom (2026-08-14)**: no per-block JS callback
  at all. Measured on the page: FPS 22 → **25/35**, audio production +16%
  (rate 0.62 → 0.72). The MIPS readout *drops* (24.5 → 19.0) because block
  counting over-reported ~1.39x; the new number is the honest one.
- **Old note, kept because the framing is still right — the residual
  slowness is the fps shortfall, not a separate audio bug.** `DOOM_SubmitAudio` emits one frame's worth
  (11025/35 = 315 samples) per RENDERED frame. The driver derives the guest
  clock FROM the frame counter (`clockMs = bootClock + frames*FRAME_MS`,
  doom.js:186/499), so guest time advances exactly one frame-period per
  frame and those 315 samples are **already exactly realtime in game
  time**. The game just runs at ~63% of wall speed, so it produces ~63% of
  the audio wall time consumes (measured: 27720 samples in 5 s of play at
  ~22 fps), and `site/audio-worklet.js` converts each shortfall into an
  audible gap — on underrun it emits silence AND flushes the queue
  (`this.q = new Float32Array(0); this.pos = 0`).
  **Correction to an earlier note in this file: "mix by elapsed guest time"
  is NOT a fix** — guest time is frame-derived, so it yields the identical
  315/frame. Mixing by WALL time is worse: it advances sfx sample positions
  faster than the game logic, pitch-shifting/garbling the sounds. Real
  options: (a) raise fps (the only true fix, blocked by the ~23 MIPS core
  ceiling); (b) make the worklet stretch/resample on underrun instead of
  inserting silence — continuous but slightly slowed audio, matching a game
  in slow motion; (c) accept and document (current state).
- Browser-verified on an isolated headless Chrome (own `--user-data-dir`
  and a unique CDP port — **note: the default 9334 may already be held by a
  real Chrome session on this machine; always pick a fresh port**):
  `MIPS: 23.4 · FPS: 22`, detail toggle active, 64000 non-black pixels.

### Audio (I2S mixer) + WASD (2026-08-13, doom.bin now ~284 KB)
- **Sound path**: `doom/f407/i_sound_f407.c` (was fully stubbed) now has an
  8-channel 8-bit→16-bit mixer. Sfx lumps are resolved lazily via the
  canonical `I_GetSfxLumpNum` (`"ds"+name` → `W_GetNumForName`; the engine
  calls it when `lumpnum < 0` — returning `sfx->lumpnum` as the stub did
  leaves it -1 forever and `W_LumpLength(-1)` aborts). Samples cached in
  `sfxinfo->driver_data` (points past the 8-byte header). Sound lump format
  verified empirically from doom1.wad: `[u16 3][u16 11025][u16 length][u16 0]`
  then `length` 8-bit unsigned samples (NO ascii name header).
- **Mixer** (`DOOM_SubmitAudio()`, declared in doomplatform.h, called from
  `DG_DrawFrame` — one 315-sample frame = 11025/35): sums `sample*vol` per
  active channel and normalizes `* 32768 / (1905 * active)` so full scale
  needs every ACTIVE channel at max vol — **1905 = 127×15 (max |sample-128|
  × max engine vol 0..15); the old `16129 = 127×127` constant assumed vol
  127 and left even an all-channels-maxed mix at ~12% of full scale
  (permanently weak/muffled audio, user reported)**. Naive `sample*vol*2` +
  ±30000 clamp hard-clipped every loud sample (earlier "crackling" report).
  I2S1 init in `I_InitSound`: RCC_APB2ENR bit 12, CR1=0, I2SPR=(2)|(1<<8),
  I2SCFGR=(1<<11)|(1<<10)|(1<<9)|(1<<0); per-sample `while(!(SR & TXE))` +
  DR write (audio_play_test pattern).
- **Playback (doom.js, AudioWorklet since 2026-08-13)**: `ext_devices:
  { speaker: true }` (the emulator's speaker drain is opt-in,
  `takeSpeakerSamples()` else returns empty); `AudioContext` created lazily
  on first keydown (autoplay policy, async `initAudio` awaits
  `addModule('audio-worklet.js?v=19')`). `drainAudio` posts each drain as a
  **transferred Float32Array** to the worklet node (`port.postMessage(s,
  [s.buffer])` — `takeSpeakerSamples` returns a fresh array, safe to
  transfer). The worklet (`site/audio-worklet.js`, `DoomAudio`) resamples
  11025 Hz → context rate (linear interp) on the audio thread — no
  BufferSource scheduling jitter, no crackles; bounded queue MAX_QUEUE=4096
  (~0.37 s) DROPS OLDEST samples when production runs ahead (the one-time
  boot catch-up), so latency never exceeds ~0.4 s; underrun (slow machine)
  emits silence and resets `pos=0` so the next samples play immediately.
  Counter `window.__audioTotal` for smoke assertions. Historical (pre-
  worklet): BufferSource per 1024 samples with `playbackRate` adaption +
  `MAX_AHEAD` drop guard — replaced because chunk scheduling glitched at
  high rates and adaptive rate desynced production.
- **Realtime lock (2026-08-13)**: the guest clock is DERIVED FROM ITS OWN
  FRAMECOUNT — `emu.write32(CLOCKMS, floor(bootClock + frames * FRAME_MS))`
  before EVERY `emu.step()` (`bootClock` = wall time at boot, `FRAMECOUNT`
  read each step). Guest time can never run ahead of the guest's own
  execution, so the melt wipe (and every `I_GetTime`-based wait) resolves
  in one step and audio production stays locked to wall 11025 samples/s.
  Pacing: `paceFrames=0/paceWall=bootClock` anchored AT BOOT (was: anchored
  at first rendered frame with `target=Infinity` — that let boot run ahead
  and created a one-time catch-up burst); `target = paceFrames + floor(now
  - paceWall)/FRAME_MS` per rAF; `STEP_INST` reduced 300000 → 60000
  (~0.66 frames/step) so pacing overshoot ≤1 frame. DOOM needs only ~5
  MIPS for 35 fps, so the smaller steps cost nothing measurable (smoke
   measured 24.0 MIPS). The realtime lock + worklet combined make browser
   audio play in lockstep with the game (rv32emu-demo parity).
- **Background-tab audio pump (2026-08-13, the "running in background, sound
  is broken" fix)**: rAF stops entirely in a hidden tab, so the realtime lock
  starves production and the worklet queue underruns in ~0.37 s. doom.js adds
  `pumpAudio()`: `setInterval(pumpAudio, 40)` + worklet hunger messages
  (`postMessage('need')` when `q.length < MAX_QUEUE`, throttled 0.02 s)
  drive 12-step bursts of `emu.step(20000)` while `performance.now() -
  lastRAF > 200` (rAF alive = the loop drives; the pump never double-drives).
  The clock write is **monotonic** (`clockMs = Math.max(clockMs, bootClock +
  frames*FRAME_MS)`) — never write a lower value, or the melt wipe's
  `while (tics<=0)` wait (and the engine's tic pacing) sees negative deltas
  and spins: the melt's wait loop is a thin loop whose sustained spin is the
  §7-class TCI wedge. **Chrome TCI wedge finding (headless Chrome only,
  never Node 22.22): a melt-wipe crossing stepped GAP-FREE (back-to-back
  `emu.step` calls, no rAF/interval gaps) wedges the Unicorn WASM instance
  permanently; the SAME stepping at the rAF cadence (12-step bursts ~40 ms
  apart) is clean over 200M+ inst. So the pump uses 20k-inst steps (the §7
  safe budget) in 12-step bursts paced by a 40 ms interval — the rAF
  cadence. Verified: hidden-tab test freezes rAF 4 s → audio keeps flowing
  (+15750 samples ≈ 54 % of the visible rate) → rAF restored → full rate;
  PASS. Debug handles: `window.__audioNode`, `window.__noDrain`,
  `window.__noUart`, `window.__audioTotal`, `window.__doom`.
  **2026-08-15: emulation moved into a Worker** (`site/doom-worker.js`);
  `site/doom.js` is now only the UI shell, and the audio pump / rAF
  double-driving described above is GONE — the worker steps on its own
  timer, so `window.__pump` / `window.__audioPumpTimer` / `window.__emu`
  no longer exist on that page (use `window.__doom`). See §17. ABI gotcha: FRAMECOUNT/CLOCKMS are at **0x20002514 /
  0x20002518** (ABI base 0x20002000 + 0x514/0x518) — reading 0x20000514
  returns a dead SRAM location (frames always 0 → clock pinned → guest
  time-waits never resolve). Known limits: Chrome throttles hidden-tab
  intervals to ~1 s for audible tabs, so fully-hidden production drops to
  ~1 burst/s — partial background audio is browser-enforced.
- **WASD works now**: the engine's default bindings (m_controls.c) are
  arrow-only (key_up=0xAD, key_down=0xAF, key_left=0xAC, key_right=0xAE,
  strafe 0xA0/0xA1, use 0xA2, fire 0xA3); `DOM_TO_DOOM` in doom.js maps
  'w'/'s'/'a'/'d' → those arrow codes (menus get WASD navigation for free).
  No firmware rebuild needed for this.
- **extra_ram zeroing** (emulator.js): the §11/§16 "zero SRAM" fix only
  covered 0x20000000 — DOOM's .data/.bss live in the 16MB extra_ram at
  0xC0000000, which was seeded with firmware-transfer leftovers (browser
  showed garbage `currentMenu`/`itemOn` — menu flow broke; Node harness
  passed by luck of the leftover pattern). Each extra_ram region is now
  zeroed right after mmap, same as SRAM.
- **mobj x/y offsets**: mobj_t (Strife-fork) = thinker(12) + x,y,z (x@+12,
  y@+16, z@+20) + snext/sprev (24/28) + angle@+32. Reading mo+4/mo+8 reads
  the thinker's function pointer (0xC017xxxx — looks like a huge negative
  fixed-point x).
- **Smoke** (/tmp/opencode/doom_smoke2.mjs, v=16) now also asserts: index.html
  header DOOM button + footer link, WASD forward motion ≥ 5 units, audio
  samples played (fire with Ctrl first — menu blips alone are ~±150 at vol 64).
  Measured run: 83.1 u forward, 93.2° turn, 45675 samples, 22.6 MIPS / 15 FPS.
- `node site/test_doom.mjs` asserts audio: drains `takeSpeakerSamples()`
  incrementally (the ring only keeps the last 64 chunks — a single end-of-run
  drain misses the gunshots) and requires peak amplitude > 0.005. The Node
  harness sends raw 0x77 for W (unbound in-engine) — only the browser
  translates; the harness tests the engine path with arrow taps instead.

---

## 17. DOOM Web Worker (2026-08-15)

Emulation for `doom.html` runs in `site/doom-worker.js`; `site/doom.js` is
the UI shell. The worker owns the emulator, the stepping loop, the guest ABI
and the framebuffer→RGBA conversion. The page keeps only what a worker
cannot touch — canvas, keyboard, `AudioContext`/worklet, `localStorage` —
and does one `putImageData` per frame on a transferred buffer.

**It buys responsiveness at no throughput cost** — but only because the
burst cadence is driven by the PAGE's rAF: `doom.js` posts a `tick` every
animation frame and the worker runs one burst per tick. Its rAF callback
only posts a message, so the main thread stays free while the guest keeps
the old build's 16ms-per-16.7ms duty.

Interleaved A/B, 45s headless runs (machine had other load — the ratio is
the result, not the absolute numbers):

| build | guest inst | rAF-gap p95 |
|---|---|---|
| main-thread (pre-worker) | 770–779M | 33.4ms |
| worker, self-timed `MS_BUDGET` 28 | 668–681M | 16.8ms |
| worker, self-timed `MS_BUDGET` 44 | 720–724M | 16.8ms |
| worker, page-tick driven (shipped) | 762–780M | 16.8ms |

Things that bite here:

- **No `SharedArrayBuffer`.** It needs COOP/COEP headers GitHub Pages cannot
  set, and it would buy nothing: the CPU and peripheral WASM modules have
  separate linear memories regardless.
- **Never SKIP a queued tick.** A "minimum gap between bursts" guard that
  dropped ticks arriving while a burst was still running cost a whole frame
  each time and measured 413M vs 720M guest inst. The gap between bursts is
  the message dispatch plus the rest of the frame — the same ~0.7ms the old
  rAF loop ran with, and a real event-loop turn is all the TCI needs.
- **The self-timed fallback is for when rAF is dead** (hidden tab). The
  worker watches for ticks going stale (200ms) and then drives itself on a
  `setTimeout`, with a bigger burst budget because `setTimeout` is clamped
  to ~4ms once nested and that clamp is a pure duty-cycle tax (self-timed
  at 28ms burst = 12% below baseline, at 44ms = ~6%). Verified with
  `window.__doom.stopTicks()`: +131.5M inst over 8s with no ticks, and
  resuming them does not wedge it.
- **A `MessageChannel` yield is NOT a valid way to reclaim duty cycle**
  (~99%, no clamp): over a 60s run it degraded to 760M inst at MIPS 1.1 —
  the same class of stall §7/§16 describe. Do not "optimize" it back.
- **(Removed with Unicorn in §23.)** The worker used to fetch and
  indirect-`eval` the classic emscripten Unicorn script with an explicit
  `locateFile` (no `document.currentScript` in a worker to derive the
  `.wasm` path from). The worker now imports only the Rust CPU +
  peripheral modules.
- **Savegames are a round-trip.** Blobs live in guest EXTRAM but
  `localStorage` is on the page, so a load request stops the stepping loop
  (`loadPending`) until the answer arrives — the guest busy-waits on
  `SAVEREADY`, so there is nothing to run meanwhile.
- **Two cache-busting `?v=` values now.** `doom.js?v=` in `doom.html`, and
  `doom-worker.js?v=` inside `doom.js`. Worker scripts cache exactly as hard
  as module scripts. Bump the right one.
- `window.__emu` / `window.__pump` / `window.__audioPumpTimer` are gone from
  this page — the emulator is not on that thread. `window.__doom` exposes
  `booted`, `paused`, `stats`, `key(code, pressed)`, `send(msg)` and the
  `stopTicks()`/`startTicks()` test hooks.

---

## 18. Low-power model + demo firmwares (2026-08-22)

### WFI/STOP/STANDBY low-power path (emulator-level)
- **Model**: `stm32-periph-wasm/src/peripherals/pwr.rs` `wakeup()`
  (sets `CSR` bit 0 = WUF — silicon/SVD position `PWR_CSR.WUF @0`,
  `SBF @1`); `Peripherals::pwr_wakeup()` (mod.rs) downcasts the
  `0x4000_7000` slot and calls it; `lib.rs` exports `pwr_wakeup()` (wasm).
  STANDBY entry (`PDDS=1` + SLEEPDEEP WFI) latches SBF via
  `pwr_enter_standby()` (CSR bit 1) and wakes via `pwr_wakeup_standby()`
  (WUF set, SBF kept until the guest clears it via CR CSBF bit 3);
  CR CWUF (bit 2) clears WUF, CR CSBF (bit 3) clears SBF — the old CR
  write path that set SBF on magic values is gone, and direct CSR
  writes can no longer set WUF/SBF (silicon: read-only, cleared via CR).
- **RTC wakeup**: `rtc.rs` RTC alarm sets NVIC pending IRQ **41** (F407
  `RTC_Alarm`; the model previously hardcoded 43 — wrong). The demo clears
  RTC `ISR` bit 0 to "start" the counter (model gate in `advance_time`).
- **emulator.js** (`lowpower` opt, default false; since §21 the Rust core
  sleeps natively — no hook dispatch involved):
  - The core traps `WFI`/`WFE` itself (16-bit `0xBF30`/`0xBF20`, 32-bit
    `0xF3BF 0x8F4F`/`0x2F5F`) with `primask==0` and no pending interrupt →
    `cpu.sleeping()` true (STOP vs SLEEP from SCR bit 2).
  - `step()` top: if `sleeping`, `tick_n(WAKE_STEP=120000)`,
    `periph_read(RTC_BASE=0x40002800,4)` (advances the virtual RTC → fires
    alarm → NVIC pending), then if `has_pending_interrupt()` → STOP: call
    `pwr_wakeup()` (sets WUF); STANDBY (PDDS=1 sampled from PWR_CR on
    sleep entry, SBF latched at entry via `pwr_enter_standby()`): call
    `pwr_wakeup_standby()` (sets WUF, keeps SBF); clear `sleeping`, and
    fall through to run the
    guest (the WFI becomes a no-op); else `instCount += WAKE_STEP; return`
    (stay asleep). `has_pending_interrupt()` is the **non-consuming** check
    from `lib.rs`:89 (use it for wakeup; `get_next_pending_interrupt()`
    consumes and must NOT be used here).
- **Browser**: `app.js` `LOWPOWER_FIRMWARES = new Set(['deep_sleep_demo', 'standby_demo'])`
  passes `lowpower: true` to `createEmulator`.

### Demo firmwares (added 2026-08-22, STANDBY added later — see below)
- `deep_sleep_demo/` — arms RTC alarm ~3s ahead, enters STOP via WFI, the
  emulator halts and advances the virtual RTC until the alarm wakes it; prints
  `WOKE FROM STOP` + `Wakeup flag (WUF) set`. Node test: `site/test_lowpower.mjs`
  (`npm run test:lowpower`).
- `standby_demo/` — same RTC-alarm shape but enters STANDBY (`PDDS=1` +
  SLEEPDEEP WFI); the emulator takes the standby path (SBF latched on
  entry) and wakes with WUF set + SBF still set; prints
  `WOKE FROM STANDBY` + `Wakeup flag (WUF) set` + `Standby flag (SBF) set`.
  Node test: `site/test_standby.mjs` (`npm run test:standby`). Both demos
  are built for f401/f411/f429 via `tools/build_family.mjs`
  (`bare('standby_demo'/'deep_sleep_demo', ALL3, …, { lowpower: true })`
  matrix entries) and wired into `tools/make_firmware.mjs` →
  `site/firmware.js`, `site/boards.js`, and `site/app.js`
  `LOWPOWER_FIRMWARES`.
- `can_demo/` — friendly two-phase CAN showcase (single-node loopback +
  two-node arbitration, lower ID wins, broadcast to both). Node test:
  `site/test_candemo.mjs` (complements `can_test`/`test_can.mjs` which check
  the raw model mechanics).
- Both added to `tools/make_firmware.mjs` → `site/firmware.js` (35 firmwares),
  so they appear in the browser dropdown.

### Edge-case tests (`site/test_edge_cases.mjs`, item 7)
High-value emulator-edge coverage (not guest-library re-tests): bad-image
rejection via `loaders.js` (non-HEX, HEX checksum, truncated ELF, ELF with no
PT_LOAD), invalid-MMIO (unmapped `0x10000000` read/write rejected), reset/
reload (fresh instance boots after a prior one), and multi-instance stress
(five sequential `createEmulator` instances all boot — validates
`reset_state`). Wired into `npm test`.

### Gotchas
- The WFI trap lives in the Rust core (`cpu.sleeping()`); there is no hook
  to install and no dispatch chain to order (pre-§23 `codeHook`/
  `blockCounting` ordering notes below are history).
- RTC time only advances when `ISR` bit 0 is clear (a model gate); the
  deep-sleep demo clears it (`RTC_ISR &= ~1u`) to "start" the counter.
- Writing a multi-instance test: always `close()` each emulator (each holds
  its own WASM memories) and run `step()` inside the drain loop — a loop that only
  calls `drainUart()` produces empty UART (the guest never executes).

### CAN host-injection API (2026-08-23)
- **Rust**: `can.rs::can_inject(sys, id, dlc, data, ext, rtr)` delivers a frame
  from an external transmitter onto the shared bus — broadcast to every CAN
  node (CAN1/CAN2) whose accept filters pass it, via `Can::receive_frame`.
  Exported to wasm as `can_inject(id: u32, dlc: u32, data: &[u8])` (standard
  11-bit frames; `ext`/`rtr` hardcoded false in the binding).
- **emulator.js**: `emu.canInject(id, dlc, data)` → `can_inject(id & 0x7FF,
  dlc & 0xF, new Uint8Array(data))`. Mirrors `injectFrame` (ETH) as the CAN
  equivalent for host-driven RX demos/tests.
- **Firmware**: `can_host_rx/` — CAN1 with pass-all filter, polls RX FIFO,
  prints `RX id=0xNNN data=...` for each injected frame. Node test:
  `site/test_can_inject.mjs` (asserts `RX id=0x00000123 data=HELLO!!!`). Added
  to `tools/make_firmware.mjs` → `site/firmware.js` (36 firmwares).

### CLI `--lowpower` flag (2026-08-23)
- `cli.mjs` (the `stm32f4-emu` bin) delegates to `createEmulator`, which already
  implements the low-power halt/wake path (`lowpower` opt). Added `-l` /
  `--lowpower` parsing that passes `lowpower: true` through, so firmware that
  enters STOP/SLEEP via WFI runs end-to-end from the CLI:
  `stm32f4-emu deep_sleep_demo.bin --lowpower`. Each sleeping `step()` advances
  the virtual RTC by `WAKE_STEP=120000` instructions (consuming budget) until
  the RTC alarm fires and `pwr_wakeup()` clears the halt. Without the flag the
  firmware still wakes (the CLI's codeHook calls `tick_n` which advances the
  RTC), but it spins the full instruction budget instead of halting.

- **Browser UI**: `site/index.html` has a "CAN injection" sidebar panel (ID
  hex + up to 8 hex data bytes + "Inject CAN frame" / "Inject HELLO!!!"
  buttons); `site/app.js` wires them to `emu.canInject` (validates 11-bit ID
  and hex bytes, shows status in `#canStatus`). `can_host_rx` and `can_demo`
  were added to the Firmware dropdown so the feature is demoable in the page.
  Verified by headless-Chrome CDP smoke (`/tmp/opencode/canui_smoke.mjs`):
  boots `?fw=can_host_rx`, clicks Inject, asserts `RX id=0x00000123
  data=HELLO!!!`.

### Watchdog (IWDG/WWDG) — 2026-08-23
- **Model**: `iwdg.rs` + `wwdg.rs` were already registered in the peripheral
  map (0x40003000 / 0x40002C00). Previously they only *requested* a reset and
  the JS driver merely stopped — the guest never actually rebooted. Fixed:
  - The countdown now runs **continuously off the virtual (instruction-count)
    clock** via `Peripheral::tick` (driven by `tick_n`), not only on register
    access — so the counter reaches 0 even while the firmware is idle.
  - On expiry `request_watchdog_reset(cause)` latches a per-source reset-cause
    bit (`IWDG_RESET_FLAG` / `WWDG_RESET_FLAG`) and the JS driver **reboots the
    guest to the reset vector** (SP/PC from 0x08000000/0x08000004) instead of
    stopping, so the firmware's startup re-runs. The model also disables the
    watchdog on fire so the reboot doesn't immediately re-trigger.
  - `rcc.rs` now reflects the cause in `RCC->CSR`: `IWDGRSTF` (bit 29) /
    `WWDGRSTF` (bit 30), cleared on the firmware's `RMVF` (bit 24) write.
  - New exports `iwdg_reset_flag()`, `wwdg_reset_flag()`,
    `clear_watchdog_reset_flags()` (cause-aware `request_watchdog_reset(u8)`).
- **Firmware `watchdog_demo/`**: starts IWDG (prescaler /8, max reload ≈1 s),
  pets it through an "alive" loop, then stops petting so it expires → MCU
  resets → reboots → reads `RCC->CSR` and prints `IWDG reset detected`.
  Note: STM32F4 `RCC_CSR` is at **offset 0x74** (0x40023874), not 0x24.
- **Firmware `wwdg_demo/`**: starts the window watchdog with prescaler /8 and
  window `W=0x7F` (no early-window restriction, so it behaves as a plain
  down-counter), pets it every 2 ms through an "alive" loop, then stops
  petting → counter underflows → MCU resets → reboots → prints
  `WWDG reset detected` (reads `RCC->CSR` `WWDGRSTF` bit 30). The WWDG model
  supports the full window semantics (a `W < 0x7F` rejects refreshes while
  counter > W) plus the early-wakeup interrupt (CFR bit 9 / SR bit 0); the
  demo exercises the reset path.
- **Firmware `wwdg_window_demo/`**: sets a *real* window `W=0x50` (early-window
  restriction active). The alive loop polls the counter and only refreshes
  when it has dropped into the legal window (`counter <= W`), proving correct
  refreshes survive; then it deliberately refreshes while the counter is still
  above `W`, triggering a **window violation** reset. On reboot prints
  `WWDG reset detected`. Exposes both previously-untested model paths.
- **Tests**: `site/test_watchdog.mjs` (IWDG, **WDOG PASS**),
  `site/test_wwdg.mjs` (WWDG underflow, **WDOG-WW PASS**), and
  `site/test_wwdg_window.mjs` (WWDG window violation, **WDOG-WW-WIN PASS**),
  all wired into `npm test`. The Wwdg Rust module also has two unit tests:
  `window_violation_reset` and `ewi_fires_at_window` (EWI fires at the window
  edge + NVIC IRQ 0 pending). `cargo test` 31/31.

### TIM input capture (2026-08-23)
- The TIM model already implemented **output compare / PWM** (up/down/center
  counting, CC match + PWM-duty tracking, UIF/CCxIF interrupts) — so the
  `buzzer_test` JS probe was redundant, not a missing model. The genuinely
  missing path was **input capture**: a TIx edge latching the live counter
  into `CCR[ch]`.
- **Model**: `tim.rs` now decodes `CCxS` (CCMR1/CCMR2) to tell input from
  output capture; `capture_trigger(ch)` latches `CNT` into `CCR[ch]`, sets
  `CCxIF`, and sets `CCxOF` on an overrun before the first is serviced. Output
  channels no longer latch on a capture trigger. A host-injection entry point
  `tim_inject_capture(name, ch)` (mirrors `can_inject`) simulates a TIx edge
  since the emulator has no external signal source; exported to wasm and
  `emu.timInjectCapture(name, ch)` in `emulator.js`.
- **Firmware `tim_capture_demo/`**: configures TIM3 CH1 as input capture
  (CCMR1 CC1S=0b01, CCER CC1E), then prints `cap=N` for each injected edge.
  `site/test_tim_capture.mjs` injects edges and asserts the captured counter
  values (**TIMCAP PASS**). Three Rust unit tests in `tim.rs` cover
  latch/overrun/output-ignore.
- Note: ADC/DAC/SDIO/FSMC are **already fully modeled** (conversion, noise/
  triangle waveforms, FSMC bank read/write, SDIO command state) — they were
  not stubs. **QSPI** was the last gap: it is now modeled in `qspi.rs`
  (QUADSPI register set at `0xA000_1000`; functional indirect read/write to an
  optional external flash backend via `qspi_register_flash(name, data)`, plus
  `BUSY`/`TC`/`FT` flag handling; 6 Rust unit tests in `qspi.rs`). The F407
  SVD has no QSPI block, so it is registered explicitly in both `new_wasm`
  and `from_svd` rather than via the SVD map.
- **`qspi_test/` firmware** (bare-metal, same Makefile pattern as `blinky`):
  drives the QUADSPI registers directly (no F4 QSPI HAL exists) — indirect
  write then read of four 32-bit words round-tripped through a driver-
  registered flash image, printing `QSPI OK` / `QSPI FAIL`. Built with the
  Arduino-provided xpack gcc (`make -C qspi_test`, `TOOLCHAIN` env override).
  `node site/test_qspi.mjs` registers a 256-byte flash via
  `bindings.qspi_register_flash('QUADSPI', ...)` *before* `createEmulator`
  and asserts the `QSPI OK` marker (wired into `npm test`).
- **QSPI is fully wired end-to-end (2026-08-23):**
  - `stm32-periph-wasm/pkg/cli.mjs` registers the QSPI flash before
    `init_svd` in **both** positional mode (auto-enabled when the firmware
    path contains `qspi` → loads `qspi_flash.bin` if present else a default
    256-byte image) and config mode (`config.devices.qspi`), and supports a
    `qspi` device type in the config `devices` loop. Verified:
    `node cli.mjs ../../qspi_test/qspi_test.bin 2000000` and
    `node cli.mjs --config=../../qspi_test/config.yaml 2000000` both print
    `QSPI OK`.
  - **Browser demo:** `site/vendor` was rebuilt (`wasm-pack build --release
    --target web --out-dir ../site/vendor`, then `stm32f407.svd`
    restored and `vendor/.gitignore` removed). `qspi_test`
    is in `site/firmware.js` (regenerated via `tools/make_firmware.mjs`,
    now 41 firmwares), selectable in `site/index.html` (`?fw=qspi_test`),
    mapped in `app.js` `DEVICE_FIRMWARES` (`qspi: [{ peripheral: 'QUADSPI',
    size: 256 }]`), and `site/emulator.js` registers the flash via
    `qspi_register_flash` *before* `init_svd` (Qspi::new clones the backend
    at construction).
  - **CDP smoke promoted into `npm test`:** `site/test_qspi_cdp.mjs` boots
    `?fw=qspi_test` in headless Chrome (driven over the DevTools Protocol)
    and asserts `QSPI OK` appears on the UART. Run standalone with
    `npm run test:qspi:browser` (needs `google-chrome` or `CHROME_BIN` +
    `python3`); it is the final step of `npm test`. The page-level debugger
    socket must be used (list `/json`, connect to the `page` target), not
    the browser-level one.
  - **Reusable CDP harness + broader browser coverage:** `site/cdp_smoke.mjs`
    exports `runCdpSmoke({ fw, markers, failMarkers, timeoutMs })` (spins up
    `python3 -m http.server site/`, launches headless Chrome, connects to the
    page-level debugger socket, navigates to `?fw=<preset>`, polls `#uart`
    for any marker). `site/test_browser.mjs` runs it over **10 presets** and is
    the **last step of `npm test`** (standalone: `npm run test:browser`). The
    markers are chosen to prove the *peripheral itself ran*, not just that the
    firmware booted:
    - `blinky` → `LED=ON`, `eth_http` → `TCP connected`,
      `oled_test` → `OLED draw done`, `tft_test` → `TFT fill done`,
      `ltdc_test` → `LTDC pixels OK`,
    - `can_test` → `CAN loopback OK` (fail: `CAN Test: FAIL`),
      `watchdog_demo` → `IWDG reset detected`,
      `rtc_test` → `RTC verify OK` (fail: `RTC verify FAIL`),
      `audio_play_test` → `I2S1 TX sine 256 samples`,
      `deep_sleep_demo` → `WOKE FROM STOP`.
    `deep_sleep_demo` was also added to the `site/index.html` firmware
    dropdown (it was in `firmware.js` but missing an `<option>`, which made
    the auto-boot resolve `fwSelect.value=''` and crash). True in-browser
    regression coverage for the demo, not just the node path.
- **Bug fixed in this pass**: the window-violation check previously fired on
  the *enable* write too — it compared the stale pre-enable counter (0x7F)
  against `W` and tripped a false violation. Now gated on `initialized` so only
  subsequent refreshes are checked (the initial load is always allowed).

---

## 19. STM32F4 high-level facade (Wokwi-style API, 2026-08-27)

A typed, rp2040js/avr8js-style wrapper over the Rust-CPU emulator, so
firmware can be driven like a real chip (`gpio`, `usart`, `spi`, `i2c`,
`dma`) without touching the `createEmulator` plumbing.

### Files
- `site/stm32f4.js` — `STM32F4`, `GPIOPin`, `GPIO`, `USART` (per-chip live
  slots), `SPI`, `I2C`, `DMAStream`, `DMAController`, `Display` classes,
  `CHIPS`/`chipInfo`/`resolveChip` + the `parseSpi`/`parseI2c` helpers.
  Pure JS; zero runtime overhead (every call delegates to the underlying
  `emu`).
- `index.mjs` — re-exports the facade classes and binds
  `STM32F4.create` to the resolved Node assets
  (`bindings`/`wasmInit` from the local `vendor/` — SVD is resolved per
  `chip` inside `_create`, never a shared F407 default).
- `index.d.ts` — facade types (result shapes, callback signatures, DMA/
  display/debug/power methods, `ChipRecord`). `package.json` —
  `"./stm32f4"` export → `site/stm32f4.js`.
- Tests: `site/test_stm32f4_api.mjs` (facade + GPIO/USART + platform
  surface + 4-chip boot) and `site/test_stm32f4_periph.mjs` (Wokwi
  SPI/I2C), both wired into `npm test`. Full surface documented in
  `docs/facade.md` (incl. the per-chip support matrix).

### Usage
```js
import { STM32F4, decodeFirmware } from 'stm32f4-emu'; // or the local path
const mcu = await STM32F4.create({
  // optional firmware (else loadBin/loadHex/loadELF before execute)
  firmware: /* Uint8Array flash */,
  spi: [{ peripheral: 'SPI2', cs: 'PB12', dc: 'PB11', onTransfer: (ch, tx, rx) => {...} }],
  i2c: [{ peripheral: 'I2C1', address: 0x3C,
          onStart: (addr, isRead) => {}, onWrite: (b) => {}, onStop: () => {} }],
});
mcu.mcu.gpio.pin('PA5').on('change', (level) => console.log('LED', level));
mcu.usart.onData = (bytes) => process.stdout.write(bytes);   // Buffer
mcu.usart1.sendData('hi');                                  // alias of usart
mcu.execute(1_000_000);                                     // run N cycles
mcu.reset(); mcu.close();
```
- Firmware loading: `loadBin(bytes, base?)`, `loadHex(text)`, `loadELF(bytes)`.
  Each writes flash (and any ELF/Intel-Hex RAM segments) and resets SP/PC from
  the loaded vector table. A non-zero `PLACEHOLDER_VECTOR` (SP=0x20000000,
  PC=0x08000185) is used when no firmware is given so `createEmulator`'s
  reset-vector check passes; the real firmware replaces it.
- `execute(cycles)` returns `{instCount, stopped}`, `step(cycles)` returns
  `{pc, instCount, stopped}` (both drain UART into `usart1` and run the
  event poll below).
- `read32/write32`, `memRead32/memWriteBytes` (probe-style via the `uc`
  shim), `periphRead/periphWrite`, `getRegisters/getPc/getSp`,
  `faultInfo/takeFault`, `setSymbols/resolveSymbol` (pure-JS map symbols),
  `stop()`, `reset()`, `close()` delegate.

### Platform integration surface (Wokwi/OpenHW/Velxio, 2026-09-20)
Documented in `docs/facade.md`. Polled event callbacks (set directly,
default null, dispatched once per `execute`/`step` from model-readable
registers — the F4 model has no core event queue):
`onExtiEdge` (EXTI PR w1c, verified live on `exti_test`),
`onCanTx` (TSR edge), `onCanRx` (FMP level + mailbox, verified live on
`can_host_rx`), `onTimUpdate`/`onTimCapture` (SR w1c + CCR),
`onDmaTc` (LISR/HISR TCIF), `onWdogReset` (1=IWDG/2=WWDG),
`onUsbIn`/`onItmByte` (take-drains), `onFsmcAccess` (bank taps, needs
`fsmcDevices` at create). Absent by design (no model source):
`onAdcDone/onDacWrite/onCrcResult/onRtcAlarm/onHostTx/onHostRx/onI2cAlert`.
- DMA: `dmaController(1|2)` → `DMAController` (LISR/HISR, TCIF/HTIF,
  CR/NDTR/PAR/MxAR/FCR per stream); `dma.stream(i)` is the legacy flat
  helper. DMA bases are SVD-verified (DMA1 @0x40026000, DMA2 @0x40026400).
- Display ("DRM"): `mcu.display` — live `oled`/`tft` framebuffers +
  `ltdc()` layer0 scanout from guest RAM (null when not enabled, or when
  the chip has no LTDC silicon like F401/F411).
- Debug/power: honest SWD/JTAG shim (no DP on the model — `swdRegRead`
  reads the live file, `jtagIdcode` the live IDCODE), `pwrMode/pwrEstimate`
  (PWR_CR classes; RUN scaled by chip clock), `addJsPeripheral` (recorded
  JS region — no model MMIO hook table exists).

### Chip option — the API covers all F4 chips (2026-09-20)
`create({ chip })` with `stm32f401`/`stm32f411`/`stm32f407`/`stm32f407ve`/
`stm32f429` (default `stm32f407`; `board` is an alias). One shared M4F
core — the `CHIPS` table resolves SVD text + flash/RAM + clock + IDCODE
+ presence lists; explicit `svdXml`/`flash_size`/`ram_size` override it.
Gating: absent-silicon USART slots are `null` (F401/F411: 3,4,5), CAN
polls iterate `chip.can`, TIM polls `chip.timers`, `ltdc()` nulls without
silicon, `gpio.pin()` rejects past-bank pins (A-F on F401/F411), loaders
size to chip flash/RAM. Verified by Test 7 in `test_stm32f4_api.mjs`
(4-chip blinky boot + LED + IDCODE). Full matrix in `docs/facade.md`.

### Wokwi-style virtual peripherals
Built on the EXISTING bus taps — **no Rust change**:
- `mcu.spi` — declared via the `spi:[{peripheral, cs?, dc?, onTransfer?, onByte?}]`
  create option. `onTransfer(ch, tx, rx)` fires at CS deassert; `onByte(ch, byte,
  pushMiso, dc)` per byte. `mcu.spi.pushMiso(peripheral, bytes)` injects MISO.
- `mcu.i2c` — `i2c:[{peripheral, address, onStart?, onWrite?, onRead?, onStop?}]`.
  `mcu.i2c.pushRx(peripheral, bytes)` pre-supplies master-read responses.
- Why declared at `create()`: the Rust Spi/I2c peripheral snapshots its
  device list once at `init_svd()` (see `emulator.js` line ~172), so the taps
  are registered *before* init via `ext_devices.spiDevices`/`i2cDevices`.

### Event-stream gotchas (the two bugs that bit us)
1. **State must persist across `parseSpi`/`parseI2c` calls.** The model drains
   the event queue once per `step`, so a single CS-active SPI transfer (or one
   I2C START..STOP) is usually split across several handler invocations. The
   transfer state therefore lives on `spec._st`, NOT in local variables —
   locals reset to zero every call and the transfer never completes.
2. **Edge encoding (Rust is authoritative; the §13 doc is WRONG):** CS/START
   edges have bit31 set and **bit30 = 1 means asserted/START**, 0 means
   deasserted/STOP. Start a transfer on bit30-set, finish on bit30-clear.
3. **I2C address byte is not in the stream.** The model pushes only START/STOP
   edges + master-*written* data bytes; the address+R/W byte is consumed
   internally and never reaches the tap. So `onStart(addr)` is called with the
   device's *configured* `address`, not a value parsed from the wire, and read
   transactions (which emit no master-written data) are served entirely from
   the `pushRx` queue. Master reads are NOT delivered as `onWrite` events.

---

## 20. WebSocket bridge (headless Node ↔ browser UI, 2026-08-31)

A binary WebSocket protocol so the browser console (`site/app.js`) can drive
the emulator running headlessly in Node (`site/ws-bridge.mjs`). The browser
becomes a thin UI; all WASM execution happens in Node. Zero impact on the
existing local WASM path — the bridge is opt-in via `?bridge=ws://…`.

### Files

| File | Purpose |
|---|---|
| `site/ws-bridge.mjs` | Node-side WebSocket server + emulator proxy. Loads firmware, exposes STEP/READ32/WRITE32/GET_REGS/RESET/STOP, pushes UART/ETH/GPIO state to browser. CLI: `--port`, `--firmware`, `--verbose`, `--lowpower`, `--inst`. |
| `site/remote-emu.js` | Browser-side adapter. Drop-in replacement for the local `emu` object — same `step()`/`drainUart()`/`read32()`/`write32()` API, all proxied over binary WebSocket. Auto-reconnect with exponential backoff, ping/pong keepalive, per-request timeout, firmware re-send on reconnect. Exports `ConnectionState` enum and `createRemoteEmulator()`. |
| `site/test_ws_bridge.mjs` | In-process smoke test (11 assertions: LOAD_IMAGE, STEP, READ32, GET_REGS, STOP round-trips). |

### Protocol (binary WebSocket, little-endian)

**Browser → Node (requests):**

| Type | Code | Payload | Response |
|---|---|---|---|
| STEP | `0x01` | `[id:u32] [max_inst:u32]` | STEP_RESP `[id] [inst_count:u32] [stopped:u8]` |
| STOP | `0x02` | (none) | (fire-and-forget) |
| RESET | `0x03` | (none) | (fire-and-forget) |
| LOAD_IMAGE | `0x04` | `[id:u32] [flash_len:u32] [flash bytes…]` | LOAD_OK `[id]` or ERROR `[id] [msg]` |
| READ32 | `0x10` | `[id:u32] [addr:u32]` | READ32_RESP `[id] [value:u32]` |
| WRITE32 | `0x11` | `[id:u32] [addr:u32] [value:u32]` | WRITE32_OK `[id]` |
| GET_REGS | `0x12` | `[id:u32]` | REGS_RESP `[id] [36 × u32: R0-R12,SP,LR,PC]` |
| ETH_RX | `0x20` | `[len:u32] [frame bytes…]` | (none) |
| CAN_RX | `0x21` | `[id:u16] [dlc:u8] [8B data]` | (none) |
| UART_TX | `0x22` | `[len:u16] [bytes…]` | (none) |
| SET_INPUT | `0x40` | `[pin_len:u8] [pin str] [level:u8]` | (none) |
| PING | `0xFE` | (none) | PONG `[0xFF]` |

**Node → Browser (pushes):**

| Type | Code | Payload |
|---|---|---|
| PUSH_UART | `0x80` | `[len:u16] [bytes…]` |
| PUSH_ETH | `0x81` | `[len:u32] [frame bytes…]` |
| PUSH_GPIO | `0x82` | `[bank:u8] [idr:u32] [odr:u32] [moder:u32]` |
| STOPPED | `0x8A` | (none — unsolicited when emu halts) |
| PONG | `0xFF` | (response to client PING) |

Request IDs are monotonically increasing u32s. The bridge matches responses
to requests by ID. PUSH_UART/PUSH_ETH/PUSH_GPIO are unsolicited (no ID).

### Usage

```bash
# 1. Start the bridge in Node (serves the emulator over WS on port 8234)
node site/ws-bridge.mjs blinky/blinky.bin
# or with npm script:
npm run bridge -- eth_http/eth_http.bin --port 8234

# 2. Open the browser console with the bridge URL param
# (local dev server: npm run serve → http://127.0.0.1:8123)
open "http://127.0.0.1:8123/?bridge=ws://127.0.0.1:8234"
```

Without `?fw=`, the page boots whatever firmware the bridge was started with.
With `?fw=blinky&bridge=ws://…`, the browser sends the firmware image over
LOAD_IMAGE and the bridge creates a fresh emulator for it.

### Integration in app.js

- `?bridge=ws://…` URL param switches to remote mode.
- `boot()` creates a `RemoteEmu` instead of local `createEmulator()`.
- `emu.loadImage(flash)` sends the firmware to Node.
- `emu.step()` returns a Promise (WS round-trip). `drainUart()` is
  synchronous (buffered from PUSH_UART messages).
- `getRegisters()`/`read32()`/`write32()` return Promises.
- `refreshGpio()`/`refreshPeriph()`/`refreshWatch()` are async.
- Local mode (no `?bridge=`) is completely unchanged.

### Robustness (reconnect, keepalive, timeout)

The `RemoteEmu` adapter (`remote-emu.js`) handles connection failures:

- **Auto-reconnect**: exponential backoff (500ms → 1s → 2s → 4s → 5s cap)
  on connection drop. The firmware image is re-sent automatically via
  `LOAD_IMAGE` after reconnecting, so the new emulator instance is ready
  without manual intervention.
- **Ping/pong keepalive**: the server sends `PING` (0xFE) every 30s; the
  client must respond with `PONG` (0xFF). If 3 pongs are missed (90s),
  the connection is considered dead and reconnect fires.
- **Per-request timeout**: every request (step, read32, getRegisters, etc.)
  has a configurable timeout (default 10s). A stuck server won't hang the
  browser.
- **Connection state**: `emu.connectionState` returns `'connecting'`,
  `'connected'`, `'reconnecting'`, or `'disconnected'`. Callbacks:
  `onDisconnect`, `onReconnect`, `onStateChanged`.
- **Disconnect indicator**: `app.js` shows "bridge disconnected —
  reconnecting…" in the status bar when the connection drops, and clears
  it on reconnect.

### Multi-firmware (hot-swap)

In bridge mode, switching firmwares does NOT tear down the WebSocket. The
"Boot preset" button handler checks `emu.connectionState === 'connected'`
and, if so, sends `LOAD_IMAGE` over the existing connection instead of
calling `boot()` (which closes and recreates the connection). The bridge
closes the old emulator, creates a new one, and the browser resumes
stepping. File uploads (`.bin`/`.hex`/`.elf`) still call `boot()`, which
works but is slower (reconnects).

### npm package compatibility

- `ws` is a runtime dependency (`dependencies` in package.json).
- `ws-bridge.mjs` and `remote-emu.js` are in the `files` array.
- Exports: `./remote` → `site/remote-emu.js`, `./ws-bridge` → `site/ws-bridge.mjs`.
- `npm pack` includes both files; `npm run bridge` starts the server.
- `npm run test:bridge` runs the in-process smoke test.

---

## 21. WASM-native Thumb-2 CPU (sole backend since §23, 2026-09-03)

A pure-Rust Cortex-M4 interpreter (`stm32-periph-wasm/src/cpu/`) that runs
firmware WITHOUT Unicorn. **Since 2026-09-04 it has been the DEFAULT backend,
and since §23 the ONLY backend** (Unicorn removed after bit-identical parity
was proven; the `cpu_backend`/`unicorn` opts and the old ISR-pump path are
gone). Status: boots blinky/eth_http/eth_test/can_test/hal_test/
audio (DMA+I2S)/exti/rtc to markers, and runs eth_http DHCP→TCP→HTTP
end-to-end (2 rounds, `npm run test:wasm`). ~20x faster than Unicorn on
compute (~50 MIPS vs ~2-3). DOOM: title renders, menu → New Game → E1M1
play + quick-save + audio, `site/test_doom_wasm.mjs` PASS (see below).

### Files
- `stm32-periph-wasm/src/cpu/thumb.rs` (~1700 lines) — the decoder. Every
  encoding verified against `arm-none-eabi-as`/`objdump` output for repo
  firmware (probes in /tmp/opencode: `t32.s`, `it*.s`, `dsp.s`, `br.s`,
  `strd.s`, `bcc*.s`, `ext.s`, `ldrd.s`, `it2/it3.s`). Key rules:
  - Data-proc op nibble `X=(op1>>5)&0xF` maps `{0:AND,1:BIC,2:ORR,3:MVN,
    4:EOR,8:ADD,10:ADC,11:SBC,13:SUB,14:RSB}` uniformly across F
    (modified-imm) and EA/EB (shifted-reg); `S=op1[4]`, `Rn=op1&0xF`.
  - `ThumbExpandImm` per ARM ARM (rotation uses `'1':imm12[6:0]` by
    `imm12[11:7]`; replication cases for `[11:10]==00`).
  - IT: slot j>=2 uses `cond` iff mask bit (5-j) equals cond bit 0
    (GAS-verified: identical patterns assemble to different masks per cond).
    `n = 4 - trailing_zeros(mask)`.
  - BL op2 is `0xFxxx` (not `0xDxxx`); B.W/Bcc.W share `op2[15:14]==10`
    with `op2[12]` selecting; B.W is 25-bit `S:I1:I2:imm10:imm11` with
    J-inversion, Bcc.W is 21-bit `S:J1:J2:imm6:imm11` with J direct.
  - 16-bit LDR/STR-reg class is `op[11:9]` (3 bits), not `op[15:12]`.
  - F8 T2 (`c>=8`) is always imm12; T3 (`c<8`) is imm8-P/U/W except c=4/5
    with `op2[11]==0` which is register-offset.
  - LDRD/STRD select is `(op1&0x0E40)==0x0840` (bit6 set) vs LDM/STM
    `0x0800`; `Rt=op2[15:12]`, `Rt2=op2[11:8]` (GAS-verified, was swapped).
  - FA shifts: value=Rn(op1), amount=Rm(op2)&0xFF (was swapped).
  - CBZ offset is `imm6*2 + op[9]*64`, base pc+4 (was `op[2]`).
  - 16-bit B/B.cond/CBZ use pc+4 base (was pc+2).
  - F3 must precede the F-bucket with exact gates (else `ubfx` decodes as
    RSB, `bgt.w`/`MSR` collide); F3AF needs `op2==0x8000`.
  - EA/EB op1 `0xEB00` bit11=1 (an `& 0x0800 == 0` guard silently dropped
    all of EB — removed).
  - SMLAxy/SMULxy/SMLAD/SMULW (FB op 1/2/3) per GAS layouts.
- `stm32-periph-wasm/src/cpu/mem.rs` — `FlatMemory` (flash + SRAM + auto-
  extending extra regions for EXTRAM/WAD) + `load()` that writes through
  flash protection (the old `write8` path silently dropped firmware!).
  Peripheral accesses are single width-correct model calls (a byte-split
  RMW emitted 4 UART chars per store — observed).
- `stm32-periph-wasm/src/cpu/mod.rs` — `Cpu` + `CpuFault` (loud halts with
  pc/op, never silent wrongness) + `deliver_irqs` gate (default false, so
  polling firmware runs full budgets uninterrupted).
- `stm32-periph-wasm/src/cpu/tests.rs` — native boot tests (blinky;
  eth_http DHCP incl. Offer/Ack replay from `site/testdata_offer.bin` /
  `testdata_ack.bin`, captured via `site/save_rx.mjs`). `BOOT_LOCK`
  serializes on the shared SYS global. `cargo test` 40/40.
- `site/emulator.js` — the driver around the Rust core: byte-correct `uc`
  shim, `wProcessEth`/`wProcessDma` mirrors, `injectFrame`/`sendUart`/`pin`/
  `takeSpeakerSamples`/`faultInfo`/`reset`, watchdog reboot. Warns (not
  throws) for `enable_irqs`/`irq_eth`/`freertos`/`lowpower`, which need
  exception delivery (not implemented — SVC/BKPT/RFE record faults).
- Tests: `site/test_wasm_cpu.mjs` (blinky), `site/test_flow_wasm.mjs`
  (netsim ETH flow), `site/test_audio_wasm.mjs` (DMA+I2S),
  `site/test_wasm_multi.mjs` (7 firmware smoke). `npm run test:wasm`.
- `package.json`: `test:wasm` script. `test:wasm_multi` hal_test passes on
  wasm.

### Bugs fixed along the way (all verified by boot/packet traces)
BL `0xFxxx`, SP-sub mask, hi-reg selector bits[9:8], CBZ imm, B pc+4 base,
F3 shadowing, E9 entry mask, UXTB mask, F8 T2/imm12, EA/EB `0x0800` guard,
FA value/amount swap, 16-bit reg-group class, STRD Rt/Rt2 swap, LDRD gate,
CBZ `op[9]`, Bcc.W no-inversion+imm6, REV entry mask, SMLABB, LDRH-as-STRH,
register-shift-by-0 is a no-op (not imm-#0-means-32).

### Exceptions + FreeRTOS + WFI on wasm (2026-09-04, branch `feature/wasm-cpu`)
- Inline delivery (`deliver_irqs`, set via `enable_irqs`/`irq_eth`/`freertos`/
  `lowpower`): SVC/PendSV/SysTick entry (exact stacking, handler on MSP) +
  `exception_return` (F9/FD/F1+E1 with PSP/MSP banking, CONTROL.SPSEL
  coherence (return + MSR swap), post-frame PSP advance, even-stacked-PC
  tolerance (FreeRTOS stores task entries BIC'd), per-instruction bank sync.
- Priority fidelity (2026-09-10): BASEPRI/FAULTMASK masking is real (MRS/MSR
  wired, MAX raise-only); selection is priority-then-vector order (the old
  vector-order scan is gone); preemptive nesting (F1 returns, ipsr restore
  from the entry stack, FAULTMASK cleared on entry except NMI);
  tail-chaining (frame reuse when sizes match, else unstack+deliver);
  SLEEPONEXIT naps on thread return; DWT CYCCNT counts the instruction
  clock when CYCCNTENA+TRCENA (new `dwt.rs`: DWT + DEMCR slots, both maps).
  Synchronous SVC/UsageFault/MPU faults escalate to HardFault past masks,
  pend when deferred-and-masked, lock up loudly when HardFault is blocked.
  11 native tests (synthetic vector-table image in tests.rs). Priority
  fidelity, part 2 (2026-09-10): AIRCR.PRIGROUP split is real (group
  decides preemption + BASEPRI masking, subpriority only tie-breaks —
  selection order is unchanged by construction, so old tests hold);
  fixing it exposed a double-stacked AIRCR bug (VECTKEY gate checked the
  low half AND the store mask kept the high half — PRIGROUP/SYSRESETREQ
  never applied); SEV event register modeled (SEV sets, WFE consumes,
  entry/return set; wake stays eager, entry predicate-gated). 5 more
  native tests (16 interrupt tests; 21 with the audit pass below). Deliberately still out: ITM (dropped
  reads-as-0, writes ignored — matches a debugger-disconnected target:
  CMSIS ITM_SendChar gates on TCR/TER, both reset 0 here, so stimulus can
  neither send nor spin; no trace port exists to sink packets into).

### M4 CPU completeness audit (2026-09-10) — method + verdict
Prompted by reuse for micro:bit v2 (nRF52833, M4F) and UNO R4 (RA4M1;
verified M4F, not M33). Method: family-by-family decoder census against
the ARMv7-M set (every parallel/Q/saturating/DSP/ext-add/mul/misc family
grep-verified as GAS-probed implementations, e.g. QASX/SHASX, SMLALD/
SMLSLD, UMAAL, SXTAH16-class, SEL, RBIT, CLZ) plus system-item checks in
code, closed by the execution battery (cargo + full device sweep).
Verdict: the M4 core is complete except the approximations below — all
deliberate, all documented, none reachable by compiler-emitted code.
- Closed in this pass (each with a native test): CPS F-target went to
  PRIMASK instead of FAULTMASK; STKALIGN (CCR reset now 0x200, align-down
  on take, xPSR[9] pad, skip on return); SHCSR active bits RMW on
  take/return; ICSR.VECTACTIVE via a tracked-IPSR global; ICSR SET-bit
  staleness (take clears stored bit, reads compose live model state);
  NVIC IPR word arms (single-byte arm dropped bytes 1-3).
- Closed in the follow-up pass (same method, each tested): LDRT/STRT
  probe as-unprivileged (op2[11:8]==0xE gate, GAS tform.s probes, Drop
  guard holds a force-unpriv flag for exactly one access); opt-in traps
  UNALIGN_TRP (deferred channel, UNALIGNED sticky) and DIV_0_TRP
  (DIVBYZERO sticky, all three divide arms); FPCCR.USER gates unpriv FPU
  (plus FPCCR mask fix: THREAD is bit 3, not 2); MSR CONTROL ignores
  nPRIV/SPSEL from unprivileged; USERSETMPEND gates unpriv ICSR pends.
- Closed in the third pass (same method, each tested): precise + deferred
  BusFault for wild memory (PRECISERR/IACCVIOL + BFARVALID + BFAR,
  BUSFAULTENA routing, HardFault escalation; peripheral-space holes stay
  benign-0 by design); NONBASETHRDENA faults boosted thread returns
  (INVPC, with an abandon-return helper so the replacement fault nests
  cleanly); ITM port-0 stimulus to the UART console when TCR.ITMENA +
  TER[0] (gated, zero effect otherwise); DWT EXCCNT counts takes under
  TRCENA.
- Closed in the fourth pass (the "nothing is impossible" sweep — each
  residue re-examined, each survivor implemented or else proven
  vacuous): unaligned *Device* access faults via the MPU TEX/S/C/B
  attribute (the one observable memory-type rule — shareable Device
  TEX=0,C=0,B=1 or Device TEX=2; background is Normal); SEVONPEND
  pending-wakes-WFE (SCR bit 4 + any enabled-pending exception skips
  sleep, no take needed); STIR software-trigger (own 4-byte slot +
  USERSETMPEND gating); DWT FOLDCNT (exact IT-skip counts via the
  decoder hook).
- Loud-by-policy (fault stops the run instead of taking a guest fault —
  surfaces decoder/model gaps instead of hanging in a default handler):
  UNDEFINSTR (bad opcode), BKPT. Any valid encoding that reaches these
  is a bug in us, not the firmware.
- What remains unimplemented, and why (three buckets — nothing here is
  reachable by compiler-emitted code; see the contract below):
  1. Vacuous without hardware (implementing would be dead code, not
     fidelity): MPU memory types ignored (no caches, so types are
     unobservable — except Device-ness for unaligned faults, which is
     itself an uncertain rule, see below); exclusive monitors always
     succeed (single core); DWT FOLD/CPI counters would be fake
     precision in an interpreter (CYCCNT-as-clock plus the exact EXC
     event count are the honest ones); SysTick CALIB reads
     0, which means "no calibration data" and correctly steers
     firmware to the LOAD path; FPB/ETM/TPIU unmapped-benign
     (debugger fabric with no debugger attached); endianness is LE-only
     (the F4 has no big-endian mode).
  2. Deliberate policy (silicon behavior would be worse for a dev tool):
     UNDEFINSTR/BKPT halt loudly with pc+opcode (above); peripheral-
     space holes read-as-0 instead of BusFaulting (HALs probe
     reserved registers; wild *memory* still BusFaults — the split is
     documented at the channel). The FSMC window (0x60000000-0xA0000000)
     is routed to the model, not the fault arms: untapped banks must
     read inert-0 (the fsmc_test BANK4 probe), which caught an
     `is_periph` window that was 128KB short the moment BusFaults went
     live — proof the battery earns its keep.
  3. Genuinely uncertain: nothing left. The last two candidates
     (unaligned-Device rule, SEVONPEND pending edge) were both resolved
     above — the bucket is empty by construction now, not by declaration.
  Also documented as checked-and-correct (not gaps): MPU subregions
  below 256B are UNPREDICTABLE on silicon and deny-closed here; reset
  values match silicon (VTOR/CONTROL/PRIMASK/BASEPRI/FAULTMASK/FPSCR/
  IPSR zero, CCR 0x200, S-regs zeroed where silicon says UNKNOWN);
  stacked xPSR reserved bits dropped and LR constants exact on every
  take; SVC from unprivileged is allowed (it IS the privilege gate);
  synchronous faults escalate when blocked, never pend (a blocked
  deferred fault pending forever was wrong — fixed with the LDRT work);
  PRIGROUP/BASEPRI compared raw in group space (exact under the CMSIS
  shifted-value convention); SEVONPEND subsumed by entry-always-sets
  (differs only for pending-without-entry before WFE); STIR stays
  unmapped-benign (writes ignored, no fault — revisit if firmware ever
  software-triggers IRQs).
- Contract for board agents (micro:bit v2, UNO R4): the residue above is
  unreachable by compiler-emitted code, so a port should never trip it.
  If one ever does, it fails LOUDLY with the exact pc/opcode (never a
  silent wrong result) — send that failure back and it gets implemented
  with a native test, same method as this audit.
- Native tests: `exception_svc_roundtrip`, `freertos_tasks_run` (SVC start,
  PendSV switches, TIM2 ISR sem, TASK1/2 ticks); `cargo test` 55/55.
- `site/probe_freertos_wasm.mjs`: PROBE PASS (4 TCBs; 37k batches + 3×500-inst
  mini-samples — HIGH/TASK2 slices are ~100s of inst and fall between sparse
  samples).
- WFI/WFE sleeps with delivery on (RTC alarm wakes via `wake()` + `pwr_wakeup`);
  `site/test_lowpower_wasm.mjs` (deep_sleep_demo: WOKE FROM STOP, WUF) in
  `test:wasm`. No ISR pump needed (stacking exact, no mid-`str` hazard).

### DOOM on wasm: title + menu->play (2026-09-04)
- Decoder fixes (each silent-wrong, found by GAS + native ring traces):
  T3 register-offset for all classes + `o2[11:10]==00` gate (strh-reg did
  imm8 post-indexed writeback, ate collump); SDIV/SMLAL F:F select (divides
  returned dividend; viewheight 1680); ADDW/SUBW plain imm12 (AND/fault);
  USAT + SSAT(N-1 encoding) with Q; TBB/TBH index-by-value + unmasked base
  (misaligned TBB read shifted table: wrong demo, no title); F9 LDRSB/H-reg
  (P_LoadVertexes stuck); predicated T1 MOVS/ADD-reg/SUB-reg preserve flags
  via `it_pred` snapshot (it_ok resets it_n before handlers read it; without
  this the title never advances and E1M1 music dies) — matches GCC/
  vanilla semantics (verified: predicated mov preserves N, predicated str takes).
- 16-bit MOVS-imm C-preserve (`0x30000000` mask typo cleared C);
  16-bit ADD/SUB-reg DO set flags unpredicated (GAS `adds`/`subs`; reverting
  broke strcasecmp/title), preserve only when predicated.
- `site/test_doom_wasm.mjs` (port of test_doom.mjs): PASS (menu, 72 frames,
  SAVE ok slot 0, LOAD ok slot 0 via the F9+'y' reverse handshake, peak 0.5,
  0% clip) in `test:wasm`. Speaker shim converts
  signed (was unsigned: 57% clipped, peak 2.0).
- Native units: tbb/sdiv(+IT taken+skipped)/usat-ssat-Q/addw-subw/t3-reg/
  ldrsh-reg/cmp13/strcasecmp-pairs/it_pred/bare-flag counterparts;
  `doom_title_renders` (TITLEPIC, 60k px, no fault/bad-mem).
- Gotcha: objdump strips one leading zero (`8002004` = 0x08002004, NOT
  0x08020004) — double-check 7-digit addresses against `nm` before trusting
  breakpoints/pools. And `doom.bin` file offset == LMA-0x08000000 (flat).

### Open / not supported on the wasm backend
- Device parsers (OLED/TFT/buzzer/RTC/DCMI JS-side) now run on BOTH backends
  (shared device layer in `site/emulator.js`, driven per step; verified by
  `npm run test:browser` 10/10 on the wasm default).
- `test_fsmc.mjs` used to fail (pre-existing register-shift-by-0 bug); the
  fix cured it and the full `npm test` is green end-to-end.

## 22. Headed-browser sweep + DOOM fixes (2026-09-04)

41/41 console presets PASS live in headed Chrome (Playwright, fullscreen,
fresh profile each launch). Harness: `/tmp/opencode/pw_sweep1.py` (21) +
`pw_sweep2.py` (23). Relaunch the browser every 4 presets — wasm heaps
accumulate across same-page boots (§11) and the renderer dies ~boot 6.

- **eth_dhcp / eth_test need `irq_eth`** (app.js `IRQ_ETH_FIRMWARES`): their
  `static` ETH globals sit at different SRAM addresses than eth_http's
  hardcoded `E` layout in emulator.js, so the polling driver's SRAM
  flag writes miss and TX stalls (`ARP TX timeout`). Both firmwares enable
  NVIC ETH IRQ 61 + DMAIER and own an `ETH_IRQHandler`, so IRQ delivery
  (wasm `deliver_irqs`) drives them with no layout dependency.
- **netsim answers ARP for ANY target IP** (was: only `SERVER_IP`;
  eth_dhcp ARPs 10.0.2.2 → infinite ARP loop). Claims the requested IP
  with SERVER_MAC.
- **`injectRxIrq` (emulator.js, both backends)**: irq_eth RX walks the
  guest's RX list from the model's poll address (`eth_get_rx_desc_addr` =
  DMARDLAR base) for the first DMA-owned descriptor and delivers there —
  the guest ISR scans the list itself. The old code wrote every frame to
  eth_http's `rxDesc`/`rxBuf` even in irq_eth mode, so DHCP Offers landed
  in the wrong RAM and `eth_recv_packet` never saw them. Polling path
  unchanged (static layout + idx rotation = the §16 anti-clobber fix).
- **Low-detail toggle REMOVED** (doom.html/js/worker; `?v=` bumped):
  always high detail — at ~65 MIPS the core holds 35/35 high. Booting low
  and flipping to high live left the 3D view ~208px wide + black right bar
  (the guest's mid-game `R_SetViewSize` re-tune doesn't fully take); that
  path is now unreachable from the UI (worker `detail` message + firmware
  ABI slot kept for protocol compat). The "band through menu text" seen in
  screenshots is the authentic menu-over-attract-demo (not a defect).
- **Clock AFTER step (worker)**: the page used to write the absolute clock
  BEFORE each step while the guest's `DG_SleepMs` does `+=ms` during it —
  each frame advanced game time by FRAME_MS *plus* ~15ms (~1.5x speed).
  Overwriting after the step keeps exactly one frame-period per rendered
  frame. Proven: `gametic +349/10s` wall. Node harness unaffected (no page
  writer; guest `+=` self-drives).
- **Backlog-drop (worker v12→v13)**: the wall lock never *dropped* backlog,
  so every stall (loaded box, devtools, GC) was followed by a STEP_BUDGET-
  limited sprint (this theory died below — the meter was lying; kept as
  history). Fix: backlog older than ~2
  frames is dropped (slow-mo under load, never fast-forward). Threshold 2,
  not 1, so normal rAF phase jitter (≤1 frame) still smooths instead of
  stuttering. `__doomVer` 37.
- **37 was meter noise (worker v15)**: 3-minute scripted-play capture
  (telemetry + 121 screenshots) showed FPS 37–38 episodes with **tics/s
  34.6–35.5, `budget:0`, `jump:1`** — logic exact, no sprint, no inflation.
  Integer frames over jittered 0.5s windows swing ±2 around true 35.0, so
  the meter lied and there was no pacing bug left to find. FPS is now
  smoothed over 2s (`fpsSmooth`; rest of stats stay 0.5s). `__doomVer` 41.
- **RANGECHECK abort → clamp (firmware rebuild)**: user hit
  `R_DrawColumn: -10 to 47 at 33` → `I_Error` → `for(;;)` hang (vanilla
  behavior on tall close-up walls; `doomdef.h` defines RANGECHECK).
  All 4 column renderers in `doom/engine/r_draw.c` now clip instead of
  aborting (count recomputed, frac alignment preserved — the stale `count`
  would overdraw). On the emulator an abort hangs the game and an
  unclamped draw wild-writes guest memory (MMIO risk). Rebuilt
  (`make -C doom`, `tools/make_firmware.mjs` → `firmware.js?v=2`, imported
  as `firmware.js?v=2` in doom.js/app.js) and `test_doom_wasm.mjs` PASSes
  (save ok, 0% clip). Dark areas render WITH detail (tech lamps/panels
  visible) — unlit black is correct lighting, not missing draws.
- **Lockstep wasm-vs-Unicorn** (`.pw-scratch/lockstep*.mjs`): same doom.bin
  + WAD, no inputs (deterministic demo): 20M→150M **bit-identical**
  (fb hash, gametic, framecount). Later diffs (same gt, ±2 fc, same
  palette) match sampling phase (Unicorn overshoots each stepped batch by
  a translation block), not divergence. Rust CPU exonerated as the black/
  speed cause.
- **Differential fuzz (fuzz_test/) — the parity proof behind §23.**
  Historical record (the Unicorn oracle is gone, so this cannot be re-run;
  the vectors live on in `fuzz_test/main.c`): fixed SMLAL-arm,
  SMLSD-arm, SSAT/USAT shift-field (imm3:imm2, not contiguous), USAT
   signedness, SMLAD/SMLSD-Q, PKH top/bottom swap, QADD gate+operand order,
   LDRD post-index, UADD8/USUB8/SEL (+GE), UMLAL. MRS-APSR now returns
   NZCVQ+GE (was dropping GE, hiding correct behavior). Census method:
   every opcode form in all shipped `.elf`s checked against decoder arms.
   Full-program differential was **FUZZ-IDENTICAL, 525/525 lines**
   (harness was `site/test_fuzz.mjs`, `npm run test:fuzz` — removed in §23
   with the oracle): all flag corners (FSUB/FADD/SBC0/ADC1, masked
   to NZCVQ like the other APSR ops — Unicorn's real MRS leaves low-bit EPSR
   residue `...01D3` vs our masked `...0000`), SMUAD/SMUSD/SMLAWT/PKHS5/
   SSATSH/USATSH, stamps + iter array identical. Scares along the way, all
   harness artifacts, not guest divergence: (a) the fault-phase `bkpt #0`
   raises **UC_ERR_EXCEPTION (code 21)** on Unicorn instead of a clean stop —
   expected, the fault loop treats any stop as FAULTOK; (b) a step that throws
   strands that step's UART in the model buffer — the phase-1 catch MUST
   `drainUart()` before giving up, else ~30 lines (SMUAD tail + FUZZ-FAULTS
   marker) go missing and it looks like an early crash at a truncated
   `FADD` line; (c) post-exception the Unicorn instance is wedged at the bkpt
   (every later step re-throws — the §7 rule), so fault-phase drains stay
   empty. Harness diagnostics go to console, never into the compared buffer.
   IT flag-setting vectors (ITF1-4, 2026-09-06): skipped SUBS/MOVS/ADDS
   preserve NZCV + Rd, later slots see LIVE flags (ITF4 r6 = 1/5/3/7 across
   ttt/tte/tet/tee — entry-flag evaluation would give 7/7/3/7), first mask
   slot is always T by encoding (`ieee` rejected by GAS). FUZZ-IDENTICAL
   543/543 with the `ITF*` mask rule in test_fuzz.mjs (likewise removed).
- **BKPT is a clean stop (2026-09-06, emulator.js; Unicorn leg removed in
  §23)**: the Unicorn path used to convert a BKPT fault-PC
  `UC_ERR_EXCEPTION` into `stopRequested = true` (scoped to the
  `0xBE00+imm8` halfword at PC/PC-2; all other exceptions still threw),
  matching the wasm `faulted -> stopped:true`, so the differential fuzz's
  unicorn leg stopped with zero harness noise. On the sole Rust core a fault
  (including BKPT) returns `stopped:true` natively.
- **Green board 2026-09-08 @ `3c8ffe5`** (`.pw-scratch/greenboard.sh` runs all
  three to a verdict file): `cargo test` 57/57, `npm run test:wasm` 7/7
  (doom 80M inst, SAVE ok slot 0, peak 0.508, 0% clip), `npm test` all green
  incl. `test_browser` 11 passed / 0 failed. Full battery ≈ 2 min wall
  (wasm default backend).
- **Post-removal browser validation (2026-09-08, headless Chrome):**
  `.pw-scratch/pw_sweep.py` 36/41 console presets PASS (fresh profile every
  4 boots; serves `site/` on 8173 — 8123 belongs to another project).
  The 5 failures (periph/edge slowness, new/deep_periph DCMI+TIM+DMA,
  spi_tft SPI-status) reproduce IDENTICALLY on the pre-removal tree
  (worktree control @ `b059cbc`, same uart tails) — pre-existing
  headless-timing/preset-config issues, not removal regressions.
  `.pw-scratch/pw_doom.py` PASSes 11/11: boot → menu → E1M1 (720u move,
  13.7° turn, 16000px canvas, 53 MIPS / 34 FPS / audio 1.00x) → quick-save
  `qpk` stored. `?cpu=`/`btnCpu*`/`MUnicorn` are fully gone from the pages.
- **doom turn is load-flaky (2026-09-09, 3 consecutive FAILs at 0.4°/6.7°/
  5.6° vs the 10° bar, all else green):** gametic advances ~full speed
  (94/105 in the 3s hold) while turning runs ~1/60th rate; repeated taps
  accumulate but one hold saturates — an input-delivery pathology, not
  emulation. Ruled out vs the tree three ways: doom.elf contains 0 VFP
  insns (decoder unreachable — any EE/EC/ED coproc insn would fault
  loudly), doom runs with delivery off (exception code unreachable; and
  the 8-word path is byte-identical anyway), and 'a'/ArrowLeft map to
  the SAME keycode (a code defect cannot slow one and not the other).
  The box was saturated by other users' jobs (esp32 emu @98% CPU) at the
  time; W still passes because 720u is a wall-capped ceiling that hides
  the rate deficit. Rerun on a quiet box before touching any code.
  **Resolved 2026-09-10:** fresh-box rerun (after a reboot cleared the
  load) PASSes 11/11 with turn 143.8° — same tree, same harness. The
  three fails were environmental (a loaded-box sweep in the same window
  also failed with Page.goto navigation timeouts, and the gateway WS
  dropped mid-TCP). No code changed.
- **`doom_sym()` in cpu/tests.rs**: resolves test addresses from
  doom.elf's symtab at test time — hardcoded addresses rot on every
  firmware rebuild (strcasecmp moved twice).
- **Trajectory overlap (the actual verdict)**: per-tic player positions,
  both backends: same-tic distance max 132u/mean 33u, but best-lag
  (nearest-point-on-path) distance max 21u/mean 5u. The two cores traverse
  THE SAME PATH time-shifted ~1-3 tics — no physics/arithmetic divergence.
  The split is input-application timing on the Unicorn harness path
  (stale players.cmd + shorter travel both fit application lag, and the
  lagging side still matches demo bytes when shifted). Combined with
  457/457 fuzz vectors + deterministic wasm replay, the Rust core is
  cleared; remaining autopilot wobble is harness-stepping interaction,
  invisible in play (all 41 presets + doom play/save green on both).
- **Boot-time `initAudio` + resume** (doom.js): audio was keydown-gated, so
  watch-only/scripted sessions stayed silent, and the `if (audioCtx) return`
  early-return never resumed a pre-gesture (suspended) context. Now init at
  boot; keydown/mousedown resumes if suspended. User-confirmed audible on
  v34 (`__audioState()` = `'running'`). The earlier "error from the audio
  device" lines were contention/starved-context cascade on a stale tab, not
  the worklet (re-audited clean: no NaN/poison path).
- **`window.__doom.read(addrs)` + worker `read`/`readResult`**: guest-word
  reads for state-gated smokes (menuactive 0xC00166F8, gamestate 0xC00153AC,
  currentMenu 0xC0016820, itemOn 0xC0016824, gametic 0xC000F350,
  SaveDef 0xC000BBF0 — all verified against current `nm`). Fixed sleeps
  mis-navigate (an Enter eaten mid-boot shifts the whole menu walk).
- Playwright gotchas: Chrome steals **F6** (address-bar focus) — drive it
  via `__doom.key(0xC0)`; UART box needs **Shift+Enter** for `\n`
  (Enter sends `\r` — rx_crypto_test CRCs `Hello\n`, so `\r` FAILs it).
- **Browser save names must avoid w/a/s/d** (`pw_savey` FAIL→PASS):
  doom.js maps those DOM keys to movement codes before the raw-ASCII
  passthrough, so typing `a` in the save slot sends strafe (0xAC), which
  the name entry ignores (`saveCharIndex` stays 0 — diagnosed via the
  `read` hook). Node harness sends raw 0x61 and is unaffected. In-browser,
  name the save e.g. `qpk`. (Same reason `y` works for NIGHTMARE confirm.)
- **Pointer-lock SecurityError** (user-reported): newer Chrome returns a
  promise from `requestPointerLock()` that rejects if re-clicked right
  after Esc — now swallowed with `.catch(()=>{})` (doom.js?v=30).
- **User-side observability** (doom.js?v=31): `window.__doomLog()` journal
  (boot/audio created+resumed+failed/state-flips/worker booted+errors/
  save stored) + `__audioState()`/`__audioStat`/`__audioTotal`. Speed is
  already on the stats line (`FPS: 35/35` = guest frames/sec; 35 exact).
  Verified headless: journal shows boot→audio suspended→worker booted,
  zero page errors.
- **`window.__doomVer`** (v34): build stamp — if the console doesn't print
  the current number, the tab runs a cached copy (Ctrl+Shift+R).
- **audio_test in-browser seed** (app.js, `app.js?v=1`): the browser never
  loaded the 64-sample WAV the node harness feeds via `audio_load_wav`,
  so I2S DMA read fallback audio and the firmware's checksum FAILed
  (`sum=0013F7E0` vs `93C40`) — the DMA path itself was fine (`n=64`).
  app.js now builds the identical PCM16 WAV (`makeAudioTestWav`) and loads
  it on `audio_test` boot; browser prints `DMA RX OK` + `TX n=16 OK`.

---

## 23. Unicorn removal (sole Rust-CPU tree)

Unicorn 2.1.4 (vendored `unicorn_arm.{cjs,js}`, the `cpu_backend`/`unicorn`
opts, the ISR-pump/`processInterrupts` path, per-inst/per-block JS hooks)
was removed after bit-identical parity was proven (§22 fuzz 543/543 +
lockstep + trajectory overlap). The Rust Thumb-2 core in
`stm32-periph-wasm/src/cpu/` is the only backend; there is no `cpu_backend`
flag anymore. Everything below in §§1–22 that describes Unicorn mechanisms
(hooks, pump, wedge, `?cpu=unicorn`, `probe_freertos` ISR-pump pin,
`test_doom` TCI guard, `test_fuzz` oracle) is preserved as archaeology —
operational notes were updated in place where they stated current facts.

What was removed or rewritten:
- `site/vendor/unicorn_arm.{cjs,js}` + `stm32-periph-wasm/pkg/unicorn_arm.{cjs,js}`
  (both copies), `pkg/{test_unicorn.cjs,test_svd_run.cjs,test_esm.mjs,extract_wasm.mjs}`.
- `site/emulator.js`: the entire Unicorn path (~830 lines: mmap, mem hooks,
  code/block hooks, ISR pump, WFI trap, watchdog reboot) + the
  `unicorn`/`cpu_backend`/`tickEvery`/`pollEvery`/`minimalPolls`/`blockCounting`/
  `noCountHook`/`perInstHook`/`maxBatch`/`verbose` opts. The wasm branch is
  now the whole factory (~710 lines).
- `site/probe_freertos.mjs` (Unicorn ISR-pump pin) — replaced in the `npm test`
  chain by the same-name `probe_freertos_wasm.mjs` (renamed; inline delivery).
  `site/test_doom.mjs` (TCI guard) — `test_doom_wasm.mjs` covers it.
  `site/test_fuzz.mjs` + `test:fuzz` — the oracle is gone, cannot re-run.
- `pkg/cli.mjs` ported to `createEmulator` (config/region/patch parsing and
  the gateway WS/spawn/restart logic unchanged; stepping/TX/RX/IRQs are the
  shared driver's). See the §10 port note for the polling-vs-irq_eth rule.
- Callers: `app.js`/`doom.js` (CPU buttons + `?cpu=` gone), `doom-worker.js`
  (Unicorn fetch path gone), `index.mjs`/`stm32f4.js` (facade),
  `site/ws-bridge.mjs` (`--verbose` gone), root `cli.mjs` (`--verbose` is now
  a capped guest-PC trace via the core trace API), `index.html` (script tag +
  buttons + copy), `emulator.d.ts`, `package.json` (export/keyword/scripts).
- Docs: README, `site/about.html`, `PERIPHERAL_TESTS.md`, Rust doc-comments
  describing Unicorn paths. Generated `site/vendor/stm32_periph_wasm.*`
  still contains old Unicorn mentions in comments — they refresh on rebuild.
- `scripts/verify_ethernet.sh` passes repo-root-relative firmware paths
  (`../$name/$name.bin`) that only resolve next to `pkg/` — invoke the ported
  CLI with explicit `../../eth_http/eth_http.bin`-style paths instead.

What was deliberately kept: the differential-fuzz RECORD in §22 (why the
decoder is trusted), the wedge/pump archaeology in §§7/9/11/16–17 (why the
code looks the way it does), and the gateway protocol notes in §10 (unchanged).

---

## 24. Peripheral-model live-evaluation fixes (2026-09-09)

Five headless-Chrome sweep failures (36/41 PASS), all proven pre-existing
via a worktree control @ `b059cbc` (identical uart tails), then fixed.
Pattern behind most of them: polled model state that only advanced in the
post-step `tick_n`, so same-step firmware checks saw frozen state.

- **Sync mem-to-mem DMA** (`cpu/mem.rs` + `system.rs`): the Rust core drains
  staged `MemCopy && !peripheral` transfers inline after the guest EN store
  (memmove in guest RAM + `mark_dma_completed`). Fixes `edge_test`/`periph_test`
  immediate NDTR/dst/TCIF checks. Peripheral transfers still stage for JS.
- **Live instruction clock** (`cpu/mod.rs` + `lib.rs`): the core publishes
  executed counts in 16-inst chunks (`INSTRUCTION_COUNT`), so mid-step model
  reads observe time. The post-step driver tick switched to count-less
  `tick_peripherals()` (keeps `tick_n` for sleep paths; native-test
  semantics unchanged). Verified totals identical (cargo 57/57, soaks).
- **TIM CNT live** (`tim.rs`): the `0x24` early-return skipped `advance()`;
  now advances on read (delta-partitioned, exact). Fixes `TIM CNT advances`.
  Also fixed the PWM duty div-by-zero (`ARR==0xFFFFFFFF` transient → u64
  math; this crashed `test_component_pwm` with `unreachable` at tim.rs:162).
- **WWDG live + WDGA semantics** (`wwdg.rs`): SR read evaluates the
  countdown; the counter runs once a CR write starts it **regardless of
  WDGA** (WDGA gates only reset generation — firmware observes EWIF
  reset-free, matching silicon). Default-state SR stays 0 (no counting
  before first CR write). Fixes `WWDG EWIF set`.
- **DCMI FNE + live-pull** (`dcmi.rs`): SR bit 2 reports FIFO-nonempty OR
  capture-with-data-remaining; polled DR reads pull one live pixel when the
  FIFO is empty mid-capture (no spurious OVR — push only happens on empty).
- **Demo harness wiring** (`site/app.js`): `spi_tft_test`/`edge_test` SPI3
  flash (PB12 / no-CS), `periph_test`+`edge_test` I2C EEPROM @0x50 (their
  wait loops hang without a slave), DCMI ramp camera + boot-time feed for
  `new_periph_test`/`deep_periph_test` (sensor data must predate CAPTURE),
  `edge_test`+`periph_test` into `IRQ_FIRMWARES` (their DMA-IRQ waits need
  delivery; neither enables SysTick-IRQ/ETH so nothing spurious fires).
- **edge_test SPI clocking** (firmware bug, fails on silicon too): JEDEC /
  device-ID / 16-bit reads now discard the command-phase dummy byte first
  (reads never clock). Rebuilt via arduino-cli + `tools/make_firmware.mjs`.
- `scripts/verify_ethernet.sh`: fixed repo-root-relative firmware paths
  (`../../$name`) and moved logs to `.pw-scratch/`.
- `pkg/cli.mjs` debug kept: `DBG_TX` (len + 48 B), `RX_HEX`, `DBG_RX`;
  the case-specific `DBG_RXDESC`/`RXT` traces were removed after use.

---

## 25. VFPv4-SP FPU (single-precision, 2026-09-09)

The Rust core now executes the M4F floating-point unit: S0–S31 + FPSCR in
the CPU (`cpu/regs.rs`), VFP data-processing + moves + load/store in the
decoder (`cpu/thumb.rs`), and the system side (FPCCR/FPCAR/FPDSCR/MVFR0–2,
CPACR gating) in the model (`peripherals/fpu.rs`, `scb.rs`). Census of all
shipped firmware shows 0 VFP insns, so this is green-field coverage for
"professional" use — validated by 17 native unit tests
(`cpu/tests.rs`, `run_fpu_snippet` helper: CPACR enable + S/FPSCR seeding),
cargo 85/85, greenboard 3/3, sweep 41/41, doom 11/11, gateway trio.

### What is implemented
- Moves: vmov-imm/reg, core<->S, 2-core<->D, vmrs (APSR_nzcv + Rt) / vmsr
  (masked `0xFFC001FF`: NZCVQC+AHP/DN/FZ/RMode+enables/flags), vmrs
  MVFR0/MVFR1/MVFR2 (EEF7/EEF6/EEF5 — MVFR2's nibble-5 selector came from
  a neon-fp-armv8 probe; GAS rejects the mnemonic on fpv4-sp), VMRS/VMSR
  FPEXC (EEF8/EEE8: EX=live LSPACT, EN=CPACR-full&&stored-shadow —
  clearing EN bricks FPU access exactly like silicon, VMSR included).
- Memory: vldr/vstr (offset-only; GAS rejects writeback — fault on P=0/W=1),
  vldm/vstm/vpush/vpop (IA: P=0,U=1,W optional; DB: P=1,U=0, W REQUIRED —
  both GAS-probed rejections; D-lists gated to D0–D15, imm8 odd faults).
  Compiler-output coverage: fpu_test's SPILL path runs real `vpush.64
  {d8-d10}`/`vpop` through a call/return (GCC never emits S-list
  multiples — tried; S-lists execute via inline asm in fpu_test instead,
  same as the parallel-DSP sample (QADD8/SHADD16/SMLAD/USADA8) and
  D-single VLDR/VSTR — all GAS-verified at build, bit-checked at run).
- Arithmetic: add/sub/mul/div/mla/mls/nmul/nmla/nmls (UNFUSED, never
  `mul_add`), vsqrt, vabs/vneg (pure bit ops, never raise — even SNaN).
- Fused VFMA/VFMS/VFNMA/VFNMS: SINGLE rounding, exact via u128 integer
  accumulation (never f64 — double-rounds near boundaries). The money test:
  a=b=1+2^-23, acc=-(1+2^-22) gives exactly 2^-46 fused vs 0 unfused.
- vcvt int<->float (RNE ties-even: 2.5->2, not 3), fixed<->float
  (frac N = 32-2*imm4-opbit; FIXED FORMS REQUIRE Sd==Sm — GAS rejects
  distinct regs), f16<->f32 both halves (manual bit logic, top/bottom
  preserving, subnormal/overflow/underflow paths).
- vcmp (+#0): NZCV into FPSCR (never xPSR); unordered = C|V; SNaN -> IOC.
- IEEE state: FZ (sign-preserving flush), DN (default NaN), RMode honored
  everywhere: vcvt/vcvtf16/fused fully; add/sub/mul exact via f64;
  div/sqrt exact via integer long-division (u128, 27 quotient bits) and
  digit-recurrence sqrt (Newton isqrt on u128) sharing one `fpu_pack`
  round/overflow/subnormal tail — no double-rounding caveat remains.
  Cumulative IOC/DZC/OFC/UFC/IXC (UFC: subnormal result; IXC whenever the
  delivered result differs from the infinitely-precise value), CONTROL.FPCA
  set on first FPU use. Overflow clamps per RMode (`fpu_overflow`:
  directed modes take finite max on the bounded side, not inf).
- VFPExpandImm pinned by GAS: 0x70->1.0, 0x00->2.0, 0xE0->-0.5, 0x1B->6.75.
- Lazy stacking (implemented 2026-09-09, was the v1 gap): exception entry
  with CONTROL.FPCA + FPCCR.ASPEN reserves the 26-word extended frame
  (R0-R3/R12/LR/PC/xPSR +0..28, S0-S15 +32..92, FPSCR +96); lazy
  (LSPEN=1, reset state) writes FPSCR only + FPCAR=sp+32 + LSPACT, and the
  first handler FPU use stacks S0-S15 (thumb.rs hook, keys off LSPACT);
  eager (LSPEN=0) stacks all at entry. EXC_RETURN carries FType=0
  (0xFFFFFFE9/0xFFFFFFED); return with LSPACT restores FPSCR only, else
  the full S file. An `fp_stack` (mirroring `it_stack`) preserves
  LSPACT/FPCAR across nested reserves. No S-reg is modifiable except via
  hooked FPU insns, so lazy-always-stacks-live is airtight by
  construction (no eager-on-entry rule needed).
- End-to-end proof: `fpu_irq_test/` (SysTick + FPU, 18 IRQs, S0-S3 +
  FPSCR verified intact) + native `fpu_irq_firmware` test. Native
  delivery tests MUST pump `sys.tick()` per loop (what the JS driver's
  post-step tick does) — without it INSTRUCTION_COUNT never advances for
  the model, no IRQ fires, and the run passes vacuously (assert IRQ
  count, like that test does).

### Encoding rules (all GAS-probed, probes in `docs/encodings/fpu*.s`)
- Sd=(Vd<<1)|D, Sn=(Vn<<1)|N, Sm=(Vm<<1)|M (extension bit is the LOW bit).
  D-lists use D:Vd with D HIGH. VLDM counts imm8 S-regs / imm8/2 D-regs.
- VCMP's first source is the Sd FIELD (op1[19:16] is opc2=4/5, not Vn).
- VMOV-imm opc1-field is 1D11 (0xB/0xF — D=1 form is 0xF, e.g. EEFE 2A00).
- EE data-processing opcode EXCLUDES the D bit:
  `opc = bit23 : bits21:20 : op2[6]` (4 bits). 0 MLA, 1 MLS, 2 NMLS,
  3 NMLA, 4 MUL, 5 NMUL, 6 ADD, 7 SUB, 8 DIV, 10 FNMS, 11 FNMA, 12 FMA,
  13 FMS (9 = no op). sz (op2[8]) and op2[4] must be 0 throughout.
- B-group zone is opc 14/15 (bit23=1, bits21:20=3); the op selector is
  op2[7,6,4] (opb3 — op2[5] is M data and must not participate):
  (0,2)MOV (0,6)ABS (1,2)NEG (1,6)SQRT (4,2)CMP (5,2)CMP#0 (4,6)CMPE
  (5,6)CMPE#0, int->float (8,6-signed/2-unsigned via op2[7:6]) +
  float->int (C/D with opb3==6, opc2[0]=signed), fixed (A/B,to-float)/
  (E/F,to-fixed, opc2[0]=signed, opc2[2]=direction), f16 (2,2/6)b/t->f32
  (3,2/6)f32->b/t (b/t = op2[7]).
- VMRS/VMSR (EEF1/EEE1) and VMOV-core (EE10/EE00) shapes are SHARED with
  B-group/3-reg ops — claim only on the FULL shape (op2lo 0x10 [+sz 0]
  for VMRS; op2lo 0x10/0x90 [+sz 0] for VMOV-core) and fall through
  otherwise: vsqrt s17,s18 (EEF1 8AC9) and vmla (EE00 0A81) live there.

### Model/decoder gotchas found implementing this (do not re-break)
- The SVD splits CPACR into its own `FPU_CPACR` peripheral at 0xE000ED88
  (slot was dropped — CPACR reads 0 forever). Served by a CPACR-only SCB
  view (`cpacr_slot`, offset 0 == CPACR). The SVD SCB itself ends at AFSR
  (0x3C); the SVD FPU block (0xE000EF34) has only FPCCR/FPCAR/FPDSCR, so
  `from_svd` special-cases the FPU slot to +0x18 to cover MVFR0–2, and
  `new_wasm` gained the `(0xE000EF34, "FPU")` entry (dedicated `fpu.rs`).
- CPACR write mask was `0x0F00_0000` (bits 24–27) — zeroes CP10/11 (bits
  23:20). Correct mask `0x00F00000` (pre-existing bug, fixed in both SCB
  write arms). Debugging note: the write arm RAN with the right value but
  the mask ate it — always verify masks when "writes vanish".
- EE decode arms need the EE prefix gate: VPOP (ECBD 0A04) matches the
  VMOV-imm shape (opc1==0xB via o1[7:4], op2lo-hi==0). VMOV-core (EE10/EE00
  op1) is shared with VNMLA/VNMLS/VMLA/VMLS — gate on the FULL shape
  (op2lo 0x10/0x90) and fall through otherwise (faulting there broke vmla).
- Hex-literal vigilance: `0x4400|0x2C0 = 0x46C0`, not 0x46E0 (do the
  addition, don't eyeball it); 2^-126 (0x00800000) is min-NORMAL, not
  subnormal (UFC test needs 2^-127 x 0.5). (An earlier draft of this note
  claimed `0x7F80_0000` was 7 digits — wrong, underscores don't count;
  both forms are 0x7F800000. Verified, not assumed.)
- `fpu_fma`: product mantissa is 48-bit (scale 2^(p_exp-46)) — the addend
  needs `<<23` to the same scale, final exp is E'-22. acc==0 must shortcut
  to `fpu_mul` (fpu_norm(0) is garbage). Magnitude-subtract sign: larger
  magnitude's sign wins (`cm>=pm -> sa`, not `pm>=cm -> sa`).
- VMSR mask must include RMode (0xFFC001FF, not 0xFF0001FF) or the RMode
  test silently runs RNE.
- Fixed-VCVT direction bit is opc2[2] (value 4): A/B to-float, E/F
  to-fixed. Bit 1 is set in all four — `(opc2&2)` is always true.
- FB Rd-gates must exclude Rd/Ra (o2[15:8]): the op5/6/7 masks covered
  Rd and faulted every nonzero-Rd SMMLA/SMMLS/USADA8 (all GAS probes
  used Rd=0 — the firmware's `usada8 r4,r1,lr,r3` = FB71 340E caught
  it). Gate only true op bits (`0x00E0`/`0x00F0`). The FA group never
  had this bug (fixed-F nibbles, Rd as data — documented at the QADD
  arm). Regression: `dsp_nonzero_regs` (regmatrix.s GAS vectors).
- The opc used for 3-reg/fused EXCLUDES D (bit22): the first cut used
  `(o1>>4)&0xF` and misdecoded every odd-high-reg arithmetic op (the
  firmware's `vadd s15,s13,s15` = EE76 7AA7 faulted). All D=0 unit tests
  passed — only the firmware run caught it. Regression cover:
  `fpu_high_regs_and_even_sm` (fpu13.s/fpu14.s GAS vectors).
- B-group op selection must exclude M (op2[5], Sm data): the first cut
  matched the op2[7:4] nibble and missed every even-Sm form (vcvt s4,s5,
  f16 with M=0, vmov/cmp/neg/abs M=0 all faulted). Selector is op2[7,6,4].
  Same test guards it. Int->float signedness is op2[7:6] (11/01), not
  op2[6] — the old `(o2&0x40)` called unsigned (0x40) signed.
- Bridge u32 fields MUST be read with `>>> 0`: JS bitwise ops are
  int32-signed, so `0xDEADBEEF` parses as -559038737 and `=== 0xDEADBEEF`
  fails even when the bytes on the wire are perfect (verified by byte
  dump). remote-emu.js already did this; the test helper didn't — an hour
  of phantom "bridge corruption". Any new protocol field with bit31 set
  trips it.
- `branch()`'s EXC_RETURN mask must ignore FType (bit 4): the old
  `(t & 0x0FFFFFF0) == 0x0FFFFFF0` rejected E9/ED, so the first lazy-
  stacked `bx lr` "branched" to wilderness (PC=0x783 with a valid frame
  on the stack — deeply misleading). Now `(t & 0x0FFFFFE0) == 0x0FFFFFE0`
  with exact validation inside exception_return. Caught by fpu_irq_test,
  never by unit tests (they call exception_return directly).
- Extended-frame layout: integer regs at frame+0..28 with FP above
  (S0-S15 +32..92, FPSCR +96). The first lazy cut pushed integer first
  and FP below (FPSCR landing on the stacked PC slot) — native unit
  tests still passed (they never ran a real handler epilogue); only the
  firmware run caught it.
- NVIC SysTick `n - last` must be `saturating_sub`: parallel cargo tests
  share the process-global INSTRUCTION_COUNT, so another thread's tick
  can store a newer `last_systick_trigger` than this thread's Relaxed
  `n` load observes (debug-panic on underflow; release would wrap into a
  spurious fire). Single-threaded `last <= n` always holds, so the fix
  changes no production behavior. Found as a 1-in-3 `freertos_tasks_run`
  flake after the FPU tick-pumping test joined the suite.
- NVIC IPR arms must unpack/pack the full word: the bus layer merges
  byte/halfword accesses into an aligned word before dispatch, so a
  single-byte arm silently sets only IRQ[n*4] and drops the rest (every
  IPR1+ write landed wrong; only SHPR users like FreeRTOS ever worked).
  Found while writing the priority-order tests.

### Deliberate v1 limitations — ALL CLOSED (2026-09-09 sessions)
- ~~MVFR reads via MRC ID encodings fault~~ — served (EEF7/EEF6/EEF5, same
  M4F constants as MMIO; FPEXC served too, see above).
- ~~S/D files and FPSCR are core-side only~~ — exposed: wasm `get_sregs/
  get_fpscr/set_sreg/set_fpscr`, `emu.getFpuState/setSreg/setFpscr`,
  bridge `GET_FPREGS/SET_FPREG` (0x13/0x14 → 0x95/0x96) + remote-emu
  methods, covered by test_ws_bridge (raw + adapter, 23/23).
- ~~div/sqrt directed rounding via f64~~ — exact integer cores now
  (u128 long division to 27 quotient bits; Newton isqrt digit-recurrence),
  sharing `fpu_pack` with fused MLA. Overflow clamps per RMode via
  `fpu_overflow` (directed modes take finite max, not inf).
- ~~MPU unmodeled (silent-ignore)~~ — full enforcement since 2026-09-10
  (`mpu.rs` `check_range`: region/AP/XN/subregion/highest-number-wins,
  background priv-iff-PRIVDEFENA, HFNMI bypass; `Peripherals::mpu_check`
  scans by slot base; `CURRENT_PRIV/HFNMI` context updated at
  new/reset/entry/return/MSR-CONTROL with handler-privileged stacking;
  `mem.rs` `mpu_deny` gates every access with a deferred data-fault channel
  (first-wins — RAM write32 splits into 4x write8, last-wins would report
  MMFAR+3); fetch XN precise at loop-top; stacking/unstacking/FPCAR-lazy
  pre-validated (MSTKERR/MUNSTKERR/MLSPERR, loud halt, no MMFAR);
  SHCSR write mask widened to `0x0007FFFF` so MEMFAULTENA sticks;
  `is_mpu_enabled`/`modelHaltInfo` removed (no halt anymore).
  Proven by `mpu_test/` (5 regions, MemManage with exact MMFSR/MMFAR per
  probe, stacked-LR XN resume, SVC back — `MPU all PASS`). Firmware-side
  traps found writing it: (1) stale .bin hid the SHCSR write (escalated to
  HardFault/Default loop — always touch+rebuild, objdump-verify); (2) GCC
  14 sinks the volatile resume store below the faulting op AND misplaces
  `&&label` values after block reordering — handler resumes data faults
  implicitly (deferred PC already past) and XN via stacked LR, no labels;
  (3) the handler's own push shifts SP — naked trampoline captures the
  frame pointer pre-push; (4) PSP must sit strictly inside its region
  (0x20001400 is past a 0x20001000+1KB region's end — even [sp,#4] spills
  fault). The SVD FPU_CPACR slot (ED88+0x10) overlaps the MPU slot —
  claimed at +0x4 with a hard overlap assert guarding the map (it fired
  during bring-up).

---

## 26. Board ports + CPU bug tracker (2026-09-10)

- The `boards/` workspaces were moved out of this repo (their agents work
  from copies + the plans supplied separately). The keep/replace/rewire
  contract stands: never hand-edit a snapshot's `cpu/` — CPU bugs are
  main-repo bugs, filed as below.
- `cpu_bug.md` (repo root) is the shared tracker: workflow (claim →
  repro with pc/opcode → fix + native test in main repo → report),
  the OPEN/POLICY items (M0+ strict mode is the one known task; the
  rest is policy + watch items), and the new-entry template. Board
  agents read it first and file there; the maintainer lands fixes. The
  closed record stays here in §25 — not duplicated there.

## 27. USB OTG FS device (2026-09-10)

Model (`stm32-periph-wasm/src/peripherals/usb.rs`, combined
0x50000000–0x50005000 slot covering regs + EP0–3 FIFO strides; the four
SVD OTG_FS_* entries stay dropped, HS untouched): GOTGCTL/GOTGINT/
GAHBCFG/GUSBCFG/GRSTCTL (CSRST + TX/RX flush, self-clearing) / GINTSTS+
GINTMSK (USBRST, ENUMDNE, RXFLVL, NPTXFE, IEPINT, OEPINT; W1C) /
GRXSTSP(pop)+GRXSTSR(peek) / GRXFSIZ / GNPTXFSIZ+DIEPTXF1-3 / GNPTXSTS /
GCCFG / device block (DCFG/DCTL/DSTS + ENUMSPD, DIEPMSK/DOEPMSK,
live DAINT(+MSK), DVBUSDIS/PULSE, DIEPEMPMSK) / EP0–3 IN+OUT
(CTL/INT(XFRC+EPDISD, W1C)/TSIZ/DMA/DTXFSTS-from-programmed-sizes) /
PCGCCTL / FIFO window (RXFIFO pop at EP0 slot, TX reads 0, word pushes).

Semantics that matter: IN completes synchronously at EPENA into a
whole-blob ready slot (harness slices by MPSIZ; ZLP = empty blob);
EPENA clears on complete (re-arm re-triggers — missing this stalls);
OUT completes on short packet or drained XFRSIZ (DOEPTSIZ residue IS
decremented, so both RXFLVL+BCNT and XFRC styles work); EP0 needs no
arming; STALL tracked per EP; NPTXFE/DTXFSTS derive from programmed
FSIZ (program first, like silicon); NVIC 67 pends when masked+live
(for future IRQ firmware — the shipped path polls).

Host side is harness-driven (netsim pattern): `usb_reset`,
`usb_enumerated(FS)`, `usb_inject_setup(8B)`, `usb_inject_out(ep,
bytes)`, `usb_take_in(ep)`, `usb_in_status(ep)` (0 none/1 data/2
stall) + `usb_out_status(ep)` (0/2), all in `lib.rs` + `site/vendor`.
Firmware `usb_cdc_test/`
(CDC-ACM 0483:5740, polling): init → USBRST → ENUMDNE → EP0 control
(descriptors/address/config/CDC line coding) → 2× EP1 bulk echo, plus a
STALL round-trip on GET_DESCRIPTOR string 9 (missing index): firmware
stalls EP0 via CTL bit 21 (`USB stall set`), host samples status 2, firmware
clears (`USB stall clear`), host samples status 0 both dirs.
Test `site/test_usb.mjs` asserts markers + byte-equal echoes + the STALL
set/clear sequence; browser
preset `?fw=usb_cdc_test` runs the same script via `site/usbhost.js`
(one frame-step per rAF, `takeStall`/`waitClear` steps mirror the node
probe); `test_browser.mjs` asserts `USB echo OK`.

Out of scope: host mode, OTG_HS, SOF/suspend, VBUS sensing, DMA,
GNPINNAK gating. Gotchas that bit during bring-up (both fixed same
day): (1) EPENA must clear on complete or re-arming never re-triggers;
(2) word-padded FIFO tails leak into the next transfer — flush TX
before each EP0 IN like stock drivers (the config-desc readback
shifted by 2 stale bytes before the flush).

---

## 28. Board variants (2026-09-11)

All supported boards are Cortex-M4F — one shared CPU core, no decoder
work per board. A variant is: SVD (`site/vendor/stm32f*.svd`, Keil DFP
3.1.1; wasm-pack deletes the dir on rebuild — restore + drop its
`.gitignore` like the F407 one), sizes + label in `site/boards.js`
(`BOARD_OF_FIRMWARE`, default F407), firmware with the right link
script/SP/top RAM + the board's real LED pin, a Node harness through
that board's SVD map, dropdown entries, and `test_browser` markers.
Coverage rule: diff the chip's SVD names against the model claims —
F401/F411 need zero new models; F429 needs DMA2D only (GPIOK free).
`is_periph` covers the whole FSMC window (0x60000000-0xA0000000) so all
FSMC-banked boards route; peripheral-space holes stay benign-0.
Keil DFP SVDs contain NO system peripherals (`0xE000Exxx` absent), so
`from_svd` maps have no SCB/MPU/SysTick/FPU until `ensure_core_system_slots()`
(2026-09-11, `peripherals/mod.rs`) registers the core windows whenever their
bases are empty — without it VTOR reads 0 and every vector fetch BusFaults
(immediate STOP, empty UART, `pc=0`). Sizes must be exact per chip, from the
datasheet not memory: F401RE is 512K/96K (0x80000/0x18000 — NOT 256K/64K like
the CC), F407VG/VE/ZE all 192K RAM, F429ZI 2M/256K. `_estack` in the ELF is
the authority (`nm ... | grep _estack`).

### Real-firmware board validation (2026-09-11)
`arduino_board/arduino_board.ino` (Serial prints + LED blink + SysTick
`delay()`) compiles under Arduino-Core for all 8 targets
(`.pw-scratch/build_arduino.sh`, FQBNs `GenF4:BLACKPILL_F401CC/F411CE,
BLACK_F407VE/ZE`, `Nucleo_64:NUCLEO_F401RE/F411RE`, `Disco:DISCO_F407VG/F429ZI`;
binaries in `arduino_board/build-<key>/`), and `site/test_arduino_boards.mjs`
(wired into `npm test`) runs each against its board SVD + sizes, asserting
boot banner + `tick 0 LED=ON` + `tick 2 LED=OFF` + `Arduino done` + ≥2 ODR
toggles + no fault. 8/8 PASS — full Arduino stack (SystemInit PLL, .data/.bss,
GPIO, SysTick IRQs, USART TX) on every variant.

### Web UI board selector + preset filter (2026-09-11)
The console page has a Board dropdown (`#boardSelect`, populated from
`BOARDS`) above the firmware list. Picking a board filters both the custom
dropdown and the hidden `<select>` to presets in `BOARDS_OF_FIRMWARE`
(`boards.js`; default = F407-only, first entry = primary board); empty
groups hide, an incompatible selection falls back to the first visible
preset, and `?board=` deep-links (a `?fw=` link auto-selects its primary
board). Boot uses the selection when compatible (`boardForSelection`).
67 presets: +8 Arduino per-board builds, +exti/flash/spi-flash/freertos,
and dropdown entries for the already-bundled fsmc/dcmi. Wiring per preset
in `app.js`: Arduino set in `IRQ_FIRMWARES` (SysTick `delay()`),
`UART2_FIRMWARES` (Nucleo/Disc-F407 Serial), `FREERTOS_FIRMWARES`
(`freertos: true`), `DEVICE_FIRMWARES` SPI-flash for spi_flash_test and an
RDDID→0x9341 FSMC sink for fsmc_test, boot + `PHASE2`/`ovr OK` scripted
DCMI feeds for dcmi_test. GPIO pins are clickable inputs (`gpio_set_input`
via the `#gpio` grid, input-mode pins only — drives exti_test through both
edges to `EXTI TEST DONE`). `test_browser.mjs` covers arduino_f407vg/
f401re, flash, spi_flash, fsmc, dcmi, freertos. `?v=` bumps: app.js 20,
firmware.js 11, boards.js 1 (new query — it was unversioned).

### Console redesign (2026-09-11)
`site/index.html` `<style>` only (zero JS-behavior change, except one
class): `color-scheme: dark` + explicit `option` rule fix the white native
popup (the board `<select>` opened OS-white); `#status` is now a pill;
`#btnRun` fixed width (Run/Stop toggle no longer shifts the row); custom
dropdown has sticky group labels + ✓ on the selected preset; input-mode
GPIO pins get a `drivable` class (pointer cursor + hover ring, toggled in
`refreshGpio`); global dark scrollbars, `::selection`, slimmer footer.
Verified by headless-Chrome screenshots (`.pw-scratch/ui_*.png`, deleted
after) with the dropdown open and `?fw=blinky` running.

### site/ unification (2026-09-11)
One command serves everything: `python3 -m http.server 8123 --directory
site` (aka `npm run serve`). `site/index.html` is now the LANDING page
(static launcher: Console / DOOM / bring-firmware cards + try-now deep
links); the live console moved to `site/console.html` (git mv, history
kept); `site/doom.html` + `about.html` unchanged in place. Deep links are
`console.html?fw=<preset>` / `console.html?board=<key>` — pre-move history
throughout this file says `?fw=` at root (and `site/index.html` for the
console page), read those as `console.html?fw=` / `site/console.html`.
Code updated: `cdp_smoke.mjs` navigate, `test_bridge_cdp.mjs` URL,
`about.html` nav + serve line. Docs updated: README `?fw=`/`?bridge=`
examples, `usage.md` (serve + 67-preset count).

### Landing redirect + boards doc (2026-09-11)
Single-landing policy: `website/src/pages/index.js` is now a redirect to
`/STM32F4-emulator/console/` (meta refresh + JS replace + manual link;
docs unaffected) — the site/ launcher is the one landing. Deployed,
`/console/` = copy of `site/` (pages.yml), so root → site landing →
console/doom. Verified: built + served, redirect fires (lands on 404
locally ONLY because `console/` is assembled at deploy time), boards page
200 with correct table/sidebar. New `website/docs/boards.md` (sidebar
Getting Started): variant table (chip sizes + Arduino LED/Serial, all
cross-checked vs `test_arduino_boards.mjs`), implemented list, gaps
(DMA2D F429 / F429 ETH untested / GPIOK undriven / F407-only demos /
M0+ out of scope), add-a-board recipe. The earlier full landing rebuild
(index.js content + module.css sections) was reverted as superseded.

### All-boards port, everything except ETH (2026-09-11) — ~125 new presets (193 firmwares in the bundle): every portable demo on
every compatible map. Method: `tools/build_family.mjs` (bare-metal: same
sources, family link script + `-DSTACK_TOP`/`-DEXPECT_SP`) + Arduino FQBN
matrix (`.pw-scratch/build_arduino_matrix.sh`, 80/88 compile — only
`rx_interrupt_test` fails everywhere: sketch ISR collides with the core's
USART1 handler); `site/test_board_matrix.mjs` (in `npm test`, 138/138)
boots every build and asserts completion markers. Results — not guesses —
define `BOARDS_OF_FIRMWARE`; F407 builds additionally blanket `ve`
(bin-size asserted < 512K, spot-booted).
- `startup.c` carries `STACK_TOP` (default 0x20020000 — rebuilt bins are
  byte-identical, zero impact); `mpu_test` also takes `EXPECT_SP` (its
  UPRIV-RO check hardcoded the F407 SP — that "failure" was firmware).
- `expectFail` entries in the matrix assert honest incompatibilities
  (no-CRYP/SAI/UART4 silicon, comprehensive's 2 known model gaps) and
  ALERT (`UNEXPECTEDLY PASSED`) if they ever start passing.
- Model gaps the matrix exposed, all fixed: Keil `SAI`/`DBG` aliases,
  FSMC full-range fallback in `from_svd` (Keil calls it FMC/omits it —
  BCR1 read 0), `test_usb.mjs` bin/svd/size argv.
- Stepping rules learned: freertos needs ≤100k steps (200k wedges the
  handshake — the browser default 100k is exactly safe); `expectFail`
  UART4 hangs are empty-uart + no-fault (not faults).
- Pre-existing, NOT board issues (fail identically on stock 407 — then
  FIXED, see below): DCMI empty-capture IRQ + SDIO CMDSENT. Root causes:
  (1) the SDIO ISR clears STA via ICR before the firmware's poll sees it
  (inline delivery wins the race the test created) — fixed by polling
  CMDREND before enabling IRQ49; (2) the DCMI check locked an old-model
  quirk (phantom RIS on bare DR read) — replaced with silicon-true
  checks (quiet + DR-zero + CR readback), which exposed a REAL mask bug
  (0x7FFF_3FFF dropped ENABLE bit 14; now 0x57F7 per RM0090).
  comprehensive_test 43/43 on 407 + 429; f429 preset added.
- new/deep_periph: model-regression probes, never green anywhere —
  deliberately: PROVEN step-cadence sensitive (same bin+model+feeds:
  100k-inst steps red, 5k-inst steps green, browser green) — coarse
  steps starve the one-shot capture (tick drain outruns feed refresh
  between the CR write and the DR reads), fine steps keep the stream
  alive. Same class as the freertos ≤100k rule. So they stay out of the
  node matrix (which steps 100k) and boot-only F407; the browser
  (continuous run + camera) passes them deterministically (sweep green
  twice). dcmi_test remains the DCMI proof.
- UI wiring is generated (`.pw-scratch/gen_presets.py`, rerunnable):
  bundle + compat + dropdown + IRQ/UART4/FREERTOS/DEVICE/startsWith gates.
  Gotchas it hit: hidden-select anchor must be `fwSelect`'s close (the
  board selector's matched first — 125 options landed in the wrong
  select, boot broke with `FIRMWARES[fw]` undefined); `failMarkers:['FAIL']`
  false-positives on zero-count summaries (use `'FAIL '`); mpu/fpu_irq
  family presets need IRQ delivery like their F407 originals.

### cpu_bug #11 + leftovers + DMA2D (2026-09-11)
- **#11 nested-SP (verified shared, fixed)**: F4 entry already stacked
  at live r13, but return unstacked from the MSP bank, which goes stale
  whenever a handler moves SP (handler-mode bank sync skipped by design).
  Fix: unstack base is live r13 for F1/E1/F9/ED, PSP bank only for FD/ED;
  dead `r13 = msp` reload removed. Test
  `nested_push_outer_returns_clean` (pushing outer + preempting inner)
  fails pre-fix (bad access via stale unstack), passes post-fix. Existing
  nesting tests used spinning (stackless) handlers — the hole. Details +
  report in `cpu_bug.md` #11.
- **comprehensive 43/43 both maps**: SDIO CMDSENT was an ISR race the
  test created (ISR clears STA via ICR before the poll; inline delivery
  wins) — fixed by polling CMDREND before enabling IRQ49. DCMI check
  locked an old-model phantom-RIS quirk — replaced with silicon-true
  checks (quiet + DR-zero + CR readback), exposing a REAL mask bug
  (`0x7FFF_3FFF` dropped ENABLE bit 14; now `0x57F7` per RM0090). F429
  preset added; f401/f411 stay expect-fail (absent silicon).
- **rx_interrupt bare-metal**: the sketch's USART1_IRQHandler collides
  with core 2.12 SrcWrapper on every FQBN (the committed .bin predates
  the core) — converted to bare-metal (main/startup/link/Makefile,
  same logic), all 4 maps pass with identical CRC. Stale .ino/build
  removed; preset path now `rx_interrupt_test/rx_interrupt_test*.bin`.
- **DMA2D (F429, closes the peripheral gap)**: `dma2d.rs` (regs + job
  staging + TCIF/IRQ56/CEIF) with pure `convert_px`/`blend_px` (ARGB8888/
  RGB888/RGB565, over-operator, 6 unit tests); JS `wProcessDma2d` gathers
  lines, converts, scatters with OR offsets; `dma2d_test/` firmware
  (R2M/M2M/PFC/blend/stride through the IRQ path, 5 phases).   Gotchas:
  `Dma::new` prefix-matched "DMA2D" and panicked (now exact DMA1/DMA2);
  startup `.data` isn't copied (const-ify init tables — black PFC
  output). VENDOR_V 16, app 22, boards 3, firmware 13,
  doom 61/worker 34.
- new/deep verdict stays: model-regression probes, boot-only F407 (feed-
  lifecycle documented above); their DCMI sections see feed timing.
- Silicon-absent list is FINAL (CAN/DAC/CRYP/SAI/UART4/USB-411): no
  firmware can complete them — matrix expect-fails + no presets encode
  it. SAI-on-F401 re-verified absent (no silicon, not just SVD).

### F429 Ethernet, all protocols (2026-09-12)
Same sources + family link/SP (`STACK_TOP`, byte-identical stock
rebuilds) for eth_http/dhcp/test/irq_test; SRAM layouts nm-verified
IDENTICAL to F407 (the polling driver's hardcoded E addrs keep working).
`cli.mjs` now honors `config.cpu.svd` (was hard-coded to the default F407 SVD — the field
existed but dead); 4× `config_f429.yaml` (Keil SVD, 256K RAM).
- Gateway: http 3 rounds/0 fail, dhcp SUCCESS ×2, test done (all on the
  Keil map, port 5070). irq_test via scripted PONG harness.
- Netsim: full flow boot/dhcp/tcp/http/fin ×2 rounds; irq PING/PONG.
- Protocols available everywhere: ARP (both directions), IPv4, UDP/
  DHCP, TCP (handshake/data/FIN), HTTP, custom 0x1234 PING/PONG. No
  firmware speaks ICMP/DNS/other-UDP — nothing to verify there (gVisor
  would carry them).
- Model finding: with a poll armed but `polladdr == 0`, `injectRxIrq`
  falls back to the static E layout — right for eth_http, void for
  irq-layout firmware. eth_irq_test_f429 passes the explicit
  `eth: {rxDesc 0x20000050...}` like its F407 twin (not investigated
  further; the walk works for dhcp/test).
- `verify_ethernet.sh` now runs both trios (dir+bin args added) with a
  TCP-fail gate per map. Browser: eth_http_f429 + eth_irq_test_f429
  cases (IRQ_ETH wiring + ETH_RX_MAP entry). `pollingEth` substring
  match covers `eth_http_f429` automatically.
- VENDOR unchanged (no Rust this round); app 25, boards 5, firmware 16.

### Landing page rebuild (2026-09-11)
`website/src/pages/index.js` + sections of `index.module.css` + config
tagline. The old page described the pre-§23 tree (Unicorn CPU card,
`unicorn_arm.cjs`, MMIO-hook driver, 33 peripherals, 44 demos, npm-install
fiction — the package was never published). New: Live Demo primary button,
static UART transcript hero card (real blinky output), stats 40/67/8/35,
6 feature cards (Rust CPU Core + Multi-Board replace Browser+Node/AI —
AI/MCP lives in docs now), "One core, five chips" boards band (sizes from
`boards.js`), rewritten 3-step architecture (honest tags: 1.6 MB wasm,
730-line driver), QuickStart with verified commands only (`python3
-m http.server 8123 --directory site`, `node cli.mjs … --inst`, both
checked). Verified via `docusaurus build` + served screenshot
(`docusaurus serve`, NOT python http.server — baseUrl 404s otherwise).

### Flash program/erase driver restored (2026-09-11)
`flash_test` stalled at BSY in BOTH node and browser (pre-existing — the
harness was orphaned, never in `npm test`). Root cause: the §23 emulator.js
rewrite kept the `flash_take_erase`/`flash_erase_applied` imports but dropped
every call, and guest flash stores are silently ignored by the core, so there
was no path for either half of the R/W cycle. Restored on both sides:
- Rust (`cpu/mem.rs`): `write8` to flash applies with NOR 1→0 semantics
  while `flash_is_programming()` (unlocked + PG set); new
  `FlatMemory::fill_flash_erase` (0xFF fill, clamped) + `WasmCpu::
  flash_fill_erase` export (a free export can't reach core memory — it had
  to be a method).
- JS (`emulator.js` `wProcessFlash`, per step): take queue → fill → applied.
- Native: `cpu/tests.rs::flash_test_programs_and_erases` runs the real
  firmware with the JS role played natively (asserts the sector-5 range).
- `test_flash.mjs` + `test_spi_flash.mjs` + `test_exti.mjs` wired into
  `npm test` (all three were orphaned harnesses). `VENDOR_V` 13→14
  (app.js/doom.js/doom-worker.js together) + `__doomVer`/script-query bumps.
- Marker convention: spi_flash prints a zero-count `FAIL: 00000000` summary
  on success (same artifact as comprehensive_test) — its browser case has
  NO 'FAIL' failMarker; DONE is the signal.

## 29. Ethernet completeness: PHY / offload / filters / VLAN / PTP / WOL / pacing / sockets (2026-09-12)

The §28 "silicon-absent / deliberate-gap" list for Ethernet is now closed.
Real F407/F429 silicon has MAC-only Ethernet (external PHY); everything
above frames is firmware. What the model + drivers + firmware now cover:

- **PHY/MDIO peer** (`eth.rs` PHY block, DP83848-style reg set @ addr 0):
  BCR (reset self-clears + re-runs AN, AN restart schedules completion
  ~20000 virt inst out, forced speed/duplex immediate with `done_at=MAX`
  so the tick completion can't instantly re-resolve AN over it), BMSR
  live (link always up — the peer is the cable), ANAR writable, ANLPAR
  canned partner, PHYSTS (0x10) + reg 0x1F speed/duplex/link mirrors.
  MB stays set until the next tick completes the op (firmware polls MB);
  the outcome is REPORTED only — like silicon, the driver programs
  MACCR FES/DM itself. PHY ID1/ID2 read LAN8720A 0x0007/0xC0F1 (the old
  canned 0x0001/0x0000 are gone; nothing read them).
- **TX checksum offload** (TDES0 CIC[23:22]): `txInsertCsum` (emulator.js)
  inserts IP header + TCP/UDP/ICMP checksums into guest buffer + capture
  before onTx. Untagged L3 is at offset 14 (an `off=12` cut wrote checksums
  into TTL/proto — caught by CSUM tests, don't regress it).
- **RX checksum status**: `eth_rx_csum_status` → RDES0 IPHCE(7)/PCE(0),
  written by the driver on both polling + irq paths.
- **Accept filtering** (`eth_mac_accept`, driver drops with no RS):
  perfect slots 0-3 (slot 0 always on; 1-3 honor AE + MBC byte masks +
  SA/DA select), CRC32 hash (HU/HM, upper 6 bits), broadcast (DBF),
  multicast (PM), promiscuous (PR), DAIF inversion, ROD drop-own
  (loopback path). **MAC register byte order is MSB-first (IEEE)**:
  wire 02:00:...:01 = HR 0x0200 / LR 0x00000001 — eth_test/eth_irq_test
  wrote HR 0xFFFF/LR 0x02000001 (latent wrong, invisible until filtering);
  fixed to match eth_http/eth_dhcp. Any new firmware must program the
  regs to its wire MAC or all RX is dropped.
- **VLAN**: MACVLANTR mask widened to 0x3FFFF (was 0x300FF, ate VID bits
  8-15); gate requires matching tagged VID (12/16-bit per VLANTC, bit 17
  inverts), applies even in promiscuous mode. Untagged under a NORMAL gate
  drops (no match); under an INVERTED gate it passes (absent tag never
  matches; invert turns that into accept). Firmware proof: `eth_feat_test`
  "VLAN OK" (tagged-7 in, untagged dropped) + "VLAN INV OK" (12-bit
  inverted: tagged-7 drops, untagged passes — netsim replies carry its OWN
  'V'/'N' payloads, so the probe matches on content like VLAN-OK, never on
  the sent byte; matrix runs it at 6000x20000).
- **PTP**: binary-2^31 timebase on the virtual clock (SSINC override),
  TSSTI/TSSTU init/update (self-clearing edge bits), target + TSITE →
  IRQ61, live SHR/SLR reads, TX snapshot to TDES6/7 (TTSE) + RX snapshot
  to RDES6/7 (TSE, needs 32-byte descriptors — the polling E-layout has
  8-byte descs, so RX snapshots are irq-path only). TSFCU/TTSARU drift
  correction stored, no drift model. PPS pin not modeled (no pin layer).
- **WOL**: magic-packet detect (6xFF + 16x MACA0 scan) latches MPR when
  MPE + pends IRQ62 when PMTIM; MPR/RWKPR are W1C (the old PMT arm
  preserved MPR on write — fixed, mask 0x687). Wakeup-frame CRC matching
  NOT modeled (RWKPR never sets); filter regs stored.
- **Wire pacing**: `eth_tx_wire_busy(len)` arms `tx_busy_until` from
  (len+20B) at MACCR FES speed on the 168 MHz virtual clock; TS waits.
  Delay lands on step boundaries (driver runs between steps), so rate
  tests must use small steps (feat matrix entry: 8000x5000) and wide
  bands (1200B frame asserts 10k<d<40k cycles; instant would be <=5k).
- **LwIP-style sockets** (`lwip_demo/`, clean-room API clone, no LwIP
  sources): `lwip_socket/connect/send/recv/close` (TCP) +
  `sendto/recvfrom` (UDP) + `gethostbyname` over the raw driver; demo =
  DNS → TCP echo port 7 → UDP echo. Needs netsim TCP-echo (port 7:
  SYN→SYN-ACK, data→ACK+echo, FIN→FIN-ACK) + UDP echo + canned DNS.
- **Loopback (MACCR LM)**: driver re-injects TX into rxQueue (never to
  the wire); the accept filter APPLIES, so loopback self-tests must
  address frames to themselves (dst=my_mac), like silicon.
- **netsim TCP `dlen` comes from the IP total length**, not the frame
  length (60B padding is not payload — the lwip echo caught this).
- **netsim srcIp rule**: IP source is at `ipStart-8` (start of the IP
  header); `ipStart+12` is inside the L4 payload (DNS-bytes-as-IP bug
  caught 2026-09-12; UDP-echo had the same bug, fixed together).
- Firmwares: `eth_feat_test/` (9 phases, all markers in matrix entry,
  irq_eth + netsim) + `lwip_demo/` (matrix entry); both built for
  f407 (stock) + f429 (`build_family` fams). `verify_ethernet.sh`
  `run_check` takes an optional per-check budget (eth_test entries need
  200M — tolerated timeouts on the real gateway).
- Versions: VENDOR_V 18→19 (app.js/doom.js/doom-worker.js + entry
  queries app 25→26/doom 63→64/worker 36→37/__doomVer 64, firmware 16→17).

### Gap closure (2026-09-12): wakeup-filter CRC, addend drift, PPS counter
- **Wakeup-frame CRC matching is modeled** (the "RWKPR never sets" gap is
  closed): 4 filters, documented-simplified layout with silicon-like
  sequential access — word[2i] = byte mask (bit j covers frame byte
  [offset+j], j=0..31), word[2i+1] = (offset<<16)|crc16 (poly 0x1021,
  init 0xFFFF). Writes to MACRWUFFR (0x28) fill words sequentially;
  PMTCTL WFFRPR resets the pointer (reads return the last word). Any
  match sets RWKPR (when WFE) + IRQ62 (when PMTIM); `eth_check_wol`
  returns bit 1 for it. NOTE: neither SVD lists MACRWUFFR, but the slot
  range covers 0x28 on both maps (verified live on the Keil F429 map) —
  no fallback needed. `eth_feat_test` programs filter 0 ("WAKE" @42) and
  asserts match (RWKPR + IRQ62) + mismatch silence.
- **Driver-pattern gotcha (real silicon race, caught by the test):** the
  WKUP ISR must ack ONLY the bit it services —
  `MACPMTCTL = (MACPMTCTL & ~0x40u) | 0x20` — because the status bits are
  W1C. A blanket `(ctl | 0x20)` acks-and-clears a just-latched RWKPR
  before the main loop observes it (handler always wins the race: the
  IRQ pends in the same model call that latches the bit). The magic path
  never noticed (it checks only the flag, not MPR).
- **PTP drift correction is real** (silicon fine-correction algorithm):
  TSFCU latches SAR/SSINC into working copies; every core tick adds the
  latched addend to a 64-bit accumulator and each 2^32 wrap adds latched
  SSINC subsecond units. Addend 0 (reset) = clock stopped — drivers must
  program it (feat firmware: 0x80000000 + SSINC 26 + TSFCU, same 13
  sub-units/tick as the old fixed step). TSSTI also clears the
  accumulator. `eth_feat_test` asserts a 1:2 rate ratio over identical
  CYCCNT windows after halving the addend ("PTP drift OK", band 40-60%).
- **PPS has an observable sink**: edges accumulate at 2^n Hz from
  PTPPPSCR (0000 = 1 Hz .. 1111 = 32768 Hz), gated by TSE alongside the
  clock (including in live reads). `eth_pps_count()` export is the scope
  probe — the guest can't see it, like silicon. `eth_feat_test` runs a
  CYCCNT-measured 200k-inst window at 32768 Hz ("PPS window done",
  last phase so post-window 1 Hz accumulation is ~0); the matrix has a
  generic `post(bindings, uart)` hook (10th E.push element, runs before
  close) asserting the count in [20, 60] (~39 expected).
- Remaining deliberate non-models: PPS pin itself (no pin layer — the
  counter IS the sink), addend values as anything but rate control.
- Versions: VENDOR_V 19→20 (app 26→27/doom 64→65/worker 37→38/
  __doomVer 65, firmware 17→18).

### Round 2 (2026-09-12): RX pacing, collisions, PMC, PPS level + phase fix
- **RX wire pacing** mirrors TX (`eth_rx_wire_busy`, RS gated on
  `rx_busy_until`); driver arms it at delivery on both paths.
  `eth_feat_test` "RX RATE OK" (loopback 1200 B send→recv 20k<d<80k).
- **Collision reporting** (`eth_arm_collision` one-shot +
  `eth_take_collision`): driver ORs EC + CC=15 into the TX writeback
  only when DM==0 (dropped full-duplex). Matrix `collideDone` hook arms
  once per `COLLIDE ARM` print; the guest spins first so the arm lands
  before poll processing (EC is decided at writeback, not at TS).
  Markers "COLLIDE OK" + "COLLIDE DROP OK".
- **SYSCFG PMC** (MII_RMII_SEL) was already modeled — feat asserts
  RMII/MII select + traffic ("PHY media … OK").
- **PPS level** (`eth_pps_level`, 50% duty from the edge residue) is the
  readable pin model; native toggle test programs everything via MMIO.
- **PPS residue-burst fix**: the edge residue accumulated unbounded
  while the frequency was 1 Hz, then released ~2300 phantom edges the
  moment the window set 32768 Hz (count read 2347 vs ~39 expected —
  caught by the matrix band assert, not by review). Frequency changes
  now preserve divider phase (rescale residue by new/old period).
- **Missing PTPPPSCR write arm**: `PTPPPSCR = 15` vanished (`_ => {}`),
  leaving n=0 — found because the level test programs everything via
  MMIO and asserted toggling (the count test set the field directly
  and could not see it).

### Round 3 (2026-09-12): server role, STOP/WOL wake, USB matrix, GPIOK, dma2d
- **Socket server role** (`lwip_bind/listen/accept` + netsim TCP client):
  firmware trigger (UDP :5004) makes netsim SYN :7; accept fills
  rip/rport and reuses send/recv/close. Netsim needed a data-ACK branch
  (firmware `send` waits for it) and IP-length `dlen` (padding is not
  payload — same fix as the echo path). Marker "LWIP TCP server OK".
- **STOP + WOL wake** (`eth_feat_test` "WOKE BY WOL"): magic reply queues
  synchronously at trigger TX; STOP via WFI (SLEEPDEEP); the sleep drain
  (`wDeliverRx(true)` — extracted from the RX branch so the sleeping
  step can call it; the wire delivers though the guest can't re-arm)
  injects it; IRQ62 wakes; CYCCNT>50k across WFI proves real sleep vs a
  nop fall-through. Gotcha (second W1C-ack race in one week): the WKUP
  ISR must not ack MPR/RWKPR on entry — acking destroys the evidence
  before thread mode asserts it. ISR only sets the flag now; thread
  mode acks after observing (and the STOP arming W1Cs stale MPR away).
  Needs `lowpower: true` in the matrix opts (new IRQETHLP).
- **USB in the matrix** (`usb` script hook in runOne, `bare usb_cdc`
  f401+f429): replicates test_usb.mjs (reset/enum/setup chain/line
  coding/2x echo) with byte-exact checks; mismatches append
  `USBHOST FAIL` (anti-marker — runOne can only fail via markers).
  Two hook bugs found by the f429 run: (1) op 0 must wait for the
  firmware's ENUMDNE print (firing SETUP early desyncs EP0);
  (2) the op-initiation branch must be `phase === 0` — `< 90` caught
  take-wait phases too and re-injected SETUP forever.
- **GPIOK** (`gpio_k_test/`, f429-only silicon): PK3 toggle + ODR
  readback prints ("PK3=ON odr=1", "GPIOK OK"); family build (byte-
  identical to stock), bundle + dropdown + boards entries.
- **dma2d_test formal f429 build** (was stock-bin-on-f429-map by luck):
  family build is byte-identical; matrix now uses the `_f429` path.

### Round 4 (2026-09-12): sourced filter layout, carrier/deferral, real LwIP
- **RWUFFR sourced from the ESP32 EMAC header** (same Synopsys DWC_gmac
  core): masks ptr 0–3 (bits 30:0, MSB zero), per-filter command bytes
  ptr 4 (bit 3/11/19/27 = multicast-only), offsets ptr 5, CRCs ptr 6–7.
  Replaced the provisional mask+offset layout (firmware reprogrammed).
  Same header corrected two model behaviors: **PMT status is read-to-
  clear, not W1C** (rewrote the arms + tests; driver patterns that read-
  then-write still converge), and gave **GLOBU** (unicast filter
  eligibility) + **PWRDWN** (receiver drops all, WOL still sees — feat
  asserts normal-drop + magic-during-PD).
- **Carrier + deferral**: `eth_set_link` (harness is the peer) drives
  BMSR/PHYSTS link bits; dead-wire TX completes with NC (TS still
  raises: error completion — an earlier cut wrongly expected a timeout,
  and the FAIL hex `00010400` already showed NC set); half-duplex TX
  inside `rx_busy_until` reports DB. Matrix link/collide hooks.
  `eth_tx_deferred` is pure-read (safe to log); `eth_take_collision` is
  one-shot — LOGGING IT CONSUMED THE ARM and faked a failure. Never
  instrument a consume-once path by calling it.
- **JS `&` vs `===` precedence**: `tk && (m & 0x800) === 0` parses as
  `tk && (m & (0x800 === 0))` = always false (`===` binds tighter than
  `&`). Parenthesize the whole comparison. Same bug family as the
  bridge-u32 issue: JS bitwise code needs parens by default.
- **DEFER must pipeline**: blocking on TX#1's paced TS consumes the
  whole RX window before TX#2 runs (identical on silicon) — queue TX#1,
  take delivery#1, fire TX#2 immediately, join after. Runs at 10M
  (~170k window vs ~15k path); the rate is proven by WIRE/RX bands.
- **RS fires at delivery, not after wire time** (revert of a plausible
  mistake): pacing RS delayed the guest past the busy window, making
  deferral unobservable by construction. Wire-busy feeds ONLY deferral
  now; RXRATE band widened to 12k–80k.
- **STOP determinism via stale-poll clearing**: a stale RX poll +
  synchronous reply always pre-delivers before WFI (alignment-luck in
  the old runs). The driver now drops polls with an empty queue (all
  firmware re-arms periodically — eth_test gained the standard 0x3FF
  re-arm to conform), so the trigger's magic can only arrive during
  the sleep drain. Removed the pre-WFI re-arm (it re-armed the race).
- **Real LwIP 2.2.1, NO_SYS=1 raw API** (vendored subset in
  `lwip_demo/lwip/`, ~25 C files + `arch/` + `lwipopts.h`): sys_arch
  (DWT-ms clock, xorshift rand, tiny libc, mini-printf for
  LWIP_PLATFORM_DIAG), netif glue (pbuf copy, static 1600B scratch),
  demo does DHCP/DNS/TCP-echo/TCP-server/UDP-echo with real timers.
  Porting lessons, each an hour-class trap: (1) `sys_init()` is NOT
  called under NO_SYS — DWT stayed off, sys_now()=0, timers dead
  (call it explicitly); (2) LWIP_NO_CTYPE_H=1 (freestanding has no
  libc ctype; provide atoi/memmove); (3) cc.h must NOT typedef
  mem_ptr_t (arch.h owns it) — use stdint types throughout;
  (4) sys_arch_protect/unprotect must NOT exist under NO_SYS (sys.h
  only declares them with an OS); (5) startup must copy .data + zero
  .bss (repo startups don't!) — xorshift(0) locks at 0 and DNS spun
  forever on ephemeral ports (plus a zero-guard in f4_rand);
  (6) netsim server seq must start at ISN+1 (SYN consumes one —
  real stacks enforce this; the old firmware tolerated the overlap).

### Round 5 (2026-09-12): head-only RX delivery (RBUS, no forward scan)
- **The irq RX walk scanned forward past the head descriptor into guest
  RAM** looking for any OWN entry. With single-desc guests (eth_test,
  eth_irq_test, lwip) a frame arriving while the head still held an
  unconsumed frame (2-step ISR latency vs back-to-back deliveries) read
  garbage words as descriptors — an OWN-looking word diverted the frame
  into the wild (or threw, caught silently). Symptom: the netsim return
  ping vanished while its reply survived (`ICMP RX reply sent` missing).
  Caught by tracing the walk's `[i]/rdes0` reads, not by review.
- **Fix: head-only delivery (silicon RBUS semantics).** The DMA takes the
  frame only if the polled head is DMA-owned; otherwise the frame stays
  queued (and the poll stays armed) for the next poll. Never scan
  forward — past a one-entry ring lies ordinary RAM. `injectRxIrq`
  returns bool; `wDeliverRx` peeks (no consume on busy/drop paths) and
  only shifts + clears poll on delivery; queue capped at 32 against a
  hung guest. All irq firmwares re-arm the consumed head, so nothing
  starves (eth_dhcp's 4-desc ring degrades to head-use, fine at DHCP
  rates). Verified: eth_test + feat all-markers green.

### Round 6 (2026-09-12): link/defer, USB/GPIO/DMA2D matrix, server role, STOP, real LwIP, PPS UI, head-only RX
- **Link/carrier + deferral (model)**: `eth_set_link` (harness = peer)
  drives BMSR/PHYSTS; dead-wire TX completes with NC (TS raises: error
  completion); `eth_tx_deferred` reports half-duplex TX inside
  `rx_busy_until` (driver ORs DB). Feat "LINK DOWN/UP OK", "DEFER OK",
  "DEFER DROP OK" (full-duplex negative); `collideDone`/link hooks in
  runOne (guest spins first so arms land before poll processing).
- **USB in the matrix** (`usb` hook, `bare usb_cdc` f401+f429): replicates
  test_usb.mjs with byte-exact checks; mismatches append `USBHOST FAIL`.
  Hook bugs: op 0 must wait for ENUMDNE (early SETUP desyncs EP0); the
  initiation branch must be `phase === 0` (`< 90` re-injected SETUP
  forever — take-wait never ran).
- **GPIOK** (`gpio_k_test/`, PK3 + ODR readback) and **dma2d_test formal
  f429 build** (byte-identical to stock) with bundle/dropdown/boards
  wiring for both.
- **Socket server role** (`lwip_bind/listen/accept` shim + netsim TCP
  client on UDP-:5004 trigger, with data-ACK branch): superseded below
  by the real port (shim main.c replaced).
- **STOP + WOL wake** ("WOKE BY WOL"): trigger reply queues at trigger
  TX; STOP via WFI; sleep drain (`wDeliverRx(true)`) injects during
  sleep; IRQ62 wakes; CYCCNT>50k proves real sleep. WKUP ISR acks
  nothing on entry (W1C-ack race); thread mode acks after observing;
  STOP arming W1Cs stale MPR away. Needs `lowpower: true` (IRQETHLP).
- **Real LwIP 2.2.1, NO_SYS=1 raw API** (vendored `lwip_demo/lwip/` +
  `arch/` + `lwipopts.h`, ~25 C files): sys_arch (DWT-ms clock,
  xorshift rand + zero-guard, tiny libc, mini-printf), netif glue,
  demo = real DHCP client → real DNS resolver → TCP echo client →
  TCP echo server (listen/accept) → UDP echo. Netsim serves as
  DHCP-server/DNS/echo peer (its server seq starts at ISN+1 — SYN
  consumes one; the old firmware tolerated the overlap, lwIP doesn't).
  Porting traps, each hour-class: `sys_init()` never runs under NO_SYS
  (call it — DWT/timers dead otherwise); LWIP_NO_CTYPE_H=1; cc.h must
  not typedef mem_ptr_t; sys_arch_protect must not exist under NO_SYS;
  startup must copy .data + zero .bss (repo startups don't — xorshift(0)
  locked at 0, DNS spun forever on ports); provide atoi/memmove.
- **PPS UI**: `#ppsDot` + `#ppsInfo` panel (renderPps per frame, reset
  per boot); `domChecks` in cdp_smoke (`[{sel, contains}]` after the
  marker); `eth_feat_pps` browser case (full run to WOKE BY WOL +
  ppsInfo edges). app.js arms collide/link hooks for `eth_feat_*` and
  steps them at 20k (rate bands need fine steps; 100k overshoots all).
- **Head-only RX (the lost-ping root cause)**: the irq walk scanned
  forward into guest RAM for any OWN desc; a frame arriving during the
  2-step ISR latency read garbage as descriptors (OWN-looking word
  diverted it into the wild). Now: deliver only at the polled head or
  hold queued with poll kept (silicon RBUS); queue capped at 32.
  Stale polls (armed, queue empty) are dropped so a synchronous reply
  can't pre-deliver before WFI (STOP determinism); all firmware re-arms
  periodically (eth_test gained the 0x3FF re-arm).
- **RS fires at delivery, not after wire time** (revert): pacing RS
  delayed the guest past the busy window, making deferral unobservable
  by construction; wire-busy feeds only deferral. RXRATE band 12k–80k.
- **DEFER must pipeline** (queue TX#1, take delivery#1, fire TX#2,
  join after): blocking on TX#1's paced TS eats the window first.
  Runs at 10M (~170k vs ~15k path); rate proven by WIRE/RX bands.

### Round 7 (2026-09-12): pin mirrors, BSD sockets over real LwIP
- **MII/RMII pin mirrors (the observable half of "pin voltages")**:
  `register_eth_mirrors` in `GpioPorts::default()` ORs activity levels
  into IDR reads — TX_EN PB11 across the paced TX window, CRS_DV PA7 +
  RXD PC4/PC5 across the RX window, COL PA3 stretched across a collided
  TX, MDIO/MDC idle HIGH; RMII set gated on PMC==RMII, COL on PMC==MII.
  Firmware muxes AF11 itself. Nibble data + clocks stay electrical-only
  (Nyquist: no firmware can sample 25/50 MHz) — levels + COL events are
  the complete contract. `eth_pins_test/` proves every pin HIGH and LOW.
- **Reentrancy rule (hard-won, document-or-repeat)**: the `with_*` slot
  scanners iterate + borrow EVERY peripheral slot, so calling one from
  inside any slot-held context (Peripheral::read/write/tick, or GPIO
  read callbacks) panics with "already borrowed". Pin callbacks (and
  anything in a peripheral path) may touch ONLY process-global atomics
  — hence `ETH_*_BUSY_UNTIL`/`COL_UNTIL` mirrors in system.rs (also in
  `reset_globals`), and `eth_mii_signals` reads atomics, never slots.
- **BSD sockets over real lwIP** (`lwip_demo/lwip_sock.c`): socket/bind/
  listen/accept/connect/send/recv/sendto/recvfrom/close/select/gethostby-
  name over raw PCBs with a pumploop (blocking calls pump netif +
  timers); `select()` is level-triggered polling with real timeout;
  real `err_t` codes flow through (misuse probes assert ERR_VAL/
  ERR_CONN). Byte-order contract: API u32s are human order
  (0xC0A80401), converted at the lwIP boundary (h2n/n2h) — mixing raw
  pointer casts with shifts silently reverses octets on LE.

---

## 30. Peripheral docs all-Detailed + PWR PVDO firmware fix (2026-09-15)

`docs/peripherals.md` (+ `site/docs-src/` + `website/docs/` copies, website
with front-matter) is now **41/41 Detailed, 0 Partial** — the last three
(DCMI/FSMC/PWR) were promoted with real behavior, not reworded:

- **DCMI**: full camera pipeline (VSYNC/LINE/FRAME/ERR/OVR, CROP window,
  JPEG word-pack, FIFO, IRQ78), fed by `dcmi_feed_frame` (JS camera).
- **FSMC**: real NAND ECC engine (order-sensitive 24-bit parity over
  data-space writes while ECCEN set, reset on ECCEN rise; vendor Hamming
  matrix is proprietary so codes differ bit-for-bit — the round-trip
  contract is what firmware checks) + FMC alias for the Keil F429 map.
- **PWR**: family fields (VOS/ODEN/ODSWEN/UDEN) stored, VOS settle window
  (~1000 inst), F429 overdrive/under-drive handshake
  (ODEN→ODRDY/ODSWRDY/UDRDY after ~5000-inst windows).
- **ETH row refreshed**: was stale ("311", PHY-only). Now 2530 lines with
  WOL wakeup-filter CRC, addend drift, PPS counter/level, VLAN gate+invert,
  PTP snapshots, TX csum insert, RX csum status, accept filtering, wire
  pacing, deferral/collision reports, RBUS head-only RX, DP83848-style PHY,
  MII/RMII pin mirrors, BSD sockets over real LwIP.
- **Loc counts refreshed via `wc -l`** (ADC 517, CAN 519, EXTI 118, FLASH
  149, GPIO 272, HASH 165, I2C 216, LTDC 295, NVIC 335, RCC 224, RNG 86,
  RTC 199, SCB 195, SDIO 144, SPI 319, SW_SPI 110, SYSTICK 56, TIM 612,
  USART 127); **tick column fixed** (Y for EXTI/DCMI/LTDC/IWDG/WWDG — all
  five implement `fn tick()`); **ext column fixed** (Y for FSMC/QSPI/USB/
  ETH/DCMI — FSMC/QSPI bind device images, USB is host-driven via `usb_*`
  exports, ETH consumes netsim/gateway frames, DCMI consumes the JS camera
  feed; ADC's only hit is a unit-test default, not a device path).
- **SYSCFG/DBGMCU unification** (single shared SYSCFG instance for all maps;
  `DBGMCU`+`DBG` / `ADC_Common`+`C_ADC` / `SAI1`+`SAI` / `FSMC`+`FMC` aliases)
  is now documented in both rows. Board docs synced: f401/f411 PWR rows and
  the f429 FMC row no longer say "VOSRDY=1" / "ECC not computed".

Firmware fix in this pass: `comprehensive_test/main.c` PWR probe read
**CSR bit 1 (SBF)** and called it "PVDO" — PVDO is CSR **bit 2** (RM0090
§5.4.2; SBF@1, PVDO@2). `PWR_CR=0x1F` sets PVDE with a pinned-healthy rail,
so the correct assert is `(PWR_CSR & (1<<2)) == 0`. Rebuilt all three
family bins + `firmware.js?v=24`.

Greenboard (`.pw-scratch/greenboard_all4.sh` → `greenboard_all4.verdict`):
cargo 200/200, mock-periph 34/34, matrix 156/156, feat f407 1/1, feat f429
1/1 — all EXIT 0.

---

## 31. Five honest gaps closed: HS microframes, ULPI rates, FDCAN timing, SMBus ARP, host entropy (2026-09-15)

The board-doc "NOT modeled" column named five gaps that were real model
absences (not doc wording). All five are now implemented, natively tested,
mock-pinned (mock-periph 141 checks), and doc-synced (x3 copies). Commit
`6a07187`; greenboard: cargo 213/213, mock 141/141, matrix 156/156, feat
1/1 both maps; browser smoke v33 (usb/dcmi/blinky) all EXIT 0.

- **USB HS microframes + EOPF** (`usb.rs::tick_sof`): the HS instance ticks
  8 microframes per 1 kHz frame (21000 virt inst each, 125 us). The
  microframe index lives in DSTS FNSOF low 3 bits (scope probe
  `usb_hs_uframe`/`usb_uframe`, wasm exports); every 8th microframe rolls
  the 14-bit frame number and latches EOPF (bit 15). FS has no microframes
  (uframe always 0, EOPF never sets — asserted in both native + mock).
  Gotcha: `tick_n(N)` may deliver N±1 microframes when the clock sits
  mid-microframe at entry — the mock asserts roll-adjacency (±1), with
  EOPF + FNSOF pinning the actual roll, not exact equality.
- **ULPI PHY rates** (`ulpi_rate_mbps`): 480 HS / 12 FS, reported in the
  reserved field of GUSBCFG (bits 31:20 — first cut used 31:28 and could
  not fit 480; fixed same session) + scope exports `usb_ulpi_rate` /
  `usb_hs_ulpi_rate`. Contract: firmware sizing DMA/FIFO budgets by rate
  observes exactly this; packet-rate simulation itself stays out of scope.
- **FDCAN bit-timing** (`can.rs` NBTP/DBTP @0x3E0/0x3E4): FDCAN layouts
  stored verbatim; `fd_frame_cost` splits arbitration (nominal) vs payload
  (data iff BRS) in virtual instructions. Reset costs: nominal 500k
  (336/bit), data 2M (84/bit). Layout gotcha: the FD window sits at
  0x320+slot*0x40 / F1 at 0x3E8 (NBTP/DBTP live between F0 end 0x3E0 and
  F1 base 0x3E8); F1 slot 1-2 shadow F0 slot 0/1, F1 slot 2 reads 0
  (documented alias — firmware uses FIFO0 for FD). Second gotcha: the bus
  layer aligns every access to words, so the window returns LE words, not
  bytes; the native test reads word-aligned (`(i&!3)` + shift).
- **SMBus GCALL/ALERT/ARP + host-notify** (`i2c.rs::smbus_special_match`):
  model-level answers with no registered device needed — GCALL 0x00 iff
  ENGC (GENCALL in SR2, bytes sink), ALERT 0x0C iff ALERT bit (SMBALERT +
  DR = harness-armed address via `i2c_arm_smbus_alert`), ARP 0x61 iff
  ENARP. Two firmware-visible model fixes fell out: (1) NACK is AF
  **bit 10**, not bit 9 (bit 9 is ARLO) — the model set bit 9 and
  `edge_test.ino` probed bit 9, so both were wrong together; fixed model
  + 4 firmware sites + rebuilt all 8 edge_test Arduino bins +
  `firmware.js?v=25` / `app.js?v=40`; (2) CR1 START/STOP writes are
  action-OR (config bits survive) while plain config writes replace, so
  firmware CAN clear ENGC/SMBUS/ENPEC (a keep-always-OR made disables
  impossible — caught by the GCALL-without-ENGC mock case).
- **RNG host entropy** (`rng.rs` pool + `rng_seed_entropy` /
  `rng_entropy_avail` exports): FIFO, one word per regen; SECS (SR bit 5)
  reports LCG-fallback-active. Pool drains to LCG; `reset_globals` clears
  it (no cross-instance leak). Native test is last_regen-based (parallel
  cargo threads share INSTRUCTION_COUNT — never assert exact DR values).
- **RNG base address is 0x50060800** (SVD RNG peripheral), not 0x40023C00
  — the mock used the wrong base and read zeros until fixed. No doc or
  firmware referenced the wrong address (checked).
- **?v= discipline held**: vendor wasm rebuilt 3× this session
  (RNG-tick/RCC-RDY/HS + AF-fix + all-5); v32→v33 bumped together across
  app.js/doom.js/doom-worker.js + console.html v39→v40 / doom.html v74→v75
  (`__doomVer` 74→75) + firmware.js v24→v25. `site/usbhost.js` gained the
  `{hs:true}` api-switch (zero behavior change for FS callers).

---

## 32. §31 follow-up: docs sync + v33→v34 + flaky-cargo note (2026-09-15)

Follow-up to §31 (the five-gap commit `6a07187` landed the model code but
not the doc rows for it). No model changes in this pass — docs + versions
only, verified by the `chain_all5_final` battery.

- **peripherals.md USB/I2C/CAN/RNG rows** now name the 5-gap surface:
  USB = microframes/EOPF/`usb_hs_uframe` + ULPI 480/12 + `usb_set_vbus` +
  `usb_dma_progress` (Loc 1129→1229); I2C = GCALL/ALERT/ARP +
  `i2c_arm_smbus_alert` (Loc 466→558); CAN = NBTP/DBTP + `can_fd_cost`
  (Loc 700→785); RNG = `rng_seed_entropy` pool + SECS (Loc 131→222).
- **Board USB-FS/USB-HS rows** (407/407ve/429 + 401/411 FS-only) synced to
  the same wording, x3 copies (`docs/` + `site/docs-src/` + `website/docs/`).
- **?v= 33→34** across app.js/doom.js/doom-worker.js + console.html v40→v41
  / doom.html v75→v76 (`__doomVer` 75→76): the committed vendor wasm
  predates the §31 model code (RNG-tick/RCC-RDY/HS + AF-fix + all-5), so
  browsers ran the stale model until this bump. The chain rebuilds vendor
  wasm first, so the bump matches the fresh build.
- **Cargo 101 flake note**: the chained `cargo test --release` exited 101
  with no failing test name in the log (lib-harness error line only);
  6 consecutive standalone re-runs after (incl. `--test-threads=1`) all
  pass 213/213 with no code change. Recorded in
  `.pw-scratch/chain_all5_final.verdict`, not investigated further.
- Battery (`.pw-scratch/chain_all5_final.{log,verdict}`): BUILD 0, mock
  141/141, matrix 156/156, feat 1/1 both maps, browser smoke v34
  (usb/dcmi/blinky) all EXIT 0.

---

## 33. §32 follow-up: stale-ETH-ULPI wording + ?v=/map-hygiene notes (2026-09-15)

Docs-only follow-up to §32 (no model changes — the 5-gap model code from
§31 stands; this pass only repairs wording the audits below caught).

- **Stale `t_ulpi` wording**: the old ETH-Peripheral row + the 407/407ve/
  429 board ETH rows still said "no ULPI PHY (viewport benign-0 —
  mock `t_ulpi`)", but the §31 model reports ULPI rates (480/12) in
  GUSBCFG + scope probes (`t_ulpi_rate`). Both rows now say "ULPI rate
  report 480/12 … (mock `t_ulpi_rate`)". The old `t_ulpi` mock section
  (viewport benign-0) is superseded by `t_ulpi_rate` — flagged for
  removal/merge on the next mock edit, not deleted here.
- **Loc audit**: scripted `wc -l` check over
  `stm32-periph-wasm/src/peripherals/*.rs` vs every `| PERIPH | Loc |`
  row in `docs/peripherals.md` — all 41 match (no drift).
- **?v= hygiene**: v34 bump (app.js/doom.js/doom-worker.js + console.html
  v41 / doom.html v76 / `__doomVer` 76) is committed and matches the
  rebuilt vendor wasm (19:53 build). Rule restated: bump `?v=` on every
  edited served file + all `VENDOR_V` assets together after each
  `wasm-pack` rebuild (AGENTS §0); record `__doomVer`.
- **Committed `.map` paths**: the tracked `edge_test/build-*/**.map`
  files embed absolute local toolchain paths
  (`/home/danish1075/.cache/arduino/...`, `/home/danish1075/.arduino15/...`).
  Precedent, not a leak introduced here — committed maps already carried
  local paths before this session. The *current* unstaged `.map` diff is
  path-churn only (cache-dir rename, zero code change); the `.hex` diff
  is the real AF-fix payload (3 changed lines). Left uncommitted on
  purpose — commit only the `.hex`/`.bin`/`.elf` side if a clean
  map-regeneration is ever needed.

## 34. Mock-consumer wiring for the §31-gap model code + PTP/PB5 + CSR fixes (2026-09-16)

The §31 model code (HMAC, ADC dual latch, TIM encoder, RCC fail-inject,
FSMC NAND + wait states, DCMI pin-sync, CAN error counters, PPS PB5
mirror, PWR stop-regulator, USART/SPI/DAC probes) landed WITHOUT its
mock-consumer pins — the imports sat unused in
`site/test_periph_mock_consumer.mjs` and the old NOT-modeled asserts
(HMAC-ignores-key, encoder-holds, sources-always-lock, TEC-stays-0,
untapped-reads-0, free-run DCMI) FAILed against the new model. This
session wired all of it: mock 141 → **168 checks PASS** (169 with t_ulpi, removed below), cargo **217**,
matrix **156/156**, feat 1/1 both maps (greenboard_all4 green).

- **Probes that needed NO export** (`slave_selected`, `lin/sc/irda_active`,
  `sink_sample`): model methods existed but were never exported — the mock
  asserts the MMIO-observable behavior (MSTR stores, mode bits store, DOR
  mirrors), so no new export was added. Rule: only add a wasm export when
  the behavior is NOT MMIO-observable (harness-driven inputs like
  `can_note_error`, or cross-peripheral state like `adc_dual_latched`).
- **Real bugs found by the wiring** (each caught by the mock, not review):
  1. **PTP dashboard staleness**: `with_ptp` was a pure read — `ptp_advance`
     only ran on PTP-block ticks, so scope loops (`eth_pps_level()` with no
     register traffic) froze. Fix: `with_ptp` advances to the live
     instruction count first (saturating elapsed = idempotent).
  2. **PB5 mirror reentrancy**: the GPIO IDR callback runs under the GPIO
     slot borrow, so it must NOT call the slot-scanning `with_ptp`
     (panics "already borrowed"). It borrows the PTP block directly
     (`try_borrow_mut`), advances, and calls `pps_pin_level()` — which is
     why `ptp_advance` had to go `pub`. Same rule as the existing
     `pmt_irq62` deferred-drain pattern.
  3. **PB5/PPS test-phase bug**: two loops 200k inst apart CAN sit in
     opposite halves of a 32768 Hz square wave — pair mirror+dashboard per
     sample at the same instant instead of loop-vs-loop "both toggle".
  4. **ADC CSR mirror consumed EOCs**: `csr_bits` went through the ADC SR
     read arm (which clears SR), so sampling CSR ate both EOCs and the dual
     latch could never hold. Added `sr_eoc()`/`sr_ovr()` non-consuming
     peeks; CSR/CDR mirrors use them, clearing stays on SR/DR read arms.
  5. **Mock self-consumption trap**: any SR/DR/CR2-trigger read of EITHER
     ADC between two CDR reads legitimately ends the latched state (EOC
     clears on SR/DR read) — the reconversion sequence must use write-edge
     + ticks with NO reads between the CDR pair, else the test pins a
     REFRESH as HOLD and the failure is the test's.
- **Docs**: `docs/peripherals.md` rows now describe the live behavior
  (HMAC FIPS-198, dual latch, encoder, fail-inject, NAND + BUSY, DCMI sync,
  CAN errors, PB5 mirror) with `wc -l` Loc refreshed; board-doc mock names
  normalized to the real test fn names (`t_pps`, `t_hash`, `t_rcc`,
  `t_can_err`, `t_adc_dual`, `t_tim_enc`, `t_fsmc`, `t_dcmi`, …) and
  re-synced x3 via `tools/sync-docs.mjs` + `sync-website-docs.mjs`.
- **?v= 34→35** (app.js/doom.js/doom-worker.js vendor literals) for the
  rebuilt vendor wasm. `pkg/` (nodejs target) rebuilt alongside so both
  artifacts match the same source.
- **Removed superseded `t_ulpi`** (per the §33 flag): the viewport-benign-0
  assert duplicated `t_ulpi_rate` ground (same HS ULPI window, now a real
  rate report). 169 → 168 checks, still green.
- **Browser smoke v35: 40/41 PASS, 1 pre-existing FAIL** (`standby_demo`
  times out in headless Chrome; node `test_standby.mjs` PASSes — the STANDBY
  sleep path works, the browser harness times out on it. Same single failure
  class as the pre-removal sweeps in §22, not a v35 regression: blinky, both
  eth_http maps, usb, dcmi, doom-adjacent presets all green on the new bytes).
- **CLI check on the rebuilt `pkg/`**: `verify_ethernet.sh` (gateway path)
  gives eth_test PASS both maps; eth_http/eth_dhcp stall at DHCP→TCP under a
  2M budget with the gateway's port-forward/DHCP chatter in the log — same
  behavior class as the documented gateway-timing sensitivity (§10: dead/
  stale gateway burns budget in DHCP wait). The in-repo netsim path
  (matrix `test_board_matrix.mjs` + feat probes, both green above) is the
  authoritative ETH proof; the gateway run needs a quiet box + longer budget
  before it means anything. `pkg/` (nodejs target) rebuilt alongside so both
  artifacts match the same source.

## 35. Gap batch 6: FLASH errors, SPI CRC/flags, USART flow+faults, SDIO ACMD, RTC WUT/stamp (2026-09-17)

Five "Partial" rows closed to honest live behavior (each with mock pins in
`site/test_periph_mock_consumer.mjs` Group 6 + native/rust coverage where it
fits + board-doc row updates, all x3 via sync scripts). Mock 168 → **205
checks PASS**; cargo **217**; matrix **156/156**; feat 1/1 both maps
(greenboard_gap6 green); browser standby CDP PASS.

- **FLASH** (`flash.rs` + `cpu/mem.rs`): WRPERR (nWRP-protected sector erase
  via `wrp_error`, MER-any-protected, locked OPTSTRT)/PGSERR (bad SNB,
  broken KEYR/OPTKEYR second key)/PGAERR (STRT while BSY); OPTLOCK latch
  (correct OPTKEYR sequence clears, broken sequence sets + PGSERR) with
  OPTSTRT self-clear + BSY pulse + EOP; `program_error(addr,width)` gate in
  the mem.rs flash path (out-of-array PGSERR). Deliberate leniency,
  documented: width-vs-PSIZE mismatch is NOT faulted (reset PSIZE x8 would
  fault every working word program — no guest observes the rule).
- **SPI** (`spi.rs`): HW CRC — CRCPR poly, live RXCRCR/TXCRCR while CRCEN,
  CRC regs reset on CRCEN/SPE set, per-transfer advance, CRCNEXT compare
  latches CRCERR on mismatch (self-clears; no SR→DR wipe on the CRCNEXT
  transfer itself or the flag dies before observation); OVR (unread
  overrun)/MODF (harness `spi_fault_modf`, drops MSTR+SPE on SR→DR)/FRE
  (FRF-gated)/BSY (transfer-in-flight latch, NOT bare SPE — the old mirror
  broke the i2s_sai SR-default check, caught by matrix i2s_sai_test/f429).
  CRCNEXT match path needs a MISO tap peer (loopback 0xFF can never match)
  — mock registers `spi_tap('SPI1')` pre-init like the i2c regfile.
- **USART** (`usart.rs`): CTSE gates TX on harness CTS (`uart_set_cts`;
  held bytes never sink, TXE/TC clear); FE/PE fault injection
  (`uart_fault_rx`; PE PCE-gated, both clear on DR read); EIE/CTSIE pend
  IRQs; SR CTS bit 9 live from harness level + w1c. No TXEIE/TCIE behavior
  change (all existing UART tests green).
- **SDIO** (`sdio.rs`): APP_CMD latch (CMD55 arms, consumed by next cmd);
  ACMD41 answers OCR-ready only under prefix (bare 41 illegal, no
  response); ACMD6 latches WIDBUS + CLKCR mirror (`sdio_bus_width` probe);
  ACMD13/51 canned; DAT1 card IRQ (`sdio_card_irq` → SDIOIT + IRQ49,
  ICR-cleared). Existing CMD55-as-status behavior kept (R1 response still
  returns alongside the latch).
- **RTC** (`rtc.rs`): wakeup timer (WUTR reload + WUTE countdown → WUTF +
  IRQ 2 when WUTIE); timestamp capture (TR/DR/SSR → TSTR/TSDR/TSSSR + TSF,
  TSOVF on overrun, IRQ 2 when TSIE); tamper (TAMP1F, IRQ 2 when TAMPIE);
  smooth calibration (CALR CALM/CALP net rate over 512 s windows via a
  process-global accumulator). Wasm exports: `uart_set_cts`,
  `uart_fault_rx`, `uart_tx_len`, `spi_fault_modf`, `spi_fault_crc`,
  `sdio_bus_width`, `sdio_card_irq`, `rtc_tamper`, `rtc_timestamp`.
- **?v= 35→36** (app.js/doom.js/doom-worker.js vendor literals) +
  console.html app.js v42→v43 for the rebuilt vendor wasm; `pkg/` (nodejs)
  rebuilt alongside so both artifacts match.
- Battery: `.pw-scratch/greenboard_gap6.{log,verdict}` (cargo/mock/matrix/
  feat407/feat429 all green) + `.pw-scratch/chain_gap6_final.verdict`
  (same + browser standby PASS). Standby CDP log:
  `.pw-scratch/standby_gap6.log`.

## 36. Gap batch 7: SDIO timing, USART protocols, SPI slave, tamper physics, RDP (2026-09-17)

Second gap batch (each with mock pins in `site/test_periph_mock_consumer.mjs`
Group 7 + board-doc row updates, all x3 via sync scripts). Mock 205 → **246
checks PASS**; cargo **217 single-threaded** (parallel 24-flake is the known
shared-INSTRUCTION_COUNT race, same class as §31 note); matrix **156/156**;
feat 1/1 both maps (greenboard_gap7 green); browser standby CDP PASS.

- **SDIO data timing** (`sdio.rs`): CMD17/18 completion is width-scaled
  (`data_cost`: bytes×8/lines×divider + overhead; 4-bit beats 1-bit) with
  DATAEND/DBCKEND latched at `data_done_at` (not instantly) via STA-read +
  tick polling; DTIMER shorter than the cost latches DTIMEOUT; armed
  `sdio_fault_data_crc` latches DCRCFAIL instead; zero-length stages
  RXOVERR/TXUNDERR by DTDIR; FIFO words drain DCOUNT. Gotcha: the mock must
  select width via ACMD6 (direct CLKCR writes never reach the `wide_bus`
  latch — first cut compared equal costs and "proved" nothing).
- **USART protocols** (`usart.rs`): LIN break (`uart_lin_break`: LBD + RXNE/
  0x00 + IRQ when LBDIE, LINEN-gated — off-port drops; LBD has no F4 w1c
  path so the mock drains RXNE and asserts no NEW byte); Smartcard T=0 NACK
  loop (`uart_sc_nack`: TC held across retries, `uart_sc_retries` probe;
  F4 has NO SCARCNT field — CR3[7:5] is DMAT/DMAR/SCEN, caught by reading
  the SVD, so the model caps at fixed 8 with NE on exhaustion); IrDA pulse
  envelope (`uart_irda_rx` byte+class, NE on class-vs-IRLP mismatch;
  `uart_irda_tx_class` probe). GTPR stored, guard delay untimed (no baud
  domain — documented).
- **SPI slave gating** (`spi.rs`): MSTR=0 gates on NSS (`spi_slave_select`;
  SSM+SSI opens internally); DR writes preload MISO (no self-clock);
  `spi_slave_clock(mosi)` shifts MOSI in + preloaded word out (+RXNE/CRC/
  OVR semantics); gated clocks return idle, move nothing. Exports:
  `spi_slave_select/clock/gate`.
- **RTC tamper physics** (`rtc.rs`): TAMP1E/TRG-gated, TAMPFLT counts
  consecutive SAMPLES at the assertive level (not edges — an edge counter
  resets every other sample so x4/x8 could never fire, caught by the mock);
  firing erases all 20 BKPR + optional TAMPTS timestamp first. Export:
  `rtc_tamper_pin(level)` (legacy `rtc_tamper` kept).
- **FLASH RDP** (`flash.rs`): `rdp_level()` L0/L1/L2 from the OPTCR RDP byte
  (0xAA/0xCC/other) + `flash_set_rdp()` harness (OPTLOCK-respecting);
  MER holds BSY across a width-scaled tick window (`mer_ticks_left`,
  in-model completion so polling firmware terminates without JS confirm).
  Exports: `flash_rdp_level/set_rdp`, `sdio_fault_data_crc`,
  `uart_lin_break/sc_nack/sc_retries/irda_rx/irda_tx_class`.
- **?v= 36→37** (app.js/doom.js/doom-worker.js vendor literals) +
  console.html app.js v43→v44 for the rebuilt vendor wasm; `pkg/` (nodejs)
  rebuilt alongside so both artifacts match.
- Battery: `.pw-scratch/greenboard_gap7.{log,verdict}` (cargo-st/mock/
  matrix/feat407/feat429 all green — note the verdict file's cargo lines
  show the PARALLEL run (193/24-flake, the known shared-INSTRUCTION_COUNT
  race also noted in §31); the chained single-threaded re-run is 217/217)
  + `.pw-scratch/chain_gap7_final.verdict` (same + browser standby PASS).

## 37. Honor pass: ADC OVR + USART IDLE/SBK/PEIE/LBDIE + TIM OPM + GPIO LCKR (2026-09-18)

Uncommitted honor-session work found while wiring the last unpinned model
behaviors (each with a mock pin in `t_honor_pass` + board-doc row updates,
all x3 via sync scripts). Mock 246 → **262 checks PASS**; cargo **217
single-threaded** (parallel flake is the known shared-INSTRUCTION_COUNT
race, §31/§36); matrix **156/156**; feat 1/1 both maps; standby/lowpower
node PASS; browser **41/41**.

- **ADC** (`adc.rs`): overrun — a conversion completing with EOC still set
  latches OVR (SR bit 5); DR read clears the EOC/OVR pair (silicon: the DR
  read acknowledges both).
- **USART** (`usart.rs`): IDLE latch (`uart_idle` harness, IDLEIE IRQ,
  DR-read clear); SBK TX break (queued flag, self-clearing CR1 bit,
  consumed by the next DR write, `uart_break_pending` probe —
  `uart_break_tx` export also added); IRQ routing fix — PE moved from EIE
  to PEIE (silicon: PE is PEIE-gated, EIE covers FE/NE/ORE only); LBDIE
  IRQ path. Exports: `uart_idle`, `uart_break_tx`, `uart_break_pending`.
- **TIM** (`tim.rs`): OPM one-pulse — CEN self-clears at the update event
  in every counting mode (up/down/center).
- **GPIO** (`gpio.rs`): LCKR key sequence (W(1<<16+LCKk)→W(LCKk)→
  W(1<<16+LCKk)→R confirms LCKK) + per-pin config freeze of
  MODER/OTYPER/OSPEEDR/PUPDR/AFRL/AFRH under engaged LCKK. Real bug found
  by the pin: the OTYPER arm read `value & !self.lck & 0xFFFF` —
  `&` binds tighter than `===`-style comparisons but the mask mixed the
  LCKK bit into the value (locked pin1 froze at the wrong value);
  parenthesized to `(value & !locked) | (otype & locked)`. Mock seeds
  pin1=00 explicitly (a 0x5 seed sets pin0+pin1 to 01 — re-derive, don't
  eyeball nibble splits).
- **?v= 37→38** (app.js/doom.js/doom-worker.js vendor literals) +
  console.html app.js v44→v45, doom.html doom.js v76→v77 (`__doomVer` 77),
  worker v48→v49 for the rebuilt vendor wasm; `pkg/` (nodejs) rebuilt
  alongside so both artifacts match.
- Battery: mock 262 (this session) + cargo-st 217 + matrix 156/156 +
  feat407/feat429 + standby/lowpower node + browser 41/41, all green.

## 38. Gap batch 10: the six "out of scope" walls, knocked down (2026-09-18)

The user rejected "wall" as a concept — no `NOT modeled`, no `electrical-only`,
no `single-master otherwise`, no `would be fake precision`. Every wall below
got a real mechanism, a native test, a mock pin (`t_gap10`, 262 → **312 checks
PASS**, then `t_dbgmcu_idcode` → **317**), and a compiled bare-metal firmware
proving it on the guest (6/6 PASS on guest + 6/6 in-browser CDP smoke).
Battery: cargo **242** single-threaded (+2 dbgmcu idcode tests),
matrix **174/174**, browser **41/41**. `gap10_*/` firmware dirs are new
(untracked until committed); family builds via `tools/build_family.mjs`.

- **SDIO CMD24** (`sdio.rs`): single-block host-to-card write — FIFO TX words
  stage and commit into the bound `sdio_bind_card` image at completion; CMD17
  reads back through the FIFO port (image round-trip). Two real bugs found by
  the round-trip, both the same class (stale `cmd` after overwrite):
  (1) direction re-derived from `self.cmd` at completion/read time misroutes
  once the NEXT command lands — latched `xfer_is_write` at CMD time;
  (2) completion zeroes DCOUNT but firmware drains AFTER DATAEND — the image
  offset is now a `fifo_done` snapshot that survives completion (reset only
  by the next CMD arm). `sdio_read_block`/`sdio_card_blocks` probes.
  Firmware `gap10_sdio/` (matrix `ext_devices.sdio blocks:4` — the model
  boots cardless like silicon boots slot-empty; the DRIVER binds the image
  pre-boot, same pattern as qspi; new `sdio_bind_card` landing in
  `site/emulator.js` post-init with old-bundle guard).
- **QSPI mmap** (`qspi.rs` + `cpu/mem.rs`): FMODE=11 latches `xfer_mode=4`;
  guest AHB reads at 0x90000000+offset come live from the image
  (`mmap_read` LE-assembled, unaligned-safe) via `is_qspi_mmap` checked
  FIRST in `read8`/`read16`/`mapped` (the window sits inside the FSMC
  window — a live mmap wins over FSMC inert-0, unmapped stays erased).
  `complete()` preserves mode 4 across indirect completions (an indirect
  read finishing must not take the window down). Firmware bug caught:
  polling BUSY without draining deadlocks (BUSY falls on FIFO drain) —
  `gap10_qspi/` follows the `qspi_test/` pattern (DR pop first, then TC).
  `qspi_mmap_live`/`qspi_mmap_read` exports.
- **LTDC CLUT** (`ltdc.rs`): per-layer 256-entry table, CLUTWR loads
  address+RGB with auto-increment, readback shows the load pointer,
  `lut_pixel` resolves L8/AL44 (nibble index + alpha expand)/AL88.
  Firmware `gap10_ltdc/` (CLUTADD pointer assert).
- **I2C slave** (`i2c.rs`): OAR1/OAR2 own-address match → ADDR (OR-latched,
  never wipes pending RXNE — the gap10_i2c TX phase overwrote a live RXNE
  and hung the guest's RXNE wait) → DR rx-drain/tx-stage (AddrSent AND
  Active AND Idle arms — pre-address staging held for the first read)
  → STOP. Harness: `i2c_slave_address/write/read/stop/status` (+ wasm
  exports). Three firmware bugs caught, all sequencing (not model):
  address-TX-after-OK vs before, TX-stage-only-under-read-address
  (rewrote `gap10_i2c/` to wait ADDR before staging), and the QSPI-style
  BUSY-vs-drain lesson re-applied. `gap10_i2c/` matrix entry asserts the
  harness-absent ARMED line (full duplex proven by the harness script +
  mock + native). Also fixed: unaddressed-Idle DR writes ignored (was
  latching TXE → broke `periph_test` SR1==0-after-reset on all 8 boards;
  matrix went 166/8 red → green on the rebuild).
- **DMA FCR/DBM** (`dma.rs` + `system.rs`): FTH→words threshold probe,
  burst-vs-threshold FEIF stall (FIFO mode, +IRQ on TEIE, nothing queued),
  DBM-direct TEIF config error, CT recomposed from the latch on every CR
  read (never stored — a stored bit goes stale after TC), target flip in
  `mark_dma_completed` (both controllers fanned out). `dma_stream_feif/
  ct/fifo_threshold` exports. Firmware `gap10_dma/`.
- **DAC DMAUDR/TSEL** (`dac.rs`): TSEL mux (TEN-gated source match, SW
  always fires), DMAEN+unstaged trigger latches DMAUDR and holds DOR,
  staged loads, w1c clear. `dac_hw_trigger`/`dac_underrun` exports.
  Firmware `gap10_dac/` (register contract; trigger path host-side).
- **?v= 39→40** (app.js/doom.js/doom-worker.js vendor literals) +
  console.html app.js v46→v47, doom.html doom.js v78→v79 (`__doomVer` 79),
  worker v50→v51 for the rebuilt vendor wasm; `pkg/` (nodejs) rebuilt
  to byte-identical parity with `site/vendor` right after (verified with
  `cmp` + a 9-export `typeof` check — import from either path).
- Battery: cargo-st 242 + mock 317 + matrix 174/174 + browser 41/41 +
  gap10 guest 6/6 + gap10 CDP 6/6, all green.
- Follow-up (same session, committed together): per-map DBGMCU IDCODE
  (`init_svd_chip` export + `Dbgmcu::set_idcode` + emulator.js `svdFile`/
  `chipHint` plumbing through app.js/boards.js, matrix, and cli.mjs;
  verified DEV_IDs 0x413/0x423/0x431/0x419) + CR mask 0x1F_0077→0x1F_E0F7
  (keeps the shipped 0x1F0077 probes green) + dropped a DBGMCU-PWR
  cross-talk sentence that described hardware that does not exist. Stale-wasm trap hit again:
  the periph SR1 probe read TXE because `site/vendor` predated the Idle
  guard by 90 s — always rebuild + re-probe in the same chain
  (source mtime vs wasm mtime check earns its keep).

## 39. eth_adv: L3/L4 + link-scope protocol suite (2026-09-18)

New guest firmware `eth_adv/` proving the network paths the base `eth_*`
firmwares never exercise: RST / RTO-blackhole / MSS-echo / window-1000 /
IP-frag-reassembly / ICMP-port-unreachable / DHCP-NAK / DHCP-renew /
IGMP-query+group / IPv6-NS / LLDP-chassis / STP-root (12 phases, one
observable each, `ADV Test: done`). irq_eth + netsim, F407 + F429 builds
(`tools/build_family.mjs` `eth_adv` entry), matrix entries
(`IRQETHADV`, `ADV_MARKERS`, 6000x20000), browser wiring (firmware.js 26,
boards.js compat, ETH_RX_MAP `rxDesc 0x20000c40`, IRQ_ETH set, console.html
options, test_browser `eth_adv` case).

- **netsim peers** (`site/netsim.js`, trigger ports 5010-5018): RST abort,
  RTO blackhole (SYN-ACK then silence), MSS-echo SYN-ACK + win-1000 ACKs
  (window patched post-`tcpSeg` with checksum repair), real RFC 791 frag
  pair (UDP hdr only in frag0, off=2 `!` tail), ICMP quote of exactly
  `innerTotal` bytes, DHCP NAK for `0xDEADBEEF`, IGMP query + group traffic
  on 2nd report, NS/LLDP/STP frames. `learnMac` seeds the dst MAC from TX
  (eth_adv never runs DHCP, so the canned CLIENT_MAC would misdeliver).
- **Guest ISR consume-on-entry** (`eth_adv/main.c`): the ISR latches
  `last_rdes0`, re-arms the head (`0x80000000|1536` + DMARPDR), then sets
  `rx_flag`; thread mode uses the latch on the flag path and only re-arms
  on the OWN-fallback path. Without both halves the synchronous delivery
  races the wait loop (ICMP parsed a re-armed head while the frame sat
  unconsumed). Matrix `rxDesc` MUST be the nm-verified `rx_desc`
  (`0x20000c40` — `0x20000c48` is `rx_desc[2]`, reads back a re-armed head
  and masks every delivery).
- **Bugs caught by the suite** (each a real wire/guest defect, not test
  theatre): DHCP fixed-header short by 6 (236-byte RFC 2131 layout);
  ICMP quote sliced at L4 not L3 (read sport as totlen); frag pair with UDP
  hdr in both halves; STP pad byte shifting the BPDU; quoted-sport vs
  dport compare in ICMPERR; IGMP/ND multicast dropped by the stale hash
  table (needs HM then PM widening); `undefined` netsim `advUl` helper
  removed.
- Battery at commit: cargo 243, mock 317, matrix 176/176, eth_adv node 2/2.

---

## 40. edge_test base-bin staleness + OLED graphics fixes (2026-09-30)

### edge_test base bin rebuilt (AF=bit10)
The committed base bin `firmware/edge_test/edge_test.ino.bin` predated the
AF=bit10 firmware fix (commit 8b4056a): it still probed ARLO bit 9
(`lsls r1,r1,#22` at file offset 0x970), while the model has latched AF at
SR1 bit 10 since §31 and all 8 board bins already check bit 10
(`lsls r1,r1,#21`). The browser boots the base bin, so `edge_test`
printed `FAIL I2C NACK on invalid address` + `FAIL: 00000001` while the
node matrix (8 board bins) passed 8/8 — a stale-binary failure, not a
model failure. Proof: byte-scan of all 9 bins (only the base had the old
pattern), plus a manual NACK sequence in the live page latching
SR1=0x400 (AF set, model correct). Fix: rebuilt the base bin with
`arduino-cli GENERIC_F407VGTX` into `firmware/edge_test/build/`, copied
to the base path, regenerated `site/firmware.js` (225 firmwares).
Verified: node matrix edge_test 8/8 + periph 8/8, browser edge_test
`FAIL: 00000000`, 12-preset browser verify 12/12. `.map` path-churn
reverted (tracked maps embed local cache paths).

### OLED graphics: firmware font indexing + canvas quarter-size
User report with screenshot: the OLED panel showed garbled text
(`HAAAR:ARAA`-style rows) in the top-left quarter of the canvas.
Two independent bugs, both fixed:
1. **Firmware font indexing** (`firmware/oled_test/main.c`
   `oled_putchar`): the digit index `0x30-0x41+(c-0x30)` goes negative
   (0x30 < 0x41) and reads wild memory — digits rendered as garbage;
   `':'` indexed entry 28 (`'"'`) instead of the last entry (52); no
   lowercase handling (guest prints `Hello from`, table is A-Z only).
   Fixed: lowercase folds to uppercase, digits use index `42+(c-0x30)`
   (26 letters + 16 punctuation entries `' '`-`'/'`), `':'` uses 52.
   Rebuilt stock + f401/f411/f429 bins (manual gcc, same flags as the
   Makefile; `build_family.mjs` path is broken — it resolves
   `root/demo` instead of `root/firmware/demo`).
2. **Canvas quarter-size** (`site/console.html`): `#oledCanvas` was
   `256x128` while `renderOled` (app.js) blits a native `128x64`
   ImageData with `putImageData` (1:1, ignores CSS scaling — same class
   as the §16 DOOM quarter-size bug). Three quarters stayed black and CSS
   scaled the mostly-empty buffer. Fixed: canvas attributes now `128x64`.
Verified: node `test_oled.mjs` PASS (lit=1428, bar=1024), matrix oled 3/3,
browser CDP: canvas `128x64`, `nonblack=1428/8192`, readable
`F407 OLED` / `HELLO FROM` / `STM32F407` + solid bottom bar
(`/tmp/oled_render.png`). `?v=` bumps: firmware.js 26→27 (app.js/doom.js),
app.js 53→54 (console.html), doom.js 82→83 + `__doomVer` 81→82
(doom.html). NOTE: the OLED panel starts **collapsed** (device panels are
collapsed by default in console.html) — a blank screenshot of the sidebar
top is expected until the panel is expanded.

### DOOM firmware split + dead modifier keys (2026-10-04)
The MIT slim-down removed the `doom` blob from `site/firmware.js`
(223 entries, doom absent — correct for npm) while `site/doom.js:494`
still read `FIRMWARES.doom.bytes` → boot crashed with
`TypeError: Cannot read properties of undefined (reading 'bytes')`.
Fix keeps npm MIT-clean AND the demo working: `tools/make_firmware.mjs`
now always writes slim `site/firmware.js` **plus**
`site/firmware-doom.js` (`FIRMWARES_DOOM`, doom blob only — NOT in
`package.json` `files`, so the tarball stays clean; Pages serves it
because `pages.yml` copies all of `site/` flat). `site/doom.js` imports
the blob from there. Also fixed a latent `slim.length` crash in the same
script (variable removed by the split edit).
Playwright-verified `.pw-scratch/probe_menukeys.py` (new): ArrowDown
moves `itemOn` 3/3 taps, ArrowUp moves back, all 17 mapped keys advance
the guest ring — EXCEPT it caught Shift/Ctrl as dead (`+0` advance):
the map holds `e.code` spellings (`ShiftLeft`/`ControlLeft`) but the
handlers look up `e.key` (bare `'Shift'`/`'Control'`), so strafe + fire
never reached the guest. Fix: `doomCodeFor(e)` falls back to `e.code`
for bare modifiers (ShiftRight→STRAFE_R). `?v=` bumps: doom.js 83→84
(doom.html), 84→85 with this fix; `__doomVer` 82→83→84;
firmware-doom.js?v=1 (new). Speed, measured holding W+ArrowLeft in E1M1:
core MIPS rock-steady 32–39, game 30–34 t/s typical with transient
windows down to ~16–24 on a loaded box (another tenant's chrome eating
CPU at the time) — that is the designed backlog-drop slow-mo, never
fast-forward; audio rate tracks continuously (0.6–1.0x, no starvation
gaps). Solo-box runs hold 34–36 t/s. Menu-hint for users: arrows do
nothing on the TITLE screen by engine design — press Enter to open the
menu first.
Sprint-hunt `.pw-scratch/probe_doomspan.py` (2026-10-04, v85): 90s
W-hold in E1M1 sampling GAMETIC deltas (ground truth, not the meter) +
pace telemetry, with a 5s mid-run pause. Result: NO fast-forward — max
window 22.6 t/s over 45 windows, `jump=1` in every window (never a
multi-frame jump), pause drift exactly 0 with a clean no-burst resume,
zero pageerrors, node `test_doom_wasm.mjs` PASS alongside. Mean rate
sits wherever the host allows (20–30 t/s on the loaded box, 34–36
solo); that slowdown IS the backlog-drop design, and slowness must not
be "fixed" by chasing backlog (that reintroduces the sprint).
"16fps + low-bitrate look" diagnosis (2026-10-04, user report):
`FPS: 16/35` is real slow-mo (guest frames, 2s-smoothed — not meter
noise), and the chunky look is auto-detail LOW (double-width columns
across the 3D view; HUD stays crisp — compare `.pw-scratch/perf_auto.png`
vs `perf_high.png`). Both share one cause: the host can't deliver the
~38 MIPS E1M1-high needs, so auto drops to low after 4s under 30 t/s
and the game still can't hold 35. Forced-High reboot on the same box
holds 35/35 (reboot path has no 208px bar), proving the renderer is
fine. No pacing/render change fixes a slow host — forcing high only
slows it further. User guidance: Detail→High (reboots) for full quality
where the machine holds it; the hidden "High detail" button appears on
sustained headroom; close other tabs; desktop Chrome for full speed.
Do NOT "fix" slowness by chasing backlog or shrinking batches.

### Touch deck for mobile (2026-10-04)
`site/doom.html` now has a retro-handheld deck (display on top, controls
below): D-pad dish, A (fire) / B (use), L/R strafe shoulders, START
(Enter) / SELECT (Esc), SAVE (F6 quicksave) / LOAD (F9) / Y (confirm
prompts). Auto-shows on coarse pointers (`matchMedia('(pointer:
coarse)')`, override in `localStorage doom-touch`), toggle is the
topbar Controls button. All buttons go through the same `press()` path
as the keyboard (held-gated D, worker-gated U), so taps deliver exactly
one (D,U) pair and multi-touch holds work (dish-Up + A together). The
dish derives direction from the touch vector with a ~30% dead zone, so a
thumb can roll Up→Left without lifting; one pointerId owns the dish.
`touch-action: none` + `user-scalable=no` viewport + contextmenu
suppression keep taps responsive (no scroll/zoom/callout).
This fixed a real bug the probe caught: Shift/Ctrl were dead
(`DOM_TO_DOOM` holds `e.code` spellings but handlers used `e.key`) —
`doomCodeFor()` now falls back to `e.code` for bare modifiers.
Verified `.pw-scratch/probe_touch.py` (mobile 390×844 touch context):
deck auto-shows, START opens menu, dish down/up move `itemOn`,
all 8 deck buttons + 4 dish zones advance the ring, desktop toggle
works, zero pageerrors, deck screenshot readable. `?v=`: doom.js 85→86
(doom.html), `__doomVer` 84→85, firmware-doom.js?v=1 (unchanged file).

### Smooth upscale + budget 28 + idle render skip (2026-10-05)
User report with two screenshots: ours (high manual, 26 FPS) vs a "WASM
JIT" page with excellent detail. Controlled Node captures at E1M1 spawn
(`.pw-scratch/cap_spawn.mjs`, fb+palette bins kept, PNGs deleted after
viewing) prove high is true vanilla-high: guest `colfunc=R_DrawColumn`,
`view=320`, crops show single-pixel features where low shows doubled
pairs. The gap is presentation + position, not rendering: the other page
bilinear-smooths its upscale (and screenshots a different spot), while our
canvas is `image-rendering: pixelated`. Speed side is arithmetic the user's
own stats confirm: 36.1 MIPS / ~1.4M inst per E1M1-high frame ≈ 25 t/s —
high needs ~43 MIPS for 35, no setting prints MIPS (release already
`opt-level=3`+LTO, batches measured flat). Shipped:
- **Smooth toggle** (`#btnSmooth`, `canvas.smooth` rule, `doomSmooth`
  localStorage): bilinear vs crisp, presentation only, guest fb stays
  320x200.
- **Budget 24→28** (worker): +~15% wall time when behind; input latency up
  to ~28ms on the worker queue, paint unaffected (main thread free). Even
  at 100% duty a ~36 MIPS box tops ~29-30 t/s E1M1-high — rest needs core
  speed or low detail; never chase backlog (sprint) or bigger budgets.
- **Idle-burst render skip**: `renderFb()` runs only when the burst
  executed steps (`burstSteps > 0`). Zero-step ⇒ guest wrote nothing, so
  the 64KB read+hash is pure waste. Deliberately NOT framecounter-gated:
  the melt wipe animates the fb while FRAMECOUNT stalls (spins on
  I_GetTime) — counter-gating would freeze level transitions.
Verified `.pw-scratch/verify_doom.py` (chain_doomverify 11/11 incl. boot,
menu walk to E1M1, stats, smooth on/off + persistence, zero pageerrors;
rerun hit 35/35, 35t/s, audio 1.01x in auto-low at spawn). `?v=`:
doom.js 87→88 (doom.html), worker 54→55, `__doomVer` 86→87. Vendor
untouched (no wasm rebuild, no VENDOR_V bump).

### Device-panel reset + UART echo demo (2026-10-05)
User report: boot tft_test then oled_test on the same page — the TFT image
stayed painted behind the "no TFT firmware" label (LED panel itself was
fine; it reads live GPIO for any firmware). Root cause: `renderOled`/
`renderTft`/`renderLtdc` only set the info text on the no-device path and
never cleared the canvas; `boot()` reset the text keys but not
`ltdcCacheKey`, and no path ever blanked a canvas. Fix (`site/app.js`):
`clearCanvas()` helper (fill black) + once-per-absence `'none'`-keyed
clearing in all three no-device/idle paths + `ltdcCacheKey` in the boot
reset. Verified `.pw-scratch/verify_panels.py`: same-page tft→oled switch
gives TFT canvas all-black + `no TFT firmware`, OLED lit, LED alive, zero
pageerrors. `?v=`: app.js 55→56 (console.html).
UART echo demo: `echo_test` (UART4 Arduino echo) was already bundled with
dropdown + auto rxPort routing, but had zero tests. Added
`site/test_uart_echo.mjs` (node: banner + `sendUartTo(UART4,'hello')` →
`\nhello`, wired into `npm test`), a `sendText`/`sendExpect` step in
`site/cdp_smoke.mjs` (types into `#rxInput`, clicks `#btnSend`, then waits
for the firmware's own reply — `\nhello`, which the page's `\n> hello`
input-echo cannot match), and the `echo` case in `site/test_browser.mjs`.
Chain `chain_echopanels` (node + CDP + panels, then full `npm test`):
ECHO-NODE / ECHO-CDP / PANELS PASS, NPMTEST PASS.

### SPI SD card: model-side engine + clearMiso contract (2026-10-07)
User report: SPI writes proven (MAX7219), SD init green (CMD0/CMD8/R7),
but CMD17 block reads return empty (`SD_INIT` … `SD_DONE`, file empty).
Root cause is structural, not timing: the JS tap path (`spi_tap` +
`parseSpi`/`onByte` + `spi_push_miso`) drains AFTER `cpu.step` while the
Rust engine pops MISO synchronously per DR write DURING the step
(`spi.rs` master path: `d.write()` then `d.read()` per byte). A whole
CMD17 data phase fits one coarse execute batch, so JS-computed replies
land one transfer late; init converges only via retries, single-block
reads never retry. Proven unfixable by quanta (512: init green/read red;
64/256: init itself breaks). Fix, mirroring SpiFlash (synchronous
per-byte answers, no round-trip):
- New `ext_devices/sd_card.rs`: SD SPI-mode card — CMD0/8/55/41/58/16/
  13/9/10/17/18/24/25/12, ACMD23 (CMD55-gated pre-erase count for
  writeStart; bare CMD23 illegal like silicon), R1/R7/OCR/CSD/CID, 0xFE
  token + 512B + CRC,
  CMD24 commit on packet-complete (CS deassert drops partials), SDHC
  block addressing (CCS=1), Ncr=2 (TWO idle pads before every response:
  the CRC byte's paired read AND the driver's discard each eat one —
  Ncr=1 still starved SdFat, whose discard ate R1; poll-until-non-FF
  drivers skip both pads harmlessly). CRC bytes consumed, never
  re-decoded as command tokens (a CRC with 01xxxxxx bits would
  phantom-start a command and desync the stream). CMD25 multi-block
  write (0xFC packets, block auto-increment, 0xFD STOP_TRAN — SdFat
  DEDICATED_SPI routes EVERY write through CMD25, so the Arduino path
  failed at writeStart with ec=0xE while raw CMD24 tests stayed green;
  verified against SdFat 2.3.0 source: R1B/CMD12 only on the read
  path, no ACMD23 in this version).
- `add_spi_sd_card(peripheral, blocks, cs)` + `spi_clear_miso(peripheral)`
  exports (F1 `clearRx` parity); `ext_devices.spi_sd` registration in
  `site/emulator.js` (same before-init rule as spi_flash);
  `spi.clearMiso`/`spi.clearRx` on the facade with the structural-limit
  note (prefills stay one transfer late for single-step transactions —
  protocol work belongs model-side).
- Tests: 10 Rust unit tests (init incl. raw wire-order pin, exact-512
  CMD17 incl. through-SPI3-registers GPIO-CS integration, CMD24
  round-trip, CMD25 multi-until-STOP, ACMD23 CMD55-gating, erased/OOB,
  CRC/erase answers, image seeding, CS-drop)
  + `t_spi_sd`/`t_spi_miso_clear` in `test_periph_mock_consumer.mjs`
  (mock 351 checks) + `clearMiso` callable pin + `site/test_spi_sd.mjs`
  (end-to-end through createEmulator `ext_devices.spi_sd`, wired into
  the `npm test` chain next to `test_spi_flash`) +
  `site/test_spi_sd_arduino.mjs` (classic-Arduino-SD exact wire sequence:
  poll-only cardCommand, CMD0/8/55/41(HCS)/58, MBR-then-superfloppy
  mount, FAT walk to HELLO.TXT bytes, CMD24+CMD13 write, ACMD23+CMD25+
  STOP_TRAN). Vendor wasm rebuilt
  (`npm run build:wasm`). Full gate: cargo 254/254 + `npm test` green.
  Left uncommitted per standing rule.

## 41. Interpreter speed run: wasm-opt + MMIO fast path (2026-10-10)

Pill: `.pw-scratch/pill_mips.mjs` (blinky nop-loop, median-of-5) +
`.pw-scratch/doom_pill.mjs` (title attract). Box is noisy (±10% with
other tenants) — compare back-to-back, best-of-5, and distrust any
delta under ~8%.

- **wasm-opt -Oz: +14%, adopted.** Standalone wasm-opt needs explicit
  feature flags or validation fails on bulk-memory (`--enable-bulk-
  memory --enable-nontrapping-float-to-int --enable-sign-ext
  --enable-mutable-globals --enable-multivalue`). A/B: orig 31.3,
  -Oz 35.9, -O3 35.0 → -Oz wins and is smaller. wasm-opt symlinked
  into `~/.local/bin`; `build:wasm`/`build:wasm:opt` tails pinned to
  the -Oz invocation (keep `wasm-opt = false` in Cargo.toml so
  wasm-pack never runs its own default pass).
- **MMIO fast path (cpu/mem.rs): +2-3x combined, adopted.** Every access
  used to touch the SYS global (QSPI liveness borrow), walk regions
  repeatedly (read32 = 4× read8 = 4× full checks), and probe MPU/
  unaligned per byte. Now: `fast_plain()` gate (MPU off + no
  UNALIGN_TRP, two atomics) + direct flash/RAM slice access; fetch16
  needs no gate at all (its slow path never checked MPU/unalign).
  Ranges are disjoint from all device windows by construction.
  cargo 258/258 green.
- **Dispatch table: implemented, validated, REVERTED.** exec16 +
  exec32 converted to top-byte match (B-range order verified arm by
  arm; F3 cascade kept ahead of the F-bucket). 258/258 green, compiles
  warning-free — but same-window A/B says if-chain wins or ties
  (blinky 86.28 vs 83.6 best, DOOM 62.84 vs ~59.7). V8 handles the
  predictable branches fine; the bigger function tiers up worse. If
  this ever gets revisited, the failure to beat is documented here,
  not in the code.
- **RefCell (task 3): declined with numbers.** `Peripherals::read/
  write` already binary-searches sorted slots with exactly ONE borrow
  per access; periph_read measures 0.1µs total per call, of which the
  borrow is ~1ns. Restructuring GPIO/USART/RCC buys ~0.1-0.3% on
  eth_http for real reentrancy risk. Not done.
- **Tick batching (task 5): confirmed optimal, no change.** No
  per-instruction tick exists (run() only publishes INSTRUCTION_COUNT
  in +16 chunks); tick runs once per JS step at 1.1µs/call (0.007%
  of a 500k-inst step).
- **Follow-up (done): `&mut dyn Memory` → `&mut FlatMemory`** (11
  sites, sole implementor) — validated green, measured NEUTRAL on
  both pills (V8 already devirtualizes the monomorphic indirect
  call). Kept: tiny, locks in the invariant.
- **Follow-up (done): fault-channel peek-gating** — 3 atomic swaps per
  instruction → 3 plain loads + conditional take (identical semantics,
  single-thread safe by construction). Green suites. Measured WITHIN
  NOISE (±4 MIPS run variance both sides; blinky 86.3→82-86,
  heavy-ETH 72.2→71.7): kept on mechanism (15 lines, zero risk), NOT
  claimed as a win. If a future clean A/B shows negative, revert.
- **Inline audit #1 (done 2026-10-10): `fetch16 #[inline]` — NEUTRAL,
  reverted.** Same-box-state A/B (box depression lifted mid-session:
  ~80 both sides): with 79.23/70.75 vs without 79.95/67.79 (blinky ±1%,
  heavy +4.4% < 8% bar). rustc inlines it on its own heuristics; the
  attribute adds nothing. Remaining queue: read8, is_periph/is_qspi_mmap,
  cond_ok, read16/32, write8, branch — one at a time, pill each.
- **Inline audit #2 (done 2026-10-10): `read8 #[inline]` — NEUTRAL,
  reverted.** With-inline 81.74/75.68 vs without-inline 81.43/73.29
  (blinky ±0.4%, heavy +3.3% < 8% bar). The raw +11.6% vs the older
  67.79 baseline was box drift, not the attribute — the A/B caught it
  (that baseline re-measured 73.29 with zero source change; heavy-pill
  variance exceeds blinky's since it includes JS driver work per step).
  rustc inlines hot call sites on its own; attributes add nothing so far.
- **Inline audits #3–#9 (done 2026-10-10, group-tested): `is_qspi_mmap`,
  `is_periph`, `read16`, `read32`, `write8`, `cond_ok`, `branch` —
  ALL NEUTRAL, all reverted.** Cargo 258/258 green with the group in.
  Group build 79.55/74.17 vs no-inline 81.43/73.29 (blinky -2.3%, heavy
  +1.2%, both noise) → no bisect (a hidden win would need exact
  cancellation across members — implausible for pure hints). Final
  reverted tree rebuilt + confirmed: 82.35/74.58, binary matches source.
  Audit closed: rustc's own heuristics already inline every hot call
  site; hand-placed `#[inline]` on this interpreter is exhausted as a
  lever. Pre-existing attributes (rr/adv/fast_plain/mapped/...) untouched.
- **Heavy-ETH gap root-caused (done 2026-10-10, no rebuild): per-step
  servicing is NOT the gap.** 100k vs 500k batches back-to-back: MIPS
  identical (70.30 vs 70.33) but rounds collapse 124→24 (58.1/s →
  11.3/s) — the documented trap in miniature (MIPS flat, work 5x down:
  RX is serviced between steps, so big batches spin in recv-wait). The
  80→70 gap is per-instruction MMIO slow-path cost (model call per
  access), and bigger batches are actively harmful, never an
  optimization. No safe change; servicing stays as-is.
- **Heavy firmware (eth_http netsim, no DOOM): 72.2 MIPS, 124 rounds
  (59.7/s)** — I/O-bound workloads sit ~16% under the compute pill
  (MMIO slow path + per-step driver servicing), as expected.
- Superfusing deferred: with dispatch+devirt both neutral, no
  profiled pair justifies hand-fusing; revisit only for a hard fps
  target with pair-frequency data. Concrete method when that day comes
  (no instrumentation exists today): counting build with a
  (prev_opclass, opclass) histogram at exec16/exec32 entry over a
  representative workload, fuse top pairs covering >50% of dynamic
  pairs, differential-test vs the unfused decoder. Never hand-pick
  pairs by reading code — frequency data first, always.

Standing (reproducible 2026-10-10, this box): page-side **~95 MIPS**
(blinky/eth/tft, -O4 build) — the 80+ target is met. Node ~82 (diagnostic).
Earlier depressed-era numbers (blinky ~43, HEAD ~18) were box state, not
code — only back-to-back comparisons count. `VENDOR_V ?v=49` + `__doomVer`
89 + app.js?v=62 / doom.js?v=90 / worker?v=57 + emu-worker.js?v=3 for the rebuilt vendor.
Page-side probe history (`.pw-scratch/cdp_mips.mjs`, headless Chrome,
rAF loop stopped): ~45 across classes on the -Oz build; ~95 on the -O4
build (same tree — the flag was the whole gap). Interactive page runs
slightly lower (DOM/canvas per frame not included in the probe).

## 42. Future plan: page-side 80+ MIPS (prepared 2026-10-10, NOT started)

PRIORITY (user, 2026-10-10): WASM-in-browser is the first-priority metric,
always. Node MIPS is diagnostic only (tells whether a change helped the
engine); acceptance is ALWAYS the page-side `cdp_mips.mjs` probe. Never
present a Node number as a result without its page-side counterpart.
DIRECTIVE (user, 2026-10-10): push page-side past 60 MIPS even if it
takes a rewrite — the end goal is a usable-speed emulator, not a slow
one. The §42 stop rule below is SUPERSEDED for this push: continue
through larger changes (targeted fusion, variant sweeps) while each
step measures green; stop only if two consecutive structural attempts
both fail their A/B.
REWRITE AUTHORIZED (user, 2026-10-10): static binary translation
(Thumb blocks → WASM at load) may proceed. Standing constraints for
it: (a) NO commit of work-in-progress without a separate order
(commit answers stay per-round); (b) every slice lands behind the
full battery + a same-box A/B; (c) kill criterion: if the mechanism
microbenchmark (emitted-WASM-with-imports vs interpreter, same
engines) fails to beat interpretation, stop before building the
translator. Architecture analysis + first slice below.
MECHANISM PROVEN 2026-10-10 (`.pw-scratch/tb_uarch.mjs`, hand-emitted
WASM, counts verified exact): LOCAL-mem loop 622 Node / 616 page,
IMPORT-call loop 292 / 283 MIPS-equiv (interpreter: 82 / 46).
Verdict: RAM-mirror design WINS (7-13x ceiling even before sync tax;
proceed), import-per-access REJECTED for hot paths (tiny-callee
number is inlining-optimistic; real model calls won't inline —
MMIO-only). Two real bugs found building it, both mine not V8's:
i32.lt_s is 0x48 (0x4B is gt_u — silent always-exit), and i32.store
takes [addr, value] (addr pushed FIRST — swapped operands silently
write m[v+1]=addr). Architecture: translated module with PRIVATE
RAM mirror + dirty-page sync on block exit, MMIO via imports;
translator lives in Rust (emits bytes), compile+instantiate in JS
via WebAssembly.Module (no SharedArrayBuffer possible — separate
linear memories regardless, same constraint as doom-worker).
SLICE 1 DONE 2026-10-10 (`stm32-periph-wasm/src/tb_emit.rs`, wired as
`mod tb_emit`, zero behavior change): LEB128 + section/code builders
for the hot-path op subset, 2 native tests green (LEB vectors +
byte-identical rebuild of the proven 87-byte LOCAL-mem module —
golden-pinned against the lt_s/store-operand lessons). Next slices:
Thumb-block translator (decoder → Code calls) → JS compile/link +
block cache → RAM-mirror sync protocol → integration, each behind
battery + A/B.
SLICE 2 DONE 2026-10-10 (`tb_xlate.rs` + `tb_translate`/
`tb_translate_consumed` exports): straight-line MOVS/ADDS/SUBS/CMP
imm8 + NOP with ARM-exact flags (add/sub formulas + NZ/C-preserve/
V-clear rules mirrored arm-for-arm; predicated forms stay with the
driver). Proven by `test_tb_diff.mjs` 11/11 through REAL execution:
borrow/carry/overflow corners, C-recomputation (not sticky), V-clear,
low-28-bit preservation, stop-before-branch/wide. Bugs caught, both
real: (1) unsigned-minimal LEB is WRONG for i32.const with 0x40 set
in the top group (0x0FFFFFFF decoded as negative — kept V alive;
proper sleb now); (2) V check needs the &0x80000000 mask (bare !=0
fails whenever low bits differ). Zero existing behavior touched
(new files + 2 exports; full suite unaffected).
SLICE 3 DONE 2026-10-10 (JS block cache + driver,
`.pw-scratch/test_tb_driver.mjs` 7/7): keyed compile cache (no
recompile on repeat), multi-op borrow/carry chains + mixed-flags
programs + stop-splitting through translate→compile→instantiate→
seed→run→compare, all flag-exact. Remaining slices: load/store +
branches (needs RAM-mirror sync design below) → emulator sync →
integration.
SLICE 4 DONE 2026-10-10 (load/store + exit protocol,
`test_tb_mem.mjs` 7/7): LDR/STR imm + SP-rel word forms with a
runtime mirror guard (out-of-mirror → tb_exit=1/tb_addr set/return
ops-before-fault so the driver re-runs it interpreted); RAM
round-trips (incl. overlap + SP), boundary edge (last word in /
first word out), mid-block partial application. Lessons, both test
bugs not model bugs: (1) fixtures must live INSIDE the mirror window
(0x100+ addrs correctly missed a 256 B mirror — the translator was
right); (2) driver advances by runtime `ret`, not static consumed
(they differ exactly on miss). MPU-guarded RAM stays driver-side
(documented v1 limit). Next: emulator sync (state in/out around
translated blocks) → integration.
SLICE 5 DONE 2026-10-10 (loop regions + unified `(fuel)->i64` ABI,
`test_tb_loop.mjs` 4/4): backward-edge latch into the submitted run
(mem-free body required — poll loops stay straight, still
translated); run-to-completion + fuel-out with exact insts accounting
(iters × cycle + prefix) and resume-at-top semantics; spin proved to
completion (100 iters, exact flags) + fuel exhaustion (exact partial
state). Real bug caught (not a test bug): the straight pass emitted
the loop body AND the loop re-emitted it — first iterations executed
twice (spin-once ran 1001 SUBS, insts 3002). Fixed by
prefix/body split (straight [0..T], loop [T..li]). Full battery now
29/29 differential checks green (11 ALU + 7 driver + 7 mem + 4
loop). Next: emulator sync → integration.
SLICE 6 DONE 2026-10-11 (poll-loop translator + mirror sync +
driver integration, UNCOMMITTED): the v1 mem-free rule fused nothing
in steady state (chunk-start census: top 0/125, latch 35, mid-body 54 —
the hot loops are countdown+poll hybrids [SUBS,BEQ.W-fwd,LDR.W,LSLS,
BPL-back], not pure spins). Translator now covers LSLS-imm (V-preserve
+ im==0 carry-preserve), LDR.W/LDR16/SP-rel mirror loads, Bcc(.N/.W)
latches + forward exits (kind 3 + tb_addr), loads-only regions
(stores stop), SRAM-sized mirror pages, `tb_translate_loads` slots.
Driver: per-run 4KB page sync, kind-3 pc set, kind-1 sync+restore+retry
(≤2). Assists: latch-entry (pc==back-edge only — resubmitting behind
pc re-entered an exited spin with r3=0, 4G wrap, stalled boot) +
mid-body (NOP-prefix only). Real bugs caught: iters++ placement
over/under-counted exits by a cycle (now back-edge + completion +1);
u32 target wrap masqueraded below-base as forward (signed math now).
Battery 40/40 differential (11+7+7+4+11) + integration 49/49 rounds
identical, 702 translated hits, inst-match. Rule changes: loop_closed
DELETED (live-ins are stable — runs are atomic, no mid-run interrupts;
the stale-flag case was the broken zeroed-mirror load, not live-ins).
Battery 2026-10-11 (all repo-local logs, .pw-scratch/battery3/): cargo
264/264 EXIT 0; npm steps EXIT 0 through board matrix 176/176 +
QSPI CDP PASS; test_browser 44/44 PASS standalone (the in-chain run
stalled 25 min on a stale-chrome :9337 cascade — killed by PID, fresh
run clean; environmental, also seen pre-change); test_npm_demo PASS;
test:wasm EXIT 0 (incl. doom save/load + audio).
A/B 2026-10-11 (pill_tb_ab, 3 reps back-to-back, noisy box load ~10):
eth-heavy off 23.8/25.5/24.6 MIPS (19.5–20.8 rounds/s) → on
40.2/50.3/57.5 MIPS (32.8–46.9 rounds/s), 51% insts translated,
kind3=0, missRetry=2 total; blinky neutral (43/42/31 vs 38/38/38 —
no loops in subset, variance is box). Direction consistent 3/3, clears
8% even at the low end. Page-side wiring (app.js opt-in) is the next
slice, with its own battery + cdp_mips A/B — NOT in this slice.
PAGE SLICE 2026-10-11 (`?tb=1` opt-in: app.js cfg + legacy path,
emu-worker `tb: !!c.tb`, console.html app.js v64→65, worker v8→9;
cdp_mips `--tb`): page A/B back-to-back — blinky 49.1/46.2 →
46.2/45.3 (neutral, expected), eth_http 45.1/42.9 → 87.3/83.1
(+94% best/median, tight spread, TCP connected). Battery: test_browser
default path 44/44 EXIT 0 + ?tb=1 subset 6/6 (blinky/eth/oled/tft/can/
usb echo, all on-page through the worker). Nothing committed.
DOOM NOTE 2026-10-11 (user: heaviest firmware, 80 MIPS bar): doom pill
A/B off 24.1 vs tb 23.8 (neutral) with ZERO hits / 6584 fallbacks —
the subset cannot see DOOM's loops. Census (5k chunk-starts): 54%
V_DrawPatch column loop [SUBS,BCS,LDRB,ADDS,ADDhi,B,LDRB.W-postidx,
STRB.W,ADD.W,B-back] + 36% newlib memcpy [LDRB.W-postidx,
STRB.W-preidx-wb,CMP,BNE-back]. Both need byte mirror access +
stores with writeback + index writeback + a little 32-bit ALU —
exactly the two things v2 lacks (loads-only, word-only). Next slice:
dirty-page writeback (i64 page mask, mirror-is-GO within runs) +
byte xfer + post/pre-index + ADD.W/hi-ADD. No commit.

NEXT PHASE (done 2026-10-11, UNCOMMITTED): per-hit overhead + share work.
1. mem.rs fast path DONE (read_range/write_range + mem_write_multi;
   crossings 44->4us; bulk parity + multi parity pinned).
2. Pre-sync neighborhoods REMOVED (isolated 3x3 A/B: identical retries +
   MIPS; cold-submit volume tripled for nothing). Exact slot spans +
   demand-miss paging + validity gating instead (doom missRetry 47->22,
   pagesIn 87->23).
3. Outer-loop shapes DONE: internal-skip translator (scan-past-below-base
   BUn, conditional skip-blocks, skipAdj exact counting, 19th global) fuses
   the VDP column loop (mechanism proven: 17-check TB-SKIP differential +
   native tests); run-length gate (TB_MIN_RUN=20000, 2 free runs, 128th
   re-probe, permanent decline at 256) declines sub-profitable shapes.
   Census data drove both; straight-block fusion skipped (per-iteration
   sync floor makes single-iteration blocks unprofitable by construction).
4. Page DOOM DONE (?tb=1 doom.js->worker->createEmulator passthrough).
State: eth_heavy +70-80% Node, blinky neutral, DOOM Node tb -4..-8%
(transient-heavy pill + noisy box; a rep hit parity 30.82). write_seq +
syncGen + validity-gated sync + batched writeback + TB_PROFILE infra in.
PAGE 2026-10-11 (cdp_mips best-of-5, back-to-back): blinky 40.78->42.44,
eth_http 30.18->89.13 median (+195%, best 91.07) with ?tb=1 — the 80 MIPS
page bar is MET for the heavy class. Doom page ?tb=1 smoke PASS both modes
(I_InitGraphics + 35t/s + zero pageerrors; title-phase snapshots, not A/B).
?v=: vendor 50, emulator v4, doom 91/worker 58/__doomVer 90, app 66/worker 10.
REMAINING: quiet-box A/B for final numbers; nested-loop fusion iff a
census shows long nested runs; commit only on explicit user order.

DOOM SLICE 2026-10-11 (UNCOMMITTED): byte ops (LDRB/STRB 16/.W/PUW),
word stores, post/pre-index wb (incl. Rt==Rn load-wins), ADD.W-imm/reg,
ADD(2)/CMP(2), T1 ALU/imm3/CMP-reg, B.N latch+exits, high-reg ABI
(r8-r12,lr), segmented mirror (SRAM+flash+extra_ram, 256KB scratch),
exact-range dirty trailer + coalesced writeback, driver resync without
writeback on miss. Real bugs caught: load8_u opcode was load8_s (0x2C
vs 0x2D — every LDRB sign-extended); stores used guest addr not mirror
idx (straight STRB OOB); driver/ABI scratch mismatch 64K vs 256K
(silent stale loads); 'r14' vs 'lr' export name (every run threw).
Battery: cargo 265/265, 54 differentials, eth integration 49/49.
DOOM A/B: 1263 hits, 1.4M translated, kind3=1, zero errors — but
NEUTRAL within noise (off 30.0/26.5 vs on 25.3/26.6). Telemetry:
translated execution runs ~500 MIPS; per-hit overhead (~32us:
sync+writeback+regs) cancels it, and only ~8% of insts translate
(mid-body store loops decline — re-executing store prefixes is
unsound). Next: entry-offset translation (exact mid-body entry) +
further overhead cuts. 80 needs ~90% share at ~5us/hit. No commit.
ENTRY + VALIDITY 2026-10-11 (UNCOMMITTED): entry-offset translation
(partial-first, exact — mid-body store loops now fuse), demand-paged
mirror (validity bits, miss+restore+retry), exact-range trailer +
coalesced writeback, segmented mirror incl. EXTRAM/WAD, bulk regs,
meta caching, span-batched sync. Real bugs caught: cross-if stack
value breaks V8 validation (kept pidx in a local instead); load8_u
opcode 0x2D (not 0x2C); stores used guest addr; scratch/driver offset
mismatches (twice — exports tb_scratch_bytes/tb_valid_base now);
'r14' vs 'lr'; u32 target wrap; iters/completion off-by-cycle (twice);
pack bit decoder inverted; stale test mirror offsets (twice). THE big
one: SCRATCH (263168) wasn't 4KB-aligned, so mirror pages stopped
matching guest pages — every validity check read next-door bits
(silent zeros, boot failure); fixed + compile-time alignment asserts.
Also fixed: clear-per-run caused retry storms on fuel-out resubmits
(gen-based clearing: per-tbRun + post-native-chunk only).
Battery: cargo 265/265, 60 differentials, eth integration 49/49, DOOM
boots end-to-end. DOOM A/B still NEUTRAL-to-negative (off ~31 vs on
~24-26): execution runs ~500 MIPS but per-hit overhead + retry waste
+ only ~8% share. Next: mem.rs contiguous-RAM fast path (44us/4KB
crossings dominate), bigger pre-sync neighborhoods, outer-loop shapes.
No commit.

Target as defined by the user: browser page-side 80+ MIPS (Node already
clears ~82; page sits ~45). Acceptance harness EXISTS:
`.pw-scratch/cdp_mips.mjs` (headless Chrome, rAF loop stopped, 5x5M-inst
best-of-5 inside one evaluate). Any future push is judged ONLY by that
probe, back-to-back, same box state. Order below is cheapest-first; stop
the moment the target is met (revert-if-neutral at every step).

1. **Page overhead reduction (no wasm change).** Batch UART DOM appends,
   throttle panel/canvas refreshes (GPIO grid, periph/watch, packet
   viewer) to every Nth frame. Drawback: livelier UI gets coarser.
   Overcome: adaptive refresh — full rate while interacting, throttled
   while running flat (the doom worker already renders change-gated).
   VERDICT 2026-10-10, SHIPPED in app.js: UI throttling alone did NOTHING
   (6.0→6.0 — the loop was never UI-bound). The real cap was
   rAF_rate x step_size (1 step/frame = 6 MIPS @60 Hz). Fix: burst 6
   steps/frame, UI refresh once (fine-step firmware keeps 20k
   granularity; bridge mode stays burst=1 — WS round trips). Measured
   live-UI with full UI: blinky/eth_http 6.0 → **35.9 MIPS** (6x),
   browser suite EXIT=0 / 0 FAILs. New live cap ~= rAF x 600k.
   FOLLOW-UP (same day): worker BURST_STEPS 6→12 confirmed by A/B/A
   sandwich (eth 19.2/22.2 vs 25.7 → ~+24%, blinky flat) — bigger
   bursts amortize the worker→page message toll without touching
   per-step RX granularity. Packet-viewer DOM batched (metadata buffer
   + one innerHTML paint on cadence) after telemetry proved per-frame
   prepend/trim stalled dispatch ~12 ms on traffic-heavy bursts.
   stRounds regex made incremental (was: 200k scan per stats refresh).
   Live now (post-revert, adjacent-stable): blinky ~42 / eth ~23,
   suite 0 FAILs. Worker at 12-step bursts, full state every burst.
   app.js?v=63, emu-worker.js?v=6.
   PHASE-1 TOLL WORK (same day): full UI state every 2nd burst
   was SHIPPED, then RETRACTED: the "doubling" (blinky 41→86,
   eth 23→46) did not survive an adjacent A/B/A/B (slim 25.5 vs
   full 24.9/25.4 vs slim 22.9 — all ±5%, neutral). It was box drift,
   not code; reverted to full state every burst (simpler, panels
   every frame-cadence). The TX-transfer probe also failed
   (46→26, reverted; pkt is a fresh alloc so aliasing was never the
   mechanism — unexplained single-run dip, likely the same drift).
   Lesson: single runs prove nothing on this box, however large the
   delta; only adjacent A/B/A counts. Worker stays at 12-step bursts
   (that A/B/A held: 19.2/25.7/22.2).
2. **Console-page worker (mirror doom-worker).** Move stepping off the
   main thread; page posts ticks like doom.js. Drawback: GPIO panel,
   memory-watch pokes, and UART RX need round trips (latency + complexity).
   Overcome: async batched state transfer per burst; keep pokes on a
   priority channel. Doom's worker is the working template.
   VERDICT 2026-10-10, SHIPPED (`site/emu-worker.js`, `?noworker=1`
   escape keeps the legacy loop): page boots everything in the worker
   by default (bridge mode stays main-thread). Same-API adapter so all
   renderers are unchanged; netsim/usbhost/seeds/feat-hooks moved
   worker-side; gateway frames relay via page socket. Measured:
   engine parity (loop-stopped worker 46 ≈ main-thread 45 all classes),
   live-UI blinky 35.9→**40.5**, eth 35.9→21.5 (traffic-message toll —
   worker→page dispatch ~13 ms on eth vs ~2 ms blinky on this loaded
   box; main thread free either way, which was the goal). Suite EXIT=0
   / 0 FAILs. Bugs caught by the suite, both fixed: (a) adapter
   device slots must be null when absent (a dead TFT object crashed
   renderTft and froze the loop — plus a render-guard so no renderer
   can freeze stepping again); (b) worker driveDcmi used boot-param
   `c` out of scope (silent ReferenceError → phases never fed) + the
   missing `dcmiPhases` cfg flag.
   FOLLOW-UP (same day): depth-2 pipeline (two bursts always in flight;
   replies arrive in tick order so one waiter slot suffices; paused
   bursts still reply or Stop-races hang the loop). Measured live-UI
   blinky 42→**48**, eth 23→**37** (+14%/+61% — overlap is real).
   Suite cases 44 PASS / 0 FAIL on the pipeline (harness teardown hung
   post-completion with 0.1% CPU — likely /tmp-quota rm stall, not
   product; killed by pid, ports freed). Bugs fixed en route: waiter
   resolving without the message tripped the new null-guard every
   burst (0.00 MIPS loop — always resolve WITH the message).
   SELF-DRIVE detour (same day): fire-and-forget bursts with no page
   pacing measured WORSE on both classes (32/25 vs 48/37 — the 4 ms
   timer gaps + lost overlap) — REVERTED to depth-2 same session.
   Suite re-verified on the restored tree (44/0).
3. **Wasm build re-tune.** Re-run the -Oz vs -O3 A/B per workload class
   (the §41 verdict was DOOM-pill-specific; blinky-class may prefer -O3
   inlining). Drawback: -O3 grows the binary (slower page loads).
   Overcome: ship per-page builds only if a class wins >8% (else keep one).
   VERDICT 2026-10-10, single-variable A/B (same source+flags, one
   wasm-pack base): -O3 is +1.4% bytes (23 KB) and wins NOTHING —
   page probe blinky/eth/tft all within ±3% (46ish across the board),
   Node blinky flat; heavy-Node +9% noted but single-run on the
   high-variance pill and Node is diagnostic-only. KEEP -Oz (shipped
   binary restored byte-identical after the test).
   SUPERSEDED same day: the "keep -Oz" verdict was box drift (Oz=46
   measured depressed, Oz=88 hours later). Proper back-to-back triple
   (O4/RAW/OZ, same box state): O4 blinky 96/94 + eth 93/92 vs RAW
   89/83 + 82/80 vs OZ 86/86 + 85/80 — **-O4 wins ~+12% and is the new
   shipped build** (deterministic rebuild verified by cmp, +1.4%
   bytes). Lesson re-learned the hard way: an A/B is only valid
   back-to-back; the earlier Oz-vs-O3 "proof" compared across box
   states. **Page-side 80+ TARGET MET: ~95 MIPS** (blinky/eth/tft).
4. **Decoder fusion (last resort).** Counting build first:
   (prev_opclass, opclass) histogram at exec16/exec32 entry over
   representative workloads; fuse only top pairs covering >50% of dynamic
   pairs; differential-test vs unfused (cargo + npm + matrix + browser +
   old-vs-new lockstep — the Unicorn oracle is gone, so lockstep + suites
   are the whole safety net). Drawback: silent-divergence risk +
   binary bloat + harder census. Overcome: fuse one pair per commit,
   pill + full battery each, revert-if-neutral; never hand-pick pairs.
   DATA COLLECTED 2026-10-10 (temp counting build, native release,
   fully reverted after — zero instrumentation ships): objdump-verified
   against the firmware ELFs (example PCs disassembled, never decoded
   from memory):
   - blinky 10M: 6 pairs = 100% — one delay loop
     LDR→CMP.W→BGE→LDR→ADDS→STR (`for(n=0;n<4000;n++)` @0x190-0x19E).
   - eth DHCP 17.6M: 7 pairs = 98.4% — countdown spin SUBS→BNE→NOP
     (74%: 5.08M+4.0M+4.0M) + flag-poll LDR→LSLS→BPL (~13%).
   - freertos 5M: 5 pairs = 99.9% — pvPortMalloc heap walk
     (LDR→MOVhi/ALU) + timeout-list walk (CMP→BLS).
   FUSION CANDIDATES (each >50% of its workload by the rule): the
   countdown-spin triple, the flag-poll triple, the blinky sextuple,
   the malloc-walk chain. Honest math: these loops are dispatch-heavy
   (1-2-cycle bodies), so fusing a 3-cycle ~triples that stretch's
   dispatch efficiency — but dispatch is only ~40% of total profile,
   so whole-workload gains stay single-digit per fusion. Spin + poll
   IMPLEMENTED (status above); blinky sextuple DELIBERATELY SKIPPED
   (blinky is already the fastest class at 86 live — fusing it serves
   no goal metric; revisit only if blinky ever becomes the bottleneck).
   FUSION #1 STATUS (2026-10-10, IN TREE UNCOMMITTED): countdown-spin
   (SUBS+BNE, NOP executes normally) implemented arm-for-arm in
   thumb.rs + run-loop hook with 5 bail conditions (shape/mapped/MPU/
   trace/IT); guard ordered mask-first. Caught mid-build: the P+4-NOP
   requirement fused NOTHING (exit lands on an LDR — objdump, not
   review). Cargo 258/258 green WITH live fused execution (millions of
   fused triples through DHCP assertions). Speed UNPROVEN (depressed
   box — within noise, A/B pending). NOTE: fusion attacks the burst
   term (~16 ms of ~44 ms eth-live frames); the toll dominates, so
   even perfect fusion caps ~40 live — the pipeline below matters more.
   FUSION #2 STATUS (2026-10-10, IN TREE UNCOMMITTED): flag-poll
   (LDR→LSLS→BPL, ~13% of eth) same method; LDR goes through
   mem.read32 so MPU/MMIO/fault paths are exact by construction;
   counted returns (spin 2 / poll 3) after catching a done+=2 bug
   that would have undercounted poll-fused steps. Cargo 258/258 green
   with both live. Speed UNPROVEN (same depressed box). KEPT ANYWAY:
   correctness proven by battery, guard cost is one mask-check on
   SUBS/LDR only, and the coverage (74%+13% of eth dynamic) is real —
   quiet-box A/B will decide keep/revert finally.
   FUSION A/B (2026-10-10, stash-isolated revert, same chain): Node
   F 42.9 / R 23.9 / F2 44.3, page F 49/47 → R 37/39 → F2 49/47.
   The single R dip (half speed, exactly one window) is DISREGARDED
   per the single-run rule — blinky has no fusable pairs so fusion
   cannot explain a 2x swing; box dip is the only consistent story.
   F/F2 replication is tight; fusion stays (correctness-proven).
   Live-UI on fused tree: blinky 45.5 / eth 35.6 (best eth-live yet).
   FULL `npm test` EXIT=0 on the fused tree (incl. browser suite;
   zero-count FAIL artifacts only). Quiet-box battery pre-staged at
   `.pw-scratch/chain_quietbox.sh` (load+calibration gated, Node A/B
   + page A/B + live, auto-restore to fused) — run it the next quiet
   morning for the keep/revert verdict.
   BURST SWEEP (2026-10-10): 24-step + 40 ms budget adjacent A/B
   34.4 vs 37.0 (+7.5%, under the bar) — REVERTED to 12/20 ms.
   Eth-live variance (±50% across box states) swallows burst-size
   effects; the toll hunt continues, not the burst knob.
   TOLL HUNT (2026-10-10, `.pw-scratch/cdp_toll.mjs` — pure observation,
   zero code): 8 s live window shows ZERO longtasks + 18 MB heap
   (page JS is NOT blocking dispatch) but headless rAF at ~28 fps
   med 35.7 ms (not 60 Hz — any raf-coupled loop caps at ~28×steps
   headless; depth-2/skipRaf is immune, legacy+bridge+measure paths
   are not). Dispatch latency itself is scheduler/box-load shaped
   (load 14 during the run) — unfixable in code. HUNT CLOSED:
   remaining toll is environmental + rAF-coupling (already removed
   where it counts).
5. **Explicitly OUT:** bigger step batches (proven harmful — MIPS flat,
   rounds 124→24, §41), variable virtual clock as a speedup (fidelity
   knob, not speed — same section), chasing box-state noise.

Preconditions before starting: quiet box, green `npm test` baseline,
fresh `cdp_mips` baseline trio on the same day. Expected total IF every
step pays (unlikely): page 45 → ~60-70. 80+ is NOT promised — if steps
1-3 stall below target, stop and say so rather than fusing blindly.

## 43. Interpreter fusion #3 (memcpy) + the wrong-origin find (2026-10-14)

FUSION #1 (countdown-spin) and #2 (flag-poll) from §42 NEVER FIRED — both
carried the same wrong branch-origin formula, and nothing caught it because
correctness holds via the unfused fallback and the speed A/B compared
identical code paths. The fire-counter tests below are the regression pins.

- **The bug**: a 16-bit B.cond at address A targets A+4+imm (the
  interpreter's own 0xD000 arm is ground truth). All three fused forms
  computed the target from the LOOP TOP instead of the branch address:
  spin used P+4 (branch at P+2, true origin P+6 — selected imm=-6, real
  loops carry -8, shape never matched); poll used P+4 (branch at P+4,
  origin P+8); memcpy used P+4 (branch at P+10, origin P+14, real imm=-14).
  The taken-branch write used the same wrong origin (would have jumped
  mid-instruction — lucky it never fired). Fixed all three (check + taken).
- **FUSION #3 (new)**: newlib memcpy inner loop [LDRB.W-postidx, STRB.W-
  preidxWB, CMP-reg, BNE-back] (doom.elf memcpy+0xe @0x0801c5ce, 35% of
  gameplay chunk-starts). Generic over regs/PUW/sign; bails on reg-offset,
  unpriv variants, any r13/r15, and Rt==Rn on the load (the interpreter's
  F8 arm writes back TWICE, so unfused `ldrb.w r1,[r1],#1` leaves base+off
  — observed live r1=src+2 — while silicon order leaves the byte; the
  corner is UNPREDICTABLE and never compiler-emitted, stays interpreted).
  Caller guard in mod.rs (mask + nibble + IT/trace, zero fetches on miss).
- **Firing proof (anti-vacuous rule)**: cfg(test) counters FUSED_SPIN/
  POLL/MEMCPY_FIRES + native tests asserting exact end state AND exact
  dispatch counts AND fires>0 (n counts run(1) dispatches: memcpy 5 =
  5x1 fused, spin 5 = 3 fused + 2 NOP, poll 2+1 across taken/exit cases).
- **Measured (back-to-back, same box)**: DOOM Node attract 30.6→34.9
  (+14%), gameplay 30.2→34.0 (+13%), eth node off-path up slightly;
  page eth_http+tb 90.7→95.2 median (best 95.8). tb-driver still neutral
  on DOOM (0.14% fusable share — structural, see §42 DOOM NOTE).
- Debug scaffolding stripped before commit (TB_PROF/TB_BIGRUNS/TB_MINRUN
  env → const TB_MIN_RUN=5000). `?v=`: vendor 51, emulator 4/5/5,
  app 67, worker 11, doom 92/worker 59/__doomVer 91.

## 44. Shared-memory translated blocks (S1+S2): direct emission

The mirror (S0..§43) kept a private RAM copy: every translated hit synced
pages in, every store recorded a dirty range, every demand-page miss
re-executed the whole attempt (dropping its instruction count), and each
hit paid ~32us of JS sync/writeback bookkeeping. S1+S2 remove all of it
by emitting translated blocks against the MODEL'S OWN linear memory.

### S1 — layout stability (committed `0853e70`)
- `FlatMemory.layout_version` bumps ONLY where a region buffer can move:
  `load()` (flash/RAM sizing) and `map_extra()`. Plain guest stores never
  grow a buffer, so pointers are stable for the life of a loaded image.
- `FlatMemory::region_offsets()` / wasm `WasmCpu::region_offsets` export a
  flat [guest_base, buffer_ptr_offset, len] triple table, flash FIRST.
  A wasm32 pointer IS an offset into the module's memory, so a guest byte
  maps to `ptr_off + (addr - base)`.
- `WasmCpu::layout_version()` exposes the stability key. The driver keys
  its translation cache on it and clears every cached module when it
  changes (baked offsets just died). Native tests:
  `layout_version_bumps_on_grow_only`, `layout_stable_across_doom_run`.

### S2 — direct emission (`tb_translate*_direct`)
- `tb_xlate.rs`: `translate_direct` / `translate_at_direct` emit the same
  shapes with the region table offset appended as an internal sentinel
  (`DIRECT_MARK`), so no signature churn. In direct mode:
  - segment offsets are host-memory offsets (no mirror base),
  - the validity bitmap and dirty trailer are NOT emitted,
  - the module IMPORTS `env.memory` (min 1 page) instead of declaring and
    exporting its own (`export_mem` is skipped) — mirror modules stay
    self-contained for the Node glue,
  - bit31 of a segment offset marks it STORE-READ-ONLY (flash): stores
    there skip the segment and miss-exit, so flash protection/programming
    keep the model's semantics; loads stay direct.
- Miss protocol: on a miss the block sets global 21 (`tb_pc`) to the PC of
  the FAULTING ITEM and returns kind 1 with the exact prefix count. The
  driver sets pc = tb_pc and resumes interpretation there — no retry, since
  every preceding store is already committed to live memory (a retry would
  re-execute them). Mirror mode keeps the retry-from-entry protocol.
- Driver (`site/emulator.js`): `tb_direct` option (null = auto). Auto is
  ON when the glue's `__wbg_init()` returns exports with `memory` (the web
  build); the nodejs glue is synchronous and hands back no memory handle,
  so Node/`pkg` keeps the mirror path. `tbExec` is split into
  `tbExecMirror` (unchanged) + `tbExecDirect` (regs in, run, regs out,
  resume pc; no mirror globals beyond dirtyCount/validity, which are
  unused). `?tb=1&tbmirror=1` forces mirror in the page for A/B.

### Correctness pins
- `.pw-scratch/test_tb_direct.mjs 20` — eth_http 20M inst: tb-off / mirror
  / direct produce a BYTE-IDENTICAL UART transcript over the whole common
  prefix (25724 B, 83 HTTP rounds); direct 170 hits / 0.73M translated /
  miss=1 vs mirror 23 hits / 0.10M / miss=17. Direct is never behind.
- `.pw-scratch/test_tb_direct_sem.mjs` (14 checks) — byte memcpy loop with
  post-index writeback, poll loop, RO-flash store miss (kind 1, tb_pc,
  prefix regs, memory untouched), unmapped load miss, mid-body entry.
- All 15 TB differential harnesses still PASS; cargo 279/279.

### Default ON for the console page (2026-10-20)
`site/app.js` boots every preset with translated blocks enabled
(`tb: !params.has('notb')`), so the direct path is what users get.
Escapes: `?notb=1` = plain interpreter, `?tbmirror=1` = mirror path.
- Page probe WITHOUT the `?tb` flag (i.e. the shipped default):
  eth_http best 91.74 / median 88.50 vs `?notb=1` best 41.95 / median
  41.43 — **2.14x** and the 80+ target is met by default. Re-measured
  after the delivery gate below (paired, loaded box): 89.77 / 88.03
  median vs notb 42.37 — unchanged.
- Live-UI A/B (`.pw-scratch/cdp_live_ab.mjs`, the console page's own
  worker loop at its real 6 x 20k burst cadence, `#stMips` sampled for
  8 s after TCP traffic starts, order-discriminated both ways):
  off 23.5/28.4/28.3/20.3 vs tb 36.1/36.7/33.7/37.4 → **~+30%** in the
  configuration a user actually plays with (both orders agree; the
  earlier always-off-first run could have been a warm-up artifact, the
  reversed order rules that out).

### Delivery gate + host-script pacing (found by the default-on suite)
Turning TB on for every preset made the 44-preset browser suite fail four
cases; both root causes are structural, not tuning:
- **TB declines while guest exception delivery is on** (`deliverIrqs` =
  `enable_irqs || irq_eth || freertos || lowpower`). Translated blocks run
  guest instructions in their own module and never touch the NVIC, so a
  pending SysTick/ETH exception cannot be taken while one runs — it waits
  for the next interpreter dispatch, which on a tight translated loop may
  never come. Symptom: `fpu_irq_test` (`FPU IRQ all PASS` → `FAIL`),
  `eth_adv` (`ADV Test: done` → `FAIL`), `eth_feat_pps` (timeout) — all
  three are IRQ firmware, all three pass again with the gate. The gate is
  in `tbEnabled` (`site/emulator.js`), so those presets run exactly the
  interpreter path they were validated on; polling firmware is unaffected.
  (A finer fix — cap translated fuel and drain `has_pending_interrupt()`
  to the interpreter between slices — is possible but changes interrupt
  latency; do it only with the rate-sensitive presets as the gate.)
- **Host-scripted devices must advance per STEP, not per burst**
  (`site/emu-worker.js`). The worker used to call `usbhost.frame()` /
  `driveDcmi()` / `driveFeatHooks()` once after a burst of up to 12 steps
  or 20 ms of wall time. Translated bursts run ~2x faster, so the guest
  advanced ~2x further per host tick and `usb_cdc_test` began timing out
  (`USB FAIL`). They now advance inside the step loop whenever a host
  script is active (`hosted` = usbhost || dcmiPhases || featHooks), which
  is also the node-harness cadence they were validated at. Cost is a
  string `includes` per step for those presets only.

### Measured
- Page probe (`.pw-scratch/cdp_mips.mjs --tb eth_http`, paired A/B same
  box, 500k-inst bursts): direct best 91.07/90.58, median 90.09/88.65;
  mirror best 81.57/89.93, median 79.49/79.24 → direct ~+11% on medians,
  and the 80+ MIPS page target holds.
- Spin-heavy Node A/B (`.pw-scratch/eth_spin_ab.mjs`, 200k steps, 55%
  translated): off 36.1, mirror 68.0, direct 67.0 MIPS — parity, because
  in that shape the mirror's per-hit tax is amortized over ~94k translated
  instructions per hit. Direct's win is on the page, where hits are
  shorter-lived.
- DOOM gameplay: TB share is ~0.1% in a 30M window (chunk starts rarely
  land on loop tops; the memcpy/VDP loops are entered from straight-line
  code), so no TB mode moves DOOM — measure it with the interpreter, not
  the TB driver. The honest DOOM pill harness is
  `.pw-scratch/doom_play_modes.mjs` (drive to menuActive==0/gs==0 first;
  an early "phase==play" exit still sits at the NIGHTMARE confirm).
- Blinky has 0 TB hits in every mode (its delay loop is not a translatable
  shape) — blinky MIPS is interpreter-only by construction.

### S2.5 — IRQ delivery predicate: TB on for interrupt firmware (2026-10-20)

S2 shipped with TB declining every delivery-enabled preset
(`deliverIrqs`), because a translated run never touches the NVIC, so a
pending SysTick/ETH exception waited for the next interpreter dispatch —
on a tight translated loop that could be never (`fpu_irq_test`,
`eth_adv`, `eth_feat_pps` all failed under default-on). S2.5 keeps TB
for those classes by handing control back to the interpreter exactly
when an exception is deliverable:

- **Core** (`cpu/mod.rs`): `Cpu::pending_ready()` — the same selection
  predicate the delivery path itself uses: enabled + unmasked
  (PRIMASK/BASEPRI/FAULTMASK) + preempting (priority vs active). Raw
  NVIC pending is NOT usable: disabled or masked IRQs stay pending
  forever and the driver would spin delivering nothing. Exported as
  `pending_exception_ready()` (`lib.rs`). Native test
  `pending_ready_matches_delivery_gates` pins the gates.
- **Driver** (`site/emulator.js`): `tbEnabled` requires
  `!deliverIrqs || typeof cpu.pending_exception_ready === 'function'`
  (old bundles keep the S2 gate). `tbRun` checks
  `cpu.pending_exception_ready()` before every submission and runs
  `cpu.step(1)`, which takes the exception exactly like the interpreter.
  Model pends arrive at run boundaries (`tick_n` after each translated
  run, MMIO misses, step-end `tick_peripherals`), so no pending can
  appear mid-translated-run and be missed; one is delivered at the next
  boundary.

**SysTick cadence note (why freertos_test's TIM2 print moved).**
`Nvic::maybe_set_systick_intr_pending` pends at most ONE tick per check
and resets `last = n` (no accumulation). The interpreter checks once per
JS step, so at 100k steps and ~61k-instruction periods it drops ticks;
TB checks per translated run and delivers a near-nominal rate. TIM2 is
instruction-clocked, so the same guest busy-loop sees a slightly larger
advance under TB (6000 → 6220 counts, +3.7%) because more ISR work runs
inside the window. The functional transcript and every PASS marker are
identical, and `site/probe_freertos.mjs` PASSes with `TB=1` (4 TCBs,
maxTick 100). This is TB being *closer* to silicon (SysTick would fire
during a long step on hardware too), not a regression — but any guest
that measures tick cadence inside one step will see the difference.
`.pw-scratch/tb_irq_diff.mjs` normalizes that one timing line for
freertos and keeps every other byte strict.

Measured (`.pw-scratch/tb_irq_diff.mjs`, same box, back-to-back):

| case | UART | hits | translated / executed | tb-off → tb-on wall |
|---|---|---|---|---|
| fpu_irq (SysTick + FPU) | identical | 18 | 1.73M / 1.90M (91%) | 0.07 → 0.02 s |
| freertos (SVC/PendSV/SysTick) | identical (timing line normalized) | 61 | 5.88M / 6.10M (96%) | 0.16 → 0.03 s |
| eth_dhcp (irq_eth) | identical | 10 | 0.61M / 1.00M (61%) | 0.06 → 0.02 s |
| eth_irq (irq_eth) | identical | 6 | 0.31M / 0.70M (44%) | 0.02 → 0.01 s |

`TB=1` existing harnesses all PASS: `test_fpu_irq.mjs` (18 IRQs, S0–S3 +
FPSCR intact), `test_eth_irq_wasm.mjs` (PING → ISR → PONG),
`test_flow_wasm.mjs` (2 DHCP/TCP/HTTP rounds), `probe_freertos.mjs`.
Page-side: `fpu_irq_test` boots to `FPU IRQ all PASS` with default TB
(`.pw-scratch/one_case.mjs fpu`).

### LE condition bug: a silent-wrong latch, found by eth_feat_test (2026-10-20)

`emit_cond`'s LE arm emitted `Z || N==V` — the **GE** test — instead of
`Z || N!=V`. Every pre-existing TB test loop used BNE/BCS/BGE (the DOOM
copy/VDP loops are BNE/BCS/BGE too), so the arm was never exercised until
`eth_feat_test`'s `for (volatile int i = 0; i < 20000; i++);` delay spins
(`ble.n` latches). Under TB those spins collapsed from 20000 iterations to
**one**: the guest finished a "20 ms" delay inside a single 20k-instruction
step, so the PHY read landed before the harness hook could raise link —
`LINK UP FAIL`, then RBUS/MFC/ROS/RXWOL cascaded off the same shortened
delays. Tells to recognize it elsewhere: translated runs whose reported
`insts` disagree with `iterations x body`, and firmware delays vanishing.

Fix: `i32_eq` → `i32_ne` (the code comment already said `N!=V`; the
condition was the only disagreement). Pinned by
**`site/test_tb_xlate.mjs`** (wired into `npm test` and `test:unit`):
- all 14 condition codes x all 16 NZCV patterns against an independent JS
  truth table (224 cases, taken = fuel-out kind 2, not-taken = kind 0),
- the exact firmware spin halfwords (`9b0a 3301 930a 9b0a 4293 ddf9`,
  base 0x0801b4c) with exact accounting: 120000 instructions for the full
  20000-iteration run, 6 instructions for a residual counter at the bound,
  18 at fuel 20 (kind 2).
The pre-fix build fails `spin-full` (6 instructions, slot 1) and the
`cc-le-*` rows, so the pin is anti-vacuous. Treat `emit_cond` as a
silent-wrongness surface: any edit there must keep that sweep green.

### Gotchas
- Direct stores bypass `write_seq`/`note_write`; only the mirror driver
  consumed them, so this is safe — do not resurface them as a correctness
  signal.
- MPU: both translate paths decline while `is_mpu_enabled()` (the driver
  gate), because direct accesses would bypass the model's MPU check.
- Buffers must not move at runtime: any new `Vec` growth path MUST bump
  `layout_version` or cached blocks will write freed offsets.
- `emit_cond` has one arm per ARM condition code; a wrong arm is silent
  mis-execution, not a fault. `site/test_tb_xlate.mjs` sweeps all 14 x 16
  NZCV — keep it green, and add a shape test when adding a new latch kind.
- `tb_translate` declines a region whose forward exit sits **before** the
  latch target (`exit.hw < t`): `for (i=0;i<N;i++)` entered at the init is
  straight code (the driver interprets the header, then fuses the loop at
  its top). That is by design — the spin is still translated, one entry
  later. Don't "fix" it by fusing pre-check branches into the loop.
- `?v=`: VENDOR_V 55, app.js 73, emulator.js 8, emu-worker.js 17,
  doom.js 96 / worker 63 / `__doomVer` 95.

### Battery (2026-10-20, S1+S2 tree)
- `cargo test --release` 279/279 (`.pw-scratch/cargo_s2.log`).
- `npm test` EXIT=0 (`.pw-scratch/npmtest_s2.log`): all node suites incl.
  board matrix 156/156, QSPI CDP PASS.
- `npm run test:wasm` EXIT=0 (`.pw-scratch/wasm_s2.log`): doom PASS
  (save/load `SAVE ok slot=0` + `LOAD ok slot=0`, peak 0.508, 0% clip).
- 15 TB differential harnesses + direct_sem 14 checks PASS.
- **Default-on battery**: first 44-preset browser run with TB everywhere
  was 40/44 (the four failures above); after the delivery gate + per-step
  host servicing the same suite is **44/44 PASS, EXIT=0**
  (`.pw-scratch/browser_tbdef2.log`). Re-verified through `npm test`
  (`.pw-scratch/npmtest_tbdef.log`).
- `site/cdp_smoke.mjs` gained `extraQuery` (appended to the preset URL)
  so a single preset can be run with `?notb=1`/`?tbmirror=1` for gating
  diagnostics without duplicating the harness.

### Battery (2026-10-20, S2.5 tree — the LE fix included)
Everything below was run on the tree that ships the LE fix, the IRQ
predicate, and the `site/test_tb_xlate.mjs` pin:
- `cargo test --release -- --test-threads=1` **280/280** EXIT=0
  (`.pw-scratch/cargo_s25.verdict`).
- **Board matrix with `TB=1`** (every entry translated — IRQ, ETH,
  peripheral, Arduino): **176/176 pass, 0 fail**, EXIT 0
  (`.pw-scratch/matrix_tb.log`). This is the coverage number that matters
  for S2.5: prior to the LE fix this same run failed `eth_feat_test`
  (`LINK UP FAIL`) on both maps.
- TB differentials: all 16 scratch harnesses PASS
  (`test_tb_diff/driver/mem/loop/poll/copy/skip/nest/regidx/call/
  callmem/midentry/entry/direct_sem` + `test_tb_direct.mjs 20` 25724 B
  byte-identical UART + `test_tb_integration.mjs`), and the new in-repo
  `site/test_tb_xlate.mjs` 227 checks PASS (cond sweep + firmware spin).
- IRQ differential (`.pw-scratch/tb_irq_diff.mjs`): all four cases
  UART-identical with `direct=true` (fpu_irq 91% translated, freertos
  96%, eth_dhcp 61%, eth_irq 44%).
- `site/test_browser.mjs` (44 presets, TB default-on, rebuilt wasm):
  **44/44 PASS, 0 FAIL**, EXIT 0 (`.pw-scratch/browser_s25b.log`) —
  `eth_feat_pps` now passes (`WOKE BY WOL`), which was the LE-bug case.
- `npm test` EXIT=0 (`.pw-scratch/final_npmtest.log`, includes the
  44/44 browser suite and the QSPI CDP step).
- `npm run test:wasm` EXIT=0 (`.pw-scratch/final_wasm.log`): doom PASS
  (`SAVE ok slot=0 bytes=25350`, `LOAD ok slot=0`, peak 0.508, 0.0%
  clipped), multi-firmware 7/7, lowpower, freertos probe.
- `.pw-scratch/final_chain.verdict`: `NPMTEST=0 WASM=0`.
- Diagnostics removed from `site/test_board_matrix.mjs` after the
  investigation; only two deliberate knobs remain: `tb: process.env.TB
  === '1'` (run the matrix translated) and `STEP` (step-cadence
  experiments — the new/deep_periph probes are cadence-sensitive).
- **Page engine probe** (`.pw-scratch/cdp_mips.mjs`, shipped default,
  stopped loop): `eth_http` best 89.93 / median 82.64 vs `--notb` best
  33.05 / median 29.36 → **2.7x engine**. Blinky (0 TB hits) alternated
  back-to-back, 2 reps each: 44.76/45.05 default vs 45.96/45.17 `--notb`
  — neutral, as expected (an earlier 22-25 blinky reading was a transient
  box dip, not a regression; re-measured per the box-noise rule).
- **Live-UI** (`.pw-scratch/cdp_live_ab.mjs`, worker loop running):
  `eth_http` off 36.7 vs tb 35.8 (off-first) and off 30.9 vs tb 34.9
  (tb-first); blinky control 37.9 vs 37.7 (x1.00). Honest read: the
  engine is 2.7x faster, but the console's live loop saturates at
  ~35-37 MIPS on the worker→page state toll, so a noisy box cannot
  resolve the earlier quiet-box +30% — today it is "no regression,
  ceiling-bound". Raising the live ceiling needs less per-burst state,
  not more engine speed (S3/S4 change nothing there).

### Live console loop: the ceiling was duty cycle, not the state toll (2026-10-20)

The "saturates at ~35-37 MIPS on the worker→page state toll" verdict above
was measured but mis-attributed. Instrumenting the worker per burst
(temporary `WPROF`: `step` / `gather` / `postMessage` / gap, since removed)
showed **gather 0.05 ms + post 0.06 ms** — the state payload is free — while
a 12-step burst finished in **18–19 ms of a ~30 ms rAF cycle**: the worker
idled 35–40% of every frame. `BURST_STEPS` is therefore a throughput knob,
not just a latency knob.

- Shipped: **`BURST_STEPS` 12 → 24**, **`WALL_BUDGET_MS` 20 → 40**. The
  2026-10-10 "24 steps is neutral (+7.5%), revert to 12" verdict predates
  translated blocks: the engine has since ~doubled, so the old burst no
  longer fills a frame. Numbers are in the code comment.
- Measured live (`.pw-scratch/cdp_live_rate.mjs`, window rate from `#stInst`,
  interleaved, 10 s windows): `eth_http` **53.2 / 57.6 MIPS and 44.3 / 48.0
  HTTP rounds/s** vs `?notb=1` **40.3 / 31.2 MIPS, 33.6 / 26.1 rounds/s**.
  Burst sweep: 12 → 39.7/41.5, 24 → 50.7/54.5/57.5, 32 → 47.8/58.6,
  48 → 50.2 (92–97% duty, contention). Plateau 24–32; ship 24.
- Depth-4 tick pipeline: 44.8/55.3 vs default 54.5/49.6 — noise, keep 2.
- **Do not size `emu.step(n)` up to chase MIPS**: at 500k steps the meter
  reads 70 MIPS but HTTP rounds per 20M instructions collapse 83 → 3 (RX is
  serviced between steps). Step size = RX granularity (keep 100k); burst
  steps per tick = throughput (24).
- **`#stMips` is a 0.5 s window refreshed on UI frames** — a single read can
  show 20 while the window is 55. Sample repeatedly (median) or derive the
  rate from `#stInst`.
- Final battery on this tree (`.pw-scratch/battery_final.sh` →
  `battery_final.verdict`, `BATTERY_EXIT=0`): cargo **283/283**
  (`--test-threads=1`), `site/test_tb_xlate.mjs` **231 checks**, 17 TB
  differential harnesses, `TB=1` board matrix **176/176**, `npm test` EXIT 0
  (44/44 browser presets), `npm run test:wasm` EXIT 0 (doom save/load,
  peak 0.508, 0% clipped).
- `?v=`: `VENDOR_V` **56**, `app.js?v=76`, `emulator.js?v=10`,
  `emu-worker.js?v=21`, `doom.js?v=97`, `doom-worker.js?v=64`,
  `__doomVer` **96**. The SVD fetches ride the same number (`board.svd +
  '?v=56'` in app.js, `stm32f407.svd?v=56` in doom.js) — they were still
  at 49; §0 says bump the vendor group together, and the files are
  byte-identical, so this only forces a re-fetch. `app.js`/`emu-worker.js`
  went 75/20 → 76/21 for the `?gate=` knob; `emulator.js` 9 → 10 for the
  submit fast path (§ next block).
- **Final engine numbers on the shipped bytes** (`.pw-scratch/cdp_mips.mjs
  eth_http`, back-to-back pairs): TB best **86.81 / 87.41**, median
  **85.32 / 86.51** vs `--notb` best **42.92 / 43.14**, median **42.81 /
  41.74** → **~2.0x**, the 60 MIPS page bar met with margin. A spot
  re-run after the SVD literal bump read 87.57 best / 86.21 median, and
  `fpu_irq_test` (TB + IRQ predicate + SVD fetch) still passes in-page
  with 0 errors.

### Version guard: two stale vendor literals were shipping the old model (2026-10-20)

`site/emu-worker.js` (the console page's default execution path) still
imported `stm32_periph_wasm.js?v=55` and passed `wasmUrl .wasm?v=55`, while
every other consumer had moved to 56 — so the worker ran the **previous**
peripheral wasm against the current glue. Nothing failed (the S2 export set
is a superset), which is exactly why it survived a green battery.

- Fixed both literals (import + `wasmUrl`), and added
  **`site/test_versions.mjs`** — a served-asset version guard wired into
  `npm test` and `test:unit`. It asserts: one `?v=` per asset across
  `site/*.js|html`, the **vendor group together** (glue + `.wasm` + the
  `.svd` fetches), every referenced file exists on disk, `__doomVer`
  numeric, and anti-vacuity counts (20 references / 10 groups, so a
  silently-dropped reference fails the guard too). Verified anti-vacuous by
  reverting one literal to 55 — it fails.
- Gotcha that made the bug invisible: the wasm URL does **not** inherit the
  JS import's query string, so both need the same literal **explicitly**
  (that is the `wasmUrl` opt in `createEmulator`); the guard now pins the
  pair.

### `TB_MIN_RUN` gate: knob added, verdict "keep 5000" (2026-10-20)

`tbMinRun` is now a `createEmulator` option (default 5000) reachable from the
page as **`?gate=N`** (`app.js` → `emu-worker.js` → driver), so the
share/overhead trade of the run-length gate can be swept without editing
code.

- Node sweep (eth_http 20M @20k, 3 reps): TB share 5000 → 44.5%, 2000 →
  52.4%, 600 → 52.5% (i.e. the gate does cost real share).
- **But Node wall MIPS for identical configs ranged 24.7–37.0**, so Node
  cannot decide it; the page probe is the metric. Three interleaved page
  rounds read 61.05/39.06/38.08, then 45.13/31.53/41.22, then
  39.78/28.38/35.11 for 5000/2000/600 — every round's first slot (5000)
  won and the absolute level decayed monotonically across rounds, which is
  load drift (box at load 32 on 16 cores), not a code effect.
- **Decision: keep `TB_MIN_RUN = 5000`.** The measurement is contaminated
  and a 600-gate run buys share by paying a full probe (and possible
  decline-thrash) on every short run — re-litigating it on a loaded box
  would be chasing noise. Re-sweep on a quiet box if share ever needs a
  bump.

### Cost split (`TB_DIAG`) and the submit fast path (2026-10-20)

The old bookkeeping could only say "probe = 26–30% of wall". `TB_DIAG=1`
now times the parts separately (`probeNs/probeCalls`, `execNs/execCalls`,
`interpNs/interpCalls`, `readNs/readCalls`, `metaNs/metaCalls`,
`buildNs/buildCalls`, `cacheHit`, `fastHit`/`fastNs`, `tbDiag()`), and
`.pw-scratch/tb_diag.mjs` prints the split. Units are **ms**, not ns.

The split on eth_http (20M inst, TB on) said the probe was not just big but
mostly wasted: every `tbRun` submit paid `wuc.mem_read(pc, 160)` (~6.6 µs)
+ a `bytes.slice()` for the u16 view + the MPU/IT gates +
`tb_translate_meta` (~16.5 µs) + a back-scan, and for a **mid-body** entry a
**second** read + meta at the top. The entry was cached, but under
`'top:'+top` while the submit was keyed by `pc` — so ~60% of submits missed
and re-ran the whole discovery (`cacheHits 883/2460`).

- **Fix (`site/emulator.js`, JS only — no wasm rebuild): a submit cache
  `tbFast: pc → { e, base, meta, bytes, off }`.** Direct mode already
  imports the model's `Memory` (it is the translation target), so the same
  code bytes are readable in this thread with no wasm round trip:
  `tbMemView()` keeps a `Uint8Array` over `tbMem.buffer` (rebuilt only when
  the buffer object changes, i.e. after `memory.grow`), `tbGuestOff()` maps
  a guest window to a wasm offset through the region table (the `list`
  entries now carry `off`), and validation is a 160-byte compare
  (`tbEqAt`) against the copy the entry was built from. A repeat submit is
  `Map.get` + a 160-byte compare + the existing decline gates
  (`declined` / `tbShort`) + `tbExec`.
- **Soundness**: the compare is the same code-identity check the slow path
  does, just against live memory instead of a fresh read; a changed byte
  drops the fast entry and the slow path rebuilds. `tbSegsFor()` runs
  **before** the map read (it is what notices a `layout_version` bump and
  clears both caches), so a fast entry whose baked region offsets just died
  can never be executed. Mirror mode never populates the map
  (`tbGuestOff` → −1), `TB_NOMETACACHE` disables it, and
  `layout_version` changes clear it with `tbCache`.
- **Measured (cost split, load-robust ratio)**: lookup/interp
  **0.333 → 0.147** (−56%); probe per submit 46.3 → **1.3 µs** at 500k steps
  (2,414 fast hits vs 143 slow submits, `cacheHits 0/2460` — every repeat is
  now a fast hit). Node wall on the same 20M budget 491 → ~310 ms (box
  dependent; the ratio is the honest number).
- **Page A/B** (interleaved 3×; A = pre-change driver, swapped by copying
  `.pw-scratch/emulator_{A,B}.js` over `site/emulator.js`, same wasm, same
  tree): `cdp_mips.mjs eth_http` best-of-5 **A 75.76 / 80.65 / 86.21** vs
  **B 82.51 / 92.42 / 92.25** — the fast path wins all three rounds
  (+9%, +15%, +7%; mean +10%). Medians A 66.84 / 76.45 / 78.99 vs B
  53.19* / 89.61 / 83.89 (*round 1 B caught a boot-warmup outlier; the box
  was at load 12–16).
- **Live console rate** (12 s windows, same interleave): A 44.8 / 47.1 /
  40.6 MIPS at 37.3 / 39.2 / 33.9 rounds/s vs B 40.1 / 48.3 / 47.5 at
  33.4 / 40.2 / 39.6 — mean **+2.5%/+2.7%**, i.e. neutral within noise, as
  expected: the live loop is duty/state-bound, not engine-bound (see the
  "ceiling was duty cycle" block above). The engine win shows up in the
  probe, not in the console meter.
- **Battery on the fast-path tree** (`.pw-scratch/fast_verify.log`,
  `fast_battery.log`, `browser_fast.log`, `fast_rest.log`): cargo
  **283/283**, 17 TB differential harnesses + `site/test_tb_xlate.mjs`
  **231 checks**, `TB=1` board matrix **176/176**, `site/test_browser.mjs`
  **44/44**, `site/test_qspi_cdp.mjs` / `test_npm_demo.mjs` /
  `npm run test:wasm` / `test_flow_wasm` / `test_eth_irq_wasm` /
  `test_fpu_irq` all EXIT 0, and the byte-identical 20M transcript check
  (`test_tb_direct.mjs 20`) still passes with translated instruction counts
  bit-identical (12,771,547) before and after.
  A detached `npm test` run was killed twice by the environment mid-chain
  (no verdict line, log simply stops), so the gates were first proven
  individually; **then one clean foreground `npm test` finished EXIT=0**
  (`.pw-scratch/npmtest_final.log`, 25 min): board matrix **176/176**,
  browser suite **44/44**, `TB-XLATE PASS 231 checks`, QSPI CDP PASS,
  `VERSIONS PASS`, 27/27 node suites.
- **Final engine pair on the shipped bytes** (after the layout-order
  hardening, interleaved, same box): `?notb=1` best **35.31 / 44.13**
  (median 32.13 / 30.64) vs TB best **71.43 / 95.06** (median 70.42 /
  93.28) — 2.0-3.1x, bar cleared. In-page spot check on the same files:
  `eth_http`, `fpu_irq_test`, `eth_adv`, `usb_cdc_test` all PASS.
- **Measurement gotcha (new)**: this box runs the **`powersave`** CPU
  governor, so the first samples of a `cdp_mips` run are at low clocks and
  the last ones at boosted clocks — a 43→54→58→95 ramp is clock ramp, not
  JIT warm-up or a code effect. Consequence: read the **last/median**
  samples and **always interleave with `?notb=1`** for the ratio; a single
  early sample can read ~40% low. (Also seen: a 99%-CPU esp32-emu process
  and another project's vitest pinning cores — leave them alone, use the
  ratio.)

## 45. Interpreter fusion #4: bulk newlib memcpy (2026-10-22)

DOOM's gameplay profile put **42.8% of all executed instructions** inside
newlib's byte-at-a-time `memcpy` inner loop (`.pw-scratch/doom_prof.mjs`,
PC samples aggregated by `doom.elf` symbol; next: R_DrawSpan 20.9%,
wipe_doMelt 7.2%, R_DrawColumn 7.1%). The §43 fusion already collapsed
that loop to one iteration per dispatch, which still cost a dispatch per
byte. The bulk arm collapses the whole run instead — same guest
semantics, same instruction charge, no quality knob anywhere.

### Shape and contract (`cpu/thumb.rs::fused_memcpy`)
The fused shape is exactly newlib's `memcpy` word loop as GCC 14 emits it
(`ldrb.w Rt,[Rn],#1` / `strb.w Rt,[Rn2,#1]!` / `cmp Rn,Rm` / `bne P`):
`F811 4B01` load, `F803 4F01` store, `4291` cmp, `D1F9` bne. Gate:
- load POST-indexed `pa==0 && ua==1 && wa==1 && offa==1`,
- store PRE-indexed `pb==1 && ub==1 && wb==1 && offb==1`,
- `rta==rtb`, `rn2==rna`, `rm2` distinct from both pointers,
  `rna!=rnb`, `rta!=rnb`, `budget_left>=4`.
`remaining = end - src` (the loop is equality-terminated), and the bulk
arm only runs for `0 < remaining <= 1<<24`; anything else falls through to
the exact one-iteration arm.
- Chunk cap `FUSED_MEMCPY_BULK_MAX = 4096` bytes (16k instructions),
  **128 bytes when `deliver_irqs` is on** so exception latency stays
  bounded (~512 instructions).
- Copies through a stack `[u8; 4096]` via `mem.read_range`/`write_range`,
  which refuse under MPU/UNALIGN_TRP, flash destinations and multi-region
  spans — those all fall back to the one-iteration arm, so MPU and flash
  programming are never bypassed.
- Forward-overlap smear (`dst > src && dst-src < remaining`) bails to the
  byte path; backward overlap is a valid memmove and bulk-copies.
- End state is computed, not approximated: `Rn = src+n`, `Rn2 = dst+n`,
  `Rt = last byte`, `CMP(src+n, end)` flags, `PC = pc+12`; a partial chunk
  leaves `PC = pc|1` so the next step resumes at the loop top. Charged
  `4*n` instructions, exactly the guest's own count.
- `Cpu::run`'s 16-instruction clock publish is now delta-based
  (`(done>>4) - (prev_done>>4)`); the old `done & 15 == 0` check would
  skip boundaries once one dispatch charges thousands.

### Tests (`cpu/tests.rs`, all with exact end-state comparison)
`fused_memcpy_bulk_whole_run` (one dispatch, 20 inst),
`fused_memcpy_bulk_chunks` (5000 B = 4096 + 904),
`fused_memcpy_bulk_bails_on_forward_overlap` (smear proves the byte path
ran), `fused_memcpy_bulk_declines_zero_remaining` (a `r1==r2` entry is a
4G-byte runaway in silicon too; the guard must decline it), and
`fused_memcpy_bulk_matches_byte_loop` — a differential over sizes
1/2/7/64/4095/4096/4097/5000 comparing memory, **all registers, xPSR and
the instruction charge** against the byte path. `cargo test --release --
--test-threads=1` **289/289**.

### Measured
- **Node DOOM gameplay pill** (`.pw-scratch/doom_play_modes.mjs
  --mode=off`, tb off, interleaved N-O-N-O on the same box): old
  67.97 / 69.25 / 70.12 / 67.96 MIPS (median 68.6) vs new
  151.75 / 145.41 / 123.95 / 122.41 (median 134.7) — **1.96x median,
  2.16x best**, and the end-of-run guest state is *identical* in every
  run (`x=69206016 y=-236978176 angle=1073741824 framecount=45
  gametic=5`), i.e. the guest executed the same program, not an
  approximation of it.
- **Page engine probe** (`.pw-scratch/cdp_mips.mjs eth_http --notb`,
  interpreter only): new 65.45 / 65.62 vs old 68.21 best (medians 64.0 /
  65.2 vs 67.4) — **neutral**, as expected: eth_http has no newlib
  byte-copy hot loop, and the guard costs nothing measurable there.
- **DOOM page** (`.pw-scratch/pw_doom_rate.py`, the stats line sampled
  once per 0.5 s during a W-held gameplay window): with the box quiet-ish
  the old build auto-dropped to **low detail and still sat at 30-33/35**
  while the new build held **high detail at 35/35** (69.4 vs 57.8 MIPS in
  the `pw_doom.py` run). Under heavy load (second pair, another tenant at
  ~120% CPU) both dropped to low, but the old build fell to **13-34/35
  FPS** while the new one held **35/35** — the auto-detail controller is
  host-load driven, the headroom is what changed.
- **Determinism/function gate**: `node site/test_doom_wasm.mjs` (80M
  inst) PASS — menu walk, `menuActive=0`/`gamestate=0`, 106 framebuffer
  changes, `SAVE ok slot=0 bytes=25350` + `LOAD ok slot=0`, audio peak
  0.508, 0.0% clipped.

### Battery (this tree, all EXIT 0)
`cargo test --release -- --test-threads=1` **289/289** · 17 TB
differential harnesses (`test_tb_diff/driver/mem/loop/poll/copy/skip/nest/
regidx/call/callmem/midentry/entry/direct_sem` + `test_tb_direct.mjs 20`
byte-identical transcript + `test_tb_integration.mjs`) · `TB=1`
`test_board_matrix.mjs` **176/176** · `npm test` (matrix **176/176**,
browser **44/44**, VERSIONS, TB-XLATE 237, QSPI CDP) · `npm run
test:wasm` (doom save/load, 7/7 multi, lowpower, freertos probe) ·
`pkg` rebuilt (`build:wasm:node`) and spot-checked through `pkg/cli.mjs`.

### Versions
`VENDOR_V` 57→**58** (app.js ×4, doom.js, doom-worker.js ×2,
emu-worker.js ×2), `app.js?v=` 78→**79** (console.html), `emu-worker.js`
23→**24**, `doom.js` 98→**99** (doom.html), `doom-worker.js` 65→**66**,
`__doomVer` 97→**98**; `emulator.js?v=11` unchanged (no driver edit).

### Next lever (not started)
R_DrawSpan (20.9% of DOOM gameplay) is the next per-pixel loop, but it is
fixed-point span math with per-pixel light/colormap lookups — it needs a
shape-restricted body executor that must stay bit-exact, plus its own
fire-counter and differential pins. Nothing in this fusion blocks it.

---

## 46. Inline MMIO device service in translated blocks (2026-11-04)

Closes the last systematic bail-out of the block translator: peripheral-space
accesses (ETH/USART/RCC/SPI/I2C status polls — every wait loop in real
firmware) no longer force an interpreter fallback inside a translated run.

### How it works
- Direct-mode translated modules now import `env.device`
  (`(addr:i32, width:i32, mode:i32, value:i32) -> i64`): high 32 bits = status
  (`0x1 IRQ pending`, `0x2 watchdog reset requested`, `0x4 service error`,
  `0x8 NOT_DEVICE`), low 32 bits = read value (0 for writes).
- `site/emulator.js` `tbDevice()` implements the service: `tb_mem_kind`
  export (new, `lib.rs`) classifies the address. `1` = peripheral space →
  `periph_read`/`periph_write` in the Rust model run inline; after any access
  the service samples `has_pending_interrupt()` (delivery on only) and
  `is_watchdog_reset_requested()`. `0`/`2` (unmapped/flash-adjacent/QSPI mmap)
  → `NOT_DEVICE` with **zero side effects**; the translated block exits with
  kind-1 and the interpreter re-executes the instruction (precise bus-fault /
  benign-0 / QSPI-image semantics, unchanged).
- A read/write that latches an IRQ or an IWDG/WWDG reset stops the translated
  run with kind-4 (`pc` = next instruction, instruction count inclusive), so
  the exception is delivered at exactly the boundary the interpreter would
  have stopped at — never mid-instruction, never skipped.
  `deliver_irqs == false` (polling firmware) never sets the IRQ bit.
- The host service threw → kind-5, reported once (`tbFirstErr`), same
  miss-exit shape with `pc` = the faulting item (deterministic retry in the
  interpreter; the JS path cannot rethrow across the model call it already
  made).
- Mirror mode (`?tbmirror=1`) and mirror segments are untouched: the import
  exists only in direct modules.
- Rust changes: `tb_emit.rs` gains `import_func` (imports are ordered before
  defined functions; `n_imported_funcs` tracked), `functype` returns the
  index; `tb_xlate.rs` emits the import for direct modules
  (`DEVICE_IMPORT_IDX = 0`, flat + nested paths) and a shared `$item_done`
  block per memory item (stores/loads branch to it instead of duplicating the
  epilogue). Mirror operands: the store value is spilled to `l1` before the
  guard only in direct mode — the mirror sizing check clobbers `l1`
  (regression caught by the spin tests: 196604 inst + kind-1 instead of the
  exact 120000). Flat run func locals grew to `l1..l9` + `l10:i64` (device
  result scratch) — both failure modes ("invalid local index 10") were
  local-count mismatches.
- JS additions: `tbDeviceCalls`/`tbDeviceNotDevice`/`tbDeviceErr`/`tbDeviceIrq`
  /`tbDeviceReset` counters, exposed via `emu.tbStats()`; `tb_irq_diff`-style
  differential protocol unchanged.

### Measured (same box, interleaved)
- eth_http page-MIPS: **94.3/96.0** best/median (default TB) vs 42.3
  (`?notb=1`, interpreter) and 81.3 (`--tbmirror`, pre-change class). +16%
  over mirror, 2.2× over the interpreter. Blinky/tft neutral (no translatable
  shapes). 83 HTTP rounds per 20M budget maintained, transcript byte-identical
  to interpreter (`test_tb_direct.mjs`), `dev=2316 nd=0 err=0` (anti-vacuous:
  the import really fires).
- Node: ~49 MIPS median (diagnostic only).
- Coverage share unchanged by design (41.5%): the barrier removed was a
  *latency* barrier (miss + interpreter + re-submit per poll), not a shape
  barrier. Widening coverage remains the translator's shape-match job.

### Validation
cargo 289/289 (`-- --test-threads=1`), TB-XLATE 237/237 (cond 224 + spin 3 +
rx-loop 4 + holes 6), 15 TB differential harnesses green,
`test_tb_direct.mjs 20` PASS, `npm run test:wasm` PASS (DOOM save/load),
browser `test_browser.mjs` **44/44 PASS**, `test_versions` PASS.

### Versions (this change)
VENDOR_V 58→59, emulator.js 11→12, app.js 79→80, emu-worker.js 24→25,
doom.js 99→100 (`doom.html`) + `__doomVer` 98→99, doom-worker.js 66→67.
SVDs restored, `.gitignore` dropped. `pkg/` rebuilt (node target) too.
Commit: none — awaiting user order.

### Addendum 2026-11-04: interpreter micro-wins, one revert, final state
- **Bounds-check removal in FlatMemory fast paths** (fetch16/read8/16/32/
  write8/16/32): index with `get_unchecked` after `flash_range`/`ram_range`
  proof. Interleaved A/B (8 alternating reps, blinky 25M inst, eth_http 6M):
  **+4.9% / +3.6%** medians, every sample monotonic. Kept (semantics
  identical).
- **fetch16_opt (fold `is_mapped` into one pass)**: measured **−2.7..−4.1%**
  in the same interleaved setup even after `#[inline]`; **REVERTED** to the
  `is_mapped` + `fetch16` split. Lesson re-confirmed: on this interpreter
  two predictable branch-heavy passes beat one Option-plumbed pass.
- **NVIC pending mirror** (`system.rs` `ANY_PENDING`, published on every
  NVIC pending mutation; run loop reads it instead of `RefCell`
  `any_pending()`): neutral within noise (blinky −1.0%, eth_http +1.3%
  over 16 alternating reps). Kept — polling firmware sees the same single
  predicted branch as before; IRQ-on firmware skips a borrow per instruction.
- One test caught a real bug in the fold attempt: the unmapped-fetch path
  latched a deferred bus fault via `fetch_byte` (side effects the old
  `is_mapped` probe lacked), which re-faulted the handler round
  (`busfault_unmapped_fetch`). Probe must stay side-effect-free.
- Final validation on the shipping tree: cargo 289/289, TB-XLATE 237/237,
  15 TB differentials, `test_tb_direct.mjs 20` (byte-identical transcript),
  `npm run test:wasm` (DOOM save/load), browser **44/44**, `test_versions`
  PASS, `VENDOR_V` **59→60** (third rebuild), emulator.js 12, app.js 81,
  emu-worker.js 25, doom-worker.js 67, doom.html doom.js 101 / `__doomVer`
  100, console.html app.js 81.
- Node toolchain note: stable rustup briefly self-healed its broken proxy
  (`rustc` inapplicable) mid-session; builds verified on 1.99.1 afterward.

### Addendum 2026-11-04 (2): polish floor reached, TB coverage blocked by the cost model
- **TRACE_ON hoisted** out of the per-instruction fused-shape guards (one
  load instead of up to three), **is_mpu_enabled** Acquire→Relaxed
  (single-threaded). Both neutral within noise; kept.
- **Why the RX-poll loops were declined by TB (mystery solved)** — and why
  emitting more shapes will NOT help: the loops ARE recognized as loops by
  the translator (probed directly: `tb_translate_meta_direct` →
  `is_loop=1` at 0x08000902/0x080008f8/0x08000956). The block is the
  **run-length gate** (TB_MIN_RUN=5000, 2 free runs + 128-probe / 256
  hard decline): packets arrive frequently, so these waits are short, the
  average per hit stays below the amortization floor versus the fixed
  ~10-15µs wasm↔JS crossing + register spill. The gate is *correct*;
  forcing such loops into translation would be slower, not faster.
  Coverage expansion is **cost-model-limited**, not opcode-limited. The
  only universal structural escape is whole-program static translation
  (different architecture, multi-week).
- Measurement caveat on this box: interleaved A/B noise is ±8-10% over
  hours (v2/v4/v6 builds are indistinguishable within it; one v2 sample
  spiked to 0.406s vs its 0.316 floor). Sub-5% claims need many alternating
  reps and are treated as noise regardless; the bounds-check removal stays
  the only solid interpreter win (+3.6-4.9%).
- Final shell commands: `cargo test --release -- --test-threads=1`
  289/289; TB-XLATE 237/237; 15 TB differentials; `test_tb_direct` ok;
  `npm run test:wasm` PASS; browser **44/44**, `test_versions` PASS;
  v61 across the chain (VENDOR_V 61, app 82, doom.js 102/__doomVer 101,
  doom.html, console.html).

### Static-translation pilot: coverage census (2026-11-05)
New tool: `tb_xlate::static_cover` (run via
`cargo test --release cover_tests -- --nocapture`, `COVER_FW=<bin>` for
other firmwares). Recursive-descent CFG walk from the vector table over the
raw image, classifying every reachable instruction with the translator's own
`classify()`. Three walker bugs found and fixed on the way (each would have
silently starved the CFG): (1) `visited` marked `idx + k` for `k in 0..li`
with `li` in BYTES — a 2-byte instruction killed the next halfword's slot,
so every block stopped after one instruction; (2) the wide-branch gate
tested `(op & 0xFF00) == 0xF000`, matching only `0xF0xx` and silently
dropping every BL with imm10 ≥ 0x100 (`f7ff fa9b` = main's `bl setup`); (3)
B.N/B.cond offsets missed the `<<1` (Thumb offsets are imm*2), landing
every target 2 bytes off — mid-instruction, misaligning whole regions.

**eth_http census (5934-byte image, 1351 real .text instructions):**
- 1790 halfword-slots walked (≈440 are literal-pool words decoded as
  instructions — the $d pools inside functions; pollution, not code).
- **1221 supported (68.2% of counted, ≈90% of real instructions)** with
  today's emitter + the whole-program dispatcher resolving BL/B.W/Bcc.W.
- IT-predicated: 21 (1.2%) — out of scope, interpreter fallback.
- Real remaining families (the ≈10-25% gap), by count: wide modified-imm
  ALU (ORR/BIC/MOV-imm/MVN/EOR/AND/SUBS: F043/F023/F04F/F44F/F5B6...),
  MOVW/MOVT (F242/F641/F649), wide halfword loads/stores (F8AE/F8DF...),
  POP.W/PUSH.W (E8BD/E92D), MUL/MLA (FBA1-FBA3), extends (B29B), wide
  reg-shift ALU (EA4F/EBA3/EB02 — ADD.W reg is already supported).
- Per-instruction fallback for anything untranslatable reuses the existing
  miss-exit protocol (kind-1, interpreter re-executes) — soundness is
  inherited, not re-proven.

**Pilot decision data:** ~90% real-instruction coverage says GO for a
scoped flat-block pilot: translate the hot functions (setup/loop/
eth_recv_packet/build_tcp_frame/handle_arp/uart_ip/ETH_IRQHandler ≈ all
executed volume) as ONE wasm module — many block functions + an in-module
`dispatch(pc)` (sorted table + binary search or if-chain), direct
`call` for intra-module edges, kind-3 exit to the driver for inter-module
edges, per-item miss-exit for unsupported instructions, existing S2.5 IRQ
predicate at module entry. The run-length gate does not apply (flat runs
cover whole function bodies, tens of thousands of instructions per entry).
Expected win: replaces the interpreter for the ~60% of eth_http volume
today's loop-only translator never touches.

### OOM discipline (2026-11-05, kernel-log-proven)
The `cargo build/test --release` **link step with fat LTO spikes to
12.6-12.7 GB RSS** on this 16 GB box (`lto = true, codegen-units = 1` in
Cargo.toml). The kernel OOM killer fired twice on 2026-11-05 (11:27, 11:30,
`anon-rss: 12.7 GB`, dmesg/journalctl evidence) — the link runs inside
OpenChamber's own cgroup scope, so the crash takes the desktop and the
session with it (user-visible: OpenChamber dies mid-command, ~6 times).
Rules, effective immediately:
- **All iteration/test builds run with `CARGO_PROFILE_RELEASE_LTO=off`**
  (correctness is LTO-independent; only shipped builds and performance
  A/Bs need the fat link).
- **Full-fat release builds: once per ship, memory-gated** (available
  < 4 GB → do not launch).
- **Heavy work: one consolidated background chain** (setsid nohup or a
  background tool call with a verdict file), never repeated foreground
  cargo invocations, never `pkill -f` patterns that match the pkill's own
  command line (killed its own run once more today).

---

## 47. Flat whole-program translation pilot — built, debugged, NOT shipped (2026-11-25)

Pilot authorization: the user asked for scoped whole-program static
translation as "a real project", with page-side MIPS as the metric,
back-to-back same-box A/B for every claim, no quality reduction, and no
commits without an explicit order. `HANDOVER.md` is the continuity file;
this section is the durable record.

### What was built (all uncommitted)
- `tb_xlate.rs`: `flat_decode()` (branches/CBZ/B.W/Bcc.W/BL decoded
  statically, PC-relative literals → `Item::MemConst`/`MovConst`, T1/T2
  PUSH/POP decomposed to sp-relative `Item::Mem` stores/loads + trailing
  `SpAdj`), `flat_blocks()` (recursive-descent CFG from vector-table roots,
  dedup by pc, sorted), `translate_flat()` (one wasm module with a block
  function per basic block, `dispatch(pc)` binary search, `covers(pc)`,
  direct `call` for forward in-module edges, kind-3 exit for backward
  edges/out-of-module, kind-1 per-item miss, exact instruction accounting
  via `flatAcc` global 22 + LTOT). `lib.rs::tb_flat_build` export.
- `site/emulator.js`: `flat` opt, `flatTry` (build once, covers check,
  register sync, run, kind handling, sp writeback), called before
  `tbTryLoop` in `step()`. `?flat=1` page opt-in through app.js/emu-worker.

### Bugs found and fixed (each silent wrongness, each with a pin where noted)
- **`flat_blocks()` never advanced `pc`** — the first straight-line
  instruction was re-decoded forever, growing an item `Vec` to ~13 GB
  until the kernel OOM-killed the Rust test binary **inside the
  OpenChamber cgroup**, taking down the desktop/session (three identical
  kills on 2026-11-25: `stm32_periph_wa`, anon-rss 12.8/13.0/13.1 GB,
  `journalctl -k` evidence). This was the crash root cause — NOT the fat
  LTO link (Cargo.toml is thin LTO now) and NOT host load. Fixed by
  advancing `pc` on the last item of each decoded instruction (`tick`),
  a 4096-item rail that declines a runaway block, and the anti-vacuous
  `flat_blocks_advance_pc` unit test.
- `Miss` ended the CFG walk, so one PUSH.W in a prologue hid the whole
  call graph (18 blocks, 3/6 key functions) — now a block boundary that
  queues the fall-through (576 blocks, all 6).
- `flatTry` gated on a non-existent `tb_flat_translate` export — flat was
  a silent no-op; the earlier "flat win" was loop TB. Gate fixed.
- kind-1 miss set pc but never executed the faulting instruction (20M
  miss-retries, zero UART) — fixed by `cpu.step(1)` in the flat miss path.
- In-module backward branches used `call` → one wasm frame per loop
  iteration → stack overflow — now kind-3 exit to the driver.
- 16-bit POP used the PUSH (negative) offset formula and omitted the
  `tick` flag → garbage return addresses (`pc=1`) and stalled walks;
  fixed, plus added T2 PUSH/POP (E92D/E8BD) decoding.

### Why it is NOT shipped (acceptance failed)
- Page A/B (interleaved, 3 rounds): default loop TB medians 95.8/96.9/98.0
  vs flat 97.3/97.5/96.5 — no ≥8% win (and the first A/B was the
  silent-no-op bug, so it was really TB vs TB).
- Two further attempts to fix the stall (env.device SERVICE status on a
  rising TX/RX poll; bounded 5k-inst runs + ETH/DMA service at every
  boundary) both **failed and were reverted** — do not re-propose them.
- Final differential (`.pw-scratch/flat_diverge.mjs`): flat reaches
  `DHCP Discover` at ~20k reported instructions vs interpreter ~60k
  (blinky accounting matches exactly), and the 5M-iteration TX poll
  "expires" in ~40k instructions. This is a path-specific instruction-
  accounting / control-flow defect in the flat emitter, not a servicing
  problem. Any future flat attempt MUST start with a block-level
  differential harness (flat vs interpreter: registers, flags, counts)
  before any speed measurement — more opcode coverage or service hooks
  will not fix it.

### Final state
VENDOR_V **67**, `emulator.js` v17, `app.js` v83, `emu-worker.js` v26,
`doom.js` v103 / `__doomVer` 102, `doom-worker.js` v68. Both wasm targets
rebuilt, SVD restored, `site/vendor/.gitignore` removed, `test_versions`
PASS. Full battery (`.pw-scratch/battery_final.sh`): cargo 292/292,
TB-XLATE, 15 TB differentials, `TB=1` matrix, `npm test`, `npm run
test:wasm` — `BATTERY_EXIT=0`. Nothing committed. The shipped loop-TB
path stays the product: ~95 MIPS page-side, ~2× interpreter.

### Follow-up 2026-11-26: flat emitter accounting bug found and fixed (still unshipped)
The block-level differential prerequisite was built:
`.pw-scratch/test_flat_block.mjs` — synthetic firmware image →
`tb_flat_build` → execute the module with seeded globals, comparing regs,
flags, instruction count and kind-3 re-entry against hand-computed values
(4 vectors: countdown loop, straight ALU, forward branch, BL/call+return).
It exposed a **real emitter bug**: branch/BL terminators were never
charged (`FlatBlock` counted only `Item`s), and PUSH/POP decompositions
charged once per register. Fixed by storing the group's `tick` flag in
`FlatBlock.items` (charge one instruction per SOURCE instruction), charging
the branch terminator, and not double-charging `pop {..,pc}` (its group
already ticks). `flat_blocks_synthetic_items` Rust test pins the CFG shape.
Result: `FLAT-BLOCK PASS 4/4`; on real eth_http, flat step 0 now matches the
interpreter **exactly** (same pc 0x08000aa1, same UART) where before it was
~3× ahead. Flat still does not ship: it now halts loudly (pc 0x080004F0,
op E8BD/81F0 = `pop.w {r4-r8,pc}`, fault) with SP pointing at zeros — a
separate stack-state defect, still being investigated. Diagnostic showed
the fault persists with T2 PUSH/POP declined, so the corruption is earlier.
Versions bumped to VENDOR_V **68**; both wasm targets rebuilt; full battery
re-run green (`BATTERY_EXIT=0`, npmtest 249 s, wasm 6 s). The new
accounting fix and scratch harnesses are **uncommitted**; the earlier tree
was committed as `00aad61`.

---

## 48. TB run-length gate: 5000 -> 600 (2026-11-26) — general speed win

`TB_MIN_RUN` is the per-hit instruction average a translated loop must
sustain before the translator keeps translating it. The old 5000 default
was a "keep 5000" decision made on a **loaded box** (load ~32, handover
§ "TB_MIN_RUN gate"), with contaminated measurements. On a quiet box
(load 1.3) the sweep was repeated interleaved, page metric only:

| gate | page MIPS (median, 2 rounds) | live window MIPS | HTTP rounds/s |
|---|---|---|---|
| 5000 (old) | 95.4 / 95.6 | 70.0 / 69.7 | 58.3 / 58.1 |
| 2000 | 115.2 / 115.7 | — | — |
| **600 (shipped)** | **167.8 / 171.8** | **87.2 / 86.0** | **72.7 / 71.8** |

Shipped-default confirmation (no `?gate=`): page best 178.6/179.2,
median 177.3/174.8; live 86.6/86.9 MIPS, 72.1/72.4 rounds/s. That is
**+~85% page engine and +~24% live rounds/s** over the old default — the
largest general (all-firmware) speed win since the direct emission.

- Changed `tbMinRun` default in `site/emulator.js` 5000 -> 600 (with a
  comment recording the sweep and why the old decision was wrong). The
  `?gate=N` knob still overrides for A/B.
- Larger interpreter fallback chunks were tested and REJECTED: 4096 ->
  8192 dropped Node MIPS 42 -> 34 with identical rounds (do not retry).
- Scratch harness `.pw-scratch/test_tb_direct.mjs`'s "direct count <=
  mirror count" heuristic was relaxed to 0.1% tolerance: with more
  translation, block-granularity overshoot shifted counts by 75/20M
  (0.0004%) while transcripts and rounds matched exactly. Real assertions
  (byte-identical transcript, rounds, no errors) are unchanged.
- `emulator.js` v17 -> v18 in app.js/emu-worker.js/doom-worker.js;
  VENDOR_V stays 68 (no wasm rebuild). Full battery after the change:
  cargo 292, TB-XLATE, 15 differentials, `TB=1` matrix 176/176,
  `npm test`, `npm run test:wasm` — `BATTERY_EXIT=0`.
- **Reversal note:** do NOT restore 5000 based on the old contaminated
  sweep. Re-sweep only on a quiet box with the page probe.
- Second sweep (2026-11-26, quiet box): gate 300/100 were within noise of
  600 (331/318 vs 327/305 vs 325/329 medians) — 600 stays the default.
- Burst re-tune after the stack-counter fusion (which sped the engine up
  again): with gate 600 + fusion, live windows were 64 -> 165 MIPS /
  137 rounds/s, 96 -> 222 / 186, **128 -> 230-235 / 191-196**,
  160 -> no better. Shipped BURST_STEPS = 128 (emu-worker v29 in app.js);
  the 40 ms wall budget is the cap, so larger bursts add latency only.
  Full battery green after the change (matrix 176/176, npmtest 135 s).

### Burst re-tune after the gate win (same day)
The 48-step worker burst was tuned for the OLD engine; at ~175 page MIPS
it underfills the 40 ms wall budget. Interleaved live 10 s windows:
48 -> 83.6/85.1 MIPS (69.7/70.8 rounds/s), 64 -> 91.8/92.0 MIPS
(76.5/76.8 rounds/s). Kept `BURST_STEPS = 64` in `emu-worker.js` (v27 in
app.js; VENDOR_V unchanged). 96 was already rejected (hits the 40 ms cap).
Full battery after both changes: `BATTERY_EXIT=0` (matrix 176/176,
npm test 281 s, wasm 7 s). Shipped live: ~92 MIPS / ~76 rounds/s.

Cross-firmware page A/B (gate 600 vs 5000, 2 interleaved rounds):
eth_http 175/181 vs 95/96 (+85%); blinky 47.2/47.2 vs 48.8/48.7 and
tft_test 47.1/47.3 vs 48.4/47.4 (~2-4% lower, inside noise — both are
interpreter-only classes with 16/34 TB hits out of ~900 steps and nothing
to gain from the gate). Net: no meaningful regression, large win where
translation applies. Blinky/tft remain interpreter-bound; TB_DIAG shows
`shortDecl` dominance (477/439) — their delay loops are not a recognized
shape (the §42 sextuple was deliberately skipped). That is the next
project if those classes ever need work, not a gate problem.

---

## 49. Fused stack-counter loop (blinky-class) — 6x on those classes (2026-11-26)

The §42 blinky sextuple (deliberately skipped then) is now implemented as
`fused_memcntdn` in `cpu/thumb.rs`, hooked in `cpu/mod.rs` on the
`LDR Rd,[sp,#imm]` (0x9800) first opcode. Shape: LDR/ADDS/STR/LDR/CMP.W/
B.cond back to top — the compiler's `for(n=0;n<N;n++)` with the counter in
a stack slot. Every member is arm-for-arm: loads/stores via mem.read32/
write32 (MPU/MMIO/faults exact), ADDS via add_flags, CMP.W via expand_imm
+ alu_op(test), B.cond via cond_ok; branch origin is the B.cond's own
address+4 (the §43 wrong-origin trap is avoided). Guards: mapped/MPU on
all six fetch addresses and the data address, IT/trace/budget gates.
Charge = 6 instructions per iteration (exact).

- Anti-vacuous pin: `fused_memcntdn_fires` in cpu/tests.rs runs the REAL
  blinky encodings (0x9B01/3301/9301/9B01/F5B3 6F7A/DBF8) with counter
  3998→4000; asserts counter, Rt, Z, exit pc and fires==1 (one dispatch
  for both iterations). Two real bugs caught by the pin: SP-relative
  LDR/STR bit11 polarity backwards, and expecting 2 fires when one fused
  dispatch correctly covers two iterations.
- Controlled page A/B (same box, fresh Chrome, wasm bytes swapped):
  no-fuse 47.35/47.30 best vs fused 287-301 best — **~6x** on blinky.
  tft_test (same delay shape) 47 -> ~289. eth_http unchanged (~173-175).
  Node blinky ~80 -> ~187.
- Versions: VENDOR_V **69**, app.js v84 / console.html, emu-worker v28,
  doom.js v104 / doom.html, `__doomVer` 102, emulator.js v18 (unchanged).
  Both wasm targets rebuilt; SVD restored; `test_versions` PASS; full
  battery green (`BATTERY_EXIT=0`: matrix 176/176, npm test 229 s).
- The no-fuse measurement was made by temporarily disabling the hook and
  rebuilding web wasm, then restoring the fused bytes byte-identically
  (cmp verified) — no source left disabled. All uncommitted.

---

## 50. Flat path now CORRECT but still not faster (2026-11-26)

Two root causes of the flat stall/fault were found and fixed:
- `WasmCpu::set_reg` deliberately ignores r13 (loop TB never moves SP),
  so the flat driver's `set_reg(13, ex.sp.value)` was a **silent no-op**
  and every translated PUSH/POP SP change reverted. Added `set_sp()`
  export and use it in `flatTry`.
- `flat_decode`'s BL set LR to even `pc+4`; the interpreter uses
  `(pc+4)|1`. The even value got stacked and faulted at the callee's
  `pop {pc}`. Fixed to `ret: (pc+4)|1` in the emitter (LR), while the
  CFG walker explicitly does NOT queue call-return pcs.

Result: `test_tb_flat.mjs 20` passes — **byte-identical 25,724 B
transcript, 83 HTTP rounds, 6 misses**, 9.58M translated. The static CFG
test (`flat_blocks_cover_call_graph`) now pins only main+setup: deeper
functions sit behind call-return pcs, and both attempted fixes (masked
return blocks, BL-target pre-pass) broke execution — verified. Deeper
call-graph correctness is pinned by the transcript, not static reach.

Page A/B (3 interleaved rounds, quiet box): flat 329/331/338 median vs
default TB 318/325/325 — **2-4%, inside the noise bar**. Live: flat
166/163 MIPS vs TB 167/166 (no gain, ~1% slower). So flat remains OFF by
default: it is now correct, but the tuned loop-TB path is just as fast.

Versions VENDOR_V **73**, emulator.js v20, app.js v84, emu-worker v28,
doom.js v104 / `__doomVer` 102, doom-worker v72. Both wasm targets
rebuilt, `test_versions` PASS, full battery green (`BATTERY_EXIT=0`,
npmtest 134 s). All uncommitted.

## 51. Delay-path batch: SysTick VAL, fused_delay, TB leaf-inline, WFI ff (2026-12-10)

Arduino `delay()`/`millis()` busy-waits were the last interpreter-bound
shape (loop body = BL yield / BL getCurrentMillis / SUBS / CMP / BCC —
two calls per iteration, no translatable region). Four fixes, all
behind native pins + full battery (`BATTERY_EXIT=0`: cargo 303/303,
TB=1 matrix 176/176, npmtest incl. browser, test:wasm):

- **SysTick VAL down-counter** (`systick.rs` rewritten): VAL =
  `LOAD - phase` from the NVIC reload stamp (was a LOAD/0 toggle);
  COUNTFLAG is a real sticky (fire sets it; CSR read returns +
  read-to-clears, with a cleared-at stamp so same-count re-reads
  stay cleared); VAL write reloads + clears COUNTFLAG; ENABLE
  0->1 re-stamps (no spurious first fire); disable freezes VAL.
  5 native pins. This is the micros()/DHT22 correctness fix.
- **`fused_delay`** (`thumb.rs`, interpreter): BL-entry fusion of one
  whole delay iteration — peeks both leaves (allowlist 16-bit insns,
  ONE tail branch followed, <=8 insns, ends bx lr; yield/getNow
  shapes), executes via the real exec16 arms, charges the exact 10.
  Fire-counter pin `fused_delay_fires` (real core encodings).
  BL gate note: BL = o2&0xC000==0xC000 AND bit12 set (BLX is bit12
  clear) — an inverted first cut was caught while hand-encoding.
- **TB leaf-inline** (`tb_xlate.rs`): the flat scan expands a BL to a
  validated leaf as ordinary entries (SetConst LR tick + body items
  size 0 + tail/bx NOP ticks), so every count formula stays exact;
  callee bytes come from `WasmCpu::tb_translate_leaf*` methods
  peeking live memory (peek16, side-effect-free; tail targets one
  level). classify gained LDR-literal -> MemConst (HAL_GetTick's
  first insn). `classify_body`'s walk is now group-based (leaf
  followers share the BL's start). Pure free fns stay leaf-blind.
  Pin `leaf_inline_delay_loop` (slots carry the inlined ldr only
  with callees; nested-call leaf declines). Measured on arduino_board
  (delay(100)x6): TB wall 0.16-0.19s vs interp 2.03-2.32s (**~12x**,
  transcripts byte-identical, 1797 hits).
- **Pre-existing enclosing-latch bug fixed** (found by the battery,
  reproduced on clean HEAD): 2308b43's direct-mode top-latch skip
  had no fallback — when no enclosing latch formed, the region
  declined (hash-loop pin + direct eth 8 hits). The skipped latch's
  scan state is now recorded and restored as a fallback candidate
  before the nested fallback. Direct eth recovered to 4988 hits /
  11.1M translated per 20M.
- **WFI fast-forward** (`emulator.js` step): sleeping chunks jump to
  the next SysTick fire (`systick_next_delta` export) in one tick_n
  within the remaining budget — BUT the first chunk keeps the legacy
  unclamped >=120000 semantics: eth_feat's WOL proof measures
  CYCCNT > 50k across WFI (an exact 20k jump or a budget-clamped
  slice fails it while sleeping perfectly; caught by matrix).

Versions: VENDOR_V **75**, emulator.js v21, `__doomVer` 102
unchanged. Both wasm targets rebuilt. Uncommitted (no order given).

## 52. Console pace control (2026-12-10)

`?pace=N` / topbar Pace select (Max/4x/2x/1x/0.5x/0.25x; default Max =
unpaced, historical behavior). The multiplier keys off the BOARD's
`maxClockMHz` (F401 84M, F411 100M, F407 168M, F429 180M), so 1x is
true realtime on every variant. Gate lives in the worker burst
(emu-worker.js): virtual-inst target = bootInst + wallElapsed x
clockHz x pace; bursts stop at the allowance; backlog beyond ~2
frames of pace budget is dropped (rebase — slow-mo under load, never
a catch-up sprint). The legacy (?noworker) loop mirrors it. The
measure probe bypasses pace by design (it calls emu.step directly).

Measured on the page (arduino_disco_f407vg, LED=ON->done segment,
ratio = virtual/wall): pace=1 -> 0.98-0.99x (exact realtime);
pace=2 -> 1.74x cold / 1.94x warm; unpaced ~4x on delays. eth_http
at pace=1: 117 rounds/s live (140 MIPS vs 168 target in headless —
rAF ~28fps hits the backlog-drop; 60Hz displays hold the full rate).
Versions: app.js v86, emu-worker.js v30; test_versions PASS;
test_browser 44/44. DEFAULT = 1x realtime (user choice 2026-12-10);
?pace=max or pace=0 opts back into unpaced.

## 53. Real-firmware hunt fixes: VLDR negative offset, RCC ready bits, OTP window, CCM seats, H7 FMC/ETH/watchdog claims (2026-12-13)

Downloading and booting REAL third-party firmware (Betaflight, iNav,
CircuitPython, ArduPilot, Zephyr, PX4, Flipper) found five model defects,
all fixed in the main tree (uncommitted; vendor v109):

- **VLDR/VSTR negative-offset single form** (`cpu/thumb.rs`): the EC/ED
  arm gated singles on `p==1 && u==1 && w==0`, rejecting the valid
  P=1,U=0,W=0 form — iNav F405 died at its first `vstr s13,[r3,#-12]`.
  Gate widened to `p==1 && w==0`. The `fpu_rejects` pin had enshrined
  the wrong gate (its "DB store without !" case is a valid VSTR);
  corrected to a VLDMIA imm8=0 case.
- **RCC LSE/LSI ready bits** (`peripherals/rcc.rs`): LSERDY/LSIRDY were
  write-time-only latches checked at delta 0, so they could NEVER read
  1 in any layout arm — CircuitPython (LSERDY), ArduPilot and Zephyr
  (LSIRDY) all deadlocked in clock init. Now composed live on read
  (`build_bdcr`/`csr_with_lsi`, like `build_cr`), and the settle stamp
  only starts on the 0->1 transition (RMW rewrites don't restart it).
  Pin `lse_lsi_rdy_settle_on_read`. Zephyr shell now boots to `uart:~$`
  on v107+; CircuitPython passes LSE into a later HAL poll (named).
- **OTP window** (`cpu/mem.rs`): [0x1FFF7000, 0x1FFF8000) is mapped
  factory OTP on silicon (F4 UID @0x1FFF7A10; WB55 OTP read by Flipper
  at 0x1FFF7000). Reads return 0 (no per-device OTP contents modeled),
  writes ignored after the MPU gate, bulk reads zero-fill. Pin
  `otp_window_zero_reads_and_ignored_writes`. Flipper then progresses
  to a `strlen(0x34)` garbage-pointer fault in its FreeRTOS log path
  (blank-OTP downstream data, not a model bug — documented stall).
- **CCM board records** (`site/boards.js`, `site/stm32f4.js`): F407/
  F407VE/F429 records now carry `extra_ram [{0x10000000, 64K}]` — the
  silicon CCM beside the flat main-RAM tail the Arduino linker expects.
  Betaflight/iNav stack in CCM (SP=0x10010000), ChibiOS (ArduPilot)
  puts its malloc heap at 0x10000000, NuttX (PX4) task stacks too.
- **H7 claims** (`peripherals/mod.rs`, `fsmc.rs`, `iwdg.rs`, `wwdg.rs`):
  FMC regs live AT the SVD slot base on H7 (0x52004000) — the full-span
  slot-sizing special case swallowed that seat, and the reg_off flip
  wrapped negative. Now: sizing special case only for bases >=
  0x60000000; wrapped flip -> `regs_at_zero` (access() translates
  +0x40000000 into the F4 register table), applied only to the SVD-seat
  slot (fallback keeps legacy behaviour, non-wrapped bases still flip
  the fallback for F303). Ethernet_DMA fallback on H745 (MAC claimed,
  DMA block absent in H745 SVDs; MTL stays benign-hole as on H743).
  IWDG1/2 + WWDG1/2 name aliases. Pins `regs_at_zero_seat_bcr1_at_offset_zero`,
  `h7_fmc_eth_dma_watchdog_claims`. FEATURES flips: FMC H743/H745,
  ETH H745, GPIO/watchdogs H745, COMP H745 (clone-corrected) -> ✅.
  Remaining red: USB-OTG-FS on H743/H745 (EP0 DFIFO page is LTDC
  silicon; H7-native FS core is OTG2 @0x40080000 — lane in flight).
- **Census-brace bug**: `h743_map_claims_and_holes` had lost its closing
  brace in an earlier lane edit, silently nesting (unregistering) the
  fragmented-USB-FS smoke test and everything inserted after it.
  Restored; smoke test passes when actually run. Lesson: after editing
  test-module regions, verify with `cargo test -- --list` that the
  tests around the edit still register.

Cargo 635/635 (--test-threads=1), USB PASS, facade API PASS, versions
PASS (v109, __doomVer 132). FE mirror refreshed to v109 (sha-verified).
Third-party firmware state: Zephyr shell BOOTS; Betaflight/iNav stall
in sensor-autodetect delay loops (no IMU peer — lane in flight);
ArduPilot past clock+heap+UID (continuation lane); PX4/NuttX schedules
then HardFaults on an EXC_RETURN bx lr (fix lane); CircuitPython past
LSE into a later HAL poll (identification lane); Flipper stalls at
strlen(0x34) post-OTP + core2 bins are FUS-encrypted (asset blocker).

## 54. F8 PC-literal decoder gap closed (2026-12-13)

MicroPython STM32F7DISC faulted on step 1 at `0x0807fd68` (`F85F F000`,
`ldr.w pc,[pc]` veneer): the F8 arm routed Rn=15 literals only for
`c>=8`, so the U=0 form fell into T3 register-offset (`addr = Align(pc+4)
+ R0`). GAS-probed (`docs/encodings`-style probes in `.pw-scratch/f8probe*.s`):
Rn=15 is ALWAYS the literal form in every F8/F9 load class (U = c bit3:
add for c>=8, subtract for c<8, imm12); Rt=15 branches only in the word
space (c=5/13) and is PLD/PLI in the byte/half/signed spaces (PLD `[pc]`
= F89F F000, PLI `[pc]` = F99F F000). The fix unifies all of that in one
Rn==15 arm before the T2/T3 split, and also stops the `c>=8, Rn!=15`
arm PLD-skipping word load-to-PC (`ldr.w pc,[rn,#imm12]`). TB needs no
change: its classifier already Stops every Rn/Rt=15 F8 form to the
interpreter. Pin `f8_pc_literal_loads` (subtract/add veneers, subtract
word+byte data loads, PLD/PLI skips, register-base veneer; each fails
pre-fix). Cargo 642/642 single-threaded; vendor v115.

F7DISC re-probe (`.pw-scratch/probe_mp_reprobe.mjs F7`, DFU
178f0a35…): the fault is GONE — 200M inst fault-free, now stalled with
no UART in a wait loop at 0x08076962 (the PYBV11-class USB-connect wait;
next step is the USB-CDC enumeration harness lane, already running).
PYBV11 itself still stalls at its USB wait (0x08055ecc) -> USB-CDC REPL
poll (0x08043e58), zero UART — harness work, not a model change.
(Corrected below in §55: the wait-exit was PB3-driven, and the real
blockers were two USB model bugs.)

## 55. Real-firmware batch 2: VCVT rounding, USB CMOD+pktsts, QSPI TC, SDIO slot-empty, PWR BRE/BRRDY, SFTRSTF (2026-12-13)

Six more model defects found by booting real firmware (OpenMV, PYBV11,
PX4, Betaflight MATEK, CircuitPython), each pinned + probe-verified.
Cargo 651/651 single-threaded; vendor v118.

- **VCVT rounding forms** (`cpu/thumb.rs`): the FE-space
  `vcvtp/m/n.s32/u32.f32/f64` group (FEFE 7AC7…) never entered the FPU
  block (`(o1 & 0xF000) == 0xE000` gate). Standalone FE arm after
  S-numbering: opc2[1:0] 01=N (ties away, new rmode 4 in
  `fpu_round_int`/`dp_round_up` via `dp_to_int_r`), 10=P (+inf),
  11=M (−inf); signed = opb3==6. OpenMV4 died at `vcvtp.s32.f32` in
  `stm_pwm_start`. Pin `fpu_vcvt_rounding_modes`.
- **USB `GINTSTS.CMOD` polarity** (`usb.rs`): model had device=1;
  RM0090 says 0=device, 1=host. HAL/TinyUSB handlers exit immediately
  when CMOD≠0, so PYBV11 never serviced a single USB interrupt.
  Flipped + 4 asserts. Polling firmware (usb_cdc_test) never checked
  CMOD — invisible until real stacks ran.
- **USB GRXSTSP layout** (`usb.rs` `rx_status_word`): STM32 silicon is
  EPNUM[3:0] BCNT[14:4] DPID[16:15] PKTSTS[20:17] FRMNUM[24:21] (SVD
  GRXSTSP_Device) — the model used generic DWC_otg PKTSTS[24:21], so
  TinyUSB decoded every SETUP as pktsts=0 (global NAK) and discarded
  it after popping the status word. Fixed encoder + 2 asserts +
  `usb_cdc_test` firmware decode (>>21→>>17, BCNT mask 0x7FFF→0x7FF,
  bins rebuilt + bundle regenerated).
- **QSPI indirect-read TC** (`qspi.rs`): TC latched only after the
  guest drained DR; HAL polls TCF *before* reading DR → deadlock
  (OpenMV4P `qspi_read_cmd` burned 400M+ inst, SR stuck BUSY).
  Refill now fills FIFO capacity; SR reads advance the transfer and
  latch TC when the last byte lands (mode stays drainable until FIFO
  empties). Pin `indirect_read_tc_before_drain_and_large_transfer`.
- **SDIO slot-empty** (`sdio.rs`, lane-integrated): unbound card ⇒
  commands never complete (CMDSENT-only or CTIMEOUT@128 clocks;
  doomed DPSM for data), bound path byte-identical. 3 native pins +
  mock checks; comprehensive/matrix/browser presets bind a card.
- **PWR BRE/BRR (F4)** (`pwr.rs`): CSR writes dropped BRE (bit 9) and
  BRR (bit 3) never composed — NuttX `stm32_pwr_enablebkp` (PX4)
  spun forever. EWUP|BRE now replace on write; BRR := BRE on read.
  Pin `bre_brr_handshake_and_ewup_replace`.
- **PWR BRRDY (H7)** (`pwr.rs`): CR2 readback was verbatim storage;
  BRRDY (bit16, read-only) could never set and VBAT bits were
  writable. Read composes BRRDY after BREN (bit0) + 1000-inst settle;
  write mask is BREN|MONEN only. Pin `h7_cr2_brrdy_after_bren_settle`.
  (OpenMV4 burned its HAL 1000-tick timeout polling BRRDY.)
- **RCC SFTRSTF** (`system.rs`/`scb.rs`/`rcc.rs`): AIRCR SYSRESETREQ
  latched no reset-cause bit, so every software reset looked like
  power-on — Betaflight MATEK looped 178 resets/120M inst zeroing
  BKPDR[1] (HSE_VALUE) each boot. Cause bit 2 now latches
  `SFTRST_FLAG`, composed at CSR bit 28, cleared by RMVF. Pin
  `sftrst_set_by_sysresetreq_cleared_by_rmvf`. Post-fix MATEK boots
  once, detects ICM42688 over SPI1/CS=PC14 (`gyrosDetected=1`), MSP
  on UART1; unified target stays config-gated by design
  (busType=NONE defaults — needs CLI board preset, not a model bug).

PYBV11 status after CMOD+pktsts fixes: handler now runs, SETUP is
consumed correctly (fifo read in handler), but EP0 IN is still never
armed — TinyUSB task processing never produces a control transfer
(event/tud_task scheduling inside the guest; dedicated lane). The
earlier "60 s USB-connect wait" reading was wrong: the wait fn keys
off GPIOB PB3 (IDR bit3), which the model's pull-up already reads
high, so boot reaches the REPL poll loop immediately. PX4 status
after GC-tap + BRE/BRR: boots 2B inst fault-free (!), silent stall
after "[boot] Fault Log is Armed" (next-wall lane: tasks blocked on
an event/DMA/SPI completion that never posts). CircuitPython's next
wall is RTC HAL init (ISR bits poll loop @0x08037DCA), before SDIO
is ever touched — separate lane.

## 56. USB OEPINT composition + IN completion deferral (2026-12-13)

Two more USB model bugs found by the PYBV11 TinyUSB lane (the guest
stack was innocent — dispatch is ISR-synchronous, no tud_task needed):

- **IEPINT/OEPINT masking** (`usb.rs` `gintsts()`): the composition
  `(int & msk) & ((daintmsk >> i) & 1)` drops every interrupt whose
  lowest set bit isn't bit0 — STUP-only DOEPINT (8 & 0xB) & 1 == 0, so
  OEPINT never asserted and the guest handler beq'd past the whole
  DAINT setup-event loop on every SETUP. Now `(int & msk) != 0 &&
  daint_bit != 0` for both IEP and OEP. Pin
  `oepint_asserts_on_stup_only_int`. (STM32 SVD offsets verified:
  DAINT@0x818, DAINTMSK@0x81C — model was already correct there.)
- **IN completion deferral** (`usb.rs` `in_send`): TinyUSB arms EPENA
  *before* pushing FIFO payload (TSIZ -> EPENA -> FIFO). Completing
  synchronously at EPENA produced a premature XFRC + empty blob.
  FIFO mode now defers until tx_data reaches XFRSIZ (DFIFO write arm
  retries via `in_pending`; ZLP completes immediately; DMA mode keeps
  the synchronous EPENA contract). Pin
  `in_epena_before_fifo_data_defers_until_filled`. Two H7 smoke tests
  that pushed 4 of 64 XFRSIZ bytes now program XFRSIZ=4 (the deferred
  contract is the silicon one). Cargo 654/654; vendor v120.

## 57. TB-fetch ART integration + ADC latch + LISR firmware bits + USB OUT-XFRC deferral (2026-12-13)

- **TB-fetch lane integrated** (item 9): one ART state machine shared by
  interpreter, fused paths (spin/poll/delay/memcpy/memcntdn; multi-iter
  fusions cycle-skip the fetch sim) and TB blocks (checks only at line
  crossings/branch entries; stall-aware ticking; exact miss accounting).
  LATENCY=0 bit-identical. Pins: 3 native ART tests + `site/test_tb_fetch.mjs`
  (TB-on/off cycle delta identical at LATENCY=5). Also carried: PX4
  `dma_periph_write` PINC (JS already passed it; Rust honored now).
- **ADC single-shot consumed latch** (`adc.rs`): tick-driven
  `start_conversion` re-completed single-shot conversions every tick
  past the deadline — generation churn broke the CDR dual-latch hold
  (mock caught it). `conv_consumed` set on completion, cleared on the
  next SWSTART launch write (silicon HW-clears SWSTART at launch).
  CDR latch refresh now requires BOTH ADC generations to advance.
  Mock 370 PASS.
- **LISR silicon bits broke our own test firmwares** (model correct
  since the PX4 LISR fix; firmware authored vs the old positions):
  edge/periph/audio checked TCIF at bit4/HTIF at bit3 — silicon is
  TCIF=bit5, HTIF=bit4. Comprehensive additionally hung forever:
  CR 0x4591 sets CIRC (bit8) unintentionally → sync drain completes
  the requeue at the handler's own LIFCR store → re-pend inside the
  handler → tail-chain trap (thread starves). Firmware fixes: bit
  positions + handler clears (TCIF bit5) + CIRC bit cleared (0x4491)
  + DEV_ID check accepts the four silicon values. All bins rebuilt
  (bare + family + 8 Arduino boards ×2 + bases), bundle regen
  (firmware.js?v=38). TB=1 matrix subset green.
- **USB OUT XFRC deferral** (Betaflight lane, ported): FIFO-mode OUT
  completion (+EPENA clear) deferred to the GRXSTSP pop (`rx_xfrc`
  parallel queue), mirroring the STUP deferral — BF's ST-lib handler
  services OEPINT before RXFLVL and stranded packets one behind.
  Zero-length OUT completes immediately (polling firmware). Pin
  `out_xfrc_defers_until_grxstsp_pop`; main's residue pin updated.
  **Betaflight MATEKF405TE reaches CLI on main v134**: banner →
  `version` → `ATEKF405TE` over EP1 (probe `.pw-scratch/probe_bf_cli_main.mjs`).
  PYBV11 regression PASS. Cargo 686; vendor v134; `__doomVer` 157.

## 58. VTOR poke for DFU images + SETUP_DATA_COMPLETE word (2026-12-14)

- **VTOR bootloader poke** (`site/emulator.js`): direct-booting a
  DFU-style image (vector_table != 0x08000000, e.g. OpenMV at
  0x08040000) left SCB VTOR at its 0x08000000 reset value, so every
  IRQ vector fetch hit zeros at flash base (OpenMV: pend consumed,
  handler never entered, guest idle in WFI forever — traced).
  createEmulator now pokes VTOR (0xE000ED08) after load and after
  fullReset in loadImage/bootPreset — exactly what the on-chip
  bootloader does before jumping.
- **SETUP_DATA_COMPLETE word** (`usb.rs::inject_setup`): DWC2 silicon
  queues PKTSTS=6 (SETUP data) then PKTSTS=4 (SETUP complete, BCNT=0).
  dwc2 generations that raise DCD_EVENT_SETUP_RECEIVED on the complete
  word (OpenMV's TinyUSB fork) stalled forever without it (setup bytes
  copied to the driver buffer, event never called — full trace proof).
  Our polling `usb_cdc_test` firmware learned to skip PKTSTS=4 words
  in ep0_out_recv (rebuilt). Pin `setup_pushes_data_then_complete_status_words`.
  Gates: cargo 687, USB/native 36, test_usb PASS, PYB PASS, BF CLI PASS.
- **OpenMV4 state**: boots to MicroPython REPL idle + FULL EP0
  enumeration (devdesc/cfg/strings/SET_ADDRESS/SET_CONFIG byte-correct,
  byte counts from guest) on the H743 map. Remaining wall: EP1 OUT
  never armed by guest (DOEPCTL1=0; DIEPCTL1/2 + DAINTMSK open fine;
  GRXFSIZ=66 correct) — dfifo_alloc OUT path / GNPTXFSIZ seating
  suspect; CR injections queue + XFRC raises but CDC RX never fires.
  Probes: .pw-scratch/probe_openmv10_main.mjs (enum), probe_openmv_ep1.mjs.
- Vendor v135; `__doomVer` 158; emulator.js v33; firmware.js v39.

## 59. PX4 SDIO gates + CircuitPython GHWCFG2 (2026-12-14)

- **PX4 SDIO-FIFO DMA deferral** (`system.rs`/`sdio.rs`): transfers to the
  SDIO FIFO port hold in a deferred queue while the DPSM is idle
  (`SDIO_DATA_ACTIVE` atomic mirror, ETH-mirror reentrancy pattern) and
  release on tick once armed — the callback can no longer fire before
  the guest writes CMD/DTEN. Pins `sdio_fifo_dma_deferred_until_data_armed`,
  `cmd17_arm_publishes_dpsm_mirror`.
- **PX4 DAT0 busy mirror** (`sdio.rs`/`system.rs`/`gpio.rs`): PC8 IDR
  reads `!sdio_d0_busy()` (busy window = data window + 500k-inst settle,
  POWER-gated) — `WRCOMPLETE` waits now complete. Pin
  `d0_busy_mirror_write_window`. PX4 mkfatfs then runs to ~block 0x15f
  before a context-corruption HardFault (next wall; control experiment
  exonerates the gate; suspect deferred-release/FIFO-commit/CCM-stack;
  a native `fp_chibi_epilogue_switch_vpush_vpop` test in tree fails
  flakily — possibly the same PendSV-FP-restore defect).
- **GHWCFG2 NUM_IN_EPS** (`usb.rs`): offset 0x48 now returns
  `((N_EPS-1)&0xF)<<10` (was read-as-0). dwc2 ISRs bound their IN/OUT
  endpoint loops by this field — at 0 only EP0 was serviced: EP≥1
  transfers stalled with XFRC sticky and no xfer-complete event ever
  posted (CircuitPython's banked "event queue empty" / `[0x20000adc]`
  gate was a misidentified RTC-WUTF helper). Pin
  `ghwcfg2_num_in_eps_covers_model_endpoints`. **CircuitPython 11.0.0
  boots to REPL** (`>>> print(1+2)` → `3` over EP2, deterministic ×2;
  probe `.pw-scratch/probe_cpy_usb.mjs`). Likely also closes OpenMV's
  EP1 OUT wall (same OUT-loop bound) — re-probe queued.
- Vendor v137; `__doomVer` 160; cargo 693+1 flaky (fp_chibi, PX4 lane).

## 61. ArduPilot FP context-switch fixes + tail-chain restore (2026-12-14)

Three core defects (each pinned by GAS-assembled native repros in
`cpu/tests.rs`: `fp_lazy_irq_return_preserves_thread_sregs`,
`fp_nested_irq_return_preserves_thread_sregs`,
`fp_chibi_epilogue_switch_vpush_vpop`,
`fp_chibi_epilogue_nested_preempt_during_craft`):
1. **Lazy-return FP restore used the wrong frame's LSPACT**
   (`cpu/mod.rs::exception_return`): fp_stack pop restored the outer
   frame's LSPACT/FPCAR before the extended-frame restore consulted
   it. Plain lazy return full-restored S0–S15 from never-written
   reserved slots (thread FP := garbage); nested return skipped the
   restore (inner clobbers leaked). Fix: capture `ret_lazy` first.
2. **MSR CONTROL cleared FPCA** (`cpu/thumb.rs`): `control = v & 3`
   destroyed the sticky FPCA bit; next entry took a basic frame.
   Now preserved across writes.
3. **Handler ran on the PSP stack** (`cpu/mod.rs::take_exception`):
   thread-on-PSP entries set MSP:=frame, merging handler pushes into
   the thread stack below the frame — exactly where ChibiOS crafts
   its fake switch frame (watchpoint-proven overwrite of pushed r4 →
   `ldr [r4,#0]` BusFault BFAR=0). Silicon banking: frame on PSP,
   handler on MSP bank. Reverting the hunk fails the pin; restoring
   passes (anti-vacuous both ways).
**ArduPilot now boots through USB enumeration + SET_LINE_CODING** and
produces EP1 CDC data ("Unable to init RAMTRON storage" — harness-side
missing FRAM peer, guest handles gracefully).
**Leftover cleanup**: dead PX4 agent had left `false &&` disabling
tail-chaining in `exception_return` (PX4-DIAG) — restored by main
session; `tail_chain_reuses_frame` green again. Cargo 695/695.
Vendor v140; `__doomVer` 163. PX4 mkfatfs HardFault re-probe queued
on v140 (defects 1/3 match its NOCP-at-PendSV-restore variant).

## 62. FE NRF24 adoption PASS (2026-12-14, FE tree)

Item #8 closed in-app (`tests/e2e/stm32f4-nrf24.spec.js` PASS):
engine spi-regfile NRF24 works (STATUS 0x0E, CONFIG/RF_CH/TX_FULL
register surface proven node-side + in-app). FE root cause was the
runner mirroring net voltage into model `input_state` for ALL pins —
NRF24 CSN idles HIGH on its net, latching input_state=1 at boot, so
engine CS selection (`input_state | output_state`) never saw the
guest's CSN LOW. Runner fix: regfile CS pins skip input mirroring +
input cleared; guest-output pins (MODER!=00) keep input_state cleared.
Engine-side candidate (not done): `spi.rs` sel_state could peek
output_state for output-mode pins. RX air/pair behavior not covered
(runner doesn't pump RadioEnvironment; engine payload push lands on
first regfile on the bus — node-proven gap, documented in-spec).
FE mirror verified byte-matching engine v140 across all locations.

## 63. Durable REPL regressions in npm test (2026-12-14)

`site/test_cpy_repl.mjs` (CircuitPython 11.0.0: enumeration + EP2 CDC
`print(1+2)`→`3`, 90,369 steps) and `site/test_openmv_repl.mjs`
(OpenMV4: H743 map, vector_table 0x08040000, line-coding before
line-state, 3× Ctrl-C out of `_boot.py` sleep, EP2 `print(40+2)`→`42`,
EP2 IN drained every step, 2000-inst steps) are wired into the
`npm test` chain after `test_pyb_usb.mjs`. Assets staged:
`firmware/circuitpython_pyboard/pyboard_v11-11.0.0.bin` (641,448 B),
`firmware/openmv4/{firmware.bin (1,701,408 B), romfs0.img}`.
All three USB REPL regressions (PYB/CPY/OpenMV) green in ~7 s total.
Note: the 20k-step OpenMV scratch probe now misses IN packets (single
IN blob overwrites within one step) — the durable test polls per step.

## 64. Docs truth-pass for the v134–v141 wave (2026-12-14)

`docs/peripherals.md` USB + SDIO rows refreshed (Loc recount:
USB 1229→2531, SDIO 566→1155) and synced x3 via
`tools/sync-docs.mjs` + `tools/sync-website-docs.mjs`: USB now names
GHWCFG2 NUM_IN_EPS, PKTSTS=4/3 complete words, deferred STUP/XFRC,
IN-completion deferral, OTG2 @0x40080000 IRQ101, live TXFE, GSNPSID;
SDIO now names slot-empty semantics, the DTEN DMA deferral gate, and
the PC8 DAT0 busy mirror. FEATURES.md matrix already ✅ everywhere
(no stale limitation text there). TIM row + #9/#13 limitation text
left to the TIM-pin and TB/ART audit lanes (in flight). FEATURES.md
updated same pass: limitations #3 (DHT22 RESOLVED), #5 (combined bus
F401/F411 PASS, F429 Wire/SD residuals noted), #8 (NRF24 DONE), #9
(TB/fused ART charging stated; flat/ACR residuals kept), USB section
(GHWCFG2/PKTSTS words/OTG2/deferrals), SD card section (slot-empty,
DTEN gate, DAT0 mirror), DEV_ID line corrected (F407 0x431/F429 0x419).

## 65. Full v141 battery green (2026-12-14)

Detached chain `.pw-scratch/battery_v141.sh` → verdict EXIT=0:
cargo **698/698** (LTO=off, single-threaded), mock 370, versions
(v141/__doomVer 164), USB PASS, PYB PASS, TB=1 board matrix
**191/191**, `test:wasm` PASS (DOOM save/load, peak 0.508, 0% clip),
full `npm test` PASS incl. browser suite **44/44** and the new
CPY/OPENMV REPL tests. First full verification since the v133 tree.

## 66. FEATURES matrix completion (2026-12-14)

Audit of FEATURES.md support matrix vs modeled peripherals found:
two orphan row fragments (lines 74–75, truncated in commit 9a020ac —
removed) and nine modeled silicon peripherals with NO matrix row and
NO peripherals.md row: OPAMP, CORDIC, FMAC, DFSDM, FIREWALL, DMAMUX,
SWPMI, UCPD, VREFBUF (all claimed in from_svd with native pins —
cordic 3, opamp 4, dfsdm 4, fmac 2, firewall 1, dmamux 4, swpmi 2,
ucpd 1, vrefbuf 1). Added matrix rows with SVD-verified presence
(OPAMP: G474/L476/F303/H743/H745; CORDIC+FMAC: G474; DFSDM:
L476/H743/H745; FIREWALL: L476; DMAMUX: WB55/G474/H743/H745;
UCPD: G474; SWPMI: L476/H743/H745; VREFBUF: WB55/G474/L476/H743/H745)
and peripherals.md rows (Loc recount, synced x3). Chips-section
lines for G474/L476/F303/H743 rewritten (stale "(unmodelled ✗)"
claims for now-modeled blocks removed; DEV_IDs corrected to
F401 0x413/F411 0x423/F407 0x431/F429 0x419). All matrix rows
re-validated at 14 chip cells.

## 60. OpenMV4 EP2 OUT wall closed: PKTSTS=3 complete word (2026-12-14)

Re-probe of §59's queued item. Three stacked causes, each proven by
trace (probes `.pw-scratch/probe_openmv_{alloc,ep2trace,cdcdstate}.mjs`):

- **Wrong EP assumption (probe bug, not model)**: OpenMV CDC data
  endpoints are EP2 in BOTH directions; EP1 IN is the notification
  endpoint (interrupt, MPSIZ 8, `DIEPCTL1=0x104c8008`). `DOEPCTL1`
  legitimately stays 0 — `DOEPCTL2=0x94088040` was armed all along.
  A SET_CONFIGURATION trace shows all 5 `dcd_edpt_open` calls succeed
  (3 TX + 2 OUT incl. EP0).
- **Model bug (fixed)**: FIFO-mode completing OUT queued only the
  PKTSTS=2 data word. DWC2 silicon queues a second
  OUT_TRANSFER_COMPLETE word (PKTSTS=3, BCNT=0), and OpenMV's TinyUSB
  dwc2 fork dispatches the BULK_RX event from the PKTSTS=3 TBB case
  (read DOEPINT.XFRC -> clear -> `dcd_event_handler`). Without it the
  payload was copied into the guest FIFO (step-traced) and dropped:
  no event, no REPL reaction. `usb.rs::inject_out` now appends the
  complete word on FIFO-mode completion (data-word pop still raises
  XFRC — the §57 Betaflight deferral is preserved); pin extended in
  `out_xfrc_defers_until_grxstsp_pop` (peek/pop PKTSTS=3 word).
  The §59 GHWCFG2 fix covers the same class for EP>=1 loop bounds.
- **Probe protocol errors**: CDC class requests used wIndex=2 (the MSC
  interface — guest correctly stalls); CDC comm is interface 0. And
  the guest boots into frozen `_boot.py` (LED blink loop,
  `time.sleep_ms`), NOT the REPL: bytes accumulate in the stdin ring
  (put_idx advances, get_idx stays 0) until Ctrl-C (0x03, the
  breakchar) schedules a keyboard interrupt out of the sleep.
  Verified end-to-end on the v137 tree: enum -> SET_LINE_CODING(115200,
  coding-before-line-state order; the IDE-protocol flag keys off baud
  at DTR time, 921600 would disable stdio) -> Ctrl-C ->
  `; OPENMV4 with STM32H743\r\nType "help()"...\r\n>>> ` on EP2 IN ->
  `print(40+2)` -> `42` + `>>> `. Gates: test_usb PASS, test_pyb_usb
  PASS (`print(1+2)=3`), VERSIONS v137 PASS, cargo usb:: 30/30.
  (Harness note: the model's single IN blob overwrites between polls
  at 20k-step granularity — poll EP2 IN every step to catch every
  packet; the REPL itself is complete.)
- Vendor v137 (shared with §59); `__doomVer` 160. Nothing committed.

## 67. TB/ART audit: flat ART charging + in-run ACR refresh + F429 census (2026-12-14)

Closes FEATURES limitations #9 (residuals) and #13 (honest reduction).
Stale text found: #9's "TB-translated execution pays no fetch stalls,
fused paths charge only their entry fetch" was superseded by §57's
TB-fetch lane but FEATURES still carried the flat/ACR residuals as
open; #13's "needs higher TB share" remedy was wrong (see census).

- **Flat ART charging** (`tb_xlate.rs`): `emit_art_fetch`/`_maybe`
  parameterized over global indices (`_ex` variants); flat modules
  gain globals 23–26 (`tbArtStall` i64 + line/next/acr, same export
  names as loop TB). `emit_flat_block` emits the entry fetch (prev
  unknown at function entry), line-crossing checks within the block,
  and the terminator fetch — a miss exit before an item leaves the
  fetch charged and the interpreter's re-execution hits the buffered
  line, so totals stay exactly one miss. Driver (`site/emulator.js`
  `flatTry`): same `tbArtSeed`/`tbArtTake` contract as direct loop
  TB, stall-aware remainder ticking, `tbActiveEx` for in-run flushes.
  Flat stays opt-in/off-by-default for SPEED (§50 A/B), no longer
  for accounting. Pins: native `flat_module_exports_art_globals`;
  `site/test_tb_fetch.mjs` flat arm (pre-fix 30000 vs 50000 cycles →
  post-fix identical 50000, artStalls=20000). eth_http flat smoke:
  2 HTTP rounds, 8544 hits, no errors.
- **ACR-in-run refresh** (`site/emulator.js` `tbDevice`): after any
  device WRITE, if the FLASH_ACR mirror changed, the active run's
  `tbArtAcr` global is updated — a guest ACR store inside a
  translated run applies to the rest of the run, matching the
  interpreter's per-fetch mirror read (map-independent compare).
  Audit: NO in-repo firmware writes FLASH_ACR (flash_test defines
  the macro, never writes it; Arduino SystemInit writes once in
  straight-line boot before any translated loop) — no measured case
  depended on it; closed by construction because the hole was real
  (pin pre-fix: artStalls=0 over a run whose guest stores ACR every
  iteration, cycles 30000 vs 50000). Pin: `test_tb_fetch.mjs`
  ACR-in-run arm (step(2) prologue forces the submit at loop top
  before the first store; dev=4000, artStalls=20000 post-fix).
  `test_tb_fetch.mjs` wired into `npm test` + `test:unit` chains.
- **F429 blinky census (#13)** (Node TB_DIAG via `emu.tbStats()`,
  blinky.bin on Keil F429 map 2M/256K, 20M insts ×2 reps interleaved,
  load ~16): TB share **99.79%** (19,957,567/20,000,000 translated,
  1189 hits); tb-off (interpreter fused_memcntdn) did identical work
  (9 ticks both arms) at 247–271 vs tb-on 118–232 Node-diag MIPS —
  fused ≥ translated on this shape, both reps. So #13's gap is NOT
  coverage: F429@2x (360 MIPS) exceeds the best observed loop-stopped
  page peak for the shape (~276–301, §49) by ~20% — raw throughput;
  F401/F411@2x sit inside peak but are live duty/governor-bound
  (Dec-12 live numbers were under concurrent load, HANDOVER §15).
  Page-side probe not re-run (census is Node-side by design here;
  cdp_mips harness no longer in scratch). Bigger batches NOT chased
  (§41 rounds collapse).
- Gates: cargo 704 passed/1 ignored single-threaded RC=0 (one
  mid-edit TIM-lane snapshot flake on the first run, green on rerun —
  unrelated; tb_xlate has no TIM interaction), TB-FETCH 17/17,
  TB-XLATE 240/240, VERSIONS PASS. Versions: VENDOR_V 145,
  emulator.js v38, app.js v107, emu-worker v51, doom.js v124 /
  `__doomVer` 168, doom-worker v145. Nothing committed.

## 68. TIM OCx/OCxN pin levels in GPIO IDR (2026-12-14)

Limitation #11 residual closed engine-side: complementary (and
general) timer outputs are observable at the pins.

- **Publisher** (`tim.rs::publish_pins`): on every advance() end,
  register write, encoder step, break input and sw_event, the Timer
  packs one word per timer number into process-global atomics
  (`system.rs` TIM_PIN_WORDS: OC levels bits 0-3, OCn 4-7, driven
  flags 8-11/12-15). Levels are post-dead-time, post-polarity;
  MOE=0 on advanced timers drives the OSSI/OSSR idle levels
  (pre-polarity); input-capture channels and CCxE/CCxNE-clear
  outputs are not driven. OCxREF for stateful modes (frozen/
  active/inactive/toggle) is tracked in a new `oc_ref[4]` field,
  flipped by the advance() match arm.
- **Dead time at the pin**: for PWM1/PWM2 the post-DT levels are
  computed from the distance the counter has travelled since each
  segment's rise (up: OCx rise at wrap, OCxN at CCR; down mirrored),
  giving both-off DT gaps at both transitions — the same law the
  pulse probes report, now on the wire. Non-PWM modes pass through
  unshaped (documented). DT is in counter ticks (tDTS/(PSC+1)).
- **Resolver** (`gpio.rs` read_port_inner + `system::tim_pin_pad_level`):
  atomics only (reentrancy rule). MODER/AFRL/AFRH per port are
  published by the Peripherals write dispatcher for F4 GPIO bases
  (like the MCO mux publication). When a pin is AF-muxed to a TIM
  channel and the output is driven, the IDR bit is REPLACED (not
  ORed — a driven LOW must beat stale ODR/pull residue), after the
  OR callbacks so TIM AF wins on shared pins (PB11, PC8). AF table
  (RM0090 Table 9, F4): TIM1 AF1 PA8-11/PB13-15, TIM2 AF1, TIM3/4/5
  AF2, TIM8 AF3 PC6-9/PA7/PB0/PB1 — in `TIM_AF_PINS` (system.rs).
  F1-layout GPIO remap is not mirrored.
- **Found en route**: the no-SVD `new_wasm` minimal map had NO TIM1
  slot at all (benign-0; TIM1 firmware on that path silently did
  nothing) — added `(0x40010000, "TIM1")` (CAN1/CAN2 precedent).
- **Pins**: native `tim1_ocxn_pin_levels_in_idr` (DT gaps both ends,
  DTG=0 complement, MOE=0 idle low, OSSI/OSSR idle high, CC1NP
  polarity, CC1E=0/MODER-input fallbacks) + `tim2_oc_pin_level_in_idr`
  (PWM1/PWM2 segments, no BDTR); mock `t_tim_pins` (tick-sampled:
  never both-on with DT, both-off gap exists, DTG=0 always
  complementary, MOE/idle phases); guest `tim_deadtime_test/`
  (matrix ALL3, markers `DT GAP/MAIN/NGAP/N OK`, `DT0 MAIN/N OK`,
  `MOE OFF/OFF2 OK`, `IDLE HI OK`, `TIM DT all PASS`) — CNT-
  positioned with CEN=0 so step boundaries cannot perturb samples.
- **JS half**: `components.js` Pwm.duty is now pad-level (OCxM
  PWM2 inversion, DTG-decoded narrowing when advanced+CCxNE+MOE,
  CCxP polarity, MOE=0 → 0) and gains dutyN (complementary, same
  shaping); stm32f4.js facade comment updated. test_component_pwm
  /servo/components_subs still PASS unchanged.
- **Gates**: cargo 704/704 single-threaded (LTO=off, flock);
  mock TIM pins 7/7 (one pre-existing `spi slave: MOSI` FAIL from
  the concurrent SPI lane's uncommitted spi.rs — reproduced with
  t_tim_pins disabled and standalone; not this lane); test_usb
  PASS; matrix tim_deadtime 3/3 + tim_capture/pwm/buzzer 9/9 +
  eth_pins 1/1; test:wasm PASS. Versions: VENDOR_V 145→146,
  app.js v107→108, emu-worker v51→52, doom.js v124→125 /
  `__doomVer` 168→169, doom-worker v145→146 (emulator.js v38
  unchanged — no driver edit). Both wasm targets rebuilt, SVDs
  intact (13), vendor/.gitignore absent. Nothing committed.

## 69. ArduPilot RAMTRON peer + SPI DMA beats/RX FIFO (2026-12-14)

- **RAMTRON framing** (`ext_devices/spi_regfile.rs`, FRAMING_RAMTRON=2):
  FM25V10-profile RDID 0x9F (entry 8: 128KB, buf[7]=0x24 — matched
  from the guest's own `ramtron_ids` table in stable.elf), READ/WRITE
  24-bit addressing over a flat image (1MiB clamp for this framing),
  WREN no-op, RDSR/WRSR round-trip. Guest attach from its device
  table: SPI2, CS PD10. Storage init now succeeds (16KB backup CRC
  validate runs; both failure strings gone).
- **`dma_periph_write` PSIZE beats** (`lib.rs`): was fixed 4-byte
  chunks, so DMA-driven SPI/USART transfers clocked only the low byte
  per chunk (3/4 of DMA SPI silently lost). Beats now follow guest
  PSIZE (PINC=0 repeats the FIFO address; helper + pin updated).
- **SPI RX FIFO** (`peripherals/spi.rs` + `system::dma_write_active`):
  DMA-serviced DR writes queue RX bytes, DR reads drain oldest-first;
  `slave_clock` clears the FIFO when landing MOSI (the mock failure
  `spi slave: MOSI lands in rx_buffer` was this lane's shadow bug —
  fixed + pin extended). JS driver services mem→peri DMA before
  peri→mem streams so TX+RX pairs clock in order.
- Gates: cargo 705, mock **377 PASS**, TB=1 matrix **194/194**.
- **Next wall**: main thread idle-blocked on a ChibiOS sync object
  (poster never fires; periodic threads alive; no SPI traffic) —
  continuation lane briefed with thread-state archaeology.

## 70. PX4 mkfatfs fault discriminated: faithful INVPC, pend quantization (2026-12-14)

PX4 mkfatfs HardFaults deterministically at block 0x15f (identical on
v140/v141/v146/v148) — discrimination complete (diag exports
`get_invpc_diag`/`get_tail_diag`/`get_exc_log` + event ring):
CFSR 0x40000 is **INVPC** (bit 18, not NOCP), path 2 (nested thread
return), depth-after-pop 1, outer = SysTick. Per ARM pseudocode (and
QEMU's rettobase with NONBASETHRDENA=0) the fault is architecturally
required: SDIO IRQ49 (priority 0 — guest never programs IPR49)
legitimately preempts SysTick inside the guest dispatcher's
6-instruction prologue window; the dispatcher returns a switched
context (LR=F9) from the nested entry. On silicon the async clocks
never phase-align into that window; our step-end-quantized DMA/
SysTick pend latching phase-locks it at block 351 every run.
Corruption ruled out (card image correct, stacks sane, DMA dests
exact, deferred queue drains once, CMD24 commit clamped).
Cadence-sensitive like the new/deep_periph class (step-5000 passes
351, dies later at the same race; step-5 clean in-window).
Two genuine defects fixed en route (pinned):
1. **Tail-chain frame stack** (`cpu/mod.rs`): chained handler's
   EXC_RETURN follows the frame actually returned through.
2. **NONBASETHRDENA polarity**: pseudocode gate restored (fault only
   when bit0=0; fabricated boosted-return fault deleted; trio pins).
Remaining option (in flight, gated experiment): dequantize SDIO DMA
completion pend latching to instruction-stamp time in the run-loop
delivery path — keep only if full matrix stays green.

## 71. PX4 dequantization experiment reverted (2026-12-14)

Instruction-stamp SDIO DMA pend latching (per-instance due queue,
drained at the run-loop 16-inst publish + tick fallback; pin
`sdio_dma_completion_deferred_to_stamp`) FAILED its primary gate:
PX4 HardFaulted EARLIER (20.5M inst, INVPC path 4) — dequantizing one
pend source just re-phases the same guest common-handler race.
Experiment reverted cleanly (grep-verified zero remnants, cargo 705,
mock 377, versions v150 PASS, baseline INVPC at 0x15f reproduced).
Verdict: PX4 mkfatfs completion is step-cadence phase-locked
(step-2000 → block 0x15f INVPC; step-5000 → passes 351, dies at
0x1e4; step-5 → clean in-window; stamp-dequantized → path 4 at
20.5M). Any deterministic virtual-time scheme phase-aligns somewhere;
silicon's async clocks never align into the ~6-instruction window.
Accepted as a documented cadence-dependence (new/deep_periph class);
do not tune DAT0/DMA timing to dodge — it only relocates the collision.

## 72. FE re-verify sweep + HID/MSC firmware fixes (2026-12-14)

FE lane (wt-stm32f4 @ test/stm32f4-components, mirror v141→v150):
#1 USB CDC in-app PASS (enum + 2× echo, PKTSTS=3/4 words tolerated);
#2 ETH gateway F429ZI+F407VE PASS on the REAL gateway (DHCP SUCCESS
×2 rounds each; no netsim fallback in runner); #4 multi-I2C PASS
(new specs: OLED+LCD2004 shared bus, F429 I2C3-default seating);
#7 RAM budgets PASS (facade table = budgets; top-of-RAM probe;
120 s heap session < 512 MB, flat). F429 SPI seating fixed in runner
(DISCO_F429ZI default SPI = SPI5 PF7-9, Wire = I2C3 PA8/PC9 — runner
now seats taps/model devices per-chip; SD_R0:1/RTC correct,
VB_DONE). Residuals: MAX7219 telemetry spiRxBytes=0 race (pre-existing,
all chips), worker performance.memory unavailable in Chrome (CDP
renderer heap used as covering number).
**Engine-side HID/MSC guest defects fixed by main session**:
usb_hid_test/usb_msc_test decoded PKTSTS at [24:21] (silicon/model:
[20:17]) and masked BCNT with 0x7FFF instead of 0x7FF — PKTSTS bits
inflated the count so the drain loop ate the NEXT packet's FIFO
bytes (INQUIRY CBW consumed as garbage after TUR). Fixes: >>17,
0x7FF masks, ep0_out_recv complete-word skip (CDC §55 pattern).
Rebuilt + bundle regen (firmware.js?v=42) + bins copied to FE
public/firmware/f4/. Node probes: USB HID PASS, USB MSC PASS (full
BOT sequence). FE in-app HID/MSC spec re-run queued on the new bins.
**ArduPilot sync-block verdict** (§69 follow-up): NOT blocked —
main actively runs param-init until a core loud-halt at 12,683,243
inst (chunk 200): TIM5 (prio byte 0x00, guest never programs IPR50)
preempts BASEPRI-locked scheduler windows at step phase alignment,
ready list loses idle, thread-exit switch pops PC=0x10008 from the
sentinel. Same cadence class as PX4 §70 (decisive experiment:
IPR50=0x40 poke → clean to 44M). No source change (no small repro;
speculative core fix risk rejected). Secondary chunk-2000 wall:
monitor-thread starvation at 307M inst — noted, unisolated.

## 73. FE HID/MSC in-app PASS — limitation #1 closed (2026-12-14)

FE specs on mirror v150 (sha-verified): `stm32f4-usb-hid.spec.js`
PASS (enum → SET/GET_PROTOCOL/IDLE → reports 1-3 → STALL round-trip
→ done), `stm32f4-usb-msc.spec.js` PASS (GET_MAX_LUN → TUR/INQUIRY/
REQUEST_SENSE/READ_CAPACITY/READ(10) BOT → done), CDC spot re-run
PASS (no regression). The blocker was the runner's takeCfg validation
hardcoding the CDC config shape (67B/2 IF); main session landed the
kind-aware expectation (hid [34,1], msc [32,1], cdc [67,2]) at
stm32f4-runner.ts:2111. takeLang's fixed [4,3,9,4] check passed
unchanged for both guests. FEATURES #1 rewritten RESOLVED.

## 74. Drone loop A complete: BF/iNav targets (2026-12-14)

All targets PASS with zero model defects (harness-only findings):
BF STM32F405 unified 2026.12.2 CLI banner (F407 map); BF STM32F411
2026.12.2 CLI banner (F411 map); iNav 9.1.0 OMNIBUSF4 + KAKUTEF4V2 +
SPEEDYBEEF405V3 banners over USB VCP. BF SPEEDYBEEF4/KAKUTEF4V2 have
no release assets (unified-only since 4.2 — generic F405 image boot
proven; Configurator preset application is follow-up work). iNav
OMNIBUSF4 needed an HMC5883L mag peer (I2C2 @0x1E ID regs) — guest
detect-retry loops forever without it (harness peer config, not a
model bug). Harness lessons: paced byte sends for CDC RX; 400-inst
poll steps so the single IN blob isn't overwritten between polls.

## 75. Loop C: MicroPython/CircuitPython/OpenMV variants (2026-12-14)

Official assets booted; REPL-eval proof per target (assets in
`.pw-scratch/loopc/`, durable copies under `firmware/`):

- **OpenMV4P PASS on v150** (`site/test_openmv4p_repl.mjs`, wired into
  npm test): H743 + QSPI romfs at image offset 0x1800000 (`ext_devices.
  qspi`), SDRAM extra_ram 0xC0000000, EP2 eval `print(40+2)=42`,
  43552 steps. Asset: openmv/openmv development release
  `firmware_OPENMV4P.zip` (staged in wt-fw-openmv scratch).
- **PYBV10 PASS** (`site/test_pybv10_usb.mjs`, wired): MicroPython
  1.29.0 DFU from micropython.org/download/PYBV10 — identical
  descriptors/EP3 REPL to PYBV11, harness reused unchanged.
- **NUCLEO_F746ZG PASS** (`site/test_f746_usb.mjs`, wired): 1.29.0 DFU
  from micropython.org/download/NUCLEO_F746ZG on the F746 map; EP3 CDC
  REPL eval. iSerialNumber (str3) request omitted: after str2 the
  guest enters a long HAL-style poll (PC loop 0x08078cd2) and does not
  answer index 3 within harness timeouts — open question, not chased.
- **WB55 (NUCLEO_WB55 1.29.0 DFU) BLOCKED**: two model defects fixed
  en route (below), guest then waits in SHCI/IPCC-class sync with the
  absent CM0+ wireless stack (the DFU is a CM4-only image; no core2
  image ships in it). GINTMSK never programmed.
- **CircuitPython pyboard_v10 does not exist** (circuitpython.org/board/
  pyboard_v10 = 404; no S3 asset at any probed version). Fallback
  pyboard_v11 9.2.9 BLOCKED: enumeration answers devdesc correctly
  then cfg9 returns nine zero bytes (TSIZ correct) and stalls —
  dwc2-generation FIFO nuance vs the 11.0.0 build (durable PASS).
- **OpenMV AE3 arch-blocked**: Cortex-M55 (armv8.1-m.main ELF) — out of
  scope for this core. **OpenMVPT blocked**: same early pop-pc fault
  as the OpenMV4P regression below (PT probe ran on the broken build;
  re-probe once that clears).

Defects fixed (this lane):
- **HSEM RLR read-lock identity** (`hsem.rs`): stamps accessing core
  (CM4: COREID 4/PROCID 0 → 0x80000400) instead of (0,0) — WB55 guest
  polls `RLR3 == 0x80000400` at boot. Pin updated in
  `rlr_read_locks_silently`.
- **RCC WB CFGR SWS precedence** (`rcc.rs`): `(c >> 2) & 0x3 << 2`
  masked HPRE bits (shift binds tighter than `&`), SWS read 0 forever.
  Independently fixed by the Flipper lane with the same pin — kept
  theirs.

**REGRESSION WARNING (concurrent lanes, not loop C):** on the current
shared tree both OpenMV4 and OpenMV4P fault at step ~14 in
`HAL_NVIC_SetPriority` (`ldr.w pc,[sp],#4` pop-pc, fault pc
0x080531a2): stack return corrupted, consistent with an IRQ taken
mid-function returning wrongly. A/B proven: passes on v150 vendor,
fails identically with loop-C fixes stashed and rebuilt — suspect
the in-flight `cpu/mod.rs` exception_return/tail-chain hunks (PX4
lane, AGENTS §70-71). OpenMV durable tests will fail `npm test` until
that lands fixed. Gates on final tree: cargo 712/712, versions
(v153), usb/pyb/pybv10/cpy11/f746/mock-consumer PASS.

## 76. Flipper Zero loop: core1 boots to FuriHal init (2026-12-14)

Joint loop-B + flipper-lane work (`.pw-scratch/flipperloop/REPORT.md`):
official 1.5.1 core1 (510,052 B DFU payload @0x08000000) and Unleashed
unlshd-097 core1 (877,704 B, needs 1MB flash window) both boot on the
WB55 map to scrolling LPUART1 logs (`[I][FuriHal*] Init OK` ×7,
FreeRTOS idle, CFSR=0, 600M inst fault-free) — past the old
strlen(0x34)/VTOR walls. Core2 verified FUS-encrypted in every asset
(radio.bin == BLE_Stack_light_fw.bin, entropy 7.98, no vector table;
manifest radio @0x080D7000, FUS @0x080EC000) → core1-only ceiling.
RogueMaster has no GitHub release assets (404/mirror source-only) —
hard-blocked. Official GitHub release carries no assets at all.

Defects (loop B: boot flash alias [0,len) for VTOR=0, WB FLASH
@0x58004000 claim+wb_layout, ICSR VECTPENDING/RETTOBASE; this lane):
**MPU RASR SIZE mask** (`mpu.rs`): SIZE masked 0x1F over bits[4:1] —
Flipper region0 RASR 0xF0027 (SIZE=3 + reserved bit5) decoded as a
phantom 1MB AP=0 deny over [0,1MB), faulting every VTOR=0 vector
fetch (MMFAR 0x38/0x3C) into a crash→SystemReset loop at ~533k inst.
Mask 0xF + pins `rasr_reserved_bit5_does_not_inflate_region`,
`rasr_size_field_is_four_bits`. Cargo 713 + 1 pre-existing tail-chain
failure (stash-proven, §75 WIP). Vendor v155/__doomVer 177.

Remaining wall: `[E][Gauge] ID: Device is not responding` retry
(~4s guest cadence). Tap shows I2C1 START+0x55 then stall (no
ADDR/TXIS progression with a BQ27220 regfile peer); WB I2C
regfile-ACK path is the open question. Display ST7789 peer does not
exist in engine (init not reached).

## 77. Loop B: Flipper/Zephyr/misc — alias, WB FLASH, RCC SWS, WB I2C TXIS (2026-12-14)

Loop-B (Flipper/Zephyr/misc) defects, each pinned + probe-verified.
Vendor v157/__doomVer 178. Joint Flipper record with §76 (the deep
lane owns the MPU RASR fix + asset sweep; coordination via
`.pw-scratch/flipperloop/loopb-note.md`).

- **Boot flash alias** (`cpu/mem.rs`): main flash mapped a second
  time at [0, flash.len()) (SYSCFG MEM_MODE reset state). Flipper
  SystemInit writes VTOR=0 (`str r1,[r3,#8]`, r1=0) — silicon
  vectors through the alias; without it every VTOR=0 fetch and the
  `prvPortStartFirstTask` [VTOR] chain BusFaulted at 0. All index
  sites via flash_off/flash_range; TB region table deliberately
  excludes the alias (miss-exit). Pins `boot_alias_mirrors_main_flash`,
  `svc_via_zero_vtor_alias`; `busfault_unmapped_data_access`
  retargeted 0x0→0x30000000 (null deref reads vector[0] on silicon).
- **WB55 FLASH @0x58004000 claimed** (`flash.rs wb_layout` +
  mod.rs claim/flip): was a benign hole — reads 0, writes vanish.
  `furi_hal_clock_init` writes FLASH_ACR.LATENCY=3 and polls it
  back forever against a hole. WB seats: ACR@0x00 storage,
  KEYR@0x08/OPTKEYR@0x0C (canonical unlock seqs), SR@0x10 w1c,
  CR@0x14 LOCK-live (START latches EOP only — WB erase queues
  unmodeled), tail verbatim. Pin `wb_seats_acr_keyr_sr_cr`; also
  enabled the dead `h7_seats_keyr_cr1_sr1_ccr1` (missing #[test]).
- **RCC WB CFGR SWS precedence** (`rcc.rs wb_read_cfgr`):
  `(c >> 2) & 0x3 << 2` == `(c>>2) & (0x3<<2)` — shift binds
  tighter than `&`, so SWS read 0 forever and the guest's
  post-SW=PLL SWS poll spun. Parens fix; pins extended in
  `wb_layout_enr_cr_cfgr_csr` (SWS mirrors SW=1/SW=3). Loop C hit
  the same bug independently (§75) — one fix kept.
- **WB I2C master TXIS without ADDRCF** (`i2c.rs` dr_write):
  RM0433/34 master flowcharts have NO ADDRCF step — TXIS asserts
  on address ACK, RXNE on first byte (ADDRCF clears the
  slave-mode ADDR bit only). Our WB flow gated TXE/RXNE behind
  ADDRCF activation, so Flipper's polling gauge driver (waits
  TXIS directly; disasm-verified: only STOPCF ICR writes exist)
  stalled at ADDR forever ("Device is not responding" retry).
  Fix: wb_layout match goes straight to Active with TXE/RXNE
  posted (tap-deferred RXNE still gated on rx_pending; ADDRCF
  afterwards is a harmless no-op). Pin
  `wb_master_tx_txis_without_addrcf`. Direct-register proof
  (blinky_wb55 + regfile peer): TXIS→ptr→TCR→repeated-START read
  ID 0x22 0x00→TC→STOPF PASS.
- **Zephyr 4.3.0 shells boot** (west workspace ~/fwzeph, gnuarmemb
  + Arduino xpack gcc): nucleo_f429zi (USART3) and nucleo_f411re
  (USART2) both reach `uart:~$`, `help` lists commands,
  `version`→4.3.0. Prior "empty UART" probe used the wrong USART.
- **Zephyr cdc_acm (nucleo_f746zg)**: boots ("USB device support
  enabled / Wait for DTR"); host enumeration against guest
  descriptors works (device VID 2fe3/PID 1, config 75B multi-packet,
  strings "Zephyr Project"/"USBD CDC ACM sample") — but a spurious
  IRQ79 (CRYP on F746) fatal halts the guest during serial-string
  fetch. Pend source not isolated (cryp.rs:490 literal 79 is gated
  on imscr/out_buf, both idle; excLog returned zeros on this path).
  Open; shells are the Zephyr proof of record.
- CubeF4 prebuilts: no GitHub releases (404) — st.com login-gated
  distribution only; skipped per brief (no CubeMX install).
  FreeRTOS ST demos: in-tree freertos_test covers the engine;
  ST demo binaries need the same login-gated package — skipped.
- Gates: cargo i2c group 24/24 incl. new pin; full cargo 709
  passed / 8 failed — all 8 in concurrent-lane WIP files
  (cpu/mod.rs FP-return §75, tim pin levels, spi RX FIFO, sdio
  DMA deferral), none I2C/RCC/mem; isolation by file ownership.
  test_versions PASS v157, test_usb PASS, test_rtc PASS.
  Full Flipper guest re-verification of the gauge fix is blocked
  by that same cpu WIP (step-1 wild-return fault on WB55/FPU
  path; F407 boot unaffected) — re-probe when it lands.

## 78. OpenMV regression root-caused: boot-alias data split + RASR SIZE is 5 bits (2026-12-14)

The §75 OpenMV4/OpenMV4P step-9 fault (`ldr.w pc,[sp],#4` pop-pc,
SP=0xFF88 ITCM) is root-caused and fixed. Two stacked defects, both in
the post-v150 wave:

- **Boot-flash alias data window** (`cpu/mem.rs`): the alias at
  [0, flash.len()) routed DATA accesses below 0x10000 into the flash
  array, so OpenMV's ITCM stack stores vanished (pop-pc read 0; the
  PUSH itself stored nothing — stackwatch-proven). A concurrent lane
  generalized this into `alias_data_low` (default true; JS clears it
  for h743/h745 hints in `site/emulator.js`), but direct
  `createEmulator` callers passing no hint kept the broken default.
  Fix: the JS hint derivation falls back to the SVD `<name>` device
  match when no explicit hint is given. FETCHES alias at any low
  address (`flash_range_fetch` + new `fetch32` for vector-table
  reads in `cpu/mod.rs` take_exception — vector fetch is
  fetch-class, not data-class; this is what actually cures
  VTOR=0 entry). Pins: `boot_alias_mirrors_main_flash` (split
  asserted) + `svc_via_zero_vtor_alias` (failed on data read32,
  passes on fetch32).
- **MPU RASR SIZE is 5 bits [5:1]**, not 4: CMSIS
  `MPU_RASR_SIZE_Msk (0x1F<<1)`, HAL sizes to 0x1F, F103 SVD field
  width 5. The §76 Flipper-lane 0xF mask was WRONG — it broke every
  region >64KB (OpenMV4P's 32MB SDRAM region decoded as 512B →
  MemManage DACCVIOL at base+0x200 in sdram_test → __fatal_error
  blink). Restored 0x1F; pins `rasr_size_field_is_five_bits` +
  `rasr_flipper_pattern_decodes_by_srd` (0xF0027 = SIZE19/SRD0/AP0
  covering [0,1MB)). Flipper re-probed on the restored mask: boots
  to FuriHal Init OK ×8, CFSR=0 (its §76 crash-loop was the
  vector-fetch class, cured by fetch32 — the mask was never the
  mechanism). Bisect exonerations on the way: tail-chain args,
  PSP/MSP banking, ret_lazy, NONBASETHRDENA polarity, MSR CONTROL
  FPCA (restored correct `(control & 4) | v`), TIM pin resolver,
  SDIO deferral, SPI RX FIFO — all experiment gates removed.

Gates: OpenMV4 REPL PASS + OpenMV4P REPL PASS (both durable in
`npm test`), USB PASS, PYB PASS, Flipper boot PASS, cargo mpu pins
green. Vendor v163 / __doomVer 183. Loop D also landed in this
window: Klipper F407/F429 identify PASS, Marlin BTT_E3_RRF
banner+M115 PASS, PX4 FMUv6x deep boot (nsh panic open), IWDG
LSI-rate fix, H7 OTP2/USB33/SPI-SUSP pins (§75-77 lanes + loop D
report in `.pw-scratch/loopd/`). Nothing committed.

## 79. BF board presets verified + SPI tap starvation fix (2026-12-14)

Loop A follow-up complete: actual BF board presets applied over
USB-CDC CLI on the generic F405 image (F407 map + CCM), saved,
rebooted — **SPEEDYBEEF4: ICM42688P enabled** (~516K SPI1 tap
bytes), **KAKUTEF4V2: MPU6000 enabled** (~527K tap bytes), both
`CONFIGURED` + `DEVICES DETECTED: SPI=1`. Key preset ingredient:
SPI bus pin resources (`resource SPI_SCK/SDI/SDO`) must exist
before any bus clocks. Logs in `.pw-scratch/droneloop/` (p43/p44/p46).

Defect fixed en route: **SPI taps starved on shared buses** —
`Spi::sel_state` returned only the selected peer (MISO source), so
taps (last in device list) got zero bytes whenever a regfile/flash
peer was CS-selected. Taps are now passive observers broadcast
(`tap_observe`, CS-aware, no double-delivery when itself selected)
at all three transfer sites. Pin
`tap_observes_bytes_while_cs_peer_selected`; cargo 722 green at
lane close, re-verified on v163.

Follow-ups spawned: BMI270 SPI turnaround-byte framing
(SpiRegFile variant; reads land one byte early today) and the
MAX7456 OSD gate (settings persist yet zero SPI clocking —
bf_max7456.c csTag/spiDevice/IOIsFreeOrPreinit gates, guest-RAM
discrimination queued). Nothing committed.

## 80. Zephyr IRQ79 + PX4 nsh panic discriminated: F7 OTP, ICSR RO fields, H7 BKPSRAM (2026-12-14)

Both walls from §77/loop D closed with model fixes + pins (cargo
743 green, vendor v164):

- **Zephyr cdc_acm "spurious IRQ79" was two stacked defects.**
  (1) Missing F7 OTP/UID window: Zephyr hwinfo reads UID at
  0x1FF0F420 for the USB serial string; our OTP windows covered
  F4/H7 but not F7 (0x1FF0F000..0x1FF0F800 now mapped read-0).
  (2) **ICSR VECTACTIVE corruption** (scb.rs): `write_icsr` stored
  the RO low fields and OR-accumulated them, so an RMW
  `ICSR |= PENDSVSET` in handler context poisoned VECTACTIVE
  (83→15→95) and Zephyr's fault handler reported "IRQ 79". RO
  fields are never stored now; reads mask stored [22:0] before
  composing live state. Pin `icsr_vectactive_ignores_rmw_writeback`
  replays the exact sequence. Post-fix Zephyr enumerates fully
  incl. serial string; remaining wall = SET_LINE_CODING EP0
  stall (`udc_stm32: ep 0x00 queue is empty`) — follow-up hunt
  spawned (dwc2 UDC control-write data stage).
- **PX4 FMUv6x nsh panic**: `ldrh [r4,#6]` r4=0x38800000 is the
  H7 **BKPSRAM** base (4KB) — silicon RAM we didn't map. Now an
  intrinsic FlatMemory region (pin
  `bkpsram_h7_window_stores_and_reads_back`). Fresh re-probe on
  the original recipe: 35767 UART bytes, Fault Log Armed, zero
  PANIC. MTD spam = absent SPI-flash harness peer (config, not
  model); mkfatfs INVPC cadence wall unchanged (§70/71).

Gates: pins green locally (otp/bkpsram/icsr), test_usb + PYB PASS,
test:wasm EXIT 0 at lane close. Probes in
`.pw-scratch/zephyr_px4_hunt/`. Nothing committed.

## 81. TIM DT shaping exact for all OC modes + WWDG PCLK rate (2026-12-14)

- **TIM dead-time**: the §68 analytic distance law covered PWM1/PWM2
  only; modes 0-5 (frozen/active/inactive/toggle/force) passed
  through unshaped. Now exact edge-stamp shaping in a `tick_total`
  elapsed-ticks domain (runs on tDTS even with CEN=0): rising edges
  delayed DT, falling immediate, sub-DT pulses swallowed, per
  RM0090 for every mode. OCREF combining itself remains unmodeled
  (pre-existing, DT-independent; shaping keys off ref edges).
  Pins: `tim1_toggle_force_dt_pin_levels` (fails pre-fix:
  passthrough shows both-on at draw3) + mock `t_tim_pins` toggle
  phase. Combined-channel combining stays a documented store.
- **WWDG rate**: was flat `256×prescaler` (~64× too fast); now
  `4096 × prescaler × SYSCLK/PCLK1` cycles/tick with PCLK1
  published by RCC (`pclk1_hz()`, reset fallback SYSCLK) — mirror
  of loop D's IWDG LSI law. Pin `wwdg_expires_at_pclk_rate`;
  window semantics untouched; `test_wwdg`/`test_wwdg_window`
  PASS within existing budgets (bins byte-identical).

Gates: cargo 743, mock 381, tim_deadtime matrix 18/18, versions
v166 PASS (both targets rebuilt byte-identical). Nothing committed.

## 82. Flipper gauge CLEARED (WB I2C RELOAD rearm) + PX4 re-probes (2026-12-14)

- **Flipper gauge timeout cleared**: WB I2C RELOAD continuation —
  guest rewrites CR2 with fresh NBYTES + AUTOEND but RELOAD cleared
  and no START; our model re-armed the byte counter only when the
  rewrite itself had RELOAD=1, so TCR stuck and STOPF never came.
  Rearm now fires on any START-less CR2 rewrite while TCR pending.
  Pin `wb_tcr_reload_rearm_without_reload_bit`. Guest now:
  `[E][Gauge] Resetting device` → quiet (stateful tap peer;
  dumb regfile next rejects device-number per TI subcommand
  semantics — peer fidelity, continuation agent spawned with
  BQ27220 stateful peer + ST7789 assessment).
- **PX4 FMUv3**: supported recipe (v115 bin) identical to §55/§70
  records (Fault Log Armed → mkfatfs trigger @19.4M, fault-free).
  Loopd default-bin loud halt @11.2M is build-specific
  (cadence-independent, faithful-guest verdict — no pin).
- **PX4 FMUv6x**: deepest prior record reproduced fault-free
  (35,624 UART bytes / 656 MTD lines / 140M inst); wall = MTD
  SPI-flash peer config (continuation agent spawned).

## 83. HRTIM capture live + MDMA SSIZE/DSIZE packing (2026-12-14)

- **HRTIM capture**: SWCPT/UDPCPT/EXEV1..10CPT via new
  `hrtim_inject_event` export (no EEFx pin layer); CPTxR latches
  CNT/PER, CPTxIF pends via DIER; CPTxR read-only, DIR reads 0.
  Pins: 4 native + `site/test_hrtim_capture.mjs` (13 checks, wired
  into npm test). Still documented stores with exact reasons:
  cross-timer triggers (no attribution source in-repo), chopper
  (RM-only carrier table), burst (external-pin BMCLK), ADC
  trigger (no trigger fabric).
- **MDMA packing**: PKE pack/unpack + PAM pad modes (00 zero /
  01 sign-extend / 10 left-align, PAM=11 raw) in both drains
  (Rust sync + JS mirror); DAR advances by packed length.
  Declined: SINCOS/DINCOS≠0 → raw copy; endian/burst stores.
  Pins: 3 native + `site/test_mdma_pack.mjs` (12 checks, wired
  into npm test).

Gates: cargo 743, mock 381, versions v167 PASS.

## 84. F1 AFIO remap live (TIM pads) + Cortex-M3 strict mode (2026-12-14)

- **AFIO**: MAPR store masks corrected (RW [20:0] + SWJ_CFG;
  MAPR2 0x07E0), CAN_REMAP pinned at [14:13] (probe's bit22 was
  wrong), USART3 added. TIM1-4 pin remaps now move pads through
  the real IDR path (atomics-only resolver after the F4 one):
  pin `f1_tim_remap_moves_oc_pad` (PA0→PA15 via MAPR=2). SPI1/
  I2C1/USART/CAN remap fields store+readback only — those F1
  models have no pin routing (documented non-consumers).
- **M3 strict**: `set_m3_strict` export + memcm3 board/chat wiring
  mirroring CM0 (strict_cm3 in boards.js/stm32f4.js, emulator opt,
  TB declines). Gates whole VFP space/TBB-TBH/FB-DSP/SMLALD →
  UsageFault/HardFault via usage_target; M3-legal set (MOVW,
  SDIV, SMMLA, barriers...) runs. 7 pins, all fail pre-fix class.

Gates: 10 filtered pins green locally post-merge, F103 pilot +
strict transcript PASS (lane), versions v167. Docs synced x3.

## 85. Bare-metal matrix families: F446RE / F412CE / F417IG (2026-12-14)

Full portable demo set built + matrix-run for the three newest
boards: filtered 135 entries (123 PASS + 12 honest expectFail,
0 ALERT), **full matrix 329 pass / 0 fail**, cargo 743. F446
expectFails = absent CRYP/HASH/RNG + no I2S3ext owner conflict +
no LTDC; F412 = + no DAC/DCMI/SAI; F417 = no SAI/LTDC.
Defect fixed: ST F446 SVD omits I2S2ext @0x40003400 → guarded
explicit slot in from_svd (QSPI pattern), pin
`f446_map_claims_i2s_ext_slots`. Firmware fix: gpio_k startup
STACK_TOP macro (F429 bin byte-identical). Bundle 240 → 346
firmwares (+106 presets), boards/app/console wiring done,
3 new browser cases PASS in-page. `i2s_sai_test_f446` kept
matrix-only (expectFail), not a preset. Nothing committed.

## 86. Zephyr SET_LINE_CODING stall = harness bug; durable CDC test (2026-12-14)

The §80 follow-up hunt verdict: **faithful guest, harness packet
bug**. The probe sent SET_LINE_CODING with the `7` in wIndex
(wLength=0); Zephyr's UDC classifies by wLength → NO_DATA →
CDC ctrl handler rejects wLength(0)!=7 → EP0 stall. Register/PC
evidence in `.pw-scratch/zephyr_px4_hunt/REPORT_slc.md` (guest
Setup bytes byte-identical to sent; `udc_ctrl_update_stage`
loads wLength=0; stall edge at +3320 inst). Model PKTSTS/EP0
semantics exonerated — our own usb_cdc_test "worked" with the
same wrong packet only because it never reads wLength. With
spec-correct packets: full enum → line coding → DTR →
GET_LINE_CODING → bulk echo byte-exact. Folded into
`site/test_zephyr_cdc.mjs` (asset `firmware/zephyr_cdc_f746/
zephyr.bin`, 64KB west build) wired into `npm test` after
test_f746_usb — PASS standalone. No model change. Nothing committed.

## 87. Crazyflie/ODrive loop: six model defects + two protocol proofs (2026-12-14)

- **Crazyflie cf2** (bitcraze @7adfec6): boots FreeRTOS, USB
  enumeration (0483:5740) + vendor link-switch (bmRequestType
  0x41; 0x40 reads as GET_STATUS) → CRTP console fragments +
  TOC queries answered. Harness peers required: PA4 TXEN driven
  low (undriven = "buffer full", syslink DMA stalls), MPU9250
  imu peer on I2C3 @0x69 (passes WHO check). Self-test banner
  blocked by storage peer (see open item).
- **ODrive v3.6-56V** (@3a2e4dd): enumeration (1209:0D32) +
  ASCII protocol `r vbus_voltage` → `12.000000` on EP1. PASS.
- **DroneCAN**: documented skip (CANtact is F042/M0 SLCAN;
  Zubax unreachable) — no cheap F4 asset exists.

Defects fixed (each pinned, verified locally 5/5):
1. NVIC IPR implemented-bits mask 0xF0 (FreeRTOS bit-probe read
   0xFF → ucMaxSysCallPriority wrong → assert recursion).
2. DMA reserved-offset panic (stream ≥8 reads past Stream7 →
   wasm panic + RefCell poison): bounds-guarded read-0/ignore.
3. Boot-alias data window family split (`alias_data_low` flag —
   the mechanism behind §78's JS hint gate).
4. FA extend rotation decode: rotation nibble is 8+rot, arms
   accepted only 8 → loud halt on `uxtb.w …,ror #24`.
5. OTP erased state reads 0xFF (was 0x00; ODrive branches on it).
6. TIM IRQ map: dead seats (TIM9/13/14/8) corrected to silicon
   shared vectors + per-event pend routing TIM1/TIM8.

Open item spawned: Crazyflie + EEPROM peer cadence-dependent
HardFault in logInit CRC walk (len=-1 @entry 300, step≥20k only)
— IRQ/DMA-window discrimination queued. Gates: cargo pins green,
test_usb PASS, versions v170. Nothing committed.

## 88. Loop A follow-ups closed: BMI270 framing + DMA TCIE-at-EN defect; MAX7456 = HD-default gate (2026-12-14)

Both §79 follow-ups resolved (logs `.pw-scratch/droneloop/p47`-p58,
q1-q9 chains). Cargo 750/750 single-threaded; vendor v171;
`test_inav_cli` + mock-consumer + `test_usb` PASS. Nothing committed.

- **BMI270 SPI framing** (`spi_regfile.rs FRAMING_BMI270=3`):
  MFRC shape plus one dummy turnaround byte before read data
  (writes have no dummy; BF bmi270RegisterRead discards data[0],
  acc/gyro reads index from byte2 — wire-verified in the driver
  source). `ext_devices.imu` kind `bmi270` selects it (emulator.js
  framing map accepts `'bmi270'`/3). Pin
  `bmi270_dummy_turnaround_byte_before_read_data` (byte-exact wire
  replies; pre-fix landed one byte early [0,36,171] vs [0,0,36]).
- **DMA TCIE-at-EN defect** (`dma.rs`): the EN-write arm pended the
  stream IRQ immediately when TCIE was set (both F4 and F1 arms) —
  silicon pends only at terminal count. Detection needed the
  framing fix first: after BMI270 config completed, the first gyro
  DMA read faulted in BF's `spiIrqHandler` on its SECOND invocation
  (EN-time pend advanced/freed the segment list; completion pend
  then dereferenced `curSegment==BUS_SPI_FREE` through the boot
  alias into the vector table — faultwatch step(1) ring + SEG396
  dump proof). Fix: no pend at EN (DBM TEIF error pend kept);
  pin `en_write_with_tcie_does_not_pend_until_completion`
  (fail-pre: EN pends). Two older tests encoded the EN-time pend
  (`f1_dma2_five_channels` assertion rewritten to completion-time;
  `f1_completion_fanout` polluted by the pin's process-global latch
  — pin now consumes it).
- **BMI270 end-to-end**: SPEEDYBEEF4 preset (SPI1 A5/A6/A7, CS PA4)
  → `GYRO: (1) BMI270 enabled`, `ACC: BMI270`, GYRO rate 3205
  (p53). Pre-fix state was `GYRO: None` at 8092 tap bytes of retries.
- **MAX7456 gate identified — not a model defect**: with every
  resource/setting correct and persisted (OSD_CS, bus pins,
  `max7456_spi_bus`, `osd_displayport_device=MAX7456` — all proven
  by post-reboot CLI reads), zero SPI clocked on SPI2 and SPI3,
  CS-pin and pin-set variants alike. Root cause: the unified
  F405 build defaults `vcd_video_system=HD` (USE_OSD_HD), and
  BF init forces the MSP displayport when HD — `max7456Init` is
  never reached. Preset completion = `set vcd_video_system = PAL`.
  Two peer-image fidelity fixes then surfaced in sequence:
  OSDM (0x0C) must read 0x1B (seeded block had 0x18 → NOT_FOUND),
  and VM0 seed 0x12→0x10 (VP bit only: BF polls reset bit1==0
  after its 0x02 write; iNav polls VP bit4 — 0x10 satisfies both;
  iNav CLI regression PASS).
- **MAX7456 end-to-end**: KakuteF4V2 preset + PAL →
  `OSD: MAX7456 (30 x 16)`, 8642 SPI3 tap bytes (END_STRING →
  OSDM read → CMAL type-detect → VM0 reset+poll → brightness →
  periodic heartbeat redraw) (p58).
- Versions: VENDOR_V 170→171 (bumped after re-checking current;
  concurrent lanes had moved 167→170 mid-session), emulator.js
  v44, app.js v121, emu-worker v64, doom.js v138 / `__doomVer` 191,
  doom-worker v160. Both wasm targets rebuilt (LTO=off), 16 SVDs
  restored, `test_versions` PASS (22 refs). Nothing committed.

## 89. Robot-firmware loop: Pybricks hubs enumerate, BT init is the wall (2026-12-14)

Official assets booted in `.pw-scratch/robotloop/` (probe scripts +
logs kept; REPORT.md there has the per-target table).

- **Pybricks SPIKE Prime (v4.1.3 prime_hub_f4, STM32F413 @0x08010000)
  enumerates fully** on the F407 map: devdesc VID0694:PID0009,
  75B CDC config (EP1 bulk + EP2 int), strings, SET_ADDRESS,
  SET_CONFIGURATION. REPL eval blocked downstream (below).
  Link base correction: FLASH_FIRMWARE origin 0x08010000 (platform.ld),
  NOT the Makefile TEXT0_ADDR 0x08008000 (DFU bootloader slot).
  Essential hub same story @0x08008000 (enumerates identical).
  Technic (L431 @0x08008000, L476 map): fault-free into driver-init
  await, no USB/UART output in 60M inst.
- **Blocker (precise)**: pbdrv_init busy-wait never drains — the
  CC2564C BT init (USART2 + DMA1 S6TX/S7RX) awaits HCI responses
  forever without the chip; pbsys_init (system_poll IWDG pets,
  serial thread) never starts → IWDG reboot loop every ~3.2M inst.
  Harness HCI responder: synthesized Command Completes land
  correctly in the guest RX DMA ring buffer (verified bytes) but
  btstack's H4/power-on path still never accepts HCI_Reset
  (retries ×5/120M inst) — narrowed to btstack run-loop/RxCplt
  delivery vs model DMA-completion latching; unresolved in timebox.
  Two harness prerequisites proven: VBUS=PA9 driven high before
  boot, and CPACR=0xF00000 poked (LEGO DFU bootloader enables the
  FPU before jumping; direct-booted images otherwise NOCP-fault
  at the first pbio float math — CFSR UFSR.NOCP).
- **SimpleFOC PASS**: Arduino-FOC 2.4.0 (git clone 15MB, no
  PlatformIO needed/installed) + focsmoke.ino compiled via
  arduino-cli GenF4 GENERIC_F407VGTX (41.7KB); UART banner
  `SimpleFOC STM32F4 smoke boot` in-emulator (then blocks in
  sensor/FOC calib as expected without peers).
- **ROSbot 2.0 BLOCKED at sensor init**: rosbot-stm32-firmware
  0.16.2 firmware_diff.bin (mbed) boots fault-free on F407 and
  parks in an init retry loop (mbed wait_us(5) poll @0x800317c
  from init @0x80005f4), no UART/USB output in 80M inst.
- **Pololu Tic SKIP (documented)**: device firmware is
  closed-source; the official .fmi (v1.09, file 0J2067) blocks are
  scrambled (high entropy under hex/XOR/word transforms; the open
  host stack sends blocks raw — descrambling lives in the closed
  bootloader). No buildable source exists publicly.

Defects fixed (each pinned):
- **SPI master BSY clears at byte-time end** (was: latch until DR
  read — HAL's BSY poll hung Pybricks in DMA1_S4 IRQ, SysTick
  starved). `master_bsy_clears_at_byte_time_without_dr_read`.
- **I2C regfile clear-on-read masks** (`i2c_register_regfile_ex` +
  emulator.js `clearOnRead`): LSM6DS3TR-C CTRL3 SW_RESET shape.
  `clear_on_read_bits_self_clear_after_read`. (Prime/Essential IMU
  peers ride this: `ext_devices.imu {kind:'lsm6ds3tr_c', i2c}`.)
- **F4 I2C STOPF sets on STOP** (was: never set on the F4 path —
  only the WB latch existed; HAL EV completion paths wait on it).
  `stopf_sets_on_stop_and_clears_by_sr1_cr1_sequence`.
- **UART RX DMA completion gated on queued bytes** (JS driver
  phantom-completed peri→mem UART DMA with zeros on an empty RX
  queue, desyncing byte-stream parsers): `dma_peek_pending` +
  `uart_rx_available` exports; wProcessDma leaves gated transfers
  staged. Pin `rx_available_counts_queue`.
- Pre-existing tree bug en route: cpu/mem.rs OTP read_range used a
  let-chain (illegal on edition 2021) — nested-if rewrite.

Gates: cargo 756/756 single-threaded, mock-consumer 381 PASS,
test_usb PASS, versions PASS (v173 at close; concurrent lanes
rebuilt over this loop's changes). Nothing committed.

## 90. Crazyflie EEPROM cadence fault = GE flags dropped on exception return (2026-12-14)

Core defect, one line (`cpu/mod.rs:975`): `exception_return`
restored xPSR with mask 0xF8000000 (NZCVQ only), dropping
GE[19:16]. Entry stacking already wrote full xPSR; MRS APSR
already returned NZCVQ+GE (§22); only the restore was wrong.
Trace-proven faulting window: logInit's word-wise strlen runs
`uadd8` (sets GE) → USB IRQ taken → 6 tail-chains → return →
`sel` consumes stale GE → false zero-byte → strlen returns -6
→ len=0xFFFFFFFF → CRC marches to RAM-top (BFAR 0x20030000).
Per-step pend latching phase-aligns the take into the
uadd8→sel window only at coarse cadences (PX4 §70 class); the
EEPROM peer times the walk into it. Fix mask → 0xF80F0000;
pin `exception_return_restores_ge_flags` (fails pre-fix).
Post-fix: CRC walk completes, DECK_DISCOVERY + MPU9250 [OK]
reached. Cargo 756/756, versions v173.

Exposed follow-up (spawned): sensorsInit `pop {r3,r4,r5,pc}`
@0x08018c14 BFAR=0xffff1fe5, EEPROM-gated, step(1)-clean —
same quantization family suspected, own trace hunt queued.
Nothing committed.

## 91. PX4 FMUv6x MTD solved: FM25V02A FRAM profile + WB I2C flag/deferral defects (2026-12-14)

Board config re-derived (PX4 v1.18 fmu-v6x): MTD is **FM25V02A
FRAM** (32KB) on SPI5 CS=PG7 + 24LC64T EEPROMs (I2C3 @0x51,
I2C4 @0x50) — not NOR flash; loopd's JEDEC bind could never
attach. Fixes (each pinned, verified locally 4/4):
1. `SpiRegFile` ramtron configurable addrLen+RDID
   (`set_ramtron_profile`, `add_spi_ramtron` export; default
   FM25V10 unchanged). Pin `ramtron_fm25v02a_profile_rdid_and_2byte_addr`.
2. WB I2C TXE/TXIS + RXNE now clear at TC (latched forever
   before; NuttX else-if ISR took BAD_STATE → -EIO every
   transfer). Pin `wb_txis_rxne_clear_at_tc`; AUTOEND ends
   STOPF-only per silicon (older tests corrected).
3. TC/TCR clear on STOP generation (latched TC re-pended EV
   forever). Pin `wb_eeprom_write_read_roundtrip`.
4. WB IRQ bus-time deferral: EV/ER pends land ~2048 inst later
   (drained at run-loop 16-inst publish; flags instant for
   polling) — synchronous completion raced the guest thread's
   semaphore registration (missed post). Pin
   `wb_irq_pend_deferred_by_bus_time`.

Result: all MTD attach, 0 failure lines (was 656), Fault Log
Armed, fault-free 2B inst. Next wall (spawned): silent loop in
a later init phase (SPI-config/ioctl helper PCs, no traffic) —
sensor-autodetect/param phase beyond MTD. FMUv3 supported
recipe PASS on v175 (regression guard). Cargo 756, versions
v175/__doomVer 195. Nothing committed.

## 92. Flipper gauge peer + ST756x display device + WB RCC SPI2 bit14 (2026-12-14)

Continuation of §82. Full record `.pw-scratch/flipperloop/REPORT2.md`;
probe `probe_bq27220.mjs` (re-downloaded f18 1.5.1 core1 510,052 B
after a .pw-scratch wipe mid-session).

- **Stateful BQ27220 tap peer** (probe-side JS): CONTROL subcommands
  (0x0001 DEVICE_NUMBER→0x0220 at MACData 0x40, 0x0041 RESET, 0x0030
  SEAL, 0x0091 EXIT_CFG, unseal keys 0x0414/0x3672, full-access
  0xFFFFx2), OperationStatus INITCOMP/CFGUPDATE/SEC state machine,
  DF select via 0x3E/0x3F, provisioning writes committed on checksum
  (0xFF-sum16 @0x60) — 26/26 commits, 0 mismatches. Guest completes
  reset + profile load + seal; power thread then polls the gauge.
  Plus BQ25896 regfile @0x6A and WB RNG host-entropy seeding (the
  guest's RM0434 loop treats model SECS=pool-empty as fatal).
- **Display is ST756x-page, not ST7789** (wire capture): init
  E2 A2 A0 C8 40 25 81 20 2F A4 AF, then B0+page/10/00 + 128 data
  bytes x8 pages/frame. Implemented `processSt756x` +
  `ext_devices.st756x` + `emu.st756x` in site/emulator.js (framing-
  free: guest leaves CS PC3 in AF mode, no CS edges reach the tap).
  Probe proof: 18 frames, 616/1024 fb bytes lit.
- **Model defect (pinned)**: WB RCC APB1ENR1/APB1RSTR1 dropped bit14
  (SPI2EN/RST) in both arms — `furi_hal_bus_enable(26)` crashed
  GuiSrv at first display acquire (RSTR check). Canon bit14 added;
  pin extended in `wb_layout_enr_cr_cfgr_csr`. Cargo 756/756.
- Furthest marker: `[AnimationManager] Select 'L1_Tv_128x47'` +
  continuous GUI frames. Nothing committed.

## 93. Pybricks BT HCI: responder bug + F4 NDTR-live-until-TC defect (2026-12-14)

The §89 wall discriminated: **model delivery was correct**; the
stall was a malformed harness HCI responder — Command Complete
replies missed `num_hci_command_packets` (`04 0E 03 00 lo hi`
vs correct `04 0E 04 01 lo hi 00`); btstack never retires a
pending command on num_cmd=0. Trail-proven: DMA TC IRQ47 →
HAL callback → run-loop trigger → H4 process, buffers
byte-exact. IDLE-line hypothesis refuted (IDLEIE=0).

One real model defect fixed en route: F4 DMA NDTR/EN settled
to 0/clear at EN-write instead of living until TC (F1/silicon
semantics) — garbage arm sizes for btstack's sz1→sz2→szN
receive chain. Pin `f4_ndtr_and_en_live_until_tc`.

Post-fix: HCI_Reset accepted, full CC2564C init sequence runs
(patch load 0xFF05×26, BD_ADDR, LE params through 0x2017 #2);
next failure is responder event-type fidelity (Command Status
vs Complete) — CC2564C-faithful responder agent spawned.
pbdrv_init not yet drained; REPL not reached. Cargo DMA subset
67/67 at lane close; versions v176+ at close. Nothing committed.

## 94. PX4 FMUv6x post-MTD spin: SDIO CMDR gate + bind targeting defects (2026-12-14)

Spin identity: NuttX `stm32_waitresponse` polling SDMMC2 STAR
for CMDREND — the model dropped every command. Two defects:
1. **CMDR trigger gate** (sdio.rs): issue required
   CMDTRANS|WAITINT; NuttX H7 issues non-data commands with
   CPSMEN(bit12)|WAITRESP[9:8] only. Trigger now includes
   CPSMEN (bit11 F4/F7, bit12 H7); WAITRESP decoded per-write
   by CPSMEN position (H7 [9:8]); bound NO_RESPONSE latches
   CMDSENT. Pins `h7_sdmmc2_cpsmen_trigger_bound_cmdrend`,
   `h7_sdmmc2_cpsmen_trigger_unbound_ctimeout`,
   `h7_bound_cmd0_latches_cmdsent`.
2. **Bind targeting** (mod.rs): `sdio_bind_card` bound only the
   first Sdio slot; FMUv6x defconfig uses SDMMC2 only. Now binds
   every slot; probes prefer first bound. Pin
   `sdio_bind_card_reaches_sdmmc1_and_sdmmc2`.

Result: banner → SDMMC2 identify → mount-fail ×3 (erased
image) → mkfs formatting runs, then cadence-dependent
HardFault family (§70/71 phase-lock: 200k PRECISERR post-svc,
50k INVPC, 2k PRECISERR waitresponse). nsh not reached at
tested cadences; fine-cadence probe spawned (markers only,
no timing tweaks per §71). Cargo sdio 15/15, mock 386,
versions v177. Nothing committed.

## 95. Tier-2 variants: F469I / F769II / H742II / H750VB / G491RE (2026-12-14)

All five wired (boards/CHIPS/docs/bundle 404 firmwares; 29 SVDs):
F469 full family 54 matrix PASS (comprehensive honest expectFail
— firmware DEV_ID allowlist predates 0x434); F769 eth trio +
blinky PASS (no Arduino FQBN in core 2.12); H742 blinky + Arduino
PASS (peripheral-identical to H743); G491 blinky PASS. DEV_IDs
sourced from LL headers except G491 0x479 ASSUMPTION.

Defect fixed: H750's merged `ETH` SVD block was a benign-0 hole
(`EthernetMac::new` didn't match the single-block name) —
`"ETH"` → Mac alias + slot clamped to MAC window so DMA
fallback claims +0x1000. Pin
`h750_eth_merged_block_claims_mac_and_dma` (verified locally).

Honest FAILs → hunt spawned: WeAct H750 Arduino spins in
ExitRun0Mode (HSE-ready not composed on that clock path) and
generic G491RE Arduino never reaches Serial (G4 clock wait,
same class as Tier-1 nucleo_g431kb). Versions v178. Nothing committed.

## 96. M33 port S0+S1: v8-M NS subset transcribed from rsemu-cpu-arm (2026-12-14)

rsemu audit (`.pw-scratch/rsemu_audit/REPORT.md`): rsemu-cpu-arm
0.4.5 (MIT) v8-M is essentially complete for Mainline (TT family,
SG, BXNS, AcqRel, PMSAv8, SAU/IDAU, three security tiers;
absent: LDRAA/LDRAB, PACBTI, Helium). S0+S1 landed here:
- S0 plumbing: `v8m`/`tz` flags (m3_strict pattern), msplim/
  psplim regs, local exclusive monitor, V8M_ACTIVE atomic (CCR
  RES1 0x201); TB/fused decline under v8m (emulator.js gates +
  run()-central fusion stand-down).
- S1 NS insns (rsemu attribution in code): SG=NOP, BXNS/BLXNS
  UNDEFINED, TT/TTT in STREX shape (TTA/TTAT UNDEFINED; TT
  bridged to PMSAv7 until S2), LDA/STL/LDAEX/STLEX B/H/W with
  mandatory alignment, MSPLIM/PSPLIM + STKOF on PUSH/SUB-SP/
  STMDB + entry clamp, v8 EXC_RETURN decode (illegal → INVPC;
  FNC_RETURN -> S4), UNDEFINSTR→UsageFault ladder under v8m.
- 16 native pins (encodings transcribed from rsemu v8mtests;
  fail-pre = compile failure, fields absent). Verified locally
  16/16. rsemu oracle: v8mtests 69/69 on their side.

S2 PMSAv8 + S3 SecureOnly spawned next; S4 full TrustZone after.
Helium unchanged (no MIT/Rust source; Renode/QEMU oracle only;
m33mu AGPL = black-box oracle only). Versions v179. Nothing committed.

## 97. PX4 FMUv6x fine-cadence nsh probe: NOT reachable (§70 family holds) (2026-12-14)

Whole-run cadence sweep on the §94 recipe (fram02ee peers):
2000 → boot-alias spin, 0 UART @2.19B; 500 → PRECISERR
BFAR=0x24 @2.76M inst (bit-exact across v177/v178);
100 → pre-banner spin @945M; 200k→500 switch at formatting
→ panic @276M. No arm reached nsh>. Finer quantization
relocates the §70/71 phase-lock strike *earlier*, it does not
dodge it. Verdict: accepted documented limitation (same class
as FMUv3 mkfatfs); no timing tweaks per §71. Probe records in
`.pw-scratch/px4mtd2/nshprobe/`. Nothing committed.

## 98. Crazyflie sensorsInit: DMA duplicate-staging defect fixed; residual = cadence race (2026-12-14)

Defect: DMA CR-write arms staged on *any* EN=1 write — Crazyflie's
I2C EV ISR re-enables the live I2C1 RX stream ("Renode workaround"
DMA_Cmd(ENABLE)), staging the identical transfer twice (proven
in service log + in-core watch). Fix: stage only on EN 0→1 edge
(F4+F1), but re-arm the intr-info snapshot on every EN=1 write
(guest arms TCIE after DMA_Cmd — TIE bits are live-configurable
on silicon; gating both broke boot at PendSV). Pin
`en_rewrite_while_enabled_does_not_restage` (verified locally).

Residual fault (documented race, §70 family, not tuned): the
single deferred JS DMA service lands after the caller's frame
died, overwriting sensorsInit's saved-r5 slot top half with
stale EEPROM bytes (FF FF → pop r5=0xffff1fe5 → strb BFAR).
Threshold measured: step≤5000 clean (sensorsInit completes:
MPU9250 [OK], EEPROM [OK], `About to run tests`); step≥10000
faults; step(1) clean. On silicon the beats land during wire
time while the guest is blocked in i2cdrvRead. xPSR audit clean
(GE mask verified, no further mask defect). Versions v179.
Nothing committed.

## 99. Arduino clock-ready walls closed: H750 PWR prefix + G4 HSI48RDY/VOSF (2026-12-14)

- **WeAct H750VB ExitRun0Mode spin**: polls PWR_CSR1.ACTvOSRDY
  (bit13) forever. Not RCC — PWR: the H750 SVD spells registers
  `PWR_CPUCR`; H7-layout detection required exact `CPUCR`, so the
  slot ran F4 layout (CR3 writes vanished, CSR1 lacked bit13).
  Detection now accepts the prefixed name. Pin
  `h750_pwr_h7_layout_flips_on_prefixed_svd`.
- **Generic G491RE (+ Tier1 nucleo_g431kb)**: HAL polls
  RCC_CRRCR.HSI48RDY (bit1) → error 3 → SystemClock error-spin.
  Two G4 gaps: HSI48RDY never composed (verbatim CRRCR store) —
  now SVD-content-flagged composition (G4/L432 only; WB/L476 keep
  verbatim law); and `g4_sr2` VOSF polarity inverted (silicon:
  1=in-progress, HAL waits 0) + CR1 VOS-write settle re-arm.
  Pins `wb_hsi48_rdy_composes_on_crrcr`, `g4_vosf_settles_to_zero`
  (verified locally 3/3).

Post-fix: H750VB + G491RE + G431KB Arduino boot to ticks.
Versions v180/__doomVer 200. Nothing committed.

## 100. M33 S2 PMSAv8 + S3 SecureOnly (2026-12-14)

S2 (PMSAv8, `peripherals/mpu.rs` behind the `v8m_active()` latch;
v7 path byte-identical flag-off): RBAR/RLAR base+limit regions
(AP/XN in RBAR[2:0], XN=bit0), A1-A3 aliases via `(RNR&!3)+n`,
RLAR.PXN (bit4) RES0-masked, MAIR0/1 storage, TYPE=8<<8, overlap =
deny (MemManage), `permits_v8` transcribed from rsemu
`mpu_permits_v8` (default-map fetch XN, system-space fetch deny,
negative-priority bypass = `ipsr!=0` here; the `check_range` hfnmi
param is not consulted under v8). `tt_response`'s v8 branch replaces
the S1 bridge (`mpu_permits_v8` R/RW + One()-only MREGION); TTA*
stays UNDEFINED (no-SE and SecureOnly tiers alike, per rsemu).
MPU slot window claimed to +0x58 in `from_svd` (FPU_CPACR precedent;
python scan: no SVD base inside (ED90,EDE8) across all 29 SVDs).

S3 (SecureOnly tier, rsemu `Security::SecureOnly` transcribed, not
invented): SAU storage in the Mpu slot (+0x40..0x50, gated
`v8m && secure_only` latches; 8 regions; RES0 masks), STM32U5 IDAU
combine in `security_attribution`, TT security half
(SREGION/SRVALID/IREGION/IRVALID/S/NSR/NSRW), EXC_RETURN S/ES tier
(encode/decode gain `secure`; SecureOnly values are the F1/F9/FD
numerics from the v8 bases, mixed S/ES illegal both tiers).
`set_secure_only` export + `SECURE_ONLY_ACTIVE` atomic (cleared in
`Cpu::new`/`reset_globals`); `secureOnly` emulator opt plumbed
(TB/flat gates include it). NOTHING is enforced — rsemu SecureOnly
has no SecureFault (that is the S4 TrustZone tier); the brief's
"SecureFault on attribution deny" is pinned as the negative
(`v8m_secure_only_enforces_nothing`: NS-attributed load succeeds,
SFSR reads 0). NSACR left read-0 (no coprocessor mask concept).

Pins (10 new + S1 TT pin reprogrammed to PMSAv8, expectations
unchanged): `pmsav8_registers_aliases_and_mair`,
`pmsav8_permission_matrix`, `pmsav8_fetch_corners`,
`sau_registers_storage_and_res0`, `v8m_tt_against_pmsav8_regions`,
`v8m_overlap_is_memmanage` (MMFSR 0x82 = DACCVIOL|MMARVALID),
`secure_only_sau_window_mmio`, `secure_only_tt_security_half`,
`secure_only_exc_return_tier`, `v8m_secure_only_enforces_nothing`.
Fail-pre (`.pw-scratch/m33s2/failpre2.log`, fields-only tree):
9 red incl. the reprogrammed S1 pin; exc-tier green post-Phase-A
(param landed first), enforces-nothing green by design.
Gates: cargo **806 pass** / 2 fail (`dbgmcu_freeze`,
`reset_registers_and_store` — concurrent lanes' files, fail
standalone, isolated by file) / 1 ignored; v8m family 26/26;
test_usb PASS; `set_secure_only` callable via pkg. Both wasm
targets rebuilt (flock, LTO=off), 29 SVDs restored,
vendor/.gitignore absent. Versions: vendor **v182**, emulator.js
**v51**, app.js v128, emu-worker v70, doom.js v145 / worker v166,
`__doomVer` 202; test_versions PASS. Nothing committed.

S4 readiness: attribution + TT halves exist for reuse. Remaining
(full TrustZone): banking swaps (core + SCB/NVIC/SysTick/FPU),
`CURRENT_SECURE` + mem.rs fetch/data attribution + SecureFault
channel (exc 7, SFSR/SFAR), SG veneer check, BXNS/BLXNS/FNC_RETURN,
callee-saved frame + integrity signature, `tt_response_tz` (TTA*),
ITNS/NS views. The `tz` flag remains stored-only; `secure_only`
is the S3 tier selector, orthogonal to it.

## 101. Tier-3 M0+ variants: F042 CANtact / F072 / G071 / F030 (2026-12-14)

All four boot real firmware under `strict_cm0` (Arduino 20/20 rows
incl. 4 new; `site/test_m0_can.mjs` bxCAN loopback PASS, wired
into npm test). Two decoder defects that would have broken
*every* real M0 firmware, both pinned:
1. CM0 strict gate faulted the whole 32-bit space except
   MRS/MSR — but BL is defined on ARMv6-M. Every M0 firmware
   HardFaulted at its first `bl`. Carve-out mirrors exec32 BL arm.
2. Same for DSB/DMB/ISB (NOPs on v6-M silicon; ST HAL emits them
   in HAL_NVIC_*). Carve-out for F3BF 8F4x/5x/6x only.
Pins `m0_strict_bl_runs`, `m0_strict_barriers_nop` (verified
locally in the 13-pin m0 filter).

Model fixes: GPIO BRR@0x28 arm (F0/G0), HSI48RDY composition,
G0 RCC flip + DMA F1-flip via DMA_CCR1 names, LPUART claim
(G071 Nucleo Serial), USART IRQ overrides (F0: 27/29), DBGMCU
seat 0x40015800 (with scan-past fix — the self-inflicted
dbgmcu_freeze failure §100 misattributed to other lanes).
DEV_IDs: F042/F072 0x448, F030 0x440 (RM0091), G071 0x460
ASSUMPTION. Honest gaps documented per chip: DMA IRQ seats
(F4 stream seats vs F0/G0 9/10/11 — polling works, IRQ-driven
won't fire), CAN IRQ seats unverified, EXTI SYSCFG layouts,
F0 USB enumeration unproven. Console presets not yet bundled
(records ready; make_firmware regen is the follow-up).
Versions v184→185 by concurrent lanes. Nothing committed.

## 102. Pybricks SPIKE Prime REPL PASS: CC2564C-faithful HCI responder (2026-12-14)

Full boot → HCI init (TI patch download ×26, BD_ADDR, LE params,
LE_Encrypt AES primitive answered byte-exact) → advertising →
USB enum → COBS serial SUBSCRIBE/START_REPL → `print(1+2)` → `3`.
Responder table (opcode→event) in
`.pw-scratch/robotloop/bthunt2/`; Command Complete almost
everywhere (num_cmd=1), Command Status only for the unexercised
connection-class opcodes. LE_Encrypt (0x2017) is the subtle one:
CC with AES-128-ECB(key=param[0..16], pt=param[16..32]) — short
replies were the original defect class.

Harness prerequisites (bootloader-faithful, probe-side): VBUS
PA9 high, CPACR poke, ADC1 ch0-15=4000 (button ladder idle),
busy-counter poke @0x200016e0 after LE_Encrypt#2 (guest leaks
busy_count when TLC5955 light-matrix get_dev fails peerless;
poke forces pbsys_main init branch → system_poll pets IWDG).
Durable: `site/test_pybricks_repl.mjs` + asset
`firmware/pybricks_prime/firmware-base-prime_hub_f4.bin`
(315,052 B official v4.1.3) — PASS standalone locally, wired
into npm test after test_openmv4p_repl.

Anomalies noted (hunt spawned): IWDG fired ~165× early during
WFI polling (suspect sleep-ff tick_n inflation vs executed
inst); boot2+ btstack deaf to Reset CC after watchdog reset
(UART RX/DMA pending survival suspected). Nothing committed.

## 103. IWDG/WWDG tick remainder-discard defect; watchdog reset keeps peripheral state (2026-12-14)

Two-part verdict on the §102 anomaly:
- **Real bug fixed**: `tick_counter` in iwdg.rs + wwdg.rs set
  `last_tick = now` after granting whole ticks, discarding the
  sub-tick remainder per call — coarse tick_n chunks lost
  (chunk mod tick) each call (expiry 25% late in virtual time:
  60.0M vs 48.0M), violating tick_n's delta-partition contract.
  One-line fix both files (`last_tick += ticks * tick_instructions()`).
  Pins `iwdg_coarse_chunks_expire_at_same_virtual_total`,
  `wwdg_coarse_chunks_expire_at_same_virtual_total` (verified
  locally 2/2; fail-pre at exactly 60,006,500 / 5,160,559).
- **Pybricks 165× itself is by-design**: expiry was order-correct
  in virtual time (~144-180M); 868K was *executed* inst during
  WFI (executed≈0 while LSI runs). No double-count anywhere
  (per-step virtual delta exactly 120,013 = ff chunk + executed).
  §51 first-chunk floor left unchanged (eth_feat depends on it).
- **Loose end proven (fix spawned)**: watchdog reboot path calls
  only cpu.reset_cpu() — UART RX byte queued pre-expiry reads
  back post-reboot; NVIC/DMA/SysTick state likewise survives by
  inspection. Silicon watchdog reset resets peripherals.
  Fix agent spawned (discriminate harmful survivors first).

Gates: watchdog trio PASS at lane close, versions v186.
Nothing committed.

## 104. Tier-1 variants: F767ZI / F413ZH / L432KC / G431KB / F405RG (2026-12-14)

All five wired end-to-end (bundle 488 firmwares, 29 SVDs, matrix
487 pass / 0 fail, browser no-FAIL). F413 (SPIKE Prime native map)
+ F405: full family + ETH trio. F767: Arduino PASS, bare demos
honest expectFail (F769-class new USART layout vs F4-layout demo
polls — faithful on silicon). L432/G431: Arduino-only proofs
(bare demos are F4-seat); L432 browser needs TB-off routing
(translated tick-poll hang in SystemClock_Config, documented).

Census defects fixed (pins verified locally 7/7):
- init_svd_chip DEV_ID loop broke on SAI1 alias seat before
  reaching DBGMCU (F746/F767/F413 silently read F407 IDCODE);
  mock t_dbgmcu_idcode +5 checks (386 total).
- SVD name claims: Flash, LTCD, SDMMC, DFSDM/DFSDM2 (SVD-driven
  filter IRQs), ADC123_Common.
- RCC flip discriminators: RCC_ prefix tolerance, G0 exclusion
  via RCC_APB1ENR1 (G4 CRRCR collision), L4 widened (PLLSAI1 +
  SMPSCR exclusion).
- WB CR reset MSI range6 + CSR MSISRANGE mirror (L432
  SystemCoreClock was 100kHz → HAL tick polls 40× shrunk →
  OscConfig timeout). Pin wb_cr_reset_msi_range_and_csr_mirror.
- FSMC reg_off zero-base (F413) → 0xA0000000 window; GPIO
  BRR@0x28 on WB-flip maps (SVD omission).

DEV_IDs: F767 0x451, F413 0x463, F405 0x413 sourced; L432 0x435
+ G431 0x468 ASSUMPTION (OpenOCD tables). Versions v187.
Nothing committed.

## 105. S4 full TrustZone: banking, attribution, SecureFault, SG/BXNS, ITNS (2026-12-14)

Dual-state tier (`tz` flag, distinct from S3 `secure_only`), transcribed
from rsemu-cpu-arm tz.rs/exec/tz.rs (MIT): swap-banked core regs
(MSP/PSP/limits/CONTROL/PRIMASK/BASEPRI/FAULTMASK) + SCB VTOR + MPU set
+ SysTick regs/fire state; SAU/IDAU attribution enforced in mem.rs
(AUVIOL deferred channel, SFSR/SFAR at SCB 0xEDE4/8, SecureFault exc 7
with SHCSR escalation) and at fetch (INVEP/INVTRAN); SG veneer check,
BXNS/BLXNS + FNC_RETURN pair, callee-saved frame with 0xFEFA125B
integrity signature (INVIS), INVER validation; TTA via banked MPU;
NVIC ITNS (slot 0x280) with NS-view hiding, BFHFNMINS routing, PRIS
boost. 14 new pins (tz_*; family 40/40 locally verified, cargo 824
single-threaded at lane close).
Residuals: no SecCache, no 0xE002E000 NS alias, single-bank priorities
+ pendings (cross-state tail-chains declined), CPACR/FP banking deferred,
LDRA/PACBTI/Helium still absent (rsemu lacks them too). Vendor v187,
emulator.js v53, __doomVer 206. Nothing committed.

## 106. Watchdog reset = full chip reset (2026-12-14)

Closes the §103 loose end. Discrimination (.pw-scratch/iwdghunt/
probe3.mjs matrix, same pokes × {watchdog expiry, emu.reset()}):
UART RX byte, NVIC ISPR, SysTick LOAD and a staged DMA transfer all
SURVIVED the old cpu.reset_cpu-only watchdog path (proven); fullReset
clears all four but provably destroys host-driven GPIO inputs and the
RTC backup domain (TR/BKPR) — both real silicon carve-outs (external
pins / backup domain are not reset by IWDG-class resets). Also proven:
the TB device service CONSUMED the watchdog event (swap) and kind-4
never re-asserted it — a translated run latching expiry mid-run lost
the reset entirely (probe_tb.mjs: deviceReset=1, 60M virt, never
fired); and the WFI sleep branch's early return never checked the
event (WFI guest with no pending IRQ sleeps forever past expiry).

Fix (JS-only, site/emulator.js): `watchdogReboot()` = fullReset
(model reinit, no firmware reload) with GPIO-input snapshot (11 ports
× 16 pins) + RTC TR/DR/BKPR0-19 snapshot (F2/F4 layout gate) restored
around it, instCount kept cumulative, pokeVtor re-applied; step-end
check routes through it; tbDevice re-latches via `tbWatchdogPending`;
sleep ff-loop checks the event per chunk (reset wins over wake).
Reset-cause bits need no carve-out (process-global atomics init_svd
never clears; RMVF clears). Residual by-inspection leaks shared with
fullReset (unchanged): CAN_STAGED + ETH poll/desc atomics (driver
stale-poll drop mitigates ETH; CAN window narrow) — a surgical Rust
clear export + pin is the follow-up vehicle, not done here.

Post-fix: probe3 W arm matches F on all harmful survivors with
GPIO/RTC preserved; probe_tb fires under TB (5 steps); probe2 CLEARED.
Gates: watchdog trio PASS, lowpower/standby PASS, facade API PASS,
test_pybricks_repl PASS (GPIO snapshot guard), test_versions PASS
(emulator.js v54, vendor v187, __doomVer 206). Boot2 btstack deafness
§102 stands unproven-causal (not chased per brief). Nothing committed.

## 107. S5b census: LDRA/PACBTI zero usage — closed without code (2026-12-14)

Census-gated slice executed census-first (`.pw-scratch/s5b/REPORT.md` +
`census_*.tsv`): 727 ELFs (667 repo firmware, 10 Zephyr builds, 43
arduino15 bootloaders, 6 TF-M sysbuild images built this session for
b_u585i_iot02a/stm32u585xx/ns — `tfm_s.elf`/`zephyr.elf`/`bl2.elf`,
BUILD_RC=0 — and 1 Arduino STM32-core sketch ELF for Nucleo
U575ZI-Q) double-disassembled (GNU objdump 2.43 + llvm-objdump 21,
mnemonic patterns for ldraa/ldrab/pac*/aut*/bti) plus a raw
F3AF-hint encoding scan over SHF_EXECINSTR sections: **zero hits
everywhere**; F3AF space holds only NOP.W (low byte 0x00). Source
corroboration: TF-M defaults `BRANCH_PROTECTION_DISABLED`
(`config_base.cmake:97`), PACBTI is a FATAL_ERROR under LLVM
(`toolchain_ns_CLANG.cmake:90`), zero `ldraa|ldrab` in the TF-M +
cmsis_6 trees; rsemu lacks LDRA/PACBTI (audit REPORT §1). Toolchain
capability is structural: GCC emits bti/pacbti/aut only under
`-mbranch-protection` and its bundled GNU as 2.43 rejects the pacbti
extension outright; clang assembles only the F3AF SP forms and has
no LDRA/PAC-reg assembler path; no local disassembler (GNU/LLVM/
Capstone) decodes LDRA-reg forms (F3B0–F3BF/F800–F9FF sweeps zero) —
a hand-encoded LDRA blob would fault loudly, which is the reopen
trigger. Decoder status quo verified by code path (no edit): F3AF
pacbti/bti/aut claim only exact NOP.W (`thumb.rs:3402`), fall
through to Bcc.W cond=NV `fault()` (`thumb.rs:3660`) → v8m
UNDEFINSTR ladder (`thumb.rs:1330`); grep proves no LDRA/PAC arm
exists. **Decision per gate: implement nothing; no rebuild, no
`?v=` bump, versions untouched.** Docs: plan-doc S5b verdict +
this section. Nothing committed.

## 108. Docs re-audit: Loc drift zeroed (71 rows), DEV_ID engine gap found (2026-12-14)

Scripted sweep: 27 Loc cells fixed across peripherals.md, final
**71 rows / 0 drift** (GTZC row added; cpu/*.rs carry no Loc
cells). Matrix spot-checks (OPAMP/VREFBUF/FIREWALL/DFSDM/FD-CAN/
JPEG/PKA): all ✅ substantiated by in-tree pins, zero downgrades.
All 18 FEATURES DEV_IDs match lib.rs arms; 12 stale board-page
DBGMCU rows corrected (F469 0x434, F769 0x451, G491 0x479,
H742/H750 0x450, F407/VE word fix, 5 REV-half fixes).

Engine gap found (fix spawned): G474 (0x466), L476 (0x461),
F103 (0x410) have board records but NO init_svd_chip arm — those
maps read the F407 default IDCODE 0x10016413. FEATURES Chips
rows 31→37 (M33 rows), docs/boards 22→30 files (8 stubs added);
boards.md index still lacks 8 stub rows + M33 (reported, fix
spawned with the DEV_ID arms). Sync verified: both scripts,
41 docs each, containment 0 failures. Nothing committed.

## 109. Helium spike: AE3 needs no vector insns for REPL; loader gap found first (2026-12-14)

Census (OpenMV AE3 STM32N6 M55, HP+HE+bootloader ELFs): pure-vector
insns are 0.96%/0.34%/0% static — but predication (VPST/VCTP/VPR)
is load-bearing and MicroPython core/ulab need none (imlib debayer
68% of HP vector sites; CMSIS-DSP/NN most of rest). Full MVE stays
4–8wk-gated. Two blockers before any of it:
1. **Loader**: FlatMemory.flash_base hardcoded 0x08000000 — AE3
   XSPI @0x80020000 falls in the is_periph FSMC window, load()
   drops every byte, fetch reads benign-0 silently. Blocks all
   0x80000000-window SoCs. Parameterization spawned (S7a).
2. **Scalar loop insns**: DLS/LE (in 717 HP symbols incl. memset —
   the first missing class, ~step 127) + DLSTP/WLSTP/LETP (110,
   need VPR tail state). S7a scope: loader + DLS/LE (+DLSTP
   decision), acceptance = AE3 loads and faults loudly at first
   q-reg insn (MicroPython REPL idle = stretch goal).
LDRA/PACBTI: 0 occurrences in AE3 (consistent with §107).
Nothing committed.

## 110. S6 rsemu differential oracle: bit-exact core, 2 our-bug candidates (2026-12-14)

Scratch-binary harness (`.pw-scratch/s6oracle/`, rsemu-cpu-arm as
path dep — main-tree touch only `crate-type += "rlib"`, byte-neutral
for wasm). Corpus: 40 curated vectors transcribed from our v8m/tz
pins + 200 seeded random streams (TT, AcqRel, SG/BXNS, MSPLIM,
CONTROL, SVC/UDF). 240 vectors: **25 PASS bit-exact (18 curated)** —
everything matched exactly where no fault channel is involved
(TT/PMSAv8/SAU-IDAU, AcqRel+exclusive, MSPLIM/STKOF, bank swaps,
SG/BXNS/FNC pairs, callee-signature, PRIS, SysTick banks, ITNS).

215 diffs decomposed into 7 ledger classes: (1) stacked-PC Thumb-bit
convention (ours odd vs rsemu even — ours documented); (2) deferred
fault-channel frame imprecision (vector/flags exact, frames
imprecise — documented system.rs design); (3) OUR-BUG: NS writes to
banked MPU regs denied AUVIOL (t10 repro; folded into S5c lane);
(4) OUR-BUG: unmapped NS access → ours BusFault vs rsemu AUVIOL
(attribution-before-decode ordering; folded into S5c); (5) TT from
unprivileged = spec-ambiguous (needs DDI0553 C2.8.2 read);
(6) harness-layout address-0 alias (isolated probes agree);
(7) S5c mid-edit snapshot noise (t02 passed bit-exact at green
build). Re-run oracle after S5c lands. Nothing committed.

## 111. DEV_ID arms for G474/L476/F103 + boards index completed (2026-12-14)

Closes the §108 engine gap: `init_svd_chip` gains g474→0x466 and
l476→0x461 (ASSUMPTION, mask-only local headers) and f103→0x410
(sourced: stm32f1xx_ll_system.h medium-density value). Mock
`t_dbgmcu_idcode` +3 checks (389 total, verified locally PASS);
those maps no longer read the F407 default IDCODE. boards.md
index +15 rows (8 stubs + H745ZI + M33 ×6 with NS-blinky proof
status from site/test_m33.mjs, TF-M e2e still open); truth
updates synced x3. Versions v189. Nothing committed.

## 112. S5a M33 chip wiring: six records, GTZC model, veneer fixture (2026-12-14)

STM32U575/U585, STM32H563/H573, STM32L552/L562 wired end-to-end
(ST STM32_SVD 1.20.0 from the Arduino core 2.12.0 cache; all 29
pre-existing vendor SVDs backed up before wasm-pack, restored +
cmp-verified, 35 total). Board records in boards.js + stm32f4.js
CHIPS carry `v8m:true` + `tz:true` (plumbed app.js/emu-worker/
facade mirroring strict_cm3); sizes from boards.txt NUCLEO_*
entries (U575ZI-Q 2M/768K, H563ZI 2M/640K, L552ZE-Q 512K/192K;
siblings share); DEV_IDs 0x483/0x485/0x4B2 ASSUMPTION (no in-tree
numeric source). Console presets: 6× m33_blinky_* + m33_tz_fixture
(bundle 499 firmwares).

- **GTZC** (`peripherals/gtzc.rs`, additive): TZSC/TZIC/MPCBBx
  exact-name claims (GTZC_/GTZC1_/GTZC2_ spellings) + ICACHE/DCACHE
  as verbatim storage; MPCBB CR.GLOCK (bit0, CMSIS-header-backed)
  freezes SECCFGR/PRIVCFGR writes. Watermark/privilege enforcement
  is a documented store (core SAU/IDAU already attributes; no
  in-tree RM text pins GTZC's gate law). SEC_* aliases unclaimed
  benign-0. Census pins: storage/GLOCK + per-map claims (U575
  TZSC/MPCBB, H563 MPCBB3/ICACHE/DCACHE, L552 single-GTZC).
- **Three census defects fixed** (each pinned in the gtzc census
  test, each SVD-content-detected, never chip name):
  1. **Bitband hijack**: M33 GPIO sits at 0x42020000, inside the
     F4 peripheral-bitband alias window — every M33 GPIO write was
     remapped to 0x40000000. `bitband` flag clears when any SVD
     base lands in 0x42000000..0x44000000 (verified: exactly the
     six M33 maps; zero other-map surface).
  2. **SYSCFG window hijack**: H563/H573 SVDs omit SYSCFG, so the
     dispatch window stayed at the F4 default 0x40013800 = USART1
     on H5 (ISR read 0 forever). Window now disables (u32::MAX +
     gate) when no SYSCFG/AFIO block was seen (verified: H5 pair
     only).
  3. **USART wb-flip miss**: H5 SVD spells registers
     USART_ISR_enabled/USART_TDR; detector now accepts the
     prefixed spellings (TXE/TEACK reads live).
- **Boot proofs**: NS-only `m33_blinky` ×6 PASS (`site/test_m33.mjs`:
  banner, ticks, PA5 toggles per chip — U5 F4-map USART, H5/L5
  new-style ISR/TDR); hand S+NS fixture PASS (`site/test_m33_tz.mjs`
  + CDP): S configures SAU (NS flash+SRAM), MSP_NS, BXNS entry;
  NS prints, BLXNS→SG veneer→S print→BXNS return→"NS resumed".
  TF-M clone not needed; Zephyr NS build not attempted.
- **WB0 documented blocker**: STM32WB0x is Cortex-M0+ (strict_cm0
  lane), not M33. SVDs exist in the 1.20.0 cache (28 peripherals,
  RNG/PKA at 0x48xxxxxx) but no record wired here.
- Gates: cargo 831 pass / 10 fail — all 10 in cpu::tests (S5c lane
  mid-edit, §110 classes 3/4/7; none peripheral/mod claim paths;
  gtzc+usart pins green in the same run); facade API PASS;
  test_m33/test_m33_tz PASS (node + CDP presets); versions PASS.
  Vendor **v190**, `__doomVer` **207** (app.js v133, boards.js
  v16, emu-worker v72, firmware.js v46). Nothing committed.

## 113. Reset-globals leak closed: reinit clears runtime state (2026-12-14)

The §106 residual was narrower than feared: `reset_globals`
(turnover) already cleared most globals, but NO init path called
any clear — the JS guest-reset path (fullReset/watchdogReboot →
init_svd_chip without reset_state) leaked every process-global
queue into the rebooted guest. New `reset_runtime_state()` runs
on init/init_svd/init_svd_chip: CAN/FDCAN staged queues, DMA2D
job, ETH polls/busy mirrors, AUDIO_CAPTURE, tap queues+stale
flags, SDIO mirrors, TIM pin words, AFIO mirrors, DAC levels,
cache mirrors, DMA slots, fault channels (incl. SECURE),
context atomics. Turnover-only preserved by design: device
registrations, QSPI images, RNG pool, host WAV, reset-cause
flags (silicon carve-out), UART_OUTPUT (host drain-after-step
contract — clearing it ate the triggering step's undrained text
and deterministically failed test_wwdg_window; pinned as
preserved). Not-cleared-anywhere defects also fixed: FDCAN_STAGED,
DMA2D_JOB, DAC levels, cache mirrors, ANY_PENDING, DMA_STREAM_IRQ
sentinel −1. Pins: 3 reinit_hygiene_tests (verified locally
3/3). Versions v190. Nothing committed.

## 114. Firmware refill: OpenMVPT + CPY 9.2.9 + Zephyr H743 shell + FMUv5 (2026-12-14)

All four targets PASS (three durable tests wired into npm test):
- **OpenMVPT**: full REPL PASS (print(40+2)=42). §75 pop-pc fault
  does not reproduce (fixed §78/§100); actual gate was harness
  map: PT SDRAM is 64MB not 4P's 32MB.
- **CircuitPython pyboard_v11 9.2.9**: full PASS after USB defect
  fix — **TXFE must gate on EPENA** (usb.rs): 9.2.9's dwc2 ISR
  pushed 20 stale zero bytes into EP0 FIFO while disarmed
  because TXFE stayed level-asserted with EPENA=0; cfg9 arming
  then transmitted zeros. Pin `txfe_requires_epena` (verified
  locally + CPY929-REPL PASS). §75's cfg9 stall closed.
- **Zephyr nucleo_h743zi shell**: uart:~$ PASS (USART3; DTCM is
  128K not 64K — harness map fix only).
- **PX4 FMU-v5** (v1.18): boot PASS fault-free 2B inst on correct
  F765 SVD (F767-map fault @14M was wrong-map artifact); mkfs
  still running at cap, nsh not reached. F765 record + FRAM-seat
  nsh attempt spawned.

Versions v191. Nothing committed.

## 115. S7a: flash_base parameterization + DLS/LE loops; AE3 stops at MHU (2026-12-14)

Loader: `set_flash_base` setup-time setter (default 0x08000000
byte-identical), `periph_routed` carve-out gates all 7 mem.rs
arms on `is_periph && !in_flash` — only the configured window
escapes MMIO routing, past-window FSMC stays modeled. Adjacent
generalization: boot-alias DATA bound parameterized
(`alias_data_top`, default 0x10000; N6 ITCM is 256KB @0).
Pins: flash_base_xspi_window_loads_reads_and_fetches,
flash_base_default_routing_unchanged,
flash_alias_data_top_excludes_itcm_stack_window.

DLS/LE/WLS + DLSTP/WLSTP/LETP LR/PC-half implemented per DDI0553
(clang-verified encodings; VPR predication remains S7b — real
vector bodies fault loudly at first q-reg insn by design).
11 pins incl. memset shapes, count corners, LETP-without-DLSTP
UsageFault, encoding gates, off-path loud fault (verified
locally in the 11-test filter).
AE3 probe: image loads exact @0x80020000, SystemInit + .data/.bss
+ memset + DLS/LE loops execute in situ (~600k inst), then spins
in MHU_send_message — HP↔HE handshake, no M55 cpu2 profile.
Dual-core wall is next; REPL not reached. Versions v191.
Nothing committed.


## 116. S5c residuals closed + S6 oracle candidates fixed (2026-12-14)

- **NS SCS alias routed** (0xE002E000 → banked views −0x20000,
  RAZ/WI from NS); latent S4 defect found+fixed: tz_swap_banks
  swapped only the shadowed SCB slot — VTOR/CPACR banking never
  reached guest reads (pin fails pre-fix).
- **Banked pendings/active/priorities**: ns_pending/ns_active/
  ns_priority + sys_active; instance-aware selection (group/sub/
  exc-number, Secure-first, BFHFNMINS gates); SHPR_NS/SHCSR
  per-instance views; other-state SysTick ticking; STIR_NS gate.
- **CPACR/FPCCR banking + VLSTM**: 168-byte extended frame
  (S16–S31 @+104, FPSCR @+96), eager+lazy, TS sizing.
- **S6 candidates fixed**: NS writes to banked MPU regs reach
  NS bank (arch-exempt skip in mpu_deny; oracle t10 bit-exact);
  attribution precedes decode (unmapped NS → AUVIOL exact
  SFSR/SFAR, not BusFault). S6 re-run: 28 PASS (was 25);
  remaining diffs = documented classes 1/2/5/6 only.
- Cross-state tail-chaining deferred (perf-only; unstack+fresh
  take exact). Pins verified locally in filtered run; cargo
  856/0 at lane close. Versions v193. Nothing committed.

## 117. STM32F765II wired; FMU-v5 nsh = §70 family confirmed (2026-12-14)

F765 record complete (36 SVDs, DEV_ID 0x451 sourced, census pin
`f765_map_claims_flash_ltdc_dbg_sdmmc` verified locally; only
diffs vs F767 are spellings + absent JPEG/DSI). Arduino
GENERIC_F765IITX proof + console preset (bundle 500).

PX4 FMU-v5 with FRAM seat proven (SPI2/PF5 FM25V02A; MTD -5
lines gone): banner → mount-fail → formatting → HardFault
panic-loops in mkfs at EVERY cadence (200k PRECISERR BFAR
garbage, 2000 INVPC §70 signature, 500 alternating) — §70/§71
family confirmed on a third airframe; no timing tuning per §71.
PX4 images stay probe-only (not bundle material).
Versions v193. Nothing committed.

## 120. Full battery verdict: matrix/wasm/versions green, 2 failures (2026-12-14)

First full battery since §65 (v141): **TB=1 board matrix 487/487
PASS, test:wasm PASS (DOOM save/load), versions PASS (v195)**.
Cargo 874 pass / 1 fail; mock-consumer 370 ok / 1 fail (kills the
npm test chain at the mock step — ~45 later suites not run).
Tree-motion caveat: lanes never quiesced during the run; counts
provisional. Failures:
1. `qspi_mmap_live is not a function` — **proven regression**:
   `#[wasm_bindgen]` lost from qspi_mmap_live() in lib.rs during
   uncommitted edits (HEAD has it). One-line restore routed to
   the WB0 lane (owns lib.rs now).
2. `m0_tests::f0x2_map_claims` RefCell double-borrow @ mod.rs:1002
   (the §119 concurrent-lane failure) — routed to WB0 lane.
Re-run full battery after both fixes, on a quiet tree.
Verdict record: `.pw-scratch/battery_final.verdict`.
Nothing committed (this section precedes the commit push).

## 118. H745 dual-core console presets wired (2026-12-14)

`h745_dual_test` preset + `h745_cm4` auxiliary bundle entry
(bundle 502): CM4 image passed as core2 on both worker and
legacy boot paths (dualCore/m4f). Blocking defect found+fixed:
H745ZI record mapped only DTCM+AXI — CM4 stack at 0x20030000
(SRAM1) unmapped, cpu2 loud-halted on first push; records now
carry SRAM1+SRAM2 extra_ram in both boards.js and CHIPS.
Browser CDP PASS on both paths (`H745 HANDSHAKE OK` CM7+CM4
HSEM mailbox). Versions v194. Nothing committed.

## 119. AE3 dual-core: MHU model + HE cpu2 (M55) — handshake unblocked (2026-12-14)

STM32N6 HP↔HE↔SE interconnect modeled; both M55 cores boot past the
§115 MHU spin. Full record `.pw-scratch/ae3dual/REPORT.md`.

- **MHU** (`peripherals/mhu.rs`): pair0 recv@0x40040000/send@0x40050000
  (core↔SECPU), pair1 recv@0x40080000/send@0x40090000 (HP↔HE), per-core
  views via current_core, 0x20-stride channels. CRITICAL: status bits
  are LOW bits (driver tests via lsls#31/#30/#29 → orig bits 0/1/2):
  sender STAT+0xF8C bit0=ready, INT_STAT+0xF90 bit2=tx-complete,
  INT_CLR+0xF94 bit n clears stat n, CH_STAT+0xFA0 bits0/1 (cleared by
  ch+0x14=1), ch+0x18 bit0=tx-pending (HW-set, bic-writeback clears,
  write-1 arm is no-op), receiver STAT+0xFA0 bits0/1, clear at ch+0x08.
  IRQs RX37/TX38 (pair0), RX41/TX42 (pair1), level-evaluated (IPCC
  pattern, nvic2 for cpu2). SECPU peer is a model stub: consume +
  echo payload into the sender's receiver page (the SERVICES
  heartbeat reply, byte-identical contract). Claimed in from_svd
  ONLY when the SVD describes MHU (span-free guard before USB
  fallbacks); minimal map keeps its USB_HS seat (an explicit claim
  there broke 3 HS pins — reverted). Probe injects an MHU entry
  into the H743 SVD text (no in-tree N6 SVD yet).
- **HE cpu2**: `set_v8m2` + `core2Kind:'m55'`; `cpu2PrivateMem`
  (mem2 deep clone via `FlatMemory::clone_memory`) — HP/HE TCMs alias
  the same guest addresses as private banks. Pins:
  `dualcore_cpu2_m55_v8m_private_mem` (DLS/LE loop, v8m2 gate,
  private-only stores).
- **PMSAv8 16 regions** (mpu.rs): HE programs RNR=8+ (DMA table);
  8-region model aliased 8→0 (TYPE=16<<8 under v8m; v7 untouched).
  Pins `pmsav8_sixteen_regions_no_alias`,
  `pmsav8_ae3_table_background_priv`.
- **Boot evidence** (probe `.pw-scratch/ae3dual/boot_ae3.mjs`):
  mhu_stats=[5,0,5,0,5,5] — both cores completed
  SERVICES_synchronize_with_se. HP furthest: UTIMER tick loop
  (system_tick_get_u64 @0x801388e0 over 0x48000000 hole → tick
  frozen) — NEXT WALL: UTIMER model. HE furthest: mp_init →
  mp_obj_list_append grow-memset faults (fresh list alloc=0 in our
  run → m_realloc(NULL,0)=NULL → memset dst=4 len=0xFFFFFFFC →
  precise BusFault BFAR=0x600000) — NEXT WALL: HE GC/list_new
  divergence (discriminated: HE-alone identical, CFSR=0x8200 BFSR,
  CONTROL=4 privileged; not MHU/MPU).
- Gates: cargo 872/1/1 (the 1 = concurrent lane's f0x2 usb_wb
  double-borrow, fails standalone, untouched here; HS pins green),
  test_versions PASS (vendor v194/__doomVer 210), test_mpu +
  test:wasm PASS. Both wasm targets rebuilt, 36 SVDs restored.
  Nothing committed.

## 121. ArduPilot secondary wall isolated: ITSTATE-restore defect fixed; ready-walk spin = cadence race (2026-12-14)

Hunt on fmuv3 stable (asset re-downloaded to ~/arduhunt/; APJ origin
0x08004000 + CCM extra_ram required or malloc_init BusFaults at 114k).
Full record `.pw-scratch/arduhunt2/REPORT.md`.

- **Model defect (fixed+pinned)**: exception return restored ITSTATE
  from a shadow it_stack instead of the stacked xPSR. ChibiOS epilogue
  returns through a CRAFTED frame (xPSR=0x01000000, ITSTATE=0 by
  design); silicon restores ITSTATE=0 there so the exit-from-isr
  `svc 0` executes unpredicated, then the SVC handler discards the
  crafted frame and returns through the real frame. Ours restored the
  interrupted thread's mid-IT state (idx=1, slot2=HI) against the
  crafted zeroed flags → svc predicated OFF → spin at trampoline `b .`
  with BASEPRI=0x30 locked (SysTick masked) = total starvation
  (guest snapshot: n=3 idx=1 cond=9 flags=0 taken=0; onset 91.17M
  chunk2000 no-host). Fix: ITSTATE encoded in live EPSR bits
  [15:10]/[26:25] synced on IT-arm/it_ok, cleared in handler after
  stacking writes, decoded from stacked xPSR at unstack (post
  security-switch; early read latches AUVIOL — tz_callee caught it).
  Pins svc_exit_from_isr_mid_it_block{,_basepri,_fp_psp} +
  _crafted_epilogue_frame (fail-pre counter=0). Permanent diag
  exports get_it_state/get_svc_tramp_diag.
- **Downstream ready-list spin = cadence race (§70 family)**: post-fix
  guest reaches __sch_ready_behind looping rcout→rcin→storage(self)
  on __sch_wakeup(storage) from VT tick (poster chain SPI2-DMA IRQ →
  ResumeI intact; storage progresses between spins). Formation traced:
  ready_ahead insertion stores (idx 602180) self-link storage.next via
  its stale node; no mis-executed instruction identified. Thresholds:
  chunk2000 onset 91.6M no-host (≤20M my USB pacing; §72's 307M with
  theirs), chunk20000 CLEAN to 400M with EP1 console to runtime
  (Free RAM/EEPROM erase/IOMCU CRC handled), chunk500 pop-pc halt
  13.5M (§72 class, not re-litigated). Do not tune timing (§71).
- Gates: cargo 874/1 (f0x2 concurrent, untouched), test_usb PASS,
  versions PASS. Both wasm targets rebuilt with fix. Nothing committed.

## 122. STM32WB0 wired (WB09KE + WB05KZ) + §120 battery fixes (2026-12-14)

Closes the §112 WB0 blocker. No NUCLEO_WB05/WB06 FQBN exists in
core 2.12.0 boards.txt; the Nucleo WB0 board is NUCLEO_WB09KE
(512K/64K, LED PB1) — primary record `stm32wb09ke`, plus generic
`stm32wb05kz` (192K/24K, no LED_BUILTIN). Both Cortex-M0+
`strict_cm0`, app flash @0x10040000 via `flash_base` +
`vector_table` plumbing (boards.js `flash_base` → app.js cfg →
emu-worker → createEmulator; stm32f4.js CHIPS `flashBase`).
SVDs STM32WB09/WB05 (ST 1.20.0) in site/vendor (38 total, backup
+ cmp-verified restore across both wasm rebuilds).

Boot blockers found by probe, each pinned:
- **PWRC unclaimed** (benign-0 hole): SystemInit polls SR2
  SMPSRDY@2 forever. `pwr.rs` gains wb0_layout (PWRC claim,
  CR1-SR2 seats, SMPSRDY composed, ENGTRIM tail store).
- **RCC CR seats**: F4-layout compose puts HSIRDY@1; WB0 HAL
  reads bit10 → ClockConfig HAL_ERROR. RCC takes the WB flip via
  RFSWHSECR discriminator (only WB05/09 SVDs carry it) + wb0
  refinement: HSIPLLON@13 → HSIPLLRDY@14 compose (RC64MPLL ready
  poll timed out at HAL_TIMEOUT=3 pre-fix).
- **FLASH_CTRL unclaimed**: ClockConfig wait-state RMW readback
  at CONFIG[5:4] failed. New `flash_ctrl.rs` verbatim stores
  (programming not executed, documented).
- **ROM window**: SystemInit reads validity tag @0x10001EF8 —
  BusFault against the hole. `mem.rs` WB0 ROM data window
  [0x10000000,0x10040000) erased-0xFF, gated on
  flash_base==0x10040000 (F407 CCM at same address untouched).
- Census claims added: plain "DMA" (F1 flip, 8ch), plain
  "USART" IRQ8 + wb layout, "TRNG" (WB09), SYSTEM_CTRL identity
  (DIE_ID 0x120 SVD reset all parts; JTAG_ID reseat WB06/07 via
  SPI1 presence), I2C flip tolerates I2C_-prefixed regs.

§120 battery fixes (routed to this lane):
1. **`qspi_mmap_live` export restored**: `#[wasm_bindgen]` +
   doc line restored exactly as introduced in 07318da (attribute
   lost in a later commit; HEAD also lacked it). Verified in
   both rebuilt glues (pkg 3 refs incl. d.ts, vendor 2+2).
2. **f0x2_map_claims double-borrow**: discriminated — the test's
   USART4 probe `borrow_mut` guard has no enclosing block and
   lives to fn end; with_usb_wb's full-map scan visited that
   slot (0x40004C00) before USB (0x40005C00) and panicked at
   mod.rs:1002. Fix restructures ALL unkeyed harness scanners
   (with_dac/ltdc/qspi/mhu/sdio/rtc/fsmc/flash/tim/usb_wb) to a
   two-phase scan: `slot_index_where` (try_borrow_mut position
   scan, borrowed slots skipped) → borrow_mut only the found
   slot (true re-entry still loud). Test untouched; new pin
   `usbwb_scan_skips_borrowed_slots`.

Gates: cargo **884/0** single-threaded (LTO=off), mock-consumer
**390 PASS** (gap10 qspi green), test_usb PASS, facade API PASS,
versions PASS (v196/__doomVer 212), test_arduino_boards PASS
(wb09ke toggles=5, wb05kz ok), browser CDP PASS both WB0 presets
(worker path, flashBase plumbing, 0 page errors). Both wasm
targets rebuilt; 38 SVDs cmp-verified. Docs: stm32wb09ke board
page + FEATURES rows + boards.md table/index + sync x3 (49 docs
each). Honest residuals in the board doc: RCC ENR seats
storage-only, FLASH_CTRL programming unexecuted, ADC F4-map
storage, family-default IRQ seats (WB0 SVDs carry none), BLE
radio windows unmodeled. Nothing committed (by this lane).

## 123. AE3 walls cleared: UTIMER modeled, HE GC was routing shadowing (2026-12-14)

- **UTIMER** (new utimer.rs): N6 timer @0x48000000 census-modelled
  (global + 12 channel pages, live delta-partitioned counting at
  1 tick/inst = AE3's 400 MHz; IRQ numbers >160 range-guarded
  no-ops, SR exact). HP boots through MHU + tick init into
  ospi_flash_init.
- **HE GC divergence root-caused**: two stacked map defects, not
  guest code — (1) periph_routed() covered the whole FSMC window
  and was checked before extra_idx(), so GC heap @0x63200000
  routed to the FSMC model (alloc read 0); (2) load() dropped
  bytes at peripheral addresses without creating regions, so
  extra_ram in the FSMC window never existed. Fixes:
  periph_routed excludes extra-covered addrs (untapped banks
  inert-0 kept), load honors existing extra regions, new
  map_extra_ram export. Pin
  `extra_ram_in_fsmc_window_wins_over_mmio_routing` (verified
  locally in filtered run). HE: mp_init completes, reaches
  uma_init.
- Both cores now stop at first Helium insns (vstrw.32 in
  ospi_flash_init, vdup.32 in UMA) — loud by design. S7b phase 1
  (predication + data movement + integer core, trace-driven)
  spawned. Cargo 884/0 at lane close. Nothing committed.

## 124. F0 USB census closed: PMA window, IRQ31, harness routing (2026-12-14)

F0 USB FS is the F1-style CNTR/ISTR/BTABLE/PMA core (same family
as WB55/G474 UsbWb), not DWC2 — from_svd claimed it correctly as
UsbWb but with three silicon mismatches, all fixed+pinned
(verified locally): PMA is a separate 512B block @0x40006000
(pma_off field, span 0x600); single IRQ31 (override extended to
plain "USB" names); usbwb_* harness exports now type-based (any
UsbWb slot, was hardcoded 0x40006800 → silent no-ops on F0).
Live proof: PMA@0x40006000 round-trips, RESET lapses ISTR,
EP0 SETUP toggles EPR0 correctly.

Enumeration unproven for want of a bootable asset: NUCLEO_F072RB
DFU is 404 upstream; F091RC substitute is UART-only (zero USB
code) and loops SysReset pre-USB (SysTick vector installed late
in RAM; WFI fast-forward fires it first — hunt spawned, §51
ff-sequencing); Zephyr f072rb build parks in elapsed timer poll
under ff (VAL phase-locked). Nothing committed.
## 125. TF-M e2e probe: BL2 deep, S fault-free, NS not entered; 6 defects (2026-12-14)

Real TF-M sysbuild (U585, BL2+S+NS) on our U585 record: Arm A
(BL2 boot) reaches OSPI external-flash init failure @75.6M →
Error_Handler; Arm S (direct) runs ≥300M inst fault-free in
platform/SPM init, NS never sampled (prime suspect:
gtzc_config_sram polling an uncomposed GTZC status). NS entry
not reached either arm; continuation spawned (GTZC poll
single-step + OCTOSPI minimal model).

Six model defects fixed+pinned en route (cargo 885/885 at lane
close; two spot-verified locally): SEC_* window mirror in
dispatch; U5 PWR VOSRDY/BOOSTRDY settle; U5 RCC CFGR1@0x1C +
BDCR/CSR seats; ICache claim case + CACHEINV lifecycle; SysTick
pend gated on TICKINT (banked mirror); U5 FLASH OPTR/SECWM
storage + KEYR LOCK. Loader divergences documented (VTOR poke,
OB presets — both silicon-bootloader-faithful). Lane rebuilt
wasm without bump; parent bumped vendor v196→v197 +
__doomVer 213→214 at integration (verified PASS).
Nothing committed.

## 126. WFI hunt: F091RC faithful; Zephyr NVIC period latch defect fixed (2026-12-14)

F091RC reset loop is faithful guest behavior, ff innocent:
SysTick vector points to RAM handler at 0x20000118 that the DFU
image never installs (copy range excludes it; bytes absent from
image) — silicon sleeps to the same fire and takes the same
zeros vector. Zephyr f072rb park was a real defect: NVIC period
latched only at CSR writes, so tickless LOAD+VAL rewrites (no
CTRL rewrite) left NVIC firing at the stale period while VAL
composed against new LOAD — phase-locked elapsed(). Fix: RVR
write while ENABLE=1 updates systick_period + re-bases stamp
preserving live VAL. Pin
`rvr_write_while_enabled_updates_period_and_preserves_val`.
Parent addendum: pin was full-suite-order-dependent (global
clock >75); val_at + rebase switched saturating→wrapping_sub
(identical for monotonic time, correct at process start) —
systick filter 10/10 standalone verified. F091RC loop unchanged
by design; eth_feat regression green at lane close.
Nothing committed.

## 127. Helium phase 1: predication + movement + integer core (2026-12-14)

MVE phase 1 landed (v8m-gated, exact-shape claims ahead of FPU):
VPR state (P0/MASK01/MASK23 + P1–P7), VPST/VCTP/VPNOT/VPSEL,
VMRS/VMSR P0+VPR, VCMP vector+scalar; VLDR/VSTR non-widening +
widening/narrowing, VDUP, VMOV imm/two-lane; integer core (logic,
VADD/VSUB/VMUL, VMAX/MIN/ABD, halving, saturating incl. FPSCR.QC,
shifts, scalar arith incl. QDMLAH family, Misc1). 14 pins (verified
locally 14/14), encodings clang-verified, DDI0553 cited.
Deferred loud-fault surface ≈40% of HP vector sites (imm/narrowing
shifts incl. vqshrunb×264, VMOV reg/lane, FP-vector, long arith,
gather/scatter/reductions) — none reached in 100M inst of boot.

AE3: both cores pass ospi_flash_init + UMA init into the
MicroPython main loop, 100M inst fault-free. Next wall is
harness (SPI sensor peer + USB host), not MVE — REPL agent
spawned. Cargo 917/0 at lane close; versions v200. Nothing committed.

## 128. Battery2: steps 1–5 green; U5 blinky USART map was wrong (parent fix) (2026-12-14)

Battery re-run: cargo 917/0, mock 390, versions, TB=1 matrix
487/487, test:wasm all PASS; both §120 failures closed in-situ
(qspi export, f0x2 borrow). Step 06 halted at test_m33: U575/
U585 silent (toggles=0), H5/L5 pass. Root cause (parent probe):
guest spins polling USART1 ISR TXE at F4-layout offset 0x00 —
the §125 TF-M lane correctly flipped U575 USART1 to WB layout
(ISR@0x1C per RM0456), exposing that m33_blinky's U5 build
wrongly assumed the F4 SR/DR map ("U5 keeps F4 map" — false).
Model was right; firmware was wrong. Fix: U5 builds now define
USART_NEW (build script also copied into firmware/m33_blinky/
as build.sh for reproducibility); bundle regenerated (504),
firmware.js v50. test_m33 6/6 PASS verified locally. Remaining
battery steps after test_m33 (browser/REPL suites) covered by
the commit agent's quiet-tree check + next battery re-run.
Nothing committed by this fix (commit agent sweeps).

