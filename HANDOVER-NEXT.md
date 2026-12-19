# HANDOVER — 2026-12-16 (for the next model/session; read AGENTS.md §§306–314 for detail)

## TL;DR
STM32 emulator (Rust→wasm) at **vendor v322** (`test_versions` PASS). Work is
**committed + pushed** (see below). Free-tier agent limits on the previous
model stopped lanes mid-flight; everything landed is in git, everything
half-done is itemized here with exact resume points.

## Repos / remotes
- This repo: local folder `stm32 F4` (rename to `stm32-emu` still TODO —
  runbook `.pw-scratch/rename_runbook.md`), remote
  `git@github.com:danish9661/STM32-emulator.git` (renamed on GitHub;
  HTTPS push does NOT work here — no credentials; SSH works).
- HEAD at handover: engine merge commit for §§306–314 (check `git log -1`),
  previous pushed commits: `6054562` (consolidated §§250–305), `c3d9b31` +
  `3b76726` (publish.yml GPR enable + wasm-opt mirror).
- FE tree `/home/danish1075/Documents/simulator/wt-stm32f4` clean, pushed
  `52c04433` on `test/stm32f4-components`. Backend clean `0f41806` on `md`.
- **FE mirror lags**: FE carries vendor ~v280 bytes; engine is v322 →
  FE resync owed (3 locations + 50 SVDs; recipe in AGENTS §249/§216).

## Hard rules (user-set, learned the hard way)
1. **Page-side wasm-browser (system Chrome 154) is the only verdict speed.**
   Node MIPS = labeled diagnostics only. Real pace gate, loadavg recorded.
2. **RAM discipline (15 GiB box, OOM crashes the app):** cargo ONLY under
   `flock .pw-scratch/build.lock`, `CARGO_BUILD_JOBS=1`, LTO=off; ONE heavy
   process at a time; ≥4 GiB MemAvailable gate (sleep-poll) before
   benchmarks/browser runs; kill children after. App crashes recur —
   lanes must be crash-resume-aware (results on disk, incremental fills).
3. **No git commit without explicit user order.** (The merge at this
   handover was explicitly ordered.)
4. Landed fixes need fail-pre pins + equivalence gates; ≥10% measured page
   gain to land perf changes; honest ceilings over weakened measurements.
5. Known solo-green flake (ignore in batteries): `adc_dr_completion_paces_on_staged_samples`.

## Matrix state (FEATURES.md ≡ AGENTS.md blocks, checker 55 rows/0 bad)
54 chip columns. Five speed rows at the end (format `MIPS (ratio×)`):
- `Speed @1× throttle (realtime achieved)` — 54/54 filled
- `Speed @2× throttle (realtime achieved)` — 54/54 filled
- `Speed uncapped (flat-out capability)` — 54/54 filled (§312)
- `Busy MIPS @1× (delivered, busy workload)` — **45/54** (pending last 9)
- `Busy MIPS uncapped (host peak)` — **45/54** (pending last 9)
Pending 9 chips (both Busy rows): F439ZI, F410RB, G030C8, G070RB, L052,
U031, C031, F103C8, L496. Resume: `.pw-scratch/pacematrix/run_busy.sh` +
`busy_probe.mjs`; results in `busy_results.jsonl`; surgery via
`aggregate.py`+`surgery.py` (idempotent from the 4 results jsonls;
latest-2-visits-wins is the busy lane's semantics — verify before trusting).

## Landed since 6054562 (all in this merge)
- §306 UART paint deferral (app.js): eth pace1 up to 0.98× page-side.
- §307 TB on v8m/TZ behind per-submit `tb_mem_clean()` gate (lib.rs +
  emulator.js): U585/H563 pace1+pace2 gate-exact 1.00×, N657 pace1 1.00×.
  Also fixed: page never forwarded board `tzen:false`.
- §308 TB `runInst` 2^31-wrap collapse fixed (emulator.js plain numbers;
  pin `site/test_tb_runinst.mjs`). N657 pace2 ceiling proven: exec-only
  ~1201 MIPS < 1600 target (0.67× in matrix, honest).
- §309 Speed throttle rows (54 chips, heavy guests, v317 bytes).
- §310 Page-boot for finalboards 10 (fwSelect options + 7 bundle entries;
  §310 cells merged). strict_cm0 TB exclusion identified as M0+ binder.
- §311 Interp `fused_selfbranch`: comprehensive/Arduino `b .` tails
  gate-exact 1.00×/1.00× (F413ZH, F767ZI measured + merged; busy lane
  refreshed F407VE/WB09/WB05/F765/G431/L432/F042/F072/F030/G071 to 1.00×).
- §312 Uncapped row 54/54 (mixed wasm eras disclosed per chip in §312;
  spin-tail cells pre-§311 refreshed by busy lane where listed).
- §313 TB self-branch-top admission (entry-top only) + **strict16**
  admission for strict_cm0 (wide/CBZ still Stop→interp faults; pins both).
  G070RB 1.00×/1.00× merged. Eth enclosing assist REVERTED (page-negative;
  reopen = memoized enclosing-top discovery, no wider reads).
- §314 `fused_audioloop`: node interp 29.7→89.8 MIPS; F401CE storm pace1
  0.72× (quiet gate-exact expected, not claimed).

## Remaining speed gaps (<1.00× cells; owners if resuming)
- Audio (F401CE/F411CE/F412CE/F446RE pace1 0.17–0.40× pre-§314 values in
  matrix): **re-measure on v322** (busy lane was steered; its session then
  hit the usage limit — check `busy_results.jsonl` for audio visits first).
  F446RE (180 MHz) pace1 ceiling ~90 MIPS node < 180: needs TB admission
  of the sample loop (tb_xlate shape; audioloop lane left fuzz to TB lane).
- Eth pace2 (0.45–0.96×): reopen = memoized enclosing-top TB discovery
  (§313), measured page-side only.
- H7 pace2 (0.78–0.95×), H563/H573 pace2 (0.62/0.66×), N657 pace2 (0.67×):
  exec-rate ceilings; eth62 census lane (below) owns fresh census.
- L052 (0.96×/0.53×), U031 (0.60×/0.31×), C031 (0.83×/0.42×): strict16
  refresh measured G030/G070 gate-exact; L052 guest-shape-bound (§313);
  U031/C031 pending busy-lane refresh visits.
- H745ZI dual-test 0.04×: two-core handshake shape cell — census only lagged.
- Pace-accounting artifacts: WB09KE/WB05KZ/F030R8/G071RB pace1 cells show
  >9× slope (spin-fusion bulk-charge outrunning pace accounting?) —
  ardtail lane (below) owns the audit; treat those 4 cells as suspect.

## Errored lanes (free-usage limit; audit scratch before resuming)
- **busyrows** (`.pw-scratch/pacematrix/busy_*`, `run_busy.sh`): completed
  through F427ZG (45/54 Busy). Resume = run remaining 9 chips + audio
  re-measure set (F401CE/F411CE/F412CE/F446RE throttle+uncapped+busy on
  v322). `run_busy.sh` process was NOT alive at handover check.
- **ardtail** (`.pw-scratch/ardtail/`): resumed once, errored before census.
  Scope: Arduino-tail shapes + pace-accounting honesty audit (above) +
  H745 census. Check for partial edits in thumb.rs/mod.rs/emulator.js
  vs git HEAD before building on them (diff at handover = only landed
  §§307–314 work listed above; verify with `git diff HEAD --stat`).
- **eth62** (`.pw-scratch/eth62/`): eth/H7/N6 exec census; tb_xlate.rs is
  NOT yours if resuming (tbstretch owned it; now free but coordinate).
  Interp-side fixes only (thumb.rs/mod.rs fusions), §311 delivery law.

## Verification state at handover
- `test_versions` PASS @v322; `verify.py` 55 rows/0 bad; blocks identical.
- Spot: `test_blinky_f407g` PASS, `test_tb_runinst` PASS (1101 MIPS/16B).
- Per-lane gates at their closes: full lib 1464–1470 pass (documented
  solo-green flakes only), board matrix spots green, S6 window = §248
  baseline (§305). **A full settled-tree battery (cargo + mock + npm +
  matrix TB0/TB1) is OWED** before quoting the merge as battery-green.

## Useful entry points
- AGENTS.md §306–§314 (this merge's record), §309 (method), §312 (eras).
- Scratch: `.pw-scratch/pacematrix/` (probes, results, surgery),
  `.pw-scratch/pageboot/`, `.pw-scratch/pace2cap/` (172 MB site copy —
  safe to delete), `.pw-scratch/tbstretch/`, `.pw-scratch/audioloop/`.
- Firmware master list: `docs/real-firmware-list.md`.

## Update 2026-12-19 (merge-all stop point, commit after §340)
Flipper ≥80 MIPS run-phase: NOT met after lanes §§317-340 (full record in
AGENTS.md). Boot phase ≥1.00× with TB (69-90 MIPS page). Run phase:
flipper.html ships tb:false (stable interp, ~5 MIPS, frames advancing,
buttons live) — any TB engagement in run phase deterministically kills
the GUI event path on page (0/10 wall-clock survival) via a guest
queue-race that flips with any execution-pattern change; every measured
engine-side phase contributor is now bounded/exact (delivery latch,
publish flush, TIM partition invariance, ART seams, budget exactness,
peer/RNG ablations). Generic fixes merged in this commit: TB-under-MPU
admission (§317/318), i64 LEB encoder bug (§322, kind-4 exits),
mid×leaf defect (§325), flat SysTick latch (§327), TIM bulk advance
(§328), narrowed publish flush (§333), budget entry checks (§337),
generalized seeded delivery + call-site latches (§332, inert-ish).
Next step scoped in §339/340: matched-cadence page-vs-node replay to
isolate the remaining page-only factor, then coverage toward ≥80.
Committed at user order to stop here; a fresh/more-capable agent should
start from AGENTS §§330-340 + .pw-scratch/tbexact9/ harness lineage.
