/* tslint:disable */
/* eslint-disable */

/**
 * Flat module + block table (driver diagnostics: the driver stashes the
 * block list on the emulator object for coverage probes).
 */
export class TbFlatOut {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    blocks: Uint32Array;
    bytes: Uint8Array;
}

export class WasmCpu {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * CPU2-memory read (private copy when enabled, shared otherwise).
     */
    cpu2_read32(addr: number): number;
    /**
     * Create/reset CPU2 at (pc, sp) — the M0+ reset vector, read by the
     * driver from its image's vector table. Argument order is (pc, sp)
     * to mirror `cpu2_step` naming; the Thumb bit on pc is OR'd in.
     * CPU2 starts M0-strict (see `cpu2_m0_strict`) with exception
     * delivery mirroring CPU1's mode, selecting nvic2/SCB2/SysTick2
     * via its `core_id` (phase 2). Idempotent: a second call resets
     * the existing CPU2.
     */
    cpu2_set_pc_sp(pc: number, sp: number): void;
    /**
     * Run CPU2 for up to `budget` instructions against the shared
     * memory; returns executed instructions (0 when CPU2 was never
     * created). Sets `current_core()==1` around the slice so NVIC
     * MMIO dispatches to CPU2's view, then restores 0. The run
     * publishes to the shared INSTRUCTION_COUNT itself (Cpu::run), so
     * callers must NOT tick_n the returned count (same rule as step()).
     */
    cpu2_step(budget: number): number;
    /**
     * CPU2-memory write (see `cpu2_read32`).
     */
    cpu2_write32(addr: number, v: number): void;
    /**
     * Breakpoints or watchpoints armed (translated-block stand-down
     * predicate for the JS driver; halted is checked separately).
     */
    debug_armed(): boolean;
    debug_clear_breakpoint(slot: number): boolean;
    debug_clear_watchpoint(slot: number): boolean;
    /**
     * Halt the core at the next instruction boundary (the run loop
     * stops before executing the instruction at the live PC; guest
     * registers stay readable). Also drives the DBGMCU halt flag, so
     * freeze-bit clocks actually hold while halted.
     */
    debug_halt(): void;
    debug_halted(): boolean;
    /**
     * Resume execution, stepping over a breakpoint at the resume PC.
     */
    debug_run(): void;
    /**
     * Host breakpoint at `addr` (halfword-exact). Returns the slot id.
     */
    debug_set_breakpoint(addr: number): number;
    /**
     * Watchpoint over `[addr, addr+len)`; kind mask 1=read, 2=write,
     * 3=both (0 maps to both). Returns the slot id.
     */
    debug_set_watchpoint(kind: number, addr: number, len: number): number;
    /**
     * Execute exactly one instruction (fusions stand down), stepping
     * over a breakpoint at the current PC. Returns instructions run.
     */
    debug_step(): number;
    /**
     * Drain the trip log: flat `[code, addr, pc]` triples (codes in
     * debug_fabric.rs: 1 host-BP, 2 FPB-BP, 3 watch-R, 4 watch-W).
     */
    debug_take_trips(): Uint32Array;
    fault_len(): number;
    /**
     * Packed fault detail: op1 | op2<<16 | len<<... (see fault_op2/fault_len).
     */
    fault_op1(): number;
    fault_op2(): number;
    /**
     * Fault program counter, or 0xFFFF_FFFF when running clean.
     */
    fault_pc(): number;
    /**
     * Fill a flash range with 0xFF (erase applied by the JS flash driver
     * after `flash_take_erase`; clamped to mapped flash, then completed
     * with `flash_erase_applied`). Debugger/firmware images use `load_firmware`.
     */
    flash_fill_erase(start: number, len: number): void;
    /**
     * Program one word into mapped flash with NOR semantics (applied by
     * the JS flash driver after `flash_take_program`; clamped).
     */
    flash_program_word(addr: number, word: number): void;
    /**
     * ART-lite buffered/prefetched flash line ids (pc>>4;
     * 0xFFFF_FFFF = none). The TB driver seeds translated modules
     * with these and writes the post-run state back, so TB and
     * interpreter fetches share one ART state machine.
     */
    get_art_state(): Uint32Array;
    get_basepri(): number;
    get_control(): number;
    get_exc_depth(): number;
    /**
     * Diagnostic: recent take/chain/return event ring (see `Cpu::dbg_exc_log`).
     */
    get_exc_log(): Uint32Array;
    get_faultmask(): number;
    /**
     * Current DP profile state (driver/board wiring readback).
     */
    get_fp_dp(): boolean;
    /**
     * Current CPU2 DP profile state (driver/board wiring readback).
     * Mirrors `get_fp_dp` for CPU1; reports the pending flag before
     * CPU2 creation, the live instance value afterwards.
     */
    get_fp_dp2(): boolean;
    /**
     * FPSCR (cumulative flags, RMode, FZ/DN).
     */
    get_fpscr(): number;
    /**
     * Diagnostic: packed last-INVPC record (see `Cpu::invpc_diag`).
     */
    get_invpc_diag(): number;
    get_ipsr(): number;
    get_ipsr_val(): number;
    /**
     * Active IT-block length (0 = no predicated instructions pending).
     * The TB driver only submits it_n==0 stretches (predicated flag
     * semantics live in the interpreter).
     */
    get_it_n(): number;
    /**
     * Diagnostic: live IT-block state packed [n:(idx<<8)|(cond<<12)|(mask<<16)]
     * (arduhunt2 svc-in-IT wedge discrimination; permanent diag export).
     */
    get_it_state(): number;
    get_msp(): number;
    get_pc(): number;
    /**
     * CPU2's live program counter (Thumb bit set), or 0xFFFF_FFFF
     * when CPU2 was never created. Probes assert each core executes
     * inside its own flash bank (CM7 bank1 / CM4 bank2 on H745).
     */
    get_pc2(): number;
    get_primask(): number;
    get_psp(): number;
    get_regs(): Uint32Array;
    /**
     * CPU2's live register file (r0-r15; empty when never created) —
     * dual-core fault-frame evidence (mirrors `get_regs` for CPU1).
     */
    get_regs2(): Uint32Array;
    /**
     * Bulk snapshot for the miss path (mirrors set_regs_bulk layout).
     */
    get_regs_bulk(): Uint32Array;
    get_sp(): number;
    /**
     * Raw S0-S31 file (f32 bits; Dd aliases S(2d)/S(2d+1)). Debugger and
     * driver visibility for the VFPv4-SP unit (nothing else reads these).
     */
    get_sregs(): Uint32Array;
    /**
     * Diagnostic: last fmuv3 trampoline-svc gate snapshot (see
     * `Cpu::dbg_svc_tramp`): [it_n, it_idx, it_cond, it_mask, basepri,
     * svc_group, masked, taken, faulted, svc_prio_byte].
     */
    get_svc_tramp_diag(): Uint32Array;
    /**
     * Diagnostic: tail-chain frame mismatches (see `Cpu::tail_diag`).
     */
    get_tail_diag(): number;
    /**
     * Current CPU2 v8M state (pending flag before creation, live
     * instance value afterwards — mirrors `get_fp_dp2`).
     */
    get_v8m2(): boolean;
    get_xpsr(): number;
    /**
     * Buffer-stability key for translated-block caches (bumped only when
     * a region buffer can move, i.e. load()/map_extra() growth).
     */
    layout_version(): number;
    /**
     * Load firmware bytes (writes through flash protection).
     */
    load_firmware(data: Uint8Array, base: number): void;
    /**
     * Load firmware into CPU2's private memory (creating the clone
     * first when private mode is on; the shared memory otherwise).
     */
    load_firmware2(data: Uint8Array, base: number): void;
    /**
     * Explicitly map a zero-filled RAM region (the JS driver's
     * `extra_ram`): unlike load(), this creates the region even
     * inside a peripheral-numbered range (STM32N6 AXI SRAM at
     * 0x62000000..0x63400000 sits in the FSMC window, where load()'s
     * new-region creation is blocked by the never-load-into-MMIO
     * guard). Driver intent is explicit here, so mapped RAM wins
     * over MMIO routing for exactly this span (periph_routed).
     */
    map_extra_ram(base: number, size: number): void;
    /**
     * Last unmapped-memory access address, or 0xFFFF_FFFF when none.
     */
    mem_fault(): number;
    mem_read(addr: number, len: number): Uint8Array;
    mem_write(addr: number, data: Uint8Array): void;
    /**
     * Batched scatter-write: flat [addr, len] pairs applied in order from
     * one concatenated blob. IDENTICAL semantics to N mem_write calls
     * (fast RAM path per range, per-byte slow path otherwise, same order)
     * with one wasm-bindgen crossing instead of N. The translated-
     * block writeback drains hundreds of tiny dirty ranges per run
     * (a strided framebuffer column = 200 x 1-4B ranges); unbatched that
     * is ~200 crossings per hit and dominates hit cost (caught by the
     * DOOM A/B: 365K ranges, ~250ms overhead). Malformed tails
     * (odd pairs, short blob) are ignored, never partially misapplied:
     * a pair is applied only when its full slice is present.
     */
    mem_write_multi(pairs: Uint32Array, data: Uint8Array): void;
    /**
     * Store sequence counter (see FlatMemory::write_seq): sampled around
     * native chunks so writeless fragments skip mirror invalidation.
     */
    mem_write_seq(): bigint;
    constructor(sp: number, pc: number, flash_size: number, ram_size: number);
    /**
     * Non-consuming: the core would take an exception at the next
     * instruction boundary (enabled + unmasked + preempting). Translated
     * blocks never touch the NVIC, so the TB driver checks this between
     * runs and lets the interpreter deliver. See Cpu::pending_ready.
     */
    pending_exception_ready(): boolean;
    read32(addr: number): number;
    read8(addr: number): number;
    /**
     * Region table for shared-memory translation: flat [guest_base,
     * buffer_ptr_offset, len] triples (flash first). See
     * FlatMemory::region_offsets.
     */
    region_offsets(): Uint32Array;
    reset_cpu(sp: number, pc: number): void;
    /**
     * Boot-alias DATA window below 0x10000 (see FlatMemory::alias_data_low):
     * true (default) on F4/WB, false on H7 (ITCM). The JS driver sets it
     * from the SVD/chip hint at emulator creation.
     */
    set_alias_data_low(v: boolean): void;
    /**
     * Boot-alias DATA exclusion bound (default 0x10000; STM32N6
     * ITCM needs 0x40000). See FlatMemory::alias_data_top.
     */
    set_alias_data_top(top: number): void;
    /**
     * Restore ART-lite line state after a translated run.
     */
    set_art_state(line: number, next: number): void;
    /**
     * Opt-in functional I/D cache model (Cortex-M7 class): when on, the
     * memory path consults line-buffered I/D caches and SCB maintenance
     * (MMIO + cp15) actually cleans/invalidates; DMA paths bypass (no
     * snoop), so missing maintenance reproduces the silicon stale-data
     * failure. Off by default (byte-identical coherent path).
     */
    set_caches_enabled(v: boolean): void;
    /**
     * Enable CPU2 private memory (see the `cpu2_private_mem` field).
     * Call before `cpu2_set_pc_sp`; the clone happens there (images
     * must already be loaded into the shared memory). Disabling after
     * creation keeps the existing copy (cpu2_step keeps using it).
     */
    set_cpu2_private_mem(v: boolean): void;
    /**
     * Enable/disable inline guest exception delivery (NVIC SysTick, ETH,
     * USART RX, SVC, PendSV...). Off by default (polling-only: pending
     * model IRQs never stop execution).
     */
    set_deliver_irqs(v: boolean): void;
    /**
     * Move the flash window before `load_firmware` (default
     * 0x08000000): STM32N6 XSPI flash @0x80000000 sits inside the
     * FSMC/peripheral range, so without this every loaded byte
     * drops. See FlatMemory::set_flash_base.
     */
    set_flash_base(base: number): void;
    /**
     * Enable the double-precision FPU profile (Cortex-M7 class: DP
     * arithmetic + D16-D31 file, fpv5-d16). Off by default (M4F
     * single-precision profile — DP instructions fault loudly);
     * the H7 board wiring turns it on per chip. Survives `reset`
     * like `m0_strict`.
     */
    set_fp_dp(v: boolean): void;
    /**
     * Set CPU2's double-precision FPU profile (mirror of
     * `set_m0_strict2` / CPU1's `set_fp_dp`). May be called before
     * `cpu2_set_pc_sp` (applied at creation) or after (applies live).
     * Default false (M4F single-precision profile).
     */
    set_fp_dp2(v: boolean): void;
    /**
     * Debugger poke for FPSCR, under the same write mask the guest VMSR
     * uses (NZCVQC + AHP/DN/FZ/RMode + enables/flags; STRIDE/LEN/reserved
     * stay zero).
     */
    set_fpscr(v: number): void;
    /**
     * STM32F7 ITCM flash alias at [0x0020_0000, +flash.len()) (see
     * FlatMemory::itcm_flash_alias): the JS driver sets it from the
     * stm32f7 chip hint at emulator creation.
     */
    set_itcm_flash_alias(v: boolean): void;
    set_m0_strict(v: boolean): void;
    /**
     * Set CPU2's M0-strict mode (independent of CPU1's `set_m0_strict`).
     * May be called before `cpu2_set_pc_sp` (the value is applied at
     * creation) or after (applies live). Default true.
     */
    set_m0_strict2(v: boolean): void;
    /**
     * Cortex-M3 strict mode (ARMv7-M base profile: no VFP, no
     * TBB/TBH, no DSP-extension multiplies; decoder faults take the
     * UsageFault ladder). Default false (M4F profile). Survives
     * `reset` like `m0_strict`; CPU1 only, mirroring `set_m0_strict`.
     */
    set_m3_strict(v: boolean): void;
    /**
     * Write PC (TB-driver fallthrough advance; Thumb bit preserved).
     */
    set_pc(v: number): void;
    /**
     * Write one low register (r0-r12 only; r13-r15 via reset_cpu).
     * TB-driver sync-back for translated blocks (their subset provably
     * touches nothing else — see tb_xlate). Covers r0-r12 + lr; SP/PC
     * go through reset_cpu/set_pc (the translator never writes them).
     */
    set_reg(i: number, v: number): void;
    /**
     * Bulk TB-driver sync-back: r0-r12 + lr + xpsr in ONE call (15
     * per-reg crossings dominate the translated-run fixed cost).
     * Layout: [r0..r12, lr, xpsr] (15 entries; short slices set what
     * fits, SP/PC untouched — the translator never writes them).
     */
    set_regs_bulk(v: Uint32Array): void;
    /**
     * SecureOnly tier (S3): the Security Extension is present and the
     * PE stays Secure — SAU storage feeds `TT`'s security half and
     * EXC_RETURN carries S/ES; nothing is enforced (no SecureFault,
     * which is the S4 full-TrustZone tier). Implies being an ARMv8-M
     * part (pair with `set_v8m(true)`); only consulted inside the v8m
     * paths. Also latches the model-side SAU gate (system atomic).
     * CPU1 only, mirroring `set_v8m`.
     */
    set_secure_only(v: boolean): void;
    /**
     * Write the live SP (r13). Needed by the flat translator, whose
     * PUSH/POP decomposition moves SP inside a translated run; the
     * interpreter re-syncs the MSP/PSP bank on its next dispatch.
     */
    set_sp(v: number): void;
    /**
     * Debugger poke for one S register (out of range is ignored).
     */
    set_sreg(i: number, v: number): void;
    /**
     * TB-active fusion gate: while translated blocks are enabled, the
     * interpreter's stack-counter fusion stands down so chunk-end PCs
     * land on loop boundaries where TB submits engage (see cpu::TB_ACTIVE).
     */
    set_tb_active(v: boolean): void;
    /**
     * TrustZone present (S4): full dual-state Security Extension —
     * banked registers, SAU/IDAU attribution enforcement, SecureFault,
     * SG/BXNS/BLXNS/FNC_RETURN, callee-saved frames, ITNS/PRIS/
     * BFHFNMINS. Implies ARMv8-M (pair with `set_v8m(true)`). CPU1 only.
     * Also latches the model-side tz gate (system atomic).
     */
    set_tz(v: boolean): void;
    /**
     * GTZC TZEN option-bit state (RM0456 §5.4.6): true (default) is
     * the TF-M target — MPCBB SEC/PRIV reset to all-set and the
     * security half of the §5.4.2 judge live; false clears the
     * MPCBB reset fill (direct-NS demo lane: privilege half only).
     * Re-seeds the MPCBB fills when called after init_svd.
     */
    set_tzen(v: boolean): void;
    /**
     * Cortex-M33 (ARMv8-M Mainline, NS subset) mode: SG/TT/TTT,
     * LDAx/STLx (+exclusive forms), MSPLIM/PSPLIM + STKOF, v8-M
     * EXC_RETURN format. Default false (ARMv7-M profile). Survives
     * `reset` like `m3_strict`; CPU1 only, mirroring `set_m3_strict`.
     * Also latches the SCB CCR RES1 composition (system atomic).
     */
    set_v8m(v: boolean): void;
    /**
     * Set CPU2's ARMv8-M mode (mirror of `set_v8m` / `set_fp_dp2`).
     * May be called before `cpu2_set_pc_sp` (applied at creation) or
     * after (applies live). Default false.
     */
    set_v8m2(v: boolean): void;
    /**
     * Write xPSR (TB-driver sync-back; translated flag writes are exact).
     */
    set_xpsr(v: number): void;
    /**
     * True while halted in WFI/WFE (low-power). The driver advances virtual
     * time and calls `wake()` once an interrupt is pending.
     */
    sleeping(): boolean;
    step(budget: number): number;
    /**
     * AP read for the selected AP (DP SELECT APSEL). Only AP0 exists:
     * bank 0 CSW(0x00)/TAR(0x04)/DRW(0x08)/BASE(0xF8)/IDR(0xFC); DRW
     * reads guest memory at TAR (32-bit, CSW AddrInc single steps
     * TAR by 4) and mirrors into DP RDBUFF like every AP read. Other
     * APs/banks read 0 (no AP fabric — documented subset).
     */
    swd_ap_read(bank: number, reg: number): number;
    /**
     * AP write (subset mirror of `swd_ap_read`; DRW writes guest
     * memory at TAR with the same AddrInc rule).
     */
    swd_ap_write(bank: number, reg: number, v: number): void;
    /**
     * DP register read (byte offset: 0x00 DPIDR (= live DBGMCU
     * IDCODE), 0x04 ABORT, 0x08 CTRL/STAT, 0x0C RDBUFF, 0x10 SELECT
     * readback — see debug_fabric::dp_read).
     */
    swd_dp_read(addr: number): number;
    swd_dp_write(addr: number, v: number): void;
    /**
     * DCRSR-style core register write (0-12, 13 SP, 14 LR, 15 PC,
     * 16 xPSR). Like silicon, writes land only while the core is
     * halted; returns true when applied.
     */
    swd_reg_write(idx: number, v: number): boolean;
    /**
     * Stored DP SELECT word (host convenience; silicon reads RDBUFF
     * at the SELECT address instead).
     */
    swd_select(): number;
    take_trace(): Uint32Array;
    /**
     * Generalized latch snapshot (§332): earliest-due periodic source
     * (SysTick/TIM) would deliver if it pended now.
     */
    tb_due_deliverable(): boolean;
    /**
     * TB latch delivery snapshot: would SysTick deliver if due right
     * now (armed + TICKINT + unmasked + priority beats current)?
     * The driver seeds this + systick_next_delta() into TB module
     * globals at run entry; in-module latch checks exit kind-4
     * exactly at the tick boundary when set (Wall 1, §320).
     */
    tb_systick_deliverable(): boolean;
    /**
     * Leaf-inline translation (driver methods): peek every BL target
     * in the submitted window (plus its tail target, one level) from
     * live memory via peek16 (side-effect-free) and translate with
     * validated leaves expanded inline — the Arduino delay() shape
     * (BL yield / BL getCurrentMillis inside a counted loop). The
     * pure free-fn forms (bindings.tb_translate_*) stay leaf-blind
     * for the synthetic test harnesses.
     */
    tb_translate_leaf(ops: Uint16Array, segs: Uint32Array, base_pc: number, entry_pc: number, direct: boolean): Uint8Array;
    /**
     * Packed region shape for tb_translate_leaf (bit0 = is_loop,
     * exit_off << 1). Must agree with tb_translate_leaf (same peek).
     */
    tb_translate_leaf_meta(ops: Uint16Array, segs: Uint32Array, base_pc: number, entry_pc: number, direct: boolean): number;
    /**
     * PC-trace control for differential debugging (see cpu::trace_*).
     */
    trace_start(): void;
    trace_stop(): void;
    wake(): void;
    write32(addr: number, v: number): void;
    write8(addr: number, v: number): void;
}

/**
 * Remove a channel override, reverting it to the synthetic default.
 */
export function adc_clear_channel_value(peripheral: string, channel: number): void;

/**
 * Whether the last ADC CDR read returned a latched simultaneous pair
 * (dual regular-simultaneous mode with both sides conversion-ready).
 * Harness scope probe for dual-mode simultaneity.
 */
export function adc_dual_latched(): boolean;

/**
 * Force an ADC channel's next conversion(s) to return `value` (clamped to
 * 12-bit) instead of the synthetic temp/vref/vbat/random default. Unlike
 * spi_tap/i2c_register_slave this can be called any time, including after
 * init() — it's a global override table, not per-instance device wiring
 * (see docs/components.md).
 */
export function adc_set_channel_value(peripheral: string, channel: number, value: number): void;

/**
 * Drain ADC samples staged by EOC-triggered DMA requests (CR2 DMA bit).
 * Each entry is one 12-bit conversion result, oldest first; empty when no
 * conversion with DMA enabled has completed since the last drain. The JS
 * DMA driver calls this after servicing a DMA stream aimed at an ADC DR.
 */
export function adc_take_dma(): Uint16Array;

export function add_i2c_eeprom(peripheral: string, address: number, data: Uint8Array): void;

/**
 * Register a software SPI device. Must be called before init().
 */
export function add_software_spi(name: string, cs: string | null | undefined, clk: string, miso: string, mosi: string): void;

/**
 * Add an SPI flash device. Must be called before init().
 */
export function add_spi_flash(peripheral: string, jedec_id: number, data: Uint8Array, cs?: string | null): void;

/**
 * Add an FM25V RAMTRON FRAM peer with an explicit part profile:
 * `addr_len` address bytes per READ/WRITE (2 for FM25V02-class, 3 for
 * FM25V10-class) and the 9 RDID data bytes clocked after cmd 0x9F
 * (bytes [7..8] are the capacity/part match key table drivers check —
 * FM25V02A: [.., 0xC2, 0x22, 0x08]). `init` seeds the flat image
 * (pass 0xFF-filled for erased FRAM). Must be called before init().
 */
export function add_spi_ramtron(peripheral: string, cs: string | null | undefined, size: number, init: Uint8Array, addr_len: number, rdid: Uint8Array): void;

/**
 * Add a synchronous SPI register file. `framing`: 0 = MFRC522/CC1101
 * (address byte bit7=read, bits6:0=addr, auto-inc data phase; the
 * address-phase transfer returns `status`), 1 = nRF24L01+ (command
 * byte, STATUS-first wire byte, R/W_REGISTER, payload FIFOs — queue
 * RX payloads with `spi_regfile_push_payload`), 2 = FM25V RAMTRON
 * (cmd byte + 24-bit address), 3 = Bosch BMI270 (MFRC shape plus one
 * dummy turnaround byte before read data; writes have no dummy).
 * Must be called before
 * init(). `size` is the register count (<=128); `init` seeds the
 * registers. Answers per byte in the same transfer, unlike the JS tap
 * (see spi_regfile.rs).
 */
export function add_spi_regfile(peripheral: string, cs: string | null | undefined, size: number, init: Uint8Array, status: number, framing: number): void;

/**
 * Like `add_spi_regfile`, plus a per-register read-only mask
 * (`ro_mask[i] != 0` = writes to register i are ignored). Parts
 * whose status bits share an address the guest writes (MAX7456
 * VM0/VP) need seeded RO bits to survive the guest's own writes.
 */
export function add_spi_regfile_masked(peripheral: string, cs: string | null | undefined, size: number, init: Uint8Array, status: number, framing: number, ro_mask: Uint8Array): void;

/**
 * Add an SD card in SPI mode (synchronous model-side protocol engine).
 * Must be called before init(). `blocks` = 512-byte blocks (erased 0xFF);
 * the card answers CMD0/8/55/41/58/16/13/9/10/17/18/24 synchronously per
 * byte, so CMD17 block reads land in the same transfer (the JS tap
 * round-trip is structurally one transfer late — see sd_card.rs).
 * `cs` optionally names the GPIO chip-select ("PA4").
 */
export function add_spi_sd_card(peripheral: string, blocks: number, cs?: string | null): void;

/**
 * Reset the audio source and capture FIFO.
 */
export function audio_clear(): void;

/**
 * Load a WAV file (PCM 16-bit) as the I2S/SAI sample source. DR reads then
 * consume samples from it. Returns an error string on malformed input.
 */
export function audio_load_wav(bytes: Uint8Array): void;

/**
 * Remaining source samples (0 when no WAV is loaded or it is exhausted).
 */
export function audio_source_remaining(): number;

/**
 * Drain the I2S/SAI TX capture FIFO (all DR writes since the last call).
 */
export function audio_take_capture(): Uint16Array;

/**
 * Read one CAN FD payload byte for (`base`, `fifo`, `slot`, `idx`) —
 * the harness path into the FD window (firmware uses the MMIO window).
 */
export function can_fd_byte(base: number, fifo: number, slot: number, idx: number): number;

/**
 * FDCAN wire-time cost (virtual instructions) for a frame: arbitration
 * at the nominal rate, FD payload at the data rate iff BRS. Firmware
 * pacing TX-to-TX gaps observes exactly this contract.
 */
export function can_fd_cost(base: number, fd: boolean, brs: boolean, payload_bytes: number): bigint;

/**
 * Valid CAN FD payload length for (`base`, `fifo`, `slot`).
 */
export function can_fd_len(base: number, fifo: number, slot: number): number;

/**
 * Inject a CAN frame from an external transmitter onto the shared bus. The
 * frame is delivered to every CAN node (CAN1/CAN2) whose accept filters pass
 * it, so the guest sees it exactly as if another node sent it. `data` is up
 * to 8 bytes; `dlc` caps the length. Standard 11-bit frames.
 */
export function can_inject(id: number, dlc: number, data: Uint8Array): void;

/**
 * Inject a CAN FD frame (FDF set, up to 64 bytes) from an external
 * transmitter. Same filter + FIFO path as classic (arbitration on the ID
 * is identical); the payload lands in the FD window (`can_fd_read`),
 * TDTR reports DLC + FDF. `brs` marks bit-rate-switch (flag only).
 */
export function can_inject_fd(id: number, data: Uint8Array, brs: boolean): void;

/**
 * Harness = the wire fault: one error event on the CAN node at `base`
 * (TEC +8, LEC latched 0-7; BOFF at TEC > 255). `recover=true` models
 * 128x11 recessive bits (counters + LEC cleared, bus recovered).
 */
export function can_note_error(base: number, lec: number, recover: boolean): void;

/**
 * Harness = a bus collision on CEC: abort any in-flight
 * transmission (ARBLOST + TXERR latch, TXSOM cleared).
 */
export function cec_abort_tx(): void;

/**
 * Harness = the HDMI-CEC peer: feed one received frame (header +
 * data bytes) into the CEC RX queue. Bytes land in RXDR one per
 * CEC bit period with RXP/RXEND flags (see cec.rs). Returns the
 * number of bytes accepted (0 while CECEN=0 or no CEC present).
 */
export function cec_feed_frame(bytes: Uint8Array): number;

export function clear_watchdog_reset_flags(): void;

export function clock_ppm(): number;

/**
 * Forget any fed CSI frame (model falls back to its gradient).
 */
export function csi_clear(): void;

/**
 * Provide frame bytes to the Alif CSI capture model (raw pixel bytes,
 * tiled/truncated to the programmed frame size at each CR start).
 * AE3 stand-in maps only (peripherals/alif_csi.rs).
 */
export function csi_feed_frame(pixels: Uint8Array): void;

/**
 * Harness = a trigger arrival on DAC channel `ch` from source `src`
 * (0..7 = TIM6/TIM8/TIM7/TIM5/TIM2/TIM4/EXTI9/SW). With DMAEN set and
 * no fresh sample staged, latches DMAUDR; otherwise loads DOR.
 */
export function dac_hw_trigger(ch: number, src: number, dma_staged: boolean): void;

/**
 * DMAUDR underrun latched for DAC channel `ch` (scope probe).
 */
export function dac_underrun(ch: number): boolean;

/**
 * Forget any fed frame (stop the camera).
 */
export function dcmi_clear(): void;

/**
 * Provide the next camera frame to the DCMI controller (8-bit pixels,
 * row-major, width x height). The next CAPTURE start consumes it.
 */
export function dcmi_feed_frame(w: number, h: number, pixels: Uint8Array): void;

/**
 * Harness = the camera sync lines: drive VSYNC/HSYNC levels and the PCLK
 * divider. A rising VSYNC edge loads an armed capture (CAPTURE set, frame
 * fed); HSYNC low holds pixels (horizontal blanking); PCLK div scales
 * pixels-per-tick (16/div, min 1). Defaults (true, true, 1) = free-run.
 */
export function dcmi_set_sync(vsync: boolean, hsync: boolean, pclk_div: number): void;

/**
 * Host/JS-driven DFSDM modulator feed: push up to 64 serialized
 * bits (LSB first) onto DFSDM channel `channel` (0..8),
 * mirroring `spdifrx_feed_bits`. Filters decimate per FCR.
 */
export function dfsdm_feed_bits(channel: number, bits: bigint, n: number): void;

/**
 * Blend FG over BG ("over" operator) into the output mode. `fg_alpha`
 * supplies the alpha for formats without one (FGPFCCR.ALPHA).
 */
export function dma2d_blend(fg_cm: number, bg_cm: number, out_cm: number, _w: number, _h: number, fg_alpha: number, fg: Uint8Array, bg: Uint8Array): Uint8Array;

/**
 * Convert a line-packed pixel buffer between color modes
 * (0 ARGB8888, 1 RGB888, 2 RGB565). Pure function of its inputs.
 */
export function dma2d_convert(fg_cm: number, out_cm: number, _w: number, _h: number, px: Uint8Array): Uint8Array;

/**
 * Complete the staged DMA2D transfer (TCIF + IRQ56 when TCIE is set).
 */
export function dma2d_job_done(): void;

/**
 * Take the staged DMA2D transfer for the JS driver: 16 words
 * [mode, w, h, fg_addr, fg_cm, fg_off, bg_addr, bg_cm, bg_off,
 *  out_addr, out_cm, out_off, ocolr, 0, 0, 0], or empty when idle.
 * The driver gathers source lines, converts/blends them, scatters the
 * output lines (honoring the OR line offsets), then calls dma2d_job_done.
 */
export function dma2d_take_job(): Uint32Array;

export function dma_get_pending(index: number): Uint32Array;

export function dma_get_pending_count(): number;

/**
 * Like `dma_get_pending` but leaves the entry staged (driver peek for
 * readiness-gated completions, e.g. UART RX DMA).
 */
export function dma_peek_pending(index: number): Uint32Array;

/**
 * DMA peripheral-side chunked read: read `size` bytes from peripheral
 * `addr` (4-byte-aligned, tail chunk partial). Replaces the JS per-chunk
 * periph_read loop (one WASM call instead of size/4).
 */
export function dma_periph_read(addr: number, size: number, pinc: boolean, psize: number): Uint8Array;

/**
 * DMA peripheral-side chunked write: write `bytes` to peripheral `addr` in
 * PSIZE beats (tail beat partial). Replaces the JS per-chunk periph_write
 * loop (one WASM call instead of size/4). Beats follow the guest's DMA
 * PSIZE, like the read path: an 8-bit beat clocks ONE byte at SPI/USART
 * DR (the old fixed 4-byte chunking clocked only the low byte per chunk,
 * silently dropping 3/4 of DMA-driven SPI — ArduPilot's ChibiOS DMA SPI
 * RDID never reached the peer), while 32-bit beats keep SDIO FIFO word
 * writes intact.
 */
export function dma_periph_write(addr: number, bytes: Uint8Array, pinc: boolean, psize: number): void;

export function dma_set_completed(stream_idx: number, success: boolean): void;

/**
 * CT (current double-buffer target) on DMA stream `stream` of
 * controller `dma` (scope probe for the DBM flip contract).
 */
export function dma_stream_ct(dma: string, stream: number): boolean;

/**
 * FEIF (FIFO error) on DMA stream `stream` of controller `dma`.
 */
export function dma_stream_feif(dma: string, stream: number): boolean;

/**
 * FCR FIFO threshold in words on DMA stream `stream` of controller
 * `dma` (1/2/3/4-word contract probe).
 */
export function dma_stream_fifo_threshold(dma: string, stream: number): number;

/**
 * Drain every protocol-tap queue (I2C TX/RX, SPI events/MISO) plus the
 * deferred fault channels, keeping device registrations. Reset hygiene
 * for `emu.reset()`: no stale bus event or latched fault may survive it.
 */
export function drain_tap_queues(): void;

/**
 * Arm a single-node collision for the next TX completion (consumed once;
 * the driver reports EC + CC=15 when the MAC is half-duplex).
 */
export function eth_arm_collision(): void;

/**
 * Single-node CSMA/CD backoff probe: deterministic slot count for
 * attempt `n` (1..16) under harness `seed` (truncated binary exponential).
 */
export function eth_backoff_slots(attempt: number, seed: number): number;

/**
 * Wake-on-LAN inspection of a received frame. Returns bit 0 on a magic
 * packet (latches MPR when MPE is set, pends IRQ 62 when PMTIM is set).
 * Wakeup-frame CRC matching is not modeled (RWKPR never sets).
 */
export function eth_check_wol(frame: Uint8Array): number;

/**
 * Clear the RX poll flag (call after processing descriptors).
 */
export function eth_clear_rx_poll(): void;

/**
 * Clear the TX poll flag (call after processing descriptors).
 */
export function eth_clear_tx_poll(): void;

/**
 * Descriptor-chain step: next address after `desc` (TCH/TER or RCH/RER
 * in `ctrl`, else desc+stride; ring wraps to `base`).
 */
export function eth_desc_next(is_tx: boolean, ctrl: number, desc: number, next_ptr: number, base: number, stride: number): number;

/**
 * Enhanced-descriptor format enabled (DMABMR EDFE, SVD bit 7)?
 */
export function eth_enhanced_desc(): boolean;

/**
 * Forward checksum-bad frames (FEF) or drop-disable (DTCEFD); else drop.
 */
export function eth_fwd_csum_bad(): boolean;

/**
 * Current MACCR (FES/DM/LM/ROD checks for pacing + loopback).
 */
export function eth_get_maccr(): number;

/**
 * Get the RX descriptor list address for the current poll.
 */
export function eth_get_rx_desc_addr(): number;

/**
 * Get the TX descriptor list address for the current poll.
 */
export function eth_get_tx_desc_addr(): number;

/**
 * IPCO (MACCR[10]) gates the RX checksum status.
 */
export function eth_ipco_on(): boolean;

/**
 * Check if an Ethernet RX poll is pending (firmware wants to receive a packet).
 */
export function eth_is_rx_poll(): boolean;

/**
 * Check if an Ethernet TX poll is pending (firmware wants to send a packet).
 */
export function eth_is_tx_poll(): boolean;

/**
 * Wire link currently up.
 */
export function eth_link_up(): boolean;

/**
 * Loopback active (MACCR LM). The driver re-injects TX into RX.
 */
export function eth_loopback_tx(): boolean;

/**
 * MAC accept filtering for a received frame (perfect slots + hash table +
 * broadcast/multicast/promiscuous + VLAN tag). The driver drops rejected
 * frames before writing any descriptor.
 */
export function eth_mac_accept(frame: Uint8Array): boolean;

/**
 * TX jabber completion (over the WD limit): TJTS.
 */
export function eth_note_jabber(): void;

/**
 * RX queue-full drop: missed-frame counter + ROS.
 */
export function eth_note_missed(): void;

/**
 * Accepted-RX delivery for the MMC good-unicast counter.
 */
export function eth_note_rx(frame: Uint8Array): void;

/**
 * Delivery deferred on a CPU-owned head (silicon RBUS).
 */
export function eth_note_rx_stall(): void;

/**
 * MMC counting hooks for TX completions / accepted RX / queue-full
 * drops, plus RX-stall (RBUS) and jabber (TJTS) status.
 */
export function eth_note_tx(collided: boolean): void;

/**
 * RX flow-control step: true when the frame is a pause frame for us
 * (arms the stall, terminates the frame — never delivered/counted).
 */
export function eth_pause_rx(frame: Uint8Array): boolean;

/**
 * PPS edge count: the observable sink for the PPS output pin (frequency
 * 2^n Hz from PTPPPSCR, gated by TSE). Test harnesses read this like a
 * scope probe; the guest itself cannot see it, like silicon.
 */
export function eth_pps_count(): number;

/**
 * PPS pin level (square wave at the PTPPPSCR rate, 50% duty). The
 * readable model of the PPS output — sample it like a logic analyzer.
 */
export function eth_pps_level(): boolean;

/**
 * PTP current seconds / subseconds for TDES6/7 + RDES6/7 snapshots.
 */
export function eth_ptp_sec(): number;

export function eth_ptp_sub(): number;

/**
 * PTP timestamping enabled (PTPTSCR TSE). Gates RX/TX snapshots.
 */
export function eth_ptp_tse(): boolean;

/**
 * RX checksum status for descriptor bits: bit 0 = has IPv4, bit 1 = IP
 * header OK, bit 2 = has TCP/UDP/ICMP, bit 3 = L4 OK. Maps to RDES0
 * IPHCE (bit 7) / PCE (bit 0).
 */
export function eth_rx_csum_status(frame: Uint8Array): number;

/**
 * Signal to the peripheral that RX descriptor processing is complete.
 * Call this after writing received data into RX buffers.
 */
export function eth_rx_done(): void;

/**
 * RDES4 extended status word for a delivered frame (HAL ETH_DMAPTPRXDESC_*
 */
export function eth_rx_ext_status(frame: Uint8Array): number;

/**
 * Clear a latched RX stall (delivery succeeded).
 */
export function eth_rx_stall_clear(): void;

/**
 * Arm RX wire pacing for a delivered frame (RS waits the wire time).
 */
export function eth_rx_wire_busy(len: number): void;

/**
 * Set the wire link state (test-harness peer control).
 */
export function eth_set_link(up: boolean): void;

/**
 * Re-arm the RX poll flag from JS (used when more packets are pending in gwRxQueue).
 */
export function eth_signal_rx_poll(desc_addr: number): void;

/**
 * Re-arm the TX poll flag from JS (used when more TX descriptors are pending).
 */
export function eth_signal_tx_poll(desc_addr: number): void;

/**
 * Station address (MACA0) packed as u64 (48 bits used) for SARC insert.
 */
export function eth_station_addr(): bigint;

/**
 * Take a pending armed collision (one-shot, false when none armed).
 */
export function eth_take_collision(): boolean;

/**
 * Take a pending pause-frame emission ((1<<31)|quanta, 0 when none).
 */
export function eth_take_pause_tx(): number;

/**
 * True when a TX completing now must report deferral (half-duplex while
 * a receive still occupies the wire).
 */
export function eth_tx_deferred(): boolean;

/**
 * Signal to the peripheral that TX descriptor processing is complete.
 * Call this after walking TX descriptors and sending the packet.
 */
export function eth_tx_done(): void;

/**
 * Immediate error completion (dead-wire NC / jabber JT): TS raises on
 * the next tick with no wire wait (the driver already wrote the error
 * status into the descriptor).
 */
export function eth_tx_done_now(): void;

/**
 * TX jabber limit from MACCR WD (2048, or 16383 with WD set).
 */
export function eth_tx_jabber_limit(): number;

/**
 * SARC mode (MACCR[29:28]): 0/1 off, 2 insert-if-present, 3 replace.
 */
export function eth_tx_sarc(): number;

/**
 * Arm TX wire pacing for a `len`-byte frame: TS completion waits until the
 * frame has left the wire at the MACCR FES speed (168 MHz virtual clock).
 */
export function eth_tx_wire_busy(len: number): void;

/**
 * Inject an FDCAN frame from an external transmitter into one node
 * (`node` 1/2; 0 = all FDCAN nodes), through the real filter+FIFO
 * path (can_inject analogue). Classic frames carry up to 8 bytes;
 * `fd=true` frames up to 64 with `brs` marking the data rate.
 */
export function fdcan_inject(node: number, id: number, data: Uint8Array, ext: boolean, rtr: boolean, fd: boolean, brs: boolean): void;

/**
 * Harness error event on FDCAN node `node` (1/2): TEC+8, LEC latched
 * (DLEC when `data_phase`); `recover=true` models bus-off recovery.
 */
export function fdcan_note_error(node: number, lec: number, data_phase: boolean, recover: boolean): void;

/**
 * Stored FLASH_ACR mirror (LATENCY[3:0] | PRFTEN<<8 | ICEN<<9 |
 * DCEN<<10), published by the flash peripheral on every ACR write.
 * The TB driver seeds each translated module's ART globals from this
 * plus the CPU's buffered/prefetched line state, so translated runs
 * charge the same fetch stalls as interpreted ones. 0 = reset state.
 */
export function flash_acr(): number;

/**
 * Called by the JS driver after it applied the queued erase to guest memory;
 * clears BSY/EOP so the firmware's busy-wait can proceed.
 */
export function flash_erase_applied(): void;

/**
 * True when the FLASH peripheral is unlocked with PG set and !BSY — the
 * JS driver applies program writes to guest memory when this is true.
 */
export function flash_is_programming(): boolean;

/**
 * Called by the JS driver after it applied the queued program words to
 * guest memory; completes the WB0 command (CMDDONE) for the poller.
 */
export function flash_program_applied(): void;

/**
 * FLASH readout-protection level from OPTCR RDP (0/1/2).
 */
export function flash_rdp_level(): number;

/**
 * Harness = the option-byte programmer: set the RDP byte (respects
 * OPTLOCK like the register path).
 */
export function flash_set_rdp(level_byte: number): void;

/**
 * Consume a completed erase request (start, len) the JS driver must apply
 * to guest memory (all bytes 0xFF). Empty vec = nothing pending.
 */
export function flash_take_erase(): Uint32Array;

/**
 * Consume a queued WB0 FLASH_CTRL program request the JS driver must apply
 * to guest memory with NOR semantics: [addr, count, w0, w1, w2, w3].
 * Empty vec = nothing pending.
 */
export function flash_take_program(): Uint32Array;

/**
 * Harness = the NAND flash array: bind an erased (0xFF) backing array of
 * `size` bytes to FSMC bank `bank` (0-3). Untapped data accesses go to
 * this array (program clears bits, reads return stored bytes).
 */
export function fsmc_bind_nand(bank: number, size: number): void;

/**
 * Erase `len` bytes at `offset` in FSMC bank `bank` (restore 0xFF) —
 * the silicon block-erase firmware runs before reprogram.
 */
export function fsmc_nand_erase(bank: number, offset: number, len: number): void;

/**
 * Queue values the JS device answers on subsequent bank reads, oldest
 * first. An exhausted queue reads back 0.
 */
export function fsmc_push_data(bank: number, values: Uint32Array): void;

/**
 * Drain all FSMC tap events for a bank since the last call (2 words per
 * access, see `fsmc_tap`).
 */
export function fsmc_take_events(bank: number): Uint32Array;

/**
 * Register a protocol-agnostic tap on an FSMC memory bank (0 = BANK1, the
 * 0x6000_0000 window). Must be called before init(): the Fsmc peripheral
 * binds its banks' devices once at construction and never rescans.
 *
 * Every data-space access to the bank is queued for JS as TWO words —
 * header then value — where the header is `1<<31 | offset` for a write and
 * `offset` for a read. The offset matters: memory-mapped displays in
 * 8080 mode decode an address line as RS/DC, so the address is the only
 * thing separating a command write from a pixel write.
 */
export function fsmc_tap(bank: number): void;

export function get_next_pending_interrupt(): number;

/**
 * Collect UART output since last call.
 */
export function get_uart_output(): string;

/**
 * Packed GPIO input snapshot for reset carve-outs (see
 * `GpioPorts::input_snapshot`): low16 = driven levels, high16 =
 * driven mask. The JS watchdog-reboot restore replays only driven
 * pins so undriven pull-up/down pins keep their PUPDR resolution.
 */
export function gpio_input_snapshot(port: number): number;

export function gpio_read_input(port: number, pin: number): boolean;

export function gpio_read_output(port: number, pin: number): boolean;

export function gpio_set_input(port: number, pin: number, value: boolean): void;

/**
 * DMA-master GTZC judge for one transfer side (JS drain mirror of
 * the Rust sync drain in cpu/mem.rs `service_sync_dma`): judges with
 * the stage-time snapshot attrs and raises the TZIC flag on denial.
 * Returns 0 = pass, 1 = silent (RAZ/WI), 2 = denied (flag raised).
 * Fast-paths to 0 when enforcement is off.
 */
export function gtzc_judge_dma(addr: number, len: number, write: boolean, secure: boolean, privileged: boolean): number;

/**
 * Check if any interrupt is pending (non-consuming).
 */
export function has_pending_interrupt(): boolean;

/**
 * Harness HRTIM fault input pin (flt 0..5 = FLT1..6 level).
 */
export function hrtim_fault_input(flt: number, level: boolean): void;

/**
 * Harness = the EEFx pin: fire HRTIM external event `ev` (1..=10) on
 * `timer` (0=A..5=F) so capture units with EXEVnCPT enabled latch CNT
 * (tim_inject_capture analogue — the model has no EEFx pin layer).
 * Returns true iff a capture fired. See peripherals/hrtim.rs.
 */
export function hrtim_inject_event(timer: number, ev: number): boolean;

/**
 * Physical HRTIM output level (timer 0=A..5=F, out 0/1) after
 * enable/deadtime/fault/polarity — the scope probe (no MMIO exists).
 */
export function hrtim_output(timer: number, out: number): number;

/**
 * Harness = the other master: arm arbitration loss on the next address
 * phase of the I2C block at `base` (one-shot; ARLO latches, bus lost).
 */
export function i2c_arm_arb_loss(base: number): void;

/**
 * Harness = the SMBus alerting device (host-notify source): arm the
 * address returned in DR on the next Alert-Response-Address read.
 */
export function i2c_arm_smbus_alert(base: number, addr: number): void;

/**
 * Current PEC accumulator of the I2C block at `base` (scope probe).
 */
export function i2c_pec(base: number): number;

/**
 * Queue bytes the tapped I2C slave answers on master reads.
 */
export function i2c_push_rx(peripheral: string, bytes: Uint8Array): void;

/**
 * Queue bytes for ONE tapped slave address on a shared bus (the slave at
 * `address` pops these first; the legacy `i2c_push_rx` queue is the
 * fallback). Multi-slave buses must use this (or the facade's demuxed
 * push) or one slave's chunk fill is served to another.
 */
export function i2c_push_rx_addr(peripheral: string, address: number, bytes: Uint8Array): void;

/**
 * Read one register of the first matching regfile on a peripheral.
 */
export function i2c_regfile_get(peripheral: string, offset: number): number;

/**
 * Write one register of the first matching regfile on a peripheral
 * (JS-side poke, e.g. temperature coming from outside the guest).
 */
export function i2c_regfile_set(peripheral: string, offset: number, value: number): void;

/**
 * Register a pointer-addressed register file (DS3231 RTC style) on an I2C
 * peripheral. Must be called before init(). The first write byte of each
 * transaction is the register pointer, subsequent bytes land at `ptr++`;
 * reads return `regs[ptr++]` (pointer persists across address matches).
 */
export function i2c_register_regfile(peripheral: string, address: number, size: number, init: Uint8Array): void;

/**
 * Like `i2c_register_regfile`, plus per-register clear-on-read masks
 * (self-clearing bits, e.g. LSM6DS3TR-C CTRL3 SW_RESET at 0x12 mask 0x01)
 * and the register-pointer width (`ptr_bytes`: 1 = DS3231 style,
 * 2 = SCCB camera sensors with 16-bit BE register addresses).
 */
export function i2c_register_regfile_ex(peripheral: string, address: number, size: number, init: Uint8Array, clear_on_read: Uint8Array, ptr_bytes: number): void;

/**
 * Register a protocol-agnostic I2C slave on a peripheral. Must be called
 * before init(). The address is ACKed like any other registered slave;
 * master writes queue for JS (`i2c_take_tx`) and JS-pushed bytes are
 * returned on master reads (`i2c_push_rx`).
 */
export function i2c_register_slave(peripheral: string, address: number): void;

/**
 * I2C RX-DMA readiness iff `addr` is an I2C RX data seat on this map
 * (classic DR@+0x10, WB RXDR@+0x24), else -1. The JS DMA drain's
 * I2C gate keys on this so a transfer staged at DMA_Cmd (before
 * START/DMAEN) cannot phantom-drain stale DR at the first step
 * boundary — the Rust memory owner drains ready transfers in-step
 * (see Peripherals::i2c_dr_seat_ready).
 */
export function i2c_rx_dma_ready_at(addr: number): number;

/**
 * Harness = the external master putting OUR address on the wire of the
 * I2C block at `base` (slave-mode entry). Returns true on a match.
 */
export function i2c_slave_address(base: number, addr: number, is_read: boolean): boolean;

/**
 * Harness = the external master reading a byte FROM us
 * (slave-transmitter): the guest-staged byte (0xFF when empty).
 */
export function i2c_slave_read(base: number): number;

/**
 * Slave status probe (0 idle / 1 rx-addressed / 2 tx-addressed /
 * 3 RX pending) for the I2C block at `base`.
 */
export function i2c_slave_status(base: number): number;

/**
 * Harness = the external master's STOP (releases slave state).
 */
export function i2c_slave_stop(base: number): void;

/**
 * Harness = the external master writing a byte TO us (slave-receiver).
 */
export function i2c_slave_write(base: number, byte: number): void;

/**
 * Drain all events for a tapped I2C slave since the last call. Each entry
 * is a u32: bit31 = START/STOP boundary event (bit30 = 1 START / 0 STOP);
 * bit30 WITHOUT bit31 = master-read request `(1<<30)|addr7`, pushed at the
 * address phase of a read from a tapped slave (parseI2c dispatches onRead
 * on it); otherwise the low byte is one byte the master wrote.
 */
export function i2c_take_events(peripheral: string): Uint32Array;

/**
 * Initialize the emulator with hardcoded peripheral map.
 * Must be called after adding all ext devices (add_spi_flash, add_i2c_eeprom).
 */
export function init(): void;

/**
 * Initialize the emulator from an SVD XML string (e.g., STM32F407.svd).
 * Must be called after adding all ext devices (add_spi_flash, add_i2c_eeprom).
 */
export function init_svd(svd_xml: string): void;

/**
 * Initialize from SVD + chip name for per-chip identity (DBGMCU IDCODE
 * DEV_ID: pass 'stm32f401' | 'stm32f411' | 'stm32f407' | 'stm32f429' |
 * 'stm32f746'; unknown names keep the F407 default). Must be called after
 * adding all ext devices, like init_svd.
 */
export function init_svd_chip(svd_xml: string, chip: string): void;

/**
 * Published virtual-cycle clock (INSTRUCTION_COUNT): executed
 * instructions + ART stalls, ppm-scaled. The TB/fetch pin reads it
 * to compare TB-on vs TB-off cycle deltas at LATENCY>0.
 */
export function instruction_count(): bigint;

/**
 * MPU enable state for drivers (translated-block submission rule: only
 * MPU-clean stretches run translated; guarded RAM stays interpreted).
 */
export function is_mpu_enabled(): boolean;

export function is_watchdog_reset_requested(): boolean;

/**
 * Queued backlog (bytes) for one ITM stimulus port.
 */
export function itm_port_pending(port: number): number;

/**
 * Drain one ITM stimulus port's queued trace bytes (oldest first).
 * Port 0 sinks into the UART console instead and always drains empty here;
 * ports 1-31 queue per-port streams for the JS driver.
 */
export function itm_take_port(port: number): Uint8Array;

export function iwdg_reset_flag(): boolean;

/**
 * Host/JS-driven LPTIM external pulse: one CK1 (counter mode,
 * CKSEL=1) or encoder (ENC=1) step on LPTIM `name` ("LPTIM1"/
 * "LPTIM2"). `dir` >= 0 counts up, < 0 down (encoder mode;
 * counter mode counts up regardless). PRESC divides the train.
 * Mirrors `tim_encoder_step`.
 */
export function lptim_ext_pulse(name: string, dir: number): void;

/**
 * CLUT entry (scope probe for the LTDC LUT-indexed render path).
 */
export function ltdc_clut_entry(layer: number, idx: number): number;

/**
 * Frames completed by the LTDC scanout since enable.
 */
export function ltdc_get_frame_count(): number;

/**
 * Current LTDC scanline (0xFFFF when the controller is disabled).
 */
export function ltdc_get_scanline(): number;

/**
 * Indexed framebuffer byte → ARGB8888 through the layer CLUT.
 */
export function ltdc_lut_pixel(layer: number, pf: number, byte: number): number;

/**
 * MCO output level (n=1: MCO1/PA8, n=2: MCO2/PC9): the square wave
 * the RCC CFGR MCO select + prescaler produces from the
 * instruction-count clock (nominal source rates — silicon tolerances
 * approximated). Scope probe like eth_pps_level: ungated by pin mux
 * (the GPIO IDR mirror is the gated, guest-visible path).
 */
export function mco_level(n: number): boolean;

/**
 * Harness = the requesting peripheral: assert an MDMA hardware
 * request on `channel` (the TSEL-selected source fired; the harness
 * IS the request mux — no fabric exists between peripherals).
 * Returns true iff a block was staged. No-op when the channel is
 * disabled, in SWRM=1 software mode, busy, or awaiting a linked-list
 * descriptor fetch. See peripherals/mdma.rs.
 */
export function mdma_trigger(channel: number): boolean;

/**
 * As `mdma_trigger`, but only fires when `tsel` equals the channel's
 * programmed TBR.TSEL (the mux decode pin).
 */
export function mdma_trigger_source(channel: number, tsel: number): boolean;

/**
 * MHU diagnostic counters ([sent HP->SE, HP->HE, HE->SE, HE->HP,
 * se_replies HP, se_replies HE]); zeros when unclaimed.
 */
export function mhu_stats(): Uint32Array;

/**
 * Register an external OCTOSPI flash image for the named OCTOSPI1/
 * OCTOSPI2 peripheral. Must be called before init() (same binding
 * rule as QSPI above); indirect read/write/erase and the
 * memory-mapped window are serviced from `data`.
 */
export function octospi_register_flash(name: string, data: Uint8Array): void;

export function periph_read(addr: number, width: number): number;

export function periph_write(addr: number, width: number, value: number): void;

/**
 * Record STANDBY entry (PDDS=1 + SLEEPDEEP WFI): sets SBF (CSR bit 1).
 * The driver calls this when it observes the guest enter WFI sleep with
 * PDDS set, before advancing virtual time.
 */
export function pwr_enter_standby(): void;

/**
 * Mark the PWR peripheral as having woken from a low-power (WFI/WFE) state.
 * The emulator calls this when the core resumes after a sleep halt so firmware
 * can read PWR->CSR WUF to confirm the wakeup source.
 */
export function pwr_wakeup(): void;

/**
 * Wakeup from STANDBY: set WUF (CSR bit 0), keep SBF until the guest
 * clears it via CR CSBF.
 */
export function pwr_wakeup_standby(): void;

/**
 * QSPI memory-mapped window live (scope probe: FMODE=11 switch settled).
 */
export function qspi_mmap_live(): boolean;

/**
 * QSPI memory-mapped window word read (AHB byte offset into the image).
 */
export function qspi_mmap_read(offset: number): number;

/**
 * Register an external QSPI flash image for the named QUADSPI peripheral.
 * Must be called before init(): the model binds its flash backend once at
 * construction and never rescans. `data` is the raw flash contents (e.g. a
 * W25Q-style image); indirect read/write transfers are serviced from it.
 */
export function qspi_register_flash(name: string, data: Uint8Array): void;

/**
 * Harness = the failing oscillator: mark RCC HSE (bit 0) / PLL (bit 1)
 * dead or alive. Dead sources read RDY 0 and SWS falls back to HSI.
 */
export function rcc_inject_failure(src_mask: number, dead: boolean): void;

/**
 * Clear all process-lifetime globals so a NEW emulator instance starts
 * clean.  Must be called before registering that instance's devices.
 * Without it, `ExtDevices` accumulates and a second instance silently binds
 * to the FIRST instance's devices (see system::reset_globals).
 */
export function reset_state(): void;

/**
 * Host entropy words currently pooled (0 = LCG fallback active).
 */
export function rng_entropy_avail(): number;

/**
 * Push host entropy words into the RNG pool (true-noise samples from JS
 * `crypto.getRandomValues` or equivalent). Consumed FIFO, one word per
 * regen; when the pool drains the model falls back to the deterministic
 * LCG (SR SECS reports fallback-active).
 */
export function rng_seed_entropy(words: Uint32Array): void;

/**
 * Harness = the tamper pin: latch RTC TAMP1F (IRQ 2 when TAMPIE).
 */
export function rtc_tamper(): void;

/**
 * Harness = the tamper pin with physics (TAMP1E/TRG/FLT-gated, erases
 * backup registers, optional timestamp via TAMPTS).
 */
export function rtc_tamper_pin(level: boolean): void;

/**
 * Harness = the timestamp pin event: capture TR/DR/SSR, latch TSF.
 */
export function rtc_timestamp(): void;

/**
 * Bind an SD-card image of `blocks` 512-byte blocks (erased 0xFF) for
 * CMD17/18 reads and CMD24 writes. Call AFTER init on the live model
 * (emulator.js binds after init_svd and re-binds after every model
 * reset): the card lives in the SDIO peripheral, so a bind before init
 * is lost when init installs the fresh tree. The model boots slot-empty
 * (card_blocks() == 0, reads erased) like silicon with no card.
 */
export function sdio_bind_card(blocks: number): void;

/**
 * Current SDIO bus-width select (0 = 1-bit, 1 = 4-bit, 2 = 8-bit).
 */
export function sdio_bus_width(): number;

/**
 * Bound card block count, 0 = unbound (scope probe).
 */
export function sdio_card_blocks(): number;

/**
 * Harness = the card's DAT1 interrupt line: latch/clear SDIOIT.
 */
export function sdio_card_irq(set: boolean): void;

/**
 * Harness = the bad card: next CMD17/18 completion latches DCRCFAIL.
 */
export function sdio_fault_data_crc(): void;

/**
 * Read one 512-byte card block (scope probe for the CMD24 round-trip).
 */
export function sdio_read_block(block: number): Uint8Array;

/**
 * SDIO TX-FIFO DMA readiness iff `addr` is an SDIO/SDMMC FIFO port on
 * this map, else -1: 0 = wire window open (hold staged), 1 = window
 * elapsed (drain fallback), 2 = legacy not-armed/timed-out (drain).
 * The JS DMA drain's SDIO gate keys on this so it cannot complete a
 * TX transfer before wire time — the Rust memory owner drains at the
 * window in-step (see Peripherals::sdio_fifo_tx_state_at).
 */
export function sdio_tx_dma_ready_at(addr: number): number;

/**
 * Oscillator tolerance in ppm, applied only to the cycle publication
 * in the CPU run loop (INSTRUCTION_COUNT): +100000 = virtual clock
 * runs 10% fast vs instruction pace, -100000 = 10% slow. 0 (default,
 * and per-instance reset) is the exact nominal clock. Scales every
 * cycle-derived model as a group; executed-instruction budgets and
 * the JS pace gate (instruction-based) are unaffected.
 */
export function set_clock_ppm(ppm: number): void;

/**
 * Set a pending interrupt in the NVIC. Negative `irq` values select system
 * exceptions (SVC = -5, PENDSV = -2, SYSTICK = -1) and are always deliverable.
 * Used by the FreeRTOS path: the Rust core synthesizes these exceptions
 * with exact inline entry/return.
 */
export function set_intr_pending(irq: number): void;

/**
 * Harness = the S/PDIF source: feed up to 64 biphase-mark line
 * samples (bit 0 first, 2 per bit cell) into the SPDIFRX decoder.
 * Longer streams are fed in successive calls.
 */
export function spdifrx_feed_bits(bits: bigint, n: number): void;

/**
 * Drop stale queued MISO bytes for one peripheral (F1 `clearRx` parity).
 * Pair with `spi_push_miso`: clear at transfer start, then prefill the
 * computed response. See `system::spi_tap_miso_clear` for the structural
 * limit (single-step transactions need a model-side device instead).
 */
export function spi_clear_miso(peripheral: string): void;

/**
 * Harness = the faulty peer: corrupt the RX CRC so the next CRCNEXT
 * compare on the SPI block at `base` mismatches (latches CRCERR).
 */
export function spi_fault_crc(base: number): void;

/**
 * Harness = the NSS pin fault: latch MODF on the SPI block at `base`.
 */
export function spi_fault_modf(base: number): void;

/**
 * Debug: flash state summary [wel, status1, cs_state, dummy_pending, pending_program_len]
 */
export function spi_flash_debug(peripheral: string): Uint32Array;

/**
 * Push bytes the JS device answers on the MISO line (read transactions).
 */
export function spi_push_miso(peripheral: string, bytes: Uint8Array): void;

/**
 * Attempt over-air transmission of queued NRF24 TX payloads on the
 * regfile registered on `peripheral` (optionally narrowed by `cs`,
 * for two NRF24s sharing one SPI bus): the modeled CE pulse. The
 * commit-time attempt already runs at W_TX_PAYLOAD CS-deassert;
 * this re-attempts a MAX_RT-retained head after the peer joined
 * the channel. Returns true if any payload left the TX FIFO.
 * Works before or after init() — mutates the registered device.
 */
export function spi_regfile_air_flush(peripheral: string, cs?: string | null): boolean;

/**
 * Read one register of an SPI regfile on `peripheral` (harness probe;
 * 0xFF when no regfile is registered there).
 */
export function spi_regfile_get(peripheral: string, reg: number): number;

/**
 * Queue an RX payload on an NRF24-framed regfile (host = the air
 * interface; STATUS RX_DR/RX_P_PIPE derive from the queue front).
 * Works before or after init() — mutates the registered device.
 */
export function spi_regfile_push_payload(peripheral: string, pipe: number, data: Uint8Array): void;

/**
 * Overwrite the SPI SD card image on `peripheral` with raw bytes
 * (filesystem seeding for FS-level tests). Truncates to the card size;
 * call after `add_spi_sd_card`, before or after init().
 */
export function spi_sd_load_image(peripheral: string, data: Uint8Array): void;

/**
 * Harness = the SPI master clock: shift one frame through the slave at
 * `base` (returns the MISO word). No-op when the gate is closed.
 */
export function spi_slave_clock(base: number, mosi: number): number;

/**
 * Slave gate state of the SPI block at `base` (scope probe).
 */
export function spi_slave_gate(base: number): boolean;

/**
 * Harness = the SPI master: drive the slave's NSS level (true = asserted).
 */
export function spi_slave_select(base: number, asserted: boolean): void;

/**
 * Drain all SPI tap events for a peripheral since the last call.
 */
export function spi_take_events(peripheral: string): Uint32Array;

/**
 * Register a protocol-agnostic tap on an SPI peripheral. Must be called
 * before init(). `cs` optionally names the GPIO pin used as chip select
 * ("PA4"); when given, CS edges are reported in the event stream. `dc`
 * optionally names a data/command pin; its level is reported in bit 29 of
 * each byte event (1 = data) so the JS device can parse TFT-style traffic.
 */
export function spi_tap(peripheral: string, cs?: string | null, dc?: string | null): void;

/**
 * Host/JS-driven SWPMI wire peer: deliver one received byte to
 * SWPMI `name` ("SWPMI1") — the peer byte lands in the RX FIFO
 * (RFL/RDR), mirroring `lptim_ext_pulse`. Transmitted bytes are
 * drained with `swpmi_take_tx`.
 */
export function swpmi_inject_byte(name: string, byte: number): void;

/**
 * Drain transmitted bytes queued by SWPMI `name` (the wire log).
 */
export function swpmi_take_tx(name: string): Uint8Array;

/**
 * Instructions until the next SysTick fire, or -1 when SysTick is not
 * armed. 0 = due at the current count. The driver's WFI fast-forward
 * jumps the virtual clock straight to the tick instead of creeping
 * in fixed slices.
 */
export function systick_next_delta(): bigint;

/**
 * Would fetching at `pc` be MPU-denied right now (execute check with
 * the current privilege)? Drivers decline the submit so the
 * interpreter raises the precise fetch fault itself.
 */
export function tb_fetch_denied(pc: number): boolean;

/**
 * QSPI memory-mapped window live (scope probe: FMODE=11 switch settled).
 * Flat whole-program translation (pilot): build the module for `image`
 * against the driver's direct segment table. Returns None when the image
 * yields no blocks or exceeds the pilot bound.
 */
export function tb_flat_build(image: Uint8Array, segs: Uint32Array): TbFlatOut | undefined;

/**
 * TB publish-flush classification (§333): Timer CNT/SR registers
 * compose from INSTRUCTION_COUNT and need the pre-access flush.
 */
export function tb_is_timer_time_reg(addr: number): boolean;

/**
 * Translated-block memory-clean predicate for drivers: no enforced
 * memory layer — MPU off (either security state) AND no GTZC denials
 * possible (enforcement off, or TZEN=0 whose judge arms are all
 * pass-through per RM0456 §5.4.6). Translated bodies bypass per-access
 * MPU/SAU/GTZC judging (they address guest memory / the device service
 * directly), so the driver declines every submit while this is false.
 * This is the v8m/TrustZone TB gate (§306): with TZEN=0 direct-NS
 * configs no layer can deny and v8m-specific encodings still decline
 * in the translator's classify(), while TF-M (TZEN=1) or MPU-on
 * guests stay interpreted. (Enforcement alone is NOT the dirty term:
 * TZ_ACTIVE×GTZC_PRESENT is true in TZEN=0 demos where the judge
 * passes everything — measured hits=0 with the stricter form.)
 */
export function tb_mem_clean(): boolean;

/**
 * Classify an access for the translated-block device fallback.
 * 0 = not a peripheral/QSPI window (fall back to the interpreter, which
 *     either serves the mapped memory or raises the precise bus-fault),
 * 1 = peripheral-space access, served by the Rust model.
 * 2 = live QSPI memory-mapped flash image (reads have no model side
 *     effects; the caller deliberately falls back to the interpreter).
 */
export function tb_mem_kind(addr: number): number;

/**
 * TB submission mode for drivers (packed: mode in bits[1:0], an FNV
 * hash of the MPU region state + privilege context in bits[31:2] —
 * any change invalidates cached translated entries):
 * 0 = memory-clean direct (identical to `tb_mem_clean`),
 * 1 = MPU-on deny-guarded (direct translation over segments with the
 *     `tb_mpu_deny_ranges` intervals subtracted; accesses into denied
 *     ranges miss-exit to the interpreter, which raises precisely),
 * 2 = blocked (GTZC enforcement live, or PMSAv8 with the MPU enabled
 *     — the §306/§307 surface, unchanged).
 * Privilege/HFNMI are folded into the hash (they change the deny set).
 */
export function tb_mode(): number;

/**
 * Merged data-deny ranges [start, end) flat pairs for the CURRENT
 * privilege (end == 2^32 wraps to 0). Empty when MPU off/absent.
 */
export function tb_mpu_deny_ranges(): Uint32Array;

/**
 * Generalized latch threshold (§332): instructions until the next
 * periodic-source pend (SysTick/TIM argmin), -1 when none armed.
 */
export function tb_next_due_delta(): bigint;

/**
 * Publish-only clock advance for the TB time-register flush: advances
 * INSTRUCTION_COUNT by `delta` WITHOUT the peripheral tick sweep.
 * The flush exists so a DWT CYCCNT / SysTick VAL access inside a
 * translated block observes mid-run virtual time — both values
 * compose from INSTRUCTION_COUNT, so publishing alone is exact; the
 * deferred sweep catches up at the next tick_n with the identical
 * total delta (peripherals partition INSTRUCTION_COUNT deltas
 * exactly). A full sweep per poll iteration cost ~1us/access on
 * Flipper's CYCCNT busy-wait (3.6M flushes in 20M insts).
 */
export function tb_publish(delta: number): void;

/**
 * Mirror scratch reserve in bytes (dirty trailer + validity bitmap
 * live below it; segments start here). Exported so drivers and tests
 * share the exact layout instead of hardcoding it (a stale constant
 * silently desyncs every load — caught twice).
 */
export function tb_scratch_bytes(): number;

/**
 * Fast time-register read for translated blocks (`env.tbtime`):
 * publish `delta` executed instructions (the driver-side flush
 * quantum), then compose the register read. CYCCNT/SysTick VAL
 * derive from INSTRUCTION_COUNT, so the published value is exact;
 * no status packing crosses the boundary (the block continues;
 * any latch the publish crossed surfaces at the run-exit sweep).
 */
export function tb_time_read(addr: number, delta: number): number;

/**
 * Static-translation entry (test/driver helper, binary-translation
 * project): translate a halfword run into an executable module
 * (v1 ABI: r0-r7 + xpsr globals, 1-page memory, run()->consumed).
 */
export function tb_translate(ops: Uint16Array, segs: Uint32Array, base_pc: number): Uint8Array;

/**
 * Mid-body entry variants (entry_pc inside the submitted window):
 * the region is translated with a partial first pass from the entry.
 * entry == base behaves exactly like the plain forms.
 */
export function tb_translate_at(ops: Uint16Array, segs: Uint32Array, base_pc: number, entry_pc: number): Uint8Array;

export function tb_translate_at_direct(ops: Uint16Array, segs: Uint32Array, base_pc: number, entry_pc: number): Uint8Array;

/**
 * Halfwords consumed by translating the same run (call alongside
 * tb_translate; translation is deterministic and cheap for blocks).
 */
export function tb_translate_consumed(ops: Uint16Array, segs: Uint32Array, base_pc: number): number;

export function tb_translate_direct(ops: Uint16Array, segs: Uint32Array, base_pc: number): Uint8Array;

/**
 * Static load slots for the driver mirror page-sync (see
 * tb_xlate::load_slots): base | off<<4 per LDR in the region.
 */
export function tb_translate_loads(ops: Uint16Array, segs: Uint32Array, base_pc: number): Uint32Array;

export function tb_translate_loads_at(ops: Uint16Array, segs: Uint32Array, base_pc: number, entry_pc: number): Uint32Array;

/**
 * Packed region shape for the driver: bit0 = is_loop, exit_off << 1
 * (resume pc = base + 2*exit_off; loop resume on fuel-out = base).
 */
export function tb_translate_meta(ops: Uint16Array, segs: Uint32Array, base_pc: number): number;

export function tb_translate_meta_at(ops: Uint16Array, segs: Uint32Array, base_pc: number, entry_pc: number): number;

export function tb_translate_meta_at_direct(ops: Uint16Array, segs: Uint32Array, base_pc: number, entry_pc: number): number;

export function tb_translate_meta_direct(ops: Uint16Array, segs: Uint32Array, base_pc: number): number;

/**
 * Static store slots for the driver mirror page-sync (same flat
 * [pack, off] layout as loads).
 */
export function tb_translate_stores(ops: Uint16Array, segs: Uint32Array, base_pc: number): Uint32Array;

export function tb_translate_stores_at(ops: Uint16Array, segs: Uint32Array, base_pc: number, entry_pc: number): Uint32Array;

/**
 * Mirror validity-bitmap base (see tb_xlate BITBASE). Exported for the
 * same reason as tb_scratch_bytes (stale layout constants corrupt silently).
 */
export function tb_valid_base(): number;

export function tick(): void;

/**
 * Same as tick() but accounts for `delta` instructions at once. Timer
 * peripherals are instruction-count driven, so batching ticks with a
 * delta is semantically identical to one tick per instruction.
 */
export function tick_n(delta: number): void;

/**
 * Run one peripheral-model tick WITHOUT advancing the instruction clock.
 * The CPU core publishes its executed count itself while stepping, so the
 * post-step driver tick must not add the budget a second time.
 */
export function tick_peripherals(): void;

/**
 * Harness = the break input: drive the break line of timer `name`
 * (`asserted` = active break). With BKE set an active break clears MOE
 * at once and latches BIF (+ IRQ when BIE is set); with AOE, MOE re-arms
 * on the next update event. No-op on non-advanced timers / BKE clear.
 */
export function tim_break_input(name: string, asserted: boolean): void;

/**
 * Host/JS-driven quadrature step on an encoder-mode timer: one TI edge
 * (`ti` 0 = TI1, 1 = TI2; `rising` = edge polarity). Counts per the
 * SMS/polarity rules; no-op outside encoder modes 1-3.
 */
export function tim_encoder_step(name: string, ti: number, rising: boolean): void;

/**
 * Host/JS-driven TIM input-capture edge. Simulate a TIx edge on timer `name`
 * channel `ch` and latch the live counter into its capture register (only if
 * the channel is configured for input capture via CCxS). Mirrors
 * `can_inject`: tests have no external signal source, so the edge is injected
 * from the driver. `name` is e.g. "TIM3"; `ch` is 0..3.
 */
export function tim_inject_capture(name: string, ch: number): void;

/**
 * MOE (BDTR bit 15) of timer `name` (scope probe for the break path).
 */
export function tim_moe(name: string): boolean;

/**
 * Output-compare mode of channel `ch` (0-3) on timer `name` (6/7 = PWM).
 */
export function tim_oc_mode(name: string, ch: number): number;

/**
 * Live PWM pulse width in microseconds for channel `ch` on timer `name`.
 */
export function tim_pwm_pulse_us(name: string, ch: number, clock_hz: number): number;

/**
 * Live complementary (OCxN) PWM pulse width in microseconds for
 * channel `ch` on timer `name` (dead-time-shaped; 0 unless the
 * complementary output is enabled and MOE is set).
 */
export function tim_pwm_pulse_us_n(name: string, ch: number, clock_hz: number): number;

/**
 * Whether a TX break is queued on the USART at `base` (scope probe).
 */
export function uart_break_pending(base: number): boolean;

/**
 * Harness = queue a TX break on the USART at `base` (SBK semantics).
 */
export function uart_break_tx(base: number): void;

/**
 * Harness = the noisy wire: arm framing (FE) / parity (PE) faults on the
 * next received byte of the USART at `base`. PE needs PCE enabled.
 */
export function uart_fault_rx(base: number, fe: boolean, pe: boolean): void;

/**
 * Harness = the idle line: latch IDLE on the USART at `base`.
 */
export function uart_idle(base: number): void;

/**
 * Harness = the IR transmitter: inject a byte with a pulse class
 * (low_power selects the 1.6µs class, else the 3/16 class).
 */
export function uart_irda_rx(base: number, byte: number, low_power: boolean): void;

/**
 * Pulse class of the last TX byte (scope probe for IrDA mode).
 */
export function uart_irda_tx_class(base: number): number;

/**
 * Harness = the LIN master: deliver a break frame to the USART at `base`.
 */
export function uart_lin_break(base: number): void;

/**
 * Whether the USART receiver at `base` is muted (RWU set — scope probe
 * for the mute-mode path).
 */
export function uart_muted(base: number): boolean;

/**
 * Queued RX bytes on the USART at `base` (0 when absent).
 */
export function uart_rx_available(base: number): number;

/**
 * Queued RX bytes iff `addr` is a USART RX data seat on this map
 * (DR+0x04 F4-layout, RDR+0x24 wb-layout), else -1. The JS DMA
 * drain's UART RX gate keys on this so wb-layout RX DMA cannot
 * phantom-complete (see Peripherals::uart_rx_available_at).
 */
export function uart_rx_available_at(addr: number): number;

/**
 * Inject a received byte into the UART at the given peripheral base address.
 * Returns true if a peripheral was found at that address.
 */
export function uart_rx_byte(addr: number, byte: number): boolean;

/**
 * Harness = the smartcard: NACK the next transmitted byte.
 */
export function uart_sc_nack(base: number): void;

/**
 * Smartcard retry counter of the USART at `base` (scope probe).
 */
export function uart_sc_retries(base: number): number;

/**
 * Harness = the CTS peer: drive the CTS input of the USART at `base`.
 * With CTSE set, deasserted CTS holds TX (TXE/TC clear, byte dropped).
 */
export function uart_set_cts(base: number, asserted: boolean): void;

/**
 * Cumulative emitted TX count of the USART at `base` (scope probe for
 * CTSE-hold deltas; bytes are not retained — see usart.rs).
 */
export function uart_tx_len(base: number): number;

/**
 * Internal-DMA progress on the FS block: [in_bytes, out_bytes] moved
 * while GAHBCFG DMAEN was set (firmware polls the EP DMA registers;
 * the harness reads these counters directly).
 */
export function usb_dma_progress(ep: number): BigUint64Array;

/**
 * Simulate enumeration-done at full speed (ENUMDNE + FS speed in DSTS).
 */
export function usb_enumerated(): void;

/**
 * Harness: attach a device to the host port at `speed` (HPRT PRTSPD
 * encoding: 0=HS, 1=FS, 2=LS; other values clamp to FS). Sets PRTCONN;
 * the port enables after guest firmware drives HPRT PRTRST.
 */
export function usb_host_attach(speed: number): void;

/**
 * Harness: the attached device answers IN on `ep_addr` (USB endpoint
 * address: bit 7 = IN, bits 3:0 = EPNUM) with `data`. Completes the
 * armed matching channel (XFRSIZ residue, PID toggle, XFRC/CHHLT) or
 * queues until firmware arms it.
 */
export function usb_host_in_data(ep_addr: number, data: Uint8Array): void;

/**
 * Harness: arm/clear a STALL answer on `ep_addr`. The next completion
 * attempt in that direction reports HCINT STALL and moves nothing.
 */
export function usb_host_stall(ep_addr: number, stall: boolean): void;

/**
 * Harness: drain guest-staged OUT bytes for `ep_addr` (bit 7 = 0) from
 * the armed OUT channel. Completes the channel (residue, PID toggle,
 * XFRC/CHHLT). Empty when nothing is armed.
 */
export function usb_host_take_out(ep_addr: number): Uint8Array;

/**
 * Internal-DMA progress on the HS block.
 */
export function usb_hs_dma_progress(ep: number): BigUint64Array;

/**
 * Simulate enumeration-done on the HS block (ENUMDNE + HS speed in DSTS).
 */
export function usb_hs_enumerated(): void;

/**
 * HS IN transfer status: 0 none, 1 data ready, 2 STALL handshake.
 */
export function usb_hs_in_status(ep: number): number;

/**
 * Inject an OUT data packet to an HS endpoint.
 */
export function usb_hs_inject_out(ep: number, data: Uint8Array): void;

/**
 * Inject an 8-byte SETUP packet to HS EP0.
 */
export function usb_hs_inject_setup(data: Uint8Array): void;

/**
 * HS OUT transfer status: 0 none, 2 STALL handshake.
 */
export function usb_hs_out_status(ep: number): number;

/**
 * USB OTG HS (FS-mode personality) host-side test API: same semantics as
 * the FS exports above, driven against the HS block (0x40040000, IRQ 77).
 * Each falls back to the FS block when no HS slot exists.
 * Simulate a USB bus reset on the HS block.
 */
export function usb_hs_reset(): void;

/**
 * Harness = the cable on the HS block.
 */
export function usb_hs_set_vbus(present: boolean): void;

/**
 * Drain a completed HS device-to-host IN blob.
 */
export function usb_hs_take_in(ep: number): Uint8Array;

/**
 * HS microframe index for the HS block.
 */
export function usb_hs_uframe(): number;

/**
 * ULPI rate for the HS block.
 */
export function usb_hs_ulpi_rate(): number;

/**
 * IN transfer status: 0 none, 1 data ready, 2 STALL handshake.
 */
export function usb_in_status(ep: number): number;

/**
 * Inject an OUT data packet to an endpoint.
 */
export function usb_inject_out(ep: number, data: Uint8Array): void;

/**
 * Inject an 8-byte SETUP packet to EP0.
 */
export function usb_inject_setup(data: Uint8Array): void;

/**
 * OUT transfer status: 0 none, 2 STALL handshake (OUT has no data-ready
 * slot — reception completes via the endpoint interrupt).
 */
export function usb_out_status(ep: number): number;

/**
 * USB OTG FS host-side test API (the harness plays USB host; see
 * peripherals/usb.rs). Drive reset -> enum-done -> SETUP/OUT inject,
 * and drain device-to-host IN blobs with usb_take_in.
 * Simulate a USB bus reset: fresh device session, USBRST latched.
 */
export function usb_reset(): void;

/**
 * Harness = the cable: plug/unplug VBUS on the FS block (default present).
 * Unplug suspends the device, stops SOF, latches SEDET + BSVLD clear.
 */
export function usb_set_vbus(present: boolean): void;

/**
 * Drain a completed device-to-host IN blob (empty = none pending;
 * check usb_in_status first to tell ZLP apart).
 */
export function usb_take_in(ep: number): Uint8Array;

/**
 * HS microframe index (DSTS FNSOF low 3 bits, 0..7) for the FS block
 * (always 0 — FS has 1 ms frames, no microframes).
 */
export function usb_uframe(): number;

/**
 * ULPI PHY packet wire rate in Mbit/s (480 HS / 12 FS) for the FS block.
 */
export function usb_ulpi_rate(): number;

/**
 * Mark enumeration done on the WB block (FNR frame counter starts).
 */
export function usbwb_enumerated(): void;

/**
 * WB IN transfer status: 0 none, 1 data ready, 2 STALL handshake.
 */
export function usbwb_in_status(ep: number): number;

/**
 * Inject an OUT data packet to a WB endpoint.
 */
export function usbwb_inject_out(ep: number, data: Uint8Array): void;

/**
 * Inject an 8-byte SETUP packet to WB EP0.
 */
export function usbwb_inject_setup(data: Uint8Array): void;

/**
 * WB OUT transfer status: 0 none, 2 STALL handshake.
 */
export function usbwb_out_status(ep: number): number;

/**
 * WB55 USB device (F1-style @0x40006800; see peripherals/usb_wb.rs)
 * host-side test API: the harness plays USB host exactly like `usb_*`
 * above, against the WB block instead of the DWC2 OTG block.
 * Simulate a USB bus reset on the WB block (ISTR.RESET latched).
 */
export function usbwb_reset(): void;

/**
 * Drain a completed WB device-to-host IN blob (empty = none pending;
 * check usbwb_in_status first to tell a ZLP apart).
 */
export function usbwb_take_in(ep: number): Uint8Array;

export function wwdg_reset_flag(): boolean;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_get_tbflatout_blocks: (a: number, b: number) => void;
    readonly __wbg_get_tbflatout_bytes: (a: number, b: number) => void;
    readonly __wbg_set_tbflatout_blocks: (a: number, b: number, c: number) => void;
    readonly __wbg_set_tbflatout_bytes: (a: number, b: number, c: number) => void;
    readonly __wbg_tbflatout_free: (a: number, b: number) => void;
    readonly __wbg_wasmcpu_free: (a: number, b: number) => void;
    readonly adc_clear_channel_value: (a: number, b: number, c: number) => void;
    readonly adc_dual_latched: () => number;
    readonly adc_set_channel_value: (a: number, b: number, c: number, d: number) => void;
    readonly adc_take_dma: (a: number) => void;
    readonly add_i2c_eeprom: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly add_software_spi: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => void;
    readonly add_spi_flash: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly add_spi_ramtron: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => void;
    readonly add_spi_regfile: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly add_spi_regfile_masked: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => void;
    readonly add_spi_sd_card: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly audio_clear: () => void;
    readonly audio_load_wav: (a: number, b: number, c: number) => void;
    readonly audio_take_capture: (a: number) => void;
    readonly can_fd_byte: (a: number, b: number, c: number, d: number) => number;
    readonly can_fd_cost: (a: number, b: number, c: number, d: number) => bigint;
    readonly can_fd_len: (a: number, b: number, c: number) => number;
    readonly can_inject: (a: number, b: number, c: number, d: number) => void;
    readonly can_inject_fd: (a: number, b: number, c: number, d: number) => void;
    readonly can_note_error: (a: number, b: number, c: number) => void;
    readonly cec_feed_frame: (a: number, b: number) => number;
    readonly clock_ppm: () => number;
    readonly csi_feed_frame: (a: number, b: number) => void;
    readonly dac_hw_trigger: (a: number, b: number, c: number) => void;
    readonly dac_underrun: (a: number) => number;
    readonly dcmi_feed_frame: (a: number, b: number, c: number, d: number) => void;
    readonly dcmi_set_sync: (a: number, b: number, c: number) => void;
    readonly dfsdm_feed_bits: (a: number, b: bigint, c: number) => void;
    readonly dma2d_blend: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => void;
    readonly dma2d_convert: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly dma2d_take_job: (a: number) => void;
    readonly dma_get_pending: (a: number, b: number) => void;
    readonly dma_get_pending_count: () => number;
    readonly dma_peek_pending: (a: number, b: number) => void;
    readonly dma_periph_read: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly dma_periph_write: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly dma_set_completed: (a: number, b: number) => void;
    readonly dma_stream_ct: (a: number, b: number, c: number) => number;
    readonly dma_stream_feif: (a: number, b: number, c: number) => number;
    readonly dma_stream_fifo_threshold: (a: number, b: number, c: number) => number;
    readonly drain_tap_queues: () => void;
    readonly eth_backoff_slots: (a: number, b: number) => number;
    readonly eth_check_wol: (a: number, b: number) => number;
    readonly eth_desc_next: (a: number, b: number, c: number, d: number, e: number, f: number) => number;
    readonly eth_enhanced_desc: () => number;
    readonly eth_fwd_csum_bad: () => number;
    readonly eth_get_rx_desc_addr: () => number;
    readonly eth_get_tx_desc_addr: () => number;
    readonly eth_ipco_on: () => number;
    readonly eth_is_rx_poll: () => number;
    readonly eth_is_tx_poll: () => number;
    readonly eth_link_up: () => number;
    readonly eth_loopback_tx: () => number;
    readonly eth_mac_accept: (a: number, b: number) => number;
    readonly eth_note_jabber: () => void;
    readonly eth_note_missed: () => void;
    readonly eth_note_rx: (a: number, b: number) => void;
    readonly eth_note_rx_stall: () => void;
    readonly eth_note_tx: (a: number) => void;
    readonly eth_pause_rx: (a: number, b: number) => number;
    readonly eth_pps_count: () => number;
    readonly eth_pps_level: () => number;
    readonly eth_ptp_sec: () => number;
    readonly eth_ptp_sub: () => number;
    readonly eth_ptp_tse: () => number;
    readonly eth_rx_csum_status: (a: number, b: number) => number;
    readonly eth_rx_done: () => void;
    readonly eth_rx_ext_status: (a: number, b: number) => number;
    readonly eth_rx_stall_clear: () => void;
    readonly eth_set_link: (a: number) => void;
    readonly eth_station_addr: () => bigint;
    readonly eth_take_collision: () => number;
    readonly eth_take_pause_tx: () => number;
    readonly eth_tx_deferred: () => number;
    readonly eth_tx_done: () => void;
    readonly eth_tx_done_now: () => void;
    readonly eth_tx_jabber_limit: () => number;
    readonly eth_tx_sarc: () => number;
    readonly fdcan_inject: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
    readonly fdcan_note_error: (a: number, b: number, c: number, d: number) => void;
    readonly flash_acr: () => number;
    readonly flash_is_programming: () => number;
    readonly flash_rdp_level: () => number;
    readonly flash_set_rdp: (a: number) => void;
    readonly flash_take_erase: (a: number) => void;
    readonly flash_take_program: (a: number) => void;
    readonly fsmc_push_data: (a: number, b: number, c: number) => void;
    readonly fsmc_take_events: (a: number, b: number) => void;
    readonly fsmc_tap: (a: number) => void;
    readonly get_next_pending_interrupt: () => number;
    readonly get_uart_output: (a: number) => void;
    readonly gpio_input_snapshot: (a: number) => number;
    readonly gpio_read_input: (a: number, b: number) => number;
    readonly gpio_read_output: (a: number, b: number) => number;
    readonly gpio_set_input: (a: number, b: number, c: number) => void;
    readonly gtzc_judge_dma: (a: number, b: number, c: number, d: number, e: number) => number;
    readonly has_pending_interrupt: () => number;
    readonly hrtim_fault_input: (a: number, b: number) => void;
    readonly hrtim_inject_event: (a: number, b: number) => number;
    readonly hrtim_output: (a: number, b: number) => number;
    readonly i2c_arm_smbus_alert: (a: number, b: number) => void;
    readonly i2c_pec: (a: number) => number;
    readonly i2c_push_rx: (a: number, b: number, c: number, d: number) => void;
    readonly i2c_push_rx_addr: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly i2c_regfile_get: (a: number, b: number, c: number) => number;
    readonly i2c_regfile_set: (a: number, b: number, c: number, d: number) => void;
    readonly i2c_register_regfile: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly i2c_register_regfile_ex: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly i2c_register_slave: (a: number, b: number, c: number) => void;
    readonly i2c_rx_dma_ready_at: (a: number) => number;
    readonly i2c_slave_address: (a: number, b: number, c: number) => number;
    readonly i2c_slave_read: (a: number) => number;
    readonly i2c_slave_status: (a: number) => number;
    readonly i2c_slave_write: (a: number, b: number) => void;
    readonly i2c_take_events: (a: number, b: number, c: number) => void;
    readonly init_svd: (a: number, b: number) => void;
    readonly init_svd_chip: (a: number, b: number, c: number, d: number) => void;
    readonly instruction_count: () => bigint;
    readonly is_mpu_enabled: () => number;
    readonly is_watchdog_reset_requested: () => number;
    readonly itm_port_pending: (a: number) => number;
    readonly itm_take_port: (a: number, b: number) => void;
    readonly iwdg_reset_flag: () => number;
    readonly lptim_ext_pulse: (a: number, b: number, c: number) => void;
    readonly ltdc_clut_entry: (a: number, b: number) => number;
    readonly ltdc_get_frame_count: () => number;
    readonly ltdc_get_scanline: () => number;
    readonly ltdc_lut_pixel: (a: number, b: number, c: number) => number;
    readonly mco_level: (a: number) => number;
    readonly mdma_trigger: (a: number) => number;
    readonly mdma_trigger_source: (a: number, b: number) => number;
    readonly mhu_stats: (a: number) => void;
    readonly octospi_register_flash: (a: number, b: number, c: number, d: number) => void;
    readonly pwr_wakeup: () => void;
    readonly pwr_wakeup_standby: () => void;
    readonly qspi_mmap_live: () => number;
    readonly qspi_register_flash: (a: number, b: number, c: number, d: number) => void;
    readonly rcc_inject_failure: (a: number, b: number) => void;
    readonly reset_state: () => void;
    readonly rng_entropy_avail: () => number;
    readonly rng_seed_entropy: (a: number, b: number) => void;
    readonly rtc_tamper_pin: (a: number) => void;
    readonly sdio_bus_width: () => number;
    readonly sdio_card_blocks: () => number;
    readonly sdio_card_irq: (a: number) => void;
    readonly sdio_read_block: (a: number, b: number) => void;
    readonly sdio_tx_dma_ready_at: (a: number) => number;
    readonly spi_clear_miso: (a: number, b: number) => void;
    readonly spi_fault_crc: (a: number) => void;
    readonly spi_flash_debug: (a: number, b: number, c: number) => void;
    readonly spi_push_miso: (a: number, b: number, c: number, d: number) => void;
    readonly spi_regfile_air_flush: (a: number, b: number, c: number, d: number) => number;
    readonly spi_regfile_get: (a: number, b: number, c: number) => number;
    readonly spi_regfile_push_payload: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly spi_sd_load_image: (a: number, b: number, c: number, d: number) => void;
    readonly spi_slave_clock: (a: number, b: number) => number;
    readonly spi_slave_gate: (a: number) => number;
    readonly spi_slave_select: (a: number, b: number) => void;
    readonly spi_take_events: (a: number, b: number, c: number) => void;
    readonly spi_tap: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly swpmi_inject_byte: (a: number, b: number, c: number) => void;
    readonly swpmi_take_tx: (a: number, b: number, c: number) => void;
    readonly systick_next_delta: () => bigint;
    readonly tb_fetch_denied: (a: number) => number;
    readonly tb_flat_build: (a: number, b: number, c: number, d: number) => number;
    readonly tb_is_timer_time_reg: (a: number) => number;
    readonly tb_mem_clean: () => number;
    readonly tb_mem_kind: (a: number) => number;
    readonly tb_mode: () => number;
    readonly tb_mpu_deny_ranges: (a: number) => void;
    readonly tb_next_due_delta: () => bigint;
    readonly tb_publish: (a: number) => void;
    readonly tb_scratch_bytes: () => number;
    readonly tb_translate: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly tb_translate_at: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly tb_translate_at_direct: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly tb_translate_consumed: (a: number, b: number, c: number, d: number, e: number) => number;
    readonly tb_translate_direct: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly tb_translate_loads: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly tb_translate_loads_at: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly tb_translate_meta: (a: number, b: number, c: number, d: number, e: number) => number;
    readonly tb_translate_meta_at: (a: number, b: number, c: number, d: number, e: number, f: number) => number;
    readonly tb_translate_meta_at_direct: (a: number, b: number, c: number, d: number, e: number, f: number) => number;
    readonly tb_translate_meta_direct: (a: number, b: number, c: number, d: number, e: number) => number;
    readonly tb_translate_stores: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly tb_translate_stores_at: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly tb_valid_base: () => number;
    readonly tim_break_input: (a: number, b: number, c: number) => void;
    readonly tim_encoder_step: (a: number, b: number, c: number, d: number) => void;
    readonly tim_inject_capture: (a: number, b: number, c: number) => void;
    readonly tim_moe: (a: number, b: number) => number;
    readonly tim_oc_mode: (a: number, b: number, c: number) => number;
    readonly tim_pwm_pulse_us: (a: number, b: number, c: number, d: number) => number;
    readonly tim_pwm_pulse_us_n: (a: number, b: number, c: number, d: number) => number;
    readonly uart_break_pending: (a: number) => number;
    readonly uart_fault_rx: (a: number, b: number, c: number) => void;
    readonly uart_idle: (a: number) => void;
    readonly uart_irda_rx: (a: number, b: number, c: number) => void;
    readonly uart_irda_tx_class: (a: number) => number;
    readonly uart_lin_break: (a: number) => void;
    readonly uart_muted: (a: number) => number;
    readonly uart_rx_available: (a: number) => number;
    readonly uart_rx_available_at: (a: number) => number;
    readonly uart_rx_byte: (a: number, b: number) => number;
    readonly uart_sc_retries: (a: number) => number;
    readonly uart_set_cts: (a: number, b: number) => void;
    readonly uart_tx_len: (a: number) => number;
    readonly usb_dma_progress: (a: number, b: number) => void;
    readonly usb_host_attach: (a: number) => void;
    readonly usb_host_in_data: (a: number, b: number, c: number) => void;
    readonly usb_host_stall: (a: number, b: number) => void;
    readonly usb_host_take_out: (a: number, b: number) => void;
    readonly usb_hs_dma_progress: (a: number, b: number) => void;
    readonly usb_hs_in_status: (a: number) => number;
    readonly usb_hs_inject_out: (a: number, b: number, c: number) => void;
    readonly usb_hs_inject_setup: (a: number, b: number) => void;
    readonly usb_hs_out_status: (a: number) => number;
    readonly usb_hs_set_vbus: (a: number) => void;
    readonly usb_hs_take_in: (a: number, b: number) => void;
    readonly usb_hs_uframe: () => number;
    readonly usb_hs_ulpi_rate: () => number;
    readonly usb_in_status: (a: number) => number;
    readonly usb_inject_out: (a: number, b: number, c: number) => void;
    readonly usb_inject_setup: (a: number, b: number) => void;
    readonly usb_out_status: (a: number) => number;
    readonly usb_set_vbus: (a: number) => void;
    readonly usb_take_in: (a: number, b: number) => void;
    readonly usb_uframe: () => number;
    readonly usb_ulpi_rate: () => number;
    readonly usbwb_in_status: (a: number) => number;
    readonly usbwb_inject_out: (a: number, b: number, c: number) => void;
    readonly usbwb_inject_setup: (a: number, b: number) => void;
    readonly usbwb_out_status: (a: number) => number;
    readonly usbwb_take_in: (a: number, b: number) => void;
    readonly wasmcpu_cpu2_read32: (a: number, b: number) => number;
    readonly wasmcpu_cpu2_set_pc_sp: (a: number, b: number, c: number) => void;
    readonly wasmcpu_cpu2_step: (a: number, b: number) => number;
    readonly wasmcpu_cpu2_write32: (a: number, b: number, c: number) => void;
    readonly wasmcpu_debug_armed: (a: number) => number;
    readonly wasmcpu_debug_clear_breakpoint: (a: number, b: number) => number;
    readonly wasmcpu_debug_clear_watchpoint: (a: number, b: number) => number;
    readonly wasmcpu_debug_halt: (a: number) => void;
    readonly wasmcpu_debug_halted: (a: number) => number;
    readonly wasmcpu_debug_run: (a: number) => void;
    readonly wasmcpu_debug_set_breakpoint: (a: number, b: number) => number;
    readonly wasmcpu_debug_set_watchpoint: (a: number, b: number, c: number, d: number) => number;
    readonly wasmcpu_debug_step: (a: number) => number;
    readonly wasmcpu_debug_take_trips: (a: number, b: number) => void;
    readonly wasmcpu_fault_len: (a: number) => number;
    readonly wasmcpu_fault_op1: (a: number) => number;
    readonly wasmcpu_fault_op2: (a: number) => number;
    readonly wasmcpu_fault_pc: (a: number) => number;
    readonly wasmcpu_flash_fill_erase: (a: number, b: number, c: number) => void;
    readonly wasmcpu_flash_program_word: (a: number, b: number, c: number) => void;
    readonly wasmcpu_get_art_state: (a: number, b: number) => void;
    readonly wasmcpu_get_basepri: (a: number) => number;
    readonly wasmcpu_get_control: (a: number) => number;
    readonly wasmcpu_get_exc_depth: (a: number) => number;
    readonly wasmcpu_get_exc_log: (a: number, b: number) => void;
    readonly wasmcpu_get_faultmask: (a: number) => number;
    readonly wasmcpu_get_fp_dp: (a: number) => number;
    readonly wasmcpu_get_fp_dp2: (a: number) => number;
    readonly wasmcpu_get_fpscr: (a: number) => number;
    readonly wasmcpu_get_invpc_diag: (a: number) => number;
    readonly wasmcpu_get_ipsr: (a: number) => number;
    readonly wasmcpu_get_it_n: (a: number) => number;
    readonly wasmcpu_get_it_state: (a: number) => number;
    readonly wasmcpu_get_msp: (a: number) => number;
    readonly wasmcpu_get_pc: (a: number) => number;
    readonly wasmcpu_get_pc2: (a: number) => number;
    readonly wasmcpu_get_primask: (a: number) => number;
    readonly wasmcpu_get_psp: (a: number) => number;
    readonly wasmcpu_get_regs: (a: number, b: number) => void;
    readonly wasmcpu_get_regs2: (a: number, b: number) => void;
    readonly wasmcpu_get_regs_bulk: (a: number, b: number) => void;
    readonly wasmcpu_get_sp: (a: number) => number;
    readonly wasmcpu_get_sregs: (a: number, b: number) => void;
    readonly wasmcpu_get_svc_tramp_diag: (a: number, b: number) => void;
    readonly wasmcpu_get_tail_diag: (a: number) => number;
    readonly wasmcpu_get_v8m2: (a: number) => number;
    readonly wasmcpu_get_xpsr: (a: number) => number;
    readonly wasmcpu_layout_version: (a: number) => number;
    readonly wasmcpu_load_firmware: (a: number, b: number, c: number, d: number) => void;
    readonly wasmcpu_load_firmware2: (a: number, b: number, c: number, d: number) => void;
    readonly wasmcpu_map_extra_ram: (a: number, b: number, c: number) => void;
    readonly wasmcpu_mem_fault: (a: number) => number;
    readonly wasmcpu_mem_read: (a: number, b: number, c: number, d: number) => void;
    readonly wasmcpu_mem_write: (a: number, b: number, c: number, d: number) => void;
    readonly wasmcpu_mem_write_multi: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly wasmcpu_mem_write_seq: (a: number) => bigint;
    readonly wasmcpu_new: (a: number, b: number, c: number, d: number) => number;
    readonly wasmcpu_pending_exception_ready: (a: number) => number;
    readonly wasmcpu_read32: (a: number, b: number) => number;
    readonly wasmcpu_read8: (a: number, b: number) => number;
    readonly wasmcpu_region_offsets: (a: number, b: number) => void;
    readonly wasmcpu_reset_cpu: (a: number, b: number, c: number) => void;
    readonly wasmcpu_set_alias_data_low: (a: number, b: number) => void;
    readonly wasmcpu_set_alias_data_top: (a: number, b: number) => void;
    readonly wasmcpu_set_art_state: (a: number, b: number, c: number) => void;
    readonly wasmcpu_set_caches_enabled: (a: number, b: number) => void;
    readonly wasmcpu_set_cpu2_private_mem: (a: number, b: number) => void;
    readonly wasmcpu_set_deliver_irqs: (a: number, b: number) => void;
    readonly wasmcpu_set_flash_base: (a: number, b: number) => void;
    readonly wasmcpu_set_fp_dp: (a: number, b: number) => void;
    readonly wasmcpu_set_fp_dp2: (a: number, b: number) => void;
    readonly wasmcpu_set_fpscr: (a: number, b: number) => void;
    readonly wasmcpu_set_itcm_flash_alias: (a: number, b: number) => void;
    readonly wasmcpu_set_m0_strict: (a: number, b: number) => void;
    readonly wasmcpu_set_m0_strict2: (a: number, b: number) => void;
    readonly wasmcpu_set_m3_strict: (a: number, b: number) => void;
    readonly wasmcpu_set_pc: (a: number, b: number) => void;
    readonly wasmcpu_set_reg: (a: number, b: number, c: number) => void;
    readonly wasmcpu_set_regs_bulk: (a: number, b: number, c: number) => void;
    readonly wasmcpu_set_secure_only: (a: number, b: number) => void;
    readonly wasmcpu_set_sp: (a: number, b: number) => void;
    readonly wasmcpu_set_sreg: (a: number, b: number, c: number) => void;
    readonly wasmcpu_set_tb_active: (a: number, b: number) => void;
    readonly wasmcpu_set_tz: (a: number, b: number) => void;
    readonly wasmcpu_set_tzen: (a: number, b: number) => void;
    readonly wasmcpu_set_v8m: (a: number, b: number) => void;
    readonly wasmcpu_set_v8m2: (a: number, b: number) => void;
    readonly wasmcpu_set_xpsr: (a: number, b: number) => void;
    readonly wasmcpu_sleeping: (a: number) => number;
    readonly wasmcpu_step: (a: number, b: number) => number;
    readonly wasmcpu_swd_ap_read: (a: number, b: number, c: number) => number;
    readonly wasmcpu_swd_ap_write: (a: number, b: number, c: number, d: number) => void;
    readonly wasmcpu_swd_dp_read: (a: number, b: number) => number;
    readonly wasmcpu_swd_dp_write: (a: number, b: number, c: number) => void;
    readonly wasmcpu_swd_reg_write: (a: number, b: number, c: number) => number;
    readonly wasmcpu_swd_select: (a: number) => number;
    readonly wasmcpu_take_trace: (a: number, b: number) => void;
    readonly wasmcpu_tb_due_deliverable: (a: number) => number;
    readonly wasmcpu_tb_systick_deliverable: (a: number) => number;
    readonly wasmcpu_tb_translate_leaf: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly wasmcpu_tb_translate_leaf_meta: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => number;
    readonly wasmcpu_trace_start: (a: number) => void;
    readonly wasmcpu_trace_stop: (a: number) => void;
    readonly wasmcpu_wake: (a: number) => void;
    readonly wasmcpu_write32: (a: number, b: number, c: number) => void;
    readonly wasmcpu_write8: (a: number, b: number, c: number) => void;
    readonly wwdg_reset_flag: () => number;
    readonly qspi_mmap_read: (a: number) => number;
    readonly sdio_bind_card: (a: number) => void;
    readonly i2c_arm_arb_loss: (a: number) => void;
    readonly spi_fault_modf: (a: number) => void;
    readonly uart_break_tx: (a: number) => void;
    readonly uart_sc_nack: (a: number) => void;
    readonly pwr_enter_standby: () => void;
    readonly tick_n: (a: number) => void;
    readonly eth_clear_rx_poll: () => void;
    readonly eth_clear_tx_poll: () => void;
    readonly set_clock_ppm: (a: number) => void;
    readonly eth_get_maccr: () => number;
    readonly tick: () => void;
    readonly audio_source_remaining: () => number;
    readonly tb_time_read: (a: number, b: number) => number;
    readonly set_intr_pending: (a: number) => void;
    readonly i2c_slave_stop: (a: number) => void;
    readonly spdifrx_feed_bits: (a: bigint, b: number) => void;
    readonly fsmc_nand_erase: (a: number, b: number, c: number) => void;
    readonly wasmcpu_get_ipsr_val: (a: number) => number;
    readonly periph_write: (a: number, b: number, c: number) => void;
    readonly dcmi_clear: () => void;
    readonly clear_watchdog_reset_flags: () => void;
    readonly periph_read: (a: number, b: number) => number;
    readonly fsmc_bind_nand: (a: number, b: number) => void;
    readonly dma2d_job_done: () => void;
    readonly flash_erase_applied: () => void;
    readonly sdio_fault_data_crc: () => void;
    readonly usb_enumerated: () => void;
    readonly usb_hs_enumerated: () => void;
    readonly usb_hs_reset: () => void;
    readonly usb_reset: () => void;
    readonly usbwb_enumerated: () => void;
    readonly usbwb_reset: () => void;
    readonly csi_clear: () => void;
    readonly cec_abort_tx: () => void;
    readonly flash_program_applied: () => void;
    readonly tick_peripherals: () => void;
    readonly eth_rx_wire_busy: (a: number) => void;
    readonly eth_tx_wire_busy: (a: number) => void;
    readonly rtc_tamper: () => void;
    readonly rtc_timestamp: () => void;
    readonly eth_arm_collision: () => void;
    readonly init: () => void;
    readonly eth_signal_rx_poll: (a: number) => void;
    readonly eth_signal_tx_poll: (a: number) => void;
    readonly __wbindgen_export: (a: number, b: number, c: number) => void;
    readonly __wbindgen_export2: (a: number, b: number) => number;
    readonly __wbindgen_export3: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_add_to_stack_pointer: (a: number) => number;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
