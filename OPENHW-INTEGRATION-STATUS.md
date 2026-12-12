# OpenHW Integration Status — STM32F4

Snapshot at STOP-ALL-WORK directive (2026-12-12, ~21:30 local). Written in the
engine worktree root; commit on `test/stm32f4-components` in the engine repo.
Nothing in this document is pushed — main session merges/integrates.

## HEAD commits per repo (local, branch `test/stm32f4-components`)

| Repo | Worktree | HEAD |
|---|---|---|
| Frontend | `simulator/wt-stm32f4` | `b0e838a8` test(f4): watchdog tightened — 2s sampling, RSS curve log, heap-capped launch |
| Emulator | `simulator/wt-stm32f4-emu` | `9627ea0` fix(mpu6050): do not gate I2C ACK on powered (wake write deadlock) |
| Engine | `simulator/wt-stm32f4-eng` | `d468620` docs(f4): FEATURES sha correction (real b6273489 full hash) |

All three trees checkpoint-clean at write time. No vite/chromium/cargo
processes left running by this lane; vite :5221 free.

## Integrated status

Already integrated by main session (per main-session statement):

- Frontend md: `d9c99591` (mid-cell renderer RSS watchdog)
- Emulator md: `9c88bc9`
- Engine master: `e357ab0` (SPI tap-index demux)

New commits since — **NOT yet merged** (main session to integrate per item):

Frontend `wt-stm32f4` (since `d9c99591`):

- `dc111ca5` test(f4): servo check to STM32duino stm32f4 duty law with evidence
- `9f250f81` fix(net): gateway default port 5099 → 5030 (dead default starved ETH cells) — **root cause of F429/F407VE in-app DHCP stalls; verified PASS on F407/F429/F407VE after**
- `bcebb325` test(f4): servo check on duty invariant (period varies by slice phase)
- `78260f0c` test(f4): watchdog v2 — /proc browser-tree RSS scan (CDP pid lookup dead)
- `520df67a` test(f4): USB host state-machine instrumentation (USBDBG console lines)
- `72c91949` chore(f4): mirror Phase-B engine build (wasm b6273489)
- `20a11300` fix(i2c): bridge started-guard (kill sibling duplication) + multi-byte readChunk
- `3f2e12e2` fix(i2c): owner-address guard on shared bridge writes/stop + USB GINTSTS readback dbg
- `bf99fc00` test(f4): log compileDetail in variant bus cells (cache/FQBN bisect)
- `cf765de3` test(f4): bus sketch PC_6 (BLACKPILL compile fix) + servo range + USB/I2C53 trace
- `b0e838a8` test(f4): watchdog tightened — 2s sampling, RSS curve log, heap-capped launch

Emulator `wt-stm32f4-emu` (since md `9c88bc9`):

- `9627ea0` fix(mpu6050): do not gate I2C ACK on powered (wake write deadlock) — **fix itself is proven by code inspection + ADXL precedent; in-app verification pending integration** (vite resolves the main emulator checkout, not this worktree)

Engine `wt-stm32f4-eng` (since master `e357ab0`):

- `fad6581` perf(f4): VecDeque tap queues (kill remove(0) quadratic) + audio FIFO cap
- `5507f7d` chore(f4): Phase-B wasm build b6273489 + FEATURES mirror sha
- `d468620` docs(f4): FEATURES sha correction (real b6273489 full hash)

Mirrored engine build in frontend: wasm sha256
`b6273489eac84c6bd8c0381845f4463274ea4c6aab6842695f80eef40020a328`
(byte-identical in `src/engines/stm32f4-emu/vendor/`,
`public/vendor/board-engines/stm32f4-emu/site/vendor/`, `public/wasm/`;
cargo `system::` tests 4/4). Facade `stm32f4.js` sha256
`83c4e415086ecdfa9d7208a405c0d59e9d9204564e6ea079f42038574544926b`.

## Working & proven (evidence-backed)

Full matrix is in `FEATURES.md` (same repo). Headline sweep verdicts
(DISCO_F407VG primary host; spec `stm32f4-components.spec.js` unless noted):

- Build: merged tree `npm run build` PASS.
- GPIO out 1 (led/rgb/7seg/motor/relay/**ks2e**) PASS; GPIO out 2
  (buzzer/speaker/servo-duty-law/stepper/biaxial/npn) PASS.
- Analog ADC paths (analog1/analog2 incl. MQ2) PASS.
- DHT22 (timing-dht) PASS 24.00 °C / 50.01 % ×3 on F407/F401/F411/F407VE.
- I2C: OLED + BMP180 (BMP_ID:55 exact, BMP_UT:36760 exact in 2 of last 3
  runs — intermittent), LCD1602/DS1307/PCA9685 writes, INA219/PCA9865,
  MCP23017/PCF8574 writes ACK.
- SPI: Nokia 5110 framebuffer, SD raw commands, MCP3008 value, nlsf595
  (post tap-index demux), ILI9341/ST7735/ePaper serial DRAWN markers.
- SD: raw SPI + block device + SD-FS (`hello sd world`) PASS, regression-green.
- Ethernet via unified gateway: **DHCP SUCCESS on F407VG, F429ZI, F407VE**
  in-app (port-fix verified chain10; F407 control PASS same chain).
- CAN loopback PASS on F407VE/F429ZI; N/A-BY-SILICON on F401/F411.
- LTDC framebuffer tap PASS ×3 variants (F429/F407/F407VE).
- Servo: guest duty matches STM32duino stm32f4 Servo law on PB14/TIM1
  (7.3–7.7% measured vs ~7.6% predicted); period/pulse absolute values
  jitter with slice phase (see Blockers/remaining).
- Variants: template (Serial/ADC/PWM/echo) PASS ×4; bus-bisect stages
  (Wire-only, SD-only, SPI-only) PASS standalone on F411; V407 bus PASS.

Chain18 deltas (last completed chain before STOP): i2c1 BMP exact again,
ADXL still EE; i2c3 MPU_ACC −1s (emu fix pending integration); usb still
FAIL enumdne (see below); spi2 serial completes, state byte-count checks
fail; gpio-out2 killed mid-cell by main-session RAM pause (no verdict).

## Missing features NEXT (prioritized)

1. **I2C multi-device read ordering** — BMP_UT intermittent (−1 in ~1 of 3
   runs); ADXL345 reads return no bytes despite correct claim/generate
   trace (loss downstream of bridge readChunk: facade push / engine
   rx_pending completion / guest HAL timeout race). MPU6050 wake-gate fix
   committed (`9627ea0`), needs integration + i2c3 re-verify.
2. **USB enumeration in-app** — node rig (direct bindings AND facade)
   enumerates + echoes cleanly; in-app enumerated latch provably lands
   (GINTSTS readback 0x2001) yet guest times out on ENUMDNE. Remaining
   delta is runner-side (fine-slice cadence / drain ordering); repeated
   GINTSTS readback probe committed (`3f2e12e2`+), next run to catch a
   later clear. Pre-existing on base tree (not a sweep regression).
3. **SPI byte-count/readback checks** — ili9341/st7735/epaper model state
   counts low; MFRC522/NRF24/CC1101 register readbacks fail (JS tap is
   structurally one transfer late for single-step transactions; needs
   byte-aligned slicing for readback-sensitive types or engine-side
   device models like SD).
4. **F401/F411 bus-combo death** — root cause split: (a) sketch `PC6`
   undeclared on BLACKPILL variants → backend compile failure (fixed in
   spec to `PC_6`, `cf765de3`, needs re-verify); (b) F429 runtime Wire
   hang after VB_RDY (compile OK) — unlike rig regfile-only which passes;
   combo-tap interaction under investigation. F401/F411 combo retest
   after PC_6 fix is first check.
5. **DHT22 NaN on F429 only** — timer/fine-slicing interaction; repro
   stable (`stm32f4-variant.spec.js` timing F429). One targeted look
   queued (timer-block granularity on F429 SVD path).
6. **Servo absolute period** — duty law proven; period/pulse jitter
   (±20%) from slice quantization in engine timer application. Pace
   work (Phase B) owns this.
7. **Timing parts** — TM1637 partial digit decode, DS18B20 TEMP:0.00
   (presence now detected, scratchpad reads zero), HP4067 ADC lag on
   PA0-dependent channels, NeoPixel ring 1-of-2 pixels (matrix passes).
8. **Phase A cells** (silicon exists, not yet covered): Ethernet static
   IP + TCP/UDP echo + HTTP server (engine `lwip_demo`/`eth_http` exist
   engine-side); USB descriptor-path coverage beyond CDC (HID/MSC
   enumeration branches in runner host); LTDC touch/X-Y sampling on
   F429; DMA2D/Chrom-ART depth audit (engine stubs?); JPEG codec audit;
   SDIO multi-block/high-speed depth (SPI mode is the proven path today);
   ADC injected groups + analog watchdog; DAC output cells; CAN FD vs
   classic per variant (bxCAN is classic-only on F4 — document);
   RTC alarms/backup registers.
9. **Phase B** — pace measurements 1×/2× per variant (60 s quiet-host
   windows; tick-count method), constrained-heap verification against
   budget (engine idle ≤512 MB, full page+F4 ≤2 GB peak — see Blockers),
   framebuffer-copy and tap-retention profiling. Audio FIFO cap +
   VecDeque pops already landed (`fad6581`, built `b6273489`, mirrored).

## Deferred testing (standing user directive)

Component re-test is deferred until the engine is mature. Do not re-run
the full component sweep until main session lifts the deferral; targeted
cells for the items above are the exception (bisect → fix → rerun the
specific cell only).

## Exact resume steps

1. Integrate the NOT-yet-merged commits listed above (main session):
   FE post-`d9c99591` list, EMU `9627ea0`, ENG `fad6581`/`5507f7d`/`d468620`
   (incl. wasm `b6273489` mirror set). Confirm FE mirror hashes after merge.
2. RAM gate: `free -m` available ≥3 GB logged before any heavy start;
   vite :5221 only inside claimed runs, killed after; one Chromium page,
   `--workers=1`; watchdog armed (components spec default 1024 MB — see
   Blockers; do not raise via env without owner agreement).
3. Backend :5000 + gateway :5030 health checks (`/api/health`, gw 404).
4. Re-verify in order: variant bus F401/F411 (PC_6 compile fix), variant
   bus F429 (Wire hang), i2c3 (MPU gate fix, post-integration), i2c1
   (ADXL read path with bridge trace), usb (repeated GINTSTS readback),
   spi1/spi2/spi3-readback (byte-count/readback), timing-io (TM1637/
   DS18B20/HC-SR04), gpio-out2 (servo verdict), hp4067, neopixel.
5. Phase A cells (item 8/9 above), then Phase B pace/heap measurements.
6. Update `FEATURES.md` status flips per landing feature; commit per item
   on `test/stm32f4-components` in each repo. No push/merge by this lane.

Useful artifacts: `/tmp/opencode/f4-chain*.log` (may not survive reboot),
rigs in eng repo (`scripts/verify_ethernet.sh`, `site/test_eth_*.mjs`),
firmware in `firmware/usb_cdc_test`, `firmware/eth_dhcp`.

## Blockers

- **Watchdog baseline vs 1024 MB cap (measured):** fresh per-cell browser
  renderer RSS sits at **1,050–1,160 MB during compile** (JS heap only
  126–296 MB; remainder is WASM linear memory, worker heaps, headless-shell
  overhead). A hard 1024 MB abort therefore fires on baseline during
  compile (proven). Tightened guard (`b0e838a8`, 2 s sampling + curve log +
  `--max-old-space-size=512`) is committed; the first resumed cells will
  show whether the heap cap pulls baseline under 1024 MB. If not, the
  threshold needs an owner recalibration on the logged curves — do not
  silently raise it in chain scripts (that is what missed the 1,334 MB
  renderer: threshold had been raised to 1792 MB).
- **Variant/usb specs lack the watchdog** (fixture pages, shared browser):
  only `stm32f4-components.spec.js` is isolated+guarded. Variant spec
  helper-level isolation is the follow-up before long variant runs.
- **Emulator integration gap:** `wt-stm32f4-emu` fixes (I2C defaults
  `b427acf`, NeoPixel freq `101e63c`, MPU gate `9627ea0`) are not live in
  the app until main session integrates them (vite resolves the main
  emulator checkout). In-app verdicts for BH1750/SHT31/ADS1115/DS3231/MPU
  remain red until then; evidence strings are in the sweep logs.
- **Backend compile cache:** variant F429 bus compiled `cache:hit` while
  hanging at runtime; if PC_6 retest still hangs with a fresh compile,
  suspect stale cache artifact first (log has `busCompile` lines).
