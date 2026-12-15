# Cortex-M33 (ARMv8-M + TrustZone) implementation plan

Status: **S0–S4 landed; S5a chip wiring landed; S5b census-closed
without code** (2026-12-14; docs audit same day). This plan records what was
built, what remains, and the order/agents to finish it. Source of
the port: `rsemu-cpu-arm` 0.4.5 (MIT, clean-room from ARM manuals,
Karpeles Lab) — decode shapes and tier semantics were transcribed
with attribution comments; our interpreter structure (direct
exec16/exec32 over `FlatMemory`, single `Memory` trait, global-atomics
context) is unchanged. Audit: `.pw-scratch/rsemu_audit/REPORT.md`.
m33mu (AGPL-3.0) was used black-box only (build + smoke), never as
a code source.

## Landed slices

| Slice | Content | Evidence |
|---|---|---|
| S0 | `v8m`/`tz` flags (m3_strict pattern), `msplim`/`psplim`, exclusive monitor, CCR RES1 compose; TB/fused decline under v8m | §96 |
| S1 | NS insns: SG, BXNS/BLXNS=UNDEFINED (pre-S4), TT/TTT (PMSAv7 bridge), LDA/STL/LDAEX/STLEX, MSPLIM/STKOF, v8 EXC_RETURN | §96, 16 pins |
| S2 | PMSAv8 behind flag (RBAR/RLAR, overlap=deny, TT onto true v8 regions); v7 path byte-identical flag-off | §100 |
| S3 | SecureOnly tier: SAU storage, STM32U5 IDAU combine, TT security half, EXC_RETURN S/ES tier. No enforcement (rsemu semantics; SecureFault is S4) | §100 |
| S4 | Full TrustZone: bank swaps (core regs, SCB VTOR, MPU set, SysTick), SAU/IDAU attribution in mem.rs + fetch (INVEP/INVTRAN), SecureFault exc 7 (SFSR/SFAR), SG veneer check, BXNS/BLXNS+FNC_RETURN, callee-saved frame + signature, TTA, ITNS + NS-view hiding, BFHFNMINS, PRIS | §105, 14 tz_* pins (family 40/40) |
| S5a | Chip wiring: 6 M33 board records (`v8m:true`+`tz:true`), ST SVDs, assumed DEV_ID arms (U575/U585 0x483, H563/H573 0x485, L552/L562 0x4B2), GTZC storage+GLOCK model (`gtzc.rs`, 2 pins), NS `m33_blinky` ×6 (`site/test_m33.mjs`), hand S+NS SG-veneer fixture (`site/test_m33_tz.mjs`) | §112 |

Gates held throughout: every behavior has a native pin that fails
pre-fix (compile-class absence for new fields, value-class for
behavior changes), cargo single-threaded green, both wasm targets
rebuilt per slice, `test_versions` custody at every bump.

## Remaining slices

### S5a — Chip wiring (H5/U5/L5/WB0) · wiring + proofs LANDED
- Landed: SVDs STM32U575/U585, STM32H563/H573, STM32L552/L562
  (ST SVD tool 1.20.0, Arduino core 2.12.0 cache); board records
  with `v8m:true` + `tz:true` (U575ZI/U585AI/H563ZI/H573/L552ZE/
  L562 per `site/boards.js` + `site/stm32f4.js` CHIPS); DEV_ID arms
  via `init_svd_chip` (ASSUMPTION values, see `lib.rs`); GTZC
  blocks claim as `gtzc.rs` storage + MPCBB GLOCK freeze
  (watermark/privilege enforcement deliberately not applied —
  attribution modeled at the core; SEC_* aliases unclaimed
  benign-0); ICACHE/DCACHE claim as storage.
- Boot proof (1) landed: NS-only `m33_blinky` ×6 via
  `site/test_m33.mjs` (banner/tick/PA5 toggles per chip).
- Boot proof (2) landed as hand fixture (TF-M clone not needed):
  `firmware/m33_tz_fixture/` + `site/test_m33_tz.mjs` — S boot
  configures SAU (NS flash+SRAM windows), BXNS-enters NS, NS calls
  through an SG veneer (BLXNS→SG→S print→BXNS return); all three
  markers in order, in Node and in-browser (CDP PASS).
- Census defects fixed en route (each pinned in `gtzc.rs` tests):
  bitband-alias suppression on maps with SVD bases in
  0x42000000..0x44000000 (M33 GPIO @0x42020000 was hijacked);
  SYSCFG dispatch-window suppression when the SVD has no
  SYSCFG/AFIO (H563/H573 only — window sat on USART1); USART
  wb-flip detector accepts H5's `USART_ISR_enabled`/`USART_TDR`
  spellings.
- Still open: (a) Zephyr `tfm`/`uart` NS sample (west build not
  attempted — fixture proof stands in); (b) STM32WB0 — documented
  blocker: WB0 is Cortex-M0+ (ARMv6-M, strict_cm0 lane), not M33;
  SVDs exist in the 1.20.0 cache (28 peripherals) but no record
  was wired in this slice.

### S5b — LDRAA/LDRAB + PACBTI · est. 1–2 agent-days, 1 agent (parallel with S5a)
- LDRAA/LDRAB: pointer-authenticated load (key/context from
  PACBTI keys; when PACBTI not implemented, UNDEFINED-or-NOP per
  rsemu absence — decide by TF-M usage: TF-M veneers use SG, not
  LDRA, in default builds; implement LDRA only if a booted
  firmware emits it — census first over TF-M/Zephyr ELFs).
- PACBTI: PAC/AUTG/AUTDB/PACDB — key registers + CMAC-based PAC
  computation only if a customer firmware needs it; otherwise
  loud-fault UNDEFINED (documented). Gate: census-driven, do not
  build speculatively.
- **CENSUS VERDICT (2026-12-14, `.pw-scratch/s5b/REPORT.md`): ZERO
  usage — S5b closed without code.** 727 ELFs double-objdumped
  (GNU + LLVM mnemonics + raw F3AF-hint encoding scan): 667 repo
  firmware, 10 Zephyr builds, 43 arduino15 bootloaders, 6 TF-M
  sysbuild images (S `tfm_s.elf` + NS `zephyr.elf` + BL2 for
  b_u585i_iot02a/stm32u585xx/ns, built by west sysbuild) and 1
  Arduino-CubeU5 sketch ELF (Nucleo U575ZI-Q) — all zero; F3AF
  space contains only NOP.W. Corroborated in TF-M source (default
  BRANCH_PROTECTION_DISABLED; PACBTI FATAL_ERROR under LLVM; zero
  ldra in tree) and toolchain capability (GNU as 2.43 rejects the
  pacbti extension outright; clang assembles only F3AF SP forms,
  no LDRA/PAC-reg assembler path). Status quo verified:
  F3AF pacbti/bti/aut fall to `fault()` → v8m UNDEFINSTR ladder
  (thumb.rs:3402/3660/1330), never silent. Reopen only on a
  concrete image with non-NOP F3AF or LDRA encodings.

### S5c — Residual closure (from §105 list) · est. 3–5 agent-days, serial (hot files)
Priority order:
1. NS SCS alias `0xE002E000` routing (benign-0 holes today;
   rsemu swaps) — guest-visible, small.
2. Banked exception pendings split S/NS + banked priorities
   (`ns_priority`) — correctness for dual-domain firmware with
   high-priority IRQs in both states.
3. CPACR/FPCCR banking + FP lazy-push TS/VLSTM under TZ.
4. Cross-state tail-chaining — **LANDED (§130)**: rsemu
   `taken(tail_chain)` semantics: callee shield pushed mid-return
   only when absent, DCRS re-derived (clears on NS→Secure chains
   over a shielded frame, passes through on Secure→Secure), zeroing
   + bank switch in `enter_chained`; limit/MPU-denied shield pushes
   still decline to the exact unstack+fresh-take path. Pins:
   `tz_tail_chain_s_to_ns_pushes_shield_and_reuses_frame`,
   `tz_tail_chain_ns_to_s_rederives_dcrs_and_keeps_shield`,
   `tz_tail_chain_ns_frame_to_ns_handler_from_secure`,
   `tz_tail_chain_declines_on_fp_frame_size_mismatch`,
   `tz_tail_chain_declines_when_shield_would_cross_msplim`.
5. SecCache (perf only, direct checks exact — defer indefinitely
   unless NS throughput measurements demand it).
6. Sync mem-to-mem DMA attribution (SoC-gate class; document if
   declined).
Each with pins; mod.rs/mem.rs are hot — one agent at a time.

### S6 — Differential oracle harness · est. 1–2 agent-days, parallel anytime
- Native harness linking rsemu-cpu-arm as test-only oracle
  (dev-dependency, never shipped): random/TF-M-shaped v8-M+T
  instruction streams, compare regs/XPSR/memory/security outcome.
  This is the §22-fuzz pattern reborn; catches transcription
  drift in S2–S5c cheaply. Keep out of the wasm build (native
  cfg(test) only).

### S7 — Helium / MVE (ARMv8.1-M) · est. 4–8 weeks wall, gated spike first
- Spike (2–3 agent-days): census real M55 firmware (OpenMV AE3,
  RA8) for actual MVE instruction usage — scalar-only builds may
  need only the v8-M1 scalar subset (LDRA, low-overhead loops)
  which S5b-style work covers.
- Full MVE is a 128-bit vector unit (16 more registers, ~150
  instructions, VPR/P0 predication, tail-undication): spec sources
  are QEMU TCG decode + Capstone tables (oracle/spec only; Renode
  has Helium for trace comparison). No MIT Rust source exists.
  Recommend: only start on a concrete firmware demand.

## Parallelism & sequencing

- S5a ∥ S5b ∥ S6 can run concurrently (disjoint files: boards/SVDs,
  thumb.rs LDRA arms, harness crate).
- S5c is serial (mod.rs/mem.rs/mpu.rs hot with other lanes).
- S7 spike anytime; full Helium only after spike verdict.

## Risks

- rsemu tier semantics transcribed faithfully may still diverge
  from silicon in corners our pins don't cover (their docs lag
  their code — audit found the ledger stale). Mitigation: S6
  differential harness + TF-M end-to-end proof in S5a.
- TB/fused decline under v8m costs NS firmware the translated
  speed path (interpreter-only); acceptable until S5c measures.
- GTZC landed as storage + GLOCK only (`gtzc.rs` header records
  the deliberate non-enforcement; revisit only with RM text in
  tree pinning the exact silicon law).

## Fidelity contract (unchanged)

Anything reachable by compiler-emitted code must execute exactly
or halt loudly with pc+opcode (never silently wrong). Deliberate
stores are documented per-slice above with the reason.
